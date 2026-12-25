import { goto } from '$app/navigation';
import { page } from '$app/state';
import { Pin, Check, Mail, Pencil, Bell, BellOff, Archive, Ban, Trash2 } from '@lucide/svelte';
import { contactsState } from '#lib/state/contacts.svelte.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { pinnedConvosState } from '#lib/state/pinnedConvos.svelte.js';
import { archivedConvosState } from '#lib/state/archivedConvos.svelte.js';
import { draftsState } from '#lib/state/drafts.svelte.js';
import { notifications } from '#lib/state/notifications.svelte.js';
import { confirmDialog } from '#lib/state/confirm.svelte.js';
import { removeContact, setContactBlocked } from '#lib/api/contacts.js';
import { notifyError } from '#lib/utils/errors.js';
import { t } from '#lib/i18n/index.js';
import type { ContactResponse } from '#lib/types.js';
import type { MenuAction } from './menu.js';

export function notifyContactAdded(contact: ContactResponse, path = `/chat/${contact.userId}`) {
  notifications.push(t('notifications.contactAdded', { name: contact.displayName }), 'success', {
    action: { label: t('notifications.openChat'), onClick: () => void goto(path) },
    duration: 8000,
  });
}

export function toggleRead(userId: string) {
  if (messagesState.unreadFor(userId) > 0) {
    messagesState.markRead(userId, true);
    return;
  }
  messagesState.markUnread(userId);
}

export function togglePinned(userId: string) {
  pinnedConvosState.toggle(userId);
}

export function toggleArchived(userId: string) {
  archivedConvosState.toggle(userId);
}

export async function toggleBlocked(userId: string) {
  const c = contactsState.getById(userId);
  if (!c) return;
  const willBlock = !c.blocked;
  const ok = await confirmDialog({
    title: t(willBlock ? 'profile.blockConfirmTitle' : 'profile.unblockConfirmTitle', {
      name: c.displayName,
    }),
    message: t(willBlock ? 'profile.blockConfirmMessage' : 'profile.unblockConfirmMessage'),
    tone: 'warning',
    confirmLabel: t(willBlock ? 'profile.blockConfirmLabel' : 'profile.unblockConfirmLabel'),
  });
  if (!ok) return;
  try {
    await setContactBlocked(userId, willBlock);
    contactsState.upsert({ ...c, blocked: willBlock });
  } catch (e) {
    notifyError(e, willBlock ? 'profile.errorBlock' : 'profile.errorUnblock');
  }
}

export async function deleteContact(userId: string) {
  const c = contactsState.getById(userId);
  const ok = await confirmDialog({
    title: t('layout.contactMenu.deleteTitle'),
    message: t('layout.contactMenu.deleteMessage', { name: c?.displayName ?? '' }),
    confirmLabel: t('layout.contactMenu.deleteConfirm'),
    tone: 'danger',
  });
  if (!ok) return;
  try {
    await removeContact(userId);
    void forgetContact(userId);
  } catch (e) {
    notifyError(e, 'profile.errorRemove');
  }
}

export async function forgetContact(userId: string) {
  contactsState.remove(userId);
  messagesState.clearForContact(userId);
  pinnedConvosState.remove(userId);
  archivedConvosState.remove(userId);
  if (page.params.id === userId) await goto('/', { replace: true });
  // An open chat saves its draft once more as it closes.
  draftsState.clear(userId);
}

export function contactActions(userId: string, onRename: () => void): MenuAction[] {
  const pinned = pinnedConvosState.has(userId);
  const unread = messagesState.unreadFor(userId) > 0;
  const muted = contactsState.isMuted(userId);
  const archived = archivedConvosState.has(userId);
  const blocked = !!contactsState.getById(userId)?.blocked;

  return [
    {
      id: 'pin',
      label: t(pinned ? 'layout.contactMenu.unpin' : 'layout.contactMenu.pin'),
      icon: Pin,
      run: () => togglePinned(userId),
    },
    {
      id: 'read',
      label: t(unread ? 'layout.contactMenu.markRead' : 'layout.contactMenu.markUnread'),
      icon: unread ? Check : Mail,
      run: () => toggleRead(userId),
    },
    { id: 'rename', label: t('layout.contactMenu.rename'), icon: Pencil, run: onRename },
    {
      id: 'mute',
      label: t(muted ? 'layout.contactMenu.unmute' : 'layout.contactMenu.mute'),
      icon: muted ? Bell : BellOff,
      run: () =>
        void contactsState
          .setMuted(userId, !muted)
          .catch((e) => notifyError(e, muted ? 'profile.errorUnmute' : 'profile.errorMute')),
    },
    {
      id: 'archive',
      label: t(archived ? 'layout.contactMenu.unarchive' : 'layout.contactMenu.archive'),
      icon: Archive,
      run: () => toggleArchived(userId),
    },
    {
      id: 'block',
      label: t(blocked ? 'layout.contactMenu.unblock' : 'layout.contactMenu.block'),
      icon: Ban,
      danger: true,
      run: () => void toggleBlocked(userId),
    },
    {
      id: 'delete',
      label: t('layout.contactMenu.delete'),
      icon: Trash2,
      danger: true,
      run: () => void deleteContact(userId),
    },
  ];
}
