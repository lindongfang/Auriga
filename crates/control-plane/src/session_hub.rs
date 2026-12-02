//! 整棵主子会话树共享 `SessionActor` 的统一事件定序器、容量治理、共享队列与严格审批边界。

use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use contract::{MAX_SAFE_TIMELINE_SEQ, TimelineEventStamp, TimelineGeneration};

use crate::snapshot::{SessionDirtyState, SnapshotRecoveryState, SnapshotWatermark};

/// 默认活跃加载主会话名额上限（子 Agent 会话共驻所属主会话 `SessionActor`，不单独占用名额）。
pub const DEFAULT_MAX_ACTIVE_SESSIONS: usize = 50;

/// 可安全释放主会话的默认无活动自动回收阈值（30 分钟）。
pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 30 * 60;

/// 单个主会话共享输入队列的默认最大等待槽位数。
pub const MAX_QUEUED_INPUTS_PER_SESSION: usize = 3;

/// 由宿主配置文件解析并注入控制面监督者的会话资源治理策略。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionResourcePolicy {
    /// 同时处于活跃加载态的根主会话上限（至少为 1）。
    pub max_active_sessions: usize,
    /// 空闲主会话自动回收阈值（秒）。
    pub idle_reclaim_seconds: u64,
    /// 单个活跃主会话允许排队的待发送输入槽位数（至少为 1）。
    pub max_queued_inputs_per_session: usize,
}

impl SessionResourcePolicy {
    /// 返回架构规格定义的标准默认资源治理策略。
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            max_active_sessions: DEFAULT_MAX_ACTIVE_SESSIONS,
            idle_reclaim_seconds: DEFAULT_IDLE_RECLAIM_SECONDS,
            max_queued_inputs_per_session: MAX_QUEUED_INPUTS_PER_SESSION,
        }
    }

    /// 归一化配置值，确保名额与队列容量至少为 1。
    #[must_use]
    pub const fn sanitized(self) -> Self {
        Self {
            max_active_sessions: if self.max_active_sessions == 0 {
                1
            } else {
                self.max_active_sessions
            },
            idle_reclaim_seconds: self.idle_reclaim_seconds,
            max_queued_inputs_per_session: if self.max_queued_inputs_per_session == 0 {
                1
            } else {
                self.max_queued_inputs_per_session
            },
        }
    }
}

impl Default for SessionResourcePolicy {
    fn default() -> Self {
        Self::standard()
    }
}

/// 会话接入统一事件定序器可能返回的错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SequencerError {
    /// 按稳定条目键原位更新时传入了空键字符串。
    EmptyItemKey,
    /// 事件序号达到跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`），或宿主代际计数耗尽。
    CounterOverflow,
}

impl fmt::Display for SequencerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyItemKey => f.write_str("原位更新稳定条目键不得为空字符串"),
            Self::CounterOverflow => write!(
                f,
                "会话时间线事件序号超出跨语言安全上限 ({MAX_SAFE_TIMELINE_SEQ}) 或宿主代际计数耗尽"
            ),
        }
    }
}

impl std::error::Error for SequencerError {}

const fn checked_next_safe_nonzero(current: u64) -> Result<NonZeroU64, SequencerError> {
    if current >= MAX_SAFE_TIMELINE_SEQ {
        return Err(SequencerError::CounterOverflow);
    }
    match NonZeroU64::new(current + 1) {
        Some(nz) => Ok(nz),
        None => Err(SequencerError::CounterOverflow),
    }
}

/// 宿主级时间线代际分配器（全部 `SessionActor` 共享，单次运行内全局单调）。
///
/// 代际由“本次宿主启动标识 + 运行期计数”组成；启动标识由宿主在启动时以操作系统随机源生成，
/// 因此跨重启与跨展示快照缓存丢失都不会复用代际，无需任何持久化租约。
#[derive(Debug)]
pub struct TimelineGenerationAllocator {
    host_boot_id: u64,
    next_counter: AtomicU64,
}

impl TimelineGenerationAllocator {
    /// 以本次宿主启动标识创建分配器（计数从 1 开始）。
    #[must_use]
    pub const fn new(host_boot_id: u64) -> Self {
        Self {
            host_boot_id,
            next_counter: AtomicU64::new(1),
        }
    }

    /// 分配一个本次运行内从未使用过的新代际。
    ///
    /// # Errors
    ///
    /// 运行期计数耗尽（`u64` 溢出）时返回 [`SequencerError::CounterOverflow`]。
    pub fn allocate(&self) -> Result<TimelineGeneration, SequencerError> {
        self.next_counter
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map(|counter| TimelineGeneration::new(self.host_boot_id, counter))
            .map_err(|_| SequencerError::CounterOverflow)
    }
}

/// 从展示快照恢复依据重建定序器的结果。
#[derive(Debug)]
pub struct SequencerRecovery {
    /// 已对齐代际与水位的唯一事件定序器实例。
    pub sequencer: SessionEventSequencer,
    /// 是否沿用了快照中的原代际续接（`false` 表示已分配新代际，客户端旧游标将收到换代重置）。
    pub resumed: bool,
}

/// 主子会话树共享 `SessionActor` 独占的唯一事件定序器（不可克隆）。
///
/// - 严格限定在单个 `SessionActor` 内部独占持有（不实现 `Clone`），杜绝分叉重复发号；
/// - 按稳定条目键（如 ACP `toolCallId`）在当前代际内自动维护首次 `anchor_seq` 映射，
///   换代时自动清空映射表，从机制上禁止外部传入裸序号造成跨代错位覆盖。
#[derive(Debug)]
pub struct SessionEventSequencer {
    generation: TimelineGeneration,
    last_event_seq: u64,
    anchor_by_key: HashMap<Box<str>, NonZeroU64>,
}

impl SessionEventSequencer {
    /// 结合展示快照水位与会话级脏状态恢复定序器：
    ///
    /// - 仅当 `dirty == Clean`、快照存在、无写入缺口且水位未超 `2^53 - 1` 时，沿用快照代际无缝续接；
    /// - 其余任何情况（全新会话、缓存被系统清理、曾发生写入缺口、宿主断电导致会话残留在
    ///   `active_dirty_sessions`、快照库不可用）一律从 `allocator` 分配新代际，并从序号 0 开始。
    ///
    /// # Errors
    ///
    /// 需要分配新代际而宿主代际计数耗尽时返回 [`SequencerError::CounterOverflow`]。
    pub fn recover(
        recovery: SnapshotRecoveryState,
        allocator: &TimelineGenerationAllocator,
    ) -> Result<SequencerRecovery, SequencerError> {
        if recovery.dirty == SessionDirtyState::Clean
            && let Some(wm) = recovery.watermark
            && !wm.has_write_gap()
            && wm.last_event_seq() <= MAX_SAFE_TIMELINE_SEQ
        {
            return Ok(SequencerRecovery {
                sequencer: Self {
                    generation: wm.generation(),
                    last_event_seq: wm.last_event_seq(),
                    anchor_by_key: HashMap::new(),
                },
                resumed: true,
            });
        }

        Ok(SequencerRecovery {
            sequencer: Self {
                generation: allocator.allocate()?,
                last_event_seq: 0,
                anchor_by_key: HashMap::new(),
            },
            resumed: false,
        })
    }

    /// 当标准重放发现外部 CLI 改写原生历史并重建快照时，切换到新代际、重置序号并清空旧代条目锚点表。
    ///
    /// # Errors
    ///
    /// 宿主代际计数耗尽时返回 [`SequencerError::CounterOverflow`]。
    pub fn advance_generation(
        &mut self,
        allocator: &TimelineGenerationAllocator,
    ) -> Result<TimelineGeneration, SequencerError> {
        let next_gen = allocator.allocate()?;
        self.generation = next_gen;
        self.last_event_seq = 0;
        self.anchor_by_key.clear();
        Ok(next_gen)
    }

    /// 为无需后续原位更新的独立时间线条目分配新锚点编号（`anchor_seq == event_seq`）。
    ///
    /// # Errors
    ///
    /// 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
    pub fn assign_new_anchor(&mut self) -> Result<TimelineEventStamp, SequencerError> {
        let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
        let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
            .map_err(|_| SequencerError::CounterOverflow)?;
        self.last_event_seq = next_seq.get();
        Ok(stamp)
    }

    /// 按稳定条目键（如流式消息段标识、ACP `toolCallId` 或子 Agent 委派标识）分配首次锚点或原位更新编号：
    /// - 当前代际首次出现 `item_key`：分配 `anchor_seq == event_seq` 并记录映射；
    /// - 当前代际再次出现相同 `item_key`：分配递增 `event_seq`，保留首次 `anchor_seq` 不变。
    ///
    /// # Errors
    ///
    /// - 当 `item_key` 为空字符串时返回 [`SequencerError::EmptyItemKey`]；
    /// - 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
    pub fn upsert_keyed_item(
        &mut self,
        item_key: &str,
    ) -> Result<TimelineEventStamp, SequencerError> {
        if item_key.is_empty() {
            return Err(SequencerError::EmptyItemKey);
        }
        let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
        if let Some(&existing_anchor) = self.anchor_by_key.get(item_key) {
            let stamp =
                TimelineEventStamp::try_in_place_update(self.generation, next_seq, existing_anchor)
                    .map_err(|_| SequencerError::CounterOverflow)?;
            self.last_event_seq = next_seq.get();
            Ok(stamp)
        } else {
            let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
                .map_err(|_| SequencerError::CounterOverflow)?;
            self.last_event_seq = next_seq.get();
            self.anchor_by_key.insert(item_key.into(), next_seq);
            Ok(stamp)
        }
    }

    /// 返回当前时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回当前定序器的连续水位快照。
    #[must_use]
    pub const fn current_watermark(&self) -> SnapshotWatermark {
        SnapshotWatermark::continuous(self.generation, self.last_event_seq)
    }
}
