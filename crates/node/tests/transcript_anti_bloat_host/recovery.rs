use super::{
    Arc, ControlStoreConfig, Duration, SqliteControlStore, TimelineGeneration, TranscriptStore,
    TranscriptStoreConfig, history_entry, support,
};
use auriga_control_plane::ports::snapshot::SnapshotWriteSink;
use auriga_node::test_support::HostSnapshotWriteAdapter;
use auriga_transcript_store::store::FailureStage;

fn stores(
    tmp: &support::TempTestDir,
) -> (
    Arc<TranscriptStore>,
    Arc<SqliteControlStore>,
    HostSnapshotWriteAdapter,
) {
    stores_at(&tmp.path)
}
fn stores_at(
    dir: &std::path::Path,
) -> (
    Arc<TranscriptStore>,
    Arc<SqliteControlStore>,
    HostSnapshotWriteAdapter,
) {
    let store = Arc::new(
        TranscriptStore::open(
            dir.join("t.db"),
            dir.join("b"),
            TranscriptStoreConfig::default(),
        )
        .expect("store"),
    );
    let control = Arc::new(
        SqliteControlStore::open(dir.join("c.db"), ControlStoreConfig::default()).expect("control"),
    );
    let sink = HostSnapshotWriteAdapter::paired_for_test(store.clone(), control.clone());
    (store, control, sink)
}

#[test]
fn ts_dt_01_control_saturation() {
    let tmp = support::TempTestDir::new("control-slots");
    let (store, _control, sink) = stores(&tmp);
    let g = TimelineGeneration::new(8, 1);
    store.set_block_writer_for_test(true);
    sink.admit_execution("r", g, 42, "a").expect("admit");
    let dispatched = sink.await_registration_dispatch(Duration::from_secs(3));
    for _ in 0..128 {
        sink.mark_session_active("occupied");
    }
    sink.record_turn_anchor("r", g, 7, "native");
    let first = store.write_failure("r");
    let accepted = sink.try_flush_clean("r", g, 43);
    store.set_block_writer_for_test(false);
    assert!(dispatched);
    let anchor = first.expect("anchor failure");
    assert_eq!(
        (anchor.stage, anchor.turns),
        (FailureStage::Anchor, Some((7, 7)))
    );
    assert!(!accepted);
    assert!(sink.drain_timeout(Duration::from_secs(5)).is_err());
    let failed = store.write_failure("r").expect("range");
    assert_eq!((failed.stage, failed.seq), (FailureStage::Clean, (42, 43)));
}

#[test]
fn ts_dt_01_confirmation_failure_is_not_clean() {
    let tmp = support::TempTestDir::new("control-confirm");
    let (store, control, sink) = stores(&tmp);
    let g = TimelineGeneration::new(8, 1);
    sink.admit_execution("r", g, 0, "a").expect("admit");
    let entry = history_entry(g, 1);
    assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
    control.shutdown().expect("control close");
    assert!(sink.try_flush_clean("r", g, 1));
    assert!(sink.drain_timeout(Duration::from_secs(5)).is_err());
    assert_eq!(store.write_failure("r").expect("confirm").seq, (1, 1));
    assert!(store.recovery_snapshot("r").expect("dirty").is_dirty);
}

#[test]
fn ts_dt_02_first_revert_after_upgrade_and_restart() {
    let tmp = support::TempTestDir::new("legacy-revert");
    let g = TimelineGeneration::new(8, 1);
    let h = TimelineGeneration::new(8, 2);
    {
        let (store, control, sink) = stores(&tmp);
        store.append_delta(history_entry(g, 1)).expect("old");
        store.flush_session_clean("r").expect("legacy");
        assert!(store.markers().expect("old").is_empty());
        sink.begin_change("r", Some((g, 1))).expect("seal");
        sink.revert_session_turns("r", h, 1).expect("revert");
        sink.drain_timeout(Duration::from_secs(5)).expect("drain");
        store.shutdown().expect("close");
        control.shutdown().expect("close");
    }
    let (store, _, sink) = stores(&tmp);
    assert!(store.write_failure("r").is_none());
    sink.admit_execution("r", h, 1, "next").expect("next");
    assert!(sink.try_flush_clean("r", h, 1));
    sink.drain_timeout(Duration::from_secs(5)).expect("drain");
}

#[test]
fn ts_dt_05_restart_after_interrupted_close() {
    const CHILD: &str = "AURIGA_TS_DT_05_TEST_CHILD_DIR";
    if let Some(dir) = std::env::var_os(CHILD) {
        let path = std::path::Path::new(&dir);
        assert!(path.is_dir() && !path.join("t.db").exists() && !path.join("c.db").exists());
        let (_, _, sink) = stores_at(path);
        let generation = TimelineGeneration::new(8, 1);
        sink.admit_execution("r", generation, 0, "aborted")
            .expect("admit");
        let entry = history_entry(generation, 1);
        assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
        assert!(sink.wait_queue_synced(Duration::from_secs(5)));
        // 进程停在已提交正文、未确认关闭的窗口，不执行 Rust 析构。
        std::process::exit(88);
    }
    for mismatch in [false, true] {
        let tmp = support::TempTestDir::new("recovery-generation");
        if !mismatch {
            let status = std::process::Command::new(std::env::current_exe().expect("binary"))
                .args([
                    "--exact",
                    "recovery::ts_dt_05_restart_after_interrupted_close",
                ])
                .env(CHILD, &tmp.path)
                .status()
                .expect("child");
            assert_eq!(status.code(), Some(88));
        }
        verify_restart(&tmp, mismatch);
    }
}

fn verify_restart(tmp: &support::TempTestDir, mismatch: bool) {
    let g = TimelineGeneration::new(8, 1);
    let h = TimelineGeneration::new(9, 1);
    for generation in [g, h] {
        if !mismatch && generation == g {
            continue;
        }
        let (store, control, sink) = stores(tmp);
        if generation == h {
            assert_eq!(
                store.write_failure("r").expect("recovery").stage,
                FailureStage::Recovery
            );
        }
        sink.admit_execution("r", generation, 0, "a")
            .expect("admit");
        let entry = history_entry(generation, 1);
        assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
        assert!(sink.try_flush_clean("r", generation, 1));
        sink.drain_timeout(Duration::from_secs(5)).expect("drain");
        assert_eq!(
            store
                .recovery_snapshot("r")
                .expect("session")
                .watermark
                .expect("watermark")
                .generation,
            generation
        );
        store.shutdown().expect("close");
        control.shutdown().expect("close");
        if generation == g {
            let db = rusqlite::Connection::open(tmp.sub("t.db")).expect("fixture");
            assert_eq!(
                db.execute(
                    "UPDATE transcript_recovery SET close_receipt='mismatch'",
                    []
                )
                .expect("mismatch"),
                1
            );
        }
    }
    let (store, _, _sink) = stores(tmp);
    let snapshot = store.recovery_snapshot("r").expect("recovery");
    assert!(!snapshot.is_dirty);
    assert_eq!(snapshot.watermark.expect("watermark").generation, h);
    assert!(store.write_failure("r").is_none());
    assert_eq!(
        store
            .query_turns_page_scoped(
                "r",
                h,
                None,
                super::TurnPageDirection::BackwardFromLatest,
                None,
                1
            )
            .expect("page")
            .items
            .len(),
        1
    );
}

#[test]
fn ts_dt_01_successor_supersedes_delayed_close() {
    let tmp = support::TempTestDir::new("superseded-close");
    let (store, _control, sink) = stores(&tmp);
    let g = TimelineGeneration::new(25, 1);
    store.set_block_writer_for_test(true);
    for seq in 1..=2 {
        sink.admit_execution("r", g, seq - 1, &format!("run{seq}"))
            .expect("admit");
        let entry = history_entry(g, seq);
        assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
        assert!(sink.try_flush_clean("r", g, seq));
    }
    store.set_block_writer_for_test(false);
    sink.drain_timeout(Duration::from_secs(5)).expect("drain");
    assert!(store.write_failure("r").is_none());
    assert_eq!(store.markers().expect("marker")[0].watermark, 2);
}

#[test]
fn ts_dt_01_revert_preserves_intent_during_delayed_close() {
    let tmp = support::TempTestDir::new("revert-delayed-close");
    let (store, _control, sink) = stores(&tmp);
    let g = TimelineGeneration::new(26, 1);
    let next = TimelineGeneration::new(26, 2);
    store.set_block_writer_for_test(true);
    sink.admit_execution("r", g, 0, "run").expect("admit");
    let entry = history_entry(g, 1);
    let submitted = sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta);
    let queued = sink.try_flush_clean("r", g, 1);
    let prepared = sink.begin_change("r", Some((g, 0)));
    store.set_block_writer_for_test(false);
    assert!(submitted && queued);
    prepared.expect("prepare");
    sink.flush_pending_keep_dirty("r").expect("prior close");
    assert!(store.write_failure("r").is_none());
    assert!(sink.admit_execution("r", g, 1, "premature").is_err());
    let reverted = sink.revert_session_turns("r", next, 0).expect("revert");
    assert_eq!(reverted.last_event_seq, 0);
    sink.admit_execution("r", next, 0, "next").expect("resume");
    let entry = history_entry(next, 1);
    assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
    assert!(sink.try_flush_clean("r", next, 1));
    sink.drain_timeout(Duration::from_secs(5)).expect("drain");
    let snap = store.recovery_snapshot("r").expect("snapshot");
    let watermark = snap.watermark.expect("watermark");
    assert!(!snap.is_dirty && !watermark.has_write_gap);
    assert_eq!((watermark.generation, watermark.last_event_seq), (next, 1));
}

#[derive(Clone, Copy, Debug)]
enum AbortTiming {
    BeforeClose,
    AfterClose,
    AlreadyClean,
    SuccessorAdmitted,
}

fn abort_revert_at(timing: AbortTiming) {
    let tmp = support::TempTestDir::new("abort-delayed-close");
    let (store, control, sink) = stores(&tmp);
    let g = TimelineGeneration::new(27, 1);
    let finish = |seq| {
        let entry = history_entry(g, seq);
        assert!(sink.try_submit("r", entry.stamp, entry.merge_mode, entry.delta));
        assert!(sink.try_flush_clean("r", g, seq));
    };
    store.set_block_writer_for_test(true);
    sink.admit_execution("r", g, 0, "run").expect("admit");
    finish(1);
    if matches!(timing, AbortTiming::AlreadyClean) {
        store.set_block_writer_for_test(false);
        sink.flush_pending_keep_dirty("r").expect("already clean");
    }
    sink.begin_change("r", Some((g, 0))).expect("prepare");
    if matches!(timing, AbortTiming::AfterClose) {
        store.set_block_writer_for_test(false);
        sink.flush_pending_keep_dirty("r")
            .expect("close under intent");
        assert!(sink.admit_execution("r", g, 1, "premature").is_err());
    }
    sink.abort_revert("r").expect("unsupported");
    let restored = control.recovery_pending("r");
    if matches!(timing, AbortTiming::SuccessorAdmitted) {
        sink.admit_execution("r", g, 1, "next")
            .expect("early resume");
    }
    store.set_block_writer_for_test(false);
    sink.flush_pending_keep_dirty("r").expect("prior close");
    assert!(store.write_failure("r").is_none());
    assert_eq!(
        restored,
        matches!(
            timing,
            AbortTiming::BeforeClose | AbortTiming::SuccessorAdmitted
        )
    );
    assert_eq!(
        control.recovery_pending("r"),
        matches!(timing, AbortTiming::SuccessorAdmitted)
    );
    if !matches!(timing, AbortTiming::SuccessorAdmitted) {
        sink.admit_execution("r", g, 1, "next").expect("resume");
    }
    finish(2);
    sink.drain_timeout(Duration::from_secs(5)).expect("drain");
    let snap = store.recovery_snapshot("r").expect("snapshot");
    let watermark = snap.watermark.expect("watermark");
    assert!(!snap.is_dirty && !watermark.has_write_gap);
    assert_eq!((watermark.generation, watermark.last_event_seq), (g, 2));
    assert!(!control.recovery_pending("r"));
}

#[test]
fn ts_dt_01_abort_before_close() {
    abort_revert_at(AbortTiming::BeforeClose);
}
#[test]
fn ts_dt_01_abort_after_close() {
    abort_revert_at(AbortTiming::AfterClose);
}
#[test]
fn ts_dt_01_abort_already_clean() {
    abort_revert_at(AbortTiming::AlreadyClean);
}
#[test]
fn ts_dt_01_abort_successor_admitted() {
    abort_revert_at(AbortTiming::SuccessorAdmitted);
}
