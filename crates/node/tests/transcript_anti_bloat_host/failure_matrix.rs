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

/// R1 互异短正文回归：256 条互不相同短正文 `ToolCall` 跨根经 5s 停机排空正常清脏、不触发 `revoke_closes`，
/// 重开后验证水位、无脏标、无缺口并经 `history_view` 逐字节无损读回全部原文。
#[test]
fn r1_unique_short_toolcalls_drain_clean_and_readback_lossless() -> Check {
    use auriga_protocol::{HistoryDetailParams, HistoryField, HistoryStatus};

    let dir = TempTestDir::new_private("r1-unique-short");
    let f = Fixture::open(&dir, 1024);
    let roots = [
        ("ua", TimelineGeneration::new(21, 11)),
        ("ub", TimelineGeneration::new(21, 12)),
    ];
    let per_root: u64 = 128;
    f.store.set_block_writer_for_test(true);
    let blocked = Resume(&f.store);
    for (root, g) in roots {
        f.sink.admit_execution(root, g, 0, "run").expect("admit");
    }
    for seq in 1..=per_root {
        for (root, g) in roots {
            let mut e = history_entry(g, seq);
            e.delta.text_delta = Some(format!("uniq-{root}-{seq:04}-界"));
            e.delta.subagent_session_id = seq.is_multiple_of(2).then(|| "child".into());
            assert!(
                f.sink
                    .submit_execution(root, Some("run"), e.stamp, e.merge_mode, e.delta)
            );
        }
    }
    for (root, g) in roots {
        assert!(f.sink.try_flush_clean(root, g, per_root));
    }
    drop(blocked);

    // 生产停机排空预算 5 秒内必须正常清脏完成且不撤销关闭资格。
    let drain_start = Instant::now();
    f.sink
        .drain_timeout(Duration::from_secs(5))
        .expect("unique short toolcalls must drain cleanly within 5s");
    let drain_ms = drain_start.elapsed().as_millis();
    assert!(!f.store.closes_revoked(), "不得触发 revoke_closes");
    drop(f.sink);
    f.store.shutdown().expect("close store");

    let f = Fixture::open(&dir, 512);
    for (root, g) in roots {
        let state = f.store.recovery_snapshot(root)?;
        let wm = state.watermark.expect("watermark after reopen");
        assert!(!state.is_dirty && !wm.has_write_gap);
        assert_eq!((wm.generation, wm.last_event_seq), (g, per_root));
        let view = f.store.history_view(root)?.expect("history view");
        assert!(!view.gap && view.boundary == per_root && view.generation == g);
        for seq in 1..=per_root {
            let expected = format!("uniq-{root}-{seq:04}-界");
            let (bytes, next, status) = view.detail(&HistoryDetailParams {
                session_id: root.into(),
                generation: g,
                subagent_session_id: seq.is_multiple_of(2).then(|| "child".into()),
                item_key: seq.to_string(),
                field: HistoryField::Message,
                revision: format!("{seq}-{seq}-0"),
                offset: 0,
            })?;
            assert_eq!(status, HistoryStatus::Complete);
            assert!(next.is_none());
            assert_eq!(bytes, expected.as_bytes());
        }
    }
    eprintln!("R1-UNIQUE-256 drain_ms={drain_ms} verified=256");
    f.close();
    Ok(())
}

/// IMB-021 Step 4 可控阻断未提交尾段一致性回归：
/// 先提交真实确认前缀 `1..=64`，再用可控阻断阻止尾段 `65..=128` 落盘并触发有限停机排空超时，
/// 严禁忽略 `shutdown()` 返回值、严禁凭单一脏标或水位不足放行，逐项核验：
/// 1) `drain_timeout` 超时失败且撤销关闭资格（`closes_revoked`）；
/// 2) `store.shutdown()` 明确返回 `DrainIncomplete`，`unfinished()` 精确上报两个受影响根、代际与未确认范围 `(65, 128)`；
/// 3) 重开后两根均严格满足 `is_dirty == true && has_write_gap == true && last_event_seq == 64 < 128`，
fn submit_unique_range(
    f: &Fixture,
    roots: &[(&str, TimelineGeneration)],
    range: std::ops::RangeInclusive<u64>,
) {
    for seq in range {
        for &(root, g) in roots {
            let mut e = history_entry(g, seq);
            e.delta.text_delta = Some(format!("timeout-uniq-{root}-{seq:04}-界"));
            e.delta.subagent_session_id = seq.is_multiple_of(2).then(|| "child".into());
            assert!(
                f.sink
                    .submit_execution(root, Some("run"), e.stamp, e.merge_mode, e.delta)
            );
        }
    }
}

///    `gap_ranges` 保留真实缺口区间，`1..=64` 确认前缀逐条逐字节读回无损，未确认区间 `65..=128` 绝不伪造可读。
#[test]
fn r1_unique_short_drain_timeout_preserves_gap_dirty_and_reopen_consistency() -> Check {
    let dir = TempTestDir::new_private("r1-unique-drain-timeout");
    let f = Fixture::open(&dir, 4096);
    let roots = [
        ("ta", TimelineGeneration::new(21, 21)),
        ("tb", TimelineGeneration::new(21, 22)),
    ];
    let committed_prefix: u64 = 64;
    let total_per_root: u64 = 128;

    // 阶段 1：写入并同步确认两根前缀 1..=64（主会话与子代理混排，互异短正文）。
    for (root, g) in roots {
        f.sink.admit_execution(root, g, 0, "run").expect("admit");
    }
    submit_unique_range(&f, &roots, 1..=committed_prefix);
    assert!(
        f.sink.wait_queue_synced(Duration::from_secs(10)),
        "确认前缀 1..=64 必须完整落盘"
    );

    // 阶段 2：暂停写线程并安装只拦截 event_seq > 64 事务的触发器，确保尾段 65..=128 无法落盘提交。
    f.store.set_block_writer_for_test(true);
    let blocked = Resume(&f.store);
    {
        let db = Connection::open(f.store.db_path())?;
        db.execute_batch(
            "CREATE TRIGGER imb021_block_tail BEFORE INSERT ON transcript_events
             WHEN NEW.event_seq > 64
             BEGIN SELECT RAISE(ABORT, 'synthetic tail commit block'); END;",
        )?;
    }

    submit_unique_range(&f, &roots, (committed_prefix + 1)..=total_per_root);
    for (root, g) in roots {
        assert!(f.sink.try_flush_clean(root, g, total_per_root));
    }

    // 写线程仍被阻断时，有限停机排空预算 80ms 必然超时并撤销未完成清脏资格。
    let timeout_budget = Duration::from_millis(80);
    let t0 = Instant::now();
    let drain_res = f.sink.drain_timeout(timeout_budget);
    let drain_elapsed_ms = t0.elapsed().as_millis();
    assert!(
        drain_res.is_err(),
        "写线程受阻时有限停机排空必须返回超时错误"
    );
    assert!(
        f.store.closes_revoked(),
        "排空超时后必须撤销未完成关闭资格（revoke_closes），严禁误清脏标记"
    );

    // 释放写线程阻塞，使写线程真实消费尾段并命中阻断失败；严禁丢弃 shutdown() 返回值。
    drop(blocked);
    drop(f.sink);
    let shutdown_res = f.store.shutdown();
    assert!(
        matches!(
            shutdown_res,
            Err(TranscriptError::DrainIncomplete {
                first_seq: 65,
                last_seq: 128
            })
        ),
        "存在真实未提交尾段时 store.shutdown() 必须返回 DrainIncomplete(65..=128)，实际={shutdown_res:?}"
    );

    // 核对停机前内存中上报的全部受影响根、代际与未确认范围。
    let unfinished = f.store.unfinished();
    assert_eq!(
        unfinished.len(),
        roots.len(),
        "两根均须出现在 unfinished 报告中：{unfinished:?}"
    );
    for (root, g) in roots {
        let receipt = unfinished
            .iter()
            .find(|(r, _)| r == root)
            .map(|(_, wf)| wf)
            .expect("missing root in unfinished");
        assert_eq!(receipt.generation, g.encode_token());
        assert_eq!(receipt.seq, (committed_prefix + 1, total_per_root));
    }
    drop(f.store);

    // 拆除测试阻断触发器，模拟正常重开展示库核验落盘状态。
    {
        let db = Connection::open(dir.sub("t.db"))?;
        db.execute_batch("DROP TRIGGER IF EXISTS imb021_block_tail;")?;
    }

    let reopened = Fixture::open(&dir, 512);
    let ro_db = Connection::open_with_flags(dir.sub("t.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut summary = Vec::new();
    for (root, g) in roots {
        summary.push(verify_reopened_gap_and_committed_prefix(
            &reopened,
            &ro_db,
            root,
            g,
            committed_prefix,
            total_per_root,
        )?);
    }
    drop(ro_db);
    eprintln!(
        "IMB-021-TAIL-BLOCKED budget_ms=80 elapsed_ms={drain_elapsed_ms} {}",
        summary.join(" ")
    );
    reopened.close();
    Ok(())
}

fn verify_reopened_gap_and_committed_prefix(
    reopened: &Fixture,
    ro_db: &Connection,
    root: &str,
    g: TimelineGeneration,
    committed_prefix: u64,
    total_per_root: u64,
) -> Result<String, Box<dyn std::error::Error>> {
    let snap = reopened.store.recovery_snapshot(root)?;
    let wm = snap.watermark.expect("watermark after reopen");
    assert!(snap.is_dirty, "{root} 存在未提交尾段时绝不得清脏");
    assert!(wm.has_write_gap, "{root} 必须持久保留 has_write_gap=true");
    assert_eq!(wm.generation, g, "{root} 代际必须严格一致");
    assert_eq!(
        wm.last_event_seq, committed_prefix,
        "{root} 水位必须精确停在已确认前缀 64（真实未提交尾段 65..=128）"
    );

    let gap_range: (i64, i64) = ro_db.query_row(
        "SELECT MIN(first_seq), MAX(last_seq) FROM gap_ranges WHERE root_session_id = ?1 AND generation = ?2",
        rusqlite::params![root, g.encode_token()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(
        gap_range,
        (
            i64::try_from(committed_prefix + 1)?,
            i64::try_from(total_per_root)?
        ),
        "{root} gap_ranges 必须记录精确未确认尾段区间"
    );

    let view = reopened.store.history_view(root)?.expect("history view");
    assert_eq!(view.generation, g);
    assert!(view.gap, "{root} history_view 必须暴露 gap=true");
    assert_eq!(view.boundary, committed_prefix);

    let mut verified_seqs = Vec::with_capacity(usize::try_from(committed_prefix)?);
    for scope in [None, Some("child")] {
        let page = reopened.store.query_turns_page_scoped(
            root,
            g,
            scope,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )?;
        let is_main = scope.is_none();
        let expected_seqs: Vec<u64> = (1..=committed_prefix)
            .filter(|n| n.is_multiple_of(2) != is_main)
            .collect();
        let actual_seqs: Vec<u64> = page.items.iter().map(|it| it.event_seq).collect();
        assert_eq!(
            actual_seqs, expected_seqs,
            "{root} scope={scope:?} 分页必须精确等于已确认前缀且不含未确认尾段"
        );
        for item in &page.items {
            let expected = format!("timeout-uniq-{root}-{:04}-界", item.event_seq);
            assert_eq!(
                item.text, expected,
                "{root} seq={} 已确认前缀原文必须逐字节无损",
                item.event_seq
            );
            verified_seqs.push(item.event_seq);
        }
    }
    verified_seqs.sort_unstable();
    assert_eq!(
        verified_seqs,
        (1..=committed_prefix).collect::<Vec<u64>>(),
        "{root} 确认前缀 1..=64 必须 100% 逐条读回核对"
    );
    verify_gap_detail_gate(reopened, root, g, committed_prefix, total_per_root)?;

    Ok(format!(
        "{root}:gen={}:dirty={}:gap={}:committed={}/{total_per_root}:unconfirmed={}..={total_per_root}",
        g.encode_token(),
        snap.is_dirty,
        wm.has_write_gap,
        wm.last_event_seq,
        committed_prefix + 1
    ))
}

fn verify_gap_detail_gate(
    reopened: &Fixture,
    root: &str,
    g: TimelineGeneration,
    committed_prefix: u64,
    total_per_root: u64,
) -> Check {
    use auriga_protocol::{HistoryDetailParams, HistoryField, HistoryStatus};
    let view = reopened.store.history_view(root)?.expect("history view");

    for seq in 1..=committed_prefix {
        let (bytes, next, status) = view.detail(&HistoryDetailParams {
            session_id: root.into(),
            generation: g,
            subagent_session_id: seq.is_multiple_of(2).then(|| "child".into()),
            item_key: seq.to_string(),
            field: HistoryField::Message,
            revision: format!("{seq}-{seq}-0"),
            offset: 0,
        })?;
        assert_eq!(
            (bytes.is_empty(), next, status),
            (true, None, HistoryStatus::WriteGap),
            "{root} 缺口会话读 detail 必须受 WriteGap 门控而不伪称 Complete"
        );
    }
    for seq in (committed_prefix + 1)..=total_per_root {
        let tail_read = view.detail(&HistoryDetailParams {
            session_id: root.into(),
            generation: g,
            subagent_session_id: seq.is_multiple_of(2).then(|| "child".into()),
            item_key: seq.to_string(),
            field: HistoryField::Message,
            revision: format!("{seq}-{seq}-0"),
            offset: 0,
        });
        assert!(
            tail_read.is_err(),
            "{root} 未确认尾段 seq={seq} 不得被读回为可用条目：{tail_read:?}"
        );
    }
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
