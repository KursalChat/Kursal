import { log } from '#lib/utils/log.js';
import { setDelayedUnseen } from '#lib/api/conversation.js';
import { debounceKeyed, cancelKeyed, type TimerMap } from '#lib/utils/timers.js';

const PERSIST_DEBOUNCE_MS = 300;

// Received messages whose sent-time placed them above the live tail (delayed
// offline delivery), so they'd be easy to miss. Persisted per contact,
// cleared once the message is scrolled into view.
export function createDelayedUnseen() {
  let delayedUnseen = $state<Record<string, string[]>>({});
  const timers: TimerMap = new Map();

  function persist(contactId: string) {
    debounceKeyed(timers, contactId, PERSIST_DEBOUNCE_MS, () => {
      void setDelayedUnseen(contactId, delayedUnseen[contactId] ?? []).catch((e) =>
        log.error('Failed to persist delayed-unseen for', contactId, e)
      );
    });
  }

  function add(contactId: string, id: string) {
    const cur = delayedUnseen[contactId] ?? [];
    if (cur.includes(id)) return;
    delayedUnseen = { ...delayedUnseen, [contactId]: [...cur, id] };
    persist(contactId);
  }

  function delayedUnseenFor(contactId: string): string[] {
    return delayedUnseen[contactId] ?? [];
  }

  function markDelayedSeen(contactId: string, id: string) {
    const cur = delayedUnseen[contactId];
    if (!cur || !cur.includes(id)) return;
    delayedUnseen = { ...delayedUnseen, [contactId]: cur.filter((x) => x !== id) };
    persist(contactId);
  }

  function seed(value: Record<string, string[]>) {
    delayedUnseen = value;
  }

  // A pending timer outlives the contact it belongs to and would write state
  // back after the core already dropped it.
  function clearForContact(contactId: string) {
    cancelKeyed(timers, contactId);
    delete delayedUnseen[contactId];
  }

  function clearAll() {
    cancelKeyed(timers);
    delayedUnseen = {};
  }

  return { add, delayedUnseenFor, markDelayedSeen, seed, clearForContact, clearAll };
}
