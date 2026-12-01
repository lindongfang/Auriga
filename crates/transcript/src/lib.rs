//! 物理隔离的受管展示快照库（`transcript.db`）与轮次分页引擎边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），存放于操作系统标准缓存目录，
//! 仅承担首屏快照秒开、流式增量窗口批量合并落盘（Write Coalescing）、`session_subagents` 侧表维护、
//! 可证明轮次游标切片与大块 `Blob` 引用缓存；读写故障在模块内降级，不阻塞控制面安全裁决。
//!
//! # 统一事件编号与会话级崩溃缺口隔离
//!
//! 本模块**不独立生成事件序号或时间线代际**，原样持久化控制面 `SessionActor` 统一签发的 [`TimelineEventStamp`]
//! （不透明 `generation`、`event_seq`、`anchor_seq`）。为避免全库粗粒度脏标记在系统断电时误伤未激活的冷会话，
//! `transcript.db` 按活跃加载会话维护轻量 `active_dirty_sessions` 表，并记录每个会话的落盘水位与写入缺口标记。
//!
//! # 依赖方向
//!
//! 本 Crate 不依赖 `control-plane`，`control-plane` 也不依赖本 Crate：恢复依据由 `host` 适配为
//! `control_plane::snapshot::SnapshotRecoverySource` 注入，读取失败时降级为“快照不可用”，由控制面保守换代。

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
    fn default_retention_policy_and_page_size_preserve_invariants() {
        let policy = TranscriptRetentionPolicy::default();
        assert_eq!(policy.retention_days, 30);
        assert_eq!(policy.max_storage_bytes, 10_737_418_240);
        assert_eq!(DEFAULT_TURNS_PER_PAGE, 10);
        assert_ne!(
            TurnPageDirection::BackwardFromLatest,
            TurnPageDirection::ForwardFromFirst
        );
    }
}
