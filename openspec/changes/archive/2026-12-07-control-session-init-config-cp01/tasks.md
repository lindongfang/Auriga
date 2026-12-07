# Tasks

## 1. 控制面创建期初始配置透传与 10 分钟自然空闲卸载实现

- [x] 1.1 WP1 在 `crates/control-plane/src/domain/session_config.rs` 实现 `is_unprobed_standard_acp`、`validate_configured_against_capabilities` 与 `validate_initial_session_config`，并在本文件补充全分支单元测试与中文文档注释；完成判据：`cargo test -p auriga-control-plane session_config --locked` 全绿通过。
- [x] 1.2 WP1 打通 `SessionHub::create_session_with_options`、`ControlPlaneApp::session_create` 初始配置校验与冷态 `SessionConfigSnapshot` 回显，重构 `ActorContext::ensure_harness_ready_with_target_config` 与 `handle_update_config` 实现首次唤醒复核、失败原子回收及修复无死锁，并将 `DEFAULT_IDLE_RECLAIM_SECONDS` 收敛为 `600`；完成判据：在 `tests.rs` 与 `m2_tests.rs` 补齐 `SESS-033`、`SESS-034`、`PROT-037` 与未决 `elicitation` 防误卸单测（含核心不变量 Red Check），`cargo test -p auriga-control-plane --locked` 全绿通过。
- [x] 1.3 WP1 同步更新经确认的既有默认阈值回归断言（`crates/control-plane/src/tests.rs:346`、`crates/control-plane/src/m2_tests.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs:320`）与 `docs/architecture/operations.md:61`，保持 `crates/host/src/**`、`crates/contract/**` 与 `clients/**` 零改动，执行全仓 Rust 检查并锁定干净受测集成 `commit SHA`；完成判据：`cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings`、`npm run check:rust` 与 `npm run check:spec` 全部退出码 `0`。

## 2. 集成验收与交付检视

- [x] 2.1 WP2 固定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成验收测试（`SESS-033`、`SESS-034`、`SESS-014`、`SESS-019`、`PROT-037`）与交付靶向收敛检视；完成判据：必需用例全部通过、阻断问题全部闭环、`Code Review` 集成交付门禁标为 `passed` 且精简摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将增量规范合并至 `openspec/specs/session-execution/spec.md` 与 `openspec/specs/client-protocol/spec.md`；② 将 `openspec/changes/control-session-init-config-cp01/` 移至 `openspec/changes/archive/2026-12-07-control-session-init-config-cp01/` 并补齐外部相对链接层级；③ 按单一主归属将修订后的 `SESS-014`、`SESS-019` 与新增 `SESS-033`、`SESS-034` 合并至 `testing/suites/session-execution/tests.md`，将 `PROT-037` 合并至 `testing/suites/client-protocol/tests.md`，同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表；④ 运行 `npm run check:spec` 与适用检查确保全绿。
