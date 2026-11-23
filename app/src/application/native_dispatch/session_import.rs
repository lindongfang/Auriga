//! Explicit native session import helpers over original capacity, source, and closure owners.
#![allow(
    clippy::significant_drop_tightening,
    reason = "Explicit lock ordering mirrors source and resource close paths"
)]
use super::{
    Arc, ConfigurationPort, ConvergenceKind, ConvergenceMetadata, ConvergenceProbe, DispatchError,
    EntityId, NativeApprovalPort, NativeControlRepository, NativeCoordinator,
    NativeDispatchRepository, NativeResourceRepository, NativeRuntimeHandle, NativeSessionKey,
    Ordering, OwnedNativeSource, PromptTicket, ReadConfigurationPort, ResourceCloseBasis,
    ResourceCloseStage, ResourceClosureProof, SessionTreePath, SourceLaunchPort,
    SourceReadSelectionProof, StoredTransport, TransportFact, TransportProgress,
    resource_origin::ResourceTargetOrigin,
    runtime::{ResourceSlot, SourceSlot},
};
use crate::{
    application::queue_owner::ReadTargetProof,
    domain::{native_dispatch::NativeSourceCapabilities, source_sessions::SourceLaunchSelection},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImportEnsureOutcome {
    pub newly_loaded: bool,
    pub capabilities: NativeSourceCapabilities,
}

impl<P, L, G, N> NativeCoordinator<P, L, G, N>
where
    P: NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + super::NativeApprovalRepository,
{
    #[expect(
        clippy::too_many_lines,
        reason = "NB5 convergence closure and resource cleanup stay linear in one owner path"
    )]
    pub(super) async fn close_rejected_unloaded_resource(
        self: &Arc<Self>,
        source: &Arc<SourceSlot<P, L>>,
        resource: &Arc<ResourceSlot<P>>,
        error_code: Option<i64>,
    ) -> Result<(), DispatchError> {
        let native = resource.pre.native().clone();
        let capacity = source
            .capacity
            .lock()
            .map_err(|_| DispatchError::Stopped)?
            .get(&native)
            .filter(|cap| Arc::ptr_eq(&cap.pre.authority, &resource.pre.authority))
            .cloned();
        let operation = resource
            .load
            .lock()
            .map_err(|_| DispatchError::Stopped)?
            .clone();
        let row = self
            .repository
            .inspect_resource(&resource.pre, &self.deadline()?)
            .await?;

        let written = operation.as_ref().is_some_and(|op| {
            op.ticket
                .lock()
                .ok()
                .and_then(|t| t.as_ref().map(|t| t.progress()))
                == Some(TransportProgress::Finished(TransportFact::Written))
        }) || row.as_ref().is_some_and(|r| {
            r.transport == Some(StoredTransport::Terminal(TransportFact::Written))
        });

        if written {
            let op = operation.ok_or(DispatchError::ResourceUnconfirmed)?;
            let resp = op
                .response
                .lock()
                .map_err(|_| DispatchError::Stopped)?
                .clone()
                .ok_or(DispatchError::ResourceUnconfirmed)?;
            let convergence = {
                let mut value = resource
                    .convergence
                    .lock()
                    .map_err(|_| DispatchError::Stopped)?;
                if value.is_none() {
                    let conv_id = Self::new_id()?;
                    let fingerprint = super::source::metadata_stamp(
                        b"native-load-rejected-closed",
                        conv_id,
                        resp.sequence,
                        resp.receipt ^ error_code.unwrap_or(0).cast_unsigned(),
                    );
                    *value = Some(Arc::new(ConvergenceProbe {
                        metadata: ConvergenceMetadata {
                            id: conv_id,
                            requirement: Self::new_id()?,
                            resource: resource.pre.metadata.clone(),
                            owner_order: 0,
                            kind: ConvergenceKind::NativeTargetClosedVerified,
                            fingerprint,
                            at: self.clock.unix_millis(),
                        },
                        authority: resource.pre.authority.clone(),
                    }));
                }
                value.clone().ok_or(DispatchError::ResourceUnconfirmed)?
            };
            self.repository
                .record_convergence(&convergence, &self.context(), &self.deadline()?)
                .await?;
            let proof = {
                let current = resource
                    .release
                    .lock()
                    .map_err(|_| DispatchError::Stopped)?
                    .clone();
                if let Some(proof) = current {
                    proof
                } else {
                    let expected = self
                        .repository
                        .inspect_resource(&resource.pre, &self.deadline()?)
                        .await?
                        .ok_or(DispatchError::InvalidResource)?;
                    let proof = Arc::new(ResourceClosureProof {
                        resource: resource.pre.clone(),
                        expected,
                        basis: ResourceCloseBasis::TargetNativeConverged,
                        stage: ResourceCloseStage::Loading,
                        fingerprint: convergence.metadata.fingerprint,
                        at: self.clock.unix_millis(),
                    });
                    *resource
                        .release
                        .lock()
                        .map_err(|_| DispatchError::Stopped)? = Some(proof.clone());
                    proof
                }
            };
            self.repository
                .record_resource_closed(&resource.pre, &proof, &self.context(), &self.deadline()?)
                .await?;
            resource.pre.authority.closed.store(true, Ordering::SeqCst);
            source.view_attachment.seal_target(&native);
            self.environment
                .retire_closed_target(&native, &resource.target);
        } else {
            self.abandon_unloaded_resource(source, resource).await?;
        }

        if let Some(cap) = capacity.as_ref() {
            cap.pre.authority.closed.store(true, Ordering::Release);
            self.join_capacity_reads(source, cap).await?;
            let record = cap
                .record
                .lock()
                .map_err(|_| DispatchError::Stopped)?
                .clone();
            if let Some(record) = record {
                self.capacity_closed(cap, &record).await?;
                match self
                    .repository
                    .release_rolled_back_import_capacity(&record, &self.deadline()?)
                    .await
                {
                    Ok(()) | Err(DispatchError::Conflict) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        if let Ok(mut targets) = source.targets.lock()
            && targets
                .get(&native)
                .is_some_and(|entry| Arc::ptr_eq(entry, resource))
        {
            targets.remove(&native);
        }
        if let Some(cap) = capacity.as_ref()
            && let Ok(mut caps) = source.capacity.lock()
            && caps
                .get(&native)
                .is_some_and(|entry| Arc::ptr_eq(entry, cap))
        {
            caps.remove(&native);
        }
        if let Ok(mut activity) = source.capacity_activity.lock() {
            activity.forget_closed(native.native_id());
        }
        self.session_control.clear_on_capacity_closed(&native);
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "4-step import rollback and unsupported-close handling stay linear in one owner path"
    )]
    pub(crate) async fn rollback_imported_resource(
        self: &Arc<Self>,
        key: &NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> Result<(), DispatchError> {
        let close_supported = capabilities.close;

        let slot = {
            let sources = self.sources.lock().map_err(|_| DispatchError::Stopped)?;
            sources.iter().find_map(|s| {
                if s.pre.authority.closed.load(Ordering::Acquire) {
                    return None;
                }
                let has_target = s.targets.lock().ok().and_then(|t| t.get(key).cloned());
                let has_cap = s.capacity.lock().ok().and_then(|c| c.get(key).cloned());
                if has_target.is_some() || has_cap.is_some() {
                    Some((s.clone(), has_target, has_cap))
                } else {
                    None
                }
            })
        };
        let Some((source, maybe_resource, maybe_capacity)) = slot else {
            return Ok(());
        };

        if !close_supported {
            let other_targets = source
                .targets
                .lock()
                .map_err(|_| DispatchError::Stopped)?
                .iter()
                .any(|(k, r)| k != key && !r.pre.authority.closed.load(Ordering::Acquire));
            let other_caps = source
                .capacity
                .lock()
                .map_err(|_| DispatchError::Stopped)?
                .iter()
                .any(|(k, c)| k != key && !c.pre.authority.closed.load(Ordering::Acquire));
            if other_targets || other_caps {
                return Err(DispatchError::ImportCleanupUnconfirmed);
            }
            let record = match maybe_capacity.as_ref() {
                Some(cap) => cap
                    .record
                    .lock()
                    .map_err(|_| DispatchError::Stopped)?
                    .clone(),
                None => None,
            };
            self.fail_source(&source, DispatchError::Stopped);
            Self::request_source_metadata_retry(&source);
            let deadline = self
                .effective_close_deadline(&source)
                .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
            self.wait_source_metadata_closed(&source, deadline)
                .await
                .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
            if let Some(record) = record {
                self.repository
                    .release_rolled_back_import_capacity(&record, &self.deadline()?)
                    .await
                    .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
            }
            self.session_control.clear_on_capacity_closed(key);
            return Ok(());
        }

        let cap = maybe_capacity.ok_or(DispatchError::ImportCleanupUnconfirmed)?;
        let record = cap
            .record
            .lock()
            .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?
            .clone()
            .ok_or(DispatchError::ImportCleanupUnconfirmed)?;

        if let Some(resource) = maybe_resource {
            if resource.loaded.get().is_none() {
                self.close_rejected_unloaded_resource(&source, &resource, None)
                    .await
                    .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
                return Ok(());
            }
            let core = self.clone();
            let slot_clone = source.clone();
            let res_clone = resource.clone();
            let cap_clone = cap.clone();
            self.run_source_job(source.clone(), async move {
                core.release_installed_target(&slot_clone, &res_clone)
                    .await?;
                core.join_capacity_reads(&slot_clone, &cap_clone).await
            })
            .await
            .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
        } else {
            let core = self.clone();
            let slot_clone = source.clone();
            let cap_clone = cap.clone();
            self.run_source_job(source.clone(), async move {
                core.close_capacity_only(&slot_clone, &cap_clone).await?;
                core.join_capacity_reads(&slot_clone, &cap_clone).await
            })
            .await
            .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
        }

        self.capacity_closed(&cap, &record)
            .await
            .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
        self.repository
            .release_rolled_back_import_capacity(&record, &self.deadline()?)
            .await
            .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;

        if let Ok(mut targets) = source.targets.lock() {
            targets.remove(key);
        }
        if let Ok(mut caps) = source.capacity.lock() {
            caps.remove(key);
        }
        if let Ok(mut activity) = source.capacity_activity.lock() {
            activity.forget_closed(key.native_id());
        }
        source.view_attachment.seal_target(key);
        self.session_control.clear_on_capacity_closed(key);
        Ok(())
    }
}

impl<P, L, G, N> NativeRuntimeHandle<P, L, G, N>
where
    P: NativeApprovalPort,
    L: SourceLaunchPort,
    L::Owned: OwnedNativeSource<Streams = P::Streams>,
    G: ReadConfigurationPort<LaunchPlan = L::Plan, Setup = P::Setup>,
    N: NativeResourceRepository
        + NativeDispatchRepository
        + NativeControlRepository
        + super::NativeApprovalRepository,
{
    pub(crate) async fn validate_source_selection(
        &self,
        proof: &SourceReadSelectionProof,
    ) -> Result<(), DispatchError> {
        self.verify_cold_source_read(proof).await.map(|_| ())
    }

    pub(crate) async fn probe_source_capabilities(
        &self,
        selection: &SourceLaunchSelection,
        proof: SourceReadSelectionProof,
    ) -> Result<NativeSourceCapabilities, DispatchError> {
        self.core.running()?;
        proof.require_current()?;
        if let Some(caps) = self.live_source_capabilities(selection) {
            return Ok(caps);
        }
        let (proto, _) = self.probe_source_read(proof).await?;
        self.core
            .protocol
            .source_capabilities(&proto)
            .ok_or(DispatchError::ProtocolUnavailable)
    }

    pub(crate) fn live_source_capabilities(
        &self,
        selection: &SourceLaunchSelection,
    ) -> Option<NativeSourceCapabilities> {
        let sources = self.core.sources.lock().ok()?;
        sources.iter().find_map(|s| {
            if s.pre.authority.closed.load(Ordering::Acquire)
                || s.pre.authority.closing.load(Ordering::Acquire)
                || s.plan.source_id != selection.source
                || s.plan.workspace != selection.workspace
                || s.plan.harness != selection.harness
                || s.plan.configuration.identity != selection.profile.id()
                || s.plan.configuration.revision != selection.profile.revision()
            {
                return None;
            }
            s.source
                .get()
                .and_then(|conn| self.core.protocol.source_capabilities(conn))
        })
    }

    pub(crate) async fn flush_source_tree_observations(
        &self,
        source_id: EntityId,
    ) -> Result<(), DispatchError> {
        self.core.flush_source_tree_observations(source_id).await
    }

    pub(crate) async fn ensure_imported_target(
        &self,
        read_proof: ReadTargetProof,
        selection: &SourceLaunchSelection,
    ) -> Result<ImportEnsureOutcome, DispatchError> {
        self.core.running()?;
        self.core.queue.verify_read_target(&read_proof)?;
        let key = read_proof.native().clone();
        if self.is_session_slot_active(&key) {
            let caps = self
                .live_source_capabilities(selection)
                .or_else(|| {
                    self.active_live_source(&key)
                        .and_then(|conn| self.core.protocol.source_capabilities(&conn))
                })
                .ok_or(DispatchError::ProtocolUnavailable)?;
            return Ok(ImportEnsureOutcome {
                newly_loaded: false,
                capabilities: caps,
            });
        }
        let plan = self.core.configuration.resolve_read(&read_proof).await?;
        self.core.queue.verify_read_target(&read_proof)?;
        let (source, _resource) = match self
            .core
            .ensure_planned_resource(ResourceTargetOrigin::Read(read_proof), plan, None)
            .await
        {
            Ok(pair) => pair,
            Err(DispatchError::ProtocolRejected) => {
                let pending = {
                    let sources = self
                        .core
                        .sources
                        .lock()
                        .map_err(|_| DispatchError::Stopped)?;
                    sources.iter().find_map(|s| {
                        if s.pre.authority.closed.load(Ordering::Acquire) {
                            return None;
                        }
                        s.targets.lock().ok().and_then(|t| {
                            t.get(&key)
                                .filter(|r| {
                                    !r.pre.authority.closed.load(Ordering::Acquire)
                                        && r.loaded.get().is_none()
                                })
                                .map(|r| (s.clone(), r.clone()))
                        })
                    })
                };
                if let Some((slot, res)) = pending {
                    self.core
                        .close_rejected_unloaded_resource(&slot, &res, None)
                        .await
                        .map_err(|_| DispatchError::ImportCleanupUnconfirmed)?;
                }
                return Err(DispatchError::ProtocolRejected);
            }
            Err(err) => return Err(err),
        };
        let conn = source
            .source
            .get()
            .ok_or(DispatchError::ProtocolUnavailable)?;
        let caps = self
            .core
            .protocol
            .source_capabilities(conn)
            .ok_or(DispatchError::ProtocolUnavailable)?;
        Ok(ImportEnsureOutcome {
            newly_loaded: true,
            capabilities: caps,
        })
    }

    pub(crate) async fn rollback_imported_resource(
        &self,
        key: &NativeSessionKey,
        capabilities: NativeSourceCapabilities,
    ) -> Result<(), DispatchError> {
        self.core
            .rollback_imported_resource(key, capabilities)
            .await
    }

    pub(crate) async fn record_imported_native_root(
        &self,
        native: &NativeSessionKey,
        target_id: EntityId,
        adopted_by_client_id: EntityId,
        adopted_at_ms: i64,
    ) -> Result<bool, DispatchError> {
        self.core
            .repository
            .record_imported_native_root(
                native,
                target_id,
                adopted_by_client_id,
                adopted_at_ms,
                &self.core.deadline()?,
            )
            .await
    }

    pub(crate) async fn delete_tentative_imported_root(
        &self,
        native: &NativeSessionKey,
        target_id: EntityId,
    ) -> Result<(), DispatchError> {
        self.core
            .repository
            .delete_tentative_imported_root(native, target_id, &self.core.deadline()?)
            .await
    }

    pub(crate) async fn raw_session_parent(
        &self,
        native: &NativeSessionKey,
    ) -> Result<Option<NativeSessionKey>, DispatchError> {
        self.core
            .repository
            .raw_session_parent(native, &self.core.deadline()?)
            .await
    }

    pub(crate) async fn resolve_session_tree(
        &self,
        native: &NativeSessionKey,
    ) -> Result<SessionTreePath, DispatchError> {
        self.core
            .repository
            .resolve_session_tree(native, &self.core.deadline()?)
            .await
    }

    pub(crate) async fn lookup_target_by_native(
        &self,
        native: &NativeSessionKey,
    ) -> Result<Option<EntityId>, DispatchError> {
        self.core
            .repository
            .lookup_target_by_native(native, &self.core.deadline()?)
            .await
    }

    pub(crate) async fn trusted_client_display_name(
        &self,
        client_id: EntityId,
    ) -> Result<Option<String>, DispatchError> {
        self.core
            .repository
            .trusted_client_display_name(client_id, &self.core.deadline()?)
            .await
    }

    pub(crate) async fn record_control_security_audit(
        &self,
        actor: Option<EntityId>,
        action: &'static str,
        root: &NativeSessionKey,
        outcome_json: String,
        occurred_at: i64,
    ) -> Result<(), DispatchError> {
        self.core
            .repository
            .record_control_security_audit(
                actor,
                action,
                root,
                outcome_json,
                occurred_at,
                &self.core.deadline()?,
            )
            .await
    }
}
