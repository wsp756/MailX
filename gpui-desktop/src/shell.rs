//! 桌面外壳：系统托盘、关闭到托盘、原生通知。
//!
//! 这里只处理“窗口之外的桌面能力”。托盘图标在 GPUI 的主线程上创建，
//! 这样 Windows 的隐藏窗口消息由 GPUI 已有的消息循环派发，不需要再起
//! 一个独立的 Win32 消息泵。事件统一通过 std mpsc 回到 GPUI 主线程。

use mailx_core::{NewMail, NotificationSettings, SupportedLocale};
use std::path::Path;
use std::sync::{Mutex, OnceLock, mpsc};

use crate::{debug_log, settings_path};

/// 原生外壳发往 GPUI 主线程的事件。
#[derive(Debug)]
pub enum ShellEvent {
    /// 左键点击托盘图标 / 菜单“显示主窗口”。
    ShowWindow,
    /// 菜单“退出 MailX”：允许窗口真正关闭并退出进程。
    Quit,
    /// core 报告的新邮件，最终是否弹出由通知设置与窗口焦点决定。
    NewMail(NewMail),
    /// 日程/待办提醒。
    PlannerReminder(String),
    /// 稍后提醒的邮件到期。
    SnoozeDue(mailx_core::events::SnoozeDue),
}

const MENU_SHOW: &str = "mailx.gpui.tray.show";
const MENU_QUIT: &str = "mailx.gpui.tray.quit";
const TRAY_ICON_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.ico");

static UI_TX: OnceLock<Mutex<mpsc::Sender<ShellEvent>>> = OnceLock::new();

/// 把事件从 core 工作线程或托盘回调送回 UI 线程。
pub fn post(event: ShellEvent) {
    let Some(tx) = UI_TX.get() else {
        return;
    };
    let tx = tx.lock().unwrap_or_else(|error| error.into_inner());
    if tx.send(event).is_err() {
        debug_log("[shell] UI event receiver dropped");
    }
}

/// 安装托盘并创建 UI 事件通道。必须在 GPUI 主线程调用。
#[cfg(windows)]
pub fn setup() -> Result<(mpsc::Receiver<ShellEvent>, tray_icon::TrayIcon), String> {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent, menu::MenuEvent};

    let (tx, rx) = mpsc::channel();
    let _ = UI_TX.set(Mutex::new(tx));

    let icon = Icon::from_path(TRAY_ICON_PATH, None)
        .map_err(|error| format!("load tray icon failed: {error:?}"))?;
    let show = MenuItem::with_id(
        MENU_SHOW,
        "显示 MailX",
        true,
        None::<tray_icon::menu::accelerator::Accelerator>,
    );
    let quit = MenuItem::with_id(
        MENU_QUIT,
        "退出 MailX",
        true,
        None::<tray_icon::menu::accelerator::Accelerator>,
    );
    let menu = Menu::new();
    menu.append(&show).map_err(|e| format!("append show: {e:?}"))?;
    menu.append(&PredefinedMenuItem::separator())
        .map_err(|e| format!("append separator: {e:?}"))?;
    menu.append(&quit).map_err(|e| format!("append quit: {e:?}"))?;

    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("MailX · 原生界面")
        .with_menu(Box::new(menu))
        .build()
        .map_err(|error| format!("build tray icon failed: {error:?}"))?;

    // 接收器默认就在当前线程的消息循环里被填充；显式持有类型以免优化掉导入。
    let _ = (TrayIconEvent::receiver(), MenuEvent::receiver());
    debug_log("[shell] tray installed");
    Ok((rx, tray))
}

#[cfg(not(windows))]
pub fn setup() -> Result<(mpsc::Receiver<ShellEvent>, ()), String> {
    let (tx, rx) = mpsc::channel();
    let _ = UI_TX.set(Mutex::new(tx));
    debug_log("[shell] tray disabled on this platform");
    Ok((rx, ()))
}

/// 每帧轮询托盘/菜单事件并转发到 UI 通道。
pub fn poll_native() {
    #[cfg(windows)]
    {
        use tray_icon::TrayIconEvent;
        use tray_icon::menu::MenuEvent;

        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick { .. } => post(ShellEvent::ShowWindow),
                _ => {}
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id() == MENU_SHOW {
                post(ShellEvent::ShowWindow);
            } else if event.id() == MENU_QUIT {
                post(ShellEvent::Quit);
            }
        }
    }
}

/// 读取 MailX 隔离副本里的通知设置；解析失败时静默不通知。
fn load_notification_settings() -> Option<NotificationSettings> {
    let text = std::fs::read_to_string(settings_path()).ok()?;
    let root = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let value = root.get("settings")?.get("notifications")?.clone();
    serde_json::from_value::<NotificationSettings>(value).ok()
}

/// 显示一条 Windows 系统通知。
fn show_notification(title: &str, body: &str, system_sound: bool) {
    let mut notice = notify_rust::Notification::new();
    notice
        .appname("MailX")
        .summary(title)
        .body(body)
        .icon(TRAY_ICON_PATH);
    if system_sound {
        notice.sound_name("Default");
    }
    match notice.show() {
        Ok(_) => debug_log(&format!("[shell] notification shown: {title}")),
        Err(error) => debug_log(&format!("[shell] notification failed: {error}")),
    }
}

fn focus_allows(settings: &NotificationSettings, window_active: bool) -> bool {
    !window_active || settings.when_focused
}

/// 新邮件到达：复用 core 的隐私/静音/范围规则，再套外壳的前台规则。
pub fn show_new_mail(mail: NewMail, window_active: bool) {
    let Some(settings) = load_notification_settings() else {
        return;
    };
    let Some(delivered) = mail.for_delivery(&settings) else {
        return;
    };
    if !focus_allows(&settings, window_active) {
        return;
    }
    let (title, body) = delivered.summary_localized(SupportedLocale::ZhCn);
    let sound = settings.sound == mailx_core::NotificationSound::System;
    show_notification(&title, &body, sound);
}

/// 日程/待办提醒沿用通知总开关与前台规则，正文不带隐私内容之外的信息。
pub fn show_planner_reminder(title: &str, window_active: bool) {
    let Some(settings) = load_notification_settings() else {
        return;
    };
    if !settings.enabled || !focus_allows(&settings, window_active) {
        return;
    }
    let sound = settings.sound == mailx_core::NotificationSound::System;
    show_notification("MailX 提醒", title, sound);
}

/// 稍后提醒到期：与 MailX 一样按 show_preview 决定是否带发件人/主题。
pub fn show_snooze_due(due: mailx_core::events::SnoozeDue, window_active: bool) {
    let Some(settings) = load_notification_settings() else {
        return;
    };
    let Some(delivered) = due.for_delivery(&settings) else {
        return;
    };
    if !focus_allows(&settings, window_active) {
        return;
    }
    let (title, body) = delivered.summary_localized(settings.show_preview, SupportedLocale::ZhCn);
    let sound = settings.sound == mailx_core::NotificationSound::System;
    show_notification(&title, &body, sound);
}

/// core 事件回调：只做最小格式化，把实际展示决定留给 UI 线程。
pub fn on_core_event(event: &mailx_core::CoreEvent) {
    match event {
        mailx_core::CoreEvent::NewMail(mail) => post(ShellEvent::NewMail(mail.clone())),
        mailx_core::CoreEvent::PlannerReminder(due) => post(ShellEvent::PlannerReminder(due.title.clone())),
        mailx_core::CoreEvent::SnoozeDue(due) => post(ShellEvent::SnoozeDue(due.clone())),
        _ => {}
    }
}

/// 手动验证用：`--test-notification` 启动时弹一条系统通知。
pub fn self_test_notification() {
    show_notification("MailX 原生界面", "Windows 系统通知通路验证", false);
}

/// 图标路径（供诊断日志使用）。
#[allow(dead_code)]
pub fn icon_path() -> &'static Path {
    Path::new(TRAY_ICON_PATH)
}
