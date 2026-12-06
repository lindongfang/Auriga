## MODIFIED Requirements

### Requirement: 按 `harness_id` 的并发进程上限与只读 Singleflight 合并

宿主下行适配器 MUST 维护节点级单一全局并发进程池（`globalMaxConcurrentProcesses` 默认 `8`、受控范围 `1..=16`，经 `LocalAdminToken` 调用 `host_concurrency_update` 更新并持久化，越界返回 `InvalidRequest`），并在内部对 `agy` 始终叠加防封号上限 `min(globalMaxConcurrentProcesses, 3)`；并发池 MUST 按根会话树计费（含全部子代理仅占 `1` 槽位），同键只读查询经 Singleflight 合并且复用只读池时不双占；触顶时宿主 MUST 按「闲置只读连接 > 空预热会话 > 闲置热会话」优先驱逐并保留上下文以便透明恢复，仅真实活跃或待审批/排队会话占满时拒绝；退出与停机 MUST 回收进程与许可并保持开关/路径探测/`.cmd` 拦截/二态熔断与合规提醒。

#### Scenario: 并发进程信号量限流、只读 Singleflight 去重合并与停机/异常许可回收

- **WHEN** 验证节点级全局并发进程池默认上限为 `8`、`host_concurrency_update` 权限拦截与 `1..=16` 越界拒绝及落盘重载，将全局池设为 `16` 时并发发起超过 `3` 个 `agy` 真实活跃根会话并对照 `codex` 根会话（含根会话派生多子代理委派），对同一工作区或同一外部会话并发发起多次 `list_external_sessions` / `preview_external_session`（含首请求失败与停机取消），在全局池或 `agy` 上限触顶时依次制造闲置只读缓存、空预热会话与已完成回合的闲置热会话并新发起活跃请求，以及在真实活跃运行/待审批根会话占满配额后发起新请求并最终执行动态降限与 `HeadlessHost::shutdown()` 时
- **THEN** 默认全局总上限 MUST 为 `8`、`RemoteClient`/`RemoteNotifier` 调用 `host_concurrency_update` MUST 返回 `Unauthorized`、`0`/`17` 越界 MUST 返回 `InvalidRequest` 且合法配置重启后保持持久化；全局池设为 `16` 时 `agy` 真实活跃并发数仍 MUST 严格限制在 `<= 3`，单根主会话派生多个子代理期间 `activeRootProcesses` MUST 仅计 `1`；同键并发外部列表或预览请求 MUST 仅拉起 `1` 次底层子进程、复用只读池不双倍占槽且 `transcript.db` 保持零落库，Leader 失败或取消时通过 `Drop` 守卫唤醒全部 Follower；触顶时宿主 MUST 优先驱逐闲置只读缓存、空预热及闲置热会话以放行新活跃会话（被驱逐会话后续发消息仍可透明 `session/resume` 续接），而真实活跃/待审批根会话占满时绝不误杀并在门控超时后确定性返回 `InternalUnavailable`；动态降限不得击穿硬上限，退出及停机后受管子进程树与并发许可计数 MUST 全部归零
