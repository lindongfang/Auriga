# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在当前分支 `refactor/ha01-harness-descriptor`（基线 `origin/main` `9c13641a`）完成 `crates/host` 核心重构、单元测试与集成测试更新；集成后由独立 `tester` 子会话验收、`reviewer` 子会话检视。
- 隔离：`tests.md` 已由独立 `tester` 子会话起草；编码前门禁与集成交付门禁分别委派不继承 `coder` 开发对话的独立子会话执行。严禁触碰 `crates/harness-driver/**`、`crates/control-plane/**`、`crates/contract/**`、`clients/*`、`crates/host/src/bin/auri.rs`、`crates/host/src/probe_harness.rs` 及除 `WP3` 明确列出外的任何测试与规格文件。
- 门禁：只设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change harness-descriptor-ha01` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅全部 6 份规划产物并标 `passed`）；② 集成交付门禁（锁定本地分支干净 `commit SHA` 后并行完成独立 `tester` 验收与独立 `reviewer` 靶向收敛检视）。

## Parallel Assessment

- 涉及 `crates/host/src/harness_adapter/` 下紧凑耦合的接口（`descriptor.rs`、`spi.rs`、`harness_guardrails.rs`、`acp_backend.rs`、`mod.rs`、`runtime.rs`），采用单工作树按 `WP1 -> WP2 -> WP3 -> WP4` 串行推进，避免同一 crate 内并发写入冲突。
- 集成交付门禁阶段 `WP4` 下的独立 `tester` 与独立 `reviewer` 针对同一个受测只读 `commit SHA` 并行启动，原始日志隔离写入 `.gitignore` 忽略的 `testing/runs/harness-descriptor-ha01/`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 建立 `HarnessDescriptor` 与 `NativeLifecycle` 接线接口并清退并发池/熔断器静态状态表与 SPI 冗余槽位（`SC1`/`SC2`/`SC3`） | none | `coder` | `crates/host/src/harness_adapter/descriptor.rs`, `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_guardrails.rs` | 新建声明式描述符模块，收敛 `HarnessRuntimeStore` 仅存 `{ enabled, customProgram }`，移除 `HarnessConcurrencyGate` 与 `HarnessCircuitBreaker` 锁死及 `spi.rs` 许可字段，补齐描述符与持久化单测 | `cargo test -p auriga-host --lib --locked descriptor` 与 `harness_guardrails` |
| WP2 | 清退 `AcpBackend` `ExternalReadWarmer`/子代理深度速率限流/熔断锁死并物理删除 `read_pool.rs`，门面切换描述符驱动与 `Singleflight` 即用即关（`SC1`–`SC5`），`CodexAppServerBackend` 仅最小编译对齐 | WP1 | `coder` | `crates/host/src/harness_adapter/read_pool.rs`（删除）, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/runtime.rs` | 移除 `ConcurrencyCoordinator`/`PermittedSessionHandle`/`ExternalReadWarmer`/`bind_idle_session_evictor`，门面改用规范路径 `Singleflight` + 单次即关，兼容回填废弃契约字段并保护外围调用签名，保留 `CodexReadWarmer` | `cargo clippy -p auriga-host --all-targets --all-features --locked -- -D warnings` |
| WP3 | 同步更新 3 份授权集成测试覆盖 `ACP-031`..`ACP-033`、`DAEM-024`、`DAEM-033` 并执行关键不变量 Red Check | WP2 | `coder` | `crates/host/tests/agy_acp_guardrails.rs`, `crates/host/tests/i01_workbench_full_stack_e2e.rs`, `crates/host/tests/m2_lifecycle_external_backup.rs` | 完成无门控 `>8` 并发直通、Windows `.cmd` 防遮蔽、`401/403/429` 零锁死、`LoginEnvSnapshot` 原样透传、`Singleflight` 即关零驻留及全栈回归测试更新 | `cargo test -p auriga-host --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP4 | 固定本地集成 `commit SHA`，完成独立 `tester` 全量验收与独立 `reviewer` 交付检视，达成闭环后执行原子归档 | WP1, WP2, WP3 | `tester`, `reviewer` | `openspec/changes/harness-descriptor-ha01/{plan.md,tasks.md}`, `openspec/specs/{acp-driver,host-daemon}/spec.md`, `testing/suites/{acp-driver,host-daemon}/tests.md` | 运行全部必需用例并存入 `testing/runs/harness-descriptor-ha01/`，达成两步收敛门禁闭环并回填摘要，随后执行归档四步 | `npm run check:spec` 与 `npm run check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立底层 `HarnessDescriptor` 与重构 `spi.rs`/`harness_guardrails.rs` 共享类型 | `cargo test -p auriga-host --lib --locked` |
| 2 | WP2 | 消费 `WP1` 新接口重构门面、`AcpBackend`、`runtime.rs` 并删除 `read_pool.rs` | `cargo clippy -p auriga-host --all-targets --all-features --locked -- -D warnings` 与 `codex_app_server_interop` / `git_worktree_isolation` |
| 3 | WP3 | 对齐集成测试断言至新行为并跑通 `auriga-host` 全套与依赖门禁 | `cargo test -p auriga-host --locked` 与 `workspace_dependency_rules` |
| 4 | WP4 | 基于干净集成 `commit SHA` 执行独立验收、交付检视与原子归档 | `npm run check:spec` 与 `cargo test -p auriga-host --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harness-descriptor-ha01` & `npm run check:spec`（仓库根目录） | OpenSpec 变更目录结构、双向 WP 绑定、100% 增量场景覆盖与全仓长期套件一致性检查全部退出码 `0` |
| PV2 | `cargo fmt --all --check` & `cargo clippy -p auriga-host --all-targets --all-features --locked -- -D warnings`（仓库根目录） | 全工作区格式干净，`auriga-host` 零 warning 编译通过 |
| PV3 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 7-Crate 单向依赖、`auriga-harness-driver` 零 `auriga-contract`、零新增第三方依赖全绿通过 |
| PV4 | `cargo test -p auriga-host --locked`（仓库根目录） | 覆盖 `ACP-031`..`ACP-033`、`DAEM-024`、`DAEM-033` 及未改动长期回归（`codex_app_server_interop`、`codex_acp_interop`、`git_worktree_isolation`、`driver_model_permission_switch`）100% 通过，`DAEM-025`（缺官方已登录 `agy` 时）按规则记 `not-run` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Security] [Lens-Contract]` 审阅 `proposal`/`specs`/`design`/`tests`/`plan`/`tasks` 与无 Shell/`.cmd` 拦截/IPC 剥离/兼容性默认值/范围边界 | `verify-suite.mjs` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` 遗留 | passed | R1 (clean-pass): 独立审阅 proposal/specs/design/tests/plan/tasks 并交叉核验 `crates/host`、`auri.rs`、`crates/platform/src/env.rs` 及范围外测试兼容边界，[Lens-Platform]/[Lens-Security]/[Lens-Contract] 0 blocker / 0 major |
| 集成交付门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Security] [Lens-Contract]` 核查集成 `commit SHA` diff、零越界修改、进程树回收、脱敏与测试断言防假阳性 | 全部有效高危问题达成两步收敛闭环 | pending | 待 `WP3` 锁定集成 `commit SHA` 后审阅 |

## Main E2E

```yaml
mode: required
```

- 端到端入口与范围：`crates/host/tests/agy_acp_guardrails.rs`、`crates/host/tests/i01_workbench_full_stack_e2e.rs` 与 `crates/host/tests/m2_lifecycle_external_backup.rs`，装配真实 `HeadlessHost` / `HostHarnessAdapter`、`AttachedOwnerPipe`、Direct TLS 1.3 `RemoteGateway`、双轨数据库与跨进程 Mock CLI 桩。
- 数据隔离与清理：所有端到端运行使用独立随机临时 `--data-dir`、`--log-dir` 与工作区，测试结束及停机后验证受管子孙 PID 进程表归零、`host.lock` 释放与日志零泄漏。

## Risks

- **范围外兼容性风险**：`auri.rs`、`codex_app_server_interop.rs` 与 `git_worktree_isolation.rs` 依赖既有公开函数及 `CodexReadWarmer` TTL 接口；已在 `design.md` 冻结保留签名且严格隔离开范围外文件。
- **Windows PATH 遮蔽风险**：`PATH` 中 `.cmd` 包装脚本若先于原生 `.exe` 被发现，可能误触发未发现或批处理拦截；`HarnessDescriptor::detect_binary_in_env` 在 Windows 强制跳过 `.cmd`/`.bat` 仅检索 `[".exe", ".com", ""]`。
- **真机官方 `agy` L6 前提风险**：当前测试环境可能缺少官方 `agy` 二进制或本机独立登录态；严格按规则不以 Mock 代签，缺前提时在验收报告准确记为 `not-run`。

## Handoff

- `WP1`（声明式描述符与守卫瘦身）、`WP2`（清退读池与并发/熔断运行干预）及 `WP3`（三份集成测试更新与 `list_singleflight` 红检）均已在本地分支 `refactor/ha01-harness-descriptor`（基于 `origin/main` `9c13641a`）完成并通过全量本地校验；现提交受测集成快照（`tasks.md` `2.1` 仍为 `- [ ]`），移交独立 `tester` 与 `reviewer` 子会话并行执行集成交付门禁（原始测试产物存 `.gitignore` 忽略的 `testing/runs/harness-descriptor-ha01/`）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：待 `WP3` 锁定受测集成 `commit SHA`
- 执行者与环境：待定
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-031 | 待定 | 待定 | not-run | 待集成后执行 |
| ACP-032 | 待定 | 待定 | not-run | 待集成后执行 |
| ACP-033 | 待定 | 待定 | not-run | 待集成后执行 |
| DAEM-024 | 待定 | 待定 | not-run | 待集成后执行 |
| DAEM-025 | 待定 | 待定 | not-run | 待核查真实官方 `agy acp` 前提 |
| DAEM-033 | 待定 | 待定 | not-run | 待集成后执行 |

- 未执行项与已知限制：待执行
- 问题关闭依据：none
