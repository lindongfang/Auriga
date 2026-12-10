# Spec Delta: client-protocol

## ADDED Requirements

### Requirement: URL 模式网页授权契约、`elicitation_open_url` 指令与只读诊断提示卡片（46 变体）

共享协议 MUST 扩展 `ElicitationMode`（`Form` / `Url` / `Unknown`）与脱敏 `ElicitationUrlAuthWire`（含来源摘要且零完整 URL），新增 `elicitation_open_url` 指令（闭合 46 变体）与 `ElicitationDecisionInput::UrlAuthCompleted`，并新增 `TimelineItemKind::DiagnosticNotice` 及 `DiagnosticNoticePayload`；敏感字段 `Debug` MUST 全量脱敏且 TS/JSON Schema 零漂移。

#### Scenario: ElicitationMode::Url、elicitation_open_url 与 DiagnosticNotice 往返编解码、全脱敏与 46 变体零漂移

- **WHEN** 构造并编解码携带 `mode: "url"` 与 `urlAuth`（`ElicitationUrlAuthWire`）的 `ElicitationCardPayload`、`elicitation_open_url` 请求/响应、`elicitation_respond` 携带 `UrlAuthCompleted` 变体以及携带 `DiagnosticNotice`（含 `UnsupportedReverseRequest` 与 `BlockedExternalUrlAuth`）的 `TimelineDelta`/`TimelineHistoryItem`，测试未知 `ElicitationMode`/`DiagnosticNoticeKind` 枚举前向兼容及省略新字段的旧版 `v1` JSON 解码，注入敏感 URL/查询参数与来源哨兵核查 `Debug` 脱敏输出，并校验未设更新环境变量的 `ts_bindings`/`json_schema` 与 TypeScript 正负向断言时
- **THEN** 全部结构、指令与诊断通知 MUST 按 `snake_case` 动作名与 `camelCase` 属性键无损往返，未知开放枚举安全退化为 `Unknown`、省略新字段的旧版样本正常解码为默认值（`mode == Form`、`urlAuth == None`、`diagnosticNotice == None`），且未知 `ElicitationDecisionInput` 变体仍失败关闭；全部新结构 `Debug` 输出 MUST 隐匿展示来源、主机与诊断摘要字段为安全脱敏输出；`contract.ts` 与 `auriga-protocol.v1.schema.json`（严格包含 `46` 个闭合 `CommandPayload` 与 `46` 个 `CommandResponse` 变体）MUST 逐字零漂移且前端类型断言全部通过
