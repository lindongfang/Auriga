## ADDED Requirements

### Requirement: 单向只读 `PlanChecklist` 快照原位持久化、抗膨胀预算与冷态压缩兼容

展示快照库（`transcript.db`）MUST 在保持现有 v5 模式（`CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`）向后兼容的前提下无损持久化 `TimelineItemKind::PlanChecklist` 的 `PlanChecklistPayload` 快照；同一 `(root_session_id, generation, anchor_seq)` 在单批合并窗口内与跨刷新批次收到多次 `DeltaMergeMode::Replace` 更新时，系统 MUST 原位覆写最新计划快照（严禁追加堆叠重复条目）并使 `is_complete` 精确反映最新快照完成状态；对超大任务清单 MUST 按 UTF-8 安全边界与单帧字节预算上限执行截断裁剪；`PlanChecklist` MUST 豁免 L1 冷态过程条目折叠，并在 `revert_session_turns` 换代前缀迁移及只读分页查询中完整还原最新 `plan_checklist` 载荷。

#### Scenario: `PlanChecklist` 写入、同锚点同批/跨批 `Replace` 原位合并、抗膨胀裁剪、冷态豁免与回退分页还原

- **WHEN** 向 `TranscriptStore`（v5）分别提交：（1）同一 `anchor_seq` 在单个批合并窗内连续多次、以及排空落盘后跨刷新批次多次以 `DeltaMergeMode::Replace` 提交 `PlanChecklistPayload`（包含从全部 `completed` 且 `is_complete = true` 回退为新增 `pending` 项且 `is_complete = false` 的进度更新）；（2）包含超过最大条目数限制及超长多字节 UTF-8 中文/Emoji 标题与条目的超大 `PlanChecklistPayload`；（3）针对已干净排空的归档会话执行 L1 冷态折叠（`compact_cold_history`）、执行 `revert_session_turns` 裁剪保留该轮次并迁移至新代际，随后通过 `HostSnapshotReadAdapter::query_history_page` 执行只读轮次分页查询时
- **THEN** 同批与跨批多次 `Replace` 更新在 `transcript_events` 中均 MUST 仅保留单条锚点记录且 `plan_checklist` 为最后一次快照（`is_complete` 精确随最新快照更新而不被旧 `true` 锁死）；超大清单经裁剪后条目数、标题与单条目均在预算上限内且合法 UTF-8 编码、整体 JSON 序列化字节严格不超过 `16 KiB` 单帧预算上限；L1 冷态折叠 MUST 完整豁免 `PlanChecklist` 条目不破坏其结构化载荷；`revert_session_turns` 与 `HostSnapshotReadAdapter::query_history_page` MUST 无损迁移并完整还原最新 `PlanChecklistPayload`（全程零外部进程拉起）
