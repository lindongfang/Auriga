//! 物理隔离的受管展示快照库（`transcript.db`）与轮次分页引擎边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），存放于操作系统标准缓存目录，
//! 仅承担首屏快照秒开、流式增量窗口批量合并落盘（Write Coalescing）、`session_subagents` 侧表维护、
//! 可证明轮次游标切片与大块 `Blob` 引用缓存；读写故障在模块内降级，不阻塞控制面安全裁决。
//!
//! # 统一事件编号与会话级崩溃缺口隔离
//!
//! 本模块**不独立生成事件序号**，原样持久化控制面 `SessionActor` 统一签发的 [`TimelineEventStamp`]
//! （`generation`、`event_seq`、`anchor_seq`）。为避免全库粗粒度脏标记在系统断电时误伤未激活的冷会话，
//! `transcript.db` 按活跃加载会话维护轻量 `active_dirty_sessions` 表（映射为 [`SessionDirtyState`]）：
//! 仅当会话正常排空且无写入缺口时沿用当前代际续接，否则配合 `control.db` 预写代际租约推进新代际。

use std::num::NonZeroU64;

pub use contract::TimelineEventStamp;

/// 默认展示快照滑动保留天数（仅随实际写入或发现实质变更的原生同步刷新）。
pub const DEFAULT_RETENTION_DAYS: u32 = 30;

/// 默认展示快照库总磁盘容量上限（10 GiB）。
pub const DEFAULT_MAX_STORAGE_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// 默认单页轮次数量。
pub const DEFAULT_TURNS_PER_PAGE: u16 = 10;

/// 会话历史轮次分页方向。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TurnPageDirection {
    /// 父主会话默认分页方向：从最新一页往早倒序翻页，页内保持从早到晚顺序。
    BackwardFromLatest,
    /// 子 Agent 会话在父步骤内展开时的分页方向：从第 1 轮开始正序分页。
    ForwardFromFirst,
}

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
    generation: NonZeroU64,
    last_event_seq: u64,
    has_write_gap: bool,
}

impl SnapshotWatermark {
    /// 构造无缺口的已落盘事件水位。
    #[must_use]
    pub const fn continuous(generation: NonZeroU64, last_event_seq: u64) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: false,
        }
    }

    /// 构造标记存在持久化写入缺口的水位（实时流未受阻，但快照丢失部分增量，下次恢复须推进新代际）。
    #[must_use]
    pub const fn with_write_gap(generation: NonZeroU64, last_event_seq: u64) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: true,
        }
    }

    /// 返回快照所属的时间线代际。
    #[must_use]
    pub const fn generation(&self) -> NonZeroU64 {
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

/// 展示快照库治理策略配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TranscriptRetentionPolicy {
    /// 滑动保留期（天）。
    pub retention_days: u32,
    /// 总磁盘占用上限（字节）。
    pub max_storage_bytes: u64,
}

impl TranscriptRetentionPolicy {
    /// 返回架构规格定义的默认快照保留策略。
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            retention_days: DEFAULT_RETENTION_DAYS,
            max_storage_bytes: DEFAULT_MAX_STORAGE_BYTES,
        }
    }
}

impl Default for TranscriptRetentionPolicy {
    fn default() -> Self {
        Self::standard()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_retention_dirty_state_and_watermark_preserve_invariants() {
        let policy = TranscriptRetentionPolicy::default();
        assert_eq!(policy.retention_days, 30);
        assert_eq!(policy.max_storage_bytes, 10_737_418_240);
        assert_eq!(DEFAULT_TURNS_PER_PAGE, 10);
        assert_ne!(SessionDirtyState::Clean, SessionDirtyState::DirtyUnclosed);

        let g1 = NonZeroU64::MIN;
        let clean = SnapshotWatermark::continuous(g1, 42);
        assert_eq!(clean.generation(), g1);
        assert_eq!(clean.last_event_seq(), 42);
        assert!(!clean.has_write_gap());

        let gapped = SnapshotWatermark::with_write_gap(g1, 42);
        assert!(gapped.has_write_gap());
    }
}
