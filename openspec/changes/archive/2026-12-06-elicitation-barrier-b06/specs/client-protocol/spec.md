## MODIFIED Requirements

### Requirement: 多子题结构化提问卡与单次裁决强类型指令契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `elicitation_card`，在 `TimelineDelta` 与 `TimelineHistoryItem` 提供可选 `elicitationCard`（`ElicitationCardPayload`，含 `1..N` 子题、`allowCustomInput`、`subagentSessionId`、开放状态 `ElicitationCardStatus` 与 `submittedAnswer`），并新增 `elicitation_respond` 指令；`ElicitationDecisionInput` MUST 拒绝未知裁决变体，含敏感文本的结构体 MUST 脱敏 `Debug`，控制面校验 `SessionWriteToken`、登记 `Persistent` 幂等分类并路由至目标 `SessionActor` 执行单次裁决屏障（对未知/未决提问或非法答案提交返回 `InvalidRequest`）。

#### Scenario: `ElicitationCard` 与 `elicitation_respond` 往返编解码、闭合裁决失败关闭、脱敏与控制面占位鉴权

- **WHEN** 编解码处于 `pending` 与 `submitted`（含 `submittedAnswer` 与 `customNote`）状态的 `ElicitationCardPayload`、编解码 `elicitation_respond`（覆盖 `submit` 与 `cancelled` 分支及未知裁决变体）、输出各结构体的 `Debug` 文本，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `elicitation_respond` 时
- **THEN** 合法多题卡片与裁决请求 MUST 无损往返且省略 `elicitationCard` 的旧版时间线 JSON 正常解码为 `None`；未知 `ElicitationDecisionInput` 变体 MUST 反序列化失败关闭；所有 `Debug` 文本 MUST 不包含 `shortStem`、`prompt`、`label`、`description` 或 `customNote` 原文；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用 MUST 登记 `Persistent` 幂等分类并交由 `SessionActor` 串行校验裁决（无对应待决卡片时返回 `InvalidRequest`）
