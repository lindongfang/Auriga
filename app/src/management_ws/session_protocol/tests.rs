#![allow(
    clippy::too_many_lines,
    reason = "Preserves existing module structure and intentional scaffolding"
)]
use super::*;

const ID: &str = "AAECAwQFBgcICQoLDA0ODw";
const OTHER: &str = "AAAAAAAAAAAAAAAAAAAAAA";

fn envelope(action: &str, payload: &str) -> String {
    format!(
        r#"{{"v":1,"type":"command","requestId":"{ID}","action":"{action}","payload":{payload}}}"#
    )
}

fn valid_selection_json() -> String {
    format!(
        r#"{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":"C:/work/repo"}}"#
    )
}

#[test]
fn session_codec_development_exact_unsigned_metadata_survives_both_directions() {
    let wire = envelope(
        "input.register",
        &format!(
            r#"{{"targetId":"{ID}","operation":{{"kind":"edit","itemId":"{OTHER}","expectedRevision":"18446744073709551615","bodyId":"{ID}"}}}}"#
        ),
    );
    let parsed = parse_session_command(wire.as_bytes()).unwrap();
    let SessionAction::InputRegister {
        operation: QueueMutation::Edit {
            expected_revision, ..
        },
        ..
    } = parsed.action()
    else {
        panic!("original action and mutation must be retained")
    };
    assert_eq!(expected_revision.as_u64(), u64::MAX);
    let encoded = encode_session_command(&parsed).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&wire).unwrap(),
        serde_json::from_str::<Value>(&encoded).unwrap()
    );
    assert_eq!(parse_session_command(encoded.as_bytes()).unwrap(), parsed);
    for value in ["0", "1", "9007199254740993", "18446744073709551615"] {
        let exact = DecimalU64::parse(value).unwrap();
        assert_eq!(
            serde_json::to_string(&exact).unwrap(),
            format!("\"{value}\"")
        );
    }
    for invalid in [
        "",
        "00",
        "01",
        "+1",
        "-0",
        "-1",
        "1.0",
        "1e3",
        " 1",
        "1\n",
        "18446744073709551616",
    ] {
        assert_eq!(
            DecimalU64::parse(invalid),
            Err(SessionProtocolError::InvalidDecimal)
        );
    }
}

#[test]
fn session_codec_development_constructed_empty_and_nullable_payloads_remain_explicit() {
    let request = Id128::parse_base64url(ID).unwrap();
    for action in [
        SessionAction::ProductStatus {},
        SessionAction::CatalogUploadBegin {},
        SessionAction::CatalogInventory {},
        SessionAction::ApprovalList {},
        SessionAction::InputConsume {
            target_id: request,
            registration_id: request,
            body_id: None,
            expected_control_epoch: None,
        },
        SessionAction::InputRegister {
            target_id: request,
            operation: QueueMutation::Resume {},
            expected_control_epoch: None,
        },
    ] {
        let command = SessionCommand::new(request, action.clone());
        let encoded = encode_session_command(&command).unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert!(value["payload"].is_object());
        assert_eq!(parse_session_command(encoded.as_bytes()).unwrap(), command);
        if matches!(action, SessionAction::InputConsume { .. }) {
            assert_eq!(
                value["payload"].as_object().unwrap().get("bodyId"),
                Some(&Value::Null)
            );
        }
    }
}

#[test]
fn session_codec_development_existing_control_boundary_and_static_errors_remain() {
    let wire = envelope("input.queue", &format!(r#"{{"targetId":"{ID}"}}"#));
    let mut padded = wire.as_bytes().to_vec();
    padded.resize(super::super::MAX_MANAGEMENT_FRAME_BYTES, b' ');
    assert!(parse_session_command(&padded).is_ok());
    padded.push(b' ');
    assert_eq!(
        parse_session_command(&padded),
        Err(SessionProtocolError::InvalidCommand)
    );
    for invalid in [
        wire.replace("\"v\":1", "\"v\":1.0"),
        wire.replace("\"v\":1", "\"v\":1e0"),
        wire.replace("\"v\":1", "\"v\":1,\"\\u0076\":1"),
        envelope(
            "input.queue",
            &format!(r#"{{"targetId":"{ID}","actor":"PRIVATE_CANARY"}}"#),
        ),
        envelope(
            "input.consume",
            &format!(r#"{{"targetId":"{ID}","registrationId":"{OTHER}"}}"#),
        ),
        envelope("product.subscribe", "{}"),
        format!("{wire} {{}}"),
    ] {
        let error = parse_session_command(invalid.as_bytes()).unwrap_err();
        assert_eq!(error, SessionProtocolError::InvalidCommand);
        assert_eq!(error.to_string(), "invalid session command");
        assert!(!format!("{error:?}").contains("PRIVATE_CANARY"));
    }
    assert_eq!(
        parse_session_command(&[0xff]),
        Err(SessionProtocolError::InvalidCommand)
    );
}

#[test]
fn session_codec_development_view_close_requires_exactly_one_stream_id() {
    let wire = envelope("view.close", &format!(r#"{{"streamId":"{ID}"}}"#));
    let command = parse_session_command(wire.as_bytes()).expect("view.close is a session command");
    assert_eq!(
        serde_json::from_str::<Value>(&encode_session_command(&command).unwrap()).unwrap(),
        serde_json::from_str::<Value>(&wire).unwrap()
    );

    for invalid in [
        envelope("view.close", "{}"),
        envelope(
            "view.close",
            &format!(r#"{{"streamId":"{ID}","targetId":"{OTHER}"}}"#),
        ),
        envelope("view.close", r#"{"streamId":42}"#),
        envelope("view.close", r#"{"streamId":"not-an-id"}"#),
    ] {
        assert!(parse_session_command(invalid.as_bytes()).is_err());
    }
}

#[test]
fn session_codec_r3_source_session_and_view_open_source_round_trip_and_reject_invalid() {
    let selection = valid_selection_json();
    let max_cursor = "c".repeat(MAX_SOURCE_TEXT_BYTES);
    let max_session = "s".repeat(MAX_SOURCE_TEXT_BYTES);
    let max_path = "p".repeat(MAX_SOURCE_TEXT_BYTES);
    let max_selection = format!(
        r#"{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":"{max_path}"}}"#
    );

    let valid_wires = [
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{selection},"operation":{{"kind":"discover","cursor":null}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{max_selection},"operation":{{"kind":"discover","cursor":"{max_cursor}"}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(r#"{{"selection":{selection},"operation":{{"kind":"create"}}}}"#),
        ),
        envelope(
            "source.session.execute",
            &format!(r#"{{"sourceOperationId":"{ID}"}}"#),
        ),
        envelope(
            "source.session.status",
            &format!(r#"{{"sourceOperationId":"{ID}"}}"#),
        ),
        envelope(
            "source.session.reconcile",
            &format!(r#"{{"sourceOperationId":"{ID}"}}"#),
        ),
        envelope(
            "source.session.result.open",
            &format!(r#"{{"sourceOperationId":"{ID}"}}"#),
        ),
        envelope(
            "source.session.result.release",
            &format!(r#"{{"sourceOperationId":"{ID}"}}"#),
        ),
        envelope(
            "view.open_source",
            &format!(
                r#"{{"selection":{selection},"nativeSessionId":"{max_session}","reason":"first_open"}}"#
            ),
        ),
    ];

    for wire in valid_wires {
        let parsed = parse_session_command(wire.as_bytes())
            .unwrap_or_else(|err| panic!("expected valid R3 command {wire}: {err}"));
        let encoded = encode_session_command(&parsed).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&wire).unwrap(),
            serde_json::from_str::<Value>(&encoded).unwrap()
        );
        assert_eq!(parse_session_command(encoded.as_bytes()).unwrap(), parsed);
    }

    let over_text = "x".repeat(MAX_SOURCE_TEXT_BYTES + 1);
    let over_utf8 = "中".repeat((MAX_SOURCE_TEXT_BYTES / 3) + 1);
    assert!(over_utf8.len() > MAX_SOURCE_TEXT_BYTES);

    let invalid_wires = [
        // Missing fields
        envelope(
            "source.session.register",
            &format!(r#"{{"selection":{selection}}}"#),
        ),
        envelope(
            "source.session.register",
            &format!(r#"{{"selection":{selection},"operation":{{"kind":"discover"}}}}"#),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}"}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope("source.session.execute", "{}"),
        envelope("source.session.status", "{}"),
        envelope("source.session.reconcile", "{}"),
        envelope("source.session.result.open", "{}"),
        envelope("source.session.result.release", "{}"),
        envelope(
            "view.open_source",
            &format!(r#"{{"selection":{selection},"nativeSessionId":"sess-1"}}"#),
        ),
        // Extra unknown fields
        envelope(
            "source.session.register",
            &format!(r#"{{"selection":{selection},"operation":{{"kind":"create","extra":1}}}}"#),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{selection},"operation":{{"kind":"create"}},"extra":"PRIVATE_CANARY"}}"#
            ),
        ),
        envelope(
            "source.session.execute",
            &format!(r#"{{"sourceOperationId":"{ID}","extra":true}}"#),
        ),
        envelope(
            "view.open_source",
            &format!(
                r#"{{"selection":{selection},"nativeSessionId":"sess-1","reason":"first_open","extra":1}}"#
            ),
        ),
        // Invalid Id128 / DecimalU64 / reason
        envelope(
            "source.session.execute",
            r#"{"sourceOperationId":"not-base64url"}"#,
        ),
        envelope(
            "source.session.status",
            r#"{"sourceOperationId":"not-base64url"}"#,
        ),
        envelope(
            "source.session.reconcile",
            r#"{"sourceOperationId":"not-base64url"}"#,
        ),
        envelope(
            "source.session.result.open",
            r#"{"sourceOperationId":"not-base64url"}"#,
        ),
        envelope(
            "source.session.result.release",
            r#"{"sourceOperationId":"not-base64url"}"#,
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"bad","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":"C:/repo"}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"01","workspaceId":"{OTHER}","launchPath":"C:/repo"}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope(
            "view.open_source",
            &format!(r#"{{"selection":{selection},"nativeSessionId":"sess-1","reason":"auto"}}"#),
        ),
        // Boundary checks for launchPath, discover.cursor, nativeSessionId
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":""}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":"C:/repo\u0000x"}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{{"sourceId":"{ID}","harnessId":"{OTHER}","profileId":"{ID}","profileRevision":"7","workspaceId":"{OTHER}","launchPath":"{over_utf8}"}},"operation":{{"kind":"create"}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{selection},"operation":{{"kind":"discover","cursor":""}}}}"#
            ),
        ),
        envelope(
            "source.session.register",
            &format!(
                r#"{{"selection":{selection},"operation":{{"kind":"discover","cursor":"{over_text}"}}}}"#
            ),
        ),
        envelope(
            "view.open_source",
            &format!(r#"{{"selection":{selection},"nativeSessionId":"","reason":"first_open"}}"#),
        ),
        envelope(
            "view.open_source",
            &format!(
                r#"{{"selection":{selection},"nativeSessionId":"sess\u00001","reason":"first_open"}}"#
            ),
        ),
        envelope(
            "view.open_source",
            &format!(
                r#"{{"selection":{selection},"nativeSessionId":"{over_text}","reason":"first_open"}}"#
            ),
        ),
    ];

    for wire in invalid_wires {
        let error = parse_session_command(wire.as_bytes())
            .expect_err(&format!("expected R3 command rejection for {wire}"));
        assert!(!format!("{error:?}").contains("PRIVATE_CANARY"));
    }
}

#[test]
fn session_codec_catalog_registration_and_inventory_round_trip_and_reject_invalid() {
    let max_text = "w".repeat(MAX_SOURCE_TEXT_BYTES);
    let valid_wires = [
        envelope("workspace.register", r#"{"path":"C:/work/repo"}"#),
        envelope("workspace.register", &format!(r#"{{"path":"{max_text}"}}"#)),
        envelope(
            "target.register",
            &format!(
                r#"{{"sourceId":"{ID}","nativeSessionId":"codex-sess-1","workspaceId":"{OTHER}"}}"#
            ),
        ),
        envelope(
            "target.register",
            &format!(
                r#"{{"sourceId":"{ID}","nativeSessionId":"{max_text}","workspaceId":"{OTHER}"}}"#
            ),
        ),
        envelope("catalog.inventory", "{}"),
    ];

    for wire in valid_wires {
        let parsed = parse_session_command(wire.as_bytes())
            .unwrap_or_else(|err| panic!("expected valid catalog command {wire}: {err}"));
        let encoded = encode_session_command(&parsed).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&wire).unwrap(),
            serde_json::from_str::<Value>(&encoded).unwrap()
        );
        assert_eq!(parse_session_command(encoded.as_bytes()).unwrap(), parsed);
    }

    let over_text = "x".repeat(MAX_SOURCE_TEXT_BYTES + 1);
    let over_utf8 = "中".repeat((MAX_SOURCE_TEXT_BYTES / 3) + 1);
    let invalid_cases = [
        // Missing fields
        (
            envelope("workspace.register", "{}"),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(r#"{{"sourceId":"{ID}","nativeSessionId":"sess"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(r#"{{"sourceId":"{ID}","workspaceId":"{OTHER}"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(r#"{{"nativeSessionId":"sess","workspaceId":"{OTHER}"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        // Extra unknown fields
        (
            envelope(
                "workspace.register",
                r#"{"path":"C:/work","extra":"PRIVATE_CANARY"}"#,
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(
                    r#"{{"sourceId":"{ID}","nativeSessionId":"sess","workspaceId":"{OTHER}","extra":"PRIVATE_CANARY"}}"#
                ),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope("catalog.inventory", r#"{"extra":"PRIVATE_CANARY"}"#),
            SessionProtocolError::InvalidCommand,
        ),
        // Empty, NUL, over-length, invalid IDs
        (
            envelope("workspace.register", r#"{"path":""}"#),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope("workspace.register", r#"{"path":"C:/work\u0000sub"}"#),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "workspace.register",
                &format!(r#"{{"path":"{over_text}"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "workspace.register",
                &format!(r#"{{"path":"{over_utf8}"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope("workspace.register", r#"{"path":123}"#),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(
                    r#"{{"sourceId":"bad","nativeSessionId":"sess","workspaceId":"{OTHER}"}}"#
                ),
            ),
            SessionProtocolError::InvalidId,
        ),
        (
            envelope(
                "target.register",
                &format!(r#"{{"sourceId":"{ID}","nativeSessionId":"sess","workspaceId":"bad"}}"#),
            ),
            SessionProtocolError::InvalidId,
        ),
        (
            envelope(
                "target.register",
                &format!(r#"{{"sourceId":"{ID}","nativeSessionId":"","workspaceId":"{OTHER}"}}"#),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(
                    r#"{{"sourceId":"{ID}","nativeSessionId":"sess\u00001","workspaceId":"{OTHER}"}}"#
                ),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(
                    r#"{{"sourceId":"{ID}","nativeSessionId":"{over_text}","workspaceId":"{OTHER}"}}"#
                ),
            ),
            SessionProtocolError::InvalidCommand,
        ),
        (
            envelope(
                "target.register",
                &format!(
                    r#"{{"sourceId":"{ID}","nativeSessionId":"{over_utf8}","workspaceId":"{OTHER}"}}"#
                ),
            ),
            SessionProtocolError::InvalidCommand,
        ),
    ];

    for (wire, expected) in invalid_cases {
        let error = parse_session_command(wire.as_bytes())
            .expect_err(&format!("expected catalog command rejection for {wire}"));
        assert_eq!(error, expected);
        assert!(!format!("{error:?}").contains("PRIVATE_CANARY"));
    }
}

#[test]
fn sct_001_session_control_commands_and_expected_control_epoch_strict_contract() {
    let valid_wires = [
        envelope(
            "session.control.inspect",
            &format!(r#"{{"targetId":"{ID}"}}"#),
        ),
        envelope(
            "session.control.takeover",
            &format!(r#"{{"targetId":"{ID}"}}"#),
        ),
        envelope(
            "session.control.release",
            &format!(r#"{{"targetId":"{ID}"}}"#),
        ),
        envelope(
            "session.control.release",
            &format!(r#"{{"targetId":"{ID}","expectedControlEpoch":"42"}}"#),
        ),
        envelope(
            "input.register",
            &format!(
                r#"{{"targetId":"{ID}","operation":{{"kind":"resume"}},"expectedControlEpoch":"7"}}"#
            ),
        ),
        envelope(
            "input.consume",
            &format!(
                r#"{{"targetId":"{ID}","registrationId":"{OTHER}","bodyId":null,"expectedControlEpoch":"0"}}"#
            ),
        ),
        envelope(
            "approval.register",
            &format!(
                r#"{{"approvalId":"{ID}","choiceId":"{OTHER}","expectedControlEpoch":"9007199254740993"}}"#
            ),
        ),
        envelope(
            "approval.decide",
            &format!(
                r#"{{"approvalRegistrationId":"{ID}","expectedControlEpoch":"18446744073709551615"}}"#
            ),
        ),
    ];

    for wire in valid_wires {
        let parsed = parse_session_command(wire.as_bytes())
            .unwrap_or_else(|err| panic!("expected valid SCT-001 command {wire}: {err}"));
        let encoded = encode_session_command(&parsed).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&wire).unwrap(),
            serde_json::from_str::<Value>(&encoded).unwrap()
        );
        assert_eq!(parse_session_command(encoded.as_bytes()).unwrap(), parsed);
    }

    let invalid_cases = [
        envelope(
            "session.control.inspect",
            &format!(r#"{{"targetId":"{ID}","extra":1}}"#),
        ),
        envelope(
            "session.control.takeover",
            &format!(r#"{{"targetId":"{ID}","expectedControlEpoch":"1"}}"#),
        ),
        envelope(
            "session.control.release",
            &format!(r#"{{"targetId":"{ID}","expectedControlEpoch":null}}"#),
        ),
        envelope(
            "input.register",
            &format!(
                r#"{{"targetId":"{ID}","operation":{{"kind":"resume"}},"expectedControlEpoch":null}}"#
            ),
        ),
        envelope(
            "input.consume",
            &format!(
                r#"{{"targetId":"{ID}","registrationId":"{OTHER}","bodyId":null,"expectedControlEpoch":1}}"#
            ),
        ),
        envelope(
            "approval.register",
            &format!(r#"{{"approvalId":"{ID}","choiceId":"{OTHER}","expectedControlEpoch":"01"}}"#),
        ),
        envelope(
            "approval.decide",
            &format!(
                r#"{{"approvalRegistrationId":"{ID}","expectedControlEpoch":"18446744073709551616"}}"#
            ),
        ),
        envelope(
            "input.register",
            &format!(
                r#"{{"targetId":"{ID}","operation":{{"kind":"resume"}},"expectedControlEpoch":"-1"}}"#
            ),
        ),
    ];

    for wire in invalid_cases {
        assert!(
            parse_session_command(wire.as_bytes()).is_err(),
            "expected strict rejection for {wire}"
        );
    }
}

#[test]
fn history_page_source_cursor_binds_each_selection_field_and_child() {
    let base = serde_json::json!({"kind":"source","selection":serde_json::from_str::<Value>(&valid_selection_json()).unwrap(),"nativeSessionId":"ab"});
    let scope = |target: &Value, child: Option<&str>| {
        let payload = serde_json::json!({"target":target, "mode":{"kind":"first"}});
        let command =
            parse_session_command(envelope("history.page", &payload.to_string()).as_bytes())
                .unwrap();
        let SessionAction::HistoryPage(page) = command.action() else {
            panic!("history command")
        };
        page.target.fingerprint(child)
    };
    let original = scope(&base, Some("c"));
    for (field, replacement) in [
        ("sourceId", OTHER),
        ("harnessId", ID),
        ("profileId", OTHER),
        ("profileRevision", "8"),
        ("workspaceId", ID),
        ("launchPath", "C:/other"),
    ] {
        let mut foreign = base.clone();
        foreign["selection"][field] = Value::String(replacement.to_owned());
        assert_ne!(scope(&foreign, Some("c")), original);
    }
    let mut foreign_session = base.clone();
    foreign_session["nativeSessionId"] = Value::String("a".into());
    assert_ne!(scope(&foreign_session, Some("bc")), original);
    assert_ne!(scope(&base, Some("d")), original);
    assert_ne!(scope(&base, None), original);
}

#[test]
fn history_page_legacy_view_open_keeps_wire_bytes() {
    let original = envelope(
        "view.open",
        &format!(r#"{{"targetId":"{ID}","reason":"first_open"}}"#),
    );
    let command = parse_session_command(original.as_bytes()).unwrap();
    assert_eq!(encode_session_command(&command).unwrap(), original);
}

#[test]
fn history_page_command_contract_preserves_optional_fields() {
    let target = format!(r#"{{"kind":"target","targetId":"{ID}"}}"#);
    let source = format!(
        r#"{{"kind":"source","selection":{},"nativeSessionId":"s"}}"#,
        valid_selection_json()
    );
    for target in [target, source] {
        for mode in [
            r#"{"kind":"first"}"#,
            r#"{"kind":"continue","cursor":"x","direction":"older"}"#,
            r#"{"kind":"locate","fromTurn":"1","direction":"newer"}"#,
        ] {
            for optional in ["", r#","child":"子","turns":"1""#, r#","turns":"50""#] {
                let cmd = envelope(
                    "history.page",
                    &format!(r#"{{"target":{target},"mode":{mode}{optional}}}"#),
                );
                let parsed = parse_session_command(cmd.as_bytes()).expect("valid history page");
                assert_eq!(
                    serde_json::from_str::<Value>(&encode_session_command(&parsed).unwrap())
                        .unwrap(),
                    serde_json::from_str::<Value>(&cmd).unwrap()
                );
            }
        }
    }
}

#[test]
fn history_page_protocol_rejects_unknown_fields_and_invalid_numbers() {
    let target = serde_json::json!({"kind":"target","targetId":ID});
    let first = serde_json::json!({"kind":"first"});
    let base = serde_json::json!({"target":target,"mode":first});
    let check = |payload: &Value| {
        parse_session_command(envelope("history.page", &payload.to_string()).as_bytes()).is_ok()
    };
    for value in [
        serde_json::json!(10),
        Value::Null,
        serde_json::json!("0"),
        serde_json::json!("-1"),
        serde_json::json!("1.5"),
        serde_json::json!("010"),
        serde_json::json!("51"),
        serde_json::json!(" 10"),
        serde_json::json!(""),
    ] {
        let mut p = base.clone();
        p["turns"] = value;
        assert!(!check(&p));
    }
    for mode in [
        serde_json::json!({"kind":"first","cursor":"x"}),
        serde_json::json!({"kind":"first","direction":"older"}),
        serde_json::json!({"kind":"first","fromTurn":"1"}),
        serde_json::json!({"kind":"continue","cursor":"x"}),
        serde_json::json!({"kind":"continue","cursor":"x","direction":"up"}),
        serde_json::json!({"kind":"continue","cursor":"x","direction":"older","fromTurn":"1"}),
        serde_json::json!({"kind":"locate","cursor":"x","direction":"older","fromTurn":"1"}),
        serde_json::json!({"kind":"locate","direction":"older","fromTurn":"0"}),
        serde_json::json!({"kind":"locate","direction":"older","fromTurn":"01"}),
        serde_json::json!({"kind":"locate","direction":"older","fromTurn":1}),
        serde_json::json!({"kind":"first","future":true}),
    ] {
        let mut p = base.clone();
        p["mode"] = mode;
        assert!(!check(&p));
    }
    for bad in [
        serde_json::json!({"target":target}),
        serde_json::json!({"mode":first}),
        serde_json::json!({"target":target,"mode":first,"child":""}),
        serde_json::json!({"target":target,"mode":first,"unknown":null}),
        serde_json::json!({"target":{"kind":"future"},"mode":first}),
        serde_json::json!({"target":{"kind":"target","targetId":ID,"unknown":1},"mode":first}),
    ] {
        assert!(!check(&bad));
    }
    for (action, mut body) in [
        (
            "view.open",
            serde_json::json!({"targetId":ID,"reason":"first_open"}),
        ),
        (
            "view.open_source",
            serde_json::json!({"selection":serde_json::from_str::<Value>(&valid_selection_json()).unwrap(),"nativeSessionId":"s","reason":"first_open"}),
        ),
    ] {
        for (page, ok) in [
            (None, true),
            (Some(serde_json::json!({})), true),
            (Some(serde_json::json!({"turns":"5"})), true),
            (Some(Value::Null), false),
            (Some(serde_json::json!({"unknown":1})), false),
        ] {
            if let Some(page) = page {
                body["page"] = page;
            }
            let cmd = envelope(action, &body.to_string());
            let parsed = parse_session_command(cmd.as_bytes());
            assert_eq!(parsed.is_ok(), ok);
            if let Ok(parsed) = parsed {
                assert_eq!(
                    serde_json::from_str::<Value>(&encode_session_command(&parsed).unwrap())
                        .unwrap(),
                    serde_json::from_str::<Value>(&cmd).unwrap()
                );
            }
        }
    }
}

#[test]
fn ast_wp1_red_history_page_accepts_parent_with_child_and_rejects_orphan_parent() {
    let target = serde_json::json!({"kind":"target","targetId":ID});
    let with_parent = serde_json::json!({
        "target": target,
        "child": "root:subagent:child-1",
        "parent": "root",
        "turns": "5",
        "mode": {"kind": "first"}
    });
    let encoded_in = envelope("history.page", &with_parent.to_string());
    let parsed = parse_session_command(encoded_in.as_bytes())
        .expect("history.page with both child and parent must be accepted");
    assert_eq!(
        serde_json::from_str::<Value>(&encode_session_command(&parsed).unwrap()).unwrap(),
        serde_json::from_str::<Value>(&encoded_in).unwrap()
    );

    for bad in [
        serde_json::json!({
            "target": target,
            "parent": "root",
            "mode": {"kind": "first"}
        }),
        serde_json::json!({
            "target": target,
            "child": "child-1",
            "parent": "",
            "mode": {"kind": "first"}
        }),
        serde_json::json!({
            "target": target,
            "child": "child-1",
            "parent": "bad\nparent",
            "mode": {"kind": "first"}
        }),
        serde_json::json!({
            "target": target,
            "child": "child-1",
            "parent": "bad\0parent",
            "mode": {"kind": "first"}
        }),
    ] {
        assert!(
            parse_session_command(envelope("history.page", &bad.to_string()).as_bytes()).is_err(),
            "invalid parent combination must be rejected: {bad}"
        );
    }
}

#[test]
fn nsi_wp1_red_session_import_wire_parser() {
    let valid = serde_json::json!({
        "selection": {
            "sourceId": ID,
            "harnessId": ID,
            "profileId": ID,
            "profileRevision": "1",
            "workspaceId": ID,
            "launchPath": "C:/fixture/codex.exe"
        },
        "nativeSessionId": "native-ext-1",
        "takeControl": true
    });
    let encoded_in = envelope("session.import", &valid.to_string());
    let parsed = parse_session_command(encoded_in.as_bytes())
        .expect("session.import with 6-field selection and takeControl must parse");
    assert_eq!(
        serde_json::from_str::<Value>(&encode_session_command(&parsed).unwrap()).unwrap(),
        serde_json::from_str::<Value>(&encoded_in).unwrap()
    );

    // takeControl omitted defaults to false and roundtrips cleanly.
    let minimal = serde_json::json!({
        "selection": {
            "sourceId": ID,
            "harnessId": ID,
            "profileId": ID,
            "profileRevision": "2",
            "workspaceId": ID,
            "launchPath": "C:/fixture/codex.exe"
        },
        "nativeSessionId": "native-ext-2"
    });
    let parsed_min =
        parse_session_command(envelope("session.import", &minimal.to_string()).as_bytes())
            .expect("omitted takeControl defaults to false");
    assert!(matches!(
        parsed_min.action(),
        SessionAction::SessionImport {
            take_control: false,
            ..
        }
    ));

    // Reject unknown fields, empty/NUL nativeSessionId, incomplete selection, non-bool takeControl.
    for bad in [
        serde_json::json!({
            "selection": {
                "sourceId": ID, "harnessId": ID, "profileId": ID,
                "profileRevision": "1", "workspaceId": ID, "launchPath": "C:/fixture/codex.exe"
            },
            "nativeSessionId": ""
        }),
        serde_json::json!({
            "selection": {
                "sourceId": ID, "harnessId": ID, "profileId": ID,
                "profileRevision": "1", "workspaceId": ID, "launchPath": "C:/fixture/codex.exe"
            },
            "nativeSessionId": "bad\0id"
        }),
        serde_json::json!({
            "selection": {
                "sourceId": ID, "harnessId": ID, "profileId": ID,
                "profileRevision": "1", "workspaceId": ID, "launchPath": "C:/fixture/codex.exe"
            },
            "nativeSessionId": "native-ext-1",
            "takeControl": "true"
        }),
        serde_json::json!({
            "selection": {
                "sourceId": ID, "harnessId": ID, "profileId": ID,
                "profileRevision": "1", "workspaceId": ID, "launchPath": "C:/fixture/codex.exe"
            },
            "nativeSessionId": "native-ext-1",
            "takeControl": null
        }),
        serde_json::json!({
            "selection": {
                "sourceId": ID, "harnessId": ID, "profileId": ID,
                "profileRevision": "1", "workspaceId": ID, "launchPath": "C:/fixture/codex.exe"
            },
            "nativeSessionId": "native-ext-1",
            "extraField": 123
        }),
        serde_json::json!({
            "selection": {
                "sourceId": ID,
                "workspaceId": ID
            },
            "nativeSessionId": "native-ext-1"
        }),
    ] {
        assert!(
            parse_session_command(envelope("session.import", &bad.to_string()).as_bytes()).is_err(),
            "invalid session.import payload must be rejected: {bad}"
        );
    }
}

#[test]
fn sdl_003_session_lifecycle_actions_parse_and_reject_invalid() {
    let preview = envelope(
        "session.delete.preview",
        &format!(r#"{{"targetId":"{ID}"}}"#),
    );
    let parsed_preview = parse_session_command(preview.as_bytes()).expect("preview parses");
    assert!(matches!(
        parsed_preview.action(),
        SessionAction::SessionDeletePreview { .. }
    ));
    assert_eq!(
        parse_session_command(encode_session_command(&parsed_preview).unwrap().as_bytes()).unwrap(),
        parsed_preview
    );

    let execute = envelope(
        "session.delete.execute",
        &format!(
            r#"{{"targetId":"{ID}","scopeTargets":["s-1","s-2"],"scopeDigest":"abc123","expectedControlEpoch":"3"}}"#
        ),
    );
    let parsed_exec = parse_session_command(execute.as_bytes()).expect("execute parses");
    assert!(matches!(
        parsed_exec.action(),
        SessionAction::SessionDeleteExecute { .. }
    ));
    assert_eq!(
        parse_session_command(encode_session_command(&parsed_exec).unwrap().as_bytes()).unwrap(),
        parsed_exec
    );

    let status = envelope(
        "session.delete.status",
        &format!(r#"{{"operationId":"{ID}"}}"#),
    );
    let parsed_status = parse_session_command(status.as_bytes()).expect("status parses");
    assert_eq!(
        parse_session_command(encode_session_command(&parsed_status).unwrap().as_bytes()).unwrap(),
        parsed_status
    );

    let audit = envelope(
        "session.delete.audit.list",
        &format!(r#"{{"targetId":"{ID}","limit":"25","cursor":"cur-1"}}"#),
    );
    let parsed_audit = parse_session_command(audit.as_bytes()).expect("audit parses");
    assert_eq!(
        parse_session_command(encode_session_command(&parsed_audit).unwrap().as_bytes()).unwrap(),
        parsed_audit
    );

    for scope in ["all", "metadata", "uploads", "transcript_cache"] {
        let maint = envelope(
            "lifecycle.maintenance.run",
            &format!(r#"{{"scope":"{scope}"}}"#),
        );
        let parsed_maint = parse_session_command(maint.as_bytes()).expect("maint parses");
        assert_eq!(
            parse_session_command(encode_session_command(&parsed_maint).unwrap().as_bytes())
                .unwrap(),
            parsed_maint
        );
    }

    // Reject unknown fields, empty scopeTargets, limit=0/101, empty status selector, invalid scope.
    for (action, bad_payload) in [
        (
            "session.delete.preview",
            format!(r#"{{"targetId":"{ID}","extra":1}}"#),
        ),
        (
            "session.delete.execute",
            format!(r#"{{"targetId":"{ID}","scopeTargets":[],"scopeDigest":"abc"}}"#),
        ),
        (
            "session.delete.execute",
            format!(r#"{{"targetId":"{ID}","scopeTargets":["bad\0"],"scopeDigest":"abc"}}"#),
        ),
        (
            "session.delete.execute",
            format!(r#"{{"targetId":"{ID}","scopeTargets":["s-1"],"scopeDigest":""}}"#),
        ),
        (
            "session.delete.execute",
            format!(
                r#"{{"targetId":"{ID}","scopeTargets":["s-1"],"scopeDigest":"abc","expectedControlEpoch":3}}"#
            ),
        ),
        ("session.delete.status", "{}".to_owned()),
        (
            "session.delete.status",
            format!(r#"{{"operationId":"{ID}","unknown":true}}"#),
        ),
        ("session.delete.audit.list", r#"{"limit":"0"}"#.to_owned()),
        ("session.delete.audit.list", r#"{"limit":"101"}"#.to_owned()),
        ("session.delete.audit.list", r#"{"cursor":""}"#.to_owned()),
        (
            "lifecycle.maintenance.run",
            r#"{"scope":"unknown"}"#.to_owned(),
        ),
        (
            "lifecycle.maintenance.run",
            r#"{"scope":"all","extra":1}"#.to_owned(),
        ),
    ] {
        assert!(
            parse_session_command(envelope(action, &bad_payload).as_bytes()).is_err(),
            "{action} must reject invalid payload: {bad_payload}"
        );
    }
}
