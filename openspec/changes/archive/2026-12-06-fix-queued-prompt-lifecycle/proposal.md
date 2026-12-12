# Proposal

## Why

当目标会话正处于活跃运行态（`active_run_id.is_some()`）时，客户端继续提交的提示词（及附件）会进入 `SessionActor` 共享队列排队，但若随后触发 `session_cancel`、前序回合 `Failed`、队首出队派发失败或宿主停机，排队提示词会被直接清空蒸发；同时 `ControlPlaneApp::session_prompt` 与 `external_session_prompt` 在入队前提前调用 `claim_for_session` 转正临时 `Blob`，导致队列被清空、队列已满拒绝或底层唤醒失败时产生无时间线引用的永久孤儿 `Blob`（对应 GitHub Issue #282）。

## Success Criteria

- **SC1（排队提示词不静默丢失）**：采用方案 A（排空终态留痕），活跃运行期入队成功且尚未派发给下行 Harness 的提示词，在触发 `session_cancel`、前序回合 `Failed`（含下行连接意外断开）、队首出队派发失败或宿主停机排空队列时，MUST 按 FIFO 顺序以明确的“排队已取消（未派发）”终态定序落入时间线并持久化至 `transcript.db`（正常排队等待时不提前发射时间线条目，避免与前序回合工具/审批 `anchorSeq` 交错）；硬删除会话时直接随会话清理全部快照与持久 `Blob`。
- **SC2（杜绝前置转正孤儿附件泄漏）**：将临时 `Blob` 的 `claim_for_session` 从 `ControlPlaneApp::session_prompt` / `external_session_prompt` 收口至 `SessionActor` 串行边界内，保证空提示词、熔断开启、队列已满拒绝及底层 `ensure_harness_ready` 失败时绝不提前转正临时 `Blob`；每条已写入 `session_blob_refs` 的排队附件均对应有效留痕时间线条目，并在后续硬删除会话时完整清理归零。
- **SC3（结构化协议与跨端零漂移）**：在 `auriga-contract` 以纯加法向后兼容扩展 `UserPromptStatus`（`CancelledQueued` 与 `#[serde(other)] Unknown`）及 `TimelineDelta` / `TimelineHistoryItem` 的可选 `prompt_status` 字段（常规已派发条目省略序列化），同步更新 TypeScript 契约、版本化 JSON Schema、`v1` 样本与快照持久化还原链路。
- **SC4（桌面工作台安全呈现）**：`@auriga/contract-client` 投影器准确透传 `promptStatus`；桌面端 `MessageCard` 以零 `innerHTML` 展示“已取消（未派发）”状态徽章及区分样式并完整保留用户原始正文，通过 Chromium 与 WebKit 双内核验证。

## What Changes

- **协议契约（`auriga-contract`）**：新增开放枚举 `UserPromptStatus`（`CancelledQueued`、`Unknown`），在 `TimelineDelta` 与 `TimelineHistoryItem` 上新增向后兼容可选字段 `prompt_status`（`#[serde(default, skip_serializing_if = "Option::is_none")]`），同步导出至 `clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `v1` 线上样本。
- **展示快照（`auriga-transcript`、`auriga-host`）**：`StoredTimelineItem` 与读写路径透传 `prompt_status`（复用既有 `payload_json` 存储，维持 `transcript.db` v4 表结构无需升版），`HostSnapshotReadAdapter` 映射到 `TimelineHistoryItem`。
- **控制面编排与 `SessionActor`（`auriga-control-plane`）**：
  - 移除 `ControlPlaneApp::session_prompt` 与 `external_session_prompt` 的前置 `claim_for_session`；通过 `SessionHub::with_blob_lease` 将 `BlobLeasePort` 注入 `SessionActor` 串行边界。
  - 在 `SessionActor` 内，入队前先校验队满并原子认领附件；立即派发时先确保 Harness 就绪再认领附件；出队派发跳过二次认领。
  - 新增 `drain_queued_prompts_as_cancelled`，在 `handle_cancel`、`HarnessStreamEvent::Failed`、出队派发失败与 `handle_shutdown` 时按 FIFO 顺序将未派发排队项作为 `UserPrompt`（`prompt_status: Some(UserPromptStatus::CancelledQueued)`、`is_complete: true`）定序写入实时流与 `transcript.db`，并由 `reserved_turns_after_active` 避免取消后轮次索引冲突。
- **客户端内核与桌面端（`@auriga/contract-client`、`@auriga/desktop-workbench`）**：投影模型透传 `promptStatus`；`MessageCard` 渲染结构化取消排队状态徽章；更新 `mock-transport` 与 E2E 测试覆盖取消排队场景。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 扩展 `UserPromptStatus` 与 `TimelineDelta`/`TimelineHistoryItem` 可选 `promptStatus` 字段并同步 TS/JSON Schema 与 `v1` 样本。
- `session-execution`: 将临时附件认领收口至 `SessionActor` 串行边界，并在取消/失败/派发失败/停机排空队列时按序定序落盘未派发提示词终态。
- `desktop-workbench`: 时间线投影与 `MessageCard` 渲染支持 `cancelled_queued` 用户提示词状态徽章与原文保留。

## Impact

- 受影响 crate：`crates/contract`、`crates/transcript`、`crates/control-plane`、`crates/host`。
- 受影响前端包：`clients/packages/contract-client`、`clients/apps/desktop-workbench`、`clients/tests`。
- 受影响契约资产：`clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`crates/contract/tests/fixtures/v1/wire_samples.json`。
- 不引入任何新第三方依赖，不改动 `transcript.db` / `control.db` SQLite Schema 版本，不改变 `crates/host/tests/workspace_dependency_rules.rs` 依赖拓扑。

## Exploration

- **已确认方案选择（2026-12-05 用户明确确认）**：
  - 冻结采用 **方案 A（排空终态留痕）+ `SessionActor` 内收口附件认领**（不选入队即提前写时间线，以防止与前序回合后续事件 `anchorSeq` 交错；不选方案 B 延迟认领，以确保排队文本不静默丢失且无需新增跨表排队租约锁）。
  - 冻结采用 **结构化协议可选字段 `prompt_status` + 桌面端状态徽章**（不以污染用户正文文案替代结构化状态）。
  - 冻结在隔离 worktree 中推进完整 OpenSpec 产物、编码前门禁、实现测试、独立验收检视与原子四步归档。
- **术语与架构决策复核**：已核对 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本修复完全遵循既有 `SessionActor` 单一串行定序器、`TimelineEventStamp` 定序及 `BlobLeasePort` 依赖反转边界，无需新增术语或新 ADR。
