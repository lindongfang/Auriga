//! 从 Node 客户端核对共享连接的实际委派、交互与子会话索引。
use super::*;
use auriga_protocol::{ElicitationCardStatus, SessionSubagentsListParams, SubagentIndexEntry};
#[path = "routed/wire.rs"]
mod wire;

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
                    .contains("ROUTED_PRIVATE"),
                "private diagnostic content"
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
                assert!(
                    !text.contains("stale-root"),
                    "unexpected previous turn content"
                );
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
    if prompt.starts_with("嵌套委派") {
        let nested = a.index(&mut client, Some("X".into())).await;
        assert_eq!(nested.len(), 1);
        assert!(nested[0].parent_session_id == "X" && nested[0].subagent_session_id == "Z");
        assert!(nested[0].delegation_id == "collab: nested :Z", "nested key");
        assert!(b.index(&mut client, Some("Y".into())).await.is_empty());
    }
    (a, b)
}

async fn run_trees(prompt: &'static str) -> (Tree, Tree, wire::Capture) {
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
    (a, b, wire::Capture::read_for_session(&tmp, pids[0]))
}

#[tokio::test]
async fn routed_session_alias_matches_canonical_wire_and_rejects_mismatched_cwd() {
    let prompt = "  混合提问  ";
    let tmp = TempTestDir::new("codex-mixed-alias");
    let (host, ws) = start_host(&tmp, "routed");
    let other_ws = tmp.sub("other-workspace");
    std::fs::create_dir_all(&other_ws).expect("create sibling workspace");

    // 构造跨平台确定的同物理目录路径别名：Unix 使用符号链接覆盖 /var -> /private/var 类场景，
    // Windows 使用相对段回指原目录，确保传入拼写与宿主规范化后的物理路径严格不同。
    #[cfg(unix)]
    let alias_ws = {
        let link = tmp.sub("workspace-alias");
        std::os::unix::fs::symlink(&ws, &link).expect("create workspace alias symlink");
        link
    };
    #[cfg(windows)]
    let alias_ws = ws.join(".").join("..").join("workspace");

    let canonical_ws = auriga_platform::paths::canonicalize_workspace_path(&ws)
        .expect("canonical workspace")
        .to_string_lossy()
        .into_owned();
    let canonical_other_ws = auriga_platform::paths::canonicalize_workspace_path(&other_ws)
        .expect("canonical sibling workspace")
        .to_string_lossy()
        .into_owned();
    let alias_text = alias_ws.to_string_lossy().into_owned();
    assert_ne!(
        alias_text, canonical_ws,
        "别名输入必须与规范化物理路径拼写不同"
    );
    assert_eq!(
        auriga_platform::paths::canonicalize_workspace_path(&alias_ws)
            .expect("canonical alias")
            .to_string_lossy(),
        canonical_ws,
        "别名输入必须指向同一物理工作区目录"
    );

    let client = InProcessProtocolClient::connect_local_owner(&host).await;
    let alias_for_task = alias_ws.clone();
    let observed = tokio::spawn(async move {
        tokio::time::timeout(WAIT * 2, observe(client, &alias_for_task, prompt)).await
    })
    .await;
    let pids = managed_pids_in(host.process_registry());
    host.shutdown().await;
    wait_pids_reaped(host.process_registry(), &pids).await;
    assert_eq!(pids.len(), 1);
    let (a, b) = observed
        .expect("observation failed")
        .expect("observation timeout");

    let capture = wire::Capture::read_for_session(&tmp, pids[0]);
    capture.verify_trees(prompt, Some(true));
    // 1. 若按未规范化的别名拼写构造期望，逐字节比较必须拒绝，证明未放宽为等价路径匹配。
    capture.expect_trees_request_mismatch(prompt, Some(true), &alias_text);
    // 2. 若期望或实收帧指向另一个真实目录，逐字节比较同样必须拒绝，区分路径别名与真实错误。
    capture.expect_trees_request_mismatch(prompt, Some(true), &canonical_other_ws);
    capture.expect_trees_mutated_cwd_rejected(prompt, Some(true), &canonical_other_ws);
    // 3. 验证直接适配器读取入口仍保留夹具原始路径，不与控制面建会话入口混淆。
    let raw_capture = wire::Capture::read(&tmp, pids[0]);
    assert_eq!(raw_capture.cwd(), ws.to_string_lossy());
    assert_eq!(capture.cwd(), canonical_ws);
    b.verify("Y", "y-body", "b-root", &["approval", "question"], 1);
    a.verify("X", "x-body", "a-root", &["question"], 0);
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
    frames.verify_trees(prompt, Some(question));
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

#[tokio::test]
async fn routed_nested_repeated_and_unbound() {
    nested("嵌套委派").await;
}

#[tokio::test]
async fn routed_nested_canonical_state_only() {
    nested("嵌套委派仅状态").await;
}

#[tokio::test]
async fn routed_nested_padded_state_only() {
    nested("嵌套委派空白状态").await;
}

#[tokio::test]
async fn routed_nested_unknown_unrelated_field() {
    nested("嵌套委派无关字段").await;
}

#[tokio::test]
async fn routed_nested_unknown_positional_array() {
    nested("嵌套委派普通数组").await;
}

#[tokio::test]
async fn routed_nested_unknown_escaped_array() {
    nested("嵌套委派转义数组").await;
}

async fn nested(prompt: &'static str) {
    let (a, b, frames) = run_trees(prompt).await;
    frames.verify_trees(prompt, None);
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
    assert!(
        matches!(next(&mut b).await,
        HarnessStreamEvent::Delta { subagent_session_id: Some(id), text_delta: Some(text), .. }
            if id == "Y" && text == "still-bound"),
        "sibling stream after release"
    );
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
    wire::Capture::read(&tmp, pids[0]).verify_lifecycle(a, b, &cancelled);
}
