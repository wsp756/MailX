//! Windows-only in-app new-mail toast window.
//!
//! When the main window is hidden (minimized to tray), the in-app bubble in the
//! page cannot be seen and the native toast uses the system's dark styling.
//! Windows builds therefore show a dedicated, borderless, always-on-top window
//! that reuses the app's own bubble look. Other platforms keep the native path.
//!
//! Untrusted mail text never travels in the URL. The window carries only an
//! opaque token; the payload is resolved in-process by the toast command and
//! is consumed once, so a stale page cannot replay a notice.

use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::{OpenRequest, ToastPayload};
use crate::window_access::url_allowed;

pub(crate) const TOAST_LABEL: &str = "notification-toast";
/// How long a payload stays resolvable, matching the in-app bubble window.
const PAYLOAD_TTL: Duration = Duration::from_secs(5 * 60);
/// Bound how many unresolved tokens a process keeps.
const MAX_PAYLOADS: usize = 64;

#[derive(Default)]
pub(crate) struct ToastTargets(Mutex<VecDeque<(String, Instant, Option<ToastPayload>)>>);

impl ToastTargets {
    fn insert(&self, payload: Option<ToastPayload>) -> String {
        let token = uuid::Uuid::new_v4().to_string();
        let mut targets = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        targets.retain(|(_, at, _)| now.duration_since(*at) < PAYLOAD_TTL);
        while targets.len() >= MAX_PAYLOADS {
            targets.pop_front();
        }
        targets.push_back((token.clone(), now, payload));
        token
    }

    /// Read a token without consuming it, so the page can render first and
    /// still open the same target when clicked.
    fn peek(&self, token: &str) -> Option<ToastPayload> {
        let targets = self.0.lock().unwrap_or_else(|error| error.into_inner());
        targets
            .iter()
            .find(|(known, _, _)| known == token)
            .and_then(|(_, _, payload)| payload.clone())
    }

    /// Consume a token once, when the target is actually used.
    fn take(&self, token: &str) -> Option<ToastPayload> {
        let mut targets = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let index = targets.iter().position(|(known, _, _)| known == token)?;
        targets
            .remove(index)
            .map(|(_, _, payload)| payload)
            .flatten()
    }

    fn forget_account(&self, account_id: &str) {
        let mut targets = self.0.lock().unwrap_or_else(|error| error.into_inner());
        targets.retain(|(_, _, payload)| {
            payload
                .as_ref()
                .is_none_or(|payload| payload.account_id != account_id)
        });
    }
}

pub(crate) fn setup(app: &AppHandle) {
    app.manage(ToastTargets::default());
}

fn toast_url(token: &str) -> String {
    let mut url = tauri::Url::parse("tauri://localhost/index.html").expect("constant app url");
    url.query_pairs_mut()
        .append_pair("notification", "1")
        .append_pair("token", token);
    // A relative URL keeps the bundled `tauri://localhost` origin intact.
    format!("index.html?{}", url.query().unwrap_or_default())
}

/// Show (or refresh) the single toast window. Returns false when it could not
/// be created, so the caller can fall back to the native notification.
pub(crate) fn show(app: &AppHandle, payload: Option<ToastPayload>) -> bool {
    if app.try_state::<ToastTargets>().is_none() {
        return false;
    }
    let token = app.state::<ToastTargets>().insert(payload);
    let url = toast_url(&token);
    if let Some(existing) = app.get_webview_window(TOAST_LABEL) {
        return navigate(&existing, &url);
    }
    match build(app, &url) {
        Ok(window) => {
            let _ = window.show();
            true
        }
        Err(_) => {
            app.state::<ToastTargets>().take(&token);
            false
        }
    }
}

const TOAST_WIDTH: f64 = 392.0;
const TOAST_HEIGHT: f64 = 220.0;
const EDGE_GAP: f64 = 16.0;

/// Bottom-right of the monitor that currently has the main window, in logical
/// pixels. Falls back to the default placement when no monitor is available.
fn bottom_right(app: &AppHandle) -> Option<(f64, f64)> {
    let monitor = app
        .get_webview_window(crate::window_chrome::MAIN_WINDOW)
        .and_then(|window| window.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let scale = monitor.scale_factor();
    let position = monitor.position();
    let size = monitor.size();
    let width = f64::from(size.width) / scale;
    let height = f64::from(size.height) / scale;
    Some((
        f64::from(position.x) / scale + width - TOAST_WIDTH - EDGE_GAP,
        f64::from(position.y) / scale + height - TOAST_HEIGHT - EDGE_GAP,
    ))
}

fn build(app: &AppHandle, relative_url: &str) -> tauri::Result<WebviewWindow> {
    let mut builder =
        WebviewWindowBuilder::new(app, TOAST_LABEL, WebviewUrl::App(relative_url.into()))
            .title("新邮件")
            .inner_size(TOAST_WIDTH, TOAST_HEIGHT)
            .min_inner_size(320.0, 150.0)
            .max_inner_size(460.0, 360.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .on_navigation(|url| url_allowed(&url));
    if let Some((x, y)) = bottom_right(app) {
        builder = builder.position(x, y);
    }
    builder.build()
}

fn navigate(window: &WebviewWindow, relative_url: &str) -> bool {
    let full = format!("tauri://localhost/{relative_url}");
    let Ok(url) = tauri::Url::parse(&full) else {
        return false;
    };
    window.navigate(url).is_ok() && window.show().is_ok()
}

/// The toast page reads its payload with an opaque token. This peeks so the
/// same token can still resolve the click target after the page renders.
pub(crate) fn payload(app: &AppHandle, token: &str) -> Option<ToastPayload> {
    if uuid::Uuid::parse_str(token).is_err() {
        return None;
    }
    app.state::<ToastTargets>().peek(token)
}

/// Consume the token when its target is actually opened, so a stale window
/// cannot replay a notice.
pub(crate) fn consume(app: &AppHandle, token: &str) -> Option<ToastPayload> {
    if uuid::Uuid::parse_str(token).is_err() {
        return None;
    }
    app.state::<ToastTargets>().take(token)
}

/// Open the mail behind a toast (or bring MailX forward), then close the toast.
/// Uses the same open path as a native notification click.
pub(crate) fn open(app: &AppHandle, target: Option<OpenRequest>) {
    super::open(app, target);
    close(app);
}

pub(crate) fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(TOAST_LABEL) {
        let _ = window.close();
    }
}

pub(crate) fn clear_account(app: &AppHandle, account_id: &str) {
    app.state::<ToastTargets>().forget_account(account_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_url_carries_only_an_opaque_token() {
        let url = toast_url("d34dbeef-0000-4000-8000-000000000001");
        assert!(url.starts_with("index.html?notification=1&"));
        assert!(url.contains("token=d34dbeef-0000-4000-8000-000000000001"));
        // No untrusted mail text is part of the URL.
        assert!(!url.contains(' '));
        assert!(!url.contains('<'));
    }

    #[test]
    fn a_token_can_be_read_then_is_consumed_once() {
        let targets = ToastTargets::default();
        let token = targets.insert(Some(ToastPayload {
            title: "工作".into(),
            body: "Lin\n周报".into(),
            account_id: "a1".into(),
            email_id: Some("e1".into()),
            dismiss_ms: 10_000,
        }));
        // Rendering peeks, so a later click still resolves the same target.
        assert_eq!(
            targets.peek(&token).unwrap().email_id.as_deref(),
            Some("e1")
        );
        assert_eq!(
            targets.peek(&token).unwrap().email_id.as_deref(),
            Some("e1")
        );
        assert_eq!(
            targets.take(&token).unwrap().email_id.as_deref(),
            Some("e1")
        );
        assert!(targets.take(&token).is_none(), "consumed once");
        assert!(targets.peek("not-a-uuid").is_none());
    }

    #[test]
    fn retiring_an_account_drops_its_pending_toasts() {
        let targets = ToastTargets::default();
        let token = targets.insert(Some(ToastPayload {
            title: "t".into(),
            body: "b".into(),
            account_id: "gone".into(),
            email_id: None,
            dismiss_ms: 10_000,
        }));
        targets.forget_account("gone");
        assert!(targets.take(&token).is_none());
    }
}
