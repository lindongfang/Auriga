//! 专用单写线程展示快照库（`transcript.db`）、时间窗合并落盘与轮次游标分页。

mod claim;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod claim_probe;
#[cfg(test)]
mod claim_tests;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod lease_probe;
#[cfg(test)]
mod lease_tests;
use claim::ClaimClock;
#[cfg(any(test, feature = "test-support"))]
use claim_probe::Step;
mod display;
mod fulltext_budget;
mod gaps;
mod points;
pub mod view;
pub use gaps::{FailureStage, QueuedDelta, WriteFailure};
pub use points::Marker;
mod segments;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use auriga_platform::paths::exclude_from_cloud_backup;
use auriga_protocol::{
    ApprovalCardPayload, DeltaMergeMode, DiagnosticNoticePayload, ElicitationCardPayload,
    FileDiffPayload, PlanChecklistPayload, SubagentDelegationPayload, SubagentStatus,
    TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind, TurnUsagePayload,
    UserPromptStatus,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::TurnPageDirection;
use crate::blob::{
    blob_file_path, is_reserved_internal_blob_id, read_blob_slice, remove_blob_file,
    remove_stale_orphan_tmps, validate_blob_id, write_blob_atomic,
};
use crate::compaction::{
    COMPACT_PREVIEW_MAX_BYTES, DEFAULT_INLINE_MEDIA_MIN_BYTES,
    DEFAULT_INLINE_OFFLOAD_THRESHOLD_BYTES, DEFAULT_MAX_DECOMPRESS_BYTES,
    DEFAULT_MAX_ITEM_PERSIST_BYTES, DEFAULT_ZSTD_COMPRESSION_LEVEL, ExtractedBlobRef,
    ExtractedInlineMedia, HARD_MAX_DECOMPRESS_BYTES, MIN_COLD_COMPACT_MIN_INLINE_BYTES,
    MIN_INLINE_OFFLOAD_THRESHOLD_BYTES, MIN_ITEM_PERSIST_BYTES, TRUNCATION_MARKER,
    bound_plan_checklist_payload, build_cold_compacted_preview, build_compact_preview,
    compute_effective_decompress_limit, decompress_tz_blob_bounded, extract_inline_raster_media,
    is_truncatable_kind, sha256_hex, truncate_head_tail, truncate_tail_keeping_head,
};
use crate::error::TranscriptError;
use crate::schema::{check_newer_schema_read_only, initialize_schema, map_open_or_corrupt};

/// 存储实例的初始上限，运行时由 `TranscriptStoreConfig` 独立配置。
pub use auriga_protocol::sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;

/// 展示快照库运行配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TranscriptStoreConfig {
    /// 有界写入队列容量（默认 `1024`，过载立即零阻塞丢弃并标记 `has_write_gap`）。
    pub queue_capacity: usize,
    /// 后台批量合并刷新时间窗口（默认 `50 ms`）。
    pub flush_window: Duration,
    /// 单批次最多累积合并的条目数（默认 `64`）。
    pub max_batch_size: usize,
    /// 孤儿 `.tmp-*` 临时文件清理安全宽限时长（默认 `60 s`）。
    pub orphan_tmp_grace: Duration,
    /// 上行临时 `Blob` 单附件字节硬上限（默认 `16 MiB`）。
    pub max_ephemeral_blob_bytes: usize,
    /// 过程时间线条目单条目落盘字节硬上限（默认 `1 MiB`，下限 `4 KiB`）。
    pub max_item_persist_bytes: usize,
    /// 下行文本触发 Zstd 透明压缩外置的行内字节阈值（默认 `16 KiB`，下限 `512 B`）。
    pub inline_offload_threshold_bytes: usize,
    /// Zstd 外置压缩等级（默认 `3`，合法范围 `1..=19`）。
    pub zstd_compression_level: i32,
    /// 只读分页与过程条目还原的最大解压字节上限（默认 `8 MiB`，必须 `>= max_item_persist_bytes` 且 `<= 64 MiB`）。
    pub max_decompress_bytes: usize,
    /// 内联 Base64 光栅图像触发剥离落盘的最小解码字节阈值（默认 `4 KiB`）。
    pub inline_media_min_bytes: usize,
}

impl Default for TranscriptStoreConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 1024,
            flush_window: Duration::from_millis(50),
            max_batch_size: 64,
            orphan_tmp_grace: Duration::from_secs(60),
            max_ephemeral_blob_bytes: DEFAULT_MAX_EPHEMERAL_BLOB_BYTES,
            max_item_persist_bytes: DEFAULT_MAX_ITEM_PERSIST_BYTES,
            inline_offload_threshold_bytes: DEFAULT_INLINE_OFFLOAD_THRESHOLD_BYTES,
            zstd_compression_level: DEFAULT_ZSTD_COMPRESSION_LEVEL,
            max_decompress_bytes: DEFAULT_MAX_DECOMPRESS_BYTES,
            inline_media_min_bytes: DEFAULT_INLINE_MEDIA_MIN_BYTES,
        }
    }
}

impl TranscriptStoreConfig {
    /// 校验配置边界，阻断通过过小阈值或越界解压上限绕过防爆限制。
    pub(crate) fn validate(&self) -> Result<(), TranscriptError> {
        if self.max_item_persist_bytes < MIN_ITEM_PERSIST_BYTES {
            return Err(TranscriptError::InvalidArgument {
                context: "max_item_persist_bytes 不能低于 4096 字节下限",
            });
        }
        if self.inline_offload_threshold_bytes < MIN_INLINE_OFFLOAD_THRESHOLD_BYTES {
            return Err(TranscriptError::InvalidArgument {
                context: "inline_offload_threshold_bytes 不能低于 512 字节下限",
            });
        }
        if !(1..=19).contains(&self.zstd_compression_level) {
            return Err(TranscriptError::InvalidArgument {
                context: "zstd_compression_level 必须位于 1..=19 范围内",
            });
        }
        if self.max_decompress_bytes < self.max_item_persist_bytes
            || self.max_decompress_bytes > HARD_MAX_DECOMPRESS_BYTES
        {
            return Err(TranscriptError::InvalidArgument {
                context: "max_decompress_bytes 必须 >= max_item_persist_bytes 且 <= 64 MiB 安全上限",
            });
        }
        Ok(())
    }
}

/// 上游提交给展示快照库的单条时间线增量记录（原样携带控制面签发的定序戳）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TranscriptDeltaEntry {
    /// 所属根主会话标识。
    pub root_session_id: String,
    /// 由控制面 `SessionActor` 签发的统一事件定序戳。
    pub stamp: TimelineEventStamp,
    /// 合并语义（`Append` 顺序拼接；`Replace` 覆盖且粘滞）。
    pub merge_mode: DeltaMergeMode,
    /// 结构化增量载荷。
    pub delta: TimelineDelta,
}

/// 上游非阻塞投递增量事件时的受理结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteAcceptance {
    /// 已成功放入有界异步落盘队列。
    Queued,
    /// 队列饱和或后台不可用，为避免阻塞实时会话已丢弃本次落盘并标记会话 `has_write_gap = true`。
    DroppedWithWriteGap,
}

/// 单个会话在 `transcript.db` 中的持久化水位快照。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TranscriptWatermark {
    /// 最近落盘代际。
    pub generation: TimelineGeneration,
    /// 最近落盘事件序号。
    pub last_event_seq: u64,
    /// 当前代际内是否发生过队列丢弃或写盘失败导致的写入缺口。
    pub has_write_gap: bool,
    /// 当前代际根主会话下次恢复应续接的轮次起始索引（无根条目时为 `0`）。
    pub next_turn_index: u32,
}

/// 展示快照库恢复依据读取结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TranscriptRecoverySnapshot {
    /// 已落盘事件水位（从未落盘或代际令牌无效时为 `None`）。
    pub watermark: Option<TranscriptWatermark>,
    /// 该会话是否仍登记在 `active_dirty_sessions` 活跃脏表中。
    pub is_dirty: bool,
}

/// 存储在 `transcript.db` 中的结构化时间线条目。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredTimelineItem {
    /// Private-source length and independent media restriction, never inferred from preview length.
    pub original_body: Option<(u64, bool)>,
    pub display: Option<Box<auriga_protocol::DisplayFacts>>,
    /// 所属根主会话标识。
    pub root_session_id: String,
    /// 时间线代际令牌字符串。
    pub generation: TimelineGeneration,
    /// 首次位置锚点序号。
    pub anchor_seq: u64,
    /// 最新事件序号。
    pub event_seq: u64,
    /// 所属轮次索引。
    pub turn_index: u32,
    /// 稳定条目键。
    pub item_key: String,
    /// 原子条目类型。
    pub kind: TimelineItemKind,
    /// 当前记录保留的合并模式。
    pub merge_mode: DeltaMergeMode,
    /// 是否已完成定稿。
    pub is_complete: bool,
    /// 合并后的完整文本内容。
    pub text: String,
    /// 可选归属子 Agent 会话标识（根主会话条目为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 可选派生子 Agent 委派元数据载荷（仅 `SubagentDelegation` 条目携带）。
    pub delegation: Option<SubagentDelegationPayload>,
    /// 可选严格权限审批卡片载荷（当条目为 `ApprovalCard` 时保留并还原）。
    pub approval_card: Option<ApprovalCardPayload>,
    /// 可选结构化文件 Diff 载荷（仅 `FileDiff` 条目携带，大补丁保留前缀截断与 `df-*` 引用）。
    pub file_diff: Option<FileDiffPayload>,
    /// 可选 Token 与 Prompt Cache 遥测载荷（仅 `TurnUsage` 条目携带）。
    pub turn_usage: Option<TurnUsagePayload>,
    /// 可选用户提示词状态（常规已派发提示词为 `None`，取消排队项为 `CancelledQueued`）。
    pub prompt_status: Option<UserPromptStatus>,
    /// 可选单向只读任务规划清单载荷（仅 `PlanChecklist` 条目携带）。
    pub plan_checklist: Option<PlanChecklistPayload>,
    /// 可选多子题结构化提问卡载荷（通过 `payload_json` 零表结构迁移透传与还原）。
    pub elicitation_card: Option<ElicitationCardPayload>,
    /// 可选只读诊断提示卡载荷（通过 `payload_json` 零表结构迁移透传与还原）。
    pub diagnostic_notice: Option<DiagnosticNoticePayload>,
    /// 因超出单条目落盘硬上限被截断丢弃的累计字节数（未截断为 `0`）。
    pub truncated_bytes: u64,
    /// 若正文已透明压缩外置至 `tz-*`，记录对应内容寻址 `Blob` 标识。
    pub payload_blob_id: Option<String>,
    /// 已从正文提取剥离并去重落盘的 `cm-*` 内联光栅图像引用清单。
    pub extracted_blobs: Vec<ExtractedBlobRef>,
    /// 原始未压缩正文逻辑字节数（外置或冷态折叠前统计，未触发时为 `0`）。
    pub payload_raw_bytes: u64,
    /// L1 冷态折叠完成时间戳（Unix 毫秒；未折叠时为 `None`）。
    pub compacted_at_ms: Option<i64>,
    /// 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；旧库历史记录无时间戳时为 `None`）。
    pub created_at_ms: Option<i64>,
}

/// 展示历史回退裁剪事务提交后的结果报告。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevertSnapshotReport {
    /// 迁入新代际后保留的最大事件序号（若全部清空则为 `0`）。
    pub last_event_seq: u64,
    /// 保留代际中按 `turn_index` 升序排列的 `(turn_index, native_turn_id)` 轮次锚点清单。
    pub preserved_anchors: Vec<(u32, String)>,
}

/// 存储在 `transcript.db` `session_subagents` 侧表中的子 Agent 委派索引记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSubagentRecord {
    /// 所属根主会话标识。
    pub root_session_id: String,
    /// 时间线代际令牌。
    pub generation: TimelineGeneration,
    /// 本次委派唯一标识。
    pub delegation_id: String,
    /// 派生子会话标识。
    pub subagent_session_id: String,
    /// 直接父节点标识。
    pub parent_session_id: String,
    /// 父步骤时间线锚点序号。
    pub parent_anchor_seq: u64,
    /// 所属父轮次索引。
    pub parent_turn_index: u32,
    /// 可选父工具调用标识。
    pub parent_tool_call_id: Option<String>,
    /// 展示标题。
    pub title: String,
    /// 委派执行状态。
    pub status: SubagentStatus,
    /// 该子会话是否已落盘任何展示历史条目。
    pub has_history: bool,
}

/// 轮次分页查询结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnPage {
    /// 当前页内始终按时间正序排列的条目列表。
    pub items: Vec<StoredTimelineItem>,
    /// 下一页游标轮次索引（若已无更多页则为 `None`）。
    pub next_cursor_turn: Option<u32>,
}

/// 写入成功后的 `Blob` 元数据记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredBlobMeta {
    /// 合法 `Blob` 标识。
    pub blob_id: String,
    /// 关联的根会话标识（孤立临时附件可为 `None`）。
    pub root_session_id: Option<String>,
    /// 媒体类型。
    pub media_type: String,
    /// 字节长度。
    pub byte_len: u64,
    /// SHA-256 十六进制摘要。
    pub sha256_hex: String,
    /// 是否为带过期租约的临时附件。
    pub is_ephemeral: bool,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: Option<i64>,
    /// 暂存该附件的权威客户端标识（历史持久写入可为 `None`）。
    pub owner_client_id: Option<String>,
}

/// 空闲期有界微步物理空间自愈执行报告。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct IdleMaintenanceReport {
    /// 是否因存在活跃脏会话或内存待刷批次而跳过本次自愈。
    pub skipped: bool,
    /// 跳过原因（未跳过时为 `None`）。
    pub skip_reason: Option<&'static str>,
    /// 本次是否实际执行了受限步长 `PRAGMA incremental_vacuum`。
    pub vacuum_ran: bool,
    /// 维护前数据库空闲页计数。
    pub freelist_before: u64,
    /// 维护后数据库空闲页计数。
    pub freelist_after: u64,
    /// 是否成功完成 `PRAGMA wal_checkpoint(TRUNCATE)`。
    pub wal_checkpointed: bool,
    /// 尝试 WAL 截断时是否遇到并发读锁返回 `busy` 而退避。
    pub wal_busy: bool,
}

/// L1 冷态过程条目无损折叠请求参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColdCompactionRequest {
    /// 待执行整根会话范围冷态折叠的已归档根会话 ID 列表。
    pub archived_session_ids: Vec<String>,
    /// 可选已完结子代理截止时间戳（Unix 毫秒；`Some(cutoff)` 时匹配 `updated_at_ms <= cutoff` 的完结态子代理）。
    pub subagent_cutoff_ms: Option<i64>,
    /// 行内未外置过程条目触发折叠的最小字节门槛（内部钳制 `>= 256`）。
    pub min_inline_bytes: usize,
    /// 事务提交后允许执行的增量真空回收最大页数（`0` 表示跳过，`> 4096` 钳制至 `4096`）。
    pub max_vacuum_pages: u32,
    /// 本轮折叠记账时间戳（Unix 毫秒）。
    pub now_ms: i64,
}

/// L1 冷态过程条目折叠执行结果报告。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ColdCompactionReport {
    /// 本轮实际被冷态折叠的过程条目总数。
    pub compacted_items: u64,
    /// 本轮实际发生条目折叠的独立根会话数。
    pub compacted_sessions: u64,
    /// 本轮实际被折叠的独立子代理作用域数量。
    pub compacted_subagents: u64,
    /// 原始逻辑正文与折叠后紧凑预览字节差值累计释放量。
    pub freed_logical_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 物理字节总和。
    pub freed_blob_bytes: u64,
    /// 全局引用归零并从磁盘删除的 `tz-*` 文件个数。
    pub freed_blob_files: u64,
    /// 因仍处于 `active_dirty_sessions` 或写线程未提交批次而被完整跳过的根会话数。
    pub skipped_active_sessions: u64,
    /// 本轮通过有界 `PRAGMA incremental_vacuum` 实际回收的空闲页数。
    pub vacuum_reclaimed_pages: u32,
}

/// 展示快照库只读存储拆解账单统计结果。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TranscriptStorageStats {
    /// `transcript.db` 主数据库文件物理字节数。
    pub transcript_db_bytes: u64,
    /// `transcript.db-wal` 侧车文件物理字节数。
    pub transcript_wal_bytes: u64,
    /// SQLite 有效数据页总字节数（`(page_count - freelist_count) * page_size`）。
    pub transcript_used_bytes: u64,
    /// SQLite Freelist 空闲页总字节数（`freelist_count * page_size`）。
    pub transcript_freelist_bytes: u64,
    /// SQLite Freelist 空闲页数。
    pub transcript_freelist_pages: u64,
    /// SQLite 数据库总页数。
    pub transcript_page_count: u64,
    /// SQLite 单页字节大小。
    pub transcript_page_size: u64,
    /// 全部子代理时间线条目原始逻辑字节总和。
    pub subagent_events_bytes: u64,
    /// 子代理时间线条目占全库时间线逻辑体积万分比（`0..=10000`）。
    pub subagent_share_bps: u32,
    /// `blobs/` 四分类记录占用字节总和。
    pub blobs_total_bytes: u64,
    /// 持久上行附件占用字节数。
    pub blobs_attachments_bytes: u64,
    /// 已提取内联安全光栅图（`cm-*`）占用字节数。
    pub blobs_inline_media_bytes: u64,
    /// 外置 Zstd 压缩正文（`tz-*`）占用字节数。
    pub blobs_offloaded_text_bytes: u64,
    /// 尚未认领转正的临时附件占用字节数。
    pub blobs_ephemeral_bytes: u64,
    /// 传入已归档会话列表中仍存在未折叠重型过程条目的根会话数。
    pub eligible_archived_sessions: u64,
    /// 满足完结态与截止时间戳且仍存在未折叠重型过程条目的子代理作用域数。
    pub eligible_settled_subagents: u64,
    /// 全库已完成 L1 冷态折叠的条目总数。
    pub already_compacted_items: u64,
}

/// 按 `(root_session_id, generation)` 记录内存态不可逆 `has_write_gap`。
type GapMap = Arc<Mutex<HashMap<String, WriteFailure>>>;

/// 同一主体的一组临时租约，仅用于单次打开的展示库。主体和引用仍由库内记录校验。
#[derive(Clone)]
pub struct LeaseScope {
    end: Arc<OnceLock<()>>,
    inherits_untagged: bool,
    #[cfg(any(test, feature = "test-support"))]
    probe: Option<Arc<lease_probe::Probe>>,
}

impl LeaseScope {
    /// 同组操作共享同一个封存信号。只有接手旧租约的组可处理无标记的临时项。
    #[must_use]
    pub const fn new(end: Arc<OnceLock<()>>, inherits_untagged: bool) -> Self {
        Self {
            end,
            inherits_untagged,
            #[cfg(any(test, feature = "test-support"))]
            probe: None,
        }
    }

    fn permits(scope: Option<&Self>, tag: Option<&Arc<OnceLock<()>>>) -> bool {
        match tag {
            Some(end) => scope.is_some_and(|s| Arc::ptr_eq(&s.end, end)),
            None => scope.is_none_or(|s| s.inherits_untagged),
        }
    }
}

enum WriteCmd {
    RegisterMarker {
        marker: Marker,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    AppendDelta(Box<QueuedDelta>),
    MarkActive {
        root_session_id: String,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    FlushSessionClean {
        root_session_id: String,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    FlushPendingKeepDirty {
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    PutBlob {
        blob_id: String,
        root_session_id: Option<String>,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: Option<i64>,
        reply: mpsc::SyncSender<Result<StoredBlobMeta, TranscriptError>>,
    },
    StageEphemeralBlob {
        blob_id: String,
        owner_client_id: String,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: i64,
        scope: Option<LeaseScope>,
        reply: mpsc::SyncSender<Result<StoredBlobMeta, TranscriptError>>,
    },
    ClaimForSession {
        blob_ids: Vec<String>,
        root_session_id: String,
        owner_client_id: String,
        clock: ClaimClock,
        scope: Option<LeaseScope>,
        reply: mpsc::SyncSender<claim::Reply>,
    },
    ReleaseEphemeral {
        blob_id: String,
        owner_client_id: String,
        scope: Option<LeaseScope>,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    ReleaseOwnerLeases {
        owner_client_id: String,
        scope: Option<LeaseScope>,
        reply: mpsc::SyncSender<Result<usize, TranscriptError>>,
    },
    PurgeExpiredBlobs {
        now_ms: i64,
        reply: mpsc::SyncSender<Result<usize, TranscriptError>>,
    },
    DeleteSessionHard {
        root_session_id: String,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    PutSessionReadonlyBlob {
        blob_id: String,
        root_session_id: String,
        media_type: String,
        bytes: Vec<u8>,
        reply: mpsc::SyncSender<Result<StoredBlobMeta, TranscriptError>>,
    },
    RecordTurnAnchor {
        root_session_id: String,
        generation: TimelineGeneration,
        turn_index: u32,
        native_turn_id: String,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    RevertSessionTurns {
        root_session_id: String,
        new_generation: TimelineGeneration,
        before_turn_index: u32,
        reply: mpsc::SyncSender<Result<RevertSnapshotReport, TranscriptError>>,
    },
    IdleMaintenance {
        max_pages: u32,
        reply: mpsc::SyncSender<Result<IdleMaintenanceReport, TranscriptError>>,
    },
    CompactColdHistory {
        request: ColdCompactionRequest,
        reply: mpsc::SyncSender<Result<ColdCompactionReport, TranscriptError>>,
    },
    Shutdown {
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
}

/// 物理分置的本地 `transcript.db` 与 `blobs/` 展示快照存储句柄。
pub struct TranscriptStore {
    fulltext_bytes: Arc<fulltext_budget::Budget>,
    #[cfg(any(test, feature = "test-support"))]
    next_claim: Mutex<Option<Arc<claim_probe::Probe>>>,
    #[cfg(any(test, feature = "test-support"))]
    next_lease: Mutex<lease_probe::Pending>,
    close_state: Arc<AtomicU8>,
    wake: std::sync::OnceLock<Arc<dyn Fn() + Send + Sync>>,
    db_path: PathBuf,
    blobs_dir: PathBuf,
    orphan_tmp_grace: Duration,
    max_ephemeral_blob_bytes: usize,
    max_decompress_bytes: usize,
    tx: Mutex<Option<SyncSender<WriteCmd>>>,
    writer_handle: Mutex<Option<JoinHandle<()>>>,
    /// `root_session_id -> generation_token_with_write_gap`（同一代际内永不重置回 false）。
    gap_sessions: GapMap,
    /// 受控测试故障开关：下一次后台落盘批事务模拟写入失败并标记 `has_write_gap`。
    fail_next_write: Arc<AtomicBool>,
    /// 受控测试阻塞门闩：测试可阻塞后台写线程以确定性制造队列饱和场景。
    block_writer_flag: Arc<AtomicBool>,
}

impl TranscriptStore {
    /// 隔离测量期间两个写队列及未确认批次占用的原文额度。
    #[cfg(feature = "performance-probe")]
    #[must_use]
    pub fn in_flight_bytes_for_test(&self) -> usize {
        self.fulltext_bytes.usage()
    }

    /// 停机等待超时，撤销尚未提交的清脏资格。已进入提交时控制库仍不得确认。
    pub fn revoke_closes(&self) {
        self.close_state.store(2, Ordering::SeqCst);
    }
    #[must_use]
    pub fn closes_revoked(&self) -> bool {
        self.close_state.load(Ordering::SeqCst) == 2
    }
    #[must_use]
    pub fn unfinished(&self) -> Vec<(String, WriteFailure)> {
        self.gap_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(_, v)| v.accepted_failure)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// 检查本节点正式引用或调用方仍持有的有效租约，内部压缩对象始终拒绝。
    /// # Errors
    /// 展示库不可读时失败关闭。
    pub fn permits_sideband(
        &self,
        id: &str,
        owner: &str,
        now: i64,
    ) -> Result<bool, TranscriptError> {
        if validate_blob_id(id).is_err() || id.starts_with("tz-") || owner.is_empty() {
            return Ok(false);
        }
        let db = crate::connection::reader(&self.db_path)
            .map_err(|e| map_open_or_corrupt("读取旁路引用", e))?;
        let kind = if id.starts_with("cm-") {
            "inline_media"
        } else if id.starts_with("df-") {
            "diff"
        } else {
            "attachment"
        };
        db.query_row("SELECT EXISTS(SELECT 1 FROM blobs b WHERE blob_id=?1 AND compression='none' AND storage_kind=?2 AND
            ((is_ephemeral=0 AND EXISTS(SELECT 1 FROM session_blob_refs r WHERE r.blob_id=b.blob_id))
            OR (is_ephemeral=1 AND expires_at_ms>?3 AND (owner_client_id=?4 OR (?1 LIKE 'ws-%' AND owner_client_id='__auriga_workspace_readonly__')))))",
            params![id,kind,now,owner],|r|r.get(0)).map_err(|e|map_open_or_corrupt("核验旁路引用",e))
    }

    /// 打开或初始化位于指定路径的 `transcript.db` 与 `blobs/` 目录，并启动专用单写线程。
    ///
    /// # Errors
    ///
    /// 若已有库版本高于支持版本则返回 [`TranscriptError::IncompatibleNewerSchema`]（零改写），
    /// 若文件损坏、目录创建或 SQLite 初始化失败则返回对应 [`TranscriptError`]。
    pub fn open(
        db_path: impl AsRef<Path>,
        blobs_dir: impl AsRef<Path>,
        config: TranscriptStoreConfig,
    ) -> Result<Self, TranscriptError> {
        config.validate()?;
        let db_path = db_path.as_ref().to_path_buf();
        check_newer_schema_read_only(&db_path)?;
        let blobs_dir = blobs_dir.as_ref().to_path_buf();

        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| TranscriptError::io("创建 transcript 父目录", err))?;
        }
        std::fs::create_dir_all(&blobs_dir)
            .map_err(|err| TranscriptError::io("创建 blobs 目录", err))?;

        exclude_from_cloud_backup(&blobs_dir)?;
        exclude_from_cloud_backup(&db_path)?;

        let mut conn = crate::connection::writer(&db_path)
            .map_err(|err| map_open_or_corrupt("打开 transcript.db", err))?;
        initialize_schema(&mut conn)?;
        recover_publications(&mut conn, &blobs_dir)?;
        segments::upgrade(&mut conn, &blobs_dir, &config)?;
        retry_gc(&mut conn, &blobs_dir)?;

        let queue_cap = config.queue_capacity.max(1);
        let (tx, rx) = mpsc::sync_channel::<WriteCmd>(queue_cap);
        let gap_sessions: GapMap = Arc::new(Mutex::new(HashMap::new()));
        let fail_next_write = Arc::new(AtomicBool::new(false));
        let block_writer_flag = Arc::new(AtomicBool::new(false));

        let close_state = Arc::new(AtomicU8::new(0));
        let ctx = WriterLoopContext {
            close_state: close_state.clone(),
            lease_tags: HashMap::new(),
            conn,
            blobs_dir: blobs_dir.clone(),
            config,
            gap_sessions: Arc::clone(&gap_sessions),
            fail_next_write: Arc::clone(&fail_next_write),
            block_writer_flag: Arc::clone(&block_writer_flag),
        };
        let handle = std::thread::Builder::new()
            .name("auriga-transcript-writer".to_owned())
            .spawn(move || run_writer_loop(ctx, &rx))
            .map_err(|err| TranscriptError::io("启动 transcript 专用写线程", err))?;

        Ok(Self {
            close_state,
            db_path,
            blobs_dir,
            orphan_tmp_grace: config.orphan_tmp_grace,
            max_ephemeral_blob_bytes: config.max_ephemeral_blob_bytes,
            max_decompress_bytes: config.max_decompress_bytes,
            fulltext_bytes: Arc::new(fulltext_budget::Budget::new(
                fulltext_budget::DEFAULT_IN_FLIGHT_BYTES,
            )),
            tx: Mutex::new(Some(tx)),
            writer_handle: Mutex::new(Some(handle)),
            gap_sessions,
            wake: std::sync::OnceLock::new(),
            #[cfg(any(test, feature = "test-support"))]
            next_claim: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            next_lease: Mutex::default(),
            fail_next_write,
            block_writer_flag,
        })
    }

    /// 非阻塞提交单条时间线增量（队列满或后台断开时立即标记缺口并返回，绝不阻塞上游）。
    ///
    /// # Errors
    ///
    /// 仅当参数非法（如空会话标识）时返回错误；队列满或写通道失效一律通过 [`WriteAcceptance::DroppedWithWriteGap`] 降级返回。
    pub fn append_delta(
        &self,
        entry: TranscriptDeltaEntry,
    ) -> Result<WriteAcceptance, TranscriptError> {
        if entry.root_session_id.is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.try_submit(self.reserve_delta(entry))
    }

    /// 将凭据和增量一起送入写队列，提交事务前凭据始终在途。
    /// # Errors
    /// 内部锁失效或根标识无效。
    pub fn try_submit(&self, mut queued: QueuedDelta) -> Result<WriteAcceptance, TranscriptError> {
        if queued.entry.root_session_id.is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "缺少根标识",
            });
        }
        if !queued.receipt.ticket.belongs_to(&self.fulltext_bytes) {
            queued.receipt.fail(FailureStage::StoreRejected);
            return Ok(WriteAcceptance::DroppedWithWriteGap);
        }
        queued.receipt.change_stage(FailureStage::WriterExited);
        let guard = self.tx.lock().map_err(|_| TranscriptError::StoreClosed)?;
        let Some(sender) = guard.as_ref() else {
            queued.receipt.fail(FailureStage::StoreRejected);
            return Ok(WriteAcceptance::DroppedWithWriteGap);
        };
        match sender.try_send(WriteCmd::AppendDelta(Box::new(queued))) {
            Ok(()) => Ok(WriteAcceptance::Queued),
            Err(TrySendError::Full(mut cmd) | TrySendError::Disconnected(mut cmd)) => {
                if let WriteCmd::AppendDelta(item) = &mut cmd {
                    item.receipt.fail(FailureStage::StoreRejected);
                }
                Ok(WriteAcceptance::DroppedWithWriteGap)
            }
        }
    }

    /// 将指定根会话登记至 `active_dirty_sessions` 活跃脏表。
    ///
    /// # Errors
    ///
    /// 写线程已关闭或 SQLite 写入失败时返回 [`TranscriptError`]。
    pub fn mark_session_active(&self, root_session_id: &str) -> Result<(), TranscriptError> {
        if root_session_id.is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::MarkActive {
            root_session_id: root_session_id.to_owned(),
            reply,
        })
    }

    /// 排空目标会话待写缓冲、同步落盘缺失标记并将该会话从 `active_dirty_sessions` 中清除。
    ///
    /// # Errors
    ///
    /// 写线程已关闭或落盘事务失败时返回 [`TranscriptError`]。
    pub fn flush_session_clean(&self, root_session_id: &str) -> Result<(), TranscriptError> {
        if root_session_id.is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::FlushSessionClean {
            root_session_id: root_session_id.to_owned(),
            reply,
        })
    }

    /// 只读核验指定 `blob_id` 是否已归属目标 `root_session_id` 且为未压缩、非临时 `attachment`。
    ///
    /// 用于阻断跨会话越权读取、临时未转正 `Blob` 以及内部媒体/压缩外置帧（`cm-*`/`tz-*`）。
    ///
    /// # Errors
    ///
    /// 若 `transcript.db` 缺失或只读查询失败则返回 [`TranscriptError`]。
    pub fn is_claimed_session_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, TranscriptError> {
        if root_session_id.trim().is_empty()
            || is_reserved_internal_blob_id(blob_id)
            || validate_blob_id(blob_id).is_err()
        {
            return Ok(false);
        }
        if !self.db_path.exists() {
            return Err(TranscriptError::CorruptDatabase {
                reason: "transcript.db 文件不存在".to_owned(),
            });
        }
        let conn = crate::connection::reader(&self.db_path)
            .map_err(|err| map_open_or_corrupt("只读打开附件归属核验", err))?;
        let _ = conn.busy_timeout(Duration::from_millis(200));
        let found: bool = conn
            .query_row(
                "SELECT 1
                 FROM session_blob_refs r
                 INNER JOIN blobs b ON b.blob_id = r.blob_id
                 WHERE r.root_session_id = ?1
                   AND r.blob_id = ?2
                   AND b.storage_kind = 'attachment'
                   AND b.is_ephemeral = 0
                   AND b.compression = 'none'
                 LIMIT 1",
                params![root_session_id, blob_id],
                |_row| Ok(true),
            )
            .optional()
            .map_err(|err| map_open_or_corrupt("查询附件会话归属", err))?
            .unwrap_or(false);
        Ok(found)
    }

    /// 排空写线程待写批量缓冲并同步落盘，但**保留 `active_dirty_sessions` 活跃脏标记不变**。
    ///
    /// 供运行中 `StreamLagged` 降级后立即只读查询 `SessionHistoryPage` 前对齐队列，绝不破坏崩溃恢复语义。
    ///
    /// # Errors
    ///
    /// `root_session_id` 为空或写线程已关闭时返回 [`TranscriptError`]。
    pub fn flush_pending_keep_dirty(&self, root_session_id: &str) -> Result<(), TranscriptError> {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::FlushPendingKeepDirty { reply })
    }

    /// 记录并持久化指定代际下逻辑轮次到原生回合 `native_turn_id` 的锚点映射。
    ///
    /// # Errors
    ///
    /// 参数为空或写入 `session_turn_anchors` 失败时返回 [`TranscriptError`]。
    pub fn record_turn_anchor(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
        turn_index: u32,
        native_turn_id: &str,
    ) -> Result<(), TranscriptError> {
        if root_session_id.trim().is_empty() || native_turn_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 与 native_turn_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::RecordTurnAnchor {
            root_session_id: root_session_id.to_owned(),
            generation,
            turn_index,
            native_turn_id: native_turn_id.to_owned(),
            reply,
        })
    }

    /// 只读查询目标会话指定时间线代际下已持久化的 `(turn_index, native_turn_id)` 锚点列表。
    ///
    /// # Errors
    ///
    /// 参数非法或数据库只读查询失败时返回 [`TranscriptError`]。
    pub fn list_turn_anchors(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
    ) -> Result<Vec<(u32, String)>, TranscriptError> {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        if !self.db_path.exists() {
            return Ok(Vec::new());
        }
        let conn = crate::connection::reader(&self.db_path)
            .map_err(|err| map_open_or_corrupt("只读打开轮次锚点查询", err))?;
        let _ = conn.busy_timeout(Duration::from_millis(200));
        let gen_token = generation.encode_token();
        let mut stmt = conn
            .prepare(
                "SELECT turn_index, native_turn_id
                 FROM session_turn_anchors
                 WHERE root_session_id = ?1 AND generation = ?2
                 ORDER BY turn_index ASC",
            )
            .map_err(|err| map_open_or_corrupt("准备轮次锚点查询", err))?;
        let rows = stmt
            .query_map(params![root_session_id, gen_token], |r| {
                let idx_i64: i64 = r.get(0)?;
                let native_id: String = r.get(1)?;
                Ok((u32::try_from(idx_i64).unwrap_or(0), native_id))
            })
            .map_err(|err| map_open_or_corrupt("执行轮次锚点查询", err))?;
        let mut anchors = Vec::new();
        for row_res in rows {
            anchors.push(row_res.map_err(|err| map_open_or_corrupt("读取轮次锚点行", err))?);
        }
        Ok(anchors)
    }

    /// 写入并绑定会话只读受管 Diff Blob（内容寻址 `df-*` 共享落盘 + 会话级引用登记）。
    ///
    /// # Errors
    ///
    /// `blob_id` 非合法 `df-*` 标识、参数非法或发生临时租约冲突时返回 [`TranscriptError`]。
    pub fn put_session_readonly_blob(
        &self,
        blob_id: &str,
        root_session_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StoredBlobMeta, TranscriptError> {
        validate_blob_id(blob_id)?;
        if !blob_id.starts_with("df-") {
            return Err(TranscriptError::InvalidBlobId);
        }
        if root_session_id.trim().is_empty() || media_type.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 与 media_type 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::PutSessionReadonlyBlob {
            blob_id: blob_id.to_owned(),
            root_session_id: root_session_id.to_owned(),
            media_type: media_type.to_owned(),
            bytes: bytes.to_vec(),
            reply,
        })
    }

    /// 单事务裁剪历史至 `< before_turn_index` 并迁移至新时间线代际 `new_generation`，同时回收孤儿 Blob。
    ///
    /// # Errors
    ///
    /// `root_session_id` 为空、写线程关闭或单事务落盘失败时返回 [`TranscriptError`]。
    pub fn revert_session_turns(
        &self,
        root_session_id: &str,
        new_generation: TimelineGeneration,
        before_turn_index: u32,
    ) -> Result<RevertSnapshotReport, TranscriptError> {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::RevertSessionTurns {
            root_session_id: root_session_id.to_owned(),
            new_generation,
            before_turn_index,
            reply,
        })
    }

    /// 只读查询目标会话的恢复依据（合并库内持久化与内存实时缺口状态，绝不拉起外部进程）。
    ///
    /// # Errors
    ///
    /// 若数据库文件缺失、损坏或查询失败则返回 [`TranscriptError`]。
    pub fn recovery_snapshot(
        &self,
        root_session_id: &str,
    ) -> Result<TranscriptRecoverySnapshot, TranscriptError> {
        if !self.db_path.exists() {
            return Err(TranscriptError::CorruptDatabase {
                reason: "transcript.db 文件不存在".to_owned(),
            });
        }
        let conn = crate::connection::reader(&self.db_path)
            .map_err(|err| map_open_or_corrupt("只读打开恢复查询", err))?;
        let _ = conn.busy_timeout(Duration::from_millis(200));

        let is_dirty: bool = conn
            .query_row(
                "SELECT 1 FROM active_dirty_sessions WHERE root_session_id = ?1 LIMIT 1",
                params![root_session_id],
                |_row| Ok(true),
            )
            .optional()
            .map_err(|err| map_open_or_corrupt("查询 active_dirty_sessions", err))?
            .unwrap_or(false);

        let row_opt: Option<(String, i64, i64)> = conn
            .query_row(
                "SELECT generation, last_event_seq, has_write_gap
                 FROM transcript_sessions
                 WHERE root_session_id = ?1",
                params![root_session_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|err| map_open_or_corrupt("查询 transcript_sessions", err))?;

        let mem_gap_gen = self.write_failure(root_session_id).map(|v| v.generation);

        let watermark = match row_opt {
            Some((gen_str, seq_i64, db_gap_i64)) => {
                let Some(gen_val) = TimelineGeneration::decode_token(&gen_str) else {
                    return Ok(TranscriptRecoverySnapshot {
                        watermark: None,
                        is_dirty: true,
                    });
                };
                let seq = u64::try_from(seq_i64).unwrap_or(0);
                let mem_gap = mem_gap_gen.as_deref() == Some(gen_str.as_str());
                let next_turn_i64: i64 = conn
                    .query_row(
                        "SELECT COALESCE(MAX(turn_index) + 1, 0)
                         FROM transcript_events
                         WHERE root_session_id = ?1
                           AND generation = ?2
                           AND subagent_session_id = ''",
                        params![root_session_id, &gen_str],
                        |r| r.get(0),
                    )
                    .map_err(|err| map_open_or_corrupt("查询根会话下一轮次索引", err))?;
                let next_turn_index = u32::try_from(next_turn_i64).unwrap_or(u32::MAX);
                Some(TranscriptWatermark {
                    generation: gen_val,
                    last_event_seq: seq,
                    has_write_gap: db_gap_i64 != 0 || mem_gap,
                    next_turn_index,
                })
            }
            None => mem_gap_gen
                .as_deref()
                .and_then(TimelineGeneration::decode_token)
                .map(|gen_val| TranscriptWatermark {
                    generation: gen_val,
                    last_event_seq: 0,
                    has_write_gap: true,
                    next_turn_index: 0,
                }),
        };

        Ok(TranscriptRecoverySnapshot {
            watermark,
            is_dirty,
        })
    }

    /// 按轮次分页只读检索根主会话展示时间线条目（页内始终保持从早到晚顺序，零进程拉起）。
    ///
    /// # Errors
    ///
    /// 参数非法或数据库读取失败时返回 [`TranscriptError`]。
    pub fn query_turns_page(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
        direction: TurnPageDirection,
        cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<TurnPage, TranscriptError> {
        self.query_turns_page_scoped(
            root_session_id,
            generation,
            None,
            direction,
            cursor_turn,
            turns_per_page,
        )
    }

    /// 按作用域（根主会话或指定子 Agent 会话）只读轮次分页检索时间线条目（页内正序，零进程拉起）。
    ///
    /// # Errors
    ///
    /// 传入 `Some("")`/纯空白 `subagent_session_id`、参数非法或数据库读取失败时返回 [`TranscriptError`]。
    pub fn query_turns_page_scoped(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
        subagent_session_id: Option<&str>,
        direction: TurnPageDirection,
        cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<TurnPage, TranscriptError> {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        let scope_id = match subagent_session_id {
            Some(s) if s.trim().is_empty() => {
                return Err(TranscriptError::InvalidArgument {
                    context: "subagent_session_id 不得为空白字符串",
                });
            }
            Some(s) => s,
            None => "",
        };

        let limit_turns = i64::from(turns_per_page.max(1));
        let conn = crate::connection::reader(&self.db_path)
            .map_err(|err| map_open_or_corrupt("只读打开分页查询", err))?;
        let gen_token = generation.encode_token();

        let mut selected_turns = select_page_turns(
            &conn,
            root_session_id,
            &gen_token,
            scope_id,
            direction,
            cursor_turn,
            limit_turns,
        )?;

        let limit_usize = usize::try_from(limit_turns).unwrap_or(10);
        let next_cursor_turn = if selected_turns.len() > limit_usize {
            let next = selected_turns[limit_usize];
            selected_turns.truncate(limit_usize);
            Some(next)
        } else {
            None
        };

        if selected_turns.is_empty() {
            return Ok(TurnPage {
                items: Vec::new(),
                next_cursor_turn: None,
            });
        }
        selected_turns.sort_unstable();
        let items = load_turn_items(
            &conn,
            &self.blobs_dir,
            self.max_decompress_bytes,
            root_session_id,
            generation,
            &gen_token,
            scope_id,
            &selected_turns,
        )?;
        Ok(TurnPage {
            items,
            next_cursor_turn,
        })
    }

    /// 按直接父节点只读查询 `session_subagents` 侧表索引（零进程拉起）。
    ///
    /// 当 `parent_session_id` 为 `None` 时默认按根会话 `root_session_id` 查询直接子委派；
    /// 传入具体 `subagent_session_id` 可按直接父节点检索多层嵌套子委派。
    ///
    /// # Errors
    ///
    /// `root_session_id` 为空、传入 `Some("")`/纯空白 `parent_session_id` 或数据库读取失败时返回 [`TranscriptError`]。
    pub fn list_subagents(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
        parent_session_id: Option<&str>,
    ) -> Result<Vec<StoredSubagentRecord>, TranscriptError> {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        let parent_id = match parent_session_id {
            Some(p) if p.trim().is_empty() => {
                return Err(TranscriptError::InvalidArgument {
                    context: "parent_session_id 不得为空白字符串",
                });
            }
            Some(p) => p,
            None => root_session_id,
        };
        let conn = crate::connection::reader(&self.db_path)
            .map_err(|err| map_open_or_corrupt("只读打开子会话侧表查询", err))?;
        let gen_token = generation.encode_token();

        let mut stmt = conn
            .prepare(
                "SELECT s.delegation_id, s.subagent_session_id, s.parent_session_id,
                        s.parent_anchor_seq, s.parent_turn_index, s.parent_tool_call_id,
                        s.title, s.status,
                        EXISTS(
                          SELECT 1 FROM transcript_events te
                          WHERE te.root_session_id = s.root_session_id
                            AND te.generation = s.generation
                            AND te.subagent_session_id = s.subagent_session_id
                        ) AS has_history
                 FROM session_subagents s
                 WHERE s.root_session_id = ?1
                   AND s.generation = ?2
                   AND s.parent_session_id = ?3
                 ORDER BY s.parent_anchor_seq ASC, s.delegation_id ASC",
            )
            .map_err(|err| map_open_or_corrupt("准备 session_subagents 查询", err))?;
        let rows = stmt
            .query_map(params![root_session_id, &gen_token, parent_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, u32>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            })
            .map_err(|err| map_open_or_corrupt("执行 session_subagents 查询", err))?;

        let mut out = Vec::new();
        for row_res in rows {
            let (
                delegation_id,
                subagent_session_id,
                parent_session_id,
                parent_anchor_i64,
                parent_turn_index,
                parent_tool_call_id,
                title,
                status_str,
                has_hist_i64,
            ) = row_res.map_err(|err| map_open_or_corrupt("读取 session_subagents 行", err))?;
            let status: SubagentStatus = serde_json::from_str(&format!("\"{status_str}\""))
                .unwrap_or(SubagentStatus::Unknown);
            out.push(StoredSubagentRecord {
                root_session_id: root_session_id.to_owned(),
                generation,
                delegation_id,
                subagent_session_id,
                parent_session_id,
                parent_anchor_seq: u64::try_from(parent_anchor_i64).unwrap_or(0),
                parent_turn_index,
                parent_tool_call_id,
                title,
                status,
                has_history: has_hist_i64 != 0,
            });
        }
        Ok(out)
    }

    /// 原子写入 `Blob` 并同事务登记元信息。
    ///
    /// # Errors
    ///
    /// 当 `blob_id` 包含非法或路径穿越字符、磁盘写盘或数据库事务失败时返回 [`TranscriptError`]。
    pub fn put_blob(
        &self,
        blob_id: &str,
        root_session_id: Option<&str>,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: Option<i64>,
    ) -> Result<StoredBlobMeta, TranscriptError> {
        validate_blob_id(blob_id)?;
        if is_reserved_internal_blob_id(blob_id) {
            return Err(TranscriptError::InvalidBlobId);
        }
        let blob_id = blob_id.to_owned();
        let root_session_id = root_session_id.map(str::to_owned);
        let media_type = media_type.to_owned();
        let bytes = bytes.to_vec();
        self.send_sync_cmd(|reply| WriteCmd::PutBlob {
            blob_id,
            root_session_id,
            media_type,
            bytes,
            expires_at_ms,
            reply,
        })
    }

    /// 校验 `blob_id` 并按偏移与上限只读读取 `Blob` 数据切片。
    ///
    /// # Errors
    ///
    /// `blob_id` 非法时立即返回 [`TranscriptError::InvalidBlobId`]，文件不存在返回 [`TranscriptError::BlobNotFound`]。
    pub fn read_blob_range(
        &self,
        blob_id: &str,
        offset: u64,
        max_len: usize,
    ) -> Result<Vec<u8>, TranscriptError> {
        read_blob_slice(&self.blobs_dir, blob_id, offset, max_len)
    }

    /// 原子暂存上行临时 `Blob`（落盘前执行标识格式、字节硬上限与防覆写冲突拦截）。
    ///
    /// # Errors
    ///
    /// - `blob_id` 非法时返回 [`TranscriptError::InvalidBlobId`]；
    /// - 归属或媒体类型为空时返回 [`TranscriptError::InvalidArgument`]；
    /// - 字节长度超出单附件硬上限时立即返回 [`TranscriptError::PayloadTooLarge`]；
    /// - 目标 `blob_id` 已存在（含他人临时暂存或已转正持久态）时返回 [`TranscriptError::BlobConflict`]。
    pub fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
    ) -> Result<StoredBlobMeta, TranscriptError> {
        self.stage_ephemeral_blob_scoped(
            blob_id,
            owner_client_id,
            media_type,
            bytes,
            expires_at_ms,
            None,
        )
    }

    /// 按上传开始时的租约组暂存，在写线程发布文件前复核封存信号。
    ///
    /// # Errors
    ///
    /// 组已封存返回 [`TranscriptError::BlobLeaseError`]，其余错误同 [`Self::stage_ephemeral_blob`]。
    pub fn stage_ephemeral_blob_scoped(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
        scope: Option<LeaseScope>,
    ) -> Result<StoredBlobMeta, TranscriptError> {
        validate_blob_id(blob_id)?;
        if is_reserved_internal_blob_id(blob_id) {
            return Err(TranscriptError::InvalidBlobId);
        }
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        if media_type.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "media_type 不能为空",
            });
        }
        if bytes.len() > self.max_ephemeral_blob_bytes {
            return Err(TranscriptError::PayloadTooLarge {
                byte_len: bytes.len(),
                limit_bytes: self.max_ephemeral_blob_bytes,
            });
        }
        let blob_id = blob_id.to_owned();
        let owner_client_id = owner_client_id.to_owned();
        let media_type = media_type.to_owned();
        let bytes = bytes.to_vec();
        self.send_sync_cmd(|reply| WriteCmd::StageEphemeralBlob {
            blob_id,
            owner_client_id,
            media_type,
            bytes,
            expires_at_ms,
            scope,
            reply,
        })
    }

    /// 在单写线程原子事务内校验并认领一组临时 `Blob` 转正为目标根会话持久附件。
    ///
    /// 任一附件不存在、非临时态、归属不匹配、已过期或磁盘缺失，均整批回滚拒绝。
    ///
    /// # Errors
    ///
    /// - `root_session_id` / `owner_client_id` 为空或 `blob_id` 非法时返回参数或标识错误；
    /// - 任一附件不存在、已转正、归属他人或已过期时整批回滚并返回 [`TranscriptError::BlobNotFound`] / [`TranscriptError::BlobLeaseError`]。
    pub fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
    ) -> Result<Vec<StoredBlobMeta>, TranscriptError> {
        self.claim_for_session_scoped(blob_ids, root_session_id, owner_client_id, now_ms, None)
    }

    /// 按发起组和指定时刻整批认领临时附件。
    ///
    /// # Errors
    ///
    /// 组不匹配时整批拒绝，其余错误同 [`Self::claim_for_session`]。
    pub fn claim_for_session_scoped(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
        scope: Option<LeaseScope>,
    ) -> Result<Vec<StoredBlobMeta>, TranscriptError> {
        // 显式时间入口没有等待方撤销，写线程必定返回整批结果或错误。
        self.submit_claim(
            blob_ids,
            root_session_id,
            owner_client_id,
            &ClaimClock::Supplied(now_ms),
            scope,
        )?
        .ok_or(TranscriptError::StoreClosed)
    }

    /// 显式释放归属于指定客户端的未转正临时 `Blob`（不存在或已释放保持幂等；越权或已转正拒绝）。
    ///
    /// # Errors
    ///
    /// - `blob_id` 非法或 `owner_client_id` 为空时返回对应参数/标识错误；
    /// - 目标已转正或归属其他客户端时返回 [`TranscriptError::BlobLeaseError`]。
    pub fn release_ephemeral(
        &self,
        blob_id: &str,
        owner_client_id: &str,
    ) -> Result<(), TranscriptError> {
        self.release_ephemeral_scoped(blob_id, owner_client_id, None)
    }

    /// 仅释放属于发起组的临时附件。不存在时保持幂等。
    ///
    /// # Errors
    ///
    /// 组不匹配时拒绝释放，其余错误同 [`Self::release_ephemeral`]。
    pub fn release_ephemeral_scoped(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        scope: Option<LeaseScope>,
    ) -> Result<(), TranscriptError> {
        validate_blob_id(blob_id)?;
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        let blob_id = blob_id.to_owned();
        let owner_client_id = owner_client_id.to_owned();
        self.send_sync_cmd(|reply| WriteCmd::ReleaseEphemeral {
            blob_id,
            owner_client_id,
            scope,
            reply,
        })
    }

    /// 清理指定客户端无组标记的未转正临时 `Blob`。
    ///
    /// # Errors
    ///
    /// `owner_client_id` 为空或事务失败时返回 [`TranscriptError`]。未成功删除的文件不计入返回数。
    pub fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, TranscriptError> {
        self.release_owner_leases_scoped(owner_client_id, None)
    }

    /// 清理最后断开时交出的那一组临时附件。
    ///
    /// # Errors
    ///
    /// 参数或事务错误同 [`Self::release_owner_leases`]，物理删除失败的对象留待重试。
    pub fn release_owner_leases_scoped(
        &self,
        owner_client_id: &str,
        scope: Option<LeaseScope>,
    ) -> Result<usize, TranscriptError> {
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        let owner_client_id = owner_client_id.to_owned();
        self.send_sync_cmd(|reply| WriteCmd::ReleaseOwnerLeases {
            owner_client_id,
            scope,
            reply,
        })
    }

    /// 清理已过期的临时租约 `Blob` 及超时孤儿 `.tmp-*` 临时文件。
    ///
    /// # Errors
    ///
    /// 数据库或文件系统清理异常时返回 [`TranscriptError`]。
    pub fn purge_expired_ephemeral_blobs(&self, now_ms: i64) -> Result<usize, TranscriptError> {
        self.send_sync_cmd(|reply| WriteCmd::PurgeExpiredBlobs { now_ms, reply })
    }

    /// 彻底硬删除指定会话的全部时间线记录、脏状态与关联磁盘 `Blob`，并触发 `PRAGMA incremental_vacuum` 回收空闲页。
    ///
    /// # Errors
    ///
    /// 会话标识为空或数据库/文件删除失败时返回 [`TranscriptError`]。
    pub fn delete_session_hard(&self, root_session_id: &str) -> Result<(), TranscriptError> {
        if root_session_id.is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        self.send_sync_cmd(|reply| WriteCmd::DeleteSessionHard {
            root_session_id: root_session_id.to_owned(),
            reply,
        })
    }

    /// 在空闲期通过专用单写线程执行有界微步物理空间自愈（`incremental_vacuum` + `wal_checkpoint(TRUNCATE)`）。
    ///
    /// 若存在内存待刷批次或 `active_dirty_sessions` 非空则立即跳过；遇并发只读锁安全退避不报错。
    ///
    /// # Errors
    ///
    /// 写线程已关闭或底层 SQLite 查询异常时返回 [`TranscriptError`]。
    pub fn run_idle_maintenance(
        &self,
        max_pages: u32,
    ) -> Result<IdleMaintenanceReport, TranscriptError> {
        let clamped_pages = max_pages.clamp(1, 4096);
        self.send_sync_cmd(|reply| WriteCmd::IdleMaintenance {
            max_pages: clamped_pages,
            reply,
        })
    }

    /// 经专用单写线程对已归档会话与超期已完结子代理执行幂等、原子的 L1 冷态过程条目折叠。
    ///
    /// 绝对豁免 L0 核心对话、`session_subagents` 元数据与全部 `cm-*` / 上行附件；
    /// 处于 `active_dirty_sessions` 或写线程未提交批次的目标根会话将被完整跳过并计入 `skipped_active_sessions`。
    ///
    /// # Errors
    ///
    /// 写线程已关闭或数据库/文件系统维护异常时返回 [`TranscriptError`]。
    pub fn compact_cold_history(
        &self,
        request: ColdCompactionRequest,
    ) -> Result<ColdCompactionReport, TranscriptError> {
        self.send_sync_cmd(|reply| WriteCmd::CompactColdHistory { request, reply })
    }

    /// 只读查询当前展示快照库的存储拆解账单统计（无任何写入或建库副作用）。
    ///
    /// # Errors
    ///
    /// 数据库版本高于支持版本、库损坏或只读查询失败时返回 [`TranscriptError`]。
    pub fn storage_stats(
        &self,
        archived_session_ids: &[String],
        subagent_cutoff_ms: Option<i64>,
        min_inline_bytes: usize,
    ) -> Result<TranscriptStorageStats, TranscriptError> {
        query_storage_stats_at(
            &self.db_path,
            archived_session_ids,
            subagent_cutoff_ms,
            min_inline_bytes,
        )
    }

    /// 静态纯只读查询指定数据目录（或 `transcript.db` 文件路径）的存储拆解账单。
    ///
    /// 若目标库尚不存在则直接返回全零 [`TranscriptStorageStats`]，严禁新建 `transcript.db` 或 `-wal`/`-shm` 侧车文件；
    /// 若库版本高于支持版本则返回 [`TranscriptError::IncompatibleNewerSchema`] 且保持字节级只读。
    ///
    /// # Errors
    ///
    /// 数据库版本高于支持版本、库损坏或只读查询失败时返回 [`TranscriptError`]。
    pub fn query_storage_stats_readonly(
        db_dir_or_path: impl AsRef<Path>,
        archived_session_ids: &[String],
        subagent_cutoff_ms: Option<i64>,
        min_inline_bytes: usize,
    ) -> Result<TranscriptStorageStats, TranscriptError> {
        let db_path = resolve_readonly_db_path(db_dir_or_path.as_ref());
        query_storage_stats_at(
            &db_path,
            archived_session_ids,
            subagent_cutoff_ms,
            min_inline_bytes,
        )
    }

    /// 有序排空全部队列并等待专用单写线程退出。
    ///
    /// # Errors
    ///
    /// 排空落盘异常时返回 [`TranscriptError`]。
    pub fn shutdown(&self) -> Result<(), TranscriptError> {
        let sender = {
            let mut guard = self.tx.lock().map_err(|_| TranscriptError::StoreClosed)?;
            guard.take()
        };
        if let Some(tx) = sender {
            let (reply_tx, reply_rx) = mpsc::sync_channel(1);
            let _ = tx.send(WriteCmd::Shutdown { reply: reply_tx });
            drop(tx);
            let res = reply_rx.recv().unwrap_or(Err(TranscriptError::StoreClosed));
            if let Ok(mut h_guard) = self.writer_handle.lock()
                && let Some(handle) = h_guard.take()
            {
                let _ = handle.join();
            }
            return res;
        }
        Ok(())
    }

    /// 返回关联的 `blobs/` 根目录。
    #[must_use]
    pub fn blobs_dir(&self) -> &Path {
        &self.blobs_dir
    }

    /// 返回关联的 `transcript.db` 文件路径。
    #[must_use]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// 返回配置的孤儿临时文件宽限时长。
    #[must_use]
    pub const fn orphan_tmp_grace(&self) -> Duration {
        self.orphan_tmp_grace
    }

    /// 返回配置的上行临时 `Blob` 单附件字节硬上限。
    #[must_use]
    pub const fn max_ephemeral_blob_bytes(&self) -> usize {
        self.max_ephemeral_blob_bytes
    }

    /// 仅用于测试验证：令下一次后台批事务写入模拟失败以核验零阻塞与 `has_write_gap` 降级。
    #[doc(hidden)]
    pub fn inject_fail_next_write_for_test(&self) {
        self.fail_next_write.store(true, Ordering::SeqCst);
    }

    /// 仅用于测试验证：暂停/恢复后台写线程以确定性制造有界队列满场景。
    #[doc(hidden)]
    pub fn set_block_writer_for_test(&self, block: bool) {
        self.block_writer_flag.store(block, Ordering::SeqCst);
    }

    fn send_sync_cmd<T>(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<T, TranscriptError>>) -> WriteCmd,
    ) -> Result<T, TranscriptError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let sender = {
            let guard = self.tx.lock().map_err(|_| TranscriptError::StoreClosed)?;
            guard.clone().ok_or(TranscriptError::StoreClosed)?
        };
        let cmd = build(reply_tx);
        #[cfg(any(test, feature = "test-support"))]
        let (cmd, queued) = self.observe_lease_write(cmd);
        sender.send(cmd).map_err(|_| TranscriptError::StoreClosed)?;
        #[cfg(any(test, feature = "test-support"))]
        if let Some(signal) = queued {
            let _ = signal.send(());
        }
        reply_rx.recv().map_err(|_| TranscriptError::StoreClosed)?
    }
}

impl Drop for TranscriptStore {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn select_page_turns(
    conn: &Connection,
    root_session_id: &str,
    gen_token: &str,
    scope_subagent_id: &str,
    direction: TurnPageDirection,
    cursor_turn: Option<u32>,
    limit_turns: i64,
) -> Result<Vec<u32>, TranscriptError> {
    match direction {
        TurnPageDirection::ForwardFromFirst => {
            let start_turn = i64::from(cursor_turn.unwrap_or(0));
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT turn_index FROM transcript_events
                     WHERE root_session_id = ?1 AND generation = ?2
                       AND subagent_session_id = ?3 AND turn_index >= ?4
                     ORDER BY turn_index ASC LIMIT ?5",
                )
                .map_err(|err| map_open_or_corrupt("准备正序轮次查询", err))?;
            let rows = stmt
                .query_map(
                    params![
                        root_session_id,
                        gen_token,
                        scope_subagent_id,
                        start_turn,
                        limit_turns + 1
                    ],
                    |row| row.get::<_, u32>(0),
                )
                .map_err(|err| map_open_or_corrupt("执行正序轮次查询", err))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|err| map_open_or_corrupt("读取轮次结果", err))
        }
        TurnPageDirection::BackwardFromLatest => {
            if let Some(bound) = cursor_turn {
                let mut stmt = conn
                    .prepare(
                        "SELECT DISTINCT turn_index FROM transcript_events
                         WHERE root_session_id = ?1 AND generation = ?2
                           AND subagent_session_id = ?3 AND turn_index <= ?4
                         ORDER BY turn_index DESC LIMIT ?5",
                    )
                    .map_err(|err| map_open_or_corrupt("准备倒序轮次查询", err))?;
                let rows = stmt
                    .query_map(
                        params![
                            root_session_id,
                            gen_token,
                            scope_subagent_id,
                            i64::from(bound),
                            limit_turns + 1
                        ],
                        |row| row.get::<_, u32>(0),
                    )
                    .map_err(|err| map_open_or_corrupt("执行倒序轮次查询", err))?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|err| map_open_or_corrupt("读取轮次结果", err))
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT DISTINCT turn_index FROM transcript_events
                         WHERE root_session_id = ?1 AND generation = ?2
                           AND subagent_session_id = ?3
                         ORDER BY turn_index DESC LIMIT ?4",
                    )
                    .map_err(|err| map_open_or_corrupt("准备最新轮次查询", err))?;
                let rows = stmt
                    .query_map(
                        params![
                            root_session_id,
                            gen_token,
                            scope_subagent_id,
                            limit_turns + 1
                        ],
                        |row| row.get::<_, u32>(0),
                    )
                    .map_err(|err| map_open_or_corrupt("执行最新轮次查询", err))?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(|err| map_open_or_corrupt("读取轮次结果", err))
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn load_turn_items(
    conn: &Connection,
    blobs_dir: &Path,
    max_decompress_bytes: usize,
    root_session_id: &str,
    generation: TimelineGeneration,
    gen_token: &str,
    scope_subagent_id: &str,
    selected_turns: &[u32],
) -> Result<Vec<StoredTimelineItem>, TranscriptError> {
    let min_turn = i64::from(selected_turns[0]);
    let max_turn = i64::from(*selected_turns.last().unwrap_or(&selected_turns[0]));

    let mut stmt = conn
        .prepare(
            "SELECT te.anchor_seq, te.event_seq, te.turn_index, te.item_kind, te.merge_mode, te.is_complete,
                    te.payload_json, te.approval_card_json, te.subagent_session_id, te.delegation_json,
                    te.payload_blob_id, te.payload_raw_bytes, te.truncated_bytes, te.extracted_blobs_json,
                    b.raw_byte_len, te.compacted_at_ms, te.file_diff_json, te.usage_json, te.created_at_ms
             FROM transcript_events te
             LEFT JOIN blobs b ON b.blob_id = te.payload_blob_id
             WHERE te.root_session_id = ?1 AND te.generation = ?2
               AND te.subagent_session_id = ?3
               AND te.turn_index >= ?4 AND te.turn_index <= ?5
             ORDER BY te.anchor_seq ASC",
        )
        .map_err(|err| map_open_or_corrupt("准备分页明细查询", err))?;

    let rows = stmt
        .query_map(
            params![
                root_session_id,
                gen_token,
                scope_subagent_id,
                min_turn,
                max_turn
            ],
            map_turn_raw_row,
        )
        .map_err(|err| map_open_or_corrupt("执行分页明细查询", err))?;

    let mut queries = segments::originals::OriginalsQueries::new(conn)?;
    let mut items = Vec::new();
    for row_res in rows {
        let raw = row_res.map_err(|err| map_open_or_corrupt("扫描分页行", err))?;
        if !selected_turns.contains(&raw.turn_idx) {
            continue;
        }
        items.push(decode_turn_row(
            conn,
            &mut queries,
            raw,
            blobs_dir,
            max_decompress_bytes,
            root_session_id,
            generation,
        )?);
    }
    Ok(items)
}

struct TurnRawRow {
    anchor_i64: i64,
    event_i64: i64,
    turn_idx: u32,
    kind_str: String,
    merge_str: String,
    complete_i64: i64,
    payload_str: String,
    card_json_opt: Option<String>,
    sub_str: String,
    del_json_opt: Option<String>,
    payload_blob_id: Option<String>,
    payload_raw_bytes_i64: i64,
    truncated_bytes_i64: i64,
    extracted_blobs_json: Option<String>,
    blob_raw_byte_len_i64: Option<i64>,
    compacted_at_ms: Option<i64>,
    file_diff_json_opt: Option<String>,
    usage_json_opt: Option<String>,
    created_at_ms: Option<i64>,
}

fn map_turn_raw_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TurnRawRow> {
    Ok(TurnRawRow {
        anchor_i64: row.get(0)?,
        event_i64: row.get(1)?,
        turn_idx: row.get(2)?,
        kind_str: row.get(3)?,
        merge_str: row.get(4)?,
        complete_i64: row.get(5)?,
        payload_str: row.get(6)?,
        card_json_opt: row.get(7)?,
        sub_str: row.get(8)?,
        del_json_opt: row.get(9)?,
        payload_blob_id: row.get(10)?,
        payload_raw_bytes_i64: row.get(11)?,
        truncated_bytes_i64: row.get(12)?,
        extracted_blobs_json: row.get(13)?,
        blob_raw_byte_len_i64: row.get(14)?,
        compacted_at_ms: row.get(15)?,
        file_diff_json_opt: row.get(16)?,
        usage_json_opt: row.get(17)?,
        created_at_ms: row.get(18)?,
    })
}

#[allow(clippy::too_many_lines)]
fn decode_turn_row(
    conn: &Connection,
    queries: &mut segments::originals::OriginalsQueries<'_>,
    raw: TurnRawRow,
    blobs_dir: &Path,
    max_decompress_bytes: usize,
    root_session_id: &str,
    generation: TimelineGeneration,
) -> Result<StoredTimelineItem, TranscriptError> {
    let delta: TimelineDelta =
        serde_json::from_str(&raw.payload_str).map_err(|_| TranscriptError::CorruptDatabase {
            reason: "payload_json 解析失败".to_owned(),
        })?;
    let approval_card = decode_optional_json_field(
        delta.approval_card,
        raw.card_json_opt.as_deref(),
        "approval_card_json 解析失败",
    )?;
    let delegation = decode_optional_json_field(
        delta.delegation,
        raw.del_json_opt.as_deref(),
        "delegation_json 解析失败",
    )?;
    let file_diff = decode_optional_json_field(
        delta.file_diff,
        raw.file_diff_json_opt.as_deref(),
        "file_diff_json 解析失败",
    )?;
    let turn_usage = decode_optional_json_field(
        delta.turn_usage,
        raw.usage_json_opt.as_deref(),
        "usage_json 解析失败",
    )?;
    let sub_col = raw.sub_str.clone();
    let subagent_session_id = normalize_opt_nonempty(if raw.sub_str.trim().is_empty() {
        delta.subagent_session_id
    } else {
        Some(raw.sub_str)
    });
    let kind = parse_item_kind(&raw.kind_str);
    let merge_mode: DeltaMergeMode =
        serde_json::from_str(&format!("\"{}\"", raw.merge_str)).unwrap_or(DeltaMergeMode::Unknown);
    let inline_preview = delta.text_delta.unwrap_or_default();
    let payload_raw_bytes = u64::try_from(raw.payload_raw_bytes_i64).unwrap_or(0);
    // 已冷态折叠条目直接返回行内紧凑预览，绝不再尝试解压或读取旧 tz-* 磁盘文件。
    let text = if max_decompress_bytes == 0 || raw.compacted_at_ms.is_some() {
        inline_preview
    } else {
        match raw.payload_blob_id.as_deref() {
            Some(blob_id) if segments::is_segment(blob_id) => {
                if payload_raw_bytes <= auriga_protocol::HISTORY_PAGE_DECOMPRESSED_BYTES as u64
                    && (!is_truncatable_kind(kind)
                        || payload_raw_bytes <= max_decompress_bytes as u64)
                {
                    segments::read_all(
                        conn,
                        blobs_dir,
                        root_session_id,
                        &generation.encode_token(),
                        raw.anchor_i64,
                        payload_raw_bytes,
                        blob_id,
                    )
                    .unwrap_or(inline_preview)
                } else {
                    inline_preview
                }
            }
            Some(blob_id) => {
                let effective_limit = compute_effective_decompress_limit(
                    kind,
                    payload_raw_bytes,
                    raw.blob_raw_byte_len_i64
                        .and_then(|v| u64::try_from(v).ok()),
                    max_decompress_bytes,
                );
                match decompress_tz_blob_bounded(blobs_dir, blob_id, effective_limit) {
                    Ok(full) => full,
                    Err(err) => {
                        tracing::warn!(
                            blob_id = %blob_id,
                            reason = ?err,
                            "只读分页解压外置 tz-* 正文失败，已降级返回行内预览"
                        );
                        inline_preview
                    }
                }
            }
            None => inline_preview,
        }
    };
    let extracted_blobs = decode_extracted_blobs(raw.extracted_blobs_json.as_deref());
    let mut display = delta.display;
    let (original_body, cleaned) = if is_truncatable_kind(kind) {
        segments::originals::project_list_from_row(
            queries,
            root_session_id,
            &generation.encode_token(),
            raw.anchor_i64,
            &raw.payload_str,
            &sub_col,
            &mut display,
        )
    } else {
        (None, false)
    };
    // 未完成的媒体和缺少来源凭据的预览不能随列表或旧查询入口返回。
    let text = if matches!(original_body, Some((_, true)))
        && (!cleaned
            || extracted_blobs.is_empty()
            || raw.truncated_bytes_i64 != 0
            || raw.compacted_at_ms.is_some())
    {
        if raw.compacted_at_ms.is_some() {
            crate::compaction::COLD_COMPACT_MARKER.to_owned()
        } else {
            String::new()
        }
    } else {
        text
    };
    Ok(StoredTimelineItem {
        original_body,
        root_session_id: root_session_id.to_owned(),
        generation,
        anchor_seq: u64::try_from(raw.anchor_i64).unwrap_or(0),
        event_seq: u64::try_from(raw.event_i64).unwrap_or(0),
        turn_index: raw.turn_idx,
        item_key: delta.item_key,
        kind,
        merge_mode,
        is_complete: raw.complete_i64 != 0,
        text,
        subagent_session_id,
        delegation,
        approval_card,
        file_diff,
        turn_usage,
        prompt_status: delta.prompt_status,
        plan_checklist: delta.plan_checklist,
        elicitation_card: delta.elicitation_card,
        display,
        diagnostic_notice: delta.diagnostic_notice,
        truncated_bytes: u64::try_from(raw.truncated_bytes_i64).unwrap_or(0),
        payload_blob_id: raw.payload_blob_id,
        extracted_blobs,
        payload_raw_bytes,
        compacted_at_ms: raw.compacted_at_ms,
        created_at_ms: raw.created_at_ms.or(delta.created_at_ms),
    })
}

fn parse_item_kind(kind_str: &str) -> TimelineItemKind {
    serde_json::from_str(&format!("\"{kind_str}\"")).unwrap_or(TimelineItemKind::Unknown)
}

fn decode_extracted_blobs(raw_json: Option<&str>) -> Vec<ExtractedBlobRef> {
    raw_json
        .and_then(|raw| serde_json::from_str::<Vec<ExtractedBlobRef>>(raw).ok())
        .unwrap_or_default()
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

// ================================= 专用单写线程与时间窗合并 =================================

struct WriterLoopContext {
    close_state: Arc<AtomicU8>,
    // 仅由本库写线程在提交成功后维护，重开时现存临时行均无标记。
    lease_tags: HashMap<String, Arc<OnceLock<()>>>,
    conn: Connection,
    blobs_dir: PathBuf,
    config: TranscriptStoreConfig,
    gap_sessions: GapMap,
    fail_next_write: Arc<AtomicBool>,
    block_writer_flag: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
struct PendingAnchor {
    // 后续原文事件按接收顺序移动，仍由同批的回执持有额度。
    following: Vec<TranscriptDeltaEntry>,
    original: Option<Box<TranscriptDeltaEntry>>,
    display: Option<Box<auriga_protocol::DisplayFacts>>,
    root_session_id: String,
    generation_token: String,
    anchor_seq: u64,
    event_seq: u64,
    turn_index: u32,
    item_kind: TimelineItemKind,
    merge_mode: DeltaMergeMode,
    is_complete: bool,
    item_key: String,
    text: String,
    has_text: bool,
    event_key: Option<String>,
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
    file_diff: Option<FileDiffPayload>,
    turn_usage: Option<TurnUsagePayload>,
    prompt_status: Option<UserPromptStatus>,
    plan_checklist: Option<PlanChecklistPayload>,
    elicitation_card: Option<ElicitationCardPayload>,
    diagnostic_notice: Option<DiagnosticNoticePayload>,
    created_at_ms: Option<i64>,
}

type BatchKey = (String, String, u64);

fn normalize_opt_nonempty(opt: Option<String>) -> Option<String> {
    opt.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

impl PendingAnchor {
    fn new(mut entry: TranscriptDeltaEntry, gen_token: String) -> Self {
        let event_key = if is_truncatable_kind(entry.delta.kind) {
            segments::originals::fingerprint(&entry)
        } else {
            None
        };
        let has_text = entry.delta.text_delta.is_some();
        let new_text = entry.delta.text_delta.take().unwrap_or_default();
        // 暂存事件结构。三类大字段只保留一份，写完展示窗口后原位交还原事件做逐字节复验。
        let original = is_truncatable_kind(entry.delta.kind).then(|| {
            let fields = entry
                .delta
                .display
                .as_mut()
                .map(|d| (d.input.take(), d.output.take()));
            let metadata = Box::new(entry.clone());
            if let (Some(d), Some((input, output))) = (entry.delta.display.as_mut(), fields) {
                d.input = input;
                d.output = output;
            }
            metadata
        });
        Self {
            following: Vec::new(),
            original,
            root_session_id: entry.root_session_id,
            generation_token: gen_token,
            anchor_seq: entry.stamp.anchor_seq().get(),
            event_seq: entry.stamp.event_seq().get(),
            turn_index: entry.delta.turn_index,
            item_kind: entry.delta.kind,
            merge_mode: entry.merge_mode,
            is_complete: entry.delta.is_complete,
            display: entry.delta.display,
            item_key: entry.delta.item_key,
            text: new_text,
            has_text,
            event_key,
            subagent_session_id: normalize_opt_nonempty(entry.delta.subagent_session_id),
            delegation: entry.delta.delegation,
            approval_card: entry.delta.approval_card,
            file_diff: entry.delta.file_diff,
            turn_usage: entry.delta.turn_usage,
            prompt_status: entry.delta.prompt_status,
            plan_checklist: entry.delta.plan_checklist,
            elicitation_card: entry.delta.elicitation_card,
            diagnostic_notice: entry.delta.diagnostic_notice,
            created_at_ms: entry.delta.created_at_ms,
        }
    }

    fn replaces_body(&self) -> bool {
        self.merge_mode == DeltaMergeMode::Replace
            && (self.has_text || !is_truncatable_kind(self.item_kind))
    }

    fn latest_seq(&self) -> u64 {
        self.following
            .last()
            .map_or(self.event_seq, |e| e.stamp.event_seq().get())
    }

    fn conflicts_with(&self, next: &TranscriptDeltaEntry) -> bool {
        if self.original.is_none() && !is_truncatable_kind(next.delta.kind) {
            return false;
        }
        self.item_kind != next.delta.kind
            || self.turn_index != next.delta.turn_index
            || self.subagent_session_id != next.delta.subagent_session_id
            || self.item_key != next.delta.item_key
    }
}

fn merge_into_batch(batch: &mut BTreeMap<BatchKey, PendingAnchor>, entry: TranscriptDeltaEntry) {
    let gen_token = entry.stamp.generation().encode_token();
    let key = (
        entry.root_session_id.clone(),
        gen_token.clone(),
        entry.stamp.anchor_seq().get(),
    );
    let Some(existing) = batch.get_mut(&key) else {
        batch.insert(key, PendingAnchor::new(entry, gen_token));
        return;
    };
    if existing.original.is_some() {
        existing.following.push(entry);
        return;
    }
    let new_text = entry.delta.text_delta.unwrap_or_default();
    let new_sub = normalize_opt_nonempty(entry.delta.subagent_session_id);
    let new_del = entry.delta.delegation;
    let new_card = entry.delta.approval_card;
    let new_diff = entry.delta.file_diff;
    let new_usage = entry.delta.turn_usage;
    let new_prompt_status = entry.delta.prompt_status;
    let new_plan_checklist = entry.delta.plan_checklist;
    let new_elicitation_card = entry.delta.elicitation_card;
    let new_diagnostic_notice = entry.delta.diagnostic_notice;
    let new_created_at_ms = entry.delta.created_at_ms;

    existing.event_seq = existing.event_seq.max(entry.stamp.event_seq().get());
    existing.turn_index = entry.delta.turn_index;
    existing.item_kind = entry.delta.kind;
    if existing.created_at_ms.is_none() && new_created_at_ms.is_some() {
        existing.created_at_ms = new_created_at_ms;
    }
    if entry.merge_mode == DeltaMergeMode::Replace
        && entry.delta.kind == TimelineItemKind::PlanChecklist
    {
        existing.is_complete = entry.delta.is_complete;
    } else {
        existing.is_complete |= entry.delta.is_complete;
    }
    existing.item_key = entry.delta.item_key;
    existing.display = display::merge(existing.display.take(), entry.delta.display);
    if existing.subagent_session_id.is_none() && new_sub.is_some() {
        existing.subagent_session_id = new_sub;
    }
    if let Some(del) = new_del {
        existing.delegation = Some(del);
    }
    if let Some(card) = new_card {
        existing.approval_card = Some(card);
    }
    if let Some(diff) = new_diff {
        existing.file_diff = Some(diff);
    }
    if let Some(usage) = new_usage {
        existing.turn_usage = Some(usage);
    }
    match entry.merge_mode {
        DeltaMergeMode::Replace => {
            existing.merge_mode = DeltaMergeMode::Replace;
            existing.text = new_text;
            existing.prompt_status = new_prompt_status;
            existing.plan_checklist = new_plan_checklist;
            existing.elicitation_card = new_elicitation_card;
            existing.diagnostic_notice = new_diagnostic_notice;
        }
        DeltaMergeMode::Append | DeltaMergeMode::Unknown => {
            // 若批内已有记录为 Replace，追加正文后必须粘滞保持 Replace 语义！
            existing.text.push_str(&new_text);
            if new_prompt_status.is_some() {
                existing.prompt_status = new_prompt_status;
            }
            if new_plan_checklist.is_some() {
                existing.plan_checklist = new_plan_checklist;
            }
            if let Some(card) = new_elicitation_card {
                existing.elicitation_card = Some(card);
            }
            if let Some(notice) = new_diagnostic_notice {
                existing.diagnostic_notice = Some(notice);
            }
        }
    }
}

struct BatchAccumulator {
    receipts: Vec<gaps::Receipt>,
    batch: BTreeMap<BatchKey, PendingAnchor>,
    count: usize,
    window_start: Option<Instant>,
}

impl BatchAccumulator {
    const fn new() -> Self {
        Self {
            receipts: Vec::new(),
            batch: BTreeMap::new(),
            count: 0,
            window_start: None,
        }
    }

    // 落盘按锚点分组。分组前先检查同根同代际的所有待写序号，防止倒序跨锚事件
    // 只与批前水位比较而漏检。异常边界先保住合法前缀，再按已提交行判重或拒绝。
    fn needs_boundary(&self, next: &TranscriptDeltaEntry) -> bool {
        let generation = next.stamp.generation().encode_token();
        let key = (
            next.root_session_id.clone(),
            generation,
            next.stamp.anchor_seq().get(),
        );
        self.batch
            .get(&key)
            .is_some_and(|old| old.conflicts_with(next))
            || self.batch.values().any(|old| {
                if old.root_session_id != key.0 {
                    return false;
                }
                if old.generation_token != key.1 {
                    return old.original.is_some() || is_truncatable_kind(next.delta.kind);
                }
                is_truncatable_kind(next.delta.kind)
                    && old.latest_seq() >= next.stamp.event_seq().get()
            })
    }

    fn push(&mut self, queued: QueuedDelta, now: Instant) {
        self.window_start.get_or_insert(now);
        self.receipts.push(queued.receipt);
        merge_into_batch(&mut self.batch, queued.entry);
        self.count += 1;
    }

    fn remaining(&self, window: Duration, now: Instant) -> Option<Duration> {
        self.window_start
            .map(|start| window.saturating_sub(now.saturating_duration_since(start)))
    }

    fn flush_into(&mut self, ctx: &mut WriterLoopContext, cause: &'static str) {
        let _ = self.flush_into_result(ctx, cause);
    }

    fn flush_into_result(
        &mut self,
        ctx: &mut WriterLoopContext,
        cause: &'static str,
    ) -> Result<(), TranscriptError> {
        #[cfg(not(feature = "performance-probe"))]
        let _ = cause;
        #[cfg(feature = "performance-probe")]
        let flush = Instant::now();
        let res = flush_batch(ctx, &mut self.batch);
        #[cfg(feature = "performance-probe")]
        if let Some(first) = self.window_start {
            crate::performance::record_batch(cause, self.count, first, flush);
        }
        for mut receipt in self.receipts.drain(..) {
            if res.is_ok() {
                receipt.acknowledge();
            } else {
                receipt.fail(FailureStage::Transaction);
            }
            #[cfg(feature = "performance-probe")]
            crate::performance::receipt(res.is_ok());
        }
        if res.is_err() {
            let _ = persist_failures(ctx);
        }
        self.count = 0;
        self.window_start = None;
        res
    }
}

fn run_writer_loop(mut ctx: WriterLoopContext, rx: &mpsc::Receiver<WriteCmd>) {
    let mut acc = BatchAccumulator::new();

    loop {
        while ctx.block_writer_flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }

        let cmd = if let Some(rem) = acc.remaining(ctx.config.flush_window, Instant::now()) {
            if rem.is_zero() || acc.count >= ctx.config.max_batch_size {
                acc.flush_into(&mut ctx, "window");
                continue;
            }
            match rx.recv_timeout(rem) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => {
                    acc.flush_into(&mut ctx, "timeout");
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    acc.flush_into(&mut ctx, "disconnect");
                    break;
                }
            }
        } else {
            match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            }
        };

        while ctx.block_writer_flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        if handle_writer_command(&mut ctx, &mut acc, cmd) {
            break;
        }
    }
}

#[allow(clippy::too_many_lines)]
fn handle_writer_command(
    ctx: &mut WriterLoopContext,
    acc: &mut BatchAccumulator,
    cmd: WriteCmd,
) -> bool {
    match cmd {
        WriteCmd::RegisterMarker { marker, reply } => {
            acc.flush_into(ctx, "marker");
            let _ = reply.send(
                points::register(ctx, &marker)
                    .map_err(|e| TranscriptError::sqlite("登记恢复点", e)),
            );
            false
        }
        WriteCmd::AppendDelta(entry) => {
            if acc.needs_boundary(&entry.entry) {
                acc.flush_into(ctx, "conflict");
            }
            acc.push(*entry, Instant::now());
            if acc.count >= ctx.config.max_batch_size {
                acc.flush_into(ctx, "capacity");
            }
            false
        }
        WriteCmd::MarkActive {
            root_session_id,
            reply,
        } => {
            acc.flush_into(ctx, "active");
            let _ = reply.send(exec_mark_active(&ctx.conn, &root_session_id));
            false
        }
        WriteCmd::FlushSessionClean {
            root_session_id,
            reply,
        } => {
            acc.flush_into(ctx, "clean");
            let _ = reply.send(exec_flush_session_clean(ctx, &root_session_id));
            false
        }
        WriteCmd::FlushPendingKeepDirty { reply } => {
            // 排空当前写线程合并批量窗口且上抛本次真实写盘错误，严禁移除 active_dirty_sessions 脏标记。
            let res = acc
                .flush_into_result(ctx, "drain")
                .and_then(|()| persist_failures(ctx));
            let _ = reply.send(res);
            false
        }
        WriteCmd::DeleteSessionHard {
            root_session_id,
            reply,
        } => {
            acc.flush_into(ctx, "delete");
            let _ = reply.send(exec_delete_session_hard(ctx, &root_session_id));
            false
        }
        WriteCmd::PutSessionReadonlyBlob {
            blob_id,
            root_session_id,
            media_type,
            bytes,
            reply,
        } => {
            let res = exec_put_session_readonly_blob(
                ctx,
                &blob_id,
                &root_session_id,
                &media_type,
                &bytes,
            );
            let _ = reply.send(res);
            false
        }
        WriteCmd::RecordTurnAnchor {
            root_session_id,
            generation,
            turn_index,
            native_turn_id,
            reply,
        } => {
            acc.flush_into(ctx, "turn");
            let res = exec_record_turn_anchor(
                ctx,
                &root_session_id,
                generation,
                turn_index,
                &native_turn_id,
            );
            let _ = reply.send(res);
            false
        }
        WriteCmd::RevertSessionTurns {
            root_session_id,
            new_generation,
            before_turn_index,
            reply,
        } => {
            acc.batch.retain(|(sid, _, _), _| sid != &root_session_id);
            acc.flush_into(ctx, "revert");
            let res =
                exec_revert_session_turns(ctx, &root_session_id, new_generation, before_turn_index);
            let _ = reply.send(res);
            false
        }
        WriteCmd::IdleMaintenance { max_pages, reply } => {
            // 严禁先刷空批量窗口：若仍有挂起增量则立即跳过自愈以保护写入延迟。
            let res = exec_idle_maintenance(ctx, !acc.batch.is_empty(), max_pages);
            let _ = reply.send(res);
            false
        }
        WriteCmd::CompactColdHistory { request, reply } => {
            // 严禁提前刷写未提交批次，直接核对批内未落盘与数据库活跃脏会话状态。
            let pending_roots: HashSet<String> =
                acc.batch.keys().map(|(sid, _, _)| sid.clone()).collect();
            let res = exec_compact_cold_history(ctx, &pending_roots, &request);
            let _ = reply.send(res);
            false
        }
        WriteCmd::Shutdown { reply } => {
            acc.flush_into(ctx, "shutdown");
            let _ = reply.send(exec_shutdown_clean(ctx));
            true
        }
        blob_cmd => {
            handle_blob_write_command(ctx, blob_cmd);
            false
        }
    }
}

fn handle_blob_write_command(ctx: &mut WriterLoopContext, cmd: WriteCmd) {
    match cmd {
        WriteCmd::PutBlob {
            blob_id,
            root_session_id,
            media_type,
            bytes,
            expires_at_ms,
            reply,
        } => {
            let res = exec_put_blob(
                ctx,
                &blob_id,
                root_session_id.as_deref(),
                &media_type,
                &bytes,
                expires_at_ms,
            );
            let _ = reply.send(res);
        }
        WriteCmd::StageEphemeralBlob {
            blob_id,
            owner_client_id,
            media_type,
            bytes,
            expires_at_ms,
            scope,
            reply,
        } => {
            let res = exec_stage_ephemeral_blob(
                ctx,
                &blob_id,
                &owner_client_id,
                &media_type,
                &bytes,
                expires_at_ms,
                scope,
            );
            let _ = reply.send(res);
        }
        WriteCmd::ClaimForSession {
            blob_ids,
            root_session_id,
            owner_client_id,
            clock,
            scope,
            reply,
        } => {
            let res = exec_claim_for_session(
                ctx,
                &blob_ids,
                &root_session_id,
                &owner_client_id,
                &clock,
                scope.as_ref(),
            );
            #[cfg(any(test, feature = "test-support"))]
            if !matches!(res, Ok(Some(_))) {
                clock.mark(Step::Rejected);
            }
            let _ = reply.send(res);
        }
        WriteCmd::ReleaseEphemeral {
            blob_id,
            owner_client_id,
            scope,
            reply,
        } => {
            let result = exec_release_ephemeral(ctx, &blob_id, &owner_client_id, scope.as_ref());
            let _ = reply.send(result);
        }
        WriteCmd::ReleaseOwnerLeases {
            owner_client_id,
            scope,
            reply,
        } => {
            let result = exec_release_owner_leases(ctx, &owner_client_id, scope.as_ref());
            let _ = reply.send(result);
        }
        WriteCmd::PurgeExpiredBlobs { now_ms, reply } => {
            let _ = reply.send(exec_purge_expired_blobs(ctx, now_ms));
        }
        WriteCmd::RegisterMarker { .. }
        | WriteCmd::AppendDelta(_)
        | WriteCmd::MarkActive { .. }
        | WriteCmd::FlushSessionClean { .. }
        | WriteCmd::FlushPendingKeepDirty { .. }
        | WriteCmd::DeleteSessionHard { .. }
        | WriteCmd::PutSessionReadonlyBlob { .. }
        | WriteCmd::RecordTurnAnchor { .. }
        | WriteCmd::RevertSessionTurns { .. }
        | WriteCmd::IdleMaintenance { .. }
        | WriteCmd::CompactColdHistory { .. }
        | WriteCmd::Shutdown { .. } => {}
    }
}

fn flush_batch(
    ctx: &mut WriterLoopContext,
    batch: &mut BTreeMap<BatchKey, PendingAnchor>,
) -> Result<(), TranscriptError> {
    if batch.is_empty() {
        return Ok(());
    }
    let mut items: Vec<PendingAnchor> = std::mem::take(batch).into_values().collect();
    #[cfg(feature = "performance-probe")]
    crate::performance::batch_started();
    if ctx.fail_next_write.swap(false, Ordering::SeqCst) {
        return Err(TranscriptError::CorruptDatabase {
            reason: "模拟故障触发展示快照写盘失败".to_owned(),
        });
    }
    apply_batch_tx(
        &mut ctx.conn,
        &ctx.blobs_dir,
        &ctx.config,
        &ctx.gap_sessions,
        &mut items,
    )
}

fn persist_failures(ctx: &mut WriterLoopContext) -> Result<(), TranscriptError> {
    let snapshot = ctx
        .gap_sessions
        .lock()
        .map_err(|_| TranscriptError::StoreClosed)?
        .clone();
    let tx = ctx
        .conn
        .transaction()
        .map_err(|e| TranscriptError::sqlite("开启缺口事务", e))?;
    for (root, gap) in snapshot {
        gap.persist(&tx, &root, now_unix_ms())
            .map_err(|e| TranscriptError::sqlite("合并缺口", e))?;
    }
    tx.commit()
        .map_err(|e| TranscriptError::sqlite("提交缺口", e))?;
    #[cfg(feature = "performance-probe")]
    crate::performance::maintenance_commit();
    Ok(())
}

fn persist_session_gap_row(
    tx: &Connection,
    root_session_id: &str,
    gen_token: &str,
    now_ms: i64,
) -> Result<(), rusqlite::Error> {
    tx.execute(
        "INSERT INTO transcript_sessions (root_session_id, generation, last_event_seq, has_write_gap, updated_at_ms)
         VALUES (?1, ?2, 0, 1, ?3)
         ON CONFLICT(root_session_id) DO UPDATE SET
           has_write_gap = 1, updated_at_ms = excluded.updated_at_ms
           WHERE transcript_sessions.generation = excluded.generation",
        params![root_session_id, gen_token, now_ms],
    )?;
    Ok(())
}

struct BatchWriteTracker {
    now_ms: i64,
    newly_written_files: Vec<String>,
    single_marker_files: Vec<String>,
    batch_markers: Vec<PathBuf>,
    obsolete_tz_candidates: HashSet<(String, String)>,
    staged_blobs: Vec<crate::blob::StagedBlobFile>,
    staged_index: HashMap<String, (usize, String)>,
    verified_tz_blobs: HashMap<String, (usize, String)>,
    session_refs: HashSet<(String, String)>,
    ensured_shards: HashSet<[u8; 2]>,
}

impl BatchWriteTracker {
    fn new(now_ms: i64) -> Self {
        Self {
            now_ms,
            newly_written_files: Vec::new(),
            single_marker_files: Vec::new(),
            batch_markers: Vec::new(),
            obsolete_tz_candidates: HashSet::new(),
            staged_blobs: Vec::new(),
            staged_index: HashMap::new(),
            verified_tz_blobs: HashMap::new(),
            session_refs: HashSet::new(),
            ensured_shards: HashSet::new(),
        }
    }

    pub(in crate::store) fn is_tx_verified_or_staged_segment(
        &self,
        blob_id: &str,
        raw_len: usize,
        raw_sha256_hex: &str,
    ) -> bool {
        self.verified_tz_blobs
            .get(blob_id)
            .is_some_and(|(l, d)| *l == raw_len && d == raw_sha256_hex)
            || self
                .staged_index
                .get(blob_id)
                .is_some_and(|(l, d)| *l == raw_len && d == raw_sha256_hex)
    }

    pub(in crate::store) fn mark_tx_verified(
        &mut self,
        blob_id: &str,
        raw_len: usize,
        raw_sha256_hex: String,
    ) {
        self.verified_tz_blobs
            .insert(blob_id.to_owned(), (raw_len, raw_sha256_hex));
    }

    /// 事务提交前将全部暂存的临时文件逐一 `sync_all`、登记发布标记、原子重命名并回读验证。
    pub(in crate::store) fn publish_staged_blobs(
        &mut self,
        blobs_dir: &Path,
    ) -> Result<(), TranscriptError> {
        if self.staged_blobs.is_empty() {
            return Ok(());
        }
        let mut staged = std::mem::take(&mut self.staged_blobs);
        for item in &staged {
            self.staged_index.remove(&item.blob_id);
        }

        // 1. 全批同步完成并释放句柄后，才允许发布或清理临时文件。
        let synced = crate::blob::sync_staged_files(&staged);
        for item in &mut staged {
            drop(item.file.take());
        }
        if let Err(err) = synced {
            for item in &staged {
                let _ = std::fs::remove_file(&item.tmp_path);
            }
            return Err(TranscriptError::io("刷盘同步临时 Blob", err));
        }

        // 2. 在任何重命名之前落盘崩溃恢复发布标记（单对象沿用单文件标记，多对象合并单一批标记）。
        let marker_res = if staged.len() == 1 {
            let id = &staged[0].blob_id;
            crate::blob::write_single_publish_marker(blobs_dir, id).map(|()| {
                self.single_marker_files.push(id.clone());
            })
        } else {
            let ids: Vec<&str> = staged.iter().map(|s| s.blob_id.as_str()).collect();
            crate::blob::write_batch_publish_marker(blobs_dir, &ids).map(|path| {
                self.batch_markers.push(path);
            })
        };
        if let Err(err) = marker_res {
            for item in &staged {
                let _ = std::fs::remove_file(&item.tmp_path);
            }
            return Err(err);
        }

        // 3. 逐文件原子重命名到分片目标路径。
        for (idx, item) in staged.iter().enumerate() {
            let ren_res = std::fs::rename(&item.tmp_path, &item.target_path)
                .map_err(|err| TranscriptError::io("原子重命名 Blob 文件", err));
            if let Err(err) = ren_res {
                for rem in &staged[idx..] {
                    let _ = std::fs::remove_file(&rem.tmp_path);
                }
                return Err(err);
            }
            self.newly_written_files.push(item.blob_id.clone());
        }

        // 4. 提交 SQLite 事务前对每个新发布分段对象执行真实磁盘回读与完整性校验。
        for item in &staged {
            if item.storage_kind == "offload_text" && segments::is_segment(&item.blob_id) {
                let text = segments::read_piece(blobs_dir, &item.blob_id, item.raw_len)?;
                let ok = text.len() == item.raw_len
                    && sha256_hex(text.as_bytes()) == item.raw_sha256_hex;
                if !ok {
                    return Err(TranscriptError::CorruptDatabase {
                        reason: "新落盘分段正文校验失败".into(),
                    });
                }
                self.verified_tz_blobs.insert(
                    item.blob_id.clone(),
                    (item.raw_len, item.raw_sha256_hex.clone()),
                );
            }
        }
        Ok(())
    }

    pub(in crate::store) fn confirm_committed(&mut self, blobs_dir: &Path) {
        for id in &self.single_marker_files {
            confirm_publication(blobs_dir, id);
        }
        for marker in &self.batch_markers {
            let _ = std::fs::remove_file(marker);
        }
    }

    pub(in crate::store) fn rollback_files(&mut self, blobs_dir: &Path) {
        for item in &mut self.staged_blobs {
            drop(item.file.take());
            let _ = std::fs::remove_file(&item.tmp_path);
        }
        self.staged_blobs.clear();
        self.staged_index.clear();
        let mut all_removed = true;
        for id in &self.newly_written_files {
            if remove_blob_file(blobs_dir, id).is_err() {
                all_removed = false;
            }
        }
        if all_removed {
            for id in &self.single_marker_files {
                confirm_publication(blobs_dir, id);
            }
            for marker in &self.batch_markers {
                let _ = std::fs::remove_file(marker);
            }
        } else {
            // 部分删除失败时保留批量标记，单文件标记仅移除已成功删除的项。
            for id in &self.single_marker_files {
                if blob_file_path(blobs_dir, id).is_ok_and(|p| !p.exists()) {
                    confirm_publication(blobs_dir, id);
                }
            }
        }
    }
}

fn apply_batch_tx(
    conn: &mut Connection,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    gap_sessions: &GapMap,
    items: &mut [PendingAnchor],
) -> Result<(), TranscriptError> {
    let now_ms = now_unix_ms();
    let mut tracker = BatchWriteTracker::new(now_ms);

    let tx = conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启批量落盘事务", err))?;
    #[cfg(feature = "performance-probe")]
    crate::performance::batch_opened();

    let res = (|| -> Result<Vec<String>, TranscriptError> {
        let mut session_watermarks: HashMap<String, (String, u64)> = HashMap::new();
        {
            let mut queries = segments::originals::OriginalsQueries::new(&tx)?;
            for item in items {
                if !upsert_anchor_batch(&tx, &mut queries, blobs_dir, config, &mut tracker, item)? {
                    continue;
                }
                let entry = session_watermarks
                    .entry(item.root_session_id.clone())
                    .or_insert_with(|| (item.generation_token.clone(), item.event_seq));
                if entry.0 == item.generation_token {
                    entry.1 = entry.1.max(item.event_seq);
                } else {
                    *entry = (item.generation_token.clone(), item.event_seq);
                }
            }
        }

        let gap_snapshot = gap_sessions
            .lock()
            .ok()
            .map(|g| g.clone())
            .unwrap_or_default();
        for (sid, (gen_tok, seq)) in session_watermarks {
            upsert_session_watermark(&tx, &sid, &gen_tok, seq, &gap_snapshot, now_ms)?;
            if let Some(gap) = gap_snapshot.get(&sid).filter(|g| g.generation == gen_tok) {
                gap.persist(&tx, &sid, now_ms)
                    .map_err(|e| TranscriptError::sqlite("合并水位缺口", e))?;
            }
        }

        let obsolete_files = cleanup_obsolete_tz_refs(&tx, &tracker.obsolete_tz_candidates)?;
        tracker.publish_staged_blobs(blobs_dir)?;
        tx.commit()
            .map_err(|err| TranscriptError::sqlite("提交批量落盘事务", err))?;
        #[cfg(feature = "performance-probe")]
        crate::performance::batch_committed();
        Ok(obsolete_files)
    })();

    match res {
        Ok(obsolete_files) => {
            tracker.confirm_committed(blobs_dir);
            for id in obsolete_files {
                if validate_blob_id(&id).is_ok() {
                    let _ = remove_blob_file(blobs_dir, &id);
                }
            }
            Ok(())
        }
        Err(err) => {
            #[cfg(feature = "performance-probe")]
            if conn.is_autocommit() {
                crate::performance::batch_rolled_back();
            }
            tracker.rollback_files(blobs_dir);
            Err(err)
        }
    }
}

fn cleanup_obsolete_tz_refs(
    tx: &rusqlite::Transaction<'_>,
    candidates: &HashSet<(String, String)>,
) -> Result<Vec<String>, TranscriptError> {
    let mut files_to_remove = Vec::new();
    for (sid, old_tz_id) in candidates {
        let still_referenced: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM transcript_events
                 WHERE root_session_id = ?1 AND payload_blob_id = ?2
                 UNION ALL SELECT 1 FROM history_segments WHERE root_session_id=?1 AND blob_id=?2
                 UNION ALL SELECT 1 FROM transcript_events te WHERE te.root_session_id=?1 AND te.extracted_blobs_json IS NOT NULL AND
                     (NOT json_valid(te.extracted_blobs_json) OR EXISTS(SELECT 1 FROM json_each(te.extracted_blobs_json) j WHERE json_extract(j.value,'$.blobId')=?2))
                 LIMIT 1",
                params![sid, old_tz_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|err| TranscriptError::sqlite("检查旧 tz-* 会话事件引用", err))?;
        if still_referenced.is_some() {
            continue;
        }
        tx.execute(
            "DELETE FROM session_blob_refs WHERE root_session_id = ?1 AND blob_id = ?2",
            params![sid, old_tz_id],
        )
        .map_err(|err| TranscriptError::sqlite("清理旧 tz-* 会话引用", err))?;

        let deleted_blob = tx
            .execute(
                "DELETE FROM blobs
                 WHERE blob_id = ?1
                   AND is_ephemeral = 0
                   AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id)",
                params![old_tz_id],
            )
            .map_err(|err| TranscriptError::sqlite("清理无引用旧 tz-* 元数据", err))?;
        if deleted_blob > 0 {
            files_to_remove.push(old_tz_id.clone());
        }
    }
    Ok(files_to_remove)
}

fn decode_optional_json_field<T: serde::de::DeserializeOwned>(
    delta_val: Option<T>,
    col_json: Option<&str>,
    corrupt_reason: &'static str,
) -> Result<Option<T>, TranscriptError> {
    if let Some(val) = delta_val {
        return Ok(Some(val));
    }
    match col_json {
        Some(raw) => {
            serde_json::from_str::<T>(raw)
                .map(Some)
                .map_err(|_| TranscriptError::CorruptDatabase {
                    reason: corrupt_reason.to_owned(),
                })
        }
        None => Ok(None),
    }
}

struct ExistingAnchorRow {
    merge_mode: String,
    payload_json: String,
    card_json: Option<String>,
    subagent_str: String,
    delegation_json: Option<String>,
    payload_blob_id: Option<String>,
    payload_raw_bytes: i64,
    truncated_bytes: i64,
    extracted_blobs_json: Option<String>,
    restored_text: Option<String>,
    head_bytes: Option<usize>,
    file_diff_json: Option<String>,
    usage_json: Option<String>,
    created_at_ms: Option<i64>,
}

// 仅存储层保留窗口位置与原件头，旧读者可继续按 TimelineDelta 解码。
#[derive(serde::Serialize)]
struct StoredPayload<'a> {
    #[serde(flatten)]
    delta: TimelineDelta,
    #[serde(rename = "retainedHeadBytes", skip_serializing_if = "Option::is_none")]
    head_bytes: Option<usize>,
    #[serde(rename = "aurigaOriginalsV1", skip_serializing_if = "Option::is_none")]
    originals_v1: Option<&'a segments::originals::Manifest>,
    #[serde(
        rename = "aurigaOriginalsMask",
        skip_serializing_if = "Option::is_none"
    )]
    originals_mask: Option<i64>,
    #[serde(rename = "aurigaOriginalEnds", skip_serializing_if = "Option::is_none")]
    original_ends: Option<Vec<String>>,
}

struct MergedAnchorPayload {
    display: Option<Box<auriga_protocol::DisplayFacts>>,
    merge_mode: String,
    stored_text: String,
    payload_blob_id: Option<String>,
    payload_raw_bytes: u64,
    truncated_bytes: u64,
    head_bytes: Option<usize>,
    extracted_blobs: Vec<ExtractedBlobRef>,
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
    file_diff: Option<FileDiffPayload>,
    turn_usage: Option<TurnUsagePayload>,
    prompt_status: Option<UserPromptStatus>,
    plan_checklist: Option<PlanChecklistPayload>,
    elicitation_card: Option<ElicitationCardPayload>,
    diagnostic_notice: Option<DiagnosticNoticePayload>,
    created_at_ms: Option<i64>,
}

#[derive(Clone, Copy)]
struct CasBlobWriteSpec<'a> {
    blob_id: &'a str,
    root_session_id: &'a str,
    media_type: &'a str,
    storage_kind: &'a str,
    compression: &'a str,
    raw_bytes: &'a [u8],
    raw_sha256_hex: &'a str,
    zstd_level: i32,
}

fn stage_and_record_cas_blob(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    tracker: &mut BatchWriteTracker,
    spec: CasBlobWriteSpec<'_>,
    existed_on_disk: bool,
    raw_len_i64: i64,
) -> Result<(), TranscriptError> {
    let compressed_buf;
    let disk_bytes: &[u8] = if spec.compression == "zstd" {
        compressed_buf = zstd::stream::encode_all(spec.raw_bytes, spec.zstd_level)
            .map_err(|err| TranscriptError::io("Zstd 压缩外置正文", err))?;
        &compressed_buf
    } else {
        spec.raw_bytes
    };
    let storage_kind_static: &'static str = match spec.storage_kind {
        "offload_text" => "offload_text",
        "inline_media" => "inline_media",
        _ => "other",
    };
    let staged = crate::blob::stage_blob_temp(
        blobs_dir,
        spec.blob_id,
        disk_bytes,
        storage_kind_static,
        spec.raw_bytes.len(),
        spec.raw_sha256_hex,
        &mut tracker.ensured_shards,
    )?;
    let disk_len = staged.disk_len;
    if existed_on_disk {
        // 若磁盘已存在同路径文件，先立即覆盖发布以免跳过删除保护。
        tracker.staged_blobs.push(staged);
        tracker.publish_staged_blobs(blobs_dir)?;
        tracker.newly_written_files.retain(|id| id != spec.blob_id);
    } else {
        tracker.staged_index.insert(
            spec.blob_id.to_owned(),
            (spec.raw_bytes.len(), spec.raw_sha256_hex.to_owned()),
        );
        tracker.staged_blobs.push(staged);
    }
    let disk_len_i64 = i64::try_from(disk_len).unwrap_or(i64::MAX);
    tx.execute(
        "INSERT INTO blobs (
            blob_id, root_session_id, media_type, byte_len, sha256_hex,
            is_ephemeral, expires_at_ms, created_at_ms, owner_client_id,
            compression, raw_byte_len, storage_kind
         )
         VALUES (?1, NULL, ?2, ?3, ?4, 0, NULL, ?5, NULL, ?6, ?7, ?8)
         ON CONFLICT(blob_id) DO UPDATE SET
           root_session_id = NULL,
           media_type = excluded.media_type,
           byte_len = excluded.byte_len,
           sha256_hex = excluded.sha256_hex,
           is_ephemeral = 0,
           expires_at_ms = NULL,
           owner_client_id = NULL,
           compression = excluded.compression,
           raw_byte_len = excluded.raw_byte_len,
           storage_kind = excluded.storage_kind",
        params![
            spec.blob_id,
            spec.media_type,
            disk_len_i64,
            spec.raw_sha256_hex,
            tracker.now_ms,
            spec.compression,
            raw_len_i64,
            spec.storage_kind,
        ],
    )
    .map_err(|err| TranscriptError::sqlite("写入 CAS Blob 元数据", err))?;
    Ok(())
}

fn ensure_cas_blob_persisted(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    tracker: &mut BatchWriteTracker,
    spec: CasBlobWriteSpec<'_>,
) -> Result<(), TranscriptError> {
    // 单事务内复用已经真实读盘校验或已暂存待提交的 CAS 外置正文，严禁跨事务跳过校验。
    if spec.storage_kind == "offload_text"
        && tracker.is_tx_verified_or_staged_segment(
            spec.blob_id,
            spec.raw_bytes.len(),
            spec.raw_sha256_hex,
        )
    {
        if tracker
            .session_refs
            .insert((spec.root_session_id.to_owned(), spec.blob_id.to_owned()))
        {
            tx.execute(
                "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
                 VALUES (?1, ?2, ?3)",
                params![spec.root_session_id, spec.blob_id, tracker.now_ms],
            )
            .map_err(|err| TranscriptError::sqlite("登记 CAS Blob 会话引用", err))?;
        }
        return Ok(());
    }

    let raw_len_i64 = i64::try_from(spec.raw_bytes.len()).unwrap_or(i64::MAX);
    let existing = tx
        .query_row(
            "SELECT is_ephemeral=0 AND storage_kind=?2 AND compression=?3 AND sha256_hex=?4
                AND raw_byte_len=?5, byte_len FROM blobs WHERE blob_id=?1",
            params![
                spec.blob_id,
                spec.storage_kind,
                spec.compression,
                spec.raw_sha256_hex,
                raw_len_i64
            ],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询 CAS Blob 元数据", err))?;

    let disk_path = blob_file_path(blobs_dir, spec.blob_id)?;
    let disk_len = disk_path
        .metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len());
    let existed_on_disk = disk_len.is_some();

    let need_write = match existing {
        Some((matches, stored_len)) => {
            if !matches {
                return Err(TranscriptError::BlobConflict {
                    blob_id: spec.blob_id.to_owned(),
                });
            }
            if tracker.staged_index.contains_key(spec.blob_id) {
                false
            } else {
                // 转段提交后可能回收完好的旧单块，不能只凭目标段存在就复用。
                let bad = spec.storage_kind == "offload_text"
                    && (!existed_on_disk
                        || disk_len != u64::try_from(stored_len).ok()
                        || spec.raw_bytes.len() > auriga_protocol::HISTORY_DETAIL_BYTES
                        || !decompress_tz_blob_bounded(
                            blobs_dir,
                            spec.blob_id,
                            spec.raw_bytes.len(),
                        )
                        .is_ok_and(|text| text.as_bytes() == spec.raw_bytes));
                if bad {
                    return Err(TranscriptError::CorruptDatabase {
                        reason: "待复用的外置正文校验失败".into(),
                    });
                }
                if spec.storage_kind == "offload_text" {
                    tracker.mark_tx_verified(
                        spec.blob_id,
                        spec.raw_bytes.len(),
                        spec.raw_sha256_hex.to_owned(),
                    );
                }
                !existed_on_disk
            }
        }
        None => true,
    };

    if need_write {
        stage_and_record_cas_blob(tx, blobs_dir, tracker, spec, existed_on_disk, raw_len_i64)?;
    }

    if tracker
        .session_refs
        .insert((spec.root_session_id.to_owned(), spec.blob_id.to_owned()))
    {
        tx.execute(
            "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
             VALUES (?1, ?2, ?3)",
            params![spec.root_session_id, spec.blob_id, tracker.now_ms],
        )
        .map_err(|err| TranscriptError::sqlite("登记 CAS Blob 会话引用", err))?;
    }
    Ok(())
}

fn persist_extracted_media(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    tracker: &mut BatchWriteTracker,
    root_session_id: &str,
    media_list: &[ExtractedInlineMedia],
    merged_refs: &mut Vec<ExtractedBlobRef>,
) -> Result<(), TranscriptError> {
    let mut existing_ids: HashSet<String> = merged_refs.iter().map(|r| r.blob_id.clone()).collect();
    for item in media_list {
        ensure_cas_blob_persisted(
            tx,
            blobs_dir,
            tracker,
            CasBlobWriteSpec {
                blob_id: &item.meta.blob_id,
                root_session_id,
                media_type: &item.meta.media_type,
                storage_kind: "inline_media",
                compression: "none",
                raw_bytes: &item.bytes,
                raw_sha256_hex: &item.meta.sha256_hex,
                zstd_level: DEFAULT_ZSTD_COMPRESSION_LEVEL,
            },
        )?;
        if existing_ids.insert(item.meta.blob_id.clone()) {
            merged_refs.push(item.meta.clone());
        }
    }
    Ok(())
}

struct ExistingAnchorState {
    display: Option<Box<auriga_protocol::DisplayFacts>>,
    sticky_merge: String,
    old_text: String,
    old_truncated: u64,
    head_bytes: Option<usize>,
    extracted_blobs: Vec<ExtractedBlobRef>,
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
    file_diff: Option<FileDiffPayload>,
    turn_usage: Option<TurnUsagePayload>,
    prompt_status: Option<UserPromptStatus>,
    plan_checklist: Option<PlanChecklistPayload>,
    elicitation_card: Option<ElicitationCardPayload>,
    diagnostic_notice: Option<DiagnosticNoticePayload>,
    old_payload_blob_id: Option<String>,
    created_at_ms: Option<i64>,
}

#[allow(clippy::too_many_lines)]
fn load_existing_anchor_state(
    existing: Option<ExistingAnchorRow>,
    merge_mode: DeltaMergeMode,
    merge_str: String,
) -> Result<ExistingAnchorState, TranscriptError> {
    let Some(old) = existing else {
        return Ok(ExistingAnchorState {
            display: None,
            sticky_merge: merge_str,
            old_text: String::new(),
            old_truncated: 0,
            head_bytes: None,
            extracted_blobs: Vec::new(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            old_payload_blob_id: None,
            created_at_ms: None,
        });
    };

    let old_delta: TimelineDelta =
        serde_json::from_str(&old.payload_json).map_err(|_| TranscriptError::CorruptDatabase {
            reason: "已有 payload_json 损坏".to_owned(),
        })?;
    let approval_card = decode_optional_json_field(
        old_delta.approval_card,
        old.card_json.as_deref(),
        "已有 approval_card_json 损坏",
    )?;
    let delegation = decode_optional_json_field(
        old_delta.delegation,
        old.delegation_json.as_deref(),
        "已有 delegation_json 损坏",
    )?;
    let file_diff = decode_optional_json_field(
        old_delta.file_diff,
        old.file_diff_json.as_deref(),
        "已有 file_diff_json 损坏",
    )?;
    let turn_usage = decode_optional_json_field(
        old_delta.turn_usage,
        old.usage_json.as_deref(),
        "已有 usage_json 损坏",
    )?;
    let subagent_session_id = normalize_opt_nonempty(if old.subagent_str.trim().is_empty() {
        old_delta.subagent_session_id
    } else {
        Some(old.subagent_str)
    });
    let preserved_created_at_ms = old.created_at_ms.or(old_delta.created_at_ms);

    if merge_mode == DeltaMergeMode::Replace {
        return Ok(ExistingAnchorState {
            display: old_delta.display,
            sticky_merge: "replace".to_owned(),
            old_text: String::new(),
            old_truncated: 0,
            head_bytes: None,
            extracted_blobs: Vec::new(),
            subagent_session_id,
            delegation,
            approval_card,
            file_diff,
            turn_usage,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            old_payload_blob_id: old.payload_blob_id,
            created_at_ms: preserved_created_at_ms,
        });
    }

    let old_text = old
        .restored_text
        .or(old_delta.text_delta)
        .unwrap_or_default();
    let sticky_merge = if old.merge_mode == "replace" {
        "replace".to_owned()
    } else {
        merge_str
    };
    Ok(ExistingAnchorState {
        sticky_merge,
        old_text,
        old_truncated: u64::try_from(old.truncated_bytes).unwrap_or(0),
        head_bytes: old.head_bytes,
        extracted_blobs: decode_extracted_blobs(old.extracted_blobs_json.as_deref()),
        subagent_session_id,
        delegation,
        approval_card,
        file_diff,
        turn_usage,
        prompt_status: old_delta.prompt_status,
        plan_checklist: old_delta.plan_checklist,
        elicitation_card: old_delta.elicitation_card,
        display: old_delta.display,
        diagnostic_notice: old_delta.diagnostic_notice,
        old_payload_blob_id: old.payload_blob_id,
        created_at_ms: preserved_created_at_ms,
    })
}

fn compact_and_extract_anchor_text(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
    state: &mut ExistingAnchorState,
) -> Result<(String, u64), TranscriptError> {
    let limit = config.max_item_persist_bytes;
    // 独立原文扫描也识别小图片，详情回退的展示窗口须采用相同的提取门槛。
    let extract = |text: &str| {
        if is_truncatable_kind(item.item_kind) {
            crate::compaction::extract_raster_media_window(text, 0, item.is_complete)
        } else {
            extract_inline_raster_media(text, config.inline_media_min_bytes)
        }
    };
    if is_truncatable_kind(item.item_kind) && state.old_truncated > 0 {
        let (old_head, old_tail) =
            crate::compaction::retained_window(&state.old_text, state.head_bytes).ok_or_else(
                || TranscriptError::CorruptDatabase {
                    reason: "旧正文截断位置无效".into(),
                },
            )?;
        let tail_raw = format!("{old_tail}{}", item.text);
        let (tail_clean, new_media) = extract(&tail_raw);
        persist_extracted_media(
            tx,
            blobs_dir,
            tracker,
            &item.root_session_id,
            &new_media,
            &mut state.extracted_blobs,
        )?;
        let (out, head_bytes, dropped) = truncate_tail_keeping_head(old_head, &tail_clean, limit);
        state.head_bytes = Some(head_bytes);
        return Ok((out, state.old_truncated.saturating_add(dropped)));
    }

    let combined = if item.replaces_body() || state.old_text.is_empty() {
        item.text.clone()
    } else {
        format!("{}{}", state.old_text, item.text)
    };
    let (clean, new_media) = extract(&combined);
    persist_extracted_media(
        tx,
        blobs_dir,
        tracker,
        &item.root_session_id,
        &new_media,
        &mut state.extracted_blobs,
    )?;
    if is_truncatable_kind(item.item_kind) {
        let (out, dropped) = truncate_head_tail(&clean, limit);
        state.head_bytes = (dropped > 0).then(|| crate::compaction::head_len(&clean, limit));
        Ok((out, dropped))
    } else {
        Ok((clean, 0))
    }
}

fn offload_text_if_needed(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    root_session_id: &str,
    final_text: String,
) -> Result<(String, Option<String>, u64), TranscriptError> {
    let raw_bytes = final_text.as_bytes();
    if raw_bytes.len() <= config.inline_offload_threshold_bytes {
        return Ok((final_text, None, 0));
    }
    let digest = sha256_hex(raw_bytes);
    let tz_id = format!("tz-{}", &digest[..32]);
    ensure_cas_blob_persisted(
        tx,
        blobs_dir,
        tracker,
        CasBlobWriteSpec {
            blob_id: &tz_id,
            root_session_id,
            media_type: "text/plain; charset=utf-8",
            storage_kind: "offload_text",
            compression: "zstd",
            raw_bytes,
            raw_sha256_hex: &digest,
            zstd_level: config.zstd_compression_level,
        },
    )?;
    let preview = build_compact_preview(&final_text, COMPACT_PREVIEW_MAX_BYTES);
    let raw_u64 = u64::try_from(raw_bytes.len()).unwrap_or(u64::MAX);
    Ok((preview, Some(tz_id), raw_u64))
}

fn resolve_merged_anchor_payload(
    tx: &rusqlite::Transaction<'_>,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    mut existing: Option<ExistingAnchorRow>,
    item: &PendingAnchor,
    window: &mut BatchWindow,
) -> Result<MergedAnchorPayload, TranscriptError> {
    if let Some(text) = window.text.take() {
        existing
            .as_mut()
            .ok_or(TranscriptError::InvalidArgument {
                context: "缺少批内窗口所在锚点",
            })?
            .restored_text = Some(text);
    }
    segments::diff(tx, blobs_dir, config, tracker, item)?;
    let prefix = segments::convert_legacy(tx, blobs_dir, config, tracker, item, &mut existing)?;
    // 只更新工具状态/输入/输出时，即使事件是 Replace，也不覆盖缺席的正文。
    let body_mode = if item.replaces_body() {
        DeltaMergeMode::Replace
    } else {
        DeltaMergeMode::Append
    };
    let mut state =
        load_existing_anchor_state(existing, body_mode, enum_to_snake_str(&item.merge_mode))?;
    let (final_text, total_truncated) =
        compact_and_extract_anchor_text(tx, blobs_dir, config, tracker, item, &mut state)?;
    let (stored_text, new_payload_blob_id, new_payload_raw_bytes) = if window.defer {
        // 仅在同一事务内逐次更新原件和复验依据。中间窗口不发布文件，最后一条必须落窗。
        window.text = Some(final_text);
        (String::new(), None, 0)
    } else {
        segments::store(tx, blobs_dir, config, tracker, item, prefix, final_text)?
    };

    if let Some(old_id) = state.old_payload_blob_id
        && new_payload_blob_id.as_deref() != Some(old_id.as_str())
    {
        tracker
            .obsolete_tz_candidates
            .insert((item.root_session_id.clone(), old_id));
    }

    Ok(MergedAnchorPayload {
        merge_mode: state.sticky_merge,
        stored_text,
        payload_blob_id: new_payload_blob_id,
        payload_raw_bytes: new_payload_raw_bytes,
        truncated_bytes: total_truncated,
        head_bytes: state.head_bytes,
        extracted_blobs: state.extracted_blobs,
        subagent_session_id: state.subagent_session_id,
        delegation: state.delegation,
        approval_card: state.approval_card,
        file_diff: state.file_diff,
        turn_usage: state.turn_usage,
        prompt_status: state.prompt_status,
        plan_checklist: state.plan_checklist,
        elicitation_card: state.elicitation_card,
        display: state.display,
        diagnostic_notice: state.diagnostic_notice,
        created_at_ms: state.created_at_ms,
    })
}

fn query_existing_anchor_row(
    tx: &rusqlite::Transaction<'_>,
    item: &PendingAnchor,
) -> Result<Option<ExistingAnchorRow>, TranscriptError> {
    tx.query_row(
        "SELECT te.merge_mode, json_extract(te.payload_json,'$.retainedHeadBytes'), te.payload_json, te.approval_card_json,
                te.subagent_session_id, te.delegation_json,
                te.payload_blob_id, te.payload_raw_bytes, te.truncated_bytes,
                te.extracted_blobs_json, te.file_diff_json, te.usage_json, te.created_at_ms
         FROM transcript_events te
         WHERE te.root_session_id = ?1 AND te.generation = ?2 AND te.anchor_seq = ?3",
        params![
            item.root_session_id,
            item.generation_token,
            i64::try_from(item.anchor_seq).unwrap_or(i64::MAX),
        ],
        |r| {
            Ok(ExistingAnchorRow {
                merge_mode: r.get(0)?,
                head_bytes: r.get::<_, Option<u32>>(1)?.map(|n| n as usize),
                payload_json: r.get(2)?,
                card_json: r.get(3)?,
                subagent_str: r.get(4)?,
                delegation_json: r.get(5)?,
                payload_blob_id: r.get(6)?,
                payload_raw_bytes: r.get(7)?,
                truncated_bytes: r.get(8)?,
                extracted_blobs_json: r.get(9)?,
                restored_text: None,
                file_diff_json: r.get(10)?,
                usage_json: r.get(11)?,
                created_at_ms: r.get(12)?,
            })
        },
    )
    .optional()
    .map_err(|err| TranscriptError::sqlite("查询已有锚点事件", err))
}

#[derive(Default)]
struct BatchWindow {
    text: Option<String>,
    defer: bool,
}

fn upsert_anchor_batch(
    tx: &rusqlite::Transaction<'_>,
    queries: &mut segments::originals::OriginalsQueries<'_>,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &mut PendingAnchor,
) -> Result<bool, TranscriptError> {
    let mut following = std::mem::take(&mut item.following).into_iter();
    let mut window = BatchWindow::default();
    let mut changed = false;
    loop {
        window.defer = !following.as_slice().is_empty();
        changed |=
            upsert_single_anchor_event(tx, queries, blobs_dir, config, tracker, item, &mut window)?;
        let Some(next) = following.next() else { break };
        *item = PendingAnchor::new(next, item.generation_token.clone());
    }
    if window.text.is_some() {
        return Err(TranscriptError::InvalidArgument {
            context: "批末展示窗口未提交",
        });
    }
    Ok(changed)
}

#[allow(clippy::too_many_lines)]
fn upsert_single_anchor_event(
    tx: &rusqlite::Transaction<'_>,
    queries: &mut segments::originals::OriginalsQueries<'_>,
    blobs_dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &mut PendingAnchor,
    window: &mut BatchWindow,
) -> Result<bool, TranscriptError> {
    let item_kind_str = enum_to_snake_str(&item.item_kind);
    let existing = query_existing_anchor_row(tx, item)?;
    let mut received_media = Vec::new();
    let mut previous_media = Vec::new();
    // 已发生不可逆裁剪的旧记录继续保留原缺失标记，绝不将窗口或新增后缀单独声称为完整正文。
    let legacy_window = !item.replaces_body()
        && existing.as_ref().is_some_and(|r| {
            r.truncated_bytes != 0 || r.extracted_blobs_json.as_deref().is_some_and(|j| j != "[]")
        });
    let mut source = if is_truncatable_kind(item.item_kind) {
        let anchor =
            i64::try_from(item.anchor_seq).map_err(|_| TranscriptError::InvalidArgument {
                context: "锚点超限",
            })?;
        let mut m = segments::originals::load_from_existing(
            queries,
            &item.root_session_id,
            &item.generation_token,
            anchor,
            existing.as_ref(),
        )?;
        if !segments::originals::accept(tx, item, &m)? {
            return Ok(false);
        }
        if legacy_window && m.last_event.is_none() {
            None
        } else {
            previous_media = m.media();
            // 独立原文先于展示窗口裁剪写入。同事务保留原有首尾预览。
            segments::originals::body(
                tx,
                blobs_dir,
                config,
                tracker,
                item,
                existing.as_ref(),
                &mut m,
                &mut received_media,
            )?;
            m.last_event.clone_from(&item.event_key);
            Some(m)
        }
    } else {
        if let Some(row) = &existing
            && segments::originals::has_retained_ownership(queries, item, &row.payload_json)?
        {
            return Err(TranscriptError::InvalidArgument {
                context: "已登记原件的条目类型不可被覆盖",
            });
        }
        None
    };
    window.defer &= source.as_ref().is_some_and(|m| m.body.is_some());
    let mut merged =
        resolve_merged_anchor_payload(tx, blobs_dir, config, tracker, existing, item, window)?;
    let final_subagent = merged
        .subagent_session_id
        .or_else(|| item.subagent_session_id.clone());
    let final_delegation = item.delegation.clone().or(merged.delegation);
    let final_card = item.approval_card.clone().or(merged.approval_card);
    let final_file_diff = item.file_diff.clone().or(merged.file_diff);
    let final_turn_usage = item.turn_usage.or(merged.turn_usage);
    let final_prompt_status = item.prompt_status.or(merged.prompt_status);
    let final_plan_checklist = if item.merge_mode == DeltaMergeMode::Replace {
        item.plan_checklist.clone()
    } else {
        item.plan_checklist.clone().or(merged.plan_checklist)
    }
    .map(bound_plan_checklist_payload);
    let final_elicitation_card = if item.merge_mode == DeltaMergeMode::Replace {
        item.elicitation_card.clone()
    } else {
        item.elicitation_card.clone().or(merged.elicitation_card)
    };
    let final_diagnostic_notice = if item.merge_mode == DeltaMergeMode::Replace {
        item.diagnostic_notice.clone()
    } else {
        item.diagnostic_notice.clone().or(merged.diagnostic_notice)
    };
    let approval_card_json =
        serialize_optional_json(final_card.as_ref(), "序列化 ApprovalCardPayload 失败")?;
    let delegation_json = serialize_optional_json(
        final_delegation.as_ref(),
        "序列化 SubagentDelegationPayload 失败",
    )?;
    let file_diff_json =
        serialize_optional_json(final_file_diff.as_ref(), "序列化 FileDiffPayload 失败")?;
    let usage_json =
        serialize_optional_json(final_turn_usage.as_ref(), "序列化 TurnUsagePayload 失败")?;
    let mut projected = item.display.take();
    persist_extracted_media(
        tx,
        blobs_dir,
        tracker,
        &item.root_session_id,
        &received_media,
        &mut merged.extracted_blobs,
    )?;
    let mut original = item.original.take();
    let manifest = if let Some(old) = source.take() {
        let event = original
            .as_deref_mut()
            .ok_or(TranscriptError::InvalidArgument {
                context: "缺少待复验事件",
            })?;
        if item.has_text {
            event.delta.text_delta = Some(std::mem::take(&mut item.text));
        }
        Some(segments::originals::stage(
            tx,
            blobs_dir,
            config,
            tracker,
            item,
            old,
            &mut projected,
            &mut merged.extracted_blobs,
            event.delta.display.as_deref_mut(),
        )?)
    } else {
        None
    };
    if let Some(m) = manifest.as_ref() {
        let live = m.media();
        merged
            .extracted_blobs
            .retain(|v| !previous_media.iter().any(|p| p.blob_id == v.blob_id));
        for r in &live {
            if !merged
                .extracted_blobs
                .iter()
                .any(|v| v.blob_id == r.blob_id)
            {
                merged.extracted_blobs.push(r.clone());
            }
        }
        for r in previous_media {
            if !live.iter().any(|v| v.blob_id == r.blob_id) {
                tracker
                    .obsolete_tz_candidates
                    .insert((item.root_session_id.clone(), r.blob_id));
            }
        }
    }
    let projected = display::merge(merged.display.take(), projected);
    let extracted_blobs_json = if merged.extracted_blobs.is_empty() {
        None
    } else {
        serialize_optional_json(
            Some(&merged.extracted_blobs),
            "序列化 ExtractedBlobRef 列表失败",
        )?
    };

    let final_created_at_ms = merged.created_at_ms.or(item.created_at_ms);

    let delta_payload = TimelineDelta {
        display: display::bounded(
            projected,
            config.max_item_persist_bytes,
            item.event_seq,
            false,
        ),
        item_key: item.item_key.clone(),
        kind: item.item_kind,
        turn_index: item.turn_index,
        is_complete: item.is_complete,
        text_delta: Some(merged.stored_text),
        subagent_session_id: final_subagent.clone(),
        delegation: final_delegation.clone(),
        approval_card: final_card,
        file_diff: final_file_diff,
        turn_usage: final_turn_usage,
        prompt_status: final_prompt_status,
        plan_checklist: final_plan_checklist,
        elicitation_card: final_elicitation_card,
        diagnostic_notice: final_diagnostic_notice,
        created_at_ms: final_created_at_ms,
    };
    let (originals_v1, originals_mask, original_ends) = if let Some(man) = manifest.as_ref() {
        match segments::originals::prepare_save(queries, item, man)? {
            Some((mask, ends)) => (Some(man), Some(mask), Some(ends)),
            None => (None, None, None),
        }
    } else {
        (None, None, None)
    };
    let payload_json = serde_json::to_string(&StoredPayload {
        delta: delta_payload,
        head_bytes: merged.head_bytes,
        originals_v1,
        originals_mask,
        original_ends,
    })
    .map_err(|_| TranscriptError::InvalidArgument {
        context: "序列化 TimelineDelta 失败",
    })?;
    let subagent_col = final_subagent.as_deref().unwrap_or("");
    let payload_raw_bytes_i64 = i64::try_from(merged.payload_raw_bytes).unwrap_or(i64::MAX);
    let truncated_bytes_i64 = i64::try_from(merged.truncated_bytes).unwrap_or(i64::MAX);

    tx.execute(
        "INSERT INTO transcript_events (
            root_session_id, generation, anchor_seq, event_seq, turn_index,
            item_kind, merge_mode, is_complete, payload_json, approval_card_json,
            subagent_session_id, delegation_json, payload_blob_id, payload_raw_bytes,
            truncated_bytes, extracted_blobs_json, file_diff_json, usage_json, created_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
         ON CONFLICT(root_session_id, generation, anchor_seq) DO UPDATE SET
            event_seq = MAX(transcript_events.event_seq, excluded.event_seq),
            turn_index = excluded.turn_index,
            item_kind = excluded.item_kind,
            merge_mode = excluded.merge_mode,
            is_complete = CASE
                WHEN excluded.item_kind = 'plan_checklist' AND excluded.merge_mode = 'replace' THEN excluded.is_complete
                ELSE MAX(transcript_events.is_complete, excluded.is_complete)
            END,
            payload_json = excluded.payload_json,
            approval_card_json = COALESCE(excluded.approval_card_json, transcript_events.approval_card_json),
            subagent_session_id = CASE
                WHEN transcript_events.subagent_session_id = '' THEN excluded.subagent_session_id
                ELSE transcript_events.subagent_session_id
            END,
            delegation_json = COALESCE(excluded.delegation_json, transcript_events.delegation_json),
            payload_blob_id = excluded.payload_blob_id,
            payload_raw_bytes = excluded.payload_raw_bytes,
            truncated_bytes = excluded.truncated_bytes,
            extracted_blobs_json = excluded.extracted_blobs_json,
            file_diff_json = COALESCE(excluded.file_diff_json, transcript_events.file_diff_json),
            usage_json = COALESCE(excluded.usage_json, transcript_events.usage_json),
            created_at_ms = COALESCE(transcript_events.created_at_ms, excluded.created_at_ms)",
        params![
            item.root_session_id,
            item.generation_token,
            i64::try_from(item.anchor_seq).unwrap_or(i64::MAX),
            i64::try_from(item.event_seq).unwrap_or(i64::MAX),
            i64::from(item.turn_index),
            item_kind_str,
            merged.merge_mode,
            i64::from(u8::from(item.is_complete)),
            payload_json,
            approval_card_json,
            subagent_col,
            delegation_json,
            merged.payload_blob_id,
            payload_raw_bytes_i64,
            truncated_bytes_i64,
            extracted_blobs_json,
            file_diff_json,
            usage_json,
            final_created_at_ms,
        ],
    )
    .map_err(|err| TranscriptError::sqlite("写入 transcript_events", err))?;
    if manifest.is_some() {
        segments::originals::confirm_event(
            tx,
            queries,
            blobs_dir,
            tracker,
            original
                .as_deref()
                .ok_or(TranscriptError::InvalidArgument {
                    context: "缺少原始事件",
                })?,
        )?;
        #[cfg(feature = "performance-probe")]
        crate::performance::confirmed();
    }

    if let Some(del) = final_delegation {
        upsert_session_subagent_row(tx, item, &del)?;
    }
    Ok(true)
}

fn serialize_optional_json<T: serde::Serialize>(
    value: Option<&T>,
    err_context: &'static str,
) -> Result<Option<String>, TranscriptError> {
    match value {
        Some(inner) => {
            serde_json::to_string(inner)
                .map(Some)
                .map_err(|_| TranscriptError::InvalidArgument {
                    context: err_context,
                })
        }
        None => Ok(None),
    }
}

fn upsert_session_subagent_row(
    tx: &rusqlite::Transaction<'_>,
    item: &PendingAnchor,
    del: &SubagentDelegationPayload,
) -> Result<(), TranscriptError> {
    let status_str = enum_to_snake_str(&del.status);
    let parent_id = if del.parent_session_id.trim().is_empty() {
        item.root_session_id.as_str()
    } else {
        del.parent_session_id.as_str()
    };
    let updated_at_ms = now_unix_ms();
    tx.execute(
        "INSERT INTO session_subagents (
            root_session_id, generation, delegation_id, subagent_session_id,
            parent_session_id, parent_anchor_seq, parent_turn_index,
            parent_tool_call_id, title, status, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(root_session_id, generation, delegation_id) DO UPDATE SET
            subagent_session_id = excluded.subagent_session_id,
            parent_session_id = excluded.parent_session_id,
            parent_anchor_seq = excluded.parent_anchor_seq,
            parent_turn_index = excluded.parent_turn_index,
            parent_tool_call_id = COALESCE(excluded.parent_tool_call_id, session_subagents.parent_tool_call_id),
            title = excluded.title,
            status = excluded.status,
            updated_at_ms = excluded.updated_at_ms",
        params![
            item.root_session_id,
            item.generation_token,
            del.delegation_id,
            del.subagent_session_id,
            parent_id,
            i64::try_from(item.anchor_seq).unwrap_or(i64::MAX),
            i64::from(item.turn_index),
            del.parent_tool_call_id,
            del.title,
            status_str,
            updated_at_ms,
        ],
    )
    .map_err(|err| TranscriptError::sqlite("写入 session_subagents 侧表", err))?;
    Ok(())
}

fn upsert_session_watermark(
    tx: &rusqlite::Transaction<'_>,
    sid: &str,
    gen_tok: &str,
    seq: u64,
    gap_snapshot: &HashMap<String, WriteFailure>,
    now_ms: i64,
) -> Result<(), TranscriptError> {
    let mem_gap = i64::from(u8::from(
        gap_snapshot.get(sid).map(|g| g.generation.as_str()) == Some(gen_tok),
    ));
    let prev: Option<(String, i64, i64)> = tx
        .query_row(
            "SELECT generation, last_event_seq, has_write_gap FROM transcript_sessions
             WHERE root_session_id = ?1",
            params![sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询会话水位", err))?;

    let (final_seq, final_gap) = match prev {
        Some((old_gen, old_seq, old_gap)) if old_gen == gen_tok => (
            seq.max(u64::try_from(old_seq).unwrap_or(0)),
            i64::from(old_gap != 0 || mem_gap != 0),
        ),
        _ => (seq, mem_gap),
    };

    tx.execute(
        "INSERT INTO transcript_sessions (root_session_id, generation, last_event_seq, has_write_gap, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(root_session_id) DO UPDATE SET
           generation = excluded.generation,
           last_event_seq = excluded.last_event_seq,
           has_write_gap = excluded.has_write_gap,
           updated_at_ms = excluded.updated_at_ms",
        params![
            sid,
            gen_tok,
            i64::try_from(final_seq).unwrap_or(i64::MAX),
            final_gap,
            now_ms,
        ],
    )
    .map_err(|err| TranscriptError::sqlite("更新 transcript_sessions 水位", err))?;
    Ok(())
}

fn enum_to_snake_str<T: serde::Serialize>(val: &T) -> String {
    serde_json::to_string(val)
        .unwrap_or_else(|_| String::from("\"unknown\""))
        .trim_matches('"')
        .to_owned()
}

fn exec_mark_active(conn: &Connection, root_session_id: &str) -> Result<(), TranscriptError> {
    let now_ms = now_unix_ms();
    conn.execute(
        "INSERT INTO active_dirty_sessions (root_session_id, marked_at_ms)
         VALUES (?1, ?2)
         ON CONFLICT(root_session_id) DO UPDATE SET marked_at_ms = excluded.marked_at_ms",
        params![root_session_id, now_ms],
    )
    .map_err(|err| TranscriptError::sqlite("登记 active_dirty_sessions", err))?;
    Ok(())
}

fn exec_flush_session_clean(
    ctx: &mut WriterLoopContext,
    root_session_id: &str,
) -> Result<(), TranscriptError> {
    let now_ms = now_unix_ms();
    let gap_gen = ctx
        .gap_sessions
        .lock()
        .ok()
        .and_then(|g| g.get(root_session_id).cloned());
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启清理脏表事务", err))?;
    if let Some(gen_tok) = gap_gen {
        gen_tok
            .persist(&tx, root_session_id, now_ms)
            .map_err(|err| TranscriptError::sqlite("持久化写入缺口", err))?;
        if gen_tok.accepted_failure {
            tx.commit()
                .map_err(|e| TranscriptError::sqlite("保留脏态", e))?;
            return Err(TranscriptError::DrainIncomplete {
                first_seq: gen_tok.seq.0,
                last_seq: gen_tok.seq.1,
            });
        }
    }
    points::close(&tx, root_session_id)?;
    tx.execute(
        "DELETE FROM active_dirty_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("移除 active_dirty_sessions", err))?;
    ctx.close_state
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| TranscriptError::StoreClosed)?;
    let result = tx
        .commit()
        .map_err(|err| TranscriptError::sqlite("提交清理脏表事务", err));
    ctx.close_state
        .compare_exchange(1, 0, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| TranscriptError::StoreClosed)?;
    result
}

fn exec_shutdown_clean(ctx: &mut WriterLoopContext) -> Result<(), TranscriptError> {
    persist_failures(ctx)?;
    retry_gc(&mut ctx.conn, &ctx.blobs_dir)?;
    if let Some(gap) = ctx
        .gap_sessions
        .lock()
        .map_err(|_| TranscriptError::StoreClosed)?
        .values()
        .find(|g| g.accepted_failure)
    {
        return Err(TranscriptError::DrainIncomplete {
            first_seq: gap.seq.0,
            last_seq: gap.seq.1,
        });
    }
    Ok(())
}

fn confirm_publication(dir: &Path, id: &str) {
    if validate_blob_id(id).is_ok() {
        let _ = std::fs::remove_file(
            dir.join(format!("{}{id}", crate::blob::SINGLE_PUBLISH_MARKER_PREFIX)),
        );
    }
}

fn enqueue_unregistered_blob_for_gc(
    conn: &mut Connection,
    id: &str,
    context: &'static str,
) -> Result<(), TranscriptError> {
    // 若提交已完成或同内容已重新登记，不产生删除意图；待回收队列执行时还会再次在写事务内复核引用。
    conn.execute(
        "INSERT OR IGNORE INTO pending_blob_gc(blob_id)
        SELECT ?1 WHERE NOT EXISTS(SELECT 1 FROM blobs WHERE blob_id=?1)",
        [id],
    )
    .map_err(|e| TranscriptError::sqlite(context, e))?;
    Ok(())
}

/// 解析新版 `.publishing.batch.*` 清单：返回 `(提取出的合法 blob_id 列表, 清单是否结构完整可安全移除)`。
fn parse_v1_batch_marker(raw: &[u8]) -> (Vec<String>, bool) {
    let mut ids = Vec::new();
    let complete = std::str::from_utf8(raw).is_ok_and(|text| {
        if !text.ends_with('\n') {
            return false;
        }
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() < 3
            || lines.first().copied() != Some(crate::blob::BATCH_PUBLISH_MARKER_HEADER)
            || lines.last().copied() != Some(crate::blob::BATCH_PUBLISH_MARKER_FOOTER)
        {
            return false;
        }
        let body = &lines[1..lines.len() - 1];
        if body.is_empty() || body.iter().any(|line| validate_blob_id(line).is_err()) {
            return false;
        }
        ids.extend(body.iter().map(|s| (*s).to_owned()));
        true
    });
    if complete {
        return (ids, true);
    }
    // 损坏、截断或含非 UTF-8 字节时仅对完整以 `\n` 结尾的合法 ID 行对账，绝不消费无换行截断尾段或盲删损坏标记。
    if let Some(last_nl) = raw.iter().rposition(|&b| b == b'\n') {
        for line in raw[..last_nl].split(|&b| b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Ok(s) = std::str::from_utf8(line)
                && validate_blob_id(s).is_ok()
            {
                ids.push(s.to_owned());
            }
        }
    }
    (ids, false)
}

/// 解析兼容的第一批旧版 `.publishing-batch-<pid>-<seq>` 非空清单。
fn parse_legacy_batch_marker(raw: &[u8]) -> (Vec<String>, bool) {
    let mut ids = Vec::new();
    let complete = std::str::from_utf8(raw).is_ok_and(|text| {
        if text.is_empty() || !text.ends_with('\n') {
            return false;
        }
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() || lines.iter().any(|line| validate_blob_id(line).is_err()) {
            return false;
        }
        ids.extend(lines.iter().map(|s| (*s).to_owned()));
        true
    });
    if complete {
        return (ids, true);
    }
    if let Some(last_nl) = raw.iter().rposition(|&b| b == b'\n') {
        for line in raw[..last_nl].split(|&b| b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Ok(s) = std::str::from_utf8(line)
                && validate_blob_id(s).is_ok()
            {
                ids.push(s.to_owned());
            }
        }
    }
    (ids, false)
}

fn recover_publications(conn: &mut Connection, dir: &Path) -> Result<(), TranscriptError> {
    let entries = std::fs::read_dir(dir).map_err(|e| TranscriptError::io("枚举发布标记", e))?;
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        // 使用 symlink_metadata 检查普通文件，绝不跟随符号链接或操作子目录。
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }

        // 1. 新版命名空间完全隔离的批量发布标记：`.publishing.batch.<pid>.<seq>`。
        if name.starts_with(crate::blob::BATCH_PUBLISH_MARKER_PREFIX) {
            let Ok(raw) = std::fs::read(&path) else {
                continue;
            };
            let (ids, complete) = parse_v1_batch_marker(&raw);
            for id in &ids {
                enqueue_unregistered_blob_for_gc(conn, id, "恢复批量发布记录")?;
            }
            if complete {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }

        let Some(rest) = name.strip_prefix(crate::blob::SINGLE_PUBLISH_MARKER_PREFIX) else {
            continue;
        };

        // 2. 零字节单件发布标记优先识别（覆盖所有合法外部 ID，包括以 `batch-` 开头的合法单件 ID）。
        if meta.len() == 0 {
            if validate_blob_id(rest).is_ok() {
                enqueue_unregistered_blob_for_gc(conn, rest, "恢复发布记录")?;
                confirm_publication(dir, rest);
            }
            continue;
        }

        // 3. 兼容第一批遗留的非空旧批量标记：`.publishing-batch-<pid>-<seq>`。
        if let Some(legacy_suffix) =
            name.strip_prefix(crate::blob::LEGACY_BATCH_PUBLISH_MARKER_PREFIX)
            && crate::blob::is_legacy_batch_marker_suffix(legacy_suffix)
        {
            let Ok(raw) = std::fs::read(&path) else {
                continue;
            };
            let (ids, complete) = parse_legacy_batch_marker(&raw);
            for id in &ids {
                enqueue_unregistered_blob_for_gc(conn, id, "恢复兼容批量发布记录")?;
            }
            if complete {
                let _ = std::fs::remove_file(&path);
            }
        }
        // 其余非空或格式异常的 `.publishing-*` 文件保持保守策略：不误删已登记对象，也不静默销毁异常标记。
    }
    Ok(())
}

fn retry_gc(conn: &mut Connection, dir: &Path) -> Result<(), TranscriptError> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| TranscriptError::sqlite("复核对象回收", e))?;
    {
        let mut stmt=tx.prepare("SELECT blob_id FROM pending_blob_gc WHERE NOT EXISTS (SELECT 1 FROM blobs b WHERE b.blob_id=pending_blob_gc.blob_id) AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id=pending_blob_gc.blob_id) AND NOT EXISTS (SELECT 1 FROM history_segments h WHERE h.blob_id=pending_blob_gc.blob_id)")
            .map_err(|e|TranscriptError::sqlite("复核对象引用",e))?;
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(|e| TranscriptError::sqlite("列出待回收对象", e))?;
        for id in ids {
            if remove_blob_file(dir, &id).is_ok() {
                tx.execute("DELETE FROM pending_blob_gc WHERE blob_id=?1", [id])
                    .map_err(|e| TranscriptError::sqlite("确认对象回收", e))?;
            }
        }
    }
    tx.commit()
        .map_err(|e| TranscriptError::sqlite("提交对象回收", e))
}

fn exec_put_blob(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    root_session_id: Option<&str>,
    media_type: &str,
    bytes: &[u8],
    expires_at_ms: Option<i64>,
) -> Result<StoredBlobMeta, TranscriptError> {
    let is_ephemeral = expires_at_ms.is_some();
    if is_reserved_internal_blob_id(blob_id) {
        return Err(TranscriptError::InvalidBlobId);
    }
    let existing=ctx.conn.query_row("SELECT storage_kind='attachment' AND is_ephemeral=0 AND compression='none' AND media_type=?2 AND sha256_hex=?3 AND raw_byte_len=?4 FROM blobs WHERE blob_id=?1",params![blob_id,media_type,sha256_hex(bytes),i64::try_from(bytes.len()).unwrap_or(i64::MAX)],|r|r.get::<_,bool>(0)).optional().map_err(|e|TranscriptError::sqlite("核对附件",e))?;
    let (sha256_hex, byte_len) = if let Some(matches) = existing {
        if is_ephemeral
            || !matches
            || read_blob_slice(&ctx.blobs_dir, blob_id, 0, bytes.len().saturating_add(1))? != bytes
        {
            return Err(TranscriptError::BlobConflict {
                blob_id: blob_id.to_owned(),
            });
        }
        (
            sha256_hex(bytes),
            u64::try_from(bytes.len()).unwrap_or(u64::MAX),
        )
    } else {
        write_blob_atomic(&ctx.blobs_dir, blob_id, bytes)?
    };
    let now_ms = now_unix_ms();
    let byte_len_i64 = i64::try_from(byte_len).unwrap_or(i64::MAX);

    let db_res = (|| -> Result<(), TranscriptError> {
        let tx = ctx
            .conn
            .transaction()
            .map_err(|err| TranscriptError::sqlite("开启写入 Blob 事务", err))?;
        tx.execute(
            "INSERT INTO blobs (
                blob_id, root_session_id, media_type, byte_len, sha256_hex,
                is_ephemeral, expires_at_ms, created_at_ms, owner_client_id,
                compression, raw_byte_len, storage_kind
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, 'none', ?4, 'attachment')
             ON CONFLICT(blob_id) DO NOTHING",
            params![
                blob_id,
                root_session_id,
                media_type,
                byte_len_i64,
                sha256_hex,
                i64::from(u8::from(is_ephemeral)),
                expires_at_ms,
                now_ms,
            ],
        )
        .map_err(|err| TranscriptError::sqlite("写入 Blob 元数据", err))?;

        if !is_ephemeral
            && let Some(sid) = root_session_id
            && !sid.trim().is_empty()
        {
            tx.execute(
                "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
                 VALUES (?1, ?2, ?3)",
                params![sid, blob_id, now_ms],
            )
            .map_err(|err| TranscriptError::sqlite("登记 Blob 会话引用", err))?;
        }
        tx.commit()
            .map_err(|err| TranscriptError::sqlite("提交写入 Blob 事务", err))?;
        Ok(())
    })();

    if let Err(err) = db_res {
        if existing.is_none() {
            let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        }
        return Err(err);
    }

    confirm_publication(&ctx.blobs_dir, blob_id);
    Ok(StoredBlobMeta {
        blob_id: blob_id.to_owned(),
        root_session_id: root_session_id.map(str::to_owned),
        media_type: media_type.to_owned(),
        byte_len,
        sha256_hex,
        is_ephemeral,
        expires_at_ms,
        owner_client_id: None,
    })
}

fn exec_stage_ephemeral_blob(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    owner_client_id: &str,
    media_type: &str,
    bytes: &[u8],
    expires_at_ms: i64,
    scope: Option<LeaseScope>,
) -> Result<StoredBlobMeta, TranscriptError> {
    if is_reserved_internal_blob_id(blob_id) {
        return Err(TranscriptError::InvalidBlobId);
    }
    if bytes.len() > ctx.config.max_ephemeral_blob_bytes {
        return Err(TranscriptError::PayloadTooLarge {
            byte_len: bytes.len(),
            limit_bytes: ctx.config.max_ephemeral_blob_bytes,
        });
    }
    // 封存可能发生在入队之后。通过这里后，清理只能在本次写入结束后执行。
    if scope.as_ref().is_some_and(|s| s.end.get().is_some()) {
        return Err(TranscriptError::BlobLeaseError {
            context: "临时 Blob 租约已结束",
        });
    }
    #[cfg(any(test, feature = "test-support"))]
    lease_probe::pause_writer(scope.as_ref())?;

    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启暂存临时 Blob 事务", err))?;

    // 在改写磁盘文件前先检查库内是否已存在冲突记录，严禁覆写他人暂存或已转正持久 Blob。
    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM blobs WHERE blob_id = ?1 LIMIT 1",
            params![blob_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("检查 Blob 冲突", err))?;
    if exists.is_some() {
        return Err(TranscriptError::BlobConflict {
            blob_id: blob_id.to_owned(),
        });
    }

    let (sha256_hex, byte_len) = write_blob_atomic(&ctx.blobs_dir, blob_id, bytes)?;
    let now_ms = now_unix_ms();
    let byte_len_i64 = i64::try_from(byte_len).unwrap_or(i64::MAX);

    let insert_res = tx.execute(
        "INSERT INTO blobs (
            blob_id, root_session_id, media_type, byte_len, sha256_hex,
            is_ephemeral, expires_at_ms, created_at_ms, owner_client_id,
            compression, raw_byte_len, storage_kind
         )
         VALUES (?1, NULL, ?2, ?3, ?4, 1, ?5, ?6, ?7, 'none', ?3, 'attachment')",
        params![
            blob_id,
            media_type,
            byte_len_i64,
            sha256_hex,
            expires_at_ms,
            now_ms,
            owner_client_id,
        ],
    );
    if let Err(err) = insert_res {
        let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        return Err(TranscriptError::sqlite("写入临时 Blob 元数据", err));
    }
    if let Err(err) = tx.commit() {
        let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        return Err(TranscriptError::sqlite("提交临时 Blob 暂存事务", err));
    }

    if let Some(scope) = scope {
        ctx.lease_tags.insert(blob_id.to_owned(), scope.end);
    }
    confirm_publication(&ctx.blobs_dir, blob_id);
    Ok(StoredBlobMeta {
        blob_id: blob_id.to_owned(),
        root_session_id: None,
        media_type: media_type.to_owned(),
        byte_len,
        sha256_hex,
        is_ephemeral: true,
        expires_at_ms: Some(expires_at_ms),
        owner_client_id: Some(owner_client_id.to_owned()),
    })
}

struct ClaimCandidateRow {
    media_type: String,
    byte_len_i64: i64,
    sha256_hex: String,
    is_ephemeral: i64,
    expires_at_ms: Option<i64>,
    owner_client_id: Option<String>,
}

fn exec_claim_for_session(
    ctx: &mut WriterLoopContext,
    blob_ids: &[String],
    root_session_id: &str,
    owner_client_id: &str,
    clock: &ClaimClock,
    scope: Option<&LeaseScope>,
) -> claim::Reply {
    #[cfg(any(test, feature = "test-support"))]
    clock.mark(Step::Received);
    if !clock.active() {
        return Ok(None);
    }
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启转正临时 Blob 事务", err))?;

    let now_ms = clock.now_ms(false)?;
    let mut first_expiry = i64::MAX;
    let mut metas = Vec::with_capacity(blob_ids.len());
    for blob_id in blob_ids {
        let row: Option<ClaimCandidateRow> = tx
            .query_row(
                "SELECT media_type, byte_len, sha256_hex, is_ephemeral, expires_at_ms, owner_client_id
                 FROM blobs WHERE blob_id = ?1",
                params![blob_id],
                |r| {
                    Ok(ClaimCandidateRow {
                        media_type: r.get(0)?,
                        byte_len_i64: r.get(1)?,
                        sha256_hex: r.get(2)?,
                        is_ephemeral: r.get(3)?,
                        expires_at_ms: r.get(4)?,
                        owner_client_id: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|err| TranscriptError::sqlite("查询待转正 Blob 元数据", err))?;

        let Some(candidate) = row else {
            return Err(TranscriptError::BlobNotFound);
        };
        if candidate.is_ephemeral == 0 {
            return Err(TranscriptError::BlobLeaseError {
                context: "目标 Blob 已转正，不能重复认领",
            });
        }
        if candidate.owner_client_id.as_deref() != Some(owner_client_id)
            || !LeaseScope::permits(scope, ctx.lease_tags.get(blob_id))
        {
            return Err(TranscriptError::BlobLeaseError {
                context: "无权认领非本客户端暂存的临时 Blob",
            });
        }
        let expiry = candidate.expires_at_ms.filter(|t| *t > now_ms).ok_or(
            TranscriptError::BlobLeaseError {
                context: "临时 Blob 租约已过期",
            },
        )?;
        first_expiry = first_expiry.min(expiry);
        let disk_path = blob_file_path(&ctx.blobs_dir, blob_id)?;
        if !disk_path.is_file() {
            return Err(TranscriptError::BlobNotFound);
        }

        metas.push(StoredBlobMeta {
            blob_id: blob_id.clone(),
            root_session_id: Some(root_session_id.to_owned()),
            media_type: candidate.media_type,
            byte_len: u64::try_from(candidate.byte_len_i64).unwrap_or(0),
            sha256_hex: candidate.sha256_hex,
            is_ephemeral: false,
            expires_at_ms: None,
            owner_client_id: candidate.owner_client_id,
        });
    }

    #[cfg(any(test, feature = "test-support"))]
    clock.mark(Step::Checked);
    for meta in &metas {
        let updated = tx
            .execute(
                "UPDATE blobs
                 SET root_session_id = ?1, is_ephemeral = 0, expires_at_ms = NULL
                 WHERE blob_id = ?2 AND is_ephemeral = 1 AND owner_client_id = ?3 AND expires_at_ms > ?4",
                params![root_session_id, meta.blob_id, owner_client_id, now_ms],
            )
            .map_err(|err| TranscriptError::sqlite("更新转正 Blob 状态", err))?;
        if updated != 1 {
            return Err(TranscriptError::BlobLeaseError {
                context: "转正临时 Blob 状态变更冲突",
            });
        }
        tx.execute(
            "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
             VALUES (?1, ?2, ?3)",
            params![root_session_id, meta.blob_id, now_ms],
        )
        .map_err(|err| TranscriptError::sqlite("登记转正 Blob 会话引用", err))?;
    }

    let committed = commit_claim(clock, tx, first_expiry, metas)?;
    if committed.is_some() {
        for id in blob_ids {
            ctx.lease_tags.remove(id);
        }
    }
    Ok(committed)
}

fn commit_claim(
    clock: &ClaimClock,
    tx: rusqlite::Transaction<'_>,
    first_expiry: i64,
    metas: Vec<StoredBlobMeta>,
) -> claim::Reply {
    #[cfg(any(test, feature = "test-support"))]
    clock.mark(Step::Prepared);
    if !clock.try_commit(first_expiry)? {
        return Ok(None);
    }
    #[cfg(any(test, feature = "test-support"))]
    clock.mark(Step::Won);
    tx.commit().map_err(|err| {
        #[cfg(any(test, feature = "test-support"))]
        clock.mark(Step::CommitFailed);
        TranscriptError::sqlite("提交转正临时 Blob 事务", err)
    })?;
    #[cfg(any(test, feature = "test-support"))]
    clock.mark(Step::Committed);
    Ok(Some(metas))
}

fn exec_release_ephemeral(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    owner_client_id: &str,
    scope: Option<&LeaseScope>,
) -> Result<(), TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启释放临时 Blob 事务", err))?;

    let row: Option<(i64, Option<String>)> = tx
        .query_row(
            "SELECT is_ephemeral, owner_client_id FROM blobs WHERE blob_id = ?1",
            params![blob_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询待释放 Blob", err))?;

    let Some((is_eph, row_owner)) = row else {
        return Ok(());
    };
    if is_eph == 0 {
        return Err(TranscriptError::BlobLeaseError {
            context: "已转正持久 Blob 禁止释放",
        });
    }
    if row_owner.as_deref() != Some(owner_client_id)
        || !LeaseScope::permits(scope, ctx.lease_tags.get(blob_id))
    {
        return Err(TranscriptError::BlobLeaseError {
            context: "无权释放非本客户端暂存的临时 Blob",
        });
    }

    delete_leases(&tx, [blob_id], owner_client_id)?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交释放临时 Blob 事务", err))?;

    ctx.lease_tags.remove(blob_id);
    remove_blob_file(&ctx.blobs_dir, blob_id)
}

fn delete_leases<'a>(
    tx: &rusqlite::Transaction<'_>,
    ids: impl IntoIterator<Item = &'a str>,
    owner_client_id: &str,
) -> Result<(), TranscriptError> {
    let mut stmt = tx
        .prepare(
            "DELETE FROM blobs WHERE blob_id = ?1 AND is_ephemeral = 1 AND owner_client_id = ?2
             AND NOT EXISTS (SELECT 1 FROM session_blob_refs WHERE blob_id = ?1)",
        )
        .map_err(|err| TranscriptError::sqlite("准备删除临时 Blob 元数据", err))?;
    for id in ids {
        let deleted = stmt
            .execute(params![id, owner_client_id])
            .map_err(|err| TranscriptError::sqlite("删除临时 Blob 元数据", err))?;
        if deleted != 1 {
            return Err(TranscriptError::BlobLeaseError {
                context: "释放临时 Blob 状态变更冲突",
            });
        }
    }
    Ok(())
}

fn exec_release_owner_leases(
    ctx: &mut WriterLoopContext,
    owner_client_id: &str,
    scope: Option<&LeaseScope>,
) -> Result<usize, TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启批量清理归属租约事务", err))?;

    let mut ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT blob_id FROM blobs WHERE is_ephemeral = 1 AND owner_client_id = ?1")
            .map_err(|err| TranscriptError::sqlite("查询归属临时 Blob", err))?;
        let rows = stmt
            .query_map(params![owner_client_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历归属临时 Blob", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取归属临时 Blob ID", err))?
    };

    ids.retain(|id| LeaseScope::permits(scope, ctx.lease_tags.get(id)));
    #[cfg(any(test, feature = "test-support"))]
    lease_probe::pause_writer(scope)?;
    delete_leases(&tx, ids.iter().map(String::as_str), owner_client_id)?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交批量清理归属租约事务", err))?;

    Ok(remove_committed_leases(ctx, &ids))
}

// 删除记录时触发器已登记待回收对象。即使删除文件失败，旧租约也已结束。
fn remove_committed_leases(ctx: &mut WriterLoopContext, ids: &[String]) -> usize {
    let mut deleted = 0_usize;
    for id in ids {
        ctx.lease_tags.remove(id);
        if validate_blob_id(id).is_ok() && remove_blob_file(&ctx.blobs_dir, id).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

fn exec_purge_expired_blobs(
    ctx: &mut WriterLoopContext,
    now_ms: i64,
) -> Result<usize, TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启清理过期 Blob 事务", err))?;
    let ids: Vec<String> = {
        let mut stmt = tx
            .prepare(
                "SELECT blob_id FROM blobs
                 WHERE is_ephemeral = 1 AND expires_at_ms IS NOT NULL AND expires_at_ms <= ?1",
            )
            .map_err(|err| TranscriptError::sqlite("查询过期 Blob", err))?;
        let rows = stmt
            .query_map(params![now_ms], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历过期 Blob", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取过期 Blob ID", err))?
    };

    tx.execute(
        "DELETE FROM blobs
         WHERE is_ephemeral = 1 AND expires_at_ms IS NOT NULL AND expires_at_ms <= ?1",
        params![now_ms],
    )
    .map_err(|err| TranscriptError::sqlite("删除过期 Blob 元数据", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交过期 Blob 清理", err))?;

    let deleted_count = remove_committed_leases(ctx, &ids);
    let tmp_removed = remove_stale_orphan_tmps(&ctx.blobs_dir, now_ms, ctx.config.orphan_tmp_grace);
    Ok(deleted_count + tmp_removed)
}

fn exec_put_session_readonly_blob(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    root_session_id: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<StoredBlobMeta, TranscriptError> {
    let calc_sha = sha256_hex(bytes);
    let raw_len = u64::try_from(bytes.len()).map_err(|_| TranscriptError::InvalidArgument {
        context: "Blob 长度超出 u64 范围",
    })?;
    let raw_len_i64 = i64::try_from(raw_len).unwrap_or(i64::MAX);
    let now_ms = now_unix_ms();

    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启只读受管 Diff Blob 事务", err))?;

    let existing: Option<(i64, String, String, String, i64)> = tx
        .query_row(
            "SELECT is_ephemeral, storage_kind, compression, sha256_hex, raw_byte_len
             FROM blobs WHERE blob_id = ?1",
            params![blob_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询只读 Diff Blob 元数据", err))?;

    let disk_path = blob_file_path(&ctx.blobs_dir, blob_id)?;
    let existed_on_disk = disk_path.is_file();

    let need_write = match existing {
        Some((is_eph, sk, comp, sha, rlen)) => {
            if is_eph != 0 || sk != "diff" || sha != calc_sha || rlen != raw_len_i64 {
                return Err(TranscriptError::BlobConflict {
                    blob_id: blob_id.to_owned(),
                });
            }
            !(existed_on_disk && comp == "none")
        }
        None => true,
    };

    let mut wrote_new_file = false;
    if need_write {
        let (_, disk_len) = write_blob_atomic(&ctx.blobs_dir, blob_id, bytes)?;
        wrote_new_file = !existed_on_disk;
        let disk_len_i64 = i64::try_from(disk_len).unwrap_or(i64::MAX);
        if let Err(err) = tx.execute(
            "INSERT INTO blobs (
                blob_id, root_session_id, media_type, byte_len, sha256_hex,
                is_ephemeral, expires_at_ms, created_at_ms, owner_client_id,
                compression, raw_byte_len, storage_kind
             )
             VALUES (?1, NULL, ?2, ?3, ?4, 0, NULL, ?5, NULL, 'none', ?6, 'diff')
             ON CONFLICT(blob_id) DO UPDATE SET
                root_session_id = NULL,
                media_type = excluded.media_type,
                byte_len = excluded.byte_len,
                sha256_hex = excluded.sha256_hex,
                is_ephemeral = 0,
                expires_at_ms = NULL,
                owner_client_id = NULL,
                compression = 'none',
                raw_byte_len = excluded.raw_byte_len,
                storage_kind = 'diff'",
            params![
                blob_id,
                media_type,
                disk_len_i64,
                calc_sha,
                now_ms,
                raw_len_i64,
            ],
        ) {
            if wrote_new_file {
                let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
            }
            return Err(TranscriptError::sqlite("写入只读 Diff Blob 元数据", err));
        }
    }

    if let Err(err) = tx.execute(
        "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
         VALUES (?1, ?2, ?3)",
        params![root_session_id, blob_id, now_ms],
    ) {
        if wrote_new_file {
            let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        }
        return Err(TranscriptError::sqlite("登记只读 Diff Blob 会话引用", err));
    }

    if let Err(err) = tx.commit() {
        if wrote_new_file {
            let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        }
        return Err(TranscriptError::sqlite("提交只读 Diff Blob 事务", err));
    }

    confirm_publication(&ctx.blobs_dir, blob_id);
    Ok(StoredBlobMeta {
        blob_id: blob_id.to_owned(),
        root_session_id: None,
        media_type: media_type.to_owned(),
        byte_len: raw_len,
        sha256_hex: calc_sha,
        is_ephemeral: false,
        expires_at_ms: None,
        owner_client_id: None,
    })
}

fn exec_record_turn_anchor(
    ctx: &mut WriterLoopContext,
    root_session_id: &str,
    generation: TimelineGeneration,
    turn_index: u32,
    native_turn_id: &str,
) -> Result<(), TranscriptError> {
    let gen_token = generation.encode_token();
    ctx.conn
        .execute(
            "INSERT INTO session_turn_anchors (
                root_session_id, generation, turn_index, native_turn_id
             ) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(root_session_id, generation, turn_index) DO UPDATE SET
                native_turn_id = excluded.native_turn_id",
            params![
                root_session_id,
                gen_token,
                i64::from(turn_index),
                native_turn_id
            ],
        )
        .map_err(|err| TranscriptError::sqlite("写入 session_turn_anchors", err))?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn exec_revert_session_turns(
    ctx: &mut WriterLoopContext,
    root_session_id: &str,
    new_generation: TimelineGeneration,
    before_turn_index: u32,
) -> Result<RevertSnapshotReport, TranscriptError> {
    let new_gen_tok = new_generation.encode_token();
    let cutoff = i64::from(before_turn_index);
    let now_ms = now_unix_ms();

    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启历史回退裁剪事务", err))?;

    let old_gen_opt: Option<String> = tx
        .query_row(
            "SELECT generation FROM transcript_sessions WHERE root_session_id = ?1",
            params![root_session_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询当前代际", err))?;

    let mut inherited = false;
    if let Some(old_gen) = old_gen_opt {
        if let Some(gap) = ctx
            .gap_sessions
            .lock()
            .map_err(|_| TranscriptError::StoreClosed)?
            .get(root_session_id)
            .cloned()
            .filter(|v| v.generation == old_gen)
        {
            gap.persist(&tx, root_session_id, now_ms)
                .map_err(|e| TranscriptError::sqlite("回退前记录缺口", e))?;
        }
        gaps::map_turns(&tx, root_session_id, &old_gen)
            .map_err(|e| TranscriptError::sqlite("追溯委派根轮", e))?;
        inherited = gaps::inherit(&tx, root_session_id, &old_gen, &new_gen_tok, cutoff)
            .map_err(|e| TranscriptError::sqlite("回退继承缺口", e))?;
        if old_gen == new_gen_tok {
            tx.execute(
                "DELETE FROM transcript_events
                 WHERE root_session_id = ?1 AND generation = ?2 AND anchor_seq NOT IN (SELECT anchor FROM revert_root_turns WHERE root_turn < ?3)",
                params![root_session_id, old_gen, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("就地裁剪 transcript_events", err))?;
            tx.execute(
                "DELETE FROM session_subagents
                 WHERE root_session_id = ?1 AND generation = ?2 AND parent_anchor_seq NOT IN (SELECT anchor FROM revert_root_turns WHERE root_turn < ?3)",
                params![root_session_id, old_gen, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("就地裁剪 session_subagents", err))?;
            tx.execute(
                "DELETE FROM session_turn_anchors
                 WHERE root_session_id = ?1 AND generation = ?2 AND turn_index >= ?3",
                params![root_session_id, old_gen, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("就地裁剪 session_turn_anchors", err))?;
        } else {
            tx.execute(
                "INSERT INTO transcript_events (
                    root_session_id, generation, anchor_seq, event_seq, turn_index,
                    item_kind, merge_mode, is_complete, payload_json, approval_card_json,
                    subagent_session_id, delegation_json, payload_blob_id, payload_raw_bytes,
                    truncated_bytes, extracted_blobs_json, compacted_at_ms, file_diff_json, usage_json, created_at_ms
                 )
                 SELECT root_session_id, ?3, anchor_seq, event_seq, turn_index,
                        item_kind, merge_mode, is_complete, payload_json, approval_card_json,
                        subagent_session_id, delegation_json, payload_blob_id, payload_raw_bytes,
                        truncated_bytes, extracted_blobs_json, compacted_at_ms, file_diff_json, usage_json, created_at_ms
                 FROM transcript_events
                 WHERE root_session_id = ?1 AND generation = ?2 AND anchor_seq IN (SELECT anchor FROM revert_root_turns WHERE root_turn < ?4)",
                params![root_session_id, old_gen, new_gen_tok, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("迁移前缀 transcript_events", err))?;

            segments::originals::rebind_prefix(&tx, root_session_id, &old_gen, &new_gen_tok)?;
            tx.execute("UPDATE history_segments SET generation=?3 WHERE root_session_id=?1 AND generation=?2 AND anchor_seq IN (SELECT anchor_seq FROM transcript_events WHERE root_session_id=?1 AND generation=?3)",params![root_session_id,old_gen,new_gen_tok])
                .map_err(|e|TranscriptError::sqlite("迁移保留正文段",e))?;
            tx.execute(
                "INSERT INTO session_subagents (
                    root_session_id, generation, delegation_id, subagent_session_id,
                    parent_session_id, parent_anchor_seq, parent_turn_index,
                    parent_tool_call_id, title, status, updated_at_ms
                 )
                 SELECT root_session_id, ?3, delegation_id, subagent_session_id,
                        parent_session_id, parent_anchor_seq, parent_turn_index,
                        parent_tool_call_id, title, status, updated_at_ms
                 FROM session_subagents
                 WHERE root_session_id = ?1 AND generation = ?2 AND parent_anchor_seq IN (SELECT anchor FROM revert_root_turns WHERE root_turn < ?4)",
                params![root_session_id, old_gen, new_gen_tok, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("迁移前缀 session_subagents", err))?;

            tx.execute(
                "INSERT INTO session_turn_anchors (
                    root_session_id, generation, turn_index, native_turn_id
                 )
                 SELECT root_session_id, ?3, turn_index, native_turn_id
                 FROM session_turn_anchors
                 WHERE root_session_id = ?1 AND generation = ?2 AND turn_index < ?4",
                params![root_session_id, old_gen, new_gen_tok, cutoff],
            )
            .map_err(|err| TranscriptError::sqlite("迁移前缀 session_turn_anchors", err))?;

            tx.execute(
                "DELETE FROM transcript_events WHERE root_session_id = ?1 AND generation != ?2",
                params![root_session_id, new_gen_tok],
            )
            .map_err(|err| TranscriptError::sqlite("清理旧代际 transcript_events", err))?;
            tx.execute(
                "DELETE FROM session_subagents WHERE root_session_id = ?1 AND generation != ?2",
                params![root_session_id, new_gen_tok],
            )
            .map_err(|err| TranscriptError::sqlite("清理旧代际 session_subagents", err))?;
            tx.execute(
                "DELETE FROM session_turn_anchors WHERE root_session_id = ?1 AND generation != ?2",
                params![root_session_id, new_gen_tok],
            )
            .map_err(|err| TranscriptError::sqlite("清理旧代际 session_turn_anchors", err))?;
        }
    }

    let max_seq_i64: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(event_seq), 0) FROM transcript_events
             WHERE root_session_id = ?1 AND generation = ?2",
            params![root_session_id, new_gen_tok],
            |r| r.get(0),
        )
        .map_err(|err| TranscriptError::sqlite("计算新代际水位", err))?;
    let last_event_seq = u64::try_from(max_seq_i64).unwrap_or(0);

    tx.execute(
        "INSERT INTO transcript_sessions (
            root_session_id, generation, last_event_seq, has_write_gap, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?5, ?4)
         ON CONFLICT(root_session_id) DO UPDATE SET
            generation = excluded.generation,
            last_event_seq = excluded.last_event_seq,
            has_write_gap = excluded.has_write_gap,
            updated_at_ms = excluded.updated_at_ms",
        params![root_session_id, new_gen_tok, max_seq_i64, now_ms, inherited],
    )
    .map_err(|err| TranscriptError::sqlite("更新回退后会话水位", err))?;
    tx.execute("INSERT OR IGNORE INTO transcript_recovery(root_session_id,generation,pair_id,watermark) VALUES(?1,?2,'legacy',?3)",
        params![root_session_id,new_gen_tok,max_seq_i64])
        .map_err(|e|TranscriptError::sqlite("补齐旧库回退凭据",e))?;
    points::close(&tx, root_session_id)?;

    tx.execute(
        "DELETE FROM active_dirty_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("清理回退后活跃脏标记", err))?;

    // 按精确并集重算该会话的 session_blob_refs，保留所有留存轮次外置对象与用户已认领上行附件。
    let mut keep_ids: HashSet<String> = HashSet::new();
    {
        let mut stmt=tx.prepare("SELECT DISTINCT blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2").map_err(|e|TranscriptError::sqlite("查询保留正文段",e))?;
        let ids = stmt
            .query_map(params![root_session_id, new_gen_tok], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|e| TranscriptError::sqlite("读取保留正文段", e))?;
        for id in ids {
            keep_ids.insert(id.map_err(|e| TranscriptError::sqlite("提取保留正文段", e))?);
        }
    }
    {
        let mut stmt = tx
            .prepare(
                "SELECT extracted_blobs_json, payload_blob_id, file_diff_json
                 FROM transcript_events
                 WHERE root_session_id = ?1 AND generation = ?2",
            )
            .map_err(|err| TranscriptError::sqlite("查询保留轮次 Blob 引用", err))?;
        let mut rows = stmt
            .query(params![root_session_id, new_gen_tok])
            .map_err(|err| TranscriptError::sqlite("遍历保留轮次 Blob 引用", err))?;
        while let Some(row) = rows
            .next()
            .map_err(|err| TranscriptError::sqlite("读取保留轮次 Blob 引用行", err))?
        {
            let ext_json: Option<String> = row
                .get(0)
                .map_err(|err| TranscriptError::sqlite("读取 extracted_blobs_json", err))?;
            for r in decode_extracted_blobs(ext_json.as_deref()) {
                keep_ids.insert(r.blob_id);
            }
            let payload_blob_id: Option<String> = row
                .get(1)
                .map_err(|err| TranscriptError::sqlite("读取 payload_blob_id", err))?;
            if let Some(id) = payload_blob_id
                && !id.trim().is_empty()
            {
                keep_ids.insert(id);
            }
            let diff_json: Option<String> = row
                .get(2)
                .map_err(|err| TranscriptError::sqlite("读取 file_diff_json", err))?;
            if let Some(raw_diff) = diff_json
                && let Ok(diff_payload) = serde_json::from_str::<FileDiffPayload>(&raw_diff)
            {
                for f in diff_payload.files {
                    if let Some(id) = f.diff_blob_id
                        && !id.trim().is_empty()
                    {
                        keep_ids.insert(id);
                    }
                }
            }
        }
    }
    {
        let mut stmt = tx
            .prepare(
                "SELECT blob_id FROM blobs
                 WHERE root_session_id = ?1 AND storage_kind = 'attachment' AND is_ephemeral = 0",
            )
            .map_err(|err| TranscriptError::sqlite("查询会话上行附件 Blob", err))?;
        let rows = stmt
            .query_map(params![root_session_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历会话上行附件 Blob", err))?;
        for row_res in rows {
            keep_ids
                .insert(row_res.map_err(|err| TranscriptError::sqlite("读取上行附件 ID", err))?);
        }
    }

    let old_refs: Vec<String> = {
        let mut stmt = tx
            .prepare(
                "SELECT blob_id FROM session_blob_refs WHERE root_session_id = ?1
                 UNION
                 SELECT blob_id FROM blobs WHERE root_session_id = ?1",
            )
            .map_err(|err| TranscriptError::sqlite("查询会话原有 Blob 引用", err))?;
        let rows = stmt
            .query_map(params![root_session_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历会话原有 Blob 引用", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取会话原有 Blob ID", err))?
    };

    for keep_id in &keep_ids {
        tx.execute(
            "INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
             VALUES (?1, ?2, ?3)",
            params![root_session_id, keep_id, now_ms],
        )
        .map_err(|err| TranscriptError::sqlite("补写保留 Blob 引用", err))?;
    }

    let mut files_to_remove = Vec::new();
    for blob_id in old_refs {
        if keep_ids.contains(&blob_id) {
            continue;
        }
        tx.execute(
            "DELETE FROM session_blob_refs WHERE root_session_id = ?1 AND blob_id = ?2",
            params![root_session_id, blob_id],
        )
        .map_err(|err| TranscriptError::sqlite("摘除被裁剪轮次 Blob 引用", err))?;
        tx.execute(
            "UPDATE blobs SET root_session_id = NULL
             WHERE blob_id = ?1 AND root_session_id = ?2 AND is_ephemeral = 0 AND storage_kind != 'attachment'",
            params![blob_id, root_session_id],
        )
        .map_err(|err| TranscriptError::sqlite("解除被裁剪非附件 Blob 归属", err))?;
        let deleted = tx
            .execute(
                "DELETE FROM blobs
                 WHERE blob_id = ?1
                   AND is_ephemeral = 0
                   AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id)
                   AND (root_session_id IS NULL OR root_session_id = ?2)",
                params![blob_id, root_session_id],
            )
            .map_err(|err| TranscriptError::sqlite("清理孤儿非共享 Blob", err))?;
        if deleted > 0 {
            files_to_remove.push(blob_id);
        }
    }

    let preserved_anchors: Vec<(u32, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT turn_index, native_turn_id
                 FROM session_turn_anchors
                 WHERE root_session_id = ?1 AND generation = ?2
                 ORDER BY turn_index ASC",
            )
            .map_err(|err| TranscriptError::sqlite("查询保留轮次锚点", err))?;
        let rows = stmt
            .query_map(params![root_session_id, new_gen_tok], |r| {
                let idx_i64: i64 = r.get(0)?;
                let native_id: String = r.get(1)?;
                Ok((u32::try_from(idx_i64).unwrap_or(0), native_id))
            })
            .map_err(|err| TranscriptError::sqlite("遍历保留轮次锚点", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取保留轮次锚点", err))?
    };

    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交历史回退裁剪事务", err))?;

    if let Ok(mut g) = ctx.gap_sessions.lock() {
        g.remove(root_session_id);
    }
    for id in &files_to_remove {
        if validate_blob_id(id).is_ok() {
            let _ = remove_blob_file(&ctx.blobs_dir, id);
        }
    }

    Ok(RevertSnapshotReport {
        last_event_seq,
        preserved_anchors,
    })
}

fn clear_session_markers(tx: &Connection, root_session_id: &str) -> Result<(), TranscriptError> {
    for sql in [
        "DELETE FROM transcript_recovery WHERE root_session_id=?1",
        "DELETE FROM gap_ranges WHERE root_session_id=?1",
    ] {
        tx.execute(sql, [root_session_id])
            .map_err(|e| TranscriptError::sqlite("清理恢复凭据", e))?;
    }
    Ok(())
}
fn exec_delete_session_hard(
    ctx: &mut WriterLoopContext,
    root_session_id: &str,
) -> Result<(), TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启硬删除事务", err))?;

    clear_session_markers(&tx, root_session_id)?;
    tx.execute(
        "DELETE FROM transcript_events WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 transcript_events", err))?;
    tx.execute(
        "DELETE FROM session_subagents WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 session_subagents", err))?;
    tx.execute(
        "DELETE FROM transcript_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 transcript_sessions", err))?;
    tx.execute(
        "DELETE FROM session_turn_anchors WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 session_turn_anchors", err))?;
    tx.execute(
        "DELETE FROM active_dirty_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 active_dirty_sessions", err))?;

    // 收集目标会话在 session_blob_refs 与旧兼容列 blobs.root_session_id 中的全部候选 Blob。
    let candidates: Vec<String> = {
        let mut stmt = tx
            .prepare(
                "SELECT blob_id FROM session_blob_refs WHERE root_session_id = ?1
                 UNION
                 SELECT blob_id FROM blobs WHERE root_session_id = ?1",
            )
            .map_err(|err| TranscriptError::sqlite("查询会话关联候选 Blob", err))?;
        let rows = stmt
            .query_map(params![root_session_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历会话关联候选 Blob", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取会话候选 Blob ID", err))?
    };

    tx.execute(
        "DELETE FROM session_blob_refs WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("移除 session_blob_refs 引用", err))?;
    tx.execute(
        "UPDATE blobs SET root_session_id = NULL WHERE root_session_id = ?1 AND is_ephemeral = 0",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("解除已删会话旧列归属", err))?;

    let mut files_to_remove = Vec::new();
    for blob_id in &candidates {
        let deleted_rows = tx
            .execute(
                "DELETE FROM blobs
                 WHERE blob_id = ?1
                   AND (
                     (is_ephemeral = 0 AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id))
                     OR (is_ephemeral = 1 AND root_session_id = ?2)
                   )",
                params![blob_id, root_session_id],
            )
            .map_err(|err| TranscriptError::sqlite("按引用归零条件删除 blobs", err))?;
        if deleted_rows > 0 {
            files_to_remove.push(blob_id.clone());
        }
    }

    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交硬删除事务", err))?;

    if let Ok(mut g) = ctx.gap_sessions.lock() {
        g.remove(root_session_id);
    }
    for id in &files_to_remove {
        if validate_blob_id(id).is_ok() {
            let _ = remove_blob_file(&ctx.blobs_dir, id);
        }
    }
    // 触发增量空间回收，循环排空全部空闲页直到归还完毕。
    {
        let mut stmt = ctx
            .conn
            .prepare("PRAGMA incremental_vacuum(0);")
            .map_err(|err| TranscriptError::sqlite("准备 PRAGMA incremental_vacuum", err))?;
        let mut rows = stmt
            .query([])
            .map_err(|err| TranscriptError::sqlite("执行 PRAGMA incremental_vacuum", err))?;
        while rows
            .next()
            .map_err(|err| TranscriptError::sqlite("迭代 PRAGMA incremental_vacuum", err))?
            .is_some()
        {}
    }
    Ok(())
}

fn query_freelist_count(conn: &Connection) -> Result<u64, TranscriptError> {
    let raw: i64 = conn
        .query_row("PRAGMA freelist_count;", [], |r| r.get(0))
        .map_err(|err| TranscriptError::sqlite("查询 PRAGMA freelist_count", err))?;
    Ok(u64::try_from(raw).unwrap_or(0))
}

fn exec_idle_maintenance(
    ctx: &mut WriterLoopContext,
    has_pending_batch: bool,
    max_pages: u32,
) -> Result<IdleMaintenanceReport, TranscriptError> {
    if has_pending_batch {
        return Ok(IdleMaintenanceReport {
            skipped: true,
            skip_reason: Some("pending_batch"),
            vacuum_ran: false,
            freelist_before: 0,
            freelist_after: 0,
            wal_checkpointed: false,
            wal_busy: false,
        });
    }

    let has_dirty: bool = ctx
        .conn
        .query_row("SELECT 1 FROM active_dirty_sessions LIMIT 1", [], |_| {
            Ok(true)
        })
        .optional()
        .map_err(|err| TranscriptError::sqlite("检查 active_dirty_sessions 空闲态", err))?
        .unwrap_or(false);
    if has_dirty {
        return Ok(IdleMaintenanceReport {
            skipped: true,
            skip_reason: Some("active_dirty_sessions"),
            vacuum_ran: false,
            freelist_before: 0,
            freelist_after: 0,
            wal_checkpointed: false,
            wal_busy: false,
        });
    }

    let freelist_before = query_freelist_count(&ctx.conn)?;
    let (vacuum_ran, freelist_after) = if freelist_before > 0 {
        let vacuum_sql = format!("PRAGMA incremental_vacuum({max_pages});");
        let mut stmt = ctx
            .conn
            .prepare(&vacuum_sql)
            .map_err(|err| TranscriptError::sqlite("准备有界 PRAGMA incremental_vacuum", err))?;
        let mut rows = stmt
            .query([])
            .map_err(|err| TranscriptError::sqlite("执行有界 PRAGMA incremental_vacuum", err))?;
        while rows
            .next()
            .map_err(|err| TranscriptError::sqlite("迭代有界 PRAGMA incremental_vacuum", err))?
            .is_some()
        {}
        drop(rows);
        drop(stmt);
        (true, query_freelist_count(&ctx.conn)?)
    } else {
        (false, 0)
    };

    // 尝试截断 WAL 前临时将 busy_timeout 设为 0，避免并发只读连接持锁时阻塞写线程。
    let _ = ctx.conn.busy_timeout(Duration::ZERO);
    let cp_res = ctx
        .conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE);", [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        });
    let _ = ctx.conn.busy_timeout(Duration::from_millis(5000));

    let (wal_checkpointed, wal_busy) = match cp_res {
        Ok((busy, _, _)) => (busy == 0, busy != 0),
        Err(rusqlite::Error::SqliteFailure(inner, _))
            if matches!(
                inner.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            (false, true)
        }
        Err(err) => return Err(TranscriptError::sqlite("执行 PRAGMA wal_checkpoint", err)),
    };

    Ok(IdleMaintenanceReport {
        skipped: false,
        skip_reason: None,
        vacuum_ran,
        freelist_before,
        freelist_after,
        wal_checkpointed,
        wal_busy,
    })
}

// ================================= L1 冷态折叠与只读存储账单拆解 =================================

struct ColdCandidateEventRow {
    generation: String,
    anchor_seq_i64: i64,
    subagent_session_id: String,
    payload_json: String,
    payload_blob_id: Option<String>,
    payload_raw_bytes_i64: i64,
}

fn load_active_dirty_session_set(
    conn: &Connection,
    pending_batch_roots: &HashSet<String>,
) -> Result<HashSet<String>, TranscriptError> {
    let mut dirty = pending_batch_roots.clone();
    let mut stmt = conn
        .prepare("SELECT root_session_id FROM active_dirty_sessions")
        .map_err(|err| TranscriptError::sqlite("查询活跃脏会话集合", err))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|err| TranscriptError::sqlite("遍历活跃脏会话集合", err))?;
    for row in rows {
        let sid = row.map_err(|err| TranscriptError::sqlite("读取活跃脏会话 ID", err))?;
        dirty.insert(sid);
    }
    Ok(dirty)
}

fn load_eligible_subagent_scopes(
    conn: &Connection,
    cutoff_ms: i64,
) -> Result<HashSet<(String, String, String)>, TranscriptError> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT root_session_id, generation, subagent_session_id
             FROM session_subagents
             WHERE status IN ('completed', 'failed', 'cancelled')
               AND updated_at_ms <= ?1
               AND subagent_session_id != ''",
        )
        .map_err(|err| TranscriptError::sqlite("查询超期已完结子代理作用域", err))?;
    let rows = stmt
        .query_map(params![cutoff_ms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|err| TranscriptError::sqlite("遍历超期已完结子代理作用域", err))?;
    let mut scopes = HashSet::new();
    for row in rows {
        scopes
            .insert(row.map_err(|err| TranscriptError::sqlite("读取超期已完结子代理作用域", err))?);
    }
    Ok(scopes)
}

// 清单、字段掩码和末段凭据属于原文索引，不能把短展示窗口抬到折叠阈值以上。
// 统计和实际折叠共用同一条件，?1 为行内字节门槛。
const COLD_CANDIDATE: &str = "te.compacted_at_ms IS NULL
    AND te.item_kind IN ('tool_call', 'unknown')
    AND (te.payload_blob_id IS NOT NULL OR length(CAST(
        json_remove(te.payload_json, '$.aurigaOriginalsV1', '$.aurigaOriginalsMask', '$.aurigaOriginalEnds')
        AS BLOB)) > ?1)";

fn prepare_cold_candidates(conn: &Connection) -> Result<rusqlite::Statement<'_>, TranscriptError> {
    conn.prepare(&format!(
        "SELECT generation, anchor_seq, subagent_session_id, payload_json,
                payload_blob_id, payload_raw_bytes
         FROM transcript_events te
         WHERE te.root_session_id = ?2 AND (te.generation, te.anchor_seq) > (?3, ?4)
           AND {COLD_CANDIDATE}
         ORDER BY te.generation, te.anchor_seq LIMIT 1"
    ))
    .map_err(|err| TranscriptError::sqlite("准备冷态折叠候选条目查询", err))
}

fn next_cold_candidate(
    stmt: &mut rusqlite::Statement<'_>,
    root: &str,
    min_inline: i64,
    after: &(String, i64),
) -> Result<Option<ColdCandidateEventRow>, TranscriptError> {
    stmt.query_row(params![min_inline, root, after.0, after.1], |r| {
        Ok(ColdCandidateEventRow {
            generation: r.get(0)?,
            anchor_seq_i64: r.get(1)?,
            subagent_session_id: r.get(2)?,
            payload_json: r.get(3)?,
            payload_blob_id: r.get(4)?,
            payload_raw_bytes_i64: r.get(5)?,
        })
    })
    .optional()
    .map_err(|err| TranscriptError::sqlite("读取冷态折叠候选条目", err))
}

fn cleanup_compacted_tz_blobs_in_tx(
    tx: &rusqlite::Transaction<'_>,
    candidates: &HashSet<(String, String)>,
) -> Result<Vec<(String, u64)>, TranscriptError> {
    let mut files_to_remove = Vec::new();
    for (sid, old_tz_id) in candidates {
        let still_referenced: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM transcript_events
                 WHERE root_session_id = ?1 AND payload_blob_id = ?2
                 UNION ALL SELECT 1 FROM history_segments WHERE root_session_id=?1 AND blob_id=?2
                 UNION ALL SELECT 1 FROM transcript_events te WHERE te.root_session_id=?1 AND te.extracted_blobs_json IS NOT NULL AND
                     (NOT json_valid(te.extracted_blobs_json) OR EXISTS(SELECT 1 FROM json_each(te.extracted_blobs_json) j WHERE json_extract(j.value,'$.blobId')=?2))
                 LIMIT 1",
                params![sid, old_tz_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|err| TranscriptError::sqlite("检查冷态折叠旧 tz-* 会话引用", err))?;
        if still_referenced.is_some() {
            continue;
        }

        tx.execute(
            "DELETE FROM session_blob_refs WHERE root_session_id = ?1 AND blob_id = ?2",
            params![sid, old_tz_id],
        )
        .map_err(|err| TranscriptError::sqlite("解除冷态折叠旧 tz-* 会话引用", err))?;

        let blob_byte_len: Option<i64> = tx
            .query_row(
                "SELECT byte_len FROM blobs
                 WHERE blob_id = ?1
                   AND blob_id LIKE 'tz-%'
                   AND is_ephemeral = 0
                   AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id)
                   AND NOT EXISTS (SELECT 1 FROM transcript_events te WHERE te.payload_blob_id = blobs.blob_id)",
                params![old_tz_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|err| TranscriptError::sqlite("查询归零 tz-* 字节数", err))?;

        if let Some(byte_len_i64) = blob_byte_len {
            let deleted = tx
                .execute(
                    "DELETE FROM blobs
                     WHERE blob_id = ?1
                       AND blob_id LIKE 'tz-%'
                       AND is_ephemeral = 0
                       AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id)
                       AND NOT EXISTS (SELECT 1 FROM transcript_events te WHERE te.payload_blob_id = blobs.blob_id)",
                    params![old_tz_id],
                )
                .map_err(|err| TranscriptError::sqlite("删除归零 tz-* 元数据", err))?;
            if deleted > 0 {
                files_to_remove.push((old_tz_id.clone(), u64::try_from(byte_len_i64).unwrap_or(0)));
            }
        }
    }
    Ok(files_to_remove)
}

fn compact_single_candidate_row(
    tx: &rusqlite::Transaction<'_>,
    root_session_id: &str,
    row: ColdCandidateEventRow,
    now_ms: i64,
    obsolete: &mut HashSet<(String, String)>,
) -> Result<u64, TranscriptError> {
    // 原文清单或末段凭据异常时保留整行和旧引用。
    segments::originals::load(tx, root_session_id, &row.generation, row.anchor_seq_i64)?;
    let delta: TimelineDelta =
        serde_json::from_str(&row.payload_json).map_err(|_| TranscriptError::CorruptDatabase {
            reason: "冷态折叠反序列化 payload_json 失败".to_owned(),
        })?;
    let current_text = delta.text_delta.as_deref().unwrap_or("");
    let compacted_text = build_cold_compacted_preview(current_text, COMPACT_PREVIEW_MAX_BYTES);
    let prev_raw = u64::try_from(row.payload_raw_bytes_i64).unwrap_or(0);
    let raw_bytes = prev_raw.max(u64::try_from(current_text.len()).unwrap_or(u64::MAX));
    let compacted_len = u64::try_from(compacted_text.len()).unwrap_or(0);
    let freed_logical = raw_bytes.saturating_sub(compacted_len);

    let display = display::bounded(
        delta.display,
        COMPACT_PREVIEW_MAX_BYTES,
        u64::try_from(row.anchor_seq_i64).unwrap_or_default(),
        true,
    );
    let display_json = serialize_optional_json(display.as_ref(), "冷态折叠序列化工具预览失败")?;

    // 只改写展示字段。直接序列化 TimelineDelta 会丢失存储层私有的原文索引和归属凭据。
    tx.execute(
        "UPDATE transcript_events
         SET payload_json = CASE WHEN ?7 IS NULL THEN json_set(payload_json, '$.textDelta', ?1)
             ELSE json_set(payload_json, '$.textDelta', ?1, '$.display', json(?7)) END,
             payload_blob_id = NULL,
             payload_raw_bytes = ?2,
             compacted_at_ms = ?3
         WHERE root_session_id = ?4
           AND generation = ?5
           AND anchor_seq = ?6",
        params![
            compacted_text,
            i64::try_from(raw_bytes).unwrap_or(i64::MAX),
            now_ms,
            root_session_id,
            row.generation,
            row.anchor_seq_i64,
            display_json,
        ],
    )
    .map_err(|err| TranscriptError::sqlite("更新冷态折叠时间线条目", err))?;

    if let Some(id) = row.payload_blob_id {
        if segments::is_segment(&id) {
            segments::detach_text(
                tx,
                root_session_id,
                &row.generation,
                row.anchor_seq_i64,
                obsolete,
            )?;
        }
        obsolete.insert((root_session_id.to_owned(), id));
    }
    Ok(freed_logical)
}

fn run_bounded_vacuum_after_compaction(
    conn: &Connection,
    max_vacuum_pages: u32,
) -> Result<u32, TranscriptError> {
    if max_vacuum_pages == 0 {
        return Ok(0);
    }
    let freelist_before = query_freelist_count(conn)?;
    if freelist_before == 0 {
        return Ok(0);
    }
    let vacuum_sql = format!("PRAGMA incremental_vacuum({max_vacuum_pages});");
    let mut stmt = conn
        .prepare(&vacuum_sql)
        .map_err(|err| TranscriptError::sqlite("准备冷态折叠 PRAGMA incremental_vacuum", err))?;
    let mut rows = stmt
        .query([])
        .map_err(|err| TranscriptError::sqlite("执行冷态折叠 PRAGMA incremental_vacuum", err))?;
    while rows
        .next()
        .map_err(|err| TranscriptError::sqlite("迭代冷态折叠 PRAGMA incremental_vacuum", err))?
        .is_some()
    {}
    drop(rows);
    drop(stmt);
    let freelist_after = query_freelist_count(conn)?;
    Ok(u32::try_from(freelist_before.saturating_sub(freelist_after)).unwrap_or(u32::MAX))
}

fn remove_obsolete_tz_files_from_disk(
    blobs_dir: &Path,
    files_to_remove: Vec<(String, u64)>,
) -> (u64, u64) {
    let mut freed_blob_bytes = 0_u64;
    let mut freed_blob_files = 0_u64;
    for (blob_id, db_byte_len) in files_to_remove {
        if let Ok(path) = blob_file_path(blobs_dir, &blob_id) {
            let physical_bytes = std::fs::metadata(&path).map_or(db_byte_len, |m| m.len());
            if path.is_file() && remove_blob_file(blobs_dir, &blob_id).is_ok() {
                freed_blob_files = freed_blob_files.saturating_add(1);
                freed_blob_bytes = freed_blob_bytes.saturating_add(physical_bytes);
            }
        }
    }
    (freed_blob_bytes, freed_blob_files)
}

fn exec_compact_cold_history(
    ctx: &mut WriterLoopContext,
    pending_batch_roots: &HashSet<String>,
    request: &ColdCompactionRequest,
) -> Result<ColdCompactionReport, TranscriptError> {
    let min_inline_bytes = request
        .min_inline_bytes
        .max(MIN_COLD_COMPACT_MIN_INLINE_BYTES);
    let min_inline_bytes_i64 = i64::try_from(min_inline_bytes).unwrap_or(i64::MAX);
    let max_vacuum_pages = request.max_vacuum_pages.min(4096);

    let active_dirty_set = load_active_dirty_session_set(&ctx.conn, pending_batch_roots)?;
    let archived_set: HashSet<String> = request
        .archived_session_ids
        .iter()
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .collect();
    let eligible_subagents = match request.subagent_cutoff_ms {
        Some(cutoff) => load_eligible_subagent_scopes(&ctx.conn, cutoff)?,
        None => HashSet::new(),
    };

    let mut candidate_roots = archived_set.clone();
    for (root_sid, _, _) in &eligible_subagents {
        candidate_roots.insert(root_sid.clone());
    }

    let mut safe_roots = Vec::new();
    let mut skipped_active_sessions = 0_u64;
    for sid in candidate_roots {
        if active_dirty_set.contains(&sid) {
            skipped_active_sessions = skipped_active_sessions.saturating_add(1);
        } else {
            safe_roots.push(sid);
        }
    }
    safe_roots.sort();

    if safe_roots.is_empty() {
        return Ok(ColdCompactionReport {
            skipped_active_sessions,
            ..ColdCompactionReport::default()
        });
    }

    let mut compacted_items = 0_u64;
    let mut compacted_roots: HashSet<String> = HashSet::new();
    let mut compacted_subagents: HashSet<(String, String, String)> = HashSet::new();
    let mut freed_logical_bytes = 0_u64;
    let mut obsolete_tz_candidates: HashSet<(String, String)> = HashSet::new();

    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启 L1 冷态折叠事务", err))?;

    for root_sid in &safe_roots {
        let is_archived_root = archived_set.contains(root_sid);
        // 按不变的主键逐行前进，改写前释放游标，不保留整根会话的载荷。
        let mut stmt = prepare_cold_candidates(&tx)?;
        let mut after = (String::new(), 0_i64);
        while let Some(row) =
            next_cold_candidate(&mut stmt, root_sid, min_inline_bytes_i64, &after)?
        {
            after = (row.generation.clone(), row.anchor_seq_i64);
            let sub_copy = row.subagent_session_id.clone();
            let in_scope = is_archived_root
                || (!sub_copy.is_empty()
                    && eligible_subagents.contains(&(
                        root_sid.clone(),
                        after.0.clone(),
                        sub_copy.clone(),
                    )));
            if !in_scope {
                continue;
            }
            let freed_logical = compact_single_candidate_row(
                &tx,
                root_sid,
                row,
                request.now_ms,
                &mut obsolete_tz_candidates,
            )?;
            compacted_items = compacted_items.saturating_add(1);
            compacted_roots.insert(root_sid.clone());
            if !sub_copy.is_empty() {
                compacted_subagents.insert((root_sid.clone(), after.0.clone(), sub_copy));
            }
            freed_logical_bytes = freed_logical_bytes.saturating_add(freed_logical);
        }
    }

    let files_to_remove = cleanup_compacted_tz_blobs_in_tx(&tx, &obsolete_tz_candidates)?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交 L1 冷态折叠事务", err))?;

    let (freed_blob_bytes, freed_blob_files) =
        remove_obsolete_tz_files_from_disk(&ctx.blobs_dir, files_to_remove);

    let vacuum_reclaimed_pages = if compacted_items > 0 {
        run_bounded_vacuum_after_compaction(&ctx.conn, max_vacuum_pages)?
    } else {
        0
    };

    Ok(ColdCompactionReport {
        compacted_items,
        compacted_sessions: u64::try_from(compacted_roots.len()).unwrap_or(u64::MAX),
        compacted_subagents: u64::try_from(compacted_subagents.len()).unwrap_or(u64::MAX),
        freed_logical_bytes,
        freed_blob_bytes,
        freed_blob_files,
        skipped_active_sessions,
        vacuum_reclaimed_pages,
    })
}

fn resolve_readonly_db_path(db_dir_or_path: &Path) -> PathBuf {
    if db_dir_or_path.is_file() || db_dir_or_path.extension().and_then(|e| e.to_str()) == Some("db")
    {
        db_dir_or_path.to_path_buf()
    } else {
        db_dir_or_path.join("transcript.db")
    }
}

fn wal_sidecar_path(db_path: &Path) -> PathBuf {
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    PathBuf::from(wal_os)
}

fn aggregate_blob_category_bytes(
    conn: &Connection,
) -> Result<(u64, u64, u64, u64, u64), TranscriptError> {
    let mut stmt = conn
        .prepare("SELECT is_ephemeral, storage_kind, blob_id, byte_len FROM blobs")
        .map_err(|err| map_open_or_corrupt("查询 blobs 分类字节统计", err))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(|err| map_open_or_corrupt("遍历 blobs 分类字节统计", err))?;

    let mut attachments = 0_u64;
    let mut inline_media = 0_u64;
    let mut offloaded_text = 0_u64;
    let mut ephemeral = 0_u64;

    for row in rows {
        let (is_eph, storage_kind, blob_id, byte_len_i64) =
            row.map_err(|err| map_open_or_corrupt("读取 blobs 分类行", err))?;
        let byte_len = u64::try_from(byte_len_i64).unwrap_or(0);
        if is_eph != 0 {
            ephemeral = ephemeral.saturating_add(byte_len);
        } else if storage_kind == "inline_media" || blob_id.starts_with("cm-") {
            inline_media = inline_media.saturating_add(byte_len);
        } else if matches!(storage_kind.as_str(), "offload_text" | "diff")
            || blob_id.starts_with("tz-")
            || blob_id.starts_with("df-")
        {
            offloaded_text = offloaded_text.saturating_add(byte_len);
        } else {
            attachments = attachments.saturating_add(byte_len);
        }
    }

    let total = attachments
        .saturating_add(inline_media)
        .saturating_add(offloaded_text)
        .saturating_add(ephemeral);
    Ok((total, attachments, inline_media, offloaded_text, ephemeral))
}

fn count_eligible_compaction_candidates(
    conn: &Connection,
    archived_session_ids: &[String],
    subagent_cutoff_ms: Option<i64>,
    min_inline_bytes_i64: i64,
) -> Result<(u64, u64), TranscriptError> {
    let archived_set: HashSet<&str> = archived_session_ids
        .iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();

    let eligible_archived_sessions = if archived_set.is_empty() {
        0_u64
    } else {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT DISTINCT root_session_id FROM transcript_events te WHERE {COLD_CANDIDATE}"
            ))
            .map_err(|err| map_open_or_corrupt("统计待折叠归档会话数", err))?;
        let rows = stmt
            .query_map(params![min_inline_bytes_i64], |r| r.get::<_, String>(0))
            .map_err(|err| map_open_or_corrupt("遍历待折叠归档会话", err))?;
        let mut count = 0_u64;
        for row in rows {
            let sid = row.map_err(|err| map_open_or_corrupt("读取待折叠归档会话 ID", err))?;
            if archived_set.contains(sid.as_str()) {
                count = count.saturating_add(1);
            }
        }
        count
    };

    let eligible_settled_subagents = if let Some(cutoff) = subagent_cutoff_ms {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT DISTINCT te.root_session_id, te.generation, te.subagent_session_id
                 FROM transcript_events te
                 WHERE te.subagent_session_id != '' AND {COLD_CANDIDATE}
                   AND EXISTS (
                     SELECT 1 FROM session_subagents ss
                     WHERE ss.root_session_id = te.root_session_id
                       AND ss.generation = te.generation
                       AND ss.subagent_session_id = te.subagent_session_id
                       AND ss.status IN ('completed', 'failed', 'cancelled')
                       AND ss.updated_at_ms <= ?2
                   )"
            ))
            .map_err(|err| map_open_or_corrupt("统计待折叠完结子代理数", err))?;
        let rows = stmt
            .query_map(params![min_inline_bytes_i64, cutoff], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| map_open_or_corrupt("遍历待折叠完结子代理", err))?;
        let mut scopes = HashSet::new();
        for row in rows {
            scopes
                .insert(row.map_err(|err| map_open_or_corrupt("读取待折叠完结子代理作用域", err))?);
        }
        u64::try_from(scopes.len()).unwrap_or(u64::MAX)
    } else {
        0_u64
    };

    Ok((eligible_archived_sessions, eligible_settled_subagents))
}

fn query_storage_stats_at(
    db_path: &Path,
    archived_session_ids: &[String],
    subagent_cutoff_ms: Option<i64>,
    min_inline_bytes: usize,
) -> Result<TranscriptStorageStats, TranscriptError> {
    let Ok(meta) = std::fs::metadata(db_path) else {
        return Ok(TranscriptStorageStats::default());
    };
    if meta.len() == 0 {
        return Ok(TranscriptStorageStats::default());
    }

    check_newer_schema_read_only(db_path)?;

    let transcript_db_bytes = meta.len();
    let transcript_wal_bytes = std::fs::metadata(wal_sidecar_path(db_path)).map_or(0, |m| m.len());

    let conn = crate::connection::reader(db_path)
        .map_err(|err| map_open_or_corrupt("只读打开存储账单统计", err))?;
    let _ = conn.busy_timeout(Duration::from_millis(200));

    let page_size = u64::try_from(
        conn.query_row("PRAGMA page_size;", [], |r| r.get::<_, i64>(0))
            .map_err(|err| map_open_or_corrupt("查询 PRAGMA page_size", err))?,
    )
    .unwrap_or(0);
    let page_count = u64::try_from(
        conn.query_row("PRAGMA page_count;", [], |r| r.get::<_, i64>(0))
            .map_err(|err| map_open_or_corrupt("查询 PRAGMA page_count", err))?,
    )
    .unwrap_or(0);
    let freelist_pages = u64::try_from(
        conn.query_row("PRAGMA freelist_count;", [], |r| r.get::<_, i64>(0))
            .map_err(|err| map_open_or_corrupt("查询 PRAGMA freelist_count", err))?,
    )
    .unwrap_or(0);

    let transcript_freelist_bytes = freelist_pages.saturating_mul(page_size);
    let transcript_used_bytes = page_count
        .saturating_sub(freelist_pages)
        .saturating_mul(page_size);

    let (total_events_i64, subagent_events_i64): (i64, i64) = conn
        .query_row(
            "SELECT
               COALESCE(SUM(CASE WHEN payload_raw_bytes > 0 THEN payload_raw_bytes ELSE length(CAST(payload_json AS BLOB)) END), 0),
               COALESCE(SUM(CASE WHEN subagent_session_id != '' THEN (CASE WHEN payload_raw_bytes > 0 THEN payload_raw_bytes ELSE length(CAST(payload_json AS BLOB)) END) ELSE 0 END), 0)
             FROM transcript_events",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|err| map_open_or_corrupt("统计时间线与子代理逻辑字节", err))?;

    let total_events_bytes = u64::try_from(total_events_i64).unwrap_or(0);
    let subagent_events_bytes = u64::try_from(subagent_events_i64).unwrap_or(0);
    let subagent_share_bps = if total_events_bytes == 0 {
        0
    } else {
        let raw_bps = (u128::from(subagent_events_bytes) * 10_000) / u128::from(total_events_bytes);
        u32::try_from(raw_bps.min(10_000)).unwrap_or(10_000)
    };

    let (
        blobs_total_bytes,
        blobs_attachments_bytes,
        blobs_inline_media_bytes,
        blobs_offloaded_text_bytes,
        blobs_ephemeral_bytes,
    ) = aggregate_blob_category_bytes(&conn)?;

    let already_compacted_i64: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transcript_events WHERE compacted_at_ms IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|err| map_open_or_corrupt("统计已折叠条目数", err))?;
    let already_compacted_items = u64::try_from(already_compacted_i64).unwrap_or(0);

    let clamped_min_inline = min_inline_bytes.max(MIN_COLD_COMPACT_MIN_INLINE_BYTES);
    let min_inline_i64 = i64::try_from(clamped_min_inline).unwrap_or(i64::MAX);
    let (eligible_archived_sessions, eligible_settled_subagents) =
        count_eligible_compaction_candidates(
            &conn,
            archived_session_ids,
            subagent_cutoff_ms,
            min_inline_i64,
        )?;

    Ok(TranscriptStorageStats {
        transcript_db_bytes,
        transcript_wal_bytes,
        transcript_used_bytes,
        transcript_freelist_bytes,
        transcript_freelist_pages: freelist_pages,
        transcript_page_count: page_count,
        transcript_page_size: page_size,
        subagent_events_bytes,
        subagent_share_bps,
        blobs_total_bytes,
        blobs_attachments_bytes,
        blobs_inline_media_bytes,
        blobs_offloaded_text_bytes,
        blobs_ephemeral_bytes,
        eligible_archived_sessions,
        eligible_settled_subagents,
        already_compacted_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn staged_sync_failure_prevents_publication_and_cleans_every_slice()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "staged-sync-{:016x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        std::fs::create_dir(&dir)?;
        let mut tracker = BatchWriteTracker::new(now_unix_ms());
        for index in 0..13 {
            tracker.staged_blobs.push(crate::blob::stage_blob_temp(
                &dir,
                &format!("tz-{index:016x}"),
                b"test",
                "other",
                4,
                "",
                &mut tracker.ensured_shards,
            )?);
        }
        // 末片用真实只读句柄触发刷盘失败，前面各片均不得发布。
        let last = tracker.staged_blobs.last_mut().expect("last staged file");
        let read_only = std::fs::File::open(&last.tmp_path)?;
        assert!(read_only.sync_all().is_err());
        last.file = Some(read_only);
        assert!(matches!(
            tracker.publish_staged_blobs(&dir),
            Err(TranscriptError::Io { .. })
        ));
        assert!(tracker.newly_written_files.is_empty());
        assert!(tracker.batch_markers.is_empty());
        std::fs::remove_dir(dir.join("tz"))?;
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn trns_002_window_deadline_is_anchored_to_first_arrival()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::num::NonZeroU64;
        let dir = std::env::temp_dir().join(format!(
            "d18-clock-{:016x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        std::fs::create_dir(&dir)?;
        let config = TranscriptStoreConfig::default();
        let store = TranscriptStore::open(dir.join("transcript.db"), dir.join("blobs"), config)?;
        let mut acc = BatchAccumulator::new();
        let start = Instant::now();
        for (seq, ms) in [(1, 0), (2, 21), (3, 49)] {
            let stamp = TimelineEventStamp::try_in_place_update(
                TimelineGeneration::new(12, 1),
                NonZeroU64::new(seq).ok_or("seq")?,
                NonZeroU64::MIN,
            )?;
            let queued = store.reserve_delta(TranscriptDeltaEntry {
                root_session_id: "root".into(),
                stamp,
                merge_mode: DeltaMergeMode::Append,
                delta: serde_json::from_value(serde_json::json!({
                    "itemKey": "item", "kind": "unknown", "turnIndex": 0,
                    "isComplete": false, "textDelta": "x"
                }))?,
            });
            let now = start + Duration::from_millis(ms);
            assert!(!acc.needs_boundary(&queued.entry));
            acc.push(queued, now);
            assert_eq!(
                acc.remaining(config.flush_window, now),
                Some(Duration::from_millis(50 - ms))
            );
        }
        assert_eq!(
            acc.remaining(config.flush_window, start + Duration::from_millis(50)),
            Some(Duration::ZERO)
        );
        assert!(store.fulltext_bytes.usage() > 0);
        // Drop an unconfirmed batch like an interrupted worker. No receipts may succeed.
        drop(acc);
        assert_eq!(store.fulltext_bytes.usage(), 0);
        assert_eq!(
            store.write_failure("root").ok_or("missing receipts")?.seq,
            (1, 3)
        );
        assert!(store.shutdown().is_err());
        drop(store);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn is_claimed_session_attachment_enforces_ownership_kind_and_prefix() {
        let unique = format!(
            "auriga-store-att-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let root = std::env::temp_dir().join(unique);
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .expect("open transcript store");

        // 1) 已认领附件返回 true；跨会话返回 false。
        store
            .stage_ephemeral_blob(
                "00aa000000000001",
                "cli-a",
                "text/plain",
                b"hello",
                i64::MAX / 2,
            )
            .expect("stage att a");
        store
            .claim_for_session(&["00aa000000000001".to_owned()], "sess-a", "cli-a", 1000)
            .expect("claim att a");
        assert!(
            store
                .is_claimed_session_attachment("sess-a", "00aa000000000001")
                .expect("claimed ok")
        );
        assert!(
            !store
                .is_claimed_session_attachment("sess-b", "00aa000000000001")
                .expect("cross-session rejected")
        );

        // 2) 未转正临时 Blob 返回 false。
        store
            .stage_ephemeral_blob(
                "00ee000000000002",
                "cli-a",
                "text/plain",
                b"temp",
                i64::MAX / 2,
            )
            .expect("stage ephemeral");
        assert!(
            !store
                .is_claimed_session_attachment("sess-a", "00ee000000000002")
                .expect("ephemeral rejected")
        );

        // 3) 内部保留前缀与非法 ID 直接返回 false（不查库）。
        assert!(
            !store
                .is_claimed_session_attachment("sess-a", "tz-1234567890abcdef")
                .expect("tz rejected")
        );
        assert!(
            !store
                .is_claimed_session_attachment("sess-a", "cm-1234567890abcdef")
                .expect("cm rejected")
        );
        assert!(
            !store
                .is_claimed_session_attachment("sess-a", "../etc/passwd")
                .expect("traversal rejected")
        );
        assert!(
            !store
                .is_claimed_session_attachment("   ", "00aa000000000001")
                .expect("empty session rejected")
        );

        // 4) storage_kind = 'offload_text' / compression = 'zstd' 的 CAS 对象同样被 SQL 拒绝。
        store
            .put_blob(
                "00cc000000000003",
                Some("sess-a"),
                "text/plain",
                b"offload",
                None,
            )
            .expect("seed blob row");
        {
            let conn = Connection::open(&db_path).expect("reopen rw");
            conn.execute(
                "UPDATE blobs SET storage_kind = 'offload_text', compression = 'zstd' WHERE blob_id = '00cc000000000003'",
                [],
            )
            .expect("mark offload_text");
        }
        assert!(
            !store
                .is_claimed_session_attachment("sess-a", "00cc000000000003")
                .expect("offload_text zstd rejected")
        );

        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ts_dt_03_unmodified_legacy_text_and_diff() {
        use auriga_protocol::{HistoryDetailParams, HistoryField};
        let root = std::env::temp_dir().join(format!(
            "auriga-v6-fixture-{}-{}",
            std::process::id(),
            now_unix_ms()
        ));
        let db = root.join("t.db");
        let dir = root.join("objects");
        let config = TranscriptStoreConfig::default();
        let g = TimelineGeneration::new(32, 1);
        let body = "a".repeat(131_069) + "🙂";
        let patch = "+中".repeat(17000);
        {
            let store = TranscriptStore::open(&db, &dir, config).expect("open");
            store
                .append_delta(TranscriptDeltaEntry {
                    root_session_id: "legacy".into(),
                    stamp: TimelineEventStamp::try_new_anchor(g, std::num::NonZeroU64::MIN)
                        .expect("stamp"),
                    merge_mode: DeltaMergeMode::Replace,
                    delta: TimelineDelta {
                        display: None,
                        item_key: "m".into(),
                        kind: TimelineItemKind::AssistantMessage,
                        turn_index: 0,
                        is_complete: true,
                        text_delta: Some("preview".into()),
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                })
                .expect("append");
            store.flush_session_clean("legacy").expect("flush");
            store.shutdown().expect("close");
            let mut conn = Connection::open(&db).expect("db");
            let tx = conn.transaction().expect("tx");
            let mut tracker = BatchWriteTracker::new(now_unix_ms());
            let (_, blob, _) =
                offload_text_if_needed(&tx, &dir, &config, &mut tracker, "legacy", body.clone())
                    .expect("legacy");
            let diff = serde_json::json!({"itemId":"d","totalRawBytes":patch.len(),"files":[{"path":"a","preview":patch,"byteLen":patch.len(),"truncated":false}]});
            tx.execute("UPDATE transcript_events SET payload_blob_id=?1,payload_raw_bytes=131073,file_diff_json=?2",params![blob,diff.to_string()]).expect("legacy");
            tracker.publish_staged_blobs(&dir).expect("publish");
            tx.commit().expect("commit");
            tracker.confirm_committed(&dir);
        }
        for _ in 0..2 {
            let store = TranscriptStore::open(&db, &dir, config).expect("reopen");
            let view = store
                .history_view("legacy")
                .expect("view")
                .expect("snapshot");
            for (field, expected) in [
                (HistoryField::Message, &body),
                (HistoryField::DiffText, &patch),
            ] {
                let mut p = HistoryDetailParams {
                    session_id: "legacy".into(),
                    generation: g,
                    subagent_session_id: None,
                    item_key: "m".into(),
                    field,
                    revision: "1-1-0".into(),
                    offset: 0,
                };
                let mut got = vec![];
                loop {
                    let (bytes, next, _) = view.detail(&p).expect("legacy detail");
                    assert!(bytes.len() <= 65536);
                    got.extend(bytes);
                    let Some(offset) = next else { break };
                    p.offset = offset;
                }
                assert_eq!(got.len(), expected.len());
                assert_eq!(sha256_hex(&got), sha256_hex(expected.as_bytes()));
            }
            drop(view);
            store.shutdown().expect("close");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn prompt_status_persists_through_payload_json_and_roundtrips() {
        let unique = format!(
            "auriga-store-prompt-status-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let root = std::env::temp_dir().join(unique);
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .expect("open transcript store");
        let gen1 = TimelineGeneration::new(0x9001, 1);
        let s1 = TimelineEventStamp::try_new_anchor(gen1, std::num::NonZeroU64::MIN).expect("s1");
        let s2 =
            TimelineEventStamp::try_new_anchor(gen1, std::num::NonZeroU64::new(2).expect("s2"))
                .expect("s2");

        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "sess-ps".to_owned(),
                stamp: s1,
                merge_mode: DeltaMergeMode::Replace,
                delta: TimelineDelta {
                    display: None,
                    item_key: "user_1".to_owned(),
                    kind: TimelineItemKind::UserPrompt,
                    turn_index: 0,
                    is_complete: true,
                    text_delta: Some("active prompt".to_owned()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            })
            .expect("append active prompt");
        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "sess-ps".to_owned(),
                stamp: s2,
                merge_mode: DeltaMergeMode::Replace,
                delta: TimelineDelta {
                    display: None,
                    item_key: "user_2".to_owned(),
                    kind: TimelineItemKind::UserPrompt,
                    turn_index: 1,
                    is_complete: true,
                    text_delta: Some("queued prompt".to_owned()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: Some(UserPromptStatus::CancelledQueued),
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            })
            .expect("append cancelled prompt");
        store.flush_session_clean("sess-ps").expect("flush");

        let page = store
            .query_turns_page(
                "sess-ps",
                gen1,
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].prompt_status, None);
        assert_eq!(
            page.items[1].prompt_status,
            Some(UserPromptStatus::CancelledQueued)
        );

        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn make_elicitation_test_delta(
        stamp: TimelineEventStamp,
        is_complete: bool,
        card: ElicitationCardPayload,
    ) -> TranscriptDeltaEntry {
        TranscriptDeltaEntry {
            root_session_id: "sess-el".to_owned(),
            stamp,
            merge_mode: DeltaMergeMode::Replace,
            delta: TimelineDelta {
                display: None,
                item_key: "elicitation:el-store-1".to_owned(),
                kind: TimelineItemKind::ElicitationCard,
                turn_index: 0,
                is_complete,
                text_delta: None,
                subagent_session_id: Some("sub-1".to_owned()),
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: Some(card),
                diagnostic_notice: None,
                created_at_ms: None,
            },
        }
    }

    #[test]
    fn elicitation_card_persists_through_payload_json_and_roundtrips() {
        use auriga_protocol::{
            ElicitationAnswerSnapshot, ElicitationCardStatus, ElicitationOptionWire,
            ElicitationQuestionAnswerWire, ElicitationQuestionWire,
        };

        let unique = format!(
            "auriga-store-elicitation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let root = std::env::temp_dir().join(unique);
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .expect("open transcript store");
        let gen1 = TimelineGeneration::new(0x9002, 1);
        let anchor =
            TimelineEventStamp::try_new_anchor(gen1, std::num::NonZeroU64::MIN).expect("a");
        let update = TimelineEventStamp::try_in_place_update(
            gen1,
            std::num::NonZeroU64::new(2).expect("e2"),
            std::num::NonZeroU64::MIN,
        )
        .expect("u");

        let questions = vec![ElicitationQuestionWire {
            id: "q1".to_owned(),
            short_stem: Some("策略".to_owned()),
            prompt: "选择执行策略".to_owned(),
            multi_select: false,
            options: vec![ElicitationOptionWire {
                id: "fast".to_owned(),
                label: "快速".to_owned(),
                description: None,
                recommended: true,
            }],
        }];
        let pending_card = ElicitationCardPayload {
            elicitation_id: "el-store-1".to_owned(),
            mode: auriga_protocol::ElicitationMode::Form,
            status: ElicitationCardStatus::Pending,
            questions: questions.clone(),
            allow_custom_input: true,
            subagent_session_id: Some("sub-1".to_owned()),
            submitted_answer: None,
            url_auth: None,
        };
        let submitted_card = ElicitationCardPayload {
            elicitation_id: "el-store-1".to_owned(),
            mode: auriga_protocol::ElicitationMode::Form,
            status: ElicitationCardStatus::Submitted,
            questions,
            allow_custom_input: true,
            subagent_session_id: Some("sub-1".to_owned()),
            submitted_answer: Some(ElicitationAnswerSnapshot {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["fast".to_owned()],
                }],
                custom_note: Some("note".to_owned()),
            }),
            url_auth: None,
        };

        // 同批先后收到 Pending 与 Submitted 的 Replace 增量，应最终冻结为 Submitted
        store
            .append_delta(make_elicitation_test_delta(anchor, false, pending_card))
            .expect("append pending");
        store
            .append_delta(make_elicitation_test_delta(
                update,
                true,
                submitted_card.clone(),
            ))
            .expect("append submitted");
        store.flush_session_clean("sess-el").expect("flush");
        drop(store);

        let reopened =
            TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
                .expect("reopen transcript store");
        let page = reopened
            .query_turns_page_scoped(
                "sess-el",
                gen1,
                Some("sub-1"),
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query scoped page");
        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].is_complete);
        assert_eq!(page.items[0].elicitation_card, Some(submitted_card));

        drop(reopened);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn diagnostic_notice_and_url_auth_persist_through_payload_json_and_roundtrip() {
        use auriga_protocol::{
            DiagnosticNoticeKind, ElicitationCardStatus, ElicitationMode, ElicitationUrlAuthWire,
        };

        let unique = format!(
            "auriga-store-diag-url-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let root = std::env::temp_dir().join(unique);
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        let store = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .expect("open transcript store");
        let gen1 = TimelineGeneration::new(0x9003, 1);
        let s1 = TimelineEventStamp::try_new_anchor(gen1, std::num::NonZeroU64::MIN).expect("s1");
        let s2 =
            TimelineEventStamp::try_new_anchor(gen1, std::num::NonZeroU64::new(2).expect("s2"))
                .expect("s2");

        let url_card = ElicitationCardPayload {
            elicitation_id: "el-url-store".to_owned(),
            mode: ElicitationMode::Url,
            status: ElicitationCardStatus::Submitted,
            questions: vec![],
            allow_custom_input: false,
            subagent_session_id: None,
            submitted_answer: None,
            url_auth: Some(ElicitationUrlAuthWire {
                scheme: "https".to_owned(),
                display_origin: "https://auth.example.com".to_owned(),
                display_host: "auth.example.com".to_owned(),
                display_path: "/oauth/authorize".to_owned(),
                has_query_params: true,
                message: Some("请完成登录授权".to_owned()),
                browser_opened: true,
            }),
        };
        let diag = DiagnosticNoticePayload {
            notice_id: "diag-store-1".to_owned(),
            kind: DiagnosticNoticeKind::UnsupportedReverseRequest,
            method: Some("experimental/futurePrompt".to_owned()),
            summary: "底层发起了暂不支持的交互请求 experimental/futurePrompt，已自动安全拒绝。"
                .to_owned(),
            subagent_session_id: None,
        };

        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "sess-d10b".to_owned(),
                stamp: s1,
                merge_mode: DeltaMergeMode::Replace,
                delta: TimelineDelta {
                    display: None,
                    item_key: "elicitation:el-url-store".to_owned(),
                    kind: TimelineItemKind::ElicitationCard,
                    turn_index: 0,
                    is_complete: true,
                    text_delta: None,
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: Some(url_card.clone()),
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            })
            .expect("append url card");
        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "sess-d10b".to_owned(),
                stamp: s2,
                merge_mode: DeltaMergeMode::Replace,
                delta: TimelineDelta {
                    display: None,
                    item_key: "diag:diag-store-1".to_owned(),
                    kind: TimelineItemKind::DiagnosticNotice,
                    turn_index: 0,
                    is_complete: true,
                    text_delta: Some(diag.summary.clone()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: Some(diag.clone()),
                    created_at_ms: None,
                },
            })
            .expect("append diag notice");
        store.flush_session_clean("sess-d10b").expect("flush");
        drop(store);

        let reopened =
            TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
                .expect("reopen transcript store");
        let page = reopened
            .query_turns_page(
                "sess-d10b",
                gen1,
                TurnPageDirection::ForwardFromFirst,
                None,
                10,
            )
            .expect("query page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].elicitation_card, Some(url_card));
        assert_eq!(page.items[1].kind, TimelineItemKind::DiagnosticNotice);
        assert_eq!(page.items[1].diagnostic_notice, Some(diag));

        drop(reopened);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_batch_marker_truncated_tail_matching_valid_id_is_ignored() {
        let (ids_v1, complete_v1) =
            parse_v1_batch_marker(b"#auriga-batch-v1\n00aa000000000001\n00bb000000000002");
        assert!(!complete_v1);
        assert_eq!(ids_v1, vec!["00aa000000000001".to_owned()]);

        let (ids_v1_no_nl, complete_v1_no_nl) = parse_v1_batch_marker(b"00bb000000000002");
        assert!(!complete_v1_no_nl);
        assert!(ids_v1_no_nl.is_empty());

        let (ids_leg, complete_leg) =
            parse_legacy_batch_marker(b"00cc000000000003\n00dd000000000004");
        assert!(!complete_leg);
        assert_eq!(ids_leg, vec!["00cc000000000003".to_owned()]);

        // 端到端冷启动恢复反例：截断未换行尾段恰好等于另一合法未登记/已登记 ID，绝不得误删或入待回收队列。
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-corrupt-batch-tail-{}-{nanos}",
            std::process::id()
        ));
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("blobs dir");

        let complete_orphan_v1 = "00aa000000000011";
        let tail_unregistered_v1 = "00bb000000000022";
        let tail_registered_v1 = "00cc000000000033";
        let complete_orphan_leg = "00dd000000000044";
        let tail_unregistered_leg = "00ee000000000055";

        let init = TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
            .expect("init store");
        init.stage_ephemeral_blob(
            tail_registered_v1,
            "local:owner",
            "text/plain",
            b"registered-safe",
            i64::MAX / 2,
        )
        .expect("stage registered");
        init.claim_for_session(
            &[tail_registered_v1.to_owned()],
            "sess-safe",
            "local:owner",
            1000,
        )
        .expect("claim registered");
        init.shutdown().expect("shutdown init");
        drop(init);

        for (id, body) in [
            (complete_orphan_v1, b"orphan-v1".as_slice()),
            (tail_unregistered_v1, b"keep-unreg-v1".as_slice()),
            (complete_orphan_leg, b"orphan-leg".as_slice()),
            (tail_unregistered_leg, b"keep-unreg-leg".as_slice()),
        ] {
            let _ = crate::blob::write_blob_atomic(&blobs_dir, id, body).expect("write file");
            confirm_publication(&blobs_dir, id);
        }

        let v1_marker_unreg = blobs_dir.join(".publishing.batch.1234.1");
        std::fs::write(
            &v1_marker_unreg,
            format!("#auriga-batch-v1\n{complete_orphan_v1}\n{tail_unregistered_v1}"),
        )
        .expect("write truncated v1 marker");
        let v1_marker_reg = blobs_dir.join(".publishing.batch.1234.2");
        std::fs::write(
            &v1_marker_reg,
            format!("#auriga-batch-v1\n{tail_registered_v1}"),
        )
        .expect("write truncated v1 reg marker");
        let legacy_marker = blobs_dir.join(".publishing-batch-1234-3");
        std::fs::write(
            &legacy_marker,
            format!("{complete_orphan_leg}\n{tail_unregistered_leg}"),
        )
        .expect("write truncated legacy marker");

        let reopened =
            TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
                .expect("reopen with truncated markers");
        reopened.shutdown().expect("shutdown reopened");
        drop(reopened);

        assert_corrupt_batch_tail_preserved(
            &db_path,
            &blobs_dir,
            &[complete_orphan_v1, complete_orphan_leg],
            &[
                (tail_unregistered_v1, b"keep-unreg-v1"),
                (tail_unregistered_leg, b"keep-unreg-leg"),
                (tail_registered_v1, b"registered-safe"),
            ],
            &[v1_marker_unreg, v1_marker_reg, legacy_marker],
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn assert_corrupt_batch_tail_preserved(
        db_path: &Path,
        blobs_dir: &Path,
        reclaimed_ids: &[&str],
        preserved: &[(&str, &[u8])],
        markers: &[PathBuf],
    ) {
        for id in reclaimed_ids {
            assert!(
                !crate::blob::blob_file_path(blobs_dir, id).unwrap().exists(),
                "完整换行孤儿 {id} 应被正常回收"
            );
        }
        for (id, expected) in preserved {
            assert_eq!(
                std::fs::read(crate::blob::blob_file_path(blobs_dir, id).unwrap()).unwrap(),
                *expected,
                "未换行截断尾段或已登记附件 {id} 必须完好保留"
            );
        }
        for marker in markers {
            assert!(marker.is_file(), "损坏发布标记不得被盲目删除");
        }
        let db = Connection::open(db_path).expect("open db");
        for (id, _) in preserved {
            let queued: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM pending_blob_gc WHERE blob_id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .expect("query pending_blob_gc");
            assert_eq!(queued, 0, "未换行截断尾段 {id} 不得进入 pending_blob_gc");
        }
    }
}
