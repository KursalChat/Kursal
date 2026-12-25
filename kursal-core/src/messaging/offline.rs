use crate::MapKursalResult;
use crate::{
    KursalError, Result,
    api::AppEvent,
    contacts::Contact,
    crypto::{
        DEVICE_ID, derive_key_salt,
        messages::message_send,
        offline_at, offline_next_chain, offline_ratchet_step, offline_tag, offline_wrapper,
        stream::{stream_decrypt, stream_encrypt},
    },
    first_contact::WireMessage,
    identity::{TransportIdentity, UserId},
    messaging::{
        StoredMessage,
        enums::{MessageId, MessageStatus},
    },
    network::{
        dht::DHTRecord,
        kademlia::KAD_LONG_MAX_AGE,
        swarm::{
            SwarmCommand, dht_put_was_stored, get_listen_addrs, is_peer_connected,
            routable_multiaddrs,
        },
    },
    storage::{SharedDatabase, TABLE_PENDING_ACK, WriteBatch, get_timestamp_secs},
    sync::LockExt,
};
use libp2p::PeerId;
use libsignal_protocol::{IdentityKeyStore, ProtocolAddress};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
    sync::{
        Arc, LazyLock, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Mutex as TokioMutex, mpsc::Sender, oneshot};
use zeroize::{Zeroize, Zeroizing};

const OFFLINE_VERSION: u8 = 1u8;

pub const MAX_OFFLINE_MESSAGE_BYTES: usize = 50 * 1024;
pub const OFFLINE_FLUSH_SIZE_BYTES: usize = 50 * 1024;
pub const OFFLINE_FLUSH_AGE_SECS: u64 = 15;
pub const OFFLINE_FLUSH_COUNT: usize = 15;
pub const MAX_SKIPPED_KEYS: usize = 64;
pub const MAX_CATCH_UP_SLOTS: u64 = 1000;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct OfflineState {
    pub send_chain: [u8; 32],
    pub recv_chain: [u8; 32],
    pub send_counter: u64,
    pub recv_counter: u64,
    pub send_queue: Vec<QueuedDr>,
    pub queue_first_at: Option<u64>,
    pub recv_stuck_since: Option<u64>,
    pub pending_bundles: Vec<PendingBundle>,
    pub skipped_keys: Vec<SkippedKey>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct QueuedDr {
    pub message_id: Option<MessageId>,
    pub ciphertext: Vec<u8>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PendingBundle {
    pub counter: u64,
    pub bytes: Vec<u8>,
    pub created_at: u64,
    pub tag: [u8; 32],
    pub message_ids: Vec<MessageId>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SkippedKey {
    pub counter: u64,
    pub tag: [u8; 32],
    pub wrapper: [u8; 32],
}

impl Drop for SkippedKey {
    fn drop(&mut self) {
        self.tag.zeroize();
        self.wrapper.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
pub struct BundleEnvelope {
    pub version: u8,
    pub ciphertext: Vec<u8>,
}
impl BundleEnvelope {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

#[derive(Serialize, Deserialize)]
pub struct BundleInner {
    pub created_at: u64,
    pub messages: Vec<Vec<u8>>,
    pub sender_peer_id: String,
    pub sender_addresses: Vec<String>,
}
impl BundleInner {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

pub fn derive_offline_roots(
    shared_secret: &[u8],
    pq_secret: &[u8],
    my_identity_pub: &[u8],
    peer_identity_pub: &[u8],
) -> Result<([u8; 32], [u8; 32])> {
    let i_am_low = my_identity_pub < peer_identity_pub;
    let (low, high) = if i_am_low {
        (my_identity_pub, peer_identity_pub)
    } else {
        (peer_identity_pub, my_identity_pub)
    };
    let mut salt = [low, high].concat();
    let mut ikm = [shared_secret, pq_secret].concat();

    let low_to_high = derive_key_salt(&ikm, &salt, b"kursal-offline-v1-low-to-high")?;
    let high_to_low = derive_key_salt(&ikm, &salt, b"kursal-offline-v1-high-to-low")?;
    salt.zeroize();
    ikm.zeroize();

    if i_am_low {
        Ok((low_to_high, high_to_low))
    } else {
        Ok((high_to_low, low_to_high))
    }
}

pub fn recv_keys_at(state: &OfflineState, counter: u64) -> Result<Option<([u8; 32], [u8; 32])>> {
    if counter >= state.recv_counter {
        Ok(Some(offline_at(
            &state.recv_chain,
            counter - state.recv_counter,
        )?))
    } else {
        Ok(state
            .skipped_keys
            .iter()
            .find(|s| s.counter == counter)
            .map(|s| (s.tag, s.wrapper)))
    }
}

fn step_recv(state: &mut OfflineState, cache: bool) -> Result<()> {
    if cache {
        let (tag, wrapper) = offline_at(&state.recv_chain, 0)?;
        state.skipped_keys.push(SkippedKey {
            counter: state.recv_counter,
            tag,
            wrapper,
        });
    }
    let next = offline_next_chain(&state.recv_chain)?;
    state.recv_chain.zeroize();
    state.recv_chain = next;
    state.recv_counter += 1;
    Ok(())
}

fn trim_skipped(state: &mut OfflineState) {
    let excess = state.skipped_keys.len().saturating_sub(MAX_SKIPPED_KEYS);
    if excess > 0 {
        state.skipped_keys.drain(..excess);
    }
}

pub fn advance_recv_past(state: &mut OfflineState, processed_counter: u64) -> Result<()> {
    while state.recv_counter <= processed_counter {
        let cache = state.recv_counter < processed_counter;
        step_recv(state, cache)?;
    }
    trim_skipped(state);
    Ok(())
}

pub fn catch_up_recv(state: &mut OfflineState, sender_next_slot: u64) -> Result<()> {
    let furthest = state.recv_counter.saturating_add(MAX_CATCH_UP_SLOTS);
    let target = sender_next_slot.min(furthest);
    if target <= state.recv_counter {
        return Ok(());
    }

    let first_kept = target.saturating_sub(MAX_SKIPPED_KEYS as u64);
    while state.recv_counter < target {
        let cache = state.recv_counter >= first_kept;
        step_recv(state, cache)?;
    }
    trim_skipped(state);
    state.recv_stuck_since = None;
    Ok(())
}

pub fn skip_recv_current(state: &mut OfflineState) -> Result<()> {
    step_recv(state, true)?;
    trim_skipped(state);
    Ok(())
}

pub fn consume_skipped(state: &mut OfflineState, counter: u64) {
    state.skipped_keys.retain(|s| s.counter != counter);
}

pub fn encode_bundle(
    wrapper_key: &[u8; 32],
    messages: Vec<Vec<u8>>,
    sender_addresses: Vec<String>,
    sender_peer_id: String,
) -> Result<Vec<u8>> {
    let now = get_timestamp_secs()?;

    let inner = BundleInner {
        created_at: now,
        messages,
        sender_addresses,
        sender_peer_id,
    };
    let inner_bytes = inner.serialize()?;

    let ciphertext = stream_encrypt(wrapper_key, &inner_bytes)?;

    let envelope = BundleEnvelope {
        version: OFFLINE_VERSION,
        ciphertext,
    };

    envelope.serialize()
}

pub fn decode_bundle(tag: &[u8; 32], wrapper_key: &[u8; 32], raw: &[u8]) -> Result<BundleInner> {
    let inner_bytes = DHTRecord::deserialize(tag, raw)?;

    let env = BundleEnvelope::deserialize(&inner_bytes)?;
    if env.version != OFFLINE_VERSION {
        return Err(KursalError::Network("Invalid offline version".to_string()));
    }

    let inner = stream_decrypt(wrapper_key, &env.ciphertext)?;

    BundleInner::deserialize(&inner)
}

pub async fn new_offline_state(
    db: &SharedDatabase,
    peer_identity_pub: &[u8],
    classical_secret: &[u8],
    pq_secret: &[u8],
) -> Result<OfflineState> {
    let keypair = db
        .get_identity_key_pair()
        .await
        .ok_kursal(KursalError::Crypto)?;

    let my_identity_pub = keypair.public_key().serialize().to_vec();

    let (send_chain, recv_chain) = derive_offline_roots(
        classical_secret,
        pq_secret,
        &my_identity_pub,
        peer_identity_pub,
    )?;

    Ok(OfflineState {
        send_chain,
        recv_chain,
        ..Default::default()
    })
}

#[allow(clippy::type_complexity)]
static OFFLINE_LOCKS: LazyLock<StdMutex<HashMap<[u8; 32], Arc<TokioMutex<()>>>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

static FLUSH_SCHEDULED: LazyLock<StdMutex<HashMap<[u8; 32], Arc<AtomicBool>>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

static PENDING_DIRECT_RETRY: LazyLock<StdMutex<HashMap<MessageId, Instant>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

fn claim_pending_direct_retry(id: &MessageId) -> bool {
    let now = Instant::now();
    let window = Duration::from_secs(DIRECT_ACK_DEADLINE_SECS);
    let mut map = PENDING_DIRECT_RETRY.lock_recover();
    if map
        .get(id)
        .is_some_and(|last| now.saturating_duration_since(*last) < window)
    {
        return false;
    }
    if map.len() >= 512 {
        map.retain(|_, last| now.saturating_duration_since(*last) < window);
    }
    map.insert(*id, now);
    true
}

fn clear_pending_direct_retry(id: &MessageId) {
    PENDING_DIRECT_RETRY.lock_recover().remove(id);
}

fn offline_lock_for(user_id: &UserId) -> Arc<TokioMutex<()>> {
    let mut map = OFFLINE_LOCKS.lock_recover();
    map.entry(user_id.0)
        .or_insert_with(|| Arc::new(TokioMutex::new(())))
        .clone()
}

fn try_set_flush_scheduled(user_id: &UserId) -> bool {
    let flag = {
        let mut map = FLUSH_SCHEDULED.lock_recover();
        map.entry(user_id.0)
            .or_insert_with(|| Arc::new(AtomicBool::new(false)))
            .clone()
    };
    !flag.swap(true, Ordering::SeqCst)
}

fn clear_flush_scheduled(user_id: &UserId) {
    let map = FLUSH_SCHEDULED.lock_recover();
    if let Some(flag) = map.get(&user_id.0) {
        flag.store(false, Ordering::SeqCst);
    }
}

pub async fn update_offline<T, F>(db: &SharedDatabase, user_id: &UserId, f: F) -> Result<Option<T>>
where
    F: FnOnce(&mut OfflineState) -> Result<T>,
{
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    let Some(mut contact) = Contact::load(db, user_id)? else {
        return Ok(None);
    };
    let out = f(&mut contact.offline)?;
    contact.save_offline_if_exists(db)?;
    Ok(Some(out))
}

pub async fn update_contact<F>(
    db: &SharedDatabase,
    user_id: &UserId,
    f: F,
) -> Result<Option<Contact>>
where
    F: FnOnce(&mut Contact) -> bool,
{
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    Contact::update_if_exists(db, user_id, f)
}

#[derive(Clone, Copy)]
pub enum QueueKind {
    FirstSend,
    FollowUp(MessageId),
    Other,
}

#[derive(Default)]
struct NeverSent {
    messages: HashSet<MessageId>,
    follow_ups: Vec<(MessageId, Vec<u8>)>,
    dropped: HashSet<MessageId>,
}

static NEVER_SENT: LazyLock<StdMutex<HashMap<[u8; 32], NeverSent>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

fn mark_never_sent(
    user_id: &UserId,
    message_id: Option<MessageId>,
    kind: QueueKind,
    ciphertext: &[u8],
) {
    let mut map = NEVER_SENT.lock_recover();
    let entry = map.entry(user_id.0).or_default();
    match (kind, message_id) {
        (QueueKind::FirstSend, Some(id)) => {
            entry.messages.insert(id);
        }
        (QueueKind::FollowUp(target), _) if entry.messages.contains(&target) => {
            entry.follow_ups.push((target, ciphertext.to_vec()));
        }
        _ => {}
    }
}

fn is_never_sent(user_id: &UserId, message_id: &MessageId) -> bool {
    NEVER_SENT
        .lock_recover()
        .get(&user_id.0)
        .is_some_and(|entry| entry.messages.contains(message_id))
}

pub(crate) fn was_dropped_unsent(user_id: &UserId, message_id: &MessageId) -> bool {
    NEVER_SENT
        .lock_recover()
        .get(&user_id.0)
        .is_some_and(|entry| entry.dropped.contains(message_id))
}

pub(crate) fn forget_never_sent(user_id: &UserId, message_id: &MessageId) {
    if let Some(entry) = NEVER_SENT.lock_recover().get_mut(&user_id.0) {
        entry.messages.remove(message_id);
        entry.follow_ups.retain(|(target, _)| target != message_id);
    }
}

fn forget_all_never_sent(user_id: &UserId) {
    if let Some(entry) = NEVER_SENT.lock_recover().get_mut(&user_id.0) {
        entry.messages.clear();
        entry.follow_ups.clear();
    }
}

fn drop_from_queue(
    contact: &mut Contact,
    message_id: &MessageId,
    db: &SharedDatabase,
) -> Result<bool> {
    let follow_ups: HashSet<Vec<u8>> = NEVER_SENT
        .lock_recover()
        .get(&contact.user_id.0)
        .map(|entry| {
            entry
                .follow_ups
                .iter()
                .filter(|(target, _)| target == message_id)
                .map(|(_, ciphertext)| ciphertext.clone())
                .collect()
        })
        .unwrap_or_default();

    let queue = &mut contact.offline.send_queue;
    if !queue
        .iter()
        .any(|q| q.message_id.as_ref() == Some(message_id))
    {
        return Ok(false);
    }
    queue.retain(|q| {
        q.message_id.as_ref() != Some(message_id) && !follow_ups.contains(&q.ciphertext)
    });
    if queue.is_empty() {
        contact.offline.queue_first_at = None;
    }
    contact.save_offline_if_exists(db)?;

    if is_never_sent(&contact.user_id, message_id) {
        forget_never_sent(&contact.user_id, message_id);
        if let Some(entry) = NEVER_SENT.lock_recover().get_mut(&contact.user_id.0) {
            entry.dropped.insert(*message_id);
        }
    }

    Ok(true)
}

pub async fn queue_for_offline(
    user_id: &UserId,
    message_id: Option<MessageId>,
    kind: QueueKind,
    dr_ct: Vec<u8>,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    if dr_ct.len() > MAX_OFFLINE_MESSAGE_BYTES {
        return Err(KursalError::Storage(format!(
            "offline message too large: {} bytes (max {})",
            dr_ct.len(),
            MAX_OFFLINE_MESSAGE_BYTES
        )));
    }

    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    if let QueueKind::FollowUp(target) = kind
        && was_dropped_unsent(user_id, &target)
    {
        return Ok(());
    }
    let mut contact = Contact::load(&db, user_id)?
        .ok_or_else(|| KursalError::Storage("Contact not found".into()))?;
    queue_for_offline_locked(&mut contact, message_id, kind, dr_ct, cmd_tx, db, event_tx).await
}

pub async fn discard_queued(
    db: &SharedDatabase,
    user_id: &UserId,
    message_id: &MessageId,
) -> Result<bool> {
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;

    let Some(mut contact) = Contact::load(db, user_id)? else {
        return Ok(false);
    };

    drop_from_queue(&mut contact, message_id, db)
}

pub async fn discard_never_sent(
    db: &SharedDatabase,
    user_id: &UserId,
    message_id: &MessageId,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<bool> {
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;

    if !is_never_sent(user_id, message_id) {
        return Ok(false);
    }
    let Some(mut contact) = Contact::load(db, user_id)? else {
        return Ok(false);
    };
    if !drop_from_queue(&mut contact, message_id, db)? {
        return Ok(false);
    }

    if contact.offline.send_queue.is_empty()
        && let Some(tx) = event_tx
    {
        tx.send(AppEvent::OfflineQueueDrained {
            contact_id: user_id.clone(),
            finalized_deletes: take_finalized_deletes(db, user_id).await,
        })
        .await
        .ok();
    }

    Ok(true)
}

pub async fn maybe_flush(
    user_id: &UserId,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    let Some(mut contact) = Contact::load(&db, user_id)? else {
        return Ok(());
    };
    maybe_flush_locked(&mut contact, cmd_tx, db, event_tx).await
}

pub async fn republish_pending(
    user_id: &UserId,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
) -> Result<()> {
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    let Some(contact) = Contact::load(&db, user_id)? else {
        return Ok(());
    };

    if contact.offline.pending_bundles.is_empty() {
        return Ok(());
    }

    let contact_dbg = hex::encode(contact.user_id.0);
    log::info!(
        "[offline] republishing {} pending bundle(s) for contact={contact_dbg}",
        contact.offline.pending_bundles.len()
    );

    for pending in &contact.offline.pending_bundles {
        if let Err(err) =
            publish_upload(user_id, pending.tag, pending.bytes.clone(), cmd_tx, &db).await
        {
            log::warn!(
                "[offline] republish PublishDht failed counter={} err={err}",
                pending.counter
            );
        }
    }

    Ok(())
}

async fn publish_upload(
    user_id: &UserId,
    tag: [u8; 32],
    bytes: Vec<u8>,
    cmd_tx: &Sender<SwarmCommand>,
    db: &SharedDatabase,
) -> Result<()> {
    let (reply_tx, reply_rx) = oneshot::channel();
    cmd_tx
        .send(SwarmCommand::PublishDht {
            key: tag.to_vec(),
            value: bytes,
            expires: Some(KAD_LONG_MAX_AGE),
            reply_tx: Some(reply_tx),
        })
        .await
        .ok_kursal(KursalError::Network)?;

    let (user_id, db) = (user_id.clone(), db.clone());
    tokio::task::spawn_local(async move {
        if dht_put_was_stored(reply_rx).await
            && let Err(err) = confirm_stored(&user_id, tag, &db).await
        {
            log::warn!("[offline] could not drop a finished upload: {err}");
        }
    });

    Ok(())
}

async fn confirm_stored(user_id: &UserId, tag: [u8; 32], db: &SharedDatabase) -> Result<()> {
    if completes_upload(&tag, UploadStep::Stored) {
        update_offline(db, user_id, |o| {
            o.pending_bundles
                .retain(|b| b.tag != tag || !b.message_ids.is_empty());
            Ok(())
        })
        .await?;
    }
    Ok(())
}

pub async fn flush_now(
    user_id: &UserId,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let lock = offline_lock_for(user_id);
    let _guard = lock.lock().await;
    let Some(mut contact) = Contact::load(&db, user_id)? else {
        return Ok(());
    };
    flush_now_locked(&mut contact, cmd_tx, db, event_tx).await
}

async fn deliver_pending_bundles_direct(
    user_id: &UserId,
    cmd_tx: &Sender<SwarmCommand>,
    db: &SharedDatabase,
) -> Result<bool> {
    let snapshot = {
        let lock = offline_lock_for(user_id);
        let _guard = lock.lock().await;
        let Some(contact) = Contact::load(db, user_id)? else {
            return Ok(false);
        };
        if contact.offline.pending_bundles.is_empty() {
            return Ok(true);
        }
        let mut seen = HashSet::new();
        let mut pending_ids = Vec::new();
        for bundle in &contact.offline.pending_bundles {
            for id in &bundle.message_ids {
                if seen.insert(*id) {
                    pending_ids.push(*id);
                }
            }
        }
        (contact.peer_id, contact.known_addresses, pending_ids)
    };

    let (peer_id_str, known_addresses, pending_ids) = snapshot;
    let Ok(peer_id) = PeerId::from_str(&peer_id_str) else {
        return Ok(false);
    };
    if !is_peer_connected(cmd_tx, peer_id).await {
        return Ok(false);
    }
    if pending_ids.is_empty() {
        return Ok(true);
    }

    let addresses = routable_multiaddrs(&known_addresses)?;
    let address = ProtocolAddress::new(hex::encode(user_id.0), DEVICE_ID);
    let contact_dbg = hex::encode(user_id.0);
    let mut resent = 0usize;

    for msg_id in pending_ids {
        let Some(msg) = StoredMessage::load(db, user_id, &msg_id)? else {
            continue;
        };
        if !matches!(msg.status, MessageStatus::Sending) {
            continue;
        }

        let serialized = msg.payload.serialize()?;
        if !claim_pending_direct_retry(&msg_id) {
            continue;
        }
        let ciphertext = match message_send(db.clone(), &address, &serialized).await {
            Ok(ciphertext) => ciphertext,
            Err(err) => {
                clear_pending_direct_retry(&msg_id);
                return Err(err);
            }
        };
        let data = match bincode::serialize(&WireMessage::Encrypted(ciphertext)) {
            Ok(data) => data,
            Err(err) => {
                clear_pending_direct_retry(&msg_id);
                return Err(err.into());
            }
        };
        if let Err(err) = cmd_tx
            .send(SwarmCommand::SendMessage {
                peer_id,
                data,
                addresses: addresses.clone(),
            })
            .await
        {
            clear_pending_direct_retry(&msg_id);
            log::warn!(
                "[offline] pending bundle direct retry contact={contact_dbg} send failed: {err}"
            );
            return Ok(false);
        }
        resent += 1;
    }

    if resent > 0 {
        log::info!(
            "[offline] pending bundle direct retry contact={contact_dbg} resent={resent} peer={peer_id}"
        );
    }

    Ok(true)
}

pub async fn deliver_queue_direct(
    user_id: &UserId,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<usize> {
    if !deliver_pending_bundles_direct(user_id, cmd_tx, &db).await? {
        return Ok(0);
    }

    let (sent, drained, drained_ids) = {
        let lock = offline_lock_for(user_id);
        let _guard = lock.lock().await;

        let Some(mut contact) = Contact::load(&db, user_id)? else {
            return Ok(0);
        };
        if contact.offline.send_queue.is_empty() {
            return Ok(0);
        }

        let Ok(peer_id) = PeerId::from_str(&contact.peer_id) else {
            return Ok(0);
        };
        if !is_peer_connected(cmd_tx, peer_id).await {
            return Ok(0);
        }

        let contact_dbg = hex::encode(contact.user_id.0);
        let addresses = routable_multiaddrs(&contact.known_addresses)?;
        let queued = contact.offline.send_queue.len();

        forget_all_never_sent(user_id);
        let mut sent = 0usize;
        for entry in &contact.offline.send_queue {
            let wire = WireMessage::Encrypted(entry.ciphertext.clone());
            if let Err(err) = cmd_tx
                .send(SwarmCommand::SendMessage {
                    peer_id,
                    data: bincode::serialize(&wire)?,
                    addresses: addresses.clone(),
                })
                .await
            {
                log::warn!("[offline] direct drain contact={contact_dbg} send failed: {err}");
                break;
            }
            sent += 1;
        }

        if sent == 0 {
            return Ok(0);
        }

        let drained_ids: Vec<MessageId> = contact
            .offline
            .send_queue
            .drain(..sent)
            .filter_map(|entry| entry.message_id)
            .collect();
        let drained = contact.offline.send_queue.is_empty();
        if drained {
            contact.offline.queue_first_at = None;
        }
        contact.save_offline_if_exists(&db)?;

        log::info!(
            "[offline] direct drain contact={contact_dbg} delivered={sent}/{queued} peer={peer_id}"
        );

        (sent, drained, drained_ids)
    };

    if !drained_ids.is_empty() {
        let now = get_timestamp_secs()?;
        for msg_id in drained_ids {
            schedule_direct_ack_deadline(
                user_id.clone(),
                msg_id,
                now,
                cmd_tx.clone(),
                db.clone(),
                event_tx.cloned(),
            )
            .await;
        }
    }

    if drained && let Some(tx) = event_tx {
        tx.send(AppEvent::OfflineQueueDrained {
            contact_id: user_id.clone(),
            finalized_deletes: take_finalized_deletes(&db, user_id).await,
        })
        .await
        .ok();
    }

    Ok(sent)
}

async fn take_finalized_deletes(db: &SharedDatabase, user_id: &UserId) -> Vec<MessageId> {
    let contact_hex = hex::encode(user_id.0);
    let cleared =
        crate::storage::conversation::clear_pending_sync_for(db, &contact_hex).unwrap_or_default();

    cleared
        .iter()
        .filter_map(|id| hex::decode(id).ok())
        .filter_map(|bytes| <[u8; 16]>::try_from(bytes.as_slice()).ok())
        .map(MessageId)
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UploadStep {
    Stored,
    Acknowledged,
}

static HALF_DONE_UPLOADS: LazyLock<StdMutex<HashMap<[u8; 32], UploadStep>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

fn completes_upload(tag: &[u8; 32], step: UploadStep) -> bool {
    let mut half_done = HALF_DONE_UPLOADS.lock_recover();
    if half_done.get(tag).is_some_and(|earlier| *earlier != step) {
        half_done.remove(tag);
        return true;
    }
    half_done.insert(*tag, step);
    false
}

pub fn drop_acked_bundles(state: &mut OfflineState, message_id: &MessageId) -> bool {
    let mut touched = false;
    state.pending_bundles.retain_mut(|b| {
        if !b.message_ids.iter().any(|id| id == message_id) {
            return true;
        }
        touched = true;
        b.message_ids.retain(|id| id != message_id);
        !(b.message_ids.is_empty() && completes_upload(&b.tag, UploadStep::Acknowledged))
    });
    touched
}

pub async fn ack_delivered(
    user_id: &UserId,
    message_id: &MessageId,
    db: &SharedDatabase,
) -> Result<bool> {
    clear_pending_direct_retry(message_id);
    let msg_id = *message_id;
    Ok(
        update_offline(db, user_id, move |o| Ok(drop_acked_bundles(o, &msg_id)))
            .await?
            .unwrap_or(false),
    )
}

pub const DIRECT_ACK_DEADLINE_SECS: u64 = 20;

fn pending_ack_key(user: &UserId, id: &MessageId) -> String {
    format!("{}:{}", hex::encode(user.0), hex::encode(id.0))
}

pub async fn write_pending_ack(
    db: &SharedDatabase,
    user: &UserId,
    id: &MessageId,
    sent_at: u64,
) -> Result<()> {
    db.raw_write(
        TABLE_PENDING_ACK,
        &pending_ack_key(user, id),
        &sent_at.to_be_bytes(),
    )?;

    Ok(())
}

pub async fn clear_pending_ack(db: &SharedDatabase, user: &UserId, id: &MessageId) -> Result<()> {
    db.raw_delete(TABLE_PENDING_ACK, &pending_ack_key(user, id))
}

pub(crate) fn clear_pending_ack_into(
    batch: &mut WriteBatch<'_>,
    user: &UserId,
    id: &MessageId,
) -> Result<()> {
    batch.remove(TABLE_PENDING_ACK, &pending_ack_key(user, id))
}

pub async fn list_pending_ack(db: &SharedDatabase) -> Result<Vec<(UserId, MessageId, u64)>> {
    db.blocking(|db| {
        let mut out = Vec::new();
        db.raw_scan_all(TABLE_PENDING_ACK, |key, val| {
            let mut parts = key.split(':');
            let (Some(uhex), Some(mhex)) = (parts.next(), parts.next()) else {
                return true;
            };
            let (Ok(ub), Ok(mb)) = (hex::decode(uhex), hex::decode(mhex)) else {
                return true;
            };
            let (Ok(uarr), Ok(marr)) = (
                <[u8; 32]>::try_from(ub.as_slice()),
                <[u8; 16]>::try_from(mb.as_slice()),
            ) else {
                return true;
            };
            let ts = <[u8; 8]>::try_from(val.as_slice())
                .map(u64::from_be_bytes)
                .unwrap_or(0);
            out.push((UserId(uarr), MessageId(marr), ts));

            true
        })?;

        Ok(out)
    })
    .await
}

pub async fn move_to_mailbox_if_stuck(
    user_id: &UserId,
    message_id: &MessageId,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<bool> {
    let Some(contact) = Contact::load(&db, user_id)? else {
        clear_pending_ack(&db, user_id, message_id).await?;
        return Ok(false);
    };
    if contact.blocked {
        return Ok(false);
    }

    let in_offline = contact
        .offline
        .send_queue
        .iter()
        .any(|q| q.message_id.as_ref() == Some(message_id))
        || contact
            .offline
            .pending_bundles
            .iter()
            .any(|b| b.message_ids.contains(message_id));

    let Some(message) = StoredMessage::load(&db, user_id, message_id)? else {
        clear_pending_ack(&db, user_id, message_id).await?;
        return Ok(false);
    };

    if in_offline || !matches!(message.status, MessageStatus::Sending) {
        clear_pending_ack(&db, user_id, message_id).await?;
        return Ok(false);
    }

    let serialized = message.payload.serialize()?;
    let address = ProtocolAddress::new(hex::encode(user_id.0), DEVICE_ID);
    let ciphertext = message_send(db.clone(), &address, &serialized).await?;

    queue_for_offline(
        user_id,
        Some(*message_id),
        QueueKind::Other,
        ciphertext,
        cmd_tx,
        db.clone(),
        event_tx,
    )
    .await?;
    clear_pending_ack(&db, user_id, message_id).await?;

    if let Some(tx) = event_tx {
        tx.send(AppEvent::MessageQueuedOffline {
            contact_id: user_id.clone(),
            message_id: *message_id,
        })
        .await
        .ok();
    }
    Ok(true)
}

pub async fn schedule_direct_ack_deadline(
    user_id: UserId,
    message_id: MessageId,
    sent_at: u64,
    cmd_tx: Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<Sender<AppEvent>>,
) {
    if write_pending_ack(&db, &user_id, &message_id, sent_at)
        .await
        .is_err()
    {
        return;
    }
    tokio::task::spawn_local(async move {
        tokio::time::sleep(Duration::from_secs(DIRECT_ACK_DEADLINE_SECS)).await;
        if let Err(err) = move_to_mailbox_if_stuck(
            &user_id,
            &message_id,
            &cmd_tx,
            db.clone(),
            event_tx.as_ref(),
        )
        .await
        {
            log::warn!("[offline] deadline fallback failed: {err}");
        }
    });
}

pub async fn expire_and_fail(
    user_id: &UserId,
    db: &SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let now = get_timestamp_secs()?;
    let expired_ids = update_offline(db, user_id, move |o| {
        let mut ids: Vec<MessageId> = Vec::new();
        o.pending_bundles.retain(|b| {
            if now.saturating_sub(b.created_at) >= KAD_LONG_MAX_AGE {
                ids.extend(b.message_ids.iter().copied());
                HALF_DONE_UPLOADS.lock_recover().remove(&b.tag);
                false
            } else {
                true
            }
        });
        Ok(ids)
    })
    .await?
    .unwrap_or_default();

    if expired_ids.is_empty() {
        return Ok(());
    }

    let mut failed = Vec::new();
    let mut batch = db.batch()?;
    for id in &expired_ids {
        if let Some(mut message) = StoredMessage::load(db, user_id, id)?
            && matches!(message.status, MessageStatus::Sending)
        {
            message.status = MessageStatus::Failed;
            message.save_into(&mut batch)?;
            failed.push(*id);
        }
        batch.remove(TABLE_PENDING_ACK, &pending_ack_key(user_id, id))?;
    }
    batch.commit()?;

    if !failed.is_empty()
        && let Some(tx) = event_tx
    {
        tx.send(AppEvent::MessageFailed {
            contact_id: user_id.clone(),
            message_ids: failed,
        })
        .await
        .ok();
    }
    Ok(())
}

async fn queue_for_offline_locked(
    contact: &mut Contact,
    message_id: Option<MessageId>,
    kind: QueueKind,
    dr_ct: Vec<u8>,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let was_empty = contact.offline.send_queue.is_empty();
    if was_empty {
        contact.offline.queue_first_at = Some(get_timestamp_secs()?);
    }
    contact.offline.send_queue.push(QueuedDr {
        message_id,
        ciphertext: dr_ct.clone(),
    });
    log::info!(
        "[offline] queued msg_id={:?} contact={} queue_len={}",
        message_id.map(|m| hex::encode(m.0)),
        hex::encode(contact.user_id.0),
        contact.offline.send_queue.len()
    );

    contact.save_offline_if_exists(&db)?;
    mark_never_sent(&contact.user_id, message_id, kind, &dr_ct);

    maybe_flush_locked(contact, cmd_tx, db.clone(), event_tx).await?;

    contact.save_offline_if_exists(&db)?;

    if was_empty && !contact.offline.send_queue.is_empty() {
        log::info!(
            "[offline] scheduling delayed flush in {}s for contact={}",
            OFFLINE_FLUSH_AGE_SECS + 1,
            hex::encode(contact.user_id.0)
        );
        schedule_delayed_flush(
            contact.user_id.clone(),
            cmd_tx.clone(),
            db.clone(),
            event_tx.cloned(),
        );
    }

    Ok(())
}

fn schedule_delayed_flush(
    user_id: UserId,
    cmd_tx: Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<Sender<AppEvent>>,
) {
    if !try_set_flush_scheduled(&user_id) {
        log::debug!(
            "[offline] delayed flush already scheduled for contact={}",
            hex::encode(user_id.0)
        );
        return;
    }
    tokio::task::spawn_local(async move {
        tokio::time::sleep(Duration::from_secs(OFFLINE_FLUSH_AGE_SECS + 1)).await;
        clear_flush_scheduled(&user_id);
        log::info!(
            "[offline] delayed flush firing for contact={}",
            hex::encode(user_id.0)
        );
        if let Err(err) = flush_now(&user_id, &cmd_tx, db.clone(), event_tx.as_ref()).await {
            log::warn!("[offline] delayed flush failed: {err}");
        }
    });
}

async fn maybe_flush_locked(
    contact: &mut Contact,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let now = get_timestamp_secs()?;
    let q = &contact.offline.send_queue;
    let age_secs = contact
        .offline
        .queue_first_at
        .map(|t| now.saturating_sub(t))
        .unwrap_or(0);
    let total_size: usize = q.iter().map(|m| m.ciphertext.len()).sum();

    let should_flush = q.len() >= OFFLINE_FLUSH_COUNT
        || age_secs >= OFFLINE_FLUSH_AGE_SECS
        || total_size >= OFFLINE_FLUSH_SIZE_BYTES;

    log::debug!(
        "[offline] maybe_flush contact={} queue_len={} age_s={age_secs} size={total_size} -> flush={should_flush}",
        hex::encode(contact.user_id.0),
        q.len(),
    );

    if should_flush {
        flush_now_locked(contact, cmd_tx, db, event_tx).await?;
    }

    Ok(())
}

async fn flush_now_locked(
    contact: &mut Contact,
    cmd_tx: &Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Option<&Sender<AppEvent>>,
) -> Result<()> {
    let now = get_timestamp_secs()?;
    let contact_dbg = hex::encode(contact.user_id.0);

    if contact.offline.send_queue.is_empty() && contact.offline.pending_bundles.is_empty() {
        log::debug!("[offline] flush contact={contact_dbg} nothing to flush");
        contact.offline.queue_first_at = None;
        contact.save_offline_if_exists(&db)?;
        return Ok(());
    }

    let mut new_bundle_message_ids: Vec<MessageId> = Vec::new();
    let mut new_bundle: Option<(u64, [u8; 32], Vec<u8>)> = None;
    if !contact.offline.send_queue.is_empty() {
        let counter_to_use = contact.offline.send_counter;
        let queue_len = contact.offline.send_queue.len();
        let messages: Vec<Vec<u8>> = contact
            .offline
            .send_queue
            .iter()
            .map(|q| q.ciphertext.clone())
            .collect();
        new_bundle_message_ids = contact
            .offline
            .send_queue
            .iter()
            .filter_map(|q| q.message_id)
            .collect();
        let total_msg_bytes: usize = messages.iter().map(|m| m.len()).sum();

        log::info!(
            "[offline] flush contact={contact_dbg} bundling counter={counter_to_use} msgs={queue_len} bytes={total_msg_bytes}"
        );

        let sender_addresses = get_listen_addrs(cmd_tx).await?;
        log::info!(
            "[offline] flush contact={contact_dbg} sender_addrs={}",
            sender_addresses.len()
        );

        let sender_peer_id = TransportIdentity::load(&db)?
            .ok_or_else(|| KursalError::Identity("No transport identity".to_string()))?
            .peer_id
            .to_base58();

        let (mk, next_chain) = offline_ratchet_step(&contact.offline.send_chain)?;
        let mk = Zeroizing::new(mk);
        let tag = offline_tag(&mk)?;
        let wrapper_key = Zeroizing::new(offline_wrapper(&mk)?);

        let envelope_bytes =
            encode_bundle(&wrapper_key, messages, sender_addresses, sender_peer_id)?;

        let pow_start = std::time::Instant::now();
        log::info!(
            "[offline] flush contact={contact_dbg} mining POW for counter={counter_to_use}..."
        );
        let dht_record = DHTRecord::new(tag.to_vec(), envelope_bytes, now, true).await?;
        log::info!(
            "[offline] flush contact={contact_dbg} POW done counter={counter_to_use} took={:?}",
            pow_start.elapsed()
        );
        let serialized_record = dht_record.serialize()?;
        new_bundle = Some((counter_to_use, tag, serialized_record.clone()));

        forget_all_never_sent(&contact.user_id);
        contact.offline.send_queue.clear();
        contact.offline.queue_first_at = None;
        contact.offline.send_chain.zeroize();
        contact.offline.send_chain = next_chain;
        contact.offline.send_counter = counter_to_use + 1;
        contact.offline.pending_bundles.push(PendingBundle {
            counter: counter_to_use,
            bytes: serialized_record,
            created_at: now,
            tag,
            message_ids: new_bundle_message_ids.clone(),
        });
        contact.save_offline_if_exists(&db)?;
    }

    let published = new_bundle.is_some();
    if let Some((counter, tag, bytes)) = new_bundle {
        log::info!(
            "[offline] flush contact={contact_dbg} -> PublishDht counter={} key={} value_bytes={}",
            counter,
            hex::encode(&tag[..8]),
            bytes.len()
        );
        if let Err(err) = publish_upload(&contact.user_id, tag, bytes, cmd_tx, &db).await {
            log::warn!("[offline] PublishDht channel send failed counter={counter} err={err}");
        }
    }

    if !new_bundle_message_ids.is_empty()
        && let Some(tx) = event_tx
    {
        let _ = tx
            .send(AppEvent::OfflineBundlePublished {
                contact_id: contact.user_id.clone(),
                message_ids: new_bundle_message_ids,
            })
            .await;
    }

    if published && let Some(tx) = event_tx {
        let _ = tx
            .send(AppEvent::OfflineQueueDrained {
                contact_id: contact.user_id.clone(),
                finalized_deletes: take_finalized_deletes(&db, &contact.user_id).await,
            })
            .await;
    }

    Ok(())
}
