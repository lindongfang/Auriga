//! 进程内确定性模拟协议探针下行驱动（`auri probe` 与跨端自动化联调专用）。
//!
//! 特点与边界：
//! - **零外部二进制、零真实 AI API 凭据、零网络访问**：完整实现 [`HarnessPort`]，可运行标准多段增量、
//!   子 Agent 委派 + 三选项严格权限审批（含 `response_committed` 确认）、受控失败中断、
//!   `560` 帧超重放环慢消费者追赶以及外部原生会话分页/预览/恢复；
//! - **仅在进程内注入**：当且仅当显式通过 [`crate::runtime::HeadlessHostConfig::probe_harness`]
//!   装配时生效（例如 `auri probe` 隔离 CLI 或集成测试），生产 `auri daemon` 与桌面工作台不启用。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, HarnessCapabilities, HarnessCircuitReasonWire,
    HarnessCircuitStateWire, HarnessConfigUpdateParams, HarnessDeploymentAdvisoryWire,
    HarnessRuntimeConfigItem, SubagentStatus, TimelineItemKind,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewEntry, ExternalPreviewResult, ExternalSessionEntry,
    ExternalSessionPage, HarnessConnectionHealth, HarnessLaunchSpec, HarnessPermissionDecision,
    HarnessPermissionOption, HarnessPermissionRequest, HarnessPort, HarnessSessionHandle,
    HarnessStreamEvent, OpenedHarnessSession,
};
use tokio::sync::mpsc;
use tokio::sync::oneshot;

/// 探针驱动下强制触发 `CapabilityUnsupported` 的预留 Harness 标识（`DAEM-028` 负向验证专用）。
pub const PROBE_UNSUPPORTED_HARNESS_ID: &str = "unsupported-harness";

/// 触发“子 Agent 委派 + 三选项严格权限审批”剧本的提示词关键字。
pub const PROBE_TRIGGER_SUBAGENT_APPROVAL: &str = "[PROBE_SUBAGENT_APPROVAL]";

/// 触发“受控运行异常中断 + 通知提醒”剧本的提示词关键字。
pub const PROBE_TRIGGER_FAIL: &str = "[PROBE_FAIL]";

/// 触发“`560` 帧独立 Delta 驱逐重放环 -> `StreamLagged`”剧本的提示词关键字。
pub const PROBE_TRIGGER_LAG: &str = "[PROBE_LAG]";

/// `[PROBE_LAG]` 剧本发出的独立 `item_key` 帧数量（严格大于默认 `512` 帧重放环容量）。
pub const PROBE_LAG_DELTA_COUNT: usize = 560;

/// 探针内置通道容量（须足够容纳 `560` 帧不阻塞，确保重放环确定性淘汰早期序号）。
const PROBE_EVENT_CHANNEL_CAPACITY: usize = 1024;

/// 进程内确定性模拟协议探针驱动。
pub struct ProbeHarnessPort {
    session_counter: AtomicU64,
    codex_max_concurrent: Mutex<u32>,
}

impl Default for ProbeHarnessPort {
    fn default() -> Self {
        Self::new()
    }
}

impl ProbeHarnessPort {
    /// 构造默认探针驱动实例。
    #[must_use]
    pub const fn new() -> Self {
        Self {
            session_counter: AtomicU64::new(0),
            codex_max_concurrent: Mutex::new(2),
        }
    }

    fn build_runtime_configs(&self) -> Vec<HarnessRuntimeConfigItem> {
        let max_conc = self.codex_max_concurrent.lock().map_or(2, |guard| *guard);
        vec![
            HarnessRuntimeConfigItem {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: Some("probe://deterministic-codex".to_owned()),
                detected_program: Some("probe://deterministic-codex".to_owned()),
                max_concurrent_processes: max_conc,
                min_concurrent_processes: 1,
                max_concurrent_processes_limit: 4,
                active_processes: 0,
                circuit_state: HarnessCircuitStateWire::Closed,
                circuit_reason: HarnessCircuitReasonWire::None,
                circuit_opened_at_ms: None,
                circuit_detail: None,
                deployment_advisory: HarnessDeploymentAdvisoryWire::LocalSingleTenant,
                capabilities: HarnessCapabilities::default(),
            },
            HarnessRuntimeConfigItem {
                harness_id: "pi".to_owned(),
                enabled: true,
                custom_program: Some("probe://deterministic-pi".to_owned()),
                detected_program: Some("probe://deterministic-pi".to_owned()),
                max_concurrent_processes: 2,
                min_concurrent_processes: 1,
                max_concurrent_processes_limit: 4,
                active_processes: 0,
                circuit_state: HarnessCircuitStateWire::Closed,
                circuit_reason: HarnessCircuitReasonWire::None,
                circuit_opened_at_ms: None,
                circuit_detail: None,
                deployment_advisory: HarnessDeploymentAdvisoryWire::LocalSingleTenant,
                capabilities: HarnessCapabilities::default(),
            },
        ]
    }
}

impl HarnessPort for ProbeHarnessPort {
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let seq = self.session_counter.fetch_add(1, Ordering::Relaxed) + 1;
        Box::pin(async move {
            let (tx, rx) = mpsc::channel(PROBE_EVENT_CHANNEL_CAPACITY);
            let handle: Arc<dyn HarnessSessionHandle> = Arc::new(ProbeHarnessSession {
                turn_counter: AtomicU64::new(0),
                active_turn: Mutex::new(None),
                shutdown: Arc::new(AtomicBool::new(false)),
                events_tx: tx,
            });
            Ok(OpenedHarnessSession {
                native_session_id: Some(format!("probe-native-{seq}")),
                handle,
                events: rx,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
            })
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        Box::pin(async move {
            let (tx, rx) = mpsc::channel(PROBE_EVENT_CHANNEL_CAPACITY);
            let handle: Arc<dyn HarnessSessionHandle> = Arc::new(ProbeHarnessSession {
                turn_counter: AtomicU64::new(0),
                active_turn: Mutex::new(None),
                shutdown: Arc::new(AtomicBool::new(false)),
                events_tx: tx,
            });
            Ok(OpenedHarnessSession {
                native_session_id: Some(native_session_id),
                handle,
                events: rx,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
            })
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let ws = spec.workspace_path;
        Box::pin(async move {
            let page = match cursor.as_deref() {
                None => ExternalSessionPage {
                    sessions: vec![
                        ExternalSessionEntry {
                            native_session_id: "probe-ext-01".to_owned(),
                            workspace_path: ws.clone(),
                            title: Some("Probe External Session 01".to_owned()),
                            updated_at: Some("2026-12-05T10:00:00Z".to_owned()),
                        },
                        ExternalSessionEntry {
                            native_session_id: "probe-ext-02".to_owned(),
                            workspace_path: ws,
                            title: Some("Probe External Session 02".to_owned()),
                            updated_at: Some("2026-12-05T09:00:00Z".to_owned()),
                        },
                    ],
                    next_cursor: Some("page-2".to_owned()),
                },
                Some("page-2") => ExternalSessionPage {
                    sessions: vec![ExternalSessionEntry {
                        native_session_id: "probe-ext-03".to_owned(),
                        workspace_path: ws,
                        title: Some("Probe External Session 03".to_owned()),
                        updated_at: Some("2026-12-05T08:00:00Z".to_owned()),
                    }],
                    next_cursor: None,
                },
                Some(_) => {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
            };
            Ok(page)
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        Box::pin(async move {
            match native_session_id.as_str() {
                "probe-ext-01" | "probe-ext-02" | "probe-ext-03" => Ok(ExternalPreviewResult {
                    items: vec![
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::UserPrompt,
                            text: format!("Inspect {native_session_id}"),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::ToolCall,
                            text: format!("probe_read_context({native_session_id})"),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::AssistantMessage,
                            text: format!("Deterministic probe preview for {native_session_id}."),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                    ],
                    truncated: false,
                }),
                _ => Err(ContractErrorCategory::InvalidRequest),
            }
        })
    }

    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        let items = self.build_runtime_configs();
        Box::pin(async move { Ok(items) })
    }

    fn update_harness_config(
        &self,
        params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        if params.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        if let Ok(mut guard) = self.codex_max_concurrent.lock()
            && params.harness_id == "codex"
            && let Some(limit) = params.max_concurrent_processes
        {
            *guard = limit.clamp(1, 4);
        }
        let items = self.build_runtime_configs();
        let target = items
            .into_iter()
            .find(|item| item.harness_id == params.harness_id);
        Box::pin(async move { target.ok_or(ContractErrorCategory::InvalidRequest) })
    }

    fn reset_harness_circuit(
        &self,
        harness_id: String,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        let items = self.build_runtime_configs();
        let target = items.into_iter().find(|item| item.harness_id == harness_id);
        Box::pin(async move { target.ok_or(ContractErrorCategory::InvalidRequest) })
    }
}

struct ActiveTurnState {
    cancelled: AtomicBool,
    finished_emitted: AtomicBool,
}

impl ActiveTurnState {
    fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            finished_emitted: AtomicBool::new(false),
        }
    }

    fn is_cancelled(&self, shutdown: &AtomicBool) -> bool {
        self.cancelled.load(Ordering::Acquire) || shutdown.load(Ordering::Acquire)
    }

    async fn emit_turn_finished_once(
        &self,
        tx: &mpsc::Sender<HarnessStreamEvent>,
        stop_reason: &str,
    ) {
        if !self.finished_emitted.swap(true, Ordering::AcqRel) {
            let _ = tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: stop_reason.to_owned(),
                })
                .await;
        }
    }
}

struct ProbeHarnessSession {
    turn_counter: AtomicU64,
    active_turn: Mutex<Option<Arc<ActiveTurnState>>>,
    shutdown: Arc<AtomicBool>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
}

impl ProbeHarnessSession {
    fn default_probe_permission_options() -> Vec<HarnessPermissionOption> {
        vec![
            HarnessPermissionOption {
                option_id: "allow_once".to_owned(),
                option_id_raw_json: r#""allow_once""#.to_owned(),
                label: Some("Allow Once".to_owned()),
                kind: Some("allow_once".to_owned()),
                raw_json: r#"{"optionId":"allow_once","name":"Allow Once","kind":"allow_once"}"#
                    .to_owned(),
            },
            HarnessPermissionOption {
                option_id: "allow_always".to_owned(),
                option_id_raw_json: r#""allow_always""#.to_owned(),
                label: Some("Always Allow".to_owned()),
                kind: Some("allow_always".to_owned()),
                raw_json:
                    r#"{"optionId":"allow_always","name":"Always Allow","kind":"allow_always"}"#
                        .to_owned(),
            },
            HarnessPermissionOption {
                option_id: "reject_once".to_owned(),
                option_id_raw_json: r#""reject_once""#.to_owned(),
                label: Some("Deny".to_owned()),
                kind: Some("reject_once".to_owned()),
                raw_json: r#"{"optionId":"reject_once","name":"Deny","kind":"reject_once"}"#
                    .to_owned(),
            },
        ]
    }

    async fn emit_subagent_approval_outcome(
        tx: &mpsc::Sender<HarnessStreamEvent>,
        turn_state: &ActiveTurnState,
        sub_id: String,
        turn: u64,
        option_id_raw_json: &str,
        attachment_count: usize,
        aborted: bool,
    ) {
        if aborted {
            let _ = tx
                .send(HarnessStreamEvent::SubagentTurnFinished {
                    subagent_session_id: sub_id,
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            turn_state.emit_turn_finished_once(tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:sub-msg"),
                subagent_session_id: Some(sub_id.clone()),
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "Subagent finished after decision={option_id_raw_json}."
                )),
            })
            .await;
        let _ = tx
            .send(HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id: sub_id,
                stop_reason: "end_turn".to_owned(),
            })
            .await;
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:root-summary"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "Root summary after subagent approval (attachments={attachment_count})."
                )),
            })
            .await;
        turn_state.emit_turn_finished_once(tx, "end_turn").await;
    }

    async fn run_subagent_approval_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
        attachment_count: usize,
    ) {
        let sub_id = format!("probe-sub-{turn}");
        let approval_id = format!("probe-apr-{turn}");
        let _ = tx
            .send(HarnessStreamEvent::SubagentDelegated {
                delegation_id: format!("probe-del-{turn}"),
                subagent_session_id: sub_id.clone(),
                parent_session_id: String::new(),
                parent_tool_call_id: Some(format!("probe-ptc-{turn}")),
                title: "Probe Subagent Security Review".to_owned(),
                status: SubagentStatus::Running,
            })
            .await;

        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:sub-reason"),
                subagent_session_id: Some(sub_id.clone()),
                kind: TimelineItemKind::ReasoningBlock,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(
                    "Preparing sensitive probe command requiring approval.".to_owned(),
                ),
            })
            .await;

        let (resp_tx, resp_rx) = oneshot::channel();
        let (commit_tx, commit_rx) = oneshot::channel();
        if tx
            .send(HarnessStreamEvent::PermissionRequested(
                HarnessPermissionRequest {
                    approval_id: approval_id.clone(),
                    subagent_session_id: Some(sub_id.clone()),
                    tool_call_id: format!("probe-tc-{turn}"),
                    tool_name: "probe_guarded_exec".to_owned(),
                    options: Self::default_probe_permission_options(),
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .is_err()
        {
            return;
        }

        match resp_rx.await {
            Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    &option_id_raw_json,
                    attachment_count,
                    aborted,
                )
                .await;
            }
            Ok(HarnessPermissionDecision::Cancelled) => {
                // 当未被 session_cancel/shutdown 强中止时，合法 ApprovalDecide(Cancelled) 须回执 committed = true。
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    "cancelled",
                    attachment_count,
                    true,
                )
                .await;
            }
            Err(_) => {
                let _ = commit_tx.send(false);
                let _ = tx
                    .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                    .await;
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    "",
                    attachment_count,
                    true,
                )
                .await;
            }
        }
    }

    async fn run_standard_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
        prompt_summary: String,
        attachment_count: usize,
    ) {
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:reason"),
                subagent_session_id: None,
                kind: TimelineItemKind::ReasoningBlock,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!("Probe analyzing turn {turn}.")),
            })
            .await;
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:tool"),
                subagent_session_id: None,
                kind: TimelineItemKind::ToolCall,
                is_complete: true,
                merge_mode: DeltaMergeMode::Replace,
                text_delta: Some(format!("probe_echo_tool(attachments={attachment_count})")),
            })
            .await;
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                item_key: format!("t{turn}:msg"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "[probe-reply:{turn}] {prompt_summary} (attachments={attachment_count})"
                )),
            })
            .await;
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }

    async fn run_lag_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
    ) {
        for idx in 0..PROBE_LAG_DELTA_COUNT {
            if turn_state.is_cancelled(&shutdown) {
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
                return;
            }
            if tx
                .send(HarnessStreamEvent::Delta {
                    item_key: format!("t{turn}:lag:{idx:03}"),
                    subagent_session_id: None,
                    kind: TimelineItemKind::AssistantMessage,
                    is_complete: true,
                    merge_mode: DeltaMergeMode::Append,
                    text_delta: Some(format!("lag-frame-{idx:03}")),
                })
                .await
                .is_err()
            {
                return;
            }
        }
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }
}

impl HarnessSessionHandle for ProbeHarnessSession {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        if self.shutdown.load(Ordering::Acquire) {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        }
        let turn_state = Arc::new(ActiveTurnState::new());
        if let Ok(mut guard) = self.active_turn.lock() {
            *guard = Some(Arc::clone(&turn_state));
        }
        let turn = self.turn_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let tx = self.events_tx.clone();
        let shutdown = Arc::clone(&self.shutdown);
        let prompt_owned = text.to_owned();
        let attachment_count = attachment_blob_ids.len();

        tokio::spawn(async move {
            if prompt_owned.contains(PROBE_TRIGGER_SUBAGENT_APPROVAL) {
                Self::run_subagent_approval_turn(tx, turn_state, shutdown, turn, attachment_count)
                    .await;
            } else if prompt_owned.contains(PROBE_TRIGGER_FAIL) {
                let _ = tx
                    .send(HarnessStreamEvent::Delta {
                        item_key: format!("t{turn}:pre-fail"),
                        subagent_session_id: None,
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete: true,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some("Executing probe failure scenario...".to_owned()),
                    })
                    .await;
                let _ = tx
                    .send(HarnessStreamEvent::Failed {
                        category: ContractErrorCategory::InternalUnavailable,
                        message: "probe simulated deterministic failure".to_owned(),
                    })
                    .await;
            } else if prompt_owned.contains(PROBE_TRIGGER_LAG) {
                Self::run_lag_turn(tx, turn_state, shutdown, turn).await;
            } else {
                let summary: String = prompt_owned.chars().take(64).collect();
                Self::run_standard_turn(tx, turn_state, shutdown, turn, summary, attachment_count)
                    .await;
            }
        });
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let active = self.active_turn.lock().ok().and_then(|guard| guard.clone());
        let tx = self.events_tx.clone();
        Box::pin(async move {
            if let Some(turn_state) = active {
                turn_state.cancelled.store(true, Ordering::Release);
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            }
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.shutdown.store(true, Ordering::Release);
        if let Ok(guard) = self.active_turn.lock()
            && let Some(turn_state) = guard.as_ref()
        {
            turn_state.cancelled.store(true, Ordering::Release);
        }
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancelled_decision_commits_true_and_cancel_emits_single_turn_finished() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open probe session");

        // 1. 合法提交 HarnessPermissionDecision::Cancelled 必须回传 committed = true 且仅发射一次 TurnFinished。
        opened
            .handle
            .prompt(PROBE_TRIGGER_SUBAGENT_APPROVAL, &[])
            .await
            .expect("prompt");
        let mut turn_finished_count = 0usize;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .expect("recv event")
        {
            match ev {
                HarnessStreamEvent::PermissionRequested(req) => {
                    req.responder
                        .send(HarnessPermissionDecision::Cancelled)
                        .expect("send cancelled decision");
                    let committed = req.response_committed.await.expect("committed recv");
                    assert!(
                        committed,
                        "合法 Cancelled 拒批裁决必须回执 committed = true"
                    );
                }
                HarnessStreamEvent::PermissionCancelled { .. } => {
                    panic!("合法 Cancelled 裁决不得重复发送 PermissionCancelled");
                }
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    assert_eq!(stop_reason, "cancelled");
                    turn_finished_count += 1;
                    break;
                }
                _ => {}
            }
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(80), opened.events.recv())
                .await
                .is_err(),
            "Cancelled 裁决结束后不应有多余事件"
        );
        assert_eq!(turn_finished_count, 1);

        // 2. 并发 session_cancel 场景：cancel() 与 fail-close Cancelled 只发射严格一次 TurnFinished。
        opened
            .handle
            .prompt(PROBE_TRIGGER_SUBAGENT_APPROVAL, &[])
            .await
            .expect("prompt 2");
        let req2 = loop {
            if let HarnessStreamEvent::PermissionRequested(req) =
                tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
                    .await
                    .expect("recv")
                    .expect("open")
            {
                break req;
            }
        };
        let _ = req2.responder.send(HarnessPermissionDecision::Cancelled);
        opened.handle.cancel().await.expect("cancel");

        let mut finished2 = 0usize;
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(120), opened.events.recv()).await
        {
            if matches!(ev, HarnessStreamEvent::TurnFinished { .. }) {
                finished2 += 1;
            }
        }
        assert_eq!(finished2, 1, "cancel() 竞态下只允许发射 1 份 TurnFinished");
    }
}
