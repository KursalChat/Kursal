import { t } from '#lib/i18n/index.js';
import { notifyError } from '#lib/utils/errors.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { profileState } from '#lib/state/profile.svelte.js';
import { messageErrors } from '#lib/state/messageErrors.svelte.js';
import { confirmDialog } from '#lib/state/confirm.svelte.js';
import {
  addReaction,
  deleteLocalMessage,
  deleteMessage,
  pinMessage,
  removeReaction,
} from '#lib/api/messages.js';
import * as haptics from '#lib/utils/haptics.js';
import { copyText } from '#lib/utils/clipboard.js';
import type { MessageResponse } from '#lib/types.js';

export async function deleteForEveryone(msg: MessageResponse, skipConfirmation = false) {
  if (!skipConfirmation) {
    const confirmed = await confirmDialog({
      title: t('chat.conversation.deleteForEveryoneTitle'),
      message: t('chat.conversation.deleteForEveryoneMessage'),
      confirmLabel: t('chat.conversation.deleteConfirm'),
      tone: 'danger',
    });
    if (!confirmed) return;
  }
  const { id, contactId } = msg;
  messagesState.setPendingDelete(id, true);
  try {
    const queuedOffline = await deleteMessage(contactId, id);
    messagesState.setPendingDelete(id, false);
    if (queuedOffline) messagesState.markPendingSync(contactId, id, true);
    else messagesState.markDeleted(id, contactId);
  } catch (e) {
    messagesState.setPendingDelete(id, false);
    messageErrors.fail(msg, e, 'chat.conversation.errorDeleteMessage');
  }
}

export async function deleteLocally(msg: MessageResponse) {
  messagesState.removeLocally(msg.id, msg.contactId);
  void haptics.impact('light');
  try {
    await deleteLocalMessage(msg.contactId, msg.id);
  } catch (e) {
    messagesState.restoreLocally(msg);
    messageErrors.fail(msg, e, 'chat.conversation.errorDeleteMessage');
  }
}

// The backend reuses the same MessageId (status flips back to sending), so a
// duplicate arrival collapses to one message: no delete-and-resend.
export async function retry(msg: MessageResponse) {
  void haptics.impact('medium');
  await messagesState.retryMessage(msg.contactId, msg.id);
}

export async function toggleReaction(msg: MessageResponse, emoji: string) {
  void haptics.select();
  const me = profileState.userId || '';
  const { id, contactId } = msg;
  try {
    const mine = messagesState
      .reactionsFor(id, contactId)
      .find((r) => r.emoji === emoji)
      ?.userIds.includes(me);
    let queuedOffline: boolean;
    if (mine) {
      queuedOffline = await removeReaction(contactId, id, emoji);
      messagesState.removeReaction(id, contactId, emoji, me);
    } else {
      queuedOffline = await addReaction(contactId, id, emoji);
      messagesState.addReaction(id, contactId, emoji, me);
    }
    if (queuedOffline) messagesState.markPendingSync(contactId, id);
  } catch (e) {
    messageErrors.fail(msg, e, 'chat.conversation.errorReact');
  }
}

export async function copyMessage(msg: MessageResponse, onCopied: () => void) {
  await copyText(msg.content, {
    flash: { trigger: onCopied },
    errorKey: 'chat.conversation.errorCopy',
  });
}

export function setPinned(contactId: string, id: string, pinned: boolean) {
  messagesState.setPinnedOptimistic(contactId, id, pinned);
  void pinMessage(contactId, id, pinned).catch((e) => {
    messagesState.setPinnedOptimistic(contactId, id, !pinned);
    notifyError(e, pinned ? 'chat.conversation.errorPin' : 'chat.conversation.errorUnpin');
  });
}
