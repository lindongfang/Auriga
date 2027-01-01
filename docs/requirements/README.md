# 需求文档

功能需求文件按 `<id>-<slug>.md` 命名，状态使用 `Draft`、`Approved`、`Implemented`、`Verified`、`Released` 或 `Closed`。

每个需求在进入实现前，必须具备目标、非目标、约束、验收表、垂直切片和验证计划。需求文档当前均为 `Draft`。阶段 1 已开始实现，进展见[单节点接入验证记录](../verification/node-device-pairing-2027-01-01.md)。

## 需求索引

| ID | 文档 | 阶段 | 状态 | 摘要 |
| --- | --- | --- | --- | --- |
| 000 | [Auriga 产品总纲与三阶段边界](000-auriga-product-roadmap.md) | 总纲 | Draft | 统一 `ManagedSession` 底座、三阶段路线、全周期硬边界与已收敛架构索引 |
| 002 | [直接对话与远程多步骤审批](002-direct-session-and-remote-approval.md) | 阶段 1（V0.1） | Draft | 多 Windows 节点切换、Codex CLI 与 Pi 直接对话、工具级远程审批与断线续看 |
| 003 | [多 Harness 委派与有序群聊](003-multi-harness-collaboration.md) | 阶段 2（V0.2） | Draft | 单节点内多 Agent 并行协作、显式委派、有序群聊投递与 Git Worktree 隔离 |
| 001 | [流程编排](001-workflow-orchestration.md) | 阶段 3（V0.3） | Draft | 版本化模板、不可变 TaskPlan、DAG、并行/循环/审批与切入对话纠偏 |
