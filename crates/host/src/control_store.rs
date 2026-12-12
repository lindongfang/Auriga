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

use auriga_contract::ContractErrorCategory;
use auriga_control_plane::ports::control_store::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlBackupMetadata,
    ControlStore, ControlStoreError, NodeIdentityRecord, PairedDeviceRecord, PairedDeviceWrite,
    PersistentIdempotencyEntry, PersistentIdempotencyLookup, PushTargetRecord, SessionRecord,
    StoreReadiness, TrustRecordSignFn, WorkspaceRecord, validate_approval_audit_ids,
    validate_approval_audit_record, validate_paired_device_write,
    validate_persistent_idempotency_entry, validate_push_target_record, validate_session_record,
    validate_workspace_record,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, backup::Backup, params};
use sha2::{Digest, Sha256};

/// 当前程序支持的 `control.db` 结构版本号。
pub const CURRENT_CONTROL_SCHEMA_VERSION: u32 = 6;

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

/// 默认内置只前进迁移脚本表（`v1 -> v2 -> v3 -> v4 -> v5 -> v6`）。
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
#[derive(Debug)]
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

impl fmt::Display for ControlStoreInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleNewerSchema { found, supported } => write!(
                f,
                "control.db 版本过高（发现 v{found}，当前仅支持 <= v{supported}），已只读拒启"
            ),
            Self::DatabaseLocked { reason } => write!(f, "control.db 已被独占锁定：{reason}"),
            Self::BackupFailed { reason } => write!(f, "control.db 在线备份失败：{reason}"),
            Self::MigrationFailed {
                target_version,
                reason,
            } => write!(
                f,
                "control.db 迁移至 v{target_version} 失败并已回滚：{reason}"
            ),
            Self::Io(err) => write!(f, "control.db 文件操作失败：{err}"),
            Self::Sqlite(msg) => write!(f, "control.db SQLite 错误：{msg}"),
        }
    }
}

impl std::error::Error for ControlStoreInitError {}

enum ControlDbRequest {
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
}

impl SqliteControlStore {
    /// 以默认支持版本（`v4`）及内置 [`DEFAULT_MIGRATIONS`] 打开、迁移或初始化 `control.db` 并获取运行期独占锁。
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
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), ControlStoreInitError>>(1);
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
            Ok(Ok(())) => Ok(Self {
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

impl ControlStore for SqliteControlStore {
    fn session_catalog_revision(&self) -> Option<u64> {
        // 与 shutdown 保持相同锁序。已停机或写线程异常退出时不能以缓存掩盖存储错误。
        let tx = self.tx.lock().ok()?;
        tx.as_ref()?;
        let writer = self.writer_handle.lock().ok()?;
        (!writer.as_ref()?.is_finished()).then(|| self.catalog_revision.load(Ordering::Acquire))
    }

    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
        self.send_req(|reply| ControlDbRequest::Readiness { reply })
            .map_err(ContractErrorCategory::from)
    }

    fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError> {
        validate_workspace_record(&record)?;
        self.send_req(|reply| ControlDbRequest::RegisterWorkspace { record, reply })
    }

    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
        let workspace_id = workspace_id.to_owned();
        self.send_req(|reply| ControlDbRequest::GetWorkspace {
            workspace_id,
            reply,
        })
    }

    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListWorkspaces { reply })
    }

    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError> {
        validate_session_record(&record)?;
        self.send_req(|reply| ControlDbRequest::CreateSession { record, reply })
    }

    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError> {
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::GetSession { session_id, reply })
    }

    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListSessions {
            include_archived,
            reply,
        })
    }

    fn update_session_title(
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

    fn bind_native_session_id(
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

    fn check_persistent_idempotency(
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

    fn record_persistent_idempotency(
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

    fn record_approval_audit(&self, record: ApprovalAuditRecord) -> Result<(), ControlStoreError> {
        validate_approval_audit_record(&record)?;
        self.send_req(|reply| ControlDbRequest::RecordApprovalAudit { record, reply })
    }

    fn finalize_approval_audit(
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

    fn list_approval_audits(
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

    fn set_session_archived(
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

    fn mark_session_worktree_cleaned(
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

    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let session_id = session_id.to_owned();
        self.send_req(|reply| ControlDbRequest::DeleteSessionHard { session_id, reply })
    }

    fn find_session_by_native_id(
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

    fn get_or_init_node_identity(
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

    fn rotate_node_identity_and_clear_paired_devices(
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

    fn upsert_paired_device_record(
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

    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        self.send_req(|reply| ControlDbRequest::ListPairedDeviceRecords { reply })
    }

    fn approve_or_repair_device_record(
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

    fn revoke_paired_device_record(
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

    fn backup_online_to_path(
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

    fn upsert_push_target_record(
        &self,
        record: PushTargetRecord,
    ) -> Result<PushTargetRecord, ControlStoreError> {
        validate_push_target_record(&record)?;
        self.send_req(|reply| ControlDbRequest::UpsertPushTargetRecord { record, reply })
    }

    fn delete_push_target_for_client(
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

    fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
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
    init_tx: &mpsc::SyncSender<Result<(), ControlStoreInitError>>,
    rx: &mpsc::Receiver<ControlDbRequest>,
    catalog_revision: &AtomicU64,
) {
    let mut conn = match open_exclusive_and_migrate(db_path, config, supported_version, migrations)
    {
        Ok(c) => {
            let _ = init_tx.send(Ok(()));
            c
        }
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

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
        if handle_db_request(&mut conn, req) {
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
        init_v6_schema(&mut conn)?;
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

fn init_v6_schema(conn: &mut Connection) -> Result<(), ControlStoreInitError> {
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

         PRAGMA user_version = 6;",
    )
    .map_err(|err| map_open_error(&err))?;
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

fn handle_db_request(conn: &mut Connection, req: ControlDbRequest) -> bool {
    match req {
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
        other => handle_m2_db_request(conn, other),
    }
}

fn handle_m2_db_request(conn: &mut Connection, req: ControlDbRequest) -> bool {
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
        ControlDbRequest::RotateNodeIdentityAndClearPairedDevices {
            new_node_id,
            new_fingerprint,
            now_ms,
            reply,
        } => {
            let _ = reply.send(exec_rotate_node_identity_and_clear_paired_devices(
                conn,
                &new_node_id,
                &new_fingerprint,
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
    client_id: &str,
    request_id: &str,
    fingerprint: &str,
    now_ms: i64,
    window_ms: i64,
) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    let existing: Option<(String, String, i64)> = tx
        .query_row(
            "SELECT fingerprint, outcome_json, created_at_ms
             FROM command_idempotency
             WHERE client_id = ?1 AND request_id = ?2",
            params![client_id, request_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;

    let Some((existing_fp, outcome_json, created_at_ms)) = existing else {
        return Ok(PersistentIdempotencyLookup::Fresh);
    };

    if now_ms.saturating_sub(created_at_ms) >= window_ms {
        tx.execute(
            "DELETE FROM command_idempotency WHERE client_id = ?1 AND request_id = ?2",
            params![client_id, request_id],
        )
        .map_err(|e| map_unavailable(&e))?;
        tx.commit().map_err(|e| map_unavailable(&e))?;
        return Ok(PersistentIdempotencyLookup::Fresh);
    }

    if existing_fp == fingerprint {
        Ok(PersistentIdempotencyLookup::Replay(outcome_json))
    } else {
        Ok(PersistentIdempotencyLookup::Conflict)
    }
}

fn exec_record_persistent_idempotency(
    conn: &mut Connection,
    entry: &PersistentIdempotencyEntry,
    max_per_client: usize,
    prune_before_ms: i64,
) -> Result<(), ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;

    // 1. 按时间窗口清理过期记录（保留 strictly greater than prune_before_ms）。
    tx.execute(
        "DELETE FROM command_idempotency WHERE created_at_ms <= ?1",
        params![prune_before_ms],
    )
    .map_err(|e| map_unavailable(&e))?;

    // 2. 若窗口内仍存在同键记录，同指纹幂等覆盖，异指纹拒绝冲突。
    let existing_fp: Option<String> = tx
        .query_row(
            "SELECT fingerprint
             FROM command_idempotency
             WHERE client_id = ?1 AND request_id = ?2",
            params![entry.client_id, entry.request_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| map_unavailable(&e))?;
    if let Some(fp) = existing_fp
        && fp != entry.fingerprint
    {
        return Err(ControlStoreError::AlreadyExists(format!(
            "client_id={} request_id={} 指纹冲突",
            entry.client_id, entry.request_id
        )));
    }

    tx.execute(
        "INSERT INTO command_idempotency (
           client_id, request_id, fingerprint, outcome_json, created_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(client_id, request_id) DO UPDATE SET
           fingerprint = excluded.fingerprint,
           outcome_json = excluded.outcome_json,
           created_at_ms = excluded.created_at_ms",
        params![
            entry.client_id,
            entry.request_id,
            entry.fingerprint,
            entry.outcome_json,
            entry.created_at_ms,
        ],
    )
    .map_err(|e| map_unavailable(&e))?;

    // 3. 按单客户端条数上限淘汰最旧条目（与内存端 created_at_ms ASC, request_id ASC 淘汰序严格一致）。
    let cap = i64::try_from(max_per_client.max(1)).unwrap_or(i64::MAX);
    tx.execute(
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
    )
    .map_err(|e| map_unavailable(&e))?;

    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(())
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
        return ControlStoreError::AlreadyExists(format!("{context}：{err}"));
    }
    ControlStoreError::Unavailable(err.to_string())
}

fn map_unavailable(err: &rusqlite::Error) -> ControlStoreError {
    ControlStoreError::Unavailable(err.to_string())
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
    new_node_id: &str,
    new_fingerprint: &str,
    now_ms: i64,
) -> Result<NodeIdentityRecord, ControlStoreError> {
    let tx = conn.transaction().map_err(|e| map_unavailable(&e))?;
    tx.execute("DELETE FROM push_targets", [])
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

#[cfg(test)]
mod tests {
    use super::*;

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(prefix: &str) -> Self {
            let pid = std::process::id();
            let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("auriga-cstr-test-{prefix}-{pid}-{seq}"));
            std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
            Self(dir)
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn issue_532_session_catalog_revision_tracks_both_stores()
    -> Result<(), Box<dyn std::error::Error>> {
        use auriga_control_plane::ports::control_store::InMemoryControlStore;

        let dir = TempTestDir::new("catalog");
        let sqlite =
            SqliteControlStore::open(dir.0.join("control.db"), ControlStoreConfig::default())?;
        let memory = InMemoryControlStore::new();
        for store in [&memory as &dyn ControlStore, &sqlite] {
            let revision = || store.session_catalog_revision().expect("storage is live");
            let mut last = revision();
            let mut assert_invalidated = || {
                let current = revision();
                assert_ne!(last, current);
                last = current;
            };
            let workspace = store.register_workspace(WorkspaceRecord {
                workspace_id: "ws".into(),
                canonical_path: "/repo".into(),
                display_name: "repo".into(),
                created_at_ms: 1,
            })?;
            assert_invalidated();
            assert_eq!(store.list_workspaces()?, [workspace]);
            let original = store.create_session(SessionRecord {
                session_id: "a".into(),
                workspace_id: "ws".into(),
                harness_id: "mock".into(),
                native_session_id: None,
                title: None,
                archived: false,
                git_branch: Some("branch".into()),
                is_worktree: true,
                worktree_path: Some("worktree".into()),
                worktree_cleaned: false,
                created_at_ms: 1,
                updated_at_ms: 1,
            })?;
            assert_invalidated();
            assert_eq!(store.get_session("a")?, Some(original.clone()));
            let second = store.create_session(SessionRecord {
                session_id: "b".into(),
                updated_at_ms: 3,
                ..original
            })?;
            assert_invalidated();
            store.update_session_title("a", Some("renamed".into()), 2)?;
            assert_invalidated();
            let rows = store.list_sessions(false)?;
            assert_eq!(rows[0], second);
            assert_eq!(rows[1].title.as_deref(), Some("renamed"));

            store.bind_native_session_id("a", "native", 4)?;
            assert_invalidated();
            let rows = store.list_sessions(false)?;
            assert_eq!(rows[0].session_id, "a");
            assert_eq!(rows[0].native_session_id.as_deref(), Some("native"));
            store.set_session_archived("a", true, 5)?;
            assert_invalidated();
            assert_eq!(store.list_sessions(false)?, std::slice::from_ref(&second));
            store.mark_session_worktree_cleaned("a", true, 6)?;
            assert_invalidated();
            let all = store.list_sessions(true)?;
            assert!(all[0].archived && all[0].worktree_cleaned);
            assert_eq!(all[1], second);
            assert!(store.delete_session_hard("a")?);
            assert_invalidated();
            assert_eq!(store.list_sessions(true)?, [second]);
            store.get_or_init_node_identity("node", "fingerprint", 7)?;
            assert!(store.list_paired_device_records()?.is_empty());
            assert_eq!(revision(), last);
        }
        sqlite.shutdown()?;
        assert_eq!(sqlite.session_catalog_revision(), None);
        Ok(())
    }

    fn verify_cstr_007_v3_migration_and_archive_delete(store: &SqliteControlStore, dir: &Path) {
        assert_eq!(
            store.readiness(),
            Ok(StoreReadiness {
                schema_version: CURRENT_CONTROL_SCHEMA_VERSION
            })
        );

        let backups_dir = dir.join("backups");
        let entries: Vec<PathBuf> = std::fs::read_dir(&backups_dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        assert_eq!(entries.len(), 1);
        let bak_conn = Connection::open_with_flags(&entries[0], OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let bak_ok: String = bak_conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(bak_ok, "ok");
        drop(bak_conn);

        assert!(matches!(
            store.check_persistent_idempotency("cli-legacy", "req-legacy", "fp-legacy", 130, 60_000),
            Ok(PersistentIdempotencyLookup::Replay(ref outcome)) if outcome.contains("ok")
        ));

        let found = store
            .find_session_by_native_id("ws-1", "mock", "nat-legacy")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            found.as_ref().map(|s| s.session_id.as_str()),
            Some("s-legacy")
        );
        let dup = store.create_session(SessionRecord {
            session_id: "s-dup".to_owned(),
            workspace_id: "ws-1".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: Some("nat-legacy".to_owned()),
            title: None,
            archived: false,
            created_at_ms: 200,
            updated_at_ms: 200,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
        });
        assert!(matches!(dup, Err(ControlStoreError::AlreadyExists(_))));
        for sid in ["s-null-1", "s-null-2"] {
            store
                .create_session(SessionRecord {
                    session_id: sid.to_owned(),
                    workspace_id: "ws-1".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: None,
                    title: None,
                    archived: false,
                    created_at_ms: 201,
                    updated_at_ms: 201,
                    git_branch: None,
                    is_worktree: false,
                    worktree_path: None,
                    worktree_cleaned: false,
                })
                .unwrap_or_else(|e| panic!("{e}"));
        }

        let archived = store
            .set_session_archived("s-legacy", true, 250)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(archived.archived);
        assert!(matches!(
            store.set_session_archived("missing-sess-sqlite", true, 250),
            Err(ControlStoreError::NotFound(_))
        ));
        assert_eq!(store.list_sessions(false).unwrap_or_default().len(), 2);
        assert_eq!(store.list_sessions(true).unwrap_or_default().len(), 3);

        assert_eq!(store.delete_session_hard("s-legacy"), Ok(true));
        assert_eq!(store.delete_session_hard("s-legacy"), Ok(false));
        assert_eq!(store.get_session("s-legacy"), Ok(None));
        assert_eq!(
            store
                .list_approval_audits("s-legacy")
                .unwrap_or_default()
                .len(),
            1
        );
    }

    fn verify_cstr_007_identity_backup_and_rotate(
        store: &SqliteControlStore,
        db_path: &Path,
        dir: &Path,
    ) {
        let id1 = store
            .get_or_init_node_identity("node-host-1", "fp-1", 300)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id1.node_id, "node-host-1");
        store
            .upsert_paired_device_record(PairedDeviceRecord {
                device_id: "dev-sql-1".to_owned(),
                role: "client".to_owned(),
                public_key_b64: "cGs=".to_owned(),
                auth_generation: 2,
                revoked: false,
                push_target_id: None,
                record_signature: Some("sig".to_owned()),
                updated_at_ms: 310,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            store.list_paired_device_records().unwrap_or_default().len(),
            1
        );

        assert!(matches!(
            store.backup_online_to_path(db_path),
            Err(ControlStoreError::InvalidInput(_))
        ));
        let export_path = dir.join("exported.sqlite");
        let meta = store
            .backup_online_to_path(&export_path)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(meta.node_id, "node-host-1");
        assert_eq!(meta.identity_fingerprint, "fp-1");
        assert_eq!(meta.control_schema_version, CURRENT_CONTROL_SCHEMA_VERSION);
        assert!(meta.byte_len > 0);
        assert_eq!(meta.control_db_sha256.len(), 64);

        let exported_conn =
            Connection::open_with_flags(&export_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap_or_else(|e| panic!("{e}"));
        let integrity: String = exported_conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(integrity, "ok");
        drop(exported_conn);

        let id2 = store
            .rotate_node_identity_and_clear_paired_devices("node-host-2", "fp-2", 400)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id2.node_id, "node-host-2");
        assert_eq!(id2.rotated_at_ms, Some(400));
        assert!(
            store
                .list_paired_device_records()
                .unwrap_or_default()
                .is_empty()
        );
    }

    fn verify_cstr_007_rollback_and_newer_version(v3_template: &Path, sub_dir: &Path) {
        std::fs::create_dir_all(sub_dir).unwrap_or_else(|e| panic!("{e}"));
        // 1. 取 v3 副本注入部分 DDL 失败迁移，验证原子回滚保 v3 且不推进版本号：
        let rollback_db = sub_dir.join("rollback_v3.db");
        std::fs::copy(v3_template, &rollback_db).unwrap_or_else(|e| panic!("{e}"));
        let bad_migrations = [
            MigrationStep {
                target_version: 2,
                sql: "",
            },
            MigrationStep {
                target_version: 3,
                sql: "",
            },
            MigrationStep {
                target_version: 4,
                sql: "CREATE TABLE partial_ok(id INTEGER PRIMARY KEY); INVALID SQL SYNTAX HERE;",
            },
            MigrationStep {
                target_version: 5,
                sql: "",
            },
            MigrationStep {
                target_version: 6,
                sql: "",
            },
        ];
        let fail_res = SqliteControlStore::open_with_migrations(
            &rollback_db,
            ControlStoreConfig::default(),
            CURRENT_CONTROL_SCHEMA_VERSION,
            &bad_migrations,
        );
        assert!(matches!(
            fail_res,
            Err(ControlStoreInitError::MigrationFailed { .. })
        ));
        let rb_conn = Connection::open_with_flags(&rollback_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let rb_ver: u32 = rb_conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rb_ver, 3);
        let partial_cnt: i64 = rb_conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'partial_ok'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(partial_cnt, 0);
        drop(rb_conn);

        // 2. 高版本 (user_version = 99) 拒启前后原始字节级零改写：
        let v99_db = sub_dir.join("newer_v99.db");
        std::fs::copy(v3_template, &v99_db).unwrap_or_else(|e| panic!("{e}"));
        {
            let c = Connection::open(&v99_db).unwrap_or_else(|e| panic!("{e}"));
            c.execute_batch("PRAGMA user_version = 99;")
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let raw_before = std::fs::read(&v99_db).unwrap_or_else(|e| panic!("{e}"));
        let err99 = SqliteControlStore::open(&v99_db, ControlStoreConfig::default());
        assert!(matches!(
            err99,
            Err(ControlStoreInitError::IncompatibleNewerSchema { .. })
        ));
        let raw_after = std::fs::read(&v99_db).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(raw_before, raw_after);
    }

    #[test]
    fn cstr_007_sqlite_v3_to_v4_migration_and_new_ports_contract() {
        let dir = TempTestDir::new("cstr007");
        let db_path = dir.0.join("control.db");

        {
            let conn = Connection::open(&db_path).unwrap_or_else(|e| panic!("{e}"));
            conn.execute_batch(
                "CREATE TABLE workspaces (
                   workspace_id TEXT PRIMARY KEY,
                   canonical_path TEXT NOT NULL UNIQUE,
                   display_name TEXT NOT NULL,
                   created_at_ms INTEGER NOT NULL
                 );
                 CREATE TABLE sessions (
                   session_id TEXT PRIMARY KEY,
                   workspace_id TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
                   harness_id TEXT NOT NULL,
                   native_session_id TEXT,
                   title TEXT,
                   archived INTEGER NOT NULL DEFAULT 0,
                   created_at_ms INTEGER NOT NULL,
                   updated_at_ms INTEGER NOT NULL
                 );
                 CREATE TABLE command_idempotency (
                   client_id TEXT NOT NULL,
                   request_id TEXT NOT NULL,
                   fingerprint TEXT NOT NULL,
                   outcome_json TEXT NOT NULL,
                   created_at_ms INTEGER NOT NULL,
                   PRIMARY KEY (client_id, request_id)
                 );
                 CREATE TABLE approval_audit (
                   audit_id INTEGER PRIMARY KEY AUTOINCREMENT,
                   session_id TEXT NOT NULL,
                   subagent_session_id TEXT,
                   approval_id TEXT NOT NULL,
                   decision TEXT NOT NULL,
                   selected_option_id TEXT,
                   source_channel TEXT NOT NULL,
                   source_actor TEXT NOT NULL,
                   decided_at_ms INTEGER NOT NULL,
                   UNIQUE (session_id, approval_id)
                 );
                 INSERT INTO workspaces VALUES ('ws-1', 'D:/ws/1', 'WS 1', 100);
                 INSERT INTO sessions VALUES ('s-legacy', 'ws-1', 'mock', 'nat-legacy', 'Legacy', 0, 100, 100);
                 INSERT INTO command_idempotency VALUES ('cli-legacy', 'req-legacy', 'fp-legacy', '{\"status\":\"ok\"}', 110);
                 INSERT INTO approval_audit (session_id, subagent_session_id, approval_id, decision, selected_option_id, source_channel, source_actor, decided_at_ms)
                 VALUES ('s-legacy', NULL, 'appr-legacy', 'selected', 'allow', 'local_owner_ipc', 'local:owner', 120);
                 PRAGMA user_version = 3;",
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }

        let v3_template = dir.0.join("v3_template.db");
        std::fs::copy(&db_path, &v3_template).unwrap_or_else(|e| panic!("{e}"));
        verify_cstr_007_rollback_and_newer_version(&v3_template, &dir.0.join("sub_checks"));

        let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        verify_cstr_007_v3_migration_and_archive_delete(&store, &dir.0);
        verify_cstr_007_identity_backup_and_rotate(&store, &db_path, &dir.0);
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn cstr_008_sqlite_signed_trust_ledger_transactions_and_rollback() {
        let dir = TempTestDir::new("cstr008");
        let db_path = dir.0.join("control.db");
        let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));

        // 1. 首次批准应从代次 1 起步并写入签名
        let first = store
            .approve_or_repair_device_record(
                PairedDeviceWrite {
                    device_id: "dev-1".to_owned(),
                    role: "client".to_owned(),
                    public_key_b64: "pk-1".to_owned(),
                    push_target_id: None,
                    updated_at_ms: 100,
                },
                Box::new(|auth_gen| Ok(format!("sig:dev-1:client:{auth_gen}:false"))),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(first.auth_generation, 1);
        assert!(!first.revoked);
        assert_eq!(
            first.record_signature.as_deref(),
            Some("sig:dev-1:client:1:false")
        );

        // 2. 签名回调失败必须触发事务完整回滚，保留既有代次 1 记录不变
        let err = store
            .approve_or_repair_device_record(
                PairedDeviceWrite {
                    device_id: "dev-1".to_owned(),
                    role: "notifier".to_owned(),
                    public_key_b64: "pk-new".to_owned(),
                    push_target_id: Some("apns-1".to_owned()),
                    updated_at_ms: 200,
                },
                Box::new(|_auth_gen| {
                    Err(ControlStoreError::Unavailable("模拟签名失败".to_owned()))
                }),
            )
            .expect_err("签名失败应拒绝落库");
        assert!(matches!(err, ControlStoreError::Unavailable(_)));
        let list_after_fail = store
            .list_paired_device_records()
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(list_after_fail, vec![first.clone()]);

        // 3. 吊销递增代次至 2 并标记 revoked = true；再次吊销幂等返回 Ok(None)
        let revoked = store
            .revoke_paired_device_record(
                "dev-1",
                300,
                Box::new(|auth_gen| Ok(format!("sig:dev-1:client:{auth_gen}:true"))),
            )
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("首次吊销应返回记录");
        assert_eq!(revoked.auth_generation, 2);
        assert!(revoked.revoked);
        assert_eq!(
            revoked.record_signature.as_deref(),
            Some("sig:dev-1:client:2:true")
        );
        assert_eq!(
            store
                .revoke_paired_device_record(
                    "dev-1",
                    400,
                    Box::new(|auth_gen| Ok(format!("sig:unexpected:{auth_gen}"))),
                )
                .unwrap_or_else(|e| panic!("{e}")),
            None
        );

        // 4. 重配对在吊销记录上递增至代次 3 并解除吊销
        let repaired = store
            .approve_or_repair_device_record(
                PairedDeviceWrite {
                    device_id: "dev-1".to_owned(),
                    role: "notifier".to_owned(),
                    public_key_b64: "pk-2".to_owned(),
                    push_target_id: Some("apns-2".to_owned()),
                    updated_at_ms: 500,
                },
                Box::new(|auth_gen| Ok(format!("sig:dev-1:notifier:{auth_gen}:false"))),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(repaired.auth_generation, 3);
        assert!(!repaired.revoked);
        assert_eq!(repaired.push_target_id.as_deref(), Some("apns-2"));

        // 5. 空 device_id / 空 public_key_b64 必须被 InvalidInput 拒绝且零污染
        assert!(matches!(
            store.approve_or_repair_device_record(
                PairedDeviceWrite {
                    device_id: "   ".to_owned(),
                    role: "client".to_owned(),
                    public_key_b64: "pk".to_owned(),
                    push_target_id: None,
                    updated_at_ms: 600,
                },
                Box::new(|auth_gen| Ok(format!("sig:{auth_gen}"))),
            ),
            Err(ControlStoreError::InvalidInput(_))
        ));
        assert!(matches!(
            store.revoke_paired_device_record("", 600, Box::new(|g| Ok(format!("sig:{g}")))),
            Err(ControlStoreError::InvalidInput(_))
        ));

        // 6. 8 线程并发混合审批与撤销同一设备，验证事务内代际严格单调递增且签名绑对代次
        let store = assert_cstr_008_concurrent_monotonicity(store);
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    fn assert_cstr_008_concurrent_monotonicity(store: SqliteControlStore) -> SqliteControlStore {
        let store = std::sync::Arc::new(store);
        let mut handles = Vec::new();
        for tid in 0..8_usize {
            let st = std::sync::Arc::clone(&store);
            handles.push(std::thread::spawn(move || {
                for step in 0..6_i64 {
                    let ts = 700 + i64::try_from(tid).unwrap_or(0) * 100 + step;
                    if step % 3 == 2 {
                        if let Ok(Some(rec)) = st.revoke_paired_device_record(
                            "dev-concurrent",
                            ts,
                            Box::new(|next_gen| Ok(format!("conc:rev:{next_gen}"))),
                        ) {
                            assert_eq!(
                                rec.record_signature.as_deref(),
                                Some(format!("conc:rev:{}", rec.auth_generation).as_str())
                            );
                        }
                    } else {
                        let rec = st
                            .approve_or_repair_device_record(
                                PairedDeviceWrite {
                                    device_id: "dev-concurrent".to_owned(),
                                    role: "client".to_owned(),
                                    public_key_b64: format!("pk-{tid}-{step}"),
                                    push_target_id: None,
                                    updated_at_ms: ts,
                                },
                                Box::new(|next_gen| Ok(format!("conc:app:{next_gen}"))),
                            )
                            .unwrap_or_else(|e| panic!("{e}"));
                        assert_eq!(
                            rec.record_signature.as_deref(),
                            Some(format!("conc:app:{}", rec.auth_generation).as_str())
                        );
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap_or_else(|_| panic!("worker panic"));
        }
        let conc_final = store
            .list_paired_device_records()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|r| r.device_id == "dev-concurrent")
            .expect("concurrent record present");
        assert!(conc_final.auth_generation >= 32);

        std::sync::Arc::try_unwrap(store).expect("unwrap store")
    }

    fn seed_v4_control_db_for_cstr_009(db_path: &Path) {
        let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "CREATE TABLE workspaces (
               workspace_id TEXT PRIMARY KEY,
               canonical_path TEXT NOT NULL UNIQUE,
               display_name TEXT NOT NULL,
               created_at_ms INTEGER NOT NULL
             );
             CREATE TABLE sessions (
               session_id TEXT PRIMARY KEY,
               workspace_id TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
               harness_id TEXT NOT NULL,
               native_session_id TEXT,
               title TEXT,
               archived INTEGER NOT NULL DEFAULT 0,
               created_at_ms INTEGER NOT NULL,
               updated_at_ms INTEGER NOT NULL
             );
             CREATE TABLE command_idempotency (
               client_id TEXT NOT NULL,
               request_id TEXT NOT NULL,
               fingerprint TEXT NOT NULL,
               outcome_json TEXT NOT NULL,
               created_at_ms INTEGER NOT NULL,
               PRIMARY KEY (client_id, request_id)
             );
             CREATE INDEX idx_command_idempotency_client_time
               ON command_idempotency (client_id, created_at_ms DESC);
             CREATE TABLE approval_audit (
               audit_id INTEGER PRIMARY KEY AUTOINCREMENT,
               session_id TEXT NOT NULL,
               subagent_session_id TEXT,
               approval_id TEXT NOT NULL,
               decision TEXT NOT NULL,
               selected_option_id TEXT,
               source_channel TEXT NOT NULL,
               source_actor TEXT NOT NULL,
               decided_at_ms INTEGER NOT NULL,
               UNIQUE (session_id, approval_id)
             );
             CREATE TABLE node_identity (
               singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
               node_id TEXT NOT NULL,
               identity_fingerprint TEXT NOT NULL,
               created_at_ms INTEGER NOT NULL,
               rotated_at_ms INTEGER
             );
             CREATE TABLE paired_devices (
               device_id TEXT PRIMARY KEY,
               role TEXT NOT NULL,
               public_key_b64 TEXT NOT NULL,
               auth_generation INTEGER NOT NULL,
               revoked INTEGER NOT NULL DEFAULT 0,
               push_target_id TEXT,
               record_signature TEXT,
               updated_at_ms INTEGER NOT NULL
             );
             CREATE UNIQUE INDEX idx_sessions_ws_harness_native
               ON sessions (workspace_id, harness_id, native_session_id)
               WHERE native_session_id IS NOT NULL;
             INSERT INTO workspaces (workspace_id, canonical_path, display_name, created_at_ms)
               VALUES ('ws-v4', '/tmp/ws-v4', 'WS V4', 100);
             INSERT INTO sessions (session_id, workspace_id, harness_id, native_session_id, title, archived, created_at_ms, updated_at_ms)
               VALUES ('sess-v4', 'ws-v4', 'codex', 'nat-v4', 'V4', 0, 100, 100);
             INSERT INTO command_idempotency VALUES ('cli-v4', 'req-v4', 'fp-v4', '{\"status\":\"ok\"}', 100);
             INSERT INTO approval_audit (session_id, subagent_session_id, approval_id, decision, selected_option_id, source_channel, source_actor, decided_at_ms)
               VALUES ('sess-v4', NULL, 'appr-v4', 'selected', 'allow', 'local_owner_ipc', 'local:owner', 100);
             INSERT INTO node_identity (singleton, node_id, identity_fingerprint, created_at_ms, rotated_at_ms)
               VALUES (1, 'node-v4-1', 'fp-v4-1', 100, NULL);
             INSERT INTO paired_devices (device_id, role, public_key_b64, auth_generation, revoked, push_target_id, record_signature, updated_at_ms)
               VALUES
                 ('client-v4', 'client', 'pk-c4', 1, 0, NULL, 'sig-c4', 100),
                 ('notifier-v4', 'notifier', 'pk-n4', 1, 0, 'pt_legacy_v4_1234', 'sig-n4', 100);
             PRAGMA user_version = 4;",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn seed_cstr_009_devices_and_test_upsert_conflicts(st: &dyn ControlStore) {
        for (dev, role) in [
            ("client-1", "client"),
            ("client-2", "client"),
            ("client-3", "client"),
            ("client-4", "client"),
            ("notifier-1", "notifier"),
            ("notifier-2", "notifier"),
        ] {
            st.approve_or_repair_device_record(
                PairedDeviceWrite {
                    device_id: dev.to_owned(),
                    role: role.to_owned(),
                    public_key_b64: format!("pk-{dev}"),
                    push_target_id: None,
                    updated_at_ms: 1000,
                },
                Box::new(move |g| Ok(format!("sig:{dev}:{role}:{g}"))),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        }

        let r1 = st
            .upsert_push_target_record(PushTargetRecord {
                client_device_id: "client-1".to_owned(),
                notifier_device_id: "notifier-1".to_owned(),
                push_target_id: "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                hpke_public_key_b64: "hpke-k1".to_owned(),
                auth_generation: 1,
                record_signature: "ptsig-1".to_owned(),
                updated_at_ms: 1100,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(r1.push_target_id, "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");

        let r1_new = st
            .upsert_push_target_record(PushTargetRecord {
                client_device_id: "client-1".to_owned(),
                notifier_device_id: "notifier-1".to_owned(),
                push_target_id: "pt_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
                hpke_public_key_b64: "hpke-k1b".to_owned(),
                auth_generation: 1,
                record_signature: "ptsig-1b".to_owned(),
                updated_at_ms: 1200,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(r1_new.push_target_id, "pt_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");

        assert!(matches!(
            st.upsert_push_target_record(PushTargetRecord {
                client_device_id: "client-2".to_owned(),
                notifier_device_id: "notifier-1".to_owned(),
                push_target_id: "pt_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
                hpke_public_key_b64: "hpke-k2".to_owned(),
                auth_generation: 1,
                record_signature: "ptsig-2-dup".to_owned(),
                updated_at_ms: 1210,
            }),
            Err(ControlStoreError::AlreadyExists(_))
        ));

        st.upsert_push_target_record(PushTargetRecord {
            client_device_id: "client-2".to_owned(),
            notifier_device_id: "notifier-1".to_owned(),
            push_target_id: "pt_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            hpke_public_key_b64: "hpke-k2".to_owned(),
            auth_generation: 1,
            record_signature: "ptsig-2".to_owned(),
            updated_at_ms: 1220,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn verify_cstr_009_rejections_and_secondary_bindings(st: &dyn ControlStore) {
        for (client_id, notifier_id, generation, expected_not_found) in [
            ("  ", "notifier-1", 1_u64, false),
            ("missing-client", "notifier-1", 1_u64, true),
            ("client-3", "client-1", 1_u64, false),
            ("client-3", "notifier-2", 99_u64, false),
        ] {
            let res = st.upsert_push_target_record(PushTargetRecord {
                client_device_id: client_id.to_owned(),
                notifier_device_id: notifier_id.to_owned(),
                push_target_id: "pt_cccc".to_owned(),
                hpke_public_key_b64: "hpke".to_owned(),
                auth_generation: generation,
                record_signature: "sig".to_owned(),
                updated_at_ms: 1230,
            });
            if expected_not_found {
                assert!(matches!(res, Err(ControlStoreError::NotFound(_))));
            } else {
                assert!(matches!(res, Err(ControlStoreError::InvalidInput(_))));
            }
        }

        for (client_id, notifier_id, pt_id, key_b64, sig, ts) in [
            (
                "client-3",
                "notifier-2",
                "pt_33333333333333333333333333333333",
                "hpke-k3",
                "ptsig-3",
                1240_i64,
            ),
            (
                "client-4",
                "notifier-1",
                "pt_44444444444444444444444444444444",
                "hpke-k4",
                "ptsig-4",
                1250_i64,
            ),
        ] {
            st.upsert_push_target_record(PushTargetRecord {
                client_device_id: client_id.to_owned(),
                notifier_device_id: notifier_id.to_owned(),
                push_target_id: pt_id.to_owned(),
                hpke_public_key_b64: key_b64.to_owned(),
                auth_generation: 1,
                record_signature: sig.to_owned(),
                updated_at_ms: ts,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(st.list_push_target_records().unwrap_or_default().len(), 4);
    }

    fn verify_cstr_009_cascade_and_rotate(st: &dyn ControlStore) {
        st.approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "client-2".to_owned(),
                role: "client".to_owned(),
                public_key_b64: "pk-client-2-new".to_owned(),
                push_target_id: None,
                updated_at_ms: 1300,
            },
            Box::new(|g| Ok(format!("sig:client-2:{g}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let remaining_after_client_repair: Vec<String> = st
            .list_push_target_records()
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.client_device_id)
            .collect();
        assert_eq!(
            remaining_after_client_repair,
            vec!["client-1", "client-3", "client-4"]
        );

        st.approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "client-4".to_owned(),
                role: "notifier".to_owned(),
                public_key_b64: "pk-client-4-as-notifier".to_owned(),
                push_target_id: None,
                updated_at_ms: 1310,
            },
            Box::new(|g| Ok(format!("sig:client-4:notifier:{g}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            !st.list_push_target_records()
                .unwrap_or_default()
                .iter()
                .any(|r| r.client_device_id == "client-4")
        );

        st.approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: "notifier-2".to_owned(),
                role: "client".to_owned(),
                public_key_b64: "pk-notifier-2-as-client".to_owned(),
                push_target_id: None,
                updated_at_ms: 1320,
            },
            Box::new(|g| Ok(format!("sig:notifier-2:client:{g}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let remaining_after_notifier_role_change: Vec<String> = st
            .list_push_target_records()
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.client_device_id)
            .collect();
        assert_eq!(remaining_after_notifier_role_change, vec!["client-1"]);

        st.revoke_paired_device_record(
            "notifier-1",
            1330,
            Box::new(|g| Ok(format!("rev:notifier-1:{g}"))),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(st.list_push_target_records().unwrap_or_default().is_empty());
    }

    fn verify_cstr_009_delete_and_rotate(st: &dyn ControlStore) {
        st.upsert_push_target_record(PushTargetRecord {
            client_device_id: "client-3".to_owned(),
            notifier_device_id: "client-4".to_owned(),
            push_target_id: "pt_55555555555555555555555555555555".to_owned(),
            hpke_public_key_b64: "hpke-k5".to_owned(),
            auth_generation: 1,
            record_signature: "ptsig-5".to_owned(),
            updated_at_ms: 1340,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            st.delete_push_target_for_client("   "),
            Err(ControlStoreError::InvalidInput(_))
        ));
        assert_eq!(
            st.delete_push_target_for_client("client-2")
                .unwrap_or_default(),
            None
        );
        assert_eq!(
            st.delete_push_target_for_client("client-3")
                .unwrap_or_default()
                .as_deref(),
            Some("pt_55555555555555555555555555555555")
        );

        st.upsert_push_target_record(PushTargetRecord {
            client_device_id: "client-3".to_owned(),
            notifier_device_id: "client-4".to_owned(),
            push_target_id: "pt_66666666666666666666666666666666".to_owned(),
            hpke_public_key_b64: "hpke-k6".to_owned(),
            auth_generation: 1,
            record_signature: "ptsig-6".to_owned(),
            updated_at_ms: 1350,
        })
        .unwrap_or_else(|e| panic!("{e}"));
        st.rotate_node_identity_and_clear_paired_devices("node-rot-9", "fp-rot-9", 1400)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            st.list_paired_device_records()
                .unwrap_or_default()
                .is_empty()
        );
        assert!(st.list_push_target_records().unwrap_or_default().is_empty());
    }

    fn verify_cstr_009_dual_track_contract(store: &dyn ControlStore) {
        let mem = auriga_control_plane::ports::control_store::InMemoryControlStore::new();
        for st in [&mem as &dyn ControlStore, store] {
            seed_cstr_009_devices_and_test_upsert_conflicts(st);
            verify_cstr_009_rejections_and_secondary_bindings(st);
            verify_cstr_009_cascade_and_rotate(st);
            verify_cstr_009_delete_and_rotate(st);
        }
    }

    fn verify_cstr_009_bad_v5_rollback(rollback_src: &Path) {
        let bad_migrations = [
            MigrationStep {
                target_version: 2,
                sql: "",
            },
            MigrationStep {
                target_version: 3,
                sql: "",
            },
            MigrationStep {
                target_version: 4,
                sql: "",
            },
            MigrationStep {
                target_version: 5,
                sql: "CREATE TABLE partial_v5(id INTEGER PRIMARY KEY); INVALID V5 SQL;",
            },
            MigrationStep {
                target_version: 6,
                sql: "",
            },
        ];
        assert!(matches!(
            SqliteControlStore::open_with_migrations(
                rollback_src,
                ControlStoreConfig::default(),
                CURRENT_CONTROL_SCHEMA_VERSION,
                &bad_migrations,
            ),
            Err(ControlStoreInitError::MigrationFailed { .. })
        ));
        let ro_rb = Connection::open_with_flags(rollback_src, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let rb_ver: u32 = ro_rb
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rb_ver, 4);
    }

    #[test]
    fn cstr_009_sqlite_v4_to_v5_migration_push_targets_and_cascade() {
        let dir = TempTestDir::new("cstr009");

        // 1. 构造 v4 数据库 -> 在线备份并升级 v5 -> 验证原有数据保留及 push_targets 表结构与索引
        let db_v4_path = dir.0.join("control_v4.db");
        seed_v4_control_db_for_cstr_009(&db_v4_path);
        let rollback_src = dir.0.join("control_v4_rollback_src.db");
        std::fs::copy(&db_v4_path, &rollback_src).unwrap_or_else(|e| panic!("{e}"));

        let store = SqliteControlStore::open(&db_v4_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            store.readiness(),
            Ok(StoreReadiness {
                schema_version: CURRENT_CONTROL_SCHEMA_VERSION
            })
        );

        let backups: Vec<PathBuf> = std::fs::read_dir(dir.0.join("backups"))
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        assert!(!backups.is_empty());
        let backup_conn =
            Connection::open_with_flags(&backups[0], OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap_or_else(|e| panic!("{e}"));
        let backup_ver: u32 = backup_conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(backup_ver, 4);
        drop(backup_conn);

        assert_eq!(
            store.list_paired_device_records().unwrap_or_default().len(),
            2
        );
        verify_cstr_009_dual_track_contract(&store);
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));

        // 验证 push_targets 表与索引 idx_push_targets_notifier 物理存在
        let ro = Connection::open_with_flags(&db_v4_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let idx_count: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_push_targets_notifier'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(idx_count, 1);
        drop(ro);

        // 2. 注入带 DDL 副作用的失败 v5 迁移脚本验证原子回滚保 v4
        verify_cstr_009_bad_v5_rollback(&rollback_src);

        // 3. v99 高版本库字节级零改写拒启
        let future_db = dir.0.join("future_v99.db");
        seed_v4_control_db_for_cstr_009(&future_db);
        {
            let c = Connection::open(&future_db).unwrap_or_else(|e| panic!("{e}"));
            c.execute_batch("PRAGMA user_version = 99;")
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let before = std::fs::read(&future_db).unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            SqliteControlStore::open(&future_db, ControlStoreConfig::default()),
            Err(ControlStoreInitError::IncompatibleNewerSchema { .. })
        ));
        let after = std::fs::read(&future_db).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(before, after);

        // 4. 空目录全新初始化直接升至 v5 且不产生多余初始备份
        let fresh_dir = dir.0.join("fresh");
        std::fs::create_dir_all(&fresh_dir).unwrap_or_else(|e| panic!("{e}"));
        let fresh_db = fresh_dir.join("control.db");
        let fresh_store = SqliteControlStore::open(&fresh_db, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            fresh_store.readiness(),
            Ok(StoreReadiness {
                schema_version: CURRENT_CONTROL_SCHEMA_VERSION
            })
        );
        assert!(!fresh_dir.join("backups").exists());
        fresh_store.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    fn seed_v5_control_db_for_cstr_010(db_path: &Path) {
        let conn = Connection::open(db_path).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "CREATE TABLE workspaces (
               workspace_id   TEXT PRIMARY KEY,
               canonical_path TEXT NOT NULL UNIQUE,
               display_name   TEXT NOT NULL,
               created_at_ms  INTEGER NOT NULL
             );
             CREATE TABLE sessions (
               session_id        TEXT PRIMARY KEY,
               workspace_id      TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
               harness_id        TEXT NOT NULL,
               native_session_id TEXT,
               title             TEXT,
               archived          INTEGER NOT NULL DEFAULT 0,
               created_at_ms     INTEGER NOT NULL,
               updated_at_ms     INTEGER NOT NULL
             );
             CREATE INDEX idx_sessions_workspace
               ON sessions (workspace_id, updated_at_ms DESC);
             CREATE UNIQUE INDEX idx_sessions_ws_harness_native
               ON sessions (workspace_id, harness_id, native_session_id)
               WHERE native_session_id IS NOT NULL;
             CREATE TABLE command_idempotency (
               client_id     TEXT NOT NULL,
               request_id    TEXT NOT NULL,
               fingerprint   TEXT NOT NULL,
               outcome_json  TEXT NOT NULL,
               created_at_ms INTEGER NOT NULL,
               PRIMARY KEY (client_id, request_id)
             );
             CREATE TABLE approval_audit (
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
             CREATE TABLE node_identity (
               singleton            INTEGER PRIMARY KEY CHECK (singleton = 1),
               node_id              TEXT NOT NULL,
               identity_fingerprint TEXT NOT NULL,
               created_at_ms        INTEGER NOT NULL,
               rotated_at_ms        INTEGER
             );
             CREATE TABLE paired_devices (
               device_id        TEXT PRIMARY KEY,
               role             TEXT NOT NULL,
               public_key_b64   TEXT NOT NULL,
               auth_generation  INTEGER NOT NULL,
               revoked          INTEGER NOT NULL DEFAULT 0,
               push_target_id   TEXT,
               record_signature TEXT,
               updated_at_ms    INTEGER NOT NULL
             );
             CREATE TABLE push_targets (
               client_device_id    TEXT PRIMARY KEY,
               notifier_device_id  TEXT NOT NULL,
               push_target_id      TEXT NOT NULL UNIQUE,
               hpke_public_key_b64 TEXT NOT NULL,
               auth_generation     INTEGER NOT NULL,
               record_signature    TEXT NOT NULL,
               updated_at_ms       INTEGER NOT NULL
             );
             INSERT INTO workspaces VALUES ('ws-legacy-v5', 'D:/ws/v5', 'WS V5', 100);
             INSERT INTO sessions VALUES ('sess-v5-legacy', 'ws-legacy-v5', 'codex', 'nat-v5-1', 'Legacy V5', 0, 100, 150);
             PRAGMA user_version = 5;",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn sha256_file_bytes(path: &Path) -> [u8; 32] {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{e}"));
        let digest = Sha256::digest(&bytes);
        digest.into()
    }

    fn verify_cstr_010_dual_track_and_reopen(db_path: &Path) {
        use auriga_control_plane::ports::control_store::InMemoryControlStore;

        let mem = InMemoryControlStore::new();
        let store = SqliteControlStore::open(db_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));

        let ws = WorkspaceRecord {
            workspace_id: "ws-wt-b04".to_owned(),
            canonical_path: "D:/repo/.auriga-worktrees/repo1/br1".to_owned(),
            display_name: "WT".to_owned(),
            created_at_ms: 500,
        };
        mem.register_workspace(ws.clone())
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .register_workspace(ws)
            .unwrap_or_else(|e| panic!("{e}"));

        let rec = SessionRecord {
            session_id: "sess-wt-b04".to_owned(),
            workspace_id: "ws-wt-b04".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: Some("nat-wt-b04".to_owned()),
            title: Some("WT Session".to_owned()),
            archived: false,
            created_at_ms: 510,
            updated_at_ms: 510,
            git_branch: Some("feat/b04-wt".to_owned()),
            is_worktree: true,
            worktree_path: Some(".auriga-worktrees/repo1/br1".to_owned()),
            worktree_cleaned: false,
        };
        assert_eq!(mem.create_session(rec.clone()), store.create_session(rec));
        assert_eq!(
            mem.get_session("sess-wt-b04"),
            store.get_session("sess-wt-b04")
        );
        assert_eq!(
            mem.find_session_by_native_id("ws-wt-b04", "codex", "nat-wt-b04"),
            store.find_session_by_native_id("ws-wt-b04", "codex", "nat-wt-b04")
        );

        let mem_cleaned = mem
            .mark_session_worktree_cleaned("sess-wt-b04", true, 620)
            .unwrap_or_else(|e| panic!("{e}"));
        let db_cleaned = store
            .mark_session_worktree_cleaned("sess-wt-b04", true, 620)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(mem_cleaned, db_cleaned);
        assert!(db_cleaned.worktree_cleaned);
        assert_eq!(db_cleaned.git_branch.as_deref(), Some("feat/b04-wt"));
        assert!(db_cleaned.is_worktree);
        assert_eq!(
            db_cleaned.worktree_path.as_deref(),
            Some(".auriga-worktrees/repo1/br1")
        );

        assert!(matches!(
            mem.mark_session_worktree_cleaned("missing-sess", true, 700),
            Err(ControlStoreError::NotFound(_))
        ));
        assert!(matches!(
            store.mark_session_worktree_cleaned("missing-sess", true, 700),
            Err(ControlStoreError::NotFound(_))
        ));
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));

        // 重启后全部 Worktree 元数据精确保真。
        let reopened = SqliteControlStore::open(db_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let listed = reopened
            .list_sessions(true)
            .unwrap_or_else(|e| panic!("{e}"));
        let persisted = listed
            .iter()
            .find(|s| s.session_id == "sess-wt-b04")
            .expect("persisted worktree session");
        assert_eq!(persisted, &db_cleaned);
        reopened.shutdown().unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn cstr_010_sqlite_v5_to_v6_migration_worktree_fields_and_roundtrip() {
        let dir = TempTestDir::new("cstr010");
        let db_v5_path = dir.0.join("control_v5.db");
        seed_v5_control_db_for_cstr_010(&db_v5_path);
        let rollback_src = dir.0.join("control_v5_rollback.db");
        std::fs::copy(&db_v5_path, &rollback_src).unwrap_or_else(|e| panic!("{e}"));

        // 1. v5 -> v6 自动在线备份并迁移，历史会话保留且 Worktree 4 列回填默认值。
        let store = SqliteControlStore::open(&db_v5_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 6 }));

        let backups: Vec<PathBuf> = std::fs::read_dir(dir.0.join("backups"))
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        assert!(!backups.is_empty());
        let backup_conn =
            Connection::open_with_flags(&backups[0], OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap_or_else(|e| panic!("{e}"));
        let backup_ver: u32 = backup_conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(backup_ver, 5);
        drop(backup_conn);

        let legacy = store
            .get_session("sess-v5-legacy")
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("legacy v5 session kept");
        assert_eq!(legacy.git_branch, None);
        assert!(!legacy.is_worktree);
        assert_eq!(legacy.worktree_path, None);
        assert!(!legacy.worktree_cleaned);
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));

        // 2. 注入部分失败的 v6 迁移脚本，验证事务回滚保持 user_version == 5 且无半残列。
        let bad_v6_migrations = [
            MigrationStep {
                target_version: 2,
                sql: "",
            },
            MigrationStep {
                target_version: 3,
                sql: "",
            },
            MigrationStep {
                target_version: 4,
                sql: "",
            },
            MigrationStep {
                target_version: 5,
                sql: "",
            },
            MigrationStep {
                target_version: 6,
                sql: "ALTER TABLE sessions ADD COLUMN git_branch TEXT; INVALID V6 SQL;",
            },
        ];
        assert!(matches!(
            SqliteControlStore::open_with_migrations(
                &rollback_src,
                ControlStoreConfig::default(),
                6,
                &bad_v6_migrations,
            ),
            Err(ControlStoreInitError::MigrationFailed { .. })
        ));
        let ro_rb = Connection::open_with_flags(&rollback_src, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let rb_ver: u32 = ro_rb
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rb_ver, 5);
        let has_git_branch: i64 = ro_rb
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name = 'git_branch'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(has_git_branch, 0);
        drop(ro_rb);

        // 3. 高版本 (v7 与 v99) 拒启前后 SHA-256 零字节改写。
        for future_ver in [7_u32, 99_u32] {
            let future_db = dir.0.join(format!("future_v{future_ver}.db"));
            seed_v5_control_db_for_cstr_010(&future_db);
            {
                let c = Connection::open(&future_db).unwrap_or_else(|e| panic!("{e}"));
                c.execute_batch(&format!("PRAGMA user_version = {future_ver};"))
                    .unwrap_or_else(|e| panic!("{e}"));
            }
            let sha_before = sha256_file_bytes(&future_db);
            assert!(matches!(
                SqliteControlStore::open(&future_db, ControlStoreConfig::default()),
                Err(ControlStoreInitError::IncompatibleNewerSchema {
                    found,
                    supported: 6
                }) if found == future_ver
            ));
            let sha_after = sha256_file_bytes(&future_db);
            assert_eq!(sha_before, sha_after);
        }

        // 4. 双轨行为一致与跨重启持久化保真。
        verify_cstr_010_dual_track_and_reopen(&db_v5_path);
    }
}
