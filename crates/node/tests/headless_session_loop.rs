//! `auriga-node` M1-3 无头宿主单会话端到端集成验收测试与 Release 基线基准（`DAEM-001`~`DAEM-007`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::control_port::ControlStore;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{
    EffectiveLogLevelSummary, RotatingLogConfig, RotatingLogWriter, init_host_logging,
    redact_sensitive_text,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::sample_process_metrics;
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeltaMergeMode, DisconnectReason, EmptyCommandParams, HelloFrame,
    HostLogLevel, ServerFrame, SessionCancelParams, SessionCreateParams, SessionPromptParams,
    StreamResumeCursor, SubscriptionTarget, TimelineItemKind, WatchState, WatchTopic,
    codec::{read_frame, write_frame},
};
use serde_json::Value;
use tracing_subscriber::fmt::MakeWriter as _;

use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, find_mock_acp_exe,
    mock_harness_registry, observe_acp_and_shutdown,
};

#[path = "headless_session_loop/backpressure.rs"]
mod backpressure;
#[path = "headless_session_loop/dirty_recovery.rs"]
mod dirty_recovery;
#[path = "support/local_pump.rs"]
mod local_pump;

#[path = "headless_session_loop/framing.rs"]
mod framing;
#[cfg(windows)]
#[path = "headless_session_loop/identity.rs"]
mod identity;
#[path = "headless_session_loop/startup.rs"]
mod startup;

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

#[cfg(target_os = "linux")]
#[test]
fn plat_001_linux_xdg_data_and_state_paths() {
    let tmp = TempTestDir::new("plat001-xdg");
    let home = tmp.sub("home");
    let xdg_data = tmp.sub("xdg-data");
    let xdg_state = tmp.sub("xdg-state");
    let fallback_data = home.join(".local/share");
    let fallback_state = home.join(".local/state");
    for (data, state) in [
        (Some(&xdg_data), Some(&xdg_state)),
        (Some(&xdg_data), None),
        (None, Some(&xdg_state)),
        (None, None),
    ] {
        let mut command = Command::new(auri_bin_path());
        command
            .args(["doctor", "--json"])
            .env("HOME", &home)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_STATE_HOME");
        if let Some(data) = data {
            command.env("XDG_DATA_HOME", data);
        }
        if let Some(state) = state {
            command.env("XDG_STATE_HOME", state);
        }
        let output = command.output().expect("auri doctor");
        assert!(
            output.status.success(),
            "doctor must resolve standard Linux directories"
        );
        let report: Value = serde_json::from_slice(&output.stdout).expect("doctor JSON");
        assert_eq!(
            report["dataDir"].as_str().map(Path::new),
            Some(data.unwrap_or(&fallback_data).join("auriga").as_path())
        );
        assert_eq!(
            report["logDir"].as_str().map(Path::new),
            Some(
                state
                    .unwrap_or(&fallback_state)
                    .join("auriga/logs")
                    .as_path()
            )
        );
    }
}

fn start_test_host(
    data_dir: &Path,
    log_dir: &Path,
    env_overrides: BTreeMap<String, String>,
) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(env_overrides);
    cfg.harness_request_timeout = Duration::from_secs(10);
    HeadlessHost::start(cfg).expect("start HeadlessHost")
}

#[test]
fn daem_001_cli_daemon_lifecycle_and_doctor() {
    let tmp = TempTestDir::new("daem001");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let auri = auri_bin_path();

    // 0. 离线基线验证：--help、offline status 拒连、offline doctor --json、未落地应急组与禁止的会话命令
    let out_help = Command::new(&auri).arg("--help").output().expect("help");
    assert!(out_help.status.success());
    let help_str = String::from_utf8_lossy(&out_help.stdout);
    assert!(help_str.contains("--harness"));
    assert!(!help_str.contains("session "));

    let out_offline_status = Command::new(&auri)
        .args(["status", "--data-dir", data_dir.to_string_lossy().as_ref()])
        .output()
        .expect("offline status");
    assert!(
        !out_offline_status.status.success(),
        "离线 status 必须失败退出"
    );

    let out_offline_doc = Command::new(&auri)
        .args([
            "doctor",
            "--json",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("offline doctor");
    assert!(out_offline_doc.status.success());
    let off_doc: Value =
        serde_json::from_slice(&out_offline_doc.stdout).expect("offline doctor JSON");
    assert_eq!(off_doc["lockActive"], Value::Bool(false));

    let out_remote_unimpl = Command::new(&auri)
        .arg("remote")
        .output()
        .expect("unimpl remote");
    assert_eq!(out_remote_unimpl.status.code(), Some(2));
    // device 缺子命令同样返回参数用法错误（退出码 2）
    let out_device_missing_sub = Command::new(&auri)
        .arg("device")
        .output()
        .expect("device missing subcommand");
    assert_eq!(out_device_missing_sub.status.code(), Some(2));
    let out_backup_missing_sub = Command::new(&auri)
        .arg("backup")
        .output()
        .expect("backup missing subcommand");
    assert_eq!(out_backup_missing_sub.status.code(), Some(2));

    // 1. 后台脱离式启动无头守护
    let out_start = Command::new(&auri)
        .args([
            "daemon",
            "start",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .env("AURIGA_TEST_INJECTED_SECRET", "sk-cli-secret-must-not-show")
        .output()
        .expect("run auri daemon start");
    assert!(
        out_start.status.success(),
        "daemon start failed: {}",
        String::from_utf8_lossy(&out_start.stderr)
    );

    // 2. 幂等重跑 daemon start
    let out_idempotent = Command::new(&auri)
        .args([
            "daemon",
            "start",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run idempotent start");
    assert!(out_idempotent.status.success());

    // 3. 锁争用负向验证：直接前景启动同一目录 MUST 立即失败拒启
    let out_conflict = Command::new(&auri)
        .args([
            "daemon",
            "start",
            "--foreground",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run foreground conflict");
    assert!(
        !out_conflict.status.success(),
        "同一目录第二宿主竞争独占锁必须拒启"
    );

    // 4. daemon status / status 查询在线，且外部直连 control.db 写事务必被独占锁拒接
    let out_status = Command::new(&auri)
        .args([
            "daemon",
            "status",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run auri daemon status");
    assert!(out_status.status.success());

    let ext_conn = rusqlite::Connection::open(data_dir.join("control.db")).expect("open ext db");
    let _ = ext_conn.busy_timeout(Duration::from_millis(50));
    assert!(
        ext_conn.execute_batch("BEGIN IMMEDIATE;").is_err(),
        "宿主独占锁定期间外部写事务必须失败"
    );
    drop(ext_conn);

    // 5. doctor --json 冻结 Schema 与无环境泄密验证
    let out_doc = Command::new(&auri)
        .args([
            "doctor",
            "--json",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .env("AURIGA_TEST_INJECTED_SECRET", "sk-cli-secret-must-not-show")
        .output()
        .expect("run auri doctor --json");
    assert!(out_doc.status.success());
    let doc_text = String::from_utf8_lossy(&out_doc.stdout);
    assert!(
        !doc_text.contains("sk-cli-secret-must-not-show"),
        "doctor 输出不得包含环境变量值"
    );
    let doc: Value = serde_json::from_str(&doc_text).expect("valid doctor JSON");
    for key in [
        "os",
        "arch",
        "dataDirOk",
        "dataDir",
        "logDir",
        "lockActive",
        "localEndpoint",
        "pathEntriesCount",
        "keyringAvailable",
        "harnessProbes",
    ] {
        assert!(doc.get(key).is_some(), "doctor JSON 缺少冻结字段 {key}");
    }
    assert_eq!(doc["lockActive"], Value::Bool(true));

    // 6. 禁止暴露会话交互子命令（退出码 2）
    for bad_cmd in ["session", "prompt", "approve"] {
        let out_bad = Command::new(&auri).arg(bad_cmd).output().expect("bad cmd");
        assert_eq!(out_bad.status.code(), Some(2));
    }

    // 7. daemon stop 优雅停机，停机后 status 失败
    let out_stop = Command::new(&auri)
        .args([
            "daemon",
            "stop",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
        ])
        .output()
        .expect("run auri daemon stop");
    assert!(
        out_stop.status.success(),
        "auri daemon stop failed: {}",
        String::from_utf8_lossy(&out_stop.stderr)
    );

    let out_after = Command::new(&auri)
        .args(["status", "--data-dir", data_dir.to_string_lossy().as_ref()])
        .output()
        .expect("status after stop");
    assert!(!out_after.status.success(), "停机后 status 必须不可达");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_002_local_owner_ipc_rejects_workbench_spoof_and_receives_goodbye() {
    let tmp = TempTestDir::new("daem002-ipc-spoof");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");

    let host = start_test_host(&data_dir, &log_dir, BTreeMap::new());
    let endpoint = host.endpoint().clone();
    let ws_str = ws.to_string_lossy().into_owned();

    // 在专用阻塞线程操作同步 LocalOwnerStream，避免阻塞异步任务调度。
    let mut ipc = tokio::task::spawn_blocking(move || {
        // 先模拟一次连接后未发帧立即断开（覆盖 macOS XNU 秒断后内核读取凭据竞态），宿主必须保持监听不断裂。
        let transient = LocalOwnerStream::connect(&endpoint).expect("connect transient probe");
        drop(transient);

        let mut ipc = LocalOwnerStream::connect(&endpoint).expect("connect local owner pipe/uds");

        // 故意自报伪装为 LocalWorkbench：宿主必须忽略高权自报，仅授予 LocalAdmin。
        write_frame(
            &mut ipc,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::LocalWorkbench),
                device_assertion: None,
            },
        )
        .expect("write spoof hello");
        let welcome: ServerFrame = read_frame(&mut ipc).expect("read welcome");
        match welcome {
            ServerFrame::Welcome { welcome } => {
                assert_eq!(
                    welcome.granted_scope,
                    AccessScope::LocalAdmin,
                    "未验证程序的本机通道不得提权为 LocalOwner"
                );
            }
            other => panic!("预期 Welcome，实际={other:?}"),
        }

        // 越权发送 SessionCreate 必须返回 CommandOutcome::Err(Unauthorized) 且不断连。
        write_frame(
            &mut ipc,
            &ClientFrame::Command {
                request_id: "spoof-create".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: ws_str,
                    harness_id: "mock".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            },
        )
        .expect("write spoof create");
        let cmd_res: ServerFrame = read_frame(&mut ipc).expect("read cmd err");
        assert!(matches!(
            cmd_res,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            }
        ));

        // 越权订阅 SessionsSummary 与 CursorStream 均须单订阅拒绝，保持连接存活。
        write_frame(
            &mut ipc,
            &ClientFrame::Subscribe {
                subscription_id: "sub-ws".to_owned(),
                target: SubscriptionTarget::Watch {
                    topic: WatchTopic::SessionsSummary,
                },
            },
        )
        .expect("write sub watch");
        let rej_ws: ServerFrame = read_frame(&mut ipc).expect("read rej_ws");
        assert!(matches!(
            rej_ws,
            ServerFrame::SubscriptionRejected {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));

        write_frame(
            &mut ipc,
            &ClientFrame::Subscribe {
                subscription_id: "sub-cur".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: "any-session".to_owned(),
                    resume_cursor: None,
                },
            },
        )
        .expect("write sub cursor");
        let rej_cur: ServerFrame = read_frame(&mut ipc).expect("read rej_cur");
        assert!(matches!(
            rej_cur,
            ServerFrame::SubscriptionRejected {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
        ipc
    })
    .await
    .expect("ipc client checks");

    // 保持连接活跃执行优雅停机，确认本机通道客户端真实收到 Goodbye(HostShutdown)。
    let read_goodbye_task =
        tokio::task::spawn_blocking(move || read_frame::<LocalOwnerStream, ServerFrame>(&mut ipc));
    host.shutdown().await;
    let goodbye = read_goodbye_task
        .await
        .expect("join read goodbye")
        .expect("read Goodbye frame");
    assert!(matches!(
        goodbye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown
        }
    ));
}

#[tokio::test]
async fn daem_002_in_process_session_loop_cancel_and_clean_resume() {
    let tmp = TempTestDir::new("daem002");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let workspace = tmp.sub("ws");
    let resume_log = tmp.sub("resume.log");
    fs::create_dir_all(&workspace).expect("create ws");

    let mut envs = BTreeMap::new();
    envs.insert(
        "AURIGA_MOCK_RESUME_LOG".to_owned(),
        resume_log.to_string_lossy().into_owned(),
    );

    let host = start_test_host(&data_dir, &log_dir, envs.clone());
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 创建会话
    let created = match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("m1-3-test".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    {
        Ok(CommandResponse::SessionCreate(res)) => res,
        other => panic!("SessionCreate 失败: {other:?}"),
    };
    let sid = created.session_id.clone();
    let gen_before = created.generation;

    // 2. 订阅实时流
    let sub_first = client.subscribe_cursor("sub-1", &sid, None).await;
    assert!(sub_first.is_none(), "新会话无历史滞后时直接挂入实时流");

    // 3. 发送正常提示词并收齐多块流式输出
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "hello streaming".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt ack");

    let mut collected = String::new();
    loop {
        let frame = client
            .next_frame(Duration::from_secs(5))
            .await
            .expect("delta frame");
        if let ServerFrame::StreamDelta { frame: df, .. } = frame {
            assert_eq!(df.stamp.generation(), gen_before);
            if df.delta.item_key.ends_with(":turn_end") {
                break;
            }
            if let Some(txt) = df.delta.text_delta
                && !df.delta.item_key.starts_with("user_")
            {
                collected.push_str(&txt);
            }
        }
    }
    assert!(
        collected.contains("ack:safe-chunk-1 safe-chunk-2"),
        "流式增量聚合缺失，实际={collected}"
    );

    // 验证 native_session_id 已持久化落库
    let row = host
        .control_store()
        .get_session(&sid)
        .expect("get_session")
        .expect("session row");
    let saved_native = row.native_session_id.expect("native_session_id 已持久化");
    assert!(saved_native.starts_with("mock-native-"));

    // 4. 取消流程验证
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "[SLOW_CANCEL] long task".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("slow prompt ack");
    loop {
        if let Some(ServerFrame::StreamDelta { frame: df, .. }) =
            client.next_frame(Duration::from_secs(5)).await
            && df.delta.text_delta.as_deref() == Some("started-work ")
        {
            break;
        }
    }
    let _ = client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid.clone(),
        }))
        .await
        .expect("cancel ack");
    loop {
        if let Some(ServerFrame::StreamDelta { frame: df, .. }) =
            client.next_frame(Duration::from_secs(5)).await
            && df.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }

    // 5. 优雅停机并验证无脏标
    drop(client);
    host.shutdown().await;

    // 6. 重启同一数据目录宿主，验证干净会话保持原代际并通过 session/resume 原生续接
    let host2 = start_test_host(&data_dir, &log_dir, envs);
    let mut client2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let sub2_first = client2.subscribe_cursor("sub-2", &sid, None).await;
    assert!(
        !matches!(sub2_first, Some(ServerFrame::StreamReset { .. })),
        "干净冷会话重启不得触发 StreamReset 换代"
    );

    let _ = client2
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "resumed turn".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("resumed prompt ack");
    let mut gen_after = None;
    loop {
        if let Some(ServerFrame::StreamDelta { frame: df, .. }) =
            client2.next_frame(Duration::from_secs(5)).await
        {
            if gen_after.is_none() {
                gen_after = Some(df.stamp.generation());
            }
            if df.delta.item_key.ends_with(":turn_end") {
                break;
            }
        }
    }
    assert_eq!(
        gen_after,
        Some(gen_before),
        "干净冷会话重启必须保持原时间线代际"
    );
    drop(client2);
    host2.shutdown().await;

    let resumed_text = fs::read_to_string(&resume_log).unwrap_or_default();
    assert!(
        resumed_text.contains(&format!("resume:{saved_native}")),
        "重启后续聊必须通过 ACP session/resume 恢复同一原生 ID，实际={resumed_text}"
    );
}

#[tokio::test]
async fn daem_003_log_rotation_and_zero_secret_leakage() {
    let tmp = TempTestDir::new("daem003");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");

    let forbidden = [
        "sk-secret-tok-99887766",
        "Bearer secret-bearer-445566",
        "eyJhbGciOiJIUzI1NiJ9.payload001.sig002",
        "PROMPT_TOP_SECRET_ALPHA_7788",
    ];

    // 1. 直接验证轮转写入器在极小阈值下触发多文件滚动并全量脱敏
    let cfg = RotatingLogConfig {
        dir: log_dir.clone(),
        file_name: "auriga.log".to_owned(),
        max_file_bytes: 256,
        retention_days: 7,
        max_rotated_files: 6,
    };
    let writer = init_host_logging(cfg.clone(), false, Some("info"));
    let _ = &writer;
    let rot_tester = RotatingLogWriter::new(cfg, false);
    for idx in 0..8 {
        let mut guard = std::io::BufWriter::new(rot_tester.make_writer());
        let line = format!(
            "idx={idx} env=sk-secret-tok-99887766 auth=Bearer secret-bearer-445566 jwt=eyJhbGciOiJIUzI1NiJ9.payload001.sig002\n"
        );
        guard.write_all(line.as_bytes()).expect("write log");
        guard.flush().expect("flush");
    }
    let rotated_count = fs::read_dir(&log_dir)
        .expect("read log_dir")
        .flatten()
        .count();
    assert!(
        rotated_count >= 2,
        "必须触发按字节上限滚动生成至少 2 份日志文件"
    );

    // 2. 启动宿主在真实会话与 doctor 场景传入敏感密钥和含秘文提示词
    let mut env_secrets = BTreeMap::new();
    env_secrets.insert(
        "AURIGA_TEST_OPENAI_KEY".to_owned(),
        "sk-secret-tok-99887766".to_owned(),
    );
    env_secrets.insert(
        "AURIGA_TEST_JWT".to_owned(),
        "eyJhbGciOiJIUzI1NiJ9.payload001.sig002".to_owned(),
    );
    let host = start_test_host(&data_dir, &log_dir, env_secrets);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let created = match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("secret-check".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    {
        Ok(CommandResponse::SessionCreate(res)) => res,
        other => panic!("create failed: {other:?}"),
    };
    let sid = created.session_id;
    let _ = client.subscribe_cursor("sub-sec", &sid, None).await;
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "secret payload PROMPT_TOP_SECRET_ALPHA_7788 with Bearer secret-bearer-445566"
                .to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");
    loop {
        if let Some(ServerFrame::StreamDelta { frame: df, .. }) =
            client.next_frame(Duration::from_secs(5)).await
            && df.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }
    // 触发 doctor 并退出
    let out_doc = Command::new(auri_bin_path())
        .args([
            "doctor",
            "--json",
            "--data-dir",
            data_dir.to_string_lossy().as_ref(),
            "--log-dir",
            log_dir.to_string_lossy().as_ref(),
        ])
        .env("AURIGA_TEST_OPENAI_KEY", "sk-secret-tok-99887766")
        .output()
        .expect("doctor");
    let doc_str = String::from_utf8_lossy(&out_doc.stdout);
    for secret in forbidden {
        assert!(!doc_str.contains(secret), "doctor 输出泄漏 {secret}");
    }

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&log_dir, &forbidden);
}

fn counted_host(tmp: &TempTestDir, counters: &Path) -> HeadlessHost {
    start_test_host(
        &tmp.sub("data"),
        &tmp.sub("logs"),
        BTreeMap::from([
            (
                "AURIGA_MOCK_COUNTERS_FILE".into(),
                counters.to_string_lossy().into_owned(),
            ),
            ("AURIGA_MOCK_COUNT_DISPATCH".into(), "1".into()),
        ]),
    )
}

fn assert_dispatches(path: &Path, prompts: usize, cancels: usize) {
    let events = support::read_mock_counters(path);
    let count = |tag| events.iter().filter(|event| event.as_str() == tag).count();
    assert_eq!(count("wire_new"), 1);
    assert_eq!(count("wire_prompt"), prompts);
    assert_eq!(count("wire_cancel"), cancels);
    assert_eq!(count("session_new"), 1);
    assert_eq!(count("session_prompt"), prompts);
    assert_eq!(count("slow_cancel_received"), cancels);
}

enum StorageEvent {
    End,
    Started,
    Cancelled,
}

async fn await_storage_event(
    client: &mut InProcessProtocolClient,
    sid: &str,
    after: u64,
    expected: StorageEvent,
) -> u64 {
    tokio::time::timeout(Duration::from_secs(8), async {
        let mut seq = after;
        loop {
            let frame = client.recv_frame().await.expect("stream open");
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                assert_eq!(frame.stream_id, sid);
                let next = frame.stamp.event_seq().get();
                assert!(next > seq);
                seq = next;
                let text = frame.delta.text_delta.as_deref();
                if frame.delta.item_key.ends_with(":turn_end") {
                    assert!(frame.delta.is_complete);
                    match expected {
                        StorageEvent::Started => panic!("turn ended before start"),
                        StorageEvent::Cancelled => assert_eq!(text, Some("")),
                        StorageEvent::End => {}
                    }
                    return seq;
                }
                if text == Some("started-work ") {
                    assert!(matches!(expected, StorageEvent::Started));
                    return seq;
                }
            }
        }
    })
    .await
    .expect("ordered event before deadline")
}

async fn storage_prompt(client: &mut InProcessProtocolClient, sid: &str, text: &str) {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.into(),
            text: text.into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .expect("prompt accepted");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nsa_006_snapshot_failure_preserves_create_receipt() {
    let tmp = TempTestDir::new("nsa006");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("workspace");
    let counters = tmp.sub("driver-counts");
    let host = counted_host(&tmp, &counters);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let create = || {
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".into(),
            title: Some("one session".into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        })
    };
    let CommandResponse::SessionCreate(created) = client
        .send_command_with_id("nsa-create", create())
        .await
        .expect("create")
    else {
        panic!("create response")
    };
    let sid = created.session_id;
    let control = host.control_store();
    assert!(control.get_session(&sid).expect("control read").is_some());
    assert!(
        client
            .subscribe_cursor("nsa-sub", &sid, None)
            .await
            .is_none()
    );
    let store = host.transcript_store().expect("real transcript");
    assert!(
        !store
            .recovery_snapshot(&sid)
            .expect("before")
            .watermark
            .is_some_and(|w| w.has_write_gap)
    );
    store.inject_fail_next_write_for_test();
    storage_prompt(&mut client, &sid, "first").await;
    let seq = await_storage_event(&mut client, &sid, 0, StorageEvent::End).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if store
                .recovery_snapshot(&sid)
                .expect("after")
                .watermark
                .is_some_and(|w| w.generation == created.generation && w.has_write_gap)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("failed write must mark the active generation");
    let before = control
        .session_catalog_revision()
        .expect("catalog revision");
    assert_dispatches(&counters, 1, 0);
    let mut other = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(replayed) = other
        .send_command_with_id("nsa-create", create())
        .await
        .expect("replay")
    else {
        panic!("create receipt")
    };
    assert_eq!(replayed.session_id, sid);
    assert_eq!(control.list_sessions(true).expect("sessions").len(), 1);
    assert_eq!(control.session_catalog_revision(), Some(before));
    assert_dispatches(&counters, 1, 0);
    storage_prompt(&mut client, &sid, "second").await;
    await_storage_event(&mut client, &sid, seq, StorageEvent::End).await;
    drop(other);
    drop(client);
    host.shutdown().await;
    assert_dispatches(&counters, 2, 0);
    // 排除只命中原宿主内存缓存的假阳性。
    let restarted = counted_host(&tmp, &counters);
    let mut fresh = InProcessProtocolClient::connect_local_owner(&restarted).await;
    let CommandResponse::SessionCreate(saved) = fresh
        .send_command_with_id("nsa-create", create())
        .await
        .expect("durable receipt")
    else {
        panic!("receipt")
    };
    assert_eq!(saved.session_id, sid);
    assert_eq!(
        restarted
            .control_store()
            .list_sessions(true)
            .expect("catalog")
            .len(),
        1
    );
    drop(fresh);
    restarted.shutdown().await;
    assert_dispatches(&counters, 2, 0);
}

#[tokio::test]
async fn daem_004_transcript_backpressure_and_clean_shutdown_process_reap() {
    // 场景 A：TranscriptStore 阻塞写线程导致队列饱和，实时流依然零卡顿且五步停机正常排空
    {
        // NSA-007 断言失败或超时也必须先解除屏障，再析构宿主。
        struct ResumeWriter<'a>(&'a auriga_transcript_store::TranscriptStore);
        impl Drop for ResumeWriter<'_> {
            fn drop(&mut self) {
                self.0.set_block_writer_for_test(false);
            }
        }

        let tmp = TempTestDir::new("daem004-backpressure");
        let data_dir = tmp.sub("data");
        let log_dir = tmp.sub("logs");
        let ws = tmp.sub("ws");
        fs::create_dir_all(&ws).expect("ws");

        let counters = tmp.sub("driver-counts");
        let host = counted_host(&tmp, &counters);
        let ts = host.transcript_store().expect("transcript_store").clone();
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

        let created = match client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("bp".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
        {
            Ok(CommandResponse::SessionCreate(res)) => res,
            other => panic!("create failed: {other:?}"),
        };
        let sid = created.session_id;
        let _ = client.subscribe_cursor("sub-bp", &sid, None).await;

        // 阻塞后台落盘写线程并瞬间注入超出 1024+2048 容量的突发增量
        ts.set_block_writer_for_test(true);
        let resume = ResumeWriter(&ts);
        let t0 = Instant::now();
        let _ = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "[BURST:3200]".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("burst prompt");

        let mut delta_count = 0usize;
        let last = loop {
            let frame = client
                .next_frame(Duration::from_secs(5))
                .await
                .expect("burst frame");
            if let ServerFrame::StreamDelta { frame: df, .. } = frame {
                delta_count += 1;
                if df.delta.item_key.ends_with(":turn_end") {
                    break df;
                }
            }
        };
        assert!(delta_count >= 10);
        assert!(
            t0.elapsed() < Duration::from_secs(4),
            "实时增量流不应被阻塞的 TranscriptStore 卡住"
        );

        // 在另一个根上探测真实队列拒收，不能由探针制造目标会话的缺口。
        let last_seq = last.stamp.event_seq().get();
        let capacity = auriga_transcript_store::TranscriptStoreConfig::default().queue_capacity;
        // 写线程可能刚从 recv 取走一条，允许额外一次投递。
        let saturated = (1..=capacity + 2).any(|index| {
            let seq =
                std::num::NonZeroU64::new(u64::try_from(index).expect("seq")).expect("nonzero");
            let probe = auriga_transcript_store::TranscriptDeltaEntry {
                root_session_id: "nsa-queue-probe".into(),
                stamp: auriga_protocol::TimelineEventStamp::try_new_anchor(
                    last.stamp.generation(),
                    seq,
                )
                .expect("stamp"),
                merge_mode: last.merge_mode,
                delta: last.delta.clone(),
            };
            ts.append_delta(probe).expect("probe")
                == auriga_transcript_store::WriteAcceptance::DroppedWithWriteGap
        });
        assert!(saturated, "writer queue must reject before cancel");
        storage_prompt(&mut client, &sid, "[SLOW_CANCEL] busy writer").await;
        let started = await_storage_event(&mut client, &sid, last_seq, StorageEvent::Started).await;
        // 受控驱动自然结束需 10 秒，取消必须先完成。
        tokio::time::timeout(Duration::from_secs(5), async {
            client
                .send_command(CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: sid.clone(),
                }))
                .await
                .expect("cancel before releasing writer");
            await_storage_event(&mut client, &sid, started, StorageEvent::Cancelled).await;
        })
        .await
        .expect("cancel must precede natural completion");
        drop(resume);
        // 在宿主停机前显式卸载会话，真实验证运行期 FlushClean 未被满队丢弃并保留 has_write_gap == true。
        host.app().unload_session(&sid).await;
        let check_deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(snap) = ts.recovery_snapshot(&sid)
                && !snap.is_dirty
                && snap.watermark.is_some_and(|wm| wm.has_write_gap)
            {
                break;
            }
            assert!(
                Instant::now() < check_deadline,
                "运行期 unload_session 后必须排空清脏并保留 has_write_gap=true"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        drop(client);
        host.shutdown().await;
        assert_dispatches(&counters, 2, 1);

        let paths = HostPaths::from_data_dir(&data_dir, &log_dir).expect("paths");
        let ts_check = auriga_transcript_store::TranscriptStore::open(
            &paths.transcript_db,
            &paths.blobs_dir,
            auriga_transcript_store::TranscriptStoreConfig::default(),
        )
        .expect("reopen ts");
        let snap = ts_check.recovery_snapshot(&sid).expect("snap");
        assert!(!snap.is_dirty, "五步停机后 active_dirty_sessions 必须清空");
        assert!(
            snap.watermark.is_some_and(|wm| wm.has_write_gap),
            "队列饱和降级后重启必须保留 has_write_gap=true"
        );
        let _ = ts_check.shutdown();
    }

    // 场景 B：挂起并派生孙进程的会话在五步停机时 <= 10s 内整树回收归零
    {
        let tmp = TempTestDir::new("daem004-reap");
        let data_dir = tmp.sub("data");
        let log_dir = tmp.sub("logs");
        let ws = tmp.sub("ws");
        let gc_lock = tmp.sub("grandchild.lock");
        let gc_pid_file = tmp.sub("grandchild.pid");
        fs::create_dir_all(&ws).expect("ws");

        let mut envs = BTreeMap::new();
        envs.insert(
            "AURIGA_GRANDCHILD_LOCK_PATH".to_owned(),
            gc_lock.to_string_lossy().into_owned(),
        );
        envs.insert(
            "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
            gc_pid_file.to_string_lossy().into_owned(),
        );
        let host = start_test_host(&data_dir, &log_dir, envs);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

        let created = match client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("reap".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
        {
            Ok(CommandResponse::SessionCreate(res)) => res,
            other => panic!("create failed: {other:?}"),
        };
        let sid = created.session_id;
        let _ = client.subscribe_cursor("sub-reap", &sid, None).await;
        let _ = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: "[HANG_GRANDCHILD]".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("hang prompt");

        // 等待孙进程先写就绪 PID 文件（其内部已成功持有 grandchild.lock），避免主线程高频 try_acquire 自抢占。
        let deadline = Instant::now() + Duration::from_secs(5);
        while !std::fs::read_to_string(&gc_pid_file).is_ok_and(|s| !s.trim().is_empty()) {
            assert!(Instant::now() < deadline, "等待孙进程持有文件锁超时");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(
            DirectoryLock::try_acquire(&gc_lock, None).is_err(),
            "孙进程就绪后应持续持有 grandchild.lock"
        );

        let stop_t0 = Instant::now();
        drop(client);
        host.shutdown().await;
        let elapsed = stop_t0.elapsed();
        assert!(
            elapsed <= Duration::from_secs(10),
            "挂起受管进程树停机回收超过 10s 上限：{elapsed:?}"
        );
        assert!(
            DirectoryLock::try_acquire(&gc_lock, None).is_ok(),
            "五步停机后孙进程未彻底终止归零，仍占用独占锁"
        );
    }
}

#[tokio::test]
async fn daem_005_hard_kill_dirty_recovery_and_deep_path() {
    let tmp = TempTestDir::new("daem005");
    // 构造超过 120 字节的深层数据目录路径
    let deep_seg = "deep_nested_segment_0123456789_abcdef_0123456789_abcdef";
    let data_dir = tmp
        .path
        .join(deep_seg)
        .join(deep_seg)
        .join("auriga_node_data_dir_exceeding_120_bytes");
    assert!(
        data_dir.to_string_lossy().len() > 120,
        "深层测试路径必须 > 120 字节"
    );
    run_dirty_recovery(&tmp, data_dir, "--role=crash-worker").await;
}

#[cfg(windows)]
#[path = "support/windows_paths.rs"]
mod windows_paths;

// 单列数据与工作区本来就分开的用户场景，不能代替原例同一长根兼作工作区。
#[cfg(windows)]
#[tokio::test]
async fn npkg_005_recovery_with_distinct_workspace() {
    let samples = windows_paths::TestRoot::new();
    for target in [264, 282, 1060, 1120, 480] {
        let tmp = TempTestDir::new("separate");
        let data = samples.sample(target, target == 480);
        eprintln!(
            "NPKG-005 distinct_workspace=true target={target} observed={:?}",
            windows_paths::lengths(&data)
        );
        run_dirty_recovery(&tmp, data, "--role=crash-store-worker").await;
    }
}

async fn run_dirty_recovery(tmp: &TempTestDir, data_dir: PathBuf, role: &str) {
    let log_dir = data_dir.join("logs");
    let signal_file = tmp.sub("ready.sig");
    let ids_out = tmp.sub("ids.txt");
    let mock_exe = find_mock_acp_exe();

    // 1. 拉起测试自举强杀工作子进程
    let mut worker = BaselineDaemon(
        Command::new(&mock_exe)
            .arg(role)
            .env("AURIGA_CRASH_DATA_DIR", &data_dir)
            .env("AURIGA_CRASH_MOCK_EXE", &mock_exe)
            .env("AURIGA_CRASH_SIGNAL_FILE", &signal_file)
            .env("AURIGA_CRASH_IDS_OUT", &ids_out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if cfg!(windows) && role == "--role=crash-worker" {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .spawn()
            .expect("spawn crash-worker"),
    );
    let start = Instant::now();
    while !signal_file.exists() {
        if let Some(exit) = worker.0.try_wait().expect("worker status") {
            #[cfg(windows)]
            dirty_recovery::check_cwd(&mock_exe, &data_dir, &tmp.path);
            panic!("crash-worker 在就绪前退出 {exit}");
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "等待 crash-worker 就绪超时"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    let ready = start.elapsed();
    assert!(ready < Duration::from_secs(10));
    assert_eq!(fs::read(&signal_file).expect("read signal"), b"READY");
    let before = dirty_recovery::status(&data_dir).await;
    let launched = dirty_recovery::active_launches(&ids_out);
    let ids_raw = fs::read_to_string(&ids_out).expect("read ids");
    let mut lines = ids_raw.lines();
    let sid_a = lines.next().expect("sid_a").to_owned();
    let sid_b = lines.next().expect("sid_b").to_owned();
    assert!(lines.next().is_none() && sid_a != sid_b);
    eprintln!(
        "DAEM-005 root_bytes={} ready_ms={} lock=held status=received protection={:?}",
        data_dir.as_os_str().len(),
        ready.as_millis(),
        before.key_protection
    );
    worker.0.kill().expect("kill crash-worker");
    assert!(!worker.0.wait().expect("reap worker").success());
    dirty_recovery::confirm_reaped(&launched);
    drop(
        DirectoryLock::try_acquire(&data_dir.join("host.lock"), None)
            .expect("released after crash"),
    );

    // 2. 与工作进程实际看到的水位对照，不能通过读写打开清除脏标。
    let [a, b] = dirty_recovery::read_points(&data_dir, &ids_out, [&sid_a, &sid_b]);
    let (old_gen_a, old_gen_b, old_seq_b) = (a.generation, b.generation, b.last_event_seq);
    eprintln!(
        "DAEM-005 reaped=true lock=reacquired dirty=A a_seq={} b_seq={} persisted=matched",
        a.last_event_seq, old_seq_b
    );

    // 3. 重新走正式管理通道，核实同一身份、版本和保护策略。
    let host = start_test_host(&data_dir, &log_dir, BTreeMap::new());
    let after = dirty_recovery::status(&data_dir).await;
    assert!(
        startup::same_identity(&before, &after),
        "崩溃恢复后身份或密钥保护改变"
    );

    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let sub_a_start = Instant::now();
    let frame_a = client
        .subscribe_cursor_expect_frame("sub-a", &sid_a, Some(a), Duration::from_secs(10))
        .await;
    let a_reset_ms = sub_a_start.elapsed().as_millis();
    let new_gen_a = match frame_a {
        ServerFrame::StreamReset {
            subscription_id,
            generation,
            ..
        } if subscription_id == "sub-a" => generation,
        other => panic!("脏会话 A 带着旧代际游标订阅必须下发 StreamReset，实际={other:?}"),
    };
    assert_ne!(new_gen_a, old_gen_a, "脏会话 A 必须强制分配全新代际");

    let sub_b_start = Instant::now();
    let frame_b = client
        .subscribe_cursor_confirmed("sub-b", &sid_b, Some(b))
        .await;
    let b_confirm_ms = sub_b_start.elapsed().as_millis();
    assert!(
        frame_b.is_none(),
        "干净冷会话 B 带着匹配旧代际与精确水位续订不得触发换代或滞后，实际={frame_b:?}"
    );
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b,
            text: "confirm clean generation".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt b");
    let mut last = old_seq_b;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
            .expect("等待干净会话 B 增量帧超时");
        match frame {
            ServerFrame::StreamDelta {
                subscription_id,
                frame: df,
            } if subscription_id == "sub-b" => {
                assert!(df.stamp.generation() == old_gen_b, "干净会话 B 不得换代");
                let seq = df.stamp.event_seq().get();
                assert!(seq > last, "B 必须从实际水位之后顺序续接");
                last = seq;
                if df.delta.item_key.ends_with(":turn_end") {
                    break;
                }
            }
            ServerFrame::StreamReset { .. }
            | ServerFrame::StreamLagged { .. }
            | ServerFrame::SubscriptionRejected { .. } => panic!("恢复订阅异常重置、滞后或拒绝"),
            _ => {}
        }
    }
    drop(client);
    host.shutdown().await;
    let _released = DirectoryLock::try_acquire(&data_dir.join("host.lock"), None)
        .expect("release after shutdown");
    eprintln!(
        "DAEM-005 status=matched a=reset b=same-generation a_reset_ms={a_reset_ms} b_confirm_ms={b_confirm_ms} terminal_seq={last} shutdown=released"
    );
}

#[test]
fn daem_005_unauthorized_subscribe_never_drops_valid_connection() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("rt");
    rt.block_on(async {
        let tmp = TempTestDir::new("daem005-neg");
        let host = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), BTreeMap::new());
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let first = client
            .subscribe_cursor_expect_frame("bad", "nonexistent-sid", None, Duration::from_secs(5))
            .await;
        assert!(matches!(
            first,
            ServerFrame::SubscriptionRejected {
                ref subscription_id,
                category: ContractErrorCategory::InvalidRequest,
                ..
            } if subscription_id == "bad"
        ));
        drop(client);
        host.shutdown().await;
    });
}

#[tokio::test]
async fn r2_subscribe_cursor_delayed_first_frame_silent_and_bypass_frames() {
    use std::sync::{Arc, Mutex};

    struct DelayedAnchorRead {
        target_sids: Vec<String>,
        delay: Duration,
        hits: Arc<Mutex<Vec<String>>>,
        inner: auriga_node::test_support::HostSnapshotReadAdapter,
    }

    impl auriga_node::test_support::snapshot::SnapshotReadSource for DelayedAnchorRead {
        fn query_history_page(
            &self,
            root_session_id: &str,
            generation: Option<auriga_protocol::TimelineGeneration>,
            subagent_session_id: Option<&str>,
            direction: auriga_protocol::TurnPageDirectionWire,
            cursor_turn: Option<u32>,
            turns_per_page: u16,
        ) -> Result<auriga_protocol::SessionHistoryPageResult, ContractErrorCategory> {
            self.inner.query_history_page(
                root_session_id,
                generation,
                subagent_session_id,
                direction,
                cursor_turn,
                turns_per_page,
            )
        }

        fn list_subagents(
            &self,
            root_session_id: &str,
            generation: Option<auriga_protocol::TimelineGeneration>,
            parent_session_id: Option<&str>,
        ) -> Result<auriga_protocol::SessionSubagentsListResult, ContractErrorCategory> {
            self.inner
                .list_subagents(root_session_id, generation, parent_session_id)
        }

        fn list_turn_anchors(
            &self,
            root_session_id: &str,
            generation: auriga_protocol::TimelineGeneration,
        ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
            if self.target_sids.iter().any(|s| s == root_session_id) {
                // 显式注入 160ms 冷恢复延迟（> 原 80ms 订阅等待窗口），验证确定性等待不脆断。
                std::thread::sleep(self.delay);
                self.hits.lock().unwrap().push(root_session_id.to_owned());
            }
            self.inner.list_turn_anchors(root_session_id, generation)
        }
    }

    async fn create_and_finish_turn(
        client: &mut InProcessProtocolClient,
        ws: &Path,
        title: &'static str,
        sub_id: &'static str,
    ) -> (String, StreamResumeCursor) {
        let created = match client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some(title.to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: BTreeMap::new(),
            }))
            .await
        {
            Ok(CommandResponse::SessionCreate(res)) => res,
            other => panic!("create {title} failed: {other:?}"),
        };
        let sid = created.session_id;
        assert!(
            client
                .subscribe_cursor_confirmed(sub_id, &sid, None)
                .await
                .is_none()
        );
        let _ = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: format!("seed {title}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
            .expect("seed prompt");
        let dl = Instant::now() + Duration::from_secs(5);
        let cursor = loop {
            let frame = client
                .next_frame(dl.saturating_duration_since(Instant::now()))
                .await
                .expect("seed turn frame timeout");
            if let ServerFrame::StreamDelta {
                subscription_id,
                frame: df,
            } = frame
                && subscription_id == sub_id
                && df.delta.item_key.ends_with(":turn_end")
            {
                break StreamResumeCursor {
                    generation: df.stamp.generation(),
                    last_event_seq: df.stamp.event_seq().get(),
                };
            }
        };
        (sid, cursor)
    }

    let tmp = TempTestDir::new("r2-delayed-sub");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&ws).expect("create ws");
    let host = start_test_host(&data_dir, &log_dir, BTreeMap::new());
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let (sid_a, cursor_a) = create_and_finish_turn(&mut client, &ws, "r2-reset", "seed-a").await;
    let (sid_b, cursor_b) = create_and_finish_turn(&mut client, &ws, "r2-silent", "seed-b").await;
    assert_ne!(cursor_a.generation, cursor_b.generation);

    // 卸载两个会话使其回落到冷态，并等待展示队列落盘清脏。
    host.app().unload_session(&sid_a).await;
    host.app().unload_session(&sid_b).await;
    assert!(
        host.wait_for_snapshot_writer(Duration::from_secs(5)),
        "展示队列应完成落盘"
    );

    // 注入 160ms 冷恢复延迟（严格超过原 80ms 观察窗）。
    let hits = Arc::new(Mutex::new(Vec::new()));
    let inner = auriga_node::test_support::HostSnapshotReadAdapter::new(Arc::clone(
        host.transcript_store().expect("transcript store"),
    ));
    host.app()
        .session_hub()
        .set_snapshot_read(Arc::new(DelayedAnchorRead {
            target_sids: vec![sid_a.clone(), sid_b.clone()],
            delay: Duration::from_millis(160),
            hits: Arc::clone(&hits),
            inner,
        }));

    drop(client);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 预期首帧（延迟 > 80ms）+ 旁路帧保留：先发起不立即消费的旁路 Watch，再以错代际游标订阅 sid_a。
    client
        .send_raw(ClientFrame::Subscribe {
            subscription_id: "bypass-1".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::HostStatus,
            },
        })
        .await;
    let stale_cursor_a = StreamResumeCursor {
        generation: cursor_b.generation,
        last_event_seq: 1,
    };
    let t_reset = Instant::now();
    let first_a = client
        .subscribe_cursor_expect_frame(
            "sub-delayed-a",
            &sid_a,
            Some(stale_cursor_a),
            Duration::from_secs(5),
        )
        .await;
    let reset_elapsed = t_reset.elapsed();
    assert!(
        matches!(
            first_a,
            ServerFrame::StreamReset {
                ref subscription_id,
                ..
            } if subscription_id == "sub-delayed-a"
        ),
        "延迟冷恢复必须确定性等到 StreamReset，实际={first_a:?}"
    );
    assert!(
        reset_elapsed >= Duration::from_millis(140),
        "必须真实跨过原 80ms 窗口（实测={reset_elapsed:?}）"
    );
    let preserved_bypass_1 = client
        .next_frame(Duration::from_secs(2))
        .await
        .expect("旁路帧 bypass-1 不得丢失");
    assert!(
        matches!(
            preserved_bypass_1,
            ServerFrame::WatchUpdate {
                ref subscription_id,
                ..
            } if subscription_id == "bypass-1"
        ),
        "旁路帧顺序与标识必须保留，实际={preserved_bypass_1:?}"
    );
    // 退订阶段 1 旁路 Watch，避免冷恢复变更 active_sessions 后继续向 bypass-1 推送新 revision 干扰阶段 2 断言。
    client
        .send_raw(ClientFrame::Unsubscribe {
            subscription_id: "bypass-1".to_owned(),
        })
        .await;
    let unsub_dl = Instant::now() + Duration::from_secs(2);
    loop {
        let frame = client
            .next_frame(unsub_dl.saturating_duration_since(Instant::now()))
            .await
            .expect("等待退订 bypass-1 超时");
        if matches!(
            frame,
            ServerFrame::SubscriptionClosed {
                ref subscription_id,
                ..
            } if subscription_id == "bypass-1"
        ) {
            break;
        }
    }

    // 2. 正常静默订阅（延迟 > 80ms）+ 旁路帧保留：携带精确游标续订 sid_b，返回 None 且随后可正常接收增量。
    client
        .send_raw(ClientFrame::Subscribe {
            subscription_id: "bypass-2".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::HostStatus,
            },
        })
        .await;
    let t_silent = Instant::now();
    let silent_b = client
        .subscribe_cursor_confirmed("sub-delayed-b", &sid_b, Some(cursor_b))
        .await;
    let silent_elapsed = t_silent.elapsed();
    assert!(
        silent_b.is_none(),
        "干净冷会话携带精确游标在慢恢复下仍应静默确认，实际={silent_b:?}"
    );
    assert!(
        silent_elapsed >= Duration::from_millis(140),
        "静默确认必须等待慢冷恢复完全受理（实测={silent_elapsed:?}）"
    );
    let preserved_bypass_2 = client
        .next_frame(Duration::from_secs(2))
        .await
        .expect("旁路帧 bypass-2 不得丢失");
    assert!(
        matches!(
            preserved_bypass_2,
            ServerFrame::WatchUpdate {
                ref subscription_id,
                ..
            } if subscription_id == "bypass-2"
        ),
        "静默确认期间到达的旁路帧必须保留，实际={preserved_bypass_2:?}"
    );

    // 验证静默确认后立即发新 prompt 可从 sub-delayed-b 收到同代际顺序增量。
    let _ = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_b.clone(),
            text: "post-silent-turn".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .expect("post silent prompt");
    let dl = Instant::now() + Duration::from_secs(5);
    let mut delta_count = 0usize;
    loop {
        let frame = client
            .next_frame(dl.saturating_duration_since(Instant::now()))
            .await
            .expect("post silent delta timeout");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame: df,
        } = frame
            && subscription_id == "sub-delayed-b"
        {
            assert_eq!(df.stamp.generation(), cursor_b.generation);
            assert!(df.stamp.event_seq().get() > cursor_b.last_event_seq);
            delta_count += 1;
            if df.delta.item_key.ends_with(":turn_end") {
                break;
            }
        }
    }
    assert!(delta_count > 0);
    let hit_list = hits.lock().unwrap().clone();
    assert!(hit_list.contains(&sid_a) && hit_list.contains(&sid_b));
    eprintln!(
        "R2_REGRESSION reset_ms={} silent_ms={} bypass_preserved=2 hits={}",
        reset_elapsed.as_millis(),
        silent_elapsed.as_millis(),
        hit_list.len()
    );
    drop(client);
    host.shutdown().await;
}

struct BaselineDaemon(Child);

impl Drop for BaselineDaemon {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn daem_006_cold_start_and_stop_samples() {
    let mut startup_ms = Vec::new();
    let mut clean_stop_ms = Vec::new();
    let auri = auri_bin_path();

    // 预热一轮独立启停以消除 CI 刚编译完成后的首次冷页/动态库验签抖动，不计入正式采样。
    {
        let warmup_tmp = TempTestDir::new("daem006-warmup");
        let warmup_data = warmup_tmp.sub("data");
        let warmup_endpoint =
            LocalOwnerEndpoint::for_data_dir(&warmup_data).expect("warmup IPC endpoint");
        let warmup_start = Instant::now();
        let mut warmup_daemon = BaselineDaemon(
            Command::new(&auri)
                .args(["daemon", "start", "--foreground", "--data-dir"])
                .arg(&warmup_data)
                .arg("--log-dir")
                .arg(warmup_tmp.sub("logs"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn warmup daemon"),
        );
        while !matches!(
            execute_local_admin_rpc(
                &warmup_endpoint,
                CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
                Duration::from_millis(100),
            ),
            Ok(CommandResponse::HostStatus(_))
        ) {
            assert!(
                warmup_start.elapsed() < Duration::from_secs(5),
                "warmup probe timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            Command::new(&auri)
                .args(["stop", "--data-dir"])
                .arg(&warmup_data)
                .stdout(Stdio::null())
                .status()
                .expect("stop warmup daemon")
                .success()
        );
        let warmup_stop = Instant::now();
        while warmup_daemon
            .0
            .try_wait()
            .expect("wait for warmup daemon")
            .is_none()
        {
            assert!(
                warmup_stop.elapsed() < Duration::from_secs(5),
                "warmup daemon did not exit"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let _lock = DirectoryLock::try_acquire(&warmup_data.join("host.lock"), None)
            .expect("warmup daemon released host.lock");
    }

    for round in 0..5 {
        let tmp = TempTestDir::new("daem006-daemon");
        let data = tmp.sub("data");
        let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("baseline IPC endpoint");
        let start = Instant::now();
        let mut daemon = BaselineDaemon(
            Command::new(&auri)
                .args(["daemon", "start", "--foreground", "--data-dir"])
                .arg(&data)
                .arg("--log-dir")
                .arg(tmp.sub("logs"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn foreground daemon"),
        );
        let protection = loop {
            if let Ok(CommandResponse::HostStatus(status)) = execute_local_admin_rpc(
                &endpoint,
                CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
                Duration::from_millis(100),
            ) {
                break status.key_protection;
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "startup probe timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        startup_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        println!("DAEM-006 round={round} protection={protection:?}");
        assert_ne!(protection, auriga_protocol::KeyProtectionLevel::Unknown);
        if round == 0 {
            daem_006_sample_idle(daemon.0.id());
        }

        let stop = Instant::now();
        assert!(
            Command::new(&auri)
                .args(["stop", "--data-dir"])
                .arg(&data)
                .stdout(Stdio::null())
                .status()
                .expect("stop daemon")
                .success()
        );
        while daemon.0.try_wait().expect("wait for daemon").is_none() {
            assert!(
                stop.elapsed() < Duration::from_secs(5),
                "daemon did not exit"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let _lock = DirectoryLock::try_acquire(&data.join("host.lock"), None)
            .expect("daemon released host.lock");
        clean_stop_ms.push(stop.elapsed().as_secs_f64() * 1000.0);
    }
    println!("DAEM-006 startup_ms={startup_ms:?} clean_stop_ms={clean_stop_ms:?}");
    assert!(startup_ms.iter().all(|&ms| ms <= 500.0));
    assert!(clean_stop_ms.iter().all(|&ms| ms <= 5000.0));
}

fn daem_006_sample_idle(pid: u32) {
    std::thread::sleep(Duration::from_secs(3));
    let start = Instant::now();
    let first = sample_process_metrics(pid).expect("idle sample 1");
    std::thread::sleep(Duration::from_millis(2500));
    let middle = sample_process_metrics(pid).expect("idle sample 2");
    std::thread::sleep(Duration::from_millis(2500));
    let last = sample_process_metrics(pid).expect("idle sample 3");
    let rss = [first.rss_bytes, middle.rss_bytes, last.rss_bytes];
    let cpu = 100.0 * last.cpu_time.saturating_sub(first.cpu_time).as_secs_f64()
        / start.elapsed().as_secs_f64();
    println!("DAEM-006 idle_rss_bytes={rss:?} idle_cpu_pct={cpu:.3}");
    assert!(rss.iter().all(|&bytes| bytes <= 50_000_000));
    assert!(cpu < 1.0);
}

async fn daem_006_stream_samples(client: &mut InProcessProtocolClient, session_id: &str) {
    const SAMPLE_COUNT: usize = 110;
    let mut samples = Vec::with_capacity(SAMPLE_COUNT);
    for seq in 0..SAMPLE_COUNT {
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: session_id.to_owned(),
                text: format!("[MEASURE_CHUNK]{seq}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("start measured prompt");
        let prefix = format!("measure:{seq}:");
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = client
                    .recv_frame()
                    .await
                    .expect("measured update or terminal");
                let received = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock");
                let ServerFrame::StreamDelta { frame, .. } = frame else {
                    continue;
                };
                if frame.delta.item_key.ends_with(":turn_end") {
                    break;
                }
                if frame.delta.kind == TimelineItemKind::AssistantMessage
                    && let Some(sent_us) = frame
                        .delta
                        .text_delta
                        .as_deref()
                        .and_then(|text| text.strip_prefix(&prefix))
                {
                    let sent = Duration::from_micros(sent_us.parse().expect("send timestamp"));
                    samples.push(
                        received
                            .checked_sub(sent)
                            .expect("clock monotonic over sample"),
                    );
                }
            }
        })
        .await
        .expect("measured turn deadline");
        assert_eq!(
            samples.len(),
            seq + 1,
            "one correlated increment per sample"
        );
    }
    let stream_ms: Vec<_> = samples
        .iter()
        .map(|sample| sample.as_secs_f64() * 1000.0)
        .collect();
    let p95_idx = (SAMPLE_COUNT * 95).div_ceil(100) - 1;
    let (_, p95, _) = samples.select_nth_unstable(p95_idx);
    println!(
        "DAEM-006 stream_one_way_ms={stream_ms:?} stream_p95_ms={:.3}",
        p95.as_secs_f64() * 1000.0
    );
    assert!(*p95 <= Duration::from_millis(50));
}

#[tokio::test]
#[ignore = "DAEM-006: M1 release performance baseline"]
async fn daem_006_release_performance_and_resource_baseline() {
    daem_006_cold_start_and_stop_samples();
    daem_006_delivery_and_reap().await;
}

#[path = "headless_session_loop/management_tree.rs"]
mod management_tree;

#[tokio::test]
async fn hintg_006_marker_without_grandchild_is_not_a_managed_pair() {
    daem_006_tree_sample(false, true).await;
}

#[tokio::test]
#[ignore = "HINTG-015 仅供首段失败后独立测量，不替代完整 DAEM-006"]
async fn hintg_015_release_delivery_and_reap_diagnostic() {
    daem_006_delivery_and_reap().await;
}

async fn daem_006_delivery_and_reap() {
    eprintln!(
        "DAEM-006 fixture={}",
        find_mock_acp_exe().file_name().unwrap().to_string_lossy()
    );
    let mut forced_reap_ms = Vec::new();
    for round in 0..3 {
        forced_reap_ms.push(daem_006_tree_sample(round == 0, false).await.as_secs_f64() * 1000.0);
    }
    println!("DAEM-006 forced_reap_ms={forced_reap_ms:?}");
    assert!(forced_reap_ms.iter().all(|&ms| ms <= 10_000.0));
}

async fn daem_006_tree_sample(measure: bool, marker_only: bool) -> Duration {
    let tmp = TempTestDir::new("daem006-stream");
    let workspace = tmp.sub("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let tree = management_tree::Records::new(&tmp);
    let host = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), tree.env());
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let Ok(CommandResponse::SessionCreate(session)) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
    else {
        panic!("baseline session creation failed")
    };
    client
        .subscribe_cursor("baseline", &session.session_id, None)
        .await;
    if measure {
        daem_006_stream_samples(&mut client, &session.session_id).await;
    }
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session.session_id,
            text: if marker_only {
                "[HANG_GRANDCHILD][MARKER_ONLY]"
            } else {
                "[HANG_GRANDCHILD]"
            }
            .to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("start hanging prompt");
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let ServerFrame::StreamDelta { frame, .. } =
                client.recv_frame().await.expect("hanging turn update")
                && frame.delta.text_delta.as_deref() == Some("grandchild-spawned")
            {
                break;
            }
        }
    })
    .await
    .expect("hanging process tree ready");
    let managed = tree.observe(&host, marker_only).await;
    let stop = Instant::now();
    drop(client);
    host.shutdown().await;
    let elapsed = stop.elapsed();
    management_tree::verify_reaped(&host, &managed);
    elapsed
}

const ACP_PROBE_SUBSCRIPTION: &str = "acp-acceptance";
const ACP_PROBE_PROMPT_REQUEST: &str = "acp-acceptance-prompt";

async fn start_acp_probe(
    host: &HeadlessHost,
    workspace: &Path,
    harness_id: &str,
    prompt: &str,
) -> Result<(InProcessProtocolClient, String), String> {
    let mut client = InProcessProtocolClient::try_connect_local_owner(host).await?;
    client
        .try_send_raw(ClientFrame::Command {
            request_id: "acp-acceptance-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.to_string_lossy().into_owned(),
                harness_id: harness_id.to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        })
        .await?;
    let session_id = match client.recv_frame().await {
        Some(ServerFrame::CommandResult {
            request_id,
            outcome,
        }) if request_id == "acp-acceptance-create" => match outcome {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } => created.session_id,
            CommandOutcome::Err { category, .. } => {
                return Err(format!("ACP 会话创建失败：{category:?}"));
            }
            CommandOutcome::Ok { .. } => return Err("未收到 SessionCreate 响应".to_owned()),
        },
        _ => return Err("未收到 ACP 会话创建命令结果".to_owned()),
    };
    client
        .try_send_raw(ClientFrame::Subscribe {
            subscription_id: ACP_PROBE_SUBSCRIPTION.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: session_id.clone(),
                resume_cursor: None,
            },
        })
        .await?;
    client
        .try_send_raw(ClientFrame::Command {
            request_id: ACP_PROBE_PROMPT_REQUEST.to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: session_id.clone(),
                text: prompt.to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        })
        .await?;
    Ok((client, session_id))
}

#[derive(Default)]
struct AcpProbeTurn {
    last_seq: u64,
    assistant_items: Vec<(String, String)>,
    prompt_accepted: bool,
    terminal: bool,
}

#[test]
fn daem_007_replaces_only_the_matching_streamed_message() {
    use DeltaMergeMode::{Append, Replace};
    let mut turn = AcpProbeTurn::default();
    turn.merge_text("a", Append, "O");
    turn.merge_text("a", Append, "K");
    turn.merge_text("a", Replace, "OK");
    assert_eq!(turn.assistant_text(), "OK");
    turn.merge_text("b", Append, "!");
    turn.merge_text("a", Replace, "NO");
    assert_eq!(turn.assistant_text(), "NO!");
}

impl AcpProbeTurn {
    fn merge_text(&mut self, key: &str, mode: DeltaMergeMode, text: &str) {
        if let Some((_, current)) = self.assistant_items.iter_mut().find(|(id, _)| id == key) {
            if mode == DeltaMergeMode::Replace {
                current.clear();
            }
            current.push_str(text);
        } else {
            self.assistant_items.push((key.to_owned(), text.to_owned()));
        }
    }

    fn assistant_text(&self) -> String {
        self.assistant_items
            .iter()
            .map(|(_, text)| text.as_str())
            .collect()
    }

    async fn receive(&mut self, client: &mut InProcessProtocolClient) -> Result<(), String> {
        match client.recv_frame().await {
            Some(ServerFrame::CommandResult {
                request_id,
                outcome,
            }) if request_id == ACP_PROBE_PROMPT_REQUEST => match outcome {
                CommandOutcome::Ok {
                    response: CommandResponse::SessionPrompt(_),
                } => {
                    self.prompt_accepted = true;
                }
                CommandOutcome::Err { category, .. } => {
                    return Err(format!("ACP 提示词提交失败：{category:?}"));
                }
                CommandOutcome::Ok { .. } => return Err("未收到 SessionPrompt 响应".to_owned()),
            },
            Some(ServerFrame::StreamDelta {
                subscription_id,
                frame,
            }) if subscription_id == ACP_PROBE_SUBSCRIPTION => {
                let seq = frame.stamp.event_seq().get();
                if seq <= self.last_seq {
                    return Err("ACP 会话事件序号未严格递增".to_owned());
                }
                self.last_seq = seq;

                let delta = frame.delta;
                if self.terminal || delta.item_key.ends_with(":error") {
                    return Err("ACP 回合失败或终态后仍有时间线增量".to_owned());
                }
                if matches!(
                    delta.kind,
                    TimelineItemKind::ToolCall | TimelineItemKind::ApprovalCard
                ) {
                    return Err("ACP 探针回合触发了工具调用或审批".to_owned());
                }
                if delta.item_key.ends_with(":turn_end") {
                    if !delta.is_complete
                        || delta.kind != TimelineItemKind::AssistantMessage
                        || !delta.text_delta.as_deref().unwrap_or_default().is_empty()
                    {
                        return Err("ACP 回合终态格式异常".to_owned());
                    }
                    self.terminal = true;
                } else if delta.kind == TimelineItemKind::AssistantMessage
                    && let Some(text) = delta.text_delta
                {
                    self.merge_text(&delta.item_key, frame.merge_mode, &text);
                }
            }
            _ => return Err("ACP 探针收到意外帧或连接已关闭".to_owned()),
        }
        Ok(())
    }

    async fn wait_for_terminal(
        &mut self,
        client: &mut InProcessProtocolClient,
    ) -> Result<(), String> {
        while !self.prompt_accepted || !self.terminal {
            self.receive(client).await?;
        }
        Ok(())
    }

    async fn observe(&mut self, client: &mut InProcessProtocolClient) -> Result<(), String> {
        self.wait_for_terminal(client).await?;
        let deadline = tokio::time::Instant::now() + Duration::from_millis(250);
        while let Ok(result) = tokio::time::timeout_at(deadline, self.receive(client)).await {
            result?;
        }
        Ok(())
    }
}

#[test]
fn daem_007_native_evidence_is_independent_of_standard_acp_logs() {
    let tmp = TempTestDir::new("daem007-evidence");
    let log = tmp.sub("native.log");
    let prompt = "test-prompt-marker";
    fs::write(&log, "INFO host started\n").unwrap();
    assert!(check_codex_evidence(log.parent().unwrap(), prompt, true).is_ok());
    assert!(check_codex_evidence(log.parent().unwrap(), prompt, false).is_err());
    for marker in [
        prompt,
        "access_token",
        "acp_shutdown_failed",
        "acp_tool_update",
    ] {
        fs::write(&log, marker).unwrap();
        assert!(check_codex_evidence(log.parent().unwrap(), prompt, true).is_err());
    }
}

fn check_codex_evidence(log_dir: &Path, prompt: &str, native_wire: bool) -> Result<(), String> {
    let mut logs = String::new();
    for entry in fs::read_dir(log_dir).map_err(|_| "无法枚举 ACP 宿主日志")? {
        let path = entry.map_err(|_| "无法读取 ACP 宿主日志目录条目")?.path();
        logs.push_str(&fs::read_to_string(path).map_err(|_| "无法读取 ACP 宿主日志")?);
    }
    if logs.contains(prompt)
        || [
            "access_token",
            "refresh_token",
            "id_token",
            "OPENAI_API_KEY",
        ]
        .iter()
        .any(|marker| logs.contains(marker))
        || redact_sensitive_text(&logs) != logs
    {
        return Err("ACP 宿主日志包含提示词或认证内容".to_owned());
    }

    let event_lines = |event: &'static str| {
        logs.lines()
            .filter(move |line| line.split_ascii_whitespace().any(|word| word == event))
    };
    for event in ["acp_shutdown_failed", "acp_tool_update"] {
        if event_lines(event).next().is_some() {
            return Err(format!("发现非预期 ACP 诊断：{event}"));
        }
    }
    if logs.trim().is_empty() || !native_wire {
        return Err("缺少宿主日志或 Codex 原生握手与回合证据".to_owned());
    }
    Ok(())
}

#[tokio::test]
async fn daem_007_observation_timeout_reaps_acp_process_tree() {
    let tmp = TempTestDir::new("daem007-timeout");
    let workspace = tmp.sub("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let host = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), BTreeMap::new());

    let (observation, cleanup) = observe_acp_and_shutdown(&host, async {
        let mut turn = AcpProbeTurn::default();
        let mut client = tokio::time::timeout(Duration::from_secs(5), async {
            let (mut client, _) =
                start_acp_probe(&host, &workspace, "mock", "[HANG_GRANDCHILD]").await?;
            while !turn.prompt_accepted || turn.assistant_text().is_empty() {
                turn.receive(&mut client).await?;
            }
            Ok::<_, String>(client)
        })
        .await
        .map_err(|_| "未能在启动期限内观测到模拟 ACP 孙进程")??;
        if turn.assistant_text() != "grandchild-spawned" || turn.terminal {
            return Err("模拟 ACP 回合未报告孙进程启动并保持挂起".to_owned());
        }
        match tokio::time::timeout(
            Duration::from_millis(150),
            turn.wait_for_terminal(&mut client),
        )
        .await
        {
            Err(_) => Ok(()),
            Ok(result) => Err(format!("模拟 ACP 回合应达到观测超时，实际：{result:?}")),
        }
    })
    .await;
    assert!(
        observation.is_ok() && cleanup.is_ok(),
        "观测超时验证：{observation:?}，进程树回收：{cleanup:?}"
    );
}

#[tokio::test]
#[ignore = "DAEM-007: real Codex native app-server E2E"]
async fn daem_007_real_codex_app_server_e2e() {
    const PROMPT: &str = "Do not use any tools. Reply with exactly OK and no other text.";
    let cmd = std::env::var("AURIGA_CODEX_APP_SERVER_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .expect("需要配置 AURIGA_CODEX_APP_SERVER_CMD");
    let adapter_path = Path::new(cmd.trim());
    assert!(
        adapter_path.is_absolute() && adapter_path.is_file(),
        "AURIGA_CODEX_APP_SERVER_CMD 必须指向真实 codex 原生可执行文件的绝对路径"
    );
    let login_status = Command::new(adapter_path)
        .args(["login", "status"])
        .output()
        .expect("无法启动 Codex CLI 检查登录状态");
    assert!(login_status.status.success(), "Codex CLI 尚未登录");

    let audit = harness_audit::Audit::default();
    audit.codex();
    let tmp = TempTestDir::new("daem007-codex");
    let log_dir = tmp.sub("logs");
    let workspace = tmp.sub("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let _writer = init_host_logging(
        RotatingLogConfig::for_dir(&log_dir),
        false,
        Some("info,auriga_harness_runtime::harness_adapter=debug"),
    );
    let paths = HostPaths::from_data_dir(tmp.sub("data"), &log_dir).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry =
        auriga_node::test_support::harness_adapter::HarnessRegistryConfig::from_lookup(|k| {
            if k == "AURIGA_CODEX_APP_SERVER_CMD" {
                Some(cmd.clone())
            } else {
                None
            }
        })
        .expect("driver catalog");
    let host = HeadlessHost::start(cfg).expect("start host");
    audit.attach(host.process_registry());

    let (observation, cleanup) = observe_acp_and_shutdown(
        &host,
        tokio::time::timeout(Duration::from_secs(90), async {
            let (mut client, _) = start_acp_probe(&host, &workspace, "codex", PROMPT).await?;
            let mut turn = AcpProbeTurn::default();
            turn.observe(&mut client).await?;
            if turn.assistant_text() != "OK" {
                return Err("真实 Codex 助手增量拼接后应恰为 OK".to_owned());
            }
            Ok(())
        }),
    )
    .await;
    let diagnostics = check_codex_evidence(&log_dir, PROMPT, audit.finish(true));
    assert!(
        matches!(observation, Ok(Ok(()))) && cleanup.is_ok() && diagnostics.is_ok(),
        "真实 Codex 回合观测：{observation:?}，进程树回收：{cleanup:?}，日志诊断：{diagnostics:?}"
    );
}

async fn observe_real_codex_subagent(
    client: &mut InProcessProtocolClient,
    root_session_id: &str,
) -> Result<(), String> {
    let mut child_id = None;
    let mut child_text = String::new();
    let mut root_text = String::new();
    let (mut accepted, mut completed, mut child_end, mut root_end) = (false, false, false, false);
    let mut last_seq = 0;
    loop {
        match client.recv_frame().await {
            Some(ServerFrame::CommandResult {
                request_id,
                outcome,
            }) if request_id == ACP_PROBE_PROMPT_REQUEST => {
                if !matches!(
                    outcome,
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionPrompt(_)
                    }
                ) {
                    return Err("Codex rejected delegation prompt".to_owned());
                }
                accepted = true;
            }
            Some(ServerFrame::StreamDelta {
                subscription_id,
                frame,
            }) if subscription_id == ACP_PROBE_SUBSCRIPTION => {
                let seq = frame.stamp.event_seq().get();
                if seq <= last_seq {
                    return Err("Codex tree has non-monotonic event sequence".to_owned());
                }
                last_seq = seq;
                let delta = frame.delta;
                if let Some(delegation) = delta.delegation {
                    let id = delegation.subagent_session_id;
                    if id.trim().is_empty()
                        || delegation.parent_session_id != root_session_id
                        || child_id.as_ref().is_some_and(|existing| *existing != id)
                    {
                        return Err(
                            "Codex returned an unexpected parent or child identity".to_owned()
                        );
                    }
                    child_id = Some(id);
                    completed |= delegation.status == auriga_protocol::SubagentStatus::Completed;
                }
                let scope = delta.subagent_session_id.as_ref();
                if scope.is_some() && scope != child_id.as_ref() {
                    return Err(
                        "Codex child traffic arrived outside its published scope".to_owned()
                    );
                }
                if delta.approval_card.is_some() || delta.item_key.ends_with(":error") {
                    return Err(
                        "Unexpected error or approval in the read-only delegation probe".to_owned(),
                    );
                }
                let (text, ended) = if scope.is_some() {
                    (&mut child_text, &mut child_end)
                } else {
                    (&mut root_text, &mut root_end)
                };
                if delta.item_key.ends_with(":turn_end") {
                    if *ended || !delta.is_complete {
                        return Err("Invalid Codex terminal event".to_owned());
                    }
                    *ended = true;
                } else if delta.kind == TimelineItemKind::AssistantMessage
                    && let Some(chunk) = delta.text_delta
                {
                    text.push_str(&chunk);
                }
            }
            _ => return Err("Unexpected frame during Codex delegation probe".to_owned()),
        }
        if accepted && completed && child_end && root_end {
            if child_text.contains("CHILD_OK") && root_text.contains("PARENT_OK") {
                return Ok(());
            }
            return Err("Codex root or child model marker missing from its own scope".to_owned());
        }
    }
}

#[tokio::test]
#[ignore = "real Codex native app-server subagent E2E; requires AURIGA_CODEX_APP_SERVER_CMD and authenticated Codex CLI"]
async fn acp_009_real_codex_subagent_tree() {
    const PROMPT: &str = "Use the spawn_agent delegation tool to ask one child agent to reply CHILD_OK without using tools or accessing any files. Wait for its response, then reply PARENT_OK. Do not edit files or run shell commands.";
    let cmd = std::env::var("AURIGA_CODEX_APP_SERVER_CMD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .expect("configured AURIGA_CODEX_APP_SERVER_CMD");
    let adapter = Path::new(cmd.trim());
    assert!(adapter.is_absolute() && adapter.is_file());
    let login = Command::new(adapter)
        .args(["login", "status"])
        .output()
        .expect("Codex login status");
    assert!(login.status.success(), "Codex is not logged in");

    let tmp = TempTestDir::new("codex-subagent");
    let logs = tmp.sub("logs");
    let workspace = tmp.sub("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let _writer = init_host_logging(
        RotatingLogConfig::for_dir(&logs),
        false,
        Some("info,auriga_node::test_support::harness_adapter=debug"),
    );
    let paths = HostPaths::from_data_dir(tmp.sub("data"), &logs).expect("paths");
    let mut config = HeadlessHostConfig::for_paths(paths).expect("host config");
    config.keyvault_prefer_hardware = false;
    config.harness_request_timeout = Duration::from_secs(75);
    config.harness_registry =
        auriga_node::test_support::harness_adapter::HarnessRegistryConfig::from_lookup(|k| {
            if k == "AURIGA_CODEX_APP_SERVER_CMD" {
                Some(cmd.clone())
            } else {
                None
            }
        })
        .expect("driver catalog");
    let host = HeadlessHost::start(config).expect("start host");
    let (observation, cleanup) = observe_acp_and_shutdown(
        &host,
        tokio::time::timeout(Duration::from_secs(90), async {
            let (mut client, root) = start_acp_probe(&host, &workspace, "codex", PROMPT).await?;
            observe_real_codex_subagent(&mut client, &root).await
        }),
    )
    .await;
    assert!(
        matches!(observation, Ok(Ok(()))) && cleanup.is_ok(),
        "Codex tree: {observation:?}, process cleanup: {cleanup:?}"
    );
    assert_dir_zero_secret_occurrences(
        &logs,
        &[
            PROMPT,
            "access_token",
            "refresh_token",
            "id_token",
            "OPENAI_API_KEY",
        ],
    );
}

#[tokio::test]
#[ignore = "DAEM-025: real Antigravity (agy) ACP E2E; requires installed official agy CLI"]
async fn daem_025_real_agy_acp_e2e() {
    const PROMPT: &str = "Do not use any tools. Reply with exactly OK and no other text.";
    let cmd = std::env::var("AURIGA_AGY_ACP_CMD").expect("需要配置 AURIGA_AGY_ACP_CMD");
    let agy_path = Path::new(cmd.trim());
    assert!(
        agy_path.is_absolute() && agy_path.is_file(),
        "AURIGA_AGY_ACP_CMD 必须指向真实 agy CLI 的绝对可执行路径"
    );

    let tmp = TempTestDir::new("daem022-agy");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let workspace = tmp.sub("ws");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&workspace).expect("workspace");

    // 1. 先运行 auri doctor --probe-acp --json 核验官方 agy acp 握手发现
    let doc_out = Command::new(auri_bin_path())
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .output()
        .expect("run auri doctor --probe-acp");
    assert!(doc_out.status.success(), "auri doctor failed");
    let doc_json: Value = serde_json::from_slice(&doc_out.stdout).expect("doctor json");
    let agy_entry = doc_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("agy doctor entry");
    assert_eq!(agy_entry["binaryFound"], Value::Bool(true));
    assert_eq!(agy_entry["acpProbeOk"], Value::Bool(true));

    // 2. 启动 HeadlessHost 跑通无工具单回合流式增量与唯一终态，并确认停机回收与零凭据泄漏
    let _writer = init_host_logging(
        RotatingLogConfig::for_dir(&log_dir),
        false,
        Some("info,auriga_node::test_support::harness_adapter=debug"),
    );
    let paths = HostPaths::from_data_dir(data_dir, &log_dir).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    let host = HeadlessHost::start(cfg).expect("start host");

    let (observation, cleanup) = observe_acp_and_shutdown(
        &host,
        tokio::time::timeout(Duration::from_secs(90), async {
            let (mut client, _) = start_acp_probe(&host, &workspace, "agy", PROMPT).await?;
            let mut turn = AcpProbeTurn::default();
            turn.observe(&mut client).await?;
            if turn.assistant_text().trim().is_empty() {
                return Err("真实 agy 未返回非空助手增量".to_owned());
            }
            Ok(())
        }),
    )
    .await;
    assert!(
        matches!(observation, Ok(Ok(()))) && cleanup.is_ok(),
        "真实 agy 回合观测：{observation:?}，进程树回收：{cleanup:?}"
    );
    assert_dir_zero_secret_occurrences(
        &log_dir,
        &[
            PROMPT,
            "access_token",
            "refresh_token",
            "id_token",
            ".config/antigravity",
            "antigravity-cli",
        ],
    );
}

#[test]
fn issue_471_auri_daemon_exposes_effective_log_level_and_never_leaks_rust_log() {
    struct DaemonStopGuard {
        auri: PathBuf,
        data_dir: PathBuf,
    }
    impl Drop for DaemonStopGuard {
        fn drop(&mut self) {
            let _ = Command::new(&self.auri)
                .args([
                    "stop",
                    "--data-dir",
                    self.data_dir.to_string_lossy().as_ref(),
                ])
                .output();
        }
    }

    let auri = auri_bin_path();

    // 1. 默认 info 启动：auri status / auri doctor 均报告 effectiveLogLevel=info, logLevelElevated=false
    {
        let tmp = TempTestDir::new("log-level-default-info");
        let data_dir = tmp.sub("data");
        let log_dir = tmp.sub("logs");
        let _guard = DaemonStopGuard {
            auri: auri.clone(),
            data_dir: data_dir.clone(),
        };

        let start = Command::new(&auri)
            .args([
                "daemon",
                "start",
                "--allow-linux-keyfile-fallback",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("start default info daemon");
        assert!(
            start.status.success(),
            "默认 info 启动失败: {}",
            String::from_utf8_lossy(&start.stderr)
        );

        let status_json = Command::new(&auri)
            .args([
                "status",
                "--json",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri status --json");
        assert!(status_json.status.success());
        let status_val: Value =
            serde_json::from_slice(&status_json.stdout).expect("parse status json");
        assert_eq!(
            status_val["effectiveLogLevel"],
            Value::String("info".to_owned())
        );
        assert_eq!(status_val["logLevelElevated"], Value::Bool(false));

        let status_txt = Command::new(&auri)
            .args(["status", "--data-dir", data_dir.to_string_lossy().as_ref()])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri status text");
        assert!(status_txt.status.success());
        let status_txt_str = String::from_utf8_lossy(&status_txt.stdout);
        assert!(status_txt_str.contains("logLevel=info logLevelElevated=false"));
        assert!(!status_txt_str.contains("warning:"));

        let doc_json = Command::new(&auri)
            .args([
                "doctor",
                "--json",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri doctor --json");
        assert!(doc_json.status.success());
        let doc_val: Value = serde_json::from_slice(&doc_json.stdout).expect("parse doctor json");
        assert_eq!(
            doc_val["effectiveLogLevel"],
            Value::String("info".to_owned())
        );
        assert_eq!(doc_val["logLevelElevated"], Value::Bool(false));

        let stop = Command::new(&auri)
            .args(["stop", "--data-dir", data_dir.to_string_lossy().as_ref()])
            .output()
            .expect("auri stop");
        assert!(stop.status.success());
    }

    // 2. 开启模块级 debug/trace（含敏感哨兵模块名）：CLI 在无 RUST_LOG 环境中观测到调高状态，且原始规则绝不泄漏
    {
        let tmp = TempTestDir::new("log-level-elevated-trace");
        let data_dir = tmp.sub("data");
        let log_dir = tmp.sub("logs");
        let _guard = DaemonStopGuard {
            auri: auri.clone(),
            data_dir: data_dir.clone(),
        };
        let raw_rust_log = "info,auriga_node=debug,secret_sentinel_sk_998877=trace";

        let start = Command::new(&auri)
            .args([
                "daemon",
                "start",
                "--allow-linux-keyfile-fallback",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env("RUST_LOG", raw_rust_log)
            .output()
            .expect("start elevated daemon");
        assert!(
            start.status.success(),
            "调高日志级别启动失败: {}",
            String::from_utf8_lossy(&start.stderr)
        );

        let status_json = Command::new(&auri)
            .args([
                "status",
                "--json",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri status --json (elevated)");
        assert!(status_json.status.success());
        let status_raw = String::from_utf8_lossy(&status_json.stdout);
        assert!(!status_raw.contains("secret_sentinel_sk_998877"));
        assert!(!status_raw.contains(raw_rust_log));
        let status_val: Value = serde_json::from_str(&status_raw).expect("parse status json");
        assert_eq!(
            status_val["effectiveLogLevel"],
            Value::String("trace".to_owned())
        );
        assert_eq!(status_val["logLevelElevated"], Value::Bool(true));

        let status_txt = Command::new(&auri)
            .args(["status", "--data-dir", data_dir.to_string_lossy().as_ref()])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri status text (elevated)");
        assert!(status_txt.status.success());
        let status_txt_str = String::from_utf8_lossy(&status_txt.stdout);
        assert!(status_txt_str.contains("logLevel=trace logLevelElevated=true"));
        assert!(status_txt_str.contains("warning:"));
        assert!(!status_txt_str.contains("secret_sentinel_sk_998877"));

        let doc_json = Command::new(&auri)
            .args([
                "doctor",
                "--json",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri doctor --json (elevated)");
        assert!(doc_json.status.success());
        let doc_raw = String::from_utf8_lossy(&doc_json.stdout);
        assert!(!doc_raw.contains("secret_sentinel_sk_998877"));
        assert!(!doc_raw.contains(raw_rust_log));
        let doc_val: Value = serde_json::from_str(&doc_raw).expect("parse doctor json");
        assert_eq!(
            doc_val["effectiveLogLevel"],
            Value::String("trace".to_owned())
        );
        assert_eq!(doc_val["logLevelElevated"], Value::Bool(true));

        let doc_txt = Command::new(&auri)
            .args([
                "doctor",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env_remove("RUST_LOG")
            .output()
            .expect("auri doctor text (elevated)");
        assert!(doc_txt.status.success());
        let doc_txt_str = String::from_utf8_lossy(&doc_txt.stdout);
        assert!(doc_txt_str.contains("logLevel=trace logLevelElevated=true"));
        assert!(doc_txt_str.contains("warning:"));
        assert!(!doc_txt_str.contains("secret_sentinel_sk_998877"));

        let stop = Command::new(&auri)
            .args(["stop", "--data-dir", data_dir.to_string_lossy().as_ref()])
            .output()
            .expect("auri stop");
        assert!(stop.status.success());

        // 停机后的离线状态下，携带含敏感哨兵的 RUST_LOG 运行 auri doctor --json，验证脱敏与级别提取闭环
        let offline_doc = Command::new(&auri)
            .args([
                "doctor",
                "--json",
                "--data-dir",
                data_dir.to_string_lossy().as_ref(),
                "--log-dir",
                log_dir.to_string_lossy().as_ref(),
            ])
            .env("RUST_LOG", "info,offline_secret_sk_776655=debug")
            .output()
            .expect("offline auri doctor --json");
        assert!(offline_doc.status.success());
        let offline_raw = String::from_utf8_lossy(&offline_doc.stdout);
        let offline_err = String::from_utf8_lossy(&offline_doc.stderr);
        assert!(!offline_raw.contains("offline_secret_sk_776655"));
        assert!(!offline_err.contains("offline_secret_sk_776655"));
        let offline_val: Value = serde_json::from_str(&offline_raw).expect("offline doctor json");
        assert_eq!(offline_val["lockActive"], Value::Bool(false));
        assert_eq!(
            offline_val["effectiveLogLevel"],
            Value::String("debug".to_owned())
        );
        assert_eq!(offline_val["logLevelElevated"], Value::Bool(true));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_471_in_process_host_status_watch_and_doctor_expose_log_level() {
    for (summary, expected_level, expected_elevated) in [
        (
            EffectiveLogLevelSummary::from_level(HostLogLevel::Info),
            HostLogLevel::Info,
            false,
        ),
        (
            EffectiveLogLevelSummary::from_level(HostLogLevel::Debug),
            HostLogLevel::Debug,
            true,
        ),
    ] {
        let tmp = TempTestDir::new("inproc-log-level");
        let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
        cfg.bind_local_ipc = false;
        cfg.keyvault_prefer_hardware = false;
        cfg.allow_linux_keyfile_fallback = true;
        cfg.log_level_summary = summary;
        let host = HeadlessHost::start(cfg).expect("start host");

        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

        match client
            .send_command_with_id(
                "req-status",
                CommandPayload::HostStatus(EmptyCommandParams {}),
            )
            .await
            .expect("host_status")
        {
            CommandResponse::HostStatus(snap) => {
                assert_eq!(snap.effective_log_level, expected_level);
                assert_eq!(snap.log_level_elevated, expected_elevated);
            }
            other => panic!("非预期 HostStatus 响应: {other:?}"),
        }

        match client
            .send_command_with_id(
                "req-doctor",
                CommandPayload::HostDoctor(EmptyCommandParams {}),
            )
            .await
            .expect("host_doctor")
        {
            CommandResponse::HostDoctor(doc) => {
                assert_eq!(doc.effective_log_level, expected_level);
                assert_eq!(doc.log_level_elevated, expected_elevated);
            }
            other => panic!("非预期 HostDoctor 响应: {other:?}"),
        }

        let watch_frame = client
            .subscribe_watch("sub-host-status", WatchTopic::HostStatus)
            .await
            .expect("subscribe watch host_status");
        match watch_frame {
            ServerFrame::WatchUpdate {
                state: WatchState::HostStatus(snap),
                ..
            } => {
                assert_eq!(snap.effective_log_level, expected_level);
                assert_eq!(snap.log_level_elevated, expected_elevated);
            }
            other => panic!("非预期 WatchUpdate 响应: {other:?}"),
        }

        drop(client);
        host.shutdown().await;
    }
}

#[path = "support/harness_audit/mod.rs"]
mod harness_audit;
