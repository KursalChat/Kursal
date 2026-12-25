use crate::MapKursalResult;
use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry as HashMapEntry};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex as StdMutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::{
    KursalError, Result,
    api::AppEvent,
    contacts::Contact,
    crypto::stream::{derive_stream_key, stream_decrypt_aad, stream_encrypt_aad},
    first_contact::{FileTransferMessage, WireMessage},
    identity::UserId,
    messaging::enums::MessageId,
    network::swarm::{
        FILE_CHUNK_SIZE, FileStreamRoute, StreamWrite, SwarmCommand, routable_multiaddrs,
    },
    storage::{
        SharedDatabase, TABLE_FILE_TRANSFERS,
        filetransfer::{hash_file, outgoing_offer_dir, outgoing_pending_dir, sanitize_filename},
        get_timestamp_secs, image_metadata,
    },
};
use libp2p::PeerId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    sync::{mpsc, oneshot},
};

pub const STALE_TRANSFER_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
const LOCAL_ROUTE_GRACE: Duration = Duration::from_millis(750);
const DIRECT_ROUTE_GRACE: Duration = Duration::from_secs(1);
const RELAY_ROUTE_TIMEOUT: Duration = Duration::from_secs(5);
const PROGRESS_LOG_EVERY: u64 = 1000;
const PROGRESS_EVENTS_PER_TRANSFER: u64 = 2000;
const MAX_CANCELLED_TRACKED: usize = 512;
const PERSIST_EVERY_CHUNKS: u64 = 32;
const PERSIST_INTERVAL: Duration = Duration::from_millis(500);
const ACTIVE_RECEIVE_IDLE: Duration = Duration::from_secs(30);

fn progress_event_step(chunk_count: u64) -> u64 {
    chunk_count.div_ceil(PROGRESS_EVENTS_PER_TRANSFER).max(1)
}

fn received_path_key(contact_hex: &str, offer_hex: &str) -> String {
    format!("recvpath:{contact_hex}:{offer_hex}")
}

pub fn attach_file_paths(
    db: &crate::storage::Database,
    rows: &mut [crate::dto::MessageResponse],
) -> Result<()> {
    for row in rows.iter_mut() {
        let Some(details) = row.file_details.as_mut() else {
            continue;
        };
        let pair = format!("{}:{}", row.contact_id, row.id);

        let received = db
            .raw_read(TABLE_FILE_TRANSFERS, &format!("recvpath:{pair}"))?
            .and_then(|bytes| String::from_utf8(bytes).ok());
        let path = match received {
            Some(path) => Some(path),
            None => db
                .raw_read(TABLE_FILE_TRANSFERS, &format!("send:{pair}"))?
                .and_then(|bytes| FileTransferEntry::deserialize(&bytes).ok())
                .map(|entry| entry.path),
        };

        let Some(path) = path.filter(|path| Path::new(path).is_file()) else {
            continue;
        };
        if image_metadata::has_dimension_ext(&details.filename)
            && let Some((width, height)) = image_metadata::media_dimensions(Path::new(&path))
        {
            details.width = Some(width);
            details.height = Some(height);
        }
        details.autodownload_path = Some(path);
    }

    Ok(())
}

fn lock_or_recover<T>(mutex: &StdMutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn move_into_place(source: &Path, dest: &Path) -> Result<()> {
    if std::fs::rename(source, dest).is_ok() {
        return Ok(());
    }
    std::fs::copy(source, dest).map_err(KursalError::Io)?;
    let _ = std::fs::remove_file(source);
    Ok(())
}

enum PendingCleanup {
    File(PathBuf),
    Dir(PathBuf),
}

fn pending_cleanup(source: &Path, pending_dir: &Path) -> Option<PendingCleanup> {
    let pending_dir = std::fs::canonicalize(pending_dir).ok()?;
    let source = std::fs::canonicalize(source).ok()?;
    let mut parts = source.strip_prefix(&pending_dir).ok()?.components();
    let first = parts.next()?;
    match (parts.next(), parts.next()) {
        (None, _) => Some(PendingCleanup::File(source)),
        (Some(_), None) => Some(PendingCleanup::Dir(pending_dir.join(first))),
        _ => None,
    }
}

fn discard_pending(cleanup: PendingCleanup) {
    let _ = match cleanup {
        PendingCleanup::File(path) => std::fs::remove_file(path),
        PendingCleanup::Dir(path) => std::fs::remove_dir_all(path),
    };
}

pub async fn stage_outgoing(
    app_data_dir: PathBuf,
    contact_hex: String,
    offer_hex: String,
    source: PathBuf,
    filename: String,
    allow_unstripped: bool,
) -> Result<Option<PathBuf>> {
    tokio::task::spawn_blocking(move || -> Result<Option<PathBuf>> {
        let pending_dir = outgoing_pending_dir(&app_data_dir);
        let cleanup = pending_cleanup(&source, &pending_dir);
        let from_pending = cleanup.is_some();

        let plan = match image_metadata::plan_strip(&source) {
            Err(KursalError::UnstrippableImage) if allow_unstripped => {
                image_metadata::StripPlan::identity()
            }
            other => other?,
        };
        if !plan.changed() && !from_pending {
            return Ok(None);
        }

        let dir = outgoing_offer_dir(&app_data_dir, &contact_hex, &offer_hex);
        std::fs::create_dir_all(&dir).map_err(KursalError::Io)?;
        let dest = dir.join(sanitize_filename(&filename));

        if plan.changed() {
            image_metadata::write_stripped(&source, &dest, &plan)?;
        } else {
            move_into_place(&source, &dest)?;
        }
        if let Some(cleanup) = cleanup {
            discard_pending(cleanup);
        }

        Ok(Some(dest))
    })
    .await
    .ok_kursal(KursalError::Storage)?
}

pub fn remove_outgoing_offer(app_data_dir: &Path, contact_hex: &str, offer_hex: &str) {
    let dir = outgoing_offer_dir(app_data_dir, contact_hex, offer_hex);
    let _ = std::fs::remove_dir_all(dir);
}

pub(crate) fn remove_unsent_offer(
    db: &SharedDatabase,
    contact_id: &UserId,
    offer_id: &MessageId,
) -> Result<()> {
    let contact_hex = hex::encode(contact_id.0);
    let offer_hex = hex::encode(offer_id.0);
    let key = format!("send:{contact_hex}:{offer_hex}");

    let Some(bytes) = db.raw_read(TABLE_FILE_TRANSFERS, &key)? else {
        return Ok(());
    };
    db.raw_delete(TABLE_FILE_TRANSFERS, &key)?;

    let entry = FileTransferEntry::deserialize(&bytes)?;
    let staged_dir = outgoing_offer_dir(Path::new(""), &contact_hex, &offer_hex);
    if let Some(dir) = Path::new(&entry.path).parent()
        && dir.ends_with(staged_dir)
    {
        let _ = std::fs::remove_dir_all(dir);
    }

    Ok(())
}

pub async fn cleanup_stale_transfers(db: SharedDatabase, max_age_secs: u64) -> Result<()> {
    let now = get_timestamp_secs()?;

    let partial = db.raw_range(TABLE_FILE_TRANSFERS, "recvprog:", "recvprog;", None)?;
    for (key, bytes) in partial {
        if let Ok(entry) = FileReceiveEntry::deserialize(&bytes)
            && now.saturating_sub(entry.created_at) > max_age_secs
        {
            let _ = std::fs::remove_file(&entry.save_path);
            db.raw_delete(TABLE_FILE_TRANSFERS, &key)?;
        }
    }

    Ok(())
}

pub async fn remove_contact_transfers(db: SharedDatabase, contact_id: &UserId) -> Result<()> {
    let contact_hex = hex::encode(contact_id.0);

    for prefix in ["send", "recv", "recvprog", "recvpath"] {
        let start = format!("{prefix}:{contact_hex}:");
        let end = format!("{prefix}:{contact_hex};");
        let entries = db.raw_range(TABLE_FILE_TRANSFERS, &start, &end, None)?;

        for (key, bytes) in entries {
            let offer_hex = key.rsplit(':').next().unwrap_or_default();
            if let Ok(offer_bytes) = hex::decode(offer_hex)
                && let Ok(offer_arr) = <[u8; 16]>::try_from(offer_bytes)
            {
                mark_transfer_cancelled(offer_arr);
            }

            if prefix == "recvprog"
                && let Ok(entry) = FileReceiveEntry::deserialize(&bytes)
            {
                let _ = std::fs::remove_file(&entry.save_path);
            }

            db.raw_delete(TABLE_FILE_TRANSFERS, &key)?;
        }
    }

    Ok(())
}

#[derive(Serialize, Deserialize)]
pub struct FileTransferEntry {
    pub path: String,
    pub my_random: [u8; 32],
    pub shared_at: u64,
    pub last_accessed_at: Option<u64>,
    pub size_bytes: u64,
}
impl FileTransferEntry {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

#[derive(Serialize, Deserialize)]
pub struct FileIncomingEntry {
    pub their_random: [u8; 32],
    pub file_size: u64,
    pub hash: [u8; 32],
    pub created_at: u64,
}
impl FileIncomingEntry {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

#[derive(Serialize, Deserialize)]
pub struct FileReceiveEntry {
    pub key: [u8; 32],
    pub my_random: [u8; 32],
    pub file_size: u64,
    pub save_path: String,
    pub received_chunks: Vec<u8>,
    pub expected_hash: [u8; 32],
    pub created_at: u64,
}
impl FileReceiveEntry {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

#[derive(Default)]
struct CancelledSet {
    ids: HashSet<[u8; 16]>,
    order: VecDeque<[u8; 16]>,
}

impl CancelledSet {
    fn insert(&mut self, offer_id: [u8; 16]) {
        if !self.ids.insert(offer_id) {
            return;
        }
        self.order.push_back(offer_id);
        if self.order.len() > MAX_CANCELLED_TRACKED
            && let Some(oldest) = self.order.pop_front()
        {
            self.ids.remove(&oldest);
        }
    }

    fn remove(&mut self, offer_id: &[u8; 16]) -> bool {
        if !self.ids.remove(offer_id) {
            return false;
        }
        self.order.retain(|id| id != offer_id);
        true
    }

    fn contains(&self, offer_id: &[u8; 16]) -> bool {
        self.ids.contains(offer_id)
    }
}

static CANCELLED_TRANSFERS: LazyLock<StdMutex<CancelledSet>> =
    LazyLock::new(|| StdMutex::new(CancelledSet::default()));

static FINALIZING: LazyLock<StdMutex<HashSet<[u8; 16]>>> =
    LazyLock::new(|| StdMutex::new(HashSet::new()));

struct FinalizeGuard([u8; 16]);

impl FinalizeGuard {
    fn acquire(offer_id: [u8; 16]) -> Option<Self> {
        lock_or_recover(&FINALIZING)
            .insert(offer_id)
            .then_some(Self(offer_id))
    }
}

impl Drop for FinalizeGuard {
    fn drop(&mut self) {
        lock_or_recover(&FINALIZING).remove(&self.0);
    }
}

type SendTask = (u64, tokio::task::AbortHandle);
static SEND_TASKS: LazyLock<StdMutex<HashMap<[u8; 16], SendTask>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));
static SEND_TASK_SEQ: AtomicU64 = AtomicU64::new(0);

#[allow(clippy::too_many_arguments)]
pub fn spawn_send_file_chunks(
    contact: Contact,
    offer_id: MessageId,
    file_path: String,
    my_random: [u8; 32],
    their_random: [u8; 32],
    received_chunks: Vec<u8>,
    cmd_tx: mpsc::Sender<SwarmCommand>,
    event_tx: mpsc::Sender<AppEvent>,
) {
    let key = offer_id.0;
    let seq = SEND_TASK_SEQ.fetch_add(1, Ordering::Relaxed);

    let mut tasks = lock_or_recover(&SEND_TASKS);
    if let Some((_, previous)) = tasks.remove(&key) {
        previous.abort();
    }

    let handle = tokio::spawn(async move {
        if let Err(err) = send_file_chunks(
            contact,
            offer_id,
            file_path,
            my_random,
            their_random,
            received_chunks,
            cmd_tx,
            event_tx,
        )
        .await
        {
            log::warn!("file transfer failed: {err:?}");
        }
        let mut tasks = lock_or_recover(&SEND_TASKS);
        if tasks.get(&key).is_some_and(|(current, _)| *current == seq) {
            tasks.remove(&key);
        }
    });

    tasks.insert(key, (seq, handle.abort_handle()));
}

pub fn mark_transfer_cancelled(offer_id: [u8; 16]) {
    lock_or_recover(&CANCELLED_TRANSFERS).insert(offer_id);
    if let Some((_, handle)) = lock_or_recover(&SEND_TASKS).remove(&offer_id) {
        handle.abort();
    }
}

pub fn take_transfer_cancelled(offer_id: &[u8; 16]) -> bool {
    lock_or_recover(&CANCELLED_TRANSFERS).remove(offer_id)
}

pub fn clear_transfer_cancelled(offer_id: &[u8; 16]) {
    lock_or_recover(&CANCELLED_TRANSFERS).remove(offer_id);
}

fn is_transfer_cancelled(offer_id: &[u8; 16]) -> bool {
    lock_or_recover(&CANCELLED_TRANSFERS).contains(offer_id)
}

pub async fn apply_cancel(
    db: SharedDatabase,
    contact_id: &UserId,
    offer_id: [u8; 16],
    event_tx: &mpsc::Sender<AppEvent>,
) -> Result<()> {
    mark_transfer_cancelled(offer_id);

    let contact_hex = hex::encode(contact_id.0);
    let offer_hex = hex::encode(offer_id);
    let prog_key = format!("recvprog:{contact_hex}:{offer_hex}");

    {
        if let Ok(Some(bytes)) = db.raw_read(TABLE_FILE_TRANSFERS, &prog_key)
            && let Ok(entry) = FileReceiveEntry::deserialize(&bytes)
        {
            let _ = std::fs::remove_file(&entry.save_path);
        }
        let _ = db.raw_delete(TABLE_FILE_TRANSFERS, &prog_key);
        let _ = db.raw_delete(
            TABLE_FILE_TRANSFERS,
            &received_path_key(&contact_hex, &offer_hex),
        );
    }

    event_tx
        .send(AppEvent::FileTransferFailed {
            contact_id: contact_id.clone(),
            transfer_id: MessageId(offer_id),
            reason: "cancelled".to_string(),
        })
        .await
        .ok();

    Ok(())
}

pub fn chunk_received(received_chunks: &[u8], index: usize) -> bool {
    received_chunks
        .get(index / 8)
        .map(|byte| byte & (1 << (index % 8)) != 0)
        .unwrap_or(false)
}

#[allow(clippy::cast_possible_truncation)]
pub fn all_chunks_received(received_chunks: &[u8], file_size: u64) -> bool {
    let chunk_count = file_size.div_ceil(FILE_CHUNK_SIZE as u64) as usize;
    if chunk_count == 0 {
        return true;
    }
    if received_chunks.len() < chunk_count.div_ceil(8) {
        return false;
    }
    received_chunks.iter().enumerate().all(|(i, byte)| {
        let bits_in_byte = (chunk_count - i * 8).min(8);
        let mask = if bits_in_byte >= 8 {
            0xFFu8
        } else {
            (1u8 << bits_in_byte) - 1
        };
        byte & mask == mask
    })
}

pub async fn finalize_transfer(
    db: SharedDatabase,
    contact_id: &UserId,
    offer_id: [u8; 16],
    entry: &FileReceiveEntry,
    event_tx: &mpsc::Sender<AppEvent>,
) -> Result<()> {
    let contact_hex = hex::encode(contact_id.0);
    let offer_hex = hex::encode(offer_id);
    let prog_key = format!("recvprog:{contact_hex}:{offer_hex}");

    let Some(_guard) = FinalizeGuard::acquire(offer_id) else {
        return Ok(());
    };

    if db.raw_read(TABLE_FILE_TRANSFERS, &prog_key)?.is_none() {
        return Ok(());
    }

    let hash_path = entry.save_path.clone();
    let actual_hash = tokio::task::spawn_blocking(move || hash_file(&hash_path))
        .await
        .ok_kursal(KursalError::Storage)??;

    db.raw_delete(TABLE_FILE_TRANSFERS, &prog_key)?;
    if actual_hash == entry.expected_hash {
        log::info!("[file] transfer {offer_hex} complete, hash ok");
        db.raw_write(
            TABLE_FILE_TRANSFERS,
            &received_path_key(&contact_hex, &offer_hex),
            entry.save_path.as_bytes(),
        )?;
        let dimensions = if image_metadata::has_dimension_ext(&entry.save_path) {
            let path = PathBuf::from(&entry.save_path);
            tokio::task::spawn_blocking(move || image_metadata::media_dimensions(&path))
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        event_tx
            .send(AppEvent::FileReceived {
                contact_id: contact_id.clone(),
                transfer_id: MessageId(offer_id),
                save_path: entry.save_path.clone(),
                dimensions,
            })
            .await
            .ok();
    } else {
        log::warn!("[file] hash mismatch for {offer_hex}, discarding");
        let _ = std::fs::remove_file(&entry.save_path);
        event_tx
            .send(AppEvent::FileTransferFailed {
                contact_id: contact_id.clone(),
                transfer_id: MessageId(offer_id),
                reason: "hash_mismatch".to_string(),
            })
            .await
            .ok();
    }

    Ok(())
}

struct ActiveReceive {
    entry: FileReceiveEntry,
    file: File,
    contact_id: UserId,
    prog_key: String,
    chunks_received: u64,
    unsaved: u64,
    last_touched: Instant,
}

impl ActiveReceive {
    async fn persist(&mut self, db: &SharedDatabase) -> Result<()> {
        if self.unsaved == 0 {
            return Ok(());
        }
        self.file.flush().await.map_err(KursalError::Io)?;
        db.raw_write(
            TABLE_FILE_TRANSFERS,
            &self.prog_key,
            &self.entry.serialize()?,
        )?;
        self.unsaved = 0;
        Ok(())
    }

    fn persist_due(&self) -> bool {
        self.unsaved >= PERSIST_EVERY_CHUNKS || self.last_touched.elapsed() >= PERSIST_INTERVAL
    }
}

pub async fn file_chunk_loop(
    mut chunk_rx: mpsc::Receiver<(PeerId, FileTransferMessage)>,
    db: SharedDatabase,
    event_tx: mpsc::Sender<AppEvent>,
) {
    let mut active: HashMap<[u8; 16], ActiveReceive> = HashMap::new();
    let mut ticker = tokio::time::interval(PERSIST_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            received = chunk_rx.recv() => {
                let Some((from, chunk)) = received else { break };
                if let Err(err) = handle_file_chunk(from, chunk, &db, &event_tx, &mut active).await {
                    log::warn!("[file] chunk handling failed: {err}");
                }
            }
            _ = ticker.tick() => sweep_active(&db, &mut active).await,
        }
    }

    sweep_active(&db, &mut active).await;
}

async fn sweep_active(db: &SharedDatabase, active: &mut HashMap<[u8; 16], ActiveReceive>) {
    let keys: Vec<[u8; 16]> = active.keys().copied().collect();

    for key in keys {
        if is_transfer_cancelled(&key) {
            active.remove(&key);
            continue;
        }

        let Some(state) = active.get_mut(&key) else {
            continue;
        };

        if let Err(err) = state.persist(db).await {
            log::warn!(
                "[file] progress persist failed for {}: {err}",
                hex::encode(key)
            );
        }
        if state.last_touched.elapsed() >= ACTIVE_RECEIVE_IDLE {
            active.remove(&key);
        }
    }
}

async fn load_active(
    from: PeerId,
    transfer_id: [u8; 16],
    db: &SharedDatabase,
) -> Result<Option<ActiveReceive>> {
    let peer_id_str = from.to_base58();
    let known = Contact::find_by_peer_id(db, &peer_id_str)?;
    let Some(contact) = known else {
        return Ok(None);
    };
    if contact.blocked {
        return Ok(None);
    }

    let prog_key = format!(
        "recvprog:{}:{}",
        hex::encode(contact.user_id.0),
        hex::encode(transfer_id)
    );
    let Some(entry_bytes) = db.raw_read(TABLE_FILE_TRANSFERS, &prog_key)? else {
        return Ok(None);
    };
    let entry = FileReceiveEntry::deserialize(&entry_bytes)?;

    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&entry.save_path)
        .await
        .map_err(KursalError::Io)?;

    let chunks_received = entry
        .received_chunks
        .iter()
        .map(|byte| byte.count_ones() as u64)
        .sum::<u64>();

    Ok(Some(ActiveReceive {
        entry,
        file,
        contact_id: contact.user_id,
        prog_key,
        chunks_received,
        unsaved: 0,
        last_touched: Instant::now(),
    }))
}

#[allow(clippy::cast_possible_truncation)]
async fn handle_file_chunk(
    from: PeerId,
    chunk: FileTransferMessage,
    db: &SharedDatabase,
    event_tx: &mpsc::Sender<AppEvent>,
    active: &mut HashMap<[u8; 16], ActiveReceive>,
) -> Result<()> {
    if is_transfer_cancelled(&chunk.transfer_id) {
        active.remove(&chunk.transfer_id);
        return Ok(());
    }

    let state = match active.entry(chunk.transfer_id) {
        HashMapEntry::Occupied(existing) => existing.into_mut(),
        HashMapEntry::Vacant(slot) => {
            let loaded = match load_active(from, chunk.transfer_id, db).await {
                Ok(Some(loaded)) => loaded,
                Ok(None) => return Ok(()),
                Err(KursalError::Io(err))
                    if err.kind() == std::io::ErrorKind::NotFound
                        && is_transfer_cancelled(&chunk.transfer_id) =>
                {
                    return Ok(());
                }
                Err(err) => return Err(err),
            };
            slot.insert(loaded)
        }
    };

    if is_transfer_cancelled(&chunk.transfer_id) {
        active.remove(&chunk.transfer_id);
        return Ok(());
    }

    let offer_hex = hex::encode(chunk.transfer_id);
    let idx = chunk.index as usize;
    let chunk_count = state.entry.file_size.div_ceil(FILE_CHUNK_SIZE as u64) as usize;
    if idx >= chunk_count {
        log::warn!("[file] dropping out-of-range chunk {idx} for {offer_hex}");
        return Ok(());
    }
    if chunk_received(&state.entry.received_chunks, idx) {
        return Ok(());
    }

    let mut chunk_aad = [0u8; 20];
    chunk_aad[..16].copy_from_slice(&chunk.transfer_id);
    chunk_aad[16..].copy_from_slice(&chunk.index.to_be_bytes());
    let decrypted = stream_decrypt_aad(&state.entry.key, &chunk.data, &chunk_aad)?;

    let offset = chunk.index as u64 * FILE_CHUNK_SIZE as u64;
    if offset + decrypted.len() as u64 > state.entry.file_size {
        log::warn!("[file] dropping chunk {idx} exceeding file size for {offer_hex}");
        return Ok(());
    }

    state
        .file
        .seek(std::io::SeekFrom::Start(offset))
        .await
        .map_err(KursalError::Io)?;
    if is_transfer_cancelled(&chunk.transfer_id) {
        active.remove(&chunk.transfer_id);
        return Ok(());
    }
    state
        .file
        .write_all(&decrypted)
        .await
        .map_err(KursalError::Io)?;

    state.entry.received_chunks[idx / 8] |= 1 << (idx % 8);
    state.chunks_received += 1;
    state.unsaved += 1;
    state.last_touched = Instant::now();

    let all_received = all_chunks_received(&state.entry.received_chunks, state.entry.file_size);
    let chunks_received = state.chunks_received;

    if all_received || state.persist_due() {
        state.persist(db).await?;
    }

    if chunks_received == 1 || all_received || chunks_received.is_multiple_of(PROGRESS_LOG_EVERY) {
        log::info!("[file] recv progress transfer={offer_hex} {chunks_received}/{chunk_count}");
    }

    if all_received || chunks_received.is_multiple_of(progress_event_step(chunk_count as u64)) {
        event_tx
            .send(AppEvent::FileTransferProgress {
                transfer_id: MessageId(chunk.transfer_id),
                bytes_transferred: (chunks_received * FILE_CHUNK_SIZE as u64)
                    .min(state.entry.file_size),
                total_bytes: state.entry.file_size,
            })
            .await
            .ok();
    }

    if all_received {
        let Some(state) = active.remove(&chunk.transfer_id) else {
            return Ok(());
        };
        finalize_transfer(
            db.clone(),
            &state.contact_id,
            chunk.transfer_id,
            &state.entry,
            event_tx,
        )
        .await?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::cast_possible_truncation)]
pub async fn send_file_chunks(
    contact: Contact,
    offer_id: MessageId,
    file_path: String,
    my_random: [u8; 32],
    their_random: [u8; 32],
    received_chunks: Vec<u8>,
    cmd_tx: mpsc::Sender<SwarmCommand>,
    event_tx: mpsc::Sender<AppEvent>,
) -> Result<()> {
    let peer_id = PeerId::from_str(&contact.peer_id).ok_kursal(KursalError::Network)?;
    let addresses = routable_multiaddrs(&contact.known_addresses)?;
    let stream_tx = {
        let stages = [
            (FileStreamRoute::Local, LOCAL_ROUTE_GRACE),
            (FileStreamRoute::Direct, DIRECT_ROUTE_GRACE),
            (FileStreamRoute::Relay, RELAY_ROUTE_TIMEOUT),
        ];
        let mut stream_tx = None;
        let mut selected_route = None;

        for (route, timeout) in stages {
            let deadline = tokio::time::Instant::now() + timeout;
            while tokio::time::Instant::now() < deadline {
                let (reply_tx, reply_rx) = oneshot::channel();
                cmd_tx
                    .send(SwarmCommand::OpenStream {
                        peer_id,
                        addresses: addresses.clone(),
                        route,
                        reply: reply_tx,
                    })
                    .await
                    .ok_kursal(KursalError::Network)?;

                match tokio::time::timeout_at(deadline, reply_rx).await {
                    Ok(Ok(Some(stream))) => {
                        stream_tx = Some(stream);
                        selected_route = Some(route);
                        break;
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(_)) => {
                        return Err(KursalError::Network("swarm dropped reply".into()));
                    }
                    Err(_) => break,
                }

                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            if stream_tx.is_some() {
                break;
            }
        }
        let stream = stream_tx
            .ok_or_else(|| KursalError::Network("Could not open stream to peer".to_string()))?;
        log::info!("[file] selected {selected_route:?} route for transfer");
        stream
    };

    let mut file: File = File::open(&file_path).await.map_err(KursalError::Io)?;
    let file_size = file.metadata().await.map_err(KursalError::Io)?.len();
    let chunk_count = file_size.div_ceil(FILE_CHUNK_SIZE as u64);

    log::info!(
        "[file] send start transfer={} chunks={chunk_count} bytes={file_size}",
        hex::encode(offer_id.0)
    );

    let key = derive_stream_key(my_random, their_random)?;
    let mut buffer = vec![0u8; FILE_CHUNK_SIZE];

    let already_sent = received_chunks
        .iter()
        .map(|byte| byte.count_ones() as u64)
        .sum::<u64>();
    let _ = event_tx
        .send(AppEvent::FileTransferProgress {
            transfer_id: offer_id,
            bytes_transferred: (already_sent * FILE_CHUNK_SIZE as u64).min(file_size),
            total_bytes: file_size,
        })
        .await;

    let last_pending =
        (0..chunk_count).rfind(|index| !chunk_received(&received_chunks, *index as usize));
    let mut flushed: Option<oneshot::Receiver<()>> = None;
    let event_step = progress_event_step(chunk_count);
    let mut position: Option<u64> = None;

    let mut done: u64 = 0;
    for index in 0..chunk_count {
        if is_transfer_cancelled(&offer_id.0) {
            take_transfer_cancelled(&offer_id.0);
            log::info!(
                "[file] transfer {} cancelled mid-send",
                hex::encode(offer_id.0)
            );
            return Ok(());
        }

        if chunk_received(&received_chunks, index as usize) {
            done += 1;
            continue;
        }

        let offset = index * FILE_CHUNK_SIZE as u64;
        if position != Some(offset) {
            file.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(KursalError::Io)?;
        }

        let want = (file_size - offset).min(FILE_CHUNK_SIZE as u64) as usize;
        file.read_exact(&mut buffer[..want]).await.map_err(|_| {
            KursalError::Storage(format!(
                "file shrank during transfer {}, chunk {index}/{chunk_count} unreadable",
                hex::encode(offer_id.0)
            ))
        })?;
        position = Some(offset + want as u64);

        let mut chunk_aad = [0u8; 20];
        chunk_aad[..16].copy_from_slice(&offer_id.0);
        chunk_aad[16..].copy_from_slice(&(index as u32).to_be_bytes());
        let content = stream_encrypt_aad(&key, &buffer[..want], &chunk_aad)?;

        let wire = WireMessage::FileTransfer(FileTransferMessage {
            transfer_id: offer_id.0,
            index: index as u32,
            data: content,
        });

        let data = bincode::serialize(&wire)?;

        let written = (Some(index) == last_pending).then(|| {
            let (ack_tx, ack_rx) = oneshot::channel();
            flushed = Some(ack_rx);
            ack_tx
        });

        if stream_tx.send(StreamWrite { data, written }).await.is_err() {
            log::warn!(
                "[file] stream send failed at chunk {index}/{chunk_count} for transfer {}, will resume on reconnect",
                hex::encode(offer_id.0)
            );
            return Ok(());
        }

        done += 1;
        if done.is_multiple_of(PROGRESS_LOG_EVERY) {
            log::info!(
                "[file] send progress transfer={} {done}/{chunk_count}",
                hex::encode(offer_id.0)
            );
        }
        if done.is_multiple_of(event_step) {
            let _ = event_tx
                .send(AppEvent::FileTransferProgress {
                    transfer_id: offer_id,
                    bytes_transferred: (done * FILE_CHUNK_SIZE as u64).min(file_size),
                    total_bytes: file_size,
                })
                .await;
        }
    }

    if let Some(flushed) = flushed
        && flushed.await.is_err()
    {
        log::warn!(
            "[file] stream closed before transfer {} flushed, will resume on reconnect",
            hex::encode(offer_id.0)
        );
        return Ok(());
    }

    if is_transfer_cancelled(&offer_id.0) {
        take_transfer_cancelled(&offer_id.0);
        return Ok(());
    }

    log::info!(
        "[file] send done transfer={} {done}/{chunk_count} chunks",
        hex::encode(offer_id.0)
    );

    let _ = event_tx
        .send(AppEvent::FileTransferProgress {
            transfer_id: offer_id,
            bytes_transferred: file_size,
            total_bytes: file_size,
        })
        .await;

    Ok(())
}
