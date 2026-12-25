use kursal_core::MapKursalResult;
use kursal_core::{KursalError, Result};
use std::{path::PathBuf, sync::OnceLock};
use tauri::Manager;

pub static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
pub static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
pub static LOGS_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_dirs(app: &tauri::AppHandle) -> Result<()> {
    let path = app.path();

    init_dir(&LOGS_DIR, path.app_log_dir())?;
    init_dir(&APP_DATA_DIR, path.app_data_dir())?;
    init_dir(&CACHE_DIR, path.app_cache_dir())
}

fn init_dir(slot: &OnceLock<PathBuf>, dir: tauri::Result<PathBuf>) -> Result<()> {
    let dir = dir.ok_kursal(KursalError::Storage)?;
    std::fs::create_dir_all(&dir)?;
    let _ = slot.set(dir);

    Ok(())
}

#[cfg(target_os = "ios")]
pub fn exclude_from_backup(dir: &std::path::Path) {
    use objc2_foundation::{NSNumber, NSURL, NSURLIsExcludedFromBackupKey};

    let Some(url) = NSURL::from_directory_path(dir) else {
        log::error!("Could not exclude {} from backups: bad path", dir.display());
        return;
    };
    let excluded = NSNumber::numberWithBool(true);
    let result =
        unsafe { url.setResourceValue_forKey_error(Some(&excluded), NSURLIsExcludedFromBackupKey) };

    match result {
        Ok(()) => log::info!("App data is excluded from backups"),
        Err(err) => log::error!("Could not exclude {} from backups: {err}", dir.display()),
    }
}

pub fn app_data_dir() -> Result<&'static PathBuf> {
    APP_DATA_DIR.get().ok_or(KursalError::Storage(
        "APP_DATA_DIR not initialized".to_string(),
    ))
}

pub fn cache_dir() -> Result<&'static PathBuf> {
    CACHE_DIR.get().ok_or(KursalError::Storage(
        "CACHE_DIR not initialized".to_string(),
    ))
}

pub fn logs_dir() -> Result<&'static PathBuf> {
    LOGS_DIR
        .get()
        .ok_or(KursalError::Storage("LOGS_DIR not initialized".to_string()))
}
