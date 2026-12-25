//! TRNS-002 / IMB-024 / IMB-025. Replay identical sparse updates with and without drains.
use auriga_protocol::{
    DeltaMergeMode::{Append, Replace},
    HistoryDetailParams, HistoryField, HistoryStatus, TimelineEventStamp, TimelineGeneration,
    TimelineItemKind,
};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig, WriteAcceptance,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value::Null, json};
use sha2::{Digest, Sha256};
use std::{fs, num::NonZeroU64, path::PathBuf, time::Duration};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const GEN: TimelineGeneration = TimelineGeneration::new(539, 1);
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nD18-batch";
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// One item key across four scopes. Each root has its own sequence space.
#[derive(Clone, Copy)]
struct Target {
    root: &'static str,
    sub: Option<&'static str>,
    anchor: u64,
    last: u64,
    kind: TimelineItemKind,
}
const MAIN: Target = Target {
    root: "a",
    sub: None,
    anchor: 1,
    last: 10,
    kind: TimelineItemKind::ToolCall,
};
const CHILD: Target = Target {
    sub: Some("child"),
    anchor: 2,
    last: 9,
    ..MAIN
};
const OTHER: Target = Target {
    root: "b",
    sub: Some("child"),
    last: 8,
    kind: TimelineItemKind::Unknown,
    ..MAIN
};
const MEDIA: Target = Target {
    root: "b",
    anchor: 2,
    last: 7,
    ..MAIN
};

fn submit(store: &TranscriptStore, drain: bool) -> Check {
    let encoded = STANDARD.encode(PNG);
    let first = format!("ge/png;base64,{}", &encoded[..16]);
    let rest = format!("{} after", &encoded[16..]);
    for (target, seq, mode, body, display) in [
        (
            MAIN,
            1,
            Replace,
            Some("draft"),
            json!({"input":"old","status":"busy"}),
        ),
        (OTHER, 1, Replace, Some("old"), Null),
        (
            CHILD,
            2,
            Replace,
            Some("子"),
            json!({"input":"old","output":"old"}),
        ),
        (MAIN, 3, Append, Some("!"), json!({"output":"old"})),
        (MEDIA, 2, Replace, Some("before data:ima"), Null),
        (MEDIA, 3, Append, Some(first.as_str()), Null),
        (CHILD, 4, Append, None, json!({"input":""})),
        (MAIN, 5, Replace, Some("主"), json!({"input":"main"})),
        (OTHER, 4, Replace, Some("新"), Null),
        (MEDIA, 5, Append, None, json!({"input":"kept"})),
        (MAIN, 6, Replace, None, json!({"output":"","status":"done"})),
        (
            CHILD,
            7,
            Replace,
            None,
            json!({"output":"final","status":"done"}),
        ),
        (MEDIA, 6, Append, Some(rest.as_str()), Null),
        (MAIN, 8, Append, Some("\r\n"), Null),
        (MEDIA, 7, Replace, None, json!({"status":"done"})),
        (CHILD, 9, Append, Some("\t "), Null),
        (OTHER, 8, Append, Some("🌱"), Null),
        (MAIN, 10, Append, Some("末"), Null),
    ] {
        let entry = TranscriptDeltaEntry {
            root_session_id: target.root.into(),
            stamp: TimelineEventStamp::try_in_place_update(
                GEN,
                NonZeroU64::new(seq).ok_or("sequence")?,
                NonZeroU64::new(target.anchor).ok_or("anchor")?,
            )?,
            merge_mode: mode,
            delta: serde_json::from_value(json!({
                "itemKey":"same", "kind":target.kind, "turnIndex":0,
                "subagentSessionId":target.sub, "isComplete":seq == target.last,
                "textDelta":body, "display":display
            }))?,
        };
        assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
        if drain {
            store.flush_pending_keep_dirty(target.root)?;
        }
    }
    Ok(())
}

fn verify_sources(store: &TranscriptStore, root: &str, anchor: u64, supplied: [i64; 4]) -> Check {
    // Revisions advance on sparse status changes. Field sources must not advance with them.
    let db = Connection::open_with_flags(store.db_path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let stamps = db.query_row(
        "SELECT json_extract(payload_json,'$.aurigaOriginalsV1.body.epoch'),
                json_extract(payload_json,'$.aurigaOriginalsV1.body.supplied'),
                coalesce(json_extract(payload_json,'$.aurigaOriginalsV1.input.supplied'),0),
                coalesce(json_extract(payload_json,'$.aurigaOriginalsV1.output.supplied'),0)
           FROM transcript_events WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3",
        params![root, GEN.encode_token(), i64::try_from(anchor)?],
        |r| Ok([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
    )?;
    assert_eq!(stamps, supplied);
    Ok(())
}

fn verify(
    store: &TranscriptStore,
    target: Target,
    fields: [Option<&str>; 3],
    supplied: [i64; 4],
) -> Check {
    let Target {
        root,
        sub,
        anchor,
        last,
        kind,
    } = target;
    let view = store.history_view(root)?.ok_or("missing snapshot")?;
    let mut rows = Vec::new();
    let next = view.scan(sub, true, (0, 0), (0, 0), |row| {
        rows.push(row);
        rows.len() == 1
    })?;
    assert!(next.is_none());
    let [item] = rows.as_slice() else {
        return Err("item count".into());
    };
    assert!(item.root_session_id == root && item.generation == GEN && item.kind == kind);
    assert!(item.subagent_session_id.as_deref() == sub && item.item_key == "same");
    assert!(item.is_complete && item.merge_mode == Replace);
    assert_eq!(item.revision(), format!("{anchor}-{last}-0"));
    assert_eq!(
        item.text.len(),
        fields[0].unwrap_or_default().len(),
        "preview bytes root={root} anchor={anchor}"
    );
    let facts = item.display.as_deref();
    let tool = kind == TimelineItemKind::ToolCall;
    assert_eq!(
        facts.and_then(|d| d.status.as_deref()),
        tool.then_some("done")
    );
    assert_eq!(facts.and_then(|d| d.input.as_deref()), fields[1]);
    assert_eq!(facts.and_then(|d| d.output.as_deref()), fields[2]);

    verify_sources(store, root, anchor, supplied)?;
    let origins = view.fulltext_origins(item)?;
    let latest = store.history_view(root)?.ok_or("latest")?;
    for (field, expected) in [
        HistoryField::Message,
        HistoryField::ToolInput,
        HistoryField::ToolOutput,
    ]
    .into_iter()
    .zip(fields)
    {
        assert_eq!(origins.has(field), expected.is_some());
        let mut p = HistoryDetailParams {
            session_id: root.into(),
            generation: GEN,
            subagent_session_id: sub.map(str::to_owned),
            item_key: item.item_key.clone(),
            revision: item.revision(),
            field,
            offset: 0,
        };
        let Some(expected) = expected else {
            assert!(view.detail(&p).is_err());
            continue;
        };
        loop {
            let (bytes, next, status) = view.pending_detail(&p)?.confirm(&latest)?;
            assert_eq!(status, HistoryStatus::Complete);
            let start = usize::try_from(p.offset)?;
            let end = start + bytes.len();
            assert!(
                expected
                    .as_bytes()
                    .get(start..end)
                    .is_some_and(|p| p == bytes)
            );
            assert_eq!(
                next,
                (end < expected.len()).then_some(end as u64),
                "root={root} anchor={anchor} {field:?} returned={end} expected={}",
                expected.len()
            );
            let Some(offset) = next else { break };
            assert!(offset > p.offset);
            p.offset = offset;
        }
        p.offset = 0;
        p.subagent_session_id = sub.is_none().then(|| "child".to_owned());
        assert!(view.detail(&p).is_err());
    }
    assert!(
        Some(item.text.as_str()) == fields[0],
        "preview mismatch {root}/{anchor}"
    );
    verify_media(store, item, target)
}

fn verify_media(
    store: &TranscriptStore,
    item: &auriga_transcript_store::StoredTimelineItem,
    target: Target,
) -> Check {
    if target.root == MEDIA.root && target.sub == MEDIA.sub {
        let [media] = item.extracted_blobs.as_slice() else {
            return Err("media count".into());
        };
        assert_eq!(media.raw_bytes, PNG.len() as u64);
        assert!(
            store
                .read_blob_range(&media.blob_id, 0, PNG.len())?
                .as_slice()
                .eq(PNG)
        );
    } else {
        assert!(item.extracted_blobs.is_empty());
    }
    Ok(())
}

fn replay(drain: bool) -> Check {
    let dir = std::env::temp_dir().join(format!(
        "d18-mixed-{:016x}",
        auriga_platform::random::generate_host_boot_id()?
    ));
    fs::create_dir(&dir)?;
    let dir = Fixture(dir);
    let store = TranscriptStore::open(
        dir.0.join("transcript.db"),
        dir.0.join("blobs"),
        TranscriptStoreConfig {
            flush_window: Duration::from_secs(30),
            ..Default::default()
        },
    )?;
    for root in ["a", "b"] {
        store.mark_session_active(root)?;
    }
    submit(&store, drain)?;
    if !drain {
        // The maintenance fence acknowledges all preceding commands without draining them.
        assert_eq!(
            store.run_idle_maintenance(1)?.skip_reason,
            Some("pending_batch")
        );
        for root in ["a", "b"] {
            assert!(store.recovery_snapshot(root)?.watermark.is_none());
        }
    }
    for (root, seq) in [("a", 10), ("b", 8)] {
        store.flush_session_clean(root)?;
        let snap = store.recovery_snapshot(root)?;
        let wm = snap.watermark.ok_or("watermark")?;
        assert!(!snap.is_dirty && !wm.has_write_gap && store.write_failure(root).is_none());
        assert_eq!((wm.generation, wm.last_event_seq), (GEN, seq));
    }
    let digest = format!("{:x}", Sha256::digest(PNG));
    let safe = format!(
        "before [auriga-blob:cm-{} image/png {}B] after",
        &digest[..32],
        PNG.len()
    );
    verify(
        &store,
        MEDIA,
        [Some(&safe), Some("kept"), None],
        [2, 6, 5, 0],
    )?;
    verify(
        &store,
        MAIN,
        [Some("主\r\n末"), Some("main"), Some("")],
        [5, 10, 5, 6],
    )?;
    verify(
        &store,
        CHILD,
        [Some("子\t "), Some(""), Some("final")],
        [2, 9, 4, 7],
    )?;
    verify(&store, OTHER, [Some("新🌱"), None, None], [4, 8, 0, 0])?;
    store.shutdown()?;
    Ok(())
}

#[test]
fn d18_sparse_batch_across_roots_and_scopes() -> Check {
    replay(false)
}

#[test]
fn d18_sparse_drained_after_each_event() -> Check {
    replay(true)
}

// Tool media belongs to its field. It is not a missing prefix of a later body.
#[test]
fn d18_media_snapshot_before_first_body() -> Check {
    let dir = std::env::temp_dir().join(format!(
        "d18-fields-{:016x}",
        auriga_platform::random::generate_host_boot_id()?
    ));
    fs::create_dir(&dir)?;
    let dir = Fixture(dir);
    let store = TranscriptStore::open(
        dir.0.join("transcript.db"),
        dir.0.join("blobs"),
        TranscriptStoreConfig {
            flush_window: Duration::from_secs(30),
            ..Default::default()
        },
    )?;
    let mut images = [PNG.to_vec(), [PNG, b"next"].concat()];
    images.sort_by_key(|p| std::cmp::Reverse(Sha256::digest(p)));
    let png = images
        .iter()
        .map(|p| format!("data:image/png;base64,{}", STANDARD.encode(p)))
        .collect::<Vec<_>>()
        .join(" ");
    for (root, field, drain) in [
        ("in-batch", HistoryField::ToolInput, false),
        ("cross-batch", HistoryField::ToolOutput, true),
    ] {
        let name = if field == HistoryField::ToolInput {
            "input"
        } else {
            "output"
        };
        for (seq, body, display) in [(1, None, json!({(name):png})), (2, Some("first"), Null)] {
            let entry = TranscriptDeltaEntry {
                root_session_id: root.into(),
                stamp: TimelineEventStamp::try_in_place_update(
                    GEN,
                    NonZeroU64::new(seq).ok_or("seq")?,
                    NonZeroU64::MIN,
                )?,
                merge_mode: Append,
                delta: serde_json::from_value(
                    json!({"kind":"tool_call","itemKey":"tool","turnIndex":0,"textDelta":body,"display":display,"isComplete":seq==2}),
                )?,
            };
            assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
            if seq == 1 && drain {
                store.flush_pending_keep_dirty(root)?;
            }
        }
        store.flush_pending_keep_dirty(root)?;
        let view = store.history_view(root)?.ok_or("missing body")?;
        assert!(!view.gap && view.boundary == 2);
        let mut request = HistoryDetailParams {
            session_id: root.into(),
            generation: GEN,
            subagent_session_id: None,
            item_key: "tool".into(),
            revision: "1-2-0".into(),
            field: HistoryField::Message,
            offset: 0,
        };
        assert_eq!(
            view.detail(&request)?,
            (b"first".to_vec(), None, HistoryStatus::Complete)
        );
        request.field = field;
        assert!(view.detail(&request).is_err());
    }
    store.shutdown()?;
    Ok(())
}
