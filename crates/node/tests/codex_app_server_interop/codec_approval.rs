//! NDC-007/008 在同一张卡上验证无效选择、保留待决和原始决定的唯一提交。

use super::{
    ApprovalCardPayload, ApprovalCardStatus, BTreeMap, CommandPayload, CommandResponse,
    ContractErrorCategory, HeadlessHost, InProcessProtocolClient, Instant, PermissionDecisionInput,
    ServerFrame, SessionHistoryPageParams, SessionListParams, TempTestDir, Value, WAIT,
    build_isolated_host_config, collect_until_turn_end, create_driver_session, is_turn_terminal,
    mock_codex_registry, send_text_prompt, support,
};

const OPTION: &str = r#"{"optionId":"allow_\u006fnce", "label":{"unexpected":1},"name":"same","kind":"future","extra":{"n":900719925474099312345}}"#;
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
            .await?;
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
    None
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
    assert!(
        history
            .items
            .iter()
            .filter_map(|i| i.approval_card.as_ref())
            .any(|c| c.approval_id == card.approval_id && c.status == ApprovalCardStatus::Pending)
    );
}

async fn check_approval(codex: bool) {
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
                    format!(r#"[{{"optionId":42,"name":"same"}},{OPTION}]"#),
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
        assert_eq!(card.options[0].option_id_raw_json, "42");
        let opt = &card.options[1];
        assert!(opt.raw_json == OPTION && opt.option_id_raw_json == r#""allow_\u006fnce""#);
        assert!(opt.label.as_deref() == Some("same") && opt.kind.as_deref() == Some("future"));
        "allow_once"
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
    host.shutdown().await;
    let frames = replies(&tmp, id);
    assert_eq!(frames.len(), 1);
    let expected = if codex {
        format!(r#""decision":{UNKNOWN}"#)
    } else {
        r#""optionId":"allow_\u006fnce""#.into()
    };
    assert!(frames[0].contains(&expected), "native decision changed");
}

#[tokio::test]
async fn ndc_007_bad_display_keeps_valid_option_and_exact_reply() {
    check_approval(false).await;
}

#[tokio::test]
async fn ndc_008_unrecognized_client_choice_preserves_pending_card() {
    check_approval(true).await;
}
