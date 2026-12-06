# Design

## Context

当前 `crates/host/src/harness_guardrails.rs` 中的 `HarnessConcurrencyGate` 按 `harness_id` 独立维护 `HashMap<String, Arc<HarnessLimiterState>>`，且 `ExternalReadWarmer` / `CodexReadWarmer` 在缓存短生命周期只读连接期间直接 `drop(permit)` 导致真实存活的后台子进程脱离并发计数约束；控制面 `SessionHub` 虽然支持 `session_prewarm`（180s 短 TTL 空闲卸载）与 `3600s` 标准空闲卸载，但在全局进程池触顶时缺少主动按优先级回收后台闲置热进程的能力。同时，`C-01`（`#299`）已在 `crates/contract` 与 `crates/control-plane` 冻结了 `HarnessConfigListResult.{global_max_concurrent_processes, active_root_processes}` 与 `HostConcurrencyUpdateParams` 等跨端契约。详细动机与范围见 `proposal.md`。

## Goals / Non-Goals

**Goals:**
- 在 `crates/host` 与 `crates/control-plane` 落地节点级单一全局并发进程池（默认 `8`、受控范围 `1..=16`），原子持久化于本地 `harness-config.json` 并通过 `LocalAdminToken` 鉴权更新。
- 在宿主内部建立双层漏斗并发门控：全局总上限 `1..=16` 与 `agy` 隐式防封号上限 `min(global_limit, 3)` 在同一临界区内原子校验，彻底杜绝动态调整或跨驱动并发击穿红线。
- 实行按根会话树计费（1 棵活跃根主会话树及其派生全部子代理仅占 1 槽位）与只读缓存进程全生命期槽位绑定。
- 实现池满优先驱逐：`ExternalReadWarmer` / `CodexReadWarmer` 闲置只读连接 > `session_prewarm` 空预热根会话 > 完成回合后空闲保活根会话（LRU），仅当真实运行中或存在待决审批/排队输入的根会话占满配额时确定性限流拒绝。

**Non-Goals:**
- 不修改任何 `clients/*` 文件或重新生成 `contract.ts` / JSON Schema（由 `#299` `C-01` 冻结，前端卡片由 `#314` `F-07` 独立实现）。
- 不修改 `crates/contract`、不改动 `control.db` / `transcript.db` SQLite Schema，不引入内置 CLI 安装器或跨平台新第三方运行时依赖。
- 不改变 `HarnessCircuitBreaker` 严格二态 `closed | open` 语义、Windows `.cmd`/`.bat` 硬拦截规则及 `agy` 零凭证触碰边界。

## Decisions

### 1. 单一共享状态双层漏斗（`crates/host/src/harness_guardrails.rs`）

1. **统一持久化状态 `HarnessRuntimeStore`**：
   - 将 `global_max_concurrent_processes`（默认 `DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES = 8`）与 `entries: BTreeMap<String, HarnessPersistedEntry>` 收拢于单一 `RwLock<RuntimeStoreState>`，确保每次 `update` 或 `update_global_max_concurrent_processes` 写出一致的 `harness-config.json` 快照。
   - 向后兼容旧版 `harness-config.json`：缺失 `globalMaxConcurrentProcesses` 时反序列化回填 `8`，磁盘越界值加载时钳制在 `1..=16`。
   - `update_global_max_concurrent_processes(requested)` 严格检验 `(1..=16).contains(&requested)`，越界返回 `Err(ContractErrorCategory::InvalidRequest)`；成功更新全局上限时清除非 `agy` 历史显式单驱动覆写（以免旧式 `harness-config.json` 中的 `8` 或 `12` 卡死全局提升至 `16` 的能力），同时保留 `agy` 隐式上限 `min(global_limit, 3)`（若管理员曾通过兼容单驱动接口显式配置 `agy` 上限在 `1..=3`，则叠取 `min(global_limit, explicit_agy_limit, 3)`）。
   - `build_runtime_config_item` 结合当前 `global_limit` 计算每个驱动对外回显的有效 `max_concurrent_processes`（`agy` 显示 `min(global_limit, explicit_or_default, 3)`，其余驱动若无显式覆写则回显 `global_limit`）与上下界。
2. **单一 `Mutex<PoolGateState>` 双层门控 `HarnessConcurrencyGate`**：
   - 将原先按 `harness_id` 拆分的多把互斥锁合并为单一 `Arc<PoolGateInner>`（内含唯一 `Mutex<PoolGateState>` 与唯一 `Notify`）。
   - `PoolGateState` 维护：
     - `global_limit: u32`（范围 `1..=16`）
     - `harness_overrides: HashMap<String, u32>`（仅用于 `agy` `1..=3` 兼容钳制或显式测试单驱动收紧）
     - `total_active: u32`
     - `per_harness_active: HashMap<String, u32>`
     - `root_active: u32`
     - `warm_cache_active: u32`
     - `active_root_sessions: HashMap<String, usize>`（同一 `root_session_id` 在并发/重入边界下只记一次根槽位；不同活跃根会话各自持有 1 个 `PermitKind::RootSession` 槽位，根会话内的子 Agent 委派通过复用既有根句柄/连接运行，绝不再调用 `start_session` 或消耗新槽位）
   - **许可类别 `PermitKind` 与阻塞原因 `PoolBlockReason`**：
     - `PermitKind::RootSession { root_session_id: Option<String> }`：活跃/热保活根主会话槽位，计入 `total_active`、`per_harness_active` 与 `root_active`（供 `activeRootProcesses` 指标查询）。
     - `PermitKind::ShortLived`：只读探测、单次握手、`delete_native_session`、`fork_thread`、`revert_thread` 等短期操作，计入 `total_active` 与 `per_harness_active`，不计入 `root_active`。
     - `PermitKind::WarmCache`：归还入只读缓存池的闲置后台热进程持有态，计入 `total_active` 与 `per_harness_active` 及 `warm_cache_active`，不计入 `root_active`。
     - 同一 `ConcurrencyPermit` 支持就地 `promote_to_short_lived()`（缓存命中复用，零增量占槽）与 `demote_to_warm_cache()`（使用完毕回池，保持总槽位锁定直到连接真正关闭或驱逐），彻底消除只读热进程泄漏槽位或命中复用双倍扣减的风险。
   - **阻塞区分**：`try_acquire(harness_id, kind)` 先校验 `harness_active < effective_limit_for(harness_id)` 再校验 `total_active < global_limit`（或反之——取舍：`agy` 达到 `3` 而全局池未满时必须返回 `PoolBlockReason::HarnessCapReached`，以便编排层只驱逐 `agy` 自身闲置热进程而绝不误杀 `codex`）。若全局也同时触顶且当前就是 `agy` 达 `3`，必须先检查单驱动上限再检查全局上限：当且仅当 `agy` 自身达上限时返回 `HarnessCapReached`（因为即使腾出 `codex` 槽位也无法放行 `agy`，必须释放 `agy` 槽位），当单驱动未触顶而 `total_active >= global_limit` 时返回 `GlobalCapReached`。

### 2. 只读缓存池许可绑定与无死锁 LRU 驱逐（`WP2`）

1. **`ShortTtlReadPool<C>`（`crates/host/src/harness_adapter/read_pool.rs`）**：
   - 新增 `evict_lru(&self) -> Option<C>` 与 `evict_oldest_matching<P>(&self, predicate: P) -> Option<C>`，先收集过期连接，再沿 `order` 队列从最久未用端挑选首个匹配项摘除，供泛型池复用方调用。
2. **`DriverRuntimeConfig` 与 `HarnessDriverBackend` SPI（`crates/host/src/harness_adapter/spi.rs`）**：
   - `DriverRuntimeConfig` 新增 `pub short_lived_permit_acquirer: Option<ShortLivedPermitAcquirer>`（异步回调类型 `Arc<dyn Fn(String) -> BoxFuture<'static, Result<ConcurrencyPermit, ContractErrorCategory>> + Send + Sync>`），使只读缓存未命中冷建连接时能通过统一驱逐循环获取 1 个 `ShortLived` 许可；缓存命中复用时跳过此回调直接把缓存内旧 `ConcurrencyPermit` 升级为 `ShortLived`。
   - **明确短期操作许可归属边界（消除漏限流与双倍占槽）**：
     - `AcpBackend` 中 `spec.harness_id == "agy"` 的 `list_external_sessions` / `preview_external_session` 直连分支不走 `ExternalReadWarmer`，但在调用 `connect_acp` 前 MUST 同样通过 `runtime.short_lived_permit_acquirer` 申请 `1` 个 `ShortLived` 许可，并持续持有至 `close_connection(&conn).await` 完成后再释放（确保 `agy` 只读直连绝不绕过并发门控）；
     - `delete_native_session`、`fork_thread`、`revert_thread` 与 `probe_single_*_handshake` 统一由外层 `HostHarnessAdapter` 申请并持有 `1` 个 `ShortLived` 许可；对应 `CodexAppServerBackend::delete_native_session` 与 `AcpBackend::delete_native_session`、`fork_thread`、`revert_thread` 对齐，改为在 `read_warmer.evict` 清理旧只读池连接后直接短生命周期 `connect_codex_app_server` 并 `close_codex_connection`（不再嵌套走 `read_warmer.acquire`），彻底避免单次删除申请 `2` 个槽位在 `global_limit == 1` 时发生确定性自锁。
   - `HarnessDriverBackend` 新增 `fn evict_one_idle_read_cache(&self, _target_harness_id: Option<&str>) -> BoxFuture<'_, bool>`（默认返回 `false`）。
3. **`ExternalReadWarmer`（`acp_backend.rs`）与 `CodexReadWarmer`（`codex_app_server_backend.rs`）**：
   - `WarmReadConn` 与 `WarmCodexConn` 均持有 `permit: Option<ConcurrencyPermit>` 与 `last_used: tokio::time::Instant`。
   - 为避免在 `finish` 归还时与 `evict_one_idle` 发生状态竞争：`BorrowedReadConn` / `BorrowedCodexReadConn` 在借用期独占整个槽位互斥锁 `slot.inner`（`OwnedMutexGuard<Option<WarmConn>>`）并把 `WarmConn` 从 `Option` 中 `take()` 出；归还时调用 `demote_to_warm_cache()` 后写回 `*slot_guard = Some(warm)`。
   - **无死锁 `evict_one_idle(&self, target_harness_id: Option<&str>) -> bool`**：
     - 获取 `self.slots.lock().await` 克隆所有 `(ReadWarmerKey, Arc<ReadWarmerSlot>)` 列表后**立即释放 `self.slots` 锁**；
     - 遍历候选槽位时仅过滤匹配 `target_harness_id`（若为 `Some(hid)`）的键，对 `slot.inner` **严禁 `.lock().await`，仅使用 `try_lock()`**——正在执行 `list`/`preview` RPC 的连接必然无法 `try_lock()`，自然被跳过且绝对不会与借用者互相阻塞；
     - 在可 `try_lock()` 且内部为 `Some(warm)` 的槽位中选取 `last_used` 最早（LRU）者，先将候选 `slot_guard` 暂存并在循环结束后统一选择最老的 1 个槽位（避免同时持有多个槽位锁），取出 `warm`、立即释放槽位锁、取消 `warm.reaper_cancel`、`close_connection(&warm.conn).await` 后再 `drop(warm.permit)`。
     - **防丢失唤醒 `PoolEvictNotifier`**：只读借用连接归还并调用 `demote_to_warm_cache()` 后，池中 `total_active` 计数并未减少，但出现了新的可驱逐 `WarmCache` 候选；因此必须在先写回并 `drop(slot_guard)`（确保后续 `evict_one_idle` 的 `try_lock()` 立即可见并可摘除该槽位）之后，通过 `PoolEvictNotifier::notify()` 唤醒正在门控等待队列中阻塞的任务。

### 3. 控制面闲置热会话优先驱逐与无环编排（`WP3`）

1. **`SessionHub` 热状态索引与受控驱逐（`crates/control-plane/src/domain/session_hub.rs`）**：
   - 新增 `WarmSessionEntry { actor_instance_id: u64, harness_id: String, has_live_harness: bool, warmup_phase: ActorWarmupPhase, is_busy: bool, last_activity: tokio::time::Instant }` 维护在 `SessionHub.warm_states: Arc<Mutex<HashMap<String, WarmSessionEntry>>>`。
   - `is_busy` 定义为 `active_run_id.is_some() || !pending_approvals.is_empty() || !queued_prompts.is_empty()`。
   - 新增 `ActorCommand::TryEvictIdleHarness { reply: oneshot::Sender<bool> }`：
     - 进入 `SessionActor` 单线程串行事件循环后再次检查 `self.is_idle_for_reclaim() && self.harness.is_some()`，若期间已有新提示词/审批/运行插入则立即返回 `false`；
     - 确认闲置后 `take()` `self.harness`、`self.harness_events = None`、`self.warmup_phase = ActorWarmupPhase::Cold`、刷新 `warm_states.has_live_harness = false`、异步等待 `handle.shutdown().await`（确保底层进程组退出且 `ConcurrencyPermit` 在返回前已彻底归还并发池）、若 `is_dirty` 则 `flush_session_clean`、更新 `live_summaries` 并返回 `true`。**全程保留 `SessionActor` 自身及所有订阅客户端句柄**，下一条消息到达时 `ensure_harness_ready()` 自动通过 `resume_session` 透明重建连接，保持原时间线代际与连续轮次号。
   - **排序规则**：`evict_one_idle_warm_session(target_harness_id, exclude_session_id)` 按 `(warmup_phase != PrewarmOnly, last_activity)` 升序排序（空预热 `PrewarmOnly` 永远优先于 `PromptActive` 热保活，同优先级按最久未活跃 LRU 顺序淘汰），并在释放 `warm_states` 锁与 `actors` 锁之后逐个发送 `TryEvictIdleHarness`（单次超时不超过 `5s`），首个返回 `true` 即停止。
   - **防丢失唤醒 `HarnessPort::notify_idle_session_reclaimable()`**：当 `SessionActor` 的 `sync_warm_state` 观测到会话持有的活连接从 `is_busy == true` 迁移到 `is_busy == false`（变为可驱逐闲置热会话）时，`total_active` 同样未减少；控制面在更新索引后调用 `harness_port.notify_idle_session_reclaimable()`，经宿主门面触发并发门控 `notify_waiters()`，确保正在等待的请求立即醒来执行驱逐。
2. **控制面校验与宿主装配（`app/mod.rs`、`harness_adapter/mod.rs`、`runtime.rs`）**：
   - `ControlPlaneApp::host_concurrency_update` 在入口先校验 `(MIN_GLOBAL_MAX_CONCURRENT_PROCESSES..=MAX_GLOBAL_MAX_CONCURRENT_PROCESSES).contains(&params.global_max_concurrent_processes)`，越界返回 `ContractErrorCategory::InvalidRequest`；合法值委托 `harness_port.update_host_concurrency(params)`。
   - `ControlPlaneApp::evict_one_idle_warm_session` 暴露给宿主通过 `Weak<ControlPlaneApp>` 回调绑定到 `HostHarnessAdapter::bind_idle_session_evictor`，在 `HostRuntimeAssembly` 停机后弱引用自动失效，零内存泄漏且严格遵守 `auriga-control-plane` 不依赖 `auriga-host` 的单向依赖红线。
   - **冷态等待与热态被驱逐的无死锁 DAG 证明**：
     - 持有 `ConcurrencyPermit` 且处于空闲可驱逐态的会话/只读连接不依赖申请新槽位即可完成 `shutdown`；
     - 等待新槽位的调用方在触发 `evict_*` 前已从 `HarnessConcurrencyGate` 锁退出（绝不持 gate 锁执行异步驱逐），并借助 `exclude_root_session_id` 保证不误驱逐自身（虽然自身此时尚未持有 `harness` 也天然不命中）；
     - 同一时间只有一个活跃控制流可摘除同一个闲置 `SessionActor` 的 `harness`（`Actor` 串行队列保障），同一个只读槽位同一时间只有一个 `try_lock` 摘除；
     - **特殊路径闭环**：`PermittedSessionHandle::shutdown(&self)` 在调用 `self.inner.shutdown().await` 彻底停止底层连接泵/进程后再显式 `take()` 并 `drop` `permit_slot`，确保控制面收到 `handle.shutdown().await` 返回的时刻，对应的并发池槽位已经释放并唤醒等待者。
     - **驱逐循环**：当 `try_acquire` 阻塞时：
       - 若阻塞原因为 `HarnessCapReached`：只尝试驱逐 `Some(harness_id)` 的只读缓存，然后尝试驱逐 `Some(harness_id)` 的闲置热会话；
       - 若阻塞原因为 `GlobalCapReached`：先尝试驱逐 `Some(harness_id)` 只读缓存 → 再尝试驱逐 `None`（任意驱动）只读缓存 → 再尝试驱逐 `Some(harness_id)` 闲置热会话 → 最后尝试驱逐 `None`（任意驱动）闲置热会话。
       - 每次成功驱逐任一项立即重试 `try_acquire`；若全部可驱逐项为空，进入 `tokio::select!` 等待 `shutdown`、`deadline` 或 `notified()`，超时返回 `ContractErrorCategory::InternalUnavailable`。

## Risks / Trade-offs

- [并发多任务同时触发驱逐时，只读 `evict_one_idle` 可能均返回 `false` 或同时驱逐超过 1 个闲置会话] → 驱逐自身仅回收真正闲置可透明恢复的后台缓存进程，不损伤正在运行的任务或用户上下文；每次驱逐循环仅摘除 `1` 个最优候选并立即重试 `try_acquire`，且 `Actor` 串行队列保证同一 `SessionActor` 不会被重复回收或误杀在途新回合。
- [既有测试 `acp_032` 曾用「已跑完短回合保持闲置长连接」来模拟 2/2 槽位占满] → 在落地闲置热进程优先驱逐后，纯粹闲置保活的旧连接会被优先自动回收以放行新请求，这是期望的新行为；对应需在 `acp_032` 与新增集成测试中区分「闲置热会话被优先驱逐放行」与「真实运行中/待审批活跃会话占满确定性拒绝」两条验证路径。
- [工作区当前存在两个无关未跟踪变更目录（`control-session-rename-b01/`、`pairing-role-downgrade-b08/`）] → 本次严格隔离读写范围，所有 Git 操作仅精确暂存/提交本次变更文件，绝不触碰无关文件或 `clients/*`。
