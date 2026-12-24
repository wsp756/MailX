//! Keeps MailX data inside the install folder on Windows when the installer
//! created a writable data directory beside the executable.
//!
//! The NSIS post-install hook writes `<install>/MailX Data/.portable-data` when
//! the chosen folder is writable by the current user. At startup we redirect
//! Tauri's app directories (data, local data, cache, config, logs and the
//! WebView2 user data folder) to that directory, and move the core's
//! `%APPDATA%/MailX` store into it on the first launch so existing mail is kept.
//! Installations in read-only folders such as `Program Files` have no marker and
//! transparently fall back to the user's AppData directory.
use std::path::{Path, PathBuf};

use tauri::utils::config::AppDirectoriesOverride;

pub(crate) const DATA_FOLDER_NAME: &str = "MailX Data";
pub(crate) const MARKER_NAME: &str = ".portable-data";
const MIGRATION_MARKER: &str = ".migrated-from-appdata";
const DATABASE_NAME: &str = "mailx.sqlite3";

/// Resolves `<exe_dir>/MailX Data` when it is marked and writable by this user.
pub(crate) fn install_data_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let root = exe_dir.join(DATA_FOLDER_NAME);
    if is_writable_install_root(exe_dir, &root) {
        Some(root)
    } else {
        None
    }
}

fn is_writable_install_root(exe_dir: &Path, root: &Path) -> bool {
    if !root.join(MARKER_NAME).exists() && !exe_dir.join(MARKER_NAME).exists() {
        return false;
    }
    if std::fs::create_dir_all(root).is_err() {
        return false;
    }
    let probe = root.join(".write-probe");
    match std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Redirects every Tauri-managed directory into the install folder before the
/// app is built, so WebView storage and all app caches follow the installation.
pub(crate) fn configure_directories(context: &mut tauri::Context) -> Option<PathBuf> {
    let root = install_data_root()?;
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Root(root.clone()));
    Some(root)
}

/// The pre-portable data directory used by earlier versions on Windows.
pub(crate) fn legacy_appdata_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")?;
        if appdata.is_empty() {
            return None;
        }
        Some(PathBuf::from(appdata).join(crate::storage_location::DATA_DIR_NAME))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Moves the legacy AppData store into the install folder on the first launch.
/// Returns the directory that should be used; on any failure the legacy store is
/// left intact and still used so no mail is lost.
pub(crate) fn prepare_data_dir(data_dir: &Path, legacy_dir: &Path) -> PathBuf {
    if data_dir.join(DATABASE_NAME).exists() || !legacy_dir.join(DATABASE_NAME).exists() {
        return data_dir.to_path_buf();
    }
    match move_directory(legacy_dir, data_dir) {
        Ok(()) => {
            let _ = std::fs::write(data_dir.join(MIGRATION_MARKER), b"1");
            data_dir.to_path_buf()
        }
        Err(_) => legacy_dir.to_path_buf(),
    }
}

fn move_directory(from: &Path, to: &Path) -> std::io::Result<()> {
    // Same-volume move is instantaneous and leaves no duplicate copy behind.
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Cross-volume: stage a complete copy first, swap it in, then remove the
    // legacy directory only after the copy succeeded.
    let staging = to.with_file_name(format!(
        "{}.staging",
        to.file_name().unwrap_or_default().to_string_lossy()
    ));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    copy_tree(from, &staging)?;
    if let Err(error) = std::fs::rename(&staging, to) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    let _ = std::fs::remove_dir_all(from);
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            copy_tree(&source, &target)?;
        } else {
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mailx-portable-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_marker_is_not_writable() {
        let base = temp_dir("missing-marker");
        let root = base.join(DATA_FOLDER_NAME);
        assert!(!is_writable_install_root(&base, &root));
        assert!(!root.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_marked_writable_root_is_accepted() {
        let base = temp_dir("writable");
        let root = base.join(DATA_FOLDER_NAME);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(MARKER_NAME), b"").unwrap();
        assert!(is_writable_install_root(&base, &root));
        assert!(!root.join(".write-probe").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn legacy_data_is_moved_once_and_kept_when_target_exists() {
        let base = temp_dir("migrate");
        let legacy = base.join("legacy");
        let target = base.join("new");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join(DATABASE_NAME), b"mail").unwrap();
        std::fs::create_dir_all(legacy.join("blobs")).unwrap();
        std::fs::write(legacy.join("blobs/one"), b"blob").unwrap();

        assert_eq!(prepare_data_dir(&target, &legacy), target);
        assert_eq!(std::fs::read(target.join(DATABASE_NAME)).unwrap(), b"mail");
        assert_eq!(std::fs::read(target.join("blobs/one")).unwrap(), b"blob");
        assert!(target.join(MIGRATION_MARKER).exists());
        assert!(!legacy.exists());

        // A second call never overwrites the target.
        std::fs::write(target.join(DATABASE_NAME), b"updated").unwrap();
        assert_eq!(prepare_data_dir(&target, &legacy), target);
        assert_eq!(
            std::fs::read(target.join(DATABASE_NAME)).unwrap(),
            b"updated"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
