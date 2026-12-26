use super::*;

const TURN: &str = r#"{"threadId":"hdzthread","input":[{"type":"text","text":" hdz正文\n\" "},{"type":"hdzblock", "seq":900719925474099312345}],"cwd":"hdzcwd","effort":"hdzeffort","model":"hdzmodel","approvalPolicy":"hdzpolicy","hdzextension":{ "hdzkey" : "hdzvalue" }}"#;

#[test]
fn initialization_models_and_turns() {
    let init = roundtrip::<CodexInitializeParams>(
        r#"{"clientInfo":{"name":"hdzname","title":"hdztitle","version":"hdzversion"},"capabilities":{"experimentalApi":true,"optOutNotificationMethods":["hdzmethod"]}}"#,
        "CodexInitializeParams",
    );
    summary(&init.client_info, "CodexClientInfo");
    summary(&init.capabilities, "CodexInitializeCapabilities");
    roundtrip::<CodexInitializeResult>(
        r#"{"userAgent":"hdzagent","codexHome":"hdzhome"}"#,
        "extra_count: 0",
    );
    roundtrip::<ModelListParams>(
        r#"{"cursor":"hdzcursor","modelProvider":"hdzprovider"}"#,
        "ModelListParams",
    );
    let list = roundtrip::<ModelListResult>(
        r#"{"data":[{"id":"hdzid","model":"hdzmodel","displayName":"hdzname"}],"nextCursor":"hdznext"}"#,
        "ModelListResult",
    );
    summary(&list.data[0], "CodexModelEntry");
    assert!(
        list.data[0].canonical_model_id() == Some("hdzmodel"),
        "model changed"
    );
    roundtrip::<ThreadStartParams>(
        r#"{"cwd":"hdzcwd","model":"hdzmodel","approvalPolicy":"hdzpolicy","sandbox":"hdzsandbox"}"#,
        "ThreadStartParams",
    );
    roundtrip::<ThreadResumeParams>(
        r#"{"threadId":"hdzthread","cwd":"hdzcwd"}"#,
        "ThreadResumeParams",
    );
    roundtrip::<TurnStartParams>(TURN, "extra_count: 1");
}

fn review_targets() -> [(CodexReviewTarget, &'static str, &'static str); 5] {
    use CodexReviewTarget::{BaseBranch, Commit, Custom, UncommittedChanges};
    [
        (
            UncommittedChanges,
            r#"{"type":"uncommittedChanges"}"#,
            "UncommittedChanges",
        ),
        (
            BaseBranch {
                branch: "hdzbranch".into(),
            },
            r#"{"type":"baseBranch","branch":"hdzbranch"}"#,
            "BaseBranch",
        ),
        (
            Commit {
                sha: "hdzsha".into(),
                title: Some("hdztitle".into()),
            },
            r#"{"type":"commit","sha":"hdzsha","title":"hdztitle"}"#,
            "Commit",
        ),
        (
            Commit {
                sha: "hdzsha".into(),
                title: None,
            },
            r#"{"type":"commit","sha":"hdzsha"}"#,
            "Commit",
        ),
        (
            Custom {
                instructions: " hdzinstructions\n\" ".into(),
            },
            r#"{"type":"custom","instructions":" hdzinstructions\n\" "}"#,
            "Custom",
        ),
    ]
}

fn review_request(target: &CodexReviewTarget) -> ReviewStartParams {
    ReviewStartParams {
        thread_id: "hdzthread".into(),
        target: target.clone(),
        delivery: Some("inline".into()),
        extra: [(
            "hdzkey".into(),
            decode(r#"{ "hdzvalue":900719925474099312345 }"#),
        )]
        .into(),
    }
}

#[test]
fn turn_and_review_bytes_are_lossless() {
    let turn: TurnStartParams = decode(TURN);
    encoded(&turn, TURN);
    let _ = format!("{turn:?} {turn:#?}");
    encoded(&turn, TURN);
    for (target, wire, _) in review_targets() {
        let request = review_request(&target);
        let expected = format!(
            r#"{{"threadId":"hdzthread","target":{wire},"delivery":"inline","hdzkey":{{ "hdzvalue":900719925474099312345 }}}}"#
        );
        let check = || {
            assert!(
                request.target == target && request.thread_id == "hdzthread",
                "review target changed"
            );
            assert!(
                request.delivery.as_deref() == Some("inline"),
                "delivery changed"
            );
            encoded(&request.target, wire);
            encoded(&request, &expected);
        };
        check();
        let _ = format!("{target:?} {target:#?} {request:?} {request:#?}");
        check();
    }
}

#[test]
fn review_targets_and_nested_requests() {
    for (target, _, kind) in review_targets() {
        let output = summary(&target, kind);
        if matches!(target, CodexReviewTarget::Custom { .. }) {
            assert!(output.iter().all(|text| text.contains("[REDACTED]")));
        }
        let mut request = review_request(&target);
        summary(&request, "ReviewStartParams");
        request.delivery = Some("hdzdelivery".into());
        summary(&request, "extra_count: 1");
    }
}

#[test]
fn items_and_parent_notifications() {
    for (fields, kind) in [
        (
            r#""type":"userMessage","content":[{"hdzkey":"hdzcontent"}]"#,
            "UserMessage",
        ),
        (
            r#""type":"agentMessage","text":"hdzresponse""#,
            "AgentMessage",
        ),
        (r#""type":"plan","text":"hdzplan""#, "Plan"),
        (
            r#""type":"reasoning","summary":["hdzsummary"],"content":["hdzreasoning"]"#,
            "Reasoning",
        ),
        (
            r#""type":"commandExecution","command":"hdzcommand","status":"hdzstatus","aggregatedOutput":"hdzoutput""#,
            "CommandExecution",
        ),
        (
            r#""type":"fileChange","status":"hdzstatus","changes":[{"path":"hdzpath","diff":"hdzdiff"}]"#,
            "FileChange",
        ),
        (
            r#""type":"mcpToolCall","server":"hdzserver","tool":"hdztool","status":"hdzstatus""#,
            "McpToolCall",
        ),
        (
            r#""type":"dynamicToolCall","tool":"hdztool","status":"hdzstatus""#,
            "DynamicToolCall",
        ),
        (r#""type":"webSearch","query":"hdzsearch""#, "WebSearch"),
        (
            r#""type":"collabAgentToolCall","senderThreadId":"hdzsender","receiverThreadIds":["hdzreceiver"],"prompt":"hdzprompt","agentsStates":{"hdzstate":{"message":"hdzmessage"}} "#,
            "CollabAgentToolCall",
        ),
        (r#""type":"hdzfuture""#, "Unknown"),
    ] {
        let wire = format!(
            r#"{{"threadId":"hdzthread","turnId":"hdzturn","item":{{"id":"hdzitem",{fields}}}}}"#
        );
        let notice = notification("item/completed", &wire);
        let CodexServerNotification::ItemCompleted { item, .. } = &notice else {
            panic!("item missing")
        };
        assert!(item.item_id() == Some("hdzitem"), "item id changed");
        match item {
            CodexThreadItem::FileChange { changes, .. } => {
                assert!(changes[0].path == "hdzpath", "path changed");
                summary(&changes[0], "CodexFileUpdateChange");
            }
            CodexThreadItem::CollabAgentToolCall {
                agents_states,
                sender_thread_id,
                receiver_thread_ids,
                ..
            } => {
                assert!(
                    sender_thread_id == "hdzsender" && receiver_thread_ids == &["hdzreceiver"],
                    "delegation changed"
                );
                let state = agents_states.get("hdzstate").expect("state key");
                assert!(
                    state.message.as_deref() == Some("hdzmessage"),
                    "state changed"
                );
                summary(state, "CollabAgentState");
            }
            CodexThreadItem::Unknown { item_type, .. } => {
                assert!(item_type == "hdzfuture", "unknown item changed");
            }
            _ => {}
        }
        summary(item, kind);
        summary(&notice, "ItemCompleted");
    }
}

fn notification(method: &str, wire: &str) -> CodexServerNotification {
    let notice = CodexServerNotification::parse(method, Some(&decode::<Box<RawValue>>(wire)))
        .expect("notification");
    assert!(
        notice.thread_id() == Some("hdzthread"),
        "notification target changed"
    );
    notice
}

#[test]
fn deltas_status_and_unknown_methods() {
    for (method, kind) in [
        ("item/agentMessage/delta", "AgentMessageDelta"),
        ("item/plan/delta", "PlanDelta"),
        ("item/reasoning/textDelta", "ReasoningTextDelta"),
        (
            "item/reasoning/summaryTextDelta",
            "ReasoningSummaryTextDelta",
        ),
        (
            "item/commandExecution/outputDelta",
            "CommandExecutionOutputDelta",
        ),
        ("item/fileChange/outputDelta", "FileChangeOutputDelta"),
    ] {
        let notice = notification(
            method,
            r#"{"threadId":"hdzthread","turnId":"hdzturn","itemId":"hdzitem","delta":"hdzdelta"}"#,
        );
        summary(&notice, kind);
    }
    for (method, fields, kind) in [
        (
            "turn/plan/updated",
            r#""explanation":"hdzwhy","plan":[{"step":"hdzstep","status":"completed"}]"#,
            "TurnPlanUpdated",
        ),
        (
            "turn/diff/updated",
            r#""diff":"hdzdiff""#,
            "TurnDiffUpdated",
        ),
        (
            "item/fileChange/patchUpdated",
            r#""itemId":"hdzitem","changes":[{"path":"hdzpath","kind":{"type":"update","movePath":"hdzmove"},"diff":"hdzpatch"}]"#,
            "FileChangePatchUpdated",
        ),
        (
            "error",
            r#""error":{"message":"hdzerror","hdzkey":"hdzvalue"}"#,
            "Error",
        ),
        (
            "serverRequest/resolved",
            r#""requestId":"hdzrequest""#,
            "ServerRequestResolved",
        ),
        ("hdzmethod", r#""hdzextra":true"#, "Unknown"),
    ] {
        let notice = notification(
            method,
            &format!(r#"{{"threadId":"hdzthread","turnId":"hdzturn",{fields}}}"#),
        );
        match &notice {
            CodexServerNotification::TurnPlanUpdated { plan, .. } => {
                summary(&plan[0], "CodexTurnPlanStep");
            }
            CodexServerNotification::FileChangePatchUpdated { changes, .. } => {
                summary(&changes[0].kind, "Update");
                summary(&changes[0], "CodexFilePatchChange");
            }
            CodexServerNotification::Unknown { method, .. } => {
                assert!(method == "hdzmethod", "unknown method changed");
            }
            _ => {}
        }
        summary(&notice, kind);
    }
}

#[test]
fn approvals_keep_unknown_decision_bytes() {
    let wire = r#"{"hdzfuture":{ "hdzseq":900719925474099312345 }}"#;
    let decision: CodexApprovalDecision = decode(wire);
    assert!(matches!(
        CodexApprovalDecision::from_raw_json_or_id(wire),
        CodexApprovalDecision::Cancel
    ));
    encoded(&decision, wire);
    summary(&decision, "RawJson");
    assert!(decision.as_raw_json_literal() == wire, "decision changed");
    encoded(&decision, wire);
    let request = CodexApprovalRequest {
        meta: CodexApprovalMeta {
            raw_id: decode(r#""hdzid""#),
            correlation_id: RpcCorrelationId::from("hdzid"),
            kind: CodexApprovalKind::CommandExecution,
            thread_id: "hdzthread".into(),
            turn_id: "hdzturn".into(),
            item_id: "hdzitem".into(),
            reason: Some("hdzreason".into()),
            available_decisions: Some(vec![decode(wire), decode(r#""accept""#)]),
        },
        cancellation: CancellationToken::new(),
        response_committed: tokio::sync::oneshot::channel().1,
    };
    summary(&request.meta, "[REDACTED; count=2]");
    summary(&request, "CodexApprovalRequest");
    assert!(
        request
            .meta
            .available_decisions
            .as_ref()
            .expect("decisions")[0]
            .get()
            == wire,
        "available decision changed"
    );
}
