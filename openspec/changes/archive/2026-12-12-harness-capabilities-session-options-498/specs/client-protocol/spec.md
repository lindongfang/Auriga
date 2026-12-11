# Spec Delta: client-protocol

## ADDED Requirements

### Requirement: 扩展驱动交互/模态能力矩阵与声明式会话/轮次选项契约

共享协议 MUST 为 `HarnessCapabilities` 增补 `supportsInteractiveApproval`、`supportsElicitation`、`supportsNativeResume`、`supportsExternalSessions`、`supportsExternalPreview`、`supportsImageAttachments` 与 `optionDescriptors`，新增 `SessionOptionScopeWire`（`session` / `turn` / `Unknown`）及选项描述结构体，为 `SessionCreateParams`/`SessionConfigUpdateParams`/`SessionSummary` 增加 `sessionOptions`、为提示参数增加 `turnOptions`，保持 `46` 闭合指令变体、`Debug` 脱敏及 TS/Schema 零漂移。

#### Scenario: 新增能力位与扩展选项契约的 v1 前向兼容、敏感脱敏及 46 变体零漂移导出

- **WHEN** 构造并编解码：（1）携带完整 6 个能力布尔位与覆盖 `session`/`turn` 双作用域（含带候选项枚举与自由文本、带/不带默认值）的 `HarnessCapabilities`、`SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary`、`SessionPromptParams` 与 `ExternalSessionPromptParams`；（2）省略全部新增字段及包含未知 `SessionOptionScopeWire` 枚举值的旧版与跨版本 `v1` JSON 样本；（3）包含敏感口令特征扩展选项值的结构体 `Debug` 文本检验；以及（4）在不设导出环境变量条件下执行 `auriga-contract` TS/Schema 零漂移校验与前端正负向类型断言时
- **THEN** 全量新样本 MUST 按 `camelCase` 与 `snake_case` 规则无损往返且所有 `v1` `WireSample` 覆盖闭环；省略新字段的旧版样本 MUST 正常解码为 conservative 默认（新增布尔位全为 `false`、`optionDescriptors` 为空、`sessionOptions`/`turnOptions` 为空映射），未知 `SessionOptionScopeWire` MUST 安全退化为 `Unknown`；请求与摘要 `Debug` 输出 MUST 绝不泄露 `sessionOptions`/`turnOptions` 中的用户敏感值文本；生成的 `contract.ts` 与 `auriga-protocol.v1.schema.json`（闭合 `46` 个指令变体，其中 TS 中扩展选项字段保持向后兼容可选）MUST 与 Rust 真源逐字零漂移且客户端正负向类型检查全绿通过
