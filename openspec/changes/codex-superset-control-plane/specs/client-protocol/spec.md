## ADDED Requirements

### Requirement: `HarnessCapabilities` 能力协商契约与运行视图扩展

共享通信协议 MUST 定义强类型 `HarnessCapabilities` 结构（包含 `driverTrack`、`supportsEffort`、`supportedEfforts`、`supportsSteer`、`supportsFork`、`supportsRevert`、`supportsReview`、`supportsStructuredDiff`、`supportsUsageTelemetry`），并以向后兼容的可选/默认反序列化方式挂接至 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 与 `SessionCreatedResult`，向客户端客观声明当前节点与会话实际生效的原生或 ACP 能力边界。

#### Scenario: 能力清单向后兼容往返与旧版样本解码

- **WHEN** 分别构造携带完整 `HarnessCapabilities` 的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`、`SessionCreatedResult` 样本以及省略 `capabilities` 字段的旧版 `v1` JSON 样本执行 `serde_json` 编解码往返时
- **THEN** 新版样本 MUST 按 `camelCase` 精确无损往返序列化所有能力布尔标记与受支持的 `effort` 列表；省略 `capabilities` 的旧版样本 MUST 正常解码并回填保守的不可用默认能力视图而不失败

### Requirement: 会话超集控制指令与原生反馈响应契约

共享通信协议 MUST 为已有 `session_prompt` / `external_session_prompt` 向后兼容增加可选 `effort` 字段，并在 `CommandPayload` / `CommandResponse` 中新增五组（含 `session_steer`、`session_fork`、`session_revert`、`session_review`）强类型指令与对应响应（含 `SessionSteeredResult`、`SessionForkedResult`、`SessionRevertedResult { sessionId, generation, revertedToTurnIndex, filesystemUnchanged }` 与 `SessionReviewStartedResult`），同时定义结构化 `ReviewTargetWire` 审查目标联合与脱敏调试边界。

#### Scenario: 超集指令、审查目标与省略新字段旧样本编解码

- **WHEN** 构造携带或省略 `effort` 的 `session_prompt` / `external_session_prompt` 样本、`session_steer`、`session_fork`、`session_revert`（显式携带 `filesystemUnchanged: true` 与新 `generation`）、覆盖四种目标（`uncommittedChanges`、`baseBranch`、`commit`、`custom`）的 `session_review` 样本及未知审查目标/非法参数样本执行序列化与反序列化校验时
- **THEN** 全部合法新指令与响应 MUST 精确携带 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返，旧版无 `effort` 样本 MUST 兼容解码；未知或非法指令参数 MUST 在反序列化阶段被拒绝（或非安全枚举按协议明确失败关闭）

### Requirement: 结构化文件 Diff（Blob 旁路引用）与 Token 缓存遥测时间线契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `FileDiff` 与 `TurnUsage`（保留 `#[serde(other)] Unknown`），并在 `TimelineDelta` 与 `TimelineHistoryItem` 中向后兼容增加可选 `fileDiff`（含 `path`、`kind`、`movePath`、`byteLen`、`preview`、`truncated`、`diffBlobId`）与 `turnUsage`（含 `last`、`total` 与 `modelContextWindow`）字段；`FileDiffPayload` MUST 约束预览上限并通过 `diffBlobId` 旁路完整补丁，同步更新 `wire_samples.json` 与 `@auriga/contract-client` TypeScript 契约。

#### Scenario: Diff 与 Token 遥测往返、旧版样本兼容及 TypeScript 契约零漂移

- **WHEN** 编解码包含 `FileDiff`（带受限预览与 `diffBlobId`）与 `TurnUsage`（含 `cachedInputTokens` 与未知 `FileDiffChangeKind::Unknown`）的 `TimelineDelta` / `TimelineHistoryItem`、回归校验全部 `crates/contract/tests/fixtures/v1/wire_samples.json` 样本，并运行 `ts_bindings` 漂移检测与 `npm run check:web`（含 `clients/tests/contract-types.test.ts` 正负向 `// @ts-expect-error` 类型断言）时
- **THEN** 新增时间线载荷 MUST 精确无损往返且省略新字段时从 JSON 中隐去（旧版样本 100% 兼容）；`clients/packages/contract-client/src/generated/contract.ts` 与 `@auriga/contract-client` 导出 MUST 与 Rust 契约逐字一致，错误参数或响应类型误配 MUST 在 TypeScript 编译期触发类型错误且零新增外部运行时依赖
