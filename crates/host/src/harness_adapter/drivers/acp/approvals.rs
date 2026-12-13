//! 标准 ACP 反向权限审批透传、结构化提问转发与驱动错误映射。

use super::session::NativeSessionRoute;
use crate::harness_adapter::kernel::approvals::{ReverseTarget, driver_questions_to_wire};
use crate::harness_guardrails::map_error_hint_to_category;
use crate::logging::redact_sensitive_text;
use auriga_control_plane::ports::harness::{
    HarnessElicitationUrlAuth, HarnessPermissionDecision, HarnessPermissionOption,
    HarnessStreamEvent,
};
use auriga_harness_protocol::{
    AcpDriverError, AcpElicitationPayload, AcpElicitationRequest, AcpElicitationRouter,
    AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest, DriverElicitationDecision,
    PermissionDecisionOutcome, PermissionRouter,
};
use auriga_protocol::{ContractErrorCategory, ElicitationUrlAuthWire};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;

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
    target: ReverseTarget,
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

    let decision = target
        .permission(
            req.cancellation,
            req.response_committed,
            approval_id,
            tool_call_id,
            tool_name,
            options,
        )
        .await;
    let outcome = match decision {
        Some(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            if let Ok(raw) = RawValue::from_string(option_id_raw_json) {
                PermissionDecisionOutcome::Selected { option_id: raw }
            } else {
                PermissionDecisionOutcome::Cancelled
            }
        }
        Some(HarnessPermissionDecision::Cancelled) | None => PermissionDecisionOutcome::Cancelled,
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

fn reverse_target(
    root: &NativeSessionRoute,
    events: &mpsc::WeakSender<HarnessStreamEvent>,
    id: &str,
    timeout: Duration,
) -> Option<ReverseTarget> {
    root.reverse_requests.target(
        events,
        &root.id,
        id,
        || root.subagent_publication(id),
        timeout,
    )
}

pub(crate) fn build_acp_permission_router(
    native_root: Arc<OnceLock<NativeSessionRoute>>,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    publication_timeout: Duration,
) -> PermissionRouter {
    let events = events_tx.downgrade();
    Arc::new(move |params| {
        let target = reverse_target(
            native_root.get()?,
            &events,
            &params.session_id,
            publication_timeout,
        )?;
        Some(Arc::new(move |req| {
            Box::pin(forward_permission_request(req, target.clone()))
        }))
    })
}

pub(crate) fn build_acp_elicitation_router(
    native_root: Arc<OnceLock<NativeSessionRoute>>,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    publication_timeout: Duration,
) -> AcpElicitationRouter {
    let events = events_tx.downgrade();
    Arc::new(move |params| {
        let root = native_root.get()?;
        let source = if params.session_id.trim() == root.id {
            &root.id
        } else {
            &params.session_id
        };
        let target = reverse_target(root, &events, source, publication_timeout)?;
        Some(Arc::new(move |req| {
            Box::pin(forward_elicitation_request(req, target.clone()))
        }))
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
    target: ReverseTarget,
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

    target
        .elicitation(
            req.cancellation,
            req.response_committed,
            elicitation_id,
            wire_questions,
            allow_custom_input,
            url_auth,
        )
        .await
}

pub(crate) fn map_driver_error(err: &AcpDriverError) -> ContractErrorCategory {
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
        | AcpDriverError::ShutdownFailed { .. } => map_error_hint_to_category(err.risk_hint())
            .unwrap_or(ContractErrorCategory::InternalUnavailable),
    }
}
