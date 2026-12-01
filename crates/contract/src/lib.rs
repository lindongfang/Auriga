//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、首帧 `Hello` 版本握手、通信三原语（`Command` / `Watch` / `CursorStream`）载荷骨架、
//! 连接权限范围、受跨语言安全整数上限约束的会话统一事件编号与错误分类，
//! 不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

use std::fmt;
use std::num::NonZeroU64;

/// 产品编译期语义版本号。
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 客户端—宿主共享通信协议主版本号（首帧 `Hello` 握手强校验）。
pub const PROTOCOL_VERSION: u32 = 1;

/// 跨语言（Rust `u64` ↔ JSON / JavaScript `Number.MAX_SAFE_INTEGER`）安全整数上限（`2^53 - 1`）。
///
/// 时间线代际与事件序号在定序源头统一受此上限约束，确保 `specta` 导出的 TypeScript `number`
/// 在标准 `JSON.parse` 下零精度丢失（按每秒 10 万事件计算仍可连续运行逾 2850 年）。
pub const MAX_SAFE_TIMELINE_SEQ: u64 = (1_u64 << 53) - 1;

/// 桌面端大体积二进制与长文本旁路只读协议 Scheme。
pub const BLOB_URI_SCHEME: &str = "auriga-blob";

/// 外部原生客户端大体积二进制与长文本旁路只读路径前缀（设备 JWS 请求头鉴权，支持 HTTP `Range`）。
pub const BLOB_HTTP_PREFIX: &str = "/api/access/v1/blobs";

/// 跨端共享通信层的三类核心原语类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessScope {
    /// 本机进程所有者范围（进程内桌面通道或经当前操作系统用户身份核验的本机 Owner 通道）：
    /// 可执行完整对等会话协同及本机宿主管控（配对指纹批准、远程网关热开关、宿主配置、备份恢复、停机）。
    LocalOwner,
    /// 外部受信客户端范围（经 TLS SPKI 固定与应用层设备 JWS 身份核验的远程连接）：
    /// 可执行授权范围内的会话协同（浏览、接管 `controlEpoch`、队列输入、严格审批裁决）及常规设备/容量查看与释放。
    RemoteClient,
    /// 外部只读推送中继范围（经配对指纹审批的 `notifier` 连接）：
    /// 结构上无会话读令牌、禁止一切 `Command` 与 `CursorStream`，仅可订阅自身管辖范围的 HPKE 加密 `AttentionDigest`。
    RemoteNotifier,
}

/// 首帧 `Hello` 握手中声明的接入客户端形态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

/// `CursorStream` 在待发缓冲出现积压时对同一 `anchor_seq` 条目的跨交错帧合并语义。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeltaMergeMode {
    /// 文本增量（消息正文、思考片段）按顺序拼接，绝不覆盖丢字。
    Append,
    /// 工具调用进度或运行状态快照以最新状态原位覆盖旧载荷。
    Replace,
}

/// `Command` 幂等去重记录的存储持久性分级（消除 `control.db` 单写锁无谓争用）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandDurability {
    /// 涉及 `control.db` 持久状态或向 Harness 派发外部副作用，与业务事务同原子写入 `control.db` 幂等表。
    Persistent,
    /// 权威仅在运行期内存且重启归零的瞬态协调指令（如 `controlEpoch` 接管/释放），在内存有界 LRU 去重。
    Ephemeral,
}

/// 面向 `RemoteNotifier` 外层暴露的推送投递紧急度提示（无需提醒时直接静默抑制不下发帧）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttentionUrgency {
    /// 新增待决权限审批或执行异常中断，需响铃/弹窗提醒用户。
    Alert,
    /// 先前未读提醒已在桌面端或其他设备处理完毕，需静默清除客户端角标而不触发震动响铃。
    Silent,
}

/// 连接首帧强制执行的协议版本与客户端身份能力握手帧。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HelloFrame {
    /// 客户端支持的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 客户端产品语义版本号（仅供诊断展示，不做兼容性硬锁）。
    pub product_version: String,
    /// 客户端类型声明。
    pub client_kind: ClientKind,
}

impl HelloFrame {
    /// 构造与当前宿主协议版本一致的首帧握手载荷。
    #[must_use]
    pub fn current(client_kind: ClientKind) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            client_kind,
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
        format!("ce1_{:016x}_{:016x}", self.host_boot_id, self.counter)
    }

    /// 从线上不透明控制代际令牌字符串还原结构。
    #[must_use]
    pub fn decode_token(token: &str) -> Option<Self> {
        let rest = token.strip_prefix("ce1_")?;
        let (boot_hex, counter_hex) = rest.split_once('_')?;
        if boot_hex.len() != 16 || counter_hex.len() != 16 {
            return None;
        }
        let host_boot_id = u64::from_str_radix(boot_hex, 16).ok()?;
        let counter = u64::from_str_radix(counter_hex, 16).ok()?;
        Some(Self {
            host_boot_id,
            counter,
        })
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
    /// 代际或序号超出跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`）。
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
                "时间线编号 ({value}) 超出跨语言安全整数上限 ({MAX_SAFE_TIMELINE_SEQ})"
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
/// - `generation`：时间线代际（从 1 开始；启用前先写入 `control.db` 预写租约，重放换代或崩溃缺口恢复时递增）；
/// - `event_seq`：当前代际内由 `SessionActor` 严格单调递增分配的事件序号（推进流游标与快照水位）；
/// - `anchor_seq`：目标条目首次出现时的位置序号（恒满足 `anchor_seq <= event_seq`；工具晚完成原位更新保持首次 `anchor_seq` 不变，确保不重排后续文字）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TimelineEventStamp {
    generation: NonZeroU64,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TimelineEventStamp {
    /// 为新首次出现的时间线条目构造事件定序戳（`anchor_seq == event_seq`，校验 `<= 2^53 - 1`）。
    ///
    /// # Errors
    ///
    /// 当 `generation` 或 `event_seq` 超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]。
    pub const fn try_new_anchor(
        generation: NonZeroU64,
        event_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(generation) {
            return Err(err);
        }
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
    /// - 当任一字段超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]；
    /// - 当 `anchor_seq > event_seq` 时返回 [`EventStampError::AnchorExceedsEventSeq`]。
    pub const fn try_in_place_update(
        generation: NonZeroU64,
        event_seq: NonZeroU64,
        anchor_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(generation) {
            return Err(err);
        }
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
    pub const fn generation(&self) -> NonZeroU64 {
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

/// 慢连接待发缓冲触及字节硬上限时下发的流滞后降级通知（引导客户端走快照分页补齐后重续游标）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StreamLaggedNotice {
    /// 当前活跃时间线代际。
    pub generation: NonZeroU64,
    /// 丢弃积压缓冲时的最新事件水位序号。
    pub watermark_event_seq: u64,
}

/// 面向 `RemoteNotifier` 按中继管辖范围下发的端到端 HPKE 加密提醒信封。
#[derive(Clone, Debug, Eq, PartialEq)]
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_hello_and_blob_constants_enforce_protocol_gate() {
        assert!(!product_version().is_empty());
        assert_eq!(BLOB_URI_SCHEME, "auriga-blob");
        assert!(BLOB_HTTP_PREFIX.starts_with('/'));
        assert_eq!(MAX_SAFE_TIMELINE_SEQ, 9_007_199_254_740_991);

        let valid_hello = HelloFrame::current(ClientKind::DesktopWorkbench);
        assert_eq!(valid_hello.validate_version(), Ok(()));

        let mismatch_hello = HelloFrame {
            protocol_version: PROTOCOL_VERSION + 1,
            product_version: "0.2.0".to_owned(),
            client_kind: ClientKind::ExternalClient,
        };
        assert_eq!(
            mismatch_hello.validate_version(),
            Err(ContractErrorCategory::ProtocolIncompatible)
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
    fn timeline_event_stamp_enforces_anchor_order_and_safe_js_integer_bounds() {
        let g1 = NonZeroU64::MIN;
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
}
