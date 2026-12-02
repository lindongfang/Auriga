//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、首帧 `Hello` 版本握手、通信三原语（`Command` / `Watch` / `CursorStream`）载荷骨架、
//! 连接权限范围、受跨语言安全整数上限约束的会话统一事件编号与错误分类，
//! 不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

use std::fmt;
use std::num::NonZeroU64;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
}

/// 共享通信连接在握手认证时被授予的权限范围。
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
    /// 可执行授权范围内的会话协同（浏览、接管 `controlEpoch`、队列输入、严格审批裁决）及常规设备/容量查看与释放。
    RemoteClient,
    /// 外部只读推送中继范围（经配对指纹审批的 `notifier` 连接）：
    /// 结构上无会话读令牌、禁止一切 `Command` 与 `CursorStream`，仅可订阅自身管辖范围的 HPKE 加密 `AttentionDigest`。
    RemoteNotifier,
}

/// 首帧 `Hello` 握手中声明的接入客户端形态。
///
/// 该字段由对端自报，**只能用于交叉校验，不能决定权限范围**：
/// 本机连接以平台对端凭据为准，远程连接以信任账本中的配对登记为准。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// Tauri v2 跨平台桌面工作台（进程内或附着本机通道）。
    DesktopWorkbench,
    /// 本机 `auri` 命令行工具。
    LocalCli,
    /// 外部独立原生客户端（如移动端 App）。
    ExternalClient,
    /// 外部推送通知中继服务。
    NotifierRelay,
}

impl ClientKind {
    /// 返回该客户端形态是否只允许经本机通道接入（经远程网关声明此类形态一律拒绝）。
    #[must_use]
    pub const fn is_local_only(self) -> bool {
        matches!(self, Self::DesktopWorkbench | Self::LocalCli)
    }
}

/// 远程网关可授予的对端角色（类型结构上不存在映射为 `LocalOwner` 或 `LocalAdmin` 的分支）。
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
}

impl RemotePeerRole {
    /// 返回该远程角色对应的契约权限范围（恒不可能是 `LocalOwner` 或 `LocalAdmin`）。
    #[must_use]
    pub const fn granted_scope(self) -> AccessScope {
        match self {
            Self::Client => AccessScope::RemoteClient,
            Self::Notifier => AccessScope::RemoteNotifier,
        }
    }

    /// 返回该角色在首帧 `Hello` 中应当自报的客户端形态（用于交叉校验）。
    #[must_use]
    pub const fn expected_client_kind(self) -> ClientKind {
        match self {
            Self::Client => ClientKind::ExternalClient,
            Self::Notifier => ClientKind::NotifierRelay,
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
}

/// 连接首帧强制执行的协议版本与客户端身份能力握手帧。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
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

/// 远程连接随首帧提交的设备签名断言（原样交由宿主信任闸门核验）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DeviceAssertion {
    /// 配对时由宿主登记的设备标识。
    pub device_id: String,
    /// 设备私钥签发的 JWS 紧凑序列化断言（严禁写入日志或错误信息）。
    pub compact_jws: String,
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

/// 单主会话写控制代际（`controlEpoch`）。
///
/// 由“宿主启动代际 + 宿主单次运行内全局单调计数”组成：
/// - `host_boot_id`：每次宿主启动时生成的新标识，重启后必然变化，旧代际永远不会与新代际相等；
/// - `counter`：在宿主单次运行内对全部会话全局单调递增，不随会话释放、空闲回收或重新加载重置。
///
/// 对外线上表示为不透明字符串，客户端只能原样回传与做相等比较，不得解析或比较大小。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ControlEpoch {
    host_boot_id: u64,
    counter: u64,
}

impl ControlEpoch {
    const TOKEN_PREFIX: &str = "ce1";

    /// 由宿主启动代际与运行期全局计数构造控制代际。
    #[must_use]
    pub const fn new(host_boot_id: u64, counter: u64) -> Self {
        Self {
            host_boot_id,
            counter,
        }
    }

    /// 返回宿主启动代际。
    #[must_use]
    pub const fn host_boot_id(&self) -> u64 {
        self.host_boot_id
    }

    /// 返回宿主单次运行内的全局单调计数。
    #[must_use]
    pub const fn counter(&self) -> u64 {
        self.counter
    }

    /// 编码为线上不透明控制代际令牌字符串。
    #[must_use]
    pub fn encode_token(&self) -> String {
        encode_boot_scoped(Self::TOKEN_PREFIX, self.host_boot_id, self.counter)
    }

    /// 从线上不透明控制代际令牌字符串还原结构。
    #[must_use]
    pub fn decode_token(token: &str) -> Option<Self> {
        decode_boot_scoped(Self::TOKEN_PREFIX, token)
            .map(|(host_boot_id, counter)| Self::new(host_boot_id, counter))
    }
}

/// 线上以不透明令牌字符串表示（`ce1_<16 位十六进制>_<16 位十六进制>`）。
impl Serialize for ControlEpoch {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode_token())
    }
}

impl<'de> Deserialize<'de> for ControlEpoch {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let token = String::deserialize(deserializer)?;
        Self::decode_token(&token)
            .ok_or_else(|| serde::de::Error::custom("controlEpoch 令牌格式无效"))
    }
}

/// 会话时间线代际（`generation`）。
///
/// 与 [`ControlEpoch`] 同构：“宿主启动标识 + 单次运行内全局单调计数”。宿主启动标识每次启动随机生成，
/// 因此代际跨重启、跨展示快照缓存丢失都不会复用，**无需在 `control.db` 预写代际租约**。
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
///
/// - `generation`：不透明时间线代际（重放换代或崩溃缺口恢复时由宿主分配新值，只做相等比较）；
/// - `event_seq`：当前代际内由 `SessionActor` 严格单调递增分配的事件序号（推进流游标与快照水位）；
/// - `anchor_seq`：目标条目首次出现时的位置序号（恒满足 `anchor_seq <= event_seq`；工具晚完成原位更新保持首次 `anchor_seq` 不变，确保不重排后续文字）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AttentionDigestEnvelope {
    /// 独立于真实 `deviceId` 的随机不透明推送路由标识（防多中继枚举设备列表）。
    pub push_target_id: String,
    /// 推送去重标识。
    pub notification_id: String,
    /// 外层投递紧急度提示（`Alert` 或 `Silent`）。
    pub urgency: AttentionUrgency,
    /// 经定长填充并绑定 AAD 的 RFC 9180 HPKE 密文（Base64URL 编码，严禁含会话敏感正文）。
    pub ciphertext: String,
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
    /// 当前客户端未持有目标主会话的写控制权或 `controlEpoch` 不匹配。
    ControlEpochMismatch,
    /// 请求参数违反闭合结构契约（含同幂等键不同参数冲突）。
    InvalidRequest,
    /// 节点活跃主会话名额已满且无可安全回收候选。
    CapacityExhausted,
    /// 对端 Harness 按标准 ACP 表达不支持该能力。
    CapabilityUnsupported,
    /// 核心控制面存储或内部协调不可用。
    InternalUnavailable,
}

/// 返回产品当前版本号。
#[must_use]
pub const fn product_version() -> &'static str {
    PRODUCT_VERSION
}

/// `Command` 原语的线上请求信封（幂等作用域为 `(clientId, requestId)`，`clientId` 由连接授权确定）。
///
/// 幂等记录的存储持久级别由宿主按指令类型静态确定，客户端不在线上声明（见 ADR-0008）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CommandEnvelope<P> {
    /// 客户端生成的幂等请求标识（同键异参返回 `InvalidRequest`）。
    pub request_id: String,
    /// 指令名称（随首批会话与宿主管控指令落地收敛为强类型判别联合，见 ADR-0008）。
    pub action: String,
    /// 会话写指令必须携带的写控制代际令牌（只做相等比较）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "ControlEpochToken"))]
    pub control_epoch: Option<ControlEpoch>,
    /// 指令载荷。
    pub payload: P,
}

/// `Watch` 原语的线上状态快照帧（订阅即获最新完整状态，中间旧态自动覆盖）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct WatchFrame<S> {
    /// 订阅主题标识。
    pub topic: String,
    /// 主题内单调递增的状态修订号（不超过 [`MAX_SAFE_TIMELINE_SEQ`]）。
    pub revision: u64,
    /// 完整状态快照。
    pub state: S,
}

/// `CursorStream` 原语的线上有序增量帧。
///
/// 线上 `eventSeq` 严格单调递增但**不保证连续**：积压合并会折叠同锚点的中间事件，
/// 客户端续接时只依赖 `(generation, lastEventSeq)` 水位比较。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
}

/// 单条结构化对话时间线条目投影模型（单一真源）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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

#[cfg(test)]
mod tests {
    use super::*;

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

        let valid_hello = HelloFrame::current(ClientKind::DesktopWorkbench);
        assert_eq!(valid_hello.validate_version(), Ok(()));

        let mismatch_hello = HelloFrame {
            protocol_version: PROTOCOL_VERSION + 1,
            product_version: "0.2.0".to_owned(),
            client_kind: ClientKind::ExternalClient,
            features: Vec::new(),
        };
        assert_eq!(
            mismatch_hello.validate_version(),
            Err(ContractErrorCategory::ProtocolIncompatible)
        );
    }

    #[test]
    fn remote_peer_roles_never_map_to_local_owner_and_reject_local_client_kinds() {
        for role in [RemotePeerRole::Client, RemotePeerRole::Notifier] {
            assert_ne!(role.granted_scope(), AccessScope::LocalOwner);
            assert_ne!(role.granted_scope(), AccessScope::LocalAdmin);
            assert!(!role.expected_client_kind().is_local_only());
        }
        assert!(ClientKind::DesktopWorkbench.is_local_only());
        assert!(ClientKind::LocalCli.is_local_only());
        assert_eq!(
            RemotePeerRole::Notifier.expected_client_kind(),
            ClientKind::NotifierRelay
        );
    }

    #[test]
    fn control_epoch_never_matches_across_host_restarts_and_roundtrips_token() {
        let before_restart = ControlEpoch::new(0xA1, 5);
        let after_restart = ControlEpoch::new(0xB2, 5);
        assert_ne!(before_restart, after_restart);
        assert_ne!(before_restart.encode_token(), after_restart.encode_token());
        assert_eq!(
            ControlEpoch::decode_token(&before_restart.encode_token()),
            Some(before_restart)
        );
        assert_eq!(ControlEpoch::decode_token("invalid"), None);
    }

    #[test]
    fn timeline_generation_is_opaque_and_never_collides_with_control_epoch_tokens() {
        let before_restart = TimelineGeneration::new(0xA1, 1);
        let after_restart = TimelineGeneration::new(0xB2, 1);
        assert_ne!(before_restart, after_restart);
        assert_eq!(
            TimelineGeneration::decode_token(&before_restart.encode_token()),
            Some(before_restart)
        );
        // 两类令牌前缀不同，不能互相解析。
        let epoch_token = ControlEpoch::new(0xA1, 1).encode_token();
        assert_eq!(TimelineGeneration::decode_token(&epoch_token), None);
        assert_eq!(
            ControlEpoch::decode_token(&before_restart.encode_token()),
            None
        );
        assert_eq!(TimelineGeneration::decode_token("tg1_00_00"), None);
    }

    #[test]
    fn timeline_event_stamp_enforces_anchor_order_and_safe_js_integer_bounds() {
        let g1 = TimelineGeneration::new(0xA1, 1);
        let s1 = NonZeroU64::MIN;
        let s3 = NonZeroU64::new(3).unwrap_or(NonZeroU64::MIN);

        let first = TimelineEventStamp::try_new_anchor(g1, s1);
        assert!(first.is_ok());
        if let Ok(stamp) = first {
            assert!(!stamp.is_in_place_update());
            assert_eq!(stamp.anchor_seq(), s1);
        }

        let update = TimelineEventStamp::try_in_place_update(g1, s3, s1);
        assert!(update.is_ok());
        if let Ok(stamp) = update {
            assert!(stamp.is_in_place_update());
            assert_eq!(stamp.anchor_seq(), s1);
            assert_eq!(stamp.event_seq(), s3);
        }

        // 锚点号大于当前事件序号时必须拒绝，禁止把条目指向未来位置。
        assert_eq!(
            TimelineEventStamp::try_in_place_update(g1, s1, s3),
            Err(EventStampError::AnchorExceedsEventSeq {
                anchor_seq: s3,
                event_seq: s1,
            })
        );

        // 超出 JS Number.MAX_SAFE_INTEGER (2^53 - 1) 的序号必须被拒绝，防止跨端 JSON 精度丢失。
        let unsafe_js_seq = NonZeroU64::new(MAX_SAFE_TIMELINE_SEQ + 1).unwrap_or(NonZeroU64::MIN);
        assert_eq!(
            TimelineEventStamp::try_new_anchor(g1, unsafe_js_seq),
            Err(EventStampError::ExceedsSafeJsInteger {
                value: unsafe_js_seq,
            })
        );
        assert_eq!(
            TimelineEventStamp::try_in_place_update(g1, unsafe_js_seq, s1),
            Err(EventStampError::ExceedsSafeJsInteger {
                value: unsafe_js_seq,
            })
        );
    }

    #[test]
    fn wire_format_uses_snake_case_enums_camel_case_fields_and_opaque_epoch() {
        let scope = serde_json::to_string(&AccessScope::RemoteNotifier).ok();
        assert_eq!(scope.as_deref(), Some("\"remote_notifier\""));

        let envelope = CommandEnvelope {
            request_id: "r1".to_owned(),
            action: "session.prompt".to_owned(),
            control_epoch: Some(ControlEpoch::new(0xA1, 2)),
            payload: (),
        };
        let json = serde_json::to_value(&envelope).unwrap_or_default();
        assert_eq!(json["requestId"], "r1");
        // 持久级别由宿主按指令类型决定，不出现在线上信封中（ADR-0008）。
        assert!(json.get("durability").is_none());
        assert_eq!(
            json["controlEpoch"],
            "ce1_00000000000000a1_0000000000000002"
        );

        // 未携带写控制代际时省略字段而不是输出 null。
        let read_only = CommandEnvelope {
            control_epoch: None,
            ..envelope
        };
        let json = serde_json::to_value(&read_only).unwrap_or_default();
        assert!(json.get("controlEpoch").is_none());

        assert!(serde_json::from_str::<ControlEpoch>("\"not-a-token\"").is_err());

        // 只做加法的演进规则：接收方忽略不认识的字段（ADR-0007），旧客户端多带的字段也不会导致整帧失败。
        let tolerant: Result<CommandEnvelope<()>, _> = serde_json::from_str(
            r#"{"requestId":"r2","action":"session.prompt","payload":null,"durability":"persistent","futureField":1}"#,
        );
        assert!(tolerant.is_ok());
    }

    #[test]
    fn hello_features_default_to_empty_for_older_clients() {
        let parsed: Result<HelloFrame, _> = serde_json::from_str(
            r#"{"protocolVersion":1,"productVersion":"0.1.0","clientKind":"local_cli"}"#,
        );
        let Ok(hello) = parsed else {
            unreachable!("缺省 features 的旧客户端 Hello 必须可解析");
        };
        assert!(hello.features.is_empty());
        assert_eq!(hello.client_kind, ClientKind::LocalCli);
    }

    #[test]
    fn timeline_event_stamp_deserialization_revalidates_invariants() {
        let g = TimelineGeneration::new(0xA1, 1).encode_token();
        let ok: Result<TimelineEventStamp, _> = serde_json::from_str(&format!(
            r#"{{"generation":"{g}","eventSeq":3,"anchorSeq":1}}"#
        ));
        assert!(ok.is_ok_and(|stamp| stamp.is_in_place_update()));

        // 锚点指向未来、超出 2^53 - 1、序号为 0 或代际不是不透明令牌的线上数据一律拒绝。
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
}

/// TypeScript 契约生成与漂移门禁。
///
/// `cargo test` 会把本 Crate 的公开协议类型渲染为 TypeScript 并与已提交的
/// `clients/packages/contract-client/src/generated/contract.ts` 逐字比对；修改契约后执行
/// `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p contract` 重新生成并提交。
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

    fn render() -> String {
        // 契约序号已在定序源头收紧到 2^53 - 1，64 位整数统一映射为 JS number。
        let cfg = Config::new().with_large_int("number");
        let mut out = String::new();
        out.push_str(
            "// 本文件由 `crates/contract` 自动生成，请勿手工修改。\n\
             // 重新生成：AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p contract\n\n",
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
        out.push_str(
            "/**\n * 单主会话写控制代际（`controlEpoch`）的线上不透明令牌。\n \
             * 客户端只能原样回传与做相等比较，不得解析、排序或比较大小。\n */\n\
             export type ControlEpochToken = string & { readonly __brand: \"ControlEpochToken\" };\n\n",
        );
        out.push_str(
            "/**\n * 会话时间线代际（`generation`）的线上不透明令牌。\n \
             * 客户端续接时只判断是否与本地游标代际相等，不得解析、排序或比较大小。\n */\n\
             export type TimelineGenerationToken = string & { readonly __brand: \"TimelineGenerationToken\" };\n\n",
        );

        push_decl::<PrimitiveKind>(&cfg, &mut out);
        push_decl::<AccessScope>(&cfg, &mut out);
        push_decl::<ClientKind>(&cfg, &mut out);
        push_decl::<RemotePeerRole>(&cfg, &mut out);
        push_decl::<DeltaMergeMode>(&cfg, &mut out);
        push_decl::<AttentionUrgency>(&cfg, &mut out);
        push_decl::<ContractErrorCategory>(&cfg, &mut out);
        push_decl::<HelloFrame>(&cfg, &mut out);
        push_decl::<WelcomeFrame>(&cfg, &mut out);
        push_decl::<DeviceAssertion>(&cfg, &mut out);
        push_decl::<TimelineEventStamp>(&cfg, &mut out);
        push_decl::<TimelineItemKind>(&cfg, &mut out);
        push_decl::<TimelineItemModel>(&cfg, &mut out);
        push_decl::<StreamLaggedNotice>(&cfg, &mut out);
        push_decl::<AttentionDigestEnvelope>(&cfg, &mut out);
        push_decl::<CommandEnvelope<()>>(&cfg, &mut out);
        push_decl::<WatchFrame<()>>(&cfg, &mut out);
        push_decl::<CursorStreamFrame<()>>(&cfg, &mut out);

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
            "TypeScript 契约与 Rust 真源不一致，请执行 `{UPDATE_ENV}=1 cargo test -p contract` 重新生成并提交"
        );
    }
}
