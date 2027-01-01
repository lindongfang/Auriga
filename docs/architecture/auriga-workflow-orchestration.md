# 阶段 3：节点内流程编排设计

状态为 Draft。

本文描述阶段 3（V0.3）的节点内流程编排设计，对应需求 [001 流程编排](../requirements/001-workflow-orchestration.md)。本阶段直接构建在阶段 1（[002 直接对话与远程多步骤审批](../requirements/002-direct-session-and-remote-approval.md)）与阶段 2（[003 多 Harness 委派与有序群聊](../requirements/003-multi-harness-collaboration.md)）共享的 `ManagedSession`、统一 `ApprovalRequest` 与单节点事件底座之上，作为 `auriga-node::domains::workflow` 模块增量演进（阶段 1 严禁提前建空壳，详见 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md)）。

## 设计目标

- 将用户目标编译为有依赖关系的不可变执行计划（`TaskPlan`），绑定单一 `node_id`
- 在同一节点内支持静态 DAG、动态 `fan-out` / `join`、条件分支、有界循环、评审、审批闸门与固化发布
- 让每个 `agent` 类型步骤直接复用底层 `ManagedSession`（`owner_kind = workflow_step`），支持**在审批点或失败点切入底层会话直接对话纠偏后再恢复流程**，也支持从直接对话或群聊触发流程
- 并行可写步骤强制分配独立 Git Worktree，合并必须显式进行
- 对迭代结果进行结构化评分、保留或回滚至上一 checkpoint
- 保存节点级最小控制面事实与检查点引用，确保客户端断线续跑与节点重启诚实恢复（会话正文仍归 Harness 原生存储）

## 核心对象

```text
WorkflowTemplate
        |
        | compile and resolve on selected node (auriga-node::domains::workflow)
        v
TaskPlan (node_id = Node A)
        |
        v
WorkflowRun (node_id = Node A)
        |
        +── WorkItem A (agent) ──> ManagedSession (worktree-a, driver_id)
        |       └── Attempt 1 / Attempt 2
        |
        +── WorkItem B (agent) ──> ManagedSession (worktree-b, driver_id)
        |       └── Attempt 1
        |
        └── WorkItem C (approval) ──> ApprovalRequest (scope = workflow_gate, intervenable_targets = [A, B])
```

| 对象 | 作用 | 权威所有者 |
| --- | --- | --- |
| `WorkflowTemplate` | 可复用、可版本化的流程定义与输入 schema | 目标节点 `store` (`node.db`) |
| `TaskPlan` | 参数解析与资源绑定后的不可变执行计划，写入 `node_id` | 目标节点 `store` (`node.db`) |
| `WorkflowRun` | 一次流程运行实例 | 目标节点 `store` (`node.db`) |
| `WorkItem` | 流程图中的一个可调度节点实例 | 目标节点 `store` (`node.db`) |
| `Attempt` | `WorkItem` 的一次执行尝试（关联 `ManagedSession` 与 `Turn`） | 目标节点 `store` (`node.db`) |
| `CheckpointRef` | 工作区 Git ref、差异与产物 manifest 的连续性引用 | 索引存 `node.db`，原文件存节点文件区/Git |
| `ApprovalRequest` | 流程步骤审批闸门（`scope = workflow_gate`，携带 `intervenable_targets` 指向可纠偏的上游 `WorkItem`/`ManagedSession`/`worktree_ref`）与步骤内原生审批（`scope = tool_call`）统一队列 | 目标节点 `store` (`node.db`) |

`WorkflowRun.node_id` 在创建时确定，所有 `WorkItem` 与 `Attempt` 继承该绑定。首版不允许同一运行实例跨节点派发。

## 流程节点类型

第一版固定一组可结构化校验的节点类型，不允许运行期任意脚本修改流程图：

| 节点类型 | 作用 |
| --- | --- |
| `agent` | 在目标节点通过 `auriga-node::kernel::session` 打开或复用一个 `ManagedSession` 执行任务 |
| `fan-out` | 根据输入集合或前序结构化结果生成多个同节点子 `WorkItem` |
| `join` | 等待全部、任意一个或达到 quorum 的子节点完成 |
| `condition` | 根据结构化输出字段选择分支 |
| `loop` | 按有界策略重复执行子图（含迭代上限、评分与 checkpoint 回滚） |
| `review` | 让 Harness 或规则评审输入、Git diff、测试结果与结构化评分 |
| `approval` | 暂停后续派发，向统一 `ApprovalQueue` 提交 `scope = workflow_gate` 请求并绑定可纠偏上游列表 `intervenable_targets` 等待人工决策 |
| `handoff` | 在同一节点内将工作区/检查点/产物摘要引用交给下一个 `ManagedSession`（可切换不同 `DriverId`） |
| `publish` | 固化最终结果、产物 manifest、Git ref 与报告引用 |

## 与直接对话 / 群聊的双向贯通

1. **审批/失败点切入对话纠偏（含多路并行目标选择规则）**：每个 `workflow_gate` 审批请求显式携带 `intervenable_targets: Vec<{ work_item_id, session_id, worktree_ref }>`（自动收集关联上游或失败的 `agent` `WorkItem`）。当上游仅 1 个步骤时，用户可一键直接切入该唯一 `ManagedSession`；当多个并行分支（如 `WorkItem A`、`WorkItem B`）汇入同一审批节点 `WorkItem C` 时，审批卡片展示各分支摘要与 diff，由用户**显式点选要纠偏的目标分支（`A` 或 `B`）**。选定目标后，节点通过驱动允许的原生恢复入口打开对应 `ManagedSession`（如 Codex `thread/resume`、Pi 经 `auriga-pi-host` 按会话独立打开，不调用已禁用的 `switch_session`），用户发送对话纠偏指令并审阅更新后的 Git diff，再提交整闸门的“批准继续 / 接受当前工作区 / 重试 / 终止”。
2. **从直接对话或群聊发起流程**：用户可将阶段 1 直接对话或阶段 2 `GroupRoom` 的上下文摘要与工作区引用作为输入参数，一键触发指定 `WorkflowTemplate`，并在 `WorkflowRun` 中记录来源引用。

## 并行隔离与多 Harness 协作

- `fan-out` 或并行 `agent` 步骤若具备写权限，必须由 `auriga-node::kernel::workspace` 分配独立 Git Worktree（明确定位为防并发写覆盖隔离，非防恶意横向穿透的 OS 强沙箱；节点自调 Git 强制加 `-c core.hooksPath=NUL`，由 `node.db` Worktree 回收台账管理活跃锁定、清理前未提交改动检查与 Windows `pending_cleanup` 后台重试），严禁多个写权限 Agent 并发修改同一工作目录。
- 合并改动由显式的 `publish` / 集成步骤或人工确认完成。
- 流程内的多 Agent 协作步骤可直接复用阶段 2 `auriga-node::domains::collaboration` 的 `GroupRoom` 与有序消息护栏。

## 有界循环、评分与回滚

```text
LoopPolicy
├── max_iterations
├── stop_condition
├── score_contract
├── keep_policy
├── rollback_policy
└── budget_limit
```

每次迭代创建新的 `iteration_id` 与 `Attempt`，并保存迭代前后的 Git ref / workspace checkpoint、测试结果与结构化评分；较差尝试通过节点工作区恢复到上一份 checkpoint，但不删除审计历史。

## 人工批准与两层审批协同

```text
waiting_approval
      |
      +── approve  -> ready / running
      +── reject   -> failed / rollback / alternate branch
      +── intervene -> 按 ApprovalRequest.intervenable_targets 选择目标分支切入对应 ManagedSession 对话纠偏后再决策
      +── edit     -> 在受控边界内调整参数后重新编译后续步骤
      +── expire   -> 默认按拒绝/阻断处理
```

步骤级 `workflow_gate` 与步骤内部触发的 Harness 原生审批/交互提问（Codex 原生回调；Pi 仅透传用户自装扩展弹窗，尊重原生无工具门禁）进入同一持久化幂等 `ApprovalQueue`，桌面端与手机端体验完全一致。

## 运行状态与诚实恢复

### 状态机

- **`WorkflowRun`**：`draft -> queued -> running -> waiting_approval / paused -> completed / failed / cancelled`
- **`WorkItem`**：`blocked -> ready -> dispatching -> running -> waiting_input / waiting_review / waiting_approval -> succeeded / failed / cancelled`
- **`Attempt`**：`created -> leased -> starting -> running -> interrupted / succeeded / failed / cancelled / expired`

### 节点重启恢复边界

- 客户端断线期间，节点自动推进 DAG、并行步骤与重试；重连后通过 WebSocket 复合游标 `(node_boot_id, node_sequence)` 补帧（`boot_id` 变化或超窗时下发 `RESET_REQUIRED` 触发控制快照 + 原生会话历史回源）。
- 节点崩溃重启后，通过 `store` 的控制面 journal、checkpoint 与幂等记录恢复流程状态机：**已确认完成的 `WorkItem` 不重复执行**；重启前仍在运行的进程内 `Attempt` 诚实标记为 `interrupted` 并递增 `lease_epoch` 使旧未决审批失效，随后按重试策略或用户人工确认基于原生 `resume` 或新建 `Attempt` 继续。

## 模块归属与未来拆包边界

| 能力 | 归属位置 |
| --- | --- |
| 流程模板、编译、状态机、有界循环、checkpoint 与纯 DAG 就绪调度 | `auriga-node::domains::workflow`（内部将纯算法与持久化/执行解耦） |
| 底层 `agent` 步骤执行与会话纠偏 | `auriga-node::kernel::{session, approval, runtime}` + `auriga-harness` |
| 节点 API、运行投影、审批提交与 WebSocket 订阅 | `auriga-node::gateway` |
| 流程控制元数据、journal、lease 与幂等 | `auriga-node::kernel::{store, events}` |
| Worktree 隔离、Git diff 与检查点原文件 | `auriga-node::kernel::workspace` |
| 流程设计器、运行图、审批与会话纠偏界面 | `packages/auriga-ui`（阶段 3 增量加入，不在阶段 1 预建空壳） |

当 `auriga-node::domains::workflow` 中的纯 DAG 调度算法稳定且出现外部独立复用需求时，再按 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md) 与 [ADR 005](../decisions/005-plugin-spi-and-node-kernel.md) 提取为独立 `auriga-scheduler` crate。

## 阶段 3 实现顺序

1. 在 `auriga-protocol` 与 `auriga-node::kernel::store` 增量扩展 `WorkflowTemplate`、`TaskPlan`、`WorkflowRun`、`WorkItem` 与 `Attempt`（均绑定 `node_id`）
2. 实现纯 DAG 拓扑校验、依赖就绪、串行与并行 `agent` 步骤（复用 `ManagedSession` 与 Git Worktree）
3. 实现 `fan-out`、`join`、重试、协作式暂停与取消
4. 加入 `CheckpointRef`、产物引用与诚实重启恢复测试
5. 加入 `condition`、`approval`、`review`、两层审批协同及审批/失败点切入对话纠偏
6. 加入有界 `loop`、结构化评分与 checkpoint 回滚
7. 在 `packages/auriga-ui` 增量接入流程编辑、运行图与观测视图

## 主要风险

- 动态 `fan-out` 需严格限制最大并发、最大深度与预算，防止节点资源耗尽
- `loop` 必须限制迭代次数、预算与 Worktree 回滚边界，评分须结构化判定
- 并行可写步骤必须强制 Worktree 隔离，合入主工作区须显式确认
- 重试、断线重放与迟到事件必须通过 `event_id`、`node_sequence`、`idempotency_key` 与 `lease_epoch` 严格收敛
