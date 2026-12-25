import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { log } from '#lib/utils/log.js';
import type { NodeStats } from './settings.js';
import type { BenchmarkProgress } from './benchmark.js';
import type {
  AudioTestPayload,
  BackendDialogPayload,
  BackendSignalPayload,
  CallEndedPayload,
  CallIncomingPayload,
  CallLevelPayload,
  CallLocalMutePayload,
  CallNativeUiFailedPayload,
  CallPeerVoiceStatePayload,
  CallStatePayload,
  CloseRequestedPayload,
  ConnectionChangedPayload,
  ContactAddedPayload,
  ContactRemovedPayload,
  ContactResponse,
  ContactTerminatedPayload,
  FileOfferedPayload,
  FileReceivedPayload,
  FileTransferFailedPayload,
  FileTransferProgressPayload,
  LtcStatus,
  MessageDeletedPayload,
  MessageEditedPayload,
  MessageQueuedOfflinePayload,
  MessageReceivedPayload,
  MessagesReadPayload,
  NearbyRequestPayload,
  NetworkOnlinePayload,
  NoticePayload,
  OfflineBundlePublishedPayload,
  OfflineGapSkippedPayload,
  OfflineQueueDrainedPayload,
  OfflineSyncPayload,
  ReactionChangedPayload,
  StartupState,
  TypingIndicatorPayload,
  UpdateDownloadProgressPayload,
  VideoLocalStatePayload,
  VideoStatePayload,
} from '#lib/types.js';

// `null` marks events that carry no payload.
export interface AppEvents {
  message_received: MessageReceivedPayload;
  message_sent: MessageReceivedPayload;
  message_failed: { contactId: string; messageIds: string[] };
  message_edited: MessageEditedPayload;
  message_deleted: MessageDeletedPayload;
  message_pinned: { contactId: string; messageId: string; pinned: boolean };
  message_queued_offline: MessageQueuedOfflinePayload;
  messages_read: MessagesReadPayload;
  delivery_confirmed: { messageId: string; contactId: string };
  reaction_added: ReactionChangedPayload;
  reaction_removed: ReactionChangedPayload;
  typing_indicator: TypingIndicatorPayload;

  connection_changed: ConnectionChangedPayload;
  network_online: NetworkOnlinePayload;
  reachability_changed: null;
  node_stats: NodeStats;

  contact_added: ContactAddedPayload;
  contact_updated: ContactResponse;
  contact_removed: ContactRemovedPayload;
  contact_terminated: ContactTerminatedPayload;
  nearby_request: NearbyRequestPayload;
  otp_consumed: null;
  ltc_updated: LtcStatus | null;

  offline_sync: OfflineSyncPayload;
  offline_bundle_published: OfflineBundlePublishedPayload;
  offline_queue_drained: OfflineQueueDrainedPayload;
  offline_gap_skipped: OfflineGapSkippedPayload;

  file_offered: FileOfferedPayload;
  file_received: FileReceivedPayload;
  file_transfer_progress: FileTransferProgressPayload;
  file_transfer_failed: FileTransferFailedPayload;

  call_incoming: CallIncomingPayload;
  call_native_ui_failed: CallNativeUiFailedPayload;
  call_state: CallStatePayload;
  call_level: CallLevelPayload;
  call_local_mute: CallLocalMutePayload;
  call_ended: CallEndedPayload;
  call_peer_voice_state: CallPeerVoiceStatePayload;
  video_state: VideoStatePayload;
  video_local_state: VideoLocalStatePayload;
  audio_test: AudioTestPayload;

  update_download_progress: UpdateDownloadProgressPayload;
  update_download_finished: null;
  'benchmark-progress': BenchmarkProgress;

  startup_state: StartupState;
  notice: NoticePayload;
  backend_dialog: BackendDialogPayload;
  backend_signal: BackendSignalPayload;
  close_requested: CloseRequestedPayload;
  share_received: null;
}

export type AppEventName = keyof AppEvents;

type Handler<K extends AppEventName> = (payload: AppEvents[K]) => void | Promise<void>;

// For callers that must know the listener is live before going on.
export function listenTo<K extends AppEventName>(
  name: K,
  handler: Handler<K>
): Promise<UnlistenFn> {
  return listen<AppEvents[K]>(name, (e) => void handler(e.payload));
}

// Synchronous teardown, so effects and onMount can return it directly.
export function onEvent<K extends AppEventName>(name: K, handler: Handler<K>): () => void {
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listenTo(name, handler)
    .then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    })
    .catch((e) => log.error(`Could not listen to ${name}:`, e));
  return () => {
    disposed = true;
    unlisten?.();
  };
}
