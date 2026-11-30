//! Native session delete coordination over original ACP sources, capacity, and session tree owners.
#![allow(
    clippy::significant_drop_tightening,
    reason = "Explicit lock ordering mirrors resource close and import rollback paths"
)]
use super::{
    Arc, DispatchError, EncodedPromptFrame, LifecycleKind, NativeApprovalPort,
    NativeControlRepository, NativeCoordinator, NativeDispatchRepository, NativeResourceRepository,
    NativeRuntimeHandle, NativeSessionKey, Ordering, OwnedNativeSource, PromptTicket,
    ReadConfigurationPort, ReservedPrompt, ResponseWait, SourceLaunchPort, TransportFact,
    runtime::{LifecycleOperation, LifecycleResponseValue, SourceSlot},
    source::SourceBoundary,
};
use crate::{
    application::queue_owner::ReadTargetProof,
    domain::native_dispatch::{
        NativeDeleteCapability, NativeProtocolFailure, NativeSourceCapabilities,
    },
};

type DeleteSlotMatch<P> = (
    NativeSessionKey,
    Option<Arc<super::runtime::ResourceSlot<P>>>,
    Option<Arc<super::capacity::CapacityResource<P>>>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeDeleteDispatchOutcome {
    Confirmed {
        outcome_code: Option<i64>,
    },
    ScopeChangedRejected {
        code: i64,
    },
    FailedBeforeDispatch {
        code: Option<i64>,
        dispatch: DispatchError,
    },
    DispatchUnknown {
        dispatch: DispatchError,
    },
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
    /// Probes native source capabilities for deletion without loading any session into memory.
    ///
    /// # Errors
    /// Returns runtime, configuration, launch, or initialization errors.
    pub(crate) async fn probe_delete_capability(
        &self,
        read_proof: ReadTargetProof,
    ) -> Result<NativeSourceCapabilities, DispatchError> {
        self.core.running()?;
        let key = read_proof.native().clone();
        if let Some(conn) = self.active_live_source(&key)
            && let Some(caps) = self.core.protocol.source_capabilities(&conn)
        {
            return Ok(caps);
        }
        let configured = self.core.configuration.resolve_read(&read_proof).await?;
        let plan = Arc::new(configured.into_source());
        let slot = self.core.ensure_source_slot(plan)?;
        let slot_clone = Arc::clone(&slot);
        let core = Arc::clone(&self.core);
        let proto = self
            .core
            .run_source_job(slot, async move {
                core.initialize_probe_source(&slot_clone, || Ok(())).await
            })
            .await?;
        self.core
            .protocol
            .source_capabilities(&proto)
            .ok_or(DispatchError::ProtocolUnavailable)
    }

    /// Flushes pending async tree observations and returns confirmed child keys for `root`
    /// sorted and deduplicated by `native_id`.
    ///
    /// # Errors
    /// Returns storage or tree verification errors.
    pub(crate) async fn list_confirmed_tree_children(
        &self,
        root: &NativeSessionKey,
    ) -> Result<Vec<NativeSessionKey>, DispatchError> {
        self.core.running()?;
        self.core
            .flush_source_tree_observations(root.source().0)
            .await?;
        let paths = self
            .core
            .repository
            .session_tree_members(root, &self.core.deadline()?)
            .await?;
        let mut children: Vec<NativeSessionKey> = paths
            .into_iter()
            .filter_map(|p| (p.subject != *root).then_some(p.subject))
            .collect();
        children.sort_by(|a, b| a.native_id().cmp(b.native_id()));
        children.dedup_by(|a, b| a.native_id() == b.native_id());
        Ok(children)
    }

    /// Synchronously seals all live protocol views and hybrid preloaded flags for deleted `keys`.
    pub(crate) fn seal_live_views_for_keys(&self, keys: &[NativeSessionKey]) {
        let Ok(sources) = self.core.sources.lock() else {
            return;
        };
        let active: Vec<Arc<SourceSlot<P, L>>> = sources
            .iter()
            .filter(|s| !s.pre.authority.closed.load(Ordering::Acquire))
            .cloned()
            .collect();
        drop(sources);
        for source in active {
            for key in keys {
                source.view_attachment.seal_target(key);
            }
        }
    }

    /// Releases every active live/capacity holder for `members` (`[root, ...cascaded_children]`)
    /// before dispatching `session/delete`. Sibling sessions on non-closeable sources prevent
    /// source-wide shutdown and fail with `ResourceUnconfirmed` (`failed_before_dispatch`).
    ///
    /// # Errors
    /// Returns [`DispatchError`] if release cannot be confirmed safely without harming siblings.
    pub(crate) async fn prepare_release_for_delete(
        &self,
        members: &[NativeSessionKey],
    ) -> Result<(), DispatchError> {
        self.core.running()?;
        self.core.prepare_release_for_delete_inner(members).await
    }

    /// Dispatches `session/delete` on an initialized source and classifies the outcome without ever
    /// re-dispatching after the wire write boundary has been entered.
    pub(crate) async fn dispatch_native_delete(
        &self,
        read_proof: ReadTargetProof,
        root: &NativeSessionKey,
        scope_targets: &[String],
        scope_digest: &str,
    ) -> NativeDeleteDispatchOutcome {
        self.core
            .dispatch_native_delete_inner(read_proof, root, scope_targets, scope_digest)
            .await
    }
}

impl<P, L, G, N> NativeCoordinator<P, L, G, N>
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
    pub(super) async fn prepare_release_for_delete_inner(
        self: &Arc<Self>,
        members: &[NativeSessionKey],
    ) -> Result<(), DispatchError> {
        let sources: Vec<Arc<SourceSlot<P, L>>> = {
            let guard = self.sources.lock().map_err(|_| DispatchError::Stopped)?;
            guard
                .iter()
                .filter(|s| !s.pre.authority.closed.load(Ordering::Acquire))
                .cloned()
                .collect()
        };

        for source in sources {
            let matching: Vec<DeleteSlotMatch<P>> = members
                .iter()
                .filter_map(|key| {
                    let res = source
                        .targets
                        .lock()
                        .ok()
                        .and_then(|t| t.get(key).cloned())
                        .filter(|r| !r.pre.authority.closed.load(Ordering::Acquire));
                    let cap = source
                        .capacity
                        .lock()
                        .ok()
                        .and_then(|c| c.get(key).cloned())
                        .filter(|c| !c.pre.authority.closed.load(Ordering::Acquire));
                    (res.is_some() || cap.is_some()).then(|| (key.clone(), res, cap))
                })
                .collect();
            if matching.is_empty() {
                continue;
            }

            let close_supported = source
                .source
                .get()
                .and_then(|conn| self.protocol.source_capabilities(conn))
                .is_some_and(|c| c.close);

            if !close_supported {
                let has_sibling_target = source
                    .targets
                    .lock()
                    .map_err(|_| DispatchError::Stopped)?
                    .iter()
                    .any(|(k, r)| {
                        !members.contains(k) && !r.pre.authority.closed.load(Ordering::Acquire)
                    });
                let has_sibling_cap = source
                    .capacity
                    .lock()
                    .map_err(|_| DispatchError::Stopped)?
                    .iter()
                    .any(|(k, c)| {
                        !members.contains(k) && !c.pre.authority.closed.load(Ordering::Acquire)
                    });
                if has_sibling_target || has_sibling_cap {
                    return Err(DispatchError::ResourceUnconfirmed);
                }

                let mut records = Vec::new();
                for (_, _, maybe_cap) in &matching {
                    if let Some(cap) = maybe_cap
                        && let Some(rec) = cap
                            .record
                            .lock()
                            .map_err(|_| DispatchError::Stopped)?
                            .clone()
                    {
                        records.push(rec);
                    }
                }
                self.fail_source(&source, DispatchError::Stopped);
                Self::request_source_metadata_retry(&source);
                let deadline = self.effective_close_deadline(&source)?;
                self.wait_source_metadata_closed(&source, deadline).await?;
                for record in records {
                    match self
                        .repository
                        .release_rolled_back_import_capacity(&record, &self.deadline()?)
                        .await
                    {
                        Ok(()) | Err(DispatchError::Conflict) => {}
                        Err(error) => return Err(error),
                    }
                }
                for (key, _, _) in &matching {
                    self.session_control.clear_on_capacity_closed(key);
                }
                continue;
            }

            for (key, maybe_res, maybe_cap) in matching {
                self.release_single_member_for_delete(&source, &key, maybe_res, maybe_cap)
                    .await?;
            }
        }
        Ok(())
    }

    async fn release_single_member_for_delete(
        self: &Arc<Self>,
        source: &Arc<SourceSlot<P, L>>,
        key: &NativeSessionKey,
        maybe_resource: Option<Arc<super::runtime::ResourceSlot<P>>>,
        maybe_capacity: Option<Arc<super::capacity::CapacityResource<P>>>,
    ) -> Result<(), DispatchError> {
        if let Some(resource) = maybe_resource {
            if resource.loaded.get().is_none() {
                return self
                    .close_rejected_unloaded_resource(source, &resource, None)
                    .await;
            }
            let core = Arc::clone(self);
            let slot_clone = Arc::clone(source);
            let res_clone = Arc::clone(&resource);
            let cap_clone = maybe_capacity.clone();
            self.run_source_job(Arc::clone(source), async move {
                core.release_installed_target(&slot_clone, &res_clone)
                    .await?;
                if let Some(cap) = cap_clone {
                    core.join_capacity_reads(&slot_clone, &cap).await?;
                }
                Ok(())
            })
            .await?;
        } else if let Some(cap) = &maybe_capacity {
            let core = Arc::clone(self);
            let slot_clone = Arc::clone(source);
            let cap_clone = Arc::clone(cap);
            self.run_source_job(Arc::clone(source), async move {
                core.close_capacity_only(&slot_clone, &cap_clone).await?;
                core.join_capacity_reads(&slot_clone, &cap_clone).await
            })
            .await?;
        }

        if let Some(cap) = &maybe_capacity {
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

    async fn prepare_delete_source_connection(
        self: &Arc<Self>,
        read_proof: ReadTargetProof,
    ) -> Result<(Arc<SourceSlot<P, L>>, P::Source), NativeDeleteDispatchOutcome> {
        self.running().map_err(
            |dispatch| NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                code: None,
                dispatch,
            },
        )?;
        let configured =
            self.configuration
                .resolve_read(&read_proof)
                .await
                .map_err(
                    |dispatch| NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                        code: None,
                        dispatch,
                    },
                )?;
        let slot = self
            .ensure_source_slot(Arc::new(configured.into_source()))
            .map_err(
                |dispatch| NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                },
            )?;
        let core = Arc::clone(self);
        let slot_init = Arc::clone(&slot);
        let connection = self
            .run_source_job(Arc::clone(&slot), async move {
                core.initialize_probe_source(&slot_init, || Ok(())).await
            })
            .await
            .map_err(
                |dispatch| NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                },
            )?;
        let Some(caps) = self.protocol.source_capabilities(&connection) else {
            return Err(NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                code: None,
                dispatch: DispatchError::ProtocolUnavailable,
            });
        };
        if caps.delete_capability() != NativeDeleteCapability::VerifiedFixedScope {
            return Err(NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                code: None,
                dispatch: DispatchError::ProtocolFault(
                    NativeProtocolFailure::UnsupportedCapability,
                ),
            });
        }
        Ok((slot, connection))
    }

    async fn await_delete_response(
        self: &Arc<Self>,
        slot: Arc<SourceSlot<P, L>>,
        operation: Arc<LifecycleOperation<P>>,
        ticket: Arc<P::Ticket>,
        rpc: super::RpcScalar,
        root: &NativeSessionKey,
        deadline: tokio::time::Instant,
    ) -> NativeDeleteDispatchOutcome {
        let Ok(transport) = tokio::time::timeout_at(deadline, ticket.wait()).await else {
            return NativeDeleteDispatchOutcome::DispatchUnknown {
                dispatch: DispatchError::ProtocolFault(NativeProtocolFailure::Deadline),
            };
        };
        match transport {
            TransportFact::Zero { .. } => {
                if let Ok(mut ops) = slot.operations.lock() {
                    ops.remove(&rpc);
                }
                NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch: DispatchError::ProtocolRejected,
                }
            }
            TransportFact::Unknown { .. } => NativeDeleteDispatchOutcome::DispatchUnknown {
                dispatch: DispatchError::ProtocolFault(NativeProtocolFailure::DeliveryUnknown),
            },
            TransportFact::Written => {
                let response =
                    match tokio::time::timeout_at(deadline, self.wait_response(&slot, &operation))
                        .await
                    {
                        Ok(Ok(resp)) => resp,
                        Ok(Err(dispatch)) => {
                            return NativeDeleteDispatchOutcome::DispatchUnknown { dispatch };
                        }
                        Err(_) => {
                            return NativeDeleteDispatchOutcome::DispatchUnknown {
                                dispatch: DispatchError::ProtocolFault(
                                    NativeProtocolFailure::Deadline,
                                ),
                            };
                        }
                    };
                match response.value {
                    LifecycleResponseValue::Deleted(session)
                        if session.as_ref() == root.native_id() =>
                    {
                        NativeDeleteDispatchOutcome::Confirmed { outcome_code: None }
                    }
                    LifecycleResponseValue::Deleted(_) => {
                        NativeDeleteDispatchOutcome::DispatchUnknown {
                            dispatch: DispatchError::ProtocolRejected,
                        }
                    }
                    LifecycleResponseValue::Error {
                        scope_changed: true,
                        code,
                        ..
                    } => NativeDeleteDispatchOutcome::ScopeChangedRejected { code },
                    LifecycleResponseValue::Error {
                        not_found: true,
                        occupied: false,
                        code,
                        ..
                    } => NativeDeleteDispatchOutcome::Confirmed {
                        outcome_code: Some(code),
                    },
                    LifecycleResponseValue::Error { code, occupied, .. } => {
                        NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                            code: Some(code),
                            dispatch: if occupied {
                                DispatchError::ProtocolFault(
                                    NativeProtocolFailure::ExternalSessionOccupied,
                                )
                            } else {
                                DispatchError::ProtocolRejected
                            },
                        }
                    }
                    _ => NativeDeleteDispatchOutcome::DispatchUnknown {
                        dispatch: DispatchError::ProtocolRejected,
                    },
                }
            }
        }
    }

    pub(super) async fn dispatch_native_delete_inner(
        self: &Arc<Self>,
        read_proof: ReadTargetProof,
        root: &NativeSessionKey,
        scope_targets: &[String],
        scope_digest: &str,
    ) -> NativeDeleteDispatchOutcome {
        let (slot, connection) = match self.prepare_delete_source_connection(read_proof).await {
            Ok(ready) => ready,
            Err(outcome) => return outcome,
        };
        let deadline = match super::NativeRuntimeOptions::at(self.options.metadata_wait) {
            Ok(d) => d,
            Err(dispatch) => {
                return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                };
            }
        };
        let reservation = match self.protocol.reserve_delete(
            &connection,
            root,
            scope_targets,
            scope_digest,
            ResponseWait::At(deadline),
        ) {
            Ok(r) => r,
            Err(dispatch) => {
                return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                };
            }
        };
        let rpc = reservation.rpc().clone();
        let frame = match reservation.encode() {
            Ok(f) => f,
            Err(dispatch) => {
                return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                };
            }
        };
        let frame_len = match frame.byte_len_checked() {
            Ok(len) => len,
            Err(dispatch) => {
                return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                    code: None,
                    dispatch,
                };
            }
        };
        let operation = Arc::new(LifecycleOperation::<P>::new(
            rpc.clone(),
            LifecycleKind::Delete,
            frame_len,
            self.clock.unix_millis(),
        ));
        if let Ok(mut ops) = slot.operations.lock() {
            ops.insert(rpc.clone(), Arc::clone(&operation));
        } else {
            return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                code: None,
                dispatch: DispatchError::Stopped,
            };
        }

        let scope = self.protocol.source_scope(&connection);
        let boundary = Arc::new(SourceBoundary {
            scope,
            source: Arc::clone(&slot.pre.authority),
            resource: None,
            kind: LifecycleKind::Delete,
            rpc: rpc.clone(),
        });
        let ticket =
            match self
                .protocol
                .enqueue_delete(&connection, reservation, frame, boundary, deadline)
            {
                Ok(t) => Arc::new(t),
                Err(rejected) => {
                    if let Ok(mut ops) = slot.operations.lock() {
                        ops.remove(&rpc);
                    }
                    return NativeDeleteDispatchOutcome::FailedBeforeDispatch {
                        code: None,
                        dispatch: rejected.error,
                    };
                }
            };

        self.await_delete_response(slot, operation, ticket, rpc, root, deadline)
            .await
    }
}
