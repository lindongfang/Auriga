# 候选方案二：Rust 事件驱动控制平面

## 结论

Auriga 使用一个 Rust 控制平面保存任务事实、派发命令和重放任务状态。系统把任务状态变更写成追加事件，再由单写者协调器按任务分区消费事件。PostgreSQL 保存事件、投影和检查点。NATS JetStream 在多实例部署时承载事件通知和短期工作队列。插件通过版本化的进程协议接入，插件进程由独立的 runner 启动和回收。

这个方案把恢复能力放在控制平面的核心数据模型里。消息系统只负责传递通知，PostgreSQL 仍是事实来源。断线、重复投递和控制器重启不会改变任务的最终状态。

## 设计约束

- Rust 是服务端、协调器和插件 runner 的主语言。
- Web、桌面和手机端只调用同一套控制 API。
- 外部 Harness 进程是不可信边界。它不能直接写任务数据库。
- 任务状态必须可重放。一次命令最多产生一个逻辑效果。
- 每个并行 Agent 拥有自己的工作目录和输出通道。
- 初始版本部署为一个可水平扩展的控制平面，不拆成多个业务微服务。

## 整体形态比较

| 形态 | 优点 | 代价 | 适用性 |
| --- | --- | --- | --- |
| Rust 模块化单体，直接更新当前任务表 | 开发快，部署简单，查询直观 | 恢复依赖隐式状态，审计和重放困难，多个协调器容易争抢写入 | 适合原型，不满足长期恢复和交接 |
| Rust 事件驱动控制平面，事件表加投影 | 状态变更有审计记录，支持重放、检查点和交接，通知与事实解耦 | 需要事件版本、投影修复和幂等消费 | 采用 |
| 多服务工作流平台，Kafka 加独立调度服务 | 可独立扩展各子系统 | 初始运维和一致性成本高，业务边界还没有稳定 | 推迟到规模证据出现后 |

## 部署拓扑

```mermaid
flowchart LR
  UI[Web / Desktop / Mobile] --> API[Axum API]
  API --> AUTH[OIDC adapter]
  API --> DB[(PostgreSQL)]
  API --> OUTBOX[Outbox publisher]
  OUTBOX --> BUS[NATS JetStream]
  BUS --> COORD[Task coordinator]
  COORD --> DB
  COORD --> RUNNER[Plugin runner]
  RUNNER --> HARNESS[AI Harness process]
  RUNNER --> ART[Artifact store]
  API --> OTEL[OpenTelemetry]
  COORD --> OTEL
```

单实例开发模式可以省略 NATS。协调器在同一进程中读取 outbox。生产模式运行多个 API 实例和多个协调器实例。任务按 `task_id` 分区，同一任务的事件只有一个活跃写者。

## 模块边界

### `domain`

纯 Rust 领域类型和状态转移。它不依赖 Axum、SQLx、NATS 或具体插件。

核心类型包括：

```text
TaskId, RunId, NodeId, AgentId, EventId, CommandId, CheckpointId
TaskSpec { nodes: Vec<NodeSpec>, edges: Vec<Edge>, policy: RetryPolicy }
TaskState { phase: TaskPhase, version: u64, active_nodes: Set<NodeId>, ... }
TaskEvent { id, task_id, seq, kind, payload, occurred_at, actor }
TaskCommand { id, task_id, expected_version, kind, issued_by }
PluginManifest { plugin_id, protocol_version, capabilities, limits }
```

`TaskPhase` 是受限枚举：`Draft | Queued | Running | Paused | Recovering | Succeeded | Failed | Cancelled`。节点状态另有 `Pending | Ready | Running | Paused | RetryWait | Succeeded | Failed | Skipped`。领域函数接收当前状态和命令，返回一组事件或一个明确的拒绝原因。

### `control_api`

Axum HTTP API 和 WebSocket 订阅。API 只负责认证、输入解析、权限检查和调用领域服务。API 不直接改投影表。

推荐端点：

```text
POST   /v1/tasks
GET    /v1/tasks/{task_id}
POST   /v1/tasks/{task_id}/commands
POST   /v1/tasks/{task_id}/checkpoints
GET    /v1/tasks/{task_id}/events?after_seq=...
GET    /v1/tasks/{task_id}/stream   WebSocket
GET    /v1/plugins
POST   /v1/plugins/{plugin_id}/probe
```

命令请求带 `command_id` 和 `expected_version`。客户端重试相同 `command_id` 时返回原命令结果。版本冲突返回当前版本和可重试提示。

### `orchestrator`

协调器维护任务分区的顺序和租约。它从事件流重建 `TaskState`，调用领域转移，写入新事件和 outbox，再向 runner 发送执行指令。每次写入使用数据库事务和唯一约束 `(task_id, seq)`。

协调器只处理调度事实。插件输出先变成 `HarnessEvent`，再转换成领域事件。长时间工作在 runner 中执行，不能阻塞 API 或事件消费者。

### `plugin_sdk` 和 `plugin_runner`

插件 SDK 生成 manifest、协议结构和测试夹具。runner 负责：

- 校验 manifest 和协议版本。
- 为每次运行生成独立工作目录。
- 限制环境变量、文件路径、CPU 时间和输出大小。
- 通过 stdin/stdout 传输 JSON Lines，日志走 stderr。
- 为暂停、恢复、取消设置超时和强制终止策略。
- 在进程退出后上报 `Exited`，不猜测任务成功。

插件协议的最小消息：

```text
Start { run_id, workdir, input, checkpoint }
Pause { run_id }
Resume { run_id, checkpoint }
Cancel { run_id, reason }
DiscoverCapabilities {}
Event { run_id, event_id, kind, payload }
Snapshot { run_id, checkpoint, state }
```

本地插件使用 stdio。远程插件可以包一层 HTTPS 或 gRPC，但仍复用同一消息模型。插件不得以 Rust 动态库方式加载。动态库 ABI 会把编译器和依赖版本耦合到控制器。

### `workflow`

工作流编译器把用户提交的 DAG 转成不可变的 `TaskSpec`。编译时拒绝环、重复节点、未知依赖和不满足能力约束的节点。运行期只计算 ready 集合，不修改原始 DAG。

路由策略输出 `PluginSelection`，包括插件、能力、版本、区域和资源预算。自动选型只能从已注册能力和策略白名单中选择。模型调用本身不是路由器的隐含副作用。

### `collaboration`

群聊和 Agent 委派使用有序的 `ConversationMessage` 事件。每个 Agent 有独立 `agent_id`、工作目录和输出引用。消息顺序由 `(conversation_id, seq)` 约束。消息内容不写进共享任务状态对象，只通过事件和投影读取。

### `artifacts`

产物写入对象存储或本地内容寻址目录。数据库只保存 `ArtifactRef { digest, media_type, size, uri }`。提交产物前先写临时对象，再以摘要为键完成。任务事件只引用摘要，不嵌入大文件。

### `observability`

日志、指标和 trace 使用 OpenTelemetry。每个 `task_id`、`run_id`、`command_id` 和 `plugin_id` 进入 trace attributes。成本字段必须带来源、单位和采样时间。前端从投影读状态，从事件流读时间线。

## 关键状态与恢复

```mermaid
stateDiagram-v2
  [*] --> Draft
  Draft --> Queued: Submit
  Queued --> Running: Schedule
  Running --> Paused: Pause accepted
  Paused --> Running: Resume
  Running --> Recovering: lease expired or runner lost
  Recovering --> Running: checkpoint restored
  Recovering --> Failed: recovery policy exhausted
  Running --> Succeeded: all nodes done
  Running --> Failed: terminal error
  Running --> Cancelled: Cancel accepted
  Paused --> Cancelled: Cancel accepted
```

恢复流程读取最后一个持久化检查点和其后的事件。协调器先确认 runner 租约已过期，再启动同一 `run_id` 的恢复动作。插件收到检查点和幂等键。无法证明 Harness 已停止时，协调器保持 `Recovering`，避免重复产生副作用。

暂停、恢复和取消都使用命令表。命令处理前检查 `expected_version`，处理后写 `CommandAccepted` 或 `CommandRejected`。重放相同命令只返回已存结果。

## 数据存储

PostgreSQL 表的最小集合：

```text
tasks(task_id, spec_json, current_seq, current_phase, created_at)
task_events(task_id, seq, event_id, kind, payload_json, actor, occurred_at)
commands(command_id, task_id, expected_version, result_json, created_at)
checkpoints(checkpoint_id, task_id, run_id, seq, artifact_ref, created_at)
outbox(event_id, topic, payload_json, published_at)
plugins(plugin_id, manifest_json, status, last_probe_at)
artifacts(digest, media_type, size, uri, created_at)
```

`task_events` 是事实表。`tasks` 和列表查询表是可重建投影。`outbox` 与事件写入使用同一事务。NATS 消息带事件 ID，消费者以事件 ID 或 `(task_id, seq)` 去重。

PostgreSQL 是第一阶段的唯一持久化后端。Redis 只在测量证明热点缓存需要时加入。Kafka 只在事件吞吐、保留期或跨地域复制需求超过 NATS 和 PostgreSQL 的可接受边界时评估。

## 安全边界

- API 通过 OIDC 登录。每个命令检查租户、任务和操作权限。
- 插件以独立操作系统用户或容器运行，默认无网络和最小文件系统权限。
- runner 只传递经过白名单的环境变量和参数。
- 产物下载使用短期签名 URL。
- 事件和审计记录不可由普通任务身份删除。
- 插件 manifest 声明权限和能力。未经审批的能力不会被路由器选择。
- 控制命令带操作者身份，服务账号带调用来源。

对于桌面端本地 Harness，Tauri 前端只能调用本地 Rust sidecar 的受限命令。浏览器端不能直接连接 Harness。

## 端侧选择

| 端 | 选择 | 范围 |
| --- | --- | --- |
| Web | React + TypeScript + Vite，调用 Axum API 和 WebSocket | 主控制台、任务时间线、编排编辑器 |
| 桌面 | Tauri 2，复用 Web UI，Rust sidecar 连接本地插件 | 本地 Harness、系统托盘、离线缓存 |
| 手机 | 响应式 Web App，加入 PWA 安装和推送 | 监控、审批、暂停、恢复和取消 |

手机端第一阶段不做原生 UI。需要系统级后台执行、可靠推送或复杂本地 Harness 后，再评估 Tauri mobile。这样可以先交付远程监控闭环，不把移动端构建和分发绑进控制平面。

## 分阶段交付

### P0，骨架和验证

- 建立 Cargo workspace：`domain`、`control-api`、`orchestrator`、`plugin-sdk`、`plugin-runner`。
- 定义事件版本、命令幂等键、状态机和插件协议。
- 用内存事件仓库跑状态转移测试。
- 用一个假的 stdio plugin 证明启动、事件、退出和重启恢复。

验收是重放同一事件流得到同一 `TaskState`，重复命令不产生第二个逻辑效果。

### P1，单机垂直切片

- Axum API、PostgreSQL 事件表和 outbox。
- 一个 Harness 插件，支持发现、启动、取消、恢复。
- Web 任务列表、详情、事件流和控制按钮。
- 本地对象存储适配器和检查点。

验收是控制器重启后任务能从检查点继续，断开 WebSocket 后客户端能按 `after_seq` 补齐事件。

### P2，并行和远程控制

- DAG 编译和 ready 队列。
- 多 Agent 独立工作目录和有序群聊。
- OIDC、租户权限、签名产物 URL。
- NATS JetStream、多协调器租约和故障转移。
- PWA 推送和移动端控制。

验收是一个任务的并行节点互不覆盖工作区，协调器故障后只产生一个有效执行。

### P3，扩展能力

- 插件市场或组织内注册表。
- 成本归集、策略路由和失败转移。
- 审计导出、跨地域复制和更细的资源隔离。

以下内容不在初始化阶段：多租户计费、跨云调度、任意代码在线安装、Kafka 集群、原生手机后台 Harness、自动修改用户代码。

## 风险和缓解

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| Harness 无法可靠暂停 | 任务状态与进程状态分离 | 先支持能力声明，缺少暂停能力时只提供安全取消和检查点恢复 |
| 事件版本变更破坏重放 | 历史任务无法恢复 | 事件 schema 带版本，保留迁移函数，加入固定回放夹具 |
| 插件输出过量 | 数据库和 UI 被打满 | runner 限制速率和大小，日志存对象，事件只保留摘要 |
| 多协调器重复执行 | 外部副作用重复 | 租约、幂等键、执行意图记录和恢复前的进程确认 |
| 共享工作区冲突 | Agent 互相覆盖产物 | 默认每个 Agent 独立目录，显式合并才发布到任务产物 |
| NATS 失效 | 实时通知延迟 | PostgreSQL outbox 可重放，API 可按序号轮询补偿 |
| Rust 生态缺少某个 Harness SDK | 接入速度下降 | 插件协议优先支持 stdio JSON Lines，SDK 只提供便利层 |

## 官方资料

- Rust 2024 Edition Guide: <https://doc.rust-lang.org/edition-guide/rust-2024/index.html>
- Tokio: <https://tokio.rs/>
- Axum: <https://docs.rs/axum/latest/axum/>
- Tauri 2: <https://v2.tauri.app/>
- PostgreSQL: <https://www.postgresql.org/docs/current/>
- NATS JetStream: <https://docs.nats.io/nats-concepts/jetstream>
- OpenTelemetry Rust: <https://opentelemetry.io/docs/languages/rust/>
- JSON Lines: <https://jsonlines.org/>

## 候选方案的比较结论

这个候选比直接更新任务表更适合任务恢复、交接和审计。它比一开始拆成 Kafka、调度器、投影器和多个远程服务更容易验证。事件表是事实来源，消息系统可以替换。Rust 组件之间通过领域类型和版本化协议连接，客户端只依赖稳定的 HTTP 和 WebSocket 合约。
