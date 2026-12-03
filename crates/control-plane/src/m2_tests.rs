//! M2-1 & M2-2 控制面多端协同、主子会话树、零进程历史分页、严格权限审批与 Blob 租约单测。
//!
//! 覆盖：`CSTR-006`（内存存储）、`SESS-007`~`SESS-013`、`APPR-001`~`APPR-004`。
#![allow(clippy::too_many_lines)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_contract::{
    AccessScope, ApprovalCardPayload, ApprovalCardStatus, ApprovalDecideParams,
    ApprovalDecidedResult, BlobLeaseReleaseParams, ClientFrame, ClientKind, CommandOutcome,
    CommandPayload, CommandResponse, ContractErrorCategory, DeltaMergeMode, DeviceAssertion,
    DisconnectReason, EmptyCommandParams, HelloFrame, PermissionDecisionInput, ServerFrame,
    SessionCancelParams, SessionCreateParams, SessionHistoryPageParams, SessionHistoryPageResult,
    SessionPromptParams, SessionSubagentsListParams, SessionSubagentsListResult, SessionSummary,
    SubagentIndexEntry, SubagentStatus, SubscriptionTarget, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineHistoryItem, TimelineItemKind, TurnPageDirectionWire, WatchState,
    WatchTopic,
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
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
    ControlStoreError, InMemoryControlStore, PersistentIdempotencyEntry,
    PersistentIdempotencyLookup, SessionRecord, StoreReadiness, WorkspaceRecord,
};
use crate::ports::harness::{
    BoxFuture, HarnessConnectionHealth, HarnessLaunchSpec, HarnessPermissionDecision,
    HarnessPermissionOption, HarnessPermissionRequest, HarnessPort, HarnessSessionHandle,
    HarnessStreamEvent, OpenedHarnessSession,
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
    inner: InMemoryControlStore,
    fail_idempotency_check: AtomicBool,
    fail_idempotency_write_once: AtomicBool,
    fail_approval_audit: AtomicBool,
    fail_approval_finalization_once: AtomicBool,
    approval_finalized: Notify,
    persistent_record_calls: AtomicUsize,
}

impl FaultyControlStore {
    fn new() -> Self {
        Self {
            inner: InMemoryControlStore::new(),
            fail_idempotency_check: AtomicBool::new(false),
            fail_idempotency_write_once: AtomicBool::new(false),
            fail_approval_audit: AtomicBool::new(false),
            fail_approval_finalization_once: AtomicBool::new(false),
            approval_finalized: Notify::new(),
            persistent_record_calls: AtomicUsize::new(0),
        }
    }
}

impl ControlStore for FaultyControlStore {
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
        self.inner.get_workspace(workspace_id)
    }

    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        self.inner.list_workspaces()
    }

    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError> {
        self.inner.create_session(record)
    }

    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError> {
        self.inner.get_session(session_id)
    }

    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        self.inner.list_sessions(include_archived)
    }

    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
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

    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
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
}

#[derive(Clone)]
enum InteractiveScript {
    Immediate,
    BlockUntilSignal {
        release_queue: Arc<Mutex<VecDeque<Arc<Notify>>>>,
    },
    RequestPermission {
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
                                    subagent_session_id: None,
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
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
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
    let owner_id = OsUserId::new("owner-test").unwrap_or_else(|| unreachable!());
    let trust = Arc::new(TrustGate::new(
        0xCAFE,
        owner_id,
        Box::new(AlwaysValidVerifier),
    ));
    let store = Arc::new(FaultyControlStore::new());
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
                public_key: vec![1, 2, 3],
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
    assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 3 }));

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
        outcome_json: r#"{"status":"ok"}"#.to_owned(),
        created_at_ms: t0,
    };
    assert_eq!(
        store.record_persistent_idempotency(entry, 512, t0 - window),
        Ok(())
    );
    assert_eq!(
        store.check_persistent_idempotency("client-a", "req-1", "fp-a", t0 + 1000, window),
        Ok(PersistentIdempotencyLookup::Replay(
            r#"{"status":"ok"}"#.to_owned()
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
            outcome_json: "{}".to_owned(),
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
        Ok(PersistentIdempotencyLookup::Replay("{}".to_owned()))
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
async fn sess_008_device_revocation_repairing_and_lagged_sweep_send_goodbye() {
    let env = build_env(
        InteractiveScript::Immediate,
        SessionResourcePolicy::standard(),
        DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
    );
    let _listener = env
        .registry
        .spawn_invalidation_listener(Arc::clone(&env.app).trust_arc(), env.shutdown.child_token());
    let (_local_tx, mut local_rx) = connect_local_owner(&env).await;
    let (admin_tx, _admin_rx) = connect_local_admin(&env).await;
    let admin_tok = env
        .app
        .trust()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));

    let g1 = pair_and_admit_remote(&env, "dev-1", PairedDeviceKind::Client);
    let (d1_tx, mut d1_rx) =
        connect_remote_with_grant(&env, g1, ClientKind::RemoteSessionClient).await;
    let _ = d1_tx
        .send(ClientFrame::Subscribe {
            subscription_id: "sub-d1".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await;
    assert!(matches!(
        d1_rx.recv().await,
        Some(ServerFrame::WatchUpdate { .. })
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
    // LocalOwner 不受影响。
    let _ = admin_tx
        .send(ClientFrame::Command {
            request_id: "adm-alive".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        })
        .await;
    assert!(local_rx.try_recv().is_err());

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
    let cargo_toml = include_str!("../Cargo.toml");
    assert!(!cargo_toml.contains("auriga-transcript"));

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
            }),
        })
        .await;
    assert!(matches!(
        owner.recv_cmd_outcome("p-appr").await,
        CommandOutcome::Ok { .. }
    ));

    // 等待两端都收到待决 ApprovalCard 增量，并验证词法保真。
    let card = owner.wait_for_approval_card(false).await;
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
                session_id: sid,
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
    let _complete_card = owner.wait_for_approval_card(true).await;

    env.shutdown.cancel();
    env.app.shutdown_sessions().await;
}

#[tokio::test]
async fn appr_002_cancel_driver_disconnect_and_shutdown_fail_close_pending_approvals() {
    for mode in ["cancel", "driver_drop", "shutdown"] {
        let env = build_env(
            InteractiveScript::RequestPermission {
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
                }),
            })
            .await;
        let _ = client.recv_cmd_outcome("p-fc").await;
        let _pending = client.wait_for_approval_card(false).await;
        let (rev_pending, pending_sum) = client
            .wait_for_session_summary(&sid, 0, |s| s.pending_approvals == 1)
            .await;
        assert_eq!(pending_sum.pending_approvals, 1);

        match mode {
            "cancel" => {
                client
                    .send(ClientFrame::Command {
                        request_id: "do-cancel".to_owned(),
                        command: CommandPayload::SessionCancel(SessionCancelParams {
                            session_id: sid.clone(),
                        }),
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

        tokio::time::sleep(Duration::from_millis(40)).await;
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

#[tokio::test]
async fn appr_003_audit_before_harness_reply_failure_blocks_and_zero_secret_leakage() {
    let prompt_secret = "AURIGA_APPR_PROMPT_SECRET_991122";
    let tool_secret = "AURIGA_APPR_TOOL_ARG_SECRET_334455";
    let env = build_env(
        InteractiveScript::RequestPermission {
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
        },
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

    fn flush_pending_keep_dirty(&self, _root_session_id: &str) {
        self.flush_keep_dirty_calls.fetch_add(1, Ordering::SeqCst);
    }
}

struct StubSnapshotReadSource {
    history_calls: AtomicUsize,
    subagents_calls: AtomicUsize,
    recorded_turns_per_page: Mutex<Vec<u16>>,
}

impl StubSnapshotReadSource {
    fn new() -> Self {
        Self {
            history_calls: AtomicUsize::new(0),
            subagents_calls: AtomicUsize::new(0),
            recorded_turns_per_page: Mutex::new(Vec::new()),
        }
    }
}

impl SnapshotReadSource for StubSnapshotReadSource {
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
            session_id: root_session_id.to_owned(),
            generation: Some(gen_val),
            subagent_session_id: subagent_session_id.map(str::to_owned),
            items: vec![TimelineHistoryItem {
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

struct ManualHarnessSession {
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    cancelled: AtomicBool,
}

impl HarnessSessionHandle for ManualHarnessSession {
    fn prompt(
        &self,
        _text: &str,
        _attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.cancelled.store(true, Ordering::SeqCst);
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

struct ManualHarnessPort {
    start_calls: AtomicUsize,
    resume_calls: AtomicUsize,
    last_events_tx: Mutex<Option<mpsc::Sender<HarnessStreamEvent>>>,
}

impl ManualHarnessPort {
    fn new() -> Self {
        Self {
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
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
    }

    fn start_session(
        &self,
        _spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let idx = self.start_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let slot = &self.last_events_tx;
        let (tx, rx) = mpsc::channel(256);
        if let Ok(mut g) = slot.lock() {
            *g = Some(tx.clone());
        }
        Box::pin(async move {
            Ok(OpenedHarnessSession {
                native_session_id: Some(format!("native-root-{idx}")),
                handle: Arc::new(ManualHarnessSession {
                    events_tx: tx,
                    cancelled: AtomicBool::new(false),
                }),
                events: rx,
            })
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
    let owner_id = OsUserId::new("owner-manual").unwrap_or_else(|| unreachable!());
    let trust = Arc::new(TrustGate::new(
        0xDEAD,
        owner_id,
        Box::new(AlwaysValidVerifier),
    ));
    let store = Arc::new(FaultyControlStore::new());
    let sink = Arc::new(RecordingSnapshotSink::default());
    let reader = Arc::new(StubSnapshotReadSource::new());
    let harness = Arc::new(ManualHarnessPort::new());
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
            command: CommandPayload::SessionCancel(SessionCancelParams {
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
        created_at_ms: 100,
        updated_at_ms: 100,
    });

    for (idx, client) in [&mut admin, &mut notif].into_iter().enumerate() {
        for (sub_idx, cmd) in [
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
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
            session_id: "cold-sess".to_owned(),
            generation: None,
            subagent_session_id: Some("   ".to_owned()),
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
        }),
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            session_id: "cold-sess".to_owned(),
            generation: None,
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::Unknown),
            cursor_turn: None,
            turns_per_page: None,
        }),
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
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
