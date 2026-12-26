use super::*;
use crate::engines::acp::external_auth::validate_external_auth_url;
use serde_json::json;

fn submit() -> DriverElicitationDecision {
    let answer = DriverElicitationAnswer {
        question_id: "hdzquestion".into(),
        selected_option_ids: vec!["hdzoption".into()],
    };
    summary(&answer, "DriverElicitationAnswer");
    let decision = DriverElicitationDecision::Submit {
        answers: vec![answer],
        custom_note: Some("hdznote".into()),
    };
    summary(&decision, "Submit");
    decision
}

#[test]
fn acp_form_and_decisions() {
    let raw = decode::<Box<RawValue>>(
        r#"{"sessionId":"hdzsession","mode":"form","elicitationId":"hdzrequest","toolCallId":"hdztool","message":"hdzmessage","questions":[{"id":"hdzquestion","shortStem":"hdzstem","prompt":"hdzprompt","options":[{"id":"hdzoption","label":"hdzlabel","description":"hdzdesc","value":"hdzraw"}]}],"hdzkey":"hdzvalue"}"#,
    );
    let (params, outcome) = parse_acp_elicitation_params(&raw).expect("form");
    let wire = &params.questions.as_ref().expect("questions")[0];
    summary(&wire.options[0], "AcpExplicitOptionWire");
    summary(wire, "AcpExplicitQuestionWire");
    summary(&params, "AcpElicitationParams");
    summary(&outcome, "Normalized");
    let AcpElicitationParseOutcome::Normalized {
        questions,
        allow_custom_input,
    } = outcome
    else {
        panic!("form type")
    };
    summary(&questions[0].options[0], "DriverElicitationOption");
    summary(&questions[0], "DriverElicitationQuestion");
    assert!(
        build_acp_elicitation_response_value(&questions, &submit())
            == json!({"action":"accept","content":{"hdzquestion":"hdzraw","customNote":"hdznote"}}),
        "ACP selection changed"
    );
    assert!(
        build_acp_elicitation_response_value(&questions, &DriverElicitationDecision::Cancelled)
            == json!({"action":"cancel"}),
        "ACP cancellation changed"
    );
    let request = AcpElicitationRequest {
        request_id: JsonRpcId::String("hdzid".into()),
        params,
        payload: AcpElicitationPayload::Form {
            questions,
            allow_custom_input,
        },
        cancellation: CancellationToken::new(),
        response_committed: tokio::sync::oneshot::channel().1,
    };
    summary(&request.payload, "Form");
    summary(&request, "AcpElicitationRequest");
}

#[test]
fn codex_form_and_decisions() {
    let raw = decode::<Box<RawValue>>(
        r#"{"threadId":"hdzthread","turnId":"hdzturn","itemId":"hdzitem","questions":[{"id":"hdzquestion","header":"hdzheader","question":"hdzprompt","options":[{"id":"hdzoption","label":"hdzlabel","description":"hdzdesc"}]}]}"#,
    );
    let (params, questions, allow_custom_input) =
        parse_codex_user_input_params(&raw).expect("form");
    let wire = &params.questions[0];
    summary(
        &wire.options.as_ref().expect("options")[0],
        "CodexUserInputOptionWire",
    );
    summary(wire, "CodexUserInputQuestionWire");
    summary(&params, "CodexUserInputParamsWire");
    assert!(
        build_codex_user_input_response_value(&questions, &submit())
            == json!({"answers":{"hdzquestion":{"answers":["hdzlabel","hdznote"]}}}),
        "Codex selection changed"
    );
    assert!(
        build_codex_user_input_response_value(&questions, &DriverElicitationDecision::Cancelled)
            == json!({"answers":{}}),
        "Codex cancellation changed"
    );
    let request = CodexUserInputRequest {
        raw_id: decode(r#""hdzid""#),
        correlation_id: "hdzid".into(),
        thread_id: params.thread_id,
        turn_id: params.turn_id,
        item_id: params.item_id,
        questions,
        allow_custom_input,
        cancellation: CancellationToken::new(),
        response_committed: tokio::sync::oneshot::channel().1,
    };
    summary(&request, "CodexUserInputRequest");
}

#[test]
fn external_authorization_and_notices() {
    let url = format!(
        "https://HDZhost.example/hdzpath{}hdztail?hdzquery=x#hdzfragment",
        "a".repeat(512)
    );
    let raw = decode::<Box<RawValue>>(&json!({
        "sessionId":"hdzsession", "mode":"url", "url":url, "message":"hdzmessage", "elicitationId":"hdzrequest"
    }).to_string());
    let (params, outcome) = parse_acp_elicitation_params(&raw).expect("auth");
    summary(&params, "AcpElicitationParams");
    summary(&outcome, "UrlAuth");
    let AcpElicitationParseOutcome::UrlAuth {
        validated_url,
        message,
        upstream_elicitation_id,
    } = outcome
    else {
        panic!("auth type")
    };
    assert!(validated_url.as_str() == url && validated_url.has_query_params());
    assert!(
        validated_url.display_origin() == "https://hdzhost.example",
        "origin changed"
    );
    assert!(
        validated_url.display_host() == "hdzhost.example",
        "host changed"
    );
    assert!(
        validated_url.display_path().starts_with("/hdzpath")
            && validated_url.display_path().ends_with('…'),
        "truncated path changed"
    );
    summary(&validated_url, "ValidatedExternalAuthUrl");
    summary(
        &AcpElicitationPayload::UrlAuth {
            validated_url,
            message,
            upstream_elicitation_id,
        },
        "UrlAuth",
    );
    let local = validate_external_auth_url("http://localhost/hdzcallback").expect("loopback");
    summary(&local, "ValidatedExternalAuthUrl");
    let Err(reason) = validate_external_auth_url("http://hdzhost.example/hdzpath") else {
        panic!("external HTTP accepted");
    };
    assert_eq!(reason.reason_code(), "disallowed_http_host");
    summary(
        &BlockedUrlAuthNotice {
            reason,
            native_session_id: Some("hdzsession".into()),
        },
        "DisallowedHttpHost",
    );
    summary(
        &UnknownReverseRequestNotice {
            method: "hdzmethod".into(),
            native_session_id: Some("hdzsession".into()),
        },
        "UnknownReverseRequestNotice",
    );
}
