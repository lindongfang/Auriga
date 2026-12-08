# SharedCodexDaemon 全路由空置长周期自动休眠回收与按需透明重拉起

## Why

前序 `#341`（`CP-01`）已将控制面单会话空闲卸载阈值收敛至 `600s`（10 分钟），`#342`（`HA-02`）已落地节点级单进程共享守护 `SharedCodexDaemon`（`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`）：当单个 Codex 会话空闲满 10 分钟卸载时，会执行 `thread/unsubscribe` 释放单写者锁与工作区/Worktree 目录句柄。

但经核查 `SharedCodexDaemon` 当前生命周期：
- 仅被标为 `Draining` 的旧世代实例会在 `active_route_count() == 0 && in_flight_ops() == 0` 时经 `drain_instance` 自动关闭退出；
- 当前活跃代（`active`）的 `codex app-server` 守护进程一旦首次懒启动后，即使全节点所有 Codex 会话均已卸载归零且长时间（如数小时或隔夜）零请求，仍会一直常驻存活直至 `HeadlessHost::shutdown()`。

为兼顾日常交互期的热待命低延迟与个人电脑长周期零负载下的后台子进程内存完全归零，需按 Issue `#354` 为 `SharedCodexDaemon` 补充全路由空置长周期自动休眠回收与按需透明重拉起能力。

## Success Criteria

- `SC1`（可配置全空置休眠阈值与防溢出归一化）：支持可配置的全空置自动休眠阈值（默认 `1800s`，支持通过 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 环境变量及 `HeadlessHostConfig` / `HostHarnessAdapter` / `CodexAppServerBackend` API 配置，设为 `0` 或 `None` 关闭自动休眠，过长正值经安全上界钳制防止定时溢出），且 `HostHarnessAdapter` 统一对 `codex_backend` 与 `native_backends["codex"]` 共享同一后端实例修改配置（零引用分叉）。
- `SC2`（全空置计时与活动即时重置）：当 `active` 实例满足 `active_route_count() == 0 && in_flight_ops() == 0` 时启动空置休眠计时；只要仍有任意绑定路由或期间有任意新会话创建/恢复或一元 RPC（如 `thread/list`、`thread/read`、`model/list`、`thread/fork`、`thread/delete`、`thread/revert`）通过 `DaemonOpLease` 进入（含微秒级短 RPC），即刻通过 `activity_epoch` 与异步唤醒取消/重置空置计时，保持零中断热复用。
- `SC3`（零 TOCTOU 切入 `Draining` 优雅回收与按需透明重拉起）：空置倒计时到期时在 `SharedCodexDaemon.inner` 互斥临界区内原子复核 `active_route_count() == 0 && in_flight_ops() == 0 && activity_epoch == expected_epoch`；若仍空置则将实例切入 `draining` 并复用 `drain_instance` / `shutdown_once()` 安全回收受管进程组，且绝不在等待期间持有 `Arc<SharedCodexDaemon>` 强引用环阻碍 `Drop`；休眠回收后再次收到历史会话发消息、新建会话或外部只读请求时，经既有 `Singleflight` 与控制面 `resume_session` 透明拉起全新共享守护 PID 完成工作，上层无感。
- `SC4`（临界并发竞态零报错与停机归零）：空置到期临界点并发涌入 `start_session`、`resume_session`、`list_external_sessions` 等请求时 100% 成功零报错（要么在切出前无缝续用并阻止休眠，要么切出后等待/重拉新实例完成）；关闭休眠（`None` / `0`）时全空置持续常驻直至 `HeadlessHost::shutdown()` 确定性归零。
- `SC5`（严格写范围与工程门禁）：产品改动严格限定在 `crates/host` 内部（`codex_app_server_backend.rs`、`harness_adapter/mod.rs`、`runtime.rs`），零触碰 `crates/control-plane`、`crates/contract`、`crates/harness-driver`、`clients/*`、`Cargo.toml`/`Cargo.lock`；全工作区 `npm run check:spec` 与 `npm run check:rust` 全绿。

## What Changes

- 扩展 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`：
  - 新增 `DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT`（`1800s`）、`normalize_codex_idle_sleep_timeout` 与 `parse_codex_idle_sleep_timeout_env`（读取 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS`）；
  - 为 `InFlightOpGate` 增加 `activity_epoch: AtomicU64` 并在 `acquire_lease` 时递增与唤醒等待者；
  - 为 `SharedDaemonInstance` 增加 `draining_cancel` 与 `idle_watcher_spawned`；为 `SharedCodexDaemon` 增加 `idle_sleep_timeout`、`idle_config_notify: Arc<Notify>`、`watch_active_idle_sleep` 弱引用后台监督任务及 `try_sleep_idle_active_instance` 原子切出方法；
  - 在 `CodexAppServerBackend` 暴露 `set_idle_sleep_timeout` / `idle_sleep_timeout` 并补齐核心单元测试。
- 扩展 `crates/host/src/harness_adapter/mod.rs` 与 `crates/host/src/runtime.rs`：
  - 在 `HeadlessHostConfig` 增加 `codex_daemon_idle_sleep_timeout: Option<Duration>`（默认解析 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS`），经 `HostHarnessAdapter::with_codex_idle_sleep_timeout` 原地更新共享 `CodexAppServerBackend` 实例配置。
- 扩展 `crates/host/tests/codex_app_server_interop.rs`（必要时最小扩展 `crates/host/tests/mock_codex_app_server.rs`）：
  - 新增缩时自动休眠回收、活跃路由与一元 RPC 重置计时、休眠后按历史会话透明 `thread/resume` 重拉起、空置到期临界高并发竞态零报错以及 `None`/`0` 关闭自动休眠边界集成测试。

## Capabilities

### New Capabilities

- (无)

### Modified Capabilities

- `acp-driver`: 修订 `Codex 节点级单进程共享守护、中立空目录隔离、双代平滑换血与崩溃自愈` 需求，补充可配置全路由空置自动休眠回收、活动重置计时、零竞态切入 `Draining` 回收与按需透明重拉起契约。

## Impact

- 受影响代码模块：`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`、`crates/host/src/harness_adapter/mod.rs`、`crates/host/src/runtime.rs`。
- 受影响测试套件：`crates/host/tests/codex_app_server_interop.rs`（及按需兼容扩展 `crates/host/tests/mock_codex_app_server.rs`）。
- 受影响规格与用例资产：`openspec/specs/acp-driver/spec.md`、`testing/suites/acp-driver/tests.md`。
- 不变边界：`crates/control-plane`、`crates/contract`、`crates/harness-driver`、`crates/platform`、`crates/transcript`、`crates/remote-gateway`、`clients/*`、`Cargo.toml`/`Cargo.lock` 均保持零改动。

## Exploration

- `SharedCodexDaemon` 现状核查（`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`）：
  - `SharedCodexDaemon` 通过 `DaemonInner`（`active` / `connecting` / `draining` / `command_generation` / `shutting_down`）与 `InFlightOpGate`（`DaemonOpLease`）管理共享实例；`drain_instance` 已完整实现 `active_route_count() == 0 && in_flight_ops() == 0` 时调用 `shutdown_once()` 并从 `draining` 移除，但 `active` 实例自身没有空置超时切入 `draining` 的监督器。
  - `HostHarnessAdapter::with_env_provider_and_timeout`（`crates/host/src/harness_adapter/mod.rs:230-252`）同时将同一 `Arc<CodexAppServerBackend>` 存入 `self.codex_backend` 与 `self.native_backends["codex"]`，因此透传 `codex_daemon_idle_sleep_timeout` 时必须直接调用 `self.codex_backend().set_idle_sleep_timeout(timeout)` 原地修改，避免双份实例分叉。
- 控制面空闲卸载与透明重拉起核查（`crates/host/src/runtime.rs` 与 `crates/control-plane`）：
  - `HeadlessHostConfig.idle_reclaim_override` 可在集成测试中缩时控制面空闲卸载窗口，卸载保留会话 `native_session_id`（`codex-thread:<id>`），用户后续向该历史会话发消息时控制面自动调用 `resume_session` 经 `SharedCodexDaemon` 重新建连并执行 `thread/resume`。
- 模拟桩核查（`crates/host/tests/mock_codex_app_server.rs`）：需在编码阶段核对 `shared_multi_project` / `shared_draining_swap` 等模式对多进程重启后 `thread/resume` 与 `thread/list` 的支持，确保不破坏既有测试并满足缩时/竞态/重拉起验证需要。
