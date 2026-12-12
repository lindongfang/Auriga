# Proposal: 新增多题提问卡、只读任务清单与内联+Blob工作区源码读取协议契约（C-02）

## Why

基于封板桌面工作台原型（`docs/prototypes/auriga_agent.html`），本变更作为 **Wave 0 契约先行单（2/2，对应 GitHub Issue `#300`）**，仅在 `auriga-contract`、`@auriga/contract-client` 与 `auriga-control-plane` 占位路由层冻结单向只读任务清单（`PlanChecklist`）、多子题结构化提问卡（`ElicitationCard` 及 `elicitation_respond` 指令）以及严守 `256 KiB` 控制帧硬上限的工作区只读文件树（`workspace_files_list`）与「内联 + Blob 自适应旁路」源码读取（`workspace_read_file`）契约，为后续后端（`#305`–`#307`）与桌面前端（`#309`、`#312`、`#313`）全面并行研发解锁完整类型真源。

## Success Criteria

- **SC1（单向只读任务清单契约）**：在 `TimelineItemKind` 新增 `PlanChecklist` 变体（保留 `#[serde(other)] Unknown` 兜底），新增 `PlanChecklistItemStatus`（`Pending | InProgress | Completed | Unknown`）、`PlanChecklistItem`（`id`、`text`、`status`，脱敏隐匿 `text`）与 `PlanChecklistPayload`（`title`、`items`，脱敏隐匿 `title`），并在 `TimelineDelta` 与 `TimelineHistoryItem` 上以向后兼容可选字段 `planChecklist` 承载；时间线流原位合并（`ingress/session.rs`）无损透传该载荷。
- **SC2（多子题结构化提问卡与单次裁决指令契约）**：在 `TimelineItemKind` 新增 `ElicitationCard` 变体；新增 `ElicitationCardStatus`（`Pending | Submitted | Cancelled | Unknown`）、`ElicitationOptionWire`、`ElicitationQuestionWire`（支持 `1..N` 多子题，含 `id`、`shortStem`、`prompt`、`multiSelect`、`options`）、`ElicitationQuestionAnswerWire`、`ElicitationAnswerSnapshot` 与 `ElicitationCardPayload`（含 `elicitationId`、`status`、`questions`、`allowCustomInput`、`subagentSessionId` 与冻结回显的 `submittedAnswer`），并在 `TimelineDelta` 与 `TimelineHistoryItem` 扩展可选字段 `elicitationCard`；新增 `CommandPayload::ElicitationRespond(ElicitationRespondParams)` / `CommandResponse::ElicitationRespond(ElicitationRespondedResult)`，要求 `SessionWriteToken`、`Persistent` 幂等分类及控制面 `CapabilityUnsupported` 占位保护；`ElicitationDecisionInput` 采用闭合安全裁决枚举（无 `#[serde(other)]` 兜底，未知变体反序列化失败关闭）。
- **SC3（严守 `256 KiB` 硬上限的工作区只读文件列表与「内联 + Blob 旁路」源码读取契约）**：新增 `WORKSPACE_READ_FILE_MAX_BYTES = 512 * 1024`（`512 KiB`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES = 128 * 1024`（`128 KiB`）协议常量并导出至 TS；新增 `CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams)` → `WorkspaceFilesListResult`（含 `WorkspaceFileEntryWire`、`WorkspaceFileChangeKind { Added | Modified | Deleted | Unknown }`、`additions`/`deletions` 与 `truncated: bool`）及 `CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams)` → `WorkspaceReadFileResult`（支持小载荷 `<= 128 KiB` 内联直返 `content`/`baseContent` 与 `<= 512 KiB` 大载荷旁路返回只读 `contentBlobId`/`baseContentBlobId` 混合模式，携带 `isBinary`、`exceedsSizeLimit`、`byteLen`、`baseByteLen`）；控制面将其归类为 `Ephemeral` 只读指令并强制校验 `ClientReadToken`（拒绝 `LocalAdmin` 与 `RemoteNotifier`），后端就绪前返回 `CapabilityUnsupported`。
- **SC4（脱敏 `Debug`、向后兼容与跨端生成零漂移）**：全部含工作区路径、任务正文/标题、提问选项/题干/用户补充说明或文件源码正文的请求、响应与时间线结构体均实现自定义脱敏 `Debug`（严禁出现明文路径、源码内容、标题或自由文本回答）；`crates/contract` 往返编解码、旧版省略字段兼容、`v1/wire_samples.json`（覆盖内联与 `blobId` 旁路双模式样本）全部通过；`clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`（`44` 个闭合 `CommandPayload` 变体）与 `clients/tests/contract-types.test.ts` 正负向类型断言零漂移通过，且 `crates/contract` 保持零新增运行时依赖、桌面工作台保持零 UI 重构。

## What Changes

- **协议契约真源（`crates/contract/src/lib.rs`）**：
  - 新增工作区读文件阈值常量（`WORKSPACE_READ_FILE_MAX_BYTES = 524_288`、`WORKSPACE_READ_FILE_INLINE_MAX_BYTES = 131_072`）；
  - 扩展 `TimelineItemKind`（新增 `PlanChecklist`、`ElicitationCard`）、`TimelineDelta` 与 `TimelineHistoryItem`（新增 `#[serde(default, skip_serializing_if = "Option::is_none")]` 的 `plan_checklist` 与 `elicitation_card`）；
  - 新增任务清单、多题提问卡与工作区只读文件树/源码读取相关结构体与枚举，并补齐自定义脱敏 `Debug` 与开放/闭合 JSON Schema 映射；
  - 扩展 `CommandPayload` 与 `CommandResponse`（`elicitation_respond`、`workspace_files_list`、`workspace_read_file`，总计由 `41` 增至 `44` 个强类型指令）；
  - 更新 `ts_bindings` 导出、`json_schema` 导出断言、`v1/wire_samples.json` 与单元测试。
- **控制面占位桩与流合并最小适配（`crates/control-plane`、`crates/transcript`、`crates/host`）**：
  - 在 `domain::ops::command_durability` 为 `ElicitationRespond` 分配 `Persistent`，为 `WorkspaceFilesList` / `WorkspaceReadFile` 分配 `Ephemeral`；
  - 在 `app::mod` 注册三条新指令的权限校验与 `CapabilityUnsupported` 占位路由；
  - 在 `ingress::session` 时间线增量流合并元数据中透传 `plan_checklist` 与 `elicitation_card`；
  - 补齐 `crates/control-plane`、`crates/transcript`、`crates/host` 中既有字面量构造（`plan_checklist: None`、`elicitation_card: None`）与控制面新指令单测（不修改 `control.db` / `transcript.db` 数据库 Schema）。
- **跨端类型生成、Schema 与前端兼容测试（`clients/`、`schemas/protocol/v1/`）**：
  - 重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json` 并更新 `schemas/protocol/v1/README.md`；
  - 在 `clients/tests/contract-types.test.ts` 补齐正负向类型断言，并最小化同步 `mock-transport.ts` 占位指令分支（零 UI 重构）。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 在 `TimelineItemKind`、`TimelineDelta` 与 `TimelineHistoryItem` 上向后兼容扩展 `PlanChecklist` 与 `ElicitationCard`，新增 `elicitation_respond`、`workspace_files_list`、`workspace_read_file` 三条强类型指令与内联+Blob 自适应源码读取契约，同步自定义脱敏 `Debug`、`v1` 样本、TypeScript 类型导出与 JSON Schema。

## Impact

- 受影响 Rust crate：`crates/contract`、`crates/control-plane`、`crates/transcript`、`crates/host`（仅新增字段默认值对齐）。
- 受影响前端资产：`clients/packages/contract-client/src/generated/contract.ts`、`clients/tests/contract-types.test.ts`、`clients/apps/desktop-workbench/src/workbench/mock-transport.ts`。
- 受影响 Schema 资产：`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`schemas/protocol/v1/README.md`。
- 不修改数据库 Schema 版本，不新增第三方运行或构建依赖，不开发或改动桌面工作台 UI 视图与样式。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#300`（`[C-02]`）规格说明与封板原型 `docs/prototypes/auriga_agent.html` 中只读任务清单（`ev-todo-main`）和多题提问卡（`ev-question-1`）交互字段，并已核对现有 `crates/contract/src/lib.rs` 中 `PermissionDecisionInput`（`#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]`）与 `FileDiffEntry` 脱敏 `Debug` 规范。
- **兼容性与存量基线核查**：已核查 `C-01`（PR `#317`）合入后的 `crates/contract`、`crates/control-plane`、`crates/transcript`、`openspec/specs/client-protocol/spec.md` 与 `testing/suites/client-protocol/tests.md`（现存 `PROT-001..PROT-032`，本变更用例从 `PROT-033` 起编）。无未确认的阻断性未知。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有 `auriga-contract` 单一真源（`ADR-0007`、`ADR-0008`、`ADR-0011`、`ADR-0025`）及控制面准入/脱敏基线，无需新增术语或 ADR。
