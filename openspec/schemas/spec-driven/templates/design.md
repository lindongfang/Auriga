# Design

## Context

<!-- 当前工程状态与前置约束；需求动机直接引用 proposal.md，不在此重复叙述。 -->

## Goals / Non-Goals

**Goals:**
<!-- 本次技术设计要达成的核心工程目标 -->

**Non-Goals:**
<!-- 明确排除在本次设计范围之外的内容 -->

## Decisions

<!-- 关键技术决策、取舍理由、备选方案对比，以及跨工作包冻结的协议 DTO、状态机或 SQLite Schema 契约（禁止在变更目录根下另建 *-contract.md 等额外文件）。 -->

## Risks / Trade-offs

<!-- 已知技术风险、权衡与对应缓解措施（[风险] → 缓解措施）。 -->

<!-- 按需增补章节（不适用时直接省略，无需保留空标题）：
## 出站启动参数与线缆 JSON 对照表
凡涉及 Harness 启动参数、配置透传、静态选路、生命周期或下行 RPC 的变更必填（须对照 `docs/architecture/backend/harness.md` 显式核验 Observed/Override 隔离与零隐式覆写）：
| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 子进程启动 | `["app-server", "--stdio"]`（或最小入口） | 仅含协议最小入口，严禁私加 `-c` / `--config` 等调优标志 |
| 新建会话 / 常规回合 / 恢复 | `model: null` / 省略未改项 | 观测态仅刷新 UI，未改维度严禁转化为下行覆写，恢复不回环 |

## Migration Plan
涉及部署步骤、存储/协议数据兼容迁移或回滚策略时必填。

## Open Questions
仅记录不影响当前规范与架构边界、可安全延后回答的非阻断未知项。
-->
