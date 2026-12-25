use crate::MapKursalResult;
use crate::errors::panic_text;
use crate::{
    KursalError, Result,
    identity::{
        generators::{generate_dilithium_keypair, generate_identity_keypair},
        keychain::{
            KeychainConfig, generate_master_secret, get_entry, load_master_secret,
            store_master_secret, unlock_hidden_keys,
        },
    },
    storage::{Database, SharedDatabase, TABLE_IDENTITY_KEYS, TABLE_SETTINGS, derive_db_key},
};
use libp2p::{PeerId, identity::PublicKey};
use libsignal_protocol::IdentityKeyStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

pub mod generators;
pub mod keychain;

const PEER_BINDING_DOMAIN: &[u8] = b"kursal/peer-binding/1";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UserId(pub [u8; 32]);
impl UserId {
    pub async fn local_user_id(db: SharedDatabase) -> Result<UserId> {
        let keypair = db
            .get_identity_key_pair()
            .await
            .ok_kursal(KursalError::Crypto)?;

        let serialized = keypair.public_key().serialize();
        let hash: [u8; 32] = Sha256::digest(&serialized).into();

        Ok(UserId(hash))
    }
}

pub async fn init(
    db_path: &Path,
    keychain_config: &KeychainConfig,
    app_data_dir: &Path,
) -> Result<SharedDatabase> {
    let master_key = load_or_create_master_key(db_path, keychain_config, app_data_dir)?;

    let mut db_enc = derive_db_key(&master_key)?;
    let opened = catch_unwind(AssertUnwindSafe(|| open_database(db_path, db_enc)));
    db_enc.zeroize();
    let db =
        opened.unwrap_or_else(|panic| Err(KursalError::DatabaseDamaged(panic_text(&*panic))))?;

    crate::storage::avatars::init(app_data_dir)?;
    // see note above the function
    // crate::storage::avatars::prune_unreferenced(&db)?;

    Ok(SharedDatabase::from_db(db))
}

fn open_database(db_path: &Path, key: [u8; 32]) -> Result<Database> {
    let mut db = Database::open(db_path, key)?;
    verify_db_key(&db)?;
    ensure_identity(&mut db)?;

    Ok(db)
}

fn verify_db_key(db: &Database) -> Result<()> {
    const DB_CHECK_KEY: &str = "db_check";
    const DB_CHECK_VALUE: &[u8] = b"kursal-db-v1";

    match db.raw_read(TABLE_SETTINGS, DB_CHECK_KEY) {
        Ok(Some(value)) if value == DB_CHECK_VALUE => Ok(()),
        Ok(Some(_)) | Err(KursalError::Crypto(_)) => Err(KursalError::KeyMismatch),
        Ok(None) => {
            db.raw_write(TABLE_SETTINGS, DB_CHECK_KEY, DB_CHECK_VALUE)?;
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn load_or_create_master_key(
    db_path: &Path,
    keychain_config: &KeychainConfig,
    app_data_dir: &Path,
) -> Result<Zeroizing<Vec<u8>>> {
    let entry = get_entry(keychain_config)?;

    let mut stored = load_master_secret(keychain_config, &entry, app_data_dir)?;
    if stored.is_none() && entry.is_some() && unlock_hidden_keys()? {
        stored = load_master_secret(keychain_config, &entry, app_data_dir)?;
    }
    if let Some(master_key) = stored {
        return Ok(Zeroizing::new(master_key));
    }

    if db_path.try_exists()? {
        return Err(KursalError::KeyMissing);
    }

    let mut generated = generate_master_secret()?;
    store_master_secret(&generated, keychain_config, &entry, app_data_dir)?;

    let key = Zeroizing::new(generated.to_vec());
    generated.zeroize();

    Ok(key)
}

fn ensure_identity(db: &mut Database) -> Result<()> {
    let has_identity = db
        .raw_read(TABLE_IDENTITY_KEYS, "local_identity")?
        .is_some()
        && db.raw_read(TABLE_SETTINGS, "registration_id")?.is_some();
    if !has_identity {
        generate_identity_keypair(db)?;
    }

    let has_dilithium = db.raw_read(TABLE_SETTINGS, "dilithium_public")?.is_some()
        && db.raw_read(TABLE_SETTINGS, "dilithium_secret")?.is_some();
    if !has_dilithium {
        generate_dilithium_keypair(db)?;
    }

    Ok(())
}

pub fn init_transport(db: &Database) -> Result<TransportIdentity> {
    db.raw_delete(TABLE_SETTINGS, "transport_identity_next")?;
    match TransportIdentity::load(db)? {
        Some(id) => Ok(id),
        None => {
            let id = TransportIdentity::generate();
            id.save(db)?;
            Ok(id)
        }
    }
}

pub struct TransportIdentity {
    pub keypair: libp2p::identity::Keypair,
    pub peer_id: PeerId,
}

impl TransportIdentity {
    pub fn generate() -> Self {
        let keypair = libp2p::identity::Keypair::generate_ed25519();
        let peer_id = PeerId::from_public_key(&keypair.public());

        Self { keypair, peer_id }
    }

    fn save_under(&self, db: &Database, key: &str) -> Result<()> {
        let serialized = zeroize::Zeroizing::new(
            self.keypair
                .to_protobuf_encoding()
                .ok_kursal(KursalError::Crypto)?,
        );

        db.raw_write(TABLE_SETTINGS, key, &serialized)?;

        Ok(())
    }

    pub fn save(&self, db: &Database) -> Result<()> {
        self.save_under(db, "transport_identity")
    }

    pub fn save_next(&self, db: &Database) -> Result<()> {
        self.save_under(db, "transport_identity_next")
    }

    fn load_under(db: &Database, key: &str) -> Result<Option<Self>> {
        let fetched = db.raw_read(TABLE_SETTINGS, key)?;

        match fetched {
            Some(b) => {
                let b = zeroize::Zeroizing::new(b);
                let keypair = libp2p::identity::Keypair::from_protobuf_encoding(&b)
                    .ok_kursal(KursalError::Crypto)?;
                let peer_id = PeerId::from_public_key(&keypair.public());

                Ok(Some(Self { keypair, peer_id }))
            }
            None => Ok(None),
        }
    }

    pub fn load(db: &Database) -> Result<Option<Self>> {
        TransportIdentity::load_under(db, "transport_identity")
    }

    pub fn load_next(db: &Database) -> Result<Option<Self>> {
        TransportIdentity::load_under(db, "transport_identity_next")
    }

    pub fn promote_next(db: &Database, expected: &PeerId) -> Result<Self> {
        let next = TransportIdentity::load_next(db)?
            .filter(|next| &next.peer_id == expected)
            .ok_or_else(|| KursalError::Identity("Rotation identity missing".to_string()))?;
        next.save(db)?;
        db.raw_delete(TABLE_SETTINGS, "transport_identity_next")?;
        Ok(next)
    }

    pub fn peer_binding(&self, owner: &UserId) -> Result<Vec<u8>> {
        self.keypair
            .sign(&peer_binding_payload(owner, &self.peer_id))
            .ok_kursal(KursalError::Crypto)
    }
}

fn peer_binding_payload(owner: &UserId, peer_id: &PeerId) -> Vec<u8> {
    [PEER_BINDING_DOMAIN, &owner.0[..], &peer_id.to_bytes()[..]].concat()
}

pub fn verify_peer_binding(owner: &UserId, peer_id: &str, proof: &[u8]) -> bool {
    let Ok(peer_id) = peer_id.parse::<PeerId>() else {
        return false;
    };
    let multihash = peer_id.as_ref();
    if multihash.code() != 0 {
        return false;
    }

    PublicKey::try_decode_protobuf(multihash.digest())
        .is_ok_and(|key| key.verify(&peer_binding_payload(owner, &peer_id), proof))
}

pub fn security_code(
    local_identity_pub: &[u8],
    local_dilithium_pub: &[u8],
    remote_identity_pub: &[u8],
    remote_dilithium_pub: &[u8],
) -> String {
    let mut id = [local_identity_pub, remote_identity_pub];
    id.sort();
    let id = id.concat();

    let mut dili = [local_dilithium_pub, remote_dilithium_pub];
    dili.sort();
    let dili = dili.concat();

    let both = [id, dili].concat();
    let hash: [u8; 32] = Sha256::digest(both).into();

    hash.as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            let chunk = u32::from_be_bytes(*c);
            format!("{:04}", chunk % 10000)
        })
        .collect::<Vec<_>>()
        .join(" ")
}
