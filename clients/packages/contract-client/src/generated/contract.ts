// 本文件由 `crates/protocol` 自动生成，请勿手工修改。
// 重新生成：AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-protocol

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

/** 首帧协商能力标识：定长 256B RFC 9180 HPKE 加密提醒摘要流。 */
export const FEATURE_ATTENTION_DIGEST_HPKE_V1 = "attention_digest_hpke_v1" as const;

export const FEATURE_READ_ONLY_EXTENSIONS_V1 = "read_only_extensions_v1" as const;
/** 首帧协商能力标识：移动客户端自助推送目标绑定指令。 */
export const FEATURE_PUSH_TARGET_BINDING_V1 = "push_target_binding_v1" as const;

/** 工作区源码只读查询允许的单个文件最大逻辑字节上限（512 KiB）。 */
export const WORKSPACE_READ_FILE_MAX_BYTES = 524288 as const;

/** 工作区源码只读查询内联直返的总 UTF-8 字节阈值（128 KiB）。 */
export const WORKSPACE_READ_FILE_INLINE_MAX_BYTES = 131072 as const;

/**
 * 会话时间线代际（`generation`）的线上不透明令牌。
 * 客户端续接时只判断是否与本地游标代际相等，不得解析、排序或比较大小。
 */
export type TimelineGenerationToken = string & { readonly __brand: "TimelineGenerationToken" };

/**
 * 跨端共享通信层的三类核心原语类别。
 */
export type PrimitiveKind = "command" | "watch" | "cursor_stream" | "unknown";

/**
 * 共享通信连接在握手认证时被授予的权限范围（安全敏感枚举：`Unknown` 不持有任何权限）。
 *
 * 本机进程内通道、本机 Owner 通道与免配证书远程 WSS 全部走同一个共享通信入口，
 * 差异仅体现在建立连接时经底层认证核验后绑定的权限范围。
 */
export type AccessScope = "local_owner" | "local_admin" | "remote_client" | "remote_notifier" | "unknown";

/**
 * 首帧 `Hello` 握手中声明的接入客户端形态（安全敏感枚举：`Unknown` 在所有准入入口一律失败关闭）。
 *
 * 该字段由对端自报，**只能用于交叉校验，不能决定权限范围**：
 * 本机连接以平台对端凭据为准，远程连接以信任账本中的配对登记为准（见 ADR-0001、ADR-0018）。
 */
export type ClientKind = "local_workbench" | "local_admin_cli" | "remote_session_client" | "remote_notifier_relay" | "unknown";

/**
 * 远程网关可授予的对端角色（安全敏感枚举：`Unknown` 绝不映射为任何权限范围）。
 *
 * 角色由本机 Owner 配对审批时登记在信任账本中，连接时以账本为准。
 */
export type RemotePeerRole = "client" | "notifier" | "unknown";

/**
 * 节点身份私钥保护级别（安全枚举：未知值一律收口至 `Unknown`）。
 */
export type KeyProtectionLevel = "hardware_non_exportable" | "os_protected_user_store" | "degraded_key_file" | "unknown";

/**
 * 宿主当前生效的最大日志级别枚举（严格脱敏摘要，严禁携带原始 `RUST_LOG` 任意文本）。
 */
export type HostLogLevel = "off" | "error" | "warn" | "info" | "debug" | "trace" | "unknown";

/**
 * 远程网关 TLS 证书供应模式（安全兜底枚举：未知值一律收口至 `Unknown`）。
 */
export type RemoteTlsProvisioningModeWire = "self_signed_spki_pinned" | "custom_certificate" | "unknown";

/**
 * 2A 短期配对窗口在线提交的待审请求状态（安全兜底枚举：未知值一律收口至 `Unknown`）。
 */
export type PairingRequestStatusWire = "pending" | "approved" | "rejected" | "expired" | "unknown";

/**
 * `CursorStream` 在待发缓冲出现积压时对同一 `anchor_seq` 条目的跨交错帧合并语义。
 */
export type DeltaMergeMode = "append" | "replace" | "unknown";

/**
 * 面向 `RemoteNotifier` 外层暴露的推送投递紧急度提示（无需提醒时直接静默抑制不下发帧）。
 */
export type AttentionUrgency = "alert" | "silent" | "unknown";

/**
 * 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
 */
export type ContractErrorCategory = "protocol_incompatible" | "unauthorized" | "invalid_request" | "capability_unsupported" | "internal_unavailable" | "receipt_unavailable" | "harness_auth_required" | "harness_tos_restricted" | "harness_quota_exhausted" | "unknown";

/**
 * 协议中立的 Harness 下行驱动运行轨道分类。
 */
export type DriverTrackWire = "auto" | "standard_acp" | "native" | "unknown";

/**
 * Harness 声明式按需集成来源分类（未知未来值安全收口至 `Unknown`）。
 */
export type HarnessIntegrationSource = "builtin_plugin" | "declarative_acp" | "unknown";

/**
 * 协议中立的单个受控权限模式能力描述符（由驱动权威上报，禁止前端硬编码 CLI 权限标志）。
 */
export type HarnessPermissionModeWire = {
/**
 * 权限模式稳定标识（如 `read-only`、`workspace-write`、`danger-full-access`）。
 */
id: string,
/**
 * 面向界面展示的简明模式名称。
 */
label: string,
/**
 * 可选模式说明文本。
 */
description?: string | null,
/**
 * 是否属于免确认/高危放行权限模式（界面据此高亮警示）。
 */
dangerous: boolean, };

/**
 * 协议中立的 Harness 与会话高阶能力声明清单。
 */
export type HarnessCapabilities = {
/**
 * 当前或目标会话实际使用的驱动协议轨道。
 */
driverTrack: DriverTrackWire,
/**
 * 是否支持在提问时显式传递推理强度档位 `effort`。
 */
supportsEffort: boolean,
/**
 * 声明支持的 `effort` 取值清单。
 */
supportedEfforts: Array<string>,
/**
 * 是否支持在活跃回合执行中注入 `session_steer` 插话纠偏。
 */
supportsSteer: boolean,
/**
 * 是否支持从既有原生线程派生独立子分支会话 `session_fork`。
 */
supportsFork: boolean,
/**
 * 是否支持回退到指定历史轮次 `session_revert`。
 */
supportsRevert: boolean,
/**
 * 是否支持内联原生代码审查 `session_review`。
 */
supportsReview: boolean,
/**
 * 是否支持原生结构化文件变更 `FileDiff` 增量。
 */
supportsStructuredDiff: boolean,
/**
 * 是否支持 Token 与 Prompt Cache 遥测 `TurnUsage` 增量。
 */
supportsUsageTelemetry: boolean,
/**
 * 当前驱动声明支持的候选模型名称清单（向后兼容旧版样本默认空列表）。
 */
models: Array<string>,
/**
 * 当前驱动建议的默认模型标识（向后兼容旧版样本默认为 `None`）。
 */
defaultModel?: string | null,
/**
 * 当前驱动权威上报的候选权限模式列表（空列表表示该驱动不支持运行时切换权限模式）。
 */
permissionModes: Array<HarnessPermissionModeWire>,
/**
 * 当前驱动建议的默认权限模式标识（向后兼容旧版样本默认为 `None`）。
 */
defaultPermissionMode?: string | null,
/**
 * 是否支持运行时结构化交互审批（如工具执行放行或拒绝）。
 */
supportsInteractiveApproval: boolean,
/**
 * 是否支持下行发起反向结构化表单或网页授权询问（`elicitation` / 提问卡）。
 */
supportsElicitation: boolean,
/**
 * 是否支持跨卸载或重启后复用原生会话恢复执行（`resume` / `load`）。
 */
supportsNativeResume: boolean,
/**
 * 是否支持同工作区外部原生会话目录只读列举。
 */
supportsExternalSessions: boolean,
/**
 * 是否支持外部原生会话时间线只读预览。
 */
supportsExternalPreview: boolean,
/**
 * 是否支持向驱动下发视觉图像附件载荷。
 */
supportsImageAttachments: boolean,
/**
 * 当前驱动声明的可扩展会话或轮次选项描述列表（不含一等核心维度，向后兼容默认空列表）。
 */
optionDescriptors: Array<SessionOptionDescriptorWire>, };

/**
 * 声明式扩展选项的作用域分类（前向兼容开放枚举）。
 */
export type SessionOptionScopeWire = "session" | "turn" | "unknown";

/**
 * 声明式扩展选项的单个枚举候选项描述。
 */
export type SessionOptionChoiceWire = {
/**
 * 选项取值标识。
 */
value: string,
/**
 * 面向界面的显示名称。
 */
label: string,
/**
 * 可选详细说明。
 */
description?: string | null, };

/**
 * 驱动声明的受控可扩展会话或轮次选项描述元数据。
 */
export type SessionOptionDescriptorWire = {
/**
 * 选项稳定键名（禁止与核心一等保留键冲突）。
 */
key: string,
/**
 * 面向界面的可读名称。
 */
label: string,
/**
 * 该选项生效作用域（`session` 或 `turn`）。
 */
scope: SessionOptionScopeWire,
/**
 * 可选补充说明文本。
 */
description?: string | null,
/**
 * 允许的候选项列表；空列表表示接受受控非空自由文本。
 */
choices: Array<SessionOptionChoiceWire>,
/**
 * 驱动声明的默认值（创建入参相等时控制面归一省略，保持零隐式覆写）。
 */
defaultValue?: string | null, };

/**
 * 宿主下发 `Goodbye` 主动断开连接时的闭合原因枚举。
 */
export type DisconnectReason = "host_shutdown" | "device_revoked" | "repairing_invalidated" | "protocol_incompatible" | "unauthorized" | "heartbeat_timeout" | "unknown";

/**
 * 宿主下发 `SubscriptionClosed` 关闭单个响应订阅时的原因枚举。
 */
export type SubscriptionCloseReason = "unsubscribed" | "session_deleted" | "lagged" | "stream_ended" | "unknown";

/**
 * `Watch` 状态快照流订阅主题枚举。
 */
export type WatchTopic = "host_status" | "paired_devices" | "sessions_summary" | "attention_digest" | "unknown";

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
 * 远程连接随首帧提交的设备签名断言（原样交由宿主信任闸门核验；`Debug` 强制脱敏）。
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
 */
export type TimelineEventStamp = { generation: TimelineGenerationToken, eventSeq: number, anchorSeq: number, };

/**
 * 会话时间线条目原子类型枚举（跨桌面工作台与外部移动端共享的单一真源）。
 */
export type TimelineItemKind = "user_prompt" | "assistant_message" | "reasoning_block" | "tool_call" | "subagent_delegation" | "approval_card" | "file_diff" | "turn_usage" | "plan_checklist" | "elicitation_card" | "diagnostic_notice" | "unknown";

/**
 * 用户提示词生命周期状态（非安全敏感前向兼容枚举）。
 */
export type UserPromptStatus = "cancelled_queued" | "unknown";

/**
 * 权限审批卡片时间线条目的生命周期状态。
 */
export type ApprovalCardStatus = "pending" | "approved" | "cancelled" | "unknown";

/**
 * 严格权限审批候选项的线格式描述（保留 ACP 原始 `optionId` 词法与完整原始 JSON）。
 */
export type PermissionOptionWire = {
/**
 * 用于展示与匹配用的规范选项标识（若原始 `optionId` 为 JSON 字符串则取解析后原串，否则取 `option_id_raw_json` 原始字面量）。
 */
optionId: string,
/**
 * ACP 原始 `optionId` 字段的精确 JSON 字面量文本（如 `"\"allow_once\""` 或 `"42"`）。
 */
optionIdRawJson: string,
/**
 * 可选展示标签。
 */
label: string | null,
/**
 * 可选选项类型（如 `"allow_once"`、`"reject_once"` 等）。
 */
kind: string | null,
/**
 * 原始 ACP `PermissionOption` 对象的完整 JSON 文本。
 */
rawJson: string, };

/**
 * 随 [`crate::TimelineDelta`] 承载的结构化严格权限审批卡片载荷。
 */
export type ApprovalCardPayload = {
/**
 * 权限审批唯一标识。
 */
approvalId: string,
/**
 * 关联工具调用标识。
 */
toolCallId: string,
/**
 * 脱敏工具名称或操作摘要（严禁含未脱敏敏感正文）。
 */
toolName: string,
/**
 * 当前审批状态。
 */
status: ApprovalCardStatus,
/**
 * 若已批准，记录所选定的规范 `optionId`。
 */
selectedOptionId: string | null,
/**
 * 完整保留词法的候选选项列表。
 */
options: Array<PermissionOptionWire>,
/**
 * 可选归属子 Agent 会话标识（根主会话发起时为 `None`，兼容旧版省略）。
 */
subagentSessionId?: string | null, };

/**
 * 单向只读任务规划清单条目执行状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
 */
export type PlanChecklistItemStatus = "pending" | "in_progress" | "completed" | "unknown";

/**
 * 单向只读任务规划清单单条目（自定义 `Debug` 隐匿条目正文 `text`）。
 */
export type PlanChecklistItem = {
/**
 * 稳定条目唯一标识。
 */
id: string,
/**
 * 条目展示文案。
 */
text: string,
/**
 * 当前执行状态。
 */
status: PlanChecklistItemStatus, };

/**
 * 随时间线承载的单向只读任务规划清单载荷（自定义 `Debug` 隐匿 `title`，元素自身已脱敏）。
 */
export type PlanChecklistPayload = {
/**
 * 可选清单标题（如“本轮执行任务清单”）。
 */
title?: string | null,
/**
 * 按执行顺序排列的清单条目列表。
 */
items: Array<PlanChecklistItem>, };

/**
 * 结构化提问模式（非安全敏感开放枚举，保留 `Unknown` 兜底；缺省兼容旧版为 `Form`）。
 */
export type ElicitationMode = "form" | "url" | "unknown";

/**
 * 外部受控网页授权确认卡脱敏展示元数据（物理不含完整 URL、查询参数与片段）。
 *
 * 自定义 `Debug` 隐匿 `message` 文案。
 */
export type ElicitationUrlAuthWire = {
/**
 * 已校验协议（仅 `"https"` 或 `"http"`）。
 */
scheme: string,
/**
 * 脱敏源站（如 `"https://auth.example.com"`）。
 */
displayOrigin: string,
/**
 * 高区分度目标主机（含非默认端口，供防钓鱼核对）。
 */
displayHost: string,
/**
 * 截断脱敏路径（不含 `?query` 与 `#fragment`）。
 */
displayPath: string,
/**
 * 原链接是否携带敏感查询参数（提示仅本机打开时传递）。
 */
hasQueryParams: boolean,
/**
 * 对端附带的可选提示说明。
 */
message?: string | null,
/**
 * 本机是否已至少一次触发打开系统浏览器。
 */
browserOpened: boolean, };

/**
 * 多子题结构化提问卡生命周期状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
 */
export type ElicitationCardStatus = "pending" | "submitted" | "cancelled" | "unknown";

/**
 * 结构化提问单个候选选项（自定义 `Debug` 隐匿 `label` 与 `description`）。
 */
export type ElicitationOptionWire = {
/**
 * 选项稳定标识。
 */
id: string,
/**
 * 选项主标题文案。
 */
label: string,
/**
 * 可选补充说明文案。
 */
description?: string | null,
/**
 * 是否为推荐默认选项。
 */
recommended: boolean, };

/**
 * 结构化提问卡片内的单个子问题定义（自定义 `Debug` 隐匿 `short_stem` 与 `prompt`）。
 */
export type ElicitationQuestionWire = {
/**
 * 子题稳定标识。
 */
id: string,
/**
 * 可选短题干摘要（供横向分页条或折叠回显使用）。
 */
shortStem?: string | null,
/**
 * 完整问题描述文本。
 */
prompt: string,
/**
 * 是否允许多选。
 */
multiSelect: boolean,
/**
 * 候选选项列表。
 */
options: Array<ElicitationOptionWire>, };

/**
 * 针对单个子问题提交的选中项标识集合。
 */
export type ElicitationQuestionAnswerWire = {
/**
 * 目标子问题标识。
 */
questionId: string,
/**
 * 所选选项标识列表（单选时最多 1 项）。
 */
selectedOptionIds: Array<string>, };

/**
 * 提问卡提交后冻结回显的回答快照（自定义 `Debug` 隐匿用户补充说明 `custom_note`）。
 */
export type ElicitationAnswerSnapshot = {
/**
 * 按子题组织的选中项列表。
 */
answers: Array<ElicitationQuestionAnswerWire>,
/**
 * 可选卡片级用户自由文本补充说明。
 */
customNote?: string | null, };

/**
 * 随时间线承载的多子题结构化提问卡载荷（自定义 `Debug` 隐匿题干、选项文本与自由文本回答）。
 */
export type ElicitationCardPayload = {
/**
 * 提问卡唯一标识。
 */
elicitationId: string,
/**
 * 提问模式（省略时向后兼容为 `Form`）。
 */
mode: ElicitationMode,
/**
 * 当前提问卡状态。
 */
status: ElicitationCardStatus,
/**
 * 1..N 个子问题列表（`Url` 模式下为空）。
 */
questions: Array<ElicitationQuestionWire>,
/**
 * 卡片级受控自定义补充文本开关。
 */
allowCustomInput: boolean,
/**
 * 可选归属子 Agent 会话标识（根主会话发起时为 `None`）。
 */
subagentSessionId?: string | null,
/**
 * 提交后冻结回显的回答快照（未提交或跳过时为 `None`）。
 */
submittedAnswer?: ElicitationAnswerSnapshot | null,
/**
 * 可选外部受控网页授权展示元数据（仅 `mode == Url` 时携带，不含完整 URL 查询参数）。
 */
urlAuth?: ElicitationUrlAuthWire | null, };

/**
 * 只读诊断提示卡语义分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
 */
export type DiagnosticNoticeKind = "unsupported_reverse_request" | "blocked_external_url_auth" | "unknown";

/**
 * 时间线只读诊断提示卡载荷（自定义 `Debug` 隐匿 `summary` 文本）。
 */
export type DiagnosticNoticePayload = {
/**
 * 诊断提示稳定标识。
 */
noticeId: string,
/**
 * 诊断分类。
 */
kind: DiagnosticNoticeKind,
/**
 * 净化后的底层方法名（仅 `UnsupportedReverseRequest` 携带）。
 */
method?: string | null,
/**
 * 脱敏后的面向用户只读说明。
 */
summary: string,
/**
 * 可选归属子 Agent 会话标识。
 */
subagentSessionId?: string | null, };

/**
 * 结构化文件变更类型（保留 `Unknown` 前向兼容兜底）。
 */
export type FileDiffChangeKind = "add" | "delete" | "update" | "unknown";

/**
 * 结构化文件变更 Diff 单文件条目（控制流只携带受限预览与只读 `diffBlobId` 指针）。
 *
 * 自定义 `Debug` 隐匿文件物理/相对路径与补丁预览正文，防止工作区文件与代码泄露至日志。
 */
export type FileDiffEntry = {
/**
 * 文件相对路径（回合级聚合条目时可为空串）。
 */
path: string,
/**
 * 文件变更类型。
 */
kind: FileDiffChangeKind,
/**
 * 若涉及文件重命名/搬移时的目标路径。
 */
movePath?: string | null,
/**
 * 完整原始 Unified Diff 字节长度。
 */
byteLen: number,
/**
 * 控制流内联预览（受单文件与单帧字节硬上限安全截断）。
 */
preview: string,
/**
 * 是否因超出内联预算而被截断（为 `true` 时可通过 `diffBlobId` 按需读取全文）。
 */
truncated: boolean,
/**
 * 关联的只读受管 Diff Blob 标识（`df-*` 前缀，经 `auriga-blob` / 远程 `/blobs` 鉴权读取）。
 */
diffBlobId?: string | null, };

/**
 * 回合或工具条目级结构化文件 Diff 载荷。
 */
export type FileDiffPayload = {
/**
 * 关联的原生条目标识（回合级聚合固定为 `"turn-diff"`）。
 */
itemId: string,
/**
 * 文件变更明细列表。
 */
files: Array<FileDiffEntry>,
/**
 * 本载荷对应的完整原始补丁总字节数。
 */
totalRawBytes: number, };

/**
 * 单轮或累计 Token 与缓存命中明细（契约层统一钳位为非负 `u64`）。
 */
export type TokenUsageBreakdownWire = {
/**
 * 总输入 Token 数。
 */
inputTokens: number,
/**
 * 命中 Prompt Cache 的输入 Token 数。
 */
cachedInputTokens: number,
/**
 * 写入 Prompt Cache 的输入 Token 数（协议省略时默认 `0`）。
 */
cacheWriteInputTokens: number,
/**
 * 输出 Token 数。
 */
outputTokens: number,
/**
 * 推理输出 Token 数。
 */
reasoningOutputTokens: number,
/**
 * 合计总 Token 数。
 */
totalTokens: number, };

/**
 * 单轮与会话累计 Token / Prompt Cache 遥测载荷。
 */
export type TurnUsagePayload = {
/**
 * 最近一轮采样用量。
 */
last: TokenUsageBreakdownWire,
/**
 * 当前原生线程累计用量。
 */
total: TokenUsageBreakdownWire,
/**
 * 模型上下文窗口总容量（可选）。
 */
modelContextWindow?: number | null, };

/**
 * 派生子 Agent 委派执行状态枚举（前向兼容兜底）。
 */
export type SubagentStatus = "running" | "completed" | "failed" | "cancelled" | "unknown";

/**
 * 展示快照轮次分页方向枚举（前向兼容兜底）。
 */
export type TurnPageDirectionWire = "backward_from_latest" | "forward_from_first" | "unknown";

/**
 * 随父步骤时间线增量及快照侧表承载的派生子 Agent 委派元数据载荷。
 */
export type SubagentDelegationPayload = {
/**
 * 本次委派唯一标识（同一可靠子身份的多次委派各自持有独立 `delegation_id`）。
 */
delegationId: string,
/**
 * 可靠非空的子 Agent 原生或宿主子会话标识。
 */
subagentSessionId: string,
/**
 * 直接父节点标识（根直属委派归一化为根逻辑 `session_id`）。
 */
parentSessionId: string,
/**
 * 可选关联父工具调用标识。
 */
parentToolCallId?: string | null,
/**
 * 委派展示标题或脱敏摘要。
 */
title: string,
/**
 * 当前委派执行状态。
 */
status: SubagentStatus, };

/**
 * 子 Agent 侧表（`session_subagents`）只读索引条目模型。
 */
export type SubagentIndexEntry = {
/**
 * 本次委派唯一标识。
 */
delegationId: string,
/**
 * 关联的可靠子会话标识。
 */
subagentSessionId: string,
/**
 * 直接父节点标识。
 */
parentSessionId: string,
/**
 * 父步骤时间线锚点序号（用于父步骤内展开定位）。
 */
parentAnchorSeq: number,
/**
 * 所属父会话轮次索引。
 */
parentTurnIndex: number,
/**
 * 可选关联父工具调用标识。
 */
parentToolCallId?: string | null,
/**
 * 委派展示标题或脱敏摘要。
 */
title: string,
/**
 * 当前委派状态。
 */
status: SubagentStatus,
/**
 * 本地展示快照库中是否已存在该子会话的正文历史记录。
 */
hasHistory: boolean, };

export type ReasoningSource = "text" | "summary" | "unknown";

/**
 * 只包含可公开展示的事实。禁止放入原始帧、授权参数或上下文。
 */
export type DisplayFacts = { reasoningSource?: ReasoningSource | null, blockIndex?: number | null, format?: string | null, callId?: string | null, category?: string | null, target?: string | null, status?: string | null, exitCode?: number | null, input?: string | null, output?: string | null, inputLoss?: HistoryFieldRef | null, outputLoss?: HistoryFieldRef | null, startedAtMs?: number | null, endedAtMs?: number | null, firstOutputAtMs?: number | null, sizeDecimal?: string | null, fingerprint?: string | null, model?: string | null, effort?: string | null, failureNames?: Array<string> | null, testCount?: number | null, files?: Array<string> | null, };

/**
 * 只接受允许展示的文本。对象路径和附件没有对应的选择器。
 */
export type HistoryField = "message" | "reasoning" | "tool_input" | "tool_output" | "diff_text";

export type HistoryStatus = "complete" | "available" | "source_missing" | "write_gap" | "truncated" | "compacted" | "read_failed" | "unknown";

/**
 * 固定边界内必须完整覆盖的轮次，两端均含。空作用域的两个端点均为 null。
 */
export type HistoryScopeRange = { subagentSessionId?: string | null, requiredFromTurn: number | null, requiredThroughTurn: number | null, };

export type HistoryFieldRef = { field: HistoryField, revision: string, status: HistoryStatus, rawBytes?: number | null, discardedBytes?: number | null, discardedFrom?: number | null, discardedThrough?: number | null, };

export type HistoryDetailParams = { sessionId: string, generation: TimelineGenerationToken, subagentSessionId?: string | null, itemKey: string, field: HistoryField, revision: string, offset: number, };

export type HistoryDetailResult = { dataBase64: string, status: HistoryStatus, nextOffset?: number | null, };

/**
 * 只读展示快照轮次分页返回的结构化历史条目模型。
 */
export type TimelineHistoryItem = { display?: DisplayFacts | null, details?: Array<HistoryFieldRef> | null,
/**
 * 统一事件定序戳。
 */
stamp: TimelineEventStamp,
/**
 * 所属轮次索引（主会话与各子会话各自独立计轮次）。
 */
turnIndex: number,
/**
 * 当前代际内稳定条目键。
 */
itemKey: string,
/**
 * 原子条目类型。
 */
kind: TimelineItemKind,
/**
 * 合并模式语义。
 */
mergeMode: DeltaMergeMode,
/**
 * 是否已完成输出定稿。
 */
isComplete: boolean,
/**
 * 合并后的文本内容。
 */
text: string,
/**
 * 可选归属子 Agent 会话标识（根主会话条目为 `None`）。
 */
subagentSessionId?: string | null,
/**
 * 可选委派卡片载荷（仅 `SubagentDelegation` 条目携带）。
 */
delegation?: SubagentDelegationPayload | null,
/**
 * 可选严格权限审批卡片载荷（仅 `ApprovalCard` 条目携带）。
 */
approvalCard?: ApprovalCardPayload | null,
/**
 * L1 冷态过程条目折叠时间戳（Unix 毫秒；未折叠或旧版样本为 `None`）。
 */
compactedAtMs?: number | null,
/**
 * 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；旧库历史记录无时间戳时为 `None`）。
 */
createdAtMs?: number | null,
/**
 * 外置或冷态折叠前的原始未压缩正文逻辑字节数（未触发或旧版样本为 `None`）。
 */
payloadRawBytes?: number | null,
/**
 * 可选结构化文件变更 Diff 载荷（仅 `FileDiff` 条目携带）。
 */
fileDiff?: FileDiffPayload | null,
/**
 * 可选 Token 与 Prompt Cache 遥测载荷（仅 `TurnUsage` 条目携带）。
 */
turnUsage?: TurnUsagePayload | null,
/**
 * 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略；未派发取消排队项为 `CancelledQueued`）。
 */
promptStatus?: UserPromptStatus | null,
/**
 * 可选单向只读任务规划清单载荷（仅 `PlanChecklist` 条目携带）。
 */
planChecklist?: PlanChecklistPayload | null,
/**
 * 可选多子题结构化提问卡载荷（仅 `ElicitationCard` 条目携带）。
 */
elicitationCard?: ElicitationCardPayload | null,
/**
 * 可选只读诊断提示卡载荷（仅 `DiagnosticNotice` 条目携带）。
 */
diagnosticNotice?: DiagnosticNoticePayload | null, };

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
 * `CursorStream` 下发的时间线增量载荷（承载文本增量或状态原位更新）。
 */
export type TimelineDelta = { display?: DisplayFacts | null,
/**
 * 当前代际内用于原位更新定位的稳定条目键。
 */
itemKey: string,
/**
 * 目标时间线条目原子类型。
 */
kind: TimelineItemKind,
/**
 * 所属对话轮次索引（从 0 开始）。
 */
turnIndex: number,
/**
 * 该条目是否已结束流式输出并定稿。
 */
isComplete: boolean,
/**
 * 可选文本增量片段。
 */
textDelta: string | null,
/**
 * 可选归属子 Agent 会话标识（根主会话条目省略为 `None`，兼容旧版）。
 */
subagentSessionId?: string | null,
/**
 * 可选派生子 Agent 委派元数据载荷（仅 `SubagentDelegation` 条目携带，兼容旧版省略）。
 */
delegation?: SubagentDelegationPayload | null,
/**
 * 可选严格权限审批卡片载荷（非审批卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
 */
approvalCard?: ApprovalCardPayload | null,
/**
 * 可选结构化文件变更 Diff 载荷（非 Diff 条目省略序列化）。
 */
fileDiff?: FileDiffPayload | null,
/**
 * 可选 Token 与 Prompt Cache 遥测载荷（非用量条目省略序列化）。
 */
turnUsage?: TurnUsagePayload | null,
/**
 * 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略序列化，兼容旧版缺失时默认为 `None`）。
 */
promptStatus?: UserPromptStatus | null,
/**
 * 可选单向只读任务规划清单载荷（非任务清单条目省略序列化，兼容旧版缺失时默认为 `None`）。
 */
planChecklist?: PlanChecklistPayload | null,
/**
 * 可选多子题结构化提问卡载荷（非提问卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
 */
elicitationCard?: ElicitationCardPayload | null,
/**
 * 可选只读诊断提示卡载荷（非诊断提示条目省略序列化，兼容旧版缺失时默认为 `None`）。
 */
diagnosticNotice?: DiagnosticNoticePayload | null,
/**
 * 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；兼容旧版缺失时默认为 `None`）。
 */
createdAtMs?: number | null, };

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
 * 目标 `pushTargetId` 作用域内的单调递增修订号（参与绑定 HPKE AAD，防重放与旧样本兼容默认 `0`）。
 */
revision: number,
/**
 * 外层投递紧急度提示（`Alert` 或 `Silent`）。
 */
urgency: AttentionUrgency,
/**
 * 经定长填充并绑定 AAD 的 RFC 9180 HPKE 密文（Base64URL 编码，严禁含会话敏感正文）。
 */
ciphertext: string, };

/**
 * 端到端 HPKE 加密提醒信封解密后的内层结构化明文（供接收端 SDK 解码，严禁含提示词、参数、路径或正文）。
 */
export type AttentionDigestPlaintext = {
/**
 * 明文契约版本号（当前固定为 `1`）。
 */
schemaVersion: number,
/**
 * 当前活跃待决严格权限审批总计数。
 */
pendingApprovalCount: number,
/**
 * 当前存在异常中断终态的会话总计数。
 */
failedRunCount: number,
/**
 * 可选不透明待决审批短标识列表（超长裁剪后可能截断末尾，仅辅助客户端定位）。
 */
pendingApprovalIds?: Array<string>,
/**
 * 可选不透明关联会话短标识列表（超长裁剪后可能截断末尾，严禁含路径或标题正文）。
 */
sessionIds?: Array<string>,
/**
 * 摘要生成时的宿主 Unix 毫秒时间戳。
 */
generatedAtMs: number, };

/**
 * 无参指令统一使用的空载荷结构体（线上固定序列化为 `{}`）。
 */
export type EmptyCommandParams = Record<symbol, never>;

/**
 * `session_create` 指令参数（自定义 `Debug` 强制脱敏隐匿工作区路径与标题原文）。
 */
export type SessionCreateParams = {
/**
 * 目标工作区物理路径。
 */
workspacePath: string,
/**
 * 目标 Harness 配置标识。
 */
harnessId: string,
/**
 * 可选会话标题。
 */
title: string | null,
/**
 * 可选初始运行模型标识。
 */
model?: string | null,
/**
 * 可选初始会话执行权限模式标识。
 */
permissionMode?: string | null,
/**
 * 是否为该会话创建隔离的 Git Worktree 工作树。
 */
useWorktree?: boolean | null,
/**
 * 启用 Worktree 时的基准分支名称（省略时取当前分支）。
 */
baseBranch?: string | null,
/**
 * 启用 Worktree 时要新建的隔离分支名称。
 */
newBranch?: string | null,
/**
 * 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
 */
sessionOptions?: Record<string, string>, };

/**
 * `session_rename` 指令参数（自定义 `Debug` 强制脱敏隐匿标题原文）。
 */
export type SessionRenameParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 新展示标题（传入 `None` 或空白经控制面归一化后恢复默认展示名）。
 */
title: string | null, };

/**
 * `session_config_update` 更新会话运行期模型、权限模式或扩展会话选项参数（自定义 `Debug` 隐匿扩展选项值原文）。
 */
export type SessionConfigUpdateParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 可选目标模型标识（省略表示保持当前模型不变）。
 */
model?: string | null,
/**
 * 可选目标执行权限模式标识（省略表示保持当前模式不变）。
 */
permissionMode?: string | null,
/**
 * 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
 */
sessionOptions?: Record<string, string>, };

/**
 * `session_prompt` 指令参数（自定义 `Debug` 强制脱敏隐匿提示正文与扩展选项值原文）。
 */
export type SessionPromptParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 提示词正文。
 */
text: string,
/**
 * 经大载荷旁路预先上传的临时 Blob 标识列表。
 */
attachmentBlobIds: Array<string>,
/**
 * 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
 */
effort?: string | null,
/**
 * 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
 */
turnOptions?: Record<string, string>, };

/**
 * `session_steer` 活跃回合实时插话纠偏参数。
 *
 * 自定义 `Debug` 隐匿 `text` 正文，严禁写入日志或错误文本。
 */
export type SessionSteerParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 插话提示词正文。
 */
text: string,
/**
 * 经大载荷旁路预先上传的临时 Blob 标识列表。
 */
attachmentBlobIds: Array<string>, };

/**
 * `session_fork` 从现有原生线程派生独立新会话参数。
 */
export type SessionForkParams = {
/**
 * 源逻辑会话标识。
 */
sessionId: string,
/**
 * 是否为派生会话创建独立 Git Worktree 隔离目录。
 */
useWorktree?: boolean | null,
/**
 * 启用 Worktree 时的基准分支名称。
 */
baseBranch?: string | null,
/**
 * 启用 Worktree 时要新建的隔离分支名称。
 */
newBranch?: string | null, };

/**
 * `session_revert` 回退会话对话历史参数（仅回退对话历史，不修改本地工作区磁盘文件）。
 */
export type SessionRevertParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 目标回退保留边界轮次索引（保留 `< before_turn_index` 全部历史）。
 */
beforeTurnIndex: number, };

/**
 * `session_review` 内联原生代码审查目标定义。
 *
 * 自定义 `Debug` 隐匿自定义提示 `instructions`，防止敏感内容写入日志。
 */
export type ReviewTargetWire = { "type": "uncommittedChanges" } | { "type": "baseBranch",
/**
 * 基准分支名称。
 */
branch: string, } | { "type": "commit",
/**
 * 提交哈希。
 */
sha: string,
/**
 * 可选展示标题。
 */
title?: string | null, } | { "type": "custom",
/**
 * 审查提示指令。
 */
instructions: string, };

/**
 * `session_review` 启动原生内联代码审查回合参数。
 */
export type SessionReviewParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 代码审查目标。
 */
target: ReviewTargetWire, };

/**
 * `session_cancel` 指令参数。
 */
export type SessionCancelParams = {
/**
 * 目标会话标识。
 */
sessionId: string, };

/**
 * 客户端提交的权限审批裁决输入。
 */
export type PermissionDecisionInput = { "outcome": "selected",
/**
 * 选定的规范选项标识。
 */
optionId: string, } | { "outcome": "cancelled" };

/**
 * `approval_decide` 指令参数。
 */
export type ApprovalDecideParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 待决权限审批标识。
 */
approvalId: string,
/**
 * 提交的审批裁决。
 */
decision: PermissionDecisionInput, };

/**
 * `elicitation_respond` 安全裁决输入（闭合安全枚举：无 `#[serde(other)]`，未知变体失败关闭；自定义 `Debug` 隐匿 `custom_note`）。
 */
export type ElicitationDecisionInput = { "kind": "submit",
/**
 * 各子题的选中选项集合。
 */
answers: Array<ElicitationQuestionAnswerWire>,
/**
 * 可选卡片级自由文本补充说明。
 */
customNote?: string | null, } | { "kind": "url_auth_completed" } | { "kind": "cancelled" };

/**
 * `elicitation_respond` 指令参数（自定义 `Debug` 委托脱敏 `decision`）。
 */
export type ElicitationRespondParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 待决结构化提问卡标识。
 */
elicitationId: string,
/**
 * 提交的回答或跳过裁决。
 */
decision: ElicitationDecisionInput, };

/**
 * `elicitation_open_url` 指令参数（仅限本机 `LocalOwner` 触发拉起系统默认浏览器）。
 */
export type ElicitationOpenUrlParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 待决 `Url` 模式授权卡标识。
 */
elicitationId: string, };

/**
 * `blob_lease_release` 指令参数。
 */
export type BlobLeaseReleaseParams = {
/**
 * 待释放的临时 `Blob` 标识。
 */
blobId: string, };

/**
 * 工作区文件变更状态分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
 */
export type WorkspaceFileChangeKind = "added" | "modified" | "deleted" | "unknown";

/**
 * `workspace_files_list` 只读工作区文件清单查询参数（自定义 `Debug` 隐匿 `path_prefix`）。
 */
export type WorkspaceFilesListParams = {
/**
 * 目标会话标识（按会话归属工作区或 Worktree 查询）。
 */
sessionId: string,
/**
 * 是否仅返回存在工作区变更的文件。
 */
changedOnly: boolean,
/**
 * 可选工作区相对路径前缀过滤。
 */
pathPrefix?: string | null, };

/**
 * `workspace_read_file` 只读源码读取参数（自定义 `Debug` 隐匿相对路径 `path`）。
 */
export type WorkspaceReadFileParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 工作区相对路径。
 */
path: string,
/**
 * 是否同步返回 Git `HEAD` 基线内容以支撑 Split Diff 对比。
 */
includeBase: boolean, };

/**
 * `host_list_directories` 受控目录浏览查询参数（自定义 `Debug` 隐匿 `path`）。
 */
export type HostListDirectoriesParams = {
/**
 * 待浏览的宿主机目录绝对路径或 `~` 前缀路径（省略或为空时返回宿主默认起始目录）。
 */
path?: string | null, };

/**
 * `host_create_directory` 受控单层目录创建参数（自定义 `Debug` 隐匿 `parent_path` 与 `name`）。
 */
export type HostCreateDirectoryParams = {
/**
 * 目标已存在宿主机父目录绝对路径或 `~` 前缀路径。
 */
parentPath: string,
/**
 * 待创建的单层子目录名称（禁止包含路径分隔符或穿越段）。
 */
name: string, };

/**
 * `session_history_page` 只读历史分页查询参数（零进程拉起）。
 */
export type SessionHistoryPageParams = { continuation?: string | null, recoveryId?: string | null, recoveryAfterSeq?: number | null, targetSeq?: number | null, expandedScopes?: Array<string> | null,
/**
 * 目标根主会话标识。
 */
sessionId: string,
/**
 * 可选目标时间线代际（省略时取当前快照水位最新代际）。
 */
generation?: TimelineGenerationToken | null,
/**
 * 可选子会话作用域标识（省略查询根主会话；传 `Some("")` 或空白返回非法请求）。
 */
subagentSessionId?: string | null,
/**
 * 可选分页方向（主会话默认 `backward_from_latest`，子会话默认 `forward_from_first`）。
 */
direction?: TurnPageDirectionWire | null,
/**
 * 可选轮次游标起点。
 */
cursorTurn?: number | null,
/**
 * 可选单页轮次上限（服务端钳制 `1..=50`，默认 `10`）。
 */
turnsPerPage?: number | null, };

/**
 * `session_subagents_list` 只读子 Agent 侧表查询参数（零进程拉起）。
 */
export type SessionSubagentsListParams = {
/**
 * 目标根主会话标识。
 */
sessionId: string,
/**
 * 可选目标时间线代际（省略时取当前快照水位最新代际）。
 */
generation?: TimelineGenerationToken | null,
/**
 * 可选直接父节点标识（省略查根直属子级，传入 `subagentSessionId` 查下级嵌套子委派）。
 */
parentSessionId?: string | null, };

/**
 * `session_list` 会话列表查询参数（零进程拉起）。
 */
export type SessionListParams = {
/**
 * 是否包含已归档会话。
 */
includeArchived: boolean, };

/**
 * `session_archive` 会话归档状态切换参数（零进程拉起）。
 */
export type SessionArchiveParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 目标归档状态（`true` 归档隐藏，`false` 取消归档）。
 */
archived: boolean,
/**
 * 是否按用户意愿在归档时清理关联受管 Git Worktree（默认为 `false` 防误删）。
 */
cleanupWorktree?: boolean, };

/**
 * `session_delete_hard` 彻底硬删除会话参数。
 */
export type SessionDeleteHardParams = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 是否按用户意愿在硬删除时清理关联受管 Git Worktree（默认为 `false` 防误删）。
 */
cleanupWorktree?: boolean, };

/**
 * `external_sessions_list` 外部原生会话列举参数（零落库只读浏览）。
 */
export type ExternalSessionsListParams = {
/**
 * 目标工作区路径。
 */
workspacePath: string,
/**
 * 目标下行 Harness 配置标识。
 */
harnessId: string,
/**
 * 可选分页游标。
 */
cursor?: string | null, };

/**
 * `external_session_preview` 外部原生会话只读预览参数（零落库）。
 */
export type ExternalSessionPreviewParams = {
/**
 * 目标工作区路径。
 */
workspacePath: string,
/**
 * 目标下行 Harness 配置标识。
 */
harnessId: string,
/**
 * 原生会话标识。
 */
nativeSessionId: string, };

/**
 * `external_session_prompt` 外部原生会话自动登记与恢复/提示参数。
 * `external_session_prompt` 在外部原生会话中直接继续发送提示词或唤醒同步（首次操作自动登记，自定义 `Debug` 脱敏路径/正文与扩展选项）。
 */
export type ExternalSessionPromptParams = {
/**
 * 目标工作区路径。
 */
workspacePath: string,
/**
 * 目标下行 Harness 配置标识。
 */
harnessId: string,
/**
 * 原生会话标识。
 */
nativeSessionId: string,
/**
 * 可选首次自动登记标题。
 */
title?: string | null,
/**
 * 可选提示词正文（省略时仅自动登记并 `session/resume` 唤醒确认，存在时须非空白）。
 */
text?: string | null,
/**
 * 可选上行临时附件 `Blob` 标识列表（`text` 为 `None` 时必须为空）。
 */
attachmentBlobIds: Array<string>,
/**
 * 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
 */
effort?: string | null,
/**
 * 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
 */
turnOptions?: Record<string, string>, };

/**
 * `host_backup_create` 宿主在线一致性备份创建参数（仅本机管理/所有者授权可用）。
 */
export type HostBackupCreateParams = {
/**
 * 目标一致性备份封包输出路径。
 */
outputPath: string, };

/**
 * `device_approve` 配对或重配对设备审批参数（仅本机管理/所有者授权可用）。
 */
export type DeviceApproveParams = {
/**
 * 目标设备标识。
 */
deviceId: string,
/**
 * 授予的远程对端角色（`client` / `notifier`）。
 */
role: RemotePeerRole,
/**
 * 标准 Base64 编码的 P-256 SPKI DER 公钥。
 */
publicKeyB64: string, };

/**
 * `device_revoke` 撤销已配对设备参数（仅本机管理/所有者授权可用）。
 */
export type DeviceRevokeParams = {
/**
 * 待撤销的设备标识。
 */
deviceId: string, };

/**
 * `remote_enable` 热开启免配证书 Direct TLS 1.3 远程网关参数（仅本机管理/所有者授权可用）。
 */
export type RemoteEnableParams = {
/**
 * 可选监听地址（`HOST:PORT`，省略时默认使用 `127.0.0.1:0`）。
 */
listenAddr?: string | null,
/**
 * 可选自定义 PEM 证书链文件路径（须与 `tlsKeyPemPath` 成对提供）。
 */
tlsCertPemPath?: string | null,
/**
 * 可选自定义 PEM 私钥文件路径（须与 `tlsCertPemPath` 成对提供）。
 */
tlsKeyPemPath?: string | null, };

/**
 * `remote_pairing_code` 生成短期 2A 在线配对窗口参数（仅本机管理/所有者授权可用）。
 */
export type RemotePairingCodeParams = {
/**
 * 可选对外通告访问地址（如 `https://192.168.1.10:8443`；省略时按当前活跃网关地址派生）。
 */
advertiseUrl?: string | null,
/**
 * 可选窗口有效时长秒数（默认 `300` 秒，区间受控制面最小阈值至 `600` 秒约束）。
 */
ttlSeconds?: number | null, };

/**
 * `pairing_request_decide` 裁决在线提交待审配对请求参数（仅本机管理/所有者授权可用）。
 */
export type PairingRequestDecideParams = {
/**
 * 目标待审配对请求标识。
 */
requestId: string,
/**
 * `true` 批准写入持久化信任账本；`false` 拒绝。
 */
approve: boolean,
/**
 * 可选最小权限授予角色（省略时沿用待审请求原始申请角色，仅允许单向降级不得越权提级）。
 */
grantedRole?: RemotePeerRole | null, };

/**
 * `push_target_register` 移动客户端自助登记/覆盖 HPKE 推送公钥与委托中继参数（强制绑定连接自身 `deviceId`）。
 *
 * 自定义 `Debug` 强制脱敏 `hpke_public_key_b64`，严禁写入日志或错误文本。
 */
export type PushTargetRegisterParams = {
/**
 * 委托接收该客户端加密提醒的中继设备标识（须为已配对且未撤销的 `notifier`）。
 */
notifierDeviceId: string,
/**
 * 标准 Base64 编码的 65 字节未压缩 P-256 HPKE 通知公钥（`0x04 || X || Y`）。
 */
hpkePublicKeyB64: string, };

/**
 * `harness_config_update` 更新或按需新增本地 Harness 运行配置参数（仅本机管理/所有者授权可用；自定义 `Debug` 强制脱敏路径、显示名与启动参数）。
 */
export type HarnessConfigUpdateParams = {
/**
 * 目标 Harness 标识（如 `codex`、`pi`、`agy` 或自定义声明式 ACP 标识）。
 */
harnessId: string,
/**
 * 是否允许在该节点启用该 Harness。
 */
enabled: boolean,
/**
 * 可选自定义原生可执行文件路径（空字符串将被宿主归一化为 `None`）。
 */
customProgram?: string | null,
/**
 * 可选默认权限模式标识（空字符串将被宿主归一化为 `None`；非空时须属于目标驱动真实声明的 `permissionModes`）。
 */
defaultPermissionMode?: string | null,
/**
 * 可选声明式显示名称（省略时保留既有名称或回退标识）。
 */
displayName?: string | null,
/**
 * 可选声明式自定义启动参数列表（`Some(vec![])` 显式清空，`None` 保持既有值）。
 */
customArgs?: Array<string> | null,
/**
 * 可选集成来源分类声明。
 */
source?: HarnessIntegrationSource | null, };

/**
 * `harness_config_remove` 按需移除声明式 Harness 集成参数（自定义 `Debug` 强制脱敏目标标识）。
 */
export type HarnessConfigRemoveParams = {
/**
 * 待移除的目标 Harness 标识。
 */
harnessId: string, };

/**
 * `harness_reload_env` 重载本机登录环境并平滑换代受影响驱动参数（自定义 `Debug` 强制脱敏）。
 */
export type HarnessReloadEnvParams = {
/**
 * 可选目标 Harness 标识（省略时全量重载所有受影响活跃驱动）。
 */
harnessId?: string | null, };

/**
 * `storage_compact_cold` 显式无损 L1 冷态过程条目瘦身指令参数。
 */
export type StorageCompactColdParams = {
/**
 * 已归档会话的最小归档留存天数（省略或 `0` 表示立即折叠全部符合条件已归档会话）。
 */
archivedMinAgeDays?: number | null,
/**
 * 已完结子代理的最小完结留存天数（省略或 `0` 表示立即折叠全部已完结子代理过程条目）。
 */
subagentMinAgeDays?: number | null, };

/**
 * 存储软水位告警类型（纯提示，绝不触发自动淘汰；未知未来值安全收口至 `Unknown`）。
 */
export type StorageSoftWarningKind = "snapshot_exceeds_soft_limit" | "disk_low_space" | "unknown";

/**
 * 存储软水位纯提示性告警条目。
 */
export type StorageSoftWarning = {
/**
 * 告警分类。
 */
kind: StorageSoftWarningKind,
/**
 * 触发对比的配置阈值（字节）。
 */
thresholdBytes: number,
/**
 * 当前实际观测值（字节）。
 */
actualBytes: number,
/**
 * 面向用户展示的脱敏提示文案。
 */
message: string, };

/**
 * 已知外部 Harness 原生目录只读参考体积统计条目。
 */
export type NativeHarnessStorageRef = {
/**
 * 外部 Harness 标识（如 `"codex"`、`"pi"`）。
 */
harnessId: string,
/**
 * 本机可读展示路径（`RemoteClient` 远程视角强制脱敏为 `None`）。
 */
displayPath: string | null,
/**
 * 统计得到的目录字节占用总和。
 */
byteLen: number,
/**
 * 统计扫描到的文件总数。
 */
fileCount: number,
/**
 * 是否因触及深度或条目数安全上限而提前截断。
 */
truncated: boolean, };

/**
 * 首批强类型宿主管控与单会话指令联合（`action` 为判别字段，见 ADR-0008）。
 */
export type CommandPayload = { "action": "read_only_extension", "payload": ExtensionCommand } | { "action": "host_status", "payload": EmptyCommandParams } | { "action": "host_shutdown", "payload": EmptyCommandParams } | { "action": "host_doctor", "payload": EmptyCommandParams } | { "action": "session_create", "payload": SessionCreateParams } | { "action": "session_rename", "payload": SessionRenameParams } | { "action": "session_config_update", "payload": SessionConfigUpdateParams } | { "action": "session_prompt", "payload": SessionPromptParams } | { "action": "session_cancel", "payload": SessionCancelParams } | { "action": "approval_decide", "payload": ApprovalDecideParams } | { "action": "elicitation_respond", "payload": ElicitationRespondParams } | { "action": "elicitation_open_url", "payload": ElicitationOpenUrlParams } | { "action": "blob_lease_release", "payload": BlobLeaseReleaseParams } | { "action": "workspace_files_list", "payload": WorkspaceFilesListParams } | { "action": "workspace_read_file", "payload": WorkspaceReadFileParams } | { "action": "host_list_directories", "payload": HostListDirectoriesParams } | { "action": "host_create_directory", "payload": HostCreateDirectoryParams } | { "action": "session_history_page", "payload": SessionHistoryPageParams } | { "action": "history_detail", "payload": HistoryDetailParams } | { "action": "session_subagents_list", "payload": SessionSubagentsListParams } | { "action": "session_list", "payload": SessionListParams } | { "action": "session_archive", "payload": SessionArchiveParams } | { "action": "session_delete_hard", "payload": SessionDeleteHardParams } | { "action": "external_sessions_list", "payload": ExternalSessionsListParams } | { "action": "external_session_preview", "payload": ExternalSessionPreviewParams } | { "action": "external_session_prompt", "payload": ExternalSessionPromptParams } | { "action": "host_backup_create", "payload": HostBackupCreateParams } | { "action": "device_list", "payload": EmptyCommandParams } | { "action": "device_approve", "payload": DeviceApproveParams } | { "action": "device_revoke", "payload": DeviceRevokeParams } | { "action": "remote_status", "payload": EmptyCommandParams } | { "action": "remote_enable", "payload": RemoteEnableParams } | { "action": "remote_disable", "payload": EmptyCommandParams } | { "action": "remote_pairing_code", "payload": RemotePairingCodeParams } | { "action": "pairing_requests_list", "payload": EmptyCommandParams } | { "action": "pairing_request_decide", "payload": PairingRequestDecideParams } | { "action": "push_target_register", "payload": PushTargetRegisterParams } | { "action": "push_target_unregister", "payload": EmptyCommandParams } | { "action": "harness_config_list", "payload": EmptyCommandParams } | { "action": "harness_config_update", "payload": HarnessConfigUpdateParams } | { "action": "harness_config_remove", "payload": HarnessConfigRemoveParams } | { "action": "harness_reload_env", "payload": HarnessReloadEnvParams } | { "action": "storage_stats", "payload": EmptyCommandParams } | { "action": "storage_compact_cold", "payload": StorageCompactColdParams } | { "action": "session_steer", "payload": SessionSteerParams } | { "action": "session_fork", "payload": SessionForkParams } | { "action": "session_revert", "payload": SessionRevertParams } | { "action": "session_review", "payload": SessionReviewParams };

export type ExtensionKind = "turn_completed" | "turn_failed" | "approval_pending" | "unknown";

export type ExtensionOp = "status" | "enable" | "disable" | "grant" | "revoke" | "unknown";

export type ExtensionCommand = { nodeId: string, extensionId: string, operation: ExtensionOp, kind?: ExtensionKind | null, };

export type ExtensionStatus = { extensionId: string, version: string, subscriptions: Array<ExtensionKind>, enabled: boolean, grants: Array<ExtensionKind>, pending: number, received: number, failures: number, enqueueErrors: number, };

/**
 * 宿主实时概要状态快照（供 `host_status` 响应与 `WatchTopic::HostStatus` 共用）。
 */
export type HostStatusSnapshot = {
/**
 * 宿主权威节点标识。
 */
nodeId: string,
/**
 * 当前通信协议主版本号。
 */
protocolVersion: number,
/**
 * 当前宿主产品语义版本号。
 */
productVersion: string,
/**
 * 当前活跃主会话数量。
 */
activeSessions: number,
/**
 * 远程网关热插拔开启状态。
 */
remoteGatewayEnabled: boolean,
/**
 * 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
 */
identityFingerprint?: string | null,
/**
 * 节点身份私钥保护级别（缺省为 `Unknown`）。
 */
keyProtection: KeyProtectionLevel,
/**
 * 启动加载信任账本时检出的离线篡改或损坏记录数（未清除前持续上报）。
 */
trustTamperedCount: number,
/**
 * 当前远程网关实际监听地址（仅远程网关开启时提供，向后兼容旧版样本）。
 */
remoteListenAddr?: string | null,
/**
 * 当前活跃远程 TLS 叶证书 SPKI SHA-256 指纹（仅远程网关开启时提供，向后兼容旧版样本）。
 */
remoteTlsSpkiFingerprint?: string | null,
/**
 * 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
 */
effectiveLogLevel: HostLogLevel,
/**
 * 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
 */
logLevelElevated: boolean, };

/**
 * 简单受理型指令统一确认载荷。
 */
export type EmptyCommandAck = {
/**
 * 指令是否已被宿主受理。
 */
accepted: boolean, };

/**
 * 单个内置 Harness 的脱敏健康诊断明细。
 */
export type HarnessDoctorEntry = {
/**
 * Harness 标识（如 `codex`、`pi`、`agy`）。
 */
harnessId: string,
/**
 * 是否已在本地节点配置中启用。
 */
enabled: boolean,
/**
 * 是否探测到可用的原生可执行程序。
 */
binaryFound: boolean,
/**
 * 探测到的可执行路径（不含任意环境变量值或密钥）。
 */
binaryPath?: string | null,
/**
 * 可选 ACP 握手探针结果（未执行探针时为 `None`）。
 */
acpProbeOk?: boolean | null,
/**
 * 可选脱敏版本或对端 `agentInfo` 摘要。
 */
versionSummary?: string | null,
/**
 * 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
 */
capabilities: HarnessCapabilities, };

/**
 * 可按需集成的内置或目录 Harness 条目（自定义 `Debug` 强制脱敏显示名、默认参数与本地探测路径）。
 */
export type HarnessCatalogEntry = {
/**
 * 目录条目 Harness 稳定标识。
 */
harnessId: string,
/**
 * 面向界面展示的简明名称。
 */
displayName: string,
/**
 * 该目录项声明的协议轨道分类。
 */
driverTrack: DriverTrackWire,
/**
 * 推荐或默认的子命令启动参数列表。
 */
defaultArgs?: Array<string>,
/**
 * 自动探测到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
 */
detectedProgram?: string | null,
/**
 * 本机是否探测到该可执行程序已安装。
 */
installed: boolean,
/**
 * 当前是否已集成到本机受管清单。
 */
integrated: boolean, };

/**
 * 单个 Harness 的运行配置、探测路径与能力视图（对 `RemoteClient` 自动脱敏隐匿本地物理路径与 `customArgs`；自定义 `Debug` 强制脱敏）。
 */
export type HarnessRuntimeConfigItem = {
/**
 * Harness 标识。
 */
harnessId: string,
/**
 * 是否启用。
 */
enabled: boolean,
/**
 * 管理员显式配置的自定义原生可执行路径（对 `RemoteClient` 恒为 `None`）。
 */
customProgram?: string | null,
/**
 * 自动探测（环境变量注册表或 `PATH`）到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
 */
detectedProgram?: string | null,
/**
 * 管理员为该 Harness 显式配置的默认权限模式标识（未配置时为 `None`，新建会话回退 `capabilities.default_permission_mode`；非敏感策略字段，对 `RemoteClient` 只读可见）。
 */
defaultPermissionMode?: string | null,
/**
 * 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
 */
capabilities: HarnessCapabilities,
/**
 * 可选界面展示名称（向后兼容旧版样本）。
 */
displayName?: string | null,
/**
 * 自定义启动参数列表（对 `RemoteClient` 恒为空；向后兼容旧版样本）。
 */
customArgs?: Array<string>,
/**
 * 可选集成来源分类（向后兼容旧版样本）。
 */
source?: HarnessIntegrationSource | null,
/**
 * 是否允许通过 `harness_config_remove` 从已集成清单移除（缺省为 `false` 并在序列化时省略）。
 */
removable?: boolean, };

/**
 * `harness_config_list` 查询响应载荷。
 */
export type HarnessConfigListResult = {
/**
 * 本机节点受管 Harness 运行配置与能力视图列表。
 */
harnesses: Array<HarnessRuntimeConfigItem>,
/**
 * 可按需添加到本机受管清单的内置或推荐驱动目录（向后兼容旧版样本，为空时省略）。
 */
availableCatalog?: Array<HarnessCatalogEntry>, };

/**
 * `harness_config_remove` 按需移除结果载荷（自定义 `Debug` 强制脱敏目标标识）。
 */
export type HarnessConfigRemoveResult = {
/**
 * 请求移除的目标 Harness 标识。
 */
harnessId: string,
/**
 * 本次是否实际从受管集成清单移除该条目。
 */
removed: boolean, };

/**
 * `harness_reload_env` 重载本机登录环境响应载荷（自定义 `Debug` 强制脱敏驱动列表与环境变量）。
 */
export type HarnessReloadEnvResult = {
/**
 * 重载后的登录环境快照单调修订号。
 */
envRevision: number,
/**
 * 本次生效检索 `PATH` 条目数量（不含任何环境变量原文）。
 */
pathEntriesCount: number,
/**
 * 本次受影响并触发平滑换代的 Harness 标识列表。
 */
reloadedHarnessIds: Array<string>,
/**
 * 环境重载完成时的 Unix 毫秒时间戳。
 */
reloadedAtMs: number, };

/**
 * `host_doctor` 返回的脱敏环境诊断概要。
 */
export type HostDoctorSummary = {
/**
 * 操作系统名称。
 */
os: string,
/**
 * 处理器架构。
 */
arch: string,
/**
 * 宿主应用数据目录与独占锁检查是否就绪。
 */
dataDirOk: boolean,
/**
 * 生效检索 `PATH` 条目数量（不含任何环境变量值）。
 */
pathEntriesCount: number,
/**
 * 操作系统密钥环/安全硬件是否可用。
 */
keyringAvailable: boolean,
/**
 * 节点身份私钥保护级别（缺省为 `Unknown`）。
 */
keyProtection: KeyProtectionLevel,
/**
 * 当前节点密钥是否处于降级文件保护状态。
 */
keyDegraded: boolean,
/**
 * 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
 */
identityFingerprint?: string | null,
/**
 * 信任账本启动校验发现的篡改或无效签名记录计数。
 */
trustTamperedCount: number,
/**
 * 内置 Harness（`codex`/`pi`/`agy`）的脱敏诊断与能力明细（向后兼容旧版样本）。
 */
harnesses: Array<HarnessDoctorEntry>,
/**
 * 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
 */
effectiveLogLevel: HostLogLevel,
/**
 * 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
 */
logLevelElevated: boolean, };

/**
 * `device_list` 查询已配对设备列表响应载荷。
 */
export type DeviceListResult = {
/**
 * 已载入并完成验签（或运行期已批准）的设备摘要列表。
 */
devices: Array<PairedDeviceSummary>,
/**
 * 启动加载信任账本时检出的篡改或无效签名记录计数。
 */
tamperedRecordCount: number, };

/**
 * `device_revoke` 设备撤销操作响应载荷。
 */
export type DeviceRevokeResult = {
/**
 * 目标设备标识。
 */
deviceId: string,
/**
 * 本次调用是否实际撤销了一台此前未撤销的设备。
 */
revoked: boolean,
/**
 * 撤销生效后的新认证代际（仅当 `revoked == true` 时提供）。
 */
authGeneration?: number | null, };

/**
 * `remote_status` / `remote_enable` / `remote_disable` 共用的远程网关运行状态结果载荷。
 */
export type RemoteGatewayStatusResult = {
/**
 * 远程网关是否处于开启监听状态。
 */
enabled: boolean,
/**
 * 当前监听地址（关闭时为 `None`）。
 */
listenAddr?: string | null,
/**
 * 当前 TLS 证书供应模式（关闭时为 `None`）。
 */
tlsMode?: RemoteTlsProvisioningModeWire | null,
/**
 * 当前活跃 TLS 叶证书 SPKI SHA-256 64 位十六进制指纹（关闭时为 `None`）。
 */
tlsSpkiFingerprint?: string | null,
/**
 * 当前活跃远程传输连接数。
 */
activeRemoteConnections: number,
/**
 * 当前未过期的短期配对窗口数。
 */
activePairingWindows: number, };

/**
 * `remote_pairing_code` 返回的短期 2A 在线配对码结果（`Debug` 强制脱敏隐匿配对码与令牌原文）。
 */
export type RemotePairingCodeResult = {
/**
 * 完整 `auriga-pair:v1:...` 配对码字符串（严禁写入日志或调试文本）。
 */
pairingCode: string,
/**
 * 短期高熵配对令牌原文（严禁写入日志或调试文本）。
 */
pairingToken: string,
/**
 * 对外通告的 HTTPS 访问地址。
 */
advertiseUrl: string,
/**
 * 宿主权威节点标识。
 */
nodeId: string,
/**
 * 绑定当前活跃 TLS 证书的 SPKI SHA-256 指纹。
 */
tlsSpkiFingerprint: string,
/**
 * 配对窗口到期 Unix 毫秒时间戳。
 */
expiresAtMs: number, };

/**
 * 在线待审配对请求摘要条目（严禁携带任何 `pollToken` 或 `pairingToken`）。
 */
export type PendingPairingRequestSummary = {
/**
 * 待审请求唯一标识。
 */
requestId: string,
/**
 * 申请配对的设备标识。
 */
deviceId: string,
/**
 * 申请授予的远程角色。
 */
role: RemotePeerRole,
/**
 * 设备提交的 P-256 公钥 SHA-256 64 位小写十六进制指纹。
 */
publicKeyFingerprint: string,
/**
 * 当前审核状态。
 */
status: PairingRequestStatusWire,
/**
 * 提交请求时的 Unix 毫秒时间戳。
 */
createdAtMs: number,
/**
 * 请求过期 Unix 毫秒时间戳。
 */
expiresAtMs: number, };

/**
 * `pairing_requests_list` 查询待审配对请求列表响应载荷。
 */
export type PairingRequestsListResult = {
/**
 * 当前待审配对请求列表。
 */
requests: Array<PendingPairingRequestSummary>, };

/**
 * `pairing_request_decide` 审批待审配对请求响应载荷。
 */
export type PairingRequestDecidedResult = {
/**
 * 已裁决的请求标识。
 */
requestId: string,
/**
 * 裁决后的请求终态。
 */
status: PairingRequestStatusWire,
/**
 * 当批准生效时返回已落库的信任设备摘要。
 */
approvedDevice?: DeviceApprovedResult | null, };

/**
 * `push_target_register` 成功响应载荷。
 */
export type PushTargetRegisteredResult = {
/**
 * 宿主通过密码学安全随机源签发的随机不透明推送路由标识（`pt_<32 位十六进制>`）。
 */
pushTargetId: string,
/**
 * 绑定受理投递的中继设备标识。
 */
notifierDeviceId: string,
/**
 * 绑定写入完成时的 Unix 毫秒时间戳。
 */
updatedAtMs: number, };

/**
 * `push_target_unregister` 成功响应载荷。
 */
export type PushTargetUnregisteredResult = {
/**
 * 本次注销是否实际移除了先前存在的推送绑定。
 */
removed: boolean,
/**
 * 若实际移除了绑定，返回被注销的原 `pushTargetId`。
 */
pushTargetId?: string | null, };

/**
 * `storage_stats` 只读存储拆解账单响应载荷。
 */
export type StorageStatsResult = {
/**
 * `control.db` 主库文件字节数。
 */
controlDbBytes: number,
/**
 * `transcript.db` 主库文件字节数。
 */
transcriptDbBytes: number,
/**
 * `transcript.db-wal` 侧车文件字节数。
 */
transcriptWalBytes: number,
/**
 * SQLite 有效数据页字节总和。
 */
transcriptUsedBytes: number,
/**
 * SQLite Freelist 空闲页字节总和。
 */
transcriptFreelistBytes: number,
/**
 * SQLite Freelist 空闲页数量。
 */
transcriptFreelistPages: number,
/**
 * SQLite 总页数。
 */
transcriptPageCount: number,
/**
 * SQLite 单页大小（字节）。
 */
transcriptPageSize: number,
/**
 * 子代理时间线条目原始逻辑占用字节总和。
 */
subagentEventsBytes: number,
/**
 * 子代理时间线条目占全库时间线比例（万分比 `0..=10000`）。
 */
subagentShareBps: number,
/**
 * `blobs/` 四分类记录字节总和。
 */
blobsTotalBytes: number,
/**
 * 持久上行附件占用字节数。
 */
blobsAttachmentsBytes: number,
/**
 * 提取去重后的内联光栅图（`cm-*`）占用字节数。
 */
blobsInlineMediaBytes: number,
/**
 * 外置 Zstd 压缩正文（`tz-*`）占用字节数。
 */
blobsOffloadedTextBytes: number,
/**
 * 未认领转正的临时附件占用字节数。
 */
blobsEphemeralBytes: number,
/**
 * Auriga 托管总占用字节数。
 */
aurigaManagedTotalBytes: number,
/**
 * 数据目录所在磁盘卷当前可用剩余空间（字节；探测不可用时为 `None`）。
 */
diskAvailableBytes: number | null,
/**
 * 已知外部 Harness 原生目录只读参考统计列表。
 */
nativeHarnessDirs: Array<NativeHarnessStorageRef>,
/**
 * 当前触发的纯提示性软水位告警列表。
 */
softWarnings: Array<StorageSoftWarning>,
/**
 * 待冷态折叠的候选已归档会话数量。
 */
eligibleArchivedSessions: number,
/**
 * 待冷态折叠的候选已完结子代理作用域数量。
 */
eligibleSettledSubagents: number,
/**
 * 全库已完成 L1 冷态折叠的条目总数。
 */
alreadyCompactedItems: number,
/**
 * 当前是否开启后台自动冷态折叠。
 */
autoCompactEnabled: boolean, };

/**
 * `storage_compact_cold` L1 冷态无损瘦身响应载荷。
 */
export type StorageCompactColdResult = {
/**
 * 本轮被折叠的过程条目总数。
 */
compactedItems: number,
/**
 * 本轮发生折叠的根会话总数。
 */
compactedSessions: number,
/**
 * 本轮被折叠的独立子代理作用域数量。
 */
compactedSubagents: number,
/**
 * 逻辑文本折叠释放的字节差值累计。
 */
freedLogicalBytes: number,
/**
 * 全局引用归零并从磁盘删除的 `tz-*` 物理字节总和。
 */
freedBlobBytes: number,
/**
 * 全局引用归零并从磁盘删除的 `tz-*` 文件个数。
 */
freedBlobFiles: number,
/**
 * 因仍处于活跃脏状态而被安全跳过的根会话数量。
 */
skippedActiveSessions: number,
/**
 * 本轮有界增量真空回收释放的空闲页数。
 */
vacuumReclaimedPages: number, };

/**
 * `session_create` 成功响应载荷。
 */
export type SessionCreatedResult = {
/**
 * 宿主分配的新会话标识。
 */
sessionId: string,
/**
 * 会话初始时间线代际令牌。
 */
generation: TimelineGenerationToken, };

/**
 * 会话属性变更的确认，当前属性由订阅或查询提供。
 */
export type SessionMutationAck = {
/**
 * 本次变更的目标会话。
 */
sessionId: string, };

/**
 * `session_prompt` 成功响应载荷。
 */
export type SessionPromptAcceptedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 宿主关联的平台 `Run` 标识。
 */
runId: string, };

/**
 * `session_steer` 成功响应载荷。
 */
export type SessionSteeredResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 当前活跃平台 `Run` 标识。
 */
runId: string,
/**
 * 接受本次插话的原生回合标识。
 */
turnId: string, };

/**
 * `session_fork` 成功响应载荷。
 */
export type SessionForkedResult = {
/**
 * 源逻辑会话标识。
 */
sourceSessionId: string,
/**
 * 新建派生逻辑会话标识。
 */
forkedSessionId: string,
/**
 * 派生新会话初始时间线代际令牌。
 */
generation: TimelineGenerationToken, };

/**
 * `session_revert` 成功响应载荷。
 */
export type SessionRevertedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 回退后同步推进的新时间线代际令牌。
 */
generation: TimelineGenerationToken,
/**
 * 已回退保留边界轮次索引（`< reverted_to_turn_index` 均保留）。
 */
revertedToTurnIndex: number,
/**
 * 明确声明本地工作区磁盘文件保持原样未改动。
 */
filesystemUnchanged: boolean, };

/**
 * `session_review` 成功响应载荷。
 */
export type SessionReviewStartedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 为本次审查回合分配的平台 `Run` 标识。
 */
runId: string,
/**
 * 会话当前时间线代际令牌。
 */
generation: TimelineGenerationToken, };

/**
 * `approval_decide` 成功响应载荷。
 */
export type ApprovalDecidedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 已裁决的权限审批标识。
 */
approvalId: string,
/**
 * 裁决是否已被控制面唯一受理应用。
 */
applied: boolean, };

/**
 * `elicitation_respond` 成功响应载荷。
 */
export type ElicitationRespondedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 已裁决的结构化提问卡标识。
 */
elicitationId: string,
/**
 * 裁决生效后的卡片状态（`Submitted` 或 `Cancelled`）。
 */
status: ElicitationCardStatus, };

/**
 * `elicitation_open_url` 成功响应载荷。
 */
export type ElicitationOpenUrlResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 授权卡标识。
 */
elicitationId: string,
/**
 * 本次是否成功拉起系统默认浏览器。
 */
opened: boolean, };

/**
 * 工作区文件清单单文件条目（自定义 `Debug` 隐匿相对路径 `path`）。
 */
export type WorkspaceFileEntryWire = {
/**
 * 工作区相对路径。
 */
path: string,
/**
 * 可选 Git 变更状态（未变更文件为 `None`）。
 */
changeKind?: WorkspaceFileChangeKind | null,
/**
 * 可选新增行数统计。
 */
additions?: number | null,
/**
 * 可选删除行数统计。
 */
deletions?: number | null, };

/**
 * `workspace_files_list` 只读响应载荷（受控帧预算防超 `256 KiB`；自定义 `Debug` 仅打印条目计数与截断标记）。
 */
export type WorkspaceFilesListResult = {
/**
 * 是否成功取得变更清单。旧宿主缺省时保持未知。
 */
changesAvailable?: boolean,
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 当前帧内返回的文件条目列表（服务端优先完整保留变更文件）。
 */
files: Array<WorkspaceFileEntryWire>,
/**
 * 是否因单帧条目/字节预算限制而被截断。
 */
truncated: boolean,
/**
 * 可选过滤后的总文件数。
 */
totalCount?: number | null, };

/**
 * `workspace_read_file` 「内联 + Blob 自适应旁路」混合响应载荷（自定义 `Debug` 隐匿路径与源码正文）。
 *
 * 当 `content` 与可选 `base_content` 合计 UTF-8 字节 `<= WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`128 KiB`）时内联直返；
 * 当单文件在 `<= WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）合法范围内但总载荷超出内联上限时，内联字符串置 `None`
 * 并经 `content_blob_id` / `base_content_blob_id` 返回只读 Blob 标识，严守 `256 KiB` 控制帧硬上限。
 */
export type WorkspaceReadFileResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 工作区相对路径。
 */
path: string,
/**
 * 当前文件内容内联文本（总载荷 `<= 128 KiB` 时填充，走 Blob 旁路/二进制/超限时为 `None`）。
 */
content?: string | null,
/**
 * Git 基线文件内容内联文本（`include_base == true` 且总载荷 `<= 128 KiB` 时填充）。
 */
baseContent?: string | null,
/**
 * 当前文件内容只读 Blob 标识（总载荷 `> 128 KiB` 且 `<= 512 KiB` 时走旁路读取）。
 */
contentBlobId?: string | null,
/**
 * Git 基线内容只读 Blob 标识（走旁路读取且存在基线时填充）。
 */
baseContentBlobId?: string | null,
/**
 * 是否判定为二进制文件。
 */
isBinary: boolean,
/**
 * 是否超出单文件 `WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）上限。
 */
exceedsSizeLimit: boolean,
/**
 * 当前文件字节长度。
 */
byteLen: number,
/**
 * 可选 Git 基线文件字节长度。
 */
baseByteLen?: number | null, };

/**
 * `host_list_directories` 响应中的单条直接子目录信息（自定义 `Debug` 隐匿名称与路径）。
 */
export type HostDirectoryEntryWire = {
/**
 * 子目录显示名称。
 */
name: string,
/**
 * 子目录规范绝对路径。
 */
path: string,
/**
 * 该子目录根下是否存在 `.git` 标记（仅探测元数据，不读取任何文件内容）。
 */
isGitRepo: boolean, };

/**
 * `host_list_directories` 受控目录浏览响应载荷（自定义 `Debug` 仅统计数量与标记，隐匿全部路径）。
 */
export type HostListDirectoriesResult = {
/**
 * 当前所在宿主机目录规范绝对路径。
 */
currentPath: string,
/**
 * 可选上级父目录规范绝对路径（位于文件系统根目录时为 `None`）。
 */
parentPath: string | null,
/**
 * 宿主当前用户主目录规范绝对路径（无法解析时为 `None`）。
 */
homePath: string | null,
/**
 * 宿主可用根目录入口列表（Windows 为盘符根目录，Unix 为 `["/"]`）。
 */
roots: Array<string>,
/**
 * 当前目录下的直接子目录列表（绝不含普通文件）。
 */
entries: Array<HostDirectoryEntryWire>,
/**
 * 是否因条目或控制帧预算限制而截断。
 */
truncated: boolean, };

/**
 * `host_create_directory` 受控单层目录创建响应载荷（自定义 `Debug` 隐匿路径与名称原文）。
 */
export type HostCreateDirectoryResult = {
/**
 * 新建子目录的规范绝对路径。
 */
path: string,
/**
 * 新建子目录名称。
 */
name: string,
/**
 * 父目录规范绝对路径。
 */
parentPath: string, };

/**
 * `session_history_page` 只读历史分页查询响应载荷。
 */
export type SessionHistoryPageResult = { boundarySeq?: number | null, recoveryId?: string | null, requiredScopes?: Array<HistoryScopeRange> | null, firstTurn?: number | null, lastTurn?: number | null, firstTurnComplete?: boolean | null, lastTurnComplete?: boolean | null, nextContinuation?: string | null,
/**
 * 目标根主会话标识。
 */
sessionId: string,
/**
 * 实际命中的快照时间线代际（无快照时为 `None`）。
 */
generation?: TimelineGenerationToken | null,
/**
 * 所查询的子会话作用域标识（主会话查询为 `None`）。
 */
subagentSessionId?: string | null,
/**
 * 当前页内始终按时间正序排列的历史条目列表。
 */
items: Array<TimelineHistoryItem>,
/**
 * 下一页轮次游标（无更多页时为 `None`）。
 */
nextCursorTurn?: number | null,
/**
 * 当前查询快照代际中已确定落盘的最大 `eventSeq`（无已落盘记录时为 `0`）。
 */
persistedWatermarkSeq: number,
/**
 * 当前快照代际内是否发生过持久化写入缺口。
 */
hasWriteGap: boolean, };

/**
 * `session_subagents_list` 只读子 Agent 侧表查询响应载荷。
 */
export type SessionSubagentsListResult = {
/**
 * 目标根主会话标识。
 */
sessionId: string,
/**
 * 实际命中的快照时间线代际（无快照时为 `None`）。
 */
generation?: TimelineGenerationToken | null,
/**
 * 匹配父作用域的子 Agent 委派侧表索引条目（按 `parent_anchor_seq` 升序排列）。
 */
subagents: Array<SubagentIndexEntry>, };

/**
 * 活跃回合长时间静默无新输出时的软提示载荷（D8）。
 */
export type TurnIdleWarningPayload = {
/**
 * 当前已持续静默的无新输出秒数。
 */
idleSecs: number,
/**
 * 宿主首次进入静默提示状态的 Unix 毫秒时间戳。
 */
triggeredAtMs: number, };

/**
 * 会话列表摘要条目（用于 `WatchTopic::SessionsSummary`；自定义 `Debug` 强制脱敏隐匿工作区路径、Worktree 路径与标题原文）。
 */
export type SessionSummary = {
/**
 * 会话标识。
 */
sessionId: string,
/**
 * 关联工作区物理路径。
 */
workspacePath: string,
/**
 * 关联 Harness 配置标识。
 */
harnessId: string,
/**
 * 可选会话展示标题。
 */
title: string | null,
/**
 * 当前时间线代际。
 */
generation: TimelineGenerationToken,
/**
 * 是否存在活跃运行中 `Run`。
 */
isRunning: boolean,
/**
 * 待决权限审批数量。
 */
pendingApprovals: number,
/**
 * 当前共享排队待执行输入数量（兼容旧版缺失时默认为 `0`）。
 */
queuedInputs: number,
/**
 * 会话是否已归档（兼容旧版缺失时默认为 `false`）。
 */
archived: boolean,
/**
 * 该会话所绑定驱动的实际能力声明（向后兼容旧版样本）。
 */
capabilities: HarnessCapabilities,
/**
 * 当前会话实际生效的模型标识（向后兼容旧版样本默认为 `None`）。
 */
model?: string | null,
/**
 * 当前会话实际生效的权限模式标识（向后兼容旧版样本默认为 `None`）。
 */
permissionMode?: string | null,
/**
 * 当前会话关联的 Git 分支名（非 Git 仓库或未探测时为 `None`）。
 */
gitBranch?: string | null,
/**
 * 该会话是否运行在独立的受管 Git Worktree 隔离目录中。
 */
isWorktree: boolean,
/**
 * 受管 Git Worktree 隔离目录路径（向后兼容旧版样本默认为 `None`）。
 */
worktreePath?: string | null,
/**
 * 该会话关联的受管 Git Worktree 是否已被回收清理。
 */
worktreeCleaned: boolean,
/**
 * 活跃回合长时间静默无新输出时的软提示状态（收到任意新输出或回合终结时自动清除为 `None`，向后兼容旧版样本）。
 */
idleWarning?: TurnIdleWarningPayload | null,
/**
 * 当前会话已生效的扩展会话选项快照（向后兼容旧版样本默认空映射）。
 */
sessionOptions?: Record<string, string>, };

/**
 * `session_list` 会话列表查询响应载荷。
 */
export type SessionListResult = {
/**
 * 会话摘要列表。
 */
sessions: Array<SessionSummary>, };

/**
 * `session_archive` 会话归档状态切换响应载荷。
 */
export type SessionArchivedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 更新后的归档状态。
 */
archived: boolean, };

/**
 * `session_delete_hard` 彻底硬删除响应载荷。
 */
export type SessionDeletedResult = {
/**
 * 目标会话标识。
 */
sessionId: string,
/**
 * 本地会话记录与快照是否已删除。
 */
deleted: boolean,
/**
 * 是否尝试调用底层原生 `session/delete`。
 */
nativeDeleteAttempted: boolean,
/**
 * 底层原生 `session/delete` 是否成功（不支持或失败时为 `false`，不阻断本地清理）。
 */
nativeDeleteSucceeded: boolean, };

/**
 * 外部原生会话摘要条目（零落库只读列举）。
 */
export type ExternalNativeSessionSummary = {
/**
 * Harness 原生会话标识。
 */
nativeSessionId: string,
/**
 * 规范化工作区物理路径。
 */
workspacePath: string,
/**
 * Harness 配置标识。
 */
harnessId: string,
/**
 * 可选原生标题。
 */
title?: string | null,
/**
 * 可选最近更新时间字符串。
 */
updatedAt?: string | null,
/**
 * 若已登记到 Auriga 控制面则回填对应逻辑 `sessionId`。
 */
registeredSessionId?: string | null, };

/**
 * `external_sessions_list` 外部原生会话列表响应载荷。
 */
export type ExternalSessionsListResult = {
/**
 * 外部原生会话列表。
 */
sessions: Array<ExternalNativeSessionSummary>,
/**
 * 下一页分页游标（无更多页时为 `None`）。
 */
nextCursor?: string | null, };

/**
 * 外部原生会话只读预览条目模型。
 */
export type ExternalPreviewItem = {
/**
 * 原子时间线条目类型。
 */
kind: TimelineItemKind,
/**
 * 预览展示文本内容。
 */
text: string,
/**
 * 条目是否已完结。
 */
isComplete: boolean,
/**
 * 可选归属子 Agent 会话标识。
 */
subagentSessionId?: string | null, };

/**
 * `external_session_preview` 只读预览响应载荷。
 */
export type ExternalSessionPreviewResult = {
/**
 * 原生会话标识。
 */
nativeSessionId: string,
/**
 * 从原生 `session/load` 重放聚合的只读预览条目列表。
 */
items: Array<ExternalPreviewItem>,
/**
 * 是否因单条文本截断或单帧总字节/条数预算上限而截断预览内容。
 */
truncated: boolean, };

/**
 * `external_session_prompt` 自动登记与恢复/提示响应载荷。
 */
export type ExternalSessionPromptResult = {
/**
 * 绑定或复用的宿主逻辑会话标识。
 */
sessionId: string,
/**
 * 当前会话时间线代际。
 */
generation: TimelineGenerationToken,
/**
 * 若提交了提示词则返回关联的平台 `Run` 标识；仅恢复唤醒时为 `None`。
 */
runId?: string | null,
/**
 * 是否由本次调用首次自动登记入 `control.db`。
 */
newlyRegistered: boolean, };

/**
 * `host_backup_create` 一致性备份创建响应载荷。
 */
export type HostBackupCreatedResult = {
/**
 * 生成的备份封包输出路径。
 */
outputPath: string,
/**
 * 源节点权威标识。
 */
nodeId: string,
/**
 * 源节点身份密钥指纹。
 */
identityFingerprint: string,
/**
 * `control.db` 结构版本号。
 */
controlSchemaVersion: number,
/**
 * 一致性 `control.db` 负载 SHA-256 十六进制摘要。
 */
controlDbSha256: string,
/**
 * 生成的完整备份封包字节长度。
 */
byteLen: number, };

/**
 * 强类型指令成功结果联合（与 [`crate::CommandPayload`] 一一对应）。
 */
export type CommandResponse = { "action": "read_only_extension", "data": ExtensionStatus } | { "action": "host_status", "data": HostStatusSnapshot } | { "action": "host_shutdown", "data": EmptyCommandAck } | { "action": "host_doctor", "data": HostDoctorSummary } | { "action": "session_create", "data": SessionCreatedResult } | { "action": "session_rename", "data": SessionMutationAck } | { "action": "session_config_update", "data": SessionMutationAck } | { "action": "session_prompt", "data": SessionPromptAcceptedResult } | { "action": "session_cancel", "data": EmptyCommandAck } | { "action": "approval_decide", "data": ApprovalDecidedResult } | { "action": "elicitation_respond", "data": ElicitationRespondedResult } | { "action": "elicitation_open_url", "data": ElicitationOpenUrlResult } | { "action": "blob_lease_release", "data": EmptyCommandAck } | { "action": "workspace_files_list", "data": WorkspaceFilesListResult } | { "action": "workspace_read_file", "data": WorkspaceReadFileResult } | { "action": "host_list_directories", "data": HostListDirectoriesResult } | { "action": "host_create_directory", "data": HostCreateDirectoryResult } | { "action": "session_history_page", "data": SessionHistoryPageResult } | { "action": "history_detail", "data": HistoryDetailResult } | { "action": "session_subagents_list", "data": SessionSubagentsListResult } | { "action": "session_list", "data": SessionListResult } | { "action": "session_archive", "data": SessionArchivedResult } | { "action": "session_delete_hard", "data": SessionDeletedResult } | { "action": "external_sessions_list", "data": ExternalSessionsListResult } | { "action": "external_session_preview", "data": ExternalSessionPreviewResult } | { "action": "external_session_prompt", "data": ExternalSessionPromptResult } | { "action": "host_backup_create", "data": HostBackupCreatedResult } | { "action": "device_list", "data": DeviceListResult } | { "action": "device_approve", "data": DeviceApprovedResult } | { "action": "device_revoke", "data": DeviceRevokeResult } | { "action": "remote_status", "data": RemoteGatewayStatusResult } | { "action": "remote_enable", "data": RemoteGatewayStatusResult } | { "action": "remote_disable", "data": RemoteGatewayStatusResult } | { "action": "remote_pairing_code", "data": RemotePairingCodeResult } | { "action": "pairing_requests_list", "data": PairingRequestsListResult } | { "action": "pairing_request_decide", "data": PairingRequestDecidedResult } | { "action": "push_target_register", "data": PushTargetRegisteredResult } | { "action": "push_target_unregister", "data": PushTargetUnregisteredResult } | { "action": "harness_config_list", "data": HarnessConfigListResult } | { "action": "harness_config_update", "data": HarnessRuntimeConfigItem } | { "action": "harness_config_remove", "data": HarnessConfigRemoveResult } | { "action": "harness_reload_env", "data": HarnessReloadEnvResult } | { "action": "storage_stats", "data": StorageStatsResult } | { "action": "storage_compact_cold", "data": StorageCompactColdResult } | { "action": "session_steer", "data": SessionSteeredResult } | { "action": "session_fork", "data": SessionForkedResult } | { "action": "session_revert", "data": SessionRevertedResult } | { "action": "session_review", "data": SessionReviewStartedResult };

/**
 * 指令执行结果信封（成功返回强类型响应，失败返回公开错误分类与脱敏说明）。
 */
export type CommandOutcome = { "status": "ok",
/**
 * 强类型响应数据。
 */
response: CommandResponse, } | { "status": "err",
/**
 * 公开错误分类。
 */
category: ContractErrorCategory,
/**
 * 不含内部路径与敏感正文的公开错误描述。
 */
message: string, };

/**
 * 订阅 `CursorStream` 时提交的增量游标续接水位。
 */
export type StreamResumeCursor = {
/**
 * 客户端已持有的时间线代际（仅做相等比较）。
 */
generation: TimelineGenerationToken,
/**
 * 客户端已应用的最后事件序号。
 */
lastEventSeq: number, };

/**
 * `Subscribe` 帧订阅目标联合。
 */
export type SubscriptionTarget = { "kind": "watch",
/**
 * 目标订阅主题。
 */
topic: WatchTopic, } | { "kind": "cursor_stream",
/**
 * 目标流标识。
 */
streamId: string,
/**
 * 可选游标续接水位。
 */
resumeCursor: StreamResumeCursor | null, };

/**
 * 已配对设备摘要条目（用于 `WatchTopic::PairedDevices` 与 `device_list` / `device_approve` 响应）。
 */
export type PairedDeviceSummary = {
/**
 * 宿主分配的设备标识。
 */
deviceId: string,
/**
 * 配对审批时登记的远程角色。
 */
role: RemotePeerRole,
/**
 * 是否已被撤销。
 */
revoked: boolean,
/**
 * 当前认证代际。
 */
authGeneration: number,
/**
 * 设备 SPKI 公钥 64 位小写十六进制 SHA-256 指纹（可选，向后兼容旧版样本）。
 */
publicKeyFingerprint?: string | null,
/**
 * 脱敏状态：仅对 `Client` 角色指示是否已配置有效的 HPKE 推送绑定（不含公钥与 `pushTargetId`）。
 */
pushTargetConfigured?: boolean | null,
/**
 * 脱敏状态：仅对已配置推送绑定的 `Client` 角色显示其委托的中继设备标识。
 */
pushBindingNotifierId?: string | null,
/**
 * 脱敏状态：仅对 `Notifier` 角色统计当前委托给该中继的有效客户端推送目标数。
 */
boundPushTargetCount?: number | null, };

/**
 * 配对批准时实际授予的角色及认证代际。
 */
export type DeviceApprovedResult = {
/**
 * 已批准的设备标识。
 */
deviceId: string,
/**
 * 实际授予角色。
 */
role: RemotePeerRole,
/**
 * 本次批准产生的认证代际。
 */
authGeneration: number, };

/**
 * `WatchUpdate` 帧下发的强类型状态快照联合。
 */
export type WatchState = { "topic": "host_status", "snapshot": HostStatusSnapshot } | { "topic": "paired_devices", "snapshot": Array<PairedDeviceSummary> } | { "topic": "sessions_summary", "snapshot": Array<SessionSummary> } | { "topic": "attention_digest", "snapshot": Array<AttentionDigestEnvelope> };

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

/**
 * 客户端 → 宿主 统一上行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
 */
export type ClientFrame = { "type": "hello",
/**
 * 握手声明载荷。
 */
hello: HelloFrame,
/**
 * 远程连接提交的设备签名断言（本机连接传 `None`）。
 */
deviceAssertion: DeviceAssertion | null, } | { "type": "command",
/**
 * 客户端生成的幂等请求标识（同键异参返回 `InvalidRequest`）。
 */
requestId: string,
/**
 * 强类型指令载荷。
 */
command: CommandPayload, } | { "type": "subscribe",
/**
 * 连接内由客户端生成的唯一订阅标识。
 */
subscriptionId: string,
/**
 * 订阅目标与可选游标。
 */
target: SubscriptionTarget, } | { "type": "unsubscribe",
/**
 * 要关闭的订阅标识。
 */
subscriptionId: string, };

/**
 * 宿主 → 客户端 统一下行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
 */
export type ServerFrame = { "type": "welcome",
/**
 * 确认详情与授予权限范围。
 */
welcome: WelcomeFrame, } | { "type": "command_result",
/**
 * 关联请求的幂等标识。
 */
requestId: string,
/**
 * 强类型执行结果。
 */
outcome: CommandOutcome, } | { "type": "watch_update",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 主题内单调修订号。
 */
revision: number,
/**
 * 最新状态快照。
 */
state: WatchState, } | { "type": "stream_delta",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 增量帧载荷。
 */
frame: CursorStreamFrame<TimelineDelta>, } | { "type": "stream_reset",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 新的不透明时间线代际令牌。
 */
generation: TimelineGenerationToken, } | { "type": "stream_lagged",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 滞后水位通知。
 */
notice: StreamLaggedNotice, } | { "type": "subscription_rejected",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 公开错误分类。
 */
category: ContractErrorCategory,
/**
 * 不含内部路径与敏感正文的公开拒绝说明。
 */
message: string, } | { "type": "subscription_closed",
/**
 * 关联订阅标识。
 */
subscriptionId: string,
/**
 * 关闭原因。
 */
reason: SubscriptionCloseReason, } | { "type": "goodbye",
/**
 * 断连原因。
 */
reason: DisconnectReason, };
