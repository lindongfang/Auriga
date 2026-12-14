//! Codex 反向权限审批盲透传、结构化提问转发与协议错误分类映射。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::model::{
    DriverError as DriverFault, FileDiffChangeKind, PlanChecklistItem, PlanChecklistItemStatus,
    PlanChecklistPayload, ReviewTarget, TokenUsageBreakdown, TurnUsagePayload,
};
use crate::model::{
    HarnessFileDiffItem, HarnessPermissionDecision, HarnessPermissionOption, HarnessStreamEvent,
};
use auriga_harness_protocol::{
    CodexApprovalDecision, CodexApprovalKind, CodexApprovalRequest, CodexApprovalRouter,
    CodexFilePatchChange, CodexPatchChangeKind, CodexReviewTarget, CodexThreadRouteConfig,
    CodexThreadTokenUsage, CodexTokenUsageBreakdown, CodexTurnPlanStep, CodexTurnPlanStepStatus,
    CodexUserInputRequest, CodexUserInputRouter, DriverElicitationDecision,
    DriverError as ProtocolError, is_codex_active_turn_not_steerable,
};
use auriga_platform::random::generate_host_boot_id;
use serde_json::value::RawValue;
use tokio::sync::mpsc;

use crate::harness_adapter::kernel::approvals::{ReverseTarget, driver_questions_to_wire};
use crate::harness_adapter::kernel::lifecycle::PumpFailure;
use crate::harness_adapter::spi::DriverRuntimeConfig;
use crate::harness_guardrails::{map_error_hint_to_category, safe_error_hint_notice};
use crate::logging::redact_sensitive_text;

use super::session::NativeThreadRoute;

pub(crate) static NEXT_CODEX_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn reverse_target(
    route: &NativeThreadRoute,
    events: &mpsc::WeakSender<HarnessStreamEvent>,
    id: &str,
    timeout: Duration,
) -> Option<ReverseTarget> {
    let id = if id.trim() == route.raw_root_id {
        &route.raw_root_id
    } else {
        id
    };
    route.reverse_requests.target(
        events,
        &route.raw_root_id,
        id,
        || route.subagent_publication(id),
        timeout,
    )
}

pub(crate) fn build_codex_approval_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexApprovalRouter {
    let events = events_tx.downgrade();
    let route = Arc::clone(route_lock);
    Arc::new(move |meta| {
        let target = reverse_target(route.get()?, &events, &meta.thread_id, publication_timeout)?;
        Some(Arc::new(move |req| {
            Box::pin(forward_codex_approval(req, target.clone()))
        }))
    })
}

pub(crate) fn build_codex_user_input_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexUserInputRouter {
    let events = events_tx.downgrade();
    let route = Arc::clone(route_lock);
    Arc::new(move |wire| {
        let target = reverse_target(route.get()?, &events, &wire.thread_id, publication_timeout)?;
        Some(Arc::new(move |req| {
            Box::pin(forward_codex_user_input(req, target.clone()))
        }))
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

pub(crate) fn map_codex_driver_error_to_pump(err: &ProtocolError) -> PumpFailure {
    let category = map_codex_driver_error(err);
    if matches!(
        category,
        DriverFault::HarnessAuthRequired
            | DriverFault::HarnessTosRestricted
            | DriverFault::HarnessQuotaExhausted
    ) && let Some(notice) = safe_error_hint_notice(err.risk_hint())
    {
        return PumpFailure::new(category, notice);
    }
    PumpFailure::new(category, redact_sensitive_text(&err.to_string()))
}

pub(crate) async fn forward_codex_approval(
    mut req: CodexApprovalRequest,
    target: ReverseTarget,
) -> CodexApprovalDecision {
    // 审计随会话跨进程保留，r 前缀将新编号与旧十进制序号隔离。
    let Ok(hi) = generate_host_boot_id() else {
        return CodexApprovalDecision::Cancel;
    };
    let Ok(lo) = generate_host_boot_id() else {
        return CodexApprovalDecision::Cancel;
    };
    let approval_id = format!("appr_codex_r{hi:016x}{lo:016x}");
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

    let decision = target
        .permission(
            req.cancellation,
            req.response_committed,
            approval_id,
            req.meta.item_id,
            tool_name,
            options,
        )
        .await;
    match decision {
        Some(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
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
        Some(HarnessPermissionDecision::Cancelled) | None => CodexApprovalDecision::Cancel,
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
    target: ReverseTarget,
) -> DriverElicitationDecision {
    let seq = NEXT_CODEX_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_codex_{seq}");
    let wire_questions = driver_questions_to_wire(&req.questions);

    target
        .elicitation(
            req.cancellation,
            req.response_committed,
            elicitation_id,
            wire_questions,
            req.allow_custom_input,
            None,
        )
        .await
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

pub(crate) fn map_review_target_to_codex(target: ReviewTarget) -> CodexReviewTarget {
    match target {
        ReviewTarget::UncommittedChanges => CodexReviewTarget::UncommittedChanges,
        ReviewTarget::BaseBranch { branch } => CodexReviewTarget::BaseBranch { branch },
        ReviewTarget::Commit { sha, title } => CodexReviewTarget::Commit { sha, title },
        ReviewTarget::Custom { instructions } => CodexReviewTarget::Custom { instructions },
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

pub(crate) const fn map_token_breakdown(usage: &CodexTokenUsageBreakdown) -> TokenUsageBreakdown {
    TokenUsageBreakdown {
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

pub(crate) fn map_codex_driver_error(err: &ProtocolError) -> DriverFault {
    if is_codex_active_turn_not_steerable(err) {
        return DriverFault::InvalidRequest;
    }
    match err {
        ProtocolError::Launch(f) => crate::failure::launch(*f),
        ProtocolError::CapabilityUnsupported { .. } => DriverFault::CapabilityUnsupported,
        ProtocolError::InvalidPayload { .. } | ProtocolError::LineTooLarge { .. } => {
            DriverFault::InvalidRequest
        }
        ProtocolError::JsonRpcError {
            code: -32600 | -32602,
            ..
        } => DriverFault::InvalidRequest,
        _ => {
            if let Some(category) = map_error_hint_to_category(err.risk_hint()) {
                return category;
            }
            match err {
                ProtocolError::ProtocolIncompatible { .. } => DriverFault::ProtocolIncompatible,
                _ => DriverFault::InternalUnavailable,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use auriga_harness_protocol::{
        CodexApprovalMeta, DriverError as ProtocolError, DriverErrorHint,
    };
    use tokio::sync::oneshot;
    use tokio_util::sync::CancellationToken;

    use super::*;

    #[test]
    fn codex_subagent_diagnostic_routes_before_delegation_publication() {
        use crate::harness_adapter::drivers::codex::CodexDescriptor;

        use auriga_harness_protocol::{
            CodexServerNotification, CodexThreadItem, CollabAgentTool, CollabAgentToolCallStatus,
            UnknownReverseRequestNotice,
        };

        let runtime = DriverRuntimeConfig {
            descriptor: Arc::new(CodexDescriptor),
            registry: auriga_platform::process::ManagedProcessRegistry::new(),
            login_env: Arc::new(crate::login_env::LoginEnvProvider::ready(
                auriga_platform::env::LoginEnvSnapshot::from_filtered_map(
                    std::collections::BTreeMap::new(),
                ),
            )),
            request_timeout: std::time::Duration::from_secs(5),
            turn_idle_timeout: Duration::from_secs(600),
            approval_timeout: None,
            soft_cancel_grace_timeout: Duration::from_secs(5),
            staging_base: None,
            attachment_guard: None,
            attachment_budget: crate::harness_adapter::BlobPromptBudget::for_max_line_bytes(
                auriga_harness_protocol::MAX_CODEX_LINE_BYTES,
            ),
            runtime_store: Arc::new(crate::harness_guardrails::HarnessRuntimeStore::in_memory()),
            shutdown_token: tokio_util::sync::CancellationToken::new(),
            staged_attachment_cleanup_delay:
                crate::harness_adapter::kernel::attachments::DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        };

        let (tx, mut rx) = mpsc::channel(8);
        let route = Arc::new(OnceLock::new());
        let cfg = build_codex_thread_route_config(&runtime, &tx, &route);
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
        use auriga_harness_protocol::transport::router::RpcCorrelationId;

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

        let route = Arc::new(OnceLock::from(NativeThreadRoute::new("thr-1".into())));
        let router = build_codex_approval_router(&events_tx, &route, Duration::from_secs(2));
        let driver_task = tokio::spawn(router(&req.meta).expect("approval")(req));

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
    async fn reverse_receipt_cancel_while_waiting_for_queue_capacity() {
        use auriga_harness_protocol::transport::router::RpcCorrelationId;

        let (events, mut rx) = mpsc::channel(1);
        events
            .try_send(HarnessStreamEvent::TurnIdleWarningCleared)
            .expect("fill");
        let route = Arc::new(OnceLock::from(NativeThreadRoute::new("root".into())));
        let router = build_codex_approval_router(&events, &route, Duration::from_secs(2));
        let (_commit, response_committed) = oneshot::channel();
        let cancellation = CancellationToken::new();
        let req = CodexApprovalRequest {
            meta: CodexApprovalMeta {
                raw_id: RawValue::from_string("73".into()).expect("id"),
                correlation_id: RpcCorrelationId::U64(73),
                kind: CodexApprovalKind::FileChange,
                thread_id: "root".into(),
                turn_id: "turn".into(),
                item_id: "item".into(),
                reason: None,
                available_decisions: None,
            },
            cancellation: cancellation.clone(),
            response_committed,
        };
        let mut pending = router(&req.meta).expect("root callback")(req);
        tokio::select! {
            biased;
            _ = &mut pending => panic!("must wait for capacity"),
            () = std::future::ready(()) => {}
        }
        cancellation.cancel();
        let decision = tokio::time::timeout(Duration::from_secs(1), pending)
            .await
            .expect("cancellation must release blocked request");
        assert_eq!(decision, CodexApprovalDecision::Cancel);
        assert!(matches!(
            rx.try_recv(),
            Ok(HarnessStreamEvent::TurnIdleWarningCleared)
        ));
        assert!(rx.is_empty());
    }

    #[tokio::test]
    async fn forward_codex_approval_legacy_none_falls_back_to_standard_options() {
        use auriga_harness_protocol::transport::router::RpcCorrelationId;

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
        let route = Arc::new(OnceLock::from(NativeThreadRoute::new("thr-1".into())));
        let router = build_codex_approval_router(&legacy_tx, &route, Duration::from_secs(2));
        let legacy_task = tokio::spawn(router(&legacy_req.meta).expect("approval")(legacy_req));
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
            Some(DriverFault::HarnessAuthRequired)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::PolicyRestricted),
            Some(DriverFault::HarnessTosRestricted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::RateLimited),
            Some(DriverFault::HarnessQuotaExhausted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::QuotaExceeded),
            Some(DriverFault::HarnessQuotaExhausted)
        );
        assert_eq!(map_error_hint_to_category(DriverErrorHint::None), None);

        assert_eq!(
            map_codex_driver_error(&ProtocolError::JsonRpcError {
                code: 401,
                hint: DriverErrorHint::AuthInvalid,
                message: "neutral".to_owned(),
            }),
            DriverFault::HarnessAuthRequired
        );
        assert_eq!(
            map_codex_driver_error(&ProtocolError::JsonRpcError {
                code: 403,
                hint: DriverErrorHint::PolicyRestricted,
                message: "neutral".to_owned(),
            }),
            DriverFault::HarnessTosRestricted
        );
        let rate_err = ProtocolError::JsonRpcError {
            code: 429,
            hint: DriverErrorHint::RateLimited,
            message: "neutral".to_owned(),
        };
        assert_eq!(
            map_codex_driver_error(&rate_err),
            DriverFault::HarnessQuotaExhausted
        );
        let quota_err = ProtocolError::JsonRpcError {
            code: -32002,
            hint: DriverErrorHint::QuotaExceeded,
            message: "neutral".to_owned(),
        };
        assert_eq!(
            map_codex_driver_error(&quota_err),
            DriverFault::HarnessQuotaExhausted
        );
        // 严格依赖结构化 hint，不从 message 反推。
        assert_eq!(
            map_codex_driver_error(&ProtocolError::JsonRpcError {
                code: 401,
                hint: DriverErrorHint::None,
                message: "unauthorized 429 quota".to_owned(),
            }),
            DriverFault::InternalUnavailable
        );
        // 精准区分 RateLimited 与 QuotaExceeded 脱敏提示文案。
        let rate_pump = map_codex_driver_error_to_pump(&rate_err);
        let quota_pump = map_codex_driver_error_to_pump(&quota_err);
        assert_ne!(rate_pump.message, quota_pump.message);
        assert!(rate_pump.message.contains("速率") && rate_pump.message.contains("稍后重试"));
        assert!(quota_pump.message.contains("配额") && quota_pump.message.contains("核查账户"));

        assert_eq!(
            map_codex_driver_error(&ProtocolError::JsonRpcError {
                code: -32602,
                hint: DriverErrorHint::None,
                message: "invalid params".to_owned(),
            }),
            DriverFault::InvalidRequest
        );
        assert_eq!(
            map_codex_driver_error(&ProtocolError::ProtocolIncompatible {
                detail: "version mismatch".to_owned(),
            }),
            DriverFault::ProtocolIncompatible
        );
        assert_eq!(
            map_codex_driver_error(&ProtocolError::Timeout {
                operation: "turn/start",
            }),
            DriverFault::InternalUnavailable
        );
    }
}
