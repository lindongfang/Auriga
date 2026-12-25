use super::*;
use crate::engines::acp::protocol::IncomingRpcMessage;
use crate::engines::codex_app_server::protocol::CodexRequestId;

#[test]
fn raw_frames_and_correlation() {
    type Frame = TaggedInboundFrame<String, String, String>;
    for (raw, id, kind) in [
        (r#""hdzid""#, RpcCorrelationId::from("hdzid"), "Str"),
        ("76543210", RpcCorrelationId::U64(76_543_210), "U64"),
        ("-61928374", RpcCorrelationId::I64(-61_928_374), "I64"),
    ] {
        let acp: JsonRpcId = decode(raw);
        let codex: CodexRequestId = decode(raw);
        assert!(RpcCorrelationId::from(&acp) == id && RpcCorrelationId::from(&codex) == id);
        encoded(&acp, raw);
        encoded(&codex, raw);
        summary(&acp, if kind == "Str" { "String" } else { "Number" });
        summary(&codex, if kind == "Str" { "String" } else { "Number" });
        summary(&id, kind);
        safe(&id.to_string());
        summary(&Frame::Event("hdzevent".into()), "Event");
        summary(
            &Frame::ControlResponse {
                id: id.clone(),
                outcome: Ok("hdzresult".into()),
            },
            "ControlResponse",
        );
        summary(
            &Frame::ReverseRequest {
                id: id.clone(),
                request: "hdzrequest".into(),
            },
            "ReverseRequest",
        );
        summary(&Frame::ReverseRequestCancel { id }, "ReverseRequestCancel");
    }
}

#[test]
fn incoming_envelopes() {
    for (wire, acp_kind, codex_kind) in [
        (
            r#"{"jsonrpc":"2.0","id":76543210,"result":{"hdzkey":"hdzresult"}}"#,
            "Response",
            "Response",
        ),
        (
            r#"{"jsonrpc":"2.0","id":-61928374,"error":{"code":429,"message":"hdzmessage","data":{"hdzfield":"hdzdata"}}}"#,
            "Response",
            "ErrorResponse",
        ),
        (
            r#"{"jsonrpc":"2.0","method":"hdzmethod","params":{"hdzkey":true}}"#,
            "Notification",
            "Notification",
        ),
        (
            r#"{"jsonrpc":"2.0","id":"hdzid","method":"hdzmethod","params":{"hdzkey":true}}"#,
            "Request",
            "ServerRequest",
        ),
    ] {
        let acp = StandardAcpCodec::parse_line(wire.as_bytes()).expect("ACP");
        let codex = CodexAppServerCodec::parse_line(wire.as_bytes()).expect("Codex");
        match (&acp, &codex) {
            (
                IncomingRpcMessage::Response {
                    id,
                    outcome: Ok(result),
                },
                IncomingCodexMessage::Response {
                    id: key,
                    result: body,
                },
            ) => {
                assert!(
                    RpcCorrelationId::from(id) == *key
                        && result.get() == body.get()
                        && result.get().contains("hdzresult"),
                    "response changed"
                );
            }
            (
                IncomingRpcMessage::Response {
                    id,
                    outcome: Err(error),
                },
                IncomingCodexMessage::ErrorResponse {
                    id: key,
                    error: rpc,
                },
            ) => {
                assert!(
                    RpcCorrelationId::from(id) == *key
                        && error.message == rpc.message
                        && rpc.data.is_some()
                );
                summary(error, "IncomingRpcError");
                summary(rpc, "CodexRpcErrorObject");
                check_error(
                    &sanitize_codex_rpc_error_with_data(
                        rpc.code,
                        &rpc.message,
                        rpc.data.as_deref(),
                        "turn/start",
                    ),
                    DriverErrorHint::RateLimited,
                );
            }
            (
                IncomingRpcMessage::Request { id, method, .. },
                IncomingCodexMessage::ServerRequest {
                    id: key,
                    raw_id,
                    method: name,
                    ..
                },
            ) => {
                assert!(RpcCorrelationId::from(id) == *key && method == name);
                encoded(id, raw_id.get());
            }
            (
                IncomingRpcMessage::Notification { method, .. },
                IncomingCodexMessage::Notification { method: name, .. },
            ) => assert!(method == name, "notification method changed"),
            _ => panic!("unexpected envelopes"),
        }
        summary(&acp, acp_kind);
        summary(&codex, codex_kind);
    }
}

#[test]
fn error_mapping_and_bounded_diagnostics() {
    use DriverErrorHint::{AuthInvalid, None, PolicyRestricted, QuotaExceeded, RateLimited};
    let invalid = br#"{"id":"hdzid","method":"hdzbad","params":"#;
    for error in [
        StandardAcpCodec::parse_line(invalid).err(),
        CodexAppServerCodec::parse_line(invalid).err(),
    ] {
        let error = error.expect("invalid envelope");
        assert!(matches!(error, DriverError::InvalidPayload { .. }));
        check_error(&error, None);
    }
    for (code, suffix, hint) in [
        (-32601, "quota", None),
        (401, "unauthorized", AuthInvalid),
        (402, "quota", QuotaExceeded),
        (403, "policy", PolicyRestricted),
        (429, "rate limit", RateLimited),
        (-1, "ordinary", None),
    ] {
        let message = format!("hdzmessage\n\t{} {suffix}", "x".repeat(5000));
        let error = sanitize_codex_rpc_error(code, &message, "turn/start");
        assert_eq!(
            matches!(error, DriverError::CapabilityUnsupported { .. }),
            code == -32601
        );
        check_error(&error, hint);
        let turn: CodexTurnError = decode(
            &serde_json::json!({"message":message,"additionalDetails":"hdzdetails"}).to_string(),
        );
        let (risk, label) = sanitize_turn_error_message(&turn);
        assert_eq!(risk, if code == -32601 { QuotaExceeded } else { hint });
        safe(label);
        summary(&turn, "CodexTurnError");
    }
    let diagnostics = TransportDiagnostics::new();
    diagnostics.push_stderr_chunk(b"");
    assert!(matches!(
        diagnostics.transport_error(),
        DriverError::TransportClosed {
            stderr_summary: Option::None,
            ..
        }
    ));
    diagnostics.push_stderr_chunk(b"policy hdzremoved\n");
    diagnostics.push_stderr_chunk(&vec![b'x'; MAX_STDERR_TAIL_BYTES + 1]);
    diagnostics.push_stderr_chunk(b" hdzordinary\t");
    check_error(&diagnostics.transport_error(), None);
    diagnostics.push_stderr_chunk(b" rate li");
    diagnostics.push_stderr_chunk(b"mit hdzstderr");
    let error = diagnostics.transport_error();
    check_error(&error, RateLimited);
    assert!(
        matches!(error, DriverError::TransportClosed { stderr_summary: Some(ref label), .. } if Some(label.as_str()) == RateLimited.safe_label())
    );
}
