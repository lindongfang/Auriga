//! 首帧握手后的真实权限、回合和接收结果。
use super::*;
use auriga_protocol::{ApprovalCardStatus, PermissionDecisionInput, ServerFrame};
use support::InProcessProtocolClient as Client;

const FAILED: Option<K> = Some(K::TurnFailed);
const PENDING: Option<K> = Some(K::ApprovalPending);
const MARKERS: &[&str] = &[
    "dreg-body-S71",
    "dreg-native-S72",
    "dreg-input-S73",
    "dreg-output-S74",
    "dreg-command-S75",
    "dreg-summary-S76",
    "dreg-path-S77",
    "dreg-credential-S78",
    "dreg-error-S79",
    "AURIGA_E2E_TOOL_ARG_SECRET_9911",
    "extraMeta",
    "elevated",
    "simulated_run_failure",
];

fn minimal(value: &str) {
    for marker in MARKERS {
        assert!(
            !value.contains(marker),
            "unexpected synthetic marker in exposed data"
        );
    }
}

fn check_acp(root: &TempTestDir) {
    let wire = fs::read_to_string(root.sub("wire")).unwrap();
    let prompts: Vec<_> = wire
        .lines()
        .filter(|s| s.starts_with("RPC:session/prompt:"))
        .collect();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[0].contains("dreg-error-S79"));
    assert!(
        prompts[1..]
            .iter()
            .all(|s| s.contains("dreg-credential-S78"))
    );
    let counters = fs::read_to_string(root.sub("calls")).unwrap();
    assert_eq!(
        counters
            .matches("perm_decision:selected:str:allow_once")
            .count(),
        1
    );
}

fn check_tables(db: &rusqlite::Connection) {
    for table in [
        "extension_policy",
        "extension_grants",
        "extension_publication",
        "extension_delivery",
    ] {
        let mut query = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = query.column_count();
        let mut rows = query.query([]).unwrap();
        let mut count = 0;
        while let Some(row) = rows.next().unwrap() {
            for i in 0..columns {
                if let rusqlite::types::ValueRef::Text(data) = row.get_ref(i).unwrap() {
                    minimal(std::str::from_utf8(data).unwrap());
                }
            }
            count += 1;
        }
        assert!(count > 0);
    }
}

fn check_log(dir: &std::path::Path) {
    for file in fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.is_file() {
            minimal(&String::from_utf8_lossy(&fs::read(&path).unwrap()));
        } else if path.is_dir() {
            check_log(&path);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_002_reject_wrong_node_category_or_enum_before_idempotency() {
    let roots = [TempTestDir::new("rights-a"), TempTestDir::new("rights-b")];
    let a = Pair::new(First::Factory).start(&roots[0]).await;
    let b = Pair::new(First::Subscriber).start(&roots[1]).await;
    let mut o = owner(&a, true).await;
    let mut other = owner(&b, true).await;
    assert!(a.node_id().ne(b.node_id()), "unexpected node identity");
    let remote = other.status(ID).await;
    let before = o.status(ID).await;
    let wrong = other.op(ID, Op::Enable, None);
    assert!(matches!(
        o.send("other", wrong).await,
        CommandOutcome::Err {
            category: Error::InvalidRequest,
            ..
        }
    ));
    assert_eq!(other.status(ID).await, remote);
    assert_eq!(o.status(ID).await, before);
    denied(
        &mut o,
        "missing",
        "missing",
        Op::Enable,
        None,
        Error::InvalidRequest,
    )
    .await;
    enable(&mut o, PEER).await;
    let peer = o.status(PEER).await;
    for kind in [FAILED, PENDING] {
        denied(
            &mut o,
            &format!("peer-{kind:?}"),
            PEER,
            Op::Grant,
            kind,
            Error::InvalidRequest,
        )
        .await;
    }
    assert_eq!(o.status(PEER).await, peer);
    o.change("enable", ID, Op::Enable, None).await;
    let old = o.status(ID).await;
    for (op, kind) in [
        (Op::Unknown, None),
        (Op::Grant, Some(K::Unknown)),
        (Op::Revoke, Some(K::Unknown)),
    ] {
        for key in ["enable", "retry"] {
            denied(&mut o, key, ID, op, kind, Error::InvalidRequest).await;
        }
    }
    assert_eq!(o.status(ID).await, old);
    assert_eq!(
        o.change("retry", ID, Op::Grant, COMPLETED).await.grants,
        [K::TurnCompleted]
    );
    assert_eq!(other.status(ID).await, remote);
    a.shutdown().await;
    b.shutdown().await;
}

pub(super) async fn pending(
    root: &TempTestDir,
    host: &HeadlessHost,
    o: &mut Owner,
    tag: &str,
) -> (Client, String, String) {
    let sid = o.create_via(root, tag, "mock").await;
    let mut c = Client::connect_local_owner(host).await;
    c.subscribe_cursor("approval", &sid, None).await;
    o.submit(&sid, tag, "[PERM_ASK] dreg-credential-S78").await;
    let id = tokio::time::timeout(WAIT, async {
        loop {
            if let ServerFrame::StreamDelta { frame, .. } = c.recv_frame().await.unwrap()
                && let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                break card.approval_id;
            }
        }
    })
    .await
    .expect("pending approval");
    o.state(&sid, true, 1).await;
    (c, sid, id)
}

pub(super) async fn approve(mut c: Client, sid: &str, id: &str) {
    assert!(
        c.approval_decide(
            sid,
            id,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".into()
            }
        )
        .await
        .is_ok()
    );
}

fn assert_delivered(db: &rusqlite::Connection, events: &[Event], peer: &[Event]) {
    check_tables(db);
    let mut ids = BTreeSet::new();
    for event in events {
        let Event { id, kind } = event;
        minimal(&format!("{event:?}"));
        assert_eq!(id.len(), 64);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(ids.insert(id));
        assert_eq!(accepted(db, ID, event), Some(true));
        assert_eq!(
            accepted(db, PEER, event),
            (*kind == Kind::TurnCompleted).then_some(true)
        );
    }
    assert_eq!(
        events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [
            Kind::TurnFailed,
            Kind::ApprovalPending,
            Kind::TurnCompleted,
            Kind::ApprovalPending,
            Kind::TurnCompleted
        ]
    );
    assert!(
        peer.eq(&[events[2].clone(), events[4].clone()]),
        "unexpected event identity or order"
    );
}

async fn tool_sample(root: &TempTestDir, host: &HeadlessHost, o: &mut Owner) {
    let sid = o.create_via(root, "dreg-path-S77", ID).await;
    let mut c = Client::connect_local_owner(host).await;
    c.subscribe_cursor("tool", &sid, None).await;
    o.submit(&sid, "facts", "dreg-body-S71").await;
    tokio::time::timeout(WAIT, async {
        loop {
            if let ServerFrame::StreamDelta { frame, .. } = c.recv_frame().await.unwrap()
                && frame.delta.kind == auriga_protocol::TimelineItemKind::ToolCall
            {
                // 实时帧只含摘要，结构化输入和输出在宿主展示库。
                assert!(frame.delta.display.is_none());
                assert_eq!(frame.delta.text_delta.as_deref(), Some(MARKERS[5]));
                break;
            }
        }
    })
    .await
    .expect("tool delta");
    o.state(&sid, false, 0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_002_003_owner_approves_while_events_remain_minimal() {
    for first in ORDERS {
        let root = TempTestDir::new("dreg-disclosure");
        let pair = Pair::new(first);
        let host = pair.start(&root).await;
        let mut o = owner(&host, true).await;
        enable(&mut o, PEER).await;
        o.change("enable", ID, Op::Enable, None).await;
        assert_eq!(
            o.change("failed", ID, Op::Grant, FAILED).await.grants,
            [K::TurnFailed]
        );
        let failed = o
            .prompt_via(&root, "failure", "[FAIL_RUN] dreg-error-S79", "mock")
            .await;
        o.state(&failed, false, 0).await;
        o.wait(ID, 1).await;
        o.wait(PEER, 0).await;
        o.change("pending", ID, Op::Grant, PENDING).await;
        let (c, sid, approval) = pending(&root, &host, &mut o, "approve").await;
        o.wait(ID, 2).await;
        o.wait(PEER, 0).await;
        o.change("done", ID, Op::Grant, COMPLETED).await;
        approve(c, &sid, &approval).await;
        o.state(&sid, false, 0).await;
        o.wait(ID, 3).await;
        o.wait(PEER, 1).await;
        let (mut c, cancel, id) = pending(&root, &host, &mut o, "cancel").await;
        o.wait(ID, 4).await;
        assert!(matches!(
            o.send(
                "stop",
                CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: cancel.clone()
                })
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        o.state(&cancel, false, 0).await;
        let (_, msg) = c
            .approval_decide(
                &cancel,
                &id,
                PermissionDecisionInput::Selected {
                    option_id: "allow_once".into(),
                },
            )
            .await
            .expect_err("cancelled");
        minimal(&msg);
        o.wait(ID, 4).await;
        o.wait(PEER, 1).await;
        tool_sample(&root, &host, &mut o).await;
        o.wait(ID, 5).await;
        o.wait(PEER, 2).await;
        for name in [ID, PEER] {
            let status = o.status(name).await;
            minimal(&serde_json::to_string(&status).unwrap());
            assert_eq!(status.failures + status.enqueue_errors + status.pending, 0);
        }
        let db = backup(&root, &host, "ledger");
        let events = pair.sink.events();
        assert_delivered(&db, &events, &pair.peer.events());
        effects::verify(&root, &events[4]);
        assert!(
            pair.driver.calls().inputs.eq(&["dreg-body-S71"]),
            "unexpected driver input sequence"
        );
        check_acp(&root);
        host.shutdown().await;
        check_log(&root.sub("logs"));
        let history = rusqlite::Connection::open_with_flags(
            root.sub("data").join("transcript.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let facts:String=history.query_row(
            "SELECT payload_json FROM transcript_events WHERE json_extract(payload_json,'$.display.callId')=?1",
            [MARKERS[1]],|row|row.get(0)).unwrap();
        assert!(
            MARKERS[1..6].iter().all(|marker| facts.contains(marker)),
            "structured tool control missing from host history"
        );
    }
}
