# Spec Delta: session-execution

## ADDED Requirements

### Requirement: 会话创建期初始模型与权限模式零进程校验、冷态回显及首轮唤醒同步

控制面 `session_create` MUST 强制要求 `SessionWriteToken`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`）并以 `Persistent` 语义幂等执行；传入非空 `model` 或 `permissionMode` 时 MUST 在不拉起任何子进程的前提下先拦截空白串（返回 `InvalidRequest`）并读取目标驱动 `HarnessCapabilities`：对已知候选枚举越界返回 `InvalidRequest`，对明确不支持该维度的驱动返回 `CapabilityUnsupported`，对尚未探测过能力的 `StandardAcp` 驱动先行登记初始配置并使冷态 `SessionSummary` 即时回显所选值；会话首次建连唤醒时 MUST 先对照握手能力复核合法性再调用 `set_session_config` 下发，复核或下发失败时 MUST 立即 `shutdown` 回收底层进程句柄且零脏写。

#### Scenario: 创建期权限矩阵、零子进程能力与枚举校验、冷态即时回显及持久幂等

- **WHEN** 分别以 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 调用携带可选 `model` / `permissionMode` 的 `session_create`（覆盖空白串、具备静态/已缓存枚举驱动的合法值与越界值、已确认无 `permissionModes` 驱动的模式请求、尚未握手探测能力的 `StandardAcp` 驱动初始值、同 `(clientId, requestId)` 重复重放与同键异参冲突），随后在未发消息的冷态及显式卸载 Actor 后查询 `SessionList` 与 `WatchTopic::SessionsSummary` 时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；空白串与已知枚举越界值 MUST 返回 `InvalidRequest`，明确不支持维度 MUST 返回 `CapabilityUnsupported`，失败请求零创建会话、零创建 Worktree 且全程子进程启动计数为 `0`；合法创建请求（含未探测 `StandardAcp` 语法合法初始值）MUST 成功落库并在冷态及 Actor 卸载后经 `SessionList` 与 `SessionsSummary` 准确回显裁剪归一化后的 `model` 与 `permissionMode`；同键同参重放直接返回一致结果且仅创建一次，同键异参返回 `InvalidRequest`

#### Scenario: 首轮唤醒自动配置同步、未探测标准 ACP 复核拦截与失败原子回收

- **WHEN** 对携带初始 `model` / `permissionMode` 创建的新会话发起首轮 `session_prompt`（或后台唤醒）触发底层建连，分别覆盖：（1）已校验驱动或未探测 `StandardAcp` 握手发现匹配候选集并成功执行 `set_session_config`（且建连返回不同 `initial_model` / `initial_permission_mode`）；（2）未探测 `StandardAcp` 握手后发现目标维度为空（不支持）或初始值不在候选枚举内；（3）底层句柄 `set_session_config` 返回失败时
- **THEN** 场景（1）MUST 自动向底层句柄下发已配置的 `model` / `permissionMode` 且展示值不被 `initial_*` 覆写，随后正常完成本轮提示词执行；场景（2）与（3）MUST 分别返回 `CapabilityUnsupported` / `InvalidRequest` 或对应驱动错误，立即调用 `shutdown` 原子回收刚拉起的受管进程组，且不向 `control.db` 脏绑 `native_session_id`、不污染时间线脏标、不向未完成配置同步的句柄派发提示词

## MODIFIED Requirements

### Requirement: 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线

人工交互主会话在连续无活跃运行 `Run`、无待决权限审批、无待决结构化提问且无共享排队输入达到配置的空闲阈值（默认 `600` 秒，配置为 `0` 时关闭自动卸载）后，宿主 MUST 经受控串行复核安全关闭底层受管进程组、干净排空快照脏标记并卸载内存 `SessionActor`，避免定时器与并发新输入产生 TOCTOU 竞争误杀；此后客户端再次提交提示或订阅时 MUST 透明通过 `session/resume` 唤醒原会话，保持原有时间线代际与连续递增轮次索引；同时每活跃主会话的额外宿主内存占用 SHALL 满足质量基线（`≤ 5 MB`）。

#### Scenario: 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线

- **WHEN** 验证默认会话资源策略与关闭阈值的行为边界、在空闲即将到期并发提交新提示词防误杀、在缩短的测试空闲窗口分别构造活跃运行/待决审批/待决结构化提问/排队输入保护期后再静置已执行过一轮对话的会话直至底层进程退出归零并再次发送新提示词，以及在 Release 下创建多个并发活跃主会话并采样宿主进程常驻内存增量时
- **THEN** 默认阈值 MUST 为 `600` 秒且 `0` 时绝不自动卸载；处于在途运行、待决权限审批、待决结构化提问或排队提示词期间以及并发新输入时均不得被空闲卸载误杀；超时静置后底层受管进程组 MUST 彻底退出归零且脏标已清理；再次发消息 MUST 透明触发 `session/resume` 沿用原代际并从 `turn_index = 1` 续接执行；每活跃主会话额外宿主内存均值 MUST `≤ 5 MB`

### Requirement: 会话非阻塞后台预热、写令牌鉴权与空预热短空闲回收

控制面 MUST 对持有 `SessionWriteToken` 的连接开放 `CommandPayload::SessionPrewarm`（无写权限连接返回 `Unauthorized`），并静态归类为 `CommandDurability::Ephemeral` 走内存有界去重而不占 `control.db` 写锁。对尚未就绪底层进程的冷会话执行预热时，根 `SessionActor` MUST 复用初始化链路就绪进程、绑定 `native_session_id` 并应用独立空预热空闲阈值（默认 `180` 秒，`0` 禁用并回退标准阈值，与标准阈值并存时取较小值，支持测试缩时）；受理首轮非空 `SessionPrompt` 后 MUST 立即切回标准阈值（默认 `600` 秒）；对已热会话重复预热 MUST 返回 `alreadyWarm: true` 且绝不得缩短标准阈值。

#### Scenario: 写令牌鉴权、Ephemeral 幂等、空预热 180 秒短 TTL 与首轮 Prompt 升级标准阈值

- **WHEN** 分别以无写权限连接与持有 `SessionWriteToken` 的连接向已登记冷会话发起 `session_prewarm`，在空预热态静置超过测试缩时 `prewarm_idle_reclaim_override` 观测受管进程回收，随后对新冷会话执行 `session_prewarm` 并在未满短阈值前提交首轮 `SessionPrompt` 跨越短阈值窗口，最后对已热会话再次调用 `session_prewarm` 时
- **THEN** 无写权限连接 MUST 立即收到 `Unauthorized` 错误且零拉起底层进程；合法 `session_prewarm` MUST 走 `Ephemeral` 幂等就绪底层进程（冷会话 `alreadyWarm == false`，并发空闲卸载遇到关闭的 Actor MUST 自动恢复重试一次）；空预热未发提示的会话超过 `180s` 默认策略（或缩时覆写）后底层受管进程组与 `SessionActor` MUST 自动回收归零；已受理 `SessionPrompt` 的会话在超过短 TTL 窗口时 MUST 不被误杀而保持标准 `600s` 策略；对已热会话再次预热 MUST 返回 `alreadyWarm == true` 且维持标准空闲策略不缩短，同时纯历史分页浏览仍保持零进程启动
