# Tasks

## 1. 控制面 `session_rename` 持久幂等与摘要实时广播实现

- [x] 1.1 WP1 在 `crates/control-plane/src/domain/ops.rs` 新增 `MAX_SESSION_TITLE_CHARS`、`MAX_SESSION_TITLE_BYTES` 与 `normalize_session_title`（`None`/空白归一、首尾裁剪、超长与控制字符校验），并在 `crates/control-plane/src/domain/session_hub.rs` 开放 `pub(crate) fn is_deleting_session`；完成判据：对应纯函数与边界单测（覆盖 `None`、空白、裁剪、200 多字节字符边界、201 字符拒收、超 1024 字节快速拒收及控制字符）全部通过且中文文档注释完整
- [x] 1.2 WP1 在 `crates/control-plane/src/app/mod.rs` 提取共享 `build_session_summary` 辅助方法并替换 `session_rename` 占位入口，完成空白/硬删除守卫校验、5 秒超时 `ControlStore::update_session_title` 持久化、`notify_watch_updated()` 触发 `WatchTopic::SessionsSummary` 广播及脱敏静态错误返回（零 Harness 拉起、零 `clients/*` 改动）；完成判据：`SESS-025` / `SESS-026` 单元测试与跨连接 `ingress` 测试、同步更新后的 `prot_030_031_032` 测试、`cargo test -p auriga-host --test storage_integration --locked`、`npm run check:rust` 与 `npm run check:spec` 全部通过且 `git diff --name-only origin/main..HEAD` 零 `clients/*` 文件

## 2. 集成验收与交付检视

- [x] 2.1 WP2 固定本地分支 `feat/b01-session-rename` 干净受测集成 `commit SHA`，交由独立 `tester` 与独立 `reviewer` 并行完成集成交付门禁验收与收敛检视；完成判据：`SESS-025`、`SESS-026` 及全量检查通过、所有有效高危问题闭环、`## Code Review` 标为 `passed` 且精简摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/session-execution/spec.md` 与 `specs/client-protocol/spec.md` 增量同步合并至 `openspec/specs/session-execution/spec.md` 与 `openspec/specs/client-protocol/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-control-session-rename-b01/` 并将内部指向仓库外部的相对链接补齐一层 `../` → ③ 按单一主归属能力将 `SESS-025`、`SESS-026` 正文与 `Source definitions` 合入 `testing/suites/session-execution/tests.md` 并更新 `Stable IDs`、同步更新 `testing/suites/session-execution/tests.md` 与 `testing/suites/client-protocol/tests.md` 四列 `## 需求关联` 表保持 100% 覆盖 → ④ 运行 `npm run check:spec` 校验全绿（不执行 `git push`）。
