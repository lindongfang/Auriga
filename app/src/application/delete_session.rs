//! Application coordinator for verified fixed-scope native session deletion, minimal
//! body-free delete audit queries, and safe lifecycle maintenance.
use crate::{
    access_policy::AuthenticatedActor,
    application::session_control::{
        ControlError, SessionControlCoordinator, SessionControlSnapshot,
    },
    domain::{
        ActorContext, EntityId,
        management_audit::{AuditStoreError, DEFAULT_RETENTION_MS},
        native::NativeSessionKey,
        native_dispatch::NativeDeleteCapability,
        request_registry::RegistryError,
    },
    session_storage::{
        data_lifecycle::{
            AppendDeleteAuditParams, BeginDeleteOperation, BeginDeleteParams, DeleteAuditRecord,
            SessionDeletePhase, SessionDeleteRecord, SnapshotPurgeState,
        },
        data_lifecycle_cleanup::{AuditPruneOutcome, MetadataPruneOutcome},
    },
};
use sha2::{Digest, Sha256};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub const DEFAULT_IDLE_UPLOAD_TTL: Duration = Duration::from_mins(30);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedTargetRoot {
    pub root: NativeSessionKey,
    pub root_target_id: Option<EntityId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaintenanceScope {
    All,
    Metadata,
    Uploads,
    TranscriptCache,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeletePreviewResult {
    pub target_id: EntityId,
    pub root_target_id: Option<EntityId>,
    pub source_id: EntityId,
    pub root_native_id: String,
    pub supported: bool,
    pub capability: NativeDeleteCapability,
    pub reason: Option<String>,
    pub scope_targets: Vec<String>,
    pub scope_digest: String,
    pub control: SessionControlSnapshot,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeleteExecuteInput {
    pub request_id: EntityId,
    pub target_id: EntityId,
    pub scope_targets: Vec<String>,
    pub scope_digest: String,
    pub expected_control_epoch: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeleteExecuteResult {
    pub operation: SessionDeleteRecord,
    pub control: SessionControlSnapshot,
    pub deduplicated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeleteAuditListResult {
    pub items: Vec<DeleteAuditRecord>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MaintenanceRunResult {
    pub pending_purges_checked: u64,
    pub pending_purges_completed: u64,
    pub pending_purges_failed: u64,
    pub transcript_cache_pruned_sessions: u64,
    pub transcript_cache_remaining_bytes: u64,
    pub uploads_reclaimed: u64,
    pub audit_prune: AuditPruneOutcome,
    pub metadata_prune: MetadataPruneOutcome,
    pub audit_warning: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DeleteError {
    #[error("actor is invalid or revoked")]
    InvalidActor,
    #[error("target is invalid for native deletion")]
    InvalidTarget,
    #[error("request parameters are invalid")]
    InvalidRequest,
    #[error("session is controlled by another client or control epoch mismatched")]
    SessionNotControlled,
    #[error("native delete is not supported by this harness")]
    UnsupportedCapability,
    #[error("native delete scope guard is unverified")]
    DeleteScopeUnverified,
    #[error("native delete fixed scope changed before dispatch")]
    DeleteScopeChanged,
    #[error("another delete operation is currently in progress for this session")]
    DeleteInProgress,
    #[error("native delete dispatch outcome is unknown; query status and do not auto-retry")]
    DeleteOutcomeUnknown,
    #[error("request identity conflicts with prior parameters")]
    RequestConflict,
    #[error("request identity has already been retired")]
    RequestRetired,
    #[error("native delete release or transport failed before dispatch")]
    FailedBeforeDispatch,
    #[error("node is stopping")]
    NodeStopping,
    #[error("required lifecycle storage is unavailable")]
    StorageUnavailable,
}

impl DeleteError {
    #[must_use]
    pub const fn as_wire_code(self) -> &'static str {
        match self {
            Self::InvalidActor => "invalid_client",
            Self::InvalidTarget => "invalid_target",
            Self::InvalidRequest => "invalid_request",
            Self::SessionNotControlled => "session_not_controlled",
            Self::UnsupportedCapability => "unsupported_capability",
            Self::DeleteScopeUnverified => "delete_scope_unverified",
            Self::DeleteScopeChanged => "delete_scope_changed",
            Self::DeleteInProgress => "delete_in_progress",
            Self::DeleteOutcomeUnknown => "delete_outcome_unknown",
            Self::RequestConflict => "request_conflict",
            Self::RequestRetired => "request_retired",
            Self::FailedBeforeDispatch => "delete_failed_before_dispatch",
            Self::NodeStopping => "node_stopping",
            Self::StorageUnavailable => "necessary_storage_unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortNativeDeleteOutcome {
    Confirmed { outcome_code: Option<i64> },
    ScopeChangedRejected { code: i64 },
    FailedBeforeDispatch { outcome_code: Option<i64> },
    DispatchUnknown { outcome_code: Option<i64> },
}

pub trait SessionDeletePort: Send + Sync + 'static {
    fn now_millis(&self) -> i64;
    /// # Errors
    /// Returns [`DeleteError::StorageUnavailable`] if ID generation fails.
    fn new_entity_id(&self) -> Result<EntityId, DeleteError>;
    fn session_control(&self) -> Arc<SessionControlCoordinator>;
    fn authenticate_actor<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
    ) -> BoxFuture<'a, Result<ActorContext, DeleteError>>;
    fn resolve_target_root(
        &self,
        target_id: EntityId,
    ) -> BoxFuture<'_, Result<(ResolvedTargetRoot, NativeSessionKey), DeleteError>>;
    fn is_root_slot_active(&self, root: &NativeSessionKey) -> bool;
    fn probe_delete_capability<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
    ) -> BoxFuture<'a, Result<NativeDeleteCapability, DeleteError>>;
    fn list_confirmed_tree_children<'a>(
        &'a self,
        root: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Vec<NativeSessionKey>, DeleteError>>;
    fn begin_or_get_operation(
        &self,
        params: BeginDeleteParams,
    ) -> BoxFuture<'_, Result<BeginDeleteOperation, RegistryError>>;
    fn query_delete_status(
        &self,
        operation_id: Option<EntityId>,
        request_id: Option<EntityId>,
        target_id: Option<EntityId>,
        actor_id: EntityId,
    ) -> BoxFuture<'_, Result<Option<SessionDeleteRecord>, RegistryError>>;
    fn mark_coordinating(
        &self,
        operation_id: EntityId,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn mark_failed_before_dispatch(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn mark_scope_changed_rejected(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn mark_dispatching(
        &self,
        operation_id: EntityId,
        dispatched_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn mark_native_confirmed(
        &self,
        operation_id: EntityId,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn mark_dispatch_unknown(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>>;
    fn update_snapshot_purge_and_warning<'a>(
        &'a self,
        operation_id: EntityId,
        purge_state: SnapshotPurgeState,
        audit_warning_code: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SessionDeleteRecord, RegistryError>>;
    fn append_delete_audit(
        &self,
        params: AppendDeleteAuditParams,
    ) -> BoxFuture<'_, Result<(), AuditStoreError>>;
    fn list_delete_audits<'a>(
        &'a self,
        target_id: Option<EntityId>,
        limit: u64,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DeleteAuditListResult, RegistryError>>;
    fn cancel_target_uploads(&self, target_id: EntityId) -> usize;
    fn prepare_release_for_delete<'a>(
        &'a self,
        members: &'a [NativeSessionKey],
    ) -> BoxFuture<'a, Result<(), DeleteError>>;
    fn dispatch_native_delete<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
        root: &'a NativeSessionKey,
        scope_targets: &'a [String],
        scope_digest: &'a str,
    ) -> BoxFuture<'a, PortNativeDeleteOutcome>;
    fn purge_snapshots_and_live_views<'a>(
        &'a self,
        keys: &'a [NativeSessionKey],
    ) -> BoxFuture<'a, Result<(), ()>>;
    fn list_pending_snapshot_purges(
        &self,
    ) -> BoxFuture<'_, Result<Vec<SessionDeleteRecord>, RegistryError>>;
    fn enforce_transcript_cache_retention(&self) -> BoxFuture<'_, (u64, u64)>;
    fn reclaim_idle_uploads(&self, max_idle: Duration) -> u64;
    fn run_audit_prune(
        &self,
        now_ms: i64,
    ) -> BoxFuture<'_, Result<AuditPruneOutcome, RegistryError>>;
    fn run_metadata_cleanup(
        &self,
        now_ms: i64,
        retention_ms: i64,
    ) -> BoxFuture<'_, Result<MetadataPruneOutcome, RegistryError>>;
}

pub struct SessionDeleteService<P> {
    port: Arc<P>,
}

impl<P: SessionDeletePort> SessionDeleteService<P> {
    #[must_use]
    pub const fn new(port: Arc<P>) -> Self {
        Self { port }
    }

    /// Inspects current control state, verified delete capability, and confirmed fixed scope for
    /// `target_id` without mutating state or dispatching any delete side effect.
    ///
    /// # Errors
    /// Returns [`DeleteError`] if authentication, target resolution, or capability probe fails.
    pub async fn preview(
        &self,
        actor: &AuthenticatedActor,
        target_id: EntityId,
    ) -> Result<DeletePreviewResult, DeleteError> {
        let _actor_ctx = self.port.authenticate_actor(actor).await?;
        let (resolved, subject_key) = self.port.resolve_target_root(target_id).await?;
        let control =
            self.port
                .session_control()
                .inspect(&resolved.root, target_id, resolved.root_target_id);
        if resolved.root != subject_key {
            return Err(DeleteError::InvalidTarget);
        }

        let capability = self.port.probe_delete_capability(actor, target_id).await?;
        let children = self
            .port
            .list_confirmed_tree_children(&resolved.root)
            .await?;
        let mut scope_targets = Vec::with_capacity(1 + children.len());
        scope_targets.push(resolved.root.native_id().to_owned());
        for child in &children {
            scope_targets.push(child.native_id().to_owned());
        }
        let scope_targets = normalize_scope_targets(&scope_targets);
        let scope_digest = compute_scope_digest(
            resolved.root.source().0,
            resolved.root.native_id(),
            &scope_targets,
        );
        let (supported, reason) = match capability {
            NativeDeleteCapability::VerifiedFixedScope => (true, None),
            NativeDeleteCapability::UnverifiedScope => (
                false,
                Some(
                    "native harness did not advertise a verified fixed-scope delete guard"
                        .to_owned(),
                ),
            ),
            NativeDeleteCapability::Unsupported => (
                false,
                Some("native harness does not support session deletion".to_owned()),
            ),
        };

        Ok(DeletePreviewResult {
            target_id,
            root_target_id: resolved.root_target_id,
            source_id: resolved.root.source().0,
            root_native_id: resolved.root.native_id().to_owned(),
            supported,
            capability,
            reason,
            scope_targets,
            scope_digest,
            control,
        })
    }

    /// Executes verified fixed-scope deletion under controller lock, idempotency tombstones,
    /// release gates, and non-retrying unknown-outcome semantics.
    ///
    /// # Errors
    /// Returns [`DeleteError`] when authorization, capability, fixed-scope check, release, or
    /// native dispatch rejects or becomes unknown.
    #[expect(
        clippy::too_many_lines,
        reason = "Lifecycle execute sequence enforces linear durability, control freeze, and non-retrying dispatch barriers"
    )]
    pub async fn execute(
        &self,
        actor: &AuthenticatedActor,
        input: DeleteExecuteInput,
    ) -> Result<DeleteExecuteResult, DeleteError> {
        let actor_ctx = self.port.authenticate_actor(actor).await?;
        let (resolved, subject_key) = self.port.resolve_target_root(input.target_id).await?;
        if resolved.root != subject_key {
            return Err(DeleteError::InvalidTarget);
        }

        let normalized_input_targets = normalize_scope_targets(&input.scope_targets);
        let request_digest = compute_request_digest(
            input.target_id,
            &input.scope_digest,
            input.expected_control_epoch,
        );

        // 1. Pre-check existing operation before grabbing freeze so converged idempotent retries
        // return stored facts even after controller release.
        if let Some(existing) = self
            .port
            .query_delete_status(None, Some(input.request_id), None, actor_ctx.client_id)
            .await
            .map_err(registry_to_delete_error)?
        {
            if existing.request_digest != request_digest
                || existing.scope_digest != input.scope_digest
            {
                return Err(DeleteError::RequestConflict);
            }
            let control = self.port.session_control().inspect(
                &resolved.root,
                input.target_id,
                resolved.root_target_id,
            );
            return match existing.phase {
                SessionDeletePhase::NativeConfirmed => Ok(DeleteExecuteResult {
                    operation: existing,
                    control,
                    deduplicated: true,
                }),
                SessionDeletePhase::DispatchUnknown => Err(DeleteError::DeleteOutcomeUnknown),
                SessionDeletePhase::ScopeChangedRejected => Err(DeleteError::DeleteScopeChanged),
                SessionDeletePhase::FailedBeforeDispatch => Err(DeleteError::FailedBeforeDispatch),
                SessionDeletePhase::Accepted
                | SessionDeletePhase::Coordinating
                | SessionDeletePhase::Dispatching => Err(DeleteError::DeleteInProgress),
            };
        }

        // 2. Acquire exclusive controller freeze before writing a durable operation row.
        let operation_id = self.port.new_entity_id()?;
        let active_slot = self.port.is_root_slot_active(&resolved.root);
        let mut control = self
            .port
            .session_control()
            .begin_delete_freeze(
                &resolved.root,
                actor_ctx.client_id,
                operation_id,
                resolved.root_target_id,
                active_slot,
                input.expected_control_epoch,
            )
            .map_err(control_to_delete_error)?;

        let accepted_at_ms = self.port.now_millis();
        let begin_res = self
            .port
            .begin_or_get_operation(BeginDeleteParams {
                actor: actor_ctx,
                request_id: input.request_id,
                operation_id,
                source_id: resolved.root.source().0,
                root_target_id: resolved.root_target_id,
                root_native_id: resolved.root.native_id().to_owned(),
                scope_targets: normalized_input_targets.clone(),
                scope_digest: input.scope_digest.clone(),
                request_digest: request_digest.clone(),
                control_epoch_checked: control.control_epoch,
                accepted_at_ms,
            })
            .await;

        let op_record = match begin_res {
            Ok(BeginDeleteOperation::Created(record)) => record,
            Ok(BeginDeleteOperation::Existing(existing)) => {
                self.port
                    .session_control()
                    .abort_delete_freeze(&resolved.root, operation_id);
                return match existing.phase {
                    SessionDeletePhase::NativeConfirmed => Ok(DeleteExecuteResult {
                        operation: existing,
                        control,
                        deduplicated: true,
                    }),
                    SessionDeletePhase::DispatchUnknown => Err(DeleteError::DeleteOutcomeUnknown),
                    SessionDeletePhase::ScopeChangedRejected => {
                        Err(DeleteError::DeleteScopeChanged)
                    }
                    SessionDeletePhase::FailedBeforeDispatch => {
                        Err(DeleteError::FailedBeforeDispatch)
                    }
                    _ => Err(DeleteError::DeleteInProgress),
                };
            }
            Err(err) => {
                self.port
                    .session_control()
                    .abort_delete_freeze(&resolved.root, operation_id);
                return Err(registry_to_delete_error(err));
            }
        };

        // 3. Verify capability on live or initialized source BEFORE fixed-scope check so
        // unsupported / unverified sources never masquerade as scope mismatches.
        let capability = match self
            .port
            .probe_delete_capability(actor, input.target_id)
            .await
        {
            Ok(cap) => cap,
            Err(err) => {
                self.abort_before_dispatch(&resolved, &op_record, None, "failed_before_dispatch")
                    .await;
                return Err(err);
            }
        };
        match capability {
            NativeDeleteCapability::VerifiedFixedScope => {}
            NativeDeleteCapability::Unsupported => {
                self.abort_before_dispatch(&resolved, &op_record, None, "unsupported_capability")
                    .await;
                return Err(DeleteError::UnsupportedCapability);
            }
            NativeDeleteCapability::UnverifiedScope => {
                self.abort_before_dispatch(&resolved, &op_record, None, "delete_scope_unverified")
                    .await;
                return Err(DeleteError::DeleteScopeUnverified);
            }
        }

        // 4. Re-verify fixed scope before local release / dispatch.
        let children = match self.port.list_confirmed_tree_children(&resolved.root).await {
            Ok(c) => c,
            Err(err) => {
                self.abort_before_dispatch(&resolved, &op_record, None, "failed_before_dispatch")
                    .await;
                return Err(err);
            }
        };
        let mut current_keys = Vec::with_capacity(1 + children.len());
        current_keys.push(resolved.root.clone());
        current_keys.extend(children);
        let current_target_names: Vec<String> = current_keys
            .iter()
            .map(|k| k.native_id().to_owned())
            .collect();
        let current_target_names = normalize_scope_targets(&current_target_names);
        let current_digest = compute_scope_digest(
            resolved.root.source().0,
            resolved.root.native_id(),
            &current_target_names,
        );
        if current_digest != input.scope_digest || current_target_names != normalized_input_targets
        {
            let done_ms = self.port.now_millis();
            let _ = self
                .port
                .mark_scope_changed_rejected(op_record.operation_id, None, done_ms)
                .await;
            let _ = self
                .record_delete_audit(&op_record, "scope_changed_rejected", done_ms)
                .await;
            self.port
                .session_control()
                .abort_delete_freeze(&resolved.root, op_record.operation_id);
            return Err(DeleteError::DeleteScopeChanged);
        }

        // 5. Coordinate local uploads and native resource release.
        if let Err(err) = self.port.mark_coordinating(op_record.operation_id).await {
            self.port
                .session_control()
                .abort_delete_freeze(&resolved.root, op_record.operation_id);
            return Err(registry_to_delete_error(err));
        }
        let _ = self.port.cancel_target_uploads(input.target_id);
        if let Err(_err) = self.port.prepare_release_for_delete(&current_keys).await {
            self.abort_before_dispatch(&resolved, &op_record, None, "failed_before_dispatch")
                .await;
            return Err(DeleteError::FailedBeforeDispatch);
        }

        // 6. Durable dispatching barrier: commit `phase = 'dispatching'` BEFORE sending `session/delete`.
        let dispatched_ms = self.port.now_millis();
        if let Err(err) = self
            .port
            .mark_dispatching(op_record.operation_id, dispatched_ms)
            .await
        {
            self.port
                .session_control()
                .abort_delete_freeze(&resolved.root, op_record.operation_id);
            return Err(registry_to_delete_error(err));
        }

        // 7. Wire dispatch (never automatically retried past this point).
        match self
            .port
            .dispatch_native_delete(
                actor,
                input.target_id,
                &resolved.root,
                &normalized_input_targets,
                &input.scope_digest,
            )
            .await
        {
            PortNativeDeleteOutcome::Confirmed { .. } => {
                let completed_ms = self.port.now_millis();
                let mut record = match self
                    .port
                    .mark_native_confirmed(op_record.operation_id, completed_ms)
                    .await
                {
                    Ok(rec) => rec,
                    Err(err) => {
                        // Do NOT re-dispatch `session/delete`; best-effort purge cached views and
                        // release control freeze while keeping `dispatching` row as non-retryable barrier.
                        let _ = self
                            .port
                            .purge_snapshots_and_live_views(&current_keys)
                            .await;
                        self.port
                            .session_control()
                            .complete_delete_freeze(&resolved.root, op_record.operation_id);
                        return Err(registry_to_delete_error(err));
                    }
                };

                let purge_state = if self
                    .port
                    .purge_snapshots_and_live_views(&current_keys)
                    .await
                    .is_ok()
                {
                    SnapshotPurgeState::Completed
                } else {
                    SnapshotPurgeState::FailedPendingRetry
                };
                self.port
                    .session_control()
                    .complete_delete_freeze(&resolved.root, op_record.operation_id);
                control = self.port.session_control().inspect(
                    &resolved.root,
                    input.target_id,
                    resolved.root_target_id,
                );

                let audit_warning = match self
                    .record_delete_audit(&op_record, "native_confirmed", completed_ms)
                    .await
                {
                    Ok(()) => None,
                    Err(_) => Some("audit_storage_constrained"),
                };
                if let Ok(updated) = self
                    .port
                    .update_snapshot_purge_and_warning(
                        op_record.operation_id,
                        purge_state,
                        audit_warning,
                    )
                    .await
                {
                    record = updated;
                } else {
                    record.snapshot_purge_state = purge_state;
                    record.audit_warning_code = audit_warning.map(str::to_owned);
                }

                Ok(DeleteExecuteResult {
                    operation: record,
                    control,
                    deduplicated: false,
                })
            }
            PortNativeDeleteOutcome::ScopeChangedRejected { code } => {
                let completed_ms = self.port.now_millis();
                let _ = self
                    .port
                    .mark_scope_changed_rejected(op_record.operation_id, Some(code), completed_ms)
                    .await;
                let _ = self
                    .record_delete_audit(&op_record, "scope_changed_rejected", completed_ms)
                    .await;
                self.port
                    .session_control()
                    .abort_delete_freeze(&resolved.root, op_record.operation_id);
                Err(DeleteError::DeleteScopeChanged)
            }
            PortNativeDeleteOutcome::FailedBeforeDispatch { outcome_code } => {
                self.abort_before_dispatch(
                    &resolved,
                    &op_record,
                    outcome_code,
                    "failed_before_dispatch",
                )
                .await;
                Err(DeleteError::FailedBeforeDispatch)
            }
            PortNativeDeleteOutcome::DispatchUnknown { outcome_code } => {
                let completed_ms = self.port.now_millis();
                let _ = self
                    .port
                    .mark_dispatch_unknown(op_record.operation_id, outcome_code, completed_ms)
                    .await;
                let _ = self
                    .record_delete_audit(&op_record, "dispatch_unknown", completed_ms)
                    .await;
                self.port
                    .session_control()
                    .abort_delete_freeze(&resolved.root, op_record.operation_id);
                Err(DeleteError::DeleteOutcomeUnknown)
            }
        }
    }

    /// Queries persisted non-body delete operation status by `operation_id`, `request_id`, or `target_id`.
    ///
    /// # Errors
    /// Returns [`DeleteError`] on invalid actor, missing filter, or unavailable storage.
    pub async fn status(
        &self,
        actor: &AuthenticatedActor,
        operation_id: Option<EntityId>,
        request_id: Option<EntityId>,
        target_id: Option<EntityId>,
    ) -> Result<Option<SessionDeleteRecord>, DeleteError> {
        let actor_ctx = self.port.authenticate_actor(actor).await?;
        self.port
            .query_delete_status(operation_id, request_id, target_id, actor_ctx.client_id)
            .await
            .map_err(registry_to_delete_error)
    }

    /// Lists paginated minimal non-body delete audit records.
    ///
    /// # Errors
    /// Returns [`DeleteError`] on invalid actor, malformed cursor, or unavailable storage.
    pub async fn audit_list(
        &self,
        actor: &AuthenticatedActor,
        target_id: Option<EntityId>,
        limit: u64,
        cursor: Option<&str>,
    ) -> Result<DeleteAuditListResult, DeleteError> {
        let _actor_ctx = self.port.authenticate_actor(actor).await?;
        self.port
            .list_delete_audits(target_id, limit, cursor)
            .await
            .map_err(registry_to_delete_error)
    }

    /// Runs lifecycle maintenance across the requested scope (`all`, `metadata`, `uploads`, or
    /// `transcript_cache`), including retry of pending snapshot purges.
    ///
    /// # Errors
    /// Returns [`DeleteError`] when actor verification fails or metadata maintenance storage fails.
    pub async fn run_maintenance(
        &self,
        actor: Option<&AuthenticatedActor>,
        scope: MaintenanceScope,
    ) -> Result<MaintenanceRunResult, DeleteError> {
        if let Some(actor) = actor {
            let _ = self.port.authenticate_actor(actor).await?;
        }
        let mut out = MaintenanceRunResult::default();
        let now_ms = self.port.now_millis();

        if matches!(
            scope,
            MaintenanceScope::All | MaintenanceScope::TranscriptCache
        ) {
            if let Ok(pending) = self.port.list_pending_snapshot_purges().await {
                for op in pending {
                    out.pending_purges_checked += 1;
                    let mut keys = Vec::with_capacity(op.scope_targets.len().max(1));
                    for native_id in &op.scope_targets {
                        if let Ok(key) =
                            NativeSessionKey::from_config(Some(op.source_id), native_id)
                        {
                            keys.push(key);
                        }
                    }
                    if keys.is_empty()
                        && let Ok(key) =
                            NativeSessionKey::from_config(Some(op.source_id), &op.root_native_id)
                    {
                        keys.push(key);
                    }
                    if self
                        .port
                        .purge_snapshots_and_live_views(&keys)
                        .await
                        .is_ok()
                    {
                        if self
                            .port
                            .update_snapshot_purge_and_warning(
                                op.operation_id,
                                SnapshotPurgeState::Completed,
                                op.audit_warning_code.as_deref(),
                            )
                            .await
                            .is_ok()
                        {
                            out.pending_purges_completed += 1;
                        } else {
                            out.pending_purges_failed += 1;
                        }
                    } else {
                        out.pending_purges_failed += 1;
                    }
                }
            }
            let (pruned, remaining_bytes) = self.port.enforce_transcript_cache_retention().await;
            out.transcript_cache_pruned_sessions = pruned;
            out.transcript_cache_remaining_bytes = remaining_bytes;
        }

        if matches!(scope, MaintenanceScope::All | MaintenanceScope::Uploads) {
            out.uploads_reclaimed = self.port.reclaim_idle_uploads(DEFAULT_IDLE_UPLOAD_TTL);
        }

        if matches!(scope, MaintenanceScope::All | MaintenanceScope::Metadata) {
            let meta = self
                .port
                .run_metadata_cleanup(now_ms, DEFAULT_RETENTION_MS)
                .await
                .map_err(registry_to_delete_error)?;
            out.audit_prune = meta.audit;
            out.metadata_prune = meta;
            if out.audit_prune.audit_constrained {
                out.audit_warning = Some("audit_storage_constrained");
            }
        } else if matches!(scope, MaintenanceScope::All)
            && let Ok(audit) = self.port.run_audit_prune(now_ms).await
        {
            out.audit_prune = audit;
        }

        Ok(out)
    }

    async fn abort_before_dispatch(
        &self,
        resolved: &ResolvedTargetRoot,
        record: &SessionDeleteRecord,
        outcome_code: Option<i64>,
        stage_outcome: &str,
    ) {
        let completed_ms = self.port.now_millis();
        let _ = self
            .port
            .mark_failed_before_dispatch(record.operation_id, outcome_code, completed_ms)
            .await;
        let _ = self
            .record_delete_audit(record, stage_outcome, completed_ms)
            .await;
        self.port
            .session_control()
            .abort_delete_freeze(&resolved.root, record.operation_id);
    }

    async fn record_delete_audit(
        &self,
        record: &SessionDeleteRecord,
        stage_outcome: &str,
        recorded_at_ms: i64,
    ) -> Result<(), AuditStoreError> {
        let Ok(record_id) = self.port.new_entity_id() else {
            return Err(AuditStoreError::Sql);
        };
        let opaque_targets: Vec<String> = record
            .scope_targets
            .iter()
            .map(|id| opaque_target_digest(record.source_id, id))
            .collect();
        self.port
            .append_delete_audit(AppendDeleteAuditParams {
                record_id,
                operation_id: record.operation_id,
                actor_id: record.actor_id,
                source_id: record.source_id,
                root_target_id: record.root_target_id,
                opaque_targets,
                scope_digest: record.scope_digest.clone(),
                request_digest: record.request_digest.clone(),
                stage_outcome: stage_outcome.to_owned(),
                recorded_at_ms,
                retention_hold: stage_outcome == "native_confirmed",
            })
            .await
    }
}

#[must_use]
pub fn normalize_scope_targets(targets: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = targets
        .iter()
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect();
    normalized.sort();
    normalized.dedup();
    normalized
}

#[must_use]
pub fn compute_scope_digest(
    source_id: EntityId,
    root_native_id: &str,
    targets: &[String],
) -> String {
    let mut digest = Sha256::new();
    digest.update(b"acp-remote-delete-scope-v1");
    digest.update(source_id.encode().as_bytes());
    let root_bytes = root_native_id.as_bytes();
    digest.update((root_bytes.len() as u64).to_be_bytes());
    digest.update(root_bytes);
    let normalized = normalize_scope_targets(targets);
    digest.update((normalized.len() as u64).to_be_bytes());
    for target in normalized {
        let bytes = target.as_bytes();
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(bytes);
    }
    hex::encode(digest.finalize())
}

fn compute_request_digest(
    target_id: EntityId,
    scope_digest: &str,
    expected_control_epoch: Option<u64>,
) -> String {
    let mut digest = Sha256::new();
    digest.update(b"acp-remote-delete-request-v1");
    digest.update(target_id.encode().as_bytes());
    digest.update(scope_digest.as_bytes());
    if let Some(epoch) = expected_control_epoch {
        digest.update([1]);
        digest.update(epoch.to_be_bytes());
    } else {
        digest.update([0]);
    }
    hex::encode(digest.finalize())
}

fn opaque_target_digest(source_id: EntityId, native_id: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"acp-remote-delete-opaque-target-v1");
    digest.update(source_id.encode().as_bytes());
    digest.update(native_id.as_bytes());
    let hex_str = hex::encode(digest.finalize());
    format!("sha256:{}", &hex_str[..24])
}

const fn control_to_delete_error(error: ControlError) -> DeleteError {
    match error {
        ControlError::NotControlled => DeleteError::SessionNotControlled,
        ControlError::DeleteInProgress => DeleteError::DeleteInProgress,
        ControlError::RequestConflict => DeleteError::RequestConflict,
    }
}

const fn registry_to_delete_error(error: RegistryError) -> DeleteError {
    match error {
        RegistryError::InvalidActor => DeleteError::InvalidActor,
        RegistryError::InvalidTarget => DeleteError::InvalidTarget,
        RegistryError::InvalidIntent => DeleteError::InvalidRequest,
        RegistryError::SessionNotControlled => DeleteError::SessionNotControlled,
        RegistryError::Conflict | RegistryError::RuntimeAlreadyStarted => {
            DeleteError::RequestConflict
        }
        RegistryError::Retired => DeleteError::RequestRetired,
        RegistryError::NodeStopping | RegistryError::NodeStarting => DeleteError::NodeStopping,
        _ => DeleteError::StorageUnavailable,
    }
}
