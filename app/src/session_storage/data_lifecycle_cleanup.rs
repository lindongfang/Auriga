//! Safe separation and transactional cleanup for converged core management metadata and
//! supplemental audits. Client identities, revocations, `security_audit`, restart anchors, and
//! unresolved verification responsibilities are never automatically purged.
use super::management_audit_budget;
use crate::domain::{
    EntityId,
    management_audit::{AUDIT_LIMIT, AuditStoreError},
    request_registry::RegistryError,
};
use sqlx::{Row, SqliteConnection};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AuditPruneOutcome {
    pub removed_management: u64,
    pub removed_approval: u64,
    pub removed_delete: u64,
    pub remaining_total: i64,
    pub audit_constrained: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MetadataPruneOutcome {
    pub retired_input_count: u64,
    pub pruned_input_operations: u64,
    pub retired_delete_count: u64,
    pub audit: AuditPruneOutcome,
}

async fn has_table(c: &mut SqliteConnection, table: &str) -> Result<bool, RegistryError> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name=?)",
    )
    .bind(table)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;
    Ok(exists != 0)
}

pub async fn is_identity_retired(
    c: &mut SqliteConnection,
    namespace: &str,
    actor_id: EntityId,
    auth_generation: i64,
    request_id: EntityId,
) -> Result<bool, RegistryError> {
    if !has_table(c, "node_retired_request_identities").await? {
        return Ok(false);
    }
    let retired: i64 = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM main.node_retired_request_identities
            WHERE namespace=? AND actor_id=? AND actor_auth_generation=? AND request_id=?
        )",
    )
    .bind(namespace)
    .bind(actor_id.encode())
    .bind(auth_generation)
    .bind(request_id.encode())
    .fetch_one(&mut *c)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;
    Ok(retired != 0)
}

pub async fn prune_expired_audits(
    c: &mut SqliteConnection,
    now_ms: i64,
) -> Result<AuditPruneOutcome, AuditStoreError> {
    let mgmt_res = sqlx::query(
        "DELETE FROM main.node_management_audit WHERE retention_hold=0 AND retain_until_ms<=?",
    )
    .bind(now_ms)
    .execute(&mut *c)
    .await
    .map_err(|_| AuditStoreError::Sql)?;
    let app_res = sqlx::query(
        "DELETE FROM main.node_approval_audit WHERE retention_hold=0 AND retain_until_ms<=?",
    )
    .bind(now_ms)
    .execute(&mut *c)
    .await
    .map_err(|_| AuditStoreError::Sql)?;
    let removed_delete = management_audit_budget::prune_delete_audit(c, now_ms).await?;

    let mgmt_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.node_management_audit")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let app_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.node_approval_audit")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let del_count: i64 = if has_table(c, "node_session_delete_audit")
        .await
        .map_err(|_| AuditStoreError::Sql)?
    {
        sqlx::query_scalar("SELECT COUNT(*) FROM main.node_session_delete_audit")
            .fetch_one(&mut *c)
            .await
            .map_err(|_| AuditStoreError::Sql)?
    } else {
        0
    };
    let remaining_total = mgmt_count
        .checked_add(app_count)
        .and_then(|v| v.checked_add(del_count))
        .unwrap_or(i64::MAX);
    Ok(AuditPruneOutcome {
        removed_management: mgmt_res.rows_affected(),
        removed_approval: app_res.rows_affected(),
        removed_delete,
        remaining_total,
        audit_constrained: remaining_total >= AUDIT_LIMIT,
    })
}

/// Atomically retires and prunes converged expired management records inside the caller's
/// `BEGIN IMMEDIATE` transaction while preserving tombstones, client identities, revocations,
/// `security_audit`, `node_session_automatic_releases` anchors, and any active/unknown records.
pub async fn prune_converged_metadata(
    c: &mut SqliteConnection,
    now_ms: i64,
    retention_ms: i64,
) -> Result<MetadataPruneOutcome, RegistryError> {
    if now_ms < 0 || retention_ms < 0 {
        return Err(RegistryError::InvalidIntent);
    }
    let cutoff_ms = now_ms.saturating_sub(retention_ms);
    let audit = prune_expired_audits(c, now_ms)
        .await
        .map_err(|_| RegistryError::StorageUnavailable)?;

    let (retired_input_count, pruned_input_operations) =
        prune_converged_inputs(c, now_ms, cutoff_ms).await?;
    let retired_delete_count = prune_converged_deletes(c, now_ms, cutoff_ms).await?;

    Ok(MetadataPruneOutcome {
        retired_input_count,
        pruned_input_operations,
        retired_delete_count,
        audit,
    })
}

async fn prune_converged_inputs(
    c: &mut SqliteConnection,
    now_ms: i64,
    cutoff_ms: i64,
) -> Result<(u64, u64), RegistryError> {
    if !has_table(c, "node_retired_request_identities").await? {
        return Ok((0, 0));
    }
    let candidates = sqlx::query(
        "SELECT r.request_id, r.actor_id, r.register_auth_generation, r.retired
         FROM main.node_request_registrations r
         LEFT JOIN main.node_request_operations op ON op.request_id = r.request_id
         WHERE r.registered_at_ms <= ?
           AND (op.request_id IS NULL OR (op.phase = 'settled' AND op.resolved_at_ms IS NOT NULL AND op.resolved_at_ms <= ?))
           AND NOT EXISTS (
               SELECT 1 FROM main.node_native_dispatches d
               WHERE (d.submit_request_id = r.request_id OR d.content_request_id = r.request_id OR d.item_id = r.request_id)
                 AND (
                     d.lifecycle != 'closed'
                     OR EXISTS (SELECT 1 FROM main.node_native_dispatch_slots s WHERE s.dispatch_id = d.dispatch_id)
                     OR EXISTS (SELECT 1 FROM main.node_native_write_attempts w WHERE w.dispatch_id = d.dispatch_id AND w.transport_state = 'unknown')
                 )
           )
           AND NOT EXISTS (
               SELECT 1 FROM main.product_targets t
               JOIN main.node_session_capacity sc
                 ON sc.source_id = t.source_id AND sc.native_id = t.native_id
               WHERE t.target_id = r.target_id AND sc.released = 0
           )
           AND NOT EXISTS (
               SELECT 1 FROM main.node_approval_associations aa
               JOIN main.node_approval_requests ar ON ar.approval_id = aa.approval_id
               WHERE aa.target_id = r.target_id
                 AND NOT EXISTS (SELECT 1 FROM main.node_approval_decisions ad WHERE ad.approval_id = ar.approval_id)
                 AND NOT EXISTS (SELECT 1 FROM main.node_approval_invalidations ai WHERE ai.approval_id = ar.approval_id)
           )",
    )
    .bind(cutoff_ms)
    .bind(cutoff_ms)
    .fetch_all(&mut *c)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;

    let mut retired_input_count = 0_u64;
    let mut pruned_input_operations = 0_u64;
    for row in candidates {
        let request_id: String = row
            .try_get("request_id")
            .map_err(|_| RegistryError::CorruptState)?;
        let actor_id: String = row
            .try_get("actor_id")
            .map_err(|_| RegistryError::CorruptState)?;
        let auth_gen: i64 = row
            .try_get("register_auth_generation")
            .map_err(|_| RegistryError::CorruptState)?;
        let was_retired: i64 = row
            .try_get("retired")
            .map_err(|_| RegistryError::CorruptState)?;

        let tombstone = sqlx::query(
            "INSERT OR IGNORE INTO main.node_retired_request_identities(namespace,actor_id,actor_auth_generation,request_id,retired_at_ms)
             VALUES('input',?,?,?,?)",
        )
        .bind(&actor_id)
        .bind(auth_gen)
        .bind(&request_id)
        .bind(now_ms)
        .execute(&mut *c)
        .await
        .map_err(|_| RegistryError::StorageUnavailable)?;
        if was_retired == 0 || tombstone.rows_affected() > 0 {
            sqlx::query(
                "UPDATE main.node_request_registrations SET retired = 1 WHERE request_id = ?",
            )
            .bind(&request_id)
            .execute(&mut *c)
            .await
            .map_err(|_| RegistryError::StorageUnavailable)?;
            retired_input_count += 1;
        }

        // Only delete child `node_request_operations` when no ON DELETE NO ACTION references remain.
        let has_audit_or_dispatch_ref: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM main.node_management_audit WHERE request_id = ?)
             OR EXISTS(SELECT 1 FROM main.node_native_dispatches WHERE submit_request_id = ? OR content_request_id = ?)",
        )
        .bind(&request_id)
        .bind(&request_id)
        .bind(&request_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| RegistryError::StorageUnavailable)?;
        if has_audit_or_dispatch_ref == 0 {
            let del_op =
                sqlx::query("DELETE FROM main.node_request_operations WHERE request_id = ?")
                    .bind(&request_id)
                    .execute(&mut *c)
                    .await
                    .map_err(|_| RegistryError::StorageUnavailable)?;
            pruned_input_operations += del_op.rows_affected();
        }
    }
    Ok((retired_input_count, pruned_input_operations))
}

async fn prune_converged_deletes(
    c: &mut SqliteConnection,
    now_ms: i64,
    cutoff_ms: i64,
) -> Result<u64, RegistryError> {
    if !has_table(c, "node_session_delete_operations").await?
        || !has_table(c, "node_retired_request_identities").await?
    {
        return Ok(0);
    }
    let candidates = sqlx::query(
        "SELECT operation_id, actor_id, actor_auth_generation, request_id
         FROM main.node_session_delete_operations
         WHERE retired = 0
           AND phase IN ('native_confirmed','failed_before_dispatch','scope_changed_rejected')
           AND snapshot_purge_state IN ('not_needed','completed')
           AND COALESCE(completed_at_ms, accepted_at_ms) <= ?",
    )
    .bind(cutoff_ms)
    .fetch_all(&mut *c)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;

    let mut retired_delete_count = 0_u64;
    for row in candidates {
        let operation_id: String = row
            .try_get("operation_id")
            .map_err(|_| RegistryError::CorruptState)?;
        let actor_id: String = row
            .try_get("actor_id")
            .map_err(|_| RegistryError::CorruptState)?;
        let auth_gen: i64 = row
            .try_get("actor_auth_generation")
            .map_err(|_| RegistryError::CorruptState)?;
        let request_id: String = row
            .try_get("request_id")
            .map_err(|_| RegistryError::CorruptState)?;

        sqlx::query(
            "INSERT OR IGNORE INTO main.node_retired_request_identities(namespace,actor_id,actor_auth_generation,request_id,retired_at_ms)
             VALUES('delete',?,?,?,?)",
        )
        .bind(&actor_id)
        .bind(auth_gen)
        .bind(&request_id)
        .bind(now_ms)
        .execute(&mut *c)
        .await
        .map_err(|_| RegistryError::StorageUnavailable)?;
        let deleted =
            sqlx::query("DELETE FROM main.node_session_delete_operations WHERE operation_id = ?")
                .bind(&operation_id)
                .execute(&mut *c)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
        retired_delete_count += deleted.rows_affected();
    }
    Ok(retired_delete_count)
}
