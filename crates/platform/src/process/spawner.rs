//! 同步启动监督。票据只携带代次，组和管道在接管之前不会离开监督表。
use super::{ManagedProcessRegistry, ManagedProcessSpec, ReapState, SpawnedManagedProcess};
use crate::PlatformError;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, atomic::Ordering},
    time::Duration,
};

const STARTS: usize = 64;
const HANDOFF: usize = 128;

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Admission {
    Busy,
    RecoveryFault,
    Closed,
    Unavailable,
}

#[derive(Default, Debug, Copy, Clone)]
pub struct Snapshot {
    pub recovery_stopping: bool,
    pub pending: super::RecoveryProgress,
    pub retired: super::RecoveryProgress,
    pub queued: usize,
    pub creating: usize,
    pub delivering: usize,
    pub ready: usize,
    pub retiring: usize,
    pub failed: usize,
    pub unknown: usize,
    pub registered: usize,
    pub resources: usize,
    pub blocked: Option<Admission>,
}

enum Phase {
    Queued,
    Creating,
    Delivering,
    Ready(SpawnedManagedProcess),
    Retire(SpawnedManagedProcess),
    Retiring,
    Failed(SpawnedManagedProcess),
}

struct Entry {
    scope: Arc<ManagedProcessRegistry>,
    retrying: bool,
    cancelled: bool,
    phase: Phase,
    receipt: Arc<Receipt>,
}
struct Work {
    id: u64,
    spec: ManagedProcessSpec,
    #[cfg(any(test, feature = "test-support"))]
    hook: Option<Box<dyn FnOnce() + Send>>,
}
#[derive(Default)]
struct State {
    exit: bool,
    online: usize,
    next: u64,
    version: u64,
    starts: usize,
    entries: HashMap<u64, Entry>,
    queue: VecDeque<Work>,
}
impl State {
    fn admission(&self, scope: &ManagedProcessRegistry) -> Option<Admission> {
        if scope.closed.load(Ordering::Acquire) {
            return Some(Admission::Closed);
        }
        if self.entries.len() >= HANDOFF
            && self
                .entries
                .values()
                .any(|e| matches!(e.phase, Phase::Failed(_)))
        {
            return Some(Admission::RecoveryFault);
        }
        (self.starts >= STARTS || self.entries.len() >= HANDOFF).then_some(Admission::Busy)
    }
    fn cancel(&mut self, id: u64) {
        if let Some(e) = self.entries.get_mut(&id) {
            e.cancelled = true;
            if matches!(e.phase, Phase::Ready(_))
                && let Phase::Ready(result) = std::mem::replace(&mut e.phase, Phase::Retiring)
            {
                e.phase = Phase::Retire(result);
            }
        }
    }
}

#[derive(Default)]
struct Pool {
    state: Mutex<State>,
    changed: Condvar,
}
static POOL: OnceLock<Result<Arc<Pool>, Admission>> = OnceLock::new();

impl Pool {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn signal(&self, state: &mut State) {
        state.version = state.version.wrapping_add(1);
        self.changed.notify_all();
    }
    fn wait<'a>(&self, guard: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(guard)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn start(fail_at: Option<usize>) -> Result<Arc<Self>, Admission> {
        let pool = Arc::new(Self {
            state: Mutex::new(State {
                queue: VecDeque::with_capacity(STARTS),
                entries: HashMap::with_capacity(HANDOFF),
                ..State::default()
            }),
            changed: Condvar::new(),
        });
        let mut handles = Vec::new();
        for i in 0..5 {
            let shared = Arc::clone(&pool);
            let name = if i == 0 {
                "auriga-proc-reaper".to_owned()
            } else {
                format!("auriga-proc-spawner-{}", i - 1)
            };
            let handle = if fail_at == Some(i) {
                drop(shared);
                Err(std::io::Error::other("injected"))
            } else {
                std::thread::Builder::new().name(name).spawn(move || {
                    {
                        let mut state = shared.lock();
                        state.online += 1;
                        shared.changed.notify_all();
                    }
                    if i == 0 {
                        shared.reap();
                    } else {
                        shared.create();
                    }
                })
            };
            if let Ok(h) = handle {
                handles.push(h);
            } else {
                pool.lock().exit = true;
                pool.changed.notify_all();
                for h in handles {
                    let _ = h.join();
                }
                #[cfg(test)]
                {
                    assert_eq!(Arc::strong_count(&pool), 1);
                    let state = pool.lock();
                    assert_eq!(state.online, i);
                    assert_eq!(
                        (state.starts, state.queue.len(), state.entries.len()),
                        (0, 0, 0)
                    );
                }
                return Err(Admission::Unavailable);
            }
        }
        let mut state = pool.lock();
        while state.online < 5 {
            state = pool.wait(state);
        }
        drop(state);
        Ok(pool)
    }

    fn create(&self) {
        loop {
            let (work, scope) = {
                let mut s = self.lock();
                loop {
                    if s.exit {
                        return;
                    }
                    let Some(work) = s.queue.pop_front() else {
                        s = self.wait(s);
                        continue;
                    };
                    let Some(entry) = s.entries.get_mut(&work.id) else {
                        continue;
                    };
                    if entry.cancelled {
                        s.starts -= 1;
                        if let Some(e) = s.entries.remove(&work.id) {
                            e.receipt.record(Outcome::NotStarted);
                        }
                        self.signal(&mut s);
                        continue;
                    }
                    entry.phase = Phase::Creating;
                    break (work, Arc::clone(&entry.scope));
                }
            };
            let id = work.id;
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(any(test, feature = "test-support"))]
                if let Some(hook) = work.hook {
                    hook();
                }
                scope.spawn_inner(&work.spec)
            }))
            .unwrap_or_else(|_| {
                Err(PlatformError::ProcessSpawnFailed {
                    reason: "受管创建异常".into(),
                })
            });
            #[cfg(all(not(windows), feature = "test-support"))]
            let outcome = outcome.map(|mut process| {
                if scope.partial.load(Ordering::SeqCst) {
                    process.startup_error = Some(PlatformError::io(
                        "test",
                        std::io::Error::from_raw_os_error(5),
                    ));
                }
                process
            });
            let mut s = self.lock();
            s.starts -= 1;
            #[cfg(feature = "test-support")]
            if outcome
                .as_ref()
                .is_ok_and(|process| process.startup_error.is_none())
                && let Some((_, counter)) = scope.observation.get()
            {
                counter.fetch_add(1, Ordering::Release);
            }
            if let Some(entry) = s.entries.get_mut(&id) {
                entry.phase = Phase::Delivering;
            }
            self.signal(&mut s);
            drop(s);
            let mut s = self.lock();
            if let Some(entry) = s.entries.get_mut(&id) {
                match outcome {
                    Ok(mut process) => {
                        if let Some(error) = process.startup_error.take() {
                            *entry
                                .receipt
                                .error
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
                            entry.cancelled = true;
                        }
                        entry.phase = if entry.cancelled {
                            Phase::Retire(process)
                        } else {
                            Phase::Ready(process)
                        }
                    }
                    Err(error) => {
                        entry.receipt.record(if entry.cancelled {
                            Outcome::NotStarted
                        } else {
                            Outcome::CreationFailed
                        });
                        *entry
                            .receipt
                            .error
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
                        s.entries.remove(&id);
                    }
                }
            }
            self.signal(&mut s);
        }
    }
    fn reap(&self) {
        let mut cursor = 0_u64;
        loop {
            let (id, mut proc) = {
                let mut s = self.lock();
                loop {
                    if s.exit {
                        return;
                    }
                    if let Some((&id, e)) = s
                        .entries
                        .iter_mut()
                        .filter(|(_, e)| matches!(e.phase, Phase::Retire(_)))
                        .min_by_key(|(id, _)| id.wrapping_sub(cursor))
                        && let Phase::Retire(process) =
                            std::mem::replace(&mut e.phase, Phase::Retiring)
                    {
                        cursor = id.wrapping_add(1);
                        break (id, process);
                    }
                    s = self.wait(s);
                }
            };
            drop((proc.stdin.take(), proc.stdout.take(), proc.stderr.take()));
            let res = proc.group.terminate_and_wait(Duration::from_secs(2));
            let mut s = self.lock();
            if let Some(e) = s.entries.get_mut(&id)
                && std::mem::take(&mut e.retrying)
            {
                e.scope.end_retry(1, proc.group.reap_state());
            }
            if res.is_ok() {
                if let Some(entry) = s.entries.remove(&id) {
                    entry.receipt.record(Outcome::Reclaimed);
                }
            } else if let Some(e) = s.entries.get_mut(&id) {
                e.receipt
                    .record(if proc.group.reap_state() == ReapState::Unconfirmed {
                        Outcome::Unknown
                    } else {
                        Outcome::RecoveryFailed
                    });
                e.phase = Phase::Failed(proc);
                e.scope.wake_recovery();
            }
            self.signal(&mut s);
        }
    }
}

#[derive(Default, Debug, Clone, Copy, Eq, PartialEq)]
pub enum Outcome {
    #[default]
    Pending,
    NotStarted,
    CreationFailed,
    Taken,
    Reclaimed,
    RecoveryFailed,
    Unknown,
}
impl Receipt {
    fn record(&self, outcome: Outcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = outcome;
    }
}
#[derive(Default)]
struct Receipt {
    outcome: Mutex<Outcome>,
    error: Mutex<Option<PlatformError>>,
}
pub struct Ticket {
    pool: Arc<Pool>,
    id: u64,
    receipt: Arc<Receipt>,
}
impl Ticket {
    pub fn cancel(&self) {
        let mut s = self.pool.lock();
        s.cancel(self.id);
        self.pool.signal(&mut s);
    }
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        *self
            .receipt
            .outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// 只在实际领取时转移关闭责任。
    pub fn take_ready(&mut self) -> Option<Result<SpawnedManagedProcess, super::LaunchFault>> {
        let mut s = self.pool.lock();
        if let Some(err) = self
            .receipt
            .error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            return Some(Err(err.into()));
        }
        let Some(e) = s.entries.get(&self.id) else {
            return Some(Err(super::LaunchFault::ScopeClosed));
        };
        if e.cancelled || e.scope.closed.load(Ordering::Acquire) {
            return Some(Err(super::LaunchFault::ScopeClosed));
        }
        if !matches!(e.phase, Phase::Ready(_)) {
            return None;
        }
        let entry = s.entries.remove(&self.id)?;
        self.pool.signal(&mut s);
        if let Phase::Ready(proc) = entry.phase {
            self.receipt.record(Outcome::Taken);
            Some(Ok(proc))
        } else {
            None
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.pool.lock();
        s.cancel(self.id);
        self.pool.signal(&mut s);
    }
}

/// # Errors
/// 监督线程初始化失败时返回不可用。
pub fn wait_for_change(version: u64) -> Result<u64, Admission> {
    let pool = supervisor()?;
    let mut s = pool.lock();
    while s.version == version {
        s = pool.wait(s);
    }
    Ok(s.version)
}
fn supervisor() -> Result<&'static Arc<Pool>, Admission> {
    POOL.get_or_init(|| Pool::start(None))
        .as_ref()
        .map_err(|e| *e)
}

/// 与实例锁同寿命的同步操作责任，只有最终执行者释放。
pub struct ResourceLease(Arc<ManagedProcessRegistry>);
impl Drop for ResourceLease {
    fn drop(&mut self) {
        self.0.resources.fetch_sub(1, Ordering::SeqCst);
    }
}
impl ManagedProcessRegistry {
    #[must_use]
    pub fn reserve_resource(self: &Arc<Self>) -> Option<ResourceLease> {
        self.resources.fetch_add(1, Ordering::SeqCst);
        let lease = ResourceLease(Arc::clone(self));
        (!self.closed.load(Ordering::SeqCst)).then_some(lease)
    }
    /// # Errors
    /// 未受理时同时交还请求和原因，调用方仅可重投仍有效的未受理请求。
    pub fn submit(
        self: &Arc<Self>,
        spec: ManagedProcessSpec,
    ) -> Result<Ticket, (Admission, Box<ManagedProcessSpec>)> {
        self.submit_work(Work {
            id: 0,
            spec,
            #[cfg(any(test, feature = "test-support"))]
            hook: None,
        })
    }
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn submit_instrumented(
        self: &Arc<Self>,
        spec: ManagedProcessSpec,
        hook: Box<dyn FnOnce() + Send>,
    ) -> Result<Ticket, (Admission, Box<ManagedProcessSpec>)> {
        self.submit_work(Work {
            id: 0,
            spec,
            hook: Some(hook),
        })
    }
    fn submit_work(
        self: &Arc<Self>,
        mut work: Work,
    ) -> Result<Ticket, (Admission, Box<ManagedProcessSpec>)> {
        let pool = match supervisor() {
            Ok(pool) => pool,
            Err(e) => return Err((e, Box::new(work.spec))),
        };
        let mut s = pool.lock();
        if let Some(reason) = s.admission(self) {
            return Err((reason, Box::new(work.spec)));
        }
        let Some(id) = s.next.checked_add(1) else {
            return Err((Admission::Unavailable, Box::new(work.spec)));
        };
        s.next = id;
        s.starts += 1;
        work.id = id;
        let receipt = Arc::new(Receipt::default());
        s.entries.insert(
            id,
            Entry {
                scope: Arc::clone(self),
                retrying: false,
                cancelled: false,
                phase: Phase::Queued,
                receipt: Arc::clone(&receipt),
            },
        );
        s.queue.push_back(work);
        pool.signal(&mut s);
        Ok(Ticket {
            pool: Arc::clone(pool),
            id,
            receipt,
        })
    }
    pub fn close_scope(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            self.wake_recovery();
        }
        if let Some(Ok(pool)) = POOL.get() {
            let mut s = pool.lock();
            let ids: Vec<_> = s
                .entries
                .iter()
                .filter(|(_, e)| std::ptr::eq(self, e.scope.as_ref()))
                .map(|(&id, _)| id)
                .collect();
            for id in ids {
                s.cancel(id);
            }
            pool.signal(&mut s);
        }
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut out = Snapshot {
            creating: self.synchronous.load(Ordering::SeqCst),
            ..Snapshot::default()
        };
        if self.closed.load(Ordering::Acquire) {
            out.recovery_stopping = self.recovering.load(Ordering::SeqCst);
            out.blocked = Some(Admission::Closed);
        }
        {
            let pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            out.resources = self.resources.load(Ordering::SeqCst);
            out.pending = self
                .progress
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)[0];
            out.pending.remaining = pending.len() + out.pending.active;
            for group in pending.iter() {
                if group.state == ReapState::Unconfirmed {
                    out.unknown += 1;
                } else {
                    out.failed += 1;
                }
            }
        }
        if let Some(Ok(pool)) = POOL.get() {
            let s = pool.lock();
            out.retired = self
                .progress
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)[1];
            out.retired.remaining = out.retired.active;
            out.blocked = s.admission(self);
            for e in s
                .entries
                .values()
                .filter(|e| std::ptr::eq(self, e.scope.as_ref()))
            {
                if matches!(e.phase, Phase::Failed(_)) {
                    out.retired.remaining += 1;
                }
                match &e.phase {
                    Phase::Queued => out.queued += 1,
                    Phase::Creating => out.creating += 1,
                    Phase::Delivering => out.delivering += 1,
                    Phase::Ready(_) => out.ready += 1,
                    Phase::Retire(_) | Phase::Retiring => out.retiring += 1,
                    Phase::Failed(p) if p.group.reap_state() == ReapState::Unconfirmed => {
                        out.unknown += 1;
                    }
                    Phase::Failed(_) => out.failed += 1,
                }
            }
        }
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(windows)]
        {
            out.registered = inner.jobs.len();
        }
        #[cfg(unix)]
        {
            out.registered = inner.pgids.len();
        }
        out
    }
    pub fn retry_retired(&self, limit: usize) {
        if let Some(Ok(pool)) = POOL.get() {
            let mut s = pool.lock();
            let cursor = self.cursor.load(Ordering::Relaxed);
            let mut ids:Vec<_>=s.entries.iter().filter(|(_,e)|std::ptr::eq(self,e.scope.as_ref()) &&
                matches!(&e.phase,Phase::Failed(p) if p.group.reap_state()==ReapState::Failed)).map(|(&id,_)|id).collect();
            ids.sort_unstable_by_key(|id| id.wrapping_sub(cursor));
            for id in ids.into_iter().take(limit) {
                let Some(e) = s.entries.get_mut(&id) else {
                    continue;
                };
                if let Phase::Failed(p) = std::mem::replace(&mut e.phase, Phase::Retiring) {
                    self.cursor.store(id.wrapping_add(1), Ordering::Relaxed);
                    self.begin_retry(1);
                    e.retrying = true;
                    e.receipt.record(Outcome::Pending);
                    e.phase = Phase::Retire(p);
                }
            }
            pool.signal(&mut s);
        }
    }
}
impl Snapshot {
    #[must_use]
    pub fn drained(self) -> bool {
        usize::from(self.recovery_stopping)
            + self.queued
            + self.creating
            + self.delivering
            + self.ready
            + self.retiring
            + self.failed
            + self.unknown
            + self.resources
            + self.registered
            == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_reaper_retains_ticket_until_explicit_retry() {
        let scope = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let ticket = scope.submit(spec).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while scope.snapshot().ready != 1 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        {
            let mut state = ticket.pool.lock();
            let Phase::Ready(process) = &mut state.entries.get_mut(&ticket.id).unwrap().phase
            else {
                panic!("not ready")
            };
            process.group.fail_termination = true;
        }
        ticket.cancel();
        while ticket.outcome() == Outcome::Pending {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(ticket.outcome(), Outcome::RecoveryFailed);
        assert_eq!(scope.snapshot().failed, 1);
        assert!(!scope.snapshot().drained());
        {
            let mut state = ticket.pool.lock();
            let Phase::Failed(process) = &mut state.entries.get_mut(&ticket.id).unwrap().phase
            else {
                panic!("not retained")
            };
            process.group.fail_termination = false;
        }
        scope.retry_retired(HANDOFF);
        while !scope.snapshot().drained() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(ticket.outcome(), Outcome::Reclaimed);
    }
    #[test]
    #[ignore = "PLAT-104 独占进程级池，单独执行"]
    fn plat_104_all_handoffs_failed_then_scoped_retry() {
        let a = ManagedProcessRegistry::new();
        let b = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args.push("--list".into());
        let until = |condition: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while !condition() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut tickets = Vec::new();
        for scope in [&a, &b] {
            tickets.extend((0..64).map(|_| scope.submit(spec.clone()).unwrap()));
            until(&|| scope.snapshot().ready == 64);
        }
        {
            let mut state = tickets[0].pool.lock();
            for ticket in &tickets {
                let Phase::Ready(p) = &mut state.entries.get_mut(&ticket.id).unwrap().phase else {
                    panic!("expected ready")
                };
                p.group.fail_termination = true;
            }
        }
        for ticket in &tickets {
            ticket.cancel();
        }
        until(&|| a.snapshot().failed == 64 && b.snapshot().failed == 64);
        assert!(
            tickets
                .iter()
                .all(|t| t.outcome() == Outcome::RecoveryFailed)
        );
        assert!(matches!(
            a.submit(spec.clone()),
            Err((Admission::RecoveryFault, _))
        ));
        {
            let mut state = tickets[0].pool.lock();
            for ticket in &tickets {
                let Phase::Failed(p) = &mut state.entries.get_mut(&ticket.id).unwrap().phase else {
                    panic!("lost failure")
                };
                p.group.fail_termination = false;
            }
        }
        a.retry_retired(HANDOFF);
        until(&|| a.snapshot().drained());
        assert_eq!(b.snapshot().failed, 64);
        let next = a.submit(spec).unwrap();
        next.cancel();
        b.retry_retired(HANDOFF);
        until(&|| a.snapshot().drained() && b.snapshot().drained());
        assert!(tickets.iter().all(|t| t.outcome() == Outcome::Reclaimed));
    }

    #[test]
    fn partial_start_joins_workers() {
        for i in 0..5 {
            let pool = OnceLock::new();
            {
                let barrier = std::sync::Barrier::new(4);
                std::thread::scope(|workers| {
                    for _ in 0..4 {
                        workers.spawn(|| {
                            barrier.wait();
                            assert!(matches!(
                                pool.get_or_init(|| Pool::start(Some(i))),
                                Err(Admission::Unavailable)
                            ));
                        });
                    }
                });
            }
        }
    }
}
