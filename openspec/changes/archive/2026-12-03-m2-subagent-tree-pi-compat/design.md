# Design: M2-2 主子会话树、展示快照侧表与 Pi Harness 兼容

## Context

动机与成功判据见 [proposal.md](proposal.md)。当前基线已完成 M1 与 M2-1：
- `auriga-harness-driver` 已解耦 `auriga-contract`（保持零 `auriga-contract` 依赖），具备单进程 `AcpConnection`、三线程同步管道、4 MiB 单行截断与反向 `session/request_permission` 回调；
- `auriga-transcript` 落地 `transcript.db` v1、专用单写线程 50 ms 合并批落盘、双向轮次分页及 `blobs/` 租约旁路；
- `auriga-control-plane` 按 `ingress → app → domain → ports` 四层单向分层落地 `SessionActor`、`TwoTierIdempotencyService`（`CommandDurability::Ephemeral` 与 `CommandDurability::Persistent`）与先到唯一严格权限审批；
- `auriga-host` 落地 `SqliteControlStore` v2（含 `command_idempotency` 与 `approval_audit`）、`HostSnapshotRecoveryAdapter`、`HostHarnessAdapter` 与 `HeadlessHost`。

## Goals / Non-Goals

**Goals:**
1. 整棵主子会话树（根会话 + 多层级嵌套子 Agent）共享唯一 `SessionActor` 与单一 `SessionEventSequencer`，彻底消除子会话路由竞态（0ms 子审批不丢单）与父/子正文混排；
2. 保持 `auriga-control-plane` 与 `auriga-transcript` 物理零依赖，通过 `ports::snapshot::SnapshotReadSource` 注入只读轮次分页与 `session_subagents` 侧表查询，并通过不清除脏标的队列排空屏障消除 50ms 批量落盘窗口下的 `StreamLagged` 补齐丢帧竞态；
3. `transcript.db` 无损升级至 v2、`control.db` 无损升级至 v3（均严格遵循高版本只读零字节拒启、迁移前在线备份与单事务回滚规则）；
4. `IndexedStreamCoalescer` 跨多子 Agent 交错帧合并后保真 `subagent_session_id` 与委派载荷，并跑通 `StreamLagged → SessionHistoryPage → Subscribe(resumeCursor)` 真实在途（mid-turn）闭环；
5. 补齐 `auriga-harness-driver` 对 Pi 外部标准 ACP 服务端无版本绑定兼容验证（`AgentInfo` 保留、未知委托 `-32601` 隔离、非 ACP 输出立拒回收），并保留独立的真实 Codex / Pi ACP L6 探针。

**Non-Goals:**
- 不在 M2-2 实现 `3600s` 空闲进程静默卸载、外部原生会话浏览/自动登记、会话归档硬删除或 `auri backup`（均归属 M2-3）；
- 不引入 Tauri 桌面视图或远程 TLS/WSS 网络端点（分别归属 M3 与 M4）；
- 不实现非标准的 Pi RPC 适配或隐式 Shell 包装脚本，不引入 `Cargo.toml` 之外的任何新第三方依赖。

## Decisions

### 1. 跨工作包冻结的协议契约 DTO（`crates/contract` → `contract.ts`）

1. **新增枚举与结构体**：
   - `SubagentStatus`：`Running | Completed | Failed | Cancelled | #[serde(other)] Unknown`（`snake_case`）；
   - `TurnPageDirectionWire`：`BackwardFromLatest | ForwardFromFirst | #[serde(other)] Unknown`（`snake_case`）；
   - `SubagentDelegationPayload`（`camelCase`）：
     - `delegation_id: String`
     - `subagent_session_id: String`
     - `parent_session_id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub parent_tool_call_id: Option<String>`
     - `title: String`
     - `status: SubagentStatus`
   - `SubagentIndexEntry`（`camelCase`）：
     - `delegation_id: String`
     - `subagent_session_id: String`
     - `parent_session_id: String`
     - `parent_anchor_seq: u64`
     - `parent_turn_index: u32`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub parent_tool_call_id: Option<String>`
     - `title: String`
     - `status: SubagentStatus`
     - `has_history: bool`
   - `TimelineHistoryItem`（`camelCase`）：
     - `stamp: TimelineEventStamp`
     - `turn_index: u32`
     - `item_key: String`
     - `kind: TimelineItemKind`
     - `merge_mode: DeltaMergeMode`
     - `is_complete: bool`
     - `text: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub subagent_session_id: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub delegation: Option<SubagentDelegationPayload>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub approval_card: Option<ApprovalCardPayload>`
2. **前向兼容扩展现有载荷**（全部加 `#[serde(default, skip_serializing_if = "Option::is_none")]` 确保已有 `wire_samples.json` 与旧客户端样本 100% 兼容）：
   - `TimelineDelta` 新增：`pub subagent_session_id: Option<String>`、`pub delegation: Option<SubagentDelegationPayload>`；
   - `ApprovalCardPayload` 新增：`pub subagent_session_id: Option<String>`；
3. **新增只读指令与强类型响应**（为确保省略可选键反序列化兼容与 `ts-rs` 可选属性一致，**所有 `Option<...>` 字段一律标注 `#[serde(default, skip_serializing_if = "Option::is_none")]`**）：
   - `CommandPayload::SessionHistoryPage(SessionHistoryPageParams)`（`camelCase`）：
     - `pub session_id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))] pub generation: Option<TimelineGeneration>`（省略时取当前快照水位最新代际）
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub subagent_session_id: Option<String>`（`None` 查根主会话；传入 `Some("")` 或纯空白字符串一律返回 `InvalidRequest` 拒绝）
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub direction: Option<TurnPageDirectionWire>`（缺省规则：主会话默认 `BackwardFromLatest`，子会话默认 `ForwardFromFirst`；传入 `Unknown` 时返回 `InvalidRequest`）
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub cursor_turn: Option<u32>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub turns_per_page: Option<u16>`（服务端钳制 `1..=50`，默认 `10`）
   - `CommandResponse::SessionHistoryPage(SessionHistoryPageResult)`（`camelCase`）：
     - `pub session_id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))] pub generation: Option<TimelineGeneration>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub subagent_session_id: Option<String>`
     - `pub items: Vec<TimelineHistoryItem>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub next_cursor_turn: Option<u32>`
     - `pub persisted_watermark_seq: u64`（当前查询快照代际中已确定落盘的最大 `eventSeq`，无已落盘记录时为 `0`）
     - `pub has_write_gap: bool`
   - `CommandPayload::SessionSubagentsList(SessionSubagentsListParams)`（`camelCase`）：
     - `pub session_id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))] pub generation: Option<TimelineGeneration>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub parent_session_id: Option<String>`（`None` 表示直接子级即根逻辑 `session_id`；传入 `Some("")` 或纯空白字符串一律返回 `InvalidRequest` 拒绝；传具体 `subagent_session_id` 支持多层嵌套按直接父节点查询）
   - `CommandResponse::SessionSubagentsList(SessionSubagentsListResult)`（`camelCase`）：
     - `pub session_id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))] pub generation: Option<TimelineGeneration>`
     - `pub subagents: Vec<SubagentIndexEntry>`

### 2. SQLite Schema 演进与只读衔接契约（`transcript.db` v2 & `control.db` v3）

1. **`transcript.db` v2（`crates/transcript/src/schema.rs` & `store.rs`）**：
   - `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 2`；
   - 保持 `existing_ver > 2` 时纯只读连接 `IncompatibleNewerSchema` 零字节拒启；
   - `existing_ver == 1` 在单事务内迁移至 v2（保留 `ensure_column_exists` 幂等防御）：
     - `transcript_events` 增加 `subagent_session_id TEXT NOT NULL DEFAULT ''` 与 `delegation_json TEXT`；
     - 新建复合索引 `idx_transcript_events_scope_turn ON transcript_events (root_session_id, generation, subagent_session_id, turn_index, anchor_seq)` 支撑按作用域 O(log N) 快速轮次分页；
     - 新建侧表：
       ```sql
       CREATE TABLE IF NOT EXISTS session_subagents (
         root_session_id     TEXT NOT NULL,
         generation          TEXT NOT NULL,
         delegation_id       TEXT NOT NULL,
         subagent_session_id TEXT NOT NULL,
         parent_session_id   TEXT NOT NULL,
         parent_anchor_seq   INTEGER NOT NULL,
         parent_turn_index   INTEGER NOT NULL,
         parent_tool_call_id TEXT,
         title               TEXT NOT NULL,
         status              TEXT NOT NULL,
         updated_at_ms       INTEGER NOT NULL,
         PRIMARY KEY (root_session_id, generation, delegation_id)
       );
       CREATE INDEX IF NOT EXISTS idx_session_subagents_parent
         ON session_subagents (root_session_id, generation, parent_session_id, parent_anchor_seq);
       CREATE INDEX IF NOT EXISTS idx_session_subagents_sub
         ON session_subagents (root_session_id, generation, subagent_session_id);
       ```
     - 更新 `PRAGMA user_version = 2;`。
   - **同事务写入与粘滞保留元数据**：
     - `merge_into_batch` 及 `flush_batch` 的 `ON CONFLICT DO UPDATE` 对 `subagent_session_id` 与 `delegation`（`delegation_json`）采用粘滞保留策略：若原有值为非空/有效则不因后续更新缺失而覆盖丢失（SQL 使用 `CASE WHEN transcript_events.subagent_session_id = '' THEN excluded.subagent_session_id ELSE transcript_events.subagent_session_id END` 与 `COALESCE(excluded.delegation_json, transcript_events.delegation_json)`）；批内 `PendingAnchor` 将空串 `subagent_session_id` 统一归一化为 `None`。
     - 若批内条目包含 `delegation: Some(del)`，在同一 SQLite 事务内执行 `INSERT INTO session_subagents ... ON CONFLICT(root_session_id, generation, delegation_id) DO UPDATE SET ...`，确保“多次委派同一可靠子身份”各自以独立 `delegation_id` 存留。
   - **保留脏标的队列排空屏障（解决 50ms 落盘窗口竞态）**：
     - 在 `TranscriptStore` 新增 `flush_pending_keep_dirty(&self, root_session_id: &str) -> Result<(), TranscriptError>`：向专用写线程同步发送非清脏刷盘命令（触发 `acc.flush_into(ctx)`，但**绝不从 `active_dirty_sessions` 删除目标会话**，保持崩溃脏标与 `has_write_gap` 语义完全不变）。
     - 同步在 `TranscriptStore::query_turns_page_scoped` 与 `list_subagents` 校验传入的 `Some(s)` 若 `s.trim().is_empty()` 立即返回 `TranscriptError::InvalidArgument`，禁止 `Some("")` 误查主会话事件。
   - **`has_history` 计算**：在 `list_subagents` 只读查询中单条 SQL 通过 `EXISTS(SELECT 1 FROM transcript_events te WHERE te.root_session_id = s.root_session_id AND te.generation = s.generation AND te.subagent_session_id = s.subagent_session_id)` 精确判定；
   - **`exec_delete_session_hard`**：同事务删除 `session_subagents` 对应行并执行 `PRAGMA incremental_vacuum;`。

2. **`control.db` v3（`crates/host/src/control_store.rs`）**：
   - `CURRENT_CONTROL_SCHEMA_VERSION = 3`；
   - 新增 `MIGRATION_V2_TO_V3_SQL`：`ALTER TABLE approval_audit ADD COLUMN subagent_session_id TEXT;`（并在新建表同步包含该列，沿用既有 `Backup` 在线备份 + `BEGIN IMMEDIATE` 单事务迁移与高版本只读零字节拒启机制）；
   - 冻结 `ApprovalAuditRecord.subagent_session_id: Option<String>` 校验规则：`validate_approval_audit_record` 对 `subagent_session_id == Some(s)` 且 `s.trim().is_empty()` 统一返回 `ControlStoreError::InvalidInput`（保证 `InMemoryControlStore` 与 `SqliteControlStore` 100% 语义一致；`InMemoryControlStore::new()` 默认 `schema_version = 3`）。

### 3. 控制面窄端口、唯一根 `SessionActor` 与合并器元数据保真

1. **只读快照与非清脏预刷端口（`crates/control-plane/src/ports/snapshot.rs` & `app/mod.rs`）**：
   - `SnapshotWriteSink` 新增默认可空实现的方法 `fn flush_pending_keep_dirty(&self, _root_session_id: &str) {}`（`HostSnapshotWriteAdapter` 通过向其既有单序 FIFO 队列投递同步 `FlushKeepDirty(sid, ack)` 并调用 `TranscriptStore::flush_pending_keep_dirty` 实现；保持 FIFO 顺序，绝不清除 `active_dirty_sessions`，绝不触碰 Harness 进程）。
   - 新增 `SnapshotReadSource: Send + Sync`：
     - `fn query_history_page(&self, root_session_id: &str, generation: Option<TimelineGeneration>, subagent_session_id: Option<&str>, direction: TurnPageDirectionWire, cursor_turn: Option<u32>, turns_per_page: u16) -> Result<SessionHistoryPageResult, ContractErrorCategory>`；
     - `fn list_subagents(&self, root_session_id: &str, generation: Option<TimelineGeneration>, parent_session_id: Option<&str>) -> Result<SessionSubagentsListResult, ContractErrorCategory>`。
   - 新增 `NoopSnapshotReadSource`；`HostSnapshotReadAdapter` 实现 `SnapshotReadSource`，处于 `Unavailable` 降级态时方法均返回 `Err(ContractErrorCategory::InternalUnavailable)`。
   - `ControlPlaneApp::dispatch_authorized_command` 处理 `SessionHistoryPage` 与 `SessionSubagentsList`：
     - 强制校验 `grant.read_token()`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`）；
     - 归类为 `CommandDurability::Ephemeral`（内存瞬态 LRU 去重，不触碰 `control.db` 写锁）；
     - 校验 `session_id` 非空且在 `ControlStore` 中存在，校验 `subagent_session_id` / `parent_session_id` 非 `Some("")` 或空白，校验 `direction != Some(TurnPageDirectionWire::Unknown)`；
     - 在 `SessionHistoryPage` 执行 `spawn_blocking`：先调用 `self.snapshot_sink.flush_pending_keep_dirty(&params.session_id)` 将在途队列增量化整落盘（保持 `active_dirty_sessions` 完整），再调用 `self.snapshot_read.query_history_page(...)`，**全程绝不调用 `SessionHub` 唤醒或启动任何 Harness 进程**！
2. **下行端口冻结签名（`crates/control-plane/src/ports/harness.rs`）**：
   - `HarnessPermissionRequest` 新增：`pub subagent_session_id: Option<String>`；
   - `HarnessStreamEvent` 冻结精确变体与字段：
     - `Delta { item_key: String, kind: TimelineItemKind, is_complete: bool, merge_mode: DeltaMergeMode, text_delta: Option<String>, subagent_session_id: Option<String> }`
     - `SubagentDelegated { delegation_id: String, subagent_session_id: String, parent_session_id: String, parent_tool_call_id: Option<String>, title: String, status: SubagentStatus }`
     - `SubagentTurnFinished { subagent_session_id: String, stop_reason: String }`
     - `PermissionRequested(HarnessPermissionRequest)`
     - `TurnFinished { stop_reason: String }`
     - `Failed { category: ContractErrorCategory, message: String }`
3. **主子会话树定序与 0ms 子审批（`crates/control-plane/src/domain/session_hub.rs`）**：
   - **可靠身份红线**：`HostHarnessAdapter` 收到 ACP 通知时，仅当载荷携带可靠非空非空白 `subagentSessionId`（或 `childSessionId`）方映射为 `HarnessStreamEvent::SubagentDelegated`；`subagent_delegated` 缺失或空/空白子 ID 以及仅有委派工具调用结果时，一律保持 `TimelineItemKind::ToolCall` + `subagent_session_id: None`，绝不伪造子会话。
   - **父节点归一化与作用域隔离**：
     - `SessionActor` 处理 `SubagentDelegated` 时，若 `subagent_session_id.trim().is_empty()` 直接降级忽略；否则若 `parent_session_id` 为空、等于逻辑 `self.session_id` 或等于 `self.native_session_id.as_deref()`，**统一归一化为逻辑 `self.session_id`**；若属于直接根委派则发出在父作用域（`subagent_session_id: None`），若属于嵌套二级委派则发出在 `subagent_session_id: Some(norm_parent_id)` 作用域，稳定键 `delegation:{delegation_id}`（同一子身份两次不同 `delegation_id` 各自拥有独立 `anchor_seq` 与卡片）。
     - 子 Agent 正文与工具增量：`subagent_turns.entry(sub_id).or_insert(0)` 独立计轮次，稳定键 `sub:{sub_id}:t{sub_turn}:{item_key}`，与主会话共享唯一 `self.sequencer`，携带 `subagent_session_id: Some(sub_id)`；收到 `SubagentTurnFinished` 时**仅**失败关闭 `pending.subagent_session_id.as_deref() == Some(sub_id)` 的待决子审批，并递增该 `sub_id` 对应轮次，不得误关根会话或其他并发子会话待决审批。
     - **0ms 子审批路由**：`HarnessStreamEvent::PermissionRequested` 直接投递进同一个根 `SessionActor` 的 `harness_events` 通道，在单一事件循环中同步将 `subagent_session_id` 与对应 `turn_index`（子会话取 `subagent_turns[sub_id]`，主会话取 `self.turn_index`）写入 `self.pending_approvals` 并立即发出 `ApprovalCard`（稳定键 `approval:{approval_id}`）。根会话 `Cancel`、`TurnFinished`、驱动断开或停机时，一并 fail-close 全部未决父/子审批。
4. **合并器元数据保留（`crates/control-plane/src/ingress/session.rs`）**：
   - `AnchorMeta` 扩展 `subagent_session_id: Option<String>`（空串归一化为 `None`）与 `delegation: Option<SubagentDelegationPayload>`。`handle_cursor_stream_delta` 入队合并时粘滞保留首帧/最新非空 `subagent_session_id` 与 `delegation`（`.or(...)`），`pop_and_build_stream_delta_frame` 吐出合并帧时原样还原，确保多子交错合并帧零元数据丢失。

### 4. 下行 ACP 驱动与 Pi 兼容设计（`crates/harness-driver` & `crates/host`）

- `crates/harness-driver/src/protocol.rs` 新增专用可扩展结构体 `AgentInfo`（经 `impl_extensible_json_struct!` 定义，`required {}`、`optional { name: Option<String>, title: Option<String>, version: Option<String> }` + `extra: BTreeMap<String, Box<RawValue>>`）；`InitializeResult` 新增 `agent_info: Option<AgentInfo>`（`agentInfo`）；`AcpConnection` 提供只读 `initialize_result(&self)` 与 `negotiated_info(&self) -> AcpNegotiatedInfo`，并在 `lib.rs` 重导出 `AgentInfo` 与 `AcpNegotiatedInfo`。
- `HostHarnessAdapter` 在 `start_session` / `resume_session` 构建 `AcpLaunchConfig` 时共享 `root_native_id_slot: Arc<OnceLock<String>>`（`resume_session` 在建连前预设，`start_session` 在 `session_new` 返回后立即写入并由 `events_tx` / `run_session_pump` 消费），`forward_permission_request` 无锁读取该槽位精确判定 `subagent_session_id`（若 `req.params.session_id` 非空且不等于槽位内根原生 ID 则设为 `Some(...)`）。
- `HarnessRegistryConfig::from_env()` 新增 `AURIGA_PI_ACP_CMD` 与 `AURIGA_PI_ACP_ARGS`（`AURIGA_PI_ACP_ARGS` 冻结解析规则：若去首尾空白后以 `[` 开头则按 JSON `Vec<String>` 解析，否则按空白切分；严禁经 Shell 拼接执行），**不锁定 Pi 版本号**；若对端返回非 ACP 输出或仅支持 Pi RPC，在 `connect_acp` 握手阶段即因解析/超时失败触发 `conn.shutdown()` 回收整棵进程树。

## Risks / Trade-offs

- **旧版数据库直接测试兼容性**：`transcript.db` 升 v2 与 `control.db` 升 v3 需保留 v1/v2 在线样本与迁移后已有记录完整可读性测试，并在既有 `crates/control-plane/src/tests.rs` 与 `CSTR-*`/`TRNS-*` 套件中同步更新预期版本常量 → 在 WP3、WP4、WP5 同步自测 `transcript_integration`、`control-plane` 与 `storage_integration`。
- **200 ms 首屏基准受测试进程冷启与 Debug 编译干扰**：Release 基准严格排除宿主 `HeadlessHost::start`（含登录环境捕获）耗时，仅测冷重启零活跃进程下首次 `SessionHistoryPage` + `SessionSubagentsList` 协议往返延迟，作为独立 `#[ignore]` 用例在 Release 模式下串行实测（`--release -- --ignored sess_013_ --test-threads=1`）。
- **外部真实适配器缺失（Codex / Pi ACP）**：当前 Windows 11 本机未配置 `AURIGA_CODEX_ACP_CMD` / `AURIGA_PI_ACP_CMD` → 全部自动化验证由编译的确定性跨进程模拟 ACP 桩覆盖，真实 L6 探针拆分为 `acp_009_real_codex_acp_probe` 与 `acp_009_real_pi_acp_probe`（均显式带缺失环境 `panic!` 守卫防假阳性并在缺适配器时如实记 `not-run`）。

## Migration Plan

- **发布前可演进规则**：按 [ADR-0014](../../../../docs/architecture/decisions.md) 与 [operations.md](../../../../docs/architecture/operations.md)，当前处于首版发布前，仍提供完整的 `control.db` v2→v3（含迁移前在线备份与单事务回滚）与 `transcript.db` v1→v2 单事务迁移测试，守护高版本只读零字节拒启红线。
