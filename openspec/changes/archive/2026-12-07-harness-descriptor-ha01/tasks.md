# Tasks

## 1. 声明式描述符接线与运行干预清退

- [x] 1.1 WP1 建立 `crates/host/src/harness_adapter/descriptor.rs`（`NativeLifecycle`、`HarnessDescriptor` 保守默认实现、`CodexDescriptor`、`AgyDescriptor`、`PiDescriptor`、`GenericAcpDescriptor`），瘦身 `harness_guardrails.rs` 为 `{ enabled, customProgram }` 持久化并移除 `HarnessConcurrencyGate` 与 `HarnessCircuitBreaker` 锁死逻辑，移除 `spi.rs` 中的许可/熔断冗余字段；完成判据：`descriptor` 与 `harness_guardrails` 单元测试全绿。
- [x] 1.2 WP2 物理删除 `crates/host/src/harness_adapter/read_pool.rs`，重构 `acp_backend.rs`、`mod.rs`、`runtime.rs` 并最小编译对齐 `codex_app_server_backend.rs`（保留 `CodexReadWarmer` 与外部兼容签名），清退 `ConcurrencyCoordinator`、`bind_idle_session_evictor`、`ExternalReadWarmer` 及子代理深度/速率拦截并实现门面规范路径 `Singleflight` 即用即关与废弃协议字段安全回填；完成判据：`cargo clippy -p auriga-host --all-targets --all-features --locked -- -D warnings` 零告警通过且 `codex_app_server_interop`/`git_worktree_isolation` 无退化。
- [x] 1.3 WP3 同步更新 `agy_acp_guardrails.rs`、`i01_workbench_full_stack_e2e.rs` 与 `m2_lifecycle_external_backup.rs`，完成关键不变量 Red Check 验证，确保 `cargo fmt --all --check`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-host --locked` 与 `npm run check:spec` 全绿，核对 `git status` 无范围外改动并提交干净的本地分支受测集成 `commit SHA`。

## 2. 集成验收与交付检视

- [x] 2.1 WP4 基于受测集成 `commit SHA`，委派不继承开发对话的独立 `tester`（执行 `tests.md` 全部用例并将原始日志存入本地 `testing/runs/harness-descriptor-ha01/`）与独立 `reviewer`（按绑定 `[Lens-*]` 执行两步收敛交付检视），回填 `plan.md` `Verification Results` 与 `Code Review` 状态为 `passed`；完成判据：必需用例通过、`DAEM-025` 如实判定、所有有效高危问题闭环。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，且不自动推送远端）：① 将 `specs/acp-driver/spec.md` 与 `specs/host-daemon/spec.md` 合并至 `openspec/specs/` 对应长期规格 → ② 将变更目录移至 `openspec/changes/archive/2026-12-07-harness-descriptor-ha01/` 并核对相对链接层级 → ③ 将修订用例合入 `testing/suites/{acp-driver,host-daemon}/tests.md`、清理已废弃 `ACP-047`/`ACP-048` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与全仓验证确认全绿并创建本地归档 commit。
