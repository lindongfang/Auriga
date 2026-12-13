//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、首帧 `Hello` 版本握手、顶层统一判别联合帧（`ClientFrame` / `ServerFrame`）、
//! 强类型宿主管控与单会话指令、受跨语言安全整数上限约束的会话统一事件编号、枚举前向兼容兜底
//! （安全枚举未知值一律失败关闭），以及纯同步 `256 KiB` 硬上限长度前缀帧编解码器，
//! 不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

pub mod codec;

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use codec::{FrameCodecError, encode_frame_bytes, read_frame, write_frame};

/// 产品编译期语义版本号。
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 客户端—宿主共享通信协议主版本号（首帧 `Hello` 握手强校验）。
pub const PROTOCOL_VERSION: u32 = 1;

/// 跨语言（Rust `u64` ↔ JSON / JavaScript `Number.MAX_SAFE_INTEGER`）安全整数上限（`2^53 - 1`）。
///
/// 时间线事件序号（`eventSeq` / `anchorSeq`）在定序源头统一受此上限约束，确保导出到 TypeScript 的 `number`
/// 在标准 `JSON.parse` 下零精度丢失（按每秒 10 万事件计算仍可连续运行逾 2850 年）。
pub const MAX_SAFE_TIMELINE_SEQ: u64 = (1_u64 << 53) - 1;

/// 控制通道单条协议帧的最大字节硬上限（`256 KiB`，大体积附件一律改走 `Blob` 旁路，见 ADR-0011）。
pub const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;

/// 桌面端大体积二进制与长文本旁路只读协议 Scheme。
pub const BLOB_URI_SCHEME: &str = "auriga-blob";

/// 外部原生客户端大体积二进制与长文本旁路只读路径前缀（设备 JWS 请求头鉴权，支持 HTTP `Range`）。
pub const BLOB_HTTP_PREFIX: &str = "/api/access/v1/blobs";

/// 首帧 `Hello.features` / `Welcome.acceptedFeatures` 可选能力标识：定长 256B RFC 9180 HPKE 加密提醒摘要流。
pub const FEATURE_ATTENTION_DIGEST_HPKE_V1: &str = "attention_digest_hpke_v1";

/// 首帧 `Hello.features` / `Welcome.acceptedFeatures` 可选能力标识：移动客户端自助推送目标绑定指令。
pub const FEATURE_PUSH_TARGET_BINDING_V1: &str = "push_target_binding_v1";

/// 工作区源码只读查询（`workspace_read_file`）允许的单个文件最大逻辑字节上限（`512 KiB`）。
pub const WORKSPACE_READ_FILE_MAX_BYTES: u64 = 512 * 1024;

/// 工作区源码只读查询（`workspace_read_file`）内联直返的总 UTF-8 字节阈值（`128 KiB`，超出但未超 `512 KiB` 时走只读 `Blob` 旁路）。
pub const WORKSPACE_READ_FILE_INLINE_MAX_BYTES: usize = 128 * 1024;

/// 跨端共享通信层的三类核心原语类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PrimitiveKind {
    /// 带两级有界幂等请求标识的一元强类型请求/响应指令。
    Command,
    /// 最新状态快照监听流（晚订阅获最新完整快照，中间过期状态自动覆盖）。
    Watch,
    /// 带统一事件编号游标、跨交错帧索引合并与慢连接降级的有序增量流。
    CursorStream,
    /// 未知未来原语类别（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 共享通信连接在握手认证时被授予的权限范围（安全敏感枚举：`Unknown` 不持有任何权限）。
///
/// 本机进程内通道、本机 Owner 通道与免配证书远程 WSS 全部走同一个共享通信入口，
/// 差异仅体现在建立连接时经底层认证核验后绑定的权限范围。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AccessScope {
    /// 桌面工作台完整本机范围（进程内桌面通道，或经对端桌面程序核验通过的本机 Owner 通道）：
    /// 可执行完整对等会话协同及本机宿主管控（配对指纹批准、远程网关热开关、宿主配置、备份恢复、停机）。
    LocalOwner,
    /// 本机管理与应急范围（授予 `auri` CLI 等未通过桌面程序核验的本机同用户连接，见 ADR-0004）：
    /// 仅可执行宿主管控与应急治理（启停状态、配对审批、设备撤销、远程开关、备份恢复），不含会话读写、权限审批与控制权接管。
    LocalAdmin,
    /// 外部受信客户端范围（经 TLS SPKI 固定与应用层设备 JWS 身份核验的远程连接，含远程桌面工作台与移动端）：
    /// 可执行授权范围内的会话协同（浏览、免顶号串行队列输入、严格审批裁决）及常规状态查看。
    RemoteClient,
    /// 外部只读推送中继范围（经配对指纹审批的 `notifier` 连接）：
    /// 结构上无会话读令牌、禁止一切 `Command` 与 `CursorStream`，仅可订阅自身管辖范围的 HPKE 加密 `AttentionDigest`。
    RemoteNotifier,
    /// 未知权限范围：按安全失败关闭原则不具备任何读取、写入、管理或监听权限。
    #[serde(other)]
    Unknown,
}

impl AccessScope {
    /// 返回该范围是否属于已识别的已知权限范围（`Unknown` 恒返回 `false`）。
    #[must_use]
    pub const fn is_known(self) -> bool {
        !matches!(self, Self::Unknown)
    }
}

/// 首帧 `Hello` 握手中声明的接入客户端形态（安全敏感枚举：`Unknown` 在所有准入入口一律失败关闭）。
///
/// 该字段由对端自报，**只能用于交叉校验，不能决定权限范围**：
/// 本机连接以平台对端凭据为准，远程连接以信任账本中的配对登记为准（见 ADR-0001、ADR-0018）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// Tauri v2 跨平台本机桌面工作台（进程内或附着本机通道）。
    LocalWorkbench,
    /// 本机 `auri` 管理与应急命令行工具。
    LocalAdminCli,
    /// 远程会话协同客户端（涵盖远程连接模式下的桌面工作台与外部独立移动端 App）。
    RemoteSessionClient,
    /// 远程只读推送通知中继服务。
    RemoteNotifierRelay,
    /// 未知客户端形态（前向兼容反序列化兜底，但任何准入网关均失败关闭拒绝授权）。
    #[serde(other)]
    Unknown,
}

impl ClientKind {
    /// 返回该客户端形态是否属于已知的本机专属客户端形态（`Unknown` 返回 `false`）。
    #[must_use]
    pub const fn is_local_only(self) -> bool {
        matches!(self, Self::LocalWorkbench | Self::LocalAdminCli)
    }

    /// 返回该客户端形态是否属于已知的远程客户端形态（`Unknown` 与本机形态均返回 `false`）。
    #[must_use]
    pub const fn is_known_remote(self) -> bool {
        matches!(self, Self::RemoteSessionClient | Self::RemoteNotifierRelay)
    }
}

/// 远程网关可授予的对端角色（安全敏感枚举：`Unknown` 绝不映射为任何权限范围）。
///
/// 角色由本机 Owner 配对审批时登记在信任账本中，连接时以账本为准。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RemotePeerRole {
    /// 外部独立原生协同客户端（授予 [`AccessScope::RemoteClient`]）。
    Client,
    /// 外部只读推送中继服务（授予 [`AccessScope::RemoteNotifier`]）。
    Notifier,
    /// 未知远程角色（失败关闭兜底，不对应任何合法 `AccessScope`）。
    #[serde(other)]
    Unknown,
}

/// 节点身份私钥保护级别（安全枚举：未知值一律收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyProtectionLevel {
    /// 硬件安全芯片不可导出保护（Windows CNG TPM / macOS Secure Enclave）。
    HardwareNonExportable,
    /// 操作系统用户态密钥保护（Windows DPAPI / macOS 登录钥匙串 / Linux Secret Service）。
    OsProtectedUserStore,
    /// 显式降级或测试隔离的严格 `0600` 本地密钥文件。
    DegradedKeyFile,
    /// 未知或缺失时的前向兼容兜底分支。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 宿主当前生效的最大日志级别枚举（严格脱敏摘要，严禁携带原始 `RUST_LOG` 任意文本）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HostLogLevel {
    /// 关闭所有日志输出。
    Off,
    /// 仅错误级日志。
    Error,
    /// 警告及以上级别。
    Warn,
    /// 默认运行级别（常规信息及以上）。
    #[default]
    Info,
    /// 调高至调试级。
    Debug,
    /// 调高至追踪级。
    Trace,
    /// 未知日志级别（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

impl HostLogLevel {
    /// 返回该日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    #[must_use]
    pub const fn is_elevated(self) -> bool {
        matches!(self, Self::Debug | Self::Trace)
    }

    /// 返回规范化小写字符串表示，用于脱敏 CLI 文本与日志展示。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
            Self::Unknown => "unknown",
        }
    }
}

/// 远程网关 TLS 证书供应模式（安全兜底枚举：未知值一律收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RemoteTlsProvisioningModeWire {
    /// 默认开箱即用模式：使用节点 P-256 身份密钥自动签发自签名 TLS 证书（SPKI 指纹与节点指纹一致）。
    SelfSignedSpkiPinned,
    /// 自定义证书模式：加载用户提供的 PEM 证书链与私钥并精确提取叶证书 SPKI 指纹。
    CustomCertificate,
    /// 未知供应模式（前向兼容兜底）。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 2A 短期配对窗口在线提交的待审请求状态（安全兜底枚举：未知值一律收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PairingRequestStatusWire {
    /// 已通过短期配对码验真并等待本机管理端审批。
    Pending,
    /// 已由本机管理端核对公钥指纹并批准写入信任账本。
    Approved,
    /// 已由本机管理端拒绝（无任何接入权限）。
    Rejected,
    /// 已超时失效。
    Expired,
    /// 未知配对状态（前向兼容兜底）。
    #[default]
    #[serde(other)]
    Unknown,
}

impl RemotePeerRole {
    /// 返回该远程角色对应的契约权限范围（`Unknown` 返回 `None`，绝不可能映射到本机权限）。
    #[must_use]
    pub const fn granted_scope(self) -> Option<AccessScope> {
        match self {
            Self::Client => Some(AccessScope::RemoteClient),
            Self::Notifier => Some(AccessScope::RemoteNotifier),
            Self::Unknown => None,
        }
    }

    /// 返回该角色在首帧 `Hello` 中应当自报的客户端形态（`Unknown` 返回 `None`）。
    #[must_use]
    pub const fn expected_client_kind(self) -> Option<ClientKind> {
        match self {
            Self::Client => Some(ClientKind::RemoteSessionClient),
            Self::Notifier => Some(ClientKind::RemoteNotifierRelay),
            Self::Unknown => None,
        }
    }
}

/// `CursorStream` 在待发缓冲出现积压时对同一 `anchor_seq` 条目的跨交错帧合并语义。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeltaMergeMode {
    /// 文本增量（消息正文、思考片段）按顺序拼接，绝不覆盖丢字。
    Append,
    /// 工具调用进度或运行状态快照以最新状态原位覆盖旧载荷。
    Replace,
    /// 未知未来合并语义（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 面向 `RemoteNotifier` 外层暴露的推送投递紧急度提示（无需提醒时直接静默抑制不下发帧）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AttentionUrgency {
    /// 新增待决权限审批或执行异常中断，需响铃/弹窗提醒用户。
    Alert,
    /// 先前未读提醒已在桌面端或其他设备处理完毕，需静默清除客户端角标而不触发震动响铃。
    Silent,
    /// 未知紧急度提示（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ContractErrorCategory {
    /// 首帧 `Hello` 协议主版本与当前宿主不兼容。
    ProtocolIncompatible,
    /// 未认证、签名无效、设备已撤销或连接权限范围（`AccessScope`）不足。
    Unauthorized,
    /// 请求参数违反闭合结构契约（含同幂等键不同参数冲突）。
    InvalidRequest,
    /// 对端 Harness 按标准 ACP 表达不支持该能力。
    CapabilityUnsupported,
    /// 核心控制面存储或内部协调不可用。
    InternalUnavailable,
    /// 官方 Harness 凭证未登录或返回 401 未认证。
    HarnessAuthRequired,
    /// 官方 Harness 触发 403 / 服务条款（ToS）或账号限制。
    HarnessTosRestricted,
    /// 官方 Harness 触发 429 / 配额或速率耗尽。
    HarnessQuotaExhausted,
    /// 未知错误分类（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 协议中立的 Harness 下行驱动运行轨道分类。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DriverTrackWire {
    /// 按宿主配置或环境探测静态自动定轨。
    Auto,
    /// 标准 ACP（v1/v2）协议轨道。
    StandardAcp,
    /// 厂商原生协议方言轨道（如 Codex `app-server`）。
    Native,
    /// 未知未来轨道（前向兼容安全默认值）。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 协议中立的单个受控权限模式能力描述符（由驱动权威上报，禁止前端硬编码 CLI 权限标志）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessPermissionModeWire {
    /// 权限模式稳定标识（如 `read-only`、`workspace-write`、`danger-full-access`）。
    pub id: String,
    /// 面向界面展示的简明模式名称。
    pub label: String,
    /// 可选模式说明文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 是否属于免确认/高危放行权限模式（界面据此高亮警示）。
    #[serde(default)]
    pub dangerous: bool,
}

/// 协议中立的 Harness 与会话高阶能力声明清单。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct HarnessCapabilities {
    /// 当前或目标会话实际使用的驱动协议轨道。
    #[serde(default)]
    pub driver_track: DriverTrackWire,
    /// 是否支持在提问时显式传递推理强度档位 `effort`。
    #[serde(default)]
    pub supports_effort: bool,
    /// 声明支持的 `effort` 取值清单。
    #[serde(default)]
    pub supported_efforts: Vec<String>,
    /// 是否支持在活跃回合执行中注入 `session_steer` 插话纠偏。
    #[serde(default)]
    pub supports_steer: bool,
    /// 是否支持从既有原生线程派生独立子分支会话 `session_fork`。
    #[serde(default)]
    pub supports_fork: bool,
    /// 是否支持回退到指定历史轮次 `session_revert`。
    #[serde(default)]
    pub supports_revert: bool,
    /// 是否支持内联原生代码审查 `session_review`。
    #[serde(default)]
    pub supports_review: bool,
    /// 是否支持原生结构化文件变更 `FileDiff` 增量。
    #[serde(default)]
    pub supports_structured_diff: bool,
    /// 是否支持 Token 与 Prompt Cache 遥测 `TurnUsage` 增量。
    #[serde(default)]
    pub supports_usage_telemetry: bool,
    /// 当前驱动声明支持的候选模型名称清单（向后兼容旧版样本默认空列表）。
    #[serde(default)]
    pub models: Vec<String>,
    /// 当前驱动建议的默认模型标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// 当前驱动权威上报的候选权限模式列表（空列表表示该驱动不支持运行时切换权限模式）。
    #[serde(default)]
    pub permission_modes: Vec<HarnessPermissionModeWire>,
    /// 当前驱动建议的默认权限模式标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 是否支持运行时结构化交互审批（如工具执行放行或拒绝）。
    #[serde(default)]
    pub supports_interactive_approval: bool,
    /// 是否支持下行发起反向结构化表单或网页授权询问（`elicitation` / 提问卡）。
    #[serde(default)]
    pub supports_elicitation: bool,
    /// 是否支持跨卸载或重启后复用原生会话恢复执行（`resume` / `load`）。
    #[serde(default)]
    pub supports_native_resume: bool,
    /// 是否支持同工作区外部原生会话目录只读列举。
    #[serde(default)]
    pub supports_external_sessions: bool,
    /// 是否支持外部原生会话时间线只读预览。
    #[serde(default)]
    pub supports_external_preview: bool,
    /// 是否支持向驱动下发视觉图像附件载荷。
    #[serde(default)]
    pub supports_image_attachments: bool,
    /// 当前驱动声明的可扩展会话或轮次选项描述列表（不含一等核心维度，向后兼容默认空列表）。
    #[serde(default)]
    pub option_descriptors: Vec<SessionOptionDescriptorWire>,
}

/// 声明式扩展选项的作用域分类（前向兼容开放枚举）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SessionOptionScopeWire {
    /// 会话级持久选项（随 `session_create` / `session_config_update` 设置并跨轮保持）。
    Session,
    /// 单轮次临时选项（仅随 `session_prompt` / `external_session_prompt` 当轮下发）。
    Turn,
    /// 未知未来作用域（前向兼容安全兜底，控制面拒收写入）。
    #[serde(other)]
    Unknown,
}

/// 声明式扩展选项的单个枚举候选项描述。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionOptionChoiceWire {
    /// 选项取值标识。
    pub value: String,
    /// 面向界面的显示名称。
    pub label: String,
    /// 可选详细说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// 驱动声明的受控可扩展会话或轮次选项描述元数据。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionOptionDescriptorWire {
    /// 选项稳定键名（禁止与核心一等保留键冲突）。
    pub key: String,
    /// 面向界面的可读名称。
    pub label: String,
    /// 该选项生效作用域（`session` 或 `turn`）。
    pub scope: SessionOptionScopeWire,
    /// 可选补充说明文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 允许的候选项列表；空列表表示接受受控非空自由文本。
    #[serde(default)]
    pub choices: Vec<SessionOptionChoiceWire>,
    /// 驱动声明的默认值（创建入参相等时控制面归一省略，保持零隐式覆写）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
}

/// 宿主下发 `Goodbye` 主动断开连接时的闭合原因枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// 宿主正在按确定性顺序停机。
    HostShutdown,
    /// 对端设备已被撤销信任授权。
    DeviceRevoked,
    /// 设备重新配对推进了认证代际，旧连接授权失效。
    RepairingInvalidated,
    /// 首帧 `Hello` 协议主版本不兼容。
    ProtocolIncompatible,
    /// 身份认证失败、未授权或授权过期。
    Unauthorized,
    /// 远程连接心跳保活超时。
    HeartbeatTimeout,
    /// 未知断开原因（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 宿主下发 `SubscriptionClosed` 关闭单个响应订阅时的原因枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionCloseReason {
    /// 客户端主动退订。
    Unsubscribed,
    /// 目标会话已被手动彻底删除。
    SessionDeleted,
    /// 慢连接降级触发流关闭，需由快照分页补齐后重新订阅。
    Lagged,
    /// 目标增量流已正常终结。
    StreamEnded,
    /// 未知订阅关闭原因（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// `Watch` 状态快照流订阅主题枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WatchTopic {
    /// 宿主节点运行概要状态。
    HostStatus,
    /// 可信设备列表与待审批配对概要（仅本机管理端可订阅）。
    PairedDevices,
    /// 活跃及历史会话摘要列表。
    SessionsSummary,
    /// 面向推送中继的加密待关注摘要流。
    AttentionDigest,
    /// 未知未来主题（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 连接首帧强制执行的协议版本与客户端身份能力握手帧。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HelloFrame {
    /// 客户端支持的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 客户端产品语义版本号（仅供诊断展示，不做兼容性硬锁）。
    pub product_version: String,
    /// 客户端类型声明（自报，仅用于交叉校验）。
    pub client_kind: ClientKind,
    /// 客户端声明支持的可选协议能力标识（未知能力由宿主忽略，不报错；旧客户端可省略）。
    #[serde(default)]
    pub features: Vec<String>,
}

impl HelloFrame {
    /// 构造与当前宿主协议版本一致、未声明可选能力的首帧握手载荷。
    #[must_use]
    pub fn current(client_kind: ClientKind) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            client_kind,
            features: Vec::new(),
        }
    }

    /// 校验对端协议主版本是否与当前节点兼容。
    ///
    /// # Errors
    ///
    /// 当 `protocol_version != PROTOCOL_VERSION` 时返回 [`ContractErrorCategory::ProtocolIncompatible`]。
    pub const fn validate_version(&self) -> Result<(), ContractErrorCategory> {
        if self.protocol_version == PROTOCOL_VERSION {
            Ok(())
        } else {
            Err(ContractErrorCategory::ProtocolIncompatible)
        }
    }
}

/// 宿主对首帧 `Hello` 准入成功后回送的握手确认帧。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WelcomeFrame {
    /// 由宿主节点身份公钥确定性派生的权威节点标识（用于多节点跨地址去重、本机自连回环拦截及绑定推送 HPKE AAD）。
    pub node_id: String,
    /// 宿主实际采用的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 宿主产品语义版本号（仅供诊断展示）。
    pub product_version: String,
    /// 该连接经认证后被授予的权限范围（以平台凭据或信任账本为准，而非 `Hello` 自报）。
    pub granted_scope: AccessScope,
    /// 宿主接受的可选协议能力标识（客户端声明能力与宿主支持能力的交集）。
    pub accepted_features: Vec<String>,
}

/// 远程连接随首帧提交的设备签名断言（原样交由宿主信任闸门核验；`Debug` 强制脱敏）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceAssertion {
    /// 配对时由宿主登记的设备标识。
    pub device_id: String,
    /// 设备私钥签发的 JWS 紧凑序列化断言（严禁写入日志或错误信息）。
    pub compact_jws: String,
}

impl fmt::Debug for DeviceAssertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceAssertion")
            .field("device_id", &self.device_id)
            .field("compact_jws", &"[REDACTED]")
            .finish()
    }
}

/// “宿主启动标识 + 单次运行内全局单调计数”不透明令牌的统一编码（`<前缀>_<16 位十六进制>_<16 位十六进制>`）。
fn encode_boot_scoped(prefix: &str, host_boot_id: u64, counter: u64) -> String {
    format!("{prefix}_{host_boot_id:016x}_{counter:016x}")
}

/// 解析 [`encode_boot_scoped`] 生成的令牌；前缀、长度或十六进制格式不符时返回 `None`。
fn decode_boot_scoped(prefix: &str, token: &str) -> Option<(u64, u64)> {
    let rest = token.strip_prefix(prefix)?.strip_prefix('_')?;
    let (boot_hex, counter_hex) = rest.split_once('_')?;
    if boot_hex.len() != 16 || counter_hex.len() != 16 {
        return None;
    }
    let host_boot_id = u64::from_str_radix(boot_hex, 16).ok()?;
    let counter = u64::from_str_radix(counter_hex, 16).ok()?;
    Some((host_boot_id, counter))
}

/// 会话时间线代际（`generation`）。
///
/// 由“宿主启动标识 + 单次运行内全局单调计数”组成。宿主启动标识每次启动随机生成，
/// 因此代际跨重启、跨数据库损坏重建都不会复用，**无需在 `control.db` 预写代际租约**。
///
/// 代际只有相等比较语义：线上表示为不透明字符串，客户端续接时仅判断是否与本地游标代际相等，
/// 不得解析、排序或比较大小。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TimelineGeneration {
    host_boot_id: u64,
    counter: u64,
}

impl TimelineGeneration {
    const TOKEN_PREFIX: &str = "tg1";

    /// 由宿主启动标识与运行期全局计数构造时间线代际。
    #[must_use]
    pub const fn new(host_boot_id: u64, counter: u64) -> Self {
        Self {
            host_boot_id,
            counter,
        }
    }

    /// 返回宿主启动标识。
    #[must_use]
    pub const fn host_boot_id(&self) -> u64 {
        self.host_boot_id
    }

    /// 返回宿主单次运行内的全局单调计数。
    #[must_use]
    pub const fn counter(&self) -> u64 {
        self.counter
    }

    /// 编码为线上不透明时间线代际令牌字符串。
    #[must_use]
    pub fn encode_token(&self) -> String {
        encode_boot_scoped(Self::TOKEN_PREFIX, self.host_boot_id, self.counter)
    }

    /// 从线上不透明时间线代际令牌字符串还原结构。
    #[must_use]
    pub fn decode_token(token: &str) -> Option<Self> {
        decode_boot_scoped(Self::TOKEN_PREFIX, token)
            .map(|(host_boot_id, counter)| Self::new(host_boot_id, counter))
    }
}

/// 线上以不透明令牌字符串表示（`tg1_<16 位十六进制>_<16 位十六进制>`）。
impl Serialize for TimelineGeneration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode_token())
    }
}

impl<'de> Deserialize<'de> for TimelineGeneration {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let token = String::deserialize(deserializer)?;
        Self::decode_token(&token)
            .ok_or_else(|| serde::de::Error::custom("generation 令牌格式无效"))
    }
}

/// 构造 [`TimelineEventStamp`] 时违反顺序或跨语言安全整数边界的错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventStampError {
    /// 原位更新引用的首次位置序号 `anchor_seq` 大于当前事件序号 `event_seq`（不能指向未来尚未出现的条目）。
    AnchorExceedsEventSeq {
        /// 尝试绑定的锚点序号。
        anchor_seq: NonZeroU64,
        /// 当前分配的事件序号。
        event_seq: NonZeroU64,
    },
    /// 事件序号超出跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`）。
    ExceedsSafeJsInteger {
        /// 超出上限的字段值。
        value: NonZeroU64,
    },
}

impl fmt::Display for EventStampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AnchorExceedsEventSeq {
                anchor_seq,
                event_seq,
            } => write!(
                f,
                "原位更新锚点序号 ({anchor_seq}) 不得大于当前事件序号 ({event_seq})"
            ),
            Self::ExceedsSafeJsInteger { value } => write!(
                f,
                "时间线事件序号 ({value}) 超出跨语言安全整数上限 ({MAX_SAFE_TIMELINE_SEQ})"
            ),
        }
    }
}

impl std::error::Error for EventStampError {}

const fn validate_safe_seq(value: NonZeroU64) -> Result<(), EventStampError> {
    if value.get() > MAX_SAFE_TIMELINE_SEQ {
        Err(EventStampError::ExceedsSafeJsInteger { value })
    } else {
        Ok(())
    }
}

/// 会话接入层统一签发的时间线事件定序戳（实时 `CursorStream` 推送与 `transcript.db` 历史快照共用）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineEventStamp {
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    generation: TimelineGeneration,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TimelineEventStamp {
    /// 为新首次出现的时间线条目构造事件定序戳（`anchor_seq == event_seq`，校验 `<= 2^53 - 1`）。
    ///
    /// # Errors
    ///
    /// 当 `event_seq` 超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]。
    pub const fn try_new_anchor(
        generation: TimelineGeneration,
        event_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(event_seq) {
            return Err(err);
        }
        Ok(Self {
            generation,
            event_seq,
            anchor_seq: event_seq,
        })
    }

    /// 为已有条目的原位更新构造事件定序戳（校验安全整数上限与 `anchor_seq <= event_seq`）。
    ///
    /// # Errors
    ///
    /// - 当任一序号超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]；
    /// - 当 `anchor_seq > event_seq` 时返回 [`EventStampError::AnchorExceedsEventSeq`]。
    pub const fn try_in_place_update(
        generation: TimelineGeneration,
        event_seq: NonZeroU64,
        anchor_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(event_seq) {
            return Err(err);
        }
        if let Err(err) = validate_safe_seq(anchor_seq) {
            return Err(err);
        }
        if anchor_seq.get() > event_seq.get() {
            return Err(EventStampError::AnchorExceedsEventSeq {
                anchor_seq,
                event_seq,
            });
        }
        Ok(Self {
            generation,
            event_seq,
            anchor_seq,
        })
    }

    /// 返回时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回当前代际内的单调事件序号。
    #[must_use]
    pub const fn event_seq(&self) -> NonZeroU64 {
        self.event_seq
    }

    /// 返回目标条目首次出现的位置锚点序号。
    #[must_use]
    pub const fn anchor_seq(&self) -> NonZeroU64 {
        self.anchor_seq
    }

    /// 返回该事件是否为已有锚点条目的原位状态更新。
    #[must_use]
    pub const fn is_in_place_update(&self) -> bool {
        self.anchor_seq.get() < self.event_seq.get()
    }
}

/// [`TimelineEventStamp`] 的线上反序列化中间形态（反序列化后必须经安全整数与锚点顺序校验）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimelineEventStampWire {
    generation: TimelineGeneration,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TryFrom<TimelineEventStampWire> for TimelineEventStamp {
    type Error = EventStampError;

    fn try_from(wire: TimelineEventStampWire) -> Result<Self, Self::Error> {
        Self::try_in_place_update(wire.generation, wire.event_seq, wire.anchor_seq)
    }
}

/// 反序列化时重新执行安全整数上限与 `anchor_seq <= event_seq` 校验，拒绝越界线上数据。
impl<'de> Deserialize<'de> for TimelineEventStamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = TimelineEventStampWire::deserialize(deserializer)?;
        Self::try_from(wire).map_err(serde::de::Error::custom)
    }
}

/// 慢连接待发缓冲触及字节硬上限时下发的流滞后降级通知（引导客户端走快照分页补齐后重续游标）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StreamLaggedNotice {
    /// 当前活跃时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 丢弃积压缓冲时的最新事件水位序号。
    pub watermark_event_seq: u64,
}

/// 面向 `RemoteNotifier` 按中继管辖范围下发的端到端 HPKE 加密提醒信封。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttentionDigestEnvelope {
    /// 独立于真实 `deviceId` 的随机不透明推送路由标识（防多中继枚举设备列表）。
    pub push_target_id: String,
    /// 推送去重标识。
    pub notification_id: String,
    /// 目标 `pushTargetId` 作用域内的单调递增修订号（参与绑定 HPKE AAD，防重放与旧样本兼容默认 `0`）。
    #[serde(default)]
    pub revision: u64,
    /// 外层投递紧急度提示（`Alert` 或 `Silent`）。
    pub urgency: AttentionUrgency,
    /// 经定长填充并绑定 AAD 的 RFC 9180 HPKE 密文（Base64URL 编码，严禁含会话敏感正文）。
    pub ciphertext: String,
}

/// 端到端 HPKE 加密提醒信封解密后的内层结构化明文（供接收端 SDK 解码，严禁含提示词、参数、路径或正文）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttentionDigestPlaintext {
    /// 明文契约版本号（当前固定为 `1`）。
    pub schema_version: u8,
    /// 当前活跃待决严格权限审批总计数。
    pub pending_approval_count: u32,
    /// 当前存在异常中断终态的会话总计数。
    pub failed_run_count: u32,
    /// 可选不透明待决审批短标识列表（超长裁剪后可能截断末尾，仅辅助客户端定位）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_approval_ids: Vec<String>,
    /// 可选不透明关联会话短标识列表（超长裁剪后可能截断末尾，严禁含路径或标题正文）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_ids: Vec<String>,
    /// 摘要生成时的宿主 Unix 毫秒时间戳。
    pub generated_at_ms: i64,
}

/// 无参指令统一使用的空载荷结构体（线上固定序列化为 `{}`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EmptyCommandParams {}

/// `session_create` 指令参数（自定义 `Debug` 强制脱敏隐匿工作区路径与标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionCreateParams {
    /// 目标工作区物理路径。
    pub workspace_path: String,
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 可选会话标题。
    pub title: Option<String>,
    /// 可选初始运行模型标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 可选初始会话执行权限模式标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 是否为该会话创建隔离的 Git Worktree 工作树。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// 启用 Worktree 时的基准分支名称（省略时取当前分支）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// 启用 Worktree 时要新建的隔离分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_branch: Option<String>,
    /// 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionCreateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionCreateParams")
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("use_worktree", &self.use_worktree)
            .field("base_branch", &self.base_branch)
            .field("new_branch", &self.new_branch)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `session_rename` 指令参数（自定义 `Debug` 强制脱敏隐匿标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRenameParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 新展示标题（传入 `None` 或空白经控制面归一化后恢复默认展示名）。
    #[serde(default)]
    pub title: Option<String>,
}

impl fmt::Debug for SessionRenameParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionRenameParams")
            .field("session_id", &self.session_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// `session_config_update` 更新会话运行期模型、权限模式或扩展会话选项参数（自定义 `Debug` 隐匿扩展选项值原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionConfigUpdateParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 可选目标模型标识（省略表示保持当前模型不变）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 可选目标执行权限模式标识（省略表示保持当前模式不变）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 可选声明式扩展会话选项键值对（`scope == "session"`，受控白名单与尺寸上限约束）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionConfigUpdateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionConfigUpdateParams")
            .field("session_id", &self.session_id)
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `session_prompt` 指令参数（自定义 `Debug` 强制脱敏隐匿提示正文与扩展选项值原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionPromptParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 提示词正文。
    pub text: String,
    /// 经大载荷旁路预先上传的临时 Blob 标识列表。
    pub attachment_blob_ids: Vec<String>,
    /// 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub turn_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionPromptParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionPromptParams")
            .field("session_id", &self.session_id)
            .field("text", &"[REDACTED]")
            .field("attachment_blob_ids", &self.attachment_blob_ids)
            .field("effort", &self.effort)
            .field(
                "turn_options",
                &format!("[REDACTED; {} entries]", self.turn_options.len()),
            )
            .finish()
    }
}

/// `session_steer` 活跃回合实时插话纠偏参数。
///
/// 自定义 `Debug` 隐匿 `text` 正文，严禁写入日志或错误文本。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSteerParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 插话提示词正文。
    pub text: String,
    /// 经大载荷旁路预先上传的临时 Blob 标识列表。
    #[serde(default)]
    pub attachment_blob_ids: Vec<String>,
}

impl fmt::Debug for SessionSteerParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSteerParams")
            .field("session_id", &self.session_id)
            .field("text", &"[REDACTED]")
            .field("attachment_blob_ids_len", &self.attachment_blob_ids.len())
            .finish()
    }
}

/// `session_fork` 从现有原生线程派生独立新会话参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionForkParams {
    /// 源逻辑会话标识。
    pub session_id: String,
    /// 是否为派生会话创建独立 Git Worktree 隔离目录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// 启用 Worktree 时的基准分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// 启用 Worktree 时要新建的隔离分支名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_branch: Option<String>,
}

/// `session_revert` 回退会话对话历史参数（仅回退对话历史，不修改本地工作区磁盘文件）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRevertParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 目标回退保留边界轮次索引（保留 `< before_turn_index` 全部历史）。
    pub before_turn_index: u32,
}

/// `session_review` 内联原生代码审查目标定义。
///
/// 自定义 `Debug` 隐匿自定义提示 `instructions`，防止敏感内容写入日志。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ReviewTargetWire {
    /// 审查当前工作树未提交改动（暂存、未暂存与未跟踪文件）。
    UncommittedChanges,
    /// 审查当前分支相对基准分支的改动。
    BaseBranch {
        /// 基准分支名称。
        branch: String,
    },
    /// 审查指定提交引入的改动。
    Commit {
        /// 提交哈希。
        sha: String,
        /// 可选展示标题。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// 按自定义提示指令执行审查。
    Custom {
        /// 审查提示指令。
        instructions: String,
    },
}

impl fmt::Debug for ReviewTargetWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UncommittedChanges => write!(f, "UncommittedChanges"),
            Self::BaseBranch { branch } => f
                .debug_struct("BaseBranch")
                .field("branch", branch)
                .finish(),
            Self::Commit { sha, title } => f
                .debug_struct("Commit")
                .field("sha", sha)
                .field("title", title)
                .finish(),
            Self::Custom { .. } => f
                .debug_struct("Custom")
                .field("instructions", &"[REDACTED]")
                .finish(),
        }
    }
}

/// `session_review` 启动原生内联代码审查回合参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionReviewParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 代码审查目标。
    pub target: ReviewTargetWire,
}

/// `session_cancel` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionCancelParams {
    /// 目标会话标识。
    pub session_id: String,
}

/// 严格权限审批候选项的线格式描述（保留 ACP 原始 `optionId` 词法与完整原始 JSON）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PermissionOptionWire {
    /// 用于展示与匹配用的规范选项标识（若原始 `optionId` 为 JSON 字符串则取解析后原串，否则取 `option_id_raw_json` 原始字面量）。
    pub option_id: String,
    /// ACP 原始 `optionId` 字段的精确 JSON 字面量文本（如 `"\"allow_once\""` 或 `"42"`）。
    pub option_id_raw_json: String,
    /// 可选展示标签。
    pub label: Option<String>,
    /// 可选选项类型（如 `"allow_once"`、`"reject_once"` 等）。
    pub kind: Option<String>,
    /// 原始 ACP `PermissionOption` 对象的完整 JSON 文本。
    pub raw_json: String,
}

/// 客户端提交的权限审批裁决输入。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PermissionDecisionInput {
    /// 选择某个候选 [`PermissionOptionWire::option_id`]。
    Selected {
        /// 选定的规范选项标识。
        option_id: String,
    },
    /// 取消或拒绝该权限审批请求。
    Cancelled,
}

/// `approval_decide` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecideParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决权限审批标识。
    pub approval_id: String,
    /// 提交的审批裁决。
    pub decision: PermissionDecisionInput,
}

/// `blob_lease_release` 指令参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlobLeaseReleaseParams {
    /// 待释放的临时 `Blob` 标识。
    pub blob_id: String,
}

/// 单向只读任务规划清单条目执行状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PlanChecklistItemStatus {
    /// 尚未开始。
    #[default]
    Pending,
    /// 当前正在执行。
    InProgress,
    /// 已完成。
    Completed,
    /// 未知未来条目状态（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 单向只读任务规划清单单条目（自定义 `Debug` 隐匿条目正文 `text`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PlanChecklistItem {
    /// 稳定条目唯一标识。
    pub id: String,
    /// 条目展示文案。
    pub text: String,
    /// 当前执行状态。
    #[serde(default)]
    pub status: PlanChecklistItemStatus,
}

impl fmt::Debug for PlanChecklistItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanChecklistItem")
            .field("id", &self.id)
            .field("text", &"[REDACTED]")
            .field("status", &self.status)
            .finish()
    }
}

/// 随时间线承载的单向只读任务规划清单载荷（自定义 `Debug` 隐匿 `title`，元素自身已脱敏）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PlanChecklistPayload {
    /// 可选清单标题（如“本轮执行任务清单”）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 按执行顺序排列的清单条目列表。
    #[serde(default)]
    pub items: Vec<PlanChecklistItem>,
}

impl fmt::Debug for PlanChecklistPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanChecklistPayload")
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("items", &self.items)
            .finish()
    }
}

/// 结构化提问模式（非安全敏感开放枚举，保留 `Unknown` 兜底；缺省兼容旧版为 `Form`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ElicitationMode {
    /// 传统多子题表单提问。
    #[default]
    Form,
    /// 外部受控网页 OAuth 授权确认（`mode: "url"`）。
    Url,
    /// 未知未来提问模式（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 外部受控网页授权确认卡脱敏展示元数据（物理不含完整 URL、查询参数与片段）。
///
/// 自定义 `Debug` 隐匿 `message` 文案。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationUrlAuthWire {
    /// 已校验协议（仅 `"https"` 或 `"http"`）。
    pub scheme: String,
    /// 脱敏源站（如 `"https://auth.example.com"`）。
    pub display_origin: String,
    /// 高区分度目标主机（含非默认端口，供防钓鱼核对）。
    pub display_host: String,
    /// 截断脱敏路径（不含 `?query` 与 `#fragment`）。
    pub display_path: String,
    /// 原链接是否携带敏感查询参数（提示仅本机打开时传递）。
    #[serde(default)]
    pub has_query_params: bool,
    /// 对端附带的可选提示说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 本机是否已至少一次触发打开系统浏览器。
    #[serde(default)]
    pub browser_opened: bool,
}

impl fmt::Debug for ElicitationUrlAuthWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationUrlAuthWire")
            .field("scheme", &self.scheme)
            .field("display_origin", &self.display_origin)
            .field("display_host", &self.display_host)
            .field("display_path", &self.display_path)
            .field("has_query_params", &self.has_query_params)
            .field("message", &self.message.as_ref().map(|_| "[REDACTED]"))
            .field("browser_opened", &self.browser_opened)
            .finish()
    }
}

/// 多子题结构化提问卡生命周期状态（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ElicitationCardStatus {
    /// 等待授权客户端提交回答或跳过。
    #[default]
    Pending,
    /// 已提交并冻结回显回答。
    Submitted,
    /// 用户主动跳过或会话取消。
    Cancelled,
    /// 未知未来提问卡状态（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 结构化提问单个候选选项（自定义 `Debug` 隐匿 `label` 与 `description`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOptionWire {
    /// 选项稳定标识。
    pub id: String,
    /// 选项主标题文案。
    pub label: String,
    /// 可选补充说明文案。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 是否为推荐默认选项。
    #[serde(default)]
    pub recommended: bool,
}

impl fmt::Debug for ElicitationOptionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationOptionWire")
            .field("id", &self.id)
            .field("label", &"[REDACTED]")
            .field(
                "description",
                &self.description.as_ref().map(|_| "[REDACTED]"),
            )
            .field("recommended", &self.recommended)
            .finish()
    }
}

/// 结构化提问卡片内的单个子问题定义（自定义 `Debug` 隐匿 `short_stem` 与 `prompt`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationQuestionWire {
    /// 子题稳定标识。
    pub id: String,
    /// 可选短题干摘要（供横向分页条或折叠回显使用）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_stem: Option<String>,
    /// 完整问题描述文本。
    pub prompt: String,
    /// 是否允许多选。
    #[serde(default)]
    pub multi_select: bool,
    /// 候选选项列表。
    pub options: Vec<ElicitationOptionWire>,
}

impl fmt::Debug for ElicitationQuestionWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationQuestionWire")
            .field("id", &self.id)
            .field(
                "short_stem",
                &self.short_stem.as_ref().map(|_| "[REDACTED]"),
            )
            .field("prompt", &"[REDACTED]")
            .field("multi_select", &self.multi_select)
            .field("options", &self.options)
            .finish()
    }
}

/// 针对单个子问题提交的选中项标识集合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationQuestionAnswerWire {
    /// 目标子问题标识。
    pub question_id: String,
    /// 所选选项标识列表（单选时最多 1 项）。
    #[serde(default)]
    pub selected_option_ids: Vec<String>,
}

/// 提问卡提交后冻结回显的回答快照（自定义 `Debug` 隐匿用户补充说明 `custom_note`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationAnswerSnapshot {
    /// 按子题组织的选中项列表。
    #[serde(default)]
    pub answers: Vec<ElicitationQuestionAnswerWire>,
    /// 可选卡片级用户自由文本补充说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_note: Option<String>,
}

impl fmt::Debug for ElicitationAnswerSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationAnswerSnapshot")
            .field("answers", &self.answers)
            .field(
                "custom_note",
                &self.custom_note.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 随时间线承载的多子题结构化提问卡载荷（自定义 `Debug` 隐匿题干、选项文本与自由文本回答）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationCardPayload {
    /// 提问卡唯一标识。
    pub elicitation_id: String,
    /// 提问模式（省略时向后兼容为 `Form`）。
    #[serde(default)]
    pub mode: ElicitationMode,
    /// 当前提问卡状态。
    pub status: ElicitationCardStatus,
    /// 1..N 个子问题列表（`Url` 模式下为空）。
    pub questions: Vec<ElicitationQuestionWire>,
    /// 卡片级受控自定义补充文本开关。
    #[serde(default)]
    pub allow_custom_input: bool,
    /// 可选归属子 Agent 会话标识（根主会话发起时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 提交后冻结回显的回答快照（未提交或跳过时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted_answer: Option<ElicitationAnswerSnapshot>,
    /// 可选外部受控网页授权展示元数据（仅 `mode == Url` 时携带，不含完整 URL 查询参数）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_auth: Option<ElicitationUrlAuthWire>,
}

impl fmt::Debug for ElicitationCardPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationCardPayload")
            .field("elicitation_id", &self.elicitation_id)
            .field("mode", &self.mode)
            .field("status", &self.status)
            .field("questions", &self.questions)
            .field("allow_custom_input", &self.allow_custom_input)
            .field("subagent_session_id", &self.subagent_session_id)
            .field("submitted_answer", &self.submitted_answer)
            .field("url_auth", &self.url_auth)
            .finish()
    }
}

/// `elicitation_respond` 安全裁决输入（闭合安全枚举：无 `#[serde(other)]`，未知变体失败关闭；自定义 `Debug` 隐匿 `custom_note`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ElicitationDecisionInput {
    /// 按子题提交选中项与可选卡片级补充说明。
    Submit {
        /// 各子题的选中选项集合。
        #[serde(default)]
        answers: Vec<ElicitationQuestionAnswerWire>,
        /// 可选卡片级自由文本补充说明。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_note: Option<String>,
    },
    /// 确认已完成本机浏览器外部网页授权（仅本机 `LocalOwner` 对 `Url` 模式卡片有效）。
    UrlAuthCompleted,
    /// 显式跳过该结构化提问卡或取消外部授权。
    Cancelled,
}

impl fmt::Debug for ElicitationDecisionInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Submit {
                answers,
                custom_note,
            } => f
                .debug_struct("Submit")
                .field("answers", answers)
                .field("custom_note", &custom_note.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::UrlAuthCompleted => f.write_str("UrlAuthCompleted"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// `elicitation_respond` 指令参数（自定义 `Debug` 委托脱敏 `decision`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRespondParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决结构化提问卡标识。
    pub elicitation_id: String,
    /// 提交的回答或跳过裁决。
    pub decision: ElicitationDecisionInput,
}

impl fmt::Debug for ElicitationRespondParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElicitationRespondParams")
            .field("session_id", &self.session_id)
            .field("elicitation_id", &self.elicitation_id)
            .field("decision", &self.decision)
            .finish()
    }
}

/// `elicitation_respond` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRespondedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 已裁决的结构化提问卡标识。
    pub elicitation_id: String,
    /// 裁决生效后的卡片状态（`Submitted` 或 `Cancelled`）。
    pub status: ElicitationCardStatus,
}

/// `elicitation_open_url` 指令参数（仅限本机 `LocalOwner` 触发拉起系统默认浏览器）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOpenUrlParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 待决 `Url` 模式授权卡标识。
    pub elicitation_id: String,
}

/// `elicitation_open_url` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ElicitationOpenUrlResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 授权卡标识。
    pub elicitation_id: String,
    /// 本次是否成功拉起系统默认浏览器。
    pub opened: bool,
}

/// 只读诊断提示卡语义分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticNoticeKind {
    /// 底层发起了暂不支持的反向 `ServerRequest`（已回复 `-32601` 保持连接不断流）。
    UnsupportedReverseRequest,
    /// 已拦截存在安全风险的外部网页授权链接（已 fail-close 取消，零原 URL 透传）。
    BlockedExternalUrlAuth,
    /// 未知未来诊断提示类别（前向兼容兜底）。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 时间线只读诊断提示卡载荷（自定义 `Debug` 隐匿 `summary` 文本）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticNoticePayload {
    /// 诊断提示稳定标识。
    pub notice_id: String,
    /// 诊断分类。
    pub kind: DiagnosticNoticeKind,
    /// 净化后的底层方法名（仅 `UnsupportedReverseRequest` 携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// 脱敏后的面向用户只读说明。
    pub summary: String,
    /// 可选归属子 Agent 会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

impl fmt::Debug for DiagnosticNoticePayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiagnosticNoticePayload")
            .field("notice_id", &self.notice_id)
            .field("kind", &self.kind)
            .field("method", &self.method)
            .field("summary", &"[REDACTED]")
            .field("subagent_session_id", &self.subagent_session_id)
            .finish()
    }
}

/// 工作区文件变更状态分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceFileChangeKind {
    /// 新增文件。
    Added,
    /// 已修改文件。
    Modified,
    /// 已删除文件。
    Deleted,
    /// 未知未来变更类型（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// `workspace_files_list` 只读工作区文件清单查询参数（自定义 `Debug` 隐匿 `path_prefix`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFilesListParams {
    /// 目标会话标识（按会话归属工作区或 Worktree 查询）。
    pub session_id: String,
    /// 是否仅返回存在工作区变更的文件。
    #[serde(default)]
    pub changed_only: bool,
    /// 可选工作区相对路径前缀过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
}

impl fmt::Debug for WorkspaceFilesListParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFilesListParams")
            .field("session_id", &self.session_id)
            .field("changed_only", &self.changed_only)
            .field(
                "path_prefix",
                &self.path_prefix.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 工作区文件清单单文件条目（自定义 `Debug` 隐匿相对路径 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileEntryWire {
    /// 工作区相对路径。
    pub path: String,
    /// 可选 Git 变更状态（未变更文件为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_kind: Option<WorkspaceFileChangeKind>,
    /// 可选新增行数统计。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    /// 可选删除行数统计。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
}

impl fmt::Debug for WorkspaceFileEntryWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFileEntryWire")
            .field("path", &"[REDACTED]")
            .field("change_kind", &self.change_kind)
            .field("additions", &self.additions)
            .field("deletions", &self.deletions)
            .finish()
    }
}

/// `workspace_files_list` 只读响应载荷（受控帧预算防超 `256 KiB`；自定义 `Debug` 仅打印条目计数与截断标记）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFilesListResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 当前帧内返回的文件条目列表（服务端优先完整保留变更文件）。
    pub files: Vec<WorkspaceFileEntryWire>,
    /// 是否因单帧条目/字节预算限制而被截断。
    pub truncated: bool,
    /// 可选过滤后的总文件数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_count: Option<u64>,
}

impl fmt::Debug for WorkspaceFilesListResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFilesListResult")
            .field("session_id", &self.session_id)
            .field("files_len", &self.files.len())
            .field("truncated", &self.truncated)
            .field("total_count", &self.total_count)
            .finish()
    }
}

/// `workspace_read_file` 只读源码读取参数（自定义 `Debug` 隐匿相对路径 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceReadFileParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 工作区相对路径。
    pub path: String,
    /// 是否同步返回 Git `HEAD` 基线内容以支撑 Split Diff 对比。
    #[serde(default)]
    pub include_base: bool,
}

impl fmt::Debug for WorkspaceReadFileParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceReadFileParams")
            .field("session_id", &self.session_id)
            .field("path", &"[REDACTED]")
            .field("include_base", &self.include_base)
            .finish()
    }
}

/// `workspace_read_file` 「内联 + Blob 自适应旁路」混合响应载荷（自定义 `Debug` 隐匿路径与源码正文）。
///
/// 当 `content` 与可选 `base_content` 合计 UTF-8 字节 `<= WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`128 KiB`）时内联直返；
/// 当单文件在 `<= WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）合法范围内但总载荷超出内联上限时，内联字符串置 `None`
/// 并经 `content_blob_id` / `base_content_blob_id` 返回只读 Blob 标识，严守 `256 KiB` 控制帧硬上限。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceReadFileResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 工作区相对路径。
    pub path: String,
    /// 当前文件内容内联文本（总载荷 `<= 128 KiB` 时填充，走 Blob 旁路/二进制/超限时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Git 基线文件内容内联文本（`include_base == true` 且总载荷 `<= 128 KiB` 时填充）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    /// 当前文件内容只读 Blob 标识（总载荷 `> 128 KiB` 且 `<= 512 KiB` 时走旁路读取）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blob_id: Option<String>,
    /// Git 基线内容只读 Blob 标识（走旁路读取且存在基线时填充）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content_blob_id: Option<String>,
    /// 是否判定为二进制文件。
    pub is_binary: bool,
    /// 是否超出单文件 `WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）上限。
    pub exceeds_size_limit: bool,
    /// 当前文件字节长度。
    pub byte_len: u64,
    /// 可选 Git 基线文件字节长度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_byte_len: Option<u64>,
}

/// `host_list_directories` 受控目录浏览查询参数（自定义 `Debug` 隐匿 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostListDirectoriesParams {
    /// 待浏览的宿主机目录绝对路径或 `~` 前缀路径（省略或为空时返回宿主默认起始目录）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl fmt::Debug for HostListDirectoriesParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostListDirectoriesParams")
            .field("path", &self.path.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// `host_list_directories` 响应中的单条直接子目录信息（自定义 `Debug` 隐匿名称与路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostDirectoryEntryWire {
    /// 子目录显示名称。
    pub name: String,
    /// 子目录规范绝对路径。
    pub path: String,
    /// 该子目录根下是否存在 `.git` 标记（仅探测元数据，不读取任何文件内容）。
    pub is_git_repo: bool,
}

impl fmt::Debug for HostDirectoryEntryWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostDirectoryEntryWire")
            .field("name", &"[REDACTED]")
            .field("path", &"[REDACTED]")
            .field("is_git_repo", &self.is_git_repo)
            .finish()
    }
}

/// `host_list_directories` 受控目录浏览响应载荷（自定义 `Debug` 仅统计数量与标记，隐匿全部路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostListDirectoriesResult {
    /// 当前所在宿主机目录规范绝对路径。
    pub current_path: String,
    /// 可选上级父目录规范绝对路径（位于文件系统根目录时为 `None`）。
    #[serde(default)]
    pub parent_path: Option<String>,
    /// 宿主当前用户主目录规范绝对路径（无法解析时为 `None`）。
    #[serde(default)]
    pub home_path: Option<String>,
    /// 宿主可用根目录入口列表（Windows 为盘符根目录，Unix 为 `["/"]`）。
    #[serde(default)]
    pub roots: Vec<String>,
    /// 当前目录下的直接子目录列表（绝不含普通文件）。
    pub entries: Vec<HostDirectoryEntryWire>,
    /// 是否因条目或控制帧预算限制而截断。
    #[serde(default)]
    pub truncated: bool,
}

impl fmt::Debug for HostListDirectoriesResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostListDirectoriesResult")
            .field("has_current_path", &(!self.current_path.is_empty()))
            .field("has_parent_path", &self.parent_path.is_some())
            .field("has_home_path", &self.home_path.is_some())
            .field("roots_len", &self.roots.len())
            .field("entries_len", &self.entries.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// `host_create_directory` 受控单层目录创建参数（自定义 `Debug` 隐匿 `parent_path` 与 `name`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostCreateDirectoryParams {
    /// 目标已存在宿主机父目录绝对路径或 `~` 前缀路径。
    pub parent_path: String,
    /// 待创建的单层子目录名称（禁止包含路径分隔符或穿越段）。
    pub name: String,
}

impl fmt::Debug for HostCreateDirectoryParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostCreateDirectoryParams")
            .field("parent_path", &"[REDACTED]")
            .field("name", &"[REDACTED]")
            .finish()
    }
}

/// `host_create_directory` 受控单层目录创建响应载荷（自定义 `Debug` 隐匿路径与名称原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostCreateDirectoryResult {
    /// 新建子目录的规范绝对路径。
    pub path: String,
    /// 新建子目录名称。
    pub name: String,
    /// 父目录规范绝对路径。
    pub parent_path: String,
}

impl fmt::Debug for HostCreateDirectoryResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostCreateDirectoryResult")
            .field("has_path", &(!self.path.is_empty()))
            .field("has_name", &(!self.name.is_empty()))
            .field("has_parent_path", &(!self.parent_path.is_empty()))
            .finish()
    }
}

impl fmt::Debug for WorkspaceReadFileResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceReadFileResult")
            .field("session_id", &self.session_id)
            .field("path", &"[REDACTED]")
            .field("content", &self.content.as_ref().map(|_| "[REDACTED]"))
            .field(
                "base_content",
                &self.base_content.as_ref().map(|_| "[REDACTED]"),
            )
            .field("content_blob_id", &self.content_blob_id)
            .field("base_content_blob_id", &self.base_content_blob_id)
            .field("is_binary", &self.is_binary)
            .field("exceeds_size_limit", &self.exceeds_size_limit)
            .field("byte_len", &self.byte_len)
            .field("base_byte_len", &self.base_byte_len)
            .finish()
    }
}

/// 权限审批卡片时间线条目的生命周期状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalCardStatus {
    /// 等待授权客户端裁决。
    Pending,
    /// 已选定选项批准放行。
    Approved,
    /// 已取消或失败关闭。
    Cancelled,
    /// 未知未来审批状态（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 随 [`TimelineDelta`] 承载的结构化严格权限审批卡片载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalCardPayload {
    /// 权限审批唯一标识。
    pub approval_id: String,
    /// 关联工具调用标识。
    pub tool_call_id: String,
    /// 脱敏工具名称或操作摘要（严禁含未脱敏敏感正文）。
    pub tool_name: String,
    /// 当前审批状态。
    pub status: ApprovalCardStatus,
    /// 若已批准，记录所选定的规范 `optionId`。
    pub selected_option_id: Option<String>,
    /// 完整保留词法的候选选项列表。
    pub options: Vec<PermissionOptionWire>,
    /// 可选归属子 Agent 会话标识（根主会话发起时为 `None`，兼容旧版省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// 派生子 Agent 委派执行状态枚举（前向兼容兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SubagentStatus {
    /// 子 Agent 正在运行中。
    Running,
    /// 子 Agent 已正常完成。
    Completed,
    /// 子 Agent 执行异常失败。
    Failed,
    /// 子 Agent 被取消或因父会话终止而取消。
    Cancelled,
    /// 未知未来子 Agent 状态（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 展示快照轮次分页方向枚举（前向兼容兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TurnPageDirectionWire {
    /// 主会话默认方向：从最新轮次往早倒序翻页，页内条目保持正序。
    BackwardFromLatest,
    /// 子 Agent 默认方向：从第 1 轮正序向后翻页，页内条目保持正序。
    ForwardFromFirst,
    /// 未知未来分页方向（控制面查询收到时按非法请求拒绝）。
    #[serde(other)]
    Unknown,
}

/// 随父步骤时间线增量及快照侧表承载的派生子 Agent 委派元数据载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SubagentDelegationPayload {
    /// 本次委派唯一标识（同一可靠子身份的多次委派各自持有独立 `delegation_id`）。
    pub delegation_id: String,
    /// 可靠非空的子 Agent 原生或宿主子会话标识。
    pub subagent_session_id: String,
    /// 直接父节点标识（根直属委派归一化为根逻辑 `session_id`）。
    pub parent_session_id: String,
    /// 可选关联父工具调用标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// 委派展示标题或脱敏摘要。
    pub title: String,
    /// 当前委派执行状态。
    pub status: SubagentStatus,
}

/// 子 Agent 侧表（`session_subagents`）只读索引条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SubagentIndexEntry {
    /// 本次委派唯一标识。
    pub delegation_id: String,
    /// 关联的可靠子会话标识。
    pub subagent_session_id: String,
    /// 直接父节点标识。
    pub parent_session_id: String,
    /// 父步骤时间线锚点序号（用于父步骤内展开定位）。
    pub parent_anchor_seq: u64,
    /// 所属父会话轮次索引。
    pub parent_turn_index: u32,
    /// 可选关联父工具调用标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// 委派展示标题或脱敏摘要。
    pub title: String,
    /// 当前委派状态。
    pub status: SubagentStatus,
    /// 本地展示快照库中是否已存在该子会话的正文历史记录。
    pub has_history: bool,
}

/// 只读展示快照轮次分页返回的结构化历史条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineHistoryItem {
    /// 统一事件定序戳。
    pub stamp: TimelineEventStamp,
    /// 所属轮次索引（主会话与各子会话各自独立计轮次）。
    pub turn_index: u32,
    /// 当前代际内稳定条目键。
    pub item_key: String,
    /// 原子条目类型。
    pub kind: TimelineItemKind,
    /// 合并模式语义。
    pub merge_mode: DeltaMergeMode,
    /// 是否已完成输出定稿。
    pub is_complete: bool,
    /// 合并后的文本内容。
    pub text: String,
    /// 可选归属子 Agent 会话标识（根主会话条目为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选委派卡片载荷（仅 `SubagentDelegation` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<SubagentDelegationPayload>,
    /// 可选严格权限审批卡片载荷（仅 `ApprovalCard` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_card: Option<ApprovalCardPayload>,
    /// L1 冷态过程条目折叠时间戳（Unix 毫秒；未折叠或旧版样本为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted_at_ms: Option<i64>,
    /// 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；旧库历史记录无时间戳时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at_ms: Option<i64>,
    /// 外置或冷态折叠前的原始未压缩正文逻辑字节数（未触发或旧版样本为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_raw_bytes: Option<u64>,
    /// 可选结构化文件变更 Diff 载荷（仅 `FileDiff` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_diff: Option<FileDiffPayload>,
    /// 可选 Token 与 Prompt Cache 遥测载荷（仅 `TurnUsage` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_usage: Option<TurnUsagePayload>,
    /// 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略；未派发取消排队项为 `CancelledQueued`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_status: Option<UserPromptStatus>,
    /// 可选单向只读任务规划清单载荷（仅 `PlanChecklist` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_checklist: Option<PlanChecklistPayload>,
    /// 可选多子题结构化提问卡载荷（仅 `ElicitationCard` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_card: Option<ElicitationCardPayload>,
    /// 可选只读诊断提示卡载荷（仅 `DiagnosticNotice` 条目携带）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic_notice: Option<DiagnosticNoticePayload>,
}

/// `session_history_page` 只读历史分页查询参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionHistoryPageParams {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 可选目标时间线代际（省略时取当前快照水位最新代际）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 可选子会话作用域标识（省略查询根主会话；传 `Some("")` 或空白返回非法请求）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选分页方向（主会话默认 `backward_from_latest`，子会话默认 `forward_from_first`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<TurnPageDirectionWire>,
    /// 可选轮次游标起点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_turn: Option<u32>,
    /// 可选单页轮次上限（服务端钳制 `1..=50`，默认 `10`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns_per_page: Option<u16>,
}

/// `session_subagents_list` 只读子 Agent 侧表查询参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSubagentsListParams {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 可选目标时间线代际（省略时取当前快照水位最新代际）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 可选直接父节点标识（省略查根直属子级，传入 `subagentSessionId` 查下级嵌套子委派）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
}

/// `session_list` 会话列表查询参数（零进程拉起）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionListParams {
    /// 是否包含已归档会话。
    #[serde(default)]
    pub include_archived: bool,
}

/// `session_archive` 会话归档状态切换参数（零进程拉起）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionArchiveParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 目标归档状态（`true` 归档隐藏，`false` 取消归档）。
    pub archived: bool,
    /// 是否按用户意愿在归档时清理关联受管 Git Worktree（默认为 `false` 防误删）。
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub cleanup_worktree: bool,
}

/// `session_delete_hard` 彻底硬删除会话参数。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionDeleteHardParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 是否按用户意愿在硬删除时清理关联受管 Git Worktree（默认为 `false` 防误删）。
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub cleanup_worktree: bool,
}

/// `external_sessions_list` 外部原生会话列举参数（零落库只读浏览）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionsListParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 可选分页游标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// `external_session_preview` 外部原生会话只读预览参数（零落库）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPreviewParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 原生会话标识。
    pub native_session_id: String,
}

/// `external_session_prompt` 外部原生会话自动登记与恢复/提示参数。
/// `external_session_prompt` 在外部原生会话中直接继续发送提示词或唤醒同步（首次操作自动登记，自定义 `Debug` 脱敏路径/正文与扩展选项）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPromptParams {
    /// 目标工作区路径。
    pub workspace_path: String,
    /// 目标下行 Harness 配置标识。
    pub harness_id: String,
    /// 原生会话标识。
    pub native_session_id: String,
    /// 可选首次自动登记标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 可选提示词正文（省略时仅自动登记并 `session/resume` 唤醒确认，存在时须非空白）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// 可选上行临时附件 `Blob` 标识列表（`text` 为 `None` 时必须为空）。
    #[serde(default)]
    pub attachment_blob_ids: Vec<String>,
    /// 可选推理强度档位覆写（不支持该能力的轨道将显式拒绝而非静默丢弃）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// 可选单轮次扩展选项键值对（`scope == "turn"`，不支持或未声明键将被显式拒绝）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub turn_options: BTreeMap<String, String>,
}

impl fmt::Debug for ExternalSessionPromptParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExternalSessionPromptParams")
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("native_session_id", &self.native_session_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("text", &self.text.as_ref().map(|_| "[REDACTED]"))
            .field("attachment_blob_ids", &self.attachment_blob_ids)
            .field("effort", &self.effort)
            .field(
                "turn_options",
                &format!("[REDACTED; {} entries]", self.turn_options.len()),
            )
            .finish()
    }
}

/// `host_backup_create` 宿主在线一致性备份创建参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostBackupCreateParams {
    /// 目标一致性备份封包输出路径。
    pub output_path: String,
}

/// `device_approve` 配对或重配对设备审批参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceApproveParams {
    /// 目标设备标识。
    pub device_id: String,
    /// 授予的远程对端角色（`client` / `notifier`）。
    pub role: RemotePeerRole,
    /// 标准 Base64 编码的 P-256 SPKI DER 公钥。
    pub public_key_b64: String,
}

/// `device_revoke` 撤销已配对设备参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevokeParams {
    /// 待撤销的设备标识。
    pub device_id: String,
}

/// `remote_enable` 热开启免配证书 Direct TLS 1.3 远程网关参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemoteEnableParams {
    /// 可选监听地址（`HOST:PORT`，省略时默认使用 `127.0.0.1:0`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    /// 可选自定义 PEM 证书链文件路径（须与 `tlsKeyPemPath` 成对提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_pem_path: Option<String>,
    /// 可选自定义 PEM 私钥文件路径（须与 `tlsCertPemPath` 成对提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_key_pem_path: Option<String>,
}

/// `remote_pairing_code` 生成短期 2A 在线配对窗口参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingCodeParams {
    /// 可选对外通告访问地址（如 `https://192.168.1.10:8443`；省略时按当前活跃网关地址派生）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advertise_url: Option<String>,
    /// 可选窗口有效时长秒数（默认 `300` 秒，区间受控制面最小阈值至 `600` 秒约束）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u32>,
}

/// `pairing_request_decide` 裁决在线提交待审配对请求参数（仅本机管理/所有者授权可用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestDecideParams {
    /// 目标待审配对请求标识。
    pub request_id: String,
    /// `true` 批准写入持久化信任账本；`false` 拒绝。
    pub approve: bool,
    /// 可选最小权限授予角色（省略时沿用待审请求原始申请角色，仅允许单向降级不得越权提级）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_role: Option<RemotePeerRole>,
}

/// `push_target_register` 移动客户端自助登记/覆盖 HPKE 推送公钥与委托中继参数（强制绑定连接自身 `deviceId`）。
///
/// 自定义 `Debug` 强制脱敏 `hpke_public_key_b64`，严禁写入日志或错误文本。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetRegisterParams {
    /// 委托接收该客户端加密提醒的中继设备标识（须为已配对且未撤销的 `notifier`）。
    pub notifier_device_id: String,
    /// 标准 Base64 编码的 65 字节未压缩 P-256 HPKE 通知公钥（`0x04 || X || Y`）。
    pub hpke_public_key_b64: String,
}

impl fmt::Debug for PushTargetRegisterParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushTargetRegisterParams")
            .field("notifier_device_id", &self.notifier_device_id)
            .field("hpke_public_key_b64", &"[REDACTED]")
            .finish()
    }
}

/// 布尔序列化辅助：仅在为 `false` 时跳过序列化，保持旧版或默认状态简洁。
#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// 活跃回合长时间静默无新输出时的软提示载荷（D8）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TurnIdleWarningPayload {
    /// 当前已持续静默的无新输出秒数。
    pub idle_secs: u64,
    /// 宿主首次进入静默提示状态的 Unix 毫秒时间戳。
    pub triggered_at_ms: i64,
}

/// Harness 声明式按需集成来源分类（未知未来值安全收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HarnessIntegrationSource {
    /// 宿主内置插件注册表提供的原生或专用驱动插件。
    BuiltinPlugin,
    /// 用户按需声明式接入的通用 ACP CLI 驱动。
    DeclarativeAcp,
    /// 未知未来来源分类（前向兼容兜底）。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 可按需集成的内置或目录 Harness 条目（自定义 `Debug` 强制脱敏显示名、默认参数与本地探测路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessCatalogEntry {
    /// 目录条目 Harness 稳定标识。
    pub harness_id: String,
    /// 面向界面展示的简明名称。
    pub display_name: String,
    /// 该目录项声明的协议轨道分类。
    #[serde(default)]
    pub driver_track: DriverTrackWire,
    /// 推荐或默认的子命令启动参数列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_args: Vec<String>,
    /// 自动探测到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_program: Option<String>,
    /// 本机是否探测到该可执行程序已安装。
    #[serde(default)]
    pub installed: bool,
    /// 当前是否已集成到本机受管清单。
    #[serde(default)]
    pub integrated: bool,
}

impl fmt::Debug for HarnessCatalogEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessCatalogEntry")
            .field("harness_id", &self.harness_id)
            .field("display_name", &"[REDACTED]")
            .field("driver_track", &self.driver_track)
            .field("default_args_len", &self.default_args.len())
            .field(
                "detected_program",
                &self.detected_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("installed", &self.installed)
            .field("integrated", &self.integrated)
            .finish()
    }
}

/// `harness_reload_env` 重载本机登录环境并平滑换代受影响驱动参数（自定义 `Debug` 强制脱敏）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessReloadEnvParams {
    /// 可选目标 Harness 标识（省略时全量重载所有受影响活跃驱动）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_id: Option<String>,
}

impl fmt::Debug for HarnessReloadEnvParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessReloadEnvParams")
            .field(
                "harness_id",
                &self.harness_id.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// `harness_reload_env` 重载本机登录环境响应载荷（自定义 `Debug` 强制脱敏驱动列表与环境变量）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessReloadEnvResult {
    /// 重载后的登录环境快照单调修订号。
    pub env_revision: u64,
    /// 本次生效检索 `PATH` 条目数量（不含任何环境变量原文）。
    pub path_entries_count: u32,
    /// 本次受影响并触发平滑换代的 Harness 标识列表。
    #[serde(default)]
    pub reloaded_harness_ids: Vec<String>,
    /// 环境重载完成时的 Unix 毫秒时间戳。
    pub reloaded_at_ms: i64,
}

impl fmt::Debug for HarnessReloadEnvResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessReloadEnvResult")
            .field("env_revision", &self.env_revision)
            .field("path_entries_count", &self.path_entries_count)
            .field("reloaded_harness_count", &self.reloaded_harness_ids.len())
            .field("reloaded_at_ms", &self.reloaded_at_ms)
            .finish()
    }
}

/// `harness_config_remove` 按需移除声明式 Harness 集成参数（自定义 `Debug` 强制脱敏目标标识）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigRemoveParams {
    /// 待移除的目标 Harness 标识。
    pub harness_id: String,
}

impl fmt::Debug for HarnessConfigRemoveParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigRemoveParams")
            .field("harness_id", &"[REDACTED]")
            .finish()
    }
}

/// `harness_config_remove` 按需移除结果载荷（自定义 `Debug` 强制脱敏目标标识）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigRemoveResult {
    /// 请求移除的目标 Harness 标识。
    pub harness_id: String,
    /// 本次是否实际从受管集成清单移除该条目。
    pub removed: bool,
}

impl fmt::Debug for HarnessConfigRemoveResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigRemoveResult")
            .field("harness_id", &"[REDACTED]")
            .field("removed", &self.removed)
            .finish()
    }
}

/// `harness_config_update` 更新或按需新增本地 Harness 运行配置参数（仅本机管理/所有者授权可用；自定义 `Debug` 强制脱敏路径、显示名与启动参数）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigUpdateParams {
    /// 目标 Harness 标识（如 `codex`、`pi`、`agy` 或自定义声明式 ACP 标识）。
    pub harness_id: String,
    /// 是否允许在该节点启用该 Harness。
    pub enabled: bool,
    /// 可选自定义原生可执行文件路径（空字符串将被宿主归一化为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 可选默认权限模式标识（空字符串将被宿主归一化为 `None`；非空时须属于目标驱动真实声明的 `permissionModes`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 可选声明式显示名称（省略时保留既有名称或回退标识）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 可选声明式自定义启动参数列表（`Some(vec![])` 显式清空，`None` 保持既有值）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_args: Option<Vec<String>>,
    /// 可选集成来源分类声明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HarnessIntegrationSource>,
}

impl fmt::Debug for HarnessConfigUpdateParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessConfigUpdateParams")
            .field("harness_id", &self.harness_id)
            .field("enabled", &self.enabled)
            .field(
                "custom_program",
                &self.custom_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("default_permission_mode", &self.default_permission_mode)
            .field(
                "display_name",
                &self.display_name.as_ref().map(|_| "[REDACTED]"),
            )
            .field("custom_args_len", &self.custom_args.as_ref().map(Vec::len))
            .field("source", &self.source)
            .finish()
    }
}

/// `storage_compact_cold` 显式无损 L1 冷态过程条目瘦身指令参数。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageCompactColdParams {
    /// 已归档会话的最小归档留存天数（省略或 `0` 表示立即折叠全部符合条件已归档会话）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_min_age_days: Option<u32>,
    /// 已完结子代理的最小完结留存天数（省略或 `0` 表示立即折叠全部已完结子代理过程条目）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_min_age_days: Option<u32>,
}

/// 存储软水位告警类型（纯提示，绝不触发自动淘汰；未知未来值安全收口至 `Unknown`）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StorageSoftWarningKind {
    /// Auriga 托管总占用超过配置的软水位阈值。
    SnapshotExceedsSoftLimit,
    /// 数据目录所在磁盘卷可用余量低于配置阈值。
    DiskLowSpace,
    /// 未知未来软水位告警类型（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 存储软水位纯提示性告警条目。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageSoftWarning {
    /// 告警分类。
    pub kind: StorageSoftWarningKind,
    /// 触发对比的配置阈值（字节）。
    pub threshold_bytes: u64,
    /// 当前实际观测值（字节）。
    pub actual_bytes: u64,
    /// 面向用户展示的脱敏提示文案。
    pub message: String,
}

/// 已知外部 Harness 原生目录只读参考体积统计条目。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NativeHarnessStorageRef {
    /// 外部 Harness 标识（如 `"codex"`、`"pi"`）。
    pub harness_id: String,
    /// 本机可读展示路径（`RemoteClient` 远程视角强制脱敏为 `None`）。
    #[serde(default)]
    pub display_path: Option<String>,
    /// 统计得到的目录字节占用总和。
    pub byte_len: u64,
    /// 统计扫描到的文件总数。
    pub file_count: u64,
    /// 是否因触及深度或条目数安全上限而提前截断。
    pub truncated: bool,
}

/// `storage_stats` 只读存储拆解账单响应载荷。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageStatsResult {
    /// `control.db` 主库文件字节数。
    pub control_db_bytes: u64,
    /// `transcript.db` 主库文件字节数。
    pub transcript_db_bytes: u64,
    /// `transcript.db-wal` 侧车文件字节数。
    pub transcript_wal_bytes: u64,
    /// SQLite 有效数据页字节总和。
    pub transcript_used_bytes: u64,
    /// SQLite Freelist 空闲页字节总和。
    pub transcript_freelist_bytes: u64,
    /// SQLite Freelist 空闲页数量。
    pub transcript_freelist_pages: u64,
    /// SQLite 总页数。
    pub transcript_page_count: u64,
    /// SQLite 单页大小（字节）。
    pub transcript_page_size: u64,
    /// 子代理时间线条目原始逻辑占用字节总和。
    pub subagent_events_bytes: u64,
    /// 子代理时间线条目占全库时间线比例（万分比 `0..=10000`）。
    pub subagent_share_bps: u32,
    /// `blobs/` 四分类记录字节总和。
    pub blobs_total_bytes: u64,
    /// 持久上行附件占用字节数。
    pub blobs_attachments_bytes: u64,
    /// 提取去重后的内联光栅图（`cm-*`）占用字节数。
    pub blobs_inline_media_bytes: u64,
    /// 外置 Zstd 压缩正文（`tz-*`）占用字节数。
    pub blobs_offloaded_text_bytes: u64,
    /// 未认领转正的临时附件占用字节数。
    pub blobs_ephemeral_bytes: u64,
    /// Auriga 托管总占用字节数。
    pub auriga_managed_total_bytes: u64,
    /// 数据目录所在磁盘卷当前可用剩余空间（字节；探测不可用时为 `None`）。
    #[serde(default)]
    pub disk_available_bytes: Option<u64>,
    /// 已知外部 Harness 原生目录只读参考统计列表。
    pub native_harness_dirs: Vec<NativeHarnessStorageRef>,
    /// 当前触发的纯提示性软水位告警列表。
    pub soft_warnings: Vec<StorageSoftWarning>,
    /// 待冷态折叠的候选已归档会话数量。
    pub eligible_archived_sessions: u64,
    /// 待冷态折叠的候选已完结子代理作用域数量。
    pub eligible_settled_subagents: u64,
    /// 全库已完成 L1 冷态折叠的条目总数。
    pub already_compacted_items: u64,
    /// 当前是否开启后台自动冷态折叠。
    pub auto_compact_enabled: bool,
}

/// `storage_compact_cold` L1 冷态无损瘦身响应载荷。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StorageCompactColdResult {
    /// 本轮被折叠的过程条目总数。
    pub compacted_items: u64,
    /// 本轮发生折叠的根会话总数。
    pub compacted_sessions: u64,
    /// 本轮被折叠的独立子代理作用域数量。
    pub compacted_subagents: u64,
    /// 逻辑文本折叠释放的字节差值累计。
    pub freed_logical_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 物理字节总和。
    pub freed_blob_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 文件个数。
    pub freed_blob_files: u64,
    /// 因仍处于活跃脏状态而被安全跳过的根会话数量。
    pub skipped_active_sessions: u64,
    /// 本轮有界增量真空回收释放的空闲页数。
    pub vacuum_reclaimed_pages: u32,
}

pub const FEATURE_READ_ONLY_EXTENSIONS_V1: &str = "read_only_extensions_v1";
#[derive(Clone, Copy, Hash, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExtensionKind {
    TurnCompleted,
    TurnFailed,
    ApprovalPending,
}
#[derive(Clone, Copy, Hash, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExtensionOp {
    Status,
    Enable,
    Disable,
    Grant,
    Revoke,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommand {
    pub node_id: String,
    pub extension_id: String,
    pub operation: ExtensionOp,
    #[cfg_attr(test, ts(optional = nullable))]
    pub kind: Option<ExtensionKind>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStatus {
    pub extension_id: String,
    pub version: String,
    pub subscriptions: Vec<ExtensionKind>,
    pub enabled: bool,
    pub grants: Vec<ExtensionKind>,
    pub pending: u32,
    pub received: u32,
    pub failures: u32,
    pub enqueue_errors: u32,
}
/// 首批强类型宿主管控与单会话指令联合（`action` 为判别字段，见 ADR-0008）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "action", content = "payload", rename_all = "snake_case")]
pub enum CommandPayload {
    ReadOnlyExtension(ExtensionCommand),
    /// 查询宿主实时概要状态。
    HostStatus(EmptyCommandParams),
    /// 请求宿主执行确定性五步停机。
    HostShutdown(EmptyCommandParams),
    /// 执行宿主脱敏环境诊断。
    HostDoctor(EmptyCommandParams),
    /// 在已注册工作区创建新会话。
    SessionCreate(SessionCreateParams),
    /// 重命名指定会话标题（支持 `None` 恢复默认标题）。
    SessionRename(SessionRenameParams),
    /// 动态更新会话运行期模型或权限模式配置。
    SessionConfigUpdate(SessionConfigUpdateParams),
    /// 向指定会话提交用户输入。
    SessionPrompt(SessionPromptParams),
    /// 请求取消指定会话当前运行中任务。
    SessionCancel(SessionCancelParams),
    /// 对待决权限审批提交唯一裁决。
    ApprovalDecide(ApprovalDecideParams),
    /// 对待决多子题结构化提问卡或网页授权确认卡提交回答、完成确认或显式跳过。
    ElicitationRespond(ElicitationRespondParams),
    /// 触发本机默认浏览器打开待决 `Url` 模式外部授权链接（仅本机 `LocalOwner` 可用）。
    ElicitationOpenUrl(ElicitationOpenUrlParams),
    /// 显式释放未转正的临时上传 `Blob` 租约。
    BlobLeaseRelease(BlobLeaseReleaseParams),
    /// 只读查询会话关联工作区的文件树与 Git 变更统计列表（零进程拉起）。
    WorkspaceFilesList(WorkspaceFilesListParams),
    /// 只读读取会话关联工作区文件源码（`<= 128 KiB` 内联，`<= 512 KiB` 转只读 Blob 旁路，零进程拉起）。
    WorkspaceReadFile(WorkspaceReadFileParams),
    /// 受控只读浏览宿主机直接子目录列表与 `.git` 标记（零文件内容读取、零进程拉起，需会话写权限）。
    HostListDirectories(HostListDirectoriesParams),
    /// 在指定已存在宿主机父目录下创建单层子目录（非递归原子创建、需会话写权限）。
    HostCreateDirectory(HostCreateDirectoryParams),
    /// 只读分页查询展示快照库的主/子会话历史时间线（零进程拉起）。
    SessionHistoryPage(SessionHistoryPageParams),
    /// 只读查询目标主会话（或嵌套子会话）的子 Agent 委派侧表索引（零进程拉起）。
    SessionSubagentsList(SessionSubagentsListParams),
    /// 只读查询已登记会话摘要列表（支持归档筛选，零进程拉起）。
    SessionList(SessionListParams),
    /// 切换指定会话归档状态（零进程拉起）。
    SessionArchive(SessionArchiveParams),
    /// 彻底硬删除指定会话（停进程、通知订阅关闭、排空清理展示快照及 `Blob`、删除控制面会话并尽力原生删除）。
    SessionDeleteHard(SessionDeleteHardParams),
    /// 零副作用只读列举指定工作区下的外部原生会话。
    ExternalSessionsList(ExternalSessionsListParams),
    /// 零副作用只读预览指定外部原生会话内容。
    ExternalSessionPreview(ExternalSessionPreviewParams),
    /// 自动登记（若未登记）并恢复或提示外部原生会话。
    ExternalSessionPrompt(ExternalSessionPromptParams),
    /// 由宿主在线写线程生成 `control.db` 一致性备份封包。
    HostBackupCreate(HostBackupCreateParams),
    /// 查询可信与已撤销设备列表及离线篡改告警计数。
    DeviceList(EmptyCommandParams),
    /// 批准新设备配对或重配对已有设备（推进代际并触发旧连接断连）。
    DeviceApprove(DeviceApproveParams),
    /// 撤销指定已配对设备并广播断连。
    DeviceRevoke(DeviceRevokeParams),
    /// 查询远程纯协议网关实时运行状态（仅本机管理/所有者授权可用）。
    RemoteStatus(EmptyCommandParams),
    /// 热开启 Direct TLS 1.3 纯协议远程网关（仅本机管理/所有者授权可用）。
    RemoteEnable(RemoteEnableParams),
    /// 热关闭远程网关并排空释放端口（仅本机管理/所有者授权可用）。
    RemoteDisable(EmptyCommandParams),
    /// 签发短期 2A 在线配对窗口码（仅本机管理/所有者授权可用）。
    RemotePairingCode(RemotePairingCodeParams),
    /// 查询当前未过期待审在线配对请求列表（仅本机管理/所有者授权可用）。
    PairingRequestsList(EmptyCommandParams),
    /// 本机管理端核对指纹后批准或拒绝指定在线待审配对请求（仅本机管理/所有者授权可用）。
    PairingRequestDecide(PairingRequestDecideParams),
    /// 移动客户端（`RemoteClient`）为自身自助登记/覆盖 HPKE 推送目标（绑定所属 `notifier` 中继）。
    PushTargetRegister(PushTargetRegisterParams),
    /// 移动客户端（`RemoteClient`）自助注销自身的 HPKE 推送目标绑定。
    PushTargetUnregister(EmptyCommandParams),
    /// 查询节点内置与声明式按需集成 Harness 配置、可添加目录与能力状态（`LocalOwner`/`LocalAdmin` 返回完整路径与参数，`RemoteClient` 脱敏隐匿本地路径与 `customArgs`，`RemoteNotifier` 拒绝）。
    HarnessConfigList(EmptyCommandParams),
    /// 更新或新增本机节点指定 Harness 运行配置（仅本机管理/所有者授权可用）。
    HarnessConfigUpdate(HarnessConfigUpdateParams),
    /// 从本机受管清单按需移除声明式 Harness 集成项（仅本机管理/所有者授权可用）。
    HarnessConfigRemove(HarnessConfigRemoveParams),
    /// 显式重新采集本机登录环境快照并对受影响活跃驱动触发平滑换代（仅本机管理/所有者授权可用）。
    HarnessReloadEnv(HarnessReloadEnvParams),
    /// 只读查询节点存储拆解账单与软水位提示（对 `RemoteClient` 自动脱敏隐匿宿主机本地路径）。
    StorageStats(EmptyCommandParams),
    /// 触发无损 L1 冷态过程条目折叠与独占 `tz-*` 清理（豁免全部主对话与图像附件）。
    StorageCompactCold(StorageCompactColdParams),
    /// 向活跃执行中的原生回合发送实时插话纠偏。
    SessionSteer(SessionSteerParams),
    /// 从现有会话的原生线程派生独立新逻辑与原生会话。
    SessionFork(SessionForkParams),
    /// 回退指定会话持久化对话历史至指定轮次边界（不修改本地工作区磁盘文件）。
    SessionRevert(SessionRevertParams),
    /// 启动原生内联代码审查回合。
    SessionReview(SessionReviewParams),
}

/// 宿主实时概要状态快照（供 `host_status` 响应与 `WatchTopic::HostStatus` 共用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostStatusSnapshot {
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 当前通信协议主版本号。
    pub protocol_version: u32,
    /// 当前宿主产品语义版本号。
    pub product_version: String,
    /// 当前活跃主会话数量。
    pub active_sessions: u32,
    /// 远程网关热插拔开启状态。
    pub remote_gateway_enabled: bool,
    /// 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_fingerprint: Option<String>,
    /// 节点身份私钥保护级别（缺省为 `Unknown`）。
    #[serde(default)]
    pub key_protection: KeyProtectionLevel,
    /// 启动加载信任账本时检出的离线篡改或损坏记录数（未清除前持续上报）。
    #[serde(default)]
    pub trust_tampered_count: u32,
    /// 当前远程网关实际监听地址（仅远程网关开启时提供，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_listen_addr: Option<String>,
    /// 当前活跃远程 TLS 叶证书 SPKI SHA-256 指纹（仅远程网关开启时提供，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_tls_spki_fingerprint: Option<String>,
    /// 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
    #[serde(default)]
    pub effective_log_level: HostLogLevel,
    /// 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    #[serde(default)]
    pub log_level_elevated: bool,
}

/// 简单受理型指令统一确认载荷。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EmptyCommandAck {
    /// 指令是否已被宿主受理。
    pub accepted: bool,
}

/// 单个内置 Harness 的脱敏健康诊断明细。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessDoctorEntry {
    /// Harness 标识（如 `codex`、`pi`、`agy`）。
    pub harness_id: String,
    /// 是否已在本地节点配置中启用。
    pub enabled: bool,
    /// 是否探测到可用的原生可执行程序。
    pub binary_found: bool,
    /// 探测到的可执行路径（不含任意环境变量值或密钥）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    /// 可选 ACP 握手探针结果（未执行探针时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_probe_ok: Option<bool>,
    /// 可选脱敏版本或对端 `agentInfo` 摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_summary: Option<String>,
    /// 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
}

/// 单个 Harness 的运行配置、探测路径与能力视图（对 `RemoteClient` 自动脱敏隐匿本地物理路径与 `customArgs`；自定义 `Debug` 强制脱敏）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessRuntimeConfigItem {
    /// Harness 标识。
    pub harness_id: String,
    /// 是否启用。
    pub enabled: bool,
    /// 管理员显式配置的自定义原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 自动探测（环境变量注册表或 `PATH`）到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_program: Option<String>,
    /// 管理员为该 Harness 显式配置的默认权限模式标识（未配置时为 `None`，新建会话回退 `capabilities.default_permission_mode`；非敏感策略字段，对 `RemoteClient` 只读可见）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
    /// 可选界面展示名称（向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 自定义启动参数列表（对 `RemoteClient` 恒为空；向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_args: Vec<String>,
    /// 可选集成来源分类（向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HarnessIntegrationSource>,
    /// 是否允许通过 `harness_config_remove` 从已集成清单移除（缺省为 `false` 并在序列化时省略）。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub removable: bool,
}

impl fmt::Debug for HarnessRuntimeConfigItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessRuntimeConfigItem")
            .field("harness_id", &self.harness_id)
            .field("enabled", &self.enabled)
            .field(
                "custom_program",
                &self.custom_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "detected_program",
                &self.detected_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("default_permission_mode", &self.default_permission_mode)
            .field("capabilities", &self.capabilities)
            .field(
                "display_name",
                &self.display_name.as_ref().map(|_| "[REDACTED]"),
            )
            .field("custom_args_len", &self.custom_args.len())
            .field("source", &self.source)
            .field("removable", &self.removable)
            .finish()
    }
}

/// `harness_config_list` 查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigListResult {
    /// 本机节点受管 Harness 运行配置与能力视图列表。
    pub harnesses: Vec<HarnessRuntimeConfigItem>,
    /// 可按需添加到本机受管清单的内置或推荐驱动目录（向后兼容旧版样本，为空时省略）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_catalog: Vec<HarnessCatalogEntry>,
}

/// `host_doctor` 返回的脱敏环境诊断概要。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct HostDoctorSummary {
    /// 操作系统名称。
    pub os: String,
    /// 处理器架构。
    pub arch: String,
    /// 宿主应用数据目录与独占锁检查是否就绪。
    pub data_dir_ok: bool,
    /// 生效检索 `PATH` 条目数量（不含任何环境变量值）。
    pub path_entries_count: u32,
    /// 操作系统密钥环/安全硬件是否可用。
    pub keyring_available: bool,
    /// 节点身份私钥保护级别（缺省为 `Unknown`）。
    #[serde(default)]
    pub key_protection: KeyProtectionLevel,
    /// 当前节点密钥是否处于降级文件保护状态。
    #[serde(default)]
    pub key_degraded: bool,
    /// 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_fingerprint: Option<String>,
    /// 信任账本启动校验发现的篡改或无效签名记录计数。
    #[serde(default)]
    pub trust_tampered_count: u32,
    /// 内置 Harness（`codex`/`pi`/`agy`）的脱敏诊断与能力明细（向后兼容旧版样本）。
    #[serde(default)]
    pub harnesses: Vec<HarnessDoctorEntry>,
    /// 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
    #[serde(default)]
    pub effective_log_level: HostLogLevel,
    /// 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    #[serde(default)]
    pub log_level_elevated: bool,
}

/// `session_create` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionCreatedResult {
    /// 宿主分配的新会话标识。
    pub session_id: String,
    /// 会话初始时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 该会话所绑定驱动的实时能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
}

/// `session_steer` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSteeredResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 当前活跃平台 `Run` 标识。
    pub run_id: String,
    /// 接受本次插话的原生回合标识。
    pub turn_id: String,
}

/// `session_fork` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionForkedResult {
    /// 源逻辑会话标识。
    pub source_session_id: String,
    /// 新建派生逻辑会话标识。
    pub forked_session_id: String,
    /// 派生新会话初始时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
}

/// `session_revert` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRevertedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 回退后同步推进的新时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 已回退保留边界轮次索引（`< reverted_to_turn_index` 均保留）。
    pub reverted_to_turn_index: u32,
    /// 明确声明本地工作区磁盘文件保持原样未改动。
    pub filesystem_unchanged: bool,
}

/// `session_review` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionReviewStartedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 为本次审查回合分配的平台 `Run` 标识。
    pub run_id: String,
    /// 会话当前时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
}

/// `session_prompt` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionPromptAcceptedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 宿主关联的平台 `Run` 标识。
    pub run_id: String,
}

/// `approval_decide` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecidedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 已裁决的权限审批标识。
    pub approval_id: String,
    /// 裁决是否已被控制面唯一受理应用。
    pub applied: bool,
}

/// `session_history_page` 只读历史分页查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionHistoryPageResult {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 实际命中的快照时间线代际（无快照时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 所查询的子会话作用域标识（主会话查询为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 当前页内始终按时间正序排列的历史条目列表。
    pub items: Vec<TimelineHistoryItem>,
    /// 下一页轮次游标（无更多页时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor_turn: Option<u32>,
    /// 当前查询快照代际中已确定落盘的最大 `eventSeq`（无已落盘记录时为 `0`）。
    pub persisted_watermark_seq: u64,
    /// 当前快照代际内是否发生过持久化写入缺口。
    pub has_write_gap: bool,
}

/// `session_subagents_list` 只读子 Agent 侧表查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSubagentsListResult {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 实际命中的快照时间线代际（无快照时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 匹配父作用域的子 Agent 委派侧表索引条目（按 `parent_anchor_seq` 升序排列）。
    pub subagents: Vec<SubagentIndexEntry>,
}

/// `session_list` 会话列表查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionListResult {
    /// 会话摘要列表。
    pub sessions: Vec<SessionSummary>,
}

/// `session_archive` 会话归档状态切换响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionArchivedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 更新后的归档状态。
    pub archived: bool,
}

/// `session_delete_hard` 彻底硬删除响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionDeletedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 本地会话记录与快照是否已删除。
    pub deleted: bool,
    /// 是否尝试调用底层原生 `session/delete`。
    pub native_delete_attempted: bool,
    /// 底层原生 `session/delete` 是否成功（不支持或失败时为 `false`，不阻断本地清理）。
    pub native_delete_succeeded: bool,
}

/// 外部原生会话摘要条目（零落库只读列举）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalNativeSessionSummary {
    /// Harness 原生会话标识。
    pub native_session_id: String,
    /// 规范化工作区物理路径。
    pub workspace_path: String,
    /// Harness 配置标识。
    pub harness_id: String,
    /// 可选原生标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 可选最近更新时间字符串。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// 若已登记到 Auriga 控制面则回填对应逻辑 `sessionId`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_session_id: Option<String>,
}

/// `external_sessions_list` 外部原生会话列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionsListResult {
    /// 外部原生会话列表。
    pub sessions: Vec<ExternalNativeSessionSummary>,
    /// 下一页分页游标（无更多页时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// 外部原生会话只读预览条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalPreviewItem {
    /// 原子时间线条目类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本内容。
    pub text: String,
    /// 条目是否已完结。
    pub is_complete: bool,
    /// 可选归属子 Agent 会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// `external_session_preview` 只读预览响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPreviewResult {
    /// 原生会话标识。
    pub native_session_id: String,
    /// 从原生 `session/load` 重放聚合的只读预览条目列表。
    pub items: Vec<ExternalPreviewItem>,
    /// 是否因单条文本截断或单帧总字节/条数预算上限而截断预览内容。
    #[serde(default)]
    pub truncated: bool,
}

/// `external_session_prompt` 自动登记与恢复/提示响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPromptResult {
    /// 绑定或复用的宿主逻辑会话标识。
    pub session_id: String,
    /// 当前会话时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 若提交了提示词则返回关联的平台 `Run` 标识；仅恢复唤醒时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// 是否由本次调用首次自动登记入 `control.db`。
    pub newly_registered: bool,
}

/// `host_backup_create` 一致性备份创建响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostBackupCreatedResult {
    /// 生成的备份封包输出路径。
    pub output_path: String,
    /// 源节点权威标识。
    pub node_id: String,
    /// 源节点身份密钥指纹。
    pub identity_fingerprint: String,
    /// `control.db` 结构版本号。
    pub control_schema_version: u32,
    /// 一致性 `control.db` 负载 SHA-256 十六进制摘要。
    pub control_db_sha256: String,
    /// 生成的完整备份封包字节长度。
    pub byte_len: u64,
}

/// `device_list` 查询已配对设备列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceListResult {
    /// 已载入并完成验签（或运行期已批准）的设备摘要列表。
    pub devices: Vec<PairedDeviceSummary>,
    /// 启动加载信任账本时检出的篡改或无效签名记录计数。
    pub tampered_record_count: u32,
}

/// `device_revoke` 设备撤销操作响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevokeResult {
    /// 目标设备标识。
    pub device_id: String,
    /// 本次调用是否实际撤销了一台此前未撤销的设备。
    pub revoked: bool,
    /// 撤销生效后的新认证代际（仅当 `revoked == true` 时提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_generation: Option<u64>,
}

/// `remote_status` / `remote_enable` / `remote_disable` 共用的远程网关运行状态结果载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemoteGatewayStatusResult {
    /// 远程网关是否处于开启监听状态。
    pub enabled: bool,
    /// 当前监听地址（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    /// 当前 TLS 证书供应模式（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_mode: Option<RemoteTlsProvisioningModeWire>,
    /// 当前活跃 TLS 叶证书 SPKI SHA-256 64 位十六进制指纹（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_spki_fingerprint: Option<String>,
    /// 当前活跃远程传输连接数。
    pub active_remote_connections: u32,
    /// 当前未过期的短期配对窗口数。
    pub active_pairing_windows: u32,
}

/// `remote_pairing_code` 返回的短期 2A 在线配对码结果（`Debug` 强制脱敏隐匿配对码与令牌原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingCodeResult {
    /// 完整 `auriga-pair:v1:...` 配对码字符串（严禁写入日志或调试文本）。
    pub pairing_code: String,
    /// 短期高熵配对令牌原文（严禁写入日志或调试文本）。
    pub pairing_token: String,
    /// 对外通告的 HTTPS 访问地址。
    pub advertise_url: String,
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 绑定当前活跃 TLS 证书的 SPKI SHA-256 指纹。
    pub tls_spki_fingerprint: String,
    /// 配对窗口到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

impl fmt::Debug for RemotePairingCodeResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemotePairingCodeResult")
            .field("pairing_code", &"[REDACTED]")
            .field("pairing_token", &"[REDACTED]")
            .field("advertise_url", &self.advertise_url)
            .field("node_id", &self.node_id)
            .field("tls_spki_fingerprint", &self.tls_spki_fingerprint)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// 在线待审配对请求摘要条目（严禁携带任何 `pollToken` 或 `pairingToken`）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PendingPairingRequestSummary {
    /// 待审请求唯一标识。
    pub request_id: String,
    /// 申请配对的设备标识。
    pub device_id: String,
    /// 申请授予的远程角色。
    pub role: RemotePeerRole,
    /// 设备提交的 P-256 公钥 SHA-256 64 位小写十六进制指纹。
    pub public_key_fingerprint: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 提交请求时的 Unix 毫秒时间戳。
    pub created_at_ms: i64,
    /// 请求过期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// `pairing_requests_list` 查询待审配对请求列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestsListResult {
    /// 当前待审配对请求列表。
    pub requests: Vec<PendingPairingRequestSummary>,
}

/// `pairing_request_decide` 审批待审配对请求响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestDecidedResult {
    /// 已裁决的请求标识。
    pub request_id: String,
    /// 裁决后的请求终态。
    pub status: PairingRequestStatusWire,
    /// 当批准生效时返回已落库的信任设备摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_device: Option<PairedDeviceSummary>,
}

/// `push_target_register` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetRegisteredResult {
    /// 宿主通过密码学安全随机源签发的随机不透明推送路由标识（`pt_<32 位十六进制>`）。
    pub push_target_id: String,
    /// 绑定受理投递的中继设备标识。
    pub notifier_device_id: String,
    /// 绑定写入完成时的 Unix 毫秒时间戳。
    pub updated_at_ms: i64,
}

/// `push_target_unregister` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetUnregisteredResult {
    /// 本次注销是否实际移除了先前存在的推送绑定。
    pub removed: bool,
    /// 若实际移除了绑定，返回被注销的原 `pushTargetId`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_target_id: Option<String>,
}

/// 强类型指令成功结果联合（与 [`CommandPayload`] 一一对应）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "action", content = "data", rename_all = "snake_case")]
pub enum CommandResponse {
    ReadOnlyExtension(ExtensionStatus),
    /// `host_status` 响应。
    HostStatus(HostStatusSnapshot),
    /// `host_shutdown` 响应。
    HostShutdown(EmptyCommandAck),
    /// `host_doctor` 响应。
    HostDoctor(HostDoctorSummary),
    /// `session_create` 响应。
    SessionCreate(SessionCreatedResult),
    /// `session_rename` 响应。
    SessionRename(SessionSummary),
    /// `session_config_update` 响应。
    SessionConfigUpdate(SessionSummary),
    /// `session_prompt` 响应。
    SessionPrompt(SessionPromptAcceptedResult),
    /// `session_cancel` 响应。
    SessionCancel(EmptyCommandAck),
    /// `approval_decide` 响应。
    ApprovalDecide(ApprovalDecidedResult),
    /// `elicitation_respond` 响应。
    ElicitationRespond(ElicitationRespondedResult),
    /// `elicitation_open_url` 响应。
    ElicitationOpenUrl(ElicitationOpenUrlResult),
    /// `blob_lease_release` 响应。
    BlobLeaseRelease(EmptyCommandAck),
    /// `workspace_files_list` 只读工作区文件列表响应。
    WorkspaceFilesList(WorkspaceFilesListResult),
    /// `workspace_read_file` 只读工作区文件源码混合响应。
    WorkspaceReadFile(WorkspaceReadFileResult),
    /// `host_list_directories` 受控宿主机目录浏览响应。
    HostListDirectories(HostListDirectoriesResult),
    /// `host_create_directory` 受控宿主机单层目录创建响应。
    HostCreateDirectory(HostCreateDirectoryResult),
    /// `session_history_page` 只读历史分页响应。
    SessionHistoryPage(SessionHistoryPageResult),
    /// `session_subagents_list` 只读子 Agent 侧表响应。
    SessionSubagentsList(SessionSubagentsListResult),
    /// `session_list` 会话摘要列表响应。
    SessionList(SessionListResult),
    /// `session_archive` 会话归档状态响应。
    SessionArchive(SessionArchivedResult),
    /// `session_delete_hard` 彻底硬删除响应。
    SessionDeleteHard(SessionDeletedResult),
    /// `external_sessions_list` 外部原生会话列表响应。
    ExternalSessionsList(ExternalSessionsListResult),
    /// `external_session_preview` 外部原生会话预览响应。
    ExternalSessionPreview(ExternalSessionPreviewResult),
    /// `external_session_prompt` 外部原生会话自动登记与恢复响应。
    ExternalSessionPrompt(ExternalSessionPromptResult),
    /// `host_backup_create` 宿主一致性备份创建响应。
    HostBackupCreate(HostBackupCreatedResult),
    /// `device_list` 设备列表查询响应。
    DeviceList(DeviceListResult),
    /// `device_approve` 设备配对/重配对审批响应。
    DeviceApprove(PairedDeviceSummary),
    /// `device_revoke` 设备撤销响应。
    DeviceRevoke(DeviceRevokeResult),
    /// `remote_status` 响应。
    RemoteStatus(RemoteGatewayStatusResult),
    /// `remote_enable` 响应。
    RemoteEnable(RemoteGatewayStatusResult),
    /// `remote_disable` 响应。
    RemoteDisable(RemoteGatewayStatusResult),
    /// `remote_pairing_code` 响应。
    RemotePairingCode(RemotePairingCodeResult),
    /// `pairing_requests_list` 响应。
    PairingRequestsList(PairingRequestsListResult),
    /// `pairing_request_decide` 响应。
    PairingRequestDecide(PairingRequestDecidedResult),
    /// `push_target_register` 响应。
    PushTargetRegister(PushTargetRegisteredResult),
    /// `push_target_unregister` 响应。
    PushTargetUnregister(PushTargetUnregisteredResult),
    /// `harness_config_list` 响应。
    HarnessConfigList(HarnessConfigListResult),
    /// `harness_config_update` 响应。
    HarnessConfigUpdate(HarnessRuntimeConfigItem),
    /// `harness_config_remove` 响应。
    HarnessConfigRemove(HarnessConfigRemoveResult),
    /// `harness_reload_env` 响应。
    HarnessReloadEnv(HarnessReloadEnvResult),
    /// `storage_stats` 存储拆解账单响应。
    StorageStats(StorageStatsResult),
    /// `storage_compact_cold` L1 冷态瘦身响应。
    StorageCompactCold(StorageCompactColdResult),
    /// `session_steer` 活跃插话成功响应。
    SessionSteer(SessionSteeredResult),
    /// `session_fork` 派生独立会话成功响应。
    SessionFork(SessionForkedResult),
    /// `session_revert` 回退换代成功响应。
    SessionRevert(SessionRevertedResult),
    /// `session_review` 启动代码审查回合响应。
    SessionReview(SessionReviewStartedResult),
}

/// 指令执行结果信封（成功返回强类型响应，失败返回公开错误分类与脱敏说明）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// 保持公开指令响应枚举模式匹配稳定，避免引入破坏性的 Box<CommandResponse> 间接层。
#[allow(clippy::large_enum_variant)]
pub enum CommandOutcome {
    /// 指令执行成功。
    Ok {
        /// 强类型响应数据。
        response: CommandResponse,
    },
    /// 指令被拒绝或执行失败。
    Err {
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含内部路径与敏感正文的公开错误描述。
        message: String,
    },
}

/// 订阅 `CursorStream` 时提交的增量游标续接水位。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StreamResumeCursor {
    /// 客户端已持有的时间线代际（仅做相等比较）。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 客户端已应用的最后事件序号。
    pub last_event_seq: u64,
}

/// `Subscribe` 帧订阅目标联合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SubscriptionTarget {
    /// 状态覆盖流。
    Watch {
        /// 目标订阅主题。
        topic: WatchTopic,
    },
    /// 有序时间线或子 Agent 增量流。
    CursorStream {
        /// 目标流标识。
        stream_id: String,
        /// 可选游标续接水位。
        resume_cursor: Option<StreamResumeCursor>,
    },
}

/// 已配对设备摘要条目（用于 `WatchTopic::PairedDevices` 与 `device_list` / `device_approve` 响应）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairedDeviceSummary {
    /// 宿主分配的设备标识。
    pub device_id: String,
    /// 配对审批时登记的远程角色。
    pub role: RemotePeerRole,
    /// 是否已被撤销。
    pub revoked: bool,
    /// 当前认证代际。
    pub auth_generation: u64,
    /// 设备 SPKI 公钥 64 位小写十六进制 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_fingerprint: Option<String>,
    /// 脱敏状态：仅对 `Client` 角色指示是否已配置有效的 HPKE 推送绑定（不含公钥与 `pushTargetId`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_target_configured: Option<bool>,
    /// 脱敏状态：仅对已配置推送绑定的 `Client` 角色显示其委托的中继设备标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_binding_notifier_id: Option<String>,
    /// 脱敏状态：仅对 `Notifier` 角色统计当前委托给该中继的有效客户端推送目标数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_push_target_count: Option<u32>,
}

/// 会话列表摘要条目（用于 `WatchTopic::SessionsSummary`；自定义 `Debug` 强制脱敏隐匿工作区路径、Worktree 路径与标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct SessionSummary {
    /// 会话标识。
    pub session_id: String,
    /// 关联工作区物理路径。
    pub workspace_path: String,
    /// 关联 Harness 配置标识。
    pub harness_id: String,
    /// 可选会话展示标题。
    pub title: Option<String>,
    /// 当前时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 是否存在活跃运行中 `Run`。
    pub is_running: bool,
    /// 待决权限审批数量。
    pub pending_approvals: u32,
    /// 当前共享排队待执行输入数量（兼容旧版缺失时默认为 `0`）。
    #[serde(default)]
    pub queued_inputs: u32,
    /// 会话是否已归档（兼容旧版缺失时默认为 `false`）。
    #[serde(default)]
    pub archived: bool,
    /// 该会话所绑定驱动的实际能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
    /// 当前会话实际生效的模型标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 当前会话实际生效的权限模式标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 当前会话关联的 Git 分支名（非 Git 仓库或未探测时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    /// 该会话是否运行在独立的受管 Git Worktree 隔离目录中。
    #[serde(default)]
    pub is_worktree: bool,
    /// 受管 Git Worktree 隔离目录路径（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    /// 该会话关联的受管 Git Worktree 是否已被回收清理。
    #[serde(default)]
    pub worktree_cleaned: bool,
    /// 活跃回合长时间静默无新输出时的软提示状态（收到任意新输出或回合终结时自动清除为 `None`，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_warning: Option<TurnIdleWarningPayload>,
    /// 当前会话已生效的扩展会话选项快照（向后兼容旧版样本默认空映射）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSummary")
            .field("session_id", &self.session_id)
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("generation", &self.generation)
            .field("is_running", &self.is_running)
            .field("pending_approvals", &self.pending_approvals)
            .field("queued_inputs", &self.queued_inputs)
            .field("archived", &self.archived)
            .field("capabilities", &self.capabilities)
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("git_branch", &self.git_branch)
            .field("is_worktree", &self.is_worktree)
            .field(
                "worktree_path",
                &self.worktree_path.as_ref().map(|_| "[REDACTED]"),
            )
            .field("worktree_cleaned", &self.worktree_cleaned)
            .field("idle_warning", &self.idle_warning)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `WatchUpdate` 帧下发的强类型状态快照联合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "topic", content = "snapshot", rename_all = "snake_case")]
pub enum WatchState {
    /// 宿主运行状态快照。
    HostStatus(HostStatusSnapshot),
    /// 可信设备列表快照。
    PairedDevices(Vec<PairedDeviceSummary>),
    /// 会话摘要列表快照。
    SessionsSummary(Vec<SessionSummary>),
    /// 推送中继提醒信封快照。
    AttentionDigest(Vec<AttentionDigestEnvelope>),
}

/// 会话时间线条目原子类型枚举（跨桌面工作台与外部移动端共享的单一真源）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TimelineItemKind {
    /// 用户提交的提示词条目。
    UserPrompt,
    /// 模型助手生成的消息正文条目。
    AssistantMessage,
    /// 模型推理/思考折叠块条目。
    ReasoningBlock,
    /// 工具调用条目（按稳定条目键原位更新状态）。
    ToolCall,
    /// 派生子 Agent 委派卡片条目。
    SubagentDelegation,
    /// 严格权限审批卡片条目。
    ApprovalCard,
    /// 结构化文件变更 Unified Diff 摘要条目。
    FileDiff,
    /// 单轮与会话累计 Token / Prompt Cache 遥测条目。
    TurnUsage,
    /// 单向只读任务规划清单条目。
    PlanChecklist,
    /// 多子题结构化提问卡条目。
    ElicitationCard,
    /// 只读诊断提示卡条目（如未知反向请求透明提示或危险授权链接拦截提示）。
    DiagnosticNotice,
    /// 未知未来时间线条目类型（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 结构化文件变更类型（保留 `Unknown` 前向兼容兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FileDiffChangeKind {
    /// 新增文件。
    Add,
    /// 删除文件。
    Delete,
    /// 修改或重命名文件。
    Update,
    /// 未知未来变更类型。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 用户提示词生命周期状态（非安全敏感前向兼容枚举）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UserPromptStatus {
    /// 活跃运行期入队成功，但在实际派发给下行 Harness 前因取消、前序失败或停机而被排空。
    CancelledQueued,
    /// 未知未来用户提示词状态（前向兼容兜底）。
    #[serde(other)]
    Unknown,
}

/// 结构化文件变更 Diff 单文件条目（控制流只携带受限预览与只读 `diffBlobId` 指针）。
///
/// 自定义 `Debug` 隐匿文件物理/相对路径与补丁预览正文，防止工作区文件与代码泄露至日志。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileDiffEntry {
    /// 文件相对路径（回合级聚合条目时可为空串）。
    pub path: String,
    /// 文件变更类型。
    #[serde(default)]
    pub kind: FileDiffChangeKind,
    /// 若涉及文件重命名/搬移时的目标路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_path: Option<String>,
    /// 完整原始 Unified Diff 字节长度。
    pub byte_len: u64,
    /// 控制流内联预览（受单文件与单帧字节硬上限安全截断）。
    pub preview: String,
    /// 是否因超出内联预算而被截断（为 `true` 时可通过 `diffBlobId` 按需读取全文）。
    pub truncated: bool,
    /// 关联的只读受管 Diff Blob 标识（`df-*` 前缀，经 `auriga-blob` / 远程 `/blobs` 鉴权读取）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_blob_id: Option<String>,
}

impl fmt::Debug for FileDiffEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileDiffEntry")
            .field("path", &"[REDACTED]")
            .field("kind", &self.kind)
            .field("move_path", &self.move_path.as_ref().map(|_| "[REDACTED]"))
            .field("byte_len", &self.byte_len)
            .field("preview", &"[REDACTED]")
            .field("truncated", &self.truncated)
            .field("diff_blob_id", &self.diff_blob_id)
            .finish()
    }
}

/// 回合或工具条目级结构化文件 Diff 载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileDiffPayload {
    /// 关联的原生条目标识（回合级聚合固定为 `"turn-diff"`）。
    pub item_id: String,
    /// 文件变更明细列表。
    pub files: Vec<FileDiffEntry>,
    /// 本载荷对应的完整原始补丁总字节数。
    pub total_raw_bytes: u64,
}

/// 单轮或累计 Token 与缓存命中明细（契约层统一钳位为非负 `u64`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageBreakdownWire {
    /// 总输入 Token 数。
    pub input_tokens: u64,
    /// 命中 Prompt Cache 的输入 Token 数。
    pub cached_input_tokens: u64,
    /// 写入 Prompt Cache 的输入 Token 数（协议省略时默认 `0`）。
    #[serde(default)]
    pub cache_write_input_tokens: u64,
    /// 输出 Token 数。
    pub output_tokens: u64,
    /// 推理输出 Token 数。
    pub reasoning_output_tokens: u64,
    /// 合计总 Token 数。
    pub total_tokens: u64,
}

/// 单轮与会话累计 Token / Prompt Cache 遥测载荷。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TurnUsagePayload {
    /// 最近一轮采样用量。
    pub last: TokenUsageBreakdownWire,
    /// 当前原生线程累计用量。
    pub total: TokenUsageBreakdownWire,
    /// 模型上下文窗口总容量（可选）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_context_window: Option<u64>,
}
/// 单条结构化对话时间线条目投影模型（单一真源）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineItemModel {
    /// 当前代际内用于原位更新定位的稳定条目键。
    pub item_key: String,
    /// 统一事件定序戳（`anchorSeq` 锁定首次出现位置）。
    pub stamp: TimelineEventStamp,
    /// 所属对话轮次索引（从 0 开始）。
    pub turn_index: u32,
    /// 条目类型。
    pub kind: TimelineItemKind,
    /// 该条目是否已结束流式输出并定稿。
    pub is_complete: bool,
}

/// `CursorStream` 下发的时间线增量载荷（承载文本增量或状态原位更新）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineDelta {
    /// 当前代际内用于原位更新定位的稳定条目键。
    pub item_key: String,
    /// 目标时间线条目原子类型。
    pub kind: TimelineItemKind,
    /// 所属对话轮次索引（从 0 开始）。
    pub turn_index: u32,
    /// 该条目是否已结束流式输出并定稿。
    pub is_complete: bool,
    /// 可选文本增量片段。
    pub text_delta: Option<String>,
    /// 可选归属子 Agent 会话标识（根主会话条目省略为 `None`，兼容旧版）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选派生子 Agent 委派元数据载荷（仅 `SubagentDelegation` 条目携带，兼容旧版省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<SubagentDelegationPayload>,
    /// 可选严格权限审批卡片载荷（非审批卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_card: Option<ApprovalCardPayload>,
    /// 可选结构化文件变更 Diff 载荷（非 Diff 条目省略序列化）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_diff: Option<FileDiffPayload>,
    /// 可选 Token 与 Prompt Cache 遥测载荷（非用量条目省略序列化）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_usage: Option<TurnUsagePayload>,
    /// 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_status: Option<UserPromptStatus>,
    /// 可选单向只读任务规划清单载荷（非任务清单条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_checklist: Option<PlanChecklistPayload>,
    /// 可选多子题结构化提问卡载荷（非提问卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_card: Option<ElicitationCardPayload>,
    /// 可选只读诊断提示卡载荷（非诊断提示条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic_notice: Option<DiagnosticNoticePayload>,
    /// 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at_ms: Option<i64>,
}

/// `CursorStream` 原语的线上有序增量帧。
///
/// 线上 `eventSeq` 严格单调递增但**不保证连续**：积压合并会折叠同锚点的中间事件，
/// 客户端续接时只依赖 `(generation, lastEventSeq)` 水位比较。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CursorStreamFrame<D> {
    /// 流标识（会话时间线或子 Agent 步骤流）。
    pub stream_id: String,
    /// 统一事件定序戳。
    pub stamp: TimelineEventStamp,
    /// 客户端应用该增量时采用的合并语义。
    pub merge_mode: DeltaMergeMode,
    /// 该帧是否由积压窗口内多条增量折叠而成。
    pub coalesced: bool,
    /// 增量载荷。
    pub delta: D,
}

/// 客户端 → 宿主 统一上行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ClientFrame {
    /// 首帧版本与能力握手（远程连接另附设备签名断言）。
    Hello {
        /// 握手声明载荷。
        hello: HelloFrame,
        /// 远程连接提交的设备签名断言（本机连接传 `None`）。
        device_assertion: Option<DeviceAssertion>,
    },
    /// 两级有界幂等强类型控制指令。
    Command {
        /// 客户端生成的幂等请求标识（同键异参返回 `InvalidRequest`）。
        request_id: String,
        /// 强类型指令载荷。
        command: CommandPayload,
    },
    /// 订阅 `Watch` 或 `CursorStream`。
    Subscribe {
        /// 连接内由客户端生成的唯一订阅标识。
        subscription_id: String,
        /// 订阅目标与可选游标。
        target: SubscriptionTarget,
    },
    /// 退订已有订阅。
    Unsubscribe {
        /// 要关闭的订阅标识。
        subscription_id: String,
    },
}

/// 宿主 → 客户端 统一下行控制通道协议帧（以 `type` 为判别字段，见 ADR-0011）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// `StreamDelta` 是高频实时增量主载体，直接内嵌以避免每帧堆分配并保持公开枚举模式匹配稳定。
#[allow(clippy::large_enum_variant)]
pub enum ServerFrame {
    /// 握手准入确认帧。
    Welcome {
        /// 确认详情与授予权限范围。
        welcome: WelcomeFrame,
    },
    /// 与 `Command.requestId` 一一对应的结果帧。
    CommandResult {
        /// 关联请求的幂等标识。
        request_id: String,
        /// 强类型执行结果。
        outcome: CommandOutcome,
    },
    /// `Watch` 状态最新快照覆盖更新帧。
    WatchUpdate {
        /// 关联订阅标识。
        subscription_id: String,
        /// 主题内单调修订号。
        revision: u64,
        /// 最新状态快照。
        state: WatchState,
    },
    /// `CursorStream` 有序时间线增量帧。
    StreamDelta {
        /// 关联订阅标识。
        subscription_id: String,
        /// 增量帧载荷。
        frame: CursorStreamFrame<TimelineDelta>,
    },
    /// 时间线换代重置通知帧。
    StreamReset {
        /// 关联订阅标识。
        subscription_id: String,
        /// 新的不透明时间线代际令牌。
        #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
        generation: TimelineGeneration,
    },
    /// 慢连接待发缓冲触顶降级通知帧。
    StreamLagged {
        /// 关联订阅标识。
        subscription_id: String,
        /// 滞后水位通知。
        notice: StreamLaggedNotice,
    },
    /// 单个订阅请求被拒绝（权限不足或超出单连接并发上限），不影响同连接既有订阅。
    SubscriptionRejected {
        /// 关联订阅标识。
        subscription_id: String,
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含内部路径与敏感正文的公开拒绝说明。
        message: String,
    },
    /// 单个订阅关闭通知帧。
    SubscriptionClosed {
        /// 关联订阅标识。
        subscription_id: String,
        /// 关闭原因。
        reason: SubscriptionCloseReason,
    },
    /// 带明确原因主动断开连接通知帧。
    Goodbye {
        /// 断连原因。
        reason: DisconnectReason,
    },
}

/// 返回产品当前版本号。
#[must_use]
pub const fn product_version() -> &'static str {
    PRODUCT_VERSION
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn g1() -> TimelineGeneration {
        TimelineGeneration::new(0xA1, 1)
    }

    fn stamp1() -> TimelineEventStamp {
        let Ok(s) = TimelineEventStamp::try_new_anchor(g1(), NonZeroU64::MIN) else {
            unreachable!();
        };
        s
    }

    #[test]
    fn version_hello_and_blob_constants_enforce_protocol_gate() {
        assert!(!product_version().is_empty());
        assert_eq!(BLOB_URI_SCHEME, "auriga-blob");
        assert!(BLOB_HTTP_PREFIX.starts_with('/'));
        assert_eq!(MAX_SAFE_TIMELINE_SEQ, 9_007_199_254_740_991);
        assert_eq!(MAX_CONTROL_FRAME_BYTES, 262_144);

        let welcome = WelcomeFrame {
            node_id: "node_test_01".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            product_version: product_version().to_owned(),
            granted_scope: AccessScope::LocalOwner,
            accepted_features: Vec::new(),
        };
        let welcome_json = serde_json::to_value(&welcome).unwrap_or_default();
        assert_eq!(welcome_json["nodeId"], "node_test_01");
        assert_eq!(welcome_json["grantedScope"], "local_owner");

        let valid_hello = HelloFrame::current(ClientKind::LocalWorkbench);
        assert_eq!(valid_hello.validate_version(), Ok(()));

        let mismatch_hello = HelloFrame {
            protocol_version: PROTOCOL_VERSION + 1,
            product_version: "0.2.0".to_owned(),
            client_kind: ClientKind::RemoteSessionClient,
            features: Vec::new(),
        };
        assert_eq!(
            mismatch_hello.validate_version(),
            Err(ContractErrorCategory::ProtocolIncompatible)
        );
    }

    #[test]
    fn remote_peer_roles_never_map_to_local_owner_and_unknown_fails_closed() {
        for role in [RemotePeerRole::Client, RemotePeerRole::Notifier] {
            assert_ne!(role.granted_scope(), Some(AccessScope::LocalOwner));
            assert_ne!(role.granted_scope(), Some(AccessScope::LocalAdmin));
            assert!(
                role.expected_client_kind()
                    .is_some_and(ClientKind::is_known_remote)
            );
        }
        assert_eq!(RemotePeerRole::Unknown.granted_scope(), None);
        assert_eq!(RemotePeerRole::Unknown.expected_client_kind(), None);

        assert!(ClientKind::LocalWorkbench.is_local_only());
        assert!(ClientKind::LocalAdminCli.is_local_only());
        assert!(!ClientKind::Unknown.is_local_only());
        assert!(!ClientKind::Unknown.is_known_remote());
        assert!(!AccessScope::Unknown.is_known());
        assert_eq!(
            RemotePeerRole::Notifier.expected_client_kind(),
            Some(ClientKind::RemoteNotifierRelay)
        );
    }

    #[test]
    fn client_and_server_frames_roundtrip_with_snake_case_discriminators_and_camel_case_fields() {
        let client_frames = vec![
            ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalWorkbench),
                device_assertion: None,
            },
            ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::RemoteSessionClient),
                device_assertion: Some(DeviceAssertion {
                    device_id: "dev-1".to_owned(),
                    compact_jws: "jws-token".to_owned(),
                }),
            },
            ClientFrame::Command {
                request_id: "req-1".to_owned(),
                command: CommandPayload::HostStatus(EmptyCommandParams {}),
            },
            ClientFrame::Command {
                request_id: "req-2".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: "sess-1".to_owned(),
                    text: "hello".to_owned(),
                    attachment_blob_ids: vec!["blob-1".to_owned()],
                    effort: None,
                    turn_options: BTreeMap::new(),
                }),
            },
            ClientFrame::Subscribe {
                subscription_id: "sub-w".to_owned(),
                target: SubscriptionTarget::Watch {
                    topic: WatchTopic::SessionsSummary,
                },
            },
            ClientFrame::Subscribe {
                subscription_id: "sub-s".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: "sess-1".to_owned(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: g1(),
                        last_event_seq: 1,
                    }),
                },
            },
            ClientFrame::Unsubscribe {
                subscription_id: "sub-s".to_owned(),
            },
        ];

        for frame in &client_frames {
            let Ok(val) = serde_json::to_value(frame) else {
                unreachable!("ClientFrame 必须可序列化");
            };
            assert!(val["type"].is_string());
            let Ok(json_str) = serde_json::to_string(frame) else {
                unreachable!();
            };
            let decoded: Result<ClientFrame, _> = serde_json::from_str(&json_str);
            assert_eq!(decoded.ok().as_ref(), Some(frame));
        }

        // 验证命令线格式 camelCase 属性与无客户端 durability/controlEpoch 字段。
        let cmd_json = serde_json::to_value(&client_frames[3]).unwrap_or_default();
        assert_eq!(cmd_json["type"], "command");
        assert_eq!(cmd_json["requestId"], "req-2");
        assert_eq!(cmd_json["command"]["action"], "session_prompt");
        assert_eq!(cmd_json["command"]["payload"]["sessionId"], "sess-1");
        assert!(cmd_json["command"]["payload"]["attachmentBlobIds"].is_array());
        assert!(cmd_json.get("durability").is_none());
        assert!(cmd_json.get("controlEpoch").is_none());
    }

    #[test]
    fn server_frames_roundtrip() {
        let host_snap = HostStatusSnapshot {
            node_id: "node-1".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions: 2,
            remote_gateway_enabled: false,
            identity_fingerprint: None,
            key_protection: KeyProtectionLevel::Unknown,
            trust_tampered_count: 0,
            remote_listen_addr: None,
            remote_tls_spki_fingerprint: None,
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        };
        let server_frames = vec![
            ServerFrame::Welcome {
                welcome: WelcomeFrame {
                    node_id: "node-1".to_owned(),
                    protocol_version: PROTOCOL_VERSION,
                    product_version: PRODUCT_VERSION.to_owned(),
                    granted_scope: AccessScope::LocalOwner,
                    accepted_features: vec![],
                },
            },
            ServerFrame::CommandResult {
                request_id: "req-1".to_owned(),
                outcome: CommandOutcome::Ok {
                    response: CommandResponse::HostStatus(host_snap),
                },
            },
            ServerFrame::CommandResult {
                request_id: "req-err".to_owned(),
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    message: "bad request".to_owned(),
                },
            },
            ServerFrame::StreamDelta {
                subscription_id: "sub-s".to_owned(),
                frame: CursorStreamFrame {
                    stream_id: "sess-1".to_owned(),
                    stamp: stamp1(),
                    merge_mode: DeltaMergeMode::Append,
                    coalesced: false,
                    delta: TimelineDelta {
                        item_key: "msg-1".to_owned(),
                        kind: TimelineItemKind::AssistantMessage,
                        turn_index: 0,
                        is_complete: false,
                        text_delta: Some("hi".to_owned()),
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                },
            },
            ServerFrame::StreamReset {
                subscription_id: "sub-s".to_owned(),
                generation: g1(),
            },
            ServerFrame::StreamLagged {
                subscription_id: "sub-s".to_owned(),
                notice: StreamLaggedNotice {
                    generation: g1(),
                    watermark_event_seq: 9,
                },
            },
            ServerFrame::SubscriptionRejected {
                subscription_id: "sub-rej".to_owned(),
                category: ContractErrorCategory::Unauthorized,
                message: "subscription unauthorized".to_owned(),
            },
            ServerFrame::SubscriptionClosed {
                subscription_id: "sub-s".to_owned(),
                reason: SubscriptionCloseReason::StreamEnded,
            },
            ServerFrame::Goodbye {
                reason: DisconnectReason::HostShutdown,
            },
        ];

        for frame in &server_frames {
            let Ok(val) = serde_json::to_value(frame) else {
                unreachable!("ServerFrame 必须可序列化");
            };
            assert!(val["type"].is_string());
            let Ok(json_str) = serde_json::to_string(frame) else {
                unreachable!();
            };
            let decoded: Result<ServerFrame, _> = serde_json::from_str(&json_str);
            assert_eq!(decoded.ok().as_ref(), Some(frame));
        }
    }

    #[test]
    fn server_watch_update_frames_roundtrip() {
        let host_snap = HostStatusSnapshot {
            node_id: "node-1".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions: 2,
            remote_gateway_enabled: false,
            identity_fingerprint: None,
            key_protection: KeyProtectionLevel::Unknown,
            trust_tampered_count: 0,
            remote_listen_addr: None,
            remote_tls_spki_fingerprint: None,
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        };
        let watch_frames = vec![
            ServerFrame::WatchUpdate {
                subscription_id: "sub-w".to_owned(),
                revision: 5,
                state: WatchState::HostStatus(host_snap),
            },
            ServerFrame::WatchUpdate {
                subscription_id: "sub-d".to_owned(),
                revision: 6,
                state: WatchState::PairedDevices(vec![PairedDeviceSummary {
                    device_id: "phone".to_owned(),
                    role: RemotePeerRole::Client,
                    revoked: false,
                    auth_generation: 1,
                    public_key_fingerprint: None,
                    push_target_configured: None,
                    push_binding_notifier_id: None,
                    bound_push_target_count: None,
                }]),
            },
            ServerFrame::WatchUpdate {
                subscription_id: "sub-ss".to_owned(),
                revision: 7,
                state: WatchState::SessionsSummary(vec![SessionSummary {
                    session_id: "sess-1".to_owned(),
                    workspace_path: "/work".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("Task".to_owned()),
                    generation: g1(),
                    is_running: true,
                    pending_approvals: 0,
                    queued_inputs: 2,
                    archived: false,
                    capabilities: HarnessCapabilities::default(),
                    model: None,
                    permission_mode: None,
                    git_branch: None,
                    is_worktree: false,
                    worktree_path: None,
                    worktree_cleaned: false,
                    idle_warning: None,
                    session_options: BTreeMap::new(),
                }]),
            },
            ServerFrame::WatchUpdate {
                subscription_id: "sub-ad".to_owned(),
                revision: 8,
                state: WatchState::AttentionDigest(vec![AttentionDigestEnvelope {
                    push_target_id: "pt-1".to_owned(),
                    notification_id: "n-1".to_owned(),
                    revision: 1,
                    urgency: AttentionUrgency::Alert,
                    ciphertext: "AAAA".to_owned(),
                }]),
            },
        ];

        for frame in &watch_frames {
            let Ok(json_str) = serde_json::to_string(frame) else {
                unreachable!();
            };
            let decoded: Result<ServerFrame, _> = serde_json::from_str(&json_str);
            assert_eq!(decoded.ok().as_ref(), Some(frame));
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn strongly_typed_commands_cover_all_8_actions_and_reject_unknown_or_invalid() {
        let payloads = vec![
            CommandPayload::HostStatus(EmptyCommandParams {}),
            CommandPayload::HostShutdown(EmptyCommandParams {}),
            CommandPayload::HostDoctor(EmptyCommandParams {}),
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: BTreeMap::new(),
            }),
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: "s1".to_owned(),
                text: "go".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: BTreeMap::new(),
            }),
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: "s1".to_owned(),
            }),
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: "s1".to_owned(),
                approval_id: "appr-1".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: "s1".to_owned(),
                approval_id: "appr-2".to_owned(),
                decision: PermissionDecisionInput::Cancelled,
            }),
            CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
                blob_id: "deadbeef01234567".to_owned(),
            }),
        ];
        for cmd in payloads {
            let raw = serde_json::to_string(&cmd).unwrap_or_default();
            assert_eq!(serde_json::from_str::<CommandPayload>(&raw).ok(), Some(cmd));
        }

        let responses = vec![
            CommandResponse::HostStatus(HostStatusSnapshot {
                node_id: "n1".to_owned(),
                protocol_version: 1,
                product_version: "0.1.0".to_owned(),
                active_sessions: 0,
                remote_gateway_enabled: false,
                identity_fingerprint: None,
                key_protection: KeyProtectionLevel::Unknown,
                trust_tampered_count: 0,
                remote_listen_addr: None,
                remote_tls_spki_fingerprint: None,
                effective_log_level: HostLogLevel::Info,
                log_level_elevated: false,
            }),
            CommandResponse::HostShutdown(EmptyCommandAck { accepted: true }),
            CommandResponse::HostDoctor(HostDoctorSummary {
                os: "windows".to_owned(),
                arch: "x86_64".to_owned(),
                data_dir_ok: true,
                path_entries_count: 5,
                keyring_available: false,
                key_protection: KeyProtectionLevel::Unknown,
                key_degraded: false,
                identity_fingerprint: None,
                trust_tampered_count: 0,
                harnesses: Vec::new(),
                effective_log_level: HostLogLevel::Info,
                log_level_elevated: false,
            }),
            CommandResponse::SessionCreate(SessionCreatedResult {
                session_id: "s1".to_owned(),
                generation: g1(),
                capabilities: HarnessCapabilities::default(),
            }),
            CommandResponse::SessionPrompt(SessionPromptAcceptedResult {
                session_id: "s1".to_owned(),
                run_id: "r1".to_owned(),
            }),
            CommandResponse::SessionCancel(EmptyCommandAck { accepted: true }),
            CommandResponse::ApprovalDecide(ApprovalDecidedResult {
                session_id: "s1".to_owned(),
                approval_id: "appr-1".to_owned(),
                applied: true,
            }),
            CommandResponse::BlobLeaseRelease(EmptyCommandAck { accepted: true }),
        ];
        for resp in responses {
            let outcome = CommandOutcome::Ok { response: resp };
            let raw = serde_json::to_string(&outcome).unwrap_or_default();
            assert_eq!(
                serde_json::from_str::<CommandOutcome>(&raw).ok(),
                Some(outcome)
            );
        }

        // 未知 action、参数缺字段或类型不匹配必须拒绝。
        for bad in [
            r#"{"action":"unknown_action","payload":{}}"#,
            r#"{"action":"session_prompt","payload":{"text":"hi"}}"#,
            r#"{"action":"session_create","payload":{"workspacePath":123,"harnessId":"codex","title":null}}"#,
            r#"{"action":"approval_decide","payload":{"sessionId":"s1","approvalId":"a1","decision":{"outcome":"selected"}}}"#,
            r#"{"action":"blob_lease_release","payload":{}}"#,
        ] {
            assert!(
                serde_json::from_str::<CommandPayload>(bad).is_err(),
                "非法指令必须拒绝：{bad}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_009_approval_card_wire_lexical_fidelity_and_v1_backwards_compatibility() {
        let pending_card = ApprovalCardPayload {
            approval_id: "appr-42".to_owned(),
            tool_call_id: "tc-9".to_owned(),
            tool_name: "shell.exec".to_owned(),
            status: ApprovalCardStatus::Pending,
            selected_option_id: None,
            options: vec![
                PermissionOptionWire {
                    option_id: "allow_once".to_owned(),
                    option_id_raw_json: "\"allow_once\"".to_owned(),
                    label: Some("允许一次".to_owned()),
                    kind: Some("allow_once".to_owned()),
                    raw_json: r#"{"optionId":"allow_once","name":"允许一次","kind":"allow_once","extra":{"scope":"turn"}}"#.to_owned(),
                },
                PermissionOptionWire {
                    option_id: "42".to_owned(),
                    option_id_raw_json: "42".to_owned(),
                    label: None,
                    kind: None,
                    raw_json: r#"{"optionId":42,"custom":true}"#.to_owned(),
                },
            ],
            subagent_session_id: None,
        };
        let pending_delta = TimelineDelta {
            item_key: "approval:appr-42".to_owned(),
            kind: TimelineItemKind::ApprovalCard,
            turn_index: 1,
            is_complete: false,
            text_delta: Some("请求执行命令".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: Some(pending_card),
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let pending_json = serde_json::to_string(&pending_delta).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(&pending_json).ok(),
            Some(pending_delta)
        );

        let complete_delta = TimelineDelta {
            item_key: "approval:appr-42".to_owned(),
            kind: TimelineItemKind::ApprovalCard,
            turn_index: 1,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: Some(ApprovalCardPayload {
                approval_id: "appr-42".to_owned(),
                tool_call_id: "tc-9".to_owned(),
                tool_name: "shell.exec".to_owned(),
                status: ApprovalCardStatus::Approved,
                selected_option_id: Some("42".to_owned()),
                options: vec![],
                subagent_session_id: None,
            }),
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let complete_json = serde_json::to_string(&complete_delta).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(&complete_json).ok(),
            Some(complete_delta)
        );

        // 未知 ApprovalCardStatus 应平滑降级为 Unknown。
        assert_eq!(
            serde_json::from_str::<ApprovalCardStatus>("\"future_status\"").ok(),
            Some(ApprovalCardStatus::Unknown)
        );

        // 校验缺失 queuedInputs 与 approvalCard 的旧版 v1 JSON 样本零破坏兼容反序列化。
        let legacy_summary_json = format!(
            r#"{{"sessionId":"sess-v1","workspacePath":"/work","harnessId":"codex","title":null,"generation":"{}","isRunning":false,"pendingApprovals":0}}"#,
            g1().encode_token()
        );
        let decoded_summary: SessionSummary =
            serde_json::from_str(&legacy_summary_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded_summary.queued_inputs, 0);

        let legacy_delta_json = r#"{"itemKey":"msg-v1","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"done"}"#;
        let decoded_delta: TimelineDelta =
            serde_json::from_str(legacy_delta_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded_delta.approval_card, None);

        // 非审批卡 TimelineDelta 不应多余输出 approvalCard / subagentSessionId / delegation / promptStatus 字段。
        let serialized_non_card = serde_json::to_value(&decoded_delta).unwrap_or_default();
        assert!(serialized_non_card.get("approvalCard").is_none());
        assert!(serialized_non_card.get("subagentSessionId").is_none());
        assert!(serialized_non_card.get("delegation").is_none());
        assert!(serialized_non_card.get("promptStatus").is_none());

        // 核查 crates/protocol/Cargo.toml 零新增外部运行时依赖。
        let cargo_toml =
            std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .unwrap_or_default();
        assert!(cargo_toml.contains("serde.workspace = true"));
        assert!(cargo_toml.contains("serde_json.workspace = true"));
        assert!(!cargo_toml.contains("tokio"));
        assert!(!cargo_toml.contains("rusqlite"));
    }

    #[test]
    fn prot_011_subagent_tree_and_history_paging_contracts_roundtrip_and_fallback() {
        assert_prot_011_minimal_and_frames();
        assert_prot_011_responses_and_fallbacks();
    }

    #[allow(clippy::too_many_lines)]
    fn assert_prot_011_minimal_and_frames() {
        let history_req_json =
            r#"{"action":"session_history_page","payload":{"sessionId":"sess-1"}}"#;
        let history_req: CommandPayload =
            serde_json::from_str(history_req_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            history_req,
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                session_id: "sess-1".to_owned(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: None,
            })
        );

        let subagents_req_json =
            r#"{"action":"session_subagents_list","payload":{"sessionId":"sess-1"}}"#;
        let subagents_req: CommandPayload =
            serde_json::from_str(subagents_req_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            subagents_req,
            CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
                session_id: "sess-1".to_owned(),
                generation: None,
                parent_session_id: None,
            })
        );

        let delegation = SubagentDelegationPayload {
            delegation_id: "del-1".to_owned(),
            subagent_session_id: "sub-alpha".to_owned(),
            parent_session_id: "sess-1".to_owned(),
            parent_tool_call_id: Some("tc-del-1".to_owned()),
            title: "Analyze crates".to_owned(),
            status: SubagentStatus::Running,
        };
        let sub_delta_frame = ServerFrame::StreamDelta {
            subscription_id: "sub-s".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-1".to_owned(),
                stamp: stamp1(),
                merge_mode: DeltaMergeMode::Replace,
                coalesced: false,
                delta: TimelineDelta {
                    item_key: "delegation:del-1".to_owned(),
                    kind: TimelineItemKind::SubagentDelegation,
                    turn_index: 0,
                    is_complete: false,
                    text_delta: Some("delegated".to_owned()),
                    subagent_session_id: None,
                    delegation: Some(delegation),
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            },
        };
        let sub_card_frame = ServerFrame::StreamDelta {
            subscription_id: "sub-s".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-1".to_owned(),
                stamp: stamp1(),
                merge_mode: DeltaMergeMode::Replace,
                coalesced: false,
                delta: TimelineDelta {
                    item_key: "approval:appr-sub-1".to_owned(),
                    kind: TimelineItemKind::ApprovalCard,
                    turn_index: 0,
                    is_complete: false,
                    text_delta: None,
                    subagent_session_id: Some("sub-alpha".to_owned()),
                    delegation: None,
                    approval_card: Some(ApprovalCardPayload {
                        approval_id: "appr-sub-1".to_owned(),
                        tool_call_id: "tc-sub-1".to_owned(),
                        tool_name: "read_file".to_owned(),
                        status: ApprovalCardStatus::Pending,
                        selected_option_id: None,
                        options: vec![],
                        subagent_session_id: Some("sub-alpha".to_owned()),
                    }),
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            },
        };
        for frame in [sub_delta_frame, sub_card_frame] {
            let mut framed = Vec::new();
            crate::codec::write_frame(&mut framed, &frame).unwrap_or_else(|e| panic!("{e}"));
            let mut cursor = std::io::Cursor::new(framed);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    fn assert_prot_011_responses_and_fallbacks() {
        let delegation = SubagentDelegationPayload {
            delegation_id: "del-1".to_owned(),
            subagent_session_id: "sub-alpha".to_owned(),
            parent_session_id: "sess-1".to_owned(),
            parent_tool_call_id: Some("tc-del-1".to_owned()),
            title: "Analyze crates".to_owned(),
            status: SubagentStatus::Running,
        };

        let hist_resp = CommandOutcome::Ok {
            response: CommandResponse::SessionHistoryPage(SessionHistoryPageResult {
                session_id: "sess-1".to_owned(),
                generation: Some(g1()),
                subagent_session_id: Some("sub-alpha".to_owned()),
                items: vec![TimelineHistoryItem {
                    stamp: stamp1(),
                    turn_index: 0,
                    item_key: "delegation:del-1".to_owned(),
                    kind: TimelineItemKind::SubagentDelegation,
                    merge_mode: DeltaMergeMode::Replace,
                    is_complete: true,
                    text: "delegated".to_owned(),
                    subagent_session_id: None,
                    delegation: Some(delegation),
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    compacted_at_ms: None,
                    created_at_ms: None,
                    payload_raw_bytes: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                }],
                next_cursor_turn: Some(1),
                persisted_watermark_seq: 1,
                has_write_gap: false,
            }),
        };
        let list_resp = CommandOutcome::Ok {
            response: CommandResponse::SessionSubagentsList(SessionSubagentsListResult {
                session_id: "sess-1".to_owned(),
                generation: Some(g1()),
                subagents: vec![SubagentIndexEntry {
                    delegation_id: "del-1".to_owned(),
                    subagent_session_id: "sub-alpha".to_owned(),
                    parent_session_id: "sess-1".to_owned(),
                    parent_anchor_seq: 1,
                    parent_turn_index: 0,
                    parent_tool_call_id: Some("tc-del-1".to_owned()),
                    title: "Analyze crates".to_owned(),
                    status: SubagentStatus::Completed,
                    has_history: true,
                }],
            }),
        };
        for outcome in [hist_resp, list_resp] {
            let encoded = serde_json::to_string(&outcome).unwrap_or_default();
            assert!(!encoded.contains("durability"));
            assert!(!encoded.contains("controlEpoch"));
            let decoded: CommandOutcome =
                serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, outcome);
        }

        // 2. 未知 SubagentStatus / TurnPageDirectionWire 兜底为 Unknown 且不破坏整帧解析。
        let future_hist_cmd: CommandPayload = serde_json::from_str(
            r#"{"action":"session_history_page","payload":{"sessionId":"sess-1","direction":"future_page_dir","futureHint":true}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            future_hist_cmd,
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                session_id: "sess-1".to_owned(),
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::Unknown),
                cursor_turn: None,
                turns_per_page: None,
            })
        );
        let future_entry: SubagentIndexEntry = serde_json::from_str(
            r#"{"delegationId":"del-f","subagentSessionId":"sub-f","parentSessionId":"sess-1","parentAnchorSeq":2,"parentTurnIndex":0,"title":"Future","status":"future_subagent_status","hasHistory":false,"extraMeta":123}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_entry.status, SubagentStatus::Unknown);

        // 3. 未识别 action 必须明确拒绝。
        assert!(
            serde_json::from_str::<CommandPayload>(
                r#"{"action":"session_unknown_op","payload":{"sessionId":"sess-1"}}"#,
            )
            .is_err()
        );
    }

    fn assert_m2_3_command_roundtrips() {
        let payloads = vec![
            CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }),
            CommandPayload::SessionList(SessionListParams {
                include_archived: true,
            }),
            CommandPayload::SessionArchive(SessionArchiveParams {
                session_id: "sess-1".to_owned(),
                archived: true,
                cleanup_worktree: false,
            }),
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: "sess-1".to_owned(),
                cleanup_worktree: false,
            }),
            CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                cursor: None,
            }),
            CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                cursor: Some("cur-2".to_owned()),
            }),
            CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: "nat-1".to_owned(),
            }),
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: "nat-1".to_owned(),
                title: None,
                text: None,
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }),
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: "nat-2".to_owned(),
                title: Some("Imported".to_owned()),
                text: Some("continue".to_owned()),
                attachment_blob_ids: vec!["blob-ext-1".to_owned()],
                effort: None,
                turn_options: BTreeMap::new(),
            }),
            CommandPayload::HostBackupCreate(HostBackupCreateParams {
                output_path: "D:/tmp/node.aurigabak".to_owned(),
            }),
        ];

        for cmd in payloads {
            let frame = ClientFrame::Command {
                request_id: "req-m23".to_owned(),
                command: cmd.clone(),
            };
            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded_frame: ClientFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                decoded_frame,
                ClientFrame::Command {
                    request_id: "req-m23".to_owned(),
                    command: cmd,
                }
            );
        }
    }

    fn assert_m2_3_response_and_legacy_roundtrips() {
        let responses = vec![
            CommandResponse::SessionList(SessionListResult {
                sessions: vec![SessionSummary {
                    session_id: "sess-1".to_owned(),
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("A".to_owned()),
                    generation: g1(),
                    is_running: false,
                    pending_approvals: 0,
                    queued_inputs: 0,
                    archived: true,
                    capabilities: HarnessCapabilities::default(),
                    model: None,
                    permission_mode: None,
                    git_branch: None,
                    is_worktree: false,
                    worktree_path: None,
                    worktree_cleaned: false,
                    idle_warning: None,
                    session_options: BTreeMap::new(),
                }],
            }),
            CommandResponse::SessionArchive(SessionArchivedResult {
                session_id: "sess-1".to_owned(),
                archived: true,
            }),
            CommandResponse::SessionDeleteHard(SessionDeletedResult {
                session_id: "sess-1".to_owned(),
                deleted: true,
                native_delete_attempted: true,
                native_delete_succeeded: false,
            }),
            CommandResponse::ExternalSessionsList(ExternalSessionsListResult {
                sessions: vec![ExternalNativeSessionSummary {
                    native_session_id: "nat-1".to_owned(),
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("Ext".to_owned()),
                    updated_at: Some("2026-12-03T00:00:00Z".to_owned()),
                    registered_session_id: Some("sess-1".to_owned()),
                }],
                next_cursor: Some("cur-3".to_owned()),
            }),
            CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                native_session_id: "nat-1".to_owned(),
                items: vec![ExternalPreviewItem {
                    kind: TimelineItemKind::AssistantMessage,
                    text: "hello".to_owned(),
                    is_complete: true,
                    subagent_session_id: None,
                }],
                truncated: false,
            }),
            CommandResponse::ExternalSessionPrompt(ExternalSessionPromptResult {
                session_id: "sess-ext".to_owned(),
                generation: g1(),
                run_id: Some("run-ext-1".to_owned()),
                newly_registered: true,
            }),
            CommandResponse::HostBackupCreate(HostBackupCreatedResult {
                output_path: "D:/tmp/node.aurigabak".to_owned(),
                node_id: "node_01".to_owned(),
                identity_fingerprint: "fp1234".to_owned(),
                control_schema_version: 4,
                control_db_sha256: "abc".to_owned(),
                byte_len: 4096,
            }),
        ];

        for resp in responses {
            let frame = ServerFrame::CommandResult {
                request_id: "req-m23".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded_frame: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded_frame, frame);
        }

        // 旧版 SessionSummary 缺失 archived 字段时默认反序列化为 false。
        let legacy_summary: SessionSummary = serde_json::from_str(
            r#"{"sessionId":"s-old","workspacePath":"/w","harnessId":"codex","title":null,"generation":"tg1_00000000000000a1_0000000000000001","isRunning":false,"pendingApprovals":0}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!legacy_summary.archived);
        assert_eq!(legacy_summary.queued_inputs, 0);

        for bad in [
            r#"{"action":"session_unknown_lifecycle","payload":{}}"#,
            r#"{"action":"session_archive","payload":{"sessionId":"s1"}}"#,
            r#"{"action":"session_delete_hard","payload":{}}"#,
            r#"{"action":"external_session_preview","payload":{"workspacePath":"/w"}}"#,
            r#"{"action":"host_backup_create","payload":{}}"#,
        ] {
            assert!(
                serde_json::from_str::<CommandPayload>(bad).is_err(),
                "非法指令必须拒绝：{bad}"
            );
        }
    }

    #[test]
    fn prot_013_m2_3_lifecycle_external_and_backup_commands() {
        assert_m2_3_command_roundtrips();
        assert_m2_3_response_and_legacy_roundtrips();
    }

    #[test]
    fn forward_compatible_unknown_fields_and_unknown_enum_variants_parse_cleanly() {
        let unknown_str = "\"future_unknown_variant\"";
        assert_eq!(
            serde_json::from_str::<PrimitiveKind>(unknown_str).ok(),
            Some(PrimitiveKind::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<DeltaMergeMode>(unknown_str).ok(),
            Some(DeltaMergeMode::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<AttentionUrgency>(unknown_str).ok(),
            Some(AttentionUrgency::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<ContractErrorCategory>(unknown_str).ok(),
            Some(ContractErrorCategory::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<TimelineItemKind>(unknown_str).ok(),
            Some(TimelineItemKind::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<WatchTopic>(unknown_str).ok(),
            Some(WatchTopic::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<DisconnectReason>(unknown_str).ok(),
            Some(DisconnectReason::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<SubscriptionCloseReason>(unknown_str).ok(),
            Some(SubscriptionCloseReason::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<ClientKind>("\"future_client\"").ok(),
            Some(ClientKind::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<RemotePeerRole>("\"future_role\"").ok(),
            Some(RemotePeerRole::Unknown)
        );
        assert_eq!(
            serde_json::from_str::<AccessScope>("\"future_scope\"").ok(),
            Some(AccessScope::Unknown)
        );

        let raw_goodbye =
            r#"{"type":"goodbye","reason":"future_unknown_variant","extraObj":{"nested":true}}"#;
        assert_eq!(
            serde_json::from_str::<ServerFrame>(raw_goodbye).ok(),
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::Unknown
            })
        );

        let raw_sub_closed = r#"{"type":"subscription_closed","subscriptionId":"s1","reason":"future_unknown_variant","futureField":42}"#;
        assert_eq!(
            serde_json::from_str::<ServerFrame>(raw_sub_closed).ok(),
            Some(ServerFrame::SubscriptionClosed {
                subscription_id: "s1".to_owned(),
                reason: SubscriptionCloseReason::Unknown
            })
        );

        let mut framed = Vec::new();
        let len_bytes = u32::try_from(raw_goodbye.len()).unwrap_or(0).to_be_bytes();
        framed.extend_from_slice(&len_bytes);
        framed.extend_from_slice(raw_goodbye.as_bytes());
        let mut reader = std::io::Cursor::new(framed);
        assert_eq!(
            crate::codec::read_frame::<_, ServerFrame>(&mut reader).ok(),
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::Unknown
            })
        );
    }

    #[test]
    fn timeline_generation_is_opaque_and_never_matches_across_host_restarts() {
        let before_restart = TimelineGeneration::new(0xA1, 1);
        let after_restart = TimelineGeneration::new(0xB2, 1);
        assert_ne!(before_restart, after_restart);
        assert_eq!(
            TimelineGeneration::decode_token(&before_restart.encode_token()),
            Some(before_restart)
        );
        assert_eq!(
            TimelineGeneration::decode_token("other_00000000000000a1_0000000000000001"),
            None
        );
        assert_eq!(TimelineGeneration::decode_token("tg1_00_00"), None);
        assert_eq!(TimelineGeneration::decode_token("invalid"), None);
    }

    #[test]
    fn timeline_event_stamp_enforces_anchor_order_and_safe_js_integer_bounds() {
        let g = g1();
        let s1 = NonZeroU64::MIN;
        let s3 = NonZeroU64::new(3).unwrap_or(NonZeroU64::MIN);

        let first = TimelineEventStamp::try_new_anchor(g, s1);
        assert!(first.is_ok());
        if let Ok(stamp) = first {
            assert!(!stamp.is_in_place_update());
            assert_eq!(stamp.anchor_seq(), s1);
        }

        let update = TimelineEventStamp::try_in_place_update(g, s3, s1);
        assert!(update.is_ok());
        if let Ok(stamp) = update {
            assert!(stamp.is_in_place_update());
            assert_eq!(stamp.anchor_seq(), s1);
            assert_eq!(stamp.event_seq(), s3);
        }

        assert_eq!(
            TimelineEventStamp::try_in_place_update(g, s1, s3),
            Err(EventStampError::AnchorExceedsEventSeq {
                anchor_seq: s3,
                event_seq: s1,
            })
        );

        let unsafe_js_seq = NonZeroU64::new(MAX_SAFE_TIMELINE_SEQ + 1).unwrap_or(NonZeroU64::MIN);
        assert_eq!(
            TimelineEventStamp::try_new_anchor(g, unsafe_js_seq),
            Err(EventStampError::ExceedsSafeJsInteger {
                value: unsafe_js_seq,
            })
        );
    }

    #[test]
    fn timeline_event_stamp_deserialization_revalidates_invariants() {
        let g = g1().encode_token();
        let ok: Result<TimelineEventStamp, _> = serde_json::from_str(&format!(
            r#"{{"generation":"{g}","eventSeq":3,"anchorSeq":1}}"#
        ));
        assert!(ok.is_ok_and(|stamp| stamp.is_in_place_update()));

        for raw in [
            format!(r#"{{"generation":"{g}","eventSeq":1,"anchorSeq":3}}"#),
            format!(r#"{{"generation":"{g}","eventSeq":9007199254740992,"anchorSeq":1}}"#),
            format!(r#"{{"generation":"{g}","eventSeq":0,"anchorSeq":1}}"#),
            r#"{"generation":1,"eventSeq":1,"anchorSeq":1}"#.to_owned(),
        ] {
            assert!(
                serde_json::from_str::<TimelineEventStamp>(&raw).is_err(),
                "{raw}"
            );
        }
    }

    #[test]
    fn v1_wire_fixture_samples_regress_cleanly() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1/wire_samples.json");
        let Ok(raw) = std::fs::read_to_string(&fixture_path) else {
            unreachable!("缺少 v1 线上消息样本文件：{}", fixture_path.display());
        };
        let Ok(root) = serde_json::from_str::<serde_json::Value>(&raw) else {
            unreachable!("v1 样本文件必须是合法 JSON");
        };

        let Some(client_samples) = root["clientFrames"].as_array() else {
            unreachable!("v1 样本必须包含 clientFrames 数组");
        };
        assert!(client_samples.len() >= 9, "clientFrames 样本数不足");
        for sample in client_samples {
            let parsed: Result<ClientFrame, _> = serde_json::from_value(sample.clone());
            assert!(
                parsed.is_ok(),
                "clientFrame 样本解析失败：{sample} -> {parsed:?}"
            );
        }

        let Some(server_samples) = root["serverFrames"].as_array() else {
            unreachable!("v1 样本必须包含 serverFrames 数组");
        };
        assert!(server_samples.len() >= 15, "serverFrames 样本数不足");
        for sample in server_samples {
            let parsed: Result<ServerFrame, _> = serde_json::from_value(sample.clone());
            assert!(
                parsed.is_ok(),
                "serverFrame 样本解析失败：{sample} -> {parsed:?}"
            );
        }
    }

    #[test]
    fn prot_014_device_trust_contracts_roundtrip_compat_and_redaction() {
        assert_prot_014_roundtrip();
        assert_prot_014_compat_and_redaction();
    }

    fn assert_prot_014_roundtrip() {
        let commands = vec![
            CommandPayload::DeviceList(EmptyCommandParams {}),
            CommandPayload::DeviceApprove(DeviceApproveParams {
                device_id: "dev-phone-1".to_owned(),
                role: RemotePeerRole::Client,
                public_key_b64: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEAAAA".to_owned(),
            }),
            CommandPayload::DeviceRevoke(DeviceRevokeParams {
                device_id: "dev-phone-1".to_owned(),
            }),
        ];
        for cmd in &commands {
            let encoded = serde_json::to_string(cmd).unwrap_or_else(|e| panic!("{e}"));
            let decoded: CommandPayload =
                serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(&decoded, cmd);
        }
        let approve_val = serde_json::to_value(&commands[1]).unwrap_or_default();
        assert_eq!(approve_val["action"], "device_approve");
        assert_eq!(approve_val["payload"]["deviceId"], "dev-phone-1");
        assert_eq!(approve_val["payload"]["role"], "client");
        assert!(approve_val["payload"]["publicKeyB64"].is_string());

        let responses = vec![
            CommandResponse::DeviceList(DeviceListResult {
                devices: vec![PairedDeviceSummary {
                    device_id: "dev-phone-1".to_owned(),
                    role: RemotePeerRole::Client,
                    revoked: false,
                    auth_generation: 1,
                    public_key_fingerprint: Some("ab".repeat(32)),
                    push_target_configured: None,
                    push_binding_notifier_id: None,
                    bound_push_target_count: None,
                }],
                tampered_record_count: 2,
            }),
            CommandResponse::DeviceApprove(PairedDeviceSummary {
                device_id: "dev-phone-1".to_owned(),
                role: RemotePeerRole::Client,
                revoked: false,
                auth_generation: 2,
                public_key_fingerprint: Some("cd".repeat(32)),
                push_target_configured: None,
                push_binding_notifier_id: None,
                bound_push_target_count: None,
            }),
            CommandResponse::DeviceRevoke(DeviceRevokeResult {
                device_id: "dev-phone-1".to_owned(),
                revoked: true,
                auth_generation: Some(3),
            }),
        ];
        for resp in &responses {
            let outcome = CommandOutcome::Ok {
                response: resp.clone(),
            };
            let encoded = serde_json::to_string(&outcome).unwrap_or_else(|e| panic!("{e}"));
            let decoded: CommandOutcome =
                serde_json::from_str(&encoded).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, outcome);
        }
    }

    fn assert_prot_014_compat_and_redaction() {
        // 2. 缺失新字段的旧版 v1 HostStatusSnapshot / HostDoctorSummary / PairedDeviceSummary 兼容反序列化。
        let legacy_status: HostStatusSnapshot = serde_json::from_str(
            r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_status.identity_fingerprint, None);
        assert_eq!(legacy_status.key_protection, KeyProtectionLevel::Unknown);
        assert_eq!(legacy_status.trust_tampered_count, 0);

        let legacy_doctor: HostDoctorSummary = serde_json::from_str(
            r#"{"os":"linux","arch":"x86_64","dataDirOk":true,"pathEntriesCount":4,"keyringAvailable":false}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_doctor.key_protection, KeyProtectionLevel::Unknown);
        assert!(!legacy_doctor.key_degraded);
        assert_eq!(legacy_doctor.identity_fingerprint, None);
        assert_eq!(legacy_doctor.trust_tampered_count, 0);

        let future_protection_status: HostStatusSnapshot = serde_json::from_str(
            r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false,"keyProtection":"future_enclave_v9","trustTamperedCount":1}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            future_protection_status.key_protection,
            KeyProtectionLevel::Unknown
        );
        assert_eq!(future_protection_status.trust_tampered_count, 1);

        // 3. 非法指令与未知枚举安全校验。
        assert!(
            serde_json::from_str::<CommandPayload>(r#"{"action":"device_unknown","payload":{}}"#)
                .is_err()
        );
        let unknown_role_cmd: CommandPayload = serde_json::from_str(
            r#"{"action":"device_approve","payload":{"deviceId":"d1","role":"unknown_role","publicKeyB64":"AAAA"}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            unknown_role_cmd,
            CommandPayload::DeviceApprove(DeviceApproveParams {
                role: RemotePeerRole::Unknown,
                ..
            })
        ));

        // 4. DeviceAssertion Debug 强制脱敏。
        let assertion = DeviceAssertion {
            device_id: "dev-1".to_owned(),
            compact_jws: "eyJhbGciOiJFUzI1NiJ9.SECRET_JWS_TOKEN.sig".to_owned(),
        };
        let dbg = format!("{assertion:?}");
        assert!(dbg.contains("dev-1"));
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("SECRET_JWS_TOKEN"));

        // 5. 核查 crates/protocol/Cargo.toml 保持零新增外部运行时依赖。
        let cargo_toml =
            std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .unwrap_or_default();
        assert!(cargo_toml.contains("serde.workspace = true"));
        assert!(cargo_toml.contains("serde_json.workspace = true"));
        assert!(!cargo_toml.contains("p256"));
        assert!(!cargo_toml.contains("tokio"));
        assert!(!cargo_toml.contains("rusqlite"));
    }

    #[test]
    fn prot_016_remote_gateway_and_pairing_contracts_roundtrip_compat_and_redaction() {
        assert_prot_016_commands_and_responses();
        assert_prot_016_compat_unknown_and_redaction();
    }

    fn assert_prot_016_commands_and_responses() {
        assert_prot_016_commands();
        assert_prot_016_responses();
    }

    fn assert_prot_016_commands() {
        let commands = vec![
            (
                "remote_status",
                CommandPayload::RemoteStatus(EmptyCommandParams {}),
            ),
            (
                "remote_enable",
                CommandPayload::RemoteEnable(RemoteEnableParams::default()),
            ),
            (
                "remote_enable",
                CommandPayload::RemoteEnable(RemoteEnableParams {
                    listen_addr: Some("127.0.0.1:8443".to_owned()),
                    tls_cert_pem_path: Some("/etc/auriga/cert.pem".to_owned()),
                    tls_key_pem_path: Some("/etc/auriga/key.pem".to_owned()),
                }),
            ),
            (
                "remote_disable",
                CommandPayload::RemoteDisable(EmptyCommandParams {}),
            ),
            (
                "remote_pairing_code",
                CommandPayload::RemotePairingCode(RemotePairingCodeParams::default()),
            ),
            (
                "remote_pairing_code",
                CommandPayload::RemotePairingCode(RemotePairingCodeParams {
                    advertise_url: Some("https://127.0.0.1:8443".to_owned()),
                    ttl_seconds: Some(300),
                }),
            ),
            (
                "pairing_requests_list",
                CommandPayload::PairingRequestsList(EmptyCommandParams {}),
            ),
            (
                "pairing_request_decide",
                CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                    request_id: "preq_01".to_owned(),
                    approve: true,
                    granted_role: None,
                }),
            ),
        ];

        for (expected_action, cmd) in &commands {
            let frame = ClientFrame::Command {
                request_id: "req-prot-016".to_owned(),
                command: cmd.clone(),
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["command"]["action"], *expected_action);
            assert!(json_val.get("durability").is_none());
            assert!(json_val.get("controlEpoch").is_none());

            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded: ClientFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        // 校验全缺省 `{}` payload 反序列化。
        let min_enable: CommandPayload =
            serde_json::from_str(r#"{"action":"remote_enable","payload":{}}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            min_enable,
            CommandPayload::RemoteEnable(RemoteEnableParams::default())
        );
        let min_pair: CommandPayload =
            serde_json::from_str(r#"{"action":"remote_pairing_code","payload":{}}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            min_pair,
            CommandPayload::RemotePairingCode(RemotePairingCodeParams::default())
        );
    }

    fn assert_prot_016_responses() {
        let status_res = RemoteGatewayStatusResult {
            enabled: true,
            listen_addr: Some("127.0.0.1:8443".to_owned()),
            tls_mode: Some(RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned),
            tls_spki_fingerprint: Some("ab".repeat(32)),
            active_remote_connections: 2,
            active_pairing_windows: 1,
        };
        let pending_summary = PendingPairingRequestSummary {
            request_id: "preq_01".to_owned(),
            device_id: "dev-phone-2".to_owned(),
            role: RemotePeerRole::Client,
            public_key_fingerprint: "cd".repeat(32),
            status: PairingRequestStatusWire::Pending,
            created_at_ms: 1_796_400_000_000,
            expires_at_ms: 1_796_400_300_000,
        };
        let summary_json = serde_json::to_value(&pending_summary).unwrap_or_default();
        assert!(summary_json.get("pollToken").is_none());
        assert!(summary_json.get("pairingToken").is_none());

        let responses = vec![
            (
                "remote_status",
                CommandResponse::RemoteStatus(status_res.clone()),
            ),
            (
                "remote_enable",
                CommandResponse::RemoteEnable(status_res.clone()),
            ),
            (
                "remote_disable",
                CommandResponse::RemoteDisable(RemoteGatewayStatusResult {
                    enabled: false,
                    listen_addr: None,
                    tls_mode: None,
                    tls_spki_fingerprint: None,
                    active_remote_connections: 0,
                    active_pairing_windows: 0,
                }),
            ),
            (
                "remote_pairing_code",
                CommandResponse::RemotePairingCode(RemotePairingCodeResult {
                    pairing_code: "auriga-pair:v1:SECRET_CODE".to_owned(),
                    pairing_token: "SECRET_TOKEN_1234".to_owned(),
                    advertise_url: "https://127.0.0.1:8443".to_owned(),
                    node_id: "node_01".to_owned(),
                    tls_spki_fingerprint: "ab".repeat(32),
                    expires_at_ms: 1_796_400_300_000,
                }),
            ),
            (
                "pairing_requests_list",
                CommandResponse::PairingRequestsList(PairingRequestsListResult {
                    requests: vec![pending_summary],
                }),
            ),
            (
                "pairing_request_decide",
                CommandResponse::PairingRequestDecide(PairingRequestDecidedResult {
                    request_id: "preq_01".to_owned(),
                    status: PairingRequestStatusWire::Approved,
                    approved_device: Some(PairedDeviceSummary {
                        device_id: "dev-phone-2".to_owned(),
                        role: RemotePeerRole::Client,
                        revoked: false,
                        auth_generation: 1,
                        public_key_fingerprint: Some("cd".repeat(32)),
                        push_target_configured: None,
                        push_binding_notifier_id: None,
                        bound_push_target_count: None,
                    }),
                }),
            ),
            (
                "pairing_request_decide",
                CommandResponse::PairingRequestDecide(PairingRequestDecidedResult {
                    request_id: "preq_02".to_owned(),
                    status: PairingRequestStatusWire::Rejected,
                    approved_device: None,
                }),
            ),
        ];

        for (expected_action, resp) in responses {
            let frame = ServerFrame::CommandResult {
                request_id: "req-prot-016".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["outcome"]["response"]["action"], expected_action);

            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    fn assert_prot_016_compat_unknown_and_redaction() {
        // 1. 缺失 remoteListenAddr / remoteTlsSpkiFingerprint 的旧版 HostStatusSnapshot 兼容解析。
        let legacy_status: HostStatusSnapshot = serde_json::from_str(
            r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_status.remote_listen_addr, None);
        assert_eq!(legacy_status.remote_tls_spki_fingerprint, None);

        // 2. 未知枚举值平滑收口至 Unknown。
        let future_status: RemoteGatewayStatusResult = serde_json::from_str(
            r#"{"enabled":true,"tlsMode":"future_tls_mode","activeRemoteConnections":0,"activePairingWindows":0}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            future_status.tls_mode,
            Some(RemoteTlsProvisioningModeWire::Unknown)
        );

        let future_req: PendingPairingRequestSummary = serde_json::from_str(
            r#"{"requestId":"r1","deviceId":"d1","role":"client","publicKeyFingerprint":"aa","status":"future_pairing_status","createdAtMs":1,"expiresAtMs":2}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_req.status, PairingRequestStatusWire::Unknown);

        // 3. RemotePairingCodeResult Debug 强制脱敏。
        let code_res = RemotePairingCodeResult {
            pairing_code: "auriga-pair:v1:SECRET_CODE".to_owned(),
            pairing_token: "SECRET_TOKEN_1234".to_owned(),
            advertise_url: "https://127.0.0.1:8443".to_owned(),
            node_id: "node_01".to_owned(),
            tls_spki_fingerprint: "ab".repeat(32),
            expires_at_ms: 1_796_400_300_000,
        };
        let dbg = format!("{code_res:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("SECRET_CODE"));
        assert!(!dbg.contains("SECRET_TOKEN_1234"));

        // 4. auriga-protocol 零新增外部运行时依赖。
        let cargo_toml =
            std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .unwrap_or_default();
        assert!(cargo_toml.contains("serde.workspace = true"));
        assert!(cargo_toml.contains("serde_json.workspace = true"));
        assert!(!cargo_toml.contains("rustls"));
        assert!(!cargo_toml.contains("tokio"));
        assert!(!cargo_toml.contains("hpke"));
    }

    fn assert_prot_022_frame_roundtrips() {
        let secret_pubkey = "BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988".to_owned();
        let reg_params = PushTargetRegisterParams {
            notifier_device_id: "notifier-1".to_owned(),
            hpke_public_key_b64: secret_pubkey.clone(),
        };
        let reg_dbg = format!("{reg_params:?}");
        assert!(reg_dbg.contains("[REDACTED]"));
        assert!(!reg_dbg.contains(&secret_pubkey));

        let client_frames = vec![
            ClientFrame::Command {
                request_id: "req-pt-reg".to_owned(),
                command: CommandPayload::PushTargetRegister(reg_params),
            },
            ClientFrame::Command {
                request_id: "req-pt-unreg".to_owned(),
                command: CommandPayload::PushTargetUnregister(EmptyCommandParams {}),
            },
        ];
        for frame in &client_frames {
            let val = serde_json::to_value(frame).unwrap_or_default();
            assert!(val["command"]["payload"].get("clientDeviceId").is_none());
            let encoded = crate::codec::encode_frame_bytes(frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded);
            let decoded: ClientFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(&decoded, frame);
        }

        let server_frames = vec![
            ServerFrame::CommandResult {
                request_id: "req-pt-reg".to_owned(),
                outcome: CommandOutcome::Ok {
                    response: CommandResponse::PushTargetRegister(PushTargetRegisteredResult {
                        push_target_id: "pt_00112233445566778899aabbccddeeff".to_owned(),
                        notifier_device_id: "notifier-1".to_owned(),
                        updated_at_ms: 1_796_400_500_000,
                    }),
                },
            },
            ServerFrame::CommandResult {
                request_id: "req-pt-unreg-1".to_owned(),
                outcome: CommandOutcome::Ok {
                    response: CommandResponse::PushTargetUnregister(PushTargetUnregisteredResult {
                        removed: true,
                        push_target_id: Some("pt_00112233445566778899aabbccddeeff".to_owned()),
                    }),
                },
            },
            ServerFrame::CommandResult {
                request_id: "req-pt-unreg-2".to_owned(),
                outcome: CommandOutcome::Ok {
                    response: CommandResponse::PushTargetUnregister(PushTargetUnregisteredResult {
                        removed: false,
                        push_target_id: None,
                    }),
                },
            },
            ServerFrame::WatchUpdate {
                subscription_id: "sub-ad".to_owned(),
                revision: 2,
                state: WatchState::AttentionDigest(vec![AttentionDigestEnvelope {
                    push_target_id: "pt_00112233445566778899aabbccddeeff".to_owned(),
                    notification_id: "notif-42".to_owned(),
                    revision: 42,
                    urgency: AttentionUrgency::Alert,
                    ciphertext: "A".repeat(450),
                }]),
            },
        ];
        for frame in &server_frames {
            let encoded = crate::codec::encode_frame_bytes(frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(&decoded, frame);
        }
    }

    fn assert_prot_022_compat_and_rejects() {
        let plaintext_full = AttentionDigestPlaintext {
            schema_version: 1,
            pending_approval_count: 2,
            failed_run_count: 1,
            pending_approval_ids: vec!["appr-1".to_owned(), "appr-2".to_owned()],
            session_ids: vec!["sess-1".to_owned()],
            generated_at_ms: 1_796_400_600_000,
        };
        let pt_full_json = serde_json::to_string(&plaintext_full).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<AttentionDigestPlaintext>(&pt_full_json).ok(),
            Some(plaintext_full)
        );
        let plaintext_empty = AttentionDigestPlaintext {
            schema_version: 1,
            pending_approval_count: 0,
            failed_run_count: 0,
            pending_approval_ids: Vec::new(),
            session_ids: Vec::new(),
            generated_at_ms: 1_796_400_700_000,
        };
        let pt_empty_val = serde_json::to_value(&plaintext_empty).unwrap_or_default();
        assert!(pt_empty_val.get("pendingApprovalIds").is_none());
        assert!(pt_empty_val.get("sessionIds").is_none());

        let legacy_env: AttentionDigestEnvelope = serde_json::from_str(
            r#"{"pushTargetId":"pt_1","notificationId":"n1","urgency":"silent","ciphertext":"AAAA"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_env.revision, 0);

        let legacy_dev: PairedDeviceSummary = serde_json::from_str(
            r#"{"deviceId":"dev-1","role":"client","revoked":false,"authGeneration":1}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_dev.push_target_configured, None);
        assert_eq!(legacy_dev.push_binding_notifier_id, None);
        assert_eq!(legacy_dev.bound_push_target_count, None);

        let summary_with_binding = PairedDeviceSummary {
            device_id: "dev-client".to_owned(),
            role: RemotePeerRole::Client,
            revoked: false,
            auth_generation: 1,
            public_key_fingerprint: Some("ab".repeat(32)),
            push_target_configured: Some(true),
            push_binding_notifier_id: Some("notifier-1".to_owned()),
            bound_push_target_count: None,
        };
        let summary_val = serde_json::to_value(&summary_with_binding).unwrap_or_default();
        assert!(summary_val.get("hpkePublicKeyB64").is_none());
        assert!(summary_val.get("pushTargetId").is_none());

        for invalid in [
            r#"{"action":"push_target_register","payload":{"notifierDeviceId":"n1"}}"#,
            r#"{"action":"push_target_register","payload":{"hpkePublicKeyB64":"AAAA"}}"#,
            r#"{"action":"push_target_unregister","payload":123}"#,
            r#"{"action":"push_target_unknown","payload":{}}"#,
        ] {
            assert!(serde_json::from_str::<CommandPayload>(invalid).is_err());
        }
    }

    #[test]
    fn prot_022_push_target_binding_and_attention_plaintext_contracts_and_compat() {
        assert_eq!(FEATURE_ATTENTION_DIGEST_HPKE_V1, "attention_digest_hpke_v1");
        assert_eq!(FEATURE_PUSH_TARGET_BINDING_V1, "push_target_binding_v1");
        assert_prot_022_frame_roundtrips();
        assert_prot_022_compat_and_rejects();
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_018_storage_ops_contracts_roundtrip_compat_and_unknown_fallback() {
        let commands = vec![
            (
                "storage_stats",
                CommandPayload::StorageStats(EmptyCommandParams {}),
            ),
            (
                "storage_compact_cold",
                CommandPayload::StorageCompactCold(StorageCompactColdParams::default()),
            ),
            (
                "storage_compact_cold",
                CommandPayload::StorageCompactCold(StorageCompactColdParams {
                    archived_min_age_days: Some(30),
                    subagent_min_age_days: Some(7),
                }),
            ),
        ];

        for (expected_action, cmd) in &commands {
            let frame = ClientFrame::Command {
                request_id: "req-prot-018".to_owned(),
                command: cmd.clone(),
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["command"]["action"], *expected_action);
            assert!(json_val.get("durability").is_none());
            assert!(json_val.get("controlEpoch").is_none());

            let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded);
            let decoded: ClientFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        // 全缺省 `{}` 反序列化
        let min_compact: CommandPayload =
            serde_json::from_str(r#"{"action":"storage_compact_cold","payload":{}}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            min_compact,
            CommandPayload::StorageCompactCold(StorageCompactColdParams::default())
        );

        let stats_res = StorageStatsResult {
            control_db_bytes: 1024,
            transcript_db_bytes: 65536,
            transcript_wal_bytes: 4096,
            transcript_used_bytes: 49152,
            transcript_freelist_bytes: 16384,
            transcript_freelist_pages: 4,
            transcript_page_count: 16,
            transcript_page_size: 4096,
            subagent_events_bytes: 20480,
            subagent_share_bps: 3200,
            blobs_total_bytes: 12000,
            blobs_attachments_bytes: 2000,
            blobs_inline_media_bytes: 4000,
            blobs_offloaded_text_bytes: 5000,
            blobs_ephemeral_bytes: 1000,
            auriga_managed_total_bytes: 82656,
            disk_available_bytes: Some(100_000_000_000),
            native_harness_dirs: vec![
                NativeHarnessStorageRef {
                    harness_id: "codex".to_owned(),
                    display_path: Some("~/.codex".to_owned()),
                    byte_len: 10240,
                    file_count: 12,
                    truncated: false,
                },
                NativeHarnessStorageRef {
                    harness_id: "pi".to_owned(),
                    display_path: None,
                    byte_len: 4096,
                    file_count: 500,
                    truncated: true,
                },
            ],
            soft_warnings: vec![
                StorageSoftWarning {
                    kind: StorageSoftWarningKind::SnapshotExceedsSoftLimit,
                    threshold_bytes: 10_737_418_240,
                    actual_bytes: 12_000_000_000,
                    message: "快照占用超出软水位".to_owned(),
                },
                StorageSoftWarning {
                    kind: StorageSoftWarningKind::DiskLowSpace,
                    threshold_bytes: 5_368_709_120,
                    actual_bytes: 1_000_000_000,
                    message: "磁盘剩余空间偏低".to_owned(),
                },
            ],
            eligible_archived_sessions: 3,
            eligible_settled_subagents: 5,
            already_compacted_items: 42,
            auto_compact_enabled: true,
        };
        let compact_res = StorageCompactColdResult {
            compacted_items: 18,
            compacted_sessions: 2,
            compacted_subagents: 4,
            freed_logical_bytes: 524_288,
            freed_blob_bytes: 131_072,
            freed_blob_files: 6,
            skipped_active_sessions: 1,
            vacuum_reclaimed_pages: 12,
        };

        for (expected_action, resp) in [
            ("storage_stats", CommandResponse::StorageStats(stats_res)),
            (
                "storage_compact_cold",
                CommandResponse::StorageCompactCold(compact_res),
            ),
        ] {
            let frame = ServerFrame::CommandResult {
                request_id: "req-prot-018".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["outcome"]["response"]["action"], expected_action);

            let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        // 旧版省略 compactedAtMs / payloadRawBytes 的 TimelineHistoryItem 兼容解码
        let legacy_hist_item: TimelineHistoryItem = serde_json::from_str(
            r#"{
              "stamp":{"generation":"tg1_00000000000000a1_0000000000000001","eventSeq":1,"anchorSeq":1},
              "turnIndex":0,
              "itemKey":"k1",
              "kind":"tool_call",
              "mergeMode":"append",
              "isComplete":true,
              "text":"legacy-item"
            }"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_hist_item.compacted_at_ms, None);
        assert_eq!(legacy_hist_item.payload_raw_bytes, None);

        // 未知未来软水位枚举兜底
        let future_warning: StorageSoftWarning = serde_json::from_str(
            r#"{"kind":"future_storage_warning","thresholdBytes":100,"actualBytes":200,"message":"future"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_warning.kind, StorageSoftWarningKind::Unknown);

        // 零新增外部运行时依赖守卫
        let cargo_toml =
            std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
                .unwrap_or_default();
        assert!(!cargo_toml.contains("rusqlite"));
        assert!(!cargo_toml.contains("tokio"));
        assert!(!cargo_toml.contains("zstd"));
    }

    #[test]
    fn prot_020_harness_guardrail_contracts_roundtrip_and_compat() {
        assert_prot_020_commands();
        assert_prot_020_responses();
        assert_prot_020_error_categories();
        assert_prot_020_enum_compat_and_legacy_doctor();
    }

    fn assert_prot_020_commands() {
        let commands = vec![
            (
                "harness_config_list",
                CommandPayload::HarnessConfigList(EmptyCommandParams {}),
            ),
            (
                "harness_config_update",
                CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: Some("/opt/google/agy".to_owned()),
                    default_permission_mode: Some("ask".to_owned()),
                    display_name: None,
                    custom_args: None,
                    source: None,
                }),
            ),
        ];

        for (expected_action, cmd) in &commands {
            let frame = ClientFrame::Command {
                request_id: "req-prot-020".to_owned(),
                command: cmd.clone(),
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["command"]["action"], *expected_action);

            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded: ClientFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    fn assert_prot_020_responses() {
        let item = HarnessRuntimeConfigItem {
            harness_id: "agy".to_owned(),
            enabled: true,
            custom_program: Some("/opt/google/agy".to_owned()),
            detected_program: Some("/usr/local/bin/agy".to_owned()),
            default_permission_mode: Some("ask".to_owned()),
            capabilities: HarnessCapabilities::default(),
            display_name: None,
            custom_args: Vec::new(),
            source: None,
            removable: false,
        };
        let doctor = HostDoctorSummary {
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            data_dir_ok: true,
            path_entries_count: 8,
            keyring_available: true,
            key_protection: KeyProtectionLevel::OsProtectedUserStore,
            key_degraded: false,
            identity_fingerprint: Some("ab".repeat(32)),
            trust_tampered_count: 0,
            harnesses: vec![HarnessDoctorEntry {
                harness_id: "agy".to_owned(),
                enabled: true,
                binary_found: true,
                binary_path: Some("/usr/local/bin/agy".to_owned()),
                acp_probe_ok: Some(false),
                version_summary: Some("agy 2.0".to_owned()),
                capabilities: HarnessCapabilities::default(),
            }],
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        };
        let responses = vec![
            (
                "harness_config_list",
                CommandResponse::HarnessConfigList(HarnessConfigListResult {
                    harnesses: vec![item.clone()],
                    available_catalog: Vec::new(),
                }),
            ),
            (
                "harness_config_update",
                CommandResponse::HarnessConfigUpdate(item),
            ),
            ("host_doctor", CommandResponse::HostDoctor(doctor)),
        ];
        for (expected_action, resp) in responses {
            let frame = ServerFrame::CommandResult {
                request_id: "req-prot-020".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let json_val = serde_json::to_value(&frame).unwrap_or_default();
            assert_eq!(json_val["outcome"]["response"]["action"], expected_action);

            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    fn assert_prot_020_error_categories() {
        for cat in [
            ContractErrorCategory::HarnessAuthRequired,
            ContractErrorCategory::HarnessTosRestricted,
            ContractErrorCategory::HarnessQuotaExhausted,
        ] {
            let frame = ServerFrame::CommandResult {
                request_id: "req-prot-020-err".to_owned(),
                outcome: CommandOutcome::Err {
                    category: cat,
                    message: "guardrail".to_owned(),
                },
            };
            let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let mut cursor = std::io::Cursor::new(encoded_bytes);
            let decoded: ServerFrame =
                crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    fn assert_prot_020_enum_compat_and_legacy_doctor() {
        let legacy_doctor: HostDoctorSummary = serde_json::from_str(
            r#"{"os":"windows","arch":"x86_64","dataDirOk":true,"pathEntriesCount":5,"keyringAvailable":true}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(legacy_doctor.harnesses.is_empty());

        let min_update: HarnessConfigUpdateParams = serde_json::from_str(
            r#"{"harnessId":"agy","enabled":true,"maxConcurrentProcesses":2}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(min_update.custom_program, None);
        assert_eq!(min_update.default_permission_mode, None);

        let future_item: HarnessRuntimeConfigItem = serde_json::from_str(
            r#"{"harnessId":"agy","enabled":true,"maxConcurrentProcesses":2,"futureField":"ignored"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_item.harness_id, "agy");
        assert!(future_item.enabled);
        assert_eq!(future_item.default_permission_mode, None);

        let min_update_json = serde_json::to_value(&min_update).unwrap_or_default();
        assert!(min_update_json.get("defaultPermissionMode").is_none());

        let future_cat: ContractErrorCategory =
            serde_json::from_str(r#""future_harness_err""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_cat, ContractErrorCategory::Unknown);
    }

    #[test]
    fn prot_025_user_prompt_status_compat_and_roundtrip() {
        let cancelled_delta = TimelineDelta {
            item_key: "user_2".to_owned(),
            kind: TimelineItemKind::UserPrompt,
            turn_index: 1,
            is_complete: true,
            text_delta: Some("queued prompt".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: Some(UserPromptStatus::CancelledQueued),
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let delta_val = serde_json::to_value(&cancelled_delta).unwrap_or_default();
        assert_eq!(
            delta_val
                .get("promptStatus")
                .and_then(serde_json::Value::as_str),
            Some("cancelled_queued")
        );
        let frame = ServerFrame::StreamDelta {
            subscription_id: "sub-25".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-25".to_owned(),
                stamp: stamp1(),
                merge_mode: DeltaMergeMode::Replace,
                coalesced: false,
                delta: cancelled_delta.clone(),
            },
        };
        let encoded_bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
        let mut cursor = std::io::Cursor::new(encoded_bytes);
        let decoded_frame: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded_frame, frame);

        let history_item = TimelineHistoryItem {
            stamp: stamp1(),
            turn_index: 1,
            item_key: "user_2".to_owned(),
            kind: TimelineItemKind::UserPrompt,
            merge_mode: DeltaMergeMode::Replace,
            is_complete: true,
            text: "queued prompt".to_owned(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            compacted_at_ms: None,
            created_at_ms: None,
            payload_raw_bytes: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: Some(UserPromptStatus::CancelledQueued),
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
        };
        let hist_json = serde_json::to_string(&history_item).unwrap_or_default();
        assert!(hist_json.contains(r#""promptStatus":"cancelled_queued""#));
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(&hist_json).ok(),
            Some(history_item)
        );

        let legacy_hist_json = format!(
            r#"{{"stamp":{},"turnIndex":0,"itemKey":"user_1","kind":"user_prompt","mergeMode":"replace","isComplete":true,"text":"hello"}}"#,
            serde_json::to_string(&stamp1()).unwrap_or_default()
        );
        let legacy_hist: TimelineHistoryItem =
            serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_hist.prompt_status, None);
        assert!(
            serde_json::to_value(&legacy_hist)
                .unwrap_or_default()
                .get("promptStatus")
                .is_none()
        );

        let future_delta_json = r#"{"itemKey":"user_3","kind":"user_prompt","turnIndex":2,"isComplete":true,"textDelta":"hi","promptStatus":"future_prompt_status"}"#;
        let future_delta: TimelineDelta =
            serde_json::from_str(future_delta_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_delta.prompt_status, Some(UserPromptStatus::Unknown));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_026_capabilities_superset_commands_and_effort_roundtrip_and_redaction() {
        let caps = HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_effort: true,
            supported_efforts: vec!["low".to_owned(), "medium".to_owned(), "high".to_owned()],
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            models: vec!["gpt-5.4".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![HarnessPermissionModeWire {
                id: "workspace-write".to_owned(),
                label: "工作区写入".to_owned(),
                description: None,
                dangerous: false,
            }],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        };
        let summary = SessionSummary {
            session_id: "sess-sup-1".to_owned(),
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Superset".to_owned()),
            generation: g1(),
            is_running: false,
            pending_approvals: 0,
            queued_inputs: 0,
            archived: false,
            capabilities: caps.clone(),
            model: Some("gpt-5.4".to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            git_branch: Some("main".to_owned()),
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            idle_warning: None,
            session_options: BTreeMap::new(),
        };
        let created = SessionCreatedResult {
            session_id: "sess-sup-1".to_owned(),
            generation: g1(),
            capabilities: caps,
        };
        assert_eq!(
            serde_json::from_str::<SessionSummary>(
                &serde_json::to_string(&summary).unwrap_or_default()
            )
            .ok(),
            Some(summary)
        );
        assert_eq!(
            serde_json::from_str::<SessionCreatedResult>(
                &serde_json::to_string(&created).unwrap_or_default()
            )
            .ok(),
            Some(created)
        );

        let commands = vec![
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: "sess-sup-1".to_owned(),
                text: "analyze".to_owned(),
                attachment_blob_ids: vec![],
                effort: Some("high".to_owned()),
                turn_options: BTreeMap::new(),
            }),
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: "thr-1".to_owned(),
                title: None,
                text: Some("go".to_owned()),
                attachment_blob_ids: vec![],
                effort: Some("medium".to_owned()),
                turn_options: BTreeMap::new(),
            }),
            CommandPayload::SessionSteer(SessionSteerParams {
                session_id: "sess-sup-1".to_owned(),
                text: "secret-steer-text".to_owned(),
                attachment_blob_ids: vec!["blob-steer".to_owned()],
            }),
            CommandPayload::SessionFork(SessionForkParams {
                session_id: "sess-sup-1".to_owned(),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            CommandPayload::SessionRevert(SessionRevertParams {
                session_id: "sess-sup-1".to_owned(),
                before_turn_index: 1,
            }),
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: "sess-sup-1".to_owned(),
                target: ReviewTargetWire::UncommittedChanges,
            }),
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: "sess-sup-1".to_owned(),
                target: ReviewTargetWire::BaseBranch {
                    branch: "main".to_owned(),
                },
            }),
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: "sess-sup-1".to_owned(),
                target: ReviewTargetWire::Commit {
                    sha: "abcdef1".to_owned(),
                    title: Some("feat: superset".to_owned()),
                },
            }),
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: "sess-sup-1".to_owned(),
                target: ReviewTargetWire::Custom {
                    instructions: "secret-review-prompt".to_owned(),
                },
            }),
        ];
        for cmd in &commands {
            let encoded = crate::codec::encode_frame_bytes(&ClientFrame::Command {
                request_id: "req-24".to_owned(),
                command: cmd.clone(),
            })
            .unwrap_or_default();
            let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(encoded))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                decoded,
                ClientFrame::Command {
                    request_id: "req-24".to_owned(),
                    command: cmd.clone(),
                }
            );
        }

        // 脱敏 Debug：steer 正文与 custom 指令不得泄露到日志。
        let steer_dbg = format!("{:?}", commands[2]);
        assert!(!steer_dbg.contains("secret-steer-text"));
        assert!(steer_dbg.contains("[REDACTED]"));
        let custom_dbg = format!("{:?}", commands[8]);
        assert!(!custom_dbg.contains("secret-review-prompt"));
        assert!(custom_dbg.contains("[REDACTED]"));

        // Wire 形态约束与负向反序列化断言：SessionSteerParams 不得暴露 expectedTurnId，非法 ReviewTarget / beforeTurnIndex 必须拒绝。
        let steer_wire = serde_json::to_string(&commands[2]).unwrap_or_default();
        assert!(!steer_wire.contains("expectedTurnId"));
        assert!(serde_json::from_str::<ReviewTargetWire>(r#"{"type":"baseBranch"}"#).is_err());
        assert!(serde_json::from_str::<ReviewTargetWire>(r#"{"type":"bogus"}"#).is_err());
        assert!(
            serde_json::from_str::<SessionRevertParams>(
                r#"{"sessionId":"s1","beforeTurnIndex":-1}"#
            )
            .is_err()
        );
        assert!(serde_json::from_str::<SessionRevertParams>(r#"{"sessionId":"s1"}"#).is_err());

        let responses = vec![
            CommandResponse::SessionSteer(SessionSteeredResult {
                session_id: "sess-sup-1".to_owned(),
                run_id: "run-2".to_owned(),
                turn_id: "turn-2".to_owned(),
            }),
            CommandResponse::SessionFork(SessionForkedResult {
                source_session_id: "sess-sup-1".to_owned(),
                forked_session_id: "sess-sup-2".to_owned(),
                generation: g1(),
            }),
            CommandResponse::SessionRevert(SessionRevertedResult {
                session_id: "sess-sup-1".to_owned(),
                generation: g1(),
                reverted_to_turn_index: 1,
                filesystem_unchanged: true,
            }),
            CommandResponse::SessionReview(SessionReviewStartedResult {
                session_id: "sess-sup-1".to_owned(),
                run_id: "rev-1".to_owned(),
                generation: g1(),
            }),
        ];
        for resp in responses {
            let frame = ServerFrame::CommandResult {
                request_id: "req-24-resp".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let raw = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(raw))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_027_file_diff_and_turn_usage_roundtrip_and_redaction() {
        let diff_payload = FileDiffPayload {
            item_id: "item-9".to_owned(),
            files: vec![FileDiffEntry {
                path: "crates/contract/src/lib.rs".to_owned(),
                kind: FileDiffChangeKind::Update,
                move_path: Some("crates/contract/src/protocol.rs".to_owned()),
                byte_len: 20480,
                preview: "@@ -1,2 +1,3 @@\n+secret-code-line".to_owned(),
                truncated: true,
                diff_blob_id: Some("df-0123456789abcdef0123456789abcdef".to_owned()),
            }],
            total_raw_bytes: 20480,
        };
        let entry_dbg = format!("{:?}", diff_payload.files[0]);
        assert!(!entry_dbg.contains("secret-code-line"));
        assert!(!entry_dbg.contains("crates/contract/src/lib.rs"));
        assert!(!entry_dbg.contains("crates/contract/src/protocol.rs"));
        assert!(entry_dbg.contains("[REDACTED]"));

        let usage_payload = TurnUsagePayload {
            last: TokenUsageBreakdownWire {
                input_tokens: 1200,
                cached_input_tokens: 300,
                cache_write_input_tokens: 50,
                output_tokens: 450,
                reasoning_output_tokens: 100,
                total_tokens: 2100,
            },
            total: TokenUsageBreakdownWire {
                input_tokens: 4200,
                cached_input_tokens: 800,
                cache_write_input_tokens: 150,
                output_tokens: 1650,
                reasoning_output_tokens: 300,
                total_tokens: 7100,
            },
            model_context_window: Some(258_400),
        };

        let diff_delta = TimelineDelta {
            item_key: "t1:diff:item-9".to_owned(),
            kind: TimelineItemKind::FileDiff,
            turn_index: 1,
            is_complete: false,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: Some(diff_payload.clone()),
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let usage_delta = TimelineDelta {
            item_key: "t1:usage".to_owned(),
            kind: TimelineItemKind::TurnUsage,
            turn_index: 1,
            is_complete: true,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: Some(usage_payload),
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let history_item = TimelineHistoryItem {
            stamp: stamp1(),
            turn_index: 1,
            item_key: "t1:diff:item-9".to_owned(),
            kind: TimelineItemKind::FileDiff,
            merge_mode: DeltaMergeMode::Replace,
            is_complete: true,
            text: String::new(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: Some(diff_payload),
            turn_usage: Some(usage_payload),
            compacted_at_ms: None,
            created_at_ms: None,
            payload_raw_bytes: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
        };
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(
                &serde_json::to_string(&diff_delta).unwrap_or_default()
            )
            .ok(),
            Some(diff_delta)
        );
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(
                &serde_json::to_string(&usage_delta).unwrap_or_default()
            )
            .ok(),
            Some(usage_delta)
        );
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(
                &serde_json::to_string(&history_item).unwrap_or_default()
            )
            .ok(),
            Some(history_item)
        );
    }

    #[test]
    fn prot_028_omits_absent_diff_and_usage_fields() {
        let plain_delta = TimelineDelta {
            item_key: "k-plain".to_owned(),
            kind: TimelineItemKind::AssistantMessage,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("ok".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let plain_json = serde_json::to_string(&plain_delta).unwrap_or_default();
        assert!(!plain_json.contains("fileDiff"));
        assert!(!plain_json.contains("turnUsage"));
        assert!(!plain_json.contains("createdAtMs"));

        let legacy_delta: TimelineDelta = serde_json::from_str(
            r#"{"itemKey":"k-legacy","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"ok"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_delta.created_at_ms, None);

        let ts_delta = TimelineDelta {
            created_at_ms: Some(1_733_740_920_000),
            ..plain_delta
        };
        let ts_json = serde_json::to_string(&ts_delta).unwrap_or_default();
        assert!(ts_json.contains(r#""createdAtMs":1733740920000"#));
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(&ts_json).ok(),
            Some(ts_delta)
        );

        let legacy_hist_json = format!(
            r#"{{"stamp":{},"turnIndex":0,"itemKey":"u1","kind":"user_prompt","mergeMode":"replace","isComplete":true,"text":"hi"}}"#,
            serde_json::to_string(&stamp1()).unwrap_or_default()
        );
        let legacy_history: TimelineHistoryItem =
            serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_history.created_at_ms, None);
        let ts_history = TimelineHistoryItem {
            created_at_ms: Some(1_733_740_920_000),
            ..legacy_history
        };
        let ts_hist_json = serde_json::to_string(&ts_history).unwrap_or_default();
        assert!(ts_hist_json.contains(r#""createdAtMs":1733740920000"#));
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(&ts_hist_json).ok(),
            Some(ts_history)
        );
    }

    #[test]
    fn prot_028_forward_compat_unknown_and_legacy_defaults() {
        let future_track: DriverTrackWire =
            serde_json::from_str(r#""future_driver_track""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_track, DriverTrackWire::Unknown);

        let future_kind: FileDiffChangeKind =
            serde_json::from_str(r#""rename_only""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_kind, FileDiffChangeKind::Unknown);

        let future_item_kind: TimelineItemKind =
            serde_json::from_str(r#""future_timeline_kind""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_item_kind, TimelineItemKind::Unknown);

        // 省略 capabilities / effort 的旧版 JSON 样本应无损填充默认值。
        let legacy_prompt: SessionPromptParams =
            serde_json::from_str(r#"{"sessionId":"s1","text":"hi","attachmentBlobIds":[]}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_prompt.effort, None);

        let legacy_created: SessionCreatedResult = serde_json::from_str(&format!(
            r#"{{"sessionId":"s1","generation":"{}"}}"#,
            g1().encode_token()
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_created.capabilities, HarnessCapabilities::default());

        let legacy_caps: HarnessCapabilities =
            serde_json::from_str("{}").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_caps.driver_track, DriverTrackWire::Unknown);
        assert!(!legacy_caps.supports_steer);
    }

    #[test]
    fn external_session_preview_result_truncated_roundtrip_and_compat() {
        let legacy: ExternalSessionPreviewResult = serde_json::from_str(
            r#"{"nativeSessionId":"nat-legacy","items":[{"kind":"assistant_message","text":"ok","isComplete":true}]}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!legacy.truncated);

        let truncated_res = ExternalSessionPreviewResult {
            native_session_id: "nat-trunc".to_owned(),
            items: vec![ExternalPreviewItem {
                kind: TimelineItemKind::UserPrompt,
                text: "short".to_owned(),
                is_complete: true,
                subagent_session_id: None,
            }],
            truncated: true,
        };
        let json_val = serde_json::to_value(&truncated_res).unwrap_or_default();
        assert_eq!(json_val["truncated"], true);

        let frame = ServerFrame::CommandResult {
            request_id: "req-preview-trunc".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(truncated_res),
            },
        };
        let encoded = crate::codec::encode_frame_bytes(&frame).unwrap_or_else(|e| panic!("{e}"));
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ServerFrame =
            crate::codec::read_frame(&mut cursor).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded, frame);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_030_031_032_workbench_c01_contracts_compat_and_redaction() {
        let caps = HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_effort: true,
            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            models: vec!["gpt-5.4".to_owned(), "o4-mini".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "工作区编辑".to_owned(),
                    description: Some("受控修改工作区文件".to_owned()),
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "danger-full-access".to_owned(),
                    label: "完全访问".to_owned(),
                    description: Some("免确认执行".to_owned()),
                    dangerous: true,
                },
            ],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        };

        let summary_full = SessionSummary {
            session_id: "sess-c01".to_owned(),
            workspace_path: "/secret/workspace/path_SENTINEL".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("敏感会话标题_SENTINEL".to_owned()),
            generation: g1(),
            is_running: false,
            pending_approvals: 0,
            queued_inputs: 0,
            archived: false,
            capabilities: caps.clone(),
            model: Some("gpt-5.4".to_owned()),
            permission_mode: Some("danger-full-access".to_owned()),
            git_branch: Some("feat/c01".to_owned()),
            is_worktree: true,
            worktree_path: Some("/secret/worktree/dir_SENTINEL".to_owned()),
            worktree_cleaned: false,
            idle_warning: None,
            session_options: BTreeMap::new(),
        };

        // 脱敏 Debug 校验：绝不泄露物理工作区路径、worktree 路径与标题原文。
        let rename_with_title = SessionRenameParams {
            session_id: "sess-c01".to_owned(),
            title: Some("敏感会话标题_SENTINEL".to_owned()),
        };
        let rename_dbg = format!("{rename_with_title:?}");
        assert!(!rename_dbg.contains("敏感会话标题_SENTINEL"));
        assert!(rename_dbg.contains("[REDACTED]"));

        let create_full = SessionCreateParams {
            workspace_path: "/secret/workspace/path_SENTINEL".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("敏感会话标题_SENTINEL".to_owned()),
            model: Some("gpt-5.4".to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/wt-1".to_owned()),
            session_options: BTreeMap::new(),
        };
        let create_dbg = format!("{create_full:?}");
        assert!(!create_dbg.contains("path_SENTINEL"));
        assert!(!create_dbg.contains("敏感会话标题_SENTINEL"));
        assert!(create_dbg.contains("[REDACTED]"));

        let summary_dbg = format!("{summary_full:?}");
        assert!(!summary_dbg.contains("path_SENTINEL"));
        assert!(!summary_dbg.contains("敏感会话标题_SENTINEL"));
        assert!(!summary_dbg.contains("dir_SENTINEL"));
        assert!(summary_dbg.contains("[REDACTED]"));

        // session_rename(title: None) 显式保留 "title": null 以表达清空恢复默认。
        let rename_clear = SessionRenameParams {
            session_id: "sess-c01".to_owned(),
            title: None,
        };
        let rename_clear_json = serde_json::to_value(&rename_clear).unwrap_or_default();
        assert_eq!(
            rename_clear_json.get("title"),
            Some(&serde_json::Value::Null)
        );

        let commands = vec![
            CommandPayload::SessionCreate(create_full),
            CommandPayload::SessionRename(rename_with_title),
            CommandPayload::SessionRename(rename_clear),
            CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                session_id: "sess-c01".to_owned(),
                model: Some("o4-mini".to_owned()),
                permission_mode: Some("workspace-write".to_owned()),
                session_options: BTreeMap::new(),
            }),
            CommandPayload::SessionFork(SessionForkParams {
                session_id: "sess-c01".to_owned(),
                use_worktree: Some(true),
                base_branch: Some("main".to_owned()),
                new_branch: Some("feat/fork-wt".to_owned()),
            }),
            CommandPayload::SessionArchive(SessionArchiveParams {
                session_id: "sess-c01".to_owned(),
                archived: true,
                cleanup_worktree: true,
            }),
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: "sess-c01".to_owned(),
                cleanup_worktree: true,
            }),
            CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("read-only".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            }),
            CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                request_id: "preq_01".to_owned(),
                approve: true,
                granted_role: Some(RemotePeerRole::Notifier),
            }),
        ];
        for cmd in &commands {
            let frame = ClientFrame::Command {
                request_id: "req-c01".to_owned(),
                command: cmd.clone(),
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        let responses = vec![
            CommandResponse::SessionRename(summary_full.clone()),
            CommandResponse::SessionConfigUpdate(summary_full.clone()),
            CommandResponse::HarnessConfigList(HarnessConfigListResult {
                harnesses: Vec::new(),
                available_catalog: Vec::new(),
            }),
        ];
        for resp in responses {
            let frame = ServerFrame::CommandResult {
                request_id: "req-c01-resp".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        // 旧版 JSON 缺省与多余历史字段忽略向后兼容验证。
        let legacy_list: HarnessConfigListResult = serde_json::from_str(
            r#"{"harnesses":[],"globalMaxConcurrentProcesses":8,"activeRootProcesses":0}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(legacy_list.harnesses.is_empty());

        let omitted_max_upd: HarnessConfigUpdateParams =
            serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(omitted_max_upd.custom_program, None);
        assert_eq!(omitted_max_upd.default_permission_mode, None);

        let legacy_archive: SessionArchiveParams =
            serde_json::from_str(r#"{"sessionId":"s1","archived":true}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert!(!legacy_archive.cleanup_worktree);

        let legacy_del: SessionDeleteHardParams =
            serde_json::from_str(r#"{"sessionId":"s1"}"#).unwrap_or_else(|e| panic!("{e}"));
        assert!(!legacy_del.cleanup_worktree);

        let legacy_decide: PairingRequestDecideParams =
            serde_json::from_str(r#"{"requestId":"preq_1","approve":true}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_decide.granted_role, None);

        let unknown_role_decide: PairingRequestDecideParams = serde_json::from_str(
            r#"{"requestId":"preq_1","approve":true,"grantedRole":"future_peer_role"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            unknown_role_decide.granted_role,
            Some(RemotePeerRole::Unknown)
        );

        let legacy_summary: SessionSummary = serde_json::from_str(
            r#"{"sessionId":"s-old","workspacePath":"/w","harnessId":"codex","title":null,"generation":"tg1_00000000000000a1_0000000000000001","isRunning":false,"pendingApprovals":0}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!legacy_summary.is_worktree);
        assert!(!legacy_summary.worktree_cleaned);
        assert_eq!(legacy_summary.worktree_path, None);
        assert_eq!(legacy_summary.model, None);
        assert_eq!(legacy_summary.permission_mode, None);
        assert_eq!(legacy_summary.git_branch, None);
        assert!(legacy_summary.capabilities.models.is_empty());
        assert!(legacy_summary.capabilities.permission_modes.is_empty());
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_033_034_035_workbench_c02_contracts_compat_and_redaction() {
        assert_eq!(WORKSPACE_READ_FILE_MAX_BYTES, 512 * 1024);
        assert_eq!(WORKSPACE_READ_FILE_INLINE_MAX_BYTES, 128 * 1024);
        const {
            assert!(WORKSPACE_READ_FILE_INLINE_MAX_BYTES < MAX_CONTROL_FRAME_BYTES);
        }

        // 1. PlanChecklist 编解码、旧版兼容、Unknown 兜底与脱敏 Debug
        let checklist = PlanChecklistPayload {
            title: Some("计划标题_SENTINEL".to_owned()),
            items: vec![
                PlanChecklistItem {
                    id: "step-1".to_owned(),
                    text: "步骤秘文_SENTINEL_1".to_owned(),
                    status: PlanChecklistItemStatus::Completed,
                },
                PlanChecklistItem {
                    id: "step-2".to_owned(),
                    text: "步骤秘文_SENTINEL_2".to_owned(),
                    status: PlanChecklistItemStatus::InProgress,
                },
                PlanChecklistItem {
                    id: "step-3".to_owned(),
                    text: "步骤秘文_SENTINEL_3".to_owned(),
                    status: PlanChecklistItemStatus::Pending,
                },
            ],
        };
        let checklist_delta = TimelineDelta {
            item_key: "plan:t1".to_owned(),
            kind: TimelineItemKind::PlanChecklist,
            turn_index: 1,
            is_complete: false,
            text_delta: None,
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: Some(checklist.clone()),
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let checklist_history = TimelineHistoryItem {
            stamp: stamp1(),
            turn_index: 1,
            item_key: "plan:t1".to_owned(),
            kind: TimelineItemKind::PlanChecklist,
            merge_mode: DeltaMergeMode::Replace,
            is_complete: true,
            text: String::new(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            compacted_at_ms: None,
            created_at_ms: None,
            payload_raw_bytes: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: Some(checklist.clone()),
            elicitation_card: None,
            diagnostic_notice: None,
        };
        let checklist_dbg = format!("{checklist_delta:?} {checklist_history:?}");
        assert!(!checklist_dbg.contains("计划标题_SENTINEL"));
        assert!(!checklist_dbg.contains("步骤秘文_SENTINEL"));
        assert!(checklist_dbg.contains("[REDACTED]"));

        let checklist_frame = ServerFrame::StreamDelta {
            subscription_id: "sub-c02".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-c02".to_owned(),
                stamp: stamp1(),
                merge_mode: DeltaMergeMode::Replace,
                coalesced: false,
                delta: checklist_delta.clone(),
            },
        };
        let raw_plan = crate::codec::encode_frame_bytes(&checklist_frame).unwrap_or_default();
        let decoded_plan: ServerFrame =
            crate::codec::read_frame(&mut std::io::Cursor::new(raw_plan))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(decoded_plan, checklist_frame);
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(
                &serde_json::to_string(&checklist_history).unwrap_or_default()
            )
            .ok(),
            Some(checklist_history)
        );
        let future_step_status: PlanChecklistItemStatus =
            serde_json::from_str(r#""future_step_status""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_step_status, PlanChecklistItemStatus::Unknown);

        // 2. ElicitationCard 与 elicitation_respond 编解码、闭合枚举失败关闭及脱敏
        let pending_card = ElicitationCardPayload {
            elicitation_id: "el-1".to_owned(),
            mode: ElicitationMode::Form,
            status: ElicitationCardStatus::Pending,
            questions: vec![ElicitationQuestionWire {
                id: "q-1".to_owned(),
                short_stem: Some("stem_SENTINEL".to_owned()),
                prompt: "prompt_SENTINEL".to_owned(),
                multi_select: true,
                options: vec![ElicitationOptionWire {
                    id: "opt-1".to_owned(),
                    label: "label_SENTINEL".to_owned(),
                    description: Some("desc_SENTINEL".to_owned()),
                    recommended: true,
                }],
            }],
            allow_custom_input: true,
            subagent_session_id: Some("sub-c02".to_owned()),
            submitted_answer: None,
            url_auth: None,
        };
        let submitted_card = ElicitationCardPayload {
            status: ElicitationCardStatus::Submitted,
            submitted_answer: Some(ElicitationAnswerSnapshot {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "q-1".to_owned(),
                    selected_option_ids: vec!["opt-1".to_owned()],
                }],
                custom_note: Some("note_SENTINEL".to_owned()),
            }),
            ..pending_card.clone()
        };
        let card_delta = TimelineDelta {
            item_key: "elicit:el-1".to_owned(),
            kind: TimelineItemKind::ElicitationCard,
            turn_index: 2,
            is_complete: true,
            text_delta: None,
            subagent_session_id: Some("sub-c02".to_owned()),
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: Some(submitted_card.clone()),
            diagnostic_notice: None,
            created_at_ms: None,
        };
        let card_history = TimelineHistoryItem {
            stamp: stamp1(),
            turn_index: 2,
            item_key: "elicit:el-1".to_owned(),
            kind: TimelineItemKind::ElicitationCard,
            merge_mode: DeltaMergeMode::Replace,
            is_complete: true,
            text: String::new(),
            subagent_session_id: Some("sub-c02".to_owned()),
            delegation: None,
            approval_card: None,
            compacted_at_ms: None,
            created_at_ms: None,
            payload_raw_bytes: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: Some(submitted_card),
            diagnostic_notice: None,
        };
        let card_dbg = format!("{pending_card:?} {card_delta:?} {card_history:?}");
        for sentinel in [
            "stem_SENTINEL",
            "prompt_SENTINEL",
            "label_SENTINEL",
            "desc_SENTINEL",
            "note_SENTINEL",
        ] {
            assert!(!card_dbg.contains(sentinel));
        }
        assert!(card_dbg.contains("[REDACTED]"));

        assert_eq!(
            serde_json::from_str::<TimelineDelta>(
                &serde_json::to_string(&card_delta).unwrap_or_default()
            )
            .ok(),
            Some(card_delta)
        );
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(
                &serde_json::to_string(&card_history).unwrap_or_default()
            )
            .ok(),
            Some(card_history)
        );
        let future_card_status: ElicitationCardStatus =
            serde_json::from_str(r#""future_card_status""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_card_status, ElicitationCardStatus::Unknown);
        // 闭合裁决枚举未知变体必须失败关闭。
        assert!(
            serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"future_decision"}"#)
                .is_err()
        );

        // 旧版时间线样本省略 planChecklist / elicitationCard 时必须兼容解码为 None。
        let legacy_delta: TimelineDelta = serde_json::from_str(
            r#"{"itemKey":"a-1","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"ok"}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_delta.plan_checklist, None);
        assert_eq!(legacy_delta.elicitation_card, None);
        let legacy_hist_json = format!(
            r#"{{"stamp":{},"turnIndex":0,"itemKey":"a-1","kind":"assistant_message","mergeMode":"replace","isComplete":true,"text":"ok"}}"#,
            serde_json::to_string(&stamp1()).unwrap_or_default()
        );
        let legacy_hist: TimelineHistoryItem =
            serde_json::from_str(&legacy_hist_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_hist.plan_checklist, None);
        assert_eq!(legacy_hist.elicitation_card, None);

        // 3. 三条新增指令与响应往返及脱敏 Debug 校验
        let cmd_submit = ElicitationRespondParams {
            session_id: "sess-c02".to_owned(),
            elicitation_id: "el-1".to_owned(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "q-1".to_owned(),
                    selected_option_ids: vec!["opt-1".to_owned()],
                }],
                custom_note: Some("note_SENTINEL".to_owned()),
            },
        };
        let cmd_submit_dbg = format!("{cmd_submit:?}");
        assert!(!cmd_submit_dbg.contains("note_SENTINEL"));
        assert!(cmd_submit_dbg.contains("[REDACTED]"));

        let cmd_files = WorkspaceFilesListParams {
            session_id: "sess-c02".to_owned(),
            changed_only: true,
            path_prefix: Some("secret_prefix_SENTINEL".to_owned()),
        };
        let cmd_files_dbg = format!("{cmd_files:?}");
        assert!(!cmd_files_dbg.contains("secret_prefix_SENTINEL"));
        assert!(cmd_files_dbg.contains("[REDACTED]"));

        let cmd_read = WorkspaceReadFileParams {
            session_id: "sess-c02".to_owned(),
            path: "secret_path_SENTINEL.rs".to_owned(),
            include_base: true,
        };
        let cmd_read_dbg = format!("{cmd_read:?}");
        assert!(!cmd_read_dbg.contains("secret_path_SENTINEL"));
        assert!(cmd_read_dbg.contains("[REDACTED]"));

        for cmd in [
            CommandPayload::ElicitationRespond(cmd_submit),
            CommandPayload::ElicitationRespond(ElicitationRespondParams {
                session_id: "sess-c02".to_owned(),
                elicitation_id: "el-2".to_owned(),
                decision: ElicitationDecisionInput::Cancelled,
            }),
            CommandPayload::WorkspaceFilesList(cmd_files),
            CommandPayload::WorkspaceReadFile(cmd_read),
        ] {
            let frame = ClientFrame::Command {
                request_id: "req-c02".to_owned(),
                command: cmd,
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        let files_res = WorkspaceFilesListResult {
            session_id: "sess-c02".to_owned(),
            files: vec![WorkspaceFileEntryWire {
                path: "secret_path_SENTINEL.rs".to_owned(),
                change_kind: Some(WorkspaceFileChangeKind::Modified),
                additions: Some(12),
                deletions: Some(3),
            }],
            truncated: true,
            total_count: Some(256),
        };
        let files_res_dbg = format!("{files_res:?}");
        assert!(!files_res_dbg.contains("secret_path_SENTINEL"));
        assert!(files_res_dbg.contains("files_len: 1"));

        let read_inline_res = WorkspaceReadFileResult {
            session_id: "sess-c02".to_owned(),
            path: "secret_path_SENTINEL.rs".to_owned(),
            content: Some("secret_content_SENTINEL".to_owned()),
            base_content: Some("secret_base_SENTINEL".to_owned()),
            content_blob_id: None,
            base_content_blob_id: None,
            is_binary: false,
            exceeds_size_limit: false,
            byte_len: 23,
            base_byte_len: Some(20),
        };
        let read_blob_res = WorkspaceReadFileResult {
            session_id: "sess-c02".to_owned(),
            path: "secret_large_SENTINEL.rs".to_owned(),
            content: None,
            base_content: None,
            content_blob_id: Some("ws-blob-cur-01".to_owned()),
            base_content_blob_id: Some("ws-blob-base-01".to_owned()),
            is_binary: false,
            exceeds_size_limit: false,
            byte_len: 200 * 1024,
            base_byte_len: Some(190 * 1024),
        };
        let read_dbg = format!("{read_inline_res:?} {read_blob_res:?}");
        for sentinel in [
            "secret_path_SENTINEL",
            "secret_large_SENTINEL",
            "secret_content_SENTINEL",
            "secret_base_SENTINEL",
        ] {
            assert!(!read_dbg.contains(sentinel));
        }
        assert!(read_dbg.contains("[REDACTED]"));

        for resp in [
            CommandResponse::ElicitationRespond(ElicitationRespondedResult {
                session_id: "sess-c02".to_owned(),
                elicitation_id: "el-1".to_owned(),
                status: ElicitationCardStatus::Submitted,
            }),
            CommandResponse::WorkspaceFilesList(files_res),
            CommandResponse::WorkspaceReadFile(read_inline_res),
            CommandResponse::WorkspaceReadFile(read_blob_res),
        ] {
            let frame = ServerFrame::CommandResult {
                request_id: "req-c02-resp".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }

        let future_change: WorkspaceFileChangeKind =
            serde_json::from_str(r#""future_change_kind""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_change, WorkspaceFileChangeKind::Unknown);

        // host_list_directories 请求/响应往返序列化与 Debug 全路径脱敏验证
        let dir_req_empty: CommandPayload =
            serde_json::from_str(r#"{"action":"host_list_directories","payload":{}}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            dir_req_empty,
            CommandPayload::HostListDirectories(HostListDirectoriesParams { path: None })
        );
        let dir_req_tilde = HostListDirectoriesParams {
            path: Some("~/secret_workspace_SENTINEL".to_owned()),
        };
        let dir_req_dbg = format!("{dir_req_tilde:?}");
        assert!(!dir_req_dbg.contains("secret_workspace_SENTINEL"));
        assert!(dir_req_dbg.contains("[REDACTED]"));

        let dir_res = HostListDirectoriesResult {
            current_path: "/home/secret_user_SENTINEL/projects".to_owned(),
            parent_path: Some("/home/secret_user_SENTINEL".to_owned()),
            home_path: Some("/home/secret_user_SENTINEL".to_owned()),
            roots: vec!["/".to_owned()],
            entries: vec![HostDirectoryEntryWire {
                name: "secret_repo_SENTINEL".to_owned(),
                path: "/home/secret_user_SENTINEL/projects/secret_repo_SENTINEL".to_owned(),
                is_git_repo: true,
            }],
            truncated: false,
        };
        let dir_res_debug = format!("{dir_res:?}");
        assert!(!dir_res_debug.contains("secret_user_SENTINEL"));
        assert!(!dir_res_debug.contains("secret_repo_SENTINEL"));
        assert!(dir_res_debug.contains("entries_len: 1"));

        let req_frame = ClientFrame::Command {
            request_id: "req-host-dirs".to_owned(),
            command: CommandPayload::HostListDirectories(dir_req_tilde),
        };
        let req_bytes = crate::codec::encode_frame_bytes(&req_frame).unwrap_or_default();
        let req_dec: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(req_bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(req_dec, req_frame);

        let resp_frame = ServerFrame::CommandResult {
            request_id: "req-host-dirs".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HostListDirectories(dir_res),
            },
        };
        let resp_bytes = crate::codec::encode_frame_bytes(&resp_frame).unwrap_or_default();
        let resp_dec: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(resp_bytes))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(resp_dec, resp_frame);

        // host_create_directory 请求/响应往返序列化与 Debug 全路径脱敏验证
        let create_req_json = r#"{"action":"host_create_directory","payload":{"parentPath":"~/secret_parent_SENTINEL","name":"secret_dir_SENTINEL"}}"#;
        let create_cmd: CommandPayload =
            serde_json::from_str(create_req_json).unwrap_or_else(|e| panic!("{e}"));
        let create_params = HostCreateDirectoryParams {
            parent_path: "~/secret_parent_SENTINEL".to_owned(),
            name: "secret_dir_SENTINEL".to_owned(),
        };
        assert_eq!(
            create_cmd,
            CommandPayload::HostCreateDirectory(create_params.clone())
        );
        let create_params_dbg = format!("{create_params:?}");
        assert!(!create_params_dbg.contains("secret_parent_SENTINEL"));
        assert!(!create_params_dbg.contains("secret_dir_SENTINEL"));
        assert!(create_params_dbg.contains("[REDACTED]"));

        let create_res = HostCreateDirectoryResult {
            path: "/home/secret_parent_SENTINEL/secret_dir_SENTINEL".to_owned(),
            name: "secret_dir_SENTINEL".to_owned(),
            parent_path: "/home/secret_parent_SENTINEL".to_owned(),
        };
        let create_res_dbg = format!("{create_res:?}");
        assert!(!create_res_dbg.contains("secret_parent_SENTINEL"));
        assert!(!create_res_dbg.contains("secret_dir_SENTINEL"));
        assert!(create_res_dbg.contains("has_path: true"));
        assert!(create_res_dbg.contains("has_name: true"));
        assert!(create_res_dbg.contains("has_parent_path: true"));

        let create_req_frame = ClientFrame::Command {
            request_id: "req-host-create-dir".to_owned(),
            command: CommandPayload::HostCreateDirectory(create_params),
        };
        let create_req_bytes =
            crate::codec::encode_frame_bytes(&create_req_frame).unwrap_or_default();
        let create_req_dec: ClientFrame =
            crate::codec::read_frame(&mut std::io::Cursor::new(create_req_bytes))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(create_req_dec, create_req_frame);

        let create_resp_frame = ServerFrame::CommandResult {
            request_id: "req-host-create-dir".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HostCreateDirectory(create_res),
            },
        };
        let create_resp_bytes =
            crate::codec::encode_frame_bytes(&create_resp_frame).unwrap_or_default();
        let create_resp_dec: ServerFrame =
            crate::codec::read_frame(&mut std::io::Cursor::new(create_resp_bytes))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(create_resp_dec, create_resp_frame);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_042_to_044_idle_warning_reload_env_and_declarative_harness_contracts() {
        // PROT-042: TurnIdleWarningPayload 与 SessionSummary.idle_warning 往返、省略、旧版兼容与脱敏 Debug
        let warning = TurnIdleWarningPayload {
            idle_secs: 605,
            triggered_at_ms: 1_796_401_000_000,
        };
        let summary_with_warning = SessionSummary {
            session_id: "sess-idle-1".to_owned(),
            workspace_path: "/secret/ws_SENTINEL".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("秘密标题_SENTINEL".to_owned()),
            generation: g1(),
            is_running: true,
            pending_approvals: 0,
            queued_inputs: 0,
            archived: false,
            capabilities: HarnessCapabilities::default(),
            model: None,
            permission_mode: None,
            git_branch: None,
            is_worktree: true,
            worktree_path: Some("/secret/wt_SENTINEL".to_owned()),
            worktree_cleaned: false,
            idle_warning: Some(warning),
            session_options: BTreeMap::new(),
        };
        let watch_warning_frame = ServerFrame::WatchUpdate {
            subscription_id: "sub-idle".to_owned(),
            revision: 11,
            state: WatchState::SessionsSummary(vec![summary_with_warning.clone()]),
        };
        let watch_bytes =
            crate::codec::encode_frame_bytes(&watch_warning_frame).unwrap_or_default();
        let watch_dec: ServerFrame =
            crate::codec::read_frame(&mut std::io::Cursor::new(watch_bytes))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(watch_dec, watch_warning_frame);

        let warning_json = serde_json::to_value(&summary_with_warning).unwrap_or_default();
        assert_eq!(warning_json["idleWarning"]["idleSecs"], 605);
        assert_eq!(
            warning_json["idleWarning"]["triggeredAtMs"],
            1_796_401_000_000_i64
        );

        let summary_dbg = format!("{summary_with_warning:?}");
        assert!(!summary_dbg.contains("ws_SENTINEL"));
        assert!(!summary_dbg.contains("wt_SENTINEL"));
        assert!(!summary_dbg.contains("秘密标题_SENTINEL"));
        assert!(summary_dbg.contains("idle_warning: Some"));
        assert!(summary_dbg.contains("[REDACTED]"));

        // 省略 idleWarning 的旧版 v1 SessionSummary 必须解码为 None 且重新序列化省略该键
        let legacy_summary_json = format!(
            r#"{{"sessionId":"sess-v1-idle","workspacePath":"/work","harnessId":"codex","title":null,"generation":"{}","isRunning":false,"pendingApprovals":0}}"#,
            g1().encode_token()
        );
        let legacy_summary: SessionSummary =
            serde_json::from_str(&legacy_summary_json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_summary.idle_warning, None);
        assert!(
            serde_json::to_value(&legacy_summary)
                .unwrap_or_default()
                .get("idleWarning")
                .is_none()
        );
        assert!(
            serde_json::from_str::<TurnIdleWarningPayload>(
                r#"{"idleSecs":"600","triggeredAtMs":1}"#
            )
            .is_err()
        );

        // PROT-043: harness_reload_env 往返、全量脱敏 Debug 与非法入参拒绝
        let reload_all_cmd: CommandPayload =
            serde_json::from_str(r#"{"action":"harness_reload_env","payload":{}}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            reload_all_cmd,
            CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams { harness_id: None })
        );
        let reload_single_params = HarnessReloadEnvParams {
            harness_id: Some("secret_harness_SENTINEL".to_owned()),
        };
        let reload_params_dbg = format!("{reload_single_params:?}");
        assert!(!reload_params_dbg.contains("secret_harness_SENTINEL"));
        assert!(reload_params_dbg.contains("[REDACTED]"));

        let reload_res = HarnessReloadEnvResult {
            env_revision: 7,
            path_entries_count: 14,
            reloaded_harness_ids: vec![
                "secret_harness_SENTINEL".to_owned(),
                "secret_path_ENV_SENTINEL".to_owned(),
            ],
            reloaded_at_ms: 1_796_401_100_000,
        };
        let reload_res_dbg = format!("{reload_res:?}");
        assert!(!reload_res_dbg.contains("secret_harness_SENTINEL"));
        assert!(!reload_res_dbg.contains("secret_path_ENV_SENTINEL"));
        assert!(reload_res_dbg.contains("reloaded_harness_count: 2"));
        assert!(reload_res_dbg.contains("env_revision: 7"));

        for frame in [
            ClientFrame::Command {
                request_id: "req-reload-all".to_owned(),
                command: reload_all_cmd,
            },
            ClientFrame::Command {
                request_id: "req-reload-one".to_owned(),
                command: CommandPayload::HarnessReloadEnv(reload_single_params),
            },
        ] {
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(decoded, frame);
        }
        let reload_resp_frame = ServerFrame::CommandResult {
            request_id: "req-reload-one".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::HarnessReloadEnv(reload_res),
            },
        };
        let reload_resp_bytes =
            crate::codec::encode_frame_bytes(&reload_resp_frame).unwrap_or_default();
        let reload_resp_dec: ServerFrame =
            crate::codec::read_frame(&mut std::io::Cursor::new(reload_resp_bytes))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(reload_resp_dec, reload_resp_frame);
        assert!(
            serde_json::from_str::<CommandPayload>(
                r#"{"action":"harness_reload_env","payload":{"harnessId":123}}"#
            )
            .is_err()
        );

        // PROT-044: 声明式按需集成配置扩展、HarnessCatalogEntry、harness_config_remove、脱敏 Debug 与旧版兼容
        let unknown_src: HarnessIntegrationSource =
            serde_json::from_str(r#""future_source_v9""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(unknown_src, HarnessIntegrationSource::Unknown);

        let catalog_entry = HarnessCatalogEntry {
            harness_id: "custom-claude-acp".to_owned(),
            display_name: "secret_display_SENTINEL".to_owned(),
            driver_track: DriverTrackWire::StandardAcp,
            default_args: vec!["--acp-secret-arg-SENTINEL".to_owned()],
            detected_program: Some("/opt/secret_bin_SENTINEL/claude-acp".to_owned()),
            installed: true,
            integrated: false,
        };
        let catalog_dbg = format!("{catalog_entry:?}");
        for s in [
            "secret_display_SENTINEL",
            "--acp-secret-arg-SENTINEL",
            "secret_bin_SENTINEL",
        ] {
            assert!(!catalog_dbg.contains(s));
        }
        assert!(catalog_dbg.contains("default_args_len: 1"));

        let item_ext = HarnessRuntimeConfigItem {
            harness_id: "custom-acp".to_owned(),
            enabled: true,
            custom_program: Some("/opt/secret_prog_SENTINEL".to_owned()),
            detected_program: Some("/usr/bin/secret_det_SENTINEL".to_owned()),
            default_permission_mode: None,
            capabilities: HarnessCapabilities::default(),
            display_name: Some("secret_name_SENTINEL".to_owned()),
            custom_args: vec!["--token=secret_arg_SENTINEL".to_owned()],
            source: Some(HarnessIntegrationSource::DeclarativeAcp),
            removable: true,
        };
        let item_dbg = format!("{item_ext:?}");
        for s in [
            "secret_prog_SENTINEL",
            "secret_det_SENTINEL",
            "secret_name_SENTINEL",
            "secret_arg_SENTINEL",
        ] {
            assert!(!item_dbg.contains(s));
        }
        assert!(item_dbg.contains("custom_args_len: 1"));

        let update_ext = HarnessConfigUpdateParams {
            harness_id: "custom-acp".to_owned(),
            enabled: true,
            custom_program: Some("/opt/secret_upd_SENTINEL".to_owned()),
            default_permission_mode: None,
            display_name: Some("secret_upd_name_SENTINEL".to_owned()),
            custom_args: Some(vec!["--secret-flag-SENTINEL".to_owned()]),
            source: Some(HarnessIntegrationSource::DeclarativeAcp),
        };
        let update_dbg = format!("{update_ext:?}");
        for s in [
            "secret_upd_SENTINEL",
            "secret_upd_name_SENTINEL",
            "secret_flag_SENTINEL",
        ] {
            assert!(!update_dbg.contains(s));
        }
        assert!(update_dbg.contains("custom_args_len: Some(1)"));

        let remove_params = HarnessConfigRemoveParams {
            harness_id: "secret_remove_id_SENTINEL".to_owned(),
        };
        let remove_res = HarnessConfigRemoveResult {
            harness_id: "secret_remove_id_SENTINEL".to_owned(),
            removed: true,
        };
        assert!(!format!("{remove_params:?}").contains("secret_remove_id_SENTINEL"));
        assert!(!format!("{remove_res:?}").contains("secret_remove_id_SENTINEL"));

        // 旧版 v1 HarnessRuntimeConfigItem / HarnessConfigListResult / HarnessConfigUpdateParams 省略新字段兼容
        let legacy_item: HarnessRuntimeConfigItem =
            serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_item.display_name, None);
        assert!(legacy_item.custom_args.is_empty());
        assert_eq!(legacy_item.source, None);
        assert!(!legacy_item.removable);
        let legacy_item_val = serde_json::to_value(&legacy_item).unwrap_or_default();
        assert!(legacy_item_val.get("removable").is_none());
        assert!(legacy_item_val.get("customArgs").is_none());

        let legacy_update: HarnessConfigUpdateParams =
            serde_json::from_str(r#"{"harnessId":"codex","enabled":true}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_update.display_name, None);
        assert_eq!(legacy_update.custom_args, None);
        assert_eq!(legacy_update.source, None);

        let list_ext = HarnessConfigListResult {
            harnesses: vec![item_ext],
            available_catalog: vec![catalog_entry],
        };
        for cmd in [
            CommandPayload::HarnessConfigUpdate(update_ext),
            CommandPayload::HarnessConfigRemove(remove_params),
        ] {
            let frame = ClientFrame::Command {
                request_id: "req-d1-cmd".to_owned(),
                command: cmd,
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let dec: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(dec, frame);
        }
        for resp in [
            CommandResponse::HarnessConfigList(list_ext),
            CommandResponse::HarnessConfigRemove(remove_res),
        ] {
            let frame = ServerFrame::CommandResult {
                request_id: "req-d1-resp".to_owned(),
                outcome: CommandOutcome::Ok { response: resp },
            };
            let bytes = crate::codec::encode_frame_bytes(&frame).unwrap_or_default();
            let dec: ServerFrame = crate::codec::read_frame(&mut std::io::Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(dec, frame);
        }

        assert!(
            serde_json::from_str::<CommandPayload>(
                r#"{"action":"harness_config_remove","payload":{}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn d10b_url_auth_contract_compat_and_redaction() {
        let url_card = ElicitationCardPayload {
            elicitation_id: "el-url-1".to_owned(),
            mode: ElicitationMode::Url,
            status: ElicitationCardStatus::Pending,
            questions: vec![],
            allow_custom_input: false,
            subagent_session_id: None,
            submitted_answer: None,
            url_auth: Some(ElicitationUrlAuthWire {
                scheme: "https".to_owned(),
                display_origin: "https://auth.example.com".to_owned(),
                display_host: "auth.example.com".to_owned(),
                display_path: "/oauth/authorize".to_owned(),
                has_query_params: true,
                message: Some("URL_MESSAGE_SENTINEL".to_owned()),
                browser_opened: true,
            }),
        };
        let url_dbg = format!("{url_card:?}");
        assert!(!url_dbg.contains("URL_MESSAGE_SENTINEL"));
        assert!(url_dbg.contains("auth.example.com"));
        assert!(url_dbg.contains("[REDACTED]"));

        // 旧版无 mode / urlAuth 的 ElicitationCardPayload 默认回退为 Form 与 None。
        let legacy_card: ElicitationCardPayload =
            serde_json::from_str(r#"{"elicitationId":"el-old","status":"pending","questions":[]}"#)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(legacy_card.mode, ElicitationMode::Form);
        assert_eq!(legacy_card.url_auth, None);

        // 未知 ElicitationMode / DiagnosticNoticeKind 降级为 Unknown；ElicitationDecisionInput 保持闭合。
        let future_mode: ElicitationMode =
            serde_json::from_str(r#""future_mode""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_mode, ElicitationMode::Unknown);
        let future_diag_kind: DiagnosticNoticeKind =
            serde_json::from_str(r#""future_diag""#).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(future_diag_kind, DiagnosticNoticeKind::Unknown);
        assert_eq!(
            serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"url_auth_completed"}"#)
                .ok(),
            Some(ElicitationDecisionInput::UrlAuthCompleted)
        );
        assert!(
            serde_json::from_str::<ElicitationDecisionInput>(r#"{"kind":"unknown_action"}"#)
                .is_err()
        );

        let open_cmd = CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
            session_id: "sess-1".to_owned(),
            elicitation_id: "el-url-1".to_owned(),
        });
        let open_resp = CommandResponse::ElicitationOpenUrl(ElicitationOpenUrlResult {
            session_id: "sess-1".to_owned(),
            elicitation_id: "el-url-1".to_owned(),
            opened: true,
        });
        assert_eq!(
            serde_json::from_str::<CommandPayload>(
                &serde_json::to_string(&open_cmd).unwrap_or_default()
            )
            .ok(),
            Some(open_cmd)
        );
        assert_eq!(
            serde_json::from_str::<CommandResponse>(
                &serde_json::to_string(&open_resp).unwrap_or_default()
            )
            .ok(),
            Some(open_resp)
        );
    }

    #[test]
    fn d10b_diagnostic_notice_contract_compat_and_redaction() {
        let notice = DiagnosticNoticePayload {
            notice_id: "diag-1".to_owned(),
            kind: DiagnosticNoticeKind::UnsupportedReverseRequest,
            method: Some("experimental/futurePrompt".to_owned()),
            summary: "SUMMARY_SENTINEL".to_owned(),
            subagent_session_id: None,
        };
        let notice_dbg = format!("{notice:?}");
        assert!(!notice_dbg.contains("SUMMARY_SENTINEL"));
        assert!(notice_dbg.contains("experimental/futurePrompt"));
        assert!(notice_dbg.contains("[REDACTED]"));

        let diag_delta = TimelineDelta {
            item_key: "diag:diag-1".to_owned(),
            kind: TimelineItemKind::DiagnosticNotice,
            turn_index: 1,
            is_complete: true,
            text_delta: Some("notice".to_owned()),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: Some(notice.clone()),
            created_at_ms: None,
        };
        let diag_history = TimelineHistoryItem {
            stamp: stamp1(),
            turn_index: 1,
            item_key: "diag:diag-1".to_owned(),
            kind: TimelineItemKind::DiagnosticNotice,
            merge_mode: DeltaMergeMode::Replace,
            is_complete: true,
            text: "notice".to_owned(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            compacted_at_ms: None,
            created_at_ms: None,
            payload_raw_bytes: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: Some(notice),
        };
        assert_eq!(
            serde_json::from_str::<TimelineDelta>(
                &serde_json::to_string(&diag_delta).unwrap_or_default()
            )
            .ok(),
            Some(diag_delta)
        );
        assert_eq!(
            serde_json::from_str::<TimelineHistoryItem>(
                &serde_json::to_string(&diag_history).unwrap_or_default()
            )
            .ok(),
            Some(diag_history)
        );
    }

    #[test]
    fn host_log_level_roundtrip_legacy_compat_and_unknown_fallback() {
        assert!(!HostLogLevel::Off.is_elevated());
        assert!(!HostLogLevel::Error.is_elevated());
        assert!(!HostLogLevel::Warn.is_elevated());
        assert!(!HostLogLevel::Info.is_elevated());
        assert!(HostLogLevel::Debug.is_elevated());
        assert!(HostLogLevel::Trace.is_elevated());
        assert!(!HostLogLevel::Unknown.is_elevated());

        for (level, expected_str) in [
            (HostLogLevel::Off, "off"),
            (HostLogLevel::Error, "error"),
            (HostLogLevel::Warn, "warn"),
            (HostLogLevel::Info, "info"),
            (HostLogLevel::Debug, "debug"),
            (HostLogLevel::Trace, "trace"),
        ] {
            assert_eq!(level.as_str(), expected_str);
            let status = HostStatusSnapshot {
                node_id: "node-log".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                product_version: PRODUCT_VERSION.to_owned(),
                active_sessions: 1,
                remote_gateway_enabled: false,
                identity_fingerprint: None,
                key_protection: KeyProtectionLevel::Unknown,
                trust_tampered_count: 0,
                remote_listen_addr: None,
                remote_tls_spki_fingerprint: None,
                effective_log_level: level,
                log_level_elevated: level.is_elevated(),
            };
            let json_val = serde_json::to_value(&status).expect("序列化 HostStatusSnapshot");
            assert_eq!(json_val["effectiveLogLevel"], expected_str);
            assert_eq!(json_val["logLevelElevated"], level.is_elevated());
            let decoded_status: HostStatusSnapshot =
                serde_json::from_value(json_val).expect("反序列化 HostStatusSnapshot");
            assert_eq!(decoded_status, status);

            let doctor = HostDoctorSummary {
                os: "linux".to_owned(),
                arch: "x86_64".to_owned(),
                data_dir_ok: true,
                path_entries_count: 4,
                keyring_available: true,
                key_protection: KeyProtectionLevel::OsProtectedUserStore,
                key_degraded: false,
                identity_fingerprint: None,
                trust_tampered_count: 0,
                harnesses: Vec::new(),
                effective_log_level: level,
                log_level_elevated: level.is_elevated(),
            };
            let doc_val = serde_json::to_value(&doctor).expect("序列化 HostDoctorSummary");
            assert_eq!(doc_val["effectiveLogLevel"], expected_str);
            assert_eq!(doc_val["logLevelElevated"], level.is_elevated());
            let decoded_doc: HostDoctorSummary =
                serde_json::from_value(doc_val).expect("反序列化 HostDoctorSummary");
            assert_eq!(decoded_doc, doctor);
        }

        // 省略新字段的旧版 JSON 样本默认解析为 Info / false。
        let legacy_status: HostStatusSnapshot = serde_json::from_str(
            r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false}"#,
        )
        .expect("旧版 HostStatusSnapshot 兼容解析");
        assert_eq!(legacy_status.effective_log_level, HostLogLevel::Info);
        assert!(!legacy_status.log_level_elevated);

        let legacy_doctor: HostDoctorSummary = serde_json::from_str(
            r#"{"os":"windows","arch":"x86_64","dataDirOk":true,"pathEntriesCount":5,"keyringAvailable":true}"#,
        )
        .expect("旧版 HostDoctorSummary 兼容解析");
        assert_eq!(legacy_doctor.effective_log_level, HostLogLevel::Info);
        assert!(!legacy_doctor.log_level_elevated);

        // 未知日志级别字符串前向兼容收口至 Unknown。
        let future_status: HostStatusSnapshot = serde_json::from_str(
            r#"{"nodeId":"n1","protocolVersion":1,"productVersion":"0.1.0","activeSessions":0,"remoteGatewayEnabled":false,"effectiveLogLevel":"future_verbose","logLevelElevated":false}"#,
        )
        .expect("未知日志级别应收口至 Unknown");
        assert_eq!(future_status.effective_log_level, HostLogLevel::Unknown);
        assert!(!future_status.log_level_elevated);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn prot_046_capabilities_boundaries_and_session_options_contract() {
        let caps = HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_effort: true,
            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            models: vec!["m-1".to_owned()],
            default_model: Some("m-1".to_owned()),
            permission_modes: vec![],
            default_permission_mode: None,
            supports_interactive_approval: true,
            supports_elicitation: true,
            supports_native_resume: true,
            supports_external_sessions: true,
            supports_external_preview: true,
            supports_image_attachments: true,
            option_descriptors: vec![
                SessionOptionDescriptorWire {
                    key: "thinking_budget".to_owned(),
                    label: "思考预算".to_owned(),
                    scope: SessionOptionScopeWire::Session,
                    description: Some("控制推演配额".to_owned()),
                    choices: vec![
                        SessionOptionChoiceWire {
                            value: "low".to_owned(),
                            label: "低".to_owned(),
                            description: None,
                        },
                        SessionOptionChoiceWire {
                            value: "high".to_owned(),
                            label: "高".to_owned(),
                            description: Some("深度分析".to_owned()),
                        },
                    ],
                    default_value: Some("low".to_owned()),
                },
                SessionOptionDescriptorWire {
                    key: "turn_tag".to_owned(),
                    label: "单轮标记".to_owned(),
                    scope: SessionOptionScopeWire::Turn,
                    description: None,
                    choices: vec![],
                    default_value: None,
                },
            ],
        };

        let caps_json = serde_json::to_string(&caps).expect("序列化完整 HarnessCapabilities");
        let caps_decoded: HarnessCapabilities =
            serde_json::from_str(&caps_json).expect("反序列化完整 HarnessCapabilities");
        assert_eq!(caps_decoded, caps);

        // 省略所有新增字段的旧版 v1 JSON 样本向后兼容且 6 布尔位默认 false
        let legacy_caps: HarnessCapabilities = serde_json::from_str(
            r#"{"driverTrack":"standard_acp","supportsEffort":false,"supportedEfforts":[],"supportsSteer":false,"supportsFork":false,"supportsRevert":false,"supportsReview":false,"supportsStructuredDiff":false,"supportsUsageTelemetry":false,"models":[],"permissionModes":[]}"#,
        )
        .expect("旧版 HarnessCapabilities 兼容解析");
        assert!(!legacy_caps.supports_interactive_approval);
        assert!(!legacy_caps.supports_elicitation);
        assert!(!legacy_caps.supports_native_resume);
        assert!(!legacy_caps.supports_external_sessions);
        assert!(!legacy_caps.supports_external_preview);
        assert!(!legacy_caps.supports_image_attachments);
        assert!(legacy_caps.option_descriptors.is_empty());

        // 开放枚举 SessionOptionScopeWire 未知作用域降级为 Unknown
        let future_desc: SessionOptionDescriptorWire = serde_json::from_str(
            r#"{"key":"x_opt","label":"未知作用域","scope":"future_scope_v2","choices":[]}"#,
        )
        .expect("未知作用域描述解析");
        assert_eq!(future_desc.scope, SessionOptionScopeWire::Unknown);

        let mut sess_opts = BTreeMap::new();
        sess_opts.insert(
            "thinking_budget".to_owned(),
            "SECRET_OPTION_TOKEN_498_SESS".to_owned(),
        );
        let mut turn_opts = BTreeMap::new();
        turn_opts.insert(
            "turn_tag".to_owned(),
            "SECRET_OPTION_TOKEN_498_TURN".to_owned(),
        );

        let create = SessionCreateParams {
            workspace_path: "/ws/secret_path".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("secret_title".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: sess_opts.clone(),
        };
        let update = SessionConfigUpdateParams {
            session_id: "s-1".to_owned(),
            model: None,
            permission_mode: None,
            session_options: sess_opts.clone(),
        };
        let prompt = SessionPromptParams {
            session_id: "s-1".to_owned(),
            text: "SECRET_PROMPT_BODY_498".to_owned(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: turn_opts.clone(),
        };
        let ext_prompt = ExternalSessionPromptParams {
            workspace_path: "/ws/secret_path".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: "nat-1".to_owned(),
            title: Some("secret_title".to_owned()),
            text: Some("SECRET_EXT_PROMPT_498".to_owned()),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: turn_opts,
        };
        let summary = SessionSummary {
            session_id: "s-1".to_owned(),
            workspace_path: "/ws/secret_path".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("secret_title".to_owned()),
            generation: g1(),
            is_running: false,
            pending_approvals: 0,
            queued_inputs: 0,
            archived: false,
            capabilities: caps,
            model: None,
            permission_mode: None,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            idle_warning: None,
            session_options: sess_opts,
        };

        for dbg in [
            format!("{create:?}"),
            format!("{update:?}"),
            format!("{prompt:?}"),
            format!("{ext_prompt:?}"),
            format!("{summary:?}"),
        ] {
            assert!(!dbg.contains("SECRET_OPTION_TOKEN_498"));
            assert!(!dbg.contains("SECRET_PROMPT_BODY_498"));
            assert!(!dbg.contains("SECRET_EXT_PROMPT_498"));
            assert!(dbg.contains("[REDACTED; 1 entries]"));
        }

        // 空 sessionOptions/turnOptions 序列化时省略，旧版 JSON 缺失对应键可反序列化为空映射
        let empty_create = SessionCreateParams {
            workspace_path: "/ws/a".to_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        };
        let empty_create_json = serde_json::to_value(&empty_create).expect("序列化空创建参数");
        assert!(empty_create_json.get("sessionOptions").is_none());

        let legacy_prompt: SessionPromptParams =
            serde_json::from_str(r#"{"sessionId":"s1","text":"hi","attachmentBlobIds":[]}"#)
                .expect("旧版 SessionPromptParams 反序列化");
        assert!(legacy_prompt.turn_options.is_empty());

        let empty_prompt_json = serde_json::to_value(&legacy_prompt).expect("序列化空 turnOptions");
        assert!(empty_prompt_json.get("turnOptions").is_none());

        // codec 往返校验
        let frame = ClientFrame::Command {
            request_id: "req-498".to_owned(),
            command: CommandPayload::SessionConfigUpdate(update),
        };
        let encoded = crate::codec::encode_frame_bytes(&frame).expect("编码带 sessionOptions 的帧");
        let decoded: ClientFrame = crate::codec::read_frame(&mut std::io::Cursor::new(&encoded))
            .expect("解码带 sessionOptions 的帧");
        assert_eq!(decoded, frame);

        // 显式 null 拒收校验（F-PRE-01）
        let null_err = serde_json::from_str::<SessionConfigUpdateParams>(
            r#"{"sessionId":"s1","sessionOptions":null}"#,
        );
        assert!(null_err.is_err(), "显式 null 不得误解为 BTreeMap");

        // crates/protocol/Cargo.toml 零新增外部运行时依赖
        let manifest = std::fs::read_to_string(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        )
        .expect("读取 crates/protocol/Cargo.toml");
        assert!(!manifest.contains("tokio"));
        assert!(!manifest.contains("reqwest"));
    }
}

/// TypeScript 契约生成与漂移门禁。
///
/// `cargo test` 会把本 Crate 的公开协议类型渲染为 TypeScript 并与已提交的
/// `clients/packages/contract-client/src/generated/contract.ts` 逐字比对；修改契约后执行
/// `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-protocol` 重新生成并提交。
#[cfg(test)]
mod ts_bindings {
    use std::fmt::Write as _;
    use std::path::PathBuf;

    use ts_rs::{Config, TS};

    use super::*;

    const UPDATE_ENV: &str = "AURIGA_UPDATE_TS_BINDINGS";

    fn bindings_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../clients/packages/contract-client/src/generated/contract.ts")
    }

    fn push_decl<T: TS + ?Sized>(cfg: &Config, out: &mut String) {
        if let Some(docs) = T::docs() {
            out.push_str(&docs);
        }
        out.push_str("export ");
        out.push_str(&T::decl(cfg));
        out.push_str("\n\n");
    }

    fn push_ts_header_constants(out: &mut String) {
        out.push_str(
            "// 本文件由 `crates/protocol` 自动生成，请勿手工修改。\n\
             // 重新生成：AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-protocol\n\n",
        );
        let _ = writeln!(
            out,
            "/** 客户端—宿主共享通信协议主版本号（首帧 Hello 强校验）。 */\n\
             export const PROTOCOL_VERSION = {PROTOCOL_VERSION} as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 跨语言安全时间线序号上限（2^53 - 1）。 */\n\
             export const MAX_SAFE_TIMELINE_SEQ = {MAX_SAFE_TIMELINE_SEQ} as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 控制通道单条协议帧的最大字节硬上限（256 KiB）。 */\n\
             export const MAX_CONTROL_FRAME_BYTES = {MAX_CONTROL_FRAME_BYTES} as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 桌面端大载荷旁路只读协议 Scheme。 */\n\
             export const BLOB_URI_SCHEME = \"{BLOB_URI_SCHEME}\" as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 外部原生客户端大载荷旁路只读路径前缀。 */\n\
             export const BLOB_HTTP_PREFIX = \"{BLOB_HTTP_PREFIX}\" as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 首帧协商能力标识：定长 256B RFC 9180 HPKE 加密提醒摘要流。 */\n\
             export const FEATURE_ATTENTION_DIGEST_HPKE_V1 = \"{FEATURE_ATTENTION_DIGEST_HPKE_V1}\" as const;\n"
        );
        let _ = writeln!(
            out,
            "export const FEATURE_READ_ONLY_EXTENSIONS_V1 = \"{FEATURE_READ_ONLY_EXTENSIONS_V1}\" as const;\n\
             /** 首帧协商能力标识：移动客户端自助推送目标绑定指令。 */\n\
             export const FEATURE_PUSH_TARGET_BINDING_V1 = \"{FEATURE_PUSH_TARGET_BINDING_V1}\" as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 工作区源码只读查询允许的单个文件最大逻辑字节上限（512 KiB）。 */\n\
             export const WORKSPACE_READ_FILE_MAX_BYTES = {WORKSPACE_READ_FILE_MAX_BYTES} as const;\n"
        );
        let _ = writeln!(
            out,
            "/** 工作区源码只读查询内联直返的总 UTF-8 字节阈值（128 KiB）。 */\n\
             export const WORKSPACE_READ_FILE_INLINE_MAX_BYTES = {WORKSPACE_READ_FILE_INLINE_MAX_BYTES} as const;\n"
        );
        out.push_str(
            "/**\n * 会话时间线代际（`generation`）的线上不透明令牌。\n \
             * 客户端续接时只判断是否与本地游标代际相等，不得解析、排序或比较大小。\n */\n\
             export type TimelineGenerationToken = string & { readonly __brand: \"TimelineGenerationToken\" };\n\n",
        );
    }

    fn push_ts_domain_decls(cfg: &Config, out: &mut String) {
        push_decl::<PrimitiveKind>(cfg, out);
        push_decl::<AccessScope>(cfg, out);
        push_decl::<ClientKind>(cfg, out);
        push_decl::<RemotePeerRole>(cfg, out);
        push_decl::<KeyProtectionLevel>(cfg, out);
        push_decl::<HostLogLevel>(cfg, out);
        push_decl::<RemoteTlsProvisioningModeWire>(cfg, out);
        push_decl::<PairingRequestStatusWire>(cfg, out);
        push_decl::<DeltaMergeMode>(cfg, out);
        push_decl::<AttentionUrgency>(cfg, out);
        push_decl::<ContractErrorCategory>(cfg, out);
        push_decl::<DriverTrackWire>(cfg, out);
        push_decl::<HarnessIntegrationSource>(cfg, out);
        push_decl::<HarnessPermissionModeWire>(cfg, out);
        push_decl::<HarnessCapabilities>(cfg, out);
        push_decl::<SessionOptionScopeWire>(cfg, out);
        push_decl::<SessionOptionChoiceWire>(cfg, out);
        push_decl::<SessionOptionDescriptorWire>(cfg, out);
        push_decl::<DisconnectReason>(cfg, out);
        push_decl::<SubscriptionCloseReason>(cfg, out);
        push_decl::<WatchTopic>(cfg, out);
        push_decl::<HelloFrame>(cfg, out);
        push_decl::<WelcomeFrame>(cfg, out);
        push_decl::<DeviceAssertion>(cfg, out);
        push_decl::<TimelineEventStamp>(cfg, out);
        push_decl::<TimelineItemKind>(cfg, out);
        push_decl::<UserPromptStatus>(cfg, out);
        push_decl::<ApprovalCardStatus>(cfg, out);
        push_decl::<PermissionOptionWire>(cfg, out);
        push_decl::<ApprovalCardPayload>(cfg, out);
        push_decl::<PlanChecklistItemStatus>(cfg, out);
        push_decl::<PlanChecklistItem>(cfg, out);
        push_decl::<PlanChecklistPayload>(cfg, out);
        push_decl::<ElicitationMode>(cfg, out);
        push_decl::<ElicitationUrlAuthWire>(cfg, out);
        push_decl::<ElicitationCardStatus>(cfg, out);
        push_decl::<ElicitationOptionWire>(cfg, out);
        push_decl::<ElicitationQuestionWire>(cfg, out);
        push_decl::<ElicitationQuestionAnswerWire>(cfg, out);
        push_decl::<ElicitationAnswerSnapshot>(cfg, out);
        push_decl::<ElicitationCardPayload>(cfg, out);
        push_decl::<DiagnosticNoticeKind>(cfg, out);
        push_decl::<DiagnosticNoticePayload>(cfg, out);
        push_decl::<FileDiffChangeKind>(cfg, out);
        push_decl::<FileDiffEntry>(cfg, out);
        push_decl::<FileDiffPayload>(cfg, out);
        push_decl::<TokenUsageBreakdownWire>(cfg, out);
        push_decl::<TurnUsagePayload>(cfg, out);
        push_decl::<SubagentStatus>(cfg, out);
        push_decl::<TurnPageDirectionWire>(cfg, out);
        push_decl::<SubagentDelegationPayload>(cfg, out);
        push_decl::<SubagentIndexEntry>(cfg, out);
        push_decl::<TimelineHistoryItem>(cfg, out);
        push_decl::<TimelineItemModel>(cfg, out);
        push_decl::<TimelineDelta>(cfg, out);
        push_decl::<StreamLaggedNotice>(cfg, out);
        push_decl::<AttentionDigestEnvelope>(cfg, out);
        push_decl::<AttentionDigestPlaintext>(cfg, out);
    }

    #[allow(clippy::too_many_lines)]
    fn push_ts_rpc_and_frame_decls(cfg: &Config, out: &mut String) {
        push_decl::<EmptyCommandParams>(cfg, out);
        push_decl::<SessionCreateParams>(cfg, out);
        push_decl::<SessionRenameParams>(cfg, out);
        push_decl::<SessionConfigUpdateParams>(cfg, out);
        push_decl::<SessionPromptParams>(cfg, out);
        push_decl::<SessionSteerParams>(cfg, out);
        push_decl::<SessionForkParams>(cfg, out);
        push_decl::<SessionRevertParams>(cfg, out);
        push_decl::<ReviewTargetWire>(cfg, out);
        push_decl::<SessionReviewParams>(cfg, out);
        push_decl::<SessionCancelParams>(cfg, out);
        push_decl::<PermissionDecisionInput>(cfg, out);
        push_decl::<ApprovalDecideParams>(cfg, out);
        push_decl::<ElicitationDecisionInput>(cfg, out);
        push_decl::<ElicitationRespondParams>(cfg, out);
        push_decl::<ElicitationOpenUrlParams>(cfg, out);
        push_decl::<BlobLeaseReleaseParams>(cfg, out);
        push_decl::<WorkspaceFileChangeKind>(cfg, out);
        push_decl::<WorkspaceFilesListParams>(cfg, out);
        push_decl::<WorkspaceReadFileParams>(cfg, out);
        push_decl::<HostListDirectoriesParams>(cfg, out);
        push_decl::<HostCreateDirectoryParams>(cfg, out);
        push_decl::<SessionHistoryPageParams>(cfg, out);
        push_decl::<SessionSubagentsListParams>(cfg, out);
        push_decl::<SessionListParams>(cfg, out);
        push_decl::<SessionArchiveParams>(cfg, out);
        push_decl::<SessionDeleteHardParams>(cfg, out);
        push_decl::<ExternalSessionsListParams>(cfg, out);
        push_decl::<ExternalSessionPreviewParams>(cfg, out);
        push_decl::<ExternalSessionPromptParams>(cfg, out);
        push_decl::<HostBackupCreateParams>(cfg, out);
        push_decl::<DeviceApproveParams>(cfg, out);
        push_decl::<DeviceRevokeParams>(cfg, out);
        push_decl::<RemoteEnableParams>(cfg, out);
        push_decl::<RemotePairingCodeParams>(cfg, out);
        push_decl::<PairingRequestDecideParams>(cfg, out);
        push_decl::<PushTargetRegisterParams>(cfg, out);
        push_decl::<HarnessConfigUpdateParams>(cfg, out);
        push_decl::<HarnessConfigRemoveParams>(cfg, out);
        push_decl::<HarnessReloadEnvParams>(cfg, out);
        push_decl::<StorageCompactColdParams>(cfg, out);
        push_decl::<StorageSoftWarningKind>(cfg, out);
        push_decl::<StorageSoftWarning>(cfg, out);
        push_decl::<NativeHarnessStorageRef>(cfg, out);
        push_decl::<CommandPayload>(cfg, out);
        push_decl::<ExtensionKind>(cfg, out);
        push_decl::<ExtensionOp>(cfg, out);
        push_decl::<ExtensionCommand>(cfg, out);
        push_decl::<ExtensionStatus>(cfg, out);
        push_decl::<HostStatusSnapshot>(cfg, out);
        push_decl::<EmptyCommandAck>(cfg, out);
        push_decl::<HarnessDoctorEntry>(cfg, out);
        push_decl::<HarnessCatalogEntry>(cfg, out);
        push_decl::<HarnessRuntimeConfigItem>(cfg, out);
        push_decl::<HarnessConfigListResult>(cfg, out);
        push_decl::<HarnessConfigRemoveResult>(cfg, out);
        push_decl::<HarnessReloadEnvResult>(cfg, out);
        push_decl::<HostDoctorSummary>(cfg, out);
        push_decl::<DeviceListResult>(cfg, out);
        push_decl::<DeviceRevokeResult>(cfg, out);
        push_decl::<RemoteGatewayStatusResult>(cfg, out);
        push_decl::<RemotePairingCodeResult>(cfg, out);
        push_decl::<PendingPairingRequestSummary>(cfg, out);
        push_decl::<PairingRequestsListResult>(cfg, out);
        push_decl::<PairingRequestDecidedResult>(cfg, out);
        push_decl::<PushTargetRegisteredResult>(cfg, out);
        push_decl::<PushTargetUnregisteredResult>(cfg, out);
        push_decl::<StorageStatsResult>(cfg, out);
        push_decl::<StorageCompactColdResult>(cfg, out);
        push_decl::<SessionCreatedResult>(cfg, out);
        push_decl::<SessionPromptAcceptedResult>(cfg, out);
        push_decl::<SessionSteeredResult>(cfg, out);
        push_decl::<SessionForkedResult>(cfg, out);
        push_decl::<SessionRevertedResult>(cfg, out);
        push_decl::<SessionReviewStartedResult>(cfg, out);
        push_decl::<ApprovalDecidedResult>(cfg, out);
        push_decl::<ElicitationRespondedResult>(cfg, out);
        push_decl::<ElicitationOpenUrlResult>(cfg, out);
        push_decl::<WorkspaceFileEntryWire>(cfg, out);
        push_decl::<WorkspaceFilesListResult>(cfg, out);
        push_decl::<WorkspaceReadFileResult>(cfg, out);
        push_decl::<HostDirectoryEntryWire>(cfg, out);
        push_decl::<HostListDirectoriesResult>(cfg, out);
        push_decl::<HostCreateDirectoryResult>(cfg, out);
        push_decl::<SessionHistoryPageResult>(cfg, out);
        push_decl::<SessionSubagentsListResult>(cfg, out);
        push_decl::<TurnIdleWarningPayload>(cfg, out);
        push_decl::<SessionSummary>(cfg, out);
        push_decl::<SessionListResult>(cfg, out);
        push_decl::<SessionArchivedResult>(cfg, out);
        push_decl::<SessionDeletedResult>(cfg, out);
        push_decl::<ExternalNativeSessionSummary>(cfg, out);
        push_decl::<ExternalSessionsListResult>(cfg, out);
        push_decl::<ExternalPreviewItem>(cfg, out);
        push_decl::<ExternalSessionPreviewResult>(cfg, out);
        push_decl::<ExternalSessionPromptResult>(cfg, out);
        push_decl::<HostBackupCreatedResult>(cfg, out);
        push_decl::<CommandResponse>(cfg, out);
        push_decl::<CommandOutcome>(cfg, out);
        push_decl::<StreamResumeCursor>(cfg, out);
        push_decl::<SubscriptionTarget>(cfg, out);
        push_decl::<PairedDeviceSummary>(cfg, out);
        push_decl::<WatchState>(cfg, out);
        push_decl::<CursorStreamFrame<TimelineDelta>>(cfg, out);
        push_decl::<ClientFrame>(cfg, out);
        push_decl::<ServerFrame>(cfg, out);
    }

    fn render() -> String {
        // 契约序号已在定序源头收紧到 2^53 - 1，64 位整数统一映射为 JS number。
        let cfg = Config::new().with_large_int("number");
        let mut out = String::new();
        push_ts_header_constants(&mut out);
        push_ts_domain_decls(&cfg, &mut out);
        push_ts_rpc_and_frame_decls(&cfg, &mut out);

        let mut normalized = out
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
        let trimmed_len = normalized.trim_end().len();
        normalized.truncate(trimmed_len);
        normalized.push('\n');
        normalized
    }

    #[test]
    fn generated_typescript_contract_is_up_to_date() {
        let expected = render();
        let path = bindings_path();
        if std::env::var_os(UPDATE_ENV).is_some() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .unwrap_or_else(|err| panic!("创建生成目录失败：{err}"));
            }
            std::fs::write(&path, &expected)
                .unwrap_or_else(|err| panic!("写入 TypeScript 契约失败：{err}"));
            return;
        }
        let actual = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", path.display()))
            .replace("\r\n", "\n");
        assert!(
            actual == expected,
            "TypeScript 契约与 Rust 真源不一致，请执行 `{UPDATE_ENV}=1 cargo test -p auriga-protocol` 重新生成并提交"
        );
    }
}

#[cfg(test)]
mod json_schema {
    use std::path::PathBuf;

    use super::*;

    const UPDATE_ENV: &str = "AURIGA_UPDATE_JSON_SCHEMA";

    impl schemars::JsonSchema for TimelineGeneration {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "TimelineGeneration".into()
        }

        fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({
                "type": "string",
                "description": "宿主启动作用域时间线代际不透明令牌（tg1_<16hex>_<16hex>）。",
                "pattern": "^tg1_[0-9a-f]{16}_[0-9a-f]{16}$"
            })
        }
    }

    macro_rules! impl_open_enum_json_schema {
        ($ty:ty, $name:literal, [$($variant:literal),+ $(,)?]) => {
            impl schemars::JsonSchema for $ty {
                fn schema_name() -> std::borrow::Cow<'static, str> {
                    $name.into()
                }

                fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                    schemars::json_schema!({
                        "anyOf": [
                            { "type": "string", "enum": [$($variant),+] },
                            { "type": "string" }
                        ]
                    })
                }
            }
        };
    }

    impl_open_enum_json_schema!(
        PrimitiveKind,
        "PrimitiveKind",
        ["command", "watch", "cursor_stream"]
    );
    impl_open_enum_json_schema!(
        AccessScope,
        "AccessScope",
        [
            "local_owner",
            "local_admin",
            "remote_client",
            "remote_notifier"
        ]
    );
    impl_open_enum_json_schema!(
        ClientKind,
        "ClientKind",
        [
            "local_workbench",
            "local_admin_cli",
            "remote_session_client",
            "remote_notifier_relay"
        ]
    );
    impl_open_enum_json_schema!(RemotePeerRole, "RemotePeerRole", ["client", "notifier"]);
    impl_open_enum_json_schema!(
        KeyProtectionLevel,
        "KeyProtectionLevel",
        [
            "hardware_non_exportable",
            "os_protected_user_store",
            "degraded_key_file"
        ]
    );
    impl_open_enum_json_schema!(
        HostLogLevel,
        "HostLogLevel",
        ["off", "error", "warn", "info", "debug", "trace"]
    );
    impl_open_enum_json_schema!(
        RemoteTlsProvisioningModeWire,
        "RemoteTlsProvisioningModeWire",
        ["self_signed_spki_pinned", "custom_certificate"]
    );
    impl_open_enum_json_schema!(
        PairingRequestStatusWire,
        "PairingRequestStatusWire",
        ["pending", "approved", "rejected", "expired"]
    );
    impl_open_enum_json_schema!(DeltaMergeMode, "DeltaMergeMode", ["append", "replace"]);
    impl_open_enum_json_schema!(AttentionUrgency, "AttentionUrgency", ["alert", "silent"]);
    impl_open_enum_json_schema!(
        ContractErrorCategory,
        "ContractErrorCategory",
        [
            "protocol_incompatible",
            "unauthorized",
            "invalid_request",
            "capability_unsupported",
            "internal_unavailable",
            "harness_auth_required",
            "harness_tos_restricted",
            "harness_quota_exhausted"
        ]
    );
    impl_open_enum_json_schema!(
        DisconnectReason,
        "DisconnectReason",
        [
            "host_shutdown",
            "device_revoked",
            "repairing_invalidated",
            "protocol_incompatible",
            "unauthorized",
            "heartbeat_timeout"
        ]
    );
    impl_open_enum_json_schema!(
        SubscriptionCloseReason,
        "SubscriptionCloseReason",
        ["unsubscribed", "session_deleted", "lagged", "stream_ended"]
    );
    impl_open_enum_json_schema!(
        WatchTopic,
        "WatchTopic",
        [
            "host_status",
            "paired_devices",
            "sessions_summary",
            "attention_digest"
        ]
    );
    impl_open_enum_json_schema!(
        ApprovalCardStatus,
        "ApprovalCardStatus",
        ["pending", "approved", "cancelled"]
    );
    impl_open_enum_json_schema!(
        SubagentStatus,
        "SubagentStatus",
        ["running", "completed", "failed", "cancelled"]
    );
    impl_open_enum_json_schema!(
        TurnPageDirectionWire,
        "TurnPageDirectionWire",
        ["backward_from_latest", "forward_from_first"]
    );
    impl_open_enum_json_schema!(
        StorageSoftWarningKind,
        "StorageSoftWarningKind",
        ["snapshot_exceeds_soft_limit", "disk_low_space"]
    );
    impl_open_enum_json_schema!(
        TimelineItemKind,
        "TimelineItemKind",
        [
            "user_prompt",
            "assistant_message",
            "reasoning_block",
            "tool_call",
            "subagent_delegation",
            "approval_card",
            "file_diff",
            "turn_usage",
            "plan_checklist",
            "elicitation_card",
            "diagnostic_notice"
        ]
    );
    impl_open_enum_json_schema!(
        PlanChecklistItemStatus,
        "PlanChecklistItemStatus",
        ["pending", "in_progress", "completed"]
    );
    impl_open_enum_json_schema!(ElicitationMode, "ElicitationMode", ["form", "url"]);
    impl_open_enum_json_schema!(
        DiagnosticNoticeKind,
        "DiagnosticNoticeKind",
        ["unsupported_reverse_request", "blocked_external_url_auth"]
    );
    impl_open_enum_json_schema!(
        ElicitationCardStatus,
        "ElicitationCardStatus",
        ["pending", "submitted", "cancelled"]
    );
    impl_open_enum_json_schema!(
        WorkspaceFileChangeKind,
        "WorkspaceFileChangeKind",
        ["added", "modified", "deleted"]
    );
    impl_open_enum_json_schema!(
        DriverTrackWire,
        "DriverTrackWire",
        ["auto", "standard_acp", "native"]
    );
    impl_open_enum_json_schema!(
        HarnessIntegrationSource,
        "HarnessIntegrationSource",
        ["builtin_plugin", "declarative_acp"]
    );
    impl_open_enum_json_schema!(
        FileDiffChangeKind,
        "FileDiffChangeKind",
        ["add", "delete", "update"]
    );
    impl_open_enum_json_schema!(UserPromptStatus, "UserPromptStatus", ["cancelled_queued"]);
    impl_open_enum_json_schema!(
        SessionOptionScopeWire,
        "SessionOptionScopeWire",
        ["session", "turn"]
    );

    #[derive(schemars::JsonSchema)]
    #[serde(untagged)]
    #[allow(dead_code, clippy::large_enum_variant)]
    enum AurigaProtocolV1 {
        ClientFrame(ClientFrame),
        ServerFrame(Box<ServerFrame>),
        WatchState(WatchState),
        AttentionDigestPlaintext(AttentionDigestPlaintext),
        CommandPayload(CommandPayload),
        CommandResponse(CommandResponse),
    }

    fn schema_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schemas/protocol/v1/auriga-protocol.v1.schema.json")
    }

    fn render_schema_value() -> serde_json::Value {
        let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
        // 确保未直接挂在消息联合入口上的共享基础类型也进入 $defs。
        let _ = generator.subschema_for::<PrimitiveKind>();
        let root = generator.into_root_schema_for::<AurigaProtocolV1>();
        serde_json::to_value(&root)
            .unwrap_or_else(|err| panic!("序列化 AurigaProtocolV1 JSON Schema 失败：{err}"))
    }

    fn render_schema_pretty() -> String {
        let value = render_schema_value();
        let mut formatted = serde_json::to_string_pretty(&value)
            .unwrap_or_else(|err| panic!("格式化 JSON Schema 失败：{err}"));
        formatted.push('\n');
        formatted
    }

    fn resolve_ref<'a>(
        root: &'a serde_json::Value,
        ref_str: &str,
    ) -> Result<&'a serde_json::Value, String> {
        let pointer = ref_str
            .strip_prefix('#')
            .ok_or_else(|| format!("不支持非本地 $ref: {ref_str}"))?;
        if pointer.is_empty() {
            return Ok(root);
        }
        root.pointer(pointer)
            .ok_or_else(|| format!("无法解析 $ref: {ref_str}"))
    }

    fn matches_json_type(instance: &serde_json::Value, expected_type: &str) -> bool {
        match expected_type {
            "string" => instance.is_string(),
            "boolean" => instance.is_boolean(),
            "null" => instance.is_null(),
            "array" => instance.is_array(),
            "object" => instance.is_object(),
            "number" => instance.is_number(),
            "integer" => {
                if let Some(u) = instance.as_u64() {
                    let _ = u;
                    true
                } else if let Some(i) = instance.as_i64() {
                    let _ = i;
                    true
                } else {
                    false
                }
            }
            other => panic!("测试校验器遇到未知 JSON Schema type: {other}"),
        }
    }

    fn validate_pattern(s: &str, pattern: &str, path: &str) -> Result<(), String> {
        if pattern == "^tg1_[0-9a-f]{16}_[0-9a-f]{16}$" {
            if TimelineGeneration::decode_token(s).is_some() {
                return Ok(());
            }
            return Err(format!("{path}: `{s}` 不匹配模式 `{pattern}`"));
        }
        Err(format!("{path}: 校验器不支持正则模式 `{pattern}`"))
    }

    fn validate_schema_combinators(
        root: &serde_json::Value,
        obj: &serde_json::Map<String, serde_json::Value>,
        instance: &serde_json::Value,
        path: &str,
    ) -> Result<(), String> {
        if let Some(ref_str) = obj.get("$ref").and_then(serde_json::Value::as_str) {
            let target = resolve_ref(root, ref_str)?;
            validate_schema_node(root, target, instance, path)?;
        }

        if let Some(all_of) = obj.get("allOf").and_then(serde_json::Value::as_array) {
            for sub in all_of {
                validate_schema_node(root, sub, instance, path)?;
            }
        }

        if let Some(any_of) = obj.get("anyOf").and_then(serde_json::Value::as_array) {
            let mut errors = Vec::new();
            let mut matched = false;
            for sub in any_of {
                match validate_schema_node(root, sub, instance, path) {
                    Ok(()) => {
                        matched = true;
                        break;
                    }
                    Err(e) => errors.push(e),
                }
            }
            if !matched {
                return Err(format!(
                    "{path}: 未命中 anyOf 任何分支（{} 个分支失败，首个：{:?}）",
                    errors.len(),
                    errors.first()
                ));
            }
        }

        if let Some(one_of) = obj.get("oneOf").and_then(serde_json::Value::as_array) {
            let mut hits = 0usize;
            let mut errors = Vec::new();
            for sub in one_of {
                match validate_schema_node(root, sub, instance, path) {
                    Ok(()) => hits += 1,
                    Err(e) => errors.push(e),
                }
            }
            if hits != 1 {
                return Err(format!(
                    "{path}: oneOf 命中次数为 {hits}（期望恰好 1 次，错误样本：{:?}）",
                    errors.first()
                ));
            }
        }
        Ok(())
    }

    fn validate_schema_scalars(
        obj: &serde_json::Map<String, serde_json::Value>,
        instance: &serde_json::Value,
        path: &str,
    ) -> Result<(), String> {
        if let Some(expected_const) = obj.get("const")
            && instance != expected_const
        {
            return Err(format!(
                "{path}: 值 {instance} 不等于 const {expected_const}"
            ));
        }

        if let Some(enum_vals) = obj.get("enum").and_then(serde_json::Value::as_array)
            && !enum_vals.iter().any(|candidate| candidate == instance)
        {
            return Err(format!("{path}: 值 {instance} 不在 enum 允许列表中"));
        }

        if let Some(type_val) = obj.get("type") {
            let matched = match type_val {
                serde_json::Value::String(s) => matches_json_type(instance, s),
                serde_json::Value::Array(arr) => arr
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .any(|s| matches_json_type(instance, s)),
                _ => false,
            };
            if !matched {
                return Err(format!(
                    "{path}: 类型不匹配，期望 {type_val}，实际 {instance}"
                ));
            }
        }

        if let Some(pattern) = obj.get("pattern").and_then(serde_json::Value::as_str)
            && let Some(s) = instance.as_str()
        {
            validate_pattern(s, pattern, path)?;
        }

        if let Some(min_val) = obj.get("minimum").and_then(serde_json::Value::as_f64)
            && let Some(num) = instance.as_f64()
            && num < min_val
        {
            return Err(format!("{path}: 数值 {num} 小于 minimum {min_val}"));
        }

        if let Some(max_val) = obj.get("maximum").and_then(serde_json::Value::as_f64)
            && let Some(num) = instance.as_f64()
            && num > max_val
        {
            return Err(format!("{path}: 数值 {num} 大于 maximum {max_val}"));
        }
        Ok(())
    }

    fn validate_schema_containers(
        root: &serde_json::Value,
        obj: &serde_json::Map<String, serde_json::Value>,
        instance: &serde_json::Value,
        path: &str,
    ) -> Result<(), String> {
        if let Some(arr) = instance.as_array()
            && let Some(items_schema) = obj.get("items")
        {
            for (idx, item) in arr.iter().enumerate() {
                let sub_path = format!("{path}[{idx}]");
                validate_schema_node(root, items_schema, item, &sub_path)?;
            }
        }

        if let Some(inst_obj) = instance.as_object() {
            if let Some(req) = obj.get("required").and_then(serde_json::Value::as_array) {
                for key_val in req {
                    if let Some(key) = key_val.as_str()
                        && !inst_obj.contains_key(key)
                    {
                        return Err(format!("{path}: 缺少必填字段 `{key}`"));
                    }
                }
            }

            let props = obj.get("properties").and_then(serde_json::Value::as_object);
            let additional = obj.get("additionalProperties");

            for (key, val) in inst_obj {
                let sub_path = format!("{path}.{key}");
                if let Some(prop_schema) = props.and_then(|p| p.get(key)) {
                    validate_schema_node(root, prop_schema, val, &sub_path)?;
                } else if let Some(add_schema) = additional {
                    if add_schema.as_bool() == Some(false) {
                        return Err(format!("{sub_path}: 不允许额外未定义字段 `{key}`"));
                    }
                    validate_schema_node(root, add_schema, val, &sub_path)?;
                }
            }
        }
        Ok(())
    }

    fn validate_schema_node(
        root: &serde_json::Value,
        schema: &serde_json::Value,
        instance: &serde_json::Value,
        path: &str,
    ) -> Result<(), String> {
        if let Some(b) = schema.as_bool() {
            return if b {
                Ok(())
            } else {
                Err(format!("{path}: false schema 拒绝值"))
            };
        }
        let obj = schema
            .as_object()
            .ok_or_else(|| format!("{path}: 非对象 schema"))?;

        validate_schema_combinators(root, obj, instance, path)?;
        validate_schema_scalars(obj, instance, path)?;
        validate_schema_containers(root, obj, instance, path)
    }

    #[test]
    fn generated_json_schema_is_up_to_date() {
        let expected = render_schema_pretty();
        let path = schema_path();
        if std::env::var_os(UPDATE_ENV).is_some() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .unwrap_or_else(|err| panic!("创建 JSON Schema 目录失败：{err}"));
            }
            std::fs::write(&path, &expected)
                .unwrap_or_else(|err| panic!("写入 JSON Schema 失败：{err}"));
            return;
        }
        let actual = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", path.display()))
            .replace("\r\n", "\n");
        assert!(
            actual == expected,
            "JSON Schema 与 Rust 真源不一致，请执行 `{UPDATE_ENV}=1 cargo test -p auriga-protocol` 重新生成并提交"
        );
    }

    fn assert_wire_samples_match(root: &serde_json::Value, fixtures: &serde_json::Value) {
        let client_schema = serde_json::json!({ "$ref": "#/$defs/ClientFrame" });
        let server_schema = serde_json::json!({ "$ref": "#/$defs/ServerFrame" });

        let client_frames = fixtures
            .get("clientFrames")
            .and_then(serde_json::Value::as_array)
            .expect("clientFrames 数组");
        assert!(!client_frames.is_empty());
        for (idx, frame) in client_frames.iter().enumerate() {
            validate_schema_node(
                root,
                &client_schema,
                frame,
                &format!("$.clientFrames[{idx}]"),
            )
            .unwrap_or_else(|err| panic!("clientFrames[{idx}] 未通过 Schema 校验：{err}"));
            validate_schema_node(root, root, frame, &format!("$.root.clientFrames[{idx}]"))
                .unwrap_or_else(|err| panic!("根 Schema 未通过 clientFrames[{idx}]：{err}"));
        }

        let server_frames = fixtures
            .get("serverFrames")
            .and_then(serde_json::Value::as_array)
            .expect("serverFrames 数组");
        assert!(!server_frames.is_empty());
        for (idx, frame) in server_frames.iter().enumerate() {
            validate_schema_node(
                root,
                &server_schema,
                frame,
                &format!("$.serverFrames[{idx}]"),
            )
            .unwrap_or_else(|err| panic!("serverFrames[{idx}] 未通过 Schema 校验：{err}"));
            validate_schema_node(root, root, frame, &format!("$.root.serverFrames[{idx}]"))
                .unwrap_or_else(|err| panic!("根 Schema 未通过 serverFrames[{idx}]：{err}"));
        }
    }

    fn assert_schema_definitions_complete(root: &serde_json::Value) {
        let defs = root
            .get("$defs")
            .and_then(serde_json::Value::as_object)
            .expect("根 Schema 必须包含 $defs");
        let cmd_payload_schema = defs
            .get("CommandPayload")
            .expect("必须导出 CommandPayload schema");
        let cmd_branches = cmd_payload_schema
            .get("oneOf")
            .or_else(|| cmd_payload_schema.get("anyOf"))
            .and_then(serde_json::Value::as_array)
            .expect("CommandPayload 必须为 oneOf/anyOf 判别联合");
        assert_eq!(
            cmd_branches.len(),
            47,
            "CommandPayload 必须覆盖全部 47 个指令变体"
        );
        let cmd_resp_schema = defs
            .get("CommandResponse")
            .expect("必须导出 CommandResponse schema");
        let resp_branches = cmd_resp_schema
            .get("oneOf")
            .or_else(|| cmd_resp_schema.get("anyOf"))
            .and_then(serde_json::Value::as_array)
            .expect("CommandResponse 必须为 oneOf/anyOf 判别联合");
        assert_eq!(
            resp_branches.len(),
            47,
            "CommandResponse 必须覆盖全部 47 个响应变体"
        );
        for required_def in [
            "HelloFrame",
            "WelcomeFrame",
            "ClientFrame",
            "ServerFrame",
            "WatchState",
            "AttentionDigestPlaintext",
            "CommandPayload",
            "CommandResponse",
            "PrimitiveKind",
            "TimelineGeneration",
        ] {
            assert!(
                defs.contains_key(required_def),
                "$defs 缺少关键契约定义 `{required_def}`"
            );
        }
    }

    fn assert_invalid_samples_rejected(root: &serde_json::Value) {
        let client_schema = serde_json::json!({ "$ref": "#/$defs/ClientFrame" });
        let invalid_missing_req = serde_json::json!({
            "type": "hello",
            "hello": {
                "protocolVersion": 1,
                "productVersion": "0.1.0"
            }
        });
        assert!(
            validate_schema_node(
                root,
                &client_schema,
                &invalid_missing_req,
                "$.invalidMissing"
            )
            .is_err(),
            "缺少 HelloFrame.clientKind 必填字段时必须校验失败"
        );

        let invalid_command = serde_json::json!({
            "type": "command",
            "requestId": "req-invalid",
            "command": {
                "action": "nonexistent_action_v99",
                "payload": {}
            }
        });
        assert!(
            validate_schema_node(root, &client_schema, &invalid_command, "$.invalidCommand")
                .is_err(),
            "未知 CommandPayload action 必须被闭合 ClientFrame Schema 拒绝"
        );

        let command_schema = serde_json::json!({ "$ref": "#/$defs/CommandPayload" });
        let invalid_payload = serde_json::json!({
            "action": "nonexistent_action_v99",
            "payload": {}
        });
        assert!(
            validate_schema_node(root, &command_schema, &invalid_payload, "$.invalidPayload")
                .is_err(),
            "未知 action 必须被闭合 CommandPayload Schema 直接拒绝"
        );
    }

    #[test]
    fn schema_validates_wire_samples_and_rejects_invalid_samples() {
        let root: serde_json::Value =
            serde_json::from_str(&render_schema_pretty()).expect("解析生成的 JSON Schema");
        assert_eq!(
            root.get("$schema").and_then(serde_json::Value::as_str),
            Some("https://json-schema.org/draft/2020-12/schema")
        );

        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1/wire_samples.json");
        let fixture_raw = std::fs::read_to_string(&fixture_path)
            .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", fixture_path.display()));
        let fixtures: serde_json::Value =
            serde_json::from_str(&fixture_raw).expect("解析 wire_samples.json");

        assert_wire_samples_match(&root, &fixtures);

        let digest_plaintext = serde_json::to_value(AttentionDigestPlaintext {
            schema_version: 1,
            pending_approval_count: 2,
            failed_run_count: 1,
            pending_approval_ids: vec!["apr-1".to_owned()],
            session_ids: vec!["s-schema-test".to_owned()],
            generated_at_ms: 1_760_000_000_000,
        })
        .expect("序列化 AttentionDigestPlaintext");
        let digest_schema = serde_json::json!({ "$ref": "#/$defs/AttentionDigestPlaintext" });
        validate_schema_node(&root, &digest_schema, &digest_plaintext, "$.digest")
            .expect("AttentionDigestPlaintext 应通过校验");

        let gen_token = serde_json::to_value(TimelineGeneration::new(42, 7))
            .expect("序列化 TimelineGeneration");
        let gen_schema = serde_json::json!({ "$ref": "#/$defs/TimelineGeneration" });
        validate_schema_node(&root, &gen_schema, &gen_token, "$.generation")
            .expect("TimelineGeneration 应通过模式校验");

        let future_scope = serde_json::json!("future_custom_scope");
        let scope_schema = serde_json::json!({ "$ref": "#/$defs/AccessScope" });
        validate_schema_node(&root, &scope_schema, &future_scope, "$.futureScope")
            .expect("开放枚举应接受前向兼容字符串");

        assert_schema_definitions_complete(&root);
        assert_invalid_samples_rejected(&root);
    }
}

pub mod sideband;

#[test]
fn roext_003_extension_wire() {
    let mut command = serde_json::json!({"action":"read_only_extension","payload":{"nodeId":"n","extensionId":"counter","operation":"status"}});
    let parsed = serde_json::from_value::<CommandPayload>(command.clone()).unwrap();
    command["payload"]["kind"] = serde_json::Value::Null;
    assert_eq!(serde_json::to_value(parsed).unwrap(), command);
    command["payload"]["operation"] = "grant".into();
    for kind in ["turn_completed", "turn_failed", "approval_pending"] {
        command["payload"]["kind"] = kind.into();
        let parsed = serde_json::from_value::<CommandPayload>(command.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), command);
    }
    command["payload"]["kind"] = "message_body".into();
    assert!(serde_json::from_value::<CommandPayload>(command).is_err());
}
