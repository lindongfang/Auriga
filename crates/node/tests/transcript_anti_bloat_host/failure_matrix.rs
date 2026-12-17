//! 同一合成库上的拒收计量、前缀回退失败和索引复用。
use super::{
    Arc, Duration, Instant, TempTestDir, TimelineGeneration, TranscriptStore,
    TranscriptStoreConfig, TurnPageDirection, history_entry,
};
use auriga_node::test_support::HostSnapshotWriteAdapter;
use auriga_node::test_support::snapshot::SnapshotWriteSink;
use auriga_transcript_store::TranscriptError;
use auriga_transcript_store::store::FailureStage;
use rusqlite::{Connection, OpenFlags};

type Check = Result<(), Box<dyn std::error::Error>>;

struct Fixture {
    sink: HostSnapshotWriteAdapter,
    store: Arc<TranscriptStore>,
}

impl Fixture {
    fn open(dir: &TempTestDir, capacity: usize) -> Self {
        let store = Arc::new(
            TranscriptStore::open(
                dir.sub("t.db"),
                dir.sub("blobs"),
                TranscriptStoreConfig {
                    queue_capacity: capacity,
                    ..TranscriptStoreConfig::default()
                },
            )
            .expect("open test store"),
        );
        let sink = HostSnapshotWriteAdapter::new(store.clone());
        Self { sink, store }
    }

    fn close(self) {
        self.sink
            .drain_timeout(Duration::from_secs(10))
            .expect("drain");
        drop(self.sink);
        self.store.shutdown().expect("close store");
    }

    fn reopen(self, dir: &TempTestDir) -> Self {
        self.close();
        Self::open(dir, 1024)
    }
}

struct Resume<'a>(&'a TranscriptStore);

impl Drop for Resume<'_> {
    fn drop(&mut self) {
        self.0.set_block_writer_for_test(false);
    }
}

// 容量 4096 的下级队列能接完全部 2048 条。登记等待写线程，保持上级 FIFO 不动。
#[test]
fn imb_021_mixed_first_queue_receipts_and_timings() -> Check {
    let dir = TempTestDir::new_private("imb021-clock");
    let f = Fixture::open(&dir, 4096);
    let roots = [
        ("a", TimelineGeneration::new(21, 1)),
        ("b", TimelineGeneration::new(21, 2)),
    ];
    let mut queued = Vec::with_capacity(2048);
    let mut rejected = Vec::with_capacity(64);
    f.store.set_block_writer_for_test(true);
    let blocked = Resume(&f.store);
    for (root, g) in roots {
        f.sink.admit_execution(root, g, 0, "run").expect("admit");
    }
    for seq in 1..=1056 {
        for (root, g) in roots {
            let mut e = history_entry(g, seq);
            e.delta.subagent_session_id = seq.is_multiple_of(2).then(|| "child".into());
            let start = Instant::now();
            let accepted =
                f.sink
                    .submit_execution(root, Some("run"), e.stamp, e.merge_mode, e.delta);
            let ns = start.elapsed().as_nanos();
            assert_eq!(accepted, seq <= 1024);
            if accepted {
                queued.push(ns);
            } else {
                rejected.push(ns);
            }
            if seq == 1024 {
                assert!(f.store.recovery_snapshot(root)?.watermark.is_none());
            }
        }
    }
    assert_eq!((queued.len(), rejected.len()), (2048, 64));
    for (root, g) in roots {
        let receipt = f.store.write_failure(root).expect("synchronous rejection");
        assert_eq!(receipt.stage, FailureStage::AdapterRejected);
        assert_eq!(receipt.generation, g.encode_token());
        assert_eq!(receipt.seq, (1025, 1056));
        assert!(!receipt.accepted_failure);
        assert!(f.sink.try_flush_clean(root, g, 1056));
    }
    drop(blocked);
    queued.sort_unstable();
    eprintln!(
        "IMB-021 queued=2048 p50_ns={} p99_ns={} max_ns={} rejected_ns={rejected:?}",
        queued[1023], queued[2027], queued[2047]
    );
    assert!(f.sink.wait_queue_synced(Duration::from_secs(10)));
    for (root, g) in roots {
        let state = f.store.recovery_snapshot(root)?;
        let wm = state.watermark.expect("before successful next write");
        assert!(!state.is_dirty && wm.has_write_gap);
        assert_eq!((wm.generation, wm.last_event_seq), (g, 1024));
        f.sink
            .admit_execution(root, g, 1056, "next")
            .expect("next execution");
        let e = history_entry(g, 1057);
        assert!(
            f.sink
                .submit_execution(root, Some("next"), e.stamp, e.merge_mode, e.delta)
        );
        assert!(f.sink.try_flush_clean(root, g, 1057));
    }
    let f = f.reopen(&dir);
    for (root, g) in roots {
        let state = f.store.recovery_snapshot(root)?;
        let wm = state.watermark.expect("after successful next write");
        assert!(!state.is_dirty && wm.has_write_gap);
        assert_eq!((wm.generation, wm.last_event_seq), (g, 1057));
        for scope in [None, Some("child")] {
            let page = f.store.query_turns_page_scoped(
                root,
                g,
                scope,
                TurnPageDirection::ForwardFromFirst,
                None,
                1,
            )?;
            let odd = scope.is_none();
            let seq = (1_u64..=1024)
                .filter(|n| n.is_multiple_of(2) != odd)
                .chain(odd.then_some(1057));
            assert!(page.items.iter().map(|it| it.event_seq).eq(seq));
        }
    }
    f.close();
    Ok(())
}

const OLD: TimelineGeneration = TimelineGeneration::new(22, 1);
const CUT: TimelineGeneration = TimelineGeneration::new(22, 2);
const REUSED: TimelineGeneration = TimelineGeneration::new(22, 3);

impl Fixture {
    fn send(&self, g: TimelineGeneration, run: &str, turn: u32) -> bool {
        let mut e = history_entry(g, u64::from(turn) + 1);
        e.delta.turn_index = turn;
        e.delta.text_delta = Some(run.to_owned());
        self.sink
            .submit_execution("r", Some(run), e.stamp, e.merge_mode, e.delta)
    }

    fn seed(&self) {
        self.sink.admit_execution("r", OLD, 0, "old").expect("old");
        for turn in 0..4 {
            assert!(self.send(OLD, "old", turn));
            self.sink
                .record_turn_anchor("r", OLD, turn, &format!("turn-{turn}"));
        }
        assert!(self.sink.try_flush_clean("r", OLD, 4));
        self.sink.begin_change("r", Some((OLD, 2))).expect("seal");
        self.sink.flush_pending_keep_dirty("r").expect("flush old");
        assert!(!self.send(OLD, "old", 4));
    }

    // 空切片表示缺口位置未知。两处都缺时，额外用相反顺序拆成库内和内存两个来源。
    fn gap(&self, turns: &[u32]) {
        if turns.is_empty() {
            self.store
                .note_unknown_gap("r", OLD.encode_token(), FailureStage::Recovery);
        }
        for &turn in turns {
            let mut e = history_entry(OLD, u64::from(turn) + 5);
            e.delta.turn_index = turn;
            self.store.reserve_delta(e).reject();
        }
    }

    fn check_prefix(&self, g: TimelineGeneration, turns: u32, gap: bool, stored: bool) -> Check {
        let state = self.store.recovery_snapshot("r")?;
        let wm = state.watermark.expect("watermark");
        assert!(!state.is_dirty);
        assert_eq!((wm.generation, wm.has_write_gap), (g, gap));
        assert_eq!(
            (wm.last_event_seq, wm.next_turn_index),
            (u64::from(turns), turns)
        );
        let page =
            self.store
                .query_turns_page("r", g, TurnPageDirection::ForwardFromFirst, None, 4)?;
        assert_eq!(u32::try_from(page.items.len())?, turns);
        for (turn, item) in (0..turns).zip(page.items) {
            let seq = u64::from(turn) + 1;
            assert_eq!((item.generation, item.turn_index), (g, turn));
            assert_eq!((item.anchor_seq, item.event_seq), (seq, seq));
            assert_eq!(item.item_key, seq.to_string());
            assert_eq!(item.text, if g == REUSED { "fresh" } else { "old" });
        }
        let db =
            Connection::open_with_flags(self.store.db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let persisted: bool = db.query_row(
            "SELECT has_write_gap FROM transcript_sessions WHERE root_session_id='r' AND generation=?1",
            [g.encode_token()],
            |row| row.get(0),
        )?;
        assert_eq!(persisted, stored);
        for (table, count) in [
            ("transcript_events", turns),
            ("session_turn_anchors", turns),
            ("gap_ranges", u32::from(stored)),
        ] {
            let actual: (u32, u32) = db.query_row(
                &format!("SELECT count(*), count(*) FILTER (WHERE generation=?1) FROM {table}"),
                [g.encode_token()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(actual, (count, count), "{table}");
        }
        Ok(())
    }

    fn reject_commit(&self, stored: bool) -> Check {
        self.check_prefix(OLD, 4, true, stored)?;
        let before = self.store.write_failure("r");
        let db = Connection::open(self.store.db_path())?;
        db.execute_batch(
            "CREATE TABLE imb_parent(id INTEGER PRIMARY KEY);
             CREATE TABLE imb_pending(id INTEGER REFERENCES imb_parent(id) DEFERRABLE INITIALLY DEFERRED);
             CREATE TRIGGER imb_fault AFTER UPDATE OF generation ON transcript_sessions
             WHEN OLD.root_session_id='r' AND OLD.generation<>NEW.generation
             BEGIN INSERT INTO imb_pending VALUES(1); END;",
        )?;
        // 由存储端保留原始错误，排除更早的语句拒绝或队列失败。
        assert!(matches!(
            self.store.revert_session_turns("r", CUT, 2),
            Err(TranscriptError::Sqlite {
                context: "提交历史回退裁剪事务",
                source: rusqlite::Error::SqliteFailure(err, _),
            }) if err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
        ));
        assert_eq!(self.store.write_failure("r"), before);
        self.check_prefix(OLD, 4, true, stored)?;
        let pending: u32 = db.query_row("SELECT count(*) FROM imb_pending", [], |r| r.get(0))?;
        assert_eq!(pending, 0);
        db.execute_batch("DROP TRIGGER imb_fault; DROP TABLE imb_pending; DROP TABLE imb_parent;")?;
        Ok(())
    }

    fn reuse(&self) -> Check {
        self.sink
            .admit_execution("r", CUT, 2, "cut")
            .expect("resume prefix");
        self.sink.begin_change("r", None).expect("seal prefix");
        self.sink
            .flush_pending_keep_dirty("r")
            .expect("drain prefix");
        assert!(!self.send(CUT, "cut", 2));
        self.sink.delete_session_hard("r").expect("hard delete");
        assert!(self.store.recovery_snapshot("r")?.watermark.is_none());
        assert!(!self.send(CUT, "cut", 2));
        self.sink
            .admit_execution("r", REUSED, 0, "fresh")
            .expect("reuse");
        assert!(!self.send(OLD, "old", 0));
        assert!(self.send(REUSED, "fresh", 0));
        assert!(!self.send(REUSED, "fresh", 0));
        assert!(!self.send(CUT, "fresh", 1));
        assert!(!self.send(REUSED, "cut", 1));
        assert!(self.send(REUSED, "fresh", 1));
        for turn in 0..2 {
            self.sink
                .record_turn_anchor("r", REUSED, turn, &format!("new-{turn}"));
        }
        assert!(self.sink.try_flush_clean("r", REUSED, 2));
        self.sink
            .flush_pending_keep_dirty("r")
            .expect("fresh close");
        self.check_prefix(REUSED, 2, false, false)
    }
}

fn rollback_case(disk: Option<&[u32]>, memory: Option<&[u32]>, retain: bool) -> Check {
    let dir = TempTestDir::new_private("imb022-commit");
    let mut f = Fixture::open(&dir, 1024);
    f.seed();
    if let Some(turns) = disk {
        f.gap(turns);
        f = f.reopen(&dir);
        assert!(f.store.write_failure("r").is_none());
    }
    if let Some(turns) = memory {
        f.gap(turns);
        assert!(f.store.write_failure("r").is_some());
    }
    f.reject_commit(disk.is_some())?;
    if memory.is_none() {
        f = f.reopen(&dir);
        f.check_prefix(OLD, 4, true, true)?;
    }
    let report = f.sink.revert_session_turns("r", CUT, 2).expect("retry");
    assert_eq!(report.last_event_seq, 2);
    assert_eq!(
        report.preserved_anchors,
        [(0, "turn-0".to_owned()), (1, "turn-1".to_owned())]
    );
    assert!(f.store.write_failure("r").is_none());
    f.check_prefix(CUT, 2, retain, retain)?;
    f = f.reopen(&dir);
    f.check_prefix(CUT, 2, retain, retain)?;
    f.reuse()?;
    f = f.reopen(&dir);
    f.check_prefix(REUSED, 2, false, false)?;
    f.close();
    eprintln!("IMB-022 disk={disk:?} memory={memory:?} retained={retain} reuse=1");
    Ok(())
}

#[test]
fn imb_022_commit_rollback_reopen_and_reuse() -> Check {
    let cases: &[(&[u32], bool)] = &[(&[2], false), (&[1], true), (&[1, 2], true), (&[], true)];
    for &(turns, retain) in cases {
        rollback_case(None, Some(turns), retain)?;
        rollback_case(Some(turns), None, retain)?;
    }
    rollback_case(Some(&[1]), Some(&[2]), true)?;
    rollback_case(Some(&[2]), Some(&[1]), true)
}
