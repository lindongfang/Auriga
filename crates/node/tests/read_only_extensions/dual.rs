//! 同一宿主上的驱动和可信接收者。临时根相互独立，重启使用原目录。
use super::*;
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig, HostStartError, host_paths::HostPaths,
};
use std::sync::atomic::{AtomicU32, Ordering};

fn config(root: &TempTestDir) -> HeadlessHostConfig {
    let paths = HostPaths::from_data_dir(root.sub("data"), root.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_isolated_namespace = Some("dreg".into());
    cfg.allow_linux_keyfile_fallback = true;
    cfg.harness_registry = support::mock_harness_registry(
        [
            (
                "AURIGA_MOCK_ACP_WIRE_LOG".into(),
                root.sub("wire").display().to_string(),
            ),
            (
                "AURIGA_MOCK_COUNTERS_FILE".into(),
                root.sub("calls").display().to_string(),
            ),
            (
                "AURIGA_MOCK_PID_LOG".into(),
                root.sub("pids").display().to_string(),
            ),
        ]
        .into(),
    );
    cfg
}

#[path = "active.rs"]
mod active;
#[path = "authorization.rs"]
mod authorization;
#[path = "driver.rs"]
mod driver;
#[path = "effects.rs"]
mod effects;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "receipts.rs"]
mod receipts;
#[path = "receiver.rs"]
mod receiver;

use auriga_extension::{
    api::{API_VERSION, Receipt},
    runtime::{Registry, Rejection},
};
use auriga_harness_api::DriverTrack;
use auriga_node::test_support::harness_adapter::{HostHarnessAdapter, registry::RegistrationError};
use auriga_protocol::ContractErrorCategory as Error;
use driver::{Factory, ID};
use receiver::Sink;
use std::collections::{BTreeMap, BTreeSet};

const PEER: &str = "witness";
const COMPLETED: Option<K> = Some(K::TurnCompleted);
const WAIT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum First {
    Factory,
    Subscriber,
}
const ORDERS: [First; 2] = [First::Factory, First::Subscriber];

struct Pair {
    first: First,
    order: Mutex<Vec<First>>,
    driver: Factory,
    sink: Arc<Sink>,
    peer: Arc<Sink>,
    online: Mutex<BTreeSet<String>>,
    rejected_drivers: Mutex<Vec<Factory>>,
    rejected_sinks: Mutex<Vec<Arc<Sink>>>,
    bus: OnceLock<Weak<Broadcast>>,
}

impl Pair {
    fn new(first: First) -> Arc<Self> {
        Arc::new(Self {
            first,
            order: Mutex::default(),
            driver: Factory::default(),
            sink: Arc::new(Sink::new(
                ID,
                "1.0.0",
                vec![Kind::TurnCompleted, Kind::TurnFailed, Kind::ApprovalPending],
            )),
            peer: Arc::new(Sink::new(PEER, "2.0.0", vec![Kind::TurnCompleted])),
            online: Mutex::default(),
            rejected_drivers: Mutex::default(),
            rejected_sinks: Mutex::default(),
            bus: OnceLock::new(),
        })
    }

    fn register(&self, adapter: &HostHarnessAdapter) {
        adapter
            .register_factory(Arc::new(self.driver.clone()))
            .unwrap();
        self.order.lock().unwrap().push(First::Factory);
        let reject = |id, prefix, track, reason| {
            let mut d = Factory::descriptor(id);
            d.native_session_prefix = prefix;
            d.track = track;
            let mut f = Factory::default();
            f.spec = Some(d);
            assert_eq!(adapter.register_factory(Arc::new(f.clone())), Err(reason));
            self.rejected_drivers.lock().unwrap().push(f);
        };
        let native = DriverTrack::Native;
        reject(ID, None, native, RegistrationError::DuplicateId);
        reject("agy", None, native, RegistrationError::BuiltinIdConflict);
        reject(
            "reserved",
            Some("acp:"),
            native,
            RegistrationError::ReservedPrefix,
        );
        reject(
            "duplicate",
            Some("observer:"),
            native,
            RegistrationError::PrefixConflict,
        );
        reject(
            "wrong-track",
            None,
            DriverTrack::StandardAcp,
            RegistrationError::DescriptorTrackMismatch,
        );
        reject(" ", None, native, RegistrationError::EmptyId);
    }

    fn rejects(&self, registry: &mut Registry) {
        let reject = |id: &str, api, version: &str, kinds: Vec<Kind>, error| {
            let mut sink = Sink::new(id, version, kinds);
            sink.declaration.api_version = api;
            let s = Arc::new(sink);
            self.rejected_sinks.lock().unwrap().push(s.clone());
            (s, error)
        };
        let k = Kind::TurnCompleted;
        for (sink, error) in [
            reject(ID, API_VERSION, "9", vec![k], Rejection::Duplicate),
            reject("counter", API_VERSION, "9", vec![k], Rejection::Duplicate),
            reject(
                "old",
                API_VERSION - 1,
                "1",
                vec![k],
                Rejection::Incompatible,
            ),
            reject(
                "future",
                API_VERSION + 1,
                "1",
                vec![k],
                Rejection::Incompatible,
            ),
            reject(
                &"a".repeat(65),
                API_VERSION,
                "1",
                vec![k],
                Rejection::Invalid,
            ),
            reject(
                "empty-version",
                API_VERSION,
                " ",
                vec![k],
                Rejection::Invalid,
            ),
            reject("empty-list", API_VERSION, "1", vec![], Rejection::Invalid),
            reject("repeat", API_VERSION, "1", vec![k, k], Rejection::Invalid),
        ] {
            assert_eq!(registry.register(sink), Err(error));
        }
        assert_eq!(registry.declarations().count(), 5);
    }

    async fn start(self: &Arc<Self>, root: &TempTestDir) -> HeadlessHost {
        let cfg = config(root);
        observe_next_start(self.clone());
        let host = HeadlessHost::start(cfg).unwrap();
        if self.first == First::Subscriber {
            self.register(host.harness_adapter());
        }
        let expected = if self.first == First::Factory {
            ORDERS
        } else {
            [First::Subscriber, First::Factory]
        };
        assert_eq!(*self.order.lock().unwrap(), expected);
        let registered = host.harness_adapter().catalog_harness_ids().unwrap();
        assert_eq!(registered.iter().filter(|s| *s == ID).count(), 1);
        for id in ["reserved", "duplicate", "wrong-track"] {
            assert!(!registered.iter().any(|s| s == id));
        }
        assert_eq!(self.driver.calls().creates, 0);
        assert_eq!(self.driver.calls().probes, 0);
        let ids: BTreeSet<_> = [
            "counter".to_owned(),
            "completion-counter".into(),
            ID.into(),
            PEER.into(),
            "a".repeat(64),
        ]
        .into();
        until(|| *self.online.lock().unwrap() == ids).await;
        self.assert_rejected();
        host
    }

    fn assert_rejected(&self) {
        for f in self.rejected_drivers.lock().unwrap().iter() {
            let c = f.calls();
            assert_eq!(c.descriptions, 1);
            assert_eq!(c.creates + c.opens + c.probes + c.shutdowns, 0);
            assert!(c.inputs.is_empty());
        }
        for s in self.rejected_sinks.lock().unwrap().iter() {
            assert_eq!(s.count.load(Ordering::SeqCst), 0);
            assert!(s.events().is_empty());
            assert_eq!(Arc::strong_count(s), 1);
        }
    }
}

impl Probe for Pair {
    fn register_drivers(&self, adapter: &HostHarnessAdapter) {
        if self.first == First::Factory {
            self.register(adapter);
        }
    }
    fn register_subscribers(&self, registry: &mut Registry) -> BTreeMap<String, Arc<AtomicU32>> {
        let mut counters = BTreeMap::new();
        registry.register(self.sink.clone()).unwrap();
        self.order.lock().unwrap().push(First::Subscriber);
        counters.insert(ID.into(), self.sink.count.clone());
        let limit = Arc::new(Sink::new(&"a".repeat(64), "3", vec![Kind::TurnFailed]));
        for s in [self.peer.clone(), limit] {
            registry.register(s.clone()).unwrap();
            assert!(
                counters
                    .insert(s.declaration.id.clone(), s.count.clone())
                    .is_none()
            );
        }
        self.rejects(registry);
        counters
    }
    fn recipients(&self, entries: &mut Vec<Recipient>) {
        entries.push(Recipient {
            id: "offline".into(),
            version: "1".into(),
            subscriptions: vec![K::ApprovalPending],
            offline: CancellationToken::new(),
            received: Arc::default(),
        });
    }
    fn online(&self, id: &str) {
        assert!(self.online.lock().unwrap().insert(id.into()));
    }
    fn ready(&self, bus: &Arc<Broadcast>, _: &Arc<dyn Outbox>) {
        assert!(self.bus.set(Arc::downgrade(bus)).is_ok());
    }
}

async fn until(mut reached: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !reached() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("bounded observation");
}

async fn denied(o: &mut Owner, key: &str, id: &str, op: Op, kind: Option<K>, expected: Error) {
    let command = o.op(id, op, kind);
    let outcome = o.send(key, command).await;
    assert!(matches!(outcome,CommandOutcome::Err{category,..} if category==expected));
}

async fn enable(o: &mut Owner, id: &str) {
    let on = o
        .change(&format!("enable-{id}"), id, Op::Enable, None)
        .await;
    assert!(on.enabled && on.grants.is_empty());
    assert_eq!(
        o.change(&format!("grant-{id}"), id, Op::Grant, COMPLETED)
            .await
            .grants,
        [K::TurnCompleted]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dreg_001_rejected_start_consumes_only_its_own_probe() {
    let occupied = TempTestDir::new("dreg-lock");
    let clean = TempTestDir::new("dreg-clean");
    let occupied_host = HeadlessHost::start(config(&occupied)).unwrap();
    let conflict = config(&occupied);
    let next = config(&clean);
    let watch = Pair::new(First::Factory);
    // NEXT 属于启动线程。两次启动之间不能切换任务或再次设置探针。
    observe_next_start(watch.clone());
    assert!(matches!(
        HeadlessHost::start(conflict),
        Err(HostStartError::Platform(
            auriga_platform::PlatformError::LockContention { .. }
        ))
    ));
    let other = HeadlessHost::start(next).unwrap();
    let called = watch.order.lock().unwrap().len();
    assert!(watch.bus.get().is_none());
    assert!(
        !other
            .harness_adapter()
            .catalog_harness_ids()
            .unwrap()
            .iter()
            .any(|s| s == ID)
    );
    let mut clean_owner = owner(&other, true).await;
    denied(
        &mut clean_owner,
        "no-old",
        ID,
        Op::Status,
        None,
        Error::InvalidRequest,
    )
    .await;
    assert!(!clean_owner.status("counter").await.enabled);
    other.shutdown().await;
    occupied_host.shutdown().await;
    assert_eq!(
        called, 0,
        "failed startup leaked the probe into another host"
    );
    let fresh = TempTestDir::new("dreg-new");
    let host = watch.start(&fresh).await;
    let mut o = owner(&host, true).await;
    assert!(
        host.harness_adapter()
            .catalog_harness_ids()
            .unwrap()
            .iter()
            .any(|s| s == ID)
    );
    assert!(!o.status(ID).await.enabled);
    host.shutdown().await;
}

fn backup(root: &TempTestDir, host: &HeadlessHost, tag: &str) -> rusqlite::Connection {
    use auriga_node::test_support::ControlStore;
    let path = root.sub(&format!("{tag}.db"));
    assert!(!path.exists());
    host.control_store().backup_online_to_path(&path).unwrap();
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn accepted(db: &rusqlite::Connection, id: &str, event: &Event) -> Option<bool> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT accepted FROM extension_delivery WHERE id=?1 AND event=?2",
        [id, &event.id],
        |row| row.get(0),
    )
    .optional()
    .unwrap()
}

async fn validate_initial(o: &mut Owner) {
    let s = o.status(ID).await;
    assert_eq!(s.version, "1.0.0");
    assert_eq!(
        s.subscriptions,
        [K::TurnCompleted, K::TurnFailed, K::ApprovalPending]
    );
    assert!(!s.enabled && s.grants.is_empty());
    assert_eq!(s.received + s.pending + s.enqueue_errors + s.failures, 0);
    assert_eq!(o.status(PEER).await.version, "2.0.0");
    assert_eq!(o.status(&"a".repeat(64)).await.version, "3");
    assert_eq!(o.status("counter").await.version, "1.0.0");
    for id in [
        "empty-version",
        "empty-list",
        "repeat",
        "old",
        "future",
        &"a".repeat(65),
    ] {
        denied(
            o,
            &format!("absent-{id}"),
            id,
            Op::Status,
            None,
            Error::InvalidRequest,
        )
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dreg_001_002_both_orders_route_only_authorized_completions() {
    for first in ORDERS {
        let root = TempTestDir::new("dreg-order");
        let pair = Pair::new(first);
        let host = pair.start(&root).await;
        let mut o = owner(&host, true).await;
        validate_initial(&mut o).await;
        enable(&mut o, PEER).await;
        let mut inputs = Vec::new();
        for (stage, expected) in [
            ("default", 0),
            ("enabled", 0),
            ("granted", 1),
            ("revoked", 1),
        ] {
            match stage {
                "enabled" => assert!(
                    o.change("activate", ID, Op::Enable, None)
                        .await
                        .grants
                        .is_empty()
                ),
                "granted" => assert_eq!(
                    o.change("only", ID, Op::Grant, COMPLETED).await.grants,
                    [K::TurnCompleted]
                ),
                "revoked" => assert!(
                    o.change("stop", ID, Op::Revoke, COMPLETED)
                        .await
                        .grants
                        .is_empty()
                ),
                _ => {}
            }
            let text = format!("  private synthetic input {stage}\n");
            let sid = o.prompt_via(&root, stage, &text, ID).await;
            inputs.push(text);
            o.state(&sid, false, 0).await;
            o.wait(PEER, u32::try_from(inputs.len()).unwrap()).await;
            o.wait(ID, expected).await;
            let watch = pair.peer.events();
            assert_eq!(watch.len(), inputs.len());
            let event = watch.last().unwrap();
            assert_eq!(event.kind, Kind::TurnCompleted);
            let db = backup(&root, &host, stage);
            assert_eq!(accepted(&db, PEER, event), Some(true));
            assert_eq!(
                accepted(&db, ID, event),
                (stage == "granted").then_some(true)
            );
            if stage == "granted" {
                assert!(
                    pair.sink
                        .events()
                        .as_slice()
                        .eq(std::slice::from_ref(event)),
                    "unexpected event identity or order"
                );
            }
            let calls = pair.driver.calls();
            assert_eq!(calls.creates, 1);
            assert!(calls.inputs.eq(&inputs), "unexpected driver input sequence");
            assert_eq!(calls.completed, u32::try_from(inputs.len()).unwrap());
            assert_eq!(calls.cancelled + calls.probes, 0);
        }
        assert_eq!(pair.sink.events().len(), 1);
        assert_eq!(pair.sink.returned.load(Ordering::SeqCst), 1);
        assert_eq!(pair.sink.peak.load(Ordering::SeqCst), 1);
        assert_eq!(pair.driver.calls().opens, 4);
        host.shutdown().await;
        pair.assert_rejected();
        let calls = pair.driver.calls();
        assert_eq!((calls.shutdowns, calls.released), (1, 4));
    }
}
