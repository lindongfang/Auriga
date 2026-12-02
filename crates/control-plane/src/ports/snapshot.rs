//! 展示快照库恢复端口（依赖反转边界）。
//!
//! `auriga-control-plane` 只依赖本模块定义的端口与类型，不依赖 `auriga-transcript` 具体实现：
//! 由 `auriga-host` 把 `transcript.db` 适配为 [`SnapshotRecoverySource`] 注入。展示快照库独立于 `control.db`，
//! 端口实现**不得因 I/O 异常阻塞或报错**，读取失败时返回 [`SnapshotRecoveryState::unavailable`]，
//! 由定序器保守地分配新代际。
//!
//! 写入侧端口（有界通道批量合并落盘与写入缺口标记）随 Milestone 1 存储设计落地。

use auriga_contract::TimelineGeneration;

/// 单个主会话在 `transcript.db` `active_dirty_sessions` 表中的持久化排空状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionDirtyState {
    /// 上次卸载或停机时已完整排空落盘，无未决内存窗口。
    Clean,
    /// 宿主异常断电或强杀时尚处于活跃写入态（残留在 `active_dirty_sessions` 中），可能丢失尾部批量合并帧。
    DirtyUnclosed,
}

/// 单个会话在 `transcript.db` 中已持久化的统一事件水位快照。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotWatermark {
    generation: TimelineGeneration,
    last_event_seq: u64,
    has_write_gap: bool,
}

impl SnapshotWatermark {
    /// 构造无缺口的已落盘事件水位。
    #[must_use]
    pub const fn continuous(generation: TimelineGeneration, last_event_seq: u64) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: false,
        }
    }

    /// 构造标记存在持久化写入缺口的水位（实时流未受阻，但快照丢失部分增量，下次恢复须换代）。
    #[must_use]
    pub const fn with_write_gap(generation: TimelineGeneration, last_event_seq: u64) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: true,
        }
    }

    /// 返回快照所属的时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回该代际内已连续落盘的最大 `event_seq`（`0` 表示该代际尚无已落盘事件）。
    #[must_use]
    pub const fn last_event_seq(&self) -> u64 {
        self.last_event_seq
    }

    /// 返回快照是否在落盘期间发生过写入缺口。
    #[must_use]
    pub const fn has_write_gap(&self) -> bool {
        self.has_write_gap
    }
}

/// 打开会话时从展示快照库读取的恢复依据。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotRecoveryState {
    /// 已落盘的事件水位（缓存被系统清理或从未写入时为 `None`）。
    pub watermark: Option<SnapshotWatermark>,
    /// 会话级脏关闭状态。
    pub dirty: SessionDirtyState,
}

impl SnapshotRecoveryState {
    /// 快照库不可用（I/O 异常、损坏或被清理）时的保守恢复依据：视为无快照且脏关闭，强制换代。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            watermark: None,
            dirty: SessionDirtyState::DirtyUnclosed,
        }
    }
}

/// 展示快照库恢复读取端口（由 `auriga-host` 以 `auriga-transcript` 实现注入）。
pub trait SnapshotRecoverySource: Send + Sync {
    /// 读取指定根主会话的恢复依据；任何读取故障都必须降级为 [`SnapshotRecoveryState::unavailable`]。
    fn recovery_state(&self, root_session_id: &str) -> SnapshotRecoveryState;
}
