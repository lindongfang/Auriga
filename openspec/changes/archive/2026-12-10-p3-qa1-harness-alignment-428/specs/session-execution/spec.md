## ADDED Requirements

### Requirement: 活跃回合内存态静默软提示状态流转

控制面 `SessionActor` 收到下行 `TurnIdleWarning` 通知时 MUST 仅在内存态更新当前会话摘要的 `idleWarning`（`idleSecs`、`triggeredAtMs`）并触发 `WatchTopic::SessionsSummary` 实时广播，**严禁将任何静默软提示条目写入 `transcript.db` 或 `control.db`**；新连接或断线重连后订阅 `WatchTopic::SessionsSummary` MUST 立即观测到该活跃静默软提示状态；当收到新的流式输出增量、`TurnIdleWarningCleared`、进入待决审批/提问挂起、用户取消或回合终结时，控制面 MUST 自动清零 `idleWarning` 并广播最新摘要。

#### Scenario: 10 分钟静默软提示跨重订阅保活、中途新输出消退与 `transcript.db` 零落库

- **WHEN** 活跃会话在缩时测试空闲窗口下经历静默触发 `TurnIdleWarning`，期间先后发生：（1）另一客户端建立连接并订阅 `WatchTopic::SessionsSummary` 与检查持久化库；（2）在回合尚未结束的中途重新恢复下行流式增量输出（及在另一独立用例中正常完成回合或取消）时
- **THEN** 触发后在线与新订阅客户端 MUST 即刻观测到 `SessionSummary.idleWarning: Some(...)`，且 `transcript.db` 与 `control.db` 全程零新增任何静默提示记录；中途新输出或回合收敛后 `SessionSummary.idleWarning` MUST 立即清零为 `None` 并推送广播，同时底层受管子进程始终保持健康存活不被强杀

### Requirement: 本机登录环境重载与声明式配置移除的控制面转发

控制面 MUST 对 `harness_reload_env` 与 `harness_config_remove` 强制校验 `LocalAdminToken`（对 `RemoteClient` 与 `RemoteNotifier` 一律返回 `Unauthorized`）并登记 `CommandDurability::Ephemeral` 幂等分类；在装配真实下行宿主端口时，控制面 MUST 将请求转发至宿主适配器真实执行登录环境重采、白名单触发驱动平滑换代与声明式 `declarative_acp` 集成移除（对空白 `harnessId` 返回 `InvalidRequest`，对 `"codex"` 等内置受保护插件返回 `Ok(HarnessConfigRemoveResult { removed: false })` 并完整保留配置），仅在未装配真实端口的默认占位实现下兜底返回 `CapabilityUnsupported`。

#### Scenario: `harness_reload_env` 与 `harness_config_remove` 权鉴及真实端口转发

- **WHEN** 分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 在装配真实宿主驱动端口的控制面实例上调用 `harness_reload_env`（全量与指定 ID）与 `harness_config_remove`（针对声明式集成与内置 `"codex"` 插件），并检查未装配端口默认回退行为时
- **THEN** `RemoteClient` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；`LocalOwner` 与 `LocalAdmin` 对合法请求 MUST 真实执行环境重载（返回递增 `envRevision` 与受影响换代列表）或移除声明式集成条目，对内置受保护插件返回 `removed: false`（不删除配置）且空白参数返 `InvalidRequest`，默认未装配端口返回 `CapabilityUnsupported`

## MODIFIED Requirements

### Requirement: 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线

人工交互主会话在连续无活跃运行 `Run`、无待决权限审批、无待决结构化提问且无共享排队输入达到配置的空闲阈值时，控制面 MUST 按目标驱动原生生命周期形态分流保活（均为 `0` 时关闭对应自动卸载）：① **`SharedServer` 形态**（如 Codex）：维持**最近活跃热线程 `LRU(8)` 容量上限**与默认 **2 小时（`7200` 秒）** 温和静默卸载，保护 Prompt Cache；② **`SessionProcess` 形态**（如通用标准 ACP）：默认空闲卸载阈值放宽至 **30 分钟（`1800` 秒）**。宿主 MUST 经受控串行复核安全关闭/卸载底层会话（`SharedServer` 发 `thread/unsubscribe` 不杀共享守护，`SessionProcess` 整树退出），避免 TOCTOU 竞争误杀；此后再次提交提示或订阅时 MUST 透明通过 `resume`/`load` 唤醒原会话，保持原有代际与连续轮次索引；同时每活跃主会话额外宿主内存占用 SHALL 满足质量基线（`≤ 5 MB`）。

#### Scenario: 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线

- **WHEN** 验证控制面默认生命周期阈值（`SessionProcess` `1800s`、`SharedServer` `7200s`、热线程容量 `8`）、在 `SharedServer` 连续创建并完成 `9` 条（超过容量 `8`）空闲会话（同时保有一条在途运行会话）、在同宿主配置差异化缩时阈值对比 `SessionProcess` 率先卸载与 `SharedServer` 延后卸载及守护休眠、以及并发输入防误杀与 Release 内存采样时
- **THEN** 默认阈值 MUST 严格为 `SessionProcess = 1800s`、`SharedServer = 7200s`、`LRU = 8`（`0` 时绝不自动卸载）；第 9 条空闲会话激活后最老空闲会话 MUST 收到 `thread/unsubscribe` 被温和卸载且在途运行会话绝不被淘汰、共享守护 PID 保持存活；`SessionProcess` 卸载时较长寿命的 `SharedServer` 会话仍保持热态，卸载后再次发消息 MUST 透明触发 `resume` 沿用原代际；每活跃主会话额外宿主内存均值 MUST `≤ 5 MB`

### Requirement: 外部原生会话零副作用浏览与发消息自动登记恢复

持有只读令牌的连接查询或预览外部原生会话时，控制面 MUST 严禁写入 `control.db` 或 `transcript.db`；宿主适配器与控制面不维护任何 45 秒只读连接池（`ShortTtlReadPool` / `external_read_warmer_ttl` 已物理清退）：标准 ACP 驱动采用基于规范化路径的 `Singleflight` 去重并发并在只读查询后立即优雅关闭进程组，`SharedServer` 形态直接复用共享守护执行轻量一元 RPC（`thread/list` / `thread/read`）。预览 MUST 按当前 `native_session_id` 与本次委派子会话严格隔离作用域防串台；遇超时、协议错误或 `-32601` 时 MUST 返回对应错误（不支持返回 `CapabilityUnsupported`）；仅持写令牌发起提示或恢复时 MUST 自动登记或复用会话并经 `resume` 恢复执行。

#### Scenario: 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错

- **WHEN** 分别调用 `external_sessions_list`、`external_session_preview` 浏览外部原生会话、随后调用 `external_session_prompt` 向外部原生会话发起提示词，以及向返回 `-32601` 的 Harness 发起外部列表或预览请求时
- **THEN** 只读列表与预览完成后 `control.db` 与 `transcript.db` MUST 保持零新增写入（标准 ACP 即用即关后子进程退出归零，无 45s 读池残留）；`external_session_prompt` MUST 首次自动登记并在重复调用时复用同一逻辑 `sessionId` 恢复执行；对不支持的 ACP 方法 MUST 返回 `CapabilityUnsupported`

#### Scenario: 外部原生会话只读连接池复用、跨会话预览隔离、写接管驱逐与五步停机归零

- **WHEN** 分别以无权端与授权端同键并发调用 `external_sessions_list`、`external_session_preview` 浏览同工作区多个外部原生会话（注入前次会话滞后残留事件、未声明跨会话事件、空白 `session_id` 与合法子委派及超 `260` 条历史更新），随后测试 `-32601`/超时错误、调用 `external_session_prompt` / `start_session` / `delete_native_session` 与 `HeadlessHost::shutdown()` 五步停机时
- **THEN** 标准 ACP 仅通过 `Singleflight` 去重并发且查询完成即用即关退出归零（物理不存在 `ShortTtlReadPool` / 45s 读池），`SharedServer` 直接复用共享守护一元 RPC 且 `control.db` 与 `transcript.db` 零写入；`PreviewScopeTracker` 与排空 MUST 仅保留目标会话与已委派子会话事件并丢弃残留与未声明跨会话事件；停机后受管子/孙进程 PID MUST 彻底退出归零

### Requirement: 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离

`auriga-control-plane` MUST 扩展 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent` 与唯一根 `SessionActor`，在维持串行定序、`LocalOwner`/`RemoteClient` 写权限隔离及四层单向依赖的前提下支持：`SessionPrompt(effort)`/`ExternalSessionPrompt(effort)`；活跃期 `SessionSteer`（直发并发连接，持权威 `native_turn_id` 且 `activeTurnNotSteerable` 不破流）；空闲期 `SessionFork`（派生独立逻辑与原生会话）；空闲期 `SessionReview`（纳入现有回合与看门狗监管）；对于冷态未建连会话在执行 `effort`、`fork` 或 `review` 前 MUST 支持按需唤醒握手刷新 `HarnessCapabilities` 后再裁决。

#### Scenario: 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝

- **WHEN** 在 `SessionActor` 与 `ingress` 集成验证中，分别由 `LocalOwner`/`RemoteClient` 与越权 `RemoteNotifier`/`LocalAdmin` 调用 `session_prompt(effort)`（含冷态按需唤醒刷新能力）、`session_steer`（覆盖活跃可插话回合、`activeTurnNotSteerable` 拒收、无活跃回合）、`session_fork` 与 `session_review`（覆盖空闲态成功与忙碌/排队态冲突拒绝）时
- **THEN** 越权角色 MUST 被统一返回 `Unauthorized` 拦截且不触达下行驱动；合法 `session_steer` MUST 携正确 `expectedTurnId` 成功注入当前活跃回合且拒收不中断原有流；`session_fork` MUST 创建独立逻辑会话与独立代际，源会话原有时间线与快照 MUST 零污染；`session_review` MUST 纳入常规回合状态机直至正常完成或取消

### Requirement: 会话运行配置动态切换串行校验、权限拦截与摘要广播

控制面 `session_config_update` MUST 强制校验 `SessionWriteToken` 与 `Persistent` 幂等，拒绝空白/空更新/归档会话；`SessionActor` 串行校验更新：对 `model` 仅检查安全语法且零本地白名单拦截，对 `permissionMode` 校验能力支持与枚举；仅将显式改动项记为覆写并在激活/唤醒时按单维 Delta 下发，失败不脏写且成功后实时广播 `SessionsSummary`。

#### Scenario: `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播

- **WHEN** 在控制面分别执行：（1）以 `LocalAdmin` 与 `RemoteNotifier` 调用 `session_config_update`；（2）以合法写令牌向未声明 `permissionModes` 的驱动（如 `pi`）提交 `permissionMode`、向已声明能力会话提交越界 `permissionMode` 与非法控制字符 `model`、提交任意合法自定义模型名（如 `"custom/my-model-2026"`，包含空模型列表冷态驱动）、向已归档会话提交或全空字段；（3）先验证驱动下发失败时不脏写，再对冷会话与活跃会话成功切换合法自定义 `model` 或 `permissionMode` 并重放同幂等键请求时
- **THEN** 场景（1）MUST 返回 `Unauthorized`；场景（2）不支持权限维度 MUST 返回 `CapabilityUnsupported`，越界 `permissionMode`/含控制字符 `model`/空参数/归档会话 MUST 返回 `InvalidRequest`，合法自定义模型名 MUST 无白名单阻断并成功转发至底层驱动（如 `turn/start` 或 `session/set_model`）；场景（3）失败时 `SessionSummary` 生效值保持原值，成功时同幂等键重放仅执行一次真实切换、`SessionsSummary` 广播最新状态且未修改维度保持零覆写

### Requirement: 会话创建期初始模型与权限模式零进程校验、冷态回显及首轮唤醒同步

控制面 `session_create` MUST 强制校验 `SessionWriteToken` 与 `Persistent` 幂等，在不拉起子进程前提下校验初始参数：对 `model` 仅做安全语法校验（零本地白名单），对 `permissionMode` 校验能力枚举；等于驱动当前默认项的入参 MUST 归一为 `None`（零隐式覆写）；仅非默认项首轮透传一次，后续常规回合保持零覆写且 `resume` 观测值绝不回环覆写。

#### Scenario: 创建期权限矩阵、零子进程能力与枚举校验、冷态即时回显及持久幂等

- **WHEN** 分别以 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 调用携带可选 `model` / `permissionMode` 的 `session_create`（覆盖空白串、含控制字符 `model`、任意合法自定义 `model`、已知越界 `permissionMode`、已确认无 `permissionModes` 驱动的模式请求、等于驱动默认值的 `model`/`permissionMode`、显式非默认值与同键幂等重放），并在冷态及卸载后查询 `SessionList` 与 `WatchTopic::SessionsSummary` 时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；空白串/含控制字符 `model` 与已知越界 `permissionMode` MUST 返回 `InvalidRequest`，明确不支持权限维度 MUST 返回 `CapabilityUnsupported`，失败请求零创建会话与零子进程拉起；合法自定义 `model` 无白名单阻断创建成功；等于驱动默认值的入参 MUST 归一为 `None`（零隐式覆写）；显式非默认配置正确回显并支持持久幂等重放

#### Scenario: 首轮唤醒自动配置同步、未探测标准 ACP 复核拦截与失败原子回收

- **WHEN** 对携带初始 `model` / `permissionMode` 创建的新会话发起首轮 `session_prompt`（或后台唤醒）触发底层建连，及通过 `resume` 恢复反向返回不同底层观测配置后的次轮 `turn/start` 时（覆盖成功同步、`permissionMode` 越界或不支持以及 `set_session_config` 失败场景）
- **THEN** 成功时仅建连一次透传用户显式非默认配置（默认项传 `null`），常规回合零覆写，`resume` 返回的观测值仅刷新 `SessionSummary` 观测展示态而次轮 `turn/start` 绝不回环覆写；校验失败或下发失败 MUST 立即 `shutdown` 原子回收刚拉起进程组且零脏写 `control.db` 或时间线
