# 候选方案一：Rust 模块化控制平面 + 隔离 Runner

> 注：本文为早期按中央控制平面模型生成的历史架构候选归档（详见 `../README.md`），保留用于记录设计演进过程，不作为当前实施依据。

## 一句话决策

使用 Rust 实现控制平面、调度器、Runner 宿主与共享领域库。第一版控制平面保持模块化单体，每个 Harness 运行在独立的 Runner 进程中；使用 WebAssembly Component 承载可移植的低信任插件，使用子进程适配器承载需要原生 CLI 的 Harness；使用 PostgreSQL 作为权威数据源，使用 NATS JetStream 负责持久化投递与扇出。

## 两种形态对比

| 形态 | 边界 | 优势 | 代价 | 裁决 |
| --- | --- | --- | --- | --- |
| A. 模块化单体 + 独立 Runner | 单一 `auriga-gateway` 二进制包含 API、调度器、工作流引擎与事件网关；`auriga-runner` 按执行池独立进程运行；插件宿主以 WASM Component 或子进程形式运行 | 任务状态与 outbox 记录处于同一事务边界；本地开发简单；工作流状态所有权单一清晰；Runner 崩溃不会破坏控制平面 | 初期控制平面需作为整体扩缩容；模块边界需依靠测试与 lint 规则守住 | v1 选定。这是支持恢复与远程控制的最小可行形态 |
| B. 微服务拆分 | 拆分 API、调度器、工作流、插件驱动注册表、事件网关与观测服务，各服务独立部署且往往各自持有数据库 | 独立扩缩容与故障域隔离；团队可独立发布各服务 | 跨服务状态流转变成分布式事务；在流量尚未证明需要拆分前，本地搭建与调试成本高昂 | 保留作后续按需抽离目标，仅在实测负载或明确故障域需要时拆分 |

## 选定系统形态

```text
Web PWA / Tauri desktop / Tauri mobile
                |
         HTTPS + WebSocket
                |
        auriga-gateway (Rust)
  API | auth | workflow | scheduler | events
                |
      PostgreSQL + object storage
                |
          outbox publisher
                |
       NATS JetStream subjects
                |
    auriga-runner pools (Rust)
     |                    |
 WASM plugin host     subprocess adapter
     |                    |
 Harness process or remote Harness endpoint
```

控制平面拥有任务意图、工作流状态、命令幂等记录、检查点与结果引用；Runner 拥有单次执行尝试的租约并上报执行事实；插件负责标准 Harness 协议与具体 Harness 实现之间的转换。

## 运行时组件

### `auriga-gateway`

使用单一 Rust workspace，内部按明确所有权划分模块：

- `api`：REST 与 WebSocket 端点，以 Axum 作为适配层。
- `auth`：OIDC 登录、会话或 token 校验、角色检查与租户隔离检查。
- `domain`：纯状态转移与命令校验逻辑。
- `workflow`：DAG 校验、依赖就绪判定、重试策略与失败路由。
- `scheduler`：选择 Runner 池并创建执行尝试。
- `driver-registry`：管理插件清单、能力、健康状态与兼容性。
- `checkpoint`：读写带版本号的任务检查点。
- `events`：将已提交的 outbox 记录转换为流消息与 WebSocket 投影。
- `persistence`：SQLx 查询与迁移，数据库行类型严格私有于该模块。
- `telemetry`：tracing、指标与结构化日志。

对外领域 API 使用 Rust 枚举与 newtype 标识，HTTP 与数据库类型严格留在系统边界层。

### `auriga-runner`

Runner 是带有并发上限的长驻进程，负责认领执行租约、拉起单次插件调用、流式上报进展并在崩溃后对账。Runner 严禁直接写任务状态，只向控制平面回报事实与命令结果。

一个 Runner 池包含：

- 池标识与能力标签
- 最大并发执行尝试数
- 受信任执行类别（如 `wasm`、`native-subprocess` 或 `remote`）
- 可选工作区根目录
- 心跳周期与租约时长

Runner 使用本地追加写尝试日志（attempt journal）辅助重启恢复。该日志不是系统权威数据源，仅作为重放辅助，使 Runner 在进程重启后能将尝试状态回报为 `unknown`、`running`、`succeeded` 或 `failed`。

### 插件宿主

在统一清单合同下支持两种插件形态：

1. `WasmComponent`：使用 WebAssembly Component Model 与 WIT 定义标准插件接口，显式授予网络目标、工作区访问、密钥句柄与子进程权限，由宿主强制施加资源限制。
2. `NativeSubprocess`：当 Harness 需要原生 SDK、本地二进制或平台特定集成时，使用签名可执行适配器，通过 stdin 与 stdout 通信同一套标准协议；宿主施加进程超时、资源上限及继承环境变量白名单。

严禁向控制进程加载任意 Rust 动态库，确保缺陷插件崩溃时仅影响自身宿主而不波及任务状态或其他租户。

插件清单结构如下：

```text
PluginManifest {
  plugin_id: PluginId,
  version: Semver,
  protocol_version: ProtocolVersion,
  execution_kind: Wasm | NativeSubprocess | Remote,
  capabilities: Set<Capability>,
  commands: Set<LifecycleCommand>,
  events: Set<EventKind>,
  auth_requirements: AuthRequirements,
  artifact_kinds: Set<ArtifactKind>,
  digest: Sha256,
  signature: Signature,
}
```

驱动注册表仅在完成签名验证、协议兼容性校验与能力校验后才接纳插件。

## 领域模型

使用一个聚合承载任务意图，使用一份追加写执行历史记录过程，严禁把并发更新直接序列化进同一个可变 JSON 文档。

```text
Task {
  task_id: TaskId,
  tenant_id: TenantId,
  definition_version: DefinitionVersion,
  workflow: Workflow,
  status: TaskStatus,
  current_checkpoint: Option<CheckpointRef>,
  workspace: WorkspaceRef,
  git: GitRef,
  cost: CostSummary,
  created_at: Timestamp,
  updated_at: Timestamp,
  revision: Revision,
}

Workflow {
  nodes: Map<NodeId, Node>,
  edges: Set<Edge>,
  failure_policy: FailurePolicy,
}

Node {
  node_id: NodeId,
  kind: HarnessInvocation | HumanApproval | Transform | Join,
  requirements: CapabilityQuery,
  retry: RetryPolicy,
  timeout: Duration,
  input_refs: Vec<ArtifactRef>,
}

ExecutionAttempt {
  attempt_id: AttemptId,
  task_id: TaskId,
  node_id: NodeId,
  runner_id: RunnerId,
  lease: Lease,
  status: AttemptStatus,
  idempotency_key: IdempotencyKey,
  checkpoint_ref: Option<CheckpointRef>,
}
```

`TaskStatus` 使用枚举建模而非一组布尔标志：

```text
Draft -> Queued -> Running -> Paused -> Running
Running -> Succeeded
Running -> Failed
Running -> Cancelling -> Cancelled
Running -> Recovering -> Queued
Paused -> Cancelled
```

领域状态转移函数接收当前聚合、命令与操作者上下文，返回新聚合加领域事件或结构化拒绝结果，不直接调用 HTTP、NATS、插件或数据库。

## 生命周期命令与幂等性

所有变更请求必须携带 `Idempotency-Key`。控制平面持久化记录该键、操作者、命令哈希、返回结果与目标修订号：相同键重复提交直接返回原结果；相同键提交不同命令内容返回 `409 Conflict`。

支持命令包括：`CreateTask`、`StartTask`、`PauseTask`、`ResumeTask`、`CancelTask`、`RetryNode`、`HandoffTask`、`ApproveNode`、`AttachRunner`、`RegisterPlugin`。

调度器采用事务型 outbox：单一数据库事务同时写入状态转移、执行尝试与 outbox 记录，后续由发布器推送至 JetStream，依托唯一事件 ID 与消费端去重保证安全重投。

命令处理流程如下：

1. 读取任务当前修订号与命令幂等键。
2. 除非命令显式声明可交换，否则拒绝陈旧修订号。
3. 执行纯领域状态转移。
4. 通过乐观修订号检查写入聚合更新。
5. 在同一事务中将领域事件写入 outbox。
6. 返回最新修订号。

Runner 仅在持久化本地执行意图后才确认命令。控制平面将心跳丢失视为租约过期，在通过单调递增的 lease epoch 隔离旧尝试后，才创建新的执行尝试。

## 远程客户端

Web、桌面与移动端共享同一套 API 合同：

- REST 负责任务创建、流程定义、插件注册、产物列表与分页历史查询。
- WebSocket 负责任务投影、进度事件、Runner 健康状态与群聊消息。
- 客户端通过 REST 或命令端点提交生命周期命令，不直接向 NATS 发布消息。
- WebSocket 网关订阅租户级投影流，并在发送帧前执行权限过滤。
- 服务端在每条投影中附带 `task_revision` 与 `event_id`，客户端丢弃旧修订号并在检测到缺口后拉取快照。

当产品需要原生通知、本地工作区控制或持久控制连接时，采用 Tauri 2 打包桌面与移动端并复用同一 Web 前端；在尚无需应用商店分发前优先交付响应式 Web PWA。

## 多 Harness 协作与群聊

将协作建模为任务级协作房间与全局有序消息：

```text
CollaborationRoom {
  room_id: RoomId,
  task_id: TaskId,
  sequence: u64,
  members: Map<ParticipantId, MemberRole>,
}

RoomMessage {
  room_id: RoomId,
  sequence: u64,
  sender: ParticipantId,
  kind: UserText | AgentText | ToolEvent | SystemEvent,
  body: MessageBody,
  causation_id: EventId,
  created_at: Timestamp,
}
```

数据库在单写入事务中分配房间序列号，写入 outbox 后由 NATS 分发已提交消息。客户端将序号缺口展示为可恢复状态并拉取缺失区间。Agent 间消息统一经由控制平面路由，确保鉴权、定序与审计集中一致。

## 工作流与路由

在边界接收并严格校验版本化 DAG 流程定义：

- 拒绝环路、缺失节点引用与重复节点 ID
- 确保所有输入均来自前驱节点或任务初始输入
- 校验重试次数上限与超时边界
- 校验每个节点需求均存在匹配的插件能力或显式回退策略

调度器依据已提交节点结果计算就绪节点，综合能力标签、健康度、租户策略、工作区亲和性、成本等级与容量选择 Runner，并将选择依据和策略版本持久化为 `RoutingDecision`。重试默认沿用原路由决策，除非策略显式允许重选。

失败路由显式定义于 `FailurePolicy`：

```text
FailurePolicy {
  on_timeout: Retry | FailTask | RouteTo(NodeId),
  on_plugin_error: Retry | RouteTo(NodeId) | FailTask,
  on_runner_loss: Recover | Retry | FailTask,
  max_task_retries: u32,
}
```

首版调度器不引入动态 AI 路由，先使用确定性能力与策略规则；后续若增加可选规划器，其生成的签名流程版本也必须通过同一校验器。

## 连续性、检查点与交接

检查点是带 schema 版本号的内容寻址记录：

```text
Checkpoint {
  checkpoint_id: CheckpointId,
  task_id: TaskId,
  node_id: NodeId,
  schema_version: u16,
  phase: String,
  workspace: WorkspaceRef,
  git: GitRef,
  artifact_refs: Vec<ArtifactRef>,
  next_action: NextAction,
  plugin_state: Option<OpaqueStateRef>,
  created_by_attempt: AttemptId,
  digest: Sha256,
}
```

元数据存入 PostgreSQL，大型检查点载荷存入 S3 兼容对象存储：先上传至临时对象键、校验摘要，再在同一数据库事务中提交不可变检查点引用。交接（handoff）基于已接受检查点创建新尝试并令旧 Runner 的 lease epoch 失效；新 Runner 恢复前需上报协议版本与工作区兼容性，若插件无法恢复则由控制平面显式生成 `RestartFromNode` 动作并给出用户可见原因。

## 存储与消息机制

- PostgreSQL 16+ 作为任务状态、流程版本、尝试、命令、消息、插件清单与审计记录的权威存储。
- 尽可能使用 SQLx 编译期校验查询，迁移脚本保留在控制平面包内。
- 使用 outbox 表记录已提交事件，对业务边界需精确一次语义的消费者使用 inbox / 去重表。
- 使用 S3 兼容对象存储保存日志、检查点、转录、差异与结果产物。
- 使用 NATS JetStream 实现持久化流、消费者、重放与重投（详见 [JetStream](https://docs.nats.io/concepts/jetstream)）。
- 仅在实测证明 PostgreSQL 无法承载短期限流或在线状态时再引入 Redis，绝不把 Redis 当作任务状态存储。

## API 与协议概览

在 `/api/v1` 下暴露版本化 HTTP API：

- `POST /tasks`：创建任务并返回 `task_id`、`revision` 与 `status`。
- `POST /tasks/{task_id}/commands`：携带幂等键提交生命周期命令。
- `GET /tasks/{task_id}`：返回当前任务投影与检查点引用。
- `GET /tasks/{task_id}/events?after=`：按序返回事件范围。
- `POST /plugins`：注册签名插件清单。
- `GET /plugins?capability=`：按能力发现可用插件。
- `POST /tasks/{task_id}/handoffs`：发起基于检查点的交接。
- `GET /tasks/{task_id}/artifacts`：列出不可变产物引用。
- `GET /ws`：升级为租户作用域的 WebSocket 事件流。

Runner 协议采用带类型的信封格式：

```text
RunnerEnvelope {
  protocol_version: ProtocolVersion,
  message_id: MessageId,
  correlation_id: CorrelationId,
  lease_epoch: u64,
  kind: Command | Fact | Heartbeat | Ack,
  payload: Bytes,
}
```

对外 API 使用 JSON，Runner 通道初期同样采用 JSON 降低适配器开发成本，待实测出现大体积日志瓶颈后再单独拆分帧流。

## 安全与隔离

- 通过 OIDC 完成用户认证，并将声明映射至租户与角色。
- 对每次任务、房间、产物、插件与 Runner 访问执行租户与任务策略授权。
- 密钥值存放于外部密钥管理系统，仅向插件下发短期密钥句柄，绝不写入任务事件或检查点。
- 对插件包签名并记录摘要与签名者身份。
- WASM 运行时配置显式宿主函数与资源上限，将其视为能力边界而非覆盖全部宿主威胁的绝对沙箱。
- 原生适配器以独立 OS 进程运行，使用精简环境变量、专用账户、超时、CPU/内存上限且不继承控制平面令牌。
- 依插件能力与 Runner 池策略限制出站网络；日志进入对象存储或事件流前脱敏疑似密钥内容。
- 审计全部生命周期命令、权限决策、插件安装、交接与产物访问。

## 可观测性与结果管理

在控制平面、Runner 与插件中统一接入 `tracing` 与 OpenTelemetry，为每个任务记录根 trace 并按节点与尝试记录 span，重点追踪任务排队/运行/暂停/恢复耗时、尝试成功/重试/超时/租约丢失/取消次数、插件启动与能力发现失败、token 用量与成本估算来源、产物上传与检查点校验失败、WebSocket 延迟与缺口恢复。OpenTelemetry Rust 状态参考 [OpenTelemetry Rust](https://opentelemetry.io/docs/languages/rust/)。

执行结果采用带类型的不可变引用，而非无界响应正文：

```text
ArtifactRef {
  artifact_id: ArtifactId,
  kind: Log | Transcript | Diff | Checkpoint | Report | Binary,
  uri: ObjectUri,
  digest: Sha256,
  media_type: String,
  size_bytes: u64,
  produced_by: AttemptId,
}
```

## 部署拓扑

- **本地开发**：通过 Docker Compose 运行 `auriga-gateway`、1 个 `auriga-runner`、PostgreSQL、NATS 与 MinIO，用 Fake Harness 插件跑生命周期与恢复测试。
- **单节点生产**：控制平面、Runner 池、PostgreSQL、NATS 与对象存储部署在单机或小型集群，保持 Runner 进程与控制进程隔离。
- **多节点生产**：负载均衡后部署多副本无状态控制平面，通过 PostgreSQL 行锁与乐观修订号保障所有权；NATS 集群持久化部署；工作区留在 Runner 本地并以 opaque workspace ID 引用。v1 不引入 Kubernetes 或服务网格。

## 初始技术栈边界

在 `rust-toolchain.toml` 固定受支持的 Rust 稳定版，应用协议版本独立于 Rust 与 crate 版本。

| 领域 | 选择 |
| --- | --- |
| 语言 | Rust stable |
| 异步运行时 | Tokio（[Tokio](https://tokio.rs/)） |
| HTTP 与 WebSocket | Axum + tower 中间件 |
| 序列化 | Serde JSON |
| 数据库 | PostgreSQL + SQLx |
| 消息队列 | NATS JetStream |
| 对象存储 | S3 兼容 API |
| 插件沙箱 | WebAssembly Component Model + WIT |
| 原生适配器 | 签名子进程 + stdin/stdout |
| Web 客户端 | React + TypeScript + 共享生成 API 客户端 |
| 桌面与移动端 | 按需使用 Tauri 2（[Tauri](https://tauri.app/)） |
| 遥测 | `tracing` + OpenTelemetry + Prometheus 导出 |
| 认证 | OIDC + 短期访问令牌 |
| 部署 | 本地 Docker Compose，后续容器平台 |

## 分阶段交付路径

1. **基础底座**：搭建 Rust workspace、领域模型、状态转移、数据库迁移、契约测试、tracing 与 Fake 插件。
2. **单 Harness 垂直切片**：接入 1 个子进程适配器、1 个 Runner 池、日志、检查点与 REST/WebSocket 投影，验证暂停、恢复、取消、崩溃恢复与重复命令。
3. **驱动注册与隔离**：补齐签名清单、能力发现、WASM 宿主限制与原生进程限制。
4. **工作流 DAG**：补齐版本化流程、join、重试、失败路由、路由决策与产物引用。
5. **协作**：补齐协作房间、有序消息、Agent 成员与任务级授权。
6. **多端客户端**：先交付 Web，再按需加入 Tauri 桌面与移动端打包。
7. **运维与演进**：补齐成本看板、保留策略、备份回滚与压测，仅在实测瓶颈出现时拆分服务。

## v1 明确非目标

- 不在控制进程内执行任意代码
- 不引入绕过流程校验的动态 LLM 规划器
- 不对外部 Harness 承诺端到端精确一次执行（平台提供至少一次投递 + 幂等键 + 租约隔离）
- 不支持跨 Runner 共享可变工作区
- 不引入服务网格、多地域双活或跨租户共享任务
- 响应式 Web 稳定前不开发独立原生移动 UI

## 主要风险与缓解

| 风险 | 影响 | 缓解方式 |
| --- | --- | --- |
| 各 Harness 取消与恢复语义不一致 | 表面已恢复但外部进程仍在运行 | 能力清单显式标记生命周期支持，插件回报真实状态，控制平面暴露 `unknown` 并强制对账 |
| 外部 Harness 非幂等 | 重试导致重复执行 | 记录 attempt ID 与操作键，由插件实现去重，不可重试操作强制审批 |
| WASM 无法覆盖所需原生集成 | 沙箱阻塞交付 | 保留签名子进程适配器并施以 OS 级隔离 |
| Runner 启动 Harness 后断网 | 重复尝试或结果丢失 | 通过 lease epoch、本地 journal、对账握手与显式 `unknown` 状态收敛 |
| 事件流延迟 | UI 展示陈旧状态 | API 返回修订号，WebSocket 附缺口标记，客户端拉取快照与缺失范围 |
| 成本数据不完整 | 报表误导用户 | 每条成本样本记录来源与置信度，明确标注估算值 |
| 单控制二进制体积过大 | 部署慢或故障噪声大 | 严守模块所有权，仅按实测热点拆出独立服务 |

## 实施前待验证证据

- 在 lockfile 中固定 Rust、Tokio、Axum、SQLx、Tauri、NATS 客户端与 Wasmtime 精确版本。
- 运行 WASI Component Model 插件契约概念验证，确认运行时支持所需接口。
- 在预期命令与事件速率下实测 PostgreSQL 与 JetStream 表现，不以文档示例假设吞吐。
- 使用真实适配器验证目标 Harness 的暂停、恢复、取消、检查点与成本接口。
