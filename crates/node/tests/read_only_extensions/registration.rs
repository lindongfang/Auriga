//! 两个协议测试入口共用相同的工厂、接收者、启动次序和拒绝对照。
#[path = "driver.rs"]
mod driver;
#[path = "receiver.rs"]
mod receiver;

use auriga_extension::{
    api::{API_VERSION, Event, Kind},
    runtime::{Outbox, Registry, Rejection},
};
use auriga_harness_api::DriverTrack;
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig,
    extension_probe::{Probe, observe_next_start},
    extensions::{Broadcast, Recipient},
    harness_adapter::{HostHarnessAdapter, registry::RegistrationError},
};
use auriga_protocol::ExtensionKind as K;
use driver::Factory;
pub(super) use driver::ID;
use receiver::Sink;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub(super) const PEER: &str = "witness";
pub(super) const WAIT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum First {
    Factory,
    Subscriber,
}
pub(super) const ORDERS: [First; 2] = [First::Factory, First::Subscriber];

use crate::support::TempTestDir;

pub(super) fn backup(root: &TempTestDir, host: &HeadlessHost, tag: &str) -> rusqlite::Connection {
    use auriga_node::test_support::ControlStore;
    let path = root.sub(&format!("{tag}.db"));
    assert!(!path.exists());
    host.control_store().backup_online_to_path(&path).unwrap();
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Baseline {
    pub(super) status: auriga_protocol::ExtensionStatus,
    pub(super) policy: Option<(bool, i64)>,
    pub(super) grants: Vec<(i64, i64)>,
}

impl Baseline {
    pub(super) async fn read(
        host: &HeadlessHost,
        o: &mut crate::extension_owner::Owner,
        target: &str,
    ) -> Self {
        use rusqlite::OptionalExtension;
        let status = o.status(target).await;
        assert_eq!(status.extension_id, target);
        let tmp = TempTestDir::new("dreg-check");
        let db = backup(&tmp, host, "ledger");
        let policy = db
            .query_row(
                "SELECT enabled, revision FROM extension_policy WHERE id=?1",
                [target],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .unwrap();
        let grants = db
            .prepare("SELECT kind, epoch FROM extension_grants WHERE id=?1 ORDER BY kind")
            .unwrap()
            .query_map([target], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM extension_delivery", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        Self {
            status,
            policy,
            grants,
        }
    }

    pub(super) async fn unchanged(
        &self,
        host: &HeadlessHost,
        o: &mut crate::extension_owner::Owner,
    ) {
        let current = Self::read(host, o, &self.status.extension_id).await;
        assert_eq!(self, &current);
    }
}

pub(super) struct Pair {
    pub(super) first: First,
    pub(super) order: Mutex<Vec<First>>,
    pub(super) workers: Mutex<Vec<std::thread::ThreadId>>,
    pub(super) driver: Factory,
    pub(super) sink: Arc<Sink>,
    pub(super) peer: Arc<Sink>,
    online: Mutex<BTreeSet<String>>,
    rejected_drivers: Mutex<Vec<Factory>>,
    rejected_sinks: Mutex<Vec<Arc<Sink>>>,
    pub(super) bus: OnceLock<Weak<Broadcast>>,
}

impl Pair {
    pub(super) fn new(first: First) -> Arc<Self> {
        Arc::new(Self {
            first,
            order: Mutex::default(),
            workers: Mutex::default(),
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

    pub(super) async fn start_with(self: &Arc<Self>, cfg: HeadlessHostConfig) -> HeadlessHost {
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

    pub(super) fn assert_rejected(&self) {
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
    fn before_enqueue(&self) {
        self.workers
            .lock()
            .unwrap()
            .push(std::thread::current().id());
    }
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

pub(super) async fn until(mut reached: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !reached() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("bounded observation");
}

// 受控业务替身以创建空文件为唯一效果。原子创建和持久去重共用一个结果。
pub(super) fn record_once(dir: &std::path::Path, event: &Event) -> bool {
    assert!(event.id.len() == 64 && event.id.bytes().all(|b| b.is_ascii_hexdigit()));
    let path = dir.join(&event.id);
    match fs::File::create_new(path) {
        Ok(file) => {
            file.sync_all().unwrap();
            true
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(err) => panic!("effect failed {:?}", err.kind()),
    }
}
