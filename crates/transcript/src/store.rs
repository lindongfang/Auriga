//! 专用单写线程展示快照库（`transcript.db`）、时间窗合并落盘与轮次游标分页。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use auriga_contract::{
    ApprovalCardPayload, DeltaMergeMode, SubagentDelegationPayload, SubagentStatus, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_platform::paths::exclude_from_cloud_backup;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::TurnPageDirection;
use crate::blob::{
    blob_file_path, read_blob_slice, remove_blob_file, remove_stale_orphan_tmps, validate_blob_id,
    write_blob_atomic,
};
use crate::error::TranscriptError;
use crate::schema::{check_newer_schema_read_only, initialize_schema, map_open_or_corrupt};

/// 上行临时 `Blob` 默认单附件字节硬上限（`16 MiB`）。
pub const DEFAULT_MAX_EPHEMERAL_BLOB_BYTES: usize = 16 * 1024 * 1024;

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
}

impl Default for TranscriptStoreConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 1024,
            flush_window: Duration::from_millis(50),
            max_batch_size: 64,
            orphan_tmp_grace: Duration::from_secs(60),
            max_ephemeral_blob_bytes: DEFAULT_MAX_EPHEMERAL_BLOB_BYTES,
        }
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

/// 按 `(root_session_id, generation)` 记录内存态不可逆 `has_write_gap`。
type GapMap = Arc<Mutex<HashMap<String, String>>>;

enum WriteCmd {
    AppendDelta(Box<TranscriptDeltaEntry>),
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
        reply: mpsc::SyncSender<Result<StoredBlobMeta, TranscriptError>>,
    },
    ClaimForSession {
        blob_ids: Vec<String>,
        root_session_id: String,
        owner_client_id: String,
        now_ms: i64,
        reply: mpsc::SyncSender<Result<Vec<StoredBlobMeta>, TranscriptError>>,
    },
    ReleaseEphemeral {
        blob_id: String,
        owner_client_id: String,
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
    ReleaseOwnerLeases {
        owner_client_id: String,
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
    Shutdown {
        reply: mpsc::SyncSender<Result<(), TranscriptError>>,
    },
}

/// 物理分置的本地 `transcript.db` 与 `blobs/` 展示快照存储句柄。
pub struct TranscriptStore {
    db_path: PathBuf,
    blobs_dir: PathBuf,
    orphan_tmp_grace: Duration,
    max_ephemeral_blob_bytes: usize,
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
        let db_path = db_path.as_ref().to_path_buf();
        let blobs_dir = blobs_dir.as_ref().to_path_buf();

        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|err| TranscriptError::io("创建 transcript 父目录", err))?;
        }
        std::fs::create_dir_all(&blobs_dir)
            .map_err(|err| TranscriptError::io("创建 blobs 目录", err))?;

        check_newer_schema_read_only(&db_path)?;
        exclude_from_cloud_backup(&blobs_dir)?;
        exclude_from_cloud_backup(&db_path)?;

        let mut conn = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|err| map_open_or_corrupt("打开 transcript.db", err))?;
        initialize_schema(&mut conn)?;

        let queue_cap = config.queue_capacity.max(1);
        let (tx, rx) = mpsc::sync_channel::<WriteCmd>(queue_cap);
        let gap_sessions: GapMap = Arc::new(Mutex::new(HashMap::new()));
        let fail_next_write = Arc::new(AtomicBool::new(false));
        let block_writer_flag = Arc::new(AtomicBool::new(false));

        let ctx = WriterLoopContext {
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
            db_path,
            blobs_dir,
            orphan_tmp_grace: config.orphan_tmp_grace,
            max_ephemeral_blob_bytes: config.max_ephemeral_blob_bytes,
            tx: Mutex::new(Some(tx)),
            writer_handle: Mutex::new(Some(handle)),
            gap_sessions,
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
        let gen_token = entry.stamp.generation().encode_token();
        let sid = entry.root_session_id.clone();

        let guard = self.tx.lock().map_err(|_| TranscriptError::StoreClosed)?;
        let Some(sender) = guard.as_ref() else {
            record_memory_gap(&self.gap_sessions, &sid, &gen_token);
            return Ok(WriteAcceptance::DroppedWithWriteGap);
        };
        match sender.try_send(WriteCmd::AppendDelta(Box::new(entry))) {
            Ok(()) => Ok(WriteAcceptance::Queued),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                record_memory_gap(&self.gap_sessions, &sid, &gen_token);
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
        let conn = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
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

        let mem_gap_gen = self
            .gap_sessions
            .lock()
            .ok()
            .and_then(|g| g.get(root_session_id).cloned());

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
        let conn = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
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
        let conn = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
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
        validate_blob_id(blob_id)?;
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
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        if blob_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut unique_ids = Vec::with_capacity(blob_ids.len());
        let mut seen = HashSet::with_capacity(blob_ids.len());
        for id in blob_ids {
            validate_blob_id(id)?;
            if seen.insert(id.clone()) {
                unique_ids.push(id.clone());
            }
        }
        let root_session_id = root_session_id.to_owned();
        let owner_client_id = owner_client_id.to_owned();
        self.send_sync_cmd(|reply| WriteCmd::ClaimForSession {
            blob_ids: unique_ids,
            root_session_id,
            owner_client_id,
            now_ms,
            reply,
        })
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
            reply,
        })
    }

    /// 按客户端连接归零断开清理全部未转正临时 `Blob`（已转正持久附件绝不误删）。
    ///
    /// # Errors
    ///
    /// `owner_client_id` 为空或数据库/文件清理失败时返回 [`TranscriptError`]。
    pub fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, TranscriptError> {
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        let owner_client_id = owner_client_id.to_owned();
        self.send_sync_cmd(|reply| WriteCmd::ReleaseOwnerLeases {
            owner_client_id,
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
            let res = reply_rx.recv().unwrap_or(Ok(()));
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
        sender
            .send(build(reply_tx))
            .map_err(|_| TranscriptError::StoreClosed)?;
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

fn load_turn_items(
    conn: &Connection,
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
            "SELECT anchor_seq, event_seq, turn_index, item_kind, merge_mode, is_complete,
                    payload_json, approval_card_json, subagent_session_id, delegation_json
             FROM transcript_events
             WHERE root_session_id = ?1 AND generation = ?2
               AND subagent_session_id = ?3
               AND turn_index >= ?4 AND turn_index <= ?5
             ORDER BY anchor_seq ASC",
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
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, Option<String>>(9)?,
                ))
            },
        )
        .map_err(|err| map_open_or_corrupt("执行分页明细查询", err))?;

    let mut items = Vec::new();
    for row_res in rows {
        let (
            anchor_i64,
            event_i64,
            turn_idx,
            kind_str,
            merge_str,
            complete_i64,
            payload_str,
            card_json_opt,
            sub_str,
            del_json_opt,
        ) = row_res.map_err(|err| map_open_or_corrupt("扫描分页行", err))?;
        if !selected_turns.contains(&turn_idx) {
            continue;
        }
        let delta: TimelineDelta =
            serde_json::from_str(&payload_str).map_err(|_| TranscriptError::CorruptDatabase {
                reason: "payload_json 解析失败".to_owned(),
            })?;
        let approval_card = decode_stored_approval_card(
            delta.approval_card,
            card_json_opt.as_deref(),
            "approval_card_json 解析失败",
        )?;
        let delegation = decode_stored_delegation(delta.delegation, del_json_opt.as_deref())?;
        let subagent_session_id = normalize_opt_nonempty(if sub_str.trim().is_empty() {
            delta.subagent_session_id
        } else {
            Some(sub_str)
        });
        let kind: TimelineItemKind =
            serde_json::from_str(&format!("\"{kind_str}\"")).unwrap_or(TimelineItemKind::Unknown);
        let merge_mode: DeltaMergeMode =
            serde_json::from_str(&format!("\"{merge_str}\"")).unwrap_or(DeltaMergeMode::Unknown);
        items.push(StoredTimelineItem {
            root_session_id: root_session_id.to_owned(),
            generation,
            anchor_seq: u64::try_from(anchor_i64).unwrap_or(0),
            event_seq: u64::try_from(event_i64).unwrap_or(0),
            turn_index: turn_idx,
            item_key: delta.item_key,
            kind,
            merge_mode,
            is_complete: complete_i64 != 0,
            text: delta.text_delta.unwrap_or_default(),
            subagent_session_id,
            delegation,
            approval_card,
        });
    }
    Ok(items)
}

fn record_memory_gap(gap_sessions: &GapMap, root_session_id: &str, gen_token: &str) {
    if let Ok(mut map) = gap_sessions.lock() {
        map.insert(root_session_id.to_owned(), gen_token.to_owned());
    }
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
    conn: Connection,
    blobs_dir: PathBuf,
    config: TranscriptStoreConfig,
    gap_sessions: GapMap,
    fail_next_write: Arc<AtomicBool>,
    block_writer_flag: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
struct PendingAnchor {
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
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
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

fn merge_into_batch(batch: &mut BTreeMap<BatchKey, PendingAnchor>, entry: TranscriptDeltaEntry) {
    let gen_token = entry.stamp.generation().encode_token();
    let key = (
        entry.root_session_id.clone(),
        gen_token.clone(),
        entry.stamp.anchor_seq().get(),
    );
    let new_text = entry.delta.text_delta.unwrap_or_default();
    let new_sub = normalize_opt_nonempty(entry.delta.subagent_session_id);
    let new_del = entry.delta.delegation;
    let new_card = entry.delta.approval_card;

    if let Some(existing) = batch.get_mut(&key) {
        existing.event_seq = existing.event_seq.max(entry.stamp.event_seq().get());
        existing.turn_index = entry.delta.turn_index;
        existing.item_kind = entry.delta.kind;
        existing.is_complete |= entry.delta.is_complete;
        existing.item_key = entry.delta.item_key;
        if existing.subagent_session_id.is_none() && new_sub.is_some() {
            existing.subagent_session_id = new_sub;
        }
        if let Some(del) = new_del {
            existing.delegation = Some(del);
        }
        if let Some(card) = new_card {
            existing.approval_card = Some(card);
        }
        match entry.merge_mode {
            DeltaMergeMode::Replace => {
                existing.merge_mode = DeltaMergeMode::Replace;
                existing.text = new_text;
            }
            DeltaMergeMode::Append | DeltaMergeMode::Unknown => {
                // 若批内已有记录为 Replace，追加正文后必须粘滞保持 Replace 语义！
                existing.text.push_str(&new_text);
            }
        }
    } else {
        batch.insert(
            key,
            PendingAnchor {
                root_session_id: entry.root_session_id,
                generation_token: gen_token,
                anchor_seq: entry.stamp.anchor_seq().get(),
                event_seq: entry.stamp.event_seq().get(),
                turn_index: entry.delta.turn_index,
                item_kind: entry.delta.kind,
                merge_mode: entry.merge_mode,
                is_complete: entry.delta.is_complete,
                item_key: entry.delta.item_key,
                text: new_text,
                subagent_session_id: new_sub,
                delegation: new_del,
                approval_card: new_card,
            },
        );
    }
}

struct BatchAccumulator {
    batch: BTreeMap<BatchKey, PendingAnchor>,
    count: usize,
    window_start: Option<Instant>,
}

impl BatchAccumulator {
    const fn new() -> Self {
        Self {
            batch: BTreeMap::new(),
            count: 0,
            window_start: None,
        }
    }

    fn flush_into(&mut self, ctx: &mut WriterLoopContext) {
        flush_batch(ctx, &mut self.batch);
        self.count = 0;
        self.window_start = None;
    }
}

fn run_writer_loop(mut ctx: WriterLoopContext, rx: &mpsc::Receiver<WriteCmd>) {
    let mut acc = BatchAccumulator::new();

    loop {
        while ctx.block_writer_flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }

        let cmd = if let Some(started) = acc.window_start {
            let rem = ctx.config.flush_window.saturating_sub(started.elapsed());
            if rem.is_zero() || acc.count >= ctx.config.max_batch_size {
                acc.flush_into(&mut ctx);
                continue;
            }
            match rx.recv_timeout(rem) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => {
                    acc.flush_into(&mut ctx);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    acc.flush_into(&mut ctx);
                    break;
                }
            }
        } else {
            match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            }
        };

        if handle_writer_command(&mut ctx, &mut acc, cmd) {
            break;
        }
    }
}

fn handle_writer_command(
    ctx: &mut WriterLoopContext,
    acc: &mut BatchAccumulator,
    cmd: WriteCmd,
) -> bool {
    match cmd {
        WriteCmd::AppendDelta(entry) => {
            if acc.window_start.is_none() {
                acc.window_start = Some(Instant::now());
            }
            merge_into_batch(&mut acc.batch, *entry);
            acc.count += 1;
            if acc.count >= ctx.config.max_batch_size {
                acc.flush_into(ctx);
            }
            false
        }
        WriteCmd::MarkActive {
            root_session_id,
            reply,
        } => {
            acc.flush_into(ctx);
            let _ = reply.send(exec_mark_active(&ctx.conn, &root_session_id));
            false
        }
        WriteCmd::FlushSessionClean {
            root_session_id,
            reply,
        } => {
            acc.flush_into(ctx);
            let _ = reply.send(exec_flush_session_clean(ctx, &root_session_id));
            false
        }
        WriteCmd::FlushPendingKeepDirty { reply } => {
            // 排空当前写线程合并批量窗口，但严禁移除 active_dirty_sessions 脏标记。
            acc.flush_into(ctx);
            let _ = reply.send(Ok(()));
            false
        }
        WriteCmd::DeleteSessionHard {
            root_session_id,
            reply,
        } => {
            acc.batch.retain(|(sid, _, _), _| sid != &root_session_id);
            acc.flush_into(ctx);
            let _ = reply.send(exec_delete_session_hard(ctx, &root_session_id));
            false
        }
        WriteCmd::Shutdown { reply } => {
            acc.flush_into(ctx);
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
            reply,
        } => {
            let res = exec_stage_ephemeral_blob(
                ctx,
                &blob_id,
                &owner_client_id,
                &media_type,
                &bytes,
                expires_at_ms,
            );
            let _ = reply.send(res);
        }
        WriteCmd::ClaimForSession {
            blob_ids,
            root_session_id,
            owner_client_id,
            now_ms,
            reply,
        } => {
            let res =
                exec_claim_for_session(ctx, &blob_ids, &root_session_id, &owner_client_id, now_ms);
            let _ = reply.send(res);
        }
        WriteCmd::ReleaseEphemeral {
            blob_id,
            owner_client_id,
            reply,
        } => {
            let _ = reply.send(exec_release_ephemeral(ctx, &blob_id, &owner_client_id));
        }
        WriteCmd::ReleaseOwnerLeases {
            owner_client_id,
            reply,
        } => {
            let _ = reply.send(exec_release_owner_leases(ctx, &owner_client_id));
        }
        WriteCmd::PurgeExpiredBlobs { now_ms, reply } => {
            let _ = reply.send(exec_purge_expired_blobs(ctx, now_ms));
        }
        WriteCmd::AppendDelta(_)
        | WriteCmd::MarkActive { .. }
        | WriteCmd::FlushSessionClean { .. }
        | WriteCmd::FlushPendingKeepDirty { .. }
        | WriteCmd::DeleteSessionHard { .. }
        | WriteCmd::Shutdown { .. } => {}
    }
}

fn flush_batch(ctx: &mut WriterLoopContext, batch: &mut BTreeMap<BatchKey, PendingAnchor>) {
    if batch.is_empty() {
        return;
    }
    let items: Vec<PendingAnchor> = std::mem::take(batch).into_values().collect();
    if ctx.fail_next_write.swap(false, Ordering::SeqCst) {
        mark_batch_gap(ctx, &items);
        return;
    }
    if apply_batch_tx(&mut ctx.conn, &ctx.gap_sessions, &items).is_err() {
        mark_batch_gap(ctx, &items);
    }
}

fn mark_batch_gap(ctx: &mut WriterLoopContext, items: &[PendingAnchor]) {
    let mut seen: HashMap<String, String> = HashMap::new();
    for item in items {
        record_memory_gap(
            &ctx.gap_sessions,
            &item.root_session_id,
            &item.generation_token,
        );
        seen.insert(item.root_session_id.clone(), item.generation_token.clone());
    }
    let now = now_unix_ms();
    if let Ok(tx) = ctx.conn.transaction() {
        for (sid, gen_tok) in seen {
            let _ = persist_session_gap_row(&tx, &sid, &gen_tok, now);
        }
        let _ = tx.commit();
    }
}

fn persist_session_gap_row(
    tx: &rusqlite::Transaction<'_>,
    root_session_id: &str,
    gen_token: &str,
    now_ms: i64,
) -> Result<(), rusqlite::Error> {
    tx.execute(
        "INSERT INTO transcript_sessions (root_session_id, generation, last_event_seq, has_write_gap, updated_at_ms)
         VALUES (?1, ?2, 0, 1, ?3)
         ON CONFLICT(root_session_id) DO UPDATE SET
           has_write_gap = CASE WHEN transcript_sessions.generation = excluded.generation THEN 1 ELSE excluded.has_write_gap END,
           generation = excluded.generation,
           updated_at_ms = excluded.updated_at_ms",
        params![root_session_id, gen_token, now_ms],
    )?;
    Ok(())
}

fn apply_batch_tx(
    conn: &mut Connection,
    gap_sessions: &GapMap,
    items: &[PendingAnchor],
) -> Result<(), TranscriptError> {
    let now_ms = now_unix_ms();
    let tx = conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启批量落盘事务", err))?;

    let mut session_watermarks: HashMap<String, (String, u64)> = HashMap::new();
    for item in items {
        upsert_single_anchor_event(&tx, item)?;
        let entry = session_watermarks
            .entry(item.root_session_id.clone())
            .or_insert_with(|| (item.generation_token.clone(), item.event_seq));
        if entry.0 == item.generation_token {
            entry.1 = entry.1.max(item.event_seq);
        } else {
            *entry = (item.generation_token.clone(), item.event_seq);
        }
    }

    let gap_snapshot = gap_sessions
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
    for (sid, (gen_tok, seq)) in session_watermarks {
        upsert_session_watermark(&tx, &sid, &gen_tok, seq, &gap_snapshot, now_ms)?;
    }

    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交批量落盘事务", err))?;
    Ok(())
}

fn decode_stored_approval_card(
    delta_card: Option<ApprovalCardPayload>,
    card_json: Option<&str>,
    corrupt_reason: &'static str,
) -> Result<Option<ApprovalCardPayload>, TranscriptError> {
    if let Some(card) = delta_card {
        return Ok(Some(card));
    }
    match card_json {
        Some(raw_card) => serde_json::from_str::<ApprovalCardPayload>(raw_card)
            .map(Some)
            .map_err(|_| TranscriptError::CorruptDatabase {
                reason: corrupt_reason.to_owned(),
            }),
        None => Ok(None),
    }
}

fn decode_stored_delegation(
    delta_delegation: Option<SubagentDelegationPayload>,
    delegation_json: Option<&str>,
) -> Result<Option<SubagentDelegationPayload>, TranscriptError> {
    if let Some(del) = delta_delegation {
        return Ok(Some(del));
    }
    match delegation_json {
        Some(raw_del) => serde_json::from_str::<SubagentDelegationPayload>(raw_del)
            .map(Some)
            .map_err(|_| TranscriptError::CorruptDatabase {
                reason: "delegation_json 解析失败".to_owned(),
            }),
        None => Ok(None),
    }
}

struct ExistingAnchorRow {
    merge_mode: String,
    payload_json: String,
    card_json: Option<String>,
    subagent_str: String,
    delegation_json: Option<String>,
}

struct MergedAnchorExisting {
    merge_mode: String,
    text: String,
    subagent_session_id: Option<String>,
    delegation: Option<SubagentDelegationPayload>,
    approval_card: Option<ApprovalCardPayload>,
}

fn resolve_merged_anchor_payload(
    existing: Option<ExistingAnchorRow>,
    item: &PendingAnchor,
    merge_str: String,
) -> Result<MergedAnchorExisting, TranscriptError> {
    let Some(old) = existing else {
        return Ok(MergedAnchorExisting {
            merge_mode: merge_str,
            text: item.text.clone(),
            subagent_session_id: None,
            delegation: None,
            approval_card: None,
        });
    };
    let old_delta: TimelineDelta =
        serde_json::from_str(&old.payload_json).map_err(|_| TranscriptError::CorruptDatabase {
            reason: "已有 payload_json 损坏".to_owned(),
        })?;
    let existing_card = decode_stored_approval_card(
        old_delta.approval_card,
        old.card_json.as_deref(),
        "已有 approval_card_json 损坏",
    )?;
    let existing_del =
        decode_stored_delegation(old_delta.delegation, old.delegation_json.as_deref())?;
    let existing_sub = normalize_opt_nonempty(if old.subagent_str.trim().is_empty() {
        old_delta.subagent_session_id
    } else {
        Some(old.subagent_str)
    });
    if item.merge_mode == DeltaMergeMode::Replace {
        return Ok(MergedAnchorExisting {
            merge_mode: "replace".to_owned(),
            text: item.text.clone(),
            subagent_session_id: existing_sub,
            delegation: existing_del,
            approval_card: existing_card,
        });
    }
    let mut combined = old_delta.text_delta.unwrap_or_default();
    combined.push_str(&item.text);
    // 跨批粘滞规则：若库内原行已是 Replace，追加文本后仍必须保持 Replace！
    let sticky_merge = if old.merge_mode == "replace" {
        "replace".to_owned()
    } else {
        merge_str
    };
    Ok(MergedAnchorExisting {
        merge_mode: sticky_merge,
        text: combined,
        subagent_session_id: existing_sub,
        delegation: existing_del,
        approval_card: existing_card,
    })
}

fn upsert_single_anchor_event(
    tx: &rusqlite::Transaction<'_>,
    item: &PendingAnchor,
) -> Result<(), TranscriptError> {
    let item_kind_str = enum_to_snake_str(&item.item_kind);
    let merge_str = enum_to_snake_str(&item.merge_mode);

    let existing = tx
        .query_row(
            "SELECT merge_mode, payload_json, approval_card_json, subagent_session_id, delegation_json
             FROM transcript_events
             WHERE root_session_id = ?1 AND generation = ?2 AND anchor_seq = ?3",
            params![
                item.root_session_id,
                item.generation_token,
                i64::try_from(item.anchor_seq).unwrap_or(i64::MAX),
            ],
            |r| {
                Ok(ExistingAnchorRow {
                    merge_mode: r.get(0)?,
                    payload_json: r.get(1)?,
                    card_json: r.get(2)?,
                    subagent_str: r.get(3)?,
                    delegation_json: r.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|err| TranscriptError::sqlite("查询已有锚点事件", err))?;

    let merged = resolve_merged_anchor_payload(existing, item, merge_str)?;
    let final_subagent = merged
        .subagent_session_id
        .or_else(|| item.subagent_session_id.clone());
    let final_delegation = item.delegation.clone().or(merged.delegation);
    let final_card = item.approval_card.clone().or(merged.approval_card);
    let approval_card_json =
        serialize_optional_json(final_card.as_ref(), "序列化 ApprovalCardPayload 失败")?;
    let delegation_json = serialize_optional_json(
        final_delegation.as_ref(),
        "序列化 SubagentDelegationPayload 失败",
    )?;

    let delta_payload = TimelineDelta {
        item_key: item.item_key.clone(),
        kind: item.item_kind,
        turn_index: item.turn_index,
        is_complete: item.is_complete,
        text_delta: Some(merged.text),
        subagent_session_id: final_subagent.clone(),
        delegation: final_delegation.clone(),
        approval_card: final_card,
    };
    let payload_json =
        serde_json::to_string(&delta_payload).map_err(|_| TranscriptError::InvalidArgument {
            context: "序列化 TimelineDelta 失败",
        })?;
    let subagent_col = final_subagent.as_deref().unwrap_or("");

    tx.execute(
        "INSERT INTO transcript_events (
            root_session_id, generation, anchor_seq, event_seq, turn_index,
            item_kind, merge_mode, is_complete, payload_json, approval_card_json,
            subagent_session_id, delegation_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(root_session_id, generation, anchor_seq) DO UPDATE SET
            event_seq = MAX(transcript_events.event_seq, excluded.event_seq),
            turn_index = excluded.turn_index,
            item_kind = excluded.item_kind,
            merge_mode = excluded.merge_mode,
            is_complete = MAX(transcript_events.is_complete, excluded.is_complete),
            payload_json = excluded.payload_json,
            approval_card_json = COALESCE(excluded.approval_card_json, transcript_events.approval_card_json),
            subagent_session_id = CASE
                WHEN transcript_events.subagent_session_id = '' THEN excluded.subagent_session_id
                ELSE transcript_events.subagent_session_id
            END,
            delegation_json = COALESCE(excluded.delegation_json, transcript_events.delegation_json)",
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
        ],
    )
    .map_err(|err| TranscriptError::sqlite("写入 transcript_events", err))?;

    if let Some(del) = final_delegation {
        upsert_session_subagent_row(tx, item, &del)?;
    }
    Ok(())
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
    gap_snapshot: &HashMap<String, String>,
    now_ms: i64,
) -> Result<(), TranscriptError> {
    let mem_gap = i64::from(u8::from(
        gap_snapshot.get(sid).map(String::as_str) == Some(gen_tok),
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
        persist_session_gap_row(&tx, root_session_id, &gen_tok, now_ms)
            .map_err(|err| TranscriptError::sqlite("持久化写入缺口", err))?;
    }
    tx.execute(
        "DELETE FROM active_dirty_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("移除 active_dirty_sessions", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交清理脏表事务", err))?;
    Ok(())
}

fn exec_shutdown_clean(ctx: &mut WriterLoopContext) -> Result<(), TranscriptError> {
    let now_ms = now_unix_ms();
    let gaps: Vec<(String, String)> = ctx
        .gap_sessions
        .lock()
        .ok()
        .map(|g| g.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启停机排空事务", err))?;
    for (sid, gen_tok) in gaps {
        persist_session_gap_row(&tx, &sid, &gen_tok, now_ms)
            .map_err(|err| TranscriptError::sqlite("停机持久化缺口", err))?;
    }
    tx.execute("DELETE FROM active_dirty_sessions", [])
        .map_err(|err| TranscriptError::sqlite("停机清空 active_dirty_sessions", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交停机排空事务", err))?;
    Ok(())
}

fn exec_put_blob(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    root_session_id: Option<&str>,
    media_type: &str,
    bytes: &[u8],
    expires_at_ms: Option<i64>,
) -> Result<StoredBlobMeta, TranscriptError> {
    let (sha256_hex, byte_len) = write_blob_atomic(&ctx.blobs_dir, blob_id, bytes)?;
    let is_ephemeral = expires_at_ms.is_some();
    let now_ms = now_unix_ms();

    let db_res = ctx.conn.execute(
        "INSERT INTO blobs (blob_id, root_session_id, media_type, byte_len, sha256_hex, is_ephemeral, expires_at_ms, created_at_ms, owner_client_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)
         ON CONFLICT(blob_id) DO UPDATE SET
           root_session_id = excluded.root_session_id,
           media_type = excluded.media_type,
           byte_len = excluded.byte_len,
           sha256_hex = excluded.sha256_hex,
           is_ephemeral = excluded.is_ephemeral,
           expires_at_ms = excluded.expires_at_ms,
           owner_client_id = NULL",
        params![
            blob_id,
            root_session_id,
            media_type,
            i64::try_from(byte_len).unwrap_or(i64::MAX),
            sha256_hex,
            i64::from(u8::from(is_ephemeral)),
            expires_at_ms,
            now_ms,
        ],
    );
    if let Err(err) = db_res {
        let _ = remove_blob_file(&ctx.blobs_dir, blob_id);
        return Err(TranscriptError::sqlite("写入 Blob 元数据", err));
    }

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
) -> Result<StoredBlobMeta, TranscriptError> {
    if bytes.len() > ctx.config.max_ephemeral_blob_bytes {
        return Err(TranscriptError::PayloadTooLarge {
            byte_len: bytes.len(),
            limit_bytes: ctx.config.max_ephemeral_blob_bytes,
        });
    }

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

    let insert_res = tx.execute(
        "INSERT INTO blobs (blob_id, root_session_id, media_type, byte_len, sha256_hex, is_ephemeral, expires_at_ms, created_at_ms, owner_client_id)
         VALUES (?1, NULL, ?2, ?3, ?4, 1, ?5, ?6, ?7)",
        params![
            blob_id,
            media_type,
            i64::try_from(byte_len).unwrap_or(i64::MAX),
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
    now_ms: i64,
) -> Result<Vec<StoredBlobMeta>, TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启转正临时 Blob 事务", err))?;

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
        if candidate.owner_client_id.as_deref() != Some(owner_client_id) {
            return Err(TranscriptError::BlobLeaseError {
                context: "无权认领非本客户端暂存的临时 Blob",
            });
        }
        if candidate.expires_at_ms.is_none_or(|exp| exp <= now_ms) {
            return Err(TranscriptError::BlobLeaseError {
                context: "临时 Blob 租约已过期",
            });
        }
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
    }

    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交转正临时 Blob 事务", err))?;
    Ok(metas)
}

fn exec_release_ephemeral(
    ctx: &mut WriterLoopContext,
    blob_id: &str,
    owner_client_id: &str,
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
        // 不存在或已释放保持幂等成功，顺带确保无遗留孤儿磁盘文件。
        drop(tx);
        return remove_blob_file(&ctx.blobs_dir, blob_id);
    };
    if is_eph == 0 {
        return Err(TranscriptError::BlobLeaseError {
            context: "已转正持久 Blob 禁止释放",
        });
    }
    if row_owner.as_deref() != Some(owner_client_id) {
        return Err(TranscriptError::BlobLeaseError {
            context: "无权释放非本客户端暂存的临时 Blob",
        });
    }

    tx.execute(
        "DELETE FROM blobs WHERE blob_id = ?1 AND is_ephemeral = 1 AND owner_client_id = ?2",
        params![blob_id, owner_client_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除临时 Blob 元数据", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交释放临时 Blob 事务", err))?;

    remove_blob_file(&ctx.blobs_dir, blob_id)
}

fn exec_release_owner_leases(
    ctx: &mut WriterLoopContext,
    owner_client_id: &str,
) -> Result<usize, TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启批量清理归属租约事务", err))?;

    let ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT blob_id FROM blobs WHERE is_ephemeral = 1 AND owner_client_id = ?1")
            .map_err(|err| TranscriptError::sqlite("查询归属临时 Blob", err))?;
        let rows = stmt
            .query_map(params![owner_client_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历归属临时 Blob", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取归属临时 Blob ID", err))?
    };

    tx.execute(
        "DELETE FROM blobs WHERE is_ephemeral = 1 AND owner_client_id = ?1",
        params![owner_client_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除归属临时 Blob 元数据", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交批量清理归属租约事务", err))?;

    let mut deleted = 0_usize;
    for id in &ids {
        if validate_blob_id(id).is_ok() && remove_blob_file(&ctx.blobs_dir, id).is_ok() {
            deleted += 1;
        }
    }
    Ok(deleted)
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

    let mut deleted_count = 0_usize;
    for id in &ids {
        if validate_blob_id(id).is_ok() && remove_blob_file(&ctx.blobs_dir, id).is_ok() {
            deleted_count += 1;
        }
    }
    let tmp_removed = remove_stale_orphan_tmps(&ctx.blobs_dir, now_ms, ctx.config.orphan_tmp_grace);
    Ok(deleted_count + tmp_removed)
}

fn exec_delete_session_hard(
    ctx: &mut WriterLoopContext,
    root_session_id: &str,
) -> Result<(), TranscriptError> {
    let tx = ctx
        .conn
        .transaction()
        .map_err(|err| TranscriptError::sqlite("开启硬删除事务", err))?;

    let blob_ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT blob_id FROM blobs WHERE root_session_id = ?1")
            .map_err(|err| TranscriptError::sqlite("查询会话关联 Blob", err))?;
        let rows = stmt
            .query_map(params![root_session_id], |r| r.get::<_, String>(0))
            .map_err(|err| TranscriptError::sqlite("遍历会话关联 Blob", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| TranscriptError::sqlite("读取会话 Blob ID", err))?
    };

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
        "DELETE FROM active_dirty_sessions WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 active_dirty_sessions", err))?;
    tx.execute(
        "DELETE FROM blobs WHERE root_session_id = ?1",
        params![root_session_id],
    )
    .map_err(|err| TranscriptError::sqlite("删除 blobs 元数据", err))?;
    tx.commit()
        .map_err(|err| TranscriptError::sqlite("提交硬删除事务", err))?;

    if let Ok(mut g) = ctx.gap_sessions.lock() {
        g.remove(root_session_id);
    }
    for id in &blob_ids {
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
