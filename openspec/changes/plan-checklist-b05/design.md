# Design

## Context

`C-02`（PR `#319`，`333fd782`）已在 `auriga-contract` 中冻结 `TimelineItemKind::PlanChecklist`、`PlanChecklistItemStatus`、`PlanChecklistItem`、`PlanChecklistPayload` 及控制面 `ingress/session.rs` 增量流合并窗口对 `planChecklist` 的透传逻辑。目前各下游后端与存储层仍处于占位或未映射状态：
- `crates/harness-driver/src/engines/codex_app_server/protocol.rs` 中 `CodexServerNotification::TurnPlanUpdated` 仅解析 `thread_id` 与 `turn_id`，丢弃了 `explanation` 与 `plan`；
- `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` 忽略 `TurnPlanUpdated`；`acp_backend.rs` 将 `sessionUpdate: "plan"` 统一映射为 `TimelineItemKind::ReasoningBlock`；
- `crates/control-plane/src/ports/harness.rs` 的 `HarnessStreamEvent` 缺少 `PlanChecklist` 变体；
- `crates/transcript/src/store.rs` 与 `crates/host/src/snapshot_adapter.rs` 在读取、批合并和持久化路径中均将 `plan_checklist` 置为 `None`。

需求动机与外部边界见 `proposal.md`，本设计仅聚焦在不修改 `crates/contract` 与 `clients/*` 的前提下打通双轨驱动 → 控制面 → 展示快照库 → 只读历史分页的完整闭环。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-harness-driver` 完整解析并脱敏封装 Codex `turn/plan/updated`（保留未知条目状态前向兼容性与 `Debug` 脱敏）。
- 在 `auriga-control-plane` 扩展窄端口事件 `HarnessStreamEvent::PlanChecklist`，由 `SessionActor` 按当前回合稳定 `item_key` 以 `DeltaMergeMode::Replace` 串行定序，并施加单帧抗膨胀预算裁剪。
- 在 `auriga-host` 双轨驱动适配器（`acp_backend.rs` 与 `codex_app_server_backend.rs`）统一投射标准 ACP `plan`/`plan_update` 与 Codex `turn/plan/updated`，确保未绑定外部线程严格隔离、无结构化旧版 ACP 计划文本向后兼容、全链路日志零泄漏。
- 在 `auriga-transcript` 与 `HostSnapshotReadAdapter` 中沿用 `transcript.db` v5 架构完成 `PlanChecklistPayload` 的同批/跨批 `Replace` 原位持久化、抗膨胀兜底裁剪、L1 冷态折叠豁免、`revert_session_turns` 迁移与 `query_history_page` 无损回读。

**Non-Goals:**
- 不修改 `crates/contract/src/lib.rs` 或 `clients/*` 任何文件。
- 不升级 `transcript.db` Schema 版本（保持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`），不改动 `control.db`。
- 不新增任何反向修改任务清单的指令或控制面接口（严格单向只读）。
- 不更改 `CodexThreadItem::Plan`（回合内计划文本工具项）现有映射语义。

## Decisions

### 1. Codex `turn/plan/updated` 协议解析契约（`crates/harness-driver`）

严守依赖门禁（`auriga-harness-driver` 严禁依赖 `auriga-contract`），在 `crates/harness-driver/src/engines/codex_app_server/protocol.rs` 新增：
1. **`CodexTurnPlanStepStatus`**：
   ```rust
   #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
   pub enum CodexTurnPlanStepStatus {
       #[default]
       #[serde(rename = "pending")]
       Pending,
       #[serde(rename = "inProgress", alias = "in_progress")]
       InProgress,
       #[serde(rename = "completed")]
       Completed,
       #[serde(other)]
       Unknown,
   }
   ```
   - 同时兼容实机 Codex App Server v2 `camelCase`（`"inProgress"`）与常见 `snake_case`（`"in_progress"`），未知未来枚举安全映射为 `Unknown`。
2. **`CodexTurnPlanStep`**（手动实现脱敏 `Debug` 隐藏 `step` 原文）：
   - `pub step: String`
   - `#[serde(default)] pub status: CodexTurnPlanStepStatus`
   - 线反序列化对 `"plan": null`、`"status": null` 与 `"step": null` 均通过自定义 `deserialize_null_default` 容错降级为空列表 / `Pending` / 空串，防止对端发送显式 `null` 触发断流。
   - `Debug` 输出：`CodexTurnPlanStep { step: "[REDACTED]", status: ... }`。
3. **`CodexServerNotification::TurnPlanUpdated`**：
   - 字段：`thread_id: String`、`turn_id: String`、`explanation: Option<String>`、`plan: Vec<CodexTurnPlanStep>`。
   - 线反序列化结构体 `TurnPlanUpdatedWire`：允许 `explanation` 缺失/为 `null`、`plan` 缺失时默认空 `Vec`；对内部扩展字段保持前向忽略，不因新增字段断流。
   - 通知 `Debug` 实现中仅输出 `thread_id`、`turn_id`、`explanation_present: explanation.is_some()` 与 `plan`（已逐项脱敏）。
4. 在 `crates/harness-driver/src/engines/codex_app_server/mod.rs` 与 `crates/harness-driver/src/lib.rs` 重导出 `CodexTurnPlanStep` 与 `CodexTurnPlanStepStatus`。

### 2. 控制面窄端口、单帧抗膨胀预算与稳定 `item_key`（`crates/control-plane`）

1. **窄端口扩展（`crates/control-plane/src/ports/harness.rs`）**：
   - 在 `HarnessStreamEvent` 新增变体：
     ```rust
     PlanChecklist {
         subagent_session_id: Option<String>,
         payload: PlanChecklistPayload,
     }
     ```
2. **单帧抗膨胀有界预算策略**（在 `control-plane` 与 `transcript` 保持相同常数口径，各 crate 独立内聚实现以避免违规跨 crate 依赖）：
   - `MAX_PLAN_CHECKLIST_ITEMS: usize = 64`
   - `MAX_PLAN_CHECKLIST_TITLE_BYTES: usize = 512`
   - `MAX_PLAN_CHECKLIST_ITEM_ID_BYTES: usize = 64`
   - `MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES: usize = 512`
   - `MAX_PLAN_CHECKLIST_PAYLOAD_BYTES: usize = 16 * 1024`（`16 KiB`，远低于控制帧硬上限 `256 KiB`）
   - `bound_plan_checklist_payload(mut payload: PlanChecklistPayload) -> PlanChecklistPayload`：
     - 标题 `title` 截断为 `<= 512 B`（过滤纯空白为 `None`）；
     - 超过 `64` 条时保留前 `64` 条；逐条 `id` 裁剪至 `<= 64 B`（空 `id` 兜底 `step-{i+1}`）、`text` 裁剪至 `<= 512 B`；所有字符串截断遵循 UTF-8 字符边界并附加 `…`（总字节严格 `<= limit`）；
     - 随后用 `serde_json::to_vec(&payload)` 精确校验序列化字节数，若因 JSON 转义膨胀仍超过 `16 KiB`，优先从尾部缩减 `items` 直至满足 `<= 16 KiB`（极端情况下标题再兜底清空），保证数学上绝不超 `16 KiB`。
3. **`SessionActor::handle_harness_event` 映射（`crates/control-plane/src/domain/session_hub.rs`）**：
   - 提取 `norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty())`；
   - 作用域与稳定键：
     - 根会话：`turn_index = self.turn_index`，`scoped_key = format!("t{turn_index}:plan")`；
     - 子会话：`turn_index = *self.subagent_turns.get(sub).unwrap_or(&0)`，`scoped_key = format!("sub:{sub}:t{turn_index}:plan")`；
   - `bounded = bound_plan_checklist_payload(payload)`；
   - `is_complete = !bounded.items.is_empty() && bounded.items.iter().all(|item| item.status == PlanChecklistItemStatus::Completed)`；
   - 发射 `TimelineDelta { item_key: scoped_key, kind: TimelineItemKind::PlanChecklist, turn_index, is_complete, text_delta: None, subagent_session_id: norm_sub, plan_checklist: Some(bounded), ... }`，固定使用 `DeltaMergeMode::Replace`。
   - 同一回合内的多次 `PlanChecklist` 事件因共享相同 `scoped_key` 经 `self.sequencer.upsert_keyed_item(&scoped_key)` 分配同一 `anchor_seq` 与递增 `event_seq`；不同回合因 `turn_index` 递增天然获得独立 `item_key` 与新 `anchor_seq`。

### 3. 双轨驱动计划通知解析与安全隔离（`crates/host/src/harness_adapter/drivers/`）

1. **标准 ACP 轨道（`acp_backend.rs`）**：
   - 在 `translate_acp_update` 优先匹配 `Some("plan" | "plan_update")`：
     - 若存在 `update.get("plan")` 且为 JSON Object，以该子对象作为 `plan_obj`（对应 ACP v2 `plan_update` 嵌套结构），否则直接以 `update` 为 `plan_obj`（对应 ACP v1 `plan` 或扁平结构）。
     - 若 `plan_obj.get("type").and_then(Value::as_str) == Some("markdown")` 且无条目数组但存在 `content` 字符串，先尝试解析 Markdown checklist（按行匹配 `- [ ]` / `- [x]` / `- [X]` / `* [ ]` / `* [x]`）；若匹配成功则产出 `PlanChecklist`，否则在非结构化纯文本场景安全回退至既有 `ReasoningBlock` 逻辑。
     - 提取标题：`plan_obj.get("title").or_else(|| plan_obj.get("explanation")).or_else(|| plan_obj.get("summary")).or_else(|| update.get("title")).or_else(|| update.get("explanation"))`（去空白过滤空串）。
     - 提取条目数组：`plan_obj.get("entries").or_else(|| plan_obj.get("items")).or_else(|| plan_obj.get("steps"))`（要求为 JSON Array）：
       - 对每个元素：文本优先取 `content`（支持纯字符串或 `{ "text": "..." }` 块）、`text`、`step`、`title`；过滤纯空白条目；`id` 取 `entry.get("id")`（非空去空白）否则 `format!("step-{}", idx + 1)`；
       - 状态解析 `parse_acp_plan_status`：不区分大小写识别 `"pending" | "todo" | "not_started"` → `Pending`、`"in_progress" | "inprogress" | "running" | "active"` → `InProgress`、`"completed" | "done"` → `Completed`；状态字段缺失时默认 `Pending`，其他未知字符串映射为 `PlanChecklistItemStatus::Unknown`。
       - 若存在数组字段（即使经过解析为空数组 `[]`，用于对端显式清空清单），直接返回 `Some(HarnessStreamEvent::PlanChecklist { subagent_session_id: scope_sub.map(str::to_owned), payload })`。
     - 若不存在条目数组且无有效 Markdown checklist，回退现有 `ReasoningBlock` 文本映射路径以保持旧版文本 `plan` 块向后兼容。
     - 诊断日志仅允许记录 `tracing::debug!(item_count = payload.items.len(), has_title = payload.title.is_some(), "acp_plan_checklist_mapped")`，严禁输出标题与条目正文。
   - 在 `translate_update_to_preview` 新增 `HarnessStreamEvent::PlanChecklist` 分支：仅拼接脱敏后的摘要计数/标题占位（经 `redact_sensitive_text` 处理，受 `ExternalPreviewBudget` 约束）供外部会话预览使用。

2. **原生 Codex App Server 轨道（`codex_app_server_backend.rs`）**：
   - 在 `CodexServerNotification` 分支处理 `TurnPlanUpdated { thread_id, explanation, plan, .. }`：
     - 调用 `self.thread_scope_for(thread_id)`；若为 `ThreadScope::External` 则直接丢弃（不得越权写入或重置活跃状态）。
     - 调用 `map_codex_turn_plan(explanation.as_deref(), plan)`：
       - `title = explanation.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)`；
       - 遍历 `plan` 过滤空白 `step`，`id = format!("step-{}", idx + 1)`（1-based 连续编号），状态一对一映射 `CodexTurnPlanStepStatus` → `PlanChecklistItemStatus`；
       - 发射 `HarnessStreamEvent::PlanChecklist { subagent_session_id: scope.into_subagent_id_opt(), payload }`。
     - 保留 `CodexThreadItem::Plan { id, text }` 现有映射不变。

### 4. `transcript.db` v5 原位持久化与历史分页回读（`crates/transcript` & `snapshot_adapter.rs`）

1. **保持 Schema v5 零迁移开销**：
   - `CURRENT_TRANSCRIPT_SCHEMA_VERSION` 保持为 `5`（与 `TRNS-022` 校验 `user_version = 6` 拒启严格兼容）。
   - `PlanChecklistPayload` 随 `TimelineDelta` 序列化存储于 `transcript_events.payload_json`（与 `prompt_status` 相同路径）。因 `bound_plan_checklist_payload` 保证条目 JSON `<= 16 KiB`，且 `DEFAULT_INLINE_OFFLOAD_THRESHOLD_BYTES = 16 KiB`，绝大多数清单直接驻留 `payload_json`；即使在配置更小 `inline_offload_threshold_bytes` 触发正文 `tz-*` 外置时，`delta_payload.plan_checklist` 依然完整保留在 `payload_json` 内。
2. **结构与状态机贯通（`crates/transcript/src/store.rs`）**：
   - `StoredTimelineItem` 新增 `pub plan_checklist: Option<PlanChecklistPayload>`；`decode_turn_row` 从 `delta.plan_checklist` 读取并填入。
   - `PendingAnchor`、`ExistingAnchorState`、`MergedAnchorPayload` 均新增 `plan_checklist: Option<PlanChecklistPayload>`。
   - **`merge_into_batch`（同批合并窗）**：
     - 当 `entry.merge_mode == DeltaMergeMode::Replace`：原位更新 `existing.plan_checklist = new_plan_checklist`；当 `existing.item_kind == TimelineItemKind::PlanChecklist` 时同步精确覆写 `existing.is_complete = entry.delta.is_complete`（其余条目继续维持 `existing.is_complete |= entry.delta.is_complete` 防止完成态倒退）。
     - 当 `entry.merge_mode == DeltaMergeMode::Append | Unknown`：若 `new_plan_checklist.is_some()` 则更新 `existing.plan_checklist = new_plan_checklist`。
   - **`load_existing_anchor_state`（跨批加载旧锚点）**：
     - 当 `merge_mode == DeltaMergeMode::Replace` 时 `plan_checklist: None`（确保旧快照不会污染本次 `Replace`，包括显式清空场景）；
     - 当 `merge_mode != DeltaMergeMode::Replace` 时保留 `old_delta.plan_checklist`。
   - **`upsert_single_anchor_event`（写入 SQLite）**：
     - `let final_plan_checklist = item.plan_checklist.clone().or(merged.plan_checklist).map(crate::compaction::bound_plan_checklist_payload);`
     - 将 `plan_checklist: final_plan_checklist` 写入 `delta_payload` 并序列化为 `payload_json`；
     - 更新 `ON CONFLICT(root_session_id, generation, anchor_seq) DO UPDATE SET` 的 `is_complete`：
       ```sql
       is_complete = CASE
           WHEN excluded.item_kind = 'plan_checklist' AND excluded.merge_mode = 'replace' THEN excluded.is_complete
           ELSE MAX(transcript_events.is_complete, excluded.is_complete)
       END
       ```
       这保证 `PlanChecklist` 从「全部完成（`1`）」因后续新增/修改计划变为「进行中（`0`）」时数据库 `is_complete` 精确回落为 `0`，同时零影响其他条目的粘滞完成语义。
3. **L1 冷态折叠与裁剪兼容**：
   - `is_truncatable_kind(TimelineItemKind::PlanChecklist)` 为 `false`，且 `collect_cold_candidate_events_for_root` 与 `count_eligible_compaction_candidates` 严格筛选 `item_kind IN ('tool_call', 'reasoning_block', 'unknown')`，因此 `PlanChecklist` 天然豁免 L1 冷态折叠与有损截断，且 `revert_session_turns` 迁移 `payload_json` 时完整保留 `plan_checklist`。
4. **宿主只读分页回读（`crates/host/src/snapshot_adapter.rs`）**：
   - `HostSnapshotReadAdapter::query_history_page` 将 `plan_checklist: None` 替换为 `plan_checklist: item.plan_checklist`。

## Risks / Trade-offs

- [部分历史或简化 ACP 实现发送无条目数组、纯文本形式的 `sessionUpdate: "plan"`] → 当 `entries`/`items`/`steps` 缺失时，先尝试识别标准 Markdown checklist；若非 checklist 纯文本则保留既有回退 `ReasoningBlock` 路径，兼顾新功能与存量测试零回归。
- [连续同锚点 `PlanChecklist` 从全完成回退为进行中导致旧 SQLite `MAX(is_complete)` 锁死完成态] → 在 `upsert_single_anchor_event` 与 `merge_into_batch` 为 `(PlanChecklist, Replace)` 精确覆盖 `is_complete` 为最新快照语义，其余条目保持原有单调性。
- [控制面与存储层各自需要 `bound_plan_checklist_payload` 但 `control-plane` 与 `transcript` 严禁互相依赖] → 在两个 crate 内各自实现纯函数并对齐完全一致的预算常数（`64` 项 / `512 B` 标题与文本 / `64 B` ID / `16 KiB` 总载荷），不破坏依赖方向门禁且提供双重防线。
