# 000 Auriga 产品总纲与三阶段边界

状态为 Draft。

## 定位与目标

Auriga 是面向多节点的 AI Harness 任务控制与编排平台。用户可以通过桌面、Web/PWA 或手机浏览器同时连接多个独立的后台节点，与节点上的 AI Harness 对话，发起并监督多步骤任务，组织多 Harness 并行协作，以及定义和运行结构化工作流。

每个后台节点都是自包含的权威运行时，独立托管本机的 Harness 进程、授权工作区、会话状态、审批队列、工作区差异、产物和事件历史。前端断开连接后，后台节点继续执行当前任务；前端重连后按 cursor 补帧恢复状态。

## 统一核心底座模型

为避免“直接对话”“多 Harness 群聊”与“任务编排”演化为三套割裂系统，三阶段需求共享同一套节点级核心对象模型：

```text
Windows Node (node_id, 授权工作区白名单, 设备授权, 事件 Journal)
  ├── ManagedSession (核心一等公民: driver_id, native_session_ref, workspace_ref)
  │     ├── owner_kind = direct         ── 阶段 1：直接对话（含会话内多步骤工具审批）
  │     ├── owner_kind = group_member   ── 阶段 2：群聊成员 / 被委派 Agent（独立 Git Worktree）
  │     └── owner_kind = workflow_step  ── 阶段 3：流程节点执行（审批/失败时可切入对话纠偏）
  ├── Turn / Attempt (执行回合: idempotency_key, lease_epoch, 状态流转)
  ├── ApprovalRequest (统一持久化审批队列: tool_call | user_input | delegation | workflow_gate)
  └── NodeEvent Stream (单调 node_sequence + cursor，支持断线补帧与去重)
```

### 三种模式之间的贯通关系

1. **底层同源**：直接对话、群聊成员和流程中的 Agent 执行步骤，底层均由节点内的 `ManagedSession` 承载。
2. **流程纠偏直通对话**：在阶段 3 流程进入 `waiting_approval` 或某一步骤失败时，用户可直接切入该步骤对应的 `ManagedSession` 与 Harness 对话纠偏（如发送 `steer` 或补充指令），确认状态后再恢复流程推进。
3. **对话/群聊向上沉淀**：用户可以从阶段 1 直接对话或阶段 2 群聊的上下文与摘要中触发或生成阶段 3 任务流程。

## 三阶段演进路线

| 阶段 | 对应需求文档 | 核心目标 | 交付重点 |
| --- | --- | --- | --- |
| 阶段 1（V0.1） | [002 直接对话与远程多步骤审批](002-direct-session-and-remote-approval.md) | 跑通日常高频主闭环 | 多 Windows 节点切换、Codex CLI 与 Pi 实时直聊、会话内多步骤工具审批与提问、手机端远程审批与结果查看、断线补帧与诚实重启恢复 |
| 阶段 2（V0.2） | [003 多 Harness 委派与有序群聊](003-multi-harness-collaboration.md) | 跑通单节点多 Agent 协作 | 在统一 `ManagedSession` 底座上引入 `GroupRoom`、可混编 Codex/Pi 的成员委派、单调有序群聊投递、Git Worktree 防冲突与全域中止 |
| 阶段 3（V0.3） | [001 流程编排](001-workflow-orchestration.md) | 跑通可复用结构化流程 | 版本化 `WorkflowTemplate`、不可变 `TaskPlan`、静态 DAG、并行 `fan-out/join`、条件分支、有限循环、`ApprovalGate`、检查点回滚及切入对话纠偏 |

## 全周期硬边界与约束

### 1. 节点平台与运行边界
- **首版节点仅支持 Windows**：`auriga-node` 首版聚焦 Windows 平台语义（Windows 进程树终止/Job Object、Windows 路径规范、Codex Windows Sandbox、Pi 原生 Windows 运行与 Git Worktree）。
- **节点自包含与单节点绑定**：每个会话、群聊和流程实例在创建时绑定唯一 `node_id`。节点之间没有控制连接，不跨节点传递 DAG、上下文、消息或产物。

### 2. 首批 Harness 与三环开放插件边界
首批内置官方双驱动 **Codex CLI**（`builtin.codex`，AF_UNIX WebSocket 直连本机共享 `codex app-server daemon`）与 **Pi**（`builtin.pi`，托管唯一共享 `auriga-pi-host` Pi SDK 宿主），并采用开放 `DriverId` 与可序列化传输契约，后续支持用户以插件形式接入自定义驱动（实测证据见 [harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md)）：
- 采用 **三环通用插件模型**（Core 核心契约 + Standard Slots 标准槽位 + Open Extension 开放扩展面），绝不以最小公分母封闭各家 Harness 的原生特色；高频交互（如 Skill 胶囊选择、文件引用、模型/审批）在 Auriga 层以结构化意图统一，由驱动向下翻译为各家原生方言（如 Codex `$skill`、Pi `/skill:name`）。
- 配置传参默认支持 `Unset` 与 `Set(value)`，`Clear` 按字段级 `clearable` 能力如实声明；`actions` 支持结构化动作与自由文本斜杠命令两类形态。
- 两者均不具备 OS 级进程冻结式 `pause`，所有“暂停”均严格定义为**协作式中断当前回合或暂停下一轮派发**。
- **会话正文权威留在 Harness（零正文复制）与缓存保护**：完整对话历史、Prompt、上下文与原生缓存归 Harness 原生存储管理，Auriga 节点只持久化最小必要控制元数据，严禁向 `systemPrompt` 注入隐藏内容；`auriga-pi-host` 复用 CLI 同源 `createAgentSessionServices` 保证前缀字节一致，Codex 经共享 daemon 实现与原终端实时双端无感同步。
- **三个阶段的状态展示都优先保护原生运行和缓存**。Auriga 只汇总已有事件和经验证无副作用的只读信息。缺少依据时标明可见范围或同步缺口，不为补全进度额外调用模型或恢复会话。具体约束见 [Harness 运行时](../architecture/auriga-harness-runtime.md#状态观察与缓存保护)。

### 3. 尊重原生与两层审批安全模型
平台严格区分“平台控制层审批”与“Harness 原生行为”，绝不伪造 Harness 本身没有的安全门禁：
- **平台控制层审批**：阶段 2 的高风险委派/合并确认、阶段 3 的流程步骤级 `ApprovalGate`，由节点编排层统一控制，不依赖具体 Harness 实现。
- **Harness 原生审批与交互透传**：
  - **Codex CLI**：复用原生 Windows Sandbox 及 `item/commandExecution/requestApproval`、`item/fileChange/requestApproval`、`item/permissions/requestApproval`、`item/tool/requestUserInput` 服务端回调。
  - **Pi**：尊重 Pi 原生无内置工具审批与无沙箱行为，**Auriga 不向 Pi 强行注入工具拦截保安**，并在能力声明与 UI 上**明确告知用户 Pi 工具以本机账户权限直接执行**；仅原样透传用户自装 Pi 扩展弹出的 `ExtensionUI` 对话框（并在宿主侧接管超时与中断防卡死），且对不信任工作区显式指定全局默认 `sessionDir` 覆写项目配置防路径逃逸并设 `noExtensions: true`。
- **安全默认拒绝**：所有挂起审批与交互弹窗在超时、连接异常或参数非法时默认拒绝/取消，绝不静默放行。

### 4. 网络、认证与终端约束
- **首版仅支持局域网 + Tailscale/VPN**：客户端（Windows Tauri 桌面端、Web 网页端与手机浏览器/PWA）通过局域网或 Tailscale/VPN 经 **HTTPS JSON 控制命令 + WebSocket (`cursor` + 一次性 `ws-ticket`) 事件流**访问节点受保护控制入口。
- **一次扫码配对、长期记住连接与局域网降级**：首次通过节点短时一次性配对码/二维码完成设备登记，签发短期 `access_token` + 长期滚动可吊销 `refresh_token`（同源 Tailscale HTTPS 存持久化 `HttpOnly/Secure/SameSite=Strict` Cookie；桌面端存 OS 密钥环、跨站多节点及局域网明文 HTTP 降级端走受控 CORS 的 JSON Body 续期；局域网明文 HTTP 诚实降级为非 PWA 普通网页并提示风险），安全上下文配前端 `navigator.locks` + `BroadcastChannel` 互斥刷新，局域网明文 HTTP 降级走 `BroadcastChannel` 协调并辅以服务端 10–15s 并发宽限期防多标签页误杀，短期令牌到期前经 WS `auth.renew` 原地续期，支持节点侧一键吊销与超窗重放熔断。工作区访问仅接受 opaque `workspace_id`，禁止客户端直接传入任意绝对路径或原始 shell 命令字符串。

## 全周期明确非目标（首版不做）

- Linux 与 macOS 后台节点支持
- 公网暴露、NAT 穿透、自建公网 Relay 中继服务与多租户云同步
- 跨节点会话接管、跨节点群聊或跨节点 DAG 流程编排
- 原生 iOS/Android 移动 App 壳（首版手机端以 Web/PWA 接入）
- 将 Pi 包装或承诺为具备 OS 级强沙箱的隔离运行时
- 运行期任意脚本改写流程图或完整 BPMN 标准
- 第三方不可信插件市场与财务级多币种账本

## 前向兼容约束（阶段 1 必须为阶段 2/3 预留）

1. `ManagedSession` 预留 `owner_kind`、`owner_id` 与独立 `workspace_ref`（支持指向主工作区或 Git Worktree）。
2. `ApprovalRequest` 预留 `scope`（`tool_call` / `user_input` / `delegation` / `workflow_gate`）与 `timeout_policy`。
3. 节点状态变更与事件统一走单写入者事务、追加写 journal 与单调 `node_sequence`，确保阶段 2 的有序群聊和阶段 3 的流程状态机复用同一持久化与订阅管线。
4. 节点侧统一封装 Git Worktree 创建、检查点、差异读取与清理原语。

## 验收与验证总则

- 各阶段验收以各自需求文档中的黑盒验收表为准，所有验收项必须可转化为自动化测试或可复现操作检查，并覆盖断线、重启、并发冲突、节点隔离与越权等负向场景。
- 实测证据见 [harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md)。

## 已同步完成的架构与决策文档

基于本总纲与三阶段需求，已完成首版技术栈与模块架构裁剪并清理了冗余架构草稿（核对记录见 [architecture-pruning-2027-01-01.md](../verification/architecture-pruning-2027-01-01.md)）：

| 文档 | 收敛结论 |
| --- | --- |
| [001 技术选型](../decisions/001-auriga-technology-selection.md) | 对齐局域网/Tailscale + HTTPS 命令/WebSocket 事件流 + 双凭证记住连接、Windows 首版节点、共享双驱动+三环开放插件与 1 套共享源码 2 份前端产物 |
| [003 节点自包含运行时决策](../decisions/003-node-owned-orchestration.md) | 扩展为节点自包含托管三阶段统一模型，钉死零正文复制的三层数据所有权红线 |
| [004 架构裁剪与模块边界决策](../decisions/004-architecture-pruning-and-boundaries.md) | 确立三环开放能力、HTTP+WS 混合架构、零正文复制与 1 源码 2 产物 3 部署形态（其中 Crate 划分与节点内部分层已由 005 演进替代） |
| [005 统一插件 SPI、对等内置插件与节点四层底架决策](../decisions/005-plugin-spi-and-node-kernel.md) | 后端演进为 7 个正交 Rust crate + 1 桌面壳（纯契约 `auriga-plugin-spi` + 对等内置插件 `crates/plugins/{codex,pi}` + `auriga-node` 四层底架）与严格 4 个纯净前端 npm Workspaces |
| [总架构与模块边界](../architecture/auriga-architecture.md)、[Harness 运行时](../architecture/auriga-harness-runtime.md)、[流程编排设计](../architecture/auriga-workflow-orchestration.md) | 精简 7 篇高度重叠旧草稿，收敛为 3 篇正交的权威架构文档 |
