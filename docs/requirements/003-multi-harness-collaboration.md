# 003 多 Harness 委派与有序群聊（阶段 2 / V0.2）

状态为 Draft。

总纲与三阶段边界见 [000 Auriga 产品总纲与三阶段边界](000-auriga-product-roadmap.md)；本阶段建立在 [002 直接对话与远程多步骤审批](002-direct-session-and-remote-approval.md) 的统一 `ManagedSession`、审批与事件底座之上。

## 目标

用户可以在单个 Windows 节点内创建一个多 Agent 协作群聊（`GroupRoom`），向其中编排多个同构或异构 Harness 成员（例如 Codex CLI 与 Pi 混合协作），通过平台管控的显式委派与全局有序消息总线让多个 Agent 并行推进分工任务；用户在桌面或手机端可以随时旁观群聊时间线、插话引导、处理成员的委派或工具审批、审阅各隔离工作树的差异，并在失控时一键中止整个群聊。

## 范围

- 单节点 `GroupRoom` 生命周期管理：创建、配置成员角色、运行、暂停派发、一键全域中止（`Abort Room`）与归档
- 成员绑定（`MemberBinding`）：每个成员底层映射为节点内的一个 `ManagedSession`（`owner_kind = group_member`），支持混编 Codex CLI 与 Pi，并声明权限角色（只读评审 vs 可写实现）
- 平台拥有的全局有序群聊总线：显式 `CollaborationMessage` 模型，具备单调递增的 `room_sequence`、`from`、`to/mentions`、`causation_id`、幂等键与显式投递状态（`queued` -> `delivered` -> `acked` / `interrupted` / `failed`）
- 显式任务委派（`Delegation`）：支持由用户或指定的 Lead 成员向其他成员派发带目标、输入引用与产出期望的子分工，并在群聊中可观测其进度与回执
- 并行工作区防冲突：为具有写权限的并行成员自动分配独立 Git Worktree，严禁未显式串行化时多个写权限 Agent 并发修改同一工作目录
- 人类随时介入：用户可在桌面或手机端 `@` 任意成员发言、审批高风险委派或成员工具调用、展开任意成员的底层 `ManagedSession` 详情，以及显式验收并决定是否合并各成员 Worktree 的改动
- 防死循环与资源护栏：支持配置最大消息跳数（`max_hops`）、最大并发运行成员数、单成员及整室超时/预算上限

## 非目标

- 跨节点多 Harness 群聊或节点间直接消息路由
- 任意脚本动态篡改群聊路由策略或权限边界
- 跳过人工确认将多个并行 Worktree 自动合并到主分支或自动推送远端
- 取代 Harness 自身的内部子 Agent 与推理上下文（平台只管理成员间的显式消息路由与任务边界）
- 完整的静态/动态 DAG 编排、版本化模板与循环回滚引擎（归属 [001 流程编排](001-workflow-orchestration.md)）

## 核心对象与协作边界

```text
GroupRoom (node_id = Node A, workspace_id, guardrails)
  ├── MemberBinding[lead]     -> ManagedSession (driver_id, role = lead, readonly | worktree)
  ├── MemberBinding[worker-1] -> ManagedSession (driver_id = builtin.codex, role = implementer, worktree-1)
  ├── MemberBinding[worker-2] -> ManagedSession (driver_id = builtin.pi, role = reviewer/implementer, worktree-2)
  ├── CollaborationMessage[]  (room_sequence = 1, 2, 3..., status = queued|delivered|acked|interrupted|failed)
  └── Delegation[]            (delegation_id, assignee, input_refs, status, result_ref)
```

### 平台与 Harness 的明确分工
- **平台（Windows 节点）负责**：成员名册、权限范围、全局消息定序（`room_sequence`）、路由决策、消息投递与 `ack`、去重幂等、Worktree 隔离、护栏熔断与审计日志。
- **各 Harness 成员负责**：在自己绑定的 `ManagedSession` 内维护原生上下文、推理、工具执行与内部重试；成员之间**不直接点对点通信**，所有跨成员消息必须经由节点有序总线路由。

## 约束

### 1. 有序投递与并发控制
- 同一 `GroupRoom` 内所有人类消息、委派指令、成员回复与系统状态事件必须共享节点单写入者分配的单调 `room_sequence`。
- 向正在运行中的目标成员投递新消息时，必须按显式策略处理（排队等待当前回合结束 `follow_up` 或经授权注入 `steer`），不得静默丢消息或破坏会话内状态一致性。
- 每个成员接收到的委派或消息投递必须携带 `idempotency_key`，防止断线重连或恢复时重复触发同一委派。

### 2. 并行工作区防冲突（Windows Git Worktree 与诚实边界）
- 同室存在 2 个及以上可写成员时，节点必须为每个可写成员分配独立的 Git Worktree（基于明确基线 commit 创建），并将其绑定为对应 `ManagedSession` 的 `workspace_ref`。
- **诚实定位与防污染底线**：明确 Git Worktree 是**防止多个并行成员互相覆盖代码的并发隔离机制**，不替代防恶意横向穿透共享 `.git` 的 OS 强沙箱；节点自身执行 Git 命令（diff/status/checkout/prune 等）时强制传入 `-c core.hooksPath=NUL` 禁用外部 hook；同时明示基于 `git diff` 的人工审阅仅覆盖标准 Git 文件内容，不含 Windows NTFS ADS 隐藏流。
- **Windows 回收台账防脱管**：节点在 `node.db` 维护自建 Worktree 回收台账（不只依赖 `git worktree list`），活跃会话绑定的 Worktree 上锁禁止自动清理；清理前检查未提交改动防误删，先中止关联会话与命令子进程释放句柄，清理只读属性删除目录并执行 `git worktree prune`；若仍遇 Windows 占用（`Permission denied`）则标记为 `pending_cleanup` 由后台定时重试直至硬盘清理完毕。
- 节点仅暴露只读 diff 与冲突摘要供人工或评审成员检查；最终合入主工作区必须经过显式人工确认或独立集成步骤。

### 3. 防失控护栏与两层审批
- 必须强制执行 `max_hops`（Agent 间连续自动互发消息上限）、最大并行成员数与运行超时；触发护栏时群聊自动挂起等待人工确认，禁止无限互聊烧干额度。
- 成员内部触发的原生审批或交互提问继续复用阶段 1 统一 `ApprovalQueue`（Codex 透传原生审批；Pi 尊重原生无工具门禁，仅透传用户扩展交互），审批卡片必须清晰标注所属 `GroupRoom`、成员名称与 Worktree 标识；高风险跨成员委派或合并确认由平台控制层把关。
- 用户触发 `Abort Room` 时，节点必须停止所有待投递队列，并对全部活动成员会话执行单会话隔离中断（Codex `turn/interrupt`、Pi `session.abort()` + 命令级子进程清理），绝不连坐同一节点上其他无关会话或群聊。

### 4. 节点隔离与诚实重启恢复
- `GroupRoom` 及其所有成员会话、消息历史和 Worktree 严格归属单一 `node_id`。
- 节点重启后，历史 `CollaborationMessage` 与各 Worktree 文件完整保留；重启前仍处于运行态的成员回合与在途投递诚实标记为 `interrupted`，需由用户确认后恢复派发，绝不自动在未知状态下重复执行未决委派。

## 验收表

| 验收项 | 类型 | 结果标准 |
| --- | --- | --- |
| 异构 Harness 同室协作 | 正向 | 在同一 Windows 节点创建包含 Codex 与 Pi 的 `GroupRoom`，发起分工委派，两成员并行执行并在群聊时间线按单调 `room_sequence` 有序呈现进展与结果 |
| 有序投递与幂等防重 | 正向 + 故障 | 高并发下多成员同时回传消息及客户端重放委派命令，节点输出严格单调的 `room_sequence`，每条投递具有明确 `delivered`/`acked` 状态且不重复触发执行 |
| Worktree 并行防冲突与 Windows 回收台账 | 正向 + 故障 | 两个可写成员并行修改同一仓库的相同文件，改动分别隔离在各自独立的 Git Worktree 内，主工作区未被并发破坏；节点自调 Git 强制禁用外部 hook；差异可独立审阅且未经人工确认不自动合并；模拟 Windows 句柄占用导致 `git worktree remove` 失败时，目录留存于节点回收台账并标为 `pending_cleanup`，句柄释放后由后台重试彻底清理无僵尸残留 |
| 防死循环护栏熔断 | 故障/负向 | 构造两个 Agent 互相 `@` 循环对话场景，达到 `max_hops` 上限时节点自动熔断暂停派发并向桌面/手机发出告警，不继续消耗模型调用 |
| 手机端介入与两层审批 | 正向 | 群聊并行执行中成员触发工具审批，手机端清晰展示所属群聊与成员信息并可批准/拒绝，同时可在群聊中 `@` 成员纠偏 |
| 一键全域中止 | 故障 | 多成员并行执行长耗时命令时触发 `Abort Room`，待投递队列立即清空，所有成员子进程树在超时内全部清理且无孤儿进程 |
| 节点重启与隔离 | 故障 + 负向 | 重启节点后群聊历史与各 Worktree 完整保留，未决回合标记 `interrupted` 不自动重跑；Node A 群聊数据与事件不泄漏至 Node B |

## 垂直切片

1. 在阶段 1 底座上新增单节点 `GroupRoom`、`MemberBinding`、`CollaborationMessage` 与 `Delegation` 持久化模型；
2. 接入 Windows Git Worktree 隔离管理（创建、diff 查询与安全回收）；
3. 跑通“1 人类 + 1 Codex + 1 Pi”单节点双可写成员并行协作闭环：委派任务 -> 独立 Worktree 并行改动 -> 有序消息回传 -> 手机端处理成员工具审批 -> 人工审阅差异 -> 测试 `max_hops` 熔断与 `Abort Room` 全域清理。

## 验证计划

- **契约与并发测试**：基于 Fake Harness 验证 `room_sequence` 严格有序、重复委派幂等、`max_hops` 自动熔断、双成员并发写同文件的 Worktree 隔离与 `Abort Room` 进程树清理。
- **真实集成冒烟**：在 Windows 节点上使用真实 Codex CLI 与 Pi 跑通一次双成员分工协作并人工审阅 diff。
- **验证留痕**：完整测试命令、输出及未覆盖风险记录到 `docs/verification/`。
