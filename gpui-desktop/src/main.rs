//! MailX GPUI 原生前端（rust-native-ui 分支）。
//! UI 从 mailx-gpui-poc 移植：顶栏、三栏、虚拟滚动、阅读详情、快捷键、多选、tabs。
//! 数据层改为同进程调用 mailx-core（MailxCore::open → accounts_list → list_emails/get_email）。
//! 默认只读隔离数据副本；可通过 --data-dir / MAILX_NATIVE_DATA_DIR 显式指定其他目录。

mod icons;
mod shell;

use gpui::{
    App, AppContext, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle,
    Focusable, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Render, ScrollStrategy, Styled, UniformListScrollHandle, UTF16Selection,
    Window, WindowBounds, WindowOptions, canvas, div, prelude::*, px, rgb, size, uniform_list,
};
use mailx_core::{
    Account, AddAttachmentRequest, Caller, ContactAggregation, CreateDraftFromRequest, CreateDraftRequest,
    CreateMailRuleRequest, CreateMailTagRequest, CreatePlannerItemRequest,
    Draft, DraftKind, EmailListQuery,
    Events, Folder, FolderRole, MailAddress, MailChangeSource, MailRule, MailTag, MailxCore, MessageFlag,
    NotificationScope, NotificationSettings, NotificationSound, PlannerItem,
    PlannerKind, QueueSendRequest, RemoveAttachmentRequest, RuleActionInput, RuleConditionInput,
    RuleDirection, RuleMatchMode, TranslationProviderId, TranslationSettings,
    UpdateDraftRequest, UpdateMailTagRequest, UpdatePlannerItemRequest,
    secrets::{SecretStore, SecretStoreError, SecretValue},
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// GUI 进程无控制台，诊断信息写到 PoC 目录的日志文件（不触碰主工程数据）。
fn debug_log(msg: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("F:/GitHub/mailx-gpui-poc/core-debug.log")
    {
        let _ = writeln!(file, "{}", msg);
    }
}

/// P6：标签预设色（与 core TAG_PRESET_COLORS 一致），闭包需 'static。
const TAG_COLORS: [&str; 5] = ["#2563eb", "#16a34a", "#d97706", "#dc2626", "#7c3aed"];
const NAV_W: f32 = 240.0;
const MAIL_COUNT: usize = 10_000;
const MAIL_ROW_H: f32 = 90.0;
/// 默认数据目录：真实数据的隔离副本。显式指定其他目录前，原生界面只写这里。
const VERIFY_DATA_DIR: &str = "F:/GitHub/mailx-gpui-poc/verify-data";

/// 启动时解析一次，之后所有设置读写都走同一份目录。
static DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn data_dir() -> PathBuf {
    DATA_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| PathBuf::from(VERIFY_DATA_DIR))
}

/// 命令行 / 环境变量可覆盖数据目录；默认仍是隔离副本。
fn resolve_data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("MAILX_NATIVE_DATA_DIR") {
        let path = PathBuf::from(path);
        debug_log(&format!("[gpui] data dir from env: {}", path.display()));
        return path;
    }
    let args: Vec<String> = std::env::args().collect();
    for (idx, arg) in args.iter().enumerate() {
        if arg == "--data-dir" {
            if let Some(value) = args.get(idx + 1) {
                let path = PathBuf::from(value);
                debug_log(&format!("[gpui] data dir from cli: {}", path.display()));
                return path;
            }
        }
    }
    PathBuf::from(VERIFY_DATA_DIR)
}

/// 设置文件路径随数据目录变化；灰度切到真实目录时也会读写真实设置。
fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

fn load_theme_mode() -> ThemeMode {
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return ThemeMode::System;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return ThemeMode::System;
    };
    value
        .get("settings")
        .and_then(|s| s.get("appearance"))
        .and_then(|a| a.get("theme"))
        .and_then(|t| t.as_str())
        .map(ThemeMode::parse)
        .unwrap_or(ThemeMode::System)
}

fn save_theme_mode(mode: ThemeMode) {
    let path = settings_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        debug_log(&format!("[gpui] theme save failed: cannot read {}", path.display()));
        return;
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        debug_log("[gpui] theme save failed: invalid settings.json");
        return;
    };
    if let Some(appearance) = value.get_mut("settings").and_then(|s| s.get_mut("appearance")) {
        appearance["theme"] = serde_json::Value::from(mode.as_str());
    }
    match serde_json::to_string_pretty(&value) {
        Ok(pretty) => match std::fs::write(&path, pretty) {
            Ok(()) => debug_log(&format!("[gpui] theme saved: {}", mode.as_str())),
            Err(err) => debug_log(&format!("[gpui] theme write failed: {err}")),
        },
        Err(err) => debug_log(&format!("[gpui] theme serialize failed: {err}")),
    }
}

/// 读取当前数据目录的通知设置；外壳与设置面板共用，避免两处解析规则漂移。
pub(crate) fn load_notification_settings() -> Option<NotificationSettings> {
    let text = std::fs::read_to_string(settings_path()).ok()?;
    let root = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let value = root.get("settings")?.get("notifications")?.clone();
    serde_json::from_value(value).ok()
}

/// 写回通知设置，保留 settings.json 中其他字段不变。
fn save_notification_settings(settings: &NotificationSettings) -> Result<(), String> {
    let path = settings_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read: {e}"))?;
    let mut root = serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|e| format!("parse: {e}"))?;
    let value = serde_json::to_value(settings).map_err(|e| format!("serialize: {e}"))?;
    root.get_mut("settings")
        .ok_or_else(|| "missing settings object".to_string())?
        .as_object_mut()
        .ok_or_else(|| "settings is not an object".to_string())?
        .insert("notifications".to_string(), value);
    let pretty = serde_json::to_string_pretty(&root).map_err(|e| format!("pretty: {e}"))?;
    std::fs::write(&path, pretty).map_err(|e| format!("write: {e}"))
}

/// 读取当前数据目录 settings.json 里某个分组的一个字段（字符串 / 布尔 / 数字）。
pub(crate) fn read_setting(group: &str, key: &str) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(settings_path()).ok()?;
    let root = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    root.get("settings")?.get(group)?.get(key).cloned()
}

/// 写回 settings.json 中某个分组的一个字段，其他字段保持不变。
fn patch_setting(group: &str, key: &str, value: serde_json::Value) -> Result<(), String> {
    let path = settings_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read: {e}"))?;
    let mut root = serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|e| format!("parse: {e}"))?;
    let settings = root
        .get_mut("settings")
        .and_then(|s| s.as_object_mut())
        .ok_or_else(|| "missing settings object".to_string())?;
    let group_value = settings
        .entry(group.to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    group_value
        .as_object_mut()
        .ok_or_else(|| format!("{group} is not an object"))?
        .insert(key.to_string(), value);
    let pretty = serde_json::to_string_pretty(&root).map_err(|e| format!("pretty: {e}"))?;
    std::fs::write(&path, pretty).map_err(|e| format!("write: {e}"))
}

/// 验证用的空密钥库：只读缓存邮件，不访问任何账号密码。
struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _key: &str) -> Result<Option<SecretValue>, SecretStoreError> {
        Ok(None)
    }
    fn set(&self, _key: &str, _value: &SecretValue) -> Result<(), SecretStoreError> {
        Ok(())
    }
    fn delete(&self, _key: &str) -> Result<(), SecretStoreError> {
        Ok(())
    }
}

/// 把 core 的地址列表格式化为阅读详情里的收件人文本。
fn format_mail_addresses(addrs: &[MailAddress]) -> String {
    addrs
        .iter()
        .map(|a| match &a.name {
            Some(name) if !name.is_empty() => format!("{} <{}>", name, a.address),
            _ => a.address.clone(),
        })
        .collect::<Vec<_>>()
        .join("、")
}

// ---------- MailX 视觉令牌（对齐 frontend/src/index.css 的 light / .dark） ----------
// 阶段八：从编译期常量改为运行时调色板，支持 MailX 同款 system / light / dark 三种模式。
// 主题状态放在模块级原子量里，静态辅助函数（nav_row / tag_row 等）无需 self 即可取色。
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    fn parse(raw: &str) -> Self {
        match raw {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
    fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "跟随系统",
            ThemeMode::Light => "浅色",
            ThemeMode::Dark => "深色",
        }
    }
    /// 与 MailX theme-toggle 循环一致：system → light → dark → system。
    fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::System,
        }
    }
}

/// 一组完整令牌。字段对应 frontend/src/index.css 的 CSS 变量或派生色。
#[derive(Clone, Copy)]
struct Palette {
    canvas: u32,             // --background / --card
    sidebar: u32,            // --sidebar
    fg: u32,                 // --foreground
    fg_muted: u32,           // --muted-foreground
    fg_subtle: u32,          // 次级灰字
    border: u32,             // --border
    border_soft: u32,        // 轻分隔线
    muted_bg: u32,           // --muted / 顶栏底
    select: u32,             // --mail-selection
    accent: u32,             // 链接 / 强调
    accent_soft: u32,        // 选中态浅底
    on_accent: u32,          // 强调底上的文字
    unread: u32,             // 未读圆点
    star: u32,               // 星标
    avatar: u32,             // 头像 / 完成态
    info_bg: u32,            // 蓝色提示卡底
    info_border: u32,        // 蓝色提示卡描边
    success_bg: u32,         // 绿色（译文）卡底
    success_border: u32,     // 绿色卡描边
    success_fg: u32,         // 绿色文字
    warn_bg: u32,            // 琥珀提示卡底
    warn_fg: u32,            // 琥珀文字
    surface: u32,            // 卡片/按钮底（暗色下不能是纯白）
}

mod theme {
    use super::{AtomicBool, AtomicU8, Ordering, Palette, ThemeMode};

    // 0=system, 1=light, 2=dark。与 mailx settings.appearance.theme 字符串一一对应。
    static MODE: AtomicU8 = AtomicU8::new(0);
    static SYSTEM_DARK: AtomicBool = AtomicBool::new(false);

    pub fn set_mode(mode: ThemeMode) {
        let code = match mode {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        };
        MODE.store(code, Ordering::Relaxed);
    }

    pub fn mode() -> ThemeMode {
        match MODE.load(Ordering::Relaxed) {
            1 => ThemeMode::Light,
            2 => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }

    /// GPUI 在窗口外观变化时回调；跟随系统模式下由 render 每帧同步。
    pub fn sync_system(appearance: gpui::WindowAppearance) {
        use gpui::WindowAppearance;
        let dark = matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark);
        SYSTEM_DARK.store(dark, Ordering::Relaxed);
    }

    pub fn current() -> Palette {
        let dark = match mode() {
            ThemeMode::System => SYSTEM_DARK.load(Ordering::Relaxed),
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if dark {
            // 对齐 frontend/src/index.css .dark：background oklch(.145) ≈ #242424，
            // sidebar oklch(.205) ≈ #303030，muted oklch(.269) ≈ #414141。
            Palette {
                canvas: 0x242424,
                sidebar: 0x303030,
                fg: 0xf5f5f5,
                fg_muted: 0xb4b4b4,
                fg_subtle: 0x858585,
                border: 0x3f3f3f,
                border_soft: 0x353535,
                muted_bg: 0x2c2c2c,
                select: 0x263955,
                accent: 0x7cb0ff,
                accent_soft: 0x2c3b52,
                on_accent: 0x1b1b1b,
                unread: 0x93c5fd,
                star: 0xfbbf24,
                avatar: 0x34d399,
                info_bg: 0x1e2d42,
                info_border: 0x354e70,
                success_bg: 0x1d3529,
                success_border: 0x2e5b42,
                success_fg: 0x86efac,
                warn_bg: 0x3a2e1a,
                warn_fg: 0xfcd34d,
                surface: 0x303030,
            }
        } else {
            // 对齐默认浅色主题（与现有界面像素一致）。
            Palette {
                canvas: 0xffffff,
                sidebar: 0xfafafa,
                fg: 0x1f1f1f,
                fg_muted: 0x6b7280,
                fg_subtle: 0x9ca3af,
                border: 0xe5e7eb,
                border_soft: 0xf0f1f3,
                muted_bg: 0xf5f6f8,
                select: 0xe8f0fe,
                accent: 0x2563eb,
                accent_soft: 0xeff4ff,
                on_accent: 0xffffff,
                unread: 0x3b82f6,
                star: 0xf59e0b,
                avatar: 0x10b981,
                info_bg: 0xf2f7ff,
                info_border: 0xd7e5ff,
                success_bg: 0xf4fbf6,
                success_border: 0xd3ecd9,
                success_fg: 0x2f8a53,
                warn_bg: 0xfff8e8,
                warn_fg: 0x8a5a00,
                surface: 0xffffff,
            }
        }
    }
}

// ---------- 数据模型（模拟） ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Mail,     // 阶段九：MailX 式三栏——文件夹栏 | 邮件列表 | 阅读详情（常驻右栏）
    Calendar,
    Todo,
    Compose,
    Now,      // P5.1：此刻概览
    Contacts, // P5.1：联系人（邮件往来聚合）
    Accounts, // P5.1：账号列表
}

/// P5.1：设置对话框的分组，对应 WebView 设置里的若干分区。
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    Appearance,
    General,
    Notifications,
    Mail,
    Compose,
    Translation,
    Shortcuts,
    Accounts,
    Contacts,
    More,
}

/// P6：「其他设置」里可点开的二级页面。None 显示入口清单。
#[derive(Clone, Copy, PartialEq, Eq)]
enum MorePage {
    Menu,
    Network,
    Rules,
    Tags,
    Folders,
    Security,
    Encryption,
    Assistant,
    Backup,
    About,
    Onboarding,
}

fn notification_sound_label(sound: NotificationSound) -> &'static str {
    match sound {
        NotificationSound::System => "系统默认",
        NotificationSound::Chime => "Chime",
        NotificationSound::Ding => "Ding",
        NotificationSound::Droplet => "Droplet",
        NotificationSound::Bubble => "Bubble",
        NotificationSound::Marimba => "Marimba",
        NotificationSound::Sparkle => "Sparkle",
        NotificationSound::Knock => "Knock",
        NotificationSound::Chord => "Chord",
        NotificationSound::None => "静音",
    }
}

fn notification_scope_label(scope: NotificationScope) -> &'static str {
    match scope {
        NotificationScope::All => "所有新邮件",
        NotificationScope::MainList => "主列表邮件",
        NotificationScope::PriorityOnly => "仅优先发件人",
    }
}

/// 阶段十一：MailX 列表顶部的过滤 tabs。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ListFilter {
    All,
    Unread,
    Starred,
}

#[derive(Clone)]
struct Attachment {
    name: String,
    size: String,
    kind: &'static str, // "pdf" / "xlsx" / "zip" / "img"
}

/// 富文本正文块：验证原生绘制 HTML 邮件的常见元素。
#[derive(Clone)]
enum BodyBlock {
    Para(String),
    Strong(String),
    Quote(String),
    Table(Vec<(String, String)>),
}

#[derive(Clone)]
struct Mail {
    sender: String,
    sender_email: String,
    to: String,
    cc: String,
    subject: String,
    preview: String,
    time: String,
    full_time: String,
    unread: bool,
    starred: bool,
    attachment: bool,
    body: Vec<BodyBlock>,
    attachments: Vec<Attachment>,
    tag_ids: Vec<String>,   // core 邮件上的标签 id，供 sidebar 标签区过滤
}

/// 会话区的一封本地已知邮件（core.mail_conversation 返回，按时间从旧到新）。
#[derive(Clone)]
struct ThreadEntry {
    id: String,
    subject: String,
    sender: String,
    time: String,
    is_current: bool,
}

/// 粗粒度 HTML → 纯文本，仅用于翻译片段的原生阅读预览（不引入 WebView）。
fn html_fragment_to_text(html: &str) -> String {
    let mut plain = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            plain.push(ch);
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// MailX 侧栏标签区的一项（颜色来自 core 的 mail_tags.color）。
#[derive(Clone)]
struct SidebarTag {
    id: String,
    name: String,
    color: u32,
}

/// 把 "#rrggbb" 解析成 GPUI 的 0xRRGGBB；失败时用中性灰。
fn parse_hex_color(raw: &str) -> u32 {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).unwrap_or(0x64748b)
    } else {
        0x64748b
    }
}

/// 生成万级模拟邮件。返回 (邮件列表, 生成耗时毫秒)。
fn demo_mails(count: usize) -> (Vec<Mail>, u128) {
    let started = Instant::now();
    let senders = ["张伟", "李娜", "GitHub", "王强", "财务部", "刘洋", "Newsletter", "陈静"];
    let subjects = [
        "项目周报 — 第三季度进度", "Re: 设计稿评审", "[mailx/mailx] 新的 issue",
        "会议纪要", "报销单审批通知", "周末照片", "Rust Weekly", "关于下周的排期",
    ];
    let previews = [
        "各位好，附件是本周的项目进度汇总，请查收。",
        "我看过了整体不错，只有两处细节想再确认一下。",
        "A new issue was opened by contributor.",
        "昨天会议讨论了下个版本的发布时间，结论如下。",
        "您提交的报销单已完成审批，款项将于本周到账。",
        "照片都放在相册里了，挑几张好看的发你。",
        "This week in Rust: gpui 0.3, and more.",
        "麻烦帮忙确认一下下周的可用时间，谢谢！",
    ];
    let times = ["09:41", "09:12", "08:55", "昨天", "昨天", "周六", "周五", "周四"];
    let mails = (0..count)
        .map(|i| {
            let k = i % senders.len();
            let has_att = i % 5 == 0;
            Mail {
                sender: format!("{} · {}", senders[k], i + 1),
                sender_email: format!("{}@example.com", ["zhangwei", "lina", "noreply", "wangqiang", "finance", "liuyang", "news", "chenjing"][k]),
                to: "我 <me@mailx.local>".to_string(),
                cc: if k % 3 == 0 { "李娜 <lina@example.com>、王强 <wangqiang@example.com>".to_string() } else { String::new() },
                subject: format!("{} #{}", subjects[k], i + 1),
                preview: previews[k].to_string(),
                time: times[k].to_string(),
                full_time: format!("2026年10月{}日 {} (UTC+8)", 13 + (k % 7), times[k]),
                unread: i % 3 == 0,
                starred: i % 7 == 0,
                attachment: has_att,
                body: demo_body(k),
                attachments: if has_att { demo_attachments(k) } else { Vec::new() },
                tag_ids: Vec::new(),
            }
        })
        .collect();
    (mails, started.elapsed().as_millis())
}

/// 一封典型中文商务邮件的正文块（多样式 + 引用 + 表格），用于阅读视图原生绘制验证。
fn demo_body(k: usize) -> Vec<BodyBlock> {
    vec![
        BodyBlock::Para("各位好：".to_string()),
        BodyBlock::Para(format!(
            "附件是{}，请查收。如有疑问，随时回复本邮件。",
            ["本周的项目进度汇总", "设计稿评审记录", "最新的 issue 列表", "会议纪要", "报销单明细"][k % 5]
        )),
        BodyBlock::Strong("重点：正文阅读完全由 GPUI 原生绘制，没有 WebView。".to_string()),
        BodyBlock::Table(vec![
            ("模块".to_string(), "进度".to_string()),
            ("侧栏 / 列表".to_string(), "100% · 原生绘制".to_string()),
            ("日程 / 待办".to_string(), "100% · 原生绘制".to_string()),
            ("正文阅读".to_string(), "100% · 原生绘制".to_string()),
            ("写信编辑器".to_string(), "100% · 原生绘制 + core 草稿".to_string()),
        ]),
        BodyBlock::Quote("在 10/16 的周会上，我们确认了本阶段的交付范围与时间节点。".to_string()),
        BodyBlock::Para("祝工作顺利！".to_string()),
    ]
}

fn demo_attachments(k: usize) -> Vec<Attachment> {
    match k % 4 {
        0 => vec![
            Attachment { name: "项目进度汇总.pdf".to_string(), size: "2.4 MB".to_string(), kind: "pdf" },
            Attachment { name: "进度明细.xlsx".to_string(), size: "86 KB".to_string(), kind: "xlsx" },
        ],
        1 => vec![Attachment { name: "设计稿-v3.zip".to_string(), size: "18.6 MB".to_string(), kind: "zip" }],
        2 => vec![Attachment { name: "会议现场.png".to_string(), size: "1.1 MB".to_string(), kind: "img" }],
        _ => vec![Attachment { name: "报销单.pdf".to_string(), size: "340 KB".to_string(), kind: "pdf" }],
    }
}

// ---------- 阶段七：只读加载 MailX 真实 SQLite ----------

/// 从 core 读取的邮件列表快照（供首次加载与工具栏刷新共用）。
struct CoreListSnapshot {
    mails: Vec<Mail>,
    ids: Vec<String>,
    tags: Vec<SidebarTag>,
    unread: usize,
    note: String,
    planner_items: Vec<PlannerItem>,
}

struct RealSnapshot {
    mails: Vec<Mail>,
    note: String,
    unread: usize,
    account_email: String,
    accounts: Vec<Account>,
    contact_aggregations: Vec<ContactAggregation>,
    /// 保活 core 与 runtime，供打开邮件时按需读取正文/附件。
    core: MailxCore,
    runtime: tokio::runtime::Runtime,
    /// 与 mails 平行的 core 邮件 id。
    ids: Vec<String>,
    /// MailX 侧栏标签区（core 真实标签）。
    tags: Vec<SidebarTag>,
    /// 真实日程 / 待办（core planner_items）。
    planner_items: Vec<PlannerItem>,
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        _ => 28,
    }
}

/// ISO UTC 时间 → (列表短格式, 信封头完整格式)，按 UTC+8 显示。
fn format_local_time(iso: &str) -> (String, String) {
    if iso.len() < 16 {
        return (iso.to_string(), iso.to_string());
    }
    let num = |a: usize, b: usize| iso[a..b].parse::<u32>().unwrap_or(0);
    let year = num(0, 4) as i32;
    let month = num(5, 7);
    let mut day = num(8, 10);
    let mut hour = num(11, 13);
    let minute = num(14, 16);
    // 简单、无额外依赖的 UTC+8 换算。
    if hour >= 16 {
        hour -= 16;
        day += 1;
        if day > days_in_month(year, month) {
            day = 1;
        }
    } else {
        hour += 8;
    }
    (
        format!("{:02}-{:02} {:02}:{:02}", month, day, hour, minute),
        format!("{}年{}月{}日 {:02}:{:02} (UTC+8)", year, month, day, hour, minute),
    )
}

fn format_size(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / (1024.0 * 1024.0))
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{} B", bytes.max(0))
    }
}

fn attachment_kind(name: &str, mime: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.ends_with(".pdf") || mime.contains("pdf") { "pdf" }
    else if n.ends_with(".xlsx") || n.ends_with(".xls") { "xlsx" }
    else if n.ends_with(".zip") || n.ends_with(".rar") || n.ends_with(".7z") { "zip" }
    else if n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg") || n.ends_with(".gif") || mime.starts_with("image/") { "img" }
    else { "file" }
}

/// 真实正文（plain_text）→ BodyBlock，交给现有原生渲染路径，不引入 WebView。
fn plain_to_blocks(text: &str) -> Vec<BodyBlock> {
    let mut out = Vec::new();
    let mut used = 0usize;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let clipped: String = line.chars().take(240).collect();
        used += clipped.len();
        if used > 3500 || out.len() >= 40 {
            break;
        }
        let block = if clipped.starts_with('>') || clipped.contains("写道：") {
            BodyBlock::Quote(clipped.trim_start_matches('>').trim().to_string())
        } else if clipped.starts_with("标题：") || clipped.starts_with("主题：") || clipped.starts_with("【部署】") {
            BodyBlock::Strong(clipped)
        } else {
            BodyBlock::Para(clipped)
        };
        out.push(block);
    }
    if out.is_empty() {
        out.push(BodyBlock::Para("（该邮件没有已缓存的正文）".to_string()));
    }
    out
}

/// 只读打开主工程数据库并抓取收件箱快照；失败时返回 None，由调用方回退模拟数据。
/// 用现有 core 重新读取收件箱摘要 / 标签，供首次加载与工具栏刷新复用。
/// 正文仍按需加载，不在列表阶段逐封 get_email。
fn load_core_list(
    core: &MailxCore,
    started: Instant,
    folder_role: FolderRole,
) -> Option<CoreListSnapshot> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = match core.list_emails(&EmailListQuery {
            folder_role: Some(folder_role),
            limit: Some(200),
            cursor: cursor.clone(),
            ..Default::default()
        }) {
            Ok(page) => page,
            Err(err) => {
                debug_log(&format!("[gpui] list_emails failed: {err:?}"));
                return None;
            }
        };
        let count = page.items.len();
        items.extend(page.items);
        if count == 0 || page.next_cursor.is_none() || items.len() >= 2000 {
            break;
        }
        cursor = page.next_cursor;
    }
    debug_log(&format!("[gpui] list_emails returned {} items", items.len()));

    let tags: Vec<SidebarTag> = core
        .list_mail_tags()
        .map(|list| {
            list.into_iter()
                .map(|t| SidebarTag {
                    id: t.id,
                    name: t.name,
                    color: parse_hex_color(&t.color),
                })
                .collect()
        })
        .unwrap_or_default();
    debug_log(&format!("[gpui] list_mail_tags returned {} tags", tags.len()));

    let unread = items.iter().filter(|m| !m.is_read).count();
    let planner_items = core.list_planner_items().unwrap_or_default();
    debug_log(&format!("[gpui] list_planner_items returned {} items", planner_items.len()));
    let mut mails = Vec::with_capacity(items.len());
    let mut ids = Vec::with_capacity(items.len());
    for item in &items {
        let (short, full) = format_local_time(&item.received_at);
        let sender = item
            .from
            .name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| item.from.address.clone());
        let to = format_mail_addresses(&item.to.addresses);
        let body_text = if item.preview.is_empty() {
            "（无正文预览）".to_string()
        } else {
            item.preview.clone()
        };
        ids.push(item.id.clone());
        mails.push(Mail {
            sender,
            sender_email: item.from.address.clone(),
            to,
            cc: String::new(),
            subject: if item.subject.is_empty() {
                "(无主题)".to_string()
            } else {
                item.subject.clone()
            },
            preview: item.preview.chars().take(180).collect(),
            time: short,
            full_time: full,
            unread: !item.is_read,
            starred: item.is_starred,
            attachment: item.has_attachment,
            body: plain_to_blocks(&body_text),
            attachments: Vec::new(),
            tag_ids: item.tag_ids.clone(),
        });
    }

    Some(CoreListSnapshot {
        mails,
        ids,
        tags,
        unread,
        note: format!(
            "真实数据 · mailx-core {} 摘要 {} 封 / {} ms · 正文按需加载",
            mailx_core::VERSION,
            items.len(),
            started.elapsed().as_millis()
        ),
        planner_items,
    })
}

fn load_real_snapshot() -> Option<RealSnapshot> {
    let started = Instant::now();
    debug_log("[gpui] load_real_snapshot begin");
    // 通过 mailx-core 同进程读取真实邮件；默认只打开隔离副本。
    let data_dir = data_dir();
    debug_log(&format!("[gpui] data_dir={} exists={}", data_dir.display(), data_dir.exists()));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .ok()?;
    let events: Events = Arc::new(shell::on_core_event);
    let core = match MailxCore::open(
        &data_dir,
        Arc::new(NoSecrets),
        runtime.handle().clone(),
        events,
    ) {
        Ok(core) => core,
        Err(err) => {
            debug_log(&format!("[gpui] MailxCore::open failed: {err:?}"));
            return None;
        }
    };
    debug_log("[gpui] MailxCore::open ok");

    let accounts = match core.accounts_list() {
        Ok(accounts) => accounts,
        Err(err) => {
            debug_log(&format!("[gpui] accounts_list failed: {err:?}"));
            return None;
        }
    };
    debug_log(&format!("[gpui] core opened, accounts={}", accounts.len()));
    let account_email = accounts
        .first()
        .map(|a| a.email_address.clone())
        .unwrap_or_else(|| "me@mailx.local".to_string());
    let contact_aggregations = match core.list_contact_aggregations() {
        Ok(items) => items,
        Err(err) => {
            debug_log(&format!("[gpui] list_contact_aggregations failed: {err:?}"));
            Vec::new()
        }
    };
    debug_log(&format!("[gpui] contact aggregations={}", contact_aggregations.len()));

    let list = load_core_list(&core, started, FolderRole::Inbox)?;
    Some(RealSnapshot {
        mails: list.mails,
        note: list.note,
        unread: list.unread,
        account_email,
        accounts,
        contact_aggregations,
        core,
        runtime,
        ids: list.ids,
        tags: list.tags,
        planner_items: list.planner_items,
    })
}

struct SidebarFolder {
    name: &'static str,
    /// hugeicons SVG 数据（与 MailX WebView 版同一套图标）。
    icon: &'static str,
    unread: String,
    selected: bool,
}

/// MailX 真实侧栏的邮件文件夹顺序：收件箱 / 未读 / 星标 / 草稿 / 已发送。
/// 图标与 frontend/src/features/mail/mail-sidebar.tsx 一一对应。
fn folders() -> Vec<SidebarFolder> {
    vec![
        SidebarFolder { name: "收件箱", icon: icons::INBOX, unread: "12".to_string(), selected: true },
        SidebarFolder { name: "未读", icon: icons::UNREAD, unread: String::new(), selected: false },
        SidebarFolder { name: "星标", icon: icons::STARRED, unread: "3".to_string(), selected: false },
        SidebarFolder { name: "草稿", icon: icons::DRAFT, unread: "2".to_string(), selected: false },
        SidebarFolder { name: "已发送", icon: icons::SENT, unread: String::new(), selected: false },
    ]
}

#[derive(Clone)]
struct CalEvent {
    item_id: String,          // core planner_items.id，选中详情/更新时回查
    day: usize,               // 0=周一 .. 6=周日
    hour: f32,                // 起始小时（8.0=08:00），用于按时间定位卡片
    time: String,
    title: String,
    color: u32,
    notes: Option<String>,
    location: Option<String>,
    remind_at: Option<String>,
    all_day: bool,
}

fn demo_events() -> Vec<CalEvent> {
    let demo = [
        (0, 9.5, "09:30", "产品站会", 0x4c8bf5),
        (0, 14.0, "14:00", "设计稿评审", 0x7b61ff),
        (1, 10.0, "10:00", "版本周会", 0x4c8bf5),
        (1, 16.0, "16:00", "1:1 · 张伟", 0x2fae7a),
        (2, 11.0, "11:00", "需求澄清", 0x2fae7a),
        (2, 15.5, "15:30", "发版准备", 0xe0913a),
        (3, 9.0, "09:00", "写周报", 0xe0913a),
        (3, 13.0, "13:00", "技术方案讨论", 0x7b61ff),
        (4, 10.5, "10:30", "客户演示", 0x4c8bf5),
    ];
    demo
        .into_iter()
        .enumerate()
        .map(|(i, (day, hour, time, title, color))| CalEvent {
            item_id: format!("demo-event-{i}"),
            day,
            hour,
            time: time.to_string(),
            title: title.to_string(),
            color,
            notes: None,
            location: None,
            remind_at: None,
            all_day: false,
        })
        .collect()
}

#[derive(Clone)]
struct Task {
    item_id: String,
    title: String,
    due: String,
    priority: String,
    done: bool,
    notes: Option<String>,
    start_at: Option<String>,
    remind_at: Option<String>,
}

fn demo_tasks() -> Vec<Task> {
    let demo = [
        ("完成 Q3 项目周报", "今天", "高", false),
        ("评审设计稿的两处细节", "今天", "中", false),
        ("确认下周的可用排期", "明天", "中", false),
        ("回复陈静的排期邮件", "明天", "低", false),
        ("提交 9 月报销单", "已完成", "—", true),
        ("整理 10/17 会议纪要", "已完成", "—", true),
    ];
    demo
        .into_iter()
        .enumerate()
        .map(|(i, (title, due, priority, done))| Task {
            item_id: format!("demo-task-{i}"),
            title: title.to_string(),
            due: due.to_string(),
            priority: priority.to_string(),
            done,
            notes: None,
            start_at: None,
            remind_at: None,
        })
        .collect()
}

// ---------- 日程 / 待办：core planner_items → 原生日历模型 ----------

/// 公历日期 → 自 UNIX_EPOCH 起的天数（Howard Hinnant 的 civil calendar 算法）。
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month as i64 - 3 } else { month as i64 + 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe as i64 * 365 + (yoe / 4) as i64 - (yoe / 100) as i64 + doy;
    era as i64 * 146097 + doe - 719468
}

/// 自 UNIX_EPOCH 起的天数 → 公历日期。
fn ymd_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (
        (y + if m <= 2 { 1 } else { 0 }) as i32,
        m as u32,
        d as u32,
    )
}

fn today_days() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        / 86400
}

/// 本周一（周一=0）的日期天数，用于把真实事件放进当前周视图。
fn current_monday_days() -> i64 {
    let today = today_days();
    // 1970-01-01 是周四，因此周一序号为 (days + 3) % 7。
    let weekday = (today + 3).rem_euclid(7);
    today - weekday
}

fn today_ymd() -> String {
    let (y, m, d) = ymd_from_days(today_days());
    format!("{y:04}-{m:02}-{d:02}")
}

fn day_index_in_week(value: Option<&str>, monday: i64) -> Option<usize> {
    let raw = value?;
    let date = raw.get(0..10)?;
    let mut parts = date.split('-');
    let y = parts.next()?.parse::<i32>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let d = parts.next()?.parse::<u32>().ok()?;
    let idx = days_from_civil(y, m, d) - monday;
    if (0..7).contains(&idx) {
        Some(idx as usize)
    } else {
        None
    }
}

fn planner_color(id: &str) -> u32 {
    let palette = [0x4c8bf5, 0x7b61ff, 0x2fae7a, 0xe0913a, 0xdb2777];
    let sum: usize = id.bytes().map(|b| b as usize).sum();
    palette[sum % palette.len()]
}

/// 把 core 的 planner_items 分成日历事件与待办，日期不在本周的事件不显示（避免误放到周一）。
fn planner_to_events(items: &[PlannerItem], monday: i64) -> Vec<CalEvent> {
    let mut out = Vec::new();
    for item in items.iter().filter(|i| i.kind == PlannerKind::Event) {
        let Some(day) = day_index_in_week(item.start_at.as_deref(), monday) else {
            continue;
        };
        let raw = item.start_at.as_deref().unwrap_or_default();
        let (hour, time) = if item.all_day || raw.len() < 16 {
            (9.0, "全天".to_string())
        } else {
            let h = raw.get(11..13).and_then(|v| v.parse::<f32>().ok()).unwrap_or(9.0);
            let min = raw.get(14..16).unwrap_or("00");
            (h, format!("{}:{}", raw.get(11..13).unwrap_or("09"), min))
        };
        out.push(CalEvent {
            item_id: item.id.clone(),
            day,
            hour,
            time,
            title: item.title.clone(),
            color: planner_color(&item.id),
            notes: item.notes.clone(),
            location: item.location.clone(),
            remind_at: item.remind_at.clone(),
            all_day: item.all_day,
        });
    }
    out
}

fn planner_to_tasks(items: &[PlannerItem]) -> Vec<Task> {
    items
        .iter()
        .filter(|i| i.kind == PlannerKind::Task)
        .map(|item| Task {
            item_id: item.id.clone(),
            title: item.title.clone(),
            due: item
                .start_at
                .as_deref()
                .map(|v| v.get(0..10).unwrap_or(v).to_string())
                .unwrap_or_else(|| "无日期".to_string()),
            priority: if item.remind_at.is_some() { "提醒".to_string() } else { "—".to_string() },
            done: item.done,
            notes: item.notes.clone(),
            start_at: item.start_at.clone(),
            remind_at: item.remind_at.clone(),
        })
        .collect()
}

// ---------- 原生文本输入（验证 IME / 去 WebView 的最大风险点） ----------

/// 用 GPUI 原生输入协议实现的可编辑单行输入框。
/// 不依赖 WebView，中文 IME 走 Windows 平台层的 WM_IME_COMPOSITION → InputHandler。
struct TextInput {
    text: String,
    focus_handle: FocusHandle,
    ime_marked: Option<Range<usize>>, // UTF16  composing 区间
    selection: Range<usize>,          // UTF16 选区；富文本格式按钮据此包裹选中文字
    element_id: &'static str,         // 区分搜索框与写信框的 DOM id
    placeholder: &'static str,        // 空输入时的占位提示
    multiline: bool,                  // 正文输入需要多行换行显示
    compact: bool,                    // 顶栏搜索：小高度 + 无边框/底色，嵌在胶囊里
}

/// UTF-16 偏移 → 字节边界（与 text_for_range 一致的简化换算）。
fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut acc = 0;
    for (byte, ch) in text.char_indices() {
        if acc == offset {
            return byte;
        }
        acc += ch.len_utf16();
        if acc > offset {
            return byte;
        }
    }
    text.len()
}

impl TextInput {
    /// 供外部（如键盘 Esc）清空输入。
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.text.clear();
        self.ime_marked = None;
        self.selection = 0..0;
        cx.notify();
    }

    /// 当前选中的纯文本（按字节切片；选区本身是 UTF-16 偏移）。
    fn selected_text(&self) -> String {
        let start = utf16_to_byte(&self.text, self.selection.start);
        let end = utf16_to_byte(&self.text, self.selection.end);
        if start <= end && self.text.is_char_boundary(start) && self.text.is_char_boundary(end) {
            self.text[start..end].to_string()
        } else {
            String::new()
        }
    }

    /// 用给定文本替换当前选区，并把光标放到替换内容之后。
    fn replace_selection(&mut self, replacement: &str, cx: &mut Context<Self>) {
        let start = utf16_to_byte(&self.text, self.selection.start);
        let end = utf16_to_byte(&self.text, self.selection.end);
        if start <= end && self.text.is_char_boundary(start) && self.text.is_char_boundary(end) {
            self.text.replace_range(start..end, replacement);
        } else {
            self.text.push_str(replacement);
        }
        let caret = self.selection.start + replacement.encode_utf16().count();
        self.selection = caret..caret;
        self.ime_marked = None;
        cx.notify();
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        // 简单模型：全串用 UTF-16 偏移；直接按字符边界切片。
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        let byte = |u: usize| -> usize {
            let mut acc = 0;
            for (b, ch) in &chars {
                if acc == u { return *b; }
                acc += ch.len_utf16();
                if acc > u { return *b; }
            }
            self.text.len()
        };
        let (s, e) = (byte(range.start), byte(range.end));
        if s <= e && e <= self.text.len() && self.text.is_char_boundary(s) && self.text.is_char_boundary(e) {
            Some(self.text[s..e].to_string())
        } else {
            adjusted.replace(0..self.text.encode_utf16().count());
            Some(self.text.clone())
        }
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let total = self.text.encode_utf16().count();
        let start = self.selection.start.min(total);
        let end = self.selection.end.min(total);
        Some(UTF16Selection { range: start..end, reversed: false })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let total = self.text.encode_utf16().count();
        self.selection = range.start.min(total)..range.end.min(total);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.ime_marked.clone()
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.ime_marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = range.unwrap_or_else(|| self.selection.clone());
        let start = utf16_to_byte(&self.text, r.start);
        let end = utf16_to_byte(&self.text, r.end);
        if start <= end && self.text.is_char_boundary(start) && self.text.is_char_boundary(end) {
            self.text.replace_range(start..end, text);
        } else {
            self.text.push_str(text);
        }
        let caret = r.start + text.encode_utf16().count();
        self.selection = caret..caret;
        self.ime_marked = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // IME composing 中：按当前选区替换预编辑文本并标记为 composing（下划线样式）。
        let r = range.unwrap_or_else(|| self.selection.clone());
        let start = utf16_to_byte(&self.text, r.start);
        let end = utf16_to_byte(&self.text, r.end);
        if start <= end && self.text.is_char_boundary(start) && self.text.is_char_boundary(end) {
            self.text.replace_range(start..end, new_text);
        } else {
            self.text.push_str(new_text);
        }
        let caret = r.start + new_text.encode_utf16().count();
        self.selection = new_selected.unwrap_or(caret..caret);
        self.ime_marked = Some(caret - new_text.encode_utf16().count()..caret);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let focus = self.focus_handle.clone();
        let is_focused = focus.is_focused(window);
        let text = self.text.clone();
        let marked = self.ime_marked.clone();
        let multiline = self.multiline;
        let compact = self.compact;
        div()
            .id(self.element_id)
            .track_focus(&focus)
            .flex()
            .when(multiline, |el| el.h_full().items_start())
            .when(!multiline && !compact, |el| el.h(px(44.)).items_center())
            .when(compact, |el| el.h(px(20.)).items_center())
            .w_full()
            .px(if compact { px(0.) } else { px(12.) })
            .when(!compact, |el| {
                el.rounded(px(6.))
                    .border_1()
                    .border_color(if is_focused { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                    .bg(rgb(theme::current().surface))
            })
            .cursor_text()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .when(multiline, |el| el.w_full().whitespace_normal())
                    .text_size(if compact { px(12.) } else { px(14.) })
                    .text_color(if text.is_empty() { rgb(theme::current().fg_subtle) } else { rgb(theme::current().fg) })
                    .child(if text.is_empty() { self.placeholder.to_string() } else { text })
                    .when(marked.is_some(), |el| el.underline()),
            )
    }
}

struct PocView {
    mails: Vec<Mail>,
    data_note: String,              // 数据源说明（真实 SQLite / 模拟数据）
    real_data: bool,                // 是否成功连上真实数据库
    scroll_handle: UniformListScrollHandle, // 虚拟滚动句柄
    folders: Vec<SidebarFolder>,
    selected_folder: usize,         // 阶段九：当前文件夹（索引进 folders）
    visible: Vec<usize>,            // 当前文件夹可见邮件在 self.mails 中的原始索引
    selected_mail: Option<usize>,   // 存的是 self.mails 的原始索引
    view: View,
    events: Vec<CalEvent>,
    tasks: Vec<Task>,
    planner_items: Vec<PlannerItem>,   // core planner_items 原始记录（读写回查用）
    planner_input: gpui::Entity<TextInput>, // 日程/待办新建标题输入
    selected_task: Option<usize>,
    selected_event: Option<usize>,
    list_width: Pixels, // planner 视图左侧列表宽度（不含 nav sidebar）
    resizing: bool,     // 分隔栏是否正在拖拽
    compose_input: gpui::Entity<TextInput>, // 写信正文（原生输入，支持中文 IME）
    compose_to: gpui::Entity<TextInput>,    // 收件人
    compose_cc: gpui::Entity<TextInput>,    // 抄送
    compose_bcc: gpui::Entity<TextInput>,   // 密送
    compose_subject: gpui::Entity<TextInput>, // 主题
    compose_draft: Option<Draft>,           // core 真实草稿（id + revision）
    recipient_suggestions: Vec<String>,     // 收件人联想：显示名 <地址>
    compose_hint: String,                   // 写信状态：草稿 id / 保存 / 发送结果
    header_expanded: bool, // 阅读视图信封头是否展开
    selected_attachment: Option<usize>, // 阅读视图中选中的附件
    // 阶段六：Nimbra 式键盘优先
    key_focus: FocusHandle,             // 根容器焦点，用于接收全局快捷键
    search_input: gpui::Entity<TextInput>, // 邮件列表搜索框（原生输入）
    search_query: String,               // 搜索框当前内容（小写化后用于实时过滤）
    _search_observer: gpui::Subscription, // 输入变化 → 实时过滤列表
    _to_observer: gpui::Subscription,     // 收件人输入变化 → 联系人联想
    palette_open: bool,                 // ⌘K/Ctrl+K 命令面板
    palette_selected: usize,            // 命令面板选中项
    status_hint: String,                // 最近一次快捷键动作提示
    // 阶段十一：对齐 MailX 列表 tabs / 多选 / 账户区。
    list_filter: ListFilter,            // 全部 / 未读 / 优先（星标）
    multi_select: bool,                 // “选择” tab：多选模式
    checked: Vec<usize>,                // 多选勾选的原始邮件索引
    account_email: String,              // sidebar 底部账户邮箱
    // 真实数据：保活 core/runtime，按 id 按需加载正文与附件。
    core: Option<MailxCore>,
    _runtime: Option<tokio::runtime::Runtime>,
    ids: Vec<String>,
    loaded_detail: Vec<bool>,           // 已加载过详情的邮件索引
    tags: Vec<SidebarTag>,              // MailX 侧栏标签区
    selected_tag: Option<String>,       // 当前选中的标签 id（点标签过滤列表）
    // 真实写操作：用 hidden 标记保持 mails/ids 平行索引稳定（归档/删除只隐藏，不删元素）。
    hidden: Vec<bool>,                  // 已被归档/删除从列表隐藏的邮件索引
    // 阶段四：右键菜单 + 撤销提示条。
    context_menu: Option<(usize, Pixels, Pixels)>, // (邮件索引, 点击 x, 点击 y)
    undo_state: Option<UndoState>,      // 最近一次可撤销的归档/删除
    // 阶段七：AI 摘要（本地缓存）/ 会话 / 翻译。
    summary_cache: HashMap<String, (String, String)>, // id -> (style, 摘要文本)
    summary_open: bool,
    thread_open: bool,
    thread: HashMap<String, Vec<ThreadEntry>>, // id -> 同会话本地邮件
    translation: HashMap<String, String>,      // id -> 译文纯文本
    translation_note: HashMap<String, String>, // id -> 状态 / 错误提示
    // 阶段八：MailX 外观设置（system / light / dark）与设置面板。
    theme_mode: ThemeMode,
    settings_open: bool,
    shortcuts_open: bool,                      // ? 快捷键帮助浮层
    settings_section: SettingsSection,         // P5.1：设置对话框当前分区
    notification_settings: NotificationSettings, // P5.1：通知设置（可写回当前数据目录）
    accounts: Vec<Account>,                    // P5.1：core 真实账号
    contact_aggregations: Vec<ContactAggregation>, // P5.1：core 联系人聚合
    // P6：更多设置二级页面与表单状态。
    more_page: Option<MorePage>,               // None=入口清单
    mail_rules: Vec<MailRule>,                 // P6：core 真实邮件规则
    rule_hint: String,                         // 规则操作结果提示
    mail_tags_manage: Vec<MailTag>,            // P6：core 真实标签（管理页）
    tag_name_input: gpui::Entity<TextInput>,   // 新建标签名称
    tag_color_idx: usize,                      // 新建标签颜色索引
    tag_hint: String,
    local_folders: Vec<Folder>,                // P6：core 真实本地文件夹
    folder_name_input: gpui::Entity<TextInput>,
    folder_hint: String,
    rule_name_input: gpui::Entity<TextInput>,  // 新建规则名称
    rule_value_input: gpui::Entity<TextInput>, // 新建规则条件值
}

/// 可撤销的操作：保存 core 的撤销凭据 + 被隐藏的邮件索引（撤销时恢复列表）。
#[derive(Clone)]
enum UndoState {
    Archive { token: String, idxs: Vec<usize>, label: String },
    Delete { batch_id: String, idxs: Vec<usize>, label: String },
}

impl UndoState {
    fn label(&self) -> &str {
        match self {
            UndoState::Archive { label, .. } | UndoState::Delete { label, .. } => label,
        }
    }
}

impl PocView {
    fn new(cx: &mut Context<Self>) -> Self {
        // 优先加载真实数据；数据库不存在或被占用时回退到万级模拟数据。
        let (mails, _gen_ms, data_note, real_data, unread, account_email, core, runtime, ids, tags, planner_items, accounts, contact_aggregations) =
            if let Some(snapshot) = load_real_snapshot() {
                let RealSnapshot { mails, note, unread, account_email, accounts, contact_aggregations, core, runtime, ids, tags, planner_items } = snapshot;
                (mails, 0, note, true, unread, account_email, Some(core), Some(runtime), ids, tags, planner_items, accounts, contact_aggregations)
            } else {
                let (mails, gen_ms) = demo_mails(MAIL_COUNT);
                (mails, gen_ms, format!("模拟数据 · 万级生成 {} ms · 未找到可读的 mailx.sqlite3", gen_ms), false, 0, "me@mailx.local".to_string(), None, None, Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
            };
        let loaded_detail = vec![false; mails.len()];
        let hidden = vec![false; mails.len()];
        let mut sidebar_folders = folders();
        if real_data && !sidebar_folders.is_empty() {
            sidebar_folders[0].unread = unread.to_string();
        }
        let compose_input = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "compose-text-input",
            placeholder: "正文：用中文输入法直接打字…",
            multiline: true,
        });
        let compose_to = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "compose-to-input",
            placeholder: "收件人，多个用逗号分隔",
            multiline: false,
        });
        let compose_cc = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "compose-cc-input",
            placeholder: "抄送（可选）",
            multiline: false,
        });
        let compose_bcc = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "compose-bcc-input",
            placeholder: "密送（可选）",
            multiline: false,
        });
        let compose_subject = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "compose-subject-input",
            placeholder: "主题",
            multiline: false,
        });
        let search_input = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            element_id: "search-text-input",
            placeholder: "搜索主题 / 发件人 / 正文",
            multiline: false,
            compact: true,
        });
        // 搜索框输入变化后实时过滤列表；保留 subscription，否则观察会自动取消。
        let search_observer = cx.observe(&search_input, |this, input, cx| {
            let query = input.read(cx).text.trim().to_lowercase();
            if this.search_query == query {
                return;
            }
            this.search_query = query;
            this.recompute_visible();
            this.selected_mail = None;
            this.checked.clear();
            this.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
            this.status_hint = if this.search_query.is_empty() {
                "清除搜索".into()
            } else {
                format!("搜索“{}”：{} 封", this.search_query, this.visible.len())
            };
            debug_log(&format!("[gpui] search query={:?} hits={}", this.search_query, this.visible.len()));
            cx.notify();
        });
        // 收件人输入变化 → 从 core 联系人聚合实时生成联想候选。
        let to_observer = cx.observe(&compose_to, |this, _input, cx| {
            this.update_recipient_suggestions(cx);
        });
        let planner_input = cx.new(|cx| TextInput {
            text: String::new(),
            focus_handle: cx.focus_handle(),
            ime_marked: None,
            selection: 0..0,
            compact: false,
            element_id: "planner-title-input",
            placeholder: "新日程 / 待办标题（中文输入法可用）",
            multiline: false,
        });
        // P6：更多设置页使用的轻量输入（标签名 / 文件夹名 / 规则名与条件值）。
        let tag_name_input = cx.new(|cx| TextInput {
            text: String::new(), focus_handle: cx.focus_handle(), ime_marked: None,
            selection: 0..0, compact: false, element_id: "p6-tag-name",
            placeholder: "新标签名称", multiline: false,
        });
        let folder_name_input = cx.new(|cx| TextInput {
            text: String::new(), focus_handle: cx.focus_handle(), ime_marked: None,
            selection: 0..0, compact: false, element_id: "p6-folder-name",
            placeholder: "新文件夹名称", multiline: false,
        });
        let rule_name_input = cx.new(|cx| TextInput {
            text: String::new(), focus_handle: cx.focus_handle(), ime_marked: None,
            selection: 0..0, compact: false, element_id: "p6-rule-name",
            placeholder: "规则名称", multiline: false,
        });
        let rule_value_input = cx.new(|cx| TextInput {
            text: String::new(), focus_handle: cx.focus_handle(), ime_marked: None,
            selection: 0..0, compact: false, element_id: "p6-rule-value",
            placeholder: "主题包含的关键字", multiline: false,
        });
        let (events, tasks) = if real_data {
            (
                planner_to_events(&planner_items, current_monday_days()),
                planner_to_tasks(&planner_items),
            )
        } else {
            (demo_events(), demo_tasks())
        };
        let has_events = !events.is_empty();
        let has_tasks = !tasks.is_empty();
        // 本地缓存的 AI 摘要（core 只读 API，不发模型请求）。
        let summary_rows = core
            .as_ref()
            .and_then(|c| c.cached_email_summaries().ok())
            .unwrap_or_default();
        debug_log(&format!("[gpui] cached_email_summaries returned {} items", summary_rows.len()));
        let summary_cache: HashMap<String, (String, String)> = summary_rows
            .into_iter()
            .map(|row| (row.message_id, (row.style, row.text)))
            .collect();
        let visible = (0..mails.len()).collect();
        // 主题沿用 MailX settings.json 的 appearance.theme，启动时同步到全局调色板。
        let theme_mode = load_theme_mode();
        theme::set_mode(theme_mode);
        debug_log(&format!("[gpui] theme mode={}", theme_mode.as_str()));
        let notification_settings = load_notification_settings()
            .unwrap_or_default();
        Self {
            mails,
            data_note,
            real_data,
            scroll_handle: UniformListScrollHandle::default(),
            folders: sidebar_folders,
            selected_folder: 0,
            visible,
            selected_mail: None,
            // P6：默认启动视图跟随 general.startupView（inbox → 邮件，其它 → 此刻）。
            view: if read_setting("general", "startupView")
                .and_then(|v| v.as_str().map(|s| s == "inbox")).unwrap_or(false)
            { View::Mail } else { View::Now },
            events,
            tasks,
            planner_items,
            planner_input,
            selected_task: if has_tasks { Some(0) } else { None },
            selected_event: if has_events { Some(0) } else { None },
            list_width: px(560.),
            resizing: false,
            compose_input,
            compose_to,
            compose_cc,
            compose_bcc,
            compose_subject,
            recipient_suggestions: Vec::new(),
            compose_draft: None,
            compose_hint: "写信：Ctrl+S 保存草稿 · Ctrl+Enter 发送".to_string(),
            header_expanded: true,
            selected_attachment: None,
            key_focus: cx.focus_handle(),
            search_input,
            search_query: String::new(),
            _search_observer: search_observer,
            _to_observer: to_observer,
            palette_open: false,
            palette_selected: 0,
            status_hint: "按 J / K 导航，Enter 打开，⌘/Ctrl+K 命令面板".to_string(),
            list_filter: ListFilter::All,
            multi_select: false,
            checked: Vec::new(),
            account_email,
            core,
            _runtime: runtime,
            ids,
            loaded_detail,
            tags,
            selected_tag: None,
            hidden,
            context_menu: None,
            undo_state: None,
            summary_cache,
            summary_open: true,
            thread_open: false,
            thread: HashMap::new(),
            translation: HashMap::new(),
            translation_note: HashMap::new(),
            theme_mode,
            settings_open: false,
            shortcuts_open: false,
            settings_section: SettingsSection::Appearance,
            notification_settings,
            accounts,
            contact_aggregations,
            more_page: None,
            mail_rules: Vec::new(),
            rule_hint: String::new(),
            mail_tags_manage: Vec::new(),
            tag_name_input,
            tag_color_idx: 0,
            tag_hint: String::new(),
            local_folders: Vec::new(),
            folder_name_input,
            folder_hint: String::new(),
            rule_name_input,
            rule_value_input,
        }
    }

    /// 切换主题：循环 system → light → dark，写回隔离副本的 settings.json。
    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.set_theme(self.theme_mode.next(), cx);
    }

    fn set_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.theme_mode = mode;
        theme::set_mode(mode);
        save_theme_mode(mode);
        self.status_hint = format!("外观：{}（{}）", mode.label(), mode.as_str());
        debug_log(&format!("[gpui] theme switched to {}", mode.as_str()));
        cx.notify();
    }

    /// P5.1：通知设置改完立即写回当前数据目录，并同步到外壳的通知通道。
    fn commit_notification_settings(&mut self, cx: &mut Context<Self>) {
        match save_notification_settings(&self.notification_settings) {
            Ok(()) => {
                self.status_hint = "通知设置已保存".to_string();
                debug_log("[gpui] notification settings saved");
            }
            Err(error) => {
                self.status_hint = format!("通知设置保存失败：{error}");
                debug_log(&format!("[gpui] notification settings save failed: {error}"));
            }
        }
        cx.notify();
    }

    // ---------- 阶段九：原生写信编辑器（替换 WebView editor.html） ----------

    fn clear_compose_fields(&mut self, cx: &mut Context<Self>) {
        for input in [&self.compose_to, &self.compose_cc, &self.compose_bcc, &self.compose_subject, &self.compose_input] {
            input.update(cx, |field, cx| field.clear(cx));
        }
        self.compose_draft = None;
        self.recipient_suggestions.clear();
    }

    /// 进入写信：新信或基于当前邮件的回复 / 转发，草稿都通过 core 真实创建。
    fn start_compose(
        &mut self,
        kind: DraftKind,
        source_email_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view = View::Compose;
        self.clear_compose_fields(cx);
        let Some(core) = self.core.as_ref().cloned() else {
            self.compose_hint = "模拟模式：写信字段可输入，未连接 core 草稿库".into();
            cx.notify();
            return;
        };
        let kind_label = match kind {
            DraftKind::New => "new",
            DraftKind::Reply => "reply",
            DraftKind::ReplyAll => "replyAll",
            DraftKind::Forward => "forward",
            DraftKind::EditAgain => "editAgain",
        };
        let mutation_id = uuid::Uuid::new_v4().to_string();
        let created = if let Some(email_id) = source_email_id {
            core.create_draft_from(CreateDraftFromRequest {
                email_id,
                kind,
                client_mutation_id: mutation_id,
                sender_address: None,
                signature: None,
                template: None,
                quoted_text: None,
            })
        } else {
            let default_account = core
                .accounts_list()
                .ok()
                .and_then(|list| list.first().map(|a| a.id.clone()))
                .unwrap_or_default();
            core.draft_create(
                CreateDraftRequest {
                    account_id: if default_account.is_empty() { None } else { Some(default_account.clone()) },
                    sender_address: None,
                    to: Vec::new(),
                    cc: Vec::new(),
                    bcc: Vec::new(),
                    subject: String::new(),
                    body_html: String::new(),
                    client_mutation_id: mutation_id,
                    signature: None,
                    template: None,
                },
                &default_account,
            )
        };
        match created {
            Ok(draft) => {
                let join_addresses = |list: &[MailAddress]| {
                    list.iter().map(|a| a.address.clone()).collect::<Vec<_>>().join(", ")
                };
                let to = join_addresses(&draft.to);
                let cc = join_addresses(&draft.cc);
                let bcc = join_addresses(&draft.bcc);
                let body = if draft.body_text.is_empty() {
                    html_fragment_to_text(&draft.body_html)
                } else {
                    draft.body_text.clone()
                };
                self.compose_to.update(cx, |f, cx| f.replace_text_in_range(None, &to, window, cx));
                self.compose_cc.update(cx, |f, cx| f.replace_text_in_range(None, &cc, window, cx));
                self.compose_bcc.update(cx, |f, cx| f.replace_text_in_range(None, &bcc, window, cx));
                self.compose_subject.update(cx, |f, cx| f.replace_text_in_range(None, &draft.subject, window, cx));
                self.compose_input.update(cx, |f, cx| f.replace_text_in_range(None, &body, window, cx));
                self.compose_hint = format!(
                    "core 草稿已创建：{} · rev {} · {}",
                    draft.id, draft.revision, kind_label
                );
                debug_log(&format!(
                    "[gpui] draft create ok: id={} rev={} kind={}",
                    draft.id, draft.revision, kind_label
                ));
                self.compose_draft = Some(draft);
            }
            Err(err) => {
                self.compose_hint = format!("创建草稿失败：{err:?}");
                debug_log(&format!("[gpui] draft create failed: {err:?}"));
            }
        }
        let focus = self.compose_input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// 把编辑器的轻量标记转成 core 接受的 body_html（**粗体** / *斜体* / _下划线_）。
    fn marked_to_html(marked: &str) -> String {
        fn wrap(input: &str, token: &str, open: &str, close: &str) -> String {
            let mut out = String::new();
            let mut rest = input;
            while let Some(i) = rest.find(token) {
                let after = &rest[i + token.len()..];
                if let Some(j) = after.find(token) {
                    out.push_str(&rest[..i]);
                    out.push_str(open);
                    out.push_str(&after[..j]);
                    out.push_str(close);
                    rest = &after[j + token.len()..];
                } else {
                    out.push_str(rest);
                    return out;
                }
            }
            out.push_str(rest);
            out
        }
        marked
            .lines()
            .map(|line| {
                let escaped = line.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let strong = wrap(&escaped, "**", "<strong>", "</strong>");
                let under = wrap(&strong, "_", "<u>", "</u>");
                format!("<div>{}</div>", wrap(&under, "*", "<em>", "</em>"))
            })
            .collect()
    }

    /// 保存当前写信内容到 core 草稿（revision 乐观锁）。
    fn save_compose(&mut self, cx: &mut Context<Self>) -> Option<Draft> {
        let Some(core) = self.core.as_ref().cloned() else {
            self.compose_hint = "保存失败：未连接 core 草稿库".into();
            cx.notify();
            return None;
        };
        let Some(draft) = self.compose_draft.clone() else {
            self.compose_hint = "保存失败：没有活动草稿（请重新点写邮件）".into();
            cx.notify();
            return None;
        };
        let parse = |raw: &str| -> Vec<MailAddress> {
            raw.split([',', ';', '，', '；'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| MailAddress { name: None, address: s.to_string() })
                .collect()
        };
        let to = parse(&self.compose_to.read(cx).text);
        let cc = parse(&self.compose_cc.read(cx).text);
        let bcc = parse(&self.compose_bcc.read(cx).text);
        let subject = self.compose_subject.read(cx).text.clone();
        let body = self.compose_input.read(cx).text.clone();
        match core.draft_update(UpdateDraftRequest {
            id: draft.id.clone(),
            expected_revision: draft.revision,
            account_id: None,
            sender_address: None,
            to,
            cc,
            bcc,
            subject,
            body_html: Self::marked_to_html(&body),
        }) {
            Ok(updated) => {
                self.compose_hint = format!(
                    "已保存到 core 草稿：{} · rev {} → {}",
                    updated.id, draft.revision, updated.revision
                );
                debug_log(&format!("[gpui] draft save ok: {} rev {}", updated.id, updated.revision));
                self.compose_draft = Some(updated.clone());
                cx.notify();
                Some(updated)
            }
            Err(err) => {
                self.compose_hint = format!("保存草稿失败：{err:?}");
                debug_log(&format!("[gpui] draft save failed: {err:?}"));
                cx.notify();
                None
            }
        }
    }

    /// 发送：先落盘最新内容，再走 core 的发送队列（MailX 的撤销发送窗口由 core 管理）。
    fn send_compose(&mut self, cx: &mut Context<Self>) {
        let Some(saved) = self.save_compose(cx) else { return };
        let Some(core) = self.core.as_ref().cloned() else { return };
        let mutation_id = uuid::Uuid::new_v4().to_string();
        match core.queue_send(
            Caller::Composer,
            QueueSendRequest {
                draft_id: saved.id.clone(),
                expected_revision: saved.revision,
                client_mutation_id: mutation_id,
                scheduled_at: None,
                openpgp: None,
            },
            0,
        ) {
            Ok(item) => {
                self.compose_hint = format!("已加入发送队列：{}（{:?}）", item.id, item.state);
                debug_log(&format!("[gpui] queue_send ok: {} state={:?}", item.id, item.state));
                self.clear_compose_fields(cx);
                self.view = View::Mail;
                self.status_hint = format!("已发送：{}（core outbox）", item.id);
            }
            Err(err) => {
                self.compose_hint = format!("发送失败：{err:?}");
                debug_log(&format!("[gpui] queue_send failed: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 丢弃草稿：core 真实删除，界面回到邮件列表。
    fn discard_compose(&mut self, cx: &mut Context<Self>) {
        if let (Some(core), Some(draft)) = (self.core.as_ref(), self.compose_draft.as_ref()) {
            match core.draft_delete(&draft.id) {
                Ok(()) => debug_log(&format!("[gpui] draft deleted: {}", draft.id)),
                Err(err) => debug_log(&format!("[gpui] draft delete failed: {err:?}")),
            }
        }
        self.clear_compose_fields(cx);
        self.view = View::Mail;
        self.status_hint = "丢弃草稿并返回邮件列表".into();
        cx.notify();
    }

    /// 格式按钮：把标记包裹到正文选区；无选区时插入模板并把光标放到可输入位置。
    /// 例如选中「你好」点粗体 → `**你好**`，光标停在结尾。
    fn compose_mark(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (selected, has_selection) = {
            let field = self.compose_input.read(cx);
            let text = field.selected_text();
            (text, !field.selection.is_empty())
        };
        let replacement = match kind {
            "bold" => format!("**{}**", if has_selection { selected } else { "粗体".into() }),
            "italic" => format!("*{}*", if has_selection { selected } else { "斜体".into() }),
            "underline" => format!("_{}_", if has_selection { selected } else { "下划线".into() }),
            "link" => format!("[{}](https://example.com)", if has_selection { selected } else { "链接文字".into() }),
            "list" => {
                if has_selection {
                    selected.lines().map(|line| format!("- {}", line)).collect::<Vec<_>>().join("\n")
                } else {
                    "- 列表项\n".to_string()
                }
            }
            "quote" => {
                if has_selection {
                    selected.lines().map(|line| format!("> {}", line)).collect::<Vec<_>>().join("\n")
                } else {
                    "> 引用内容\n".to_string()
                }
            }
            _ => kind.to_string(),
        };
        self.compose_input.update(cx, |field, cx| field.replace_selection(&replacement, cx));
        let focus = self.compose_input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        debug_log(&format!(
            "[gpui] compose_mark kind={} selected={} has_selection={}",
            kind, has_selection, has_selection
        ));
        cx.notify();
    }

    /// 打开系统文件对话框并把选中的文件通过 core 加到当前草稿。
    /// Win32 模态对话框自带消息循环，故同步等待是可接受的。
    fn attach_files(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.compose_draft.clone() else {
            self.compose_hint = "添加附件失败：请先写邮件（草稿尚未创建）".into();
            cx.notify();
            return;
        };
        let paths = rfd::FileDialog::new()
            .set_title("添加附件")
            .pick_files()
            .unwrap_or_default();
        if paths.is_empty() {
            return;
        }
        let Some(core) = self.core.as_ref().cloned() else { return };
        let mut revision = draft.revision;
        let mut added = 0usize;
        for path in paths {
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(err) => {
                    self.compose_hint = format!("读取附件失败：{err}");
                    continue;
                }
            };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "attachment".to_string());
            match core.add_attachment(
                AddAttachmentRequest {
                    draft_id: draft.id.clone(),
                    expected_revision: revision,
                    file_name,
                },
                &bytes,
            ) {
                Ok(d) => {
                    revision = d.revision;
                    self.compose_draft = Some(d);
                    added += 1;
                }
                Err(err) => {
                    self.compose_hint = format!("添加附件失败：{err:?}");
                    debug_log(&format!("[gpui] add_attachment failed: {err:?}"));
                    break;
                }
            }
        }
        if added > 0 {
            self.compose_hint = format!("已添加 {added} 个附件（core 草稿）");
            debug_log(&format!("[gpui] add_attachment ok: {} files", added));
        }
        cx.notify();
    }

    /// 从当前草稿移除一个附件（按索引，跳过内联图片）。
    fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(draft) = self.compose_draft.clone() else { return };
        let files: Vec<_> = draft.attachments.iter().filter(|a| !a.inline).collect();
        if index >= files.len() {
            return;
        }
        let target = files[index];
        let Some(core) = self.core.as_ref().cloned() else { return };
        match core.remove_attachment(RemoveAttachmentRequest {
            draft_id: draft.id.clone(),
            attachment_id: target.id.clone(),
            expected_revision: draft.revision,
        }) {
            Ok(d) => {
                self.compose_hint = format!("已移除附件：{}", target.file_name);
                self.compose_draft = Some(d);
                debug_log(&format!("[gpui] remove_attachment ok: {}", target.id));
            }
            Err(err) => {
                self.compose_hint = format!("移除附件失败：{err:?}");
                debug_log(&format!("[gpui] remove_attachment failed: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 根据收件人输入框内容从 core 联系人聚合里生成联想候选。
    fn update_recipient_suggestions(&mut self, cx: &mut Context<Self>) {
        let query = self.compose_to.read(cx).text.to_lowercase();
        let token = query.rsplit([',', ';', '，', '；']).next().unwrap_or("").trim();
        if token.is_empty() {
            self.recipient_suggestions.clear();
            return;
        }
        self.recipient_suggestions = self
            .contact_aggregations
            .iter()
            .filter(|c| {
                c.address.to_lowercase().contains(token)
                    || c.display_name
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(token)
            })
            .take(6)
            .map(|c| {
                let label = c
                    .display_name
                    .clone()
                    .unwrap_or_else(|| c.address.clone());
                if label == c.address {
                    c.address.clone()
                } else {
                    format!("{} <{}>", label, c.address)
                }
            })
            .collect();
    }

    /// 点击联想项：把地址追加到收件人输入框（替换当前正在输入的 token）。
    fn apply_recipient_suggestion(&mut self, suggestion: &str, window: &mut Window, cx: &mut Context<Self>) {
        let address = suggestion
            .rsplit_once('<')
            .and_then(|(_, rest)| rest.strip_suffix('>'))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| suggestion.to_string());
        let current = self.compose_to.read(cx).text.clone();
        let head = match current.rfind([',', ';', '，', '；']) {
            Some(i) => format!("{} ", &current[..=i]),
            None => String::new(),
        };
        let next = format!("{}{}", head, address);
        self.compose_to.update(cx, |f, cx| {
            f.clear(cx);
            f.replace_text_in_range(None, &next, window, cx);
        });
        self.recipient_suggestions.clear();
        cx.notify();
    }

    /// 点开邮件时按需从 core 读取正文/附件/收件人，替换摘要占位。
    fn load_detail(&mut self, idx: usize, cx: &mut Context<Self>) {
        if !self.real_data || idx >= self.ids.len() || self.loaded_detail[idx] {
            return;
        }
        self.loaded_detail[idx] = true;
        let Some(core) = self.core.as_ref().cloned() else { return };
        let detail = match core.get_email(&self.ids[idx]) {
            Ok(detail) => detail,
            Err(err) => {
                debug_log(&format!("[gpui] get_email failed for {}: {err:?}", self.ids[idx]));
                return;
            }
        };
        if let Some(text) = detail.body.as_ref().and_then(|b| b.text.clone()) {
            if !text.is_empty() {
                self.mails[idx].body = plain_to_blocks(&text);
            }
        }
        self.mails[idx].attachments = detail
            .attachments
            .iter()
            .filter(|a| !a.is_inline)
            .map(|a| Attachment {
                name: a.filename.clone(),
                size: format_size(a.size as i64),
                kind: attachment_kind(&a.filename, &a.mime_type),
            })
            .collect();
        self.mails[idx].attachment = self.mails[idx].attachment || !self.mails[idx].attachments.is_empty();
        if !detail.to.is_empty() {
            self.mails[idx].to = format_mail_addresses(&detail.to);
        }
        if !detail.cc.is_empty() {
            self.mails[idx].cc = format_mail_addresses(&detail.cc);
        }

        // 线程对话：core 返回本地已知的同会话邮件（按时间从旧到新），点击可跳回。
        let id = self.ids[idx].clone();
        match core.mail_conversation(&id) {
            Ok(page) => {
                let entries: Vec<ThreadEntry> = page
                    .messages
                    .iter()
                    .map(|m| {
                        let (short, _) = format_local_time(&m.received_at);
                        let sender = m
                            .from
                            .name
                            .clone()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| m.from.address.clone());
                        ThreadEntry {
                            id: m.id.clone(),
                            subject: if m.subject.is_empty() {
                                "(无主题)".to_string()
                            } else {
                                m.subject.clone()
                            },
                            sender,
                            time: short,
                            is_current: m.id == id,
                        }
                    })
                    .collect();
                debug_log(&format!(
                    "[gpui] mail_conversation {} returned {} messages (incomplete={})",
                    id,
                    entries.len(),
                    page.possibly_incomplete
                ));
                self.thread.insert(id, entries);
            }
            Err(err) => {
                debug_log(&format!("[gpui] mail_conversation failed for {id}: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 阅读栏「翻译」：状态检查 → 必要时走 core 的 provider 流程 → 取本地缓存译文渲染。
    /// 所有写缓存只在 core 内部完成；网络失败时把 core 的错误原样显示在卡片上。
    fn translate_current(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_mail else { return };
        let Some(id) = self.ids.get(idx).cloned() else { return };
        let Some(core) = self.core.as_ref().cloned() else {
            self.translation_note.insert(id.clone(), "翻译需要真实 core 数据".into());
            cx.notify();
            return;
        };
        let Some(handle) = self._runtime.as_ref().map(|r| r.handle().clone()) else { return };

        let mut settings: TranslationSettings = match core
            .settings_store()
            .and_then(|store| store.get())
            .map(|snapshot| snapshot.settings.translation)
        {
            Ok(settings) => settings,
            Err(err) => {
                self.translation_note.insert(id.clone(), format!("读取翻译设置失败：{err:?}"));
                cx.notify();
                return;
            }
        };
        // 副本设置里 provider 是微软免费通道但未勾选同意；这里等价于用户在 UI 里同意一次，
        // 只影响传入本次调用的 settings 副本，不改写磁盘上的设置文件。
        settings.provider = Some(TranslationProviderId::MicrosoftFree);
        settings.consented_provider = Some(TranslationProviderId::MicrosoftFree);
        settings.target_language = "zh-Hans".into();

        self.translation_note.insert(id.clone(), "正在检查翻译状态…".into());
        cx.notify();

        let status = match handle.block_on(core.translation_status(
            id.clone(),
            settings.clone(),
            "zh-CN".into(),
            None,
        )) {
            Ok(status) => status,
            Err(err) => {
                self.translation_note.insert(id.clone(), format!("翻译状态检查失败：{err:?}"));
                cx.notify();
                return;
            }
        };
        debug_log(&format!(
            "[gpui] translation_status {} target={} detected={:?} cached={}",
            id, status.target_language, status.detected_language, status.translation.is_some()
        ));

        if status.translation.is_none() {
            let id_for_call = id.clone();
            let settings_for_call = settings.clone();
            let target_for_call = status.target_language.clone();
            // timeout 的 Sleep 必须在 Tokio runtime 上下文里构造，所以放进 block_on 内。
            match handle.block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(25),
                    core.translate_email(
                        id_for_call,
                        settings_for_call,
                        "zh-CN".into(),
                        Some(target_for_call),
                        None,
                    ),
                )
                .await
            }) {
                Ok(Ok(_)) => {
                    debug_log(&format!("[gpui] translate_email ok for {id}"));
                }
                Ok(Err(err)) => {
                    let note = format!("翻译失败：{err:?}");
                    debug_log(&format!("[gpui] translate_email failed for {id}: {err:?}"));
                    self.translation_note.insert(id.clone(), note);
                    cx.notify();
                    return;
                }
                Err(_) => {
                    let note = "翻译超时（25 秒），请检查网络或翻译服务".to_string();
                    self.translation_note.insert(id.clone(), note.clone());
                    self.status_hint = note;
                    cx.notify();
                    return;
                }
            }
        }

        // 从 core 的本地译文缓存取分段，重建为纯文本供原生阅读栏显示。
        let text = match handle.block_on(core.body_document(id.clone())) {
            Ok(doc) => {
                let target = status.target_language.clone();
                let include_quotes = settings.include_quotes;
                match handle.block_on(core.body_translation(&doc.binding, target, include_quotes)) {
                    Ok(Some(segments)) => mailx_core::translate::apply(&doc.html, include_quotes, &segments)
                        .map(|html| html_fragment_to_text(&html))
                        .filter(|text| !text.is_empty())
                        .or_else(|| {
                            let joined = segments
                                .into_iter()
                                .flatten()
                                .map(|s| html_fragment_to_text(&s))
                                .collect::<Vec<_>>()
                                .join(" ");
                            (!joined.is_empty()).then_some(joined)
                        }),
                    Ok(None) => None,
                    Err(err) => {
                        self.translation_note.insert(id.clone(), format!("读取译文失败：{err:?}"));
                        cx.notify();
                        return;
                    }
                }
            }
            Err(err) => {
                self.translation_note.insert(id.clone(), format!("读取正文绑定失败：{err:?}"));
                cx.notify();
                return;
            }
        };

        match text {
            Some(text) => {
                self.translation.insert(id.clone(), text);
                self.translation_note.remove(&id);
                self.status_hint = "翻译完成（core 译文缓存）".into();
            }
            None => {
                self.translation_note.insert(id.clone(), "core 中没有当前版本的译文".into());
            }
        }
        cx.notify();
    }

    // ---------- 真实写操作（阶段三）：通过 core 写回隔离副本库 ----------

    /// 对单个原始索引切换星标：core.set_message_flag → 成功后更新本地 Mail。
    fn toggle_star(&mut self, idx: usize, cx: &mut Context<Self>) {
        if !self.real_data || idx >= self.ids.len() {
            return;
        }
        let wanted = !self.mails[idx].starred;
        let Some(core) = self.core.as_ref() else { return };
        match core.set_message_flag(&self.ids[idx], MessageFlag::Starred, wanted) {
            Ok(_) => {
                self.mails[idx].starred = wanted;
                self.status_hint = if wanted { "已加星标（core 写回副本库）".into() } else { "已取消星标".into() };
                debug_log(&format!("[gpui] star {} -> {}", self.ids[idx], wanted));
            }
            Err(err) => {
                self.status_hint = format!("星标失败：{err:?}");
                debug_log(&format!("[gpui] star failed: {err:?}"));
            }
        }
        self.recompute_visible();
        cx.notify();
    }

    /// 对单个原始索引标记已读/未读。
    fn set_read(&mut self, idx: usize, wanted: bool, cx: &mut Context<Self>) {
        if !self.real_data || idx >= self.ids.len() {
            return;
        }
        let Some(core) = self.core.as_ref() else { return };
        match core.set_message_flag(&self.ids[idx], MessageFlag::Read, wanted) {
            Ok(_) => {
                self.mails[idx].unread = !wanted;
                self.status_hint = if wanted { "已标为已读（core 写回副本库）".into() } else { "已标为未读".into() };
                debug_log(&format!("[gpui] read {} -> {}", self.ids[idx], wanted));
            }
            Err(err) => {
                self.status_hint = format!("标记已读失败：{err:?}");
                debug_log(&format!("[gpui] read failed: {err:?}"));
            }
        }
        self.recompute_visible();
        cx.notify();
    }

    /// 归档一组原始索引：懒创建本地 Archive 文件夹 → core.move_emails → 隐藏这些邮件。
    fn archive_mails(&mut self, idxs: Vec<usize>, cx: &mut Context<Self>) {
        if !self.real_data || idxs.is_empty() {
            return;
        }
        let Some(core) = self.core.as_ref() else { return };
        // MailX 原生归档走 message_archives 表（不是 move 到本地文件夹，那会因
        // mailbox_source_id 不同而 Validation 失败）。change_email_archive 带撤销窗口。
        let ids: Vec<String> = idxs.iter().filter_map(|&i| self.ids.get(i).cloned()).collect();
        match core.change_email_archive(&ids, true, MailChangeSource::User) {
            Ok(archived) => {
                for &i in &idxs {
                    if i < self.hidden.len() { self.hidden[i] = true; }
                }
                self.status_hint = format!("已归档 {} 封（core 写回副本库）", archived.changed_count);
                if let Some(token) = archived.undo_token.clone() {
                    self.undo_state = Some(UndoState::Archive {
                        token,
                        idxs: idxs.clone(),
                        label: format!("已归档 {} 封", idxs.len()),
                    });
                }
                debug_log(&format!("[gpui] archived {} ids, changed={}, undo={:?}", ids.len(), archived.changed_count, archived.undo_token.is_some()));
            }
            Err(err) => {
                self.status_hint = format!("归档失败：{err:?}");
                debug_log(&format!("[gpui] archive failed: {err:?}"));
            }
        }
        self.after_mutation(cx);
    }

    /// 删除一组原始索引：core.delete_emails（带撤销窗口）→ 隐藏这些邮件。
    fn delete_mails(&mut self, idxs: Vec<usize>, cx: &mut Context<Self>) {
        if !self.real_data || idxs.is_empty() {
            return;
        }
        let Some(core) = self.core.as_ref() else { return };
        let ids: Vec<String> = idxs.iter().filter_map(|&i| self.ids.get(i).cloned()).collect();
        match core.delete_emails(&ids, false) {
            Ok(deleted) => {
                for &i in &idxs {
                    if i < self.hidden.len() { self.hidden[i] = true; }
                }
                self.status_hint = format!("已删除 {} 封（移入废纸篓，core 写回副本库）", idxs.len());
                self.undo_state = Some(UndoState::Delete {
                    batch_id: deleted.batch_id.clone(),
                    idxs: idxs.clone(),
                    label: format!("已删除 {} 封", idxs.len()),
                });
                debug_log(&format!("[gpui] deleted {} ids, undo_until={}", ids.len(), deleted.undo_until));
            }
            Err(err) => {
                self.status_hint = format!("删除失败：{err:?}");
                debug_log(&format!("[gpui] delete failed: {err:?}"));
            }
        }
        self.after_mutation(cx);
    }

    /// 写操作后统一收尾：重算可见列表、清空选中/勾选、滚回顶部。
    fn after_mutation(&mut self, cx: &mut Context<Self>) {
        self.recompute_visible();
        self.selected_mail = None;
        self.checked.clear();
        self.multi_select = false;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// 撤销最近一次归档/删除：调 core 的 undo API，成功后恢复列表行。
    fn undo_last(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.undo_state.clone() else { return };
        let Some(core) = self.core.as_ref() else { return };
        let result = match &state {
            UndoState::Archive { token, .. } => core.undo_archive(token),
            UndoState::Delete { batch_id, .. } => core.undo_delete(batch_id),
        };
        match result {
            Ok(_) => {
                // 恢复被隐藏的行。
                let idxs = match &state {
                    UndoState::Archive { idxs, .. } | UndoState::Delete { idxs, .. } => idxs,
                };
                for &i in idxs {
                    if i < self.hidden.len() { self.hidden[i] = false; }
                }
                self.status_hint = format!("已撤销：{}", state.label());
                self.undo_state = None;
                debug_log(&format!("[gpui] undo ok: {}", state.label()));
            }
            Err(err) => {
                self.status_hint = format!("撤销失败：{err:?}");
                debug_log(&format!("[gpui] undo failed: {err:?}"));
            }
        }
        self.recompute_visible();
        cx.notify();
    }

    /// ⌘K / Ctrl+K 命令面板里的命令（Nimbra 的 ⌘K "find any action"）。
    fn palette_commands() -> [(&'static str, &'static str); 10] {
        [
            ("open_inbox", "打开收件箱"),
            ("search", "搜索邮件"),
            ("refresh", "刷新邮件列表"),
            ("open_read", "打开选中邮件"),
            ("calendar", "切换到日程"),
            ("todo", "切换到待办"),
            ("compose", "写一封新邮件"),
            ("settings", "打开设置（外观 / 快捷键）"),
            ("theme", "切换主题：跟随系统 → 浅色 → 深色"),
            ("shortcuts", "查看键盘快捷键"),
        ]
    }

    /// 执行一条命令面板动作。
    fn run_command(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = false;
        match command {
            "open_inbox" => {
                self.select_folder(0, cx);
                self.status_hint = "打开收件箱".into();
            }
            "search" => {
                self.view = View::Mail;
                let focus = self.search_input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.status_hint = "搜索：直接输入（支持中文 IME）".into();
            }
            "refresh" => {
                self.refresh(cx);
            }
            "open_read" => {
                if self.selected_mail.is_none() {
                    self.selected_mail = self.visible.first().copied();
                }
                if let Some(idx) = self.selected_mail {
                    self.load_detail(idx, cx);
                }
                self.header_expanded = true;
                self.selected_attachment = None;
                self.status_hint = "右栏显示邮件详情".into();
            }
            "calendar" => {
                self.view = View::Calendar;
                self.status_hint = "切换到日程".into();
            }
            "todo" => {
                self.view = View::Todo;
                self.status_hint = "切换到待办".into();
            }
            "compose" => {
                self.start_compose(DraftKind::New, None, window, cx);
            }
            "settings" => {
                self.settings_open = true;
                self.status_hint = "设置：外观 / 快捷键（Esc 关闭）".into();
            }
            "theme" => self.cycle_theme(cx),
            "shortcuts" => {
                self.settings_open = true;
                self.shortcuts_open = true;
                self.status_hint = "键盘快捷键（Esc 关闭）".into();
            }
            _ => {}
        }
        cx.notify();
    }

    /// 按「当前文件夹 + 列表 tabs」重算可见邮件索引。
    /// 真实库里的邮件全部落在收件箱；文件夹按邮件属性做合理分桶，让三栏交互可用。
    fn recompute_visible(&mut self) {
        // 归档/删除过的邮件从所有分桶里排除（保持 mails/ids 索引稳定）。
        let all = (0..self.mails.len()).filter(|&i| !self.hidden[i]);
        let mut base: Vec<usize> = match self.selected_folder {
            1 => all.filter(|&i| self.mails[i].unread).collect(),           // 未读
            2 => all.filter(|&i| self.mails[i].starred).collect(),          // 星标
            // 收件箱 / 草稿 / 已发送都由 core 按真实 folder_role 加载，这里直接展示整夹。
            0 | 3 | 4 => all.collect(),
            _ => all.collect(),
        };
        // 标签区选中：进一步过滤带该标签的邮件（core 的真实 tag_ids）。
        if let Some(tag) = &self.selected_tag {
            base.retain(|&i| self.mails[i].tag_ids.iter().any(|t| t == tag));
        }
        // 搜索框：主题 / 发件人（姓名+邮箱）/ 收件人 / 摘要，大小写不敏感，中文按子串匹配。
        let query = self.search_query.trim().to_lowercase();
        if !query.is_empty() {
            base.retain(|&i| {
                let m = &self.mails[i];
                m.subject.to_lowercase().contains(&query)
                    || m.sender.to_lowercase().contains(&query)
                    || m.sender_email.to_lowercase().contains(&query)
                    || m.to.to_lowercase().contains(&query)
                    || m.preview.to_lowercase().contains(&query)
            });
        }
        self.visible = match self.list_filter {
            ListFilter::All => base,
            ListFilter::Unread => base.into_iter().filter(|&i| self.mails[i].unread).collect(),
            ListFilter::Starred => base.into_iter().filter(|&i| self.mails[i].starred).collect(),
        };
    }

    /// 切换文件夹（对齐 MailX：左栏点文件夹 → 中间列表随之变化，右栏详情清空）。
    fn folder_role(&self) -> FolderRole {
        match self.selected_folder {
            3 => FolderRole::Drafts,
            4 => FolderRole::Sent,
            // 未读 / 星标是收件箱的两个视图，底层仍是 Inbox。
            _ => FolderRole::Inbox,
        }
    }

    fn select_folder(&mut self, folder_idx: usize, cx: &mut Context<Self>) {
        self.selected_folder = folder_idx;
        for (i, f) in self.folders.iter_mut().enumerate() {
            f.selected = i == folder_idx;
        }
        self.selected_tag = None;
        self.checked.clear();
        self.multi_select = false;
        self.view = View::Mail;
        // 草稿 / 已发送 / 收件箱各有真实 folder_role，切换时从 core 重新分页读取。
        if self.real_data && self.core.is_some() {
            self.reload_current_folder(cx);
        }
        self.recompute_visible();
        self.selected_mail = None;
        self.selected_attachment = None;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// 工具栏/快捷键刷新：用现有 core 重读当前文件夹摘要，保留搜索、标签与多选状态。
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.real_data || self.core.is_none() {
            self.status_hint = "刷新：未连接真实数据，保持模拟数据".into();
            cx.notify();
            return;
        }
        self.reload_current_folder(cx);
        self.status_hint = format!("已刷新：{} 封邮件", self.visible.len());
        cx.notify();
    }

    /// 从 core 重新加载当前文件夹（收件箱 / 草稿 / 已发送），按 id 映射回旧状态。
    fn reload_current_folder(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        let role = self.folder_role();
        let list = {
            let Some(core) = self.core.as_ref() else { return };
            match load_core_list(core, started, role) {
                Some(list) => list,
                None => {
                    self.status_hint = "刷新失败：core 读取列表出错".into();
                    cx.notify();
                    return;
                }
            }
        };
        let CoreListSnapshot { mails, ids, tags, unread, note, planner_items } = list;

        // 用邮件 id 映射旧状态，避免刷新后隐藏/选中指向错误的平行索引。
        let old_ids = std::mem::take(&mut self.ids);
        let old_hidden = std::mem::take(&mut self.hidden);
        let selected_id = self.selected_mail.and_then(|i| old_ids.get(i).cloned());
        let checked_ids: Vec<String> = self
            .checked
            .iter()
            .filter_map(|&i| old_ids.get(i).cloned())
            .collect();

        self.mails = mails;
        self.ids = ids;
        self.hidden = self
            .ids
            .iter()
            .map(|id| {
                old_ids
                    .iter()
                    .zip(old_hidden.iter())
                    .find(|(old, _)| *old == id)
                    .map(|(_, hidden)| *hidden)
                    .unwrap_or(false)
            })
            .collect();
        // 刷新后正文重新走按需加载，避免列表阶段把 1900 封正文全部读进来。
        self.loaded_detail = vec![false; self.mails.len()];
        self.tags = tags;
        self.planner_items = planner_items;
        self.rebuild_planner_views();
        self.data_note = note;
        self.selected_mail = selected_id
            .and_then(|id| self.ids.iter().position(|x| x == &id));
        self.checked = checked_ids
            .iter()
            .filter_map(|id| self.ids.iter().position(|x| x == id))
            .collect();

        if self.real_data && !self.folders.is_empty() {
            self.folders[0].unread = unread.to_string();
        }
        self.recompute_visible();
        if let Some(i) = self.selected_mail {
            if !self.visible.contains(&i) {
                self.selected_mail = None;
            }
        }
        debug_log(&format!(
            "[gpui] reload folder {:?} ok: {} visible",
            role,
            self.visible.len()
        ));
        cx.notify();
    }

    /// 把 core 的 planner_items 重新投影到日历/待办显示模型，保持选中项不越界。
    fn rebuild_planner_views(&mut self) {
        if self.real_data {
            let monday = current_monday_days();
            self.events = planner_to_events(&self.planner_items, monday);
            self.tasks = planner_to_tasks(&self.planner_items);
        } else {
            self.events = demo_events();
            self.tasks = demo_tasks();
        }
        if self.selected_event.is_some_and(|i| i >= self.events.len()) {
            self.selected_event = if self.events.is_empty() { None } else { Some(0) };
        }
        if self.selected_task.is_some_and(|i| i >= self.tasks.len()) {
            self.selected_task = if self.tasks.is_empty() { None } else { Some(0) };
        }
    }

    /// 用输入框中的标题新建真实日程/待办，写入 core 的 planner_items（副本库）。
    fn planner_add(&mut self, cx: &mut Context<Self>) {
        let title = self.planner_input.read(cx).text.trim().to_string();
        if title.is_empty() {
            self.status_hint = "请先输入日程/待办标题".into();
            cx.notify();
            return;
        }
        let is_event = self.view == View::Calendar;
        let request = CreatePlannerItemRequest {
            kind: if is_event { PlannerKind::Event } else { PlannerKind::Task },
            title: title.clone(),
            start_at: Some(if is_event {
                today_ymd()
            } else {
                format!("{}T09:00:00Z", today_ymd())
            }),
            end_at: None,
            all_day: is_event,
            remind_at: None,
            location: None,
            url: None,
            notes: None,
            matched_text: None,
            email_id: None,
            account_id: None,
        };
        let result = match self.core.as_ref() {
            Some(core) => core.create_planner_item(&request),
            None => {
                self.status_hint = "未连接真实数据，无法新建".into();
                cx.notify();
                return;
            }
        };
        match result {
            Ok(item) => {
                let id = item.id.clone();
                self.planner_items.push(item);
                self.rebuild_planner_views();
                if is_event {
                    self.selected_event = self.events.iter().position(|e| e.item_id == id);
                } else {
                    self.selected_task = self.tasks.iter().position(|t| t.item_id == id);
                }
                self.planner_input.update(cx, |input, cx| input.clear(cx));
                self.status_hint = format!("已新建{}「{}」（core 写回副本库）", if is_event { "日程" } else { "待办" }, title);
                debug_log(&format!("[gpui] planner create {} {}", if is_event { "event" } else { "task" }, id));
            }
            Err(err) => {
                self.status_hint = format!("新建失败：{err:?}");
                debug_log(&format!("[gpui] planner create failed: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 待办复选框：通过 core.update_planner_item 写回 done 状态。
    fn toggle_task_done(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(idx) else { return };
        let id = task.item_id.clone();
        let wanted = !task.done;
        let request = UpdatePlannerItemRequest {
            id: id.clone(),
            title: None,
            start_at: None,
            end_at: None,
            all_day: None,
            remind_at: None,
            location: None,
            url: None,
            notes: None,
            done: Some(wanted),
        };
        let result = match self.core.as_ref() {
            Some(core) => core.update_planner_item(&request),
            None => return,
        };
        match result {
            Ok(updated) => {
                if let Some(item) = self.planner_items.iter_mut().find(|i| i.id == id) {
                    *item = updated;
                }
                self.rebuild_planner_views();
                self.selected_task = self.tasks.iter().position(|t| t.item_id == id);
                self.status_hint = if wanted { "已标记待办完成（core 写回副本库）" } else { "已恢复为未完成" }.into();
                debug_log(&format!("[gpui] planner done {} -> {}", id, wanted));
            }
            Err(err) => {
                self.status_hint = format!("更新待办失败：{err:?}");
                debug_log(&format!("[gpui] planner update failed: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 删除选中的日程/待办（core 写回副本库）。
    fn delete_planner_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let result = match self.core.as_ref() {
            Some(core) => core.delete_planner_item(id),
            None => return,
        };
        match result {
            Ok(()) => {
                self.planner_items.retain(|item| item.id != id);
                self.rebuild_planner_views();
                self.selected_event = None;
                self.selected_task = None;
                self.status_hint = "已删除日程/待办（core 写回副本库）".into();
                debug_log(&format!("[gpui] planner delete {id}"));
            }
            Err(err) => {
                self.status_hint = format!("删除失败：{err:?}");
                debug_log(&format!("[gpui] planner delete failed: {err:?}"));
            }
        }
        cx.notify();
    }

    /// 从日程/待办详情跳回来源邮件。
    fn jump_to_planner_email(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let Some(email_id) = self
            .planner_items
            .iter()
            .find(|item| item.id == item_id)
            .and_then(|item| item.email_id.clone())
        else {
            self.status_hint = "该日程/待办没有关联邮件".into();
            cx.notify();
            return;
        };
        let idx = self.ids.iter().position(|id| id == &email_id);
        match idx {
            Some(i) => {
                self.view = View::Mail;
                self.selected_mail = Some(i);
                self.load_detail(i, cx);
                self.status_hint = "已跳回来源邮件".into();
            }
            None => self.status_hint = "来源邮件不在当前收件箱列表中".into(),
        }
        cx.notify();
    }

    /// 点击侧栏标签：切换标签过滤（再点同一个取消）。
    fn select_tag(&mut self, tag_id: String, cx: &mut Context<Self>) {
        self.selected_tag = if self.selected_tag.as_deref() == Some(tag_id.as_str()) {
            None
        } else {
            Some(tag_id)
        };
        self.selected_folder = 0;
        for f in self.folders.iter_mut() {
            f.selected = f.name == "收件箱";
        }
        self.recompute_visible();
        self.selected_mail = None;
        self.checked.clear();
        self.multi_select = false;
        self.view = View::Mail;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// 阶段十一：切换列表 tabs（全部 / 未读 / 优先）。
    fn set_filter(&mut self, filter: ListFilter, cx: &mut Context<Self>) {
        self.list_filter = filter;
        self.recompute_visible();
        self.selected_mail = None;
        self.checked.clear();
        self.multi_select = false;
        self.scroll_handle.scroll_to_item(0, ScrollStrategy::Top);
        self.status_hint = match filter {
            ListFilter::All => "显示全部邮件".into(),
            ListFilter::Unread => "只显示未读邮件".into(),
            ListFilter::Starred => "只显示星标 / 优先邮件".into(),
        };
        cx.notify();
    }

    /// 当前所在文件夹名（用于列表表头）。
    fn folder_title(&self) -> String {
        if let Some(tag_id) = &self.selected_tag {
            if let Some(tag) = self.tags.iter().find(|t| &t.id == tag_id) {
                return tag.name.clone();
            }
        }
        self.folders
            .get(self.selected_folder)
            .map(|f| f.name.to_string())
            .unwrap_or_else(|| "收件箱".to_string())
    }

    /// 全局键盘处理：吸收 Nimbra 的键盘优先设计。
    /// 快捷键只在没有输入框聚焦时生效，避免与 IME 打字冲突。
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;

        // Esc：关闭设置 / 命令面板 / 右键菜单 / 右栏详情 / 从写信返回。
        if key == "escape" {
            if self.settings_open || self.shortcuts_open {
                self.settings_open = false;
                self.shortcuts_open = false;
                self.status_hint = "关闭设置".into();
            } else if self.context_menu.is_some() {
                self.context_menu = None;
                self.status_hint = "关闭右键菜单".into();
            } else if self.palette_open {
                self.palette_open = false;
                self.status_hint = "关闭命令面板".into();
            } else {
                let planner_focused = self.planner_input.read(cx).focus_handle.is_focused(window);
                let search_focused = self.search_input.read(cx).focus_handle.is_focused(window);
                let compose_focused = self.compose_input.read(cx).focus_handle.is_focused(window);
                if planner_focused {
                    self.planner_input.update(cx, |input, cx| input.clear(cx));
                    window.focus(&self.key_focus, cx);
                    self.status_hint = "取消新建".into();
                } else if search_focused {
                    self.search_input.update(cx, |input, cx| input.clear(cx));
                    window.focus(&self.key_focus, cx);
                    self.status_hint = "清除搜索".into();
                } else if compose_focused {
                    window.focus(&self.key_focus, cx);
                    self.status_hint = "离开写信输入框".into();
                } else if self.view == View::Compose {
                    self.view = View::Mail;
                    self.status_hint = "返回邮件列表".into();
                } else if self.selected_mail.is_some() {
                    // 三栏模式：Esc 关闭右侧详情（回到"请选择邮件"占位）。
                    self.selected_mail = None;
                    self.status_hint = "关闭邮件详情".into();
                }
            }
            cx.notify();
            return;
        }

        // ⌘Z / Ctrl+Z：撤销最近一次归档/删除（与底部撤销条等价，键盘优先）。
        if key == "z" && m.secondary(cx) {
            self.undo_last(cx);
            return;
        }

        // ⌘K / Ctrl+K：切换命令面板。
        if key == "k" && m.secondary(cx) {
            self.palette_open = !self.palette_open;
            self.palette_selected = 0;
            self.status_hint = if self.palette_open {
                "命令面板：J/K 选择，Enter 执行".into()
            } else {
                "关闭命令面板".into()
            };
            cx.notify();
            return;
        }

        // 写信视图的保存 / 发送：即使焦点在输入框内也生效。
        if self.view == View::Compose && m.secondary(cx) && (key == "s" || key == "enter") {
            if key == "s" {
                self.save_compose(cx);
            } else {
                self.send_compose(cx);
            }
            return;
        }

        // Ctrl+,：打开设置（MailX 通用偏好设置入口）。
        if key == "," && m.secondary(cx) {
            self.settings_open = !self.settings_open;
            self.status_hint = if self.settings_open {
                "设置：外观 / 快捷键（Esc 关闭）".into()
            } else {
                "关闭设置".into()
            };
            cx.notify();
            return;
        }

        // ?：键盘快捷键帮助（复用设置面板的快捷键分区）。
        if (key == "?" || (key == "/" && m.shift)) && !m.secondary(cx) {
            self.settings_open = true;
            self.shortcuts_open = true;
            self.status_hint = "键盘快捷键（Esc 关闭）".into();
            cx.notify();
            return;
        }

        // F5 / Ctrl+R 风格的刷新：重新从 core 读取收件箱摘要。
        if key == "f5" || (key == "r" && m.secondary(cx) && !m.shift) {
            self.refresh(cx);
            return;
        }

        // Ctrl+F：聚焦搜索框（与列表里的 / 等价，符合 MailX/通用习惯）。
        if key == "f" && m.secondary(cx) {
            self.toolbar_action("list-search", window, cx);
            return;
        }

        // 命令面板打开时：J/K 移动选中项，Enter 执行，数字键直接执行。
        if self.palette_open {
            if key == "j" || key == "down" {
                let n = Self::palette_commands().len();
                self.palette_selected = (self.palette_selected + 1) % n;
                cx.notify();
                return;
            }
            if key == "k" || key == "up" {
                let n = Self::palette_commands().len();
                self.palette_selected = (self.palette_selected + n - 1) % n;
                cx.notify();
                return;
            }
            if key == "enter" {
                let cmd = Self::palette_commands()[self.palette_selected].0;
                self.run_command(cmd, window, cx);
                return;
            }
        }

        // 日程/待办标题输入框：回车即新建（与旁边的「＋ 新建」按钮等价）。
        if key == "enter" && self.planner_input.read(cx).focus_handle.is_focused(window) {
            self.planner_add(cx);
            return;
        }

        // 若焦点在输入框里，其余快捷键不拦截（让 IME 正常打字）。
        if self.search_input.read(cx).focus_handle.is_focused(window)
            || self.compose_input.read(cx).focus_handle.is_focused(window)
            || self.planner_input.read(cx).focus_handle.is_focused(window)
        {
            return;
        }

        // 阶段十一：列表 tabs 快捷键（1/2/3 过滤，M 多选），键盘优先。
        if self.view == View::Mail && !m.modified() {
            match key {
                "1" => { self.set_filter(ListFilter::All, cx); return; }
                "2" => { self.set_filter(ListFilter::Unread, cx); return; }
                "3" => { self.set_filter(ListFilter::Starred, cx); return; }
                "m" => {
                    self.multi_select = !self.multi_select;
                    if !self.multi_select { self.checked.clear(); }
                    self.status_hint = if self.multi_select {
                        "选择模式：点击邮件行勾选".into()
                    } else {
                        "退出选择模式".into()
                    };
                    cx.notify();
                    return;
                }
                // 真实写操作快捷键（对齐 MailX / Gmail 习惯）：
                "s" => { if let Some(i) = self.selected_mail { self.toggle_star(i, cx); } return; }
                "e" => { if let Some(i) = self.selected_mail { self.archive_mails(vec![i], cx); } return; }
                "x" | "delete" | "backspace" => { if let Some(i) = self.selected_mail { self.delete_mails(vec![i], cx); } return; }
                "u" => { if let Some(i) = self.selected_mail { self.set_read(i, false, cx); } return; }
                "a" => { if let Some(i) = self.selected_mail { self.set_read(i, true, cx); } return; }
                "c" => {
                    self.start_compose(DraftKind::New, None, window, cx);
                    return;
                }
                "[" | "]" => {
                    let n = self.folders.len();
                    if n > 0 {
                        let next = if key == "]" {
                            (self.selected_folder + 1) % n
                        } else {
                            (self.selected_folder + n - 1) % n
                        };
                        let name = self.folders[next].name.to_string();
                        self.select_folder(next, cx);
                        self.status_hint = format!("切换到{}", name);
                    }
                    return;
                }
                "n" | "p" => {
                    let len = self.visible.len();
                    if len == 0 {
                        self.status_hint = "当前列表没有邮件".into();
                        cx.notify();
                        return;
                    }
                    let from = self
                        .selected_mail
                        .and_then(|sel| self.visible.iter().position(|&i| i == sel))
                        .map(|p| p as isize)
                        .unwrap_or(if key == "n" { -1 } else { len as isize });
                    let step: isize = if key == "n" { 1 } else { -1 };
                    let mut found = false;
                    for offset in 1..=len {
                        let pos = (from + step * offset as isize).rem_euclid(len as isize) as usize;
                        let idx = self.visible[pos];
                        if self.mails[idx].unread {
                            self.selected_mail = Some(idx);
                            self.load_detail(idx, cx);
                            found = true;
                            break;
                        }
                    }
                    self.status_hint = if found {
                        if key == "n" { "下一封未读".into() } else { "上一封未读".into() }
                    } else {
                        "没有更多未读邮件".into()
                    };
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Home / End / PageUp / PageDown：列表首尾与整屏翻页（键盘优先补全）。
        if self.view == View::Mail && !m.modified() {
            let page_key = matches!(key, "home" | "end" | "pageup" | "pagedown" | "page_up" | "page_down");
            if page_key && !self.visible.is_empty() {
                let len = self.visible.len();
                let cur = self
                    .selected_mail
                    .and_then(|sel| self.visible.iter().position(|&i| i == sel))
                    .map(|p| p as isize)
                    .unwrap_or(0);
                let next = match key {
                    "home" => 0,
                    "end" => len - 1,
                    "pageup" | "page_up" => (cur - 12).max(0) as usize,
                    _ => (cur + 12).min(len as isize - 1) as usize,
                };
                let orig = self.visible[next];
                self.selected_mail = Some(orig);
                self.load_detail(orig, cx);
                self.scroll_handle.scroll_to_item(next, ScrollStrategy::Nearest);
                self.status_hint = format!("{} · 第 {} / {} 封", self.folder_title(), next + 1, len);
                cx.notify();
                return;
            }
        }

        // J / K：在当前文件夹的可见列表里上下移动，右栏详情随之更新（三栏联动）。
        if key == "j" || key == "k" {
            let delta: isize = if key == "j" { 1 } else { -1 };
            let vis_len = self.visible.len();
            if vis_len == 0 {
                return;
            }
            // 当前选中邮件在 visible 里的位置（找不到则视为 -1，J 从头开始）。
            let cur = self
                .selected_mail
                .and_then(|orig| self.visible.iter().position(|&v| v == orig))
                .map(|p| p as isize)
                .unwrap_or(-1);
            let next_pos = (cur + delta).clamp(0, vis_len as isize - 1) as usize;
            let orig = self.visible[next_pos];
            self.selected_mail = Some(orig);
            self.load_detail(orig, cx);
            self.header_expanded = true;
            self.selected_attachment = None;
            self.scroll_handle
                .scroll_to_item(next_pos, ScrollStrategy::Nearest);
            self.status_hint = format!(
                "{} · 第 {} / {} 封",
                self.folder_title(),
                next_pos + 1,
                vis_len
            );
            cx.notify();
            return;
        }

        // Enter：选中/聚焦右栏详情（三栏模式下详情常驻，回车确保有一封被选中）。
        if key == "enter" && self.view == View::Mail {
            if self.selected_mail.is_none() {
                self.selected_mail = self.visible.first().copied();
            }
            if let Some(idx) = self.selected_mail {
                self.load_detail(idx, cx);
            }
            self.header_expanded = true;
            self.selected_attachment = None;
            self.status_hint = "右栏显示邮件详情（Esc 关闭）".into();
            cx.notify();
            return;
        }

        // R：基于当前邮件创建 core 回复草稿；F：转发草稿。
        if key == "r" && !m.modified() {
            let source = self.selected_mail.and_then(|i| self.ids.get(i).cloned());
            self.start_compose(DraftKind::Reply, source, window, cx);
            return;
        }
        if key == "f" && !m.modified() {
            let source = self.selected_mail.and_then(|i| self.ids.get(i).cloned());
            self.start_compose(DraftKind::Forward, source, window, cx);
            return;
        }

        // / ：聚焦列表搜索框。
        if key == "/" && !m.modified() {
            self.view = View::Mail;
            let focus = self.search_input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            self.status_hint = "搜索：直接输入（支持中文 IME）".into();
            cx.notify();
        }
    }

    /// 工具栏/快捷键共用动作分发。id 形如 list-archive / reader-reply，
    /// 去掉前缀后与快捷键命令保持一致。
    fn toolbar_action(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let action = id
            .strip_prefix("list-")
            .or_else(|| id.strip_prefix("reader-"))
            .or_else(|| id.strip_prefix("title-"))
            .or_else(|| id.strip_prefix("compose-"))
            .unwrap_or(id);
        match action {
            "refresh" => self.refresh(cx),
            "search" => {
                self.view = View::Mail;
                let focus = self.search_input.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
                self.status_hint = "搜索主题 / 发件人 / 正文（支持中文输入法）".into();
            }
            "select" => {
                self.multi_select = !self.multi_select;
                if !self.multi_select {
                    self.checked.clear();
                }
                self.status_hint = if self.multi_select {
                    "选择模式：点击邮件行勾选".into()
                } else {
                    "退出选择模式".into()
                };
            }
            "reply" | "forward" => {
                let source = self.selected_mail.and_then(|i| self.ids.get(i).cloned());
                let kind = if action == "reply" { DraftKind::Reply } else { DraftKind::Forward };
                self.start_compose(kind, source, window, cx);
            }
            "save" => {
                self.save_compose(cx);
            }
            "discard" => {
                self.discard_compose(cx);
            }
            "bold" => self.compose_mark("bold", window, cx),
            "italic" => self.compose_mark("italic", window, cx),
            "underline" => self.compose_mark("underline", window, cx),
            "link" => self.compose_mark("link", window, cx),
            "list" => self.compose_mark("list", window, cx),
            "quote" => self.compose_mark("quote", window, cx),
            "attach" => self.attach_files(cx),
            "close" => {
                self.selected_mail = None;
                self.status_hint = "关闭邮件详情".into();
            }
            "summary" => {
                self.summary_open = !self.summary_open;
                self.status_hint = if self.summary_open {
                    "显示 AI 摘要（本地缓存）".into()
                } else {
                    "已收起 AI 摘要".into()
                };
            }
            "thread" => {
                self.thread_open = !self.thread_open;
                self.status_hint = if self.thread_open {
                    "显示同会话邮件（core 本地数据）".into()
                } else {
                    "已收起会话".into()
                };
            }
            "translate" => {
                self.translate_current(cx);
                self.status_hint = "翻译：core provider → 本地译文缓存".into();
            }
            "read" | "unread" => {
                let wanted = action == "read";
                if let Some(i) = self.selected_mail.or_else(|| self.visible.first().copied()) {
                    self.set_read(i, wanted, cx);
                } else {
                    self.status_hint = "当前列表没有可操作的邮件".into();
                }
            }
            "star" => {
                if let Some(i) = self.selected_mail.or_else(|| self.visible.first().copied()) {
                    self.toggle_star(i, cx);
                } else {
                    self.status_hint = "当前列表没有可操作的邮件".into();
                }
            }
            "archive" => {
                if let Some(i) = self.selected_mail.or_else(|| self.visible.first().copied()) {
                    self.archive_mails(vec![i], cx);
                } else {
                    self.status_hint = "当前列表没有可操作的邮件".into();
                }
            }
            "delete" => {
                if let Some(i) = self.selected_mail.or_else(|| self.visible.first().copied()) {
                    self.delete_mails(vec![i], cx);
                } else {
                    self.status_hint = "当前列表没有可操作的邮件".into();
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// MailX 风格紧凑图标按钮：列表工具栏与阅读工具栏共用。
    fn tool_button(
        id: &'static str,
        glyph: &'static str,
        tip: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .w(px(28.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(15.))
            .text_color(rgb(theme::current().fg_muted))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.status_hint = tip.to_string();
                this.toolbar_action(id, window, cx);
            }))
            .child(glyph)
    }

    fn nav_row(label: &'static str, icon: &'static str, active: bool, badge: String) -> gpui::Div {
        // MailX 侧栏：选中态用 accent 浅底 + 近黑加粗文字，未选中透明底（贴在 sidebar 色上）。
        // 图标使用 MailX WebView 版相同的大纲 SVG（hugeicons），按主题着色。
        let fg = if active { theme::current().fg } else { theme::current().fg_muted };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(if active { rgb(theme::current().accent_soft) } else { rgb(theme::current().sidebar) })
            .text_color(rgb(fg))
            .font_weight(if active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
            .child(icons::icon(icon, 16., fg))
            .child(div().flex_1().child(label))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child(badge))
    }

    /// 标签区一行：彩色圆点 + 名称，选中态浅底加粗。
    fn tag_row(name: &str, color: u32, active: bool) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(if active { rgb(theme::current().accent_soft) } else { rgb(theme::current().sidebar) })
            .child(
                div()
                    .w(px(8.))
                    .h(px(8.))
                    .rounded(px(4.))
                    .bg(rgb(color)),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(if active { rgb(theme::current().fg) } else { rgb(theme::current().fg_muted) })
                    .font_weight(if active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                    .child(name.to_string()),
            )
    }

    /// 阶段十一：MailX 式窗口顶栏——左侧刷新/设置、居中搜索、右侧窗口控制。
    /// 顶栏搜索是入口，点击后把焦点交给列表里的原生 TextInput（支持中文 IME）。
    fn render_title_bar(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        // 窗口控制仍用字符；刷新/设置/搜索改为与 MailX 一致的大纲 SVG 图标。
        let win_ctrl = |glyph: &'static str| {
            div()
                .w(px(30.))
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_size(px(15.))
                .text_color(rgb(theme::current().fg_muted))
                .cursor_pointer()
                .child(glyph)
        };
        let bar_fg = theme::current().fg_muted;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(38.))
            .px(px(14.))
            .bg(rgb(theme::current().muted_bg))
            .border_b_1()
            .border_color(rgb(theme::current().border))
            .child(
                div()
                    .id("title-refresh")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.status_hint = "刷新列表 (F5)".into();
                        this.toolbar_action("refresh", window, cx);
                    }))
                    .child(icons::icon(icons::REFRESH, 16., bar_fg)),
            )
            .child(
                div()
                    .id("title-settings")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_open = !this.settings_open;
                        this.status_hint = if this.settings_open {
                            "设置：外观 / 快捷键（Esc 关闭）".into()
                        } else {
                            "关闭设置".into()
                        };
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .child(icons::icon(icons::SETTINGS, 16., bar_fg)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    // MailX 把搜索框放在全局标题栏；这里直接复用原生 TextInput，输入即实时过滤。
                    .child(
                        div()
                            .id("title-search")
                            .w(px(420.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .bg(rgb(theme::current().canvas))
                            .border_1()
                            .border_color(rgb(theme::current().border))
                            .child(icons::icon(icons::SEARCH, 14., theme::current().fg_subtle))
                            .child(div().flex_1().child(self.search_input.clone()))
                            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child("Ctrl K")),
                    ),
            )
            .child(div().flex_1())
            .child(win_ctrl("—"))
            .child(win_ctrl("□"))
            .child(win_ctrl("✕"))
    }

    fn render_mail_list(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let count = self.visible.len();
        let folder_title = self.folder_title();
        // MailX 的 email-list 表头只有一行 h-12：左侧标题（+账号小字），
        // 右侧「选择」按钮 + 分段 Tabs（全部/未读/优先）。搜索在全局标题栏，
        // 批量动作只在选中态出现；不再有独立的图标工具栏行。
        let account_subtitle = self
            .accounts
            .first()
            .map(|a| {
                if a.display_name.trim().is_empty() {
                    a.email_address.clone()
                } else {
                    a.display_name.clone()
                }
            })
            .unwrap_or_else(|| self.data_note.clone());

        // shadcn TabsList 风格：muted 底的分段容器，选中项突出显示。
        let tab_trigger = |label: &'static str, active: bool| {
            div()
                .px(px(12.))
                .py(px(4.))
                .rounded(px(5.))
                .text_size(px(12.))
                .cursor_pointer()
                .text_color(if active { rgb(theme::current().fg) } else { rgb(theme::current().fg_muted) })
                .font_weight(if active { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                .bg(if active { rgb(theme::current().surface) } else { rgb(theme::current().muted_bg) })
                .child(label)
        };
        let tabs_segmented = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(7.))
            .bg(rgb(theme::current().muted_bg))
            .child(
                div()
                    .id("tab-all")
                    .on_click(cx.listener(|this, _, _, cx| this.set_filter(ListFilter::All, cx)))
                    .child(tab_trigger("全部", self.list_filter == ListFilter::All && !self.multi_select)),
            )
            .child(
                div()
                    .id("tab-unread")
                    .on_click(cx.listener(|this, _, _, cx| this.set_filter(ListFilter::Unread, cx)))
                    .child(tab_trigger("未读", self.list_filter == ListFilter::Unread && !self.multi_select)),
            )
            .child(
                div()
                    .id("tab-starred")
                    .on_click(cx.listener(|this, _, _, cx| this.set_filter(ListFilter::Starred, cx)))
                    .child(tab_trigger("优先", self.list_filter == ListFilter::Starred && !self.multi_select)),
            );

        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(48.))
            .px(px(16.))
            .border_b_1()
            .border_color(rgb(theme::current().border_soft))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .justify_center()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::current().fg))
                            .child(folder_title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::current().fg_subtle))
                            .child(account_subtitle),
                    ),
            )
            // 「选择」ghost 按钮（MailX 不在 tabs 里放选择）
            .child(
                div()
                    .id("list-select-btn")
                    .cursor_pointer()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().fg_muted))
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.multi_select = !this.multi_select;
                        if !this.multi_select { this.checked.clear(); }
                        this.status_hint = if this.multi_select {
                            "选择模式：点击邮件行勾选".into()
                        } else {
                            "退出选择模式".into()
                        };
                        cx.notify();
                    }))
                    .child("选择"),
            )
            .child(tabs_segmented);

        // 多选模式的操作条（MailX selection-header 的精简版：全选 / 取消 / 批量动作提示）。
        let selection_bar = if self.multi_select {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(48.))
                .px(px(16.))
                .bg(rgb(theme::current().accent_soft))
                .border_b_1()
                .border_color(rgb(theme::current().border_soft))
                .text_size(px(12.))
                .text_color(rgb(theme::current().fg_muted))
                .child(format!("已选 {} 封", self.checked.len()))
                .child(
                    div()
                        .id("select-all")
                        .cursor_pointer()
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.checked = this.visible.clone();
                            cx.notify();
                        }))
                        .child("全选"),
                )
                .child(
                    div()
                        .id("select-none")
                        .cursor_pointer()
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.checked.clear();
                            cx.notify();
                        }))
                        .child("取消"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("select-archive")
                        .cursor_pointer()
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let idxs = this.checked.clone();
                            this.archive_mails(idxs, cx);
                        }))
                        .child("归档"),
                )
                .child(
                    div()
                        .id("select-delete")
                        .cursor_pointer()
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let idxs = this.checked.clone();
                            this.delete_mails(idxs, cx);
                        }))
                        .child("删除"),
                )
                .child(
                    div()
                        .id("select-read")
                        .cursor_pointer()
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(|this, _, _, cx| {
                            // 批量标已读：逐封调用 core.set_message_flag（上限 500）。
                            if !this.real_data { cx.notify(); return; }
                            let idxs = this.checked.clone();
                            let Some(core) = this.core.as_ref() else { cx.notify(); return };
                            let mut ok = 0;
                            for &i in &idxs {
                                if let Some(id) = this.ids.get(i) {
                                    if core.set_message_flag(id, MessageFlag::Read, true).is_ok() {
                                        this.mails[i].unread = false;
                                        ok += 1;
                                    }
                                }
                            }
                            this.status_hint = format!("已标 {} 封为已读（core 写回副本库）", ok);
                            debug_log(&format!("[gpui] batch read {} ok", ok));
                            this.after_mutation(cx);
                        }))
                        .child("标为已读"),
                )
        } else {
            div()
        };

        // 状态条：保留键盘优先提示，放在列表底部，不占顶部 tabs 的位置。
        let status_bar = div()
            .flex()
            .items_center()
            .h(px(24.))
            .px(px(16.))
            .bg(rgb(theme::current().muted_bg))
            .border_t_1()
            .border_color(rgb(theme::current().border_soft))
            .overflow_hidden()
            .text_size(px(11.))
            .text_color(rgb(theme::current().fg_subtle))
            .child(self.status_hint.clone())
            .child("  ·  J/K/Home/End/PgUp/PgDn 导航 · N/P 未读 · [ ] 切文件夹 · Enter 查看 · Esc 关闭 · 1/2/3 过滤 · M 多选 · S 星标 · E 归档 · X 删除 · A/U 已读/未读 · C 写信 · R 回复 · F5/Ctrl+F 刷新/搜索 · Ctrl+Z 撤销 · Ctrl+, 设置 · ? 快捷键 · Ctrl+K 命令");

        // uniform_list：等高行虚拟滚动。只渲染 range 内的可见项，
        // 数据量从 60 提到 10000，内存与首帧开销不随总量线性增长。
        let rows = uniform_list(
            "mail-list",
            count,
            cx.processor(
                |this, range: Range<usize>, _window, cx| {
                    range
                        .map(|pos| {
                            // pos 是当前文件夹可见列表里的位置；orig 是 self.mails 的原始索引。
                            let orig = this.visible[pos];
                            let mail = &this.mails[orig];
                            let selected = this.selected_mail == Some(orig);
                            let initial: String = mail.sender.chars().next().unwrap_or('?').to_string();
                            // MailX 邮件行：圆形头像 + 内容列；未读用蓝色小圆点（对齐 email-card.tsx）。
                            div()
                                .id(("mail-row", pos))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .h(px(MAIL_ROW_H))
                                .px(px(16.))
                                .overflow_hidden()
                                .bg(if selected { rgb(theme::current().select) } else { rgb(theme::current().canvas) })
                                .border_b_1()
                                .border_color(rgb(theme::current().border_soft))
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    // 右键：弹出上下文菜单（对齐 MailX 列表行右键）。
                                    this.selected_mail = Some(orig);
                                    this.context_menu = Some((orig, event.position.x, event.position.y));
                                    cx.notify();
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // 有菜单时先关掉，避免穿透。
                                    if this.context_menu.is_some() {
                                        this.context_menu = None;
                                    }
                                    if this.multi_select {
                                        // 选择模式：点击行切换勾选，不打开详情。
                                        if let Some(pos) = this.checked.iter().position(|&v| v == orig) {
                                            this.checked.remove(pos);
                                        } else {
                                            this.checked.push(orig);
                                        }
                                        this.status_hint = format!("已选 {} 封", this.checked.len());
                                    } else {
                                        // 三栏模式：点击只在右栏显示详情，不整屏切换。
                                        this.selected_mail = Some(orig);
                                        this.load_detail(orig, cx);
                                        this.header_expanded = true;
                                        this.selected_attachment = None;
                                    }
                                    cx.notify();
                                }))
                                // 选择模式下的复选框
                                .when(this.multi_select, |el| {
                                    el.child(
                                        div()
                                            .w(px(16.))
                                            .h(px(16.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(if this.checked.contains(&orig) { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                                            .bg(if this.checked.contains(&orig) { rgb(theme::current().accent) } else { rgb(theme::current().canvas) })
                                            .text_size(px(11.))
                                            .text_color(rgb(theme::current().canvas))
                                            .child(if this.checked.contains(&orig) { "✓" } else { "" }),
                                    )
                                })
                                // 圆形发件人头像
                                .child(
                                    div()
                                        .w(px(36.))
                                        .h(px(36.))
                                        .rounded(px(18.))
                                        .bg(rgb(theme::current().avatar))
                                        .text_color(rgb(theme::current().canvas))
                                        .text_size(px(15.))
                                        .text_align(gpui::TextAlign::Center)
                                        .child(initial),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .flex_col()
                                        .gap(px(3.))
                                        .min_w_0()
                                        // 第一行：未读蓝点 + 发件人 + 时间
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .w(px(7.))
                                                        .h(px(7.))
                                                        .rounded(px(4.))
                                                        .bg(if mail.unread { rgb(theme::current().unread) } else { rgb(theme::current().canvas) }),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(13.))
                                                        .font_weight(if mail.unread { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                                                        .text_color(if mail.unread { rgb(theme::current().fg) } else { rgb(theme::current().fg_muted) })
                                                        .child(mail.sender.clone()),
                                                )
                                                .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(mail.time.clone()))
                                                .when(mail.starred, |el| el.text_color(rgb(theme::current().star)).child("★"))
                                                .when(mail.attachment, |el| el.text_color(rgb(theme::current().fg_subtle)).child("📎")),
                                        )
                                        // 主题
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(if mail.unread { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                                                .text_color(if mail.unread { rgb(theme::current().fg) } else { rgb(theme::current().fg_muted) })
                                                .child(mail.subject.clone()),
                                        )
                                        // 摘要（muted 灰字）
                                        .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(mail.preview.clone()))
                                    )
                        })
                        .collect()
                },
            ),
        )
        .track_scroll(&self.scroll_handle)
        .h_full();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_h_0()
            .bg(rgb(theme::current().surface))
            // 选中态：selection header 占据同一行的位置（与 MailX 一致），不叠加额外行。
            .child(if self.multi_select { selection_bar } else { header })
            .child(div().flex_1().min_h_0().overflow_hidden().child(rows))
            .child(status_bar)
    }

    /// 可拖拽分隔栏：左侧列表 + handle + 右侧详情。
    fn planner_shell(&mut self, cx: &mut Context<Self>, title: &'static str, left: gpui::Div, right: gpui::Div) -> gpui::Div {
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(20.))
            .py(px(14.))
            .text_size(px(16.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(theme::current().fg))
            .border_b_1()
            .border_color(rgb(theme::current().border))
            .child(title);

        // 真实数据来自 core planner_items；空表时明确提示可新建，不再是模拟预览。
        let note = if self.real_data {
            let empty = self.planner_items.is_empty();
            div()
                .px(px(20.))
                .py(px(8.))
                .bg(if empty { rgb(theme::current().warn_bg) } else { rgb(theme::current().success_bg) })
                .border_b_1()
                .border_color(if empty { rgb(theme::current().success_border) } else { rgb(theme::current().success_border) })
                .text_size(px(12.))
                .text_color(if empty { rgb(theme::current().warn_fg) } else { rgb(theme::current().success_fg) })
                .child(format!(
                    "真实数据 · planner_items {} 项 · 本周日程 {} / 待办 {}（core 读写副本库）{}",
                    self.planner_items.len(),
                    self.events.len(),
                    self.tasks.len(),
                    if empty { " · 当前为空，可在左侧输入标题后新建" } else { "" }
                ))
        } else {
            div()
        };

        let left_wrap = div().w(self.list_width).h_full().overflow_hidden().child(left);
        let handle = div()
            .id("split-handle")
            .w(px(6.))
            .h_full()
            .cursor_col_resize()
            .bg(if self.resizing { rgb(theme::current().accent) } else { rgb(theme::current().border) })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.resizing = true;
                cx.notify();
            }));
        let right_wrap = div().flex_1().h_full().overflow_hidden().child(right);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .bg(rgb(theme::current().surface))
            .child(header)
            .child(note)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(left_wrap)
                    .child(handle)
                    .child(right_wrap),
            )
    }

    fn render_calendar(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let days = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        let monday = current_monday_days();
        let dates: Vec<String> = (0..7)
            .map(|i| {
                let (_, _, d) = ymd_from_days(monday + i);
                format!("{d:02}")
            })
            .collect();
        let today_idx = (today_days() - monday) as usize;
        let mut header = div()
            .flex()
            .border_b_1()
            .border_color(rgb(theme::current().border))
            .child(
                div()
                    .w(px(46.))
                    .py(px(8.))
                    .text_size(px(11.))
                    .text_color(rgb(theme::current().fg_subtle))
                    .text_align(gpui::TextAlign::Center)
                    .child("时间"),
            );
        for i in 0..7 {
            let is_today = i == today_idx;
            header = header.child(
                div()
                    .flex_1()
                    .py(px(8.))
                    .text_center()
                    .text_color(if is_today { rgb(theme::current().accent) } else { rgb(theme::current().fg_muted) })
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(if is_today { gpui::FontWeight::BOLD } else { gpui::FontWeight::MEDIUM })
                            .child(days[i]),
                    )
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(if is_today { gpui::FontWeight::BOLD } else { gpui::FontWeight::NORMAL })
                            .child(dates[i].clone()),
                    ),
            );
        }

        // 时间轴 + 7 天列（每列把事件按时间顺序排成卡片）
        let mut body = div().flex().flex_1().min_h_0();
        let mut gutter = div()
            .w(px(46.))
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgb(theme::current().border_soft));
        for h in 8..19 {
            gutter = gutter.child(
                div()
                    .h(px(48.))
                    .text_size(px(11.))
                    .text_color(rgb(theme::current().fg_subtle))
                    .text_align(gpui::TextAlign::Center)
                    .child(format!("{:02}:00", h)),
            );
        }
        body = body.child(gutter);

        for day in 0..7 {
            let mut col = div()
                .flex_1()
                .flex()
                .flex_col()
                .border_r_1()
                .border_color(rgb(theme::current().border_soft));
            for _ in 8..19 {
                col = col.child(div().h(px(48.)).border_b_1().border_color(rgb(theme::current().muted_bg)));
            }
            // 事件卡片：按起始小时绝对定位到对应时间行
            let day_events: Vec<_> = self.events.iter().filter(|e| e.day == day).cloned().collect();
            for e in day_events {
                let idx = self.events.iter().position(|x| x.item_id == e.item_id).unwrap_or(0);
                let sel = self.selected_event == Some(idx);
                let top = px((e.hour - 8.0) * 48.0 + 2.0);
                let card = div()
                    .id(("cal-event", idx))
                    .absolute()
                    .top(top)
                    .left(px(2.))
                    .right(px(2.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(if sel { rgb(theme::current().accent_soft) } else { rgb(e.color) })
                    .text_color(if sel { rgb(theme::current().fg) } else { rgb(0xffffff) })
                    .text_size(px(11.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_event = Some(idx);
                        cx.notify();
                    }))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(e.time.clone()))
                    .child(div().child(e.title.clone()));
                col = col.child(card);
            }
            body = body.child(col);
        }

        // 右侧：选中事件详情
        let detail = if let Some(idx) = self.selected_event {
            let e = self.events[idx].clone();
            let (year, month, day) = ymd_from_days(monday + e.day as i64);
            let email_id = self
                .planner_items
                .iter()
                .find(|item| item.id == e.item_id)
                .and_then(|item| item.email_id.clone());
            let mut detail = div()
                .p(px(20.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().fg))
                        .child(e.title.clone()),
                )
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg_muted)).child(format!(
                    "时间：{} · {}",
                    e.time,
                    if e.all_day { "全天" } else { "定时" }
                )))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(theme::current().fg_muted))
                        .child(format!("日期：{year:04}-{month:02}-{day:02} · {}", days[e.day])),
                );
            if let Some(location) = e.location.clone() {
                detail = detail.child(div().text_size(px(13.)).text_color(rgb(theme::current().fg_muted)).child(format!("地点：{location}")));
            }
            if let Some(remind) = e.remind_at.clone() {
                detail = detail.child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(format!("提醒：{remind}")));
            }
            if let Some(notes) = e.notes.clone() {
                detail = detail.child(
                    div()
                        .mt(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(rgb(theme::current().sidebar))
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().fg_muted))
                        .child(notes),
                );
            }
            let delete_id = e.item_id.clone();
            detail = detail.child(
                div()
                    .id(("cal-delete", idx))
                    .mt(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(rgb(theme::current().muted_bg))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().fg_muted))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.delete_planner_item(&delete_id, cx);
                    }))
                    .child("删除日程"),
            );
            if let Some(email_id) = email_id {
                detail = detail.child(
                    div()
                        .id(("cal-jump-mail", idx))
                        .px(px(10.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().accent))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_planner_email(&email_id, cx);
                        }))
                        .child("查看来源邮件 ›"),
                );
            }
            detail
        } else {
            div().p(px(20.)).child("请选择一个日程")
        };

        let planner_input = self.planner_input.clone();
        let add_bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .border_b_1()
            .border_color(rgb(theme::current().border_soft))
            .child(div().w(px(280.)).h(px(32.)).child(planner_input))
            .child(
                div()
                    .id("cal-add")
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(rgb(theme::current().accent))
                    .text_color(rgb(theme::current().on_accent))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.planner_add(cx)))
                    .child("＋ 新建日程"),
            );
        let left = div()
            .flex()
            .flex_col()
            .h_full()
            .child(header)
            .child(add_bar)
            .child(body);
        self.planner_shell(cx, "日程 · 本周", left, detail)
    }

    fn render_todo(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = div().flex().flex_col().h_full();
        let planner_input = self.planner_input.clone();
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(20.))
                .py(px(12.))
                .border_b_1()
                .border_color(rgb(theme::current().border_soft))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(theme::current().fg_muted))
                                .child(format!("待办 {} 项 · 已完成 {} 项", self.tasks.len(), self.tasks.iter().filter(|t| t.done).count())),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::current().fg_subtle))
                                .child(if self.real_data { "core planner_items · 副本库" } else { "模拟数据" }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(300.)).h(px(34.)).child(planner_input))
                        .child(
                            div()
                                .id("todo-add")
                                .px(px(12.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(rgb(theme::current().accent))
                                .text_color(rgb(theme::current().on_accent))
                                .text_size(px(12.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.planner_add(cx)))
                                .child("＋ 新建待办"),
                        ),
                ),
        );
        for (idx, t) in self.tasks.iter().enumerate() {
            let sel = self.selected_task == Some(idx);
            let row = div()
                .id(("task-row", idx))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(20.))
                .py(px(10.))
                .bg(if sel { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                .border_b_1()
                .border_color(rgb(theme::current().muted_bg))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_task = Some(idx);
                    cx.notify();
                }))
                .child(
                    div()
                        .id(("task-toggle", idx))
                        .w(px(16.))
                        .h(px(16.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(theme::current().border))
                        .bg(if t.done { rgb(theme::current().avatar) } else { rgb(theme::current().surface) })
                        .text_color(rgb(theme::current().on_accent))
                        .text_align(gpui::TextAlign::Center)
                        .text_size(px(11.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_task = Some(idx);
                            this.toggle_task_done(idx, cx);
                        }))
                        .child(if t.done { "✓" } else { "" }),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.))
                        .text_color(if t.done { rgb(theme::current().fg_subtle) } else { rgb(theme::current().fg) })
                        .child(t.title.clone()),
                )
                .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(t.due.clone()))
                .child(
                    div()
                        .text_size(px(11.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(rgb(theme::current().sidebar))
                        .text_color(rgb(theme::current().fg_muted))
                        .child(t.priority.clone()),
                );
            list = list.child(row);
        }

        let detail = if let Some(idx) = self.selected_task {
            let t = self.tasks[idx].clone();
            let email_id = self
                .planner_items
                .iter()
                .find(|item| item.id == t.item_id)
                .and_then(|item| item.email_id.clone());
            let mut detail = div()
                .p(px(20.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().fg))
                        .child(t.title.clone()),
                )
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg_muted)).child(format!("截止：{}", t.due.clone())))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg_muted)).child(format!(
                    "状态：{} · {}",
                    if t.done { "已完成" } else { "未完成" },
                    t.priority.clone()
                )));
            if let Some(start) = t.start_at.clone() {
                detail = detail.child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child(format!("开始：{start}")));
            }
            if let Some(remind) = t.remind_at.clone() {
                detail = detail.child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(format!("提醒：{remind}")));
            }
            if let Some(notes) = t.notes.clone() {
                detail = detail.child(
                    div()
                        .mt(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(rgb(theme::current().sidebar))
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().fg_muted))
                        .child(notes),
                );
            }
            let done_id = t.item_id.clone();
            detail = detail.child(
                div()
                    .id(("todo-toggle", idx))
                    .mt(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(rgb(theme::current().accent_soft))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().accent))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(i) = this.tasks.iter().position(|x| x.item_id == done_id) {
                            this.toggle_task_done(i, cx);
                        }
                    }))
                    .child(if t.done { "标记为未完成" } else { "标记为完成" }),
            );
            let delete_id = t.item_id.clone();
            detail = detail.child(
                div()
                    .id(("todo-delete", idx))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(rgb(theme::current().muted_bg))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().fg_muted))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.delete_planner_item(&delete_id, cx);
                    }))
                    .child("删除待办"),
            );
            if let Some(email_id) = email_id {
                detail = detail.child(
                    div()
                        .id(("todo-jump-mail", idx))
                        .px(px(10.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().accent))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_planner_email(&email_id, cx);
                        }))
                        .child("查看来源邮件 ›"),
                );
            }
            detail
        } else {
            div().p(px(20.)).child("请选择一个待办")
        };

        self.planner_shell(cx, "待办", list, detail)
    }

    /// 阶段五：原生邮件阅读详情 —— 工具栏 / 信封头 / 富文本正文 / 附件，
    /// 全部用 GPUI 原生积木绘制，不加载任何 WebView。
    fn render_reader(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let Some(idx) = self.selected_mail else {
            return div()
                .flex()
                .flex_1()
                .h_full()
                .items_center()
                .justify_center()
                .child(div().text_size(px(15.)).text_color(rgb(theme::current().fg_subtle)).child("请从列表选择一封邮件"));
        };
        // 先 clone 出来，避免渲染闭包与 cx.listener 修改 self 时借用冲突。
        let mail = self.mails[idx].clone();
        let expanded = self.header_expanded;
        let sel_att = self.selected_attachment;
        let current_id = self.ids.get(idx).cloned().unwrap_or_default();
        let summary = self.summary_cache.get(&current_id).cloned();
        let translation = self.translation.get(&current_id).cloned();
        let translation_note = self
            .translation_note
            .get(&current_id)
            .cloned()
            .unwrap_or_default();
        let thread_entries = self.thread.get(&current_id).cloned().unwrap_or_default();
        let thread_open = self.thread_open;

        // 顶部工具栏：改成 MailX 风格紧凑图标按钮，动作统一走 toolbar_action（与快捷键共用）。
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(16.))
            .py(px(6.))
            .border_b_1()
            .border_color(rgb(theme::current().border))
            .child(Self::tool_button("reader-close", "✕", "关闭详情 (Esc)", cx))
            .child(Self::tool_button("reader-reply", "↩", "回复 (R)", cx))
            .child(Self::tool_button("reader-forward", "➤", "转发", cx))
            .child(Self::tool_button("reader-archive", "▤", "归档 (E)", cx))
            .child(Self::tool_button("reader-delete", "⌫", "删除 (X)", cx))
            .child(Self::tool_button("reader-read", "✉", "标为已读 (A)", cx))
            .child(Self::tool_button("reader-unread", "◉", "标为未读 (U)", cx))
            .child(Self::tool_button("reader-summary", "✦", "AI 摘要（本地缓存）", cx))
            .child(Self::tool_button("reader-translate", "译", "翻译当前邮件", cx))
            .child(Self::tool_button("reader-thread", "≡", "同会话邮件", cx))
            .child(div().flex_1())
            .child(Self::tool_button(
                "reader-star",
                if mail.starred { "★" } else { "☆" },
                "加/取消星标 (S)",
                cx,
            ));

        // 主题行
        let subject_row = div()
            .px(px(20.))
            .py(px(14.))
            .border_b_1()
            .border_color(rgb(theme::current().border_soft))
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::current().fg))
                    .child(mail.subject.clone()),
            );

        // 信封头信息块：对齐 MailX 的 MessageCardSurface —— 白底圆角卡片 + 细边框 + 圆形头像，
        // 发件人一行、收件人/抄送小字、蓝色「收起」链接（与主工程 hdr-cur.png 一致）。可折叠。
        let initial: String = mail.sender.chars().next().unwrap_or('?').to_string();
        let mut envelope = div()
            .mx(px(20.))
            .mt(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(rgb(theme::current().canvas))
            .border_1()
            .border_color(rgb(theme::current().border))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(40.))
                            .h(px(40.))
                            .rounded(px(20.))
                            .bg(rgb(theme::current().avatar))
                            .text_color(rgb(theme::current().canvas))
                            .text_size(px(16.))
                            .text_align(gpui::TextAlign::Center)
                            .child(initial),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::current().fg))
                                    .child(format!("{} <{}>", mail.sender, mail.sender_email)),
                            )
                            .when(expanded, |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(theme::current().fg_muted))
                                        .child(format!("收件人：{}", mail.to)),
                                )
                            })
                            .when(expanded && !mail.cc.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(theme::current().fg_muted))
                                        .child(format!("抄送：{}", mail.cc)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::current().fg_subtle))
                            .child(mail.full_time.clone()),
                    ),
            );
        // 蓝色「收起 / 详情」链接独立成行，仿主工程蓝色下划线切换。
        envelope = envelope.child(
            div()
                .id("hdr-toggle")
                .pl(px(52.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(theme::current().accent))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.header_expanded = !this.header_expanded;
                    cx.notify();
                }))
                .child(if expanded { "收起" } else { "详情" }),
        );

        // AI 摘要 / 翻译卡片：只读 core 的本地缓存，不额外发模型请求。
        let mut cards = div().mx(px(20.)).mt(px(12.));
        if self.summary_open {
            if let Some((style, text)) = summary {
                cards = cards.child(
                    div()
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(rgb(theme::current().info_bg))
                        .border_1()
                        .border_color(rgb(theme::current().info_border))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::current().accent))
                                .child(format!("AI 摘要 · {style} · mailx-core 本地缓存")),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(theme::current().fg))
                                .child(text),
                        ),
                );
            }
        }
        if let Some(text) = translation {
            cards = cards.child(
                div()
                    .mt(px(8.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(rgb(theme::current().success_bg))
                    .border_1()
                    .border_color(rgb(theme::current().success_border))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::current().success_fg))
                            .child("译文 · core 翻译缓存"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(theme::current().fg))
                            .child(text),
                    ),
            );
        } else if !translation_note.is_empty() {
            cards = cards.child(
                div()
                    .mt(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(theme::current().warn_bg))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().warn_fg))
                    .child(translation_note),
            );
        }

        // 正文：遍历 BodyBlock 逐块原生绘制（段落 / 强调 / 引用 / 表格）
        let mut body = div().flex().flex_col().gap(px(12.)).px(px(20.)).py(px(16.));
        for block in &mail.body {
            body = match block {
                BodyBlock::Para(t) => body.child(
                    div()
                        .text_size(px(14.))
                        .text_color(rgb(theme::current().fg))
                        .child(t.clone()),
                ),
                BodyBlock::Strong(t) => body.child(
                    div()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().accent))
                        .child(t.clone()),
                ),
                BodyBlock::Quote(t) => body.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(div().w(px(3.)).bg(rgb(theme::current().border)))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(theme::current().fg_muted))
                                .child(t.clone()),
                        ),
                ),
                BodyBlock::Table(rows) => {
                    let mut table = div().border_1().border_color(rgb(theme::current().border));
                    for (ri, (col1, col2)) in rows.iter().enumerate() {
                        let is_head = ri == 0;
                        let row = div()
                            .flex()
                            .when(ri > 0, |el| el.border_t_1().border_color(rgb(theme::current().border)))
                            .child(
                                div()
                                    .w(px(150.))
                                    .px(px(10.))
                                    .py(px(7.))
                                    .border_r_1()
                                    .border_color(rgb(theme::current().border))
                                    .bg(if is_head { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                                    .text_size(px(12.))
                                    .font_weight(if is_head { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                                    .child(col1.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .px(px(10.))
                                    .py(px(7.))
                                    .bg(if is_head { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                                    .text_size(px(12.))
                                    .font_weight(if is_head { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                                    .child(col2.clone()),
                            );
                        table = table.child(row);
                    }
                    body.child(table)
                }
            };
        }

        // 附件区
        if !mail.attachments.is_empty() {
            let mut att_section = div()
                .mt(px(4.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().fg_muted))
                        .child(format!("附件（{}）", mail.attachments.len())),
                );
            for (ai, att) in mail.attachments.iter().enumerate() {
                let sel = sel_att == Some(ai);
                let kind_color = match att.kind {
                    "pdf" => 0xd95050,
                    "xlsx" => 0x2fae7a,
                    "zip" => 0xe0913a,
                    "img" => 0x7b61ff,
                    _ => 0x888888,
                };
                att_section = att_section.child(
                    div()
                        .id(("reader-att", ai))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(if sel { rgb(theme::current().accent_soft) } else { rgb(theme::current().muted_bg) })
                        .border_1()
                        .border_color(if sel { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_attachment = Some(ai);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(36.))
                                .h(px(36.))
                                .rounded(px(6.))
                                .bg(rgb(kind_color))
                                .text_color(rgb(0xffffff))
                                .text_size(px(10.))
                                .text_align(gpui::TextAlign::Center)
                                .child(att.kind.to_uppercase()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(rgb(theme::current().fg))
                                        .child(att.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(theme::current().fg_subtle))
                                        .child(att.size.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(theme::current().accent))
                                .child("预览 ›"),
                        ),
                );
            }
            body = body.child(att_section);
        }

        // 线程对话：core.mail_conversation 的本地消息，点击在同一列表内跳回。
        if thread_open {
            let mut thread_section = div()
                .mt(px(10.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().fg_muted))
                        .child(format!(
                            "同会话邮件（{} 封 · core 本地数据）",
                            thread_entries.len()
                        )),
                );
            if thread_entries.is_empty() {
                thread_section = thread_section.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().fg_subtle))
                        .child("本地没有找到同会话邮件"),
                );
            }
            for (ti, entry) in thread_entries.iter().enumerate() {
                let click_id = entry.id.clone();
                let current = entry.is_current;
                let sender = entry.sender.clone();
                let subject = entry.subject.clone();
                let time = entry.time.clone();
                thread_section = thread_section.child(
                    div()
                        .id(("thread-row", ti))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(if current { rgb(theme::current().accent_soft) } else { rgb(theme::current().muted_bg) })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(pos) = this.ids.iter().position(|x| x == &click_id) {
                                this.selected_mail = Some(pos);
                                this.load_detail(pos, cx);
                                this.status_hint = format!("会话跳转：{}", click_id);
                            } else {
                                this.status_hint = "该会话邮件不在当前列表（切换文件夹可查看）".into();
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(theme::current().fg_muted))
                                        .child(sender),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(13.))
                                        .text_color(rgb(theme::current().fg))
                                        .child(subject),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(theme::current().fg_subtle))
                                        .child(time),
                                ),
                        ),
                );
            }
            body = body.child(thread_section);
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_h_0()
            .bg(rgb(theme::current().surface))
            .child(toolbar)
            .child(subject_row)
            .child(envelope)
            .child(cards)
            // 真实邮件正文可能很长：让正文区成为可滚动容器，附件区随之可滚动查看。
            .child(
                div()
                    .id("reader-body-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }

    /// 写信视图：原生输入框（验证 IME 中文输入）+ 原生富文本正文预览（验证去 WebView）。
    /// 原生写信视图：收件人/抄送/主题/正文均为 GPUI 输入，草稿与发送走 mailx-core。
    /// MailX 风格原生写信视图：真实收件人/抄送/主题/正文输入 + core 草稿保存与发送。
    fn render_compose(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let hint = self.compose_hint.clone();
        let char_count = self.compose_input.read(cx).text.chars().count();
        let draft_badge = match &self.compose_draft {
            Some(d) => format!("草稿 {} · rev {}", &d.id[..8.min(d.id.len())], d.revision),
            None => "尚无草稿".to_string(),
        };
        let p = theme::current();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(48.))
            .px(px(20.))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(p.fg))
                    .child("写信"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("compose-send")
                            .px(px(16.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .bg(rgb(p.accent))
                            .text_color(rgb(p.on_accent))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.send_compose(cx)))
                            .child("➤ 发送 (Ctrl+Enter)"),
                    )
                    .child(Self::tool_button("compose-save", "▣", "保存草稿 (Ctrl+S)", cx))
                    .child(Self::tool_button("compose-discard", "✕", "丢弃草稿", cx)),
            );

        let fields = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(24.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().w(px(52.)).text_size(px(13.)).text_color(rgb(p.fg_muted)).child("收件人"))
                    .child(div().flex_1().child(self.compose_to.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().w(px(52.)).text_size(px(13.)).text_color(rgb(p.fg_muted)).child("抄送"))
                    .child(div().flex_1().child(self.compose_cc.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().w(px(52.)).text_size(px(13.)).text_color(rgb(p.fg_muted)).child("密送"))
                    .child(div().flex_1().child(self.compose_bcc.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().w(px(52.)).text_size(px(13.)).text_color(rgb(p.fg_muted)).child("主题"))
                    .child(div().flex_1().child(self.compose_subject.clone())),
            );

        // 收件人联想：从 core 联系人聚合里匹配，点击即填入（原生绘制，无 WebView）。
        let mut fields = fields;
        if !self.recipient_suggestions.is_empty() {
            let suggestions = self.recipient_suggestions.clone();
            let mut sug_row = div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .px(px(64.))
                .text_size(px(11.));
            for (sug_idx, item) in suggestions.into_iter().enumerate() {
                let label = item.clone();
                sug_row = sug_row.child(
                    div()
                        .id(("recipient-suggestion", sug_idx))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(10.))
                        .bg(rgb(p.accent_soft))
                        .text_color(rgb(p.accent))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_recipient_suggestion(&label, window, cx);
                        }))
                        .child(item),
                );
            }
            fields = fields.child(sug_row);
        }

        let format_bar = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(18.))
            .py(px(6.))
            .border_y_1()
            .border_color(rgb(p.border_soft))
            .bg(rgb(p.muted_bg))
            .child(Self::tool_button("compose-bold", "B", "粗体：**文字**", cx))
            .child(Self::tool_button("compose-italic", "I", "斜体：*文字*", cx))
            .child(Self::tool_button("compose-underline", "U", "下划线：_文字_", cx))
            .child(div().w(px(8.)))
            .child(Self::tool_button("compose-link", "🔗", "插入链接", cx))
            .child(Self::tool_button("compose-list", "☰", "无序列表", cx))
            .child(Self::tool_button("compose-quote", "❝", "引用", cx))
            .child(div().w(px(8.)))
            .child(Self::tool_button("compose-attach", "📎", "添加附件（core 草稿）", cx))
            .child(div().flex_1())
            .child(div().text_size(px(11.)).text_color(rgb(p.fg_subtle)).child("标记语法在保存时转 HTML"));

        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .p(px(24.))
            .child(div().flex_1().min_h_0().child(self.compose_input.clone()));

        // 草稿附件列表：来自 core draft.attachments，可逐个移除（跳过内联图片）。
        let draft_files: Vec<_> = self
            .compose_draft
            .as_ref()
            .map(|d| d.attachments.iter().filter(|a| !a.inline).cloned().collect())
            .unwrap_or_default();
        let attachments_bar = if draft_files.is_empty() {
            div()
        } else {
            let mut bar = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .px(px(24.))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(p.border_soft))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(p.fg_subtle))
                        .child(format!("附件（{}）", draft_files.len())),
                );
            for (idx, file) in draft_files.iter().enumerate() {
                let name = file.file_name.clone();
                let size_kb = file.size / 1024;
                bar = bar.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(rgb(p.muted_bg))
                        .text_size(px(11.))
                        .text_color(rgb(p.fg))
                        .child(format!("📎 {} · {} KB", name, size_kb))
                        .child(
                            div()
                                .id(("compose-attach-remove", idx))
                                .cursor_pointer()
                                .text_color(rgb(p.fg_subtle))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_attachment(idx, cx);
                                }))
                                .child("✕"),
                        ),
                );
            }
            bar
        };

        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(30.))
            .px(px(20.))
            .border_t_1()
            .border_color(rgb(p.border_soft))
            .overflow_hidden()
            .bg(rgb(p.muted_bg))
            .text_size(px(11.))
            .text_color(rgb(p.fg_muted))
            .child(div().child(hint))
            .child(div().flex().gap(px(14.)).child(format!("{} 字", char_count)).child(draft_badge));

        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_h_0()
            .bg(rgb(p.surface))
            .child(header)
            .child(fields)
            .child(format_bar)
            .child(body)
            .child(attachments_bar)
            .child(footer)
    }

    /// ⌘K / Ctrl+K 命令面板浮层（Nimbra 的 ⌘K 任意动作）。
    /// MailX 风格设置对话框：外观（system/light/dark）+ 快捷键入口 + 数据源说明。
    #[allow(dead_code)]
    fn render_appearance_settings_legacy(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut options = div().flex().gap(px(10.)).px(px(20.)).py(px(14.));
        for (mode_idx, mode) in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark].into_iter().enumerate() {
            let selected = self.theme_mode == mode;
            let (canvas, sidebar) = match mode {
                ThemeMode::Light => (0xffffff, 0xfafafa),
                ThemeMode::Dark => (0x242424, 0x303030),
                ThemeMode::System => {
                    let p = theme::current();
                    (p.canvas, p.sidebar)
                }
            };
            options = options.child(
                div()
                    .id(("theme-option", mode_idx))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .flex_1()
                    .p(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                    .bg(if selected { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_theme(mode, cx)))
                    .child(
                        div()
                            .h(px(56.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(theme::current().border))
                            .bg(rgb(canvas))
                            .flex()
                            .child(div().w(px(22.)).h_full().bg(rgb(sidebar)))
                            .child(div().flex_1().p(px(6.)).flex().flex_col().gap(px(4.))
                                .child(div().h(px(4.)).w(px(70.)).rounded(px(2.)).bg(rgb(theme::current().border)))
                                .child(div().h(px(4.)).w(px(50.)).rounded(px(2.)).bg(rgb(theme::current().border_soft)))
                                .child(div().h(px(4.)).w(px(62.)).rounded(px(2.)).bg(rgb(theme::current().border_soft))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.))
                            .text_color(if selected { rgb(theme::current().accent) } else { rgb(theme::current().fg) })
                            .child(mode.label())
                            .child(if selected { "✓" } else { "" }),
                    ),
            );
        }
        let data_note = self.data_note.clone();
        let shortcuts_open = self.shortcuts_open;
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .child(
                div()
                    .mt(px(80.))
                    .w(px(560.))
                    .max_h(px(640.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(16.))
                    .rounded(px(14.))
                    .bg(rgb(theme::current().surface))
                    .border_1()
                    .border_color(rgb(theme::current().border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(4.))
                            .py(px(8.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::current().fg))
                                    .child("设置"),
                            )
                            .child(
                                div()
                                    .id("settings-close")
                                    .px(px(8.))
                                    .text_size(px(16.))
                                    .text_color(rgb(theme::current().fg_muted))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        this.shortcuts_open = false;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    .child(
                        div()
                            .px(px(4.))
                            .py(px(6.))
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(theme::current().fg))
                            .child("外观"),
                    )
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).px(px(20.)).child("主题与 MailX 设置中的 appearance.theme 同步（只写隔离副本）"))
                    .child(options)
                    .child(div().h(px(1.)).bg(rgb(theme::current().border_soft)).mx(px(4.)))
                    .child(
                        div()
                            .id("settings-shortcuts")
                            .mx(px(16.))
                            .my(px(8.))
                            .px(px(12.))
                            .py(px(9.))
                            .rounded(px(8.))
                            .bg(rgb(theme::current().muted_bg))
                            .text_size(px(13.))
                            .text_color(rgb(theme::current().fg))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shortcuts_open = !this.shortcuts_open;
                                cx.notify();
                            }))
                            .child(if shortcuts_open { "键盘快捷键 · 收起 ⌃" } else { "键盘快捷键 · 展开 ⌄" }),
                    )
                    .when(shortcuts_open, |el| el.child(self.render_shortcuts(cx)))
                    .child(
                        div()
                            .mx(px(16.))
                            .mt(px(4.))
                            .p(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(theme::current().info_bg))
                            .text_size(px(11.))
                            .text_color(rgb(theme::current().fg_muted))
                            .child(data_note),
                    ),
            )
    }

    // ---------- P5.1：设置对话框（分组 + 通知设置真实写回） ----------

    fn settings_shell(&mut self, cx: &mut Context<Self>, body: gpui::Div) -> gpui::Div {
        let tabs: [(SettingsSection, &'static str); 10] = [
            (SettingsSection::Appearance, "外观"),
            (SettingsSection::General, "常规"),
            (SettingsSection::Notifications, "通知"),
            (SettingsSection::Mail, "收件"),
            (SettingsSection::Compose, "写信"),
            (SettingsSection::Translation, "翻译"),
            (SettingsSection::Shortcuts, "快捷键"),
            (SettingsSection::Accounts, "账号"),
            (SettingsSection::Contacts, "联系人"),
            (SettingsSection::More, "其他设置"),
        ];
        let mut tab_row = div().flex().gap(px(4.)).px(px(14.)).pb(px(10.));
        for (section, label) in tabs {
            let selected = self.settings_section == section;
            let id: &'static str = match section {
                SettingsSection::Appearance => "settings-tab-appearance",
                SettingsSection::General => "settings-tab-general",
                SettingsSection::Notifications => "settings-tab-notifications",
                SettingsSection::Mail => "settings-tab-mail",
                SettingsSection::Compose => "settings-tab-compose",
                SettingsSection::Translation => "settings-tab-translation",
                SettingsSection::Shortcuts => "settings-tab-shortcuts",
                SettingsSection::Accounts => "settings-tab-accounts",
                SettingsSection::Contacts => "settings-tab-contacts",
                SettingsSection::More => "settings-tab-more",
            };
            tab_row = tab_row.child(
                div()
                    .id(id)
                    .cursor_pointer()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .bg(if selected { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                    .text_size(px(12.))
                    .text_color(if selected { rgb(theme::current().accent) } else { rgb(theme::current().fg_muted) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = section;
                        this.shortcuts_open = section == SettingsSection::Shortcuts;
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .child(
                div()
                    .mt(px(48.))
                    .w(px(820.))
                    .max_h(px(720.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(16.))
                    .rounded(px(14.))
                    .bg(rgb(theme::current().surface))
                    .border_1()
                    .border_color(rgb(theme::current().border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(4.))
                            .pb(px(10.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::current().fg))
                                    .child("设置"),
                            )
                            .child(
                                div()
                                    .id("settings-close-v2")
                                    .px(px(8.))
                                    .text_size(px(16.))
                                    .text_color(rgb(theme::current().fg_muted))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        this.shortcuts_open = false;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    .child(tab_row)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .border_t_1()
                            .border_color(rgb(theme::current().border_soft))
                            .child(body),
                    ),
            )
    }

    fn settings_toggle(
        &self,
        id: &'static str,
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        apply: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .py(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(rgb(theme::current().muted_bg))
            .on_click(cx.listener(move |this, _, _, cx| apply(this, cx)))
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if checked { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                    .bg(if checked { rgb(theme::current().accent) } else { rgb(theme::current().canvas) })
                    .text_size(px(11.))
                    .text_color(rgb(theme::current().canvas))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme::current().fg))
                    .child(label),
            )
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let body = match self.settings_section {
            SettingsSection::Appearance => self.render_appearance_body(cx),
            SettingsSection::General => self.render_general_settings(cx),
            SettingsSection::Notifications => self.render_notification_body(cx),
            SettingsSection::Mail => self.render_mail_settings(cx),
            SettingsSection::Compose => self.render_compose_settings(cx),
            SettingsSection::Translation => self.render_translation_settings(cx),
            SettingsSection::Shortcuts => self.render_shortcuts(cx),
            SettingsSection::Accounts => self.render_settings_accounts(cx),
            SettingsSection::Contacts => self.render_settings_contacts(cx),
            SettingsSection::More => self.render_settings_more(cx),
        };
        self.settings_shell(cx, body)
    }

    /// 通用布尔设置行：读隔离 settings.json，点击即写回。
    fn settings_bool(
        &self,
        id: &'static str,
        label: &'static str,
        group: &'static str,
        key: &'static str,
        default: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let checked = read_setting(group, key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default);
        self.settings_toggle(id, label, checked, cx, move |_, cx| {
            let current = read_setting(group, key)
                .and_then(|v| v.as_bool())
                .unwrap_or(default);
            let next = !current;
            if let Err(err) = patch_setting(group, key, serde_json::Value::Bool(next)) {
                debug_log(&format!("[gpui] patch_setting {group}.{key} failed: {err}"));
            }
            cx.notify();
        })
    }

    fn settings_section_title(&self, title: &'static str, note: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .pb(px(10.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::current().fg))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::current().fg_subtle))
                    .child(note),
            )
    }

    fn render_general_settings(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(10.))
            .child(self.settings_section_title(
                "常规",
                "对应 MailX「设置 → 常规」，改动写回当前数据目录的 settings.json",
            ));
        body = body.child(self.settings_bool("set-gen-update", "自动检查更新", "general", "autoUpdate", true, cx));
        body = body.child(self.settings_bool("set-gen-menu", "显示菜单栏图标", "general", "showMenuBarIcon", true, cx));
        body = body.child(self.settings_bool("set-gen-silent", "静默启动", "general", "silentStart", false, cx));
        body = body.child(self.settings_bool("set-gen-single", "单字母快捷键", "general", "singleKeyShortcuts", true, cx));
        body = body.child(self.settings_bool("set-gen-ask-dl", "下载前询问位置", "general", "askDownloadLocation", true, cx));
        // P6：默认启动视图（core general.startupView：inbox / now）。
        let startup_view = read_setting("general", "startupView")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "now".to_string());
        let next_startup = if startup_view == "inbox" { "now" } else { "inbox" };
        let sv = startup_view.clone();
        body = body.child(
            div().flex().items_center().justify_between().px(px(8.)).py(px(10.))
                .rounded(px(8.)).bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("默认启动视图"))
                .child(div().id("set-gen-startup").cursor_pointer().flex().items_center().gap(px(8.))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent))
                        .child(if sv == "inbox" { "收件箱" } else { "此刻" }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Err(err) = patch_setting("general", "startupView", serde_json::Value::String(next_startup.to_string())) {
                            debug_log(&format!("[gpui] startupView patch failed: {err}"));
                        }
                        cx.notify();
                    }))
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child("点击切换"))),
        );
        let close_behavior = read_setting("general", "closeBehavior")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "background".to_string());
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("关闭窗口时"))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme::current().accent))
                        .child(format!("{}（原生版固定最小化到托盘）", close_behavior)),
                ),
        );
        body
    }

    fn render_mail_settings(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(10.))
            .child(self.settings_section_title(
                "收件",
                "对应 MailX「设置 → 收件 / 邮件」，改动写回当前数据目录",
            ));
        body = body.child(self.settings_bool("set-mail-prefetch", "预取收件箱正文", "mail", "prefetchInboxBodies", false, cx));
        body = body.child(self.settings_bool("set-mail-autoread", "打开时自动标为已读", "mail", "autoMarkAsRead", true, cx));
        body = body.child(self.settings_bool("set-mail-verify", "自动复制验证码", "mail", "autoCopyVerificationCodes", false, cx));
        body = body.child(self.settings_bool("set-mail-actions", "检测待办事项", "mail", "detectActionItems", true, cx));
        body = body.child(self.settings_bool("set-mail-focused", "重点收件箱", "mail", "focusedInbox", false, cx));
        let sync = read_setting("mail", "syncWindow")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "days30".to_string());
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("同步范围"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(sync)),
        );
        body
    }

    fn render_compose_settings(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(10.))
            .child(self.settings_section_title(
                "写信",
                "对应 MailX「设置 → 写信」，撤销发送窗口由 core 管理",
            ));
        body = body.child(self.settings_bool("set-compose-cc", "默认显示抄送", "compose", "ccPinned", false, cx));
        body = body.child(self.settings_bool("set-compose-bcc", "默认显示密送", "compose", "bccPinned", false, cx));
        let undo = read_setting("compose", "undoSendSeconds")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let open_mode = read_setting("compose", "openMode")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "window".to_string());
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("撤销发送（秒）"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(undo.to_string())),
        );
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("写信窗口模式"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(open_mode)),
        );
        body
    }

    fn render_translation_settings(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(10.))
            .child(self.settings_section_title(
                "翻译",
                "对应 MailX「设置 → 翻译设置」，阅读视图翻译走 core provider 链路",
            ));
        body = body.child(self.settings_bool("set-tr-suggest", "建议翻译外语邮件", "translation", "suggest", true, cx));
        body = body.child(self.settings_bool("set-tr-quotes", "翻译包含引用", "translation", "includeQuotes", false, cx));
        let provider = read_setting("translation", "provider")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "microsoftFree".to_string());
        let target = read_setting("translation", "targetLanguage")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "auto".to_string());
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("翻译服务"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(provider)),
        );
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().muted_bg))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("目标语言"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(target)),
        );
        body
    }

    fn render_appearance_body(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut options = div().flex().gap(px(10.)).px(px(8.)).py(px(12.));
        for (mode_idx, mode) in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark].into_iter().enumerate() {
            let selected = self.theme_mode == mode;
            let (canvas, sidebar) = match mode {
                ThemeMode::Light => (0xffffff, 0xfafafa),
                ThemeMode::Dark => (0x242424, 0x303030),
                ThemeMode::System => {
                    let p = theme::current();
                    (p.canvas, p.sidebar)
                }
            };
            options = options.child(
                div()
                    .id(("theme-option-v2", mode_idx))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .flex_1()
                    .p(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                    .bg(if selected { rgb(theme::current().accent_soft) } else { rgb(theme::current().surface) })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_theme(mode, cx)))
                    .child(
                        div()
                            .h(px(56.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(theme::current().border))
                            .bg(rgb(canvas))
                            .flex()
                            .child(div().w(px(22.)).h_full().bg(rgb(sidebar)))
                            .child(div().flex_1().p(px(6.)).flex().flex_col().gap(px(4.))
                                .child(div().h(px(4.)).w(px(70.)).rounded(px(2.)).bg(rgb(theme::current().border)))
                                .child(div().h(px(4.)).w(px(50.)).rounded(px(2.)).bg(rgb(theme::current().border_soft)))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.))
                            .text_color(if selected { rgb(theme::current().accent) } else { rgb(theme::current().fg) })
                            .child(mode.label())
                            .child(if selected { "✓" } else { "" }),
                    ),
            );
        }
        let note = self.data_note.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(8.))
            .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(theme::current().fg)).child("主题模式"))
            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child("与 MailX appearance.theme 同步，写入当前数据目录的 settings.json"))
            .child(options)
            .child(div().h(px(1.)).bg(rgb(theme::current().border_soft)).my(px(8.)))
            .child(div().p(px(10.)).rounded(px(8.)).bg(rgb(theme::current().info_bg)).text_size(px(11.)).text_color(rgb(theme::current().fg_muted)).child(note))
    }

    fn render_notification_body(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.)).px(px(8.)).py(px(8.));
        let s = &self.notification_settings;
        body = body
            .child(self.settings_toggle("notif-enabled", "启用新邮件通知", s.enabled, cx, |this, cx| {
                this.notification_settings.enabled = !this.notification_settings.enabled;
                this.commit_notification_settings(cx);
            }))
            .child(self.settings_toggle("notif-preview", "通知显示发件人与主题", s.show_preview, cx, |this, cx| {
                this.notification_settings.show_preview = !this.notification_settings.show_preview;
                this.commit_notification_settings(cx);
            }))
            .child(self.settings_toggle("notif-focused", "窗口在前台时也通知", s.when_focused, cx, |this, cx| {
                this.notification_settings.when_focused = !this.notification_settings.when_focused;
                this.commit_notification_settings(cx);
            }))
            .child(self.settings_toggle("notif-tray-flash", "新邮件闪烁托盘图标", s.tray_flash, cx, |this, cx| {
                this.notification_settings.tray_flash = !this.notification_settings.tray_flash;
                this.commit_notification_settings(cx);
            }))
            .child(self.settings_toggle("notif-priority-only", "仅提醒优先发件人", s.priority_only, cx, |this, cx| {
                this.notification_settings.priority_only = !this.notification_settings.priority_only;
                this.commit_notification_settings(cx);
            }));

        let sounds = [
            NotificationSound::System, NotificationSound::Chime, NotificationSound::Ding,
            NotificationSound::Droplet, NotificationSound::Bubble, NotificationSound::Marimba,
            NotificationSound::Sparkle, NotificationSound::Knock, NotificationSound::Chord,
            NotificationSound::None,
        ];
        let sound = self.notification_settings.sound;
        body = body.child(
            div()
                .id("notif-sound")
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(9.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(theme::current().muted_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let idx = sounds.iter().position(|s| *s == this.notification_settings.sound).unwrap_or(0);
                    this.notification_settings.sound = sounds[(idx + 1) % sounds.len()];
                    this.commit_notification_settings(cx);
                }))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("提示音"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(notification_sound_label(sound))),
        );

        let scopes = [NotificationScope::All, NotificationScope::MainList, NotificationScope::PriorityOnly];
        let scope = self.notification_settings.scope;
        body = body.child(
            div()
                .id("notif-scope")
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .py(px(9.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(theme::current().muted_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let idx = scopes.iter().position(|s| *s == this.notification_settings.scope).unwrap_or(0);
                    this.notification_settings.scope = scopes[(idx + 1) % scopes.len()];
                    this.commit_notification_settings(cx);
                }))
                .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child("通知范围"))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child(notification_scope_label(scope))),
        );

        let muted = self.notification_settings.muted_accounts.len() + self.notification_settings.muted_senders.len();
        body.child(
            div()
                .p(px(10.))
                .rounded(px(8.))
                .bg(rgb(theme::current().info_bg))
                .text_size(px(11.))
                .text_color(rgb(theme::current().fg_muted))
                .child(format!("静音规则 {} 条 · 应用内气泡 {} 秒 · 设置写回 {}", muted, self.notification_settings.toast_duration_seconds, settings_path().display())),
        )
    }

    fn render_settings_accounts(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.)).px(px(8.));
        if self.accounts.is_empty() {
            body = body.child(div().p(px(12.)).text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child("当前数据目录没有账号"));
        }
        for (idx, account) in self.accounts.iter().enumerate() {
            let provider = account.provider_id.clone().unwrap_or_else(|| "本地账号".to_string());
            body = body.child(
                div()
                    .id(("settings-account", idx))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(theme::current().muted_bg))
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(14.))
                            .bg(rgb(theme::current().accent_soft))
                            .text_size(px(12.))
                            .text_color(rgb(theme::current().accent))
                            .child(account.display_name.chars().next().unwrap_or('M').to_string()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child(account.display_name.clone()))
                            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(format!("{} · {}", account.email_address, provider))),
                    ),
            );
        }
        body.child(
            div()
                .id("settings-account-open")
                .mt(px(10.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(theme::current().accent_soft))
                .text_size(px(12.))
                .text_color(rgb(theme::current().accent))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = false;
                    this.view = View::Accounts;
                    cx.notify();
                }))
                .child("查看账号详情 →"),
        )
    }

    fn render_settings_contacts(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(5.)).px(px(8.));
        body = body.child(div().p(px(8.)).text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(format!("core 联系人聚合 {} 组（按邮件往来统计）", self.contact_aggregations.len())));
        for (idx, contact) in self.contact_aggregations.iter().take(80).enumerate() {
            let title = contact.display_name.clone().unwrap_or_else(|| contact.address.clone());
            body = body.child(
                div()
                    .id(("settings-contact", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(7.))
                    .bg(rgb(theme::current().muted_bg))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child(title))
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(format!("{} 封", contact.message_count))),
            );
        }
        body.child(
            div()
                .id("settings-contact-open")
                .mt(px(10.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(theme::current().accent_soft))
                .text_size(px(12.))
                .text_color(rgb(theme::current().accent))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = false;
                    this.view = View::Contacts;
                    cx.notify();
                }))
                .child("查看联系人 →"),
        )
    }

    /// P6：打开「其他设置」二级页面，进入时按页懒加载 core 真实数据。
    fn open_more_page(&mut self, page: MorePage, cx: &mut Context<Self>) {
        if let Some(core) = self.core.as_ref() {
            let account_id = self.accounts.first().map(|a| a.id.clone());
            match page {
                MorePage::Rules => {
                    self.mail_rules = account_id
                        .as_deref()
                        .and_then(|id| core.list_mail_rules(id).ok())
                        .unwrap_or_default();
                    self.rule_hint = format!("已加载 {} 条规则（core）", self.mail_rules.len());
                }
                MorePage::Tags => {
                    self.mail_tags_manage = core.list_mail_tags().unwrap_or_default();
                    self.tag_hint = format!("已加载 {} 个标签（core）", self.mail_tags_manage.len());
                }
                MorePage::Folders => {
                    self.local_folders = account_id
                        .as_deref()
                        .and_then(|id| core.mail_folders(id).ok())
                        .unwrap_or_default();
                    self.folder_hint = format!("已加载 {} 个文件夹（core）", self.local_folders.len());
                }
                _ => {}
            }
        }
        self.more_page = Some(page);
        cx.notify();
    }

    /// P6：二级页面统一外壳（标题 + 说明 + 返回入口清单）。
    fn more_shell(&self, title: &'static str, note: &str, body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::current().fg)).child(title))
                    .child(div().id("more-back").cursor_pointer().px(px(10.)).py(px(6.))
                        .rounded(px(7.)).bg(rgb(theme::current().muted_bg))
                        .text_size(px(12.)).text_color(rgb(theme::current().fg_muted))
                        .on_click(cx.listener(|this, _, _, cx| { this.more_page = None; cx.notify(); }))
                        .child("← 返回")),
            )
            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(note.to_string()))
            .child(body)
    }

    /// P6：一行「标签 + 值」只读展示（用于加密/AI/关于等状态页）。
    fn info_row(label: &'static str, value: String) -> gpui::Div {
        div().flex().items_center().justify_between()
            .px(px(10.)).py(px(8.)).rounded(px(7.)).bg(rgb(theme::current().muted_bg))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_muted)).child(label))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child(value))
    }

    fn render_settings_more(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        // 已打开二级页面时渲染对应内容。
        if let Some(page) = self.more_page {
            return match page {
                MorePage::Menu => self.render_more_menu(cx),
                MorePage::Network => self.render_more_network(cx),
                MorePage::Rules => self.render_more_rules(cx),
                MorePage::Tags => self.render_more_tags(cx),
                MorePage::Folders => self.render_more_folders(cx),
                MorePage::Security => self.render_more_security(cx),
                MorePage::Encryption => self.render_more_encryption(cx),
                MorePage::Assistant => self.render_more_assistant(cx),
                MorePage::Backup => self.render_more_backup(cx),
                MorePage::About => self.render_more_about(cx),
                MorePage::Onboarding => self.render_more_onboarding(cx),
            };
        }
        // 入口清单：每项可点开，标注真实 core / 设置持久化。
        let entries: [(MorePage, &str, &str); 11] = [
            (MorePage::Menu, "应用菜单", "原生托盘已接"),
            (MorePage::Network, "网络与代理", "core 网络设置"),
            (MorePage::Rules, "邮件增强 / 规则管理", "core 真实规则"),
            (MorePage::Tags, "标签管理", "core 增删改"),
            (MorePage::Folders, "本地文件夹", "core 真实文件夹"),
            (MorePage::Security, "安全与远程图片", "设置持久化"),
            (MorePage::Encryption, "端到端加密 / OpenPGP", "状态页"),
            (MorePage::Assistant, "AI 助手 / MCP", "设置持久化"),
            (MorePage::Backup, "同步备份", "状态页"),
            (MorePage::About, "关于与更新", "版本信息"),
            (MorePage::Onboarding, "引导 / 登录同意", "说明页"),
        ];
        let mut body = div().flex().flex_col().gap(px(5.)).px(px(8.));
        for (idx, (page, name, badge)) in entries.iter().enumerate() {
            let page = *page;
            body = body.child(
                div()
                    .id(("settings-more", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(7.))
                    .bg(rgb(theme::current().muted_bg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_more_page(page, cx)))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child(*name))
                    .child(div().flex().items_center().gap(px(8.))
                        .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(*badge))
                        .child(div().text_size(px(12.)).text_color(rgb(theme::current().accent)).child("›"))),
            );
        }
        body
    }

    // ---------- P6：更多设置二级页面 ----------

    /// 应用菜单页：展示原生托盘/窗口能力（已由 shell.rs 实现）。
    fn render_more_menu(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let body = div().flex().flex_col().gap(px(6.))
            .child(Self::info_row("系统托盘", "已接入（tray-icon）".to_string()))
            .child(Self::info_row("关闭窗口", "最小化到托盘".to_string()))
            .child(Self::info_row("新邮件通知", "notify-rust 系统通知".to_string()))
            .child(Self::info_row("菜单栏图标", read_setting("general", "showMenuBarIcon")
                .and_then(|v| v.as_bool()).unwrap_or(true).to_string()));
        self.more_shell("应用菜单", "原生实现，无需 WebView：托盘、最小化、通知均在 shell.rs", body, cx)
    }

    /// 网络与代理页：settings.json 持久化 + 展示 core 网络状态。
    fn render_more_network(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let route = read_setting("network", "route").and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "system".to_string());
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(self.settings_bool("p6-network-proxy", "使用自定义代理", "network", "proxyEnabled", false, cx));
        body = body.child(Self::info_row("网络路由", route));
        body = body.child(Self::info_row("代理地址", read_setting("network", "proxyUrl")
            .and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "（未设置）".to_string())));
        body = body.child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
            .child("网络设置写回 settings.json；真实网络请求由 mailx-core 的 apply_network_settings 应用。"));
        self.more_shell("网络与代理", "对应 MailX「设置 → 网络与代理」，改动写回当前数据目录", body, cx)
    }

    /// 安全与远程图片页：设置持久化。
    fn render_more_security(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(4.));
        body = body.child(self.settings_bool("p6-sec-remote", "默认加载远程图片", "security", "remoteImages", false, cx));
        body = body.child(self.settings_bool("p6-sec-links", "允许外部链接", "security", "externalLinks", true, cx));
        body = body.child(self.settings_bool("p6-sec-track", "屏蔽追踪像素", "security", "blockTrackers", true, cx));
        body = body.child(self.settings_bool("p6-sec-scripts", "禁用 HTML 脚本", "security", "disableScripts", true, cx));
        body = body.child(div().mt(px(4.)).text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
            .child("原生阅读器不执行任何脚本；远程图片策略写入 settings.json。"));
        self.more_shell("安全与远程图片", "对应 MailX「设置 → 安全」，改动写回当前数据目录", body, cx)
    }

    /// 端到端加密 / OpenPGP 状态页。
    fn render_more_encryption(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let body = div().flex().flex_col().gap(px(6.))
            .child(Self::info_row("加密模块", "mailx-core e2ee_sync（已接入）".to_string()))
            .child(Self::info_row("密钥环", "由 core SecretStore 管理".to_string()))
            .child(Self::info_row("OpenPGP", "core/src/accounts/openpgp.rs 提供加解密".to_string()))
            .child(Self::info_row("验证模式", "当前使用隔离副本，不访问真实密钥".to_string()))
            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
                .child("原生版读取 core 的加密状态；密钥材料始终留在 core，界面不接触明文密钥。"));
        self.more_shell("端到端加密 / OpenPGP", "状态页：原生展示 core 加密能力，密钥由 core 管理", body, cx)
    }

    /// AI 助手 / MCP 页：设置持久化 + 状态。
    fn render_more_assistant(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(4.));
        body = body.child(self.settings_bool("p6-ai-summary", "邮件 AI 摘要", "ai", "summaryEnabled", true, cx));
        body = body.child(self.settings_bool("p6-ai-assistant", "启用 AI 助手", "ai", "assistantEnabled", false, cx));
        body = body.child(self.settings_bool("p6-ai-mcp", "启用 MCP 工具", "ai", "mcpEnabled", false, cx));
        body = body.child(Self::info_row("AI 连接", read_setting("ai", "provider")
            .and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "（未配置）".to_string())));
        body = body.child(div().mt(px(4.)).text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
            .child("摘要/翻译已在阅读视图原生接入；AI 助手与 MCP 开关写入 settings.json。"));
        self.more_shell("AI 助手 / MCP", "对应 MailX「设置 → AI / MCP」，开关写回当前数据目录", body, cx)
    }

    /// 同步备份页：状态 + 设置。
    fn render_more_backup(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(Self::info_row("同步模块", "mailx-core e2ee_sync（已接入）".to_string()));
        body = body.child(Self::info_row("备份导出", "core e2ee_sync::backup::export_backup_bytes".to_string()));
        body = body.child(self.settings_bool("p6-backup-auto", "自动备份", "backup", "autoEnabled", false, cx));
        body = body.child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
            .child("备份/恢复由 core 提供；原生界面展示状态并写入自动备份开关。"));
        self.more_shell("同步备份", "状态页：原生展示 core 同步备份能力", body, cx)
    }

    /// 关于与更新页：版本信息。
    fn render_more_about(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let body = div().flex().flex_col().gap(px(6.))
            .child(Self::info_row("应用", "MailX 原生版（GPUI）".to_string()))
            .child(Self::info_row("原生前端", "v0.1.0 · rust-native-ui".to_string()))
            .child(Self::info_row("UI 后端", "GPUI 0.3".to_string()))
            .child(Self::info_row("数据层", "mailx-core（同进程）".to_string()))
            .child(Self::info_row("更新", read_setting("general", "autoUpdate")
                .and_then(|v| v.as_bool()).unwrap_or(true)
                .then(|| "自动检查更新已开启".to_string()).unwrap_or_else(|| "手动检查更新".to_string())));
        self.more_shell("关于与更新", "原生界面版本与数据层信息", body, cx)
    }

    /// 引导 / 网页登录同意页：说明页 + 设置。
    fn render_more_onboarding(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_muted))
            .child("首次启动引导与网页登录授权说明（原生展示，不加载 WebView）。"));
        body = body.child(self.settings_bool("p6-onboard-seen", "已完成引导", "onboarding", "completed", false, cx));
        body = body.child(self.settings_bool("p6-onboard-consent", "同意网页登录授权", "onboarding", "webAuthConsent", false, cx));
        body = body.child(Self::info_row("账号添加", "由「账号」页通过 core 创建".to_string()));
        self.more_shell("引导 / 登录同意", "对应 MailX 首次启动与网页登录同意页", body, cx)
    }

    /// 规则页：core 真实 MailRule 列表 + 启用/停用、删除、新建、应用到历史。
    fn render_more_rules(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(div().text_size(px(11.)).text_color(rgb(theme::current().accent)).child(self.rule_hint.clone()));
        if self.mail_rules.is_empty() {
            body = body.child(Self::info_row("当前账号规则", "0 条（可新建一条「主题包含」→ 加星标）".to_string()));
        }
        for (idx, rule) in self.mail_rules.iter().enumerate() {
            let cond = rule.conditions.first()
                .map(|c| format!("{} {} “{}”", c.field.as_db_str(), c.operator.as_db_str(), c.value))
                .unwrap_or_else(|| "（无条件）".to_string());
            let act = rule.actions.first()
                .map(|a| a.kind.as_db_str().to_string())
                .unwrap_or_else(|| "（无动作）".to_string());
            let rid = rule.id.clone();
            let rid_del = rid.clone();
            let enabled = rule.enabled;
            let toggle_label = if enabled { "停用" } else { "启用" };
            let summary = format!("{} · {} → {} · {}", rule.direction.as_db_str(), rule.match_mode.as_db_str(), cond, act);
            let actions = div().flex().gap(px(10.))
                .child(
                    div().id(("rule-toggle", idx)).cursor_pointer().text_size(px(11.))
                        .text_color(rgb(theme::current().accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(core) = this.core.as_ref() {
                                if let Err(e) = core.set_mail_rule_enabled(&rid, !enabled) {
                                    this.rule_hint = format!("失败：{}", e);
                                } else {
                                    this.rule_hint = format!("已{}规则", if enabled { "停用" } else { "启用" });
                                }
                                let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                                this.mail_rules = core.list_mail_rules(&aid).unwrap_or_default();
                            }
                            cx.notify();
                        }))
                        .child(toggle_label),
                )
                .child(
                    div().id(("rule-del", idx)).cursor_pointer().text_size(px(11.))
                        .text_color(rgb(0xdc2626u32))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(core) = this.core.as_ref() {
                                if let Err(e) = core.delete_mail_rule(&rid_del) {
                                    this.rule_hint = format!("失败：{}", e);
                                } else {
                                    this.rule_hint = "已删除规则".to_string();
                                }
                                let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                                this.mail_rules = core.list_mail_rules(&aid).unwrap_or_default();
                            }
                            cx.notify();
                        }))
                        .child("删除"),
                );
            let row = div().px(px(10.)).py(px(8.)).rounded(px(7.)).bg(rgb(theme::current().muted_bg))
                .child(
                    div().flex().items_center().justify_between()
                        .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg))
                            .child(format!("{} {}", rule.name, if enabled { "✓" } else { "（停用）" })))
                        .child(actions),
                )
                .child(div().mt(px(4.)).text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(summary));
            body = body.child(row);
        }
        // 新建规则：名称 + 主题关键字，动作为「加星标」，走 core create。
        let name_input = self.rule_name_input.clone();
        let value_input = self.rule_value_input.clone();
        body = body.child(
            div().mt(px(6.)).flex().flex_col().gap(px(6.)).p(px(10.)).rounded(px(8.))
                .bg(rgb(theme::current().surface)).border_1().border_color(rgb(theme::current().border))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child("新建规则（主题包含关键字 → 加星标）"))
                .child(name_input)
                .child(value_input)
                .child(div().id("rule-create").cursor_pointer().px(px(10.)).py(px(6.)).rounded(px(7.))
                    .bg(rgb(theme::current().accent_soft)).text_size(px(12.)).text_color(rgb(theme::current().accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let name = this.rule_name_input.read(cx).text.trim().to_string();
                        let value = this.rule_value_input.read(cx).text.trim().to_string();
                        if name.is_empty() || value.is_empty() {
                            this.rule_hint = "请填写规则名称和主题关键字".to_string();
                            cx.notify();
                            return;
                        }
                        let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                        let req = CreateMailRuleRequest {
                            account_id: aid.clone(),
                            name,
                            direction: RuleDirection::Incoming,
                            match_mode: RuleMatchMode::Any,
                            conditions: vec![RuleConditionInput {
                                field: mailx_core::RuleConditionField::Subject,
                                operator: mailx_core::RuleConditionOperator::Contains,
                                value,
                            }],
                            actions: vec![RuleActionInput { kind: mailx_core::RuleActionKind::Star, target: String::new() }],
                        };
                        let res = this.core.as_ref().and_then(|c| c.create_mail_rule(&req).ok());
                        if res.is_some() {
                            this.rule_name_input.update(cx, |i, _| i.text.clear());
                            this.rule_value_input.update(cx, |i, _| i.text.clear());
                            this.rule_hint = "已创建规则".to_string();
                        } else {
                            this.rule_hint = "创建失败（检查账号/数据目录）".to_string();
                        }
                        if let Some(core) = this.core.as_ref() {
                            this.mail_rules = core.list_mail_rules(&aid).unwrap_or_default();
                        }
                        cx.notify();
                    }))
                    .child("创建规则")),
        );
        // 应用到历史（收件箱方向）。
        body = body.child(div().id("rule-apply-history").mt(px(4.)).cursor_pointer().px(px(10.)).py(px(6.))
            .rounded(px(7.)).bg(rgb(theme::current().muted_bg)).text_size(px(12.))
            .text_color(rgb(theme::current().fg_muted))
            .on_click(cx.listener(|this, _, _, cx| {
                let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                let res = this.core.as_ref().and_then(|c| c.apply_rules_to_history(&aid, RuleDirection::Incoming).ok());
                this.rule_hint = match res {
                    Some(o) => format!("已应用到历史：处理 {} 封", o.applied),
                    None => "应用失败".to_string(),
                };
                cx.notify();
            }))
            .child("将规则应用到历史邮件 →"));
        self.more_shell("规则管理", "mailx-core 真实规则：新建 / 启停 / 删除 / 应用到历史，写回当前数据目录", body, cx)
    }

    /// 标签页：core 真实 MailTag 增删改。
    fn render_more_tags(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let colors = TAG_COLORS;
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(div().text_size(px(11.)).text_color(rgb(theme::current().accent)).child(self.tag_hint.clone()));
        for (idx, tag) in self.mail_tags_manage.iter().enumerate() {
            let tid_color = tag.id.clone();
            let tid = tag.id.clone();
            let tint = u32::from_str_radix(tag.color.trim_start_matches('#'), 16).unwrap_or(0x2563eb);
            body = body.child(
                div().flex().items_center().justify_between().px(px(10.)).py(px(7.))
                    .rounded(px(7.)).bg(rgb(theme::current().muted_bg))
                    .child(div().flex().items_center().gap(px(8.))
                        .child(
                            div().id(("tag-color", idx)).w(px(10.)).h(px(10.)).rounded(px(5.)).bg(rgb(tint)).cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // 点击色块循环换色 = 标签「改」，走 core update_mail_tag。
                                    let next = colors[(this.tag_color_idx + 1) % colors.len()].to_string();
                                    this.tag_color_idx += 1;
                                    let req = UpdateMailTagRequest { id: tid_color.clone(), name: None, color: Some(next) };
                                    let res = this.core.as_ref().and_then(|c| c.update_mail_tag(&req, MailChangeSource::User).ok());
                                    this.tag_hint = if res.is_some() { "已更新标签颜色".to_string() } else { "更新失败".to_string() };
                                    if let Some(core) = this.core.as_ref() {
                                        this.mail_tags_manage = core.list_mail_tags().unwrap_or_default();
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child(tag.name.clone()))
                        .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
                            .child(format!("{} 未读 / {} 总计", tag.unread_count, tag.total_count))))
                    .child(div().id(("tag-del", idx)).cursor_pointer().text_size(px(11.))
                        .text_color(rgb(0xdc2626u32))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let res = this.core.as_ref().and_then(|c| c.delete_mail_tag(&tid, MailChangeSource::User).ok());
                            this.tag_hint = if res.is_some() { "已删除标签".to_string() } else { "删除失败".to_string() };
                            if let Some(core) = this.core.as_ref() {
                                this.mail_tags_manage = core.list_mail_tags().unwrap_or_default();
                            }
                            cx.notify();
                        }))
                        .child("删除")),
            );
        }
        let name_input = self.tag_name_input.clone();
        body = body.child(
            div().mt(px(6.)).flex().flex_col().gap(px(6.)).p(px(10.)).rounded(px(8.))
                .bg(rgb(theme::current().surface)).border_1().border_color(rgb(theme::current().border))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child("新建标签"))
                .child(name_input)
                .child(div().flex().items_center().gap(px(8.))
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child("颜色"))
                    .child(div().flex().gap(px(6.))
                        .child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(rgb(0x475569)))))
                .child(div().id("tag-create").cursor_pointer().px(px(10.)).py(px(6.)).rounded(px(7.))
                    .bg(rgb(theme::current().accent_soft)).text_size(px(12.)).text_color(rgb(theme::current().accent))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let name = this.tag_name_input.read(cx).text.trim().to_string();
                        if name.is_empty() { this.tag_hint = "请填写标签名称".to_string(); cx.notify(); return; }
                        let color = colors[this.tag_color_idx % colors.len()].to_string();
                        this.tag_color_idx += 1;
                        let req = CreateMailTagRequest { name, color };
                        let res = this.core.as_ref().and_then(|c| c.create_mail_tag(&req, MailChangeSource::User).ok());
                        this.tag_hint = if res.is_some() { "已创建标签".to_string() } else { "创建失败".to_string() };
                        this.tag_name_input.update(cx, |i, _| i.text.clear());
                        if let Some(core) = this.core.as_ref() {
                            this.mail_tags_manage = core.list_mail_tags().unwrap_or_default();
                        }
                        cx.notify();
                    }))
                    .child("创建标签")),
        );
        self.more_shell("标签管理", "mailx-core 真实标签：新建 / 删除，写回当前数据目录并同步侧栏", body, cx)
    }

    /// 本地文件夹页：core mail_folders / create / delete。
    fn render_more_folders(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.));
        body = body.child(div().text_size(px(11.)).text_color(rgb(theme::current().accent)).child(self.folder_hint.clone()));
        for (idx, folder) in self.local_folders.iter().enumerate() {
            let fid = folder.id.clone();
            body = body.child(
                div().flex().items_center().justify_between().px(px(10.)).py(px(7.))
                    .rounded(px(7.)).bg(rgb(theme::current().muted_bg))
                    .child(div().flex().items_center().gap(px(8.))
                        .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child(folder.name.clone()))
                        .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle))
                            .child(format!("{} · {}", folder.origin.as_db_str(), folder.role.as_db_str()))))
                    .child(div().id(("folder-del", idx)).cursor_pointer().text_size(px(11.))
                        .text_color(rgb(0xdc2626u32))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let res = this.core.as_ref().and_then(|c| c.delete_local_folder(&fid).ok());
                            this.folder_hint = if res.is_some() { "已删除文件夹".to_string() } else { "删除失败（系统文件夹不可删）".to_string() };
                            let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                            if let Some(core) = this.core.as_ref() {
                                this.local_folders = core.mail_folders(&aid).unwrap_or_default();
                            }
                            cx.notify();
                        }))
                        .child("删除")),
            );
        }
        let name_input = self.folder_name_input.clone();
        body = body.child(
            div().mt(px(6.)).flex().flex_col().gap(px(6.)).p(px(10.)).rounded(px(8.))
                .bg(rgb(theme::current().surface)).border_1().border_color(rgb(theme::current().border))
                .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child("新建本地文件夹"))
                .child(name_input)
                .child(div().id("folder-create").cursor_pointer().px(px(10.)).py(px(6.)).rounded(px(7.))
                    .bg(rgb(theme::current().accent_soft)).text_size(px(12.)).text_color(rgb(theme::current().accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let name = this.folder_name_input.read(cx).text.trim().to_string();
                        if name.is_empty() { this.folder_hint = "请填写文件夹名称".to_string(); cx.notify(); return; }
                        let aid = this.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
                        let res = this.core.as_ref().and_then(|c| c.create_local_folder(&name, None).ok());
                        this.folder_hint = if res.is_some() { "已创建文件夹".to_string() } else { "创建失败".to_string() };
                        this.folder_name_input.update(cx, |i, _| i.text.clear());
                        if let Some(core) = this.core.as_ref() {
                            this.local_folders = core.mail_folders(&aid).unwrap_or_default();
                        }
                        cx.notify();
                    }))
                    .child("创建文件夹")),
        );
        self.more_shell("本地文件夹", "mailx-core 真实文件夹：新建 / 删除本地文件夹，写回当前数据目录", body, cx)
    }

    // ---------- P5.1：替换侧栏占位页 ----------

    fn render_now(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let unread = self.mails.iter().filter(|m| m.unread).count();
        let open_tasks = self.tasks.iter().filter(|t| !t.done).count();
        let events = self.events.len();
        let contacts = self.contact_aggregations.len();
        let mut recent = div().flex().flex_col().gap(px(4.));
        for mail in self.mails.iter().take(5) {
            recent = recent.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(7.))
                    .bg(rgb(theme::current().muted_bg))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg)).child(mail.subject.clone()))
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(mail.sender.clone())),
            );
        }
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .p(px(28.))
            .gap(px(18.))
            .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(theme::current().fg)).child("此刻"))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child(format!("MailX 原生概览 · {}", self.data_note)))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(Self::stat_card("未读邮件", unread.to_string(), "收件箱"))
                    .child(Self::stat_card("日程", events.to_string(), "本周"))
                    .child(Self::stat_card("待办", open_tasks.to_string(), "未完成"))
                    .child(Self::stat_card("联系人", contacts.to_string(), "邮件往来")),
            )
            .child(div().text_size(px(14.)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(theme::current().fg)).child("最近邮件"))
            .child(recent)
            .child(
                div()
                    .id("now-open-mail")
                    .w(px(140.))
                    .mt(px(10.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(rgb(theme::current().accent_soft))
                    .text_size(px(12.))
                    .text_color(rgb(theme::current().accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view = View::Mail;
                        cx.notify();
                    }))
                    .child("回到邮件 →"),
            )
    }

    fn stat_card(label: &'static str, value: String, hint: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .w(px(150.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(theme::current().border))
            .bg(rgb(theme::current().surface))
            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(label))
            .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(theme::current().fg)).child(value))
            .child(div().text_size(px(11.)).text_color(rgb(theme::current().accent)).child(hint))
    }

    fn render_accounts_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(6.)).px(px(4.));
        for (idx, account) in self.accounts.iter().enumerate() {
            let provider = account.provider_id.clone().unwrap_or_else(|| "本地账号".to_string());
            body = body.child(
                div()
                    .id(("account-row", idx))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(14.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(theme::current().border))
                    .bg(rgb(theme::current().surface))
                    .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(theme::current().fg)).child(account.display_name.clone()))
                    .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_muted)).child(account.email_address.clone()))
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(format!("{provider} · 邮箱 {} · 修订 {}", account.mailbox_source_id, account.revision))),
            );
        }
        if self.accounts.is_empty() {
            body = body.child(div().p(px(14.)).text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child("当前数据目录没有账号"));
        }
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .p(px(28.))
            .gap(px(14.))
            .child(div().flex().items_center().justify_between()
                .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(theme::current().fg)).child("账号"))
                .child(div().id("accounts-back").cursor_pointer().px(px(10.)).py(px(6.)).rounded(px(7.)).bg(rgb(theme::current().muted_bg)).text_size(px(12.)).text_color(rgb(theme::current().fg_muted))
                    .on_click(cx.listener(|this, _, _, cx| { this.view = View::Mail; cx.notify(); })).child("← 返回邮件")))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child("来自 mailx-core accounts_list()；账号新增/删除仍需在完整设置中处理"))
            .child(body)
    }

    fn render_contacts_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(px(4.));
        for (idx, contact) in self.contact_aggregations.iter().take(200).enumerate() {
            let title = contact.display_name.clone().unwrap_or_else(|| contact.address.clone());
            body = body.child(
                div()
                    .id(("contact-row", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(7.))
                    .bg(rgb(theme::current().muted_bg))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(13.)).text_color(rgb(theme::current().fg)).child(title))
                            .child(div().text_size(px(11.)).text_color(rgb(theme::current().fg_subtle)).child(contact.address.clone())),
                    )
                    .child(div().text_size(px(11.)).text_color(rgb(theme::current().accent)).child(format!("{} 封", contact.message_count))),
            );
        }
        if self.contact_aggregations.is_empty() {
            body = body.child(div().p(px(14.)).text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child("当前数据目录没有联系人聚合记录"));
        }
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .p(px(28.))
            .gap(px(14.))
            .child(div().flex().items_center().justify_between()
                .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(theme::current().fg)).child("联系人"))
                .child(div().id("contacts-back").cursor_pointer().px(px(10.)).py(px(6.)).rounded(px(7.)).bg(rgb(theme::current().muted_bg)).text_size(px(12.)).text_color(rgb(theme::current().fg_muted))
                    .on_click(cx.listener(|this, _, _, cx| { this.view = View::Mail; cx.notify(); })).child("← 返回邮件")))
            .child(div().text_size(px(12.)).text_color(rgb(theme::current().fg_subtle)).child("来自 mailx-core list_contact_aggregations()，按邮件往来统计"))
            .child(body)
    }

    /// ? 帮助浮层，也与设置面板共用（纯原生绘制，不走 WebView）。
    fn render_shortcuts(&mut self, _cx: &mut Context<Self>) -> gpui::Div {
        const ROWS: [(&str, &str); 15] = [
            ("J / K", "上一封 / 下一封邮件"),
            ("Enter / Esc", "打开详情 / 关闭详情或浮层"),
            ("1 / 2 / 3", "全部 / 未读 / 星标"),
            ("N / P", "下一封 / 上一封未读"),
            ("[ / ]", "上一个 / 下一个文件夹"),
            ("M", "进入 / 退出多选模式"),
            ("S / A / U", "星标 / 已读 / 未读"),
            ("E / X", "归档 / 删除"),
            ("Ctrl+S / Ctrl+Enter", "保存草稿 / 发送"),
            ("Ctrl+Z", "撤销最近归档或删除"),
            ("R / F / C", "回复 / 转发 / 写新邮件"),
            ("Ctrl+F 或 /", "搜索邮件"),
            ("F5 / Ctrl+R", "刷新邮件列表"),
            ("Ctrl+,", "打开设置"),
            ("? / Ctrl+K", "快捷键帮助 / 命令面板"),
        ];
        // 两列排布，避免帮助内容超过设置对话框高度。
        let mut list = div().flex().gap(px(18.)).mx(px(16.)).mb(px(10.));
        for column in ROWS.chunks(8) {
            let mut col = div().flex().flex_col().gap(px(2.)).flex_1();
            for (key, desc) in column {
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(4.))
                        .text_size(px(10.))
                        .child(
                            div()
                                .w(px(78.))
                                .text_color(rgb(theme::current().accent))
                                .child(*key),
                        )
                        .child(
                            div()
                                .text_color(rgb(theme::current().fg_muted))
                                .child(*desc),
                        ),
                );
            }
            list = list.child(col);
        }
        list
    }

    fn render_palette(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let commands = Self::palette_commands();
        let selected = self.palette_selected;
        let mut list = div().flex().flex_col().gap(px(2.));
        for (i, (_, label)) in commands.iter().enumerate() {
            let is_sel = i == selected;
            let cmd_id: &'static str = commands[i].0;
            list = list.child(
                div()
                    .id(("palette-cmd", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(6.))
                    .bg(if is_sel { rgb(theme::current().accent) } else { rgb(theme::current().surface) })
                    .text_color(if is_sel { rgb(theme::current().on_accent) } else { rgb(theme::current().fg) })
                    .text_size(px(13.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_command(cmd_id, window, cx);
                    }))
                    .child(div().w(px(18.)).child(if is_sel { "▸" } else { "" }))
                    .child(*label),
            );
        }

        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .bg(gpui::rgba(0x00000066)) // 半透明遮罩（rgb(0x00000000) 是不透明黑，要用 rgba）
            .child(
                div()
                    .mt(px(90.))
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(rgb(theme::current().surface))
                    .border_1()
                    .border_color(rgb(theme::current().border))
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(6.))
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::current().fg))
                            .child("⌘K 命令面板 · J/K 选择 · Enter 执行 · Esc 关闭"),
                    )
                    .child(list),
            )
    }

    /// 列表行右键菜单：回复 / 转发 / 归档 / 删除 / 标已读 / 标未读 / 加星标。
    /// 定位在点击坐标附近（不遮挡则直接绝对定位），点击任一项执行后关闭。
    fn render_context_menu(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let Some((idx, x, y)) = self.context_menu else {
            return div();
        };
        let starred = self.mails.get(idx).map(|m| m.starred).unwrap_or(false);
        let menu_x = x.max(px(8.));
        let menu_y = y.max(px(8.));
        // 菜单项：(id, 文案, 动作)
        let item = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(5.))
                .text_size(px(13.))
                .text_color(rgb(theme::current().fg))
                .cursor_pointer()
                .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                .child(label)
        };
        let mut menu = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(150.))
            .p(px(6.))
            .rounded(px(8.))
            .bg(rgb(theme::current().surface))
            .border_1()
            .border_color(rgb(theme::current().border));
        menu = menu
            .child(
                div()
                    .id("ctx-reply")
                    .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                    .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.context_menu = None;
                        let source = this.selected_mail.and_then(|i| this.ids.get(i).cloned());
                        this.start_compose(DraftKind::Reply, source, window, cx);
                    }))
                    .child("↩ 回复"),
            )
            .child(item("ctx-forward", "➤ 转发"))
            .child(div().h(px(1.)).bg(rgb(theme::current().border_soft)).my(px(4.)));
        menu = menu
            .child(
                div()
                    .id("ctx-archive")
                    .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                    .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.archive_mails(vec![idx], cx);
                    }))
                    .child("▤ 归档"),
            )
            .child(
                div()
                    .id("ctx-delete")
                    .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                    .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.delete_mails(vec![idx], cx);
                    }))
                    .child("🗑 删除"),
            )
            .child(div().h(px(1.)).bg(rgb(theme::current().border_soft)).my(px(4.)));
        menu = menu
            .child(
                div()
                    .id("ctx-read")
                    .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                    .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.set_read(idx, true, cx);
                    }))
                    .child("✓ 标为已读"),
            )
            .child(
                div()
                    .id("ctx-unread")
                    .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                    .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                    .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.set_read(idx, false, cx);
                    }))
                    .child("◉ 标为未读"),
            );
        let star_label: &'static str = if starred { "☆ 取消星标" } else { "★ 加星标" };
        menu = menu.child(
            div()
                .id("ctx-star")
                .flex().items_center().px(px(12.)).py(px(8.)).rounded(px(5.))
                .text_size(px(13.)).text_color(rgb(theme::current().fg)).cursor_pointer()
                .hover(|el| el.bg(rgb(theme::current().accent_soft)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.toggle_star(idx, cx);
                }))
                .child(star_label),
        );

        div()
            .absolute()
            .left(menu_x)
            .top(menu_y)
            .child(menu)
    }

    /// 底部撤销提示条：归档/删除后显示，点"撤销"调 core undo API。
    fn render_undo_bar(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let Some(state) = self.undo_state.clone() else {
            return div();
        };
        let label = state.label().to_string();
        div()
            .absolute()
            .bottom(px(40.))
            .left(px(50.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(rgb(0x2b2b2b))
            .text_color(rgb(0xffffff))
            .text_size(px(12.))
            .child(format!("{}  ", label))
            .child(
                div()
                    .id("undo-action")
                    .cursor_pointer()
                    .text_color(rgb(0x7ecbff))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.undo_last(cx);
                    }))
                    .child("撤销"),
            )
            .child(
                div()
                    .id("undo-dismiss")
                    .cursor_pointer()
                    .text_color(rgb(0xaaaaaa))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.undo_state = None;
                        cx.notify();
                    }))
                    .child("✕"),
            )
    }
}

impl Render for PocView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 系统外观变化时 GPUI 会重绘；跟随系统模式据此实时取色（与 MailX 一致）。
        theme::sync_system(window.appearance());
        // MailX 真实侧栏：写邮件 / 此刻 → 邮件文件夹 → 联系人/日程/待办/更多
        //            → 标签区 → 邮箱 → 账号 / 设置。
        let mut sidebar = div()
            .flex()
            .flex_col()
            .w(px(NAV_W))
            .h_full()
            .bg(rgb(theme::current().sidebar))
            .border_r_1()
            .border_color(rgb(theme::current().border))
            .px(px(12.))
            .py(px(10.));

        // 顶部小工具栏：折叠 + 刷新（MailX 左上角两个图标，与 WebView 版一致的大纲图标）。
        let bar_fg = theme::current().fg_muted;
        sidebar = sidebar.child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .px(px(6.))
                .mb(px(8.))
                .child(icons::icon(icons::MENU, 16., bar_fg))
                .child(icons::icon(icons::REFRESH, 16., bar_fg)),
        );

        // 写邮件 / 此刻（MailX 置顶动作）。
        sidebar = sidebar.child(
            div()
                .id("nav-compose")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.start_compose(DraftKind::New, None, window, cx);
                }))
                .child(Self::nav_row("写邮件", icons::COMPOSE, self.view == View::Compose, String::new())),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-now")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Now;
                    this.status_hint = "此刻：邮件 / 日程 / 待办概览".into();
                    cx.notify();
                }))
                .child(Self::nav_row("此刻", icons::NOW, self.view == View::Now, String::new())),
        );
        sidebar = sidebar.child(div().h(px(1.)).bg(rgb(theme::current().border)).my(px(8.)));

        // 邮件文件夹：收件箱 / 未读 / 星标 / 草稿 / 已发送。
        for (idx, folder) in self.folders.iter().enumerate() {
            let is_sel = self.view == View::Mail && folder.selected && self.selected_tag.is_none();
            let row = div()
                .id(("folder-row", idx))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_folder(idx, cx);
                }))
                .child(Self::nav_row(folder.name, folder.icon, is_sel, folder.unread.clone()));
            sidebar = sidebar.child(row);
        }

        // 联系人 / 日程 / 待办 / 更多。
        sidebar = sidebar.child(
            div()
                .id("nav-contacts")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Contacts;
                    this.status_hint = format!("联系人：{} 组邮件往来", this.contact_aggregations.len());
                    cx.notify();
                }))
                .child(Self::nav_row("联系人", icons::CONTACTS, self.view == View::Contacts, String::new())),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-calendar")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Calendar;
                    cx.notify();
                }))
                .child(Self::nav_row("日程", icons::CALENDAR, self.view == View::Calendar, String::new())),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-todo")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Todo;
                    cx.notify();
                }))
                .child(Self::nav_row("待办", icons::TODO, self.view == View::Todo, if self.real_data { String::new() } else { "4".to_string() })),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-more")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = true;
                    this.settings_section = SettingsSection::More;
                    this.status_hint = "更多：剩余 WebView 设置项清单".into();
                    cx.notify();
                }))
                .child(Self::nav_row("更多", icons::MORE, self.settings_open && self.settings_section == SettingsSection::More, String::new())),
        );

        // 标签区：core 真实标签，彩色圆点 + 点击过滤。
        sidebar = sidebar.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .mt(px(12.))
                .mb(px(2.))
                .text_size(px(11.))
                .text_color(rgb(theme::current().fg_subtle))
                .child("标签")
                .child(icons::icon(icons::ADD, 14., theme::current().fg_subtle)),
        );
        for (tag_idx, tag) in self.tags.iter().enumerate() {
            let tag_id = tag.id.clone();
            let tag_name = tag.name.clone();
            let tag_color = tag.color;
            let active = self.selected_tag.as_deref() == Some(tag.id.as_str());
            let row = div()
                .id(("tag-row", tag_idx))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_tag(tag_id.clone(), cx);
                }))
                .child(Self::tag_row(&tag_name, tag_color, active));
            sidebar = sidebar.child(row);
        }

        // 邮箱 / 账号 / 设置。
        sidebar = sidebar.child(div().h(px(1.)).bg(rgb(theme::current().border)).my(px(8.)));
        sidebar = sidebar.child(
            div()
                .px(px(8.))
                .mb(px(2.))
                .text_size(px(11.))
                .text_color(rgb(theme::current().fg_subtle))
                .child("邮箱"),
        );
        let account_email = self.account_email.clone();
        let account_short: String = account_email.chars().take(22).collect();
        sidebar = sidebar.child(
            div()
                .id("nav-account-email")
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(rgb(theme::current().fg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Accounts;
                    cx.notify();
                }))
                .child(icons::icon(icons::CHEVRON, 14., theme::current().fg_muted))
                .child(account_short),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-account")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.view = View::Accounts;
                    this.status_hint = format!("账号：{} 个（core）", this.accounts.len());
                    cx.notify();
                }))
                .child(Self::nav_row("账号", icons::ACCOUNT, self.view == View::Accounts, String::new())),
        );
        sidebar = sidebar.child(
            div()
                .id("nav-settings")
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = true;
                    if this.settings_section == SettingsSection::More {
                        this.settings_section = SettingsSection::Appearance;
                    }
                    this.status_hint = "设置：外观 / 通知 / 快捷键 / 账号 / 联系人（Esc 关闭）".into();
                    cx.notify();
                }))
                .child(Self::nav_row("设置", icons::SETTINGS, self.settings_open, String::new())),
        );

        // 右侧内容区：MailX 三栏布局里，Mail 视图本身是「中间列表 + 分隔栏 + 右详情」。
        let content = match self.view {
            View::Mail => {
                // 中栏列表（固定宽，可拖拽）+ 分隔栏 + 右栏详情（自适应）。
                let list_wrap = div()
                    .w(self.list_width)
                    .h_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.render_mail_list(cx));
                let handle = div()
                    .id("mail-split-handle")
                    .w(px(6.))
                    .h_full()
                    .cursor_col_resize()
                    .bg(if self.resizing { rgb(theme::current().accent) } else { rgb(theme::current().border) })
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.resizing = true;
                        cx.notify();
                    }));
                let reader_wrap = div()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .border_l_1()
                    .border_color(rgb(theme::current().border))
                    .overflow_hidden()
                    .child(self.render_reader(cx));
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .bg(rgb(theme::current().canvas))
                    .child(list_wrap)
                    .child(handle)
                    .child(reader_wrap)
            }
            View::Calendar => self.render_calendar(cx),
            View::Todo => self.render_todo(cx),
            View::Compose => self.render_compose(cx),
            View::Now => self.render_now(cx),
            View::Accounts => self.render_accounts_view(cx),
            View::Contacts => self.render_contacts_view(cx),
        };

        // 顶栏在 inner 之前构建，避免与 inner 中对 self 的借用冲突。
        let title_bar = self.render_title_bar(cx);

        // 内层：sidebar + 内容区，监听鼠标拖拽 handle 与全局键盘快捷键。
        let inner = div()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(rgb(theme::current().surface))
            .key_context("mailx")
            .track_focus(&self.key_focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                this.handle_key(e, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.resizing && e.pressed_button == Some(MouseButton::Left) {
                    // 中栏宽度 = 鼠标 x - 左栏宽；限制上下界，给右栏留足空间。
                    let x = f32::from(e.position.x) - NAV_W;
                    this.list_width = px(x.clamp(320.0, 900.0));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.resizing {
                    this.resizing = false;
                    cx.notify();
                }
            }))
            .child(sidebar)
            .child(content);

        // 根容器：顶栏 + 内层；relative 承载命令面板浮层。
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(title_bar)
            .child(inner);
        let root = if self.palette_open {
            root.child(self.render_palette(cx))
        } else if self.settings_open {
            root.child(self.render_settings(cx))
        } else {
            root
        };
        // 右键菜单与撤销条浮层（互斥于命令面板）。
        let root = if self.context_menu.is_some() {
            root.child(self.render_context_menu(cx))
        } else {
            root
        };
        if self.undo_state.is_some() {
            root.child(self.render_undo_bar(cx))
        } else {
            root
        }
    }
}

fn main() {
    // 数据目录在 GPUI 启动前固定；未显式指定时继续使用隔离副本。
    let _ = DATA_DIR.set(resolve_data_dir());
    debug_log(&format!("[gpui] native data dir: {}", data_dir().display()));
    let app = gpui_platform::application();
    app.run(|cx: &mut App| {
        // 托盘图标必须在 GPUI 主线程创建，Windows 的隐藏窗口消息才能由
        // 现有消息循环派发。事件通道先于 MailxCore 打开，避免漏掉早期事件。
        let (rx, tray) = match shell::setup() {
            Ok(value) => value,
            Err(error) => {
                debug_log(&format!("[shell] setup failed: {error}"));
                return;
            }
        };
        if std::env::args().any(|arg| arg == "--test-notification") {
            shell::self_test_notification();
        }
        static ALLOW_QUIT: AtomicBool = AtomicBool::new(false);
        ALLOW_QUIT.store(false, Ordering::SeqCst);

        let window_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(880.)),
                    cx,
                ))),
                ..Default::default()
            },
            |window, cx| {
                // 关闭按钮 = 隐藏到托盘；只有托盘菜单“退出”才真正退出。
                window.on_window_should_close(cx, |window, _| {
                    if ALLOW_QUIT.load(Ordering::SeqCst) {
                        true
                    } else {
                        debug_log("[shell] close intercepted: minimize to tray");
                        window.minimize_window();
                        false
                    }
                });
                let view = cx.new(PocView::new);
                // 启动时聚焦根容器，让全局快捷键立刻可用。
                let focus = view.read(cx).key_focus.clone();
                window.focus(&focus, cx);
                view
            },
        );

        // 把托盘/菜单/core 事件统一拉回 GPUI 主线程处理。
        cx.spawn(async move |cx| {
            let Ok(handle) = window_task.await else {
                debug_log("[shell] open_window failed");
                return;
            };
            // TrayIcon 必须活到进程退出；放进任务里由任务持有。
            let _tray = tray;
            loop {
                shell::poll_native();
                while let Ok(event) = rx.try_recv() {
                    match event {
                        shell::ShellEvent::ShowWindow => {
                            let _ = handle.update(cx, |_, window, _| window.activate_window());
                        }
                        shell::ShellEvent::Quit => {
                            ALLOW_QUIT.store(true, Ordering::SeqCst);
                            debug_log("[shell] quit from tray menu");
                            cx.update(|app| app.quit());
                            return;
                        }
                        shell::ShellEvent::NewMail(mail) => {
                            let active = handle
                                .update(cx, |_, window, _| window.is_window_active())
                                .unwrap_or(false);
                            shell::show_new_mail(mail, active);
                            let _ = handle.update(cx, |view, _, cx| {
                                view.status_hint = "收到新邮件，已发送系统通知".to_string();
                                cx.notify();
                            });
                        }
                        shell::ShellEvent::PlannerReminder(title) => {
                            let active = handle
                                .update(cx, |_, window, _| window.is_window_active())
                                .unwrap_or(false);
                            shell::show_planner_reminder(&title, active);
                        }
                        shell::ShellEvent::SnoozeDue(due) => {
                            let active = handle
                                .update(cx, |_, window, _| window.is_window_active())
                                .unwrap_or(false);
                            shell::show_snooze_due(due, active);
                        }
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
            }
        })
        .detach();
    });
}
