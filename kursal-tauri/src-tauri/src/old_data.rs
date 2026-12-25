use chrono::Local;
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

const ACCOUNT_FOLDERS: [&str; 3] = ["incoming", "outgoing", "avatars"];

pub fn free_folder(app_data_dir: &Path) -> PathBuf {
    let name = format!("old-data-{}", Local::now().format("%Y-%m-%d"));
    let mut folder = app_data_dir.join(&name);
    let mut number = 2;
    while folder.symlink_metadata().is_ok() {
        folder = app_data_dir.join(format!("{name}-{number}"));
        number += 1;
    }

    folder
}

pub fn set_aside(
    app_data_dir: &Path,
    db_name: &str,
    is_default_profile: bool,
    folder: &Path,
) -> io::Result<()> {
    let names = account_items(app_data_dir, db_name, is_default_profile)?;
    fs::create_dir(folder)?;

    for (index, name) in names.iter().enumerate() {
        if let Err(err) = fs::rename(app_data_dir.join(name), folder.join(name)) {
            put_back(app_data_dir, folder, &names[..index]);
            return Err(err);
        }
    }

    Ok(())
}

fn account_items<'a>(
    app_data_dir: &Path,
    db_name: &'a str,
    is_default_profile: bool,
) -> io::Result<Vec<&'a str>> {
    let mut names = Vec::new();
    if is_default_profile && !has_other_profiles(app_data_dir, db_name)? {
        names.extend(ACCOUNT_FOLDERS);
    }
    names.push(db_name);

    let mut found = Vec::new();
    for name in names {
        if app_data_dir.join(name).try_exists()? {
            found.push(name);
        }
    }

    Ok(found)
}

fn has_other_profiles(app_data_dir: &Path, db_name: &str) -> io::Result<bool> {
    for entry in app_data_dir.read_dir()? {
        let path = entry?.path();
        if path.extension() == Some(OsStr::new("db")) && path.file_name() != Some(db_name.as_ref())
        {
            return Ok(true);
        }
    }

    Ok(false)
}

fn put_back(app_data_dir: &Path, folder: &Path, names: &[&str]) {
    for name in names.iter().rev() {
        if let Err(err) = fs::rename(folder.join(name), app_data_dir.join(name)) {
            log::error!(
                "Could not move {name} back from {}: {err}",
                folder.display()
            );
        }
    }
    if let Err(err) = fs::remove_dir(folder) {
        log::error!("Could not remove {}: {err}", folder.display());
    }
}
