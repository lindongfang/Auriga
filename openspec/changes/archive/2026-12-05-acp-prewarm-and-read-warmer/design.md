# Design

## Context

GitHub Issue #269 Batch 1（`acp-turn-watchdog-and-attachments`）已合入 `main`，解决了回合流式看门狗、委派热路径预筛与附件块透传。当前 `SessionHub::resume_session_only` 与 `ActorCommand::ResumeOnly` 已在 `crates/control-plane/src/domain/session_hub.rs` 落地，但面临三处缺口：
1. `auriga-contract` 尚无面向客户端开放的通用后台预热指令，且现有 `SessionResourcePolicy` 对“已发送提示的热会话”与“仅预热尚未交互的空会话”统一适用 `3600s` 空闲回收阈值；
2. 桌面工作台 `DesktopWorkbenchApp.tsx` 尚未接入挂流后与主动输入前的无阻塞预热；
3. `HostHarnessAdapter` 每次执行 `list_external_sessions` / `preview_external_session` 均新建与销毁 `AcpConnection`，且 `translate_update_to_preview` 将所有非根非空 `session_id` 直接当作子会话处理。

本变更严格保持 `auriga-control-plane` 与 `auriga-transcript` / `auriga-harness-driver` 零依赖隔离及 `auriga-remote-gateway` 仅依赖 `auriga-contract` 的工作区单向门禁。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-contract` 与 `@auriga/contract-client` 冻结并导出 `session_prewarm` 强类型指令。
- 在 `auriga-control-plane` 落地 `SessionWriteToken` 鉴权、`Ephemeral` 幂等与“空预热 `180s` 短 TTL ↔ 受理首轮 `SessionPrompt` 后切回 `3600s`”的精确状态机。
- 在 `auriga-host` 实现 `ExternalReadWarmer`（默认 `45s` 短 TTL 按 `(canonical_workspace_path, harness_id)` 全程持槽锁借用、借前排空、无 `abort()` 确定性关闭回收、错误不回池、`set_command`/写接管/删除主动驱逐与五步停机排空）及 `PreviewScopeTracker` 跨会话作用域隔离。
- 在 `@auriga/desktop-workbench` 实现挂流后预热、冷会话基于用户手势的主动聚焦/首字非空白输入防抖预热及只读历史浏览零预热红线。

**Non-Goals:**
- 不实现 Issue #269 P3（首轮 Prompt 可选附带工作区 Git 焦点摘要）。
- 不调整既有标准 `3600s` 空闲卸载默认值、`SESS-013` 只读历史分页路径与 `HostHarnessAdapter` 正式运行会话模型。
- 不引入任何新的第三方 Rust crate 或 npm 依赖。

## Decisions

### D1. 跨端强类型预热契约（`auriga-contract` & `@auriga/contract-client`）

- **结构冻结**（`crates/contract/src/lib.rs`）：
  - 参数结构：
    ```rust
    #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
    #[cfg_attr(test, derive(ts_rs::TS))]
    #[serde(rename_all = "camelCase")]
    pub struct SessionPrewarmParams {
        pub session_id: String,
    }
    ```
  - 响应结构（`generation` 严格对齐现有结果结构使用 `ts(type = "TimelineGenerationToken")` 品牌映射）：
    ```rust
    #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
    #[cfg_attr(test, derive(ts_rs::TS))]
    #[serde(rename_all = "camelCase")]
    pub struct SessionPrewarmResult {
        pub session_id: String,
        #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
        pub generation: TimelineGeneration,
        pub already_warm: bool,
    }
    ```
  - 在 `CommandPayload` 新增 `SessionPrewarm(SessionPrewarmParams)`（序列化为 `{"action":"session_prewarm","payload":{"sessionId":...}}`），在 `CommandResponse` 新增 `SessionPrewarm(SessionPrewarmResult)`（序列化为 `{"action":"session_prewarm","data":{"sessionId":...,"generation":...,"alreadyWarm":...}}`）。
  - 在 `ts_bindings` 导出列表注册 `SessionPrewarmParams` 与 `SessionPrewarmResult` 并以 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract ts_bindings --locked` 刷新 `clients/packages/contract-client/src/generated/contract.ts`。
  - 在 `crates/contract/tests/fixtures/v1/wire_samples.json` 增补 `session_prewarm` 标准样本，在 `clients/tests/contract-types.test.ts` 补齐正负向（`// @ts-expect-error`）编译期类型断言。
- **取舍**：未复用 `ExternalSessionPrompt` 或扩展 `SessionCreate`，因为新建/恢复已有语义稳定，独立 `session_prewarm` 便于静态归类为 `Ephemeral` 且可在 `SessionTransportPort` 上提供精确返回类型 `SessionPrewarmResult`。

### D2. 控制面 `SessionPrewarm` 编排与空预热 `180s` 短 TTL 状态机（`auriga-control-plane`）

- **权限与幂等**：
  - `crates/control-plane/src/domain/ops.rs`：`command_durability` 将 `CommandPayload::SessionPrewarm(_)` 静态归类为 `CommandDurability::Ephemeral`（走 128 槽内存 LRU 去重，零写 `control.db`）。
  - `crates/control-plane/src/app/mod.rs`：`dispatch_authorized_command` 对 `SessionPrewarm(params)` 校验 `grant.write_token()`，缺失时返回 `Unauthorized`；`ControlPlaneApp::session_prewarm` 校验 `params.session_id.trim()` 非空（否则返回 `InvalidRequest`）并调用 `self.session_hub.prewarm_session(sid).await`。
- **政策与覆写配置**：
  - `SessionResourcePolicy` 新增常量 `DEFAULT_PREWARM_IDLE_RECLAIM_SECONDS: u64 = 180` 与字段 `pub prewarm_idle_reclaim_seconds: u64`（`SessionResourcePolicy::standard()` 设为 `180`）；全仓构造 `SessionResourcePolicy` 的既有测试字面量补齐该字段或改用 `..SessionResourcePolicy::standard()`。
  - `AppConfig` 与 `HeadlessHostConfig` 新增 `pub prewarm_idle_reclaim_override: Option<Duration>`（默认 `None`），注入 `SessionHub::with_prewarm_idle_reclaim_override`。
  - 新增纯计算函数 `SessionResourcePolicy::effective_prewarm_idle_timeout(self, standard_override: Option<Duration>, prewarm_override: Option<Duration>) -> Option<Duration>`：
    - 设 `standard = self.effective_idle_timeout(standard_override)`；
    - 设 `raw_prewarm`：若 `prewarm_override` 为 `Some(d)` 则 `if d.is_zero() { None } else { Some(d) }`；否则若 `self.prewarm_idle_reclaim_seconds == 0` 则 `None`；否则 `Some(Duration::from_secs(self.prewarm_idle_reclaim_seconds))`；
    - 当 `raw_prewarm` 为 `Some(p)` 时返回 `Some(match standard { Some(s) => p.min(s), None => p })`（防止标准阈值设为更短测试窗口时被空预热拉长）；当 `raw_prewarm` 为 `None`（显式禁用空预热短 TTL）时安全回退返回 `standard`。
- **Actor 状态机精准不变量（防误杀热会话与竞态）**：
  - `ActorContext` 维护：
    - `standard_idle_timeout: Option<Duration>`（原 `idle_timeout`）
    - `prewarm_idle_timeout: Option<Duration>`
    - `prewarm_only: bool`（初始 `false`）
    - `has_received_prompt_in_actor: bool`（初始 `false`）
  - `active_idle_timeout(&self) -> Option<Duration>`：当 `self.prewarm_only` 为 `true` 时返回 `self.prewarm_idle_timeout`，否则返回 `self.standard_idle_timeout`；`idle_sleep_deadline()`、`can_idle_shutdown_now()`、`notify_idle_reclaim_due()` 统一调用 `self.active_idle_timeout()`。
  - `ActorCommand::Prewarm { reply }` 与 `ActorContext::handle_prewarm(&mut self)`：
    - 若 `self.harness.is_some()`：仅调用 `self.touch_activity()` 并返回 `Ok((self.sequencer.generation(), true))`，**严禁修改 `self.prewarm_only`**（已受理过 Prompt 的热会话绝不被降级为 `180s`）。
    - 若 `self.harness.is_none()`：调用 `self.ensure_harness_ready().await?` 完成 `connect_acp` + `initialize` + `session/new`/`session/resume` 与 `native_session_id` 持久化绑定；仅当 `!self.has_received_prompt_in_actor` 时设置 `self.prewarm_only = true`；调用 `self.touch_activity()` 并返回 `Ok((self.sequencer.generation(), false))`。
  - `handle_prompt` 受理有效非空提示词（进入运行或排队）时立即设置 `self.has_received_prompt_in_actor = true; self.prewarm_only = false; self.touch_activity();`，使该会话立即切回标准 `3600s` 策略。
  - `SessionHub::prewarm_session` 遇到 `ActorCallError::ActorClosed` 时参照 `resume_session_only` 调用 `get_or_recover_actor` 重试一次，并在 `#[cfg(test)]` 下提供轻量原子计数器（如 `prewarm_actor_closed_retries`）以便控制面单测确定性验证该兜底重试分支确实被触发（而非概率性绕过）。

### D3. 宿主 `Short-TTL Read Warmer`、`PreviewScopeTracker` 与停机/驱逐闭环（`auriga-host`）

- **配置与装配**：
  - `HeadlessHostConfig` 新增 `pub external_read_warmer_ttl: Duration`（默认 `Duration::from_secs(45)`，`Duration::ZERO` 禁用）与 `pub prewarm_idle_reclaim_override: Option<Duration>`（默认 `None`）；`HostHarnessAdapter` 新增 `read_warmer: Arc<ExternalReadWarmer>` 及链式配置器 `with_external_read_warmer_ttl`。
  - `build_app_config` 透传 `prewarm_idle_reclaim_override`；`build_harness_adapter` 注入 `external_read_warmer_ttl`。
- **`ExternalReadWarmer` 并发、借用锁、无 `abort()` 回收与停机协议**：
  - **复合键规范化**：`ReadWarmerKey { canonical_workspace: String, harness_id: String }`，使用 `auriga_platform::paths::canonicalize_workspace_path`（失败时保留原 trimmed 串），与 `build_app_config` 工作区规范化口径一致，避免 Windows 大小写/相对路径/`\\?\` 差异造成缓存分裂或驱逐漏网。
  - **两级锁与借用全程持槽锁不变量**：
    - 外层 `slots: tokio::sync::Mutex<HashMap<ReadWarmerKey, Arc<ReadWarmerSlot>>>` 仅用于查找或插入 `Arc<ReadWarmerSlot>`，绝不跨越任何 I/O `.await`；
    - 槽内 `inner: tokio::sync::Mutex<Option<WarmReadConn>>` 保证同键的 `list_external_sessions`、`preview_external_session` 与 `evict` **严格串行**，不同键完全并行；
    - 借用句柄 `BorrowedReadConn` 在 `connect_acp`、`session_list` / `session_load` RPC 及归还判定的**整个借用期间全程持有 `slot.inner` 互斥锁守卫**（从槽中暂取 `Option<WarmReadConn>` 到局部变量执行 RPC 后决定归还或销毁，结束时释放守卫）。若借用期发生 Future 取消或 Panic，`BorrowedReadConn` 的 `Drop` 守卫（或已暂取出的 `Option<WarmReadConn>`）不放回 `slot.inner`，并由 `AcpConnection` / `ManagedProcessRegistry` 清理底层进程树，严禁在借用中途释放槽锁导致重复拉起第二个进程或被 `evict` 跳过。
  - **连接借出检测、借前排空与无 `abort()` 回收协议**：
    - `WarmReadConn { conn: AcpConnection, update_rx: mpsc::Receiver<AcpUpdateEvent>, epoch: u64, last_used: tokio::time::Instant, reaper_cancel: CancellationToken }`；另有池级 `reapers: tokio::sync::Mutex<Vec<JoinHandle<()>>>`（或按需剪枝已完成任务）及 `pool_cancel: CancellationToken` 与 `shutting_down: AtomicBool`。
    - **借前健康检测与排空**：取出槽内既有 `WarmReadConn` 后，先取消其旧 `reaper_cancel.cancel()`，再循环 `update_rx.try_recv()` 排空所有残留尾通知（`AcpConnection` 不暴露 `is_closed()` 公开方法，若 `try_recv()` 返回 `Err(TryRecvError::Disconnected)` 即判定连接已闭合）；若检测到已断开，立即调用 `close_connection(&conn).await` 等待进程彻底关闭后再 `connect_acp` 新建连接。
    - **归还与无 `abort()` `reaper`**：仅当 `!ttl.is_zero() && rpc_ok && rx_open && !shutting_down.load(Acquire)` 时归还入池：取消旧 `reaper_cancel`，递增 `epoch`，记录 `last_used = Instant::now()`，创建新 `reaper_cancel = pool_cancel.child_token()`，将 `WarmReadConn` 放回 `slot.inner`，随后在**持外/释放锁后**记录新的 `JoinHandle`。`reaper` 任务仅在 `tokio::select! { _ = sleep_until(deadline) => {}, _ = reaper_cancel.cancelled() => return }` 中响应取消（**绝不对运行中 `reaper` 调用 `abort()` 截断关闭**）；到期后获取 `slot.inner.lock().await`，**在持有槽锁期间**二次核验 `slot.epoch == expected_epoch && slot.last_used.elapsed() >= ttl` 后才 `take()` 并**仍在槽锁保护下执行完 `close_connection(&conn).await`**（确保并行的 `evict` 或后续 `acquire` 获取同一槽锁时必等待旧进程彻底退出）。
    - **错误即时销毁**：若借用期间发生任意 RPC 超时、协议错误、`-32601` 或 `rx_open == false`，立即在持槽锁下执行 `close_connection(&conn).await` 彻底关闭进程后归零，不放回池中。若 `ttl.is_zero()`，每次直接新建并 `close_connection`，零缓存。
  - **写接管、配置热更与原生删除主动驱逐**：
    - `HostHarnessAdapter::set_command(&self, harness_id, ...)` 热更指定 `harness_id` 配置后，异步调用或通过 `evict_by_harness(harness_id)` 驱逐该 `harness_id` 关联只读池槽位（若仅需同步签名不可 `.await`，则由调用方确保驱逐或将 `set_command` 保持兼容并额外提供/内部处理：注意核查 `set_command` 是否被同步上下文调用！检查现有代码：`set_command` 是同步方法还是仅测试/配置调用？如果 `set_command` 是同步方法不能直接 `.await`，则需在 D3 写明：`set_command` 改为同步更新 `commands` 并使相关只读连接失效——例如在 `HostHarnessAdapter` 维护单调 `harness_epoch: AtomicU64` 或每槽记录 `command_generation`，在 `acquire` 校验 `conn_generation != current_generation` 即立即关闭丢弃旧连接并重建！该无锁代际校验零破坏同步 `set_command` 签名且 100% 防止测试调用 `set_command` 切换模拟桩后复用旧健康连接！）。
    - `HostHarnessAdapter::start_session`、`resume_session`（覆盖普通唤醒与 `external_session_prompt`）与 `delete_native_session` 在发起 `connect_acp` 前，先调用 `self.read_warmer.evict(&spec.workspace_path, &spec.harness_id).await` 获取对应槽锁，取消 `reaper_cancel`、取出既有连接并同步等待 `close_connection(&conn).await` 完成退出后才继续。
  - **五步停机排空与 `Drop` 兜底**：
    - 新增 `HostHarnessAdapter::shutdown(&self)` 调用 `self.read_warmer.shutdown().await`：`shutting_down.store(true, Release)` → `pool_cancel.cancel()` → 持 `slots` 锁取出全部 `Arc<ReadWarmerSlot>`（释放 `slots` 锁）→ 逐槽持 `slot.inner` 锁取消 `reaper_cancel`、`take()` 出 `WarmReadConn` 并在释放槽锁后（无锁并发或顺序）执行 `close_connection(&conn).await` → 最后取出所有活跃 `reaper` `JoinHandle` 并在**零持任何槽锁**下全部 `.await` 退出，绝不死锁且 100% 等完进程树归零。
    - 在 `HeadlessHost::shutdown()` Step 3（紧接 `self.app.shutdown_sessions().await` 后、Step 4 排空快照前）调用 `self.harness_adapter.shutdown().await`；在 `HeadlessHost::drop()` 补充调用 `self.harness_adapter.cancel_read_warmer_now()` 取消 `pool_cancel`，防止未显式停机直接 `Drop` 导致后台任务延迟至 `45s`。
- **`PreviewScopeTracker` 跨会话作用域隔离与自环/父校验**：
  - 定义 `struct PreviewScopeTracker { root_native_id: String, known_subagents: HashSet<String> }`。
  - `translate_update_to_preview(event, tracker, seq_counter)` 严格过滤：
    1. 丢弃 `event.session_id.trim().is_empty()`；
    2. 若 `event.session_id == tracker.root_native_id`，视为根作用域事件（`scope_sub = None`）；若为 `subagent_delegated`，提取非空 `child` 与 `parent`（缺省回退至 `event.session_id`），仅当 `child != tracker.root_native_id && child != parent && (parent == tracker.root_native_id || tracker.known_subagents.contains(&parent))` 时才插入 `tracker.known_subagents`；
    3. 若 `tracker.known_subagents.contains(event.session_id.as_str())`，视为已委派子会话事件（`scope_sub = Some(event.session_id.as_str())`）；若为嵌套 `subagent_delegated`，按同样自环与父作用域合法性校验后登记子会话；
    4. 其他任何既不匹配 `root_native_id` 也不在 `known_subagents` 中的 `event.session_id`（例如未委派跨会话噪声或前次会话污染事件）一律丢弃返回 `None`。

### D4. 桌面工作台无阻塞预热触发、手势防误触与状态清理（`@auriga/desktop-workbench`）

- **纯逻辑判定抽离**：在 `clients/apps/desktop-workbench/src/workbench/ops-helpers.ts` 提炼纯函数 `buildPrewarmScopeKey(nodeId, sessionId)` 与 `shouldTriggerSessionPrewarm(input)`，签名与约束冻结如下：
  - 输入参数：`{ nodeId, sessionId, connected, canWrite, isRunning, trigger, isUserInitiatedFocus, suppressFocusPrewarm, prevDraftText, nextDraftText, inFlightKeys, warmedAtByKey, nowMs, cooldownMs }`；
  - `trigger` 取 `"post_create" | "composer_focus" | "composer_first_input"`；
  - 公共门禁：`!nodeId || !sessionId || !connected || !canWrite || isRunning` 返回 `false`；`inFlightKeys.has(key)` 或距 `warmedAtByKey.get(key)` 不足 `cooldownMs`（默认 `30_000 ms`）返回 `false`；
  - 分支门禁：
    - `"post_create"`：放行（新建流程中必须在 `await loadSessionFirstScreenAndSubscribe(created.sessionId)` 完成后才异步调用，严禁阻塞 `Subscribe`）；
    - `"composer_focus"`：仅当 `isUserInitiatedFocus && !suppressFocusPrewarm` 时放行（排除切换会话自动聚焦窗口与无用户手势的脚本/程序 `el.focus()`）；
    - `"composer_first_input"`：仅当 `prevDraftText.trim().length === 0 && nextDraftText.trim().length > 0` 时放行（忽略纯空白字符并确保空白后输入首字能正常触发）。
- **DOM 用户手势判定与非响应式集合管理（`DesktopWorkbenchApp.tsx`）**：
  - 点击切换既有冷会话（`handleSelectSession`）严禁调用预热，并设置短暂 `suppressFocusPrewarm` 抑制窗口以隔离未来可能增加的自动聚焦。
  - 在输入框记录最近用户交互意图时间戳（`onPointerDown` / `onMouseDown` 于该输入框触发，或 `window`/`input` 收到 `Tab` 键且 `focus` 发生在短时间窗内，如 `<= 250ms`；若两者均无直接收到 `onFocus`，则判定 `isUserInitiatedFocus = false` 拦截无手势程序聚焦，兼容 Chromium 与 WebKit）。
  - `inFlightKeys`（`Set<string>`）与 `warmedAtByKey`（`Map<string, number>`）使用普通非响应式集合保存，避免额外 SolidJS 信号追踪重渲染；当 `session_prewarm` 异步返回后写入 `warmedAtByKey` 前先核对当前目标会话仍存在且节点仍处于已连接态；当会话被硬删除、节点断连/切换或预热失败时清理对应键；预热失败仅静默清理状态并允许后续重试，**严禁弹出 `statusBanner` 或阻塞用户发送 `session_prompt`**。
- **Mock 传输适配**：在 `clients/apps/desktop-workbench/src/workbench/mock-transport.ts` 补齐 `session_prewarm` 处理分支及 `Subscribe(CursorStream)` 调用序轨迹记录（支持观测 `session_create -> Subscribe(CursorStream) -> session_prewarm` 序、为冷会话设置多页历史夹具以便测试冷历史翻页、切换内置热态 `alreadyWarm` 并注入预热延迟与失败开关）。

## Risks / Trade-offs

- **`SessionPrewarm` 误将已受理过 `Prompt` 的热会话降级为 `180s` 短 TTL** → `ActorContext::handle_prewarm` 在 `self.harness.is_some()` 或 `self.has_received_prompt_in_actor == true` 时绝不设置 `prewarm_only = true`，仅返回 `alreadyWarm: true` 并刷新活动时间戳。
- **`reaper` `abort()` 截断关闭或出锁关闭导致接管/停机前进程尚在退出中** → 采用借用全程持槽锁 + `CancellationToken` 无 `abort()` 取消 + `reaper` 持槽锁执行 `close_connection` + `shutdown` 先摘槽再零持锁 `.await` `JoinHandle`，彻底消除竞态与死锁。
- **工作区路径非规范写法或热更 `set_command` 导致只读池驱逐/失效漏网** → `ReadWarmerKey` 统一用 `canonicalize_workspace_path` 计算，且 `HostHarnessAdapter::set_command` 递增每 Harness `command_generation` 触发借用自动失效重建（零破坏同步方法签名）。
- **桌面工作台无手势程序聚焦或空白输入导致误触或漏触** → 通过指针/`Tab` 手势时间窗 + `suppressFocusPrewarm` 双重拦截程序聚焦，使用 `trim()` 边界判定首字输入，且异步回写前复核会话存活。

## Migration Plan

- `auriga-contract` 仅执行纯加法协议演进（新增 `session_prewarm` 动作变体），对未发送该动作的旧客户端 100% 后向兼容。
- `HeadlessHostConfig` 与 `SessionResourcePolicy` 新增配置项均提供安全默认值（`180s`、`45s`），支持通过配置 `0` 立即回退至禁用短 TTL / 禁用只读缓存的既有行为。
