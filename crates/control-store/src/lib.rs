//! 宿主物理独占控制面数据库（`control.db`）实现。
//!
//! 关键约束：
//! - 打开已有非空数据库前，先以只读短连接设置 `busy_timeout = 0` 检查 `PRAGMA user_version`，高版本立即拒启且零字节触碰；
//! - 专用单写线程 `auriga-control-writer` 持有读写连接，先后设置 `busy_timeout = 0`、`locking_mode = EXCLUSIVE`、
//!   `journal_mode = WAL`、`synchronous = FULL`、`foreign_keys = ON`，并立即执行 `BEGIN EXCLUSIVE; COMMIT;` 激活持久化文件独占锁；
//! - 仅支持只前进版本迁移，迁移前通过 `rusqlite::backup::Backup` 执行在线备份并按上限轮转保留，迁移失败在单事务内原子回滚。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

pub mod extensions;
mod records;
pub mod recovery;
use auriga_protocol::ContractErrorCategory;
mod receipt;
mod receipt_keys;
pub use receipt::ApprovedDevice;
use receipt_keys::{ReceiptKeys, delete_keys};
mod migrate_receipts;
pub use records::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, backup::Backup, params};
use sha2::{Digest, Sha256};

/// 当前程序支持的 `control.db` 结构版本号。
pub const CURRENT_CONTROL_SCHEMA_VERSION: u32 = 9;

/// `v1 -> v2` 增量只前进迁移 SQL（新增持久命令幂等表与权限审批最小来源审计表）。
const MIGRATION_V1_TO_V2_SQL: &str = "
CREATE TABLE IF NOT EXISTS command_idempotency (
  client_id     TEXT NOT NULL,
  request_id    TEXT NOT NULL,
  fingerprint   TEXT NOT NULL,
  outcome_json  TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (client_id, request_id)
);

CREATE INDEX IF NOT EXISTS idx_command_idempotency_client_time
  ON command_idempotency (client_id, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS approval_audit (
  audit_id           INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id         TEXT NOT NULL,
  approval_id        TEXT NOT NULL,
  decision           TEXT NOT NULL,
  selected_option_id TEXT,
  source_channel     TEXT NOT NULL,
  source_actor       TEXT NOT NULL,
  decided_at_ms      INTEGER NOT NULL,
  UNIQUE (session_id, approval_id)
);
";

/// `v2 -> v3` 增量只前进迁移 SQL（为审批审计记录补充来源子 Agent 会话标识列）。
const MIGRATION_V2_TO_V3_SQL: &str = "
ALTER TABLE approval_audit ADD COLUMN subagent_session_id TEXT;
";

/// `v3 -> v4` 增量只前进迁移 SQL（新增节点权威身份单例表、已配对设备表及外部原生会话部分唯一索引）。
const MIGRATION_V3_TO_V4_SQL: &str = "
CREATE TABLE IF NOT EXISTS node_identity (
  singleton            INTEGER PRIMARY KEY CHECK (singleton = 1),
  node_id              TEXT NOT NULL,
  identity_fingerprint TEXT NOT NULL,
  created_at_ms        INTEGER NOT NULL,
  rotated_at_ms        INTEGER
);

CREATE TABLE IF NOT EXISTS paired_devices (
  device_id        TEXT PRIMARY KEY,
  role             TEXT NOT NULL,
  public_key_b64   TEXT NOT NULL,
  auth_generation  INTEGER NOT NULL,
  revoked          INTEGER NOT NULL DEFAULT 0,
  push_target_id   TEXT,
  record_signature TEXT,
  updated_at_ms    INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_ws_harness_native
  ON sessions (workspace_id, harness_id, native_session_id)
  WHERE native_session_id IS NOT NULL;
";

/// `v4 -> v5` 增量只前进迁移 SQL（新增节点签名保护的推送目标绑定表与中继索引）。
const MIGRATION_V4_TO_V5_SQL: &str = "
CREATE TABLE IF NOT EXISTS push_targets (
  client_device_id    TEXT PRIMARY KEY,
  notifier_device_id  TEXT NOT NULL,
  push_target_id      TEXT NOT NULL UNIQUE,
  hpke_public_key_b64 TEXT NOT NULL,
  auth_generation     INTEGER NOT NULL,
  record_signature    TEXT NOT NULL,
  updated_at_ms       INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_push_targets_notifier
  ON push_targets (notifier_device_id);
";

/// `v5 -> v6` 增量只前进迁移 SQL（为 `sessions` 表增加 Git Worktree 隔离元数据列）。
const MIGRATION_V5_TO_V6_SQL: &str = "
ALTER TABLE sessions ADD COLUMN git_branch TEXT;
ALTER TABLE sessions ADD COLUMN is_worktree INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN worktree_path TEXT;
ALTER TABLE sessions ADD COLUMN worktree_cleaned INTEGER NOT NULL DEFAULT 0;
";

/// 可空登记仅表达已知来源。旧会话没有此行时三项均未知。
const MIGRATION_V7_TO_V8_SQL: &str = "
CREATE TABLE session_provenance (
    session_id TEXT PRIMARY KEY REFERENCES sessions(session_id) ON DELETE CASCADE,
    creation_source TEXT CHECK(creation_source IN ('internal','external')),
    first_managed_at_ms INTEGER,
    history_origin TEXT CHECK(history_origin IN ('internal','includes_external'))
);
CREATE TABLE transcript_recovery (
    session_id TEXT PRIMARY KEY,
    generation TEXT NOT NULL,
    pair_id TEXT NOT NULL,
    close_receipt TEXT,
    watermark INTEGER NOT NULL,
    pending_action TEXT CHECK(pending_action IN ('active','revert','delete')),
    run_id TEXT,
    revert_from_turn INTEGER
);
";

/// 默认内置只前进迁移脚本表（`v1 -> v2 -> v3 -> v4 -> v5 -> v6 -> v7 -> v8 -> v9`）。
pub const DEFAULT_MIGRATIONS: &[MigrationStep<'static>] = &[
    MigrationStep {
        target_version: 2,
        sql: MIGRATION_V1_TO_V2_SQL,
    },
    MigrationStep {
        target_version: 3,
        sql: MIGRATION_V2_TO_V3_SQL,
    },
    MigrationStep {
        target_version: 4,
        sql: MIGRATION_V3_TO_V4_SQL,
    },
    MigrationStep {
        target_version: 5,
        sql: MIGRATION_V4_TO_V5_SQL,
    },
    MigrationStep {
        target_version: 6,
        sql: MIGRATION_V5_TO_V6_SQL,
    },
    MigrationStep {
        target_version: 7,
        sql: extensions::SCHEMA,
    },
    MigrationStep {
        target_version: 8,
        sql: MIGRATION_V7_TO_V8_SQL,
    },
    MigrationStep {
        target_version: 9,
        sql: "-- typed receipts v9",
    },
];

static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 控制面数据库运行配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControlStoreConfig {
    /// 专用单写线程有界请求队列容量（默认 `256`）。
    pub queue_capacity: usize,
    /// 迁移前在线备份最多保留的最近副本份数（默认 `5`）。
    pub max_backups: usize,
}

impl Default for ControlStoreConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 256,
            max_backups: 5,
        }
    }
}

/// 单步只前进结构迁移定义（从 `target_version - 1` 升级到 `target_version`）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigrationStep<'a> {
    /// 升级完成后的目标版本号。
    pub target_version: u32,
    /// 在单个事务内执行的迁移 SQL 语句。
    pub sql: &'a str,
}

/// 打开或迁移 `control.db` 时的错误类型。
pub enum ControlStoreInitError {
    /// 数据库结构版本高于当前宿主程序支持版本（零字节改写拒启）。
    IncompatibleNewerSchema {
        /// 文件中的 `PRAGMA user_version`。
        found: u32,
        /// 当前程序支持上限。
        supported: u32,
    },
    /// 数据库文件正被其他活跃宿主持有独占锁或争用超时。
    DatabaseLocked {
        /// 错误说明。
        reason: String,
    },
    /// 迁移前创建在线备份失败。
    BackupFailed {
        /// 错误说明。
        reason: String,
    },
    /// 只前进迁移执行失败（已自动回滚并保留备份）。
    MigrationFailed {
        /// 尝试升级的目标版本。
        target_version: u32,
        /// 失败原因。
        reason: String,
    },
    /// 文件系统 I/O 错误。
    Io(std::io::Error),
    /// 底层 SQLite 引擎错误。
    Sqlite(String),
}

impl fmt::Debug for ControlStoreInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl fmt::Display for ControlStoreInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleNewerSchema { found, supported } => write!(
                f,
                "control.db 版本过高（发现 v{found}，当前仅支持 <= v{supported}），已只读拒启"
            ),
            Self::DatabaseLocked { .. } => f.write_str("control.db 已被独占锁定"),
            Self::BackupFailed { .. } => f.write_str("control.db 在线备份失败"),
            Self::MigrationFailed { target_version, .. } => {
                write!(f, "control.db 迁移至 v{target_version} 失败")
            }
            Self::Io(_) => f.write_str("control.db 文件操作失败"),
            Self::Sqlite(_) => f.write_str("control.db 数据库操作失败"),
        }
    }
}

impl std::error::Error for ControlStoreInitError {}

const PURGE_BATCH: &str = "DELETE FROM command_idempotency WHERE rowid IN (SELECT rowid FROM command_idempotency WHERE created_at_ms<=?1 ORDER BY created_at_ms LIMIT 128)";
enum ControlDbRequest {
    PurgeReceipts(i64, mpsc::SyncSender<Result<usize, ControlStoreError>>),
    Transcript(recovery::Request),
    Extension(extensions::Request),
    Readiness {
        reply: mpsc::SyncSender<Result<StoreReadiness, ControlStoreError>>,
    },
    RegisterWorkspace {
        record: WorkspaceRecord,
        reply: mpsc::SyncSender<Result<WorkspaceRecord, ControlStoreError>>,
    },
    GetWorkspace {
        workspace_id: String,
        reply: mpsc::SyncSender<Result<Option<WorkspaceRecord>, ControlStoreError>>,
    },
    ListWorkspaces {
        reply: mpsc::SyncSender<Result<Vec<WorkspaceRecord>, ControlStoreError>>,
    },
    CreateSession {
        record: SessionRecord,
        reply: mpsc::SyncSender<Result<SessionRecord, ControlStoreError>>,
    },
    GetSession {
        session_id: String,
        reply: mpsc::SyncSender<Result<Option<SessionRecord>, ControlStoreError>>,
    },
    ListSessions {
        include_archived: bool,
        reply: mpsc::SyncSender<Result<Vec<SessionRecord>, ControlStoreError>>,
    },
    UpdateSessionTitle {
        session_id: String,
        title: Option<String>,
        updated_at_ms: i64,
        reply: mpsc::SyncSender<Result<SessionRecord, ControlStoreError>>,
    },
    BindNativeSessionId {
        session_id: String,
        native_session_id: String,
        updated_at_ms: i64,
        reply: mpsc::SyncSender<Result<SessionRecord, ControlStoreError>>,
    },
    CheckPersistentIdempotency {
        client_id: String,
        request_id: String,
        fingerprint: String,
        now_ms: i64,
        window_ms: i64,
        reply: mpsc::SyncSender<Result<PersistentIdempotencyLookup, ControlStoreError>>,
    },
    RecordPersistentIdempotency {
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
        reply: mpsc::SyncSender<Result<(), ControlStoreError>>,
    },
    RecordApprovalAudit {
        record: ApprovalAuditRecord,
        reply: mpsc::SyncSender<Result<(), ControlStoreError>>,
    },
    FinalizeApprovalAudit {
        session_id: String,
        approval_id: String,
        committed: bool,
        reply: mpsc::SyncSender<Result<(), ControlStoreError>>,
    },
    ListApprovalAudits {
        session_id: String,
        reply: mpsc::SyncSender<Result<Vec<ApprovalAuditRecord>, ControlStoreError>>,
    },
    SetSessionArchived {
        session_id: String,
        archived: bool,
        updated_at_ms: i64,
        reply: mpsc::SyncSender<Result<SessionRecord, ControlStoreError>>,
    },
    MarkSessionWorktreeCleaned {
        session_id: String,
        cleaned: bool,
        updated_at_ms: i64,
        reply: mpsc::SyncSender<Result<SessionRecord, ControlStoreError>>,
    },
    DeleteSessionHard {
        session_id: String,
        reply: mpsc::SyncSender<Result<bool, ControlStoreError>>,
    },
    FindSessionByNativeId {
        workspace_id: String,
        harness_id: String,
        native_session_id: String,
        reply: mpsc::SyncSender<Result<Option<SessionRecord>, ControlStoreError>>,
    },
    GetOrInitNodeIdentity {
        default_node_id: String,
        default_fingerprint: String,
        now_ms: i64,
        reply: mpsc::SyncSender<Result<NodeIdentityRecord, ControlStoreError>>,
    },
    RotateNodeIdentityAndClearPairedDevices {
        new_node_id: String,
        new_fingerprint: String,
        now_ms: i64,
        reply: mpsc::SyncSender<Result<NodeIdentityRecord, ControlStoreError>>,
    },
    UpsertPairedDeviceRecord {
        record: PairedDeviceRecord,
        reply: mpsc::SyncSender<Result<(), ControlStoreError>>,
    },
    ApproveOrRepairDeviceRecord {
        write: PairedDeviceWrite,
        sign_fn: TrustRecordSignFn,
        reply: mpsc::SyncSender<Result<PairedDeviceRecord, ControlStoreError>>,
    },
    RevokePairedDeviceRecord {
        device_id: String,
        now_ms: i64,
        sign_fn: TrustRecordSignFn,
        reply: mpsc::SyncSender<Result<Option<PairedDeviceRecord>, ControlStoreError>>,
    },
    ListPairedDeviceRecords {
        reply: mpsc::SyncSender<Result<Vec<PairedDeviceRecord>, ControlStoreError>>,
    },
    BackupOnlineToPath {
        dest_sqlite_path: PathBuf,
        reply: mpsc::SyncSender<Result<ControlBackupMetadata, ControlStoreError>>,
    },
    UpsertPushTargetRecord {
        record: PushTargetRecord,
        reply: mpsc::SyncSender<Result<PushTargetRecord, ControlStoreError>>,
    },
    DeletePushTargetForClient {
        client_device_id: String,
        reply: mpsc::SyncSender<Result<Option<String>, ControlStoreError>>,
    },
    ListPushTargetRecords {
        reply: mpsc::SyncSender<Result<Vec<PushTargetRecord>, ControlStoreError>>,
    },
    Shutdown {
        reply: mpsc::SyncSender<Result<(), ControlStoreError>>,
    },
}

/// 基于专用单写线程与 `EXCLUSIVE` 锁的 `control.db` SQLite 持久化实现。
#[derive(Debug)]
pub struct SqliteControlStore {
    db_path: PathBuf,
    tx: Mutex<Option<SyncSender<ControlDbRequest>>>,
    writer_handle: Mutex<Option<JoinHandle<()>>>,
    catalog_revision: Arc<AtomicU64>,
    receipt_keys: Arc<ReceiptKeys>,
}

impl SqliteControlStore {
    /// 只查已提交的键，不向专用写线程发送请求。
    /// # Errors
    /// 索引不可用时拒绝判重。
    pub fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        self.receipt_keys.contains(client, request, now, window)
    }

    /// 以默认支持版本（`v9`）及内置 [`DEFAULT_MIGRATIONS`] 打开、迁移或初始化 `control.db` 并获取运行期独占锁。
    ///
    /// # Errors
    ///
    /// 当文件版本高于当前支持版本、被其他进程持有独占锁或初始化/迁移失败时返回 [`ControlStoreInitError`]。
    pub fn open(
        db_path: impl AsRef<Path>,
        config: ControlStoreConfig,
    ) -> Result<Self, ControlStoreInitError> {
        Self::open_with_migrations(
            db_path,
            config,
            CURRENT_CONTROL_SCHEMA_VERSION,
            DEFAULT_MIGRATIONS,
        )
    }

    /// 使用受控迁移步骤表打开并按需在线备份后升级 `control.db`。
    ///
    /// # Errors
    ///
    /// - 已有库版本高于 `supported_version` 时立即只读拒启并返回 [`ControlStoreInitError::IncompatibleNewerSchema`]（零字节修改）；
    /// - 在线备份失败或迁移事务中途报错时回滚并返回对应 [`ControlStoreInitError`]。
    pub fn open_with_migrations(
        db_path: impl AsRef<Path>,
        config: ControlStoreConfig,
        supported_version: u32,
        migrations: &[MigrationStep<'_>],
    ) -> Result<Self, ControlStoreInitError> {
        let db_path = db_path.as_ref().to_path_buf();
        if supported_version < CURRENT_CONTROL_SCHEMA_VERSION {
            return Err(ControlStoreInitError::Sqlite(format!(
                "supported_version ({supported_version}) 不能小于基础版本 v{CURRENT_CONTROL_SCHEMA_VERSION}"
            )));
        }

        // 第一步：已有非空文件必须先以纯只读模式检查版本，严禁在此前触发 WAL 或任何文件头改动。
        check_newer_schema_read_only(&db_path, supported_version)?;

        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(ControlStoreInitError::Io)?;
        }

        let owned_migrations: Vec<(u32, String)> = migrations
            .iter()
            .map(|step| (step.target_version, step.sql.to_owned()))
            .collect();

        let queue_cap = config.queue_capacity.max(1);
        let (tx, rx) = mpsc::sync_channel::<ControlDbRequest>(queue_cap);
        let (init_tx, init_rx) =
            mpsc::sync_channel::<Result<Arc<ReceiptKeys>, ControlStoreInitError>>(1);
        let thread_db_path = db_path.clone();
        let catalog_revision = Arc::new(AtomicU64::new(0));
        let writer_revision = Arc::clone(&catalog_revision);

        let handle = std::thread::Builder::new()
            .name("auriga-control-writer".to_owned())
            .spawn(move || {
                writer_thread_entry(
                    &thread_db_path,
                    config,
                    supported_version,
                    &owned_migrations,
                    &init_tx,
                    &rx,
                    &writer_revision,
                );
            })
            .map_err(ControlStoreInitError::Io)?;

        match init_rx.recv() {
            Ok(Ok(receipt_keys)) => Ok(Self {
                receipt_keys,
                db_path,
                tx: Mutex::new(Some(tx)),
                writer_handle: Mutex::new(Some(handle)),
                catalog_revision,
            }),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                Err(ControlStoreInitError::Sqlite(
                    "control.db 专用写线程初始化通道意外断开".to_owned(),
                ))
            }
        }
    }

    /// 返回绑定的 `control.db` 文件路径。
    #[must_use]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// 排空在途持久化请求、关闭数据库连接并等待专用写线程彻底退出释放独占锁。
    ///
    /// # Errors
    ///
    /// 写线程停止通信异常时返回 [`ControlStoreError::Unavailable`]。
    pub fn shutdown(&self) -> Result<(), ControlStoreError> {
        let sender = {
            let mut guard = self
                .tx
                .lock()
                .map_err(|_| ControlStoreError::Unavailable("控制面存储句柄锁异常".to_owned()))?;
            guard.take()
        };

        if let Some(tx) = sender {
            let (reply_tx, reply_rx) = mpsc::sync_channel(1);
            let _ = tx.send(ControlDbRequest::Shutdown { reply: reply_tx });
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

    /// 在单写线程上清理一批过期回执。
    /// # Errors
    /// 写线程或数据库不可用时返回存储错误。
    pub fn purge_receipts(&self, cutoff: i64) -> Result<usize, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::PurgeReceipts(cutoff, reply))
    }
    fn send_req<T>(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<T, ControlStoreError>>) -> ControlDbRequest,
    ) -> Result<T, ControlStoreError> {
        let sender = {
            let guard = self
                .tx
                .lock()
                .map_err(|_| ControlStoreError::Unavailable("控制面存储锁异常".to_owned()))?;
            guard
                .clone()
                .ok_or_else(|| ControlStoreError::Unavailable("控制面存储已停机关闭".to_owned()))?
        };
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        sender
            .send(build(reply_tx))
            .map_err(|_| ControlStoreError::Unavailable("控制面写线程不可用".to_owned()))?;
        reply_rx
            .recv()
            .map_err(|_| ControlStoreError::Unavailable("控制面写线程响应中断".to_owned()))?
    }
}

impl Drop for SqliteControlStore {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

impl SqliteControlStore {
    /// 返回当前存储实例的会话与工作区列表版本，供只读查询在本机复用。
    ///
    /// 任何可能改变列表内容或顺序的写入都必须在新结果可见前使旧版本失效。
    /// 此方法不做 I/O，无法保证版本有效时返回 `None`，调用方须重新读取。
    pub fn session_catalog_revision(&self) -> Option<u64> {
        // 与 shutdown 保持相同锁序。已停机或写线程异常退出时不能以缓存掩盖存储错误。
        let tx = self.tx.lock().ok()?;
        tx.as_ref()?;
        let writer = self.writer_handle.lock().ok()?;
        (!writer.as_ref()?.is_finished()).then(|| self.catalog_revision.load(Ordering::Acquire))
    }

    /// 读取当前控制面存储就绪与结构版本状态。
    ///
    /// # Errors
    ///
    /// 存储工作线程不可用或已停机时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
        self.send_req(|reply| ControlDbRequest::Readiness { reply })
            .map_err(ContractErrorCategory::from)
    }

    /// 幂等登记工作区记录。
    ///
    /// - 若相同 `canonical_path` 已登记：直接返回已有工作区记录；
    /// - 若同 `workspace_id` 已存在但绑定不同 `canonical_path`：返回 [`ControlStoreError::AlreadyExists`]。
    ///
    /// # Errors
    ///
    /// 必填字段空白返回 [`ControlStoreError::InvalidInput`]，冲突返回 [`ControlStoreError::AlreadyExists`]。
    pub fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError> {
        validate_workspace_record(&record)?;
        self.send_req(|reply| ControlDbRequest::RegisterWorkspace { record, reply })
    }

    /// 按 `workspace_id` 查询工作区记录。
    ///
    /// # Errors
    ///
    /// 查询不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    pub fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
        let workspace_id = workspace_id.to_owned();
        self.send_req(|reply| ControlDbRequest::GetWorkspace {
            workspace_id,
            reply,
        })
    }

    /// 查询全部已登记工作区（按 `created_at_ms` 升序、`workspace_id` 升序排列）。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    pub fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListWorkspaces { reply })
    }

    /// 创建主会话记录（要求目标 `workspace_id` 已存在）。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ControlStoreError::InvalidInput`]，工作区不存在返回 [`ControlStoreError::NotFound`]，
    /// `session_id` 已存在返回 [`ControlStoreError::AlreadyExists`]。
    pub fn create_session(
        &self,
        record: SessionRecord,
    ) -> Result<SessionRecord, ControlStoreError> {
        validate_session_record(&record)?;
        self.send_req(|reply| ControlDbRequest::CreateSession { record, reply })
    }

    /// 按 `session_id` 查询主会话记录。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    pub fn get_session(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError> {
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::GetSession { session_id, reply })
    }

    /// 查询主会话列表（按 `updated_at_ms` 倒序、`session_id` 升序排列）。
    ///
    /// 当 `include_archived == false` 时仅返回未归档会话。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    pub fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListSessions {
            include_archived,
            reply,
        })
    }

    /// 更新指定主会话的展示标题与最近更新时间。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    pub fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::UpdateSessionTitle {
            session_id,
            title,
            updated_at_ms,
            reply,
        })
    }

    /// 为指定主会话绑定下行 Harness 返回的原生会话标识并更新时间戳。
    ///
    /// # Errors
    ///
    /// `session_id` 或 `native_session_id` 空白返回 [`ControlStoreError::InvalidInput`]，
    /// 会话不存在返回 [`ControlStoreError::NotFound`]。
    pub fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        if native_session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "native_session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        let native_session_id = native_session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::BindNativeSessionId {
            session_id,
            native_session_id,
            updated_at_ms,
            reply,
        })
    }

    /// 在指定窗口内查询持久级命令幂等状态（超出 `window_ms` 的过期条目视作已淘汰并返回 `Fresh`）。
    ///
    /// # Errors
    ///
    /// 参数空白或窗口非法返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
        if client_id.trim().is_empty()
            || request_id.trim().is_empty()
            || fingerprint.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "client_id / request_id / fingerprint 不能为空".to_owned(),
            ));
        }
        if window_ms <= 0 {
            return Err(ControlStoreError::InvalidInput(
                "window_ms 必须大于 0".to_owned(),
            ));
        }
        let client_id = client_id.to_owned();
        let request_id = request_id.to_owned();
        let fingerprint = fingerprint.to_owned();
        self.send_req(|reply| ControlDbRequest::CheckPersistentIdempotency {
            client_id,
            request_id,
            fingerprint,
            now_ms,
            window_ms,
            reply,
        })
    }

    /// 持久化一条已完成的命令幂等记录，并按 `prune_before_ms` 与单客户端 `max_per_client` 上限静默淘汰旧记录。
    ///
    /// # Errors
    ///
    /// - 参数空白返回 [`ControlStoreError::InvalidInput`]；
    /// - 窗口内存在同 `(client_id, request_id)` 但不同 `fingerprint` 碰撞时返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn record_persistent_idempotency(
        &self,
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError> {
        validate_persistent_idempotency_entry(&entry)?;
        self.send_req(|reply| ControlDbRequest::RecordPersistentIdempotency {
            entry,
            max_per_client,
            prune_before_ms,
            reply,
        })
    }

    /// 原子记录权限审批最小来源审计（同 `(session_id, approval_id)` 重复写入必须拒绝）。
    ///
    /// # Errors
    ///
    /// - 参数空白或裁决不一致返回 [`ControlStoreError::InvalidInput`]；
    /// - 同 `(session_id, approval_id)` 已存在返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn record_approval_audit(
        &self,
        record: ApprovalAuditRecord,
    ) -> Result<(), ControlStoreError> {
        validate_approval_audit_record(&record)?;
        self.send_req(|reply| ControlDbRequest::RecordApprovalAudit { record, reply })
    }

    /// 原子终结 `Prepared` 记录。已提交且有提议选项时选定该选项，其余情况记为取消并清除选项。
    /// 保留原有审计来源及时间戳。
    ///
    /// # Errors
    ///
    /// - 标识空白返回 [`ControlStoreError::InvalidInput`]；
    /// - 记录不存在返回 [`ControlStoreError::NotFound`]；
    /// - 记录已经终结返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError> {
        validate_approval_audit_ids(session_id, approval_id)?;
        self.send_req(|reply| ControlDbRequest::FinalizeApprovalAudit {
            session_id: session_id.to_owned(),
            approval_id: approval_id.to_owned(),
            committed,
            reply,
        })
    }

    /// 按 `decided_at_ms` 升序查询指定会话全部审批来源审计记录。
    ///
    /// # Errors
    ///
    /// 会话标识空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::ListApprovalAudits { session_id, reply })
    }

    /// 切换指定主会话归档标记并更新时间戳。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    pub fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::SetSessionArchived {
            session_id,
            archived,
            updated_at_ms,
            reply,
        })
    }

    /// 更新指定主会话的受管 Worktree 清理标记（`worktree_cleaned`）并刷新更新时间。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    pub fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::MarkSessionWorktreeCleaned {
            session_id,
            cleaned,
            updated_at_ms,
            reply,
        })
    }

    /// 从 `sessions` 表硬删除指定主会话记录（保留脱敏 `approval_audit` 最小审计）；存在并删除返回 `true`，不存在返回 `false`。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::DeleteSessionHard { session_id, reply })
    }

    /// 按 `(workspace_id, harness_id, native_session_id)` 检索已绑定的逻辑主会话记录。
    ///
    /// # Errors
    ///
    /// 参数空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError> {
        if workspace_id.trim().is_empty()
            || harness_id.trim().is_empty()
            || native_session_id.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "workspace_id / harness_id / native_session_id 不能为空".to_owned(),
            ));
        }
        let workspace_id = workspace_id.to_owned();
        let harness_id = harness_id.to_owned();
        let native_session_id = native_session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::FindSessionByNativeId {
            workspace_id,
            harness_id,
            native_session_id,
            reply,
        })
    }

    /// 读取或首次初始化持久化节点身份记录（单例 `singleton = 1`）。
    ///
    /// # Errors
    ///
    /// 默认标识或指纹空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        if default_node_id.trim().is_empty() || default_fingerprint.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "node_id 与 identity_fingerprint 不能为空".to_owned(),
            ));
        }
        let default_node_id = default_node_id.to_owned();
        let default_fingerprint = default_fingerprint.to_owned();
        self.send_req(|reply| ControlDbRequest::GetOrInitNodeIdentity {
            default_node_id,
            default_fingerprint,
            now_ms,
            reply,
        })
    }

    /// 在单事务内旋转节点权威身份并彻底清空旧 `paired_devices` 记录（见 ADR-0016）。
    ///
    /// # Errors
    ///
    /// 新标识或指纹空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        if new_node_id.trim().is_empty() || new_fingerprint.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "new_node_id 与 new_fingerprint 不能为空".to_owned(),
            ));
        }
        let new_node_id = new_node_id.to_owned();
        let new_fingerprint = new_fingerprint.to_owned();
        self.send_req(
            |reply| ControlDbRequest::RotateNodeIdentityAndClearPairedDevices {
                new_node_id,
                new_fingerprint,
                now_ms,
                reply,
            },
        )
    }

    /// 写入或更新一条已配对设备记录（供双轨一致性验证与恢复测试）。
    ///
    /// # Errors
    ///
    /// 设备标识或角色空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError> {
        if record.device_id.trim().is_empty()
            || record.role.trim().is_empty()
            || record.public_key_b64.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "device_id / role / public_key_b64 不能为空".to_owned(),
            ));
        }
        self.send_req(|reply| ControlDbRequest::UpsertPairedDeviceRecord { record, reply })
    }

    /// 列出全部已配对设备记录（按 `device_id` 升序）。
    ///
    /// # Errors
    ///
    /// 存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListPairedDeviceRecords { reply })
    }

    /// 在单事务内原子批准或重配对设备：读取旧代际计算 `next_auth_generation`、重置 `revoked = false`，
    /// 调用 `sign_fn(next_auth_generation)` 生成节点签名后落盘；若 `sign_fn` 失败则整笔回滚。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ControlStoreError::InvalidInput`]，存储不可用或回调失败返回相应 [`ControlStoreError`]。
    pub fn approve_or_repair_device_record(
        &self,
        write: PairedDeviceWrite,
        sign_fn: TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError> {
        validate_paired_device_write(&write)?;
        self.send_req(|reply| ControlDbRequest::ApproveOrRepairDeviceRecord {
            write,
            sign_fn,
            reply,
        })
    }

    /// 在单事务内原子撤销指定已配对且未撤销设备：推进 `auth_generation + 1`、置 `revoked = true`，
    /// 调用 `sign_fn(next_auth_generation)` 更新节点签名并落盘；若设备不存在或已撤销则返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// `device_id` 空白返回 [`ControlStoreError::InvalidInput`]，存储不可用或回调失败返回相应 [`ControlStoreError`]。
    pub fn revoke_paired_device_record(
        &self,
        device_id: &str,
        now_ms: i64,
        sign_fn: TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
        if device_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "device_id 不能为空".to_owned(),
            ));
        }
        let device_id = device_id.to_owned();
        self.send_req(|reply| ControlDbRequest::RevokePairedDeviceRecord {
            device_id,
            now_ms,
            sign_fn,
            reply,
        })
    }

    /// 在运行期单写线程通过在线备份导出一致 `control.db` 副本至目标隔离文件并返回元数据。
    ///
    /// # Errors
    ///
    /// 目标路径非法/碰撞返回 [`ControlStoreError::InvalidInput`]，无磁盘能力或备份失败返回 [`ControlStoreError::Unavailable`]。
    pub fn backup_online_to_path(
        &self,
        dest_sqlite_path: &Path,
    ) -> Result<ControlBackupMetadata, ControlStoreError> {
        validate_backup_dest_against_live_db(&self.db_path, dest_sqlite_path)?;
        let dest_sqlite_path = dest_sqlite_path.to_path_buf();
        self.send_req(|reply| ControlDbRequest::BackupOnlineToPath {
            dest_sqlite_path,
            reply,
        })
    }

    /// 在单事务内登记或覆盖指定客户端的 HPKE 推送目标绑定（事务内强校验 `client` 未撤销且代际匹配、`notifier` 存在且未撤销）。
    ///
    /// # Errors
    ///
    /// 字段非法或 `push_target_id` 碰撞返回 [`ControlStoreError::InvalidInput`] / [`ControlStoreError::AlreadyExists`]，
    /// 设备不存在或已撤销返回 [`ControlStoreError::NotFound`] / [`ControlStoreError::InvalidInput`]。
    pub fn upsert_push_target_record(
        &self,
        record: PushTargetRecord,
    ) -> Result<PushTargetRecord, ControlStoreError> {
        validate_push_target_record(&record)?;
        self.send_req(|reply| ControlDbRequest::UpsertPushTargetRecord { record, reply })
    }

    /// 按移动客户端设备标识注销其推送目标绑定；若原先存在记录则返回被删除的原 `push_target_id`。
    ///
    /// # Errors
    ///
    /// `client_device_id` 空白返回 [`ControlStoreError::InvalidInput`]。
    pub fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError> {
        if client_device_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "client_device_id 不能为空".to_owned(),
            ));
        }
        let client_device_id = client_device_id.to_owned();
        self.send_req(|reply| ControlDbRequest::DeletePushTargetForClient {
            client_device_id,
            reply,
        })
    }

    /// 列出全部持久化的推送目标绑定记录（含完整 `record_signature` 供启动验签，按 `client_device_id` 升序）。
    ///
    /// # Errors
    ///
    /// 存储不可用返回 [`ControlStoreError::Unavailable`]。
    pub fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListPushTargetRecords { reply })
    }
}

fn check_newer_schema_read_only(
    db_path: &Path,
    supported_version: u32,
) -> Result<(), ControlStoreInitError> {
    let Ok(meta) = std::fs::metadata(db_path) else {
        return Ok(());
    };
    if meta.len() == 0 {
        return Ok(());
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| map_open_error(&err))?;
    let _ = conn.busy_timeout(Duration::ZERO);
    let version: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| map_open_error(&err))?;
    if version > supported_version {
        return Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: version,
            supported: supported_version,
        });
    }
    Ok(())
}

fn writer_thread_entry(
    db_path: &Path,
    config: ControlStoreConfig,
    supported_version: u32,
    migrations: &[(u32, String)],
    init_tx: &mpsc::SyncSender<Result<Arc<ReceiptKeys>, ControlStoreInitError>>,
    rx: &mpsc::Receiver<ControlDbRequest>,
    catalog_revision: &AtomicU64,
) {
    let mut conn = match open_exclusive_and_migrate(db_path, config, supported_version, migrations)
    {
        Ok(c) => c,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    let Ok(index) = ReceiptKeys::load(&conn) else {
        let _ = init_tx.send(Err(ControlStoreInitError::Sqlite(
            "初始化回执索引失败".into(),
        )));
        return;
    };
    let keys = Arc::new(index);
    let _ = init_tx.send(Ok(Arc::clone(&keys)));
    while let Ok(req) = rx.recv() {
        // 此线程串行处理两张表的全部读写。先失效，再执行写入，持新版本的读请求
        // 必然排在本次写之后。即使调用方超时或放弃接收结果也不会漏掉失效。
        if matches!(
            req,
            ControlDbRequest::RegisterWorkspace { .. }
                | ControlDbRequest::CreateSession { .. }
                | ControlDbRequest::UpdateSessionTitle { .. }
                | ControlDbRequest::BindNativeSessionId { .. }
                | ControlDbRequest::SetSessionArchived { .. }
                | ControlDbRequest::MarkSessionWorktreeCleaned { .. }
                | ControlDbRequest::DeleteSessionHard { .. }
        ) {
            catalog_revision.fetch_add(1, Ordering::Release);
        }
        if handle_db_request(&mut conn, req, &keys) {
            break;
        }
    }
}

fn open_exclusive_and_migrate(
    db_path: &Path,
    config: ControlStoreConfig,
    supported_version: u32,
    migrations: &[(u32, String)],
) -> Result<Connection, ControlStoreInitError> {
    let mut conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| map_open_error(&err))?;

    // 严格先设 busy_timeout = 0 再设置独占与 WAL，随后用真实写事务激活并锁定文件句柄。
    conn.execute_batch(
        "PRAGMA busy_timeout = 0;
         PRAGMA locking_mode = EXCLUSIVE;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA foreign_keys = ON;
         BEGIN EXCLUSIVE;
         COMMIT;",
    )
    .map_err(|err| map_open_error(&err))?;

    let existing_ver: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| map_open_error(&err))?;
    if existing_ver > supported_version {
        return Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: existing_ver,
            supported: supported_version,
        });
    }

    let mut current_ver = existing_ver;
    if current_ver == 0 {
        init_v9_schema(&mut conn)?;
        current_ver = CURRENT_CONTROL_SCHEMA_VERSION;
    }

    if current_ver < supported_version {
        backup_before_migration(&conn, db_path, config.max_backups)?;
        apply_forward_migrations(&mut conn, current_ver, supported_version, migrations)?;
        // 确保迁移事务结束后仍保持持久化 EXCLUSIVE 锁。
        conn.execute_batch("BEGIN EXCLUSIVE; COMMIT;")
            .map_err(|err| map_open_error(&err))?;
    }

    Ok(conn)
}

fn init_v9_schema(conn: &mut Connection) -> Result<(), ControlStoreInitError> {
    let tx = conn.transaction().map_err(|err| map_open_error(&err))?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspaces (
           workspace_id   TEXT PRIMARY KEY,
           canonical_path TEXT NOT NULL UNIQUE,
           display_name   TEXT NOT NULL,
           created_at_ms  INTEGER NOT NULL
         );

         CREATE TABLE IF NOT EXISTS sessions (
           session_id        TEXT PRIMARY KEY,
           workspace_id      TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
           harness_id        TEXT NOT NULL,
           native_session_id TEXT,
           title             TEXT,
           archived          INTEGER NOT NULL DEFAULT 0,
           created_at_ms     INTEGER NOT NULL,
           updated_at_ms     INTEGER NOT NULL,
           git_branch        TEXT,
           is_worktree       INTEGER NOT NULL DEFAULT 0,
           worktree_path     TEXT,
           worktree_cleaned  INTEGER NOT NULL DEFAULT 0
         );

         CREATE INDEX IF NOT EXISTS idx_sessions_workspace
           ON sessions (workspace_id, updated_at_ms DESC);

         CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_ws_harness_native
           ON sessions (workspace_id, harness_id, native_session_id)
           WHERE native_session_id IS NOT NULL;

         CREATE TABLE IF NOT EXISTS approval_audit (
           audit_id            INTEGER PRIMARY KEY AUTOINCREMENT,
           session_id          TEXT NOT NULL,
           subagent_session_id TEXT,
           approval_id         TEXT NOT NULL,
           decision            TEXT NOT NULL,
           selected_option_id  TEXT,
           source_channel      TEXT NOT NULL,
           source_actor        TEXT NOT NULL,
           decided_at_ms       INTEGER NOT NULL,
           UNIQUE (session_id, approval_id)
         );

         CREATE TABLE IF NOT EXISTS node_identity (
           singleton            INTEGER PRIMARY KEY CHECK (singleton = 1),
           node_id              TEXT NOT NULL,
           identity_fingerprint TEXT NOT NULL,
           created_at_ms        INTEGER NOT NULL,
           rotated_at_ms        INTEGER
         );

         CREATE TABLE IF NOT EXISTS paired_devices (
           device_id        TEXT PRIMARY KEY,
           role             TEXT NOT NULL,
           public_key_b64   TEXT NOT NULL,
           auth_generation  INTEGER NOT NULL,
           revoked          INTEGER NOT NULL DEFAULT 0,
           push_target_id   TEXT,
           record_signature TEXT,
           updated_at_ms    INTEGER NOT NULL
         );

         CREATE TABLE IF NOT EXISTS push_targets (
           client_device_id    TEXT PRIMARY KEY,
           notifier_device_id  TEXT NOT NULL,
           push_target_id      TEXT NOT NULL UNIQUE,
           hpke_public_key_b64 TEXT NOT NULL,
           auth_generation     INTEGER NOT NULL,
           record_signature    TEXT NOT NULL,
           updated_at_ms       INTEGER NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_push_targets_notifier
           ON push_targets (notifier_device_id);

         ",
    )
    .map_err(|err| map_open_error(&err))?;
    tx.execute_batch(extensions::SCHEMA)
        .map_err(|e| map_open_error(&e))?;
    tx.execute_batch(MIGRATION_V7_TO_V8_SQL)
        .map_err(|e| map_open_error(&e))?;
    tx.execute_batch(migrate_receipts::SCHEMA)
        .map_err(|e| map_open_error(&e))?;
    tx.pragma_update(None, "user_version", CURRENT_CONTROL_SCHEMA_VERSION)
        .map_err(|e| map_open_error(&e))?;
    tx.commit().map_err(|err| map_open_error(&err))?;
    Ok(())
}

fn backup_before_migration(
    src_conn: &Connection,
    db_path: &Path,
    max_backups: usize,
) -> Result<(), ControlStoreInitError> {
    let parent = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let backups_dir = parent.join("backups");
    std::fs::create_dir_all(&backups_dir).map_err(|err| ControlStoreInitError::BackupFailed {
        reason: format!("创建备份目录失败：{err}"),
    })?;

    let now_ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_millis());
    let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let backup_name = format!("control.db.bak.{now_ms:016}-{seq:06}");
    let backup_path = backups_dir.join(backup_name);

    let mut dst_conn = Connection::open_with_flags(
        &backup_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| ControlStoreInitError::BackupFailed {
        reason: format!("打开在线备份目标文件失败：{err}"),
    })?;

    {
        let backup = Backup::new(src_conn, &mut dst_conn).map_err(|err| {
            ControlStoreInitError::BackupFailed {
                reason: format!("创建 rusqlite Backup 上下文失败：{err}"),
            }
        })?;
        backup
            .step(-1)
            .map_err(|err| ControlStoreInitError::BackupFailed {
                reason: format!("执行在线全量备份失败：{err}"),
            })?;
    }
    drop(dst_conn);

    rotate_backups(&backups_dir, max_backups.max(1));
    Ok(())
}

fn rotate_backups(backups_dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(backups_dir) else {
        return;
    };
    let mut names: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.starts_with("control.db.bak."))
        })
        .collect();
    names.sort();
    if names.len() > keep {
        let remove_count = names.len() - keep;
        for stale in names.into_iter().take(remove_count) {
            let _ = std::fs::remove_file(stale);
        }
    }
}

fn migrate_v8_receipts(conn: &Connection) -> rusqlite::Result<()> {
    // 未发布的回执分支和历史恢复分支分别使用过 v8。仅前者已转换回执。
    let typed: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('command_idempotency') WHERE name='receipt_version')",
        [], |row| row.get(0),
    )?;
    if typed {
        conn.prepare("SELECT client_id,request_id,fingerprint,kind,receipt_version,payload,created_at_ms FROM command_idempotency")?;
        if !conn.table_exists(None, "transcript_recovery")?
            && !conn.table_exists(None, "session_provenance")?
        {
            conn.execute_batch(MIGRATION_V7_TO_V8_SQL)?;
        } else {
            conn.prepare("SELECT session_id, generation, pair_id FROM transcript_recovery")?;
            conn.prepare("SELECT session_id, creation_source FROM session_provenance")?;
        }
        Ok(())
    } else {
        migrate_receipts::migrate(conn)
    }
}

fn apply_forward_migrations(
    conn: &mut Connection,
    current_ver: u32,
    supported_version: u32,
    migrations: &[(u32, String)],
) -> Result<(), ControlStoreInitError> {
    conn.execute_batch("BEGIN IMMEDIATE;")
        .map_err(|e| map_open_error(&e))?;

    let mut ver = current_ver;
    while ver < supported_version {
        let next_ver = ver + 1;
        let Some((_, sql)) = migrations.iter().find(|(target, _)| *target == next_ver) else {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(ControlStoreInitError::MigrationFailed {
                target_version: next_ver,
                reason: format!("缺少从 v{ver} 到 v{next_ver} 的迁移脚本"),
            });
        };

        if next_ver == 9 && sql == "-- typed receipts v9" && migrate_v8_receipts(conn).is_err() {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(ControlStoreInitError::MigrationFailed {
                target_version: 9,
                reason: "回执转换失败".into(),
            });
        }
        if let Err(err) = conn.execute_batch(sql) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(ControlStoreInitError::MigrationFailed {
                target_version: next_ver,
                reason: err.to_string(),
            });
        }
        if let Err(err) = conn.execute_batch(&format!("PRAGMA user_version = {next_ver};")) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(ControlStoreInitError::MigrationFailed {
                target_version: next_ver,
                reason: format!("更新 user_version 失败：{err}"),
            });
        }
        ver = next_ver;
    }

    conn.execute_batch("COMMIT;").map_err(|err| {
        let _ = conn.execute_batch("ROLLBACK;");
        ControlStoreInitError::MigrationFailed {
            target_version: supported_version,
            reason: format!("提交迁移事务失败：{err}"),
        }
    })?;
    Ok(())
}

fn map_open_error(err: &rusqlite::Error) -> ControlStoreInitError {
    if let rusqlite::Error::SqliteFailure(inner, _) = err
        && matches!(
            inner.code,
            rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
        )
    {
        return ControlStoreInitError::DatabaseLocked {
            reason: err.to_string(),
        };
    }
    ControlStoreInitError::Sqlite(err.to_string())
}

fn handle_db_request(conn: &mut Connection, req: ControlDbRequest, keys: &ReceiptKeys) -> bool {
    match req {
        ControlDbRequest::PurgeReceipts(cutoff, reply) => {
            let _ = reply.send(
                delete_keys(conn, PURGE_BATCH, [cutoff]).and_then(|removed| {
                    let count = removed.len();
                    keys.publish(removed, None)?;
                    Ok(count)
                }),
            );
            false
        }
        ControlDbRequest::Transcript(request) => {
            request.run(conn);
            false
        }
        ControlDbRequest::Extension(request) => {
            request.run(conn, keys);
            false
        }
        ControlDbRequest::Readiness { reply } => {
            let _ = reply.send(exec_readiness(conn));
            false
        }
        ControlDbRequest::RegisterWorkspace { record, reply } => {
            let _ = reply.send(exec_register_workspace(conn, &record));
            false
        }
        ControlDbRequest::GetWorkspace {
            workspace_id,
            reply,
        } => {
            let _ = reply.send(exec_get_workspace(conn, &workspace_id));
            false
        }
        ControlDbRequest::ListWorkspaces { reply } => {
            let _ = reply.send(exec_list_workspaces(conn));
            false
        }
        ControlDbRequest::CreateSession { record, reply } => {
            let _ = reply.send(exec_create_session(conn, &record));
            false
        }
        ControlDbRequest::GetSession { session_id, reply } => {
            let _ = reply.send(exec_get_session(conn, &session_id));
            false
        }
        ControlDbRequest::ListSessions {
            include_archived,
            reply,
        } => {
            let _ = reply.send(exec_list_sessions(conn, include_archived));
            false
        }
        ControlDbRequest::UpdateSessionTitle {
            session_id,
            title,
            updated_at_ms,
            reply,
        } => {
            let _ = reply.send(exec_update_session_title(
                conn,
                &session_id,
                title.as_deref(),
                updated_at_ms,
            ));
            false
        }
        ControlDbRequest::BindNativeSessionId {
            session_id,
            native_session_id,
            updated_at_ms,
            reply,
        } => {
            let _ = reply.send(exec_bind_native_session_id(
                conn,
                &session_id,
                &native_session_id,
                updated_at_ms,
            ));
            false
        }
        ControlDbRequest::Shutdown { reply } => {
            let _ = reply.send(Ok(()));
            true
        }
        other => handle_m2_db_request(conn, other, keys),
    }
}

fn handle_m2_db_request(conn: &mut Connection, req: ControlDbRequest, keys: &ReceiptKeys) -> bool {
    match req {
        ControlDbRequest::CheckPersistentIdempotency {
            client_id,
            request_id,
            fingerprint,
            now_ms,
            window_ms,
            reply,
        } => {
            let _ = reply.send(exec_check_persistent_idempotency(
                conn,
                keys,
                &client_id,
                &request_id,
                &fingerprint,
                now_ms,
                window_ms,
            ));
        }
        ControlDbRequest::RecordPersistentIdempotency {
            entry,
            max_per_client,
            prune_before_ms,
            reply,
        } => {
            let _ = reply.send(exec_record_persistent_idempotency(
                conn,
                keys,
                &entry,
                max_per_client,
                prune_before_ms,
            ));
        }
        ControlDbRequest::RecordApprovalAudit { record, reply } => {
            let _ = reply.send(exec_record_approval_audit(conn, &record));
        }
        ControlDbRequest::FinalizeApprovalAudit {
            session_id,
            approval_id,
            committed,
            reply,
        } => {
            let _ = reply.send(exec_finalize_approval_audit(
                conn,
                &session_id,
                &approval_id,
                committed,
            ));
        }
        ControlDbRequest::ListApprovalAudits { session_id, reply } => {
            let _ = reply.send(exec_list_approval_audits(conn, &session_id));
        }
        ControlDbRequest::RotateNodeIdentityAndClearPairedDevices {
            new_node_id,
            new_fingerprint,
            now_ms,
            reply,
        } => {
            let _ = reply.send(exec_rotate_node_identity_and_clear_paired_devices(
                conn,
                keys,
                &new_node_id,
                &new_fingerprint,
                now_ms,
            ));
        }
        other => return handle_m2_3_db_request(conn, other),
    }
    false
}

fn handle_m2_3_db_request(conn: &mut Connection, req: ControlDbRequest) -> bool {
    match req {
        ControlDbRequest::SetSessionArchived {
            session_id,
            archived,
            updated_at_ms,
            reply,
        } => {
            let _ = reply.send(exec_set_session_archived(
                conn,
                &session_id,
                archived,
                updated_at_ms,
            ));
        }
        ControlDbRequest::DeleteSessionHard { session_id, reply } => {
            let _ = reply.send(exec_delete_session_hard(conn, &session_id));
        }
        ControlDbRequest::FindSessionByNativeId {
            workspace_id,
            harness_id,
            native_session_id,
            reply,
        } => {
            let _ = reply.send(exec_find_session_by_native_id(
                conn,
                &workspace_id,
                &harness_id,
                &native_session_id,
            ));
        }
        ControlDbRequest::GetOrInitNodeIdentity {
            default_node_id,
            default_fingerprint,
            now_ms,
            reply,
        } => {
            let _ = reply.send(exec_get_or_init_node_identity(
                conn,
                &default_node_id,
                &default_fingerprint,
                now_ms,
            ));
        }
        ControlDbRequest::UpsertPairedDeviceRecord { record, reply } => {
            let _ = reply.send(exec_upsert_paired_device_record(conn, &record));
        }
        ControlDbRequest::ApproveOrRepairDeviceRecord {
            write,
            sign_fn,
            reply,
        } => {
            let _ = reply.send(exec_approve_or_repair_device_record(conn, &write, sign_fn));
        }
        ControlDbRequest::RevokePairedDeviceRecord {
            device_id,
            now_ms,
            sign_fn,
            reply,
        } => {
            let _ = reply.send(exec_revoke_paired_device_record(
                conn, &device_id, now_ms, sign_fn,
            ));
        }
        ControlDbRequest::ListPairedDeviceRecords { reply } => {
            let _ = reply.send(exec_list_paired_device_records(conn));
        }
        ControlDbRequest::BackupOnlineToPath {
            dest_sqlite_path,
            reply,
        } => {
            let _ = reply.send(exec_backup_online_to_path(conn, &dest_sqlite_path));
        }
        ControlDbRequest::UpsertPushTargetRecord { record, reply } => {
            let _ = reply.send(exec_upsert_push_target_record(conn, &record));
        }
        ControlDbRequest::DeletePushTargetForClient {
            client_device_id,
            reply,
        } => {
            let _ = reply.send(exec_delete_push_target_for_client(conn, &client_device_id));
        }
        ControlDbRequest::ListPushTargetRecords { reply } => {
            let _ = reply.send(exec_list_push_target_records(conn));
        }
        other => handle_b04_db_request(conn, other),
    }
    false
}

fn handle_b04_db_request(conn: &mut Connection, req: ControlDbRequest) {
    if let ControlDbRequest::MarkSessionWorktreeCleaned {
        session_id,
        cleaned,
        updated_at_ms,
        reply,
    } = req
    {
        let _ = reply.send(exec_mark_session_worktree_cleaned(
            conn,
            &session_id,
            cleaned,
            updated_at_ms,
        ));
    }
}

fn exec_readiness(conn: &Connection) -> Result<StoreReadiness, ControlStoreError> {
    let schema_version: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| ControlStoreError::Unavailable(format!("读取版本号失败：{err}")))?;
    Ok(StoreReadiness { schema_version })
}

fn exec_register_workspace(
    conn: &mut Connection,
    record: &WorkspaceRecord,
) -> Result<WorkspaceRecord, ControlStoreError> {
    let tx = conn
        .transaction()
        .map_err(|err| ControlStoreError::Unavailable(format!("开启工作区事务失败：{err}")))?;

    if let Some(existing) = query_workspace_by_id(&tx, &record.workspace_id)? {
        if existing.canonical_path == record.canonical_path {
            tx.commit().map_err(|e| map_unavailable(&e))?;
            return Ok(existing);
        }
        return Err(ControlStoreError::AlreadyExists(format!(
            "workspace_id={} 已绑定其他路径",
            record.workspace_id
        )));
    }

    if let Some(existing_by_path) = query_workspace_by_path(&tx, &record.canonical_path)? {
        tx.commit().map_err(|e| map_unavailable(&e))?;
        return Ok(existing_by_path);
    }

    tx.execute(
        "INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            record.workspace_id,
            record.canonical_path,
            record.display_name,
            record.created_at_ms
        ],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(record.clone())
}

fn exec_get_workspace(
    conn: &Connection,
    workspace_id: &str,
) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
    query_workspace_by_id(conn, workspace_id)
}

fn exec_list_workspaces(conn: &Connection) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT workspace_id, canonical_path, display_name, created_at_ms
             FROM workspaces
             ORDER BY created_at_ms ASC, workspace_id ASC",
        )
        .map_err(|e| map_unavailable(&e))?;
    let rows = stmt
        .query_map([], map_workspace_row)
        .map_err(|e| map_unavailable(&e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_unavailable(&e))
}

fn exec_upsert_push_target_record(
    conn: &mut Connection,
    record: &PushTargetRecord,
) -> Result<PushTargetRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let client_row: Option<(String, i64, i64)> = tx
        .query_row(
            "SELECT role, auth_generation, revoked
             FROM paired_devices
             WHERE device_id = ?1",
            params![record.client_device_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    let Some((client_role, client_gen_i64, client_revoked)) = client_row else {
        return Err(ControlStoreError::NotFound(format!(
            "客户端设备 {} 不存在",
            record.client_device_id
        )));
    };
    let client_gen = u64::try_from(client_gen_i64).unwrap_or(0);
    if client_revoked != 0 || client_role != "client" || client_gen != record.auth_generation {
        return Err(ControlStoreError::InvalidInput(format!(
            "客户端设备 {} 状态或认证代际无效",
            record.client_device_id
        )));
    }

    let notifier_row: Option<(String, i64)> = tx
        .query_row(
            "SELECT role, revoked
             FROM paired_devices
             WHERE device_id = ?1",
            params![record.notifier_device_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    let Some((notifier_role, notifier_revoked)) = notifier_row else {
        return Err(ControlStoreError::NotFound(format!(
            "中继设备 {} 不存在",
            record.notifier_device_id
        )));
    };
    if notifier_revoked != 0 || notifier_role != "notifier" {
        return Err(ControlStoreError::InvalidInput(format!(
            "目标设备 {} 不是有效未撤销 notifier",
            record.notifier_device_id
        )));
    }

    let auth_gen_i64 = i64::try_from(record.auth_generation).map_err(|_| {
        ControlStoreError::InvalidInput("auth_generation 超出有符号 64 位整数范围".to_owned())
    })?;
    let exec_res = tx.execute(
        "INSERT INTO push_targets (
           client_device_id, notifier_device_id, push_target_id,
           hpke_public_key_b64, auth_generation, record_signature, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(client_device_id) DO UPDATE SET
           notifier_device_id = excluded.notifier_device_id,
           push_target_id = excluded.push_target_id,
           hpke_public_key_b64 = excluded.hpke_public_key_b64,
           auth_generation = excluded.auth_generation,
           record_signature = excluded.record_signature,
           updated_at_ms = excluded.updated_at_ms",
        params![
            record.client_device_id,
            record.notifier_device_id,
            record.push_target_id,
            record.hpke_public_key_b64,
            auth_gen_i64,
            record.record_signature,
            record.updated_at_ms,
        ],
    );
    match exec_res {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(err, _))
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(ControlStoreError::AlreadyExists(format!(
                "push_target_id={} 冲突",
                record.push_target_id
            )));
        }
        Err(err) => return Err(map_unavailable(&err)),
    }
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(record.clone())
}

fn exec_delete_push_target_for_client(
    conn: &mut Connection,
    client_device_id: &str,
) -> Result<Option<String>, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let existing: Option<String> = tx
        .query_row(
            "SELECT push_target_id FROM push_targets WHERE client_device_id = ?1",
            params![client_device_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if existing.is_some() {
        tx.execute(
            "DELETE FROM push_targets WHERE client_device_id = ?1",
            params![client_device_id],
        )
        .map_err(|e| map_unavailable(&e))?;
    }
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(existing)
}

fn exec_list_push_target_records(
    conn: &Connection,
) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT client_device_id, notifier_device_id, push_target_id,
                    hpke_public_key_b64, auth_generation, record_signature, updated_at_ms
             FROM push_targets
             ORDER BY client_device_id ASC",
        )
        .map_err(|e| map_unavailable(&e))?;
    let rows = stmt
        .query_map([], |row| {
            let auth_gen_i64: i64 = row.get(4)?;
            let auth_generation = u64::try_from(auth_gen_i64).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    4,
                    rusqlite::types::Type::Integer,
                    Box::new(err),
                )
            })?;
            Ok(PushTargetRecord {
                client_device_id: row.get(0)?,
                notifier_device_id: row.get(1)?,
                push_target_id: row.get(2)?,
                hpke_public_key_b64: row.get(3)?,
                auth_generation,
                record_signature: row.get(5)?,
                updated_at_ms: row.get(6)?,
            })
        })
        .map_err(|e| map_unavailable(&e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_unavailable(&e))
}

fn exec_create_session(
    conn: &mut Connection,
    record: &SessionRecord,
) -> Result<SessionRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;

    let ws_exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM workspaces WHERE workspace_id = ?1",
            params![record.workspace_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if ws_exists.is_none() {
        return Err(ControlStoreError::NotFound(format!(
            "workspace_id={} 不存在",
            record.workspace_id
        )));
    }

    let sess_exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM sessions WHERE session_id = ?1",
            params![record.session_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if sess_exists.is_some() {
        return Err(ControlStoreError::AlreadyExists(format!(
            "session_id={} 已存在",
            record.session_id
        )));
    }

    tx.execute(
        "INSERT INTO sessions (
           session_id, workspace_id, harness_id, native_session_id,
           title, archived, created_at_ms, updated_at_ms,
           git_branch, is_worktree, worktree_path, worktree_cleaned
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            record.session_id,
            record.workspace_id,
            record.harness_id,
            record.native_session_id,
            record.title,
            i64::from(u8::from(record.archived)),
            record.created_at_ms,
            record.updated_at_ms,
            record.git_branch,
            i64::from(u8::from(record.is_worktree)),
            record.worktree_path,
            i64::from(u8::from(record.worktree_cleaned)),
        ],
    )
    .map_err(|e| map_constraint_or_unavailable(&e, "会话记录或原生绑定冲突"))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(record.clone())
}

fn exec_get_session(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<SessionRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT session_id, workspace_id, harness_id, native_session_id,
                title, archived, created_at_ms, updated_at_ms,
                git_branch, is_worktree, worktree_path, worktree_cleaned
         FROM sessions WHERE session_id = ?1",
        params![session_id],
        map_session_row,
    )
    .optional()
    .map_err(|e| map_unavailable(&e))
}

fn exec_list_sessions(
    conn: &Connection,
    include_archived: bool,
) -> Result<Vec<SessionRecord>, ControlStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id, workspace_id, harness_id, native_session_id,
                    title, archived, created_at_ms, updated_at_ms,
                    git_branch, is_worktree, worktree_path, worktree_cleaned
             FROM sessions
             WHERE (?1 = 1 OR archived = 0)
             ORDER BY updated_at_ms DESC, session_id ASC",
        )
        .map_err(|e| map_unavailable(&e))?;
    let rows = stmt
        .query_map(
            params![i64::from(u8::from(include_archived))],
            map_session_row,
        )
        .map_err(|e| map_unavailable(&e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_unavailable(&e))
}

fn exec_update_session_title(
    conn: &mut Connection,
    session_id: &str,
    title: Option<&str>,
    updated_at_ms: i64,
) -> Result<SessionRecord, ControlStoreError> {
    update_session_field(
        conn,
        "UPDATE sessions SET title = ?1, updated_at_ms = ?2 WHERE session_id = ?3",
        params![title, updated_at_ms, session_id],
        session_id,
    )
}

fn exec_bind_native_session_id(
    conn: &mut Connection,
    session_id: &str,
    native_session_id: &str,
    updated_at_ms: i64,
) -> Result<SessionRecord, ControlStoreError> {
    update_session_field(
        conn,
        "UPDATE sessions SET native_session_id = ?1, updated_at_ms = ?2 WHERE session_id = ?3",
        params![native_session_id, updated_at_ms, session_id],
        session_id,
    )
}

fn update_session_field<P: rusqlite::Params>(
    conn: &mut Connection,
    sql: &str,
    update_params: P,
    session_id: &str,
) -> Result<SessionRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let affected = tx
        .execute(sql, update_params)
        .map_err(|e| map_constraint_or_unavailable(&e, "更新会话字段违反唯一约束"))?;
    if affected == 0 {
        return Err(ControlStoreError::NotFound(format!(
            "session_id={session_id} 不存在"
        )));
    }
    let updated = tx
        .query_row(
            "SELECT session_id, workspace_id, harness_id, native_session_id,
                    title, archived, created_at_ms, updated_at_ms,
                    git_branch, is_worktree, worktree_path, worktree_cleaned
             FROM sessions WHERE session_id = ?1",
            params![session_id],
            map_session_row,
        )
        .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(updated)
}

fn query_workspace_by_id(
    conn: &Connection,
    workspace_id: &str,
) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT workspace_id, canonical_path, display_name, created_at_ms
         FROM workspaces WHERE workspace_id = ?1",
        params![workspace_id],
        map_workspace_row,
    )
    .optional()
    .map_err(|e| map_unavailable(&e))
}

fn query_workspace_by_path(
    conn: &Connection,
    canonical_path: &str,
) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT workspace_id, canonical_path, display_name, created_at_ms
         FROM workspaces WHERE canonical_path = ?1",
        params![canonical_path],
        map_workspace_row,
    )
    .optional()
    .map_err(|e| map_unavailable(&e))
}

fn map_workspace_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkspaceRecord> {
    Ok(WorkspaceRecord {
        workspace_id: row.get(0)?,
        canonical_path: row.get(1)?,
        display_name: row.get(2)?,
        created_at_ms: row.get(3)?,
    })
}

fn map_session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let archived_int: i64 = row.get(5)?;
    let is_worktree_int: i64 = row.get(9)?;
    let worktree_cleaned_int: i64 = row.get(11)?;
    Ok(SessionRecord {
        session_id: row.get(0)?,
        workspace_id: row.get(1)?,
        harness_id: row.get(2)?,
        native_session_id: row.get(3)?,
        title: row.get(4)?,
        archived: archived_int != 0,
        created_at_ms: row.get(6)?,
        updated_at_ms: row.get(7)?,
        git_branch: row.get(8)?,
        is_worktree: is_worktree_int != 0,
        worktree_path: row.get(10)?,
        worktree_cleaned: worktree_cleaned_int != 0,
    })
}

fn exec_check_persistent_idempotency(
    conn: &mut Connection,
    keys: &ReceiptKeys,
    client_id: &str,
    request_id: &str,
    fingerprint: &str,
    now_ms: i64,
    window_ms: i64,
) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let existing = tx
        .query_row(
            "SELECT fingerprint, created_at_ms, kind, receipt_version, payload
         FROM command_idempotency WHERE client_id = ?1 AND request_id = ?2",
            params![client_id, request_id],
            |row| {
                let stored: String = row.get(0)?;
                let created: i64 = row.get(1)?;
                let result = if stored == fingerprint {
                    match (
                        row.get::<_, String>(2),
                        row.get::<_, i64>(3),
                        row.get::<_, String>(4),
                    ) {
                        (Ok(kind), Ok(version), Ok(payload)) => {
                            Receipt::decode(&kind, version, &payload)
                        }
                        _ => Receipt::Unavailable,
                    }
                } else {
                    Receipt::Unavailable
                };
                Ok((stored, created, result))
            },
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    let Some((existing_fp, created_at_ms, receipt)) = existing else {
        return Ok(PersistentIdempotencyLookup::Fresh);
    };

    if now_ms.saturating_sub(created_at_ms) >= window_ms {
        tx.execute(
            "DELETE FROM command_idempotency WHERE client_id = ?1 AND request_id = ?2",
            params![client_id, request_id],
        )
        .map_err(|e| map_unavailable(&e))?;
        tx.commit().map_err(|e| map_unavailable(&e))?;
        keys.publish(vec![(client_id.into(), request_id.into())], None)?;
        return Ok(PersistentIdempotencyLookup::Fresh);
    }

    if existing_fp == fingerprint {
        Ok(PersistentIdempotencyLookup::Replay(receipt))
    } else if existing_fp.split(':').next() == fingerprint.split(':').next() {
        Ok(PersistentIdempotencyLookup::Replay(Receipt::Unavailable))
    } else {
        Ok(PersistentIdempotencyLookup::Conflict)
    }
}

fn exec_record_persistent_idempotency(
    conn: &mut Connection,
    keys: &ReceiptKeys,
    entry: &PersistentIdempotencyEntry,
    max_per_client: usize,
    prune_before_ms: i64,
) -> Result<(), ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;

    let (removed, inserted) = write_idempotency(&tx, entry, max_per_client, prune_before_ms)?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    keys.publish(removed, inserted.then_some(entry))
}

type KeyChanges = (Vec<(String, String)>, bool);
fn write_idempotency(
    tx: &rusqlite::Transaction,
    entry: &PersistentIdempotencyEntry,
    max_per_client: usize,
    prune_before_ms: i64,
) -> Result<KeyChanges, ControlStoreError> {
    if !entry.receipt.valid() {
        return Err(ControlStoreError::InvalidInput("回执字段非法".into()));
    }
    let payload = serde_json::to_string(&entry.receipt)
        .map_err(|_| ControlStoreError::InvalidInput("回执编码失败".into()))?;
    let mut removed = delete_keys(tx, PURGE_BATCH, [prune_before_ms])?;
    tx.execute(
        "DELETE FROM command_idempotency
         WHERE client_id=?1 AND request_id=?2 AND created_at_ms<=?3",
        params![entry.client_id, entry.request_id, prune_before_ms],
    )
    .map_err(|e| map_unavailable(&e))?;
    let previous = tx
        .query_row(
            "SELECT fingerprint=?3 AND kind=?4 AND receipt_version=1 AND payload=?5
         FROM command_idempotency WHERE client_id=?1 AND request_id=?2",
            params![
                entry.client_id,
                entry.request_id,
                entry.fingerprint,
                entry.receipt.kind(),
                payload
            ],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if let Some(same) = previous {
        return if same {
            Ok((removed, false))
        } else {
            Err(ControlStoreError::AlreadyExists("回执冲突".into()))
        };
    }
    tx.execute(
        "INSERT INTO command_idempotency(
             client_id,request_id,fingerprint,kind,receipt_version,payload,created_at_ms
         ) VALUES(?1,?2,?3,?4,1,?5,?6)",
        params![
            entry.client_id,
            entry.request_id,
            entry.fingerprint,
            entry.receipt.kind(),
            payload,
            entry.created_at_ms
        ],
    )
    .map_err(|e| map_unavailable(&e))?;

    // 3. 按单客户端条数上限淘汰最旧条目（与内存端 created_at_ms ASC, request_id ASC 淘汰序严格一致）。
    let cap = i64::try_from(max_per_client.max(1)).unwrap_or(i64::MAX);
    let evicted = delete_keys(
        tx,
        "DELETE FROM command_idempotency
         WHERE client_id = ?1
           AND request_id IN (
             SELECT request_id
             FROM command_idempotency
             WHERE client_id = ?1
             ORDER BY created_at_ms DESC, request_id DESC
             LIMIT -1 OFFSET ?2
           )",
        params![entry.client_id, cap],
    )?;
    let retained = !evicted.iter().any(|(_, r)| r == &entry.request_id);
    removed.extend(evicted);
    Ok((removed, retained))
}
fn exec_record_approval_audit(
    conn: &mut Connection,
    record: &ApprovalAuditRecord,
) -> Result<(), ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let dup: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM approval_audit WHERE session_id = ?1 AND approval_id = ?2",
            params![record.session_id, record.approval_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if dup.is_some() {
        return Err(ControlStoreError::AlreadyExists(format!(
            "session_id={} approval_id={} 审计记录已存在",
            record.session_id, record.approval_id
        )));
    }

    let insert_res = tx.execute(
        "INSERT INTO approval_audit (
           session_id, subagent_session_id, approval_id, decision,
           selected_option_id, source_channel, source_actor, decided_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            record.session_id,
            record.subagent_session_id,
            record.approval_id,
            record.decision.as_str(),
            record.selected_option_id,
            record.source_channel.as_str(),
            record.source_actor,
            record.decided_at_ms,
        ],
    );
    match insert_res {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(inner, _))
            if inner.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(ControlStoreError::AlreadyExists(format!(
                "session_id={} approval_id={} 审计记录已存在",
                record.session_id, record.approval_id
            )));
        }
        Err(err) => return Err(map_unavailable(&err)),
    }

    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(())
}

fn exec_finalize_approval_audit(
    conn: &mut Connection,
    session_id: &str,
    approval_id: &str,
    committed: bool,
) -> Result<(), ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let affected = tx
        .execute(
            "UPDATE approval_audit
             SET decision = CASE WHEN ?3 AND selected_option_id IS NOT NULL THEN ?4 ELSE ?5 END,
                 selected_option_id = CASE WHEN ?3 THEN selected_option_id ELSE NULL END
             WHERE session_id = ?1 AND approval_id = ?2 AND decision = ?6",
            params![
                session_id,
                approval_id,
                committed,
                ApprovalAuditDecision::Selected.as_str(),
                ApprovalAuditDecision::Cancelled.as_str(),
                ApprovalAuditDecision::Prepared.as_str(),
            ],
        )
        .map_err(|e| map_unavailable(&e))?;
    if affected == 0 {
        let exists = tx
            .query_row(
                "SELECT 1 FROM approval_audit WHERE session_id = ?1 AND approval_id = ?2",
                params![session_id, approval_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|e| map_unavailable(&e))?;
        return if exists.is_some() {
            Err(ControlStoreError::AlreadyExists(format!(
                "session_id={session_id} approval_id={approval_id} 审计记录已终结"
            )))
        } else {
            Err(ControlStoreError::NotFound(format!(
                "session_id={session_id} approval_id={approval_id} 审计记录不存在"
            )))
        };
    }
    tx.commit().map_err(|e| map_unavailable(&e))
}

fn exec_list_approval_audits(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id, subagent_session_id, approval_id, decision,
                    selected_option_id, source_channel, source_actor, decided_at_ms
             FROM approval_audit
             WHERE session_id = ?1
             ORDER BY decided_at_ms ASC, audit_id ASC",
        )
        .map_err(|e| map_unavailable(&e))?;
    let rows = stmt
        .query_map(params![session_id], map_approval_audit_row)
        .map_err(|e| map_unavailable(&e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_unavailable(&e))
}

fn map_approval_audit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalAuditRecord> {
    let decision_raw: String = row.get(3)?;
    let channel_raw: String = row.get(5)?;
    let decision = ApprovalAuditDecision::parse(&decision_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            format!("未知 approval_audit decision: {decision_raw}").into(),
        )
    })?;
    let source_channel = ApprovalSourceChannel::parse(&channel_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            5,
            rusqlite::types::Type::Text,
            format!("未知 approval_audit source_channel: {channel_raw}").into(),
        )
    })?;
    Ok(ApprovalAuditRecord {
        session_id: row.get(0)?,
        subagent_session_id: row.get(1)?,
        approval_id: row.get(2)?,
        decision,
        selected_option_id: row.get(4)?,
        source_channel,
        source_actor: row.get(6)?,
        decided_at_ms: row.get(7)?,
    })
}

fn map_constraint_or_unavailable(err: &rusqlite::Error, context: &str) -> ControlStoreError {
    if let rusqlite::Error::SqliteFailure(inner, _) = err
        && inner.code == rusqlite::ErrorCode::ConstraintViolation
    {
        return ControlStoreError::AlreadyExists(context.to_owned());
    }
    map_unavailable(err)
}

fn map_unavailable(_err: &rusqlite::Error) -> ControlStoreError {
    ControlStoreError::Unavailable("数据库操作失败".into())
}

fn validate_backup_dest_against_live_db(
    live_db_path: &Path,
    dest_path: &Path,
) -> Result<(), ControlStoreError> {
    let raw = dest_path.as_os_str();
    if raw.is_empty() || dest_path.to_string_lossy().trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "备份导出目标路径不能为空".to_owned(),
        ));
    }
    let live_parent = live_db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_live_dir =
        std::fs::canonicalize(live_parent).unwrap_or_else(|_| live_parent.to_path_buf());
    let dest_parent = dest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_dest_dir =
        std::fs::canonicalize(dest_parent).unwrap_or_else(|_| dest_parent.to_path_buf());
    let protected = [
        "control.db",
        "control.db-wal",
        "control.db-shm",
        "transcript.db",
        "transcript.db-wal",
        "transcript.db-shm",
        "host.lock",
        "node_key.anchor",
    ];
    if canon_live_dir == canon_dest_dir
        && let Some(name) = dest_path.file_name().and_then(|n| n.to_str())
        && protected.iter().any(|p| p.eq_ignore_ascii_case(name))
    {
        return Err(ControlStoreError::InvalidInput(
            "禁止将备份文件写入正在运行的宿主数据核心文件".to_owned(),
        ));
    }
    if let (Ok(c_live), Ok(c_dest)) = (
        std::fs::canonicalize(live_db_path),
        std::fs::canonicalize(dest_path),
    ) && c_live == c_dest
    {
        return Err(ControlStoreError::InvalidInput(
            "目标路径指向当前运行期 control.db，禁止自覆写".to_owned(),
        ));
    }
    Ok(())
}

fn exec_set_session_archived(
    conn: &mut Connection,
    session_id: &str,
    archived: bool,
    updated_at_ms: i64,
) -> Result<SessionRecord, ControlStoreError> {
    update_session_field(
        conn,
        "UPDATE sessions SET archived = ?1, updated_at_ms = ?2 WHERE session_id = ?3",
        params![i64::from(u8::from(archived)), updated_at_ms, session_id],
        session_id,
    )
}

fn exec_mark_session_worktree_cleaned(
    conn: &mut Connection,
    session_id: &str,
    cleaned: bool,
    updated_at_ms: i64,
) -> Result<SessionRecord, ControlStoreError> {
    update_session_field(
        conn,
        "UPDATE sessions SET worktree_cleaned = ?1, updated_at_ms = ?2 WHERE session_id = ?3",
        params![i64::from(u8::from(cleaned)), updated_at_ms, session_id],
        session_id,
    )
}

fn exec_delete_session_hard(
    conn: &mut Connection,
    session_id: &str,
) -> Result<bool, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    tx.execute(
        "DELETE FROM transcript_recovery WHERE session_id=?1",
        [session_id],
    )
    .map_err(|e| map_unavailable(&e))?;
    let affected = tx
        .execute(
            "DELETE FROM sessions WHERE session_id = ?1",
            params![session_id],
        )
        .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(affected > 0)
}

fn exec_find_session_by_native_id(
    conn: &Connection,
    workspace_id: &str,
    harness_id: &str,
    native_session_id: &str,
) -> Result<Option<SessionRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT session_id, workspace_id, harness_id, native_session_id,
                title, archived, created_at_ms, updated_at_ms,
                git_branch, is_worktree, worktree_path, worktree_cleaned
         FROM sessions
         WHERE workspace_id = ?1 AND harness_id = ?2 AND native_session_id = ?3",
        params![workspace_id, harness_id, native_session_id],
        map_session_row,
    )
    .optional()
    .map_err(|e| map_unavailable(&e))
}

fn query_node_identity(conn: &Connection) -> Result<Option<NodeIdentityRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT node_id, identity_fingerprint, created_at_ms, rotated_at_ms
         FROM node_identity WHERE singleton = 1",
        [],
        |row| {
            Ok(NodeIdentityRecord {
                node_id: row.get(0)?,
                identity_fingerprint: row.get(1)?,
                created_at_ms: row.get(2)?,
                rotated_at_ms: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(|e| map_unavailable(&e))
}

fn exec_get_or_init_node_identity(
    conn: &mut Connection,
    default_node_id: &str,
    default_fingerprint: &str,
    now_ms: i64,
) -> Result<NodeIdentityRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    if let Some(existing) = query_node_identity(&tx)? {
        tx.commit().map_err(|e| map_unavailable(&e))?;
        return Ok(existing);
    }
    tx.execute(
        "INSERT INTO node_identity (
           singleton, node_id, identity_fingerprint, created_at_ms, rotated_at_ms
         ) VALUES (1, ?1, ?2, ?3, NULL)",
        params![default_node_id, default_fingerprint, now_ms],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(NodeIdentityRecord {
        node_id: default_node_id.to_owned(),
        identity_fingerprint: default_fingerprint.to_owned(),
        created_at_ms: now_ms,
        rotated_at_ms: None,
    })
}

fn exec_rotate_node_identity_and_clear_paired_devices(
    conn: &mut Connection,
    keys: &ReceiptKeys,
    new_node_id: &str,
    new_fingerprint: &str,
    now_ms: i64,
) -> Result<NodeIdentityRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    tx.execute("DELETE FROM push_targets", [])
        .map_err(|e| map_unavailable(&e))?;
    tx.execute("DELETE FROM command_idempotency", [])
        .map_err(|e| map_unavailable(&e))?;
    tx.execute("DELETE FROM paired_devices", [])
        .map_err(|e| map_unavailable(&e))?;
    let existing = query_node_identity(&tx)?;
    let created_at_ms = existing.map_or(now_ms, |r| r.created_at_ms);
    tx.execute(
        "INSERT INTO node_identity (
           singleton, node_id, identity_fingerprint, created_at_ms, rotated_at_ms
         ) VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT(singleton) DO UPDATE SET
           node_id = excluded.node_id,
           identity_fingerprint = excluded.identity_fingerprint,
           rotated_at_ms = excluded.rotated_at_ms",
        params![new_node_id, new_fingerprint, created_at_ms, now_ms],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    keys.clear()?;
    Ok(NodeIdentityRecord {
        node_id: new_node_id.to_owned(),
        identity_fingerprint: new_fingerprint.to_owned(),
        created_at_ms,
        rotated_at_ms: Some(now_ms),
    })
}

fn exec_upsert_paired_device_record(
    conn: &mut Connection,
    record: &PairedDeviceRecord,
) -> Result<(), ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let auth_gen = i64::try_from(record.auth_generation).map_err(|_| {
        ControlStoreError::InvalidInput("auth_generation 超出有符号 64 位整数范围".to_owned())
    })?;
    tx.execute(
        "INSERT INTO paired_devices (
           device_id, role, public_key_b64, auth_generation,
           revoked, push_target_id, record_signature, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(device_id) DO UPDATE SET
           role = excluded.role,
           public_key_b64 = excluded.public_key_b64,
           auth_generation = excluded.auth_generation,
           revoked = excluded.revoked,
           push_target_id = excluded.push_target_id,
           record_signature = excluded.record_signature,
           updated_at_ms = excluded.updated_at_ms",
        params![
            record.device_id,
            record.role,
            record.public_key_b64,
            auth_gen,
            i64::from(u8::from(record.revoked)),
            record.push_target_id,
            record.record_signature,
            record.updated_at_ms,
        ],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(())
}

fn exec_approve_or_repair_device_record(
    conn: &mut Connection,
    write: &PairedDeviceWrite,
    sign_fn: TrustRecordSignFn,
) -> Result<PairedDeviceRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let existing_gen: Option<i64> = tx
        .query_row(
            "SELECT auth_generation FROM paired_devices WHERE device_id = ?1",
            params![write.device_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    let prev_gen = match existing_gen {
        Some(v) => u64::try_from(v).map_err(|_| {
            ControlStoreError::InvalidInput("既有 auth_generation 超出无符号范围".to_owned())
        })?,
        None => 0,
    };
    let next_gen = prev_gen
        .checked_add(1)
        .ok_or_else(|| ControlStoreError::InvalidInput("auth_generation 溢出".to_owned()))?;
    let next_gen_i64 = i64::try_from(next_gen).map_err(|_| {
        ControlStoreError::InvalidInput(
            "auth_generation 超出 SQLite 有符号 64 位整数范围".to_owned(),
        )
    })?;

    let record_signature = sign_fn(next_gen)?;
    if record_signature.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "record_signature 不能为空".to_owned(),
        ));
    }

    tx.execute(
        "INSERT INTO paired_devices (
           device_id, role, public_key_b64, auth_generation,
           revoked, push_target_id, record_signature, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7)
         ON CONFLICT(device_id) DO UPDATE SET
           role = excluded.role,
           public_key_b64 = excluded.public_key_b64,
           auth_generation = excluded.auth_generation,
           revoked = 0,
           push_target_id = excluded.push_target_id,
           record_signature = excluded.record_signature,
           updated_at_ms = excluded.updated_at_ms",
        params![
            write.device_id,
            write.role,
            write.public_key_b64,
            next_gen_i64,
            write.push_target_id,
            record_signature,
            write.updated_at_ms,
        ],
    )
    .map_err(|e| map_unavailable(&e))?;
    if write.role == "notifier" {
        tx.execute(
            "DELETE FROM push_targets WHERE client_device_id = ?1",
            params![write.device_id],
        )
        .map_err(|e| map_unavailable(&e))?;
    } else {
        tx.execute(
            "DELETE FROM push_targets WHERE client_device_id = ?1 OR notifier_device_id = ?1",
            params![write.device_id],
        )
        .map_err(|e| map_unavailable(&e))?;
    }
    tx.commit().map_err(|e| map_unavailable(&e))?;

    Ok(PairedDeviceRecord {
        device_id: write.device_id.clone(),
        role: write.role.clone(),
        public_key_b64: write.public_key_b64.clone(),
        auth_generation: next_gen,
        revoked: false,
        push_target_id: write.push_target_id.clone(),
        record_signature: Some(record_signature),
        updated_at_ms: write.updated_at_ms,
    })
}

fn exec_revoke_paired_device_record(
    conn: &mut Connection,
    device_id: &str,
    now_ms: i64,
    sign_fn: TrustRecordSignFn,
) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let existing: Option<(String, String, i64, i64, Option<String>)> = tx
        .query_row(
            "SELECT role, public_key_b64, auth_generation, revoked, push_target_id
             FROM paired_devices
             WHERE device_id = ?1",
            params![device_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;

    let Some((role, public_key_b64, auth_gen_i64, revoked_i64, push_target_id)) = existing else {
        return Ok(None);
    };
    if revoked_i64 != 0 {
        return Ok(None);
    }
    let prev_gen = u64::try_from(auth_gen_i64).map_err(|_| {
        ControlStoreError::InvalidInput("既有 auth_generation 超出无符号范围".to_owned())
    })?;
    let next_gen = prev_gen
        .checked_add(1)
        .ok_or_else(|| ControlStoreError::InvalidInput("auth_generation 溢出".to_owned()))?;
    let next_gen_i64 = i64::try_from(next_gen).map_err(|_| {
        ControlStoreError::InvalidInput(
            "auth_generation 超出 SQLite 有符号 64 位整数范围".to_owned(),
        )
    })?;

    let record_signature = sign_fn(next_gen)?;
    if record_signature.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "record_signature 不能为空".to_owned(),
        ));
    }

    tx.execute(
        "UPDATE paired_devices
         SET auth_generation = ?1,
             revoked = 1,
             record_signature = ?2,
             updated_at_ms = ?3
         WHERE device_id = ?4",
        params![next_gen_i64, record_signature, now_ms, device_id],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.execute(
        "DELETE FROM push_targets WHERE client_device_id = ?1 OR notifier_device_id = ?1",
        params![device_id],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;

    Ok(Some(PairedDeviceRecord {
        device_id: device_id.to_owned(),
        role,
        public_key_b64,
        auth_generation: next_gen,
        revoked: true,
        push_target_id,
        record_signature: Some(record_signature),
        updated_at_ms: now_ms,
    }))
}

fn exec_list_paired_device_records(
    conn: &Connection,
) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
    let mut stmt = conn
        .prepare(
            "SELECT device_id, role, public_key_b64, auth_generation,
                    revoked, push_target_id, record_signature, updated_at_ms
             FROM paired_devices
             ORDER BY device_id ASC",
        )
        .map_err(|e| map_unavailable(&e))?;
    let rows = stmt
        .query_map([], |row| {
            let auth_gen_i64: i64 = row.get(3)?;
            let revoked_i64: i64 = row.get(4)?;
            let auth_generation = u64::try_from(auth_gen_i64).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    3,
                    rusqlite::types::Type::Integer,
                    Box::new(err),
                )
            })?;
            Ok(PairedDeviceRecord {
                device_id: row.get(0)?,
                role: row.get(1)?,
                public_key_b64: row.get(2)?,
                auth_generation,
                revoked: revoked_i64 != 0,
                push_target_id: row.get(5)?,
                record_signature: row.get(6)?,
                updated_at_ms: row.get(7)?,
            })
        })
        .map_err(|e| map_unavailable(&e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_unavailable(&e))
}

fn exec_backup_online_to_path(
    src_conn: &Connection,
    dest_sqlite_path: &Path,
) -> Result<ControlBackupMetadata, ControlStoreError> {
    if let Some(parent) = dest_sqlite_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| ControlStoreError::Unavailable(format!("创建导出目录失败：{err}")))?;
    }

    let existed_before = dest_sqlite_path.exists();
    {
        let mut dst_conn = Connection::open_with_flags(
            dest_sqlite_path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|err| ControlStoreError::Unavailable(format!("打开导出文件失败：{err}")))?;

        let backup = Backup::new(src_conn, &mut dst_conn).map_err(|err| {
            ControlStoreError::Unavailable(format!("创建在线备份上下文失败：{err}"))
        })?;
        if let Err(err) = backup.step(-1) {
            drop(backup);
            drop(dst_conn);
            if !existed_before {
                let _ = std::fs::remove_file(dest_sqlite_path);
            }
            return Err(ControlStoreError::Unavailable(format!(
                "执行在线全量导出失败：{err}"
            )));
        }
    }

    let payload = std::fs::read(dest_sqlite_path)
        .map_err(|err| ControlStoreError::Unavailable(format!("读取导出副本失败：{err}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&payload);
    let digest = hasher.finalize();
    let control_db_sha256 = digest.iter().fold(String::with_capacity(64), |mut acc, b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{b:02x}");
        acc
    });

    let schema_version: u32 = src_conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|e| map_unavailable(&e))?;
    let identity = query_node_identity(src_conn)?;
    let (node_id, identity_fingerprint) = identity.map_or_else(
        || (String::new(), String::new()),
        |id| (id.node_id, id.identity_fingerprint),
    );

    Ok(ControlBackupMetadata {
        node_id,
        identity_fingerprint,
        control_schema_version: schema_version,
        control_db_sha256,
        byte_len: u64::try_from(payload.len()).unwrap_or(u64::MAX),
    })
}

mod readonly;
pub use readonly::{
    SnapshotError, inspect_staged_sqlite_readonly, read_archived_session_ids_readonly,
    validate_staged_sqlite_readonly,
};

#[cfg(test)]
mod tests;
