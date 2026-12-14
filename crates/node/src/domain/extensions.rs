//! 节点私有的授权快照。事件发布及投递均按同一授权世代验证。
use crate::ports::{
    control_store::PersistentIdempotencyEntry,
    extensions::{ExtensionStore, Policy},
};
use auriga_protocol::{
    CommandOutcome, CommandResponse, ContractErrorCategory as Error, ExtensionCommand,
    ExtensionKind as Kind, ExtensionOp as Op, ExtensionStatus, TimelineEventStamp,
};
use sha2::{Digest, Sha256};
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicU32, Ordering},
};
use tokio_util::sync::CancellationToken;

pub struct Recipient {
    pub id: String,
    pub version: String,
    pub subscriptions: Vec<Kind>,
    pub offline: CancellationToken,
    pub received: Arc<AtomicU32>,
}
struct Route {
    recipient: Recipient,
    online: bool,
    active: Vec<(Kind, i64, CancellationToken)>,
}
impl Route {
    fn update(&mut self, policy: &Policy) {
        self.active.retain(|(k, e, t)| {
            let keep = policy.enabled && policy.grants.contains(&(*k, *e));
            if !keep {
                t.cancel();
            }
            keep
        });
        if policy.enabled {
            for &(k, e) in &policy.grants {
                if self.recipient.subscriptions.contains(&k)
                    && !self.active.iter().any(|(a, _, _)| *a == k)
                {
                    self.active
                        .push((k, e, self.recipient.offline.child_token()));
                }
            }
        }
    }
}

/// 每个会话 Actor 持有一个发布游标。事件按序生成，在读取受众之前占用序号，
/// 包括当时没有接收者和存储尚未应答的情况。
#[derive(Default)]
pub struct Publisher(std::sync::Mutex<Option<TimelineEventStamp>>);
impl Publisher {
    pub fn publish(&self, bus: &Broadcast, session: &str, stamp: TimelineEventStamp, kind: Kind) {
        if kind == Kind::Unknown {
            return;
        }
        {
            let Ok(mut last) = self.0.lock() else {
                bus.failed();
                return;
            };
            if last.is_some_and(|s| {
                s.generation() == stamp.generation() && s.event_seq() >= stamp.event_seq()
            }) {
                return;
            }
            *last = Some(stamp);
        }
        bus.publish(session, stamp, kind);
    }
}

pub struct Broadcast {
    store: Arc<dyn ExtensionStore>,
    routes: RwLock<Vec<Route>>,
    errors: AtomicU32,
}
impl Broadcast {
    /// # Errors
    /// 无法读取授权时拒绝接通扩展。
    pub fn new(store: Arc<dyn ExtensionStore>, recipients: Vec<Recipient>) -> Result<Self, Error> {
        let mut routes = Vec::new();
        for recipient in recipients {
            if recipient.subscriptions.contains(&Kind::Unknown) {
                return Err(Error::InvalidRequest);
            }
            let policy = store.load(&recipient.id)?;
            let mut route = Route {
                recipient,

                online: false,
                active: vec![],
            };
            route.update(&policy);
            routes.push(route);
        }
        Ok(Self {
            store,
            routes: RwLock::new(routes),
            errors: AtomicU32::new(0),
        })
    }
    #[must_use]
    pub fn connect(&self, id: &str) -> Option<CancellationToken> {
        let mut routes = self.routes.write().ok()?;
        let route = routes.iter_mut().find(|r| r.recipient.id == id)?;
        if route.online && !route.recipient.offline.is_cancelled() {
            return None;
        }
        if route.recipient.offline.is_cancelled() {
            route.recipient.offline = CancellationToken::new();
            for (_, _, t) in &mut route.active {
                *t = route.recipient.offline.child_token();
            }
        }
        route.online = true;
        Some(route.recipient.offline.clone())
    }
    #[must_use]
    pub fn subscribed(&self, id: &str) -> bool {
        self.routes.read().is_ok_and(|routes| {
            routes.iter().any(|r| {
                r.online
                    && r.recipient.id == id
                    && r.active.iter().any(|(_, _, t)| !t.is_cancelled())
            })
        })
    }
    #[must_use]
    pub fn admission(&self, id: &str, kind: Kind, epoch: i64) -> Option<CancellationToken> {
        let routes = self.routes.read().ok()?;
        let r = routes.iter().find(|r| r.online && r.recipient.id == id)?;
        r.active
            .iter()
            .find(|(k, e, t)| *k == kind && *e == epoch && !t.is_cancelled())
            .map(|(_, _, t)| t.child_token())
    }
    /// 与撤权写锁互斥，仅同步构造接收 future，异步等待时不持锁。
    pub fn begin<T>(
        &self,
        id: &str,
        kind: Kind,
        epoch: i64,
        cancelled: &CancellationToken,
        start: impl FnOnce() -> T,
    ) -> Option<T> {
        let routes = self.routes.read().ok()?;
        let route = routes.iter().find(|r| r.online && r.recipient.id == id)?;
        if cancelled.is_cancelled()
            || !route
                .active
                .iter()
                .any(|(k, e, t)| *k == kind && *e == epoch && !t.is_cancelled())
        {
            return None;
        }
        Some(start())
    }
    fn publish(&self, session: &str, stamp: TimelineEventStamp, kind: Kind) {
        let targets: Vec<_> = {
            let Ok(routes) = self.routes.read() else {
                self.failed();
                return;
            };
            routes
                .iter()
                .filter_map(|route| {
                    if !route.online {
                        return None;
                    }
                    let (_, epoch, _) = route
                        .active
                        .iter()
                        .find(|(k, _, t)| *k == kind && !t.is_cancelled())?;
                    Some((route.recipient.id.clone(), *epoch))
                })
                .collect()
        };
        if targets.is_empty() {
            return;
        }
        let mut hash = Sha256::new();
        hash.update(session.as_bytes());
        hash.update(stamp.generation().host_boot_id().to_be_bytes());
        hash.update(stamp.generation().counter().to_be_bytes());
        hash.update(stamp.event_seq().get().to_be_bytes());
        hash.update([match kind {
            Kind::TurnCompleted => 1,
            Kind::TurnFailed => 2,
            Kind::ApprovalPending => 3,
            Kind::Unknown => return,
        }]);
        if self
            .store
            .enqueue(format!("{:x}", hash.finalize()), kind, targets)
            .is_err()
        {
            self.failed();
        }
    }
    fn failed(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn manage(
        &self,
        cmd: &ExtensionCommand,
        mut entry: PersistentIdempotencyEntry,
    ) -> Result<ExtensionStatus, Error> {
        let mut routes = self
            .routes
            .write()
            .map_err(|_| Error::InternalUnavailable)?;
        let route = routes
            .iter_mut()
            .find(|r| r.recipient.id == cmd.extension_id)
            .ok_or(Error::InvalidRequest)?;
        let d = &route.recipient;
        let mut policy = self.store.load(&d.id)?;
        if cmd.operation != Op::Status {
            policy.revision = policy
                .revision
                .checked_add(1)
                .ok_or(Error::InternalUnavailable)?;
        }
        match (cmd.operation, cmd.kind) {
            (Op::Status, None) => (),
            (Op::Enable, None) => policy.enabled = true,
            (Op::Disable, None) => {
                policy.enabled = false;
                policy.grants.clear();
                policy.pending = 0;
                policy.failures = 0;
            }
            (Op::Grant, Some(k)) if policy.enabled && d.subscriptions.contains(&k) => {
                if !policy.grants.iter().any(|(kind, _)| *kind == k) {
                    policy.grants.push((k, policy.revision));
                }
            }
            (Op::Revoke, Some(k)) if d.subscriptions.contains(&k) => {
                policy.grants.retain(|(kind, _)| *kind != k);
            }
            _ => return Err(Error::InvalidRequest),
        }
        let mut status = ExtensionStatus {
            extension_id: d.id.clone(),
            version: d.version.clone(),
            subscriptions: d.subscriptions.clone(),
            enabled: policy.enabled,
            grants: policy.grants.iter().map(|(k, _)| *k).collect(),
            pending: policy.pending,
            failures: policy.failures,
            received: d.received.load(Ordering::Relaxed),
            enqueue_errors: self.errors.load(Ordering::Relaxed),
        };
        if cmd.operation != Op::Status {
            entry.outcome_json = serde_json::to_string(&CommandOutcome::Ok {
                response: CommandResponse::ReadOnlyExtension(status.clone()),
            })
            .map_err(|_| Error::InternalUnavailable)?;
            (status.pending, status.failures) = self.store.save(&d.id, &policy, entry)?;
            route.update(&policy);
        }
        Ok(status)
    }
}
