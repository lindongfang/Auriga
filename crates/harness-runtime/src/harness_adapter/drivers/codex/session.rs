//! Codex 复用路由会话泵、子 Agent 路由登记与 `HarnessSessionHandle` 实现。

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::model::{
    BoxFuture, HarnessConnectionHealth, HarnessFileDiffItem, HarnessSessionHandle,
    HarnessStreamEvent, OpenedHarnessSession, SessionConfigApplyError, SessionOptionPatch,
    TurnPromptOptions,
};
use crate::model::{
    DeltaMergeMode, DriverError as DriverFault, FileDiffChangeKind, HarnessCapabilities,
    ReviewTarget, SubagentStatus, TimelineItemKind,
};
use auriga_harness_protocol::{
    CodexReviewTarget, CodexRoutedNotification, CodexSandboxPolicy, CodexServerNotification,
    CodexThreadItem, CodexThreadRouteHandle, CodexTurnStatus, CollabAgentState, CollabAgentStatus,
    DriverError as ProtocolError, DriverErrorHint, ReviewStartParams, ThreadRevertParams,
    ThreadUnsubscribeParams, TurnInterruptParams, sanitize_turn_error_message,
};
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::kernel::approvals::ReverseRequests;
use crate::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, BlobPromptBudget, StagedAttachmentCleanup, StagedAttachmentManager,
};
use crate::harness_adapter::kernel::config::checked_error;
use crate::harness_adapter::kernel::lifecycle::PumpFailure;
use crate::harness_adapter::kernel::subagents::SubagentRegistry;
use crate::harness_adapter::kernel::turn_wait::{
    ActiveTurnWatchdog, TurnWaitSignal, TurnWaitSignals,
};
use crate::harness_adapter::spi::DriverRuntimeConfig;
use crate::harness_guardrails::map_error_hint_to_category;

use super::approvals::{
    map_codex_driver_error, map_codex_driver_error_to_pump, map_codex_patch_change,
    map_codex_token_usage, map_codex_turn_plan, map_review_target_to_codex,
};
use super::attachments::{CodexTurnInputs, build_checked, start_params, steer_params};
use super::config_toml::{resolve_codex_turn_policy, validate_codex_config_model};
use super::daemon::{
    DEFAULT_UNSUBSCRIBE_TIMEOUT, DaemonOpLease, SharedCodexDaemon, SharedDaemonInstance,
    encode_codex_native_id,
};

#[derive(Clone)]
pub(crate) struct NativeThreadRoute {
    pub(crate) raw_root_id: String,
    pub(crate) prefixed_root_id: String,
    pub(crate) reverse_requests: Arc<ReverseRequests>,
    subagents: SubagentRegistry<Arc<AtomicBool>>,
}

impl NativeThreadRoute {
    pub(crate) fn new(raw_root_id: String) -> Self {
        let prefixed_root_id = encode_codex_native_id(&raw_root_id);
        Self {
            raw_root_id,
            prefixed_root_id,
            reverse_requests: Arc::default(),
            subagents: SubagentRegistry::new(),
        }
    }

    pub(crate) fn owns_subagent(&self, thread_id: &str) -> bool {
        self.subagents.contains(thread_id.trim())
    }

    pub(crate) fn owns_thread(&self, thread_id: Option<&str>) -> bool {
        let Some(id) = thread_id else {
            return false;
        };
        id.trim() == self.raw_root_id || self.owns_subagent(id)
    }

    pub(crate) fn subagent_publication(&self, thread_id: &str) -> Option<watch::Receiver<bool>> {
        self.subagents.publication_receiver(thread_id.trim())
    }

    #[cfg(test)]
    pub(crate) fn subagent_publisher(&self, thread_id: &str) -> Option<watch::Sender<bool>> {
        self.subagents.publication_sender(thread_id.trim())
    }

    async fn send_event(
        &self,
        events: &mpsc::Sender<HarnessStreamEvent>,
        stop: &CancellationToken,
        event: HarnessStreamEvent,
    ) -> bool {
        self.subagents
            .publish_event(event, async |event| {
                // 控制面停机时可能保留接收端并等待泵退出。可写时仍投递，满队列则允许停机打断。
                tokio::select! {
                    biased;
                    result = events.send(event) => result.is_ok(),
                    () = stop.cancelled() => false,
                }
            })
            .await
    }

    pub(crate) fn try_mark_terminal_sent(&self, thread_id: &str) -> bool {
        self.subagents
            .inspect_meta(thread_id.trim(), |sent| !sent.swap(true, Ordering::AcqRel))
            .unwrap_or(false)
    }

    // 只为分流器确认的线程准备发布信号。重复帧复用同一发布状态和终态标记。
    pub(crate) fn prepare_publications(&self, confirmed: &[String]) {
        for child in confirmed {
            let _ = self.subagents.insert_if_absent_with_guard(
                child.clone(),
                |_| true,
                || Arc::new(AtomicBool::new(false)),
            );
        }
    }

    // 主线程通知按原生执行标识隔离。子线程拥有自己的回合，仍走已有线程归属与发布栅栏。
    fn stale_root_notification(&self, notif: &CodexServerNotification, expected: &str) -> bool {
        use CodexServerNotification as N;
        if expected.is_empty()
            || notif.thread_id().map(str::trim) != Some(self.raw_root_id.as_str())
        {
            return false;
        }
        let actual = match notif {
            N::TurnStarted { turn, .. } | N::TurnCompleted { turn, .. } => &turn.id,
            N::ItemStarted { turn_id, .. }
            | N::ItemCompleted { turn_id, .. }
            | N::AgentMessageDelta { turn_id, .. }
            | N::PlanDelta { turn_id, .. }
            | N::ReasoningTextDelta { turn_id, .. }
            | N::ReasoningSummaryTextDelta { turn_id, .. }
            | N::CommandExecutionOutputDelta { turn_id, .. }
            | N::FileChangeOutputDelta { turn_id, .. }
            | N::FileChangePatchUpdated { turn_id, .. }
            | N::TurnDiffUpdated { turn_id, .. }
            | N::TurnPlanUpdated { turn_id, .. }
            | N::ThreadTokenUsageUpdated { turn_id, .. }
            | N::Error { turn_id, .. } => turn_id,
            N::ThreadReverted { .. } | N::ServerRequestResolved { .. } | N::Unknown { .. } => {
                return false;
            }
        };
        !actual.is_empty() && actual != expected
    }
}

#[derive(Clone, Default, Eq, PartialEq)]
pub(crate) enum PromptSubmission {
    #[default]
    Idle,
    Submitting,
    Cancelled,
}

pub(crate) enum TurnLaunchKind {
    Prompt {
        inputs: Vec<Box<RawValue>>,
        effort: Option<String>,
        staged_local_images: Vec<PathBuf>,
    },
    Review {
        target: CodexReviewTarget,
    },
}

pub(crate) struct QueuedTurnRequest {
    launch: TurnLaunchKind,
    ack: oneshot::Sender<Result<String, DriverFault>>,
}

enum LaunchError {
    RejectedBeforeSend,
    Native(ProtocolError),
}

#[derive(Clone, Default)]
pub(crate) struct CodexSessionRuntimeConfig {
    model: Option<String>,
    permission_mode: Option<String>,
}

struct ActiveTurn {
    id: String,
    staged_images: Vec<PathBuf>,
}

pub(crate) struct CodexSessionPump {
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route: NativeThreadRoute,
    route_handle: Arc<CodexThreadRouteHandle>,
    notif_rx: mpsc::Receiver<CodexRoutedNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    stop: CancellationToken,
    pending_permissions_rx: watch::Receiver<usize>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn: Arc<Mutex<Option<ActiveTurn>>>,
    soft_cancel_rx: watch::Receiver<u64>,
    soft_cancel_baseline: u64,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    skip_unsubscribe: Arc<AtomicBool>,
    attachment_cleanup: Arc<StagedAttachmentCleanup>,
    max_frame_bytes: usize,
    item_kinds: HashMap<String, TimelineItemKind>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
}

pub(crate) struct CodexHarnessSessionHandle {
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route_handle: Arc<CodexThreadRouteHandle>,
    raw_root_id: String,
    root_session_id: Option<String>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    attachment_cleanup: Arc<StagedAttachmentCleanup>,
    prompts: mpsc::Sender<QueuedTurnRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn: Arc<Mutex<Option<ActiveTurn>>>,
    soft_cancel_tx: watch::Sender<u64>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<()>>>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
    request_timeout: Duration,
    skip_unsubscribe: Arc<AtomicBool>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn wrap_opened_codex_session(
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route: NativeThreadRoute,
    route_handle: CodexThreadRouteHandle,
    notif_rx: mpsc::Receiver<CodexRoutedNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
    root_session_id: Option<String>,
    harness_id: &str,
    runtime: DriverRuntimeConfig,
    session_capabilities: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    initial_permission_mode: Option<String>,
) -> OpenedHarnessSession {
    let raw_root_id = route.raw_root_id.clone();
    let prefixed_id = route.prefixed_root_id.clone();
    let route_handle = Arc::new(route_handle);
    // 严格通过每会话独立路由句柄订阅挂起审批/提问计数，确保多会话看门狗隔离。
    let pending_permissions_rx = route_handle.subscribe_pending_approvals();
    let (prompts_tx, prompts_rx) = mpsc::channel(8);
    let stop = CancellationToken::new();
    let submission = Arc::new(Mutex::new(PromptSubmission::Idle));
    let active_turn = Arc::new(Mutex::new(None));
    let (soft_cancel_tx, soft_cancel_rx) = watch::channel(0_u64);
    let attachment_cleanup = Arc::new(StagedAttachmentCleanup::new(
        StagedAttachmentManager::for_staging_base(runtime.staging_base.as_deref(), harness_id)
            .in_scope(Arc::clone(&runtime.registry)),
        runtime.staged_attachment_cleanup_delay,
    ));
    let runtime_config = Arc::new(Mutex::new(CodexSessionRuntimeConfig::default()));
    let skip_unsubscribe = Arc::new(AtomicBool::new(false));

    let mut pump = CodexSessionPump {
        daemon: Arc::clone(&daemon),
        instance: Arc::clone(&instance),
        route,
        route_handle: Arc::clone(&route_handle),
        notif_rx,
        events_tx,
        stop: stop.clone(),
        pending_permissions_rx,
        submission: Arc::clone(&submission),
        active_turn: Arc::clone(&active_turn),
        soft_cancel_rx,
        soft_cancel_baseline: 0,
        turn_idle_timeout: runtime.turn_idle_timeout,
        approval_timeout: runtime.approval_timeout,
        soft_cancel_grace_timeout: runtime.soft_cancel_grace_timeout,
        skip_unsubscribe: Arc::clone(&skip_unsubscribe),
        attachment_cleanup: Arc::clone(&attachment_cleanup),
        max_frame_bytes: runtime.attachment_budget.max_outgoing_frame_bytes,
        item_kinds: HashMap::new(),
        runtime_config: Arc::clone(&runtime_config),
    };
    let pump_task = tokio::spawn(async move {
        pump.run(prompts_rx).await;
    });

    OpenedHarnessSession {
        native_session_id: Some(prefixed_id),
        handle: Arc::new(CodexHarnessSessionHandle {
            daemon,
            instance,
            route_handle,
            raw_root_id,
            root_session_id,
            attachment_guard: runtime.attachment_guard,
            attachment_budget: runtime.attachment_budget,
            attachment_cleanup,
            prompts: prompts_tx,
            submission,
            active_turn,
            soft_cancel_tx,
            stop,
            pump_task: Mutex::new(Some(pump_task)),
            runtime_config,
            request_timeout: runtime.request_timeout,
            skip_unsubscribe,
        }),
        events: events_rx,
        session_capabilities,
        initial_model,
        initial_permission_mode,
        initial_session_options: BTreeMap::new(),
    }
}

pub(crate) enum ThreadScope {
    Root,
    Subagent(String),
    External,
}

impl ThreadScope {
    fn into_subagent_id_opt(self) -> Option<String> {
        match self {
            Self::Root | Self::External => None,
            Self::Subagent(id) => Some(id),
        }
    }
}

pub(crate) fn is_slot_overflow_isolation_error(err: &ProtocolError) -> bool {
    matches!(
        err,
        ProtocolError::TransportClosed {
            stderr_summary: Some(summary),
            ..
        } if summary.contains("缓冲区溢出")
    )
}

fn public_block(
    id: &str,
    subagent_session_id: Option<String>,
    source: auriga_harness_api::ReasoningSource,
    index: Option<u32>,
    text: &str,
    is_complete: bool,
) -> HarnessStreamEvent {
    use auriga_harness_api::{DisplayFacts, ReasoningSource};
    let label = match source {
        ReasoningSource::Summary => "summary",
        ReasoningSource::Text => "text",
        ReasoningSource::Unknown => "unknown",
    };
    HarnessStreamEvent::Delta {
        background: false,
        display: Some(Box::new(DisplayFacts {
            reasoning_source: Some(source),
            block_index: index,
            ..Default::default()
        })),
        item_key: format!("reasoning:{label}:{}:{id}", index.unwrap_or(0)),
        subagent_session_id,
        kind: TimelineItemKind::ReasoningBlock,
        is_complete,
        merge_mode: if is_complete && !text.is_empty() {
            DeltaMergeMode::Replace
        } else {
            DeltaMergeMode::Append
        },
        text_delta: (!text.is_empty()).then(|| text.to_owned()),
    }
}

fn project_public_blocks(
    out: &mut Vec<HarnessStreamEvent>,
    id: &str,
    scope: Option<&str>,
    summary: &[String],
    content: &[String],
    is_complete: bool,
) {
    use auriga_harness_api::ReasoningSource;
    for (source, blocks) in [
        (ReasoningSource::Summary, summary),
        (ReasoningSource::Text, content),
    ] {
        for (index, text) in blocks.iter().enumerate() {
            out.push(public_block(
                id,
                scope.map(str::to_owned),
                source,
                u32::try_from(index).ok(),
                text,
                is_complete,
            ));
        }
    }
}

enum CodexTurnInput<T> {
    Stop,
    Notification(Option<T>),
    Control(TurnWaitSignal<PumpFailure>),
    IdleDeadline,
}

async fn next_codex_turn_input<T>(
    stop: &CancellationToken,
    notifications: &mut mpsc::Receiver<T>,
    control: impl Future<Output = TurnWaitSignal<PumpFailure>>,
    idle: impl Future<Output = ()>,
) -> CodexTurnInput<T> {
    tokio::select! {
        biased;
        () = stop.cancelled() => CodexTurnInput::Stop,
        notification = notifications.recv() => CodexTurnInput::Notification(notification),
        signal = control => CodexTurnInput::Control(signal),
        () = idle => CodexTurnInput::IdleDeadline,
    }
}

impl CodexSessionPump {
    fn current_transport_error(&self) -> ProtocolError {
        self.route_handle
            .transport_error()
            .unwrap_or_else(|| self.instance.client.transport_error())
    }

    fn retire_instance_unless_slot_overflow(&self, err: &ProtocolError) {
        if !is_slot_overflow_isolation_error(err) {
            self.daemon.retire_dead_instance(&self.instance);
        }
    }

    async fn run(&mut self, mut prompts: mpsc::Receiver<QueuedTurnRequest>) {
        let stop = self.stop.clone();
        let outcome = self.pump_loop(&mut prompts, &stop).await;
        prompts.close();
        // 只注销本路由并排空其回执，保留共享守护连接。
        self.route_handle.unregister();
        tokio::join!(
            self.route.reverse_requests.drain(&stop),
            self.attachment_cleanup.shutdown()
        );
        if let Err(err) = outcome {
            let _ = self
                .send_event(HarnessStreamEvent::Failed {
                    category: err.category,
                    message: err.message,
                })
                .await;
        }
    }

    async fn pump_loop(
        &mut self,
        prompts: &mut mpsc::Receiver<QueuedTurnRequest>,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => return Ok(()),
                notif = self.notif_rx.recv() => {
                    let Some(notif) = notif else {
                        // 空闲态共享守护崩溃或通道关闭：标记坏实例退役（非单槽慢消费溢出时），
                        // 不发 HarnessStreamEvent::Failed，保持空闲无感静默以便下次发消息透明 resume。
                        self.skip_unsubscribe.store(true, Ordering::Release);
                        let err = self.current_transport_error();
                        self.retire_instance_unless_slot_overflow(&err);
                        return Ok(());
                    };
                    self.forward_idle_notification(&notif).await?;
                }
                req = prompts.recv() => match req {
                    Some(req) => self.run_turn(req, stop).await?,
                    None => return Ok(()),
                }
            }
        }
    }

    async fn forward_idle_notification(
        &mut self,
        notif: &CodexRoutedNotification,
    ) -> Result<(), PumpFailure> {
        if !self.route_handle.matches_notification(notif) {
            return Ok(());
        }
        let mapped = self.map_notification(notif);
        for event in mapped {
            if !self.send_event(event).await {
                return Ok(());
            }
        }
        Ok(())
    }

    /// 读取当前会话的运行时模型与受控沙箱策略快照，映射为 Codex `turn/start` 参数（不隐式覆盖 `approvalPolicy`）。
    fn snapshot_turn_runtime_config(&self) -> (Option<String>, Option<CodexSandboxPolicy>) {
        let guard = self.runtime_config.lock().ok();
        let model = guard.as_ref().and_then(|g| g.model.clone());
        let sandbox_policy = guard
            .as_ref()
            .and_then(|g| g.permission_mode.as_deref())
            .and_then(resolve_codex_turn_policy);
        (model, sandbox_policy)
    }

    async fn launch_turn(&self, launch: TurnLaunchKind) -> Result<String, LaunchError> {
        match launch {
            TurnLaunchKind::Prompt { inputs, effort, .. } => {
                let mut params = start_params(self.route.raw_root_id.clone(), inputs);
                (params.model, params.sandbox_policy) = self.snapshot_turn_runtime_config();
                params.effort = effort;
                params
                    .budgeted_frame_len(self.max_frame_bytes)
                    .map_err(|_| LaunchError::RejectedBeforeSend)?;
                self.instance
                    .client
                    .turn_start(&params)
                    .await
                    .map(|started| started.turn.id)
                    .map_err(LaunchError::Native)
            }
            TurnLaunchKind::Review { target } => self
                .instance
                .client
                .review_start(&ReviewStartParams {
                    thread_id: self.route.raw_root_id.clone(),
                    target,
                    delivery: Some("inline".to_owned()),
                    extra: BTreeMap::new(),
                })
                .await
                .map(|started| started.turn.id)
                .map_err(LaunchError::Native),
        }
    }

    fn begin_submission(&self) -> bool {
        if let Ok(mut guard) = self.submission.lock() {
            if *guard == PromptSubmission::Cancelled {
                *guard = PromptSubmission::Idle;
                return false;
            }
            *guard = PromptSubmission::Submitting;
        }
        true
    }

    async fn run_turn(
        &mut self,
        mut req: QueuedTurnRequest,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let pre_cancelled = !self.begin_submission();
        let staged_images = match &mut req.launch {
            TurnLaunchKind::Prompt {
                staged_local_images,
                ..
            } => std::mem::take(staged_local_images),
            TurnLaunchKind::Review { .. } => Vec::new(),
        };
        if pre_cancelled {
            self.attachment_cleanup.schedule_turn(staged_images);
            let _ = req.ack.send(Ok(String::new()));
            let _ = self
                .send_event(HarnessStreamEvent::TurnFinished {
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            return Ok(());
        }

        let start_res = self.launch_turn(req.launch).await;

        let started_turn_id = match start_res {
            Ok(turn_id) => turn_id,
            Err(failure) => {
                if let Ok(mut guard) = self.submission.lock() {
                    *guard = PromptSubmission::Idle;
                }
                let LaunchError::Native(err) = failure else {
                    // 目标请求未进入连接，无待确认的回合或副本，继续处理下一条。
                    self.attachment_cleanup.discard(staged_images).await;
                    let _ = req.ack.send(Err(DriverFault::InvalidRequest));
                    return Ok(());
                };
                self.attachment_cleanup.schedule_turn(staged_images);
                if matches!(err, ProtocolError::TransportClosed { .. }) {
                    self.skip_unsubscribe.store(true, Ordering::Release);
                    self.daemon.retire_dead_instance(&self.instance);
                }
                let cat = map_codex_driver_error(&err);
                let _ = req.ack.send(Err(cat));
                return Err(map_codex_driver_error_to_pump(&err));
            }
        };

        let cancelled_during_start = {
            let mut submission = self
                .submission
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut active_turn = self
                .active_turn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *active_turn = Some(ActiveTurn {
                id: started_turn_id.clone(),
                staged_images,
            });
            std::mem::replace(&mut *submission, PromptSubmission::Idle)
                == PromptSubmission::Cancelled
        };
        if !started_turn_id.trim().is_empty() {
            let _ = self
                .send_event(HarnessStreamEvent::TurnStarted {
                    native_turn_id: started_turn_id.clone(),
                })
                .await;
        }
        let _ = req.ack.send(Ok(started_turn_id.clone()));
        if cancelled_during_start {
            let _ = self
                .instance
                .client
                .turn_interrupt_nonblocking(&TurnInterruptParams {
                    thread_id: self.route.raw_root_id.clone(),
                    turn_id: started_turn_id.clone(),
                    extra: BTreeMap::new(),
                });
        }

        let turn_outcome = self.await_turn(stop, &started_turn_id).await;
        let finished_turn = self
            .active_turn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(turn) = finished_turn {
            self.attachment_cleanup.schedule_turn(turn.staged_images);
        }
        let stop_reason = turn_outcome?;
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let _ = self
            .send_event(HarnessStreamEvent::TurnFinished { stop_reason })
            .await;
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    async fn await_turn(
        &mut self,
        stop: &CancellationToken,
        expected_turn_id: &str,
    ) -> Result<String, PumpFailure> {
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
            let input = next_codex_turn_input(
                stop,
                &mut self.notif_rx,
                signals.next(
                    &mut self.pending_permissions_rx,
                    &mut self.soft_cancel_rx,
                    || {
                        // 单会话超期只注销本地路由，守护进程仍服务其他会话。
                        self.skip_unsubscribe.store(true, Ordering::Release);
                        self.route_handle.unregister();
                        map_codex_driver_error_to_pump(&ProtocolError::Timeout {
                            operation: "Codex App Server 单会话软取消宽限期超时，已注销该会话路由",
                        })
                    },
                ),
                watchdog.wait(),
            )
            .await;
            match input {
                CodexTurnInput::Stop => {
                    return Err(PumpFailure {
                        category: DriverFault::InternalUnavailable,
                        message: "Codex 会话已关闭".to_owned(),
                    });
                }
                CodexTurnInput::Notification(notif) => {
                    let Some(routed) = notif else {
                        self.skip_unsubscribe.store(true, Ordering::Release);
                        let err = self.current_transport_error();
                        self.retire_instance_unless_slot_overflow(&err);
                        return Err(map_codex_driver_error_to_pump(&err));
                    };
                    if !self.route_handle.matches_notification(&routed) {
                        continue;
                    }
                    let notif = routed.notification();
                    let owned = self.route.owns_thread(notif.thread_id());
                    if owned
                        && !watchdog
                            .activity(async |event| self.send_event(event).await)
                            .await
                    {
                        return Err(PumpFailure {
                            category: DriverFault::InternalUnavailable,
                            message: "控制面事件通道已关闭".to_owned(),
                        });
                    }

                    if self.route.stale_root_notification(notif, expected_turn_id) {
                        continue;
                    }
                    // 优先向控制面交付增量，再裁决终态。
                    let mapped = self.map_notification(&routed);
                    for event in mapped {
                        if !self.send_event(event).await {
                            return Err(PumpFailure {
                                category: DriverFault::InternalUnavailable,
                                message: "控制面事件通道已关闭".to_owned(),
                            });
                        }
                    }

                    if let CodexServerNotification::TurnCompleted { thread_id, turn } = notif
                        && thread_id.trim() == self.route.raw_root_id
                        && turn.id == expected_turn_id
                    {
                        match turn.status {
                            CodexTurnStatus::Completed | CodexTurnStatus::Unknown => {
                                return Ok("end_turn".to_owned());
                            }
                            CodexTurnStatus::Interrupted => return Ok("cancelled".to_owned()),
                            CodexTurnStatus::Failed => {
                                let (hint, msg) = turn.error.as_ref().map_or(
                                    (DriverErrorHint::None, "Codex 回合执行失败"),
                                    sanitize_turn_error_message,
                                );
                                return Err(PumpFailure {
                                    category: map_error_hint_to_category(hint)
                                        .unwrap_or(DriverFault::InternalUnavailable),
                                    message: msg.to_owned(),
                                });
                            }
                            CodexTurnStatus::InProgress => {}
                        }
                    }
                    if let CodexServerNotification::Error {
                        thread_id,
                        turn_id,
                        will_retry: false,
                        error,
                    } = notif
                        && thread_id.trim() == self.route.raw_root_id
                        && turn_id == expected_turn_id
                    {
                        let (hint, msg) = sanitize_turn_error_message(error);
                        return Err(PumpFailure {
                            category: map_error_hint_to_category(hint)
                                .unwrap_or(DriverFault::InternalUnavailable),
                            message: msg.to_owned(),
                        });
                    }
                }
                CodexTurnInput::Control(TurnWaitSignal::PendingInteractions(count)) => {
                    if !watchdog
                        .pending_interactions(count, async |event| self.send_event(event).await)
                        .await
                    {
                        return Err(PumpFailure {
                            category: DriverFault::InternalUnavailable,
                            message: "控制面事件通道已关闭".to_owned(),
                        });
                    }
                }
                CodexTurnInput::Control(TurnWaitSignal::WatchChanged) => {}
                CodexTurnInput::Control(TurnWaitSignal::CancelExpired(failure)) => {
                    return Err(failure);
                }
                CodexTurnInput::IdleDeadline => {
                    if !watchdog
                        .emit_deadline("codex_turn_idle_warning_emitted", async |event| {
                            self.send_event(event).await
                        })
                        .await
                        .map_err(|err| map_codex_driver_error_to_pump(&err))?
                    {
                        return Err(PumpFailure {
                            category: DriverFault::InternalUnavailable,
                            message: "控制面事件通道已关闭".to_owned(),
                        });
                    }
                }
            }
        }
    }

    async fn send_event(&self, event: HarnessStreamEvent) -> bool {
        self.route
            .send_event(&self.events_tx, &self.stop, event)
            .await
    }

    fn thread_scope_for(&self, thread_id: &str) -> ThreadScope {
        let thread_id = thread_id.trim();
        if thread_id == self.route.raw_root_id {
            ThreadScope::Root
        } else if self.route.owns_subagent(thread_id) {
            ThreadScope::Subagent(thread_id.to_owned())
        } else {
            ThreadScope::External
        }
    }

    #[allow(clippy::too_many_lines)]
    fn map_notification(&mut self, routed: &CodexRoutedNotification) -> Vec<HarnessStreamEvent> {
        let notif = routed.notification();
        let mut out = Vec::new();
        match notif {
            CodexServerNotification::ItemStarted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    routed.confirmed_receivers().unwrap_or_default(),
                    scope.into_subagent_id_opt(),
                    item,
                    false,
                    &mut out,
                );
            }
            CodexServerNotification::ItemCompleted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    routed.confirmed_receivers().unwrap_or_default(),
                    scope.into_subagent_id_opt(),
                    item,
                    true,
                    &mut out,
                );
            }
            CodexServerNotification::AgentMessageDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    out.push(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: item_id.clone(),
                        subagent_session_id: scope.into_subagent_id_opt(),
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::ReasoningTextDelta {
                thread_id,
                item_id,
                delta,
                block_index,
                ..
            }
            | CodexServerNotification::ReasoningSummaryTextDelta {
                thread_id,
                item_id,
                delta,
                block_index,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let source =
                        if matches!(notif, CodexServerNotification::ReasoningTextDelta { .. }) {
                            auriga_harness_api::ReasoningSource::Text
                        } else {
                            auriga_harness_api::ReasoningSource::Summary
                        };
                    out.push(public_block(
                        item_id,
                        scope.into_subagent_id_opt(),
                        source,
                        *block_index,
                        delta,
                        false,
                    ));
                }
            }
            CodexServerNotification::PlanDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::CommandExecutionOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::FileChangeOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let sub_scope = scope.into_subagent_id_opt();
                    let kind = self
                        .item_kinds
                        .get(item_id)
                        .copied()
                        .unwrap_or(TimelineItemKind::ToolCall);
                    out.push(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: item_id.clone(),
                        subagent_session_id: sub_scope,
                        kind,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::TurnCompleted { thread_id, turn }
                if thread_id.trim() != self.route.raw_root_id
                    && self.route.owns_subagent(thread_id)
                    && turn.status != CodexTurnStatus::InProgress
                    && self.route.try_mark_terminal_sent(thread_id) =>
            {
                let stop_reason = match turn.status {
                    CodexTurnStatus::Interrupted => "cancelled",
                    CodexTurnStatus::Failed => "error",
                    _ => "end_turn",
                };
                out.push(HarnessStreamEvent::SubagentTurnFinished {
                    subagent_session_id: thread_id.trim().to_owned(),
                    stop_reason: stop_reason.to_owned(),
                });
            }
            CodexServerNotification::TurnStarted { thread_id, turn } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root)
                    && !turn.id.trim().is_empty()
                {
                    out.push(HarnessStreamEvent::TurnStarted {
                        native_turn_id: turn.id.clone(),
                    });
                }
            }
            CodexServerNotification::TurnDiffUpdated {
                thread_id, diff, ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: "turn-diff".to_owned(),
                        item_id: "turn-diff".to_owned(),
                        files: vec![HarnessFileDiffItem {
                            path: String::new(),
                            kind: FileDiffChangeKind::Update,
                            move_path: None,
                            diff: diff.clone(),
                        }],
                        is_complete: false,
                    });
                }
            }
            CodexServerNotification::FileChangePatchUpdated {
                thread_id,
                item_id,
                changes,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    let files = changes.iter().map(map_codex_patch_change).collect();
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: format!("diff:{item_id}"),
                        item_id: item_id.clone(),
                        files,
                        is_complete: true,
                    });
                }
            }
            CodexServerNotification::ThreadTokenUsageUpdated {
                thread_id,
                token_usage,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::TurnUsage {
                        usage: map_codex_token_usage(token_usage),
                    });
                }
            }
            CodexServerNotification::TurnPlanUpdated {
                thread_id,
                explanation,
                plan,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let payload = map_codex_turn_plan(explanation.as_deref(), plan);
                    tracing::debug!(
                        item_count = payload.items.len(),
                        has_title = payload.title.is_some(),
                        "codex_turn_plan_mapped"
                    );
                    out.push(HarnessStreamEvent::PlanChecklist {
                        subagent_session_id: scope.into_subagent_id_opt(),
                        payload,
                    });
                }
            }
            CodexServerNotification::TurnCompleted { .. }
            | CodexServerNotification::ThreadReverted { .. }
            | CodexServerNotification::ServerRequestResolved { .. }
            | CodexServerNotification::Error { .. }
            | CodexServerNotification::Unknown { .. } => {}
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn project_item(
        &mut self,
        confirmed: &[String],
        sub_scope: Option<String>,
        item: &CodexThreadItem,
        is_complete: bool,
        out: &mut Vec<HarnessStreamEvent>,
    ) {
        match item {
            CodexThreadItem::CollabAgentToolCall {
                id,
                prompt,
                agents_states,
                ..
            } => {
                let parent = sub_scope.as_ref().unwrap_or(&self.route.prefixed_root_id);
                let aliases = missing_collab_states(confirmed, agents_states);
                for child in confirmed {
                    let status = agents_states
                        .get(child)
                        .map(|state| state.status)
                        .or_else(|| aliases.get(child.as_str()).copied().flatten())
                        .map_or(SubagentStatus::Running, map_collab_status);
                    let title = prompt
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map_or_else(
                            || format!("子智能体 {child}"),
                            |s| {
                                let preview: String = s.chars().take(64).collect();
                                preview
                            },
                        );
                    out.push(HarnessStreamEvent::SubagentDelegated {
                        delegation_id: format!("collab:{id}:{child}"),
                        subagent_session_id: child.clone(),
                        parent_session_id: parent.clone(),
                        parent_tool_call_id: Some(id.clone()),
                        title,
                        status,
                    });
                    if matches!(
                        status,
                        SubagentStatus::Completed
                            | SubagentStatus::Cancelled
                            | SubagentStatus::Failed
                    ) && self.route.try_mark_terminal_sent(child)
                    {
                        let stop_reason = match status {
                            SubagentStatus::Cancelled => "cancelled",
                            SubagentStatus::Failed => "error",
                            _ => "end_turn",
                        };
                        out.push(HarnessStreamEvent::SubagentTurnFinished {
                            subagent_session_id: child.clone(),
                            stop_reason: stop_reason.to_owned(),
                        });
                    }
                }
            }
            CodexThreadItem::AgentMessage { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::AssistantMessage);
                if is_complete || !text.is_empty() {
                    out.push(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: id.clone(),
                        subagent_session_id: sub_scope,
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete,
                        merge_mode: if is_complete && !text.is_empty() {
                            DeltaMergeMode::Replace
                        } else {
                            DeltaMergeMode::Append
                        },
                        text_delta: (!text.is_empty()).then(|| text.clone()),
                    });
                }
            }
            CodexThreadItem::Reasoning {
                id,
                summary,
                content,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ReasoningBlock);
                project_public_blocks(out, id, sub_scope.as_deref(), summary, content, is_complete);
            }
            CodexThreadItem::Plan { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: if is_complete && !text.is_empty() {
                        DeltaMergeMode::Replace
                    } else {
                        DeltaMergeMode::Append
                    },
                    text_delta: Some(if text.is_empty() {
                        "计划".to_owned()
                    } else {
                        text.clone()
                    }),
                });
            }
            CodexThreadItem::CommandExecution {
                id,
                status,
                command,
                aggregated_output,
                exit_code,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: Some(Box::new(auriga_harness_api::DisplayFacts {
                        call_id: Some(id.clone()),
                        category: Some("command".into()),
                        status: status.clone(),
                        exit_code: exit_code.and_then(|v| i32::try_from(v).ok()),
                        input: command
                            .as_deref()
                            .map(crate::logging::redact_sensitive_text),
                        output: aggregated_output
                            .as_deref()
                            .map(crate::logging::redact_sensitive_text),
                        ..Default::default()
                    })),
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "终端命令 ({})",
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::FileChange {
                id,
                status,
                changes,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "文件变更（{} 项，{}）",
                        changes.len(),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::McpToolCall {
                id, tool, status, ..
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "MCP 工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::DynamicToolCall { id, tool, status } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "动态工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::WebSearch { id, .. } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some("网络检索".to_owned()),
                });
            }
            CodexThreadItem::UserMessage { .. } | CodexThreadItem::Unknown { .. } => {}
        }
    }
}

// 精确键优先。只为缺少状态的已确认线程建立索引，避免逐子线程扫描整份原生状态表。
fn missing_collab_states<'a>(
    confirmed: &'a [String],
    states: &BTreeMap<String, CollabAgentState>,
) -> HashMap<&'a str, Option<CollabAgentStatus>> {
    let mut missing = HashMap::new();
    if states.is_empty() {
        return missing;
    }
    for child in confirmed {
        if !states.contains_key(child) {
            missing.insert(child.as_str(), None);
        }
    }
    if !missing.is_empty() {
        for (raw, state) in states {
            if let Some(status) = missing.get_mut(raw.trim()) {
                // 多个别名给出冲突状态时，不能根据遍历顺序推断子线程已经结束。
                *status = Some(match *status {
                    Some(previous) if previous != state.status => CollabAgentStatus::Unknown,
                    _ => state.status,
                });
            }
        }
    }
    missing
}

pub(crate) const fn map_collab_status(status: CollabAgentStatus) -> SubagentStatus {
    match status {
        CollabAgentStatus::PendingInit
        | CollabAgentStatus::Running
        | CollabAgentStatus::Unknown => SubagentStatus::Running,
        CollabAgentStatus::Completed => SubagentStatus::Completed,
        CollabAgentStatus::Interrupted => SubagentStatus::Cancelled,
        CollabAgentStatus::Errored | CollabAgentStatus::Shutdown | CollabAgentStatus::NotFound => {
            SubagentStatus::Failed
        }
    }
}

// 等待者仅确认接管。即使异步运行时退出，原同步任务也能检测断开并按原凭据回滚。
async fn prepare_inputs(
    limit: Duration,
    owner: Arc<StagedAttachmentCleanup>,
    prepare: impl FnOnce(&CancellationToken) -> Result<CodexTurnInputs, DriverFault> + Send + 'static,
) -> Result<CodexTurnInputs, DriverFault> {
    let stop = CancellationToken::new();
    let _stop_on_drop = stop.clone().drop_guard();
    let (result, receive) = oneshot::channel();
    let (accept, accepted) = std::sync::mpsc::channel();
    let worker = tokio::task::spawn_blocking(move || {
        if stop.is_cancelled() {
            return;
        }
        let built = prepare(&stop);
        let staged = built.as_ref().ok().map(|v| v.staged_local_images.clone());
        if (result.send(built).is_err() || accepted.recv().is_err())
            && let Some(paths) = staged
        {
            owner.manager().remove_staged_files(&paths);
        }
    });
    let built = tokio::time::timeout(limit, receive)
        .await
        .map_err(|_| DriverFault::InternalUnavailable)?
        .map_err(|_| DriverFault::InternalUnavailable)?;
    accept
        .send(())
        .map_err(|_| DriverFault::InternalUnavailable)?;
    drop(worker);
    built
}

impl CodexHarnessSessionHandle {
    fn submit_prompt_internal(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
        effort: Option<&str>,
    ) -> BoxFuture<'static, Result<(), DriverFault>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let effort = effort.map(str::to_owned);
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let limit = self.request_timeout;
        let attachment_cleanup = Arc::clone(&self.attachment_cleanup);
        let staging = Arc::clone(&attachment_cleanup);
        let prompts = self.prompts.clone();
        Box::pin(async move {
            let built = prepare_inputs(limit, Arc::clone(&attachment_cleanup), move |stop| {
                build_checked(
                    &raw_thread_id,
                    None,
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    attachment_guard.as_deref(),
                    staging.manager(),
                    attachment_budget,
                    stop,
                )
            })
            .await?;
            let (ack_tx, ack_rx) = oneshot::channel();
            if let Err(unsent) = prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Prompt {
                        inputs: built.inputs,
                        effort,
                        staged_local_images: built.staged_local_images,
                    },
                    ack: ack_tx,
                })
                .await
            {
                if let TurnLaunchKind::Prompt {
                    staged_local_images,
                    ..
                } = unsent.0.launch
                {
                    attachment_cleanup.discard(staged_local_images).await;
                }
                return Err(DriverFault::InternalUnavailable);
            }
            ack_rx
                .await
                .map_err(|_| DriverFault::InternalUnavailable)?
                .map(|_| ())
        })
    }
}

impl HarnessSessionHandle for CodexHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), DriverFault>> {
        self.submit_prompt_internal(text, attachment_blob_ids, None)
    }

    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverFault>> {
        self.submit_prompt_internal(text, attachment_blob_ids, effort)
    }

    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverFault>> {
        if !options.turn_options.is_empty() {
            return Box::pin(async { Err(DriverFault::CapabilityUnsupported) });
        }
        self.submit_prompt_internal(text, attachment_blob_ids, options.effort.as_deref())
    }

    fn reported_health(&self) -> Option<HarnessConnectionHealth> {
        Some(self.connection_health())
    }
    fn connection_health(&self) -> HarnessConnectionHealth {
        if !self.stop.is_cancelled()
            && !self.daemon.is_shutting_down()
            && !self.instance.is_shutdown_started()
            && self.route_handle.is_connection_alive()
        {
            HarnessConnectionHealth::Ready
        } else {
            HarnessConnectionHealth::Disconnected
        }
    }

    fn set_session_config<'a>(
        &'a self,
        patch: &'a SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), SessionConfigApplyError>> {
        Box::pin(async move {
            // 两项都在取得锁后一次写入。校验和取锁失败时没有交付任何配置。
            let failed = |category| {
                checked_error(
                    &SessionOptionPatch::default(),
                    SessionConfigApplyError::new(category),
                )
            };
            if !patch.session_options.is_empty() {
                return Err(failed(DriverFault::CapabilityUnsupported));
            }
            if patch.is_empty() {
                return Err(failed(DriverFault::InvalidRequest));
            }
            let normalized_model = match &patch.model {
                Some(raw) => Some(
                    validate_codex_config_model(raw)
                        .ok_or_else(|| failed(DriverFault::InvalidRequest))?,
                ),
                None => None,
            };
            let normalized_mode = match &patch.permission_mode {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || resolve_codex_turn_policy(trimmed).is_none() {
                        return Err(failed(DriverFault::InvalidRequest));
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let mut guard = self
                .runtime_config
                .lock()
                .map_err(|_| failed(DriverFault::InternalUnavailable))?;
            if let Some(m) = normalized_model {
                guard.model = Some(m);
            }
            if let Some(pm) = normalized_mode {
                guard.permission_mode = Some(pm);
            }
            Ok(())
        })
    }

    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        true
    }

    /// 建连时已消费的显式配置是否仅驻留句柄。原生已持久化的创建参数不重放。
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        false
    }

    fn steer<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverFault>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let expected_turn_id = expected_native_turn_id.to_owned();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let limit = self.request_timeout;
        let attachment_cleanup = Arc::clone(&self.attachment_cleanup);
        let active_turn = Arc::clone(&self.active_turn);
        let instance = Arc::clone(&self.instance);
        Box::pin(async move {
            if expected_turn_id.trim().is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let thread_id_for_input = raw_thread_id.clone();
            let turn_for_input = expected_turn_id.clone();
            let staging = Arc::clone(&attachment_cleanup);
            let mut built = prepare_inputs(limit, Arc::clone(&attachment_cleanup), move |stop| {
                build_checked(
                    &thread_id_for_input,
                    Some(&turn_for_input),
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    attachment_guard.as_deref(),
                    staging.manager(),
                    attachment_budget,
                    stop,
                )
            })
            .await?;
            let params = steer_params(raw_thread_id, expected_turn_id, built.inputs);
            if params
                .budgeted_frame_len(attachment_budget.max_outgoing_frame_bytes)
                .is_err()
            {
                attachment_cleanup.discard(built.staged_local_images).await;
                return Err(DriverFault::InvalidRequest);
            }
            let _op_lease = DaemonOpLease::acquire_existing(&instance);
            // `turn/steer` 必须直接并发穿透当前共享连接，绝不可经过串行 `prompts` 队列以免死锁活跃回合。
            let res = instance.client.turn_steer(&params).await;
            if matches!(
                &res,
                Err(ProtocolError::JsonRpcError { .. }
                    | ProtocolError::CapabilityUnsupported { .. })
            ) {
                attachment_cleanup.discard(built.staged_local_images).await;
            } else {
                // A missing or undecodable receipt can follow a delivered request.
                // Treat that batch as potentially in use by the expected turn.
                {
                    let mut turn = active_turn
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(turn) = turn
                        .as_mut()
                        .filter(|turn| turn.id == params.expected_turn_id)
                    {
                        turn.staged_images.append(&mut built.staged_local_images);
                    }
                }
                attachment_cleanup.schedule_turn(built.staged_local_images);
            }
            res.map(|response| response.turn_id)
                .map_err(|err| map_codex_driver_error(&err))
        })
    }

    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DriverFault>> {
        let thread_id = self.raw_root_id.clone();
        let before_turn_id = before_native_turn_id.trim().to_owned();
        let instance = Arc::clone(&self.instance);
        Box::pin(async move {
            if before_turn_id.is_empty() {
                return Err(DriverFault::InvalidRequest);
            }
            let _op_lease = DaemonOpLease::acquire_existing(&instance);
            instance
                .client
                .thread_revert(&ThreadRevertParams {
                    thread_id,
                    before_turn_id,
                    extra: BTreeMap::new(),
                })
                .await
                .map(|_| ())
                .map_err(|err| map_codex_driver_error(&err))
        })
    }

    fn start_review(&self, target: ReviewTarget) -> BoxFuture<'_, Result<String, DriverFault>> {
        let prompts = self.prompts.clone();
        let codex_target = map_review_target_to_codex(target);
        Box::pin(async move {
            let (ack_tx, ack_rx) = oneshot::channel();
            prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Review {
                        target: codex_target,
                    },
                    ack: ack_tx,
                })
                .await
                .map_err(|_| DriverFault::InternalUnavailable)?;
            ack_rx.await.map_err(|_| DriverFault::InternalUnavailable)?
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverFault>> {
        Box::pin(async move {
            let turn_id = {
                let mut submission = self
                    .submission
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                match *submission {
                    PromptSubmission::Submitting | PromptSubmission::Cancelled => {
                        *submission = PromptSubmission::Cancelled;
                        None
                    }
                    PromptSubmission::Idle => self
                        .active_turn
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .as_ref()
                        .map(|turn| turn.id.clone()),
                }
            };
            if let Some(turn_id) = turn_id {
                self.instance
                    .client
                    .turn_interrupt_nonblocking(&TurnInterruptParams {
                        thread_id: self.raw_root_id.clone(),
                        turn_id,
                        extra: BTreeMap::new(),
                    })
                    .map_err(|err| map_codex_driver_error(&err))?;
            }
            let next = self.soft_cancel_tx.borrow().saturating_add(1);
            let _ = self.soft_cancel_tx.send(next);
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverFault>> {
        Box::pin(async move {
            // 1. 严格最先获取自身所属实例的在途租约，防止步骤 2 pump_task 退出注销路由造成无租约空窗。
            let op_lease = DaemonOpLease::acquire_existing(&self.instance);
            // 2. 停止会话泵并等待退出，确保无新 turn/start 下发。
            self.stop.cancel();
            let handle = self
                .pump_task
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(handle) = handle {
                let _ = handle.await;
            }
            // 3. 幂等注销本地路由句柄（释放路由表映射并取消本会话在途反向请求）。
            self.route_handle.unregister();
            // 4. 在未强杀且守护实例未停机时发送有界超时 thread/unsubscribe，-32601/断连/超时安全忽略。
            if !self.skip_unsubscribe.load(Ordering::Acquire)
                && !self.instance.is_shutdown_started()
                && !self.daemon.shutdown_cancel.is_cancelled()
            {
                let unsub_timeout = self.request_timeout.min(DEFAULT_UNSUBSCRIBE_TIMEOUT);
                let params = ThreadUnsubscribeParams {
                    thread_id: self.raw_root_id.clone(),
                    extra: BTreeMap::new(),
                };
                let _ = tokio::time::timeout(
                    unsub_timeout,
                    self.instance.client.thread_unsubscribe(&params),
                )
                .await;
            }
            // 5. 附件已随会话泵退出而回收。释放租约，保留共享守护进程。
            drop(op_lease);
            Ok(())
        })
    }
}

impl Drop for CodexHarnessSessionHandle {
    fn drop(&mut self) {
        self.stop.cancel();
        self.route_handle.unregister();
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};

    use super::*;

    #[tokio::test]
    async fn turn_control_codex_prioritizes_stop_then_terminal_then_grace() {
        let (notifications, mut rx) = mpsc::channel(1);
        let stop = CancellationToken::new();
        let terminal = || CodexServerNotification::TurnCompleted {
            thread_id: "root".to_owned(),
            turn: serde_json::from_str(r#"{"id":"turn","status":"interrupted"}"#)
                .expect("native terminal"),
        };
        let grace = || async {
            TurnWaitSignal::CancelExpired(PumpFailure {
                category: DriverFault::InternalUnavailable,
                message: "grace expiry".to_owned(),
            })
        };
        notifications.try_send(terminal()).expect("queue terminal");
        assert!(matches!(
            next_codex_turn_input(&stop, &mut rx, grace(), ready(())).await,
            CodexTurnInput::Notification(Some(CodexServerNotification::TurnCompleted {
                thread_id, turn
            })) if thread_id == "root" && turn.status == CodexTurnStatus::Interrupted
        ));
        assert!(matches!(
            next_codex_turn_input(&stop, &mut rx, grace(), ready(())).await,
            CodexTurnInput::Control(TurnWaitSignal::CancelExpired(_))
        ));
        notifications.try_send(terminal()).expect("queue terminal");
        stop.cancel();
        assert!(matches!(
            next_codex_turn_input(&stop, &mut rx, grace(), pending()).await,
            CodexTurnInput::Stop
        ));
        assert!(matches!(
            rx.try_recv(),
            Ok(CodexServerNotification::TurnCompleted { .. })
        ));
        drop(notifications);
        assert!(matches!(
            next_codex_turn_input(&CancellationToken::new(), &mut rx, grace(), pending()).await,
            CodexTurnInput::Notification(None)
        ));
    }

    #[tokio::test]
    async fn turn_control_codex_writable_publication_wins_stop_and_closed_queue_does_not_publish() {
        let route = NativeThreadRoute::new("root".to_owned());
        let delegated = |child: &str| HarnessStreamEvent::SubagentDelegated {
            delegation_id: "delegation".to_owned(),
            subagent_session_id: child.to_owned(),
            parent_session_id: "root".to_owned(),
            parent_tool_call_id: None,
            title: "child".to_owned(),
            status: SubagentStatus::Running,
        };
        route.prepare_publications(&["child".into()]);
        let (tx, mut rx) = mpsc::channel(1);
        let stop = CancellationToken::new();
        stop.cancel();
        assert!(route.send_event(&tx, &stop, delegated("child")).await);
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

        route.prepare_publications(&["other".into()]);
        drop(rx);
        assert!(!route.send_event(&tx, &stop, delegated("other")).await);
        assert!(
            !*route
                .subagent_publication("other")
                .expect("registered child")
                .borrow()
        );
    }

    #[tokio::test]
    async fn reverse_receipt_stop_releases_blocked_delegation_and_failure() {
        let route = NativeThreadRoute::new("root".to_owned());
        route.prepare_publications(&["child".into()]);
        let published = route.subagent_publication("child").expect("registered");
        let (tx, mut rx) = mpsc::channel(1);
        tx.try_send(HarnessStreamEvent::TurnIdleWarningCleared)
            .expect("fill queue");
        for event in [
            HarnessStreamEvent::SubagentDelegated {
                delegation_id: "delegation".to_owned(),
                subagent_session_id: "child".to_owned(),
                parent_session_id: "root".to_owned(),
                parent_tool_call_id: None,
                title: "child".to_owned(),
                status: SubagentStatus::Running,
            },
            HarnessStreamEvent::Failed {
                category: DriverFault::InternalUnavailable,
                message: "closed".to_owned(),
            },
        ] {
            let stop = CancellationToken::new();
            let send = route.send_event(&tx, &stop, event);
            tokio::pin!(send);
            tokio::select! {
                biased;
                _ = &mut send => panic!("must wait for capacity before shutdown"),
                () = std::future::ready(()) => {}
            }
            stop.cancel();
            let delivered = tokio::time::timeout(Duration::from_secs(1), send)
                .await
                .expect("stop must unblock the pump");
            assert!(!delivered);
            assert!(!*published.borrow());
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(HarnessStreamEvent::TurnIdleWarningCleared)
        ));
        assert!(rx.is_empty());
    }

    #[test]
    fn trns_034_distinct_public_blocks_and_optional_indices() {
        let mut blocks = Vec::new();
        project_public_blocks(
            &mut blocks,
            "id",
            Some("child"),
            &["s1".into(), "s2".into()],
            &["p1".into(), "p2".into()],
            true,
        );
        let keys = blocks
            .iter()
            .map(|e| {
                let HarnessStreamEvent::Delta {
                    background: false,
                    display: Some(f),
                    item_key,
                    merge_mode: DeltaMergeMode::Replace,
                    subagent_session_id: Some(scope),
                    ..
                } = e
                else {
                    panic!("missing display")
                };
                assert_eq!(scope, "child");
                assert!(f.reasoning_source.is_some());
                assert!(f.block_index.is_some());
                item_key
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(keys.len(), 4);
        for (kind, extra, expected) in [
            ("textDelta", r#","contentIndex":2"#, Some(2)),
            ("summaryTextDelta", r#","summaryIndex":1"#, Some(1)),
            ("textDelta", "", None),
        ] {
            let json = RawValue::from_string(format!(
                r#"{{"threadId":"t","turnId":"a","itemId":"id","delta":"x"{extra}}}"#
            ))
            .expect("wire");
            let notif =
                CodexServerNotification::parse(&format!("item/reasoning/{kind}"), Some(&json))
                    .expect("parsed");
            match notif {
                CodexServerNotification::ReasoningTextDelta { block_index, .. }
                | CodexServerNotification::ReasoningSummaryTextDelta { block_index, .. } => {
                    assert_eq!(block_index, expected);
                }
                _ => panic!("wrong variant"),
            }
        }
    }

    #[test]
    fn collab_state_aliases_are_limited_to_confirmed_missing_keys() {
        use CollabAgentStatus::{Completed, Errored, Unknown};

        let child = |status| CollabAgentState {
            status,
            message: None,
        };
        let states = BTreeMap::from([
            (" X".into(), child(Completed)),
            ("X\t".into(), child(Completed)),
            ("Y ".into(), child(Errored)),
            (" Z".into(), child(Completed)),
            ("Z ".into(), child(Errored)),
            (" exact ".into(), child(Errored)),
            ("exact".into(), child(Completed)),
        ]);
        let confirmed = ["X", "Z", "exact", "missing"].map(str::to_owned);
        let aliases = missing_collab_states(&confirmed, &states);
        assert_eq!(aliases.len(), 3);
        assert_eq!(aliases["X"], Some(Completed));
        assert_eq!(aliases["Z"], Some(Unknown));
        assert_eq!(aliases["missing"], None);
        assert!(!aliases.contains_key("Y") && !aliases.contains_key("exact"));
        assert_eq!(states[" exact "].status, Errored);
    }

    #[test]
    fn only_confirmed_children_get_a_publication_and_one_terminal() {
        let route = NativeThreadRoute::new("root-1".to_owned());
        // 外层与发送者不符由分流器拒绝，交付空确认集。
        route.prepare_publications(&[]);
        assert!(!route.owns_subagent("rogue-child"));
        assert!(!route.owns_thread(Some("rogue-child")));
        route.prepare_publications(&["real-child".into()]);
        assert!(route.owns_subagent("real-child ") && route.owns_thread(Some(" real-child")));
        assert!(route.subagent_publication("rogue-child").is_none());
        let signal = route.subagent_publication("real-child").unwrap();
        route
            .subagent_publisher("\treal-child")
            .unwrap()
            .send_replace(true);
        assert!(route.try_mark_terminal_sent(" real-child "));
        route.prepare_publications(&["real-child".into()]);
        assert!(*signal.borrow() && *route.subagent_publication("real-child").unwrap().borrow());
        assert!(!route.try_mark_terminal_sent("real-child"));
        assert_eq!(route.subagents.len(), 1);
        let old = CodexServerNotification::AgentMessageDelta {
            thread_id: "\troot-1".into(),
            turn_id: " turn ".into(),
            item_id: " msg ".into(),
            delta: "old".into(),
        };
        assert!(route.stale_root_notification(&old, "turn"));
        assert!(!route.stale_root_notification(&old, " turn "));
    }
}

#[cfg(test)]
mod late_stage {
    use super::{
        Arc, CodexTurnInputs, Duration, StagedAttachmentCleanup, StagedAttachmentManager, oneshot,
        prepare_inputs,
    };
    use auriga_platform::{fs::controlled::Directory, process::ManagedProcessRegistry};
    #[tokio::test]
    async fn lost_receiver_rolls_back_before_releasing_scope() {
        let root = Directory::temporary("auri-late").unwrap();
        let base = root.directory().path();
        let src = base.join("source");
        std::fs::write(&src, b"source").unwrap();
        let mut input = std::fs::File::open(&src).unwrap();
        let scope = ManagedProcessRegistry::new();
        let owner = Arc::new(StagedAttachmentCleanup::new(
            StagedAttachmentManager::for_staging_base(None, "mock").in_scope(Arc::clone(&scope)),
            Duration::ZERO,
        ));
        let (ready, received) = oneshot::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let staging = Arc::clone(&owner);
        let work = tokio::spawn(prepare_inputs(
            Duration::from_secs(30),
            Arc::clone(&owner),
            move |_| {
                let path = staging.manager().stage_file(&mut input, "late", "png")?;
                ready.send(path.clone()).unwrap();
                gate.recv_timeout(Duration::from_secs(10)).unwrap();
                Ok(CodexTurnInputs {
                    inputs: vec![],
                    staged_local_images: vec![path],
                })
            },
        ));
        let staged = received.await.unwrap();
        work.abort();
        let _ = work.await;
        scope.close_scope();
        assert!(!scope.snapshot().drained());
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while staged.exists() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        owner.shutdown().await;
        assert!(scope.snapshot().drained());
        assert_eq!(std::fs::read(&src).unwrap(), b"source");
        drop(owner);
        std::fs::remove_file(src).unwrap();
        root.remove_empty().unwrap();
    }
}
