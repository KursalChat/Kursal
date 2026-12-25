import type { MessageResponse } from '#lib/types.js';
import { log } from '#lib/utils/log.js';
import { t } from '#lib/i18n/index.js';
import {
  getMessages,
  getMessagesAfter,
  getMessagesAround,
  retryMessage as retryMessageApi,
} from '#lib/api/messages.js';
import { getDelayedUnseen, getPendingSync, getUnreadSummary } from '#lib/api/conversation.js';
import { insertInSentOrder } from '#lib/utils/messageOrder.js';
import { createTransfers } from './messages/transfers.svelte.js';
import { createReactions } from './messages/reactions.svelte.js';
import { createPendingSync } from './messages/pendingSync.svelte.js';
import { createDelayedUnseen } from './messages/delayed.svelte.js';
import { createPinned } from './messages/pinned.svelte.js';
import { createUnread } from './messages/unread.svelte.js';

const SEND_TIMEOUT_MS = 15_000;

// Renderable messages have text content or are structured events (call and pin
// records) whose body lives in a typed field rather than `content`.
const hasRenderableBody = (m: MessageResponse) =>
  m.content !== '' || !!m.callDetails || !!m.pinDetails;

// Mirrors the core's own count, which leaves out calls that were answered.
const countsAsUnread = (m: MessageResponse) =>
  m.direction === 'received' &&
  m.callDetails?.outcome !== 'started' &&
  m.callDetails?.outcome !== 'completed';

function createMessagesState() {
  let map = $state<Record<string, MessageResponse[]>>({});
  // messageIds hidden optimistically between the delete click and its commit
  let pendingDelete = $state<Set<string>>(new Set());
  // Tells a deleted message from one that only left the loaded window. Session-only.
  let deletedIds = $state.raw<Set<string>>(new Set());
  let loadedContacts = $state<Set<string>>(new Set());
  // Tail timestamp of a window that has been evicted, so sidebar ordering
  // doesn't reset to 0 for conversations dropped from memory.
  let lastTs = $state<Record<string, number>>({});
  // `message_queued_offline` events can beat the id swap (replaceId/append);
  // buffered here until the id exists.
  const pendingQueued: Set<string> = new Set();
  function pendingQueuedKey(contactId: string, messageId: string) {
    return `${contactId}:${messageId}`;
  }
  // Optimistic text bubbles still waiting for their backend id.
  const tempIds: Set<string> = new Set();
  // Messages that took the offline path, so `delivery_confirmed` promotes to
  // `offline_delivered` instead of `delivered`. Session-only.
  const viaOffline: Set<string> = new Set();
  // Offline mailbox counters the backend gave up on (48h gap-skip); rendered
  // as a greyed notice. Session-only.
  let gapNoticesByContact = $state<Record<string, { counter: number; timestamp: number }[]>>({});

  const findMessage = (contactId: string, messageId: string) =>
    map[contactId]?.find((m) => m.id === messageId);

  const transfers = createTransfers();
  const reactions = createReactions();
  const pendingSync = createPendingSync();
  const delayed = createDelayedUnseen();
  const pinned = createPinned(findMessage);
  const unread = createUnread({
    list: (contactId) => map[contactId],
    isLoaded: (contactId) => loadedContacts.has(contactId),
  });

  const PAGE_SIZE = 50;
  // Upper bound on a contact's loaded window.
  const WINDOW_MAX = 300;
  // A contact is "at live tail" when its loaded window includes the newest
  // message. After a jump (loadAround) it isn't, until scrolled/loaded back.
  const oldestReached: Set<string> = new Set();
  const newestReached: Set<string> = new Set();

  function trimTail(contactId: string) {
    const list = map[contactId];
    if (!list || list.length <= WINDOW_MAX) return;
    list.splice(WINDOW_MAX);
    newestReached.delete(contactId);
  }

  function trimHead(contactId: string) {
    const list = map[contactId];
    if (!list || list.length <= WINDOW_MAX) return;
    list.splice(0, list.length - WINDOW_MAX);
    oldestReached.delete(contactId);
  }

  // Drops the oldest rows of a long-lived window, only safe while the view sits at the bottom.
  // Waits for a whole page, so a busy chat isn't re-laid out on every message.
  function trimToTail(contactId: string) {
    const length = map[contactId]?.length ?? 0;
    if (newestReached.has(contactId) && length > WINDOW_MAX + PAGE_SIZE) trimHead(contactId);
  }

  function processMessage(m: MessageResponse) {
    reactions.ingest(m);
    // The backend derives queued / queued_in_dht / offline_delivered
    // authoritatively (see dto::apply_offline_overlay). Re-seed `viaOffline` so
    // a later live `delivery_confirmed` still promotes to `offline_delivered`.
    if (m.status === 'queued' || m.status === 'queued_in_dht' || m.status === 'offline_delivered') {
      viaOffline.add(pendingQueuedKey(m.contactId, m.id));
    }
  }

  function applyPendingQueued(contactId: string) {
    const prefix = `${contactId}:`;
    for (const key of Array.from(pendingQueued)) {
      if (key.startsWith(prefix)) {
        consumePendingQueued(contactId, key.slice(prefix.length));
      }
    }
  }

  const tailLoads = new Map<string, Promise<void>>();
  // Messages that arrive during a tail load but don't belong in the current window.
  const arrivedDuringLoad = new Map<string, MessageResponse[]>();
  let activeChat: string | null = null;

  function hasLiveTail(contactId: string): boolean {
    return loadedContacts.has(contactId) && newestReached.has(contactId);
  }

  // Loads (or reloads) the newest page: the live tail. Reloads a contact that
  // was previously left in a jumped (non-tail) window.
  async function loadFor(contactId: string) {
    void pinned.loadPinned(contactId);
    if (hasLiveTail(contactId)) return;
    let pending = tailLoads.get(contactId);
    if (!pending) {
      pending = loadTail(contactId).finally(() => tailLoads.delete(contactId));
      tailLoads.set(contactId, pending);
    }
    await pending;
  }

  function prefetch(contactId: string) {
    if (contactId === activeChat || tailLoads.has(contactId) || hasLiveTail(contactId)) return;
    evictExcept([contactId, activeChat]);
    void loadFor(contactId);
  }

  async function loadTail(contactId: string) {
    // On failure, stay uncached so the next open/effect run retries, rather
    // than freezing the chat empty for the session.
    const known = new Set(map[contactId]?.map((m) => m.id));
    const arrived: MessageResponse[] = [];
    arrivedDuringLoad.set(contactId, arrived);
    let msgs: MessageResponse[];
    try {
      msgs = await getMessages(contactId, PAGE_SIZE);
    } catch (e) {
      log.error('Failed to load messages for', contactId, e);
      return;
    } finally {
      arrivedDuringLoad.delete(contactId);
    }

    if (msgs.length < PAGE_SIZE) oldestReached.add(contactId);
    else oldestReached.delete(contactId);
    newestReached.add(contactId);
    msgs.forEach(processMessage);
    const tail = msgs.filter(hasRenderableBody);
    const live = (map[contactId] ?? []).filter((m) => !known.has(m.id));
    for (const m of [...live, ...arrived]) {
      if (!tail.some((x) => x.id === m.id)) insertInSentOrder(tail, m);
    }
    map[contactId] = tail;
    applyPendingQueued(contactId);
    markLoaded(contactId);
  }

  function markLoaded(contactId: string) {
    if (!loadedContacts.has(contactId)) loadedContacts = new Set(loadedContacts).add(contactId);
  }

  function isLoaded(contactId: string): boolean {
    return loadedContacts.has(contactId);
  }

  // Prepends the previous page of messages (those just above the oldest loaded).
  async function loadOlder(contactId: string): Promise<number> {
    const oldest = map[contactId]?.[0]?.id;
    if (!oldest || oldestReached.has(contactId)) return 0;
    try {
      const older = await getMessages(contactId, PAGE_SIZE, oldest);
      // The window can change during the wait: a jump replaces it, a delete shortens it.
      const list = map[contactId];
      if (list?.[0]?.id !== oldest) return 0;
      if (older.length < PAGE_SIZE) oldestReached.add(contactId);
      older.forEach(processMessage);
      const existing = new Set(list.map((m) => m.id));
      const toPrepend = older.filter((m) => hasRenderableBody(m) && !existing.has(m.id));
      if (toPrepend.length > 0) {
        map[contactId] = [...toPrepend, ...list];
        trimTail(contactId);
      }
      return toPrepend.length;
    } catch (e) {
      log.error('Failed to load older messages for', contactId, e);
      return 0;
    }
  }

  // Appends the next page of newer messages (below the newest loaded). Used when
  // scrolling down through a window that isn't yet at the live tail.
  async function loadNewer(contactId: string): Promise<number> {
    const newest = map[contactId]?.at(-1)?.id;
    if (!newest || newestReached.has(contactId) || tailLoads.has(contactId)) return 0;
    const arrived: MessageResponse[] = [];
    arrivedDuringLoad.set(contactId, arrived);
    try {
      const newer = await getMessagesAfter(contactId, newest, PAGE_SIZE);
      const list = map[contactId];
      if (list?.at(-1)?.id !== newest) return 0;
      newer.forEach(processMessage);
      const existing = new Set(list.map((m) => m.id));
      const merged = [...list, ...newer.filter((m) => hasRenderableBody(m) && !existing.has(m.id))];
      if (newer.length < PAGE_SIZE) {
        newestReached.add(contactId);
        for (const m of arrived) {
          if (!merged.some((x) => x.id === m.id)) insertInSentOrder(merged, m);
        }
      }
      const added = merged.length - list.length;
      if (added > 0) {
        map[contactId] = merged;
        trimHead(contactId);
      }
      return added;
    } catch (e) {
      log.error('Failed to load newer messages for', contactId, e);
      return 0;
    } finally {
      if (arrivedDuringLoad.get(contactId) === arrived) arrivedDuringLoad.delete(contactId);
    }
  }

  // Replaces the window with one centered on `messageId` (jump to any message).
  // Ends are unknown afterwards and discovered by scrolling (loadOlder/loadNewer).
  async function loadAround(contactId: string, messageId: string): Promise<boolean> {
    try {
      const win = await getMessagesAround(contactId, messageId, PAGE_SIZE);
      if (win.length === 0) return false;
      win.forEach(processMessage);
      map[contactId] = win.filter(hasRenderableBody);
      oldestReached.delete(contactId);
      newestReached.delete(contactId);
      markLoaded(contactId);
      return (map[contactId] ?? []).some((m) => m.id === messageId);
    } catch (e) {
      log.error('Failed to load around message for', contactId, e);
      return false;
    }
  }

  function isOldestReached(contactId: string): boolean {
    return oldestReached.has(contactId);
  }

  function isNewestReached(contactId: string): boolean {
    return newestReached.has(contactId);
  }

  function forContact(contactId: string): MessageResponse[] {
    const list = map[contactId] ?? [];
    return pendingDelete.size > 0 ? list.filter((m) => !pendingDelete.has(m.id)) : list;
  }

  // 0 when the conversation has never been opened.
  function lastTimestampFor(contactId: string): number {
    const list = map[contactId];
    if (list?.length) return list[list.length - 1].timestamp;
    return lastTs[contactId] ?? 0;
  }

  function noteLastTs(contactId: string) {
    const list = map[contactId];
    const ts = list?.length ? list[list.length - 1].timestamp : 0;
    if (ts > (lastTs[contactId] ?? 0)) lastTs[contactId] = ts;
  }

  function evictExcept(keep: (string | null)[]) {
    const drop = Object.keys(map).filter((cid) => !keep.includes(cid));
    if (drop.length === 0) return;
    for (const cid of drop) {
      noteLastTs(cid);
      delete map[cid];
      oldestReached.delete(cid);
      newestReached.delete(cid);
    }
    loadedContacts = new Set([...loadedContacts].filter((id) => !drop.includes(id)));
  }

  function setPendingDelete(messageId: string, pending: boolean) {
    const next = new Set(pendingDelete);
    if (pending) next.add(messageId);
    else next.delete(messageId);
    pendingDelete = next;
  }

  function flushPendingSync(contactId: string, finalizedDeletes: string[] = []) {
    pendingSync.flush(contactId);
    for (const messageId of finalizedDeletes) {
      removeMessage(messageId, contactId);
    }
  }

  function append(msg: MessageResponse) {
    if (!hasRenderableBody(msg)) return;
    const cid = msg.contactId;
    // Viewing a jumped (non-tail) window: don't inject new messages into it;
    // they'd appear out of place. Still count them as unread.
    if (loadedContacts.has(cid) && !newestReached.has(cid)) {
      arrivedDuringLoad.get(cid)?.push(msg);
      if (countsAsUnread(msg)) unread.bump(cid);
      return;
    }
    if (!map[cid]) map[cid] = [];
    const list = map[cid];
    if (!list.find((m) => m.id === msg.id)) {
      // Insert by sent-time so a delayed offline message lands at its true
      // position, and live order matches reloaded order.
      const idx = insertInSentOrder(list, msg);
      if (msg.direction === 'received') {
        if (countsAsUnread(msg)) unread.bump(cid);
        // Not at the tail => it slotted into history and is easy to miss.
        if (idx < list.length - 1) delayed.add(cid, msg.id);
      }
    }
    // Cover the case where the queued event arrives before the message is
    // appended (e.g. on chat-load with a still-pending sending message).
    consumePendingQueued(cid, msg.id);
    if (cid !== activeChat) trimHead(cid);
  }

  function appendSent(msg: MessageResponse) {
    const list = map[msg.contactId];
    const existing = list?.find((m) => m.id === msg.id);
    if (existing) {
      existing.replyPreview ??= msg.replyPreview;
      return;
    }

    const optimistic = list?.find(
      (m) =>
        tempIds.has(m.id) &&
        m.content === msg.content &&
        m.replyTo === msg.replyTo &&
        Math.abs(m.timestamp - msg.timestamp) <= 5000
    );
    if (optimistic) {
      tempIds.delete(optimistic.id);
      Object.assign(optimistic, msg);
      return;
    }
    append(msg);
  }

  // Appends a "sending" text message under a temporary id, which `replaceId`
  // swaps for the backend's once the send resolves. Returns that temp id.
  function appendPendingText(
    contactId: string,
    content: string,
    replyTo: string | null = null
  ): string {
    const pendingId = crypto.randomUUID().replace(/-/g, '');
    const now = Date.now();
    tempIds.add(pendingId);
    appendOptimistic({
      id: pendingId,
      contactId,
      direction: 'sent',
      content,
      status: 'sending',
      timestamp: now,
      receivedTimestamp: now,
      replyTo,
    });
    return pendingId;
  }

  // Takes back a bubble whose send was rejected. False when the core had already
  // stored the message, which then keeps its own status.
  function dropPendingText(pendingId: string, contactId: string): boolean {
    if (!tempIds.delete(pendingId)) return false;
    removeMessage(pendingId, contactId);
    return true;
  }

  function appendOptimistic(msg: MessageResponse) {
    if (!map[msg.contactId]) map[msg.contactId] = [];
    const list = map[msg.contactId];
    const existing = list.find((m) => m.id === msg.id);
    if (existing) {
      // Core events can beat the send's own result, so the existing status is the newer one.
      Object.assign(existing, { ...msg, status: existing.status });
      consumePendingQueued(msg.contactId, msg.id);
      return;
    }
    list.push(msg);
    // Replying is proof of presence: drop the hand-set unread so the normal
    // at-bottom auto-read can take over again.
    if (msg.direction === 'sent') {
      unread.clearMarkedUnread(msg.contactId);
      unread.clearFirstUnread(msg.contactId);
    }
    // File offers append with their real backend id, so a queued event that
    // raced ahead of this append may already be buffered; apply it now.
    // (Text sends use a temp UUID; replaceId consumes for those.)
    consumePendingQueued(msg.contactId, msg.id);
    const ts = msg.timestamp;
    const cid = msg.contactId;
    setTimeout(() => expireSendingAt(cid, ts), SEND_TIMEOUT_MS);
  }

  // Mark any "sending" message in `contactId` with timestamp <= `beforeTs`
  // as "queued". Keyed by timestamp (not id) so it survives `replaceId`
  // swapping the optimistic UUID for the backend-issued real id.
  function expireSendingAt(contactId: string, beforeTs: number) {
    const list = map[contactId];
    if (!list) return;
    for (const m of list) {
      if (m.status === 'sending' && m.timestamp <= beforeTs) {
        m.status = 'queued';
        viaOffline.add(pendingQueuedKey(contactId, m.id));
      }
    }
  }

  function queuedCount(contactId: string): number {
    return (map[contactId] ?? []).filter(
      (m) => m.status === 'queued' || m.status === 'queued_in_dht'
    ).length;
  }

  function updateStatus(messageId: string, contactId: string, status: MessageResponse['status']) {
    const list = map[contactId];
    if (!list) return;
    const msg = list.find((m) => m.id === messageId);
    if (msg) {
      // Read is terminal; a late delivery receipt must not downgrade it.
      if (msg.status === 'read' && (status === 'delivered' || status === 'offline_delivered')) {
        return;
      }
      // If the backend says "delivered" but this message took the offline
      // path at some point, promote to `offline_delivered` so the UI can
      // distinguish where the receipt arrived from.
      const promoted =
        status === 'delivered' && viaOffline.has(pendingQueuedKey(contactId, messageId))
          ? 'offline_delivered'
          : status;
      msg.status = promoted;
      // Once delivered, no further "queued" promotion is meaningful.
      if (promoted === 'delivered' || promoted === 'offline_delivered') {
        viaOffline.delete(pendingQueuedKey(contactId, messageId));
      }
    }
  }

  function updateStatusIfSending(
    messageId: string,
    contactId: string,
    status: MessageResponse['status']
  ): boolean {
    const list = map[contactId];
    const msg = list?.find((m) => m.id === messageId);
    if (msg && msg.status === 'sending') {
      msg.status = status;
      if (status === 'queued') {
        viaOffline.add(pendingQueuedKey(contactId, messageId));
      }
      return true;
    }
    // Couldn't apply now (message not loaded yet, or its id is still the
    // optimistic UUID). Buffer "queued" specifically so it lands as soon as
    // `replaceId` / `append` makes the id available.
    if (status === 'queued') {
      pendingQueued.add(pendingQueuedKey(contactId, messageId));
    }
    return false;
  }

  function markBundlePublished(contactId: string, messageIds: string[]) {
    const list = map[contactId];
    if (!list) return;
    for (const id of messageIds) {
      const msg = list.find((m) => m.id === id);
      if (msg && (msg.status === 'queued' || msg.status === 'sending')) {
        msg.status = 'queued_in_dht';
        viaOffline.add(pendingQueuedKey(contactId, id));
      }
    }
  }

  // The backend gave up on these after the offline retry window (3 weeks).
  function markFailed(contactId: string, messageIds: string[]) {
    const list = map[contactId];
    if (!list) return;
    for (const id of messageIds) {
      const msg = list.find((m) => m.id === id);
      if (
        msg &&
        (msg.status === 'queued' || msg.status === 'queued_in_dht' || msg.status === 'sending')
      ) {
        msg.status = 'failed';
      }
    }
  }

  // Re-runs the full send lifecycle for a failed message. The backend reuses the
  // same MessageId, so a duplicate arrival collapses to one message.
  async function retryMessage(contactId: string, messageId: string) {
    const msg = findMessage(contactId, messageId);
    if (msg) msg.status = 'sending';
    try {
      await retryMessageApi(contactId, messageId);
    } catch (e) {
      log.error('retry failed', e);
      const failed = findMessage(contactId, messageId);
      if (failed) failed.status = 'failed';
    }
  }

  function consumePendingQueued(contactId: string, messageId: string) {
    const key = pendingQueuedKey(contactId, messageId);
    if (!pendingQueued.delete(key)) return;
    const msg = findMessage(contactId, messageId);
    if (msg && msg.status === 'sending') {
      msg.status = 'queued';
      viaOffline.add(key);
    }
  }

  function replaceId(oldId: string, contactId: string, newId: string) {
    const msg = findMessage(contactId, oldId);
    // An identical message's `message_sent` can claim this bubble first. The other
    // bubble then stays temporary until the remaining event claims it.
    if (msg && findMessage(contactId, newId)) return;
    tempIds.delete(oldId);
    if (!msg) return;
    msg.id = newId;
    reactions.rename(contactId, oldId, newId);
    // If a `message_queued_offline` event landed before this swap, apply it
    // now that the id matches.
    consumePendingQueued(contactId, newId);
  }

  function updateContent(messageId: string, contactId: string, content: string) {
    const msg = findMessage(contactId, messageId);
    if (msg) {
      msg.content = content;
      msg.edited = true;
    }
    pinned.updateContent(contactId, messageId, content);
  }

  function appendSentFile(
    contactId: string,
    [id, sizeBytes, storedPath]: [string, number, string],
    filename: string,
    sourcePath: string
  ) {
    const now = Date.now();
    appendOptimistic({
      id,
      contactId,
      direction: 'sent',
      content: t('chat.conversation.filePlaceholder'),
      status: 'sending',
      timestamp: now,
      receivedTimestamp: now,
      replyTo: null,
      fileDetails: { filename, sizeBytes, autodownloadPath: storedPath || sourcePath },
    });
    if (storedPath) setAutodownloadPath(id, contactId, storedPath);
  }

  function setAutodownloadPath(
    messageId: string,
    contactId: string,
    path: string | null,
    size?: { width: number | null; height: number | null }
  ) {
    const msg = findMessage(contactId, messageId);
    if (!msg || !msg.fileDetails) return;
    msg.fileDetails = {
      ...msg.fileDetails,
      autodownloadPath: path,
      ...(size && { width: size.width, height: size.height }),
    };
  }

  function removeMessage(messageId: string, contactId: string) {
    pinned.removeEntry(contactId, messageId);
    deletedIds = new Set(deletedIds).add(messageId);
    const list = map[contactId];
    if (!list) return;
    map[contactId] = list.filter((m) => m.id !== messageId);
  }

  function isDeleted(contactId: string, messageId: string): boolean {
    return deletedIds.has(messageId) || pendingSync.isPendingSyncDelete(contactId, messageId);
  }

  function restoreMessage(msg: MessageResponse) {
    deletedIds = new Set([...deletedIds].filter((id) => id !== msg.id));
    const list = (map[msg.contactId] ??= []);
    if (!list.some((m) => m.id === msg.id)) insertInSentOrder(list, msg);
  }

  // Suppression is scoped to the visit that set it, so opening the chat is
  // always what reads it. Leaving keeps the separator the user just placed.
  function enterChat(contactId: string) {
    activeChat = contactId;
    unread.clearMarkedUnread(contactId);
    evictExcept([contactId]);
  }

  function leaveChat(contactId: string) {
    if (activeChat === contactId) activeChat = null;
    if (unread.isMarkedUnread(contactId)) return;
    unread.clearFirstUnread(contactId);
  }

  function markMessagesRead(contactId: string, messageIds: string[]) {
    const list = map[contactId];
    if (!list) return;
    const ids = new Set(messageIds);
    for (const m of list) {
      if (ids.has(m.id) && m.direction === 'sent' && m.status !== 'read') {
        m.status = 'read';
      }
    }
  }

  function addGapNotice(contactId: string, counter: number) {
    const list = gapNoticesByContact[contactId] ?? [];
    if (list.some((g) => g.counter === counter)) return;
    gapNoticesByContact[contactId] = [...list, { counter, timestamp: Date.now() }];
  }

  function gapNoticesFor(contactId: string): { counter: number; timestamp: number }[] {
    return gapNoticesByContact[contactId] ?? [];
  }

  // Both clears run after the core has already dropped its own copy, so they
  // only have to catch the in-memory state up.
  function clearForContact(contactId: string) {
    deletedIds = new Set([...deletedIds, ...(map[contactId] ?? []).map((m) => m.id)]);
    delete map[contactId];
    delete lastTs[contactId];
    unread.clearForContact(contactId);
    delayed.clearForContact(contactId);
    pinned.clearForContact(contactId);
    reactions.clearForContact(contactId);
    transfers.clearForContact(contactId);
    pendingSync.flush(contactId);
    const prefix = `${contactId}:`;
    for (const key of Array.from(pendingQueued)) {
      if (key.startsWith(prefix)) pendingQueued.delete(key);
    }
    for (const key of Array.from(viaOffline)) {
      if (key.startsWith(prefix)) viaOffline.delete(key);
    }
    loadedContacts = new Set([...loadedContacts].filter((id) => id !== contactId));
    oldestReached.delete(contactId);
    newestReached.delete(contactId);
    delete gapNoticesByContact[contactId];
  }

  function clearAll() {
    Object.keys(map).forEach((k) => delete map[k]);
    Object.keys(lastTs).forEach((k) => delete lastTs[k]);
    unread.clearAll();
    delayed.clearAll();
    pinned.clearAll();
    reactions.clearAll();
    transfers.clearAll();
    pendingSync.clearAll();
    pendingQueued.clear();
    tempIds.clear();
    viaOffline.clear();
    Object.keys(gapNoticesByContact).forEach((k) => delete gapNoticesByContact[k]);
    deletedIds = new Set();
    loadedContacts = new Set();
    oldestReached.clear();
    newestReached.clear();
    tailLoads.clear();
    activeChat = null;
  }

  // Seeds unread, delayed-unseen and pending-sync from the core on startup.
  async function hydrate() {
    const [unreadSummary, delayedUnseen, pending] = await Promise.allSettled([
      getUnreadSummary(),
      getDelayedUnseen(),
      getPendingSync(),
    ]);

    if (unreadSummary.status === 'fulfilled') unread.seed(unreadSummary.value);
    else log.error('Failed to load unread summary', unreadSummary.reason);

    if (delayedUnseen.status === 'fulfilled') delayed.seed(delayedUnseen.value);
    else log.error('Failed to load delayed-unseen', delayedUnseen.reason);

    if (pending.status === 'fulfilled') pendingSync.seed(pending.value);
    else log.error('Failed to load pending-sync', pending.reason);
  }

  return {
    hydrate,
    forContact,
    lastTimestampFor,
    loadFor,
    prefetch,
    isLoaded,
    loadOlder,
    loadNewer,
    loadAround,
    isOldestReached,
    isNewestReached,
    append,
    appendSent,
    appendOptimistic,
    appendSentFile,
    appendPendingText,
    dropPendingText,
    trimToTail,
    queuedCount,
    updateStatus,
    updateStatusIfSending,
    markMessagesRead,
    markBundlePublished,
    markFailed,
    retryMessage,
    delayedUnseenFor: delayed.delayedUnseenFor,
    markDelayedSeen: delayed.markDelayedSeen,
    replaceId,
    updateContent,
    markDeleted: removeMessage,
    isDeleted,
    setAutodownloadPath,
    removeLocally: removeMessage,
    restoreLocally: restoreMessage,
    unreadFor: unread.unreadFor,
    unreadCappedFor: unread.unreadCappedFor,
    totalUnread: unread.totalUnread,
    markRead: unread.markRead,
    markAllRead: unread.markAllRead,
    markUnread: unread.markUnread,
    markUnreadFrom: unread.markUnreadFrom,
    isMarkedUnread: unread.isMarkedUnread,
    clearMarkedUnread: unread.clearMarkedUnread,
    enterChat,
    leaveChat,
    firstUnreadFor: unread.firstUnreadFor,
    setFirstUnread: unread.setFirstUnread,
    clearFirstUnread: unread.clearFirstUnread,
    addReaction: reactions.addReaction,
    removeReaction: reactions.removeReaction,
    reactionsFor: reactions.reactionsFor,
    loadPinned: pinned.loadPinned,
    pinnedFor: pinned.pinnedFor,
    applyPinned: pinned.applyPinned,
    setPinnedOptimistic: pinned.setPinnedOptimistic,
    setPendingDelete,
    markMediaReady: transfers.markMediaReady,
    mediaVersionFor: transfers.mediaVersionFor,
    markPendingSync: pendingSync.markPendingSync,
    isPendingSync: pendingSync.isPendingSync,
    isPendingSyncDelete: pendingSync.isPendingSyncDelete,
    pendingSyncCountFor: pendingSync.pendingSyncCountFor,
    flushPendingSync,
    setTransferProgress: transfers.setTransferProgress,
    transferProgressFor: transfers.transferProgressFor,
    clearTransferProgress: transfers.clearTransferProgress,
    markTransferCancelled: transfers.markTransferCancelled,
    clearTransferCancelled: transfers.clearTransferCancelled,
    isTransferCancelled: transfers.isTransferCancelled,
    get hasActiveTransfers() {
      return transfers.hasActive;
    },
    addGapNotice,
    gapNoticesFor,
    clearForContact,
    clearAll,
  };
}

export const messagesState = createMessagesState();
