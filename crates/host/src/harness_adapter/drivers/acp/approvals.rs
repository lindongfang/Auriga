//! 标准 ACP 反向权限审批透传、结构化提问转发与驱动错误映射。

use super::session::NativeSessionRoute;
use crate::harness_adapter::kernel::approvals::{
    driver_questions_to_wire, harness_decision_to_driver, wait_subagent_publication_ready,
};
use crate::harness_guardrails::map_risk_signal_to_category;
use crate::logging::redact_sensitive_text;
use auriga_contract::{ContractErrorCategory, ElicitationUrlAuthWire};
use auriga_control_plane::ports::harness::{
    HarnessElicitationDecision, HarnessElicitationRequest, HarnessElicitationUrlAuth,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessStreamEvent,
};
use auriga_harness_driver::{
    AcpDriverError, AcpElicitationCallback, AcpElicitationPayload, AcpElicitationRequest,
    AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest, DriverElicitationDecision,
    PermissionDecisionOutcome,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

pub(crate) static NEXT_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
pub(crate) static NEXT_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawToolCallMeta {
    #[serde(default)]
    tool_call_id: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RawPermissionOption<'a> {
    #[serde(borrow, rename = "optionId")]
    option_id: &'a RawValue,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

pub(crate) fn extract_redacted_tool_meta(tool_call_raw: &RawValue, seq: u64) -> (String, String) {
    let parsed = serde_json::from_str::<RawToolCallMeta>(tool_call_raw.get()).ok();
    let raw_id = parsed
        .as_ref()
        .and_then(|m| m.tool_call_id.as_ref().or(m.id.as_ref()))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map_or_else(|| format!("tc_{seq}"), str::to_owned);
    let raw_name = parsed
        .as_ref()
        .and_then(|m| {
            m.tool_name
                .as_ref()
                .or(m.tool.as_ref())
                .or(m.name.as_ref())
                .or(m.kind.as_ref())
        })
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map_or_else(|| "tool".to_owned(), str::to_owned);
    (
        redact_sensitive_text(&raw_id),
        redact_sensitive_text(&raw_name),
    )
}

pub(crate) fn parse_permission_options(
    raw_options: &[Box<RawValue>],
) -> Option<Vec<HarnessPermissionOption>> {
    let mut out = Vec::with_capacity(raw_options.len());
    for raw_opt in raw_options {
        let raw_json = raw_opt.get().to_owned();
        let parsed = serde_json::from_str::<RawPermissionOption<'_>>(&raw_json).ok()?;
        let option_id_raw_json = parsed.option_id.get().to_owned();
        let option_id = serde_json::from_str::<String>(&option_id_raw_json)
            .unwrap_or_else(|_| option_id_raw_json.clone());
        let label = parsed
            .label
            .or(parsed.name)
            .map(|s| redact_sensitive_text(&s));
        let kind = parsed.kind.map(|s| redact_sensitive_text(&s));
        out.push(HarnessPermissionOption {
            option_id,
            option_id_raw_json,
            label,
            kind,
            raw_json,
        });
    }
    if out.is_empty() { None } else { Some(out) }
}

pub(crate) async fn forward_permission_request(
    req: AcpPermissionRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> AcpPermissionDecision {
    tracing::debug!("acp_tool_update");
    let seq = NEXT_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_{seq}");
    let Some((tool_call_id, tool_name)) = req
        .params
        .tool_call()
        .map(|raw| extract_redacted_tool_meta(raw, seq))
    else {
        return cancelled_permission();
    };
    let Some(options) = parse_permission_options(&req.params.options) else {
        return cancelled_permission();
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id: approval_id.clone(),
        subagent_session_id,
        tool_call_id,
        tool_name,
        options,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return cancelled_permission();
    }

    // 此任务通过驱动的提交回执结束，独立于可能被对端取消的审批回调。
    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                .await;
        }
    });
    let outcome = match resp_rx.await {
        Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            if let Ok(raw) = RawValue::from_string(option_id_raw_json) {
                PermissionDecisionOutcome::Selected { option_id: raw }
            } else {
                PermissionDecisionOutcome::Cancelled
            }
        }
        Ok(HarnessPermissionDecision::Cancelled) | Err(_) => PermissionDecisionOutcome::Cancelled,
    };

    AcpPermissionDecision {
        outcome,
        extra: BTreeMap::new(),
    }
}

pub(crate) fn cancelled_permission() -> AcpPermissionDecision {
    AcpPermissionDecision {
        outcome: PermissionDecisionOutcome::Cancelled,
        extra: BTreeMap::new(),
    }
}

pub(crate) fn build_acp_elicitation_router(
    native_root: Arc<OnceLock<NativeSessionRoute>>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    publication_timeout: Duration,
) -> auriga_harness_driver::AcpElicitationRouter {
    let root_events = events_tx.clone();
    let root_cb: AcpElicitationCallback = Arc::new(move |req| {
        let events_tx = root_events.clone();
        Box::pin(async move { forward_elicitation_request(req, events_tx, None).await })
    });
    let child_root = Arc::clone(&native_root);
    let child_cb: AcpElicitationCallback = Arc::new(move |req| {
        let events_tx = events_tx.clone();
        let child_root = Arc::clone(&child_root);
        Box::pin(async move {
            let published = child_root
                .get()
                .and_then(|root| root.subagent_publication(&req.params.session_id));
            if !wait_subagent_publication_ready(
                published,
                publication_timeout,
                &CancellationToken::new(),
            )
            .await
            {
                return DriverElicitationDecision::Cancelled;
            }
            let subagent_session_id = req.params.session_id.clone();
            forward_elicitation_request(req, events_tx, Some(subagent_session_id)).await
        })
    });
    Arc::new(move |req| {
        let session_id = req.session_id.trim();
        if session_id.is_empty() {
            return None;
        }
        let root = native_root.get()?;
        if root.id == session_id {
            Some(Arc::clone(&root_cb))
        } else if root.owns_subagent(session_id) {
            Some(Arc::clone(&child_cb))
        } else {
            None
        }
    })
}

/// 将 ACP 未知反向请求与被拦截外部认证 URL 通知挂载到事件流中（仅路由当前会话及已发布子代理）。
pub(crate) fn attach_acp_diagnostic_observers(
    cfg: &mut AcpLaunchConfig,
    native_root: &Arc<OnceLock<NativeSessionRoute>>,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
) {
    let unk_root = Arc::clone(native_root);
    let unk_events = events_tx.downgrade();
    cfg.unknown_reverse_request_observer = Some(Arc::new(move |notice| {
        let Some(tx) = unk_events.upgrade() else {
            return;
        };
        match resolve_acp_notice_target(&unk_root, notice.native_session_id.as_deref()) {
            NoticeRouteTarget::Root => {
                let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                    subagent_session_id: None,
                    method: notice.method,
                });
            }
            NoticeRouteTarget::Subagent(sub) => {
                let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                    subagent_session_id: Some(sub),
                    method: notice.method,
                });
            }
            NoticeRouteTarget::Ignore => {}
        }
    }));
    let blocked_root = Arc::clone(native_root);
    let blocked_events = events_tx.downgrade();
    cfg.blocked_url_auth_observer = Some(Arc::new(move |notice| {
        let Some(tx) = blocked_events.upgrade() else {
            return;
        };
        match resolve_acp_notice_target(&blocked_root, notice.native_session_id.as_deref()) {
            NoticeRouteTarget::Root => {
                let _ = tx.try_send(HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id: None,
                    summary: notice.reason.safe_summary().to_owned(),
                });
            }
            NoticeRouteTarget::Subagent(sub) => {
                let _ = tx.try_send(HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id: Some(sub),
                    summary: notice.reason.safe_summary().to_owned(),
                });
            }
            NoticeRouteTarget::Ignore => {}
        }
    }));
}

enum NoticeRouteTarget {
    Root,
    Subagent(String),
    Ignore,
}

fn resolve_acp_notice_target(
    native_root: &Arc<OnceLock<NativeSessionRoute>>,
    native_session_id: Option<&str>,
) -> NoticeRouteTarget {
    let trimmed = native_session_id.map(str::trim).filter(|s| !s.is_empty());
    let Some(sid) = trimmed else {
        return NoticeRouteTarget::Root;
    };
    let Some(root) = native_root.get() else {
        return NoticeRouteTarget::Ignore;
    };
    if root.id == sid {
        NoticeRouteTarget::Root
    } else if root.owns_subagent(sid) {
        NoticeRouteTarget::Subagent(sid.to_owned())
    } else {
        NoticeRouteTarget::Ignore
    }
}

pub(crate) async fn forward_elicitation_request(
    req: AcpElicitationRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> DriverElicitationDecision {
    let seq = NEXT_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_{seq}");
    let (wire_questions, allow_custom_input, url_auth) = match req.payload {
        AcpElicitationPayload::Form {
            questions,
            allow_custom_input,
        } => (
            driver_questions_to_wire(&questions),
            allow_custom_input,
            None,
        ),
        AcpElicitationPayload::UrlAuth {
            validated_url,
            message,
            ..
        } => {
            let wire = ElicitationUrlAuthWire {
                scheme: validated_url.scheme().to_owned(),
                display_origin: validated_url.display_origin().to_owned(),
                display_host: validated_url.display_host().to_owned(),
                display_path: validated_url.display_path().to_owned(),
                has_query_params: validated_url.has_query_params(),
                message,
                browser_opened: false,
            };
            (
                Vec::new(),
                false,
                Some(HarnessElicitationUrlAuth {
                    wire,
                    raw_url: validated_url.as_str().to_owned(),
                }),
            )
        }
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
        elicitation_id: elicitation_id.clone(),
        subagent_session_id,
        questions: wire_questions,
        allow_custom_input,
        url_auth,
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

pub(crate) fn map_driver_error(err: &AcpDriverError) -> ContractErrorCategory {
    if let Some(signal) = err.risk_signal() {
        return map_risk_signal_to_category(signal);
    }
    match err {
        AcpDriverError::CapabilityUnsupported { .. } => {
            ContractErrorCategory::CapabilityUnsupported
        }
        AcpDriverError::ProtocolIncompatible { .. } => ContractErrorCategory::ProtocolIncompatible,
        AcpDriverError::InvalidPayload { .. } | AcpDriverError::LineTooLarge { .. } => {
            ContractErrorCategory::InvalidRequest
        }
        AcpDriverError::ProcessSpawnFailed { .. }
        | AcpDriverError::TransportClosed { .. }
        | AcpDriverError::Timeout { .. }
        | AcpDriverError::JsonRpcError { .. }
        | AcpDriverError::ShutdownFailed { .. } => ContractErrorCategory::InternalUnavailable,
    }
}
