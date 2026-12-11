use crate::error::CommandError;
use serde::Serialize;

pub use imp::{set_installed, status};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CliLinkState {
    Unsupported,
    NotInstalled,
    Installed,
}

#[derive(Serialize)]
pub struct CliInstallStatus {
    state: CliLinkState,
    path: Option<String>,
}

const UNSUPPORTED: CliInstallStatus = CliInstallStatus {
    state: CliLinkState::Unsupported,
    path: None,
};

fn unsupported_error() -> CommandError {
    CommandError::new("cli_unsupported", "CLI install is unavailable")
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod imp {
    use super::{CliInstallStatus, CliLinkState, UNSUPPORTED, unsupported_error};
    use crate::error::{CommandError, Result};
    use std::{env, fs, io, os::unix::fs::symlink, path::PathBuf};

    struct Install {
        target: PathBuf,
        link: PathBuf,
    }

    fn app_executable() -> io::Result<PathBuf> {
        #[cfg(target_os = "linux")]
        if let Some(appimage) = env::var_os("APPIMAGE") {
            return fs::canonicalize(appimage);
        }
        fs::canonicalize(env::current_exe()?)
    }

    fn sandboxed(target: &std::path::Path) -> bool {
        if cfg!(target_os = "linux") {
            env::var_os("FLATPAK_ID").is_some() || env::var_os("SNAP").is_some()
        } else {
            target
                .components()
                .any(|part| part.as_os_str() == "AppTranslocation")
        }
    }

    fn locate() -> io::Result<Option<Install>> {
        let Some(home) = env::var_os("HOME").filter(|home| !home.is_empty()) else {
            return Ok(None);
        };
        let target = app_executable()?;
        if sandboxed(&target) {
            return Ok(None);
        }

        Ok(Some(Install {
            target,
            link: PathBuf::from(home)
                .join(".local")
                .join("bin")
                .join("kursal"),
        }))
    }

    fn classify(install: &Install) -> io::Result<CliLinkState> {
        match fs::canonicalize(&install.link) {
            Ok(resolved) if resolved == install.target => Ok(CliLinkState::Installed),
            Ok(_) => Ok(CliLinkState::NotInstalled),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(CliLinkState::NotInstalled),
            Err(error) => Err(error),
        }
    }

    fn create_link(install: &Install) -> io::Result<()> {
        let dir = install.link.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;

        let staging = dir.join(".kursal.installing");
        match fs::remove_file(&staging) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        symlink(&install.target, &staging)?;
        fs::rename(&staging, &install.link).inspect_err(|_| {
            let _ = fs::remove_file(&staging);
        })
    }

    fn io_error(error: io::Error) -> CommandError {
        CommandError::new("io", error.to_string())
    }

    fn describe(install: &Install) -> Result<CliInstallStatus> {
        Ok(CliInstallStatus {
            state: classify(install).map_err(io_error)?,
            path: Some(install.link.to_string_lossy().into_owned()),
        })
    }

    pub fn status() -> Result<CliInstallStatus> {
        match locate().map_err(io_error)? {
            Some(install) => describe(&install),
            None => Ok(UNSUPPORTED),
        }
    }

    pub fn set_installed(installed: bool) -> Result<CliInstallStatus> {
        let install = locate().map_err(io_error)?.ok_or_else(unsupported_error)?;

        match (installed, classify(&install).map_err(io_error)?) {
            (true, CliLinkState::NotInstalled) => create_link(&install).map_err(io_error)?,
            (false, CliLinkState::Installed) => fs::remove_file(&install.link).map_err(io_error)?,
            _ => {}
        }

        describe(&install)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    use super::{CliInstallStatus, UNSUPPORTED, unsupported_error};
    use crate::error::Result;

    pub fn status() -> Result<CliInstallStatus> {
        Ok(UNSUPPORTED)
    }

    pub fn set_installed(_installed: bool) -> Result<CliInstallStatus> {
        Err(unsupported_error())
    }
}
