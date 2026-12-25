//! IMB-023 至 026、IVW-008、VMSG-001。同一用例只打开本次独占创建的合成根。
use super::super::{TempTestDir, history_entry};
use super::{CommandPayload, CommandResponse, InProcessProtocolClient, setup};
use auriga_node::test_support::{HostSnapshotReadAdapter, snapshot::SnapshotReadSource};
use auriga_protocol::{
    DeltaMergeMode, FileDiffChangeKind, FileDiffEntry, FileDiffPayload, HistoryField,
    HistoryStatus, SessionHistoryPageParams, SessionHistoryPageResult, SubagentDelegationPayload,
    SubagentStatus, TimelineEventStamp, TimelineGeneration, TimelineItemKind as Kind,
};
use auriga_transcript_store::{
    ColdCompactionRequest, TranscriptDeltaEntry as Entry, TranscriptStore, TranscriptStoreConfig,
    TurnPageDirection, WriteAcceptance,
};
use rusqlite::{Connection, OpenFlags};
use std::{num::NonZeroU64, path::Path, sync::Arc, time::Duration};

#[cfg(feature = "transcript-performance")]
#[path = "history_budget.rs"]
mod budget;
#[path = "history_facts.rs"]
mod facts;
#[path = "history_fork.rs"]
mod fork;
#[path = "history_restore.rs"]
mod restore;

type Check = Result<(), Box<dyn std::error::Error>>;

fn db(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("fixture reader")
}

fn count(conn: &Connection, sql: &str) -> u32 {
    conn.query_row(sql, [], |r| r.get(0)).expect("count")
}

// 只对已关库的临时夹具构造旧 v7 行，保留 text 窗口和旧版工具字段的损失统计。
// 原文索引和见证共用物理对象，窗口或其他条目仍持有引用时不能移除。
fn install_legacy_window(
    tmp: &TempTestDir,
    root: &str,
    anchor: i64,
    display: Option<&auriga_protocol::DisplayFacts>,
) -> Check {
    let mut conn = Connection::open(tmp.sub("data").join("transcript.db"))?;
    let tx = conn.transaction()?;
    assert_eq!(
        tx.execute(
            "UPDATE transcript_events SET payload_json=json_remove(payload_json,
             '$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds')
             WHERE root_session_id=?1 AND anchor_seq=?2 AND json_type(payload_json,'$.aurigaOriginalsV1')='object'",
            rusqlite::params![root,anchor]
        )?,1
    );
    if let Some(display) = display {
        assert_eq!(tx.execute(
            "UPDATE transcript_events SET payload_json=json_set(payload_json,'$.display',json(?3))
             WHERE root_session_id=?1 AND anchor_seq=?2",
            rusqlite::params![root,anchor,serde_json::to_string(display)?]
        )?,1);
    }
    assert!(
        tx.execute(
            "DELETE FROM history_segments WHERE root_session_id=?1 AND anchor_seq=?2
         AND (field IN ('raw_message','tool_input','tool_output') OR field GLOB 'witness-*')",
            rusqlite::params![root, anchor]
        )? > 0
    );
    tx.execute(
        "DELETE FROM session_blob_refs WHERE root_session_id=?1 AND blob_id LIKE 'tz-seg-%'
         AND NOT EXISTS(SELECT 1 FROM history_segments s WHERE s.root_session_id=?1 AND s.blob_id=session_blob_refs.blob_id)",
        [root]
    )?;
    tx.commit()?;
    Ok(())
}

fn open(dir: &Path) -> TranscriptStore {
    TranscriptStore::open(
        dir.join("transcript.db"),
        dir.join("blobs"),
        TranscriptStoreConfig {
            max_item_persist_bytes: 4096,
            flush_window: Duration::from_secs(30),
            ..Default::default()
        },
    )
    .expect("fixture store")
}

fn entry(sid: &str, g: TimelineGeneration, seq: u64, kind: Kind, text: &str) -> Entry {
    let mut e = history_entry(g, seq);
    sid.clone_into(&mut e.root_session_id);
    e.delta.kind = kind;
    e.delta.text_delta = Some(text.to_owned());
    e
}

fn update(e: &mut Entry, seq: u64, mode: DeltaMergeMode) {
    e.stamp = TimelineEventStamp::try_in_place_update(
        e.stamp.generation(),
        NonZeroU64::new(seq).expect("seq"),
        e.stamp.anchor_seq(),
    )
    .expect("update");
    e.merge_mode = mode;
}

fn append(store: &TranscriptStore, item: Entry) {
    assert_eq!(
        store.append_delta(item).expect("submit"),
        WriteAcceptance::Queued
    );
}

fn request(sid: &str, g: TimelineGeneration, scope: Option<&str>) -> SessionHistoryPageParams {
    SessionHistoryPageParams {
        session_id: sid.into(),
        generation: Some(g),
        subagent_session_id: scope.map(str::to_owned),
        direction: None,
        cursor_turn: None,
        turns_per_page: None,
        recovery_after_seq: None,
        target_seq: None,
        expanded_scopes: None,
        continuation: None,
        recovery_id: None,
    }
}

fn page(
    store: &Arc<TranscriptStore>,
    sid: &str,
    g: TimelineGeneration,
    scope: Option<&str>,
) -> SessionHistoryPageResult {
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owner = Arc::new(());
    let result = reader
        .bound_page(Arc::downgrade(&owner), &request(sid, g, scope))
        .expect("page");
    assert_eq!(result.generation, Some(g));
    assert!(result.next_continuation.is_none() && !result.has_write_gap);
    result
}

#[test]
fn ivw_008_ordinary_cursor_survives_split_token_eviction() -> Check {
    use auriga_node::test_support::snapshot::HistoryError;
    use auriga_transcript_store::store::FailureStage;

    for scope in [None, Some("child")] {
        let tmp = TempTestDir::new_private("ivw008");
        let store = Arc::new(open(&tmp.path));
        let g = TimelineGeneration::new(42, 3);
        let forward = scope.is_some();
        // 首轮 1001 项，其后 10 个单项轮。第二页补齐拆轮后还剩一个完整轮。
        for seq in 1..=1011_u64 {
            let mut e = entry("r", g, seq, Kind::ToolCall, "x");
            e.delta.subagent_session_id = scope.map(str::to_owned);
            e.delta.turn_index = u32::try_from(if forward {
                seq.saturating_sub(1001)
            } else {
                (seq - 1).min(10)
            })?;
            append(&store, e);
        }
        store.flush_session_clean("r")?;
        store.note_unknown_gap("r", g.encode_token(), FailureStage::AdapterRejected);
        let reader = HostSnapshotReadAdapter::new(store.clone());
        let owner = Arc::new(());
        let read = |p: &SessionHistoryPageParams| reader.bound_page(Arc::downgrade(&owner), p);
        let initial = request("r", g, scope);
        let started = std::time::Instant::now();
        let first = read(&initial).expect("first fragment");
        assert!(first.has_write_gap && first.next_cursor_turn.is_none());
        assert_eq!(first.items.len(), 1000);
        assert_eq!(first.first_turn_complete, Some(forward));
        assert_eq!(first.last_turn_complete, Some(!forward));
        let mut next = initial.clone();
        next.continuation = first.next_continuation;
        assert!(next.continuation.is_some());
        let seam = read(&next).expect("complete split turn");
        assert!(seam.has_write_gap && seam.next_continuation.is_some());
        assert_eq!(seam.items.len(), 10);
        assert_eq!(seam.first_turn_complete, Some(!forward));
        assert_eq!(seam.last_turn_complete, Some(forward));
        assert_eq!(seam.next_cursor_turn, Some(if forward { 10 } else { 0 }));

        // 同一读取者最多保留两个活动快照。保留旧令牌作反例，实际翻页只交跨轮游标。
        next.continuation = seam.next_continuation;
        for _ in 0..2 {
            let fresh = read(&initial).expect("new active snapshot");
            assert!(fresh.next_continuation.is_some());
        }
        assert!(matches!(read(&next), Err(HistoryError::Restart)));
        assert!(started.elapsed() < Duration::from_secs(30));
        next.continuation = None;
        next.cursor_turn = seam.next_cursor_turn;
        let last = read(&next).expect("ordinary cursor after eviction");
        assert!(last.has_write_gap && last.next_continuation.is_none());
        assert_eq!(last.next_cursor_turn, None);
        assert_eq!(last.boundary_seq, first.boundary_seq);
        assert_eq!(last.items.len(), 1);
        assert_eq!(Some(last.items[0].turn_index), next.cursor_turn);
        drop(reader);
        store.shutdown()?;
    }
    Ok(())
}

#[test]
fn vmsg_001_user_and_assistant_inline_projection_boundary() -> Check {
    let tmp = TempTestDir::new_private("vmsg001");
    let store = Arc::new(TranscriptStore::open(
        tmp.sub("t.db"),
        tmp.sub("blobs"),
        TranscriptStoreConfig::default(),
    )?);
    let g = TimelineGeneration::new(42, 4);
    let kinds = [Kind::UserPrompt, Kind::AssistantMessage];
    for (i, kind) in kinds.into_iter().cycle().take(4).enumerate() {
        let size = 4096 + i / 2;
        let tail = format!("\n**末尾**{i}  ");
        let body = format!("  {}{tail}", "x".repeat(size - 2 - tail.len()));
        append(&store, entry("r", g, u64::try_from(i)? + 1, kind, &body));
    }
    store.flush_session_clean("r")?;
    let history = page(&store, "r", g, None);
    assert_eq!(history.items.len(), 4);
    for (i, item) in history.items.iter().enumerate() {
        assert_eq!(item.kind, kinds[i % 2]);
        assert!(item.is_complete);
        if i < 2 {
            assert!(item.details.is_none() && item.text.len() == 4096);
        } else {
            assert_eq!(item.text.len(), 1024);
            let refs = item.details.as_ref().expect("message reference");
            assert_eq!(refs.len(), 1);
            assert_eq!(refs[0].field, HistoryField::Message);
            assert_eq!(refs[0].status, HistoryStatus::Available);
            assert_eq!(refs[0].raw_bytes, Some(4097));
        }
    }
    store.shutdown()?;
    Ok(())
}

fn diff(preview: &str, n: u64, id: Option<String>) -> FileDiffPayload {
    FileDiffPayload {
        item_id: "turn-diff".into(),
        total_raw_bytes: n,
        files: vec![FileDiffEntry {
            path: "sample.rs".into(),
            kind: FileDiffChangeKind::Update,
            move_path: None,
            byte_len: n,
            preview: preview.into(),
            truncated: true,
            diff_blob_id: id,
        }],
    }
}

fn delegation(
    sid: &str,
    g: TimelineGeneration,
    seq: u64,
    child: &str,
    status: SubagentStatus,
) -> Entry {
    let mut e = entry(sid, g, seq, Kind::SubagentDelegation, "delegate");
    e.delta.is_complete = status != SubagentStatus::Running;
    e.delta.delegation = Some(SubagentDelegationPayload {
        delegation_id: format!("delegate-{seq}"),
        subagent_session_id: child.into(),
        parent_session_id: sid.into(),
        parent_tool_call_id: None,
        title: child.into(),
        status,
    });
    e
}

fn cold(sid: &str) -> ColdCompactionRequest {
    ColdCompactionRequest {
        archived_session_ids: vec![sid.into()],
        subagent_cutoff_ms: None,
        min_inline_bytes: 1024,
        max_vacuum_pages: 64,
        now_ms: 1_800_000_000_000,
    }
}

// 只恢复测试探针的固定合成记录，确认分叉确实经控制面创建。
async fn register_and_fork(
    tmp: &TempTestDir,
    owner: &mut InProcessProtocolClient,
) -> (String, String) {
    use auriga_protocol::{ExternalSessionPromptParams, SessionForkParams};
    let CommandResponse::ExternalSessionPrompt(registered) = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: tmp.sub("ws").to_string_lossy().into_owned(),
                harness_id: "codex".into(),
                native_session_id: "probe-ext-02".into(),
                title: None,
                text: None,
                attachment_blob_ids: vec![],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("register")
    else {
        panic!("registration result")
    };
    assert!(registered.newly_registered && registered.run_id.is_none());
    let CommandResponse::SessionFork(forked) = owner
        .send_command(CommandPayload::SessionFork(SessionForkParams {
            session_id: registered.session_id.clone(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("fork")
    else {
        panic!("fork result")
    };
    assert_eq!(forked.source_session_id, registered.session_id);
    assert_ne!(forked.forked_session_id, registered.session_id);
    (registered.session_id, forked.forked_session_id)
}

#[test]
fn d18_gap_pagination_accounts_for_both_tool_field_markers() -> Check {
    use auriga_transcript_store::store::FailureStage;
    let tmp = TempTestDir::new_private("d18-gap-page");
    let store = Arc::new(open(&tmp.path));
    let g = TimelineGeneration::new(18, 3);
    for seq in 1..=900 {
        let mut e = entry("r", g, seq, Kind::ToolCall, "x");
        e.delta.display = Some(Box::new(auriga_protocol::DisplayFacts {
            input: Some("i".into()),
            output: Some("o".into()),
            ..Default::default()
        }));
        append(&store, e);
    }
    store.flush_session_clean("r")?;
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owner = Arc::new(());
    let mut query = request("r", g, None);
    let page = reader
        .bound_page(Arc::downgrade(&owner), &query)
        .expect("before gap");
    assert!(!page.has_write_gap);
    store.note_unknown_gap("r", g.encode_token(), FailureStage::AdapterRejected);
    let result = reader.validate_delivery(
        Arc::downgrade(&owner),
        &CommandPayload::SessionHistoryPage(query.clone()),
        &mut CommandResponse::SessionHistoryPage(page),
    );
    assert!(
        matches!(
            result,
            Err(auriga_node::test_support::snapshot::HistoryError::Restart)
        ),
        "late gap must restart: {result:?}"
    );
    let mut seen = std::collections::HashSet::new();
    let mut pages = 0;
    loop {
        let p = reader
            .bound_page(Arc::downgrade(&owner), &query)
            .expect("bounded gap page");
        assert!(p.has_write_gap && !p.items.is_empty());
        assert!(serde_json::to_vec(&p)?.len() < auriga_protocol::MAX_CONTROL_FRAME_BYTES);
        for row in p.items {
            assert!(seen.insert(row.item_key) && row.text.is_empty());
            let fields = row.display.expect("tool");
            assert!(fields.input.as_deref() == Some("") && fields.output.as_deref() == Some(""));
            let refs = row.details.expect("refs");
            for key in [HistoryField::ToolInput, HistoryField::ToolOutput] {
                assert!(
                    refs.iter()
                        .any(|r| r.field == key && r.status == HistoryStatus::WriteGap)
                );
            }
        }
        pages += 1;
        query.continuation = p.next_continuation;
        if query.continuation.is_none() {
            break;
        }
    }
    assert!(pages > 1);
    assert_eq!(seen.len(), 900);
    store.shutdown()?;
    Ok(())
}
