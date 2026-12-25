use redb::{CommitError, DatabaseError, StorageError, TableError, TransactionError};
use serde::Serialize;
use std::any::Any;
use std::io::ErrorKind;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, KursalError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupErrorCode {
    WrongKey,
    MissingKey,
    KeychainUnavailable,
    DatabaseInUse,
    DatabaseDamaged,
    DiskFull,
    NoPermission,
    Other,
}

#[derive(Error, Debug)]
pub enum KursalError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("identity error: {0}")]
    Identity(String),
    #[error("master key does not match this database")]
    KeyMismatch,
    #[error("the master key for this database is missing")]
    KeyMissing,
    #[error("keychain unavailable: {0}")]
    KeychainUnavailable(String),
    #[error("database damaged: {0}")]
    DatabaseDamaged(String),
    #[error("not enough free space: {needed} bytes needed, {available} available")]
    InsufficientSpace { needed: u64, available: u64 },
    #[error("cannot strip metadata from this image")]
    UnstrippableImage,
    #[error("file offer not found")]
    FileOfferNotFound,
    #[error("not connected to the network")]
    NotConnected,
    #[error("the device that answered could not prove who it is")]
    UnprovenPeer,
    #[error("the other person needs to update Kursal")]
    OutdatedPeer,

    // Typed external sources: just use `?`
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    DbTransaction(#[from] redb::TransactionError),
    #[error("database error: {0}")]
    DbTable(#[from] redb::TableError),
    #[error("database error: {0}")]
    DbStorage(#[from] redb::StorageError),
    #[error("database error: {0}")]
    DbCommit(#[from] redb::CommitError),
    #[error("database error: {0}")]
    DbOpen(#[from] redb::DatabaseError),
    #[error("encoding error: {0}")]
    Encoding(#[from] bincode::Error),
    #[error("signal protocol error: {0}")]
    Signal(#[from] libsignal_protocol::SignalProtocolError),
    #[error("invalid address: {0}")]
    Address(#[from] libp2p::multiaddr::Error),
    #[error("invalid hex: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("{0}")]
    Misc(#[from] anyhow::Error),
}

impl KursalError {
    fn storage_error(&self) -> Option<&StorageError> {
        match self {
            KursalError::DbStorage(err)
            | KursalError::DbTransaction(TransactionError::Storage(err))
            | KursalError::DbTable(TableError::Storage(err))
            | KursalError::DbCommit(CommitError::Storage(err))
            | KursalError::DbOpen(DatabaseError::Storage(err)) => Some(err),
            _ => None,
        }
    }

    fn io_kind(&self) -> Option<ErrorKind> {
        match (self, self.storage_error()) {
            (KursalError::Io(err), _) | (_, Some(StorageError::Io(err))) => Some(err.kind()),
            _ => None,
        }
    }

    fn is_disk_full(&self) -> bool {
        matches!(
            self.io_kind(),
            Some(ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
        )
    }

    pub(crate) fn stops_saving(&self) -> bool {
        self.is_disk_full() || matches!(self.storage_error(), Some(StorageError::PreviousIo))
    }

    pub fn startup_code(&self) -> StartupErrorCode {
        match self {
            KursalError::KeyMismatch => StartupErrorCode::WrongKey,
            KursalError::KeyMissing => StartupErrorCode::MissingKey,
            KursalError::KeychainUnavailable(_) => StartupErrorCode::KeychainUnavailable,
            KursalError::DbOpen(
                DatabaseError::DatabaseAlreadyOpen | DatabaseError::LockProtocolMismatch,
            ) => StartupErrorCode::DatabaseInUse,
            KursalError::DatabaseDamaged(_)
            | KursalError::DbOpen(
                DatabaseError::RepairAborted | DatabaseError::UpgradeRequired(_),
            ) => StartupErrorCode::DatabaseDamaged,
            _ if matches!(self.storage_error(), Some(StorageError::Corrupted(_))) => {
                StartupErrorCode::DatabaseDamaged
            }
            _ if self.is_disk_full() => StartupErrorCode::DiskFull,
            _ => match self.io_kind() {
                Some(ErrorKind::InvalidData | ErrorKind::UnexpectedEof) => {
                    StartupErrorCode::DatabaseDamaged
                }
                Some(ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => {
                    StartupErrorCode::NoPermission
                }
                _ => StartupErrorCode::Other,
            },
        }
    }
}

pub fn panic_text(payload: &(dyn Any + Send)) -> String {
    let text = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic");

    text.lines().next().unwrap_or_default().to_string()
}

pub trait MapKursalResult<T> {
    fn ok_kursal(self, variant: impl Fn(String) -> KursalError) -> Result<T>;
}

impl<T, E: std::fmt::Display> MapKursalResult<T> for std::result::Result<T, E> {
    fn ok_kursal(self, variant: impl Fn(String) -> KursalError) -> Result<T> {
        self.map_err(|e| variant(e.to_string()))
    }
}

impl From<KursalError> for String {
    fn from(val: KursalError) -> String {
        val.to_string()
    }
}
