//! 真实嵌入节点、首帧协商与模拟 ACP 进程。
mod support;
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{
    ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse, ExtensionCommand,
    ExtensionKind as K, ExtensionOp as Op, ExtensionStatus, FEATURE_READ_ONLY_EXTENSIONS_V1,
    HelloFrame, ServerFrame, SessionCreateParams, SessionPromptParams,
};
use std::{fs, time::Duration};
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
    async fn prompt(&mut self, root: &TempTestDir, tag: &str, text: &str) {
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
                    session_id: res.session_id,
                    text: text.into(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(outcome, CommandOutcome::Ok { .. }));
    }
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
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    for name in ["counter", "completion-counter"] {
        assert!(
            owner
                .change(&format!("on-{name}"), name, Op::Enable, None)
                .await
                .grants
                .is_empty()
        );
        owner
            .change(
                &format!("grant-{name}"),
                name,
                Op::Grant,
                Some(K::TurnCompleted),
            )
            .await;
    }
    owner
        .change("failure", "counter", Op::Grant, Some(K::TurnFailed))
        .await;
    owner
        .change("pending", "counter", Op::Grant, Some(K::ApprovalPending))
        .await;
    owner.prompt(&root, "one", "normal").await;
    owner.wait("counter", 1).await;
    owner.wait("completion-counter", 1).await;
    owner
        .change("off", "completion-counter", Op::Disable, None)
        .await;
    owner.prompt(&root, "two", "[FAIL_RUN]").await;
    owner.wait("counter", 2).await;
    owner.prompt(&root, "three", "[PERM_ASK]").await;
    owner.wait("counter", 3).await;
    assert_eq!(owner.status("completion-counter").await.received, 1);
    node.shutdown().await;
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
            outcome_json: "{}".into(),
        },
        max_per_client: 512,
        prune_before_ms: 0,
    }
}
#[test]
fn roext_009_crash_after_receive() {
    use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
    let Some(root) = std::env::var_os("AURIGA_ROEXT_TEST_CHILD_ROOT") else {
        return;
    };
    let path = std::path::PathBuf::from(root);
    assert_eq!(
        fs::read(path.join("test.marker")).unwrap(),
        b"roext-isolated"
    );
    let store =
        SqliteControlStore::open(path.join("test.db"), ControlStoreConfig::default()).unwrap();
    let item = store.next_extension("b".into(), 0).unwrap().unwrap();
    fs::write(path.join("received"), item.event).unwrap();
    // 专用测试子进程跳过所有栈析构，模拟扩展已接收、确认尚未写入。
    std::process::exit(17);
}

#[test]
fn roext_009_011_013_restart_and_restore() {
    use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
    let root = TempTestDir::new("ext-restart");
    let path = root.sub("test.db");
    let open = || SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    let store = open();
    for id in ["a", "b"] {
        store.change_extension(grant(id)).unwrap();
    }
    let targets = vec![("a".to_owned(), 1), ("b".to_owned(), 1)];
    store
        .publish_extension("event".into(), 1, targets.clone())
        .unwrap();
    let item = store.next_extension("a".into(), 0).unwrap().unwrap();
    store.finish_extension("a".into(), item, true, 0).unwrap();
    store.shutdown().unwrap();
    fs::write(root.sub("test.marker"), b"roext-isolated").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "roext_009_crash_after_receive"])
        .env("AURIGA_ROEXT_TEST_CHILD_ROOT", &root.path)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(17));
    let store = open();
    store.publish_extension("event".into(), 1, targets).unwrap();
    assert!(
        store
            .next_extension("a".into(), i64::MAX)
            .unwrap()
            .is_none()
    );
    let b = store.next_extension("b".into(), 0).unwrap().unwrap();
    assert_eq!(b.event, fs::read_to_string(root.sub("received")).unwrap());
    store.finish_extension("b".into(), b, false, 0).unwrap();
    assert!(store.next_extension("b".into(), 999).unwrap().is_none());
    assert!(store.next_extension("b".into(), 1000).unwrap().is_some());
    store.clear_extensions_for_restore().unwrap();
    assert_eq!(
        store.extension_policy("b".into()).unwrap(),
        auriga_control_store::extensions::Policy::default()
    );
    assert!(
        store
            .next_extension("b".into(), i64::MAX)
            .unwrap()
            .is_none()
    );
    store.shutdown().unwrap();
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
"DROP TABLE extension_delivery; DROP TABLE extension_grants; DROP TABLE extension_policy; DROP TABLE extension_publication;
INSERT INTO workspaces VALUES('ws','/fixture','fixture',1);
PRAGMA user_version=6;"
).unwrap();
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    assert_eq!(store.readiness().unwrap().schema_version, 7);
    assert!(!store.extension_policy("counter".into()).unwrap().enabled);
    assert_eq!(store.list_workspaces().unwrap().len(), 1);
    store.shutdown().unwrap();
    assert_eq!(fs::read_dir(root.sub("backups")).unwrap().count(), 1);
}
