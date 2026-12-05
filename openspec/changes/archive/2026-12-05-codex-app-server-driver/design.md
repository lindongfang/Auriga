# Design

## Context

动机、用户确认的三项决策与成功判据（`SC1`..`SC6`）见 `proposal.md`。最新 `origin/main`（`188bb0bb`）已落地 PR #276（L1 `transport/{spawner,framing,router}` + L3 `harness_adapter` SPI、`DriverTrack`、`TurnIdleWatchdog`、`BlobPromptBudget`）与 PR #278（只读连接池 `ExternalReadWarmer` 与生命周期排空）。本变更承接该多协议底座，零修改 `auriga-contract` 与前端，完成 Issue #271 Phase 2A 的 `codex app-server` 原生驱动落位。

## Goals / Non-Goals

**Goals:**
- 保持 7-Crate 单向依赖铁律与零新增第三方 Cargo 依赖。
- 在 `auriga-harness-driver` 新增 `engines/codex_app_server/`，完整实现省略 `jsonrpc` 头的 JSONL 帧编解码、双阶段握手、多 `threadId` 事件/审批路由、`-32601` 精确映射与容错 `serde` 模型。
- 在 `auriga-host` 新增 `CodexAppServerBackend`、只读短 TTL 连接池、原生 `UserInput` 附件透传（`image` Data URL + 受控临时 `localImage`）以及 `DriverTrack::Auto` 双轨静态选路规则。
- 建立覆盖所有协议边界、看门狗/软取消/审批/子智能体/附件安全的确定性 Mock 集成测试及本机真实 `codex-cli` L6 探针。

**Non-Goals:**
- 不改动 `auriga-contract`、`ts-rs`、控制面 `SessionActor` 状态机外部行为或桌面前端 `clients/`。
- 不在本单解锁 `effort` 档位、`turn/steer`、`thread/fork`、`thread/revert`、`/review`、结构化 `Diff` 卡片与 `UsageUpdated` 事件流（统一留待 Phase 2B 独立变更）。
- 不接管长尾第三方 `pi` / `claude` 原生驱动。

## Decisions

### D1：L2 `codex_app_server` 引擎与线协议映射（`crates/harness-driver/src/engines/codex_app_server/`）

1. **线格式编码器（`CodexAppServerCodec`）**：
   - 实现 `transport::router::WireEnvelopeCodec`，设置 `const ALLOW_BLANK_LINES: bool = WireDialect::HeaderlessJsonRpc.allow_blank_lines();`（`true`），配合 L1 `JsonlFrameReader` 维持严格 `b'\n'` 切分与 `4 MiB` 分配前硬上限。
   - 入站 `parse_line`：先检测是否为合法 JSON 对象；若存在 `"jsonrpc"` 字段则强校验其值必须为 `"2.0"`，若省略则合法放行；随后按 `(id, method, result, error)` 组合精确分类为 `Response`、`ErrorResponse`、`ServerRequest`（保留原始 `id` JSON 字面量 `Box<RawValue>` 及规范化 `RpcCorrelationId`）或 `Notification`（无 `id` 但含 `method`）。
   - 出站序列化：请求统一构造 `{"id":<u64>,"method":"<method>","params":<params>}`（省略 `"jsonrpc"`）；`initialized` 通知严格按实测 `ClientNotification.json` 发出 `{"method":"initialized"}\n`。
2. **防御性 `serde` 与显式扩展字段保真（`protocol.rs`）**：
   - **严禁**在含 `Box<RawValue>` 的结构体上使用 `#[serde(flatten)]` 或 `#[serde(deny_unknown_fields)]`（因为 `serde_json` 仅开启 `raw_value` 而未开启 `arbitrary_precision`，`flatten` 的内部 `Content` 缓冲会破坏 `Box<RawValue>` 解析并在遇到未知扩展字段时失败或丢失超 `2^53 - 1` 大数词法）。
   - 统一采用显式 `Visitor::visit_map` + `SerializeMap`（对齐 `crates/harness-driver/src/engines/acp/protocol.rs` 模式），逐键直读 `Box<RawValue>` 存入 `extra: BTreeMap<String, Box<RawValue>>`，确保未知扩展字段与超 53 位大整数字面量词法 100% 无损保留。
   - `CodexInitializeResult` 的各信息字段统一设为 `Option<String>` + `extra` 兜底，兼容 Mock 或简化实现；联合枚举（`CodexTurnStatus`、`CodexThreadItem`、`CollabAgentStatus`、`CollabAgentTool`、`CodexServerNotification`）一律包含 `#[serde(other)] Unknown`（或携带原始 `method`/`type` 的兜底变体），确保本机升级 `codex` CLI 新增实验字段/Item 类型时不断连。
3. **错误脱敏与风控分类保真**：
   - 对端 JSON-RPC `-32601` 精确映射为 `DriverError::CapabilityUnsupported`；其余 JSON-RPC 错误先提取 `DriverError::classify_code_and_text(code, &raw_msg)` 得到的 `DriverErrorHint`，再对错误文本执行独立轻量脱敏（剥离控制字符、截断长度、替换潜在路径/引号/密钥令牌片段，仅保留安全分类摘要或安全错误码词根），确保 `DriverError::risk_hint()` 保持鉴权/限流/配额/策略分类有效且零泄漏敏感正文；`stderr` 继续仅调用 `mark_stderr_seen()` 不回显原文。
4. **协议映射矩阵（对接实测 `codex-cli 0.172.0` Schema）**：
   - `initialize { clientInfo }` -> 等待响应 -> 立即发 `initialized` 通知；
   - `thread/start { cwd }` / `thread/resume { threadId, cwd }`：通过 `OnResponseSync` 在 `stdout` 同步读线程收到 `thread.id` 的当场回调 `session_established_observer` 并置 `after_session_established = true`；
   - `thread/list { cwd, cursor }` -> 解析 `data[]`（`id`, `cwd`, `name`, `preview`, `updatedAt: i64`）与 `nextCursor`；
   - `thread/read { threadId, includeTurns: true }` -> 零流式重放直接返回 `thread.turns[].items[]`；
   - `thread/delete { threadId }` -> 若返回 JSON-RPC `-32601` 精确映射 `DriverError::CapabilityUnsupported`，由 L3 降级调 `thread/archive { threadId }`；
   - `turn/start { threadId, input }` -> 受 `RpcTimeout::Bounded(request_timeout)` 约束，立即返回 `turn { id, status }`；
   - `turn/interrupt { threadId, turnId }` -> 支持异步等待确认与通过 `stdin_queue` 非阻塞投递；
   - 反向审批 `item/commandExecution/requestApproval` 与 `item/fileChange/requestApproval`：按 `threadId` 交 `approval_router` 判定归属；未绑定来源立即直写 `{"id":<raw_id>,"result":{"decision":"cancel"}}` 且不进入 `PendingPermissionRegistry`；绑定来源纳入 `PendingPermissionRegistry` 与 `PendingPermissionGuard` 管理；收到 `serverRequest/resolved` 通知时按 `requestId` 触发 `remove_by_peer_cancel` 清理在途条目并刷新计数；其余未支持 `ServerRequest` 统一回送 JSON-RPC `-32601`。

### D2：L3 `CodexAppServerBackend`、跨轨隔离前缀与双轨静态选路（`crates/host/src/harness_adapter/`）

1. **原生会话 ID 编码与跨轨隔离**：
   - 定义 `pub const CODEX_NATIVE_SESSION_PREFIX: &str = "codex-thread:";`。
   - 从 `codex app-server` 收到的原始 `thread.id` 在对外返回给控制面（`OpenedHarnessSession.native_session_id` 与 `ExternalSessionEntry.native_session_id`）时幂等加上 `"codex-thread:"` 前缀；入参 `resume_session` / `preview_external_session` / `delete_native_session` 在经过 `spi::validate_native_session_track_isolation` 校验后，再剥离 `"codex-thread:"` 透传底层 RPC。
   - 由此确保将 Codex 原生 ID 传给 `StandardAcp` 或将 `acp:` ID 传给 `Native` 时 100% 触发 `CapabilityUnsupported` 拦截。
2. **双轨静态选路策略、可执行路径解析与向后兼容**：
   - `HarnessRegistryConfig` 在保留既有 `entries`（ACP 命令配置）的同时新增 `native_entries` 与 `track_hints`：
     - `from_lookup` 解析：
       - `AURIGA_CODEX_ACP_CMD` -> 注册到 `entries["codex"]`；
       - `AURIGA_CODEX_APP_SERVER_CMD`（默认参数 `["app-server", "--stdio"]`，可选 `AURIGA_CODEX_APP_SERVER_ARGS`）-> 注册到 `native_entries["codex"]`；
       - `AURIGA_CODEX_DRIVER`：`acp` -> `track_hints["codex"] = StandardAcp`；`native` / `app-server` -> `track_hints["codex"] = Native`；`auto` 或未设 -> 不覆写。
   - `HostHarnessAdapter` 构造（及 `HeadlessHost::start`）默认对 `"codex"` 注册 `CodexAppServerBackend`。
   - `select_backend(harness_id)` 静态选路规则（严禁运行期报错后静默切轨）：
     1. 若存在显式 `track_overrides`（`set_track`）或配置级 `track_hints`，按其决定 `StandardAcp` 或 `Native`；
     2. 否则在 `DriverTrack::Auto` 下：
        - 若存在对应 `native_backend`：当「显式注册了原生命令（`native_entries.get(harness_id).is_some()`）」**或**「未显式注册标准 ACP 命令（`entries.get(harness_id).is_none()`）且在 `LoginEnvSnapshot` `PATH` 中静态探测到 `codex` 可执行文件（或注入了自定义 `StubBackend` 测试后端）」时，静态选中 `native_backend`；
        - 若仅显式注册了标准 ACP 命令（保护 `codex_acp_interop.rs` 等通过 `register("codex", mock_acp)` 或 `AURIGA_CODEX_ACP_CMD` 注入假 ACP 的场景）或未发现 `codex` 可执行文件时，静态选中 `acp_backend`。
   - **三平台可执行路径精准解析**：`crates/platform/src/process.rs` 在 Windows 上通过 `CreateProcessW` 显式传入 `lpApplicationName` 时不检索 `PATH` 且无法拉起无扩展名或 `.cmd` 文件。因此解析 `codex`（或相对命令名）时，从 `LoginEnvSnapshot` / 环境 `PATH` 中查找并在 Windows 上按 `PATHEXT` 优先解析为 `.exe` 完整规范化路径（如 `codex.exe`），拒绝隐式 Shell 回退。
3. **只读连接池与停机排空**：
   - `CodexAppServerBackend` 内部组合按 `(canonical_workspace_path, harness_id)` + `command_generation` 索引的短 TTL 只读池（默认 `45s`，`Duration::ZERO` 禁用），与 `AcpBackend` 同步响应 `HostHarnessAdapter::with_external_read_warmer_ttl`、`cancel_read_warmer_now`、`set_command`、`evict_read_cache` 与 `shutdown()`。

### D3：活跃会话泵、子智能体委派、无损取消与四态审批映射

1. **拓扑**：1 根会话树独占 1 受管 `codex app-server` 进程组；同连接内按 `threadId` 路由根线程与子线程增量。
2. **子智能体映射（`collabAgentToolCall`）与父会话归一化对齐**：
   - `NativeThreadRoute` 登记表保存 `raw_root_id` 与对外加前缀的 `prefixed_root_id`（`codex-thread:<raw_root_id>`，与 `SessionActor.native_session_id` 一致）。
   - 收到 `collabAgentToolCall`（`item/started` 或 `item/completed`）时，**必须先校验来源归属**：`senderThreadId == raw_root_id || owns_subagent(senderThreadId)`；对于 `receiverThreadIds` 中的每个非空子线程 `child`，额外校验 `child != raw_root_id && child != senderThreadId`（严防未绑定线程越权自注册或自指/回指根线程）。
   - 构造 `SubagentDelegated.parent_session_id` 时：若 `senderThreadId == raw_root_id`，**必须**发送 `"codex-thread:<raw_root_id>"`（使 `SessionActor::handle_subagent_delegated` 精准匹配 `self.native_session_id` 并归一化为 `self.session_id`）；若为多层子智能体（`senderThreadId` 本身是已登记子线程），则发送一致的 `senderThreadId`；`subagent_session_id` 使用原始子 `threadId`，确保 `SubagentDelegated`、`Delta`、`PermissionRequested` 与 `SubagentTurnFinished` 间标识完全一致。
   - 为首次出现的子 `threadId` 在 `NativeThreadRoute` 登记 `watch::Sender<bool>` 发布栅栏，**先**发送 `SubagentDelegated` 并释放栅栏，**再**放行该子 `threadId` 增量与反向审批请求；子线程进入终态（`completed`/`interrupted`/`errored`/`shutdown`/`notFound`）时仅触发一次幂等 `SubagentTurnFinished` 而不影响根回合。
3. **条目与事件映射（复用现有 `TimelineItemKind`）**：
   - `agentMessage` / `item/agentMessage/delta` -> `TimelineItemKind::AssistantMessage`；
   - `reasoning` / `item/reasoning/*Delta` -> `TimelineItemKind::ReasoningBlock`；
   - `commandExecution` / `fileChange` / `mcpToolCall` / `dynamicToolCall` / `webSearch` / `plan` 等及对应 `*Delta` -> `TimelineItemKind::ToolCall`（严格脱敏，不把原始命令敏感参数/路径写进日志或错误）；
   - `collabAgentToolCall` -> `SubagentDelegated` / `SubagentTurnFinished`（不混入普通 `ToolCall`）。
4. **无损中断、回合失败与两阶段软取消**：
   - 泵维护当前活跃 `active_turn_id: Option<String>`；`CodexHarnessSessionHandle::cancel()` 向泵/传输投递非阻塞 `turn/interrupt { threadId, turnId }` 并刷新软取消时间戳后立即返回 `Ok(())`。
   - 收到根 `threadId` 的 `turn/completed` 时：
     - `"completed"` -> 发出 `HarnessStreamEvent::TurnFinished { stop_reason: "end_turn" }` 并保留热进程复用；
     - `"interrupted"` -> 发出 `HarnessStreamEvent::TurnFinished { stop_reason: "cancelled" }` 并保留热进程复用；
     - `"failed"` -> 转为脱敏错误 `HarnessStreamEvent::Failed { category, message }`（保留可提取的风险分类提示，严禁假阳为正常完成；若已进入错误终态可复用或按契约收敛，遵循当前设计在失败时映射为 `Failed` 以触发健康故障清理）；
     - 其余未知状态（`Unknown`）按协议安全语义视为 `"end_turn"` 或根据错误字段收口。
   - 若软取消宽限期届满仍未收敛，后台泵调用 `conn.shutdown().await` 强杀整棵进程组并发送 `HarnessStreamEvent::Failed`。

### D4：Codex `UserInput` 安全附件透传与受控临时 `localImage` 守卫（`blob_bridge.rs`）

- 复用 `AttachmentAccessGuard` + `validate_blob_id` + `tz-*`/`cm-*` 拦截 + `sniff_safe_content_type` 魔数探测；严禁任何越权读取、工作区污染或主动载荷伪装图片：
  1. **光栅图分层透传（`image/png`、`image/jpeg`、`image/gif`、`image/webp`）**：
     - 若文件大小 `<= single_inline_limit` 且 Base64 Data URL 加上现有提示词后不使**Codex `turn/start { threadId, input }` 出站帧**（独立计量方法 `validate_codex_turn_start_frame_len`，不含 `"jsonrpc"` 字段）超出 `max_outgoing_frame_bytes`，构造 `{"type":"image","url":"data:<mime>;base64,<b64>"}`；
     - 否则，在当前会话独占的受控临时目录（`std::env::temp_dir().join("auriga-codex-attachments-<boot>-<seq>")`，Unix 创建后设置 `0o700` 权限）内通过**流式 `std::io::copy`**复制（避免整图加载进内存导致 OOM），生成带会话内单调序号的新文件 `<seq>-<blob_id>.<ext>`（防止同会话两次附加同 `blob_id` 触发只读文件覆盖 `PermissionDenied`），写完立即关闭宿主写句柄并设为只读（`readonly = true`），以 `{"type":"localImage","path":"<temp_path>"}` 下发。
  2. **Windows 只读文件锁与清理顺序保证（关键时序）**：
     - 受控临时目录的守卫（`CodexAttachmentTempDir`）必须同时挂载在 `CodexSessionPump` 与 `CodexHarnessSessionHandle` 共享的 `Arc` 生命周期中，且清理动作（先遍历目录对每个条目执行 `permissions.set_readonly(false)`，再执行 `remove_dir_all`）**必须绑定在 `conn.shutdown().await` 完成（受管子进程组已经彻底终止并回收句柄）之后**，由 `CodexHarnessSessionHandle::shutdown()` 显式触发并在后台泵退出清理后（以及 `Arc` 最后一个持有者 `Drop` 时）执行。绝不在子进程仍存活且可能打开图片句柄时抢先删目录，彻底规避 Windows `PermissionDenied` / `STATUS_SHARING_VIOLATION` 残留。
  3. **文本与主动载荷拒绝**：
     - 合法 UTF-8 文本（`text/plain; charset=utf-8`）在剩余内联与 Codex `turn/start` 帧预算内转为附加 `{"type":"text","text":"..."}`（不含本机绝对磁盘路径），超限则返回 `InvalidRequest`；
     - SVG/HTML/XML 等主动文本与不支持二进制严禁转为 `image`/`localImage`，对不支持类型或超限情况明确返回 `CapabilityUnsupported` 或 `InvalidRequest`，绝不静默丢弃附件，亦不破坏活跃连接。

## Risks / Trade-offs

- **Mock 与真实 `codex app-server` 版本字段演进差异** → 采用显式 `Visitor::visit_map` 开放字段解析与 `#[serde(other)] Unknown` 兜底，并将本机 `codex-cli 0.172.0` Schema 字段逐一作为测试契约对齐；真实 L6 探针区分「进程握手/列举/建删」与「需模型凭据的回合对话」，无在线凭据时如实记录边界而不假阳性通过。
- **既有 `codex_acp_interop.rs` 与默认 `"codex"` 测试回归** → 仅在未显式配置 ACP 命令且存在原生命令或可执行文件时于 `Auto` 选定原生轨道；既有测试通过 `register("codex", mock_acp)` 仅配置了 ACP 命令，100% 保持走 `StandardAcp` 零回归。
- **Windows 临时 `localImage` 只读文件删除竞争** → 采用单调序号文件名 `<seq>-<blob_id>.<ext>`、写后即关句柄、且将 `set_readonly(false) + remove_dir_all` 绑定在受管进程组彻底 `terminate_and_wait` 之后执行，确保三平台均无残留。
