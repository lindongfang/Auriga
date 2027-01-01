# 模块边界建议验证

状态为 Superseded。节点自包含的最新核对见 `docs/verification/workflow-orchestration-2027-01-01.md`。

任务等级为 L3，因为本任务定义前台、节点、插件、调度器、工作区和多端远控的架构边界。

日期为 2026-12-31。

## 目标

根据当前技术选型和拓扑，形成一份可实现的 crate、应用入口、前端包和签名插件清单，并记录与现有本地优先拓扑之间的多端远控缺口。

## 已执行

| 检查 | 结果 | 证据 |
| --- | --- | --- |
| 读取技术选型 | PASS | `docs/decisions/001-auriga-technology-selection.md` |
| 读取拓扑设计 | PASS | `docs/architecture/auriga-topology.md` |
| Crate 边界决策 | PASS | `docs/architecture/auriga-crate-boundaries.md` |
| 逻辑模块文档 | PASS | `docs/architecture/auriga-module-boundaries.md` |
| 前后端架构文档 | PASS | `docs/architecture/auriga-frontend-backend.md` |
| 后端架构图 | PASS | `docs/architecture/auriga-backend.md` |
| 前端模块文档 | PASS | `docs/architecture/auriga-frontend-modules.md` |
| 前后端架构总览 | PASS | `docs/architecture/auriga-architecture.md` |
| 流程编排设计 | PASS | `docs/architecture/auriga-workflow-orchestration.md` |
| 架构索引更新 | PASS | `docs/architecture/auriga-local-first.md`、`docs/architecture/README.md` |
| Markdown 空白和本地链接检查 | PASS | 检查 `docs/` 下 25 个 Markdown 文件，没有行尾空白，所有本地链接都指向现有文件 |
| 工程全量门禁 | PASS | `npm run verify`，格式化、Lint、类型检查、密钥扫描、依赖检查、测试和构建均通过 |

## 关键设计结果

- 独立 Rust crate 收敛为 `auriga-protocol`、`auriga-platform`、`auriga-scheduler`、`auriga-harness`、`auriga-gateway`、`auriga-orchestrator` 和 `auriga-execution-host`。工作区先保留为 `auriga-execution-host` 内部安全模块。
- `auriga-harness` 不依赖 Auriga 的 TaskPlan、Attempt、lease、cursor 和 Node Protocol。
- `auriga-scheduler` 不依赖前台、节点、数据库或网络协议。
- `harness-bridge` 保留在 `auriga-execution-host` 内部，负责 Harness 事件到 Auriga 执行事实的映射。
- 节点内部 `workspace` 模块负责文件、Git、Worktree、路径授权和并行工作区隔离，底层复用 `auriga-platform`。
- `auriga-gateway` 是前端统一出口，`auriga-execution-host` 只提供执行面协议。`auriga-frontend` 不直接访问节点。
- `auriga-gateway` 只负责唯一入口和 API 适配，TaskPlan、DAG、调度、路由、重试和审批由 `auriga-orchestrator` 负责。
- `auriga-gateway` 与 `auriga-orchestrator` 第一版可以同进程部署，但保持独立 crate 边界。
- 模块名称已统一为职责导向的 `auriga-gateway`、`auriga-orchestrator`、`auriga-execution-host` 和 `auriga-frontend`。
- 后端架构图明确控制面、执行面、Harness 运行时和共享基础 crate，并标出 Control API、Node Protocol 和 Harness Plugin API 三条合同。
- 模型、Skill 和用量扩展映射到 `auriga-orchestrator` 的控制域、`auriga-execution-host` 的执行事实和 `auriga-harness` 的原生计量边界。
- 六项项目规划已完成模块覆盖矩阵，结构性缺口集中在远程访问、群聊语义、恢复合同和用量口径，当前没有发现必须新增的运行时边界。
- 前端收敛为 `auriga-frontend`、`auriga-client` 和多个交付壳，业务域保留在共享工作台内部。
- `auriga-frontend` 保留 `runtime`、`shell`、`pages`、`features`、`infrastructure`、`components` 和 `shared` 七层工程结构，业务域统一位于 `features` 下。
- 前后端一级模块、合同、依赖方向、数据所有权和两种主要部署制品已集中到 `docs/architecture/auriga-architecture.md`。
- 流程编排的模板、DAG、动态拆分、循环、评审、批准、回滚和多 Agent 分组已沉淀到 `docs/architecture/auriga-workflow-orchestration.md`。
- 具体 Codex、Pi 适配器以 `plugins/` 下的签名插件制品交付。
- 一个仓库构建 `auriga-desktop` 和 `auriga-execution-host` 两种制品。
- 当前拓扑没有定义第二台设备访问前台本地控制存储的方式。多端远控需要自建网络路径加受控访问适配器，或后续同步和 relay 部署。

## 未执行的检查

| 检查 | 原因 | 风险 |
| --- | --- | --- |
| 真实 Harness 合同测试 | 当前仓库还没有 Harness 插件和 `auriga-execution-host` 实现 | 插件能力、生命周期和原生会话交接仍需真实运行验证 |
| 调度器行为测试 | 当前没有 `auriga-scheduler` 实现 | DAG、重试、失败转移和 placement 的确定性仍是设计要求 |
| 工作区安全测试 | 当前没有节点内部 `workspace` 实现 | 路径授权、符号链接和 Worktree 隔离仍需真实验证 |
| 节点断线恢复测试 | 当前没有节点进程、SQLite journal 和事件重放实现 | cursor、重复事件和 lease epoch 约束仍是设计要求 |
| 多节点 DAG 集成测试 | 当前没有前台控制核心和多个节点 | 跨节点依赖、重试和失败转移需要垂直切片后验证 |
| Web、PWA、Tauri UI 测试 | 当前仓库没有 UI | 多端访问和控制体验未验证 |
| 性能基准 | 当前没有任务规模、节点数量和延迟目标 | 无法判断是否需要拆分控制面或增加 relay |
| 远程 CI | 本次只执行本地门禁 | GitHub Actions runner 仍需首次触发确认 |

## 剩余风险

- 文档给出目标结构，不表示 Rust、Tauri 或 React 已经落地。
- 前台断线时跨节点 DAG 不会继续推进，恢复语义必须在实现中明确。
- Harness 的 pause、resume 和 handoff 能力可能不同，能力发现必须报告真实结果。
- `auriga-harness` 的平台抽象需要通过多个插件和宿主验证。
- 移动端和浏览器的远程访问部署模式尚未选定。


