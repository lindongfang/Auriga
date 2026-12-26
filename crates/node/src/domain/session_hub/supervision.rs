//! 根会话监督表。临界区仅改变内存所有权，端口读取和邮箱交互由持有者在锁外推进。

use std::collections::{HashSet, VecDeque};
use std::sync::{MutexGuard, Weak};

use tokio::sync::{Mutex as AsyncMutex, Notify};

use super::{
    ActorContext, Arc, BTreeMap, CancellationToken, ContractErrorCategory, HarnessCapabilities,
    HarnessNativeLifecycle, HashMap, Mutex, NoopSnapshotReadSource, Ordering, ReclaimState,
    ReclaimTrigger, STORE_BRIDGE_TIMEOUT, SessionActorHandle, SessionConfigSnapshot,
    SessionEventSequencer, SessionHub, SessionLiveSummary, SessionRecord, SnapshotRecoveryState,
    TimelineGeneration, mpsc, watch,
};
use crate::ports::harness::BoxFuture;
use crate::ports::snapshot::SnapshotReadSource;

type ActorResult = Result<SessionActorHandle, ContractErrorCategory>;
type Summaries = Mutex<HashMap<String, (u64, SessionLiveSummary)>>;

#[derive(Default)]
pub(super) struct Supervisor(Mutex<Registry>);

#[derive(Default)]
struct Registry {
    roots: HashMap<String, Root>,
    hot: HashMap<String, HotQueue>,
    deleting: HashMap<String, Deletion>,
    config_updates: HashMap<String, Weak<ConfigUpdate>>,
    cleaning: HashSet<String>,
    bindings: HashMap<String, usize>,
    stopped: bool,
    #[cfg(test)]
    reclaim_checks: Option<(String, watch::Sender<usize>)>,
    #[cfg(test)]
    publish_gate: Option<(
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    )>,
    #[cfg(test)]
    unload_gate: Option<(
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<()>,
    )>,
}

enum Root {
    Loading(Loading),
    Live(SessionActorHandle),
    Closing(Arc<Closing>),
}

struct Loading {
    instance: u64,
    path: Option<String>,
    // 工作区查询返回前，守卫可能已登记又释放。只保留与该次查询重叠的路径。
    overlapping_cleanup: HashSet<String>,
    invalidated: CancellationToken,
    owner: Owner,
}

enum Owner {
    Creator {
        revoked: bool,
        clear_config: bool,
    },
    Readers {
        count: usize,
        work: Arc<AsyncMutex<Work>>,
        attaching: Option<watch::Sender<()>>,
    },
}

// 等待者只借用同一 Future。取消当前请求会交还轮询权，不会重新查库。
enum Work {
    Preparing(BoxFuture<'static, Result<Prepared, ContractErrorCategory>>),
    Complete(Result<(), ContractErrorCategory>),
}

pub(super) struct Prepared {
    pub(super) record: SessionRecord,
    pub(super) workspace_path: String,
    pub(super) sequencer: SessionEventSequencer,
    pub(super) initial_gen: TimelineGeneration,
    pub(super) resumed_next_turn: u32,
    pub(super) capabilities: HarnessCapabilities,
    pub(super) native_lifecycle: HarnessNativeLifecycle,
    pub(super) turn_anchors: BTreeMap<u32, String>,
}

pub(super) struct Reservation {
    supervisor: Arc<Supervisor>,
    sid: String,
    instance: u64,
    invalidated: CancellationToken,
    attaching: AttachGuard,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut registry = self.supervisor.lock();
        let Some(Root::Loading(slot)) = registry.roots.get_mut(&self.sid) else {
            return;
        };
        if slot.instance != self.instance {
            return;
        }
        if let Owner::Readers { count, .. } = &mut slot.owner {
            // 发布时按两种等待者的数量判断是否仅有订阅，取消也须在同一把锁下同步扣减。
            drop(self.attaching.take());
            *count -= 1;
            if *count != 0 {
                return;
            }
        }
        let removed = registry.roots.remove(&self.sid);
        drop(registry);
        // Future 析构也可能涉及端口，不能在监督锁内执行。
        drop(removed);
    }
}

// 同根配置写入从读归档状态前到邮箱执行时共享身份。归档摘掉弱引用，
// 使尚未执行的旧请求失效，包括跨恢复和邮箱关闭后重试的请求。
pub(super) struct ConfigUpdate {
    supervisor: Weak<Supervisor>,
    sid: String,
}

impl ConfigUpdate {
    fn matches(&self, table: &Registry) -> bool {
        table
            .config_updates
            .get(&self.sid)
            .is_some_and(|current| std::ptr::eq(current.as_ptr(), self))
    }

    pub(super) fn is_current(&self) -> bool {
        self.supervisor
            .upgrade()
            .is_some_and(|supervisor| self.matches(&supervisor.lock()))
    }
}

impl Drop for ConfigUpdate {
    fn drop(&mut self) {
        if let Some(supervisor) = self.supervisor.upgrade() {
            let mut table = supervisor.lock();
            if self.matches(&table) {
                table.config_updates.remove(&self.sid);
            }
        }
    }
}

impl Supervisor {
    pub(super) fn begin_config_update(
        self: &Arc<Self>,
        sid: &str,
    ) -> Result<Arc<ConfigUpdate>, ContractErrorCategory> {
        let mut table = self.lock();
        table.check(sid)?;
        if let Some(update) = table.config_updates.get(sid).and_then(Weak::upgrade) {
            return Ok(update);
        }
        let update = Arc::new(ConfigUpdate {
            supervisor: Arc::downgrade(self),
            sid: sid.to_owned(),
        });
        table
            .config_updates
            .insert(sid.to_owned(), Arc::downgrade(&update));
        Ok(update)
    }

    fn lock(&self) -> MutexGuard<'_, Registry> {
        match self.0.lock() {
            Ok(registry) => registry,
            Err(poison) => {
                let mut registry = poison.into_inner();
                registry.stopped = true;
                registry
            }
        }
    }
}

impl Registry {
    fn check(&self, sid: &str) -> Result<(), ContractErrorCategory> {
        if self.stopped {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        if sid.trim().is_empty() || self.deleting.contains_key(sid) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(())
    }

    fn live(&self, sid: &str) -> Option<&SessionActorHandle> {
        match self.roots.get(sid) {
            Some(Root::Live(handle)) => Some(handle),
            _ => None,
        }
    }

    fn current(&self, ticket: &Reservation) -> ActorResult {
        self.check(&ticket.sid)?;
        self.live(&ticket.sid)
            .filter(|handle| {
                handle.actor_instance_id == ticket.instance
                    && !self.cleaning.contains(&handle.canonical_workspace_path)
                    && !handle.tx.is_closed()
            })
            .cloned()
            .ok_or(ContractErrorCategory::InvalidRequest)
    }

    fn validate(
        &self,
        sid: &str,
        instance: u64,
        path: &str,
    ) -> Result<&Owner, ContractErrorCategory> {
        self.check(sid)?;
        let Some(Root::Loading(slot)) = self.roots.get(sid) else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        if slot.instance != instance
            || matches!(slot.owner, Owner::Creator { revoked: true, .. })
            || slot.invalidated.is_cancelled()
            || self.cleaning.contains(path)
            || slot.overlapping_cleanup.contains(path)
            || slot.path.as_deref().is_some_and(|bound| bound != path)
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(&slot.owner)
    }

    fn invalidate(&mut self, sid: &str) -> Option<CancellationToken> {
        let Some(Root::Loading(slot)) = self.roots.get_mut(sid) else {
            return None;
        };
        let signal = slot.invalidated.clone();
        // 写库后可能还需补偿。创建者保持排他权直到守卫析构。
        if let Owner::Creator { revoked, .. } = &mut slot.owner {
            *revoked = true;
        } else {
            self.roots.remove(sid);
        }
        Some(signal)
    }

    fn invalidate_workspace(&mut self, path: &str) -> Vec<CancellationToken> {
        let mut affected = Vec::new();
        for (sid, root) in &mut self.roots {
            if let Root::Loading(slot) = root {
                match slot.path.as_deref() {
                    Some(bound) if bound == path => affected.push(sid.clone()),
                    None => {
                        slot.overlapping_cleanup.insert(path.to_owned());
                    }
                    Some(_) => {}
                }
            }
        }
        affected
            .iter()
            .filter_map(|sid| self.invalidate(sid))
            .collect()
    }
}

#[derive(Default)]
struct Deletion {
    holders: usize,
    released: CancellationToken,
}

/// 会话级硬删除守卫。释放标记不使已经撤销的恢复重新生效。
pub struct DeletingSessionGuard {
    session_id: String,
    supervisor: Arc<Supervisor>,
}

impl Drop for DeletingSessionGuard {
    fn drop(&mut self) {
        let mut table = self.supervisor.lock();
        if let Some(deletion) = table.deleting.get_mut(&self.session_id) {
            deletion.holders -= 1;
            if deletion.holders == 0 {
                deletion.released.cancel();
                table.deleting.remove(&self.session_id);
            }
        }
    }
}

// 持有至阻塞写库实际结束，异步调用方超时或断开不会撤销保护。
pub(super) struct BindingGuard {
    supervisor: Arc<Supervisor>,
    path: String,
}
impl Drop for BindingGuard {
    fn drop(&mut self) {
        let mut table = self.supervisor.lock();
        if let Some(count) = table.bindings.get_mut(&self.path) {
            *count -= 1;
            if *count == 0 {
                table.bindings.remove(&self.path);
            }
        }
    }
}

/// 规范化工作区路径的排他清理守卫。
pub struct WorkspaceCleaningGuard {
    path: String,
    supervisor: Arc<Supervisor>,
}

impl Drop for WorkspaceCleaningGuard {
    fn drop(&mut self) {
        self.supervisor.lock().cleaning.remove(&self.path);
    }
}

#[derive(Clone, Copy)]
enum CloseMode {
    Shutdown,
    Delete,
    AlreadyClosing,
}

struct Closing {
    handle: SessionActorHandle,
    // 即使发起卸载者在发送命令前取消，恢复、清理或停机仍可接续关闭。
    work: AsyncMutex<Option<BoxFuture<'static, ()>>>,
}

impl Registry {
    fn remove_hot(
        hot: &mut HashMap<String, HotQueue>,
        harness_id: &str,
        matches: impl Fn(&HotEntry) -> bool,
    ) {
        let Some(queue) = hot.get_mut(harness_id) else {
            return;
        };
        if let Some(index) = queue.entries.iter().position(matches) {
            queue.entries.remove(index);
            if queue.entries.is_empty() {
                hot.remove(harness_id);
            } else {
                queue.notify_oldest();
            }
        }
    }

    fn close(&mut self, sid: &str, mode: CloseMode) -> Option<Arc<Closing>> {
        let root = self.roots.get_mut(sid)?;
        match root {
            Root::Closing(exit) => Some(Arc::clone(exit)),
            Root::Loading(_) => None,
            Root::Live(handle) => {
                // 标记退出时即归还名额，但关闭结束前仍禁止同根重建。
                Self::remove_hot(&mut self.hot, &handle.harness_id, |entry| entry.sid == sid);
                let target = handle.clone();
                let exit = Arc::new(Closing {
                    handle: handle.clone(),
                    work: AsyncMutex::new(Some(Box::pin(async move {
                        match mode {
                            CloseMode::Delete => target.delete_shutdown().await,
                            CloseMode::Shutdown => target.shutdown().await,
                            CloseMode::AlreadyClosing => target.wait_exit().await,
                        }
                    }))),
                });
                *root = Root::Closing(Arc::clone(&exit));
                Some(exit)
            }
        }
    }

    fn drain(&mut self, workspace: Option<&str>, mode: CloseMode) -> Vec<(String, Arc<Closing>)> {
        let ids: Vec<_> = self
            .roots
            .iter()
            .filter_map(|(sid, root)| {
                let handle = match root {
                    Root::Live(handle) => handle,
                    Root::Closing(exit) => &exit.handle,
                    Root::Loading(_) => return None,
                };
                workspace
                    .is_none_or(|ws| ws == handle.canonical_workspace_path)
                    .then(|| sid.clone())
            })
            .collect();
        ids.into_iter()
            .filter_map(|sid| self.close(&sid, mode).map(|exit| (sid, exit)))
            .collect()
    }
}

impl Supervisor {
    async fn finish(&self, sid: &str, exit: &Arc<Closing>, summaries: &Summaries) {
        {
            let mut work = exit.work.lock().await;
            if let Some(close) = work.as_mut() {
                close.await;
                *work = None;
            }
        }
        self.remove_closed(sid, exit, summaries);
    }

    fn remove_closed(&self, sid: &str, exit: &Arc<Closing>, summaries: &Summaries) {
        let mut table = self.lock();
        if !matches!(table.roots.get(sid), Some(Root::Closing(current)) if Arc::ptr_eq(current,exit))
        {
            return;
        }
        let handle = &exit.handle;
        table.roots.remove(sid);
        if let Ok(mut live) = summaries.lock()
            && live
                .get(sid)
                .is_some_and(|(id, _)| *id == handle.actor_instance_id)
        {
            live.remove(sid);
        }
    }
}

impl SessionHub {
    async fn finish_exit(&self, sid: &str, exit: &Arc<Closing>) {
        self.supervisor
            .finish(sid, exit, &self.live_summaries)
            .await;
    }

    /// 清除已归档会话的显式覆写，不关闭活动订阅。
    pub async fn clear_archived_session_runtime(&self, session_id: &str) {
        {
            let mut table = self.supervisor.lock();
            table.config_updates.remove(session_id);
            if let Some(Root::Loading(Loading {
                owner: Owner::Creator { clear_config, .. },
                ..
            })) = table.roots.get_mut(session_id)
            {
                *clear_config = true;
            }
        }
        let mut cleared = None;
        loop {
            let action = {
                let table = self.supervisor.lock();
                match table.roots.get(session_id) {
                    Some(Root::Live(handle)) if Some(handle.actor_instance_id) != cleared => {
                        Ok(handle.clone())
                    }
                    Some(Root::Closing(exit)) => Err(Arc::clone(exit)),
                    _ => {
                        if let Ok(mut configs) = self.session_configs.lock() {
                            configs.remove(session_id);
                        }
                        break;
                    }
                }
            };
            match action {
                Ok(handle) => {
                    // 等待在途配置更新的写回，再复核实例并移除缓存。
                    handle.clear_retained_config_overrides().await;
                    cleared = Some(handle.actor_instance_id);
                }
                Err(exit) => self.finish_exit(session_id, &exit).await,
            }
        }
        self.clear_session_attention(session_id);
    }

    /// 已就绪的执行体数量，不含恢复、创建或退出中的根。
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)] // 保留现有异步接口。
    pub async fn active_session_count(&self) -> u32 {
        let table = self.supervisor.lock();
        u32::try_from(
            table
                .roots
                .values()
                .filter(|root| matches!(root, Root::Live(_)))
                .count(),
        )
        .unwrap_or(u32::MAX)
    }

    /// 注册硬删除守卫并使同根旧恢复失效。
    ///
    /// # Errors
    /// 标识为空或已在删除时返回无效请求。
    pub fn begin_deleting_session(
        &self,
        session_id: &str,
    ) -> Result<DeletingSessionGuard, ContractErrorCategory> {
        self.guard_deletion(session_id, false)
    }

    // 只有创建失败的补偿可与触发失效的外部硬删重叠。两者都结束后才恢复准入。
    pub(super) fn guard_deletion(
        &self,
        session_id: &str,
        rollback: bool,
    ) -> Result<DeletingSessionGuard, ContractErrorCategory> {
        let cancel = {
            let mut table = self.supervisor.lock();
            if session_id.trim().is_empty()
                || (!rollback && table.deleting.contains_key(session_id))
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            table
                .deleting
                .entry(session_id.to_owned())
                .or_default()
                .holders += 1;
            table.config_updates.remove(session_id);
            table.invalidate(session_id)
        };
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
        Ok(DeletingSessionGuard {
            session_id: session_id.to_owned(),
            supervisor: Arc::clone(&self.supervisor),
        })
    }

    pub(crate) fn is_deleting_session(
        &self,
        session_id: &str,
    ) -> Result<bool, ContractErrorCategory> {
        let table = self.supervisor.lock();
        if table.stopped {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        Ok(table.deleting.contains_key(session_id))
    }

    pub(super) fn begin_binding(&self, path: &str) -> Result<BindingGuard, ContractErrorCategory> {
        {
            let mut table = self.supervisor.lock();
            if table.stopped || table.cleaning.contains(path) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            *table.bindings.entry(path.to_owned()).or_default() += 1;
        }
        let guard = BindingGuard {
            supervisor: Arc::clone(&self.supervisor),
            path: path.to_owned(),
        };
        // 规范化与获得保护之间若已完成清理，不能再以过期路径写库。
        if self.canonicalize_workspace(path)? != path {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(guard)
    }

    /// 在工作区清理开始时撤销匹配的预留。
    ///
    /// # Errors
    /// 路径为空或已在清理时返回无效请求。
    pub fn begin_cleaning_workspace(
        &self,
        canonical_workspace_path: &str,
    ) -> Result<WorkspaceCleaningGuard, ContractErrorCategory> {
        let path = canonical_workspace_path.to_owned();
        let signals = {
            let mut table = self.supervisor.lock();
            if path.trim().is_empty()
                || table.bindings.contains_key(&path)
                || !table.cleaning.insert(path.clone())
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            table.invalidate_workspace(&path)
        };
        for signal in signals {
            signal.cancel();
        }
        Ok(WorkspaceCleaningGuard {
            path,
            supervisor: Arc::clone(&self.supervisor),
        })
    }

    /// 查询规范化路径是否在清理窗口内。
    ///
    /// # Errors
    /// 监督表不可用时返回内部不可用。
    pub fn is_cleaning_workspace(
        &self,
        canonical_workspace_path: &str,
    ) -> Result<bool, ContractErrorCategory> {
        let table = self.supervisor.lock();
        if table.stopped {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        Ok(table.cleaning.contains(canonical_workspace_path))
    }

    /// 排空目标工作区的执行体，含正在退出的实例。
    pub async fn shutdown_actors_for_workspace(&self, path: &str) -> usize {
        let (signals, exits) = {
            let mut table = self.supervisor.lock();
            (
                table.invalidate_workspace(path),
                table.drain(Some(path), CloseMode::Shutdown),
            )
        };
        for signal in signals {
            signal.cancel();
        }
        for (sid, exit) in &exits {
            self.finish_exit(sid, exit).await;
        }
        if !exits.is_empty() {
            self.notify_watch_updated();
        }
        exits.len()
    }

    fn stop_root(&self, sid: &str, mode: CloseMode) -> Option<Arc<Closing>> {
        let (signal, exit) = {
            let mut table = self.supervisor.lock();
            (table.invalidate(sid), table.close(sid, mode))
        };
        if let Some(signal) = signal {
            signal.cancel();
        }
        exit
    }

    /// 先发送删除终态并关闭订阅，随后等待受管进程退出。
    pub async fn delete_active_session(&self, session_id: &str) {
        if let Some(exit) = self.stop_root(session_id, CloseMode::Delete) {
            self.finish_exit(session_id, &exit).await;
        }
        let table = self.supervisor.lock();
        if table.live(session_id).is_none() {
            if let Ok(mut summaries) = self.live_summaries.lock() {
                summaries.remove(session_id);
            }
            if let Ok(mut configs) = self.session_configs.lock() {
                configs.remove(session_id);
            }
        }
        drop(table);
        self.notify_watch_updated();
    }

    /// 显式卸载。先撤销在途恢复，旧执行体刷出干净水位后才允许同根重建。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn unload_session(&self, session_id: &str) {
        if let Some(exit) = self.stop_root(session_id, CloseMode::Shutdown) {
            #[cfg(test)]
            {
                let gate = self.supervisor.lock().unload_gate.take();
                if let Some((arrived, release)) = gate {
                    let _ = arrived.send(());
                    let _ = release.await;
                }
            }
            self.finish_exit(session_id, &exit).await;
        }
        self.notify_watch_updated();
    }

    /// 永久关闭准入，唤醒所有等待者，并等待已发布和退出中的执行体。
    pub async fn shutdown_all(&self) {
        let (signals, exits) = {
            let mut table = self.supervisor.lock();
            table.stopped = true;
            let ids: Vec<_> = table.roots.keys().cloned().collect();
            let signals: Vec<_> = ids.iter().filter_map(|sid| table.invalidate(sid)).collect();
            // 活跃根由下方全局 `shutdown_token.cancel()` 统一驱动停机，此处不再重复投递
            // `ActorCommand::Shutdown`，避免与取消退出路径形成额外邮箱竞态；已在关闭中的根仍复用原合流任务。
            (signals, table.drain(None, CloseMode::AlreadyClosing))
        };
        for signal in signals {
            signal.cancel();
        }
        self.shutdown_token.cancel();
        for (sid, exit) in exits {
            self.finish_exit(&sid, &exit).await;
        }
        if let Ok(mut summaries) = self.live_summaries.lock() {
            summaries.clear();
        }
        if let Ok(mut configs) = self.session_configs.lock() {
            configs.clear();
        }
        self.notify_watch_updated();
    }
}

// 在监督锁内取得本实例的挂接凭据，跨过共享恢复与邮箱排队，取消即释放。
// 旧根的等待者不能阻止同名新根退出。
type AttachGuard = Option<watch::Receiver<()>>;

enum Lookup {
    Ready(SessionActorHandle, AttachGuard),
    WaitForExit(Arc<Closing>),
    Recover(Reservation, Arc<AsyncMutex<Work>>),
}

impl SessionHub {
    fn reserve(&self, sid: &str) -> Reservation {
        Reservation {
            supervisor: Arc::clone(&self.supervisor),
            sid: sid.to_owned(),
            instance: self.next_actor_instance_id.fetch_add(1, Ordering::Relaxed),
            invalidated: CancellationToken::new(),
            attaching: None,
        }
    }

    pub(super) fn reserve_creation(
        &self,
        sid: &str,
        path: &str,
    ) -> Result<Reservation, ContractErrorCategory> {
        let mut table = self.supervisor.lock();
        table.check(sid)?;
        if table.cleaning.contains(path) || table.roots.contains_key(sid) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let reservation = self.reserve(sid);
        table.roots.insert(
            sid.to_owned(),
            Root::Loading(Loading {
                instance: reservation.instance,
                path: Some(path.to_owned()),
                overlapping_cleanup: HashSet::new(),
                invalidated: reservation.invalidated.clone(),
                owner: Owner::Creator {
                    revoked: false,
                    clear_config: false,
                },
            }),
        );
        Ok(reservation)
    }

    fn lookup(&self, sid: &str, subscriber: bool) -> Result<Lookup, ContractErrorCategory> {
        let mut table = self.supervisor.lock();
        table.check(sid)?;
        if let Some(handle) = table.live(sid) {
            if table.cleaning.contains(&handle.canonical_workspace_path) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            if handle.tx.is_closed() {
                return table
                    .close(sid, CloseMode::AlreadyClosing)
                    .map(Lookup::WaitForExit)
                    .ok_or(ContractErrorCategory::InternalUnavailable);
            }
            return Ok(Lookup::Ready(
                handle.clone(),
                handle
                    .attaching
                    .as_ref()
                    .filter(|_| subscriber)
                    .map(watch::Sender::subscribe),
            ));
        }
        if let Some(Root::Closing(exit)) = table.roots.get(sid) {
            return Ok(Lookup::WaitForExit(Arc::clone(exit)));
        }
        if let Some(Root::Loading(slot)) = table.roots.get_mut(sid) {
            let Owner::Readers {
                count,
                work,
                attaching,
            } = &mut slot.owner
            else {
                return Err(ContractErrorCategory::InvalidRequest);
            };
            *count += 1;
            return Ok(Lookup::Recover(
                Reservation {
                    supervisor: Arc::clone(&self.supervisor),
                    sid: sid.to_owned(),
                    instance: slot.instance,
                    invalidated: slot.invalidated.clone(),
                    attaching: subscriber.then(|| {
                        attaching
                            .get_or_insert_with(|| watch::channel(()).0)
                            .subscribe()
                    }),
                },
                Arc::clone(work),
            ));
        }
        let mut reservation = self.reserve(sid);
        let work = Arc::new(AsyncMutex::new(Work::Preparing(
            self.prepare(&reservation, None),
        )));
        let overlapping_cleanup = table.cleaning.clone();
        let (attaching, guard) = subscriber.then(|| watch::channel(())).unzip();
        table.roots.insert(
            sid.to_owned(),
            Root::Loading(Loading {
                instance: reservation.instance,
                path: None,
                overlapping_cleanup,
                invalidated: reservation.invalidated.clone(),
                owner: Owner::Readers {
                    count: 1,
                    work: Arc::clone(&work),
                    attaching,
                },
            }),
        );
        reservation.attaching = guard;
        Ok(Lookup::Recover(reservation, work))
    }

    fn prepare(
        &self,
        reservation: &Reservation,
        created: Option<(SessionRecord, String)>,
    ) -> BoxFuture<'static, Result<Prepared, ContractErrorCategory>> {
        let supervisor = Arc::downgrade(&self.supervisor);
        let instance = reservation.instance;
        let sid = reservation.sid.clone();
        let store = Arc::clone(&self.control_store);
        let recovery_src = Arc::clone(&self.snapshot_recovery);
        let allocator = Arc::clone(&self.allocator);
        let harness = Arc::clone(&self.harness_port);
        let snapshot_read: Arc<dyn SnapshotReadSource> = self.snapshot_read.read().map_or_else(
            |_| Arc::new(NoopSnapshotReadSource) as Arc<dyn SnapshotReadSource>,
            |g| Arc::clone(&*g),
        );

        Box::pin(async move {
            let (record, workspace_path) = if let Some(pair) = created {
                pair
            } else {
                let bridge = tokio::task::spawn_blocking(
                    move || -> Result<Option<(SessionRecord, String)>, ContractErrorCategory> {
                        let session = store
                            .get_session(&sid)
                            .map_err(|err| ContractErrorCategory::from(&err))?;
                        let Some(session) = session else {
                            return Ok(None);
                        };
                        let ws = store
                            .get_workspace(&session.workspace_id)
                            .map_err(|err| ContractErrorCategory::from(&err))?
                            .ok_or(ContractErrorCategory::InternalUnavailable)?;
                        Ok(Some((session, ws.canonical_path)))
                    },
                );
                let loaded = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
                    .await
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

                let Some((record, workspace_path)) = loaded else {
                    return Err(ContractErrorCategory::InvalidRequest);
                };

                {
                    let supervisor = supervisor
                        .upgrade()
                        .ok_or(ContractErrorCategory::InternalUnavailable)?;
                    let mut table = supervisor.lock();
                    table.validate(&record.session_id, instance, &workspace_path)?;
                    if let Some(Root::Loading(slot)) = table.roots.get_mut(&record.session_id) {
                        slot.path = Some(workspace_path.clone());
                        slot.overlapping_cleanup = HashSet::new();
                    }
                }
                (record, workspace_path)
            };
            let sid_for_recovery = record.session_id.clone();
            let recovery_state =
                tokio::task::spawn_blocking(move || recovery_src.recovery_state(&sid_for_recovery))
                    .await
                    .unwrap_or_else(|_| SnapshotRecoveryState::unavailable());

            let recovered = SessionEventSequencer::recover(recovery_state, &allocator)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let initial_gen = recovered.sequencer.generation();
            let resumed_next_turn = if recovered.resumed {
                recovery_state
                    .watermark
                    .map_or(0, |wm| wm.next_turn_index())
            } else {
                0
            };

            let capabilities = harness
                .session_capabilities(
                    &record.harness_id,
                    record
                        .native_session_id
                        .is_none()
                        .then_some(workspace_path.as_str()),
                )
                .await
                .capabilities;
            let native_lifecycle = harness.native_lifecycle(&record.harness_id).await;
            let sid_anchors = record.session_id.clone();
            let loaded_anchors = tokio::time::timeout(
                STORE_BRIDGE_TIMEOUT,
                tokio::task::spawn_blocking(move || {
                    snapshot_read.list_turn_anchors(&sid_anchors, initial_gen)
                }),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(Result::ok)
            .unwrap_or_default();
            let turn_anchors: BTreeMap<u32, String> = loaded_anchors.into_iter().collect();

            Ok(Prepared {
                record,
                workspace_path,
                sequencer: recovered.sequencer,
                initial_gen,
                resumed_next_turn,
                capabilities,
                native_lifecycle,
                turn_anchors,
            })
        })
    }

    fn interrupted(&self) -> ContractErrorCategory {
        if self.supervisor.lock().stopped {
            ContractErrorCategory::InternalUnavailable
        } else {
            ContractErrorCategory::InvalidRequest
        }
    }

    fn publish(
        &self,
        reservation: &Reservation,
        prepared: Prepared,
        config: Option<SessionConfigSnapshot>,
    ) -> ActorResult {
        let mut table = self.supervisor.lock();
        let owner = table.validate(
            &reservation.sid,
            reservation.instance,
            &prepared.workspace_path,
        )?;
        if let Some(config) = config
            && matches!(
                owner,
                Owner::Creator {
                    clear_config: false,
                    ..
                }
            )
        {
            self.session_configs
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .insert(reservation.sid.clone(), config);
        }
        let attaching = match owner {
            // 以发布时仍在等待的请求为准。发起查库的调用方可能已经取消。
            Owner::Readers {
                count,
                attaching: Some(tx),
                ..
            } if prepared.native_lifecycle == HarnessNativeLifecycle::SharedServer
                && *count == tx.receiver_count() =>
            {
                Some(tx.clone())
            }
            _ => None,
        };
        let handle = self.spawn_actor(prepared, reservation.instance, attaching);
        table
            .roots
            .insert(reservation.sid.clone(), Root::Live(handle.clone()));
        Ok(handle)
    }

    pub(super) async fn initialize_created(
        &self,
        reservation: &Reservation,
        record: SessionRecord,
        path: String,
        config: Option<SessionConfigSnapshot>,
    ) -> Result<TimelineGeneration, ContractErrorCategory> {
        self.ensure_idle_coordinator_started();
        let prepared = tokio::select! {
            biased;
            () = reservation.invalidated.cancelled() => return Err(self.interrupted()),
            result = self.prepare(reservation,Some((record,path))) => result?,
        };
        let generation = prepared.initial_gen;
        self.publish(reservation, prepared, config)?;
        self.notify_watch_updated();
        #[cfg(test)]
        {
            let gate = self.supervisor.lock().publish_gate.take();
            if let Some((arrived, release)) = gate {
                let _ = arrived.send(());
                let _ = release.await;
            }
        }
        Ok(generation)
    }

    pub(super) async fn get_or_recover_actor(&self, session_id: &str) -> ActorResult {
        self.resolve_actor(session_id, false)
            .await
            .map(|(handle, _)| handle)
    }

    pub(super) async fn resolve_actor(
        &self,
        session_id: &str,
        subscriber: bool,
    ) -> Result<(SessionActorHandle, AttachGuard), ContractErrorCategory> {
        self.ensure_idle_coordinator_started();
        loop {
            match self.lookup(session_id, subscriber)? {
                Lookup::Ready(handle, guard) => return Ok((handle, guard)),
                Lookup::WaitForExit(exit) => self.finish_exit(session_id, &exit).await,
                Lookup::Recover(mut ticket, work) => {
                    let handle = self.recover(&ticket, &work).await?;
                    return Ok((handle, ticket.attaching.take()));
                }
            }
        }
    }

    async fn recover(&self, ticket: &Reservation, work: &AsyncMutex<Work>) -> ActorResult {
        let mut state = tokio::select! {
            biased;
            () = ticket.invalidated.cancelled() => return Err(self.interrupted()),
            guard = work.lock() => guard,
        };
        let result = match &mut *state {
            Work::Complete(result) => {
                (*result)?;
                return self.supervisor.lock().current(ticket);
            }
            Work::Preparing(future) => tokio::select! {
                biased;
                () = ticket.invalidated.cancelled() => return Err(self.interrupted()),
                prepared = future => prepared.and_then(|p| self.publish(ticket,p,None)),
            },
        };
        if result.is_err() {
            let mut table = self.supervisor.lock();
            if matches!(table.roots.get(&ticket.sid),Some(Root::Loading(slot)) if slot.instance == ticket.instance)
            {
                table.roots.remove(&ticket.sid);
            }
        }
        *state = Work::Complete(result.as_ref().map(|_| ()).map_err(|err| *err));
        drop(state);
        let handle = result?;
        self.notify_watch_updated();
        Ok(handle)
    }
}

#[cfg(test)]
impl SessionHub {
    pub(crate) fn recovery_waiters(&self, sid: &str) -> usize {
        match self.supervisor.lock().roots.get(sid) {
            Some(Root::Loading(Loading {
                owner: Owner::Readers { count, .. },
                ..
            })) => *count,
            _ => 0,
        }
    }
    pub(crate) fn active_instance(&self, sid: &str) -> Option<u64> {
        self.supervisor
            .lock()
            .live(sid)
            .map(|h| h.actor_instance_id)
    }
    pub(crate) fn lru_contains(&self, sid: &str) -> bool {
        self.supervisor
            .lock()
            .hot
            .values()
            .any(|queue| queue.entries.iter().any(|e| e.sid == sid))
    }

    pub(crate) fn hot_order(&self, harness_id: &str) -> Vec<String> {
        self.supervisor
            .lock()
            .hot
            .get(harness_id)
            .into_iter()
            .flat_map(|q| &q.entries)
            .map(|e| e.sid.clone())
            .collect()
    }

    pub(crate) fn observe_reclaim(&self, sid: &str) -> watch::Receiver<usize> {
        let (tx, rx) = watch::channel(0);
        self.supervisor.lock().reclaim_checks = Some((sid.to_owned(), tx));
        rx
    }

    pub(crate) fn pause_next_publish(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (arrived, observed) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        self.supervisor.lock().publish_gate = Some((arrived, wait));
        (observed, release)
    }

    pub(crate) fn pause_next_unload(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (arrived, observed) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        self.supervisor.lock().unload_gate = Some((arrived, wait));
        (observed, release)
    }
}

pub(super) async fn run_idle_coordinator(
    mut idle_rx: mpsc::Receiver<(String, u64)>,
    actors_weak: Weak<Supervisor>,
    cancel: CancellationToken,
) {
    loop {
        let (session_id, expected_actor_id) = tokio::select! {
            () = cancel.cancelled() => break,
            msg = idle_rx.recv() => match msg {
                Some(notice) => notice,
                None => break,
            }
        };
        let Some(actors) = actors_weak.upgrade() else {
            break;
        };
        let candidate = actors
            .lock()
            .live(&session_id)
            .filter(|h| h.actor_instance_id == expected_actor_id)
            .cloned();
        if let Some(handle) = candidate {
            handle.try_idle_shutdown().await;
        }
    }
}

// 每次原生句柄安装都有独立的通知对象。通知只唤醒所属执行体，
// 最终决定仍由它在处理完优先到达的请求和事件后按最新队列复核。
struct HotEntry {
    sid: String,
    signal: Arc<Notify>,
    idle: bool,
}

struct HotQueue {
    capacity: usize,
    entries: VecDeque<HotEntry>,
}

impl HotQueue {
    fn oldest(&self) -> Option<&HotEntry> {
        if self.entries.len() <= self.capacity {
            return None;
        }
        self.entries.iter().find(|entry| entry.idle)
    }

    fn notify_oldest(&self) {
        if let Some(target) = self.oldest() {
            target.signal.notify_one();
        }
    }
}

impl ActorContext {
    pub(super) fn register_hot(&mut self) {
        if self.native_lifecycle != HarnessNativeLifecycle::SharedServer {
            return;
        }
        self.attaching = None;
        let Some(owner) = self.supervisor.upgrade() else {
            return;
        };
        let mut table = owner.lock();
        let Some(Root::Live(handle)) = table.roots.get_mut(&self.session_id) else {
            return;
        };
        if handle.actor_instance_id != self.actor_instance_id {
            return;
        }
        handle.attaching = None;
        let queue = table
            .hot
            .entry(self.harness_id.clone())
            .or_insert_with(|| HotQueue {
                capacity: self.hot_capacity,
                entries: VecDeque::new(),
            });
        let signal = Arc::new(Notify::new());
        queue.entries.push_back(HotEntry {
            sid: self.session_id.clone(),
            signal: signal.clone(),
            idle: false,
        });
        self.hot_signal = Some(signal);
        queue.notify_oldest();
    }

    pub(super) fn release_hot(&mut self) {
        let (Some(signal), Some(owner)) = (self.hot_signal.take(), self.supervisor.upgrade())
        else {
            return;
        };
        Registry::remove_hot(&mut owner.lock().hot, &self.harness_id, |entry| {
            Arc::ptr_eq(&entry.signal, &signal)
        });
    }

    pub(super) fn update_hot(&self, activity: bool) {
        let Some(signal) = &self.hot_signal else {
            return;
        };
        let Some(owner) = self.supervisor.upgrade() else {
            return;
        };
        let mut table = owner.lock();
        let Some(queue) = table.hot.get_mut(&self.harness_id) else {
            return;
        };
        let Some(index) = queue
            .entries
            .iter()
            .position(|e| Arc::ptr_eq(&e.signal, signal))
        else {
            return;
        };
        let idle = self.is_idle_for_reclaim();
        if !activity && queue.entries[index].idle == idle {
            return;
        }
        queue.entries[index].idle = idle;
        if activity
            && index + 1 < queue.entries.len()
            && let Some(entry) = queue.entries.remove(index)
        {
            queue.entries.push_back(entry);
        }
        queue.notify_oldest();
    }

    // 在同一个短临界区内验证归属、确认超限并预留退出。任何等待都在锁外。
    pub(super) async fn reclaim_if_needed(&mut self, trigger: ReclaimTrigger) -> bool {
        if !self.is_idle_for_reclaim() {
            return false;
        }
        let Some(owner) = self.supervisor.upgrade() else {
            self.reclaim_state = ReclaimState::Closing;
            return false;
        };
        let exit = {
            let mut table = owner.lock();
            let sid = &self.session_id;
            #[cfg(test)]
            if let Some((target, checks)) = &table.reclaim_checks
                && target == sid
            {
                checks.send_modify(|count| *count += 1);
            }
            if table
                .live(sid)
                .is_none_or(|h| h.actor_instance_id != self.actor_instance_id)
            {
                // 外部已经预留退出，等待它的邮箱命令，不能反复等待已断开的接收端。
                self.reclaim_state = ReclaimState::Closing;
                return false;
            }
            if let Some(deleting) = table.deleting.get(sid) {
                self.reclaim_state = ReclaimState::Deleting(deleting.released.clone());
                return false;
            }
            if matches!(trigger, ReclaimTrigger::IdleTimeout) {
                if !self.can_idle_shutdown_now() {
                    return false;
                }
            } else if let Some(signal) = &self.hot_signal {
                if !table
                    .hot
                    .get(&self.harness_id)
                    .and_then(HotQueue::oldest)
                    .is_some_and(|oldest| Arc::ptr_eq(&oldest.signal, signal))
                {
                    return false;
                }
            } else if self
                .attaching
                .as_ref()
                .is_none_or(|guard| guard.receiver_count() != 0)
                || self.subscribers.values().any(|tx| !tx.is_closed())
            {
                return false;
            }
            table.close(sid, CloseMode::AlreadyClosing)
        };
        let Some(exit) = exit else { return false };
        self.handle_shutdown().await;
        owner.remove_closed(&self.session_id, &exit, &self.live_summaries);
        self.watch_tx.sessions_changed();
        true
    }
}

#[cfg(test)]
impl SessionHub {
    // 只替换一次测试请求的邮箱。命令重投和实际接手仍经过原来的执行体。
    pub(crate) async fn intercept_steer<F: std::future::Future>(
        &self,
        sid: &str,
        attempts: u8,
        forward: bool,
        request: F,
    ) -> F::Output {
        let replace = |sender| {
            let mut table = self.supervisor.lock();
            let Some(Root::Live(handle)) = table.roots.get_mut(sid) else {
                panic!("expected live session");
            };
            std::mem::replace(&mut handle.tx, sender)
        };
        let (tx, mut rx) = mpsc::channel(1);
        let original = replace(tx);
        let intercept = async {
            for step in 1..=attempts {
                let mut cmd = rx.recv().await.expect("steer request");
                let super::ActorCommand::Steer { reply, .. } = &mut cmd else {
                    panic!("expected steer");
                };
                if step == attempts {
                    drop(replace(original.clone()));
                }
                if forward {
                    let (tx, received) = tokio::sync::oneshot::channel();
                    let caller = std::mem::replace(reply, tx);
                    assert!(original.send(cmd).await.is_ok());
                    assert!(received.await.expect("actor replied").is_ok());
                    // 已经实际接手并成功追加。此时才让上游应答通道关闭。
                    drop(caller);
                } else {
                    drop(cmd);
                }
            }
        };
        let (result, ()) = tokio::join!(request, intercept);
        result
    }
}
