//! 宿主物理独占控制面数据库（`control.db`）实现。
//!
//! 关键约束：
//! - 打开已有非空数据库前，先以只读短连接设置 `busy_timeout = 0` 检查 `PRAGMA user_version`，高版本立即拒启且零字节触碰；
//! - 专用单写线程 `auriga-control-writer` 持有读写连接，先后设置 `busy_timeout = 0`、`locking_mode = EXCLUSIVE`、
//!   `journal_mode = WAL`、`synchronous = FULL`、`foreign_keys = ON`，并立即执行 `BEGIN EXCLUSIVE; COMMIT;` 激活持久化文件独占锁；
//! - 仅支持只前进版本迁移，迁移前通过 `rusqlite::backup::Backup` 执行在线备份并按上限轮转保留，迁移失败在单事务内原子回滚。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use auriga_contract::ContractErrorCategory;
use auriga_control_plane::ports::control_store::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
    ControlStoreError, PersistentIdempotencyEntry, PersistentIdempotencyLookup, SessionRecord,
    StoreReadiness, WorkspaceRecord, validate_approval_audit_ids, validate_approval_audit_record,
    validate_persistent_idempotency_entry, validate_session_record, validate_workspace_record,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, backup::Backup, params};

/// 当前程序支持的 `control.db` 结构版本号。
pub const CURRENT_CONTROL_SCHEMA_VERSION: u32 = 3;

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

/// 默认内置只前进迁移脚本表（`v1 -> v2 -> v3`）。
pub const DEFAULT_MIGRATIONS: &[MigrationStep<'static>] = &[
    MigrationStep {
        target_version: 2,
        sql: MIGRATION_V1_TO_V2_SQL,
    },
    MigrationStep {
        target_version: 3,
        sql: MIGRATION_V2_TO_V3_SQL,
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
}

impl SqliteControlStore {
    /// 以默认支持版本（`v3`）及内置 [`DEFAULT_MIGRATIONS`] 打开、迁移或初始化 `control.db` 并获取运行期独占锁。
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
                );
            })
            .map_err(ControlStoreInitError::Io)?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                db_path,
                tx: Mutex::new(Some(tx)),
                writer_handle: Mutex::new(Some(handle)),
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
        init_v3_schema(&mut conn)?;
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

fn init_v3_schema(conn: &mut Connection) -> Result<(), ControlStoreInitError> {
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
           updated_at_ms     INTEGER NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_sessions_workspace
           ON sessions (workspace_id, updated_at_ms DESC);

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

         PRAGMA user_version = 3;",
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
        _ => {}
    }
    false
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
           title, archived, created_at_ms, updated_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            record.session_id,
            record.workspace_id,
            record.harness_id,
            record.native_session_id,
            record.title,
            i64::from(u8::from(record.archived)),
            record.created_at_ms,
            record.updated_at_ms,
        ],
    )
    .map_err(|e| map_unavailable(&e))?;
    tx.commit().map_err(|e| map_unavailable(&e))?;
    Ok(record.clone())
}

fn exec_get_session(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<SessionRecord>, ControlStoreError> {
    conn.query_row(
        "SELECT session_id, workspace_id, harness_id, native_session_id,
                title, archived, created_at_ms, updated_at_ms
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
                    title, archived, created_at_ms, updated_at_ms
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
        .map_err(|e| map_unavailable(&e))?;
    if affected == 0 {
        return Err(ControlStoreError::NotFound(format!(
            "session_id={session_id} 不存在"
        )));
    }
    let updated = tx
        .query_row(
            "SELECT session_id, workspace_id, harness_id, native_session_id,
                    title, archived, created_at_ms, updated_at_ms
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
    Ok(SessionRecord {
        session_id: row.get(0)?,
        workspace_id: row.get(1)?,
        harness_id: row.get(2)?,
        native_session_id: row.get(3)?,
        title: row.get(4)?,
        archived: archived_int != 0,
        created_at_ms: row.get(6)?,
        updated_at_ms: row.get(7)?,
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

fn map_unavailable(err: &rusqlite::Error) -> ControlStoreError {
    ControlStoreError::Unavailable(err.to_string())
}
