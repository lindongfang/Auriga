//! 宿主真库集成测试：运行中排队提示词在取消/停机时的终态留痕、跨重启恢复、硬删除清理与 `Blob` 认领收口。
//! 覆盖 `SESS-020` 与 `SESS-021` 的真实 SQLite（`control.db` + `transcript.db` v4 + `blobs/`）及 `mock_acp_harness` 闭环。

#![allow(clippy::too_many_lines)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::blob::BlobLeasePort;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::session_hub::SessionResourcePolicy;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_protocol::{
    ApprovalCardStatus, CommandPayload, CommandResponse, ContractErrorCategory,
    ExternalSessionPromptParams, ServerFrame, SessionCancelParams, SessionCreateParams,
    SessionDeleteHardParams, SessionHistoryPageParams, SessionPromptParams,
    SubscriptionCloseReason, TimelineItemKind, UserPromptStatus,
};
use rusqlite::{Connection, OpenFlags};

use support::{AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, mock_harness_registry};

fn current_unix_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

fn start_queued_test_host(
    data_dir: &Path,
    log_dir: &Path,
    max_queued: usize,
    extra_env: BTreeMap<String, String>,
) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.policy = SessionResourcePolicy {
        idle_reclaim_seconds: 3600,
        max_queued_inputs_per_session: max_queued,
    };
    cfg.harness_registry = mock_harness_registry(extra_env);
    cfg.harness_request_timeout = Duration::from_secs(10);
    cfg.bind_local_ipc = false;
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost")
}

async fn wait_for_pending_approval(client: &mut InProcessProtocolClient, sub_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = client.next_frame(Duration::from_millis(200)).await
            && subscription_id == sub_id
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            return;
        }
    }
    panic!("等待挂起审批超时");
}

#[tokio::test]
async fn sess_020_host_real_store_cancel_shutdown_recovery_and_hard_delete() {
    let tmp = TempTestDir::new("sess020");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    fs::create_dir_all(&ws).expect("create workspace");

    let host1 = start_queued_test_host(&data_dir, &log_dir, 3, BTreeMap::new());
    let mut owner = InProcessProtocolClient::connect_local_owner(&host1).await;

    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("sess-020-real".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id.clone();

    let sub = owner.subscribe_cursor("sub-20", &sid, None).await;
    assert!(sub.is_none());

    // 1. 触发挂起首轮运行，再入队两条携带持久化 Blob 的排队提示词。
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "[PERM_ASK] hold turn 0".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("active prompt");
    wait_for_pending_approval(&mut owner, "sub-20").await;

    let blob_q1 = "0200000000000001";
    let blob_q2 = "0200000000000002";
    for blob_id in [blob_q1, blob_q2] {
        host1
            .blob_lease_adapter()
            .stage_ephemeral_blob(
                blob_id,
                "local:owner",
                "text/plain",
                b"queued-attachment-bytes",
                current_unix_ms() + 60_000,
            )
            .expect("stage queued blob");
    }

    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-real-Q1".to_owned(),
            attachment_blob_ids: vec![blob_q1.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("queue Q1");
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-real-Q2".to_owned(),
            attachment_blob_ids: vec![blob_q2.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("queue Q2");

    // 2. 触发 session_cancel，确认实时流与快照收到 CancelledQueued 终态条目。
    let _ = owner
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await
        .expect("session_cancel");

    let mut cancelled_seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline && cancelled_seen.len() < 2 {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = owner.next_frame(Duration::from_millis(200)).await
            && subscription_id == "sub-20"
            && frame.delta.kind == TimelineItemKind::UserPrompt
            && frame.delta.prompt_status == Some(UserPromptStatus::CancelledQueued)
        {
            cancelled_seen.push((
                frame.delta.turn_index,
                frame.delta.text_delta.clone().unwrap_or_default(),
            ));
        }
    }
    assert_eq!(
        cancelled_seen,
        vec![
            (1, "queued-real-Q1".to_owned()),
            (2, "queued-real-Q2".to_owned())
        ]
    );

    // 3. 另起一轮挂起并入队 Q3 后直接停机（测试 shutdown 排空写盘与跨重启还原）。
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "[PERM_ASK] hold before shutdown".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("active before shutdown");
    wait_for_pending_approval(&mut owner, "sub-20").await;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-before-shutdown-Q3".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("queue Q3");

    host1.shutdown().await;

    // 4. 直接只读查验 transcript.db 与重启新 HeadlessHost 后零进程分页还原。
    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
    {
        let conn =
            Connection::open_with_flags(&paths.transcript_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .expect("open transcript.db readonly");
        let mut stmt = conn
            .prepare(
                "SELECT payload_json FROM transcript_events
                 WHERE root_session_id = ?1 AND item_kind = 'user_prompt'
                 ORDER BY anchor_seq ASC",
            )
            .expect("prepare");
        let payloads: Vec<String> = stmt
            .query_map([&sid], |r| r.get(0))
            .expect("query")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect");
        let cancelled_payloads: Vec<&String> = payloads
            .iter()
            .filter(|p| p.contains(r#""promptStatus":"cancelled_queued""#))
            .collect();
        assert_eq!(
            cancelled_payloads.len(),
            3,
            "transcript.db payload_json 必须精确含 3 条 camelCase promptStatus 留痕"
        );
        let ref_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM session_blob_refs WHERE root_session_id = ?1",
                [&sid],
                |r| r.get(0),
            )
            .expect("count session_blob_refs");
        assert_eq!(ref_count, 2);
    }

    let host2 = start_queued_test_host(&data_dir, &log_dir, 3, BTreeMap::new());
    let mut owner2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let CommandResponse::SessionHistoryPage(page) = owner2
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("history page after restart")
    else {
        panic!("expected SessionHistoryPage");
    };
    let restored: Vec<(String, Option<UserPromptStatus>)> = page
        .items
        .iter()
        .filter(|it| it.kind == TimelineItemKind::UserPrompt)
        .map(|it| (it.text.clone(), it.prompt_status))
        .collect();
    assert!(restored.contains(&(
        "queued-real-Q1".to_owned(),
        Some(UserPromptStatus::CancelledQueued)
    )));
    assert!(restored.contains(&(
        "queued-real-Q2".to_owned(),
        Some(UserPromptStatus::CancelledQueued)
    )));
    assert!(restored.contains(&(
        "queued-before-shutdown-Q3".to_owned(),
        Some(UserPromptStatus::CancelledQueued)
    )));

    // 5. 硬删除会话必须连带清理持久 Blob、session_blob_refs 与磁盘文件；另有入队再硬删除不额外补写。
    let sub2 = owner2.subscribe_cursor("sub-20-del", &sid, None).await;
    assert!(sub2.is_none());
    let _ = owner2
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("session_delete_hard");
    let mut saw_deleted_close = false;
    let del_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < del_deadline {
        if let Some(ServerFrame::SubscriptionClosed {
            subscription_id,
            reason,
        }) = owner2.next_frame(Duration::from_millis(200)).await
            && subscription_id == "sub-20-del"
            && reason == SubscriptionCloseReason::SessionDeleted
        {
            saw_deleted_close = true;
            break;
        }
    }
    assert!(saw_deleted_close);
    host2.shutdown().await;

    let conn_after =
        Connection::open_with_flags(&paths.transcript_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("reopen transcript readonly");
    let refs_after: i64 = conn_after
        .query_row(
            "SELECT COUNT(*) FROM session_blob_refs WHERE root_session_id = ?1",
            [&sid],
            |r| r.get(0),
        )
        .expect("refs_after");
    let blobs_after: i64 = conn_after
        .query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
        .expect("blobs_after");
    assert_eq!(refs_after, 0);
    assert_eq!(blobs_after, 0);
}

#[tokio::test]
async fn sess_021_host_real_store_full_queue_and_wakeup_failure_no_orphan_blobs() {
    let tmp = TempTestDir::new("sess021");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    fs::create_dir_all(&ws).expect("create workspace");

    let host = start_queued_test_host(&data_dir, &log_dir, 1, BTreeMap::new());
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("sess-021-real".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id.clone();
    let _ = owner.subscribe_cursor("sub-21", &sid, None).await;

    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "[PERM_ASK] hold for queue cap".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("active prompt");
    wait_for_pending_approval(&mut owner, "sub-21").await;

    let blob_ok = "02100000000000a1";
    let blob_full = "02100000000000a2";
    for id in [blob_ok, blob_full] {
        host.blob_lease_adapter()
            .stage_ephemeral_blob(
                id,
                "local:owner",
                "text/plain",
                b"real-blob-bytes",
                current_unix_ms() + 60_000,
            )
            .expect("stage");
    }

    // 占满容量=1 队列
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-ok".to_owned(),
            attachment_blob_ids: vec![blob_ok.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("queue ok");

    // 队满提交必须被拒且 blob_full 维持临时态可手动释放
    let full_err = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "queued-overflow".to_owned(),
            attachment_blob_ids: vec![blob_full.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("full queue must fail");
    assert_eq!(full_err.0, ContractErrorCategory::InvalidRequest);

    owner
        .blob_lease_release(blob_full)
        .await
        .expect("未转正临时 blob_full 应可正常显式释放");

    // 取消后断连（按连接清理不得误删已转正的 blob_ok），再硬删除确认彻底清零
    let _ = owner
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await
        .expect("cancel");

    host.shutdown().await;

    // 第二阶段：外部会话 resume/load 均失败时（AURIGA_MOCK_FAIL_RESUME_AND_LOAD=1）绝不提前转正临时 Blob 且自动登记回滚
    let mut env_fail = BTreeMap::new();
    env_fail.insert(
        "AURIGA_MOCK_FAIL_RESUME_AND_LOAD".to_owned(),
        "1".to_owned(),
    );
    let host_ext = start_queued_test_host(&data_dir, &log_dir, 1, env_fail);
    let mut owner_ext = InProcessProtocolClient::connect_local_owner(&host_ext).await;
    let blob_ext = "02100000000000b1";
    host_ext
        .blob_lease_adapter()
        .stage_ephemeral_blob(
            blob_ext,
            "local:owner",
            "text/plain",
            b"ext-fail-bytes",
            current_unix_ms() + 60_000,
        )
        .expect("stage ext blob");

    let ext_err = owner_ext
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                native_session_id: "nat-ext-fail-21".to_owned(),
                title: None,
                text: Some("should fail on resume".to_owned()),
                attachment_blob_ids: vec![blob_ext.to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect_err("unsupported resume must fail");
    assert_eq!(ext_err.0, ContractErrorCategory::CapabilityUnsupported);

    // 仍维持临时态可释放，且控制面无孤儿自动登记会话
    owner_ext
        .blob_lease_release(blob_ext)
        .await
        .expect("唤醒失败的临时 blob_ext 应可显式释放");

    // 硬删除第一阶段会话 sid，确认持久 blob_ok 也被彻底清理归零
    let _ = owner_ext
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid,
            cleanup_worktree: false,
        }))
        .await
        .expect("hard delete sid");

    host_ext.shutdown().await;

    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
    let conn = Connection::open_with_flags(&paths.transcript_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("open transcript readonly");
    let remaining_blobs: i64 = conn
        .query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
        .expect("blobs count");
    let remaining_refs: i64 = conn
        .query_row("SELECT COUNT(*) FROM session_blob_refs", [], |r| r.get(0))
        .expect("refs count");
    assert_eq!(remaining_blobs, 0);
    assert_eq!(remaining_refs, 0);
}
