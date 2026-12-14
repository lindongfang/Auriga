//! 真实嵌入节点、首帧协商与模拟 ACP 进程。
mod support;
use auriga_extension::api::{Event, Kind, Reception};
use auriga_node::test_support::extension_probe::{Probe, observe_next_start};
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{
    ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse, ExtensionCommand,
    ExtensionKind as K, ExtensionOp as Op, ExtensionStatus, FEATURE_READ_ONLY_EXTENSIONS_V1,
    HelloFrame, ServerFrame, SessionCreateParams, SessionPromptParams,
};
use auriga_protocol::{SessionCancelParams, SessionListParams};
use std::{
    fs,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use support::{TempTestDir, find_mock_acp_exe};
use tokio::sync::mpsc::{Receiver, Sender};

fn start(root: &TempTestDir) -> Node {
    Node::start(NodeConfig::new(root.sub("data"), root.sub("logs")).unwrap()).unwrap()
}
struct Owner {
    node: String,
    tx: Sender<ClientFrame>,
    rx: Receiver<ServerFrame>,
    seq: u32,
}
impl Owner {
    async fn connect(node: &Node, kind: ClientKind, feature: bool) -> Self {
        let (tx, mut rx) = node.open_in_process_channel();
        let mut hello = HelloFrame::current(kind);
        if feature {
            hello.features.push(FEATURE_READ_ONLY_EXTENSIONS_V1.into());
        }
        tx.send(ClientFrame::Hello {
            hello,
            device_assertion: None,
        })
        .await
        .unwrap();
        let Some(ServerFrame::Welcome { welcome }) = rx.recv().await else {
            panic!("welcome")
        };
        assert_eq!(
            welcome
                .accepted_features
                .iter()
                .any(|f| f == FEATURE_READ_ONLY_EXTENSIONS_V1),
            feature
        );
        Self {
            node: node.node_id().into(),
            tx,
            rx,
            seq: 0,
        }
    }
    async fn send(&mut self, id: &str, command: CommandPayload) -> CommandOutcome {
        self.tx
            .send(ClientFrame::Command {
                request_id: id.into(),
                command,
            })
            .await
            .unwrap();
        let Some(ServerFrame::CommandResult {
            request_id,
            outcome,
        }) = tokio::time::timeout(Duration::from_secs(12), self.rx.recv())
            .await
            .unwrap()
        else {
            panic!("response")
        };
        assert_eq!(request_id, id);
        outcome
    }
    fn op(&self, name: &str, operation: Op, kind: Option<K>) -> CommandPayload {
        CommandPayload::ReadOnlyExtension(ExtensionCommand {
            extension_id: name.into(),
            operation,
            kind,
            node_id: self.node.clone(),
        })
    }
    async fn change(&mut self, key: &str, name: &str, op: Op, kind: Option<K>) -> ExtensionStatus {
        let command = self.op(name, op, kind);
        let result = self.send(key, command).await;
        let CommandOutcome::Ok {
            response: CommandResponse::ReadOnlyExtension(status),
        } = result
        else {
            panic!("extension command failed {key}")
        };
        status
    }
    async fn status(&mut self, name: &str) -> ExtensionStatus {
        self.seq += 1;
        self.change(&format!("status-{}", self.seq), name, Op::Status, None)
            .await
    }
    async fn wait(&mut self, name: &str, count: u32) {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let s = self.status(name).await;
                assert_eq!(s.enqueue_errors, 0);
                assert!(s.received <= count, "unexpected delivery");
                if s.received == count && s.pending == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    }
    async fn prompt(&mut self, root: &TempTestDir, tag: &str, text: &str) -> String {
        let ws = root.sub(tag);
        fs::create_dir_all(&ws).unwrap();
        let result = self
            .send(
                &format!("create-{tag}"),
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: ws.display().to_string(),
                    harness_id: "agy".into(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(res),
        } = result
        else {
            panic!("create session")
        };
        let outcome = self
            .send(
                &format!("prompt-{tag}"),
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: res.session_id.clone(),
                    text: text.into(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(outcome, CommandOutcome::Ok { .. }));
        res.session_id
    }
    async fn state(&mut self, id: &str, running: bool, pending: u32) {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                self.seq += 1;
                let result = self
                    .send(
                        &format!("list-{}", self.seq),
                        CommandPayload::SessionList(SessionListParams {
                            include_archived: false,
                        }),
                    )
                    .await;
                let CommandOutcome::Ok {
                    response: CommandResponse::SessionList(list),
                } = result
                else {
                    panic!("list")
                };
                if list.sessions.iter().any(|s| {
                    s.session_id == id && s.is_running == running && s.pending_approvals == pending
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_extension_commands_leave_policy_and_request_ids_untouched() {
    let root = TempTestDir::new("ext-unknown");
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.change("enable", "counter", Op::Enable, None).await;
    let known = Some(K::TurnCompleted);
    let before = owner.change("granted", "counter", Op::Grant, known).await;
    for (op, kind) in [
        (Op::Unknown, None),
        (Op::Grant, Some(K::Unknown)),
        (Op::Revoke, Some(K::Unknown)),
    ] {
        for id in ["fresh", "granted"] {
            let cmd = owner.op("counter", op, kind);
            assert!(matches!(
                owner.send(id, cmd).await,
                CommandOutcome::Err {
                    category: auriga_protocol::ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }
    }
    assert_eq!(owner.status("counter").await, before);
    assert!(
        owner
            .change("fresh", "counter", Op::Revoke, known)
            .await
            .grants
            .is_empty()
    );
    node.shutdown().await;
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    assert_eq!(
        owner.change("granted", "counter", Op::Grant, known).await,
        before
    );
    assert!(owner.status("counter").await.grants.is_empty());
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn roext_003_004_owner_negotiation_and_restart() {
    let root = TempTestDir::new("ext-rights");
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    assert!(!owner.status("counter").await.enabled);
    owner.change("on", "counter", Op::Enable, None).await;
    let k = Some(K::TurnCompleted);
    let granted = owner.change("grant", "counter", Op::Grant, k).await;
    assert_eq!(granted.grants, vec![K::TurnCompleted]);
    {
        let mut c = Owner::connect(&node, ClientKind::LocalWorkbench, false).await;
        let cmd = c.op("counter", Op::Grant, k);
        assert!(matches!(
            c.send("grant", cmd).await,
            CommandOutcome::Err { .. }
        ));
    }
    let wrong = owner.op("counter", Op::Grant, Some(K::TurnFailed));
    assert!(matches!(
        owner.send("grant", wrong).await,
        CommandOutcome::Err { .. }
    ));
    let status = owner.op("counter", Op::Status, None);
    assert!(matches!(
        owner.send("grant", status).await,
        CommandOutcome::Err { .. }
    ));
    owner.status("counter").await;
    let mutating = owner.op("counter", Op::Disable, None);
    assert!(matches!(
        owner.send("status-2", mutating).await,
        CommandOutcome::Err { .. }
    ));
    owner.change("revoke", "counter", Op::Revoke, k).await;
    node.shutdown().await;
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    assert_eq!(
        owner.change("grant", "counter", Op::Grant, k).await,
        granted
    );
    assert!(owner.status("counter").await.grants.is_empty());
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn roext_010_broadcast_to_subscribers_only() {
    let root = TempTestDir::new("ext-fanout");
    configure_mock(&root);
    let events = Arc::new(Events::default());
    observe_next_start(events.clone());
    let node = start(&root);
    let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    let a = "counter";
    let b = "completion-counter";
    let completed = Some(K::TurnCompleted);
    o.change("enable-b", b, Op::Enable, None).await;
    o.change("grant-b", b, Op::Grant, completed).await;
    let invalid = o.op(b, Op::Grant, Some(K::ApprovalPending));
    assert!(matches!(
        o.send("invalid", invalid).await,
        CommandOutcome::Err { .. }
    ));
    for (idx, tag) in ["default", "enabled", "both", "revoked"]
        .into_iter()
        .enumerate()
    {
        match idx {
            1 => assert!(
                o.change("enable-a", a, Op::Enable, None)
                    .await
                    .grants
                    .is_empty()
            ),
            2 => {
                o.change("grant-a", a, Op::Grant, completed).await;
            }
            3 => {
                o.change("revoke-a", a, Op::Revoke, completed).await;
            }
            _ => (),
        }
        let id = o.prompt(&root, tag, "synthetic-private-body").await;
        o.state(&id, false, 0).await;
        o.wait(b, u32::try_from(idx + 1).unwrap()).await;
        o.wait(a, u32::from(idx >= 2)).await;
    }
    let failed = Some(K::TurnFailed);
    o.change("failure", a, Op::Grant, failed).await;
    let id = o.prompt(&root, "fail", "[FAIL_RUN]").await;
    o.state(&id, false, 0).await;
    o.wait(a, 2).await;
    o.change("remove", a, Op::Revoke, failed).await;
    o.change("pending", a, Op::Grant, Some(K::ApprovalPending))
        .await;
    let id = o.prompt(&root, "pending-session", "[PERM_ASK]").await;
    o.state(&id, true, 1).await;
    o.wait(a, 3).await;
    o.change("again", a, Op::Grant, failed).await;
    assert!(matches!(
        o.send(
            "cancel",
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: id.clone()
            })
        )
        .await,
        CommandOutcome::Ok { .. }
    ));
    o.state(&id, false, 0).await;
    o.wait(a, 3).await;
    o.wait(b, 4).await;
    node.shutdown().await;
    let all = events.0.lock().unwrap();
    let by_id = |name: &str| {
        all.iter()
            .filter(|(id, _)| id == name)
            .map(|(_, e)| e)
            .collect::<Vec<_>>()
    };
    let first = by_id(a);
    let second = by_id(b);
    assert_eq!(
        first.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [Kind::TurnCompleted, Kind::TurnFailed, Kind::ApprovalPending]
    );
    assert_eq!(second.len(), 4);
    assert!(second.iter().all(|e| e.kind == Kind::TurnCompleted));
    assert_eq!(first[0].id, second[2].id);
}
#[derive(Default)]
struct Events(Mutex<Vec<(String, Event)>>);
impl Probe for Events {
    fn receive(&self, id: &str, event: &Event) -> Option<Reception> {
        let Event { id: key, kind: _ } = event;
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        self.0.lock().unwrap().push((id.into(), event.clone()));
        None
    }
}

fn grant(id: &str) -> auriga_control_store::extensions::Mutation {
    use auriga_control_store::{
        PersistentIdempotencyEntry,
        extensions::{Mutation, Policy},
    };
    Mutation {
        id: id.into(),
        policy: Policy {
            enabled: true,
            revision: 1,
            grants: vec![(1, 1)],
            ..Policy::default()
        },
        receipt: PersistentIdempotencyEntry {
            client_id: "local:owner".into(),
            request_id: id.into(),
            fingerprint: "test".into(),
            created_at_ms: 1,
            receipt: auriga_control_store::Receipt::ReadOnlyExtension {
                extension_id: id.into(),
                revision: Some(1),
                version: "1".into(),
                subscriptions: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                enabled: true,
                grants: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                pending: 0,
                failures: 0,
                received: 0,
                enqueue_errors: 0,
            },
        },
        max_per_client: 512,
        prune_before_ms: 0,
    }
}

struct Crash(std::path::PathBuf);
impl Probe for Crash {
    fn receive(&self, id: &str, event: &Event) -> Option<Reception> {
        assert_eq!(id, "counter");
        fs::write(self.0.join("received"), &event.id).unwrap();
        std::process::exit(17);
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn roext_009_011_013_restart_and_restore() {
    use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
    use auriga_node::test_support::backup::{create_offline_backup, restore_backup_with_terminal};
    const CHILD: &str = "AURIGA_ROEXT_TEST_CHILD_ROOT";
    if let Some(path) = std::env::var_os(CHILD) {
        let path = std::path::PathBuf::from(path);
        assert_eq!(
            fs::read(path.join("test.marker")).unwrap(),
            b"roext-isolated"
        );
        observe_next_start(Arc::new(Crash(path.clone())));
        let _node =
            Node::start(NodeConfig::new(path.join("data"), path.join("logs")).unwrap()).unwrap();
        tokio::time::sleep(Duration::from_secs(12)).await;
        panic!("worker did not receive");
    }
    let root = TempTestDir::new("ext-restart");
    start(&root).shutdown().await;
    let data = root.sub("data");
    let path = data.join("control.db");
    let open = || SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    let store = open();
    let a = "completion-counter";
    let b = "counter";
    for id in [a, b] {
        store.change_extension(grant(id)).unwrap();
    }
    let targets = vec![(a.to_owned(), 1), (b.to_owned(), 1)];
    let key = "a".repeat(64);
    store
        .publish_extension(key.clone(), 1, targets.clone())
        .unwrap();
    let item = store.next_extension(a.into(), 0).unwrap().unwrap();
    store.finish_extension(a.into(), item, true, 0).unwrap();
    store.shutdown().unwrap();
    let backup = root.sub("backup.aurigabk");
    create_offline_backup(&data, &backup).unwrap();
    fs::write(root.sub("test.marker"), b"roext-isolated").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "roext_009_011_013_restart_and_restore"])
        .env(CHILD, &root.path)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(17));
    let received = fs::read_to_string(root.sub("received")).unwrap();
    assert_eq!(received, key);
    let store = open();
    store.publish_extension(key.clone(), 1, targets).unwrap();
    assert!(store.next_extension(a.into(), i64::MAX).unwrap().is_none());
    assert_eq!(
        store
            .next_extension(b.into(), i64::MAX)
            .unwrap()
            .unwrap()
            .event,
        key
    );
    store.shutdown().unwrap();
    let events = Arc::new(Events::default());
    for count in [1, 0] {
        observe_next_start(events.clone());
        let node = start(&root);
        let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
        o.wait(b, count).await;
        o.wait(a, 0).await;
        node.shutdown().await;
    }
    assert_eq!(
        *events.0.lock().unwrap(),
        [(
            b.to_owned(),
            Event {
                id: received,
                kind: Kind::TurnCompleted
            }
        )]
    );
    restore_backup_with_terminal(
        &data,
        &backup,
        true,
        &mut std::io::Cursor::new(b"RESTORE\n"),
        &mut Vec::new(),
    )
    .unwrap();
    let store = open();
    for id in [a, b] {
        assert_eq!(
            store.extension_policy(id.into()).unwrap(),
            auriga_control_store::extensions::Policy::default()
        );
        assert!(store.next_extension(id.into(), i64::MAX).unwrap().is_none());
    }
    store.shutdown().unwrap();
    let node = start(&root);
    let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    assert!(!o.status(b).await.enabled);
    node.shutdown().await;
}

fn configure_mock(root: &TempTestDir) {
    let data = root.sub("data");
    fs::create_dir_all(&data).unwrap();
    let config = serde_json::json!({
    "version":1,
    "entries":{"agy":{"enabled":true,"customProgram":find_mock_acp_exe(),"source":"declarative_acp"}}
    });
    fs::write(
        data.join("harness-config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn roext_012_sqlite_failure_does_not_fail_session() {
    let root = TempTestDir::new("ext-fault");
    configure_mock(&root);
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.change("enable", "counter", Op::Enable, None).await;
    owner
        .change("grant", "counter", Op::Grant, Some(K::TurnCompleted))
        .await;
    node.shutdown().await;
    let db = root.sub("data").join("control.db");
    rusqlite::Connection::open(&db).unwrap().execute_batch(
"CREATE TRIGGER test_fault AFTER INSERT ON extension_delivery BEGIN SELECT RAISE(ABORT,'redact-me'); END;"
).unwrap();
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.prompt(&root, "fault", "normal").await;
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let status = owner.status("counter").await;
            if status.enqueue_errors > 0 {
                assert_eq!(
                    (status.pending, status.received, status.enqueue_errors),
                    (0, 0, 1)
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    node.shutdown().await;
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("DROP TRIGGER test_fault;")
        .unwrap();
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.prompt(&root, "healthy", "normal").await;
    owner.wait("counter", 1).await;
    node.shutdown().await;
}

#[test]
fn roext_011_upgrade_v6_keeps_control_state() {
    use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
    let root = TempTestDir::new("ext-v6");
    let path = root.sub("control.db");
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    store.shutdown().unwrap();
    rusqlite::Connection::open(&path).unwrap().execute_batch(
"DROP TABLE transcript_recovery; DROP TABLE session_provenance;
DROP TABLE extension_delivery; DROP TABLE extension_grants; DROP TABLE extension_policy; DROP TABLE extension_publication;
DROP TABLE command_idempotency;
CREATE TABLE command_idempotency(client_id TEXT, request_id TEXT, fingerprint TEXT, outcome_json TEXT, created_at_ms INTEGER, PRIMARY KEY(client_id,request_id));
INSERT INTO workspaces VALUES('ws','/fixture','fixture',1);
PRAGMA user_version=6;"
).unwrap();
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    assert_eq!(store.readiness().unwrap().schema_version, 9);
    assert!(!store.extension_policy("counter".into()).unwrap().enabled);
    assert_eq!(store.list_workspaces().unwrap().len(), 1);
    store.shutdown().unwrap();
    assert_eq!(fs::read_dir(root.sub("backups")).unwrap().count(), 1);
}

use auriga_control_plane::domain::extensions::{Broadcast, Publisher, Recipient};
use auriga_extension::runtime::Outbox;
use auriga_protocol::{TimelineEventStamp, TimelineGeneration};
use std::sync::{Weak, mpsc};
use tokio_util::sync::CancellationToken;
struct Freeze {
    bus: OnceLock<Weak<Broadcast>>,
    queue: OnceLock<Weak<dyn Outbox>>,
    reached: mpsc::Sender<()>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
}
impl Probe for Freeze {
    fn recipients(&self, entries: &mut Vec<Recipient>) {
        for id in ["a", "b", "c"] {
            entries.push(Recipient {
                id: id.into(),
                version: "1".into(),
                subscriptions: vec![K::TurnCompleted, K::TurnFailed],
                offline: CancellationToken::new(),
                received: Arc::default(),
            });
        }
    }
    fn ready(&self, bus: &Arc<Broadcast>, queue: &Arc<dyn Outbox>) {
        assert!(self.bus.set(Arc::downgrade(bus)).is_ok());
        assert!(self.queue.set(Arc::downgrade(queue)).is_ok());
    }
    fn before_enqueue(&self) {
        let rx = self.release.lock().unwrap().take();
        if let Some(rx) = rx {
            self.reached.send(()).unwrap();
            rx.recv_timeout(Duration::from_secs(15)).unwrap();
        }
    }
}
fn stamp(seq: u64) -> TimelineEventStamp {
    TimelineEventStamp::try_new_anchor(TimelineGeneration::new(1, 2), seq.try_into().unwrap())
        .unwrap()
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn roext_005_014_frozen_audience_and_late_receipts() {
    let root = TempTestDir::new("ext-freeze");
    let (reached, rx) = mpsc::channel();
    let (tx, release) = mpsc::channel();
    let probe = Arc::new(Freeze {
        bus: OnceLock::new(),
        queue: OnceLock::new(),
        reached,
        release: Mutex::new(Some(release)),
    });
    observe_next_start(probe.clone());
    let node = start(&root);
    let bus = probe.bus.get().unwrap().upgrade().unwrap();
    let queue = probe.queue.get().unwrap().upgrade().unwrap();
    let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    let kind = K::TurnCompleted;
    for id in ["a", "b", "c"] {
        o.change(&format!("on-{id}"), id, Op::Enable, None).await;
        o.change(&format!("allow-{id}"), id, Op::Grant, Some(kind))
            .await;
    }
    let publisher = Arc::new(Publisher::default());
    let send = |seq, k| publisher.publish(&bus, "session", stamp(seq), k);
    send(1, kind);
    let _b = bus.connect("b").unwrap();
    let _c = bus.connect("c").unwrap();
    send(1, kind);
    assert_eq!(o.status("b").await.pending, 0);
    let p = publisher.clone();
    let target = bus.clone();
    let first = std::thread::spawn(move || p.publish(&target, "session", stamp(2), kind));
    rx.recv_timeout(Duration::from_secs(12)).unwrap();
    let _a = bus.connect("a").unwrap();
    o.change("remove", "b", Op::Revoke, Some(kind)).await;
    o.change("renew", "b", Op::Grant, Some(kind)).await;
    send(2, kind);
    tx.send(()).unwrap();
    first.join().unwrap();
    send(2, kind);
    for id in ["a", "b"] {
        assert_eq!(o.status(id).await.pending, 0);
    }
    let old = queue.next("c").unwrap();
    assert!(queue.finish("c", &old, false));
    o.change("other", "c", Op::Grant, Some(K::TurnFailed)).await;
    send(3, K::TurnFailed);
    let before = o.status("c").await;
    assert_eq!((before.pending, before.failures), (2, 1));
    let revoke = o.change("cut", "c", Op::Revoke, Some(kind)).await;
    assert_eq!((revoke.pending, revoke.failures), (1, 0));
    assert_eq!(o.change("cut", "c", Op::Revoke, Some(kind)).await, revoke);
    assert!(old.cancelled.is_cancelled());
    o.change("new", "c", Op::Grant, Some(kind)).await;
    send(4, kind);
    assert!(
        bus.begin("c", kind, old.epoch, &old.cancelled, || panic!("revoked"))
            .is_none()
    );
    for accepted in [false, true] {
        assert!(queue.finish("c", &old, accepted));
    }
    let after = o.status("c").await;
    assert_eq!((after.pending, after.failures), (2, 0));
    for id in ["a", "b"] {
        assert_eq!(o.status(id).await.pending, 1);
    }
    let taken = queue.next("c").unwrap();
    let off = o.change("off", "c", Op::Disable, None).await;
    assert_eq!(off.pending, 0);
    assert!(taken.cancelled.is_cancelled());
    drop(queue);
    drop(bus);
    node.shutdown().await;
}

struct Hold {
    started: tokio::sync::Notify,
    cancelled: CancellationToken,
}
impl Probe for Hold {
    fn receive(&self, id: &str, _event: &Event) -> Option<Reception> {
        assert_eq!(id, "counter");
        let guard = self.cancelled.clone().drop_guard();
        self.started.notify_one();
        Some(Box::pin(async move {
            let _guard = guard;
            std::future::pending().await
        }))
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn roext_005_inflight_revoke_and_shutdown() {
    let root = TempTestDir::new("ext-hold");
    configure_mock(&root);
    for revoke in [true, false] {
        let probe = Arc::new(Hold {
            started: tokio::sync::Notify::new(),
            cancelled: CancellationToken::new(),
        });
        observe_next_start(probe.clone());
        let node = start(&root);
        let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
        let k = Some(K::TurnCompleted);
        if revoke {
            o.change("enable", "counter", Op::Enable, None).await;
        }
        o.change(&format!("grant-{revoke}"), "counter", Op::Grant, k)
            .await;
        let session = o.prompt(&root, &format!("held-{revoke}"), "normal").await;
        tokio::time::timeout(Duration::from_secs(12), probe.started.notified())
            .await
            .unwrap();
        o.state(&session, false, 0).await;
        assert_eq!(o.status("counter").await.pending, 1);
        if revoke {
            let result = o.change("cut", "counter", Op::Revoke, k).await;
            assert_eq!(result.pending, 0);
            tokio::time::timeout(Duration::from_secs(2), probe.cancelled.cancelled())
                .await
                .unwrap();
        }
        node.shutdown().await;
        assert!(probe.cancelled.is_cancelled());
    }
    let node = start(&root);
    let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    o.wait("counter", 1).await;
    node.shutdown().await;
}
