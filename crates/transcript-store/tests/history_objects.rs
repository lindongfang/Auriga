//! HSEG-004/005：仅用隔离的 v7 合成库，核对旧整块、转段及事务回滚。
use auriga_protocol::{
    DeltaMergeMode::{self, Append, Replace},
    HISTORY_DETAIL_BYTES as SIZE, HistoryDetailParams, HistoryField, HistoryStatus,
    TimelineEventStamp, TimelineGeneration,
};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptError, TranscriptStore, TranscriptStoreConfig,
    TurnPageDirection, WriteAcceptance, blob_file_path,
};
use rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha256};
use std::{
    fs,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
const GEN: TimelineGeneration = TimelineGeneration::new(41, 1);
const MARK: &str = "\n...[truncated by auriga-transcript]...\n";
// 进程级解压与写入计数器不能共享测量区间。
#[cfg(feature = "performance-probe")]
static COUNTER: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Check<Self> {
        let root = std::env::temp_dir().join(format!(
            "hseg-{}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(root: &Path) -> Check<TranscriptStore> {
    Ok(TranscriptStore::open(
        root.join("transcript.db"),
        root.join("blobs"),
        TranscriptStoreConfig {
            flush_window: std::time::Duration::from_secs(30),
            ..Default::default()
        },
    )?)
}

fn write(store: &TranscriptStore, sid: &str, seq: u64, mode: DeltaMergeMode, text: &str) -> Check {
    write_kind(store, sid, seq, mode, text, "unknown")
}

fn write_kind(
    store: &TranscriptStore,
    sid: &str,
    seq: u64,
    mode: DeltaMergeMode,
    text: &str,
    kind: &str,
) -> Check {
    let stamp = if seq == 1 {
        TimelineEventStamp::try_new_anchor(GEN, NonZeroU64::MIN)
    } else {
        TimelineEventStamp::try_in_place_update(
            GEN,
            NonZeroU64::new(seq).expect("seq"),
            NonZeroU64::MIN,
        )
    }
    .expect("stamp");
    let entry = TranscriptDeltaEntry {
        root_session_id: sid.into(),
        stamp,
        merge_mode: mode,
        delta: serde_json::from_value(serde_json::json!({
            "itemKey":"m", "kind":kind, "turnIndex":0, "isComplete":false, "textDelta":text
        }))?,
    };
    assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
    Ok(store.flush_pending_keep_dirty(sid)?)
}

fn detail(sid: &str, seq: u64, offset: u64) -> HistoryDetailParams {
    HistoryDetailParams {
        session_id: sid.into(),
        generation: GEN,
        subagent_session_id: None,
        item_key: "m".into(),
        field: HistoryField::Message,
        revision: format!("1-{seq}-0"),
        offset,
    }
}

fn reader(store: &TranscriptStore) -> Check<Connection> {
    Ok(Connection::open_with_flags(
        store.db_path(),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

fn verify(store: &TranscriptStore, sid: &str, seq: u64, expected: &str, dropped: u64) -> Check {
    let db = reader(store)?;
    let version = || db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0));
    let before = version()?;
    let page = store.query_turns_page(sid, GEN, TurnPageDirection::ForwardFromFirst, None, 1)?;
    let [item] = page.items.as_slice() else {
        panic!("single anchor")
    };
    assert_eq!((item.event_seq, item.truncated_bytes), (seq, dropped));
    assert!(item.text.eq(expected), "unexpected snapshot bytes");
    let view = store.history_view(sid)?.expect("snapshot");
    let mut offset = 0;
    while offset < expected.len() {
        let p = detail(sid, seq, offset as u64);
        #[cfg(feature = "performance-probe")]
        auriga_transcript_store::performance::begin();
        let (bytes, next, status) = view.detail(&p)?;
        #[cfg(feature = "performance-probe")]
        {
            let (writes, decoded) = auriga_transcript_store::performance::finish();
            assert!(writes.is_empty() && decoded <= SIZE);
        }
        assert_eq!(status, HistoryStatus::Complete);
        assert!((1..=SIZE).contains(&bytes.len()));
        let end = offset + bytes.len();
        assert!(
            expected
                .as_bytes()
                .get(offset..end)
                .is_some_and(|part| part == bytes),
            "mismatch at {offset}"
        );
        assert_eq!(next, (end < expected.len()).then_some(end as u64));
        offset = end;
    }
    assert_eq!(version()?, before);
    Ok(())
}

// 独立构造旧行，避免用待测的新写路径制造旧整块。
fn install_legacy(root: &Path, sid: &str, text: &str, dropped: u64) -> Check<String> {
    let db = Connection::open(root.join("transcript.db"))?;
    let hash = format!("{:x}", Sha256::digest(text));
    let id = format!("tz-{}", &hash[..32]);
    let file = blob_file_path(&root.join("blobs"), &id)?;
    fs::create_dir_all(file.parent().expect("shard"))?;
    let compressed = zstd::stream::encode_all(text.as_bytes(), 3)?;
    fs::write(&file, &compressed)?;
    let len = text.len() + usize::from(sid == "bad-size");
    let digest = if sid == "bad-digest" {
        "0".repeat(64)
    } else {
        hash
    };
    if sid == "bad-file" {
        fs::write(&file, b"broken")?;
    }
    db.execute(
        "INSERT INTO blobs(blob_id,media_type,byte_len,sha256_hex,created_at_ms,compression,raw_byte_len,storage_kind)
        VALUES(?1,'text/plain; charset=utf-8',?2,?3,1,'zstd',?4,'offload_text')",
        params![id, i64::try_from(compressed.len())?, digest, i64::try_from(len)?],
    )?;
    db.execute(
        "INSERT INTO session_blob_refs VALUES(?1,?2,1)",
        params![sid, id],
    )?;
    let changed = db.execute(
        "UPDATE transcript_events SET payload_blob_id=?2,payload_raw_bytes=?3,truncated_bytes=?4 WHERE root_session_id=?1",
        params![sid, id, i64::try_from(len)?, i64::try_from(dropped)?],
    )?;
    assert_eq!(changed, 1);
    Ok(id)
}

fn query_strings(db: &Connection, sql: &str) -> Check<Vec<String>> {
    Ok(db
        .prepare(sql)?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn check_object(store: &TranscriptStore, sid: &str, id: &str, retained: bool) -> Check {
    let db = reader(store)?;
    for query in [
        "SELECT count(*) FROM blobs WHERE blob_id=?1",
        "SELECT count(*) FROM session_blob_refs WHERE blob_id=?1",
        "SELECT count(*) FROM transcript_events WHERE payload_blob_id=?1",
    ] {
        assert_eq!(
            db.query_row(query, [id], |r| r.get::<_, u32>(0))?,
            u32::from(retained),
            "{sid}"
        );
    }
    assert_eq!(
        blob_file_path(store.blobs_dir(), id)?.try_exists()?,
        retained
    );
    let lengths = db
        .prepare("SELECT byte_len FROM history_segments WHERE root_session_id=?1 AND field='text'")?
        .query_map([sid], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lengths.is_empty(), retained);
    assert!(lengths.iter().all(|n| (1..=65536).contains(n)));
    Ok(())
}

#[test]
fn hseg_004_old_blocks_are_converted_before_detail() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = Fixture::new()?;
    let store = open(&root.0)?;
    let mut cases = vec![];
    for len in [SIZE, SIZE + 1, 2 * SIZE, 2 * SIZE + 1] {
        let text = format!("{}🌱{}", "x".repeat(SIZE - 4), "z".repeat(len - SIZE));
        cases.push((format!("s{len}"), text, 0));
    }
    // 首次头预算 104841 字节，字符跨界后实际保留 104839 字节，头尾均含同名字面量。
    let head = format!("{MARK}{}", "甲".repeat((104_839 - MARK.len()) / 3));
    let tail = format!("{}{MARK}", "a".repeat(157_263 - MARK.len()));
    let retained = format!("{head}{MARK}{tail}");
    cases.push(("window".into(), retained, 300_000));
    let invalid = ["bad-size", "bad-digest", "bad-file"];
    for sid in invalid {
        cases.push((sid.into(), format!("{sid}{}", "a".repeat(96 * 1024)), 0));
    }
    for (sid, _, _) in &cases {
        write(&store, sid, 1, Replace, "preview")?;
    }
    store.shutdown()?;
    let mut seeded = vec![];
    for (sid, text, dropped) in cases {
        let id = install_legacy(&root.0, &sid, &text, dropped)?;
        seeded.push((sid, text, dropped, id));
    }
    let store = open(&root.0)?;
    let db = reader(&store)?;
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
        7
    );
    let mut updates = vec![];
    for (sid, text, dropped, id) in &seeded {
        let broken = invalid.contains(&sid.as_str());
        check_object(&store, sid, id, broken || text.len() == SIZE)?;
        if broken {
            assert!(
                store
                    .history_view(sid)?
                    .expect("view")
                    .detail(&detail(sid, 1, 0))
                    .is_err()
            );
            assert!(write(&store, sid, 2, Append, "!").is_err());
            check_object(&store, sid, id, true)?;
            assert!(store.history_view(sid)?.expect("view").gap);
        } else {
            verify(&store, sid, 1, text, *dropped)?;
            write(&store, sid, 2, Append, "🌱")?;
            let (expected, loss) = if *dropped == 0 {
                (format!("{text}🌱"), 0)
            } else {
                let skip = text.len() + 4 - 262_144;
                (
                    format!("{head}{MARK}{}🌱", &tail[skip..]),
                    dropped + skip as u64,
                )
            };
            verify(&store, sid, 2, &expected, loss)?;
            updates.push((sid, expected, loss));
        }
    }
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    let segments = "SELECT json_array(rowid,root_session_id,byte_offset,byte_len,blob_id) FROM history_segments ORDER BY rowid";
    let before = query_strings(&db, segments)?;
    let reopened = open(&root.0)?;
    assert_eq!(query_strings(&db, segments)?, before);
    for (sid, _, _, id) in &seeded {
        if invalid.contains(&sid.as_str()) {
            check_object(&reopened, sid, id, true)?;
            assert!(reopened.history_view(sid)?.expect("view").gap);
        }
    }
    for (sid, expected, loss) in updates {
        verify(&reopened, sid, 2, &expected, loss)?;
        write(&reopened, sid, 3, Replace, "short")?;
        verify(&reopened, sid, 3, "short", 0)?;
    }
    reopened.shutdown()?;
    Ok(())
}

fn snapshot(store: &TranscriptStore) -> Check<Vec<String>> {
    let db = reader(store)?;
    let mut rows = query_strings(&db,
        "SELECT json_array(anchor_seq,event_seq,payload_blob_id,payload_raw_bytes,truncated_bytes,payload_json) FROM transcript_events
        UNION ALL SELECT json_array(root_session_id,generation,anchor_seq,field,byte_offset,byte_len,blob_id) FROM history_segments
        UNION ALL SELECT json_array(root_session_id,blob_id) FROM session_blob_refs
        UNION ALL SELECT json_array(blob_id,raw_byte_len,sha256_hex) FROM blobs ORDER BY 1")?;
    let dir = store.blobs_dir();
    for file in fs::read_dir(dir)? {
        assert!(
            file?.file_type()?.is_dir(),
            "unexpected temp or staging file"
        );
    }
    let mut files = vec![];
    for file in fs::read_dir(dir.join("tz"))? {
        let path = file?.path();
        files.push(format!(
            "{}:{:x}",
            path.display(),
            Sha256::digest(fs::read(&path)?)
        ));
    }
    files.sort();
    rows.extend(files);
    Ok(rows)
}

fn seed_window(store: &TranscriptStore) -> Check {
    for seq in 1..=2 {
        write(
            store,
            "window",
            seq,
            Append,
            &format!("part-{seq}{}尾-{seq}", "界🌱".repeat(50_000)),
        )?;
    }
    Ok(())
}

fn verify_window(store: &TranscriptStore) -> Check {
    let first = format!("part-1{}尾-1", "界🌱".repeat(50_000));
    let last = format!("part-2{}尾-2", "界🌱".repeat(50_000));
    let text = format!(
        "{}{MARK}{}",
        &first[..104_841],
        &last[last.len() - 157_260..]
    );
    verify(store, "window", 2, &text, 437_921)
}

#[test]
fn hseg_005_failed_update_preserves_segments_and_gap() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for fault in ["rollback", "missing", "damaged"] {
        let root = Fixture::new()?;
        let store = open(&root.0)?;
        seed_window(&store)?;
        verify_window(&store)?;
        let db = Connection::open(store.db_path())?;
        let (offset, id): (i64, String) = db.query_row(
            "SELECT byte_offset,blob_id FROM history_segments ORDER BY byte_offset LIMIT 1 OFFSET 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let path = blob_file_path(store.blobs_dir(), &id)?;
        match fault {
            "missing" => fs::remove_file(&path)?,
            "damaged" => fs::write(&path, b"broken")?,
            _ => db.execute_batch("CREATE TRIGGER fail_after_segment_write BEFORE UPDATE ON transcript_events
                WHEN NEW.event_seq=3 AND EXISTS(SELECT 1 FROM history_segments WHERE blob_id=NEW.payload_blob_id)
                BEGIN SELECT RAISE(ABORT,'rollback'); END;")?,
        }
        let before = snapshot(&store)?;
        #[cfg(feature = "performance-probe")]
        auriga_transcript_store::performance::begin();
        assert!(write(&store, "window", 3, Append, &"新".repeat(60_000)).is_err());
        #[cfg(feature = "performance-probe")]
        {
            let (written, _) = auriga_transcript_store::performance::finish();
            assert_eq!(
                written.iter().any(|(id, _)| id.starts_with("tz-seg-")),
                fault == "rollback"
            );
        }
        assert!(snapshot(&store)?.eq(&before), "changed after rollback");
        assert!(store.history_view("window")?.expect("view").gap);
        assert!(matches!(
            store.shutdown(),
            Err(TranscriptError::DrainIncomplete {
                first_seq: 3,
                last_seq: 3
            })
        ));
        let reopened = open(&root.0)?;
        assert!(snapshot(&reopened)?.eq(&before), "changed after reopen");
        let view = reopened.history_view("window")?.expect("view");
        assert!(view.gap);
        if fault == "rollback" {
            verify_window(&reopened)?;
        } else {
            assert!(
                view.detail(&detail("window", 2, u64::try_from(offset)?))
                    .is_err()
            );
        }
        drop(view);
        reopened.shutdown()?;
    }
    Ok(())
}

#[test]
fn r1_legacy_head_uses_stored_window_after_limit_change() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = Fixture::new()?;
    let store = open(&root.0)?;
    let mut literal = "a".repeat(104_841);
    literal.replace_range(52_412..52_412 + MARK.len(), MARK);
    let mut invalid = "i".repeat(262_144);
    invalid.replace_range(52_412..52_412 + MARK.len(), MARK);
    write(&store, "invalid", 1, Replace, "preview")?;
    let cases = [("literal", literal), ("plain", "b".repeat(104_841))];
    for (sid, _) in &cases {
        write(&store, sid, 1, Replace, "preview")?;
    }
    store.shutdown()?;
    install_legacy(&root.0, "invalid", &invalid, 300_000)?;
    let tail = "t".repeat(157_263);
    for (sid, head) in &cases {
        install_legacy(&root.0, sid, &format!("{head}{MARK}{tail}"), 300_000)?;
    }
    let store = TranscriptStore::open(
        root.0.join("transcript.db"),
        root.0.join("blobs"),
        TranscriptStoreConfig {
            max_item_persist_bytes: 131_072,
            ..Default::default()
        },
    )?;
    for (sid, head) in &cases {
        verify(&store, sid, 1, &format!("{head}{MARK}{tail}"), 300_000)?;
        write(&store, sid, 2, Append, "!")?;
        verify(
            &store,
            sid,
            2,
            &format!("{head}{MARK}{}!", &tail[131_073..]),
            431_073,
        )?;
    }
    // 只有新配置对应位置的字面量，不足以证明旧窗口边界。
    let before = snapshot(&store)?;
    assert!(write(&store, "invalid", 2, Append, "!").is_err());
    assert!(snapshot(&store)?.eq(&before));
    assert!(store.history_view("invalid")?.expect("view").gap);
    assert!(matches!(
        store.shutdown(),
        Err(TranscriptError::DrainIncomplete { .. })
    ));
    // 再调大时以写入记录的头长为准，不恢复已丢弃字节。
    let store = open(&root.0)?;
    for (sid, head) in &cases {
        write(&store, sid, 3, Append, "🌱")?;
        verify(
            &store,
            sid,
            3,
            &format!("{head}{MARK}{}!🌱", &tail[131_073..]),
            431_073,
        )?;
    }
    store.shutdown()?;
    Ok(())
}

#[test]
fn r1_damaged_shared_segment_preserves_legacy_source_and_other_roots() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for fault in ["content", "metadata"] {
        let root = Fixture::new()?;
        let store = open(&root.0)?;
        let shared = "s".repeat(SIZE);
        write(&store, "holder", 1, Replace, &shared)?;
        for sid in ["small", "medium", "other", "target"] {
            write(&store, sid, 1, Replace, "preview")?;
        }
        let id: String =
            reader(&store)?.query_row("SELECT blob_id FROM history_segments", [], |r| r.get(0))?;
        let path = blob_file_path(store.blobs_dir(), &id)?;
        store.shutdown()?;
        let small = format!("{shared}!");
        let medium = format!("{shared}{}", "m".repeat(SIZE / 2));
        let other = "o".repeat(SIZE + 1);
        let a = install_legacy(&root.0, "small", &small, 0)?;
        let b = install_legacy(&root.0, "medium", &medium, 0)?;
        let c = install_legacy(&root.0, "other", &other, 0)?;
        let original = fs::read(&path)?;
        if fault == "content" {
            // 解压和长度都能通过的错误字节。
            let damage = zstd::stream::encode_all("q".repeat(SIZE).as_bytes(), 3)?;
            assert_eq!(original.len(), damage.len());
            fs::write(&path, damage)?;
        } else {
            Connection::open(root.0.join("transcript.db"))?.execute(
                "UPDATE blobs SET sha256_hex=?2 WHERE blob_id=?1",
                params![id, "0".repeat(64)],
            )?;
        }
        let store = open(&root.0)?;
        check_object(&store, "small", &a, true)?;
        check_object(&store, "medium", &b, true)?;
        check_object(&store, "other", &c, false)?;
        verify(&store, "other", 1, &other, 0)?;
        assert_eq!(
            reader(&store)?.query_row(
                "SELECT group_concat(root_session_id) FROM session_blob_refs WHERE blob_id=?1",
                [&id],
                |r| r.get::<_, String>(0)
            )?,
            "holder"
        );
        let before = snapshot(&store)?;
        assert!(
            write(
                &store,
                "target",
                2,
                Replace,
                &format!("{}{shared}", "z".repeat(SIZE))
            )
            .is_err()
        );
        assert!(snapshot(&store)?.eq(&before));
        assert!(store.history_view("target")?.expect("view").gap);
        assert!(matches!(
            store.shutdown(),
            Err(TranscriptError::DrainIncomplete { .. })
        ));
        // 修好夹具后再开库，原件必须足以完成整理。
        if fault == "content" {
            fs::write(&path, original)?;
        } else {
            let digest = format!("{:x}", Sha256::digest(&shared));
            Connection::open(root.0.join("transcript.db"))?.execute(
                "UPDATE blobs SET sha256_hex=?2 WHERE blob_id=?1",
                params![id, digest],
            )?;
        }
        #[cfg(feature = "performance-probe")]
        auriga_transcript_store::performance::begin();
        let store = open(&root.0)?;
        #[cfg(feature = "performance-probe")]
        assert!(
            auriga_transcript_store::performance::finish()
                .0
                .iter()
                .all(|(blob, _)| blob != &id)
        );
        verify(&store, "holder", 1, &shared, 0)?;
        verify(&store, "small", 1, &small, 0)?;
        verify(&store, "medium", 1, &medium, 0)?;
        verify(&store, "target", 1, "preview", 0)?;
        store.shutdown()?;
    }
    Ok(())
}

#[test]
fn r1_process_media_spanning_sealed_boundary_uses_clean_preview() -> Check {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = Fixture::new()?;
    let store = open(&root.0)?;
    let header = "data:image/png;base64,";
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0x11_u8; 4096]].concat();
    let digest = format!("{:x}", Sha256::digest(&png));
    let id = format!("cm-{}", &digest[..32]);
    let token = format!("[auriga-blob:{id} image/png {}B]", png.len());
    let good = STANDARD.encode(&png);
    let fake = STANDARD.encode(vec![7; png.len()]);
    let svg = STANDARD.encode("<svg/>".repeat(800));
    for (sid, split, payload) in [
        ("header", 10, &good),
        ("payload", header.len() + 1023, &good),
        ("boundary", header.len(), &good),
        ("whole", 0, &good),
        ("fake", header.len(), &fake),
        ("svg", header.len(), &svg),
    ] {
        let valid = !matches!(sid, "fake" | "svg");
        let prefix = "x".repeat(SIZE - split);
        let body = format!("{prefix}{header}{payload}");
        let kind = if sid == "payload" || sid == "whole" {
            "tool_call"
        } else {
            "unknown"
        };
        write_kind(&store, sid, 1, Append, &body[..SIZE], kind)?;
        write_kind(&store, sid, 2, Append, &body[SIZE..], kind)?;
        let expected = if valid {
            format!("{prefix}{token}")
        } else {
            body
        };
        verify(&store, sid, 2, &expected, 0)?;
        let mut seen = false;
        store
            .history_view(sid)?
            .expect("view")
            .scan(None, true, (0, 0), (0, 0), |item| {
                assert!(
                    item.text
                        .eq(&auriga_transcript_store::build_compact_preview(
                            &expected, 1024
                        ))
                );
                if valid {
                    assert_eq!(item.extracted_blobs.len(), 1);
                    assert_eq!(item.extracted_blobs[0].blob_id, id);
                } else {
                    assert!(item.extracted_blobs.is_empty());
                }
                seen = true;
                true
            })?;
        assert!(seen);
    }
    let db = reader(&store)?;
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM blobs WHERE storage_kind='inline_media'",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        1
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM session_blob_refs WHERE blob_id=?1",
            [&id],
            |r| r.get::<_, u32>(0)
        )?,
        4
    );
    assert!(fs::read(blob_file_path(store.blobs_dir(), &id)?)?.eq(&png));
    store.shutdown()?;
    Ok(())
}

#[test]
fn r1_segmented_process_snapshot_respects_configured_limit() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = Fixture::new()?;
    let store = open(&root.0)?;
    write_kind(&store, "process", 1, Replace, "preview", "tool_call")?;
    let text = "p".repeat(96 * 1024);
    let segmented = "s".repeat(text.len());
    write_kind(&store, "segmented", 1, Replace, &segmented, "tool_call")?;
    write_kind(
        &store,
        "core",
        1,
        Replace,
        &"c".repeat(text.len()),
        "assistant_message",
    )?;
    store.shutdown()?;
    let id = install_legacy(&root.0, "process", &text, 0)?;
    let store = TranscriptStore::open(
        root.0.join("transcript.db"),
        root.0.join("blobs"),
        TranscriptStoreConfig {
            max_item_persist_bytes: 4096,
            max_decompress_bytes: 4096,
            ..Default::default()
        },
    )?;
    check_object(&store, "process", &id, false)?;
    let before = snapshot(&store)?;
    for (sid, original, preview) in [
        ("process", &text, "preview".to_string()),
        (
            "segmented",
            &segmented,
            auriga_transcript_store::build_compact_preview(&segmented, 1024),
        ),
    ] {
        #[cfg(feature = "performance-probe")]
        auriga_transcript_store::performance::begin();
        let page = store.query_turns_page_scoped(
            sid,
            GEN,
            None,
            TurnPageDirection::ForwardFromFirst,
            None,
            1,
        )?;
        #[cfg(feature = "performance-probe")]
        assert_eq!(auriga_transcript_store::performance::finish().1, 0);
        assert!(page.items[0].text.eq(&preview));
        assert_eq!(page.items[0].payload_raw_bytes, text.len() as u64);
        assert_eq!(page.items[0].truncated_bytes, 0);
        let view = store.history_view(sid)?.expect("view");
        let mut offset = 0;
        while offset < original.len() {
            #[cfg(feature = "performance-probe")]
            auriga_transcript_store::performance::begin();
            let (part, next, status) = view.detail(&detail(sid, 1, offset as u64))?;
            #[cfg(feature = "performance-probe")]
            assert!(auriga_transcript_store::performance::finish().1 <= SIZE);
            assert!((1..=SIZE).contains(&part.len()));
            assert!(part.eq(&original.as_bytes()[offset..offset + part.len()]));
            offset += part.len();
            assert_eq!(
                (next, status),
                (
                    (offset < original.len()).then_some(offset as u64),
                    HistoryStatus::Complete
                )
            );
        }
    }
    assert!(snapshot(&store)?.eq(&before));
    #[cfg(feature = "performance-probe")]
    {
        auriga_transcript_store::performance::begin();
        let page = store.query_turns_page_scoped(
            "core",
            GEN,
            None,
            TurnPageDirection::ForwardFromFirst,
            None,
            1,
        )?;
        assert_eq!(auriga_transcript_store::performance::finish().1, text.len());
        assert!(page.items[0].text.eq(&"c".repeat(text.len())));
    }
    verify(&store, "core", 1, &"c".repeat(text.len()), 0)?;
    store.shutdown()?;
    Ok(())
}

#[test]
fn r2_lock_head_at_exact_boundary_and_retain_gap_on_further_shrink() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (limit, head_len, second, third, loss) in [
        (104_880, 104_838, "!x", "xy", 457_266),
        (104_881, 104_841, "", "", 457_265),
    ] {
        let root = Fixture::new()?;
        let store = open(&root.0)?;
        write(&store, "w", 1, Replace, "preview")?;
        store.shutdown()?;
        let head = "b".repeat(104_841);
        let legacy = format!("{head}{MARK}{}", "t".repeat(157_263));
        install_legacy(&root.0, "w", &legacy, 300_000)?;
        let reopen = |bytes| {
            TranscriptStore::open(
                root.0.join("transcript.db"),
                root.0.join("blobs"),
                TranscriptStoreConfig {
                    max_item_persist_bytes: bytes,
                    ..Default::default()
                },
            )
        };
        let store = reopen(104_882)?;
        write(&store, "w", 2, Append, "!")?;
        verify(&store, "w", 2, &format!("{head}{MARK}!"), 457_263)?;
        store.shutdown()?;
        let store = reopen(limit)?;
        write(&store, "w", 3, Append, "x")?;
        let locked = &head[..head_len];
        verify(&store, "w", 3, &format!("{locked}{MARK}{second}"), loss)?;
        store.shutdown()?;
        let store = reopen(limit)?;
        write(&store, "w", 4, Append, "y")?;
        verify(&store, "w", 4, &format!("{locked}{MARK}{third}"), loss + 1)?;
        assert!(!store.history_view("w")?.expect("view").gap);
        store.shutdown()?;
    }
    Ok(())
}

// 仅显式运行。双方共用同一测试源，外层在独占临时目录内复制已关闭的合成库。
#[test]
#[ignore = "HSEG-004 候选写入、固定基线读取；需要独立临时根和两次构建"]
fn hseg_004_cross_version() -> Check {
    #[cfg(feature = "performance-probe")]
    let _counter = COUNTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let tmp = std::env::temp_dir();
    match std::env::var("AURIGA_HSEG_ROLE")?.as_str() {
        "writer" => {
            let root = tmp.join("vi041-writer");
            fs::create_dir(&root)?;
            let store = open(&root)?;
            seed_window(&store)?;
            verify_window(&store)?;
            store.shutdown()?;
            fs::write(root.join("ready"), b"hseg-004")?;
        }
        "reader" => {
            let root = tmp.join("vi041-reader");
            assert_eq!(fs::read(root.join("ready"))?, b"hseg-004");
            let store = open(&root)?;
            verify_window(&store)?;
            store.shutdown()?;
        }
        _ => panic!("expected writer or reader"),
    }
    Ok(())
}
