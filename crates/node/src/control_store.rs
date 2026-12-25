//! 控制面端口与独立控制库之间的无损转换。所有事务均由库内写线程执行。
use crate::ports::control_store as port;
use crate::ports::control_store::{
    ApprovalAuditRecord, ControlBackupMetadata, ControlStore, ControlStoreError,
    NodeIdentityRecord, PairedDeviceRecord, PairedDeviceWrite, PersistentIdempotencyEntry,
    PersistentIdempotencyLookup, PushTargetRecord, SessionRecord, StoreReadiness,
    TrustRecordSignFn, WorkspaceRecord,
};
use auriga_control_store as db;
#[path = "receipt.rs"]
mod receipt;
#[cfg(test)]
#[path = "tests/receipts/mod.rs"]
mod receipt_tests;
use auriga_protocol::ContractErrorCategory;
#[cfg(feature = "test-support")]
pub use db::{CURRENT_CONTROL_SCHEMA_VERSION, DEFAULT_MIGRATIONS, MigrationStep};
pub use db::{ControlStoreConfig, ControlStoreInitError};
use std::path::Path;

/// 在宿主装配中实现控制面存储端口。
#[derive(Debug)]
pub struct SqliteControlStore(pub(crate) db::SqliteControlStore);

impl SqliteControlStore {
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn deletion_pending(&self, root: &str) -> Option<bool> {
        self.0.transcript_points().ok().map(|points| {
            points
                .iter()
                .any(|p| p.root == root && p.pending.as_deref() == Some("delete"))
        })
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn recovery_pending(&self, root: &str) -> bool {
        self.0.transcript_points().is_ok_and(|v| {
            v.iter().any(|p| {
                p.root == root && p.pending.as_deref() == Some("active") && p.receipt.is_none()
            })
        })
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
        db::SqliteControlStore::open(db_path, config).map(Self)
    }
    /// 使用受控迁移步骤表打开并按需在线备份后升级 `control.db`。
    ///
    /// # Errors
    ///
    /// - 已有库版本高于 `supported_version` 时立即只读拒启并返回 [`ControlStoreInitError::IncompatibleNewerSchema`]（零字节修改）；
    /// - 在线备份失败或迁移事务中途报错时回滚并返回对应 [`ControlStoreInitError`]。
    #[cfg(feature = "test-support")]
    pub fn open_with_migrations(
        db_path: impl AsRef<Path>,
        config: ControlStoreConfig,
        supported_version: u32,
        migrations: &[MigrationStep<'_>],
    ) -> Result<Self, ControlStoreInitError> {
        db::SqliteControlStore::open_with_migrations(db_path, config, supported_version, migrations)
            .map(Self)
    }
    /// 返回绑定的 `control.db` 文件路径。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn db_path(&self) -> &Path {
        self.0.db_path()
    }

    /// 排空在途持久化请求、关闭数据库连接并等待专用写线程彻底退出释放独占锁。
    ///
    /// # Errors
    ///
    /// 写线程停止通信异常时返回 [`ControlStoreError::Unavailable`]。
    pub fn shutdown(&self) -> Result<(), ControlStoreError> {
        self.0.shutdown().map_err(port_control_store_error)
    }
}
impl ControlStore for SqliteControlStore {
    fn session_catalog_revision(&self) -> Option<u64> {
        self.0.session_catalog_revision()
    }
    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
        self.0.readiness().map(port_store_readiness)
    }
    fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError> {
        self.0
            .register_workspace(db_workspace_record(record))
            .map(port_workspace_record)
            .map_err(port_control_store_error)
    }
    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
        self.0
            .get_workspace(workspace_id)
            .map(|row| row.map(port_workspace_record))
            .map_err(port_control_store_error)
    }
    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        self.0
            .list_workspaces()
            .map(|rows| rows.into_iter().map(port_workspace_record).collect())
            .map_err(port_control_store_error)
    }
    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError> {
        self.0
            .create_session(db_session_record(record))
            .map(port_session_record)
            .map_err(port_control_store_error)
    }
    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError> {
        self.0
            .get_session(session_id)
            .map(|row| row.map(port_session_record))
            .map_err(port_control_store_error)
    }
    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        self.0
            .list_sessions(include_archived)
            .map(|rows| rows.into_iter().map(port_session_record).collect())
            .map_err(port_control_store_error)
    }
    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.0
            .update_session_title(session_id, title, updated_at_ms)
            .map(port_session_record)
            .map_err(port_control_store_error)
    }
    fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.0
            .bind_native_session_id(session_id, native_session_id, updated_at_ms)
            .map(port_session_record)
            .map_err(port_control_store_error)
    }
    fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        self.0
            .has_persistent_key(client, request, now, window)
            .map_err(port_control_store_error)
    }
    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
        self.0
            .check_persistent_idempotency(client_id, request_id, fingerprint, now_ms, window_ms)
            .map(port_persistent_idempotency_lookup)
            .map_err(port_control_store_error)
    }
    fn record_persistent_idempotency(
        &self,
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError> {
        self.0
            .record_persistent_idempotency(
                db_persistent_idempotency_entry(entry),
                max_per_client,
                prune_before_ms,
            )
            .map_err(port_control_store_error)
    }
    fn record_approval_audit(&self, record: ApprovalAuditRecord) -> Result<(), ControlStoreError> {
        self.0
            .record_approval_audit(db_approval_audit_record(record))
            .map_err(port_control_store_error)
    }
    fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError> {
        self.0
            .finalize_approval_audit(session_id, approval_id, committed)
            .map_err(port_control_store_error)
    }
    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
        self.0
            .list_approval_audits(session_id)
            .map(|rows| rows.into_iter().map(port_approval_audit_record).collect())
            .map_err(port_control_store_error)
    }
    fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.0
            .set_session_archived(session_id, archived, updated_at_ms)
            .map(port_session_record)
            .map_err(port_control_store_error)
    }
    fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.0
            .mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)
            .map(port_session_record)
            .map_err(port_control_store_error)
    }
    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        self.0
            .delete_session_hard(session_id)
            .map_err(port_control_store_error)
    }
    fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError> {
        self.0
            .find_session_by_native_id(workspace_id, harness_id, native_session_id)
            .map(|row| row.map(port_session_record))
            .map_err(port_control_store_error)
    }
    fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        self.0
            .get_or_init_node_identity(default_node_id, default_fingerprint, now_ms)
            .map(port_node_identity_record)
            .map_err(port_control_store_error)
    }
    fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        self.0
            .rotate_node_identity_and_clear_paired_devices(new_node_id, new_fingerprint, now_ms)
            .map(port_node_identity_record)
            .map_err(port_control_store_error)
    }
    fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError> {
        self.0
            .upsert_paired_device_record(db_paired_device_record(record))
            .map_err(port_control_store_error)
    }
    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        self.0
            .list_paired_device_records()
            .map(|rows| rows.into_iter().map(port_paired_device_record).collect())
            .map_err(port_control_store_error)
    }
    fn approve_or_repair_device_record(
        &self,
        write: PairedDeviceWrite,
        sign_fn: TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError> {
        self.0
            .approve_or_repair_device_record(
                db_paired_device_write(write),
                Box::new(move |generation| sign_fn(generation).map_err(db_control_store_error)),
            )
            .map(port_paired_device_record)
            .map_err(port_control_store_error)
    }
    fn revoke_paired_device_record(
        &self,
        device_id: &str,
        now_ms: i64,
        sign_fn: TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
        self.0
            .revoke_paired_device_record(
                device_id,
                now_ms,
                Box::new(move |generation| sign_fn(generation).map_err(db_control_store_error)),
            )
            .map(|row| row.map(port_paired_device_record))
            .map_err(port_control_store_error)
    }
    fn backup_online_to_path(
        &self,
        dest_sqlite_path: &Path,
    ) -> Result<ControlBackupMetadata, ControlStoreError> {
        self.0
            .backup_online_to_path(dest_sqlite_path)
            .map(port_control_backup_metadata)
            .map_err(port_control_store_error)
    }
    fn upsert_push_target_record(
        &self,
        record: PushTargetRecord,
    ) -> Result<PushTargetRecord, ControlStoreError> {
        self.0
            .upsert_push_target_record(db_push_target_record(record))
            .map(port_push_target_record)
            .map_err(port_control_store_error)
    }
    fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError> {
        self.0
            .delete_push_target_for_client(client_device_id)
            .map_err(port_control_store_error)
    }
    fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
        self.0
            .list_push_target_records()
            .map(|rows| rows.into_iter().map(port_push_target_record).collect())
            .map_err(port_control_store_error)
    }
}
fn port_store_readiness(value: db::StoreReadiness) -> port::StoreReadiness {
    let db::StoreReadiness { schema_version } = value;
    port::StoreReadiness { schema_version }
}

// 仅用于同名、同义字段。双向穷尽解构使任一侧新增字段时都必须复核映射。
macro_rules! map_record {
    ($record:ident, $to_db:ident, $to_port:ident, { $($field:ident),+ $(,)? }) => {
        fn $to_db(value: port::$record) -> db::$record {
            let port::$record { $($field),+ } = value;
            db::$record { $($field),+ }
        }

        fn $to_port(value: db::$record) -> port::$record {
            let db::$record { $($field),+ } = value;
            port::$record { $($field),+ }
        }
    };
}

map_record!(WorkspaceRecord, db_workspace_record, port_workspace_record, {
    workspace_id, canonical_path, display_name, created_at_ms,
});

map_record!(SessionRecord, db_session_record, port_session_record, {
    session_id, workspace_id, harness_id, native_session_id, title, archived,
    git_branch, is_worktree, worktree_path, worktree_cleaned, created_at_ms, updated_at_ms,
});

fn port_control_store_error(value: db::ControlStoreError) -> port::ControlStoreError {
    match value {
        db::ControlStoreError::AlreadyExists(text) => port::ControlStoreError::AlreadyExists(text),
        db::ControlStoreError::NotFound(text) => port::ControlStoreError::NotFound(text),
        db::ControlStoreError::InvalidInput(text) => port::ControlStoreError::InvalidInput(text),
        db::ControlStoreError::Unavailable(text) => port::ControlStoreError::Unavailable(text),
    }
}

fn port_persistent_idempotency_lookup(
    value: db::PersistentIdempotencyLookup,
) -> port::PersistentIdempotencyLookup {
    match value {
        db::PersistentIdempotencyLookup::Fresh => port::PersistentIdempotencyLookup::Fresh,
        db::PersistentIdempotencyLookup::Replay(text) => {
            port::PersistentIdempotencyLookup::Replay(receipt::from_db(text))
        }
        db::PersistentIdempotencyLookup::Conflict => port::PersistentIdempotencyLookup::Conflict,
    }
}

pub(super) fn db_persistent_idempotency_entry(
    value: port::PersistentIdempotencyEntry,
) -> db::PersistentIdempotencyEntry {
    let port::PersistentIdempotencyEntry {
        client_id,
        request_id,
        fingerprint,
        receipt,
        created_at_ms,
    } = value;
    db::PersistentIdempotencyEntry {
        client_id,
        request_id,
        fingerprint,
        receipt: receipt::to_db(receipt),
        created_at_ms,
    }
}

fn db_approval_audit_decision(value: port::ApprovalAuditDecision) -> db::ApprovalAuditDecision {
    match value {
        port::ApprovalAuditDecision::Prepared => db::ApprovalAuditDecision::Prepared,
        port::ApprovalAuditDecision::Selected => db::ApprovalAuditDecision::Selected,
        port::ApprovalAuditDecision::Cancelled => db::ApprovalAuditDecision::Cancelled,
    }
}

fn db_approval_source_channel(value: port::ApprovalSourceChannel) -> db::ApprovalSourceChannel {
    match value {
        port::ApprovalSourceChannel::InProcess => db::ApprovalSourceChannel::InProcess,
        port::ApprovalSourceChannel::LocalOwnerIpc => db::ApprovalSourceChannel::LocalOwnerIpc,
        port::ApprovalSourceChannel::RemoteWss => db::ApprovalSourceChannel::RemoteWss,
    }
}

fn db_approval_audit_record(value: port::ApprovalAuditRecord) -> db::ApprovalAuditRecord {
    let port::ApprovalAuditRecord {
        session_id,
        subagent_session_id,
        approval_id,
        decision,
        selected_option_id,
        source_channel,
        source_actor,
        decided_at_ms,
    } = value;
    db::ApprovalAuditRecord {
        session_id,
        subagent_session_id,
        approval_id,
        decision: db_approval_audit_decision(decision),
        selected_option_id,
        source_channel: db_approval_source_channel(source_channel),
        source_actor,
        decided_at_ms,
    }
}

#[cfg_attr(
    not(any(test, feature = "test-support")),
    allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
)]
fn port_approval_audit_decision(value: db::ApprovalAuditDecision) -> port::ApprovalAuditDecision {
    match value {
        db::ApprovalAuditDecision::Prepared => port::ApprovalAuditDecision::Prepared,
        db::ApprovalAuditDecision::Selected => port::ApprovalAuditDecision::Selected,
        db::ApprovalAuditDecision::Cancelled => port::ApprovalAuditDecision::Cancelled,
    }
}

#[cfg_attr(
    not(any(test, feature = "test-support")),
    allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
)]
fn port_approval_source_channel(value: db::ApprovalSourceChannel) -> port::ApprovalSourceChannel {
    match value {
        db::ApprovalSourceChannel::InProcess => port::ApprovalSourceChannel::InProcess,
        db::ApprovalSourceChannel::LocalOwnerIpc => port::ApprovalSourceChannel::LocalOwnerIpc,
        db::ApprovalSourceChannel::RemoteWss => port::ApprovalSourceChannel::RemoteWss,
    }
}

#[cfg_attr(
    not(any(test, feature = "test-support")),
    allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
)]
fn port_approval_audit_record(value: db::ApprovalAuditRecord) -> port::ApprovalAuditRecord {
    let db::ApprovalAuditRecord {
        session_id,
        subagent_session_id,
        approval_id,
        decision,
        selected_option_id,
        source_channel,
        source_actor,
        decided_at_ms,
    } = value;
    port::ApprovalAuditRecord {
        session_id,
        subagent_session_id,
        approval_id,
        decision: port_approval_audit_decision(decision),
        selected_option_id,
        source_channel: port_approval_source_channel(source_channel),
        source_actor,
        decided_at_ms,
    }
}

fn port_node_identity_record(value: db::NodeIdentityRecord) -> port::NodeIdentityRecord {
    let db::NodeIdentityRecord {
        node_id,
        identity_fingerprint,
        created_at_ms,
        rotated_at_ms,
    } = value;
    port::NodeIdentityRecord {
        node_id,
        identity_fingerprint,
        created_at_ms,
        rotated_at_ms,
    }
}

#[cfg_attr(
    not(any(test, feature = "test-support")),
    allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
)]
fn db_paired_device_record(value: port::PairedDeviceRecord) -> db::PairedDeviceRecord {
    let port::PairedDeviceRecord {
        device_id,
        role,
        public_key_b64,
        auth_generation,
        revoked,
        push_target_id,
        record_signature,
        updated_at_ms,
    } = value;
    db::PairedDeviceRecord {
        device_id,
        role,
        public_key_b64,
        auth_generation,
        revoked,
        push_target_id,
        record_signature,
        updated_at_ms,
    }
}

fn port_paired_device_record(value: db::PairedDeviceRecord) -> port::PairedDeviceRecord {
    let db::PairedDeviceRecord {
        device_id,
        role,
        public_key_b64,
        auth_generation,
        revoked,
        push_target_id,
        record_signature,
        updated_at_ms,
    } = value;
    port::PairedDeviceRecord {
        device_id,
        role,
        public_key_b64,
        auth_generation,
        revoked,
        push_target_id,
        record_signature,
        updated_at_ms,
    }
}

fn db_paired_device_write(value: port::PairedDeviceWrite) -> db::PairedDeviceWrite {
    let port::PairedDeviceWrite {
        device_id,
        role,
        public_key_b64,
        push_target_id,
        updated_at_ms,
    } = value;
    db::PairedDeviceWrite {
        device_id,
        role,
        public_key_b64,
        push_target_id,
        updated_at_ms,
    }
}

fn db_control_store_error(value: port::ControlStoreError) -> db::ControlStoreError {
    match value {
        port::ControlStoreError::AlreadyExists(text) => db::ControlStoreError::AlreadyExists(text),
        port::ControlStoreError::NotFound(text) => db::ControlStoreError::NotFound(text),
        port::ControlStoreError::InvalidInput(text) => db::ControlStoreError::InvalidInput(text),
        port::ControlStoreError::Unavailable(text) => db::ControlStoreError::Unavailable(text),
    }
}

fn port_control_backup_metadata(value: db::ControlBackupMetadata) -> port::ControlBackupMetadata {
    let db::ControlBackupMetadata {
        node_id,
        identity_fingerprint,
        control_schema_version,
        control_db_sha256,
        byte_len,
    } = value;
    port::ControlBackupMetadata {
        node_id,
        identity_fingerprint,
        control_schema_version,
        control_db_sha256,
        byte_len,
    }
}

fn db_push_target_record(value: port::PushTargetRecord) -> db::PushTargetRecord {
    let port::PushTargetRecord {
        client_device_id,
        notifier_device_id,
        push_target_id,
        hpke_public_key_b64,
        auth_generation,
        record_signature,
        updated_at_ms,
    } = value;
    db::PushTargetRecord {
        client_device_id,
        notifier_device_id,
        push_target_id,
        hpke_public_key_b64,
        auth_generation,
        record_signature,
        updated_at_ms,
    }
}

fn port_push_target_record(value: db::PushTargetRecord) -> port::PushTargetRecord {
    let db::PushTargetRecord {
        client_device_id,
        notifier_device_id,
        push_target_id,
        hpke_public_key_b64,
        auth_generation,
        record_signature,
        updated_at_ms,
    } = value;
    port::PushTargetRecord {
        client_device_id,
        notifier_device_id,
        push_target_id,
        hpke_public_key_b64,
        auth_generation,
        record_signature,
        updated_at_ms,
    }
}

#[cfg(test)]
pub(crate) use tests::TempTestDir;

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{Connection, OpenFlags};
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn nsa_002_record_fields_are_preserved_in_each_direction() {
        let workspace = port::WorkspaceRecord {
            workspace_id: "w".into(),
            canonical_path: "path".into(),
            display_name: "name".into(),
            created_at_ms: 17,
        };
        let stored = db::WorkspaceRecord {
            workspace_id: "w".into(),
            canonical_path: "path".into(),
            display_name: "name".into(),
            created_at_ms: 17,
        };
        assert_eq!(db_workspace_record(workspace.clone()), stored);
        assert_eq!(port_workspace_record(stored), workspace);
        for flags in [
            (true, false, false),
            (false, true, false),
            (false, true, true),
        ] {
            let opt = |v: &str| flags.1.then(|| v.to_owned());
            let session = port::SessionRecord {
                session_id: "s".into(),
                workspace_id: "w".into(),
                harness_id: "driver".into(),
                native_session_id: opt("native"),
                title: opt("title"),
                archived: flags.0,
                git_branch: opt("branch"),
                is_worktree: flags.1,
                worktree_path: opt("tree"),
                worktree_cleaned: flags.2,
                created_at_ms: 11,
                updated_at_ms: 23,
            };
            let stored = db::SessionRecord {
                session_id: "s".into(),
                workspace_id: "w".into(),
                harness_id: "driver".into(),
                native_session_id: opt("native"),
                title: opt("title"),
                archived: flags.0,
                git_branch: opt("branch"),
                is_worktree: flags.1,
                worktree_path: opt("tree"),
                worktree_cleaned: flags.2,
                created_at_ms: 11,
                updated_at_ms: 23,
            };
            assert_eq!(db_session_record(session.clone()), stored);
            assert_eq!(port_session_record(stored), session);
        }
    }

    #[test]
    fn nsa_003_store_errors_keep_their_category() {
        use ContractErrorCategory::{InternalUnavailable, InvalidRequest};
        use db::ControlStoreError as D;
        use port::ControlStoreError as P;
        for (source, stored, category) in [
            (
                P::AlreadyExists("fixture".into()),
                D::AlreadyExists("fixture".into()),
                InvalidRequest,
            ),
            (
                P::NotFound("fixture".into()),
                D::NotFound("fixture".into()),
                InvalidRequest,
            ),
            (
                P::InvalidInput("fixture".into()),
                D::InvalidInput("fixture".into()),
                InvalidRequest,
            ),
            (
                P::Unavailable("fixture".into()),
                D::Unavailable("fixture".into()),
                InternalUnavailable,
            ),
        ] {
            assert_eq!(db_control_store_error(source.clone()), stored);
            let restored = port_control_store_error(stored);
            assert_eq!(restored, source);
            assert_eq!(ContractErrorCategory::from(&restored), category);
        }
    }

    pub(crate) struct TempTestDir(pub(crate) PathBuf);

    impl TempTestDir {
        pub(crate) fn new(prefix: &str) -> Self {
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
        use crate::ports::control_store::InMemoryControlStore;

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
            store.check_persistent_idempotency(
                "local:owner",
                "req-legacy",
                "fp-legacy",
                130,
                60_000
            ),
            Ok(PersistentIdempotencyLookup::Replay(
                port::Receipt::SessionCancel(_)
            ))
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
                 INSERT INTO command_idempotency VALUES ('local:owner', 'req-legacy', 'fp-legacy', '{\"status\":\"ok\",\"response\":{\"action\":\"session_cancel\",\"data\":{\"accepted\":true}}}', 110);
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
             INSERT INTO command_idempotency VALUES ('cli-v4', 'req-v4', 'fp-v4', '{\"status\":\"ok\",\"response\":{\"action\":\"session_cancel\",\"data\":{\"accepted\":true}}}', 100);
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
        let mem = crate::ports::control_store::InMemoryControlStore::new();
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
        use crate::ports::control_store::InMemoryControlStore;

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
        assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 9 }));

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
                CURRENT_CONTROL_SCHEMA_VERSION,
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

        // 3. 高版本 (下一版与 v99) 拒启前后 SHA-256 零字节改写。
        for future_ver in [CURRENT_CONTROL_SCHEMA_VERSION + 1, 99_u32] {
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
                    supported: CURRENT_CONTROL_SCHEMA_VERSION
                }) if found == future_ver
            ));
            let sha_after = sha256_file_bytes(&future_db);
            assert_eq!(sha_before, sha_after);
        }

        // 4. 双轨行为一致与跨重启持久化保真。
        verify_cstr_010_dual_track_and_reopen(&db_v5_path);
    }
}
