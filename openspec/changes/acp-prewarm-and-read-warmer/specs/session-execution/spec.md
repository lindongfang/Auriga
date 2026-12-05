## ADDED Requirements

### Requirement: 会话非阻塞后台预热、写令牌鉴权与空预热短空闲回收

控制面 MUST 对持有 `SessionWriteToken` 的连接开放 `CommandPayload::SessionPrewarm`（无写权限连接返回 `Unauthorized`），并静态归类为 `CommandDurability::Ephemeral` 走内存有界去重而不占 `control.db` 写锁。对尚未就绪底层进程的冷会话执行预热时，根 `SessionActor` MUST 复用初始化链路就绪进程、绑定 `native_session_id` 并应用独立空预热空闲阈值（默认 `180` 秒，`0` 禁用并回退标准阈值，与标准阈值并存时取较小值，支持测试缩时）；受理首轮非空 `SessionPrompt` 后 MUST 立即切回标准阈值（默认 `3600` 秒）；对已热会话重复预热 MUST 返回 `alreadyWarm: true` 且绝不得缩短标准阈值。

#### Scenario: 写令牌鉴权、Ephemeral 幂等、空预热 180 秒短 TTL 与首轮 Prompt 升级标准阈值

- **WHEN** 分别以无写权限连接与持有 `SessionWriteToken` 的连接向已登记冷会话发起 `session_prewarm`，在空预热态静置超过测试缩时 `prewarm_idle_reclaim_override` 观测受管进程回收，随后对新冷会话执行 `session_prewarm` 并在未满短阈值前提交首轮 `SessionPrompt` 跨越短阈值窗口，最后对已热会话再次调用 `session_prewarm` 时
- **THEN** 无写权限连接 MUST 立即收到 `Unauthorized` 错误且零拉起底层进程；合法 `session_prewarm` MUST 走 `Ephemeral` 幂等就绪底层进程（冷会话 `alreadyWarm == false`，并发空闲卸载遇到关闭的 Actor MUST 自动恢复重试一次）；空预热未发提示的会话超过 `180s` 默认策略（或缩时覆写）后底层受管进程组与 `SessionActor` MUST 自动回收归零；已受理 `SessionPrompt` 的会话在超过短 TTL 窗口时 MUST 不被误杀而保持标准 `3600s` 策略；对已热会话再次预热 MUST 返回 `alreadyWarm == true` 且维持标准空闲策略不缩短，同时纯历史分页浏览仍保持零进程启动

## MODIFIED Requirements

### Requirement: 外部原生会话零副作用浏览与发消息自动登记恢复

持有只读令牌的连接查询或预览外部原生会话时，控制面 MUST 严禁写入 `control.db` 或 `transcript.db`；宿主适配器 MAY 按 `(canonical_workspace_path, harness_id)` 在内存中池化短 TTL 只读连接（默认 `45` 秒，`0` 禁用，支持缩时覆写），借用期间对同键串行加锁并在借前排空残余通知。预览 MUST 按当前 `native_session_id` 与本次委派子会话严格隔离作用域防串台；遇超时、协议错误或 `-32601` 时 MUST 返回对应错误（不支持返回 `CapabilityUnsupported`）并立即销毁连接；发起正式会话、恢复接管或原生删除前 MUST 驱逐同键只读连接，TTL 到期、禁用或五步停机后进程组 MUST 彻底归零；仅持写令牌发起提示或恢复时 MUST 自动登记或复用会话并经 `session/resume` 恢复执行。

#### Scenario: 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错

- **WHEN** 分别调用 `external_sessions_list`、`external_session_preview` 浏览外部原生会话、随后调用 `external_session_prompt` 向外部原生会话发起提示词，以及向返回 `-32601` 的 Harness 发起外部列表或预览请求时
- **THEN** 只读列表与预览完成后 `control.db` 与 `transcript.db` MUST 保持零新增写入（禁用缓存、TTL 到期或宿主停机后临时子进程彻底退出归零）；`external_session_prompt` MUST 首次自动登记并在重复调用时复用同一逻辑 `sessionId` 恢复执行；对不支持的 ACP 方法 MUST 返回 `CapabilityUnsupported`

#### Scenario: 外部原生会话只读连接池复用、跨会话预览隔离、写接管驱逐与五步停机归零

- **WHEN** 分别以无权端与授权端在缩时 `external_read_warmer_ttl` 内连续调用 `external_sessions_list`、`external_session_preview` 浏览同工作区多个外部原生会话（注入前次会话滞后残留事件、未声明跨会话事件、空白 `session_id` 与合法子委派及超 `256` 条历史更新），随后测试 `-32601`/超时销毁不回池、调用 `external_session_prompt` / `start_session` / `delete_native_session` 主动驱逐同键只读连接、TTL 到期/`ttl = 0` 回收及 `HeadlessHost::shutdown()` 五步停机时
- **THEN** 有效 TTL 内同键浏览 MUST 复用既有受管连接（零重复冷启）且 `control.db` 与 `transcript.db` 零写入；`PreviewScopeTracker` 与借前排空 MUST 仅保留目标会话与已委派子会话事件并丢弃残留与未声明跨会话事件；遇错连接 MUST 立即销毁不回池；写接管与原生删除前同键只读连接 MUST 被确定性驱逐关闭；TTL 到期、`ttl = 0` 模式及停机后受管子/孙进程 PID MUST 彻底退出归零
