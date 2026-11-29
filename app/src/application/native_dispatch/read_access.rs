//! Attachment ports hold only weak links to the original native inventories.
#![allow(
    clippy::significant_drop_in_scrutinee,
    reason = "Preserves existing module structure and intentional scaffolding"
)]
use super::{
    Arc, BoxFuture, ConfigurationPort, NativeControlRepository, NativeCoordinator,
    NativeDispatchRepository, NativeResourceRepository, NativeSessionKey, Ordering,
    OwnedNativeSource, SourceLaunchPort,
    read_source::{NativeReplayBinding, SourceReadCapability, wait_read_binding},
    runtime::SourceSlot,
    tasks::TaskSlot,
};
use crate::{application::shared_views::budget::ReadReason, domain::shared_view::ViewError};
use std::sync::Weak;

pub struct ReadWriteIdentity<S> {
    pub(crate) scope: S,
    pub(crate) rpc: super::RpcScalar,
    pub(crate) native: NativeSessionKey,
}
pub trait ReadWriteBoundary<S>: Send + Sync {
    fn check_and_poll(
        &self,
        identity: &ReadWriteIdentity<S>,
        step: super::DispatchWriteStep,
        cx: &mut std::task::Context<'_>,
        io: &mut dyn super::DispatchPollIo,
    ) -> Result<(), super::DispatchFenceRejection>;
}
pub(super) struct OriginalReadBoundary<S> {
    pub(super) scope: S,
    pub(super) rpc: super::RpcScalar,
    pub(super) native: NativeSessionKey,
    pub(super) source: Arc<super::PreSourceProbe>,
    pub(super) resource: Option<Arc<super::PreResourceProbe>>,
}
impl<S: Clone + Eq + Send + Sync> ReadWriteBoundary<S> for OriginalReadBoundary<S> {
    fn check_and_poll(
        &self,
        identity: &ReadWriteIdentity<S>,
        _step: super::DispatchWriteStep,
        cx: &mut std::task::Context<'_>,
        io: &mut dyn super::DispatchPollIo,
    ) -> Result<(), super::DispatchFenceRejection> {
        let _gate = self
            .source
            .authority
            .gate
            .lock()
            .map_err(|_| super::DispatchFenceRejection::RequiredStateUnavailable)?;
        if identity.scope != self.scope
            || identity.rpc != self.rpc
            || identity.native != self.native
        {
            return Err(super::DispatchFenceRejection::StaleTarget);
        }
        if self.source.authority.closed.load(Ordering::Acquire)
            || self.source.authority.closing.load(Ordering::Acquire)
            || self.resource.as_ref().is_some_and(|resource| {
                resource.authority.closed.load(Ordering::Acquire)
                    || resource.authority.releasing.load(Ordering::Acquire)
            })
        {
            return Err(super::DispatchFenceRejection::Stopped);
        }
        let _ = io.poll(cx);
        Ok(())
    }
}

pub trait NativeReadResourceAccess<P: crate::application::native_dispatch::NativeApprovalPort>:
    Send + Sync
{
    fn current_capability(
        &self,
        target: &NativeSessionKey,
    ) -> Result<Arc<SourceReadCapability<P>>, ViewError>;
    fn acquire_existing<'a>(
        &'a self,
        target: &'a NativeSessionKey,
        reason: ReadReason,
    ) -> BoxFuture<'a, Result<NativeReplayBinding<P>, ViewError>>;
}
pub struct OwnedReadTicketJob<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(crate) capability: Arc<SourceReadCapability<P>>,
    pub(crate) work: BoxFuture<'static, ()>,
    pub(crate) on_failure: Box<dyn FnOnce() + Send>,
    pub(crate) view_generation:
        Option<crate::application::shared_views::send_epoch::OwnedDisplaySendView>,
}
pub struct ReadTicketTaskReceipt {
    slot: Weak<TaskSlot>,
}
impl ReadTicketTaskReceipt {
    pub(crate) fn mark_failed(&self) {
        if let Some(slot) = self.slot.upgrade() {
            slot.mark_failed();
        }
    }
}
impl<P: crate::application::native_dispatch::NativeApprovalPort> OwnedReadTicketJob<P> {
    fn require_current(&self) -> Result<(), ViewError> {
        self.capability.require_current()?;
        if let Some(generation) = &self.view_generation
            && !generation.current()?
        {
            return Err(ViewError::SourceReleased);
        }
        Ok(())
    }
}
pub struct ReadTicketAdoptionError<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(crate) error: ViewError,
    pub(crate) job: OwnedReadTicketJob<P>,
}
pub trait NativeReadTaskRegistrar<P: crate::application::native_dispatch::NativeApprovalPort>:
    Send + Sync
{
    fn adopt(
        &self,
        job: OwnedReadTicketJob<P>,
    ) -> Result<ReadTicketTaskReceipt, ReadTicketAdoptionError<P>>;
}
pub struct ViewSourceContext<P: crate::application::native_dispatch::NativeApprovalPort> {
    pub(crate) source: P::Source,
    pub(crate) pre: Arc<super::PreSourceProbe>,
    pub(crate) resources: Arc<dyn NativeReadResourceAccess<P>>,
    pub(crate) registrar: Arc<dyn NativeReadTaskRegistrar<P>>,
}
struct OriginalReadAccess<P, L, G, N>
where
    P: crate::application::native_dispatch::NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + crate::application::native_dispatch::NativeApprovalRepository,
{
    core: Weak<NativeCoordinator<P, L, G, N>>,
    source: Weak<SourceSlot<P, L>>,
    scope: P::Scope,
}
impl<P, L, G, N> NativeReadResourceAccess<P> for OriginalReadAccess<P, L, G, N>
where
    P: crate::application::native_dispatch::NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + crate::application::native_dispatch::NativeApprovalRepository,
{
    fn current_capability(
        &self,
        target: &NativeSessionKey,
    ) -> Result<Arc<SourceReadCapability<P>>, ViewError> {
        let core = self.core.upgrade().ok_or(ViewError::NodeStopping)?;
        core.running().map_err(|_| ViewError::NodeStopping)?;
        let source = self.source.upgrade().ok_or(ViewError::CaptureUnavailable)?;
        if target.source().0 != source.pre.metadata.source_id {
            return Err(ViewError::InvalidScope);
        }
        let existing = source
            .targets
            .lock()
            .map_err(|_| ViewError::ReadFailure)?
            .get(target)
            .and_then(|resource| resource.read_capability.get())
            .filter(|capability| capability.require_current().is_ok())
            .cloned();
        let capability = if let Some(capability) = existing {
            capability
        } else if let Some(capability) = source
            .external_reads
            .lock()
            .map_err(|_| ViewError::ReadFailure)?
            .get(target)
            .filter(|capability| capability.require_current().is_ok())
            .cloned()
        {
            capability
        } else {
            let root_id = source
                .capacity_activity
                .lock()
                .map_err(|_| ViewError::ReadFailure)?
                .root_for(target.native_id())
                .filter(|root| root.as_ref() != target.native_id())
                .ok_or(ViewError::InvalidTarget)?;
            let root_key =
                NativeSessionKey::from_config(Some(source.pre.metadata.source_id), &root_id)
                    .map_err(|_| ViewError::InvalidTarget)?;
            let capacity = core
                .capacity_resource(&source, &root_key)
                .map_err(|_| ViewError::InvalidTarget)?;
            let owner_resource = core
                .child_read_owner(&source, &capacity)
                .map_err(|_| ViewError::InvalidTarget)?;
            let child_cap = Arc::new(SourceReadCapability::ChildAutoDelivered(
                super::read_source::ChildReadCapability {
                    view_subject: target.clone(),
                    owner_resource,
                },
            ));
            let _gate = source
                .pre
                .authority
                .gate
                .lock()
                .map_err(|_| ViewError::ReadFailure)?;
            if source.pre.authority.closed.load(Ordering::Acquire)
                || source.pre.authority.closing.load(Ordering::Acquire)
            {
                return Err(ViewError::SourceReleased);
            }
            child_cap.require_current()?;
            source
                .external_reads
                .lock()
                .map_err(|_| ViewError::ReadFailure)?
                .insert(target.clone(), child_cap.clone());
            child_cap
        };
        if capability.scope != self.scope || !Arc::ptr_eq(&capability.pre_source, &source.pre) {
            return Err(ViewError::InvalidScope);
        }
        capability.require_current()?;
        Ok(capability)
    }
    fn acquire_existing<'a>(
        &'a self,
        target: &'a NativeSessionKey,
        _reason: ReadReason,
    ) -> BoxFuture<'a, Result<NativeReplayBinding<P>, ViewError>> {
        let capability = self.current_capability(target);
        Box::pin(async move { wait_read_binding(capability?).await })
    }
}
impl<P, L, G, N> NativeReadTaskRegistrar<P> for OriginalReadAccess<P, L, G, N>
where
    P: crate::application::native_dispatch::NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + crate::application::native_dispatch::NativeApprovalRepository,
{
    fn adopt(
        &self,
        job: OwnedReadTicketJob<P>,
    ) -> Result<ReadTicketTaskReceipt, ReadTicketAdoptionError<P>> {
        let Some(core) = self.core.upgrade() else {
            return Err(ReadTicketAdoptionError {
                error: ViewError::NodeStopping,
                job,
            });
        };
        if core.running().is_err() {
            return Err(ReadTicketAdoptionError {
                error: ViewError::NodeStopping,
                job,
            });
        }
        drop(core);
        let Some(source) = self.source.upgrade() else {
            return Err(ReadTicketAdoptionError {
                error: ViewError::CaptureUnavailable,
                job,
            });
        };
        let Ok(_gate) = source.pre.authority.gate.lock() else {
            return Err(ReadTicketAdoptionError {
                error: ViewError::ReadFailure,
                job,
            });
        };
        if source.pre.authority.closed.load(Ordering::Acquire)
            || source.pre.authority.closing.load(Ordering::Acquire)
        {
            return Err(ReadTicketAdoptionError {
                error: ViewError::SourceReleased,
                job,
            });
        }
        if !Arc::ptr_eq(&job.capability.pre_source, &source.pre)
            || job.capability.scope != self.scope
        {
            return Err(ReadTicketAdoptionError {
                error: ViewError::InvalidScope,
                job,
            });
        }
        if let Err(error) = job.require_current() {
            return Err(ReadTicketAdoptionError { error, job });
        }
        let OwnedReadTicketJob {
            capability,
            work,
            on_failure,
            view_generation,
        } = job;
        let original_capability = Arc::clone(&capability);
        let work: BoxFuture<'static, ()> = Box::pin(async move {
            work.await;
            // Original Ticket work retains its real connection/resource authority
            // independently of the caller and the attachment's weak inventory links.
            drop(original_capability);
        });
        // Keep target-specific task ownership under the same source gate as release.
        let Ok(mut reads) = capability.capacity.reads.lock() else {
            return Err(ReadTicketAdoptionError {
                error: ViewError::ReadFailure,
                job: OwnedReadTicketJob {
                    capability,
                    work,
                    on_failure,
                    view_generation,
                },
            });
        };
        if reads.try_reserve(1).is_err() {
            return Err(ReadTicketAdoptionError {
                error: ViewError::QueueRejected,
                job: OwnedReadTicketJob {
                    capability: capability.clone(),
                    work,
                    on_failure,
                    view_generation,
                },
            });
        }
        match source.jobs.spawn_guarded_recover(work, on_failure) {
            Ok(slot) => {
                reads.push(Arc::downgrade(&slot));
                drop(reads);
                Ok(ReadTicketTaskReceipt {
                    slot: Arc::downgrade(&slot),
                })
            }
            Err((_, work, on_failure)) => Err(ReadTicketAdoptionError {
                error: ViewError::QueueRejected,
                job: OwnedReadTicketJob {
                    capability: capability.clone(),
                    work,
                    on_failure,
                    view_generation,
                },
            }),
        }
    }
}
impl<P, L, G, N> NativeCoordinator<P, L, G, N>
where
    P: crate::application::native_dispatch::NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + crate::application::native_dispatch::NativeApprovalRepository,
{
    pub(super) fn view_context(
        self: &Arc<Self>,
        source: &Arc<SourceSlot<P, L>>,
        connection: &P::Source,
    ) -> ViewSourceContext<P> {
        let access = Arc::new(OriginalReadAccess {
            core: Arc::downgrade(self),
            source: Arc::downgrade(source),
            scope: self.protocol.source_scope(connection),
        });
        ViewSourceContext {
            source: connection.clone(),
            pre: Arc::clone(&source.pre),
            resources: access.clone(),
            registrar: access,
        }
    }
}
