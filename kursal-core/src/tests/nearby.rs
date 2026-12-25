use crate::{
    KursalError,
    api::AppEvent,
    contacts::Contact,
    crypto::PreKeyBundleData,
    first_contact::{
        nearby::{
            NearbyBeacon, NearbyMessage, NearbyOffer, NearbyPacket, NearbyReply, NearbyTransport,
            handle_nearby_request, mdns::MdnsTransport, nearby_connect,
        },
        proof::{PairingKeys, PairingStatement, PairingStep, pairing_transcript},
    },
    identity::generators::{generate_dilithium_keypair, generate_identity_keypair},
    network::swarm::{SwarmCommand, SwarmHandle},
    storage::{Database, SharedDatabase, TABLE_SESSIONS},
    tests::{TestEnv, ltc::fake_swarm},
};
use libp2p::PeerId;
use libsignal_protocol::KeyPair;
use rand::{TryRngCore, rngs::OsRng};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{Mutex, mpsc, oneshot};

struct MockNearbyTransport {
    sent: Arc<Mutex<Vec<(String, NearbyMessage)>>>,
    pending: Arc<Mutex<HashMap<String, mpsc::Sender<NearbyMessage>>>>,
}

impl MockNearbyTransport {
    fn new() -> Self {
        Self {
            sent: Arc::new(Mutex::new(Vec::new())),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

#[async_trait::async_trait]
impl NearbyTransport for MockNearbyTransport {
    async fn start(&self, _beacon: NearbyBeacon) {}

    async fn stop(&self) {}

    async fn send(&self, peer_id: &str, msg: NearbyMessage) -> crate::Result<()> {
        self.sent.lock().await.push((peer_id.to_string(), msg));
        Ok(())
    }

    async fn register_handshake(&self, peer_id: &str) -> mpsc::Receiver<NearbyMessage> {
        let (tx, rx) = mpsc::channel(8);
        self.pending.lock().await.insert(peer_id.to_string(), tx);
        rx
    }

    async fn unregister_handshake(&self, peer_id: &str) {
        self.pending.lock().await.remove(peer_id);
    }
}

fn make_db(env: &TestEnv, name: &str) -> SharedDatabase {
    let db = Database::open(&env.db_path(name), [0u8; 32]).unwrap();
    SharedDatabase::from_db(db)
}

#[tokio::test]
async fn nearby_packet_roundtrip_beacon_and_message() {
    let beacon = NearbyBeacon {
        peer_id: "peer-a".to_string(),
        session_name: "Crimson Fox".to_string(),
    };

    let bytes = NearbyPacket::Beacon(beacon.clone()).serialize().unwrap();
    let decoded = NearbyPacket::deserialize(&bytes).unwrap();
    match decoded {
        NearbyPacket::Beacon(v) => {
            assert_eq!(v.peer_id, beacon.peer_id);
            assert_eq!(v.session_name, beacon.session_name);
        }
        _ => panic!("expected beacon packet"),
    }

    let msg = NearbyMessage::ConnectRequest {
        from_session_name: "Blue Owl".to_string(),
    };
    let bytes = NearbyPacket::Message(msg).serialize().unwrap();
    let decoded = NearbyPacket::deserialize(&bytes).unwrap();
    match decoded {
        NearbyPacket::Message(NearbyMessage::ConnectRequest { from_session_name }) => {
            assert_eq!(from_session_name, "Blue Owl");
        }
        _ => panic!("expected connect request packet"),
    }
}

#[tokio::test]
async fn mdns_send_wraps_message_in_nearby_packet() {
    let (cmd_tx, mut cmd_rx) = mpsc::channel(8);
    let my_beacon = Arc::new(Mutex::new(None));
    let transport = MdnsTransport::new(cmd_tx, my_beacon);

    transport
        .send(
            "12D3KooWQ6QY5qX4W1Q8Tyf8f7F8nN6LdQ2hUYkS8h2Kk4fT5aVY",
            NearbyMessage::ConnectDecline,
        )
        .await
        .unwrap();

    let cmd = cmd_rx.recv().await.expect("expected outbound command");
    let SwarmCommand::SendOnce { data, .. } = cmd else {
        panic!("expected send once command");
    };

    match NearbyPacket::deserialize(&data).unwrap() {
        NearbyPacket::Message(NearbyMessage::ConnectDecline) => {}
        _ => panic!("expected wrapped ConnectDecline packet"),
    }
}

#[tokio::test]
async fn handle_nearby_request_decline_sends_decline_and_returns_ok() {
    let transport = MockNearbyTransport::new();
    let env = TestEnv::new();
    let db = make_db(&env, "decline");
    let (event_tx, _event_rx) = mpsc::channel(8);
    let swarm = fake_swarm(PeerId::random(), mpsc::channel(16).0);

    let (decision_tx, decision_rx) = oneshot::channel::<bool>();
    decision_tx.send(false).unwrap();

    handle_nearby_request("peer-z", &transport, decision_rx, db, &event_tx, &swarm)
        .await
        .unwrap();

    let sent = transport.sent.lock().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "peer-z");
    assert!(matches!(sent[0].1, NearbyMessage::ConnectDecline));
}

#[tokio::test]
async fn handle_nearby_request_closed_decision_channel_returns_ok() {
    let transport = MockNearbyTransport::new();
    let env = TestEnv::new();
    let db = make_db(&env, "decision_closed");
    let (event_tx, _event_rx) = mpsc::channel(8);
    let swarm = fake_swarm(PeerId::random(), mpsc::channel(16).0);

    let (decision_tx, decision_rx) = oneshot::channel::<bool>();
    drop(decision_tx);

    handle_nearby_request("peer-z", &transport, decision_rx, db, &event_tx, &swarm)
        .await
        .unwrap();

    let sent = transport.sent.lock().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "peer-z");
    assert!(matches!(sent[0].1, NearbyMessage::ConnectDecline));
}

type Handshakes = Arc<Mutex<HashMap<String, mpsc::Sender<NearbyMessage>>>>;

struct LinkedTransport {
    own_peer: String,
    own_handshakes: Handshakes,
    their_handshakes: Handshakes,
}

#[async_trait::async_trait]
impl NearbyTransport for LinkedTransport {
    async fn start(&self, _beacon: NearbyBeacon) {}

    async fn stop(&self) {}

    async fn send(&self, _peer_id: &str, msg: NearbyMessage) -> crate::Result<()> {
        if let Some(tx) = self.their_handshakes.lock().await.get(&self.own_peer) {
            let _ = tx.send(msg).await;
        }
        Ok(())
    }

    async fn register_handshake(&self, peer_id: &str) -> mpsc::Receiver<NearbyMessage> {
        let (tx, rx) = mpsc::channel(8);
        let mut handshakes = self.own_handshakes.lock().await;
        handshakes.insert(peer_id.to_string(), tx);
        rx
    }

    async fn unregister_handshake(&self, peer_id: &str) {
        self.own_handshakes.lock().await.remove(peer_id);
    }
}

struct Device {
    db: SharedDatabase,
    peer: String,
    swarm: SwarmHandle,
    handshakes: Handshakes,
    event_tx: mpsc::Sender<AppEvent>,
    _event_rx: mpsc::Receiver<AppEvent>,
}

impl Device {
    fn new(env: &TestEnv, name: &str) -> Self {
        let mut db = Database::open(&env.db_path(name), [0u8; 32]).unwrap();
        generate_identity_keypair(&mut db).unwrap();
        generate_dilithium_keypair(&mut db).unwrap();

        let peer_id = PeerId::random();
        let (cmd_tx, mut cmd_rx) = mpsc::channel(16);
        tokio::spawn(async move {
            while let Some(cmd) = cmd_rx.recv().await {
                if let SwarmCommand::GetListenAddresses { reply_tx } = cmd {
                    let _ = reply_tx.send(vec![]);
                }
            }
        });
        let (event_tx, _event_rx) = mpsc::channel(16);

        Self {
            db: SharedDatabase::from_db(db),
            peer: peer_id.to_base58(),
            swarm: fake_swarm(peer_id, cmd_tx),
            handshakes: Handshakes::default(),
            event_tx,
            _event_rx,
        }
    }

    fn link_to(&self, other: &Device) -> LinkedTransport {
        LinkedTransport {
            own_peer: self.peer.clone(),
            own_handshakes: self.handshakes.clone(),
            their_handshakes: other.handshakes.clone(),
        }
    }

    async fn connect_to(&self, other: &Device) -> crate::Result<()> {
        nearby_connect(
            &other.peer,
            "Blue Owl",
            &self.link_to(other),
            self.db.clone(),
            &self.event_tx,
            &self.swarm,
        )
        .await
    }

    async fn accept_from(&self, other: &Device) -> crate::Result<()> {
        let (decision_tx, decision_rx) = oneshot::channel();
        decision_tx.send(true).unwrap();
        handle_nearby_request(
            &other.peer,
            &self.link_to(other),
            decision_rx,
            self.db.clone(),
            &self.event_tx,
            &self.swarm,
        )
        .await
    }

    fn keys(&self) -> PairingKeys {
        PairingKeys::local(&self.db).unwrap()
    }

    async fn bundle(&self) -> Vec<u8> {
        PreKeyBundleData::build_pre_key_bundle(self.db.clone())
            .await
            .unwrap()
            .serialize()
            .unwrap()
    }

    async fn offer(&self) -> NearbyOffer {
        NearbyOffer {
            bundle: self.bundle().await,
            dilithium_pub: self.keys().dilithium,
            relay_addresses: vec![],
        }
    }

    fn assert_has_only(&self, other: &Device) {
        let contacts = Contact::load_all(&self.db).unwrap();
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].peer_id, other.peer);
        assert_eq!(contacts[0].identity_pub_key, other.keys().identity);
        assert_eq!(contacts[0].dilithium_pub_key, other.keys().dilithium);
    }

    fn assert_added_nobody(&self) {
        assert!(Contact::load_all(&self.db).unwrap().is_empty());
        assert!(self.db.raw_readall(TABLE_SESSIONS).unwrap().is_empty());
    }
}

#[tokio::test]
async fn nearby_pairing_saves_both_sides() {
    let env = TestEnv::new();
    let alice = Device::new(&env, "nearby_alice");
    let bob = Device::new(&env, "nearby_bob");

    let (asked, accepted) = tokio::join!(alice.connect_to(&bob), bob.accept_from(&alice));
    asked.unwrap();
    accepted.unwrap();

    alice.assert_has_only(&bob);
    bob.assert_has_only(&alice);
}

#[tokio::test]
async fn nearby_reply_with_someone_elses_keys_is_refused() {
    let env = TestEnv::new();
    let alice = Device::new(&env, "nearby_reply_alice");
    let carol = Device::new(&env, "nearby_reply_carol");
    let mallory = Device::new(&env, "nearby_reply_mallory");

    let link = mallory.link_to(&alice);
    let mut from_alice = link.register_handshake(&alice.peer).await;
    let forge = async {
        let Some(NearbyMessage::ConnectAccept(offer)) = from_alice.recv().await else {
            panic!("expected an offer");
        };
        let ephemeral = KeyPair::generate(&mut OsRng.unwrap_err());
        let reply = NearbyReply {
            bundle: carol.bundle().await,
            dilithium_pub: carol.keys().dilithium,
            relay_addresses: vec![],
            mailbox_kem_ct: vec![],
            mailbox_ephemeral_pub: ephemeral.public_key.serialize().to_vec(),
        };
        let proof = PairingStatement {
            step: PairingStep::NearbyReply,
            signer_peer_id: &mallory.peer,
            signer: &carol.keys(),
            other: &alice.keys(),
            transcript: pairing_transcript(&(&offer, &reply)).unwrap(),
        }
        .sign(&mallory.db)
        .unwrap();
        link.send(&alice.peer, NearbyMessage::BundleReply { reply, proof })
            .await
            .unwrap();
    };

    let (accepted, ()) = tokio::join!(alice.accept_from(&mallory), forge);
    assert!(matches!(accepted, Err(KursalError::UnprovenPeer)));
    alice.assert_added_nobody();
}

#[tokio::test]
async fn nearby_acceptance_for_someone_elses_keys_is_refused() {
    let env = TestEnv::new();
    let alice = Device::new(&env, "nearby_ack_alice");
    let carol = Device::new(&env, "nearby_ack_carol");
    let mallory = Device::new(&env, "nearby_ack_mallory");

    let link = mallory.link_to(&alice);
    let mut from_alice = link.register_handshake(&alice.peer).await;
    let forge = async {
        let request = from_alice.recv().await;
        assert!(matches!(
            request,
            Some(NearbyMessage::ConnectRequest { .. })
        ));
        let offer = carol.offer().await;
        link.send(&alice.peer, NearbyMessage::ConnectAccept(offer.clone()))
            .await
            .unwrap();

        let Some(NearbyMessage::BundleReply { reply, .. }) = from_alice.recv().await else {
            panic!("expected a reply");
        };
        let proof = PairingStatement {
            step: PairingStep::NearbyAcceptance,
            signer_peer_id: &mallory.peer,
            signer: &carol.keys(),
            other: &alice.keys(),
            transcript: pairing_transcript(&(&offer, &reply)).unwrap(),
        }
        .sign(&mallory.db)
        .unwrap();
        link.send(&alice.peer, NearbyMessage::BundleAck(proof))
            .await
            .unwrap();
    };

    let (asked, ()) = tokio::join!(alice.connect_to(&mallory), forge);
    assert!(matches!(asked, Err(KursalError::UnprovenPeer)));
    alice.assert_added_nobody();
}

#[tokio::test]
async fn nearby_accept_from_an_older_version_asks_for_an_update() {
    let env = TestEnv::new();
    let alice = Device::new(&env, "nearby_old_alice");
    let bob = Device::new(&env, "nearby_old_bob");

    let link = bob.link_to(&alice);
    let mut from_alice = link.register_handshake(&alice.peer).await;
    let old_accept = async {
        from_alice.recv().await.unwrap();
        let old_format = bincode::serialize(&(2u32, bob.offer().await)).unwrap();
        let accept = NearbyMessage::deserialize(&old_format).unwrap();
        link.send(&alice.peer, accept).await.unwrap();
    };

    let (asked, ()) = tokio::join!(alice.connect_to(&bob), old_accept);
    assert!(matches!(asked, Err(KursalError::OutdatedPeer)));
    alice.assert_added_nobody();
}
