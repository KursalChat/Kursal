import { getContext, setContext, tick } from 'svelte';
import { messagesState } from '#lib/state/messages.svelte.js';
import type { flashSet } from '#lib/utils/flash.svelte.js';
import type { MessageResponse } from '#lib/types.js';
import { mediaKindFromFilename, mediaUrl } from './chat-utils';
import type { ChatData } from './chatData.svelte';
import type { ChatScroll } from './chatScroll.svelte';
import type { ChatComposer } from './chatComposer.svelte';
import type { ChatFiles } from './chatFiles.svelte';
import type { ChatSearch } from './chatSearch.svelte';
import type { ChatQueue } from './chatQueue.svelte';
import type { ChatAudio } from './chatAudio.svelte';

export interface MediaItem {
  src: string;
  path: string;
  kind: 'image' | 'video';
  filename: string;
  msg: MessageResponse;
}

export interface ForwardFile {
  path: string;
  filename: string;
}

export interface MenuRequest {
  msgId: string;
  x: number;
  y: number;
  flipY?: number;
  align?: 'start' | 'end';
  anchor?: HTMLElement | null;
}

type ChatModal = 'profile' | 'security' | 'connection';

// Which chat overlay is open, and for which message.
export class ChatUi {
  hoveredId = $state<string | null>(null);
  // Only messages created after the chat opened get the entrance animation.
  openedAt = $state(Date.now());
  emoji = $state<{ msgId: string; anchor: DOMRect | null } | null>(null);
  menu = $state<MenuRequest | null>(null);
  forwardContent = $state<string | null>(null);
  forwardFile = $state<ForwardFile | null>(null);
  selectTextId = $state<string | null>(null);
  // The viewer walks a single batch (the stack it was opened from, or one image), not all chat media.
  media = $state<{ items: MediaItem[]; index: number } | null>(null);
  modal = $state<ChatModal | null>(null);
  verifyJustPaired = $state(false);
  bannerDismissed = $state<Record<string, boolean>>({});

  #lastFocused: HTMLElement | null = null;

  openModal = (kind: ChatModal) => {
    this.#lastFocused = document.activeElement as HTMLElement | null;
    this.modal = kind;
  };

  closeModal = () => {
    this.modal = null;
    this.verifyJustPaired = false;
    void tick().then(() => this.#lastFocused?.focus());
  };

  // The page outlives a chat switch, and nothing opened for one contact may carry over to the next.
  enterChat() {
    this.openedAt = Date.now();
    this.emoji = null;
    this.menu = null;
    this.forwardContent = null;
    this.forwardFile = null;
    this.selectTextId = null;
    this.media = null;
    this.modal = null;
    this.verifyJustPaired = false;
  }

  togglePicker = (msg: MessageResponse, anchor: DOMRect | null) => {
    this.emoji = this.emoji?.msgId === msg.id ? null : { msgId: msg.id, anchor };
  };

  closePicker = () => {
    this.emoji = null;
  };

  openMenu = (msg: MessageResponse, at: Omit<MenuRequest, 'msgId'>) => {
    this.menu = { msgId: msg.id, ...at };
  };

  closeMenu = () => {
    this.menu = null;
  };

  openMedia(items: MediaItem[], index: number) {
    if (index < 0 || index >= items.length) return;
    this.media = { items, index };
  }

  stepMedia = (delta: number) => {
    const m = this.media;
    if (!m) return;
    const index = m.index + delta;
    if (index >= 0 && index < m.items.length) this.media = { ...m, index };
  };
}

export function mediaItemFor(m: MessageResponse): MediaItem | null {
  const fd = m.fileDetails;
  if (!fd?.autodownloadPath) return null;
  const kind = mediaKindFromFilename(fd.filename);
  if (kind !== 'image' && kind !== 'video') return null;
  return {
    src: mediaUrl(fd.autodownloadPath, messagesState.mediaVersionFor(m.contactId, m.id)),
    path: fd.autodownloadPath,
    kind,
    filename: fd.filename,
    msg: m,
  };
}

export interface ChatContext {
  data: ChatData;
  scroll: ChatScroll;
  composer: ChatComposer;
  files: ChatFiles;
  search: ChatSearch;
  queue: ChatQueue;
  audio: ChatAudio;
  ui: ChatUi;
  // Bubbles flash a check after copy or save, since the menu that ran it is gone.
  flash: ReturnType<typeof flashSet>;
}

const KEY = Symbol('chat');

export function setChatContext(ctx: ChatContext) {
  setContext(KEY, ctx);
}

export function getChatContext(): ChatContext {
  return getContext<ChatContext>(KEY);
}
