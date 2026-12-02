// 本文件由 `crates/contract` 自动生成，请勿手工修改。
// 重新生成：AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p contract

/** 客户端—宿主共享通信协议主版本号（首帧 Hello 强校验）。 */
export const PROTOCOL_VERSION = 1 as const;

/** 跨语言安全时间线序号上限（2^53 - 1）。 */
export const MAX_SAFE_TIMELINE_SEQ = 9007199254740991 as const;

/** 控制通道单条协议帧的最大字节硬上限（256 KiB）。 */
export const MAX_CONTROL_FRAME_BYTES = 262144 as const;

/** 桌面端大载荷旁路只读协议 Scheme。 */
export const BLOB_URI_SCHEME = "auriga-blob" as const;

/** 外部原生客户端大载荷旁路只读路径前缀。 */
export const BLOB_HTTP_PREFIX = "/api/access/v1/blobs" as const;

/**
 * 单主会话写控制代际（`controlEpoch`）的线上不透明令牌。
 * 客户端只能原样回传与做相等比较，不得解析、排序或比较大小。
 */
export type ControlEpochToken = string & { readonly __brand: "ControlEpochToken" };

/**
 * 会话时间线代际（`generation`）的线上不透明令牌。
 * 客户端续接时只判断是否与本地游标代际相等，不得解析、排序或比较大小。
 */
export type TimelineGenerationToken = string & { readonly __brand: "TimelineGenerationToken" };

/**
 * 跨端共享通信层的三类核心原语类别。
 */
export type PrimitiveKind = "command" | "watch" | "cursor_stream";

/**
 * 共享通信连接在握手认证时被授予的权限范围。
 *
 * 本机进程内通道、本机 Owner 通道与免配证书远程 WSS 全部走同一个共享通信入口，
 * 差异仅体现在建立连接时经底层认证核验后绑定的权限范围。
 */
export type AccessScope = "local_owner" | "local_admin" | "remote_client" | "remote_notifier";

/**
 * 首帧 `Hello` 握手中声明的接入客户端形态。
 *
 * 该字段由对端自报，**只能用于交叉校验，不能决定权限范围**：
 * 本机连接以平台对端凭据为准，远程连接以信任账本中的配对登记为准。
 */
export type ClientKind = "desktop_workbench" | "local_cli" | "external_client" | "notifier_relay";

/**
 * 远程网关可授予的对端角色（类型结构上不存在映射为 `LocalOwner` 或 `LocalAdmin` 的分支）。
 *
 * 角色由本机 Owner 配对审批时登记在信任账本中，连接时以账本为准。
 */
export type RemotePeerRole = "client" | "notifier";

/**
 * `CursorStream` 在待发缓冲出现积压时对同一 `anchor_seq` 条目的跨交错帧合并语义。
 */
export type DeltaMergeMode = "append" | "replace";

/**
 * 面向 `RemoteNotifier` 外层暴露的推送投递紧急度提示（无需提醒时直接静默抑制不下发帧）。
 */
export type AttentionUrgency = "alert" | "silent";

/**
 * 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
 */
export type ContractErrorCategory = "protocol_incompatible" | "unauthorized" | "control_epoch_mismatch" | "invalid_request" | "capacity_exhausted" | "capability_unsupported" | "internal_unavailable";

/**
 * 连接首帧强制执行的协议版本与客户端身份能力握手帧。
 */
export type HelloFrame = {
/**
 * 客户端支持的共享通信协议主版本号。
 */
protocolVersion: number,
/**
 * 客户端产品语义版本号（仅供诊断展示，不做兼容性硬锁）。
 */
productVersion: string,
/**
 * 客户端类型声明（自报，仅用于交叉校验）。
 */
clientKind: ClientKind,
/**
 * 客户端声明支持的可选协议能力标识（未知能力由宿主忽略，不报错；旧客户端可省略）。
 */
features: Array<string>, };

/**
 * 宿主对首帧 `Hello` 准入成功后回送的握手确认帧。
 */
export type WelcomeFrame = {
/**
 * 由宿主节点身份公钥确定性派生的权威节点标识（用于多节点跨地址去重、本机自连回环拦截及绑定推送 HPKE AAD）。
 */
nodeId: string,
/**
 * 宿主实际采用的共享通信协议主版本号。
 */
protocolVersion: number,
/**
 * 宿主产品语义版本号（仅供诊断展示）。
 */
productVersion: string,
/**
 * 该连接经认证后被授予的权限范围（以平台凭据或信任账本为准，而非 `Hello` 自报）。
 */
grantedScope: AccessScope,
/**
 * 宿主接受的可选协议能力标识（客户端声明能力与宿主支持能力的交集）。
 */
acceptedFeatures: Array<string>, };

/**
 * 远程连接随首帧提交的设备签名断言（原样交由宿主信任闸门核验）。
 */
export type DeviceAssertion = {
/**
 * 配对时由宿主登记的设备标识。
 */
deviceId: string,
/**
 * 设备私钥签发的 JWS 紧凑序列化断言（严禁写入日志或错误信息）。
 */
compactJws: string, };

/**
 * 会话接入层统一签发的时间线事件定序戳（实时 `CursorStream` 推送与 `transcript.db` 历史快照共用）。
 *
 * - `generation`：不透明时间线代际（重放换代或崩溃缺口恢复时由宿主分配新值，只做相等比较）；
 * - `event_seq`：当前代际内由 `SessionActor` 严格单调递增分配的事件序号（推进流游标与快照水位）；
 * - `anchor_seq`：目标条目首次出现时的位置序号（恒满足 `anchor_seq <= event_seq`；工具晚完成原位更新保持首次 `anchor_seq` 不变，确保不重排后续文字）。
 */
export type TimelineEventStamp = { generation: TimelineGenerationToken, eventSeq: number, anchorSeq: number, };

/**
 * 会话时间线条目原子类型枚举（跨桌面工作台与外部移动端共享的单一真源）。
 */
export type TimelineItemKind = "user_prompt" | "assistant_message" | "reasoning_block" | "tool_call" | "subagent_delegation" | "approval_card";

/**
 * 单条结构化对话时间线条目投影模型（单一真源）。
 */
export type TimelineItemModel = {
/**
 * 当前代际内用于原位更新定位的稳定条目键。
 */
itemKey: string,
/**
 * 统一事件定序戳（`anchorSeq` 锁定首次出现位置）。
 */
stamp: TimelineEventStamp,
/**
 * 所属对话轮次索引（从 0 开始）。
 */
turnIndex: number,
/**
 * 条目类型。
 */
kind: TimelineItemKind,
/**
 * 该条目是否已结束流式输出并定稿。
 */
isComplete: boolean, };

/**
 * 慢连接待发缓冲触及字节硬上限时下发的流滞后降级通知（引导客户端走快照分页补齐后重续游标）。
 */
export type StreamLaggedNotice = {
/**
 * 当前活跃时间线代际。
 */
generation: TimelineGenerationToken,
/**
 * 丢弃积压缓冲时的最新事件水位序号。
 */
watermarkEventSeq: number, };

/**
 * 面向 `RemoteNotifier` 按中继管辖范围下发的端到端 HPKE 加密提醒信封。
 */
export type AttentionDigestEnvelope = {
/**
 * 独立于真实 `deviceId` 的随机不透明推送路由标识（防多中继枚举设备列表）。
 */
pushTargetId: string,
/**
 * 推送去重标识。
 */
notificationId: string,
/**
 * 外层投递紧急度提示（`Alert` 或 `Silent`）。
 */
urgency: AttentionUrgency,
/**
 * 经定长填充并绑定 AAD 的 RFC 9180 HPKE 密文（Base64URL 编码，严禁含会话敏感正文）。
 */
ciphertext: string, };

/**
 * `Command` 原语的线上请求信封（幂等作用域为 `(clientId, requestId)`，`clientId` 由连接授权确定）。
 *
 * 幂等记录的存储持久级别由宿主按指令类型静态确定，客户端不在线上声明（见 ADR-0008）。
 */
export type CommandEnvelope<P> = {
/**
 * 客户端生成的幂等请求标识（同键异参返回 `InvalidRequest`）。
 */
requestId: string,
/**
 * 指令名称（随首批会话与宿主管控指令落地收敛为强类型判别联合，见 ADR-0008）。
 */
action: string,
/**
 * 会话写指令必须携带的写控制代际令牌（只做相等比较）。
 */
controlEpoch?: ControlEpochToken,
/**
 * 指令载荷。
 */
payload: P, };

/**
 * `Watch` 原语的线上状态快照帧（订阅即获最新完整状态，中间旧态自动覆盖）。
 */
export type WatchFrame<S> = {
/**
 * 订阅主题标识。
 */
topic: string,
/**
 * 主题内单调递增的状态修订号（不超过 [`MAX_SAFE_TIMELINE_SEQ`]）。
 */
revision: number,
/**
 * 完整状态快照。
 */
state: S, };

/**
 * `CursorStream` 原语的线上有序增量帧。
 *
 * 线上 `eventSeq` 严格单调递增但**不保证连续**：积压合并会折叠同锚点的中间事件，
 * 客户端续接时只依赖 `(generation, lastEventSeq)` 水位比较。
 */
export type CursorStreamFrame<D> = {
/**
 * 流标识（会话时间线或子 Agent 步骤流）。
 */
streamId: string,
/**
 * 统一事件定序戳。
 */
stamp: TimelineEventStamp,
/**
 * 客户端应用该增量时采用的合并语义。
 */
mergeMode: DeltaMergeMode,
/**
 * 该帧是否由积压窗口内多条增量折叠而成。
 */
coalesced: boolean,
/**
 * 增量载荷。
 */
delta: D, };
