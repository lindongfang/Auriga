//! `auriga-desktop` M3-1 Tauri v2 桌面壳安全守卫、管道附着、`auriga-blob` 与 Release 启动基准测试（`DESK-002`~`DESK-005`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

#[path = "../../../../../crates/node/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_desktop::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, CloseRequestDecision, DesktopClientSlot,
    DesktopCloseController, DesktopEventEmitter, MAIN_WINDOW_LABEL, SERVER_FRAME_EVENT,
    forward_server_frame_to_main, parse_and_validate_stage_blob_request,
};
use auriga_desktop::desktop::blob_protocol::{
    MAIN_ORIGIN, MAX_BLOB_RESPONSE_BYTES, handle_blob_request,
};
use auriga_desktop::desktop::security::{
    is_allowed_navigation_url, validate_capabilities_json, validate_csp_policy,
};
use auriga_node::test_support::ControlStore;
use auriga_node::test_support::backup::verify_backup;
use auriga_node::test_support::blob_file_path;
use auriga_node::test_support::blob_ingress::blob_ingress_endpoint_for_data_dir;
use auriga_node::test_support::harness_adapter::HarnessRegistryConfig;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerListener, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::open_readonly_share_delete;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};
use auriga_protocol::codec::{encode_frame_bytes, read_frame};
use auriga_protocol::{
    AccessScope, ApprovalDecideParams, BlobLeaseReleaseParams, ClientFrame, ClientKind,
    CommandPayload, CommandResponse, ContractErrorCategory, CursorStreamFrame, DeltaMergeMode,
    DisconnectReason, EmptyCommandParams, ExternalSessionPreviewParams,
    ExternalSessionPromptParams, ExternalSessionsListParams, HelloFrame, HostBackupCreateParams,
    HostStatusSnapshot, PRODUCT_VERSION, PROTOCOL_VERSION, PermissionDecisionInput, ServerFrame,
    SessionCancelParams, SessionCreateParams, SessionDeleteHardParams, SessionHistoryPageParams,
    SessionListParams, SessionPromptParams, StreamLaggedNotice, SubscriptionCloseReason,
    SubscriptionTarget, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
    TurnPageDirectionWire, WatchState, WatchTopic, WelcomeFrame,
};
use rusqlite::Connection;
use serde_json::Value;

use support::{
    TempTestDir, assert_dir_zero_secret_occurrences, find_mock_acp_exe, live_os_process_ids,
    mock_harness_registry,
};

fn build_test_paths(root: &TempTestDir) -> (HostPaths, PathBuf) {
    let data_dir = root.sub("data");
    let log_dir = root.sub("logs");
    let workspace = root.sub("workspace");
    fs::create_dir_all(&workspace).expect("create workspace");
    (
        HostPaths::from_data_dir(data_dir, log_dir).expect("from_data_dir"),
        workspace,
    )
}

fn shutdown_daemon_and_wait(data_dir: &Path, log_dir: &Path) {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("paths");
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir).expect("endpoint");
    let _ = execute_local_admin_rpc(
        &endpoint,
        CommandPayload::HostShutdown(EmptyCommandParams {}),
        Duration::from_secs(5),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if LocalOwnerStream::try_connect(&endpoint).is_err()
            && let Ok(lock) = DirectoryLock::try_acquire(&paths.lock_file, None)
        {
            drop(lock);
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_002_attached_pipe_lifecycle_lock_safety_close_guard_and_disconnect() {
    let tmp = TempTestDir::new("desk002-pipe");
    let (paths, workspace) = build_test_paths(&tmp);
    let acp_pid_log = tmp.path.join("desk002-acp.pid");

    // 1. 启动受控 HeadlessHost 并将当前测试可执行文件加入受托桌面路径白名单，校验热附着全契约与重启连续性。
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut env_overrides = BTreeMap::new();
    env_overrides.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        acp_pid_log.display().to_string(),
    );
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(env_overrides);
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);

    let host = HeadlessHost::start(cfg).expect("start host");
    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let client_1 = AttachedOwnerClient::connect_or_spawn(&attach_cfg, None)
        .expect("第一轮热附着必须成功授予 LocalOwner");

    let boot = client_1.bootstrap_state();
    assert!(boot.connected);
    assert_eq!(boot.backing, "attached_owner_pipe");
    assert_eq!(boot.granted_scope, "local_owner");

    // HostStatus 指令往返。
    let status = client_1
        .send_command(
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("HostStatus via AttachedOwnerClient");
    assert!(matches!(status, CommandResponse::HostStatus(_)));

    // 初始关窗守卫为空闲。
    let idle_guard = client_1
        .query_close_guard(Duration::from_secs(5))
        .expect("idle close guard");
    assert!(!idle_guard.should_warn);
    assert_eq!(idle_guard.active_runs, 0);
    assert_eq!(idle_guard.pending_approvals, 0);

    // 1.1 创建长运行 [SLOW_CANCEL] 会话，订阅 CursorStream 并校验活跃 ACP PID 与代际。
    let created = client_1
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: workspace.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("close-guard-session".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(5),
        )
        .expect("SessionCreate");
    let (session_id, generation_1) = match created {
        CommandResponse::SessionCreate(res) => (res.session_id, res.generation),
        other => panic!("unexpected create response: {other:?}"),
    };
    client_1
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk2-sub-1".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe run1");
    let _prompt = client_1
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: session_id.clone(),
                text: "[SLOW_CANCEL] guard active check".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("SessionPrompt accepted");

    let acp_pid: u32 = {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(txt) = fs::read_to_string(&acp_pid_log)
                && let Some(first) = txt.lines().next()
                && let Ok(pid) = first.trim().parse::<u32>()
            {
                break pid;
            }
            assert!(Instant::now() < deadline, "等待受管 mock ACP 写出 PID 超时");
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    };
    assert!(host.process_registry().is_pid_managed(acp_pid));

    // 等待收到首条活跃 Run 流式增量与 query_close_guard 活跃计数。
    let active_deadline = Instant::now() + Duration::from_secs(4);
    let mut saw_started_work = false;
    loop {
        for frame in client_1.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame
                    .delta
                    .text_delta
                    .as_deref()
                    .unwrap_or_default()
                    .contains("started-work")
            {
                saw_started_work = true;
            }
        }
        let guard = client_1
            .query_close_guard(Duration::from_secs(3))
            .expect("active close guard");
        if saw_started_work && guard.active_runs >= 1 && guard.should_warn {
            break;
        }
        assert!(
            Instant::now() < active_deadline,
            "运行中任务期间应收到 started-work 增量且 query_close_guard 触发提醒 (saw={saw_started_work}, guard={guard:?})"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 1.2 仅关闭第一轮桌面客户端（绝不发送 HostShutdown），校验后台活跃 ACP PID 与 generation 零中断、零重启。
    client_1.close_client();
    drop(client_1);
    tokio::time::sleep(Duration::from_millis(150)).await;

    let pid_lines_mid: Vec<String> = fs::read_to_string(&acp_pid_log)
        .expect("read pid log mid")
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        pid_lines_mid.len(),
        1,
        "桌面退出期间绝不能重新拉起 ACP 适配器: {pid_lines_mid:?}"
    );
    let live_mid = live_os_process_ids().expect("live pids mid");
    assert!(
        live_mid.contains(&acp_pid),
        "桌面退出后受管 ACP 进程 PID={acp_pid} 必须继续存活"
    );

    // 1.3 重启第二轮桌面端热附着同一数据目录，校验同 generation / 同 ACP PID 并续接观测直到完结。
    let disconnected = Arc::new(AtomicBool::new(false));
    let disconnect_reason = Arc::new(Mutex::new(None::<String>));
    let disc_flag = Arc::clone(&disconnected);
    let disc_msg = Arc::clone(&disconnect_reason);
    let client_2 = AttachedOwnerClient::connect_or_spawn(
        &attach_cfg,
        Some(Arc::new(move |reason| {
            disc_flag.store(true, Ordering::Release);
            if let Ok(mut g) = disc_msg.lock() {
                *g = Some(reason);
            }
        })),
    )
    .expect("第二轮热附着必须成功授予 LocalOwner");

    let list_after_reattach = client_2
        .send_command(
            CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }),
            Duration::from_secs(5),
        )
        .expect("SessionList on client_2");
    let CommandResponse::SessionList(list_after_reattach) = list_after_reattach else {
        panic!("unexpected SessionList response");
    };
    let resumed_summary = list_after_reattach
        .sessions
        .iter()
        .find(|s| s.session_id == session_id)
        .expect("session must still exist");
    assert_eq!(resumed_summary.generation, generation_1);
    assert!(
        resumed_summary.is_running,
        "热附着后活跃 Run 仍应处于运行中"
    );

    client_2
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk2-sub-2".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("resubscribe CursorStream on client_2");

    // 确认重新订阅回放到活跃流式片段后再发 SessionCancel 收敛。
    let replay_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if client_2.drain_inbound_frames().iter().any(|f| {
            matches!(f, ServerFrame::StreamDelta { frame, .. } if frame.delta.text_delta.as_deref().unwrap_or_default().contains("started-work"))
        }) {
            break;
        }
        assert!(
            Instant::now() < replay_deadline,
            "重启重连后未观测到活跃会话流回放"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    client_2
        .send_command(
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: session_id.clone(),
            }),
            Duration::from_secs(5),
        )
        .expect("SessionCancel via client_2");

    let idle_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let g = client_2
            .query_close_guard(Duration::from_secs(3))
            .expect("query idle after cancel");
        if g.active_runs == 0 && !g.should_warn {
            break;
        }
        assert!(
            Instant::now() < idle_deadline,
            "取消完成后关窗守卫应归零: {g:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 1.4 触发交互权限审批（[PERM_ASK]），校验 pending_approvals >= 1 提醒，批复后完结再归零。
    client_2
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: session_id.clone(),
                text: "[PERM_ASK] approval-guard".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("SessionPrompt [PERM_ASK]");

    let perm_deadline = Instant::now() + Duration::from_secs(5);
    let mut approval_id_found: Option<String> = None;
    loop {
        for f in client_2.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = f
                && frame.delta.kind == TimelineItemKind::ApprovalCard
                && let Some(stripped) = frame.delta.item_key.strip_prefix("approval:")
            {
                approval_id_found = Some(stripped.to_owned());
            }
        }
        let g = client_2
            .query_close_guard(Duration::from_secs(3))
            .expect("query pending approval guard");
        if g.pending_approvals >= 1 && g.should_warn && approval_id_found.is_some() {
            break;
        }
        assert!(
            Instant::now() < perm_deadline,
            "待决权限审批期间 query_close_guard 应报 pending_approvals >= 1: {g:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let approval_id = approval_id_found.expect("approval_id");
    client_2
        .send_command(
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: session_id.clone(),
                approval_id,
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
            Duration::from_secs(5),
        )
        .expect("ApprovalDecide ok");

    let settled_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let g = client_2
            .query_close_guard(Duration::from_secs(3))
            .expect("query close guard after approval settled");
        if g.active_runs == 0 && g.pending_approvals == 0 && !g.should_warn {
            break;
        }
        assert!(
            Instant::now() < settled_deadline,
            "审批与回合完结后关窗守卫必须彻底归零: {g:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let pid_lines_end: Vec<String> = fs::read_to_string(&acp_pid_log)
        .expect("read pid log end")
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        pid_lines_end.len(),
        1,
        "全过程同一会话绝不重新拉起 ACP 子进程: {pid_lines_end:?}"
    );

    // 1.5 校验通过 LocalBlobIngressEndpoint 暂存大附件并经 BlobLeaseRelease 协议指令释放删盘与拒用。
    let big_payload = vec![0x42_u8; 512 * 1024];
    let staged = client_2
        .stage_ephemeral_blob(
            "desk002-blob-000001",
            "application/octet-stream",
            &big_payload,
            120,
            Duration::from_secs(5),
        )
        .expect("stage_ephemeral_blob via ingress");
    assert_eq!(staged.owner_client_id, "local:owner");
    assert_eq!(staged.byte_len, big_payload.len() as u64);
    let staged_disk_path =
        blob_file_path(&host.paths().blobs_dir, "desk002-blob-000001").expect("blob path");
    assert!(staged_disk_path.is_file());

    let release_res = client_2
        .send_command(
            CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
                blob_id: "desk002-blob-000001".to_owned(),
            }),
            Duration::from_secs(5),
        )
        .expect("BlobLeaseRelease via client_2");
    assert!(matches!(release_res, CommandResponse::BlobLeaseRelease(_)));
    assert!(
        !staged_disk_path.exists(),
        "BlobLeaseRelease 后磁盘分片文件必须被彻底清除: {}",
        staged_disk_path.display()
    );
    let ref_after_release = client_2.send_command(
        CommandPayload::SessionPrompt(SessionPromptParams {
            turn_options: std::collections::BTreeMap::new(),
            session_id,
            text: "attach released blob".to_owned(),
            attachment_blob_ids: vec!["desk002-blob-000001".to_owned()],
            effort: None,
        }),
        Duration::from_secs(5),
    );
    assert!(
        ref_after_release.is_err(),
        "已释放临时 Blob 被再次引用提交必须被拒绝"
    );

    // 停机宿主并确认触发断线回调与断开提示（绝不静默假装正常）。
    host.shutdown().await;
    let disc_deadline = Instant::now() + Duration::from_secs(3);
    while !disconnected.load(Ordering::Acquire) {
        assert!(
            Instant::now() < disc_deadline,
            "宿主停机后桌面客户端必须收到异常/停机断开通知"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert!(client_2.disconnect_notice().is_some());
    drop(client_2);

    // 2. 独占锁存在但通道不可达时，绝不私自删除或覆写 host.lock。
    let tmp_lock = TempTestDir::new("desk002-lock-safety");
    let (lock_paths, _) = build_test_paths(&tmp_lock);
    let held_lock =
        DirectoryLock::try_acquire(&lock_paths.lock_file, Some("stuck-daemon")).expect("hold lock");
    let mut lock_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&lock_paths.data_dir, &lock_paths.log_dir)
            .expect("desktop roots"),
    );
    lock_cfg.daemon_exe = Some(
        PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"))
            .with_file_name(format!("auri{}", std::env::consts::EXE_SUFFIX)),
    );
    lock_cfg.attach_deadline = Duration::from_millis(450);
    let Err(err) = AttachedOwnerClient::connect_or_spawn(&lock_cfg, None) else {
        panic!("通道不可达且锁被占时绝不允许静默成功");
    };
    assert!(
        err.contains("host.lock"),
        "应明确指出目录锁被占用而非擅自清理: {err}"
    );
    assert!(
        lock_paths.lock_file.exists(),
        "任何故障恢复分支严禁私自删除或覆写 host.lock"
    );
    drop(held_lock);

    // 3. 真实跨进程 auri-desktop --smoke-exit-after-ready 冷启动自动拉起 auri daemon + 关窗不杀 + 热附着 + 强杀失联 EOF。
    let debug_desktop = PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"));
    let debug_auri = PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"))
        .with_file_name(format!("auri{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(
        debug_desktop.parent(),
        debug_auri.parent(),
        "CARGO_BIN_EXE_auri-desktop 与 CARGO_BIN_EXE_auri 必须位于同级目录以通过默认受托路径核验"
    );

    let tmp_smoke = TempTestDir::new("desk002-real-smoke");
    let smoke_data = tmp_smoke.sub("data");
    let smoke_logs = tmp_smoke.sub("logs");

    let cold_out = Command::new(&debug_desktop)
        .args([
            "--data-dir",
            &smoke_data.display().to_string(),
            "--log-dir",
            &smoke_logs.display().to_string(),
            "--smoke-exit-after-ready",
        ])
        .output()
        .expect("run debug auri-desktop cold smoke");
    assert!(
        cold_out.status.success(),
        "真实桌面壳冷启动冒烟失败 {:?}: stderr={}",
        cold_out.status,
        String::from_utf8_lossy(&cold_out.stderr)
    );

    // 确认关闭桌面窗口后，后台 auri daemon 仍保持运行并响应 status。
    let smoke_endpoint = LocalOwnerEndpoint::for_data_dir(&smoke_data).expect("smoke endpoint");
    assert!(
        LocalOwnerStream::try_connect(&smoke_endpoint).is_ok(),
        "桌面壳关窗退出后，后台守护进程应继续存活"
    );
    let status_before_hot = Command::new(&debug_auri)
        .args([
            "status",
            "--json",
            "--data-dir",
            &smoke_data.display().to_string(),
        ])
        .output()
        .expect("auri status before hot attach");
    assert!(status_before_hot.status.success());

    let hot_out = Command::new(&debug_desktop)
        .args([
            "--data-dir",
            &smoke_data.display().to_string(),
            "--log-dir",
            &smoke_logs.display().to_string(),
            "--smoke-exit-after-ready",
        ])
        .output()
        .expect("run debug auri-desktop hot smoke");
    assert!(
        hot_out.status.success(),
        "真实桌面壳热附着冒烟失败 {:?}: stderr={}",
        hot_out.status,
        String::from_utf8_lossy(&hot_out.stderr)
    );
    shutdown_daemon_and_wait(&smoke_data, &smoke_logs);

    // 3.3 后台真实 auri daemon 被 OS 强杀时，对端通道立即观测到 EOF 断连且绝不删改 host.lock。
    let tmp_kill = TempTestDir::new("desk002-daemon-kill");
    let kill_data = tmp_kill.sub("data");
    let kill_logs = tmp_kill.sub("logs");
    let mut daemon_child = Command::new(&debug_auri)
        .args([
            "daemon",
            "start",
            "--foreground",
            "--data-dir",
            &kill_data.display().to_string(),
            "--log-dir",
            &kill_logs.display().to_string(),
        ])
        .spawn()
        .expect("spawn foreground auri daemon for kill test");
    let kill_ep = LocalOwnerEndpoint::for_data_dir(&kill_data).expect("kill endpoint");
    let mut watch_stream = {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(s) = LocalOwnerStream::try_connect(&kill_ep) {
                break s;
            }
            assert!(Instant::now() < deadline, "等待测试守护进程就绪超时");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let hello_bytes = encode_frame_bytes(&ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalAdminCli),
        device_assertion: None,
    })
    .expect("encode hello");
    watch_stream.write_all(&hello_bytes).expect("write hello");
    watch_stream.flush().expect("flush hello");
    let welcome = read_frame::<_, ServerFrame>(&mut watch_stream).expect("read welcome");
    assert!(matches!(welcome, ServerFrame::Welcome { .. }));

    daemon_child.kill().expect("OS kill background daemon");
    let _ = daemon_child.wait();

    // 强杀后读取通道必须明确报 EOF / 断开错误，同时 host.lock 依然存在不被私自删除。
    let eof_res = read_frame::<_, ServerFrame>(&mut watch_stream);
    assert!(
        eof_res.is_err(),
        "强杀后台守护后连接读取必须返回 EOF 断连错误"
    );
    assert!(
        kill_data.join("host.lock").exists(),
        "后台守护意外强杀后客户端不得私自删除 host.lock"
    );
}

fn median_ms(samples: &mut [f64]) -> f64 {
    assert!(!samples.is_empty());
    samples.sort_by(f64::total_cmp);
    let mid = samples.len() / 2;
    if samples.len().is_multiple_of(2) {
        f64::midpoint(samples[mid - 1], samples[mid])
    } else {
        samples[mid]
    }
}

fn parse_smoke_metrics(stdout: &[u8]) -> (f64, f64) {
    let text = String::from_utf8_lossy(stdout);
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("auri-desktop --smoke-exit-after-ready 未输出耗时 JSON: {text:?}")
        });
    let json: Value = serde_json::from_str(line)
        .unwrap_or_else(|err| panic!("解析 auri-desktop 耗时 JSON 失败 ({err}): {line:?}"));
    let attach = json["attachHandshakeMs"]
        .as_f64()
        .expect("missing attachHandshakeMs");
    let ready = json["firstReadyMs"].as_f64().expect("missing firstReadyMs");
    (attach, ready)
}

#[test]
#[ignore = "DESK-003: M3 desktop shell release startup/attach baseline"]
fn desk_003_release_cold_start_and_hot_attach_baseline() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .ancestors()
        .find(|dir| {
            dir.join("Cargo.lock").is_file() && dir.join("crates/node/Cargo.toml").is_file()
        })
        .expect("workspace root")
        .to_path_buf();
    let release_dir = PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"))
        .parent()
        .and_then(Path::parent)
        .expect("target dir")
        .join("release");
    let desktop_bin = if cfg!(windows) {
        release_dir.join("auri-desktop.exe")
    } else {
        release_dir.join("auri-desktop")
    };
    let daemon_bin = if cfg!(windows) {
        release_dir.join("auri.exe")
    } else {
        release_dir.join("auri")
    };

    // 防假阳性断言：缺失对应 Release 产物立即显式失败。
    assert!(
        desktop_bin.is_file(),
        "DESK-003 前置失败：未找到 Release 桌面二进制 {}（请先执行 `npm run build:web && cargo build --release -p auriga-node -p auriga-desktop --bin auri-desktop --bin auri --locked`）",
        desktop_bin.display()
    );
    assert!(
        daemon_bin.is_file(),
        "DESK-003 前置失败：未找到 Release 守护二进制 {}",
        daemon_bin.display()
    );

    // 5 轮冷启动样本：每轮从全新隔离 data/log 目录冷启 auri-desktop（自动拉起 auri daemon 并完成 WebView 首屏就绪）到 --smoke-exit-after-ready 退出。
    let mut cold_attach_ms = Vec::with_capacity(5);
    let mut cold_total_ms = Vec::with_capacity(5);
    let mut cold_first_ready_ms = Vec::with_capacity(5);
    for round in 0..5 {
        let tmp = TempTestDir::new(&format!("desk003-cold-{round}"));
        let data_dir = tmp.sub("data");
        let log_dir = tmp.sub("logs");
        let t0 = Instant::now();
        let output = Command::new(&desktop_bin)
            .args([
                "--data-dir",
                &data_dir.display().to_string(),
                "--log-dir",
                &log_dir.display().to_string(),
                "--smoke-exit-after-ready",
            ])
            .output()
            .expect("spawn release auri-desktop cold");
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            output.status.success(),
            "DESK-003 冷启动第 {round} 轮失败: stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (attach_ms, first_ready_ms) = parse_smoke_metrics(&output.stdout);
        cold_attach_ms.push(attach_ms);
        cold_total_ms.push(total_ms);
        cold_first_ready_ms.push(first_ready_ms);
        shutdown_daemon_and_wait(&data_dir, &log_dir);
    }

    // 5 轮热附着样本：预先存在健康后台守护时连续启动 auri-desktop，记录热附着握手耗时与完整首屏/进程退出耗时。
    let tmp_hot = TempTestDir::new("desk003-hot");
    let hot_data = tmp_hot.sub("data");
    let hot_logs = tmp_hot.sub("logs");
    let warmup = Command::new(&desktop_bin)
        .args([
            "--data-dir",
            &hot_data.display().to_string(),
            "--log-dir",
            &hot_logs.display().to_string(),
            "--smoke-exit-after-ready",
        ])
        .output()
        .expect("warmup hot daemon");
    assert!(
        warmup.status.success(),
        "DESK-003 热附着预热失败: stderr={}",
        String::from_utf8_lossy(&warmup.stderr)
    );

    let mut hot_attach_handshake_ms = Vec::with_capacity(5);
    let mut hot_first_ready_ms = Vec::with_capacity(5);
    let mut hot_total_process_ms = Vec::with_capacity(5);
    for round in 0..5 {
        let t0 = Instant::now();
        let output = Command::new(&desktop_bin)
            .args([
                "--data-dir",
                &hot_data.display().to_string(),
                "--log-dir",
                &hot_logs.display().to_string(),
                "--smoke-exit-after-ready",
            ])
            .output()
            .expect("spawn release auri-desktop hot");
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            output.status.success(),
            "DESK-003 热附着第 {round} 轮失败: stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (attach_ms, first_ready_ms) = parse_smoke_metrics(&output.stdout);
        hot_attach_handshake_ms.push(attach_ms);
        hot_first_ready_ms.push(first_ready_ms);
        hot_total_process_ms.push(total_ms);
    }
    shutdown_daemon_and_wait(&hot_data, &hot_logs);

    let cold_total_median = median_ms(&mut cold_total_ms.clone());
    let cold_ready_median = median_ms(&mut cold_first_ready_ms.clone());
    let hot_handshake_median = median_ms(&mut hot_attach_handshake_ms.clone());
    let hot_ready_median = median_ms(&mut hot_first_ready_ms.clone());
    let hot_total_median = median_ms(&mut hot_total_process_ms.clone());

    let out_dir = repo_root
        .join("testing")
        .join("runs")
        .join("m3-desktop-shell-and-foundation");
    fs::create_dir_all(&out_dir).expect("create testing runs dir");
    let record = serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "coldAttachHandshakeMs": cold_attach_ms,
        "coldTotalProcessMs": cold_total_ms,
        "coldTotalProcessMedianMs": cold_total_median,
        "coldFirstReadyMs": cold_first_ready_ms,
        "coldFirstReadyMedianMs": cold_ready_median,
        "coldBudgetMs": 1500.0,
        "hotAttachHandshakeMs": hot_attach_handshake_ms,
        "hotAttachHandshakeMedianMs": hot_handshake_median,
        "hotFirstReadyMs": hot_first_ready_ms,
        "hotFirstReadyMedianMs": hot_ready_median,
        "hotTotalProcessMs": hot_total_process_ms,
        "hotTotalProcessMedianMs": hot_total_median,
        "hotAttachBudgetMs": 300.0,
    });
    fs::write(
        out_dir.join("desk-003-baseline.json"),
        serde_json::to_vec_pretty(&record).expect("serialize desk-003 baseline"),
    )
    .expect("write desk-003-baseline.json");
    println!("DESK-003 baseline: {record}");

    assert!(
        cold_ready_median <= 1500.0 && cold_total_median <= 1500.0,
        "DESK-003 冷启动中位数超标：ready={cold_ready_median:.2} ms, total={cold_total_median:.2} ms > 1500 ms"
    );
    assert!(
        hot_handshake_median <= 300.0,
        "DESK-003 守护就绪时桌面热附着握手中位数超标：{hot_handshake_median:.2} ms > 300 ms（样本：{hot_attach_handshake_ms:?}）"
    );
}

#[test]
fn desk_004_desktop_shell_csp_capabilities_and_navigation_guards() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    // 1. 真实加载并校验 clients/apps/desktop/src-tauri/tauri.conf.json 中的 CSP 与 frontendDist。
    let tauri_conf_raw =
        fs::read_to_string(manifest_dir.join("tauri.conf.json")).expect("read tauri.conf.json");
    let tauri_conf: Value = serde_json::from_str(&tauri_conf_raw).expect("parse tauri.conf.json");
    let csp = tauri_conf["app"]["security"]["csp"]
        .as_str()
        .expect("app.security.csp must be string");
    validate_csp_policy(csp).expect("生产 tauri.conf.json CSP 必须符合封闭基线");
    assert_eq!(
        tauri_conf["build"]["frontendDist"].as_str(),
        Some("../dist/web")
    );

    // 2. 真实加载并校验 clients/apps/desktop/src-tauri/capabilities/main.json、build.rs、permissions/autogenerated/ 与 Cargo.toml 最小权限/无宽泛插件白名单。
    let caps_raw = fs::read_to_string(manifest_dir.join("capabilities").join("main.json"))
        .expect("read capabilities/main.json");
    validate_capabilities_json(&caps_raw)
        .expect("生产 capabilities/main.json 必须通过最小权限检验");

    let build_rs_raw = fs::read_to_string(manifest_dir.join("build.rs")).expect("read build.rs");
    for cmd_name in [
        "desktop_bootstrap_state",
        "desktop_send_frame",
        "desktop_stage_ephemeral_blob",
        "desktop_query_close_guard",
        "desktop_pick_directory",
        "desktop_confirm_close_window",
        "desktop_reconnect_host",
        "desktop_remote_send_frame",
        "desktop_remote_nodes_list",
        "desktop_preview_pairing_code",
        "desktop_submit_pairing",
        "desktop_poll_pairing",
        "desktop_connect_remote_node",
        "desktop_disconnect_remote_node",
        "desktop_remove_remote_node",
        "desktop_probe_remote_connections",
        "desktop_inspect_tls_cert",
    ] {
        assert!(
            build_rs_raw.contains(cmd_name),
            "clients/apps/desktop/src-tauri/build.rs 必须显式登记桌面命令 `{cmd_name}`"
        );
        let perm_toml = manifest_dir
            .join("permissions")
            .join("autogenerated")
            .join(format!("{cmd_name}.toml"));
        assert!(
            perm_toml.is_file(),
            "clients/apps/desktop/src-tauri/permissions/autogenerated/ 缺少生成文件 {}",
            perm_toml.display()
        );
    }

    assert!(
        !build_rs_raw.contains("desktop_select_startup_mode")
            && !build_rs_raw.contains("desktop_enable_local_host"),
        "build.rs 不得保留已移除的启动模式命令"
    );
    assert!(
        !caps_raw.contains("allow-desktop-select-startup-mode")
            && !caps_raw.contains("allow-desktop-enable-local-host"),
        "capabilities/main.json 不得保留已移除的启动模式权限"
    );
    for removed_cmd in ["desktop_select_startup_mode", "desktop_enable_local_host"] {
        assert!(
            !manifest_dir
                .join("permissions")
                .join("autogenerated")
                .join(format!("{removed_cmd}.toml"))
                .exists(),
            "permissions/autogenerated/ 不得残留旧命令权限文件 {removed_cmd}.toml"
        );
    }

    let host_cargo_raw = fs::read_to_string(manifest_dir.join("Cargo.toml"))
        .expect("read clients/apps/desktop/src-tauri/Cargo.toml");
    assert!(
        !host_cargo_raw.contains("tauri-plugin-shell")
            && !host_cargo_raw.contains("tauri-plugin-fs")
            && !host_cargo_raw.contains("tauri-plugin-dialog"),
        "auriga-desktop 严禁引入宽泛 Shell、全盘文件系统或对话框 Tauri 插件"
    );

    // 3. 验证反例均被守卫拒绝（含缺失白名单、dialog: 越权与已移除启动模式权限回流）。
    assert!(validate_csp_policy("default-src 'self'; script-src 'self' 'unsafe-inline'").is_err());
    assert!(
        validate_capabilities_json(
            r#"{"windows":["main"],"permissions":["core:event:allow-listen","shell:allow-execute"]}"#
        )
        .is_err()
    );
    let all_perms = r#""core:event:allow-listen","core:event:allow-unlisten","core:window:allow-start-dragging","core:window:allow-internal-toggle-maximize","core:window:allow-is-maximized","core:window:allow-minimize","core:window:allow-toggle-maximize","core:window:allow-close","allow-desktop-bootstrap-state","allow-desktop-send-frame","allow-desktop-stage-ephemeral-blob","allow-desktop-query-close-guard","allow-desktop-pick-directory","allow-desktop-confirm-close-window","allow-desktop-reconnect-host","allow-desktop-remote-send-frame","allow-desktop-remote-nodes-list","allow-desktop-preview-pairing-code","allow-desktop-submit-pairing","allow-desktop-poll-pairing","allow-desktop-connect-remote-node","allow-desktop-disconnect-remote-node","allow-desktop-remove-remote-node","allow-desktop-probe-remote-connections","allow-desktop-inspect-tls-cert""#;
    assert!(
        validate_capabilities_json(&format!(
            r#"{{"windows":["main"],"permissions":[{all_perms},"dialog:allow-open"]}}"#
        ))
        .is_err()
    );
    assert!(
        validate_capabilities_json(&format!(
            r#"{{"windows":["main"],"permissions":[{all_perms},"core:window:allow-destroy"]}}"#
        ))
        .is_err(),
        "validate_capabilities_json 必须拒绝绕过 CloseGuard 的 core:window:allow-destroy"
    );
    let missing_internal_toggle =
        all_perms.replace(r#","core:window:allow-internal-toggle-maximize""#, "");
    assert!(
        validate_capabilities_json(&format!(
            r#"{{"windows":["main"],"permissions":[{missing_internal_toggle}]}}"#
        ))
        .is_err(),
        "validate_capabilities_json 必须校验 core:window:allow-internal-toggle-maximize 存在"
    );
    for removed_perm in [
        "allow-desktop-select-startup-mode",
        "allow-desktop-enable-local-host",
    ] {
        assert!(
            validate_capabilities_json(&format!(
                r#"{{"windows":["main"],"permissions":[{all_perms},"{removed_perm}"]}}"#
            ))
            .is_err(),
            "validate_capabilities_json 必须拒绝已移除启动模式权限回流: {removed_perm}"
        );
    }
    assert!(
        validate_capabilities_json(
            r#"{"windows":["main"],"permissions":["core:event:allow-listen","core:event:allow-unlisten","allow-desktop-bootstrap-state","allow-desktop-send-frame","allow-desktop-stage-ephemeral-blob","allow-desktop-query-close-guard","allow-desktop-pick-directory"]}"#
        )
        .is_err()
    );
    assert!(
        validate_capabilities_json(&format!(
            r#"{{"windows":["main","extra"],"permissions":[{all_perms}]}}"#
        ))
        .is_err()
    );

    // 4. 导航与新窗守卫仅放行 MAIN_ORIGIN 根入口。
    assert!(is_allowed_navigation_url(MAIN_ORIGIN, MAIN_ORIGIN));
    assert!(is_allowed_navigation_url(
        MAIN_ORIGIN,
        &format!("{MAIN_ORIGIN}/index.html")
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "https://example.com/"
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "http://127.0.0.1:8080/"
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "file:///etc/passwd"
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "javascript:alert(1)"
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "data:text/html,<script>alert(1)</script>"
    ));
    assert!(!is_allowed_navigation_url(
        MAIN_ORIGIN,
        "http://user:pass@tauri.localhost/"
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_005_auriga_blob_protocol_security_range_and_ingress_bypass() {
    let tmp = TempTestDir::new("desk005-blob-proto");
    let (paths, _) = build_test_paths(&tmp);
    let mut test_cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("config");
    test_cfg.keyvault_prefer_hardware = false;
    let exe = std::env::current_exe().expect("exe");
    test_cfg.trusted_desktop_executables =
        Some(vec![canonicalize_workspace_path(&exe).unwrap_or(exe)]);
    let read_host = HeadlessHost::start(test_cfg).expect("reader host");
    let blobs_dir = paths.blobs_dir;
    let write_sample = |blob_id: &str, bytes: &[u8]| -> PathBuf {
        read_host
            .transcript_store()
            .expect("store")
            .put_blob(
                blob_id,
                Some("desk005"),
                "application/octet-stream",
                bytes,
                None,
            )
            .expect("registered fixture");
        blob_file_path(&blobs_dir, blob_id).expect("path")
    };

    // 1. 魔法字节判定（PNG / JPEG / GIF / WebP）与未知非 UTF-8 降级为 application/octet-stream。
    let mut png_bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    png_bytes.extend_from_slice(b"0123456789abcdefABCDEF");
    write_sample("png0000000000001", &png_bytes);
    write_sample("jpg0000000000001", &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]);
    write_sample("gif0000000000001", b"GIF89a\x01\x00\x01\x00");
    write_sample("webp-00000000001", b"RIFF\x24\x00\x00\x00WEBPVP8 ");
    write_sample("bin0000000000001", &[0xFF, 0xFE, 0x00, 0x80, 0x99]);

    for (id, expected_mime) in [
        ("png0000000000001", "image/png"),
        ("jpg0000000000001", "image/jpeg"),
        ("gif0000000000001", "image/gif"),
        ("webp-00000000001", "image/webp"),
        ("bin0000000000001", "application/octet-stream"),
    ] {
        let resp = handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/{id}"),
            None,
        )
        .expect("GET typed blob");
        assert_eq!(resp.status, 200);
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Content-Type" && v == expected_mime),
            "样本 {id} 预期 MIME={expected_mime}，实际={:?}",
            resp.headers
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "X-Content-Type-Options" && v == "nosniff")
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Cross-Origin-Resource-Policy" && v == "same-site")
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Cache-Control" && v == "no-store")
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Access-Control-Allow-Origin" && v == MAIN_ORIGIN)
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Vary" && v == "Origin")
        );
    }

    // 2. 主动内容载荷（SVG / HTML / XML）全部强制降级为 text/plain; charset=utf-8。
    for (idx, payload) in [
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".as_slice(),
        b"<!DOCTYPE html><html><script>alert(1)</script></html>".as_slice(),
        b"<?xml version=\"1.0\"?><root/>".as_slice(),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("active-payload-{idx:02}");
        write_sample(&id, payload);
        let resp = handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/{id}"),
            None,
        )
        .expect("GET active payload");
        assert_eq!(resp.status, 200);
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Content-Type" && v == "text/plain; charset=utf-8"),
            "主动内容载荷不得返回可脚本执行 MIME: {:?}",
            resp.headers
        );
    }

    // 3. Method / 三平台 Origin / 错配 Origin / Window / Path Traversal / Missing 拦截。
    let mismatched_origin = if cfg!(windows) {
        "tauri://localhost"
    } else {
        "http://tauri.localhost"
    };
    for bad in [
        handle_blob_request(
            &blobs_dir,
            false,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            "/png0000000000001",
            None,
        )
        .expect("non-main"),
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[],
            "/png0000000000001",
            None,
        )
        .expect("empty origin"),
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[mismatched_origin],
            "/png0000000000001",
            None,
        )
        .expect("mismatched origin"),
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &["https://evil.example"],
            "/png0000000000001",
            None,
        )
        .expect("wrong origin"),
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN, MAIN_ORIGIN],
            "/png0000000000001",
            None,
        )
        .expect("dup origin"),
    ] {
        assert_eq!(bad.status, 403);
        assert!(
            !bad.headers
                .iter()
                .any(|(k, _)| *k == "Access-Control-Allow-Origin")
        );
    }
    assert_eq!(
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "POST",
            &[MAIN_ORIGIN],
            "/png0000000000001",
            None
        )
        .expect("POST")
        .status,
        405
    );
    for invalid_path in ["/../etc/passwd", "/evil.svg", "/a/b", "/a\\b"] {
        assert_eq!(
            handle_blob_request(
                &blobs_dir,
                true,
                MAIN_ORIGIN,
                "GET",
                &[MAIN_ORIGIN],
                invalid_path,
                None
            )
            .expect("invalid blob path")
            .status,
            400
        );
    }
    assert_eq!(
        handle_blob_request(
            &blobs_dir,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            "/missing-0000000001",
            None
        )
        .expect("not found")
        .status,
        404
    );

    // 4. Range 206 + 416 + 2 MiB 上限 413 校验。
    let r206 = handle_blob_request(
        &blobs_dir,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/png0000000000001",
        Some("bytes=0-7"),
    )
    .expect("Range 206");
    assert_eq!(r206.status, 206);
    assert_eq!(r206.body, b"\x89PNG\r\n\x1a\n");
    assert!(
        r206.headers.iter().any(|(k, v)| {
            *k == "Content-Range" && *v == format!("bytes 0-7/{}", png_bytes.len())
        })
    );

    let r416 = handle_blob_request(
        &blobs_dir,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/png0000000000001",
        Some("bytes=999-1005"),
    )
    .expect("Range 416");
    assert_eq!(r416.status, 416);
    assert!(
        r416.headers.iter().any(|(k, v)| {
            *k == "Content-Range" && *v == format!("bytes */{}", png_bytes.len())
        })
    );

    let oversize_bytes = vec![0xAA_u8; usize::try_from(MAX_BLOB_RESPONSE_BYTES).unwrap() + 64];
    write_sample("oversize-00000001", &oversize_bytes);
    let r413 = handle_blob_request(
        &blobs_dir,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/oversize-00000001",
        None,
    )
    .expect("Oversize 413");
    assert_eq!(r413.status, 413);
    let r206_large = handle_blob_request(
        &blobs_dir,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/oversize-00000001",
        Some("bytes=0-15"),
    )
    .expect("Oversize partial Range 206");
    assert_eq!(r206_large.status, 206);
    assert_eq!(r206_large.body.len(), 16);

    // 5. 删后读完（Windows FILE_SHARE_DELETE 语义）。
    let share_path = write_sample("share-delete-0001", b"read-after-unlink-ok");
    let mut opened = open_readonly_share_delete(&share_path).expect("open share delete");
    fs::remove_file(&share_path).expect("unlink while handle open");
    let mut read_back = Vec::new();
    opened
        .read_to_end(&mut read_back)
        .expect("finish reading unlinked blob");
    assert_eq!(read_back, b"read-after-unlink-ok");

    read_host.shutdown().await;
    // 6. LocalBlobIngressEndpoint 分配前超限防线（元数据 > 4096 B 拒绝、载荷声明 > 16 MiB 拒绝）。
    let tmp_ing = TempTestDir::new("desk005-ingress-guard");
    let (ing_paths, _) = build_test_paths(&tmp_ing);
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut cfg = HeadlessHostConfig::for_paths(ing_paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);
    let host = HeadlessHost::start(cfg).expect("start ingress guard host");
    let ingress_ep = blob_ingress_endpoint_for_data_dir(&ing_paths.data_dir).expect("ingress ep");

    let maximal = vec![0x5a; 16 * 1024 * 1024];
    let staged = auriga_client::blob_ingress::upload_ephemeral_blob_via_ingress(
        &ingress_ep,
        "limit-0000000001",
        "application/octet-stream",
        &maximal,
        60,
        Duration::from_secs(5),
    )
    .expect("exactly 16 MiB must fit across many pipe windows");
    let file = blob_file_path(&ing_paths.blobs_dir, &staged.blob_id).expect("stored blob");
    assert_eq!(fs::read(file).expect("read staged body"), maximal);
    // 6.1 元数据头超 4096 B -> 直接拒绝，不分配超大缓冲。
    {
        let mut s = LocalOwnerStream::connect(&ingress_ep).expect("connect ingress meta limit");
        let bad_len = 4097_u32.to_be_bytes();
        s.write_all(&bad_len).expect("write bad meta len");
        s.flush().expect("flush");
        let mut rlen_buf = [0_u8; 4];
        s.read_exact(&mut rlen_buf).expect("read meta err len");
        let rlen = usize::try_from(u32::from_be_bytes(rlen_buf)).expect("rlen");
        let mut rbuf = vec![0_u8; rlen];
        s.read_exact(&mut rbuf).expect("read meta err body");
        let resp: Value = serde_json::from_slice(&rbuf).expect("parse resp");
        assert_eq!(resp["ok"].as_bool(), Some(false));
    }

    // 6.2 声明 byteLen > 16 MiB -> 分配前直接拒绝。
    {
        let mut s = LocalOwnerStream::connect(&ingress_ep).expect("connect ingress body limit");
        let meta = serde_json::json!({
            "blobId": "too-large-00000001",
            "mediaType": "application/octet-stream",
            "byteLen": 16 * 1024 * 1024_usize + 1,
            "ttlSeconds": 60,
        });
        let meta_bytes = serde_json::to_vec(&meta).expect("meta");
        let len_be = u32::try_from(meta_bytes.len()).expect("u32").to_be_bytes();
        s.write_all(&len_be).expect("len");
        s.write_all(&meta_bytes).expect("meta");
        s.flush().expect("flush");
        let mut rlen_buf = [0_u8; 4];
        s.read_exact(&mut rlen_buf).expect("read body err len");
        let rlen = usize::try_from(u32::from_be_bytes(rlen_buf)).expect("rlen");
        let mut rbuf = vec![0_u8; rlen];
        s.read_exact(&mut rbuf).expect("read body err body");
        let resp: Value = serde_json::from_slice(&rbuf).expect("parse resp");
        assert_eq!(resp["ok"].as_bool(), Some(false));
    }

    // 6.3 非受托可执行文件连接 LocalBlobIngressEndpoint 必须在读取正文前直接断开拒绝。
    let mock_exe = find_mock_acp_exe();
    let untrusted_name = if cfg!(windows) {
        "untrusted-blob-probe.exe"
    } else {
        "untrusted-blob-probe"
    };
    let untrusted_exe = tmp_ing.path.join(untrusted_name);
    fs::copy(&mock_exe, &untrusted_exe).expect("copy untrusted probe");
    let untrusted_out = Command::new(&untrusted_exe)
        .arg("--role=ipc-workbench-probe")
        .env("AURIGA_PROBE_DATA_DIR", &ing_paths.data_dir)
        .env("AURIGA_PROBE_MODE", "blob_ingress_spoof")
        .output()
        .expect("run untrusted blob probe");
    assert!(
        !untrusted_out.status.success(),
        "未受托进程连接 LocalBlobIngressEndpoint 必须被 TrustGate 拒绝断开"
    );

    // 6.4 受管子进程树连接 LocalBlobIngressEndpoint 同样被 LocalOwnerListener 物理拒绝。
    let mut managed_ing = ManagedProcessSpec::new(&mock_exe);
    managed_ing.args.push("--role=ipc-workbench-probe".into());
    managed_ing.stdout = ProcessStdio::Piped;
    managed_ing.stderr = ProcessStdio::Piped;
    managed_ing.env_overrides.insert(
        "AURIGA_PROBE_DATA_DIR".to_owned(),
        ing_paths.data_dir.display().to_string(),
    );
    managed_ing.env_overrides.insert(
        "AURIGA_PROBE_MODE".to_owned(),
        "blob_ingress_spoof".to_owned(),
    );
    let mut spawned_ing = host
        .process_registry()
        .spawn_captured(&managed_ing)
        .expect("spawn managed blob probe");
    let exit_ing = spawned_ing
        .group
        .wait_timeout(Duration::from_secs(5))
        .expect("wait managed blob probe")
        .expect("managed blob probe must exit");
    assert_ne!(exit_ing, 0, "受管子进程连 Blob 旁路必须被拒绝");
    // 主进程已退出时组登记仍可能在途，停机前归还本测试持有的组与管道。
    drop(spawned_ing);

    // 短请求不能留下部分文件。完整暂存后即使客户端不读取应答，租约仍须生效。
    let send_without_reply = |id: &str, body: &[u8]| {
        let mut stream = LocalOwnerStream::connect(&ingress_ep).expect("raw ingress");
        let mut meta = serde_json::to_vec(&serde_json::json!({
            "blobId":id, "byteLen":4, "mediaType":"application/octet-stream",
            "ownerClientId":"untrusted"
        }))
        .expect("serialize");
        meta.resize(4096, b' ');
        stream
            .write_all(&4096u32.to_be_bytes())
            .expect("metadata length");
        stream.write_all(&meta).expect("padded metadata");
        stream.write_all(body).expect("body");
        stream
    };
    drop(send_without_reply("short-0000000001", b"xy"));
    let unread = send_without_reply("unread-000000001", b"done");
    let stored = blob_file_path(&ing_paths.blobs_dir, "unread-000000001").expect("path");
    let until = Instant::now() + Duration::from_secs(3);
    while fs::read(&stored).as_deref().ok() != Some(b"done".as_slice()) {
        assert!(Instant::now() < until, "unread upload did not finish");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(unread);
    let store = host.transcript_store().expect("store");
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("time");
    store
        .purge_expired_ephemeral_blobs(now + 500_000)
        .expect("before expiry");
    assert!(stored.exists());
    store
        .purge_expired_ephemeral_blobs(now + 610_000)
        .expect("after expiry");
    assert!(!stored.exists());
    assert!(
        !blob_file_path(&ing_paths.blobs_dir, "short-0000000001")
            .expect("path")
            .exists()
    );

    // 6.5 慢速半开连接触发 5s 读超时被服务端断开。
    {
        let mut slow_s = LocalOwnerStream::connect(&ingress_ep).expect("connect slow ingress");
        // 仅发送 4 字节长度头不发送后续元数据，等待服务端 5s 超时断开。
        slow_s
            .write_all(&64_u32.to_be_bytes())
            .expect("write partial hdr");
        slow_s.flush().expect("flush partial hdr");
        let slow_deadline = Instant::now() + Duration::from_secs(8);
        let mut probe_buf = [0_u8; 1];
        loop {
            assert!(
                Instant::now() < slow_deadline,
                "慢速半开旁路连接未在读超时后断开"
            );
            match slow_s.read_with_timeout(&mut probe_buf, Duration::from_millis(250)) {
                Ok(Some(0)) | Err(_) => break,
                Ok(Some(_) | None) => {}
            }
        }
    }

    // 6.6 另一半开旁路连接在宿主五步停机时应立即被取消（远小于 5s 超时），且停机后旁路监听彻底退出并清理 UDS。
    let mut active_half_open =
        LocalOwnerStream::connect(&ingress_ep).expect("connect half-open before shutdown");
    active_half_open
        .write_all(&64_u32.to_be_bytes())
        .expect("write half-open hdr");
    active_half_open.flush().expect("flush half-open hdr");
    tokio::time::sleep(Duration::from_millis(40)).await;

    let shutdown_t0 = Instant::now();
    host.shutdown().await;
    let shutdown_elapsed = shutdown_t0.elapsed();
    assert!(
        shutdown_elapsed < Duration::from_secs(2),
        "宿主停机必须立即中断半开旁路连接线程而非阻塞等待 5s 超时，实测 {shutdown_elapsed:?}"
    );
    drop(active_half_open);
    assert!(
        LocalOwnerStream::try_connect(&ingress_ep).is_err(),
        "宿主停机后 LocalBlobIngressEndpoint 必须关闭"
    );
    #[cfg(unix)]
    assert!(
        !ingress_ep.unix_socket_path().exists(),
        "Unix 短路径旁路 UDS 文件必须在停机后清理"
    );
}

struct RecordingWindowEmitter {
    deliveries: Mutex<BTreeMap<String, Vec<(String, ServerFrame)>>>,
}

impl RecordingWindowEmitter {
    fn new() -> Self {
        let mut deliveries = BTreeMap::new();
        deliveries.insert(MAIN_WINDOW_LABEL.to_owned(), Vec::new());
        deliveries.insert("secondary".to_owned(), Vec::new());
        Self {
            deliveries: Mutex::new(deliveries),
        }
    }

    fn events_for(&self, label: &str) -> Vec<(String, ServerFrame)> {
        self.deliveries
            .lock()
            .expect("lock emitter")
            .get(label)
            .cloned()
            .unwrap_or_default()
    }
}

impl DesktopEventEmitter for RecordingWindowEmitter {
    fn emit_to_window(
        &self,
        label: &str,
        event: &str,
        payload: &ServerFrame,
    ) -> Result<(), String> {
        let mut guard = self.deliveries.lock().expect("lock emitter");
        guard
            .entry(label.to_owned())
            .or_default()
            .push((event.to_owned(), payload.clone()));
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_007_bidirectional_frame_bridge_emitter_isolation_and_raw_blob_ipc() {
    // 1. DesktopEventEmitter 定向主窗口隔离测试（覆盖多类 ServerFrame，非主窗口零广播）。
    let emitter = RecordingWindowEmitter::new();
    let sample_gen = TimelineGeneration::new(1, 1);
    let sample_stamp = TimelineEventStamp::try_new_anchor(
        sample_gen,
        std::num::NonZeroU64::new(1).expect("nonzero"),
    )
    .expect("valid stamp");
    let frames_to_forward = vec![
        ServerFrame::WatchUpdate {
            subscription_id: "w-1".to_owned(),
            revision: 1,
            state: WatchState::HostStatus(HostStatusSnapshot {
                node_id: "node-desk7".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                product_version: PRODUCT_VERSION.to_owned(),
                active_sessions: 1,
                remote_gateway_enabled: false,
                identity_fingerprint: None,
                key_protection: auriga_protocol::KeyProtectionLevel::Unknown,
                trust_tampered_count: 0,
                remote_listen_addr: None,
                remote_tls_spki_fingerprint: None,
                effective_log_level: auriga_protocol::HostLogLevel::Info,
                log_level_elevated: false,
            }),
        },
        ServerFrame::StreamDelta {
            subscription_id: "s-1".to_owned(),
            frame: CursorStreamFrame {
                stream_id: "sess-1".to_owned(),
                stamp: sample_stamp,
                merge_mode: DeltaMergeMode::Append,
                coalesced: false,
                delta: TimelineDelta {
                    display: None,
                    item_key: "msg-1".to_owned(),
                    kind: TimelineItemKind::AssistantMessage,
                    turn_index: 0,
                    is_complete: false,
                    text_delta: Some("hello".to_owned()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            },
        },
        ServerFrame::StreamReset {
            subscription_id: "s-1".to_owned(),
            generation: sample_gen,
        },
        ServerFrame::StreamLagged {
            subscription_id: "s-1".to_owned(),
            notice: StreamLaggedNotice {
                generation: sample_gen,
                watermark_event_seq: 42,
            },
        },
        ServerFrame::SubscriptionRejected {
            subscription_id: "s-bad".to_owned(),
            category: ContractErrorCategory::InvalidRequest,
            message: "session missing".to_owned(),
        },
        ServerFrame::SubscriptionClosed {
            subscription_id: "s-1".to_owned(),
            reason: SubscriptionCloseReason::SessionDeleted,
        },
        ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown,
        },
    ];
    for frame in &frames_to_forward {
        forward_server_frame_to_main(&emitter, frame).expect("forward frame");
    }
    let main_events = emitter.events_for(MAIN_WINDOW_LABEL);
    let secondary_events = emitter.events_for("secondary");
    assert_eq!(main_events.len(), frames_to_forward.len());
    assert!(main_events.iter().all(|(ev, _)| ev == SERVER_FRAME_EVENT));
    assert!(
        secondary_events.is_empty(),
        "非主窗口 secondary 绝不能收到主窗口控制帧事件"
    );

    // 2. 原始字节 IPC 头校验与 16 MiB 上限测试，及 auri_desktop.rs 静态绑定核查。
    let parsed_ok = parse_and_validate_stage_blob_request(
        Some("desk007-blob-000001"),
        Some("text/plain; charset=utf-8"),
        Some("120"),
        1024,
    )
    .expect("valid stage headers");
    assert_eq!(parsed_ok.blob_id, "desk007-blob-000001");
    assert_eq!(parsed_ok.media_type, "text/plain; charset=utf-8");
    assert_eq!(parsed_ok.ttl_seconds, 120);
    let at_limit = parse_and_validate_stage_blob_request(
        Some("desk007-blob-000001"),
        Some("application/octet-stream"),
        None,
        16 * 1024 * 1024,
    )
    .expect("16 MiB 应通过大小校验");
    assert_eq!(at_limit.ttl_seconds, 600);
    assert!(
        parse_and_validate_stage_blob_request(
            Some("desk007-blob-000001"),
            Some("application/octet-stream"),
            None,
            16 * 1024 * 1024 + 1,
        )
        .is_err(),
        "超过 16 MiB 必须被拒绝"
    );
    assert!(
        parse_and_validate_stage_blob_request(Some("../bad"), Some("text/plain"), None, 64)
            .is_err(),
        "非法 blobId 必须被拒绝"
    );
    assert!(
        parse_and_validate_stage_blob_request(None, Some("text/plain"), None, 64).is_err(),
        "缺少 blobId 头必须被拒绝"
    );
    assert!(
        parse_and_validate_stage_blob_request(Some("desk007-blob-000002"), None, None, 64).is_err(),
        "缺少 mediaType 头必须被拒绝"
    );
    assert!(
        parse_and_validate_stage_blob_request(
            Some("desk007-blob-000002"),
            Some("text/plain"),
            Some("0"),
            64,
        )
        .is_err(),
        "非正整数 ttl 必须被拒绝"
    );

    let bin_src = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("bin")
            .join("auri_desktop.rs"),
    )
    .expect("read auri_desktop.rs");
    for marker in [
        "emit_to",
        "tauri::ipc::Request",
        "InvokeBody::Raw",
        "forward_server_frame_to_main",
        "attach_frame_callback_once",
    ] {
        assert!(
            bin_src.contains(marker),
            "auri_desktop.rs 必须绑定 `{marker}`"
        );
    }
    let pipe_src = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("desktop")
            .join("attached_pipe.rs"),
    )
    .expect("read attached_pipe.rs");
    assert!(
        pipe_src.contains("set_server_frame_callback"),
        "attached_pipe.rs 必须在 DesktopClientSlot 中绑定 `set_server_frame_callback`"
    );

    // 3. 真实 AttachedOwnerClient 原子排空切直通、同步/异步分流、完整 Welcome 透传、重复 Hello 拒收与停机 Goodbye。
    let tmp = TempTestDir::new("desk007-bridge");
    let (paths, workspace) = build_test_paths(&tmp);
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);
    let host = HeadlessHost::start(cfg).expect("start host");
    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );

    let client = AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach client");
    let boot = client.bootstrap_state();
    assert!(boot.connected);
    assert_eq!(boot.desktop_product_version, PRODUCT_VERSION);
    assert_eq!(boot.desktop_protocol_version, PROTOCOL_VERSION);
    assert_eq!(boot.protocol_version, PROTOCOL_VERSION);
    assert!(!boot.product_version.is_empty());
    assert_eq!(boot.granted_scope, "local_owner");
    assert_eq!(boot.backing, "attached_owner_pipe");
    assert_eq!(boot.platform, AttachedOwnerClient::current_platform_tag());

    // 先不设回调，订阅 Watch 并等待首批 WatchUpdate 滞留到缓冲区，校验锁内原子排空。
    client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk7-watch-1".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .expect("send watch subscribe");

    let buffer_deadline = Instant::now() + Duration::from_secs(3);
    while client.buffered_inbound_len() == 0 {
        assert!(
            Instant::now() < buffer_deadline,
            "等待早期 WatchUpdate 滞留缓冲超时"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let received: Arc<Mutex<Vec<ServerFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let recv_clone = Arc::clone(&received);
    client.set_server_frame_callback(Arc::new(move |frame| {
        recv_clone.lock().expect("lock received").push(frame);
    }));

    assert_eq!(
        client.buffered_inbound_len(),
        0,
        "set_server_frame_callback 必须在锁内一次性排空历史缓冲帧"
    );
    assert!(
        received.lock().expect("lock received").iter().any(
            |f| matches!(f, ServerFrame::WatchUpdate { subscription_id, .. } if subscription_id == "desk7-watch-1")
        ),
        "锁内原子排空后回调应同步收到滞留的 WatchUpdate"
    );

    // Rust 同步 send_command 走 pending_commands waiter，绝不能进入异步回调。
    let sync_status = client
        .send_command(
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("sync HostStatus");
    assert!(matches!(sync_status, CommandResponse::HostStatus(_)));

    // 通过 send_frame 发起前端异步命令（SessionCreate + CursorStream 订阅 + SessionPrompt）。
    client
        .send_frame(ClientFrame::Command {
            request_id: "desk7-fe-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: workspace.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("desk007-stream".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
        })
        .expect("send async SessionCreate");

    let created_session_id = {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let found = received
                .lock()
                .expect("lock received")
                .iter()
                .find_map(|f| {
                    if let ServerFrame::CommandResult {
                        request_id,
                        outcome:
                            auriga_protocol::CommandOutcome::Ok {
                                response: CommandResponse::SessionCreate(res),
                            },
                    } = f
                        && request_id == "desk7-fe-create"
                    {
                        Some(res.session_id.clone())
                    } else {
                        None
                    }
                });
            if let Some(sid) = found {
                break sid;
            }
            assert!(
                Instant::now() < deadline,
                "等待前端异步 SessionCreate CommandResult 超时"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };

    client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk7-stream-1".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created_session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("send CursorStream subscribe");
    client
        .send_frame(ClientFrame::Command {
            request_id: "desk7-fe-prompt".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: created_session_id.clone(),
                text: "desk007 hello".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
        })
        .expect("send async SessionPrompt");

    let stream_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let has_delta = received
            .lock()
            .expect("lock received")
            .iter()
            .any(|f| matches!(f, ServerFrame::StreamDelta { subscription_id, .. } if subscription_id == "desk7-stream-1"));
        if has_delta {
            break;
        }
        assert!(
            Instant::now() < stream_deadline,
            "未收到前端订阅的 StreamDelta"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 核对同步 send_command 的 requestId（含 "desk-" 前缀）未进入异步回调。
    assert!(
        !received.lock().expect("lock received").iter().any(|f| {
            matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id.starts_with("desk-"))
        }),
        "Rust 同步 waiter 消费的 CommandResult 不得重复下发给异步回调"
    );

    // 3.1 订阅不存在会话应触发 SubscriptionRejected 经异步回调送达；硬删除已订阅会话应触发 SubscriptionClosed。
    client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk7-stream-missing".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: "missing-session-desk007".to_owned(),
                resume_cursor: None,
            },
        })
        .expect("subscribe missing session");
    let rej_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if received.lock().expect("lock received").iter().any(|f| {
            matches!(
                f,
                ServerFrame::SubscriptionRejected { subscription_id, .. }
                    if subscription_id == "desk7-stream-missing"
            )
        }) {
            break;
        }
        assert!(
            Instant::now() < rej_deadline,
            "未收到异步 SubscriptionRejected 回调"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let del_res = client
        .send_command(
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: created_session_id,
                cleanup_worktree: false,
            }),
            Duration::from_secs(5),
        )
        .expect("SessionDeleteHard");
    assert!(matches!(del_res, CommandResponse::SessionDeleteHard(_)));
    let closed_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if received.lock().expect("lock received").iter().any(|f| {
            matches!(
                f,
                ServerFrame::SubscriptionClosed {
                    subscription_id,
                    reason: SubscriptionCloseReason::SessionDeleted
                } if subscription_id == "desk7-stream-1"
            )
        }) {
            break;
        }
        assert!(
            Instant::now() < closed_deadline,
            "硬删除已订阅会话后必须收到异步 SubscriptionClosed(SessionDeleted)"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 3.2 受控本地管道确认 StreamLagged / StreamReset / SubscriptionClosed / Goodbye 均实时走异步回调直通。
    {
        let mock_pipe_root = TempTestDir::new("desk007-pipe-frames");
        let mock_data = mock_pipe_root.sub("data");
        let mock_logs = mock_pipe_root.sub("logs");
        fs::create_dir_all(&mock_data).expect("create mock data");
        fs::create_dir_all(&mock_logs).expect("create mock logs");
        let mock_paths = HostPaths::from_data_dir(&mock_data, &mock_logs).expect("mock paths");
        let mock_ep = LocalOwnerEndpoint::for_data_dir(&mock_paths.data_dir).expect("mock ep");
        let mut listener = LocalOwnerListener::bind(mock_ep, ManagedProcessRegistry::new())
            .expect("bind mock listener");
        let server_thread = std::thread::spawn(move || {
            let (mut stream, _peer) = listener.accept().expect("accept client");
            let hello: ClientFrame = read_frame(&mut stream).expect("read hello");
            assert!(matches!(hello, ClientFrame::Hello { .. }));
            let gen_tok = TimelineGeneration::new(7, 1);
            for frame in [
                ServerFrame::Welcome {
                    welcome: WelcomeFrame {
                        node_id: "node-mock-pipe".to_owned(),
                        protocol_version: PROTOCOL_VERSION,
                        product_version: PRODUCT_VERSION.to_owned(),
                        granted_scope: AccessScope::LocalOwner,
                        accepted_features: vec!["cursor_stream".to_owned()],
                    },
                },
                ServerFrame::StreamReset {
                    subscription_id: "sub-p".to_owned(),
                    generation: gen_tok,
                },
                ServerFrame::StreamLagged {
                    subscription_id: "sub-p".to_owned(),
                    notice: StreamLaggedNotice {
                        generation: gen_tok,
                        watermark_event_seq: 88,
                    },
                },
                ServerFrame::SubscriptionClosed {
                    subscription_id: "sub-p".to_owned(),
                    reason: SubscriptionCloseReason::Lagged,
                },
                ServerFrame::Goodbye {
                    reason: DisconnectReason::HostShutdown,
                },
            ] {
                let bytes = encode_frame_bytes(&frame).expect("encode server frame");
                stream.write_all(&bytes).expect("write server frame");
                stream.flush().expect("flush server frame");
            }
            std::thread::sleep(Duration::from_millis(100));
        });

        let mock_cfg = AttachedClientConfig::for_paths(
            auriga_desktop::DesktopPaths::from_data_dir(&mock_paths.data_dir, &mock_paths.log_dir)
                .expect("desktop roots"),
        );
        let pipe_client =
            AttachedOwnerClient::connect_or_spawn(&mock_cfg, None).expect("connect mock pipe");
        let pipe_received: Arc<Mutex<Vec<ServerFrame>>> = Arc::new(Mutex::new(Vec::new()));
        let pipe_clone = Arc::clone(&pipe_received);
        pipe_client.set_server_frame_callback(Arc::new(move |f| {
            pipe_clone.lock().expect("lock pipe").push(f);
        }));

        let pipe_deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let ready = {
                let guard = pipe_received.lock().expect("lock pipe");
                let has_reset = guard
                    .iter()
                    .any(|f| matches!(f, ServerFrame::StreamReset { .. }));
                let has_lagged = guard
                    .iter()
                    .any(|f| matches!(f, ServerFrame::StreamLagged { .. }));
                let has_closed = guard
                    .iter()
                    .any(|f| matches!(f, ServerFrame::SubscriptionClosed { .. }));
                let has_goodbye = guard
                    .iter()
                    .any(|f| matches!(f, ServerFrame::Goodbye { .. }));
                has_reset && has_lagged && has_closed && has_goodbye
            };
            if ready {
                break;
            }
            assert!(
                Instant::now() < pipe_deadline,
                "未在受控通道中收齐 StreamReset/StreamLagged/SubscriptionClosed/Goodbye"
            );
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        pipe_client.close_client();
        server_thread.join().expect("join mock server");
    }

    // 4. 负向：向已握手的连接重发 Hello，控制面必须回送 Goodbye { Unauthorized } 并断开。
    let dup_client =
        AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach dup client");
    let dup_frames: Arc<Mutex<Vec<ServerFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let dup_clone = Arc::clone(&dup_frames);
    dup_client.set_server_frame_callback(Arc::new(move |f| {
        dup_clone.lock().expect("lock dup").push(f);
    }));
    dup_client
        .send_frame(ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .expect("send duplicate Hello");

    let dup_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if !dup_client.bootstrap_state().connected
            && dup_frames.lock().expect("lock dup").iter().any(|f| {
                matches!(
                    f,
                    ServerFrame::Goodbye {
                        reason: DisconnectReason::Unauthorized
                    }
                )
            })
        {
            break;
        }
        assert!(
            Instant::now() < dup_deadline,
            "重复 Hello 必须触发 Goodbye(Unauthorized) 并断开"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    dup_client.close_client();
    drop(dup_client);

    // 5. 宿主停机：主客户端必须通过回调收到 ServerFrame::Goodbye 且 connected == false。
    host.shutdown().await;
    let shutdown_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if !client.bootstrap_state().connected
            && received
                .lock()
                .expect("lock received")
                .iter()
                .any(|f| matches!(f, ServerFrame::Goodbye { .. }))
        {
            break;
        }
        assert!(
            Instant::now() < shutdown_deadline,
            "宿主停机后主客户端回调必须收到 Goodbye 且 connected 变为 false"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn read_pid_log(path: &Path) -> Vec<u32> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .collect()
}

fn is_os_pid_alive(pid: u32) -> bool {
    live_os_process_ids().is_ok_and(|pids| pids.contains(&pid))
}

async fn assert_all_logged_pids_dead(pid_log: &Path, context: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let alive: Vec<u32> = read_pid_log(pid_log)
            .into_iter()
            .filter(|&pid| is_os_pid_alive(pid))
            .collect();
        if alive.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{context}: 仍有受管子进程存活 PIDs={alive:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_008_attached_pipe_external_ops_close_guard_and_reconnect_e2e() {
    let tmp = TempTestDir::new("desk008-pipe-e2e");
    let (paths, workspace) = build_test_paths(&tmp);
    let acp_pid_log = tmp.sub("desk008-acp.pid");
    let backup_path = tmp.sub("desk008-backup.auribak");
    let self_exe = std::env::current_exe().expect("current test exe");
    let trusted_self = canonicalize_workspace_path(&self_exe).unwrap_or(self_exe);

    let mut env_overrides = BTreeMap::new();
    env_overrides.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        acp_pid_log.display().to_string(),
    );
    env_overrides.insert("AURIGA_MOCK_LOAD_UPDATE_COUNT".to_owned(), "6".to_owned());

    let subscriber = tracing_subscriber::fmt()
        .with_writer(RotatingLogWriter::new(
            RotatingLogConfig::for_dir(&paths.log_dir),
            false,
        ))
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    let _log_guard = tracing::subscriber::set_default(subscriber);

    // 1. 外部原生会话零落库浏览与只读预览，随后停机直查双库确认零新增记录。
    {
        let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
        cfg.keyvault_prefer_hardware = false;
        cfg.harness_registry = mock_harness_registry(env_overrides.clone());
        cfg.trusted_desktop_executables = Some(vec![trusted_self.clone()]);
        let host = HeadlessHost::start(cfg).expect("start host phase A");
        let attach_cfg = AttachedClientConfig::for_paths(
            auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
                .expect("desktop roots"),
        );
        let client =
            AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach phase A");
        let ws_str = workspace.display().to_string();

        let page1 = match client
            .send_command(
                CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    cursor: None,
                }),
                Duration::from_secs(5),
            )
            .expect("external_sessions_list page 1")
        {
            CommandResponse::ExternalSessionsList(res) => res,
            other => panic!("unexpected response: {other:?}"),
        };
        assert_eq!(page1.sessions.len(), 2);
        assert_eq!(page1.next_cursor.as_deref(), Some("ext-page-2"));
        assert!(page1.sessions[0].registered_session_id.is_none());

        let page2 = match client
            .send_command(
                CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                    workspace_path: ws_str.clone(),
                    harness_id: "mock".to_owned(),
                    cursor: page1.next_cursor,
                }),
                Duration::from_secs(5),
            )
            .expect("external_sessions_list page 2")
        {
            CommandResponse::ExternalSessionsList(res) => res,
            other => panic!("unexpected response: {other:?}"),
        };
        assert_eq!(page2.sessions.len(), 1);
        assert_eq!(page2.sessions[0].native_session_id, "ext-nat-3");
        assert!(page2.next_cursor.is_none());

        let preview = match client
            .send_command(
                CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
                    workspace_path: ws_str,
                    harness_id: "mock".to_owned(),
                    native_session_id: "ext-nat-1".to_owned(),
                }),
                Duration::from_secs(5),
            )
            .expect("external_session_preview")
        {
            CommandResponse::ExternalSessionPreview(res) => res,
            other => panic!("unexpected response: {other:?}"),
        };
        assert_eq!(preview.native_session_id, "ext-nat-1");
        assert_eq!(preview.items.len(), 6);
        assert!(
            host.control_store()
                .list_sessions(true)
                .expect("list_sessions")
                .is_empty(),
            "外部只读浏览/预览阶段不得在 control_store 登记会话"
        );

        client.close_client();
        drop(client);
        host.shutdown().await;
    }

    // 停机释放 PRAGMA locking_mode = EXCLUSIVE 独占锁后，直查控制库与快照库均保持零落库。
    {
        let ctrl_ro = Connection::open(&paths.control_db).expect("open control.db");
        for tbl in ["sessions", "workspaces", "command_idempotency"] {
            let cnt: i64 = ctrl_ro
                .query_row(&format!("SELECT COUNT(*) FROM {tbl}"), [], |r| r.get(0))
                .expect("query control table count");
            assert_eq!(cnt, 0, "只读浏览阶段不得写入 control.db 表 {tbl}");
        }
        let ts_ro = Connection::open(&paths.transcript_db).expect("open transcript.db");
        for tbl in [
            "transcript_events",
            "session_subagents",
            "blobs",
            "active_dirty_sessions",
        ] {
            let cnt: i64 = ts_ro
                .query_row(&format!("SELECT COUNT(*) FROM {tbl}"), [], |r| r.get(0))
                .expect("query transcript table count");
            assert_eq!(cnt, 0, "只读浏览阶段不得写入 transcript.db 表 {tbl}");
        }
    }

    // 2. 启动宿主 + DesktopClientSlot：自动登记流式续聊、冷重读、host_doctor、host_backup_create、关窗控制与受控重连。
    let mut cfg_b = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg_b.keyvault_prefer_hardware = false;
    cfg_b.harness_registry = mock_harness_registry(env_overrides.clone());
    cfg_b.trusted_desktop_executables = Some(vec![trusted_self.clone()]);
    let host_b = HeadlessHost::start(cfg_b).expect("start host phase B");

    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let disconnect_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let disc_counter = Arc::clone(&disconnect_count);
    let on_disconnect: auriga_desktop::desktop::attached_pipe::DisconnectCallback =
        Arc::new(move |_reason| {
            disc_counter.fetch_add(1, Ordering::AcqRel);
        });
    let initial_client = Arc::new(
        AttachedOwnerClient::connect_or_spawn(&attach_cfg, Some(Arc::clone(&on_disconnect)))
            .expect("attach phase B"),
    );
    let slot = DesktopClientSlot::new(attach_cfg.clone(), initial_client, Some(on_disconnect));
    let close_ctrl = DesktopCloseController::default();

    let received_frames: Arc<Mutex<Vec<ServerFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let frames_sink = Arc::clone(&received_frames);
    slot.attach_frame_callback_once(Arc::new(move |frame| {
        frames_sink.lock().expect("lock frames").push(frame);
    }));

    // 2.1 external_session_prompt 自动登记并实时收到流式增量至回合终态。
    let ws_str = workspace.display().to_string();
    let ext_prompt = match slot
        .current()
        .send_command(
            CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                native_session_id: "ext-nat-1".to_owned(),
                title: Some("Desktop External Resume".to_owned()),
                text: Some("continue from desktop".to_owned()),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("external_session_prompt")
    {
        CommandResponse::ExternalSessionPrompt(res) => res,
        other => panic!("unexpected response: {other:?}"),
    };
    assert!(ext_prompt.newly_registered);
    assert!(ext_prompt.run_id.is_some());

    slot.current()
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk8-ext-sub".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: ext_prompt.session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe ext session stream");

    let turn_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if received_frames.lock().expect("lock frames").iter().any(|f| {
            matches!(
                f,
                ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } if subscription_id == "desk8-ext-sub" && frame.delta.item_key.ends_with(":turn_end")
            )
        }) {
            break;
        }
        assert!(
            Instant::now() < turn_deadline,
            "external_session_prompt 后应经 ServerFrameCallback 收到回合终态"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 2.2 关停客户端后重新附着，经 session_history_page 核对快照落盘一致。
    let probe_client = AttachedOwnerClient::connect_or_spawn(&attach_cfg, None)
        .expect("attach probe client for snapshot read");
    let history = match probe_client
        .send_command(
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: ext_prompt.session_id.clone(),
                generation: Some(ext_prompt.generation),
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(10),
            }),
            Duration::from_secs(5),
        )
        .expect("session_history_page")
    {
        CommandResponse::SessionHistoryPage(page) => page,
        other => panic!("unexpected response: {other:?}"),
    };
    assert!(
        history
            .items
            .iter()
            .any(|it| it.text.contains("continue from desktop")),
        "持久化历史快照应包含外部续聊用户提示词"
    );
    probe_client.close_client();
    drop(probe_client);

    // 2.3 host_doctor 脱敏检查与 host_backup_create + verify_backup 验包。
    let doctor = match slot
        .current()
        .send_command(
            CommandPayload::HostDoctor(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("host_doctor")
    {
        CommandResponse::HostDoctor(doc) => doc,
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(doctor.os, std::env::consts::OS);
    assert_eq!(doctor.arch, std::env::consts::ARCH);
    assert!(doctor.data_dir_ok);

    let backup_res = match slot
        .current()
        .send_command(
            CommandPayload::HostBackupCreate(HostBackupCreateParams {
                output_path: backup_path.display().to_string(),
            }),
            Duration::from_secs(10),
        )
        .expect("host_backup_create")
    {
        CommandResponse::HostBackupCreate(res) => res,
        other => panic!("unexpected response: {other:?}"),
    };
    assert!(backup_path.is_file());
    let verified = verify_backup(&backup_path).expect("verify_backup must pass");
    assert_eq!(verified.manifest.node_id, backup_res.node_id);
    assert_eq!(
        verified.manifest.control_db_sha256,
        backup_res.control_db_sha256
    );
    assert_eq!(
        verified.manifest.control_schema_version,
        backup_res.control_schema_version
    );

    // 2.4 DesktopCloseController 活跃任务拦截、一次性放行、待决审批拦截与后台存活验证。
    let slow_created = match slot
        .current()
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: ws_str.clone(),
                harness_id: "mock".to_owned(),
                title: Some("desk8-close-guard".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(5),
        )
        .expect("create slow session")
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("unexpected response: {other:?}"),
    };
    slot.current()
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk8-slow-sub".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: slow_created.session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe slow session");
    let _slow_prompt = slot
        .current()
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: slow_created.session_id.clone(),
                text: "[SLOW_CANCEL] close guard test".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("prompt slow session");

    let active_deadline = Instant::now() + Duration::from_secs(5);
    let slow_pid = loop {
        let decision =
            close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400));
        let pids = read_pid_log(&acp_pid_log);
        if let CloseRequestDecision::PreventAndWarn(summary) = decision
            && summary.should_warn
            && summary.active_runs >= 1
            && let Some(&last_pid) = pids.last()
            && is_os_pid_alive(last_pid)
        {
            break last_pid;
        }
        assert!(
            Instant::now() < active_deadline,
            "活跃任务期间 evaluate_close_request 必须返回 PreventAndWarn"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };

    // 确认一次后放行，紧接自动复位继续拦截；断开桌面端后后台 ACP PID 仍存活。
    close_ctrl.arm_allow_close_once();
    assert_eq!(
        close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400)),
        CloseRequestDecision::AllowClose
    );
    assert!(matches!(
        close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400)),
        CloseRequestDecision::PreventAndWarn(s) if s.active_runs >= 1
    ));

    // 关闭当前桌面客户端（绝不发 HostShutdown）并验证后台活跃 ACP 进程持续存活。
    slot.close_current();
    assert!(slot.current().is_disconnected());
    assert_eq!(
        close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400)),
        CloseRequestDecision::AllowClose,
        "客户端已断开时关窗判定必须自动放行不锁死"
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        is_os_pid_alive(slow_pid),
        "关闭桌面端后后台活跃受管 ACP 进程 PID={slow_pid} 必须继续存活"
    );

    // 经 DesktopClientSlot::reconnect() 重新附着同目录仍在运行的宿主并清理活跃任务，再测待决审批拦截。
    let reattached_boot = slot.reconnect().expect("reconnect to live host");
    assert!(reattached_boot.connected);
    slot.current()
        .send_command(
            CommandPayload::SessionCancel(SessionCancelParams {
                session_id: slow_created.session_id.clone(),
            }),
            Duration::from_secs(5),
        )
        .expect("cancel slow session");

    let idle_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400))
            == CloseRequestDecision::AllowClose
        {
            break;
        }
        assert!(
            Instant::now() < idle_deadline,
            "取消活跃任务后关窗守卫应归零"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 触发 [PERM_ASK] 待决权限审批拦截。
    slot.current()
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk8-perm-sub".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: slow_created.session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe perm session");
    let _perm_prompt = slot
        .current()
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: slow_created.session_id.clone(),
                text: "[PERM_ASK] desk8 approval guard".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("prompt perm session");

    let perm_deadline = Instant::now() + Duration::from_secs(5);
    let mut approval_id_found: Option<String> = None;
    loop {
        for frame in received_frames.lock().expect("lock frames").iter() {
            if let ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } = frame
                && subscription_id == "desk8-perm-sub"
                && frame.delta.kind == TimelineItemKind::ApprovalCard
                && let Some(stripped) = frame.delta.item_key.strip_prefix("approval:")
            {
                approval_id_found = Some(stripped.to_owned());
            }
        }
        if let CloseRequestDecision::PreventAndWarn(summary) =
            close_ctrl.evaluate_close_request(&slot.current(), Duration::from_millis(400))
            && summary.pending_approvals >= 1
            && approval_id_found.is_some()
        {
            break;
        }
        assert!(Instant::now() < perm_deadline, "待决审批期间应触发关窗拦截");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    slot.current()
        .send_command(
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: slow_created.session_id,
                approval_id: approval_id_found.expect("approval id"),
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
            Duration::from_secs(5),
        )
        .expect("decide approval");

    // 2.5 停机并重启同目录宿主，验证 DesktopClientSlot::reconnect() 恢复连接且下行回调持续生效。
    host_b.shutdown().await;
    let disc_deadline = Instant::now() + Duration::from_secs(3);
    while disconnect_count.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < disc_deadline, "停机后应收到断连通知");
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert!(slot.current().is_disconnected());

    let mut cfg_c = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg_c.keyvault_prefer_hardware = false;
    cfg_c.harness_registry = mock_harness_registry(env_overrides);
    cfg_c.trusted_desktop_executables = Some(vec![trusted_self]);
    let host_c = HeadlessHost::start(cfg_c).expect("restart host phase C");

    let boot_after = slot
        .reconnect()
        .expect("DesktopClientSlot::reconnect after restart");
    assert!(boot_after.connected);
    assert_eq!(boot_after.granted_scope, "local_owner");

    // 重连后发新指令并订阅流，确认先前一次挂载的 ServerFrameCallback 仍收到异步下行帧。
    let frames_before_reconnect_check = received_frames.lock().expect("lock frames").len();
    slot.current()
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "desk8-post-reconnect-watch".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::HostStatus,
            },
        })
        .expect("subscribe Watch after reconnect");
    let watch_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let has_post_reconnect_watch = received_frames.lock().expect("lock frames")
            [frames_before_reconnect_check..]
            .iter()
            .any(|f| {
                matches!(
                    f,
                    ServerFrame::WatchUpdate {
                        subscription_id,
                        state: WatchState::HostStatus(_),
                        ..
                    } if subscription_id == "desk8-post-reconnect-watch"
                )
            });
        if has_post_reconnect_watch {
            break;
        }
        assert!(
            Instant::now() < watch_deadline,
            "DesktopClientSlot::reconnect() 后必须自动挂载下行回调接收异步帧"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    slot.close_current();
    host_c.shutdown().await;
    assert_all_logged_pids_dead(&acp_pid_log, "desk_008 final cleanup").await;
    assert_dir_zero_secret_occurrences(&paths.log_dir, &["sk-", "Bearer "]);

    // 2.6 host.lock 孤立占位且通道不可达时，reconnect() 必须失败且绝不私自删锁。
    let lock_tmp = TempTestDir::new("desk008-lock-slot");
    let (lock_paths, _) = build_test_paths(&lock_tmp);
    let mut mock_host_cfg = HeadlessHostConfig::for_paths(lock_paths.clone()).expect("host config");
    mock_host_cfg.keyvault_prefer_hardware = false;
    mock_host_cfg.bind_local_ipc = false;
    let lock_ep = LocalOwnerEndpoint::for_data_dir(&lock_paths.data_dir).expect("lock ep");
    let mut fake_listener =
        LocalOwnerListener::bind(lock_ep, ManagedProcessRegistry::new()).expect("bind fake pipe");
    let fake_thread = std::thread::spawn(move || {
        let (mut stream, _peer) = fake_listener.accept().expect("accept initial");
        let _hello: ClientFrame = read_frame(&mut stream).expect("read hello");
        let welcome = ServerFrame::Welcome {
            welcome: WelcomeFrame {
                node_id: "node-lock-test".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                product_version: PRODUCT_VERSION.to_owned(),
                granted_scope: AccessScope::LocalOwner,
                accepted_features: vec!["cursor_stream".to_owned()],
            },
        };
        let bytes = encode_frame_bytes(&welcome).expect("encode welcome");
        stream.write_all(&bytes).expect("write welcome");
        stream.flush().expect("flush welcome");
        std::thread::sleep(Duration::from_millis(80));
    });
    let mut lock_attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&lock_paths.data_dir, &lock_paths.log_dir)
            .expect("desktop roots"),
    );
    lock_attach_cfg.daemon_exe = Some(
        PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"))
            .with_file_name(format!("auri{}", std::env::consts::EXE_SUFFIX)),
    );
    lock_attach_cfg.attach_deadline = Duration::from_millis(450);
    let seed_client = Arc::new(
        AttachedOwnerClient::connect_or_spawn(&lock_attach_cfg, None).expect("connect fake pipe"),
    );
    let lock_slot = DesktopClientSlot::new(lock_attach_cfg, seed_client, None);
    let _ = fake_thread.join();

    // 外部持有 host.lock 且此时无监听端，调用 reconnect() 必须报错且保留 host.lock。
    let held_lock = DirectoryLock::try_acquire(&lock_paths.lock_file, Some("stuck-daemon"))
        .expect("acquire orphan host.lock");
    let lock_err = lock_slot
        .reconnect()
        .expect_err("孤立 host.lock 占位且通道不可达时重连必须返回错误");
    assert!(
        lock_err.contains("host.lock"),
        "错误信息应指出目录锁被占用：{lock_err}"
    );
    assert!(
        lock_paths.lock_file.exists(),
        "重连失败分支严禁私自删除 host.lock"
    );
    drop(held_lock);
}

async fn run_desk_009_real_attached_pipe_e2e(harness_id: &str, env_key: &str, cmd: &str) {
    let prefix = format!("desk009-{harness_id}");
    let tmp = TempTestDir::new(&prefix);
    let (paths, workspace) = build_test_paths(&tmp);
    let self_exe = std::env::current_exe().expect("current test exe");
    let trusted_self = canonicalize_workspace_path(&self_exe).unwrap_or(self_exe);

    let subscriber = tracing_subscriber::fmt()
        .with_writer(RotatingLogWriter::new(
            RotatingLogConfig::for_dir(&paths.log_dir),
            false,
        ))
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _log_guard = tracing::subscriber::set_default(subscriber);

    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = HarnessRegistryConfig::from_lookup(|k| {
        if k == env_key {
            Some(cmd.to_owned())
        } else {
            None
        }
    })
    .expect("driver catalog");
    cfg.trusted_desktop_executables = Some(vec![trusted_self]);
    let host = HeadlessHost::start(cfg)
        .unwrap_or_else(|err| panic!("start HeadlessHost for real {harness_id} failed: {err}"));

    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let client =
        AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach LocalOwner");
    let received: Arc<Mutex<Vec<ServerFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&received);
    client.set_server_frame_callback(Arc::new(move |f| {
        sink.lock().expect("lock received").push(f);
    }));

    let created = match client
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: workspace.display().to_string(),
                harness_id: harness_id.to_owned(),
                title: Some(format!("desk009-real-{harness_id}")),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(10),
        )
        .unwrap_or_else(|err| panic!("create {harness_id} session failed: {err}"))
    {
        CommandResponse::SessionCreate(res) => res,
        other => panic!("unexpected response: {other:?}"),
    };
    let sub_id = format!("desk9-{harness_id}");
    client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: sub_id.clone(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe real stream");
    let _prompt = client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: created.session_id,
                text: "Reply with OK only.".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(10),
        )
        .unwrap_or_else(|err| panic!("prompt {harness_id} failed: {err}"));

    let mut managed_pids: Vec<u32> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut assistant_text = String::new();
    let mut scan_idx = 0_usize;
    loop {
        if let Ok(all_pids) = live_os_process_ids() {
            for pid in all_pids {
                if host.process_registry().is_pid_managed(pid) && !managed_pids.contains(&pid) {
                    managed_pids.push(pid);
                }
            }
        }
        let mut saw_turn_end = false;
        {
            let frames = received.lock().expect("lock received");
            while scan_idx < frames.len() {
                if let ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } = &frames[scan_idx]
                    && subscription_id == &sub_id
                {
                    assert!(
                        !frame.delta.item_key.ends_with(":error"),
                        "真实 {harness_id} 回合返回错误帧: {frame:?}"
                    );
                    if frame.delta.kind == TimelineItemKind::AssistantMessage
                        && let Some(txt) = frame.delta.text_delta.as_deref()
                    {
                        assistant_text.push_str(txt);
                    }
                    if frame.delta.item_key.ends_with(":turn_end") {
                        saw_turn_end = true;
                    }
                }
                scan_idx += 1;
            }
        }
        if saw_turn_end {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "等待真实 {harness_id} 回合结束超时"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert!(
        !assistant_text.trim().is_empty(),
        "真实 {harness_id} 回合结束但未收到任何 AssistantMessage 响应文本"
    );
    assert!(
        !managed_pids.is_empty(),
        "真实 {harness_id} 运行期未观测到任何受管适配器进程 PID"
    );

    client.close_client();
    host.shutdown().await;

    let reap_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let still_alive: Vec<u32> = managed_pids
            .iter()
            .copied()
            .filter(|&pid| is_os_pid_alive(pid))
            .collect();
        if still_alive.is_empty() {
            break;
        }
        assert!(
            Instant::now() < reap_deadline,
            "真实 {harness_id} 宿主停机后仍有受管进程存活 PIDs={still_alive:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let has_non_empty_log = fs::read_dir(&paths.log_dir)
        .expect("read log_dir")
        .flatten()
        .any(|entry| {
            let p = entry.path();
            p.is_file() && p.metadata().is_ok_and(|m| m.len() > 0)
        });
    assert!(
        has_non_empty_log,
        "DESK-009 日志目录 {} 不得为空，必须生成真实日志后再执行脱敏扫描",
        paths.log_dir.display()
    );
    assert_dir_zero_secret_occurrences(&paths.log_dir, &["sk-", "Bearer "]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "DESK-009 L6 真实 Codex 原生桌面附着管道探针：需设置 AURIGA_CODEX_APP_SERVER_CMD 后手工执行"]
async fn desk_009_real_codex_attached_pipe_e2e() {
    let cmd = std::env::var("AURIGA_CODEX_APP_SERVER_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| panic!("未配置 AURIGA_CODEX_APP_SERVER_CMD，拒绝假绿通过"));
    assert!(
        Path::new(cmd.trim()).is_file(),
        "AURIGA_CODEX_APP_SERVER_CMD 必须指向存在的 codex 原生可执行文件: {cmd}"
    );
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map_or_else(
            || panic!("未找到 USERPROFILE/HOME，无法验证 ~/.codex/auth.json"),
            PathBuf::from,
        );
    let auth_path = home.join(".codex").join("auth.json");
    assert!(
        auth_path.is_file(),
        "未发现 {}，拒绝在未鉴权状态下假绿通过",
        auth_path.display()
    );

    run_desk_009_real_attached_pipe_e2e("codex", "AURIGA_CODEX_APP_SERVER_CMD", cmd.trim()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "DESK-009 L6 真实 Pi 桌面附着管道探针：需设置 AURIGA_PI_ACP_CMD 后手工执行"]
async fn desk_009_real_pi_attached_pipe_e2e() {
    let cmd = std::env::var("AURIGA_PI_ACP_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| panic!("未配置 AURIGA_PI_ACP_CMD，拒绝假绿通过"));
    assert!(
        Path::new(cmd.trim()).is_file(),
        "AURIGA_PI_ACP_CMD 必须指向存在的适配器可执行文件: {cmd}"
    );

    run_desk_009_real_attached_pipe_e2e("pi", "AURIGA_PI_ACP_CMD", cmd.trim()).await;
}

#[test]
fn desk_bootstrap_state_separates_desktop_and_local_host_versions() {
    let tmp = TempTestDir::new("desk-bootstrap-versions");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&data_dir).expect("create data_dir");
    fs::create_dir_all(&log_dir).expect("create log_dir");
    let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("build paths");
    let endpoint = LocalOwnerEndpoint::for_data_dir(&paths.data_dir).expect("build endpoint");
    let mut listener =
        LocalOwnerListener::bind(endpoint, ManagedProcessRegistry::new()).expect("bind listener");

    let (close_tx, close_rx) = std::sync::mpsc::channel::<()>();
    let legacy_daemon_version = "0.0.9-legacy-daemon";
    let server_thread = std::thread::spawn(move || {
        let (mut stream, _peer) = listener.accept().expect("accept attached desktop");
        let hello: ClientFrame = read_frame(&mut stream).expect("read Hello");
        assert!(matches!(hello, ClientFrame::Hello { .. }));

        let welcome = ServerFrame::Welcome {
            welcome: WelcomeFrame {
                node_id: "node-legacy-host".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                product_version: legacy_daemon_version.to_owned(),
                granted_scope: AccessScope::LocalOwner,
                accepted_features: vec!["cursor_stream".to_owned()],
            },
        };
        let bytes = encode_frame_bytes(&welcome).expect("encode Welcome");
        stream.write_all(&bytes).expect("write Welcome");
        stream.flush().expect("flush Welcome");

        // 等待主线程完成已连接态断言后再下发 Goodbye 并关闭连接。
        let _ = close_rx.recv_timeout(Duration::from_secs(5));
        let goodbye = ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown,
        };
        let goodbye_bytes = encode_frame_bytes(&goodbye).expect("encode Goodbye");
        let _ = stream.write_all(&goodbye_bytes);
        let _ = stream.flush();
        std::thread::sleep(Duration::from_millis(50));
    });

    let cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let client = AttachedOwnerClient::connect_or_spawn(&cfg, None).expect("connect mock daemon");

    // 1. 已连接态：本机宿主返回不同版本时，桌面壳版本与本机宿主版本必须各自独立准确。
    let boot = client.bootstrap_state();
    assert!(boot.connected);
    assert_eq!(boot.desktop_product_version, PRODUCT_VERSION);
    assert_eq!(boot.desktop_protocol_version, PROTOCOL_VERSION);
    assert_eq!(boot.product_version, legacy_daemon_version);
    assert_eq!(boot.protocol_version, PROTOCOL_VERSION);
    let local = boot
        .local_host
        .as_ref()
        .expect("已连接态必须返回 local_host");
    assert_eq!(local.product_version, legacy_daemon_version);
    assert_eq!(local.protocol_version, PROTOCOL_VERSION);

    let boot_json = serde_json::to_value(&boot).expect("serialize DesktopBootstrapState");
    assert_eq!(boot_json["desktopProductVersion"], PRODUCT_VERSION);
    assert_eq!(boot_json["desktopProtocolVersion"], PROTOCOL_VERSION);
    assert_eq!(boot_json["productVersion"], legacy_daemon_version);
    assert_eq!(boot_json["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(
        boot_json["localHost"]["productVersion"],
        legacy_daemon_version
    );
    assert_eq!(boot_json["localHost"]["protocolVersion"], PROTOCOL_VERSION);

    // 2. 本机宿主断连态：local_host 为 None，但 desktopProductVersion / desktopProtocolVersion 仍准确保留。
    let _ = close_tx.send(());
    let disc_deadline = Instant::now() + Duration::from_secs(3);
    while !client.is_disconnected() {
        assert!(
            Instant::now() < disc_deadline,
            "等待模拟本机宿主断开后客户端标记断连超时"
        );
        std::thread::sleep(Duration::from_millis(15));
    }

    let disc_boot = client.bootstrap_state();
    assert!(!disc_boot.connected);
    assert!(disc_boot.local_host.is_none());
    assert_eq!(disc_boot.desktop_product_version, PRODUCT_VERSION);
    assert_eq!(disc_boot.desktop_protocol_version, PROTOCOL_VERSION);

    let disc_json =
        serde_json::to_value(&disc_boot).expect("serialize disconnected DesktopBootstrapState");
    assert_eq!(disc_json["connected"], false);
    assert_eq!(disc_json["desktopProductVersion"], PRODUCT_VERSION);
    assert_eq!(disc_json["desktopProtocolVersion"], PROTOCOL_VERSION);
    assert!(
        disc_json.get("localHost").is_none(),
        "断连态序列化 JSON 不应包含 localHost: {disc_json}"
    );

    client.close_client();
    server_thread.join().expect("join mock daemon thread");
}
