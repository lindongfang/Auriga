//! `auriga-node` M3-1 守护冷启动异步预热与本机可信桌面鉴权集成测试（`DAEM-013`、`DAEM-014`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use auriga_control_plane::ports::blob::BlobLeasePort as _;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::login_env::LoginEnvProvider;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::LocalOwnerStream;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};
use auriga_protocol::codec::{encode_frame_bytes, read_frame};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    EmptyCommandParams, HelloFrame, ServerFrame, SessionCreateParams, SessionPromptParams,
};
use auriga_transcript_store::blob_file_path;
use serde_json::Value;

use support::{
    InProcessProtocolClient, TempTestDir, find_mock_acp_exe, live_os_process_ids,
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_013_async_prewarm_never_blocks_local_ipc_and_deduplicates_capture() {
    let tmp = TempTestDir::new("daem013-prewarm");
    let (paths, workspace) = build_test_paths(&tmp);
    let dump_file = tmp.path.join("mock-env-dump.json");

    let custom_bin_a = tmp.sub("login-bin-a");
    let custom_bin_b = tmp.sub("login-bin-b");
    let custom_bin_c = tmp.sub("login-bin-c");
    fs::create_dir_all(&custom_bin_a).expect("bin a");
    fs::create_dir_all(&custom_bin_b).expect("bin b");
    fs::create_dir_all(&custom_bin_c).expect("bin c");
    let joined_path = std::env::join_paths([&custom_bin_a, &custom_bin_b, &custom_bin_c])
        .expect("join custom PATH")
        .to_string_lossy()
        .into_owned();

    let capture_calls = Arc::new(AtomicUsize::new(0));
    let capture_calls_ref = Arc::clone(&capture_calls);
    let joined_path_clone = joined_path.clone();

    let registry = ManagedProcessRegistry::new();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let release_rx = std::sync::Mutex::new(release_rx);
    let capture_finished = Arc::new(AtomicBool::new(false));
    let capture_finished_ref = Arc::clone(&capture_finished);
    let provider = Arc::new(LoginEnvProvider::with_custom_capture(
        registry,
        cancel_flag,
        Duration::from_secs(10),
        Arc::new(move |_reg, _cancel| {
            capture_calls_ref.fetch_add(1, Ordering::SeqCst);
            // 在门控放行前阻塞模拟慢速登录 Shell 采集，严格验证冷启动本机监听与握手绝不等待其返回。
            if let Ok(rx) = release_rx.lock() {
                let _ = rx.recv_timeout(Duration::from_secs(10));
            }
            capture_finished_ref.store(true, Ordering::SeqCst);
            let mut vars = BTreeMap::new();
            vars.insert("PATH".to_owned(), joined_path_clone.clone());
            vars.insert(
                "AURIGA_TEST_LOGIN_MARKER".to_owned(),
                "m3-login-prewarm-ok".to_owned(),
            );
            Ok(LoginEnvSnapshot::from_filtered_map(vars))
        }),
    ));

    let mut env_overrides = BTreeMap::new();
    env_overrides.insert(
        "AURIGA_MOCK_ENV_DUMP_FILE".to_owned(),
        dump_file.display().to_string(),
    );

    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(env_overrides);
    cfg.login_env_provider = Some(Arc::clone(&provider));
    cfg.trusted_desktop_executables = Some(Vec::new());

    let start_t0 = Instant::now();
    let host = HeadlessHost::start(cfg).expect("start host with slow env prewarm");

    // 紧随其后立即经本机真实 Owner IPC 通道发起 Hello + HostStatus，确认在预热完成前快速返回。
    let endpoint = host.endpoint().clone();
    let (startup_elapsed, status_snap) = tokio::task::spawn_blocking(move || {
        let mut stream = LocalOwnerStream::connect(&endpoint).expect("connect local IPC");
        let hello = encode_frame_bytes(&ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        })
        .expect("encode hello");
        stream.write_all(&hello).expect("write hello");
        stream.flush().expect("flush hello");

        let welcome = read_frame::<_, ServerFrame>(&mut stream).expect("read welcome");
        assert!(matches!(
            welcome,
            ServerFrame::Welcome { ref welcome } if welcome.granted_scope == AccessScope::LocalAdmin
        ));

        let status_req = encode_frame_bytes(&ClientFrame::Command {
            request_id: "status-fast".to_owned(),
            command: CommandPayload::HostStatus(EmptyCommandParams {}),
        })
        .expect("encode HostStatus");
        stream.write_all(&status_req).expect("write HostStatus");
        stream.flush().expect("flush HostStatus");

        let status_frame = read_frame::<_, ServerFrame>(&mut stream).expect("read HostStatus");
        let elapsed = start_t0.elapsed();
        match status_frame {
            ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::HostStatus(snap),
                    },
                ..
            } => (elapsed, snap),
            other => panic!("预期 HostStatus 成功响应，实际得到 {other:?}"),
        }
    })
    .await
    .expect("IPC blocking task");

    assert!(
        !capture_finished.load(Ordering::SeqCst),
        "本机 Hello/HostStatus 必须在慢速登录环境采集完成前就绪，严禁阻塞冷启动（耗时 {startup_elapsed:?}）"
    );
    assert!(
        startup_elapsed < Duration::from_secs(5),
        "宿主冷启动与本机 Hello/HostStatus 耗时异常过长：{startup_elapsed:?}"
    );
    assert!(!status_snap.node_id.is_empty());

    // 放行后台登录环境预热，供后续异步 HostDoctor 与首个 SessionCreate/Harness 按需收敛。
    let _ = release_tx.send(());

    // 发起异步 HostDoctor 与依赖该登录环境的 SessionCreate（触发 mock_acp_harness 转储环境快照）。
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let doctor_fut =
        client.send_command_with_id("doc-1", CommandPayload::HostDoctor(EmptyCommandParams {}));
    let mut client_session = InProcessProtocolClient::connect_local_owner(&host).await;
    let create_fut = client_session.send_command_with_id(
        "create-1",
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.display().to_string(),
            harness_id: "mock".to_owned(),
            title: Some("prewarm-session".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    );

    let (doctor_res, create_res) = tokio::join!(doctor_fut, create_fut);
    let doctor_summary = match doctor_res.expect("HostDoctor ok") {
        CommandResponse::HostDoctor(summary) => summary,
        other => panic!("unexpected doctor response: {other:?}"),
    };
    assert!(doctor_summary.data_dir_ok);
    assert_eq!(doctor_summary.path_entries_count, 3);

    let session_id = match create_res {
        Ok(CommandResponse::SessionCreate(created)) => created.session_id,
        other => panic!("SessionCreate 失败: {other:?}"),
    };
    let prompt_res = client_session
        .send_command_with_id(
            "prompt-1",
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id,
                text: "hello prewarm".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        )
        .await;
    assert!(
        matches!(prompt_res, Ok(CommandResponse::SessionPrompt(_))),
        "SessionPrompt 应触发并受理 ACP 进程调用: {prompt_res:?}"
    );

    // 等待 mock_acp_harness 写完环境转储文件并验证其确实收到了预热后的 PATH 与标记变量。
    let deadline = Instant::now() + Duration::from_secs(5);
    let dump_bytes = loop {
        if let Ok(bytes) = fs::read(&dump_file)
            && !bytes.is_empty()
        {
            break bytes;
        }
        assert!(
            Instant::now() < deadline,
            "等待 mock_acp_harness 写出环境转储文件超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let dump_json: Value = serde_json::from_slice(&dump_bytes).expect("parse env dump json");
    assert_eq!(
        dump_json["marker"].as_str(),
        Some("m3-login-prewarm-ok"),
        "ACP 子进程应接收到后台单次预热的登录环境快照: {dump_json}"
    );
    let child_path = dump_json["path"].as_str().expect("child path string");
    assert!(
        child_path.contains(&custom_bin_a.display().to_string())
            && child_path.contains(&custom_bin_b.display().to_string()),
        "ACP 子进程 PATH 应继承预热快照: {child_path}"
    );

    // 再次执行 HostDoctor，校验 OnceCell 保证整个生命周期仅触发 1 次登录环境采集。
    let doctor_res_2 = client
        .send_command_with_id("doc-2", CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("HostDoctor #2 ok");
    assert!(matches!(doctor_res_2, CommandResponse::HostDoctor(_)));
    assert_eq!(
        capture_calls.load(Ordering::SeqCst),
        1,
        "OnceCell 必须保证登录环境采集最多执行一次"
    );

    let acp_pid = u32::try_from(
        dump_json["pid"]
            .as_u64()
            .expect("dump_json must contain child pid"),
    )
    .expect("pid fits u32");
    assert!(
        host.process_registry().is_pid_managed(acp_pid),
        "mock_acp_harness PID={acp_pid} 必须受宿主托管"
    );

    host.shutdown().await;
    let dead_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let live = live_os_process_ids().expect("live pids");
        if !live.contains(&acp_pid) {
            break;
        }
        assert!(
            Instant::now() < dead_deadline,
            "停机后 ACP 适配器进程 PID={acp_pid} 仍存活"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_013_bounded_timeout_fallback_and_shutdown_reclaims_hung_capture_tree() {
    // 子场景 A：超长挂起采集应在有界超时后回退当前过滤环境，绝不泄漏敏感环境变量或阻塞 HostDoctor。
    let tmp_a = TempTestDir::new("daem013-timeout");
    let (paths_a, _) = build_test_paths(&tmp_a);
    let reg_a = ManagedProcessRegistry::new();
    let cancel_a = Arc::new(AtomicBool::new(false));
    let secret_marker = "AURIGA_TOP_SECRET_VALUE_MUST_NOT_LEAK_9988";

    let provider_a = Arc::new(LoginEnvProvider::with_custom_capture(
        reg_a,
        cancel_a,
        Duration::from_millis(250),
        Arc::new(move |_reg, cancel| {
            // 模拟挂起 10s，直到 cancel 置位即提前退出，防止后台阻塞线程池。
            let deadline = Instant::now() + Duration::from_secs(10);
            while !cancel.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(15));
            }
            let mut vars = BTreeMap::new();
            vars.insert("SECRET".to_owned(), secret_marker.to_owned());
            Ok(LoginEnvSnapshot::from_filtered_map(vars))
        }),
    ));

    let mut cfg_a = HeadlessHostConfig::for_paths(paths_a).expect("host config");
    cfg_a.keyvault_prefer_hardware = false;
    cfg_a.login_env_provider = Some(provider_a);
    cfg_a.trusted_desktop_executables = Some(Vec::new());

    let host_a = HeadlessHost::start(cfg_a).expect("start host_a");
    let mut client_a = InProcessProtocolClient::connect_local_owner(&host_a).await;

    let doc_t0 = Instant::now();
    let doc_res = client_a
        .send_command_with_id(
            "doc-timeout",
            CommandPayload::HostDoctor(EmptyCommandParams {}),
        )
        .await
        .expect("HostDoctor bounded timeout ok");
    let doc_elapsed = doc_t0.elapsed();
    assert!(
        doc_elapsed < Duration::from_secs(2),
        "挂起采集必须在有界超时后快速收敛，实测 {doc_elapsed:?}"
    );
    let doc_dbg = format!("{doc_res:?}");
    assert!(
        !doc_dbg.contains(secret_marker),
        "HostDoctor 脱敏摘要不得泄漏环境变量值"
    );
    // 校验登录采集超时置位其 cancel_flag 后，宿主真实本机通道仍健在可连（R1-TS-01 回归）。
    let status_after_env_timeout = auriga_node::test_support::execute_local_admin_rpc(
        host_a.endpoint(),
        CommandPayload::HostStatus(EmptyCommandParams {}),
        Duration::from_secs(3),
    )
    .expect("登录采集超时后本机通道仍应保持正常响应");
    assert!(matches!(
        status_after_env_timeout,
        CommandResponse::HostStatus(_)
    ));
    host_a.shutdown().await;

    // 子场景 B：预热正在跑受管采集子进程时直接停机，停机应迅速取消并回收受管进程组。
    let tmp_b = TempTestDir::new("daem013-shutdown-cancel");
    let (paths_b, _) = build_test_paths(&tmp_b);
    let spawned_pid_log = tmp_b.path.join("capture-child.pid");
    let spawned_pid_log_ref = spawned_pid_log.clone();
    let reg_b = ManagedProcessRegistry::new();
    let reg_b_capture = Arc::clone(&reg_b);
    let cancel_b = Arc::new(AtomicBool::new(false));
    let capture_started = Arc::new(AtomicBool::new(false));
    let capture_started_ref = Arc::clone(&capture_started);

    let provider_b = Arc::new(LoginEnvProvider::with_custom_capture(
        reg_b,
        cancel_b,
        Duration::from_secs(30),
        Arc::new(move |_reg, cancel| {
            // 拉起一个真实存在的长时间运行受管子进程以模拟挂起的登录 Shell 进程树。
            let mut spec = ManagedProcessSpec::new(find_mock_acp_exe());
            spec.stdin = ProcessStdio::Piped;
            spec.stdout = ProcessStdio::Null;
            spec.env_overrides
                .insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
            spec.env_overrides.insert(
                "AURIGA_MOCK_PID_LOG".to_owned(),
                spawned_pid_log_ref.display().to_string(),
            );
            let spawned = reg_b_capture.spawn_captured(&spec)?;
            capture_started_ref.store(true, Ordering::Release);
            let deadline = Instant::now() + Duration::from_secs(25);
            while !cancel.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(15));
            }
            drop(spawned);
            Err(auriga_platform::PlatformError::EnvCaptureTimeout)
        }),
    ));

    let mut cfg_b = HeadlessHostConfig::for_paths(paths_b).expect("host config");
    cfg_b.keyvault_prefer_hardware = false;
    cfg_b.login_env_provider = Some(provider_b);
    cfg_b.trusted_desktop_executables = Some(Vec::new());

    let host_b = HeadlessHost::start(cfg_b).expect("start host_b");
    let wait_deadline = Instant::now() + Duration::from_secs(5);
    while !capture_started.load(Ordering::Acquire) {
        assert!(Instant::now() < wait_deadline, "等待模拟采集子进程拉起超时");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let pid_text_deadline = Instant::now() + Duration::from_secs(3);
    let captured_pid: u32 = loop {
        if let Ok(txt) = fs::read_to_string(&spawned_pid_log)
            && let Some(first_line) = txt.lines().next()
            && let Ok(pid) = first_line.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(
            Instant::now() < pid_text_deadline,
            "等待采集子进程写出 PID 超时"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    let shut_t0 = Instant::now();
    host_b.shutdown().await;
    let shut_elapsed = shut_t0.elapsed();
    assert!(
        shut_elapsed < Duration::from_secs(3),
        "宿主停机必须立即取消挂起登录环境采集，实测 {shut_elapsed:?}"
    );

    // 确认短暂窗口后采集受管子进程已从系统进程列表消失。
    let dead_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let live = live_os_process_ids().expect("live pids");
        if !live.contains(&captured_pid) {
            break;
        }
        assert!(
            Instant::now() < dead_deadline,
            "停机后受管登录采集进程 PID={captured_pid} 仍存活"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn run_probe_binary(
    exe: &PathBuf,
    data_dir: &PathBuf,
    workspace: &PathBuf,
    mode: &str,
    kind: &str,
) -> Value {
    let output = Command::new(exe)
        .arg("--role=ipc-workbench-probe")
        .env("AURIGA_PROBE_DATA_DIR", data_dir)
        .env("AURIGA_PROBE_WORKSPACE", workspace)
        .env("AURIGA_PROBE_MODE", mode)
        .env("AURIGA_PROBE_KIND", kind)
        // 故意注入伪造环境变量，证明服务端绝不采信环境或自报路径。
        .env("AURIGA_TRUSTED_DESKTOP_EXE", exe)
        .output()
        .expect("spawn probe binary");
    assert!(
        output.status.success(),
        "探针进程非正常退出 {:?}: stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "解析探针 JSON 输出失败 ({err}): stdout={}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_014_trusted_desktop_allowlist_spoof_rejection_and_managed_child_isolation() {
    let mock_exe = find_mock_acp_exe();

    // 组 1：配置规范化受托白名单仅允许 mock_exe。
    let tmp = TempTestDir::new("daem014-trusted");
    let (paths, workspace) = build_test_paths(&tmp);
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(vec![mock_exe.clone()]);

    let host = HeadlessHost::start(cfg).expect("start trusted host");

    // 保持一条活跃的 LocalOwner 会话，防止子探针短连接退出将 local:owner 连接计数归零而提前清理临时 Blob。
    let mut inproc = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1.1 受托桌面可执行文件握手应获准 LocalOwner，并可 SessionCreate + Subscribe。
    let trusted_wb = run_probe_binary(
        &mock_exe,
        &paths.data_dir,
        &workspace,
        "workbench_session",
        "workbench",
    );
    assert_eq!(trusted_wb["grantedScope"].as_str(), Some("LocalOwner"));
    let create_str = trusted_wb["createResult"].as_str().unwrap_or_default();
    assert!(
        create_str.contains("SessionCreate("),
        "受托桌面应允许 SessionCreate: {trusted_wb}"
    );
    let sub_str = trusted_wb["subResult"].as_str().unwrap_or_default();
    assert!(
        !sub_str.contains("Unauthorized")
            && !sub_str.contains("SubscriptionClosed")
            && sub_str.contains("WatchUpdate"),
        "受托桌面应允许订阅会话摘要流: {trusted_wb}"
    );

    // 1.2 LocalBlobIngressEndpoint 强制忽略客户端自报 ownerClientId="remote:spoofed"，统一归属 local:owner。
    let blob_res = run_probe_binary(
        &mock_exe,
        &paths.data_dir,
        &workspace,
        "blob_ingress_spoof",
        "workbench",
    );
    assert_eq!(blob_res["ok"].as_bool(), Some(true));
    let staged_owner = blob_res["blob"]["ownerClientId"].as_str();
    assert_eq!(
        staged_owner,
        Some("local:owner"),
        "Blob 上行旁路必须忽略客户端自报 ID，实际响应: {blob_res}"
    );
    assert!(
        host.blob_lease_adapter()
            .release_ephemeral("ab1234567890cdef1234", "remote:spoofed")
            .is_err(),
        "严禁以伪造的 remote:spoofed 身份释放他人临时 Blob 租约"
    );
    let blob_path =
        blob_file_path(&host.paths().blobs_dir, "ab1234567890cdef1234").expect("blob path");
    assert!(blob_path.is_file(), "Blob 正文文件必须落盘在 blobs_dir");

    // 1.3 同一可执行文件若以 LocalAdminCli 握手，不得获得 LocalWorkbench，仅授予 LocalAdmin。
    let trusted_cli = run_probe_binary(
        &mock_exe,
        &paths.data_dir,
        &workspace,
        "workbench_session",
        "cli",
    );
    assert_eq!(trusted_cli["grantedScope"].as_str(), Some("LocalAdmin"));
    assert!(
        trusted_cli["createResult"]
            .as_str()
            .unwrap_or_default()
            .contains("Unauthorized"),
        "CLI 仅限 LocalAdmin 范围: {trusted_cli}"
    );

    // 1.4 复制同一二进制至未受托临时路径并伪造 LocalWorkbench 握手，必须降权为 LocalAdmin 并拒绝 SessionCreate/Subscribe。
    let untrusted_name = if cfg!(windows) {
        "untrusted-workbench.exe"
    } else {
        "untrusted-workbench"
    };
    let untrusted_exe = tmp.path.join(untrusted_name);
    fs::copy(&mock_exe, &untrusted_exe).expect("copy mock_exe to untrusted path");
    let spoofed_wb = run_probe_binary(
        &untrusted_exe,
        &paths.data_dir,
        &workspace,
        "workbench_session",
        "workbench",
    );
    assert_eq!(
        spoofed_wb["grantedScope"].as_str(),
        Some("LocalAdmin"),
        "未在白名单内的二进制伪造 LocalWorkbench 必须降权为 LocalAdmin: {spoofed_wb}"
    );
    assert!(
        spoofed_wb["createResult"]
            .as_str()
            .unwrap_or_default()
            .contains("Unauthorized"),
        "降权后的连接必须拒绝 SessionCreate: {spoofed_wb}"
    );
    assert!(
        spoofed_wb["subResult"]
            .as_str()
            .unwrap_or_default()
            .contains("Unauthorized"),
        "降权后的连接必须拒绝 Subscribe: {spoofed_wb}"
    );

    // 1.5 受管子进程树连接同一 LocalOwnerEndpoint 时，必须被物理隔离直接拒绝（不得完成握手）。
    let mut managed_probe = ManagedProcessSpec::new(&mock_exe);
    managed_probe.args.push("--role=ipc-workbench-probe".into());
    managed_probe.stdout = ProcessStdio::Piped;
    managed_probe.stderr = ProcessStdio::Piped;
    managed_probe.env_overrides.insert(
        "AURIGA_PROBE_DATA_DIR".to_owned(),
        paths.data_dir.display().to_string(),
    );
    managed_probe.env_overrides.insert(
        "AURIGA_PROBE_WORKSPACE".to_owned(),
        workspace.display().to_string(),
    );
    managed_probe.env_overrides.insert(
        "AURIGA_PROBE_MODE".to_owned(),
        "workbench_session".to_owned(),
    );
    managed_probe
        .env_overrides
        .insert("AURIGA_PROBE_KIND".to_owned(), "workbench".to_owned());
    let mut spawned = host
        .process_registry()
        .spawn_captured(&managed_probe)
        .expect("spawn managed probe");
    let mut stdout_buf = String::new();
    if let Some(mut out) = spawned.stdout.take() {
        let _ = out.read_to_string(&mut stdout_buf);
    }
    let exit_code = spawned
        .group
        .wait_timeout(Duration::from_secs(5))
        .expect("wait managed probe")
        .expect("managed probe must exit");
    assert!(
        exit_code != 0 && !stdout_buf.contains("LocalOwner"),
        "受管子进程树连接本机通道必须被拒绝，exit_code={exit_code}, stdout={stdout_buf}"
    );

    // 1.6 验证内建 InProcess 兼容通道在 M3-1 依然完好可用。
    let inproc_create = inproc
        .send_command_with_id(
            "inproc-create",
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("inproc-ok".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        )
        .await;
    assert!(
        matches!(inproc_create, Ok(CommandResponse::SessionCreate(_))),
        "InProcessHost 兼容通道在 M3-1 期间必须保持完好: {inproc_create:?}"
    );

    host.shutdown().await;

    // 组 2：空受托白名单组（等价无头默认无受托桌面二进制）必须拒绝任何外部进程伪造 LocalWorkbench。
    let tmp_empty = TempTestDir::new("daem014-empty-allowlist");
    let (paths_empty, ws_empty) = build_test_paths(&tmp_empty);
    let mut cfg_empty = HeadlessHostConfig::for_paths(paths_empty.clone()).expect("host config");
    cfg_empty.keyvault_prefer_hardware = false;
    cfg_empty.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg_empty.trusted_desktop_executables = Some(Vec::new());
    let host_empty = HeadlessHost::start(cfg_empty).expect("start empty allowlist host");

    let empty_wb = run_probe_binary(
        &mock_exe,
        &paths_empty.data_dir,
        &ws_empty,
        "workbench_session",
        "workbench",
    );
    assert_eq!(empty_wb["grantedScope"].as_str(), Some("LocalAdmin"));
    assert!(
        empty_wb["createResult"]
            .as_str()
            .unwrap_or_default()
            .contains("Unauthorized"),
        "空受托白名单必须拒绝 SessionCreate: {empty_wb}"
    );

    host_empty.shutdown().await;
}
