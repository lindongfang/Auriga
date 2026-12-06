# Proposal

## Why

承接协议契约 `C-02`（Issue `#300`），作为 Track B 后端原子单 `B-05`（Issue `#305`），当前需要补齐下行双轨驱动到展示快照库的 `PlanChecklist` 完整后端链路：将标准 ACP（`plan` / `plan_update`）与原生 Codex App Server（`turn/plan/updated`）推送的单向计划更新，统一收敛投射为单条原位覆盖的 `TimelineItemKind::PlanChecklist` 并持久化至 `transcript.db`，支撑后续桌面工作台时间线卡片（`#312` `F-04`）与输入坞任务进度条（`#311` `F-05`）的实时展示与冷启动历史分页回读。

## Success Criteria

原样保留用户需求边界、硬约束、非目标与编号可验证判据：

- **非目标与并行物理边界**：严禁修改任何 `clients/*` 文件与 `crates/contract/src/lib.rs`（`PlanChecklistPayload` 等协议契约已由 `C-02` 在 `main` 冻结）；不引入多端交互式反向修改计划接口，严格维持单向只读语义；不新增外部 crate 依赖。
- **SC1（双轨事件单向只读映射与回合稳定原位覆盖）**：标准 ACP（`plan` / `plan_update`）与原生 Codex App Server（`turn/plan/updated`）推送的计划更新 MUST 映射为统一的 `HarnessStreamEvent::PlanChecklist`，经控制面 `SessionActor` 按当前回合稳定 `item_key`（主会话 `t{turn_index}:plan`、子会话 `sub:{sub}:t{sub_turn}:plan`）以 `DeltaMergeMode::Replace` 投射为单条 `TimelineItemKind::PlanChecklist`，同一回合内多次更新复用相同 `anchor_seq` 原位覆盖且不提供反向写回接口，未绑定外部线程通知直接拦截丢弃。
- **SC2（`transcript.db` 持久化、合并防膨胀、冷态兼容与分页回读）**：`auriga-transcript` MUST 复用 `transcript.db` v5 架构（`CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`，不升版本）无损存取 `PlanChecklistPayload`；同一 `anchor_seq` 在同批合并窗内与跨批落盘多次 `Replace` 更新 MUST 原位覆写且不堆叠条目、`is_complete` 随最新快照精确更新；对超大清单强制执行单帧抗膨胀字节上限裁剪（`<= 16 KiB`、`<= 64` 条）；L1 冷态折叠豁免 `PlanChecklist` 且不破坏已落盘载荷；`revert_session_turns` 与 `HostSnapshotReadAdapter::query_history_page`（即 `session_history_page`）完整迁移并还原 `plan_checklist`。
- **SC3（全链路脱敏与零内容泄漏）**：`auriga-harness-driver` 新增的 `CodexTurnPlanStep` 与 `TurnPlanUpdated` 载荷 MUST 实现自定义脱敏 `Debug` 隐藏步骤正文与说明文本；双轨驱动解析、控制面事件流与存储层的日志和错误信息严禁泄漏计划标题或条目文本原文。
- **SC4（工程检查与依赖方向门禁）**：全工作区 `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --all-targets --locked`、`cargo test --workspace --doc --locked` 及 `workspace_dependency_rules`（`auriga-harness-driver` 零 `auriga-contract` 依赖、`auriga-control-plane` 与 `auriga-transcript` 互不依赖）全部通过。

## What Changes

- **`auriga-harness-driver`**：扩展 `CodexServerNotification::TurnPlanUpdated` 解析真实 `turn/plan/updated` 载荷（`explanation`、`plan: Vec<CodexTurnPlanStep>` 与兼容 `inProgress` / `in_progress` 及 `Unknown` 兜底的状态枚举 `CodexTurnPlanStepStatus`），新增结构体与通知变体均实现脱敏 `Debug` 隐匿计划文本。
- **`auriga-control-plane`**：在 `HarnessPort` 事件枚举 `HarnessStreamEvent` 新增 `PlanChecklist { subagent_session_id, payload }`；在 `SessionActor::handle_harness_event` 按主/子作用域稳定 `item_key` 以 `DeltaMergeMode::Replace` 发射 `TimelineItemKind::PlanChecklist`（附带单帧抗膨胀有界预算裁剪与 `is_complete` 计算）。
- **`auriga-transcript` 与 `auriga-host` 快照适配层**：在 `StoredTimelineItem`、批合并状态机（`PendingAnchor` / `ExistingAnchorState` / `MergedAnchorPayload`）及 `upsert_single_anchor_event` 中完整流转 `plan_checklist`（保持 v5 Schema，同批/跨批 `Replace` 覆写最新快照并联动更新 `is_complete`、施加抗膨胀裁剪兜底）；在 `HostSnapshotReadAdapter::query_history_page` 中真实还原 `item.plan_checklist`。
- **`auriga-host` 双轨驱动适配器**：
  - `acp_backend.rs`：拦截 `sessionUpdate: "plan" | "plan_update"`，支持标准 ACP v1 `entries`、v2 `plan_update` 扁平/嵌套 `plan` 对象、状态与文本别名解析、Markdown checklist 兜底与无结构纯文本向 `ReasoningBlock` 的安全回退，并在 `translate_update_to_preview` 中支持脱敏预览。
  - `codex_app_server_backend.rs`：在 `map_notification` 的 `TurnPlanUpdated` 分支校验 `thread_scope_for(thread_id)`（丢弃 `External`），映射为 `HarnessStreamEvent::PlanChecklist` 并保持日志零内容泄漏。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `acp-driver`: 补充标准 ACP（`plan` / `plan_update`）与原生 Codex App Server（`turn/plan/updated`）双轨单向只读任务规划清单映射、外部作用域隔离与脱敏保真行为约束。
- `session-transcript`: 补充 `PlanChecklistPayload` 快照原位持久化、同批/跨批 `Replace` 更新与 `is_complete` 联动、单帧抗膨胀预算上限、L1 冷态压缩豁免兼容以及 `revert_session_turns` / `query_turns_page_scoped` 无损回读契约。

## Impact

- **受影响 Crate 与文件**：
  - `crates/harness-driver/src/engines/codex_app_server/protocol.rs`、`crates/harness-driver/src/engines/codex_app_server/mod.rs`、`crates/harness-driver/src/lib.rs`
  - `crates/control-plane/src/ports/harness.rs`、`crates/control-plane/src/domain/session_hub.rs`
  - `crates/transcript/src/compaction.rs`、`crates/transcript/src/lib.rs`、`crates/transcript/src/store.rs`、`crates/transcript/tests/`
  - `crates/host/src/snapshot_adapter.rs`、`crates/host/src/harness_adapter/drivers/acp_backend.rs`、`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`、`crates/host/tests/`
- **物理边界保护**：零 `clients/*` 文件改动、零 `crates/contract/*` 文件改动、零 `control.db` / `transcript.db` Schema 版本号变更（沿用 `transcript.db` v5）、零新增外部依赖。
- **跨变更关系**：前置依赖已合入的 `C-02`（`#300` / `333fd782`）；下游支撑前端 `F-04`（`#312`）与 `F-05`（`#311`）。

## Exploration

- **基线核对**：`origin/main`（`333fd782`）已包含 `C-02` 冻结的 `TimelineItemKind::PlanChecklist`、`PlanChecklistPayload`、`PlanChecklistItem`、`PlanChecklistItemStatus` 以及控制面 `ingress/session.rs` 的增量流合并透传逻辑；`crates/host/src/snapshot_adapter.rs` 与 `crates/transcript/src/store.rs` 当前对 `plan_checklist` 仍处于 `None` 占位状态；`crates/harness-driver` 的 `TurnPlanUpdated` 仅解析 `thread_id`/`turn_id`；`codex_app_server_backend.rs` 中 `TurnPlanUpdated` 为空分支，`acp_backend.rs` 中 `"plan"` 当前统一落入 `ReasoningBlock`。
- **Schema 与架构取舍**：经检查 `crates/transcript/src/schema.rs` 与 `TRNS-022`（`user_version = 6` 只读拒启测试），沿用 v5 表结构将 `plan_checklist` 随 `TimelineDelta` JSON 存入 `transcript_events.payload_json`（与 `prompt_status` 同模式），无需升级至 v6 即可实现零迁移开销与完整向后兼容。
- **术语表复核**：对照 `docs/glossary.md`，复用“会话串行化执行体（SessionActor）”、“会话事件定序戳（TimelineEventStamp）”、“展示快照库（transcript.db）”语义，未引入冲突概念或新全局架构决策（不新增 ADR）。
