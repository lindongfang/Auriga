# Design

## Context

动机与边界见 `proposal.md`。当前 `crates/harness-driver/src/engines/codex_app_server/` 已具备无 Shell 受管进程组拉起、严格 `\n` 字节分帧（`4 MiB` 分配前硬上限与空行心跳跳过）、省略 `"jsonrpc"` 头的 JSONL 编解码、双阶段 `initialize -> initialized` 握手以及单会话 `CodexAppServerConnection`。但在演进至单进程承载多项目/多 Worktree 会话时存在三处底层缺口：

1. 缺少 `thread/unsubscribe` 原语，宿主无法在不杀死 `codex app-server` 进程的前提下通知服务端卸载单个原生线程并释放 `~/.codex/thread-writer-locks`。
2. `CodexAppServerConnection` 仅暴露单一 `mpsc::Receiver<CodexServerNotification>` 与连接级固定的 `thread_established_observer`，多协程并发调用 `thread/start` 或 `thread/resume` 时无法在读线程将各自响应的根 `thread.id` 零窗口绑定到不同会话通道。
3. 反向请求登记在连接级唯一的 `RpcRouter::pending_permissions` 上，导致任一会话进入待审批或待提问人工交互态时，其挂起计数会跨会话污染同一连接上其他活跃会话的流式空闲看门狗，且单会话退出时无法仅隔离清理自身挂起的反向请求。

## Goals / Non-Goals

**Goals:**

- 在 `protocol.rs` 与 `connection.rs` 实现符合官方 `codex app-server` v2 Schema 的 `thread/unsubscribe` 编解码与 RPC 方法，严格保持未知扩展字段与大整数保真、`-32601 -> CapabilityUnsupported` 映射及诊断脱敏。
- 在 `mux.rs` 实现 `CodexMultiplexClient` 与 `CodexThreadRouteHandle`，支持单受管进程连接并发挂载任意数量独立根会话树（含多层 `collabAgentToolCall` 子智能体线程），保证读线程零窗口注册、流式通知与四态审批/多题提问/`serverRequest/resolved` 精准路由、越权请求即时取消回写及按会话完全隔离的人工挂起计数。
- 保证单会话注销或 `Drop` 时的舱壁隔离（不中断其他活跃会话、不饿死对端在途反向请求）与底层致命传输错误的全局确定性广播，同时 100% 保持现有 `connect_codex_app_server` 向后兼容。

**Non-Goals:**

- 不修改 `crates/host`、`crates/control-plane`、`crates/contract` 与 `clients/*`。
- 不在 L2 驱动层引入节点级守护进程重连策略、`Draining` 世代切换或业务层空闲卸载定时器（归属 Wave 2 `HA-02` 宿主适配层）。

## Decisions

### D1. `thread/unsubscribe` 协议 DTO 与错误映射契约

对照 `codex-cli 0.172.0` 官方 v2 Schema（`ThreadUnsubscribeParams` / `ThreadUnsubscribeResponse`）：

1. **`ThreadUnsubscribeParams`**：通过 `impl_codex_extensible_struct!` 定义（禁 `#[serde(flatten)]`），包含必填字段 `pub thread_id: String`（线名 `"threadId"`）与 `pub extra: BTreeMap<String, Box<RawValue>>`。出站请求经 `OutgoingCodexRequest` 序列化为 `{"id":<u64>,"method":"thread/unsubscribe","params":{"threadId":"..."}}`，严格省略 `"jsonrpc"` 头。
2. **`ThreadUnsubscribeStatus`**：定义 `#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]` 枚举：
   - `Unsubscribed`（`"unsubscribed"`）
   - `NotSubscribed`（`"notSubscribed"`）
   - `NotLoaded`（`"notLoaded"`）
   - `#[default] #[serde(other)] Unknown`（前向兼容未来服务端新增状态，不因未知状态字面量断连报错）
3. **`ThreadUnsubscribeResult`**：通过 `impl_codex_extensible_struct!` 定义，包含必填字段 `pub status: ThreadUnsubscribeStatus`（线名 `"status"`）与 `pub extra: BTreeMap<String, Box<RawValue>>`。
4. **`CodexAppServerConnection::thread_unsubscribe`**：以 `RpcTimeout::Bounded(self.io.request_timeout)` 调用 `"thread/unsubscribe"`；对端返回 JSON-RPC `-32601` 时经 `sanitize_codex_rpc_error_with_data` 精确返回 `DriverError::CapabilityUnsupported { capability: "thread/unsubscribe".to_owned() }`，其余错误码沿用既有风控分类与敏感信息脱敏。

### D2. 底层连接入站分发器抽离与向后兼容复用

为避免在 `connection.rs` 与 `mux.rs` 之间复制受管进程拉起、三线程管道、`4 MiB` 分帧与停机回收逻辑：

1. 在 `connection.rs` 内部定义 `pub(crate) trait CodexInboundDispatcher: Send + 'static`：
   - `fn on_notification(&mut self, notif: CodexServerNotification);`
   - `fn on_server_request(&mut self, raw_id: Box<RawValue>, id: RpcCorrelationId, method: &str, params: Option<&RawValue>);`
   - `fn on_transport_closed(&mut self, error: &DriverError);`
2. 现有 `connect_codex_app_server` 使用内部 `SingleSessionDispatcher` 实现该 Trait，其公开签名、配置字段与运行时行为保持 100% 不变。
3. 新增 `pub(crate) async fn connect_codex_app_server_with_dispatcher(...)` 以及 `CodexAppServerConnection` 内部钩子方法 `pub(crate) async fn thread_start_with_hook` / `pub(crate) async fn thread_resume_with_hook`（接收单次调用专属 `Box<dyn FnOnce(&str) + Send>`，挂载至 `RpcRouter::enqueue_rpc` 的 `OnResponseSync`），供 `mux.rs` 构建 `CodexMultiplexClient`。

### D3. 读线程零窗口原子注册、重名防护与取消回滚守卫

`CodexMultiplexClient` 内部通过 `Arc` 共享 `CodexAppServerConnection` 与 `MuxRouterCore`（支持廉价 `Clone`），并提供 `active_route_count(&self) -> usize` 与 `subscribe_active_route_count(&self) -> watch::Receiver<usize>` 供后续宿主层实现平滑排空：

1. **前置槽位准备与冲突预检**：调用 `mux.thread_start(params, route_config)` 或 `mux.thread_resume(params, route_config)` 时，预先分配单调递增 `slot_id: u64` 的 `Arc<MuxSessionSlot>`（含独立有界通知通道、独立 `PendingPermissionRegistry<RpcCorrelationId>` 与回调配置）及局部 RAII `RouteRegistrationGuard`。对于 `thread_resume`，发送 RPC 前先校验 `params.thread_id.trim()` 非空且当前未被任何活跃槽位绑定（否则立即返回 `DriverError::InvalidPayload`，不干扰既有活跃会话）。
2. **读线程 `OnResponseSync` 零窗口绑定**：当对端 `thread/start` 或 `thread/resume` 成功响应行到达 `stdout` 读线程时，`RpcRouter::complete_response` 在解析后续紧邻字节行之前同步执行该请求专属的 `OnResponseSync`：
   - 从响应 `RawValue` 提取 `thread.id`（`thread/resume` 若响应 `thread.id` 为空白则回退使用请求 `params.thread_id.trim()`）；
   - 获取短临界区 `Mutex<MuxRoutingTable>` 锁：若该 `slot` 已因异步侧取消而关闭，则跳过登记；若 `thread_to_slot` 中该 `root_thread_id` 已被另一活跃 `slot_id` 占用，则标记 `slot` 冲突失败且绝不覆盖既有活跃路由；否则原子插入 `slots.insert(slot_id, slot)`、`thread_to_slot.insert(root_id, slot_id)` 并刷新 `active_route_count`；
   - **释放路由表锁后**同步调用可选 `route_config.thread_established_observer(&root_id)`，彻底消除外部回调重入 `MuxRoutingTable` 锁的死锁可能。
3. **取消安全回滚（Cancellation Safety）**：异步侧收到响应并完成 `decode_rpc_result` 后，核验槽位已完成根线程绑定且无冲突，随即 `disarm()` `RouteRegistrationGuard` 并返回 `(Result, CodexThreadRouteHandle, mpsc::Receiver<CodexServerNotification>)`。若 RPC 超时/报错、JSON 解码失败、发生 `threadId` 冲突或调用方 `Future` 在任意时刻被 `Drop` 取消，`RouteRegistrationGuard::drop` 自动执行幂等槽位注销，确保零僵尸路由残留。

### D4. `collabAgentToolCall` 子智能体动态归属安全不变量

读线程在 `MuxDispatcher::on_notification` 中观察到 `ItemStarted` 或 `ItemCompleted` 携带 `CodexThreadItem::CollabAgentToolCall { sender_thread_id, receiver_thread_ids, .. }` 时，在调用会话观察器与推入会话通道之前，于 `MuxRoutingTable` 锁内执行四重校验：

1. **外层来源一致性**：`notif_thread_id.trim()` 非空且严格等于 `sender_thread_id.trim()`（拒绝外层通知伪造 `senderThreadId`）。
2. **父树归属存在性**：`sender_thread_id.trim()` 在 `thread_to_slot` 中已归属于某个当前活跃的 `parent_slot_id`（支持根会话及合法多级子智能体树继续派生）。
3. **禁止自指与回指根线程**：对 `receiver_thread_ids` 中每个 `child = raw.trim()`，必须非空、`child != sender` 且 `child != parent_slot.root_thread_id`。
4. **禁止跨树抢占**：查询 `thread_to_slot.get(child)`——若为 `None` 则原子绑定至 `parent_slot_id` 并记入 `parent_slot.subagent_threads`；若已绑定至同一 `parent_slot_id` 则幂等保留；若已归属其他活跃 `slot_id` 则视为跨会话树冲突/伪造并严格拒绝覆盖。

### D5. 通知舱壁隔离、反向请求分流与四路径单次响应仲裁

1. **通知分流与防跨会话队头阻塞**：
   - 按 `notif.thread_id()` 查 `thread_to_slot`；无 `threadId` 或未命中活跃槽位的通知（含刚注销会话的在途尾帧）静默丢弃，不影响其他会话。
   - 命中活跃槽位后，释放路由表锁，先同步触发该会话可选 `notification_observer(&notif)`，再以非阻塞 `try_send` 写入该会话专属有界 `mpsc::Sender`（`CodexThreadRouteConfig::default().event_channel_capacity = 1024`，最小钳位 `16`）。
   - 若单会话因消费者停滞导致有界缓冲区满（`TrySendError::Full`），读线程**绝不调用 `blocking_send` 阻塞全局管道**，亦绝不静默丢弃中间通知破坏流完整性，而是仅对该溢出槽位锁存 `DriverError::TransportClosed` 诊断并隔离注销该槽位，保证同连接其余会话与一元 RPC 零阻塞。
2. **反向请求精准路由与越权即时取消**：
   - `item/commandExecution/requestApproval` 与 `item/fileChange/requestApproval`：提取 `thread_id` 匹配活跃槽位，并通过该会话 `approval_router`（优先）或 `approval_handler` 获取回调；参数非法、未命中活跃槽位、无回调或连接级 `id` 重复时，在读线程立即向 `stdin_queue` 回写 `{"id":<raw_id>,"result":{"decision":"cancel"}}`，不进入任何会话通道且不增加任何会话挂起计数。
   - `item/tool/requestUserInput`：提取 `wire_params.thread_id` 匹配活跃槽位并获取 `user_input_router` / `user_input_handler`；参数非法、未命中或无回调时，在读线程立即回写 `{"id":<raw_id>,"result":{"answers":{}}}`，不增加任何会话挂起计数。
   - 其他未知服务端请求方法：在读线程立即回写 JSON-RPC `-32601` 错误响应。
3. **会话级独立挂起计数与四路径唯一收口状态机**：
   - 每个 `MuxSessionSlot` 独立维护自身的 `PendingPermissionRegistry<RpcCorrelationId>`，`CodexThreadRouteHandle` 暴露 `subscribe_pending_approvals(&self) -> watch::Receiver<usize>`（及同义 `subscribe_pending_interactive`）；全局 `MuxRoutingTable.in_flight_requests` 以 `RpcCorrelationId -> InFlightServerRequest { slot_id, seq, raw_id, kind, req_cancel }` 统一仲裁单次完成权：
     - **路径 ①（会话回调正常裁决）**：成功从 `in_flight_requests` 原子摘除 `(id, slot_id, seq)` 时扣减该会话挂起计数，在连接存活时将决策写回 `stdin_queue` 并向 `response_committed` 发送 `true`；
     - **路径 ②（对端 `serverRequest/resolved`）**：仅当通知 `thread_id` 归属槽位与 `in_flight_requests[request_id].slot_id` 一致时（拦截跨会话伪造 `resolved`），原子移除条目、扣减该会话挂起计数并取消 `req_cancel`（不重复写 `stdin_queue`），随后将该通知路由至归属会话；
     - **路径 ③（单会话 `unregister()` 或 `Drop`）**：幂等从路由表移除该会话根线程与全部子线程、关闭该会话通知发送端、仅摘除 `entry.slot_id == slot_id` 的在途反向请求、清零该会话挂起计数并取消其 `req_cancel`；若底层连接仍存活，向 `stdin_queue` 为被摘除的在途请求补发失败关闭取消响应（审批回 `"cancel"`、提问回空答案），避免共享守护进程内对应线程因永久等待客户端回执而阻碍后续 `thread/unsubscribe`，同时令 `response_committed` 返回 `false`；
     - **路径 ④（底层连接关闭 / 超 `4 MiB` 帧 / 非法报文致命错误 / `shutdown()`）**：`on_transport_closed` 锁存底层 `DriverError`，遍历所有活跃槽位写入各自 `transport_error`、清零全部会话挂起计数、取消所有在途反向请求并关闭全部会话 `notification_tx`，使所有活跃路由句柄立即观测到通道结束与一致的致命传输错误。

### D6. 公开接口冻结清单

在 `crates/harness-driver/src/engines/codex_app_server/{mod.rs, protocol.rs, connection.rs, mux.rs}` 及 `crates/harness-driver/src/lib.rs` 导出：

- `protocol`: `ThreadUnsubscribeParams`, `ThreadUnsubscribeStatus`, `ThreadUnsubscribeResult`
- `connection`: `CodexAppServerConnection::thread_unsubscribe`（保留既有全部公开类型与 `connect_codex_app_server`）
- `mux`: `CodexMultiplexConfig`, `CodexMultiplexClient`, `CodexThreadRouteConfig`, `CodexThreadRouteHandle`, `connect_codex_multiplex_client`

## Risks / Trade-offs

- **[单会话消费停滞拖累全局读线程] →** 为每个会话配备默认 `1024` 容量的独立有界通知通道，读线程统一使用非阻塞 `try_send`；仅当单会话积压超过上限时按失败关闭隔离熔断该会话，确保同连接其余活跃会话与一元 RPC 零队头阻塞。
- **[单会话存在未决审批时直接 `Drop` 导致对端线程悬挂] →** 在路径 ③ 单会话注销时，对成功从 `in_flight_requests` 剥离且底层连接仍存活的未决审批/提问自动补写失败关闭取消响应，既不误放行任何权限动作，又保证对端线程立即解除阻塞。
- **[读线程持锁调用外部观察器引发同线程重入死锁] →** 严格约束 `MuxRoutingTable` 锁作用域仅包裹纯内存映射表与计数器更新，`thread_established_observer`、`notification_observer`、`approval_router` 与 `user_input_router` 一律在释放路由表锁后执行。
- **[跨进程模拟桩受 `libtest` 标准输出干扰] →** 沿用 `tests/acp_driver_integration.rs` 范式，在 `crates/harness-driver/Cargo.toml` 声明 `harness = false` 的 `tests/codex_app_server_mux.rs` 目标，子进程模式首行直接进入纯净 JSONL `stdio` 循环，零外部解释器依赖且三平台行为完全确定。
