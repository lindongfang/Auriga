# Design

## Context

前置契约变更 `contract-workbench-c02`（PR `#319`）已在 `auriga-contract` 中冻结 `ElicitationCardPayload`（含 `1..N` 子题、`allowCustomInput`、`subagentSessionId`、`ElicitationCardStatus` 及 `submittedAnswer`）、`ElicitationDecisionInput` 与 `elicitation_respond` 指令，并在控制面 `ingress/session.rs` 增量流合并中完成了 `elicitation_card` 透传；当前 `ControlPlaneApp::elicitation_respond` 仅返回 `CapabilityUnsupported` 占位，且 `auriga-harness-driver` 与宿主适配器尚未拦截结构化提问反向请求。

本变更承接 Issue `#306`（`[B-06]`），在物理隔离的独立子模块中打通双轨驱动反向提问拦截、控制面单次裁决屏障、看门狗协同、全生命周期自动失败关闭与历史持久化闭环。

## Goals / Non-Goals

**Goals:**
- 在 `crates/harness-driver/src/elicitation.rs` 及 ACP / Codex 连接引擎实现 `elicitation/create` 与 `item/tool/requestUserInput` 反向请求解析、归一化、路由调度、在途计数（复用 `PendingPermissionRegistry` 同步至 `TurnIdleWatchdog`）及对端取消响应。
- 在 `crates/control-plane/src/domain/elicitation.rs` 与 `session_hub.rs` 实现 `elicitation_respond` 串行单次裁决屏障、`SessionWriteToken` 鉴权、必答题与 `allowCustomInput` 校验、并发抢答唯一生效与终态 `TimelineDelta` 冻结广播，并扩展 `AttentionTracker` 追踪未决提问。
- 在 `crates/transcript/src/store.rs` 与 `crates/host/src/snapshot_adapter.rs` 实现零 SQLite Schema 版本变更（维持 v5）的 `elicitation_card` 落盘与历史分页还原；在 `AcpBackend` 与 `CodexAppServerBackend` 接入提问路由器（含子会话发布栅栏与两阶段 `response_committed` 回执）。
- 严格履行脱敏与边界约束：全部敏感结构体手写脱敏 `Debug`，`tracing` 与 `control.db` 最小公开审计表零选项/补充文本泄漏；零 `clients/*` 文件改动、零 `crates/contract` 线格式改动。

**Non-Goals:**
- 不修改或新增任何 `clients/*` 文件或桌面前端 UI（归属 `#312` `F-04`）。
- 不修改 `crates/contract` 线协议结构或常量，不生成/修改 TS 或 JSON Schema。
- 不升级 `transcript.db`（维持 v5）或 `control.db` SQLite Schema 版本（不改动 `control.db` `approval_audit` 表结构）。

## Decisions

### 1. 下行驱动反向请求契约与双轨归一化（`crates/harness-driver/src/elicitation.rs`）

严格遵守 `workspace_dependency_rules.rs` 单向依赖边界：`auriga-harness-driver` 仅依赖 `auriga-platform`（严禁依赖 `auriga-contract`），在独立文件 `crates/harness-driver/src/elicitation.rs` 定义领域中立 DTO，全部含题干、选项或回答正文的结构体均移除 `#[derive(Debug)]` 并手写脱敏 `fmt::Debug`：

1. **标准 ACP `elicitation/create` 协议**：
   - **能力协商**：仅当 `AcpLaunchConfig` 配置了 `elicitation_router` 或 `elicitation_handler` 时，在 `negotiate_initialize` 将 `client_capabilities` 设为 `{"elicitation":{"form":{}}}`（短连接与未配置时保持 `None`，且永不声明 `url` 模式）。
   - **参数解析与模式守卫**：要求入站参数存在非空 `sessionId`；`mode` 省略视为 `"form"`，若显式为非 `"form"`（如 `"url"`），立即返回安全取消 `{ "action": "cancel" }` 且不登记在途计数。支持两类表单体归一化为 `1..N` 子题（`DriverElicitationQuestion`）：
     1. 显式结构化 `questions` 数组（含 `id`、`shortStem?`、`prompt`、`multiSelect?`、`options`）与 `allowCustomInput?`；
     2. 标准 ACP/MCP `requestedSchema`（`type: "object"`，`properties` 映射为子题：支持 `enum`/`oneOf` 单选、`type: "array"` + `items.enum`/`items.oneOf`/`items.anyOf` 多选、`type: "boolean"` 布尔单选、纯 `string` 自由文本触发 `allow_custom_input = true`；若 `properties` 为空但顶层 `message` 非空则归一为 1 道自由文本题；两者皆空则回复 `-32602 Invalid params`）。
   - **响应编码**：`DriverElicitationDecision::Submit` 编码为 `{"action":"accept","content":{...}}`（单选按原始 JSON 值或字符串/布尔写回对应字段，多选写回数组，非空 `custom_note` 填自由文本字段或在不覆盖同名题键前提下附带 `"customNote"`）；`Cancelled` 编码为 `{"action":"cancel"}`。
   - **在途登记与 `$/cancel_request` 分流**：ACP `StdoutDispatchContext` 复用 `ctx.pending_permissions`（`PendingPermissionRegistry<RpcCorrelationId>`）统一维护人工交互总数并推送至 `TurnIdleWatchdog`；新增 `Mutex<HashMap<RpcCorrelationId, PendingReverseKind>>`（`Permission | Elicitation`）使 `$/cancel_request` 取消时能精准回写 `cancelled_permission()` 或 `{"action":"cancel"}`。

2. **Codex App Server `item/tool/requestUserInput` 协议**：
   - 在 `handle_server_request` 新增 `"item/tool/requestUserInput"` 分支，解析 `threadId`、`turnId`、`itemId` 及 `questions: [{ id, header?, question, isOther?, isSecret?, multiSelect?, options? }]`。
   - **路由与看门狗防污染**：新增 `CodexUserInputRouter` 与 `CodexUserInputHandler`，沿用 `approval_router` 同一线程归属检查（根线程或已登记子线程）。解析失败或路由返回 `None` 时立即回写 `{"answers":{}}` 且**绝不登记进 `pending_permissions`**，彻底防止伪造/未知 `threadId` 污染看门狗挂起；子线程经 `subagent_publication` 发布栅栏等待后携带 `Some(subagent_id)` 上报。
   - **归一化与响应编码**：`header` → `short_stem`、`question` → `prompt`、`options` 缺 `id` 时生成不含敏感标签原文的稳定唯一标识（`opt_<idx>`，冲突后缀 `#<idx>`）并在 `CodexAppServerBackend` 维护 `option_id -> raw_label` 映射；`allow_custom_input = questions.iter().any(|q| q.is_other || q.options.is_empty())`。响应严格对齐 `codex-rs` `RequestUserInputResponse`：`Submit` 编码为 `{"answers":{"<question_id>":{"answers":["<label>", ...]}}}`（选中项还原为原始 `label`；无选中项且有 `custom_note` 时填入 `custom_note`；全题已选且有 `custom_note` 时追加至首个 `is_other == true` 题，若无则追加至末题）；`Cancelled` 编码为 `{"answers":{}}`。
   - **对端取消**：`serverRequest/resolved` 通知自动通过 `pending_permissions.remove_by_peer_cancel(request_id)` 取消对应任务，并经两阶段回执通道向控制面发送 `ElicitationCancelled`。

### 2. 控制面端口扩展与单次裁决屏障（`crates/control-plane`）

1. **`ports/harness.rs` 事件扩展**：
   - 新增 `HarnessElicitationDecision`（`Submit { answers: Vec<ElicitationQuestionAnswerWire>, custom_note: Option<String> }` / `Cancelled`，手写脱敏 `Debug` 隐匿 `custom_note`）。
   - 新增 `HarnessElicitationRequest`（`elicitation_id`、`subagent_session_id`、`questions`、`allow_custom_input`、`responder: oneshot::Sender<HarnessElicitationDecision>`、`response_committed: oneshot::Receiver<bool>`，手写脱敏 `Debug`）。
   - `HarnessStreamEvent` 新增 `ElicitationRequested(HarnessElicitationRequest)` 与 `ElicitationCancelled { elicitation_id: String }`。

2. **`domain/elicitation.rs` 独立状态机与校验逻辑**：
   - 定义 `PendingElicitation` 与 `ElicitationTracker`（活跃映射 `BTreeMap<String, PendingElicitation>` + 有界已决表 `VecDeque<String>` / `HashSet<String>` 上限 `256` 条）。
   - 定义 `validate_and_normalize_decision` 纯校验函数：
     - `Cancelled` 无条件合法；
     - `Submit` 时将 `custom_note` 执行 `trim()` 并把空串/纯空白归一为 `None`；
     - 若 `custom_note.is_some()` 且 `!allow_custom_input`，返回 `Err(ContractErrorCategory::InvalidRequest)`；
     - 若 `custom_note` 超过 `16_384` UTF-8 字节，返回 `Err(ContractErrorCategory::InvalidRequest)`；
     - 不允许重复 `question_id` 或卡片中不存在的 `question_id`；
     - 对每道提交的答案禁止重复 `option_id` 或不在该题候选项中的 `option_id`，`multi_select == false` 时最多允许 1 个选中项；
     - **必填完备性**：卡片中每道子题必须至少有 1 个选中项，或满足 `allow_custom_input == true` 且存在非空 `custom_note`（即允许仅用受控补充文本作答）；
     - 校验失败一律返回 `Err(ContractErrorCategory::InvalidRequest)` 且**绝不消费 `pending`**，保留卡片供合法重试。
   - **单次裁决两阶段提交**：
     - 校验通过后从 `pending` 移除，调用 `AttentionTracker::resolve_pending_elicitation`，向 `responder` 发送 `HarnessElicitationDecision` 并等待 `response_committed`；
     - `delivered == true` 冻结终态为 `Submitted`（含规范化 `ElicitationAnswerSnapshot`）或 `Cancelled`，经 `SessionActor` 广播 `DeltaMergeMode::Replace` 的终态 `TimelineDelta`（`item_key = format!("elicitation:{id}")`、`kind = TimelineItemKind::ElicitationCard`、`text_delta = None`、`is_complete = true`）；
     - `delivered == false` 降级冻结为 `Cancelled`（`submitted_answer = None`）并返回 `Err(ContractErrorCategory::InvalidRequest)`；
     - 并发抢答时后到请求因 `pending` 已空或命中已决记录立即返回 `Err(ContractErrorCategory::InvalidRequest)`；同一 `(clientId, requestId)` 重试由外层 `TwoTierIdempotencyService`（`CommandDurability::Persistent`）直接重放结果。
   - **取舍**：`elicitation_respond` 不写入 `control.db` 的 `approval_audit` 表（该表仅记录权限审批且受外键/枚举约束，Issue `#306` 亦禁止向最小公开审计表写入自由文本），卡片完整回答快照与状态跃迁由 `transcript.db` 通过时间线增量持久化并隔离脱敏日志。

3. **`AttentionTracker` 与 `SessionActor` 协同**：
   - `crates/control-plane/src/domain/attention.rs` 新增 `pending_elicitations: BTreeSet<(String, String)>`、`record_pending_elicitation`（首次插入发 `Alert`）、`resolve_pending_elicitation`（存在移除发 `Silent`）；`snapshot()` 将 `pending_elicitations.len()` 计入 `total_count` 并把对应 `session_id` 并入 `plaintext.session_ids`，同时保持 `pending_approval_count` 与 `pending_approval_ids` 语义纯净；`transition_session_failed` 与 `clear_session_attention` 原子同步清理 `pending_elicitations`（确保失败跃迁零虚假 `Silent` 闪烁）。
   - `SessionActor`（`session_hub.rs` 薄委托）：`is_idle_for_reclaim` 纳入 `self.elicitations.is_empty()` 守卫防止作答挂起时误回收；在 `ElicitationCancelled`、`handle_cancel`、`handle_subagent_turn_finished`（按 `subagent_session_id` 精准清理）、`handle_harness_turn_finished`、`HarnessStreamEvent::Failed`（用 `fail_close_for_failure` 避免多余 `Silent`）、`handle_delete_shutdown` 与 `handle_shutdown` 中全部自动以 `Cancelled` 失败关闭并刷新快照/监听。
   - `ControlPlaneApp::elicitation_respond`（`crates/control-plane/src/app/mod.rs`）校验非空 `session_id` 与 `elicitation_id` 后转发至 `SessionHub::respond_elicitation`。

### 3. 零 Schema 迁移持久化还原（`crates/transcript` & `crates/host`）

- 沿用 `prompt_status` 同一策略（不增加 `transcript.db` 列，维持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`）：`TimelineDelta` 序列化后存入 `transcript_events.payload_json`。
- 在 `crates/transcript/src/store.rs` 的 `StoredTimelineItem`、`PendingAnchor`、`ExistingAnchorState`、`MergedAnchorPayload`、`merge_into_batch`、`load_existing_anchor_state`、`upsert_single_anchor_event`（构造 `payload_json`）与 `decode_turn_row` 中无损透传 `elicitation_card: Option<ElicitationCardPayload>`（`Replace` 模式直接覆盖，`Append` 模式 `new_card.or(existing)`）。
- 在 `crates/host/src/snapshot_adapter.rs` 将 `item.elicitation_card` 映射至 `TimelineHistoryItem::elicitation_card`。

### 4. 自定义脱敏 `Debug` 矩阵

除 `crates/contract` 已有的脱敏实现外，本次新增的所有跨层结构体均手写 `fmt::Debug`：
- `crates/harness-driver/src/elicitation.rs`：`DriverElicitationOption`（隐匿 `label`、`description`）、`DriverElicitationQuestion`（隐匿 `short_stem`、`prompt`）、`AcpElicitationParams`（隐匿 `message`、`requested_schema`、`questions`）、`AcpElicitationRequest`（`finish_non_exhaustive`）、`CodexUserInputQuestionWire`（隐匿 `header`、`question`、`options`）、`CodexUserInputParamsWire`（隐匿 `questions`）、`CodexUserInputRequest`（`finish_non_exhaustive`）、`DriverElicitationRequest`（隐匿 `questions`）、`DriverElicitationDecision`（隐匿 `custom_note`）。
- `crates/control-plane/src/ports/harness.rs`：`HarnessElicitationDecision`（隐匿 `custom_note`）、`HarnessElicitationRequest`（仅输出 `elicitation_id`、`subagent_session_id`、`questions_len`、`allow_custom_input`）。
- `crates/control-plane/src/domain/elicitation.rs`：`PendingElicitation`（隐匿 `questions`）。

## Risks / Trade-offs

- [部分第三方或既有 Mock ACP 服务端对 `initialize.params.capabilities` 校验严格] → 仅在配置了 `elicitation_router`/`elicitation_handler`（即正常会话连接）时发送 `{"elicitation":{"form":{}}}`，短连接与未配置连接维持 `capabilities: None`，且不改变既有测试桩断言。
- [`transcript` 在批合并窗口同时收到同一 `elicitation_id` 的 `Pending` 与终态 `Submitted` / `Cancelled` 更新] → `merge_into_batch` 对 `DeltaMergeMode::Replace` 直接用最新 `elicitation_card` 覆盖，确保终态卡片与 `is_complete = true` 完整落盘。
- [`Codex` `item/tool/requestUserInput` 选项仅含 `label` 而无 `id`] → 驱动层确定性生成唯一 `id`（优先原始 `label`，同题重复则加 `#<idx>` 后缀），适配器按 `option_id -> raw_label` 映射回原始 `label` 写入 `RequestUserInputResponse`，确保对端收到精确选项文本。
