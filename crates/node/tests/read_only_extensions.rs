//! 真实嵌入节点、首帧协商与模拟 ACP 进程。
#[path = "read_only_extensions/dual.rs"]
mod dual;
#[path = "read_only_extensions/owner.rs"]
mod extension_owner;
#[path = "read_only_extensions/registration.rs"]
mod registration;
use extension_owner::{Owner, owner};
use registration::record_once;
mod support;
use auriga_extension::api::{Event, Kind, Reception};
use auriga_node::test_support::extension_probe::{Probe, observe_next_start};
use auriga_node::{Node, NodeConfig};
use auriga_protocol::{
    ClientKind, CommandOutcome, CommandPayload, CommandResponse, ExtensionKind as K,
    ExtensionOp as Op, SessionCreateParams, SessionPromptParams,
};
use auriga_protocol::{SessionCancelParams, SessionListParams};
use std::{
    fs,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use support::{TempTestDir, find_mock_acp_exe};

fn start(root: &TempTestDir) -> Node {
    Node::start(NodeConfig::new(root.sub("data"), root.sub("logs")).unwrap()).unwrap()
}
impl Owner {
    async fn connect(node: &Node, kind: ClientKind, feature: bool) -> Self {
        Self::handshake(
            node.node_id(),
            node.open_in_process_channel(),
            kind,
            feature,
        )
        .await
    }

    async fn prompt(&mut self, root: &TempTestDir, tag: &str, text: &str) -> String {
        self.prompt_via(root, tag, text, "agy").await
    }

    async fn prompt_via(
        &mut self,
        root: &TempTestDir,
        tag: &str,
        text: &str,
        driver: &str,
    ) -> String {
        let sid = self.create_via(root, tag, driver).await;
        self.submit(&sid, tag, text).await;
        sid
    }

    async fn try_create(&mut self, root: &TempTestDir, tag: &str, driver: &str) -> CommandOutcome {
        let ws = root.sub(tag);
        fs::create_dir_all(&ws).unwrap();
        self.send(
            &format!("create-{tag}"),
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.display().to_string(),
                harness_id: driver.into(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        )
        .await
    }
    async fn create_via(&mut self, root: &TempTestDir, tag: &str, driver: &str) -> String {
        let result = self.try_create(root, tag, driver).await;
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(res),
        } = result
        else {
            panic!("create session")
        };
        res.session_id
    }

    async fn submit(&mut self, id: &str, tag: &str, text: &str) {
        let outcome = self
            .send(
                &format!("prompt-{tag}"),
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: id.into(),
                    text: text.into(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(outcome, CommandOutcome::Ok { .. }));
    }
    async fn state(&mut self, id: &str, running: bool, pending: u32) {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let result = self
                    .send(
                        &extension_owner::query_id("list"),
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
        CommandOutcome::Err {
            category: auriga_protocol::ContractErrorCategory::InvalidRequest,
            ..
        }
    ));
    // 双向占键用例显式指定相同请求号，不依赖轮询次数。
    assert_eq!(
        owner.change("status-2", "counter", Op::Status, None).await,
        granted
    );
    let mutating = owner.op("counter", Op::Disable, None);
    assert!(matches!(
        owner.send("status-2", mutating).await,
        CommandOutcome::Err {
            category: auriga_protocol::ContractErrorCategory::InvalidRequest,
            ..
        }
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
struct Events(Mutex<Vec<(String, Event)>>, Option<std::path::PathBuf>);
impl Probe for Events {
    fn receive(&self, id: &str, event: &Event) -> Option<Reception> {
        let Event { id: key, kind: _ } = event;
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
        if let Some(dir) = &self.1 {
            assert!(
                !record_once(dir, event),
                "repeated effect after abnormal exit"
            );
        }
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
        assert!(record_once(&self.0.join("effects"), event));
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
    fs::create_dir(root.sub("effects")).unwrap();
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
    let events = Arc::new(Events(Mutex::default(), Some(root.sub("effects"))));
    for count in [1, 0] {
        observe_next_start(events.clone());
        let node = start(&root);
        let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
        o.wait(b, count).await;
        o.wait(a, 0).await;
        node.shutdown().await;
    }
    assert_eq!(fs::read_dir(root.sub("effects")).unwrap().count(), 1);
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
#[allow(clippy::too_many_lines)]
async fn roext_012_sqlite_failure_does_not_fail_session() {
    struct HoldAndRecord {
        started: tokio::sync::Notify,
        first_event_id: Mutex<Option<String>>,
    }
    impl Probe for HoldAndRecord {
        fn receive(&self, id: &str, event: &Event) -> Option<Reception> {
            assert_eq!(id, "counter");
            let mut slot = self.first_event_id.lock().unwrap();
            if slot.is_none() {
                *slot = Some(event.id.clone());
            }
            self.started.notify_one();
            Some(Box::pin(std::future::pending()))
        }
    }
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
    // ROEXT-012：核验对外状态与日志目录中均零出现触发器合成敏感标记 'redact-me'。
    let fault_status_dbg = format!("{:?}", owner.status("counter").await);
    assert!(!fault_status_dbg.contains("redact-me"));
    node.shutdown().await;
    support::assert_dir_zero_secret_occurrences(&root.sub("logs"), &["redact-me"]);
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        for table in ["extension_publication", "extension_delivery"] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        c.execute_batch("DROP TRIGGER test_fault;").unwrap();
    }

    // ROEXT-012：移除故障后的下一回合，先令新事件首次接收挂起（记下 event.id 且确认未确认），
    // 再正常重启，验证重启保留授权并以完全相同的 event.id 重投确认。
    let hold_probe = Arc::new(HoldAndRecord {
        started: tokio::sync::Notify::new(),
        first_event_id: Mutex::new(None),
    });
    observe_next_start(hold_probe.clone());
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.prompt(&root, "healthy", "normal").await;
    tokio::time::timeout(Duration::from_secs(12), hold_probe.started.notified())
        .await
        .unwrap();
    let first_event_id = hold_probe
        .first_event_id
        .lock()
        .unwrap()
        .clone()
        .expect("recorded first event id");
    let before_restart = owner.status("counter").await;
    // Counter::receive 进入时递增本次运行 received，但因未返回 Accepted，数据库 pending 仍保持 1。
    assert_eq!(before_restart.received, 1);
    assert_eq!(before_restart.pending, 1);
    node.shutdown().await;

    let redelivered = Arc::new(Events::default());
    observe_next_start(redelivered.clone());
    let node = start(&root);
    let mut owner = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;
    owner.wait("counter", 1).await;
    node.shutdown().await;
    let delivered_ids: Vec<String> = redelivered
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(id, _)| id == "counter")
        .map(|(_, ev)| ev.id.clone())
        .collect();
    assert_eq!(
        delivered_ids,
        vec![first_event_id],
        "ROEXT-012 重启后必须以完全相同的 event.id 重投并确认"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn roext_011_upgrade_v6_keeps_control_state() {
    use auriga_control_store::{
        ControlStoreConfig, ControlStoreInitError, PersistentIdempotencyEntry, SqliteControlStore,
        extensions::{Mutation, Policy},
    };
    use auriga_transcript_store::{TranscriptStore, TranscriptStoreConfig};
    use sha2::{Digest, Sha256};

    let root = TempTestDir::new("ext-v6");
    let path = root.sub("control.db");
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    store.shutdown().unwrap();
    // 1) 在 v6 源库预置既有 workspaces、paired_devices 与 approval_audit 记录。
    rusqlite::Connection::open(&path).unwrap().execute_batch(
"DROP TABLE transcript_recovery; DROP TABLE session_provenance;
DROP TABLE extension_delivery; DROP TABLE extension_grants; DROP TABLE extension_policy; DROP TABLE extension_publication;
DROP TABLE command_idempotency;
CREATE TABLE command_idempotency(client_id TEXT, request_id TEXT, fingerprint TEXT, outcome_json TEXT, created_at_ms INTEGER, PRIMARY KEY(client_id,request_id));
INSERT INTO workspaces VALUES('ws','/fixture','fixture',1);
INSERT INTO paired_devices VALUES('dev-v6-keep','client','pk-b64',1,0,NULL,'sig-v6',100);
INSERT INTO approval_audit(session_id,approval_id,decision,selected_option_id,source_channel,source_actor,decided_at_ms,subagent_session_id)
  VALUES('s-v6','appr-v6','selected','allow','in_process','local:owner',200,NULL);
PRAGMA user_version=6;"
).unwrap();
    let store = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    assert_eq!(store.readiness().unwrap().schema_version, 9);
    assert!(!store.extension_policy("counter".into()).unwrap().enabled);
    assert!(
        store
            .extension_policy("counter".into())
            .unwrap()
            .grants
            .is_empty()
    );
    assert_eq!(store.list_workspaces().unwrap().len(), 1);
    assert_eq!(store.list_paired_device_records().unwrap().len(), 1);
    assert_eq!(store.list_approval_audits("s-v6").unwrap().len(), 1);

    // 2) 校验迁移前备份可独立只读打开且保留 v6 原记录（忽略 SQLite 只读打开 WAL 库时可能生成的 -wal/-shm 旁文件）。
    let list_backup_dbs = || -> Vec<std::ffi::OsString> {
        let mut names: Vec<std::ffi::OsString> = fs::read_dir(root.sub("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|n| {
                let s = n.to_string_lossy();
                !s.ends_with("-wal") && !s.ends_with("-shm")
            })
            .collect();
        names.sort();
        names
    };
    let backup_names_before = list_backup_dbs();
    assert_eq!(backup_names_before.len(), 1);
    {
        let ro_bak = rusqlite::Connection::open_with_flags(
            root.sub("backups").join(&backup_names_before[0]),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let v: u32 = ro_bak
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 6);
        let dev_cnt: i64 = ro_bak
            .query_row(
                "SELECT COUNT(*) FROM paired_devices WHERE device_id='dev-v6-keep';",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dev_cnt, 1);
    }

    // 3) 写入扩展授权、已确认与未确认投递记录后重复打开：不重复迁移（备份数不变）且账本保留不清空。
    store
        .change_extension(Mutation {
            id: "counter".into(),
            policy: Policy {
                enabled: true,
                revision: 1,
                grants: vec![(1, 1)],
                pending: 0,
                failures: 0,
            },
            receipt: PersistentIdempotencyEntry {
                client_id: "local:owner".into(),
                request_id: "roext011-req-1".into(),
                fingerprint: "fp-roext011".into(),
                receipt: auriga_control_store::Receipt::ReadOnlyExtension {
                    extension_id: "counter".into(),
                    version: "1.0.0".into(),
                    subscriptions: vec![K::TurnCompleted],
                    enabled: true,
                    grants: vec![K::TurnCompleted],
                    pending: 0,
                    received: 0,
                    failures: 0,
                    enqueue_errors: 0,
                    revision: Some(1),
                },
                created_at_ms: 1000,
            },
            max_per_client: 512,
            prune_before_ms: 0,
        })
        .unwrap();
    store
        .publish_extension("ev-ack".into(), 1, vec![("counter".into(), 1)])
        .unwrap();
    let ack_item = store
        .next_extension("counter".into(), 1001)
        .unwrap()
        .expect("ev-ack due");
    store
        .finish_extension("counter".into(), ack_item, true, 1002)
        .unwrap();
    store
        .publish_extension("ev-pending".into(), 1, vec![("counter".into(), 1)])
        .unwrap();
    store.shutdown().unwrap();

    let reopened = SqliteControlStore::open(&path, ControlStoreConfig::default()).unwrap();
    assert_eq!(
        list_backup_dbs(),
        backup_names_before,
        "重复打开已迁移的 v9 库不得触发二次迁移或新增备份文件"
    );
    let pol = reopened.extension_policy("counter".into()).unwrap();
    assert!(pol.enabled && pol.grants.contains(&(1, 1)) && pol.pending == 1);
    let pending_item = reopened
        .next_extension("counter".into(), 2000)
        .unwrap()
        .expect("pending ev-pending preserved across reopen");
    assert_eq!(pending_item.event, "ev-pending");
    reopened.shutdown().unwrap();

    // 4) 同目录展示库 transcript.db 中零 extension_* 表（双库物理隔离）。
    let ts_path = root.sub("transcript.db");
    let ts = TranscriptStore::open(
        &ts_path,
        root.sub("blobs"),
        TranscriptStoreConfig::default(),
    )
    .unwrap();
    ts.shutdown().unwrap();
    let ro_ts =
        rusqlite::Connection::open_with_flags(&ts_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let ext_tables: i64 = ro_ts
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'extension_%';",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        ext_tables, 0,
        "展示库 transcript.db 绝不可存在任何 extension_* 表"
    );
    drop(ro_ts);

    // 5) 紧邻高版本 PRAGMA user_version = 10 零字节改写拒启。
    let high_path = root.sub("control-v10.db");
    fs::copy(&path, &high_path).unwrap();
    {
        let c = rusqlite::Connection::open(&high_path).unwrap();
        c.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA user_version = 10;")
            .unwrap();
    }
    let sha_before = format!("{:x}", Sha256::digest(fs::read(&high_path).unwrap()));
    let high_err = SqliteControlStore::open(&high_path, ControlStoreConfig::default());
    assert!(matches!(
        high_err,
        Err(ControlStoreInitError::IncompatibleNewerSchema {
            found: 10,
            supported: 9
        })
    ));
    let sha_after = format!("{:x}", Sha256::digest(fs::read(&high_path).unwrap()));
    assert_eq!(sha_before, sha_after, "紧邻高版本 v10 拒启必须零字节改写");
}

use auriga_extension::runtime::Outbox;
use auriga_node::test_support::extensions::{Broadcast, Publisher, Recipient};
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)]
async fn roext_006_three_party_isolation_replay_and_minimal_disclosure() {
    use auriga_extension::api::{API_VERSION, Declaration, Subscriber};
    use auriga_extension::runtime::Registry;
    use auriga_protocol::SessionHistoryPageParams;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU32, Ordering};

    // ROEXT-006：同次受控场景三方隔离：
    // A (ext-a) 仅授权 TurnCompleted + TurnFailed；
    // B (ext-b) 仅授权 ApprovalPending；
    // C (ext-c) 已启用但不授权（零入队、账本零行）。
    struct TriSub {
        decl: Declaration,
        hits: Arc<AtomicU32>,
        log: Arc<Mutex<Vec<(String, Event)>>>,
    }
    impl Subscriber for TriSub {
        fn declaration(&self) -> Declaration {
            self.decl.clone()
        }
        fn receive(&self, event: Event) -> Reception {
            self.hits.fetch_add(1, Ordering::AcqRel);
            self.log.lock().unwrap().push((self.decl.id.clone(), event));
            Box::pin(async { auriga_extension::api::Receipt::Accepted })
        }
    }
    struct TriProbe {
        log: Arc<Mutex<Vec<(String, Event)>>>,
    }
    impl Probe for TriProbe {
        fn register_subscribers(
            &self,
            registry: &mut Registry,
        ) -> BTreeMap<String, Arc<AtomicU32>> {
            let mut map = BTreeMap::new();
            for id in ["ext-a", "ext-b", "ext-c"] {
                let hits = Arc::new(AtomicU32::new(0));
                let sub = Arc::new(TriSub {
                    decl: Declaration {
                        id: id.into(),
                        version: "1.0.0".into(),
                        api_version: API_VERSION,
                        subscriptions: vec![
                            Kind::TurnCompleted,
                            Kind::TurnFailed,
                            Kind::ApprovalPending,
                        ],
                    },
                    hits: hits.clone(),
                    log: self.log.clone(),
                });
                registry.register(sub).expect("register tri subscriber");
                map.insert(id.into(), hits);
            }
            map
        }
    }

    let root = TempTestDir::new("roext-006-tri");
    configure_mock(&root);
    let log = Arc::new(Mutex::new(Vec::new()));
    observe_next_start(Arc::new(TriProbe { log: log.clone() }));
    let node = start(&root);
    let mut o = Owner::connect(&node, ClientKind::LocalWorkbench, true).await;

    o.change("en-a", "ext-a", Op::Enable, None).await;
    o.change("ga-c", "ext-a", Op::Grant, Some(K::TurnCompleted))
        .await;
    o.change("ga-f", "ext-a", Op::Grant, Some(K::TurnFailed))
        .await;
    o.change("en-b", "ext-b", Op::Enable, None).await;
    o.change("gb-p", "ext-b", Op::Grant, Some(K::ApprovalPending))
        .await;
    o.change("en-c", "ext-c", Op::Enable, None).await;

    let sentinels = [
        "ROEXT06_BODY_SECRET",
        "ROEXT06_TOOL_SECRET",
        "ROEXT06_PATH_SECRET",
        "ROEXT06_CMD_SECRET",
        "ROEXT06_CRED_SECRET",
        "ROEXT06_EXT_SECRET",
        "ROEXT06_ERR_SECRET",
    ];
    let sid_ok = o
        .prompt(
            &root,
            "ok-roext06",
            &format!("{} {} {}", sentinels[0], sentinels[1], sentinels[4]),
        )
        .await;
    o.state(&sid_ok, false, 0).await;
    o.wait("ext-a", 1).await;

    let sid_fail = o
        .prompt(
            &root,
            "fail-roext06",
            &format!("[FAIL_RUN] {} {}", sentinels[3], sentinels[6]),
        )
        .await;
    o.state(&sid_fail, false, 0).await;
    o.wait("ext-a", 2).await;

    let sid_pend = o
        .prompt(
            &root,
            "pend-roext06",
            &format!("[PERM_ASK] {} {}", sentinels[2], sentinels[5]),
        )
        .await;
    o.state(&sid_pend, true, 1).await;
    o.wait("ext-b", 1).await;

    // 历史回放（SessionHistoryPage）不得产生任何额外扩展通知，且待决审批保持待决直至取消/裁决。
    let hist_out = o
        .send(
            "hist-replay",
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                session_id: sid_ok.clone(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
            }),
        )
        .await;
    assert!(matches!(hist_out, CommandOutcome::Ok { .. }));
    // 取消待决会话不得产生额外失败或独立通知。
    let cancel_out = o
        .send(
            "cancel-pend",
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: sid_pend.clone(),
            }),
        )
        .await;
    assert!(matches!(cancel_out, CommandOutcome::Ok { .. }));
    o.state(&sid_pend, false, 0).await;

    // 核对三方投递计数与隔离。
    assert_eq!(o.status("ext-a").await.received, 2);
    assert_eq!(o.status("ext-b").await.received, 1);
    let st_c = o.status("ext-c").await;
    assert_eq!((st_c.received, st_c.pending), (0, 0));

    let st_dbg = format!(
        "{:?} {:?} {:?}",
        o.status("ext-a").await,
        o.status("ext-b").await,
        st_c
    );
    node.shutdown().await;

    let entries = log.lock().unwrap();
    let a_kinds: Vec<Kind> = entries
        .iter()
        .filter(|(id, _)| id == "ext-a")
        .map(|(_, e)| e.kind)
        .collect();
    let b_kinds: Vec<Kind> = entries
        .iter()
        .filter(|(id, _)| id == "ext-b")
        .map(|(_, e)| e.kind)
        .collect();
    let c_cnt = entries.iter().filter(|(id, _)| id == "ext-c").count();
    assert_eq!(a_kinds, vec![Kind::TurnCompleted, Kind::TurnFailed]);
    assert_eq!(b_kinds, vec![Kind::ApprovalPending]);
    assert_eq!(c_cnt, 0);

    // 接收对象、状态文本、扩展数据库与日志均零泄漏全部合成敏感哨兵。
    let events_dbg = format!("{entries:?}");
    for s in sentinels {
        assert!(!events_dbg.contains(s), "扩展事件对象不得泄漏哨兵 {s}");
        assert!(!st_dbg.contains(s), "扩展状态输出不得泄漏哨兵 {s}");
    }
    let db = rusqlite::Connection::open_with_flags(
        root.sub("data").join("control.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let c_rows: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM extension_delivery WHERE id = 'ext-c';",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(c_rows, 0, "未授权扩展 C 在账本必须零行");
    drop(db);
    support::assert_dir_zero_secret_occurrences(&root.sub("logs"), &sentinels);
}
