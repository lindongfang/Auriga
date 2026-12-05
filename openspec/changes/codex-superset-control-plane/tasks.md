# Tasks

## 1. Phase 2B-1 开发实现与定向自测

- [x] 1.1 WP1 扩展 `crates/contract` 与 `crates/transcript`：新增 `HarnessCapabilities`、五组会话超集指令/响应（`effort`/`steer`/`fork`/`revert`/`review`）、`FileDiffPayload`/`TurnUsagePayload` 及 `wire_samples.json` 更新，并将 `transcript.db` 从 v4 单事务升级至 v5（`session_turn_anchors`、事件 Diff/Usage 列、`df-` 只读 Diff Blob 与 `revert_session_turns` 原子裁剪清理）；完成判据：`cargo test -p auriga-contract --locked` 与 `cargo test -p auriga-transcript --locked` 全绿且 `auriga-contract` 零新增外部运行时依赖
- [x] 1.2 WP2 扩展 `crates/harness-driver/src/engines/codex_app_server/` 及 `crates/harness-driver/src/{error.rs,transport/router.rs}`：实现 `turn/start.effort`、`turn/steer`（携 `expectedTurnId`）、`thread/fork`、`thread/revert`（遇 `-32601` 精确返 `CapabilityUnsupported` 绝不降级 `thread/rollback`）与 `review/start` 请求、`error.data`/`error.message` 中 `activeTurnNotSteerable` 等结构化拒绝标记脱敏白名单透传及 `turn/diff/updated`、`item/fileChange/patchUpdated`、`thread/tokenUsage/updated`、`thread/reverted` 防御性解码与错误/日志全路径脱敏；完成判据：`cargo test -p auriga-harness-driver --locked` 通过
- [x] 1.3 WP3 扩展 `crates/control-plane` 与 `crates/host`：补齐 `HarnessPort`/`HarnessSessionHandle`/`SnapshotWriteSink`/`BlobLeasePort` 超集端口、唯一根 `SessionActor` 串行定序（锚点跟踪、`AccessScope` 权限门禁、`SessionRevert` 换代 `StreamReset` 广播、控制面 `16 KiB`/`64 KiB` Diff 裁剪与 `df-` Blob 旁路），以及 `CodexAppServerBackend`/`AcpBackend`/`HostHarnessAdapter` 能力诚实声明与 v5 快照适配；完成判据：`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib --locked` 通过
- [x] 1.4 WP4 同步导出 `clients/packages/contract-client/src/generated/contract.ts` 与强类型映射（含 `clients/tests/` 正负向类型检验与 `desktop-workbench` 最小兼容编译适配，零 UI 重构），新增 `crates/host/tests/` 全链路 Mock 验收套件与本机真实 `codex app-server --stdio` L6 超集探针，并在 `docs/architecture/{modules,protocol}.md` 沉淀双轨 `DriverRegistry` + `HarnessCapabilities` 接入范式；完成判据：`npm run check:web`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `cargo test --workspace --locked` 全绿，锁定受测集成 `commit SHA`

## 2. 集成验收与交付检视

- [ ] 2.1 WP4 固定本地分支受测集成 `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成全量用例验收（含本机真实 Codex L6 探针或准确 `not-run`）与目标 `[Lens-*]` 收敛检视；完成判据：全部阻断问题闭环、`Code Review` 标为 `passed` 且摘要回填 `plan.md`

## Workflow follow-up

- 待集成交付门禁通过且用户授权归档后，按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（严禁使用任务复选框）：① 将 `specs/{client-protocol,acp-driver,session-execution,session-transcript}/spec.md` 同步合并至对应长期规格 → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-codex-superset-control-plane/` 并补齐相对链接层级 → ③ 将新增稳定用例正文合入对应长期套件 `testing/suites/<capability>/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确保全绿。
