#[path = "history_matrix.rs"]
mod history_matrix;

use super::{
    Arc, CommandPayload, CommandResponse, Duration, HeadlessHost, HostPaths,
    InProcessProtocolClient, SessionCreateParams, SessionPromptParams, TimelineGeneration,
    history_entry, support,
};
use auriga_node::test_support::probe_harness::{PROBE_TRIGGER_SUBAGENT_APPROVAL, ProbeHarnessPort};
use auriga_protocol::{
    ApprovalCardStatus, ClientKind, CommandOutcome, ContractErrorCategory, DeviceAssertion,
    HelloFrame, HistoryDetailParams, HistoryField, PermissionDecisionInput, ServerFrame,
    SessionHistoryPageParams,
};
use auriga_transcript_store::store::FailureStage;
use std::sync::{Mutex, mpsc::sync_channel};
struct Release<'a>(&'a auriga_transcript_store::TranscriptStore);
impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.set_block_writer_for_test(false);
    }
}
const WAIT: Duration = Duration::from_secs(5);

fn start_host(tmp: &support::TempTestDir) -> (HeadlessHost, Arc<ProbeHarnessPort>) {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let mut cfg = super::new_host_config(paths, "auriga-admission");
    let port = Arc::new(ProbeHarnessPort::new());
    cfg.probe_harness = Some(port.clone());
    let host =
        HeadlessHost::start_with_device_verifier(cfg, Box::new(support::AcceptMatchingTestJws))
            .expect("host");
    (host, port)
}

async fn setup(
    tmp: &support::TempTestDir,
) -> (
    HeadlessHost,
    Arc<ProbeHarnessPort>,
    InProcessProtocolClient,
    String,
) {
    let (host, port) = start_host(tmp);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("workspace");
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".into(),
            title: Some("barrier".into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create")
    else {
        panic!("session")
    };
    (host, port, owner, created.session_id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn trns_029_admission_registration_live_interleaving() {
    for fail in [false, true] {
        admission(fail).await;
    }
}

#[allow(clippy::too_many_lines)]
async fn admission(fail: bool) {
    let tmp = support::TempTestDir::new("real-barriers");
    let (host, port, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    if fail {
        rusqlite::Connection::open(store.db_path()).expect("independent").execute_batch(
            "CREATE TRIGGER reject_registration BEFORE INSERT ON transcript_recovery BEGIN SELECT RAISE(ABORT,'test'); END"
        ).expect("inject");
    }
    let _ = owner.subscribe_cursor("root", &sid, None).await;
    let (entered, rx) = sync_channel(1);
    let (release, go) = sync_channel(1);
    auriga_control_store::recovery::block_admission(sid.clone(), entered, go);
    let command = CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.clone(),
        text: format!("interleave-barrier {PROBE_TRIGGER_SUBAGENT_APPROVAL}"),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    });
    let task = tokio::spawn(async move {
        owner.send_command(command).await.expect("prompt");
        owner
    });
    tokio::task::spawn_blocking(move || rx.recv_timeout(WAIT))
        .await
        .expect("join")
        .expect("admission");
    assert_eq!(port.prompts(), 0);
    store.set_block_writer_for_test(true);
    let guard = Release(store);
    release.send(()).expect("commit");
    let mut owner = task.await.expect("join");
    assert!(host.control_store().recovery_pending(&sid));
    let mut live = vec![];
    let approval = loop {
        let frame = owner.next_frame(WAIT).await.expect("live frame");
        if let ServerFrame::StreamDelta { frame, .. } = frame {
            if frame.delta.item_key.ends_with("barrier") {
                live.push((
                    frame.delta.subagent_session_id.clone(),
                    frame.delta.text_delta.clone(),
                    frame.stamp.event_seq().get(),
                ));
            }
            if let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                break card.approval_id;
            }
        }
    };
    assert_eq!(port.prompts(), 1);
    assert_eq!(live.len(), 6);
    assert!(live.windows(2).all(|w| w[0].2 < w[1].2));
    for (i, (scope, text, _)) in live.iter().enumerate() {
        assert_eq!(scope.as_deref(), [None, Some("left"), Some("right")][i % 3]);
        assert_eq!(text.as_deref(), Some(if i < 3 { "A" } else { "B" }));
    }
    let vote = PermissionDecisionInput::Selected {
        option_id: "allow_once".into(),
    };
    owner
        .approval_decide(&sid, &approval, vote.clone())
        .await
        .expect("commit approval while blocked");
    assert!(owner.approval_decide(&sid, &approval, vote).await.is_err());
    assert!(
        store
            .recovery_snapshot(&sid)
            .expect("independent read")
            .watermark
            .is_none()
    );
    drop(guard);
    assert!(host.wait_for_snapshot_writer(WAIT));
    let generation = store
        .recovery_snapshot(&sid)
        .expect("persisted")
        .watermark
        .expect("watermark")
        .generation;
    for scope in [None, Some("left"), Some("right")] {
        let page = store
            .query_turns_page_scoped(
                &sid,
                generation,
                scope,
                super::TurnPageDirection::ForwardFromFirst,
                None,
                5,
            )
            .expect("page");
        assert!(
            page.items
                .iter()
                .any(|it| it.item_key.ends_with("barrier") && it.text == "AB")
        );
    }
    if fail {
        assert_eq!(
            store.write_failure(&sid).expect("feedback").stage,
            FailureStage::Registration
        );
        let db = store.db_path().to_owned();
        let dir = host.paths().blobs_dir.clone();
        host.shutdown().await;
        let reopened = auriga_transcript_store::TranscriptStore::open(
            db,
            dir,
            auriga_transcript_store::TranscriptStoreConfig::default(),
        )
        .expect("restart");
        let snap = reopened.recovery_snapshot(&sid).expect("recovery");
        assert!(snap.is_dirty && snap.watermark.expect("watermark").has_write_gap);
        assert!(
            reopened
                .history_view(&sid)
                .expect("history")
                .expect("view")
                .gap
        );
    } else {
        host.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn tsref_002_waiters_and_same_key_retry() {
    for detail in [false, true] {
        for case in ["gap", "delete", "generation", "revoke", "valid"] {
            Box::pin(delivery(detail, case)).await;
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn delivery(detail: bool, case: &str) {
    let tmp = support::TempTestDir::new("delivery");
    let (host, _, _owner, sid) = setup(&tmp).await;
    let grant = support::admit_remote_client_grant(&host, "reader");
    let other = host
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: "reader".into(),
                compact_jws: "valid-test-jws".into(),
            },
        )
        .expect("second grant");
    assert_eq!(grant.client_id(), other.client_id());
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(42, 1);
    let mut initial = history_entry(g, 1);
    initial.root_session_id.clone_from(&sid);
    initial.delta.kind = auriga_protocol::TimelineItemKind::AssistantMessage;
    initial.delta.text_delta = Some("a".repeat(8192));
    store.append_delta(initial).expect("append");
    store.flush_session_clean(&sid).expect("clean");
    let command = if detail {
        CommandPayload::HistoryDetail(HistoryDetailParams {
            session_id: sid.clone(),
            generation: g,
            subagent_session_id: None,
            item_key: "1".into(),
            field: HistoryField::Message,
            revision: "1-1-0".into(),
            offset: 0,
        })
    } else {
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            session_id: sid.clone(),
            generation: Some(g),
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
            recovery_after_seq: Some(0),
            target_seq: Some(1),
            expanded_scopes: Some(vec![]),
            continuation: None,
            recovery_id: None,
        })
    };
    let app = host.app();
    let read = || app.execute_idempotent_command(&grant, "read", command.clone());
    let retry_success = || app.execute_idempotent_command(&grant, "success", command.clone());
    assert!(matches!(retry_success().await, CommandOutcome::Ok { .. }));
    let (entered, rx) = sync_channel(4);
    let (release, go) = sync_channel(4);
    let gate = Mutex::new(go);
    host.set_history_delivery_hook(Some(Arc::new(move || {
        entered.send(()).expect("enter");
        gate.lock().expect("lock").recv_timeout(WAIT).expect("gate");
    })));
    let lead = read();
    tokio::pin!(lead);
    let rx = tokio::select! {
        result=&mut lead=>panic!("unexpected early result {result:?}"),
        res=tokio::task::spawn_blocking(move||{rx.recv_timeout(WAIT).expect("dispatch");rx})=>res.expect("join"),
    };
    {
        // NSA-004：取消一个已进入等待的同键请求，保留原读取和其他等待者。
        if case == "valid" {
            let cancelled = read();
            tokio::pin!(cancelled);
            tokio::select! {
                biased;
                _ = &mut cancelled => panic!("reader bypassed delivery barrier"),
                () = tokio::task::yield_now() => {}
            }
        }
        let same = read();
        let second = app.execute_idempotent_command(&other, "read", command.clone());
        tokio::pin!(same, second);
        tokio::select! {
            biased;
            _=&mut same=>panic!("same did not wait"),
            _=&mut second=>panic!("second did not wait"),
            ()=tokio::task::yield_now()=>{}
        }
        match case {
            "gap" => store.note_unknown_gap(&sid, g.encode_token(), FailureStage::AdapterRejected),
            "delete" => store.delete_session_hard(&sid).expect("delete"),
            "generation" => {
                store
                    .revert_session_turns(&sid, TimelineGeneration::new(42, 2), 1)
                    .expect("revert");
            }
            "revoke" => {
                let local = host
                    .trust_gate()
                    .admit_local(
                        &HelloFrame::current(ClientKind::LocalWorkbench),
                        &auriga_node::test_support::LocalPeerEvidence::InProcessChannel,
                    )
                    .expect("owner");
                assert!(
                    host.trust_gate()
                        .revoke_device(local.admin_token().expect("admin"), "reader")
                        .expect("revoke")
                );
                assert!(!host.trust_gate().is_grant_current(&other));
            }
            _ => {}
        }
        host.set_history_delivery_hook(None);
        release.send(()).expect("release");
        let (leader, waiter, external) = tokio::time::timeout(WAIT, async {
            tokio::join!(&mut lead, &mut same, &mut second)
        })
        .await
        .expect("delivery after releasing barrier");
        assert!(rx.try_recv().is_err());
        let retry = tokio::time::timeout(WAIT, read())
            .await
            .expect("same-key retry");
        for result in [leader, waiter, retry, retry_success().await] {
            match (case, detail) {
                ("valid", _) => assert!(matches!(result, CommandOutcome::Ok { .. })),
                ("gap", false) => assert!(
                    matches!(result,CommandOutcome::Ok{response:CommandResponse::SessionHistoryPage(p)} if p.has_write_gap)
                ),
                ("gap", true) => assert!(matches!(
                    result,
                    CommandOutcome::Err { .. }
                        | CommandOutcome::Ok {
                            response: CommandResponse::HistoryDetail(
                                auriga_protocol::HistoryDetailResult {
                                    status: auriga_protocol::HistoryStatus::WriteGap,
                                    ..
                                }
                            )
                        }
                )),
                ("revoke", _) => assert!(matches!(
                    result,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                )),
                _ => assert!(matches!(result, CommandOutcome::Err { .. })),
            }
        }
        if detail && case == "valid" {
            assert!(matches!(external, CommandOutcome::Ok { .. }));
        } else {
            assert!(matches!(external, CommandOutcome::Err { .. }));
        }
        let mut changed = command.clone();
        match &mut changed {
            CommandPayload::SessionHistoryPage(p) => p.turns_per_page = Some(4),
            CommandPayload::HistoryDetail(p) => p.offset = 1,
            _ => unreachable!(),
        }
        let conflict = app
            .execute_idempotent_command(&grant, "read", changed)
            .await;
        assert!(
            matches!(conflict,CommandOutcome::Err{category,..} if category==if case=="revoke"{ContractErrorCategory::Unauthorized}else{ContractErrorCategory::InvalidRequest})
        );
    }
    host.shutdown().await;
}

// IMB-019 / 024。只用普通本机控制帧查询。合成历史由同一真实快照库存入，驱动不发起新回合。
fn imb_tool_facts(seq: u64) -> auriga_protocol::DisplayFacts {
    use auriga_protocol::HISTORY_DETAIL_BYTES as SIZE;
    auriga_protocol::DisplayFacts {
        call_id: Some(format!("call-{seq}")),
        category: Some("test".into()),
        status: Some("completed".into()),
        exit_code: Some(0),
        model: Some(format!("observed-{seq}")),
        effort: Some("high".into()),
        test_count: Some(3),
        started_at_ms: Some(11),
        first_output_at_ms: Some(15),
        ended_at_ms: Some(20),
        input: Some(format!("{}界-{seq}", "i".repeat(SIZE - 1))),
        output: Some(format!("{}🌱-{seq}", "o".repeat(SIZE - 2))),
        ..Default::default()
    }
}

async fn imb_tool_read(
    owner: &mut InProcessProtocolClient,
    mut p: HistoryDetailParams,
    raw: &[u8],
    id: &str,
) {
    use auriga_protocol::{HISTORY_DETAIL_BYTES, HistoryStatus};
    use base64::Engine as _;
    assert_eq!(HISTORY_DETAIL_BYTES, 65_536);
    assert!(raw.len() > HISTORY_DETAIL_BYTES && raw.len() < HISTORY_DETAIL_BYTES * 2);
    // 原文段按完整字符封存。顺序读取核实真实续点，另从字符中间的旧偏移直接读，必须逐字节一致。
    let split = std::str::from_utf8(raw)
        .expect("fixture")
        .floor_char_boundary(HISTORY_DETAIL_BYTES);
    assert!(split < HISTORY_DETAIL_BYTES);
    for (part, (start, end)) in [
        (0, split),
        (split, raw.len()),
        (HISTORY_DETAIL_BYTES, raw.len()),
    ]
    .into_iter()
    .enumerate()
    {
        p.offset = start as u64;
        let query = CommandPayload::HistoryDetail(p.clone());
        let reply = if part == 0 {
            owner.send_command_with_id(id, query).await
        } else {
            owner.send_command(query).await
        };
        let Ok(CommandResponse::HistoryDetail(piece)) = reply else {
            panic!("missing tool detail")
        };
        assert_eq!(piece.status, HistoryStatus::Complete);
        assert_eq!(piece.next_offset, (part == 0).then_some(end as u64));
        let bytes = super::STANDARD.decode(piece.data_base64).expect("base64");
        assert!(bytes == raw[start..end], "tool detail mismatch at {start}");
    }
}

async fn imb_tool_page(
    owner: &mut InProcessProtocolClient,
    sid: &str,
    generation: TimelineGeneration,
    scope: Option<&str>,
) -> Vec<(String, HistoryDetailParams)> {
    use auriga_protocol::{HistoryStatus, TimelineItemKind};
    let query = CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
        session_id: sid.into(),
        generation: Some(generation),
        subagent_session_id: scope.map(str::to_owned),
        direction: None,
        cursor_turn: None,
        turns_per_page: None,
        recovery_after_seq: None,
        target_seq: None,
        expanded_scopes: None,
        continuation: None,
        recovery_id: None,
    });
    let Ok(CommandResponse::SessionHistoryPage(page)) = owner.send_command(query).await else {
        panic!("missing page")
    };
    assert_eq!(page.generation, Some(generation));
    assert!(!page.has_write_gap);
    let calls = page
        .items
        .iter()
        .filter(|i| i.kind == TimelineItemKind::ToolCall);
    let mut pending = Vec::new();
    for (index, item) in calls.enumerate() {
        let seq = if scope.is_none() { 2 } else { 4 } + index as u64;
        assert_eq!(item.stamp.anchor_seq().get(), seq);
        assert_eq!(item.stamp.event_seq().get(), seq);
        assert_eq!(item.subagent_session_id.as_deref(), scope);
        assert_eq!(item.item_key, "tool");
        let mut display = imb_tool_facts(seq);
        let input = display.input.take().expect("input");
        let output = display.output.take().expect("output");
        display.input = Some(input[..1024].to_owned());
        display.output = Some(output[..1024].to_owned());
        assert_eq!(item.display.as_deref(), Some(&display));
        let details = item.details.as_deref().expect("tool refs");
        assert_eq!(details.len(), 2);
        for (field, source) in [
            (HistoryField::ToolInput, input),
            (HistoryField::ToolOutput, output),
        ] {
            let meta = details.iter().find(|d| d.field == field).expect("field");
            assert_eq!(meta.raw_bytes, Some(source.len() as u64));
            assert_eq!(meta.status, HistoryStatus::Available);
            assert_eq!(meta.discarded_bytes, None);
            assert_eq!(meta.revision, format!("{seq}-{seq}-0"));
            let p = HistoryDetailParams {
                session_id: sid.into(),
                generation,
                subagent_session_id: item.subagent_session_id.clone(),
                item_key: item.item_key.clone(),
                field,
                revision: meta.revision.clone(),
                offset: 0,
            };
            let id = format!("tool-detail-{seq}-{field:?}");
            imb_tool_read(owner, p.clone(), source.as_bytes(), &id).await;
            pending.push((id, p));
        }
    }
    assert_eq!(pending.len(), 4);
    pending
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn imb_019_tool_fields_revalidate_after_unlink_for_main_and_child() {
    use auriga_protocol::{
        HISTORY_DETAIL_BYTES, HISTORY_RESTART_REQUIRED, SubagentDelegationPayload, SubagentStatus,
        TimelineItemKind,
    };
    let tmp = support::TempTestDir::new("imb019");
    let (host, port, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(19, 1);
    let mut delegation = history_entry(g, 1);
    delegation.root_session_id.clone_from(&sid);
    delegation.delta.kind = TimelineItemKind::SubagentDelegation;
    delegation.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: "delegation".into(),
        subagent_session_id: "child".into(),
        parent_session_id: sid.clone(),
        parent_tool_call_id: None,
        title: "child".into(),
        status: SubagentStatus::Completed,
    });
    store.append_delta(delegation).expect("delegate");
    for seq in 2..=5 {
        let mut tool = history_entry(g, seq);
        tool.root_session_id.clone_from(&sid);
        tool.delta.item_key = "tool".into();
        tool.delta.subagent_session_id = (seq >= 4).then(|| "child".into());
        tool.delta.display = Some(Box::new(imb_tool_facts(seq)));
        store.append_delta(tool).expect("tool");
    }
    store.flush_session_clean(&sid).expect("commit");
    let mut pending = imb_tool_page(&mut owner, &sid, g, None).await;
    pending.extend(imb_tool_page(&mut owner, &sid, g, Some("child")).await);
    // 完整读取之后重新取首段，下一段到达前删除同一根的展示历史。控制库登记不变。
    for (id, p) in &pending {
        let query = CommandPayload::HistoryDetail(p.clone());
        let split = match p.field {
            auriga_protocol::HistoryField::ToolInput => HISTORY_DETAIL_BYTES - 1,
            auriga_protocol::HistoryField::ToolOutput => HISTORY_DETAIL_BYTES - 2,
            _ => panic!("tool field"),
        };
        assert!(matches!(
            owner.send_command_with_id(id, query).await,
            Ok(CommandResponse::HistoryDetail(d)) if d.next_offset == Some(split as u64)
        ));
    }
    store.delete_session_hard(&sid).expect("unlink");
    assert!(store.history_view(&sid).expect("recheck").is_none());
    for (id, mut p) in pending {
        let same = owner
            .send_command_with_id(&id, CommandPayload::HistoryDetail(p.clone()))
            .await;
        p.offset = HISTORY_DETAIL_BYTES as u64;
        let next = owner.send_command(CommandPayload::HistoryDetail(p)).await;
        for result in [same, next] {
            assert!(matches!(
                result,
                Err((ContractErrorCategory::InternalUnavailable, message))
                    if message == HISTORY_RESTART_REQUIRED
            ));
        }
    }
    assert_eq!(port.prompts(), 0);
    host.shutdown().await;
}
