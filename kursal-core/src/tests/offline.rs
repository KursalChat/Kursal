use crate::api::{
    AppEvent, PollTrigger, announce_mailbox_position, handle_incoming, poll_contact_offline,
};
use crate::contacts::Contact;
use crate::crypto::{
    DEVICE_ID, PreKeyBundleData, messages::message_send, offline_at, offline_next_chain,
    session_initiate,
};
use crate::dto::{MessageResponse, apply_offline_overlay};
use crate::first_contact::WireMessage;
use crate::identity::{UserId, init_transport};
use crate::messaging::StoredMessage;
use crate::messaging::enums::{
    Direction, KursalMessage, MessageDelete, MessageId, MessageStatus, TextMessage,
};
use crate::messaging::offline::{
    MAX_CATCH_UP_SLOTS, MAX_SKIPPED_KEYS, OfflineState, PendingBundle, QueueKind, QueuedDr,
    ack_delivered, catch_up_recv, clear_pending_ack, drop_acked_bundles, flush_now,
    list_pending_ack, queue_for_offline, recv_keys_at, republish_pending, update_offline,
    write_pending_ack,
};
use crate::messaging::uploads::{UploadProgress, run_uploads};
use crate::network::swarm::{SwarmCommand, is_peer_connected};
use crate::storage::conversation::{list_pending_sync, set_pending_sync};
use crate::storage::{SharedDatabase, TABLE_CONVERSATION, get_local_user_id, get_timestamp_secs};
use crate::tests::{TestEnv, ltc::fake_swarm};
use libp2p::PeerId;
use libsignal_protocol::ProtocolAddress;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

fn text_stored(id: MessageId, dir: Direction, status: MessageStatus, ts: u64) -> StoredMessage {
    StoredMessage {
        id,
        contact_id: UserId([7u8; 32]),
        direction: dir,
        payload: KursalMessage::Text(TextMessage {
            id,
            content: "hi".into(),
            timestamp: ts,
            reply_to: None,
        }),
        status,
        timestamp: ts,
        raw_ciphertext: None,
        edited: false,
        pinned: false,
        reactions: vec![],
    }
}

#[test]
fn message_id_timestamp_is_recent() {
    let before = get_timestamp_secs().unwrap();
    let id = MessageId::new();
    let after = get_timestamp_secs().unwrap();
    let ts = id.timestamp_secs();
    assert!(
        ts >= before && ts <= after,
        "v7 ts {ts} not in [{before}, {after}]"
    );
}

#[test]
fn offline_delivered_variant_exists() {
    let s = MessageStatus::OfflineDelivered;
    assert!(matches!(s, MessageStatus::OfflineDelivered));
}

#[test]
fn dto_offline_delivered_sent_vs_received() {
    let id = MessageId::new();
    let sent: MessageResponse =
        text_stored(id, Direction::Sent, MessageStatus::OfflineDelivered, 100).into();
    assert_eq!(sent.status, "offline_delivered");
    assert!(!sent.via_offline);

    let recv: MessageResponse = text_stored(
        id,
        Direction::Received,
        MessageStatus::OfflineDelivered,
        100,
    )
    .into();
    assert_eq!(recv.status, "delivered");
    assert!(recv.via_offline);
}

#[test]
fn dto_timestamp_is_sent_received_is_stored() {
    let id = MessageId::new();
    let m: MessageResponse =
        text_stored(id, Direction::Received, MessageStatus::Delivered, 100).into();
    assert_eq!(m.timestamp, id.timestamp_secs());
    assert_eq!(m.received_timestamp, 100);
}

#[test]
fn overlay_maps_queue_and_bundle_and_leaves_others() {
    let queued_id = MessageId::new();
    let stored_id = MessageId::new();
    let not_stored_id = MessageId::new();
    let plain_id = MessageId::new();

    let mut rows: Vec<MessageResponse> = vec![
        text_stored(queued_id, Direction::Sent, MessageStatus::Sending, 1).into(),
        text_stored(stored_id, Direction::Sent, MessageStatus::Sending, 2).into(),
        text_stored(not_stored_id, Direction::Sent, MessageStatus::Sending, 3).into(),
        text_stored(plain_id, Direction::Sent, MessageStatus::Sending, 4).into(),
    ];

    let mut offline = OfflineState::default();
    offline.send_queue.push(QueuedDr {
        message_id: Some(queued_id),
        ciphertext: vec![],
    });
    for (tag, id) in [([1u8; 32], stored_id), ([2u8; 32], not_stored_id)] {
        offline.pending_bundles.push(PendingBundle {
            counter: 0,
            bytes: vec![],
            created_at: 0,
            tag,
            message_ids: vec![id],
        });
    }
    let mut progress = UploadProgress::default();
    progress.mark_stored([1u8; 32]);

    apply_offline_overlay(&mut rows, &offline, &progress);

    assert_eq!(rows[0].status, "queued");
    assert_eq!(rows[1].status, "queued_in_dht");
    assert_eq!(rows[2].status, "queued");
    assert_eq!(rows[3].status, "sending");
}

#[test]
fn drop_acked_reports_touch() {
    let id = MessageId::new();
    let mut st = OfflineState::default();
    st.pending_bundles.push(PendingBundle {
        counter: 0,
        bytes: vec![],
        created_at: 0,
        tag: [0u8; 32],
        message_ids: vec![id],
    });
    let mut progress = UploadProgress::default();
    assert!(drop_acked_bundles(&mut st, &mut progress, &id));
    assert!(st.pending_bundles[0].message_ids.is_empty());
    assert!(!drop_acked_bundles(&mut st, &mut progress, &id));
}

#[tokio::test]
async fn pending_ack_roundtrip() {
    let env = TestEnv::new();
    let db = crate::identity::init(&env.db_path("pa"), &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let user = UserId([9u8; 32]);
    let id = MessageId::new();

    write_pending_ack(&db, &user, &id, 1234).await.unwrap();
    let all = list_pending_ack(&db).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0.0, user.0);
    assert_eq!(all[0].1, id);
    assert_eq!(all[0].2, 1234);

    clear_pending_ack(&db, &user, &id).await.unwrap();
    assert!(list_pending_ack(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn direct_send_retries_pending_bundle_and_drains_queue_in_order() {
    use crate::api::send_message_tracked;
    use crate::contacts::Contact;
    use crate::crypto::{
        DEVICE_ID, PreKeyBundleData,
        messages::{message_receive, message_send},
        session_initiate,
    };
    use crate::first_contact::WireMessage;
    use crate::network::swarm::SwarmCommand;
    use crate::storage::get_local_user_id;
    use libp2p::PeerId;
    use libsignal_protocol::ProtocolAddress;
    use std::sync::{Arc, Mutex as StdMutex};
    use tokio::sync::mpsc;

    let env = TestEnv::new();
    let alice = crate::identity::init(&env.db_path("da"), &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let bob = crate::identity::init(&env.db_path("db"), &env.keychain_config(), env.data_dir())
        .await
        .unwrap();

    let alice_id = get_local_user_id(&alice).unwrap();
    let bob_id = get_local_user_id(&bob).unwrap();
    let alice_addr = ProtocolAddress::new(hex::encode(alice_id.0), DEVICE_ID);
    let bob_addr = ProtocolAddress::new(hex::encode(bob_id.0), DEVICE_ID);

    let alice_bundle = PreKeyBundleData::build_pre_key_bundle(alice.clone())
        .await
        .unwrap();
    let bob_bundle = PreKeyBundleData::build_pre_key_bundle(bob.clone())
        .await
        .unwrap();
    session_initiate(bob.clone(), alice_bundle, &alice_addr)
        .await
        .unwrap();
    session_initiate(alice.clone(), bob_bundle, &bob_addr)
        .await
        .unwrap();

    let m1_id = MessageId::new();
    let m2_id = MessageId::new();
    let m3_id = MessageId::new();
    let m4_id = MessageId::new();

    let mut m1 = text_stored(m1_id, Direction::Sent, MessageStatus::Sending, 100);
    m1.contact_id = bob_id.clone();
    m1.payload = KursalMessage::Text(TextMessage {
        id: m1_id,
        content: "m1-pending-bundle".into(),
        timestamp: 100,
        reply_to: None,
    });
    m1.save(&alice).unwrap();

    let m2_payload = KursalMessage::Text(TextMessage {
        id: m2_id,
        content: "m2-send-queue".into(),
        timestamp: 101,
        reply_to: None,
    });
    let m2_ct = message_send(alice.clone(), &bob_addr, &m2_payload.serialize().unwrap())
        .await
        .unwrap();
    let mut m2 = text_stored(m2_id, Direction::Sent, MessageStatus::Sending, 101);
    m2.contact_id = bob_id.clone();
    m2.payload = m2_payload;
    m2.save(&alice).unwrap();

    let mut offline = OfflineState::default();
    offline.pending_bundles.push(PendingBundle {
        counter: 0,
        bytes: vec![],
        created_at: 100,
        tag: [1u8; 32],
        message_ids: vec![m1_id],
    });
    offline.send_queue.push(QueuedDr {
        message_id: Some(m2_id),
        ciphertext: m2_ct,
    });

    let bob_peer = PeerId::random();
    let contact = Contact {
        user_id: bob_id.clone(),
        display_name: "Bob".into(),
        peer_id: bob_peer.to_base58(),
        avatar: None,
        identity_pub_key: vec![],
        dilithium_pub_key: vec![],
        known_addresses: vec![],
        verified: true,
        profile_shared: false,
        blocked: false,
        created_at: 1,
        offline,
    };
    contact.save(&alice).unwrap();

    let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
    let sent_wires: Arc<StdMutex<Vec<Vec<u8>>>> = Arc::new(StdMutex::new(Vec::new()));
    let sent_wires_clone = sent_wires.clone();

    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
            let _swarm = tokio::task::spawn_local(async move {
                while let Some(cmd) = cmd_rx.recv().await {
                    match cmd {
                        SwarmCommand::IsPeerConnected { reply_tx, .. } => {
                            let _ = reply_tx.send(true);
                        }
                        SwarmCommand::SendMessage { data, .. } => {
                            sent_wires_clone.lock().unwrap().push(data);
                        }
                        _ => {}
                    }
                }
            });

            let (first_drain, second_drain) = tokio::join!(
                crate::messaging::offline::deliver_queue_direct(
                    &bob_id,
                    &cmd_tx,
                    alice.clone(),
                    None,
                ),
                crate::messaging::offline::deliver_queue_direct(
                    &bob_id,
                    &cmd_tx,
                    alice.clone(),
                    None,
                ),
            );
            assert_eq!(first_drain.unwrap() + second_drain.unwrap(), 1);

            let m3_payload = KursalMessage::Text(TextMessage {
                id: m3_id,
                content: "m3-direct".into(),
                timestamp: 102,
                reply_to: None,
            });
            let (id3, queued3) = send_message_tracked(
                m3_payload,
                &Contact::load(&alice, &bob_id).unwrap().unwrap(),
                alice.clone(),
                &cmd_tx,
                None,
            )
            .await
            .unwrap();
            assert_eq!(id3, Some(m3_id));
            assert!(!queued3);

            // A second direct send immediately after must not re-send m1 again (cooldown).
            let m4_payload = KursalMessage::Text(TextMessage {
                id: m4_id,
                content: "m4-direct".into(),
                timestamp: 103,
                reply_to: None,
            });
            let (id4, queued4) = send_message_tracked(
                m4_payload,
                &Contact::load(&alice, &bob_id).unwrap().unwrap(),
                alice.clone(),
                &cmd_tx,
                None,
            )
            .await
            .unwrap();
            assert_eq!(id4, Some(m4_id));
            assert!(!queued4);

            // send_queue was drained and m2 has a pending ACK deadline armed.
            let after = Contact::load(&alice, &bob_id).unwrap().unwrap();
            assert!(after.offline.send_queue.is_empty());
            let pending_acks = list_pending_ack(&alice).await.unwrap();
            assert!(pending_acks.iter().any(|(_, id, _)| *id == m2_id));
            assert!(pending_acks.iter().any(|(_, id, _)| *id == m3_id));
            assert!(pending_acks.iter().any(|(_, id, _)| *id == m4_id));
        })
        .await;

    let frames = sent_wires.lock().unwrap().clone();
    assert_eq!(frames.len(), 4, "expected m1, m2, m3, m4 on the wire");

    let mut decoded_texts = Vec::new();
    for frame in frames {
        let WireMessage::Encrypted(ct) = bincode::deserialize(&frame).unwrap() else {
            panic!("expected WireMessage::Encrypted");
        };
        let pt = message_receive(bob.clone(), &alice_addr, &ct)
            .await
            .unwrap();
        let KursalMessage::Text(txt) = KursalMessage::deserialize(&pt).unwrap() else {
            panic!("expected Text");
        };
        decoded_texts.push(txt.content);
    }
    assert_eq!(
        decoded_texts,
        vec![
            "m1-pending-bundle",
            "m2-send-queue",
            "m3-direct",
            "m4-direct"
        ]
    );
}

#[tokio::test]
async fn delete_reaches_the_peer_only_if_the_message_may_have() {
    use crate::api::{delete_for_everyone, send_message_tracked};
    use crate::contacts::Contact;
    use crate::crypto::{DEVICE_ID, PreKeyBundleData, session_initiate};
    use crate::messaging::enums::MessageEdit;
    use crate::messaging::offline::{deliver_queue_direct, move_to_mailbox_if_stuck};
    use crate::network::swarm::SwarmCommand;
    use crate::storage::get_local_user_id;
    use libp2p::PeerId;
    use libsignal_protocol::ProtocolAddress;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::sync::mpsc;

    let env = TestEnv::new();
    let alice = crate::identity::init(&env.db_path("da"), &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let bob = crate::identity::init(&env.db_path("db"), &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let bob_id = get_local_user_id(&bob).unwrap();
    let bob_addr = ProtocolAddress::new(hex::encode(bob_id.0), DEVICE_ID);
    let bob_bundle = PreKeyBundleData::build_pre_key_bundle(bob).await.unwrap();
    session_initiate(alice.clone(), bob_bundle, &bob_addr)
        .await
        .unwrap();

    Contact {
        user_id: bob_id.clone(),
        display_name: "Bob".into(),
        peer_id: PeerId::random().to_base58(),
        avatar: None,
        identity_pub_key: vec![],
        dilithium_pub_key: vec![],
        known_addresses: vec![],
        verified: true,
        profile_shared: false,
        blocked: false,
        created_at: 1,
        offline: OfflineState::default(),
    }
    .save(&alice)
    .unwrap();

    let connected = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(AtomicUsize::new(0));
    let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
    let (swarm_connected, swarm_sent) = (connected.clone(), sent.clone());

    let load = || Contact::load(&alice, &bob_id).unwrap().unwrap();
    let text = |id: MessageId| {
        KursalMessage::Text(TextMessage {
            id,
            content: "hi".into(),
            timestamp: 100,
            reply_to: None,
        })
    };
    let edit = |target_id: MessageId| {
        KursalMessage::MessageEdit(MessageEdit {
            target_id,
            edited_at: 101,
            new_content: "hello".into(),
        })
    };
    let send =
        async |message| send_message_tracked(message, &load(), alice.clone(), &cmd_tx, None).await;
    let delete =
        async |target| delete_for_everyone(&load(), target, alice.clone(), &cmd_tx, None).await;
    let stored = |id: &MessageId| StoredMessage::load(&alice, &bob_id, id).unwrap();

    tokio::task::LocalSet::new()
        .run_until(async {
            tokio::task::spawn_local(async move {
                while let Some(cmd) = cmd_rx.recv().await {
                    match cmd {
                        SwarmCommand::IsPeerConnected { reply_tx, .. } => {
                            let _ = reply_tx.send(swarm_connected.load(Ordering::SeqCst));
                        }
                        SwarmCommand::SendMessage { .. } => {
                            swarm_sent.fetch_add(1, Ordering::SeqCst);
                        }
                        _ => {}
                    }
                }
            });

            let (never_sent, kept, maybe_sent) =
                (MessageId::new(), MessageId::new(), MessageId::new());

            assert!(send(text(never_sent)).await.unwrap().1);
            assert!(send(edit(never_sent)).await.unwrap().1);
            assert!(send(text(kept)).await.unwrap().1);
            assert_eq!(load().offline.send_queue.len(), 3);

            assert!(!delete(never_sent).await.unwrap());
            assert!(stored(&never_sent).is_none());
            let queue = load().offline.send_queue;
            assert_eq!(queue.len(), 1);
            assert_eq!(queue[0].message_id, Some(kept));

            connected.store(true, Ordering::SeqCst);
            send(edit(never_sent)).await.unwrap();
            deliver_queue_direct(&bob_id, &cmd_tx, alice.clone(), None)
                .await
                .unwrap();
            send(text(maybe_sent)).await.unwrap();
            tokio::task::yield_now().await;
            assert_eq!(sent.load(Ordering::SeqCst), 2);

            connected.store(false, Ordering::SeqCst);
            assert!(
                move_to_mailbox_if_stuck(&bob_id, &maybe_sent, &cmd_tx, alice.clone(), None)
                    .await
                    .unwrap()
            );
            assert!(delete(maybe_sent).await.unwrap());
            assert!(stored(&maybe_sent).is_none());
            assert_eq!(load().offline.send_queue.len(), 2);
        })
        .await;
}

struct FakeDht {
    records: RefCell<HashMap<Vec<u8>, Vec<u8>>>,
    puts: RefCell<Vec<Instant>>,
    loses_uploads: Cell<bool>,
    waiting_fetches: Cell<usize>,
    answers_fetches: watch::Sender<bool>,
}

impl FakeDht {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            records: RefCell::default(),
            puts: RefCell::default(),
            loses_uploads: Cell::new(false),
            waiting_fetches: Cell::new(0),
            answers_fetches: watch::Sender::new(true),
        })
    }

    fn put_count(&self) -> usize {
        self.puts.borrow().len()
    }

    fn take_put_pauses(&self) -> Vec<u64> {
        let puts = self.puts.take();
        puts.windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs())
            .collect()
    }

    fn put(&self, key: Vec<u8>, value: Vec<u8>) -> bool {
        self.puts.borrow_mut().push(Instant::now());
        if self.loses_uploads.get() {
            return false;
        }
        self.records.borrow_mut().insert(key, value);
        true
    }

    async fn fetch(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.waiting_fetches.update(|n| n + 1);
        let mut answers = self.answers_fetches.subscribe();
        answers.wait_for(|answers| *answers).await.unwrap();
        self.waiting_fetches.update(|n| n - 1);
        self.records.borrow().get(key).cloned()
    }
}

struct Device {
    db: SharedDatabase,
    user_id: UserId,
    peer_id: PeerId,
    cmd_tx: mpsc::Sender<SwarmCommand>,
    sent: Rc<RefCell<Vec<Vec<u8>>>>,
    event_tx: mpsc::Sender<AppEvent>,
    events: RefCell<mpsc::Receiver<AppEvent>>,
}

impl Device {
    async fn new(env: &TestEnv, name: &str, dht: &Rc<FakeDht>) -> Self {
        let db = crate::identity::init(&env.db_path(name), &env.keychain_config(), env.data_dir())
            .await
            .unwrap();
        let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
        let sent: Rc<RefCell<Vec<Vec<u8>>>> = Rc::default();

        let (dht, swarm_sent) = (dht.clone(), sent.clone());
        tokio::task::spawn_local(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    SwarmCommand::IsPeerConnected { reply_tx, .. } => {
                        let _ = reply_tx.send(true);
                    }
                    SwarmCommand::GetListenAddresses { reply_tx } => {
                        let _ = reply_tx.send(vec![]);
                    }
                    SwarmCommand::SendMessage { data, .. } => swarm_sent.borrow_mut().push(data),
                    SwarmCommand::PublishDht {
                        key,
                        value,
                        reply_tx: Some(reply_tx),
                        ..
                    } => {
                        let _ = reply_tx.send(dht.put(key, value));
                    }
                    SwarmCommand::FetchDht { key, reply_tx } => {
                        let dht = dht.clone();
                        tokio::task::spawn_local(async move {
                            if let Some(record) = dht.fetch(&key).await {
                                let _ = reply_tx.send(record).await;
                            }
                        });
                    }
                    _ => {}
                }
            }
        });

        let (event_tx, event_rx) = mpsc::channel(64);
        Self {
            user_id: get_local_user_id(&db).unwrap(),
            peer_id: init_transport(&db).unwrap().peer_id,
            db,
            cmd_tx,
            sent,
            event_tx,
            events: RefCell::new(event_rx),
        }
    }

    fn start_uploads(&self, online: &watch::Sender<bool>) -> JoinHandle<()> {
        let cmd_tx = self.cmd_tx.clone();
        tokio::task::spawn_local(run_uploads(
            self.db.clone(),
            async move || cmd_tx.clone(),
            self.event_tx.clone(),
            online.subscribe(),
        ))
    }

    fn announcements(&self) -> Vec<(&'static str, Vec<MessageId>)> {
        let mut events = self.events.borrow_mut();
        std::iter::from_fn(|| events.try_recv().ok())
            .map(|event| match event {
                AppEvent::OfflineBundlePublished { message_ids, .. } => ("uploaded", message_ids),
                AppEvent::OfflineQueueDrained {
                    finalized_deletes, ..
                } => ("drained", finalized_deletes),
                _ => ("other", vec![]),
            })
            .collect()
    }

    fn progress_rows(&self) -> usize {
        let rows = self.db.raw_readall(TABLE_CONVERSATION).unwrap();
        rows.iter()
            .filter(|(key, _)| key.starts_with("upload_progress:"))
            .count()
    }

    fn shown_status(&self, other: &Device, id: MessageId) -> String {
        let contact = Contact::load(&self.db, &other.user_id).unwrap().unwrap();
        let progress = UploadProgress::load(&self.db, &other.user_id);
        let row = text_stored(id, Direction::Sent, MessageStatus::Sending, 1).into();
        let mut rows = [row];
        apply_offline_overlay(&mut rows, &contact.offline, &progress);
        rows[0].status.clone()
    }

    fn address(&self) -> ProtocolAddress {
        ProtocolAddress::new(hex::encode(self.user_id.0), DEVICE_ID)
    }

    fn add_contact(&self, other: &Device) {
        Contact {
            user_id: other.user_id.clone(),
            display_name: "Other".into(),
            peer_id: other.peer_id.to_base58(),
            avatar: None,
            identity_pub_key: vec![],
            dilithium_pub_key: vec![],
            known_addresses: vec![],
            verified: true,
            profile_shared: false,
            blocked: false,
            created_at: 1,
            offline: OfflineState {
                send_chain: self.user_id.0,
                recv_chain: other.user_id.0,
                ..Default::default()
            },
        }
        .save(&self.db)
        .unwrap();
    }

    fn pending_slots(&self, other: &Device) -> Vec<u64> {
        let contact = Contact::load(&self.db, &other.user_id).unwrap().unwrap();
        let pending = &contact.offline.pending_bundles;
        pending.iter().map(|upload| upload.counter).collect()
    }

    fn has_message(&self, other: &Device, id: &MessageId) -> bool {
        StoredMessage::load(&self.db, &other.user_id, id)
            .unwrap()
            .is_some()
    }

    async fn queue(&self, other: &Device, message: KursalMessage) {
        let plaintext = message.serialize().unwrap();
        let ciphertext = message_send(self.db.clone(), &other.address(), &plaintext)
            .await
            .unwrap();
        queue_for_offline(
            &other.user_id,
            message.message_id(),
            QueueKind::Other,
            ciphertext,
            &self.cmd_tx,
            self.db.clone(),
        )
        .await
        .unwrap();
    }

    async fn flush(&self, other: &Device) {
        flush_now(&other.user_id, &self.cmd_tx, self.db.clone())
            .await
            .unwrap();
    }

    async fn upload(&self, other: &Device, message: KursalMessage, dht: &FakeDht) {
        let puts = dht.put_count();
        self.queue(other, message).await;
        self.flush(other).await;
        wait_until(|| dht.put_count() > puts).await;
        self.handled_commands().await;
    }

    async fn republish(&self, other: &Device, dht: &FakeDht) {
        let puts = dht.put_count();
        republish_pending(
            &other.user_id,
            &self.cmd_tx,
            self.db.clone(),
            &self.event_tx,
        )
        .await
        .unwrap();
        wait_until(|| dht.put_count() >= puts + self.pending_slots(other).len()).await;
        self.handled_commands().await;
    }

    async fn receive_ack(&self, other: &Device, id: &MessageId) {
        let was_uploaded = ack_delivered(&other.user_id, id, &self.db).await.unwrap();
        assert!(was_uploaded);
    }

    async fn handled_commands(&self) {
        is_peer_connected(&self.cmd_tx, self.peer_id).await;
    }

    async fn lose_slots(&self, other: &Device, count: usize) {
        update_offline(&self.db, &other.user_id, |o| {
            for _ in 0..count {
                o.send_chain = offline_next_chain(&o.send_chain)?;
                o.send_counter += 1;
            }
            Ok(())
        })
        .await
        .unwrap();
    }

    async fn poll(&self, other: &Device) {
        let (event_tx, _event_rx) = mpsc::channel(64);
        poll_contact_offline(
            other.user_id.clone(),
            self.cmd_tx.clone(),
            self.db.clone(),
            event_tx,
            PollTrigger::Periodic,
        )
        .await
        .unwrap();
    }

    async fn tell_position(&self, other: &Device, env: &TestEnv) {
        self.sent.borrow_mut().clear();
        for _two_connections in 0..2 {
            announce_mailbox_position(&other.user_id, self.db.clone(), &self.cmd_tx)
                .await
                .unwrap();
        }
        let announcements = self.sent.take();
        assert_eq!(announcements.len(), 1);
        assert!(matches!(
            bincode::deserialize(&announcements[0]).unwrap(),
            WireMessage::EncryptedOptional(_)
        ));

        let (event_tx, _event_rx) = mpsc::channel(64);
        let (chunk_tx, _chunk_rx) = mpsc::channel(1);
        handle_incoming(
            self.peer_id,
            announcements[0].clone(),
            other.db.clone(),
            env.data_dir(),
            &fake_swarm(other.peer_id, other.cmd_tx.clone()),
            &event_tx,
            &chunk_tx,
        )
        .await
        .unwrap();
    }
}

async fn paired_devices(env: &TestEnv, dht: &Rc<FakeDht>) -> (Device, Device) {
    let alice = Device::new(env, "alice", dht).await;
    let bob = Device::new(env, "bob", dht).await;
    let bundle = PreKeyBundleData::build_pre_key_bundle(bob.db.clone())
        .await
        .unwrap();
    session_initiate(alice.db.clone(), bundle, &bob.address())
        .await
        .unwrap();
    alice.add_contact(&bob);
    bob.add_contact(&alice);
    (alice, bob)
}

fn text(id: MessageId) -> KursalMessage {
    KursalMessage::Text(TextMessage {
        id,
        content: "hi".into(),
        timestamp: 100,
        reply_to: None,
    })
}

async fn wait_until(condition: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn receiver_catches_up_after_lost_uploads() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            let (late, next) = (MessageId::new(), MessageId::new());
            let online = watch::Sender::new(true);
            alice.start_uploads(&online);

            alice.lose_slots(&bob, 6).await;
            dht.loses_uploads.set(true);
            alice.upload(&bob, text(late), &dht).await;
            dht.loses_uploads.set(false);
            alice.upload(&bob, text(next), &dht).await;
            online.send_replace(false);

            dht.answers_fetches.send_replace(false);
            let catch_up_during_poll = async {
                wait_until(|| dht.waiting_fetches.get() > 0).await;
                alice.tell_position(&bob, &env).await;
                assert!(!bob.has_message(&alice, &next));
                dht.answers_fetches.send_replace(true);
            };
            tokio::join!(bob.poll(&alice), catch_up_during_poll);
            assert!(bob.has_message(&alice, &next));
            assert!(!bob.has_message(&alice, &late));

            alice.receive_ack(&bob, &late).await;
            alice.receive_ack(&bob, &next).await;
            wait_until(|| alice.pending_slots(&bob) == [6]).await;

            alice.republish(&bob, &dht).await;
            alice.lose_slots(&bob, 7).await;
            alice.tell_position(&bob, &env).await;
            assert!(bob.has_message(&alice, &late));
        })
        .await;
}

#[test]
fn catching_up_never_goes_back_and_is_limited() {
    let chain = [4u8; 32];
    let mut state = OfflineState {
        recv_chain: chain,
        recv_stuck_since: Some(1),
        ..Default::default()
    };
    catch_up_recv(&mut state, 10).unwrap();
    assert_eq!(state.recv_counter, 10);
    assert!(state.recv_stuck_since.is_none());

    state.recv_stuck_since = Some(1);
    catch_up_recv(&mut state, 9).unwrap();
    catch_up_recv(&mut state, 10).unwrap();
    assert_eq!(state.recv_counter, 10);
    assert_eq!(state.recv_stuck_since, Some(1));

    catch_up_recv(&mut state, u64::MAX).unwrap();
    let reached = 10 + MAX_CATCH_UP_SLOTS;
    assert_eq!(state.recv_counter, reached);
    assert_eq!(state.skipped_keys.len(), MAX_SKIPPED_KEYS);
    let oldest_kept = reached - MAX_SKIPPED_KEYS as u64;
    for slot in [oldest_kept, reached - 1, reached] {
        assert_eq!(
            recv_keys_at(&state, slot).unwrap(),
            Some(offline_at(&chain, slot).unwrap())
        );
    }
}

#[tokio::test]
async fn acknowledged_upload_is_kept_until_it_is_stored() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            let (acked_first, stored_first) = (MessageId::new(), MessageId::new());

            update_offline(&alice.db, &bob.user_id, |o| {
                let message_ids = [vec![acked_first], vec![], vec![stored_first]];
                for (counter, message_ids) in (0..).zip(message_ids) {
                    o.pending_bundles.push(PendingBundle {
                        counter,
                        bytes: vec![],
                        created_at: get_timestamp_secs()?,
                        tag: offline_at(&o.send_chain, counter)?.0,
                        message_ids,
                    });
                }
                Ok(())
            })
            .await
            .unwrap();

            dht.loses_uploads.set(true);
            alice.republish(&bob, &dht).await;
            alice.receive_ack(&bob, &acked_first).await;
            assert_eq!(alice.pending_slots(&bob), [0, 1, 2]);

            dht.loses_uploads.set(false);
            alice.republish(&bob, &dht).await;
            wait_until(|| alice.pending_slots(&bob) == [1, 2]).await;

            alice.receive_ack(&bob, &stored_first).await;
            wait_until(|| alice.pending_slots(&bob) == [1]).await;
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn upload_is_retried_until_stored_and_only_then_announced() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            let id = MessageId::new();
            let online = watch::Sender::new(false);
            alice.start_uploads(&online);

            alice.queue(&bob, text(id)).await;
            alice.flush(&bob).await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
            assert_eq!(dht.put_count(), 0);

            dht.loses_uploads.set(true);
            online.send_replace(true);
            tokio::time::sleep(Duration::from_secs(110)).await;
            assert_eq!(dht.take_put_pauses(), [15, 30, 60]);

            online.send_replace(false);
            tokio::time::sleep(Duration::from_secs(3600)).await;
            assert_eq!(dht.put_count(), 0);

            online.send_replace(true);
            tokio::time::sleep(Duration::from_secs(20)).await;
            assert_eq!(dht.take_put_pauses(), [15]);
            assert_eq!(alice.shown_status(&bob, id), "queued");
            assert_eq!(alice.announcements(), []);

            dht.loses_uploads.set(false);
            tokio::time::sleep(Duration::from_secs(3600)).await;
            assert_eq!(dht.put_count(), 1);
            assert_eq!(alice.shown_status(&bob, id), "queued_in_dht");
            assert_eq!(
                alice.announcements(),
                [("uploaded", vec![id]), ("drained", vec![])]
            );
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn waiting_uploads_go_out_two_at_a_time() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            for _ in 0..5 {
                alice.queue(&bob, text(MessageId::new())).await;
                alice.flush(&bob).await;
            }

            let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
            let online = watch::Sender::new(true);
            tokio::task::spawn_local(run_uploads(
                alice.db.clone(),
                async move || cmd_tx.clone(),
                alice.event_tx.clone(),
                online.subscribe(),
            ));

            let mut unanswered = Vec::new();
            for expected in [2, 2, 2, 2, 1] {
                tokio::time::sleep(Duration::from_secs(1)).await;
                while let Ok(SwarmCommand::PublishDht { reply_tx, .. }) = cmd_rx.try_recv() {
                    unanswered.push(reply_tx.unwrap());
                }
                assert_eq!(unanswered.len(), expected);
                unanswered.remove(0).send(true).unwrap();
            }
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn upload_progress_survives_a_restart_and_is_cleaned_up() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            let (stored_first, acked_first) = (MessageId::new(), MessageId::new());
            let online = watch::Sender::new(true);
            let uploads = alice.start_uploads(&online);

            alice.upload(&bob, text(stored_first), &dht).await;
            wait_until(|| alice.shown_status(&bob, stored_first) == "queued_in_dht").await;
            dht.loses_uploads.set(true);
            alice.upload(&bob, text(acked_first), &dht).await;
            alice.receive_ack(&bob, &acked_first).await;

            uploads.abort();
            let _ = uploads.await;
            tokio::time::sleep(Duration::from_secs(60)).await;
            drop(alice);
            let alice = Device::new(&env, "alice", &dht).await;
            assert_eq!(alice.pending_slots(&bob), [0, 1]);
            assert_eq!(alice.shown_status(&bob, stored_first), "queued_in_dht");

            dht.loses_uploads.set(false);
            dht.puts.take();
            alice.start_uploads(&online);
            wait_until(|| alice.pending_slots(&bob) == [0]).await;
            assert_eq!(dht.put_count(), 1);

            alice.receive_ack(&bob, &stored_first).await;
            assert!(alice.pending_slots(&bob).is_empty());
            assert_eq!(alice.progress_rows(), 0);

            alice.upload(&bob, text(MessageId::new()), &dht).await;
            wait_until(|| alice.progress_rows() == 1).await;
            Contact::delete(&alice.db, &bob.user_id).unwrap();
            assert_eq!(alice.progress_rows(), 0);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn edit_queued_after_an_upload_waits_for_its_own_upload() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let env = TestEnv::new();
            let dht = FakeDht::new();
            let (alice, bob) = paired_devices(&env, &dht).await;
            let (id, deleted) = (MessageId::new(), MessageId::new());
            let online = watch::Sender::new(false);
            alice.start_uploads(&online);

            alice.queue(&bob, text(id)).await;
            alice.flush(&bob).await;
            let delete = MessageDelete { target_id: deleted };
            alice
                .queue(&bob, KursalMessage::MessageDelete(delete))
                .await;
            let (contact_id, target) = (hex::encode(bob.user_id.0), hex::encode(deleted.0));
            set_pending_sync(&alice.db, &contact_id, &target, true).unwrap();

            online.send_replace(true);
            wait_until(|| alice.shown_status(&bob, id) == "queued_in_dht").await;
            assert_eq!(alice.announcements(), [("uploaded", vec![id])]);
            assert_eq!(list_pending_sync(&alice.db).len(), 1);

            alice.flush(&bob).await;
            wait_until(|| list_pending_sync(&alice.db).is_empty()).await;
            assert_eq!(alice.announcements(), [("drained", vec![deleted])]);
        })
        .await;
}
