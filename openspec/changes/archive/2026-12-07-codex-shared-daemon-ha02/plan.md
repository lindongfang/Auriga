# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在当前新功能分支 `feat/ha02-codex-shared-daemon`（基线 `origin/main` `c3a6eb70`）完成 `crates/host` 共享守护重构、单元测试、Mock 模拟桩扩展与集成测试更新；集成后由独立 `tester` 子会话验收、`reviewer` 子会话检视。
- 隔离：`tests.md` 由不继承规划/编码对话的独立 `tester` 子会话起草；编码前门禁与集成交付门禁分别委派不继承 `coder` 开发对话的独立子会话执行。严禁修改 `crates/control-plane/**`、`crates/contract/**`、`crates/harness-driver/**`、`clients/*`、`crates/host/src/harness_adapter/{mod.rs, spi.rs, descriptor.rs}`、`crates/host/src/runtime.rs` 及 `Cargo.toml`/`Cargo.lock`。
- 门禁：只设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change codex-shared-daemon-ha02` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅全部 6 份规划产物并标 `passed`）；② 集成交付门禁（锁定本地分支干净 `commit SHA` 后并行完成独立 `tester` 验收与独立 `reviewer` 靶向收敛检视）。

## Parallel Assessment

- `WP1`（重构 `codex_app_server_backend.rs` 与单元测试）与 `WP2`（升级 `mock_codex_app_server.rs`、扩展 `codex_app_server_interop.rs` 与适配 `git_worktree_isolation.rs`）均在同一 `auriga-host` crate 下强依赖耦合，采用单工作树按 `WP1 -> WP2 -> WP3` 串行推进，避免多 Agent 并发写同一 crate 引发构建锁与语义漂移。
- 集成交付门禁 `WP3` 阶段下的独立 `tester` 与独立 `reviewer` 针对同一个受测只读 `commit SHA` 并行启动，原始日志隔离写入被 `.gitignore` 忽略的 `testing/runs/codex-shared-daemon-ha02/`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `CodexAppServerBackend` 落地 `SharedCodexDaemon`、中立空目录、`-c thread_unload_delay_secs=5`、`thread/unsubscribe` 解锁、双代平滑换血、软取消隔离与崩溃自愈并移除 `CodexReadWarmer`（`SC1`–`SC5`） | none | `coder` | `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` | 重构 `codex_app_server_backend.rs` 全面接入 `CodexMultiplexClient` 与 `DaemonOpLease`，保留最小外部兼容签名，补齐核心状态机/参数/隔离单元测试 | `cargo test -p auriga-host --lib --locked codex_app_server_backend` 与 `cargo clippy -p auriga-host --all-targets --locked -- -D warnings` |
| WP2 | 升级模拟桩并扩展/适配端到端集成测试覆盖 `ACP-035`、`ACP-036`、`ACP-050`–`ACP-053` 及 `git_worktree_isolation.rs` 回归，完成 Red Check 与全工作区验证后提交受测集成 SHA | WP1 | `coder` | `crates/host/tests/mock_codex_app_server.rs`, `crates/host/tests/codex_app_server_interop.rs`, `crates/host/tests/git_worktree_isolation.rs` | 实现多线程共享并发模拟桩与 `thread/unsubscribe`/崩溃模式；新增多工作区单 PID、Worktree 守护存活秒删、双代换血、软取消不误伤、空闲崩溃自愈及实机 L6 探针测试；全套测试与 Clippy 全绿 | `cargo test -p auriga-host --test mock_codex_app_server --test codex_app_server_interop --test git_worktree_isolation --locked`、`cargo test --workspace --locked` 与 `cargo clippy --workspace --all-targets -- -D warnings` |
| WP3 | 锁定本地集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 靶向检视，收敛闭环后执行原子归档 | WP1, WP2 | `tester`, `reviewer` | `openspec/changes/codex-shared-daemon-ha02/{plan.md,tasks.md}`, `openspec/specs/acp-driver/spec.md`, `testing/suites/acp-driver/tests.md` | 运行全部必需用例及本机就绪 L6 探针并将原始日志存入 `testing/runs/codex-shared-daemon-ha02/`，达成两步收敛门禁闭环并回填摘要，随后完成归档四步 | `npm run check:spec` 与 `npm run check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 `SharedCodexDaemon` 核心状态机与 `CodexMultiplexClient` 接入并确保单测与 Clippy 编译无告警 | `cargo test -p auriga-host --lib --locked` |
| 2 | WP2 | 消费 `WP1` 共享守护架构升级模拟桩与集成测试并完成全工作区回归 | `cargo test --workspace --locked` 与 `cargo clippy --workspace --all-targets -- -D warnings` |
| 3 | WP3 | 基于干净集成 `commit SHA` 执行独立验收、交付检视与原子归档 | `npm run check:spec` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-shared-daemon-ha02` & `npm run check:spec`（仓库根目录） | OpenSpec 变更产物结构、WP 双向绑定、100% 增量场景覆盖与长期套件一致性校验全部退出码 `0` |
| PV2 | `cargo clippy --workspace --all-targets -- -D warnings` & `cargo fmt --all --check`（仓库根目录） | 全工作区格式干净且零告警编译通过 |
| PV3 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 7-Crate 单向依赖、`auriga-harness-driver` 零 `auriga-contract`、零新增第三方依赖全绿通过 |
| PV4 | `cargo test -p auriga-host --test mock_codex_app_server --test codex_app_server_interop --test git_worktree_isolation --locked` & `cargo test --workspace --locked`（仓库根目录） | 覆盖 `ACP-035`、`ACP-036`、`ACP-050`–`ACP-052` 及全工作区现有单元/集成测试 100% 通过 |
| PV5 | `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_053`（仓库根目录，仅本机真实 `codex` 就绪时执行） | 验证 `ACP-053` 真实本机 `codex app-server` 单 PID 多工作区共享、默认参数、`thread/unsubscribe` 与停机进程归零（缺凭据/二进制按规则记 `not-run`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Contract] [Lens-Security]` 审阅 `proposal`/`specs`/`design`/`tests`/`plan`/`tasks`、中立空目录/句柄释放、`DaemonOpLease` 与排空竞态、崩溃静默与写范围边界 | `verify-suite.mjs` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` 遗留 | passed | R1（1 Blocker `F1` / 2 Major `F2`,`F3` / 4 Minor）-> 修复 `design.md` 并经 R1 增量销单 -> R2 冷启动收敛审（0 Blocker / 1 Major `F4` / 1 Minor）-> 修复 `D4` 租约前置并经 R2 增量核验关闭，R1 -> R2 (clean-pass) |
| 集成交付门禁 | 独立 `reviewer` 子会话 | `[Lens-Platform] [Lens-Contract] [Lens-Security]` 核查集成 `commit SHA` diff、零越界修改、单 PID 共享与进程树归零、脱敏及测试防假阳性 | 全部有效高危问题达成两步收敛闭环 | passed | 绑定受测 SHA `b6a20c4d`；R1（0 blocker / 2 major `F6`,`F7` / 2 minor `F8`,`F9`，另 `tester` `F5`）-> 修复提交 `b6a20c4d` 并经原 `tester` 与 R1 复验销单关闭 -> R2 冷启动收敛审（`0 findings / passed`），R1 -> R2 (clean-pass) |

## Main E2E

```yaml
mode: required
```

- 端到端入口与范围：`crates/host/tests/codex_app_server_interop.rs` 与 `crates/host/tests/git_worktree_isolation.rs`，装配真实 `HeadlessHost`、`ControlPlaneApp`、`SessionActor`、`HostHarnessAdapter`、跨进程 `mock_codex_app_server` 及真实 Git Worktree 目录。
- 数据隔离与清理：所有端到端运行使用独立随机临时 `--data-dir`、`--log-dir`、隔离中立空目录及 Git Worktree；测试结束及 `HeadlessHost::shutdown()` 后验证受管子孙 PID 进程表归零、临时目录删除及日志零泄漏。

## Risks

- **共享进程并发与排空竞态风险**：在 `Draining` 转换或无路由窗口期间，若一元 RPC 或 `thread/start` 刚拿到共享实例引用但尚未注册进 `Mux` 路由表，排空任务可能误判空闲并提前关闭进程。缓解措施：通过原子 `DaemonOpLease`（持锁临界区内递增 `in_flight_ops`）与排空条件 `active_route_count() == 0 && in_flight_ops == 0` 彻底封堵。
- **`mock_codex_app_server.rs` 单线程阻塞风险**：模拟桩若在单线程读取循环中同步阻塞，会无法模拟单进程多租户并发会话与软取消隔离。缓解措施：升级模拟桩写端为线程安全互斥输出并针对并发场景采用工作线程异步回包。
- **真机 `codex` 认证环境波动风险**：L6 实机多工作区与真实模型回合依赖本机 `codex` CLI 及有效登录凭据。缓解措施：先通过离线确定性集成测试验证全套协议状态机，实机 L6 独立设为可判别环境的 `#[ignore]` 探针并在缺失凭据时如实记为 `not-run`。

## Handoff

- 编码前门禁通过后由 `coder` 按 `WP1 -> WP2` 顺序在本地功能分支 `feat/ha02-codex-shared-daemon` 实施并提交受测集成 `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`），再移交独立 `tester` 与 `reviewer` 并行完成 `WP3` 集成交付门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F1 | 独立 `reviewer` (`R1` 编码前) | blocker | `design-draft` | `design.md` `D1` 误用 `!matches!(client.transport_error(), DriverError::TransportClosed { .. })` 判健康；`RpcRouter::transport_error()` 对健康连接默认返回 `TransportClosed` 会导致永不复用 | `docs-fix` | closed | 已改由 `SharedDaemonInstance` 原子标志判健康；R1 增量核验关闭，待 R2 收敛审 |
| F2 | 独立 `reviewer` (`R1` 编码前) | major | `design-draft` | `D6` 未过滤非 `codex` 的 `bump_harness_generation` 会误踢共享守护；`D1` `drain_tasks` 用 `tokio::sync::Mutex` 与同步登记冲突 | `docs-fix` | closed | 已加 `harness_id != "codex"` 过滤并将 `drain_tasks` 改为 `std::sync::Mutex`；R1 增量核验关闭，待 R2 收敛审 |
| F3 | 独立 `reviewer` (`R1` 编码前) | major | `design-draft` | `D1` `drain_instance` 未先注册 `Notify::notified()` 存在丢唤醒挂死竞态且缺少停机取消分支 | `docs-fix` | closed | 已改先注册 `Notify::notified()` + `borrow_and_update()` 后检查并加停机取消分支；R1 增量核验关闭，待 R2 收敛审 |
| F4 | 独立 `reviewer` (`R2` 编码前) | major | `design-draft` | `D4` `shutdown()` 在 `await pump_task` 后才获取 `DaemonOpLease`，`pump_task` 提前 `unregister()` 会触发 `Draining` 提前强杀 | `docs-fix` | closed | 已将 `DaemonOpLease::acquire_existing(&self.instance)` 提前至步骤 1 并验证无反向死锁；R2 增量核验关闭 |
| F5 | 独立 `tester` (集成验收 `T1`) | major | `b6c891de` | `acp_053` 将 Job 内包含 Codex 派生 MCP/helper 的全进程树总数等同于根 `codex` 守护 PID 数，本机实测 `left: 9, right: 1` 失败 | `b6a20c4d` | closed | 原独立 `tester` 基于 `b6a20c4d` 实机复跑 `ACP-053`（27.85s, rc=0）通过并关闭；R2 clean-pass |
| F6 | 独立 `tester` (`T2`) + 独立 `reviewer` (`R1-M1`) | major | `b6c891de` | `acp_053` 对并发双会话串行调用 `collect_until_turn_end` 导致先完成会话帧被丢弃超时，且 `let _ =` 忽略终态 `:turn_end` 与非空文本输出存在假阳性 | `b6a20c4d` | closed | 原独立 `tester` 与原独立 `reviewer` R1 基于 `b6a20c4d` 复验关闭；R2 clean-pass |
| F7 | 独立 `reviewer` (`R1-M2`) | major | `b6c891de` | `verify_acp052_reused_transport_closed_retry_boundary` 经 `start_session` 可能因 `CodexSessionPump` 抢先退役跳过 `reused == true` 重试分支；单测 `daemon_op_lease_blocks_premature_drain_and_wakes_without_lost_wakeup` 未直接调用生产 `DaemonOpLease` | `b6a20c4d` | closed | 原独立 `reviewer` R1 基于 `b6a20c4d` 复验关闭；R2 clean-pass |
| F8 | 独立 `reviewer` (`R1-m1`) | minor | `b6c891de` | `run_with_shared_instance` 在非 `reused` 或重试后遇 `DriverError::TransportClosed` 未顺手释放租约并退役死实例 | `b6a20c4d` | closed | 原独立 `reviewer` R1 基于 `b6a20c4d` 复验关闭；R2 clean-pass |
| F9 | 独立 `reviewer` (`R1-m2`) | minor | `b6c891de` | `ensure_default_thread_unload_delay_arg` 未对 `-c` 紧邻参数剥离前导 `=`，遗漏 `-c=thread_unload_delay_secs=...` 覆盖形式 | `b6a20c4d` | closed | 原独立 `reviewer` R1 基于 `b6a20c4d` 复验关闭；R2 clean-pass |

## Verification Results

- 受测集成 `commit SHA`：`b6a20c4df8e26b43d520a9001a4225afe87b317f`（环境：Windows PowerShell 5.1，`codex-cli 0.172.0` 已登录 `Logged in using ChatGPT`）。
- 开发期全工作区检查 `cargo test --workspace --locked -j 2` 全部通过（0 failed），两项 Red Check（注释非 `codex` 代际隔离守卫与注释 `thread/unsubscribe` 调用）均已确认触发对应测试失败并还原通过；原始运行日志均隔离写入 `.gitignore` 忽略目录 `testing/runs/codex-shared-daemon-ha02/`。

| 验收项 | 覆盖范围 / 测试入口 | 执行数量 | 退出码 | 结果 | 日志路径 |
| --- | --- | --- | --- | --- | --- |
| `PV1` | `verify-suite.mjs --change codex-shared-daemon-ha02` & `npm run check:spec` | 6 change cases + 13 active + 46 archived + 12 suites (279 cases, 237/237 scenarios) | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv1-spec.log` |
| `PV2` | `cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings` | 全工作区全部 targets | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv2-lint.log` |
| `PV3` | `cargo test -p auriga-host --test workspace_dependency_rules --locked` | 8 passed, 0 failed | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `PV4`（单测） | `cargo test -p auriga-host --lib --locked codex_app_server_backend` | 6 passed, 0 failed | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `PV4`（集成） | `cargo test -p auriga-host --test codex_app_server_interop --test git_worktree_isolation --locked` | interop 10 passed / 5 ignored；worktree 2 passed | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `PV5`（L6 实机） | `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_053 --nocapture` | 1 passed, 0 failed (27.85s) | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv5-l6-acp053.log` |
| `ACP-035` | `acp_035_native_lifecycle_sync_preview_delete_fallback_and_read_pool` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `ACP-036` | `acp_036_turn_watchdog_interrupt_keepalive_approvals_and_collab_tree` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `ACP-050` | `acp_050_shared_daemon_multi_workspace_single_pid_singleflight_and_zero_crosstalk` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `ACP-051` | `acp_051_worktree_unsubscribe_and_delete_while_shared_daemon_alive` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `ACP-052` | `acp_052_draining_swap_idle_crash_silent_resume_and_shutdown_zero_processes` | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
| `ACP-053` | `acp_053_real_codex_shared_daemon_probe`（真实 `codex-cli 0.172.0`） | 1/1 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv5-l6-acp053.log` |
| `git_worktree_isolation` | `sess_027_*` & `sess_028_plat_024_*` | 2/2 | `0` | `passed` | `testing/runs/codex-shared-daemon-ha02/retest-pv4-host.log` |
