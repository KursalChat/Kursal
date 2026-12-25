import type { MessageResponse, UnreadEntry } from '#lib/types.js';
import { log } from '#lib/utils/log.js';
import { sendReadReceipts } from '#lib/api/messages.js';
import {
  markContactRead,
  markContactUnread,
  setContactMarkedUnread,
} from '#lib/api/conversation.js';
import { clearNotificationsFor } from '#lib/state/systemNotify.svelte.js';
import { debounceKeyed, cancelKeyed, type TimerMap } from '#lib/utils/timers.js';

const READ_COMMIT_DEBOUNCE_MS = 400;

interface UnreadDeps {
  list: (contactId: string) => MessageResponse[] | undefined;
  isLoaded: (contactId: string) => boolean;
}

export function createUnread({ list, isLoaded }: UnreadDeps) {
  // Mirrors what the core derives from each read cursor: seeded by `hydrate`, then
  // kept in step as messages arrive. Only the user's own read/unread actions move the cursor.
  let unreadByContact = $state<Record<string, number>>({});
  // Contacts whose count stopped at the core's scan cap, rendered as "99+".
  let unreadCapped = $state<Record<string, boolean>>({});
  // The id of the first message that arrived while the chat wasn't
  // actively viewed. Used to draw a "New messages" separator.
  let firstUnreadByContact = $state<Record<string, string>>({});
  // Conversations the user put back to unread by hand. Reading actions are
  // suppressed for these until the chat is left and reopened, otherwise the
  // at-bottom auto-read would undo the click in the same frame.
  let markedUnread = $state<Set<string>>(new Set());

  const readTimers: TimerMap = new Map();

  function bump(contactId: string) {
    unreadByContact[contactId] = (unreadByContact[contactId] ?? 0) + 1;
  }

  function unreadFor(contactId: string): number {
    return unreadByContact[contactId] ?? 0;
  }

  function unreadCappedFor(contactId: string): boolean {
    return unreadCapped[contactId] === true;
  }

  function totalUnread(): number {
    return Object.values(unreadByContact).reduce((acc, n) => acc + n, 0);
  }

  function commitRead(contactId: string) {
    debounceKeyed(readTimers, contactId, READ_COMMIT_DEBOUNCE_MS, () => {
      void markContactRead(contactId)
        .then((ids) => {
          if (ids.length) return sendReadReceipts(contactId, ids);
        })
        .catch((e) => log.error('Failed to mark read', contactId, e));
    });
  }

  function markRead(contactId: string, force = false) {
    if (!force && markedUnread.has(contactId)) return;
    void clearNotificationsFor(contactId);
    clearMarkedUnread(contactId);
    if (!unreadByContact[contactId]) return;
    unreadByContact[contactId] = 0;
    delete unreadCapped[contactId];
    commitRead(contactId);
  }

  function markAllRead() {
    for (const cid of Object.keys(unreadByContact)) {
      if (!unreadByContact[cid]) continue;
      void clearNotificationsFor(cid);
      unreadByContact[cid] = 0;
      delete unreadCapped[cid];
      commitRead(cid);
    }
    for (const cid of markedUnread) void setContactMarkedUnread(cid, false).catch(() => {});
    markedUnread = new Set();
  }

  // Everything from `messageId` down goes back to unread.
  function applyUnread(contactId: string, fromMessageId: string | null) {
    clearTimeout(readTimers.get(contactId));
    readTimers.delete(contactId);
    void markContactUnread(contactId, fromMessageId)
      .then((entry) => {
        unreadByContact[contactId] = entry.count;
        unreadCapped[contactId] = entry.capped;
        if (entry.firstUnread) firstUnreadByContact[contactId] = entry.firstUnread;
      })
      .catch((e) => log.error('Failed to mark unread', contactId, e));
  }

  function markUnreadFrom(contactId: string, messageId: string) {
    const msgs = list(contactId);
    if (!msgs) return;
    const idx = msgs.findIndex((m) => m.id === messageId);
    if (idx === -1) return;
    let count = 0;
    for (let i = idx; i < msgs.length; i++) if (msgs[i].direction === 'received') count++;
    if (count === 0) return;
    unreadByContact[contactId] = count;
    firstUnreadByContact[contactId] =
      msgs[idx].direction === 'received'
        ? messageId
        : (msgs.slice(idx).find((m) => m.direction === 'received')?.id ?? messageId);
    markedUnread = new Set(markedUnread).add(contactId);
    applyUnread(contactId, firstUnreadByContact[contactId]);
  }

  function markUnread(contactId: string) {
    const msgs = list(contactId) ?? [];
    for (let i = msgs.length - 1; i >= 0; i--) {
      if (msgs[i].direction !== 'received') continue;
      markUnreadFrom(contactId, msgs[i].id);
      return;
    }
    if (isLoaded(contactId)) return;
    // Nothing loaded to anchor a separator to; the core picks the newest received message.
    markedUnread = new Set(markedUnread).add(contactId);
    applyUnread(contactId, null);
  }

  function isMarkedUnread(contactId: string): boolean {
    return markedUnread.has(contactId);
  }

  function clearMarkedUnread(contactId: string) {
    if (!markedUnread.has(contactId)) return;
    const next = new Set(markedUnread);
    next.delete(contactId);
    markedUnread = next;
    void setContactMarkedUnread(contactId, false).catch((e) =>
      log.error('Failed to clear marked-unread', contactId, e)
    );
  }

  function firstUnreadFor(contactId: string): string | null {
    return firstUnreadByContact[contactId] ?? null;
  }

  function setFirstUnread(contactId: string, messageId: string) {
    if (firstUnreadByContact[contactId]) return;
    firstUnreadByContact[contactId] = messageId;
  }

  function clearFirstUnread(contactId: string) {
    if (markedUnread.has(contactId)) return;
    if (!firstUnreadByContact[contactId]) return;
    const next = { ...firstUnreadByContact };
    delete next[contactId];
    firstUnreadByContact = next;
  }

  function seed(entries: UnreadEntry[]) {
    for (const entry of entries) {
      unreadByContact[entry.contactId] = entry.count;
      unreadCapped[entry.contactId] = entry.capped;
      if (entry.firstUnread) firstUnreadByContact[entry.contactId] = entry.firstUnread;
      if (entry.markedUnread) markedUnread = new Set(markedUnread).add(entry.contactId);
    }
  }

  // A pending timer outlives the contact it belongs to and would write state
  // back after the core already dropped it.
  function clearForContact(contactId: string) {
    cancelKeyed(readTimers, contactId);
    delete unreadByContact[contactId];
    delete unreadCapped[contactId];
    delete firstUnreadByContact[contactId];
    markedUnread = new Set([...markedUnread].filter((id) => id !== contactId));
  }

  function clearAll() {
    cancelKeyed(readTimers);
    Object.keys(unreadByContact).forEach((k) => delete unreadByContact[k]);
    Object.keys(unreadCapped).forEach((k) => delete unreadCapped[k]);
    Object.keys(firstUnreadByContact).forEach((k) => delete firstUnreadByContact[k]);
    markedUnread = new Set();
  }

  return {
    bump,
    unreadFor,
    unreadCappedFor,
    totalUnread,
    markRead,
    markAllRead,
    markUnreadFrom,
    markUnread,
    isMarkedUnread,
    clearMarkedUnread,
    firstUnreadFor,
    setFirstUnread,
    clearFirstUnread,
    seed,
    clearForContact,
    clearAll,
  };
}
