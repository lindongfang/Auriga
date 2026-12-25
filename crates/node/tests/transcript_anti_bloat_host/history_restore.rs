//! 控制备份排除展示库。用同一批关库数据分别复制展示库、恢复控制封包。
use super::*;
use auriga_node::test_support::{
    backup::{self, RestoreIdentityMode},
    control_port::ControlStore,
    control_store::{ControlStoreConfig, SqliteControlStore},
    keyvault_adapter::build_keyvault_policy,
};
use auriga_protocol::{ExternalSessionPreviewParams, HistoryDetailParams, TurnUsagePayload};
use auriga_transcript_store::{TRUNCATION_MARKER, blob_file_path};
use std::{fs, io::Cursor};

fn origins(path: &Path, roots: [&str; 3]) -> Check {
    let c = db(path);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM sessions"), 3);
    assert_eq!(
        count(
            &c,
            "SELECT COUNT(*) FROM sessions WHERE native_session_id='probe-ext-01'"
        ),
        0
    );
    assert_eq!(count(&c, "SELECT COUNT(*) FROM session_provenance"), 2);
    let expected = [
        (None, None, None),
        (Some("external"), Some(42_i64), Some("includes_external")),
        (Some("internal"), None, Some("includes_external")),
    ];
    for (root, wanted) in roots.into_iter().zip(expected) {
        let (source, start, origin): (Option<String>, Option<i64>, Option<String>) = c.query_row(
            "SELECT creation_source,first_managed_at_ms,history_origin
                FROM sessions LEFT JOIN session_provenance USING(session_id) WHERE session_id=?1",
            [root],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!((source.as_deref(), start, origin.as_deref()), wanted);
    }
    Ok(())
}

fn seed(dir: &Path, sid: &str, g: TimelineGeneration) -> Check {
    let store = open(dir);
    let mut pending = entry(sid, g, 1, Kind::ToolCall, &"未完成🌱".repeat(1000));
    pending.delta.is_complete = false;
    append(&store, pending);
    let mut preview = entry(sid, g, 2, Kind::FileDiff, "");
    preview.delta.file_diff = Some(diff("+片段", 9000, None));
    append(&store, preview);
    let mut usage = entry(sid, g, 3, Kind::TurnUsage, "");
    usage.delta.turn_usage = Some(TurnUsagePayload {
        model_context_window: Some(32_768),
        ..Default::default()
    });
    usage.delta.created_at_ms = Some(123);
    append(&store, usage.clone());
    store.flush_session_clean(sid)?;
    update(&mut usage, 4, DeltaMergeMode::Replace);
    usage.delta.created_at_ms = Some(456);
    append(&store, usage);
    let mut cut = entry(sid, g, 5, Kind::UserPrompt, "truncate turn");
    cut.delta.turn_index = 1;
    append(&store, cut);
    store.flush_session_clean(sid)?;
    store.record_turn_anchor(sid, g, 0, "native-0")?;
    store.record_turn_anchor(sid, g, 1, "native-1")?;
    // 展示窗行内存放。原文登记和见证共用唯一的外置对象。
    let conn = db(store.db_path());
    assert_eq!(count(&conn, "SELECT COUNT(*) FROM blobs"), 1);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM history_segments WHERE field='text'"
        ),
        0
    );
    drop(conn);
    store.shutdown()?;
    Ok(())
}

fn check_schema(store: &TranscriptStore) -> Check {
    let conn = db(store.db_path());
    assert_eq!(count(&conn, "PRAGMA user_version"), 7);
    assert_eq!(count(&conn, "PRAGMA auto_vacuum"), 2);
    assert_eq!(
        conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))?,
        "wal"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_schema WHERE type='index' AND name IN
         ('gap_scope','execution_scope','execution_item','history_segment_object')"
        ),
        4
    );
    assert_eq!(
        count(&conn, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
    assert_eq!(count(&conn, "SELECT count(*) FROM history_segments"), 2);
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM history_segments WHERE field='raw_message'"
        ),
        1
    );
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM history_segments WHERE field GLOB 'witness-raw_message-*'"
        ),
        1
    );
    Ok(())
}

fn check_history(
    store: &Arc<TranscriptStore>,
    sid: &str,
    g: TimelineGeneration,
    turns: usize,
) -> Check {
    check_schema(store)?;
    let anchors = store.list_turn_anchors(sid, g)?;
    assert_eq!(
        anchors.as_slice(),
        &[(0, "native-0".to_owned()), (1, "native-1".to_owned())][..turns]
    );
    let p = page(store, sid, g, None);
    assert_eq!(p.items.len(), 2 + turns);
    let pending = &p.items[0];
    assert!(!pending.is_complete && pending.created_at_ms.is_none());
    let stored = store.query_turns_page(sid, g, TurnPageDirection::ForwardFromFirst, None, 1)?;
    let raw = &stored.items[0];
    let (prefix, suffix) = raw.text.split_once(TRUNCATION_MARKER).expect("loss marker");
    let dropped = "未完成🌱".repeat(1000).len() - prefix.len() - suffix.len();
    assert!(dropped > 0);
    assert_eq!(raw.truncated_bytes, dropped as u64);
    let source = &pending.details.as_ref().expect("source")[0];
    let original = "未完成🌱".repeat(1000);
    assert_eq!(
        (
            source.field,
            source.status,
            source.discarded_bytes,
            source.raw_bytes
        ),
        (
            HistoryField::Message,
            HistoryStatus::Available,
            None,
            Some(original.len() as u64)
        )
    );
    let (bytes, next, status) =
        store
            .history_view(sid)?
            .expect("view")
            .detail(&HistoryDetailParams {
                session_id: sid.into(),
                generation: g,
                subagent_session_id: None,
                field: source.field,
                item_key: pending.item_key.clone(),
                revision: source.revision.clone(),
                offset: 0,
            })?;
    assert_eq!((next, status), (None, HistoryStatus::Complete));
    assert!(bytes.eq(original.as_bytes()));
    let preview = &p.items[1];
    assert!(preview.file_diff.eq(&Some(diff("+片段", 9000, None))));
    let field = &preview.details.as_ref().expect("preview")[0];
    assert_eq!(
        (field.field, field.status),
        (HistoryField::DiffText, HistoryStatus::SourceMissing)
    );
    let view = store.history_view(sid)?.expect("view");
    assert!(
        view.detail(&HistoryDetailParams {
            session_id: sid.into(),
            generation: g,
            subagent_session_id: None,
            field: field.field,
            item_key: preview.item_key.clone(),
            revision: field.revision.clone(),
            offset: 0
        })
        .is_err()
    );
    let usage = &p.items[2];
    assert_eq!(
        (
            usage.stamp.anchor_seq().get(),
            usage.stamp.event_seq().get()
        ),
        (3, 4)
    );
    assert_eq!(usage.created_at_ms, Some(123));
    assert_eq!(
        usage.turn_usage.and_then(|u| u.model_context_window),
        Some(32_768)
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn imb_023_provenance_and_unfinished_preview_on_one_restore() -> Check {
    let tmp = TempTestDir::new_private("imb023");
    let (host, probe, mut owner, sid) = setup(&tmp).await;
    let source = tmp.sub("data");
    let control = source.join("control.db");
    let history = source.join("transcript.db");
    let inventory = || {
        (
            host.control_store()
                .list_sessions(true)
                .expect("inventory")
                .len(),
            count(&db(&history), "SELECT count(*) FROM transcript_events"),
        )
    };
    let before = inventory();
    assert!(
        matches!(owner.send_command(CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams{
        workspace_path: tmp.sub("ws").to_string_lossy().into_owned(), harness_id:"codex".into(),
        native_session_id:"probe-ext-01".into(),
    })).await, Ok(CommandResponse::ExternalSessionPreview(p)) if !p.items.is_empty())
    );
    assert_eq!(inventory(), before);
    let (external, branch) = register_and_fork(&tmp, &mut owner).await;
    assert_eq!(probe.prompts(), 0);
    drop(owner);
    host.shutdown().await;
    drop(host);
    // 现有来源保存能力是可空列，明确构造旧记录，不能根据原生 ID 猜测。
    let roots = [sid.as_str(), external.as_str(), branch.as_str()];
    Connection::open(&control)?.execute(
        "INSERT INTO session_provenance VALUES
        (?1,'external',42,'includes_external'),(?2,'internal',NULL,'includes_external')",
        [&external, &branch],
    )?;
    origins(&control, roots)?;
    let g = TimelineGeneration::new(23, 1);
    seed(&source, &sid, g)?;
    let package = tmp.sub("history.auri");
    assert_eq!(
        count(&db(&control), "SELECT count(*) FROM node_identity"),
        1
    );
    let c = SqliteControlStore::open(&control, ControlStoreConfig::default()).expect("source");
    backup::create_online_backup(&source, &c, &package).expect("synthetic backup");
    c.shutdown().expect("close");
    assert!(
        backup::verify_backup(&package)
            .expect("verify")
            .manifest
            .excludes_transcript_db
    );
    let target = tmp.sub("copy");
    fs::create_dir(&target)?;
    let wal = history.with_extension("db-wal");
    assert!(!wal.try_exists()? || fs::metadata(&wal)?.len() == 0);
    let copied = target.join("transcript.db");
    fs::copy(&history, &copied)?;
    // 控制封包不含展示原件。连同数据库复制唯一已登记的外置段，核实恢复过程不改写它。
    let id: String = db(&history).query_row(
        "SELECT blob_id FROM history_segments WHERE field='raw_message'",
        [],
        |r| r.get(0),
    )?;
    let src = blob_file_path(&source.join("blobs"), &id)?;
    let dst = blob_file_path(&target.join("blobs"), &id)?;
    fs::create_dir_all(dst.parent().expect("shard"))?;
    fs::copy(&src, &dst)?;
    let object = fs::read(&src)?;
    let original = fs::read(&history)?;
    let payload = fs::read(&package)?;
    let policy = build_keyvault_policy(&target, false, true, Some("imb023-fixture".into()));
    let result = backup::restore_backup_with_policy_and_terminal(
        &target,
        &package,
        true,
        &policy,
        &mut Cursor::new(b"RESTORE\n"),
        &mut std::io::sink(),
    )
    .expect("isolated test restore");
    assert_eq!(result.mode, RestoreIdentityMode::CrossMachineRotated);
    assert!(fs::read(&copied)?.eq(&original));
    assert!(fs::read(&dst)?.eq(&object));
    origins(&target.join("control.db"), roots)?;
    let store = Arc::new(open(&target));
    check_history(&store, &sid, g, 2)?;
    let next = TimelineGeneration::new(23, 2);
    store.revert_session_turns(&sid, next, 1)?;
    check_history(&store, &sid, next, 1)?;
    store.shutdown()?;
    drop(store);
    let store = Arc::new(open(&target));
    check_history(&store, &sid, next, 1)?;
    store.shutdown()?;
    assert!(fs::read(&history)? == original && fs::read(&package)? == payload);
    assert!(fs::read(&src)? == object && fs::read(&dst)? == object);
    Ok(())
}
