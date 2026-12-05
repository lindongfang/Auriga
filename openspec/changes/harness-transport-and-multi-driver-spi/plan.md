# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在独立 worktree `D:/Project/Auriga/.worktrees/harness-transport-and-multi-driver-spi` 的本地分支 `feat/harness-transport-and-multi-driver-spi` 串行推进 `WP1`–`WP3` 并完成单测/集成自测与文档同步，提交干净的受测集成 `commit SHA`；`WP4` 由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对该同一 `commit SHA` 并行验收与靶向收敛检视。
- 隔离：`tests.md` 已由独立 `openspec-tester` 会话生成；后续集成验收与编码前/交付检视均使用独立只读或隔离验证会话，保护主工作区与用户真实数据。
- 门禁：两道独立门禁——① 编码前（`verify-suite.mjs` 与 `npm run check:spec` 通过后，按绑定 `[Lens-Platform] [Lens-Contract] [Lens-Security]` 审阅 6 份产物并达成收敛判据）；② 集成交付（锁定本地分支干净 `commit SHA` 后并行验收与两步收敛审）。

## Parallel Assessment

- `WP1` → `WP2` → `WP3` → `WP4` 需严格串行推进：
  - `WP2` 依赖 `WP1` 抽离的 `transport`、`engines::acp` 与 `DriverError`；
  - `WP3` 在 `WP2` 拆分后的 `crates/host/src/harness_adapter/` 模块目录内落地 `TurnIdleWatchdog`、ANSI 免疫探针、`BlobAttachmentBridge`（依赖新增的 `HarnessLaunchSpec.root_session_id` 与 `TranscriptStore::is_claimed_session_attachment`）及两阶段非阻塞软取消；
  - `WP4` 依赖 `WP1`–`WP3` 全部代码、测试与文档提交为干净的集成 `commit SHA`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 登记 `ADR-0023`、刷新模块职责边界，并完成 `crates/harness-driver` L1/L2 拆层与协议中立 `DriverError` | none | coder | `docs/architecture/decisions.md`, `docs/architecture/modules.md`, `crates/harness-driver/src/**`, `crates/harness-driver/tests/**` | L1 `transport/{spawner,framing,router}`（严格 `\n` 分帧、`4 MiB` 分配前拦截、`ALLOW_BLANK_LINES`、`RpcCorrelationId`、`RpcTimeout`、`on_response_sync`）、L2 `engines/acp/`、`DriverError`（附风控提示与 `AcpDriverError` 别名）及 L1 单测（`ACP-026`） | `cargo test -p auriga-harness-driver --all-targets --locked` |
| WP2 | 完成 `crates/host/src/harness_adapter/` 多驱动 SPI 拆层、`ShortTtlReadPool<C>` 与 `HeadlessHost::shutdown()` Step 3 排空 | WP1 | coder | `crates/host/src/harness_adapter/**`, `crates/host/src/runtime.rs`, `crates/host/tests/**` | `mod.rs`（三段式门面骨架）、`spi.rs`（`HarnessDriverBackend`、`DriverTrack`、`validate_native_session_track_isolation`）、`read_pool.rs`（`ShortTtlReadPool<C>`）、`drivers/acp_backend.rs`、停机 Step 3 排空及 SPI 单测（`ACP-027`） | `cargo test -p auriga-host --test mock_acp_harness --test workspace_dependency_rules --test codex_acp_interop --test m2_collab_approvals --test m2_lifecycle_external_backup --test m2_subagent_pi_e2e --locked` |
| WP3 | 收口 `TurnIdleWatchdog` 三元组超时、ANSI `\u001b` 免疫字节预筛、`session_blob_refs` 附件强校验与两阶段非阻塞软取消，并补齐 Red Check 与 `ACP-025` 兼容适配 | WP2 | coder | `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/tests/**`, `crates/transcript/src/store.rs`, `crates/host/src/harness_adapter/**`, `crates/host/src/runtime.rs`, `crates/host/tests/**` | `watchdog.rs` 与 `harness_approval_timeout: Option<Duration>`、`observe_delegation` 字节预筛与 last-wins `Visitor`、`HarnessLaunchSpec.root_session_id` + `TranscriptStore::is_claimed_session_attachment` + `blob_bridge.rs`、后台两阶段非阻塞软取消、兼容更新 `acp_025_4a`/`verify_acp025_degrade_and_overbudget_cases` 与 `ACP-026`..`ACP-030` 测试及 `npm run check` 全绿，提交集成 `commit SHA` | `npm run check`（覆盖 `ACP-001`..`ACP-030`、全仓 Rust/Web 与依赖门禁） |
| WP4 | 锁定集成 `commit SHA`，完成独立 `tester` 与 `reviewer` 并行门禁闭环及 OpenSpec 纯文档归档 | WP3 | tester & reviewer | `openspec/changes/harness-transport-and-multi-driver-spi/**`, `openspec/specs/acp-driver/spec.md`, `testing/suites/acp-driver/tests.md`, `openspec/changes/archive/**` | 独立验收与两步收敛检视全绿，纯文档回填与 OpenSpec 原子四步归档提交 | `npm run check:spec`（沿用受测 `commit SHA` 的 `npm run check` 证据） |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立底层 `transport`、`engines::acp` 与 `DriverError` 边界，供宿主拆层引用 | `cargo test -p auriga-harness-driver --all-targets --locked` |
| 2 | WP2 | 拆分 `harness_adapter/` 目录模块并建立 `HarnessDriverBackend` / `DriverTrack` / 停机排空 | `cargo test -p auriga-host --test workspace_dependency_rules --test codex_acp_interop --locked` |
| 3 | WP3 | 在 `WP2` 模块边界上收口看门狗、探针、附件强归属校验、软取消与完整测试并生成集成 `commit SHA` | `npm run check` |
| 4 | WP4 | 针对单一受测集成 `commit SHA` 并行门禁闭环后执行纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harness-transport-and-multi-driver-spi` & `npm run check:spec`（worktree 根目录） | 退出码均为 `0`，OpenSpec 6 产物结构与 `tests.md` 100% 需求覆盖通过 |
| PV2 | `cargo test -p auriga-harness-driver --all-targets --locked`（worktree 根目录） | `ACP-001`..`ACP-012` 与 `ACP-026` 全量通过，零泄露、零告警 |
| PV3 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`（worktree 根目录） | 7-Crate 单向依赖、`auriga-harness-driver` 零依赖 `auriga-contract` 与三平台目标闭包全通过 |
| PV4 | `npm run check`（worktree 根目录） | `check:spec` + `check:web` + `check:rust`（`fmt`、`clippy -D warnings`、全工作区含 `ACP-001`..`ACP-030` 与 `m2_*`/`m3_*`/`m4_*` 测试、doc tests）全部退出码 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立 `openspec-reviewer` | [Lens-Platform] [Lens-Contract] [Lens-Security] 核查 7-Crate 依赖边界、L1 分帧分配前硬上限与空行开关、读线程同步钩子、看门狗与两阶段软取消竞态、ANSI 探针短路安全与 `session_blob_refs` 跨会话强校验 | `verify-suite.mjs --change harness-transport-and-multi-driver-spi` 与 `npm run check:spec` 通过且无未决有效高危项 | passed | `R1 -> R2 (clean-pass)`：R1 闭环 `F-R1-01`/`F-R1-02`/`F-R1-03`，R2 冷启动核查 0 findings |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `openspec-reviewer` | [Lens-Platform] [Lens-Contract] [Lens-Security] 聚焦集成 `commit diff`、L1/L2/L3 边界、无 `unwrap`/`expect`、跨会话附件拦截、进程组回收与测试断言真伪 | `npm run check` 通过且全部有效高危问题达成两步收敛闭环 | pending | 待锁定集成 `commit SHA` 后检视 |

## Main E2E

```yaml
mode: required
```

- 真实入口：通过 `auriga-host` 的 `HeadlessHost` / `ControlPlaneApp` / `HostHarnessAdapter` / `TranscriptStore` 端到端链路驱动受管 ACP 子进程桩（`codex_acp_interop`、`acp_driver_integration`、`m2_*` 集成套件），真实演练会话建连、多端提示词与已转正附件下行投递、反向权限审批流转及两阶段软取消/停机进程回收。
- 数据隔离与清理：所有端到端测试均在独立临时 `--data-dir`、`--log-dir`、隔离工作区与随机临时目录内执行，设置 `keyvault_prefer_hardware = false`；每次测试结束或异常退出均调用 `HeadlessHost::shutdown()` / `AcpConnection::shutdown()` 确定性回收全部受管 PID 与 I/O 线程并清理临时目录。

## Risks

- **旧夹具绕过 `TranscriptStore` 传递附件**：若存在直接构造 `HostHarnessAdapter` 而不走 `HeadlessHost` 的测试直接传入 `attachment_blob_ids`，需核对并同步注入 `TranscriptStore` 与 `claim_for_session` 转正，防止假放行或误破坏。
- **`HeadlessHostConfig` 字段演进兼容性**：将 `harness_suspend_timeout_during_approval` 演进为 `harness_approval_timeout: Option<Duration>` 时，需同步检索并更新全仓构造/测试覆写点并保留 `HostHarnessAdapter` 兼容方法。
- **L1 读线程同步钩子迁移竞态**：`on_response_sync` 必须在 `stdout` 同步读线程收到会话建立响应当场原子绑定路由与状态，才能确保 `ACP-INT-03` 紧邻审批与 `ACP-011` 历史切分不退化。

## Handoff

- 目标工作区：`D:/Project/Auriga/.worktrees/harness-transport-and-multi-driver-spi`（分支 `feat/harness-transport-and-multi-driver-spi`，严禁修改主工作区）。
- 读写规则：编码前需等待 `## Code Review` 编码前门禁标为 `passed`；进入 `apply` 后严格按 `WP1` → `WP2` → `WP3` 完成代码、单测与文档并提交干净 `commit SHA`（保持 `WP4` 复选框 `- [ ]`），再交独立 `tester` 与 `reviewer` 并行验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：待锁定集成 `commit SHA`
- 执行者与环境：待独立 `tester` 与 `reviewer` 执行（Windows PowerShell / Rust workspace / Node >=22）
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-026 | - | - | not-run | 待执行 |
| ACP-027 | - | - | not-run | 待执行 |
| ACP-028 | - | - | not-run | 待执行 |
| ACP-029 | - | - | not-run | 待执行 |
| ACP-030 | - | - | not-run | 待执行 |

- 未执行项与已知限制：待执行
- 问题关闭依据：none
