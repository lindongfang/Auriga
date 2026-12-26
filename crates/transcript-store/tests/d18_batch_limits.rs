//! Observe the real writer through FIFO barriers. One isolated process owns the counters.
#![cfg(feature = "performance-probe")]
use auriga_protocol::{DeltaMergeMode, TimelineEventStamp, TimelineGeneration, TimelineItemKind};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptError, TranscriptStore, TranscriptStoreConfig, WriteAcceptance,
    performance,
};
use std::{
    fs,
    num::NonZeroU64,
    path::PathBuf,
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const GENERATION: TimelineGeneration = TimelineGeneration::new(11, 1);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Check<Self> {
        let dir = std::env::temp_dir().join(format!(
            "d18-window-{:016x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
    fn open(&self, window: Duration) -> Check<TranscriptStore> {
        Ok(TranscriptStore::open(
            self.0.join("transcript.db"),
            self.0.join("blobs"),
            TranscriptStoreConfig {
                flush_window: window,
                ..Default::default()
            },
        )?)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn event(root: &str, kind: TimelineItemKind, seq: u64) -> Check<TranscriptDeltaEntry> {
    Ok(TranscriptDeltaEntry {
        root_session_id: root.into(),
        stamp: TimelineEventStamp::try_in_place_update(
            GENERATION,
            NonZeroU64::new(seq).ok_or("zero")?,
            NonZeroU64::MIN,
        )?,
        merge_mode: DeltaMergeMode::Append,
        delta: serde_json::from_value(
            serde_json::json!({"kind":kind,"itemKey":"item","turnIndex":0,"textDelta":format!("∆{seq}"),"isComplete":false}),
        )?,
    })
}

fn send(store: &TranscriptStore, entry: TranscriptDeltaEntry) -> Check {
    assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
    Ok(())
}

fn report(label: &str, expected: &[usize], counts: [usize; 5]) {
    let trace = performance::batch_trace();
    let actual = performance::transactions();
    let receipts = performance::receipt_counts();
    let failed = if counts[2] == 0 {
        0
    } else {
        *expected.last().expect("failed batch")
    };
    assert_eq!(receipts, [expected.iter().sum::<usize>() - failed, failed]);
    let _ = performance::finish();
    println!(
        "D18-WINDOW {}",
        serde_json::json!({"case":label,"trace":trace,"transactions":actual,"receipts":receipts})
    );
    assert_eq!(trace.iter().map(|r| r.events).collect::<Vec<_>>(), expected);
    assert_eq!(actual, counts);
}

const HELD: Duration = Duration::from_secs(30);

fn limits(kind: TimelineItemKind) -> Check {
    for (n, split, sizes) in [
        (2, false, &[2][..]),
        (2, true, &[1, 1][..]),
        (65, false, &[64, 1][..]),
    ] {
        let root = Fixture::new()?;
        let store = root.open(HELD)?;
        performance::begin();
        for seq in 1..=n {
            send(&store, event("a", kind, seq)?)?;
            if split && seq == 1 {
                store.flush_pending_keep_dirty("a")?;
            }
        }
        let fence = store.run_idle_maintenance(1)?;
        assert_eq!(fence.skip_reason, Some("pending_batch"));
        let water = store
            .recovery_snapshot("a")?
            .watermark
            .map(|w| w.last_event_seq);
        assert_eq!(
            water,
            if split {
                Some(1)
            } else if n == 65 {
                Some(64)
            } else {
                None
            }
        );
        assert!(store.in_flight_bytes_for_test() > 0);
        store.flush_pending_keep_dirty("a")?;
        let batches = sizes.len();
        report(
            &format!("{kind:?}-{n}-split-{split}"),
            sizes,
            [
                batches,
                batches,
                0,
                usize::try_from(n)?,
                1 + usize::from(split),
            ],
        );
        assert_eq!(store.in_flight_bytes_for_test(), 0);
        assert_eq!(
            store
                .recovery_snapshot("a")?
                .watermark
                .ok_or("water")?
                .last_event_seq,
            n
        );
        store.shutdown()?;
    }
    Ok(())
}

fn timeout_then_shutdown() -> Check {
    let root = Fixture::new()?;
    let store = root.open(TranscriptStoreConfig::default().flush_window)?;
    performance::begin();
    send(&store, event("a", TimelineItemKind::ToolCall, 1)?)?;
    // No flush command. Wait for an observed commit, not a guess about the scheduler.
    let end = Instant::now() + Duration::from_secs(10);
    while performance::batch_counts().1 == 0 {
        assert!(Instant::now() < end, "missing automatic flush");
        std::thread::park_timeout(Duration::from_millis(10));
    }
    assert_eq!(
        store
            .recovery_snapshot("a")?
            .watermark
            .ok_or("water")?
            .last_event_seq,
        1
    );
    send(&store, event("a", TimelineItemKind::ToolCall, 2)?)?;
    store.shutdown()?;
    let trace = performance::batch_trace();
    assert!(matches!(trace[0].cause, "window" | "timeout"));
    report("automatic-and-stop", &[1, 1], [2, 2, 0, 2, 1]);
    assert_eq!(store.in_flight_bytes_for_test(), 0);
    let new_store = root.open(HELD)?;
    assert_eq!(
        new_store
            .recovery_snapshot("a")?
            .watermark
            .ok_or("stop")?
            .last_event_seq,
        2
    );
    new_store.shutdown()?;
    Ok(())
}

fn rollback() -> Check {
    let root = Fixture::new()?;
    let store = root.open(HELD)?;
    for sid in ["a", "0-affected", "control"] {
        send(&store, event(sid, TimelineItemKind::ToolCall, 1)?)?;
    }
    store.flush_pending_keep_dirty("a")?;
    // A database refusal on the second update must undo both events and new segments.
    let conn = rusqlite::Connection::open(root.0.join("transcript.db"))?;
    conn.execute_batch("CREATE TRIGGER stop_second BEFORE UPDATE OF event_seq ON transcript_events WHEN NEW.event_seq=3 BEGIN SELECT RAISE(ABORT,'controlled rollback'); END;")?;
    performance::begin();
    send(&store, event("0-affected", TimelineItemKind::ToolCall, 2)?)?;
    for seq in [2, 3] {
        send(&store, event("a", TimelineItemKind::ToolCall, seq)?)?;
    }
    assert!(store.flush_pending_keep_dirty("a").is_err());
    report("rollback", &[3], [1, 0, 1, 2, 1]);
    assert_eq!(store.write_failure("0-affected").ok_or("peer")?.seq, (2, 2));
    assert_eq!(store.in_flight_bytes_for_test(), 0);
    let failure = store.write_failure("a").ok_or("gap")?;
    assert!(failure.accepted_failure && failure.seq == (2, 3));
    assert!(store.write_failure("control").is_none());
    let segments: i64 = conn.query_row(
        "SELECT count(*) FROM history_segments WHERE root_session_id='a' AND field='raw_message'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(segments, 1);
    drop(conn);
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete {
            first_seq: 2,
            last_seq: 2 | 3
        })
    ));
    let reopened = root.open(HELD)?;
    for sid in ["a", "0-affected", "control"] {
        let state = reopened.recovery_snapshot(sid)?;
        let water = state.watermark.ok_or("lost prefix")?;
        assert_eq!(
            (water.last_event_seq, water.has_write_gap),
            (1, sid != "control")
        );
    }
    reopened.shutdown()?;
    Ok(())
}

fn conflict() -> Check {
    let root = Fixture::new()?;
    let store = root.open(HELD)?;
    send(&store, event("a", TimelineItemKind::ToolCall, 1)?)?;
    send(&store, event("a", TimelineItemKind::ToolCall, 2)?)?;
    let mut other = event("a", TimelineItemKind::ToolCall, 3)?;
    other.delta.subagent_session_id = Some("other".into());
    send(&store, other)?;
    assert!(store.flush_pending_keep_dirty("a").is_err());
    assert_eq!(store.write_failure("a").ok_or("scope")?.seq, (3, 3));
    assert_eq!(
        store
            .recovery_snapshot("a")?
            .watermark
            .ok_or("prefix")?
            .last_event_seq,
        2
    );
    assert_eq!(store.in_flight_bytes_for_test(), 0);
    assert!(store.shutdown().is_err());
    Ok(())
}

#[test]
fn d18_batch_windows_and_rollback() -> Check {
    generation_boundary()?;
    interleaved_order()?;
    limits(TimelineItemKind::ToolCall)?;
    limits(TimelineItemKind::Unknown)?;
    timeout_then_shutdown()?;
    rollback()?;
    conflict()
}

fn interleaved_order() -> Check {
    use TimelineItemKind::{AssistantMessage, ToolCall};
    for (middle_kind, other_seq, last_seq, reject) in [
        (ToolCall, 2, 3, false),
        (ToolCall, 3, 2, true),
        (AssistantMessage, 2, 2, true),
    ] {
        let root = Fixture::new()?;
        let store = root.open(HELD)?;
        performance::begin();
        send(&store, event("a", ToolCall, 1)?)?;
        let mut other = event("a", middle_kind, other_seq)?;
        other.delta.item_key = "second".into();
        other.stamp = TimelineEventStamp::try_in_place_update(
            GENERATION,
            NonZeroU64::new(other_seq).ok_or("seq")?,
            NonZeroU64::new(2).ok_or("anchor")?,
        )?;
        send(&store, other)?;
        send(&store, event("a", ToolCall, last_seq)?)?;
        let result = store.flush_pending_keep_dirty("a");
        let failed = store.write_failure("a");
        let water = store.recovery_snapshot("a")?.watermark.ok_or("watermark")?;
        assert_eq!(
            result.is_err(),
            reject,
            "anchor 1 after event {other_seq}, incoming {last_seq}"
        );
        assert_eq!(
            water.last_event_seq,
            if reject { other_seq } else { last_seq }
        );
        assert_eq!(
            failed.map(|g| g.seq),
            reject.then_some((last_seq, last_seq))
        );
        assert_eq!(store.in_flight_bytes_for_test(), 0);
        if reject {
            report(
                "late-anchor",
                &[2, 1],
                [2, 1, 1, 1 + usize::from(middle_kind == ToolCall), 1],
            );
        } else {
            report("interleaved", &[3], [1, 1, 0, 3, 1]);
            // Identical replay is idempotent. A conflicting replay may never mask the original.
            send(&store, event("a", ToolCall, last_seq)?)?;
            store.flush_pending_keep_dirty("a")?;
            assert!(store.write_failure("a").is_none());
            let mut collision = event("a", ToolCall, last_seq)?;
            collision.delta.text_delta = Some("changed".into());
            send(&store, collision)?;
            assert!(store.flush_pending_keep_dirty("a").is_err());
        }
        assert!(store.shutdown().is_err());
    }
    Ok(())
}

fn generation_boundary() -> Check {
    let root = Fixture::new()?;
    let store = root.open(HELD)?;
    send(&store, event("a", TimelineItemKind::ToolCall, 1)?)?;
    send(&store, event("a", TimelineItemKind::ToolCall, 2)?)?;
    let mut wrong = event("a", TimelineItemKind::ToolCall, 1)?;
    wrong.stamp =
        TimelineEventStamp::try_new_anchor(TimelineGeneration::new(11, 2), NonZeroU64::MIN)?;
    send(&store, wrong)?;
    assert!(
        store.flush_pending_keep_dirty("a").is_err(),
        "unregistered generation change"
    );
    let water = store.recovery_snapshot("a")?.watermark.ok_or("prefix")?;
    assert_eq!((water.generation, water.last_event_seq), (GENERATION, 2));
    let failure = store.write_failure("a").ok_or("generation")?;
    assert_eq!(
        failure.generation,
        TimelineGeneration::new(11, 2).encode_token()
    );
    assert_eq!(failure.seq, (1, 1));
    assert_eq!(store.in_flight_bytes_for_test(), 0);
    assert!(store.shutdown().is_err());
    Ok(())
}
