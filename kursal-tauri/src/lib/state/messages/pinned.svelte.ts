import type { MessageResponse } from '#lib/types.js';
import { log } from '#lib/utils/log.js';
import { getPinnedMessages } from '#lib/api/messages.js';

type Find = (contactId: string, messageId: string) => MessageResponse | undefined;

export function createPinned(find: Find) {
  let pinnedByContact = $state<Record<string, MessageResponse[]>>({});

  async function loadPinned(contactId: string) {
    try {
      pinnedByContact[contactId] = await getPinnedMessages(contactId);
    } catch (e) {
      log.error('Failed to load pinned for', contactId, e);
    }
  }

  function pinnedFor(contactId: string): MessageResponse[] {
    return pinnedByContact[contactId] ?? [];
  }

  function applyPinned(contactId: string, messageId: string, pinned: boolean) {
    const msg = find(contactId, messageId);
    if (msg && msg.pinned !== pinned) msg.pinned = pinned;
    void loadPinned(contactId);
  }

  // Reflects a pin/unpin in the UI immediately, without waiting for the backend
  // round-trip + event + refetch. The authoritative `MessagePinned` event later
  // reconciles via applyPinned -> loadPinned. Callers revert this on failure.
  function setPinnedOptimistic(contactId: string, messageId: string, pinned: boolean) {
    const msg = find(contactId, messageId);
    if (msg) msg.pinned = pinned;
    const pins = pinnedByContact[contactId] ? [...pinnedByContact[contactId]] : [];
    const idx = pins.findIndex((m) => m.id === messageId);
    if (pinned) {
      if (idx === -1 && msg) {
        pins.push({ ...msg, pinned: true });
        pins.sort((a, b) => a.timestamp - b.timestamp);
        pinnedByContact[contactId] = pins;
      }
    } else if (idx !== -1) {
      pins.splice(idx, 1);
      pinnedByContact[contactId] = pins;
    }
  }

  function updateContent(contactId: string, messageId: string, content: string) {
    const pin = pinnedByContact[contactId]?.find((m) => m.id === messageId);
    if (!pin) return;
    pin.content = content;
    pin.edited = true;
  }

  function removeEntry(contactId: string, messageId: string) {
    const pins = pinnedByContact[contactId];
    if (pins && pins.some((m) => m.id === messageId)) {
      pinnedByContact[contactId] = pins.filter((m) => m.id !== messageId);
    }
  }

  function clearForContact(contactId: string) {
    delete pinnedByContact[contactId];
  }

  function clearAll() {
    Object.keys(pinnedByContact).forEach((k) => delete pinnedByContact[k]);
  }

  return {
    loadPinned,
    pinnedFor,
    applyPinned,
    setPinnedOptimistic,
    updateContent,
    removeEntry,
    clearForContact,
    clearAll,
  };
}
