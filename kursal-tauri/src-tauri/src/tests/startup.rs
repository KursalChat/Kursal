use crate::startup::{Startup, StartupState, can_start_over};
use kursal_core::errors::StartupErrorCode;

fn failed(code: StartupErrorCode) -> StartupState {
    StartupState::Failed {
        code,
        detail: String::new(),
    }
}

#[test]
fn starting_over_is_refused_unless_the_data_cannot_be_opened() {
    let startup = Startup::new(None, false);

    for state in [
        StartupState::Starting,
        StartupState::Ready,
        failed(StartupErrorCode::KeychainUnavailable),
        failed(StartupErrorCode::DatabaseInUse),
        failed(StartupErrorCode::DiskFull),
        failed(StartupErrorCode::NoPermission),
        failed(StartupErrorCode::Other),
    ] {
        startup.set(state.clone());
        assert_eq!(startup.claim(can_start_over), None);
        assert_eq!(startup.state(), state);
    }

    for code in [
        StartupErrorCode::WrongKey,
        StartupErrorCode::MissingKey,
        StartupErrorCode::DatabaseDamaged,
    ] {
        startup.set(failed(code));
        assert_eq!(startup.claim(can_start_over), Some(failed(code)));
        assert_eq!(startup.state(), StartupState::Starting);
    }
}
