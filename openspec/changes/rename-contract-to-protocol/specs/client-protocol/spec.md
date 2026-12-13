# Spec Delta

## MODIFIED Requirements

### Requirement: 公开协议版本化 JSON Schema 单一真源导出与防漂移门禁

`auriga-protocol` MUST 作为唯一真源在测试与导出阶段生成覆盖公开客户端共享协议全部顶层入口类型（`ClientFrame`、`ServerFrame`、`CommandPayload`、`CommandResponse`、`WatchState`、`AttentionDigestPlaintext`、`ContractErrorCategory` 及关联传输结构）的版本化 JSON Schema 资产至 `schemas/protocol/v1/auriga-protocol.v1.schema.json`，并配套发布多语言移动端/推送中继接入对接说明；Schema 生成逻辑及元数据注解库（`schemars`）MUST 严格限定在开发测试期启用，绝不引入 `auriga-protocol` 生产运行时依赖；契约自动化测试 MUST 在未显式设置更新环境变量的默认模式下执行 Rust 真源输出与仓储 Schema 文件的逐字零漂移校验，同时核验 `v1` 线上典型消息样本相对导出 Schema 的结构覆盖一致性。

#### Scenario: 公开协议 JSON Schema 导出逐字一致、样本兼容校验及生产零新依赖

- **WHEN** 在默认校验模式下运行 `crates/protocol` 单元测试与跨仓库依赖规则检查（未设置 `AURIGA_UPDATE_JSON_SCHEMA`），并校验 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 中的 `$defs`、所有顶层帧变体及 `AttentionDigestPlaintext` 定义与 `crates/protocol/tests/fixtures/v1/wire_samples.json` 样本结构及 `crates/protocol/Cargo.toml` 依赖清单时
- **THEN** 测试从当前 `auriga-protocol` 类型实时渲染的规范 JSON Schema 文本 MUST 与仓内已提交的 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字完全一致；Schema MUST 完整覆盖全部强类型指令、全部 `ServerFrame` / `WatchState` 与 `AttentionDigestPlaintext` 结构且正确兼容 `v1` 线上 JSON 样本；`auriga-protocol` 生产 `[dependencies]` MUST 保持零新增外部运行时依赖，全工作区依赖图与许可证策略 MUST 通过合规校验

### Requirement: 结构化文件 Diff（Blob 旁路引用）与 Token 缓存遥测时间线契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `FileDiff` 与 `TurnUsage`（保留 `#[serde(other)] Unknown`），并在 `TimelineDelta` 与 `TimelineHistoryItem` 中向后兼容增加可选 `fileDiff`（含 `path`、`kind`、`movePath`、`byteLen`、`preview`、`truncated`、`diffBlobId`）与 `turnUsage`（含 `last`、`total` 与 `modelContextWindow`）字段；`FileDiffPayload` MUST 约束预览上限并通过 `diffBlobId` 旁路完整补丁，同步更新 `wire_samples.json` 与 `@auriga/contract-client` TypeScript 契约。

#### Scenario: Diff 与 Token 遥测往返、旧版样本兼容及 TypeScript 契约零漂移

- **WHEN** 编解码包含 `FileDiff`（带受限预览与 `diffBlobId`）与 `TurnUsage`（含 `cachedInputTokens` 与未知 `FileDiffChangeKind::Unknown`）的 `TimelineDelta` / `TimelineHistoryItem`、回归校验全部 `crates/protocol/tests/fixtures/v1/wire_samples.json` 样本，并运行 `ts_bindings` 漂移检测与 `npm run check:web`（含 `clients/tests/contract-types.test.ts` 正负向 `// @ts-expect-error` 类型断言）时
- **THEN** 新增时间线载荷 MUST 精确无损往返且省略新字段时从 JSON 中隐去（旧版样本 100% 兼容）；`clients/packages/contract-client/src/generated/contract.ts` 与 `@auriga/contract-client` 导出 MUST 与 Rust 契约逐字一致，错误参数或响应类型误配 MUST 在 TypeScript 编译期触发类型错误且零新增外部运行时依赖

### Requirement: 扩展驱动交互/模态能力矩阵与声明式会话/轮次选项契约

共享协议 MUST 为 `HarnessCapabilities` 增补 `supportsInteractiveApproval`、`supportsElicitation`、`supportsNativeResume`、`supportsExternalSessions`、`supportsExternalPreview`、`supportsImageAttachments` 与 `optionDescriptors`，新增 `SessionOptionScopeWire`（`session` / `turn` / `Unknown`）及选项描述结构体，为 `SessionCreateParams`/`SessionConfigUpdateParams`/`SessionSummary` 增加 `sessionOptions`、为提示参数增加 `turnOptions`，保持 `46` 闭合指令变体、`Debug` 脱敏及 TS/Schema 零漂移。

#### Scenario: 新增能力位与扩展选项契约的 v1 前向兼容、敏感脱敏及 46 变体零漂移导出

- **WHEN** 构造并编解码：（1）携带完整 6 个能力布尔位与覆盖 `session`/`turn` 双作用域（含带候选项枚举与自由文本、带/不带默认值）的 `HarnessCapabilities`、`SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary`、`SessionPromptParams` 与 `ExternalSessionPromptParams`；（2）省略全部新增字段及包含未知 `SessionOptionScopeWire` 枚举值的旧版与跨版本 `v1` JSON 样本；（3）包含敏感口令特征扩展选项值的结构体 `Debug` 文本检验；以及（4）在不设导出环境变量条件下执行 `auriga-protocol` TS/Schema 零漂移校验与前端正负向类型断言时
- **THEN** 全量新样本 MUST 按 `camelCase` 与 `snake_case` 规则无损往返且所有 `v1` `WireSample` 覆盖闭环；省略新字段的旧版样本 MUST 正常解码为 conservative 默认（新增布尔位全为 `false`、`optionDescriptors` 为空、`sessionOptions`/`turnOptions` 为空映射），未知 `SessionOptionScopeWire` MUST 安全退化为 `Unknown`；请求与摘要 `Debug` 输出 MUST 绝不泄露 `sessionOptions`/`turnOptions` 中的用户敏感值文本；生成的 `contract.ts` 与 `auriga-protocol.v1.schema.json`（闭合 `46` 个指令变体，其中 TS 中扩展选项字段保持向后兼容可选）MUST 与 Rust 真源逐字零漂移且客户端正负向类型检查全绿通过
