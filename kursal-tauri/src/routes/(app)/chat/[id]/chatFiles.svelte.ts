import { untrack } from 'svelte';
import { stat } from '@tauri-apps/plugin-fs';
import { t } from '#lib/i18n/index.js';
import { log } from '#lib/utils/log.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { notifications } from '#lib/state/notifications.svelte.js';
import { messageErrors } from '#lib/state/messageErrors.svelte.js';
import { onEvent } from '#lib/api/events.js';
import { winstonTips } from '#lib/state/winstonTips.svelte.js';
import { shareIntentState } from '#lib/state/shareIntent.svelte.js';
import { confirmDialog } from '#lib/state/confirm.svelte.js';
import { acceptFileOffer, cancelFileTransfer, sendFileOffer, sendText } from '#lib/api/messages.js';
import { isMobile } from '#lib/api/window.js';
import {
  discardStaged,
  exportToDevice,
  pickFilesForSend,
  prepareOfferFromBytes,
  prepareOfferFromFile,
  prepareOfferSourcePath,
  resolveAcceptDestination,
  type PickerMode,
  type PreparedFile,
} from '#lib/utils/file-transfer-paths.js';
import { notifyError, parseError } from '#lib/utils/errors.js';
import type { flashSet } from '#lib/utils/flash.svelte.js';
import type { MessageResponse, SharePayload } from '#lib/types.js';
import { isTransferDone, MAX_MESSAGE_LENGTH } from './chat-utils';
import type { ChatData } from './chatData.svelte';
import type { ChatComposer } from './chatComposer.svelte';

type OfferState = 'idle' | 'accepting' | 'accepted';

interface PendingFile extends PreparedFile {
  sizeBytes: number;
  payloadId?: string;
}

interface Batch {
  files: PendingFile[];
  shareCaption: string;
  // The draft that became one of the files, handed back when the send is cancelled.
  fileDraft: string;
}

const COMPLETED_RESET_MS = 8000;

export class ChatFiles {
  sending = $state(false);
  offerState = $state<Record<string, OfferState>>({});
  attachOpen = $state(false);
  dragging = $state(false);

  // Keyed by contact: the page outlives a chat switch, and a slow pick can end
  // after one, so files stay with the contact they were added for.
  #batches = $state<Record<string, Batch>>({});
  // Several shares can be staged into one composer, so every claimed payload is
  // tracked until the files are sent or dropped.
  #sharePayloadIds: string[] = [];
  #completedTimers = new Map<string, ReturnType<typeof setTimeout>>();
  #data: ChatData;
  #composer: ChatComposer;
  #flash: ReturnType<typeof flashSet>;

  constructor(data: ChatData, composer: ChatComposer, flash: ReturnType<typeof flashSet>) {
    this.#data = data;
    this.#composer = composer;
    this.#flash = flash;

    // Picks up a payload the share sheet handed over, once this chat is the one
    // the user chose. Files were already staged on disk by the native side.
    $effect(() => {
      const id = data.contactId;
      if (!id || !shareIntentState.head) return;
      const payload = shareIntentState.claim(id);
      if (payload) untrack(() => this.#applySharePayload(id, payload));
    });

    $effect(() => {
      for (const [msgId, st] of Object.entries(this.offerState)) {
        if (st !== 'accepted' || this.#completedTimers.has(msgId)) continue;
        if (!isTransferDone(messagesState.transferProgressFor(msgId))) continue;
        const timer = setTimeout(() => {
          this.offerState[msgId] = 'idle';
          this.#completedTimers.delete(msgId);
        }, COMPLETED_RESET_MS);
        this.#completedTimers.set(msgId, timer);
      }
    });

    $effect(() => this.#listenForDrops());

    $effect(() =>
      onEvent('file_transfer_failed', (p) => {
        if (this.offerState[p.transferId]) this.offerState[p.transferId] = 'idle';
      })
    );

    $effect(() => () => {
      for (const timer of this.#completedTimers.values()) clearTimeout(timer);
      this.#completedTimers.clear();
      if (this.sending) return;
      for (const cid of Object.keys(this.#batches)) this.#discardBatch(cid);
    });
  }

  get pending(): PendingFile[] {
    return this.#batches[this.#data.contactId]?.files ?? [];
  }

  // A draft that is itself the file would be refused as a caption for its length.
  get initialCaption(): string {
    const batch = this.#batches[this.#data.contactId];
    const draft = batch?.fileDraft ? '' : this.#composer.draft.trim();
    return [batch?.shareCaption.trim(), draft].filter(Boolean).join('\n');
  }

  #add(cid: string, files: PendingFile[], shareCaption = '', fileDraft = '') {
    const batch = this.#batches[cid] ?? { files: [], shareCaption: '', fileDraft: '' };
    const known = new Set(batch.files.map((f) => f.backendPath));
    const added = files.filter((f) => !known.has(f.backendPath));
    if (!added.length) return;
    this.#batches[cid] = {
      files: [...batch.files, ...added],
      shareCaption: [batch.shareCaption, shareCaption].filter(Boolean).join('\n'),
      fileDraft: fileDraft || batch.fileDraft,
    };
  }

  #drop(cid: string, backendPath: string) {
    const batch = this.#batches[cid];
    if (!batch) return;
    const files = batch.files.filter((f) => f.backendPath !== backendPath);
    if (!files.length) {
      delete this.#batches[cid];
      return;
    }
    const shared = files.some((f) => f.payloadId);
    this.#batches[cid] = { ...batch, files, shareCaption: shared ? batch.shareCaption : '' };
  }

  #discardBatch(cid: string) {
    for (const f of this.#batches[cid]?.files ?? []) {
      if (f.staged) void discardStaged(f.backendPath);
    }
    delete this.#batches[cid];
    this.#releaseSharedFiles();
  }

  async #stage(cid: string, files: PreparedFile[], fileDraft = '') {
    if (!cid || !files.length) return;
    const sized = await Promise.all(
      files.map(async (file) => {
        let sizeBytes = 0;
        try {
          sizeBytes = Number((await stat(file.backendPath)).size ?? 0);
        } catch {
          sizeBytes = 0;
        }
        return { ...file, sizeBytes };
      })
    );
    this.#add(cid, sized, '', fileDraft);
  }

  pasteImage = async (blob: Blob, ext: string) => {
    const cid = this.#data.contactId;
    try {
      const bytes = new Uint8Array(await blob.arrayBuffer());
      await this.#stage(cid, [await prepareOfferFromBytes(bytes, `pasted-image.${ext}`)]);
    } catch (e) {
      notifyError(e, 'chat.conversation.errorPasteImage');
    }
  };

  // Text past the limit can't be sent as a message: ask, then stage it as a
  // .txt attachment. Returns whether the file was staged.
  offerTextAsFile = async (text: string, isDraft = false): Promise<boolean> => {
    const cid = this.#data.contactId;
    const ok = await confirmDialog({
      title: t('chat.conversation.tooLongTitle'),
      message: t('chat.conversation.tooLongMessage', {
        length: text.length,
        max: MAX_MESSAGE_LENGTH,
      }),
      confirmLabel: t('chat.conversation.tooLongConfirm'),
    });
    if (!ok) return false;
    try {
      const bytes = new TextEncoder().encode(text);
      const file = await prepareOfferFromBytes(bytes, 'message.txt');
      await this.#stage(cid, [file], isDraft ? text : '');
      return true;
    } catch (e) {
      notifyError(e, 'chat.conversation.errorPasteText');
      return false;
    }
  };

  openAttach = () => {
    if (isMobile) this.attachOpen = true;
    else void this.pick();
  };

  pick = async (mode?: PickerMode) => {
    const cid = this.#data.contactId;
    try {
      await this.#stage(cid, await pickFilesForSend(mode));
    } catch (e) {
      notifyError(e, 'chat.conversation.errorOpenFile');
    }
  };

  picked = async (files: File[]) => {
    const cid = this.#data.contactId;
    try {
      const prepared = await Promise.all(
        files.map((f, i) =>
          prepareOfferFromFile(f, `capture-${i + 1}.${f.type.split('/')[1] ?? 'bin'}`)
        )
      );
      await this.#stage(cid, prepared);
    } catch (e) {
      notifyError(e, 'chat.conversation.errorOpenFile');
    }
  };

  async #dropped(paths: string[]) {
    const cid = this.#data.contactId;
    if (!paths?.length || !cid) return;
    try {
      await this.#stage(cid, await Promise.all(paths.map((p) => prepareOfferSourcePath(p))));
    } catch (e) {
      notifyError(e, 'chat.conversation.errorPrepareFile');
    }
  }

  #listenForDrops() {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void (async () => {
      try {
        const { getCurrentWebview } = await import('@tauri-apps/api/webview');
        const fn = await getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === 'enter' || p.type === 'over') {
            this.dragging = true;
          } else if (p.type === 'leave') {
            this.dragging = false;
          } else if (p.type === 'drop') {
            this.dragging = false;
            void this.#dropped((p as { paths?: string[] }).paths ?? []);
          }
        });
        if (disposed) fn();
        else unlisten = fn;
      } catch (e) {
        log.warn('Drag/drop not available:', e);
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  // Caption rides along with a file offer but is sent as its own text message.
  #sendCaption(cid: string, text: string) {
    const pendingId = messagesState.appendPendingText(cid, text);
    void sendText(cid, text, null)
      .then((realId) => messagesState.replaceId(pendingId, cid, realId))
      .catch((e) => {
        if (!messagesState.dropPendingText(pendingId, cid)) {
          log.error('Caption send failed after the message was stored:', e);
          return;
        }
        this.#composer.restore(cid, text);
        notifyError(e, 'chat.conversation.errorSendMessage');
      });
  }

  #confirmUnstripped(filename: string): Promise<boolean> {
    return confirmDialog({
      title: t('chat.conversation.unstrippedTitle'),
      message: t('chat.conversation.unstrippedMessage', { filename }),
      detail: t('chat.conversation.unstrippedDetail'),
      confirmLabel: t('chat.conversation.unstrippedConfirm'),
      cancelLabel: t('chat.conversation.unstrippedCancel'),
      tone: 'warning',
    });
  }

  // Null when the user would rather not send a file whose metadata can't be removed.
  async #offer(cid: string, file: PendingFile): Promise<[string, number, string] | null> {
    try {
      return await sendFileOffer(cid, file.backendPath);
    } catch (e) {
      if (parseError(e).code !== 'unstrippable_image') throw e;
      if (!(await this.#confirmUnstripped(file.filename))) return null;
      return await sendFileOffer(cid, file.backendPath, true);
    }
  }

  confirmSend = async (caption = '') => {
    const cid = this.#data.contactId;
    const files = this.pending;
    if (!files.length || !cid || this.sending) return;
    const text = caption.trim();
    if (text.length > MAX_MESSAGE_LENGTH) {
      notifications.push(
        t('chat.conversation.errorMessageTooLong', {
          length: text.length,
          max: MAX_MESSAGE_LENGTH,
        }),
        'error'
      );
      return;
    }
    messagesState.markRead(cid, true);
    this.sending = true;
    let sent = 0;
    try {
      for (const file of files) {
        // The core moves staged bytes out of the pending dir, so the preview
        // has to point at the copy it kept, not the path we handed it.
        const offer = await this.#offer(cid, file);
        if (offer) {
          sent += 1;
          messagesState.appendSentFile(cid, offer, file.filename, file.backendPath);
        } else if (file.staged) {
          void discardStaged(file.backendPath);
        }
        this.#drop(cid, file.backendPath);
      }
      if (sent) {
        if (text) this.#sendCaption(cid, text);
        this.#composer.clear(cid);
        winstonTips.show('fileOffer');
      } else {
        this.#composer.setDraft(cid, text);
      }
      this.#releaseSharedFiles();
    } catch (e) {
      notifyError(e, 'chat.conversation.errorSendFile');
    } finally {
      this.sending = false;
    }
  };

  cancelSend = (caption = '') => {
    const cid = this.#data.contactId;
    if (!cid || this.sending) return;
    const fileDraft = this.#batches[cid]?.fileDraft;
    this.#composer.setDraft(cid, [fileDraft, caption].filter(Boolean).join('\n'));
    this.#discardBatch(cid);
  };

  remove = (backendPath: string) => {
    if (this.sending) return;
    const file = this.pending.find((f) => f.backendPath === backendPath);
    if (file?.staged) void discardStaged(backendPath);
    this.#drop(this.#data.contactId, backendPath);
    this.#releaseSharedFiles();
  };

  #applySharePayload(cid: string, payload: SharePayload) {
    const text = payload.text?.trim() ?? '';

    if (!payload.files.length) {
      const { draft } = this.#composer;
      if (text) this.#composer.setDraft(cid, draft ? `${draft}\n${text}` : text);
      void shareIntentState.release(payload.id);
      return;
    }

    const files = payload.files.map((f) => ({
      backendPath: f.path,
      filename: f.filename,
      sizeBytes: f.sizeBytes,
      payloadId: payload.id,
    }));
    this.#sharePayloadIds = [...this.#sharePayloadIds, payload.id];
    this.#add(cid, files, text);
    this.#releaseSharedFiles();
  }

  // Releasing a payload deletes its staged files, so only payloads with no file
  // left in the composer are freed: a share claimed mid-send keeps its files.
  #releaseSharedFiles() {
    const held = new Set(
      Object.values(this.#batches).flatMap((b) => b.files.map((f) => f.payloadId))
    );
    const released = this.#sharePayloadIds.filter((id) => !held.has(id));
    this.#sharePayloadIds = this.#sharePayloadIds.filter((id) => held.has(id));
    for (const id of released) void shareIntentState.release(id);
  }

  accept = async (msg: MessageResponse) => {
    if (!this.#data.contactId || !msg.fileDetails) return;
    const st = this.offerState[msg.id];
    if (st === 'accepting' || st === 'accepted') return;
    this.offerState[msg.id] = 'accepting';
    messagesState.clearTransferCancelled(msg.id);
    try {
      const savePath = await resolveAcceptDestination(
        msg.contactId,
        msg.id,
        msg.fileDetails.filename,
        msg.fileDetails.sizeBytes
      );
      if (!savePath) {
        this.offerState[msg.id] = 'idle';
        return;
      }
      await acceptFileOffer(msg.contactId, msg.id, savePath);
      this.offerState[msg.id] = 'accepted';
    } catch (e) {
      this.offerState[msg.id] = 'idle';
      const err = parseError(e);
      messageErrors.report(
        msg,
        err.code === 'insufficient_space'
          ? t('chat.conversation.errorNoSpace')
          : err.code === 'file_offer_not_found'
            ? t('fileTransfer.transferRevoked')
            : t('chat.conversation.errorAcceptFile', { error: err.message })
      );
      log.error('Accept file offer failed', e);
    }
  };

  acceptAll = async (msgs: MessageResponse[]) => {
    if (!this.#data.contactId) return;
    const items = msgs.filter((m) => m.fileDetails && this.offerState[m.id] !== 'accepting');
    if (items.length === 0) return;

    for (const msg of items) this.offerState[msg.id] = 'accepting';

    let failed = 0;
    for (const msg of items) {
      try {
        const fd = msg.fileDetails!;
        const savePath = await resolveAcceptDestination(
          msg.contactId,
          msg.id,
          fd.filename,
          fd.sizeBytes
        );
        if (!savePath) {
          this.offerState[msg.id] = 'idle';
          continue;
        }
        messagesState.clearTransferCancelled(msg.id);
        await acceptFileOffer(msg.contactId, msg.id, savePath);
        this.offerState[msg.id] = 'accepted';
      } catch (e) {
        failed += 1;
        this.offerState[msg.id] = 'idle';
        log.error('Download all: accept failed', e);
      }
    }
    if (failed > 0) {
      notifications.push(t('chat.conversation.errorDownloadAll', { count: failed }), 'error');
    }
  };

  // Downloads never prompt, so this is how a file leaves the app: the only
  // route out on mobile, where app storage isn't browsable.
  saveToDevice = async (msg: MessageResponse) => {
    const fd = msg.fileDetails;
    if (!fd?.autodownloadPath) return;
    try {
      if (await exportToDevice(fd.autodownloadPath, fd.filename)) this.#flash.trigger(msg.id);
    } catch (e) {
      messageErrors.fail(msg, e, 'chat.conversation.errorExportFile');
    }
  };

  cancel = async (msg: MessageResponse) => {
    if (!msg.fileDetails) return;
    // Marked first, so the event this cancel triggers isn't reported as the peer's.
    messagesState.markTransferCancelled(msg.id);
    try {
      await cancelFileTransfer(msg.contactId, msg.id);
    } catch (e) {
      log.error('Cancel file transfer failed', e);
    }
    this.offerState[msg.id] = 'idle';
    messagesState.setAutodownloadPath(msg.id, msg.contactId, null);
  };
}
