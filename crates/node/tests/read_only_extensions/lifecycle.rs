//! 运行中普通连接退出、单后端关闭及同一根重启，均使用生产派发和实际投递表。
use super::*;
use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_protocol::{HarnessConfigUpdateParams, ServerFrame};
use support::{
    InProcessProtocolClient as Client,
    process_identity::{self, Launch, Snapshot},
};
use tokio::sync::mpsc::Receiver;

const ALIAS: &str = "other-name";
const OWNER: &str = "local:owner";

async fn connections(host: &HeadlessHost, n: usize) {
    tokio::time::timeout(WAIT, async {
        while host
            .connection_registry()
            .active_client_connection_count(OWNER)
            .await
            != n
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("owner registrations");
}

async fn end(mut rx: Receiver<ServerFrame>) {
    tokio::time::timeout(WAIT, async {
        while let Some(frame) = rx.recv().await {
            assert!(!matches!(frame, ServerFrame::Goodbye { .. }));
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                assert!(!frame.delta.item_key.ends_with(":turn_end"));
            }
        }
    })
    .await
    .expect("ordinary disconnect");
}

fn policy(db: &rusqlite::Connection, id: &str) -> (i64, i64) {
    db.query_row(
        "SELECT revision,epoch FROM extension_policy JOIN extension_grants USING(id)
         WHERE enabled=1 AND kind=1 AND id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

async fn assert_confirmed(host: &HeadlessHost, root: &TempTestDir, pair: &Pair, n: u32) {
    until(|| {
        pair.sink.returned.load(Ordering::SeqCst) >= n
            && pair.peer.returned.load(Ordering::SeqCst) >= n
    })
    .await;
    let a = pair.sink.events();
    let b = pair.peer.events();
    let count = usize::try_from(n).unwrap();
    assert_eq!(a.len(), count);
    assert!(a == b && a.iter().all(|e| e.kind == Kind::TurnCompleted));
    assert_eq!(
        a.iter().map(|e| &e.id).collect::<BTreeSet<_>>().len(),
        count
    );
    // 回调返回不代表确认已提交。分别从控制库提交后的快照读回。
    for attempt in 0..32 {
        let db = backup(root, host, &format!("ok-{n}-{attempt}"));
        let done = [ID, PEER].iter().all(|id| {
            assert_eq!(policy(&db, id), (2, 2));
            a.iter().all(|e| accepted(&db, id, e) == Some(true))
        });
        if done {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("missing committed receipt")
}

fn exactly_once(pair: &Pair) {
    let calls = pair.driver.calls();
    assert!(
        calls.inputs.eq(&["bound", "one", "none"]),
        "unexpected driver input sequence"
    );
    assert_eq!(
        (
            calls.opens,
            calls.creates,
            calls.completed,
            calls.cancelled,
            calls.released,
            calls.shutdowns
        ),
        (1, 1, 3, 0, 0, 0)
    );
}

fn check_observed_frame(
    received: Option<ServerFrame>,
    sid: &str,
    generation: TimelineGeneration,
    seq: u64,
    turn: u32,
    input: Option<&str>,
) {
    let Some(ServerFrame::StreamDelta {
        subscription_id,
        frame,
    }) = received
    else {
        panic!("缺少第 {turn} 轮第 {seq} 条时间线事件");
    };
    assert_eq!(subscription_id, "watch");
    assert!(frame.stream_id == sid && frame.delta.is_complete && !frame.coalesced);
    assert_eq!(frame.stamp.generation(), generation);
    assert_eq!(frame.stamp.event_seq().get(), seq);
    assert_eq!(frame.delta.turn_index, turn);
    assert!(frame.delta.subagent_session_id.is_none());
    if let Some(text) = input {
        assert_eq!(
            frame.delta.kind,
            auriga_protocol::TimelineItemKind::UserPrompt
        );
        assert!(matches!(frame.delta.text_delta.as_deref(), Some(actual) if actual == text));
    } else {
        assert_eq!(frame.delta.item_key, format!("t{turn}:turn_end"));
        // 正常 end_turn 原帧无文本，取消才带显式空串。
        assert!(frame.delta.text_delta.is_none());
    }
}

async fn detach(
    host: &HeadlessHost,
    root: &TempTestDir,
    pair: &Pair,
    mut o: Owner,
    sid: &str,
) -> TimelineGeneration {
    let mut c = Client::connect_local_owner(host).await;
    assert!(
        c.welcome_node_id.eq(&host.node_id()),
        "unexpected node identity"
    );
    connections(host, 2).await;
    let generation = c.read_summary(sid).await.generation;
    // 先读完第 0 轮回放，避免旧终态替代发起方断开后的实时终态。
    let mut first = c.subscribe_cursor("watch", sid, None).await;
    if first.is_none() {
        first = c.next_frame(WAIT).await;
    }
    check_observed_frame(first, sid, generation, 1, 0, Some("bound"));
    check_observed_frame(c.next_frame(WAIT).await, sid, generation, 2, 0, None);
    let mut trace = host.connection_registry().observe_frames();
    let mut cleanups = || {
        let mut seen = vec![];
        loop {
            match trace.try_recv() {
                Ok((_, _, entry, _, flag))
                    if matches!(entry, "cleanup" | "cleaned" | "shutdown") =>
                {
                    seen.push((entry, flag));
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::TryRecvError::Empty) => return seen,
                Err(err) => panic!("cleanup observations unavailable {err}"),
            }
        }
    };
    pair.driver.pause_next();
    o.submit(sid, "one", "one").await;
    until(|| pair.driver.paused()).await;
    assert!(c.read_summary(sid).await.is_running);
    check_observed_frame(c.next_frame(WAIT).await, sid, generation, 3, 1, Some("one"));
    drop(o.tx);
    end(o.rx).await;
    connections(host, 1).await;
    assert!(cleanups().is_empty());
    assert_eq!(pair.driver.calls().completed, 1);
    pair.driver.proceed().await;
    check_observed_frame(c.next_frame(WAIT).await, sid, generation, 4, 1, None);
    assert_confirmed(host, root, pair, 3).await;
    pair.driver.pause_next();
    let cmd = CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.into(),
        text: "none".into(),
        attachment_blob_ids: vec![],
        effort: None,
        turn_options: BTreeMap::default(),
    });
    assert!(c.send_command_with_id("last", cmd).await.is_ok());
    until(|| pair.driver.paused()).await;
    assert!(c.read_summary(sid).await.is_running);
    // 下一条必须是第 2 轮输入，排除缓冲中重复的第 1 轮终态。
    check_observed_frame(
        c.next_frame(WAIT).await,
        sid,
        generation,
        5,
        2,
        Some("none"),
    );
    let tail = c.finish_sending();
    connections(host, 0).await;
    end(tail).await;
    assert_eq!(cleanups(), [("cleanup", 0), ("cleaned", 0)]);
    assert_eq!(pair.driver.calls().completed, 2);
    pair.driver.proceed().await;
    assert_confirmed(host, root, pair, 4).await;
    assert_eq!(
        host.connection_registry()
            .active_client_connection_count(OWNER)
            .await,
        0
    );
    exactly_once(pair);
    generation
}

async fn reattach(
    host: &HeadlessHost,
    pair: &Pair,
    sid: &str,
    generation: TimelineGeneration,
) -> Owner {
    let mut o = owner(host, true).await;
    connections(host, 1).await;
    let list = o
        .send(
            "list-reattach",
            CommandPayload::SessionList(SessionListParams::default()),
        )
        .await;
    let CommandOutcome::Ok {
        response: CommandResponse::SessionList(list),
    } = list
    else {
        panic!("list")
    };
    let summary = list.sessions.iter().find(|s| s.session_id == sid).unwrap();
    assert_eq!(summary.generation, generation);
    assert!(!summary.is_running && summary.harness_id == ID && summary.queued_inputs == 0);
    for id in [ID, PEER] {
        o.wait(id, 4).await;
        assert_eq!(o.status(id).await.grants, [K::TurnCompleted]);
    }
    exactly_once(pair);
    o
}

async fn close_backend(
    host: &HeadlessHost,
    root: &TempTestDir,
    pair: &Pair,
    o: &mut Owner,
    sid: &str,
) {
    host.app().unload_session(sid).await;
    until(|| pair.driver.calls().released == 1).await;
    let config = CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
        harness_id: ID.into(),
        enabled: false,
        custom_program: None,
        default_permission_mode: None,
        display_name: None,
        custom_args: None,
        source: None,
    });
    assert!(matches!(
        o.send("disable-driver", config).await,
        CommandOutcome::Ok {
            response: CommandResponse::HarnessConfigUpdate(_)
        }
    ));
    let result = o.try_create(root, "disabled", ID).await;
    assert!(matches!(
        result,
        CommandOutcome::Err {
            category: Error::CapabilityUnsupported,
            ..
        }
    ));
    {
        let c = pair.driver.calls();
        assert_eq!((c.opens, c.creates, c.closed, c.shutdowns), (1, 1, 1, 0));
    }
    let adapter = host.harness_adapter();
    for name in [ID, ALIAS] {
        tokio::time::timeout(WAIT, adapter.shutdown_registered_backend(name))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pair.driver.calls().shutdowns, 1);
    }
    assert_eq!(
        adapter.shutdown_registered_backend("absent").await,
        Err(Error::InvalidRequest)
    );
}

fn acp(host: &HeadlessHost, root: &TempTestDir) -> Launch {
    let launches = process_identity::read_pid_log(&root.sub("pids"));
    assert_eq!(launches.len(), 1);
    let child = launches[0];
    assert!(Snapshot::read(&launches).unwrap().confirms(child));
    assert!(host.process_registry().is_pid_managed(child.pid));
    child
}

async fn stop_during_delivery(
    host: &HeadlessHost,
    root: &TempTestDir,
    pair: &Pair,
    o: &mut Owner,
    b: &str,
    child: Launch,
) -> Event {
    let held = pair.peer.hold();
    o.submit(b, "survivor", "after close").await;
    o.state(b, false, 0).await;
    o.wait(ID, 5).await;
    until(|| pair.peer.effects.load(Ordering::SeqCst) == 5).await;
    assert_eq!(o.status(PEER).await.pending, 1);
    let db = backup(root, host, "partial");
    let all = pair.sink.events();
    assert!(pair.peer.events() == all && all.len() == 5);
    let event = all.last().unwrap();
    for id in [ID, PEER] {
        assert_eq!(policy(&db, id), (2, 2));
        assert_eq!(accepted(&db, id, event), Some(id == ID));
    }
    assert_eq!(acp(host, root), child);
    let wire = fs::read_to_string(root.sub("wire")).unwrap();
    let prompts: Vec<_> = wire
        .lines()
        .filter(|s| s.starts_with("RPC:session/prompt:"))
        .collect();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[0].contains("before close") && prompts[1].contains("after close"));
    assert!(!held.is_closed());
    tokio::time::timeout(WAIT, host.shutdown()).await.unwrap();
    assert!(held.is_closed());
    assert_eq!(pair.peer.returned.load(Ordering::SeqCst), 4);
    assert_eq!(pair.peer.active.load(Ordering::SeqCst), 0);
    assert_eq!(pair.driver.calls().shutdowns, 1);
    let live = Snapshot::read(&[child]).unwrap();
    assert!(live.remaining(&[child]).is_empty());
    assert!(
        !live
            .pids()
            .any(|pid| host.process_registry().is_pid_managed(pid))
    );
    process_identity::report("DREG-005", &[child]);
    event.clone()
}

fn offline(root: &TempTestDir, event: &Event, unconfirmed: bool) {
    let path = root.sub("data").join("control.db");
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    for id in [ID, PEER] {
        let next = store.next_extension(id.into(), i64::MAX).unwrap();
        let p = store.extension_policy(id.into()).unwrap();
        assert!(p.enabled && p.revision == 2 && p.grants == [(1, 2)]);
        if id == PEER && unconfirmed {
            assert_eq!(p.pending, 1);
            let item = next.unwrap();
            assert!(item.event == event.id && item.epoch == 2 && item.kind == 1);
        } else {
            assert_eq!(p.pending, 0);
            assert!(next.is_none());
        }
    }
    store.shutdown().unwrap();
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(accepted(&db, ID, event), Some(true));
    assert_eq!(accepted(&db, PEER, event), Some(!unconfirmed));
    assert_eq!(fs::read_dir(root.sub("effects")).unwrap().count(), 5);
}

fn check_terminals(root: &TempTestDir, sid: &str, generation: TimelineGeneration) {
    let db = rusqlite::Connection::open_with_flags(
        root.sub("data").join("transcript.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let counts: (i64, i64) = db
        .query_row(
            "SELECT count(*),count(DISTINCT turn_index) FROM transcript_events
        WHERE root_session_id=?1 AND generation=?2 AND is_complete=1
        AND json_extract(payload_json,'$.itemKey') LIKE '%:turn_end'",
            [sid, &generation.encode_token()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (3, 3));
}

async fn restart(root: &TempTestDir, first: First, node: &str, event: &Event) {
    for count in [1, 0] {
        let pair = Pair::new(first);
        pair.peer.directory.set(root.sub("effects")).unwrap();
        let host = pair.start(root).await;
        assert!(host.node_id().eq(node), "unexpected node identity");
        let mut o = owner(&host, true).await;
        o.wait(ID, 0).await;
        o.wait(PEER, count).await;
        assert!(pair.sink.events().is_empty());
        if count == 1 {
            assert!(
                pair.peer
                    .events()
                    .as_slice()
                    .eq(std::slice::from_ref(event)),
                "unexpected event identity or order"
            );
        } else {
            assert!(pair.peer.events().is_empty());
        }
        assert_eq!(pair.peer.effects.load(Ordering::SeqCst), 0);
        assert_eq!(pair.driver.calls().creates, 0);
        host.shutdown().await;
        offline(root, event, false);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_005_zero_owners_one_backend_and_late_ack() {
    for first in ORDERS {
        let root = TempTestDir::new("dreg-owners");
        fs::create_dir(root.sub("effects")).unwrap();
        let pair = Pair::new(first);
        pair.peer.directory.set(root.sub("effects")).unwrap();
        let host = pair.start(&root).await;
        host.harness_adapter().register_alias(ALIAS, ID).unwrap();
        let mut o = owner(&host, true).await;
        for id in [ID, PEER] {
            enable(&mut o, id).await;
        }
        let sid = o.prompt_via(&root, "a", "bound", ID).await;
        o.state(&sid, false, 0).await;
        let b = o.prompt_via(&root, "b", "before close", "mock").await;
        o.state(&b, false, 0).await;
        for id in [ID, PEER] {
            o.wait(id, 2).await;
        }
        assert_confirmed(&host, &root, &pair, 2).await;
        let child = acp(&host, &root);
        let generation = detach(&host, &root, &pair, o, &sid).await;
        let mut o = reattach(&host, &pair, &sid, generation).await;
        close_backend(&host, &root, &pair, &mut o, &sid).await;
        let event = stop_during_delivery(&host, &root, &pair, &mut o, &b, child).await;
        let node = host.node_id().to_owned();
        drop(host);
        pair.assert_rejected();
        check_terminals(&root, &sid, generation);
        offline(&root, &event, true);
        restart(&root, first, &node, &event).await;
    }
}
