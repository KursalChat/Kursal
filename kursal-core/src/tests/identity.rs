use crate::{
    KursalError,
    errors::StartupErrorCode,
    identity::{
        UserId, init,
        keychain::{KeychainConfig, load_master_secret},
        security_code,
    },
    tests::TestEnv,
};
use keyring_core::{Entry, Error, mock};
use libsignal_protocol::IdentityKeyStore;

// Call identity::init twice on the same DB, assert keys are identical (idempotent)
#[tokio::test]
async fn identity_init_idempotent() {
    let env = TestEnv::new();
    let path = env.db_path("identity_init_idempotent");

    let db1 = init(&path, &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let keypair1 = db1.get_identity_key_pair().await.unwrap();
    drop(db1);

    let db2 = init(&path, &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    let keypair2 = db2.get_identity_key_pair().await.unwrap();

    assert_eq!(keypair1.serialize(), keypair2.serialize());
}

// Call local_user_id twice on the same DB, assert same result (stable)
#[tokio::test]
async fn identity_user_id_stable() {
    let env = TestEnv::new();
    let path = env.db_path("identity_user_id_stable");

    let db = init(&path, &env.keychain_config(), env.data_dir())
        .await
        .unwrap();

    let id1 = UserId::local_user_id(db.clone()).await.unwrap();
    let id2 = UserId::local_user_id(db.clone()).await.unwrap();

    assert_eq!(id1.0, id2.0);
}

#[test]
fn an_unavailable_keychain_is_not_a_missing_key() {
    let env = TestEnv::new();
    let config = KeychainConfig {
        storage_id: "test".to_string(),
        unsafe_write_key_to_file: false,
    };
    let store = mock::Store::new().unwrap();
    let entry = Some(Entry::new_in_store(&(store as _), "kursal", "test").unwrap());
    let load = || load_master_secret(&config, &entry, env.data_dir());

    assert!(load().unwrap().is_none());

    for err in [
        Error::NoStorageAccess("locked".into()),
        Error::PlatformFailure("refused".into()),
        Error::NoDefaultStore,
    ] {
        let mock = entry.as_ref().unwrap().as_any();
        mock.downcast_ref::<mock::Cred>().unwrap().set_error(err);
        assert!(matches!(load(), Err(KursalError::KeychainUnavailable(_))));
    }
}

#[tokio::test]
async fn startup_errors_have_their_own_codes() {
    let env = TestEnv::new();
    let path = env.db_path("startup");
    let key = env.data_dir().join("test.key");
    let start = async || {
        init(&path, &env.keychain_config(), env.data_dir())
            .await
            .map(drop)
            .map_err(|err| err.startup_code())
    };

    let db = init(&path, &env.keychain_config(), env.data_dir())
        .await
        .unwrap();
    assert_eq!(start().await, Err(StartupErrorCode::DatabaseInUse));
    drop(db);

    let secret = std::fs::read(&key).unwrap();
    std::fs::remove_file(&key).unwrap();
    assert_eq!(start().await, Err(StartupErrorCode::MissingKey));

    std::fs::create_dir(&key).unwrap();
    assert_eq!(start().await, Err(StartupErrorCode::KeychainUnavailable));
    std::fs::remove_dir(&key).unwrap();

    std::fs::write(&key, hex::encode([7u8; 32])).unwrap();
    assert_eq!(start().await, Err(StartupErrorCode::WrongKey));

    std::fs::write(&key, secret).unwrap();
    assert_eq!(start().await, Ok(()));

    std::fs::write(&path, vec![0x5a; 4096]).unwrap();
    assert_eq!(start().await, Err(StartupErrorCode::DatabaseDamaged));
}

// security_code is symmetric regardless of which side calls it
#[test]
fn security_code_symmetric() {
    let a_id = b"alice_identity_public_key_bytes_";
    let a_dil = b"alice_dilithium_public_key_bytes";
    let b_id = b"bob_identity_public_key_bytes___";
    let b_dil = b"bob_dilithium_public_key_bytes__";

    let code_from_alice = security_code(a_id, a_dil, b_id, b_dil);
    let code_from_bob = security_code(b_id, b_dil, a_id, a_dil);

    assert_eq!(code_from_alice, code_from_bob);
}
