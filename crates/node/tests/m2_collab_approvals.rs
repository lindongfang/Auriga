//! `auriga-node` M2-1 多端协同、跨重启持久幂等、严格权限审批与临时 `Blob` 租约端到端集成测试
//! （覆盖 `DAEM-008`、`DAEM-009` 及宿主级 `APPR-001`~`APPR-003`）。

#![allow(clippy::too_many_lines)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter, init_host_logging};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_protocol::{
    AccessScope, ApprovalCardStatus, ApprovalDecidedResult, ClientKind, CommandPayload,
    CommandResponse, ContractErrorCategory, EmptyCommandParams, PermissionDecisionInput,
    ServerFrame, SessionCancelParams, SessionCreateParams, SessionPromptAcceptedResult,
    SessionPromptParams, WatchState, WatchTopic,
};
use rusqlite::{Connection, OpenFlags};

use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, mock_harness_registry, read_mock_counters,
};

static LOG_WRITER_ONCE: OnceLock<RotatingLogWriter> = OnceLock::new();

fn start_m2_test_host(
    data_dir: &Path,
    log_dir: &Path,
    counters_file: &Path,
    purge_interval: Duration,
) -> HeadlessHost {
    let mut env_overrides = BTreeMap::new();
    env_overrides.insert(
        "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
        counters_file.to_string_lossy().into_owned(),
    );
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(env_overrides);
    cfg.harness_request_timeout = Duration::from_secs(10);
    cfg.bind_local_ipc = false;
    cfg.ephemeral_blob_purge_interval = purge_interval;
    HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost")
}

fn current_unix_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

async fn wait_for_pending_approval(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
) -> (String, auriga_protocol::ApprovalCardPayload) {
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
            return (card.approval_id.clone(), card);
        }
    }
    panic!("等待待决 ApprovalCard 超时");
}

async fn wait_for_approval_terminal(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    approval_id: &str,
) -> auriga_protocol::ApprovalCardPayload {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = client.next_frame(Duration::from_millis(200)).await
            && subscription_id == sub_id
            && frame.delta.is_complete
            && let Some(card) = frame.delta.approval_card
            && card.approval_id == approval_id
        {
            return card;
        }
    }
    panic!("等待审批 {approval_id} 终态卡片超时");
}

async fn wait_for_turn_end_and_text(client: &mut InProcessProtocolClient, sub_id: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut text = String::new();
    while Instant::now() < deadline {
        if let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = client.next_frame(Duration::from_millis(200)).await
            && subscription_id == sub_id
        {
            if let Some(delta) = frame.delta.text_delta.as_deref() {
                text.push_str(delta);
            }
            if frame.delta.item_key.ends_with(":turn_end") {
                return text;
            }
        }
    }
    panic!("等待回合结束超时，已收集文本: {text}");
}

fn count_tag(lines: &[String], tag: &str) -> usize {
    lines.iter().filter(|l| l.as_str() == tag).count()
}

fn count_prefix(lines: &[String], prefix: &str) -> usize {
    lines.iter().filter(|l| l.starts_with(prefix)).count()
}

fn blob_disk_path_exists(blobs_dir: &Path, blob_id: &str) -> bool {
    blobs_dir.join(&blob_id[..2]).join(blob_id).exists()
}

fn transcript_blob_row(
    db_path: &Path,
    blob_id: &str,
) -> Option<(i64, Option<i64>, Option<String>)> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.query_row(
        "SELECT is_ephemeral, expires_at_ms, root_session_id FROM blobs WHERE blob_id = ?1",
        [blob_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .ok()
}

#[tokio::test]
async fn daem_008_multi_client_queue_strict_approval_audit_and_restart_idempotency() {
    let tmp = TempTestDir::new("daem008");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    let counters_file = tmp.sub("mock_counters.txt");
    fs::create_dir_all(&ws).expect("create workspace");
    fs::create_dir_all(&log_dir).expect("create log_dir");

    let _log_guard = LOG_WRITER_ONCE.get_or_init(|| {
        init_host_logging(
            RotatingLogConfig {
                dir: log_dir.clone(),
                file_name: "auriga-daem008.log".to_owned(),
                max_file_bytes: 1024 * 1024,
                retention_days: 7,
                max_rotated_files: 3,
            },
            false,
            Some("info"),
        )
    });

    let prompt_secret = "AURIGA_E2E_SECRET_778899";
    let tool_arg_secret = "AURIGA_E2E_TOOL_ARG_SECRET_9911";

    // ==================== 第一阶段：多端协同、并发排队、严格抢批与取消关闭 ====================
    let req_status_id = "daem008-ephemeral-status";
    let req_create_id = "daem008-create-1";
    let req_prompt_local = "daem008-prompt-local-1";
    let req_prompt_remote = "daem008-prompt-remote-1";

    let host_1 = start_m2_test_host(&data_dir, &log_dir, &counters_file, Duration::from_secs(60));
    let mut local_owner = InProcessProtocolClient::connect_local_owner(&host_1).await;
    let remote_grant = admit_remote_client_grant(&host_1, "dev-e2e-1");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host_1,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 1. Ephemeral 指令（HostStatus）不得写入 control.db command_idempotency 持久表。
    let status_res = local_owner
        .send_command_with_id(
            req_status_id,
            CommandPayload::HostStatus(EmptyCommandParams {}),
        )
        .await
        .expect("HostStatus should succeed");
    assert!(matches!(status_res, CommandResponse::HostStatus(_)));

    // 2. 创建会话并建立双端订阅与 Watch 订阅。
    let create_params = SessionCreateParams {
        workspace_path: ws.to_string_lossy().into_owned(),
        harness_id: "mock".to_owned(),
        title: Some("daem008-collab".to_owned()),
        model: None,
        permission_mode: None,
        use_worktree: None,
        base_branch: None,
        new_branch: None,
        session_options: std::collections::BTreeMap::new(),
    };
    let created = match local_owner
        .send_command_with_id(
            req_create_id,
            CommandPayload::SessionCreate(create_params.clone()),
        )
        .await
        .expect("SessionCreate should succeed")
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("预期 SessionCreate 响应，实际: {other:?}"),
    };
    let sid = created.session_id.clone();

    assert!(
        local_owner
            .subscribe_cursor("sub-local", &sid, None)
            .await
            .is_none()
    );
    assert!(
        remote_client
            .subscribe_cursor("sub-remote", &sid, None)
            .await
            .is_none()
    );

    let mut watch_observer = InProcessProtocolClient::connect_local_owner(&host_1).await;
    let initial_watch = watch_observer
        .subscribe_watch("watch-summary", WatchTopic::SessionsSummary)
        .await
        .expect("initial WatchUpdate");
    assert!(matches!(
        initial_watch,
        ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(_),
            ..
        }
    ));

    // 3. LocalOwner 提交首轮交互式审批提示词（携带敏感文本样本）。
    let prompt_1_params = SessionPromptParams {
        session_id: sid.clone(),
        text: format!("[PERM_ASK] please inspect {prompt_secret}"),
        attachment_blob_ids: Vec::new(),
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    };
    let prompt_1_ack: SessionPromptAcceptedResult = match local_owner
        .send_command_with_id(
            req_prompt_local,
            CommandPayload::SessionPrompt(prompt_1_params.clone()),
        )
        .await
        .expect("prompt 1 accepted")
    {
        CommandResponse::SessionPrompt(res) => res,
        other => panic!("预期 SessionPrompt 响应，实际: {other:?}"),
    };

    let (approval_id, card) = wait_for_pending_approval(&mut local_owner, "sub-local").await;
    assert_eq!(card.options.len(), 3);
    assert_eq!(card.options[0].option_id, "allow_once");
    assert_eq!(card.options[0].option_id_raw_json, "\"allow_once\"");
    assert_eq!(card.options[1].option_id, "42");
    assert_eq!(card.options[1].option_id_raw_json, "42");
    assert_eq!(card.options[2].option_id, "reject");

    // 4. 在首轮审批阻塞运行期间，由 RemoteClient 无显式锁抢占直接入队第 2 条提示词。
    let prompt_2_params = SessionPromptParams {
        session_id: sid.clone(),
        text: format!("queued second turn {prompt_secret}"),
        attachment_blob_ids: Vec::new(),
        effort: None,
        turn_options: std::collections::BTreeMap::new(),
    };
    let prompt_2_ack: SessionPromptAcceptedResult = match remote_client
        .send_command_with_id(
            req_prompt_remote,
            CommandPayload::SessionPrompt(prompt_2_params.clone()),
        )
        .await
        .expect("queued prompt 2 accepted")
    {
        CommandResponse::SessionPrompt(res) => res,
        other => panic!("预期 SessionPrompt 响应，实际: {other:?}"),
    };

    // 观察连接应能观测到 queued_inputs >= 1 与 pending_approvals == 1 的动态 WatchUpdate。
    let mut saw_queued_watch = false;
    let watch_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < watch_deadline {
        if let Some(ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(summaries),
            ..
        }) = watch_observer.next_frame(Duration::from_millis(150)).await
            && summaries.iter().any(|s| {
                s.session_id == sid
                    && s.is_running
                    && s.pending_approvals == 1
                    && s.queued_inputs >= 1
            })
        {
            saw_queued_watch = true;
            break;
        }
    }
    assert!(
        saw_queued_watch,
        "WatchUpdate 必须动态反映 queued_inputs 与 pending_approvals"
    );

    // 5. 先提交伪造 optionId：必须被拒斥且不得消费待决审批。
    let forged_res = local_owner
        .approval_decide(
            &sid,
            &approval_id,
            PermissionDecisionInput::Selected {
                option_id: "forged_admin_override".to_owned(),
            },
        )
        .await;
    assert!(matches!(
        forged_res,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));

    // 5b. NDC-007：L6 真实受管 ACP 待决审批卡时，无会话审批权限的 LocalAdmin 提交合法/非法决定
    // 均必须返回 Unauthorized，且待决审批卡维持 Pending（供后续双端合法抢批唯一生效）与原生零回复。
    let raw_uid = auriga_platform::ipc::current_os_user_id().expect("os user id");
    let uid = auriga_node::test_support::OsUserId::new(raw_uid).expect("valid os user id");
    let admin_grant = host_1
        .trust_gate()
        .admit_local(
            &auriga_protocol::HelloFrame::current(ClientKind::LocalAdminCli),
            &auriga_node::test_support::LocalPeerEvidence::OsPeerCredential(uid),
        )
        .expect("admit local admin for NDC-007");
    let mut local_admin = InProcessProtocolClient::connect_pre_authorized(
        &host_1,
        admin_grant,
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await;
    for opt in ["allow_once", "forged_admin_override"] {
        let admin_err = local_admin
            .approval_decide(
                &sid,
                &approval_id,
                PermissionDecisionInput::Selected {
                    option_id: opt.to_owned(),
                },
            )
            .await;
        assert!(
            matches!(admin_err, Err((ContractErrorCategory::Unauthorized, _))),
            "LocalAdmin 无审批写权必须返回 Unauthorized：{admin_err:?}"
        );
    }
    drop(local_admin);
    let summary_after_admin = local_owner.read_summary(&sid).await;
    assert_eq!(
        summary_after_admin.pending_approvals, 1,
        "LocalAdmin 被拒后待决审批卡必须维持 Pending 且未被消费"
    );

    // 6. 双端并发抢批（LocalOwner 选 allow_once，RemoteClient 选数字 42）：严格先到唯一生效。
    let (res_local, res_remote) = tokio::join!(
        local_owner.approval_decide(
            &sid,
            &approval_id,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        ),
        remote_client.approval_decide(
            &sid,
            &approval_id,
            PermissionDecisionInput::Selected {
                option_id: "42".to_owned(),
            },
        )
    );
    let (expected_actor, expected_channel, expected_opt_id, expected_mock_marker) =
        match (res_local, res_remote) {
            (
                Ok(ApprovalDecidedResult { applied: true, .. }),
                Err((ContractErrorCategory::InvalidRequest, _)),
            ) => (
                "local:owner",
                "in_process",
                "allow_once",
                "perm-selected:str:allow_once",
            ),
            (
                Err((ContractErrorCategory::InvalidRequest, _)),
                Ok(ApprovalDecidedResult { applied: true, .. }),
            ) => (
                "device:dev-e2e-1",
                "remote_wss",
                "42",
                "perm-selected:num:42",
            ),
            other => panic!("并发抢批必须严格先到唯一成功、后到失败：{other:?}"),
        };

    // 等待第 1 轮完成（含模拟 ACP 回显选定结果）及第 2 轮排队 prompt 顺序完成。
    let turn1_text = wait_for_turn_end_and_text(&mut local_owner, "sub-local").await;
    assert!(
        turn1_text.contains(expected_mock_marker),
        "ACP 子进程必须精确收到并回显先到唯一裁决 {expected_mock_marker}，实际输出：{turn1_text}"
    );
    let turn2_text = wait_for_turn_end_and_text(&mut local_owner, "sub-local").await;
    assert!(
        turn2_text.contains("ack:safe-chunk-1 safe-chunk-2"),
        "排队第 2 轮提示词必须在第 1 轮后顺序执行：{turn2_text}"
    );

    // 7. 取消路径：再触发一个未决审批后执行 SessionCancel，核对失败关闭回送 Cancelled。
    let _ = local_owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "[PERM_ASK] cancel check".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("cancel-check prompt accepted");
    let (approval_id_2, _) = wait_for_pending_approval(&mut local_owner, "sub-local").await;
    let cancel_res = remote_client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await;
    assert!(matches!(cancel_res, Ok(CommandResponse::SessionCancel(_))));
    let terminal_card_2 =
        wait_for_approval_terminal(&mut local_owner, "sub-local", &approval_id_2).await;
    assert_eq!(terminal_card_2.status, ApprovalCardStatus::Cancelled);
    let cancel_turn_text = wait_for_turn_end_and_text(&mut local_owner, "sub-local").await;
    assert!(
        cancel_turn_text.contains("perm-cancelled"),
        "取消审批后模拟 ACP 必须收到 cancelled 并返回取消输出，实际：{cancel_turn_text}"
    );

    let counters_before_restart = read_mock_counters(&counters_file);
    assert_eq!(
        count_prefix(&counters_before_restart, "perm_decision:selected:"),
        1
    );
    assert_eq!(
        count_tag(&counters_before_restart, "perm_decision:cancelled"),
        1
    );

    drop(watch_observer);
    drop(remote_client);
    drop(local_owner);
    host_1.shutdown().await;

    let lock_path = data_dir.join("host.lock");
    if lock_path.exists() {
        let dir_lock =
            auriga_platform::lock::DirectoryLock::try_acquire(&lock_path, Some("verify"))
                .expect("停机后 host.lock 必须已释放");
        drop(dir_lock);
    }

    // 8. 只读核查 control.db 与日志文件：Ephemeral 未落盘、最小审计完整、零敏感正文泄漏。
    let control_db = data_dir.join("control.db");
    {
        let ro = Connection::open_with_flags(&control_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open control.db ro");
        let eph_count: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM command_idempotency WHERE request_id = ?1",
                [req_status_id],
                |r| r.get(0),
            )
            .unwrap_or(-1);
        assert_eq!(
            eph_count, 0,
            "Ephemeral HostStatus 绝不能写入 command_idempotency"
        );

        let (decision, sel_opt, src_chan, src_actor): (String, Option<String>, String, String) = ro
            .query_row(
                "SELECT decision, selected_option_id, source_channel, source_actor
                 FROM approval_audit
                 WHERE session_id = ?1 AND approval_id = ?2",
                [&sid, &approval_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .expect("approval_audit record 1 must exist");
        assert_eq!(decision, "selected");
        assert_eq!(sel_opt.as_deref(), Some(expected_opt_id));
        assert_eq!(src_chan, expected_channel);
        assert_eq!(src_actor, expected_actor);

        let cancel_audit_count: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM approval_audit WHERE session_id = ?1 AND approval_id = ?2",
                [&sid, &approval_id_2],
                |r| r.get(0),
            )
            .expect("query approval_audit cancel count");
        assert_eq!(
            cancel_audit_count, 0,
            "SessionCancel 自动失败关闭未经过审批裁决，不得伪造批准审计记录"
        );

        let mut stmt = ro
            .prepare("SELECT session_id, approval_id, decision, COALESCE(selected_option_id, ''), source_channel, source_actor FROM approval_audit")
            .expect("prep audit scan");
        let audit_rows = stmt
            .query_map([], |r| {
                Ok(format!(
                    "{}|{}|{}|{}|{}|{}",
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?
                ))
            })
            .expect("query audit scan");
        for row in audit_rows.flatten() {
            assert!(!row.contains(prompt_secret));
            assert!(!row.contains(tool_arg_secret));
        }
    }

    assert_dir_zero_secret_occurrences(&log_dir, &[prompt_secret, tool_arg_secret]);

    // ==================== 第二阶段：重启宿主后的跨重启持久幂等重放 ====================
    let init_before = count_tag(&counters_before_restart, "initialize");
    let new_before = count_tag(&counters_before_restart, "session_new");
    let resume_before = count_tag(&counters_before_restart, "session_resume");
    let prompt_before = count_tag(&counters_before_restart, "session_prompt");

    let host_2 = start_m2_test_host(&data_dir, &log_dir, &counters_file, Duration::from_secs(60));
    let mut local_owner_2 = InProcessProtocolClient::connect_local_owner(&host_2).await;
    let remote_grant_2 = admit_remote_client_grant(&host_2, "dev-e2e-1");
    let mut remote_client_2 = InProcessProtocolClient::connect_pre_authorized(
        &host_2,
        remote_grant_2,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 1. 重放跨重启 SessionCreate（同键同参）
    let replay_create = local_owner_2
        .send_command_with_id(
            req_create_id,
            CommandPayload::SessionCreate(create_params.clone()),
        )
        .await
        .expect("replayed SessionCreate must succeed");
    match replay_create {
        CommandResponse::SessionCreate(res) => assert_eq!(res.session_id, sid),
        other => panic!("预期 SessionCreate 重放结果，实际：{other:?}"),
    }

    // 2. 重放跨重启 SessionPrompt（LocalOwner 与 RemoteClient 同键同参）
    let replay_p1 = local_owner_2
        .send_command_with_id(
            req_prompt_local,
            CommandPayload::SessionPrompt(prompt_1_params),
        )
        .await
        .expect("replayed local SessionPrompt must succeed");
    assert_eq!(replay_p1, CommandResponse::SessionPrompt(prompt_1_ack));

    let replay_p2 = remote_client_2
        .send_command_with_id(
            req_prompt_remote,
            CommandPayload::SessionPrompt(prompt_2_params),
        )
        .await
        .expect("replayed remote SessionPrompt must succeed");
    assert_eq!(replay_p2, CommandResponse::SessionPrompt(prompt_2_ack));

    // 3. 重放同 requestId 异参（title 不同）必须明确返回 InvalidRequest
    let mut conflict_params = create_params;
    conflict_params.title = Some("tampered-title".to_owned());
    let conflict_res = local_owner_2
        .send_command_with_id(
            req_create_id,
            CommandPayload::SessionCreate(conflict_params),
        )
        .await;
    assert!(matches!(
        conflict_res,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));

    tokio::time::sleep(Duration::from_millis(60)).await;
    drop(remote_client_2);
    drop(local_owner_2);
    host_2.shutdown().await;

    let counters_after_restart = read_mock_counters(&counters_file);
    assert_eq!(
        count_tag(&counters_after_restart, "initialize"),
        init_before,
        "跨重启幂等重放绝不允许重新拉起 ACP initialize"
    );
    assert_eq!(
        count_tag(&counters_after_restart, "session_new"),
        new_before,
        "跨重启幂等重放绝不允许重复 session/new"
    );
    assert_eq!(
        count_tag(&counters_after_restart, "session_resume"),
        resume_before,
        "跨重启幂等重放绝不允许重复 session/resume"
    );
    assert_eq!(
        count_tag(&counters_after_restart, "session_prompt"),
        prompt_before,
        "跨重启幂等重放绝不允许重复向 ACP 子进程派发 session/prompt"
    );
}

#[tokio::test]
async fn daem_009_blob_lease_claim_disconnect_cleanup_and_periodic_purge() {
    let tmp = TempTestDir::new("daem009");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    let counters_file = tmp.sub("mock_counters.txt");
    fs::create_dir_all(&ws).expect("create workspace");
    fs::create_dir_all(&log_dir).expect("create log_dir");

    let host = start_m2_test_host(
        &data_dir,
        &log_dir,
        &counters_file,
        Duration::from_millis(60),
    );
    let mut local_owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let grant_a = admit_remote_client_grant(&host, "dev-blob-a");
    let grant_b = admit_remote_client_grant(&host, "dev-blob-b");
    let mut client_a = InProcessProtocolClient::connect_pre_authorized(
        &host,
        grant_a,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let client_b = InProcessProtocolClient::connect_pre_authorized(
        &host,
        grant_b,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let created = match local_owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("daem009-blobs".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("unexpected {other:?}"),
    };
    let sid = created.session_id;
    assert!(
        local_owner
            .subscribe_cursor("sub-blob", &sid, None)
            .await
            .is_none()
    );

    // 通过各自独立认证会话暂存临时 Blob。
    let now_ms = current_unix_ms();
    let keep_id = "blob-keep-00000001";
    let conn_orphan_id = "blob-conn-orphan01";
    let ttl_expired_id = "blob-ttl-expired01";

    // 重新通过 TrustGate 签发对应临时操作凭证调用宿主旁路暂存。
    let stage_grant_alpha = host
        .trust_gate()
        .admit_remote(
            &auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient),
            &auriga_protocol::DeviceAssertion {
                device_id: "dev-blob-a".to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("stage_grant_alpha");
    let stage_grant_beta = host
        .trust_gate()
        .admit_remote(
            &auriga_protocol::HelloFrame::current(ClientKind::RemoteSessionClient),
            &auriga_protocol::DeviceAssertion {
                device_id: "dev-blob-b".to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("stage_grant_beta");

    host.stage_ephemeral_blob_for_grant(
        &stage_grant_alpha,
        keep_id.to_owned(),
        "text/plain".to_owned(),
        b"keep-attachment-bytes".to_vec(),
        now_ms + 60_000,
    )
    .await
    .expect("stage keep_id");

    host.stage_ephemeral_blob_for_grant(
        &stage_grant_alpha,
        conn_orphan_id.to_owned(),
        "text/plain".to_owned(),
        b"orphan-on-disconnect".to_vec(),
        now_ms + 60_000,
    )
    .await
    .expect("stage conn_orphan_id");

    // 重新采集时间戳并给予充足初始存活裕量，避免前序 I/O 超过窗口导致刚落盘即被 60ms 清理任务抢先删盘。
    let ttl_now_ms = current_unix_ms();
    host.stage_ephemeral_blob_for_grant(
        &stage_grant_beta,
        ttl_expired_id.to_owned(),
        "text/plain".to_owned(),
        b"ttl-expired-bytes".to_vec(),
        ttl_now_ms + 300,
    )
    .await
    .expect("stage ttl_expired_id");

    let blobs_dir = data_dir.join("blobs");
    let transcript_db = data_dir.join("transcript.db");
    assert!(blob_disk_path_exists(&blobs_dir, keep_id));
    assert!(blob_disk_path_exists(&blobs_dir, conn_orphan_id));
    assert!(blob_disk_path_exists(&blobs_dir, ttl_expired_id));

    // 客户端甲提交携带 keep_id 的提示词，使 keep_id 原子转正为会话持久附件。
    client_a
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "prompt with attachment".to_owned(),
            attachment_blob_ids: vec![keep_id.to_owned()],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt with attachment");
    let _ = wait_for_turn_end_and_text(&mut local_owner, "sub-blob").await;

    // 尝试显式释放已转正的 keep_id 必须拒绝保护不删。
    let release_claimed_res = client_a.blob_lease_release(keep_id).await;
    assert!(matches!(
        release_claimed_res,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));

    // 断开 client_a，使其权威 client_id ("device:dev-blob-a") 活跃连接数归零。
    drop(client_a);

    let deadline_conn = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline_conn {
        if !blob_disk_path_exists(&blobs_dir, conn_orphan_id)
            && transcript_blob_row(&transcript_db, conn_orphan_id).is_none()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !blob_disk_path_exists(&blobs_dir, conn_orphan_id)
            && transcript_blob_row(&transcript_db, conn_orphan_id).is_none(),
        "未转正 conn_orphan_id 必须在客户端甲连接归零后立即清理删盘"
    );
    assert_eq!(
        transcript_blob_row(&transcript_db, keep_id),
        Some((0, None, Some(sid.clone()))),
        "已转正 keep_id 绝不能在断连清理中被误删"
    );
    assert!(blob_disk_path_exists(&blobs_dir, keep_id));

    // 等待短 TTL 过期并由周期清理任务清除 ttl_expired_id。
    let deadline_ttl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline_ttl {
        if !blob_disk_path_exists(&blobs_dir, ttl_expired_id)
            && transcript_blob_row(&transcript_db, ttl_expired_id).is_none()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        !blob_disk_path_exists(&blobs_dir, ttl_expired_id)
            && transcript_blob_row(&transcript_db, ttl_expired_id).is_none(),
        "过期 ttl_expired_id 必须被周期清理任务彻底删盘与删行"
    );
    assert!(blob_disk_path_exists(&blobs_dir, keep_id));

    drop(client_b);
    drop(local_owner);
    host.shutdown().await;
}

#[tokio::test]
async fn daem_008_host_shutdown_fail_closes_pending_approval() {
    let tmp = TempTestDir::new("daem008-shutdown-appr");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("workspace");
    let counters_file = tmp.sub("mock_counters.txt");
    fs::create_dir_all(&ws).expect("create workspace");
    fs::create_dir_all(&log_dir).expect("create log_dir");

    let host = start_m2_test_host(&data_dir, &log_dir, &counters_file, Duration::from_secs(60));
    let mut local_owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let created = match local_owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("shutdown-fail-close".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("unexpected {other:?}"),
    };
    let sid = created.session_id;
    assert!(
        local_owner
            .subscribe_cursor("sub-sd", &sid, None)
            .await
            .is_none()
    );

    local_owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid,
            text: "[PERM_ASK] shutdown fail close check".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt accepted");
    let (_approval_id, _) = wait_for_pending_approval(&mut local_owner, "sub-sd").await;

    // 触发五步停机，未决审批必须立即失败关闭并使宿主与连接有序退出，绝不默认放行。
    host.shutdown().await;

    let mut saw_goodbye = false;
    while let Some(frame) = local_owner.next_frame(Duration::from_millis(200)).await {
        if matches!(
            frame,
            ServerFrame::Goodbye {
                reason: auriga_protocol::DisconnectReason::HostShutdown
            }
        ) {
            saw_goodbye = true;
            break;
        }
    }
    assert!(saw_goodbye, "停机时在线连接必须收到 Goodbye(HostShutdown)");
    drop(local_owner);

    let lock_path = data_dir.join("host.lock");
    if lock_path.exists() {
        let dir_lock =
            auriga_platform::lock::DirectoryLock::try_acquire(&lock_path, Some("verify"))
                .expect("停机后 host.lock 必须已释放");
        drop(dir_lock);
    }

    let counters = read_mock_counters(&counters_file);
    assert_eq!(count_prefix(&counters, "perm_decision:selected:"), 0);
}
