# Design: SharedCodexDaemon 全路由空置长周期自动休眠回收与按需透明重拉起

## Context

- 前序 `#342`（`HA-02`）已落地 `SharedCodexDaemon`（`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`），通过 `DaemonInner`（`active` / `connecting` / `draining` / `command_generation` / `shutting_down`）与 `InFlightOpGate` / `DaemonOpLease` 管理全节点唯一 `codex app-server --stdio` 进程。
- 当前仅 `draining` 中的旧代实例会在 `active_route_count() == 0 && in_flight_ops() == 0` 时由 `drain_instance` 自动关闭退出；`active` 实例一旦懒启动，即使全部会话因空闲卸载或显式关闭而路由归零且长时间零一元 RPC，仍会一直常驻至 `HeadlessHost::shutdown()`。
- 需求动机与成功标准见 [proposal.md](proposal.md)。本次变更严格限定在 `crates/host` 内部及集成测试，零改动 `crates/control-plane`、`crates/contract`、`crates/harness-driver` 与 `clients/*`。

## Goals / Non-Goals

- **Goals**:
  - 为 `SharedCodexDaemon` 增加可配置的全路由空置自动休眠阈值（默认 `1800s`，`0` 或 `None` 关闭），支持环境变量 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 及 `HeadlessHostConfig` / `HostHarnessAdapter` / `CodexAppServerBackend` 透传，并防定时器溢出。
  - 在 `active_route_count() == 0 && in_flight_ops() == 0` 时开始空置倒计时；任何新路由或新 `DaemonOpLease`（含微秒级短一元 RPC）进入立即取消并重置计时。
  - 倒计时到期时在 `SharedCodexDaemon.inner` 互斥临界区内原子复核空置状态与 `activity_epoch`，零 TOCTOU 地切出 `active` 并复用 `draining` / `drain_instance` / `shutdown_once()` 安全回收进程组；下次请求天然经 `Singleflight` 懒启动新守护进程。
- **Non-Goals**:
  - 不修改 `crates/control-plane`（控制面 10 分钟单会话空闲卸载逻辑保持原样）。
  - 不持久化守护进程状态到数据库（休眠与重拉起完全在宿主下行适配器内存态透明完成）。
  - 不为标准 ACP 轨道的即用即关子进程增加常驻池或休眠逻辑（标准 ACP 原本即用即关）。

## Decisions

### D1. 可配置空置休眠阈值与 `HostHarnessAdapter` 单实例同步

- **默认阈值与环境变量**：
  - `pub(crate) const DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_secs(1800);`（30 分钟）。
  - `const MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_secs(30 * 86_400);`（30 天上界钳制，防止极端大值传入 `tokio::time::sleep` 导致内部 `Instant::now() + dur` 溢出 panic）。
  - `pub(crate) fn normalize_codex_idle_sleep_timeout(timeout: Option<Duration>) -> Option<Duration>`：`None` 与 `Some(Duration::ZERO)` 均归一化为 `None`（关闭自动休眠）；正值按 `MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT` 取较小值。
  - `pub(crate) fn parse_codex_idle_sleep_timeout_env(raw: Option<&str>) -> Option<Duration>`：读取 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS`，缺失或空白回退默认 `1800s`，`"0"` 关闭（`None`），合法正整数秒数经 `normalize_codex_idle_sleep_timeout` 钳制，非法字符串安全回退默认值。
- **配置透传与防引用分叉**：
  - `HeadlessHostConfig` 新增 `pub codex_daemon_idle_sleep_timeout: Option<Duration>`（`for_paths` 通过 `parse_codex_idle_sleep_timeout_env` 初始化），`build_harness_and_env` 将其传入 `HostHarnessAdapter::with_codex_idle_sleep_timeout`。
  - **关键约束**：`HostHarnessAdapter` 同时在 `self.codex_backend` 与 `self.native_backends["codex"]` 中持有同一个 `Arc<CodexAppServerBackend>`。因此 `with_codex_idle_sleep_timeout` MUST 直接调用 `self.codex_backend().set_idle_sleep_timeout(timeout)` 原地更新该共享后端内部配置，**严禁**重新构造 `CodexAppServerBackend` 导致两处引用分叉。

### D2. `InFlightOpGate::activity_epoch` 防止短 RPC 漏重置

- 在 `InFlightOpGate` 内增加 `activity_epoch: AtomicU64`（初始 `0`）。
- `acquire_lease(self: &Arc<Self>) -> DaemonOpLease` 每次原子执行：
  1. `self.ops.fetch_add(1, Ordering::AcqRel);`
  2. `self.activity_epoch.fetch_add(1, Ordering::AcqRel);`
  3. `self.notify.notify_waiters();`
- **设计理由**：若仅在 `Drop for DaemonOpLease` 通知归零而不在 `acquire_lease` 递增 `activity_epoch` 并通知，当一个极短（例如耗时小于线程调度粒度）的一元 RPC 在空置监督任务休眠期间开始并结束时，可能出现“进入与退出都在同一调度窗口内、`in_flight_ops` 回到 `0`、监督任务误判全程空置未重置计时或到期瞬间刚好错过”的漏重置边界。通过单调递增 `activity_epoch` 并在 `acquire_lease` 立即触发 `notify_waiters()`：
  - 空置休眠监督任务一被唤醒即重置为完整新周期；
  - 到期复核时校验 `activity_epoch == expected_epoch`，只要期间有任何租约进入过就绝不切出；
  - `drain_instance` 收到 `notify_waiters()` 时只做一次无副作用状态检查（发现 `in_flight > 0` 或仍非空则继续等待）。

### D3. `watch_active_idle_sleep` 状态机与防强引用环

- **实例扩展**：`SharedDaemonInstance` 新增 `draining_cancel: CancellationToken` 与 `idle_watcher_spawned: AtomicBool`。每当实例离开 `active`（`move_to_draining_locked`、`mark_instance_draining`、`take_all_instances_for_drop`、`shutdown`）时均触发 `instance.draining_cancel.cancel()`，立即中止绑定该实例的休眠监督任务。
- **守护扩展**：
  - `DaemonInner` 新增 `idle_sleep_timeout: Option<Duration>`（默认 `Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)`）。
  - `SharedCodexDaemon` 新增 `idle_config_notify: Arc<Notify>`（使用 `Arc<Notify>` 供监督任务在 `.await` 前释放 `Arc<SharedCodexDaemon>` 强引用，**彻底杜绝强引用环阻碍 `SharedCodexDaemon::Drop`**）。
  - 当 `connect_as_leader` 将新 `instance` 挂载至 `guard.active` 且释放锁后，若配置了 `idle_sleep_timeout.is_some()`，调用 `ensure_idle_sleep_watcher(instance)` 幂等启动 `watch_active_idle_sleep`（受 `idle_watcher_spawned.swap(true)` 保护，并将 `JoinHandle` 写入 `drain_tasks` 纳入统一回收与 `shutdown()` 等待）。
  - 调用 `set_idle_sleep_timeout` 更新配置时，若由 `None` 改为 `Some(d)` 且当前已有 `active` 实例，在锁外补启 `ensure_idle_sleep_watcher` 并调用 `idle_config_notify.notify_waiters()` 唤醒监督任务按新阈值重算。
- **先注册后检查防丢唤醒流程**：
  每轮循环先通过 `weak_daemon.upgrade()` 获取短生命期 `daemon` 检查取消/退役标志，并复制 `shutdown_cancel`、`draining_cancel`、`cfg_notify = Arc::clone(&daemon.idle_config_notify)` 与当前 `timeout`；在释放 `daemon` 强引用前/后按序：
  1. `op_notified = instance.op_gate.notified(); tokio::pin!(op_notified); op_notified.as_mut().enable();`
  2. `cfg_notified = cfg_notify.notified(); tokio::pin!(cfg_notified); cfg_notified.as_mut().enable();`
  3. `let _ = route_rx.borrow_and_update();`
  4. 读取 `route_count = instance.client.active_route_count()`、`in_flight = instance.in_flight_ops()`、`epoch = instance.op_gate.activity_epoch()`，随后 `drop(daemon)`。
  - 若 `timeout.is_none()`：在 `select!` 中仅挂起等待 `shutdown_cancel`、`draining_cancel` 或 `cfg_notified`。
  - 若 `route_count > 0 || in_flight > 0`：非空置态，不启睡眠定时器，在 `select!` 中等待 `shutdown_cancel`、`draining_cancel`、`route_rx.changed()`、`op_notified` 或 `cfg_notified`。
  - 若 `route_count == 0 && in_flight == 0` 且 `timeout == Some(dur)`：启动 `tokio::time::sleep(dur)`，若在到期前任一路由/租约/配置事件到达则立即打断睡眠并从头重算；若定时器先到期，则 `weak_daemon.upgrade()` 调用 `try_sleep_idle_active_instance(&instance, epoch)`。

### D4. `try_sleep_idle_active_instance` 零 TOCTOU 切出与按需透明重拉起

- `try_sleep_idle_active_instance(&self, instance, expected_epoch) -> bool` 在 `self.inner.lock()` 临界区内执行原子校验：
  1. 若 `guard.shutting_down` 或当前 `guard.active` 已不是 `instance.id` -> 返回 `true`（监督任务退出）。
  2. 若 `guard.idle_sleep_timeout.is_none()` -> 返回 `false`（配置已关闭休眠，继续监听）。
  3. 若 `instance.client.active_route_count() != 0 || instance.in_flight_ops() != 0 || instance.op_gate.activity_epoch() != expected_epoch` -> 说明空置已被新请求打破（包括极短完成的一元 RPC），**放弃切出**，返回 `false`（重新进入下一轮监听/计时）。
  4. 确认为纯净空置到期：从 `guard.active.take()` 取出实例，调用 `Self::move_to_draining_locked(&mut guard, Arc::clone(&inst))`（置 `draining = true`、触发 `draining_cancel.cancel()`、放入 `guard.draining`），解锁后调用 `self.spawn_drain_task(inst)`，返回 `true`。
- **并发与透明重拉起闭环**：
  - 若并发请求先于 `try_sleep_idle_active_instance` 拿到 `self.inner` 锁：`next_acquire_step` 看见 `active` 仍可复用，在锁内调用 `DaemonOpLease::acquire_existing(active)` 使 `in_flight_ops >= 1` 且 `activity_epoch` 递增；紧接着 `try_sleep_idle_active_instance` 拿到锁后因复核失败自动放弃切出，并发请求零中断复用原实例。
  - 若 `try_sleep_idle_active_instance` 先拿到锁并将实例切入 `draining`：随后并发请求调用 `next_acquire_step` 看见 `guard.active` 为 `None`，立即作为新代 `Singleflight` Leader（或 Follower）按需懒启动全新共享守护进程，旧代则在 `drain_instance` 中确认 `active_route_count == 0 && in_flight_ops == 0` 后安全调用 `shutdown_once()` 回收 OS 进程组。
  - 若用户向休眠前因控制面空闲卸载（或持久登记）保留 `codex-thread:<id>` 的历史会话发消息，控制面 `SessionActor` 自动走 `HostHarnessAdapter::resume_session` -> `CodexAppServerBackend::resume_session` -> `SharedCodexDaemon::acquire_lease` 重新拉起新 PID 并发送 `thread/resume`，完全透明无感。

## Risks / Trade-offs

- **短休眠阈值下的并发测试确定性**：若缩时集成测试设置过短阈值（如 `< 50ms`），高负载 CI 下可能因调度抖动提前触发休眠。缓解措施：集成测试对常规“等待休眠/重置计时”用例采用合理缩时窗口（如 `250ms`–`400ms`，半程点在 `100ms` 前触发 RPC），并单独设置临界竞态多轮压测（`80ms`）验证无论哪一方先抢到锁均 100% 成功无报错。
- **与现有 `mock_codex_app_server.rs` 兼容性**：需核查跨 PID `thread/resume` 时模拟桩是否接受外部传入的历史 `threadId`；如仅支持复用同一进程内存中的旧 ID，则做最小向后兼容扩展以允许新守护进程响应任意非空 `threadId` 的 `thread/resume`。
