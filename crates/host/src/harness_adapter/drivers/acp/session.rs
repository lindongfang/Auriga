//! 标准 ACP 单会话异步泵、子 Agent 路由登记与 `HarnessSessionHandle` 实现。

use super::approvals::map_driver_error;
use super::backend::{InitialActivity, close_connection};
use super::dialect::{
    DelegationUpdateProbe, build_prompt_blocks_with_attachments, decode_non_empty_trimmed_str,
    decode_raw_str, delegation_parent, may_contain_delegation_escape, non_empty_trimmed,
    subagent_id, translate_acp_update, translate_subagent_delegated, v2_stop_reason,
    validate_outgoing_prompt_frame_len,
};
use crate::harness_adapter::kernel::approvals::ReverseRequests;
use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, build_text_prompt_block,
};
use crate::harness_adapter::kernel::lifecycle::{
    PumpFailure, close_pump_task_with_grace, send_stream_event_or_cancel,
};
use crate::harness_adapter::kernel::subagents::SubagentRegistry;
use crate::harness_adapter::kernel::turn_wait::{
    ActiveTurnWatchdog, TurnWaitSignal, TurnWaitSignals,
};
use crate::harness_guardrails::safe_error_hint_notice;
use crate::logging::redact_sensitive_text;
use auriga_control_plane::ports::harness::{
    BoxFuture, HarnessConnectionHealth, HarnessSessionHandle, HarnessStreamEvent,
    OpenedHarnessSession, SessionConfigApplyError, SessionOptionPatch, TurnPromptOptions,
};
use auriga_harness_protocol::protocol::session_modes::SessionModes;
use auriga_harness_protocol::{
    AcpConnection, AcpDriverError, AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration,
    AcpUpdateEvent, MAX_ACP_LINE_BYTES, SessionCancelParams, SessionPromptParams,
    SessionSetModeParams, SessionSetModelParams,
};
use auriga_protocol::{ContractErrorCategory, HarnessCapabilities, SubagentStatus};
use serde_json::Value;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub(crate) struct NativeSessionRoute {
    pub(crate) id: String,
    pub(crate) generation: AcpProtocolGeneration,
    pub(crate) allow_legacy_subagents: bool,
    subagents: SubagentRegistry<Option<String>>,
    pub(crate) reverse_requests: Arc<ReverseRequests>,
}
impl NativeSessionRoute {
    pub(crate) fn new(
        id: String,
        generation: AcpProtocolGeneration,
        allow_legacy_subagents: bool,
    ) -> Self {
        Self {
            id,
            generation,
            allow_legacy_subagents,
            subagents: SubagentRegistry::new(),
            reverse_requests: Arc::default(),
        }
    }
    pub(crate) fn owns_subagent(&self, id: &str) -> bool {
        self.subagents.contains(id)
    }
    pub(crate) fn subagent_publication(&self, id: &str) -> Option<watch::Receiver<bool>> {
        self.subagents.publication_receiver(id)
    }
    #[cfg(test)]
    pub(crate) fn subagent_publisher(&self, id: &str) -> Option<watch::Sender<bool>> {
        self.subagents.publication_sender(id)
    }

    async fn send_event(
        &self,
        events: &mpsc::Sender<HarnessStreamEvent>,
        event: HarnessStreamEvent,
    ) -> bool {
        let Ok(permit) = events.reserve().await else {
            return false;
        };
        self.publish_event(permit, event).await;
        true
    }

    async fn publish_event(
        &self,
        permit: mpsc::Permit<'_, HarnessStreamEvent>,
        event: HarnessStreamEvent,
    ) {
        self.subagents
            .publish_event(event, async move |event| {
                permit.send(event);
                true
            })
            .await;
    }

    #[cfg(test)]
    pub(crate) fn subagent_count(&self) -> usize {
        self.subagents.len()
    }
    pub(crate) fn accepts_delegation(&self, source: &str, parent: &str) -> bool {
        (source == self.id || source == parent) && (parent == self.id || self.owns_subagent(parent))
    }
    pub(crate) fn observe_delegation(&self, event: &AcpUpdateEvent) {
        let raw = event.update.get();
        if !may_contain_delegation_escape(raw) {
            return;
        }
        let Ok(probe) = serde_json::from_str::<DelegationUpdateProbe<'_>>(raw) else {
            return;
        };
        let Some(kind) = decode_raw_str(probe.session_update) else {
            return;
        };
        let (child, parent, standard) = match kind.as_ref() {
            "subagent_update" if self.generation == AcpProtocolGeneration::V2 => (
                decode_non_empty_trimmed_str(probe.session_id),
                Cow::Borrowed(event.session_id.as_str()),
                true,
            ),
            "subagent_delegated" if self.allow_legacy_subagents => (
                decode_non_empty_trimmed_str(probe.subagent_session_id)
                    .or_else(|| decode_non_empty_trimmed_str(probe.child_session_id)),
                decode_non_empty_trimmed_str(probe.parent_session_id)
                    .unwrap_or(Cow::Borrowed(event.session_id.as_str())),
                false,
            ),
            _ => return,
        };
        let Some(child) = child else { return };
        if !self.accepts_child(&event.session_id, parent.as_ref(), child.as_ref()) {
            return;
        }
        let parent_ref = parent.as_ref();
        let _ = self.subagents.insert_if_absent_with_guard(
            child.into_owned(),
            |entries| parent_ref == self.id || entries.contains_key(parent_ref),
            || standard.then(|| parent_ref.to_owned()),
        );
    }
    pub(crate) fn owns_standard_child(&self, child: &str, parent: &str) -> bool {
        self.subagents
            .inspect_meta(child, |meta| meta.as_deref() == Some(parent))
            .unwrap_or(false)
    }
    pub(crate) fn accepts_child(&self, source: &str, parent: &str, child: &str) -> bool {
        child != self.id && child != parent && self.accepts_delegation(source, parent)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn wrap_opened_session(
    conn: Arc<AcpConnection>,
    route: NativeSessionRoute,
    update_rx: mpsc::Receiver<AcpUpdateEvent>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
    root_session_id: Option<String>,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    activity: InitialActivity,
    session_modes: SessionModes,
    session_capabilities: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    initial_permission_mode: Option<String>,
) -> OpenedHarnessSession {
    let requested_version = AcpProtocolGeneration::preferred_highest().as_u32();
    let selected_version = conn.protocol_generation().as_u32();

    let (prompt_tx, prompt_rx) = mpsc::channel(16);
    let submission = Arc::new(Mutex::new(PromptSubmission::Ready));
    let native_session_id = route.id.clone();
    let pending_permissions_rx = conn.subscribe_pending_permissions();
    let prompt_capabilities = conn.prompt_capabilities();
    let (soft_cancel_tx, soft_cancel_rx) = watch::channel(0_u64);
    let reverse_requests = Arc::clone(&route.reverse_requests);
    let pump = AcpSessionPump {
        conn: Arc::clone(&conn),
        route,
        update_rx,
        events_tx: events_tx.clone(),
        turn_idle_timeout,
        approval_timeout,
        soft_cancel_grace_timeout,
        soft_cancel_rx,
        soft_cancel_baseline: 0,
        pending_permissions_rx,
        submission: Arc::clone(&submission),
        seq_counter: 0,
        standard_subagents: BTreeMap::new(),
        foreground_active: activity.foreground_active,
    };
    let stop = CancellationToken::new();
    let pump_stop = stop.clone();
    let pump_conn = Arc::clone(&conn);
    let pump_task = tokio::spawn(async move {
        let result = tokio::select! {
            () = pump_stop.cancelled() => Ok(()),
            result = pump.run(prompt_rx, activity.first_live_update) => result,
        };
        let closed = close_connection(&pump_conn).await;
        reverse_requests.drain(&pump_stop).await;
        if let Err(failure) = result {
            let failed = HarnessStreamEvent::Failed {
                category: failure.category,
                message: failure.message,
            };
            let _ = send_stream_event_or_cancel(&events_tx, failed, &pump_stop).await;
        }
        closed
    });
    let handle = Arc::new(AcpHarnessSessionHandle {
        session_modes,
        conn,
        native_session_id: native_session_id.clone(),
        root_session_id,
        prompt_tx,
        submission,
        soft_cancel_tx,
        stop,
        pump_task: Mutex::new(Some(pump_task)),
        blobs_dir,
        attachment_guard,
        attachment_budget,
        prompt_capabilities,
    });
    let modes = handle.session_modes();
    tracing::debug!(
        requested_version,
        selected_version,
        session_mode_count = modes.choices.len(),
        session_mode_current = modes.current.is_some(),
        "acp_negotiated"
    );
    OpenedHarnessSession {
        native_session_id: Some(native_session_id),
        handle,
        events: events_rx,
        session_capabilities,
        initial_model,
        initial_permission_mode,
        initial_session_options: BTreeMap::new(),
    }
}

pub(crate) type PromptRequest = (
    Vec<Box<RawValue>>,
    oneshot::Sender<Result<(), ContractErrorCategory>>,
);

#[derive(Default, PartialEq, Eq)]
pub(crate) enum PromptSubmission {
    #[default]
    Ready,
    Deferred,
    Cancelled,
}

pub(crate) struct AcpHarnessSessionHandle {
    session_modes: SessionModes,
    conn: Arc<AcpConnection>,
    native_session_id: String,
    root_session_id: Option<String>,
    prompt_tx: mpsc::Sender<PromptRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    soft_cancel_tx: watch::Sender<u64>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<bool>>>,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    prompt_capabilities: AcpPromptCapabilities,
}

impl AcpHarnessSessionHandle {
    fn session_modes(&self) -> &SessionModes {
        &self.session_modes
    }
}

impl Drop for AcpHarnessSessionHandle {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl HarnessSessionHandle for AcpHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let native_session_id = self.native_session_id.clone();
        let root_session_id = self.root_session_id.clone();
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let prompt_capabilities = self.prompt_capabilities;
        Box::pin(async move {
            let blocks = if attachment_blob_ids.is_empty() {
                let block = build_text_prompt_block(&text)?;
                let blocks = vec![block];
                validate_outgoing_prompt_frame_len(
                    &native_session_id,
                    &blocks,
                    attachment_budget.max_outgoing_frame_bytes,
                )?;
                blocks
            } else {
                tokio::task::spawn_blocking(move || {
                    build_prompt_blocks_with_attachments(
                        &native_session_id,
                        root_session_id.as_deref(),
                        &text,
                        &attachment_blob_ids,
                        blobs_dir.as_deref(),
                        attachment_guard.as_deref(),
                        prompt_capabilities,
                        attachment_budget,
                    )
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??
            };
            let (ack_tx, ack_rx) = oneshot::channel();
            self.prompt_tx
                .send((blocks, ack_tx))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        })
    }

    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if !options.turn_options.is_empty() {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.prompt_with_effort(text, attachment_blob_ids, options.effort.as_deref())
    }

    fn connection_health(&self) -> HarnessConnectionHealth {
        if !self.stop.is_cancelled() && self.conn.is_alive() {
            HarnessConnectionHealth::Ready
        } else {
            HarnessConnectionHealth::Disconnected
        }
    }

    fn set_session_config<'a>(
        &'a self,
        patch: &'a SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), SessionConfigApplyError>> {
        if !patch.session_options.is_empty() {
            return Box::pin(async { Err(SessionConfigApplyError::unsupported()) });
        }
        let model = patch.model.clone();
        let permission_mode = patch.permission_mode.clone();
        Box::pin(async move {
            if model.is_none() && permission_mode.is_none() {
                return Err(SessionConfigApplyError::new(
                    ContractErrorCategory::InvalidRequest,
                ));
            }
            let normalized_mode = match permission_mode {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(SessionConfigApplyError::new(
                            ContractErrorCategory::InvalidRequest,
                        ));
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let normalized_model = match model {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(SessionConfigApplyError::new(
                            ContractErrorCategory::InvalidRequest,
                        ));
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let mut applied_patch = SessionOptionPatch::default();
            if let Some(mode_id) = normalized_mode {
                self.conn
                    .session_set_mode(&SessionSetModeParams {
                        session_id: self.native_session_id.clone(),
                        mode_id: mode_id.clone(),
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map_err(|err| SessionConfigApplyError::new(map_driver_error(&err)))?;
                applied_patch.permission_mode = Some(mode_id);
            }
            if let Some(model_id) = normalized_model {
                self.conn
                    .session_set_model(&SessionSetModelParams {
                        session_id: self.native_session_id.clone(),
                        model_id,
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map_err(|err| {
                        SessionConfigApplyError::with_applied_patch(
                            map_driver_error(&err),
                            applied_patch,
                        )
                    })?;
            }
            Ok(())
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            let mut submission = self
                .submission
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            self.conn
                .session_cancel(&SessionCancelParams {
                    session_id: self.native_session_id.clone(),
                    extra: BTreeMap::new(),
                })
                .map_err(|err| map_driver_error(&err))?;
            if *submission == PromptSubmission::Deferred {
                *submission = PromptSubmission::Cancelled;
            }
            self.soft_cancel_tx.send_modify(|seq| {
                *seq = seq.wrapping_add(1);
            });
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.stop.cancel();
        let stop = self.stop.clone();
        let task = self
            .pump_task
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        Box::pin(async move {
            if !close_pump_task_with_grace(task, &stop, Duration::ZERO).await {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            Ok(())
        })
    }
}

pub(crate) struct AcpSessionPump {
    conn: Arc<AcpConnection>,
    route: NativeSessionRoute,
    update_rx: mpsc::Receiver<AcpUpdateEvent>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    soft_cancel_rx: watch::Receiver<u64>,
    soft_cancel_baseline: u64,
    pending_permissions_rx: watch::Receiver<usize>,
    submission: Arc<Mutex<PromptSubmission>>,
    seq_counter: u64,
    standard_subagents: BTreeMap<String, StandardSubagent>,
    foreground_active: bool,
}

pub(crate) type MappedEvents = [Option<HarnessStreamEvent>; 2];

pub(crate) struct MappedUpdate {
    owned: bool,
    events: MappedEvents,
}

pub(crate) struct StandardSubagent {
    title: String,
    status: SubagentStatus,
}

#[allow(clippy::needless_pass_by_value)]
pub(crate) fn map_acp_driver_error_to_pump(err: AcpDriverError) -> PumpFailure {
    let category = map_driver_error(&err);
    if matches!(
        category,
        ContractErrorCategory::HarnessAuthRequired
            | ContractErrorCategory::HarnessTosRestricted
            | ContractErrorCategory::HarnessQuotaExhausted
    ) && let Some(notice) = safe_error_hint_notice(err.risk_hint())
    {
        return PumpFailure::new(category, notice);
    }
    PumpFailure::new(category, redact_sensitive_text(&err.to_string()))
}

#[derive(Default)]
pub(crate) struct V2Turn {
    inserted_id: Option<String>,
    message_stops: BTreeMap<String, Option<&'static str>>,
    unconfirmed_message_bytes: usize,
    cancelled_before_insertion: bool,
}

pub(crate) const MAX_UNCONFIRMED_ACP_MESSAGES: usize = 256;

impl V2Turn {
    fn record_message(&mut self, update: &Value) -> Result<(), AcpDriverError> {
        let id = update
            .get("messageId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or(AcpDriverError::InvalidPayload {
                context: "ACP v2 用户消息缺少标识",
            })?;
        if self
            .inserted_id
            .as_deref()
            .is_some_and(|inserted| inserted != id)
            || self.message_stops.contains_key(id)
        {
            return Ok(());
        }
        if self.message_stops.len() == MAX_UNCONFIRMED_ACP_MESSAGES
            || self.unconfirmed_message_bytes.saturating_add(id.len()) > MAX_ACP_LINE_BYTES
        {
            return Err(AcpDriverError::InvalidPayload {
                context: "ACP v2 提示词关联窗口超过上限",
            });
        }
        self.unconfirmed_message_bytes += id.len();
        self.message_stops.insert(id.to_owned(), None);
        Ok(())
    }

    fn finish_activity(&mut self, stop_reason: &'static str) {
        for stop in self.message_stops.values_mut() {
            if stop.is_none() {
                *stop = Some(stop_reason);
            }
        }
    }

    fn terminal(&self, active: bool) -> Option<&'static str> {
        if self.cancelled_before_insertion && !active {
            return Some("cancelled");
        }
        self.message_stops
            .get(self.inserted_id.as_deref()?)
            .copied()
            .flatten()
    }
}

enum AcpActivity {
    Update(Option<AcpUpdateEvent>),
    Control(TurnWaitSignal<AcpDriverError>),
}

async fn next_acp_activity(
    updates: &mut mpsc::Receiver<AcpUpdateEvent>,
    control: impl Future<Output = TurnWaitSignal<AcpDriverError>>,
) -> AcpActivity {
    tokio::select! {
        biased;
        update = updates.recv() => AcpActivity::Update(update),
        signal = control => AcpActivity::Control(signal),
    }
}

enum AcpTurnInput {
    Activity(AcpActivity),
    PromptResponse(Result<AcpPromptResponse, AcpDriverError>),
    IdleDeadline,
}

async fn next_acp_turn_input(
    activity: impl Future<Output = AcpActivity>,
    response: impl Future<Output = Result<AcpPromptResponse, AcpDriverError>>,
    waiting_response: bool,
    idle: impl Future<Output = ()>,
) -> AcpTurnInput {
    tokio::select! {
        biased;
        activity = activity => AcpTurnInput::Activity(activity),
        response = response, if waiting_response => AcpTurnInput::PromptResponse(response),
        () = idle => AcpTurnInput::IdleDeadline,
    }
}

fn soft_cancel_timeout(log_message: &str) -> AcpDriverError {
    tracing::warn!("{log_message}");
    AcpDriverError::Timeout {
        operation: "ACP 软取消宽限期超时，已强杀受管进程组",
    }
}

impl AcpSessionPump {
    async fn run(
        mut self,
        mut prompts: mpsc::Receiver<PromptRequest>,
        first_live_update: Option<AcpUpdateEvent>,
    ) -> Result<(), PumpFailure> {
        let events_tx = self.events_tx.clone();
        let mut pending = match first_live_update {
            Some(update) => self
                .map_update(&update, None)
                .map_err(map_acp_driver_error_to_pump)?,
            None => [None, None],
        };
        loop {
            tokio::select! {
                update = self.update_rx.recv(), if pending.iter().all(Option::is_none) => {
                    let update = update
                        .ok_or_else(|| self.conn.transport_error())
                        .map_err(map_acp_driver_error_to_pump)?;
                    pending = self
                        .map_update(&update, None)
                        .map_err(map_acp_driver_error_to_pump)?;
                }
                permit = events_tx.reserve(), if pending.iter().any(Option::is_some) => {
                    let Ok(permit) = permit else { return Ok(()); };
                    if let Some(event) = pending.iter_mut().find_map(Option::take) {
                        self.route.publish_event(permit, event).await;
                    }
                }
                prompt = prompts.recv() => match prompt {
                    Some((blocks, queued)) => self.run_prompt(blocks, queued, std::mem::take(&mut pending)).await?,
                    None => return Ok(()),
                },
            }
        }
    }

    async fn run_prompt(
        &mut self,
        blocks: Vec<Box<RawValue>>,
        queued: oneshot::Sender<Result<(), ContractErrorCategory>>,
        pending: MappedEvents,
    ) -> Result<(), PumpFailure> {
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let preceding = self
            .take_preceding_updates(pending)
            .map_err(map_acp_driver_error_to_pump)?;
        let params = SessionPromptParams {
            session_id: self.route.id.clone(),
            prompt: blocks,
            extra: BTreeMap::new(),
        };
        let conn = Arc::clone(&self.conn);
        let (queued, preceding) = if self.foreground_active {
            *self
                .submission
                .lock()
                .map_err(|_| map_acp_driver_error_to_pump(conn.transport_error()))? =
                PromptSubmission::Deferred;
            // Let the actor handle the old activity's approvals and cancellation while it drains.
            let _ = queued.send(Ok(()));
            let drained = self
                .drain_foreground(preceding)
                .await
                .map_err(map_acp_driver_error_to_pump)?;
            if !drained {
                return Ok(());
            }
            (None, Vec::new())
        } else {
            (Some(queued), preceding)
        };
        let response = {
            // This lock orders the two driver enqueues and lets cancellation abandon a deferred prompt.
            let mut submission = self
                .submission
                .lock()
                .map_err(|_| map_acp_driver_error_to_pump(conn.transport_error()))?;
            (std::mem::take(&mut *submission) != PromptSubmission::Cancelled)
                .then(|| conn.submit_prompt(&params))
        };
        let stop_reason = if let Some(response) = response {
            if let Some(queued) = queued {
                let _ = queued.send(response.as_ref().map(|_| ()).map_err(map_driver_error));
            }
            let response = response.map_err(map_acp_driver_error_to_pump)?;
            if !self.forward_preceding(preceding).await {
                return Ok(());
            }
            self.await_turn(response)
                .await
                .map_err(map_acp_driver_error_to_pump)?
        } else {
            tracing::debug!(stop_reason = "cancelled", "acp_turn_finished");
            "cancelled".to_owned()
        };
        if stop_reason == "error" && self.conn.protocol_generation() == AcpProtocolGeneration::V2 {
            return Err(PumpFailure {
                category: ContractErrorCategory::InternalUnavailable,
                message: "ACP 前台运行失败".to_owned(),
            });
        }
        let _ = self
            .send_event(HarnessStreamEvent::TurnFinished { stop_reason })
            .await;
        Ok(())
    }

    fn take_preceding_updates(
        &mut self,
        pending: MappedEvents,
    ) -> Result<Vec<HarnessStreamEvent>, AcpDriverError> {
        const MAX_PRE_PROMPT_UPDATES: usize = 512;
        let mut buffered: Vec<_> = pending.into_iter().flatten().collect();
        let mut buffered_bytes = 0usize;
        // Take only the currently queued updates before acknowledging, without waiting on actor capacity.
        for _ in 0..self.update_rx.len() {
            let update = match self.update_rx.try_recv() {
                Ok(update) => update,
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    return Err(self.conn.transport_error());
                }
            };
            let mapped = self.map_update(&update, None)?;
            let count = mapped.iter().flatten().count();
            if count != 0 {
                buffered_bytes = buffered_bytes.saturating_add(update.update.get().len());
                if buffered_bytes > MAX_ACP_LINE_BYTES
                    || buffered.len() + count > MAX_PRE_PROMPT_UPDATES
                {
                    return Err(AcpDriverError::InvalidPayload {
                        context: "ACP 提示词前的待交付更新超过上限",
                    });
                }
                buffered.extend(mapped.into_iter().flatten());
            }
        }
        Ok(buffered)
    }

    async fn forward_preceding(&self, preceding: Vec<HarnessStreamEvent>) -> bool {
        for event in preceding {
            if !self.send_event(event).await {
                return false;
            }
        }
        true
    }

    async fn send_event(&self, event: HarnessStreamEvent) -> bool {
        self.route.send_event(&self.events_tx, event).await
    }

    async fn drain_foreground(
        &mut self,
        preceding: Vec<HarnessStreamEvent>,
    ) -> Result<bool, AcpDriverError> {
        if !self.forward_preceding(preceding).await {
            return Ok(false);
        }
        let mut watchdog = ActiveTurnWatchdog::new(
            self.turn_idle_timeout,
            self.approval_timeout,
            &mut self.pending_permissions_rx,
        );
        let mut signals = TurnWaitSignals::new(
            self.soft_cancel_baseline,
            self.soft_cancel_grace_timeout,
            &mut self.soft_cancel_rx,
        );

        // 即使被本地取消，延迟中的新提示词也需等待旧前台活动回到 idle；期间受看门狗与软取消宽限期控制。
        while self.foreground_active {
            let activity = tokio::select! {
                biased;
                activity = next_acp_activity(
                    &mut self.update_rx,
                    signals.next(&mut self.pending_permissions_rx, &mut self.soft_cancel_rx, || {
                        soft_cancel_timeout("acp_soft_cancel_grace_expired_in_drain")
                    }),
                ) => activity,
                () = watchdog.wait() => {
                    if !watchdog
                        .emit_deadline("acp_turn_idle_warning_emitted", async |event| self.send_event(event).await)
                        .await?
                    {
                        return Ok(false);
                    }
                    continue;
                }
            };
            match activity {
                AcpActivity::Update(update) => {
                    let update = update.ok_or_else(|| self.conn.transport_error())?;
                    let mapped = self.map_update_with_ownership(&update, None)?;
                    if mapped.owned
                        && !watchdog
                            .activity(async |event| self.send_event(event).await)
                            .await
                    {
                        return Ok(false);
                    }
                    for event in mapped.events.into_iter().flatten() {
                        if !self.send_event(event).await {
                            return Ok(false);
                        }
                    }
                }
                AcpActivity::Control(TurnWaitSignal::PendingInteractions(count)) => {
                    if !watchdog
                        .pending_interactions(count, async |event| self.send_event(event).await)
                        .await
                    {
                        return Ok(false);
                    }
                }
                AcpActivity::Control(TurnWaitSignal::WatchChanged) => {}
                AcpActivity::Control(TurnWaitSignal::CancelExpired(error)) => return Err(error),
            }
        }
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        Ok(true)
    }

    async fn await_turn(
        &mut self,
        response: impl Future<Output = Result<AcpPromptResponse, AcpDriverError>>,
    ) -> Result<String, AcpDriverError> {
        tokio::pin!(response);
        let mut v2 =
            (self.conn.protocol_generation() == AcpProtocolGeneration::V2).then(V2Turn::default);
        let mut waiting_response = true;
        let mut watchdog = ActiveTurnWatchdog::new(
            self.turn_idle_timeout,
            self.approval_timeout,
            &mut self.pending_permissions_rx,
        );
        let mut signals = TurnWaitSignals::new(
            self.soft_cancel_baseline,
            self.soft_cancel_grace_timeout,
            &mut self.soft_cancel_rx,
        );

        loop {
            let input = next_acp_turn_input(
                next_acp_activity(
                    &mut self.update_rx,
                    signals.next(
                        &mut self.pending_permissions_rx,
                        &mut self.soft_cancel_rx,
                        || soft_cancel_timeout("acp_soft_cancel_grace_expired_in_turn"),
                    ),
                ),
                response.as_mut(),
                waiting_response,
                watchdog.wait(),
            )
            .await;
            match input {
                AcpTurnInput::Activity(AcpActivity::Update(update)) => {
                    let Some(update) = update else {
                        return self
                            .finish_turn_on_update_eof(
                                waiting_response,
                                response.as_mut(),
                                v2.as_mut(),
                                &mut watchdog,
                            )
                            .await;
                    };
                    if self.observe_with_ownership(&update, v2.as_mut()).await? {
                        let _ = watchdog
                            .activity(async |event| self.send_event(event).await)
                            .await;
                    }
                }
                AcpTurnInput::Activity(AcpActivity::Control(
                    TurnWaitSignal::PendingInteractions(count),
                )) => {
                    let _ = watchdog
                        .pending_interactions(count, async |event| self.send_event(event).await)
                        .await;
                }
                AcpTurnInput::Activity(AcpActivity::Control(TurnWaitSignal::WatchChanged)) => {}
                AcpTurnInput::Activity(AcpActivity::Control(TurnWaitSignal::CancelExpired(
                    error,
                ))) => {
                    return Err(error);
                }
                AcpTurnInput::PromptResponse(result) => {
                    waiting_response = false;
                    if let Some(stop_reason) = self
                        .handle_prompt_response(result, v2.as_mut(), &mut watchdog)
                        .await?
                    {
                        return Ok(stop_reason);
                    }
                }
                AcpTurnInput::IdleDeadline => {
                    let _ = watchdog
                        .emit_deadline("acp_turn_idle_warning_emitted", async |event| {
                            self.send_event(event).await
                        })
                        .await?;
                }
            }
            if let Some(stop_reason) = v2
                .as_ref()
                .and_then(|turn| turn.terminal(self.foreground_active))
            {
                tracing::debug!(stop_reason, "acp_turn_finished");
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(stop_reason.to_owned());
            }
        }
    }

    /// 更新通道提前关闭时收口尚在等待的 `session/prompt` 响应，避免截断对端风控或结束响应。
    async fn finish_turn_on_update_eof(
        &mut self,
        waiting_response: bool,
        response: std::pin::Pin<
            &mut impl Future<Output = Result<AcpPromptResponse, AcpDriverError>>,
        >,
        mut v2: Option<&mut V2Turn>,
        watchdog: &mut ActiveTurnWatchdog,
    ) -> Result<String, AcpDriverError> {
        if waiting_response {
            let result = response.await;
            if let Some(stop_reason) = self
                .handle_prompt_response(result, v2.as_deref_mut(), watchdog)
                .await?
            {
                return Ok(stop_reason);
            }
            if let Some(stop_reason) = v2
                .as_deref()
                .and_then(|turn| turn.terminal(self.foreground_active))
            {
                tracing::debug!(stop_reason, "acp_turn_finished");
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(stop_reason.to_owned());
            }
        }
        Err(self.conn.transport_error())
    }

    /// 排空伴随 `session/prompt` 响应同时到达的更新，并推进 ACP v1/v2 回合状态机。
    async fn handle_prompt_response(
        &mut self,
        result: Result<AcpPromptResponse, AcpDriverError>,
        mut v2: Option<&mut V2Turn>,
        watchdog: &mut ActiveTurnWatchdog,
    ) -> Result<Option<String>, AcpDriverError> {
        let mut saw_owned = false;
        for _ in 0..self.update_rx.len() {
            if let Ok(update) = self.update_rx.try_recv()
                && self
                    .observe_with_ownership(&update, v2.as_deref_mut())
                    .await?
            {
                saw_owned = true;
            }
        }
        match result {
            Ok(AcpPromptResponse::Finished(finished)) => {
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(Some(finished.stop_reason));
            }
            Ok(AcpPromptResponse::Inserted(inserted)) => {
                let turn = v2.ok_or(AcpDriverError::InvalidPayload {
                    context: "ACP v1 收到 v2 提示词确认",
                })?;
                tracing::debug!("acp_prompt_inserted");
                turn.message_stops
                    .retain(|id, _| id == &inserted.message_id);
                turn.unconfirmed_message_bytes = turn.message_stops.keys().map(String::len).sum();
                turn.inserted_id = Some(inserted.message_id);
                let _ = watchdog
                    .activity(async |event| self.send_event(event).await)
                    .await;
            }
            Err(AcpDriverError::JsonRpcError { code: -32800, .. }) if v2.is_some() => {
                if let Some(turn) = v2 {
                    turn.cancelled_before_insertion = true;
                }
                let _ = watchdog
                    .activity(async |event| self.send_event(event).await)
                    .await;
            }
            Err(err) => return Err(err),
        }
        if saw_owned {
            let _ = watchdog
                .activity(async |event| self.send_event(event).await)
                .await;
        }
        Ok(None)
    }

    async fn observe_with_ownership(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<bool, AcpDriverError> {
        let mapped = self.map_update_with_ownership(event, turn)?;
        for event in mapped.events.into_iter().flatten() {
            if !self.send_event(event).await {
                break;
            }
        }
        Ok(mapped.owned)
    }

    fn map_update(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<MappedEvents, AcpDriverError> {
        self.map_update_with_ownership(event, turn)
            .map(|mapped| mapped.events)
    }

    fn map_update_with_ownership(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<MappedUpdate, AcpDriverError> {
        let is_root = event.session_id == self.route.id;
        let scope_sub = if is_root
            || (self.route.allow_legacy_subagents && event.session_id.trim().is_empty())
        {
            None
        } else if self.standard_subagents.contains_key(&event.session_id)
            || (self.route.allow_legacy_subagents && self.route.owns_subagent(&event.session_id))
        {
            Some(event.session_id.as_str())
        } else {
            return Ok(MappedUpdate {
                owned: false,
                events: [None, None],
            });
        };
        let update: Value = serde_json::from_str(event.update.get()).map_err(|_| {
            AcpDriverError::InvalidPayload {
                context: "ACP 会话更新格式无效",
            }
        })?;
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        if kind == Some("subagent_update") && self.route.generation == AcpProtocolGeneration::V2 {
            return Ok(MappedUpdate {
                owned: true,
                events: self.map_standard_subagent(&event.session_id, &update),
            });
        }
        let mapped = self.map_scoped_update(event, &update, kind, scope_sub, turn)?;
        Ok(MappedUpdate {
            owned: true,
            events: [mapped, None],
        })
    }

    fn map_scoped_update(
        &mut self,
        event: &AcpUpdateEvent,
        update: &Value,
        kind: Option<&str>,
        scope_sub: Option<&str>,
        turn: Option<&mut V2Turn>,
    ) -> Result<Option<HarnessStreamEvent>, AcpDriverError> {
        let is_root = event.session_id == self.route.id;
        match kind {
            Some("subagent_delegated") if self.route.allow_legacy_subagents => {
                let child = subagent_id(update);
                let parent = delegation_parent(update, &event.session_id);
                if child.is_some_and(|child| !self.route.owns_subagent(child)) {
                    return Ok(None);
                }
                return Ok(Some(translate_subagent_delegated(
                    update,
                    child,
                    parent,
                    scope_sub,
                    &mut self.seq_counter,
                )));
            }
            Some("subagent_turn_finished") if self.route.allow_legacy_subagents => {
                let Some(sub_id) = subagent_id(update).or(scope_sub) else {
                    return Ok(None);
                };
                if (is_root || event.session_id == sub_id) && self.route.owns_subagent(sub_id) {
                    let stop_reason =
                        non_empty_trimmed(update.get("stopReason")).unwrap_or("end_turn");
                    return Ok(Some(HarnessStreamEvent::SubagentTurnFinished {
                        subagent_session_id: sub_id.to_owned(),
                        stop_reason: stop_reason.to_owned(),
                    }));
                }
                return Ok(None);
            }
            Some("subagent_delegated" | "subagent_turn_finished" | "subagent_update") => {
                return Ok(None);
            }
            Some("state_update")
                if is_root && self.conn.protocol_generation() == AcpProtocolGeneration::V2 =>
            {
                match update.get("state").and_then(Value::as_str) {
                    Some("running" | "requires_action") => self.foreground_active = true,
                    Some("idle") => {
                        let was_active = std::mem::replace(&mut self.foreground_active, false);
                        let stop = match update.get("stopReason") {
                            None | Some(Value::Null) => "unknown",
                            Some(Value::String(reason)) => v2_stop_reason(reason),
                            _ => {
                                return Err(AcpDriverError::InvalidPayload {
                                    context: "ACP v2 停止原因格式无效",
                                });
                            }
                        };
                        if was_active && let Some(turn) = turn {
                            turn.finish_activity(stop);
                        }
                    }
                    Some(_) => {}
                    None => {
                        return Err(AcpDriverError::InvalidPayload {
                            context: "ACP v2 状态更新缺少状态",
                        });
                    }
                }
                return Ok(None);
            }
            Some("state_update")
                if scope_sub.is_some() && self.route.generation == AcpProtocolGeneration::V2 =>
            {
                return Ok(None);
            }
            Some("user_message" | "user_message_chunk") => {
                if is_root && let Some(turn) = turn {
                    turn.record_message(update)?;
                }
                return Ok(None);
            }
            Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => {
                tracing::debug!("acp_tool_update");
            }
            _ => {}
        }
        Ok(translate_acp_update(
            update,
            kind,
            scope_sub,
            &mut self.seq_counter,
        ))
    }

    fn map_standard_subagent(&mut self, parent: &str, update: &Value) -> MappedEvents {
        let Some(child) = non_empty_trimmed(update.get("sessionId")) else {
            return [None, None];
        };
        if !self.route.owns_standard_child(child, parent) {
            return [None, None];
        }
        let state = &update["state"];
        let stop = (state["state"].as_str() == Some("idle"))
            .then(|| state["stopReason"].as_str().map(v2_stop_reason))
            .flatten();
        let status = match (state["state"].as_str(), stop) {
            (_, Some("end_turn")) => Some(SubagentStatus::Completed),
            (_, Some("cancelled")) => Some(SubagentStatus::Cancelled),
            (_, Some("unknown")) => Some(SubagentStatus::Unknown),
            (_, Some(_)) => Some(SubagentStatus::Failed),
            (Some("running" | "requires_action"), _) => Some(SubagentStatus::Running),
            _ => None,
        };
        let known = self.standard_subagents.get(child);
        let title = non_empty_trimmed(update.get("title")).map(redact_sensitive_text);
        let status = status
            .or_else(|| known.map(|child| child.status))
            .unwrap_or(SubagentStatus::Running);
        let status_changed = known.is_none_or(|child| child.status != status);
        if !status_changed
            && title
                .as_ref()
                .is_none_or(|title| known.is_some_and(|child| child.title == *title))
        {
            return [None, None];
        }
        let title = title
            .or_else(|| known.map(|child| child.title.clone()))
            .unwrap_or_else(|| "Subagent".to_owned());
        self.standard_subagents.insert(
            child.to_owned(),
            StandardSubagent {
                title: title.clone(),
                status,
            },
        );
        let delegation = HarnessStreamEvent::SubagentDelegated {
            delegation_id: format!("acp-subagent:{child}"),
            subagent_session_id: child.to_owned(),
            parent_session_id: parent.to_owned(),
            parent_tool_call_id: None,
            title,
            status,
        };
        let terminal = stop.filter(|_| status_changed).map(|stop_reason| {
            HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id: child.to_owned(),
                stop_reason: stop_reason.to_owned(),
            }
        });
        [Some(delegation), terminal]
    }
}

#[cfg(test)]
mod tests {
    use super::super::dialect::tests::update_event;
    use super::*;
    use crate::harness_adapter::HarnessRegistryConfig;
    use std::ffi::OsString;
    use std::future::{pending, ready};

    #[tokio::test]
    async fn turn_control_acp_prioritizes_updates_then_grace_then_v1_response() {
        let (updates, mut rx) = mpsc::channel(1);
        let grace = || ready(TurnWaitSignal::CancelExpired(soft_cancel_timeout("test")));
        updates
            .try_send(update_event(
                "root",
                r#"{"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}"#,
            ))
            .expect("queue v2 idle");

        // Both active v2 and foreground drain poll this same activity selector first.
        assert!(matches!(
            next_acp_activity(&mut rx, grace()).await,
            AcpActivity::Update(Some(update)) if update.session_id == "root"
        ));

        let terminal = AcpPromptResponse::Finished(
            serde_json::from_str(r#"{"stopReason":"end_turn"}"#).expect("v1 terminal response"),
        );
        let response = ready(Ok(terminal));
        tokio::pin!(response);
        assert!(matches!(
            next_acp_turn_input(
                next_acp_activity(&mut rx, grace()),
                response.as_mut(),
                true,
                pending(),
            )
            .await,
            AcpTurnInput::Activity(AcpActivity::Control(TurnWaitSignal::CancelExpired(_)))
        ));
        assert!(matches!(
            next_acp_turn_input(
                next_acp_activity(&mut rx, pending()), response.as_mut(), true, ready(()),
            ).await,
            AcpTurnInput::PromptResponse(Ok(AcpPromptResponse::Finished(outcome)))
                if outcome.stop_reason == "end_turn"
        ));
        drop(updates);
        assert!(matches!(
            next_acp_activity(&mut rx, grace()).await,
            AcpActivity::Update(None)
        ));
    }

    #[tokio::test]
    async fn turn_control_acp_publication_is_visible_to_late_subscribers() {
        let route = NativeSessionRoute::new("root".to_owned(), AcpProtocolGeneration::V2, true);
        route.observe_delegation(&update_event(
            "root",
            r#"{"sessionUpdate":"subagent_update","sessionId":"child","state":{"state":"running"}}"#,
        ));
        let (tx, mut rx) = mpsc::channel(1);
        let delegated = |child: &str| HarnessStreamEvent::SubagentDelegated {
            delegation_id: "delegation".to_owned(),
            subagent_session_id: child.to_owned(),
            parent_session_id: "root".to_owned(),
            parent_tool_call_id: None,
            title: "child".to_owned(),
            status: SubagentStatus::Running,
        };
        assert!(route.send_event(&tx, delegated("child")).await);
        assert!(matches!(
            rx.try_recv(),
            Ok(HarnessStreamEvent::SubagentDelegated { subagent_session_id, .. })
                if subagent_session_id == "child"
        ));
        assert!(
            *route
                .subagent_publication("child")
                .expect("registered child")
                .borrow()
        );

        route.observe_delegation(&update_event(
            "root",
            r#"{"sessionUpdate":"subagent_update","sessionId":"other","state":{"state":"running"}}"#,
        ));
        drop(rx);
        assert!(!route.send_event(&tx, delegated("other")).await);
        assert!(
            !*route
                .subagent_publication("other")
                .expect("registered child")
                .borrow()
        );
    }

    #[test]
    fn agy_registry_priority_and_unbounded_subagent_delegation() {
        let cfg = HarnessRegistryConfig::from_lookup(|k| match k {
            "AURIGA_AGY_ACP_CMD" => Some("/opt/google/agy".to_owned()),
            _ => None,
        })
        .expect("driver catalog");
        let spec = cfg.get("agy").expect("agy registered");
        assert_eq!(spec.program, PathBuf::from("/opt/google/agy"));
        assert_eq!(spec.args, vec![OsString::from("acp")]);

        let cfg_custom_args = HarnessRegistryConfig::from_lookup(|k| match k {
            "AURIGA_AGY_ACP_CMD" => Some("/opt/google/agy".to_owned()),
            "AURIGA_AGY_ACP_ARGS" => Some("--flag1 --flag2".to_owned()),
            _ => None,
        })
        .expect("driver catalog");
        assert_eq!(
            cfg_custom_args.get("agy").expect("agy").args,
            vec![OsString::from("--flag1"), OsString::from("--flag2")]
        );

        // 清退深度与速率拦截后，超过第 3 层的合法嵌套与超过 16 次突发委派均全部放行。
        let route = NativeSessionRoute::new("root-1".to_owned(), AcpProtocolGeneration::V2, true);
        route.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d1","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d1",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d2","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d2",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d3","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d3",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d4-nested","state":{"state":"running"}}"#,
        ));
        assert!(route.owns_subagent("sub-d1"));
        assert!(route.owns_subagent("sub-d2"));
        assert!(route.owns_subagent("sub-d3"));
        assert!(
            route.owns_subagent("sub-d4-nested"),
            "超过第 3 层的合法嵌套子代理委派应直接放行"
        );

        for idx in 4..=20 {
            let payload = format!(
                r#"{{"sessionUpdate":"subagent_update","sessionId":"sub-burst-{idx}","state":{{"state":"running"}}}}"#
            );
            route.observe_delegation(&update_event("root-1", &payload));
            assert!(
                route.owns_subagent(&format!("sub-burst-{idx}")),
                "第 {idx} 次合法突发子代理委派应当无拦截放行"
            );
        }
    }
}
