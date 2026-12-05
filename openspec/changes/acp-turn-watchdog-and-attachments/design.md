# Design

## Context

GitHub Issue #269 Batch 1 聚焦纯后端三项 P0 加固，不修改 `auriga-contract` 线协议、不修改前端工作台、不新增第三方依赖，并严格遵守 `workspace_dependency_rules.rs` 7-Crate 单向依赖门禁（详见 `proposal.md`）：

1. **当前超时瓶颈**：`HeadlessHostConfig.harness_request_timeout`（默认 `30s`）被同时用作 `ConnectionIo::enqueue_rpc` 的 `PendingRpc.deadline` 与 `AcpSessionPump::run_prompt` 外层 `tokio::time::timeout`（覆盖 `drain_foreground` 与 `await_turn`）。这导致：
   - ACP v1 进程（`session/prompt` 直至整轮完成才回复）在推理超过 30s 时即在驱动层直接触发 `AcpDriverError::Timeout` 并杀进程；
   - ACP v2 虽然 `session/prompt` 返回快速插入确认，但 `await_turn` / `drain_foreground` 外层固定 `30s` 硬超时导致长回合工具执行、多轮流式输出与等待人类审批期间被误杀，丢失热进程与 Prompt Cache。
2. **读线程热路径冗余**：`acp-stdout-reader` 线程收到每条 `session/update` 通知均同步触发 `NativeSessionRoute::observe_delegation`，当前无条件执行 `serde_json::from_str::<Value>(event.update.get())`，导致常规流式输出产生大量全量 JSON DOM 堆分配。
3. **附件透传断链**：`AcpHarnessSessionHandle::prompt(&self, text: &str, _attachment_blob_ids: &[String])` 当前忽略了已由控制面 `BlobLeasePort::claim_for_session` 转正的附件标识，使已上传附件无法随标准 ACP `SessionPromptParams.prompt` 下达给 Harness。

## Goals / Non-Goals

**Goals:**
- 将控制面短请求超时（默认 `30s`）与回合空闲看门狗（默认 `300s`）解耦，覆盖 ACP v1/v2 的 `await_turn` 与 `drain_foreground`，并在途待决反向权限审批（`*pending_permissions_rx.borrow() > 0`）期间挂起看门狗计时，同时 100% 守住 `ACP-016` / `ACP-017`（`"no-ack"`、`"foreign-idle"`、可配置 `"approval-timeout"`）隔离断言。
- 为 `NativeSessionRoute::observe_delegation` 引入字节级短路预筛与轻量借用字段解析，跳过绝大多数普通增量更新的 JSON DOM 分配，同时完整兼容 JSON 转义、Unicode 转义及非字符串干扰字段。
- 在不破坏 `auriga-control-plane` 零依赖 `auriga-transcript` 的前提下，在 `auriga-host` 补齐 `attachment_blob_ids` 的 `spawn_blocking` 只读加载、魔数安全嗅探、跨平台 `file://` URI 构造与按对端能力分级的标准 ACP 内容块组装。

**Non-Goals:**
- 不修改 `auriga-contract` 线协议 DTO、客户端工作台代码及 `Cargo.toml` / `Cargo.lock`。
- 不实现 Batch 2 内容（`SessionPrewarm`、外部会话只读连接池 `Short-TTL Read Warmer` 与可选 P3 Git 工作区摘要）。
- 不在本变更内把 `approval` 审批请求持久化超长等待状态迁移到跨重启恢复（受管子进程退出后审批随回合收口属于既有架构边界）。

## Decisions

### D1：驱动层 RPC 超时拆分、出站行防爆与待决审批观察通道（`auriga-harness-driver`）

修改 `crates/harness-driver/src/protocol.rs` 与 `crates/harness-driver/src/connection.rs`：

1. **可选截止 `PendingRpc` 与出站单行防爆**：
   - 将 `PendingRpc.deadline` 改为 `Option<tokio::time::Instant>`；`PendingRpc::wait` 在 `Some(deadline)` 时使用 `tokio::time::timeout_at(deadline, &mut self.rx)`，在 `None` 时直接 `(&mut self.rx).await`（仍受连接关闭 / `Drop` 清理待决槽位与 `TransportClosed` 保障）。
   - `ConnectionIo` 新增 `enqueue_rpc_with_timeout(..., timeout: Option<Duration>, ...)`，并在序列化 `bytes` 后立即检查 `if bytes.len() > MAX_ACP_LINE_BYTES { return Err(AcpDriverError::LineTooLarge { limit: MAX_ACP_LINE_BYTES }); }`（避免超限出站请求发出并污染管道）；既有 `enqueue_rpc` 委托给 `enqueue_rpc_with_timeout(..., Some(self.request_timeout), ...)`。
   - `AcpConnection` 新增 `submit_prompt_with_timeout(&self, params: &SessionPromptParams, timeout: Option<Duration>)`（保留原 `submit_prompt` 签名向后兼容）：
     - `submit_prompt` 按协商代际分配超时：`AcpProtocolGeneration::V2` 使用 `Some(self.io.request_timeout)`（严格保留插入确认短超时以守住 `ACP-017` `"no-ack"`）；`AcpProtocolGeneration::V1` 使用 `None`（解除固定 30s 截止限制，由上层 `AcpSessionPump` 流式看门狗与 `conn.shutdown()` 托管）。
     - `AcpConnection::session_prompt`（无上层看门狗的驱动便捷方法）显式调用 `self.submit_prompt_with_timeout(params, Some(self.io.request_timeout))?.await`，保证单独直调 `session_prompt` 的集成测试与调用方绝不无限挂死。

2. **同锁同步的在途待决权限审批计数 `watch::Receiver<usize>`**：
   - `Transport` / `StdoutReaderContext` 中的待决审批集合由 `PendingPermissions` 封装，新增 `pending_permissions_tx: watch::Sender<usize>`（初始 `0`），对外在 `AcpConnection` 提供 `pub fn subscribe_pending_permissions(&self) -> watch::Receiver<usize>`。
   - 所有对 `pending_permissions` 映射表的写入（`handle_permission_request` 插入新 ID、`$/cancel_request` 移除、异步回调完成后移除、**回调任务异常取消/panic 时的轻量 `Drop` 清理守卫**、`fail_pending` / `Drop` / `shutdown` 清空）均**在持有同一把 `Mutex` 锁的临界区内**计算最新 `pending.len()` 并调用 `pending_permissions_tx.send_replace(count)`，杜绝多线程并发释放/插入时的计数覆盖乱序或任务异常残留计数。
   - 未绑定来源或被 `permission_router` 拒绝（返回 `None`）的非法权限请求直接回复 `cancelled`、绝不插入 `pending_permissions`，因此计数不变、不会挂起上层看门狗。
   - 在 `crates/harness-driver/src/lib.rs` 同步重导出 `AcpPromptCapabilities` 以符合该 crate 公开类型导出惯例。

3. **从 `InitializeResult` 解析协商提示能力 `AcpPromptCapabilities`**：
   - 在 `crates/harness-driver/src/protocol.rs` 定义只读摘要结构：
     ```rust
     #[derive(Clone, Copy, Debug, Eq, PartialEq)]
     pub struct AcpPromptCapabilities {
         pub image: bool,
         pub embedded_context: bool,
         pub resource_link: bool,
     }
     ```
   - 默认策略（应对旧适配器或省略 `promptCapabilities` 的情况）：`image = false`、`embedded_context = false`、`resource_link = true`（符合标准 ACP 资源链接基础支持基线，兼容现有 `mock_acp_harness` 不声明 `promptCapabilities` 的场景，同时当对端显式声明 `"promptCapabilities": { "resourceLink": false }` 时关闭 `resource_link`）。
   - 解析顺序（对齐 `SessionCapabilities::from_initialize` 的兼容逻辑）：优先取 `result.agent_capabilities`，若为 `None` 回退 `result.extra.get("agentCapabilities")`；读取对象中的 `promptCapabilities`（若缺失或非对象则取默认基线），分别读取布尔字段 `image`、`embeddedContext`、`resourceLink`（仅当显式为布尔值时覆写默认值）。
   - 在 `AcpConnection` 暴露 `pub fn prompt_capabilities(&self) -> AcpPromptCapabilities`。

### D2：宿主回合流式看门狗与全协议审批免计时状态机（`auriga-host`）

修改 `crates/host/src/runtime.rs` 与 `crates/host/src/harness_adapter.rs`：

1. **配置字段与最小下限防御**：
   - `HeadlessHostConfig` 新增两项公开配置：
     - `pub harness_turn_idle_timeout: Duration`（默认 `Duration::from_secs(300)`；若调用方误设零值，装配时钳制至最小正数 `Duration::from_millis(1)` 避免立即假超时）
     - `pub harness_suspend_timeout_during_approval: bool`（默认 `true`）
   - `HostHarnessAdapter` 保持原有构造函数签名 100% 兼容，同时新增内部状态与链式构建方法（如 `with_turn_idle_timeout(mut self, timeout: Duration)`、`with_suspend_timeout_during_approval(mut self, enabled: bool)`、`with_blobs_dir(mut self, blobs_dir: PathBuf)`），并在 `runtime.rs::build_harness_and_env` 注入。

2. **看门狗计时与挂起状态机（覆盖 `await_turn` 与 `drain_foreground`）**：
   - `AcpSessionPump` 持有：
     - `turn_idle_timeout: Duration`
     - `suspend_timeout_during_approval: bool`
     - `pending_permissions_rx: watch::Receiver<usize>`
   - 定义挂起判定函数（唯一依据为合法在途 `session/request_permission` 数量，不依赖 `state_update: "requires_action"`，避免审批完成后对端不发 `"running"` 或仅发 `requires_action` 无实际权限请求时永久锁死看门狗）：
     ```rust
     fn is_approval_suspended(&self) -> bool {
         self.suspend_timeout_during_approval && *self.pending_permissions_rx.borrow() > 0
     }
     ```
   - 在 `AcpSessionPump::run_prompt` 中**移除**原有的外层 `tokio::time::timeout(self.request_timeout, self.drain_foreground(...))` 与 `tokio::time::timeout(self.request_timeout, self.await_turn(...))`；改为由 `drain_foreground` 与 `await_turn` 各自内部维护可重置的 `idle_sleep = tokio::time::sleep(self.turn_idle_timeout)`（使用 `tokio::pin!(idle_sleep)` 与 `idle_sleep.as_mut().reset(Instant::now() + self.turn_idle_timeout)`）及 `let mut watch_open = true;`。
   - **归属更新判定与 `map_update` 解耦**：重构 `map_update`（或拆分内部 `map_update_with_ownership`）显式返回 `MappedUpdate { owned: bool, events: MappedEvents }`——当事件来源既非根会话 `self.route.id`、也非已登记授权子会话（即未绑定来源噪声如 `"foreign-idle"`）时返回 `owned: false`；只要通过归属校验并被本地正常处理（包括返回 `events: [None, None]` 的合法根 `state_update`、`user_message_chunk`、无文本 `tool_call_update`、状态未变的 `subagent_update`），均返回 `owned: true`。
   - **受控 `tokio::select! { biased; ... }` 分支与并发防竞态**：
     1. 优先处理 `update_rx.recv()`：调用 `observe` / `map_update` 校验归属，仅当 `owned == true` 时视为有效进展并重置 `idle_sleep`（未绑定来源 `"foreign-idle"` 绝不重置）；
     2. 其次处理 `changed = self.pending_permissions_rx.changed(), if self.suspend_timeout_during_approval && watch_open`: 若通道关闭（`Err(_)`）置 `watch_open = false` 防止空转；若 `Ok(())` 且 `!self.is_approval_suspended()`（待决审批从 `> 0` 归零），立即重置 `idle_sleep` 为完整 `Instant::now() + self.turn_idle_timeout`；
     3. 再次处理 `result = &mut response, if waiting_response`（仅 `await_turn`）：v2 收到 `PromptAccepted` 后重置 `idle_sleep`；等待 v2 `response` 本身仍受 `connection.rs` `request_timeout`（30s）保护，保证 `no-ack` 在 `30s` 内收口；
     4. 最后才是超时分支 `() = &mut idle_sleep, if !self.is_approval_suspended() =>`：进入分支体首行先二次复核 `if self.is_approval_suspended() { continue; }`（消除守卫求值至通道并发变更之间的窗口竞态），确认未挂起后返回 `Err(AcpDriverError::Timeout { operation: "ACP 回合空闲超时" })`（含 `"超时"` 关键字，按原路径销毁连接回收进程）。
   - **兼容量化配置与既有测试兼容**：
     - `crates/host/tests/codex_acp_interop.rs` 中的测试夹具 `Fixture::open` 在配置 `harness_request_timeout = request_timeout` 时同步设置 `harness_turn_idle_timeout = request_timeout`；另为 `Fixture` 补充显式构造函数 `open_with_approval_suspension(..., false)` 供 `"approval-timeout"` 分支使用，确保现有 `ACP-016` / `ACP-017` 全套回归断言语义与执行耗时不变。

### D3：`observe_delegation` 字节级短路预筛与轻量借用反序列化（`auriga-host`）

修改 `crates/host/src/harness_adapter.rs` 中 `NativeSessionRoute::observe_delegation`：

1. **字节级快速短路**：
   ```rust
   let raw = event.update.get();
   if !raw.contains("subagent_") && !raw.contains("\\u") {
       return;
   }
   ```
   - 正常文本增量、工具调用块、`state_update`、`user_message_chunk` 99%+ 情况下直接 `O(n)` 字节扫描返回，零堆分配。
   - 同时保留 `!raw.contains("\\u")` 放行条件，保证即使极端对端以 `"sessionUpdate": "\u0073ubagent_delegated"` Unicode 转义发送委派时也不会漏检。

2. **轻量零 DOM 借用反序列化与边界保真**：
   - 定义仅提取 5 个字段的借用结构体（其余未知键由 `serde` 自动跳过且不构建 `Value` 树）：
     ```rust
     #[derive(Deserialize)]
     struct DelegationUpdateProbe<'a> {
         #[serde(borrow, rename = "sessionUpdate")]
         session_update: Option<&'a RawValue>,
         #[serde(borrow, rename = "sessionId")]
         session_id: Option<&'a RawValue>,
         #[serde(borrow, rename = "subagentSessionId")]
         subagent_session_id: Option<&'a RawValue>,
         #[serde(borrow, rename = "childSessionId")]
         child_session_id: Option<&'a RawValue>,
         #[serde(borrow, rename = "parentSessionId")]
         parent_session_id: Option<&'a RawValue>,
     }
     ```
   - 为什么字段用 `Option<&'a RawValue>` 配合解码辅助函数 `decode_non_empty_trimmed_str(Option<&'a RawValue>) -> Option<Cow<'a, str>>`（内部执行 `serde_json::from_str::<Cow<'a, str>>(raw.get()).ok()` 再 `trim`）：
     - 若直接使用 `Option<Cow<'a, str>>`，当某些非标消息出现 `"sessionId": 123`、`null` 或对象时会导致整条结构体反序列化失败并连带丢弃同帧的 `subagentSessionId` / `parentSessionId`（而原 `Value` 解析容忍任意非字符串字段并返回 `None`）；
     - 使用 `Option<&'a RawValue>` + 按字段 `serde_json::from_str::<Cow<'a, str>>` 既能 100% 避免任何 `serde_json::Value` 树分配、无转义字符串零拷贝、含转义/Unicode 转义字符串正确解码，又在混合非字符串/`null`/数字字段时与既有 `Value` 行为 100% 等价。

### D4：已转正附件块（`attachment_blob_ids`）下行只读加载与分级透传（`auriga-host`）

修改 `crates/host/src/harness_adapter.rs` 与 `crates/host/src/runtime.rs`：

1. **装配与依赖边界**：
   - `auriga-control-plane` 保持零 `auriga-transcript` 依赖；`auriga-host::runtime::build_harness_and_env` 将 `config.paths.blobs_dir` 注入 `HostHarnessAdapter`。
   - `AcpHarnessSessionHandle` 持有 `blobs_dir: Option<PathBuf>` 与 `prompt_capabilities: AcpPromptCapabilities`。

2. **非阻塞组装与错误边界（不伤及活跃会话连接）**：
   - `AcpHarnessSessionHandle::prompt(&self, text: &str, attachment_blob_ids: &[String])` 在 `self.prompt_tx.send(...)` **之前**完成内容块组装：
     - `attachment_blob_ids` 为空时零磁盘 I/O，直接构造单条 `{ "type": "text", "text": text }`；
     - `attachment_blob_ids` 非空时：若 `self.blobs_dir` 为 `None` 返回 `Err(ContractErrorCategory::InternalUnavailable)`；否则进入 `tokio::task::spawn_blocking` 只读加载并构造 `Vec<Box<RawValue>>`；
     - 组装失败直接向 `SessionActor` 返回 `Err(ContractErrorCategory::CapabilityUnsupported | InvalidRequest | InternalUnavailable)`，由 `SessionActor` 复位 `active_run_id = None`（已在 `session_hub.rs:989-992` 实现），**绝不向 `prompt_tx` 发送、绝不销毁健康 ACP 连接**；
     - `PromptRequest` 改为 `(Vec<Box<RawValue>>, oneshot::Sender<Result<(), ContractErrorCategory>>)`，`AcpSessionPump::run_prompt` 直接将 `Vec<Box<RawValue>>` 填入 `SessionPromptParams.prompt`。

3. **安全校验、字节预算与分级编码规则（在 `spawn_blocking` 内执行）**：
   - **预算常量**：
     - `MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024`（`2 MiB`）
     - `MAX_OUTGOING_PROMPT_FRAME_BYTES: usize = MAX_ACP_LINE_BYTES - 256 * 1024`（`3.75 MiB`，为外层 JSON-RPC 信封及 `sessionId`/转义留足安全裕度）
     - 预估空提示词文本块 + 信封基础开销后，逐附件追踪累计 `blocks_json_bytes`（并在全部组装完毕后对 `SessionPromptParams` 序列化检验真实总帧长 `<= MAX_OUTGOING_PROMPT_FRAME_BYTES`，超限统一返回 `InvalidRequest`）。
   - **单附件校验与只读读取**：
     1. 校验 `blob_id`：调用 `auriga_transcript::validate_blob_id(blob_id)` 失败或 `blob_id.starts_with("tz-")` 时返回 `InvalidRequest`（内部压缩存储帧绝不允许作为外部附件下发；`cm-*` 如被内部引用则兼容合法寻址，同时拒绝路径穿越与非法字符）；通过 `auriga_transcript::blob_file_path(&blobs_dir, blob_id)` 计算物理路径。
     2. 通过 `auriga_platform::open_readonly_share_delete(&path)` 打开文件（`NotFound` → `InvalidRequest`，其他 I/O → `InternalUnavailable`）；`attachment_blob_ids` 非空但未注入 `blobs_dir`（`None`）时返回 `InternalUnavailable`。
     3. 获取文件长度 `len` 并通过 `sniff_safe_content_type` 读取前至多 `4096` 字节（`len == 0` 时统一视为 `"application/octet-stream"`，防止 0 字节文件误触内联分支）。在进入任何全文件内联读取之前，必须先 `file.seek(SeekFrom::Start(0))` 复位文件游标并通过 `file.take(MAX_INLINE_ATTACHMENT_BYTES + 1)` 限长读取（超出 `2 MiB` 立即中止全量内联并回落分支判断），避免游标停留在 4 KiB 或无界读入大文件。
     4. **分层决策矩阵**（对每条附件计算对应块）：
        - **分支 A（光栅图像：`image/png` | `image/jpeg` | `image/gif` | `image/webp`）**：
          - 仅当 `caps.image && len <= MAX_INLINE_ATTACHMENT_BYTES`，且预估 Base64 编码后整块加入不超过 `MAX_OUTGOING_PROMPT_FRAME_BYTES` 剩余预算时：按 `seek(0)` + `take(MAX_INLINE_ATTACHMENT_BYTES + 1)` 读取完整字节并用 `base64::engine::general_purpose::STANDARD.encode(&bytes)` 构造 `{"type":"image","data":...,"mimeType":mime}`；
          - 否则若 `caps.resource_link`：降级构造 `resource_link` 块；
          - 否则返回 `ContractErrorCategory::CapabilityUnsupported`。
        - **分支 B（文本嗅探：`text/plain; charset=utf-8`）**：
          - 仅当 `caps.embedded_context && len <= MAX_INLINE_ATTACHMENT_BYTES`，且预估整块 JSON 加入不超过剩余帧预算时：按 `seek(0)` + `take(MAX_INLINE_ATTACHMENT_BYTES + 1)` 读取完整字节并通过 `std::str::from_utf8(&bytes)` 校验整文件合法 UTF-8；
            - 若整文件确为合法 UTF-8 且实际序列化块不超剩余帧预算 → 构造 `{"type":"resource","resource":{"uri":uri,"mimeType":"text/plain; charset=utf-8","text":utf8_text}}`；
            - 若超过 4 KiB 探测前缀后出现非法 UTF-8 字节（实为二进制文件） → 将 `mime` 修正为 `"application/octet-stream"` 并回落至下述分支 C；
            - 若超内联预算但仍属于合法文本/受预算挤压 → 回落 `resource_link`（若不支持则 `CapabilityUnsupported`）。
          - 否则若 `caps.resource_link`：构造 `resource_link` 块；
          - 否则返回 `ContractErrorCategory::CapabilityUnsupported`。
        - **分支 C（其他二进制，如 `application/octet-stream` 或拒绝作为图像/HTML 的主动载荷）**：
          - 仅当 `caps.resource_link` → 构造 `resource_link` 块；
          - 否则返回 `ContractErrorCategory::CapabilityUnsupported`。
     5. **`resource_link` 规范格式与跨平台 `file://` URI**：
        - 结构：`{"type":"resource_link","uri":uri,"name":blob_id,"mimeType":mime,"size":len}`。
        - URI 编码器 `path_to_file_uri(path: &Path) -> Result<String, ContractErrorCategory>`：
          - 先 `std::fs::canonicalize(path)`；若 `canonicalize` 失败且 `path.is_relative()`，则与 `std::env::current_dir()` 拼接为绝对路径，否则保留原绝对路径；
          - 基于 `Path::components()` 结构化拆分（不依赖脆弱的字符串前缀正则）：
            - `Component::Prefix`：若是 `Prefix::Disk(drive)` 或 `Prefix::VerbatimDisk(drive)`，写入 `file:///` + 大写 ASCII 盘符与保留冒号（如 `C:`）；若是 `Prefix::UNC(server, share)` 或 `Prefix::VerbatimUNC(server, share)`，分别对 `server`、`share` 执行百分号编码并写入 `file://<pct_server>/<pct_share>`；
            - `Component::RootDir`（Unix 根路径前缀或盘符后根目录）：确保路径根 `/`；
            - `Component::Normal(seg)`：对各路径段按 RFC 3986 非保留集（`A-Z a-z 0-9 - . _ ~`）执行 UTF-8 字节级大写 `%XX` 百分号编码（Unix 路径段中的普通冒号 `:` 一律编码为 `%3A`，仅 Windows 盘符后保留 `:`），并以 `/` 拼接。
     6. **最终出站前总帧长守门**：将文本块与全部附件块序列化为 `SessionPromptParams` 验证总字节 `<= MAX_OUTGOING_PROMPT_FRAME_BYTES`，否则返回 `InvalidRequest`；绝不静默丢弃或截断任何已提交附件，且任何错误消息严禁泄漏附件正文或文件路径。

## Risks / Trade-offs

- **风险 1：v1 `submit_prompt` 取消 30s 驱动硬超时后，单独直接调用 `AcpConnection::session_prompt` 的低层代码可能无限等待** → 保留 `AcpConnection::session_prompt` 显式传入 `Some(self.io.request_timeout)`，仅让宿主 `AcpSessionPump` 通过 `submit_prompt` 接入流式看门狗托管，兼顾低层调用安全性与宿主长回合能力。
- **风险 2：既有 M1–M4 `mock_acp_harness` 测试未在 `initialize` 响应中声明 `promptCapabilities`** → `AcpPromptCapabilities` 对缺失字段按 ACP 基线默认 `resource_link = true`（`image = false, embedded_context = false`），从而在不改旧测试的前提下让已存的带有 `attachment_blob_ids` 的既有集成测试（`m2_collab_approvals`、`m2_lifecycle_external_backup`、`m3_desktop_shell`、`m4_remote_gateway_and_tls`）继续保持全绿并真实收到 `resource_link` 块！若已有测试断言旧空行为或文件需存在，须在实施前复核既有测试已真实暂存并转正了对应的 `Blob`（已确认以上 4 处测试均先行调用了 `stage_ephemeral_blob` 写入真实字节）。
- **风险 3：`PendingPermissions` 在多线程异步释放与读线程接收之间的 `watch` 计数覆盖竞争** → 强制所有 `pending_permissions` 增删清空操作与 `pending_permissions_tx.send_replace(map.len())` 处于同一个 `MutexGuard` 作用域内，保证任意时刻订阅端观察到的值严格单调一致且绝不会将脏旧计数覆写回 `watch` 通道。
- **风险 4：大附件或并发上传导致在 `AcpSessionPump` 串行阻塞** → 附件 `spawn_blocking` 读取与 Base64 编码完全在 `AcpHarnessSessionHandle::prompt` 发送到 `prompt_tx` 之前并发执行，不阻塞泵消费后台 `session/update` 或转发权限审批请求。
