use crate::{
    core_event::handle_core_event,
    dirs,
    error::{CommandError, install_panic_hook},
    old_data, outgoing_sweep, update,
};
use kursal_core::{
    Result,
    api::{AppEvent, CoreCommand, state::AppState},
    apiserver::CoreEventEmitter,
    errors::{StartupErrorCode, panic_text},
    identity::{
        self,
        keychain::{self, KeychainConfig},
    },
    network::{NetworkManager, dispatch_events},
    storage::{SharedDatabase, api_server_config, api_server_password, should_reset_full_app},
    sync::LockExt,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::remove_dir_all,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, async_runtime::block_on};
use tokio::sync::{Mutex, broadcast, mpsc};

const LOCK_RETRIES: u32 = 10;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StartupState {
    Starting,
    Ready,
    Failed {
        code: StartupErrorCode,
        detail: String,
    },
}

impl StartupState {
    fn failed(code: StartupErrorCode, reason: &str) -> Self {
        let detail = format!(
            "{reason}\nKursal {}, {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );

        Self::Failed { code, detail }
    }
}

pub struct Startup {
    database_id: Option<String>,
    unsafe_write_key_to_file: bool,
    state: StdMutex<StartupState>,
    planned_folder: StdMutex<Option<PathBuf>>,
    logging_enabled: AtomicBool,
}

impl Startup {
    pub fn new(database_id: Option<String>, unsafe_write_key_to_file: bool) -> Self {
        Self {
            database_id,
            unsafe_write_key_to_file,
            state: StdMutex::new(StartupState::Starting),
            planned_folder: StdMutex::new(None),
            logging_enabled: AtomicBool::new(false),
        }
    }

    pub fn state(&self) -> StartupState {
        self.state.lock_recover().clone()
    }

    pub fn set(&self, state: StartupState) {
        *self.state.lock_recover() = state;
    }

    pub fn claim(&self, allowed: impl Fn(StartupErrorCode) -> bool) -> Option<StartupState> {
        let mut state = self.state.lock_recover();
        match &*state {
            StartupState::Failed { code, .. } if allowed(*code) => {
                Some(std::mem::replace(&mut *state, StartupState::Starting))
            }
            _ => None,
        }
    }

    fn profile_file(&self, extension: &str) -> String {
        format!(
            "{}.{extension}",
            self.database_id.as_deref().unwrap_or("kursal")
        )
    }

    fn keychain_config(&self) -> KeychainConfig {
        KeychainConfig {
            storage_id: self
                .database_id
                .clone()
                .unwrap_or_else(|| "master".to_string()),
            unsafe_write_key_to_file: self.unsafe_write_key_to_file,
        }
    }

    fn enable_logging(&self, logs_dir: &Path) {
        if self.logging_enabled.load(Ordering::Relaxed) {
            return;
        }

        let path = logs_dir.join(self.profile_file("log"));
        let level = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string());
        if let Err(err) = kursal_core::logging::init_logging(&level, Some(&path.to_string_lossy()))
        {
            eprintln!("Could not write logs to {}: {err}", path.display());
            return;
        }
        self.logging_enabled.store(true, Ordering::Relaxed);
        log::info!("Logging enabled, writing to {}", path.display());

        let _ = install_panic_hook();
        log::info!("Panic hook installed");
    }
}

pub fn can_start_over(code: StartupErrorCode) -> bool {
    matches!(
        code,
        StartupErrorCode::WrongKey
            | StartupErrorCode::MissingKey
            | StartupErrorCode::DatabaseDamaged
    )
}

pub fn begin(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = match catch_unwind(AssertUnwindSafe(|| attempt(&app))) {
            Ok(Ok(())) => StartupState::Ready,
            Ok(Err(err)) => StartupState::failed(err.startup_code(), &err.to_string()),
            Err(panic) => StartupState::failed(StartupErrorCode::Other, &panic_text(&*panic)),
        };

        match &state {
            StartupState::Failed { code, detail } => {
                log::error!("Startup failed ({code:?}): {detail}");
            }
            _ => log::info!("Startup finished"),
        }
        publish(&app, state);
    });
}

fn publish(app: &AppHandle, state: StartupState) {
    app.state::<Startup>().set(state.clone());
    app.emit("startup_state", state).ok();
}

fn attempt(app: &AppHandle) -> Result<()> {
    let startup = app.state::<Startup>();

    dirs::init_dirs(app)?;
    startup.enable_logging(dirs::logs_dir()?);
    let app_data_dir = dirs::app_data_dir()?;
    log::info!("Directories initialized");

    #[cfg(target_os = "android")]
    init_rustls_platform_verifier()?;
    #[cfg(target_os = "ios")]
    dirs::exclude_from_backup(app_data_dir);

    let keychain_config = startup.keychain_config();
    if !keychain_config.unsafe_write_key_to_file {
        keychain::init_keychain()?;
        log::info!("Keychain initialized");
    }

    let db_path = app_data_dir.join(startup.profile_file("db"));
    log::info!(
        "About to init identity (db_path={}, storage_id={})",
        db_path.display(),
        keychain_config.storage_id
    );
    let db = open_account(&db_path, &keychain_config, app_data_dir)?;
    log::info!("Identity init succeeded");

    if should_reset_full_app(&db) {
        drop(db);
        wipe_and_restart(app);
    }

    let (network, event_rx, bt_event_rx, chunk_rx) = block_on(NetworkManager::new(&db))?;

    let (core_cmd_tx, core_cmd_rx) = mpsc::channel::<CoreCommand>(32);
    let (app_event_tx, mut app_event_rx) = mpsc::channel::<AppEvent>(16);
    kursal_core::call::native::init(core_cmd_tx.clone(), app_event_tx.clone());
    let network = Arc::new(Mutex::new(network));
    let pending_nearby = Arc::new(Mutex::new(HashMap::new()));

    app.manage(AppState {
        db: db.clone(),
        network: network.clone(),
        app_event_tx: app_event_tx.clone(),
        core_cmd_tx: core_cmd_tx.clone(),
        pending_nearby: pending_nearby.clone(),
        db_path,
        keychain_config,
    });

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    restore_background_mode(app, &db);

    let sweep_db = db.clone();
    tauri::async_runtime::spawn(async move {
        outgoing_sweep::sweep(sweep_db, app_data_dir).await;
    });

    tauri::async_runtime::spawn(NetworkManager::spawn_address_announcer(
        db.clone(),
        core_cmd_tx.clone(),
    ));

    tauri::async_runtime::spawn(NetworkManager::spawn_rotation_scheduler(
        db.clone(),
        core_cmd_tx.clone(),
    ));

    let dispatch_db = db.clone();
    let dispatch_network = network.clone();
    std::thread::spawn(move || {
        let local = tokio::task::LocalSet::new();

        block_on(local.run_until(dispatch_events(
            event_rx,
            bt_event_rx,
            core_cmd_rx,
            chunk_rx,
            dispatch_db,
            dispatch_network,
            app_event_tx,
            app_data_dir,
        )));
    });

    let (api_server_tx, _) = broadcast::channel::<CoreEventEmitter>(64);

    let handle = app.clone();
    let events_api_tx = api_server_tx.clone();
    let events_pending_nearby = pending_nearby.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = app_event_rx.recv().await {
            handle_core_event(event, &handle, &events_api_tx, &events_pending_nearby).await;
        }
    });

    update::spawn_daily(app.clone(), db.clone());

    // spawn local API server if enabled
    tauri::async_runtime::spawn(async move {
        log::info!("Starting API server...");

        let api_config = api_server_config(&db);
        let api_token = api_server_password(&db);

        if let Ok(api_config) = api_config
            && api_config.enabled
            && let Ok(api_token) = api_token
        {
            if let Err(err) = kursal_core::apiserver::run_server(
                api_token,
                api_config,
                core_cmd_tx,
                db,
                network,
                pending_nearby,
                api_server_tx,
                app_data_dir.clone(),
            )
            .await
            {
                log::error!("Error while running API server: {err}");
            }
        } else {
            log::info!(
                "API server could not start because of an invalid auth_token setting. Please re-generate the token."
            );
        }
    });

    Ok(())
}

fn open_account(
    db_path: &Path,
    keychain_config: &KeychainConfig,
    app_data_dir: &Path,
) -> Result<SharedDatabase> {
    let mut retries = 0;
    loop {
        match block_on(identity::init(db_path, keychain_config, app_data_dir)) {
            Err(err)
                if err.startup_code() == StartupErrorCode::DatabaseInUse
                    && retries < LOCK_RETRIES =>
            {
                retries += 1;
                std::thread::sleep(LOCK_RETRY_DELAY);
            }
            opened => return opened,
        }
    }
}

fn wipe_and_restart(app: &AppHandle) -> ! {
    for dir in [dirs::cache_dir(), dirs::logs_dir(), dirs::app_data_dir()]
        .into_iter()
        .flatten()
    {
        let _ = remove_dir_all(dir);
    }

    let handle = app.clone();
    let _ = app.run_on_main_thread(move || handle.restart());
    loop {
        std::thread::park();
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn restore_background_mode(app: &AppHandle, db: &SharedDatabase) {
    use crate::background::{BackgroundState, build_tray};

    let enabled = kursal_core::storage::get_background_mode(db);
    app.state::<BackgroundState>()
        .background_enabled
        .store(enabled, Ordering::Relaxed);

    if enabled {
        let _ = build_tray(app);
    }
}

#[cfg(target_os = "android")]
fn init_rustls_platform_verifier() -> Result<()> {
    let context = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };

    vm.attach_current_thread(|env| -> std::result::Result<(), jni::errors::Error> {
        let context =
            unsafe { jni::objects::JObject::from_raw(env, context.context() as jni::sys::jobject) };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
    .map_err(|err| {
        kursal_core::KursalError::Network(format!("could not set up the TLS verifier: {err}"))
    })
}

#[tauri::command]
pub async fn startup_state(startup: State<'_, Startup>) -> crate::error::Result<StartupState> {
    Ok(startup.state())
}

#[tauri::command]
pub async fn retry_startup(
    app: AppHandle,
    startup: State<'_, Startup>,
) -> crate::error::Result<()> {
    if startup.claim(|_| true).is_some() {
        app.emit("startup_state", StartupState::Starting).ok();
        begin(&app);
    }

    Ok(())
}

#[tauri::command]
pub async fn start_over_folder(startup: State<'_, Startup>) -> crate::error::Result<String> {
    let folder = old_data::free_folder(dirs::app_data_dir()?);
    let path = folder.to_string_lossy().into_owned();
    *startup.planned_folder.lock_recover() = Some(folder);

    Ok(path)
}

#[tauri::command]
pub async fn start_over(app: AppHandle, startup: State<'_, Startup>) -> crate::error::Result<()> {
    let app_data_dir = dirs::app_data_dir()?;
    let Some(failure) = startup.claim(can_start_over) else {
        return Err(CommandError::new(
            "start_over_refused",
            "starting over isn't possible in this state",
        ));
    };

    let folder = startup
        .planned_folder
        .lock_recover()
        .take()
        .filter(|folder| folder.symlink_metadata().is_err())
        .unwrap_or_else(|| old_data::free_folder(app_data_dir));
    let db_name = startup.profile_file("db");
    let is_default_profile = startup.database_id.is_none();
    if let Err(err) = old_data::set_aside(app_data_dir, &db_name, is_default_profile, &folder) {
        log::error!(
            "Could not set the old data aside in {}: {err}",
            folder.display()
        );
        startup.set(failure);
        return Err(CommandError::new("start_over_failed", err.to_string()));
    }

    log::warn!("Set the old data aside in {}", folder.display());
    begin(&app);

    Ok(())
}
