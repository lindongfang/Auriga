//! NDC-007/008 在同一张卡上验证无效选择、保留待决和原始决定的唯一提交。

use super::{
    ApprovalAuditDecision, ApprovalCardPayload, ApprovalCardStatus, BTreeMap, CommandPayload,
    CommandResponse, ContractErrorCategory, ControlStore, HeadlessHost, InProcessProtocolClient,
    Instant, PermissionDecisionInput, ServerFrame, SessionHistoryPageParams, SessionListParams,
    TempTestDir, Value, WAIT, build_isolated_host_config, collect_until_turn_end,
    create_driver_session, is_turn_terminal, mock_codex_registry, send_text_prompt, support,
};

const OPTION: &str = r#"{"optionId":"allow_\u006fnce", "label":{"unexpected":1},"name":"same","kind":"future","extra":{"n":900719925474099312345}}"#;
const NUMBER: &str = r#"{"optionId":42,"name":"same","kind":"allow_once"}"#;
const UNKNOWN: &str = r#"{"futureRule":{"seq":900719925474099312345,"nested":true}}"#;

fn replies(tmp: &TempTestDir, id: u64) -> Vec<String> {
    let log = std::fs::read_to_string(tmp.sub("raw")).unwrap();
    log.lines()
        .filter_map(|line| {
            let frame = line.split_once('\t')?.1;
            let msg: Value = serde_json::from_str(frame).unwrap();
            (msg["id"] == id && msg.get("method").is_none()).then(|| frame.to_owned())
        })
        .collect()
}

async fn pending(client: &mut InProcessProtocolClient, sid: &str) -> Option<ApprovalCardPayload> {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let frame = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
            .expect("missing approval or terminal");
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && frame.stream_id == sid
        {
            if is_turn_terminal(&frame.delta) {
                return None;
            }
            if let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                return Some(card);
            }
        }
    }
    panic!("missing approval or terminal")
}

async fn invalid_preserves_card(
    client: &mut InProcessProtocolClient,
    sid: &str,
    card: &ApprovalCardPayload,
) {
    let attempt = client
        .approval_decide(
            sid,
            &card.approval_id,
            PermissionDecisionInput::Selected {
                option_id: "not-in-request".into(),
            },
        )
        .await;
    assert!(matches!(
        attempt,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));
    let CommandResponse::SessionList(list) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .unwrap()
    else {
        panic!("session list")
    };
    assert!(
        list.sessions
            .iter()
            .any(|s| s.session_id == sid && s.pending_approvals == 1)
    );
    let cards = history_cards(client, sid).await;
    assert!(
        cards
            .iter()
            .any(|c| c.approval_id == card.approval_id && c.status == ApprovalCardStatus::Pending)
    );
}

async fn history_cards(
    client: &mut InProcessProtocolClient,
    sid: &str,
) -> Vec<ApprovalCardPayload> {
    let CommandResponse::SessionHistoryPage(history) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: sid.into(),
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .unwrap()
    else {
        panic!("expected history")
    };
    history
        .items
        .into_iter()
        .filter_map(|i| i.approval_card)
        .collect()
}

fn check_selected_audit(
    host: &HeadlessHost,
    sid: &str,
    card: &ApprovalCardPayload,
    selected: &str,
) {
    let audit = host.control_store().list_approval_audits(sid).unwrap();
    assert_eq!(audit.len(), 1);
    assert!(
        audit[0].approval_id == card.approval_id,
        "audit belongs to another card"
    );
    assert_eq!(audit[0].decision, ApprovalAuditDecision::Selected);
    assert!(
        audit[0].selected_option_id.as_deref() == Some(selected),
        "audit choice differs"
    );
}

async fn check_approval(codex: bool, number_last: bool) {
    let tmp = TempTestDir::new("ndc-approval");
    let raw = tmp.sub("raw").to_string_lossy().into_owned();
    let (driver, id, registry) = if codex {
        (
            "codex",
            9951,
            mock_codex_registry(BTreeMap::from([
                ("AURIGA_MOCK_CODEX_STDIN_LOG".into(), raw),
                (
                    "AURIGA_MOCK_CODEX_MODE".into(),
                    "available_decisions_passthrough".into(),
                ),
            ])),
        )
    } else {
        (
            "mock",
            9001,
            support::mock_harness_registry(BTreeMap::from([
                ("AURIGA_MOCK_ACP_STDIN_LOG".into(), raw),
                (
                    "AURIGA_MOCK_PERMISSION_OPTIONS".into(),
                    if number_last {
                        format!("[{OPTION},{NUMBER}]")
                    } else {
                        format!("[{NUMBER},{OPTION}]")
                    },
                ),
            ])),
        )
    };
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, WAIT, WAIT, None, WAIT);
    let host = HeadlessHost::start(cfg).unwrap();
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_driver_session(&mut client, &ws, driver).await;
    send_text_prompt(&mut client, &sid, "[PERM_ASK]").await;
    let Some(card) = pending(&mut client, &sid).await else {
        host.shutdown().await;
        let frames = replies(&tmp, id);
        eprintln!(
            "NDC approval codex={codex} cards=0 replies={} cancelled={}",
            frames.len(),
            frames.iter().any(|s| s.contains("cancelled"))
        );
        panic!("valid option dropped due to malformed display label")
    };
    let selected = if codex {
        assert_eq!(card.options.len(), 5);
        assert!(card.options[3].kind.is_none() && card.options[3].option_id == "d3");
        "d3"
    } else {
        assert!(card.tool_call_id == "chosen-id" && card.tool_name == "chosen-name");
        assert_eq!(card.options.len(), 2);
        let n = usize::from(number_last);
        assert_eq!(card.options[n].option_id_raw_json, "42");
        let opt = &card.options[1 - n];
        assert!(opt.raw_json == OPTION && opt.option_id_raw_json == r#""allow_\u006fnce""#);
        assert!(opt.label.as_deref() == Some("same") && opt.kind.as_deref() == Some("future"));
        if number_last { "42" } else { "allow_once" }
    };
    invalid_preserves_card(&mut client, &sid, &card).await;
    assert!(replies(&tmp, id).is_empty());
    let outcome = client
        .approval_decide(
            &sid,
            &card.approval_id,
            PermissionDecisionInput::Selected {
                option_id: selected.into(),
            },
        )
        .await
        .unwrap();
    assert!(outcome.applied);
    let (_, cards, terminal) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(terminal.delta.item_key.ends_with(":turn_end"));
    assert!(
        cards
            .iter()
            .any(|c| c.approval_id == card.approval_id && c.status == ApprovalCardStatus::Approved)
    );
    check_selected_audit(&host, &sid, &card, selected);
    host.shutdown().await;
    let frames = replies(&tmp, id);
    assert_eq!(frames.len(), 1);
    let expected = if codex {
        format!(r#""decision":{UNKNOWN}"#)
    } else if number_last {
        r#""optionId":42"#.into()
    } else {
        r#""optionId":"allow_\u006fnce""#.into()
    };
    assert!(frames[0].contains(&expected), "native decision changed");
}

#[tokio::test]
async fn ndc_007_bad_display_keeps_valid_option_and_exact_reply() {
    check_approval(false, false).await;
    check_approval(false, true).await;
}

#[tokio::test]
async fn ndc_007_unaddressable_acp_options_cancel_once_without_a_card_or_audit() {
    let mut groups = Vec::new();
    for (left, right) in [
        (
            NUMBER,
            r#"{"optionId":"42","kind":"reject","label":{},"name":"B"}"#,
        ),
        (
            OPTION,
            r#"{"optionId":"allow_once","kind":"reject","name":"A"}"#,
        ),
        (NUMBER, r#"{"optionId":42,"kind":"reject","name":"A"}"#),
    ] {
        groups.push(format!("[{left},{right}]"));
        groups.push(format!("[{right},{left}]"));
    }
    for invalid in [
        r#"[42,"same","same","allow_once"]"#,
        r#"[42,7,"name",null]"#,
        "7",
        "null",
        r#"{"name":"missing"}"#,
        r#"{"optionId":42,"optionId":7}"#,
    ] {
        groups.push(format!("[{OPTION},{invalid}]"));
    }
    for (index, options) in groups.into_iter().enumerate() {
        let tmp = TempTestDir::new("ndc-acp-options");
        let registry = support::mock_harness_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_ACP_STDIN_LOG".into(),
                tmp.sub("raw").to_string_lossy().into_owned(),
            ),
            ("AURIGA_MOCK_PERMISSION_OPTIONS".into(), options),
        ]));
        let (cfg, ws) = build_isolated_host_config(&tmp, registry, WAIT, WAIT, None, WAIT);
        let host = HeadlessHost::start(cfg).unwrap();
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create_driver_session(&mut client, &ws, "mock").await;
        send_text_prompt(&mut client, &sid, "[PERM_ASK]").await;
        if pending(&mut client, &sid).await.is_some() {
            host.shutdown().await;
            panic!("case {index} published an invalid choice");
        }
        let cards = history_cards(&mut client, &sid).await;
        let CommandResponse::SessionList(list) = client
            .send_command(CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }))
            .await
            .unwrap()
        else {
            panic!("session list")
        };
        let audits = host.control_store().list_approval_audits(&sid).unwrap();
        host.shutdown().await;
        assert!(cards.is_empty(), "case {index} left a card in history");
        assert!(audits.is_empty(), "case {index} created an audit");
        assert!(
            list.sessions
                .iter()
                .any(|s| s.session_id == sid && s.pending_approvals == 0)
        );
        let frames = replies(&tmp, 9001);
        assert_eq!(frames.len(), 1, "case {index}");
        let reply: Value = serde_json::from_str(&frames[0]).unwrap();
        assert!(
            reply["result"]["outcome"] == serde_json::json!({"outcome":"cancelled"}),
            "case {index} did not return only cancellation"
        );
    }
}

#[tokio::test]
async fn ndc_008_unrecognized_client_choice_preserves_pending_card() {
    check_approval(true, false).await;
}
