import type { PendingSyncSnapshot } from '#lib/types.js';
import { flushContact, pendingSyncKey } from '#lib/utils/pendingSync.js';

// Changes made while the peer is offline show a "waiting to sync" clock until
// `offline_queue_drained`. `deleted` is the delete subset, kept as a tombstone.
// Mirrors what the core records, so the clock appears without a round trip.
export function createPendingSync() {
  let sync = $state<Set<string>>(new Set());
  let deleted = $state<Set<string>>(new Set());

  function markPendingSync(contactId: string, messageId: string, isDelete = false) {
    const key = pendingSyncKey(contactId, messageId);
    const next = new Set(sync);
    next.add(key);
    sync = next;
    if (isDelete) {
      const nd = new Set(deleted);
      nd.add(key);
      deleted = nd;
    }
  }

  function isPendingSync(contactId: string, messageId: string): boolean {
    return sync.has(pendingSyncKey(contactId, messageId));
  }

  // Edits/reactions/deletes waiting on the same offline queue as `queued`
  // messages, so the auto-flush timer has to see them move too.
  function pendingSyncCountFor(contactId: string): number {
    const prefix = `${contactId}:`;
    let n = 0;
    for (const key of sync) if (key.startsWith(prefix)) n++;
    return n;
  }

  function isPendingSyncDelete(contactId: string, messageId: string): boolean {
    return deleted.has(pendingSyncKey(contactId, messageId));
  }

  function flush(contactId: string) {
    const result = flushContact({ sync, deleted }, contactId);
    if (result.changed) {
      sync = result.state.sync;
      deleted = result.state.deleted;
    }
  }

  function seed(snapshot: PendingSyncSnapshot) {
    sync = new Set(snapshot.sync);
    deleted = new Set(snapshot.deleted);
  }

  function clearAll() {
    sync = new Set();
    deleted = new Set();
  }

  return {
    markPendingSync,
    isPendingSync,
    pendingSyncCountFor,
    isPendingSyncDelete,
    flush,
    seed,
    clearAll,
  };
}
