//! TRNS-002 / D-18. Run this binary alone with --ignored --test-threads=1 --nocapture.
//! Preload the real bounded queue behind its test gate. Timing is diagnostic only.
#![cfg(feature = "performance-probe")]

use auriga_protocol::{
    DeltaMergeMode, HISTORY_DETAIL_BYTES, HistoryDetailParams, HistoryField, HistoryStatus,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig, WriteAcceptance, performance,
};
use serde_json::json;
use std::{
    fs,
    num::NonZeroU64,
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const ROOT: &str = "d18-batch";
const GEN: TimelineGeneration = TimelineGeneration::new(412, 1);

#[derive(Clone, Copy)]
enum Stream {
    Tiny,
    Sparse,
    Long,
}

struct Input {
    entries: Vec<TranscriptDeltaEntry>,
    fields: [String; 3],
    received: usize,
}

fn input(kind: TimelineItemKind, stream: Stream, n: usize) -> Check<Input> {
    let mut entries = Vec::with_capacity(n);
    let mut fields: [String; 3] = std::array::from_fn(|_| String::new());
    let mut received = 0;
    for i in 0..n {
        let mut delta = json!({
            "itemKey": "step", "kind": kind, "turnIndex": 0, "isComplete": i + 1 == n
        });
        let field = if matches!(stream, Stream::Sparse) {
            i % 3
        } else {
            0
        };
        let mut chunk = format!("{field}-{i:03}界🌱\r\n");
        if matches!(stream, Stream::Long) {
            let size = 700_022 / n + usize::from(i < 700_022 % n);
            chunk.push_str(&"x".repeat(size - chunk.len() - 3));
            chunk.push_str("\t  ");
        }
        received += chunk.len();
        if field == 0 {
            fields[0].push_str(&chunk);
            delta["textDelta"] = json!(chunk);
        } else {
            // Input and output are independent snapshots. Omission retains the last one.
            let name = if field == 1 { "input" } else { "output" };
            delta["display"] = json!({(name): chunk});
            fields[field] = chunk;
        }
        entries.push(TranscriptDeltaEntry {
            root_session_id: ROOT.into(),
            stamp: TimelineEventStamp::try_in_place_update(
                GEN,
                NonZeroU64::new(u64::try_from(i + 1)?).ok_or("sequence")?,
                NonZeroU64::MIN,
            )?,
            merge_mode: DeltaMergeMode::Append,
            delta: serde_json::from_value(delta)?,
        });
    }
    if matches!(stream, Stream::Long) {
        assert_eq!(received, 700_022);
    }
    Ok(Input {
        entries,
        fields,
        received,
    })
}

fn check_readback(
    store: &TranscriptStore,
    kind: TimelineItemKind,
    n: usize,
    fields: &[String; 3],
) -> Check<usize> {
    let seq = u64::try_from(n)?;
    let snapshot = store.recovery_snapshot(ROOT)?;
    let water = snapshot.watermark.ok_or("watermark")?;
    assert!(!snapshot.is_dirty && !water.has_write_gap && store.write_failure(ROOT).is_none());
    assert_eq!((water.generation, water.last_event_seq), (GEN, seq));
    let view = store.history_view(ROOT)?.ok_or("history")?;
    assert!(!view.gap && view.boundary == seq && view.generation == GEN);
    let mut rows = Vec::new();
    let next = view.scan(None, true, (0, 0), (0, 0), |row| {
        rows.push(row);
        rows.len() == 1
    })?;
    assert!(next.is_none());
    let [row] = rows.as_slice() else {
        return Err("row count".into());
    };
    assert!(row.kind == kind && row.item_key == "step" && row.is_complete);
    assert_eq!(row.merge_mode, DeltaMergeMode::Append);
    let revision = format!("1-{n}-0");
    assert_eq!(row.revision(), revision);
    let origins = view.fulltext_origins(row)?;
    let mut checked = 0;
    for (field, expected) in [
        HistoryField::Message,
        HistoryField::ToolInput,
        HistoryField::ToolOutput,
    ]
    .into_iter()
    .zip(fields)
    {
        assert_eq!(
            origins.has(field),
            kind != TimelineItemKind::AssistantMessage && !expected.is_empty()
        );
        let mut offset = 0;
        while offset < expected.len() {
            let (bytes, next, status) = view.detail(&HistoryDetailParams {
                session_id: ROOT.into(),
                generation: GEN,
                subagent_session_id: None,
                item_key: "step".into(),
                field,
                revision: revision.clone(),
                offset: offset as u64,
            })?;
            assert_eq!(status, HistoryStatus::Complete);
            assert!((1..=HISTORY_DETAIL_BYTES).contains(&bytes.len()));
            let end = offset + bytes.len();
            assert!(
                expected
                    .as_bytes()
                    .get(offset..end)
                    .is_some_and(|p| p == bytes)
            );
            assert_eq!(next, (end < expected.len()).then_some(end as u64));
            checked += bytes.len();
            offset = end;
        }
    }
    Ok(checked)
}

struct Resume<'a>(&'a TranscriptStore);
impl Drop for Resume<'_> {
    fn drop(&mut self) {
        self.0.set_block_writer_for_test(false);
    }
}

fn measure(name: &str, kind: TimelineItemKind, stream: Stream, n: usize) -> Check<bool> {
    let Input {
        entries,
        fields,
        received,
    } = input(kind, stream, n)?;
    let dir = std::env::temp_dir().join(format!(
        "d18-batch-{:016x}",
        auriga_platform::random::generate_host_boot_id()?
    ));
    fs::create_dir(&dir)?;
    let config = TranscriptStoreConfig::default();
    assert_eq!(config.flush_window, Duration::from_millis(50));
    assert_eq!(config.max_batch_size, 64);
    assert!(n <= config.queue_capacity);
    let store = TranscriptStore::open(dir.join("transcript.db"), dir.join("blobs"), config)?;
    store.mark_session_active(ROOT)?;
    let mut latency = Vec::with_capacity(n);
    performance::begin();
    store.set_block_writer_for_test(true);
    let resume = Resume(&store);
    let start = Instant::now();
    for entry in entries {
        let t = Instant::now();
        let result = store.append_delta(entry)?;
        latency.push(t.elapsed().as_nanos());
        assert_eq!(result, WriteAcceptance::Queued);
    }
    // This counts accepted events waiting for processing, including a possibly parked receiver.
    assert_eq!(performance::batch_counts(), (0, 0));
    let reserved = store.in_flight_bytes_for_test();
    assert!(reserved <= 32 * 1024 * 1024);
    assert_eq!(reserved == 0, kind == TimelineItemKind::AssistantMessage);
    let drain = Instant::now();
    drop(resume);
    store.flush_pending_keep_dirty(ROOT)?;
    let elapsed = start.elapsed();
    let drain_us = drain.elapsed().as_micros();
    let (batches, commits) = performance::batch_counts();
    let transactions = performance::transactions();
    let trace = performance::batch_trace();
    assert_eq!(trace.iter().map(|r| r.events).sum::<usize>(), n);
    assert_eq!(
        transactions,
        [
            batches,
            commits,
            0,
            if kind == TimelineItemKind::AssistantMessage {
                0
            } else {
                n
            },
            1
        ]
    );
    println!(
        "D18-TRACE {}",
        json!({"case":name,"transactions":transactions,"trace":trace})
    );
    assert_eq!(performance::receipt_counts(), [n, 0]);
    let valid_causes = trace.iter().enumerate().all(|(idx, b)| match b.cause {
        "capacity" => b.events == config.max_batch_size,
        "timeout" | "window" => {
            b.events < config.max_batch_size
                && b.flush_us - b.first_us >= config.flush_window.as_micros()
        }
        "drain" => idx + 1 == trace.len() && b.events < config.max_batch_size,
        _ => false,
    });
    let (writes, decoded) = performance::finish();
    let released = store.in_flight_bytes_for_test();
    assert_eq!(released, 0);
    store.flush_session_clean(ROOT)?;
    let checked = check_readback(&store, kind, n, &fields)?;
    store.shutdown()?;
    drop(store);
    fs::remove_dir_all(&dir)?;
    latency.sort_unstable();
    println!(
        "D18-BATCH {}",
        json!({
            "case":name, "events":n, "batches":batches, "commits":commits,
            "elapsed_us":elapsed.as_micros(), "drain_us":drain_us,
            "events_per_s":(n as u128) * 1_000_000_000 / elapsed.as_nanos().max(1),
            "submit_p50_ns":latency[n.div_ceil(2)-1],
            "submit_p95_ns":latency[(95*n).div_ceil(100)-1], "submit_max_ns":latency[n-1],
            "pending_before_release":latency.len(), "pending_after_drain":0, "gap":false,
            "reserved_bytes":reserved, "after_drain_bytes":released, "received_bytes":received,
            "object_writes":writes.len(), "object_bytes":writes.iter().map(|(_,n)| n).sum::<u64>(),
            "write_decoded":decoded,"checked_bytes":checked,"revision":format!("1-{n}-0"),"watermark":n
        })
    );
    // A timer may close a partial batch. Exact size/time boundaries have separate writer tests.
    Ok(valid_causes
        && batches == commits
        && (n.div_ceil(config.max_batch_size)..n).contains(&commits))
}

#[test]
#[ignore = "Process-wide measurements. Run this test alone with --test-threads=1 --nocapture"]
fn d18_batch_write_profile() -> Check {
    use TimelineItemKind::{AssistantMessage, ToolCall, Unknown};
    let mut failures = Vec::new();
    for (name, kind, stream, n) in [
        ("assistant", AssistantMessage, Stream::Tiny, 256),
        ("tool", ToolCall, Stream::Tiny, 256),
        ("unknown", Unknown, Stream::Tiny, 256),
        ("tool-sparse", ToolCall, Stream::Sparse, 192),
        ("tool-long", ToolCall, Stream::Long, 128),
    ] {
        if !measure(name, kind, stream, n)? {
            failures.push(name);
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected transaction counts: {failures:?}"
    );
    Ok(())
}

/// 互异短正文负载诊断基准（256 / 2048 条，每条不同 itemKey 与正文，不命中 CAS 复用）。
/// 仅输出完整配置、批量提交与重开读回原始证据，不新设 2048 条 5s 排空门槛。
#[allow(clippy::too_many_lines)]
fn measure_unique_short(name: &str, n: usize) -> Check {
    let dir = std::env::temp_dir().join(format!(
        "d18-uniq-{name}-{:016x}",
        auriga_platform::random::generate_host_boot_id()?
    ));
    fs::create_dir(&dir)?;
    let mut config = TranscriptStoreConfig::default();
    if config.queue_capacity < n {
        config.queue_capacity = n;
    }
    let mut entries = Vec::with_capacity(n);
    let mut expected = Vec::with_capacity(n);
    for i in 0..n {
        let body = format!("uniq-short-{name}-{i:04}-payload");
        let item_key = format!("u-{i:04}");
        let delta = json!({
            "itemKey": item_key,
            "kind": TimelineItemKind::ToolCall,
            "turnIndex": 0,
            "isComplete": true,
            "textDelta": body,
        });
        let seq = NonZeroU64::new(u64::try_from(i + 1)?).ok_or("sequence")?;
        entries.push(TranscriptDeltaEntry {
            root_session_id: ROOT.into(),
            stamp: TimelineEventStamp::try_in_place_update(GEN, seq, seq)?,
            merge_mode: DeltaMergeMode::Append,
            delta: serde_json::from_value(delta)?,
        });
        expected.push((item_key, body));
    }

    let db_path = dir.join("transcript.db");
    let blobs_dir = dir.join("blobs");
    let store = TranscriptStore::open(&db_path, &blobs_dir, config)?;
    store.mark_session_active(ROOT)?;
    let mut latency = Vec::with_capacity(n);
    performance::begin();
    store.set_block_writer_for_test(true);
    let resume = Resume(&store);
    let start = Instant::now();
    for entry in entries {
        let t = Instant::now();
        let accepted = store.append_delta(entry)?;
        latency.push(t.elapsed().as_nanos());
        assert_eq!(accepted, WriteAcceptance::Queued);
    }
    let enqueue_us = start.elapsed().as_micros();
    let drain_start = Instant::now();
    drop(resume);
    store.flush_pending_keep_dirty(ROOT)?;
    let drain_us = drain_start.elapsed().as_micros();
    let clean_start = Instant::now();
    store.flush_session_clean(ROOT)?;
    let clean_us = clean_start.elapsed().as_micros();
    let (batches, commits) = performance::batch_counts();
    let transactions = performance::transactions();
    let (writes, decoded) = performance::finish();
    let shutdown_start = Instant::now();
    store.shutdown()?;
    drop(store);
    let shutdown_us = shutdown_start.elapsed().as_micros();

    let reopen_start = Instant::now();
    let reopened = TranscriptStore::open(&db_path, &blobs_dir, config)?;
    let reopen_us = reopen_start.elapsed().as_micros();
    let snap = reopened.recovery_snapshot(ROOT)?;
    let water = snap.watermark.ok_or("watermark")?;
    assert!(!snap.is_dirty && !water.has_write_gap && reopened.write_failure(ROOT).is_none());
    assert_eq!((water.generation, water.last_event_seq), (GEN, n as u64));

    let readback_start = Instant::now();
    let view = reopened.history_view(ROOT)?.ok_or("history")?;
    let mut rows = Vec::with_capacity(n);
    let mut cursor = (0u32, 0i64);
    loop {
        let mut page = Vec::new();
        let next = view.scan(None, true, cursor, (0, 0), |row| {
            if page.len() >= 128 {
                return false;
            }
            page.push(row);
            true
        })?;
        rows.extend(page);
        let Some(next_cursor) = next else {
            break;
        };
        cursor = next_cursor;
    }
    assert_eq!(rows.len(), n);
    let mut checked_bytes = 0usize;
    for (row, (exp_key, exp_body)) in rows.iter().zip(&expected) {
        assert_eq!(row.item_key, *exp_key);
        let (bytes, next, status) = view.detail(&HistoryDetailParams {
            session_id: ROOT.into(),
            generation: GEN,
            subagent_session_id: None,
            item_key: row.item_key.clone(),
            field: HistoryField::Message,
            revision: row.revision(),
            offset: 0,
        })?;
        assert_eq!(status, HistoryStatus::Complete);
        assert!(next.is_none());
        assert_eq!(bytes, exp_body.as_bytes());
        checked_bytes += bytes.len();
    }
    let readback_us = readback_start.elapsed().as_micros();
    drop(view);
    reopened.shutdown()?;
    drop(reopened);
    fs::remove_dir_all(&dir)?;

    latency.sort_unstable();
    println!(
        "D18-UNIQUE-PROFILE {}",
        json!({
            "case": name,
            "events": n,
            "config": {
                "flush_window_ms": config.flush_window.as_millis(),
                "max_batch_size": config.max_batch_size,
                "queue_capacity": config.queue_capacity,
                "zstd_compression_level": config.zstd_compression_level,
            },
            "batches": batches,
            "commits": commits,
            "transactions": transactions,
            "enqueue_us": enqueue_us,
            "drain_us": drain_us,
            "clean_us": clean_us,
            "shutdown_us": shutdown_us,
            "reopen_us": reopen_us,
            "readback_us": readback_us,
            "total_write_us": enqueue_us + drain_us + clean_us,
            "us_per_unique_blob": drain_us / (writes.len().max(1) as u128),
            "submit_p50_ns": latency[n.div_ceil(2) - 1],
            "submit_p95_ns": latency[(95 * n).div_ceil(100) - 1],
            "submit_max_ns": latency[n - 1],
            "object_writes": writes.len(),
            "object_bytes": writes.iter().map(|(_, b)| b).sum::<u64>(),
            "write_decoded": decoded,
            "checked_bytes": checked_bytes,
            "watermark": n
        })
    );
    assert_eq!(writes.len(), n);
    assert_eq!(batches, commits);
    Ok(())
}

#[test]
#[ignore = "Process-wide measurements. Run this test alone with --test-threads=1 --nocapture"]
fn d18_unique_short_workload_profile() -> Check {
    measure_unique_short("uniq256", 256)?;
    measure_unique_short("uniq2048", 2048)?;
    Ok(())
}
