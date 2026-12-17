//! IMB-023 至 026。同一用例只打开本次独占创建的合成根。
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
