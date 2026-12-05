## ADDED Requirements

### Requirement: Google Antigravity (`agy`) BYO-CLI 零凭证触碰与完整 Agent Loop 边界

宿主与下行 ACP 驱动对 Google Antigravity（`agy`）MUST 仅通过无 Shell 受管子进程拉起本机未修改官方 CLI（`agy acp` 或显式配置的 `AURIGA_AGY_ACP_CMD` / 自定义路径）以标准 ACP stdio 交互，维持完整官方 Agent Loop；Auriga 全链路严禁读取、解析、缓存、备份或转发用户 Antigravity/Google 认证目录中的任何 OAuth Token、Cookie 或刷新令牌，严禁提供多个人账号池化轮询切换，且拉起子进程前 MUST 强制剥离本机通道环境变量线索；针对跨子代理委派通知，驱动与宿主路由 MUST 强制执行最大递归深度（默认 `3`）与滑动窗口速率限制，超限通知予以拦截并记录脱敏告警而不污染正常主回合。

#### Scenario: `agy` 环境变量最小化净化、零凭证读取与子代理深度/速率护栏

- **WHEN** 配置 `agy` 受管命令（附带含本机 IPC 线索及模拟敏感凭据键的进程环境）并运行标准 ACP v2/v1 会话，期间先后触发合法任务级子代理委派、超过最大递归深度的嵌套委派与超速突发委派时
- **THEN** 下行拉起参数 MUST 传入官方标准 ACP 子命令且剥离本机 IPC 线索而不触碰任何用户认证目录；合法层级的流式思考/文本/工具/Diff/子代理与反向审批 MUST 完整透传；超深度或超速率委派 MUST 被拦截隔离且不导致 `SessionActor` 失序或敏感信息泄漏

### Requirement: 按 `harness_id` 的并发进程上限与只读 Singleflight 合并

宿主下行适配器 MUST 按 `harness_id` 施加节点级受管 ACP 子进程全局并发上限（覆盖活跃受管会话与只读元数据查询，其中 `agy` 默认上限为 `2`、合法配置范围严格钳制为 `1..=3`）；当同一工作区的 `list_external_sessions` 或同会话 `preview_external_session` 存在并发只读调用时，适配器 MUST 通过 Singleflight 合并为单次底层只读子进程拉起与执行，完成后或宿主五步停机取消时 MUST 确定性释放并发许可并完整回收子进程树（外部列表与预览全程保持零 `transcript.db` 落库）。

#### Scenario: 并发进程信号量限流、只读 Singleflight 去重合并与停机/异常许可回收

- **WHEN** 将 `agy` 并发上限设为 `2` 后并发发起 3 次会话打开请求，并随后对同一工作区并发发起多次 `list_external_sessions` 与对同一原生会话并发发起多次 `preview_external_session`（含首请求失败与停机取消场景）时
- **THEN** 前 2 个活跃会话获取许可建连、第 3 个请求被并发门控受控阻塞/拒绝并在前序释放许可后放行；同键并发外部列表或预览请求 MUST 仅拉起 `1` 次底层 ACP 子进程且所有等待方收到一致结果或错误；退出及停机后受管子进程树与并发许可计数 MUST 全部归零

### Requirement: `agy` 风控与鉴权快速熔断器

宿主与控制面 MUST 为每个 `harness_id` 维护独立的风控与鉴权熔断器；一旦从下行 ACP 错误或传输异常中捕获 `401`/未认证、`403`/`Terms of Service`/`restricted`/`suspended` 或 `429`/配额耗尽语义信号，系统 MUST 立即将该 `harness_id` 切入 `Open` 熔断态并分类映射为明确风控错误（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`、`HarnessCircuitOpen`），同步阻断该 `harness_id` 的一切后续会话创建、后台/手动恢复、外部列表/预览及自动重试（正常网络断开、用户取消与 `-32601` 能力不支持不得误触熔断）；熔断态仅能经本机管理权限显式调用手动重置接口恢复 `Closed`。

#### Scenario: `401`/`403 ToS`/`429` 触发熔断阻断与仅手动重置恢复

- **WHEN** 下行 `agy` 会话先后触发 `401 Unauthorized`、`403 Terms of Service restricted` 或 `429 Quota exhausted` 错误后，再次尝试新建会话、恢复会话、列举外部会话，对比普通 `-32601` 能力报错，最后经管理员执行显式熔断重置时
- **THEN** 风控与鉴权错误 MUST 立即打开熔断器并将后续新建/恢复/外部只读调用直接短路拦截为明确风控错误分类而不拉起任何子进程；普通 `-32601` 或用户取消 MUST 不触发熔断；显式重置后熔断器恢复 `Closed` 并允许重新建连执行
