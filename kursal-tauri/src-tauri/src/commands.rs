use crate::deep_link::{DeepLinks, dispatch_deep_links};
use crate::dirs::{app_data_dir, logs_dir};
use crate::error::Result;
use crate::share_intake::{self, SharePayload};
use kursal_core::KursalError;
use kursal_core::MapKursalResult;
use kursal_core::api::cmd_wrapper::StateWrapper;
use kursal_core::api::file_transfers::remove_outgoing_offer;
use kursal_core::api::state::AppState;
use kursal_core::api::{CoreCommand, cmd_wrapper};
use kursal_core::apiserver::LocalApiConfig;
use kursal_core::dto::{
    ContactResponse, LtcStatusDto, MessageResponse, NearbyPeerResponse, NetworkStatusDto,
    NodesResponse, OtpResponse, PendingSyncDto, UnreadDto,
};
use kursal_core::messaging::StoredMessage;
use kursal_core::messaging::enums::MessageId;
use kursal_core::network::NetworkManager;
use kursal_core::storage::backup::{generate_backup, load_backup};
use kursal_core::storage::filetransfer::{
    incoming_contact_dir, incoming_root, outgoing_contact_dir, outgoing_pending_dir,
    sanitize_filename,
};
use kursal_core::storage::{
    AutoAcceptConfig, AutoDownloadConfig, Database, RelayConfig, SharedDatabase, SharedFileEntry,
    StorageUsage, api_server_config, delete_message_history_all, delete_message_history_for,
    files_list_shared, files_revoke_shared, get_local_user_id, get_swarm_listening_port,
    get_swarm_mdns_enabled, reset_full_app, set_api_server_config, set_new_api_server_password,
    set_swarm_listening_port, set_swarm_mdns_enabled,
};
use kursal_core::sync::LockExt;
use std::collections::HashMap;
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::fs::remove_dir_all;
use tokio::sync::{MutexGuard, mpsc, oneshot};

pub struct AppStateWrapper<'a>(pub tauri::State<'a, AppState>);

impl StateWrapper for AppStateWrapper<'_> {
    fn core_cmd_tx(&self) -> &mpsc::Sender<CoreCommand> {
        &self.0.core_cmd_tx
    }
    async fn network_lock(&self) -> MutexGuard<'_, NetworkManager> {
        self.0.network.lock().await
    }
    async fn pending_nearby_lock(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<bool>>> {
        self.0.pending_nearby.lock().await
    }
    fn db(&self) -> &Database {
        &self.0.db
    }
    fn db_handle(&self) -> SharedDatabase {
        self.0.db.clone()
    }
}

macro_rules! core_cmd {
    ($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        core_cmd!($name($($arg: $ty),*) -> $ret, as $name);
    };
    ($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty, as $wrapped:ident) => {
        #[tauri::command]
        pub async fn $name(state: tauri::State<'_, AppState> $(, $arg: $ty)*) -> Result<$ret> {
            cmd_wrapper::$wrapped(AppStateWrapper(state) $(, $arg)*)
                .await
                .map_err(Into::into)
        }
    };
}

macro_rules! setting_cmd {
    (get $name:ident -> $ret:ty, $fn:path) => {
        #[tauri::command]
        pub async fn $name(state: tauri::State<'_, AppState>) -> Result<$ret> {
            Ok($fn(state.db()))
        }
    };
    (try $name:ident -> $ret:ty, $fn:path) => {
        #[tauri::command]
        pub async fn $name(state: tauri::State<'_, AppState>) -> Result<$ret> {
            $fn(state.db()).map_err(Into::into)
        }
    };
    (set $name:ident($arg:ident: $ty:ty), $fn:path) => {
        #[tauri::command]
        pub async fn $name(state: tauri::State<'_, AppState>, $arg: $ty) -> Result<()> {
            $fn(state.db(), $arg).map_err(Into::into)
        }
    };
    (set ref $name:ident($arg:ident: $ty:ty), $fn:path) => {
        #[tauri::command]
        pub async fn $name(state: tauri::State<'_, AppState>, $arg: $ty) -> Result<()> {
            $fn(state.db(), &$arg).map_err(Into::into)
        }
    };
}

#[tauri::command]
pub async fn generate_otp() -> Result<OtpResponse> {
    cmd_wrapper::generate_otp().await.map_err(Into::into)
}

#[tauri::command]
pub async fn check_otp_words(words: Vec<String>) -> Vec<Option<Vec<String>>> {
    kursal_core::first_contact::otp::check_words(&words)
}

core_cmd!(publish_otp(otp: String) -> ());
core_cmd!(fetch_otp(otp: String) -> ContactResponse);
core_cmd!(get_ltc_status() -> Option<LtcStatusDto>);
core_cmd!(create_ltc(max_uses: Option<u32>, ttl_secs: Option<u64>) -> LtcStatusDto);
core_cmd!(update_ltc_limits(max_uses: Option<u32>, ttl_secs: Option<u64>) -> LtcStatusDto);
core_cmd!(export_ltc() -> Vec<u8>);
core_cmd!(set_ltc_follow_rotations(enabled: bool) -> LtcStatusDto);
core_cmd!(republish_ltc_pointer() -> LtcStatusDto);
core_cmd!(revoke_ltc() -> ());
core_cmd!(import_ltc(bytes: Vec<u8>) -> ContactResponse);
core_cmd!(start_nearby() -> String);
core_cmd!(stop_nearby() -> ());
core_cmd!(get_nearby_peers() -> Vec<NearbyPeerResponse>);
core_cmd!(connect_nearby(peer_id: String, method: String) -> ());
core_cmd!(accept_nearby(peer_id: String) -> ());
core_cmd!(decline_nearby(peer_id: String) -> ());
core_cmd!(get_contacts() -> Vec<ContactResponse>);

#[tauri::command]
pub async fn remove_contact(state: tauri::State<'_, AppState>, contact_id: String) -> Result<()> {
    let file_dir = incoming_contact_dir(app_data_dir()?, &contact_id);
    let staged_dir = outgoing_contact_dir(app_data_dir()?, &contact_id);

    cmd_wrapper::remove_contact(AppStateWrapper(state), contact_id).await?;

    for dir in [file_dir, staged_dir] {
        match remove_dir_all(&dir).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(KursalError::Io(e).into()),
        }
    }

    Ok(())
}

core_cmd!(send_text(contact_id: String, text: String, reply_to: Option<String>) -> String);
core_cmd!(start_call(contact_id: String) -> String);

#[tauri::command]
pub async fn accept_call(state: tauri::State<'_, AppState>, call_id: String) -> Result<()> {
    let _ = call_id;
    cmd_wrapper::accept_call(AppStateWrapper(state))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn decline_call(state: tauri::State<'_, AppState>, call_id: String) -> Result<()> {
    let _ = call_id;
    cmd_wrapper::decline_call(AppStateWrapper(state))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn hangup(state: tauri::State<'_, AppState>, call_id: String) -> Result<()> {
    let _ = call_id;
    cmd_wrapper::hangup_call(AppStateWrapper(state))
        .await
        .map_err(Into::into)
}

core_cmd!(start_video() -> ());
core_cmd!(list_cameras() -> Vec<kursal_core::dto::CameraInfo>);
core_cmd!(set_camera(camera_id: Option<String>) -> ());
core_cmd!(refresh_camera_rotation(angle: u16) -> ());
core_cmd!(request_local_keyframe() -> ());
core_cmd!(stop_video(reason: String) -> ());
core_cmd!(request_video_keyframe() -> ());

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn request_media_permission(kind: String) -> Result<bool> {
    use kursal_core::call::ios_permission::{Media, request};
    let media = match kind.as_str() {
        "microphone" => Media::Microphone,
        "camera" => Media::Camera,
        _ => return Ok(true),
    };
    tokio::task::spawn_blocking(move || request(media))
        .await
        .map_err(|e| format!("permission request failed: {e}").into())
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn request_media_permission(kind: String) -> Result<bool> {
    let _ = kind;
    Ok(true)
}

#[cfg(target_os = "android")]
fn video_chunk_response(bytes: Vec<u8>) -> tauri::ipc::InvokeResponseBody {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    tauri::ipc::InvokeResponseBody::Json(serde_json::to_string(&encoded).unwrap_or_default())
}

#[cfg(not(target_os = "android"))]
fn video_chunk_response(bytes: Vec<u8>) -> tauri::ipc::InvokeResponseBody {
    tauri::ipc::InvokeResponseBody::Raw(bytes)
}

#[tauri::command]
pub async fn video_tx_channel(
    channel: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
) -> Result<()> {
    kursal_core::call::video::set_local_forwarder(Box::new(move |bytes| {
        let _ = channel.send(video_chunk_response(bytes));
    }));
    Ok(())
}

#[tauri::command]
pub async fn video_rx_channel(
    channel: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>,
) -> Result<()> {
    kursal_core::call::video::set_rx_forwarder(Box::new(move |bytes| {
        let _ = channel.send(video_chunk_response(bytes));
    }));
    Ok(())
}

#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    match level.as_str() {
        "error" => log::error!("[webview] {message}"),
        "warn" => log::warn!("[webview] {message}"),
        "debug" => log::debug!("[webview] {message}"),
        _ => log::info!("[webview] {message}"),
    }
}

core_cmd!(set_mute(muted: bool) -> ());
core_cmd!(set_deafen(deafened: bool) -> ());
core_cmd!(set_speaker(enabled: bool) -> ());
core_cmd!(prefer_speaker() -> bool);
core_cmd!(set_audio_device(kind: String, name: Option<String>) -> ());
core_cmd!(list_audio_devices() -> kursal_core::call::audio::AudioDevices);
core_cmd!(start_audio_test() -> ());
core_cmd!(stop_audio_test() -> ());
core_cmd!(start_camera_test(camera_id: Option<String>) -> kursal_core::dto::CameraPreviewDto);
core_cmd!(stop_camera_test() -> ());
core_cmd!(send_typing_indicator(contact_id: String) -> ());
core_cmd!(send_read_receipts(contact_id: String, message_ids: Vec<String>) -> ());
core_cmd!(delete_local_message(contact_id: String, message_id: String) -> ());
core_cmd!(retry_message(contact_id: String, message_id: String) -> ());
core_cmd!(
    get_messages(contact_id: String, limit: usize, before: Option<String>) -> Vec<MessageResponse>
);
core_cmd!(
    get_messages_after(contact_id: String, after: String, limit: usize) -> Vec<MessageResponse>
);
#[rustfmt::skip]
core_cmd!(
    get_file_messages(contact_id: String, limit: usize, before: Option<String>) -> Vec<MessageResponse>
);
#[rustfmt::skip]
core_cmd!(
    get_messages_around(contact_id: String, message_id: String, limit: usize) -> Vec<MessageResponse>
);
core_cmd!(search_messages(contact_id: String, query: String, limit: usize) -> Vec<MessageResponse>);
core_cmd!(search_messages_global(query: String, limit: usize) -> Vec<MessageResponse>);
core_cmd!(get_unread_summary() -> Vec<UnreadDto>);
core_cmd!(mark_contact_read(contact_id: String) -> Vec<String>);
core_cmd!(mark_contact_unread(contact_id: String, from_message_id: Option<String>) -> UnreadDto);
core_cmd!(set_contact_marked_unread(contact_id: String, value: bool) -> ());
core_cmd!(get_delayed_unseen() -> HashMap<String, Vec<String>>);
core_cmd!(set_delayed_unseen(contact_id: String, message_ids: Vec<String>) -> ());
core_cmd!(get_pending_sync() -> PendingSyncDto);
core_cmd!(get_security_code(contact_id: String) -> String);
core_cmd!(confirm_security_code(contact_id: String) -> ());
core_cmd!(set_contact_blocked(contact_id: String, value: bool) -> ());
core_cmd!(rotate_peer_id() -> ());
core_cmd!(get_local_peer_id() -> String);

#[tauri::command]
pub async fn get_local_user_id_hex(state: tauri::State<'_, AppState>) -> Result<String> {
    let db = state.db();
    let uid = get_local_user_id(db)?;
    Ok(hex::encode(uid.0))
}

#[tauri::command]
pub async fn get_local_user_profile(
    state: tauri::State<'_, AppState>,
) -> Result<(String, Option<String>)> {
    Ok(cmd_wrapper::get_local_user_profile_path(AppStateWrapper(state)).await)
}

core_cmd!(set_local_user_avatar(avatar_bytes: Option<Vec<u8>>) -> Option<String>);
core_cmd!(broadcast_profile(display_name: String) -> (), as broadcast_stored_profile);
core_cmd!(share_profile(contact_id: String) -> (), as share_stored_profile);
core_cmd!(delete_message_for_everyone(contact_id: String, message_id: String) -> bool);
core_cmd!(pin_message(contact_id: String, message_id: String, pinned: bool) -> bool);
core_cmd!(get_pinned_messages(contact_id: String) -> Vec<MessageResponse>);
core_cmd!(edit_message(contact_id: String, message_id: String, new_content: String) -> bool);
core_cmd!(add_reaction(contact_id: String, message_id: String, emoji: String) -> bool);
core_cmd!(remove_reaction(contact_id: String, message_id: String, emoji: String) -> bool);
#[tauri::command]
pub async fn send_file_offer(
    state: tauri::State<'_, AppState>,
    contact_id: String,
    file_path: String,
    allow_unstripped: bool,
) -> Result<(String, u64, String)> {
    let app_data_dir = app_data_dir()?.to_path_buf();

    cmd_wrapper::send_file_offer(
        AppStateWrapper(state),
        contact_id,
        file_path,
        app_data_dir,
        allow_unstripped,
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn create_outgoing_pending_path(filename: String) -> Result<String> {
    let dir = outgoing_pending_dir(app_data_dir()?).join(hex::encode(MessageId::new().0));
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(KursalError::Io)?;

    Ok(dir
        .join(sanitize_filename(&filename))
        .to_string_lossy()
        .into_owned())
}

#[tauri::command]
pub async fn take_pending_shares() -> Result<Vec<SharePayload>> {
    Ok(share_intake::take_pending(app_data_dir()?)?)
}

#[tauri::command]
pub async fn discard_pending_share(id: String) -> Result<()> {
    share_intake::discard(app_data_dir()?, &id)?;
    Ok(())
}

core_cmd!(accept_file_offer(contact_id: String, offer_id: String, save_path: String) -> ());
core_cmd!(cancel_file_transfer(contact_id: String, offer_id: String) -> ());
core_cmd!(flush_offline(contact_id: String) -> ());

#[tauri::command]
pub fn sync_offline_now() {
    kursal_core::network::request_offline_sync();
}

// OUTSIDE cmd_wrapper / SETTINGS

#[tauri::command]
pub async fn get_storage_usage(state: tauri::State<'_, AppState>) -> Result<StorageUsage> {
    let logs_dir = logs_dir()?;
    let app_data_dir = app_data_dir()?;
    let db_path = state.db_path.clone();

    // Walks the message table and two directory trees.
    state
        .db
        .blocking(move |db| {
            kursal_core::storage::get_storage_usage(
                db,
                logs_dir.to_path_buf(),
                app_data_dir.to_path_buf(),
                db_path,
            )
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn resolve_download_path(
    contact_id: String,
    offer_id: String,
    filename: String,
) -> Result<String> {
    let path = kursal_core::storage::filetransfer::download_path(
        app_data_dir()?,
        &contact_id,
        &offer_id,
        &filename,
    );

    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(KursalError::Io)?;
    }

    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn available_space(path: String) -> Result<Option<u64>> {
    Ok(kursal_core::storage::filetransfer::available_space(
        std::path::Path::new(&path),
    ))
}

setting_cmd!(get get_auto_download_config -> AutoDownloadConfig, kursal_core::storage::get_auto_download_config);
setting_cmd!(set set_auto_download_config(config: AutoDownloadConfig), kursal_core::storage::set_auto_download_config);
setting_cmd!(get get_auto_accept_config -> AutoAcceptConfig, kursal_core::storage::get_auto_accept_config);
setting_cmd!(set set_auto_accept_config(config: AutoAcceptConfig), kursal_core::storage::set_auto_accept_config);

setting_cmd!(try list_shared_files -> Vec<SharedFileEntry>, files_list_shared);

fn revoke_shared_entry(db: &Database, id: String) -> Result<()> {
    let mut parts = id.split(':');
    let staged = match (parts.next(), parts.next(), parts.next()) {
        (Some("send"), Some(contact_hex), Some(offer_hex)) => {
            Some((contact_hex.to_string(), offer_hex.to_string()))
        }
        _ => None,
    };

    files_revoke_shared(db, id)?;

    if let Some((contact_hex, offer_hex)) = staged
        && let Ok(root) = app_data_dir()
    {
        remove_outgoing_offer(root, &contact_hex, &offer_hex);
    }

    Ok(())
}

#[tauri::command]
pub async fn revoke_shared_file(state: tauri::State<'_, AppState>, id: String) -> Result<()> {
    let db = state.db();
    revoke_shared_entry(db, id)
}

#[tauri::command]
pub async fn revoke_shared_files_bulk(
    state: tauri::State<'_, AppState>,
    ids: Vec<String>,
) -> Result<()> {
    let db = state.db();

    for id in ids {
        revoke_shared_entry(db, id)?;
    }

    Ok(())
}

setting_cmd!(get get_nearby_share_enabled -> bool, get_swarm_mdns_enabled);
setting_cmd!(set set_nearby_share_enabled(value: bool), set_swarm_mdns_enabled);
setting_cmd!(get get_relay_config -> RelayConfig, kursal_core::storage::get_relay_config);
setting_cmd!(set set_relay_config(config: RelayConfig), kursal_core::storage::set_relay_config);
setting_cmd!(get get_nodes -> NodesResponse, kursal_core::api::nodes::list_nodes);

core_cmd!(add_custom_node(addr: String) -> ());
core_cmd!(remove_custom_node(addr: String) -> ());
core_cmd!(dial_address(addr: String) -> ());
core_cmd!(get_network_status() -> NetworkStatusDto, as network_status);

const NODE_STATS_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Default)]
pub struct NodeStatsState(pub std::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>>);

async fn sample_node_stats() -> kursal_core::stats::NodeStats {
    tauri::async_runtime::spawn_blocking(kursal_core::stats::global_sample)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn get_node_stats() -> kursal_core::stats::NodeStats {
    sample_node_stats().await
}

#[tauri::command]
pub async fn start_node_stats(app: tauri::AppHandle) -> Result<()> {
    let stats = app.state::<NodeStatsState>();

    let handle = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(NODE_STATS_INTERVAL);
        loop {
            ticker.tick().await;
            let stats = sample_node_stats().await;
            if handle.emit("node_stats", stats).is_err() {
                break;
            }
        }
    });

    if let Some(previous) = stats.0.lock_recover().replace(task) {
        previous.abort();
    }

    Ok(())
}

#[tauri::command]
pub async fn stop_node_stats(app: tauri::AppHandle) -> Result<()> {
    let stats = app.state::<NodeStatsState>();
    if let Some(task) = stats.0.lock_recover().take() {
        task.abort();
    }

    Ok(())
}

setting_cmd!(get get_listening_port -> u16, get_swarm_listening_port);
setting_cmd!(set set_listening_port(port: Option<u16>), set_swarm_listening_port);
setting_cmd!(try get_local_api_config -> LocalApiConfig, api_server_config);
setting_cmd!(set set_local_api_config(config: LocalApiConfig), set_api_server_config);

#[tauri::command]
pub async fn generate_local_api_token(state: tauri::State<'_, AppState>) -> Result<String> {
    let db = state.db.clone();

    let token = tokio::task::spawn_blocking(move || set_new_api_server_password(&db))
        .await
        .ok_kursal(KursalError::Crypto)??;
    Ok(token)
}

#[tauri::command]
pub async fn get_cli_install_status() -> Result<crate::cli_install::CliInstallStatus> {
    crate::cli_install::status()
}

#[tauri::command]
pub async fn set_cli_installed(installed: bool) -> Result<crate::cli_install::CliInstallStatus> {
    crate::cli_install::set_installed(installed)
}

#[tauri::command]
pub async fn delete_all_local_data(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<()> {
    reset_full_app(state.db())?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use std::sync::atomic::Ordering;
        use tauri::Manager;
        app.state::<crate::background::BackgroundState>()
            .explicit_quit
            .store(true, Ordering::Relaxed);
    }

    app.exit(0);

    Ok(())
}

#[tauri::command]
pub async fn clear_message_history(
    state: tauri::State<'_, AppState>,
    contact_id: Option<String>, // None = ALL CONTACTS
) -> Result<()> {
    if let Some(contact_id) = contact_id {
        delete_message_history_for(state.db(), contact_id)?;
    } else {
        delete_message_history_all(state.db())?;
    }

    Ok(())
}

#[tauri::command]
pub async fn get_peer_rotation_interval(state: tauri::State<'_, AppState>) -> Result<String> {
    let result = match kursal_core::storage::get_peer_rotation_interval(state.db()) {
        21_600 => "6h",
        43_200 => "12h",
        108_000 => "30h",
        604_800 => "7d",
        _ => "manual",
    };

    Ok(result.to_string())
}
#[tauri::command]
pub async fn set_peer_rotation_interval(
    state: tauri::State<'_, AppState>,
    interval: String,
) -> Result<()> {
    let result: u64 = match interval.as_str() {
        "6h" => 21_600,
        "12h" => 43_200,
        "30h" => 108_000,
        "7d" => 604_800,
        _ => 0,
    };

    kursal_core::storage::set_peer_rotation_interval(state.db(), result)?;

    Ok(())
}

setting_cmd!(get get_typing_indicators_enabled -> bool, kursal_core::storage::get_typing_indicators_enabled);
setting_cmd!(set set_typing_indicators_enabled(value: bool), kursal_core::storage::set_typing_indicators_enabled);

setting_cmd!(get get_read_receipts_enabled -> bool, kursal_core::storage::get_read_receipts_enabled);
setting_cmd!(set set_read_receipts_enabled(value: bool), kursal_core::storage::set_read_receipts_enabled);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactMetaDto {
    pub contact_id: String,
    pub muted: bool,
    pub last_seen_at: Option<u64>,
    pub last_message_at: Option<u64>,
    pub alias: Option<String>,
    pub terminated: bool,
}

#[tauri::command]
pub async fn set_contact_muted(
    state: tauri::State<'_, AppState>,
    contact_id: String,
    value: bool,
) -> Result<()> {
    kursal_core::storage::set_contact_muted(state.db(), &contact_id, value).map_err(Into::into)
}

#[tauri::command]
pub async fn set_contact_alias(
    state: tauri::State<'_, AppState>,
    contact_id: String,
    value: Option<String>,
) -> Result<()> {
    kursal_core::storage::set_contact_alias(state.db(), &contact_id, value).map_err(Into::into)
}

#[tauri::command]
pub async fn get_contact_meta(state: tauri::State<'_, AppState>) -> Result<Vec<ContactMetaDto>> {
    let db = state.db();
    let contacts = kursal_core::contacts::Contact::load_all(db)?;
    Ok(contacts
        .into_iter()
        .map(|c| {
            let id = hex::encode(c.user_id.0);
            let last_message_at = StoredMessage::load_recent(db, &c.user_id, 1, None)
                .ok()
                .and_then(|msgs| msgs.first().map(|m| m.id.timestamp_secs()));
            ContactMetaDto {
                muted: kursal_core::storage::get_contact_muted(db, &id),
                last_seen_at: kursal_core::storage::get_contact_last_seen(db, &id),
                last_message_at,
                alias: kursal_core::storage::get_contact_alias(db, &id),
                terminated: kursal_core::storage::get_contact_terminated(db, &id),
                contact_id: id,
            }
        })
        .collect())
}

#[tauri::command]
pub async fn get_ui_state(
    state: tauri::State<'_, AppState>,
    key: String,
) -> Result<Option<String>> {
    kursal_core::storage::get_ui_state(state.db(), &key).map_err(Into::into)
}
#[tauri::command]
pub async fn set_ui_state(
    state: tauri::State<'_, AppState>,
    key: String,
    value: String,
) -> Result<()> {
    kursal_core::storage::set_ui_state(state.db(), &key, &value).map_err(Into::into)
}

setting_cmd!(get get_call_sample_rate -> u32, kursal_core::storage::get_call_sample_rate);
setting_cmd!(set set_call_sample_rate(rate: u32), kursal_core::storage::set_call_sample_rate);

setting_cmd!(get get_video_quality -> u32, kursal_core::storage::get_video_quality);
setting_cmd!(set set_video_quality(quality: u32), kursal_core::storage::set_video_quality);

// OUTSIDE cmd_wrapper

#[tauri::command]
pub async fn export_backup(state: tauri::State<'_, AppState>, password: String) -> Result<Vec<u8>> {
    let app_data_dir = app_data_dir()?;

    generate_backup(
        password,
        &state.keychain_config,
        app_data_dir,
        &state.db_path,
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn import_backup(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
    password: String,
    bytes: Vec<u8>,
) -> Result<()> {
    let app_data_dir = app_data_dir()?;

    load_backup(
        password,
        bytes,
        &state.db_path,
        &state.keychain_config,
        app_data_dir,
    )
    .await?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use std::sync::atomic::Ordering;
        use tauri::Manager;
        app.state::<crate::background::BackgroundState>()
            .explicit_quit
            .store(true, Ordering::Relaxed);
    }

    app.restart()
}

setting_cmd!(get get_updater_enabled -> bool, kursal_core::storage::get_updater_enabled);
setting_cmd!(set set_updater_enabled(value: bool), kursal_core::storage::set_updater_enabled);
setting_cmd!(get get_update_channel -> String, kursal_core::storage::get_update_channel);
setting_cmd!(set ref set_update_channel(channel: String), kursal_core::storage::set_update_channel);
setting_cmd!(get get_background_mode -> bool, kursal_core::storage::get_background_mode);

#[tauri::command]
pub async fn set_background_mode(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    value: bool,
) -> Result<()> {
    kursal_core::storage::set_background_mode(state.db(), value)?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::background::{BackgroundState, build_tray, remove_tray};
        use std::sync::atomic::Ordering;
        use tauri::Manager;

        app.state::<BackgroundState>()
            .background_enabled
            .store(value, Ordering::Relaxed);

        if value {
            let _ = build_tray(&app);
        } else {
            remove_tray(&app);
        }
    }

    let _ = &app;
    Ok(())
}

#[tauri::command]
pub fn set_busy_state(app: tauri::AppHandle, call_active: bool, transfer_active: bool) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::background::{BackgroundState, request_quit};
        use std::sync::atomic::Ordering;
        use tauri::Manager;

        let Some(bg) = app.try_state::<BackgroundState>() else {
            return;
        };
        bg.call_active.store(call_active, Ordering::Relaxed);
        bg.transfer_active.store(transfer_active, Ordering::Relaxed);

        if !call_active && !transfer_active && bg.quit_when_idle.swap(false, Ordering::Relaxed) {
            request_quit(&app);
        }
    }

    let _ = (&app, call_active, transfer_active);
}

#[tauri::command]
pub fn set_close_explainer_pending(app: tauri::AppHandle, value: bool) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::background::BackgroundState;
        use std::sync::atomic::Ordering;
        use tauri::Manager;

        if let Some(bg) = app.try_state::<BackgroundState>() {
            bg.close_explainer_pending.store(value, Ordering::Relaxed);
        }
    }

    let _ = (&app, value);
}

#[tauri::command]
pub fn set_tray_unread(app: tauri::AppHandle, count: usize) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::background::{BackgroundState, refresh_tray};
        use std::sync::atomic::Ordering;
        use tauri::Manager;

        if let Some(bg) = app.try_state::<BackgroundState>() {
            bg.unread.store(count, Ordering::Relaxed);
            refresh_tray(&app);
        }
    }

    let _ = (&app, count);
}

#[tauri::command]
pub fn close_to_background(app: tauri::AppHandle, until_idle: bool) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    crate::background::close_to_background(&app, until_idle);

    let _ = (&app, until_idle);
}

#[tauri::command]
pub fn close_force_quit(app: tauri::AppHandle) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    crate::background::request_quit(&app);

    let _ = &app;
}

setting_cmd!(set ref set_notification_preview(value: String), kursal_core::storage::set_notification_preview);
setting_cmd!(set ref set_notification_dnd(value: String), kursal_core::storage::set_notification_dnd);

#[tauri::command]
pub async fn check_for_updates(app: tauri::AppHandle) -> std::result::Result<(), String> {
    crate::update::check(app, true).await
}

#[tauri::command]
pub async fn open_log_folder(app: tauri::AppHandle) -> Result<()> {
    if let Ok(log_dir) = crate::dirs::logs_dir() {
        app.opener()
            .open_path(log_dir.to_string_lossy(), None::<&str>)
            .ok_kursal(KursalError::Storage)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn open_files_folder(app: tauri::AppHandle) -> Result<()> {
    if let Ok(app_data_dir) = app_data_dir() {
        let dir = incoming_root(app_data_dir);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(KursalError::Io)?;

        app.opener()
            .open_path(dir.to_string_lossy(), None::<&str>)
            .ok_kursal(KursalError::Storage)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn frontend_ready(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    links: tauri::State<'_, DeepLinks>,
) -> Result<()> {
    let urls = {
        let mut queue = links.0.lock_recover();
        queue.frontend_ready = true;
        std::mem::take(&mut queue.pending)
    };

    if !urls.is_empty() {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let _ = crate::background::show_or_create_main(&_app);

        dispatch_deep_links(&state, urls).await;
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    crate::background::drain_pending_signal(&_app);

    Ok(())
}

#[tauri::command]
pub async fn restart_app(app: tauri::AppHandle) {
    app.request_restart();
}

#[tauri::command]
pub async fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    let len = paths.len();
    tokio::task::spawn_blocking(move || {
        paths
            .iter()
            .map(|p| std::path::Path::new(p).try_exists().unwrap_or(false))
            .collect()
    })
    .await
    .unwrap_or_else(|_| vec![true; len])
}
