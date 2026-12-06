## ADDED Requirements

### Requirement: 双轨单向只读任务规划清单（`PlanChecklist`）映射与脱敏保真

下行驱动（标准 ACP 轨道与原生 Codex App Server 轨道）及宿主适配器 MUST 解析单向只读任务规划清单更新通知（标准 ACP `sessionUpdate: "plan" | "plan_update"` 与 Codex 原生 `turn/plan/updated`），在丢弃未绑定外部线程或空无效来源的前提下，按当前活跃作用域与回合以稳定条目键和覆盖合并语义投射为单条 `TimelineItemKind::PlanChecklist` 增量，严禁暴露反向修改接口；对于不含结构化条目的纯文本旧版 ACP 计划块 MUST 安全回退为思考过程条目以保持向后兼容，且全链路协议结构体 `Debug` 与运行日志 MUST 严禁泄漏计划标题或条目正文原文。

#### Scenario: 双轨计划通知解析、外部噪声隔离、回合原位覆盖与全链路脱敏

- **WHEN** 分别通过：（1）标准 ACP 下行流推送 `sessionUpdate: "plan"`（含 `entries` 数组与 `title`）及后续 `sessionUpdate: "plan_update"`（含嵌套 `plan` 对象、空数组清空与未知未来状态字符串），以及无结构化条目的纯文本 `"plan"` 通知（对比带 Markdown `- [ ]`/`- [x]` 勾选列表的纯文本）；（2）原生 Codex App Server 下行流推送携带 `explanation` 与 `plan`（覆盖 `pending`、`inProgress`、`completed` 与未知未来状态字符串）的根线程及已发布子线程 `turn/plan/updated` 通知，同时注入未绑定外部 `threadId` 的伪造 `turn/plan/updated` 噪声与包含敏感标题/步骤哨兵文本的载荷；（3）在同一活跃回合内连续发出两次计划进度更新并在下一回合发出新的计划更新，经 `SessionActor` 串行定序转发至实时流时
- **THEN** 标准 ACP 结构化清单与 Codex `turn/plan/updated` 均 MUST 映射为统一的 `PlanChecklistPayload`（未知条目状态前向映射为 `Unknown`）；标准 ACP 无条目纯文本非 checklist 载荷 MUST 回退保留为 `ReasoningBlock`，而有效 Markdown checklist 文本可解析为 `PlanChecklist`；未绑定外部 `threadId` 通知 MUST 被直接丢弃而不产生任何时间线或重设看门狗；同一回合内的多次计划更新经 `SessionActor` 定序后 MUST 复用相同稳定条目键（根会话 `t{turn_index}:plan`、子会话 `sub:{sub}:t{sub_turn}:plan`）与相同 `anchor_seq` 且 `DeltaMergeMode::Replace` 原位覆盖（跨回合生成新 `anchor_seq`），`is_complete` MUST 在条目非空且全部为 `completed` 时置为 `true` 否则为 `false`；全链路 `Debug` 输出与日志诊断 MUST 零泄漏标题与步骤文本原文
