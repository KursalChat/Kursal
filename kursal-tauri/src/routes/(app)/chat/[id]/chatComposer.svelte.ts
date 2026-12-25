import { tick, untrack } from 'svelte';
import { log } from '#lib/utils/log.js';
import { notifyError } from '#lib/utils/errors.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { settingsState } from '#lib/state/settings.svelte.js';
import { draftsState } from '#lib/state/drafts.svelte.js';
import { pushLayer } from '#lib/state/overlays.svelte.js';
import { editMessage, sendText, sendTypingIndicator } from '#lib/api/messages.js';
import * as haptics from '#lib/utils/haptics.js';
import { messageErrors } from '#lib/state/messageErrors.svelte.js';
import type { MessageResponse } from '#lib/types.js';
import { getMessagePreview, isMessageActionable, MAX_MESSAGE_LENGTH } from './chat-utils';
import type { ChatData } from './chatData.svelte';
import type { ChatScroll } from './chatScroll.svelte';

const TYPING_INTERVAL_MS = 3500;
const MAX_COMPOSER_HEIGHT = 180;

type OfferTextAsFile = (text: string, isDraft: boolean) => Promise<boolean>;

export class ChatComposer {
  inputText = $state('');
  replyingToId = $state<string | null>(null);
  editingId = $state<string | null>(null);
  el = $state<HTMLTextAreaElement | null>(null);
  hostEl = $state<HTMLElement | null>(null);
  height = $state(76);

  replyingPreview = $derived(this.#preview(this.replyingToId));
  editingPreview = $derived(this.#preview(this.editingId));

  #savingIds = $state<string[]>([]);
  // Only the edit being saved is held back; the box stays usable meanwhile.
  savingEdit = $derived(!!this.editingId && this.#savingIds.includes(this.editingId));

  #lastTypingSentAt = 0;
  #data: ChatData;
  #scroll: ChatScroll;
  #offerTextAsFile: OfferTextAsFile;

  constructor(data: ChatData, scroll: ChatScroll, offerTextAsFile: OfferTextAsFile) {
    this.#data = data;
    this.#scroll = scroll;
    this.#offerTextAsFile = offerTextAsFile;

    $effect(() => {
      const id = data.contactId;
      if (!id) return;
      this.inputText = untrack(() => draftsState.get(id));
      this.replyingToId = null;
      this.editingId = null;
      return () => {
        if (this.editingId) return;
        draftsState.set(id, this.inputText);
      };
    });

    $effect(() => {
      const id = data.contactId;
      const text = this.inputText;
      if (!id) return;
      // While editing, inputText holds the edit buffer, not a draft.
      if (untrack(() => this.editingId)) return;
      draftsState.set(id, text);
    });

    // An edit of a deleted message would vanish without an error.
    $effect(() => {
      const id = this.editingId ?? this.replyingToId;
      if (!id || !messagesState.isDeleted(data.contactId, id)) return;
      if (this.editingId) this.cancelEdit();
      else this.cancelReply();
    });

    $effect(() => {
      void this.inputText;
      void tick().then(() => {
        this.resize();
        scroll.stickToBottom();
      });
    });

    // Back drops a pending reply or edit before it leaves the chat. The textarea
    // already handles Escape itself.
    $effect(() => {
      if (!this.replyingToId && !this.editingId) return;
      return pushLayer({
        escape: false,
        onClose: () => (this.editingId ? this.cancelEdit() : this.cancelReply()),
      }).pop;
    });

    $effect(() => {
      const host = this.hostEl;
      if (!host) return;
      const ro = new ResizeObserver(() => (this.height = host.offsetHeight));
      // border-box: the keyboard inset lands on this element's padding, which a
      // content-box observation would not report.
      ro.observe(host, { box: 'border-box' });
      this.height = host.offsetHeight;
      return () => ro.disconnect();
    });
  }

  #preview(id: string | null): string {
    return id ? getMessagePreview(this.#data.messageIndex.get(id)?.content ?? '') : '';
  }

  #focus() {
    void tick().then(() => this.el?.focus());
  }

  resize() {
    const el = this.el;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, MAX_COMPOSER_HEIGHT)}px`;
  }

  onInput = () => {
    this.resize();
    this.#maybeSendTyping();
  };

  #maybeSendTyping() {
    const cid = this.#data.contactId;
    if (!cid) return;
    if (this.editingId || !settingsState.typingIndicators || !this.inputText.trim()) {
      this.#lastTypingSentAt = 0;
      return;
    }
    const now = Date.now();
    if (now - this.#lastTypingSentAt < TYPING_INTERVAL_MS) return;
    this.#lastTypingSentAt = now;
    void sendTypingIndicator(cid, this.replyingToId).catch((e) => {
      log.error('send_typing_indicator failed', e);
    });
  }

  startReply = (msg: MessageResponse) => {
    if (this.editingId) this.cancelEdit();
    this.replyingToId = msg.id;
    this.#focus();
  };

  startEdit = (msg: MessageResponse) => {
    this.editingId = msg.id;
    this.replyingToId = null;
    this.inputText = msg.content;
    this.#focus();
  };

  editLast = () => {
    const list = this.#data.messages;
    for (let i = list.length - 1; i >= 0; i--) {
      const m = list[i];
      if (m.direction === 'sent' && !m.fileDetails && m.content && isMessageActionable(m.status)) {
        this.startEdit(m);
        return;
      }
    }
  };

  cancelEdit = () => {
    this.editingId = null;
    this.inputText = draftsState.get(this.#data.contactId);
  };

  // The chat or the edit can change while a send is in flight.
  #endEdit(cid: string, id: string) {
    if (this.#data.contactId === cid && this.editingId === id) this.cancelEdit();
  }

  cancelReply = () => {
    this.replyingToId = null;
  };

  // The unsent text of the open chat, whatever the box shows while editing.
  get draft(): string {
    return this.editingId ? draftsState.get(this.#data.contactId) : this.inputText;
  }

  setDraft(cid: string, text: string) {
    if (cid === this.#data.contactId && !this.editingId) this.inputText = text;
    draftsState.set(cid, text);
  }

  // Clears the composer once its text went out some other way (as a caption or a file).
  clear(cid: string) {
    this.setDraft(cid, '');
  }

  // Puts text that failed to send back in front of whatever was typed since.
  restore(cid: string, text: string) {
    const current = cid === this.#data.contactId ? this.draft : draftsState.get(cid);
    this.setDraft(cid, current ? `${text}\n${current}` : text);
  }

  send = async () => {
    const cid = this.#data.contactId;
    const text = this.inputText.trim();
    if (!text || !cid) return;
    const editingId = this.editingId;
    if (text.length > MAX_MESSAGE_LENGTH) {
      if (!(await this.#offerTextAsFile(text, !editingId))) return;
      if (editingId) this.#endEdit(cid, editingId);
      else this.clear(cid);
      return;
    }

    if (editingId) {
      await this.#sendEdit(cid, editingId, text);
      return;
    }

    const replyTo = this.replyingToId;
    this.clear(cid);
    this.#lastTypingSentAt = 0;
    this.cancelReply();
    await this.#deliver(cid, text, replyTo);
  };

  // Sends a ready-made text and leaves the draft alone.
  sendQuick = (text: string) => this.#deliver(this.#data.contactId, text, null);

  async #deliver(cid: string, text: string, replyTo: string | null) {
    messagesState.markRead(cid, true);

    // Sending returns to the live tail so the new message lands in view.
    await this.#scroll.returnToLiveTail();

    const pendingId = messagesState.appendPendingText(cid, text, replyTo);
    void haptics.impact('medium');
    void sendText(cid, text, replyTo)
      .then((realId) => messagesState.replaceId(pendingId, cid, realId))
      .catch((e) => {
        void haptics.notify('warning');
        if (!messagesState.dropPendingText(pendingId, cid)) {
          log.error('Send failed after the message was stored:', e);
          return;
        }
        this.restore(cid, text);
        if (cid === this.#data.contactId && !this.editingId) this.replyingToId ??= replyTo;
        notifyError(e, 'chat.conversation.errorSendMessage');
      });
  }

  async #sendEdit(cid: string, id: string, text: string) {
    if (this.#savingIds.includes(id)) return;
    if (this.#data.messageIndex.get(id)?.content === text) {
      this.#endEdit(cid, id);
      return;
    }
    this.#savingIds.push(id);
    try {
      const queuedOffline = await editMessage(cid, id, text);
      messagesState.updateContent(id, cid, text);
      if (queuedOffline) messagesState.markPendingSync(cid, id);
      // Anything typed during the save is a further edit, still to be sent.
      if (this.inputText.trim() === text) this.#endEdit(cid, id);
    } catch (e) {
      messageErrors.fail({ id, contactId: cid }, e, 'chat.conversation.errorEditMessage');
    } finally {
      this.#savingIds = this.#savingIds.filter((x) => x !== id);
    }
  }
}
