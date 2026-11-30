//! Read installation stays in the original runtime task registry after a caller leaves.
use super::{
    Arc, DispatchError, EntityId, NativeControlRepository, NativeDispatchRepository,
    NativeResourceRepository, NativeRuntimeHandle, Ordering, OwnedNativeSource, PreResourceProbe,
    PreSourceProbe, ProtocolVersion, ReadConfigurationPort, SourceLaunchPort,
    SourceReadSelectionProof,
    runtime::{LifecycleOperation, LifecycleResponseValue},
};
use crate::{
    application::{queue_owner::ReadTargetProof, shared_views::budget::ReadReason},
    domain::shared_view::ViewError,
};
use std::sync::{Mutex, OnceLock};
use tokio::sync::{Notify, watch};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadActivationSnapshot {
    #[cfg(all(test, windows, feature = "native-dispatch-dev-fixtures"))]
    AwaitSource,
    Resuming,
    Ready,
    Failed(DispatchError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadTargetKind {
    Target,
    SourceOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColdReadMetadata {
    pub(crate) configuration: (super::EntityId, u64),
    pub(crate) key: super::NativeSessionKey,
}

/// A current route on the original resource, independent of reliable Loaded metadata.
pub enum SourceReadCapability<P: crate::application::native_dispatch::NativeApprovalPort> {
    RootResource(RootReadCapability<P>),
    ChildAutoDelivered(ChildReadCapability<P>),
}
pub struct ChildReadCapability<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(super) view_subject: super::NativeSessionKey,
    pub(super) owner_resource: Arc<SourceReadCapability<P>>,
}
pub struct RootReadCapability<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(super) kind: ReadTargetKind,
    pub(super) source: P::Source,
    pub(super) pre_source: Arc<PreSourceProbe>,
    pub(super) pre_resource: Option<Arc<PreResourceProbe>>,
    pub(super) capacity: Arc<super::capacity::CapacityResource<P>>,
    pub(super) capacity_admission: Arc<dyn super::capacity::ReadCapacityAdmission>,
    pub(super) native: super::NativeSessionKey,
    pub(super) scope: P::Scope,
    pub(super) binding: EntityId,
    pub(super) wire: ProtocolVersion,
    pub(super) setup: Arc<P::BoundSetup>,
    pub(super) resume: OnceLock<Arc<LifecycleOperation<P>>>,
    pub(super) activation_lock: tokio::sync::Mutex<()>,
    pub(super) changed: Arc<Notify>,
    pub(super) view_handoff: std::sync::Weak<super::view_attachment::ViewAttachmentHandoff>,
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> std::ops::Deref
    for SourceReadCapability<P>
{
    type Target = RootReadCapability<P>;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::RootResource(root) => root,
            Self::ChildAutoDelivered(child) => &child.owner_resource,
        }
    }
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> SourceReadCapability<P> {
    pub(crate) fn claim_child_history(
        &self,
    ) -> Result<super::capacity::ChildHistoryLease, ViewError> {
        self.require_current()?;
        if !self.is_child_auto_delivered() {
            return Err(ViewError::InvalidTarget);
        }
        self.capacity_admission.claim_child_history()
    }
    pub(crate) fn source_configuration(&self) -> (super::EntityId, u64) {
        let metadata = self.pre_source.metadata();
        (metadata.config_identity, metadata.config_revision)
    }
    pub(crate) fn root_native(&self) -> &super::NativeSessionKey {
        &self.native
    }
    pub(crate) const fn is_child_auto_delivered(&self) -> bool {
        matches!(self, Self::ChildAutoDelivered(_))
    }
    pub(crate) async fn reserve_replay_capacity(&self) -> Result<(), ViewError> {
        self.require_current()?;
        if self.is_child_auto_delivered() {
            return Err(ViewError::InvalidTarget);
        }
        self.capacity_admission.reserve().await?;
        let resource = self.pre_resource.as_ref().ok_or(ViewError::InvalidTarget)?;
        super::capacity::restore_display(&self.pre_source, resource, || {
            if let Some(view) = self.view_handoff.upgrade() {
                view.restore_target(&self.native)?;
            }
            Ok(())
        })
    }
    pub(crate) fn is_source_only(&self) -> bool {
        matches!(self.kind, ReadTargetKind::SourceOnly)
    }
    pub(crate) fn view_failure(&self) -> Option<ViewError> {
        self.view_handoff
            .upgrade()
            .and_then(|handoff| handoff.unavailable_reason())
    }
    pub(crate) fn source(&self) -> &P::Source {
        &self.source
    }
    pub(crate) fn scope(&self) -> &P::Scope {
        &self.scope
    }
    pub(crate) const fn native(&self) -> &super::NativeSessionKey {
        match self {
            Self::RootResource(root) => &root.native,
            Self::ChildAutoDelivered(child) => &child.view_subject,
        }
    }
    pub(crate) fn setup(&self) -> &P::BoundSetup {
        &self.setup
    }
    pub(crate) fn configuration_binding(&self) -> (EntityId, ProtocolVersion) {
        (self.binding, self.wire)
    }
    pub(crate) fn write_boundary(
        &self,
        rpc: super::RpcScalar,
    ) -> Arc<dyn super::read_access::ReadWriteBoundary<P::Scope>> {
        Arc::new(super::read_access::OriginalReadBoundary {
            scope: self.scope.clone(),
            rpc,
            native: self.native.clone(),
            source: self.pre_source.clone(),
            resource: self.pre_resource.clone(),
        })
    }
    pub(crate) fn changed_notifier(&self) -> Arc<Notify> {
        Arc::clone(&self.changed)
    }
    pub(crate) async fn wait_resume_change(&self) {
        if let Some(op) = self.resume.get() {
            op.changed.notified().await;
        } else {
            std::future::pending::<()>().await;
        }
    }
    pub(crate) fn require_current(&self) -> Result<(), ViewError> {
        if let Some(resume) = self.resume.get()
            && let Ok(guard) = resume.response.lock()
            && matches!(
                guard.as_ref().map(|response| &response.value),
                Some(LifecycleResponseValue::Error {
                    occupied: false,
                    not_found: true,
                    ..
                })
            )
        {
            return Err(ViewError::NativeSessionNotFound);
        }
        if self.pre_source.authority.closed.load(Ordering::Acquire)
            || self.pre_source.authority.closing.load(Ordering::Acquire)
            || self.pre_resource.as_ref().is_some_and(|resource| {
                resource.authority.closed.load(Ordering::Acquire)
                    || resource.authority.releasing.load(Ordering::Acquire)
            })
        {
            return Err(ViewError::SourceReleased);
        }
        Ok(())
    }
    fn activation(&self) -> Result<ReadActivationSnapshot, ViewError> {
        self.require_current()?;
        let Some(resume) = self.resume.get() else {
            return Ok(ReadActivationSnapshot::Ready);
        };
        let response = resume.response.lock().map_err(|_| ViewError::ReadFailure)?;
        match response.as_ref().map(|response| &response.value) {
            Some(LifecycleResponseValue::Resumed(session))
                if session.as_ref() == self.native.native_id() =>
            {
                Ok(ReadActivationSnapshot::Ready)
            }
            Some(LifecycleResponseValue::Error { occupied: true, .. }) => Ok(
                ReadActivationSnapshot::Failed(DispatchError::ExternalSessionOccupied),
            ),
            Some(LifecycleResponseValue::Error {
                occupied: false,
                not_found: true,
                ..
            }) => Ok(ReadActivationSnapshot::Failed(
                DispatchError::ProtocolFault(
                    crate::domain::native_dispatch::NativeProtocolFailure::SessionNotFound,
                ),
            )),
            Some(_) => Ok(ReadActivationSnapshot::Failed(
                DispatchError::ProtocolRejected,
            )),
            None => Ok(resume
                .read_failure
                .lock()
                .map_err(|_| ViewError::ReadFailure)?
                .map_or(
                    ReadActivationSnapshot::Resuming,
                    ReadActivationSnapshot::Failed,
                )),
        }
    }
}
pub struct NativeReplayBinding<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(super) capability: Arc<SourceReadCapability<P>>,
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> NativeReplayBinding<P> {
    pub(crate) fn capability(&self) -> Arc<SourceReadCapability<P>> {
        Arc::clone(&self.capability)
    }
}
pub struct NativeReadAcquisition<P: crate::application::native_dispatch::NativeApprovalPort> {
    state: Arc<ReadAcquisitionState<P>>,
}
pub(super) struct ReadAcquisitionState<P: crate::application::native_dispatch::NativeApprovalPort> {
    capability: OnceLock<Arc<SourceReadCapability<P>>>,
    completed: Mutex<Option<Result<(), DispatchError>>>,
    changes: watch::Sender<()>,
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> ReadAcquisitionState<P> {
    fn new() -> Self {
        let (changes, _) = watch::channel(());
        Self {
            capability: OnceLock::new(),
            completed: Mutex::new(None),
            changes,
        }
    }
    pub(super) fn publish(
        &self,
        capability: Arc<SourceReadCapability<P>>,
    ) -> Result<(), DispatchError> {
        if let Some(current) = self.capability.get() {
            if !Arc::ptr_eq(current, &capability) {
                return Err(DispatchError::Conflict);
            }
        } else {
            self.capability
                .set(capability)
                .map_err(|_| DispatchError::Conflict)?;
        }
        self.changes.send_replace(());
        Ok(())
    }
    fn finish(&self, result: Result<(), DispatchError>) {
        match self.completed.lock() {
            Ok(mut completed) => *completed = Some(result),
            Err(error) => *error.into_inner() = Some(Err(DispatchError::ResourceUnconfirmed)),
        }
        self.changes.send_replace(());
    }
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> NativeReadAcquisition<P> {
    #[cfg(all(test, windows, feature = "native-dispatch-dev-fixtures"))]
    pub(crate) fn activation(&self) -> Result<ReadActivationSnapshot, ViewError> {
        if let Some(capability) = self.state.capability.get() {
            let activation = capability.activation()?;
            if activation == ReadActivationSnapshot::Ready {
                return Ok(activation);
            }
        }
        let completed = *self
            .state
            .completed
            .lock()
            .map_err(|_| ViewError::ReadFailure)?;
        if let Some(Err(error)) = completed {
            return Ok(ReadActivationSnapshot::Failed(error));
        }
        Ok(if self.state.capability.get().is_some() {
            ReadActivationSnapshot::Resuming
        } else {
            ReadActivationSnapshot::AwaitSource
        })
    }
    pub(crate) async fn source_capability(
        &self,
    ) -> Result<Arc<SourceReadCapability<P>>, ViewError> {
        let mut changes = self.state.changes.subscribe();
        loop {
            if let Some(capability) = self.state.capability.get() {
                capability.require_current()?;
                return Ok(Arc::clone(capability));
            }
            let completed = *self
                .state
                .completed
                .lock()
                .map_err(|_| ViewError::ReadFailure)?;
            if let Some(result) = completed {
                return Err(match result {
                    Err(DispatchError::ProtocolFault(
                        crate::domain::native_dispatch::NativeProtocolFailure::SessionNotFound,
                    )) => ViewError::NativeSessionNotFound,
                    Err(error) => ViewError::NativeFailure(error),
                    Ok(()) => ViewError::CaptureUnavailable,
                });
            }
            changes
                .changed()
                .await
                .map_err(|_| ViewError::ReadFailure)?;
        }
    }
    #[cfg(all(test, windows, feature = "native-dispatch-dev-fixtures"))]
    pub(crate) async fn replay_binding(&self) -> Result<NativeReplayBinding<P>, ViewError> {
        let capability = self.source_capability().await?;
        wait_read_binding(capability).await
    }
}
pub(super) async fn wait_read_binding<
    P: crate::application::native_dispatch::NativeApprovalPort,
>(
    capability: Arc<SourceReadCapability<P>>,
) -> Result<NativeReplayBinding<P>, ViewError> {
    let Some(resume) = capability.resume.get() else {
        capability.require_current()?;
        return Ok(NativeReplayBinding { capability });
    };
    loop {
        let response = resume.changed.notified();
        let stopped = capability.changed.notified();
        tokio::pin!(response, stopped);
        response.as_mut().enable();
        stopped.as_mut().enable();
        match capability.activation()? {
            ReadActivationSnapshot::Ready => {
                return Ok(NativeReplayBinding {
                    capability: Arc::clone(&capability),
                });
            }
            ReadActivationSnapshot::Failed(DispatchError::ProtocolFault(
                crate::domain::native_dispatch::NativeProtocolFailure::SessionNotFound,
            )) => return Err(ViewError::NativeSessionNotFound),
            ReadActivationSnapshot::Failed(error) => return Err(ViewError::NativeFailure(error)),
            #[cfg(all(test, windows, feature = "native-dispatch-dev-fixtures"))]
            ReadActivationSnapshot::AwaitSource => {}
            ReadActivationSnapshot::Resuming => {}
        }
        tokio::select! {
            () = &mut response => {},
            () = &mut stopped => {},
        }
    }
}
impl<P, L, G, N> NativeRuntimeHandle<P, L, G, N>
where
    P: crate::application::native_dispatch::NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ReadConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + crate::application::native_dispatch::NativeApprovalRepository,
{
    pub(crate) fn install_transcript_observer(
        &self,
        observer: Arc<dyn super::TranscriptRecoveryObserver>,
    ) -> Result<(), DispatchError> {
        self.core.install_transcript_observer_inner(observer)
    }
    pub(crate) async fn verify_history_child(
        &self,
        parent: &super::NativeSessionKey,
        child: &str,
        root: Option<&super::NativeSessionKey>,
        explicit_parent: Option<&str>,
    ) -> Result<super::NativeSessionKey, DispatchError> {
        let _ = self
            .core
            .flush_source_tree_observations(parent.source().0)
            .await;
        let key = super::NativeSessionKey::from_config(Some(parent.source().0), child)
            .map_err(|_| DispatchError::SessionTreeUnverified)?;
        let path = self
            .core
            .repository
            .resolve_session_tree(&key, &self.core.deadline()?)
            .await?;
        if path.subject != key
            || !path.ancestors.contains(parent)
            || root.is_some_and(|root| path.root.as_ref() != Some(root))
            || explicit_parent.is_some_and(|explicit| {
                path.ancestors
                    .first()
                    .map(super::NativeSessionKey::native_id)
                    != Some(explicit)
            })
        {
            return Err(DispatchError::SessionTreeUnverified);
        }
        Ok(key)
    }
    pub(crate) async fn reconcile_replayed_tree(
        &self,
        root: &super::NativeSessionKey,
        observed_edges: &[(super::NativeSessionKey, super::NativeSessionKey)],
    ) -> Result<Vec<super::NativeSessionKey>, DispatchError> {
        self.core
            .reconcile_replayed_tree(root, observed_edges)
            .await
    }
    #[must_use]
    pub(crate) fn is_session_slot_active(&self, key: &super::NativeSessionKey) -> bool {
        self.core.is_session_slot_active_inner(key)
    }
    #[must_use]
    pub(crate) fn active_live_source(&self, key: &super::NativeSessionKey) -> Option<P::Source> {
        self.core.active_live_source_inner(key)
    }
    #[must_use]
    pub(crate) fn all_active_protocol_sources(&self) -> Vec<P::Source> {
        self.core.all_active_protocol_sources_inner()
    }
    pub(crate) fn install_view_factory(
        &self,
        factory: Arc<dyn super::view_attachment::NativeSourceViewFactory<P>>,
    ) -> Result<(), ViewError> {
        let sources = self
            .core
            .sources
            .lock()
            .map_err(|_| ViewError::ReadFailure)?;
        if !sources.is_empty() || self.core.status.load(Ordering::Acquire) > 1 {
            return Err(ViewError::AlreadyAttached);
        }
        self.core
            .view_factory
            .set(factory)
            .map_err(|_| ViewError::AlreadyAttached)?;
        drop(sources);
        Ok(())
    }
    pub(crate) fn acquire_read_source(
        &self,
        proof: ReadTargetProof,
        _reason: ReadReason,
    ) -> Result<NativeReadAcquisition<P>, DispatchError> {
        self.core.running()?;
        self.core.queue.verify_read_target(&proof)?;
        let state = Arc::new(ReadAcquisitionState::new());
        let completed = Arc::clone(&state);
        let failed = Arc::clone(&state);
        let core = Arc::clone(&self.core);
        self.core.tasks.spawn_guarded(
            async move {
                let result = core
                    .ensure_read_resource(proof, Arc::clone(&completed))
                    .await;
                completed.finish(result);
            },
            move || failed.finish(Err(DispatchError::RequiredStateUnavailable)),
        )?;
        Ok(NativeReadAcquisition { state })
    }
    pub(crate) fn history_replay_allowed(
        &self,
        key: &super::NativeSessionKey,
    ) -> Result<bool, DispatchError> {
        if self
            .core
            .runs
            .lock()
            .map_err(|_| DispatchError::RequiredStateUnavailable)?
            .contains_key(key)
        {
            return Ok(false);
        }
        let sources = self
            .core
            .sources
            .lock()
            .map_err(|_| DispatchError::RequiredStateUnavailable)?;
        for source in sources.iter().filter(|s| {
            s.plan.source_id == key.source().0 && !s.pre.authority.closed.load(Ordering::Acquire)
        }) {
            if source
                .capacity_activity
                .lock()
                .map_err(|_| DispatchError::RequiredStateUnavailable)?
                .history_busy(key.native_id())
            {
                return Ok(false);
            }
        }
        drop(sources);
        Ok(true)
    }
    pub(crate) fn acquire_target_replay_read(
        &self,
        proof: ReadTargetProof,
    ) -> Result<NativeReadAcquisition<P>, DispatchError> {
        self.acquire_history_replay(proof, None)
    }
    pub(crate) fn acquire_history_replay(
        &self,
        proof: ReadTargetProof,
        child: Option<super::NativeSessionKey>,
    ) -> Result<NativeReadAcquisition<P>, DispatchError> {
        self.core.running()?;
        self.core.queue.verify_read_target(&proof)?;
        let state = Arc::new(ReadAcquisitionState::new());
        let completed = Arc::clone(&state);
        let failed = Arc::clone(&state);
        let core = Arc::clone(&self.core);
        self.core.tasks.spawn_guarded(
            async move {
                let result = core
                    .ensure_target_replay_read(proof, child, Arc::clone(&completed))
                    .await;
                completed.finish(result.map(|_| ()));
            },
            move || failed.finish(Err(DispatchError::RequiredStateUnavailable)),
        )?;
        Ok(NativeReadAcquisition { state })
    }
    pub(crate) fn acquire_source_read(
        &self,
        proof: SourceReadSelectionProof,
        _reason: ReadReason,
    ) -> Result<NativeReadAcquisition<P>, DispatchError> {
        self.acquire_source_view(proof, false)
    }
    pub(crate) fn acquire_source_view(
        &self,
        proof: SourceReadSelectionProof,
        history: bool,
    ) -> Result<NativeReadAcquisition<P>, DispatchError> {
        self.core.running()?;
        proof.require_current()?;
        let state = Arc::new(ReadAcquisitionState::new());
        let completed = Arc::clone(&state);
        let failed = Arc::clone(&state);
        let core = Arc::clone(&self.core);
        self.core.tasks.spawn_guarded(
            async move {
                let result = core
                    .ensure_source_read(proof, history, Arc::clone(&completed))
                    .await;
                completed.finish(result.map(|_| ()));
            },
            move || failed.finish(Err(DispatchError::RequiredStateUnavailable)),
        )?;
        Ok(NativeReadAcquisition { state })
    }
    /// Pure metadata verification for `target` without reserving a 50-slot allocation or spawning.
    ///
    /// # Errors
    /// Rejects stopped runtime or invalid/mismatched target configuration metadata.
    pub(crate) async fn verify_cold_target_read(
        &self,
        proof: &ReadTargetProof,
    ) -> Result<ColdReadMetadata, DispatchError> {
        self.core.running()?;
        self.core.queue.verify_read_target(proof)?;
        let plan = self.core.configuration.resolve_read(proof).await?;
        self.core.queue.verify_read_target(proof)?;
        if plan.target != proof.target()
            || plan.native != *proof.native()
            || plan.source_id != proof.native().source().0
        {
            return Err(DispatchError::InvalidConfiguration);
        }
        Ok(ColdReadMetadata {
            configuration: (plan.configuration.identity, plan.configuration.revision),
            key: proof.native().clone(),
        })
    }
    /// Pure metadata verification for source-session reads before reading any cached transcript.
    ///
    /// # Errors
    /// Rejects stale, tampered, or mismatched workspace/harness/profile selections.
    pub(crate) async fn verify_cold_source_read(
        &self,
        proof: &SourceReadSelectionProof,
    ) -> Result<ColdReadMetadata, DispatchError> {
        self.core.running()?;
        proof.require_current()?;
        let plan = self.core.configuration.resolve_source_read(proof).await?;
        if plan.source_id != proof.selection().source
            || plan.workspace != proof.selection().workspace
            || plan.harness != proof.selection().harness
            || plan.configuration.identity != proof.selection().profile.id()
            || plan.configuration.revision != proof.selection().profile.revision()
        {
            return Err(DispatchError::InvalidConfiguration);
        }
        proof.require_current()?;
        Ok(ColdReadMetadata {
            configuration: (plan.configuration.identity, plan.configuration.revision),
            key: proof.native().clone(),
        })
    }
    /// Launches/initializes the native source only up to `initialize` capabilities without calling
    /// `session/resume` or consuming a 50-slot execution allocation.
    ///
    /// # Errors
    /// Returns launch, initialization, or metadata verification failures.
    pub(crate) async fn probe_target_read(
        &self,
        proof: ReadTargetProof,
    ) -> Result<(P::Source, super::NativeSessionKey), DispatchError> {
        self.core.running()?;
        self.core.queue.verify_read_target(&proof)?;
        let plan = self.core.configuration.resolve_read(&proof).await?;
        self.core.queue.verify_read_target(&proof)?;
        if plan.target != proof.target()
            || plan.native != *proof.native()
            || plan.source_id != proof.native().source().0
        {
            return Err(DispatchError::InvalidConfiguration);
        }
        let source = self
            .core
            .capacity_source(proof.native(), Arc::new(plan.into_source()))
            .await?;
        let core = Arc::clone(&self.core);
        let slot = Arc::clone(&source);
        let key = proof.native().clone();
        self.core
            .run_source_job(source, async move {
                let proto = core
                    .initialize_probe_source(&slot, || core.queue.verify_read_target(&proof))
                    .await?;
                Ok((proto, key))
            })
            .await
    }
    /// Launches/initializes an external source only up to `initialize` capabilities without calling
    /// `session/resume` or consuming a 50-slot execution allocation.
    ///
    /// # Errors
    /// Returns launch, initialization, or metadata verification failures.
    pub(crate) async fn probe_source_read(
        &self,
        proof: SourceReadSelectionProof,
    ) -> Result<(P::Source, super::NativeSessionKey), DispatchError> {
        self.core.running()?;
        proof.require_current()?;
        let plan = self.core.configuration.resolve_source_read(&proof).await?;
        if plan.source_id != proof.selection().source
            || plan.workspace != proof.selection().workspace
            || plan.harness != proof.selection().harness
            || plan.configuration.identity != proof.selection().profile.id()
            || plan.configuration.revision != proof.selection().profile.revision()
        {
            return Err(DispatchError::InvalidConfiguration);
        }
        proof.require_current()?;
        let source = self
            .core
            .capacity_source(proof.native(), Arc::new(plan))
            .await?;
        let core = Arc::clone(&self.core);
        let slot = Arc::clone(&source);
        let key = proof.native().clone();
        self.core
            .run_source_job(source, async move {
                let proto = core
                    .initialize_probe_source(&slot, || proof.require_current())
                    .await?;
                Ok((proto, key))
            })
            .await
    }
}

#[cfg(test)]
pub(super) mod cause_tests;

mod child;
