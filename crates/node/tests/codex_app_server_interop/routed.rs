//! 从 Node 客户端核对共享连接的实际委派、交互与子会话索引。
use super::*;
use auriga_protocol::{ElicitationCardStatus, SessionSubagentsListParams, SubagentIndexEntry};
use serde_json::json;

#[tokio::test]
async fn routed_mixed_first_approval() {
    mixed("  混合审批  ", false).await;
}

#[tokio::test]
async fn routed_mixed_first_question() {
    mixed("  混合提问  ", true).await;
}

#[tokio::test]
async fn routed_spaced_first_approval() {
    mixed("  空白审批  ", false).await;
}

#[tokio::test]
async fn routed_spaced_first_question() {
    mixed("  空白提问  ", true).await;
}

fn start_host(tmp: &TempTestDir, mode: &str) -> (HeadlessHost, PathBuf) {
    let registry = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".into(), mode.into()),
        (
            "AURIGA_MOCK_CODEX_STDIN_LOG".into(),
            tmp.sub("stdin").to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_META_LOG".into(),
            tmp.sub("meta").to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(
        tmp,
        registry,
        WAIT,
        WAIT * 2,
        Some(WAIT),
        Duration::from_millis(500),
    );
    (HeadlessHost::start(cfg).expect("isolated host"), ws)
}

struct Tree {
    sid: String,
    frames: Vec<Delta>,
    rows: Vec<SubagentIndexEntry>,
}

impl Tree {
    fn new(sid: String) -> Self {
        Self {
            sid,
            frames: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn done(&self) -> bool {
        self.frames.iter().any(|d| is_turn_terminal(&d.delta))
    }

    async fn index(
        &self,
        client: &mut InProcessProtocolClient,
        parent: Option<String>,
    ) -> Vec<SubagentIndexEntry> {
        let request = SessionSubagentsListParams {
            session_id: self.sid.clone(),
            generation: Some(self.frames.last().expect("stream stamp").stamp.generation()),
            parent_session_id: parent,
        };
        let Ok(CommandResponse::SessionSubagentsList(result)) = client
            .send_command(CommandPayload::SessionSubagentsList(request))
            .await
        else {
            panic!("query subagent index")
        };
        result.subagents
    }

    fn verify(
        &self,
        child: &str,
        body: &str,
        root: &str,
        interactions: &[&str],
        expected_diagnostics: usize,
    ) {
        assert!(
            self.frames.windows(2).all(|pair| {
                pair[0].stamp.generation() == pair[1].stamp.generation()
                    && pair[0].stamp.event_seq() < pair[1].stamp.event_seq()
            }),
            "tree ordering"
        );
        let mut delegated = false;
        let mut pending = Vec::new();
        let mut diagnostics = 0;
        let mut child_ends = 0;
        let mut root_ends = 0;
        let mut bodies = Vec::new();
        for frame in &self.frames {
            let d = &frame.delta;
            let sub = d.subagent_session_id.as_deref();
            assert!(sub.is_none() || sub == Some(child), "foreign child scope");
            assert!(
                !serde_json::to_string(d)
                    .expect("event")
                    .contains("ROUTED_PRIVATE")
            );
            if let Some(entry) = &d.delegation {
                assert!(entry.subagent_session_id == child && entry.parent_session_id == self.sid);
                let call = if child == "X" { " mix " } else { "owner" };
                assert!(
                    entry.delegation_id == format!("collab:{call}:{child}"),
                    "delegation key"
                );
                assert!(
                    entry.parent_tool_call_id.as_deref() == Some(call),
                    "tool identity"
                );
                delegated = true;
            }
            if let Some(card) = &d.approval_card {
                assert!(
                    delegated && sub == Some(child) && card.subagent_session_id.as_deref() == sub
                );
                if card.status == ApprovalCardStatus::Pending {
                    pending.push("approval");
                }
            }
            if let Some(card) = &d.elicitation_card {
                assert!(
                    delegated && sub == Some(child) && card.subagent_session_id.as_deref() == sub
                );
                if card.status == ElicitationCardStatus::Pending {
                    pending.push("question");
                }
            }
            if let Some(notice) = &d.diagnostic_notice {
                assert!(sub == Some("Y") && notice.subagent_session_id.as_deref() == sub);
                assert!(
                    notice.method.as_deref() == Some("future/diagnostic"),
                    "diagnostic method"
                );
                diagnostics += 1;
            }
            if let Some(text) = d.text_delta.as_deref() {
                assert!(!text.contains("stale-root"));
                if matches!(text, "a-root" | "b-root" | "x-body" | "y-body") {
                    bodies.push((sub, text));
                }
            }
            assert!(!d.item_key.ends_with(":error"));
            if d.item_key.ends_with(":turn_end") {
                if sub.is_some() {
                    child_ends += 1;
                } else {
                    root_ends += 1;
                }
            }
        }
        assert!(
            delegated && pending == interactions,
            "first interaction after delegation"
        );
        assert_eq!(diagnostics, expected_diagnostics);
        assert_eq!((child_ends, root_ends), (1, 1));
        assert!(
            bodies == [(Some(child), body), (None, root)],
            "child/root stream"
        );
        assert_eq!(self.rows.len(), 1);
        assert!(
            self.rows[0].subagent_session_id == child && self.rows[0].parent_session_id == self.sid
        );
    }
}

async fn answer(client: &mut InProcessProtocolClient, frame: &Delta, a: bool) {
    let sid = &frame.stream_id;
    if let Some(card) = &frame.delta.approval_card
        && card.status == ApprovalCardStatus::Pending
    {
        let option_id = if a { "accept" } else { "decline" }.to_owned();
        assert!(
            client
                .approval_decide(
                    sid,
                    &card.approval_id,
                    PermissionDecisionInput::Selected { option_id }
                )
                .await
                .is_ok(),
            "approval failed"
        );
    }
    if let Some(card) = &frame.delta.elicitation_card
        && card.status == ElicitationCardStatus::Pending
    {
        let request = ElicitationRespondParams {
            session_id: sid.clone(),
            elicitation_id: card.elicitation_id.clone(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "choice".into(),
                    selected_option_ids: vec![if a { "left" } else { "right" }.to_owned()],
                }],
                custom_note: None,
            },
        };
        assert!(
            client
                .send_command(CommandPayload::ElicitationRespond(request))
                .await
                .is_ok(),
            "question failed"
        );
    }
}

async fn observe(mut client: InProcessProtocolClient, ws: &Path, prompt: &str) -> (Tree, Tree) {
    let mut a = Tree::new(create_codex_session(&mut client, ws).await);
    let mut b = Tree::new(create_codex_session(&mut client, ws).await);
    send_text_prompt(&mut client, &b.sid, "先委派 Y").await;
    let mut started = false;
    loop {
        let timeout = if a.done() && b.done() {
            Duration::from_millis(120)
        } else {
            WAIT
        };
        let Some(next) = client.next_frame(timeout).await else {
            break;
        };
        let ServerFrame::StreamDelta { frame, .. } = next else {
            continue;
        };
        let is_a = frame.stream_id == a.sid;
        assert!(is_a || frame.stream_id == b.sid);
        if !started
            && !is_a
            && frame
                .delta
                .delegation
                .as_ref()
                .is_some_and(|d| d.subagent_session_id == "Y")
        {
            started = true;
            send_text_prompt(&mut client, &a.sid, prompt).await;
        }
        answer(&mut client, &frame, is_a).await;
        if is_a {
            a.frames.push(frame);
        } else {
            b.frames.push(frame);
        }
    }
    assert!(
        started && a.done() && b.done(),
        "incomplete dual-root execution"
    );
    a.rows = a.index(&mut client, None).await;
    b.rows = b.index(&mut client, None).await;
    if prompt == "嵌套委派" {
        let nested = a.index(&mut client, Some("X".into())).await;
        assert_eq!(nested.len(), 1);
        assert!(nested[0].parent_session_id == "X" && nested[0].subagent_session_id == "Z");
        assert!(nested[0].delegation_id == "collab: nested :Z", "nested key");
        assert!(b.index(&mut client, Some("Y".into())).await.is_empty());
    }
    (a, b)
}

async fn run_trees(prompt: &'static str) -> (Tree, Tree, Vec<Value>) {
    let tmp = TempTestDir::new("codex-mixed");
    let (host, ws) = start_host(&tmp, "routed");
    let client = InProcessProtocolClient::connect_local_owner(&host).await;
    // 即使断言失败或请求悬挂，外层也先关闭宿主并核对进程。
    let observed =
        tokio::spawn(
            async move { tokio::time::timeout(WAIT * 2, observe(client, &ws, prompt)).await },
        )
        .await;
    let pids = managed_pids_in(host.process_registry());
    host.shutdown().await;
    wait_pids_reaped(host.process_registry(), &pids).await;
    assert_eq!(pids.len(), 1);
    let (a, b) = observed
        .expect("observation failed")
        .expect("observation timeout");
    (a, b, read_wire(&tmp, pids[0]))
}

async fn mixed(prompt: &'static str, question: bool) {
    let (a, b, frames) = run_trees(prompt).await;
    let foreign = a
        .frames
        .iter()
        .filter_map(|f| f.delta.delegation.as_ref())
        .filter(|d| d.subagent_session_id == "Y")
        .count();
    println!(
        "CDRT-005 roots=2 reaped=1 frames={} foreign_delegations={foreign} foreign_rows={}",
        frames.len(),
        a.rows
            .iter()
            .filter(|d| d.subagent_session_id == "Y")
            .count()
    );
    let replies = verify_tree_wire(&frames, prompt);
    assert_eq!(replies.len(), 4);
    let x = &replies[" x-first "]["result"];
    if question {
        assert!(
            x["answers"]["choice"]["answers"] == json!(["left"]),
            "X answer"
        );
    } else {
        assert!(x["decision"] == "accept", "X approval");
    }
    assert!(
        replies["y-approve"]["result"]["decision"] == "decline",
        "Y approval"
    );
    assert!(
        replies["y-ask"]["result"]["answers"]["choice"]["answers"] == json!(["right"]),
        "Y answer"
    );
    assert!(
        replies["y-unknown"]["error"]["code"] == -32601,
        "Y unknown request"
    );
    b.verify("Y", "y-body", "b-root", &["approval", "question"], 1);
    assert_eq!(foreign, 0, "A published a delegation owned by B");
    a.verify(
        "X",
        "x-body",
        "a-root",
        &[if question { "question" } else { "approval" }],
        0,
    );
}

fn read_wire(tmp: &TempTestDir, pid: u32) -> Vec<Value> {
    let meta = std::fs::read_to_string(tmp.sub("meta")).expect("launch record");
    assert_eq!(
        meta.lines().filter(|line| line.starts_with("PID=")).count(),
        1
    );
    assert!(meta.lines().any(|line| line == format!("PID={pid}")));
    let args = meta
        .lines()
        .find_map(|s| s.strip_prefix("ARGS="))
        .expect("launch argv");
    assert!(args == "[]", "explicit mock arguments changed");
    std::fs::read_to_string(tmp.sub("stdin"))
        .expect("complete wire")
        .lines()
        .map(|line| {
            let (sender, raw) = line.split_once('\t').expect("wire record");
            assert!(sender == pid.to_string(), "different driver instance");
            let frame: Value = serde_json::from_str(raw).expect("json frame");
            assert!(frame.get("jsonrpc").is_none());
            frame
        })
        .collect()
}

fn verify_tree_wire<'a>(frames: &'a [Value], prompt: &str) -> BTreeMap<&'a str, &'a Value> {
    let mut methods = Vec::new();
    let mut replies = BTreeMap::new();
    let mut inputs = Vec::new();
    let mut threads = std::collections::BTreeSet::new();
    for frame in frames {
        let Some(method) = frame["method"].as_str() else {
            assert!(
                replies
                    .insert(frame["id"].as_str().expect("string id"), frame)
                    .is_none()
            );
            continue;
        };
        methods.push(method);
        let p = &frame["params"];
        if matches!(method, "turn/start" | "thread/start") {
            for key in [
                "model",
                "effort",
                "sandboxPolicy",
                "sandbox",
                "approvalPolicy",
            ] {
                assert!(p[key].is_null(), "unexpected configuration");
            }
        }
        if method == "turn/start" {
            assert!(p["cwd"].is_null() && threads.insert(p["threadId"].as_str().expect("thread")));
            let input = p["input"].as_array().expect("input");
            assert!(input.len() == 1 && input[0]["type"] == "text");
            inputs.push(input[0]["text"].as_str().expect("text"));
        }
    }
    let count = |name| methods.iter().filter(|m| **m == name).count();
    println!(
        "handshake={} models={} starts={} turns={} releases={} replies={}",
        count("initialize"),
        count("model/list"),
        count("thread/start"),
        count("turn/start"),
        count("thread/unsubscribe"),
        replies.len()
    );
    assert!(
        methods
            == [
                "initialize",
                "initialized",
                "thread/start",
                "model/list",
                "turn/start",
                "thread/start",
                "model/list",
                "turn/start",
                "thread/unsubscribe",
                "thread/unsubscribe",
            ],
        "changed native request sequence"
    );
    assert!(
        frames
            .iter()
            .filter(|f| f["method"] == "thread/unsubscribe")
            .all(|f| threads.remove(f["params"]["threadId"].as_str().expect("released thread")))
    );
    assert!(threads.is_empty());
    assert!(inputs == ["先委派 Y", prompt], "prompt fidelity");
    replies
}

#[tokio::test]
async fn routed_nested_repeated_and_unbound() {
    let (a, b, frames) = run_trees("嵌套委派").await;
    let replies = verify_tree_wire(&frames, "嵌套委派");
    assert_eq!(replies.len(), 3);
    assert!(
        replies["unbound-approval"]["result"]["decision"] == "cancel",
        "unbound approval"
    );
    assert!(
        replies["unbound-question"]["result"]["answers"] == json!({}),
        "unbound question"
    );
    assert!(
        replies["unbound-unknown"]["error"]["code"] == -32601,
        "unbound unknown method"
    );
    b.verify("Y", "y-body", "b-root", &[], 0);
    let mut updates = BTreeMap::new();
    let mut ends = Vec::new();
    let mut bodies = Vec::new();
    for frame in &a.frames {
        let d = &frame.delta;
        let scope = d.subagent_session_id.as_deref();
        assert!(
            d.approval_card.is_none()
                && d.elicitation_card.is_none()
                && d.diagnostic_notice.is_none()
        );
        assert!(!d.item_key.ends_with(":error"));
        if let Some(entry) = &d.delegation {
            assert!(
                frame.merge_mode == auriga_protocol::DeltaMergeMode::Replace,
                "delegation merge"
            );
            assert!(
                d.item_key == format!("delegation:{}", entry.delegation_id),
                "delegation item key"
            );
            match entry.delegation_id.as_str() {
                "collab:one:X" | "collab:two:X" => {
                    assert!(
                        scope.is_none()
                            && entry.parent_session_id == a.sid
                            && entry.subagent_session_id == "X"
                    );
                }
                "collab: nested :Z" => {
                    assert!(
                        scope == Some("X")
                            && entry.parent_session_id == "X"
                            && entry.subagent_session_id == "Z"
                    );
                }
                _ => panic!("unconfirmed delegation"),
            }
            updates.insert(entry.delegation_id.as_str(), entry.status);
        }
        if let Some(text @ ("x-body" | "y-body" | "z-body" | "a-root" | "b-root")) =
            d.text_delta.as_deref()
        {
            bodies.push((scope, text));
        }
        if d.item_key.ends_with(":turn_end") {
            ends.push(scope);
        }
    }
    assert_eq!(updates.len(), 3);
    assert!(
        updates["collab:one:X"] == SubagentStatus::Completed,
        "confirmed completion"
    );
    assert!(
        bodies
            == [
                (Some("Z"), "z-body"),
                (Some("X"), "x-body"),
                (None, "a-root")
            ],
        "nested stream contents"
    );
    assert!(
        ends == [Some("Z"), Some("X"), None],
        "duplicate or missing terminal"
    );
    assert_eq!(a.rows.len(), 2);
    for key in ["collab:one:X", "collab:two:X"] {
        assert!(a.rows.iter().any(|r| r.delegation_id == key
            && r.subagent_session_id == "X"
            && r.parent_session_id == a.sid));
    }
    println!("CDRT-006 reaped=1 roots=2 keys=3 child_ends=2 unbound_replies=3");
}

async fn next(opened: &mut OpenedHarnessSession) -> HarnessStreamEvent {
    tokio::time::timeout(WAIT, opened.events.recv())
        .await
        .expect("bounded event")
        .expect("open stream")
}

async fn idle_delegation(opened: &mut OpenedHarnessSession, call: &str, child: &str) {
    let HarnessStreamEvent::SubagentDelegated {
        delegation_id,
        parent_session_id,
        subagent_session_id,
        ..
    } = next(opened).await
    else {
        panic!("delegation must arrive first")
    };
    assert!(Some(parent_session_id) == opened.native_session_id && subagent_session_id == child);
    assert!(
        delegation_id == format!("collab:{call}:{child}"),
        "idle delegation key"
    );
    if child == "X" {
        let HarnessStreamEvent::PermissionRequested(req) = next(opened).await else {
            panic!("unexpected idle notification")
        };
        assert!(req.subagent_session_id.as_deref() == Some(child) && req.tool_call_id == call);
        let answer = auriga_node::test_support::harness::HarnessPermissionDecision::Selected {
            option_id_raw_json: r#""accept""#.into(),
        };
        assert!(req.responder.send(answer).is_ok());
        assert!(req.response_committed.await.expect("receipt"));
    }
}

async fn finish_turn(opened: &mut OpenedHarnessSession, expected: Option<&str>) {
    let mut body = None;
    loop {
        match next(opened).await {
            HarnessStreamEvent::TurnStarted { .. } => {}
            HarnessStreamEvent::Delta {
                subagent_session_id: None,
                text_delta: Some(text),
                ..
            } => {
                assert!(body.replace(text).is_none());
            }
            HarnessStreamEvent::TurnFinished { stop_reason } => {
                assert!(
                    stop_reason
                        == if expected.is_some() {
                            "end_turn"
                        } else {
                            "cancelled"
                        },
                    "turn outcome"
                );
                assert!(body.as_deref() == expected, "unexpected turn content");
                break;
            }
            _ => panic!("unexpected delayed or foreign event"),
        }
    }
}

async fn exercise_lifecycle(
    adapter: Arc<HostHarnessAdapter>,
    workspace: PathBuf,
) -> (String, String, String) {
    let spec = |id: &str| HarnessLaunchSpec {
        harness_id: "codex".into(),
        workspace_path: workspace.to_string_lossy().into_owned(),
        root_session_id: Some(id.into()),
    };
    let mut b = adapter.start_session(spec("B")).await.expect("B");
    idle_delegation(&mut b, "owner", "Y").await;
    let mut a = adapter.start_session(spec("A")).await.expect("A");
    idle_delegation(&mut a, "first", "X").await;
    let a_id = a.native_session_id.clone().unwrap();
    let b_id = b.native_session_id.clone().unwrap();
    b.handle.prompt("sibling", &[]).await.expect("B active");
    a.handle.prompt("cancel", &[]).await.expect("A active");
    let HarnessStreamEvent::TurnStarted {
        native_turn_id: cancelled,
    } = next(&mut a).await
    else {
        panic!("expected current A turn");
    };
    a.handle.cancel().await.expect("targeted interrupt");
    finish_turn(&mut a, None).await;
    finish_turn(&mut b, Some("healthy")).await;
    a.handle
        .prompt("reuse", &[])
        .await
        .expect("reuse after cancel");
    finish_turn(&mut a, Some("fresh-body")).await;
    a.handle.shutdown().await.expect("release A");
    assert!(a.events.recv().await.is_none());
    assert!(matches!(next(&mut b).await,
        HarnessStreamEvent::Delta { subagent_session_id: Some(id), text_delta: Some(text), .. }
            if id == "Y" && text == "still-bound"));
    let mut fresh = adapter
        .resume_session(spec("A"), a_id.clone())
        .await
        .expect("resume A");
    assert!(
        fresh.native_session_id.as_ref() == Some(&a_id),
        "resume identity"
    );
    idle_delegation(&mut fresh, "fresh", "X").await;
    fresh
        .handle
        .prompt("restored", &[])
        .await
        .expect("fresh turn");
    finish_turn(&mut fresh, Some("fresh-body")).await;
    fresh.handle.shutdown().await.expect("release fresh A");
    b.handle.shutdown().await.expect("release B");
    assert!(fresh.events.recv().await.is_none() && b.events.recv().await.is_none());
    (a_id, b_id, cancelled)
}

#[tokio::test]
async fn routed_idle_cancel_unload_late_frames_and_resume() {
    let tmp = TempTestDir::new("routed-lifecycle");
    let (host, ws) = start_host(&tmp, "routed-lifecycle");
    let adapter = Arc::clone(host.harness_adapter());
    let observed = tokio::spawn(async move {
        tokio::time::timeout(WAIT * 2, exercise_lifecycle(adapter, ws)).await
    })
    .await;
    let pids = managed_pids_in(host.process_registry());
    host.shutdown().await;
    wait_pids_reaped(host.process_registry(), &pids).await;
    assert_eq!(pids.len(), 1);
    let (a, b, cancelled) = observed.expect("lifecycle").expect("lifecycle timeout");
    let (a, b) = (decode_codex_native_id(&a), decode_codex_native_id(&b));
    assert!(a != b, "root collision");
    let wire = read_wire(&tmp, pids[0]);
    verify_lifecycle_wire(&wire, a, b, &cancelled);
}

fn verify_lifecycle_wire(wire: &[Value], a: &str, b: &str, cancelled: &str) {
    let mut methods = Vec::new();
    let mut replies = BTreeMap::new();
    let mut turns = Vec::new();
    let mut releases = Vec::new();
    for frame in wire {
        let Some(method) = frame["method"].as_str() else {
            assert!(
                replies
                    .insert(frame["id"].as_str().unwrap(), frame)
                    .is_none()
            );
            continue;
        };
        methods.push(method);
        let p = &frame["params"];
        if matches!(method, "turn/start" | "thread/start" | "thread/resume") {
            for key in [
                "model",
                "effort",
                "sandbox",
                "sandboxPolicy",
                "approvalPolicy",
            ] {
                assert!(p[key].is_null());
            }
        }
        match method {
            "thread/resume" => assert!(p["threadId"] == a && p["cwd"].is_string()),
            "thread/unsubscribe" => releases.push(p["threadId"].as_str().unwrap()),
            "turn/start" => {
                assert!(p["cwd"].is_null() && p["input"].as_array().unwrap().len() == 1);
                turns.push((
                    p["threadId"].as_str().unwrap(),
                    p["input"][0]["text"].as_str().unwrap(),
                ));
            }
            "turn/interrupt" => assert!(p["threadId"] == a && p["turnId"] == cancelled),
            _ => {}
        }
    }
    assert!(
        methods
            == [
                "initialize",
                "initialized",
                "thread/start",
                "model/list",
                "thread/start",
                "model/list",
                "turn/start",
                "turn/start",
                "turn/interrupt",
                "turn/start",
                "thread/unsubscribe",
                "thread/resume",
                "model/list",
                "turn/start",
                "thread/unsubscribe",
                "thread/unsubscribe"
            ],
        "lifecycle wire sequence"
    );
    assert!(
        turns == [(b, "sibling"), (a, "cancel"), (a, "reuse"), (a, "restored")],
        "turn routing"
    );
    assert!(releases == [a, a, b], "target release order");
    assert_eq!(replies.len(), 5);
    assert!(
        replies["first"]["result"]["decision"] == "accept",
        "first approval"
    );
    assert!(
        replies["fresh"]["result"]["decision"] == "accept",
        "restored approval"
    );
    assert!(
        replies["old-approval"]["result"]["decision"] == "cancel",
        "stale approval"
    );
    assert!(
        replies["old-question"]["result"]["answers"] == json!({}),
        "stale question"
    );
    assert!(
        replies["old-unknown"]["error"]["code"] == -32601,
        "stale method"
    );
    println!("CDRT-007 reaped=1 turns=4 interrupt=1 resume=1 replies=5");
}
