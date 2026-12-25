use crate::MapKursalResult;
use crate::{KursalError, Result};
use keyring_core::{CredentialPersistence, Entry, set_default_store};
use rand::{TryRngCore, rngs::OsRng};
use std::{collections::HashMap, path::Path};
use zeroize::Zeroizing;

pub struct KeychainConfig {
    pub storage_id: String,
    pub unsafe_write_key_to_file: bool,
}

const MASTER_SECRET_LEN: usize = 32;

pub fn init_keychain() -> Result<()> {
    open_store().map_err(keychain_error)?;
    warn_if_not_persistent();

    Ok(())
}

fn open_store() -> keyring_core::Result<()> {
    let config = &HashMap::new();

    #[cfg(target_os = "android")]
    {
        use android_native_keyring_store::Store;
        set_default_store(Store::new_with_configuration(config)?);
    }

    #[cfg(target_os = "macos")]
    {
        use apple_native_keyring_store::keychain::Store; // TODO: maybe change to protected
        set_default_store(Store::new_with_configuration(config)?);
    }

    #[cfg(target_os = "ios")]
    {
        use apple_native_keyring_store::protected::Store;
        set_default_store(Store::new_with_configuration(config)?);
    }

    #[cfg(target_os = "windows")]
    {
        use windows_native_keyring_store::Store;
        set_default_store(Store::new_with_configuration(config)?);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
    {
        use dbus_secret_service_keyring_store::Store;
        set_default_store(Store::new_with_configuration(config)?);
    }

    Ok(())
}

fn keychain_error(err: keyring_core::Error) -> KursalError {
    use keyring_core::Error;

    match err {
        Error::BadEncoding(_) | Error::BadDataFormat(..) | Error::BadStoreFormat(_) => {
            KursalError::Storage(err.to_string())
        }
        _ => KursalError::KeychainUnavailable(err.to_string()),
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
pub fn unlock_hidden_keys() -> Result<bool> {
    use dbus_secret_service::{EncryptionType, Error, SecretService};

    let unlock = || {
        let service = SecretService::connect(EncryptionType::Plain)?;
        let collection = match service.get_default_collection() {
            Ok(collection) => collection,
            Err(Error::NoResult) => return Ok(false),
            Err(err) => return Err(err),
        };

        if !collection.is_locked()? {
            return Ok(false);
        }
        collection.unlock()?;

        Ok(true)
    };

    unlock().ok_kursal(KursalError::KeychainUnavailable)
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd")))]
pub fn unlock_hidden_keys() -> Result<bool> {
    Ok(false)
}

fn warn_if_not_persistent() {
    let Some(store) = keyring_core::get_default_store() else {
        return;
    };

    if !matches!(store.persistence(), CredentialPersistence::UntilDelete) {
        log::error!(
            "keychain: store does not persist across reboots, the master secret will be lost: {}",
            store.vendor()
        );
    }
}

pub fn get_entry(config: &KeychainConfig) -> Result<Option<Entry>> {
    if config.unsafe_write_key_to_file {
        Ok(None)
    } else {
        keyring_core::Entry::new("kursal", &config.storage_id)
            .map(Some)
            .map_err(keychain_error)
    }
}

pub fn store_master_secret(
    secret: &[u8],
    config: &KeychainConfig,
    entry: &Option<Entry>,
    app_data_dir: &Path,
) -> Result<()> {
    log::info!("keychain: Storing new master secret");
    if secret.len() != MASTER_SECRET_LEN {
        return Err(KursalError::Crypto(format!(
            "Master secret must be exactly {MASTER_SECRET_LEN} bytes"
        )));
    }

    let hex_secret = Zeroizing::new(hex::encode(secret));

    if config.unsafe_write_key_to_file {
        log::warn!(
            "UNSAFE! Writing master secret to a file is DANGEROUS and should be used with care! Like for debugging purposes!"
        );
        let path = app_data_dir.join(format!("{}.key", config.storage_id));
        std::fs::write(path, hex_secret.as_bytes()).ok_kursal(KursalError::Storage)?;
    } else {
        let entry_ref = entry
            .as_ref()
            .ok_or_else(|| KursalError::Storage("Missing keychain entry".to_string()))?;

        // Guard: refuse to overwrite an existing entry
        match entry_ref.get_secret() {
            Ok(_) => {
                return Err(KursalError::Storage(
                    "Refusing to overwrite existing master secret in keychain".to_string(),
                ));
            }
            Err(keyring_core::Error::NoEntry) => {} // expected
            Err(err) => return Err(keychain_error(err)),
        }

        entry_ref
            .set_secret(hex_secret.as_bytes())
            .map_err(keychain_error)?;
    }

    Ok(())
}

pub fn load_master_secret(
    config: &KeychainConfig,
    entry: &Option<Entry>,
    app_data_dir: &Path,
) -> Result<Option<Vec<u8>>> {
    log::info!("keychain: Loading master secret");
    let raw_secret = if config.unsafe_write_key_to_file {
        log::warn!(
            "UNSAFE! Reading master secret to a file is DANGEROUS and should be used with care! Like for debugging purposes!"
        );
        let path = app_data_dir.join(format!("{}.key", config.storage_id));
        match std::fs::read(path) {
            Ok(secret) => Some(secret),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(err) => return Err(KursalError::KeychainUnavailable(err.to_string())),
        }
    } else {
        let entry_ref = entry
            .as_ref()
            .ok_or_else(|| KursalError::Storage("Missing keychain entry".to_string()))?;

        match entry_ref.get_secret() {
            Ok(secret) => Some(secret),
            Err(keyring_core::Error::NoEntry) => None,
            Err(err) => return Err(keychain_error(err)),
        }
    };

    if let Some(secret) = raw_secret.map(Zeroizing::new) {
        let decoded = hex::decode(secret.as_slice()).map_err(|_| {
            KursalError::Crypto("Stored master secret is not valid hex".to_string())
        })?;

        if decoded.len() != MASTER_SECRET_LEN {
            return Err(KursalError::Crypto(format!(
                "Stored master secret has wrong length: expected {} bytes, got {}",
                MASTER_SECRET_LEN,
                decoded.len()
            )));
        }

        return Ok(Some(decoded));
    }

    Ok(None)
}

pub fn generate_master_secret() -> Result<[u8; 32]> {
    let mut result = [0u8; 32];

    let mut rng = OsRng;
    rng.try_fill_bytes(&mut result)
        .ok_kursal(KursalError::Crypto)?;

    Ok(result)
}
