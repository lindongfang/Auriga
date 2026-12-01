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

**会话事件定序戳（TimelineEventStamp）**：
由控制面会话接入层（`session_hub`）在接收 ACP 事件与标准重放时统一分配的唯一定序标识（含时间线代际 `generation`、单调事件序号 `eventSeq` 与条目首次出现位置序号 `anchorSeq`），供实时 `CursorStream` 推送、弱网帧合并与 `transcript.db` 快照持久化共同使用。
_Avoid_: 让实时网关与展示快照库各自维护互不对齐的独立事件编号

**展示快照库（TranscriptCache）**：
与核心控制面库（`control.db`）物理隔离的平台自有持久化结构化展示缓存（`transcript.db`），原样消费会话接入层签发的 `TimelineEventStamp`，默认按 30 天滑动有效期（仅随实际写入与实质变更同步刷新）及 10 GiB 总磁盘上限淘汰，仅用于首屏秒开、离线分页与轻量恢复衔接，绝不拼回文本冒充原生模型上下文，也不解析厂商私有文件。
_Avoid_: 将展示快照库称为永久聊天档案、管理事实备份或模型上下文来源

**会话控制权接管（SessionControlTakeover）**：
主会话（根执行树）在活跃加载期内对单个受信客户端的独占写控制状态（支持顶号式显式接管并推进 `controlEpoch`；`controlEpoch` 由宿主启动代际与运行期全局单调计数组成，计数不随会话释放重置，对外为只做相等比较的不透明字符串），其余受信客户端保持只读观察；本机桌面窗口与远程同源浏览器平等参与接管协调，随显式释放、控制端撤销、会话资源释放或宿主重启将控制持有关系归零。
_Avoid_: 将单会话控制权接管混称为设备配对授权，或误作平台对外部 CLI 会话的纳管

**能力凭证令牌（CapabilityToken）**：
控制面 `trust` 模块在核验客户端身份、会话写控制权或本机进程所有者权限后签发的不可伪造编译期类型凭证（如 `ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`），配合统一共享通信入口在连接握手时绑定的权限范围（`AccessScope`）强制约束业务接口调用资格。
_Avoid_: 跨模块传递未验权的裸字符串客户端 ID 代替权限核验，或为本机管控绕开共享通信层另建旁路直调

**响应式通信三原语（Command / Watch / CursorStream）**：
单一共享通信入口面向桌面 IPC、本机 Owner Named Pipe 与远程同源 WSS 的统一交互抽象：`Command` 表示带幂等标识的单次指令；`Watch` 表示订阅即获最新快照、中间旧态自动覆盖的状态流；`CursorStream` 表示绑定 `TimelineEventStamp` 且支持弱网自适应帧合并的有序对话增量流。
_Avoid_: 为桌面 IPC、CLI 命名管道与远程 WSS 维护多套规则不一致的通信入口或状态机

**热插拔同源网关（Hot-Swappable Web Gateway）**：
由在 Cargo 依赖图上仅依赖 `auriga-contract` 的独立 Crate `auriga-remote-gateway` 实现、在宿主进程内可动态启停的 Direct TLS + WSS 服务；编译期物理隔离控制面与本机 Owner 权限面，连接固定授予 `AccessScope::RemoteClient`。关闭时宿主以免证书纯本机模式运行，开启后在不中断活跃 ACP 会话的前提下向外部浏览器提供轻量伴侣端接入。
_Avoid_: 强制要求仅本机桌面使用者预先配置 TLS 证书才能启动宿主
