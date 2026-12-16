//! 物理分置的结构化展示快照库（`transcript.db`）与安全 `Blob` 存储边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），统一存放在宿主节点本地应用数据目录
//! （排除操作系统云同步），承担首屏快照秒开（查看历史零进程开销）、专用单写线程有界时间窗批量合并落盘
//! （Write Coalescing）、会话级 `active_dirty_sessions` 脏表隔离、游标轮次分页与原子 `Blob` 存储。
//!
//! # 依赖方向
//!
//! 本 Crate 仅依赖 `auriga-protocol` 与 `auriga-platform`，严禁依赖 `auriga-control-plane` 或异步运行时；
//! 恢复依据由 `auriga-node` 适配注入 `auriga_control_plane::ports::snapshot::SnapshotRecoverySource`。

pub mod blob;
pub mod compaction;
mod connection;
pub mod error;
#[cfg(feature = "performance-probe")]
pub mod performance;
pub mod schema;
pub mod store;

pub use auriga_protocol::TimelineEventStamp;
pub use blob::{blob_file_path, is_reserved_internal_blob_id, validate_blob_id};
pub use compaction::{
    COLD_COMPACT_MARKER, COMPACT_PREVIEW_MAX_BYTES, DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES,
    DEFAULT_INLINE_MEDIA_MIN_BYTES, DEFAULT_INLINE_OFFLOAD_THRESHOLD_BYTES,
    DEFAULT_MAX_DECOMPRESS_BYTES, DEFAULT_MAX_ITEM_PERSIST_BYTES, DEFAULT_ZSTD_COMPRESSION_LEVEL,
    ExtractedBlobRef, HARD_MAX_DECOMPRESS_BYTES, MAX_PLAN_CHECKLIST_ITEM_ID_BYTES,
    MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES, MAX_PLAN_CHECKLIST_ITEMS, MAX_PLAN_CHECKLIST_PAYLOAD_BYTES,
    MAX_PLAN_CHECKLIST_TITLE_BYTES, MIN_COLD_COMPACT_MIN_INLINE_BYTES,
    MIN_INLINE_OFFLOAD_THRESHOLD_BYTES, MIN_ITEM_PERSIST_BYTES, OFFLOAD_PREVIEW_MARKER,
    TRUNCATION_MARKER, bound_plan_checklist_payload, build_cold_compacted_preview,
    build_compact_preview, compute_effective_decompress_limit, is_truncatable_kind,
    truncate_head_tail,
};
pub use error::TranscriptError;
pub use schema::CURRENT_TRANSCRIPT_SCHEMA_VERSION;
pub use store::{
    ColdCompactionReport, ColdCompactionRequest, DEFAULT_MAX_EPHEMERAL_BLOB_BYTES,
    IdleMaintenanceReport, LeaseScope, RevertSnapshotReport, StoredBlobMeta, StoredSubagentRecord,
    StoredTimelineItem, TranscriptDeltaEntry, TranscriptRecoverySnapshot, TranscriptStorageStats,
    TranscriptStore, TranscriptStoreConfig, TranscriptWatermark, TurnPage, WriteAcceptance,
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

    #[test]
    fn blob_file_path_validates_id_and_derives_two_level_shard() {
        let root = std::path::Path::new("blobs");
        let ok = blob_file_path(root, "ab1234567890cdef");
        assert!(matches!(ok, Ok(ref p) if *p == root.join("ab").join("ab1234567890cdef")));

        for bad in [
            "../secret1234567890",
            "ab1234567890cd.svg",
            "ab/1234567890cdef",
            "ab\\1234567890cdef",
            "too-short",
        ] {
            assert!(matches!(
                blob_file_path(root, bad),
                Err(TranscriptError::InvalidBlobId)
            ));
        }
    }
}
