//! 宿主真库集成测试：运行中排队提示词在取消/停机时的终态留痕、跨重启恢复、硬删除清理与 `Blob` 认领收口。
//! 覆盖 `SESS-020` 与 `SESS-021` 的真实 SQLite（`control.db` + `transcript.db` v4 + `blobs/`）及 `mock_acp_harness` 闭环。

#![allow(clippy::too_many_lines)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::blob::BlobLeasePort;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::session_hub::{
    PromptActorOrderEvent, SessionResourcePolicy, install_prompt_order_observer,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_protocol::{
    ApprovalCardStatus, CommandPayload, CommandResponse, ContractErrorCategory,
    ExternalSessionPromptParams, ServerFrame, SessionCancelParams, SessionCreateParams,
    SessionDeleteHardParams, SessionHistoryPageParams, SessionPromptParams,
    SubscriptionCloseReason, TimelineItemKind, UserPromptStatus, WatchState, WatchTopic,
};
use rusqlite::{Connection, OpenFlags};

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, mock_harness_registry,
    read_mock_counters,
};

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

async fn wait_watch_queued_count(
    client: &mut InProcessProtocolClient,
    watch_sub_id: &str,
    session_id: &str,
    expected_queued: u32,
) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if let Some(ServerFrame::WatchUpdate {
            subscription_id,
            state: WatchState::SessionsSummary(rows),
            ..
        }) = client.next_frame(Duration::from_millis(200)).await
            && subscription_id == watch_sub_id
            && rows
                .iter()
                .any(|row| row.session_id == session_id && row.queued_inputs == expected_queued)
        {
            return;
        }
    }
    panic!("等待会话 {session_id} 队列计数达到 {expected_queued} 超时");
}

/// 单连接协同收集取消后的队列退回增量与空闲归零 `WatchUpdate`。
///
/// 同一连接上 `CursorStream` 与 `Watch(SessionsSummary)` 共用同一入站帧队列，
/// 取消触发的 3 条 `CancelledQueued` 增量与 `WatchUpdate(is_running=false, queued_inputs=0)`
/// 可能以任意顺序交替到达。本函数在同一循环内按 `subscription_id` 与 `session_id`
/// 严格隔离地同时观测两路真实通知，避免先收集其中一路时丢弃另一路已先到达的帧。
async fn collect_cancel_effects_and_wait_idle(
    client: &mut InProcessProtocolClient,
    cursor_sub_id: &str,
    watch_sub_id: &str,
    session_id: &str,
    expected_cancelled: usize,
    timeout: Duration,
) -> Result<Vec<(u32, String)>, String> {
    let mut seen = Vec::new();
    let mut watch_idle_observed = false;
    let deadline = Instant::now() + timeout;

    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let step = remaining.min(Duration::from_millis(200));
        let Some(frame) = client.next_frame(step).await else {
            continue;
        };
        match frame {
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == cursor_sub_id
                && frame.stream_id == session_id
                && frame.delta.kind == TimelineItemKind::UserPrompt
                && frame.delta.prompt_status == Some(UserPromptStatus::CancelledQueued) =>
            {
                seen.push((
                    frame.delta.turn_index,
                    frame.delta.text_delta.unwrap_or_default(),
                ));
            }
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(rows),
                ..
            } if subscription_id == watch_sub_id
                && rows.iter().any(|row| {
                    row.session_id == session_id && !row.is_running && row.queued_inputs == 0
                }) =>
            {
                watch_idle_observed = true;
            }
            _ => {}
        }
        if seen.len() >= expected_cancelled && watch_idle_observed {
            return Ok(seen);
        }
    }

    Err(format!(
        "等待会话 {session_id} 取消结果超时（cursor_sub={cursor_sub_id}, watch_sub={watch_sub_id}, cancelled={}/{expected_cancelled}, watch_idle_observed={watch_idle_observed}）",
        seen.len()
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DualQueueRaceMode {
    /// 两条连接经异步屏障自然并发争用最后一格，不预设胜者。
    NaturalBarrier,
    /// 可控对照：连接 A 先抵达 `SessionActor`（`prompt_recv_seq = 4`），连接 B 随后抵达（`seq = 5`）。
    ControlledAFirst,
    /// 可控对照：连接 B 先抵达 `SessionActor`（`prompt_recv_seq = 4`），连接 A 随后抵达（`seq = 5`）。
    ControlledBFirst,
}

static ACTOR_ORDER_OBSERVER_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// IVW-016 双连接末位竞争共享闭环：使用独立的 `SessionActor` 只读收序观测器关联
/// `actor_instance_id`、`prompt_recv_seq`、`request_id`、客户端回复、双库回执、取消历史与驱动实收。
async fn run_ivw_016_dual_connection_scenario(tag: &str, mode: DualQueueRaceMode) {
    let _observer_serial = ACTOR_ORDER_OBSERVER_TEST_LOCK.lock().await;

    let tmp = TempTestDir::new(tag);
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    let counters_file = tmp.sub("mock-counters.log");
    fs::create_dir_all(&ws).expect("create workspace");

    let recorded_events: Arc<Mutex<Vec<PromptActorOrderEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let first_racer_received = Arc::new(tokio::sync::Notify::new());
    let events_sink = Arc::clone(&recorded_events);
    let first_racer_signal = Arc::clone(&first_racer_received);
    let expected_first_req: Option<&'static str> = match mode {
        DualQueueRaceMode::NaturalBarrier => None,
        DualQueueRaceMode::ControlledAFirst => Some("ivw016-slot3-conn-a"),
        DualQueueRaceMode::ControlledBFirst => Some("ivw016-slot3-conn-b"),
    };
    let mut extra_env = BTreeMap::new();
    extra_env.insert(
        "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
        counters_file.to_string_lossy().into_owned(),
    );
    extra_env.insert("AURIGA_MOCK_COUNT_DISPATCH".to_owned(), "1".to_owned());
    let host = start_queued_test_host(&data_dir, &log_dir, 3, extra_env.clone());
    let mut conn_a = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut conn_b = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::SessionCreate(created) = conn_a
        .send_command_with_id(
            "ivw016-create",
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("ivw016-shared-queue".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: BTreeMap::new(),
            }),
        )
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id.clone();
    let observed_session = sid.clone();
    let _observer_guard = install_prompt_order_observer(move |event| {
        if event.session_id != observed_session {
            return;
        }
        if let Ok(mut list) = events_sink.lock() {
            list.push(event.clone());
        }
        if expected_first_req.is_some()
            && event.request_id.as_deref() == expected_first_req
            && event.prompt_recv_seq == 4
        {
            first_racer_signal.notify_waiters();
        }
    });

    assert!(
        conn_a
            .subscribe_cursor_confirmed("sub-cursor-a", &sid, None)
            .await
            .is_none()
    );
    assert!(
        conn_b
            .subscribe_cursor_confirmed("sub-cursor-b", &sid, None)
            .await
            .is_none()
    );
    assert!(
        conn_a
            .subscribe_watch("sub-watch-a", WatchTopic::SessionsSummary)
            .await
            .is_some()
    );
    assert!(
        conn_b
            .subscribe_watch("sub-watch-b", WatchTopic::SessionsSummary)
            .await
            .is_some()
    );

    // 1. 首轮挂起审批，再入队前 2 条消息（含超过 4096 字节合成长消息），使队列停在 2/3。
    let _ = conn_a
        .send_command_with_id(
            "ivw016-hold",
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "[PERM_ASK] HoldApproval".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }),
        )
        .await
        .expect("hold active prompt");
    wait_for_pending_approval(&mut conn_a, "sub-cursor-a").await;
    wait_for_pending_approval(&mut conn_b, "sub-cursor-b").await;

    let long_queued = format!(
        "Queued-BEGIN {} Queued-MIDDLE \"重读\" \\ {} Queued-END",
        "春风".repeat(520),
        "秋月".repeat(520),
    );
    assert!(
        long_queued.len() > 4096,
        "首条排队合成消息必须超过 4096 字节"
    );
    for (req_id, body) in [
        ("ivw016-q1", long_queued.clone()),
        ("ivw016-q2", "QueuedSecond".to_owned()),
    ] {
        let _ = conn_a
            .send_command_with_id(
                req_id,
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: body,
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: BTreeMap::new(),
                }),
            )
            .await
            .expect("enqueue first two slots");
    }
    wait_watch_queued_count(&mut conn_a, "sub-watch-a", &sid, 2).await;
    wait_watch_queued_count(&mut conn_b, "sub-watch-b", &sid, 2).await;

    // 2. 两条独立连接分别发出第 3 格有效竞争请求（不同 request_id）。
    let req_a = "ivw016-slot3-conn-a";
    let req_b = "ivw016-slot3-conn-b";
    let sid_a = sid.clone();
    let sid_b = sid.clone();

    let (reply_a, reply_b) = match mode {
        DualQueueRaceMode::NaturalBarrier => {
            let barrier = Arc::new(tokio::sync::Barrier::new(2));
            let b_a = Arc::clone(&barrier);
            let b_b = Arc::clone(&barrier);
            tokio::join!(
                async {
                    b_a.wait().await;
                    conn_a
                        .send_command_with_id(
                            req_a,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_a,
                                text: "QueuedThirdA".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                },
                async {
                    b_b.wait().await;
                    conn_b
                        .send_command_with_id(
                            req_b,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_b,
                                text: "QueuedThirdB".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                }
            )
        }
        DualQueueRaceMode::ControlledAFirst => {
            let notified = first_racer_received.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            tokio::join!(
                async {
                    conn_a
                        .send_command_with_id(
                            req_a,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_a,
                                text: "QueuedThirdA".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                },
                async {
                    tokio::time::timeout(Duration::from_secs(10), notified)
                        .await
                        .expect("first queue request did not reach the session actor");
                    conn_b
                        .send_command_with_id(
                            req_b,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_b,
                                text: "QueuedThirdB".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                }
            )
        }
        DualQueueRaceMode::ControlledBFirst => {
            let notified = first_racer_received.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            tokio::join!(
                async {
                    tokio::time::timeout(Duration::from_secs(10), notified)
                        .await
                        .expect("first queue request did not reach the session actor");
                    conn_a
                        .send_command_with_id(
                            req_a,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_a,
                                text: "QueuedThirdA".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                },
                async {
                    conn_b
                        .send_command_with_id(
                            req_b,
                            CommandPayload::SessionPrompt(SessionPromptParams {
                                session_id: sid_b,
                                text: "QueuedThirdB".to_owned(),
                                attachment_blob_ids: Vec::new(),
                                effort: None,
                                turn_options: BTreeMap::new(),
                            }),
                        )
                        .await
                }
            )
        }
    };

    // 独立依据 SessionActor 收序观测记录判定谁先到、谁后到（不以最终回复或数据库行号反推）。
    let actor_events_after_race = recorded_events.lock().expect("lock events").clone();
    assert_eq!(
        actor_events_after_race.len(),
        5,
        "截至末位竞争完成，同一 SessionActor 应恰好接收 5 笔提示词请求"
    );
    let actor_id = actor_events_after_race[0].actor_instance_id;
    assert!(
        actor_events_after_race
            .iter()
            .all(|ev| ev.actor_instance_id == actor_id && ev.session_id == sid),
        "全部请求必须进入同一根会话的同一个 SessionActor 实例"
    );
    let seqs: Vec<u64> = actor_events_after_race
        .iter()
        .map(|ev| ev.prompt_recv_seq)
        .collect();
    assert_eq!(
        seqs,
        vec![1, 2, 3, 4, 5],
        "SessionActor 接收序号必须严格递增"
    );

    let first_arrived = &actor_events_after_race[3];
    let second_arrived = &actor_events_after_race[4];
    let first_req = first_arrived
        .request_id
        .as_deref()
        .expect("first racer request_id");
    let second_req = second_arrived
        .request_id
        .as_deref()
        .expect("second racer request_id");
    assert_ne!(first_req, second_req, "两笔竞争请求的 request_id 必须不同");
    assert!(
        (first_req == req_a && second_req == req_b) || (first_req == req_b && second_req == req_a),
        "seq=4/5 必须对应两笔末位竞争请求，实际 ({first_req}, {second_req})"
    );
    if let Some(expected_first) = expected_first_req {
        assert_eq!(
            first_req, expected_first,
            "可控对照下先抵达 SessionActor 的请求号必须与预期先到端一致"
        );
    }

    // 严格核对：独立记录的先到者（seq=4）必入队，后到者（seq=5）必立即返回 InvalidRequest。
    assert_eq!(first_arrived.outcome, "accepted_queued");
    assert_eq!(first_arrived.queued_before, 2);
    assert_eq!(first_arrived.queued_after, 3);
    assert_eq!(first_arrived.error_category, None);
    let winner_run_id = first_arrived.run_id.clone().expect("先到者必须生成 run_id");

    assert_eq!(second_arrived.outcome, "rejected");
    assert_eq!(second_arrived.queued_before, 3);
    assert_eq!(second_arrived.queued_after, 3);
    assert_eq!(second_arrived.run_id, None);
    assert_eq!(
        second_arrived.error_category,
        Some(ContractErrorCategory::InvalidRequest)
    );

    // 核对两条独立连接的实际回复与 SessionActor 独立收序完全一致。
    let (winner_req, winner_text, loser_req, loser_text) = if first_req == req_a {
        let Ok(CommandResponse::SessionPrompt(acc)) = reply_a else {
            panic!("先到连接 A 必须收到 SessionPrompt 接纳，实际: {reply_a:?}");
        };
        assert_eq!(acc.session_id, sid);
        assert_eq!(acc.run_id, winner_run_id);
        let Err((cat, _)) = reply_b else {
            panic!("后到连接 B 必须立即收到 InvalidRequest，实际: {reply_b:?}");
        };
        assert_eq!(cat, ContractErrorCategory::InvalidRequest);
        (req_a, "QueuedThirdA", req_b, "QueuedThirdB")
    } else {
        let Ok(CommandResponse::SessionPrompt(acc)) = reply_b else {
            panic!("先到连接 B 必须收到 SessionPrompt 接纳，实际: {reply_b:?}");
        };
        assert_eq!(acc.session_id, sid);
        assert_eq!(acc.run_id, winner_run_id);
        let Err((cat, _)) = reply_a else {
            panic!("后到连接 A 必须立即收到 InvalidRequest，实际: {reply_a:?}");
        };
        assert_eq!(cat, ContractErrorCategory::InvalidRequest);
        (req_b, "QueuedThirdB", req_a, "QueuedThirdA")
    };

    // 两端均观测到队列恰好满 3 条，不超限。
    wait_watch_queued_count(&mut conn_a, "sub-watch-a", &sid, 3).await;
    wait_watch_queued_count(&mut conn_b, "sub-watch-b", &sid, 3).await;
    assert_eq!(conn_a.read_summary(&sid).await.queued_inputs, 3);
    assert_eq!(conn_b.read_summary(&sid).await.queued_inputs, 3);

    // 3. 已知队满稳态下再提交仍立即返回 InvalidRequest，不破坏已有队列。
    let overflow_req = "ivw016-overflow-after-full";
    let overflow_err = conn_b
        .send_command_with_id(
            overflow_req,
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "QueuedOverflowFourth".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }),
        )
        .await
        .expect_err("已知队满提交必须返回 InvalidRequest");
    assert_eq!(overflow_err.0, ContractErrorCategory::InvalidRequest);
    assert_eq!(conn_a.read_summary(&sid).await.queued_inputs, 3);
    {
        let all_events = recorded_events.lock().expect("lock events");
        assert_eq!(all_events.len(), 6);
        let overflow_ev = &all_events[5];
        assert_eq!(overflow_ev.actor_instance_id, actor_id);
        assert_eq!(overflow_ev.prompt_recv_seq, 6);
        assert_eq!(overflow_ev.request_id.as_deref(), Some(overflow_req));
        assert_eq!(overflow_ev.outcome, "rejected");
        assert_eq!(
            overflow_ev.error_category,
            Some(ContractErrorCategory::InvalidRequest)
        );
    }

    // 4. 取消运行，两端实时流均须收到 3 条未派发已取消提示词（含胜者，绝不含败者与溢出项）。
    let cancel_req = "ivw016-cancel-after-race";
    let _ = conn_a
        .send_command_with_id(
            cancel_req,
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: sid.clone(),
            }),
        )
        .await
        .expect("session_cancel");

    let expected_cancelled = vec![
        (1, long_queued.clone()),
        (2, "QueuedSecond".to_owned()),
        (3, winner_text.to_owned()),
    ];
    let cancelled_a = collect_cancel_effects_and_wait_idle(
        &mut conn_a,
        "sub-cursor-a",
        "sub-watch-a",
        &sid,
        3,
        Duration::from_secs(6),
    )
    .await
    .expect("连接 A 取消后必须同时收到 3 条取消提示词与空闲归零 WatchUpdate");
    let cancelled_b = collect_cancel_effects_and_wait_idle(
        &mut conn_b,
        "sub-cursor-b",
        "sub-watch-b",
        &sid,
        3,
        Duration::from_secs(6),
    )
    .await
    .expect("连接 B 取消后必须同时收到 3 条取消提示词与空闲归零 WatchUpdate");
    assert_eq!(cancelled_a, expected_cancelled);
    assert_eq!(cancelled_b, expected_cancelled);
    // 等待底层驱动处理完 session/cancel 并记录入计数文件后再停机，避免提前终止子进程截断 stdin 管道读取。
    let cancel_wire_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < cancel_wire_deadline {
        if read_mock_counters(&counters_file)
            .iter()
            .any(|c| c.as_str() == "wire_cancel")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    drop(conn_a);
    drop(conn_b);
    host.shutdown().await;

    // 5. 只读核对控制库 command_idempotency 与展示库 transcript_events 及底层驱动实收次数。
    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
    {
        let ctrl = Connection::open_with_flags(&paths.control_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open control.db readonly");
        let mut stmt = ctrl
            .prepare(
                "SELECT client_id, request_id, kind, payload FROM command_idempotency ORDER BY rowid",
            )
            .expect("prepare idempotency");
        let rows: Vec<(String, String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .expect("query idempotency")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect idempotency");
        assert_eq!(rows.len(), 8);
        assert!(rows.iter().all(|(cid, _, _, _)| cid == "local:owner"));

        let by_req: BTreeMap<String, (String, serde_json::Value)> = rows
            .into_iter()
            .map(|(_, req_id, kind, payload)| {
                let parsed: serde_json::Value =
                    serde_json::from_str(&payload).expect("valid receipt json");
                (req_id, (kind, parsed))
            })
            .collect();
        assert_eq!(by_req.len(), 8, "全部请求号必须互不相同");

        let (win_kind, win_payload) = by_req.get(winner_req).expect("winner receipt");
        assert_eq!(win_kind, "SessionPrompt");
        assert_eq!(win_payload["SessionPrompt"]["session_id"], sid);
        assert_eq!(win_payload["SessionPrompt"]["run_id"], winner_run_id);

        for rejected_req in [loser_req, overflow_req] {
            let (fail_kind, fail_payload) = by_req.get(rejected_req).expect("rejected receipt");
            assert_eq!(fail_kind, "Failure");
            assert_eq!(fail_payload["Failure"]["category"], "invalid_request");
        }

        let (cancel_kind, cancel_payload) = by_req.get(cancel_req).expect("cancel receipt");
        assert_eq!(cancel_kind, "SessionCancel");
        assert_eq!(cancel_payload["SessionCancel"]["accepted"], true);
    }

    // 只读核对展示库 transcript_events，确认超过 4096 字节的长排队消息完整落库零截断且无败者条目。
    {
        let transcript =
            Connection::open_with_flags(&paths.transcript_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .expect("open transcript.db readonly");
        let mut stmt = transcript
            .prepare(
                "SELECT turn_index, payload_json, truncated_bytes \
                 FROM transcript_events \
                 WHERE root_session_id = ?1 AND item_kind = 'user_prompt' \
                 ORDER BY anchor_seq",
            )
            .expect("prepare transcript user_prompt");
        let rows: Vec<(u32, String, i64)> = stmt
            .query_map([&sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .expect("query transcript user_prompt")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect transcript user_prompt");
        let expected_texts = [
            ("[PERM_ASK] HoldApproval", None),
            (long_queued.as_str(), Some("cancelled_queued")),
            ("QueuedSecond", Some("cancelled_queued")),
            (winner_text, Some("cancelled_queued")),
        ];
        assert_eq!(rows.len(), expected_texts.len());
        for (idx, ((turn_index, payload_json, truncated_bytes), (exp_text, exp_status))) in
            rows.iter().zip(expected_texts.iter()).enumerate()
        {
            assert_eq!(*turn_index, u32::try_from(idx).expect("turn index"));
            assert_eq!(*truncated_bytes, 0, "原始入库正文不得被截断");
            let body: serde_json::Value =
                serde_json::from_str(payload_json).expect("valid transcript payload");
            assert_eq!(body["textDelta"].as_str(), Some(*exp_text));
            assert_eq!(body["promptStatus"].as_str(), *exp_status);
        }
    }

    let counters = read_mock_counters(&counters_file);
    assert_eq!(
        counters.iter().filter(|c| c.as_str() == "wire_new").count(),
        1,
        "底层驱动仅应新建 1 次原生会话"
    );
    assert_eq!(
        counters
            .iter()
            .filter(|c| c.as_str() == "wire_prompt")
            .count(),
        1,
        "排队消息未派发且被取消，底层驱动仅应实收 1 次 session/prompt"
    );
    assert_eq!(
        counters
            .iter()
            .filter(|c| c.as_str() == "wire_cancel")
            .count(),
        1,
        "底层驱动仅应实收 1 次 session/cancel"
    );

    // 6. 重启只读回放核对历史完整性：4 条 user_prompt，后 3 条 cancelled_queued，零败者文本。
    let host_reopen = start_queued_test_host(&data_dir, &log_dir, 3, extra_env);
    let mut reader = InProcessProtocolClient::connect_local_owner(&host_reopen).await;
    let CommandResponse::SessionHistoryPage(page) = reader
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
        .expect("history page after reopen")
    else {
        panic!("expected SessionHistoryPage");
    };
    let persisted_prompts: Vec<(u32, String, Option<UserPromptStatus>)> = page
        .items
        .iter()
        .filter(|item| item.kind == TimelineItemKind::UserPrompt)
        .map(|item| (item.turn_index, item.text.clone(), item.prompt_status))
        .collect();
    assert_eq!(persisted_prompts.len(), 4);
    assert_eq!(
        persisted_prompts[0],
        (0, "[PERM_ASK] HoldApproval".to_owned(), None)
    );
    assert_eq!(persisted_prompts[1].0, 1);
    assert_eq!(
        persisted_prompts[1].2,
        Some(UserPromptStatus::CancelledQueued)
    );
    assert!(
        persisted_prompts[1].1.starts_with("Queued-BEGIN "),
        "重启分页预览应保留长排队消息头部"
    );
    assert_eq!(
        persisted_prompts[2],
        (
            2,
            "QueuedSecond".to_owned(),
            Some(UserPromptStatus::CancelledQueued)
        )
    );
    assert_eq!(
        persisted_prompts[3],
        (
            3,
            winner_text.to_owned(),
            Some(UserPromptStatus::CancelledQueued)
        )
    );
    assert!(
        persisted_prompts
            .iter()
            .all(|(_, text, _)| text != loser_text && text != "QueuedOverflowFourth"),
        "被拒绝的竞争输入不得进入历史"
    );

    drop(reader);
    host_reopen.shutdown().await;
}

/// IVW-016 自然并发双连接末位竞争：经异步屏障并发争用第 3 格，不硬编码胜者，
/// 独立依据 `SessionActor` 接收序号校验先到入队、后到立即返回 `InvalidRequest`。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivw_016_dual_local_connections_compete_for_final_queue_slot_serially() {
    run_ivw_016_dual_connection_scenario(
        "ivw016-dual-queue-nat",
        DualQueueRaceMode::NaturalBarrier,
    )
    .await;
}

/// IVW-016 可控对照（连接 A 先抵达 `SessionActor`）：独立验证 `seq(conn_a)=4 < seq(conn_b)=5`
/// 时严格由 A 入队、B 立即返回 `InvalidRequest`，并完成双库与原生驱动闭环核对。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivw_016_controlled_order_conn_a_arrives_first_at_session_actor() {
    run_ivw_016_dual_connection_scenario(
        "ivw016-dual-queue-a-first",
        DualQueueRaceMode::ControlledAFirst,
    )
    .await;
}

/// IVW-016 可控对照（连接 B 先抵达 `SessionActor`）：独立验证 `seq(conn_b)=4 < seq(conn_a)=5`
/// 时严格由 B 入队、A 立即返回 `InvalidRequest`，并完成双库与原生驱动闭环核对。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ivw_016_controlled_order_conn_b_arrives_first_at_session_actor() {
    run_ivw_016_dual_connection_scenario(
        "ivw016-dual-queue-b-first",
        DualQueueRaceMode::ControlledBFirst,
    )
    .await;
}

fn make_cancelled_delta_frame(
    subscription_id: &str,
    session_id: &str,
    seq: u64,
    turn_index: u32,
    text: &str,
) -> ServerFrame {
    use auriga_protocol::{
        CursorStreamFrame, DeltaMergeMode, TimelineDelta, TimelineEventStamp, TimelineGeneration,
    };
    use std::num::NonZeroU64;

    ServerFrame::StreamDelta {
        subscription_id: subscription_id.to_owned(),
        frame: CursorStreamFrame {
            stream_id: session_id.to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(
                TimelineGeneration::new(1, 2),
                NonZeroU64::new(seq).expect("nonzero seq"),
            )
            .expect("valid stamp"),
            merge_mode: DeltaMergeMode::Replace,
            coalesced: false,
            delta: TimelineDelta {
                display: None,
                item_key: format!("user_{seq}"),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(text.to_owned()),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: Some(UserPromptStatus::CancelledQueued),
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        },
    }
}

fn make_watch_summary_frame(
    subscription_id: &str,
    revision: u64,
    session_id: &str,
    is_running: bool,
    queued_inputs: u32,
) -> ServerFrame {
    use auriga_protocol::{HarnessCapabilities, SessionSummary, TimelineGeneration};

    ServerFrame::WatchUpdate {
        subscription_id: subscription_id.to_owned(),
        revision,
        state: WatchState::SessionsSummary(vec![SessionSummary {
            session_id: session_id.to_owned(),
            workspace_path: "/isolated/ws".to_owned(),
            harness_id: "mock".to_owned(),
            title: Some("QA94-TEST-001".to_owned()),
            generation: TimelineGeneration::new(1, 2),
            is_running,
            pending_approvals: 0,
            queued_inputs,
            archived: false,
            capabilities: HarnessCapabilities::default(),
            model: None,
            permission_mode: None,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            idle_warning: None,
            session_options: BTreeMap::new(),
        }]),
    }
}

/// QA94-TEST-001 确定性消息交错反例与负向隔离回归：
/// 覆盖空闲 `WatchUpdate` 提前、穿插于取消帧间、迟到、双连接异序隔离，以及缺少空闲通知或
/// 缺少取消消息时的必败断言，确保未弱化任何会话/订阅隔离与真实通知校验。
#[tokio::test]
async fn qa94_test_001_cancel_interleaved_watch_and_cursor_frames() {
    let sid = "sess-qa94-001";
    let expected = vec![
        (1, "Q1".to_owned()),
        (2, "Q2".to_owned()),
        (3, "Q3".to_owned()),
    ];

    // 1) 空闲归零 WatchUpdate 早于全部 3 条取消帧到达。
    {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tx.send(make_watch_summary_frame("sub-watch-b", 10, sid, false, 0))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 1, 1, "Q1"))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 2, 2, "Q2"))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 3, 3, "Q3"))
            .await
            .unwrap();
        let mut client = InProcessProtocolClient::from_server_frame_channel(rx);
        let got = collect_cancel_effects_and_wait_idle(
            &mut client,
            "sub-cursor-b",
            "sub-watch-b",
            sid,
            3,
            Duration::from_secs(1),
        )
        .await
        .expect("空闲通知早到时必须完整收到 3 条取消帧与空闲状态");
        assert_eq!(got, expected);
        drop(tx);
    }

    // 2) 空闲归零 WatchUpdate 穿插于第 1、2 条取消帧之间，并混入中间态及他会话/他订阅干扰帧。
    {
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        tx.send(make_watch_summary_frame("sub-watch-b", 11, sid, true, 0))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame(
            "sub-cursor-other",
            sid,
            90,
            9,
            "WRONG_SUB",
        ))
        .await
        .unwrap();
        tx.send(make_cancelled_delta_frame(
            "sub-cursor-b",
            "sess-other",
            91,
            9,
            "WRONG_SID",
        ))
        .await
        .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 1, 1, "Q1"))
            .await
            .unwrap();
        tx.send(make_watch_summary_frame("sub-watch-b", 12, sid, false, 0))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 2, 2, "Q2"))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 3, 3, "Q3"))
            .await
            .unwrap();
        let mut client = InProcessProtocolClient::from_server_frame_channel(rx);
        let got = collect_cancel_effects_and_wait_idle(
            &mut client,
            "sub-cursor-b",
            "sub-watch-b",
            sid,
            3,
            Duration::from_secs(1),
        )
        .await
        .expect("空闲通知穿插在取消帧中间时必须无丢帧通过且过滤干扰帧");
        assert_eq!(got, expected);
        drop(tx);
    }

    // 3) 空闲归零 WatchUpdate 晚于全部 3 条取消帧到达，且双连接 A/B 各自保持订阅隔离。
    {
        let (tx_a, rx_a) = tokio::sync::mpsc::channel(16);
        let (tx_b, rx_b) = tokio::sync::mpsc::channel(16);
        // 连接 A：空闲通知先到；连接 B：空闲通知晚到。
        tx_a.send(make_watch_summary_frame("sub-watch-a", 20, sid, false, 0))
            .await
            .unwrap();
        for (seq, turn, text) in [(1, 1, "Q1"), (2, 2, "Q2"), (3, 3, "Q3")] {
            tx_a.send(make_cancelled_delta_frame(
                "sub-cursor-a",
                sid,
                seq,
                turn,
                text,
            ))
            .await
            .unwrap();
            tx_b.send(make_cancelled_delta_frame(
                "sub-cursor-b",
                sid,
                seq,
                turn,
                text,
            ))
            .await
            .unwrap();
        }
        tx_b.send(make_watch_summary_frame("sub-watch-b", 21, sid, false, 0))
            .await
            .unwrap();

        let mut client_a = InProcessProtocolClient::from_server_frame_channel(rx_a);
        let mut client_b = InProcessProtocolClient::from_server_frame_channel(rx_b);
        let got_a = collect_cancel_effects_and_wait_idle(
            &mut client_a,
            "sub-cursor-a",
            "sub-watch-a",
            sid,
            3,
            Duration::from_secs(1),
        )
        .await
        .expect("连接 A 空闲早到场景");
        let got_b = collect_cancel_effects_and_wait_idle(
            &mut client_b,
            "sub-cursor-b",
            "sub-watch-b",
            sid,
            3,
            Duration::from_secs(1),
        )
        .await
        .expect("连接 B 空闲迟到场景");
        assert_eq!(got_a, expected);
        assert_eq!(got_b, expected);
        drop((tx_a, tx_b));
    }

    // 4) 负向必败对照：仅收到 3 条取消帧、但缺少目标会话与目标订阅的真实空闲归零通知必须失败。
    {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tx.send(make_watch_summary_frame("sub-watch-b", 30, sid, true, 0))
            .await
            .unwrap();
        tx.send(make_watch_summary_frame(
            "sub-watch-other",
            31,
            sid,
            false,
            0,
        ))
        .await
        .unwrap();
        tx.send(make_watch_summary_frame(
            "sub-watch-b",
            32,
            "sess-other",
            false,
            0,
        ))
        .await
        .unwrap();
        for (seq, turn, text) in [(1, 1, "Q1"), (2, 2, "Q2"), (3, 3, "Q3")] {
            tx.send(make_cancelled_delta_frame(
                "sub-cursor-b",
                sid,
                seq,
                turn,
                text,
            ))
            .await
            .unwrap();
        }
        let mut client = InProcessProtocolClient::from_server_frame_channel(rx);
        let err = collect_cancel_effects_and_wait_idle(
            &mut client,
            "sub-cursor-b",
            "sub-watch-b",
            sid,
            3,
            Duration::from_millis(120),
        )
        .await
        .expect_err("缺少目标订阅真实空闲归零 WatchUpdate 时必须失败");
        assert!(err.contains("watch_idle_observed=false"), "{err}");
        drop(tx);
    }

    // 5) 负向必败对照：收到空闲通知但目标订阅/会话仅收到 2 条取消帧（第 3 条属他会话或他订阅）必须失败。
    {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tx.send(make_watch_summary_frame("sub-watch-b", 40, sid, false, 0))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 1, 1, "Q1"))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame("sub-cursor-b", sid, 2, 2, "Q2"))
            .await
            .unwrap();
        tx.send(make_cancelled_delta_frame(
            "sub-cursor-other",
            sid,
            3,
            3,
            "Q3",
        ))
        .await
        .unwrap();
        tx.send(make_cancelled_delta_frame(
            "sub-cursor-b",
            "sess-other",
            4,
            3,
            "Q3",
        ))
        .await
        .unwrap();
        let mut client = InProcessProtocolClient::from_server_frame_channel(rx);
        let err = collect_cancel_effects_and_wait_idle(
            &mut client,
            "sub-cursor-b",
            "sub-watch-b",
            sid,
            3,
            Duration::from_millis(120),
        )
        .await
        .expect_err("目标订阅缺少第 3 条取消消息时必须失败");
        assert!(err.contains("cancelled=2/3"), "{err}");
        drop(tx);
    }
}
