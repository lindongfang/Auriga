# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在当前分支 `issue354_auriga` 完成 `crates/host` 核心实现、单元测试与集成测试；集成后由独立 `tester` 子会话验收、`reviewer` 子会话检视。
- 隔离：`tests.md` 由不继承规划/编码对话的独立 `tester` 子会话起草；编码前门禁与集成交付门禁分别委派不继承开发对话的独立 `reviewer` 子会话执行。严禁修改 `crates/control-plane/**`、`crates/contract/**`、`crates/harness-driver/**`、`crates/platform/**`、`crates/transcript/**`、`crates/remote-gateway/**`、`clients/*` 及 `Cargo.toml`/`Cargo.lock`。
- 门禁：只设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change codex-shared-daemon-idle-sleep` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅全部 6 份规划产物并标 `passed`）；② 集成交付门禁（锁定本地分支干净 `commit SHA` 后并行完成独立 `tester` 验收与独立 `reviewer` 靶向收敛检视）。

## Parallel Assessment

- `WP1`（实现配置透传、`InFlightOpGate::activity_epoch`、`watch_active_idle_sleep`、`try_sleep_idle_active_instance` 与单元测试）与 `WP2`（编写缩时休眠/活动重置/透明重拉起/临界竞态集成测试并跑通全工作区检查）均集中在 `auriga-host` crate，采用单工作树 `WP1 -> WP2 -> WP3` 串行推进，避免并发修改同一 crate 引发构建锁与语义漂移。
- `WP3` 阶段独立 `tester` 与独立 `reviewer` 针对同一个干净受测 `commit SHA` 并行执行验收与检视，原始日志隔离写入 `.gitignore` 忽略目录 `testing/runs/codex-shared-daemon-idle-sleep/`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 `SharedCodexDaemon` 可配置空置休眠阈值与环境变量解析、`InFlightOpGate::activity_epoch`、弱引用无丢唤醒监督器、`try_sleep_idle_active_instance` 零 TOCTOU 切出、`HostHarnessAdapter` 单实例配置透传及核心单元测试（`SC1`–`SC3`） | none | `coder` | `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/runtime.rs` | 完成核心休眠回收机制与配置链路，补齐阈值归一化/环境解析、`InFlightOpGate` 纪元唤醒及单实例不分叉单元测试 | `cargo test -p auriga-host --lib --locked codex_app_server_backend` 与 `cargo clippy -p auriga-host --all-targets --locked -- -D warnings` |
| WP2 | 编写缩时自动休眠、活跃路由保活与一元 RPC 重置计时、休眠后历史会话透明 `thread/resume` 重拉起、空置到期临界高并发竞态零报错及 `0`/`None` 关闭自动休眠集成测试，完成 Red Check 与全工作区验证并提交受测 SHA（`SC2`–`SC5`） | WP1 | `coder` | `crates/host/tests/codex_app_server_interop.rs`, `crates/host/tests/mock_codex_app_server.rs` | 落地 `ACP-055` 端到端集成测试，执行不变量 Red Check，确保全工作区检查全绿并提交受测集成 `commit SHA` | `cargo test -p auriga-host --test codex_app_server_interop --locked`、`npm run check:spec` 与 `npm run check:rust` |
| WP3 | 锁定受测集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 靶向收敛检视，回填摘要并执行原子四步归档 | WP1, WP2 | `tester`, `reviewer` | `openspec/changes/codex-shared-daemon-idle-sleep/{plan.md,tasks.md}`, `openspec/specs/acp-driver/spec.md`, `testing/suites/acp-driver/tests.md` | 运行全部必需用例并记录日志至 `testing/runs/codex-shared-daemon-idle-sleep/`，达成门禁收敛 `passed`，随后纯文档提交四步归档 | `npm run check:spec` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 `SharedCodexDaemon` 空置休眠状态机与宿主配置透传，确保单测与 Clippy 无告警 | `cargo test -p auriga-host --lib --locked` |
| 2 | WP2 | 基于 `WP1` 完成缩时/竞态/透明重拉起端到端集成验收并验证全工作区检查 | `npm run check:rust` 与 `npm run check:spec` |
| 3 | WP3 | 基于受测集成 `commit SHA` 完成独立门禁闭环与纯文档原子归档 | `npm run check:spec` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-shared-daemon-idle-sleep` & `npm run check:spec`（仓库根目录） | OpenSpec 变更产物结构、WP 双向绑定、100% 增量场景覆盖与长期套件一致性校验退出码 `0` |
| PV2 | `cargo test -p auriga-host --lib --locked codex_app_server_backend` & `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | `codex_app_server_backend` 单元测试与 7-Crate 单向依赖门禁全绿 |
| PV3 | `cargo test -p auriga-host --test codex_app_server_interop --locked`（仓库根目录） | `ACP-055` 及既有 Codex 共享守护集成用例 100% 通过，OS 进程表零残留 |
| PV4 | `npm run check:rust`（仓库根目录） | `build:web`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 及全工作区单元/集成/文档测试全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Contract] [Lens-Security]` 审阅 6 份规划产物、弱引用防环、`activity_epoch` 零 TOCTOU、单实例配置同步与写范围边界 | `verify-suite.mjs --change codex-shared-daemon-idle-sleep` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | R1 直通（0 blocker, 0 major）：已核对 `codex_app_server_backend.rs`、`harness_adapter/mod.rs`、`runtime.rs`、`mux.rs` 与 `mock_codex_app_server.rs`，确认弱引用防环、`activity_epoch`+`enable()`/`borrow_and_update()` 防丢唤醒与零 TOCTOU 复核、`HostHarnessAdapter` 单实例同步、30 天上界钳制、写范围及 `ACP-055` 防假阳性均成立；`verify-suite.mjs` 与 `npm run check:spec` 均通过（exit 0）。minor 实施提示：`watch_active_idle_sleep` 对 `route_rx.changed()` 返回 `Err` 时需显式退出且可直接读取 `*route_rx.borrow_and_update()`；`ensure_idle_sleep_watcher` 须先检查运行时与取消/停机标志再置位 `idle_watcher_spawned` |
| 集成交付门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Contract] [Lens-Security]` 核查集成 `commit SHA` diff、零越界修改、进程组休眠回收与并发防假阳性 | 全部有效高危问题达成两步收敛闭环 | passed | 绑定受测 SHA `1417d5ab129ec923c7fe269fbc77424f82121ec8`；R1 clean-pass（`0 blocker / 0 major / 0 minor`），实跑 `verify-suite`、`check:spec`、`workspace_dependency_rules`、`codex_app_server_backend` 单测与 `acp_055` 全绿 |

## Main E2E

```yaml
mode: required
```

- 端到端入口与范围：`crates/host/tests/codex_app_server_interop.rs`，装配真实 `HeadlessHost`、`ControlPlaneApp`、`SessionActor`、`HostHarnessAdapter` 与跨进程 `mock_codex_app_server`。
- 数据隔离与清理：所有端到端用例使用独立随机临时 `data_dir`/`log_dir`/工作区目录；全程校验受管守护进程在空置休眠后、重拉起后及 `HeadlessHost::shutdown()` 后 OS PID 精确归零无孤儿残留。

## Risks

- **短休眠阈值并发竞态与调度抖动风险**：若集成测试对“保活不休眠”窗口使用过短阈值，CI 并发负载下可能误触发。缓解措施：保活/重置计时采用合理缩时窗口（如 `250ms`–`400ms`），而高并发临界竞态用例专门验证临界切出窗口下无论哪一侧先抢到锁均 100% 成功无报错。
- **监督任务强引用环阻塞 `Drop` 风险**：若后台 `watch_active_idle_sleep` 在 `.await` 期间直接持有 `Arc<SharedCodexDaemon>`，将阻碍 `SharedCodexDaemon::Drop` 触发。缓解措施：仅持有 `Weak<SharedCodexDaemon>`，并将 `idle_config_notify` 包装为独立 `Arc<Notify>` 在 `drop(daemon)` 后再 `.await`。

## Handoff

- 编码前门禁标 `passed` 后由 `coder` 按 `WP1 -> WP2` 顺序在当前分支 `issue354_auriga` 实施并提交干净受测 `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`），再移交独立 `tester` 与 `reviewer` 并行执行 `WP3`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测集成 `commit SHA`：`1417d5ab129ec923c7fe269fbc77424f82121ec8`（分支 `issue354_auriga`，基线 `b848c05b`）。
- 关键不变量 Red Check 已在受测 SHA 前置完成验证（临时禁用 `ensure_idle_sleep_watcher` 后 `acp_055` 在 `[reset-phase-pid1]` 失败并立即还原通过）；独立 `tester` 原始运行日志存入被忽略目录 `testing/runs/codex-shared-daemon-idle-sleep/`。
- 环境限制说明：当前独立 Git Worktree 下未安装 `clients/node_modules`，因此 `npm run check:rust` 中的前置 `npm run build:web`（`tsc`）及依赖前端构建产物的桌面全特性集未在此无 `node_modules` worktree 运行（本次变更 `clients/*` 零改动）；全工作区 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、工作区全部库/二进制/集成/文档测试及全部目标门禁均已实测通过。

| 验收项 | 覆盖范围 / 测试入口 | 执行数量 | 退出码 | 结果 | 日志路径 |
| --- | --- | --- | --- | --- | --- |
| `PV1` | `verify-suite.mjs --change codex-shared-daemon-idle-sleep` & `npm run check:spec` | 4 change cases + 13 active + 48 archived + 12 suites (288 cases, 236/236 scenarios) | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv1-spec.log` |
| `PV2`（单测/依赖） | `codex_app_server_backend` / `harness_adapter` / `workspace_dependency_rules` | 9 passed + 28 passed + 8 passed | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv2-unit-deps.log` |
| `PV3`（集成/Worktree） | `codex_app_server_interop` & `git_worktree_isolation` | interop 11 passed / 5 ignored（L6 实机不在本变更范围）；worktree 2 passed | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv3-interop.log`, `testing/runs/codex-shared-daemon-idle-sleep/pv3-worktree.log` |
| `PV4`（格式/Clippy） | `cargo fmt --all --check` & `cargo clippy --workspace --all-targets --locked -- -D warnings` | 全工作区全部 targets | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv4-lint.log` |
| `ACP-050` | `acp_050_shared_daemon_multi_workspace_single_pid_singleflight_and_zero_crosstalk` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv3-interop.log` |
| `ACP-051` | `acp_051_worktree_unsubscribe_and_delete_while_shared_daemon_alive` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv3-interop.log` |
| `ACP-052` | `acp_052_draining_swap_idle_crash_silent_resume_and_shutdown_zero_processes` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv3-interop.log` |
| `ACP-055` | `acp_055_shared_daemon_idle_sleep_reset_transparent_resume_and_race_safety` + 4 项单测 | 1/1 集成 + 4/4 单测 | `0` | `passed` | `testing/runs/codex-shared-daemon-idle-sleep/pv3-interop.log`, `testing/runs/codex-shared-daemon-idle-sleep/pv2-unit-deps.log` |
