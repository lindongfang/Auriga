//! 节点内可信接收者及存储适配器。无动态加载或网络发送入口。
use super::control_store::{SqliteControlStore, db_persistent_idempotency_entry};
use crate::{
    app::ControlPlaneApp,
    domain::{
        extensions::{Broadcast, Recipient},
        ops::{
            DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT, DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
        },
    },
    ports::{
        control_store::PersistentIdempotencyEntry,
        extensions::{ExtensionStore, Policy},
    },
};
use auriga_control_store::extensions as db;
use auriga_extension::{
    api::{API_VERSION, Declaration, Event, Kind, Receipt, Reception, Subscriber},
    runtime::{Delivery, Outbox, Registry},
};
use auriga_protocol::{ContractErrorCategory as Error, ExtensionKind as Wire};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;

fn code(kind: Kind) -> i64 {
    match kind {
        Kind::TurnCompleted => 1,
        Kind::TurnFailed => 2,
        Kind::ApprovalPending => 3,
    }
}
fn wire_code(kind: Wire) -> Result<i64, Error> {
    api(kind).map(code).ok_or(Error::InvalidRequest)
}
fn wire(n: i64) -> Result<Wire, Error> {
    match n {
        1 => Ok(Wire::TurnCompleted),
        2 => Ok(Wire::TurnFailed),
        3 => Ok(Wire::ApprovalPending),
        _ => Err(Error::InternalUnavailable),
    }
}
fn api(k: Wire) -> Option<Kind> {
    match k {
        Wire::TurnCompleted => Some(Kind::TurnCompleted),
        Wire::TurnFailed => Some(Kind::TurnFailed),
        Wire::ApprovalPending => Some(Kind::ApprovalPending),
        Wire::Unknown => None,
    }
}
fn protocol(k: Kind) -> Wire {
    match k {
        Kind::TurnCompleted => Wire::TurnCompleted,
        Kind::TurnFailed => Wire::TurnFailed,
        Kind::ApprovalPending => Wire::ApprovalPending,
    }
}
fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

#[cfg(feature = "test-support")]
pub mod probe {
    use super::{AtomicU32, Broadcast, Event, Outbox, Reception, Recipient, Registry};
    use crate::harness_adapter::HostHarnessAdapter;
    use std::{cell::RefCell, collections::BTreeMap, sync::Arc};
    pub trait Probe: Send + Sync {
        fn register_drivers(&self, _adapter: &HostHarnessAdapter) {}
        /// 返回已成功登记的额外接收者及其回调计数。受众以注册表接纳的声明为准。
        fn register_subscribers(
            &self,
            _registry: &mut Registry,
        ) -> BTreeMap<String, Arc<AtomicU32>> {
            BTreeMap::new()
        }
        fn online(&self, _id: &str) {}
        fn recipients(&self, _entries: &mut Vec<Recipient>) {}
        fn ready(&self, _bus: &Arc<Broadcast>, _queue: &Arc<dyn Outbox>) {}
        fn before_enqueue(&self) {}
        fn receive(&self, _id: &str, _event: &Event) -> Option<Reception> {
            None
        }
    }
    thread_local! {static NEXT:RefCell<Option<Arc<dyn Probe>>>=const{RefCell::new(None)};}
    pub(in crate::internal) fn take_next() -> Option<Arc<dyn Probe>> {
        NEXT.take()
    }
    pub fn observe_next_start(probe: Arc<dyn Probe>) {
        NEXT.set(Some(probe));
    }
}

struct Ledger {
    #[cfg(feature = "test-support")]
    probe: Option<Arc<dyn probe::Probe>>,
    db: Arc<SqliteControlStore>,
    wake: Arc<Notify>,
}
impl ExtensionStore for Ledger {
    fn load(&self, id: &str) -> Result<Policy, Error> {
        let p = self
            .db
            .0
            .extension_policy(id.to_owned())
            .map_err(|_| Error::InternalUnavailable)?;
        Ok(Policy {
            enabled: p.enabled,
            revision: p.revision,
            pending: p.pending,
            failures: p.failures,
            grants: p
                .grants
                .into_iter()
                .map(|(k, e)| Ok((wire(k)?, e)))
                .collect::<Result<_, Error>>()?,
        })
    }
    fn save(
        &self,
        id: &str,
        p: &Policy,
        entry: PersistentIdempotencyEntry,
    ) -> Result<(u32, u32), Error> {
        let policy = db::Policy {
            enabled: p.enabled,
            revision: p.revision,
            grants: p
                .grants
                .iter()
                .map(|(k, e)| Ok((wire_code(*k)?, *e)))
                .collect::<Result<_, Error>>()?,
            ..db::Policy::default()
        };
        self.db
            .0
            .change_extension(db::Mutation {
                id: id.to_owned(),
                policy,
                max_per_client: DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
                prune_before_ms: entry
                    .created_at_ms
                    .saturating_sub(DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS),
                receipt: db_persistent_idempotency_entry(entry),
            })
            .map_err(|_| Error::InternalUnavailable)
    }
    fn enqueue(&self, event: String, kind: Wire, targets: Vec<(String, i64)>) -> Result<(), Error> {
        #[cfg(feature = "test-support")]
        if let Some(p) = &self.probe {
            p.before_enqueue();
        }
        self.db
            .0
            .publish_extension(event, wire_code(kind)?, targets)
            .map_err(|_| {
                tracing::error!("扩展事件入队失败，会话继续");
                Error::InternalUnavailable
            })?;
        self.wake.notify_waiters();
        Ok(())
    }
}
struct Queue {
    #[cfg(feature = "test-support")]
    probe: Option<Arc<dyn probe::Probe>>,
    bus: Arc<Broadcast>,
    db: Arc<SqliteControlStore>,
}
impl Outbox for Queue {
    fn online(&self, id: &str) -> Option<CancellationToken> {
        let token = self.bus.connect(id)?;
        #[cfg(feature = "test-support")]
        if let Some(p) = &self.probe {
            p.online(id);
        }
        Some(token)
    }
    fn begin(&self, id: &str, item: &Delivery, receiver: &dyn Subscriber) -> Option<Reception> {
        self.bus.begin(
            id,
            protocol(item.event.kind),
            item.epoch,
            &item.cancelled,
            || receiver.receive(item.event.clone()),
        )
    }
    fn next(&self, id: &str) -> Option<Delivery> {
        if !self.bus.subscribed(id) {
            return None;
        }
        let item = self.db.0.next_extension(id.to_owned(), now()).ok()??;
        let k = wire(item.kind).ok()?;
        let cancelled = self.bus.admission(id, k, item.epoch)?;
        Some(Delivery {
            event: Event {
                id: item.event,
                kind: api(k)?,
            },
            epoch: item.epoch,
            cancelled,
        })
    }
    fn finish(&self, id: &str, item: &Delivery, accepted: bool) -> bool {
        let row = db::Item {
            event: item.event.id.clone(),
            kind: code(item.event.kind),
            epoch: item.epoch,
        };
        if self
            .db
            .0
            .finish_extension(id.to_owned(), row, accepted, now())
            .is_err()
        {
            tracing::error!("扩展接收确认写入失败，保留待发项");
            return false;
        }
        true
    }
}

struct Counter {
    #[cfg(feature = "test-support")]
    probe: Option<Arc<dyn probe::Probe>>,
    declaration: Declaration,
    total: Arc<AtomicU32>,
}
impl Subscriber for Counter {
    fn declaration(&self) -> Declaration {
        self.declaration.clone()
    }
    fn receive(&self, event: Event) -> Reception {
        #[cfg(not(feature = "test-support"))]
        let _ = event;
        self.total.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "test-support")]
        if let Some(p) = &self.probe
            && let Some(f) = p.receive(&self.declaration.id, &event)
        {
            return f;
        }
        Box::pin(std::future::ready(Receipt::Accepted))
    }
}
pub(in crate::internal) fn prepare(
    app: &ControlPlaneApp,
    db: Arc<SqliteControlStore>,
    stop: &CancellationToken,
    #[cfg(feature = "test-support")] probe: Option<Arc<dyn probe::Probe>>,
) -> impl FnOnce() -> Vec<JoinHandle<()>> + use<> {
    let result = prepare_registry(
        app,
        db,
        stop,
        #[cfg(feature = "test-support")]
        probe,
    );
    move || {
        if let Ok(start) = result {
            start()
        } else {
            tracing::error!("只读扩展初始化失败，未接入事件通道");
            Vec::new()
        }
    }
}

fn prepare_registry(
    app: &ControlPlaneApp,
    db: Arc<SqliteControlStore>,
    stop: &CancellationToken,
    #[cfg(feature = "test-support")] probe: Option<Arc<dyn probe::Probe>>,
) -> Result<impl FnOnce() -> Vec<JoinHandle<()>> + use<>, Error> {
    let mut registry = Registry::default();
    let mut recipients = Vec::new();
    for (id, subscriptions) in [
        (
            "counter",
            vec![Kind::TurnCompleted, Kind::TurnFailed, Kind::ApprovalPending],
        ),
        ("completion-counter", vec![Kind::TurnCompleted]),
    ] {
        let declaration = Declaration {
            id: id.to_owned(),
            version: "1.0.0".into(),
            api_version: API_VERSION,
            subscriptions,
        };
        let total = Arc::new(AtomicU32::new(0));
        recipients.push(Recipient {
            id: declaration.id.clone(),
            version: declaration.version.clone(),
            subscriptions: declaration
                .subscriptions
                .iter()
                .copied()
                .map(protocol)
                .collect(),
            offline: stop.child_token(),
            received: total.clone(),
        });
        registry
            .register(Arc::new(Counter {
                declaration,
                total,
                #[cfg(feature = "test-support")]
                probe: probe.clone(),
            }))
            .map_err(|_| Error::InternalUnavailable)?;
    }
    let wake = Arc::new(Notify::new());
    #[cfg(feature = "test-support")]
    if let Some(p) = &probe {
        let mut counters = p.register_subscribers(&mut registry);
        for d in registry.declarations() {
            if recipients.iter().any(|r| r.id == d.id) {
                continue;
            }
            recipients.push(Recipient {
                id: d.id.clone(),
                version: d.version.clone(),
                subscriptions: d.subscriptions.iter().copied().map(protocol).collect(),
                offline: stop.child_token(),
                received: counters.remove(&d.id).ok_or(Error::InternalUnavailable)?,
            });
        }
        if !counters.is_empty() {
            return Err(Error::InternalUnavailable);
        }
        p.recipients(&mut recipients);
    }
    let store = Arc::new(Ledger {
        #[cfg(feature = "test-support")]
        probe: probe.clone(),
        db: db.clone(),
        wake: wake.clone(),
    });
    let bus = Arc::new(Broadcast::new(store, recipients)?);
    if !app.session_hub().attach_extensions(bus.clone()) {
        return Err(Error::InternalUnavailable);
    }
    let queue: Arc<dyn Outbox> = Arc::new(Queue {
        #[cfg(feature = "test-support")]
        probe: probe.clone(),
        bus: bus.clone(),
        db,
    });
    #[cfg(feature = "test-support")]
    if let Some(p) = probe {
        p.ready(&bus, &queue);
    }
    let stop = stop.clone();
    Ok(move || registry.start(&queue, &wake, &stop))
}
