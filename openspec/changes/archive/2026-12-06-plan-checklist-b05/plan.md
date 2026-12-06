# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 实现并完成子包自测闭环，集成后由独立 `tester` 验收、独立 `reviewer` 检视。
- 隔离：`tester`/`reviewer` 不继承 `coder` 开发对话；本变更全部开发与验证在独立 worktree `D:/Project/Auriga/.worktrees/b05-plan-checklist`（分支 `feat/b05-plan-checklist`）内完成，与主工作区及其他并行单物理隔离。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change plan-checklist-b05` 与 `npm run check:spec` 通过后，按绑定 `[Lens-Contract]` 与 `[Lens-Security]` 靶点审阅方案与用例并完成受控两步收敛）；② 集成交付（本地分支固定单一 Git `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1`（`crates/harness-driver` 与 `crates/control-plane`）、`WP2`（`crates/transcript` 与 `crates/host/src/snapshot_adapter.rs`）与 `WP3`（`crates/host/src/harness_adapter/drivers/`）的跨包接口已在 `design.md` 冻结，但 `WP3` 编译依赖 `WP1` 的 `CodexTurnPlanStep` / `HarnessStreamEvent::PlanChecklist` 导出与 `WP2` 的 `StoredTimelineItem::plan_checklist`；因此按 `WP1` → `WP2` → `WP3` 顺序在单一工作分支串行推进并最后汇总进入 `WP4` 集成交付门禁。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 `auriga-harness-driver` 解析 Codex `turn/plan/updated`（含脱敏 `Debug`），扩展 `auriga-control-plane` `HarnessStreamEvent::PlanChecklist`、`SessionActor` 回合稳定 `item_key` `Replace` 投射与 `16 KiB` 单帧抗膨胀预算裁剪 | none | coder | `crates/harness-driver/src/engines/codex_app_server/protocol.rs`, `crates/harness-driver/src/engines/codex_app_server/mod.rs`, `crates/harness-driver/src/lib.rs`, `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/domain/session_hub.rs` | Codex `turn/plan/updated` 脱敏解析与 `SessionActor` `PlanChecklist` 串行定序映射及单测 | `cargo test -p auriga-harness-driver -p auriga-control-plane --locked` |
| WP2 | 在 `auriga-transcript` 保持 v5 Schema 持久化 `PlanChecklistPayload`（同批/跨批 `Replace` 与 `is_complete` 联动、抗膨胀裁剪、L1 冷态豁免、`revert_session_turns` 迁移）并在 `HostSnapshotReadAdapter::query_history_page` 无损回读，覆盖 `TRNS-024` | none | coder | `crates/transcript/src/compaction.rs`, `crates/transcript/src/lib.rs`, `crates/transcript/src/store.rs`, `crates/transcript/tests/plan_checklist_persistence.rs`, `crates/host/src/snapshot_adapter.rs` | `PlanChecklist` 快照持久化、防膨胀裁剪、冷态兼容、回退还原与 `TRNS-024` 集成测试 | `cargo test -p auriga-transcript --locked` |
| WP3 | 在 `acp_backend.rs` 与 `codex_app_server_backend.rs` 映射双轨计划通知（含无条目纯文本向后兼容、外部线程隔离与全链路零泄漏），构建双轨到快照回读端到端集成测试覆盖 `ACP-049` | WP1, WP2 | coder | `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/tests/plan_checklist_dual_track.rs` | 双轨计划通知统一投射实现与 `ACP-049` 端到端集成测试 | `cargo test -p auriga-host --locked` |
| WP4 | 在受测集成 `commit SHA` 执行独立 `tester`（`TRNS-024`、`ACP-049` 与全量测试）与独立 `reviewer` 交付检视，达成双门禁收敛闭环 | WP1, WP2, WP3 | tester, reviewer | `openspec/changes/plan-checklist-b05/plan.md`, `openspec/changes/plan-checklist-b05/tasks.md` | 受测集成 `commit SHA`、独立验收报告、检视收敛轨迹与归档收尾 | `cargo test --workspace --all-targets --locked`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结 `harness-driver` 协议扩展与 `control-plane` `HarnessStreamEvent::PlanChecklist` 上下游接口 | `cargo test -p auriga-harness-driver -p auriga-control-plane --locked` |
| 2 | WP2 | 完成 `transcript` 持久化、`compaction` 裁剪与 `snapshot_adapter.rs` 读取映射 | `cargo test -p auriga-transcript --locked` |
| 3 | WP3 | 接入双轨驱动事件映射并跑通 `SessionActor` + `TranscriptStore` + `SnapshotReadAdapter` 闭环 | `cargo test -p auriga-host --locked` |
| 4 | WP4 | 锁定单一集成 `commit SHA` 执行全量工程检查、独立 `tester` 验收与独立 `reviewer` 门禁 | 全量 Rust 编译/Clippy/单测/DocTest/依赖门禁与 `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change plan-checklist-b05` 与 `npm run check:spec`（`.worktrees/b05-plan-checklist`） | OpenSpec 6 产物结构、双向绑定与 100% 需求场景覆盖全绿 |
| PV2 | `cargo test -p auriga-transcript --locked`（`.worktrees/b05-plan-checklist`） | 覆盖 `TRNS-024` 全部断言与存量 `TRNS-*` 零回归 |
| PV3 | `cargo test -p auriga-host --locked`（`.worktrees/b05-plan-checklist`） | 覆盖 `ACP-049` 双轨映射、外部线程隔离、日志零泄漏与 `workspace_dependency_rules` 依赖门禁 |
| PV4 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --all-targets --locked`、`cargo test --workspace --doc --locked`（`.worktrees/b05-plan-checklist`） | 全工作区零警告零失败；`git diff origin/main -- clients/ crates/contract/` 为空 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例审阅） | 独立 `reviewer` | `[Lens-Contract]` `[Lens-Security]`：核查 Codex `turn/plan/updated` 与 ACP `plan`/`plan_update` 线格式兼容、单帧 `16 KiB` 抗膨胀边界、`transcript.db` v5 复用与 `is_complete` 状态覆写正确性、`Debug`/日志脱敏、依赖方向隔离及 `tests.md` 覆盖真伪 | `verify-suite.mjs --change plan-checklist-b05` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> passed`（`blocker=0, major=0, minor=1`；`verify-suite.mjs` 与 `check:spec` 全绿；`F-B05-PRE-01` null 容错建议已纳入 `design.md`） |
| 集成交付门禁（受测 `commit SHA`） | 独立 `reviewer` | `[Lens-Contract]` `[Lens-Security]`：核查受测 `commit SHA` `git diff`、全链路脱敏不变量、未绑定线程隔离、Red Check 证据、入库测试真实性与零 `clients/*` 越界 | 全部有效高危问题达成两步收敛闭环且 `tester` 必需项通过 | passed | `77d99fbd401964ce07b583e224a8db6c16db3ae9`：`R1 -> passed`（`blocker=0, major=0, minor=2`）；独立 `tester` 实测 `TRNS-024`、`ACP-049`（原编号 `ACP-042`）及全套门禁全部通过 |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: 本原子单（Issue #305 / B-05）仅负责后端双轨驱动计划通知映射与 transcript.db 本地展示快照持久化，严守并行边界零改动任何 clients/* 前端 UI 或交互壳层（前端展示由后续 #312 F-04 与 #311 F-05 承接）。
alternative_checks:
  - TRNS-024：验证 PlanChecklist 快照落盘、同批与跨批同 anchor_seq Replace 原位合并、is_complete 随快照更新、抗膨胀上限裁剪、L1 冷态压缩豁免兼容、revert_session_turns 迁移与 HostSnapshotReadAdapter 分页回读
  - ACP-049：验证标准 ACP 与原生 Codex 双轨进程级计划通知解析、外部线程隔离、SessionActor 按回合稳定 item_key Replace 投射、全链路 Debug/日志脱敏及 workspace_dependency_rules 依赖门禁
  - 全工作区 cargo fmt、cargo clippy --workspace --all-targets、cargo test --workspace --all-targets 及 cargo test --workspace --doc 回归通过
```

## Risks

- 旧版或简化 ACP 服务端可能发送无结构化 `entries` 的纯文本 `sessionUpdate: "plan"` 通知：无条目数组且非 Markdown checklist 时保留回退 `ReasoningBlock` 路径，防止破坏存量行为。
- 同一 `anchor_seq` 先后从全完成态更新为新增未完成项时若沿用 SQLite `MAX(is_complete)` 会导致完成状态粘滞失真：在 `upsert_single_anchor_event` 与 `merge_into_batch` 对 `(PlanChecklist, Replace)` 显式覆写为最新快照的 `is_complete`。
- `auriga-control-plane` 与 `auriga-transcript` 在依赖图上严禁相互依赖：两处各自维持统一口径的 `PlanChecklist` 预算常数与有界裁剪纯函数。

## Handoff

- 目标工作目录：`D:/Project/Auriga/.worktrees/b05-plan-checklist`（分支 `feat/b05-plan-checklist`）
- 规范与设计输入：`openspec/changes/plan-checklist-b05/{proposal.md,specs/,design.md,tests.md,plan.md,tasks.md}`
- 验收与检查入口：`cargo test --workspace --all-targets --locked`、`cargo test --workspace --doc --locked`、`npm run check:spec`

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-B05-PRE-01 | 编码前独立 `reviewer` | minor | pre-code | `TurnPlanUpdatedWire.plan` 与 `CodexTurnPlanStep.{step,status}` 建议容忍显式 JSON `null` 防止断流 | `77d99fbd` | resolved | 已在 `design.md` 与 `protocol.rs`（`deserialize_null_default`）落地并单测验证 |
| F-B05-REV-01 | Gate 2 独立 `reviewer` | minor | `77d99fbd` | `acp_backend.rs:2562` 非结构化纯文本回退 `ReasoningBlock` 仅匹配 `"plan"` 未含 `"plan_update"`（真实旧版 `[PI_PLAN_CHECK]` 仅用 `"plan"`） | `f98ad692` | resolved | 已补充 `"plan_update"` 纯文本回退至 `ReasoningBlock` 并新增单测 `acp_042_plain_text_plan_update_falls_back_to_reasoning_block` 回归通过 |
| F-B05-REV-02 | Gate 2 独立 `reviewer` | minor | `77d99fbd` | `plan_checklist_dual_track.rs:330-349` 冗余读取同一 `mock_codex.pid` 变量 | `f98ad692` | resolved | 已清理冗余 `acp_pid` 校验，仅保留 `child_pid` 对 `mock_codex_app_server` 退出的真实校验并回归通过 |

## Verification Results

- 受测版本：`77d99fbd401964ce07b583e224a8db6c16db3ae9`（`feat/b05-plan-checklist`）
- 执行者与环境：独立 `openspec_tester` 于 `D:/Project/Auriga/.worktrees/b05-plan-checklist`（Windows 隔离临时目录；原始日志保存于被忽略目录 `` `testing/runs/plan-checklist-b05/` ``：`trns-024.log`、`control-plane-harness.log`、`acp-042.log`、`deps-and-clippy.log`、`spec-check.log`）
- 验证命令及退出码：
  - `cargo test -p auriga-transcript --test plan_checklist_persistence --locked`：exit `0`（`1 passed; 0 failed`）
  - `cargo test -p auriga-transcript --locked`：exit `0`（`34 passed; 0 failed`）
  - `cargo test -p auriga-control-plane acp_042_session_actor_plan_checklist --locked`：exit `0`（`1 passed; 0 failed`）与全量 `auriga-control-plane`（`71 unit + 14 doctests passed`）、`auriga-harness-driver`（`15 unit + 14 integration passed`）
  - `cargo test -p auriga-host --test mock_codex_app_server --test mock_acp_harness --test plan_checklist_dual_track --locked`：exit `0`（`3 passed; 0 failed`）；`acp_042_translate_update_to_preview` exit `0`（`1 passed`）；`m2_subagent_pi_e2e` exit `0`（`6 passed; 3 ignored` 既有关联外部探针/首屏基准）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：exit `0`（`8 passed; 0 failed`）；`cargo clippy --workspace --all-targets --locked -- -D warnings`：exit `0`
  - 集成 commit 前全工作区回归：`cargo fmt --all --check`（exit `0`）、`cargo test --workspace --all-targets --locked -- --test-threads=2`（exit `0`）、`cargo test --workspace --doc --locked`（exit `0`）
  - `node testing/suites/verify-suite.mjs --change plan-checklist-b05` 与 `npm run check:spec`：exit `0`
  - 修复 `F-B05-REV-01`/`F-B05-REV-02`（`f98ad692`）后补充回归：`cargo fmt --all --check`（exit `0`）、`cargo clippy --workspace --all-targets --locked -- -D warnings`（exit `0`）、`cargo test -p auriga-host acp_042_ --locked`（exit `0`，新增 `acp_042_plain_text_plan_update_falls_back_to_reasoning_block` 与全量 `acp_042` 均通过）、`plan_checklist_dual_track`（exit `0`，`3 passed`）、`m2_subagent_pi_e2e`（exit `0`，`6 passed; 3 ignored`）、`workspace_dependency_rules`（exit `0`，`8 passed`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRNS-024 | 独立 `tester` | `77d99fbd` | passed | `trns-024.log` 覆盖 v5 兼容、同批/跨批 `Replace` 与 `is_complete` 双向可逆、16 KiB/UTF-8 裁剪、L1 冷态豁免、`revert_session_turns` 迁移与 `HostSnapshotReadAdapter` 分页回读；注：持久化测试采用默认 `inline_offload_threshold_bytes`（未单列低外置阈值对照，但 `plan_checklist` 独立于 `text_delta` 落 `payload_json`） |
| ACP-049 | 独立 `tester` | `77d99fbd` | passed | `acp-042.log`、`control-plane-harness.log` 与 `deps-and-clippy.log` 覆盖 Codex/ACP 双轨解析、纯文本 `[PI_PLAN_CHECK]` 向后兼容、外部线程不重设 watchdog、`SessionActor` 稳定键定序、日志/Debug 零哨兵泄漏与依赖门禁（合入最新 `main` 时顺延编号为 `ACP-049`） |

- 未执行项与已知限制：`m2_subagent_pi_e2e` 中 3 个既有 `#[ignore]` 外部/性能用例保持未运行（与 B-05 无关）；`git diff origin/main..77d99fbd -- clients/ crates/contract/` 为空。
- 问题关闭依据：Gate 2 独立 `tester` 与独立 `reviewer` 均判定 `passed`（`blocker=0, major=0`），2 项 `minor`（`F-B05-REV-01`、`F-B05-REV-02`）已于 `f98ad692` 一并修复并通过补充回归。
