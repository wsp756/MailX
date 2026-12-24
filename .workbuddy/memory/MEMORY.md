# MailX 项目长期约定

## Git 提交 / 推送
- **所有 commit message 永久默认用中文描述，无需用户再强调**（用户明确要求，2026-12-16："以后都记住用中文提交说明，不需要我再强调了"）。包括标题和正文，每次提交推送都自动执行。
- 提交前必须跑 `cargo fmt --all`，否则 CI 的 Formatting 检查会失败（Rust 各平台 job 都会挂）。
- 提交后确认 CI 状态；格式/测试失败要及时修复。

## 构建 / 测试环境（Windows）
- cargo/rustc 不在 PATH，需用完整路径：`C:\Users\Administrator\.rustup\toolchains\1.94.0-x86_64-pc-windows-msvc\bin\`
- 运行 cargo 前需把该目录加入 PATH，否则 build script（embed-resource 调 rustc）会报 "program not found"。
- 用现有 `target` 目录即可，勿新建隔离 target（缺 MSVC env 会挂）。
- 验证命令：`cargo check --workspace`、`cargo fmt --all -- --check`、`node scripts/check-backend-guardrails.mjs`
- **工具链问题已于 2026-12-21 修复**：原 `rustc_driver-<hash>.dll` 缺失导致 `STATUS_DLL_NOT_FOUND 0xc0000135`。从官方 tar.xz 解压该 DLL 补回工具链 bin 即可。注意 cargo 会优先用 `C:\Users\Administrator\.cargo\bin\rustc.exe`，须在此建指向工具链 rustc 的硬链接，**且每次跑 cargo 都要显式 `export RUSTC=/c/Users/Administrator/.rustup/toolchains/1.94.0-x86_64-pc-windows-msvc/bin/rustc.exe`**（否则 sysroot 找不到 std）。完整命令模板见 2026-12-20.md 日志。
- 环境无 bun：前端用 `node scripts/mcp-sidecar.mjs --release`、`cd frontend && node node_modules/typescript/bin/tsc -b && node node_modules/vite/bin/vite.js build`；打包用 `node scripts/package-windows.mjs`（内部已绕过 bun 前置命令）。

## 已知 pre-existing 测试失败（非新改动引起，已用基线 717a6a9e 复现确认）
- Rust：`v3_upgrade_preserves`（迁移数 72 vs 断言 69）；contacts 相关 4 个（grouping_collapses / shared_address / single_sender_display_name / blocked_priority）
- 前端：`email-view-openpgp.test.tsx`、`local-folders-pane.test.tsx`、`address-popover.test.tsx` 各 1 个（共 3 failed / 2911 passed）

## CI 说明
- commit message 必须中文
- 提交前必须 `cargo fmt --all`（否则 Formatting 步骤失败，所有 Rust job 挂）
- 2026-12-15：格式修复提交 `3f679fd2`。CI 的 `Install Linux desktop dependencies` 步骤偶尔在 runner 上卡很久（环境问题）

## 新增 RPC 命令（host-rpc）必须同步五处注册
- 只加 `host-rpc/src/lib.rs` 的 SHARED_RPC_COMMANDS + domain dispatch 不够；桌面端前端调用会落到 transport 错误（“与桌面应用的通信中断”）。
- 还需同步：① `desktop/src/commands.rs` 的 `desktop_rpc_commands!` 宏；② `desktop/src/main.rs` 的 `generate_handler!`；③ `desktop/src/window_access.rs` 的 MAIN_ONLY 与测试表；④ `desktop/build.rs` 的 AppManifest commands；⑤ `desktop/capabilities/main.json` 的 `allow-<command>` 权限（kebab-case）。
- 用 `cargo test -p mailx-desktop window_access` 验证 manifest/handler/capabilities/allowlist 四方一致。

## 打包（Windows NSIS）
- 环境无 bun；Tauri beforeBuildCommand 需 bun，用 shim（node 转发）或手动跑两步后 `--config '{"build":{"beforeBuildCommand":""}}'` 跳过
- 步骤：node scripts/mcp-sidecar.mjs --release → (cd frontend) tsc -b && vite build → tauri build --bundles nsis
- 输出：target/release/bundle/nsis/MailX_<版本>_x64-setup.exe
- 末尾 `TAURI_SIGNING_PRIVATE_KEY` 报错只影响 updater 增量文件，不影响安装包
