use crate::MapKursalResult;
use crate::{
    KursalError, Result,
    crypto::{
        PreKeyBundleData,
        dilithium::{dilithium_sign, dilithium_verify},
    },
    storage::{
        Database, get_dilithium_pub, get_dilithium_secret, get_local_identity,
        get_local_identity_pub,
    },
};
use libsignal_protocol::PublicKey;
use rand::{TryRngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const PAIRING_DOMAIN: &str = "kursal/pairing/1";

#[derive(Serialize, Deserialize, Clone)]
pub struct PairingProof {
    pub identity_signature: Vec<u8>,
    pub dilithium_signature: Vec<u8>,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum PairingStep {
    CodeReply = 1,
    CodeAcceptance = 2,
    NearbyReply = 3,
    NearbyAcceptance = 4,
}

pub struct PairingKeys {
    pub identity: Vec<u8>,
    pub dilithium: Vec<u8>,
}

impl PairingKeys {
    pub fn local(db: &Database) -> Result<Self> {
        Ok(Self {
            identity: get_local_identity_pub(db)?,
            dilithium: get_dilithium_pub(db)?,
        })
    }

    pub fn remote(bundle: &PreKeyBundleData, dilithium_pub_key: &[u8]) -> Self {
        Self {
            identity: bundle.identity_key.public_key().serialize().to_vec(),
            dilithium: dilithium_pub_key.to_vec(),
        }
    }
}

pub struct PairingStatement<'a> {
    pub step: PairingStep,
    pub signer_peer_id: &'a str,
    pub signer: &'a PairingKeys,
    pub other: &'a PairingKeys,
    pub transcript: [u8; 32],
}

impl PairingStatement<'_> {
    fn serialize(&self) -> Result<Vec<u8>> {
        bincode::serialize(&(
            PAIRING_DOMAIN,
            self.step as u8,
            self.signer_peer_id,
            &self.signer.identity,
            &self.signer.dilithium,
            &self.other.identity,
            &self.other.dilithium,
            self.transcript,
        ))
        .map_err(Into::into)
    }

    pub fn sign(&self, db: &Database) -> Result<PairingProof> {
        let statement = self.serialize()?;
        let identity_signature = get_local_identity(db)?
            .private_key()
            .calculate_signature(&statement, &mut OsRng.unwrap_err())
            .ok_kursal(KursalError::Crypto)?;
        let dilithium_signature = dilithium_sign(get_dilithium_secret(db)?.to_vec(), &statement)?;

        Ok(PairingProof {
            identity_signature: identity_signature.into_vec(),
            dilithium_signature,
        })
    }

    pub fn is_proven_by(&self, proof: &PairingProof) -> bool {
        let Ok(statement) = self.serialize() else {
            return false;
        };
        let Ok(identity) = PublicKey::deserialize(&self.signer.identity) else {
            return false;
        };

        identity.verify_signature(&statement, &proof.identity_signature)
            && dilithium_verify(
                &self.signer.dilithium,
                &statement,
                &proof.dilithium_signature,
            )
            .unwrap_or(false)
    }
}

pub fn pairing_transcript(messages: &impl Serialize) -> Result<[u8; 32]> {
    Ok(Sha256::digest(bincode::serialize(messages)?).into())
}
