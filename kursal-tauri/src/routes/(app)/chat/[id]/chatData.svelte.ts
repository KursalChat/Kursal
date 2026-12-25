import { page } from '$app/state';
import { contactsState } from '#lib/state/contacts.svelte.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { isOnlineStatus } from '#lib/utils/presence.js';
import type { MessageResponse } from '#lib/types.js';
import { buildMessageGroups, sortByOfflineTier } from './chat-grouping';

export class ChatData {
  contactId = $derived(page.params.id ?? '');
  contact = $derived(this.contactId ? contactsState.getById(this.contactId) : null);
  messages = $derived(this.contactId ? messagesState.forContact(this.contactId) : []);
  loading = $derived(
    !!this.contactId && this.messages.length === 0 && !messagesState.isLoaded(this.contactId)
  );
  firstUnreadId = $derived(this.contactId ? messagesState.firstUnreadFor(this.contactId) : null);
  pendingUnread = $derived(this.contactId ? messagesState.unreadFor(this.contactId) : 0);
  gapNotices = $derived(this.contactId ? messagesState.gapNoticesFor(this.contactId) : []);
  terminated = $derived(!!this.contactId && contactsState.isTerminated(this.contactId));
  peerOnline = $derived(
    !!this.contactId && isOnlineStatus(contactsState.connectionStatus[this.contactId])
  );

  messageIndex = $derived.by(() => {
    const byId = new Map<string, MessageResponse>();
    for (const msg of this.messages) byId.set(msg.id, msg);
    return byId;
  });

  // Counted off the separator, not the unread tally: arriving at the bottom
  // clears the tally, but the run it marked is still what you scrolled past.
  unreadRunCount = $derived.by(() => {
    if (!this.firstUnreadId) return 0;
    const idx = this.messages.findIndex((m) => m.id === this.firstUnreadId);
    if (idx === -1) return this.pendingUnread;
    let n = 0;
    for (let i = idx; i < this.messages.length; i++) {
      if (this.messages[i].direction === 'received') n++;
    }
    return n;
  });

  visibleMessages = $derived(sortByOfflineTier(this.messages, this.peerOnline));
  messageGroups = $derived(
    buildMessageGroups(this.visibleMessages, this.peerOnline, this.firstUnreadId)
  );

  keepMountedIds = $derived(
    this.contactId
      ? [
          ...messagesState.pinnedFor(this.contactId).map((m) => m.id),
          ...messagesState.delayedUnseenFor(this.contactId),
        ]
      : []
  );

  // The two offline stages stay apart: 'queued' is still local, waiting for the
  // batch window, 'queued_in_dht' is already published to the mailbox.
  #tally = $derived.by(() => {
    let pendingUpload = 0;
    let inMailbox = 0;
    let lastReceivedTs = 0;
    for (const m of this.messages) {
      if (m.status === 'queued') pendingUpload++;
      else if (m.status === 'queued_in_dht') inMailbox++;
      if (m.direction === 'received') lastReceivedTs = Math.max(lastReceivedTs, m.timestamp);
    }
    return { pendingUpload, inMailbox, lastReceivedTs };
  });
  pendingUploadCount = $derived(this.#tally.pendingUpload);
  inMailboxCount = $derived(this.#tally.inMailbox);
  delayedCount = $derived(
    this.contactId ? messagesState.delayedUnseenFor(this.contactId).length : 0
  );

  #unreadFromTs = $derived(
    this.pendingUnread > 0 && this.firstUnreadId
      ? (this.messageIndex.get(this.firstUnreadId)?.timestamp ?? null)
      : null
  );

  // Needs a received message at or below the anchor to mean anything, and the
  // anchor itself must not already sit inside the unread run.
  canMarkUnread(msg: MessageResponse): boolean {
    const { lastReceivedTs } = this.#tally;
    if (lastReceivedTs === 0 || msg.timestamp > lastReceivedTs) return false;
    return this.#unreadFromTs === null || msg.timestamp < this.#unreadFromTs;
  }
}
