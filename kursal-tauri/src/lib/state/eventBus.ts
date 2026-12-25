import { onEvent, type AppEventName, type AppEvents } from '#lib/api/events.js';
import { contactsState } from '#lib/state/contacts.svelte.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { networkState } from '#lib/state/network.svelte.js';
import { nearbyState } from '#lib/state/nearby.svelte.js';
import { typingState } from '#lib/state/typing.svelte.js';
import { offlineSyncState } from '#lib/state/offlineSync.svelte.js';
import { updateDownloadState } from '#lib/state/updateDownload.svelte.js';
import { winstonTips } from '#lib/state/winstonTips.svelte.js';
import { messageErrors } from '#lib/state/messageErrors.svelte.js';
import { acceptFileOffer } from '#lib/api/messages.js';
import { notifyError, parseError } from '#lib/utils/errors.js';
import { clearOtpSession } from '#lib/utils/otpSession.js';
import { log } from '#lib/utils/log.js';
import { markdownToPlain } from '#lib/utils/text.js';
import { t } from '#lib/i18n/index.js';
import type { ContactAddedPayload } from '#lib/types.js';

export interface CoreListenerHooks {
  notifyIncoming: (contactId: string, senderName: string, body: string) => void;
  onContactAdded: (contact: ContactAddedPayload) => void;
}

function senderName(contactId: string): string {
  return contactsState.getById(contactId)?.displayName ?? t('notifications.unknownSender');
}

// Maps every core AppEvent onto its store. Returns one teardown for the lot.
export function registerCoreListeners(hooks: CoreListenerHooks): () => void {
  const offs: Array<() => void> = [];
  const on = <K extends AppEventName>(
    event: K,
    handler: (payload: AppEvents[K]) => void | Promise<void>
  ) => {
    offs.push(onEvent(event, handler));
  };

  on('message_received', (payload) => {
    payload.timestamp = payload.timestamp * 1000; // Rust gives seconds, UI expects ms
    payload.receivedTimestamp = payload.receivedTimestamp * 1000;
    contactsState.touchLastMessage(payload.contactId, payload.timestamp);
    messagesState.append(payload);
    typingState.clear(payload.contactId);
    // Call records render as call lines in chat and must not raise
    // unread/notifications. Neither can a record of my own action: pinning
    // comes back through this event with direction 'sent'.
    if (payload.callDetails || payload.direction === 'sent') return;
    messagesState.setFirstUnread(payload.contactId, payload.id);
    if (!payload.viaOffline) contactsState.touchLastSeen(payload.contactId);
    const name = senderName(payload.contactId);
    const pin = payload.pinDetails;
    const body = pin
      ? t(pin.pinned ? 'chat.pin.recordPinned' : 'chat.pin.recordUnpinned', { name })
      : markdownToPlain(payload.content);
    hooks.notifyIncoming(payload.contactId, name, body);
  });

  on('message_sent', (payload) => {
    payload.timestamp = payload.timestamp * 1000;
    payload.receivedTimestamp = payload.receivedTimestamp * 1000;
    messagesState.appendSent(payload);
    contactsState.touchLastMessage(payload.contactId, payload.timestamp);
  });

  on('connection_changed', (p) => {
    contactsState.setConnectionStatus(p.contactId, p.status);
  });

  // "Online" means the node has any libp2p peer: relay, bootstrap, or contact.
  on('network_online', (p) => {
    networkState.set(p.online, p.peerCount);
  });

  // The DHT put for these messages has already been dispatched.
  on('offline_bundle_published', (p) => {
    messagesState.markBundlePublished(p.contactId, p.messageIds);
  });

  // The offline retry window elapsed for these messages.
  on('message_failed', (p) => {
    messagesState.markFailed(p.contactId, p.messageIds);
  });

  // The peer removed us, or we re-established contact. The chat stays
  // readable; only sending is closed off.
  on('contact_terminated', (p) => {
    contactsState.setTerminated(p.contactId, p.terminated);
  });

  on('offline_queue_drained', (p) => {
    messagesState.flushPendingSync(p.contactId, p.finalizedDeletes ?? []);
  });

  on('offline_sync', (p) => {
    offlineSyncState.setActive(p.active);
  });

  on('offline_gap_skipped', (p) => {
    messagesState.addGapNotice(p.contactId, p.counter);
  });

  on('contact_added', (p) => {
    contactsState.upsert(p);
    hooks.onContactAdded(p);
  });

  // The OTP is single-use, so this session data is now dead and can be cleared.
  on('otp_consumed', () => clearOtpSession());

  on('delivery_confirmed', (p) => {
    messagesState.updateStatus(p.messageId, p.contactId, 'delivered');
  });

  on('messages_read', (p) => {
    messagesState.markMessagesRead(p.contactId, p.messageIds);
  });

  on('message_queued_offline', (p) => {
    messagesState.updateStatusIfSending(p.messageId, p.contactId, 'queued');
    winstonTips.show('offlineMessages');
  });

  on('message_edited', (p) => {
    messagesState.updateContent(p.messageId, p.contactId, p.newContent);
  });

  on('message_deleted', (p) => {
    messagesState.markDeleted(p.messageId, p.contactId);
  });

  on('message_pinned', (p) => {
    messagesState.applyPinned(p.contactId, p.messageId, p.pinned);
  });

  on('reaction_added', (p) => {
    messagesState.addReaction(p.messageId, p.contactId, p.emoji, p.contactId);
  });

  on('reaction_removed', (p) => {
    messagesState.removeReaction(p.messageId, p.contactId, p.emoji, p.contactId);
  });

  on('contact_updated', (payload) => {
    contactsState.upsert(payload);
  });

  on('file_offered', async (payload) => {
    messagesState.append({
      id: payload.offerId,
      contactId: payload.contactId,
      direction: 'received',
      content: t('chat.conversation.filePlaceholder'),
      status: 'delivered',
      timestamp: Date.now(),
      receivedTimestamp: Date.now(),
      replyTo: null,
      // The path is only set once file_received confirms the bytes landed.
      fileDetails: {
        filename: payload.filename,
        sizeBytes: payload.sizeBytes,
        autodownloadPath: null,
      },
    });
    messagesState.setFirstUnread(payload.contactId, payload.offerId);

    hooks.notifyIncoming(
      payload.contactId,
      senderName(payload.contactId),
      t('notifications.sentFile', { filename: payload.filename })
    );

    if (!payload.autodownload) return;
    try {
      await acceptFileOffer(payload.contactId, payload.offerId, payload.autodownload);
    } catch (e) {
      messagesState.setAutodownloadPath(payload.offerId, payload.contactId, null);
      notifyError(
        e,
        parseError(e).code === 'insufficient_space'
          ? 'fileTransfer.errorNoSpace'
          : 'fileTransfer.errorAutoDownload'
      );
    }
  });

  on('file_transfer_progress', (p) => {
    if (p.bytesTransferred === 0) messagesState.clearTransferCancelled(p.transferId);
    messagesState.setTransferProgress(p.transferId, p.bytesTransferred, p.totalBytes);
  });

  on('file_received', (p) => {
    // A re-download lands on the same path, so the webview needs a forced refetch.
    messagesState.markMediaReady(p.contactId, p.transferId);
    messagesState.clearTransferProgress(p.transferId);

    // savePath is where the bytes actually landed, which beats the path
    // resolved at accept time (a retry can have changed it).
    messagesState.setAutodownloadPath(p.transferId, p.contactId, p.savePath, p);
  });

  on('file_transfer_failed', (p) => {
    const ref = { id: p.transferId, contactId: p.contactId };
    if (p.reason === 'cancelled') {
      // Already marked when the cancel came from this side.
      const mine = messagesState.isTransferCancelled(p.transferId);
      messagesState.markTransferCancelled(p.transferId);
      if (!mine) messageErrors.report(ref, t('fileTransfer.transferCancelled'));
      return;
    }
    messagesState.clearTransferProgress(p.transferId);
    messageErrors.report(
      ref,
      p.reason === 'revoked' ? t('fileTransfer.transferRevoked') : t('fileTransfer.transferFailed')
    );
    log.error('File transfer failed', p);
  });

  on('nearby_request', (p) => {
    nearbyState.addPendingRequest(p.peerId, p.sessionName);
  });

  on('typing_indicator', (p) => {
    typingState.set(p.contactId, p.replyTo ?? null);
  });

  on('update_download_progress', (p) => {
    updateDownloadState.setProgress(p.downloaded, p.contentLength);
  });

  on('update_download_finished', () => updateDownloadState.finish());

  return () => offs.forEach((off) => off());
}
