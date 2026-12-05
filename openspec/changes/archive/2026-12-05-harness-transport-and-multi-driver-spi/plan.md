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
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `openspec-reviewer` | [Lens-Platform] [Lens-Contract] [Lens-Security] 聚焦集成 `commit diff`、L1/L2/L3 边界、无 `unwrap`/`expect`、跨会话附件拦截、进程组回收与测试断言真伪 | `npm run check` 通过且全部有效高危问题达成两步收敛闭环 | passed | `R1 (clean-pass)`：受测集成提交 `615f35f8cbf2b245a140d77864333c97213c47b5`，独立 `openspec-reviewer` 按 `[Lens-Platform] [Lens-Contract] [Lens-Security]` 核查 `0 findings` 一次通过 |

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

- 受测版本：`615f35f8cbf2b245a140d77864333c97213c47b5`（worktree 本地分支 `feat/harness-transport-and-multi-driver-spi`，基线 `ea3fb365`）
- 执行者与环境：独立 `openspec-tester`（验收日志见 `testing/runs/harness-transport-and-multi-driver-spi/wp4-tester-report.md`）与独立 `openspec-reviewer`（Windows PowerShell / Rust workspace / Node）
- 验证命令及退出码：
  - 提交前全仓门禁 `npm run check`（`check:spec` + `check:web` + `check:rust` 全 workspace `fmt --check` / `clippy -D warnings` / 全量单测与集成测试 / doc tests）→ 退出码 `0`
  - `cargo test -p auriga-harness-driver --all-targets --locked` → 退出码 `0`（单测 `8 passed`，集成 `acp_driver_integration`: `13 passed`）
  - `cargo test -p auriga-transcript --all-targets --locked` → 退出码 `0`（单测 `6 passed`，`anti_bloat_foundation`: `8 passed`，`transcript_integration`: `11 passed`）
  - `cargo test -p auriga-control-plane --all-targets --locked` → 退出码 `0`（单测 `46 passed`）
  - `cargo test -p auriga-host --lib --locked` → 退出码 `0`（单测 `18 passed`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --test mock_acp_harness --test codex_acp_interop --test m2_collab_approvals --test m2_lifecycle_external_backup --test m2_subagent_pi_e2e --locked` → 退出码 `0`（`codex_acp_interop`: `22 passed`；`m2_collab_approvals`: `3 passed`；`m2_lifecycle_external_backup`: `7 passed, 1 ignored`；`m2_subagent_pi_e2e`: `6 passed, 3 ignored`；`workspace_dependency_rules`: `8 passed`；`mock_acp_harness`: `exit 0`）
  - `npm run check:spec` → 退出码 `0`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-026 | 独立 `openspec-tester` | `615f35f8` | passed | `crates/harness-driver` 单测（8 passed）与 `acp_driver_integration`（13 passed）+ `codex_acp_interop`（22 passed）验证严格 `\n`、`U+2028`/`U+2029`、`4 MiB` 分配前拦截、`ALLOW_BLANK_LINES`、`RpcCorrelationId`/`RpcTimeout`、`DriverError::risk_hint()` 及 `on_response_sync` 读线程原子绑定与 `ACP-001`..`ACP-012`/`ACP-INT-03`/`ACP-011` 回归 |
| ACP-027 | 独立 `openspec-tester` | `615f35f8` | passed | `crates/host` 单测（18 passed）与 `workspace_dependency_rules`（8 passed）验证 `DriverTrack` 静态定轨零静默回退、`validate_native_session_track_isolation`、`ShortTtlReadPool<C>`、`HeadlessHost::shutdown()` Step 3 排空与 7-Crate 单向依赖 |
| ACP-028 | 独立 `openspec-tester` | `615f35f8` | passed | `watchdog` 单测与 `acp_028_finite_approval_timeout_and_nonblocking_two_phase_soft_cancel` 验证默认三元组、`Some(250ms)` 有限审批超时、`<150ms` 非阻塞 `SessionCancel`、250ms 宽限到期强杀主进程与孙进程并恢复新回合，及 `ACP-015`/`ACP-016`/`ACP-017`/`ACP-022`/`ACP-023` 回归 |
| ACP-029 | 独立 `openspec-tester` | `615f35f8` | passed | `acp_024_observe_delegation_*` 单测与 `acp_029_ansi_prefilter_and_duplicate_escaped_delegation_e2e` 验证 `64–128 KiB` `\u001b` + `\u4e2d` 字节预筛短路与 `DelegationUpdateProbe` last-wins `Visitor` 无损识别尾部转义覆盖键并兼容 `ACP-015`/`ACP-024` |
| ACP-030 | 独立 `openspec-tester` | `615f35f8` | passed | `TranscriptStore::is_claimed_session_attachment` 单测、`blob_bridge` 单测（含堆分配 40 KB 多附件累计预算）、`acp_025_4a` 与 `acp_030_cross_session_attachment_guard_e2e` 验证缺失依赖 `InternalUnavailable`、跨会话/`cm-*`/`tz-*`/未转正/缺失 `root_session_id` `InvalidRequest`、累计 `2 MiB` 降级与 `3.75 MiB` 单帧拦截 |

- 未执行项与已知限制：本次实测仅运行于 Windows 环境，macOS/Linux 运行态及信号回收需由 CI 三平台矩阵确认；4 项既有 `#[ignore]` 探针/基准用例（`acp_009_real_codex_acp_probe`、`acp_009_real_pi_acp_probe`、`m2_3_baseline_memory_and_idle_reclaim`、`sess_013_cold_snapshot_first_screen_under_200ms`）因依赖外部实名凭据或 Release 基准环境保留跳过。
- 问题关闭依据：WP4 `openspec-reviewer` R1 审视 `0 findings`，WP4 `openspec-tester` 实测 `0` 缺陷，全部回归通过。
