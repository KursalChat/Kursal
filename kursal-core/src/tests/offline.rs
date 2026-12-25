use crate::dto::{MessageResponse, apply_offline_overlay};
use crate::identity::UserId;
use crate::messaging::StoredMessage;
use crate::messaging::enums::{Direction, KursalMessage, MessageId, MessageStatus, TextMessage};
use crate::messaging::offline::{
    OfflineState, PendingBundle, QueuedDr, clear_pending_ack, drop_acked_bundles, list_pending_ack,
    write_pending_ack,
};
use crate::storage::get_timestamp_secs;
use crate::tests::TestEnv;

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
    let bundled_id = MessageId::new();
    let plain_id = MessageId::new();

    let mut rows: Vec<MessageResponse> = vec![
        text_stored(queued_id, Direction::Sent, MessageStatus::Sending, 1).into(),
        text_stored(bundled_id, Direction::Sent, MessageStatus::Sending, 2).into(),
        text_stored(plain_id, Direction::Sent, MessageStatus::Sending, 3).into(),
    ];

    let mut offline = OfflineState::default();
    offline.send_queue.push(QueuedDr {
        message_id: Some(queued_id),
        ciphertext: vec![],
    });
    offline.pending_bundles.push(PendingBundle {
        counter: 0,
        bytes: vec![],
        created_at: 0,
        tag: [0u8; 32],
        message_ids: vec![bundled_id],
    });

    apply_offline_overlay(&mut rows, &offline);

    assert_eq!(rows[0].status, "queued");
    assert_eq!(rows[1].status, "queued_in_dht");
    assert_eq!(rows[2].status, "sending");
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
    assert!(drop_acked_bundles(&mut st, &id));
    assert!(st.pending_bundles.is_empty());
    assert!(!drop_acked_bundles(&mut st, &id));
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
