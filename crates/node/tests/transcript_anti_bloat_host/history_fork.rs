//! 使用正常命令返回的分叉 ID，在两侧分别写入相同合成事件，观察共享文件的实际引用。
use super::*;
use auriga_protocol::SessionArchiveParams;
use auriga_transcript_store::{
    COLD_COMPACT_MARKER, ColdCompactionReport, StoredTimelineItem, blob_file_path,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::fs;

const ATT: &str = "att0123456789abcdef0123456789abc";
const LEASE: &str = "lease0123456789abcdef0123456789ab";
const PENDING: &str = "pending-root";
const CUTOFF: i64 = 1_750_000_000_000;
const GEN: TimelineGeneration = TimelineGeneration::new(26, 1);

fn refs(store: &TranscriptStore, id: &str) -> u32 {
    db(store.db_path())
        .query_row(
            "SELECT count(*) FROM session_blob_refs WHERE blob_id=?1",
            [id],
            |r| r.get(0),
        )
        .expect("refs")
}

fn items(
    store: &TranscriptStore,
    sid: &str,
    g: TimelineGeneration,
    scope: Option<&str>,
) -> Vec<StoredTimelineItem> {
    store
        .query_turns_page_scoped(sid, g, scope, TurnPageDirection::ForwardFromFirst, None, 10)
        .expect("items")
        .items
}

fn stage(store: &TranscriptStore, branch: &str) -> Check {
    for id in [ATT, LEASE] {
        store.stage_ephemeral_blob(id, "owner", "text/plain", b"attachment", i64::MAX)?;
        assert!(store.permits_sideband(id, "owner", CUTOFF)?);
        assert!(!store.permits_sideband(id, "other", CUTOFF)?);
        assert!(!store.permits_sideband(id, "owner", i64::MAX)?);
    }
    assert_eq!(
        store
            .claim_for_session(&[ATT.to_owned()], branch, "owner", CUTOFF)?
            .len(),
        1
    );
    assert_eq!(store.purge_expired_ephemeral_blobs(i64::MAX)?, 1);
    assert!(!store.permits_sideband(LEASE, "owner", CUTOFF)?);
    assert!(store.permits_sideband(ATT, "owner", i64::MAX)?);
    assert!(
        store
            .read_blob_range(ATT, 0, 32)?
            .as_slice()
            .eq(b"attachment")
    );
    Ok(())
}

fn seed(store: &TranscriptStore, source: &str, branch: &str, dirty: &str) -> Check {
    let shared = format!("start{}end", "中🙂".repeat(350));
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0x11; 80]].concat();
    let image = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    append(store, entry(source, GEN, 1, Kind::ToolCall, &shared));
    append(
        store,
        entry(source, GEN, 2, Kind::Unknown, &"独享".repeat(410)),
    );
    append(store, entry(source, GEN, 3, Kind::AssistantMessage, &image));
    for (seq, child, status, text) in [
        (1, "running", SubagentStatus::Running, shared),
        (2, "old", SubagentStatus::Completed, "完成".repeat(350)),
        (3, "fresh", SubagentStatus::Completed, "较新".repeat(350)),
    ] {
        append(store, delegation(branch, GEN, seq * 2 - 1, child, status));
        let mut e = entry(branch, GEN, seq * 2, Kind::ToolCall, &text);
        e.delta.is_complete = status != SubagentStatus::Running;
        e.delta.subagent_session_id = Some(child.into());
        append(store, e);
    }
    let mut cut = entry(branch, GEN, 7, Kind::AssistantMessage, &image);
    cut.delta.turn_index = 1;
    append(store, cut);
    store.flush_session_clean(source)?;
    store.flush_session_clean(branch)?;
    let c = Connection::open(store.db_path())?;
    assert_eq!(
        c.execute(
            "UPDATE session_subagents SET updated_at_ms = CASE subagent_session_id
        WHEN 'fresh' THEN ?1+1 WHEN 'running' THEN ?1-1 ELSE ?1 END WHERE root_session_id=?2",
            rusqlite::params![CUTOFF, branch]
        )?,
        3
    );
    store.mark_session_active(dirty)?;
    append(
        store,
        entry(dirty, GEN, 1, Kind::ToolCall, &"dirty".repeat(420)),
    );
    store.flush_pending_keep_dirty(dirty)?;
    stage(store, branch)?;
    Ok(())
}

fn compact(store: &TranscriptStore, source: &str, branch: &str, dirty: &str) -> Check {
    let mut req = cold(source);
    req.archived_session_ids
        .extend([dirty.to_owned(), PENDING.to_owned()]);
    req.subagent_cutoff_ms = Some(CUTOFF);
    let before = store.list_subagents(branch, GEN, None)?;
    assert_eq!(before.len(), 3);
    append(
        store,
        entry(PENDING, GEN, 1, Kind::ToolCall, &"pending".repeat(320)),
    );
    let report = store.compact_cold_history(req.clone())?;
    assert_eq!(
        (
            report.compacted_items,
            report.compacted_sessions,
            report.compacted_subagents
        ),
        (3, 2, 1)
    );
    assert_eq!(report.skipped_active_sessions, 2);
    assert_eq!(report.freed_blob_files, 2);
    assert!(report.freed_blob_bytes > 0 && report.freed_logical_bytes > 0);
    let second = store.compact_cold_history(ColdCompactionRequest {
        now_ms: req.now_ms + 100,
        ..req.clone()
    })?;
    assert_eq!(
        second,
        ColdCompactionReport {
            skipped_active_sessions: 2,
            ..Default::default()
        }
    );
    assert!(store.list_subagents(branch, GEN, None)?.eq(&before));
    let after = items(store, source, GEN, None);
    let (head, tail) = after[0]
        .text
        .split_once(COLD_COMPACT_MARKER)
        .expect("marker");
    assert!(head.starts_with("start") && tail.ends_with("end"));
    assert_eq!(after[0].payload_raw_bytes, 8 + 7 * 350);
    assert_eq!(after[0].compacted_at_ms, Some(req.now_ms));
    assert_eq!(
        items(store, branch, GEN, Some("old"))[0].compacted_at_ms,
        Some(req.now_ms)
    );
    assert!(
        items(store, branch, GEN, Some("fresh"))[0]
            .compacted_at_ms
            .is_none()
    );
    assert!(items(store, dirty, GEN, None)[0].compacted_at_ms.is_none());
    assert!(store.recovery_snapshot(PENDING)?.watermark.is_none());
    store.flush_session_clean(PENDING)?;
    store.flush_session_clean(dirty)?;
    Ok(())
}

fn fail_physical_cleanup(store: &TranscriptStore, tmp: &TempTestDir, branch: &str) -> Check {
    // 只在临时库内暂移已转正的文件。同名空目录令文件删除失败，待回收记录必须由真实事务生成。
    let file = blob_file_path(store.blobs_dir(), ATT)?;
    let hold = tmp.sub("held");
    fs::rename(&file, &hold)?;
    fs::create_dir(&file)?;
    store.delete_session_hard(branch)?;
    assert!(file.is_dir());
    fs::remove_dir(&file)?;
    fs::rename(hold, &file)?;
    assert!(!store.permits_sideband(ATT, "owner", CUTOFF)?);
    assert_eq!(refs(store, ATT), 0);
    let pending: bool = db(store.db_path()).query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_blob_gc WHERE blob_id=?1)",
        [ATT],
        |r| r.get(0),
    )?;
    assert!(pending && file.is_file());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn imb_026_forked_running_child_retains_shared_objects() -> Check {
    let tmp = TempTestDir::new_private("imb026");
    let (host, probe, mut owner, dirty) = setup(&tmp).await;
    let (source, branch) = register_and_fork(&tmp, &mut owner).await;
    assert!(
        matches!(owner.send_command(CommandPayload::SessionArchive(SessionArchiveParams{
        session_id:source.clone(),archived:true,cleanup_worktree:false
    })).await, Ok(CommandResponse::SessionArchive(a)) if a.archived && a.session_id==source)
    );
    assert_eq!(probe.prompts(), 0);
    drop(owner);
    host.shutdown().await;
    drop(host);
    let dir = tmp.sub("data");
    let reopen = || {
        TranscriptStore::open(
            dir.join("transcript.db"),
            dir.join("blobs"),
            TranscriptStoreConfig {
                inline_offload_threshold_bytes: 512,
                inline_media_min_bytes: 32,
                flush_window: Duration::from_secs(30),
                ..Default::default()
            },
        )
    };
    let store = reopen()?;
    seed(&store, &source, &branch, &dirty)?;
    let before = items(&store, &source, GEN, None);
    let shared = before[0].payload_blob_id.as_deref().expect("shared");
    let exclusive = before[1].payload_blob_id.as_deref().expect("exclusive");
    let image = &before[2].extracted_blobs[0].blob_id;
    assert!(shared.starts_with("tz-") && image.starts_with("cm-"));
    assert_eq!(
        (
            refs(&store, shared),
            refs(&store, exclusive),
            refs(&store, image)
        ),
        (2, 1, 2)
    );
    assert!(!store.permits_sideband(shared, "owner", CUTOFF)?);
    assert!(store.permits_sideband(image, "owner", CUTOFF)?);
    compact(&store, &source, &branch, &dirty)?;
    assert_eq!(
        (
            refs(&store, shared),
            refs(&store, exclusive),
            refs(&store, image)
        ),
        (1, 0, 2)
    );
    assert!(!blob_file_path(store.blobs_dir(), exclusive)?.try_exists()?);
    let next = TimelineGeneration::new(26, 2);
    store.revert_session_turns(&branch, next, 1)?;
    assert_eq!(refs(&store, image), 1);
    assert!(store.permits_sideband(image, "owner", CUTOFF)?);
    store.delete_session_hard(&source)?;
    assert!(!store.permits_sideband(image, "owner", CUTOFF)?);
    assert!(!blob_file_path(store.blobs_dir(), image)?.try_exists()?);
    let running = items(&store, &branch, next, Some("running"));
    assert_eq!(running.len(), 1);
    assert!(!running[0].is_complete && running[0].compacted_at_ms.is_none());
    assert!(running[0].text.eq(&before[0].text));
    assert_eq!(running[0].payload_blob_id.as_deref(), Some(shared));
    assert!(store.permits_sideband(ATT, "owner", i64::MAX)?);
    assert!(
        store
            .read_blob_range(ATT, 0, 32)?
            .as_slice()
            .eq(b"attachment")
    );
    fail_physical_cleanup(&store, &tmp, &branch)?;
    assert!(!blob_file_path(store.blobs_dir(), shared)?.try_exists()?);
    store.shutdown()?;
    drop(store);
    let store = reopen()?;
    assert!(!store.permits_sideband(ATT, "owner", CUTOFF)?);
    assert!(!blob_file_path(store.blobs_dir(), ATT)?.try_exists()?);
    assert!(store.history_view(&branch)?.is_none());
    assert_eq!(
        count(&db(store.db_path()), "SELECT COUNT(*) FROM pending_blob_gc"),
        0
    );
    store.shutdown()?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hseg_005_shared_segments_survive_compaction() -> Check {
    shared_segments(true).await?;
    shared_segments(false).await
}

fn verify_folded(store: &TranscriptStore, sid: &str, expected: &str) -> Check {
    let view = store.history_view(sid)?.expect("source");
    let item = &items(store, sid, GEN, None)[1];
    assert!(item.compacted_at_ms.is_some());
    let mut offset = 0;
    loop {
        let (part, next, status) = view.detail(&auriga_protocol::HistoryDetailParams {
            session_id: sid.into(),
            generation: GEN,
            item_key: item.item_key.clone(),
            subagent_session_id: None,
            revision: item.revision(),
            field: HistoryField::Message,
            offset: offset as u64,
        })?;
        assert_eq!(status, HistoryStatus::Complete);
        assert!((1..=auriga_protocol::HISTORY_DETAIL_BYTES).contains(&part.len()));
        let end = offset + part.len();
        assert!(
            expected
                .as_bytes()
                .get(offset..end)
                .is_some_and(|s| part.eq(s))
        );
        assert_eq!(next, (end < expected.len()).then_some(end as u64));
        offset = end;
        if next.is_none() {
            break;
        }
    }
    assert_eq!(offset, expected.len());
    Ok(())
}

fn verify_refs(
    conn: &Connection,
    store: &TranscriptStore,
    ids: &[String; 5],
    segments: u32,
    originals: u32,
    expected: [u32; 5],
) -> Check {
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM history_segments WHERE field='text'"
        ),
        segments
    );
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM history_segments WHERE field='raw_message'"
        ),
        originals
    );
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM history_segments WHERE field GLOB 'witness-raw_message-*'"
        ),
        originals
    );
    assert_eq!(
        count(conn, "SELECT count(*) FROM history_segments"),
        segments + 2 * originals
    );
    for (id, n) in ids.iter().zip(expected) {
        assert_eq!(refs(store, id), n);
        assert_eq!(blob_file_path(store.blobs_dir(), id)?.try_exists()?, n > 0);
        assert_eq!(
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM blobs WHERE blob_id=?1)",
                [id],
                |r| r.get::<_, bool>(0)
            )?,
            n > 0
        );
    }
    Ok(())
}

async fn shared_segments(legacy: bool) -> Check {
    use auriga_protocol::HISTORY_DETAIL_BYTES as SIZE;
    let tmp = TempTestDir::new_private("hseg-fork");
    let (host, probe, mut owner, _) = setup(&tmp).await;
    let (source, branch) = register_and_fork(&tmp, &mut owner).await;
    let store = host.transcript_store().expect("store");

    // 共享尾段也作为同根核心消息和分叉运行中子域的中间段，必须等末引用解除。
    let [shared, tail, body, replaced, folded] = ["A", "B", "C", "X", "Y"].map(|s| s.repeat(SIZE));
    let first = format!("{replaced}{shared}{tail}");
    let second = format!("{folded}{shared}{tail}");
    let mut original = entry(&source, GEN, 1, Kind::Unknown, &first);
    append(store, original.clone());
    append(store, entry(&source, GEN, 2, Kind::ToolCall, &second));
    let core = format!("{body}{tail}{body}");
    append(store, entry(&source, GEN, 3, Kind::AssistantMessage, &core));
    append(
        store,
        delegation(&branch, GEN, 1, "running", SubagentStatus::Running),
    );
    let running = format!("{shared}{tail}{body}");
    let mut child = entry(&branch, GEN, 2, Kind::Unknown, &running);
    child.delta.subagent_session_id = Some("running".into());
    child.delta.is_complete = false;
    append(store, child);
    store.flush_session_clean(&source)?;
    store.flush_session_clean(&branch)?;
    drop(owner);
    assert_eq!(probe.prompts(), 0);
    let (host, probe) = if legacy {
        host.shutdown().await;
        drop(host);
        install_legacy_window(&tmp, &source, 2, None)?;
        super::super::start_host(&tmp)
    } else {
        (host, probe)
    };
    let store = host.transcript_store().expect("store");
    let conn = db(store.db_path());
    let size = i64::try_from(SIZE)?;
    let segment = |anchor: i64, index: i64| -> rusqlite::Result<String> {
        conn.query_row(
            "SELECT blob_id FROM history_segments WHERE root_session_id=?1 AND anchor_seq=?2
                AND field='text' AND byte_offset=?3 AND byte_len=?4",
            rusqlite::params![source, anchor, index * size, size],
            |r| r.get(0),
        )
    };
    let ids = [
        segment(1, 0)?,
        segment(2, 0)?,
        segment(1, 1)?,
        segment(1, 2)?,
        segment(3, 0)?,
    ];
    let verify = |segments, originals, expected| {
        verify_refs(&conn, store, &ids, segments, originals, expected)
    };
    let held = if legacy { 0 } else { 3 };
    verify(12, 6 + held, [1, 1, 2, 2, 2])?;
    update(&mut original, 4, DeltaMergeMode::Replace);
    original.delta.text_delta = Some("short".into());
    append(store, original);
    store.flush_session_clean(&source)?;
    verify(9, 4 + held, [0, 1, 2, 2, 2])?;

    for n in [1, 0] {
        let report = store.compact_cold_history(cold(&source))?;
        if legacy {
            assert_eq!((report.compacted_items, report.freed_blob_files), (n, n));
            verify(6, 4, [0, 0, 1, 2, 2])?;
        } else {
            // 原文仍持有独占段和共享段，直至源会话硬删除。
            assert_eq!((report.compacted_items, report.freed_blob_files), (n, 0));
            verify(6, 7, [0, 1, 2, 2, 2])?;
            verify_folded(store, &source, &second)?;
        }
        assert!(items(store, &source, GEN, None)[2].text.eq(&core));
        assert!(
            items(store, &branch, GEN, Some("running"))[0]
                .text
                .eq(&running)
        );
    }
    store.delete_session_hard(&source)?;
    verify(3, 3, [0, 0, 1, 1, 1])?;
    assert!(
        items(store, &branch, GEN, Some("running"))[0]
            .text
            .eq(&running)
    );
    store.delete_session_hard(&branch)?;
    verify(0, 0, [0; 5])?;
    assert!(store.history_view(&branch)?.is_none());
    drop(conn);
    assert_eq!(probe.prompts(), 0);
    host.shutdown().await;
    Ok(())
}
