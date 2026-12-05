# Design

## Context

动机、成功判据（`SC1`..`SC6`）与探索核对结论见 `proposal.md`。当前最新 `origin/main`（`ea3fb365`）已合入 PR #270（`transcript.db` v3 与 `session_blob_refs` 引用计数）及 PR #272（基础版流式空闲看门狗、委托短路预筛及路径读盘附件透传），但仍保留了 `crates/harness-driver` 单层结构与 `crates/host/src/harness_adapter.rs` 2496 行单文件，且尚未完成：
1. 架构文档 `ADR-0023` 与 `docs/architecture/modules.md` 边界升级；
2. L1 传输管道与 L2 方言引擎解耦、L3 门面与多驱动 SPI（含 `DriverTrack`、`ShortTtlReadPool<C>` 与停机排空）拆层；
3. 四项运行期与安全闭环缺口：`TurnIdleWatchdog` 三元组超时（含 `Option<Duration>` 审批有限超时）、`observe_delegation` 的 ANSI `\u001b` 与非 ASCII 转义免疫预筛及 last-wins 借用解析、基于 `root_session_id` + `session_blob_refs` 的附件归属强校验，以及两阶段非阻塞软取消兜底。

## Goals / Non-Goals

**Goals:**
- 严格遵守 `crates/host/tests/workspace_dependency_rules.rs` 守护的 7-Crate 单向依赖铁律（不新增 Crate，`auriga-harness-driver` 仅依赖 `auriga-platform` 且零依赖 `auriga-contract`，`auriga-control-plane` 与 `auriga-transcript` 互不依赖）。
- 完成 `crates/harness-driver` 的 L1（`transport/{spawner,framing,router}`）+ L2（`engines/acp/`）+ 协议中立 `DriverError` 拆层，保留既有公开重导出与 `AcpDriverError` 兼容别名。
- 完成 `crates/host/src/harness_adapter/` 的 L3 拆层（`mod.rs`、`spi.rs`、`read_pool.rs`、`watchdog.rs`、`blob_bridge.rs`、`drivers/acp_backend.rs`），预留 #273 风控熔断/并发信号量/`Singleflight` 槽位并在 `HeadlessHost::shutdown()` Step 3 排空。
- 彻底收口上述四项运行期与安全加固缺口，100% 零退化跑通既有 `ACP-001..025`、`m2_*` 回归与新增验证用例。

**Non-Goals:**
- 不修改 `auriga-contract` 任何线上协议 DTO、前端 `clients/` 代码或新增任何第三方 Cargo 依赖。
- 不在本单实现 `codex_app_server`、`pi_rpc`、`claude_stream_json` 引擎或 `SessionPrewarm` / `agy` 具体熔断策略（仅保留结构化槽位与 SPI 契约，分别交由 #269 Batch 2、#271、#273 承接）。

## Decisions

### D1：L1 传输管道、方言编码器与读线程原子钩子（`crates/harness-driver`）

1. **错误模型泛化（`src/error.rs`）**：
   - 将原 `AcpDriverError` 重命名为 `pub enum DriverError`，保留既有全部错误变体以维持模式匹配兼容，并导出 `pub type AcpDriverError = DriverError;`。
   - 新增风控/鉴权辅助分类枚举 `pub enum DriverErrorHint { None, AuthInvalid, RateLimited, QuotaExceeded, PolicyRestricted }` 与方法 `DriverError::risk_hint(&self) -> DriverErrorHint`（通过脱敏规则与可选内部构造提示识别鉴权失效/限流/配额/策略封禁），为 #273 `HarnessCircuitBreaker` 提供协议中立消费信号。
2. **严格 `\n` 分帧与空行策略开关（`src/transport/framing.rs`）**：
   - 独立封装字节流分帧状态机：仅以 `b'\n'` 切分消息并仅剥离单个紧邻前导 `b'\r'`，**严禁**对 UTF-8 字符串按 `str::lines()` 或 Unicode 行分隔符（`U+2028` / `U+2029`）切分，防止含合法换行分隔符的 JSON 载荷被断帧；
   - 在将字节段拷贝/追加到行缓冲区之前执行 `line_buf.len() + seg.len() > MAX_FRAME_BYTES`（`4 MiB`）校验，超限立即返回 `DriverError::LineTooLarge { limit: MAX_FRAME_BYTES }` 并关闭传输；
   - 接收方言开关 `allow_blank_lines: bool`：当 `false`（标准 JSON-RPC 2.0）时将空行原样交付帧处理器，使帧解析触发 `DriverError::InvalidPayload` 断连（守住 `ACP-017`）；当 `true`（预留供原生心跳行方言使用）时静默跳过纯空白帧。
3. **泛化路由器、`WireEnvelopeCodec` 与读线程同步钩子（`src/transport/router.rs`）**：
   - 定义 `WireEnvelopeCodec` 特征与三种预置方言标识（`StandardJsonRpc2` 设 `ALLOW_BLANK_LINES = false`；预留 `HeaderlessJsonRpc` 与 `TaggedRecordJsonl` 设 `ALLOW_BLANK_LINES = true`）；
   - 定义关联键 `pub enum RpcCorrelationId { U64(u64), Str(Box<str>) }`（保持整数零堆分配同时兼容字符串 ID 方言）与超时策略 `pub enum RpcTimeout { Bounded(Duration), Unbounded }`；
   - 将 `StdinWriterQueue`、`PendingPermissionRegistry`（同 `MutexGuard` 同步更新 `watch::Receiver<usize>`）、`ReaderSyncState { pub after_session_established: bool }` 与读线程同步回调 `pub type OnResponseSync = Box<dyn FnOnce(&RawValue, &mut ReaderSyncState) + Send>;` 沉淀至 L1 `router.rs`，确保 `acp` 的 `session/new` / `session/resume` / `session/load` 在 `stdout` 同步读线程收到成功响应的当场原子绑定原生路由并翻转 `after_session_established = true`（守住 `ACP-INT-03` 与 `ACP-011`）。

### D2：L3 多驱动门面、SPI、跨轨隔离与可选只读连接池（`crates/host/src/harness_adapter`）

1. **三段式门面（`mod.rs`）**：
   - `HostHarnessAdapter` 对外保持既有公开接口不变，内部按 `① 门面统一守卫槽位（预留 #273 熔断预检、按 harness_id 并发 Semaphore 与只读 Singleflight，本单默认透传且可扩展） -> ② DriverTrack 静态选路 -> ③ HarnessDriverBackend 异步执行` 组织，并在 `HeadlessHost::shutdown()` Step 3 调用 `self.harness_adapter.shutdown().await` 排空后端资源。
2. **静态定轨与跨轨 `native_session_id` 隔离（`spi.rs`）**：
   - 定义 `DriverTrack::{Auto, StandardAcp, Native}` 与 `HarnessDriverBackend` 异步特征（覆盖 `track`、`connection_health`、`start_session`、`resume_session`、`list_external_sessions`、`preview_external_session`、`delete_native_session`、`evict_read_cache`、`shutdown`）。
   - `DriverTrack::Auto` 仅在打开/建立会话前静态选定后端，**严禁**在运行期任意一次 RPC 或回合报错时静默切换轨道重试；
   - 定义 `validate_native_session_track_isolation(track, native_session_id)` 校验辅助：当目标轨道为 `StandardAcp` 而传入带有明确原生方言保留前缀（如 `auriga-native:` / `codex-thread:` / `pi-rpc:`）的原生会话标识时（或反之），明确返回 `ContractErrorCategory::CapabilityUnsupported`，防止跨轨盲传串台。
3. **可选泛型读连接池（`read_pool.rs`）**：
   - 提供 `ShortTtlReadPool<C>`（支持最大容量、TTL 过期裁剪、`evict_by_key`、`evict_all` 与异步 `shutdown`），由后续有状态 stdio 后端按需内部组合而不强制绑定无状态后端。

### D3：独立 `TurnIdleWatchdog` 状态机与三元组超时（`watchdog.rs` & `runtime.rs`）

1. 在 `crates/host/src/harness_adapter/watchdog.rs` 实现纯计时状态机 `TurnIdleWatchdog`：
   - 接收 `turn_idle_timeout: Duration` 与 `approval_timeout: Option<Duration>`；
   - 进入 `await_turn` 与 `drain_foreground` 时先调用 `sync_pending_approvals(*pending_permissions_rx.borrow_and_update())` 完成初始在途审批计数同步（防止刚建连即紧邻并发审批时漏挂起）；
   - 对外暴露当前生效睡眠截止判断、`reset_on_activity()`（仅由调用方在归属校验通过后调用，忽略外部未绑定会话噪声）与 `sync_pending_approvals(count: usize)`：
     - `count == 0`：采用 `turn_idle_timeout` 空闲倒计时；从 `> 0` 降为 `0` 时按完整 `turn_idle_timeout` 重新起算；
     - `count > 0` 且 `approval_timeout == None`（生产默认）：挂起超时计时（`is_suspended() == true`）；
     - `count > 0` 且 `approval_timeout == Some(dur)`：在首个待决审批进入时切换按 `dur` 倒计时，超期返回审批超时错（同时守住 `ACP-017` `"approval-timeout"`）。
2. `HeadlessHostConfig` 将 `harness_suspend_timeout_during_approval: bool` 演进为 `pub harness_approval_timeout: Option<Duration>`（默认 `None`），并保留 `HostHarnessAdapter::with_suspend_timeout_during_approval(bool)` 兼容方法（`true => None`，`false => Some(self.turn_idle_timeout)`），在 `codex_acp_interop.rs` 夹具中同步配置缩时三元组。

### D4：ANSI `\u001b` 与非 ASCII 转义免疫的零分配字节预筛与 last-wins 借用解析（`drivers/acp_backend.rs`）

针对纯头部探针无法防尾部 Unicode 转义覆写键（如末尾 `"\u0073essionUpdate":"\u0073ubagent_update"`）以及 `#[derive(Deserialize)]` 遇重复键必然报 `duplicate field` 错误的问题，在 `NativeSessionRoute::observe_delegation` 采用数学完备的两阶段判定：
1. **数学完备的字节短路预筛**：JSON 中能构造出 `"subagent_update"` 或 `"subagent_delegated"` 的字符全在 ASCII 范围内（`\u005f`、`\u0061`..`\u007a` 等，均以 `\u00` 起始，且短转义 `\"`/`\\`/`\n` 等均不生成字母或下划线）。因此只需快速单遍字节检查：
   - 若既不包含 `"subagent_"`，也不包含任何除 `\u001b` / `\u001B`（ANSI ESC）之外的 `\u00` 转义序列（包括允许中文等非 ASCII `\u4e2d` 转义与大量 `\u001b` 终端颜色输出），则**无论存在多少嵌套对象或重复键，整条 JSON 均数学上绝无可能表达任何委托**，直接 `return` 零开销跳过 JSON 解析；
   - 一旦包含 `"subagent_"` 或存在任何非 ESC 的 `\u00` 转义，进入零 DOM 分配的借用词法解析器 `DelegationUpdateProbe<'a>`。
2. **手动 `Visitor` 实现 last-wins 与宽容解码**：为 `DelegationUpdateProbe<'a>` 显式实现 `serde::Deserialize` + `Visitor::visit_map`，对已知字段（`sessionUpdate`、`sessionId`、`subagentSessionId`、`childSessionId`、`parentSessionId`）采用 JSON 标准 **last-wins**（后键覆盖前键），未知字段以 `serde::de::IgnoredAny` 零分配跳过，字段值保持 `Option<&'a RawValue>` 配合宽容字符串解码（遇 `null`/数字/对象静默归 `None`）。

### D5：附件强归属校验、预算守卫与两阶段非阻塞软取消

1. **跨会话附件归属强校验（`blob_bridge.rs` + `control-plane` + `transcript`）**：
   - 在 `crates/control-plane/src/ports/harness.rs` 的 `HarnessLaunchSpec` 新增 `pub root_session_id: Option<String>`（零 `auriga-contract` 线上改动），`SessionActor` 填 `Some(self.session_id.clone())`，`app/mod.rs` 外部只读列举/预览/删除填 `None`；
   - 在 `crates/transcript/src/store.rs` 新增只读方法 `is_claimed_session_attachment(&self, root_session_id: &str, blob_id: &str) -> Result<bool, TranscriptError>`，通过只读 SQL 确认 `(root_session_id, blob_id)` 存在于 `session_blob_refs` 且 `blobs` 表满足 `storage_kind = 'attachment' AND is_ephemeral = 0 AND compression = 'none'`；
   - `HostHarnessAdapter` 通过 `with_transcript_store(Arc<TranscriptStore>)`（并在 `runtime.rs` 自动装配）注入 `AttachmentAccessGuard`，并明确 **fail-closed 错误映射边界**：当 `attachment_blob_ids` 非空时，若 `blobs_dir` **或** `transcript_store` 未装配（`None`），统一返回 `ContractErrorCategory::InternalUnavailable`；仅当存储守卫就绪后，对 `root_session_id == None`、`tz-*`/`cm-*`、非法 ID 或 `TranscriptStore::is_claimed_session_attachment` 返回 `false`（跨会话、未转正临时 Blob）一律在读取磁盘文件前拒绝并返回 `ContractErrorCategory::InvalidRequest`；
   - 为 `BlobPromptBudget` 提供按协议可配的**单请求累计总内联字节预算**（标准 ACP 默认 `2 MiB` 原始总字节）：单附件或累计内联超过预算时，若对端支持 `resourceLink` 自动降级为 `resource_link`，若不支持或整帧仍超单行安全上限则明确拒绝（`CapabilityUnsupported` / `InvalidRequest`），绝不静默丢弃或截断；同步调整 `codex_acp_interop.rs` 的 `acp_025_4a`（第二段注入临时 `TranscriptStore`、经 `claim_for_session` 转正 `small_blob_id` 并传 `root_session_id: Some(...)`）与 `verify_acp025_degrade_and_overbudget_cases`（先断言 `1_950_008 B + 1_310_043 B` 超 `2 MiB` 累计预算时第 2 个文本准确降级为 `resource_link`，再以足量降级 `resource_link`/文本校验全降级仍超 `3.75 MiB` 单帧上限返回 `InvalidRequest`）。
2. **两阶段非阻塞软取消（`drivers/acp_backend.rs`）**：
   - `AcpHarnessSessionHandle::cancel()` 发送 `session/cancel` 后立即更新 `PromptSubmission`、向泵投递非阻塞取消通知并立即返回 `Ok(())`，绝不阻塞 `SessionActor` 单邮箱循环；
   - `AcpSessionPump` 在 `await_turn` 与 `drain_foreground` 中维护软取消宽限期计时器（生产默认 `10s`，测试可配）：若宽限期内对端收口回合则清零计时器复用热连接；若宽限期届满仍未收口，后台泵异步调用 `conn.shutdown().await` 强杀受管进程组，随后向 `SessionActor` 发送 `HarnessStreamEvent::Failed { category: ContractErrorCategory::InternalUnavailable, ... }` 并退出泵循环（使 `SessionActor` 清理 `self.harness = None`，严禁发送 `TurnFinished` 留存已死亡句柄）。

## Risks / Trade-offs

- **旧单测未注入 `TranscriptStore` 时直接调用 `HostHarnessAdapter` 透传附件** → 核对所有既有 `codex_acp_interop.rs` 与 `m2_*`/`m3_*`/`m4_*` 测试均通过 `HeadlessHost`（自动装配 `transcript_store`）或先调用 `claim_for_session`；`acp_025_4a` 与 `verify_acp025_degrade_and_overbudget_cases` 按 D5.1 同步对齐以消除错码与假阳性。
- **`HeadlessHostConfig` 字段演进可能影响少量外部或测试结构体字面量初始化** → 核查全仓构造点均通过 `HeadlessHostConfig::for_paths(...)` 初始化并修改字段，提供 `with_approval_timeout` 与兼容包装方法 `with_suspend_timeout_during_approval`，将影响收敛到最小。
- **L1 读线程同步钩子迁移时遗漏唤醒边界导致 `ACP-INT-03` 竞态回归** → 原样保持 `on_response_sync` 在 `stdout` 同步读线程收到响应当场执行且先于紧邻的反向请求处理，并以全量 `codex_acp_interop` 与 `acp_driver_integration` 验证闭环。
