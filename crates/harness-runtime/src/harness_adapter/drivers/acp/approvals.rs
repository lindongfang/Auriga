//! 标准 ACP 反向权限审批透传、结构化提问转发与驱动错误映射。

use super::session::NativeSessionRoute;
use crate::harness_adapter::kernel::approvals::{
    ReverseTarget, approval_id, driver_questions_to_wire,
};
use crate::harness_guardrails::map_error_hint_to_category;
use crate::logging::redact_sensitive_text;
use crate::model::{DriverError, ElicitationUrlAuth};
use crate::model::{
    HarnessElicitationUrlAuth, HarnessPermissionDecision, HarnessPermissionOption,
    HarnessStreamEvent,
};
use auriga_harness_protocol::engines::acp::approval::{PermissionOption, ToolMeta};
use auriga_harness_protocol::engines::acp::external_auth::ExternalAuthUrlError;
use auriga_harness_protocol::{
    AcpDriverError, AcpElicitationPayload, AcpElicitationRequest, AcpElicitationRouter,
    AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest, DriverElicitationDecision,
    PermissionDecisionOutcome, PermissionRouter,
};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;

pub(crate) static NEXT_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
pub(crate) static NEXT_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn extract_redacted_tool_meta(tool_call_raw: &RawValue, seq: u64) -> (String, String) {
    let meta = ToolMeta::parse(tool_call_raw);
    let id = meta
        .id
        .as_deref()
        .map_or_else(|| format!("tc_{seq}"), redact_sensitive_text);
    let name = redact_sensitive_text(meta.name.as_deref().unwrap_or("tool"));
    (id, name)
}

fn parse_permission_options(raw_options: &[Box<RawValue>]) -> Option<Vec<HarnessPermissionOption>> {
    if raw_options.is_empty() {
        return None;
    }
    let options = raw_options
        .iter()
        .map(|raw| {
            let option = PermissionOption::parse(raw)?;
            Some(HarnessPermissionOption {
                option_id: option.id,
                option_id_raw_json: option.id_raw.get().to_owned(),
                label: option.label.as_deref().map(redact_sensitive_text),
                kind: option.kind.as_deref().map(redact_sensitive_text),
                raw_json: option.raw.get().to_owned(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    // 客户端只回传字符串标识。原始类型或转义不同的两个选项也可能映射成同一个值。
    let mut ids = BTreeSet::new();
    if !options.iter().all(|opt| ids.insert(opt.option_id.as_str())) {
        return None;
    }
    Some(options)
}

pub(crate) async fn forward_permission_request(
    req: AcpPermissionRequest,
    target: ReverseTarget,
) -> AcpPermissionDecision {
    tracing::debug!("acp_tool_update");
    let seq = NEXT_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let Some(approval_id) = approval_id("appr", seq) else {
        return cancelled_permission();
    };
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
    let selected = match decision {
        Some(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            Some(option_id_raw_json)
        }
        Some(HarnessPermissionDecision::Cancelled) | None => None,
    };
    let outcome = PermissionDecisionOutcome::from_selection(selected);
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

fn blocked_url_summary(reason: ExternalAuthUrlError) -> &'static str {
    match reason {
        ExternalAuthUrlError::Empty => "外部授权请求缺少目标链接，已安全取消。",
        ExternalAuthUrlError::TooLong => "外部授权链接长度超出安全上限，已安全拦截。",
        ExternalAuthUrlError::ControlOrWhitespace => {
            "外部授权链接包含非法控制字符或空白字符，已安全拦截。"
        }
        ExternalAuthUrlError::ContainsBackslash => "外部授权链接包含反斜杠字符，已安全拦截。",
        ExternalAuthUrlError::UnsupportedScheme => {
            "外部授权链接使用了不受支持的危险协议（仅允许 https:// 或本机 http://localhost），已安全拦截。"
        }
        ExternalAuthUrlError::MissingOrInvalidHost => {
            "外部授权链接缺少合法域名或 IP 主机，已安全拦截。"
        }
        ExternalAuthUrlError::UserinfoForbidden => {
            "外部授权链接包含敏感身份前缀（@），存在钓鱼风险，已安全拦截。"
        }
        ExternalAuthUrlError::DisallowedHttpHost => {
            "非加密 http:// 外部授权链接仅限本机回环地址（localhost / 127.0.0.1 / [::1]），已安全拦截。"
        }
        ExternalAuthUrlError::InvalidPort => "外部授权链接包含非法端口号，已安全拦截。",
        ExternalAuthUrlError::NonAsciiHost => {
            "外部授权链接主机名包含非 ASCII 字符，存在同形欺骗风险，已安全拦截。"
        }
    }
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
                    summary: blocked_url_summary(notice.reason).to_owned(),
                });
            }
            NoticeRouteTarget::Subagent(sub) => {
                let _ = tx.try_send(HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id: Some(sub),
                    summary: blocked_url_summary(notice.reason).to_owned(),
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
            let wire = ElicitationUrlAuth {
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

pub(crate) fn map_driver_error(err: &AcpDriverError) -> DriverError {
    match err {
        AcpDriverError::CapabilityUnsupported { .. } => DriverError::CapabilityUnsupported,
        AcpDriverError::ProtocolIncompatible { .. } => DriverError::ProtocolIncompatible,
        AcpDriverError::InvalidPayload { .. } | AcpDriverError::LineTooLarge { .. } => {
            DriverError::InvalidRequest
        }
        AcpDriverError::Launch(f) => crate::failure::launch(*f),
        AcpDriverError::ProcessSpawnFailed { .. }
        | AcpDriverError::TransportClosed { .. }
        | AcpDriverError::Timeout { .. }
        | AcpDriverError::JsonRpcError { .. }
        | AcpDriverError::ShutdownFailed { .. } => {
            map_error_hint_to_category(err.risk_hint()).unwrap_or(DriverError::InternalUnavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::dialect::tests::update_event;
    use super::*;
    use auriga_harness_protocol::{AcpProtocolGeneration, BlockedUrlAuthNotice};
    use auriga_platform::process::ManagedProcessSpec;

    #[test]
    fn ndc_007_ambiguous_client_ids_cancel_the_entire_group_in_either_order() {
        for (first, second) in [
            ("42", r#""42""#),
            (r#""yes""#, r#""y\u0065s""#),
            (r#""x""#, r#""x""#),
            ("900719925474099312345", r#""900719925474099312345""#),
        ] {
            let options = |id: &str, label: &str| {
                RawValue::from_string(format!(
                    r#"{{"optionId":{id},"label":{label},"name":"same"}}"#
                ))
                .unwrap()
            };
            let mut group = [
                options(first, "7"),
                options(r#""unique""#, r#""ok""#),
                options(second, r#""ok""#),
            ];
            assert!(parse_permission_options(&group).is_none());
            group.reverse();
            assert!(parse_permission_options(&group).is_none());
        }
    }

    #[test]
    fn ndc_007_empty_or_missing_id_rejects_whole_request() {
        let raw = |s: &str| RawValue::from_string(s.into()).unwrap();
        assert!(parse_permission_options(&[]).is_none());
        let options = [raw(r#"{"optionId":42}"#), raw(r#"{"name":"invalid"}"#)];
        assert!(parse_permission_options(&options).is_none());
        let options = [
            raw(r#"{"optionId":"a","name":"one","label":3}"#),
            raw(r#"{"optionId":42,"kind":false}"#),
        ];
        let parsed = parse_permission_options(&options).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].label.as_deref(), Some("one"));
        assert!(parsed[1].kind.is_none() && parsed[1].option_id_raw_json == "42");
    }

    #[test]
    fn blocked_url_notices_preserve_text_and_session_scope() {
        let mut cfg = AcpLaunchConfig::new(ManagedProcessSpec::new("unused"));
        let root = Arc::new(OnceLock::new());
        let (tx, mut rx) = mpsc::channel(2);
        attach_acp_diagnostic_observers(&mut cfg, &root, &tx);
        let notify = cfg.blocked_url_auth_observer.expect("observer");
        let send = |reason, id: Option<&str>| {
            notify(BlockedUrlAuthNotice {
                reason,
                native_session_id: id.map(str::to_owned),
            });
        };
        send(ExternalAuthUrlError::Empty, Some("root"));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        let route = NativeSessionRoute::new("root".into(), AcpProtocolGeneration::V2, true);
        route.observe_delegation(&update_event("root",r#"{"sessionUpdate":"subagent_update","sessionId":"child","state":{"state":"running"}}"#));
        assert!(root.set(route).is_ok());
        send(ExternalAuthUrlError::Empty, Some("unknown"));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        for (reason, expected) in [
            (
                ExternalAuthUrlError::Empty,
                "外部授权请求缺少目标链接，已安全取消。",
            ),
            (
                ExternalAuthUrlError::TooLong,
                "外部授权链接长度超出安全上限，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::ControlOrWhitespace,
                "外部授权链接包含非法控制字符或空白字符，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::ContainsBackslash,
                "外部授权链接包含反斜杠字符，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::UnsupportedScheme,
                "外部授权链接使用了不受支持的危险协议（仅允许 https:// 或本机 http://localhost），已安全拦截。",
            ),
            (
                ExternalAuthUrlError::MissingOrInvalidHost,
                "外部授权链接缺少合法域名或 IP 主机，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::UserinfoForbidden,
                "外部授权链接包含敏感身份前缀（@），存在钓鱼风险，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::DisallowedHttpHost,
                "非加密 http:// 外部授权链接仅限本机回环地址（localhost / 127.0.0.1 / [::1]），已安全拦截。",
            ),
            (
                ExternalAuthUrlError::InvalidPort,
                "外部授权链接包含非法端口号，已安全拦截。",
            ),
            (
                ExternalAuthUrlError::NonAsciiHost,
                "外部授权链接主机名包含非 ASCII 字符，存在同形欺骗风险，已安全拦截。",
            ),
        ] {
            for (source, target) in [
                (None, None),
                (Some(" "), None),
                (Some("root"), None),
                (Some("child"), Some("child")),
            ] {
                send(reason, source);
                let HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id,
                    summary,
                } = rx.try_recv().expect("diagnostic")
                else {
                    panic!("unexpected event")
                };
                assert_eq!(subagent_session_id.as_deref(), target);
                assert_eq!(summary, expected);
                assert!(matches!(
                    rx.try_recv(),
                    Err(mpsc::error::TryRecvError::Empty)
                ));
            }
        }
    }
}
