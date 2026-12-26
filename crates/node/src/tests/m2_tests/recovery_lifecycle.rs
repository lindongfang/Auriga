//! SESS-045、047、048：生产会话中枢的创建预留、卸载接续与停机。
mod hot_bindings;
mod read_only;

use super::m2_3_tests::M23MemorySnapshot;
use super::recovery_tests::{Barrier, ReadProbe, seed_root};
use super::*;
use crate::domain::session_hub::{
    CursorSubscription, DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY, SessionHub, SessionStreamEvent,
};
use crate::ports::harness::HarnessNativeLifecycle;
use crate::ports::snapshot::{SessionDirtyState, SnapshotWatermark};
use crate::ports::worktree::{WorktreeCreateRequest, WorktreePort, WorktreePrepared};
use ContractErrorCategory::{InternalUnavailable, InvalidRequest};
use tokio::task::JoinSet;
use tokio::time::timeout;

#[derive(Default)]
struct Snapshots {
    memory: Arc<M23MemorySnapshot>,
    reads: ReadProbe,
    seeded: Mutex<Option<SnapshotWatermark>>,
}

impl SnapshotRecoverySource for Snapshots {
    fn recovery_state(&self, sid: &str) -> SnapshotRecoveryState {
        let mut state = self.memory.recovery_state(sid);
        if let Some(watermark) = *self.seeded.lock().unwrap() {
            state.watermark = Some(watermark);
        }
        self.reads.read(sid);
        state
    }
}

enum NextCreate {
    PauseAssembly(oneshot::Sender<(SessionRecord, Barrier)>),
    InsertCompetitor(oneshot::Sender<SessionRecord>),
}

#[derive(Default)]
pub(super) struct LifecycleHooks {
    next: Mutex<Option<NextCreate>>,
    deletes: ReadProbe,
    snapshots: Arc<Snapshots>,
}

impl LifecycleHooks {
    fn pause_assembly(&self) -> oneshot::Receiver<(SessionRecord, Barrier)> {
        let (tx, rx) = oneshot::channel();
        *self.next.lock().unwrap() = Some(NextCreate::PauseAssembly(tx));
        rx
    }

    pub(super) fn create_session(
        &self,
        inner: &dyn ControlStore,
        record: SessionRecord,
    ) -> Result<SessionRecord, ControlStoreError> {
        let next = self.next.lock().unwrap().take();
        match next {
            Some(NextCreate::PauseAssembly(tx)) => {
                let stored = inner.create_session(record)?;
                let barrier = self.snapshots.reads.pause(&stored.session_id);
                let _ = tx.send((stored.clone(), barrier));
                Ok(stored)
            }
            Some(NextCreate::InsertCompetitor(tx)) => {
                let mut existing = inner.get_session("source")?.unwrap();
                existing.session_id.clone_from(&record.session_id);
                existing.native_session_id = None;
                existing.title = Some("existing".into());
                let _ = tx.send(inner.create_session(existing)?);
                inner.create_session(record)
            }
            None => inner.create_session(record),
        }
    }

    pub(super) fn delete_session_hard(
        &self,
        inner: &dyn ControlStore,
        sid: &str,
    ) -> Result<bool, ControlStoreError> {
        self.deletes.read(sid);
        inner.delete_session_hard(sid)
    }
}

struct ShutdownGate {
    sid: String,
    entered: oneshot::Sender<()>,
    release: oneshot::Receiver<()>,
}

#[derive(Default)]
pub(super) struct ShutdownProbe {
    calls: Mutex<Vec<String>>,
    gate: Mutex<Option<ShutdownGate>>,
}

impl ShutdownProbe {
    fn pause(&self, sid: &str) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered, received) = oneshot::channel();
        let (resume, release) = oneshot::channel();
        *self.gate.lock().unwrap() = Some(ShutdownGate {
            sid: sid.to_owned(),
            entered,
            release,
        });
        (received, resume)
    }

    pub(super) fn shutdown(&self, sid: &str) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.calls.lock().unwrap().push(sid.to_owned());
        let gate = self.gate.lock().unwrap().take_if(|g| g.sid == sid);
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.entered.send(());
                let _ = gate.release.await;
            }
            Ok(())
        })
    }
}

const TREE: &str = "/repo/test-worktree";

#[derive(Default)]
struct Worktrees(Mutex<Vec<String>>);

impl WorktreePort for Worktrees {
    fn prepare_worktree(
        &self,
        req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
        Box::pin(async move {
            Ok(WorktreePrepared {
                canonical_worktree_path: TREE.into(),
                git_branch: req.new_branch,
                worktree_display_path: "test-worktree".into(),
            })
        })
    }

    fn remove_worktree<'a>(
        &'a self,
        path: &'a str,
    ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
        self.0.lock().unwrap().push(path.into());
        Box::pin(async { Ok(true) })
    }
}

struct Fixture {
    hub: Arc<SessionHub>,
    store: Arc<FaultyControlStore>,
    harness: Arc<ManualHarnessPort>,
    trees: Arc<Worktrees>,
    snapshots: Arc<Snapshots>,
}

// 每个分支独立建宿主。即使断言失败也丢弃放行端、取消请求并关闭执行体。
async fn exercise<F: Future<Output = ()> + Send + 'static>(
    roots: &[&str],
    test: impl FnOnce(Fixture) -> F,
) {
    exercise_with_capacity(roots, DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY, test).await;
}

async fn exercise_with_capacity<F: Future<Output = ()> + Send + 'static>(
    roots: &[&str],
    capacity: usize,
    test: impl FnOnce(Fixture) -> F,
) {
    exercise_with_policy(roots, capacity, SessionResourcePolicy::standard(), test).await;
}

async fn exercise_with_policy<F: Future<Output = ()> + Send + 'static>(
    roots: &[&str],
    capacity: usize,
    policy: SessionResourcePolicy,
    test: impl FnOnce(Fixture) -> F,
) {
    exercise_with_timeout(roots, capacity, policy, None, test).await;
}

async fn exercise_with_timeout<F: Future<Output = ()> + Send + 'static>(
    roots: &[&str],
    capacity: usize,
    policy: SessionResourcePolicy,
    idle: Option<Duration>,
    test: impl FnOnce(Fixture) -> F,
) {
    let store = Arc::new(FaultyControlStore::new());
    for sid in roots {
        seed_root(&store, sid);
    }
    let harness = Arc::new(ManualHarnessPort {
        supports_fork: true,
        lifecycle: HarnessNativeLifecycle::SharedServer,
        default_model: Some("native-default".into()),
        ..ManualHarnessPort::new()
    });
    let trees = Arc::new(Worktrees::default());
    let snapshots = store.lifecycle.snapshots.clone();
    let hub = Arc::new(
        SessionHub::new(
            533,
            policy,
            16,
            store.clone(),
            snapshots.clone(),
            snapshots.memory.clone(),
            harness.clone(),
        )
        .with_worktree_port(trees.clone())
        .with_shared_server_idle_reclaim_override(idle)
        .with_shared_server_hot_lru_capacity(capacity),
    );
    let case = test(Fixture {
        hub: hub.clone(),
        store,
        harness,
        trees,
        snapshots,
    });
    let limit = Duration::from_secs(10);
    let result = tokio::spawn(timeout(limit, case)).await;
    timeout(limit, hub.shutdown_all()).await.unwrap();
    result.unwrap().unwrap();
}

impl Fixture {
    async fn prompt(&self, sid: &str) -> Result<(), ContractErrorCategory> {
        self.hub
            .prompt_session(sid, "run".into(), vec![], "owner".into())
            .await
            .map(|_| ())
    }

    async fn assert_unpublished(&self, sid: &str) {
        assert_eq!(
            self.hub.ensure_session_ready(sid).await,
            Err(InvalidRequest)
        );
        assert_eq!(
            self.hub.subscribe_session(sid, None).await.err(),
            Some(InvalidRequest)
        );
        assert_eq!(self.prompt(sid).await, Err(InvalidRequest));
        assert!(self.harness.calls.prompts.lock().unwrap().is_empty());
        assert_eq!(self.harness.start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(self.store.session_reads.count(sid), 0);
        assert_eq!(self.snapshots.reads.count(sid), 1);
        assert_eq!(self.hub.active_session_count().await, 1);
        assert!(!self.hub.live_summaries().contains_key(sid));
        assert!(!self.hub.lru_contains(sid));
        assert_eq!(self.hub.active_instance(sid), None);
    }

    async fn prepare_source(&self) -> u64 {
        self.store
            .bind_native_session_id("source", "native-source", 2)
            .unwrap();
        self.hub.ensure_session_ready("source").await.unwrap();
        self.hub.active_instance("source").unwrap()
    }
}

async fn create_target(
    hub: Arc<SessionHub>,
    fork: bool,
) -> Result<(String, TimelineGeneration), ContractErrorCategory> {
    if fork {
        hub.fork_session_with_worktree("source", Some(true), None, None)
            .await
            .map(|r| (r.forked_session_id, r.generation))
    } else {
        hub.create_session_with_worktree(
            "/repo/source".into(),
            "codex".into(),
            None,
            Some(true),
            None,
            None,
        )
        .await
        .map(|r| (r.session_id, r.generation))
    }
}

#[derive(Clone, Copy)]
enum Finish {
    Publish,
    RollBack,
    Cancel,
}

#[tokio::test]
async fn sess_045_create_and_fork_keep_exclusive_reservation_until_publish_or_compensation() {
    for fork in [false, true] {
        for finish in [Finish::Publish, Finish::RollBack, Finish::Cancel] {
            exercise(&["source"], move |f| async move {
                let source = f.prepare_source().await;
                let hooks = &f.store.lifecycle;
                let rx = hooks.pause_assembly();
                let mut tasks = JoinSet::new();
                let creator = tasks.spawn(create_target(f.hub.clone(), fork));
                let (record, mut assembly) = rx.await.unwrap();
                let sid = &record.session_id;
                assembly.wait().await;
                assert_eq!(
                    f.store.inner.get_session(sid).unwrap().as_ref(),
                    Some(&record)
                );
                assert!(record.is_worktree);
                assert_eq!(record.native_session_id.is_some(), fork);
                f.assert_unpublished(sid).await;

                match finish {
                    Finish::Publish => {
                        assembly.open().await;
                        let (created, generation) =
                            tasks.join_next().await.unwrap().unwrap().unwrap();
                        assert_eq!(created, *sid);
                        assert_eq!(f.hub.session_generation(sid), Some(generation));
                        let target = f.hub.active_instance(sid).unwrap();
                        f.hub.ensure_session_ready(sid).await.unwrap();
                        f.hub.subscribe_session(sid, None).await.unwrap();
                        f.prompt(sid).await.unwrap();
                        assert_eq!(f.hub.active_instance(sid), Some(target));
                        assert_eq!(f.hub.active_session_count().await, 2);
                        assert_eq!(f.snapshots.reads.count(sid), 1);
                        assert_eq!(*f.harness.calls.prompts.lock().unwrap(), [sid.as_str()]);
                        assert!(f.trees.0.lock().unwrap().is_empty());
                    }
                    Finish::RollBack => {
                        let mut rollback = hooks.deletes.pause(sid);
                        drop(f.hub.begin_deleting_session(sid).unwrap());
                        assembly.open().await;
                        rollback.wait().await;
                        assert!(f.store.inner.get_session(sid).unwrap().is_some());
                        f.assert_unpublished(sid).await;
                        rollback.open().await;
                        assert_eq!(
                            tasks.join_next().await.unwrap().unwrap(),
                            Err(InvalidRequest)
                        );
                        assert_eq!(hooks.deletes.count(sid), 1);
                        assert_eq!(*f.trees.0.lock().unwrap(), [TREE]);
                        assert!(f.store.inner.get_session(sid).unwrap().is_none());
                        // 重放这条夹具记录，区分「已释放」和「仍被预留」。
                        f.store.inner.create_session(record.clone()).unwrap();
                        f.hub.ensure_session_ready(sid).await.unwrap();
                    }
                    Finish::Cancel => {
                        creator.abort();
                        assert!(tasks.join_next().await.unwrap().unwrap_err().is_cancelled());
                        f.hub.ensure_session_ready(sid).await.unwrap();
                        let retry = f.hub.active_instance(sid).unwrap();
                        assembly.open().await;
                        assert_eq!(f.hub.active_instance(sid), Some(retry));
                        assert_eq!(f.snapshots.reads.count(sid), 2);
                    }
                }
                assert_eq!(f.hub.recovery_waiters(sid), 0);
                assert_eq!(f.hub.active_instance("source"), Some(source));
                assert_eq!(hooks.deletes.count("source"), 0);
                f.hub.subscribe_session("source", None).await.unwrap();
            })
            .await;
        }
    }
}

#[tokio::test]
async fn sess_045_cancelled_creator_cannot_expose_record_awaiting_rollback_delete() {
    for (fork, overlap) in [(false, false), (true, false), (false, true), (true, true)] {
        exercise(&["source"], move |f| async move {
            let source = f.prepare_source().await;
            let hooks = &f.store.lifecycle;
            let written = hooks.pause_assembly();
            let mut tasks = JoinSet::new();
            let creator = tasks.spawn(create_target(f.hub.clone(), fork));
            let (record, mut assembly) = written.await.unwrap();
            let sid = &record.session_id;
            assembly.wait().await;
            let mut rollback = hooks.deletes.pause(sid);
            let mut external = Some(f.hub.begin_deleting_session(sid).unwrap());
            if !overlap {
                drop(external.take());
            }
            assembly.open().await;
            rollback.wait().await;
            creator.abort();
            assert!(tasks.join_next().await.unwrap().unwrap_err().is_cancelled());
            drop(external);
            assert!(f.hub.begin_deleting_session(sid).is_err());
            assert!(f.store.inner.get_session(sid).unwrap().is_some());
            let retry = f.hub.ensure_session_ready(sid).await;
            let during = f.hub.active_instance(sid);

            // 屏障刚放行时，阻塞线程仍可能还未执行内存库删除。
            rollback.open().await;
            while f.store.inner.get_session(sid).unwrap().is_some()
                || f.hub.is_deleting_session(sid).unwrap()
            {
                tokio::task::yield_now().await;
            }
            let after = f.hub.ensure_session_ready(sid).await;
            assert_eq!(retry, Err(InvalidRequest));
            assert_eq!(during, None);
            assert_eq!(after, Err(InvalidRequest));
            assert_eq!(hooks.deletes.count(sid), 1);
            assert_eq!(f.snapshots.reads.count(sid), 1);
            assert_eq!(f.hub.active_instance(sid), None);
            assert!(!f.hub.live_summaries().contains_key(sid));
            assert!(!f.hub.lru_contains(sid));
            assert_eq!(f.hub.active_instance("source"), Some(source));
            assert_eq!(f.hub.active_session_count().await, 1);
        })
        .await;
    }
}

#[tokio::test]
async fn sess_045_create_and_fork_store_conflict_preserves_existing_record() {
    for fork in [false, true] {
        exercise(&["source"], move |f| async move {
            let source = f.prepare_source().await;
            let hooks = &f.store.lifecycle;
            let (tx, rx) = oneshot::channel();
            *hooks.next.lock().unwrap() = Some(NextCreate::InsertCompetitor(tx));
            assert_eq!(
                create_target(f.hub.clone(), fork).await,
                Err(InvalidRequest)
            );
            let existing = rx.await.unwrap();
            let sid = &existing.session_id;
            assert_eq!(hooks.deletes.count(sid), 0);
            assert_eq!(
                f.store.inner.get_session(sid).unwrap().as_ref(),
                Some(&existing)
            );
            assert_eq!(*f.trees.0.lock().unwrap(), [TREE]);
            assert_eq!(f.snapshots.reads.count(sid), 0);
            assert_eq!(f.hub.active_instance(sid), None);
            f.hub.ensure_session_ready(sid).await.unwrap();
            assert_eq!(f.hub.active_instance("source"), Some(source));
        })
        .await;
    }
}

#[tokio::test]
async fn sess_045_creator_finishing_lru_eviction_cannot_roll_back_rebuilt_root() {
    for fork in [false, true] {
        exercise_with_capacity(&["source"], 1, move |f| async move {
            let hub = &f.hub;
            f.prepare_source().await;
            hub.resume_session_only("source").await.unwrap();
            let (evicting, resume) = f.harness.calls.shutdowns.pause("source");
            let (publishing, finish_create) = hub.pause_next_publish();
            let written = f.store.lifecycle.pause_assembly();
            let mut creator = JoinSet::new();
            creator.spawn(create_target(hub.clone(), fork));
            let (record, mut assembly) = written.await.unwrap();
            let sid = &record.session_id;
            assembly.wait().await;
            assembly.open().await;
            publishing.await.unwrap();
            assert!(hub.lru_contains("source"));
            assert!(!hub.lru_contains(sid));
            assert!(f.harness.calls.shutdowns.calls.lock().unwrap().is_empty());
            hub.resume_session_only(sid).await.unwrap();
            evicting.await.unwrap();
            let bound_record = f.store.inner.get_session(sid).unwrap().unwrap();
            assert!(bound_record.native_session_id.is_some());
            let published = hub.active_instance(sid).unwrap();
            let initial = hub.session_generation(sid).unwrap();
            hub.unload_session(sid).await;

            // 源的关闭回执和首次创建返回均迟到，不能覆盖重建的目标。
            let mut watch = hub.subscribe_watch_revisions();
            let mut recovery = JoinSet::new();
            let next = hub.clone();
            let target = sid.clone();
            recovery.spawn(async move { next.ensure_session_ready(&target).await });
            while hub.active_instance(sid).is_none() {
                watch.changed().await.unwrap();
            }
            let rebuilt = hub.active_instance(sid).unwrap();
            assert_ne!(rebuilt, published);
            let mut sub = hub.subscribe_session(sid, None).await.unwrap();
            assert_ne!(sub.generation, initial);
            resume.send(()).unwrap();
            finish_create.send(()).unwrap();
            let result = creator.join_next().await.unwrap().unwrap();
            recovery.join_next().await.unwrap().unwrap().unwrap();
            assert_eq!(result, Ok((sid.clone(), initial)));
            assert_eq!(hub.active_instance(sid), Some(rebuilt));
            assert_eq!(hub.session_generation(sid), Some(sub.generation));
            assert!(!hub.lru_contains(sid));
            assert_eq!(f.store.lifecycle.deletes.count(sid), 0);
            let stored = f.store.inner.get_session(sid).unwrap().unwrap();
            assert_eq!(stored.session_id, record.session_id);
            assert_eq!(stored.workspace_id, record.workspace_id);
            assert_eq!(stored, bound_record);
            assert!(f.trees.0.lock().unwrap().is_empty());
            f.prompt(sid).await.unwrap();
            assert!(hub.lru_contains(sid));
            assert!(matches!(
                sub.events.recv().await,
                Some(SessionStreamEvent::Delta(frame))
                    if frame.stamp.generation() == sub.generation && frame.delta.kind == TimelineItemKind::UserPrompt
            ));
        }).await;
    }
}

#[tokio::test]
async fn sess_045_archive_during_assembly_discards_initial_override_before_publish() {
    for archive in [false, true] {
        exercise(&[], move |f| async move {
            let written = f.store.lifecycle.pause_assembly();
            let mut creator = JoinSet::new();
            let hub = f.hub.clone();
            creator.spawn(async move {
                hub.create_session_with_options(
                    "/repo/new".into(),
                    "codex".into(),
                    None,
                    Some("chosen".into()),
                    None,
                    None,
                    None,
                    None,
                )
                .await
            });
            let (record, mut assembly) = written.await.unwrap();
            let sid = &record.session_id;
            assembly.wait().await;
            assert!(!f.hub.session_configs().contains_key(sid));
            if archive {
                f.store
                    .set_session_archived(sid, true, record.updated_at_ms + 1)
                    .unwrap();
                f.hub.clear_archived_session_runtime(sid).await;
            }
            assembly.open().await;
            let created = creator.join_next().await.unwrap().unwrap().unwrap();
            assert_eq!(created.session_id, *sid);
            assert_eq!(
                serde_json::to_value(&created)
                    .unwrap()
                    .as_object()
                    .unwrap()
                    .len(),
                2
            );
            let expected = (!archive).then_some("chosen");
            let configs = f.hub.session_configs();
            assert_eq!(
                configs
                    .get(sid)
                    .and_then(|c| c.pending_override_model.as_deref()),
                expected
            );
            assert!(
                configs
                    .get(sid)
                    .is_none_or(|c| c.retained_override_model.is_none())
            );
            assert_eq!(f.hub.live_summaries()[sid].model.as_deref(), expected);
            if archive {
                f.store
                    .set_session_archived(sid, false, record.updated_at_ms + 2)
                    .unwrap();
            }
            f.prompt(sid).await.unwrap();
            assert_eq!(
                *f.harness.initial_models.lock().unwrap(),
                [expected.map(str::to_owned)]
            );
            assert_eq!(
                f.hub.live_summaries()[sid].model.as_deref(),
                expected.or(Some("native-default"))
            );
        })
        .await;
    }
}

async fn assert_resumed_prompt(
    f: &Fixture,
    mut sub: CursorSubscription,
    watermark: SnapshotWatermark,
) {
    assert_eq!(sub.generation, watermark.generation());
    assert_eq!(f.hub.active_session_count().await, 1);
    assert_eq!(f.hub.session_generation("a"), Some(sub.generation));
    assert!(!f.hub.lru_contains("a"));
    f.prompt("a").await.unwrap();
    assert!(f.hub.lru_contains("a"));
    let Some(SessionStreamEvent::Delta(frame)) = sub.events.recv().await else {
        panic!("重建后的订阅应收到第一条用户输入");
    };
    assert_eq!(frame.delta.kind, TimelineItemKind::UserPrompt);
    assert_eq!(frame.stamp.generation(), sub.generation);
    assert_eq!(
        frame.stamp.event_seq().get(),
        watermark.last_event_seq() + 1
    );
    assert_eq!(frame.delta.turn_index, watermark.next_turn_index());
}

#[tokio::test]
async fn sess_047_late_snapshot_after_unload_cannot_replace_rebuilt_actor() {
    exercise(&["a"], |f| async move {
        let hub = &f.hub;
        let previous = SnapshotWatermark::continuous(TimelineGeneration::new(1, 2), 5);
        let latest =
            SnapshotWatermark::continuous_with_next_turn(TimelineGeneration::new(3, 4), 12, 6);
        *f.snapshots.seeded.lock().unwrap() = Some(previous);
        let mut blocked = f.snapshots.reads.pause("a");
        let stale = hub.ensure_session_ready("a");
        tokio::pin!(stale);
        tokio::select! {
            () = blocked.wait() => {}
            result = &mut stale => panic!("旧请求提前完成 {result:?}"),
        }
        hub.unload_session("a").await;
        assert_eq!(hub.active_session_count().await, 0);
        *f.snapshots.seeded.lock().unwrap() = Some(latest);
        let sub = hub.subscribe_session("a", None).await.unwrap();
        let rebuilt = hub.active_instance("a").unwrap();
        // 让旧调用方也延后到重建后才继续轮询，覆盖旧守卫释放与新实例交错。
        blocked.open().await;
        assert_eq!(stale.await, Err(InvalidRequest));
        assert_eq!(hub.active_instance("a"), Some(rebuilt));
        assert_eq!(hub.recovery_waiters("a"), 0);
        assert_eq!(f.store.session_reads.count("a"), 2);
        assert_eq!(f.snapshots.reads.count("a"), 2);
        assert_resumed_prompt(&f, sub, latest).await;
        assert_eq!(*f.harness.calls.prompts.lock().unwrap(), ["a"]);
    })
    .await;
}

#[tokio::test]
async fn sess_047_unloading_root_does_not_evict_idle_subscriber_from_shared_server() {
    exercise_with_capacity(&["a", "b", "c"], 2, |f| async move {
        let hub = &f.hub;
        f.prompt("a").await.unwrap();
        let mut sub = hub.subscribe_session("b", None).await.unwrap();
        hub.resume_session_only("b").await.unwrap();
        let idle = hub.active_instance("b").unwrap();
        let (closing, resume) = f.harness.calls.shutdowns.pause("a");
        let mut tasks = JoinSet::new();
        let unloading = hub.clone();
        tasks.spawn(async move { unloading.unload_session("a").await });
        closing.await.unwrap();

        hub.resume_session_only("c").await.unwrap();
        let added = hub.active_instance("c").unwrap();
        let check_residents = || {
            assert_eq!(hub.active_instance("b"), Some(idle));
            assert_eq!(hub.active_instance("c"), Some(added));
            assert!(hub.lru_contains("b") && hub.lru_contains("c"));
            assert!(!sub.events.is_closed());
        };
        check_residents();
        resume.send(()).unwrap();
        tasks.join_next().await.unwrap().unwrap();
        check_residents();
        assert_eq!(hub.active_session_count().await, 2);
        assert!(!hub.lru_contains("a"));
        f.prompt("b").await.unwrap();
        assert!(
            matches!(sub.events.recv().await, Some(SessionStreamEvent::Delta(frame))
            if frame.stamp.generation() == sub.generation)
        );
        assert_eq!(f.snapshots.reads.count("b"), 1);
    })
    .await;
}

#[tokio::test]
async fn sess_047_recovery_continues_cancelled_unload_and_waits_for_clean_flush() {
    exercise(&["a"], |f| async move {
        let hub = &f.hub;
        let old = hub.subscribe_session("a", None).await.unwrap();
        let instance = hub.active_instance("a").unwrap();
        f.prompt("a").await.unwrap();
        let dirty = f.snapshots.memory.recovery_state("a");
        assert_eq!(dirty.dirty, SessionDirtyState::DirtyUnclosed);
        let watermark = dirty.watermark.unwrap();
        assert!(watermark.last_event_seq() > 0);

        let shutdowns = &f.harness.calls.shutdowns;
        let (closing, continue_close) = shutdowns.pause("a");
        let (removed, before_send) = hub.pause_next_unload();
        let mut tasks = JoinSet::new();
        let unloading = hub.clone();
        let caller = tasks.spawn(async move { unloading.unload_session("a").await });
        removed.await.unwrap();
        caller.abort();
        assert!(tasks.join_next().await.unwrap().unwrap_err().is_cancelled());
        drop(before_send);
        assert!(shutdowns.calls.lock().unwrap().is_empty());

        let rebuild = hub.subscribe_session("a", None);
        tokio::pin!(rebuild);
        tokio::select! {
            received = closing => received.unwrap(),
            _ = &mut rebuild => panic!("旧驱动尚未关闭就完成重建"),
        }
        assert_eq!(hub.active_session_count().await, 0);
        assert_eq!(hub.active_instance("a"), None);
        assert_eq!(f.store.session_reads.count("a"), 1);
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert_eq!(f.snapshots.memory.recovery_state("a"), dirty);
        continue_close.send(()).unwrap();
        let sub = rebuild.await.unwrap();
        assert!(old.events.is_closed());
        assert_ne!(hub.active_instance("a").unwrap(), instance);
        assert_eq!(
            f.snapshots.memory.recovery_state("a").dirty,
            SessionDirtyState::Clean
        );
        assert_eq!(f.store.session_reads.count("a"), 2);
        assert_eq!(f.snapshots.reads.count("a"), 2);
        assert_eq!(*shutdowns.calls.lock().unwrap(), ["a"]);
        assert_resumed_prompt(&f, sub, watermark).await;
        assert_eq!(*f.harness.calls.prompts.lock().unwrap(), ["a", "a"]);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 1);
    })
    .await;
}

async fn pending_approval(
    f: &Fixture,
) -> (
    oneshot::Receiver<HarnessPermissionDecision>,
    oneshot::Sender<bool>,
) {
    f.prompt("b").await.unwrap();
    let mut watch = f.hub.subscribe_watch_revisions();
    let (responder, decision) = oneshot::channel();
    let (commit, response_committed) = oneshot::channel();
    f.harness
        .sender()
        .send(HarnessStreamEvent::PermissionRequested(
            HarnessPermissionRequest {
                approval_id: "pending".into(),
                subagent_session_id: None,
                tool_call_id: "call".into(),
                tool_name: "test".into(),
                options: vec![HarnessPermissionOption {
                    option_id: "once".into(),
                    option_id_raw_json: r#""once""#.into(),
                    label: None,
                    kind: Some("allow_once".into()),
                    raw_json: r#"{"optionId":"once","kind":"allow_once"}"#.into(),
                }],
                responder,
                response_committed,
            },
        ))
        .await
        .unwrap();
    while f.hub.live_summaries()["b"].pending_approvals != 1 {
        watch.changed().await.unwrap();
    }
    (decision, commit)
}

#[tokio::test]
async fn sess_048_shutdown_wakes_recovery_waiters_drains_unload_and_closes_admission() {
    exercise(&["a", "b", "c"], |f| async move {
        let hub = &f.hub;
        let (decision, commit) = pending_approval(&f).await;
        f.prompt("c").await.unwrap();
        let shutdowns = &f.harness.calls.shutdowns;
        let (closing, resume) = shutdowns.pause("c");
        let mut unload = JoinSet::new();
        let c = hub.clone();
        unload.spawn(async move { c.unload_session("c").await });
        closing.await.unwrap();
        assert_eq!(hub.active_session_count().await, 1);

        let mut blocked = f.snapshots.reads.pause("a");
        let mut requests = JoinSet::new();
        for _ in 0..3 {
            let a = hub.clone();
            requests.spawn(async move { a.ensure_session_ready("a").await });
        }
        blocked.wait().await;
        while hub.recovery_waiters("a") != requests.len() {
            tokio::task::yield_now().await;
        }

        let stop = hub.shutdown_all();
        tokio::pin!(stop);
        tokio::select! {
            biased;
            () = &mut stop => panic!("停机未等待正在关闭的 C"),
            () = async {
                while let Some(result) = requests.join_next().await {
                    assert_eq!(result.unwrap(), Err(InternalUnavailable));
                }
                assert_eq!(hub.ensure_session_ready("a").await, Err(InternalUnavailable));
                assert_eq!(hub.recovery_waiters("a"), 0);
                assert_eq!(decision.await.unwrap(), HarnessPermissionDecision::Cancelled);
                drop(commit);
            } => {}
        }
        assert_eq!(
            f.snapshots.memory.recovery_state("c").dirty,
            SessionDirtyState::DirtyUnclosed
        );
        resume.send(()).unwrap();
        stop.await;
        for sid in ["b", "c"] {
            assert_eq!(
                f.snapshots.memory.recovery_state(sid).dirty,
                SessionDirtyState::Clean
            );
            assert!(!hub.lru_contains(sid));
        }
        unload.join_next().await.unwrap().unwrap();
        assert_eq!(*shutdowns.calls.lock().unwrap(), ["c", "b"]);
        blocked.open().await;
        assert_eq!(
            hub.ensure_session_ready("a").await,
            Err(InternalUnavailable)
        );
        assert_eq!(f.store.session_reads.count("a"), 1);
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert_eq!(hub.active_session_count().await, 0);
        assert_eq!(hub.recovery_waiters("a"), 0);
        assert!(hub.live_summaries().is_empty());
        assert!(!hub.lru_contains("a"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn qa_final_008_shutdown_all_drains_live_and_closing_under_concurrent_commands() {
    for round in 0..16 {
        exercise(&["a", "b"], |f| async move {
            let hub = &f.hub;
            f.prompt("a").await.unwrap();
            f.prompt("b").await.unwrap();

            let h_unload = Arc::clone(hub);
            let unload = tokio::spawn(async move {
                h_unload.unload_session("a").await;
            });
            let h_cmd = Arc::clone(hub);
            let cancel = tokio::spawn(async move {
                let _ = h_cmd.cancel_session("b").await;
            });
            let h_stop = Arc::clone(hub);
            let stop = tokio::spawn(async move {
                h_stop.shutdown_all().await;
            });

            timeout(Duration::from_secs(2), async {
                stop.await.unwrap();
                unload.await.unwrap();
                cancel.await.unwrap();
            })
            .await
            .unwrap_or_else(|_| panic!("round={round} 并发停机与卸载/取消交叠超过 2s"));

            for sid in ["a", "b"] {
                assert_eq!(
                    f.snapshots.memory.recovery_state(sid).dirty,
                    SessionDirtyState::Clean
                );
                assert!(!hub.lru_contains(sid));
            }
            {
                let shutdown_calls = f.harness.calls.shutdowns.calls.lock().unwrap();
                assert!(shutdown_calls.iter().any(|sid| sid == "a"));
                assert!(shutdown_calls.iter().any(|sid| sid == "b"));
            }
            assert_eq!(hub.active_session_count().await, 0);
            assert!(hub.live_summaries().is_empty());
        })
        .await;
    }
}
