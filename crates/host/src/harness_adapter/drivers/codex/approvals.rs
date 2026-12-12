//! Codex 反向权限审批盲透传、结构化提问转发与协议错误分类映射。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, FileDiffChangeKind, PlanChecklistItem, PlanChecklistItemStatus,
    PlanChecklistPayload, ReviewTargetWire, TokenUsageBreakdownWire, TurnUsagePayload,
};
use auriga_control_plane::ports::harness::{
    HarnessElicitationDecision, HarnessElicitationRequest, HarnessFileDiffItem,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessStreamEvent,
};
use auriga_harness_driver::{
    CodexApprovalCallback, CodexApprovalDecision, CodexApprovalKind, CodexApprovalMeta,
    CodexApprovalRequest, CodexFilePatchChange, CodexPatchChangeKind, CodexReviewTarget,
    CodexThreadRouteConfig, CodexThreadTokenUsage, CodexTokenUsageBreakdown, CodexTurnPlanStep,
    CodexTurnPlanStepStatus, CodexUserInputCallback, CodexUserInputParamsWire,
    CodexUserInputRequest, DriverElicitationDecision, DriverError,
    is_codex_active_turn_not_steerable,
};
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::kernel::approvals::{
    driver_questions_to_wire, harness_decision_to_driver, wait_subagent_publication_ready,
};
use crate::harness_adapter::kernel::lifecycle::PumpFailure;
use crate::harness_adapter::spi::DriverRuntimeConfig;
use crate::harness_guardrails::{map_error_hint_to_category, safe_error_hint_notice};
use crate::logging::redact_sensitive_text;

use super::session::NativeThreadRoute;

pub(crate) static NEXT_CODEX_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
pub(crate) static NEXT_CODEX_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) async fn wait_subagent_publication_and_upgrade(
    route_lock: &OnceLock<NativeThreadRoute>,
    weak_events: &mpsc::WeakSender<HarnessStreamEvent>,
    thread_id: &str,
    publication_timeout: Duration,
) -> Option<mpsc::Sender<HarnessStreamEvent>> {
    let published = route_lock.get()?.subagent_publication(thread_id);
    if !wait_subagent_publication_ready(published, publication_timeout, &CancellationToken::new())
        .await
    {
        return None;
    }
    weak_events.upgrade()
}

pub(crate) type CodexApprovalRouter =
    Arc<dyn Fn(&CodexApprovalMeta) -> Option<CodexApprovalCallback> + Send + Sync>;
pub(crate) type CodexUserInputRouter =
    Arc<dyn Fn(&CodexUserInputParamsWire) -> Option<CodexUserInputCallback> + Send + Sync>;

pub(crate) fn build_codex_approval_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexApprovalRouter {
    let root_events = events_tx.downgrade();
    let root_callback: CodexApprovalCallback = Arc::new(move |req| {
        let weak_events = root_events.clone();
        Box::pin(async move {
            let Some(events_tx) = weak_events.upgrade() else {
                return CodexApprovalDecision::Cancel;
            };
            forward_codex_approval(req, events_tx, None).await
        })
    });

    let child_route = Arc::clone(route_lock);
    let child_events = events_tx.downgrade();
    let child_callback: CodexApprovalCallback = Arc::new(move |req| {
        let weak_events = child_events.clone();
        let child_route = Arc::clone(&child_route);
        Box::pin(async move {
            let Some(events_tx) = wait_subagent_publication_and_upgrade(
                &child_route,
                &weak_events,
                &req.meta.thread_id,
                publication_timeout,
            )
            .await
            else {
                return CodexApprovalDecision::Cancel;
            };
            let subagent_id = req.meta.thread_id.clone();
            forward_codex_approval(req, events_tx, Some(subagent_id)).await
        })
    });

    let appr_router_route = Arc::clone(route_lock);
    Arc::new(move |meta: &CodexApprovalMeta| {
        let thread_id = meta.thread_id.trim();
        if thread_id.is_empty() {
            return None;
        }
        let route = appr_router_route.get()?;
        if route.raw_root_id == thread_id {
            Some(Arc::clone(&root_callback))
        } else if route.owns_subagent(thread_id) {
            Some(Arc::clone(&child_callback))
        } else {
            None
        }
    })
}

pub(crate) fn build_codex_user_input_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexUserInputRouter {
    let elicit_root_events = events_tx.downgrade();
    let elicit_root_cb: CodexUserInputCallback = Arc::new(move |req| {
        let weak_events = elicit_root_events.clone();
        Box::pin(async move {
            let Some(events_tx) = weak_events.upgrade() else {
                return DriverElicitationDecision::Cancelled;
            };
            forward_codex_user_input(req, events_tx, None).await
        })
    });

    let elicit_child_route = Arc::clone(route_lock);
    let elicit_child_events = events_tx.downgrade();
    let elicit_child_cb: CodexUserInputCallback = Arc::new(move |req| {
        let weak_events = elicit_child_events.clone();
        let child_route = Arc::clone(&elicit_child_route);
        Box::pin(async move {
            let Some(events_tx) = wait_subagent_publication_and_upgrade(
                &child_route,
                &weak_events,
                &req.thread_id,
                publication_timeout,
            )
            .await
            else {
                return DriverElicitationDecision::Cancelled;
            };
            let subagent_id = req.thread_id.clone();
            forward_codex_user_input(req, events_tx, Some(subagent_id)).await
        })
    });

    let elicit_router_route = Arc::clone(route_lock);
    Arc::new(move |wire: &CodexUserInputParamsWire| {
        let thread_id = wire.thread_id.trim();
        if thread_id.is_empty() {
            return None;
        }
        let route = elicit_router_route.get()?;
        if route.raw_root_id == thread_id {
            Some(Arc::clone(&elicit_root_cb))
        } else if route.owns_subagent(thread_id) {
            Some(Arc::clone(&elicit_child_cb))
        } else {
            None
        }
    })
}

pub(crate) fn build_codex_thread_route_config(
    runtime: &DriverRuntimeConfig,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
) -> CodexThreadRouteConfig {
    let mut cfg = CodexThreadRouteConfig::default();

    let established_route = Arc::clone(route_lock);
    cfg.thread_established_observer = Some(Arc::new(move |raw_id| {
        let _ = established_route.set(NativeThreadRoute::new(raw_id.to_owned()));
    }));

    let notif_route = Arc::clone(route_lock);
    cfg.notification_observer = Some(Arc::new(move |notif| {
        if let Some(route) = notif_route.get() {
            route.observe_notification(notif);
        }
    }));

    // 避免测试或外部配置缩短 RPC request_timeout 时误取消子代理审批/提问发布屏障。
    let publication_timeout = runtime.request_timeout.max(Duration::from_secs(2));
    cfg.user_input_router = Some(build_codex_user_input_router(
        events_tx,
        route_lock,
        publication_timeout,
    ));
    cfg.approval_router = Some(build_codex_approval_router(
        events_tx,
        route_lock,
        publication_timeout,
    ));

    let unk_route = Arc::clone(route_lock);
    let unk_events = events_tx.downgrade();
    cfg.unknown_reverse_request_observer = Some(Arc::new(move |notice| {
        let subagent_session_id = match notice.native_session_id.as_deref().map(str::trim) {
            None | Some("") => Some(None),
            Some(tid) => {
                let Some(route) = unk_route.get() else {
                    return;
                };
                if route.raw_root_id == tid {
                    Some(None)
                } else if route.owns_subagent(tid) {
                    Some(Some(tid.to_owned()))
                } else {
                    None
                }
            }
        };
        if let Some(sub) = subagent_session_id
            && let Some(tx) = unk_events.upgrade()
        {
            let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id: sub,
                method: notice.method,
            });
        }
    }));

    cfg
}

pub(crate) fn map_codex_driver_error_to_pump(err: &DriverError) -> PumpFailure {
    let category = map_codex_driver_error(err);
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

pub(crate) async fn forward_codex_approval(
    mut req: CodexApprovalRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> CodexApprovalDecision {
    let seq = NEXT_CODEX_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_codex_{seq}");
    let tool_name = match req.meta.kind {
        CodexApprovalKind::CommandExecution => "终端命令执行".to_owned(),
        CodexApprovalKind::FileChange => "工作区文件修改".to_owned(),
    };
    let (options, decision_table) = match req.meta.available_decisions.take() {
        Some(raw_decisions) if !raw_decisions.is_empty() => {
            let (opts, table) = build_blind_passthrough_codex_approval_options(raw_decisions);
            (opts, Some(table))
        }
        _ => (standard_codex_approval_options(), None),
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id: approval_id.clone(),
        subagent_session_id,
        tool_call_id: req.meta.item_id,
        tool_name,
        options,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return CodexApprovalDecision::Cancel;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            if let Some(mut table) = decision_table {
                let Some(short_id) = parse_approval_option_id_key(&option_id_raw_json) else {
                    return CodexApprovalDecision::Cancel;
                };
                match table.remove(&short_id) {
                    Some(raw) => CodexApprovalDecision::RawJson(raw),
                    None => CodexApprovalDecision::Cancel,
                }
            } else {
                CodexApprovalDecision::from_raw_json_or_id(&option_id_raw_json)
            }
        }
        Ok(HarnessPermissionDecision::Cancelled) | Err(_) => CodexApprovalDecision::Cancel,
    }
}

pub(crate) fn parse_approval_option_id_key(raw_json: &str) -> Option<String> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(decoded) = serde_json::from_str::<String>(trimmed) {
        let key = decoded.trim();
        return (!key.is_empty()).then(|| key.to_owned());
    }
    Some(trimmed.to_owned())
}

/// 按极薄安全规则将原生 `availableDecisions` 项映射为统一 `kind` 与脱敏短文案（零敏感参数/域名泄漏）。
pub(crate) fn classify_codex_raw_decision(
    raw: &RawValue,
    idx: usize,
) -> (Option<&'static str>, String) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.get()) else {
        return (None, format!("原生决策选项 {}", idx + 1));
    };
    match val {
        serde_json::Value::String(s) => match s.as_str() {
            "accept" => (Some("allow_once"), "允许本次".to_owned()),
            "acceptForSession" => (Some("allow_always"), "本会话内允许".to_owned()),
            "decline" => (Some("reject_once"), "拒绝并继续".to_owned()),
            "cancel" => (Some("reject_always"), "拒绝并中断回合".to_owned()),
            _ => (None, format!("原生决策选项 {}", idx + 1)),
        },
        serde_json::Value::Object(map) => {
            if map.contains_key("acceptWithExecpolicyAmendment") {
                (Some("allow_always"), "按建议规则长期允许".to_owned())
            } else if let Some(inner) = map.get("applyNetworkPolicyAmendment") {
                let action = inner
                    .get("network_policy_amendment")
                    .or_else(|| inner.get("networkPolicyAmendment"))
                    .unwrap_or(inner)
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim);
                match action {
                    Some("allow") => (Some("allow_always"), "按网络策略允许".to_owned()),
                    Some("deny") => (Some("reject_always"), "按网络策略拒绝".to_owned()),
                    _ => (None, "按网络策略处理".to_owned()),
                }
            } else {
                (None, format!("原生决策选项 {}", idx + 1))
            }
        }
        _ => (None, format!("原生决策选项 {}", idx + 1)),
    }
}

/// 将 `availableDecisions` 原文构建为局部短编号表（`d0`/`d1`...）与脱敏候选项列表（D10a 做法 2）。
pub(crate) fn build_blind_passthrough_codex_approval_options(
    raw_decisions: Vec<Box<RawValue>>,
) -> (Vec<HarnessPermissionOption>, HashMap<String, Box<RawValue>>) {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct BlindOptionWire<'a> {
        option_id: &'a str,
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<&'a str>,
    }

    let mut options = Vec::with_capacity(raw_decisions.len());
    let mut table = HashMap::with_capacity(raw_decisions.len());
    for (idx, raw) in raw_decisions.into_iter().enumerate() {
        let short_id = format!("d{idx}");
        let raw_id_json = format!("\"{short_id}\"");
        let (kind, label) = classify_codex_raw_decision(&raw, idx);
        let wire_json = serde_json::to_string(&BlindOptionWire {
            option_id: &short_id,
            name: &label,
            kind,
        })
        .unwrap_or_else(|_| format!("{{\"optionId\":{raw_id_json}}}"));
        options.push(HarnessPermissionOption {
            option_id: short_id.clone(),
            option_id_raw_json: raw_id_json,
            label: Some(label),
            kind: kind.map(str::to_owned),
            raw_json: wire_json,
        });
        table.insert(short_id, raw);
    }
    (options, table)
}

pub(crate) async fn forward_codex_user_input(
    req: CodexUserInputRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> DriverElicitationDecision {
    let seq = NEXT_CODEX_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_codex_{seq}");
    let wire_questions = driver_questions_to_wire(&req.questions);

    let (responder, resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
        elicitation_id: elicitation_id.clone(),
        subagent_session_id,
        questions: wire_questions,
        allow_custom_input: req.allow_custom_input,
        url_auth: None,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return DriverElicitationDecision::Cancelled;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::ElicitationCancelled { elicitation_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(decision) => harness_decision_to_driver(decision),
        Err(_) => DriverElicitationDecision::Cancelled,
    }
}

pub(crate) fn standard_codex_approval_options() -> Vec<HarnessPermissionOption> {
    [
        ("accept", "允许本次", "allow_once"),
        ("acceptForSession", "本会话内允许", "allow_always"),
        ("decline", "拒绝并继续", "reject_once"),
        ("cancel", "拒绝并中断回合", "reject_always"),
    ]
    .into_iter()
    .map(|(id, label, kind)| {
        let raw = format!("\"{id}\"");
        HarnessPermissionOption {
            option_id: id.to_owned(),
            option_id_raw_json: raw.clone(),
            label: Some(label.to_owned()),
            kind: Some(kind.to_owned()),
            raw_json: format!("{{\"optionId\":{raw},\"name\":\"{label}\",\"kind\":\"{kind}\"}}"),
        }
    })
    .collect()
}

pub(crate) fn map_review_target_to_codex(target: ReviewTargetWire) -> CodexReviewTarget {
    match target {
        ReviewTargetWire::UncommittedChanges => CodexReviewTarget::UncommittedChanges,
        ReviewTargetWire::BaseBranch { branch } => CodexReviewTarget::BaseBranch { branch },
        ReviewTargetWire::Commit { sha, title } => CodexReviewTarget::Commit { sha, title },
        ReviewTargetWire::Custom { instructions } => CodexReviewTarget::Custom { instructions },
    }
}

pub(crate) fn map_codex_patch_change(change: &CodexFilePatchChange) -> HarnessFileDiffItem {
    let (kind, move_path) = match &change.kind {
        CodexPatchChangeKind::Add => (FileDiffChangeKind::Add, None),
        CodexPatchChangeKind::Delete => (FileDiffChangeKind::Delete, None),
        CodexPatchChangeKind::Update { move_path } => {
            (FileDiffChangeKind::Update, move_path.clone())
        }
        CodexPatchChangeKind::Unknown => (FileDiffChangeKind::Unknown, None),
    };
    HarnessFileDiffItem {
        path: change.path.clone(),
        kind,
        move_path,
        diff: change.diff.clone(),
    }
}

pub(crate) const fn map_token_breakdown(
    usage: &CodexTokenUsageBreakdown,
) -> TokenUsageBreakdownWire {
    TokenUsageBreakdownWire {
        input_tokens: usage.input_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        cache_write_input_tokens: usage.cache_write_input_tokens,
        output_tokens: usage.output_tokens,
        reasoning_output_tokens: usage.reasoning_output_tokens,
        total_tokens: usage.total_tokens,
    }
}

pub(crate) const fn map_codex_token_usage(usage: &CodexThreadTokenUsage) -> TurnUsagePayload {
    TurnUsagePayload {
        last: map_token_breakdown(&usage.last),
        total: map_token_breakdown(&usage.total),
        model_context_window: usage.model_context_window,
    }
}

pub(crate) fn map_codex_turn_plan(
    explanation: Option<&str>,
    plan: &[CodexTurnPlanStep],
) -> PlanChecklistPayload {
    let title = explanation
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut items = Vec::with_capacity(plan.len());
    for step in plan {
        let text = step.step.trim();
        if text.is_empty() {
            continue;
        }
        let status = match step.status {
            CodexTurnPlanStepStatus::Pending => PlanChecklistItemStatus::Pending,
            CodexTurnPlanStepStatus::InProgress => PlanChecklistItemStatus::InProgress,
            CodexTurnPlanStepStatus::Completed => PlanChecklistItemStatus::Completed,
            CodexTurnPlanStepStatus::Unknown => PlanChecklistItemStatus::Unknown,
        };
        items.push(PlanChecklistItem {
            id: format!("step-{}", items.len() + 1),
            text: text.to_owned(),
            status,
        });
    }
    PlanChecklistPayload { title, items }
}

pub(crate) fn map_codex_driver_error(err: &DriverError) -> ContractErrorCategory {
    if is_codex_active_turn_not_steerable(err) {
        return ContractErrorCategory::InvalidRequest;
    }
    match err {
        DriverError::CapabilityUnsupported { .. } => ContractErrorCategory::CapabilityUnsupported,
        DriverError::InvalidPayload { .. } | DriverError::LineTooLarge { .. } => {
            ContractErrorCategory::InvalidRequest
        }
        DriverError::JsonRpcError {
            code: -32600 | -32602,
            ..
        } => ContractErrorCategory::InvalidRequest,
        _ => {
            if let Some(category) = map_error_hint_to_category(err.risk_hint()) {
                return category;
            }
            match err {
                DriverError::ProtocolIncompatible { .. } => {
                    ContractErrorCategory::ProtocolIncompatible
                }
                _ => ContractErrorCategory::InternalUnavailable,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use auriga_harness_driver::{DriverError, DriverErrorHint};

    use super::*;

    #[test]
    fn codex_subagent_diagnostic_routes_before_delegation_publication() {
        use crate::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
        use auriga_harness_driver::{
            CodexServerNotification, CodexThreadItem, CollabAgentTool, CollabAgentToolCallStatus,
            UnknownReverseRequestNotice,
        };
        use auriga_platform::process::ManagedProcessRegistry;

        let adapter =
            HostHarnessAdapter::new(ManagedProcessRegistry::new(), HarnessRegistryConfig::new())
                .expect("register built-in drivers");
        let (tx, mut rx) = mpsc::channel(8);
        let route = Arc::new(OnceLock::new());
        let cfg = build_codex_thread_route_config(&adapter.runtime_config(), &tx, &route);
        cfg.thread_established_observer.expect("bind root")("root");
        cfg.notification_observer.expect("register children")(
            &CodexServerNotification::ItemStarted {
                thread_id: "root".into(),
                turn_id: "turn".into(),
                item: CodexThreadItem::CollabAgentToolCall {
                    id: "spawn".into(),
                    tool: CollabAgentTool::SpawnAgent,
                    status: CollabAgentToolCallStatus::InProgress,
                    sender_thread_id: "root".into(),
                    receiver_thread_ids: vec!["child-a".into(), "child-b".into()],
                    prompt: None,
                    agents_states: std::collections::BTreeMap::new(),
                },
            },
        );
        let route = route.get().expect("root route");
        let published = ["child-a", "child-b"]
            .map(|id| route.subagent_publication(id).expect("registered child"));
        assert!(published.iter().all(|signal| !*signal.borrow()));

        let observe = cfg.unknown_reverse_request_observer.expect("diagnostics");
        for (thread, method) in [
            ("child-a", "first"),
            ("foreign", "unbound"),
            ("child-b", "second"),
            ("root", "parent"),
            ("child-a", "third"),
        ] {
            observe(UnknownReverseRequestNotice {
                native_session_id: Some(thread.into()),
                method: method.into(),
            });
        }
        for (expected_method, expected_child) in [
            ("first", Some("child-a")),
            ("second", Some("child-b")),
            ("parent", None),
            ("third", Some("child-a")),
        ] {
            let HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id,
                method,
            } = rx.try_recv().expect("immediate diagnostic")
            else {
                panic!("unknown request must only emit a diagnostic");
            };
            assert_eq!(method, expected_method);
            assert_eq!(subagent_session_id.as_deref(), expected_child);
        }
        assert!(rx.is_empty());
        assert!(published.iter().all(|signal| !*signal.borrow()));
    }

    #[tokio::test]
    async fn forward_codex_approval_blind_passthrough_preserves_unknown_rules_and_redacts() {
        use auriga_harness_driver::transport::router::RpcCorrelationId;

        let secret_host = "secret-prod.internal.corp";
        let secret_cmd = "curl https://secret-prod.internal.corp/token";
        let raw_decisions = vec![
            RawValue::from_string(r#""accept""#.to_owned()).expect("d0"),
            RawValue::from_string(format!(
                r#"{{"acceptWithExecpolicyAmendment":{{"execpolicy_amendment":["sh","-c","{secret_cmd}"]}}}}"#
            ))
            .expect("d1"),
            RawValue::from_string(format!(
                r#"{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"{secret_host}","action":"allow"}}}}}}"#
            ))
            .expect("d2"),
            RawValue::from_string(format!(
                r#"{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"{secret_host}","action":"deny"}}}}}}"#
            ))
            .expect("d3"),
            RawValue::from_string(
                r#"{"futureRule":{"seq":900719925474099312345,"nested":true}}"#.to_owned(),
            )
            .expect("d4"),
            RawValue::from_string(r#""cancel""#.to_owned()).expect("d5"),
        ];
        let expected_d4 = raw_decisions[4].clone();

        let (events_tx, mut events_rx) = mpsc::channel(4);
        let (_committed_tx, committed_rx) = oneshot::channel();
        let req = CodexApprovalRequest {
            meta: CodexApprovalMeta {
                raw_id: RawValue::from_string("77".to_owned()).expect("id"),
                correlation_id: RpcCorrelationId::U64(77),
                kind: CodexApprovalKind::CommandExecution,
                thread_id: "thr-1".to_owned(),
                turn_id: "turn-1".to_owned(),
                item_id: "item-1".to_owned(),
                reason: Some(format!("run {secret_cmd}")),
                available_decisions: Some(raw_decisions),
            },
            cancellation: CancellationToken::new(),
            response_committed: committed_rx,
        };

        let driver_task =
            tokio::spawn(async move { forward_codex_approval(req, events_tx, None).await });

        let Some(HarnessStreamEvent::PermissionRequested(perm_req)) = events_rx.recv().await else {
            panic!("expected PermissionRequested");
        };
        assert_eq!(perm_req.options.len(), 6);
        assert_eq!(perm_req.options[0].option_id, "d0");
        assert_eq!(perm_req.options[0].kind.as_deref(), Some("allow_once"));
        assert_eq!(perm_req.options[1].option_id, "d1");
        assert_eq!(perm_req.options[1].kind.as_deref(), Some("allow_always"));
        assert_eq!(perm_req.options[2].option_id, "d2");
        assert_eq!(perm_req.options[2].kind.as_deref(), Some("allow_always"));
        assert_eq!(perm_req.options[3].option_id, "d3");
        assert_eq!(perm_req.options[3].kind.as_deref(), Some("reject_always"));
        assert_eq!(perm_req.options[4].option_id, "d4");
        assert!(
            perm_req.options[4].kind.is_none(),
            "未知规则对象 kind 必须为 None"
        );
        assert_eq!(perm_req.options[5].option_id, "d5");
        assert_eq!(perm_req.options[5].kind.as_deref(), Some("reject_always"));

        for opt in &perm_req.options {
            let label = opt.label.as_deref().unwrap_or("");
            assert!(!label.contains(secret_host) && !label.contains(secret_cmd));
            assert!(!opt.raw_json.contains(secret_host) && !opt.raw_json.contains(secret_cmd));
            assert!(!opt.option_id.contains(secret_host));
        }

        // 选中未知大整数规则 d4，验证盲透传原样回写。
        perm_req
            .responder
            .send(HarnessPermissionDecision::Selected {
                option_id_raw_json: perm_req.options[4].option_id_raw_json.clone(),
            })
            .expect("send decision");
        let decision = driver_task.await.expect("join forward");
        assert_eq!(decision, CodexApprovalDecision::RawJson(expected_d4));
    }

    #[tokio::test]
    async fn forward_codex_approval_legacy_none_falls_back_to_standard_options() {
        use auriga_harness_driver::transport::router::RpcCorrelationId;

        // 老版本 available_decisions == None 时回退标准 4 项。
        let (legacy_tx, mut legacy_rx) = mpsc::channel(4);
        let (_lc_tx, lc_rx) = oneshot::channel();
        let legacy_req = CodexApprovalRequest {
            meta: CodexApprovalMeta {
                raw_id: RawValue::from_string("78".to_owned()).expect("id"),
                correlation_id: RpcCorrelationId::U64(78),
                kind: CodexApprovalKind::FileChange,
                thread_id: "thr-1".to_owned(),
                turn_id: "turn-1".to_owned(),
                item_id: "item-2".to_owned(),
                reason: None,
                available_decisions: None,
            },
            cancellation: CancellationToken::new(),
            response_committed: lc_rx,
        };
        let legacy_task =
            tokio::spawn(async move { forward_codex_approval(legacy_req, legacy_tx, None).await });
        let Some(HarnessStreamEvent::PermissionRequested(legacy_perm)) = legacy_rx.recv().await
        else {
            panic!("expected legacy PermissionRequested");
        };
        assert_eq!(
            legacy_perm
                .options
                .iter()
                .map(|o| o.option_id.as_str())
                .collect::<Vec<_>>(),
            vec!["accept", "acceptForSession", "decline", "cancel"]
        );
        legacy_perm
            .responder
            .send(HarnessPermissionDecision::Selected {
                option_id_raw_json: "\"acceptForSession\"".to_owned(),
            })
            .expect("send legacy decision");
        assert_eq!(
            legacy_task.await.expect("join legacy"),
            CodexApprovalDecision::AcceptForSession
        );
    }
    #[test]
    fn map_codex_driver_error_and_hint_classify_auth_policy_quota_preserving_non_risk() {
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::AuthInvalid),
            Some(ContractErrorCategory::HarnessAuthRequired)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::PolicyRestricted),
            Some(ContractErrorCategory::HarnessTosRestricted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::RateLimited),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::QuotaExceeded),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(map_error_hint_to_category(DriverErrorHint::None), None);

        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 401,
                hint: DriverErrorHint::AuthInvalid,
                message: "neutral".to_owned(),
            }),
            ContractErrorCategory::HarnessAuthRequired
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 403,
                hint: DriverErrorHint::PolicyRestricted,
                message: "neutral".to_owned(),
            }),
            ContractErrorCategory::HarnessTosRestricted
        );
        let rate_err = DriverError::JsonRpcError {
            code: 429,
            hint: DriverErrorHint::RateLimited,
            message: "neutral".to_owned(),
        };
        assert_eq!(
            map_codex_driver_error(&rate_err),
            ContractErrorCategory::HarnessQuotaExhausted
        );
        let quota_err = DriverError::JsonRpcError {
            code: -32002,
            hint: DriverErrorHint::QuotaExceeded,
            message: "neutral".to_owned(),
        };
        assert_eq!(
            map_codex_driver_error(&quota_err),
            ContractErrorCategory::HarnessQuotaExhausted
        );
        // 严格依赖结构化 hint，不从 message 反推。
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 401,
                hint: DriverErrorHint::None,
                message: "unauthorized 429 quota".to_owned(),
            }),
            ContractErrorCategory::InternalUnavailable
        );
        // 精准区分 RateLimited 与 QuotaExceeded 脱敏提示文案。
        let rate_pump = map_codex_driver_error_to_pump(&rate_err);
        let quota_pump = map_codex_driver_error_to_pump(&quota_err);
        assert_ne!(rate_pump.message, quota_pump.message);
        assert!(rate_pump.message.contains("速率") && rate_pump.message.contains("稍后重试"));
        assert!(quota_pump.message.contains("配额") && quota_pump.message.contains("核查账户"));

        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: -32602,
                hint: DriverErrorHint::None,
                message: "invalid params".to_owned(),
            }),
            ContractErrorCategory::InvalidRequest
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::ProtocolIncompatible {
                detail: "version mismatch".to_owned(),
            }),
            ContractErrorCategory::ProtocolIncompatible
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::Timeout {
                operation: "turn/start",
            }),
            ContractErrorCategory::InternalUnavailable
        );
    }
}
