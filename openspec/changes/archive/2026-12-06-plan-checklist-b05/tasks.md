# Tasks

## 1. PlanChecklist 双轨映射与快照持久化实现

- [x] 1.1 WP1 扩展 `auriga-harness-driver` 解析 Codex `turn/plan/updated` 并实现脱敏 `Debug`，扩展 `auriga-control-plane` `HarnessStreamEvent::PlanChecklist`、`SessionActor` 回合稳定 `item_key` `Replace` 定序与 `16 KiB` 抗膨胀裁剪；完成判据：`cargo test -p auriga-harness-driver -p auriga-control-plane --locked` 全绿且覆盖脱敏与裁剪单测
- [x] 1.2 WP2 在 `auriga-transcript` 保持 v5 Schema 持久化 `PlanChecklistPayload`（同批/跨批 `Replace` 与 `is_complete` 联动、抗膨胀裁剪、L1 冷态豁免、`revert_session_turns` 迁移）并在 `HostSnapshotReadAdapter::query_history_page` 无损回读，补充 `TRNS-024` 集成测试；完成判据：`cargo test -p auriga-transcript --locked` 全绿
- [x] 1.3 WP3 在 `acp_backend.rs` 与 `codex_app_server_backend.rs` 映射双轨计划通知（含纯文本向后兼容、外部线程隔离与零内容泄漏），补充 `ACP-049` 端到端集成测试；完成判据：`cargo test -p auriga-host --locked` 与 `workspace_dependency_rules` 全绿且 `clients/*` / `crates/contract/*` 零改动

## 2. 集成验收与交付检视

- [x] 2.1 WP4 固定本地分支集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视；完成判据：`TRNS-024`、`ACP-049` 及全工作区检查通过、阻断问题闭环且精简摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/acp-driver/spec.md` 与 `openspec/specs/session-transcript/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-06-plan-checklist-b05/` 并修正相对链接层级与引用 → ③ 合并 `TRNS-024` 与 `ACP-049` 至对应长期测试套件 `testing/suites/session-transcript/tests.md` 与 `testing/suites/acp-driver/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
