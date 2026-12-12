//! 按根阻塞单次读，观察真实会话中枢的跨根和同根行为。
use super::*;
use crate::domain::session_hub::SessionHub;
use crate::ports::snapshot::{SessionDirtyState, SnapshotWatermark};
use tokio::task::JoinHandle;
use tokio::time::timeout;

const DEADLINE: Duration = Duration::from_secs(5);

struct Pause {
    key: String,
    entered: oneshot::Sender<()>,
    release: oneshot::Receiver<()>,
    exited: oneshot::Sender<()>,
}

pub(super) struct Barrier {
    entered: oneshot::Receiver<()>,
    release: oneshot::Sender<()>,
    exited: oneshot::Receiver<()>,
}

impl Barrier {
    pub(super) async fn wait(&mut self) {
        timeout(DEADLINE, &mut self.entered).await.unwrap().unwrap();
    }

    pub(super) async fn open(self) {
        self.release.send(()).unwrap();
        timeout(DEADLINE, self.exited).await.unwrap().unwrap();
    }
}

#[derive(Default)]
pub(super) struct ReadProbe {
    calls: Mutex<Vec<String>>,
    pause: Mutex<Option<Pause>>,
}

impl ReadProbe {
    pub(super) fn pause(&self, key: &str) -> Barrier {
        let (started, entered) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        let (done, exited) = oneshot::channel();
        *self.pause.lock().unwrap() = Some(Pause {
            key: key.to_owned(),
            entered: started,
            release: resume,
            exited: done,
        });
        Barrier {
            entered,
            release,
            exited,
        }
    }

    pub(super) fn read(&self, key: &str) {
        self.calls.lock().unwrap().push(key.to_owned());
        let pause = self.pause.lock().unwrap().take_if(|p| p.key == key);
        if let Some(pause) = pause {
            let _ = pause.entered.send(());
            // 测试方异常退出丢弃发送端也能唤醒阻塞线程。
            let _ = pause.release.blocking_recv();
            let _ = pause.exited.send(());
        }
    }

    pub(super) fn count(&self, key: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|s| *s == key)
            .count()
    }
}

pub(super) struct Snapshots {
    pub(super) reads: ReadProbe,
    pub(super) state: Mutex<SnapshotRecoveryState>,
}

impl SnapshotRecoverySource for Snapshots {
    fn recovery_state(&self, sid: &str) -> SnapshotRecoveryState {
        let state = *self.state.lock().unwrap();
        self.reads.read(sid);
        state
    }
}

pub(super) fn seed_root(store: &FaultyControlStore, sid: &str) {
    store
        .register_workspace(WorkspaceRecord {
            workspace_id: sid.to_owned(),
            canonical_path: format!("/repo/{sid}"),
            display_name: sid.to_owned(),
            created_at_ms: 1,
        })
        .unwrap();
    store
        .create_session(SessionRecord {
            session_id: sid.to_owned(),
            workspace_id: sid.to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: None,
            title: None,
            archived: false,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            created_at_ms: 1,
            updated_at_ms: 1,
        })
        .unwrap();
}

pub(super) struct Fixture {
    pub(super) hub: Arc<SessionHub>,
    pub(super) store: Arc<FaultyControlStore>,
    pub(super) snapshots: Arc<Snapshots>,
    pub(super) sink: Arc<RecordingSnapshotSink>,
    pub(super) harness: Arc<ManualHarnessPort>,
}

type Request = JoinHandle<Result<u64, ContractErrorCategory>>;

impl Fixture {
    pub(super) fn new(roots: &[&str]) -> Self {
        let store = Arc::new(FaultyControlStore::new());
        for &sid in roots {
            seed_root(&store, sid);
        }
        let snapshots = Arc::new(Snapshots {
            reads: ReadProbe::default(),
            state: Mutex::new(SnapshotRecoveryState::unavailable()),
        });
        let sink = Arc::new(RecordingSnapshotSink::default());
        let harness = Arc::new(ManualHarnessPort {
            supports_revert: true,
            ..ManualHarnessPort::new()
        });
        let hub = Arc::new(SessionHub::new(
            42,
            SessionResourcePolicy::standard(),
            16,
            store.clone(),
            snapshots.clone(),
            sink.clone(),
            harness.clone(),
        ));
        Self {
            hub,
            store,
            snapshots,
            sink,
            harness,
        }
    }

    fn request(&self, sid: &'static str) -> Request {
        let hub = self.hub.clone();
        tokio::spawn(async move {
            hub.ensure_session_ready(sid).await?;
            Ok(hub.active_instance(sid).expect("ready root has an actor"))
        })
    }

    async fn three_waiters(&self) -> (Barrier, Vec<Request>) {
        let mut barrier = self.store.session_reads.pause("a");
        let first = self.request("a");
        barrier.wait().await;
        let requests = vec![first, self.request("a"), self.request("a")];
        timeout(DEADLINE, async {
            while self.hub.recovery_waiters("a") != requests.len() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("all three callers must join the blocked read");
        (barrier, requests)
    }
}

#[tokio::test]
async fn sess_042_slow_snapshot_allows_other_roots_to_subscribe_cancel_and_recover() {
    let f = Fixture::new(&["a", "b", "c"]);
    let hub = &f.hub;
    hub.prompt_session("b", "run".into(), vec![], "owner".into())
        .await
        .unwrap();
    assert_eq!(*f.harness.calls.prompts.lock().unwrap(), ["b"]);
    assert!(hub.live_summaries()["b"].is_running);

    let mut barrier = f.snapshots.reads.pause("a");
    let a = f.request("a");
    barrier.wait().await;
    let before_release = timeout(DEADLINE, async {
        let results = tokio::join!(
            hub.ensure_session_ready("b"),
            hub.subscribe_session("b", None),
            hub.cancel_session("b"),
            hub.ensure_session_ready("c"),
        );
        (results, hub.active_session_count().await)
    })
    .await;
    let summaries = hub.live_summaries();
    let cancels = f.harness.calls.cancels.lock().unwrap().clone();
    let c_reads = f.snapshots.reads.count("c");
    barrier.open().await;
    let recovered = timeout(DEADLINE, a).await;
    let final_count = hub.active_session_count().await;
    hub.shutdown_all().await;

    let ((ready, sub, cancelled, cold), active) = before_release
        .expect("B lookup, subscribe, cancel and C recovery must finish while A is blocked");
    ready.unwrap();
    assert_eq!(sub.unwrap().generation, summaries["b"].generation);
    cancelled.unwrap();
    assert_eq!(cancels, ["b"]);
    cold.unwrap();
    assert_eq!(c_reads, 1);
    assert!(summaries.contains_key("c"));
    assert!(!summaries.contains_key("a"));
    assert_eq!(active, 2);
    recovered.unwrap().unwrap().unwrap();
    assert_eq!(final_count, 3);
}

#[tokio::test]
async fn sess_043_shared_read_survives_first_cancellation_and_releases_after_last() {
    for cancelled in [0, 1, 3] {
        let f = Fixture::new(&["a"]);
        let (barrier, mut requests) = f.three_waiters().await;
        for request in requests.drain(..cancelled) {
            request.abort();
            assert!(
                timeout(DEADLINE, request)
                    .await
                    .unwrap()
                    .unwrap_err()
                    .is_cancelled()
            );
        }
        assert_eq!(f.hub.recovery_waiters("a"), requests.len());
        assert!(f.hub.active_instance("a").is_none());
        assert_eq!(f.store.session_reads.count("a"), 1);
        assert_eq!(f.snapshots.reads.count("a"), 0);

        let mut instances = Vec::new();
        if requests.is_empty() {
            // 新一轮必须在旧读取返回前独立完成。
            instances.push(
                timeout(DEADLINE, f.request("a"))
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap(),
            );
        }
        barrier.open().await;
        for request in requests {
            instances.push(timeout(DEADLINE, request).await.unwrap().unwrap().unwrap());
        }
        let active = f.hub.active_instance("a").unwrap();
        assert!(instances.iter().all(|&id| id == active));
        assert_eq!(
            f.store.session_reads.count("a"),
            if cancelled == 3 { 2 } else { 1 }
        );
        // 已取消的同步读取可能继续查询工作区，但不得继续读取快照或发布。
        if cancelled != 3 {
            assert_eq!(f.store.workspace_reads.count("a"), 1);
        }
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert_eq!(f.hub.recovery_waiters("a"), 0);
        assert_eq!(f.hub.active_session_count().await, 1);
        f.hub.shutdown_all().await;
    }
}

#[tokio::test]
async fn sess_044_store_failures_are_shared_then_retried() {
    for error in [
        ContractErrorCategory::InvalidRequest,
        ContractErrorCategory::InternalUnavailable,
    ] {
        let f = Fixture::new(&[]);
        if error == ContractErrorCategory::InternalUnavailable {
            seed_root(&f.store, "a");
            f.store.fail_session_read.store(true, Ordering::SeqCst);
        }
        let (barrier, requests) = f.three_waiters().await;
        barrier.open().await;
        for request in requests {
            assert_eq!(
                timeout(DEADLINE, request).await.unwrap().unwrap(),
                Err(error)
            );
        }
        assert_eq!(f.store.session_reads.count("a"), 1);
        assert_eq!(f.snapshots.reads.count("a"), 0);
        assert_eq!(f.hub.recovery_waiters("a"), 0);
        assert_eq!(f.hub.active_session_count().await, 0);
        assert!(f.hub.live_summaries().is_empty());

        if error == ContractErrorCategory::InvalidRequest {
            seed_root(&f.store, "a");
        } else {
            f.store.fail_session_read.store(false, Ordering::SeqCst);
        }
        timeout(DEADLINE, f.hub.ensure_session_ready("a"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(f.store.session_reads.count("a"), 2);
        assert_eq!(f.snapshots.reads.count("a"), 1);
        assert_eq!(f.hub.active_session_count().await, 1);
        f.hub.shutdown_all().await;
    }
}

#[tokio::test]
async fn sess_044_snapshot_unavailable_resets_sequence_but_anchor_failure_preserves_it() {
    let generation = TimelineGeneration::new(7, 1);
    let f = Fixture::new(&["a"]);
    let hub = &f.hub;
    f.store.bind_native_session_id("a", "native-a", 2).unwrap();
    *f.snapshots.state.lock().unwrap() = SnapshotRecoveryState {
        dirty: SessionDirtyState::Clean,
        watermark: Some(SnapshotWatermark::continuous_with_next_turn(
            generation, 37, 5,
        )),
    };
    let reader = Arc::new(StubSnapshotReadSource {
        anchors: vec![(4, "native-turn-4".into())],
        fail_anchors: true,
        ..StubSnapshotReadSource::new()
    });
    hub.set_snapshot_read(reader.clone());
    hub.ensure_session_ready("a").await.unwrap();
    assert_eq!(
        *reader.anchor_reads.lock().unwrap(),
        [("a".to_owned(), generation)]
    );
    assert_eq!(hub.session_generation("a"), Some(generation));
    assert_eq!(
        hub.revert_session("a", 4).await.unwrap_err(),
        ContractErrorCategory::InvalidRequest
    );
    assert!(f.harness.calls.reverts.lock().unwrap().is_empty());
    hub.prompt_session("a", "continued".into(), vec![], "owner".into())
        .await
        .unwrap();
    hub.unload_session("a").await;

    *f.snapshots.state.lock().unwrap() = SnapshotRecoveryState::unavailable();
    hub.set_snapshot_read(Arc::new(StubSnapshotReadSource::new()));
    hub.prompt_session("a", "fresh".into(), vec![], "owner".into())
        .await
        .unwrap();
    let fresh = hub.session_generation("a").unwrap();
    hub.shutdown_all().await;
    assert_ne!(fresh, generation);
    let writes = f.sink.deltas.lock().unwrap();
    let prompts: Vec<_> = writes
        .iter()
        .filter(|(_, _, _, delta)| delta.kind == TimelineItemKind::UserPrompt)
        .map(|(_, stamp, _, delta)| {
            (
                stamp.generation(),
                stamp.event_seq().get(),
                delta.turn_index,
            )
        })
        .collect();
    assert_eq!(prompts, [(generation, 38, 5), (fresh, 1, 0)]);
}

#[tokio::test]
async fn sess_046_completed_delete_or_cleanup_invalidates_late_reads_only_for_target() {
    enum Case {
        Delete,
        BoundPath,
        CleaningBeforeLookup,
        CleaningDuringLookup,
    }
    use Case::{BoundPath, CleaningBeforeLookup, CleaningDuringLookup, Delete};
    const PATH: &str = "/repo/a";

    for case in [
        Delete,
        BoundPath,
        CleaningBeforeLookup,
        CleaningDuringLookup,
    ] {
        let f = Fixture::new(&["a", "b"]);
        let hub = &f.hub;
        let cleaning = if matches!(case, CleaningBeforeLookup) {
            let guard = hub.begin_cleaning_workspace(PATH).unwrap();
            // 排空已结束，恢复只能从当前仍持有的守卫得知路径曾重叠。
            assert_eq!(hub.shutdown_actors_for_workspace(PATH).await, 0);
            Some(guard)
        } else {
            None
        };
        let bound = matches!(case, Delete | BoundPath);
        let mut barrier = if bound {
            f.snapshots.reads.pause("a")
        } else {
            f.store.workspace_reads.pause("a")
        };
        let old = f.request("a");
        barrier.wait().await;
        let overlap = timeout(DEADLINE, async {
            if matches!(case, Delete) {
                let _guard = hub.begin_deleting_session("a").unwrap();
                hub.delete_active_session("a").await;
                assert!(f.store.delete_session_hard("a").unwrap());
                hub.ensure_session_ready("b").await
            } else {
                let _guard = if let Some(guard) = cleaning {
                    guard
                } else {
                    let guard = hub.begin_cleaning_workspace(PATH).unwrap();
                    assert_eq!(hub.shutdown_actors_for_workspace(PATH).await, 0);
                    guard
                };
                hub.ensure_session_ready("b").await
            }
        })
        .await;
        assert!(!hub.is_cleaning_workspace(PATH).unwrap());
        assert!(!hub.is_deleting_session("a").unwrap());
        barrier.open().await;
        let late = timeout(DEADLINE, old).await;
        let active = hub.active_session_count().await;
        let summaries = hub.live_summaries();
        let waiting = hub.recovery_waiters("a");
        hub.shutdown_all().await;

        overlap.unwrap().unwrap();
        assert_eq!(
            late.unwrap().unwrap(),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(waiting, 0);
        assert_eq!(active, 1);
        assert!(summaries.contains_key("b"));
        assert!(!summaries.contains_key("a"));
        assert_eq!(f.snapshots.reads.count("a"), usize::from(bound));
        assert_eq!(f.snapshots.reads.count("b"), 1);
        assert_eq!(f.harness.start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(f.harness.resume_calls.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn sess_047_archive_during_cold_recovery_rejects_pending_model_update() {
    let f = Fixture::new(&["a"]);
    let hub = &f.hub;
    let mut barrier = f.snapshots.reads.pause("a");
    let update = hub.update_session_config(auriga_contract::SessionConfigUpdateParams {
        session_id: "a".into(),
        model: Some("custom-before-archive".into()),
        permission_mode: None,
        session_options: std::collections::BTreeMap::new(),
    });
    let archive = async {
        barrier.wait().await;
        // 更新已读到未归档记录，冷恢复尚未发布可接收清理命令的执行体。
        assert!(f.store.session_reads.count("a") > 0);
        assert!(hub.active_instance("a").is_none());
        f.store.set_session_archived("a", true, 2).unwrap();
        let cleared = timeout(DEADLINE, hub.clear_archived_session_runtime("a")).await;
        barrier.open().await;
        cleared
    };
    let (result, cleared) = tokio::join!(update, archive);
    let configs = hub.session_configs();
    let summaries = hub.live_summaries();
    hub.shutdown_all().await;

    cleared.expect("archive cleanup must finish before cold recovery resumes");
    assert_eq!(result, Err(ContractErrorCategory::InvalidRequest));
    assert!(!configs.contains_key("a"));
    assert!(summaries.get("a").is_none_or(|s| s.model.is_none()));
}
