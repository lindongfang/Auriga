# session-execution Specification

## Purpose

定义 Auriga 核心控制面的单向分层编排、连接准入分发与单根会话串行执行边界，涵盖四层单向依赖约束、`Hello` 握手超时与连接并发限流、基于防伪造能力令牌的操作鉴权、`SessionActor` 串行定序与有界内存回放环优先续传，以及下行索引流合并与慢流降级通知。

## Requirements

### Requirement: 控制面四层单向分层与能力令牌鉴权

核心控制面源码目录 MUST 严格遵循从协议入口层（`ingress`）经应用编排层（`app`）至核心领域层（`domain`）再到基础设施窄端口层（`ports`）的单向依赖方向（由静态导入扫描测试持续守护）；全部控制指令与响应流订阅 MUST 通过准入闸门在连接建立时签发且不可复制、不可伪造的能力令牌执行权限校验，当连接权限范围不包含对应能力令牌（如本机管理范围尝试读写或取消会话）时 MUST 明确拒绝并返回未授权错误。

#### Scenario: 四层单向依赖守护与越权指令拦截

- **WHEN** 控制面通过静态源码分层检查，且分别以仅持本机管理范围的连接和持完整本机所有权范围的连接向共享入口发送会话创建、提示或取消指令及订阅增量流时
- **THEN** 控制面内部各层 MUST 不存在任何反向依赖；本机管理范围连接发起的会话写指令与增量流订阅 MUST 被全部拒绝并返回未授权错误，仅持有读写令牌的连接获准进入会话编排层

### Requirement: 协议入口连接生命周期、握手超时与资源限流

共享通信入口受理连接后 MUST 在 `5` 秒内完成首帧 `Hello` 版本与身份握手，超时未完成握手或首帧非 `Hello` 的连接 MUST 被立即拒绝关闭；单连接 MUST 强制执行单帧 `256 KiB` 字节硬上限、最大并发订阅数与最大在途命令数限制，越限请求 MUST 返回明确错误而不造成无界队列积压。

#### Scenario: 首帧握手超时、协议不兼容与在途并发限流

- **WHEN** 客户端建立连接后超过 `5` 秒未发送首帧 `Hello`、发送不兼容主版本 `Hello`、或在单条已授权连接上发起超过上限的并发订阅与在途命令时
- **THEN** 入口 MUST 分别在超时后关闭静默连接、对不兼容版本下发协议不兼容断开通知并关闭，以及对超限订阅或命令返回明确拒绝错误而不影响既有正常订阅

### Requirement: 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传

每个活跃根主会话与其派生的整棵子 Agent 执行树 MUST 共驻唯一非阻塞串行化的根 `SessionActor` 并共享事件定序器与有界回放环；仅凭可靠非空子会话 ID 建立委派（仅工具调用不伪造），同身份多次委派独立保留且父子按作用域隔离；高频增量仅走内存广播与非阻塞快照写入而不阻塞控制面，多子交错合并时 MUST 保留子归属与委派载荷；重续支持回放环补帧、`StreamReset` 换代、慢流 `StreamLagged` 降级及分页补齐重续。

#### Scenario: 单会话流式执行、回放环无缝续传、取消与慢连接隔离

- **WHEN** 客户端创建会话、订阅时间线、提交提示词触发流式输出并在流式中途断开后携上次已收水位重续，同时另一条慢连接停滞消费直至积压超限，随后发起运行取消时
- **THEN** 重续连接 MUST 从内存回放环无缝收到断连期间错过的全部增量且事件序号严格单调递增；慢连接 MUST 收到 `StreamLagged` 与关闭提示而不阻塞健康连接，且慢连接调用只读快照分页补齐后携新水位重续 MUST 无缝恢复实时接收；取消指令 MUST 中断活跃运行并将终态完整投递至订阅端及展示快照库

#### Scenario: 多子 Agent 交错索引合并保真、多次委派与无身份工具结果不伪造子会话

- **WHEN** 同一主会话派发多个并行子 Agent 交错输出、对同一子身份发起两次不同委派以及执行一条不带可靠子会话 ID 的委派工具调用，且下游在积压窗口触发跨交错帧原位合并时
- **THEN** 合并后的下行增量帧 MUST 保持 `eventSeq` 严格递增、`Replace` 粘滞语义以及各自的 `subagentSessionId` 与委派元数据无丢失；两次委派均在父步骤保留；不带可靠子会话 ID 的工具调用 MUST 仅保留工具记录而不产生虚构子会话

### Requirement: 零进程拉起的历史只读分页与子 Agent 侧表查询编排

控制面 MUST 通过依赖反转的只读快照端口向持有会话读令牌（`ClientReadToken`）的连接提供主/子会话轮次分页查询与子 Agent 委派侧表查询指令（本地管理范围 `LocalAdmin` 与推送中继 `RemoteNotifier` 一律返回未授权拒绝）；上述只读查询 MUST 采用内存瞬态幂等而不争抢控制面库写锁，且严禁激活或拉起任何底层 Harness 进程；宿主在命中本地有效展示快照时首屏查询响应延迟 SHALL 满足性能质量基线（`≤ 200 ms`）。

#### Scenario: 跨重启零进程拉起命中快照首屏与越权读拦截

- **WHEN** 宿主重启且尚未拉起任何底层 Harness 进程时，分别以持有 `ClientReadToken` 的客户端与仅持 `LocalAdmin` 的连接发起 `SessionHistoryPage` 与 `SessionSubagentsList` 指令查询既有持久化会话时
- **THEN** 授权客户端 MUST 在 `≤ 200 ms`（Release 基线）内准确收到隔离分页的父/子历史条目与子委派列表，且期间底层 Harness 进程启动次数严格为 `0`；`LocalAdmin` 连接的查询请求 MUST 被拒绝并返回未授权错误

### Requirement: `(clientId, requestId)` 两级有界幂等、在途防重与设备撤销主动断连

核心控制面入口 MUST 基于连接授权派生的权威 `clientId`（客户端无法自报伪造）结合 `requestId` 与规范化载荷 SHA-256 摘要执行两级有界幂等：涉及会话创建、提示词、取消或审批裁决的指令 MUST 走控制面持久幂等（宿主重启后仍可重放原结果，同键异参返回非法请求错误）；仅限运行期内存状态的宿主管控与租约释放指令 MUST 走有界内存缓存去重而不占用数据库写锁；同一 `(clientId, requestId)` 在途并发重发时 MUST 合并等待首次执行结果而不得重复派发；当信任闸门撤销已配对设备或重配对推进认证代际时，连接注册表 MUST 主动向受影响在线连接下发 `Goodbye` 并断开订阅与通道。

#### Scenario: 两级有界幂等在途合并、同键异参冲突与设备撤销主动断开

- **WHEN** 同一客户端并发发送两个相同 `(clientId, requestId)` 与相同参数的会话创建指令、随后以同 `requestId` 发送不同参数指令，以及在已配对远程连接保持长订阅期间由本机管理端撤销该设备时
- **THEN** 并发同参请求 MUST 仅触发一次实际创建并向双方返回一致结果，异参请求 MUST 返回非法请求冲突；被撤销设备的在线连接 MUST 立即收到含撤销原因的 `Goodbye` 帧并终止订阅

### Requirement: 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入

多个持有会话写令牌的连接无需抢锁顶号即可向同一会话提交提示词进入根主会话 `SessionActor` 有界共享队列串行执行；订阅 `Watch` 的客户端 MUST 持续收到递增版本号快照；控制面通过 `BlobLeasePort` 在 `SessionActor` 串行边界内验证并转正临时 `Blob`（零直接包依赖展示快照库，非法/过期/越权或队满/唤醒失败时 MUST 拒绝且不转正，断连时清理未转正租约）；队列因取消、失败、派发失败或停机被排空时，未派发提示词 MUST 按 FIFO 顺序以已取消排队终态定序落盘（硬删除除外）。

#### Scenario: 多连接免顶号排队执行、动态 Watch 推送与非法附件拦截

- **WHEN** 两个已授权连接交替向正在运行的同一会话提交提示词并保持或超出队列容量，同时另有客户端订阅 `SessionsSummary` 状态流，且随后提交携带未归属或已释放 `Blob` 的提示词以及断开已暂存临时 `Blob` 的连接时
- **THEN** 合法排队提示词 MUST 按序依次唤醒执行且订阅端持续收到反映运行/排队/审批计数变化的递增修订 `WatchUpdate`；非法或未归属 `Blob` 提交 MUST 被拒绝返回非法请求错误，且连接断开后其未转正临时 `Blob` MUST 被彻底清理

#### Scenario: 排队提示词在取消、前序失败、派发失败与停机时的终态留痕

- **WHEN** 活跃运行中会话的共享输入队列已入队多条携带持久附件的提示词，分别触发 `session_cancel`、前序回合 `Failed`（含下行意外断开）、队首出队派发失败或宿主确定性停机排空队列，随后校验实时流、只读历史分页与硬删除清理时
- **THEN** 所有未派发的排队提示词 MUST 按先进先出顺序作为 `UserPrompt`（`promptStatus = cancelled_queued`、`isComplete = true`）定序写入实时流与 `transcript.db`（且保留完整原始文本与有效 `turnIndex`，不与前序或后续新建轮次序号冲突）；后续触发硬删除时该会话所有快照条目与已转正持久 `Blob` MUST 被彻底清理归零

#### Scenario: `Blob` 认领收口至 `SessionActor` 杜绝队满与唤醒失败孤儿泄漏

- **WHEN** 分别在共享输入队列已满时提交携带有效临时 `Blob` 的 `session_prompt`、在底层驱动 `start_session` / `resume_session` 失败时提交携带有效临时 `Blob` 的空闲会话或外部会话 `external_session_prompt`，随后检查持久附件状态与显式释放或断连清理时
- **THEN** 上述失败请求 MUST 全部被拒绝且目标 `Blob` MUST 保持未转正临时态（零新增持久 `session_blob_refs` 孤儿记录），原有客户端随后仍可显式释放或随连接归零被自动回收清理

### Requirement: 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线

人工交互主会话连续无活跃运行、待决权限审批、待决结构化提问及共享排队输入达到配置的空闲阈值时，控制面 MUST 按驱动原生生命周期分流保活。共享守护（`SharedServer`）默认 7200 秒，独立会话进程（`SessionProcess`）默认 1800 秒，阈值为 0 时关闭对应定时卸载。宿主 MUST 串行复核后温和卸载，共享守护只注销目标线程，独立进程整树退出。两类会话的时间线订阅 MUST 只接续本地历史，回收和浏览不得触发原生探测。执行时复用有效连接，已创建的原生上下文释放后仅按原驱动当前能力恢复。每活跃主会话额外宿主内存均值 SHALL 不超过 5 MB。

共享守护 MUST 仅将成功建立且仍有效的原生热绑定计入最近最少使用容量（默认 8）。本地执行体、只读访问和短期操作租约不得占用名额或刷新原生活动顺序。超限时 MUST 按原生活动从旧到新回收可淘汰的绑定，保护上述四类在途工作。纯只读订阅 MUST 受独立的订阅资源限制，在最后一个订阅退出后释放其独占的本地执行资源。

#### Scenario: 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线

- **WHEN** 验证默认阈值与禁用定时卸载，在共享守护保留一条在途运行并顺序完成 9 条空闲会话，在同宿主缩时对比两种生命周期及守护休眠，并检查并发输入与 Release 内存采样时
- **THEN** 默认阈值 MUST 为独立进程 1800 秒、共享守护 7200 秒，设为 0 时不触发对应定时卸载。默认容量 8 下，首次超限及随后再次超限 MUST 各注销最老的可淘汰线程，保留在途运行和共享进程。独立进程先卸载时共享会话仍保持热态，可原生恢复且水位干净无缺口时再次发消息透明恢复原代际及连续轮次，每活跃主会话额外宿主内存均值 MUST 不超过 5 MB

#### Scenario: 满容量下浏览冷会话和重看热会话

- **WHEN** 共享守护已有 8 条热绑定，反复订阅已卸载会话、查看最早的热会话并取消订阅或断开连接，随后对冷会话首次提交输入
- **THEN** 浏览、退订和断连 MUST 不产生原生调用、不改热顺序、不影响仍在使用的订阅，最后一个只读订阅离开后纯只读执行资源可回收。首次输入成功恢复并形成第 9 条绑定后才注销最早可淘汰的线程，原会话按干净水位继续，其他健康路由可用

#### Scenario: 绑定失败、换代与退出的容量归属

- **WHEN** 建连失败、连接异常退出、同根重连或重建、短期操作与淘汰并发，或会话被关闭、归档、硬删除及宿主停机
- **THEN** 失败建连及短期操作 MUST 不挤占容量。旧绑定失效后释放自身名额，重连只占一份，迟到的清理不得影响新绑定。普通归档不额外建连或提前扣除仍有效的绑定。关闭、硬删除与停机后 MUST 不遗留相应绑定或独占任务

#### Scenario: 超限时跳过受保护的会话

- **WHEN** 新绑定造成超限，旧会话有活跃回合、排队输入、待决审批或待决提问，或者候选在回收决定前发生新活动
- **THEN** 回收时 MUST 复核当前顺序和可淘汰状态，不误关受保护的会话。无可淘汰目标时保留在途工作，待条件满足后重新检查容量，避免重复注销

#### Scenario: 原连接可用与恢复能力未知

- **WHEN** 首次发送、在线续聊，或在卸载、主动释放、进程崩溃及宿主重启后直接发送或先重订阅再发送，且旧端缺字段或仅有冷态占位
- **THEN** 尚未建立原生上下文时 MUST 允许首次新建，在线时即使不支持恢复也正常使用。失去连接时不得据占位值判定失效，执行时按已核实归属在原驱动按需核实，归属不明不得试探其他驱动

#### Scenario: 原生续接与加载的方法选择

- **WHEN** 已有原生 ID，当前 ACP 握手仅支持 resume、仅支持 load 或同时支持两者
- **THEN** 宿主 MUST 使用原 ID 调用已声明的方法，优先 resume，仅在续接方法不支持且声明 load 时改用 load。成功后仅发送本次输入一次，干净有效水位无缺口时延续原代际与轮次，需换代时仍通知 StreamReset。恢复观测不得回写成覆写

#### Scenario: 恢复不可用与暂时故障的区分

- **WHEN** 原连接已释放，继续执行遇到确认无恢复方法、暂时故障或其他操作不支持
- **THEN** 仅确认两种方法都不可用时 MUST 返回 CapabilityUnsupported 并提示手动新建及历史可读，握手已明确均不支持时零恢复调用。超时、断连、鉴权、服务限制和额度故障保留各自错误并允许主动重试，不换方法。阶段不明或无关错误不得宣告会话结束。直接输入在恢复失败时不认领附件、不写新轮次，保留历史和原 ID。不得自动新建、重发输入或回灌历史与摘要，回合中断时不得将未知结果宣称为未发送

### Requirement: 外部原生会话零副作用浏览与发消息自动登记恢复

持有只读令牌的连接查询或预览外部原生会话时，控制面 MUST 严禁写入 `control.db` 或 `transcript.db`；宿主适配器与控制面不维护任何 45 秒只读连接池（`ShortTtlReadPool` / `external_read_warmer_ttl` 已物理清退）：标准 ACP 驱动采用基于规范化路径的 `Singleflight` 去重并发并在只读查询后立即优雅关闭进程组，`SharedServer` 形态直接复用共享守护执行轻量一元 RPC（`thread/list` / `thread/read`）。预览 MUST 按当前 `native_session_id` 与本次委派子会话严格隔离作用域防串台；遇超时、协议错误或 `-32601` 时 MUST 返回对应错误（不支持返回 `CapabilityUnsupported`）；仅持写令牌发起提示或恢复时 MUST 自动登记或复用会话并经 `resume` 恢复执行。

#### Scenario: 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错

- **WHEN** 分别调用 `external_sessions_list`、`external_session_preview` 浏览外部原生会话、随后调用 `external_session_prompt` 向外部原生会话发起提示词，以及向返回 `-32601` 的 Harness 发起外部列表或预览请求时
- **THEN** 只读列表与预览完成后 `control.db` 与 `transcript.db` MUST 保持零新增写入（标准 ACP 即用即关后子进程退出归零，无 45s 读池残留）；`external_session_prompt` MUST 首次自动登记并在重复调用时复用同一逻辑 `sessionId` 恢复执行；对不支持的 ACP 方法 MUST 返回 `CapabilityUnsupported`

#### Scenario: 外部原生会话只读连接池复用、跨会话预览隔离、写接管驱逐与五步停机归零

- **WHEN** 分别以无权端与授权端同键并发调用 `external_sessions_list`、`external_session_preview` 浏览同工作区多个外部原生会话（注入前次会话滞后残留事件、未声明跨会话事件、空白 `session_id` 与合法子委派及超 `260` 条历史更新），随后测试 `-32601`/超时错误、调用 `external_session_prompt` / `start_session` / `delete_native_session` 与 `HeadlessHost::shutdown()` 五步停机时
- **THEN** 标准 ACP 仅通过 `Singleflight` 去重并发且查询完成即用即关退出归零（物理不存在 `ShortTtlReadPool` / 45s 读池），`SharedServer` 直接复用共享守护一元 RPC 且 `control.db` 与 `transcript.db` 零写入；`PreviewScopeTracker` 与排空 MUST 仅保留目标会话与已委派子会话事件并丢弃残留与未声明跨会话事件；停机后受管子/孙进程 PID MUST 彻底退出归零

### Requirement: 会话列表、归档控制与级联硬删除闭环

持有相应授权的连接 MUST 支持通过 `session_list` 按归档标记筛选会话列表、通过 `session_archive` 切换归档状态（零进程拉起）；执行 `session_delete_hard` 彻底删除会话时，控制面 MUST 先停止活跃 `SessionActor` 并向全部在线 `CursorStream` 订阅者下发 `SubscriptionClosed(SessionDeleted)`（不中断同一连接其余订阅）、回收受管进程组，随后严格排空展示快照 FIFO 队列后删除该会话全部时间线与子表记录及磁盘 `Blob` 文件并触发增量空间回收，从 `control.db` 删除会话记录（保留最小审计记录），并尽力调用原生 `session/delete`（失败或不支持不回滚本地删除）。

#### Scenario: 会话归档筛选与彻底硬删除在线订阅通知及全链路清理

- **WHEN** 创建并运行包含持久 `Blob` 与审批审计的会话并在连接同时订阅多条流期间先切换归档筛选列表，随后执行 `session_delete_hard` 彻底删除目标会话时
- **THEN** 归档会话 MUST 从默认 `includeArchived = false` 列表隐藏并可切回；硬删除期间目标会话在线订阅 MUST 立即收到 `SubscriptionClosed`（`reason = session_deleted`）而其余会话订阅不受影响；受管进程组、`transcript.db` 明细与磁盘 `Blob` 及 `control.db` 会话记录 MUST 全部彻底清除并触发空间回收，最小 `approval_audit` 保留，尽力原生删除结果准确回传

### Requirement: 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离

`auriga-node` 内的控制面 MUST 扩展 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent` 与唯一根 `SessionActor`，在维持串行定序、`LocalOwner`/`RemoteClient` 写权限隔离及四层单向依赖的前提下支持：`SessionPrompt(effort)`/`ExternalSessionPrompt(effort)`；活跃期 `SessionSteer`（直发并发连接，持权威 `native_turn_id` 且 `activeTurnNotSteerable` 不破流）；空闲期 `SessionFork`（派生独立逻辑与原生会话）；空闲期 `SessionReview`（纳入现有回合与看门狗监管）；对于冷态未建连会话在执行 `effort`、`fork` 或 `review` 前 MUST 支持按需唤醒握手刷新 `HarnessCapabilities` 后再裁决。

#### Scenario: 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝

- **WHEN** 在 `SessionActor` 与 `ingress` 集成验证中，分别由 `LocalOwner`/`RemoteClient` 与越权 `RemoteNotifier`/`LocalAdmin` 调用 `session_prompt(effort)`（含冷态按需唤醒刷新能力）、`session_steer`（覆盖活跃可插话回合、`activeTurnNotSteerable` 拒收、无活跃回合）、`session_fork` 与 `session_review`（覆盖空闲态成功与忙碌/排队态冲突拒绝）时
- **THEN** 越权角色 MUST 被统一返回 `Unauthorized` 拦截且不触达下行驱动；合法 `session_steer` MUST 携正确 `expectedTurnId` 成功注入当前活跃回合且拒收不中断原有流；`session_fork` MUST 创建独立逻辑会话与独立代际，源会话原有时间线与快照 MUST 零污染；`session_review` MUST 纳入常规回合状态机直至正常完成或取消

### Requirement: `SessionRevert` 原生锚点映射、换代历史裁剪与在线订阅同步

控制面 MUST 持续通过下行 `TurnStarted { native_turn_id }` 与展示快照锚点跟踪维护每轮 `(turn_index -> native_turn_id)` 映射；仅当目标会话完全空闲且无排队输入时允许执行 `SessionRevert`：若热会话句柄在线则优先经其直接发起 `thread/revert`，仅无热连接时回落短连调用（下行失败立即中止）；待下行回退成功后排空前序写、调用 `revert_session_turns` 原子裁剪 `< before_turn_index` 并推进代际 `new_gen`，重同步定序器与回放环并广播 `StreamReset(new_gen)`，且响应声明 `filesystemUnchanged: true`；若下行成功但本地回退失败，则拒绝伪造新代际并保留脏标以供恢复换代。

#### Scenario: `SessionRevert` 跨轮次精确回退、在线订阅重同步与工作区磁盘零改写

- **WHEN** 会话完成 3 轮对话后（且在工作区目录保留本地文件修改）提交 `session_revert` 回退到第 1 轮（`beforeTurnIndex = 1`），随后检查在线订阅端收帧、只读历史分页、重启恢复后再续聊第 1 轮，以及模拟忙碌态或缺失原生锚点调用 `session_revert` 时
- **THEN** 成功回退 MUST 先推进生成新 `generation` 并向所有在线订阅端发送 `StreamReset`，只读分页与冷启动恢复 MUST 仅保留轮次 `0` 的条目并从新 `turnIndex = 1` 续接，本地工作区磁盘文件 MUST 保持原样未修改且响应 `filesystemUnchanged` 为 `true`；忙碌态、越权或原生回退失败 MUST 拒绝请求且保持原代际与本地历史完整未改

### Requirement: 控制面结构化 Diff 阈值裁剪与受管只读 Blob 旁路外置

控制面 `SessionActor` 处理来自任意下行驱动的结构化文件变更增量时 MUST 统一执行防膨胀阈值治理（单文件内联补丁预览不超过 `16 KiB`，单帧所有文件预览合计不超过 `64 KiB`）；超出阈值的 Unified Diff 文本 MUST 通过 `BlobLeasePort` 写入绑定该会话的只读受管 Blob（`df-` 保留前缀），在控制流 `FileDiffPayload` 中仅下发截断后预览、`truncated = true` 与 `diffBlobId`，以便前端与远程端复用受鉴权 `auriga-blob://` / `/api/access/v1/blobs/<blob-id>` 按需读取完整 Diff，并在会话硬删除或回合被 `revert` 裁剪后正确清理。

#### Scenario: 超限 Diff 旁路写入只读 `df-` Blob、控制流裁剪与鉴权读取

- **WHEN** 下行驱动向活跃根会话推送小补丁与超过 `16 KiB`（或合计超 `64 KiB`）的大文件 Unified Diff，控制面下发 `StreamDelta` 并落盘快照后，分别经本机 `auriga-blob` 协议与远程配对网关端点携带合法 `diffBlobId` 与 `Range` 请求拉取全文时
- **THEN** 下行控制流帧内的单个与总预览字节数 MUST 严格受控在阈值内并携带非空 `diffBlobId`；桌面与远程受鉴权读取接口 MUST 返回完整原始 UTF-8 Unified Diff（含 `Range 206` 分片支持），且该控制流防膨胀逻辑不依赖具体驱动实现

### Requirement: 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播

控制面 MUST 对 `session_rename` 强制校验 `SessionWriteToken` 并执行 `CommandDurability::Persistent` 持久级幂等（同一 `(clientId, requestId)` 与相同参数重放原结果而不重复写库，同键异参拒绝）；控制面 MUST 校验非空 `sessionId` 且拦截不存在或正在并发硬删除的会话，将 `None`、空串或纯空白标题归一化为 `None`（恢复默认路径派生展示），裁剪合法标题首尾空白并拒绝含控制字符或超长（超过 `200` 字符或 `1024` UTF-8 字节）标题；持久化更新 `control.db` 后 MUST 同步触发 `WatchTopic::SessionsSummary` 修订号递增广播并仅确认目标 `sessionId`，全程零 Harness 子进程拉起且错误响应、调试输出与日志均不得泄露用户标题原文。

#### Scenario: `session_rename` 权限隔离、标题归一化脱敏、状态校验与零进程执行

- **WHEN** 分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `session_rename`（覆盖合法标题首尾裁剪、`title: None` 与纯空白恢复默认、含控制字符与超长 `> 200` 字符或 `> 1024` UTF-8 字节标题、空白或不存在 `sessionId`、正处于硬删除守卫中的 `sessionId` 以及冷态/已归档会话）时
- **THEN** `LocalOwner` 与 `RemoteClient` 对合法请求 MUST 成功持久化更新并返回目标 `sessionId`，读取摘要反映规范化状态（`None` / 空串 / 纯空白返回 `title: None`，`archived` 会话保持 `archived: true`），且全程 `HarnessPort::start_session` 与 `HarnessPort::resume_session` 调用次数 MUST 为 `0`；`LocalAdmin` 与 `RemoteNotifier` MUST 被拦截返回 `Unauthorized`；空白/不存在/硬删除中 `sessionId` 与超长或含控制字符标题 MUST 返回 `InvalidRequest` 且原会话标题保持不变；所有失败响应与 `SessionRenameParams`/`SessionSummary` `Debug` 输出 MUST 不含标题原文

#### Scenario: `session_rename` 跨连接 `SessionsSummary` 实时广播与持久幂等跨重启重放

- **WHEN** 已授权客户端订阅 `WatchTopic::SessionsSummary` 期间，另一客户端先后通过 `ingress` 对活跃及冷态会话发送 `session_rename`（先重命名为自定义标题，再传 `title: None` 清空恢复），随后以同一 `(clientId, requestId)` 在同实例及共享持久化存储重建的新控制面实例上重放相同请求并对比同键异参请求时
- **THEN** 观察订阅端 MUST 实时收到 `revision` 严格递增的 `WatchUpdate(SessionsSummary)` 快照并精确反映最新 `title` 及清空回 `None` 结果；同键同参在持久窗口内（含跨实例重建后）MUST 直接重放原 `sessionId` 成功确认 且 `ControlStore::update_session_title` 写入次数不再递增；同键异参请求 MUST 返回 `InvalidRequest`（幂等冲突）且不覆盖既有标题

### Requirement: Git Worktree 隔离创建、原生 Fork 挂载与按需先排空回收

控制面 MUST 通过窄端口支持在 `session_create` 与 `session_fork` 中按需创建绑定隔离的 Git Worktree（持久化元数据并脱敏路径，非法/空分支名与冲突报错，下游失败时发起受归属核验约束的补偿）；`session_archive` 与 `session_delete_hard` 在 `cleanup_worktree == false` 或存在同工作区兄弟会话时 MUST 保留磁盘目录；仅当 `cleanup_worktree == true` 清理受管 Worktree 前 MUST 先加锁阻断并发重建与外部接管，等待全部绑定该路径的 `SessionActor` 受管进程组（含触发 `thread/unsubscribe` 解锁及临时目录清理）彻底退出后再对已验证目标执行移除与 `prune --dry-run` 只读检查，确认目标解绑且不得清理旁树登记。

#### Scenario: 并发双 Worktree 隔离创建、原生 Fork 挂载、冲突报错与失败补偿回滚

- **WHEN** 在同一 Git 仓库并发创建两个独立 Worktree 会话及一次启用 Worktree 的 `session_fork`，随后尝试以已被占用的分支名或空分支名创建 Worktree，并分别在归属证据完整、丢失和清理受阻时模拟驱动 `fork_thread` 失败
- **THEN** 两个并发会话与派生会话 MUST 各自绑定独立隔离目录并写入互不干扰的文件（主仓库工作区保持干净），`SessionSummary` 准确回填且跨重启保留 `gitBranch`、`isWorktree`、`worktreePath`（`Debug` 脱敏）与 `worktreeCleaned`；冲突分支与显式空分支名创建 MUST 返回 `InvalidRequest`；`fork_thread` 失败 MUST 自动发起补偿，证据充分且可移除时清理本次创建目录不留孤儿残留，缺证时保留目录，缺证或回收失败均须报告脱敏失败

#### Scenario: `cleanupWorktree: false` 防误删保护与 `cleanupWorktree: true` 句柄先排空清理

- **WHEN** 存在一个运行中或待卸载的受管 Worktree 会话时，先分别执行 `session_archive(cleanupWorktree: false)`、存在共享兄弟会话下的 `cleanupWorktree: true` 清理及针对非受管普通会话的 `session_delete_hard(cleanupWorktree: true)`，随后在无共享兄弟会话且活跃进程占锁窗口内执行 `session_archive(archived: true, cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)` 时
- **THEN** `cleanupWorktree: false`、共享兄弟会话场景与非受管工作区场景 MUST 完整保留磁盘目录（共享兄弟会话触发清理返回 `InvalidRequest`）；`cleanupWorktree: true` 清理受管 Worktree 前 MUST 先在工作区清理互斥守卫保护下将绑定该目录的活跃 `SessionActor` 受管进程组与在途停用卸载任务彻底排空归零，确认归属后移除磁盘 Worktree 目录并清理 Git 元数据，仅确认移除与解绑完成后将 `worktreeCleaned` 更新为 `true`（归档场景）或完成全链路硬删除清理（硬删除场景）。未完成绑定若目录消失且无法核实解绑，MUST 保留绑定并报错，已标记完成的重复清理保持幂等

### Requirement: 会话运行配置动态切换串行校验、权限拦截与摘要广播

控制面 `session_config_update` MUST 强制校验 `SessionWriteToken` 与 `Persistent` 幂等，拒绝空白/空更新/归档会话；`SessionActor` 串行校验更新：对 `model` 仅检查安全语法且零本地白名单拦截，对 `permissionMode` 校验能力支持与枚举；仅将显式改动项记为覆写并在激活/唤醒时按单维 Delta 下发，失败不脏写且成功时仅返回 `sessionId` 并实时广播 `SessionsSummary`。

#### Scenario: `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播

- **WHEN** 在控制面分别执行：（1）以 `LocalAdmin` 与 `RemoteNotifier` 调用 `session_config_update`；（2）以合法写令牌向未声明 `permissionModes` 的驱动（如 `pi`）提交 `permissionMode`、向已声明能力会话提交越界 `permissionMode` 与非法控制字符 `model`、提交任意合法自定义模型名（如 `"custom/my-model-2026"`，包含空模型列表冷态驱动）、向已归档会话提交或全空字段；（3）先验证驱动下发失败时不脏写，再对冷会话与活跃会话成功切换合法自定义 `model` 或 `permissionMode` 并重放同幂等键请求时
- **THEN** 场景（1）MUST 返回 `Unauthorized`；场景（2）不支持权限维度 MUST 返回 `CapabilityUnsupported`，越界 `permissionMode`/含控制字符 `model`/空参数/归档会话 MUST 返回 `InvalidRequest`，合法自定义模型名 MUST 无白名单阻断并成功转发至底层驱动（如 `turn/start` 或 `session/set_model`）；场景（3）失败时 `SessionSummary` 生效值保持原值，成功时首次和重放仅确认 `sessionId`，同幂等键仅执行一次真实切换、`SessionsSummary` 广播最新状态且未修改维度保持零覆写

### Requirement: 控制面结构化提问单次裁决屏障、状态持久化与隐私脱敏

控制面 `SessionActor` 与 `AttentionTracker` MUST 在收到提问请求时广播 `Pending` 卡片并记录待答提醒；`elicitation_respond` MUST 校验 `SessionWriteToken` 与答案合法性（每道子题须有选中项或受控补充文本，非法返回 `InvalidRequest` 且不消费卡片），经单次消费屏障提交后冻结 `Submitted`/`Cancelled` 并消除提醒（抢答后到冲突拒绝，同键遵循 `Persistent` 幂等）；未决期间 MUST 阻止空闲回收，取消、子回合结束、失败或停机 MUST 自动失败关闭并随 `transcript.db` 还原；日志与审计表 MUST 零选项与补充文本泄漏。

#### Scenario: 权鉴校验、答案合法性约束、并发抢答互斥、持久幂等与历史还原

- **WHEN** `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 对待决结构化提问发起 `elicitation_respond`（依次覆盖越权访问、缺失必答题或禁用 `allowCustomInput` 提交 `customNote`、两写客户端并发抢答、同 `(clientId, requestId)` 重试与重开历史分页查询）时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；非法答案提交 MUST 返回 `InvalidRequest` 且保持待决提问未消费；并发抢答 MUST 仅胜出者成功并将卡片冻结为 `Submitted`（含规范化 `submittedAnswer`），落败方 MUST 返回 `InvalidRequest` 且驱动仅收到一次写入；胜出者同键重试 MUST 通过 `Persistent` 幂等窗口直接重放；`session_history_page` MUST 无损还原终态 `ElicitationCardPayload` 且不改变 `transcript.db` Schema 版本

#### Scenario: 全生命周期自动 `Cancelled` 失败关闭、`AttentionTracker` 联动与零文本泄漏

- **WHEN** 会话在存在待决结构化提问期间发生对端取消、用户 `session_cancel`、子回合结束（仅清理所属子会话提问）、回合失败、热删除或宿主停机，同时启用控制面 `tracing` 日志与 `control.db` 审计记录（提问含敏感特征哨兵文本）时
- **THEN** 所有受影响待决提问 MUST 自动进入 `Cancelled` 终态并清除待决槽位及 `AttentionTracker` 提醒（异常失败跃迁须在同一原子锁内清除待决提问并标为失败，不产生虚假 `Silent` 闪烁）；`tracing` 日志输出与 `control.db` 持久化审计表中 MUST 零任何选项文本、题干或 `custom_note` 哨兵出现

### Requirement: 会话创建期初始模型与权限模式零进程校验、冷态回显及首轮唤醒同步

控制面 `session_create` MUST 强制校验 `SessionWriteToken` 与 `Persistent` 幂等，在不拉起子进程前提下校验初始参数：对 `model` 仅做安全语法校验（零本地白名单），对 `permissionMode` 校验能力枚举；等于驱动当前默认项的入参 MUST 归一为 `None`（零隐式覆写）；仅非默认项首轮透传一次，后续常规回合保持零覆写且 `resume` 观测值绝不回环覆写。

#### Scenario: 创建期权限矩阵、零子进程能力与枚举校验、冷态即时回显及持久幂等

- **WHEN** 分别以 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 调用携带可选 `model` / `permissionMode` 的 `session_create`（覆盖空白串、含控制字符 `model`、任意合法自定义 `model`、已知越界 `permissionMode`、已确认无 `permissionModes` 驱动的模式请求、等于驱动默认值的 `model`/`permissionMode`、显式非默认值与同键幂等重放），并在冷态及卸载后查询 `SessionList` 与 `WatchTopic::SessionsSummary` 时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；空白串/含控制字符 `model` 与已知越界 `permissionMode` MUST 返回 `InvalidRequest`，明确不支持权限维度 MUST 返回 `CapabilityUnsupported`，失败请求零创建会话与零子进程拉起；合法自定义 `model` 无白名单阻断创建成功；等于驱动默认值的入参 MUST 归一为 `None`（零隐式覆写）；显式非默认配置正确回显并支持持久幂等重放

#### Scenario: 首轮唤醒自动配置同步、未探测标准 ACP 复核拦截与失败原子回收

- **WHEN** 对携带初始 `model` / `permissionMode` 创建的新会话发起首轮 `session_prompt`（或后台唤醒）触发底层建连，及通过 `resume` 恢复反向返回不同底层观测配置后的次轮 `turn/start` 时（覆盖成功同步、`permissionMode` 越界或不支持以及 `set_session_config` 失败场景）
- **THEN** 成功时仅建连一次透传用户显式非默认配置（默认项传 `null`），常规回合零覆写，`resume` 返回的观测值仅刷新 `SessionSummary` 观测展示态而次轮 `turn/start` 绝不回环覆写；校验失败或下发失败 MUST 立即 `shutdown` 原子回收刚拉起进程组且零脏写 `control.db` 或时间线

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

### Requirement: URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射

控制面 MUST 对 `elicitation_open_url` 与 `mode: "url"` 的 `elicitation_respond` 强制校验 `LocalOwnerOnly` 权鉴，非本机拥有者一律返 `Unauthorized` 且不消费卡片；已校验完整 URL MUST 仅驻留宿主内存，零落库零日志零外发；未知反向请求与拦截危险 URL MUST 经 `SessionActor` 投射为只读 `DiagnosticNotice` 且不污染 `AttentionTracker` 或升级 `transcript.db`。

#### Scenario: URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发

- **WHEN** 处于 `ElicitationMode::Url` 待决状态时，依次由 `RemoteClient`、`LocalAdmin`、`RemoteNotifier` 与 `LocalOwner` 调用 `elicitation_open_url` 及带 `UrlAuthCompleted`/`Cancelled` 的 `elicitation_respond`（分别覆盖未装配浏览器端口与已装配真实浏览器端口的场景），随后全量检索宿主机运行日志、`control.db`、`transcript.db`、回放缓存、历史分页返回及外部流事件中是否包含完整授权 URL 中的私密查询参数时
- **THEN** `RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用 `elicitation_open_url` 或针对 `mode: "url"` 调用 `elicitation_respond` MUST 一律返回 `Unauthorized` 且待决卡片保持 `Pending` 不被消费；未装配浏览器端口下 `LocalOwner` 调用 `elicitation_open_url` MUST 返回 `CapabilityUnsupported` 并保留卡片可重试/取消；已装配端口下 `LocalOwner` 打开系统浏览器后卡片推进为 `browserOpened: true` 且确认完成后冻结终态；全链路日志、数据库、流广播与历史分页结果中完整敏感授权 URL 及私密查询参数出现次数严格为 `0`

#### Scenario: 未知反向请求与拦截危险 URL 投射为只读 DiagnosticNotice 卡片且不污染 AttentionTracker

- **WHEN** 活跃会话收到驱动观察到的 `UnsupportedReverseRequest` 或因危险 `url` 被失败关闭而产生的 `BlockedExternalUrlAuth` 事件后，检查在线 `TimelineDelta`、`AttentionTracker` 待处理计数，以及宿主重启或 `transcript` 落库后的 `session_history_page` 回读结果（核对 `transcript.db` Schema 版本）时
- **THEN** `SessionActor` MUST 串行生成 `TimelineItemKind::DiagnosticNotice` 卡片并写入 `transcript.db` 回合事件流（保持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION == 6` 零迁移），`AttentionTracker` 待介入/阻塞提醒计数 MUST 不因该只读通知增加，且跨重启 `session_history_page` MUST 无损还原完全脱敏的 `DiagnosticNoticePayload`

### Requirement: 可扩展会话与轮次选项的控制面安全/能力强校验、零覆写边界及部分成功状态同步

控制面 `domain::session_config` 与 `SessionActor` MUST 围绕 `SessionOptionPatch` 与 `TurnPromptOptions` 强制校验扩展选项数目/字节上限、保留键隔离、控制字符、作用域一致性、候选集合与能力白名单（未声明键返 `CapabilityUnsupported`），并在 `session_create` 剥离等于默认值的项及保持常规建连/多轮/`resume` 零隐式覆写；当 `set_session_config` 局部失败并返回非空 `applied_patch` 时，`SessionActor` MUST 即时同步已生效维度到状态快照与 `SessionsSummary` 广播后再返回错误。

#### Scenario: 扩展选项语法/保留键/作用域/未声明能力校验、默认值零覆写及 ACP 部分成功同步闭环

- **WHEN** 在控制面与宿主机跨进程测试中执行：（1）向 `session_create`、`session_config_update`、`session_prompt` 与 `external_session_prompt` 提交合法受支持扩展选项、未声明键、错误作用域键、越界候选值、保留键碰撞、控制字符/超长键值及超 `32` 项集合；（2）创建会话时携带等于 `default_value` 的扩展选项或常规建会话后接连续多轮普通提示并历经卸载 `resume`；以及（3）向声明支持多模式与自定义模型的 ACP 会话同时发送 `permissionMode`（可成功切换）与 `model`（底层拒绝失败）的 `session_config_update` 更新时
- **THEN** 场景（1）未声明键及未知作用域返回 `CapabilityUnsupported`，保留键/错作用域/越界枚举/非法字符/超限返回 `InvalidRequest`，合法声明选项精确透传至对应 `SessionOptionPatch` 或 `TurnPromptOptions`；场景（2）默认值被归一不触发下行覆写，常规建连/恢复全程维持扩展选项零下发；场景（3）即便请求最终返回错误，`SessionActor` 内部状态、`SessionSummary` 生效模式与实时 `SessionsSummary` 广播 MUST 已真实推进为成功切入的新 `permissionMode` 而 `model` 维持原值，消除前后端状态撕裂

### Requirement: 不同根会话独立恢复与同根唯一发布

控制面 MUST 允许不同根会话独立取得进展。同一根会话的重叠冷恢复请求 MUST 合并等待，整棵主子会话树始终只由一个有效执行体串行处理输入、定序和审批。准备中的会话 MUST 不得作为已就绪的执行体对外可用。

#### Scenario: 独立根在慢恢复期间继续服务

- **WHEN** 根会话 A 停在恢复读取，已驻留的 B 收到就绪查询、订阅和活跃运行取消请求，另一个已卸载的根 C 收到恢复请求，且 B、C 所需的外部资源均可用
- **THEN** B 的查询、订阅与取消以及 C 的恢复 MUST 均能在 A 解除阻塞前完成，B 的取消仅作用于自己的运行

#### Scenario: 同根合并、等待者取消与失败重试

- **WHEN** 多个请求同时恢复同一根会话，分别出现首个请求取消、全部等待者取消或控制记录读取失败，之后再发起有效请求
- **THEN** 其他等待者 MUST 能在首个请求取消后继续取得同一次恢复的结果，实际失败 MUST 传递给本轮等待者，全部取消或失败后 MUST 释放本轮预留并允许重试，成功时仅发布一个有效实例且没有遗留等待

#### Scenario: 创建和派生中的会话不可提前使用

- **WHEN** 新建或派生会话已写入记录，初始化仍在进行，其他请求尝试使用该根会话
- **THEN** 初始化完成前 MUST 不得报告执行体就绪、计为活跃或接受输入，其他请求 MUST 不得另行恢复并绕过创建过程

#### Scenario: 硬删除与工作区清理使在途恢复失效

- **WHEN** 恢复与该会话的硬删除或所在工作区清理重叠，恢复结果在删除或清理完成后才返回
- **THEN** 控制面 MUST 丢弃已失效的恢复结果，不得重新发布该执行体及其实时摘要，也不得影响其他工作区的恢复

#### Scenario: 卸载重建与停机隔离旧实例

- **WHEN** 在途恢复被卸载后同根重新恢复，或宿主在恢复期间开始停机
- **THEN** 卸载前的迟到结果和清理动作 MUST 不得覆盖或移除新实例，停机开始后 MUST 拒绝新的发布并唤醒在途等待者，已驻留实例按既有顺序排空退出

#### Scenario: 正常恢复保持定序和审批归属

- **WHEN** 有干净恢复水位和既有轮次锚点的会话被并发唤醒，随后收到交错的主子输入、子会话审批及多个裁决
- **THEN** 会话 MUST 沿用可续接的时间线代际、递增事件序号和连续轮次索引，保持既有锚点与子会话归属，输入串行且审批仅首次有效裁决生效

### Requirement: Watch 首帧交接与会话摘要查询复用

控制面 MUST 在普通状态订阅首次读取之前开始观察相关变化，保持每个订阅独立的完整状态覆盖语义。读取会话列表与摘要 MUST 按有效权限和归档范围复用同一稳定存储版本的基础查询，并从当前会话状态构建结果。

#### Scenario: 首帧期间唯一一次更新与慢订阅收敛

- **WHEN** 已授权客户端订阅 `HostStatus`、`PairedDevices` 或 `SessionsSummary`，相关状态在首次读取期间或首帧发送受阻时变化，此后不再写入，或慢端恢复、断开重订时
- **THEN** 在存储可读且连接有效时该订阅 MUST 最终收到最新完整状态，首帧修订号为 1，后续只在状态改变时递增，允许合并中间状态；取消或授权失效后不得继续推送

#### Scenario: 多观察者共享查询并保持实时状态和授权隔离

- **WHEN** 多个授权连接订阅会话摘要并请求包含或排除归档的列表，期间发生设备、网关、会话持久化及运行状态变化时
- **THEN** 设备或网关变更 MUST 不触发会话列表重查；同一稳定存储版本、相同可见范围和筛选的成功读取 MUST 复用基础查询，变更后新读不得复用旧版，保持排序、路径、运行状态及会话有效能力且不启动 Harness；仅管理端或推送中继不得因复用获得会话数据

### Requirement: 权限模式按发现阶段与创建范围校验

控制面 MUST 按驱动声明的权限发现阶段区分尚待建连、已确认候选与明确不支持。不得依据驱动名称、协议轨道、审批能力或空列表推测发现阶段。静态能力端口沿用既有声明，动态发现不得改变客户端能力结构。

#### Scenario: 仅握手允许先登记合法请求

- **WHEN** 驱动尚待建连才能确定权限候选，客户端在握手后提交含已保存权限模式的创建请求，或同时提交非法参数、未声明扩展键，或冷态显式更新权限
- **THEN** 创建 MUST 只登记合法请求，不拉起驱动，空白模式返回 `InvalidRequest`，未声明扩展键返回 `CapabilityUnsupported`。冷态更新也须先拒绝未声明键，合法权限更新可按需唤醒复核

#### Scenario: 首次建连复核并原子应用

- **WHEN** 创建时登记的权限请求在首次唤醒时遇到匹配候选、本连接默认项、明确空枚举、越界或缺少所需的连接能力
- **THEN** 系统 MUST 仅在本次连接确认匹配后应用一次非默认模式，默认项零覆写。空枚举或缺少连接证据返回 `CapabilityUnsupported`，越界返回 `InvalidRequest`。失败须回收连接，不发送提示、不绑定原生会话、不写入失败回合，常规回合与恢复不回传观测值

#### Scenario: 按工作区和配置世代隔离确认结果

- **WHEN** 同一驱动已通过新建会话确认权限候选或明确无模式，随后在原工作区、另一工作区、新工作树或配置换代后再次创建，含旧代结果迟到
- **THEN** 同一有效范围内已确认无模式的请求 MUST 在创建前返回 `CapabilityUnsupported`，已知越界返回 `InvalidRequest`。工作区、驱动和配置世代间不得借用候选、默认项或空结论，缺少本次连接能力也不得借用目录或历史连接放行

### Requirement: 受管工作树清理须具备可复核的归属证据

受管清理和创建失败补偿 MUST 在控制面批准范围内核实物理路径与归属，仅凭目录布局、路径字符串或缺失的 Git 元数据 MUST NOT 删除现存目录。

#### Scenario: 首次清理归属不足
- **WHEN** 受管布局下已有目录但 Git 指针缺失、伪造、登记不匹配或归属查询失败
- **THEN** 系统 MUST 保留目录和内容，返回脱敏失败，不得标记清理完成或执行影响其他工作树的清理

#### Scenario: 已验证移除途中发生解绑或路径替换
- **WHEN** 已核实登记的工作树移除时遇到短暂占用并丢失元数据，或重试前目标被替换
- **THEN** 系统 MUST 仅对同次操作可证明仍为原对象且已解绑的残留执行有界清理，替换、无法核实或预算耗尽时停止并报告失败，其他工作树保持完整

### Requirement: 持久和瞬态命令共享请求键

同一节点 MUST 在授权后按同一客户端与请求号检查两个窗口。有效期与容量仍分别计算，瞬态命令只写内存，不争抢控制库写锁。

#### Scenario: 跨窗口同键异参

- **WHEN** 有效持久请求键被瞬态命令复用，或有效瞬态请求键被持久命令复用
- **THEN** MUST 返回 InvalidRequest 且不执行第二条命令，跨重启仍识别有效持久键，已淘汰键和其他客户端的键不构成冲突。

### Requirement: 同主体断开与重连时临时附件的归属和清理

节点 MUST 依据已核验的主体区分最后一条控制连接断开前后的临时附件。并存连接继续共享本主体的有效临时租约。最后一条连接退出后 MUST 清理本次尚未转正的租约，不得影响后续连接的有效暂存、其他主体的资源或正式引用。新连接无需等待旧通道退出。保留合法旁路先上传后建连、租约到期、显式释放幂等与整批认领规则。

#### Scenario: 最后断开与新暂存的三种时序

- **WHEN** 同一主体的两条连接先后退出，最后一次退出的清理与下一次暂存分别按清理先完成、暂存先完成或两者交叠执行
- **THEN** 仍有一条连接时 MUST 保留共享租约。最后断开后旧临时项 MUST 得到回收，后续有效暂存的记录和文件必须保留至认领或合法清理，认领可正常交付且不得重复执行。

#### Scenario: 连续重连与迟到操作隔离

- **WHEN** 连续多次断开重连，早先的清理、上传、释放或认领迟到，期间有合法的同标识重新暂存、其他主体临时附件及已有会话的正式附件
- **THEN** 迟到操作 MUST 不得误删、覆盖或转正后来的暂存。早先未转正的孤儿必须可回收。其他主体、已转正附件和已取得提交资格的事务 MUST 不受影响。

#### Scenario: 旁路先上传与已授权连接接手

- **WHEN** 主体已获上传授权，在建立控制连接前通过独立旁路暂存，或收到新连接的欢迎帧后立刻上传，之后通过获准的会话命令认领
- **THEN** 节点 MUST 保持相同主体的有效租约可认领，拒绝越权、过期及失效授权，保留原有整批校验与失败保护。
