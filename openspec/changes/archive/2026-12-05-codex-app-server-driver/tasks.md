# Tasks

## 1. Phase 2A 开发实现与定向自测

- [x] 1.1 WP1 实现 `crates/harness-driver/src/engines/codex_app_server/`（`CodexAppServerCodec`、`protocol.rs` 防御性 `serde` 模型、`CodexAppServerConnection` 双阶段握手/多 `threadId` 路由器/`-32601` 与风控脱敏映射/`serverRequest/resolved`）并公开导出；完成判据：`cargo test -p auriga-harness-driver --locked` 通过（覆盖 `ACP-031` 单元与跨进程帧边界/容错测试）且无新增 Crate/依赖
- [x] 1.2 WP2 实现 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`（`codex-thread:` 前缀编解码、短 TTL 只读池、`thread/list` + `thread/read(includeTurns: true)` 无重放预览、`thread/delete` 优先且 `-32601` 降级 `thread/archive`、活跃根/子多路泵、`collabAgentToolCall` 发布栅栏、无损 `turn/interrupt` 与宽限强杀、四态审批两阶段提交及 `TurnIdleWatchdog` 联动）；完成判据：`cargo test -p auriga-host --lib --locked` 通过并同步更新 `docs/architecture/modules.md`
- [x] 1.3 WP2 扩展 `blob_bridge.rs`、`harness_adapter/mod.rs` 与 `runtime.rs`，完成 `build_codex_turn_inputs_with_attachments`（`image` Data URL、受控临时 `localImage` 清理、主动载荷防伪装与归属强校验）、双轨静态选路优先级（`Auto` 优先原生、`AURIGA_CODEX_DRIVER=acp` / 仅 ACP 命令保持 `StandardAcp`、禁止运行期静默切轨）及 `HeadlessHost::shutdown()` Step 3 排空；完成判据：`cargo test -p auriga-host --lib --locked` 与 `cargo test -p auriga-host --test codex_acp_interop --locked` 全绿
- [x] 1.4 WP3 新增 `crates/host/tests/codex_app_server_interop.rs`（跨平台内置 Mock `codex app-server` 桩 + 独立 `#[ignore]` 真实 `codex app-server --stdio` L6 探针），覆盖 `ACP-031`..`ACP-035` 全量场景与 Red Check；完成判据：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test --workspace --locked` 全部通过，锁定受测集成 `commit SHA`

## 2. 集成验收与交付检视

- [x] 2.1 WP3 固定本地分支受测集成 `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `ACP-031`..`ACP-035` 验收（含本机 L6 探针实测或准确 `not-run`）与目标 `[Lens-*]` 收敛检视；完成判据：全部阻断问题闭环、`Code Review` 标为 `passed` 且摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 同步合并 `specs/acp-driver/spec.md` 至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-05-codex-app-server-driver/` 并补齐相对链接层级 → ③ 将新增 `### ACP-031`..`### ACP-035` 正文合入 `testing/suites/acp-driver/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确保全绿。
