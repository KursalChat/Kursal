use crate::notices;
use kursal_core::{
    api::{AppEvent, ConnectionStatus},
    apiserver::CoreEventEmitter,
    dto::{ContactResponse, MessageResponse},
    sync::LockExt,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, broadcast, oneshot::Sender};

static ONLINE_CONTACTS: LazyLock<std::sync::Mutex<HashSet<String>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

async fn stamp_last_seen(handle: &AppHandle, contact_id_hex: &str) {
    use kursal_core::api::state::AppState;
    use tauri::Manager;

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0);
    let state = handle.state::<AppState>();
    let db = state.db();
    let _ = kursal_core::storage::set_contact_last_seen(db, contact_id_hex, now_ms);
}

fn with_reply_preview(handle: &AppHandle, resp: &mut MessageResponse) {
    use kursal_core::api::state::AppState;
    use tauri::Manager;

    if resp.reply_to.is_none() {
        return;
    }
    let state = handle.state::<AppState>();
    kursal_core::api::cmd_wrapper::attach_reply_previews(state.db(), std::slice::from_mut(resp));
}

fn emitter<S: serde::Serialize + Clone>(
    handle: &AppHandle,
    api_handle: &broadcast::Sender<CoreEventEmitter>,
    event: &str,
    payload: S,
) {
    api_emitter(api_handle, event, &payload);
    handle.emit(event, payload).ok();
}

fn api_emitter<S: serde::Serialize>(
    api_handle: &broadcast::Sender<CoreEventEmitter>,
    event: &str,
    payload: &S,
) {
    if api_handle.receiver_count() > 0 {
        api_handle
            .send(CoreEventEmitter {
                event: event.to_string(),
                payload: serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
            })
            .ok();
    }
}

pub async fn handle_core_event(
    event: AppEvent,
    handle: &AppHandle,
    api_handle: &broadcast::Sender<CoreEventEmitter>,
    pending_nearby_clone: &Arc<Mutex<HashMap<String, Sender<bool>>>>,
) {
    match event {
        AppEvent::BackendSignal { signal, payload } => {
            emitter(
                handle,
                api_handle,
                "backend_signal",
                serde_json::json!({
                    "signal": signal,
                    "payload": payload
                }),
            );
        }

        AppEvent::Notice(notice) => {
            if notices::raise(handle, &notice) {
                api_emitter(api_handle, "notice", &notice);
            }
        }

        AppEvent::MessageReceived {
            message,
            via_offline,
            ..
        } => {
            let mut resp = MessageResponse::from(message);
            resp.via_offline = via_offline;
            with_reply_preview(handle, &mut resp);

            if !resp.via_offline {
                stamp_last_seen(handle, &resp.contact_id).await;
            }

            emitter(handle, api_handle, "message_received", resp);
        }

        AppEvent::MessageSent { message } => {
            let mut resp = MessageResponse::from(message);
            with_reply_preview(handle, &mut resp);
            emitter(handle, api_handle, "message_sent", resp);
        }

        AppEvent::TypingIndicator { contact_id } => {
            emitter(
                handle,
                api_handle,
                "typing_indicator",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                }),
            );
        }

        AppEvent::MessagePinned {
            contact_id,
            message_id,
            pinned,
        } => {
            emitter(
                handle,
                api_handle,
                "message_pinned",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0),
                    "pinned": pinned
                }),
            );
        }

        AppEvent::MessageEdited {
            contact_id,
            message_id,
            new_content,
        } => {
            emitter(
                handle,
                api_handle,
                "message_edited",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0),
                    "newContent": new_content
                }),
            );
        }

        AppEvent::MessageDeleted {
            contact_id,
            message_id,
        } => {
            emitter(
                handle,
                api_handle,
                "message_deleted",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0),
                }),
            );
        }

        AppEvent::ReactionAdded {
            contact_id,
            message_id,
            emoji,
        } => {
            emitter(
                handle,
                api_handle,
                "reaction_added",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0),
                    "emoji": emoji,
                }),
            );
        }

        AppEvent::ReactionRemoved {
            contact_id,
            message_id,
            emoji,
        } => {
            emitter(
                handle,
                api_handle,
                "reaction_removed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0),
                    "emoji": emoji,
                }),
            );
        }

        AppEvent::DeliveryConfirmed {
            message_id,
            contact_id,
        } => {
            emitter(
                handle,
                api_handle,
                "delivery_confirmed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0)
                }),
            );
        }

        AppEvent::MessagesRead {
            contact_id,
            message_ids,
        } => {
            emitter(
                handle,
                api_handle,
                "messages_read",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageIds": message_ids
                        .into_iter()
                        .map(|m| hex::encode(m.0))
                        .collect::<Vec<_>>(),
                }),
            );
        }

        AppEvent::MessageQueuedOffline {
            message_id,
            contact_id,
        } => {
            emitter(
                handle,
                api_handle,
                "message_queued_offline",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageId": hex::encode(message_id.0)
                }),
            );
        }

        AppEvent::ContactAdded {
            contact,
            via_nearby,
        } => {
            let mut payload = serde_json::to_value(ContactResponse::from(contact))
                .unwrap_or(serde_json::Value::Null);
            if let Some(fields) = payload.as_object_mut() {
                fields.insert("viaNearby".to_string(), via_nearby.into());
            }

            emitter(handle, api_handle, "contact_added", payload);
        }

        AppEvent::LtcUpdated { status } => {
            emitter(handle, api_handle, "ltc_updated", status);
        }

        AppEvent::OtpConsumed => {
            emitter(handle, api_handle, "otp_consumed", serde_json::json!({}));
        }

        AppEvent::ContactUpdated { contact } => {
            emitter(
                handle,
                api_handle,
                "contact_updated",
                ContactResponse::from(contact),
            );
        }

        AppEvent::ConnectionChange { contact_id, status } => {
            let key = hex::encode(contact_id.0);
            let stamp = {
                let mut online = ONLINE_CONTACTS.lock_recover();
                match status {
                    ConnectionStatus::Direct
                    | ConnectionStatus::HolePunch
                    | ConnectionStatus::Relay => {
                        online.insert(key.clone());
                        true
                    }
                    ConnectionStatus::Disconnected => online.remove(&key),
                    ConnectionStatus::Connecting => false,
                }
            };
            if stamp {
                stamp_last_seen(handle, &key).await;
            }

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri::Manager;

                if let Some(bg) = handle.try_state::<crate::background::BackgroundState>() {
                    let key = hex::encode(contact_id.0);
                    {
                        let mut map = bg.conn_status.lock_recover();
                        match &status {
                            ConnectionStatus::Direct | ConnectionStatus::HolePunch => {
                                map.insert(key, crate::background::TrayLink::Direct);
                            }
                            ConnectionStatus::Relay => {
                                map.insert(key, crate::background::TrayLink::Relay);
                            }
                            ConnectionStatus::Connecting | ConnectionStatus::Disconnected => {
                                map.remove(&key);
                            }
                        }
                    }
                    crate::background::refresh_tray(handle);
                }
            }

            emitter(
                handle,
                api_handle,
                "connection_changed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "status": match status {
                        ConnectionStatus::Connecting => "connecting",
                        ConnectionStatus::Relay => "relay",
                        ConnectionStatus::HolePunch => "holepunch",
                        ConnectionStatus::Direct => "direct",
                        ConnectionStatus::Disconnected => "disconnected",
                    }
                }),
            );
        }

        AppEvent::NearbyRequest {
            peer_id,
            session_name,
            decision_tx,
        } => {
            pending_nearby_clone
                .lock()
                .await
                .insert(peer_id.clone(), decision_tx);

            emitter(
                handle,
                api_handle,
                "nearby_request",
                serde_json::json!({
                    "peerId": peer_id,
                    "sessionName": session_name
                }),
            );
        }

        AppEvent::ContactRemoved { contact_id } => {
            emitter(
                handle,
                api_handle,
                "contact_removed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                }),
            );
        }
        AppEvent::ContactTerminated {
            contact_id,
            terminated,
        } => {
            emitter(
                handle,
                api_handle,
                "contact_terminated",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "terminated": terminated,
                }),
            );
        }
        AppEvent::FileOffered {
            contact_id,
            offer_id,
            filename,
            size_bytes,
            autodownload,
        } => {
            emitter(
                handle,
                api_handle,
                "file_offered",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "offerId": hex::encode(offer_id.0),
                    "filename": filename,
                    "sizeBytes": size_bytes,
                    "autodownload": autodownload,
                }),
            );
        }
        AppEvent::FileTransferProgress {
            transfer_id,
            bytes_transferred,
            total_bytes,
        } => {
            emitter(
                handle,
                api_handle,
                "file_transfer_progress",
                serde_json::json!({
                    "transferId": hex::encode(transfer_id.0),
                    "bytesTransferred": bytes_transferred,
                    "totalBytes": total_bytes
                }),
            );
        }
        AppEvent::FileReceived {
            contact_id,
            transfer_id,
            save_path,
            dimensions,
        } => {
            emitter(
                handle,
                api_handle,
                "file_received",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "transferId": hex::encode(transfer_id.0),
                    "savePath": save_path,
                    "width": dimensions.map(|(width, _)| width),
                    "height": dimensions.map(|(_, height)| height),
                }),
            );
        }
        AppEvent::FileTransferFailed {
            contact_id,
            transfer_id,
            reason,
        } => {
            emitter(
                handle,
                api_handle,
                "file_transfer_failed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "transferId": hex::encode(transfer_id.0),
                    "reason": reason,
                }),
            );
        }
        AppEvent::NetworkOnline { online, peer_count } => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use std::sync::atomic::Ordering;
                use tauri::Manager;

                if let Some(bg) = handle.try_state::<crate::background::BackgroundState>() {
                    bg.net_online.store(online, Ordering::Relaxed);
                    bg.net_peers.store(peer_count, Ordering::Relaxed);
                }
                crate::background::refresh_tray(handle);
            }

            emitter(
                handle,
                api_handle,
                "network_online",
                serde_json::json!({
                    "online": online,
                    "peerCount": peer_count,
                }),
            );
        }
        AppEvent::ReachabilityChanged { reachability } => {
            emitter(
                handle,
                api_handle,
                "reachability_changed",
                serde_json::json!({ "reachability": reachability }),
            );
        }

        AppEvent::OfflineBundlePublished {
            contact_id,
            message_ids,
        } => {
            emitter(
                handle,
                api_handle,
                "offline_bundle_published",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageIds": message_ids
                        .into_iter()
                        .map(|m| hex::encode(m.0))
                        .collect::<Vec<_>>(),
                }),
            );
        }

        AppEvent::MessageFailed {
            contact_id,
            message_ids,
        } => {
            emitter(
                handle,
                api_handle,
                "message_failed",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "messageIds": message_ids
                        .into_iter()
                        .map(|m| hex::encode(m.0))
                        .collect::<Vec<_>>(),
                }),
            );
        }

        AppEvent::OfflineGapSkipped {
            contact_id,
            counter,
        } => {
            emitter(
                handle,
                api_handle,
                "offline_gap_skipped",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "counter": counter,
                }),
            );
        }

        AppEvent::OfflineQueueDrained {
            contact_id,
            finalized_deletes,
        } => {
            emitter(
                handle,
                api_handle,
                "offline_queue_drained",
                serde_json::json!({
                    "contactId": hex::encode(contact_id.0),
                    "finalizedDeletes": finalized_deletes
                        .iter()
                        .map(|id| hex::encode(id.0))
                        .collect::<Vec<_>>(),
                }),
            );
        }

        AppEvent::OfflineSync { active } => {
            emitter(
                handle,
                api_handle,
                "offline_sync",
                serde_json::json!({
                    "active": active,
                }),
            );
        }

        AppEvent::CallIncoming {
            call_id,
            contact_id,
            sample_rate,
            native_ui,
        } => {
            handle
                .emit(
                    "call_incoming",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0),
                        "contactId": hex::encode(contact_id.0),
                        "sampleRate": sample_rate,
                        "nativeUi": native_ui
                    }),
                )
                .ok();
        }

        AppEvent::CallNativeUiFailed { call_id } => {
            handle
                .emit(
                    "call_native_ui_failed",
                    serde_json::json!({ "callId": hex::encode(call_id.0) }),
                )
                .ok();
        }

        AppEvent::CallLocalMute { muted } => {
            handle
                .emit("call_local_mute", serde_json::json!({ "muted": muted }))
                .ok();
        }

        AppEvent::CallState { call_id, state } => {
            handle
                .emit(
                    "call_state",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0),
                        "state": state
                    }),
                )
                .ok();
        }

        AppEvent::CallLevel { mic, remote } => {
            handle
                .emit(
                    "call_level",
                    serde_json::json!({
                        "mic": mic,
                        "remote": remote
                    }),
                )
                .ok();
        }

        AppEvent::AudioTest { phase, level } => {
            handle
                .emit(
                    "audio_test",
                    serde_json::json!({
                        "phase": phase,
                        "level": level
                    }),
                )
                .ok();
        }

        AppEvent::CallEnded {
            call_id,
            reason,
            duration_ms,
        } => {
            handle
                .emit(
                    "call_ended",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0),
                        "reason": reason,
                        "durationMs": duration_ms
                    }),
                )
                .ok();
        }

        AppEvent::VideoLocalState {
            active,
            codec,
            width,
            height,
            camera_id,
        } => {
            handle
                .emit(
                    "video_local_state",
                    serde_json::json!({
                        "active": active,
                        "codec": codec,
                        "width": width,
                        "height": height,
                        "cameraId": camera_id
                    }),
                )
                .ok();
        }

        AppEvent::VideoState {
            call_id,
            active,
            codec,
            width,
            height,
            reason,
        } => {
            handle
                .emit(
                    "video_state",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0),
                        "active": active,
                        "codec": codec,
                        "width": width,
                        "height": height,
                        "reason": reason
                    }),
                )
                .ok();
        }

        AppEvent::VideoKeyframeRequested { call_id } => {
            handle
                .emit(
                    "video_keyframe_requested",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0)
                    }),
                )
                .ok();
        }

        AppEvent::CallPeerVoiceState {
            call_id,
            muted,
            deafened,
        } => {
            handle
                .emit(
                    "call_peer_voice_state",
                    serde_json::json!({
                        "callId": hex::encode(call_id.0),
                        "muted": muted,
                        "deafened": deafened
                    }),
                )
                .ok();
        }

        AppEvent::VideoCongestion => {
            handle.emit("video_congestion", serde_json::json!({})).ok();
        }
    }
}
