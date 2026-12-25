use crate::MapKursalResult;
use crate::{
    KursalError, Result,
    api::AppEvent,
    contacts::Contact,
    crypto::{
        DEVICE_ID, PreKeyBundleData, mailbox_kem_decapsulate, mailbox_kem_encapsulate,
        session_initiate,
    },
    first_contact::{
        already_a_contact, claim_new_contact, drop_half_open_session, make_username,
        proof::{PairingKeys, PairingProof, PairingStatement, PairingStep, pairing_transcript},
    },
    identity::UserId,
    messaging::offline::new_offline_state,
    network::swarm::{SwarmCommand, SwarmHandle, get_listen_addrs},
    storage::{SharedDatabase, get_timestamp_secs},
};
use libsignal_protocol::{
    KeyPair, KyberPreKeyId, KyberPreKeyStore, PreKeyStore, ProtocolAddress, PublicKey,
};
use rand::{Rng, TryRngCore, distr::Uniform, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use utoipa::ToSchema;
use zeroize::Zeroizing;

#[cfg(feature = "ble")]
pub mod bluetooth;
pub mod mdns;

#[cfg(not(feature = "ble"))]
pub mod bluetooth {
    use super::{BtEvent, NearbyBeacon, NearbyMessage, NearbyTransport};
    use crate::{KursalError, Result, network::swarm::SwarmCommand};
    use std::{collections::HashMap, sync::Arc};
    use tokio::sync::{Mutex, mpsc};

    pub struct BTTransport {
        pub cmd_tx: mpsc::Sender<SwarmCommand>,
        pub my_beacon: Arc<Mutex<Option<NearbyBeacon>>>,
        pub pending_handshakes: Arc<Mutex<HashMap<String, mpsc::Sender<NearbyMessage>>>>,
        pub bt_event_tx: mpsc::Sender<BtEvent>,
    }

    impl BTTransport {
        pub fn new(
            cmd_tx: mpsc::Sender<SwarmCommand>,
            my_beacon: Arc<Mutex<Option<NearbyBeacon>>>,
            bt_event_tx: mpsc::Sender<BtEvent>,
            _keypair: libp2p::identity::Keypair,
        ) -> Self {
            Self {
                cmd_tx,
                my_beacon,
                pending_handshakes: Arc::new(Mutex::new(HashMap::new())),
                bt_event_tx,
            }
        }
    }

    #[async_trait::async_trait]
    impl NearbyTransport for BTTransport {
        async fn start(&self, _beacon: NearbyBeacon) {
            log::info!("[bt] built without ble feature, bluetooth transport disabled");
        }

        async fn stop(&self) {}

        async fn send(&self, _peer_id: &str, _msg: NearbyMessage) -> Result<()> {
            Err(KursalError::Network(
                "bluetooth disabled in this build".to_string(),
            ))
        }

        async fn register_handshake(&self, _peer_id: &str) -> mpsc::Receiver<NearbyMessage> {
            let (tx, rx) = mpsc::channel(1);
            drop(tx);
            rx
        }

        async fn unregister_handshake(&self, _peer_id: &str) {}
    }
}

#[allow(non_camel_case_types)]
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug, ToSchema)]
pub enum NearbyOrigin {
    Bluetooth,
    mDNS,
}

const ANIMALS: &str = include_str!("nearby_animals.txt");
const ADJECTIVES: &str = include_str!("nearby_adjectives.txt");

#[derive(Serialize, Deserialize, Clone)]
pub struct NearbyBeacon {
    pub peer_id: String,
    pub session_name: String,
}

impl NearbyBeacon {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

pub fn generate_session_name() -> Result<String> {
    let mut os_rng = OsRng;
    let mut rng = os_rng.unwrap_mut();

    let animallist: Vec<&str> = ANIMALS.lines().filter(|s| !s.is_empty()).collect();
    let dist_animal = Uniform::new(0, animallist.len()).ok_kursal(KursalError::Crypto)?;

    let adjlist: Vec<&str> = ADJECTIVES.lines().filter(|s| !s.is_empty()).collect();
    let dist_adj = Uniform::new(0, adjlist.len()).ok_kursal(KursalError::Crypto)?;

    let result = format!(
        "{} {}",
        adjlist
            .get(rng.sample(dist_adj))
            .ok_or(KursalError::Crypto(
                "Could not generate a random word".to_string()
            ))?,
        animallist
            .get(rng.sample(dist_animal))
            .ok_or(KursalError::Crypto(
                "Could not generate a random word".to_string()
            ))?,
    );

    Ok(result)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct NearbyOffer {
    pub bundle: Vec<u8>,
    pub dilithium_pub: Vec<u8>,
    pub relay_addresses: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct NearbyReply {
    pub bundle: Vec<u8>,
    pub dilithium_pub: Vec<u8>,
    pub relay_addresses: Vec<String>,
    pub mailbox_kem_ct: Vec<u8>,
    pub mailbox_ephemeral_pub: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub enum NearbyMessage {
    ConnectRequest {
        from_session_name: String,
    },
    ConnectDecline,
    LegacyConnectAccept,
    BundleReply {
        reply: NearbyReply,
        proof: PairingProof,
    },
    BundleAck(PairingProof),
    ConnectAccept(NearbyOffer),
}

impl NearbyMessage {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

#[allow(async_fn_in_trait)] // trust bro
#[async_trait::async_trait]
pub trait NearbyTransport: Send + Sync {
    async fn start(&self, beacon: NearbyBeacon);
    async fn stop(&self);
    async fn send(&self, peer_id: &str, msg: NearbyMessage) -> Result<()>;
    async fn register_handshake(&self, peer_id: &str) -> mpsc::Receiver<NearbyMessage>;
    async fn unregister_handshake(&self, peer_id: &str);
}

#[derive(Serialize, Deserialize)]
pub enum NearbyPacket {
    Beacon(NearbyBeacon),
    BeaconAck(NearbyBeacon),
    Message(NearbyMessage),
}

impl NearbyPacket {
    pub fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(self).map_err(Into::into)
    }
    pub fn deserialize(bytes: &[u8]) -> Result<Self> {
        bincode::deserialize(bytes).map_err(Into::into)
    }
}

pub enum NearbyRouteResult {
    NotNearby,
    HandledInternally,
    IncomingRequest {
        peer_id: String,
        session_name: String,
    },
}

// Events emitted by BTTransport into dispatch_events
pub enum BtEvent {
    Beacon {
        peer_id: String,
        beacon: NearbyBeacon,
    },
    Message {
        from_peer_id: String,
        msg: NearbyMessage,
    },
}

pub async fn handle_nearby_request(
    from_peer_id: &str,
    transport: &dyn NearbyTransport,
    user_decision: oneshot::Receiver<bool>,
    db: SharedDatabase,
    event_tx: &mpsc::Sender<AppEvent>,
    swarm: &SwarmHandle,
) -> Result<()> {
    let cmd_tx = &swarm.cmd_tx;
    let decision = match tokio::time::timeout(Duration::from_secs(300), user_decision).await {
        Ok(Ok(decision)) => decision,
        _ => {
            // timeout or sender dropped
            let _ = transport
                .send(from_peer_id, NearbyMessage::ConnectDecline)
                .await;
            return Ok(());
        }
    };

    if !decision {
        if let Err(err) = transport
            .send(from_peer_id, NearbyMessage::ConnectDecline)
            .await
        {
            log::warn!("[nearby] decline send to {from_peer_id} failed: {err}");
            let _ = event_tx
                .send(AppEvent::BackendSignal {
                    signal: "nearby_decline_send_failed".to_string(),
                    payload: format!("{from_peer_id}: {err}"),
                })
                .await;
        }
        return Ok(());
    }

    let now = get_timestamp_secs()?;

    let mut rx = transport.register_handshake(from_peer_id).await;

    let my_keys = PairingKeys::local(&db)?;

    let my_bundle = PreKeyBundleData::build_pre_key_bundle(db.clone()).await?;
    let mailbox_kem_prekey_id: u32 = my_bundle.kyber_pre_key_id.into();
    let mailbox_dh_prekey_id = my_bundle
        .pre_key_id
        .ok_or_else(|| KursalError::Crypto("Nearby bundle missing one-time prekey".to_string()))?;
    let offer = NearbyOffer {
        bundle: my_bundle.serialize()?,
        dilithium_pub: my_keys.dilithium.clone(),
        relay_addresses: get_listen_addrs(cmd_tx).await?,
    };

    transport
        .send(from_peer_id, NearbyMessage::ConnectAccept(offer.clone()))
        .await?;

    let reply = tokio::time::timeout(Duration::from_secs(30), rx.recv()).await;
    transport.unregister_handshake(from_peer_id).await;

    match reply {
        Ok(Some(NearbyMessage::BundleReply { reply, proof })) => {
            let bundle = PreKeyBundleData::deserialize(&reply.bundle)?;
            let peer_keys = PairingKeys::remote(&bundle, &reply.dilithium_pub);
            let transcript = pairing_transcript(&(&offer, &reply))?;

            let claimed = PairingStatement {
                step: PairingStep::NearbyReply,
                signer_peer_id: from_peer_id,
                signer: &peer_keys,
                other: &my_keys,
                transcript,
            };
            if !claimed.is_proven_by(&proof) {
                return Err(KursalError::UnprovenPeer);
            }
            let ack = PairingStatement {
                step: PairingStep::NearbyAcceptance,
                signer_peer_id: &swarm.peer_id.to_base58(),
                signer: &my_keys,
                other: &peer_keys,
                transcript,
            }
            .sign(&db)?;
            let identity_pub_key = peer_keys.identity;

            let user_id = UserId(Sha256::digest(&identity_pub_key).into());
            let _claim = match claim_new_contact(&db, &user_id, from_peer_id) {
                Ok(claim) => claim,
                Err(err) => {
                    let _ = transport
                        .send(from_peer_id, NearbyMessage::ConnectDecline)
                        .await;
                    return Err(err);
                }
            };
            let address = ProtocolAddress::new(hex::encode(user_id.0), DEVICE_ID);

            session_initiate(db.clone(), bundle, &address).await?;

            let result = async {
                let pq_secret = if reply.mailbox_kem_ct.is_empty() {
                    Zeroizing::new(Vec::new())
                } else {
                    let record = db
                        .get_kyber_pre_key(KyberPreKeyId::from(mailbox_kem_prekey_id))
                        .await
                        .ok_kursal(KursalError::Crypto)?;
                    let secret_key = record.secret_key().ok_kursal(KursalError::Crypto)?;
                    mailbox_kem_decapsulate(&secret_key, &reply.mailbox_kem_ct)?
                };

                if reply.mailbox_ephemeral_pub.is_empty() {
                    return Err(KursalError::Crypto(
                        "Nearby reply missing mailbox ephemeral".to_string(),
                    ));
                }
                let prekey_record = db
                    .get_pre_key(mailbox_dh_prekey_id)
                    .await
                    .ok_kursal(KursalError::Crypto)?;
                let ephemeral_pub = PublicKey::deserialize(&reply.mailbox_ephemeral_pub)
                    .ok_kursal(KursalError::Crypto)?;
                let classical_secret = Zeroizing::new(
                    prekey_record
                        .private_key()
                        .ok_kursal(KursalError::Crypto)?
                        .calculate_agreement(&ephemeral_pub)
                        .ok_kursal(KursalError::Crypto)?,
                );

                let contact = Contact {
                    user_id: user_id.clone(),
                    peer_id: from_peer_id.to_string(),
                    display_name: make_username(from_peer_id),
                    avatar: None,
                    identity_pub_key: identity_pub_key.clone(),
                    dilithium_pub_key: reply.dilithium_pub.clone(),
                    known_addresses: reply.relay_addresses.clone(),
                    verified: false,
                    profile_shared: false,
                    blocked: false,
                    created_at: now,
                    offline: new_offline_state(
                        &db,
                        &identity_pub_key,
                        &classical_secret,
                        &pq_secret,
                    )
                    .await?,
                };

                transport
                    .send(from_peer_id, NearbyMessage::BundleAck(ack))
                    .await?;
                contact.save(&db)?;
                Ok::<_, KursalError>(contact)
            }
            .await;

            let contact = match result {
                Ok(contact) => contact,
                Err(err) => {
                    drop_half_open_session(&db, &address).await;
                    return Err(err);
                }
            };
            let _ =
                crate::api::handle_incoming::mark_terminated(&db, &user_id, false, event_tx).await;

            cmd_tx
                .send(SwarmCommand::ContactAdded {
                    contact: contact.clone(),
                })
                .await
                .ok_kursal(KursalError::Network)?;

            event_tx
                .send(AppEvent::ContactAdded {
                    contact,
                    via_nearby: true,
                })
                .await
                .ok_kursal(KursalError::Network)?;

            Ok(())
        }
        _ => Err(KursalError::Network("No bundle reply received".to_string())),
    }
}

pub async fn nearby_connect(
    peer_id: &str,
    my_session_name: &str,
    transport: &dyn NearbyTransport,
    db: SharedDatabase,
    event_tx: &mpsc::Sender<AppEvent>,
    swarm: &SwarmHandle,
) -> Result<()> {
    let cmd_tx = &swarm.cmd_tx;
    let now = get_timestamp_secs()?;
    let mut rx = transport.register_handshake(peer_id).await;

    transport
        .send(
            peer_id,
            NearbyMessage::ConnectRequest {
                from_session_name: my_session_name.to_string(),
            },
        )
        .await?;

    let reply = tokio::time::timeout(Duration::from_secs(60), rx.recv()).await;
    transport.unregister_handshake(peer_id).await;

    match reply {
        Ok(Some(NearbyMessage::ConnectAccept(offer))) => {
            let bundle = PreKeyBundleData::deserialize(&offer.bundle)?;
            let peer_keys = PairingKeys::remote(&bundle, &offer.dilithium_pub);
            let identity_pub_key = peer_keys.identity.clone();

            let user_id = UserId(Sha256::digest(&identity_pub_key).into());
            let _claim = match claim_new_contact(&db, &user_id, peer_id) {
                Ok(claim) => claim,
                Err(err) => {
                    let _ = transport.send(peer_id, NearbyMessage::ConnectDecline).await;
                    return Err(err);
                }
            };
            let address = ProtocolAddress::new(hex::encode(user_id.0), DEVICE_ID);

            let mailbox_kem_pub = bundle.kyber_pre_key_public.serialize().to_vec();
            let mailbox_opk_pub = bundle.pre_key_public.ok_or_else(|| {
                KursalError::Crypto("Nearby bundle missing one-time prekey".to_string())
            })?;
            session_initiate(db.clone(), bundle, &address).await?;

            let result = async {
                let (pq_secret, mailbox_kem_ct) = mailbox_kem_encapsulate(&mailbox_kem_pub)?;

                let mut key_rng = OsRng.unwrap_err();
                let mailbox_ephemeral = KeyPair::generate(&mut key_rng);
                let classical_secret = Zeroizing::new(
                    mailbox_ephemeral
                        .private_key
                        .calculate_agreement(&mailbox_opk_pub)
                        .ok_kursal(KursalError::Crypto)?,
                );
                let mailbox_ephemeral_pub = mailbox_ephemeral.public_key.serialize().to_vec();

                let our_bundle = PreKeyBundleData::build_pre_key_bundle(db.clone()).await?;
                let our_keys = PairingKeys::local(&db)?;

                let contact = Contact {
                    user_id: user_id.clone(),
                    peer_id: peer_id.to_string(),
                    display_name: make_username(peer_id),
                    avatar: None,
                    identity_pub_key: identity_pub_key.clone(),
                    dilithium_pub_key: offer.dilithium_pub.clone(),
                    known_addresses: offer.relay_addresses.clone(),
                    verified: false,
                    profile_shared: false,
                    blocked: false,
                    created_at: now,
                    offline: new_offline_state(
                        &db,
                        &identity_pub_key,
                        &classical_secret,
                        &pq_secret,
                    )
                    .await?,
                };

                let reply = NearbyReply {
                    bundle: our_bundle.serialize()?,
                    dilithium_pub: our_keys.dilithium.clone(),
                    relay_addresses: get_listen_addrs(cmd_tx).await?,
                    mailbox_kem_ct,
                    mailbox_ephemeral_pub,
                };
                let transcript = pairing_transcript(&(&offer, &reply))?;
                let proof = PairingStatement {
                    step: PairingStep::NearbyReply,
                    signer_peer_id: &swarm.peer_id.to_base58(),
                    signer: &our_keys,
                    other: &peer_keys,
                    transcript,
                }
                .sign(&db)?;

                let mut ack_rx = transport.register_handshake(peer_id).await;
                let bundle_reply = NearbyMessage::BundleReply { reply, proof };
                let ack = match transport.send(peer_id, bundle_reply).await {
                    Ok(()) => tokio::time::timeout(Duration::from_secs(30), ack_rx.recv()).await,
                    Err(err) => {
                        transport.unregister_handshake(peer_id).await;
                        return Err(err);
                    }
                };
                transport.unregister_handshake(peer_id).await;

                let proof = match ack {
                    Ok(Some(NearbyMessage::BundleAck(proof))) => proof,
                    Ok(Some(NearbyMessage::ConnectDecline)) => return Err(already_a_contact()),
                    _ => {
                        return Err(KursalError::Network(
                            "Nearby peer did not confirm the contact".to_string(),
                        ));
                    }
                };
                let acceptance = PairingStatement {
                    step: PairingStep::NearbyAcceptance,
                    signer_peer_id: peer_id,
                    signer: &peer_keys,
                    other: &our_keys,
                    transcript,
                };
                if !acceptance.is_proven_by(&proof) {
                    log::warn!("[nearby] {peer_id} accepted without a valid proof");
                    return Err(KursalError::UnprovenPeer);
                }

                contact.save(&db)?;
                Ok::<_, KursalError>(contact)
            }
            .await;

            let contact = match result {
                Ok(contact) => contact,
                Err(err) => {
                    drop_half_open_session(&db, &address).await;
                    return Err(err);
                }
            };
            let _ =
                crate::api::handle_incoming::mark_terminated(&db, &user_id, false, event_tx).await;

            cmd_tx
                .send(SwarmCommand::ContactAdded {
                    contact: contact.clone(),
                })
                .await
                .ok_kursal(KursalError::Network)?;

            event_tx
                .send(AppEvent::ContactAdded {
                    contact,
                    via_nearby: true,
                })
                .await
                .ok_kursal(KursalError::Network)?;

            Ok(())
        }
        Ok(Some(NearbyMessage::LegacyConnectAccept)) => {
            log::warn!("[nearby] {peer_id} runs an older version");
            Err(KursalError::OutdatedPeer)
        }
        Ok(Some(NearbyMessage::ConnectDecline)) => {
            Err(KursalError::Network(
                "Connection declined by peer".to_string(),
            )) // not sure but i think no one emits this for more privacy
        }
        _ => Err(KursalError::Network("No response received".to_string())),
    }
}
