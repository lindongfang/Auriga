# Auriga 领域术语表

本术语表统一界定原生会话、控制面协调、跨端共享通信与宿主生命周期中的核心概念。具体产品行为约束以 `openspec/specs/` 对应规格与 [Auriga 总体系统架构](../docs/architecture/overview.md) 为准。

## Language

**启动配置（HarnessDefinition）**：
描述如何启动和接入一个 Harness 的配置，与其引用的接入来源分别存在。
_Avoid_: 将每份启动配置视为独立接入来源

**接入来源（NativeScope）**：
平台显式配置的 Harness 会话来源命名空间，同一来源可以由多个启动入口引用。
_Avoid_: 将来源身份当作已自动验证的物理存储或账户身份

**原生会话身份**：
接入来源及其中的原生会话标识共同表达的会话身份，同一来源内不随启动入口或连接变化。
_Avoid_: 仅用会话短 ID 表示全局身份

**Harness 连接代际**：
宿主与 Harness 一次有效协议连接的生命周期，与客户端连接及原生会话身份分别存在。
_Avoid_: 不加区分地称为当前连接

**原生操作上下文**：
具有真实来源、目标和有效生命周期的原生操作归属，可以是加载、恢复或一次输入执行。
_Avoid_: 将所有原生操作称为聊天轮次或 Run

**平台 Run**：
平台派发一次用户输入后跟踪的执行过程，与尚未发送的队列项分别存在，不代表查看、加载或外部输入。
_Avoid_: 为读取或审批凭空建立执行轮次

**会话串行化执行体（SessionActor）**：
宿主运行期为每个活跃根主会话**及其派生的整棵子 Agent 执行树**共同维护的唯一串行化并发实体，独占该会话树的 `SessionEventSequencer`、`controlEpoch` 写控制状态、共享输入队列与主/子会话待决权限审批，在内存同步完成子会话事件与审批归属路由，消除异步查库竞态。
_Avoid_: 为每个子 Agent 各自拆分独立状态机或依赖异步数据库查询路由子会话实时审批

**会话事件定序戳（TimelineEventStamp）**：
由 `SessionActor` 独占不可克隆定序器统一分配的唯一定序标识（含不透明时间线代际 `generation`、单调事件序号 `eventSeq` 与条目首次出现位置序号 `anchorSeq`，两个序号收紧在跨语言安全整数上限 `2^53 - 1` 内）：`generation` 由宿主级分配器以“启动随机标识 + 运行期计数”签发、只做相等比较且跨重启不复用，原位更新按稳定条目键映射当前代际 `anchorSeq`，供实时 `CursorStream`、跨交错帧索引合并与 `transcript.db` 批量合并落盘共同消费。
_Avoid_: 让实时网关与展示快照库各自维护独立编号，或在跨代更新中直接使用裸序号覆盖条目

**展示快照库（TranscriptCache）**：
与核心控制面库（`control.db`）物理隔离、存放于系统标准缓存目录的持久化结构化展示缓存（`transcript.db`），原样消费 `TimelineEventStamp` 批量合并落盘，同事务维护 `session_subagents` 侧表（支撑跨页 O(1) 还原委派卡片）与会话级 `active_dirty_sessions` 活跃脏表（精准隔离断电写入缺口而不误伤冷会话），按可配置保留期与总磁盘上限淘汰，绝不拼回文本冒充原生模型上下文。
_Avoid_: 将展示快照库混放于需同步备份的核心数据目录，或称为永久聊天档案与模型上下文来源

**会话控制权接管（SessionControlTakeover）**：
主会话（根执行树）在活跃加载期内对单个受信客户端的独占写控制状态（支持顶号式显式接管并推进 `controlEpoch`；`controlEpoch` 由宿主启动代际与运行期全局单调计数组成，计数不随会话释放重置，对外为只做相等比较的不透明字符串），其余受信客户端保持只读观察；本机桌面窗口与外部远程客户端平等参与接管协调，随显式释放、控制端撤销、会话资源释放或宿主重启将控制持有关系归零。
_Avoid_: 将单会话控制权接管混称为设备配对授权，或误作平台对外部 CLI 会话的纳管

**能力凭证令牌（CapabilityToken）**：
控制面 `trust` 模块通过 `pub(in crate::trust)` 编译器隐私边界内部唯一签发的不可伪造、不可复制类型凭证（如 `ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`），同 Crate 内的 `gateway` 子模块与外部 Crate 均无法自行铸造，配合连接握手绑定的权限范围（`AccessScope`：含桌面工作台完整本机范围 `LocalOwner`、CLI 管理与应急范围 `LocalAdmin`、`RemoteClient` 及只读提醒范围 `RemoteNotifier`）强制约束业务接口调用资格。
_Avoid_: 在协议分发层自行铸造令牌、跨模块传递裸字符串客户端 ID 代替权限核验，或绕开共享通信层另建旁路直调

**响应式通信三原语（Command / Watch / CursorStream）**：
共享通信入口在通过首帧 `Hello` 版本握手后面向进程内通道、本机 Owner 通道与远程 WSS 的统一交互抽象：`Command` 表示按 `(clientId, requestId)` 两级有界幂等去重（持久副作用同事务落 `control.db`，瞬态运行期协调落内存 LRU）的强类型指令；`Watch` 表示订阅即获最新快照、中间旧态自动覆盖的状态流；`CursorStream` 表示支持水位游标续接、换代重置通知、按 `anchorSeq` 索引跨交错帧合并（文本 `Append` / 状态 `Replace`）及慢连接 `StreamLagged` 上限降级的有序对话增量流。
_Avoid_: 为桌面端、CLI 与外部远程端维护多套规则不一致的协议入口，或在帧合并时用覆盖语义丢弃增量文本

**热插拔远程协议网关（Hot-Swappable Remote Gateway）**：
由在 Cargo 依赖图上仅依赖 `contract` 的独立 Crate `remote-gateway` 实现、在宿主内可动态启停的免配证书纯协议网关（默认节点自签 TLS + 配对码内嵌公钥指纹执行 SPKI 固定，承载 WSS 通道与设备 JWS 请求头鉴权的 `/blobs` 流读取，不托管网页静态资源）；由自身定义传输层窄后端端口 `RemoteBackend` 并由 `host` 绑定控制面唯一准入闸门 `trust::TrustGate` 注入，仅向外部独立移动端项目与推送中继授予 `RemoteClient` 或 `RemoteNotifier` 范围（范围取自信任账本配对登记，不取自 `Hello` 自报）。
_Avoid_: 在远程网关内耦合控制面状态，或强制要求用户预先申请公网域名 TLS 证书才能开启远程连接

**待关注事项摘要（AttentionDigest）**：
面向 `AccessScope::RemoteNotifier` 外部推送中继开放的只读 `Watch` 摘要状态，按中继管辖范围生成 `{ pushTargetId, notificationId, urgency, ciphertext }` 信封：外层仅暴露独立于真实 `deviceId` 的随机路由标识与投递紧急度（`alert` 响铃弹窗 / `silent` 撤回未读消角标，无需提醒时静默抑制不下发帧），内层摘要（不含任何提示词、参数或正文）经定长填充后采用标准 HPKE（RFC 9180，绑定 `(nodeId, pushTargetId, revision, urgency)` 为 AAD 防篡改与重放）端到端加密下发。
_Avoid_: 在通知摘要中携带会话敏感正文、向所有中继暴露全局明文设备列表、无区分触发响铃推送，或将推送通知本身当作客户端操作授权依据
