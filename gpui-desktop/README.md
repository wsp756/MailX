# gpui-desktop（rust-native-ui 分支）

GPUI 原生桌面前端，目标是**逐项替换 MailX 的 WebView 界面**：界面、交互、功能与 MailX 尽量一致，
仅把原先 WebView 渲染的部分用 Rust 重写。写信富文本编辑器按要求最后替换。

## 当前状态（阶段一：验证 + UI 移植）

本 crate 已从独立 PoC（`F:\GitHub\mailx-gpui-poc`）把整套 UI 移植进主工程工作区，
并把数据层从「只读 SQLite」换成**同进程直接调用 `mailx-core`**。

- 分支：`rust-native-ui`（从 `main` 的 `4abc7fea` 创建，`main` 零改动）
- 工具链：workspace `rust-version` 与 `rust-toolchain.toml` 升到 1.100.1（GPUI 0.3 要求；
  `mailx-core` 已验证在 1.100.1 下零错误编译）
- 数据：只读隔离副本 `F:\GitHub\mailx-gpui-poc\verify-data`，**不触碰正在运行的 MailX 主库**

## 已验证

1. **同进程调用 core**：`MailxCore::open()` → `accounts_list()` → `list_emails()` 正常，
   读到真实邮件（阿里云告警、营销管理系统部署邮件等），账户 `wushengpu@star-net.cn`。
2. **完整 UI 移植**：顶栏、文件夹栏、列表 tabs（选择/全部/未读/优先）、三栏阅读详情、
   虚拟滚动、多选、中文 IME、日程/待办、命令面板、快捷键全部搬入。
3. **分页读取**：core 的 `list_emails` 单页上限 200，已用游标分页读满收件箱 1903 封。
4. **按需加载**：列表只读摘要（~10s，主要是 core 打开 63MB 库），点开邮件时才调
   `get_email()` 取正文/附件/收件人——右栏展示完整正文，避免启动时逐封读盘（原 ~56s）。
5. 编译：`cargo build -p gpui-desktop` 通过，零警告。

## 阶段二：sidebar 按 MailX 真实结构重排 + 标签区

对照 MailX 真实截图（`mailx_sidebar_zoom.png`）逐项对齐，替换了原来「标题 + 文件夹 + 日程/待办/写信 + 账户」的混合栏：

- **顶部小工具栏**：折叠 + 刷新图标。
- **置顶动作**：写邮件、此刻。
- **邮件文件夹**：收件箱 / 未读 / 星标 / 草稿 / 已发送（MailX 真实顺序）。
- **导航项**：联系人 / 日程 / 待办 / 更多 →，各自可切换视图或提示占位。
- **标签区**：从 core `list_mail_tags()` 读真实标签，彩色圆点（颜色来自 `mail_tags.color`），
  **点击标签真正过滤列表**（按 `EmailSummary.tag_ids`）。自检日志验证各标签过滤数量：
  项目需求 118 / 部署通知 86 / 版本发布 29 / 研发通知 1388 / 监控报警 220 封。
- **邮箱 / 账号 / 设置**：底部真实邮箱 + 占位导航行。

## 阶段三：真实写操作（core 写回隔离副本库）

把之前"PoC 仅记录选择"的占位升级为真实写操作，全部通过 core API 落到副本库，
主工程正在使用的 AppData 库零触碰。用 `hidden` 标记保持 mails/ids 平行索引稳定
（归档/删除只隐藏列表行，不删数组元素）。

| 操作 | UI 入口 | core API | 快捷键 |
|------|---------|----------|--------|
| 星标/取消 | 右栏 ☆/★、列表行 | `set_message_flag(id, Starred, wanted)` | `S` |
| 标已读/未读 | 多选条"标为已读" | `set_message_flag(id, Read, wanted)` | `A` / `U` |
| 归档 | 右栏"归档"、多选条 | `change_email_archive(ids, true, User)` | `E` |
| 删除 | 右栏"删除"、多选条 | `delete_emails(ids, false)`（带撤销窗口） | `X` |

- 归档一开始误用 `move_emails` 到本地文件夹，因源/目标 `mailbox_source_id` 不同报
  `Validation`；改用 MailX 原生的 `change_email_archive`（写 `message_archives` 表）后正常。
- 批量标已读逐封调用 `set_message_flag`（上限 500，避开批量校验）。

**数据库验证**（sqlite3 只读查询副本库，操作前后对比）：
- 星标：`is_flagged=1` 由 0 → 1 ✓
- 标未读：`is_read=0` 由 0 → 1 ✓
- 归档：`message_archives` 由 0 → 1 ✓
- 删除：`message_deletions` 出现 1 条（撤销窗口过期后被清理）✓

## 阶段四：右键菜单 + 撤销提示条

- **右键菜单**：邮件行 `on_mouse_down(MouseButton::Right)` 弹出上下文菜单（对齐 MailX），
  含 ↩回复 / ➤转发 / ▤归档 / 🗑删除 / ✓标为已读 / ◉标为未读 / ★加星标，点击项执行对应
  core 写操作。一开始用 `on_click` + `is_right_click()` 判定，GPUI 0.3 的 `on_click` 不派发
  右键，改用 `on_mouse_down(Right)` 后正常。
- **撤销提示条**：归档/删除后左下角出现「已归档/删除 N 封 · 撤销 · ✕」，保存 core 的
  `undo_token`/`batch_id` 与被隐藏的邮件索引。撤销走 `undo_archive` / `undo_delete`，
  成功后恢复列表行；也可用 `Ctrl+Z`。GPUI 0.3 无 `z_index`/`Shadow`（要 `Vec<BoxShadow>`），
  浮层按渲染顺序置顶。

**验证**：右键弹出菜单截图确认；键盘归档 → `Ctrl+Z` 撤销，日志出现
`archived 1 ids` → `undo ok: 已归档 1 封`，数据库 `message_archives` 归档 +1、撤销后回到基准。

## 阶段五：P0 补齐——搜索 / 图标工具栏 / 快捷键

- **搜索真正过滤**：列表搜索框与写邮件框拆成两个独立 `TextInput`，通过 `cx.observe` 监听
  输入变化，实时按「主题 / 发件人姓名 / 发件人邮箱 / 收件人 / 摘要」做大小写不敏感子串匹配；
  中文 IME composing 过程中也会逐帧过滤。过滤与文件夹、标签、tabs 叠加，标题计数和状态条同步。
  `Esc` 清空搜索，`Ctrl+F` / `/` 聚焦搜索，顶栏搜索入口显示当前关键词。
- **MailX 风格图标工具栏**：列表 tabs 下方新增紧凑图标行（刷新 / 搜索 / 多选 / 已读 / 未读 /
  星标 / 归档 / 删除 / 回复 / 转发），阅读详情顶部也换成同款图标按钮，顶栏刷新按钮可点。
  所有图标共用 `toolbar_action`，与快捷键走同一套动作分发，不再是无回调的占位文字。
- **刷新是真刷新**：抽出 `load_core_list(core, started)` 供首次加载与刷新复用，用现有 core
  重新分页读取收件箱摘要 / 标签；隐藏、选中、勾选状态按邮件 id 映射回新列表，正文重新按需加载。
- **新增快捷键**：`F5` 刷新、`Ctrl+F` 搜索、`C` 写新邮件、`[` / `]` 切换文件夹、
  `N` / `P` 定位上/下一封未读；命令面板加入「刷新邮件列表」。窗口底部状态条列出全部快捷键。

## 阶段六：日程 / 待办接真实 core 数据

- 数据源从 `demo_events()` / `demo_tasks()` 换成 `MailxCore::list_planner_items()`（`planner_items`
  表），首次加载与工具栏刷新都会重新读取；顶部提示条显示真实条目数和「core 读写副本库」。
- 日历按系统当天动态生成本周 7 天，真实 `start_at`（RFC3339 / 全天日期）投影到对应日期与小时；
  本周之外的事件不误放到周一。待办显示真实截止日期、提醒、备注与完成状态。
- **写操作全走 core**：左侧标题输入 + 「＋ 新建日程 / ＋ 新建待办」或回车调用
  `create_planner_item`；待办复选框/详情按钮调用 `update_planner_item(done)`；详情「删除」调用
  `delete_planner_item`。刷新后改动仍在，且只写隔离副本库。
- 详情展示真实备注、地点、提醒时间；若条目有 `email_id`，可直接「查看来源邮件」跳回三栏阅读。

**验证**：界面新建待办「验证 Rust 原生待办写入」→ 勾选完成 → 新建日程「Rust 原生界面评审」
→ 顶栏刷新，日志出现 `planner create task` / `planner done ... -> true` / `planner create event`
/ `list_planner_items returned 2 items`。只读查询副本库确认两条记录均落盘（`done=1`、`all_day=1`），
刷新后界面仍显示 2 项。

## 阶段七：AI 摘要 / 会话 / 翻译 + 真实文件夹

- **AI 摘要卡片**：给 `mailx-core` 增了一个只读投影 `cached_email_summaries()`（只查
  `message_summaries`，不调模型、不做 consent 检查）。阅读栏在信封头下方显示该邮件已有的
  brief/详细/要点摘要；副本库里真实存在 2 条缓存（商K营销打卡、阿里云内存报警），均已能显示。
  没有缓存时不伪造内容，只显示「无摘要」类提示。
- **线程对话**：点击阅读工具栏 `≡`，用 `MailxCore::mail_conversation(id)` 展示本地已知的同会话
  邮件（从旧到新，含当前邮件高亮），点击可跳回对应邮件；日志已验证
  `mail_conversation f0ed5194-... returned 4 messages (incomplete=false)`。
- **翻译**：工具栏 `译` 按钮走 core 的完整翻译链路——设置读取 → `translation_status` 检测语言和
  缓存 → 未缓存时 `translate_email`（微软免费通道，仅在本次调用的 settings 副本里补同意，不改磁盘
  设置）→ `body_translation` 取分段 → 原生渲染译文。  网络失败/超时会在卡片里显示 core 的错误，不伪造译文。实测 `translate_email ok`，副本库
  `message_translations` 写入 1 条（`microsoftFree` / `zh-Hans`），阅读栏显示绿色译文卡片。
  注意：`tokio::time::timeout` 必须在 `block_on` 内构造，否则 GPUI 事件线程会 panic。
- **顺手修掉一个真实缺口**：此前草稿/已发送是 `i % 17` / `i % 4` 的模拟分桶；现在按
  `folder_role = Drafts / Sent` 从 core 重新分页读取，切换文件夹会重加载列表与状态。已发送真实
  82 封，副本库里的 AI 摘要邮件就位于该文件夹。

## 阶段八：多主题 / 明暗切换 + 快捷键补全（P2）

- **运行时调色板**：原先 14 个编译期 `theme::*` 常量改为 `theme::current()` 返回的完整
  `Palette`（24 个令牌，对齐 `frontend/src/index.css` 的 `:root` 与 `.dark`）。逐处替换了
  293 个令牌引用和 30 多处散落的硬编码白色 / 蓝绿提示卡颜色；暗色下侧栏、列表、详情、
  日历/待办、摘要/译文/撤销提示条都正确换色。
- **三种主题**：顶栏 ⚙、侧栏「设置」、`Ctrl+,` 或命令面板都能打开 MailX 风格设置对话框；
  三张预览卡片切换 `system / light / dark`（循环顺序与 MailX theme-toggle 一致）。
  主题从隔离副本 `settings.json` 的 `settings.appearance.theme` 读取并写回，**不碰主工程设置**；
  `system` 通过 `window.appearance()` 实时跟随 Windows 明暗变化。
- **快捷键补全**：`?` 打开两列快捷键帮助、`Home/End/PageUp/PageDown` 列表首尾与整屏翻页；
  命令面板新增「打开设置 / 切换主题 / 查看键盘快捷键」。底部状态条加 `.overflow_hidden()`
  防止长提示越界；帮助列表改两列避免超出对话框。

**验证**：点击「深色」后日志 `theme saved: dark / theme switched to dark`，副本
`settings.json` 的 `appearance.theme = dark`；重启进程保持深色（持久化生效）。`?` 打开
两列快捷键帮助，Esc 关闭。

## 阶段九：原生写信编辑器替换 WebView（P3）

- **界面**：写信视图改为 MailX 风格原生布局——顶栏「发送 / 保存草稿 / 丢弃」、
  收件人 / 抄送 / 主题三个可中文输入的字段、格式工具栏（B / I / U / 链接 / 列表 / 引用）、
  多行正文输入区、底部「字数 / 草稿 id+revision / 状态提示」。不再有 WebView / editor.html。
- **真实草稿**：进入写信即调用 `MailxCore::draft_create` / `create_draft_from`，
  幂等键用 UUID v4（core 对 `clientMutationId` 有 UUID 校验，原先的时间戳字符串会 Validation）。
  `Ctrl+S` / 工具栏保存走 `draft_update`（带 revision 乐观锁）；签名由 core 自动套用。
- **发送**：`Ctrl+Enter` / 「发送」先保存最新字段，再走 `queue_send(Caller::Composer, …)` 入
  真实 outbox；撤销发送窗口由 core 管理，不伪造成功。副本库无 SMTP 凭据时 outbox 项最终为
  `failed`，这是真实结果而非界面假象。
- **回复 / 转发**：`R` / `F` / 右键菜单基于当前邮件调 `create_draft_from`，自动带入
  `Re:` 主题、原收件人、引用正文。
- **轻量格式**：格式按钮插入 `**粗体**` / `*斜体*` / `_下划线_` 等标记，保存时转义为
  core 的 `body_html`。这是原生编辑器的第一版格式方案，还未做选区级富文本。

**验证**：新建草稿 → 填 `verify@example.com` / 主题 → `Ctrl+S`，日志
`draft save ok … rev 2`，副本库 `drafts` 主题与收件人正确落盘；`Ctrl+Enter` 后日志
`queue_send ok … state=Queued`，`outbox` 表新增 1 条；选中邮件按 `R` 后日志
`draft create ok … kind=reply`，副本库 `kind=reply`、`Re: …`、`to_addresses` 为原发件人。

## 阶段十：托盘 / 最小化 / 系统通知 + 启动入口（P4）

- **托盘图标**：用 `tray-icon` 在 GPUI 主线程创建，沿用 `desktop/icons/icon.ico`，菜单为
  「显示 MailX / 退出 MailX」。Windows 隐藏窗口消息由 GPUI 现有消息循环派发，不再额外起
  一个 Win32 消息泵。左键点击、双击、菜单「显示」都会恢复并激活主窗口。
- **关闭到托盘**：注册 `on_window_should_close`，点窗口 ✕ 时执行 `minimize_window()` 并返回
  `false`；只有托盘菜单「退出」会设置允许退出标记并调用 `app.quit()`，与 MailX 行为一致。
- **原生系统通知**：新邮件走 `CoreEvent::NewMail`，复用 core 的 `for_delivery` 过滤静音账号、
  静音发件人、通知范围和预览隐私；前台运行时按 `settings.notifications.when_focused` 决定是否
  抑制。日程/待办提醒与稍后到期邮件也接入同一通知通道。通知通过 `notify-rust` 发到 Windows
  通知中心，声音设置沿用 MailX 的系统声音开关。
- **事件回主线程**：托盘/菜单/core 事件统一进 `std::sync::mpsc`，由 GPUI 前台任务每 60ms
  拉取并更新界面或弹通知，避免跨线程碰 GPUI 的 `App`。
- **启动入口**：主工程 `package.json` 增加 `desktop:native:dev` / `desktop:native:check` /
  `desktop:native:build`，原 Tauri/WebView 入口保持不变，方便逐项对照。

## 阶段十一：P5.1 — 可配置数据目录 + 设置/占位页替换

- **数据目录可配置**：默认仍打开隔离副本 `verify-data`；启动参数 `--data-dir <path>`
  或环境变量 `MAILX_NATIVE_DATA_DIR` 可显式切换。`settings.json`、主题、通知设置都随数据目录走。
  主工程新增 `desktop:native:dev:copy` / `desktop:native:dev:real`：后者会警告并直接读写
  真实 `%APPDATA%/MailX`，仅用于明确切换后的灰度验证。
- **设置对话框重做**：改为「外观 / 通知 / 快捷键 / 账号 / 联系人 / 其他设置」分组。
  通知页的开关、预览、前台通知、托盘闪烁、优先发件人、提示音、通知范围都能原生修改并
  写回当前数据目录的 `settings.json`；外壳发通知时复用同一份设置。
- **侧栏占位页替换**：
  - 此刻：未读 / 日程 / 待办 / 联系人概览 + 最近邮件，数据来自 core 当前快照；
  - 联系人：core `list_contact_aggregations()` 的真实往来联系人；
  - 账号：core `accounts_list()` 的真实账号列表；
  - 更多：打开设置对话框并列出仍未迁移的 WebView 设置项；
  - 邮箱地址行也可点击进账号页。
- **保留边界**：账号新增/删除、联系人编辑、其余设置页仍未替换；默认不碰真实主库。

## 阶段十二：P5.2 — 写信增强 + 常用设置页 + 原生打包

- **写信编辑器增强**：
  - 原生 `TextInput` 现在维护真实 UTF-16 选区（`set_selected_text_range` / `selected_text_range`
    / `text_length_utf16`），粗体 / 斜体 / 下划线 / 链接 / 列表 / 引用按钮会包裹选中文字，
    无选区时插入可输入模板；保存时标记语法转 HTML。
  - 新增**密送**字段，收件人 / 抄送 / 密送都随草稿写回 core（`draft_update`）。
  - **附件**：📎 按钮弹 Windows 原生文件对话框，文件字节经 `core.add_attachment()` 落到草稿，
    草稿附件区可逐个 `core.remove_attachment()` 移除（跳过内联图片）。
  - **收件人联想**：收件人输入框变化时从 core `list_contact_aggregations()` 匹配联系人，
    点击候选即填入地址。
- **新增常用设置页**：常规 / 收件 / 写信 / 翻译四页，开关与数值直接读写当前数据目录的
  `settings.json`（`patch_setting` 只改单字段，保留其余设置）；外观 / 通知 / 快捷键 / 账号 /
  联系人 / 其他设置保持原有分组。
- **原生打包**：新增 `scripts/package-native.mjs`，`npm run desktop:native:package` 构建
  `--release` 并把 exe + 托盘图标 + `native-version.json`（含 sha256）暂存到
  `target/native/gpui-desktop/`；`desktop:native:package:fast` 复用已有 release 二进制。
  Tauri/WebView 打包入口保持不变，可 A/B 对照。

## 验证截图

- `ondemand_list.png`：真实 1903 封摘要列表 + 顶栏 + tabs + 账户区。
- `detail_core_loaded.png`：点开邮件后右栏显示 core 按需加载的完整正文。
- `sidebar_mailx_v2.png`：按 MailX 真实结构重排后的侧栏（写邮件/此刻/文件夹/
  联系人/日程/待办/更多/标签区/邮箱/账号/设置）+ 三栏 + 真实邮件。
- `write_ops_verify.png`：写操作验证后的界面（收件箱从 1903 → 1901，删除+归档各 1 封）。
- `right_click_menu.png`：邮件行右键弹出的上下文菜单（回复/转发/归档/删除/已读/未读/星标）。
- `undo_toast.png`：归档后左下角的撤销提示条。
- `p0_initial.png`：P0 补齐后的初始三栏（列表/阅读工具栏已换成图标，搜索框占位提示）。
- `p0_search_filtered.png`：输入「阿里云」后 1900 → 221 封，顶栏与列表计数同步。
- `p0_refresh_clicked.png`：点击列表刷新图标后 core 重读成功（1900 封 / 80 ms），搜索词保留。
- `p0_reader_toolbar.png`：选中邮件后的阅读工具栏图标与完整正文。
- `p0_reply_toolbar.png`：点击阅读工具栏「回复」后进入写信视图。
- `planner_todo_empty.png`：待办页接真实 core 数据的空状态提示（0 项 / 可新建）。
- `planner_todo_created.png`：新建待办后显示真实日期、开始时间与右侧详情。
- `planner_todo_done.png`：勾选复选框写回 `done=1`，状态与计数同步。
- `planner_calendar_empty.png`：日历按系统日期动态显示本周（12/14–12/20，今日 19 号）。
- `planner_event_created.png`：新建全天日程后落在周六列并可查看/删除。
- `planner_after_refresh.png`：刷新后 2 条 planner_items 仍存在，证明写回副本库持久化。
- `p1_sent_folder.png`：切换到真实「已发送」文件夹（core 读取 82 封，非模拟分桶）。
- `p1_summary_card.png`：阅读栏显示 core 本地缓存的真实 AI 摘要卡片。
- `p1_translate_result.png`：点击翻译后显示 core 的译文或诚实错误提示。
- `p2_settings_light.png`：浅色设置对话框（跟随系统 / 浅色 / 深色三张预览卡）。
- `p2_settings_dark.png`：切到深色后整窗即时换色（含侧栏、列表、对话框）。
- `p2_dark_mail.png`：深色模式下的 MailX 三栏主界面。
- `p2_shortcuts.png`：`?` 打开的两列键盘快捷键帮助。
- `p3_compose_draft.png`：原生写信视图（三字段 + 格式工具栏 + 多行正文）+ core 草稿状态。
- `p3_compose_saved.png`：`Ctrl+S` 保存后底部显示 `rev 1 → 2`。
- `p3_multiline.png`：多行正文区与 core 自动套用的签名。
- `p3_after_send.png`：`Ctrl+Enter` 发送后回到三栏，状态条显示 core outbox id。
- `p3_reply_draft2.png`：`R` 生成的真实回复草稿（Re 主题 / 原收件人 / 引用正文）。

## 构建 / 运行

```bash
# 本分支使用独立工具链（与 PoC 共用）
export CARGO_HOME=/f/GitHub/mailx-gpui-poc/.cargo
export RUSTUP_HOME=/f/GitHub/mailx-gpui-poc/.rustup
export PATH=/f/GitHub/mailx-gpui-poc/.cargo/bin:$PATH
cargo build -p gpui-desktop

# 或直接从主工程根目录
bun run desktop:native:dev
bun run desktop:native:build
```

## 下一步（迁移路线）

- P0（已完成）：列表工具栏图标、搜索真正过滤、MailX 快捷键与状态提示。
- P1（已完成）：日程/待办真实数据、AI 摘要缓存、线程对话、翻译链路、真实文件夹切换。
- P2（已完成）：多主题/明暗切换、补全快捷键。
- P3（已完成）：写信编辑器原生化 + core 草稿/发送/回复真实链路。
- P4（已完成）：托盘 / 关闭最小化到托盘 / Windows 系统通知 + 主工程启动脚本。
- P5.1（已完成）：可配置数据目录 / 灰度启动脚本、设置分组与通知设置写回、此刻/联系人/账号页替换占位。
- P5.2（已完成）：写信选区富文本 / 密送 / 附件 / 收件人联想、常用设置页、原生打包脚本。
- P5.3（已完成）：收件箱操作栏对齐 MailX 单行 header（标题+账号副标题 / 选择 / 分段 Tabs / 搜索入顶栏）。
- P5.4（已完成）：侧栏图标改用 MailX 同源 hugeicons 大纲 SVG（`src/icons.rs` + `scripts_gen_icons.py`），替换写邮件/此刻/收件箱/未读/星标/草稿/已发送/联系人/日程/待办/更多/账号/设置及顶栏刷新/搜索图标；GPUI 以 `text_color` 单色着色，跟随主题。
- P6（已完成）：「其他设置」11 个占位项全部改为可点开的原生二级页面（`MorePage` 枚举 + `open_more_page` 懒加载）：
  - 接 core 真实数据：规则管理（新建/启停/删除/应用到历史）、标签管理（新建/改名换色/删除）、本地文件夹（新建/删除）；
  - 原生 UI + settings.json 持久化：网络与代理、安全与远程图片、AI 助手 / MCP、同步备份、引导 / 登录同意；
  - 原生状态页：应用菜单（托盘）、端到端加密 / OpenPGP、关于与更新；
  - 默认启动视图跟随 `general.startupView`（收件箱 / 此刻）。
  - 截图：`p6-rules-preview.png`、`p6-tags-preview.png`。
- P7（未开始）：写信编辑器仍是原生轻量版（非完整富文本）；如需进一步对齐 MailX 富文本写信，可继续增强。

详细差距表见 PoC 的 `F:\GitHub\mailx-gpui-poc\README.md` 阶段十、十一。
