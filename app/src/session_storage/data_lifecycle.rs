//! Durable state repository for native session deletion coordination, minimal non-body
//! deletion audit, and safe management metadata cleanup.
use super::{
    data_lifecycle_cleanup::{self, AuditPruneOutcome, MetadataPruneOutcome},
    management_audit_budget, native_release,
    registry_connection_owner::CloseOutcome,
    request_registry::SqliteRequestRegistry,
};
use crate::{
    application::request_registry::RegistryDeadline,
    domain::{
        ActorContext, EntityId,
        management_audit::{AuditStoreError, DEFAULT_RETENTION_MS},
        request_registry::RegistryError,
    },
};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionDeletePhase {
    Accepted,
    Coordinating,
    Dispatching,
    NativeConfirmed,
    FailedBeforeDispatch,
    DispatchUnknown,
    ScopeChangedRejected,
}

impl SessionDeletePhase {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Coordinating => "coordinating",
            Self::Dispatching => "dispatching",
            Self::NativeConfirmed => "native_confirmed",
            Self::FailedBeforeDispatch => "failed_before_dispatch",
            Self::DispatchUnknown => "dispatch_unknown",
            Self::ScopeChangedRejected => "scope_changed_rejected",
        }
    }

    fn parse(raw: &str) -> Result<Self, RegistryError> {
        match raw {
            "accepted" => Ok(Self::Accepted),
            "coordinating" => Ok(Self::Coordinating),
            "dispatching" => Ok(Self::Dispatching),
            "native_confirmed" => Ok(Self::NativeConfirmed),
            "failed_before_dispatch" => Ok(Self::FailedBeforeDispatch),
            "dispatch_unknown" => Ok(Self::DispatchUnknown),
            "scope_changed_rejected" => Ok(Self::ScopeChangedRejected),
            _ => Err(RegistryError::CorruptState),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotPurgeState {
    NotNeeded,
    Pending,
    Completed,
    FailedPendingRetry,
}

impl SnapshotPurgeState {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotNeeded => "not_needed",
            Self::Pending => "pending",
            Self::Completed => "completed",
            Self::FailedPendingRetry => "failed_pending_retry",
        }
    }

    fn parse(raw: &str) -> Result<Self, RegistryError> {
        match raw {
            "not_needed" => Ok(Self::NotNeeded),
            "pending" => Ok(Self::Pending),
            "completed" => Ok(Self::Completed),
            "failed_pending_retry" => Ok(Self::FailedPendingRetry),
            _ => Err(RegistryError::CorruptState),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionDeleteRecord {
    pub operation_id: EntityId,
    pub actor_id: EntityId,
    pub actor_auth_generation: i64,
    pub request_id: EntityId,
    pub source_id: EntityId,
    pub root_target_id: Option<EntityId>,
    pub root_native_id: String,
    pub scope_targets: Vec<String>,
    pub scope_digest: String,
    pub request_digest: String,
    pub phase: SessionDeletePhase,
    pub control_epoch_checked: u64,
    pub native_outcome_code: Option<i64>,
    pub snapshot_purge_state: SnapshotPurgeState,
    pub audit_warning_code: Option<String>,
    pub accepted_at_ms: i64,
    pub dispatched_at_ms: Option<i64>,
    pub completed_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BeginDeleteOperation {
    Created(SessionDeleteRecord),
    Existing(SessionDeleteRecord),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeleteAuditRecord {
    pub record_id: EntityId,
    pub operation_id: EntityId,
    pub actor_id: EntityId,
    pub source_id: EntityId,
    pub root_target_id: Option<EntityId>,
    pub opaque_targets: Vec<String>,
    pub scope_digest: String,
    pub request_digest: String,
    pub stage_outcome: String,
    pub recorded_at_ms: i64,
    pub retain_until_ms: i64,
    pub retention_hold: bool,
}

#[derive(Clone, Debug)]
pub struct BeginDeleteParams {
    pub actor: ActorContext,
    pub request_id: EntityId,
    pub operation_id: EntityId,
    pub source_id: EntityId,
    pub root_target_id: Option<EntityId>,
    pub root_native_id: String,
    pub scope_targets: Vec<String>,
    pub scope_digest: String,
    pub request_digest: String,
    pub control_epoch_checked: u64,
    pub accepted_at_ms: i64,
}

#[derive(Clone, Debug)]
pub struct AppendDeleteAuditParams {
    pub record_id: EntityId,
    pub operation_id: EntityId,
    pub actor_id: EntityId,
    pub source_id: EntityId,
    pub root_target_id: Option<EntityId>,
    pub opaque_targets: Vec<String>,
    pub scope_digest: String,
    pub request_digest: String,
    pub stage_outcome: String,
    pub recorded_at_ms: i64,
    pub retention_hold: bool,
}

#[derive(Clone)]
pub struct SqliteDataLifecycle {
    registry: SqliteRequestRegistry,
    #[cfg(test)]
    hooks: std::sync::Arc<LifecycleTestHooks>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifecycleFaultPoint {
    BeginOperation,
    MarkDispatching,
    MarkNativeConfirmed,
    AppendDeleteAudit,
    SnapshotPurge,
}

#[cfg(test)]
#[derive(Default)]
pub struct LifecycleTestHooks {
    next_fault: std::sync::Mutex<Option<LifecycleFaultPoint>>,
}

#[cfg(test)]
impl LifecycleTestHooks {
    pub fn arm_fault(&self, point: LifecycleFaultPoint) {
        if let Ok(mut guard) = self.next_fault.lock() {
            *guard = Some(point);
        }
    }

    fn take_fault(&self, point: LifecycleFaultPoint) -> bool {
        if let Ok(mut guard) = self.next_fault.lock()
            && *guard == Some(point)
        {
            *guard = None;
            return true;
        }
        false
    }
}

impl SqliteDataLifecycle {
    #[cfg_attr(not(test), allow(clippy::missing_const_for_fn))]
    #[must_use]
    pub fn new(registry: SqliteRequestRegistry) -> Self {
        Self {
            registry,
            #[cfg(test)]
            hooks: std::sync::Arc::new(LifecycleTestHooks::default()),
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn test_hooks(&self) -> std::sync::Arc<LifecycleTestHooks> {
        std::sync::Arc::clone(&self.hooks)
    }

    #[cfg(test)]
    pub fn take_snapshot_purge_fault(&self) -> bool {
        self.hooks.take_fault(LifecycleFaultPoint::SnapshotPurge)
    }

    /// # Errors
    /// Returns [`RegistryError::Retired`] when `(actor, request_id)` was already retired,
    /// [`RegistryError::Conflict`] on digest mismatch, or storage errors.
    pub async fn begin_or_get_operation(
        &self,
        params: BeginDeleteParams,
        deadline: &RegistryDeadline,
    ) -> Result<BeginDeleteOperation, RegistryError> {
        #[cfg(test)]
        if self.hooks.take_fault(LifecycleFaultPoint::BeginOperation) {
            return Err(RegistryError::StorageUnavailable);
        }
        if params.accepted_at_ms < 0
            || params.scope_targets.is_empty()
            || params.scope_digest.is_empty()
            || params.request_digest.is_empty()
        {
            return Err(RegistryError::InvalidIntent);
        }
        let epoch_i64 = i64::try_from(params.control_epoch_checked)
            .map_err(|_| RegistryError::InvalidIntent)?;
        let targets_json = serde_json::to_string(&params.scope_targets)
            .map_err(|_| RegistryError::InvalidIntent)?;

        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                if data_lifecycle_cleanup::is_identity_retired(
                    conn,
                    "delete",
                    params.actor.client_id,
                    params.actor.auth_generation,
                    params.request_id,
                )
                .await?
                {
                    return Err(RegistryError::Retired);
                }
                if let Some(existing) = read_by_request(conn, params.actor, params.request_id).await?
                {
                    return if existing.request_digest == params.request_digest
                        && existing.scope_digest == params.scope_digest
                    {
                        Ok(BeginDeleteOperation::Existing(existing))
                    } else {
                        Err(RegistryError::Conflict)
                    };
                }
                let res = sqlx::query(
                    "INSERT INTO main.node_session_delete_operations(
                        operation_id, actor_id, actor_auth_generation, request_id, source_id,
                        root_target_id, root_native_id, scope_targets_json, scope_digest,
                        request_digest, phase, control_epoch_checked, native_outcome_code,
                        snapshot_purge_state, audit_warning_code, accepted_at_ms,
                        dispatched_at_ms, completed_at_ms, retired
                    ) VALUES(?,?,?,?,?,?,?,?,?,?,'accepted',?,NULL,'not_needed',NULL,?,NULL,NULL,0)",
                )
                .bind(params.operation_id.encode())
                .bind(params.actor.client_id.encode())
                .bind(params.actor.auth_generation)
                .bind(params.request_id.encode())
                .bind(params.source_id.encode())
                .bind(params.root_target_id.map(EntityId::encode))
                .bind(&params.root_native_id)
                .bind(&targets_json)
                .bind(&params.scope_digest)
                .bind(&params.request_digest)
                .bind(epoch_i64)
                .bind(params.accepted_at_ms)
                .execute(&mut *conn)
                .await;
                if let Err(err) = res {
                    if err
                        .as_database_error()
                        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
                    {
                        return Err(RegistryError::Conflict);
                    }
                    return Err(RegistryError::StorageUnavailable);
                }
                let created = read_by_operation(conn, params.operation_id).await?;
                Ok(BeginDeleteOperation::Created(created))
            })
        })
        .await
    }

    pub async fn mark_coordinating(
        &self,
        operation_id: EntityId,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET phase='coordinating'
                     WHERE operation_id=? AND phase IN ('accepted','coordinating')",
                )
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    pub async fn mark_dispatching(
        &self,
        operation_id: EntityId,
        dispatched_at_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        #[cfg(test)]
        if self.hooks.take_fault(LifecycleFaultPoint::MarkDispatching) {
            return Err(RegistryError::StorageUnavailable);
        }
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                let updated = sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET phase='dispatching', dispatched_at_ms=?
                     WHERE operation_id=? AND phase IN ('accepted','coordinating')",
                )
                .bind(dispatched_at_ms)
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                if updated.rows_affected() != 1 {
                    return Err(RegistryError::Conflict);
                }
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    pub async fn mark_failed_before_dispatch(
        &self,
        operation_id: EntityId,
        phase: SessionDeletePhase,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        let phase_label = match phase {
            SessionDeletePhase::FailedBeforeDispatch | SessionDeletePhase::ScopeChangedRejected => {
                phase.label()
            }
            _ => return Err(RegistryError::InvalidIntent),
        };
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET phase=?, native_outcome_code=COALESCE(?, native_outcome_code), completed_at_ms=?
                     WHERE operation_id=?",
                )
                .bind(phase_label)
                .bind(outcome_code)
                .bind(completed_at_ms)
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    pub async fn mark_dispatch_unknown(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET phase='dispatch_unknown', native_outcome_code=?, completed_at_ms=?
                     WHERE operation_id=?",
                )
                .bind(outcome_code)
                .bind(completed_at_ms)
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    pub async fn mark_native_confirmed(
        &self,
        operation_id: EntityId,
        completed_at_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        #[cfg(test)]
        if self
            .hooks
            .take_fault(LifecycleFaultPoint::MarkNativeConfirmed)
        {
            return Err(RegistryError::StorageUnavailable);
        }
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET phase='native_confirmed', snapshot_purge_state='pending', completed_at_ms=?
                     WHERE operation_id=?",
                )
                .bind(completed_at_ms)
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    pub async fn update_snapshot_purge_and_warning(
        &self,
        operation_id: EntityId,
        purge_state: SnapshotPurgeState,
        audit_warning_code: Option<String>,
        deadline: &RegistryDeadline,
    ) -> Result<SessionDeleteRecord, RegistryError> {
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE main.node_session_delete_operations
                     SET snapshot_purge_state=?, audit_warning_code=COALESCE(?, audit_warning_code)
                     WHERE operation_id=?",
                )
                .bind(purge_state.label())
                .bind(audit_warning_code)
                .bind(operation_id.encode())
                .execute(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                read_by_operation(conn, operation_id).await
            })
        })
        .await
    }

    /// Appends a minimal body-free delete audit entry respecting the 30-day retention floor and
    /// 100,000 joint supplemental audit cap. Failures return [`AuditStoreError::Full`] or [`AuditStoreError::Sql`]
    /// so the caller can surface an audit warning without overturning confirmed native deletions.
    pub async fn append_delete_audit(
        &self,
        params: AppendDeleteAuditParams,
        deadline: &RegistryDeadline,
    ) -> Result<DeleteAuditRecord, AuditStoreError> {
        #[cfg(test)]
        if self
            .hooks
            .take_fault(LifecycleFaultPoint::AppendDeleteAudit)
        {
            return Err(AuditStoreError::Full);
        }
        if params.recorded_at_ms < 0 {
            return Err(AuditStoreError::Sql);
        }
        let retain_until_ms = params
            .recorded_at_ms
            .checked_add(DEFAULT_RETENTION_MS)
            .ok_or(AuditStoreError::Sql)?;
        let opaque_targets_json =
            serde_json::to_string(&params.opaque_targets).map_err(|_| AuditStoreError::Sql)?;
        let scope = self.registry.owner_scope();
        let outcome = scope
            .while_open(deadline.run(async {
                let mut conn = self
                    .registry
                    .detached_owned_connection()
                    .await
                    .map_err(|_| RegistryError::StorageUnavailable)?;
                sqlx::query("BEGIN IMMEDIATE")
                    .execute(conn.connection()?)
                    .await
                    .map_err(|_| RegistryError::StorageUnavailable)?;
                let work = insert_delete_audit_row(
                    conn.connection()?,
                    params,
                    opaque_targets_json,
                    retain_until_ms,
                )
                .await;
                let final_res = match work {
                    Ok(rec) => match sqlx::query("COMMIT").execute(conn.connection()?).await {
                        Ok(_) => Ok(rec),
                        Err(_) => Err(RegistryError::CommitUnconfirmed),
                    },
                    Err(e) => {
                        let _ = sqlx::query("ROLLBACK").execute(conn.connection()?).await;
                        Err(e)
                    }
                };
                match conn.close().await {
                    CloseOutcome::Confirmed => final_res,
                    CloseOutcome::Unconfirmed => Err(RegistryError::StorageUnavailable),
                }
            }))
            .await;

        outcome.map_err(|e| match e {
            RegistryError::Conflict => AuditStoreError::Full,
            _ => AuditStoreError::Sql,
        })
    }

    async fn read_with<T, F>(&self, op: F) -> Result<T, RegistryError>
    where
        F: for<'c> FnOnce(
            &'c mut SqliteConnection,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<T, RegistryError>> + Send + 'c>,
        >,
    {
        let scope = self.registry.owner_scope();
        scope
            .while_open(async {
                let mut conn = self.registry.detached_owned_connection().await?;
                let res = op(conn.connection()?).await;
                match conn.close().await {
                    CloseOutcome::Confirmed => res,
                    CloseOutcome::Unconfirmed => Err(RegistryError::StorageUnavailable),
                }
            })
            .await
    }

    pub async fn query_delete_status(
        &self,
        operation_id: Option<EntityId>,
        request_id: Option<EntityId>,
        target_id: Option<EntityId>,
        actor_id: EntityId,
    ) -> Result<Option<SessionDeleteRecord>, RegistryError> {
        if operation_id.is_none() && request_id.is_none() && target_id.is_none() {
            return Err(RegistryError::InvalidIntent);
        }
        self.read_with(move |conn| {
            Box::pin(async move {
                let row = if let Some(op_id) = operation_id {
                    sqlx::query(
                        "SELECT * FROM main.node_session_delete_operations WHERE operation_id=?",
                    )
                    .bind(op_id.encode())
                    .fetch_optional(&mut *conn)
                    .await
                } else if let Some(req_id) = request_id {
                    sqlx::query(
                        "SELECT * FROM main.node_session_delete_operations
                         WHERE request_id=? AND actor_id=?
                         ORDER BY accepted_at_ms DESC LIMIT 1",
                    )
                    .bind(req_id.encode())
                    .bind(actor_id.encode())
                    .fetch_optional(&mut *conn)
                    .await
                } else if let Some(tid) = target_id {
                    sqlx::query(
                        "SELECT * FROM main.node_session_delete_operations
                         WHERE root_target_id=?
                         ORDER BY accepted_at_ms DESC LIMIT 1",
                    )
                    .bind(tid.encode())
                    .fetch_optional(&mut *conn)
                    .await
                } else {
                    unreachable!("checked non-empty selector above")
                }
                .map_err(|_| RegistryError::StorageUnavailable)?;
                row.as_ref().map(decode_operation).transpose()
            })
        })
        .await
    }

    pub async fn list_delete_audits(
        &self,
        target_id: Option<EntityId>,
        limit: u64,
        cursor: Option<&str>,
    ) -> Result<(Vec<DeleteAuditRecord>, Option<String>), RegistryError> {
        let limit_i64 = i64::try_from(limit.clamp(1, 100)).unwrap_or(100);
        let fetch_limit = limit_i64 + 1;
        let parsed_cursor = cursor
            .map(parse_audit_cursor)
            .transpose()?
            .unwrap_or((i64::MAX, String::new()));

        self.read_with(move |conn| {
            Box::pin(async move {
                let rows = if let Some(tid) = target_id {
                    sqlx::query(
                        "SELECT * FROM main.node_session_delete_audit
                         WHERE root_target_id = ?
                           AND (recorded_at_ms < ? OR (recorded_at_ms = ? AND record_id < ?))
                         ORDER BY recorded_at_ms DESC, record_id DESC
                         LIMIT ?",
                    )
                    .bind(tid.encode())
                    .bind(parsed_cursor.0)
                    .bind(parsed_cursor.0)
                    .bind(&parsed_cursor.1)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                } else {
                    sqlx::query(
                        "SELECT * FROM main.node_session_delete_audit
                         WHERE (recorded_at_ms < ? OR (recorded_at_ms = ? AND record_id < ?))
                         ORDER BY recorded_at_ms DESC, record_id DESC
                         LIMIT ?",
                    )
                    .bind(parsed_cursor.0)
                    .bind(parsed_cursor.0)
                    .bind(&parsed_cursor.1)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                }
                .map_err(|_| RegistryError::StorageUnavailable)?;

                let mut items = Vec::with_capacity(rows.len());
                for row in rows {
                    items.push(decode_audit(&row)?);
                }
                let next_cursor = if items.len() > usize::try_from(limit_i64).unwrap_or(100) {
                    items.pop();
                    items
                        .last()
                        .map(|last| format!("{}:{}", last.recorded_at_ms, last.record_id.encode()))
                } else {
                    None
                };
                Ok((items, next_cursor))
            })
        })
        .await
    }

    pub async fn list_pending_snapshot_purges(
        &self,
    ) -> Result<Vec<SessionDeleteRecord>, RegistryError> {
        self.read_with(|conn| {
            Box::pin(async move {
                let rows = sqlx::query(
                    "SELECT * FROM main.node_session_delete_operations
                     WHERE phase='native_confirmed' AND snapshot_purge_state IN ('pending','failed_pending_retry')",
                )
                .fetch_all(&mut *conn)
                .await
                .map_err(|_| RegistryError::StorageUnavailable)?;
                rows.iter().map(decode_operation).collect()
            })
        })
        .await
    }

    pub async fn run_audit_prune(
        &self,
        now_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<AuditPruneOutcome, RegistryError> {
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                data_lifecycle_cleanup::prune_expired_audits(conn, now_ms)
                    .await
                    .map_err(|_| RegistryError::StorageUnavailable)
            })
        })
        .await
    }

    pub async fn run_metadata_cleanup(
        &self,
        now_ms: i64,
        retention_ms: i64,
        deadline: &RegistryDeadline,
    ) -> Result<MetadataPruneOutcome, RegistryError> {
        native_release::transaction(&self.registry, deadline, move |conn| {
            Box::pin(async move {
                data_lifecycle_cleanup::prune_converged_metadata(conn, now_ms, retention_ms).await
            })
        })
        .await
    }
}

async fn insert_delete_audit_row(
    c: &mut SqliteConnection,
    params: AppendDeleteAuditParams,
    opaque_targets_json: String,
    retain_until_ms: i64,
) -> Result<DeleteAuditRecord, RegistryError> {
    management_audit_budget::prune_both(c, params.recorded_at_ms)
        .await
        .map_err(|e| match e {
            AuditStoreError::Full => RegistryError::Conflict,
            _ => RegistryError::StorageUnavailable,
        })?;
    management_audit_budget::require_room(c)
        .await
        .map_err(|e| match e {
            AuditStoreError::Full => RegistryError::Conflict,
            _ => RegistryError::StorageUnavailable,
        })?;
    sqlx::query(
        "INSERT INTO main.node_session_delete_audit(
            record_id, operation_id, actor_id, source_id, root_target_id,
            opaque_targets_json, scope_digest, request_digest, stage_outcome,
            recorded_at_ms, retain_until_ms, retention_hold
        ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(params.record_id.encode())
    .bind(params.operation_id.encode())
    .bind(params.actor_id.encode())
    .bind(params.source_id.encode())
    .bind(params.root_target_id.map(EntityId::encode))
    .bind(&opaque_targets_json)
    .bind(&params.scope_digest)
    .bind(&params.request_digest)
    .bind(&params.stage_outcome)
    .bind(params.recorded_at_ms)
    .bind(retain_until_ms)
    .bind(i64::from(params.retention_hold))
    .execute(&mut *c)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;
    Ok(DeleteAuditRecord {
        record_id: params.record_id,
        operation_id: params.operation_id,
        actor_id: params.actor_id,
        source_id: params.source_id,
        root_target_id: params.root_target_id,
        opaque_targets: params.opaque_targets,
        scope_digest: params.scope_digest,
        request_digest: params.request_digest,
        stage_outcome: params.stage_outcome,
        recorded_at_ms: params.recorded_at_ms,
        retain_until_ms,
        retention_hold: params.retention_hold,
    })
}

fn parse_audit_cursor(raw: &str) -> Result<(i64, String), RegistryError> {
    let Some((ts_str, rec_id)) = raw.split_once(':') else {
        return Err(RegistryError::InvalidIntent);
    };
    let ts: i64 = ts_str.parse().map_err(|_| RegistryError::InvalidIntent)?;
    if EntityId::decode(rec_id).is_err() {
        return Err(RegistryError::InvalidIntent);
    }
    Ok((ts, rec_id.to_owned()))
}

async fn read_by_operation(
    conn: &mut SqliteConnection,
    operation_id: EntityId,
) -> Result<SessionDeleteRecord, RegistryError> {
    let row = sqlx::query("SELECT * FROM main.node_session_delete_operations WHERE operation_id=?")
        .bind(operation_id.encode())
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| RegistryError::StorageUnavailable)?
        .ok_or(RegistryError::UnknownRegistration)?;
    decode_operation(&row)
}

async fn read_by_request(
    conn: &mut SqliteConnection,
    actor: ActorContext,
    request_id: EntityId,
) -> Result<Option<SessionDeleteRecord>, RegistryError> {
    let row = sqlx::query(
        "SELECT * FROM main.node_session_delete_operations
         WHERE actor_id=? AND actor_auth_generation=? AND request_id=?",
    )
    .bind(actor.client_id.encode())
    .bind(actor.auth_generation)
    .bind(request_id.encode())
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| RegistryError::StorageUnavailable)?;
    row.as_ref().map(decode_operation).transpose()
}

fn decode_entity(row: &SqliteRow, col: &str) -> Result<EntityId, RegistryError> {
    EntityId::decode(
        row.try_get::<String, _>(col)
            .map_err(|_| RegistryError::CorruptState)?
            .as_str(),
    )
    .map_err(|_| RegistryError::CorruptState)
}

fn decode_optional_entity(row: &SqliteRow, col: &str) -> Result<Option<EntityId>, RegistryError> {
    row.try_get::<Option<String>, _>(col)
        .map_err(|_| RegistryError::CorruptState)?
        .map(|s| EntityId::decode(&s).map_err(|_| RegistryError::CorruptState))
        .transpose()
}

fn decode_operation(row: &SqliteRow) -> Result<SessionDeleteRecord, RegistryError> {
    let targets_raw: String = row
        .try_get("scope_targets_json")
        .map_err(|_| RegistryError::CorruptState)?;
    let scope_targets: Vec<String> =
        serde_json::from_str(&targets_raw).map_err(|_| RegistryError::CorruptState)?;
    let phase_raw: String = row
        .try_get("phase")
        .map_err(|_| RegistryError::CorruptState)?;
    let purge_raw: String = row
        .try_get("snapshot_purge_state")
        .map_err(|_| RegistryError::CorruptState)?;
    let epoch_i64: i64 = row
        .try_get("control_epoch_checked")
        .map_err(|_| RegistryError::CorruptState)?;
    let control_epoch_checked =
        u64::try_from(epoch_i64).map_err(|_| RegistryError::CorruptState)?;
    Ok(SessionDeleteRecord {
        operation_id: decode_entity(row, "operation_id")?,
        actor_id: decode_entity(row, "actor_id")?,
        actor_auth_generation: row
            .try_get("actor_auth_generation")
            .map_err(|_| RegistryError::CorruptState)?,
        request_id: decode_entity(row, "request_id")?,
        source_id: decode_entity(row, "source_id")?,
        root_target_id: decode_optional_entity(row, "root_target_id")?,
        root_native_id: row
            .try_get("root_native_id")
            .map_err(|_| RegistryError::CorruptState)?,
        scope_targets,
        scope_digest: row
            .try_get("scope_digest")
            .map_err(|_| RegistryError::CorruptState)?,
        request_digest: row
            .try_get("request_digest")
            .map_err(|_| RegistryError::CorruptState)?,
        phase: SessionDeletePhase::parse(&phase_raw)?,
        control_epoch_checked,
        native_outcome_code: row
            .try_get("native_outcome_code")
            .map_err(|_| RegistryError::CorruptState)?,
        snapshot_purge_state: SnapshotPurgeState::parse(&purge_raw)?,
        audit_warning_code: row
            .try_get("audit_warning_code")
            .map_err(|_| RegistryError::CorruptState)?,
        accepted_at_ms: row
            .try_get("accepted_at_ms")
            .map_err(|_| RegistryError::CorruptState)?,
        dispatched_at_ms: row
            .try_get("dispatched_at_ms")
            .map_err(|_| RegistryError::CorruptState)?,
        completed_at_ms: row
            .try_get("completed_at_ms")
            .map_err(|_| RegistryError::CorruptState)?,
    })
}

fn decode_audit(row: &SqliteRow) -> Result<DeleteAuditRecord, RegistryError> {
    let targets_raw: String = row
        .try_get("opaque_targets_json")
        .map_err(|_| RegistryError::CorruptState)?;
    let opaque_targets: Vec<String> =
        serde_json::from_str(&targets_raw).map_err(|_| RegistryError::CorruptState)?;
    let hold: i64 = row
        .try_get("retention_hold")
        .map_err(|_| RegistryError::CorruptState)?;
    Ok(DeleteAuditRecord {
        record_id: decode_entity(row, "record_id")?,
        operation_id: decode_entity(row, "operation_id")?,
        actor_id: decode_entity(row, "actor_id")?,
        source_id: decode_entity(row, "source_id")?,
        root_target_id: decode_optional_entity(row, "root_target_id")?,
        opaque_targets,
        scope_digest: row
            .try_get("scope_digest")
            .map_err(|_| RegistryError::CorruptState)?,
        request_digest: row
            .try_get("request_digest")
            .map_err(|_| RegistryError::CorruptState)?,
        stage_outcome: row
            .try_get("stage_outcome")
            .map_err(|_| RegistryError::CorruptState)?,
        recorded_at_ms: row
            .try_get("recorded_at_ms")
            .map_err(|_| RegistryError::CorruptState)?,
        retain_until_ms: row
            .try_get("retain_until_ms")
            .map_err(|_| RegistryError::CorruptState)?,
        retention_hold: hold != 0,
    })
}
