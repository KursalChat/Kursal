import type { MessageResponse } from '#lib/types.js';

type Reaction = { emoji: string; userIds: string[] };

const keyOf = (contactId: string, messageId: string) => `${contactId}:${messageId}`;

export function createReactions() {
  let reactions = $state<Record<string, Reaction[]>>({});

  function ingest(m: MessageResponse) {
    if (!m.reactions || m.reactions.length === 0) return;
    const grouped: Record<string, Reaction> = {};
    m.reactions.forEach((r) => {
      if (!grouped[r.emoji]) grouped[r.emoji] = { emoji: r.emoji, userIds: [] };
      if (!grouped[r.emoji].userIds.includes(r.userId)) {
        grouped[r.emoji].userIds.push(r.userId);
      }
    });
    reactions[keyOf(m.contactId, m.id)] = Object.values(grouped);
  }

  function rename(contactId: string, oldId: string, newId: string) {
    const oldKey = keyOf(contactId, oldId);
    if (!reactions[oldKey]) return;
    reactions[keyOf(contactId, newId)] = reactions[oldKey];
    const copy = { ...reactions };
    delete copy[oldKey];
    reactions = copy;
  }

  function addReaction(messageId: string, contactId: string, emoji: string, userId: string) {
    const key = keyOf(contactId, messageId);
    const current = reactions[key] ?? [];
    const index = current.findIndex((r) => r.emoji === emoji);
    if (index >= 0) {
      if (!current[index].userIds.includes(userId)) {
        current[index].userIds.push(userId);
      }
    } else {
      current.push({ emoji, userIds: [userId] });
    }
    reactions[key] = [...current];
  }

  function removeReaction(messageId: string, contactId: string, emoji: string, userId: string) {
    const key = keyOf(contactId, messageId);
    let current = reactions[key] ?? [];
    const index = current.findIndex((r) => r.emoji === emoji);
    if (index >= 0) {
      current[index].userIds = current[index].userIds.filter((u) => u !== userId);

      if (current[index].userIds.length === 0) {
        current = current.filter((r) => r.emoji !== emoji);
      } else {
        current = [...current];
      }
      reactions[key] = current;
    }
  }

  function reactionsFor(messageId: string, contactId: string): Reaction[] {
    return reactions[keyOf(contactId, messageId)] ?? [];
  }

  function clearForContact(contactId: string) {
    const prefix = `${contactId}:`;
    Object.keys(reactions)
      .filter((k) => k.startsWith(prefix))
      .forEach((k) => delete reactions[k]);
  }

  function clearAll() {
    Object.keys(reactions).forEach((k) => delete reactions[k]);
  }

  return {
    ingest,
    rename,
    addReaction,
    removeReaction,
    reactionsFor,
    clearForContact,
    clearAll,
  };
}
