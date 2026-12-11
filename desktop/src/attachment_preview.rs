//! Temporary files for opening a received attachment with the system's
//! default application. The webview never supplies a path: names come from the
//! core's sanitized attachment name and the directory is owned by the host.
//!
//! Previews live under the app data directory (next to the database) rather
//! than the OS temp directory so "open containing folder" is meaningful and
//! the files survive until they are explicitly cleaned up. Old previews are
//! pruned whenever a new one is prepared, keeping the directory bounded.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use mailx_core::{AppError, ErrorCode};

use crate::attachment_save::write_unique_in_dir;

const PREVIEW_DIRECTORY: &str = "previews";
const PREVIEW_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn storage_error() -> AppError {
    AppError::new(ErrorCode::StorageUnavailable)
}

/// The host-owned directory preview files are written into.
pub(crate) fn preview_directory(data_dir: &Path) -> PathBuf {
    data_dir.join(PREVIEW_DIRECTORY)
}

/// Removes preview files older than [`PREVIEW_MAX_AGE`]. Only regular files
/// directly inside the preview directory are touched; anything else (nested
/// directories, symlinks) is left alone. Failures are ignored: pruning is a
/// best-effort housekeeping step and must never block opening an attachment.
fn prune_old_previews(directory: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_file() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if now.duration_since(modified).unwrap_or(Duration::ZERO) > PREVIEW_MAX_AGE {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Writes the attachment bytes to a unique file inside `data_dir/previews`
/// and returns its path. Existing files are never overwritten; collisions get
/// a numeric suffix via [`write_unique_in_dir`].
pub(crate) fn prepare_preview(
    data_dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, AppError> {
    let directory = preview_directory(data_dir);
    fs::create_dir_all(&directory).map_err(|_| storage_error())?;
    prune_old_previews(&directory, SystemTime::now());
    write_unique_in_dir(&directory, file_name, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_directory_is_inside_the_app_data_directory() {
        let data = Path::new("C:\\Users\\tester\\AppData\\Roaming\\MailX");
        assert_eq!(preview_directory(data), data.join("previews"));
    }

    #[test]
    fn prepare_writes_a_unique_file() {
        let root = std::env::temp_dir().join(format!(
            "mailx-preview-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();

        let first = prepare_preview(&data, "report.pdf", b"first bytes").unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"first bytes");
        assert!(first.starts_with(preview_directory(&data)));

        let second = prepare_preview(&data, "report.pdf", b"second bytes").unwrap();
        assert_ne!(first, second, "collisions get a numeric suffix");
        assert_eq!(fs::read(&second).unwrap(), b"second bytes");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn prepare_rejects_a_file_name_that_escapes_the_directory() {
        let root = std::env::temp_dir().join(format!(
            "mailx-preview-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        assert!(prepare_preview(&data, "../outside.pdf", b"bytes").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn pruning_keeps_recent_files_and_ignores_directories() {
        let root = std::env::temp_dir().join(format!(
            "mailx-preview-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&root).unwrap();
        let recent = root.join("recent.pdf");
        fs::write(&recent, b"new").unwrap();
        fs::create_dir(root.join("nested")).unwrap();
        prune_old_previews(&root, SystemTime::now());
        assert!(recent.exists());
        assert!(root.join("nested").is_dir());
        fs::remove_dir_all(&root).unwrap();
    }
}
