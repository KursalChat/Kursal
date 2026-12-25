import {
  Copy,
  Forward,
  Mail,
  Pencil,
  Pin,
  Reply,
  Share,
  Smile,
  TextCursorInput,
  Trash2,
} from '@lucide/svelte';
import { t } from '#lib/i18n/index.js';
import { isMobile } from '#lib/api/window.js';
import type { MenuAction } from '#lib/utils/menu.js';
import type { MessageResponse } from '#lib/types.js';
import type { ChatContext } from './chatContext.svelte';
import { copyMessage, deleteForEveryone, setPinned } from './messageOps';

function canPin(msg: MessageResponse): boolean {
  return !['sending', 'failed', 'queued', 'queued_in_dht'].includes(msg.status);
}

// One list for the desktop "..." menu and the touch menu. Touch has its own
// reaction row and can't select text inline, hence `touch`.
export function messageActions(
  msg: MessageResponse,
  chat: ChatContext,
  touch: boolean,
  pickerAnchor: () => DOMRect | null = () => null
): MenuAction[] {
  const { composer, ui, data, scroll, flash, files } = chat;
  const sent = msg.direction === 'sent';
  const text = !msg.fileDetails && !!msg.content;
  const file = msg.fileDetails?.autodownloadPath
    ? { path: msg.fileDetails.autodownloadPath, filename: msg.fileDetails.filename }
    : null;
  const actions: (MenuAction | false)[] = [
    !touch && {
      id: 'react',
      label: t('chat.bubble.actionReact'),
      icon: Smile,
      run: () => ui.togglePicker(msg, pickerAnchor()),
    },
    {
      id: 'reply',
      label: t('chat.bubble.actionReply'),
      icon: Reply,
      run: () => composer.startReply(msg),
    },
    text && {
      id: 'copy',
      label: t('chat.bubble.actionCopy'),
      icon: Copy,
      run: () => void copyMessage(msg, () => flash.trigger(msg.id)),
    },
    canPin(msg) && {
      id: 'pin',
      label: msg.pinned ? t('chat.bubble.actionUnpin') : t('chat.bubble.actionPin'),
      icon: Pin,
      run: () => setPinned(msg.contactId, msg.id, !msg.pinned),
    },
    data.canMarkUnread(msg) && {
      id: 'unread',
      label: t('chat.bubble.actionMarkUnread'),
      icon: Mail,
      run: () => scroll.markUnreadFrom(msg),
    },
    (text || !!file) && {
      id: 'forward',
      label: t('chat.bubble.actionForward'),
      icon: Forward,
      run: () => {
        if (file) ui.forwardFile = file;
        else ui.forwardContent = msg.content;
      },
    },
    isMobile &&
      !!file && {
        id: 'save',
        label: t('chat.bubble.saveToDevice'),
        icon: Share,
        run: () => void files.saveToDevice(msg),
      },
    touch &&
      text && {
        id: 'select',
        label: t('chat.actionSheet.selectText'),
        icon: TextCursorInput,
        run: () => (ui.selectTextId = msg.id),
      },
    sent &&
      !msg.fileDetails && {
        id: 'edit',
        label: t('chat.bubble.actionEdit'),
        icon: Pencil,
        run: () => composer.startEdit(msg),
      },
    sent && {
      id: 'delete',
      label: t('chat.bubble.actionDelete'),
      icon: Trash2,
      danger: true,
      run: ({ shift }) => void deleteForEveryone(msg, shift),
    },
  ];
  return actions.filter((a): a is MenuAction => !!a);
}
