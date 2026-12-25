use super::*;

#[test]
fn initialization_and_discovery() {
    let init = roundtrip::<InitializeParams>(
        r#"{"protocolVersion":2,"info":{"name":"hdzname","version":"hdzversion"},"capabilities":{"hdzcap":true},"hdzkey":"hdzvalue"}"#,
        "InitializeParams",
    );
    summary(&init.client_info, "ClientInfo");
    let result = roundtrip::<InitializeResult>(
        r#"{"protocolVersion":2,"info":{"name":"hdzagent"},"capabilities":{"hdzfeature":true},"hdzextra":900719925474099312345}"#,
        "InitializeResult",
    );
    assert!(result.extra.contains_key("hdzextra"), "extension missing");
    let agent = roundtrip::<AgentInfo>(
        r#"{"name":"hdzagent","title":"hdztitle","version":"hdzversion"}"#,
        "extra_count: 0",
    );
    summary(
        &AcpNegotiatedInfo {
            protocol_generation: AcpProtocolGeneration::V2,
            agent_info: Some(agent),
            supports_load_session: true,
            supports_resume_session: true,
            supports_list_sessions: false,
        },
        "AcpNegotiatedInfo",
    );
    let config = AcpDiscoveredSessionConfig {
        models: vec!["hdzmodel".into()],
        default_model: Some("hdzdefault".into()),
        modes: vec![AcpSessionModeOption {
            id: "hdzmode".into(),
            label: "hdzlabel".into(),
            description: Some("hdzdescription".into()),
        }],
        default_mode: Some("hdzdefaultmode".into()),
    };
    summary(&config.modes[0], "AcpSessionModeOption");
    summary(&config, "AcpDiscoveredSessionConfig");
}

const PROMPT: &str = r#"{"sessionId":"hdzsession","prompt":[{"type":"text","text":" hdz正文\n\" "},{"type":"hdzblock", "seq":900719925474099312345}],"hdzextension":{ "hdzkey" : "hdzvalue" }}"#;

#[test]
fn prompt_bytes_are_lossless() {
    let params: SessionPromptParams = decode(PROMPT);
    encoded(&params, PROMPT);
    let _ = format!("{params:?} {params:#?}");
    encoded(&params, PROMPT);
}

#[test]
fn sessions_and_updates() {
    roundtrip::<SessionNewParams>(
        r#"{"cwd":"hdzcwd","mcpServers":[{"hdzserver":true}]}"#,
        "SessionNewParams",
    );
    roundtrip::<SessionResumeParams>(
        r#"{"sessionId":"hdzsid","cwd":"hdzcwd","mcpServers":[]}"#,
        "SessionResumeParams",
    );
    roundtrip::<SessionLoadParams>(
        r#"{"sessionId":"hdzsid","cwd":"hdzcwd","mcpServers":[]}"#,
        "SessionLoadParams",
    );
    roundtrip::<SessionPromptParams>(PROMPT, "extra_count: 1");
    let wire = r#"{"sessionId":"hdzsession","update":{"hdzinput":"hdzoutput"},"hdzunknown":{ "hdzdata": 900719925474099312345 }}"#;
    let mut update = roundtrip::<AcpUpdateEvent>(wire, "AcpUpdateEvent");
    update.after_session_established = true;
    summary(&update, "extra_count: 1");
    encoded(&update, wire);
}

#[test]
fn permission_requests_and_choices() {
    for (generation, wire) in [
        (
            AcpProtocolGeneration::V1,
            r#"{"sessionId":"hdzsession","options":[{"optionId":900719925474099312345,"name":"hdzlabel"}],"toolCall":{"rawInput":"hdzin","rawOutput":"hdzout"},"hdzkey":"hdzvalue"}"#,
        ),
        (
            AcpProtocolGeneration::V2,
            r#"{"sessionId":"hdzsession","options":[{"optionId":"hdzoption"}],"title":"hdztitle","subject":{"type":"tool_call","toolCall":{"rawInput":"hdzin","rawOutput":"hdzout"}},"hdzkey":"hdzvalue"}"#,
        ),
    ] {
        let params = AcpPermissionParams::parse(&decode::<Box<RawValue>>(wire), generation)
            .expect("permission params");
        assert!(
            params
                .tool_call()
                .is_some_and(|tool| tool.get().contains("hdzin")),
            "tool input missing"
        );
        encoded(&params, wire);
        let request = AcpPermissionRequest {
            request_id: JsonRpcId::String("hdzid".into()),
            params,
            cancellation: CancellationToken::new(),
            response_committed: tokio::sync::oneshot::channel().1,
        };
        summary(&request.params, "AcpPermissionParams");
        summary(&request, "AcpPermissionRequest");
        encoded(&request.params, wire);
    }
    for (outcome, wire, kind) in [
        (
            PermissionDecisionOutcome::Selected {
                option_id: decode("900719925474099312345"),
            },
            r#"{"outcome":{"outcome":"selected","optionId":900719925474099312345},"hdzkey":"hdzvalue"}"#,
            "Selected",
        ),
        (
            PermissionDecisionOutcome::Cancelled,
            r#"{"outcome":{"outcome":"cancelled"},"hdzkey":"hdzvalue"}"#,
            "Cancelled",
        ),
    ] {
        let decision = AcpPermissionDecision {
            outcome,
            extra: [("hdzkey".into(), decode(r#""hdzvalue""#))].into(),
        };
        encoded(&decision, wire);
        summary(&decision.outcome, kind);
        summary(&decision, "AcpPermissionDecision");
        encoded(&decision, wire);
    }
}
