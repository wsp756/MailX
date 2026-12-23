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
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::attachment_save::write_unique_in_dir;
use crate::window_access::ATTACHMENT_PREVIEW_LABEL;

/// Sent to the mounted preview view so switching attachments does not reload
/// the whole frontend bundle (and re-parse heavy document viewer modules).
pub(crate) const PREVIEW_REQUEST_EVENT: &str = "mailx:attachment-preview-request";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewRequestPayload<'a> {
    email_id: &'a str,
    attachment_id: &'a str,
    filename: &'a str,
    size: u64,
}

const PREVIEW_DIRECTORY: &str = "previews";
const PREVIEW_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const WINDOW_WIDTH: f64 = 1280.0;
const WINDOW_HEIGHT: f64 = 860.0;
const MIN_WIDTH: f64 = 720.0;
const MIN_HEIGHT: f64 = 520.0;

fn storage_error() -> AppError {
    AppError::new(ErrorCode::StorageUnavailable)
}

fn window_error() -> AppError {
    AppError::new(ErrorCode::Internal)
}

/// The preview page stays inside the bundled app; only this query identifies
/// which received attachment the standalone window should read.
fn preview_window_url(email_id: &str, attachment_id: &str, filename: &str, size: u64) -> String {
    let mut url = tauri::Url::parse("tauri://localhost/index.html")
        .expect("the bundled app URL is a constant");
    url.query_pairs_mut()
        .append_pair("attachmentPreview", "1")
        .append_pair("emailId", email_id)
        .append_pair("attachmentId", attachment_id)
        .append_pair("filename", filename)
        .append_pair("size", &size.to_string());
    format!("index.html?{}", url.query().unwrap_or_default())
}

/// Opens the attachment viewer, reusing one native window for every preview.
/// Navigation keeps the webview alive; closing it destroys the only instance.
pub(crate) fn open_preview_window<R: tauri::Runtime>(
    app: &AppHandle<R>,
    email_id: &str,
    attachment_id: &str,
    filename: &str,
    size: u64,
) -> Result<(), AppError> {
    if email_id.is_empty() || attachment_id.is_empty() {
        return Err(AppError::validation("request"));
    }
    let relative_url = preview_window_url(email_id, attachment_id, filename, size);
    let query = relative_url
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or("");
    let title = if filename.trim().is_empty() {
        "附件预览"
    } else {
        filename
    };

    if let Some(existing) = app.get_webview_window(ATTACHMENT_PREVIEW_LABEL) {
        let _ = existing.set_title(title);
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        let payload = PreviewRequestPayload {
            email_id,
            attachment_id,
            filename,
            size,
        };
        if app
            .emit_to(
                EventTarget::webview_window(ATTACHMENT_PREVIEW_LABEL),
                PREVIEW_REQUEST_EVENT,
                payload,
            )
            .is_ok()
        {
            return Ok(());
        }
        // Only fall back to a full navigation if the event channel is gone.
        let mut target = existing.url().map_err(|_| window_error())?;
        target.set_query(Some(query));
        return existing.navigate(target).map_err(|_| window_error());
    }

    let window = WebviewWindowBuilder::new(
        app,
        ATTACHMENT_PREVIEW_LABEL,
        WebviewUrl::App(relative_url.into()),
    )
    .title(title)
    .inner_size(WINDOW_WIDTH, WINDOW_HEIGHT)
    .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
    .center()
    .resizable(true)
    .decorations(true)
    .build()
    .map_err(|_| window_error())?;
    window.set_focus().map_err(|_| window_error())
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

    #[test]
    fn preview_window_url_stays_in_the_app_and_encodes_the_request() {
        let url = preview_window_url("email-1", "att-2", "季度 报告.pdf", 123);
        assert!(url.starts_with("index.html?attachmentPreview=1&"));
        assert!(url.contains("emailId=email-1"));
        assert!(url.contains("attachmentId=att-2"));
        assert!(url.contains("filename=%E5%AD%A3%E5%BA%A6+%E6%8A%A5%E5%91%8A.pdf"));
        assert!(url.contains("size=123"));
    }

    #[test]
    fn opening_a_second_attachment_updates_the_existing_window_in_place() {
        let app = tauri::test::mock_app();
        open_preview_window(app.handle(), "email-1", "att-1", "one.pdf", 10).unwrap();
        open_preview_window(app.handle(), "email-2", "att-2", "two.pdf", 20).unwrap();

        let windows = app.webview_windows();
        assert_eq!(windows.len(), 1, "the preview webview is reused");
        let window = windows.get(ATTACHMENT_PREVIEW_LABEL).unwrap();
        let query = window.url().unwrap().query().unwrap_or_default().to_owned();
        assert!(query.contains("emailId=email-1"), "{query}");
        assert!(
            !query.contains("emailId=email-2"),
            "switching attachments must not reload the page: {query}"
        );
    }

    #[test]
    fn preview_request_payload_uses_camel_case() {
        let payload = PreviewRequestPayload {
            email_id: "email-1",
            attachment_id: "att-2",
            filename: "two.pdf",
            size: 20,
        };
        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(json["emailId"], "email-1");
        assert_eq!(json["attachmentId"], "att-2");
        assert_eq!(json["filename"], "two.pdf");
        assert_eq!(json["size"], 20);
    }
}
