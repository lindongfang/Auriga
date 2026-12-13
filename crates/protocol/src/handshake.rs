use crate::{ContractErrorCategory, PRODUCT_VERSION, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use std::fmt;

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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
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
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

impl RemotePeerRole {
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
