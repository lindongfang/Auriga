//! DREG-011 隔离身份、两种 v8 布局、跨重启命令与扩展事件。
use super::*;
use auriga_node::test_support::{
    backup::{self, BackupManifest, RestoreIdentityMode},
    extension_probe::{Probe, observe_next_start},
    extensions::{Broadcast, Publisher},
    keyvault_adapter::build_keyvault_policy,
};
use auriga_platform::keyvault::{KeyVaultPolicy, load_node_key_if_exists};
use auriga_protocol::{
    ContractErrorCategory as Error, ExtensionKind as K, ExtensionOp as Op, SessionRenameParams,
    TimelineEventStamp, TimelineGeneration,
};
use extension_owner::owner;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    io::Cursor,
    sync::{Mutex, OnceLock, Weak},
};
mod layouts;
mod rejected;
mod restore;

const NAME: &str = "history";
const COUNTER: &str = "counter";
const GRANT: Option<K> = Some(K::TurnCompleted);
const CLIENT: &str = "archive-test";
const RELAY: &str = "archive-relay";
const WAIT: Duration = Duration::from_secs(10);
const WINDOW: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Layout {
    V7,
    Main8,
    Typed8,
    V9,
}
impl Layout {
    fn version(self) -> u32 {
        match self {
            Self::V7 => 7,
            Self::Main8 | Self::Typed8 => 8,
            Self::V9 => 9,
        }
    }
    fn typed(self) -> bool {
        matches!(self, Self::Typed8 | Self::V9)
    }
    fn recovery(self) -> bool {
        matches!(self, Self::Main8 | Self::V9)
    }
}

struct Source {
    root: TempTestDir,
    layout: Layout,
    node: String,
    fingerprint: String,
    session: String,
    commands: Vec<(&'static str, CommandOutcome)>,
    rows: BTreeMap<String, (String, String, i64)>,
}
fn policy(data: &Path) -> KeyVaultPolicy {
    build_keyvault_policy(data, false, true, Some(NAME.into()))
}
fn fingerprint(data: &Path) -> Option<String> {
    load_node_key_if_exists(&policy(data))
        .unwrap()
        .map(|k| k.metadata().fingerprint_sha256.clone())
}
fn start(root: &TempTestDir) -> HeadlessHost {
    let mut config = new_host_config(build_test_paths(root), NAME);
    config.bind_local_ipc = false;
    HeadlessHost::start(config).unwrap()
}
fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}
fn read(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}
fn rename(session: &str, valid: bool) -> CommandPayload {
    CommandPayload::SessionRename(SessionRenameParams {
        session_id: session.into(),
        title: Some(if valid { "original" } else { "invalid\nline" }.into()),
    })
}

#[derive(Default)]
struct Events {
    bus: OnceLock<Weak<Broadcast>>,
    received: Mutex<Vec<String>>,
}
impl Probe for Events {
    fn ready(&self, bus: &Arc<Broadcast>, _: &Arc<dyn auriga_extension::runtime::Outbox>) {
        assert!(self.bus.set(Arc::downgrade(bus)).is_ok());
    }
    fn receive(
        &self,
        id: &str,
        event: &auriga_extension::api::Event,
    ) -> Option<auriga_extension::api::Reception> {
        if id == COUNTER {
            self.received.lock().unwrap().push(event.id.clone());
        }
        None
    }
}
impl Events {
    fn publish(&self, session: &str) {
        let stamp = TimelineEventStamp::try_new_anchor(
            TimelineGeneration::new(7, 2),
            std::num::NonZeroU64::new(9).unwrap(),
        )
        .unwrap();
        let bus = self.bus.get().unwrap().upgrade().unwrap();
        assert!(bus.subscribed(COUNTER));
        Publisher::default().publish(&bus, session, stamp, K::TurnCompleted);
    }
}

async fn push(
    manager: &mut InProcessProtocolClient,
    host: &HeadlessHost,
    first: bool,
    tag: &str,
) -> CommandOutcome {
    let (key, public, _) = generate_p256_device_material(73);
    let (addr, spki) = enable_gateway_via_owner(manager).await;
    assert!(addr.ip().is_loopback());
    if first {
        let (_, relay, _) = generate_p256_device_material(74);
        approve_device_via_owner(manager, CLIENT, RemotePeerRole::Client, &public).await;
        approve_device_via_owner(manager, RELAY, RemotePeerRole::Notifier, &relay).await;
    }
    let (mut peer, _, _) = connect_authenticated_ws(
        &WsEndpoint {
            addr,
            spki: &spki,
            node_id: host.node_id(),
        },
        WsPeerCreds {
            signing_key: &key,
            device_id: CLIENT,
            kind: ClientKind::RemoteSessionClient,
            features: vec![],
            expected_scope: AccessScope::RemoteClient,
            jti: &format!("jti-history-test-{tag}"),
        },
    )
    .await;
    let (_, pk) = DhP256HkdfSha256::derive_keypair(&[0x57; 32]);
    let command = CommandPayload::PushTargetRegister(PushTargetRegisterParams {
        notifier_device_id: RELAY.into(),
        hpke_public_key_b64: STANDARD.encode(pk.to_bytes()),
    });
    ws_send_frame(
        &mut peer,
        &ClientFrame::Command {
            request_id: "binding".into(),
            command,
        },
    )
    .await;
    let Some(ServerFrame::CommandResult {
        request_id,
        outcome,
    }) = ws_recv_server_frame(&mut peer, WAIT).await
    else {
        panic!("push command")
    };
    assert_eq!(request_id, "binding");
    peer.close(None).await.unwrap();
    outcome
}

fn check_identity(host: &HeadlessHost, keep: bool) {
    let devices = host.trust_gate().list_device_summaries().unwrap();
    assert_eq!(devices.len(), if keep { 2 } else { 0 });
    if keep {
        assert!(
            devices
                .iter()
                .any(|d| d.device_id == CLIENT && d.push_target_configured == Some(true))
        );
        assert!(
            devices
                .iter()
                .any(|d| d.device_id == RELAY && d.bound_push_target_count == Some(1))
        );
    }
    assert_eq!(
        host.control_store()
            .list_push_target_records()
            .unwrap()
            .len(),
        usize::from(keep)
    );
}

async fn initial(
    host: &HeadlessHost,
    root: &TempTestDir,
) -> (String, Vec<(&'static str, CommandOutcome)>) {
    let mut manager = InProcessProtocolClient::connect_local_owner(host).await;
    let binding = push(&mut manager, host, true, "initial").await;
    assert!(matches!(
        &binding,
        CommandOutcome::Ok {
            response: CommandResponse::PushTargetRegister(_)
        }
    ));
    check_identity(host, true);
    let ws = root.sub("workspace");
    fs::create_dir(&ws).unwrap();
    let CommandResponse::SessionCreate(created) = manager
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.display().to_string(),
            harness_id: "mock".into(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }))
        .await
        .unwrap()
    else {
        panic!("create")
    };
    let sid = created.session_id;
    let mut o = owner(host, true).await;
    let mut outcomes = Vec::new();
    for (key, command, valid) in [
        ("rename", rename(&sid, true), true),
        ("failure", rename(&sid, false), false),
        ("enable", o.op(COUNTER, Op::Enable, None), true),
        ("grant", o.op(COUNTER, Op::Grant, GRANT), true),
        ("invalid", o.op(COUNTER, Op::Grant, None), false),
    ] {
        let out = o.send(key, command).await;
        if valid {
            assert!(matches!(&out, CommandOutcome::Ok { .. }), "operation {key}");
        } else {
            assert!(
                matches!(
                    &out,
                    CommandOutcome::Err {
                        category: Error::InvalidRequest,
                        ..
                    }
                ),
                "rejection {key}"
            );
        }
        outcomes.push((key, out));
    }
    manager
        .send_command(CommandPayload::SessionRename(SessionRenameParams {
            session_id: sid.clone(),
            title: Some("later".into()),
        }))
        .await
        .unwrap();
    outcomes.push(("binding", binding));
    (sid, outcomes)
}

impl Source {
    fn data(&self) -> PathBuf {
        self.root.sub("data")
    }
    fn raw(&self) -> PathBuf {
        self.root.sub("original.db")
    }
    fn package(&self) -> PathBuf {
        self.root.sub("original.aurigabk")
    }

    async fn seed(layout: Layout) -> Self {
        let root = TempTestDir::new("history");
        let host = start(&root);
        let node = host.node_id().to_owned();
        let (session, commands) = initial(&host, &root).await;
        host.shutdown().await;
        let fingerprint = fingerprint(&root.sub("data")).unwrap();
        let mut src = Self {
            root,
            layout,
            node,
            fingerprint,
            session,
            commands,
            rows: BTreeMap::new(),
        };
        src.build_layout();
        src.pack();
        src
    }

    async fn replay(&self, host: &HeadlessHost, restored: bool) {
        let mut client = owner(host, true).await;
        for (key, outcome) in &self.commands {
            let command = match *key {
                "rename" => rename(&self.session, true),
                "failure" => rename(&self.session, false),
                "binding" => continue,
                _ if restored => continue,
                "enable" => client.op(COUNTER, Op::Enable, None),
                "grant" => client.op(COUNTER, Op::Grant, GRANT),
                "invalid" => client.op(COUNTER, Op::Grant, None),
                _ => unreachable!(),
            };
            let current = client.send(key, command).await;
            if !self.layout.typed() && matches!(outcome, CommandOutcome::Err { .. }) {
                assert!(matches!(
                    current,
                    CommandOutcome::Err {
                        category: Error::ReceiptUnavailable,
                        ..
                    }
                ));
            } else {
                assert!(current.eq(outcome), "replay {key}");
            }
        }
        let mut manager = InProcessProtocolClient::connect_local_owner(host).await;
        let result = push(
            &mut manager,
            host,
            false,
            if restored { "restored" } else { "direct" },
        )
        .await;
        if self.layout.typed() {
            assert!(
                result.eq(&self
                    .commands
                    .iter()
                    .find(|(k, _)| *k == "binding")
                    .unwrap()
                    .1)
            );
        } else {
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: Error::ReceiptUnavailable,
                    ..
                }
            ));
        }
        assert_eq!(
            host.control_store()
                .get_session(&self.session)
                .unwrap()
                .unwrap()
                .title
                .as_deref(),
            Some("later")
        );
    }

    async fn direct(&self) {
        let db = self.data().join("control.db");
        fs::copy(self.raw(), &db).unwrap();
        self.upgrade(&db);
        for n in 0..2 {
            let events = Arc::new(Events::default());
            observe_next_start(events.clone());
            let host = start(&self.root);
            assert!(host.node_id().eq(&self.node));
            check_identity(&host, true);
            let mut o = owner(&host, true).await;
            o.wait(COUNTER, u32::from(n == 0)).await;
            if n == 0 {
                self.replay(&host, false).await;
            }
            assert_eq!(o.status(COUNTER).await.grants, [K::TurnCompleted]);
            drop(o);
            host.shutdown().await;
            let deliveries = events.received.lock().unwrap();
            if n == 0 {
                assert!(deliveries.eq(&["b".repeat(64)]));
            } else {
                assert!(deliveries.is_empty());
            }
            self.check_receipts(&read(&db), false);
        }
        eprintln!(
            "DREG-011 {:?} direct_ready=1 restarts=1 old_pending_delivered=1 duplicate=0",
            self.layout
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn dreg_011_legacy_upgrade_and_restore() {
    for layout in [Layout::V7, Layout::Main8, Layout::Typed8, Layout::V9] {
        let src = Source::seed(layout).await;
        src.direct().await;
        src.restores().await;
    }
}
