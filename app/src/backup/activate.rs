//! Explicit authorized activation of an isolated verified restore target with fresh identity,
//! fresh request epoch, revoked legacy clients, and frozen non-executable historical metadata.
use std::{fs, path::Path};

use sha2::{Digest, Sha256};
use sqlx::{
    Row, SqliteConnection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

use crate::{
    data_dir::DataDirectory,
    error::AppError,
    identity::{generate_new_identity, node_meta_for, stage_protected_private_key},
    platform::{SecretProtector, protect_private_file},
    session_storage::schema,
    storage::SCHEMA_VERSION,
};

use super::{
    error::BackupError,
    model::{RestoreActivationReport, RestoreVerificationReport},
    snapshot::{
        check_no_reparse_ancestors, is_reparse_or_symlink, new_entity_id, now_millis, now_seconds,
        write_json_atomic,
    },
};

#[cfg(test)]
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ActivationFault {
    BeforeTransactionCommit,
}

#[cfg(test)]
fn activation_fault_scope_key(target_dir: &Path) -> PathBuf {
    fs::canonicalize(target_dir).unwrap_or_else(|_| target_dir.to_path_buf())
}

#[cfg(test)]
fn activation_fault_slots() -> &'static Mutex<BTreeSet<(PathBuf, ActivationFault)>> {
    static SLOTS: OnceLock<Mutex<BTreeSet<(PathBuf, ActivationFault)>>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(BTreeSet::new()))
}

#[cfg(test)]
pub(crate) struct ActivationFaultGuard {
    scope_key: PathBuf,
    fault: ActivationFault,
}

#[cfg(test)]
impl Drop for ActivationFaultGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = activation_fault_slots().lock() {
            guard.remove(&(self.scope_key.clone(), self.fault));
        }
    }
}

#[cfg(test)]
pub(crate) fn inject_activation_fault_for_test(
    target_dir: &Path,
    fault: ActivationFault,
) -> ActivationFaultGuard {
    let scope_key = activation_fault_scope_key(target_dir);
    activation_fault_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((scope_key.clone(), fault));
    ActivationFaultGuard { scope_key, fault }
}

#[cfg(test)]
fn check_activation_fault(target_dir: &Path, target: ActivationFault) -> Result<(), BackupError> {
    let scope_key = activation_fault_scope_key(target_dir);
    let mut guard = activation_fault_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.remove(&(scope_key, target)) {
        drop(guard);
        return Err(BackupError::ActivationRejected(
            "injected activation failure before transaction commit".to_owned(),
        ));
    }
    Ok(())
}

struct ActivationCounts {
    previous_node_id: String,
    revoked_client_count: u64,
    retired_input_count: u64,
    expired_command_count: u64,
    invalidated_approval_count: u64,
}

/// Explicitly activates a previously verified isolated restore target.
///
/// Generates a fresh node identity, establishes an independent `request_epoch` with
/// `time_floor_ms = 0`, revokes all restored client trust, and freezes historical requests
/// inside one atomic SQLite transaction before committing `identity.key`.
///
/// # Errors
///
/// Returns `BackupError::ActivationRejected` or storage/identity errors if confirmation is
/// omitted, verification is absent/failed, an identity key already exists, or Schema 17
/// validation fails.
pub async fn activate_restored_target(
    target_dir: &Path,
    confirm_new_identity: bool,
    protector: &dyn SecretProtector,
) -> Result<RestoreActivationReport, BackupError> {
    let (canonical_target, key_path) =
        preflight_activation_target(target_dir, confirm_new_identity)?;

    let owned_dir = DataDirectory::acquire(&canonical_target).map_err(|err| match err {
        AppError::DataDirectoryBusy => BackupError::ActivationRejected(
            "target directory is locked by a running node process".to_owned(),
        ),
        AppError::Platform(e) => BackupError::Platform(e),
        AppError::Io { context, source } => BackupError::Io { context, source },
        other => BackupError::ActivationRejected(other.to_string()),
    })?;

    let db_path = owned_dir.database_path();
    let db_meta = fs::symlink_metadata(&db_path).map_err(|source| BackupError::Io {
        context: "inspecting isolated target database",
        source,
    })?;
    if is_reparse_or_symlink(&db_meta) || !db_meta.is_file() {
        let _ = owned_dir.unlock();
        return Err(BackupError::UnsafePath(
            "target node.sqlite3 must be a regular file".to_owned(),
        ));
    }

    let new_identity = generate_new_identity()?;
    let staged_key_path = stage_protected_private_key(&key_path, &new_identity, protector)?;
    let new_request_epoch = new_entity_id()?.encode();
    let now_ms = now_millis()?;
    let now_secs = now_seconds()?;

    let outcome = run_activation_transaction(
        &db_path,
        &new_identity,
        &new_request_epoch,
        now_ms,
        now_secs,
    )
    .await;

    let counts = match outcome {
        Ok(counts) => counts,
        Err(err) => {
            let _ = fs::remove_file(&staged_key_path);
            let _ = owned_dir.unlock();
            return Err(err);
        }
    };

    commit_staged_key(&staged_key_path, &key_path, &owned_dir)?;

    let activation_report = RestoreActivationReport {
        target_dir: canonical_target.display().to_string(),
        previous_node_id: counts.previous_node_id,
        new_node_id: new_identity.node_id().to_owned(),
        new_request_epoch,
        revoked_client_count: counts.revoked_client_count,
        retired_input_count: counts.retired_input_count,
        expired_command_count: counts.expired_command_count,
        invalidated_approval_count: counts.invalidated_approval_count,
        session_control_state_reset: true,
        launch_profiles_require_republish: true,
        activated_at_ms: now_ms,
    };
    let activation_report_path = canonical_target.join("restore-activated.json");
    write_json_atomic(&activation_report_path, &activation_report)?;
    Ok(activation_report)
}

fn preflight_activation_target(
    target_dir: &Path,
    confirm_new_identity: bool,
) -> Result<(std::path::PathBuf, std::path::PathBuf), BackupError> {
    if !confirm_new_identity {
        return Err(BackupError::ActivationRejected(
            "explicit --confirm-new-identity flag is required to activate an isolated restore target"
                .to_owned(),
        ));
    }
    check_no_reparse_ancestors(target_dir)?;
    let canonical_target = fs::canonicalize(target_dir).map_err(|source| BackupError::Io {
        context: "canonicalizing activation target directory",
        source,
    })?;

    let report_path = canonical_target.join("restore-verification.json");
    let report_bytes = fs::read(&report_path).map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            BackupError::ActivationRejected(
                "restore-verification.json not found; run `restore verify` first".to_owned(),
            )
        } else {
            BackupError::Io {
                context: "reading restore-verification.json",
                source,
            }
        }
    })?;
    let report: RestoreVerificationReport = serde_json::from_slice(&report_bytes).map_err(|e| {
        BackupError::ActivationRejected(format!("invalid restore-verification.json: {e}"))
    })?;
    if !report.activatable {
        return Err(BackupError::ActivationRejected(
            "isolated target verification failed (activatable=false)".to_owned(),
        ));
    }

    let key_path = canonical_target.join("identity.key");
    if key_path.exists() {
        return Err(BackupError::ActivationRejected(
            "target directory already contains identity.key; refusing to overwrite existing identity"
                .to_owned(),
        ));
    }
    Ok((canonical_target, key_path))
}

fn commit_staged_key(
    staged_key_path: &Path,
    key_path: &Path,
    owned_dir: &DataDirectory,
) -> Result<(), BackupError> {
    if key_path.exists() {
        let _ = fs::remove_file(staged_key_path);
        let _ = owned_dir.unlock();
        return Err(BackupError::ActivationRejected(
            "identity.key appeared concurrently during activation".to_owned(),
        ));
    }
    if let Err(source) = fs::rename(staged_key_path, key_path) {
        let _ = fs::remove_file(staged_key_path);
        let _ = owned_dir.unlock();
        return Err(BackupError::Io {
            context: "committing new node identity key",
            source,
        });
    }
    protect_private_file(key_path)?;
    let _ = owned_dir.unlock();
    Ok(())
}

async fn run_activation_transaction(
    db_path: &Path,
    new_identity: &crate::identity::NodeIdentity,
    new_request_epoch: &str,
    now_ms: i64,
    now_secs: i64,
) -> Result<ActivationCounts, BackupError> {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(false)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    let result: Result<ActivationCounts, BackupError> = async {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;

        let previous_node_id: String =
            sqlx::query_scalar("SELECT node_id FROM main.node_meta WHERE singleton = 1")
                .fetch_one(&mut *tx)
                .await?;

        let new_meta = node_meta_for(new_identity);
        sqlx::query(
            "UPDATE main.node_meta
             SET schema_version = ?, node_id = ?, public_key = ?, key_file_ref = ?
             WHERE singleton = 1",
        )
        .bind(new_meta.schema_version)
        .bind(&new_meta.node_id)
        .bind(&new_meta.public_key)
        .bind(&new_meta.key_file_ref)
        .execute(&mut *tx)
        .await?;

        // Establish an independent node request epoch and reset the time floor so historical
        // backup timestamps/watermarks cannot leak into or block the newly activated node.
        sqlx::query(
            "UPDATE main.product_control
             SET request_epoch = ?, time_floor_ms = 0
             WHERE singleton = 1",
        )
        .bind(new_request_epoch)
        .execute(&mut *tx)
        .await?;

        // Revoke all previously trusted clients and bump node_state revision without deleting
        // client rows referenced by historical foreign keys.
        let revoked_res = sqlx::query(
            "UPDATE main.clients
             SET status = 'revoked',
                 auth_generation = auth_generation + 1,
                 revoked_at = COALESCE(revoked_at, ?)
             WHERE status = 'trusted'",
        )
        .bind(now_secs)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE main.node_state SET revision = revision + 1 WHERE singleton = 1")
            .execute(&mut *tx)
            .await?;

        let retired_input_count = retire_input_requests(&mut tx, now_ms).await?;
        let expired_command_count = expire_legacy_product_state(&mut tx).await?;
        let invalidated_approval_count = invalidate_native_approvals(&mut tx, now_ms).await?;
        freeze_delete_release_and_source_ops(&mut tx, now_ms).await?;
        freeze_native_dispatch_and_catalog(&mut tx, now_ms).await?;

        sqlx::query(
            "INSERT INTO main.security_audit(actor_id, action, target_id, outcome, occurred_at)
             VALUES (NULL, 'backup.restore.activated', NULL, 'activated', ?)",
        )
        .bind(now_secs)
        .execute(&mut *tx)
        .await?;

        schema::validate_connection(&mut tx, SCHEMA_VERSION).await?;
        if !sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(&mut *tx)
            .await?
            .is_empty()
        {
            return Err(BackupError::CorruptComponent(
                "PRAGMA foreign_key_check failed after activation convergence".to_owned(),
            ));
        }

        #[cfg(test)]
        if let Some(target_dir) = db_path.parent() {
            check_activation_fault(target_dir, ActivationFault::BeforeTransactionCommit)?;
        }

        tx.commit().await?;
        let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&pool)
            .await;

        Ok(ActivationCounts {
            previous_node_id,
            revoked_client_count: revoked_res.rows_affected(),
            retired_input_count,
            expired_command_count,
            invalidated_approval_count,
        })
    }
    .await;

    pool.close().await;
    result
}

async fn retire_input_requests(tx: &mut SqliteConnection, now_ms: i64) -> Result<u64, BackupError> {
    let rows = sqlx::query(
        "SELECT actor_id, register_auth_generation, request_id
         FROM main.node_request_registrations",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut retired = 0_u64;
    for row in rows {
        let actor_id: String = row.try_get("actor_id")?;
        let auth_gen: i64 = row.try_get("register_auth_generation")?;
        let request_id: String = row.try_get("request_id")?;
        let res = sqlx::query(
            "INSERT OR IGNORE INTO main.node_retired_request_identities(
                namespace, actor_id, actor_auth_generation, request_id, retired_at_ms
             ) VALUES ('input', ?, ?, ?, ?)",
        )
        .bind(&actor_id)
        .bind(auth_gen)
        .bind(&request_id)
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;
        retired = retired.saturating_add(res.rows_affected());
    }

    let mark_res =
        sqlx::query("UPDATE main.node_request_registrations SET retired = 1 WHERE retired = 0")
            .execute(&mut *tx)
            .await?;
    retired = retired.max(mark_res.rows_affected());

    sqlx::query(
        "UPDATE main.node_request_operations
         SET phase = 'interrupted',
             resolved_at_ms = CASE WHEN ? >= begun_at_ms THEN ? ELSE begun_at_ms END
         WHERE phase = 'applying'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    Ok(retired)
}

async fn expire_legacy_product_state(tx: &mut SqliteConnection) -> Result<u64, BackupError> {
    let cmd_res = sqlx::query(
        "UPDATE main.product_commands
         SET status = 'expired', claim_id = NULL
         WHERE status IN ('accepted', 'dispatching')",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.product_approvals
         SET state = 'invalid'
         WHERE state = 'pending'",
    )
    .execute(&mut *tx)
    .await?;

    // Suppress deliveries without an attempt row; transition deliveries that already have an
    // attempt row to `unknown` synchronously to preserve `(approval_id, claim_id)` foreign key.
    sqlx::query(
        "UPDATE main.product_deliveries
         SET state = 'suppressed', claim_id = NULL
         WHERE state IN ('not_sent', 'claimed')
           AND approval_id NOT IN (SELECT approval_id FROM main.product_delivery_attempts)",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.product_delivery_attempts
         SET transport_state = 'unknown',
             reason = 'node_stop'
         WHERE transport_state = 'claimed'",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.product_deliveries
         SET state = 'unknown'
         WHERE state = 'claimed'
           AND approval_id IN (SELECT approval_id FROM main.product_delivery_attempts)",
    )
    .execute(&mut *tx)
    .await?;

    Ok(cmd_res.rows_affected())
}

async fn invalidate_native_approvals(
    tx: &mut SqliteConnection,
    now_ms: i64,
) -> Result<u64, BackupError> {
    let pending_approvals = sqlx::query(
        "SELECT approval_id, observed_at_ms
         FROM main.node_approval_requests
         WHERE approval_id NOT IN (SELECT approval_id FROM main.node_approval_decisions)
           AND approval_id NOT IN (
               SELECT approval_id FROM main.node_approval_invalidations
               WHERE reason = 'node_restart'
           )",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut invalidated = 0_u64;
    for row in pending_approvals {
        let approval_id: String = row.try_get("approval_id")?;
        let observed_at_ms: i64 = row.try_get("observed_at_ms")?;
        let inv_id = new_entity_id()?.encode();
        let mut hasher = Sha256::new();
        hasher.update(b"acp-remote/backup-restore-invalidate\0");
        hasher.update(approval_id.as_bytes());
        hasher.update(b"\0");
        hasher.update(inv_id.as_bytes());
        let evidence = hasher.finalize().to_vec();
        let obs_ts = observed_at_ms.max(now_ms);
        sqlx::query(
            "INSERT INTO main.node_approval_invalidations(
                invalidation_id, approval_id, reason, evidence_fingerprint,
                observed_sequence, observed_at_ms, recorded_at_ms
             ) VALUES (?, ?, 'node_restart', ?, NULL, ?, ?)",
        )
        .bind(&inv_id)
        .bind(&approval_id)
        .bind(&evidence)
        .bind(obs_ts)
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;
        invalidated = invalidated.saturating_add(1);
    }

    let registered_cmds = sqlx::query(
        "SELECT registration_id, registered_at_ms
         FROM main.node_approval_commands
         WHERE state = 'registered'",
    )
    .fetch_all(&mut *tx)
    .await?;

    for row in registered_cmds {
        let registration_id: String = row.try_get("registration_id")?;
        let registered_at_ms: i64 = row.try_get("registered_at_ms")?;
        let op_id = new_entity_id()?.encode();
        let admitted_at = registered_at_ms.max(now_ms);
        sqlx::query(
            "UPDATE main.node_approval_commands
             SET state = 'rejected',
                 operation_id = ?,
                 admitted_at_ms = ?,
                 rejection_reason = 'source_invalid'
             WHERE registration_id = ?",
        )
        .bind(&op_id)
        .bind(admitted_at)
        .bind(&registration_id)
        .execute(&mut *tx)
        .await?;
    }

    Ok(invalidated)
}

async fn freeze_delete_release_and_source_ops(
    tx: &mut SqliteConnection,
    now_ms: i64,
) -> Result<(), BackupError> {
    let delete_rows = sqlx::query(
        "SELECT actor_id, actor_auth_generation, request_id
         FROM main.node_session_delete_operations",
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in delete_rows {
        let actor_id: String = row.try_get("actor_id")?;
        let auth_gen: i64 = row.try_get("actor_auth_generation")?;
        let request_id: String = row.try_get("request_id")?;
        sqlx::query(
            "INSERT OR IGNORE INTO main.node_retired_request_identities(
                namespace, actor_id, actor_auth_generation, request_id, retired_at_ms
             ) VALUES ('delete', ?, ?, ?, ?)",
        )
        .bind(&actor_id)
        .bind(auth_gen)
        .bind(&request_id)
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE main.node_session_delete_operations
         SET retired = 1,
             phase = CASE
                 WHEN phase IN ('accepted', 'coordinating') THEN 'failed_before_dispatch'
                 WHEN phase = 'dispatching' THEN 'dispatch_unknown'
                 ELSE phase
             END,
             completed_at_ms = CASE
                 WHEN phase IN ('accepted', 'coordinating', 'dispatching')
                     THEN COALESCE(completed_at_ms, CASE WHEN ? >= accepted_at_ms THEN ? ELSE accepted_at_ms END)
                 ELSE completed_at_ms
             END",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    let release_rows = sqlx::query(
        "SELECT actor_id, actor_auth_generation, request_id
         FROM main.node_native_release_operations
         WHERE phase IN ('registered', 'releasing')",
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in release_rows {
        let actor_id: String = row.try_get("actor_id")?;
        let auth_gen: i64 = row.try_get("actor_auth_generation")?;
        let request_id: String = row.try_get("request_id")?;
        sqlx::query(
            "INSERT OR IGNORE INTO main.node_retired_request_identities(
                namespace, actor_id, actor_auth_generation, request_id, retired_at_ms
             ) VALUES ('release', ?, ?, ?, ?)",
        )
        .bind(&actor_id)
        .bind(auth_gen)
        .bind(&request_id)
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE main.node_native_release_operations
         SET phase = 'failed',
             error_code = 'release_unconfirmed',
             updated_at_ms = CASE WHEN ? >= registered_at_ms THEN ? ELSE registered_at_ms END
         WHERE phase IN ('registered', 'releasing')",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.node_source_session_operations
         SET operation_state = 'interrupted',
             outcome = 'unknown',
             updated_at_ms = CASE WHEN ? >= admitted_at_ms THEN ? ELSE admitted_at_ms END,
             terminal_at_ms = CASE WHEN ? >= admitted_at_ms THEN ? ELSE admitted_at_ms END
         WHERE operation_state = 'owned'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    Ok(())
}

async fn freeze_native_dispatch_and_catalog(
    tx: &mut SqliteConnection,
    now_ms: i64,
) -> Result<(), BackupError> {
    sqlx::query(
        "UPDATE main.node_catalog_commands
         SET state = 'rejected',
             intent_cipher = NULL,
             admission_auth_generation = register_auth_generation,
             result_kind = 'rejected',
             result_at_ms = CASE WHEN ? >= registered_at_ms THEN ? ELSE registered_at_ms END
         WHERE state = 'registered'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.node_native_source_instances
         SET lifecycle = 'unknown',
             updated_at_ms = CASE WHEN ? >= created_at_ms THEN ? ELSE created_at_ms END
         WHERE lifecycle != 'closed'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.node_native_resource_bindings
         SET lifecycle = 'unknown',
             updated_at_ms = CASE WHEN ? >= reserved_at_ms THEN ? ELSE reserved_at_ms END
         WHERE lifecycle != 'released'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE main.node_native_write_attempts
         SET transport_state = 'unknown',
             transport_reason = 'restart',
             recorded_at_ms = CASE WHEN ? >= armed_at_ms THEN ? ELSE armed_at_ms END
         WHERE transport_state = 'armed'",
    )
    .bind(now_ms)
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM main.node_native_dispatch_slots")
        .execute(&mut *tx)
        .await?;

    let active_dispatches = sqlx::query(
        "SELECT dispatch_id, prepared_at_ms
         FROM main.node_native_dispatches
         WHERE lifecycle != 'closed'",
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in active_dispatches {
        let dispatch_id: String = row.try_get("dispatch_id")?;
        let prepared_at_ms: i64 = row.try_get("prepared_at_ms")?;
        let mut hasher = Sha256::new();
        hasher.update(b"acp-remote/backup-restore-close-dispatch\0");
        hasher.update(dispatch_id.as_bytes());
        let fp = hasher.finalize().to_vec();
        let closed_at = prepared_at_ms.max(now_ms);
        sqlx::query(
            "UPDATE main.node_native_dispatches
             SET lifecycle = 'closed',
                 close_reason = 'restart_zero',
                 close_evidence_fingerprint = ?,
                 closed_at_ms = ?
             WHERE dispatch_id = ?",
        )
        .bind(&fp)
        .bind(closed_at)
        .bind(&dispatch_id)
        .execute(&mut *tx)
        .await?;
    }

    Ok(())
}
