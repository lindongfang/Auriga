//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、通信三原语（`Command` / `Watch` / `CursorStream`）载荷骨架、
//! 连接权限范围、会话统一事件编号与错误分类，不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

use std::fmt;
use std::num::NonZeroU64;

/// 产品编译期语义版本号。
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 桌面端大体积二进制与长文本旁路只读协议 Scheme。
pub const BLOB_URI_SCHEME: &str = "auriga-blob";

/// 同源 Web 端大体积二进制与长文本旁路只读路径前缀。
pub const BLOB_HTTP_PREFIX: &str = "/api/access/v1/blobs";

/// 跨端共享通信层的三类核心原语类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveKind {
    /// 带幂等请求标识的一元强类型请求/响应指令。
    Command,
    /// 最新状态快照监听流（晚订阅获最新完整快照，中间过期状态自动覆盖）。
    Watch,
    /// 带统一事件编号游标的有序增量流（用于对话时间线与子 Agent 展开）。
    CursorStream,
}

/// 共享通信连接在握手认证时被授予的权限范围。
///
/// 三条接入路径（桌面进程内 IPC、本机 Owner Named Pipe、远程同源 WSS）全部走同一个共享通信入口，
/// 本机与远程的差异仅体现在建立连接时经底层认证核验后绑定的权限范围。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessScope {
    /// 本机进程所有者范围（进程内桌面通道或经当前操作系统用户 SID 校验的 Owner Named Pipe）：
    /// 可执行完整对等会话协同及本机宿主管控（配对发起与指纹批准、远程网关开关、宿主配置、备份恢复、停机）。
    LocalOwner,
    /// 远程受信客户端范围（经 TLS 与应用层身份签名核验的同源 Web 连接）：
    /// 仅可执行授权范围内的会话协同（浏览、接管 `controlEpoch`、队列输入、严格审批裁决）及常规设备/容量查看与释放。
    RemoteClient,
}

/// 服务端面向不同带宽通道的增量帧合并策略。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoalescePolicy {
    /// 本机高带宽通道（Tauri 进程内 IPC 或本机 Owner Named Pipe）：按帧率微批直推。
    MicroBatch16Ms,
    /// 远程网络通道（如 Tailscale / 移动蜂窝 WSS）：按发送水位自适应折叠同一 `anchor_seq` 条目增量。
    AdaptiveBackpressure,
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

/// 构造 [`TimelineEventStamp`] 时违反锚点顺序不变量的错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventStampError {
    /// 原位更新引用的首次位置序号 `anchor_seq` 大于当前事件序号 `event_seq`（不能指向未来尚未出现的条目）。
    AnchorExceedsEventSeq {
        /// 尝试绑定的锚点序号。
        anchor_seq: NonZeroU64,
        /// 当前分配的事件序号。
        event_seq: NonZeroU64,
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
        }
    }
}

impl std::error::Error for EventStampError {}

/// 会话接入层统一签发的时间线事件定序戳（实时 `CursorStream` 推送与 `transcript.db` 历史快照共用）。
///
/// - `generation`：时间线代际（从 1 开始；外部 CLI 改写历史经标准重放重建快照，或快照写入缺口恢复时递增）；
/// - `event_seq`：当前代际内由会话接入层严格单调递增分配的事件序号（推进流游标与快照水位）；
/// - `anchor_seq`：目标条目首次出现时的位置序号（恒满足 `anchor_seq <= event_seq`；工具晚完成原位更新保持首次 `anchor_seq` 不变，确保不重排后续文字）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TimelineEventStamp {
    generation: NonZeroU64,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TimelineEventStamp {
    /// 为新首次出现的时间线条目构造事件定序戳（`anchor_seq == event_seq`）。
    #[must_use]
    pub const fn new_anchor(generation: NonZeroU64, event_seq: NonZeroU64) -> Self {
        Self {
            generation,
            event_seq,
            anchor_seq: event_seq,
        }
    }

    /// 为已有条目的原位更新构造事件定序戳（校验 `anchor_seq <= event_seq`）。
    ///
    /// # Errors
    ///
    /// 当 `anchor_seq > event_seq` 时返回 [`EventStampError::AnchorExceedsEventSeq`]。
    pub const fn try_in_place_update(
        generation: NonZeroU64,
        event_seq: NonZeroU64,
        anchor_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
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

/// 跨端公开错误分类基线（不泄漏内部路径、密钥或敏感正文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContractErrorCategory {
    /// 未认证、签名无效、设备已撤销或连接权限范围（`AccessScope`）不足。
    Unauthorized,
    /// 当前客户端未持有目标主会话的写控制权或 `controlEpoch` 不匹配。
    ControlEpochMismatch,
    /// 请求参数违反闭合结构契约。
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
    fn version_and_blob_constants_are_non_empty() {
        assert!(!product_version().is_empty());
        assert_eq!(BLOB_URI_SCHEME, "auriga-blob");
        assert!(BLOB_HTTP_PREFIX.starts_with('/'));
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
    fn timeline_event_stamp_enforces_anchor_order_invariant() {
        let g1 = NonZeroU64::MIN;
        let s1 = NonZeroU64::MIN;
        let s3 = NonZeroU64::new(3).unwrap_or(NonZeroU64::MIN);

        let first = TimelineEventStamp::new_anchor(g1, s1);
        assert!(!first.is_in_place_update());
        assert_eq!(first.anchor_seq(), s1);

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
    }
}
