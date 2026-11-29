//! Node assembly facade for explicit native session import (`session.import`).
#![allow(
    clippy::significant_drop_tightening,
    reason = "Explicit lock ordering mirrors node session service facades"
)]
use super::{
    NodeRequestAuthority,
    catalog::NodeCatalogCore,
    native_views::NodeNativeViewsService,
    session_services::{ProductNative, ProductQueue},
};
use crate::{
    access_policy::AuthenticatedActor,
    application::{
        import_session::{
            BoxFuture, ImportSyncOutcome, SessionImportCoordinator, SessionImportError,
            SessionImportOutcome, SessionImportPort,
        },
        native_dispatch::{
            SessionTreePath, SourceReadSelectionProof, session_import::ImportEnsureOutcome,
        },
        request_registry::{NodeClock, RegistryDeadline, RegistryOwnerScope, SystemNodeClock},
        session_control::SessionControlCoordinator,
        shared_views::budget::ReadReason,
    },
    domain::{
        ActorContext, EntityId,
        native::NativeSessionKey,
        native_catalog::{CatalogError, CatalogFailure, ProductTargetRecord},
        native_dispatch::{DispatchError, NativeSourceCapabilities},
        request_registry::RegistryError,
        source_sessions::SourceLaunchSelection,
    },
    session_storage::SqliteNodeConfiguration,
};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

const IMPORT_DEADLINE: Duration = Duration::from_secs(30);

fn import_deadline() -> RegistryDeadline {
    RegistryDeadline::new(Instant::now() + IMPORT_DEADLINE)
}

const fn catalog_failure_to_import_error(failure: &CatalogFailure) -> SessionImportError {
    match failure.kind() {
        CatalogError::InvalidActor => SessionImportError::InvalidActor,
        CatalogError::InvalidSource
        | CatalogError::InvalidTarget
        | CatalogError::InvalidConfiguration
        | CatalogError::UnknownRequest => SessionImportError::InvalidSelection,
        CatalogError::Conflict => SessionImportError::RequestConflict,
        CatalogError::CommitUnconfirmed | CatalogError::SqlCloseUnconfirmed { .. } => {
            SessionImportError::CommitUnconfirmed
        }
        CatalogError::NodeStopping | CatalogError::Cancelled => SessionImportError::NodeStopping,
        CatalogError::StorageUnavailable
        | CatalogError::CorruptState
        | CatalogError::RandomUnavailable
        | CatalogError::Allocation
        | CatalogError::ProtectionUnavailable => SessionImportError::StorageUnavailable,
    }
}

const fn registry_error_to_import_error(error: RegistryError) -> SessionImportError {
    match error {
        RegistryError::InvalidActor => SessionImportError::InvalidActor,
        RegistryError::InvalidTarget | RegistryError::InvalidIntent => {
            SessionImportError::InvalidSelection
        }
        RegistryError::Conflict | RegistryError::RuntimeAlreadyStarted => {
            SessionImportError::RequestConflict
        }
        RegistryError::SessionTreeUnverified => SessionImportError::SessionTreeUnverified,
        RegistryError::NodeStopping | RegistryError::NodeStarting => {
            SessionImportError::NodeStopping
        }
        RegistryError::CommitUnconfirmed => SessionImportError::CommitUnconfirmed,
        _ => SessionImportError::StorageUnavailable,
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportTestFault {
    FailReplaySync,
    FailRollback,
}

#[cfg(test)]
#[derive(Default)]
struct PerNodeImportFaults {
    queue: std::sync::Mutex<std::collections::VecDeque<ImportTestFault>>,
}

#[cfg(test)]
impl PerNodeImportFaults {
    fn arm(&self, fault: ImportTestFault) {
        if let Ok(mut guard) = self.queue.lock() {
            guard.push_back(fault);
        }
    }

    fn take(&self, expected: ImportTestFault) -> bool {
        let Ok(mut guard) = self.queue.lock() else {
            return false;
        };
        if guard.front().copied() == Some(expected) {
            guard.pop_front();
            true
        } else {
            false
        }
    }
}

pub struct NodeImportPort {
    catalog: Arc<NodeCatalogCore<SqliteNodeConfiguration>>,
    queue: ProductQueue,
    native: ProductNative,
    views: NodeNativeViewsService,
    release_authority: NodeRequestAuthority,
    scope: RegistryOwnerScope,
    #[cfg(test)]
    test_faults: PerNodeImportFaults,
}

impl SessionImportPort for NodeImportPort {
    type Actor = AuthenticatedActor;

    fn authenticate_actor<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
    ) -> BoxFuture<'a, Result<ActorContext, SessionImportError>> {
        Box::pin(async move {
            self.release_authority
                .current(actor)
                .await
                .map_err(registry_error_to_import_error)
        })
    }

    fn validate_source_selection<'a>(
        &'a self,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<(), SessionImportError>> {
        Box::pin(async move {
            let proof = SourceReadSelectionProof::mint(
                self.scope.clone(),
                selection.clone(),
                native_session_id,
            )
            .map_err(|_| SessionImportError::InvalidSelection)?;
            self.native
                .validate_source_selection(&proof)
                .await
                .map_err(|error| match error {
                    DispatchError::NodeStopping | DispatchError::Stopped => {
                        SessionImportError::NodeStopping
                    }
                    _ => SessionImportError::InvalidSelection,
                })
        })
    }

    fn flush_source_tree_observations(
        &self,
        source_id: EntityId,
    ) -> BoxFuture<'_, Result<(), SessionImportError>> {
        Box::pin(async move {
            self.native
                .flush_source_tree_observations(source_id)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn raw_session_parent<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Option<NativeSessionKey>, SessionImportError>> {
        Box::pin(async move {
            self.native
                .raw_session_parent(key)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn resolve_session_tree<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<SessionTreePath, SessionImportError>> {
        Box::pin(async move {
            self.native
                .resolve_session_tree(key)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn lookup_target_by_native<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Option<EntityId>, SessionImportError>> {
        Box::pin(async move {
            self.native
                .lookup_target_by_native(key)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn probe_source_capabilities<'a>(
        &'a self,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<NativeSourceCapabilities, SessionImportError>> {
        Box::pin(async move {
            let proof = SourceReadSelectionProof::mint(
                self.scope.clone(),
                selection.clone(),
                native_session_id,
            )
            .map_err(|_| SessionImportError::InvalidSelection)?;
            self.native
                .probe_source_capabilities(selection, proof)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn ensure_catalog_target_and_binding<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<ProductTargetRecord, SessionImportError>> {
        Box::pin(async move {
            let deadline = import_deadline();
            let record = self
                .catalog
                .register_target(
                    actor,
                    selection.source,
                    native_session_id,
                    selection.workspace,
                    &deadline,
                )
                .await
                .map_err(|e| catalog_failure_to_import_error(&e))?;
            if record.workspace_id != Some(selection.workspace) {
                return Err(SessionImportError::RequestConflict);
            }
            if record.binding.is_some() {
                return Ok(record);
            }
            let observed = self
                .catalog
                .observe_workspace(
                    actor,
                    record.target_id,
                    selection.source,
                    selection.workspace,
                    &deadline,
                )
                .await
                .map_err(|e| catalog_failure_to_import_error(&e))?;
            let draft = observed
                .bind(
                    selection.harness,
                    selection.profile,
                    selection.launch_path.clone(),
                )
                .map_err(|_| SessionImportError::InvalidSelection)?;
            match self.catalog.register(actor, draft, &deadline).await {
                Ok(request_id) => match self.catalog.apply(actor, request_id, &deadline).await {
                    Ok(_) => {}
                    Err(err) if err.kind() == CatalogError::Conflict => {}
                    Err(err) => return Err(catalog_failure_to_import_error(&err)),
                },
                Err(err) if err.kind() == CatalogError::Conflict => {}
                Err(err) => return Err(catalog_failure_to_import_error(&err)),
            }
            let updated = self
                .catalog
                .register_target(
                    actor,
                    selection.source,
                    native_session_id,
                    selection.workspace,
                    &deadline,
                )
                .await
                .map_err(|e| catalog_failure_to_import_error(&e))?;
            if updated.binding.is_none() || updated.workspace_id != Some(selection.workspace) {
                return Err(SessionImportError::RequestConflict);
            }
            Ok(updated)
        })
    }

    fn record_imported_native_root<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        target_id: EntityId,
        actor_id: EntityId,
        adopted_at_ms: i64,
    ) -> BoxFuture<'a, Result<bool, SessionImportError>> {
        Box::pin(async move {
            self.native
                .record_imported_native_root(key, target_id, actor_id, adopted_at_ms)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn delete_tentative_imported_root<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        target_id: EntityId,
    ) -> BoxFuture<'a, Result<(), SessionImportError>> {
        Box::pin(async move {
            self.native
                .delete_tentative_imported_root(key, target_id)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn is_session_slot_active(&self, key: &NativeSessionKey) -> bool {
        self.native.is_session_slot_active(key)
    }

    fn live_source_capabilities(
        &self,
        selection: &SourceLaunchSelection,
    ) -> Option<NativeSourceCapabilities> {
        self.native.live_source_capabilities(selection)
    }

    fn ensure_imported_target<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
        selection: &'a SourceLaunchSelection,
    ) -> BoxFuture<'a, Result<ImportEnsureOutcome, SessionImportError>> {
        Box::pin(async move {
            let read_proof = self
                .queue
                .prepare_native_read(actor, target_id, ReadReason::ExplicitRefresh)
                .await
                .map_err(registry_error_to_import_error)?;
            self.native
                .ensure_imported_target(read_proof, selection)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn sync_imported_replay<'a>(
        &'a self,
        actor: &'a AuthenticatedActor,
        target_id: EntityId,
        key: &'a NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> BoxFuture<'a, Result<ImportSyncOutcome, SessionImportError>> {
        Box::pin(async move {
            #[cfg(test)]
            if self.test_faults.take(ImportTestFault::FailReplaySync) {
                return Err(SessionImportError::ProtocolFailure);
            }
            self.views
                .sync_imported_replay(actor.clone(), target_id, key.clone(), capabilities)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn rollback_imported_resource<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> BoxFuture<'a, Result<(), SessionImportError>> {
        Box::pin(async move {
            #[cfg(test)]
            if self.test_faults.take(ImportTestFault::FailRollback) {
                return Err(SessionImportError::ImportCleanupUnconfirmed);
            }
            self.native
                .rollback_imported_resource(key, capabilities)
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn trusted_client_display_name(
        &self,
        client_id: EntityId,
    ) -> BoxFuture<'_, Result<String, SessionImportError>> {
        Box::pin(async move {
            self.native
                .trusted_client_display_name(client_id)
                .await
                .map_err(SessionImportError::from)?
                .ok_or(SessionImportError::InvalidActor)
        })
    }

    fn record_import_security_audit<'a>(
        &'a self,
        actor_id: EntityId,
        root: &'a NativeSessionKey,
        outcome_json: String,
        occurred_at: i64,
    ) -> BoxFuture<'a, Result<(), SessionImportError>> {
        Box::pin(async move {
            self.native
                .record_control_security_audit(
                    Some(actor_id),
                    "session.import",
                    root,
                    outcome_json,
                    occurred_at,
                )
                .await
                .map_err(SessionImportError::from)
        })
    }

    fn session_control(&self) -> &Arc<SessionControlCoordinator> {
        self.release_authority.session_control()
    }

    fn now_millis(&self) -> i64 {
        SystemNodeClock.unix_millis()
    }
}

#[derive(Clone)]
pub struct NodeSessionImportService {
    coordinator: Arc<SessionImportCoordinator<NodeImportPort>>,
}

impl NodeSessionImportService {
    pub(super) fn new(
        catalog: Arc<NodeCatalogCore<SqliteNodeConfiguration>>,
        queue: ProductQueue,
        native: ProductNative,
        views: NodeNativeViewsService,
        release_authority: NodeRequestAuthority,
        scope: RegistryOwnerScope,
    ) -> Self {
        let port = NodeImportPort {
            catalog,
            queue,
            native,
            views,
            release_authority,
            scope,
            #[cfg(test)]
            test_faults: PerNodeImportFaults::default(),
        };
        Self {
            coordinator: Arc::new(SessionImportCoordinator::new(port)),
        }
    }

    pub(crate) async fn import(
        &self,
        actor: &AuthenticatedActor,
        selection: SourceLaunchSelection,
        native_session_id: String,
        take_control: bool,
    ) -> Result<SessionImportOutcome, SessionImportError> {
        self.coordinator
            .import(actor, selection, native_session_id, take_control)
            .await
    }

    #[cfg(test)]
    pub(crate) fn arm_test_fault(&self, fault: ImportTestFault) {
        self.coordinator.port().test_faults.arm(fault);
    }
}
