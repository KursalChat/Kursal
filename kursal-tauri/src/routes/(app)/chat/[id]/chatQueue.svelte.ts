import { untrack } from 'svelte';
import { log } from '#lib/utils/log.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { flushOffline } from '#lib/api/messages.js';
import { notifyError } from '#lib/utils/errors.js';
import type { ChatData } from './chatData.svelte';

const OFFLINE_FLUSH_DELAY = 5000;

// The backend already retries offline sends on its own (on reconnect, every 10
// min, across restarts). These only nudge it to republish sooner.
export class ChatQueue {
  flushing = $state(false);

  constructor(data: ChatData) {
    // Reactions, edits and deletes ride the same queue but aren't messages, so
    // they only show as "waiting to sync" markers. Both feed the idle timer.
    const activity = $derived(
      data.contactId
        ? data.pendingUploadCount + messagesState.pendingSyncCountFor(data.contactId)
        : 0
    );

    // The backend's own reconnect flush is threshold-gated, so a short queue
    // could otherwise sit untouched after the peer comes back.
    $effect(() => {
      if (!data.peerOnline || !data.contactId) return;
      const cid = data.contactId;
      untrack(() => this.#autoFlush(cid));
    });

    $effect(() => {
      const leaving = data.contactId;
      return () => this.#autoFlush(leaving);
    });

    // Every new queued item restarts the timer, so a burst uploads as one batch.
    $effect(() => {
      const cid = data.contactId;
      if (!cid || activity === 0) return;
      const timer = setTimeout(() => void this.flush(cid), OFFLINE_FLUSH_DELAY);
      return () => clearTimeout(timer);
    });

    $effect(() => {
      const onVisibility = () => {
        if (document.visibilityState === 'hidden') this.#autoFlush(data.contactId);
      };
      document.addEventListener('visibilitychange', onVisibility);
      return () => document.removeEventListener('visibilitychange', onVisibility);
    });
  }

  flush = async (cid: string) => {
    if (!cid || this.flushing) return;
    this.flushing = true;
    try {
      await flushOffline(cid);
    } catch (e) {
      notifyError(e, 'chat.offlineQueue.retryError');
    } finally {
      this.flushing = false;
    }
  };

  #autoFlush(cid: string) {
    if (!cid || this.flushing) return;
    if (messagesState.queuedCount(cid) + messagesState.pendingSyncCountFor(cid) === 0) return;
    void flushOffline(cid).catch((e) => log.error('Auto-flush failed', cid, e));
  }
}
