# 001 流程编排（阶段 3 / V0.3）

状态为 Draft。

总纲与三阶段边界见 [000 Auriga 产品总纲与三阶段边界](000-auriga-product-roadmap.md)；本阶段建立在 [002 直接对话与远程多步骤审批](002-direct-session-and-remote-approval.md) 与 [003 多 Harness 委派与有序群聊](003-multi-harness-collaboration.md) 的统一 `ManagedSession`、审批队列与事件底座之上。

## 目标

用户可以在前端选择一个 Windows 后台节点，定义可版本化的任务流程，配置角色、Skill、模型、Harness（Codex CLI / Pi）和资源约束；启动流程后由该节点自动推进执行，用户在桌面、Web/PWA 或手机端实时监督运行图与时间线、展开任意步骤的 `ManagedSession` 会话，在步骤级审批点（`ApprovalGate`）或失败点提交人工决策，并支持**直接切入该步骤的底层受控会话进行对话纠偏后再恢复流程**，也支持从直接对话或群聊沉淀/触发流程。流程数据保存在选中的节点，客户端断开后节点仍继续执行。

## 范围

- 节点内可版本化 `WorkflowTemplate`、输入参数 schema 与结构化校验
- 参数解析后生成绑定 `node_id` 的不可变 `TaskPlan` 与可追踪运行实例 `WorkflowRun`
- 节点内静态 DAG、并行 `fan-out` / `join`、条件分支（`condition`）、有界循环（`loop`，含迭代上限、结构化评分与 checkpoint 回滚）、评审（`review`）、步骤级审批闸门（`approval`）与固化发布（`publish`）
- 节点内 `WorkItem`、`Attempt`、重试、失败转移、协作式暂停（暂停后续派发与中止当前回合）、恢复和取消
- 与阶段 1/2 统一底座双向贯通：
  - 每个 `agent` 类型 `WorkItem` 底层映射为节点 `ManagedSession`（`owner_kind = workflow_step`），并按需分配隔离 Git Worktree
  - 在 `waiting_approval` 或步骤 `failed` 时，允许用户切入对应 `ManagedSession` 直接与 Harness 对话纠偏（`steer`/补充指令），再决定恢复、重试或跳过/终止流程
  - 支持从阶段 1 直接对话或阶段 2 群聊上下文发起或生成流程运行
- 两层审批协同：流程步骤级 `ApprovalGate` 与步骤内部 Harness 工具级审批统一进入节点持久化 `ApprovalRequest` 队列，桌面与手机端一致处理
- 角色、Skill、模型、Harness 和预算约束解析与固化
- 事件时间线、会话展开、工作区差异、检查点、产物引用、用量与成本统计

## 非目标

- 运行期任意脚本动态修改流程图
- 首版实现完整 BPMN 或通用工作流标准
- 节点之间直接协调任务，或单个流程跨多个节点传递 DAG、上下文与产物
- Linux / macOS 节点支持、公网 Relay 服务或中央控制面集群（PostgreSQL / Kafka / NATS / Redis）
- OS 级冻结挂起单次 Harness 进程，或节点崩溃重启后无损续跑正在执行中的进程内工具调用

## 约束

- **节点自包含与单节点绑定**：`WorkflowRun` 在创建时写入唯一 `node_id`，所有 `TaskPlan`、`WorkItem`、`Attempt`、检查点与产物继承该绑定；Node A 的流程事实不能写入 Node B。
- **首版节点与网络边界**：遵循总纲统一约束（Windows 节点、局域网与 Tailscale/VPN 接入、HTTPS JSON 命令 + WebSocket 事件流、一次扫码双凭证记住连接与可吊销设备表、opaque `workspace_id`）。
- **并行步骤隔离与诚实边界**：并行 `fan-out` / 并行 `agent` 步骤若具备写权限，必须使用独立 Git Worktree（明确定位为防并发写覆盖隔离而非防恶意横向穿透的 OS 强沙箱；节点自调 Git 强制加 `-c core.hooksPath=NUL`，由 `node.db` Worktree 回收台账管理活跃锁定、清理前未提交改动检查与 Windows 占用后台重试），合并必须经显式集成或人工确认步骤；文档明示基于 `git diff` 的审阅不含 Windows NTFS ADS。
- **有界循环与结构化判定**：`loop` 节点必须设置 `max_iterations`、成本/时间上限与结构化停止/评分契约，较差尝试通过工作区 checkpoint 回滚且保留完整审计历史。
- **诚实重启恢复**：节点重启后依据本地 journal、复合游标 `(node_boot_id, node_sequence)`、lease、checkpoint 与幂等记录恢复流程状态机，不重复执行已确认完成的步骤；重启前正在执行中的进程内 `Attempt` 诚实转为 `interrupted`（清理旧 `lease_epoch`），客户端重连因 `node_boot_id` 变化收到 `RESET_REQUIRED` 拉齐快照与原生历史，按重试策略或用户人工确认后基于原生会话恢复或新建 `Attempt` 继续。
- **两层审批与默认拒绝**：步骤级 `ApprovalGate` 与底层 Codex/Pi 工具审批共用幂等审批队列，超时或冲突均默认拒绝/阻断。

## 验收表

| 验收项 | 类型 | 结果标准 |
| --- | --- | --- |
| 多节点隔离 | 正向 + 负向 | 前端可切换多个节点；Node A 的流程模板、运行、事件、工作区和产物不能写入或泄漏到 Node B |
| 定义与编译计划 | 正向 + 负向 | 前端可在当前节点编辑并保存版本化 `WorkflowTemplate`，非法图（如环、缺参数、不可用 Harness）返回结构化错误；合法模板编译为绑定 `node_id` 的不可变 `TaskPlan` |
| 自动推进与断线续跑 | 正向 | 前端全部断开连接后，节点继续推进静态 DAG、并行 `fan-out`/`join` 与自动重试；前端重连后按 `cursor` 补齐状态与时间线 |
| 两层审批与手机决策 | 正向 + 故障 | 桌面与手机端均可收到并决断流程 `ApprovalGate` 及步骤内 Harness 工具审批；并发/重复提交具备严格幂等，超时默认拒绝 |
| 审批/失败切入对话纠偏 | 正向 | 流程停在 `waiting_approval` 或某 `WorkItem` 失败时，审批对象携带 `intervenable_targets`（单上游直入唯一会话，多并行上游由用户显式点选目标分支如 A 或 B）；切入所选 `ManagedSession` 发送对话纠偏指令并查看修正后的 diff，确认后再提交整闸门批准恢复后续 DAG 步骤 |
| 从对话/群聊发起流程 | 正向 | 用户可从阶段 1 直接对话或阶段 2 群聊携带上下文摘要启动指定 `WorkflowTemplate`，并在运行记录中保留来源引用 |
| 节点重启诚实恢复 | 故障 | 强杀并重启节点进程，已完成的 `WorkItem` 不会重复执行，正在运行的 `Attempt` 诚实标记 `interrupted` 且旧 `lease_epoch` 失效，流程可依据 checkpoint 与幂等记录安全恢复 |
| 有界循环与回滚 | 正向 + 故障 | `loop` 步骤在评分未达标时自动回滚至迭代前 checkpoint 并保留尝试历史，达到 `max_iterations` 或预算上限时强制停止并进入明确终态 |
| 资源与安全约束 | 负向 | 角色、Skill、模型、Harness 与预算解析结果固化到 `TaskPlan`/`Attempt` 事实；越权工作区、不匹配能力或超预算请求被明确拒绝并记录失败转移状态 |

## 垂直切片

在阶段 1 与阶段 2 底座之上完成端到端编排切片：
1. 在 Node A 保存版本化 JSON 模板（静态 DAG + 1 个并行 `fan-out/join` + 1 次自动重试 + 1 个 `ApprovalGate`），混用或单用真实 Codex CLI / Pi；
2. 桌面发起运行后离场，节点自动推进并行分支（独立 Git Worktree）至审批点；
3. 手机端查看运行图与各并行分支差异，在审批卡片的 `intervenable_targets` 中选择目标分支切入其 `ManagedSession` 发送一次纠偏对话，确认修正后批准通过；
4. 强杀并重启 Node A 验证已完成步骤不重跑、未决尝试诚实转 `interrupted` 并可恢复；
5. 切换至 Node B 验证 Node A 任务事实完全隔离。

## 验证计划

- **确定性调度与状态机测试**：对 DAG 拓扑校验、并行就绪、重试退避、`loop` 上限、checkpoint 回滚、幂等防重和重启恢复运行基于 Fake Harness 的自动化测试。
- **真实端到端切片验证**：在 Windows 节点结合真实 Codex CLI / Pi 验证完整垂直切片（含切入对话纠偏、手机端审批和节点强杀重启恢复）。
- **架构与模块对齐**：已按三阶段需求完成技术栈、统一插件 SPI 与节点四层底架定版，对应决策与权威架构见 [004 架构裁剪与模块边界决策](../decisions/004-architecture-pruning-and-boundaries.md)、[005 统一插件 SPI、对等内置插件与节点四层底架决策](../decisions/005-plugin-spi-and-node-kernel.md) 与 [阶段 3：节点内流程编排设计](../architecture/auriga-workflow-orchestration.md)。
- **验证留痕**：所有命令、输出与跳过项风险统一记录到 `docs/verification/`。
