use crate::{
    KursalError,
    api::handle_incoming,
    contacts::Contact,
    crypto::{
        PreKeyBundleData,
        messages::{message_receive, message_send},
        session_initiate,
    },
    first_contact::{
        ContactReply, ContactResponse, FcRejectReason, WireMessage, claim_handshake,
        handle_fc_response,
        ltc::{LtcPayload, LtcPointer, LtcState, fetch_ltc_pointer, ltc_rendezvous_tag},
        proof::{PairingKeys, PairingProof, PairingStatement, PairingStep},
        resolve_ack_waiter,
    },
    identity::{
        UserId,
        generators::{generate_dilithium_keypair, generate_identity_keypair},
    },
    messaging::enums::MessageId,
    network::{
        dht::DHTRecord,
        swarm::{SwarmCommand, SwarmHandle},
    },
    storage::{
        Database, RelayConfig, SharedDatabase, TABLE_KYBER_PRE_KEYS, TABLE_SESSIONS,
        get_contact_terminated, get_dilithium_pub, get_dilithium_secret, get_timestamp_secs,
        set_contact_terminated,
    },
    tests::TestEnv,
};
use futures::FutureExt;
use libp2p::PeerId;
use libsignal_protocol::{DeviceId, ProtocolAddress};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::mpsc;

async fn make_peer(env: &TestEnv, name: &str) -> SharedDatabase {
    let mut db = Database::open(&env.db_path(name), [0u8; 32]).unwrap();
    generate_identity_keypair(&mut db).unwrap();
    generate_dilithium_keypair(&mut db).unwrap();

    SharedDatabase::from_db(db)
}

pub(super) fn signed_reply(
    response: ContactResponse,
    signer: &SharedDatabase,
    publisher: &SharedDatabase,
) -> ContactReply {
    ContactReply::sign(response, &PairingKeys::local(publisher).unwrap(), signer).unwrap()
}

async fn contact_reply(
    peer: &SharedDatabase,
    publisher: &SharedDatabase,
    payload_id: MessageId,
) -> ContactReply {
    let bundle = PreKeyBundleData::build_pre_key_bundle(peer.clone())
        .await
        .unwrap();

    let response = ContactResponse {
        payload_id,
        pre_key_bundle: bundle.serialize().unwrap(),
        peer_id: PeerId::random().to_base58(),
        dilithium_pub_key: get_dilithium_pub(peer).unwrap(),
        relay_addresses: vec![],
        mailbox_kem_ct: vec![],
        mailbox_kem_prekey_id: 0,
        mailbox_ephemeral_pub: vec![],
    };
    signed_reply(response, peer, publisher)
}

fn sender(reply: &ContactReply) -> PeerId {
    reply.response.peer_id.parse().unwrap()
}

fn responder_id(reply: &ContactReply) -> UserId {
    let bundle = PreKeyBundleData::deserialize(&reply.response.pre_key_bundle).unwrap();
    let identity = bundle.identity_key.public_key().serialize().to_vec();

    UserId(Sha256::digest(&identity).into())
}

async fn contact_saved(db: &SharedDatabase, reply: &ContactReply) -> bool {
    Contact::load(db, &responder_id(reply)).unwrap().is_some()
}

async fn load_state(db: &SharedDatabase) -> Option<LtcState> {
    LtcState::load(db).unwrap()
}

async fn uses(db: &SharedDatabase) -> u32 {
    load_state(db).await.unwrap().uses
}

fn last_wire(rx: &mut mpsc::Receiver<SwarmCommand>) -> Option<WireMessage> {
    let mut wire = None;
    while let Ok(cmd) = rx.try_recv() {
        if let SwarmCommand::SendIfConnected { data, .. } = cmd {
            wire = bincode::deserialize::<WireMessage>(&data).ok();
        }
    }

    wire
}

fn assert_rejected(rx: &mut mpsc::Receiver<SwarmCommand>, expected: FcRejectReason) {
    match last_wire(rx) {
        Some(WireMessage::ContactRejected { reason, .. }) => assert_eq!(reason, expected),
        other => panic!("expected a rejection, got {}", wire_name(other)),
    }
}

fn assert_accepted(
    rx: &mut mpsc::Receiver<SwarmCommand>,
    reply: &ContactReply,
    publisher: &SharedDatabase,
    swarm: &SwarmHandle,
) {
    match last_wire(rx) {
        Some(WireMessage::ContactAccepted { payload_id, proof }) => {
            let publisher = PairingKeys::local(publisher).unwrap();
            assert_eq!(payload_id, reply.response.payload_id);
            reply
                .check_answer(Some(Ok(proof)), &swarm.peer_id, &publisher)
                .unwrap();
        }
        other => panic!("expected an acceptance, got {}", wire_name(other)),
    }
}

fn wire_name(wire: Option<WireMessage>) -> &'static str {
    match wire {
        Some(WireMessage::ContactAccepted { .. }) => "ContactAccepted",
        Some(WireMessage::ContactRejected { .. }) => "ContactRejected",
        Some(_) => "another wire message",
        None => "nothing",
    }
}

// The rendezvous sends are fire-and-forget, so a dead receiver is enough.
fn no_swarm() -> mpsc::Sender<SwarmCommand> {
    mpsc::channel(1).0
}

fn channels() -> (
    SwarmHandle,
    mpsc::Receiver<SwarmCommand>,
    mpsc::Sender<crate::api::AppEvent>,
    mpsc::Receiver<crate::api::AppEvent>,
) {
    let (cmd_tx, cmd_rx) = mpsc::channel(64);
    let (event_tx, event_rx) = mpsc::channel(64);
    let swarm = fake_swarm(PeerId::random(), cmd_tx);

    (swarm, cmd_rx, event_tx, event_rx)
}

#[tokio::test]
async fn ltc_full_session_roundtrip() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_alice").await;
    let bob = make_peer(&env, "ltc_bob").await;

    let alice_address = ProtocolAddress::new("alice".to_string(), DeviceId::new(1u8).unwrap());
    let bob_address = ProtocolAddress::new("bob".to_string(), DeviceId::new(1u8).unwrap());

    let alice_bundle = PreKeyBundleData::build_pre_key_bundle_noprekey(alice.clone())
        .await
        .unwrap();
    let now = get_timestamp_secs().unwrap();

    let ltc = LtcPayload {
        payload_id: MessageId::new(),
        peer_id: "alice".to_string(),
        pre_key_bundle: alice_bundle.serialize().unwrap(),
        dilithium_pub_key: get_dilithium_pub(&alice).unwrap(),
        relay_addresses: vec![],
        created_at: now,
        expires_at: now + 604800,
    };

    let ltc_bytes = ltc.serialize().unwrap();
    let ltc_received = LtcPayload::deserialize(&ltc_bytes).unwrap();

    let alice_bundle_for_bob = PreKeyBundleData::deserialize(&ltc_received.pre_key_bundle).unwrap();
    session_initiate(bob.clone(), alice_bundle_for_bob, &alice_address)
        .await
        .unwrap();

    let bob_bundle = PreKeyBundleData::build_pre_key_bundle(bob.clone())
        .await
        .unwrap();
    session_initiate(alice.clone(), bob_bundle, &bob_address)
        .await
        .unwrap();

    let plaintext = b"hello from alice via ltc";
    let ciphertext = message_send(alice.clone(), &bob_address, plaintext)
        .await
        .unwrap();
    let decrypted = message_receive(bob.clone(), &alice_address, &ciphertext)
        .await
        .unwrap();

    assert_eq!(decrypted, plaintext);
}

#[tokio::test]
async fn ltc_state_is_expired() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_expired").await;

    let mut state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    assert!(!state.is_expired());

    state.expires_at = get_timestamp_secs().unwrap() - 100;
    assert!(state.is_expired());
}

#[tokio::test]
async fn ltc_never_expires_when_ttl_is_none() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_never").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, None)
        .await
        .unwrap();

    assert_eq!(state.expires_at, u64::MAX);
    assert!(!state.is_expired());
    assert_eq!(state.dto_serialize().unwrap().expires_at, None);
}

#[tokio::test]
async fn ltc_state_survives_a_storage_roundtrip() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_roundtrip").await;

    let created = LtcState::create(alice.clone(), &no_swarm(), Some(5), Some(3600))
        .await
        .unwrap();
    let loaded = load_state(&alice).await.unwrap();

    assert_eq!(loaded.payload_id, created.payload_id);
    assert_eq!(loaded.expires_at, created.expires_at);
    assert_eq!(loaded.max_uses, Some(5));
    assert_eq!(loaded.uses, 0);

    let dto = loaded.dto_serialize().unwrap();
    assert_eq!(dto.payload_id, hex::encode(created.payload_id.0));
    assert_eq!(dto.expires_at, Some(created.expires_at));
    assert_eq!(dto.max_uses, Some(5));
    assert_eq!(dto.uses, 0);
    assert!(dto.size_bytes > 0);
}

#[tokio::test]
async fn ltc_create_replaces_the_previous_code_and_prunes_its_kyber_prekey() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_replace").await;

    let first = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let second = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();

    assert_ne!(first.payload_id, second.payload_id);
    assert_ne!(first.kyber_pre_key_id, second.kyber_pre_key_id);

    let lock = &*alice;
    let old = lock
        .raw_read(
            TABLE_KYBER_PRE_KEYS,
            &format!("kyber_prekey_{}", first.kyber_pre_key_id),
        )
        .unwrap();
    let new = lock
        .raw_read(
            TABLE_KYBER_PRE_KEYS,
            &format!("kyber_prekey_{}", second.kyber_pre_key_id),
        )
        .unwrap();

    assert!(old.is_none());
    assert!(new.is_some());
}

#[tokio::test]
async fn ltc_revoke_prunes_the_kyber_prekey() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_revoke_kyber").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    LtcState::revoke_ltc(alice.clone(), &no_swarm())
        .await
        .unwrap();

    let stored = alice
        .raw_read(
            TABLE_KYBER_PRE_KEYS,
            &format!("kyber_prekey_{}", state.kyber_pre_key_id),
        )
        .unwrap();

    assert!(stored.is_none());
}

#[tokio::test]
async fn ltc_revoke_clears_the_stored_code() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_revoke_state").await;

    LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    LtcState::revoke_ltc(alice.clone(), &no_swarm())
        .await
        .unwrap();

    assert!(load_state(&alice).await.is_none());
}

#[tokio::test]
async fn ltc_use_is_counted_on_accept() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_count_alice").await;
    let bob = make_peer(&env, "ltc_count_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let reply = contact_reply(&bob, &alice, state.payload_id).await;

    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_accepted(&mut cmd_rx, &reply, &alice, &swarm);
    assert!(contact_saved(&alice, &reply).await);
    assert_eq!(uses(&alice).await, 1);
}

#[tokio::test]
async fn ltc_unlimited_code_accepts_repeatedly() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_unlimited_alice").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    for i in 0..3 {
        let peer = make_peer(&env, &format!("ltc_unlimited_peer{i}")).await;
        let reply = contact_reply(&peer, &alice, state.payload_id).await;

        handle_fc_response(
            sender(&reply),
            reply.clone(),
            alice.clone(),
            &swarm,
            &event_tx,
        )
        .await
        .unwrap();

        assert_accepted(&mut cmd_rx, &reply, &alice, &swarm);
        assert!(contact_saved(&alice, &reply).await);
    }

    assert_eq!(uses(&alice).await, 3);
}

#[tokio::test]
async fn ltc_rejects_once_max_uses_is_reached() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_max_alice").await;
    let bob = make_peer(&env, "ltc_max_bob").await;
    let carol = make_peer(&env, "ltc_max_carol").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), Some(1), Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let first = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&first),
        first.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &first, &alice, &swarm);
    assert_eq!(uses(&alice).await, 1);

    let second = contact_reply(&carol, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&second),
        second.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_rejected(&mut cmd_rx, FcRejectReason::AlreadyUsed);
    assert!(!contact_saved(&alice, &second).await);
    assert_eq!(uses(&alice).await, 1);
}

#[tokio::test]
async fn ltc_lowering_max_uses_below_current_uses_exhausts_the_code() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_lower_alice").await;
    let bob = make_peer(&env, "ltc_lower_bob").await;
    let carol = make_peer(&env, "ltc_lower_carol").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), Some(5), Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let first = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&first),
        first.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &first, &alice, &swarm);
    assert_eq!(uses(&alice).await, 1);

    let dto = LtcState::update_limits(alice.clone(), Some(1), Some(3600))
        .await
        .unwrap();
    assert_eq!(dto.max_uses, Some(1));
    assert_eq!(dto.uses, 1);

    let second = contact_reply(&carol, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&second),
        second.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_rejected(&mut cmd_rx, FcRejectReason::AlreadyUsed);
    assert!(!contact_saved(&alice, &second).await);
}

#[tokio::test]
async fn ltc_response_from_a_removed_contact_re_adds_them() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_readd_alice").await;
    let bob = make_peer(&env, "ltc_readd_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let first = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&first),
        first.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &first, &alice, &swarm);

    let bob_hex = hex::encode(responder_id(&first).0);
    set_contact_terminated(&alice, &bob_hex, true).unwrap();

    let again = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&again),
        again.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &again, &alice, &swarm);

    let readded = Contact::load(&alice, &responder_id(&again))
        .unwrap()
        .unwrap();
    assert_eq!(readded.peer_id, again.response.peer_id);
    assert!(!get_contact_terminated(&alice, &bob_hex));
    assert_eq!(uses(&alice).await, 2);
}

#[tokio::test]
async fn ltc_response_during_another_handshake_is_refused() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_busy_alice").await;
    let bob = make_peer(&env, "ltc_busy_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    let claim = claim_handshake(&responder_id(&reply)).unwrap();

    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_rejected(&mut cmd_rx, FcRejectReason::InProgress);
    assert!(!contact_saved(&alice, &reply).await);
    assert_eq!(uses(&alice).await, 0);

    drop(claim);
    let retry = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&retry),
        retry.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &retry, &alice, &swarm);
    assert!(contact_saved(&alice, &retry).await);
}

#[tokio::test]
async fn ltc_repeated_response_is_ignored_while_the_first_is_handled() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_repeat_alice").await;
    let bob = make_peer(&env, "ltc_repeat_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let reply = contact_reply(&bob, &alice, state.payload_id).await;

    let (cmd_tx, mut cmd_rx) = mpsc::channel(1);
    let (event_tx, _event_rx) = mpsc::channel(8);
    cmd_tx.send(SwarmCommand::EnableNearby).await.unwrap();
    let swarm = fake_swarm(PeerId::random(), cmd_tx);

    let handle = || {
        handle_fc_response(
            sender(&reply),
            reply.clone(),
            alice.clone(),
            &swarm,
            &event_tx,
        )
    };
    let mut first = std::pin::pin!(handle());
    assert!(futures::poll!(first.as_mut()).is_pending());
    assert!(handle().now_or_never().is_some());

    let mut commands = Vec::new();
    let receive = async {
        for _ in 0..3 {
            commands.extend(cmd_rx.recv().await);
        }
    };
    let (outcome, ()) = tokio::join!(first, receive);
    outcome.unwrap();
    assert!(matches!(
        commands[..],
        [
            SwarmCommand::EnableNearby,
            SwarmCommand::SendIfConnected { .. },
            SwarmCommand::ContactAdded { .. },
        ]
    ));
    assert_eq!(uses(&alice).await, 1);

    handle().await.unwrap();
    assert_accepted(&mut cmd_rx, &reply, &alice, &swarm);
}

#[tokio::test]
async fn ltc_raising_max_uses_revives_an_exhausted_code() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_raise_alice").await;
    let bob = make_peer(&env, "ltc_raise_bob").await;
    let carol = make_peer(&env, "ltc_raise_carol").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), Some(1), Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let first = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&first),
        first.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &first, &alice, &swarm);

    LtcState::update_limits(alice.clone(), Some(2), Some(3600))
        .await
        .unwrap();

    let second = contact_reply(&carol, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&second),
        second.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_accepted(&mut cmd_rx, &second, &alice, &swarm);
    assert!(contact_saved(&alice, &second).await);
    assert_eq!(uses(&alice).await, 2);
}

#[tokio::test]
async fn ltc_expired_code_is_rejected() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_expiry_alice").await;
    let bob = make_peer(&env, "ltc_expiry_bob").await;

    let mut state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();

    state.expires_at = get_timestamp_secs().unwrap() - 1;
    state.save(&alice).unwrap();

    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_rejected(&mut cmd_rx, FcRejectReason::Expired);
    assert!(!contact_saved(&alice, &reply).await);
    assert_eq!(uses(&alice).await, 0);
}

#[tokio::test]
async fn ltc_revoked_code_is_rejected() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_revoked_alice").await;
    let bob = make_peer(&env, "ltc_revoked_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    LtcState::revoke_ltc(alice.clone(), &no_swarm())
        .await
        .unwrap();

    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_rejected(&mut cmd_rx, FcRejectReason::Unknown);
    assert!(!contact_saved(&alice, &reply).await);
}

#[tokio::test]
async fn ltc_unknown_payload_id_is_rejected() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_unknown_alice").await;
    let bob = make_peer(&env, "ltc_unknown_bob").await;

    LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();

    let reply = contact_reply(&bob, &alice, MessageId::new()).await;
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_rejected(&mut cmd_rx, FcRejectReason::Unknown);
    assert!(!contact_saved(&alice, &reply).await);
    assert_eq!(uses(&alice).await, 0);
}

#[tokio::test]
async fn ltc_existing_contact_does_not_burn_a_use() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_reimport_alice").await;
    let bob = make_peer(&env, "ltc_reimport_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &reply, &alice, &swarm);
    assert_eq!(uses(&alice).await, 1);

    let mut again = reply.response.clone();
    again.peer_id = PeerId::random().to_base58();
    let again = signed_reply(again, &bob, &alice);
    handle_fc_response(
        sender(&again),
        again.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    assert_accepted(&mut cmd_rx, &again, &alice, &swarm);
    assert_eq!(uses(&alice).await, 1);
}

#[tokio::test]
async fn last_resort_kyber_prekey_survives_reuse() {
    use libsignal_protocol::{KeyPair, KyberPreKeyStore, SignedPreKeyId};
    use rand::{TryRngCore, rngs::OsRng};

    let env = TestEnv::new();
    let mut alice = make_peer(&env, "lastresort").await;
    let mut rng = OsRng.unwrap_err();

    let onetime_id = PreKeyBundleData::build_pre_key_bundle(alice.clone())
        .await
        .unwrap()
        .kyber_pre_key_id;
    let lastresort_id = PreKeyBundleData::build_pre_key_bundle_noprekey(alice.clone())
        .await
        .unwrap()
        .kyber_pre_key_id;

    let base_key = KeyPair::generate(&mut rng).public_key;
    let signed_id = SignedPreKeyId::from(1u32);

    alice
        .mark_kyber_pre_key_used(onetime_id, signed_id, &base_key)
        .await
        .unwrap();
    alice
        .mark_kyber_pre_key_used(lastresort_id, signed_id, &base_key)
        .await
        .unwrap();

    assert!(alice.get_kyber_pre_key(onetime_id).await.is_err());
    assert!(alice.get_kyber_pre_key(lastresort_id).await.is_ok());
}

#[tokio::test]
async fn ltc_response_replay_ignored() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_replay_alice").await;
    let bob = make_peer(&env, "ltc_replay_bob").await;

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    let bob_user_id = responder_id(&reply);

    let (swarm, _cmd_rx, event_tx, _event_rx) = channels();
    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    let stored_peer_id = reply.response.peer_id.clone();
    let mut contact = Contact::load(&alice, &bob_user_id).unwrap().unwrap();
    contact.verified = true;
    contact.offline.send_counter = 5;
    contact.save(&alice).unwrap();

    handle_fc_response(
        sender(&reply),
        reply.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();

    let mut altered = reply.response.clone();
    altered.relay_addresses = vec!["/ip4/6.6.6.6/tcp/4001".to_string()];
    altered.peer_id = PeerId::random().to_base58();
    let altered = signed_reply(altered, &bob, &alice);
    handle_fc_response(sender(&altered), altered, alice.clone(), &swarm, &event_tx)
        .await
        .unwrap();

    let reloaded = Contact::load(&alice, &bob_user_id).unwrap().unwrap();
    assert!(reloaded.verified);
    assert_eq!(reloaded.offline.send_counter, 5);
    assert_eq!(reloaded.peer_id, stored_peer_id);
    assert!(reloaded.known_addresses.is_empty());
    assert_eq!(uses(&alice).await, 1);
}

pub(super) fn fake_swarm(peer_id: PeerId, cmd_tx: mpsc::Sender<SwarmCommand>) -> SwarmHandle {
    SwarmHandle {
        peer_id,
        cmd_tx,
        relay_config: RelayConfig {
            max_connections: 0,
            max_connections_per_ip: 0,
        },
        mdns_enabled: false,
        port: 0,
        port_problem: None,
    }
}

async fn signed_pointer(
    signer: &SharedDatabase,
    tag: &[u8; 32],
    payload_id: MessageId,
    peer_id: &str,
    seq: u64,
) -> LtcPointer {
    let mut pointer = LtcPointer {
        payload_id,
        peer_id: peer_id.to_string(),
        relay_addresses: vec![],
        seq,
        signature: vec![],
    };

    let secret = get_dilithium_secret(signer).unwrap();
    pointer.sign(tag, secret).unwrap();

    pointer
}

async fn pointer_record(tag: &[u8; 32], pointer: &LtcPointer, dilithium_pub: &[u8]) -> Vec<u8> {
    DHTRecord::new(
        tag.to_vec(),
        pointer.seal(dilithium_pub).unwrap(),
        get_timestamp_secs().unwrap(),
        true,
    )
    .await
    .unwrap()
    .serialize()
    .unwrap()
}

pub(super) fn sent_reply(data: &[u8]) -> ContactReply {
    match bincode::deserialize(data).ok() {
        Some(WireMessage::ContactReply(reply)) => reply,
        other => panic!("expected a reply, got {}", wire_name(other)),
    }
}

pub(super) fn answer_as(signer: &SharedDatabase, peer: PeerId, sent: &[u8]) {
    let reply = sent_reply(sent);
    let proof = reply.accept(&peer, signer).unwrap();
    resolve_ack_waiter(peer, reply.response.payload_id, Ok(proof));
}

fn spawn_swarm_responder(
    mut cmd_rx: mpsc::Receiver<SwarmCommand>,
    records: Vec<Vec<u8>>,
    payload_id: MessageId,
    ack: Option<std::result::Result<SharedDatabase, FcRejectReason>>,
    seen: Arc<StdMutex<Vec<String>>>,
) {
    tokio::spawn(async move {
        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                SwarmCommand::GetListenAddresses { reply_tx } => {
                    let _ = reply_tx.send(vec![]);
                }
                SwarmCommand::FetchDht { reply_tx, .. } => {
                    for record in &records {
                        let _ = reply_tx.send(record.clone()).await;
                    }
                }
                SwarmCommand::SendMessage { peer_id, data, .. } => {
                    seen.lock().unwrap().push(peer_id.to_base58());
                    match &ack {
                        Some(Ok(publisher)) => {
                            answer_as(publisher, PeerId::random(), &data);
                            answer_as(publisher, peer_id, &data);
                        }
                        Some(Err(reason)) => {
                            resolve_ack_waiter(PeerId::random(), payload_id, Err(*reason));
                            resolve_ack_waiter(peer_id, payload_id, Err(*reason));
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
    });
}

async fn alice_ltc_payload(alice: &SharedDatabase, peer_id: &str) -> LtcPayload {
    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();

    LtcPayload {
        payload_id: state.payload_id,
        peer_id: peer_id.to_string(),
        pre_key_bundle: state.pre_key_bundle,
        dilithium_pub_key: state.dilithium_pub_key,
        relay_addresses: vec![],
        created_at: state.created_at,
        expires_at: state.expires_at,
    }
}

#[tokio::test]
async fn ltc_rendezvous_tag_survives_edits_and_moves_on_replace() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_tag_stable").await;

    let first = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let tag = first.rendezvous_tag();

    LtcState::update_limits(alice.clone(), Some(9), Some(7200))
        .await
        .unwrap();
    assert_eq!(load_state(&alice).await.unwrap().rendezvous_tag(), tag);

    let replaced = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    assert_ne!(replaced.rendezvous_tag(), tag);
}

#[tokio::test]
async fn ltc_pointer_signature_roundtrip_and_tampering() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_sign").await;
    let mallory = make_peer(&env, "ltc_ptr_mallory").await;

    let alice_pub = get_dilithium_pub(&alice).unwrap();
    let payload_id = MessageId::new();
    let tag = ltc_rendezvous_tag(&payload_id, &alice_pub);
    let peer = PeerId::random().to_base58();

    let pointer = signed_pointer(&alice, &tag, payload_id, &peer, 100).await;
    assert!(pointer.verify(&tag, &alice_pub));

    let mut flipped = signed_pointer(&alice, &tag, payload_id, &peer, 100).await;
    flipped.signature[0] ^= 0xFF;
    assert!(!flipped.verify(&tag, &alice_pub));

    let mut moved = signed_pointer(&alice, &tag, payload_id, &peer, 100).await;
    moved.peer_id = PeerId::random().to_base58();
    assert!(!moved.verify(&tag, &alice_pub));

    let mut rolled = signed_pointer(&alice, &tag, payload_id, &peer, 100).await;
    rolled.seq = 999;
    assert!(!rolled.verify(&tag, &alice_pub));

    let forged = signed_pointer(&mallory, &tag, payload_id, &peer, 100).await;
    assert!(!forged.verify(&tag, &alice_pub));

    let other_tag = ltc_rendezvous_tag(&MessageId::new(), &alice_pub);
    assert!(!pointer.verify(&other_tag, &alice_pub));
}

#[tokio::test]
async fn ltc_pointer_record_hides_its_contents_from_storers() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_sealed").await;

    let alice_pub = get_dilithium_pub(&alice).unwrap();
    let payload_id = MessageId::new();
    let tag = ltc_rendezvous_tag(&payload_id, &alice_pub);
    let peer = PeerId::random().to_base58();

    let pointer = signed_pointer(&alice, &tag, payload_id, &peer, 100).await;
    let sealed = pointer.seal(&alice_pub).unwrap();

    assert!(!sealed.windows(16).any(|w| w == payload_id.0.as_slice()));
    assert!(!sealed.windows(peer.len()).any(|w| w == peer.as_bytes()));
    assert!(LtcPointer::open(&sealed, &MessageId::new(), &alice_pub).is_err());

    let opened = LtcPointer::open(&sealed, &payload_id, &alice_pub).unwrap();
    assert_eq!(opened.peer_id, peer);
}

#[tokio::test]
async fn ltc_pointer_fetch_keeps_the_highest_seq() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_seq").await;

    let alice_pub = get_dilithium_pub(&alice).unwrap();
    let payload_id = MessageId::new();
    let tag = ltc_rendezvous_tag(&payload_id, &alice_pub);

    let stale = signed_pointer(&alice, &tag, payload_id, "stale-peer", 10).await;
    let fresh = signed_pointer(&alice, &tag, payload_id, "fresh-peer", 20).await;

    let records = vec![
        pointer_record(&tag, &stale, &alice_pub).await,
        pointer_record(&tag, &fresh, &alice_pub).await,
    ];

    let (cmd_tx, cmd_rx) = mpsc::channel(64);
    spawn_swarm_responder(
        cmd_rx,
        records,
        payload_id,
        None,
        Arc::new(StdMutex::new(vec![])),
    );

    let found = fetch_ltc_pointer(&tag, &alice_pub, payload_id, &cmd_tx)
        .await
        .unwrap()
        .expect("a pointer");

    assert_eq!(found.peer_id, "fresh-peer");
}

#[tokio::test]
async fn ltc_pointer_fetch_discards_forged_and_foreign_records() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_forged").await;
    let mallory = make_peer(&env, "ltc_ptr_forger").await;

    let alice_pub = get_dilithium_pub(&alice).unwrap();
    let payload_id = MessageId::new();
    let tag = ltc_rendezvous_tag(&payload_id, &alice_pub);

    let forged = signed_pointer(&mallory, &tag, payload_id, "attacker-peer", 50).await;
    let foreign = signed_pointer(&alice, &tag, MessageId::new(), "other-code-peer", 60).await;

    let records = vec![
        pointer_record(&tag, &forged, &alice_pub).await,
        pointer_record(&tag, &foreign, &alice_pub).await,
    ];

    let (cmd_tx, cmd_rx) = mpsc::channel(64);
    spawn_swarm_responder(
        cmd_rx,
        records,
        payload_id,
        None,
        Arc::new(StdMutex::new(vec![])),
    );

    let found = fetch_ltc_pointer(&tag, &alice_pub, payload_id, &cmd_tx)
        .await
        .unwrap();

    assert!(found.is_none());
}

#[tokio::test]
async fn ltc_revoke_removes_the_rendezvous_record() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_revoke").await;

    let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
    let state = LtcState::create(alice.clone(), &cmd_tx, None, Some(3600))
        .await
        .unwrap();
    let tag = state.rendezvous_tag();

    while cmd_rx.try_recv().is_ok() {}

    LtcState::revoke_ltc(alice.clone(), &cmd_tx).await.unwrap();

    let mut removed = None;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let SwarmCommand::RemoveDht { key } = cmd {
            removed = Some(key);
        }
    }

    assert_eq!(removed, Some(tag.to_vec()));
}

#[tokio::test]
async fn ltc_follow_rotations_off_publishes_nothing() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_ptr_off").await;

    let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
    LtcState::create(alice.clone(), &cmd_tx, None, Some(3600))
        .await
        .unwrap();

    let dto = LtcState::set_follow_rotations(alice.clone(), &cmd_tx, false)
        .await
        .unwrap();
    assert!(!dto.follow_rotations);

    while cmd_rx.try_recv().is_ok() {}

    let (event_tx, _event_rx) = mpsc::channel(16);
    LtcState::publish_pointer(
        alice.clone(),
        fake_swarm(PeerId::random(), cmd_tx.clone()),
        event_tx,
    )
    .await
    .unwrap();

    let mut published = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, SwarmCommand::PublishDht { .. }) {
            published = true;
        }
    }

    assert!(!published);
    assert!(
        load_state(&alice)
            .await
            .unwrap()
            .pointer_published_at
            .is_none()
    );
}

#[tokio::test]
async fn ltc_import_falls_back_to_the_rendezvous_pointer() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_fallback_alice").await;
    let bob = make_peer(&env, "ltc_fallback_bob").await;

    // A peer id the importer cannot even parse stands in for a dead one, so the
    // first attempt fails immediately instead of burning the ack timeout.
    let payload = alice_ltc_payload(&alice, "dead-peer-id").await;
    let tag = ltc_rendezvous_tag(&payload.payload_id, &payload.dilithium_pub_key);

    let live = PeerId::random();
    let pointer = signed_pointer(
        &alice,
        &tag,
        payload.payload_id,
        &live.to_base58(),
        get_timestamp_secs().unwrap(),
    )
    .await;

    let (cmd_tx, cmd_rx) = mpsc::channel(64);
    let seen = Arc::new(StdMutex::new(vec![]));
    spawn_swarm_responder(
        cmd_rx,
        vec![pointer_record(&tag, &pointer, &payload.dilithium_pub_key).await],
        payload.payload_id,
        Some(Ok(alice.clone())),
        seen.clone(),
    );

    let contact = LtcState::import_ltc(payload, bob.clone(), &fake_swarm(PeerId::random(), cmd_tx))
        .await
        .unwrap();

    assert_eq!(contact.peer_id, live.to_base58());
    assert_eq!(seen.lock().unwrap().as_slice(), &[live.to_base58()]);
}

#[tokio::test]
async fn ltc_import_does_not_retry_after_a_rejection() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_reject_alice").await;
    let bob = make_peer(&env, "ltc_reject_bob").await;

    let publisher = PeerId::random();
    let payload = alice_ltc_payload(&alice, &publisher.to_base58()).await;
    let tag = ltc_rendezvous_tag(&payload.payload_id, &payload.dilithium_pub_key);

    let elsewhere = signed_pointer(
        &alice,
        &tag,
        payload.payload_id,
        &PeerId::random().to_base58(),
        get_timestamp_secs().unwrap(),
    )
    .await;

    let (cmd_tx, cmd_rx) = mpsc::channel(64);
    let seen = Arc::new(StdMutex::new(vec![]));
    spawn_swarm_responder(
        cmd_rx,
        vec![pointer_record(&tag, &elsewhere, &payload.dilithium_pub_key).await],
        payload.payload_id,
        Some(Err(FcRejectReason::AlreadyUsed)),
        seen.clone(),
    );

    let result =
        LtcState::import_ltc(payload, bob.clone(), &fake_swarm(PeerId::random(), cmd_tx)).await;

    assert!(result.is_err());
    assert_eq!(seen.lock().unwrap().as_slice(), &[publisher.to_base58()]);
}

async fn import_with_one_live_peer(name: &str, card_is_live: bool) {
    let env = TestEnv::new();
    let alice = make_peer(&env, &format!("{name}_alice")).await;
    let bob = make_peer(&env, &format!("{name}_bob")).await;

    let card = PeerId::random();
    let rendezvous = PeerId::random();
    let live = if card_is_live { card } else { rendezvous };

    let payload = alice_ltc_payload(&alice, &card.to_base58()).await;
    let payload_id = payload.payload_id;
    let tag = ltc_rendezvous_tag(&payload_id, &payload.dilithium_pub_key);
    let pointer = signed_pointer(
        &alice,
        &tag,
        payload_id,
        &rendezvous.to_base58(),
        get_timestamp_secs().unwrap(),
    )
    .await;
    let record = pointer_record(&tag, &pointer, &payload.dilithium_pub_key).await;

    let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
    let publisher = alice.clone();
    tokio::spawn(async move {
        let mut tried = Vec::new();
        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                SwarmCommand::GetListenAddresses { reply_tx } => {
                    let _ = reply_tx.send(vec![]);
                }
                SwarmCommand::FetchDht { reply_tx, .. } => {
                    let _ = reply_tx.send(record.clone()).await;
                }
                SwarmCommand::SendMessage { peer_id, data, .. } => {
                    tried.push(peer_id);
                    if tried == [card, rendezvous] {
                        resolve_ack_waiter(live, payload_id, Err(FcRejectReason::InProgress));
                        answer_as(&publisher, live, &data);
                    }
                }
                _ => {}
            }
        }
    });

    let contact = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        LtcState::import_ltc(payload, bob.clone(), &fake_swarm(PeerId::random(), cmd_tx)),
    )
    .await
    .expect("the import waited for the silent peer")
    .unwrap();

    assert_eq!(contact.peer_id, live.to_base58());
}

#[tokio::test]
async fn ltc_import_tries_the_rendezvous_peer_while_the_card_peer_is_silent() {
    import_with_one_live_peer("ltc_race_moved", false).await;
}

#[tokio::test]
async fn ltc_import_keeps_the_card_peer_when_the_pointer_is_stale() {
    import_with_one_live_peer("ltc_race_stale", true).await;
}

#[tokio::test]
async fn ltc_reply_with_someone_elses_keys_is_refused() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_forged_alice").await;
    let carol = make_peer(&env, "ltc_forged_carol").await;
    let mallory = make_peer(&env, "ltc_forged_mallory").await;
    let mallory_peer = PeerId::random();

    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();

    let genuine = contact_reply(&carol, &alice, state.payload_id).await;
    let mut moved = genuine.clone();
    moved.response.peer_id = mallory_peer.to_base58();
    let mut unsigned = moved.clone();
    unsigned.proof = PairingProof {
        identity_signature: vec![],
        dilithium_signature: vec![],
    };
    let signed_by_mallory = signed_reply(moved.response.clone(), &mallory, &alice);
    let forged = [unsigned, signed_by_mallory, moved, genuine.clone()];

    for reply in &forged {
        handle_fc_response(
            mallory_peer,
            reply.clone(),
            alice.clone(),
            &swarm,
            &event_tx,
        )
        .await
        .unwrap();
        assert_rejected(&mut cmd_rx, FcRejectReason::Unknown);
        assert!(!contact_saved(&alice, &genuine).await);
        assert!(alice.raw_readall(TABLE_SESSIONS).unwrap().is_empty());
        assert_eq!(uses(&alice).await, 0);
    }

    handle_fc_response(
        sender(&genuine),
        genuine.clone(),
        alice.clone(),
        &swarm,
        &event_tx,
    )
    .await
    .unwrap();
    assert_accepted(&mut cmd_rx, &genuine, &alice, &swarm);

    for reply in forged {
        handle_fc_response(mallory_peer, reply, alice.clone(), &swarm, &event_tx)
            .await
            .unwrap();
        assert_rejected(&mut cmd_rx, FcRejectReason::Unknown);
    }
    let saved = Contact::load(&alice, &responder_id(&genuine)).unwrap();
    assert_eq!(saved.unwrap().peer_id, genuine.response.peer_id);
    assert_eq!(uses(&alice).await, 1);
}

#[tokio::test]
async fn ltc_card_with_a_swapped_peer_still_finds_its_owner() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_swapped_alice").await;
    let bob = make_peer(&env, "ltc_swapped_bob").await;
    let mallory = make_peer(&env, "ltc_swapped_mallory").await;
    let (alice_peer, mallory_peer) = (PeerId::random(), PeerId::random());

    let payload = alice_ltc_payload(&alice, &mallory_peer.to_base58()).await;
    let card = payload.serialize().unwrap();
    let import = async |records: Vec<Vec<u8>>| {
        let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
        let (alice, mallory) = (alice.clone(), mallory.clone());
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    SwarmCommand::GetListenAddresses { reply_tx } => {
                        let _ = reply_tx.send(vec![]);
                    }
                    SwarmCommand::FetchDht { reply_tx, .. } => {
                        for record in &records {
                            let _ = reply_tx.send(record.clone()).await;
                        }
                    }
                    SwarmCommand::SendMessage { peer_id, data, .. } if peer_id == alice_peer => {
                        answer_as(&alice, peer_id, &data);
                    }
                    SwarmCommand::SendMessage { peer_id, data, .. } => {
                        answer_as(&mallory, peer_id, &data);
                    }
                    _ => {}
                }
            }
        });
        let card = LtcPayload::deserialize(&card).unwrap();
        LtcState::import_ltc(card, bob.clone(), &fake_swarm(PeerId::random(), cmd_tx)).await
    };

    let fooled = import(vec![]).await;
    assert!(matches!(fooled, Err(KursalError::UnprovenPeer)));
    assert!(Contact::load_all(&bob).unwrap().is_empty());
    assert!(bob.raw_readall(TABLE_SESSIONS).unwrap().is_empty());

    let tag = ltc_rendezvous_tag(&payload.payload_id, &payload.dilithium_pub_key);
    let pointer = signed_pointer(
        &alice,
        &tag,
        payload.payload_id,
        &alice_peer.to_base58(),
        get_timestamp_secs().unwrap(),
    )
    .await;
    let record = pointer_record(&tag, &pointer, &payload.dilithium_pub_key).await;
    let contact = import(vec![record]).await.unwrap();
    assert_eq!(contact.peer_id, alice_peer.to_base58());
}

#[tokio::test]
async fn pairing_proof_needs_both_signatures_and_the_same_statement() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "proof_alice").await;
    let mallory = make_peer(&env, "proof_mallory").await;
    let alice_keys = PairingKeys::local(&alice).unwrap();
    let mallory_keys = PairingKeys::local(&mallory).unwrap();

    let statement = PairingStatement {
        step: PairingStep::CodeReply,
        signer_peer_id: "alice",
        signer: &alice_keys,
        other: &mallory_keys,
        transcript: [1; 32],
    };
    let genuine = statement.sign(&alice).unwrap();
    let forged = statement.sign(&mallory).unwrap();
    assert!(statement.is_proven_by(&genuine));

    let only_identity = PairingProof {
        dilithium_signature: forged.dilithium_signature,
        ..genuine.clone()
    };
    let only_dilithium = PairingProof {
        identity_signature: forged.identity_signature,
        ..genuine.clone()
    };
    let truncated = PairingProof {
        identity_signature: genuine.identity_signature[1..].to_vec(),
        dilithium_signature: genuine.dilithium_signature[1..].to_vec(),
    };
    for proof in [only_identity, only_dilithium, truncated] {
        assert!(!statement.is_proven_by(&proof));
    }

    let broken_keys = PairingKeys {
        identity: vec![5; 3],
        dilithium: vec![5; 3],
    };
    let other_statements = [
        PairingStatement {
            step: PairingStep::CodeAcceptance,
            ..statement
        },
        PairingStatement {
            signer_peer_id: "mallory",
            ..statement
        },
        PairingStatement {
            signer: &broken_keys,
            ..statement
        },
        PairingStatement {
            other: &alice_keys,
            ..statement
        },
        PairingStatement {
            transcript: [2; 32],
            ..statement
        },
    ];
    for other in other_statements {
        assert!(!other.is_proven_by(&genuine));
    }
}

#[tokio::test]
async fn reply_from_an_older_version_is_ignored() {
    let env = TestEnv::new();
    let alice = make_peer(&env, "ltc_old_alice").await;
    let bob = make_peer(&env, "ltc_old_bob").await;
    let state = LtcState::create(alice.clone(), &no_swarm(), None, Some(3600))
        .await
        .unwrap();

    let reply = contact_reply(&bob, &alice, state.payload_id).await;
    let old_format = bincode::serialize(&(1u32, &reply.response)).unwrap();
    let (swarm, mut cmd_rx, event_tx, _event_rx) = channels();
    let (chunk_tx, _chunk_rx) = mpsc::channel(1);
    handle_incoming(
        sender(&reply),
        old_format,
        alice.clone(),
        env.data_dir(),
        &swarm,
        &event_tx,
        &chunk_tx,
    )
    .await
    .unwrap();

    assert!(cmd_rx.try_recv().is_err());
    assert!(!contact_saved(&alice, &reply).await);

    let number = |wire: WireMessage| bincode::serialize(&wire).unwrap()[0];
    let rejected = WireMessage::ContactRejected {
        payload_id: state.payload_id,
        reason: FcRejectReason::Unknown,
    };
    assert_eq!(number(WireMessage::Encrypted(vec![])), 0);
    assert_eq!(number(WireMessage::Terminate), 3);
    assert_eq!(number(rejected), 5);
    assert_eq!(number(WireMessage::EncryptedOptional(vec![])), 6);
}
