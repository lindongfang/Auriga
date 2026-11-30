//! Node assembly facade for verified native session deletion and scheduled data-lifecycle
//! maintenance.
use super::{
    NodeRequestAuthority,
    input_upload::NodeInputUploads,
    native_views::NodeNativeViewsService,
    session_services::{ProductNative, ProductQueue},
};
use crate::{
    access_policy::AuthenticatedActor,
    application::{
        delete_session::{
            BoxFuture, DeleteAuditListResult, DeleteError, DeleteExecuteInput, DeleteExecuteResult,
            DeletePreviewResult, MaintenanceRunResult, MaintenanceScope, PortNativeDeleteOutcome,
            ResolvedTargetRoot, SessionDeletePort, SessionDeleteService,
        },
        native_dispatch::session_delete::NativeDeleteDispatchOutcome,
        request_registry::{NodeClock, RegistryDeadline, SystemNodeClock, random_id},
        session_control::SessionControlCoordinator,
        shared_views::budget::ReadReason,
    },
    domain::{
        ActorContext, EntityId,
        management_audit::AuditStoreError,
        native::NativeSessionKey,
        native_dispatch::{DispatchError, NativeDeleteCapability, NativeProtocolFailure},
        request_registry::RegistryError,
    },
    session_storage::{
        data_lifecycle::{
            AppendDeleteAuditParams, BeginDeleteOperation, BeginDeleteParams, SessionDeletePhase,
            SessionDeleteRecord, SnapshotPurgeState, SqliteDataLifecycle,
        },
        data_lifecycle_cleanup::{AuditPruneOutcome, MetadataPruneOutcome},
    },
    transcript_cache::TranscriptCacheCoordinator,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;
use tokio::time::Instant;

const DELETE_DB_DEADLINE: Duration = Duration::from_secs(30);
const MAINTENANCE_INTERVAL: Duration = Duration::from_hours(6);

fn db_deadline() -> RegistryDeadline {
    RegistryDeadline::new(Instant::now() + DELETE_DB_DEADLINE)
}

const fn dispatch_error_to_delete_error(error: DispatchError) -> DeleteError {
    match error {
        DispatchError::InvalidTarget => DeleteError::InvalidTarget,
        DispatchError::InvalidScope
        | DispatchError::InvalidSource
        | DispatchError::InvalidResource
        | DispatchError::InvalidConfiguration => DeleteError::InvalidRequest,
        DispatchError::NodeStopping | DispatchError::Stopped => DeleteError::NodeStopping,
        DispatchError::StorageUnavailable
        | DispatchError::CommitUnconfirmed
        | DispatchError::SqlCloseUnconfirmed { .. }
        | DispatchError::CorruptState => DeleteError::StorageUnavailable,
        DispatchError::Conflict => DeleteError::RequestConflict,
        DispatchError::ProtocolFault(NativeProtocolFailure::UnsupportedCapability) => {
            DeleteError::DeleteScopeUnverified
        }
        _ => DeleteError::FailedBeforeDispatch,
    }
}

const fn registry_error_to_delete_error(error: RegistryError) -> DeleteError {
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

pub struct NodeDeletePort {
    queue: ProductQueue,
    native: ProductNative,
    views: NodeNativeViewsService,
    uploads: Arc<NodeInputUploads>,
    release_authority: NodeRequestAuthority,
    transcript_cache: Arc<TranscriptCacheCoordinator>,
    data_lifecycle: SqliteDataLifecycle,
    clock: SystemNodeClock,
}

impl SessionDeletePort for NodeDeletePort {
    fn now_millis(&self) -> i64 {
        self.clock.unix_millis()
    }

    fn new_entity_id(&self) -> Result<EntityId, DeleteError> {
        random_id().map_err(|_| DeleteError::StorageUnavailable)
    }

    fn session_control(&self) -> Arc<SessionControlCoordinator> {
        Arc::clone(self.release_authority.session_control())
    }

    fn authenticate_actor<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
    ) -> BoxFuture<'a, Result<ActorContext, DeleteError>> {
        Box::pin(async move {
            self.release_authority
                .current(actor)
                .await
                .map_err(registry_error_to_delete_error)
        })
    }

    fn resolve_target_root(
        &self,
        target_id: EntityId,
    ) -> BoxFuture<'_, Result<(ResolvedTargetRoot, NativeSessionKey), DeleteError>> {
        Box::pin(async move {
            let resolved = self
                .release_authority
                .resolve_control_root(target_id)
                .await
                .map_err(registry_error_to_delete_error)?;
            let subject_key = self
                .release_authority
                .registry()
                .resolve_native_target(target_id)
                .await
                .map_err(registry_error_to_delete_error)?;
            Ok((
                ResolvedTargetRoot {
                    root: resolved.root,
                    root_target_id: resolved.root_target_id,
                },
                subject_key,
            ))
        })
    }

    fn is_root_slot_active(&self, root: &NativeSessionKey) -> bool {
        self.native.is_session_slot_active(root)
    }

    fn probe_delete_capability<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
    ) -> BoxFuture<'a, Result<NativeDeleteCapability, DeleteError>> {
        Box::pin(async move {
            let proof = self
                .queue
                .prepare_native_read(actor, target_id, ReadReason::ExplicitRefresh)
                .await
                .map_err(registry_error_to_delete_error)?;
            let caps = self
                .native
                .probe_delete_capability(proof)
                .await
                .map_err(dispatch_error_to_delete_error)?;
            Ok(caps.delete_capability())
        })
    }

    fn list_confirmed_tree_children<'a>(
        &'a self,
        root: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Vec<NativeSessionKey>, DeleteError>> {
        Box::pin(async move {
            self.native
                .list_confirmed_tree_children(root)
                .await
                .map_err(dispatch_error_to_delete_error)
        })
    }

    fn begin_or_get_operation(
        &self,
        params: BeginDeleteParams,
    ) -> BoxFuture<'_, Result<BeginDeleteOperation, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .begin_or_get_operation(params, &db_deadline())
                .await
        })
    }

    fn query_delete_status(
        &self,
        operation_id: Option<EntityId>,
        request_id: Option<EntityId>,
        target_id: Option<EntityId>,
        actor_id: EntityId,
    ) -> BoxFuture<'_, Result<Option<SessionDeleteRecord>, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .query_delete_status(operation_id, request_id, target_id, actor_id)
                .await
        })
    }

    fn mark_coordinating(
        &self,
        operation_id: EntityId,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_coordinating(operation_id, &db_deadline())
                .await
        })
    }

    fn mark_failed_before_dispatch(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_failed_before_dispatch(
                    operation_id,
                    SessionDeletePhase::FailedBeforeDispatch,
                    outcome_code,
                    completed_at_ms,
                    &db_deadline(),
                )
                .await
        })
    }

    fn mark_scope_changed_rejected(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_failed_before_dispatch(
                    operation_id,
                    SessionDeletePhase::ScopeChangedRejected,
                    outcome_code,
                    completed_at_ms,
                    &db_deadline(),
                )
                .await
        })
    }

    fn mark_dispatching(
        &self,
        operation_id: EntityId,
        dispatched_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_dispatching(operation_id, dispatched_at_ms, &db_deadline())
                .await
        })
    }

    fn mark_native_confirmed(
        &self,
        operation_id: EntityId,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_native_confirmed(operation_id, completed_at_ms, &db_deadline())
                .await
        })
    }

    fn mark_dispatch_unknown(
        &self,
        operation_id: EntityId,
        outcome_code: Option<i64>,
        completed_at_ms: i64,
    ) -> BoxFuture<'_, Result<SessionDeleteRecord, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .mark_dispatch_unknown(operation_id, outcome_code, completed_at_ms, &db_deadline())
                .await
        })
    }

    fn update_snapshot_purge_and_warning<'a>(
        &'a self,
        operation_id: EntityId,
        purge_state: SnapshotPurgeState,
        audit_warning_code: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SessionDeleteRecord, RegistryError>> {
        let warning = audit_warning_code.map(str::to_owned);
        Box::pin(async move {
            self.data_lifecycle
                .update_snapshot_purge_and_warning(
                    operation_id,
                    purge_state,
                    warning,
                    &db_deadline(),
                )
                .await
        })
    }

    fn append_delete_audit(
        &self,
        params: AppendDeleteAuditParams,
    ) -> BoxFuture<'_, Result<(), AuditStoreError>> {
        Box::pin(async move {
            self.data_lifecycle
                .append_delete_audit(params, &db_deadline())
                .await
                .map(|_| ())
        })
    }

    fn list_delete_audits<'a>(
        &'a self,
        target_id: Option<EntityId>,
        limit: u64,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DeleteAuditListResult, RegistryError>> {
        Box::pin(async move {
            let (items, next_cursor) = self
                .data_lifecycle
                .list_delete_audits(target_id, limit, cursor)
                .await?;
            Ok(DeleteAuditListResult { items, next_cursor })
        })
    }

    fn cancel_target_uploads(&self, target_id: EntityId) -> usize {
        self.uploads.cancel_uploads_for_target(target_id)
    }

    fn prepare_release_for_delete<'a>(
        &'a self,
        members: &'a [NativeSessionKey],
    ) -> BoxFuture<'a, Result<(), DeleteError>> {
        Box::pin(async move {
            self.native
                .prepare_release_for_delete(members)
                .await
                .map_err(dispatch_error_to_delete_error)
        })
    }

    fn dispatch_native_delete<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
        root: &'a NativeSessionKey,
        scope_targets: &'a [String],
        scope_digest: &'a str,
    ) -> BoxFuture<'a, PortNativeDeleteOutcome> {
        Box::pin(async move {
            let Ok(proof) = self
                .queue
                .prepare_native_read(actor, target_id, ReadReason::ExplicitRefresh)
                .await
            else {
                return PortNativeDeleteOutcome::FailedBeforeDispatch { outcome_code: None };
            };
            match self
                .native
                .dispatch_native_delete(proof, root, scope_targets, scope_digest)
                .await
            {
                NativeDeleteDispatchOutcome::Confirmed { outcome_code } => {
                    PortNativeDeleteOutcome::Confirmed { outcome_code }
                }
                NativeDeleteDispatchOutcome::ScopeChangedRejected { code } => {
                    PortNativeDeleteOutcome::ScopeChangedRejected { code }
                }
                NativeDeleteDispatchOutcome::FailedBeforeDispatch { code, .. } => {
                    PortNativeDeleteOutcome::FailedBeforeDispatch { outcome_code: code }
                }
                NativeDeleteDispatchOutcome::DispatchUnknown { .. } => {
                    PortNativeDeleteOutcome::DispatchUnknown { outcome_code: None }
                }
            }
        })
    }

    fn purge_snapshots_and_live_views<'a>(
        &'a self,
        keys: &'a [NativeSessionKey],
    ) -> BoxFuture<'a, Result<(), ()>> {
        Box::pin(async move {
            #[cfg(test)]
            if self.data_lifecycle.take_snapshot_purge_fault() {
                return Err(());
            }
            let mut failed = false;
            for key in keys {
                if self.views.purge_deleted_native_session(key).await.is_err() {
                    failed = true;
                }
            }
            if failed { Err(()) } else { Ok(()) }
        })
    }

    fn list_pending_snapshot_purges(
        &self,
    ) -> BoxFuture<'_, Result<Vec<SessionDeleteRecord>, RegistryError>> {
        Box::pin(async move { self.data_lifecycle.list_pending_snapshot_purges().await })
    }

    fn enforce_transcript_cache_retention(&self) -> BoxFuture<'_, (u64, u64)> {
        Box::pin(async move {
            self.transcript_cache
                .store()
                .enforce_retention_and_budget(None)
                .await
                .map_or((0, 0), |report| {
                    (
                        u64::try_from(report.expired_sessions + report.lru_evicted_sessions)
                            .unwrap_or(u64::MAX),
                        report.remaining_bytes,
                    )
                })
        })
    }

    fn reclaim_idle_uploads(&self, max_idle: Duration) -> u64 {
        u64::try_from(self.uploads.reclaim_idle_uploads(max_idle)).unwrap_or(u64::MAX)
    }

    fn run_audit_prune(
        &self,
        now_ms: i64,
    ) -> BoxFuture<'_, Result<AuditPruneOutcome, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .run_audit_prune(now_ms, &db_deadline())
                .await
        })
    }

    fn run_metadata_cleanup(
        &self,
        now_ms: i64,
        retention_ms: i64,
    ) -> BoxFuture<'_, Result<MetadataPruneOutcome, RegistryError>> {
        Box::pin(async move {
            self.data_lifecycle
                .run_metadata_cleanup(now_ms, retention_ms, &db_deadline())
                .await
        })
    }
}

pub struct NodeSessionDeleteService {
    service: Arc<SessionDeleteService<NodeDeletePort>>,
    data_lifecycle: SqliteDataLifecycle,
    stop_tx: watch::Sender<bool>,
    maintenance_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl NodeSessionDeleteService {
    pub(super) fn start(
        queue: ProductQueue,
        native: ProductNative,
        views: NodeNativeViewsService,
        uploads: Arc<NodeInputUploads>,
        release_authority: NodeRequestAuthority,
        transcript_cache: Arc<TranscriptCacheCoordinator>,
        data_lifecycle: SqliteDataLifecycle,
    ) -> Arc<Self> {
        let port = Arc::new(NodeDeletePort {
            queue,
            native,
            views,
            uploads,
            release_authority,
            transcript_cache,
            data_lifecycle: data_lifecycle.clone(),
            clock: SystemNodeClock,
        });
        let service = Arc::new(SessionDeleteService::new(port));
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let svc_bg = Arc::clone(&service);
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(MAINTENANCE_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Skip immediate first tick at startup since store retention already runs synchronously.
            ticker.tick().await;
            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        let _ = svc_bg.run_maintenance(None, MaintenanceScope::All).await;
                    }
                }
            }
        });
        Arc::new(Self {
            service,
            data_lifecycle,
            stop_tx,
            maintenance_task: Mutex::new(Some(handle)),
        })
    }

    pub(crate) fn seal(&self) {
        let _ = self.stop_tx.send(true);
    }

    pub(crate) async fn shutdown(&self) {
        let _ = self.stop_tx.send(true);
        let handle = self
            .maintenance_task
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.await;
        }
    }

    #[cfg(test)]
    pub(crate) const fn data_lifecycle(&self) -> &SqliteDataLifecycle {
        &self.data_lifecycle
    }

    pub(crate) async fn preview(
        &self,
        actor: &AuthenticatedActor,
        target_id: EntityId,
    ) -> Result<DeletePreviewResult, DeleteError> {
        self.service.preview(actor, target_id).await
    }

    pub(crate) async fn execute(
        &self,
        actor: &AuthenticatedActor,
        input: DeleteExecuteInput,
    ) -> Result<DeleteExecuteResult, DeleteError> {
        self.service.execute(actor, input).await
    }

    pub(crate) async fn status(
        &self,
        actor: &AuthenticatedActor,
        operation_id: Option<EntityId>,
        request_id: Option<EntityId>,
        target_id: Option<EntityId>,
    ) -> Result<Option<SessionDeleteRecord>, DeleteError> {
        self.service
            .status(actor, operation_id, request_id, target_id)
            .await
    }

    pub(crate) async fn audit_list(
        &self,
        actor: &AuthenticatedActor,
        target_id: Option<EntityId>,
        limit: u64,
        cursor: Option<&str>,
    ) -> Result<DeleteAuditListResult, DeleteError> {
        self.service
            .audit_list(actor, target_id, limit, cursor)
            .await
    }

    pub(crate) async fn run_maintenance(
        &self,
        actor: Option<&AuthenticatedActor>,
        scope: MaintenanceScope,
    ) -> Result<MaintenanceRunResult, DeleteError> {
        self.service.run_maintenance(actor, scope).await
    }
}
