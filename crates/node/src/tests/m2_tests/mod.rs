//! M2-1 & M2-2 控制面多端协同、主子会话树、零进程历史分页、严格权限审批与 Blob 租约单测。
//!
//! 覆盖：`CSTR-006`（内存存储）、`SESS-007`~`SESS-013`、`SESS-042`~`SESS-049`、`SESS-063`~`SESS-066`、`APPR-001`~`APPR-004`。
#![allow(clippy::too_many_lines)]

#[cfg(feature = "test-support")]
mod blocked_replay;
#[path = "../../../../../testing/suites/session-execution/full_ring.rs"]
#[expect(
    clippy::manual_assert_eq,
    reason = "保留原夹具，断言失败不打印增量正文"
)]
mod full_ring;
mod lease_exchange;
mod receipts;
mod recovery_lifecycle;
mod recovery_tests;
mod recovery_watermark;
mod replay_boundaries;
mod replay_handoff;
mod revoke_goodbye;
mod watch_summary;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_protocol::{
    AccessScope, ApprovalCardPayload, ApprovalCardStatus, ApprovalDecideParams,
    ApprovalDecidedResult, BlobLeaseReleaseParams, ClientFrame, ClientKind, CommandOutcome,
    CommandPayload, CommandResponse, ContractErrorCategory, DeltaMergeMode, DeviceAssertion,
    DisconnectReason, EmptyCommandParams, HelloFrame, PermissionDecisionInput, ServerFrame,
    SessionArchiveParams, SessionCreateParams, SessionHistoryPageParams, SessionHistoryPageResult,
    SessionPromptParams, SessionRenameParams, SessionSubagentsListParams,
    SessionSubagentsListResult, SessionSummary, SubagentIndexEntry, SubagentStatus,
    SubscriptionTarget, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineHistoryItem,
    TimelineItemKind, TurnPageDirectionWire, WatchState, WatchTopic,
};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::app::{AppConfig, ControlPlaneApp};
use crate::domain::ops::{
    DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY, DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
    DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS, TwoTierIdempotencyService,
};
use crate::domain::session_hub::SessionResourcePolicy;
use crate::domain::trust::{
    DeviceSignatureVerifier, LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind, TrustGate,
};
use crate::ingress::{
    ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection,
};
use crate::ports::blob::{BlobLeasePort, InMemoryBlobLeasePort};
use crate::ports::control_store::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlBackupMetadata,
    ControlStore, ControlStoreError, InMemoryControlStore, NodeIdentityRecord, PairedDeviceRecord,
    PersistentIdempotencyEntry, PersistentIdempotencyLookup, SessionRecord, StoreReadiness,
    WorkspaceRecord,
};
use crate::ports::harness::{
    BoxFuture, HarnessLaunchSpec, HarnessPermissionDecision, HarnessPermissionOption,
    HarnessPermissionRequest, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
    OpenedHarnessSession,
};
use crate::ports::snapshot::{
    NoopSnapshotWriteSink, SnapshotReadSource, SnapshotRecoverySource, SnapshotRecoveryState,
    SnapshotWriteSink,
};

struct AlwaysValidVerifier;

impl DeviceSignatureVerifier for AlwaysValidVerifier {
    fn verify(&self, public_key: &[u8], _assertion: &DeviceAssertion) -> bool {
        !public_key.is_empty()
    }
}

struct UnavailableRecovery;

impl SnapshotRecoverySource for UnavailableRecovery {
    fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
        SnapshotRecoveryState::unavailable()
    }
}

struct FaultyControlStore {
    inner: Arc<dyn ControlStore>,
    writes: receipts::Writes,
    catalog_reads: recovery_tests::ReadProbe,
    fail_catalog_read: AtomicBool,
    unversioned: AtomicBool,
    session_reads: recovery_tests::ReadProbe,
    workspace_reads: recovery_tests::ReadProbe,
    fail_session_read: AtomicBool,
    lifecycle: recovery_lifecycle::LifecycleHooks,
    corrupt_approval: AtomicUsize,
    fail_idempotency_check: AtomicBool,
    fail_idempotency_write_once: AtomicBool,
    fail_approval_audit: AtomicBool,
    fail_approval_finalization_once: AtomicBool,
    approval_finalized: Notify,
    persistent_record_calls: AtomicUsize,
    update_title_calls: AtomicUsize,
}

impl FaultyControlStore {
    fn new() -> Self {
        Self {
            inner: Arc::new(InMemoryControlStore::new()),
            writes: receipts::Writes::default(),
            catalog_reads: recovery_tests::ReadProbe::default(),
            fail_catalog_read: AtomicBool::new(false),
            unversioned: AtomicBool::new(false),
            session_reads: recovery_tests::ReadProbe::default(),
            workspace_reads: recovery_tests::ReadProbe::default(),
            fail_session_read: AtomicBool::new(false),
            lifecycle: recovery_lifecycle::LifecycleHooks::default(),
            corrupt_approval: AtomicUsize::new(0),
            fail_idempotency_check: AtomicBool::new(false),
            fail_idempotency_write_once: AtomicBool::new(false),
            fail_approval_audit: AtomicBool::new(false),
            fail_approval_finalization_once: AtomicBool::new(false),
            approval_finalized: Notify::new(),
            persistent_record_calls: AtomicUsize::new(0),
            update_title_calls: AtomicUsize::new(0),
        }
    }
}

impl ControlStore for FaultyControlStore {
    fn session_catalog_revision(&self) -> Option<u64> {
        if self.unversioned.load(Ordering::SeqCst) {
            None
        } else {
            self.inner.session_catalog_revision()
        }
    }

    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
        self.inner.readiness()
    }

    fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError> {
        self.inner.register_workspace(record)
    }

    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
        let result = self.inner.get_workspace(workspace_id);
        self.workspace_reads.read(workspace_id);
        result
    }

    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        self.catalog_reads.read("workspaces");
        if self.fail_catalog_read.load(Ordering::SeqCst) {
            return Err(ControlStoreError::Unavailable(
                "injected catalog failure".into(),
            ));
        }
        self.inner.list_workspaces()
    }

    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError> {
        self.lifecycle.create_session(self.inner.as_ref(), record)
    }

    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError> {
        let result = if self.fail_session_read.load(Ordering::SeqCst) {
            Err(ControlStoreError::Unavailable(
                "injected read failure".into(),
            ))
        } else {
            self.inner.get_session(session_id)
        };
        self.session_reads.read(session_id);
        result
    }

    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        let result = self.inner.list_sessions(include_archived);
        self.catalog_reads
            .read(if include_archived { "all" } else { "active" });
        result
    }

    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.update_title_calls.fetch_add(1, Ordering::SeqCst);
        self.inner
            .update_session_title(session_id, title, updated_at_ms)
    }

    fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.inner
            .bind_native_session_id(session_id, native_session_id, updated_at_ms)
    }

    fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        if self.fail_idempotency_check.load(Ordering::SeqCst) {
            return Err(ControlStoreError::Unavailable("index".into()));
        }
        self.inner.has_persistent_key(client, request, now, window)
    }
    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
        let fault = self.corrupt_approval.load(Ordering::SeqCst);
        if request_id == "dec-ok" && fault != 0 {
            return Ok(PersistentIdempotencyLookup::Replay(
                crate::ports::control_store::Receipt::ApprovalDecide(ApprovalDecidedResult {
                    session_id: self.list_sessions(false).unwrap()[0].session_id.clone(),
                    approval_id: if fault == 1 { "other" } else { "appr-audit-1" }.into(),
                    applied: fault == 1,
                }),
            ));
        }
        if self.fail_idempotency_check.load(Ordering::SeqCst) {
            return Err(ControlStoreError::Unavailable(
                "injected idempotency failure".to_owned(),
            ));
        }
        self.inner.check_persistent_idempotency(
            client_id,
            request_id,
            fingerprint,
            now_ms,
            window_ms,
        )
    }

    fn record_persistent_idempotency(
        &self,
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError> {
        self.persistent_record_calls.fetch_add(1, Ordering::SeqCst);
        self.writes.observe(&entry);
        if self
            .fail_idempotency_write_once
            .swap(false, Ordering::SeqCst)
        {
            return Err(ControlStoreError::Unavailable(
                "injected idempotency write failure".to_owned(),
            ));
        }
        self.inner
            .record_persistent_idempotency(entry, max_per_client, prune_before_ms)
    }

    fn record_approval_audit(&self, record: ApprovalAuditRecord) -> Result<(), ControlStoreError> {
        if self.fail_approval_audit.load(Ordering::SeqCst) {
            return Err(ControlStoreError::Unavailable(
                "injected approval audit failure".to_owned(),
            ));
        }
        self.inner.record_approval_audit(record)
    }

    fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError> {
        if self
            .fail_approval_finalization_once
            .swap(false, Ordering::SeqCst)
        {
            return Err(ControlStoreError::Unavailable(
                "injected audit finalization failure".to_owned(),
            ));
        }
        self.inner
            .finalize_approval_audit(session_id, approval_id, committed)?;
        self.approval_finalized.notify_one();
        Ok(())
    }

    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
        self.inner.list_approval_audits(session_id)
    }

    fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.inner
            .set_session_archived(session_id, archived, updated_at_ms)
    }

    fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        self.inner
            .mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)
    }

    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        self.lifecycle
            .delete_session_hard(self.inner.as_ref(), session_id)
    }

    fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError> {
        self.inner
            .find_session_by_native_id(workspace_id, harness_id, native_session_id)
    }

    fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        self.inner
            .get_or_init_node_identity(default_node_id, default_fingerprint, now_ms)
    }

    fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        self.inner.rotate_node_identity_and_clear_paired_devices(
            new_node_id,
            new_fingerprint,
            now_ms,
        )
    }

    fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError> {
        self.inner.upsert_paired_device_record(record)
    }

    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        self.inner.list_paired_device_records()
    }

    fn approve_or_repair_device_record(
        &self,
        write: crate::ports::control_store::PairedDeviceWrite,
        sign_fn: crate::ports::control_store::TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError> {
        self.inner.approve_or_repair_device_record(write, sign_fn)
    }

    fn revoke_paired_device_record(
        &self,
        device_id: &str,
        updated_at_ms: i64,
        sign_fn: crate::ports::control_store::TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
        self.inner
            .revoke_paired_device_record(device_id, updated_at_ms, sign_fn)
    }

    fn backup_online_to_path(
        &self,
        dest_sqlite_path: &Path,
    ) -> Result<ControlBackupMetadata, ControlStoreError> {
        self.inner.backup_online_to_path(dest_sqlite_path)
    }

    fn upsert_push_target_record(
        &self,
        record: crate::ports::control_store::PushTargetRecord,
    ) -> Result<crate::ports::control_store::PushTargetRecord, ControlStoreError> {
        self.inner.upsert_push_target_record(record)
    }

    fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError> {
        self.inner.delete_push_target_for_client(client_device_id)
    }

    fn list_push_target_records(
        &self,
    ) -> Result<Vec<crate::ports::control_store::PushTargetRecord>, ControlStoreError> {
        self.inner.list_push_target_records()
    }
}

#[derive(Clone)]
enum InteractiveScript {
    Immediate,
    BlockUntilSignal {
        release_queue: Arc<Mutex<VecDeque<Arc<Notify>>>>,
    },
    RequestPermission {
        subagent_session_id: Option<String>,
        approval_id: String,
        tool_call_id: String,
        tool_name: String,
        options: Vec<HarnessPermissionOption>,
        finish_after_decision: bool,
        commit_decision: bool,
    },
}

struct InteractiveHarnessProbe {
    script: Mutex<InteractiveScript>,
    capability_calls: AtomicUsize,
    capability_read: Notify,
    default_model: Mutex<Option<String>>,
    start_calls: AtomicUsize,
    resume_calls: AtomicUsize,
    prompt_calls: AtomicUsize,
    recorded_prompts: Mutex<Vec<(String, Vec<String>)>>,
    recorded_decisions: Mutex<Vec<HarnessPermissionDecision>>,
    decision_notify: Notify,
    relay_cancel: Mutex<Option<CancellationToken>>,
}

impl InteractiveHarnessProbe {
    fn new(script: InteractiveScript) -> Arc<Self> {
        Arc::new(Self {
            script: Mutex::new(script),
            capability_calls: AtomicUsize::new(0),
            capability_read: Notify::new(),
            default_model: Mutex::new(None),
            start_calls: AtomicUsize::new(0),
            resume_calls: AtomicUsize::new(0),
            prompt_calls: AtomicUsize::new(0),
            recorded_prompts: Mutex::new(Vec::new()),
            recorded_decisions: Mutex::new(Vec::new()),
            decision_notify: Notify::new(),
            relay_cancel: Mutex::new(None),
        })
    }

    fn drop_events_channel(&self) {
        if let Ok(mut guard) = self.relay_cancel.lock()
            && let Some(tok) = guard.take()
        {
            tok.cancel();
        }
    }

    fn push_release_gate(&self) -> Arc<Notify> {
        let gate = Arc::new(Notify::new());
        if let Ok(guard) = self.script.lock()
            && let InteractiveScript::BlockUntilSignal { release_queue } = &*guard
            && let Ok(mut q) = release_queue.lock()
        {
            q.push_back(Arc::clone(&gate));
        }
        gate
    }
}

struct InteractiveSessionHandle {
    probe: Arc<InteractiveHarnessProbe>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
}

impl HarnessSessionHandle for InteractiveSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.probe.prompt_calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut list) = self.probe.recorded_prompts.lock() {
            list.push((text.to_owned(), attachment_blob_ids.to_vec()));
        }
        let script = self
            .probe
            .script
            .lock()
            .map_or(InteractiveScript::Immediate, |g| g.clone());
        let tx = self.events_tx.clone();
        let probe = Arc::clone(&self.probe);
        let prompt_text = text.to_owned();
        Box::pin(async move {
            match script {
                InteractiveScript::Immediate => {
                    tokio::spawn(async move {
                        let _ = tx
                            .send(HarnessStreamEvent::Delta {
                                background: false,
                                display: None,
                                item_key: "msg".to_owned(),
                                subagent_session_id: None,
                                kind: TimelineItemKind::AssistantMessage,
                                is_complete: true,
                                merge_mode: DeltaMergeMode::Append,
                                text_delta: Some(format!("ack:{prompt_text}")),
                            })
                            .await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                    });
                    Ok(())
                }
                InteractiveScript::BlockUntilSignal { release_queue } => {
                    let next_gate = release_queue
                        .lock()
                        .ok()
                        .and_then(|mut q| q.pop_front())
                        .unwrap_or_else(|| Arc::new(Notify::new()));
                    tokio::spawn(async move {
                        next_gate.notified().await;
                        let _ = tx
                            .send(HarnessStreamEvent::Delta {
                                background: false,
                                display: None,
                                item_key: format!("msg_{prompt_text}"),
                                subagent_session_id: None,
                                kind: TimelineItemKind::AssistantMessage,
                                is_complete: true,
                                merge_mode: DeltaMergeMode::Append,
                                text_delta: Some(prompt_text),
                            })
                            .await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                    });
                    Ok(())
                }
                InteractiveScript::RequestPermission {
                    subagent_session_id,
                    approval_id,
                    tool_call_id,
                    tool_name,
                    options,
                    finish_after_decision,
                    commit_decision,
                } => {
                    tokio::spawn(async move {
                        let (resp_tx, resp_rx) = oneshot::channel();
                        let (committed_tx, committed_rx) = oneshot::channel();
                        let _ = tx
                            .send(HarnessStreamEvent::PermissionRequested(
                                HarnessPermissionRequest {
                                    approval_id,
                                    subagent_session_id,
                                    tool_call_id,
                                    tool_name,
                                    options,
                                    responder: resp_tx,
                                    response_committed: committed_rx,
                                },
                            ))
                            .await;
                        if let Ok(decision) = resp_rx.await {
                            if let Ok(mut list) = probe.recorded_decisions.lock() {
                                list.push(decision);
                            }
                            let _ = committed_tx.send(commit_decision);
                            probe.decision_notify.notify_waiters();
                            if finish_after_decision {
                                let _ = tx
                                    .send(HarnessStreamEvent::TurnFinished {
                                        stop_reason: "end_turn".to_owned(),
                                    })
                                    .await;
                            }
                        }
                    });
                    Ok(())
                }
            }
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let tx = self.events_tx.clone();
        Box::pin(async move {
            let _ = tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async { Ok(()) })
    }
}

struct InteractiveHarnessPort {
    probe: Arc<InteractiveHarnessProbe>,
    gate_start: Mutex<Option<Arc<Notify>>>,
}

impl InteractiveHarnessPort {
    fn new(probe: Arc<InteractiveHarnessProbe>) -> Self {
        Self {
            probe,
            gate_start: Mutex::new(None),
        }
    }

    fn set_start_gate(&self, gate: Option<Arc<Notify>>) {
        if let Ok(mut g) = self.gate_start.lock() {
            *g = gate;
        }
    }
}

impl HarnessPort for InteractiveHarnessPort {
    fn capabilities(&self, _: &str) -> BoxFuture<'_, auriga_protocol::HarnessCapabilities> {
        Box::pin(async {
            self.probe.capability_calls.fetch_add(1, Ordering::SeqCst);
            self.probe.capability_read.notify_one();
            auriga_protocol::HarnessCapabilities {
                default_model: self.probe.default_model.lock().unwrap().clone(),
                ..Default::default()
            }
        })
    }

    fn start_session(
        &self,
        _spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let calls = self.probe.start_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let probe = Arc::clone(&self.probe);
        let gate = self.gate_start.lock().ok().and_then(|g| g.clone());
        Box::pin(async move {
            if let Some(g) = gate {
                g.notified().await;
            }
            let (inner_tx, mut inner_rx) = mpsc::channel(128);
            let (outer_tx, outer_rx) = mpsc::channel(128);
            let relay_tok = CancellationToken::new();
            if let Ok(mut slot) = probe.relay_cancel.lock() {
                *slot = Some(relay_tok.clone());
            }
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        () = relay_tok.cancelled() => break,
                        ev = inner_rx.recv() => {
                            let Some(ev) = ev else { break; };
                            if outer_tx.send(ev).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
            let handle = Arc::new(InteractiveSessionHandle {
                probe,
                events_tx: inner_tx,
            });
            Ok(OpenedHarnessSession {
                native_session_id: Some(format!("native-{calls}")),
                handle,
                events: outer_rx,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::new(),
            })
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        self.probe.resume_calls.fetch_add(1, Ordering::SeqCst);
        let fut = self.start_session(spec);
        Box::pin(async move {
            let mut opened = fut.await?;
            opened.native_session_id = Some(native_session_id);
            Ok(opened)
        })
    }
}

struct TestEnv {
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    store: Arc<FaultyControlStore>,
    blob_lease: Arc<InMemoryBlobLeasePort>,
    harness_probe: Arc<InteractiveHarnessProbe>,
    harness_port: Arc<InteractiveHarnessPort>,
    shutdown: CancellationToken,
}

fn build_env(
    script: InteractiveScript,
    policy: SessionResourcePolicy,
    ephemeral_cap: usize,
) -> TestEnv {
    build_env_with_store(
        script,
        policy,
        ephemeral_cap,
        Arc::new(FaultyControlStore::new()),
    )
}

fn build_env_with_store(
    script: InteractiveScript,
    policy: SessionResourcePolicy,
    ephemeral_cap: usize,
    store: Arc<FaultyControlStore>,
) -> TestEnv {
    let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
    let trust = Arc::new(TrustGate::new(
        0xCAFE,
        owner_id,
        Box::new(AlwaysValidVerifier),
    ));
    let blob_lease = Arc::new(InMemoryBlobLeasePort::new());
    let idempotency = Arc::new(TwoTierIdempotencyService::with_limits(
        Arc::clone(&store) as Arc<dyn ControlStore>,
        ephemeral_cap,
        DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
        DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
    ));
    let harness_probe = InteractiveHarnessProbe::new(script);
    let harness_port = Arc::new(InteractiveHarnessPort::new(Arc::clone(&harness_probe)));

    let mut cfg = AppConfig::new("node-m2-test");
    cfg.policy = policy;
    let app = Arc::new(ControlPlaneApp::with_services(
        cfg,
        trust,
        Arc::clone(&store) as Arc<dyn ControlStore>,
        Arc::new(UnavailableRecovery),
        Arc::new(NoopSnapshotWriteSink),
        Arc::clone(&harness_port) as Arc<dyn HarnessPort>,
        Arc::clone(&blob_lease) as Arc<dyn BlobLeasePort>,
        idempotency,
    ));
    TestEnv {
        app,
        registry: ConnectionRegistry::new(),
        store,
        blob_lease,
        harness_probe,
        harness_port,
        shutdown: CancellationToken::new(),
    }
}

struct TestClient {
    tx: mpsc::Sender<ClientFrame>,
    rx: mpsc::Receiver<ServerFrame>,
    buffered: VecDeque<ServerFrame>,
}

impl TestClient {
    fn new(tx: mpsc::Sender<ClientFrame>, rx: mpsc::Receiver<ServerFrame>) -> Self {
        Self {
            tx,
            rx,
            buffered: VecDeque::new(),
        }
    }

    async fn send(&self, frame: ClientFrame) {
        let _ = self.tx.send(frame).await;
    }

    async fn recv_cmd_outcome(&mut self, req_id: &str) -> CommandOutcome {
        if let Some(pos) = self.buffered.iter().position(
            |f| matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id == req_id),
        ) {
            let Some(ServerFrame::CommandResult { outcome, .. }) = self.buffered.remove(pos) else {
                unreachable!();
            };
            return outcome;
        }
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_secs(2), self.rx.recv()).await
        {
            if let ServerFrame::CommandResult {
                request_id,
                outcome,
            } = frame
            {
                if request_id == req_id {
                    return outcome;
                }
                self.buffered.push_back(ServerFrame::CommandResult {
                    request_id,
                    outcome,
                });
            } else {
                self.buffered.push_back(frame);
            }
        }
        panic!("timeout waiting for CommandResult for {req_id}");
    }

    async fn wait_for_approval_card(&mut self, expected_complete: bool) -> ApprovalCardPayload {
        if let Some(pos) = self.buffered.iter().position(|f| {
            matches!(
                f,
                ServerFrame::StreamDelta { frame, .. }
                    if frame.delta.kind == TimelineItemKind::ApprovalCard
                        && frame.delta.is_complete == expected_complete
                        && frame.delta.approval_card.is_some()
            )
        }) {
            let Some(ServerFrame::StreamDelta { frame, .. }) = self.buffered.remove(pos) else {
                unreachable!();
            };
            if let Some(card) = frame.delta.approval_card {
                return card;
            }
        }
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_secs(2), self.rx.recv()).await
        {
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                if frame.delta.kind == TimelineItemKind::ApprovalCard
                    && frame.delta.is_complete == expected_complete
                    && let Some(card) = frame.delta.approval_card
                {
                    return card;
                }
                self.buffered.push_back(ServerFrame::StreamDelta {
                    subscription_id: String::new(),
                    frame,
                });
            } else {
                self.buffered.push_back(frame);
            }
        }
        panic!("timeout waiting for ApprovalCard (is_complete={expected_complete})");
    }

    async fn wait_for_session_summary<F>(
        &mut self,
        sid: &str,
        min_revision: u64,
        mut predicate: F,
    ) -> (u64, SessionSummary)
    where
        F: FnMut(&SessionSummary) -> bool,
    {
        let mut keep = VecDeque::with_capacity(self.buffered.len());
        let mut matched = None;
        while let Some(frame) = self.buffered.pop_front() {
            if matched.is_some() {
                keep.push_back(frame);
                continue;
            }
            if let ServerFrame::WatchUpdate {
                revision,
                state: WatchState::SessionsSummary(ref list),
                ..
            } = frame
            {
                if revision >= min_revision
                    && let Some(summary) = list.iter().find(|s| s.session_id == sid && predicate(s))
                {
                    matched = Some((revision, summary.clone()));
                }
            } else {
                keep.push_back(frame);
            }
        }
        self.buffered = keep;
        if let Some(found) = matched {
            return found;
        }

        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_secs(2), self.rx.recv()).await
        {
            if let ServerFrame::WatchUpdate {
                revision,
                state: WatchState::SessionsSummary(ref list),
                ..
            } = frame
            {
                if revision >= min_revision
                    && let Some(summary) = list.iter().find(|s| s.session_id == sid && predicate(s))
                {
                    return (revision, summary.clone());
                }
            } else {
                self.buffered.push_back(frame);
            }
        }
        panic!(
            "timeout waiting for WatchUpdate(SessionsSummary) matching sid={sid}, min_revision={min_revision}"
        );
    }
}

fn current_test_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

async fn connect_local_owner(
    env: &TestEnv,
) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
    let (tx, mut rx) = open_in_process_channel(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        env.shutdown.child_token(),
    );
    let _ = tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        rx.recv().await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::LocalOwner
    ));
    (tx, rx)
}

async fn connect_local_admin(
    env: &TestEnv,
) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
    let (in_tx, in_rx) = mpsc::channel(64);
    let (out_tx, mut out_rx) = mpsc::channel(64);
    let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
    tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(owner_id)),
        in_rx,
        out_tx,
        env.shutdown.child_token(),
    ));
    let _ = in_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        out_rx.recv().await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::LocalAdmin
    ));
    (in_tx, out_rx)
}

fn pair_and_admit_remote(
    env: &TestEnv,
    device_id: &str,
    kind: PairedDeviceKind,
) -> crate::domain::trust::ConnectionGrant {
    admit_with_key(env, device_id, kind, vec![1, 2, 3])
}

fn admit_with_key(
    env: &TestEnv,
    device_id: &str,
    kind: PairedDeviceKind,
    public_key: Vec<u8>,
) -> crate::domain::trust::ConnectionGrant {
    let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
    let local = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("admit_local failed: {e:?}"));
    let admin = local
        .admin_token()
        .unwrap_or_else(|| panic!("missing admin token"));
    let _ = owner_id;
    env.app
        .trust()
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: device_id.to_owned(),
                kind,
                public_key,
            },
        )
        .unwrap_or_else(|e| panic!("approve_pairing failed: {e:?}"));
    let hello_kind = match kind {
        PairedDeviceKind::Client => ClientKind::RemoteSessionClient,
        PairedDeviceKind::Notifier { .. } => ClientKind::RemoteNotifierRelay,
    };
    env.app
        .trust()
        .admit_remote(
            &HelloFrame::current(hello_kind),
            &DeviceAssertion {
                device_id: device_id.to_owned(),
                compact_jws: "valid-jws".to_owned(),
            },
        )
        .unwrap_or_else(|e| panic!("admit_remote failed: {e:?}"))
}

async fn connect_remote_with_grant(
    env: &TestEnv,
    grant: crate::domain::trust::ConnectionGrant,
    hello_kind: ClientKind,
) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
    let (in_tx, in_rx) = mpsc::channel(64);
    let (out_tx, mut out_rx) = mpsc::channel(64);
    tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        IngressPeerAuth::PreAuthorized(grant),
        in_rx,
        out_tx,
        env.shutdown.child_token(),
    ));
    let _ = in_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(hello_kind),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        out_rx.recv().await,
        Some(ServerFrame::Welcome { .. })
    ));
    (in_tx, out_rx)
}

async fn recv_cmd_outcome(rx: &mut mpsc::Receiver<ServerFrame>, req_id: &str) -> CommandOutcome {
    while let Ok(Some(frame)) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
        if let ServerFrame::CommandResult {
            request_id,
            outcome,
        } = frame
            && request_id == req_id
        {
            return outcome;
        }
    }
    panic!("timeout waiting for CommandResult for {req_id}");
}

async fn create_session_via_client(
    tx: &mpsc::Sender<ClientFrame>,
    rx: &mut mpsc::Receiver<ServerFrame>,
    req_id: &str,
) -> String {
    let _ = tx
        .send(ClientFrame::Command {
            request_id: req_id.to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("m2-test".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    match recv_cmd_outcome(rx, req_id).await {
        CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(res),
        } => res.session_id,
        other => panic!("expected SessionCreate Ok, got {other:?}"),
    }
}

#[test]
fn cstr_006_in_memory_persistent_idempotency_pruning_and_approval_audit() {
    let store = InMemoryControlStore::new();
    assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 9 }));

    let t0 = 1_700_000_000_000_i64;
    let window = DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS;
    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0, window),
        Ok(PersistentIdempotencyLookup::Fresh)
    );

    let entry = PersistentIdempotencyEntry {
        client_id: "client-a".to_owned(),
        request_id: "req-1".to_owned(),
        fingerprint: "fp-a".to_owned(),
        receipt: crate::ports::control_store::Receipt::SessionCancel(
            auriga_protocol::EmptyCommandAck { accepted: true },
        ),
        created_at_ms: t0,
    };
    assert_eq!(
        store.record_persistent_idempotency(entry, 512, t0 - window),
        Ok(())
    );
    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0 + 1000, window),
        Ok(PersistentIdempotencyLookup::Replay(
            crate::ports::control_store::Receipt::SessionCancel(auriga_protocol::EmptyCommandAck {
                accepted: true
            })
        ))
    );
    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-b", t0 + 1000, window),
        Ok(PersistentIdempotencyLookup::Conflict)
    );

    // 推进时钟超过 24 小时窗口，旧记录被静默淘汰。
    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-b", t0 + window + 1, window),
        Ok(PersistentIdempotencyLookup::Fresh)
    );

    // 构造单客户端写入超过 512 条记录，最旧记录被淘汰。
    let base_t = t0 + window + 10_000;
    for idx in 0..520_usize {
        let e = PersistentIdempotencyEntry {
            client_id: "client-bulk".to_owned(),
            request_id: format!("r-{idx:04}"),
            fingerprint: format!("fp-{idx}"),
            receipt: crate::ports::control_store::Receipt::SessionCancel(
                auriga_protocol::EmptyCommandAck { accepted: true },
            ),
            created_at_ms: base_t + i64::try_from(idx).unwrap_or(0),
        };
        assert_eq!(
            store.record_persistent_idempotency(e, 512, base_t - window),
            Ok(())
        );
    }
    assert_eq!(
        store.check_persistent_idempotency("client-bulk", "r-0000", "fp-0", base_t + 600, window),
        Ok(PersistentIdempotencyLookup::Fresh)
    );
    assert_eq!(
        store.check_persistent_idempotency("client-bulk", "r-0519", "fp-519", base_t + 600, window),
        Ok(PersistentIdempotencyLookup::Replay(
            crate::ports::control_store::Receipt::SessionCancel(auriga_protocol::EmptyCommandAck {
                accepted: true
            })
        ))
    );

    // 审批最小审计唯一性校验、空白子身份拒绝与查询。
    let mut bad_sub = ApprovalAuditRecord {
        session_id: "sess-1".to_owned(),
        subagent_session_id: Some("   ".to_owned()),
        approval_id: "appr-bad-sub".to_owned(),
        decision: ApprovalAuditDecision::Cancelled,
        selected_option_id: None,
        source_channel: ApprovalSourceChannel::InProcess,
        source_actor: "local:owner".to_owned(),
        decided_at_ms: base_t,
    };
    assert!(matches!(
        store.record_approval_audit(bad_sub.clone()),
        Err(ControlStoreError::InvalidInput(_))
    ));
    bad_sub.subagent_session_id = Some("sub-alpha".to_owned());
    assert_eq!(store.record_approval_audit(bad_sub.clone()), Ok(()));

    let rec = ApprovalAuditRecord {
        session_id: "sess-1".to_owned(),
        subagent_session_id: None,
        approval_id: "appr-1".to_owned(),
        decision: ApprovalAuditDecision::Selected,
        selected_option_id: Some("allow_once".to_owned()),
        source_channel: ApprovalSourceChannel::RemoteWss,
        source_actor: "device:dev-1".to_owned(),
        decided_at_ms: base_t,
    };
    assert_eq!(store.record_approval_audit(rec.clone()), Ok(()));
    assert!(matches!(
        store.record_approval_audit(rec.clone()),
        Err(ControlStoreError::AlreadyExists(_))
    ));
    assert_eq!(store.list_approval_audits("sess-1"), Ok(vec![bad_sub, rec]));
}

#[tokio::test]
async fn sess_074_index_failure_does_not_dispatch() {
    let store = Arc::new(FaultyControlStore::new());
    store.fail_idempotency_check.store(true, Ordering::SeqCst);
    let svc = crate::domain::ops::TwoTierIdempotencyService::new(store);
    let cmd = CommandPayload::HostStatus(EmptyCommandParams {});
    let result = svc
        .execute("client", "key", &cmd, || async {
            panic!("unexpected dispatch")
        })
        .await;
    assert!(matches!(
        result,
        CommandOutcome::Err {
            category: ContractErrorCategory::InternalUnavailable,
            ..
        }
    ));
}

#[tokio::test]
async fn sess_007_two_tier_idempotency_concurrent_coalescing_and_client_isolation() {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let (local_tx, mut local_rx) = connect_local_owner(&env).await;
    let remote_grant = pair_and_admit_remote(&env, "dev-iso", PairedDeviceKind::Client);
    let (remote_tx, mut remote_rx) =
        connect_remote_with_grant(&env, remote_grant, ClientKind::RemoteSessionClient).await;

    // 1. 挂起 start_session，同一 LocalOwner 并发发送两条同 (requestId, params) SessionCreate，仅派发 1 次持久写与创建。
    let start_gate = Arc::new(Notify::new());
    env.harness_port
        .set_start_gate(Some(Arc::clone(&start_gate)));
    let create_cmd = CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: "D:/repo-idem".to_owned(),
        harness_id: "codex".to_owned(),
        title: Some("concurrent".to_owned()),
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: std::collections::BTreeMap::new(),
    });
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "req-dup-create".to_owned(),
            command: create_cmd.clone(),
        })
        .await;
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "req-dup-create".to_owned(),
            command: create_cmd,
        })
        .await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    start_gate.notify_waiters();
    env.harness_port.set_start_gate(None);

    let first_res = recv_cmd_outcome(&mut local_rx, "req-dup-create").await;
    let second_res = recv_cmd_outcome(&mut local_rx, "req-dup-create").await;
    assert_eq!(first_res, second_res);
    assert!(matches!(first_res, CommandOutcome::Ok { .. }));
    assert_eq!(env.store.list_sessions(false).map(|v| v.len()), Ok(1));

    // 2. 同 clientId 同 requestId 异参冲突 -> InvalidRequest。
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "req-dup-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo-other".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut local_rx, "req-dup-create").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));

    // 3. 不同权威 clientId（RemoteClient）复用相同 requestId 互不串扰。
    let _ = remote_tx
        .send(ClientFrame::Command {
            request_id: "req-dup-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo-remote".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("remote".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut remote_rx, "req-dup-create").await,
        CommandOutcome::Ok { .. }
    ));
    assert_eq!(env.store.list_sessions(false).map(|v| v.len()), Ok(2));

    // 4. Ephemeral 指令超过 LRU 容量 128 淘汰最旧键，且绝不写入持久幂等表。
    let writes_before_ephemeral = env.store.persistent_record_calls.load(Ordering::SeqCst);
    for idx in 0..135_usize {
        let rid = format!("eph-{idx}");
        let _ = local_tx
            .send(ClientFrame::Command {
                request_id: rid.clone(),
                command: CommandPayload::HostStatus(EmptyCommandParams {}),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut local_rx, &rid).await,
            CommandOutcome::Ok { .. }
        ));
    }
    // 使用不同指令检验 eph-0 已被淘汰（不再报冲突，而是按新键重新执行成功）。
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "eph-0".to_owned(),
            command: CommandPayload::HostDoctor(EmptyCommandParams {}),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut local_rx, "eph-0").await,
        CommandOutcome::Ok { .. }
    ));
    assert_eq!(
        env.store.persistent_record_calls.load(Ordering::SeqCst),
        writes_before_ephemeral,
        "Ephemeral 指令绝不写入持久幂等表"
    );

    // 5. 注入瞬态 InternalUnavailable 后不写持久幂等与内存缓存，关掉故障后可安全重试。
    let writes_before_fail = env.store.persistent_record_calls.load(Ordering::SeqCst);
    env.store
        .fail_idempotency_check
        .store(true, Ordering::SeqCst);
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "req-transient".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo-retry".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut local_rx, "req-transient").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InternalUnavailable,
            ..
        }
    ));
    assert_eq!(
        env.store.persistent_record_calls.load(Ordering::SeqCst),
        writes_before_fail
    );
    env.store
        .fail_idempotency_check
        .store(false, Ordering::SeqCst);
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "req-transient".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo-retry".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut local_rx, "req-transient").await,
        CommandOutcome::Ok { .. }
    ));

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn cstr_015_repair_checks_current_permission_and_public_key_before_replay() {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let cmd = CommandPayload::SessionCreate(SessionCreateParams {
        workspace_path: "D:/receipt-fixture".into(),
        harness_id: "codex".into(),
        title: None,
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: std::collections::BTreeMap::new(),
    });
    let original = pair_and_admit_remote(&env, "client", PairedDeviceKind::Client);
    let first = env
        .app
        .execute_idempotent_command(&original, "create", cmd.clone())
        .await;
    assert!(matches!(first, CommandOutcome::Ok { .. }));
    let renewed = pair_and_admit_remote(&env, "client", PairedDeviceKind::Client);
    assert!(matches!(
        env.app
            .execute_idempotent_command(&original, "create", cmd.clone())
            .await,
        CommandOutcome::Err {
            category: ContractErrorCategory::Unauthorized,
            ..
        }
    ));
    assert_eq!(
        env.app
            .execute_idempotent_command(&renewed, "create", cmd.clone())
            .await,
        first
    );
    let owner = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    env.app
        .trust()
        .approve_pairing(
            owner.admin_token().unwrap(),
            PairedDevice {
                device_id: "client".into(),
                kind: PairedDeviceKind::Client,
                public_key: vec![9, 8, 7],
            },
        )
        .unwrap();
    let replacement = env
        .app
        .trust()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "client".into(),
                compact_jws: "valid-jws".into(),
            },
        )
        .unwrap();
    assert!(matches!(
        env.app
            .execute_idempotent_command(&replacement, "create", cmd.clone())
            .await,
        CommandOutcome::Err {
            category: ContractErrorCategory::ReceiptUnavailable,
            ..
        }
    ));
    let notifier = pair_and_admit_remote(
        &env,
        "client",
        PairedDeviceKind::Notifier {
            notifier_scope_id: 1,
        },
    );
    assert!(matches!(
        env.app
            .execute_idempotent_command(&notifier, "create", cmd)
            .await,
        CommandOutcome::Err {
            category: ContractErrorCategory::Unauthorized,
            ..
        }
    ));
    assert_eq!(env.store.list_sessions(false).unwrap().len(), 1);
    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn sess_008_device_revocation_repairing_and_lagged_sweep_send_goodbye() {
    let env = build_env(
        InteractiveScript::BlockUntilSignal {
            release_queue: Arc::new(Mutex::new(VecDeque::new())),
        },
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let _listener = env
        .registry
        .spawn_invalidation_listener(Arc::clone(&env.app).trust_arc(), env.shutdown.child_token());
    let (local_tx, mut local_rx) = connect_local_owner(&env).await;
    let (admin_tx, _admin_rx) = connect_local_admin(&env).await;
    let admin_tok = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

    let sid = create_session_via_client(&local_tx, &mut local_rx, "create-008").await;
    let release = env.harness_probe.push_release_gate();
    let g1 = pair_and_admit_remote(&env, "dev-1", PairedDeviceKind::Client);
    let client_id = g1.client_id().to_owned();
    let (d1_tx, mut d1_rx) =
        connect_remote_with_grant(&env, g1, ClientKind::RemoteSessionClient).await;
    assert_eq!(
        env.registry
            .active_client_connection_count(&client_id)
            .await,
        1
    );

    // 同一连接先挂接时间线再发送输入，驱动等撤权完成后才回复。
    let cursor = ClientFrame::Subscribe {
        subscription_id: "cursor-008".into(),
        target: SubscriptionTarget::CursorStream {
            stream_id: sid.clone(),
            resume_cursor: None,
        },
    };
    d1_tx.send(cursor.clone()).await.unwrap();
    d1_tx
        .send(ClientFrame::Command {
            request_id: "prompt-008".into(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "input-008".into(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await
        .unwrap();
    let timeout = Duration::from_secs(2);
    let mut received = None;
    let mut accepted = false;
    // 首条实时增量与命令回执可以任意先后到达。
    for _ in 0..2 {
        match tokio::time::timeout(timeout, d1_rx.recv()).await {
            Ok(Some(ServerFrame::StreamDelta {
                subscription_id,
                frame,
            })) if subscription_id == "cursor-008"
                && frame.stream_id == sid
                && frame.delta.kind == TimelineItemKind::UserPrompt =>
            {
                received = Some(frame.stamp);
            }
            Ok(Some(ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionPrompt(_),
                    },
            })) if request_id == "prompt-008" => accepted = true,
            _ => panic!("撤权前应收到输入回执和首条增量"),
        }
    }
    assert!(accepted);
    let stamp = received.expect("撤权前未收到时间线事件");
    d1_tx
        .send(ClientFrame::Subscribe {
            subscription_id: "sub-d1".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await
        .unwrap();
    assert!(matches!(
        tokio::time::timeout(timeout, d1_rx.recv()).await,
        Ok(Some(ServerFrame::WatchUpdate {
            subscription_id, state: WatchState::SessionsSummary(items), ..
        })) if subscription_id == "sub-d1" && items.iter().any(|s| s.session_id == sid && s.is_running)
    ));

    let g2 = pair_and_admit_remote(&env, "dev-2", PairedDeviceKind::Client);
    let (_d2_tx, mut d2_rx) =
        connect_remote_with_grant(&env, g2, ClientKind::RemoteSessionClient).await;

    let g3 = pair_and_admit_remote(&env, "dev-3", PairedDeviceKind::Client);
    let (d3_tx, mut d3_rx) =
        connect_remote_with_grant(&env, g3, ClientKind::RemoteSessionClient).await;

    // 1. revoke_device("dev-1") 主动下发 Goodbye(DeviceRevoked)。
    assert_eq!(
        env.app.trust().revoke_device(
            admin_tok.admin_token().unwrap_or_else(|| unreachable!()),
            "dev-1"
        ),
        Ok(true)
    );
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), d1_rx.recv()).await,
        Ok(Some(ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked
        }))
    ));
    // Goodbye 后不再有增量、滞后或订阅关闭帧，登记与双向通道均释放。
    assert!(matches!(
        tokio::time::timeout(timeout, d1_rx.recv()).await,
        Ok(None)
    ));
    tokio::time::timeout(timeout, d1_tx.closed()).await.unwrap();
    assert_eq!(
        env.registry
            .active_client_connection_count(&client_id)
            .await,
        0
    );

    // LocalOwner 不受影响。
    let _ = admin_tx
        .send(ClientFrame::Command {
            request_id: "adm-alive".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        })
        .await;
    assert!(local_rx.try_recv().is_err());
    local_tx.send(cursor).await.unwrap();
    assert!(matches!(
        tokio::time::timeout(timeout, local_rx.recv()).await,
        Ok(Some(ServerFrame::StreamDelta { subscription_id, frame }))
            if subscription_id == "cursor-008" && frame.stream_id == sid && frame.stamp == stamp
    ));
    release.notify_one();
    assert!(matches!(
        tokio::time::timeout(timeout, local_rx.recv()).await,
        Ok(Some(ServerFrame::StreamDelta { subscription_id, frame }))
            if subscription_id == "cursor-008" && frame.stream_id == sid
                && frame.stamp.generation() == stamp.generation()
                && frame.stamp.event_seq().get() == stamp.event_seq().get() + 1
                && frame.delta.kind == TimelineItemKind::AssistantMessage
                && frame.delta.text_delta.as_deref() == Some("input-008")
    ));

    // 2. 重配对 dev-2 推进代际，旧连接立即收到 Goodbye(RepairingInvalidated)。
    let _ = pair_and_admit_remote(&env, "dev-2", PairedDeviceKind::Client);
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), d2_rx.recv()).await,
        Ok(Some(ServerFrame::Goodbye {
            reason: DisconnectReason::RepairingInvalidated
        }))
    ));

    // 3. 制造高频广播导致 broadcast 溢出 Lagged：
    // 先登记辅助设备 "dev-flood"，随后在同一同步无 .await 代码块内先撤销 "dev-3"，
    // 再连续 80 次重复配对已有 "dev-flood"（确保发送 > 64 条真实广播挤掉 "dev-3" 撤销事件，
    // 强制监听任务触发 RecvError::Lagged 并通过 sweep_revoked_connections 踢出 "dev-3"）。
    let _ = pair_and_admit_remote(&env, "dev-flood", PairedDeviceKind::Client);
    {
        let admin = admin_tok.admin_token().unwrap_or_else(|| unreachable!());
        assert_eq!(env.app.trust().revoke_device(admin, "dev-3"), Ok(true));
        for _ in 0..80_usize {
            assert_eq!(
                env.app.trust().approve_pairing(
                    admin,
                    PairedDevice {
                        device_id: "dev-flood".to_owned(),
                        kind: PairedDeviceKind::Client,
                        public_key: vec![1, 2, 3, 4],
                    },
                ),
                Ok(())
            );
        }
    }
    let mut saw_d3_goodbye = false;
    while let Ok(Some(frame)) = tokio::time::timeout(Duration::from_millis(500), d3_rx.recv()).await
    {
        if matches!(
            frame,
            ServerFrame::Goodbye {
                reason: DisconnectReason::DeviceRevoked
            }
        ) {
            saw_d3_goodbye = true;
            break;
        }
    }
    assert!(saw_d3_goodbye, "Lagged 条件下 dev-3 也必须收到 Goodbye");
    assert!(
        env.registry.lagged_sweep_count() >= 1,
        "必须真实触发 broadcast RecvError::Lagged 并执行 sweep_revoked_connections"
    );
    let _ = d3_tx
        .send(ClientFrame::Command {
            request_id: "d3-stale".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        })
        .await;

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn sess_009_multi_client_shared_input_queue_and_monotonic_watch_updates() {
    let release_queue = Arc::new(Mutex::new(VecDeque::new()));
    let env = build_env(
        InteractiveScript::BlockUntilSignal {
            release_queue: Arc::clone(&release_queue),
        },
        SessionResourcePolicy {
            idle_reclaim_seconds: 3600,
            max_queued_inputs_per_session: 2,
        },
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );

    let (local_tx, mut local_rx) = connect_local_owner(&env).await;
    let remote_grant = pair_and_admit_remote(&env, "dev-queue", PairedDeviceKind::Client);
    let (remote_tx, mut remote_rx) =
        connect_remote_with_grant(&env, remote_grant, ClientKind::RemoteSessionClient).await;
    let (obs_tx, mut obs_rx) = connect_local_owner(&env).await;

    let sid = create_session_via_client(&local_tx, &mut local_rx, "c-q").await;

    let _ = obs_tx
        .send(ClientFrame::Subscribe {
            subscription_id: "watch-ss".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await;
    assert!(matches!(
        obs_rx.recv().await,
        Some(ServerFrame::WatchUpdate { revision: 1, .. })
    ));

    let g_a = env.harness_probe.push_release_gate();
    let g_b = env.harness_probe.push_release_gate();
    let g_c = env.harness_probe.push_release_gate();

    // Prompt A 占住运行，Remote B、Local C 填满队列容量 2，Prompt D 超限拒绝。
    for (use_local, rid, txt, expect_ok) in [
        (true, "pa", "Prompt A", true),
        (false, "pb", "Prompt B", true),
        (true, "pc", "Prompt C", true),
        (false, "pd", "Prompt D", false),
    ] {
        let (tx, rx) = if use_local {
            (&local_tx, &mut local_rx)
        } else {
            (&remote_tx, &mut remote_rx)
        };
        let _ = tx
            .send(ClientFrame::Command {
                request_id: rid.to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: txt.to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let out = recv_cmd_outcome(rx, rid).await;
        if expect_ok {
            assert!(matches!(out, CommandOutcome::Ok { .. }), "{rid}: {out:?}");
        } else {
            assert!(matches!(
                out,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }
    }

    // 逐轮放行 A -> B -> C，核对 FIFO 顺序与 WatchUpdate 单调递增修订号。
    tokio::time::sleep(Duration::from_millis(30)).await;
    g_a.notify_one();
    tokio::time::sleep(Duration::from_millis(30)).await;
    g_b.notify_one();
    tokio::time::sleep(Duration::from_millis(30)).await;
    g_c.notify_one();
    tokio::time::sleep(Duration::from_millis(60)).await;

    let prompts: Vec<String> = env
        .harness_probe
        .recorded_prompts
        .lock()
        .map(|g| g.iter().map(|(t, _)| t.clone()).collect())
        .unwrap_or_default();
    assert_eq!(prompts, vec!["Prompt A", "Prompt B", "Prompt C"]);

    let mut revisions = Vec::new();
    let mut saw_queued_2 = false;
    let mut last_summary: Option<SessionSummary> = None;
    while let Ok(Some(frame)) =
        tokio::time::timeout(Duration::from_millis(120), obs_rx.recv()).await
    {
        if let ServerFrame::WatchUpdate {
            revision,
            state: WatchState::SessionsSummary(items),
            ..
        } = frame
        {
            revisions.push(revision);
            if let Some(s) = items.into_iter().find(|s| s.session_id == sid) {
                if s.queued_inputs == 2 {
                    saw_queued_2 = true;
                }
                last_summary = Some(s);
            }
        }
    }
    assert!(revisions.windows(2).all(|w| w[1] > w[0]), "{revisions:?}");
    assert!(saw_queued_2, "观察连接应收到 queuedInputs == 2 的增量快照");
    let final_s = last_summary.unwrap_or_else(|| panic!("应有最终会话摘要"));
    assert!(!final_s.is_running);
    assert_eq!(final_s.queued_inputs, 0);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn sess_010_blob_lease_port_validation_claim_and_zero_conn_cleanup() {
    // 具体存储依赖由 node_layer_rules 对两入口逐层检查。

    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let (local_tx, mut local_rx) = connect_local_owner(&env).await;
    let sid = create_session_via_client(&local_tx, &mut local_rx, "c-blob").await;

    let g_remote_1 = pair_and_admit_remote(&env, "dev-blob", PairedDeviceKind::Client);
    let g_remote_2 = env
        .app
        .trust()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "dev-blob".to_owned(),
                compact_jws: "valid-jws".to_owned(),
            },
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let now_ms = current_test_unix_ms();
    let future_exp = now_ms + 3_600_000;
    let past_exp = now_ms - 60_000;

    let blob_valid = "blob-valid-0000000001";
    let blob_other = "blob-other-0000000002";
    let blob_expired = "blob-expired-00000003";
    let blob_orphan = "blob-orphan-000000004";
    let blob_release = "blob-release-00000005";

    env.blob_lease
        .stage_ephemeral_blob(
            blob_valid,
            "local:owner",
            "text/plain",
            b"valid",
            future_exp,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    env.blob_lease
        .stage_ephemeral_blob(
            blob_other,
            g_remote_2.client_id(),
            "text/plain",
            b"other",
            future_exp,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    env.blob_lease
        .stage_ephemeral_blob(blob_expired, "local:owner", "text/plain", b"old", past_exp)
        .unwrap_or_else(|e| panic!("{e:?}"));
    env.blob_lease
        .stage_ephemeral_blob(
            blob_orphan,
            g_remote_2.client_id(),
            "text/plain",
            b"orphan",
            future_exp,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    env.blob_lease
        .stage_ephemeral_blob(
            blob_release,
            "local:owner",
            "text/plain",
            b"rel",
            future_exp,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

    // 1. 携带越权、过期、非法路径、不存在 blobId 提交 SessionPrompt，必须在进 SessionActor/Harness 前拒斥。
    for (idx, bad_blob) in [blob_other, blob_expired, "../bad", "blob-missing-00000000"]
        .into_iter()
        .enumerate()
    {
        let rid = format!("bad-blob-{idx}");
        let _ = local_tx
            .send(ClientFrame::Command {
                request_id: rid.clone(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "should fail".to_owned(),
                    attachment_blob_ids: vec![bad_blob.to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut local_rx, &rid).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
    }
    assert_eq!(env.harness_probe.prompt_calls.load(Ordering::SeqCst), 0);

    // 2. 合法 blob_valid 转正后正常派发。
    let _ = local_tx
        .send(ClientFrame::Command {
            request_id: "good-blob".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: "with valid blob".to_owned(),
                attachment_blob_ids: vec![blob_valid.to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        recv_cmd_outcome(&mut local_rx, "good-blob").await,
        CommandOutcome::Ok { .. }
    ));
    let info_valid = env
        .blob_lease
        .get_blob(blob_valid)
        .unwrap_or_else(|| panic!("已转正 blob 必须保留"));
    assert!(!info_valid.is_ephemeral);

    // 3. BlobLeaseRelease 幂等释放与重复释放。
    for rid in ["rel-1", "rel-2"] {
        let _ = local_tx
            .send(ClientFrame::Command {
                request_id: rid.to_owned(),
                command: CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
                    blob_id: blob_release.to_owned(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut local_rx, rid).await,
            CommandOutcome::Ok { .. }
        ));
    }
    assert!(env.blob_lease.get_blob(blob_release).is_none());

    // 4. 同 client_id 建立两条并发连接：断开第 1 条不误清，断开第 2 条归零时自动清理未转正 blob_orphan。
    let (ra_tx, _ra_rx) =
        connect_remote_with_grant(&env, g_remote_1, ClientKind::RemoteSessionClient).await;
    let (rb_tx, _rb_rx) =
        connect_remote_with_grant(&env, g_remote_2, ClientKind::RemoteSessionClient).await;

    drop(ra_tx);
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(
        env.blob_lease.get_blob(blob_orphan).is_some(),
        "尚有同 client_id 连接在线时不得误删"
    );

    drop(rb_tx);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(
        env.blob_lease.get_blob(blob_orphan).is_none(),
        "该 client_id 连接归零断开后必须清理未转正租约"
    );

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn appr_001_strict_permission_passthrough_forged_rejection_and_first_wins_race() {
    assert_approval_race(None).await;
}

#[tokio::test]
async fn appr_001_child_race_has_one_commit() {
    assert_approval_race(Some("sub-race")).await;
}

#[tokio::test]
async fn cpn_stale_and_read_only_grants_cannot_dispatch_session_writes() {
    use auriga_protocol::{
        ExternalSessionPromptParams, ReviewTargetWire, SessionForkParams, SessionReviewParams,
        SessionSteerParams,
    };
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let stale = pair_and_admit_remote(&env, "repair", PairedDeviceKind::Client);
    let current = pair_and_admit_remote(&env, "repair", PairedDeviceKind::Client);
    assert!(current.auth_generation() > stale.auth_generation());
    assert!(!env.app.trust().is_grant_current(&stale));
    let relay = pair_and_admit_remote(
        &env,
        "relay",
        PairedDeviceKind::Notifier {
            notifier_scope_id: 777,
        },
    );
    let admin = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(OsUserId::new("owner-test").unwrap()),
        )
        .unwrap();
    let (tx, mut rx) = connect_local_owner(&env).await;
    let sid = create_session_via_client(&tx, &mut rx, "cpn-create").await;
    let counters = || {
        [
            &env.harness_probe.start_calls,
            &env.harness_probe.resume_calls,
            &env.harness_probe.prompt_calls,
            &env.harness_probe.capability_calls,
        ]
        .map(|c| c.load(Ordering::SeqCst))
    };
    let before = counters();
    for (role, grant) in [("stale", &stale), ("admin", &admin), ("relay", &relay)] {
        for (index, command) in [
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "test".into(),
                attachment_blob_ids: vec![],
                effort: Some("high".into()),
                turn_options: std::collections::BTreeMap::new(),
            }),
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                workspace_path: "D:/repo".into(),
                harness_id: "fake".into(),
                native_session_id: "native-test".into(),
                title: None,
                text: Some("test".into()),
                attachment_blob_ids: vec![],
                effort: Some("high".into()),
                turn_options: std::collections::BTreeMap::new(),
            }),
            CommandPayload::SessionSteer(SessionSteerParams {
                session_id: sid.clone(),
                text: "test".into(),
                attachment_blob_ids: vec![],
            }),
            CommandPayload::SessionFork(SessionForkParams {
                session_id: sid.clone(),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: sid.clone(),
                target: ReviewTargetWire::UncommittedChanges,
            }),
        ]
        .into_iter()
        .enumerate()
        {
            let result = env
                .app
                .execute_idempotent_command(grant, &format!("cpn-{role}-{index}"), command)
                .await;
            assert!(
                matches!(
                    result,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ),
                "{role} command {index}"
            );
        }
    }
    assert_eq!(counters(), before);
    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

async fn assert_approval_race(child: Option<&str>) {
    let options = vec![
        HarnessPermissionOption {
            option_id: "allow_once".to_owned(),
            option_id_raw_json: "\"allow_once\"".to_owned(),
            label: Some("Allow Once".to_owned()),
            kind: Some("allow_once".to_owned()),
            raw_json: r#"{"optionId":"allow_once","custom":1}"#.to_owned(),
        },
        HarnessPermissionOption {
            option_id: "42".to_owned(),
            option_id_raw_json: "42".to_owned(),
            label: None,
            kind: None,
            raw_json: r#"{"optionId":42,"meta":{"tier":"high"}}"#.to_owned(),
        },
        HarnessPermissionOption {
            option_id: "deny".to_owned(),
            option_id_raw_json: "\"deny\"".to_owned(),
            label: Some("Deny".to_owned()),
            kind: Some("reject_once".to_owned()),
            raw_json: r#"{"optionId":"deny"}"#.to_owned(),
        },
    ];
    let env = build_env(
        InteractiveScript::RequestPermission {
            subagent_session_id: child.map(str::to_owned),
            approval_id: "appr-race-1".to_owned(),
            tool_call_id: "tc-race".to_owned(),
            tool_name: "shell.exec".to_owned(),
            options,
            finish_after_decision: true,
            commit_decision: true,
        },
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );

    let (owner_tx, owner_rx) = connect_local_owner(&env).await;
    let mut owner = TestClient::new(owner_tx, owner_rx);
    let remote_g = pair_and_admit_remote(&env, "dev-appr", PairedDeviceKind::Client);
    let (remote_tx, remote_rx) =
        connect_remote_with_grant(&env, remote_g, ClientKind::RemoteSessionClient).await;
    let mut remote = TestClient::new(remote_tx, remote_rx);
    let (admin_tx, admin_rx) = connect_local_admin(&env).await;
    let mut admin = TestClient::new(admin_tx, admin_rx);
    let relay_g = pair_and_admit_remote(
        &env,
        "relay-appr",
        PairedDeviceKind::Notifier {
            notifier_scope_id: 9,
        },
    );
    let (relay_tx, relay_rx) =
        connect_remote_with_grant(&env, relay_g, ClientKind::RemoteNotifierRelay).await;
    let mut relay = TestClient::new(relay_tx, relay_rx);

    let sid = create_session_via_client(&owner.tx, &mut owner.rx, "c-appr").await;
    for (client, sub_id) in [(&owner, "sub-own"), (&remote, "sub-rem")] {
        client
            .send(ClientFrame::Subscribe {
                subscription_id: sub_id.to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: None,
                },
            })
            .await;
    }

    owner
        .send(ClientFrame::Command {
            request_id: "p-appr".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "run tool".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("p-appr").await,
        CommandOutcome::Ok { .. }
    ));

    // 等待两端都收到待决 ApprovalCard 增量，并验证词法保真。
    let card = owner.wait_for_approval_card(false).await;
    assert_eq!(card.subagent_session_id.as_deref(), child);
    assert_eq!(card.options.len(), 3);
    assert_eq!(card.options[1].option_id_raw_json, "42");
    assert_eq!(
        card.options[1].raw_json,
        r#"{"optionId":42,"meta":{"tier":"high"}}"#
    );
    let _rem_card = remote.wait_for_approval_card(false).await;

    // LocalAdmin 与 RemoteNotifier 必须被拒斥返回 Unauthorized。
    for (client, rid) in [(&mut admin, "adm-appr"), (&mut relay, "rel-appr")] {
        client
            .send(ClientFrame::Command {
                request_id: rid.to_owned(),
                command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                    session_id: sid.clone(),
                    approval_id: "appr-race-1".to_owned(),
                    decision: PermissionDecisionInput::Selected {
                        option_id: "42".to_owned(),
                    },
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome(rid).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
    }

    // 伪造 optionId 必须拒绝 InvalidRequest 且不消费待决审批。
    owner
        .send(ClientFrame::Command {
            request_id: "forged-opt".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-race-1".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "forged_admin_grant".to_owned(),
                },
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("forged-opt").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));

    // LocalOwner 与 RemoteClient 并发抢批不同合法 optionId，严格仅 1 方成功、Harness 仅收 1 次决策。
    let _ = tokio::join!(
        owner.send(ClientFrame::Command {
            request_id: "race-own".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-race-1".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "42".to_owned(),
                },
            }),
        }),
        remote.send(ClientFrame::Command {
            request_id: "race-rem".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-race-1".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "deny".to_owned(),
                },
            }),
        })
    );
    let (r_own, r_rem) = tokio::join!(
        owner.recv_cmd_outcome("race-own"),
        remote.recv_cmd_outcome("race-rem")
    );
    let owner_won = matches!(r_own, CommandOutcome::Ok { .. });
    let ok_count = [r_own, r_rem]
        .iter()
        .filter(|o| matches!(o, CommandOutcome::Ok { .. }))
        .count();
    assert_eq!(ok_count, 1, "并发抢批严格只能一方成功");

    // 补发迟到请求也必须返回 InvalidRequest。
    owner
        .send(ClientFrame::Command {
            request_id: "race-late".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-race-1".to_owned(),
                decision: PermissionDecisionInput::Cancelled,
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("race-late").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));

    tokio::time::sleep(Duration::from_millis(40)).await;
    let decisions = env
        .harness_probe
        .recorded_decisions
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    assert_eq!(decisions.len(), 1);
    assert!(matches!(
        &decisions[0],
        HarnessPermissionDecision::Selected { option_id_raw_json }
            if option_id_raw_json == "42" || option_id_raw_json == "\"deny\""
    ));
    let complete_card = owner.wait_for_approval_card(true).await;
    assert_eq!(complete_card.subagent_session_id.as_deref(), child);
    let audits = env
        .store
        .list_approval_audits(&sid)
        .expect("approval audits");
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].subagent_session_id.as_deref(), child);
    assert_eq!(
        audits[0].selected_option_id.as_deref(),
        Some(if owner_won { "42" } else { "deny" })
    );
    assert_eq!(
        decisions[0],
        HarnessPermissionDecision::Selected {
            option_id_raw_json: if owner_won { "42" } else { r#""deny""# }.to_owned()
        }
    );

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn appr_002_cancel_driver_disconnect_and_shutdown_fail_close_pending_approvals() {
    for mode in ["cancel", "driver_drop", "shutdown"] {
        let env = build_env(
            InteractiveScript::RequestPermission {
                subagent_session_id: None,
                approval_id: format!("appr-{mode}"),
                tool_call_id: "tc-fc".to_owned(),
                tool_name: "fs.write".to_owned(),
                options: vec![HarnessPermissionOption {
                    option_id: "allow".to_owned(),
                    option_id_raw_json: "\"allow\"".to_owned(),
                    label: None,
                    kind: None,
                    raw_json: r#"{"optionId":"allow"}"#.to_owned(),
                }],
                finish_after_decision: false,
                commit_decision: true,
            },
            SessionResourcePolicy::standard(),
            DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
        );
        let (tx, rx) = connect_local_owner(&env).await;
        let mut client = TestClient::new(tx, rx);
        let sid = create_session_via_client(&client.tx, &mut client.rx, "c-fc").await;
        client
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-fc".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        client
            .send(ClientFrame::Subscribe {
                subscription_id: "watch-fc".to_owned(),
                target: SubscriptionTarget::Watch {
                    topic: WatchTopic::SessionsSummary,
                },
            })
            .await;

        client
            .send(ClientFrame::Command {
                request_id: "p-fc".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "trigger".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let _ = client.recv_cmd_outcome("p-fc").await;
        let pending = client.wait_for_approval_card(false).await;
        let (rev_pending, pending_sum) = client
            .wait_for_session_summary(&sid, 0, |s| s.pending_approvals == 1)
            .await;
        assert_eq!(pending_sum.pending_approvals, 1);

        match mode {
            "cancel" => {
                client
                    .send(ClientFrame::Command {
                        request_id: "do-cancel".to_owned(),
                        command: CommandPayload::SessionCancel(
                            auriga_protocol::SessionCancelParams {
                                session_id: sid.clone(),
                            },
                        ),
                    })
                    .await;
                let _ = client.recv_cmd_outcome("do-cancel").await;
                let done_card = client.wait_for_approval_card(true).await;
                assert_eq!(done_card.status, ApprovalCardStatus::Cancelled);
                let (rev_zero, zero_sum) = client
                    .wait_for_session_summary(&sid, rev_pending.saturating_add(1), |s| {
                        s.pending_approvals == 0
                    })
                    .await;
                assert!(rev_zero > rev_pending);
                assert_eq!(zero_sum.pending_approvals, 0);
            }
            "driver_drop" => {
                env.harness_probe.drop_events_channel();
                let done_card = client.wait_for_approval_card(true).await;
                assert_eq!(done_card.status, ApprovalCardStatus::Cancelled);
                let (rev_zero, zero_sum) = client
                    .wait_for_session_summary(&sid, rev_pending.saturating_add(1), |s| {
                        s.pending_approvals == 0
                    })
                    .await;
                assert!(rev_zero > rev_pending);
                assert_eq!(zero_sum.pending_approvals, 0);
            }
            "shutdown" => {
                env.shutdown.cancel();
                env.app.shutdown_sessions().await;
            }
            _ => unreachable!(),
        }

        let mut restarted = None;
        if mode == "shutdown" {
            tokio::time::timeout(Duration::from_secs(3), client.tx.closed())
                .await
                .expect("old ingress closed");
            let fresh = build_env_with_store(
                InteractiveScript::Immediate,
                SessionResourcePolicy::standard(),
                DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
                env.store.clone(),
            );
            let (tx, rx) = connect_local_owner(&fresh).await;
            client = TestClient::new(tx, rx);
            restarted = Some(fresh);
        }
        client
            .send(ClientFrame::Command {
                request_id: "late-allow".to_owned(),
                command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                    session_id: sid.clone(),
                    approval_id: pending.approval_id,
                    decision: PermissionDecisionInput::Selected {
                        option_id: "allow".to_owned(),
                    },
                }),
            })
            .await;
        let late = client.recv_cmd_outcome("late-allow").await;
        assert!(
            matches!(
                late,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ),
            "{mode}: {late:?}"
        );
        assert!(
            env.store
                .list_approval_audits(&sid)
                .expect("audits")
                .iter()
                .all(|a| a.selected_option_id.is_none())
        );
        if let Some(restart) = restarted {
            assert!(
                restart
                    .harness_probe
                    .recorded_decisions
                    .lock()
                    .expect("decisions")
                    .is_empty()
            );
            restart.shutdown.cancel();
            restart.app.shutdown_sessions().await;
        }
        let decisions = env
            .harness_probe
            .recorded_decisions
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        assert_eq!(
            decisions,
            vec![HarnessPermissionDecision::Cancelled],
            "{mode} 必须立即向 Harness 回送 Cancelled"
        );
        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }
}

#[tokio::test]
async fn acp_015_uncommitted_reply_closes_card_without_applied_selection() {
    let env = build_env(
        InteractiveScript::RequestPermission {
            subagent_session_id: None,
            approval_id: "appr-wire-cancelled".to_owned(),
            tool_call_id: "tool-wire-cancelled".to_owned(),
            tool_name: "write".to_owned(),
            options: vec![HarnessPermissionOption {
                option_id: "allow".to_owned(),
                option_id_raw_json: "\"allow\"".to_owned(),
                label: None,
                kind: Some("allow_once".to_owned()),
                raw_json: r#"{"optionId":"allow"}"#.to_owned(),
            }],
            finish_after_decision: false,
            commit_decision: false,
        },
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let (tx, rx) = connect_local_owner(&env).await;
    let mut client = TestClient::new(tx, rx);
    let sid = create_session_via_client(&client.tx, &mut client.rx, "wire-cancelled").await;
    client
        .send(ClientFrame::Subscribe {
            subscription_id: "wire-cancelled".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.clone(),
                resume_cursor: None,
            },
        })
        .await;
    client
        .send(ClientFrame::Command {
            request_id: "prompt-wire-cancelled".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "trigger permission".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        client.recv_cmd_outcome("prompt-wire-cancelled").await,
        CommandOutcome::Ok { .. }
    ));
    let pending = client.wait_for_approval_card(false).await;
    client
        .send(ClientFrame::Command {
            request_id: "select-wire-cancelled".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: pending.approval_id.clone(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow".to_owned(),
                },
            }),
        })
        .await;
    assert!(matches!(
        client.recv_cmd_outcome("select-wire-cancelled").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));
    let cancelled = client.wait_for_approval_card(true).await;
    assert_eq!(cancelled.approval_id, pending.approval_id);
    assert_eq!(cancelled.status, ApprovalCardStatus::Cancelled);
    assert!(cancelled.selected_option_id.is_none());
    let audits = env
        .store
        .list_approval_audits(&sid)
        .expect("approval audit");
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].approval_id, pending.approval_id);
    assert_eq!(audits[0].decision, ApprovalAuditDecision::Cancelled);
    assert!(audits[0].selected_option_id.is_none());
    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

fn audit_script() -> InteractiveScript {
    InteractiveScript::RequestPermission {
        subagent_session_id: None,
        approval_id: "appr-audit-1".to_owned(),
        tool_call_id: "tc-audit".to_owned(),
        tool_name: "shell.exec".to_owned(),
        options: vec![HarnessPermissionOption {
            option_id: "allow_once".to_owned(),
            option_id_raw_json: "\"allow_once\"".to_owned(),
            label: Some("Allow".to_owned()),
            kind: Some("allow_once".to_owned()),
            raw_json: r#"{"optionId":"allow_once"}"#.to_owned(),
        }],
        finish_after_decision: true,
        commit_decision: true,
    }
}

#[tokio::test]
async fn appr_003_audit_before_harness_reply_failure_blocks_and_zero_secret_leakage() {
    let prompt_secret = "AURIGA_APPR_PROMPT_SECRET_991122";
    let tool_secret = "AURIGA_APPR_TOOL_ARG_SECRET_334455";
    let env = build_env(
        audit_script(),
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let (local_tx, local_rx) = connect_local_owner(&env).await;
    let mut local = TestClient::new(local_tx, local_rx);
    let rem_grant = pair_and_admit_remote(&env, "dev-audit-1", PairedDeviceKind::Client);
    let (rem_tx, rem_rx) =
        connect_remote_with_grant(&env, rem_grant, ClientKind::RemoteSessionClient).await;
    let mut rem = TestClient::new(rem_tx, rem_rx);

    let sid = create_session_via_client(&local.tx, &mut local.rx, "c-audit").await;
    local
        .send(ClientFrame::Subscribe {
            subscription_id: "sub-audit".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.clone(),
                resume_cursor: None,
            },
        })
        .await;
    local
        .send(ClientFrame::Command {
            request_id: "p-audit".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: format!("{prompt_secret} {tool_secret}"),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        local.recv_cmd_outcome("p-audit").await,
        CommandOutcome::Ok { .. }
    ));
    let _ = local.wait_for_approval_card(false).await;

    // 1. 审计写入故障开关打开时，合法审批拒绝且 Harness 绝不收到响应，待决审批保持保留。
    env.store.fail_approval_audit.store(true, Ordering::SeqCst);
    local
        .send(ClientFrame::Command {
            request_id: "dec-fail".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-audit-1".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
        })
        .await;
    let fail_out = local.recv_cmd_outcome("dec-fail").await;
    assert!(matches!(
        fail_out,
        CommandOutcome::Err {
            category: ContractErrorCategory::InternalUnavailable,
            ..
        }
    ));
    let fail_text = format!("{fail_out:?}");
    assert!(!fail_text.contains(prompt_secret) && !fail_text.contains(tool_secret));
    assert!(
        env.harness_probe
            .recorded_decisions
            .lock()
            .is_ok_and(|g| g.is_empty()),
        "审计落库失败时绝不能向 Harness 回送放行裁决"
    );

    // 2. 关闭故障开关后，由 RemoteClient (dev-audit-1) 重新审批通过并记录最小来源审计。
    env.store.fail_approval_audit.store(false, Ordering::SeqCst);
    env.store
        .fail_approval_finalization_once
        .store(true, Ordering::SeqCst);
    env.store
        .fail_idempotency_write_once
        .store(true, Ordering::SeqCst);
    assert_applied_approval_replays_after_store_write_failure(&env, &mut rem, &sid).await;
    let approved = local.wait_for_approval_card(true).await;
    assert_eq!(approved.status, ApprovalCardStatus::Approved);
    wait_for_audit_finalization(&env).await;
    assert_final_approval_audit(&env, &sid, prompt_secret, tool_secret);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

async fn assert_applied_approval_replays_after_store_write_failure(
    env: &TestEnv,
    rem: &mut TestClient,
    sid: &str,
) {
    let request = ClientFrame::Command {
        request_id: "dec-ok".to_owned(),
        command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: sid.to_owned(),
            approval_id: "appr-audit-1".to_owned(),
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }),
    };
    rem.send(request.clone()).await;
    let applied = rem.recv_cmd_outcome("dec-ok").await;
    assert!(matches!(&applied, CommandOutcome::Ok {
        response: CommandResponse::ApprovalDecide(result)
    } if result.applied));
    assert!(!env.store.fail_idempotency_write_once.load(Ordering::SeqCst));
    for corrupt in [1, 2] {
        env.store.corrupt_approval.store(corrupt, Ordering::SeqCst);
        let writes = env.store.persistent_record_calls.load(Ordering::SeqCst);
        rem.send(request.clone()).await;
        let result = rem.recv_cmd_outcome("dec-ok").await;
        assert!(matches!(
            result,
            CommandOutcome::Err {
                category: ContractErrorCategory::ReceiptUnavailable,
                ..
            }
        ));
        assert_eq!(
            env.store.persistent_record_calls.load(Ordering::SeqCst),
            writes
        );
    }
    env.store.corrupt_approval.store(0, Ordering::SeqCst);

    env.store
        .fail_idempotency_check
        .store(true, Ordering::SeqCst);
    rem.send(request.clone()).await;
    assert_eq!(rem.recv_cmd_outcome("dec-ok").await, applied);
    rem.send(ClientFrame::Command {
        request_id: "dec-ok".to_owned(),
        command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: sid.to_owned(),
            approval_id: "appr-audit-1".to_owned(),
            decision: PermissionDecisionInput::Cancelled,
        }),
    })
    .await;
    assert!(matches!(
        rem.recv_cmd_outcome("dec-ok").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));
    env.store
        .fail_idempotency_check
        .store(false, Ordering::SeqCst);

    let write_count = env.store.persistent_record_calls.load(Ordering::SeqCst);
    rem.send(request.clone()).await;
    assert_eq!(rem.recv_cmd_outcome("dec-ok").await, applied);
    assert_eq!(
        env.store.persistent_record_calls.load(Ordering::SeqCst),
        write_count + 1
    );
    rem.send(request).await;
    assert_eq!(rem.recv_cmd_outcome("dec-ok").await, applied);
    assert_eq!(
        env.store.persistent_record_calls.load(Ordering::SeqCst),
        write_count + 1
    );
}

async fn wait_for_audit_finalization(env: &TestEnv) {
    tokio::time::timeout(
        Duration::from_secs(3),
        env.store.approval_finalized.notified(),
    )
    .await
    .expect("retry temporary audit finalization failure");
    assert!(
        !env.store
            .fail_approval_finalization_once
            .load(Ordering::SeqCst)
    );
    assert_eq!(
        env.harness_probe
            .recorded_decisions
            .lock()
            .unwrap()
            .as_slice(),
        &[HarnessPermissionDecision::Selected {
            option_id_raw_json: "\"allow_once\"".to_owned()
        }]
    );
}

fn assert_final_approval_audit(env: &TestEnv, sid: &str, prompt_secret: &str, tool_secret: &str) {
    let audits = env
        .store
        .list_approval_audits(sid)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].source_channel, ApprovalSourceChannel::RemoteWss);
    assert_eq!(audits[0].source_actor, "device:dev-audit-1");
    assert_eq!(audits[0].decision, ApprovalAuditDecision::Selected);
    assert_eq!(audits[0].selected_option_id.as_deref(), Some("allow_once"));
    let audit_dbg = format!("{audits:?}");
    assert!(!audit_dbg.contains(prompt_secret) && !audit_dbg.contains(tool_secret));
}

// ============================================================================
// M2-2: 主子会话树统一 SessionActor、0ms 子审批与零进程只读分页测试
// ============================================================================

#[derive(Default)]
struct RecordingSnapshotSink {
    deltas: Mutex<Vec<(String, TimelineEventStamp, DeltaMergeMode, TimelineDelta)>>,
    flush_keep_dirty_calls: AtomicUsize,
    flush_clean_calls: AtomicUsize,
}

impl SnapshotWriteSink for RecordingSnapshotSink {
    fn mark_session_active(&self, _root_session_id: &str) {}

    fn append_delta(
        &self,
        root_session_id: &str,
        stamp: TimelineEventStamp,
        merge_mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) {
        if let Ok(mut list) = self.deltas.lock() {
            list.push((root_session_id.to_owned(), stamp, merge_mode, delta));
        }
    }

    fn flush_session_clean(&self, _root_session_id: &str) {
        self.flush_clean_calls.fetch_add(1, Ordering::SeqCst);
    }

    fn flush_pending_keep_dirty(
        &self,
        _root_session_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        self.flush_keep_dirty_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

struct StubSnapshotReadSource {
    anchors: Vec<(u32, String)>,
    anchor_reads: Mutex<Vec<(String, TimelineGeneration)>>,
    fail_anchors: bool,
    history_calls: AtomicUsize,
    subagents_calls: AtomicUsize,
    recorded_turns_per_page: Mutex<Vec<u16>>,
}

impl StubSnapshotReadSource {
    fn new() -> Self {
        Self {
            anchors: Vec::new(),
            anchor_reads: Mutex::default(),
            fail_anchors: false,
            history_calls: AtomicUsize::new(0),
            subagents_calls: AtomicUsize::new(0),
            recorded_turns_per_page: Mutex::new(Vec::new()),
        }
    }
}

impl SnapshotReadSource for StubSnapshotReadSource {
    fn list_turn_anchors(
        &self,
        sid: &str,
        generation: TimelineGeneration,
    ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
        self.anchor_reads
            .lock()
            .unwrap()
            .push((sid.to_owned(), generation));
        if self.fail_anchors {
            Err(ContractErrorCategory::InternalUnavailable)
        } else {
            Ok(self.anchors.clone())
        }
    }

    fn query_history_page(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        subagent_session_id: Option<&str>,
        _direction: TurnPageDirectionWire,
        _cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory> {
        self.history_calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut list) = self.recorded_turns_per_page.lock() {
            list.push(turns_per_page);
        }
        let gen_val = generation.unwrap_or_else(|| TimelineGeneration::new(0x5555, 1));
        let stamp = TimelineEventStamp::try_in_place_update(
            gen_val,
            std::num::NonZeroU64::new(42).unwrap_or(std::num::NonZeroU64::MIN),
            std::num::NonZeroU64::new(42).unwrap_or(std::num::NonZeroU64::MIN),
        )
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(SessionHistoryPageResult {
            boundary_seq: None,
            recovery_id: None,
            required_scopes: None,
            first_turn: None,
            last_turn: None,
            first_turn_complete: None,
            last_turn_complete: None,
            next_continuation: None,
            session_id: root_session_id.to_owned(),
            generation: Some(gen_val),
            subagent_session_id: subagent_session_id.map(str::to_owned),
            items: vec![TimelineHistoryItem {
                display: None,
                details: None,
                stamp,
                turn_index: 0,
                item_key: "cold-item".to_owned(),
                kind: TimelineItemKind::AssistantMessage,
                merge_mode: DeltaMergeMode::Append,
                is_complete: true,
                text: "from-cold-snapshot".to_owned(),
                subagent_session_id: subagent_session_id.map(str::to_owned),
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                compacted_at_ms: None,
                created_at_ms: None,
                payload_raw_bytes: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
            }],
            next_cursor_turn: None,
            persisted_watermark_seq: 42,
            has_write_gap: false,
        })
    }

    fn list_subagents(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        parent_session_id: Option<&str>,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory> {
        self.subagents_calls.fetch_add(1, Ordering::SeqCst);
        let gen_val = generation.unwrap_or_else(|| TimelineGeneration::new(0x5555, 1));
        let eff_parent = parent_session_id.unwrap_or(root_session_id);
        Ok(SessionSubagentsListResult {
            session_id: root_session_id.to_owned(),
            generation: Some(gen_val),
            subagents: vec![SubagentIndexEntry {
                delegation_id: "del-cold".to_owned(),
                subagent_session_id: "sub-cold".to_owned(),
                parent_session_id: eff_parent.to_owned(),
                parent_anchor_seq: 2,
                parent_turn_index: 0,
                parent_tool_call_id: None,
                title: "Cold Child".to_owned(),
                status: SubagentStatus::Completed,
                has_history: true,
            }],
        })
    }
}

#[derive(Default)]
struct ManualCalls {
    prompts: Mutex<Vec<String>>,
    received: Mutex<Vec<String>>,
    reject_next_prompt: AtomicBool,
    configs: Mutex<Vec<String>>,
    pause_config: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    cancels: Mutex<Vec<String>>,
    reverts: Mutex<Vec<String>>,
    shutdowns: recovery_lifecycle::ShutdownProbe,
}

struct ManualHarnessSession {
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    root: String,
    calls: Arc<ManualCalls>,
}

impl HarnessSessionHandle for ManualHarnessSession {
    fn set_session_config<'a>(
        &'a self,
        _patch: &'a crate::ports::harness::SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), crate::ports::harness::SessionConfigApplyError>> {
        use crate::ports::harness::SessionConfigApplyError;

        self.calls.configs.lock().unwrap().push(self.root.clone());
        let gate = self.calls.pause_config.lock().unwrap().take();
        Box::pin(async move {
            let Some((arrived, release)) = gate else {
                return Err(SessionConfigApplyError::unsupported());
            };
            let _ = arrived.send(());
            let _ = release.await;
            Ok(())
        })
    }

    fn prompt(
        &self,
        text: &str,
        _attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.calls.prompts.lock().unwrap().push(self.root.clone());
        self.calls.received.lock().unwrap().push(text.to_owned());
        if self.calls.reject_next_prompt.swap(false, Ordering::SeqCst) {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        }
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.calls.cancels.lock().unwrap().push(self.root.clone());
        let tx = self.events_tx.clone();
        Box::pin(async move {
            let _ = tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            Ok(())
        })
    }

    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.calls
            .reverts
            .lock()
            .unwrap()
            .push(before_native_turn_id.to_owned());
        Box::pin(async { Ok(()) })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.calls.shutdowns.shutdown(&self.root)
    }
}

type OpenHook = Box<
    dyn FnOnce(
            OpenedHarnessSession,
        ) -> BoxFuture<'static, Result<OpenedHarnessSession, ContractErrorCategory>>
        + Send,
>;

struct ManualHarnessPort {
    next_open: Mutex<Option<OpenHook>>,
    permission_modes: Mutex<Vec<auriga_protocol::HarnessPermissionModeWire>>,
    calls: Arc<ManualCalls>,
    supports_revert: bool,
    supports_fork: bool,
    lifecycle: crate::ports::harness::HarnessNativeLifecycle,
    default_model: Option<String>,
    initial_models: Mutex<Vec<Option<String>>>,
    start_calls: AtomicUsize,
    resume_calls: AtomicUsize,
    last_events_tx: Mutex<Option<mpsc::Sender<HarnessStreamEvent>>>,
}

impl ManualHarnessPort {
    fn new() -> Self {
        Self {
            next_open: Mutex::default(),
            permission_modes: Mutex::default(),
            calls: Arc::default(),
            supports_revert: false,
            supports_fork: false,
            lifecycle: crate::ports::harness::HarnessNativeLifecycle::default(),
            default_model: None,
            initial_models: Mutex::default(),
            start_calls: AtomicUsize::new(0),
            resume_calls: AtomicUsize::new(0),
            last_events_tx: Mutex::new(None),
        }
    }

    fn sender(&self) -> mpsc::Sender<HarnessStreamEvent> {
        self.last_events_tx
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| panic!("manual harness sender not initialized"))
    }
}

impl HarnessPort for ManualHarnessPort {
    fn capabilities(
        &self,
        _harness_id: &str,
    ) -> BoxFuture<'_, auriga_protocol::HarnessCapabilities> {
        Box::pin(async move {
            auriga_protocol::HarnessCapabilities {
                supports_revert: self.supports_revert,
                supports_fork: self.supports_fork,
                permission_modes: self.permission_modes.lock().unwrap().clone(),
                default_model: self.default_model.clone(),
                ..Default::default()
            }
        })
    }

    fn native_lifecycle(
        &self,
        _harness_id: &str,
    ) -> BoxFuture<'_, crate::ports::harness::HarnessNativeLifecycle> {
        Box::pin(async move { self.lifecycle })
    }

    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        initial: crate::ports::harness::HarnessInitialSessionConfig,
    ) -> BoxFuture<'_, Result<crate::ports::harness::StartedHarnessSession, ContractErrorCategory>>
    {
        let applied = initial.model.is_some() && self.default_model.is_some();
        self.initial_models.lock().unwrap().push(initial.model);
        Box::pin(async move {
            Ok(crate::ports::harness::StartedHarnessSession {
                session: self.start_session(spec).await?,
                initial_config_applied: applied,
            })
        })
    }

    fn fork_thread(
        &self,
        _spec: HarnessLaunchSpec,
        source: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async move { Ok(format!("fork-{source}")) })
    }

    fn revert_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        before_native_turn_id: String,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.calls
            .reverts
            .lock()
            .unwrap()
            .push(before_native_turn_id);
        Box::pin(async { Ok(()) })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let calls = self.calls.clone();
        let idx = self.start_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let slot = &self.last_events_tx;
        let hook = self.next_open.lock().unwrap().take();
        let (tx, rx) = mpsc::channel(256);
        if let Ok(mut g) = slot.lock() {
            *g = Some(tx.clone());
        }
        Box::pin(async move {
            let opened = OpenedHarnessSession {
                native_session_id: Some(format!("native-root-{idx}")),
                handle: Arc::new(ManualHarnessSession {
                    events_tx: tx,
                    root: spec.root_session_id.unwrap_or_default(),
                    calls,
                }),
                events: rx,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::new(),
            };
            match hook {
                Some(intercept) => intercept(opened).await,
                None => Ok(opened),
            }
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        self.resume_calls.fetch_add(1, Ordering::SeqCst);
        let fut = self.start_session(spec);
        Box::pin(async move {
            let mut opened = fut.await?;
            opened.native_session_id = Some(native_session_id);
            Ok(opened)
        })
    }
}

struct ManualTestEnv {
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    store: Arc<FaultyControlStore>,
    sink: Arc<RecordingSnapshotSink>,
    reader: Arc<StubSnapshotReadSource>,
    harness: Arc<ManualHarnessPort>,
    shutdown: CancellationToken,
}

fn build_manual_env() -> ManualTestEnv {
    manual_env(false)
}

fn manual_env(supports_revert: bool) -> ManualTestEnv {
    let owner_id = OsUserId::new("owner-manual").unwrap_or_else(|| unreachable!());
    let trust = Arc::new(TrustGate::new(
        0xDEAD,
        owner_id,
        Box::new(AlwaysValidVerifier),
    ));
    let store = Arc::new(FaultyControlStore::new());
    let sink = Arc::new(RecordingSnapshotSink::default());
    let reader = Arc::new(StubSnapshotReadSource::new());
    let harness = Arc::new(ManualHarnessPort {
        supports_revert,
        ..ManualHarnessPort::new()
    });
    let app = Arc::new(
        ControlPlaneApp::new(
            AppConfig::new("node-m22-manual"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(UnavailableRecovery),
            Arc::clone(&sink) as Arc<dyn SnapshotWriteSink>,
            Arc::clone(&harness) as Arc<dyn HarnessPort>,
        )
        .with_snapshot_reader(Arc::clone(&reader) as Arc<dyn SnapshotReadSource>),
    );
    ManualTestEnv {
        app,
        registry: ConnectionRegistry::new(),
        store,
        sink,
        reader,
        harness,
        shutdown: CancellationToken::new(),
    }
}

async fn connect_manual_owner_with_cap(env: &ManualTestEnv, cap: usize) -> TestClient {
    let (in_tx, in_rx) = mpsc::channel(cap);
    let (out_tx, mut out_rx) = mpsc::channel(cap);
    tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
        in_rx,
        out_tx,
        env.shutdown.child_token(),
    ));
    let _ = in_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await;
    match tokio::time::timeout(Duration::from_secs(2), out_rx.recv()).await {
        Ok(Some(ServerFrame::Welcome { welcome }))
            if welcome.granted_scope == AccessScope::LocalOwner => {}
        other => panic!("expected LocalOwner Welcome, got {other:?}"),
    }
    TestClient::new(in_tx, out_rx)
}

async fn create_and_subscribe_manual(client: &mut TestClient, sub_id: &str) -> String {
    client
        .send(ClientFrame::Command {
            request_id: format!("c-{sub_id}"),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: "D:/repo-m22".to_owned(),
                harness_id: "codex".to_owned(),
                title: Some("m22-tree".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    let sid = match client.recv_cmd_outcome(&format!("c-{sub_id}")).await {
        CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(r),
        } => r.session_id,
        other => panic!("unexpected create outcome: {other:?}"),
    };
    client
        .send(ClientFrame::Subscribe {
            subscription_id: sub_id.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.clone(),
                resume_cursor: None,
            },
        })
        .await;
    sid
}

#[tokio::test]
async fn sess_011_single_actor_subagent_tree_normalization_and_interleaved_coalescing() {
    let env = build_manual_env();
    // 1. 验证父 ID 归一化、多层嵌套作用域与相同 item_key 在不同子作用域互不碰撞。
    let mut c_full = connect_manual_owner_with_cap(&env, 128).await;
    let sid = create_and_subscribe_manual(&mut c_full, "sub-full").await;

    c_full
        .send(ClientFrame::Command {
            request_id: "p-tree".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "spawn-tree".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        c_full.recv_cmd_outcome("p-tree").await,
        CommandOutcome::Ok { .. }
    ));

    let ev_tx = env.harness.sender();
    let _ = ev_tx
        .send(HarnessStreamEvent::SubagentDelegated {
            delegation_id: "del-alpha".to_owned(),
            subagent_session_id: "sub-alpha".to_owned(),
            parent_session_id: "native-root-1".to_owned(),
            parent_tool_call_id: Some("tc-a".to_owned()),
            title: "Alpha".to_owned(),
            status: SubagentStatus::Running,
        })
        .await;
    let _ = ev_tx
        .send(HarnessStreamEvent::SubagentDelegated {
            delegation_id: "del-beta".to_owned(),
            subagent_session_id: "sub-beta".to_owned(),
            parent_session_id: "sub-alpha".to_owned(),
            parent_tool_call_id: None,
            title: "Beta".to_owned(),
            status: SubagentStatus::Running,
        })
        .await;
    let _ = ev_tx
        .send(HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: "msg".to_owned(),
            subagent_session_id: None,
            kind: TimelineItemKind::AssistantMessage,
            is_complete: false,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some("root-part".to_owned()),
        })
        .await;
    let _ = ev_tx
        .send(HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: "msg".to_owned(),
            subagent_session_id: Some("sub-alpha".to_owned()),
            kind: TimelineItemKind::AssistantMessage,
            is_complete: false,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some("alpha-part".to_owned()),
        })
        .await;
    let _ = ev_tx
        .send(HarnessStreamEvent::Delta {
            background: false,
            display: None,
            item_key: "msg".to_owned(),
            subagent_session_id: Some("sub-beta".to_owned()),
            kind: TimelineItemKind::AssistantMessage,
            is_complete: true,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some("beta-part".to_owned()),
        })
        .await;

    let mut got_deltas = Vec::new();
    for frame in c_full.buffered.drain(..) {
        if let ServerFrame::StreamDelta { frame, .. } = frame {
            got_deltas.push(frame);
        }
    }
    while got_deltas.len() < 6 {
        if let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_secs(2), c_full.rx.recv()).await
        {
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                got_deltas.push(frame);
            }
        } else {
            break;
        }
    }
    assert_eq!(got_deltas.len(), 6);
    let del_alpha_frame = got_deltas
        .iter()
        .find(|f| {
            f.delta
                .delegation
                .as_ref()
                .is_some_and(|d| d.delegation_id == "del-alpha")
        })
        .unwrap_or_else(|| panic!("missing del-alpha"));
    assert_eq!(del_alpha_frame.delta.subagent_session_id, None);
    assert_eq!(
        del_alpha_frame
            .delta
            .delegation
            .as_ref()
            .map(|d| d.parent_session_id.as_str()),
        Some(sid.as_str()),
        "原生根 ID 必须归一化为根会话逻辑 ID"
    );
    let del_beta_frame = got_deltas
        .iter()
        .find(|f| {
            f.delta
                .delegation
                .as_ref()
                .is_some_and(|d| d.delegation_id == "del-beta")
        })
        .unwrap_or_else(|| panic!("missing del-beta"));
    assert_eq!(
        del_beta_frame.delta.subagent_session_id.as_deref(),
        Some("sub-alpha")
    );
    let root_msg = got_deltas
        .iter()
        .find(|f| f.delta.text_delta.as_deref() == Some("root-part"))
        .unwrap_or_else(|| panic!("missing root-part"));
    let alpha_msg = got_deltas
        .iter()
        .find(|f| f.delta.text_delta.as_deref() == Some("alpha-part"))
        .unwrap_or_else(|| panic!("missing alpha-part"));
    let beta_msg = got_deltas
        .iter()
        .find(|f| f.delta.text_delta.as_deref() == Some("beta-part"))
        .unwrap_or_else(|| panic!("missing beta-part"));
    assert_ne!(root_msg.stamp.anchor_seq(), alpha_msg.stamp.anchor_seq());
    assert_ne!(alpha_msg.stamp.anchor_seq(), beta_msg.stamp.anchor_seq());

    // 2. 验证慢连接合帧：先用 cap=1 通道阻塞出站排空，注入两个子 Agent 的 4 条交错分片后读取，严格合成 2 帧且 coalesced == true。
    let mut c_slow = connect_manual_owner_with_cap(&env, 1).await;
    c_slow
        .send(ClientFrame::Subscribe {
            subscription_id: "sub-slow".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: sid.clone(),
                resume_cursor: None,
            },
        })
        .await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    while let Ok(Some(_)) = tokio::time::timeout(Duration::from_millis(20), c_slow.rx.recv()).await
    {
    }

    // 发一条只读命令占满 cap=1 出站队列且不消费，触发订阅侧积压合帧。
    c_slow
        .send(ClientFrame::Command {
            request_id: "fill-cap".to_owned(),
            command: CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
                session_id: sid.clone(),
                generation: None,
                parent_session_id: None,
            }),
        })
        .await;
    tokio::time::sleep(Duration::from_millis(25)).await;

    for (sub, is_done, text) in [
        ("sub-alpha", false, "A1"),
        ("sub-beta", false, "B1"),
        ("sub-alpha", true, "-A2"),
        ("sub-beta", true, "-B2"),
    ] {
        let _ = ev_tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: "interleave".to_owned(),
                subagent_session_id: Some(sub.to_owned()),
                kind: TimelineItemKind::AssistantMessage,
                is_complete: is_done,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(text.to_owned()),
            })
            .await;
    }
    // 再补充一次 SubagentDelegation 首帧 -> Running 与完成更新交错折叠，验证 delegation 元数据保真及 Replace 语义不丢失。
    let _ = ev_tx
        .send(HarnessStreamEvent::SubagentDelegated {
            delegation_id: "del-coalesce".to_owned(),
            subagent_session_id: "sub-gamma".to_owned(),
            parent_session_id: sid.clone(),
            parent_tool_call_id: Some("tc-coal".to_owned()),
            title: "Gamma Initial".to_owned(),
            status: SubagentStatus::Running,
        })
        .await;
    let _ = ev_tx
        .send(HarnessStreamEvent::SubagentDelegated {
            delegation_id: "del-coalesce".to_owned(),
            subagent_session_id: "sub-gamma".to_owned(),
            parent_session_id: sid.clone(),
            parent_tool_call_id: None,
            title: "Gamma Final".to_owned(),
            status: SubagentStatus::Completed,
        })
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut coalesced_frames = Vec::new();
    let mut del_coalesce_frame = None;
    while let Ok(Some(frame)) =
        tokio::time::timeout(Duration::from_millis(120), c_slow.rx.recv()).await
    {
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == "sub-slow"
        {
            if frame.delta.text_delta.as_deref() == Some("A1-A2")
                || frame.delta.text_delta.as_deref() == Some("B1-B2")
            {
                coalesced_frames.push(frame);
            } else if frame
                .delta
                .delegation
                .as_ref()
                .is_some_and(|d| d.delegation_id == "del-coalesce")
            {
                del_coalesce_frame = Some(frame);
            }
        }
    }
    assert_eq!(coalesced_frames.len(), 2, "4 条交错分片必须严格折叠为 2 帧");
    assert!(
        coalesced_frames.iter().all(|f| f.coalesced),
        "每帧均须标记 coalesced == true"
    );
    assert_eq!(
        coalesced_frames[0].delta.subagent_session_id.as_deref(),
        Some("sub-alpha")
    );
    assert_eq!(
        coalesced_frames[1].delta.subagent_session_id.as_deref(),
        Some("sub-beta")
    );
    let del_cf = del_coalesce_frame.unwrap_or_else(|| panic!("missing coalesced delegation frame"));
    assert!(del_cf.coalesced);
    assert_eq!(del_cf.merge_mode, DeltaMergeMode::Replace);
    assert_eq!(
        del_cf.delta.delegation.as_ref().map(|d| d.status),
        Some(SubagentStatus::Completed)
    );
    assert_eq!(del_cf.delta.text_delta.as_deref(), Some("Gamma Final"));
    assert_eq!(env.harness.start_calls.load(Ordering::SeqCst), 1);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn sess_012_cancel_fails_whole_tree_while_subagent_finish_isolates_siblings() {
    let env = build_manual_env();
    let mut client = connect_manual_owner_with_cap(&env, 128).await;
    let sid = create_and_subscribe_manual(&mut client, "sub-cancel").await;

    client
        .send(ClientFrame::Command {
            request_id: "p-c".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "tree-approvals".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        client.recv_cmd_outcome("p-c").await,
        CommandOutcome::Ok { .. }
    ));

    let ev_tx = env.harness.sender();
    let opts = vec![HarnessPermissionOption {
        option_id: "allow".to_owned(),
        option_id_raw_json: "\"allow\"".to_owned(),
        label: Some("Allow".to_owned()),
        kind: None,
        raw_json: r#"{"optionId":"allow"}"#.to_owned(),
    }];
    let (tx_root, mut rx_root) = oneshot::channel();
    let (tx_alpha, mut rx_alpha) = oneshot::channel();
    let (tx_beta, rx_beta) = oneshot::channel();

    for (aid, sub, tx) in [
        ("appr-root", None, tx_root),
        ("appr-alpha", Some("sub-alpha".to_owned()), tx_alpha),
        ("appr-beta", Some("sub-beta".to_owned()), tx_beta),
    ] {
        let (_committed, receipt) = oneshot::channel();
        let _ = ev_tx
            .send(HarnessStreamEvent::PermissionRequested(
                HarnessPermissionRequest {
                    approval_id: aid.to_owned(),
                    subagent_session_id: sub,
                    tool_call_id: format!("tc-{aid}"),
                    tool_name: "shell".to_owned(),
                    options: opts.clone(),
                    responder: tx,
                    response_committed: receipt,
                },
            ))
            .await;
    }
    tokio::time::sleep(Duration::from_millis(30)).await;

    // 1. SubagentTurnFinished(sub-alpha) 只应 fail-close sub-alpha 的审批，不得影响 root 与 sub-beta！
    let _ = ev_tx
        .send(HarnessStreamEvent::SubagentTurnFinished {
            subagent_session_id: "sub-alpha".to_owned(),
            stop_reason: "end_turn".to_owned(),
        })
        .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), &mut rx_alpha)
            .await
            .unwrap_or_else(|_| panic!("alpha responder timeout")),
        Ok(HarnessPermissionDecision::Cancelled)
    );
    assert!(
        matches!(rx_root.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
        "root 待决审批不应被子回合结束波及"
    );

    // 2. 主会话 SessionCancel 必须收敛剩余整棵树（root + sub-beta）全部待决审批并保留各自作用域。
    client
        .send(ClientFrame::Command {
            request_id: "cancel-all".to_owned(),
            command: CommandPayload::SessionCancel(auriga_protocol::SessionCancelParams {
                session_id: sid.clone(),
            }),
        })
        .await;
    assert!(matches!(
        client.recv_cmd_outcome("cancel-all").await,
        CommandOutcome::Ok { .. }
    ));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), rx_root)
            .await
            .unwrap_or_else(|_| panic!("root responder timeout")),
        Ok(HarnessPermissionDecision::Cancelled)
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), rx_beta)
            .await
            .unwrap_or_else(|_| panic!("beta responder timeout")),
        Ok(HarnessPermissionDecision::Cancelled)
    );

    let mut cancelled_cards = Vec::new();
    for frame in client.buffered.drain(..) {
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Cancelled
        {
            assert_eq!(frame.delta.subagent_session_id, card.subagent_session_id);
            cancelled_cards.push((card.approval_id, card.subagent_session_id));
        }
    }
    while let Ok(Some(frame)) =
        tokio::time::timeout(Duration::from_millis(80), client.rx.recv()).await
    {
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Cancelled
        {
            assert_eq!(frame.delta.subagent_session_id, card.subagent_session_id);
            cancelled_cards.push((card.approval_id, card.subagent_session_id));
        }
    }
    assert!(cancelled_cards.contains(&("appr-alpha".to_owned(), Some("sub-alpha".to_owned()))));
    assert!(cancelled_cards.contains(&("appr-beta".to_owned(), Some("sub-beta".to_owned()))));
    assert!(cancelled_cards.contains(&("appr-root".to_owned(), None)));
    assert_eq!(env.harness.start_calls.load(Ordering::SeqCst), 1);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn sess_013_zero_process_history_and_subagents_list_with_rbac_and_validation() {
    let env = build_manual_env();
    let owner_id = OsUserId::new("owner-manual").unwrap_or_else(|| unreachable!());
    let local_grant = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("admit_local failed: {e:?}"));
    let admin_tok = local_grant
        .admin_token()
        .unwrap_or_else(|| panic!("missing admin token"));
    env.app
        .trust()
        .approve_pairing(
            admin_tok,
            PairedDevice {
                device_id: "dev-notif".to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 1,
                },
                public_key: vec![1, 2, 3],
            },
        )
        .unwrap_or_else(|e| panic!("approve_pairing failed: {e:?}"));
    let notif_grant = env
        .app
        .trust()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-notif".to_owned(),
                compact_jws: "valid-jws".to_owned(),
            },
        )
        .unwrap_or_else(|e| panic!("admit_remote failed: {e:?}"));

    let (admin_tx, admin_in_rx) = mpsc::channel(32);
    let (admin_out_tx, mut admin_rx) = mpsc::channel(32);
    tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(owner_id)),
        admin_in_rx,
        admin_out_tx,
        env.shutdown.child_token(),
    ));
    let _ = admin_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        admin_rx.recv().await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::LocalAdmin
    ));
    let mut admin = TestClient::new(admin_tx, admin_rx);

    let (notif_tx, notif_in_rx) = mpsc::channel(32);
    let (notif_out_tx, mut notif_rx) = mpsc::channel(32);
    tokio::spawn(serve_connection(
        Arc::clone(&env.app),
        Arc::clone(&env.registry),
        IngressPeerAuth::PreAuthorized(notif_grant),
        notif_in_rx,
        notif_out_tx,
        env.shutdown.child_token(),
    ));
    let _ = notif_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteNotifierRelay),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        notif_rx.recv().await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::RemoteNotifier
    ));
    let mut notif = TestClient::new(notif_tx, notif_rx);

    let mut owner = connect_manual_owner_with_cap(&env, 32).await;

    // 预登记目标冷会话记录，用于区分已登记合法冷查与未登记会话拒斥。
    let _ = env.store.register_workspace(WorkspaceRecord {
        workspace_id: "ws-cold".to_owned(),
        canonical_path: "D:/cold-repo".to_owned(),
        display_name: "ColdRepo".to_owned(),
        created_at_ms: 100,
    });
    let _ = env.store.create_session(SessionRecord {
        session_id: "cold-sess".to_owned(),
        workspace_id: "ws-cold".to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: None,
        title: Some("Cold".to_owned()),
        archived: false,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        created_at_ms: 100,
        updated_at_ms: 100,
    });

    for (idx, client) in [&mut admin, &mut notif].into_iter().enumerate() {
        for (sub_idx, cmd) in [
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: "cold-sess".to_owned(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: None,
            }),
            CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
                session_id: "cold-sess".to_owned(),
                generation: None,
                parent_session_id: None,
            }),
        ]
        .into_iter()
        .enumerate()
        {
            let req_id = format!("unauth-{idx}-{sub_idx}");
            client
                .send(ClientFrame::Command {
                    request_id: req_id.clone(),
                    command: cmd,
                })
                .await;
            assert!(matches!(
                client.recv_cmd_outcome(&req_id).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }
    }
    assert_eq!(env.sink.flush_keep_dirty_calls.load(Ordering::SeqCst), 0);

    for (idx, bad_cmd) in [
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "missing-sess".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
        }),
        CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
            session_id: "missing-sess".to_owned(),
            generation: None,
            parent_session_id: None,
        }),
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "cold-sess".to_owned(),
            generation: None,
            subagent_session_id: Some("   ".to_owned()),
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
        }),
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "cold-sess".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::Unknown),
            cursor_turn: None,
            turns_per_page: None,
        }),
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: Some(String::new()),
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: "cold-sess".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: Some(0),
        }),
        CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
            session_id: "cold-sess".to_owned(),
            generation: None,
            parent_session_id: Some(String::new()),
        }),
    ]
    .into_iter()
    .enumerate()
    {
        let rid = format!("bad-{idx}");
        owner
            .send(ClientFrame::Command {
                request_id: rid.clone(),
                command: bad_cmd,
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome(&rid).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
    }

    owner
        .send(ClientFrame::Command {
            request_id: "hist-default".to_owned(),
            command: CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: "cold-sess".to_owned(),
                generation: None,
                subagent_session_id: Some("sub-cold".to_owned()),
                direction: Some(TurnPageDirectionWire::ForwardFromFirst),
                cursor_turn: None,
                turns_per_page: None,
            }),
        })
        .await;
    match owner.recv_cmd_outcome("hist-default").await {
        CommandOutcome::Ok {
            response: CommandResponse::SessionHistoryPage(page),
        } => {
            assert_eq!(page.persisted_watermark_seq, 42);
            assert_eq!(page.subagent_session_id.as_deref(), Some("sub-cold"));
            assert_eq!(page.items.len(), 1);
        }
        other => panic!("unexpected hist-default outcome: {other:?}"),
    }

    owner
        .send(ClientFrame::Command {
            request_id: "hist-clamp".to_owned(),
            command: CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: "cold-sess".to_owned(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(999),
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("hist-clamp").await,
        CommandOutcome::Ok {
            response: CommandResponse::SessionHistoryPage(_),
        }
    ));

    owner
        .send(ClientFrame::Command {
            request_id: "subs-ok".to_owned(),
            command: CommandPayload::SessionSubagentsList(SessionSubagentsListParams {
                session_id: "cold-sess".to_owned(),
                generation: None,
                parent_session_id: None,
            }),
        })
        .await;
    match owner.recv_cmd_outcome("subs-ok").await {
        CommandOutcome::Ok {
            response: CommandResponse::SessionSubagentsList(list),
        } => {
            assert_eq!(list.subagents.len(), 1);
            assert_eq!(list.subagents[0].parent_session_id, "cold-sess");
        }
        other => panic!("unexpected subs-ok outcome: {other:?}"),
    }

    assert_eq!(
        env.reader
            .recorded_turns_per_page
            .lock()
            .expect("lock turns")
            .as_slice(),
        &[10, 50],
        "未传 turns_per_page 应默认 10，超出 50 必须钳制至 50"
    );
    assert_eq!(env.sink.flush_keep_dirty_calls.load(Ordering::SeqCst), 3);
    assert_eq!(env.reader.history_calls.load(Ordering::SeqCst), 2);
    assert_eq!(env.reader.subagents_calls.load(Ordering::SeqCst), 1);
    assert_eq!(env.harness.start_calls.load(Ordering::SeqCst), 0);
    assert_eq!(env.harness.resume_calls.load(Ordering::SeqCst), 0);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn appr_004_subagent_approval_0ms_serial_decision_and_audit() {
    let env = build_manual_env();
    let mut owner = connect_manual_owner_with_cap(&env, 64).await;
    let sid = create_and_subscribe_manual(&mut owner, "sub-appr4").await;

    owner
        .send(ClientFrame::Command {
            request_id: "p-appr4".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "sub-approval-0ms".to_owned(),
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("p-appr4").await,
        CommandOutcome::Ok { .. }
    ));

    let ev_tx = env.harness.sender();
    let (resp_tx, resp_rx) = oneshot::channel();
    let (committed, receipt) = oneshot::channel();
    let decision = tokio::spawn(async move {
        let decision = resp_rx.await;
        let _ = committed.send(true);
        decision
    });
    let _ = ev_tx
        .send(HarnessStreamEvent::PermissionRequested(
            HarnessPermissionRequest {
                approval_id: "appr-sub-99".to_owned(),
                subagent_session_id: Some("sub-alpha".to_owned()),
                tool_call_id: "tc-99".to_owned(),
                tool_name: "write_file".to_owned(),
                options: vec![HarnessPermissionOption {
                    option_id: "allow_once".to_owned(),
                    option_id_raw_json: "\"allow_once\"".to_owned(),
                    label: Some("Allow Once".to_owned()),
                    kind: Some("allow_once".to_owned()),
                    raw_json: r#"{"optionId":"allow_once"}"#.to_owned(),
                }],
                responder: resp_tx,
                response_committed: receipt,
            },
        ))
        .await;

    let card = owner.wait_for_approval_card(false).await;
    assert_eq!(card.approval_id, "appr-sub-99");
    assert_eq!(card.subagent_session_id.as_deref(), Some("sub-alpha"));

    // 0ms 无等待立即裁决：
    owner
        .send(ClientFrame::Command {
            request_id: "decide-0ms".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: sid.clone(),
                approval_id: "appr-sub-99".to_owned(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("decide-0ms").await,
        CommandOutcome::Ok {
            response: CommandResponse::ApprovalDecide(ApprovalDecidedResult { applied: true, .. }),
        }
    ));

    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), decision)
            .await
            .expect("harness responder timeout")
            .expect("harness responder task"),
        Ok(HarnessPermissionDecision::Selected {
            option_id_raw_json: "\"allow_once\"".to_owned(),
        })
    );

    let done_card = owner.wait_for_approval_card(true).await;
    assert_eq!(done_card.status, ApprovalCardStatus::Approved);
    assert_eq!(done_card.subagent_session_id.as_deref(), Some("sub-alpha"));

    let audits = env
        .store
        .list_approval_audits(&sid)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].subagent_session_id.as_deref(), Some("sub-alpha"));
    assert_eq!(env.harness.start_calls.load(Ordering::SeqCst), 1);
    assert_eq!(env.harness.resume_calls.load(Ordering::SeqCst), 0);

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

mod m2_3_tests {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use auriga_protocol::{
        AccessScope, ApprovalDecideParams, ClientFrame, ClientKind, CommandOutcome, CommandPayload,
        CommandResponse, ContractErrorCategory, DeltaMergeMode, DeviceAssertion,
        ExternalNativeSessionSummary, ExternalPreviewItem, ExternalSessionPreviewParams,
        ExternalSessionPromptParams, ExternalSessionsListParams, HelloFrame,
        HostBackupCreateParams, HostBackupCreatedResult, PermissionDecisionInput, ServerFrame,
        SessionArchiveParams, SessionCreateParams, SessionDeleteHardParams, SessionListParams,
        SessionPromptParams, StreamResumeCursor, SubscriptionCloseReason, SubscriptionTarget,
        TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind, WatchState,
        WatchTopic,
    };
    use tokio::sync::{Notify, mpsc, oneshot};
    use tokio_util::sync::CancellationToken;

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::ops::{
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY, DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
        DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS, TwoTierIdempotencyService,
    };
    use crate::domain::session_hub::{DEFAULT_IDLE_RECLAIM_SECONDS, SessionResourcePolicy};
    use crate::domain::trust::{
        LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind, TrustGate,
    };
    use crate::ingress::{
        ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection,
    };
    use crate::ports::blob::{BlobLeasePort, InMemoryBlobLeasePort};
    use crate::ports::control_store::{
        ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
        ControlStoreError, HostBackupPort, InMemoryControlStore, PairedDeviceRecord, SessionRecord,
        StoreReadiness, WorkspaceRecord,
    };
    use crate::ports::harness::{
        BoxFuture, ExternalPreviewEntry, ExternalPreviewResult, ExternalSessionEntry,
        ExternalSessionPage, HarnessLaunchSpec, HarnessPermissionDecision, HarnessPermissionOption,
        HarnessPermissionRequest, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
        OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWatermark,
        SnapshotWriteSink,
    };

    use super::{AlwaysValidVerifier, recv_cmd_outcome};

    #[derive(Clone)]
    struct StoredDeltaEntry {
        stamp: TimelineEventStamp,
        delta: TimelineDelta,
    }

    type SyncGate = Arc<(Mutex<bool>, Condvar)>;

    #[derive(Default)]
    struct MemorySnapshotState {
        dirty: HashSet<String>,
        events: HashMap<String, Vec<StoredDeltaEntry>>,
        deleted_calls: Vec<String>,
        delete_started: Option<Arc<Notify>>,
        delete_gate: Option<SyncGate>,
    }

    #[derive(Default)]
    pub(super) struct M23MemorySnapshot {
        state: Mutex<MemorySnapshotState>,
    }

    impl M23MemorySnapshot {
        fn set_delete_barrier(&self, started: Arc<Notify>, gate: SyncGate) {
            if let Ok(mut g) = self.state.lock() {
                g.delete_started = Some(started);
                g.delete_gate = Some(gate);
            }
        }

        fn is_dirty(&self, sid: &str) -> bool {
            self.state.lock().is_ok_and(|g| g.dirty.contains(sid))
        }

        fn deleted_calls(&self) -> Vec<String> {
            self.state
                .lock()
                .map_or_else(|_| Vec::new(), |g| g.deleted_calls.clone())
        }
    }

    impl SnapshotRecoverySource for M23MemorySnapshot {
        fn recovery_state(&self, root_session_id: &str) -> SnapshotRecoveryState {
            let Ok(g) = self.state.lock() else {
                return SnapshotRecoveryState::unavailable();
            };
            let dirty = if g.dirty.contains(root_session_id) {
                SessionDirtyState::DirtyUnclosed
            } else {
                SessionDirtyState::Clean
            };
            let watermark = g.events.get(root_session_id).and_then(|list| {
                let last = list.last()?;
                let generation = last.stamp.generation();
                let max_seq = list
                    .iter()
                    .filter(|e| e.stamp.generation() == generation)
                    .map(|e| e.stamp.event_seq().get())
                    .max()
                    .unwrap_or(0);
                let next_turn = list
                    .iter()
                    .filter(|e| {
                        e.stamp.generation() == generation && e.delta.subagent_session_id.is_none()
                    })
                    .map(|e| e.delta.turn_index.saturating_add(1))
                    .max()
                    .unwrap_or(0);
                Some(SnapshotWatermark::continuous_with_next_turn(
                    generation, max_seq, next_turn,
                ))
            });
            SnapshotRecoveryState { watermark, dirty }
        }
    }

    impl SnapshotWriteSink for M23MemorySnapshot {
        fn mark_session_active(&self, root_session_id: &str) {
            if let Ok(mut g) = self.state.lock() {
                g.dirty.insert(root_session_id.to_owned());
            }
        }

        fn append_delta(
            &self,
            root_session_id: &str,
            stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            delta: TimelineDelta,
        ) {
            if let Ok(mut g) = self.state.lock() {
                g.events
                    .entry(root_session_id.to_owned())
                    .or_default()
                    .push(StoredDeltaEntry { stamp, delta });
            }
        }

        fn flush_session_clean(&self, root_session_id: &str) {
            if let Ok(mut g) = self.state.lock() {
                g.dirty.remove(root_session_id);
            }
        }

        fn flush_pending_keep_dirty(
            &self,
            _root_session_id: &str,
        ) -> Result<(), ContractErrorCategory> {
            Ok(())
        }

        fn delete_session_hard(&self, root_session_id: &str) -> Result<(), ContractErrorCategory> {
            let (started, gate) = {
                let mut g = self
                    .state
                    .lock()
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                g.deleted_calls.push(root_session_id.to_owned());
                g.dirty.remove(root_session_id);
                g.events.remove(root_session_id);
                (g.delete_started.take(), g.delete_gate.take())
            };
            if let Some(s) = started {
                s.notify_one();
            }
            if let Some(pair) = gate {
                let (lock, cvar) = &*pair;
                if let Ok(mut ready) = lock.lock() {
                    while !*ready {
                        ready = cvar
                            .wait(ready)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                }
            }
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum M23PromptBehavior {
        Immediate,
        FailPrompt,
        HoldUntilRelease,
        RequestPermission,
    }

    struct M23HarnessState {
        behavior: Mutex<M23PromptBehavior>,
        hold_gate: Arc<Notify>,
        start_calls: AtomicUsize,
        resume_calls: AtomicUsize,
        shutdown_calls: AtomicUsize,
        prompt_calls: AtomicUsize,
        native_seq: AtomicUsize,
        external_unsupported: AtomicBool,
        native_delete_unsupported: AtomicBool,
        external_pages: Mutex<HashMap<Option<String>, ExternalSessionPage>>,
        external_previews: Mutex<HashMap<String, Vec<ExternalPreviewEntry>>>,
        native_deleted: Mutex<Vec<String>>,
        pending_approval_rx: Mutex<Option<oneshot::Receiver<HarnessPermissionDecision>>>,
        pending_events_tx: Mutex<Vec<mpsc::Sender<HarnessStreamEvent>>>,
    }

    impl M23HarnessState {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                behavior: Mutex::new(M23PromptBehavior::Immediate),
                hold_gate: Arc::new(Notify::new()),
                start_calls: AtomicUsize::new(0),
                resume_calls: AtomicUsize::new(0),
                shutdown_calls: AtomicUsize::new(0),
                prompt_calls: AtomicUsize::new(0),
                native_seq: AtomicUsize::new(1),
                external_unsupported: AtomicBool::new(false),
                native_delete_unsupported: AtomicBool::new(false),
                external_pages: Mutex::new(HashMap::new()),
                external_previews: Mutex::new(HashMap::new()),
                native_deleted: Mutex::new(Vec::new()),
                pending_approval_rx: Mutex::new(None),
                pending_events_tx: Mutex::new(Vec::new()),
            })
        }

        fn set_behavior(&self, b: M23PromptBehavior) {
            if let Ok(mut g) = self.behavior.lock() {
                *g = b;
            }
        }
    }

    struct M23HarnessPort {
        state: Arc<M23HarnessState>,
    }

    impl M23HarnessPort {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: M23HarnessState::new(),
            })
        }
    }

    struct M23SessionHandle {
        state: Arc<M23HarnessState>,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
    }

    impl HarnessSessionHandle for M23SessionHandle {
        fn prompt(
            &self,
            text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.prompt_calls.fetch_add(1, Ordering::SeqCst);
            let behavior = self
                .state
                .behavior
                .lock()
                .map_or(M23PromptBehavior::Immediate, |g| *g);
            let tx = self.events_tx.clone();
            let state = Arc::clone(&self.state);
            let text_owned = text.to_owned();
            Box::pin(async move {
                match behavior {
                    M23PromptBehavior::FailPrompt => {
                        Err(ContractErrorCategory::InternalUnavailable)
                    }
                    M23PromptBehavior::Immediate => {
                        tokio::spawn(async move {
                            let _ = tx
                                .send(HarnessStreamEvent::Delta {
                                    background: false,
                                    display: None,
                                    item_key: format!("msg_{text_owned}"),
                                    subagent_session_id: None,
                                    kind: TimelineItemKind::AssistantMessage,
                                    is_complete: true,
                                    merge_mode: DeltaMergeMode::Append,
                                    text_delta: Some(format!("reply:{text_owned}")),
                                })
                                .await;
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "end_turn".to_owned(),
                                })
                                .await;
                        });
                        Ok(())
                    }
                    M23PromptBehavior::HoldUntilRelease => {
                        let gate = Arc::clone(&state.hold_gate);
                        tokio::spawn(async move {
                            gate.notified().await;
                            let _ = tx
                                .send(HarnessStreamEvent::Delta {
                                    background: false,
                                    display: None,
                                    item_key: "held".to_owned(),
                                    subagent_session_id: None,
                                    kind: TimelineItemKind::AssistantMessage,
                                    is_complete: true,
                                    merge_mode: DeltaMergeMode::Append,
                                    text_delta: Some(text_owned),
                                })
                                .await;
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "end_turn".to_owned(),
                                })
                                .await;
                        });
                        Ok(())
                    }
                    M23PromptBehavior::RequestPermission => {
                        let (resp_tx, resp_rx) = oneshot::channel();
                        let (committed_tx, committed_rx) = oneshot::channel();
                        let _ = committed_tx.send(true);
                        if let Ok(mut g) = state.pending_approval_rx.lock() {
                            *g = Some(resp_rx);
                        }
                        tokio::spawn(async move {
                            let _ = tx
                                .send(HarnessStreamEvent::PermissionRequested(
                                    HarnessPermissionRequest {
                                        approval_id: "appr-m23-1".to_owned(),
                                        subagent_session_id: None,
                                        tool_call_id: "tc-m23-1".to_owned(),
                                        tool_name: "run_cmd".to_owned(),
                                        options: vec![HarnessPermissionOption {
                                            option_id: "allow".to_owned(),
                                            option_id_raw_json: "\"allow\"".to_owned(),
                                            label: Some("Allow".to_owned()),
                                            kind: Some("allow_once".to_owned()),
                                            raw_json: r#"{"optionId":"allow"}"#.to_owned(),
                                        }],
                                        responder: resp_tx,
                                        response_committed: committed_rx,
                                    },
                                ))
                                .await;
                        });
                        Ok(())
                    }
                }
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.shutdown_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(()) })
        }
    }

    impl HarnessPort for M23HarnessPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.state.start_calls.fetch_add(1, Ordering::SeqCst);
            let native_id = format!(
                "native-{}",
                self.state.native_seq.fetch_add(1, Ordering::SeqCst)
            );
            let (tx, rx) = mpsc::channel(64);
            if let Ok(mut g) = self.state.pending_events_tx.lock() {
                g.push(tx.clone());
            }
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_id),
                    handle: Arc::new(M23SessionHandle {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.state.resume_calls.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = mpsc::channel(64);
            if let Ok(mut g) = self.state.pending_events_tx.lock() {
                g.push(tx.clone());
            }
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::new(M23SessionHandle {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn list_external_sessions(
            &self,
            _spec: HarnessLaunchSpec,
            cursor: Option<String>,
        ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
            if self.state.external_unsupported.load(Ordering::SeqCst) {
                return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
            }
            let page = self
                .state
                .external_pages
                .lock()
                .ok()
                .and_then(|g| g.get(&cursor).cloned())
                .unwrap_or_else(|| ExternalSessionPage {
                    sessions: Vec::new(),
                    next_cursor: None,
                });
            Box::pin(async move { Ok(page) })
        }

        fn preview_external_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
            if self.state.external_unsupported.load(Ordering::SeqCst) {
                return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
            }
            let items = self
                .state
                .external_previews
                .lock()
                .ok()
                .and_then(|g| g.get(&native_session_id).cloned())
                .unwrap_or_default();
            Box::pin(async move {
                Ok(ExternalPreviewResult {
                    items,
                    truncated: false,
                })
            })
        }

        fn delete_native_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
            if self.state.native_delete_unsupported.load(Ordering::SeqCst) {
                return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
            }
            if let Ok(mut g) = self.state.native_deleted.lock() {
                g.push(native_session_id);
            }
            Box::pin(async { Ok(true) })
        }
    }

    struct M23MockBackupPort {
        calls: AtomicUsize,
    }

    impl M23MockBackupPort {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
            })
        }
    }

    impl HostBackupPort for M23MockBackupPort {
        fn create_consistent_backup(
            &self,
            output_path: &str,
        ) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(HostBackupCreatedResult {
                output_path: output_path.to_owned(),
                node_id: "node-m23".to_owned(),
                identity_fingerprint: "fp-m23".to_owned(),
                control_schema_version: 5,
                control_db_sha256: "abc123".to_owned(),
                byte_len: 1024,
            })
        }
    }

    struct M23Env {
        app: Arc<ControlPlaneApp>,
        registry: Arc<ConnectionRegistry>,
        store: Arc<InMemoryControlStore>,
        snapshot: Arc<M23MemorySnapshot>,
        harness_state: Arc<M23HarnessState>,
        backup_port: Arc<M23MockBackupPort>,
        shutdown: CancellationToken,
    }

    fn build_m23_env(policy: SessionResourcePolicy, idle_override: Option<Duration>) -> M23Env {
        let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
        let trust = Arc::new(TrustGate::new(
            0xBEEF,
            owner_id,
            Box::new(AlwaysValidVerifier),
        ));
        let store = Arc::new(InMemoryControlStore::new());
        let snapshot = Arc::new(M23MemorySnapshot::default());
        let harness = M23HarnessPort::new();
        let harness_state = Arc::clone(&harness.state);
        let blob_lease = Arc::new(InMemoryBlobLeasePort::new());
        let backup_port = M23MockBackupPort::new();
        let idempotency = Arc::new(TwoTierIdempotencyService::with_limits(
            Arc::clone(&store) as Arc<dyn ControlStore>,
            DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
            DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
            DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
        ));
        let mut cfg = AppConfig::new("node-m23");
        cfg.policy = policy;
        cfg.idle_reclaim_override = idle_override;
        cfg.host_backup_port = Arc::clone(&backup_port) as Arc<dyn HostBackupPort>;
        let app = Arc::new(ControlPlaneApp::with_services(
            cfg,
            trust,
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::clone(&snapshot) as Arc<dyn SnapshotRecoverySource>,
            Arc::clone(&snapshot) as Arc<dyn SnapshotWriteSink>,
            harness as Arc<dyn HarnessPort>,
            blob_lease as Arc<dyn BlobLeasePort>,
            idempotency,
        ));
        M23Env {
            app,
            registry: ConnectionRegistry::new(),
            store,
            snapshot,
            harness_state,
            backup_port,
            shutdown: CancellationToken::new(),
        }
    }

    async fn open_owner(env: &M23Env) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        let (tx, mut rx) = open_in_process_channel(
            Arc::clone(&env.app),
            Arc::clone(&env.registry),
            env.shutdown.child_token(),
        );
        let _ = tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            rx.recv().await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::LocalOwner
        ));
        (tx, rx)
    }

    async fn open_admin(env: &M23Env) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        let (in_tx, in_rx) = mpsc::channel(64);
        let (out_tx, mut out_rx) = mpsc::channel(64);
        let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
        tokio::spawn(serve_connection(
            Arc::clone(&env.app),
            Arc::clone(&env.registry),
            IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(owner_id)),
            in_rx,
            out_tx,
            env.shutdown.child_token(),
        ));
        let _ = in_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalAdminCli),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            out_rx.recv().await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::LocalAdmin
        ));
        (in_tx, out_rx)
    }

    async fn open_remote(
        env: &M23Env,
        device_id: &str,
        kind: PairedDeviceKind,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        let local = env
            .app
            .trust()
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let admin = local.admin_token().unwrap_or_else(|| unreachable!());
        env.app
            .trust()
            .approve_pairing(
                admin,
                PairedDevice {
                    device_id: device_id.to_owned(),
                    kind,
                    public_key: vec![7, 8, 9],
                },
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let hello_kind = match kind {
            PairedDeviceKind::Client => ClientKind::RemoteSessionClient,
            PairedDeviceKind::Notifier { .. } => ClientKind::RemoteNotifierRelay,
        };
        let grant = env
            .app
            .trust()
            .admit_remote(
                &HelloFrame::current(hello_kind),
                &DeviceAssertion {
                    device_id: device_id.to_owned(),
                    compact_jws: "jws".to_owned(),
                },
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let (in_tx, in_rx) = mpsc::channel(64);
        let (out_tx, mut out_rx) = mpsc::channel(64);
        tokio::spawn(serve_connection(
            Arc::clone(&env.app),
            Arc::clone(&env.registry),
            IngressPeerAuth::PreAuthorized(grant),
            in_rx,
            out_tx,
            env.shutdown.child_token(),
        ));
        let _ = in_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(hello_kind),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            out_rx.recv().await,
            Some(ServerFrame::Welcome { .. })
        ));
        (in_tx, out_rx)
    }

    struct M23Client {
        tx: mpsc::Sender<ClientFrame>,
        rx: mpsc::Receiver<ServerFrame>,
        buffered: VecDeque<ServerFrame>,
    }

    impl M23Client {
        fn new(pair: (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>)) -> Self {
            Self {
                tx: pair.0,
                rx: pair.1,
                buffered: VecDeque::new(),
            }
        }

        async fn send(&self, frame: ClientFrame) {
            let _ = self.tx.send(frame).await;
        }

        async fn recv_cmd_outcome(&mut self, req_id: &str) -> CommandOutcome {
            if let Some(pos) = self.buffered.iter().position(
                |f| matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id == req_id),
            ) {
                let Some(ServerFrame::CommandResult { outcome, .. }) = self.buffered.remove(pos)
                else {
                    unreachable!();
                };
                return outcome;
            }
            while let Ok(Some(frame)) =
                tokio::time::timeout(Duration::from_secs(2), self.rx.recv()).await
            {
                if let ServerFrame::CommandResult {
                    request_id,
                    outcome,
                } = frame
                {
                    if request_id == req_id {
                        return outcome;
                    }
                    self.buffered.push_back(ServerFrame::CommandResult {
                        request_id,
                        outcome,
                    });
                } else {
                    self.buffered.push_back(frame);
                }
            }
            panic!("timeout waiting for CommandResult for {req_id}");
        }

        async fn next_non_command_frame(&mut self, timeout: Duration) -> Option<ServerFrame> {
            if let Some(pos) = self
                .buffered
                .iter()
                .position(|f| !matches!(f, ServerFrame::CommandResult { .. }))
            {
                return self.buffered.remove(pos);
            }
            let deadline = tokio::time::Instant::now() + timeout;
            while tokio::time::Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
                match tokio::time::timeout(rem, self.rx.recv()).await {
                    Ok(Some(frame @ ServerFrame::CommandResult { .. })) => {
                        self.buffered.push_back(frame);
                    }
                    Ok(Some(other)) => return Some(other),
                    Ok(None) | Err(_) => return None,
                }
            }
            None
        }

        fn drain_buffered_non_commands(&mut self) -> Vec<ServerFrame> {
            let mut out = Vec::new();
            let mut keep = VecDeque::new();
            while let Some(f) = self.buffered.pop_front() {
                if matches!(f, ServerFrame::CommandResult { .. }) {
                    keep.push_back(f);
                } else {
                    out.push(f);
                }
            }
            self.buffered = keep;
            while let Ok(f) = self.rx.try_recv() {
                if matches!(f, ServerFrame::CommandResult { .. }) {
                    self.buffered.push_back(f);
                } else {
                    out.push(f);
                }
            }
            out
        }

        async fn query_active_sessions(&mut self, req_id: &str) -> u32 {
            self.send(ClientFrame::Command {
                request_id: req_id.to_owned(),
                command: CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams::default()),
            })
            .await;
            match self.recv_cmd_outcome(req_id).await {
                CommandOutcome::Ok {
                    response: CommandResponse::HostStatus(st),
                } => st.active_sessions,
                other => panic!("expected HostStatus Ok, got {other:?}"),
            }
        }

        async fn create_session(
            &mut self,
            req_id: &str,
            ws_path: &str,
        ) -> (String, TimelineGeneration) {
            self.send(ClientFrame::Command {
                request_id: req_id.to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: ws_path.to_owned(),
                    harness_id: "mock".to_owned(),
                    title: Some(format!("title-{req_id}")),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
            match self.recv_cmd_outcome(req_id).await {
                CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(res),
                } => (res.session_id, res.generation),
                other => panic!("expected SessionCreate Ok, got {other:?}"),
            }
        }
    }

    async fn query_active_sessions(
        tx: &mpsc::Sender<ClientFrame>,
        rx: &mut mpsc::Receiver<ServerFrame>,
        req_id: &str,
    ) -> u32 {
        let _ = tx
            .send(ClientFrame::Command {
                request_id: req_id.to_owned(),
                command: CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams::default()),
            })
            .await;
        match recv_cmd_outcome(rx, req_id).await {
            CommandOutcome::Ok {
                response: CommandResponse::HostStatus(st),
            } => st.active_sessions,
            other => panic!("expected HostStatus Ok, got {other:?}"),
        }
    }

    async fn query_pending_approvals_count(env: &M23Env, session_id: &str) -> u32 {
        let grant = env
            .app
            .trust()
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        match env
            .app
            .read_watch_snapshot(&grant, WatchTopic::SessionsSummary)
            .await
            .unwrap_or_else(|e| panic!("{e:?}"))
        {
            WatchState::SessionsSummary(list) => list
                .into_iter()
                .find(|s| s.session_id == session_id)
                .map_or(0, |s| s.pending_approvals),
            other => panic!("unexpected watch state: {other:?}"),
        }
    }

    async fn create_m23_session(
        tx: &mpsc::Sender<ClientFrame>,
        rx: &mut mpsc::Receiver<ServerFrame>,
        req_id: &str,
        ws_path: &str,
    ) -> (String, TimelineGeneration) {
        let _ = tx
            .send(ClientFrame::Command {
                request_id: req_id.to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: ws_path.to_owned(),
                    harness_id: "mock".to_owned(),
                    title: Some(format!("title-{req_id}")),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        match recv_cmd_outcome(rx, req_id).await {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => (res.session_id, res.generation),
            other => panic!("expected SessionCreate Ok, got {other:?}"),
        }
    }

    #[test]
    fn cstr_007_in_memory_v4_session_ops_identity_and_backup_contract() {
        let store = InMemoryControlStore::new();
        assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 9 }));

        store
            .register_workspace(WorkspaceRecord {
                workspace_id: "ws-v4".to_owned(),
                canonical_path: "D:/work/v4".to_owned(),
                display_name: "v4".to_owned(),
                created_at_ms: 100,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        let s1 = store
            .create_session(SessionRecord {
                session_id: "sess-1".to_owned(),
                workspace_id: "ws-v4".to_owned(),
                harness_id: "mock".to_owned(),
                native_session_id: Some("nat-1".to_owned()),
                title: Some("First".to_owned()),
                archived: false,
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
                created_at_ms: 100,
                updated_at_ms: 100,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!s1.archived);

        let dup_err = store.create_session(SessionRecord {
            session_id: "sess-dup".to_owned(),
            workspace_id: "ws-v4".to_owned(),
            harness_id: "mock".to_owned(),
            native_session_id: Some("nat-1".to_owned()),
            title: None,
            archived: false,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            created_at_ms: 101,
            updated_at_ms: 101,
        });
        assert!(matches!(dup_err, Err(ControlStoreError::AlreadyExists(_))));

        assert_eq!(
            store.find_session_by_native_id("ws-v4", "mock", "nat-1"),
            Ok(Some(s1))
        );
        assert_eq!(
            store.find_session_by_native_id("ws-v4", "mock", "missing"),
            Ok(None)
        );

        let archived = store
            .set_session_archived("sess-1", true, 200)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(archived.archived);
        assert!(matches!(
            store.set_session_archived("missing-sess-v4", true, 200),
            Err(ControlStoreError::NotFound(_))
        ));
        assert!(store.list_sessions(false).unwrap_or_default().is_empty());
        assert_eq!(store.list_sessions(true).unwrap_or_default().len(), 1);

        store
            .record_approval_audit(ApprovalAuditRecord {
                session_id: "sess-1".to_owned(),
                subagent_session_id: None,
                approval_id: "appr-keep".to_owned(),
                decision: ApprovalAuditDecision::Selected,
                selected_option_id: Some("allow".to_owned()),
                source_channel: ApprovalSourceChannel::LocalOwnerIpc,
                source_actor: "local:owner".to_owned(),
                decided_at_ms: 210,
            })
            .unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(store.delete_session_hard("sess-1"), Ok(true));
        assert_eq!(store.delete_session_hard("sess-1"), Ok(false));
        assert_eq!(store.get_session("sess-1"), Ok(None));
        assert_eq!(
            store
                .list_approval_audits("sess-1")
                .unwrap_or_default()
                .len(),
            1
        );

        let id1 = store
            .get_or_init_node_identity("node-alpha", "fp-alpha", 300)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id1.node_id, "node-alpha");
        let id1_repeat = store
            .get_or_init_node_identity("node-other", "fp-other", 305)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id1_repeat.node_id, "node-alpha");

        store
            .upsert_paired_device_record(PairedDeviceRecord {
                device_id: "dev-1".to_owned(),
                role: "client".to_owned(),
                public_key_b64: "cGs=".to_owned(),
                push_target_id: None,
                auth_generation: 1,
                revoked: false,
                updated_at_ms: 310,
                record_signature: Some("sig-1".to_owned()),
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            store.list_paired_device_records().unwrap_or_default().len(),
            1
        );

        let id2 = store
            .rotate_node_identity_and_clear_paired_devices("node-beta", "fp-beta", 400)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(id2.node_id, "node-beta");
        assert!(
            store
                .list_paired_device_records()
                .unwrap_or_default()
                .is_empty()
        );

        assert!(matches!(
            store.backup_online_to_path(Path::new("")),
            Err(ControlStoreError::InvalidInput(_))
        ));
        assert!(matches!(
            store.backup_online_to_path(Path::new("backup.sqlite")),
            Err(ControlStoreError::Unavailable(_))
        ));
    }

    #[tokio::test]
    async fn sess_014_default_idle_policy_disabled_and_active_protection() {
        let standard = SessionResourcePolicy::standard();
        assert_eq!(standard.idle_reclaim_seconds, DEFAULT_IDLE_RECLAIM_SECONDS);
        assert_eq!(DEFAULT_IDLE_RECLAIM_SECONDS, 1800);
        assert_eq!(
            standard.effective_idle_timeout(None),
            Some(Duration::from_mins(30))
        );
        let disabled = SessionResourcePolicy {
            idle_reclaim_seconds: 0,
            max_queued_inputs_per_session: 3,
        };
        assert_eq!(disabled.effective_idle_timeout(None), None);

        let env = build_m23_env(standard, Some(Duration::from_millis(60)));
        env.harness_state
            .set_behavior(M23PromptBehavior::HoldUntilRelease);
        let (tx, mut rx) = open_owner(&env).await;
        let (sid, _) = create_m23_session(&tx, &mut rx, "c-14", "D:/ws/s14").await;

        let _ = tx
            .send(ClientFrame::Command {
                request_id: "p1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "hold".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut rx, "p1").await,
            CommandOutcome::Ok { .. }
        ));
        let _ = tx
            .send(ClientFrame::Command {
                request_id: "p2".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "queued".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut rx, "p2").await,
            CommandOutcome::Ok { .. }
        ));

        tokio::time::sleep(Duration::from_millis(180)).await;
        assert_eq!(query_active_sessions(&tx, &mut rx, "hs-1").await, 1);
        assert_eq!(env.harness_state.shutdown_calls.load(Ordering::SeqCst), 0);

        // 放行第 1 轮，接着第 2 轮进入待决审批保护期：
        env.harness_state
            .set_behavior(M23PromptBehavior::RequestPermission);
        env.harness_state.hold_gate.notify_waiters();

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while query_pending_approvals_count(&env, &sid).await == 0
            && tokio::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(query_pending_approvals_count(&env, &sid).await, 1);
        tokio::time::sleep(Duration::from_millis(160)).await;
        assert_eq!(query_active_sessions(&tx, &mut rx, "hs-2").await, 1);
        assert_eq!(env.harness_state.shutdown_calls.load(Ordering::SeqCst), 0);

        let _ = tx
            .send(ClientFrame::Command {
                request_id: "dec-14".to_owned(),
                command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                    session_id: sid.clone(),
                    approval_id: "appr-m23-1".to_owned(),
                    decision: PermissionDecisionInput::Selected {
                        option_id: "allow".to_owned(),
                    },
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut rx, "dec-14").await,
            CommandOutcome::Ok { .. }
        ));
        if let Some(ev_tx) = env
            .harness_state
            .pending_events_tx
            .lock()
            .ok()
            .and_then(|g| g.last().cloned())
        {
            let _ = ev_tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: "end_turn".to_owned(),
                })
                .await;

            // 仅剩待决结构化提问（active_run_id / pending_approvals / queued_prompts 均已归零）同样阻止空闲卸载。
            let (el_tx, el_rx) = tokio::sync::oneshot::channel();
            let (el_commit_tx, el_commit_rx) = tokio::sync::oneshot::channel();
            tokio::spawn(async move {
                if el_rx.await.is_ok() {
                    let _ = el_commit_tx.send(true);
                }
            });
            let _ = ev_tx
                .send(HarnessStreamEvent::ElicitationRequested(
                    crate::ports::harness::HarnessElicitationRequest {
                        elicitation_id: "elicit-m23-14".to_owned(),
                        subagent_session_id: None,
                        questions: vec![auriga_protocol::ElicitationQuestionWire {
                            id: "q1".to_owned(),
                            short_stem: Some("确认".to_owned()),
                            prompt: "是否继续".to_owned(),
                            multi_select: false,
                            options: vec![auriga_protocol::ElicitationOptionWire {
                                id: "yes".to_owned(),
                                label: "是".to_owned(),
                                description: None,
                                recommended: true,
                            }],
                        }],
                        allow_custom_input: false,
                        url_auth: None,
                        responder: el_tx,
                        response_committed: el_commit_rx,
                    },
                ))
                .await;
        }

        let wait_elicit = tokio::time::Instant::now() + Duration::from_secs(2);
        while env.app.attention_tracker().current_snapshot().total_count == 0
            && tokio::time::Instant::now() < wait_elicit
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(env.app.attention_tracker().current_snapshot().total_count >= 1);
        tokio::time::sleep(Duration::from_millis(160)).await;
        assert_eq!(query_active_sessions(&tx, &mut rx, "hs-3").await, 1);
        assert_eq!(env.harness_state.shutdown_calls.load(Ordering::SeqCst), 0);

        let _ = tx
            .send(ClientFrame::Command {
                request_id: "elicit-dec-14".to_owned(),
                command: CommandPayload::ElicitationRespond(
                    auriga_protocol::ElicitationRespondParams {
                        session_id: sid.clone(),
                        elicitation_id: "elicit-m23-14".to_owned(),
                        decision: auriga_protocol::ElicitationDecisionInput::Submit {
                            answers: vec![auriga_protocol::ElicitationQuestionAnswerWire {
                                question_id: "q1".to_owned(),
                                selected_option_ids: vec!["yes".to_owned()],
                            }],
                            custom_note: None,
                        },
                    },
                ),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut rx, "elicit-dec-14").await,
            CommandOutcome::Ok { .. }
        ));

        let wait_reclaim = tokio::time::Instant::now() + Duration::from_secs(2);
        let mut active = 1;
        let mut probe_idx = 0_u32;
        while active > 0 && tokio::time::Instant::now() < wait_reclaim {
            tokio::time::sleep(Duration::from_millis(20)).await;
            probe_idx += 1;
            active = query_active_sessions(&tx, &mut rx, &format!("hs-poll-{probe_idx}")).await;
        }
        assert_eq!(active, 0);
        assert_eq!(env.harness_state.shutdown_calls.load(Ordering::SeqCst), 1);
        assert!(!env.snapshot.is_dirty(&sid));

        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_015_idle_reclaim_concurrent_toctou_and_actor_closed_retry_boundary() {
        let env = build_m23_env(
            SessionResourcePolicy::standard(),
            Some(Duration::from_millis(70)),
        );
        let mut client = M23Client::new(open_owner(&env).await);
        let (sid1, gen1) = client.create_session("c-15-a", "D:/ws/s15a").await;
        client
            .send(ClientFrame::Subscribe {
                subscription_id: "s15a".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid1.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        client
            .send(ClientFrame::Command {
                request_id: "p15-a1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid1.clone(),
                    text: "turn-zero".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome("p15-a1").await,
            CommandOutcome::Ok { .. }
        ));

        let mut last_seq_a = 0_u64;
        let wait_idle = tokio::time::Instant::now() + Duration::from_secs(2);
        let mut idx = 0_u32;
        loop {
            for frame in client.drain_buffered_non_commands() {
                if let ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } = frame
                    && subscription_id == "s15a"
                {
                    assert_eq!(frame.stamp.generation(), gen1);
                    last_seq_a = last_seq_a.max(frame.stamp.event_seq().get());
                }
            }
            idx += 1;
            if client.query_active_sessions(&format!("p15-hs-{idx}")).await == 0 {
                break;
            }
            assert!(
                tokio::time::Instant::now() < wait_idle,
                "idle reclaim timeout"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(last_seq_a > 0);
        assert_eq!(env.harness_state.start_calls.load(Ordering::SeqCst), 1);

        // 唤醒路径 1：先发第二轮 Prompt，再新 Subscribe(resume_cursor)。
        client
            .send(ClientFrame::Command {
                request_id: "p15-a2".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid1.clone(),
                    text: "turn-one".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome("p15-a2").await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(env.harness_state.start_calls.load(Ordering::SeqCst), 1);
        assert_eq!(env.harness_state.resume_calls.load(Ordering::SeqCst), 1);

        client
            .send(ClientFrame::Subscribe {
                subscription_id: "s15a-resume".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid1.clone(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: gen1,
                        last_event_seq: last_seq_a,
                    }),
                },
            })
            .await;
        let mut saw_turn_1 = false;
        let wait_delta = tokio::time::Instant::now() + Duration::from_secs(2);
        while !saw_turn_1 && tokio::time::Instant::now() < wait_delta {
            if let Some(frame) = client
                .next_non_command_frame(Duration::from_millis(50))
                .await
            {
                match frame {
                    ServerFrame::StreamReset {
                        subscription_id, ..
                    }
                    | ServerFrame::StreamLagged {
                        subscription_id, ..
                    } if subscription_id == "s15a-resume" => {
                        panic!("unexpected reset or lagged on clean resume");
                    }
                    ServerFrame::StreamDelta {
                        subscription_id,
                        frame,
                    } if subscription_id == "s15a-resume" => {
                        assert_eq!(frame.stamp.generation(), gen1);
                        if frame.delta.turn_index == 1 {
                            saw_turn_1 = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(
            saw_turn_1,
            "clean resumed session must continue at turn_index = 1"
        );

        // 唤醒路径 2：先 Subscribe(resume_cursor)，再 Prompt，同样保原代际与 turn_index = 1。
        let (sid2, gen2) = client.create_session("c-15-b", "D:/ws/s15b").await;
        client
            .send(ClientFrame::Subscribe {
                subscription_id: "s15b".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid2.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        client
            .send(ClientFrame::Command {
                request_id: "p15-b1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid2.clone(),
                    text: "b-turn-0".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome("p15-b1").await,
            CommandOutcome::Ok { .. }
        ));
        let mut last_seq_b = 0_u64;
        let wait_idle_b = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            for frame in client.drain_buffered_non_commands() {
                if let ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } = frame
                    && subscription_id == "s15b"
                {
                    last_seq_b = last_seq_b.max(frame.stamp.event_seq().get());
                }
            }
            idx += 1;
            if client
                .query_active_sessions(&format!("p15-hsb-{idx}"))
                .await
                == 0
            {
                break;
            }
            assert!(
                tokio::time::Instant::now() < wait_idle_b,
                "idle reclaim B timeout"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(last_seq_b > 0);
        client
            .send(ClientFrame::Subscribe {
                subscription_id: "s15b-resume".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid2.clone(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: gen2,
                        last_event_seq: last_seq_b,
                    }),
                },
            })
            .await;
        client
            .send(ClientFrame::Command {
                request_id: "p15-b2".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid2.clone(),
                    text: "b-turn-1".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome("p15-b2").await,
            CommandOutcome::Ok { .. }
        ));
        let mut saw_b_turn_1 = false;
        let wait_b = tokio::time::Instant::now() + Duration::from_secs(2);
        while !saw_b_turn_1 && tokio::time::Instant::now() < wait_b {
            if let Some(frame) = client
                .next_non_command_frame(Duration::from_millis(50))
                .await
            {
                match frame {
                    ServerFrame::StreamReset {
                        subscription_id, ..
                    }
                    | ServerFrame::StreamLagged {
                        subscription_id, ..
                    } if subscription_id == "s15b-resume" => {
                        panic!("unexpected reset or lagged on path 2 resume");
                    }
                    ServerFrame::StreamDelta {
                        subscription_id,
                        frame,
                    } if subscription_id == "s15b-resume" => {
                        assert_eq!(frame.stamp.generation(), gen2);
                        if frame.delta.turn_index == 1 {
                            saw_b_turn_1 = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_b_turn_1);

        // 业务错误不重试边界：HarnessSessionHandle::prompt 失败时只调用 1 次 prompt。
        let before_prompt_calls = env.harness_state.prompt_calls.load(Ordering::SeqCst);
        env.harness_state
            .set_behavior(M23PromptBehavior::FailPrompt);
        client
            .send(ClientFrame::Command {
                request_id: "p15-fail".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid1.clone(),
                    text: "should-not-retry".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            client.recv_cmd_outcome("p15-fail").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        assert_eq!(
            env.harness_state.prompt_calls.load(Ordering::SeqCst),
            before_prompt_calls + 1
        );

        // 验证 SessionCancel 与 ApprovalDecide 均刷新 last_activity 推迟空闲卸载，并通过 tokio::join! 在临界窗口并发压测。
        let fast_env = build_m23_env(
            SessionResourcePolicy::standard(),
            Some(Duration::from_millis(30)),
        );
        let mut fclient = M23Client::new(open_owner(&fast_env).await);
        let (fsid, _) = fclient.create_session("c-fast", "D:/ws/fast").await;

        // 每间隔 20ms 发送 SessionCancel，持续超过 30ms 空闲阈值仍应刷新活跃度而不被卸载。
        for k in 0..3_u32 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let cancel_req = format!("keepalive-cancel-{k}");
            fclient
                .send(ClientFrame::Command {
                    request_id: cancel_req.clone(),
                    command: CommandPayload::SessionCancel(auriga_protocol::SessionCancelParams {
                        session_id: fsid.clone(),
                    }),
                })
                .await;
            assert!(matches!(
                fclient.recv_cmd_outcome(&cancel_req).await,
                CommandOutcome::Ok { .. }
            ));
        }
        assert_eq!(fclient.query_active_sessions("q-keepalive-cancel").await, 1);

        // 也验证临界窗口双客户并发 tokio::join!（Prompt + ApprovalDecide/Cancel 交错）全数成功：
        let mut fclient2 = M23Client::new(open_owner(&fast_env).await);
        for i in 0..8_u32 {
            let delay_ms = if i % 2 == 0 { 28 } else { 31 };
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let req_p = format!("toctou-p-{i}");
            let req_c = format!("toctou-c-{i}");
            let fsid_p = fsid.clone();
            let fsid_c = fsid.clone();
            let send_p = async {
                fclient
                    .send(ClientFrame::Command {
                        request_id: req_p.clone(),
                        command: CommandPayload::SessionPrompt(SessionPromptParams {
                            session_id: fsid_p,
                            text: format!("msg-{i}"),
                            attachment_blob_ids: vec![],
                            effort: None,
                            turn_options: std::collections::BTreeMap::new(),
                        }),
                    })
                    .await;
                fclient.recv_cmd_outcome(&req_p).await
            };
            let send_c = async {
                fclient2
                    .send(ClientFrame::Command {
                        request_id: req_c.clone(),
                        command: CommandPayload::SessionCancel(
                            auriga_protocol::SessionCancelParams { session_id: fsid_c },
                        ),
                    })
                    .await;
                fclient2.recv_cmd_outcome(&req_c).await
            };
            let (out_p, out_c) = tokio::join!(send_p, send_c);
            assert!(matches!(out_p, CommandOutcome::Ok { .. }));
            assert!(matches!(out_c, CommandOutcome::Ok { .. }));
        }

        fast_env.shutdown.cancel();
        fast_env.app.shutdown_sessions().await;
        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_016_external_sessions_zero_side_effect_preview_and_rbac() {
        let env = build_m23_env(SessionResourcePolicy::standard(), None);
        {
            let mut pages = env
                .harness_state
                .external_pages
                .lock()
                .unwrap_or_else(|e| panic!("{e}"));
            pages.insert(
                None,
                ExternalSessionPage {
                    sessions: vec![ExternalSessionEntry {
                        native_session_id: "nat-p1".to_owned(),
                        workspace_path: "D:/ext/p16".to_owned(),
                        title: Some("Ext 1".to_owned()),
                        updated_at: Some("2026-12-03T00:00:00Z".to_owned()),
                    }],
                    next_cursor: Some("cur-2".to_owned()),
                },
            );
        }
        {
            let mut previews = env
                .harness_state
                .external_previews
                .lock()
                .unwrap_or_else(|e| panic!("{e}"));
            previews.insert(
                "nat-p1".to_owned(),
                vec![ExternalPreviewEntry {
                    kind: TimelineItemKind::UserPrompt,
                    text: "hello external".to_owned(),
                    is_complete: true,
                    subagent_session_id: None,
                }],
            );
        }

        let (admin_tx, mut admin_rx) = open_admin(&env).await;
        let (notif_tx, mut notif_rx) = open_remote(
            &env,
            "notif-16",
            PairedDeviceKind::Notifier {
                notifier_scope_id: 1,
            },
        )
        .await;
        let (owner_tx, mut owner_rx) = open_owner(&env).await;

        for (tx, rx, tag) in [
            (&admin_tx, &mut admin_rx, "admin"),
            (&notif_tx, &mut notif_rx, "notif"),
        ] {
            let r1 = format!("{tag}-list");
            let _ = tx
                .send(ClientFrame::Command {
                    request_id: r1.clone(),
                    command: CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                        workspace_path: "D:/ext/p16".to_owned(),
                        harness_id: "mock".to_owned(),
                        cursor: None,
                    }),
                })
                .await;
            assert!(matches!(
                recv_cmd_outcome(rx, &r1).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
            let r2 = format!("{tag}-prev");
            let _ = tx
                .send(ClientFrame::Command {
                    request_id: r2.clone(),
                    command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
                        workspace_path: "D:/ext/p16".to_owned(),
                        harness_id: "mock".to_owned(),
                        native_session_id: "nat-p1".to_owned(),
                    }),
                })
                .await;
            assert!(matches!(
                recv_cmd_outcome(rx, &r2).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "own-list-1".to_owned(),
                command: CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                    workspace_path: "D:/ext/p16".to_owned(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                }),
            })
            .await;
        match recv_cmd_outcome(&mut owner_rx, "own-list-1").await {
            CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionsList(res),
            } => {
                assert_eq!(res.sessions.len(), 1);
                assert_eq!(
                    res.sessions[0],
                    ExternalNativeSessionSummary {
                        native_session_id: "nat-p1".to_owned(),
                        workspace_path: "D:/ext/p16".to_owned(),
                        harness_id: "mock".to_owned(),
                        title: Some("Ext 1".to_owned()),
                        updated_at: Some("2026-12-03T00:00:00Z".to_owned()),
                        registered_session_id: None,
                    }
                );
                assert_eq!(res.next_cursor.as_deref(), Some("cur-2"));
            }
            other => panic!("unexpected list outcome: {other:?}"),
        }

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "own-prev-1".to_owned(),
                command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
                    workspace_path: "D:/ext/p16".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "nat-p1".to_owned(),
                }),
            })
            .await;
        match recv_cmd_outcome(&mut owner_rx, "own-prev-1").await {
            CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(res),
            } => {
                assert_eq!(res.items.len(), 1);
                assert_eq!(
                    res.items[0],
                    ExternalPreviewItem {
                        kind: TimelineItemKind::UserPrompt,
                        text: "hello external".to_owned(),
                        is_complete: true,
                        subagent_session_id: None,
                    }
                );
            }
            other => panic!("unexpected preview outcome: {other:?}"),
        }

        assert!(env.store.list_workspaces().unwrap_or_default().is_empty());
        assert!(env.store.list_sessions(true).unwrap_or_default().is_empty());
        assert_eq!(
            query_active_sessions(&owner_tx, &mut owner_rx, "hs-zero").await,
            0
        );

        env.harness_state
            .external_unsupported
            .store(true, Ordering::SeqCst);
        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "own-unsup".to_owned(),
                command: CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                    workspace_path: "D:/ext/p16".to_owned(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut owner_rx, "own-unsup").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));

        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_017_external_prompt_auto_register_rollback_and_canonical_dedup() {
        let env = build_m23_env(SessionResourcePolicy::standard(), None);
        let (admin_tx, mut admin_rx) = open_admin(&env).await;
        let (notif_tx, mut notif_rx) = open_remote(
            &env,
            "notif-17",
            PairedDeviceKind::Notifier {
                notifier_scope_id: 1,
            },
        )
        .await;
        let (owner_tx, mut owner_rx) = open_owner(&env).await;

        for (tx, rx, tag) in [
            (&admin_tx, &mut admin_rx, "admin"),
            (&notif_tx, &mut notif_rx, "notif"),
        ] {
            let r = format!("{tag}-ext-p");
            let _ = tx
                .send(ClientFrame::Command {
                    request_id: r.clone(),
                    command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                        workspace_path: "D:/ext/p17".to_owned(),
                        harness_id: "mock".to_owned(),
                        native_session_id: "nat-ext-1".to_owned(),
                        title: None,
                        text: None,
                        attachment_blob_ids: vec![],
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                })
                .await;
            assert!(matches!(
                recv_cmd_outcome(rx, &r).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        for (req, text, blobs) in [
            ("empty-str", Some(String::new()), vec![]),
            ("blank-str", Some("   ".to_owned()), vec![]),
            ("none-with-blob", None, vec!["blob-1".to_owned()]),
        ] {
            let _ = owner_tx
                .send(ClientFrame::Command {
                    request_id: req.to_owned(),
                    command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                        workspace_path: "D:/ext/p17".to_owned(),
                        harness_id: "mock".to_owned(),
                        native_session_id: "nat-ext-1".to_owned(),
                        title: None,
                        text,
                        attachment_blob_ids: blobs,
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                })
                .await;
            assert!(matches!(
                recv_cmd_outcome(&mut owner_rx, req).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }
        assert!(env.store.list_sessions(true).unwrap_or_default().is_empty());

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "resume-only".to_owned(),
                command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                    workspace_path: "D:/ext/p17".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "nat-ext-1".to_owned(),
                    title: Some("Resumed Ext".to_owned()),
                    text: None,
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        match recv_cmd_outcome(&mut owner_rx, "resume-only").await {
            CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPrompt(res),
            } => {
                assert!(res.newly_registered);
                assert_eq!(res.run_id, None);
            }
            other => panic!("unexpected resume-only result: {other:?}"),
        }
        assert_eq!(env.harness_state.resume_calls.load(Ordering::SeqCst), 1);

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "bad-blob".to_owned(),
                command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                    workspace_path: "D:/ext/p17-b".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "nat-ext-2".to_owned(),
                    title: None,
                    text: Some("fail blob".to_owned()),
                    attachment_blob_ids: vec!["missing-blob".to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut owner_rx, "bad-blob").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert!(
            env.store
                .list_sessions(true)
                .unwrap_or_default()
                .iter()
                .all(|s| s.native_session_id.as_deref() != Some("nat-ext-2"))
        );

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "first-prompt".to_owned(),
                command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                    workspace_path: "D:/ext/p17-b".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "nat-ext-2".to_owned(),
                    title: None,
                    text: Some("hello 1".to_owned()),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let first_sid = match recv_cmd_outcome(&mut owner_rx, "first-prompt").await {
            CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPrompt(res),
            } => {
                assert!(res.newly_registered);
                assert!(res.run_id.is_some());
                res.session_id
            }
            other => panic!("unexpected first prompt outcome: {other:?}"),
        };

        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "second-prompt".to_owned(),
                command: CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                    workspace_path: r"D:\ext\p17-b\".to_owned(),
                    harness_id: "mock".to_owned(),
                    native_session_id: "nat-ext-2".to_owned(),
                    title: None,
                    text: Some("hello 2".to_owned()),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        match recv_cmd_outcome(&mut owner_rx, "second-prompt").await {
            CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPrompt(res),
            } => {
                assert!(!res.newly_registered);
                assert_eq!(res.session_id, first_sid);
                assert!(res.run_id.is_some());
            }
            other => panic!("unexpected second prompt outcome: {other:?}"),
        }

        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_018_archive_hard_delete_stream_isolation_reentry_guard_and_backup_rbac() {
        let env = build_m23_env(SessionResourcePolicy::standard(), None);
        let (admin_tx, mut admin_rx) = open_admin(&env).await;
        let (remote_client_tx, mut remote_client_rx) =
            open_remote(&env, "rem-cli-18", PairedDeviceKind::Client).await;
        let (notif_tx, mut notif_rx) = open_remote(
            &env,
            "notif-18",
            PairedDeviceKind::Notifier {
                notifier_scope_id: 1,
            },
        )
        .await;
        let mut owner = M23Client::new(open_owner(&env).await);

        let (sid_a, _) = owner.create_session("c-a", "D:/ws/18a").await;
        let (sid_b, _) = owner.create_session("c-b", "D:/ws/18b").await;

        for (tx, rx, tag) in [
            (&admin_tx, &mut admin_rx, "admin"),
            (&notif_tx, &mut notif_rx, "notif"),
        ] {
            for (suffix, cmd) in [
                (
                    "slist",
                    CommandPayload::SessionList(SessionListParams {
                        include_archived: false,
                    }),
                ),
                (
                    "sarch",
                    CommandPayload::SessionArchive(SessionArchiveParams {
                        session_id: sid_a.clone(),
                        archived: true,
                        cleanup_worktree: false,
                    }),
                ),
                (
                    "sdel",
                    CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                        session_id: sid_a.clone(),
                        cleanup_worktree: false,
                    }),
                ),
            ] {
                let r = format!("{tag}-{suffix}");
                let _ = tx
                    .send(ClientFrame::Command {
                        request_id: r.clone(),
                        command: cmd,
                    })
                    .await;
                assert!(matches!(
                    recv_cmd_outcome(rx, &r).await,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
        }

        for (tx, rx, tag) in [
            (&remote_client_tx, &mut remote_client_rx, "rem-cli"),
            (&notif_tx, &mut notif_rx, "notif"),
        ] {
            let r = format!("{tag}-bak");
            let _ = tx
                .send(ClientFrame::Command {
                    request_id: r.clone(),
                    command: CommandPayload::HostBackupCreate(HostBackupCreateParams {
                        output_path: "out.bak".to_owned(),
                    }),
                })
                .await;
            assert!(matches!(
                recv_cmd_outcome(rx, &r).await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        let own_bak_path = std::env::temp_dir()
            .join("own-bak.bak")
            .to_string_lossy()
            .into_owned();
        let adm_bak_path = std::env::temp_dir()
            .join("adm-bak.bak")
            .to_string_lossy()
            .into_owned();

        owner
            .send(ClientFrame::Command {
                request_id: "own-bak".to_owned(),
                command: CommandPayload::HostBackupCreate(HostBackupCreateParams {
                    output_path: own_bak_path,
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("own-bak").await,
            CommandOutcome::Ok {
                response: CommandResponse::HostBackupCreate(_),
            }
        ));
        let _ = admin_tx
            .send(ClientFrame::Command {
                request_id: "adm-bak".to_owned(),
                command: CommandPayload::HostBackupCreate(HostBackupCreateParams {
                    output_path: adm_bak_path,
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut admin_rx, "adm-bak").await,
            CommandOutcome::Ok {
                response: CommandResponse::HostBackupCreate(_),
            }
        ));
        assert_eq!(env.backup_port.calls.load(Ordering::SeqCst), 2);

        owner
            .send(ClientFrame::Command {
                request_id: "arch-a".to_owned(),
                command: CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: sid_a.clone(),
                    archived: true,
                    cleanup_worktree: false,
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("arch-a").await,
            CommandOutcome::Ok { .. }
        ));
        owner
            .send(ClientFrame::Command {
                request_id: "list-false".to_owned(),
                command: CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            })
            .await;
        if let CommandOutcome::Ok {
            response: CommandResponse::SessionList(res),
        } = owner.recv_cmd_outcome("list-false").await
        {
            assert_eq!(res.sessions.len(), 1);
            assert_eq!(res.sessions[0].session_id, sid_b);
        } else {
            panic!("expected SessionList Ok");
        }

        owner
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-a".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid_a.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        owner
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-b".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid_b.clone(),
                    resume_cursor: None,
                },
            })
            .await;

        owner
            .send(ClientFrame::Command {
                request_id: "p-a-1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_a.clone(),
                    text: "make-native".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("p-a-1").await,
            CommandOutcome::Ok { .. }
        ));
        tokio::time::sleep(Duration::from_millis(30)).await;

        let del_started = Arc::new(Notify::new());
        let del_gate = Arc::new((Mutex::new(false), Condvar::new()));
        env.snapshot
            .set_delete_barrier(Arc::clone(&del_started), Arc::clone(&del_gate));
        env.harness_state
            .native_delete_unsupported
            .store(true, Ordering::SeqCst);

        owner
            .send(ClientFrame::Command {
                request_id: "del-a".to_owned(),
                command: CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sid_a.clone(),
                    cleanup_worktree: false,
                }),
            })
            .await;

        del_started.notified().await;
        owner
            .send(ClientFrame::Command {
                request_id: "reenter-a".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_a.clone(),
                    text: "ghost".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("reenter-a").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        {
            let (lock, cvar) = &*del_gate;
            if let Ok(mut ready) = lock.lock() {
                *ready = true;
                cvar.notify_all();
            }
        }

        match owner.recv_cmd_outcome("del-a").await {
            CommandOutcome::Ok {
                response: CommandResponse::SessionDeleteHard(res),
            } => {
                assert!(res.deleted);
                assert!(res.native_delete_attempted);
                assert!(!res.native_delete_succeeded);
            }
            other => panic!("unexpected SessionDeleteHard outcome: {other:?}"),
        }

        let mut saw_sub_a_deleted = false;
        owner
            .send(ClientFrame::Command {
                request_id: "p-b-after".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_b.clone(),
                    text: "still-alive".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("p-b-after").await,
            CommandOutcome::Ok { .. }
        ));
        let mut saw_sub_b_delta = false;
        let wait_both = tokio::time::Instant::now() + Duration::from_secs(2);
        while (!saw_sub_a_deleted || !saw_sub_b_delta) && tokio::time::Instant::now() < wait_both {
            if let Some(frame) = owner
                .next_non_command_frame(Duration::from_millis(50))
                .await
            {
                match frame {
                    ServerFrame::SubscriptionClosed {
                        subscription_id,
                        reason: SubscriptionCloseReason::SessionDeleted,
                    } if subscription_id == "sub-a" => {
                        saw_sub_a_deleted = true;
                    }
                    ServerFrame::SubscriptionClosed {
                        subscription_id, ..
                    } if subscription_id == "sub-b" => {
                        panic!("session B subscription must NOT be closed when deleting session A");
                    }
                    ServerFrame::StreamDelta {
                        subscription_id, ..
                    } if subscription_id == "sub-b" => {
                        saw_sub_b_delta = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_sub_a_deleted);
        assert!(saw_sub_b_delta);
        assert_eq!(env.snapshot.deleted_calls(), vec![sid_a.clone()]);

        owner
            .send(ClientFrame::Command {
                request_id: "del-a-2".to_owned(),
                command: CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sid_a.clone(),
                    cleanup_worktree: false,
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("del-a-2").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        owner
            .send(ClientFrame::Command {
                request_id: "del-a".to_owned(),
                command: CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sid_a,
                    cleanup_worktree: false,
                }),
            })
            .await;
        assert!(matches!(
            owner.recv_cmd_outcome("del-a").await,
            CommandOutcome::Ok {
                response: CommandResponse::SessionDeleteHard(_),
            }
        ));

        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn host_backup_create_rejects_relative_tilde_and_control_chars_and_accepts_physical_absolute_path()
     {
        let env = build_m23_env(SessionResourcePolicy::standard(), None);
        let grant = env
            .app
            .trust()
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| panic!("admit_local failed: {e:?}"));
        let admin = grant
            .admin_token()
            .unwrap_or_else(|| panic!("missing admin token"));

        let base_dir = std::env::temp_dir().join("auriga-cp-backup-guard");
        let base_str = base_dir.to_string_lossy().into_owned();
        let abs_valid = base_dir.join("valid-node.auribak");
        let abs_valid_str = abs_valid.to_string_lossy().into_owned();

        let invalid_inputs = [
            String::new(),
            "   ".to_owned(),
            "./a.auribak".to_owned(),
            "../a.auribak".to_owned(),
            "out.bak".to_owned(),
            "backups/out.auribak".to_owned(),
            "C:foo.auribak".to_owned(),
            "~".to_owned(),
            "~/a.auribak".to_owned(),
            "~\\a.auribak".to_owned(),
            "  ~/a.auribak  ".to_owned(),
            "~root/a.auribak".to_owned(),
            format!("{base_str}/"),
            format!("{base_str}\\"),
            format!("{abs_valid_str}\0.bak"),
            format!("{abs_valid_str}\r.bak"),
            format!("{abs_valid_str}\n.bak"),
            format!("{abs_valid_str}\t.bak"),
            format!("{abs_valid_str}\n"),
        ];

        for candidate in &invalid_inputs {
            let err = env
                .app
                .host_backup_create(
                    admin,
                    HostBackupCreateParams {
                        output_path: candidate.clone(),
                    },
                )
                .await
                .expect_err("非法备份路径必须被拒绝");
            assert_eq!(
                err,
                ContractErrorCategory::InvalidRequest,
                "candidate={candidate:?}"
            );
        }

        // 同时验证经协议通道 `serve_connection` 调用亦严格返回 InvalidRequest 且零穿透至端口。
        let (owner_tx, mut owner_rx) = open_owner(&env).await;
        let _ = owner_tx
            .send(ClientFrame::Command {
                request_id: "bad-tilde-rpc".to_owned(),
                command: CommandPayload::HostBackupCreate(HostBackupCreateParams {
                    output_path: "~/via-rpc.auribak".to_owned(),
                }),
            })
            .await;
        assert!(matches!(
            recv_cmd_outcome(&mut owner_rx, "bad-tilde-rpc").await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(env.backup_port.calls.load(Ordering::SeqCst), 0);

        let padded_valid = format!("  {abs_valid_str}  ");
        let ok_res = env
            .app
            .host_backup_create(
                admin,
                HostBackupCreateParams {
                    output_path: padded_valid,
                },
            )
            .await
            .expect("合法物理绝对路径必须放行");
        assert_eq!(ok_res.output_path, abs_valid_str);
        assert_eq!(env.backup_port.calls.load(Ordering::SeqCst), 1);

        env.shutdown.cancel();
        env.app.shutdown_sessions().await;
    }
}

#[tokio::test]
async fn sess_026_rename_watch_broadcast_and_persistent_idempotency_across_restart() {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::default(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );

    let (owner_tx, owner_rx) = connect_local_owner(&env).await;
    let mut owner = TestClient::new(owner_tx, owner_rx);

    let obs_grant = pair_and_admit_remote(&env, "dev-obs-b01", PairedDeviceKind::Client);
    let (obs_tx, obs_rx) =
        connect_remote_with_grant(&env, obs_grant, ClientKind::RemoteSessionClient).await;
    let mut observer = TestClient::new(obs_tx, obs_rx);

    // 观察端订阅 WatchTopic::SessionsSummary。
    observer
        .send(ClientFrame::Subscribe {
            subscription_id: "watch-b01-ss".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await;
    let initial_rev = match tokio::time::timeout(Duration::from_secs(2), observer.rx.recv()).await {
        Ok(Some(ServerFrame::WatchUpdate {
            subscription_id,
            revision,
            state: WatchState::SessionsSummary(items),
        })) => {
            assert_eq!(subscription_id, "watch-b01-ss");
            assert!(items.is_empty());
            revision
        }
        other => panic!("expected initial SessionsSummary WatchUpdate, got {other:?}"),
    };

    // 创建活跃会话与冷会话（冷会话随后卸载出内存）。
    let hot_sid = create_session_via_client(&owner.tx, &mut owner.rx, "D:/ws/b01-h").await;
    let cold_sid = create_session_via_client(&owner.tx, &mut owner.rx, "D:/ws/b01-c").await;
    env.app.unload_session(&cold_sid).await;
    let (rev_after_create, _) = observer
        .wait_for_session_summary(&cold_sid, initial_rev + 1, |_| true)
        .await;

    // 1. 对冷态会话重命名并验证跨连接实时广播递增。
    let req_id_cold = "req-rename-b01";
    let rename_cmd = CommandPayload::SessionRename(SessionRenameParams {
        session_id: cold_sid.clone(),
        title: Some("项目进度_A".to_owned()),
    });
    owner
        .send(ClientFrame::Command {
            request_id: req_id_cold.to_owned(),
            command: rename_cmd.clone(),
        })
        .await;
    let first_outcome = owner.recv_cmd_outcome(req_id_cold).await;
    match &first_outcome {
        CommandOutcome::Ok {
            response: CommandResponse::SessionRename(summary),
        } => {
            assert_eq!(summary.session_id, cold_sid);
        }
        other => panic!("expected rename cold Ok, got {other:?}"),
    }
    let writes_after_first = env.store.update_title_calls.load(Ordering::SeqCst);
    assert_eq!(writes_after_first, 1);

    let (rev_cold_named, summary_cold) = observer
        .wait_for_session_summary(&cold_sid, rev_after_create + 1, |s| {
            s.title.as_deref() == Some("项目进度_A")
        })
        .await;
    assert_eq!(summary_cold.title.as_deref(), Some("项目进度_A"));

    // 2. 对活跃会话重命名为自定义标题，再传 None 清空恢复。
    owner
        .send(ClientFrame::Command {
            request_id: "req-hot-name".to_owned(),
            command: CommandPayload::SessionRename(SessionRenameParams {
                session_id: hot_sid.clone(),
                title: Some("活跃会话新名".to_owned()),
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("req-hot-name").await,
        CommandOutcome::Ok {
            response: CommandResponse::SessionRename(ref s),
        } if s.session_id == hot_sid
    ));
    let (rev_hot_named, _) = observer
        .wait_for_session_summary(&hot_sid, rev_cold_named + 1, |s| {
            s.title.as_deref() == Some("活跃会话新名")
        })
        .await;

    owner
        .send(ClientFrame::Command {
            request_id: "req-hot-clear".to_owned(),
            command: CommandPayload::SessionRename(SessionRenameParams {
                session_id: hot_sid.clone(),
                title: None,
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("req-hot-clear").await,
        CommandOutcome::Ok {
            response: CommandResponse::SessionRename(ref s),
        } if s.session_id == hot_sid
    ));
    let (rev_hot_cleared, summary_hot_cleared) = observer
        .wait_for_session_summary(&hot_sid, rev_hot_named + 1, |s| s.title.is_none())
        .await;
    assert_eq!(summary_hot_cleared.title, None);

    // 3. 归档会话重命名成功但不向未归档订阅端推送冗余变更帧。
    owner
        .send(ClientFrame::Command {
            request_id: "req-arch-hot".to_owned(),
            command: CommandPayload::SessionArchive(SessionArchiveParams {
                session_id: hot_sid.clone(),
                archived: true,
                cleanup_worktree: false,
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("req-arch-hot").await,
        CommandOutcome::Ok { .. }
    ));
    // 确定性等待观察端收到归档剔除后的 SessionsSummary 快照，再测后续重命名无冗余帧。
    loop {
        match tokio::time::timeout(Duration::from_secs(2), observer.rx.recv()).await {
            Ok(Some(ServerFrame::WatchUpdate {
                revision,
                state: WatchState::SessionsSummary(items),
                ..
            })) if revision > rev_hot_cleared && !items.iter().any(|s| s.session_id == hot_sid) => {
                break;
            }
            Ok(Some(_)) => {}
            other => panic!("timeout waiting for archived removal WatchUpdate: {other:?}"),
        }
    }
    while observer.rx.try_recv().is_ok() {}
    observer.buffered.clear();

    owner
        .send(ClientFrame::Command {
            request_id: "req-arch-rename".to_owned(),
            command: CommandPayload::SessionRename(SessionRenameParams {
                session_id: hot_sid.clone(),
                title: Some("归档后新名".to_owned()),
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("req-arch-rename").await,
        CommandOutcome::Ok {
            response: CommandResponse::SessionRename(ref s),
        } if s.session_id == hot_sid
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(120), observer.rx.recv())
            .await
            .is_err(),
        "已归档会话重命名不应向默认未归档 SessionsSummary 订阅端推送多余帧"
    );
    let writes_before_replay = env.store.update_title_calls.load(Ordering::SeqCst);
    assert_eq!(writes_before_replay, 4);

    // 4. 同实例持久幂等重放：写库计数不递增且结果完全一致。
    owner
        .send(ClientFrame::Command {
            request_id: req_id_cold.to_owned(),
            command: rename_cmd.clone(),
        })
        .await;
    let same_inst_replay = owner.recv_cmd_outcome(req_id_cold).await;
    assert_eq!(same_inst_replay, first_outcome);
    assert_eq!(
        env.store.update_title_calls.load(Ordering::SeqCst),
        writes_before_replay
    );

    // 5. 销毁原 ControlPlaneApp，基于同一持久化 ControlStore 重建新实例（模拟重启）。
    let shared_store = Arc::clone(&env.store);
    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
    drop(owner);
    drop(observer);
    drop(env);

    let owner_id2 = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
    let trust2 = Arc::new(TrustGate::new(
        0xCAFF,
        owner_id2,
        Box::new(AlwaysValidVerifier),
    ));
    let idemp2 = Arc::new(TwoTierIdempotencyService::with_limits(
        Arc::clone(&shared_store) as Arc<dyn ControlStore>,
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
        DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
        DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
    ));
    let probe2 = InteractiveHarnessProbe::new(InteractiveScript::Immediate);
    let port2 = Arc::new(InteractiveHarnessPort::new(Arc::clone(&probe2)));
    let app2 = Arc::new(ControlPlaneApp::with_services(
        AppConfig::new("node-m2-test"),
        trust2,
        Arc::clone(&shared_store) as Arc<dyn ControlStore>,
        Arc::new(UnavailableRecovery),
        Arc::new(NoopSnapshotWriteSink),
        port2,
        Arc::new(InMemoryBlobLeasePort::new()),
        idemp2,
    ));
    let registry2 = ConnectionRegistry::new();
    let shutdown2 = CancellationToken::new();
    let (owner2_tx, mut owner2_rx) = open_in_process_channel(
        Arc::clone(&app2),
        Arc::clone(&registry2),
        shutdown2.child_token(),
    );
    let _ = owner2_tx
        .send(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await;
    assert!(matches!(
        owner2_rx.recv().await,
        Some(ServerFrame::Welcome { .. })
    ));
    let mut owner2 = TestClient::new(owner2_tx, owner2_rx);

    // 跨重启重放同一 (client_id, request_id, params) -> 返回原结果且不写库。
    owner2
        .send(ClientFrame::Command {
            request_id: req_id_cold.to_owned(),
            command: rename_cmd,
        })
        .await;
    let restart_replay = owner2.recv_cmd_outcome(req_id_cold).await;
    assert_eq!(restart_replay, first_outcome);
    assert_eq!(
        shared_store.update_title_calls.load(Ordering::SeqCst),
        writes_before_replay
    );

    // 同键异参（包括不同 title、None vs Some("  ")、不同 session_id）均返回 InvalidRequest 且不改标题。
    for conflict_cmd in [
        CommandPayload::SessionRename(SessionRenameParams {
            session_id: cold_sid.clone(),
            title: Some("冲突标题".to_owned()),
        }),
        CommandPayload::SessionRename(SessionRenameParams {
            session_id: hot_sid.clone(),
            title: Some("项目进度_A".to_owned()),
        }),
    ] {
        owner2
            .send(ClientFrame::Command {
                request_id: req_id_cold.to_owned(),
                command: conflict_cmd,
            })
            .await;
        assert!(matches!(
            owner2.recv_cmd_outcome(req_id_cold).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
    }
    // None 与 Some("  ") 原始载荷指纹不同，同 request_id 重放必须触发幂等冲突。
    owner2
        .send(ClientFrame::Command {
            request_id: "req-hot-clear".to_owned(),
            command: CommandPayload::SessionRename(SessionRenameParams {
                session_id: hot_sid.clone(),
                title: Some("  ".to_owned()),
            }),
        })
        .await;
    assert!(matches!(
        owner2.recv_cmd_outcome("req-hot-clear").await,
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            ..
        }
    ));

    assert_eq!(
        shared_store
            .get_session(&cold_sid)
            .unwrap_or_else(|e| unreachable!("{e:?}"))
            .and_then(|s| s.title),
        Some("项目进度_A".to_owned())
    );
    assert_eq!(probe2.start_calls.load(Ordering::SeqCst), 0);
    assert_eq!(probe2.resume_calls.load(Ordering::SeqCst), 0);

    shutdown2.cancel();
    app2.shutdown_sessions().await;
}

#[tokio::test]
async fn roext_006_idle_disconnect_after_terminal_does_not_issue_failure() {
    use crate::{
        domain::extensions::{Broadcast, Recipient},
        ports::extensions::{ExtensionStore, Policy},
    };
    use auriga_protocol::{ContractErrorCategory as Error, ExtensionKind as Kind};
    #[derive(Default)]
    struct Sink(std::sync::Mutex<Vec<Kind>>);
    impl ExtensionStore for Sink {
        fn load(&self, _: &str) -> Result<Policy, Error> {
            Ok(Policy {
                enabled: true,
                grants: vec![(Kind::TurnCompleted, 1), (Kind::TurnFailed, 1)],
                ..Policy::default()
            })
        }
        fn save(
            &self,
            _: &str,
            _: &Policy,
            _: crate::ports::control_store::PersistentIdempotencyEntry,
        ) -> Result<(u32, u32), Error> {
            unreachable!()
        }
        fn enqueue(&self, _: String, k: Kind, _: Vec<(String, i64)>) -> Result<(), Error> {
            self.0.lock().unwrap().push(k);
            Ok(())
        }
    }
    for reason in ["end_turn", "cancelled", "active"] {
        let env = build_manual_env();
        let sink = Arc::new(Sink::default());
        let bus = Arc::new(
            Broadcast::new(
                sink.clone(),
                vec![Recipient {
                    id: "test".into(),
                    version: "1".into(),
                    subscriptions: vec![Kind::TurnCompleted, Kind::TurnFailed],
                    offline: CancellationToken::new(),
                    received: Arc::default(),
                }],
            )
            .unwrap(),
        );
        let _online = bus.connect("test").unwrap();
        assert!(env.app.session_hub().attach_extensions(bus));
        let mut c_full = connect_manual_owner_with_cap(&env, 128).await;
        let sid = create_and_subscribe_manual(&mut c_full, "sub-full").await;

        c_full
            .send(ClientFrame::Command {
                request_id: "p-tree".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid,
                    text: "spawn-tree".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            c_full.recv_cmd_outcome("p-tree").await,
            CommandOutcome::Ok { .. }
        ));

        let ev_tx = env.harness.sender();

        if reason != "active" {
            ev_tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: reason.into(),
                })
                .await
                .unwrap();
        }
        ev_tx
            .send(HarnessStreamEvent::Failed {
                category: Error::InternalUnavailable,
                message: "closed".into(),
            })
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), ev_tx.closed())
            .await
            .unwrap();
        let expected = match reason {
            "active" => vec![Kind::TurnFailed],
            "end_turn" => vec![Kind::TurnCompleted],
            _ => vec![],
        };
        assert_eq!(*sink.0.lock().unwrap(), expected);
        env.shutdown.cancel();
    }
}
