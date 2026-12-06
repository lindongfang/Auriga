## ADDED Requirements

### Requirement: 单向只读任务规划清单时间线契约

共享通信协议 MUST 在 `TimelineItemKind` 上向后兼容新增 `plan_checklist`（`PlanChecklist`）变体，并在 `TimelineDelta` 与 `TimelineHistoryItem` 上提供可选载荷 `planChecklist`（`PlanChecklistPayload { title?, items }`，含 `PlanChecklistItem { id, text, status }` 及非安全开放枚举 `PlanChecklistItemStatus { pending, in_progress, completed, unknown }`）；`PlanChecklistItem` 与 `PlanChecklistPayload` MUST 实现自定义脱敏 `Debug` 隐匿任务标题与条目文本，控制面增量流合并 MUST 无损透传 `planChecklist`。

#### Scenario: `PlanChecklist` 编解码、旧版省略兼容、脱敏 `Debug` 与流合并透传

- **WHEN** 编解码包含 `PlanChecklist`（覆盖 `pending`/`in_progress`/`completed` 与未知未来状态字符串）的 `TimelineDelta` 与 `TimelineHistoryItem`、反序列化省略 `planChecklist` 的旧版时间线 JSON、格式化输出 `PlanChecklistPayload` 的 `Debug` 文本，并经控制面时间线增量合并窗口处理连续 `Append` / `Replace` 帧时
- **THEN** 新载荷 MUST 按 `snake_case` 枚举与 `camelCase` 属性键无损往返且未知条目状态映射为 `PlanChecklistItemStatus::Unknown`，旧版省略样本 MUST 解码为 `plan_checklist == None`；`Debug` 输出 MUST 不包含 `title` 或条目 `text` 原文；控制面时间线流合并帧 MUST 完整保留最新 `planChecklist` 快照

### Requirement: 多子题结构化提问卡与单次裁决强类型指令契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `elicitation_card`，在 `TimelineDelta` 与 `TimelineHistoryItem` 提供可选 `elicitationCard`（`ElicitationCardPayload`，含 `1..N` 子题、`allowCustomInput`、`subagentSessionId`、开放状态 `ElicitationCardStatus` 与 `submittedAnswer`），并新增 `elicitation_respond` 指令；`ElicitationDecisionInput` MUST 拒绝未知裁决变体，含敏感文本的结构体 MUST 脱敏 `Debug`，控制面校验 `SessionWriteToken`、`Persistent` 并占位返回 `CapabilityUnsupported`。

#### Scenario: `ElicitationCard` 与 `elicitation_respond` 往返编解码、闭合裁决失败关闭、脱敏与控制面占位鉴权

- **WHEN** 编解码处于 `pending` 与 `submitted`（含 `submittedAnswer` 与 `customNote`）状态的 `ElicitationCardPayload`、编解码 `elicitation_respond`（覆盖 `submit` 与 `cancelled` 分支及未知裁决变体）、输出各结构体的 `Debug` 文本，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `elicitation_respond` 时
- **THEN** 合法多题卡片与裁决请求 MUST 无损往返且省略 `elicitationCard` 的旧版时间线 JSON 正常解码为 `None`；未知 `ElicitationDecisionInput` 变体 MUST 反序列化失败关闭；所有 `Debug` 文本 MUST 不包含 `shortStem`、`prompt`、`label`、`description` 或 `customNote` 原文；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 占位调用 MUST 登记 `Persistent` 幂等分类并返回 `CapabilityUnsupported`

### Requirement: 严守 `256 KiB` 硬上限的工作区文件列表与内联加 Blob 源码读取契约

共享通信协议 MUST 导出 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`），新增 `workspace_files_list` 与 `workspace_read_file`（支持 `<= 128 KiB` 内联与 `<= 512 KiB` 转只读 Blob 旁路，含二进制/超限与字节数元数据）；敏感结构体 MUST 脱敏 `Debug`，控制面归类 `Ephemeral`、校验 `ClientReadToken` 并占位返回 `CapabilityUnsupported`，同步零漂移导出 TS、JSON Schema（`44` 变体）与 `v1` 样本。

#### Scenario: 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移

- **WHEN** 编解码 `workspace_files_list`（含变更统计、`Unknown` 变更类型与 `truncated: true`）和 `workspace_read_file`（分别覆盖内联模式样本与 `blobId` 旁路模式样本，及 `exceedsSizeLimit: true` / `isBinary: true` 状态）、输出全部请求/响应 `Debug` 文本、以四类身份调用控制面占位接口，并运行无更新环境变量的 `ts_bindings`、`json_schema`、`v1/wire_samples.json` 全量回归与前端正负向类型断言时
- **THEN** 全部合法请求/响应与 `v1` 双模式样本 MUST 无损往返；`Debug` 输出 MUST 隐匿所有工作区路径、`pathPrefix`、`content` 与 `baseContent`；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 占位调用 MUST 归类为 `Ephemeral` 并返回 `CapabilityUnsupported`；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `44` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致且前端正负向编译断言零错误通过
