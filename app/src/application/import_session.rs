//! Application coordinator for explicit adoption of external native sessions (`session.import`).
use crate::{
    application::{
        native_dispatch::{SessionTreePath, session_import::ImportEnsureOutcome},
        session_control::{SessionControlCoordinator, SessionControlSnapshot},
    },
    domain::{
        ActorContext, EntityId,
        native::NativeSessionKey,
        native_catalog::ProductTargetRecord,
        native_dispatch::{DispatchError, NativeSourceCapabilities},
        source_sessions::SourceLaunchSelection,
    },
};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::watch;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportLoadState {
    LoadedReplayable,
    LoadedResumeOnly,
}

impl ImportLoadState {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::LoadedReplayable => "loaded_replayable",
            Self::LoadedResumeOnly => "loaded_resume_only",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportSyncOutcome {
    SnapshotResynced,
    SnapshotPreservedWithGap,
    CacheUninitialized,
}

impl ImportSyncOutcome {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::SnapshotResynced => "snapshot_resynced",
            Self::SnapshotPreservedWithGap => "snapshot_preserved_with_gap",
            Self::CacheUninitialized => "cache_uninitialized",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConcurrencyAdvisory {
    OccupancyDetectionAvailable,
    NoOccupancyDetection,
}

impl ConcurrencyAdvisory {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::OccupancyDetectionAvailable => "occupancy_detection_available",
            Self::NoOccupancyDetection => "no_occupancy_detection",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionImportOutcome {
    pub target_id: EntityId,
    pub root_target_id: EntityId,
    pub source_id: EntityId,
    pub native_session_id: String,
    pub is_child: bool,
    pub parent_target_id: Option<EntityId>,
    pub load_state: ImportLoadState,
    pub sync_outcome: ImportSyncOutcome,
    pub history_gap: bool,
    pub concurrency_advisory: ConcurrencyAdvisory,
    pub singleflight_joined: bool,
    pub control: SessionControlSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SessionImportError {
    #[error("session import actor is invalid")]
    InvalidActor,
    #[error("session import selection or native identifier is invalid")]
    InvalidSelection,
    #[error("pure-memory native source cannot be imported")]
    PureMemoryUnimportable,
    #[error("external native session is currently occupied")]
    ExternalSessionOccupied,
    #[error("session import rollback cleanup could not be confirmed")]
    ImportCleanupUnconfirmed,
    #[error("session tree ancestry could not be verified")]
    SessionTreeUnverified,
    #[error("native session capacity is full")]
    SessionCapacityFull,
    #[error("native source capability is unsupported")]
    UnsupportedCapability,
    #[error("session import conflicts with existing binding")]
    RequestConflict,
    #[error("native protocol rejected session import")]
    ProtocolFailure,
    #[error("session import storage is unavailable")]
    StorageUnavailable,
    #[error("session import commit is unconfirmed")]
    CommitUnconfirmed,
    #[error("session import replay sync failed")]
    ReadFailed,
    #[error("node is stopping")]
    NodeStopping,
}

impl From<DispatchError> for SessionImportError {
    fn from(error: DispatchError) -> Self {
        match error {
            DispatchError::ExternalSessionOccupied => Self::ExternalSessionOccupied,
            DispatchError::ImportCleanupUnconfirmed => Self::ImportCleanupUnconfirmed,
            DispatchError::SessionTreeUnverified => Self::SessionTreeUnverified,
            DispatchError::SessionCapacityFull => Self::SessionCapacityFull,
            DispatchError::InvalidConfiguration
            | DispatchError::InvalidSource
            | DispatchError::InvalidTarget => Self::InvalidSelection,
            DispatchError::Conflict => Self::RequestConflict,
            DispatchError::NodeStopping | DispatchError::Stopped => Self::NodeStopping,
            DispatchError::CommitUnconfirmed => Self::CommitUnconfirmed,
            DispatchError::StorageUnavailable | DispatchError::CorruptState => {
                Self::StorageUnavailable
            }
            DispatchError::ProtocolFault(
                crate::domain::native_dispatch::NativeProtocolFailure::UnsupportedCapability,
            ) => Self::UnsupportedCapability,
            DispatchError::ProtocolRejected
            | DispatchError::ProtocolUnavailable
            | DispatchError::ProtocolFault(_) => Self::ProtocolFailure,
            _ => Self::ReadFailed,
        }
    }
}

pub trait SessionImportPort: Send + Sync + 'static {
    type Actor: Clone + Send + Sync + 'static;

    fn authenticate_actor<'a>(
        &'a self,
        actor: &'a Self::Actor,
    ) -> BoxFuture<'a, Result<ActorContext, SessionImportError>>;

    fn validate_source_selection<'a>(
        &'a self,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<(), SessionImportError>>;

    fn flush_source_tree_observations(
        &self,
        source_id: EntityId,
    ) -> BoxFuture<'_, Result<(), SessionImportError>>;

    fn raw_session_parent<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Option<NativeSessionKey>, SessionImportError>>;

    fn resolve_session_tree<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<SessionTreePath, SessionImportError>>;

    fn lookup_target_by_native<'a>(
        &'a self,
        key: &'a NativeSessionKey,
    ) -> BoxFuture<'a, Result<Option<EntityId>, SessionImportError>>;

    fn probe_source_capabilities<'a>(
        &'a self,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<NativeSourceCapabilities, SessionImportError>>;

    fn ensure_catalog_target_and_binding<'a>(
        &'a self,
        actor: &'a Self::Actor,
        selection: &'a SourceLaunchSelection,
        native_session_id: &'a str,
    ) -> BoxFuture<'a, Result<ProductTargetRecord, SessionImportError>>;

    fn record_imported_native_root<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        target_id: EntityId,
        actor_id: EntityId,
        adopted_at_ms: i64,
    ) -> BoxFuture<'a, Result<bool, SessionImportError>>;

    fn delete_tentative_imported_root<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        target_id: EntityId,
    ) -> BoxFuture<'a, Result<(), SessionImportError>>;

    fn is_session_slot_active(&self, key: &NativeSessionKey) -> bool;

    fn live_source_capabilities(
        &self,
        selection: &SourceLaunchSelection,
    ) -> Option<NativeSourceCapabilities>;

    fn ensure_imported_target<'a>(
        &'a self,
        actor: &'a Self::Actor,
        target_id: EntityId,
        selection: &'a SourceLaunchSelection,
    ) -> BoxFuture<'a, Result<ImportEnsureOutcome, SessionImportError>>;

    fn sync_imported_replay<'a>(
        &'a self,
        actor: &'a Self::Actor,
        target_id: EntityId,
        key: &'a NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> BoxFuture<'a, Result<ImportSyncOutcome, SessionImportError>>;

    fn rollback_imported_resource<'a>(
        &'a self,
        key: &'a NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> BoxFuture<'a, Result<(), SessionImportError>>;

    fn trusted_client_display_name(
        &self,
        client_id: EntityId,
    ) -> BoxFuture<'_, Result<String, SessionImportError>>;

    fn record_import_security_audit<'a>(
        &'a self,
        actor_id: EntityId,
        root: &'a NativeSessionKey,
        outcome_json: String,
        occurred_at: i64,
    ) -> BoxFuture<'a, Result<(), SessionImportError>>;

    fn session_control(&self) -> &Arc<SessionControlCoordinator>;

    fn now_millis(&self) -> i64;
}

#[derive(Clone, Debug)]
struct LeaderOutcome {
    target_id: EntityId,
    workspace_id: EntityId,
    capabilities: NativeSourceCapabilities,
    load_state: ImportLoadState,
    sync_outcome: ImportSyncOutcome,
    history_gap: bool,
    concurrency_advisory: ConcurrencyAdvisory,
}

struct InFlightEntry {
    tx: watch::Sender<Option<Result<LeaderOutcome, SessionImportError>>>,
}

enum SlotClaim {
    Leader(Arc<InFlightEntry>),
    Follower(watch::Receiver<Option<Result<LeaderOutcome, SessionImportError>>>),
}

struct InFlightGuard {
    map: Arc<Mutex<HashMap<NativeSessionKey, Arc<InFlightEntry>>>>,
    key: NativeSessionKey,
    entry: Arc<InFlightEntry>,
    completed: bool,
}

impl InFlightGuard {
    fn publish(mut self, result: Result<LeaderOutcome, SessionImportError>) {
        if let Ok(mut guard) = self.map.lock()
            && guard
                .get(&self.key)
                .is_some_and(|current| Arc::ptr_eq(current, &self.entry))
        {
            guard.remove(&self.key);
        }
        let _ = self.entry.tx.send(Some(result));
        self.completed = true;
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if !self.completed {
            if let Ok(mut guard) = self.map.lock()
                && guard
                    .get(&self.key)
                    .is_some_and(|current| Arc::ptr_eq(current, &self.entry))
            {
                guard.remove(&self.key);
            }
            let _ = self
                .entry
                .tx
                .send(Some(Err(SessionImportError::ReadFailed)));
        }
    }
}

pub struct SessionImportCoordinator<P: SessionImportPort> {
    port: P,
    inflight: Arc<Mutex<HashMap<NativeSessionKey, Arc<InFlightEntry>>>>,
}

impl<P: SessionImportPort> SessionImportCoordinator<P> {
    #[must_use]
    pub fn new(port: P) -> Self {
        Self {
            port,
            inflight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) const fn port(&self) -> &P {
        &self.port
    }

    fn claim_singleflight(&self, key: &NativeSessionKey) -> SlotClaim {
        let mut map = self.inflight.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = map.get(key) {
            return SlotClaim::Follower(existing.tx.subscribe());
        }
        let (tx, _) = watch::channel(None);
        let entry = Arc::new(InFlightEntry { tx });
        map.insert(key.clone(), Arc::clone(&entry));
        drop(map);
        SlotClaim::Leader(entry)
    }

    async fn wait_root_inflight_if_any(&self, root_key: &NativeSessionKey) {
        let receiver = {
            let map = self.inflight.lock().unwrap_or_else(PoisonError::into_inner);
            map.get(root_key).map(|entry| entry.tx.subscribe())
        };
        if let Some(mut rx) = receiver {
            let _ = rx.wait_for(Option::is_some).await;
        }
    }

    /// Imports an external native session explicitly into platform management.
    ///
    /// # Errors
    /// Rejects invalid actors/selections, pure-memory sources, occupied external sessions,
    /// unverified child ancestry, capacity limits, or unconfirmed rollback cleanup.
    pub async fn import(
        &self,
        actor: &P::Actor,
        selection: SourceLaunchSelection,
        native_session_id: String,
        take_control: bool,
    ) -> Result<SessionImportOutcome, SessionImportError> {
        let actor_ctx = self.port.authenticate_actor(actor).await?;
        let key = NativeSessionKey::from_config(Some(selection.source), &native_session_id)
            .map_err(|_| SessionImportError::InvalidSelection)?;
        self.port
            .validate_source_selection(&selection, &native_session_id)
            .await?;

        self.port
            .flush_source_tree_observations(selection.source)
            .await?;
        if let Some(direct_parent) = self.port.raw_session_parent(&key).await? {
            return self
                .import_child(
                    actor,
                    actor_ctx,
                    selection,
                    native_session_id,
                    key,
                    direct_parent,
                    take_control,
                )
                .await;
        }

        match self.claim_singleflight(&key) {
            SlotClaim::Follower(mut rx) => {
                let _ = rx.wait_for(Option::is_some).await;
                let value = rx.borrow().clone();
                let leader = match value {
                    Some(Ok(outcome)) => outcome,
                    Some(Err(error)) => return Err(error),
                    None => return Err(SessionImportError::ReadFailed),
                };
                if selection.workspace != leader.workspace_id {
                    return Err(SessionImportError::RequestConflict);
                }
                self.finish_caller_control_and_audit(
                    &key,
                    &key,
                    leader.target_id,
                    leader.target_id,
                    None,
                    false,
                    leader.capabilities,
                    leader.load_state,
                    leader.sync_outcome,
                    leader.history_gap,
                    leader.concurrency_advisory,
                    true,
                    take_control,
                    actor_ctx.client_id,
                )
                .await
            }
            SlotClaim::Leader(entry) => {
                let guard = InFlightGuard {
                    map: Arc::clone(&self.inflight),
                    key: key.clone(),
                    entry,
                    completed: false,
                };
                let leader_res = self
                    .execute_root_leader(
                        actor,
                        actor_ctx.client_id,
                        &selection,
                        &native_session_id,
                        &key,
                    )
                    .await;
                match leader_res {
                    Ok(leader) => {
                        guard.publish(Ok(leader.clone()));
                        self.finish_caller_control_and_audit(
                            &key,
                            &key,
                            leader.target_id,
                            leader.target_id,
                            None,
                            false,
                            leader.capabilities,
                            leader.load_state,
                            leader.sync_outcome,
                            leader.history_gap,
                            leader.concurrency_advisory,
                            false,
                            take_control,
                            actor_ctx.client_id,
                        )
                        .await
                    }
                    Err(error) => {
                        guard.publish(Err(error));
                        Err(error)
                    }
                }
            }
        }
    }

    async fn execute_root_leader(
        &self,
        actor: &P::Actor,
        actor_client_id: EntityId,
        selection: &SourceLaunchSelection,
        native_session_id: &str,
        key: &NativeSessionKey,
    ) -> Result<LeaderOutcome, SessionImportError> {
        let probed_caps = self
            .port
            .probe_source_capabilities(selection, native_session_id)
            .await?;
        if !probed_caps.standard_replay && !probed_caps.resume {
            return Err(SessionImportError::PureMemoryUnimportable);
        }

        let target = self
            .port
            .ensure_catalog_target_and_binding(actor, selection, native_session_id)
            .await?;
        if target.workspace_id != Some(selection.workspace) {
            return Err(SessionImportError::RequestConflict);
        }

        let now_ms = self.port.now_millis();
        let newly_inserted_root = self
            .port
            .record_imported_native_root(key, target.target_id, actor_client_id, now_ms)
            .await?;

        let ensured = match self
            .port
            .ensure_imported_target(actor, target.target_id, selection)
            .await
        {
            Ok(ensured) => ensured,
            Err(error) => {
                if newly_inserted_root
                    && let Err(cleanup_err) = self
                        .port
                        .delete_tentative_imported_root(key, target.target_id)
                        .await
                {
                    return Err(if error == SessionImportError::ExternalSessionOccupied {
                        cleanup_err
                    } else {
                        SessionImportError::ImportCleanupUnconfirmed
                    });
                }
                return Err(error);
            }
        };

        let sync_outcome = match self
            .port
            .sync_imported_replay(actor, target.target_id, key, ensured.capabilities)
            .await
        {
            Ok(outcome) => outcome,
            Err(sync_err) => {
                if ensured.newly_loaded {
                    if self
                        .port
                        .rollback_imported_resource(key, ensured.capabilities)
                        .await
                        .is_err()
                    {
                        return Err(SessionImportError::ImportCleanupUnconfirmed);
                    }
                    if newly_inserted_root
                        && self
                            .port
                            .delete_tentative_imported_root(key, target.target_id)
                            .await
                            .is_err()
                    {
                        return Err(SessionImportError::ImportCleanupUnconfirmed);
                    }
                }
                return Err(sync_err);
            }
        };

        let (load_state, history_gap) = classify_capabilities(ensured.capabilities);
        let concurrency_advisory = if ensured.capabilities.occupancy_detection {
            ConcurrencyAdvisory::OccupancyDetectionAvailable
        } else {
            ConcurrencyAdvisory::NoOccupancyDetection
        };
        self.port.session_control().mark_loaded(key);
        self.port
            .session_control()
            .update_root_target_id(key, target.target_id);

        Ok(LeaderOutcome {
            target_id: target.target_id,
            workspace_id: selection.workspace,
            capabilities: ensured.capabilities,
            load_state,
            sync_outcome,
            history_gap,
            concurrency_advisory,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Keeps verified tree ancestry and caller control parameters explicit across phases"
    )]
    async fn import_child(
        &self,
        actor: &P::Actor,
        actor_ctx: ActorContext,
        selection: SourceLaunchSelection,
        native_session_id: String,
        key: NativeSessionKey,
        direct_parent: NativeSessionKey,
        take_control: bool,
    ) -> Result<SessionImportOutcome, SessionImportError> {
        let path = self.port.resolve_session_tree(&key).await?;
        if path.ancestors.is_empty() {
            return Err(SessionImportError::SessionTreeUnverified);
        }
        let Some(root_key) = path.root else {
            return Err(SessionImportError::SessionTreeUnverified);
        };
        self.wait_root_inflight_if_any(&root_key).await;

        let Some(root_target_id) = self.port.lookup_target_by_native(&root_key).await? else {
            return Err(SessionImportError::SessionTreeUnverified);
        };
        let parent_target_id = self
            .port
            .lookup_target_by_native(&direct_parent)
            .await?
            .or(Some(root_target_id));

        let capabilities = if let Some(live) = self.port.live_source_capabilities(&selection) {
            live
        } else {
            self.port
                .probe_source_capabilities(&selection, root_key.native_id())
                .await?
        };
        if !capabilities.standard_replay && !capabilities.resume {
            return Err(SessionImportError::PureMemoryUnimportable);
        }

        let target = self
            .port
            .ensure_catalog_target_and_binding(actor, &selection, &native_session_id)
            .await?;
        if target.workspace_id != Some(selection.workspace) {
            return Err(SessionImportError::RequestConflict);
        }

        let sync_outcome = if capabilities.standard_replay {
            ImportSyncOutcome::SnapshotResynced
        } else {
            self.port
                .sync_imported_replay(actor, target.target_id, &key, capabilities)
                .await?
        };
        let (load_state, history_gap) = classify_capabilities(capabilities);
        let concurrency_advisory = if capabilities.occupancy_detection {
            ConcurrencyAdvisory::OccupancyDetectionAvailable
        } else {
            ConcurrencyAdvisory::NoOccupancyDetection
        };
        if self.port.is_session_slot_active(&root_key) {
            self.port.session_control().mark_loaded(&root_key);
        }
        self.port
            .session_control()
            .update_root_target_id(&root_key, root_target_id);

        self.finish_caller_control_and_audit(
            &root_key,
            &key,
            target.target_id,
            root_target_id,
            parent_target_id,
            true,
            capabilities,
            load_state,
            sync_outcome,
            history_gap,
            concurrency_advisory,
            false,
            take_control,
            actor_ctx.client_id,
        )
        .await
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "Preserves single control-update and metadata-only audit emission point"
    )]
    async fn finish_caller_control_and_audit(
        &self,
        root_key: &NativeSessionKey,
        subject_key: &NativeSessionKey,
        target_id: EntityId,
        root_target_id: EntityId,
        parent_target_id: Option<EntityId>,
        is_child: bool,
        _capabilities: NativeSourceCapabilities,
        load_state: ImportLoadState,
        sync_outcome: ImportSyncOutcome,
        history_gap: bool,
        concurrency_advisory: ConcurrencyAdvisory,
        singleflight_joined: bool,
        take_control: bool,
        actor_client_id: EntityId,
    ) -> Result<SessionImportOutcome, SessionImportError> {
        let loaded = self.port.is_session_slot_active(root_key);
        let control = if take_control {
            let display_name = self
                .port
                .trusted_client_display_name(actor_client_id)
                .await?;
            self.port
                .session_control()
                .claim_if_uncontrolled(
                    root_key,
                    Some(root_target_id),
                    target_id,
                    actor_client_id,
                    &display_name,
                    loaded,
                )
                .snapshot
        } else {
            self.port
                .session_control()
                .inspect(root_key, target_id, Some(root_target_id))
        };

        let audit_json = serde_json::json!({
            "targetId": target_id.encode(),
            "rootTargetId": root_target_id.encode(),
            "parentTargetId": parent_target_id.map(EntityId::encode),
            "isChild": is_child,
            "loadState": load_state.as_wire_str(),
            "syncOutcome": sync_outcome.as_wire_str(),
            "historyGap": history_gap,
            "concurrencyAdvisory": concurrency_advisory.as_wire_str(),
            "singleflightJoined": singleflight_joined,
            "takeControl": take_control,
            "controlEpoch": control.control_epoch.to_string(),
        })
        .to_string();
        let occurred_at = self.port.now_millis() / 1000;
        self.port
            .record_import_security_audit(actor_client_id, root_key, audit_json, occurred_at)
            .await?;

        Ok(SessionImportOutcome {
            target_id,
            root_target_id,
            source_id: root_key.source().0,
            native_session_id: subject_key.native_id().to_owned(),
            is_child,
            parent_target_id,
            load_state,
            sync_outcome,
            history_gap,
            concurrency_advisory,
            singleflight_joined,
            control,
        })
    }
}

const fn classify_capabilities(capabilities: NativeSourceCapabilities) -> (ImportLoadState, bool) {
    if capabilities.standard_replay {
        (ImportLoadState::LoadedReplayable, false)
    } else {
        (ImportLoadState::LoadedResumeOnly, true)
    }
}
