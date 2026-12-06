# Design

## Context

当前工作区已合入 `C-01`（PR `#317`），`client-protocol` v1 包含 `41` 条强类型指令、`FileDiff` / `TurnUsage` 时间线模型、`ts-rs` TypeScript 绑定与 Draft 2020-12 JSON Schema 导出。为支撑基于 `docs/prototypes/auriga_agent.html` 的后续后端（`#305`–`#307`）与桌面前端（`#309`、`#312`、`#313`）并行开发，本变更严格遵循 `proposal.md` 边界：仅在 `auriga-contract` 冻结 `C-02`（Issue `#300`）全部新增契约类型与常量、同步生成 TS 与 JSON Schema 产物，并在 `auriga-control-plane` 预置占位路由与流合并透传。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-contract` 以纯加法向后兼容规则冻结 Issue `#300`（`C-02`）所需的任务清单（`PlanChecklist`）、多题提问卡（`ElicitationCard` 与 `elicitation_respond`）、工作区文件列表（`workspace_files_list`）及「内联 + Blob 自适应旁路」源码读取（`workspace_read_file`）契约，保持 `crates/contract/Cargo.toml` 零新增外部运行时依赖。
- 严格履行 `AGENTS.md` 脱敏与失败关闭要求：全部新增敏感结构体实现自定义脱敏 `Debug`；`ElicitationDecisionInput` 采用闭合安全裁决枚举，未知变体拒绝反序列化。
- 控制面准确设定 3 条新指令的 `CommandDurability`（`Persistent` vs `Ephemeral`）、准入权限范围（`SessionWriteToken` vs `ClientReadToken`）及 `CapabilityUnsupported` 占位保护，并在 `ingress/session.rs` 增量流合并中无损透传 `plan_checklist` 与 `elicitation_card`。
- 确保 `contract.ts`、`auriga-protocol.v1.schema.json`、`v1/wire_samples.json` 与 Rust 真源逐字零漂移同步，且既有前端调用点保持零 UI 重构、零回归。

**Non-Goals:**
- 不在本变更中实现 `PlanChecklist` / `ElicitationCard` 的底层 Harness 事件驱动映射、提问卡挂起等待状态机或 `transcript.db` SQLite 列持久化（归属 `#305`、`#306`）。
- 不在本变更中实现真实工作区文件系统遍历、Git diff 统计或 `auriga-blob` / `blobs/` 写入逻辑（归属 `#307`）。
- 不在本变更中开发或修改任何桌面工作台 UI 视图与样式（归属 `#309`、`#312`、`#313`）。
- 不修改 `control.db` 或 `transcript.db` 的 SQLite Schema 版本。

## Decisions

### 1. 协议常量、枚举与 DTO 冻结（`crates/contract/src/lib.rs`）

1. **工作区读取阈值常量**（同步导出至 `ts_bindings` → `contract.ts`）：
   - `pub const WORKSPACE_READ_FILE_MAX_BYTES: u64 = 512 * 1024;`（单文件逻辑上限 `512 KiB`）
   - `pub const WORKSPACE_READ_FILE_INLINE_MAX_BYTES: usize = 128 * 1024;`（`content` + 可选 `base_content` 合计 UTF-8 字节内联直返上限 `128 KiB`，为 JSON 转义与元数据预留安全余量，远低于 `MAX_CONTROL_FRAME_BYTES = 256 KiB`）

2. **单向只读任务规划清单（`PlanChecklist`）**：
   - `TimelineItemKind` 新增 `PlanChecklist`（`#[serde(rename_all = "snake_case")]` → `"plan_checklist"`；同步补入 `impl_open_enum_json_schema!(TimelineItemKind, ...)`）。
   - `PlanChecklistItemStatus`（`#[serde(rename_all = "snake_case")]` + `impl_open_enum_json_schema!`）：`Pending | InProgress | Completed | #[serde(other)] Unknown`。
   - `PlanChecklistItem`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug`）：
     - `pub id: String`
     - `pub text: String`（`Debug` 脱敏为 `"[REDACTED]"`）
     - `pub status: PlanChecklistItemStatus`
   - `PlanChecklistPayload`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug`）：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub title: Option<String>`（`Debug` 脱敏为 `self.title.as_ref().map(|_| "[REDACTED]")`）
     - `#[serde(default)] pub items: Vec<PlanChecklistItem>`
   - `TimelineDelta` 与 `TimelineHistoryItem` 各向后兼容新增：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub plan_checklist: Option<PlanChecklistPayload>`

3. **多子题结构化提问卡与 `elicitation_respond` 指令**：
   - `TimelineItemKind` 新增 `ElicitationCard`（`snake_case` → `"elicitation_card"`；同步补入 `impl_open_enum_json_schema!`）。
   - `ElicitationCardStatus`（`#[serde(rename_all = "snake_case")]` + `impl_open_enum_json_schema!`）：`Pending | Submitted | Cancelled | #[serde(other)] Unknown`。
   - `ElicitationOptionWire`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `label` 与 `description`）：
     - `pub id: String`
     - `pub label: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub description: Option<String>`
     - `#[serde(default)] pub recommended: bool`
   - `ElicitationQuestionWire`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `short_stem` 与 `prompt`）：
     - `pub id: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub short_stem: Option<String>`
     - `pub prompt: String`
     - `#[serde(default)] pub multi_select: bool`
     - `pub options: Vec<ElicitationOptionWire>`
   - `ElicitationQuestionAnswerWire`（`#[serde(rename_all = "camelCase")]`）：
     - `pub question_id: String`
     - `#[serde(default)] pub selected_option_ids: Vec<String>`
   - `ElicitationAnswerSnapshot`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `custom_note`）：
     - `#[serde(default)] pub answers: Vec<ElicitationQuestionAnswerWire>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub custom_note: Option<String>`
   - `ElicitationCardPayload`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug`）：
     - `pub elicitation_id: String`
     - `pub status: ElicitationCardStatus`
     - `pub questions: Vec<ElicitationQuestionWire>`
     - `#[serde(default)] pub allow_custom_input: bool`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub subagent_session_id: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub submitted_answer: Option<ElicitationAnswerSnapshot>`
   - `TimelineDelta` 与 `TimelineHistoryItem` 各向后兼容新增：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub elicitation_card: Option<ElicitationCardPayload>`
   - `ElicitationDecisionInput`（**闭合安全裁决枚举**，对齐同文件 `PermissionDecisionInput` 标签规则：`#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]`，无 `#[serde(other)]`，手写脱敏 `Debug` 隐匿 `custom_note`）：
     - `Submit { #[serde(default)] answers: Vec<ElicitationQuestionAnswerWire>, #[serde(default, skip_serializing_if = "Option::is_none")] custom_note: Option<String> }`
     - `Cancelled`
   - `ElicitationRespondParams`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 委托脱敏 `decision`）：
     - `pub session_id: String`
     - `pub elicitation_id: String`
     - `pub decision: ElicitationDecisionInput`
   - `ElicitationRespondedResult`（`#[serde(rename_all = "camelCase")]`）：
     - `pub session_id: String`
     - `pub elicitation_id: String`
     - `pub status: ElicitationCardStatus`
   - **取舍**：`ElicitationDecisionInput` 沿用 `PermissionDecisionInput` 同一内部标签组合风格（差异在于本指令采用 `tag = "kind"`、`kind: "submit" | "cancelled"`，而非外部枚举或宽松字符串），使安全裁决指令线格式保持规整，并利用闭合 `enum` 在反序列化阶段直接拒绝未知裁决。

4. **工作区只读文件列表与「内联 + Blob 旁路」源码读取契约**：
   - `WorkspaceFileChangeKind`（`#[serde(rename_all = "snake_case")]` + `impl_open_enum_json_schema!`）：`Added | Modified | Deleted | #[serde(other)] Unknown`。
   - `WorkspaceFilesListParams`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `path_prefix`）：
     - `pub session_id: String`
     - `#[serde(default)] pub changed_only: bool`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub path_prefix: Option<String>`
   - `WorkspaceFileEntryWire`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `path`）：
     - `pub path: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub change_kind: Option<WorkspaceFileChangeKind>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub additions: Option<u32>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub deletions: Option<u32>`
   - `WorkspaceFilesListResult`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 仅打印 `session_id`、`files_len`、`truncated`、`total_count`）：
     - `pub session_id: String`
     - `pub files: Vec<WorkspaceFileEntryWire>`
     - `pub truncated: bool`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub total_count: Option<u64>`
   - `WorkspaceReadFileParams`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `path`）：
     - `pub session_id: String`
     - `pub path: String`
     - `#[serde(default)] pub include_base: bool`
   - `WorkspaceReadFileResult`（`#[serde(rename_all = "camelCase")]`，手写脱敏 `Debug` 隐匿 `path`、`content`、`base_content`）：
     - `pub session_id: String`
     - `pub path: String`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub content: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub base_content: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub content_blob_id: Option<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub base_content_blob_id: Option<String>`
     - `pub is_binary: bool`
     - `pub exceeds_size_limit: bool`
     - `pub byte_len: u64`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub base_byte_len: Option<u64>`
   - **取舍（内联 vs Blob 旁路模式）**：与原型直返全文相比，若 `content` 与可选 `base_content` 合计 UTF-8 超过 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`128 KiB`）但单文件未超出 `WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`），协议要求服务端将 `content`/`base_content` 置 `None` 并通过 `content_blob_id`/`base_content_blob_id` 走既有的 `auriga-blob` / `/api/access/v1/blobs` 鉴权流读取，彻底消除 `512 KiB` 双文本突破 `MAX_CONTROL_FRAME_BYTES`（`256 KiB`）硬上限的风险。

5. **`CommandPayload` 与 `CommandResponse` 扩展（41 → 44）**：
   - `ElicitationRespond(ElicitationRespondParams)` ↔ `ElicitationRespond(ElicitationRespondedResult)`（`action: "elicitation_respond"`）
   - `WorkspaceFilesList(WorkspaceFilesListParams)` ↔ `WorkspaceFilesList(WorkspaceFilesListResult)`（`action: "workspace_files_list"`）
   - `WorkspaceReadFile(WorkspaceReadFileParams)` ↔ `WorkspaceReadFile(WorkspaceReadFileResult)`（`action: "workspace_read_file"`）

### 2. 自定义脱敏 `Debug` 矩阵

所有新增结构体均移除 `#[derive(Debug)]` 并显式实现 `fmt::Debug`（仅保留不含用户输入或路径的 `ElicitationQuestionAnswerWire` 与 `ElicitationRespondedResult` 使用 `#[derive(Debug)]`）：
- `PlanChecklistItem`：`id`、`text = "[REDACTED]"`、`status`。
- `PlanChecklistPayload`：`title = self.title.as_ref().map(|_| "[REDACTED]")`、`items`（元素各自已脱敏）。
- `ElicitationOptionWire`：`id`、`label = "[REDACTED]"`、`description = self.description.as_ref().map(|_| "[REDACTED]")`、`recommended`。
- `ElicitationQuestionWire`：`id`、`short_stem = self.short_stem.as_ref().map(|_| "[REDACTED]")`、`prompt = "[REDACTED]"`、`multi_select`、`options`。
- `ElicitationAnswerSnapshot`：`answers`、`custom_note = self.custom_note.as_ref().map(|_| "[REDACTED]")`。
- `ElicitationCardPayload`：`elicitation_id`、`status`、`questions`、`allow_custom_input`、`subagent_session_id`、`submitted_answer`。
- `ElicitationDecisionInput`：`Submit { answers, custom_note: custom_note.as_ref().map(|_| "[REDACTED]") }` / `Cancelled`。
- `ElicitationRespondParams`：`session_id`、`elicitation_id`、`decision`。
- `WorkspaceFilesListParams`：`session_id`、`changed_only`、`path_prefix = self.path_prefix.as_ref().map(|_| "[REDACTED]")`。
- `WorkspaceFileEntryWire`：`path = "[REDACTED]"`、`change_kind`、`additions`、`deletions`。
- `WorkspaceFilesListResult`：`session_id`、`files_len = self.files.len()`、`truncated`、`total_count`。
- `WorkspaceReadFileParams`：`session_id`、`path = "[REDACTED]"`、`include_base`。
- `WorkspaceReadFileResult`：`session_id`、`path = "[REDACTED]"`、`content = self.content.as_ref().map(|_| "[REDACTED]")`、`base_content = self.base_content.as_ref().map(|_| "[REDACTED]")`、`content_blob_id`、`base_content_blob_id`、`is_binary`、`exceeds_size_limit`、`byte_len`、`base_byte_len`。

### 3. 控制面准入、幂等分类与时间线流合并透传（`crates/control-plane`）

1. **命令幂等持久级别（`domain/ops.rs`）**：
   - `CommandPayload::ElicitationRespond(_)` → `CommandDurability::Persistent`（用户裁决涉及会话写入与状态变更）。
   - `CommandPayload::WorkspaceFilesList(_)` | `CommandPayload::WorkspaceReadFile(_)` → `CommandDurability::Ephemeral`（纯只读查询，不占用 `control.db` 写锁）。
2. **统一准入路由与占位保护（`app/mod.rs`）**：
   - `CommandPayload::ElicitationRespond` 经 `dispatch_session_write_command` 强制校验 `SessionWriteToken`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`），占位方法 `elicitation_respond` 返回 `Err(ContractErrorCategory::CapabilityUnsupported)`。
   - `CommandPayload::WorkspaceFilesList` 与 `CommandPayload::WorkspaceReadFile` 经 `dispatch_admin_or_read_command` 分发并强制校验 `grant.read_token()`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`），占位方法 `workspace_files_list` 与 `workspace_read_file` 返回 `Err(ContractErrorCategory::CapabilityUnsupported)`。
3. **时间线增量流原位合并透传（`ingress/session.rs`）**：
   - 在 `AnchorMeta` 中补充 `plan_checklist: Option<PlanChecklistPayload>` 与 `elicitation_card: Option<ElicitationCardPayload>`（沿用同文件中 `prompt_status` 的显式合并语义：`DeltaMergeMode::Replace` 时直接使用 `delta` 新值覆盖，其余模式采用 `delta_field.or(prev_field)`）。
   - `crates/transcript` 与其余 crate 中的 `TimelineDelta` / `TimelineHistoryItem` 字面量构造补齐 `plan_checklist: None`、`elicitation_card: None`，不改动 `transcript.db` SQLite 表结构。

### 4. 跨端生成产物、样本与前端最小兼容适配

- `crates/contract` 更新 `ts_bindings` 与 `json_schema` 导出测试（闭合指令与响应变体总数均断言 `44`），刷新 `clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `schemas/protocol/v1/README.md`，追加 `crates/contract/tests/fixtures/v1/wire_samples.json` 兼容样本（包含 `PlanChecklist`、`ElicitationCard`、`elicitation_respond`、`workspace_files_list` 及 `workspace_read_file` 内联与 `blobId` 旁路双样本）。
- `clients/apps/desktop-workbench/src/workbench/mock-transport.ts` 在本地与远程两处命令路由 `switch (command.action)` 中均为 3 条新指令补充 `capability_unsupported` 占位分支；`clients/tests/contract-types.test.ts` 新增正负向编译期类型断言；严禁修改桌面 UI 布局、组件结构或样式文件。

## Risks / Trade-offs

- [`TimelineDelta` 与 `TimelineHistoryItem` 结构体字面量分散在控制面、记录库与集成测试中] → 借助 `cargo test --workspace --all-targets` 编译器穷举检查一次性定位并补齐 `plan_checklist: None` / `elicitation_card: None`，不修改持久化数据库 Schema。
- [主工作区 `D:\Project\Auriga` 存在用户未提交的 `workbench-shell-f01` 样式与组件修改] → 本变更全部在 `.worktrees/contract-workbench-c02` 独立工作树与 `feat/contract-workbench-c02` 分支内执行，完全隔离于主工作区，严禁触碰主工作区文件或执行 `git push`。
