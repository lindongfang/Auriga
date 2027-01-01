# 候选三：模块化单体控制面与可拆分执行面

## 结论

Auriga 第一阶段采用一个 Rust 模块化单体作为控制面。调度、任务状态、插件注册、编排、消息、检查点和观测写入同一个 PostgreSQL 数据库。每个 Harness 运行在独立的插件进程中。执行进程拥有自己的工作区、租约和事件序列。

控制面只保存任务事实和命令结果。它不把 Harness 的内部会话状态复制成第二套业务模型。Harness 通过版本化的 JSON-RPC 插件协议报告事件和检查点。

当单体的任一模块出现独立的吞吐或故障边界时，再从 `ports` 接口拆出服务。第一阶段不引入消息中间件。数据库事务加 outbox 表提供可靠事件发布。拆分阶段可以把 outbox 消费者换成 NATS JetStream，而不改变领域命令。

## 两种整体形态

| 形态 | 结构 | 优点 | 代价 | 适合阶段 |
| --- | --- | --- | --- | --- |
| A. 模块化单体加独立执行进程 | 一个 Axum 控制面，多个插件进程，PostgreSQL 和对象存储 | 事务边界清楚，部署少，调试简单，适合初始化 | 控制面故障影响所有新命令，需要后续拆分 | 第一阶段和早期生产 |
| B. 从第一天拆成 API、调度器、编排器、消息服务、观测服务 | 服务之间通过 NATS JetStream 和 RPC 交互 | 服务可以独立扩容和发布 | 分布式一致性、追踪和本地开发复杂，早期功能会被协议拖慢 | 规模已知且团队有运维能力 |

选择 A。它保留模块边界和事件合同，避免为尚未测量的规模支付分布式系统成本。

## 运行时拓扑

```text
桌面 Tauri / Web React / 手机 PWA
             | HTTPS + WebSocket
             v
      auriga-server, Rust Axum
   API | 命令 | 调度 | 编排 | 投影
             |
     PostgreSQL + transactional outbox
             |                    \
             |                     \ S3-compatible object store
             v
      plugin supervisor -------- artifacts and logs
       |       |       |
   harness A  harness B  harness C
   JSON-RPC over stdio, one process per attempt
```

控制面和插件进程可以在同一主机上运行。远程执行节点通过一个受限 worker 连接到控制面。worker 不直接接受公网请求。

## 模块边界

Rust workspace 使用这些 crate。每个 crate 只依赖左侧模块。

- `domain`。定义任务、工作项、尝试、插件、消息、检查点和产物引用。定义状态机和不变量。这里没有网络、数据库或框架类型。
- `application`。处理 `CreateTask`、`StartTask`、`PauseTask`、`ResumeTask`、`CancelTask`、`DelegateWork` 和 `RecoverAttempt`。命令处理器读取聚合当前状态，再生成事件。
- `ports`。定义 `TaskRepository`、`EventStore`、`HarnessGateway`、`ArtifactStore`、`WorkspaceManager`、`Clock` 和 `CommandBus`。
- `adapters-http`。Axum 路由、身份验证、请求解析、WebSocket 订阅和错误映射。外部 JSON 在这里解析成领域命令。
- `adapters-postgres`。SQLx 查询、事务、outbox、租约和投影。数据库行不能穿过 adapter 边界。
- `adapters-plugin`。插件进程管理、JSON-RPC 编解码、能力发现、心跳和退出码映射。
- `scheduler`。扫描可运行工作项，取得带 fencing token 的租约，提交执行尝试。它调用 `application`，不直接修改数据库表。
- `observability`。OpenTelemetry trace、指标和结构化日志。成本和错误作为领域事件写入。

每个模块有一个持久化写入口。只读查询使用投影表或明确的查询接口。

## 核心数据模型

标识符使用带名称的 Rust newtype。外部字符串在 HTTP、插件和数据库边界解析后才能进入领域。

```text
TaskId, WorkItemId, AttemptId, HarnessId, MessageId, CheckpointId, ArtifactId
```

`Task` 是用户看到的聚合。`WorkItem` 是 DAG 中的一个节点。`Attempt` 是一次执行，允许重试和 Harness 切换。`AgentSession` 记录一次 Harness 会话，但不拥有任务状态。

```text
Task {
  id: TaskId,
  revision: u64,
  status: TaskStatus,
  workflow_version: String,
  workspace: WorkspaceRef,
  next_action: NextAction,
  created_at: Timestamp,
  updated_at: Timestamp
}

WorkItem {
  id: WorkItemId,
  task_id: TaskId,
  depends_on: Vec<WorkItemId>,
  policy: ExecutionPolicy,
  status: WorkItemStatus,
  active_attempt: Option<AttemptId>
}

Attempt {
  id: AttemptId,
  work_item_id: WorkItemId,
  harness_id: HarnessId,
  attempt_no: u32,
  lease: Option<Lease>,
  checkpoint: Option<CheckpointId>,
  status: AttemptStatus,
  idempotency_key: String
}

Checkpoint {
  id: CheckpointId,
  attempt_id: AttemptId,
  phase: String,
  git_ref: String,
  workspace_digest: String,
  artifact_ids: Vec<ArtifactId>,
  next_action: NextAction,
  created_at: Timestamp
}
```

事件使用 `EventEnvelope { event_id, aggregate_id, aggregate_revision, occurred_at, causation_id, correlation_id, payload }`。同一聚合只接受下一个 `aggregate_revision`。重复事件按 `event_id` 去重。

## 任务状态机

控制面只允许状态机表中的转换。

```text
Draft -> Queued -> Running -> Paused -> Running
Running -> CancelRequested -> Cancelled
Running -> Failed
Running -> Succeeded
Failed -> Queued          retry or fallback
Paused -> CancelRequested -> Cancelled
```

`Attempt` 另外记录 `Starting`, `Active`, `Checkpointing`, `Exited`, `Lost`, `Succeeded` 和 `Failed`。`Task` 的最终状态来自所有工作项的结果。暂停只阻止新执行和向 Harness 发送的可中断命令。取消通过幂等命令和租约回收完成。

## 插件合同

插件是独立进程，不是动态库。这样可以跨语言接入现有 Harness，并把崩溃和依赖冲突限制在插件进程。

插件启动时发送 `PluginManifest`。

```text
PluginManifest {
  protocol_version: "auriga.plugin.v1",
  plugin_id: String,
  version: String,
  capabilities: Set<Capability>,
  supported_operations: Set<Operation>,
  resource_limits: ResourceLimits
}
```

能力包括 `start`、`pause`、`resume`、`cancel`、`discover`、`stream_events`、`checkpoint` 和 `handoff`。服务端只把已声明且经过策略允许的操作暴露给客户端。

服务端向插件发送 `StartAttempt`、`ControlAttempt`、`RequestCheckpoint` 和 `DescribeCapabilities`。插件返回带 `attempt_id`、单调 `sequence` 和 `dedupe_key` 的事件。事件乱序或重复时，服务端按序列和去重键处理。插件不能直接写控制面数据库。

资源限制包括 CPU、内存、并发数、网络访问、文件系统路径、环境变量白名单和最长无心跳时间。执行命令使用 `tokio::process::Command` 的参数数组，不经过 shell。

## 远程访问

- HTTP API 负责查询、命令提交和分页读取。
- WebSocket 负责任务事件和命令确认。每个订阅带 `cursor`，客户端断线后从事件投影继续读取。
- Web 应用使用 React、TypeScript 和 Vite。
- 桌面应用使用 Tauri 2，复用 Web 前端并提供本地工作区选择和系统通知。
- 手机先使用响应式 PWA。只有后台执行、深度通知或设备能力要求明确时才增加原生移动壳。

登录采用 OIDC。服务端在边界验证 issuer、audience、签名和过期时间，再把身份解析成 `Principal`。权限使用项目级 RBAC，并在每个命令中检查资源归属和能力策略。

## 多 Harness 协作与消息顺序

一个 `Task` 可以包含多个 `WorkItem`。每个工作项有一个或多个尝试，但同一时间最多一个活动尝试。`Delegation` 记录父工作项、子工作项、输入产物和完成条件。

群聊消息写入 `conversation_messages`，每个会话由一个数据库序列分配 `sequence`。消息内容不可变。发送者只能追加自己的消息，服务端产生系统消息。UI 按 `sequence` 显示，不用客户端时间排序。

并行 Agent 不共享同一个工作区目录。每个尝试使用自己的目录。合并由一个明确的 `IntegrationWorkItem` 完成，结果是新的 git ref 和冲突报告。

## 编排与智能路由

工作流是版本化的 DAG。节点只引用节点 ID，不把运行状态写回工作流定义。

```text
WorkflowDefinition {
  version: String,
  nodes: Map<WorkItemId, NodeSpec>,
  edges: Vec<(WorkItemId, WorkItemId)>,
  retry_policy: RetryPolicy,
  fallback_policy: FallbackPolicy,
  routing_policy: RoutingPolicy
}
```

调度器根据依赖完成、租约状态和路由策略选择 Harness。路由只读取声明能力、资源预算、成本上限和历史失败率。第一阶段使用确定性规则。模型驱动路由必须在离线评估后再启用。

每个状态改变命令带 `idempotency_key`。服务端用唯一键和当前版本检查重复请求。租约含 `lease_id`、`fencing_token`、`owner_id`、`expires_at`。写入结果时必须携带当前 fencing token，旧 worker 不能覆盖新尝试。

## 连续性、产物和 Git

检查点是不可变记录。它引用 Git commit 或工作树摘要、产物对象、阶段名和下一步动作。恢复操作读取最新有效检查点，创建新的 `Attempt`，不复用已失效的进程。

产物写入对象存储，数据库只保存内容摘要、大小、媒体类型、来源尝试和保留策略。上传使用临时对象和校验后的原子提交。代码差异由服务端读取指定 git ref 生成，不让插件伪造 diff 摘要。

## 观测和结果

每个命令、尝试和插件调用有 `trace_id` 和 `correlation_id`。记录以下事实。

- 状态变更和耗时
- 队列等待时间和租约续期
- Harness 输入输出 token 或供应商计费单位
- 成本估算及价格表版本
- 退出码、错误分类和重试原因
- Git ref、差异统计和产物摘要

指标和 trace 发送到 OpenTelemetry Collector。业务事件仍写入 PostgreSQL，避免把审计事实只放在外部观测系统。

## 技术栈

| 层 | 选择 |
| --- | --- |
| 服务端 | Rust 2024 edition，Tokio，Axum，Serde，thiserror，tracing，OpenTelemetry |
| 数据库 | PostgreSQL 16 或更高版本，SQLx，事务 outbox，JSONB 只存插件扩展字段 |
| 对象存储 | S3 API，开发环境可用 MinIO |
| 实时通道 | Axum WebSocket，断线用 cursor 恢复 |
| 前端 | React、TypeScript、Vite、TanStack Query |
| 桌面端 | Tauri 2 |
| 移动端 | 响应式 PWA，后续按需求评估 Tauri mobile |
| 插件协议 | 版本化 JSON-RPC over stdio，跨语言 SDK 逐步提供 |
| 认证 | OIDC、短期 access token、项目级 RBAC |
| 交付 | Cargo workspace、Docker 镜像、PostgreSQL 迁移、OpenTelemetry Collector |

官方文档入口包括 [Tokio](https://tokio.rs/)、[Axum](https://docs.rs/axum/latest/axum/)、[SQLx](https://github.com/launchbadge/sqlx)、[Tauri](https://tauri.app/)、[OpenTelemetry Rust](https://opentelemetry.io/docs/languages/rust/) 和 [PostgreSQL](https://www.postgresql.org/docs/)。具体版本在实现前以锁定的 `Cargo.lock`、`package-lock.json` 和部署镜像为准。

## 部署和故障处理

单机部署包含 `auriga-server`、插件 supervisor、PostgreSQL 和对象存储。生产环境把插件 worker 放在受限节点，控制面通过 mTLS 连接。

服务重启后执行恢复循环。它扫描未完成租约、比较 fencing token、标记失联尝试为 `Lost`，再根据策略重试或转移。outbox 发布器可以重复投递，消费端按 `event_id` 去重。

数据库备份包含迁移版本和对象存储版本标记。恢复演练必须验证任务状态、检查点和产物引用都可读。

## 阶段计划

1. 先建立 Rust workspace、领域状态机、事件信封、PostgreSQL 迁移、幂等命令和内存测试适配器。
2. 加入单个 Harness 的 JSON-RPC 插件、进程 supervisor、租约和恢复循环。
3. 加入 DAG、重试、失败转移、检查点、Git 工作区和对象产物。
4. 加入 Axum API、WebSocket cursor、React Web 控制台和 OIDC RBAC。
5. 加入 Tauri 桌面端和 PWA 移动视图。
6. 用真实运行记录补充成本、错误、差异和 OpenTelemetry 观测。
7. 当数据库 outbox 或 scheduler 成为实测瓶颈时，再把 worker、事件发布和只读投影拆成服务。

每一阶段都以行为测试、恢复测试、插件合同测试和 `npm run verify` 或 Rust 对等门禁结束。

## 第一阶段暂不做

- 不把动态库作为插件形式。
- 不从第一天部署 Kafka 或微服务网格。
- 不允许任意插件访问控制面数据库。
- 不实现模型自主改写工作流定义。
- 不在没有后台任务和通知需求前维护三套原生客户端。
- 不把外部观测系统当作业务事实库。

## 主要风险和缓解

| 风险 | 触发信号 | 缓解 |
| --- | --- | --- |
| 插件协议无法覆盖 Harness 差异 | 多个插件需要私有分支字段 | 保留扩展字段和能力版本，先把共性操作压到最小 |
| 单体控制面成为吞吐瓶颈 | outbox 延迟和命令等待时间持续超预算 | 按 `ports` 拆 scheduler、worker 和投影，保持事件合同 |
| 远程控制误操作 | 取消或恢复缺少审计和二次确认 | 幂等键、RBAC、审计事件和危险命令确认 |
| 工作区冲突 | 并行工作项写入同一路径 | 每次尝试独立目录，显式 Integration 工作项合并 |
| 旧 worker 覆盖新结果 | 任务重试后出现回写 | fencing token 和数据库条件写 |
| 成本数据不一致 | 供应商账单与事件不同 | 保存供应商原始计量和价格表版本，结果标为估算或结算 |
