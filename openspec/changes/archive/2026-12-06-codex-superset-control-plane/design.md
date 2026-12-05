# Design: Issue #271 Phase 2B-1 超集控制面、存储与 Codex 原生高阶能力

## Context

Phase 2A 已在现有 `HarnessPort` 边界下完成 `codex app-server` 原生协议接入，但当前协议、控制面状态机、展示快照库与后端驱动仅覆盖标准会话启停/读写/审批/子智能体主干。本设计在不重构桌面工作台 UI（延后至 Phase 2B-2）的前提下，围绕五个维度打通后端超集能力全链路：
1. 强类型能力协商与五组原生超集控制指令（`effort` / `steer` / `fork` / `revert` / `review`）；
2. 受控只读 Diff Blob 旁路与 `transcript.db` v5 原子换代回退持久化；
3. 唯一根 `SessionActor` 串行定序、`TurnStarted` 原生轮次锚点跟踪与在线订阅同步；
4. `codex_app_server` 原生超集 RPC 与遥测事件无损翻译、诚实声明与禁止静默丢弃；
5. 标准化的 `DriverTrack` + `HarnessDriverBackend` + `HarnessCapabilities` 接入范式。

## Goals / Non-Goals

- **Goals**：
  - 全链路贯通 `auriga-contract` -> `@auriga/contract-client` -> `auriga-control-plane` -> `auriga-transcript` -> `auriga-harness-driver` -> `auriga-host`。
  - 锚定本机实测 `codex-cli 0.172.0` 导出的官方 JSON Schema，保留前向容错与全链路脱敏。
  - 严格保持 7-Crate 工作区单向依赖、控制面四层单向约束与 `LocalOwner`/`AccessScope::RemoteClient` 写授权边界。
- **Non-Goals**：
  - 不修改 `clients/apps/desktop-workbench` 的布局或新增交互 UI / 右侧 Diff 与 Usage 面板（仅保证 `npm --prefix clients run check` 编译兼容全绿）；
  - 不接入未声明在 Issue #271 Phase 2B-1 范围内的服务端特性（如实时语音、账单充值等）；
  - 不改动 `auriga-platform` 与 `auriga-remote-gateway`。

## Decisions

### D1：共享契约演进与跨端 TypeScript 同步（`auriga-contract`）

1. **能力协商结构 `HarnessCapabilities`**：
   ```rust
   pub enum DriverTrackWire {
       Auto,
       StandardAcp,
       Native,
       #[serde(other)]
       Unknown,
   }

   pub struct HarnessCapabilities {
       #[serde(default)]
       pub driver_track: DriverTrackWire,
       #[serde(default)]
       pub supports_effort: bool,
       #[serde(default)]
       pub supported_efforts: Vec<String>,
       #[serde(default)]
       pub supports_steer: bool,
       #[serde(default)]
       pub supports_fork: bool,
       #[serde(default)]
       pub supports_revert: bool,
       #[serde(default)]
       pub supports_review: bool,
       #[serde(default)]
       pub supports_structured_diff: bool,
       #[serde(default)]
       pub supports_usage_telemetry: bool,
   }
   ```
   - 通过 `#[serde(default)]` 挂接至 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 与 `SessionCreatedResult`；旧版缺少 `capabilities` 的 JSON 样本自动回填保守默认值（`driver_track: Unknown`、全 `false`、空列表）。
2. **五组会话超集指令与响应**：
   - `SessionPromptParams` 与 `ExternalSessionPromptParams` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub effort: Option<String>`。
   - 新增 `CommandPayload` 变体（`snake_case` `action`）：
     - `SessionSteer(SessionSteerParams { session_id, text, attachment_blob_ids })` -> `CommandResponse::SessionSteered(SessionSteeredResult { session_id, run_id, turn_id })`；注意 `expectedTurnId` 由唯一根 `SessionActor` 权威持有的活跃原生 `turn_id` 填充，客户端不得自报伪造。
     - `SessionFork(SessionForkParams { session_id })` -> `CommandResponse::SessionForked(SessionForkedResult { source_session_id, forked_session_id, generation })`。
     - `SessionRevert(SessionRevertParams { session_id, before_turn_index: u32 })` -> `CommandResponse::SessionReverted(SessionRevertedResult { session_id, generation, reverted_to_turn_index, filesystem_unchanged })`（本语义恒为 `filesystem_unchanged: true`）。
     - `SessionReview(SessionReviewParams { session_id, target: ReviewTargetWire })` -> `CommandResponse::SessionReviewStarted(SessionReviewStartedResult { session_id, run_id, generation })`；其中 `ReviewTargetWire` 按 `#[serde(tag = "type", rename_all = "camelCase")]` 对齐 Codex 四类目标：`UncommittedChanges`、`BaseBranch { branch }`、`Commit { sha, title }`、`Custom { instructions }`。
3. **结构化 Diff 与 Token 缓存遥测时间线模型**：
   - `TimelineItemKind` 新增 `FileDiff` 与 `TurnUsage`（序列化为 `"file_diff"`、`"turn_usage"`，并继续保留 `#[serde(other)] Unknown`）。
   - 定义 `FileDiffChangeKind`（`Add` / `Delete` / `Update` / `#[serde(other)] Unknown`）、`FileDiffEntry { path, kind, move_path, byte_len, preview, truncated, diff_blob_id }`、`FileDiffPayload { item_id, files, total_raw_bytes }`。
   - 定义 `TokenUsageBreakdownWire { input_tokens, cached_input_tokens, cache_write_input_tokens, output_tokens, reasoning_output_tokens, total_tokens }`（契约层统一采用 `u64`，上游 `i64` 负值在解析适配层钳位至 `0`）与 `TurnUsagePayload { last: TokenUsageBreakdownWire, total: TokenUsageBreakdownWire, model_context_window: Option<u64> }`。
   - 在 `TimelineDelta` 与 `TimelineHistoryItem` 上以 `#[serde(default, skip_serializing_if = "Option::is_none")]` 新增 `file_diff: Option<FileDiffPayload>` 与 `turn_usage: Option<TurnUsagePayload>`。
4. **前端类型与零 UI 改动兼容策略**：
   - 重新生成 `clients/packages/contract-client/src/generated/contract.ts`，同步更新 `clients/packages/contract-client/src/index.ts`（`CommandPayload` / `CommandResponse` 映射）与 `clients/tests/contract-types.test.ts`；
   - 在不改动桌面工作台视觉组件的前提下，对 `clients/apps/desktop-workbench` 中因新增结构字段必须满足编译的构造点（如 `mock-transport.ts` 中的默认 `capabilities`）做最小化兼容补全。

### D2：Codex v2 原生超集协议映射与防误降级边界（`auriga-harness-driver`）

锚定 `codex-cli 0.172.0` `codex app-server generate-json-schema` 导出结果：
1. **请求与参数精确对齐**：
   - `turn/start`：设置可选 `effort: Option<String>`（`skip_serializing_if = "Option::is_none"`）；服务端支持模型枚举时原样校验并返回。
   - `turn/steer`：`TurnSteerParams { thread_id, expected_turn_id, input, client_user_message_id: None }` -> `TurnSteerResponse { turn_id }`；`CodexHarnessSessionHandle::steer` 必须**绕开阻塞执行回合的 `self.prompts` 通道**，直接通过线程安全的 `Arc<CodexAppServerConnection>`（`RpcRouter`）并发发送 `turn/steer`，其错误仅返回给 `steer` 调用方而不流入 `CodexSessionPump` 失败退出路径。**脱敏白名单透传与错误细分**：针对 `IncomingCodexMessage::ErrorResponse { id, error }`（`connection.rs`），必须同步检查 `error.data`（实机 `CodexErrorInfo` 如 `{"activeTurnNotSteerable": ...}`）与 `error.message` 做**纯白名单静态识别**并传递至 `sanitize_codex_rpc_error`（必要时扩展 `crates/harness-driver/src/{error.rs,transport/router.rs}` 的 `DriverErrorHint` / 错误白名单分支），仅保留归一化静态拒绝标签（如 `activeTurnNotSteerable`）及规范 JSON-RPC 错误码（`-32601`、`-32600`、`-32602`），严禁透传原始自由文本、路径或正文哨兵；上层 `map_codex_driver_error` 由此精准细分 `DriverError::JsonRpcError`：`-32601` -> `CapabilityUnsupported`，`activeTurnNotSteerable` / `-32600` / `-32602` -> `InvalidRequest`（绝不把非 `-32600`/`-32602` 错误码如 `-32000` 携带 `activeTurnNotSteerable` 的业务拒收错判为 `InternalUnavailable`），且不对活跃回合流产生任何破坏。
   - `thread/fork`：`ThreadForkParams { thread_id, cwd, .. }` -> `ThreadForkResponse { thread, .. }`，提取新 `thread.id`。
   - `thread/revert`：`ThreadRevertParams { thread_id, before_turn_id }` -> `ThreadRevertResponse { thread, .. }`；**硬约束**：当服务端返回 `-32601`（不支持 `thread/revert`）时，明确映射为 `DriverError::CapabilityUnsupported`，**严禁**私自回退或拼装参数语义完全不同的旧方法 `thread/rollback`。
   - `review/start`：`ReviewStartParams { thread_id, target, delivery: Some("inline") }` -> `ReviewStartResponse { review_thread_id, turn }`。
2. **响应与实时通知增量解析**：
   - `TurnStartResponse` / `ReviewStartResponse` / `turn/started` 通知均同步上报原生 `turn.id`，确保首帧或回调时刻即可绑定 `active_native_turn_id` 并记录本轮锚点。
   - 防御性解析通知并明确独立锚点协调规则：
     - `item/fileChange/patchUpdated` -> `{ threadId, turnId, itemId, changes: Vec<{ path, kind, diff }> }`：完整解析 `PatchChangeKind`（其中 `update` 变体的搬移路径字段显式使用 `#[serde(rename = "move_path")]`，未知变体兜底 `Unknown`），固定使用 `item_id` 与稳定条目键 `t{turn_index}:diff:{item_id}`（`DeltaMergeMode::Replace`）逐条原位刷新文件补丁；
     - `turn/diff/updated` -> `{ threadId, turnId, diff }`（实机 Schema 无 `itemId` 与单文件数组）：统一映射为单条聚合 `RawFileDiffItem`（`path = ""`、`kind = FileDiffChangeKind::Update`、`move_path = None`），固定使用独立聚合锚点 `item_id = "turn-diff"` 与条目键 `t{turn_index}:turn-diff`（`DeltaMergeMode::Replace`）；两类通知各自拥有互斥条目键前缀，独立演进、互不覆盖且零丢帧；
     - `thread/tokenUsage/updated` -> `{ threadId, turnId, tokenUsage: { last, total, modelContextWindow } }`：`TokenUsageBreakdown` 解析层必须对 `cacheWriteInputTokens` 标注 `#[serde(default)]`（实机 Schema 不在 `required` 列表且默认 `0`），对 `i64` 负值钳位至 `0` 转 `u64`；
     - `thread/reverted` -> 安全吸纳或观测通知，不触发未识别崩溃。
   - 全链路安全红线：上述结构中的补丁正文 `diff`、文件路径 `path` 与 `review` 自定义提示词 `instructions` 严禁写入 `tracing`、`Display`/`Debug` 错误字符串或诊断摘要。
3. **诚实能力声明、诊断配置联动与零静默丢弃（`HostHarnessAdapter` + 后端）**：
   - `AcpBackend::capabilities()` 返回 `DriverTrackWire::StandardAcp`、全 `false`；当 `start_session` / `resume_session` / `prompt` 收到非 `None` `effort` 或调用 `steer`/`fork`/`revert`/`review` 时，一律返回 `Err(ContractErrorCategory::CapabilityUnsupported)`。
   - `CodexAppServerBackend::capabilities()` 返回 `DriverTrackWire::Native`、全部七项超集能力为 `true`（`supported_efforts` 默认覆盖标准 `["low", "medium", "high", "xhigh"]` 或由实例探测/配置刷新）。
   - 同步改造 `HostHarnessAdapter::snapshot_runtime_configs` 与 `inspect_harness_doctor_entries`：按 `select_backend` 实际选定轨道探测程序路径并填入对应后端真实的 `HarnessCapabilities`（消除当前仅调用 `self.acp_backend` 的硬编码限制）。

### D3：`SessionActor` 串行定序、原生轮次锚点与 `SessionRevert` 换代流

1. **端口扩展（`auriga-control-plane::ports::harness`）**：
   - `HarnessStreamEvent` 新增：
     - `TurnStarted { native_turn_id: String }`
     - `FileDiff { item_key: String, item_id: String, files: Vec<RawFileDiffItem>, is_complete: bool }`（驱动仅推送原始结构体，阈值裁剪与 `df-` Blob 写入统一收口至控制面，防止多驱动重复造轮子）
     - `TurnUsage { item_key: String, total: TokenUsageBreakdownWire, last: TokenUsageBreakdownWire, model_context_window: Option<u64> }`
   - `HarnessSessionHandle` 新增默认返回 `CapabilityUnsupported` 的异步方法：`prompt_with_effort`（原 `prompt` 委托至 `effort: None`）、`steer(text, attachment_blob_ids, expected_turn_id)`、`revert_thread(&self, before_native_turn_id)`、`review(target)`。
   - `HarnessPort` 新增异步方法：`capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities>`（默认返回 `HarnessCapabilities::default()`）、`fork_session(&self, spec, native_session_id) -> BoxFuture<'_, Result<String, ContractErrorCategory>>`（默认返回 `CapabilityUnsupported`）、`revert_thread(&self, spec, native_session_id, before_native_turn_id) -> BoxFuture<'_, Result<(), ContractErrorCategory>>`（默认返回 `CapabilityUnsupported`，供无活跃热连接句柄时短连回退）。
2. **原生轮次锚点跟踪与映射**：
   - `SessionActor` 新增 `current_turn_native_id: Option<String>` 与内存映射 `turn_anchors: BTreeMap<u32, String>`（并在打开会话冷恢复时通过 `SnapshotRecoveryState` / `SnapshotReadSource` 加载当前 `generation` 的持久化锚点）。
   - 当 `dispatch_prompt_now` / `handle_review` / `HarnessStreamEvent::TurnStarted` 获得 `native_turn_id` 后，立即记录 `(turn_index -> native_turn_id)` 并通过 `SnapshotWriteSink::record_turn_anchor(session_id, generation, turn_index, native_turn_id)` 经同一 FIFO 写队列持久化到 `transcript.db`。
3. **`SessionSteer` / `SessionFork` / `SessionReview` / `SessionRevert` 状态机与权限约束**：
   - 所有四条写指令与带 `effort` 的提示词在 `ingress/session.rs` 均遵循与 `SessionPrompt` 相同的 `AccessScope` 权限门禁：仅 `LocalOwner` 与 `RemoteClient` 可执行，`LocalAdmin` / `RemoteNotifier` / `Unknown` 返回 `Unauthorized`。
   - `SessionSteer`：必须在 `active_run_id.is_some()` 且 `current_turn_native_id.is_some()` 且对端支持 `steer` 时发起；复用与 `SessionPrompt` 相同的附件数量/大小校验及 `BlobLeasePort::claim_for_session(attachment_blob_ids, &session_id, grant.client_id(), now_ms)` 强制绑定权威 `grant.client_id()`（并由 `blob_bridge` 拒收 `df-` 等保留前缀），向活跃流发射新 `UserPrompt` 条目（归属当前 `turn_index`），然后直接经热句柄 `handle.steer(text, attachment_blob_ids, expected_turn_id)` 并发发送而不走阻塞队列。若服务端返回 `activeTurnNotSteerable` 等业务拒绝错误，直接向调用方返回 `InvalidRequest` 而不中止或重置当前 `active_run_id` 与看门狗。
   - `SessionFork`：仅在目标会话完全空闲（`active_run_id.is_none() && queued_prompts.is_empty()`）时允许；先确保 `native_session_id` 已建立，再调用 `harness_port.fork_session`，成功后在 `control.db` 创建独立新逻辑会话并绑定返回的 `forked_native_session_id`（独立逻辑 `session_id` 与独立初始 `generation`，零修改源会话状态）。
   - `SessionReview`：仅在空闲无排队时允许；经 `ensure_harness_ready`、标记活跃脏标、发射合成 `UserPrompt` 摘要条目、调用 `handle.review(target)` 并置 `active_run_id` 纳入常规回合事件循环与超时监管。
   - `SessionRevert(before_turn_index)`：
     1. 校验空闲无排队（`active_run_id.is_none() && queued_prompts.is_empty() && pending_approvals.is_empty()`），否则返回 `InvalidRequest`；
     2. 校验 `before_turn_index < self.turn_index` 且查找 `turn_anchors.get(&before_turn_index)` 拿到精确 `before_native_turn_id`；缺失锚点或不支持时拒绝并保持本地完整（锚点缺失返回 `InvalidRequest`，不支持返回 `CapabilityUnsupported`）；
     3. 若 `SessionActor` 当前持有热句柄 `self.harness`，必须直接调用 `handle.revert_thread(&before_native_turn_id)` 在同一热连接上回退（确保常驻进程内存线程状态同步回退，消除并发写冲突）；仅当 `self.harness.is_none()` 时回落调用 `harness_port.revert_thread(&spec, &native_id, &before_native_turn_id)` 短连执行；下行失败立即中止返回，绝不修改本地代际与历史；
     4. 同步调用 `SnapshotWriteSink::flush_pending_keep_dirty(&self.session_id) -> Result<(), ContractErrorCategory>` 排空前序异步写（`TranscriptStore::flush_pending_keep_dirty` 必须将当次 `flush_batch` 写盘错误真实上抛给 `snapshot_adapter.rs` 而不吞错返回 `Ok(())`，避免写失败后被后续清理掩盖 `has_write_gap`）后分配新代际 `new_gen`，再调用 `SnapshotWriteSink::revert_session_turns(&self.session_id, new_gen, before_turn_index) -> Result<RevertSnapshotResult, ContractErrorCategory>` 执行单一事务前缀迁移、清除 `active_dirty_sessions` 脏标、清理独占 Blob 与旧代际内存 `gap_sessions`，返回迁移后新代际最大水位 `(new_last_seq, preserved_anchors)`；若本地排空或快照事务失败，则保留 `self.is_dirty = true`、不伪造新代际并返回 `InternalUnavailable`（由下次恢复保守换代）；
     5. 成功后更新 `SessionActor` 状态：`self.sequencer.reset_to_generation(new_gen, new_last_seq)`、更新 `turn_index = before_turn_index`、置 `self.is_dirty = false`、保留 `< before_turn_index` 的内存 `turn_anchors`、清空 `self.replay_ring`；向所有在线订阅端发送 `SessionStreamEvent::Reset(new_gen)`，并触发 `watch_tx` 刷出更新后的 `SessionSummary.generation`。
   - **订阅端合帧器、元字段与回放环同步闭合（`ingress/session.rs` & `session_hub.rs`）**：
     - 为 `IndexedStreamCoalescer` 新增 `clear()` 并在 `run_cursor_subscription_task` 收到 `SessionStreamEvent::Reset(generation)` 时与 `meta_by_anchor.clear()` 同步调用，确保不再向 `StreamReset` 之后吐出旧代际残留条目；
     - 扩展 `AnchorMeta`、`pop_and_build_stream_delta_frame`（以 `Replace` 策略覆盖保留最新可选字段）与 `ReplayRing::frame_bytes`，完整覆盖 `file_diff` 与 `turn_usage` 载荷及其内存体积计费。

### D4：控制面 Diff Blob 阈值分流与 `transcript.db` v5 架构（`auriga-transcript`）

1. **受控只读 Diff Blob（`df-` 保留前缀）**：
   - `auriga-transcript::blob::is_reserved_internal_blob_id` 将 `"df-"` 加入保留前缀（`cm-` / `tz-` / `df-`），且 `crates/host/src/harness_adapter/blob_bridge.rs` 的 `validate_and_open_claimed_attachment` 同步拦截 `"df-"`；外部上行 `stage_ephemeral_blob` 与附件读取路径禁止申请或冒用 `df-` 前缀。
   - 控制面在处理 `HarnessStreamEvent::FileDiff` 时统一执行阈值策略：
     - 单文件 `RAW_DIFF_INLINE_LIMIT = 16 * 1024` 字节；单帧所有 `preview` 合计 `FRAME_DIFF_PREVIEW_BUDGET = 64 * 1024` 字节；
     - 若文件原始 Diff 超出单文件上限或剩余帧预算，使用 UTF-8 字符边界安全截断 `preview` 并置 `truncated = true`，同时基于完整 Diff UTF-8 字节计算确定性只读标识 `df-<sha256前32位hex>`，通过新增的 `BlobLeasePort::put_session_readonly_blob(blob_id, root_session_id, "text/plain; charset=utf-8", bytes)` 落盘：对标 `ensure_cas_blob_persisted` 规则，强制置 `blobs.root_session_id = NULL`、`is_ephemeral = 0`、`storage_kind = "diff"`（多会话共享 CAS 不抢占单一属主），仅写 `session_blob_refs(root_session_id, blob_id)`；若已存在 `is_ephemeral != 0` 的碰撞同 ID 记录则拒绝报错，若已存在相同 SHA-256 的 `storage_kind = "diff", is_ephemeral = 0` 记录则幂等仅补写 `session_blob_refs`；
     - 因 `blob_read::read_blob_range_from_dir` 仅拦 `tz-` 而不拦 `df-`，本机 `auriga-blob://` 与远程 `/api/access/v1/blobs/<blob-id>` 自动安全放行并返回 `"text/plain; charset=utf-8"` 及 `Range 206` 分片响应；
     - `item/fileChange/patchUpdated` 按 `"t{turn_index}:diff:{item_id}"`、`turn/diff/updated` 按 `"t{turn_index}:turn-diff"` 各自使用 `DeltaMergeMode::Replace` 原位刷新 `TimelineDelta`，防止多步补丁互相覆盖或倍增体积。
2. **`transcript.db` Schema v4 -> v5 单事务升级**：
   - `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`。
   - `schema.rs` 新增 `migrate_v4_to_v5_in_tx`（并串联 `v1->v2->v3->v4->v5`、`v2->v5`、`v3->v5` 单事务路径），以及 `user_version > 5` 纯只读零字节拒启：
     ```sql
     ALTER TABLE transcript_events ADD COLUMN file_diff_json TEXT;
     ALTER TABLE transcript_events ADD COLUMN usage_json TEXT;

     CREATE TABLE IF NOT EXISTS session_turn_anchors (
       root_session_id TEXT NOT NULL,
       generation      TEXT NOT NULL,
       turn_index      INTEGER NOT NULL,
       native_turn_id  TEXT NOT NULL,
       PRIMARY KEY (root_session_id, generation, turn_index)
     );
     PRAGMA user_version = 5;
     ```
   - `TranscriptStore::revert_session_turns(root_session_id, new_generation, before_turn_index)` 在单一事务内完成：
     1. 定位当前 `generation`；
     2. 复制 `turn_index < before_turn_index` 的 `transcript_events` 到 `new_generation`；
     3. 复制 `parent_turn_index < before_turn_index` 的 `session_subagents` 到 `new_generation`；
     4. 复制 `turn_index < before_turn_index` 的 `session_turn_anchors` 到 `new_generation`；
     5. 更新 `transcript_sessions` 为 `(new_generation, new_last_seq, has_write_gap = 0, updated_at_ms)`，删除该会话在 `active_dirty_sessions` 的脏标记并清理或删除旧代际残余行；
     6. 明确按精确并集重算该 `root_session_id` 的 `session_blob_refs`：保留集合 = `{保留轮次事件(extracted_blobs_json ∪ payload_blob_id ∪ file_diff_json.*.diffBlobId)} ∪ {SELECT blob_id FROM blobs WHERE root_session_id = ?1 AND storage_kind = 'attachment' AND is_ephemeral = 0}`（用户已认领附件按会话保留而不误删）；对仅属于被裁剪轮次的孤儿记录，先从 `session_blob_refs` 摘除，再对全局 `session_blob_refs` 与非空 `blobs.root_session_id` 计数均归零的非共享 Blob 在事务提交后执行物理文件清理；最后同步移除内存 `ctx.gap_sessions` 中对应 `root_session_id` 的旧代际缺口标记。
   - 核对 `storage_stats`：`storage_kind = 'diff'` 的 `df-` Blob 直接纳入既有 `TranscriptStorageStats::blobs_offloaded_text_bytes` / `StorageStatsResult::blobs_offloaded_text_bytes` 统计（同属下行文本外置对象，零冗余字段扩展且绝不误算入 `blobs_ephemeral_bytes`）。

### D5：双轨 `DriverRegistry` / `HarnessCapabilities` 接入范式（沉淀至 `docs/architecture/`）

- 在 `docs/architecture/modules.md` 与 `docs/architecture/protocol.md` 中总结三步标准接入范式（以 `codex app-server` 为模板供后续 `pi --mode rpc` 复用）：
  1. **L2 引擎层（`auriga-harness-driver::engines/<dialect>`）**：复用共享 `transport`（无帧头/带帧头 JSONL + `RpcRouter` + `PendingPermissionRegistry`），零依赖 `auriga-contract`；
  2. **L3 后端与静态能力声明（`auriga-host::harness_adapter::drivers/<backend>`）**：实现 `HarnessDriverBackend`，通过 `capabilities()` 静态真实宣告支持矩阵、严格拦截跨轨 `native_session_id` 前缀（如 `codex-thread:` / `pi-rpc:`）且运行期零静默切轨；
  3. **L1 控制面统一治理（`auriga-control-plane`）**：多驱动差异收口于控制面能力门禁、串行定序、`BlobLeasePort` 防膨胀旁路与 `transcript.db` 代际快照，上层客户端仅消费厂商中立超集 `HarnessCapabilities`。

## Risks / Trade-offs

- **高频率 `turn/diff/updated` 推送导致频繁写盘 `df-` Blob** → 在控制面使用内容哈希 `df-<sha256前32位hex>` 幂等写盘去重，且按 `item_key` 做 `DeltaMergeMode::Replace` 合并；相同 Diff 内容仅首次落盘一次。
- **旧版数据库升级或高版本回退安全** → 沿用既有纯只读 `check_newer_schema_read_only` 对 `user_version > 5` 零字节拒启，v1..v4 升级包裹在单一 SQLite `transaction` 中保证原子性。
- **`SessionRevert` 下行成功但快照失败** → 将排空写与 SQLite 单事务执行封装在明确返回 `Result` 的同步确认点中；仅当确认无阻塞并在需要时回退至安全异常状态记缺口，确保状态机与订阅端代际最终一致。
- **客户端不改 UI 场景下的 `npm run check:web` 兼容** → 完成 `ts_bindings` 导出后，仅补充 `clients/packages/contract-client/src/index.ts`、类型测试与最小默认字段填充，绝不引入 UI 组件重构。

## Migration Plan

1. 代码合入并启动后，`TranscriptStore::open` 对现有 v1/v2/v3/v4 `transcript.db` 自动执行单事务无损升级至 v5（不丢失历史消息、附件与子智能体侧表）；
2. 新老客户端协议字段均带 `#[serde(default)]` / `#[serde(skip_serializing_if = "Option::is_none")]` 与 `Unknown` 前向兜底，平滑兼容旧版消息样本；
3. `clients/apps/desktop-workbench` 交互控件将在 Phase 2B-2 另起独立变更按本契约直接对接。
