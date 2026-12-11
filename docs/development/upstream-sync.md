---
title: 本地 fork 与上游同步
description: upstream 远端、保留改动清单、迁移与命名约定，以及合并冲突的解决原则
---

# 本地 fork 与上游同步

本仓库是 MailX 的本地 fork，在上游功能之上叠加了一批自研能力。为让后续同步尽量自动、冲突尽量可预期，约定如下。

## 远端

- `origin`：本地 fork 的远端，日常推送到这里。
- `upstream`：上游作者仓库 `https://github.com/GuqierMcl/MailX.git`，只用于拉取。

同步前先更新引用：`git fetch upstream --tags`。不要对 `upstream` 推送。

## 保留改动清单

以下能力属于本地 fork，合并时以本地版本为准：

- 来信自动规则：条件/动作、来信与历史手动应用、按账号独立。
- 按账号通讯录与多分组。
- POP3 轮询间隔设置、新邮件逐条摘要浮窗、托盘未读提醒。
- 收件箱下的“未读邮件”视图与未读加粗。
- 写信增强：格式刷、表格、Markdown/HTML、内置模板、全选排除签名。
- 关闭本地星标提示、已发送副本导出 `.eml` 修复。

这些能力集中在自研模块与少量共享文件里；共享文件冲突时保留本地改动，同时吸收上游新增内容。

## 数据库迁移约定

上游的 `core/src/storage/migrations.rs` 保持原样，不做本地修改，以便上游迁移可以直接合入。本地迁移单独放在 `core/src/storage/local_migrations.rs`：

1. 本地条目用 `LOCAL_KEYS` 中的 `key` 作为稳定身份，`version` 由 `EFFECTIVE` 运行时分配，不手写。
2. 启动路径使用 `local_migrations::EFFECTIVE`，不用 `MIGRATIONS`。`EFFECTIVE` 的拼接顺序是：上游全部迁移 → 本地迁移，再统一重编号为连续序列。
3. 上游新增迁移只需追加到 `migrations.rs`，会自动排在本地迁移之前；本地新增迁移追加到 `local_migrations.rs` 的 `LOCAL`。两边互不改动对方文件，合并零冲突。
4. `validate_manifest` 要求版本从 1 开始连续，`verify_history` 逐项校验版本与 SQL checksum。已发布条目的 SQL 与顺序不可变更；新增只能追加。
5. 本地迁移版本号随上游迁移数量变化，不依赖固定数字；查询时用稳定 key，不要用硬编码版本号。

## 命名约定

为降低与未来上游同名符号冲突的概率，本地自研的 IPC 命令使用命名空间前缀：

- 自动规则：`local_rules_*`（前端方法名保持语义化，如 `listMailRules`）。
- 通讯录：`local_ab_*`。

数据库表名（如 `mail_rules`、`address_book`）已是本地独有，无需前缀。locale key 若与上游同名概念不同，使用本地专属 key 名。

## 同步流程

1. `git fetch upstream --tags`，确认要合入的版本。
2. 先把本地未提交改动提交成基线，避免脏工作区合并。
3. 以 `--no-commit --no-ff` 合并；冲突按"保留本地功能 + 吸收上游新增"解决。
4. 迁移文件冲突时，以上游版本为准恢复 `migrations.rs`，本地条目保持在 `local_migrations.rs`。
5. 重新生成类型与权限清单，跑验证命令。
6. 确认无误后提交合并，并按需打包自测。

## 验证命令

合并后至少执行：

```bash
bun run typecheck
bun run i18n:check
bun run guardrails:check
bun run types:check
cargo fmt --all -- --check
cargo test -p mailx-core --lib migrations::tests
cargo test -p mailx-core --lib local_migrations::tests
```

`guardrails:check` 校验 IPC 注册、权限与生成类型一致；`types:check` 校验 Rust DTO 与前端类型一致。两者在命名或接口变更后必须全部通过。
