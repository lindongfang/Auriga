//! SESS-045、047、048：生产会话中枢的创建预留、卸载接续与停机。
use super::m2_3_tests::M23MemorySnapshot;
use super::recovery_tests::{Barrier, ReadProbe, seed_root};
use super::*;
use crate::domain::session_hub::{CursorSubscription, SessionHub, SessionStreamEvent};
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
    pub(super) fn create_session(
        &self,
        inner: &InMemoryControlStore,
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
        inner: &InMemoryControlStore,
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
    let store = Arc::new(FaultyControlStore::new());
    for sid in roots {
        seed_root(&store, sid);
    }
    let harness = Arc::new(ManualHarnessPort {
        supports_fork: true,
        lifecycle: HarnessNativeLifecycle::SharedServer,
        ..ManualHarnessPort::new()
    });
    let trees = Arc::new(Worktrees::default());
    let snapshots = store.lifecycle.snapshots.clone();
    let hub = Arc::new(
        SessionHub::new(
            533,
            SessionResourcePolicy::standard(),
            16,
            store.clone(),
            snapshots.clone(),
            snapshots.memory.clone(),
            harness.clone(),
        )
        .with_worktree_port(trees.clone()),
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

async fn create_target(hub: Arc<SessionHub>, fork: bool) -> Result<String, ContractErrorCategory> {
    if fork {
        hub.fork_session_with_worktree("source", Some(true), None, None)
            .await
            .map(|r| r.forked_session_id)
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
        .map(|r| r.session_id)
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
                let (tx, rx) = oneshot::channel();
                *hooks.next.lock().unwrap() = Some(NextCreate::PauseAssembly(tx));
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
                        assert_eq!(tasks.join_next().await.unwrap().unwrap().unwrap(), *sid);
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

async fn assert_resumed_prompt(
    f: &Fixture,
    mut sub: CursorSubscription,
    watermark: SnapshotWatermark,
) {
    assert_eq!(sub.generation, watermark.generation());
    assert_eq!(f.hub.active_session_count().await, 1);
    assert_eq!(f.hub.session_generation("a"), Some(sub.generation));
    assert!(f.hub.lru_contains("a"));
    f.prompt("a").await.unwrap();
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
