//! 物理分置的结构化展示快照库（`transcript.db`）与安全 `Blob` 存储边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），统一存放在宿主节点本地应用数据目录
//! （排除操作系统云同步），承担首屏快照秒开（查看历史零进程开销）、专用单写线程有界时间窗批量合并落盘
//! （Write Coalescing）、会话级 `active_dirty_sessions` 脏表隔离、游标轮次分页与原子 `Blob` 存储。
//!
//! # 依赖方向
//!
//! 本 Crate 仅依赖 `auriga-contract` 与 `auriga-platform`，严禁依赖 `auriga-control-plane` 或异步运行时；
//! 恢复依据由 `auriga-host` 适配注入 `auriga_control_plane::ports::snapshot::SnapshotRecoverySource`。

pub mod blob;
pub mod error;
pub mod schema;
pub mod store;

pub use auriga_contract::TimelineEventStamp;
pub use blob::validate_blob_id;
pub use error::TranscriptError;
pub use schema::CURRENT_TRANSCRIPT_SCHEMA_VERSION;
pub use store::{
    DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, StoredBlobMeta, StoredSubagentRecord, StoredTimelineItem,
    TranscriptDeltaEntry, TranscriptRecoverySnapshot, TranscriptStore, TranscriptStoreConfig,
    TranscriptWatermark, TurnPage, WriteAcceptance,
};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_turn_page_size_and_directions_preserve_invariants() {
        assert_eq!(DEFAULT_TURNS_PER_PAGE, 10);
        assert_ne!(
            TurnPageDirection::BackwardFromLatest,
            TurnPageDirection::ForwardFromFirst
        );
    }
}
