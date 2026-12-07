# Design: Codex App Server 节点级单进程共享守护与双代平滑换血（HA-02）

## Context

- 前置工作已完成：`#338`（`HD-01`）在 `crates/harness-driver/src/engines/codex_app_server/mux.rs` 提供了单连接按 `threadId` 多路复用分流器 `CodexMultiplexClient`、`CodexThreadRouteHandle`、`thread_unsubscribe` 原语及 `subscribe_active_route_count() -> watch::Receiver<usize>`；`#340`（`HA-01`）在 `crates/host/src/harness_adapter/descriptor.rs` 建立了 `CodexDescriptor`（声明 `NativeLifecycle::SharedServer`）并清退了宿主机并发门控与二态熔断器。
- 当前 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` 仍沿用旧拓扑：每个会话调用 `connect_codex_app_server` 独立拉起 1 个 `codex app-server` 进程（`cwd` 绑定为业务 `workspace_path`），外加 `CodexReadWarmer` 维护按 `(canonical_workspace, harness_id)` 分槽的短 TTL 只读进程池。
- 动机与成功标准详见 [proposal.md](proposal.md)。本次变更严格限定在 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` 及对应测试文件，零触碰 `crates/control-plane`、`crates/contract`、`crates/harness-driver` 与 `clients/*`。

## Goals / Non-Goals

- **Goals**:
  - 以 `SharedCodexDaemon` 取代每会话独立连接与 `CodexReadWarmer` 只读池，实现全节点单一 `codex app-server --stdio` 守护进程懒启动、并发建连 Singleflight 合并与全部一元 RPC/多会话复用。
  - 将守护进程 `cwd` 固定绑定宿主机中立空目录，默认附加 `-c thread_unload_delay_secs=5`（未显式覆盖时），并通过 `shutdown()` 中的 `unregister() -> thread/unsubscribe { threadId }` 彻底消除跨平台工作区/Worktree 目录句柄锁死。
  - 实现基于 `Draining` 世代集合的平滑换血（配置/命令变更、单会话软取消超期隔离不误伤并发健康会话）及崩溃自愈（空闲态无感静默并在下次发消息时自动通过 `thread/resume` 透明恢复）。
- **Non-Goals**:
  - 不修改 `crates/control-plane`（含 `SessionActor` 状态机与 10 分钟空闲定时器）、`crates/contract`（含 `HostHarnessAdapter` 兼容接口签名）及 `clients/*`。
  - 不删除 `HostHarnessAdapter` / `HeadlessHostConfig` 上的旧 `external_read_warmer_ttl` 兼容字段与方法（留待 Wave 3 `#343` `CLN-01` 统一清理）。
  - 不接管 Codex 内部终端执行或绕过 Codex 原生 `ConfigManager` / 沙箱隔离。

## Decisions

### D1. `SharedCodexDaemon` 状态机、Singleflight 与 `DaemonOpLease` 防排空竞态

- **设计选型**：在 `codex_app_server_backend.rs` 内新增 `SharedCodexDaemon`（替代 `CodexReadWarmer`），由 `Arc<SharedCodexDaemon>` 持有：
  - `inner: std::sync::Mutex<DaemonInner>`（**铁律：绝不跨 `.await` 持锁**）：
    - `active: Option<Arc<SharedDaemonInstance>>`
    - `connecting: Option<Arc<ConnectingFlight>>`
    - `draining: HashMap<u64, Arc<SharedDaemonInstance>>`（以自增 `instance_id` 索引，避免旧实例覆盖问题）
    - `command_generation: u64`
    - `shutting_down: bool`
    - `next_instance_id: u64`
  - `drain_tasks: std::sync::Mutex<Vec<JoinHandle<()>>>`（同步登记并清理已完成句柄，绝不跨 `.await` 持锁；`shutdown()` 中加锁 `std::mem::take` 后于锁外逐一 `.await`）。
- **Singleflight（`ConnectingFlight`）**：
  - 携带 `generation: u64`、`cancel: CancellationToken`（在 `bump_harness_generation("codex")` 与 `shutdown()` 时触发取消）与 `done_tx: watch::Sender<Option<Result<Arc<SharedDaemonInstance>, ContractErrorCategory>>>`。
  - 并发调用 `acquire_instance()` 时，若 `active` 存在且未标记 `retired` / `draining` / `shutting_down`（注：`SharedDaemonInstance` 仅通过自身原子健康/退役标志判定可复用性，**严禁**使用 `Mux` 默认返回值也是 `TransportClosed` 的 `client.transport_error()` 判据）且 `generation == current_generation`，在持锁临界区内递增 `in_flight_ops` 并返回 `(instance, DaemonOpLease)`；
  - 若已有同代 `connecting` 进行中，调用方克隆 `watch::Receiver` 在锁外等待结果（同时监听 `runtime.shutdown_token.cancelled()` 与 `flight.cancel.cancelled()`）；若 Leader Future 被调用方中途取消（drop），RAII `ConnectFlightGuard` 自动将 `connecting` 从状态中移除并广播 `Err(ContractErrorCategory::InternalUnavailable)` 唤醒所有 Follower；Leader 建连返回后重新加锁写回 `active` 前必须校验 `flight.generation == current_generation && !shutting_down`，若已过代则直接在锁外关闭过期实例而不污染 `active`。
- **`DaemonOpLease`（防“零路由在途操作被 `Draining` 误杀”竞态）与无丢唤醒排空**：
  - `SharedDaemonInstance` 维护 `in_flight_ops: AtomicUsize`、`in_flight_notify: tokio::sync::Notify`、`draining: AtomicBool`、`retired: AtomicBool` 与 `shutdown_once: tokio::sync::OnceCell<()>`。
  - **关键契约**：`in_flight_ops.fetch_add(1, Ordering::AcqRel)` 必须在持 `DaemonInner` 锁检查 `active` 或把实例交给调用方（或由已知 `self.instance` 在 `shutdown()` 内显式获取 `DaemonOpLease::acquire_existing(&self.instance)`）的临界区内原子完成，确保从 `acquire` 返回到调用方完成 `thread/start` / `thread/resume` / 一元 RPC / `unregister + thread/unsubscribe` 期间，`in_flight_ops >= 1`。
  - 排空任务 `drain_instance(weak_daemon, instance)` **必须采用先注册后检查模式消除 `Notify` 丢唤醒**：每轮循环先 `let notified = instance.in_flight_notify.notified(); tokio::pin!(notified); notified.as_mut().enable();` 并调用 `route_count_rx.borrow_and_update()` 刷新版本，随后再检查 `instance.client.active_route_count() == 0 && instance.in_flight_ops.load(Ordering::Acquire) == 0`；满足条件则立即执行 `instance.shutdown_once().await` 并从 `draining` 表移除自身，否则在 `tokio::select!` 中并发等待 `route_count_rx.changed()`、`notified` 与 `daemon` 停机取消令牌。
  - **排空任务防引用环（对照 `pitfalls.md` L28）**：排空任务仅持有 `Weak<SharedCodexDaemon>`，且所有派发出的排空句柄均记录在 `SharedCodexDaemon::drain_tasks`（`std::sync::Mutex`）中，由 `SharedCodexDaemon::shutdown()` await 收敛。

### D2. 中立空目录隔离与 `-c thread_unload_delay_secs=5` 参数装配

- **中立空目录解析策略**：
  1. 优先读取 `DriverRuntimeConfig.blobs_dir`（由 `runtime.rs` 注入 `<data_dir>/blobs`）：若 `blobs_dir` 为相对路径则先相对 `current_dir` 规范化/拼接绝对路径，取非空 `blobs_dir.parent()` 拼接 `runtime/codex-empty-cwd`，创建并规范化该目录。
  2. 若测试直接构造 `HostHarnessAdapter` 未调用 `with_blobs_dir`（`blobs_dir == None`），则在 `SharedCodexDaemon` 内部惰性创建一次性受控隔离目录 `std::env::temp_dir().join(format!("auriga-codex-empty-cwd-{}-{}", std::process::id(), seq))`，记录在 `fallback_empty_cwd: OnceLock<PathBuf>` 中并在 `SharedCodexDaemon::shutdown()` 与 `Drop` 时仅删除该临时后备目录（绝不删除宿主机 `<data_dir>/runtime/codex-empty-cwd` 以外的目录，也不碰用户数据）。
  3. `ManagedProcessSpec.cwd` 固定设为该中立空目录路径（`Some(empty_cwd)`）。
- **默认 `-c thread_unload_delay_secs=5` 注入规则**：
  - 检查解析后的 `cmd.args` 是否已显式配置 `thread_unload_delay_secs`（遍历参数匹配 `-c` / `--config` 紧跟参数，或 `-c...` / `--config=...` 内含 `thread_unload_delay_secs` 键名）。
  - 若未覆盖，则向 `ManagedProcessSpec.args` 末尾追加 `"-c"` 与 `"thread_unload_delay_secs=5"`。
  - `probe_single_initialize_handshake`（`auri doctor --probe-acp` 独立短探针）亦复用同样的中立空目录与默认参数构造，握手验证后立即 `close_codex_connection` 回收，不污染共享守护生命周期。

### D3. 物理移除 `CodexReadWarmer` 与保留兼容接口

- 物理删除 `CodexReadWarmer`、`ReadWarmerKey`、`WarmCodexConn`、`ReadWarmerSlot`、`BorrowedCodexReadConn`、`run_codex_read_warmer_reaper` 及 `canonicalize_codex_warmer_workspace`。
- `list_external_sessions`、`preview_external_session`、`delete_native_session`、`fork_thread`、`revert_thread` 以及 `refresh_discovered_models_nonblocking` 全部通过 `SharedCodexDaemon` 获取 `SharedDaemonInstance` 并调用 `instance.client.<method>(...)` 一元 RPC。
- **跨包签名兼容**：为保证 zero diff 到 `crates/host/src/harness_adapter/mod.rs` 及外部非范围测试，`CodexAppServerBackend` 继续保留：
  - `pub const DEFAULT_CODEX_READ_WARMER_TTL: Duration = Duration::from_secs(45);`
  - `pub fn with_external_read_warmer_ttl(self, _ttl: Duration) -> Self`（直接返回 `self`）
  - `pub fn external_read_warmer_ttl(&self) -> Duration`（返回 `DEFAULT_CODEX_READ_WARMER_TTL`）
  - `pub fn cancel_read_warmer_now(&self)`（调用 `self.daemon.cancel_now()`，确保 `HeadlessHost::drop` 兜底取消后台建连/排空任务）
  - `HarnessDriverBackend::evict_read_cache` 与 `evict_read_cache_for_workspace` 保留空异步实现（因为共享守护已绑定中立空目录且支持 `thread/unsubscribe`，不再持有 Worktree 读池或目录锁）。

### D4. 会话挂载、发布栅栏与 `CodexHarnessSessionHandle::shutdown()` 时序

- **零竞态路由挂载与隔离看门狗计数**：`start_session` / `resume_session` 构造 `CodexThreadRouteConfig`（挂载 `approval_router`、`user_input_router`、`notification_observer`、`thread_established_observer`），经 `instance.client.thread_start(...)` / `thread_resume(...)` 由底层 `Mux` 读线程在 `OnResponseSync` 原子绑定 `CodexThreadRouteHandle` 并返回 `(res, route_handle, notif_rx)`。`CodexSessionPump` 必须通过 `route_handle.subscribe_pending_approvals()`（而非连接级共享计数）驱动每会话独立的 `TurnIdleWatchdog`。
- **子智能体发布栅栏**：保留既有 `NativeThreadRoute` 中围绕 `subagent_publication` 的 `watch::Sender<bool>` 栅栏机制（由 `thread_established_observer` 初始化、在 `CodexSessionPump::send_event` 发出 `SubagentDelegated` 后置 `true`），并与 `CodexThreadRouteHandle::owns_subagent` / `root_thread_id` 协同校验，确保先向控制面投递 `SubagentDelegated` 再放行子线程审批与结构化提问请求。
- **`CodexHarnessSessionHandle::shutdown()` 精确顺序**：
  1. **最先**基于会话句柄自身持有的 `self.instance` 获取 `let _op_lease = DaemonOpLease::acquire_existing(&self.instance);`（绝不调用 `daemon.acquire_instance()`，避免配置换血后误拿新代租约而放任旧代提前排空关闭；且**必须在 `stop.cancel()` / `await pump_task` 之前获取**，防止 `pump_task` 退出时先行调用 `route_handle.unregister()` 造成零路由无租约空窗期触发 `Draining` 提前强杀；`pump_task` 永不等待 `in_flight_ops == 0`，无死锁风险）；
  2. `self.stop.cancel()` 并 await `pump_task` 完成（确保不再有新 `turn/start` 写入）；
  3. 幂等调用 `self.route_handle.unregister()` 摘除本地路由表映射与未决交互请求；
  4. 检查 `skip_unsubscribe: AtomicBool`——仅当非强杀退场且共享守护实例尚未关闭时，以有界超时 `self.request_timeout.min(Duration::from_secs(3))` 调用 `self.instance.client.thread_unsubscribe(&ThreadUnsubscribeParams { thread_id, extra })`；对 `DriverError::CapabilityUnsupported`（`-32601`）、`DriverError::TransportClosed` 与超时安全忽略；
  5. 释放 `_op_lease`（`drop(_op_lease)`）；
  6. 调用 `self.temp_dir.cleanup()` 清除会话独占只读 `localImage` 临时目录。
  - **红线**：`CodexHarnessSessionHandle::shutdown()` 严禁关闭 `SharedDaemonInstance`（仅在软取消超期且无其他活跃路由时由隔离逻辑触发）。

### D5. 单回合软取消隔离（`Draining` + 条件强杀）与并发健康会话保护

- 当 `CodexSessionPump::await_turn` 跨越 `soft_cancel_grace_timeout` 仍未收到 `turn/completed`：
  1. 标记 `handle.skip_unsubscribe` 为 `true`；
  2. 调用 `daemon.mark_instance_draining(&self.instance)`（若该实例仍是 `active`，将其切出至 `draining` 并启动排空监督任务）；
  3. 立即调用 `self.route_handle.unregister()` 剥离故障会话路由；
  4. 判断此时 `self.instance.client.active_route_count() == 0 && self.instance.in_flight_ops() == 0`：
     - 若为 `true`（本代再无任何健康会话或在途操作），在发出 `Failed` 前立即 `self.instance.shutdown_once().await` 强杀回收整棵受管进程组，确保调用方收到错误终态后子孙进程即刻归零；
     - 若为 `false`（同进程上仍有其他并发健康活跃会话），**绝不强杀进程组**，立即返回 `PumpFailure` 发出 `HarnessStreamEvent::Failed` 终止故障会话，待其余健康会话自然卸载路由归零后由 `drain_instance` 立即强杀回收。
- 当 `CodexSessionPump` 正常关闭或调用方未调 `handle.shutdown()` 直接 `drop(opened)` 时，`CodexSessionPump::run` 退出清理路径不再错误调用 `close_codex_connection`，而是幂等执行 `self.route_handle.unregister()` 后再清理 `self.temp_dir.cleanup()`。

### D6. 双代平滑换血（`bump_harness_generation`）

- 当 `HostHarnessAdapter::set_native_command`、`set_command` 或 `update_harness_config` 调用 `CodexAppServerBackend::bump_harness_generation(harness_id)`：
  - **Codex 专属过滤**：入口必须校验 `if harness_id.trim() != "codex" { return; }`，避免修改 `"agy"`/`"pi"`/`"mock"` 等其他 Harness 配置时误踢正在运行的共享 Codex 守护进程；
  - 锁定 `DaemonInner`，`command_generation += 1`；
  - 取消当前 `connecting.cancel`（若存在，待新代按新配置建连）；
  - 若 `active` 存在，将其移出放入 `draining` 并设置 `draining = true`，随后派生 `drain_instance` 异步任务并同步登记入 `drain_tasks`（`std::sync::Mutex`）（若当时 `active_route_count() == 0 && in_flight_ops == 0`，该任务立刻关闭旧进程组；若有在途活跃会话，旧代保持存活直至其自然结束卸载归零后销毁）；
  - 清空 `discovered_models` 缓存；后续新建会话或一元 RPC 立即按新配置懒启动新代 PID。
  - 注意：`bump_harness_generation` 同步方法内不阻塞 `.await`，若在 `tokio` 运行时外被调用（如纯同步单测），则采用安全兜底直接由后续/停机回收；常规异步上下文中 `tokio::spawn` 排空任务同步记录进 `std::sync::Mutex` 保护的 `drain_tasks`。

### D7. 共享守护崩溃自愈（空闲静默 + 透明 `thread/resume` + 一元 RPC 自动重连）

- **空闲态崩溃无感静默**：
  - 在 `CodexSessionPump::pump_loop`（无活跃回合阶段）当 `self.notif_rx.recv().await` 返回 `None` 时，判定共享守护断连（非 `stop.cancelled()`）：
    1. 立即调用 `self.daemon.retire_dead_instance(&self.instance)` 置 `instance.retired = true` 并从 `active` 摘除坏实例（若实例已移入 `draining`，保持其留在 `draining` 表待 `drain_instance` 或 `D8` 执行 `shutdown_once()`，严禁跳过进程树回收直接丢弃条目）；
    2. `self.route_handle.unregister()` 注销残余路由；
    3. 返回 `Ok(())` 退出泵任务——**绝不**发送 `HarnessStreamEvent::Failed`。
    4. `events_tx` 随 `CodexSessionPump` 退出而丢弃关闭；控制面 `SessionActor`（见 `crates/control-plane/src/domain/session_hub.rs:3124-3140`）因 `active_run_id.is_none()` 静默置 `harness = None`，下次用户发消息时自动触发 `resume_session`，在新拉起的共享守护上执行 `thread/resume { threadId, cwd }` 无感恢复并续聊。
- **活跃回合中崩溃**：
  - 在 `CodexSessionPump::await_turn` 期间收到 `notif_rx == None`，先调用 `daemon.retire_dead_instance(&self.instance)`，再返回 `Err(PumpFailure)` 向控制面推送 `HarnessStreamEvent::Failed`。
- **共享实例单次复用断连透明重连**：
  - 一元 RPC（`list_external_sessions` 等）以及 `start_session` / `resume_session` 的首帧建线程 RPC 若在已复用旧共享实例上遭遇 `DriverError::TransportClosed`（例如旧守护刚在极短窗口前崩溃但读线程尚未触发清理），调用 `daemon.retire_dead_instance(&instance)` 后自动重新 `acquire` 新共享守护重试 **1 次**；若新建实例直接失败或错误非 `TransportClosed`（如 `-32601`、`-32602`、`429`、`InvalidPayload`），严禁重试直接映射返回。

### D8. 停机确定性回收

- `CodexAppServerBackend::shutdown()` 调用 `self.daemon.shutdown().await`（必须保持完全幂等，适配 `HostHarnessAdapter::shutdown()` 可能对其发起的两次调用）：
  - 置 `shutting_down = true`、取消建连令牌；
  - 取出当前 `active` 与全部 `draining` 实例，逐一并发/顺序调用 `instance.shutdown_once().await`（`CodexMultiplexClient::shutdown()`：先广播关闭全部路由取消在途请求，再优雅关闭 stdin + 超期强杀整棵受管进程组并 join 3 个 I/O 线程）；
  - 等待全部已登记 `drain_tasks` 完成退出；
  - 清理临时后备空目录（若曾创建）。
- `CodexAppServerBackend::Drop` 与 `SharedCodexDaemon::Drop`（最后强引用释放时）若未显式 `shutdown()`，触发 `daemon.cancel_now()`，并**先从 `DaemonInner` 取出并 `drop` 全部 `active` 与 `draining` 实例（触发底层 `CodexConnectionIo::drop` 强杀进程树并释放 OS `cwd` 目录句柄）**，然后再清理 `fallback_empty_cwd`，防止 Windows 因进程尚存活锁住 `cwd` 导致目录删除失败。

### D9. 测试桩升级与存量 Worktree 测试适配

- **`mock_codex_app_server.rs`**：
  - 进程启动时若配置 `AURIGA_MOCK_CODEX_META_LOG`，记录 `CWD=<dir>`、`ARGS=<args>` 与 `PID=<pid>` 供测试断言中立空目录与 `-c thread_unload_delay_secs=5`。
  - 默认模式对 `thread/start` 分配递增 `threadId`（第 1 个固定 `"codex-raw-root-1"` 保证既有单会话测试零破坏，第 2 个起为 `"codex-raw-root-2"`...），并在后台每条连接上用 `std::thread::spawn` + `Arc<Mutex<BufWriter<Stdout>>>` 处理可异步并发阻塞的测试模式（如多项目并发回合与单会话挂起隔离模式，确保一个回合挂起或等待审批时不阻塞同一守护连接处理另一项目的 `turn/start`、`thread/start` 与 `thread/unsubscribe`）。
  - 实现 `thread/unsubscribe`：默认记录 `UNSUBSCRIBED=<threadId>` 并释放内部持有标记返回 `{"status":"unsubscribed"}`；支持 `AURIGA_MOCK_UNSUBSCRIBE_MODE=unsupported`（返回 `-32601`）与 `hang`（阻塞超期以验证有界超时不卡死）；且若 `AURIGA_MOCK_CODEX_CRASH_AFTER_FIRST_TURN=1` 则在首轮完成后主动退出进程，供崩溃自愈端到端测试复现。
- **`git_worktree_isolation.rs`**：
  - 保留原有 `wt_arch`（归档 `cleanup_worktree: true`）与 `wt_hard`（硬删除 `cleanup_worktree: true`）完整 Worktree 目录秒删、Git worktree list 清理与并发 `mock` ACP 进程退出断言；将原断言“全部 `resident_pids` 含 codex 均退出”更新为精确校验“共享守护 `codex` 唯一 PID 在 Worktree 归档/硬删除后**继续保持存活**、Worktree 目录仍然立即彻底删除、`mock` 独占/只读进程退出，且最终 `host.shutdown()` 后共享守护 PID 归零”。

## Risks / Trade-offs

- **共享进程故障波及面**：多个工作区共享 1 个 `codex app-server` 时，若该进程发生原生 OOM 或被外部信号杀死，同一守护上正在运行中的其他会话会立即报错 `Failed`（空闲会话无感静默并在下次发消息透明恢复）。缓解措施：单会话软取消超时通过 `Draining` 隔离避免主动强杀误伤健康并发会话；崩溃后立即退役坏实例确保下次请求自动拉起健康新代守护。
- **`mock_codex_app_server.rs` 阻塞读写重构风险**：当前模拟桩在单线程 `while let Some(Ok(line))` 中同步 `sleep`（例如 `approval_suspend`、`hang_ignore_interrupt`），在单连接多租户并发测试下会阻塞后续请求读取。缓解措施：将模拟桩内部写回提取为 `Arc<Mutex<Stdout>>`，针对共享并发/软取消隔离新增多线程并发工作模式，保证既有单会话模式 100% 向后兼容。
- **Windows 目录句柄释放时序**：即使 `codex app-server` 守护进程绑定中立空目录，若某些平台下会话内部子任务或临时附件刚结束，需确保 `shutdown()` 严格按 `unregister -> thread/unsubscribe -> temp_dir.cleanup()` 顺序完成后再返回给控制面删除 Worktree 目录。

## Migration Plan

1. 本变更为内部驱动层重构，不涉及数据库 Schema、配置文件结构与外部协议变更；保留 `HostHarnessAdapter` 上与 `external_read_warmer_ttl` 相关的公开签名，供 Wave 3 `#343`（`CLN-01`）统一清理。
2. 如需回滚，可在未合入前直接回退 `codex_app_server_backend.rs` 变更及对应测试适配，无持久状态迁移残留。
