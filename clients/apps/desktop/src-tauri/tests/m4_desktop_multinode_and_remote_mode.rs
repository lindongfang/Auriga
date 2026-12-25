//! `auriga-node` M4 桌面多节点远程接入、`auriga-blob` 代理与方案 A+ 探活验收测试（`DESK-010`~`DESK-013`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

#[path = "../../../../../crates/node/tests/support/mod.rs"]
mod support;

#[path = "m4_desktop_multinode_and_remote_mode/remote_delivery.rs"]
mod remote_delivery;

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use auriga_client::blob_ingress::{
    blob_ingress_endpoint_for_data_dir, upload_ephemeral_blob_via_ingress,
};
use auriga_client::device_auth::format_fingerprint_grouped;
use auriga_desktop::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, DesktopClientSlot,
};
use auriga_desktop::desktop::blob_protocol::{MAIN_ORIGIN, handle_multinode_blob_request};
use auriga_desktop::desktop::client_config::{
    DesktopClientConfig, RemoteDisconnectCategory, RemoteNodeConnectionStatus, RemoteNodeSnapshot,
    SavedRemoteNode, desktop_client_config_path, load_desktop_client_config,
    save_desktop_client_config_atomic,
};
use auriga_desktop::desktop::remote_pool::{
    DesktopDeviceKeyPolicy, NoopRemoteEventEmitter, RemoteEventEmitter, RemoteNodePool,
    RemotePoolOptions, parse_pairing_code,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::redact_sensitive_text;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_node::test_support::{
    extract_cert_spki_der, inspect_and_build_custom_tls_config, sha256_hex,
};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_protocol::{
    ClientFrame, CommandPayload, CommandResponse, EmptyCommandParams, PairingRequestDecideParams,
    PairingRequestStatusWire, RemoteEnableParams, RemotePairingCodeParams, ServerFrame,
    SessionCreateParams, WelcomeFrame,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use support::{TempTestDir, assert_dir_zero_secret_occurrences, mock_harness_registry};

fn build_test_paths(root: &TempTestDir, tag: &str) -> (HostPaths, PathBuf) {
    let data_dir = root.sub(&format!("{tag}-data"));
    let log_dir = root.sub(&format!("{tag}-logs"));
    let workspace = root.sub(&format!("{tag}-ws"));
    fs::create_dir_all(&workspace).expect("create workspace");
    (
        HostPaths::from_data_dir(data_dir, log_dir).expect("from_data_dir"),
        workspace,
    )
}

fn start_test_host(paths: HostPaths) -> HeadlessHost {
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);
    HeadlessHost::start(cfg).expect("start HeadlessHost")
}

async fn enable_remote_gateway_on_host(host: &HeadlessHost) -> (String, String, String) {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let resp = admin
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams {
            listen_addr: Some("127.0.0.1:0".to_owned()),
            tls_cert_pem_path: None,
            tls_key_pem_path: None,
        }))
        .await
        .expect("RemoteEnable");
    let CommandResponse::RemoteEnable(status) = resp else {
        panic!("expected RemoteEnable response");
    };
    assert!(status.enabled);
    let listen_addr = status.listen_addr.expect("listen_addr");
    let spki = status.tls_spki_fingerprint.expect("spki");
    let node_id = admin.welcome_node_id.clone();
    (node_id, listen_addr, spki)
}

async fn issue_pairing_code_on_host(host: &HeadlessHost, advertise_url: Option<&str>) -> String {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let resp = admin
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: advertise_url.map(str::to_owned),
            ttl_seconds: Some(300),
        }))
        .await
        .expect("RemotePairingCode");
    let CommandResponse::RemotePairingCode(res) = resp else {
        panic!("expected RemotePairingCode response");
    };
    res.pairing_code
}

async fn decide_latest_pairing_on_host(host: &HeadlessHost, approve: bool) -> String {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let list_resp = admin
        .send_command(CommandPayload::PairingRequestsList(EmptyCommandParams {}))
        .await
        .expect("PairingRequestsList");
    let CommandResponse::PairingRequestsList(list) = list_resp else {
        panic!("expected PairingRequestsList");
    };
    let req = list.requests.first().expect("pending pairing request");
    let decide_resp = admin
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: req.request_id.clone(),
                approve,
                granted_role: None,
            },
        ))
        .await
        .expect("PairingRequestDecide");
    let CommandResponse::PairingRequestDecide(decided) = decide_resp else {
        panic!("expected PairingRequestDecide");
    };
    decided.request_id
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

struct RecordingRemoteEmitter {
    frames: Mutex<Vec<(String, ServerFrame)>>,
    states: Mutex<Vec<RemoteNodeSnapshot>>,
}

impl RecordingRemoteEmitter {
    fn new() -> Self {
        Self {
            frames: Mutex::new(Vec::new()),
            states: Mutex::new(Vec::new()),
        }
    }

    fn take_frames_for(&self, node_id: &str) -> Vec<ServerFrame> {
        self.frames
            .lock()
            .expect("frames lock")
            .iter()
            .filter(|(nid, _)| nid == node_id)
            .map(|(_, f)| f.clone())
            .collect()
    }
}

impl RemoteEventEmitter for RecordingRemoteEmitter {
    fn emit_remote_frame(&self, node_id: &str, _generation: u64, frame: &ServerFrame) {
        self.frames
            .lock()
            .expect("frames lock")
            .push((node_id.to_owned(), frame.clone()));
    }

    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        self.states
            .lock()
            .expect("states lock")
            .push(snapshot.clone());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_010_direct_local_startup_legacy_config_compat_and_reject_removed_mode_flag() {
    let desktop_bin = PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"));

    // 1. 全新空目录冷启动直启本机宿主（--smoke-exit-after-ready 退出 0，输出不含 mode 字段）。
    let tmp_empty = TempTestDir::new("desk010-empty-direct");
    let (empty_paths, _) = build_test_paths(&tmp_empty, "empty");

    let out_empty = Command::new(&desktop_bin)
        .args([
            "--data-dir",
            &empty_paths.data_dir.display().to_string(),
            "--log-dir",
            &empty_paths.log_dir.display().to_string(),
            "--smoke-exit-after-ready",
        ])
        .output()
        .expect("run auri-desktop on empty dir");
    assert!(
        out_empty.status.success(),
        "空目录冷启动必须直接拉起附着本机并退出 0: stderr={}",
        String::from_utf8_lossy(&out_empty.stderr)
    );
    let stdout_empty = String::from_utf8_lossy(&out_empty.stdout);
    let metrics_line = stdout_empty
        .lines()
        .find(|line| line.trim_start().starts_with('{'))
        .expect("smoke metrics json line");
    let metrics_json: serde_json::Value =
        serde_json::from_str(metrics_line).expect("parse smoke metrics");
    assert!(metrics_json.get("attachHandshakeMs").is_some());
    assert!(metrics_json.get("firstReadyMs").is_some());
    assert!(
        metrics_json.get("mode").is_none(),
        "DesktopBootstrapState 与冒烟指标不应再包含已移除的 mode 字段: {metrics_line}"
    );
    assert!(empty_paths.control_db.exists(), "直启应初始化 control.db");
    assert!(empty_paths.blobs_dir.is_dir(), "直启应初始化 blobs/");
    assert!(
        empty_paths.data_dir.join("webview-profile").is_dir(),
        "直启应初始化 webview-profile/"
    );
    let ep_empty = LocalOwnerEndpoint::for_data_dir(&empty_paths.data_dir).expect("ep");
    assert!(
        LocalOwnerStream::try_connect(&ep_empty).is_ok(),
        "空目录冷启动必须拉起存活守护进程"
    );
    // 冷启动拉起的守护进程仅信任 auri-desktop.exe；切换为测试宿主白名单实例继续验证连接池与身份初始化
    shutdown_daemon_and_wait(&empty_paths.data_dir, &empty_paths.log_dir);
    let host_empty = start_test_host(empty_paths.clone());

    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&empty_paths.data_dir, &empty_paths.log_dir)
            .expect("desktop roots"),
    );
    let attached = AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach");
    let boot = attached.bootstrap_state();
    assert!(boot.connected);
    assert_eq!(boot.backing, "attached_owner_pipe");
    assert_eq!(boot.granted_scope, "local_owner");
    assert!(boot.local_host.is_some());
    let local_slot = Arc::new(DesktopClientSlot::new(attach_cfg, Arc::new(attached), None));
    let mut kp = DesktopDeviceKeyPolicy::for_data_dir(&empty_paths.data_dir, true);
    kp.prefer_hardware = false;
    kp.isolated_namespace = Some("desk010-empty-direct".to_owned());
    let pool = RemoteNodePool::new(
        &empty_paths.data_dir,
        kp,
        Some(Arc::clone(&local_slot)),
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );
    let (ident, key_err) = pool.desktop_identity_snapshot();
    assert!(ident.is_some(), "构造后应初始化桌面设备身份: {key_err:?}");
    pool.shutdown();
    local_slot.close_current();
    host_empty.shutdown().await;

    // 2. 旧版含 startupMode 的 desktop_client.json 静默兼容、保留 remoteNodes 并在回写时清理。
    for legacy_mode in ["remote_only", "local_host"] {
        let tmp_legacy_cfg = TempTestDir::new(&format!("desk010-legacy-cfg-{legacy_mode}"));
        let (legacy_cfg_paths, _) = build_test_paths(&tmp_legacy_cfg, "cfg");
        fs::create_dir_all(&legacy_cfg_paths.data_dir).expect("mkdir cfg");
        let legacy_json = serde_json::json!({
            "schemaVersion": 1,
            "startupMode": legacy_mode,
            "remoteNodes": [
                {
                    "nodeId": "node_remote_compat_01",
                    "label": "LegacyRemote",
                    "url": "https://127.0.0.1:9443",
                    "spkiSha256": "ABCDEF01".repeat(8),
                    "addedAtMs": 1_700_000_000_000_i64
                }
            ]
        });
        fs::write(
            desktop_client_config_path(&legacy_cfg_paths.data_dir),
            serde_json::to_vec_pretty(&legacy_json).expect("serialize legacy"),
        )
        .expect("write legacy config");

        let loaded = load_desktop_client_config(&legacy_cfg_paths.data_dir)
            .expect("load legacy desktop_client.json");
        assert_eq!(loaded.remote_nodes.len(), 1);
        assert_eq!(loaded.remote_nodes[0].node_id, "node_remote_compat_01");
        assert_eq!(loaded.remote_nodes[0].spki_sha256, "abcdef01".repeat(8));

        if legacy_mode == "remote_only" {
            let out_compat = Command::new(&desktop_bin)
                .args([
                    "--data-dir",
                    &legacy_cfg_paths.data_dir.display().to_string(),
                    "--log-dir",
                    &legacy_cfg_paths.log_dir.display().to_string(),
                    "--smoke-exit-after-ready",
                ])
                .output()
                .expect("run auri-desktop with legacy remote_only config");
            assert!(
                out_compat.status.success(),
                "加载旧版 startupMode=remote_only 配置必须正常直启并退出 0: stderr={}",
                String::from_utf8_lossy(&out_compat.stderr)
            );
            shutdown_daemon_and_wait(&legacy_cfg_paths.data_dir, &legacy_cfg_paths.log_dir);
        }

        save_desktop_client_config_atomic(&legacy_cfg_paths.data_dir, &loaded).expect("resave");
        let rewritten = fs::read_to_string(desktop_client_config_path(&legacy_cfg_paths.data_dir))
            .expect("read rewritten");
        assert!(!rewritten.contains("startupMode"));
    }

    // 3. 老用户既有 control.db 目录正常直启附着本机宿主。
    let tmp_legacy_db = TempTestDir::new("desk010-legacy-db");
    let (legacy_paths, _) = build_test_paths(&tmp_legacy_db, "legacy");
    let seed_host = start_test_host(legacy_paths.clone());
    seed_host.shutdown().await;
    assert!(legacy_paths.control_db.exists());
    let out_legacy_db = Command::new(&desktop_bin)
        .args([
            "--data-dir",
            &legacy_paths.data_dir.display().to_string(),
            "--log-dir",
            &legacy_paths.log_dir.display().to_string(),
            "--smoke-exit-after-ready",
        ])
        .output()
        .expect("run auri-desktop on existing control.db dir");
    assert!(
        out_legacy_db.status.success(),
        "老库目录默认直启必须退出 0: stderr={}",
        String::from_utf8_lossy(&out_legacy_db.stderr)
    );
    shutdown_daemon_and_wait(&legacy_paths.data_dir, &legacy_paths.log_dir);

    // 4. 拒绝已移除的 --mode CLI 参数（返回退出码 2）且 --help 不含 --mode。
    for bad_args in [
        &["--mode", "remote-only"][..],
        &["--mode", "local-host"][..],
        &["--mode", "invalid-mode"][..],
        &["--mode"][..],
    ] {
        let out_bad = Command::new(&desktop_bin)
            .args(bad_args)
            .output()
            .expect("run removed --mode flag");
        assert_eq!(
            out_bad.status.code(),
            Some(2),
            "已移除参数 {bad_args:?} 必须返回退出码 2"
        );
    }
    let out_help = Command::new(&desktop_bin)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(out_help.status.success());
    assert!(
        !String::from_utf8_lossy(&out_help.stdout).contains("--mode"),
        "--help 输出不应再包含 --mode"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_011_multinode_2a_pairing_spki_pinning_loopback_and_redaction() {
    let tmp = TempTestDir::new("desk011-multinode");
    let (local_paths, _) = build_test_paths(&tmp, "local");
    let (remote_a_paths, ws_a) = build_test_paths(&tmp, "remote-a");
    let (remote_b_paths, ws_b) = build_test_paths(&tmp, "remote-b");
    let (client_paths, _) = build_test_paths(&tmp, "desktop-client");
    fs::create_dir_all(&client_paths.data_dir).expect("mkdir client");
    fs::create_dir_all(&client_paths.log_dir).expect("mkdir logs");

    let local_host = start_test_host(local_paths.clone());
    let remote_a = start_test_host(remote_a_paths);
    let remote_b = start_test_host(remote_b_paths);

    let (local_node_id, local_listen, local_spki) =
        enable_remote_gateway_on_host(&local_host).await;
    let (node_a_id, listen_a, spki_a) = enable_remote_gateway_on_host(&remote_a).await;
    let (node_b_id, listen_b, spki_b) = enable_remote_gateway_on_host(&remote_b).await;

    let code_a = issue_pairing_code_on_host(&remote_a, Some(&format!("https://{listen_a}"))).await;
    let code_b = issue_pairing_code_on_host(&remote_b, Some(&format!("wss://{listen_b}"))).await;
    let code_local =
        issue_pairing_code_on_host(&local_host, Some(&format!("https://{local_listen}"))).await;

    // 附着本机宿主并挂载 RemoteNodePool
    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&local_paths.data_dir, &local_paths.log_dir)
            .expect("desktop roots"),
    );
    let local_client = Arc::new(
        AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach local host"),
    );
    let local_slot = Arc::new(DesktopClientSlot::new(attach_cfg, local_client, None));

    let emitter = Arc::new(RecordingRemoteEmitter::new());
    let mut kp = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp.prefer_hardware = false;
    kp.isolated_namespace = Some("desk011-client".to_owned());

    let pool = RemoteNodePool::new(
        &client_paths.data_dir,
        kp,
        Some(Arc::clone(&local_slot)),
        Arc::clone(&emitter) as _,
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );

    let (ident, _) = pool.desktop_identity_snapshot();
    let desktop_dev_id = ident.expect("desktop identity").device_id;
    assert_ne!(
        desktop_dev_id, local_node_id,
        "桌面设备身份必须与本机 NodeIdentity 相互独立"
    );

    // 1. 配对码预览正负向检验（含 https:// / wss:// / IPv6 [::1] / 拒绝明文与畸形）。
    let prev_a = RemoteNodePool::preview_pairing_code(&code_a).expect("https preview");
    assert_eq!(prev_a.node_id, node_a_id);
    assert_eq!(
        prev_a.spki_grouped_fingerprint,
        format_fingerprint_grouped(&spki_a)
    );
    let prev_b = RemoteNodePool::preview_pairing_code(&code_b).expect("wss preview");
    assert_eq!(prev_b.node_id, node_b_id);

    let ipv6_code = format!(
        "auriga-pair:v1:{}",
        URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&serde_json::json!({
                "v": 1,
                "url": "https://[::1]:9443",
                "nodeId": "node_ipv6_demo",
                "spkiSha256": spki_a,
                "pairingToken": "tok_ipv6_secret_1234",
                "expiresAtMs": 1_900_000_000_000_i64,
            }))
            .expect("json")
        )
    );
    let parsed_ipv6 = parse_pairing_code(&ipv6_code).expect("ipv6 pairing code");
    assert_eq!(parsed_ipv6.authority, "[::1]:9443");
    assert_eq!(parsed_ipv6.server_host, "::1");

    for bad_url in [
        "http://127.0.0.1:9443",
        "ws://127.0.0.1:9443",
        "https://127.0.0.1:9443?x=1",
    ] {
        let bad = format!(
            "auriga-pair:v1:{}",
            URL_SAFE_NO_PAD.encode(
                serde_json::to_vec(&serde_json::json!({
                    "v": 1,
                    "url": bad_url,
                    "nodeId": node_a_id,
                    "spkiSha256": spki_a,
                    "pairingToken": "tok_bad_1234",
                    "expiresAtMs": 1_900_000_000_000_i64,
                }))
                .expect("json")
            )
        );
        assert!(RemoteNodePool::preview_pairing_code(&bad).is_err());
    }
    assert!(RemoteNodePool::preview_pairing_code("not-auriga-pair").is_err());

    // 错 pairingToken 提交返 401
    let wrong_tok_code = format!(
        "auriga-pair:v1:{}",
        URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&serde_json::json!({
                "v": 1,
                "url": format!("https://{listen_a}"),
                "nodeId": node_a_id,
                "spkiSha256": spki_a,
                "pairingToken": "wrong_pairing_token_value",
                "expiresAtMs": 1_900_000_000_000_i64,
            }))
            .expect("json")
        )
    );
    let err_401 = pool
        .submit_pairing_async(&wrong_tok_code, Some("WrongToken"))
        .await
        .expect_err("wrong pairingToken must return 401");
    assert!(err_401.contains("401"), "应报告 401 拒绝: {err_401}");

    // 自连拦截：将本机自身配对码提交配对立即拒绝
    let self_err = pool
        .submit_pairing_async(&code_local, Some("LocalLoop"))
        .await
        .expect_err("self loopback submit must fail");
    assert!(self_err.contains("self_loopback"));

    // 2. 完成节点 A（https://）与节点 B（wss://）2A 配对（含 Reject 对照与 Approve 上线）
    let saved_nodes = || {
        load_desktop_client_config(&client_paths.data_dir)
            .expect("read persisted nodes")
            .remote_nodes
    };
    let reject_sub = pool
        .submit_pairing_async(&code_a, Some("WillReject"))
        .await
        .expect("submit for reject");
    let reject_json = serde_json::to_string(&reject_sub).expect("serialize");
    assert!(!reject_json.contains("pollToken"));
    decide_latest_pairing_on_host(&remote_a, false).await;
    let rejected_poll = pool
        .poll_pairing_async(&reject_sub.pairing_session_id)
        .await
        .expect("poll rejected");
    assert_eq!(rejected_poll.status, PairingRequestStatusWire::Rejected);
    assert!(saved_nodes().is_empty(), "rejected pairing persisted");

    let sub_a = pool
        .submit_pairing_async(&code_a, Some("NodeA"))
        .await
        .expect("submit A");
    let pend_a = pool
        .poll_pairing_async(&sub_a.pairing_session_id)
        .await
        .expect("pending A");
    assert_eq!(pend_a.status, PairingRequestStatusWire::Pending);
    assert!(saved_nodes().is_empty(), "pending pairing persisted");
    decide_latest_pairing_on_host(&remote_a, true).await;
    let appr_a = pool
        .poll_pairing_async(&sub_a.pairing_session_id)
        .await
        .expect("approved A");
    assert_eq!(appr_a.status, PairingRequestStatusWire::Approved);
    let saved = saved_nodes();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].node_id, node_a_id);
    assert_eq!(saved[0].label, "NodeA");
    assert_eq!(saved[0].url, prev_a.url);
    assert_eq!(saved[0].spki_sha256, spki_a);

    let sub_b = pool
        .submit_pairing_async(&code_b, Some("NodeB"))
        .await
        .expect("submit B");
    decide_latest_pairing_on_host(&remote_b, true).await;
    let appr_b = pool
        .poll_pairing_async(&sub_b.pairing_session_id)
        .await
        .expect("approved B");
    assert_eq!(appr_b.status, PairingRequestStatusWire::Approved);
    for node_id in [&node_a_id, &node_b_id] {
        let snapshot = pool.node_snapshot(node_id).expect("approved node");
        assert_eq!(snapshot.granted_scope.as_deref(), Some("remote_client"));
    }

    // 校验本机 + 两台远程节点同时在线且会话指令隔离
    assert_eq!(
        pool.node_snapshot(&node_a_id).expect("A").status,
        RemoteNodeConnectionStatus::Connected
    );
    assert_eq!(
        pool.node_snapshot(&node_b_id).expect("B").status,
        RemoteNodeConnectionStatus::Connected
    );
    let send_t0 = Instant::now();
    pool.send_frame(
        &node_a_id,
        ClientFrame::Command {
            request_id: "req-a-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: ws_a.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("RemoteA-Session".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
        },
    )
    .await
    .expect("send frame A");
    let send_a_ms = send_t0.elapsed().as_millis();
    pool.send_frame(
        &node_b_id,
        ClientFrame::Command {
            request_id: "req-b-create".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: ws_b.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("RemoteB-Session".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
        },
    )
    .await
    .expect("send frame B");
    let send_b_ms = send_t0.elapsed().as_millis();

    let summarize_frames = |frames: &[ServerFrame]| -> Vec<String> {
        frames
            .iter()
            .map(|frame| match frame {
                ServerFrame::CommandResult { request_id, .. } => {
                    format!("CommandResult({request_id})")
                }
                ServerFrame::Welcome { .. } => "Welcome".to_owned(),
                ServerFrame::Goodbye { reason } => format!("Goodbye({reason:?})"),
                ServerFrame::WatchUpdate {
                    subscription_id, ..
                } => format!("WatchUpdate({subscription_id})"),
                ServerFrame::StreamDelta {
                    subscription_id, ..
                } => format!("StreamDelta({subscription_id})"),
                ServerFrame::StreamReset {
                    subscription_id, ..
                } => format!("StreamReset({subscription_id})"),
                ServerFrame::StreamLagged {
                    subscription_id, ..
                } => format!("StreamLagged({subscription_id})"),
                ServerFrame::SubscriptionRejected {
                    subscription_id, ..
                } => format!("SubscriptionRejected({subscription_id})"),
                ServerFrame::SubscriptionClosed {
                    subscription_id, ..
                } => format!("SubscriptionClosed({subscription_id})"),
            })
            .collect()
    };

    let dl = Instant::now() + Duration::from_secs(4);
    let mut a_ack_ms: Option<u128> = None;
    let mut b_ack_ms: Option<u128> = None;
    loop {
        let frames_a = emitter.take_frames_for(&node_a_id);
        let frames_b = emitter.take_frames_for(&node_b_id);
        if a_ack_ms.is_none()
            && frames_a.iter().any(|f| {
                matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id == "req-a-create")
            })
        {
            a_ack_ms = Some(send_t0.elapsed().as_millis());
        }
        if b_ack_ms.is_none()
            && frames_b.iter().any(|f| {
                matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id == "req-b-create")
            })
        {
            b_ack_ms = Some(send_t0.elapsed().as_millis());
        }
        if a_ack_ms.is_some() && b_ack_ms.is_some() {
            break;
        }
        assert!(
            Instant::now() < dl,
            "两台远程节点各自隔离命令响应超时: send_a_ms={send_a_ms} send_b_ms={send_b_ms} a_ack_ms={a_ack_ms:?} b_ack_ms={b_ack_ms:?} elapsed_ms={} node_a_frames={:?} node_b_frames={:?}",
            send_t0.elapsed().as_millis(),
            summarize_frames(&frames_a),
            summarize_frames(&frames_b)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    eprintln!(
        "DESK-011 send_a_ms={send_a_ms} send_b_ms={send_b_ms} a_ack_ms={a_ack_ms:?} b_ack_ms={b_ack_ms:?}"
    );

    assert_same_ids_isolated(&local_slot.current(), &pool, &node_b_id, &emitter).await;

    // 3. 异常分类与禁止盲目自动重连（auto_reconnect_attempts == 0）
    // 3a) SPKI 篡改拒连 -> TlsSpkiMismatch
    pool.upsert_saved_node(&auriga_desktop::desktop::client_config::SavedRemoteNode {
        node_id: "node_bad_spki".to_owned(),
        label: "BadSPKI".to_owned(),
        url: format!("https://{listen_a}"),
        spki_sha256: "ff".repeat(32),
        added_at_ms: 1_700_000_000_000,
    })
    .expect("save bad spki node");
    let _ = pool.connect_node_async("node_bad_spki").await;
    tokio::time::sleep(Duration::from_millis(450)).await;
    let bad_spki_snap = pool.node_snapshot("node_bad_spki").expect("bad spki snap");
    assert_eq!(
        bad_spki_snap.disconnect_category,
        Some(RemoteDisconnectCategory::TlsSpkiMismatch)
    );
    assert_eq!(bad_spki_snap.auto_reconnect_attempts, 0);

    // 3b) 本机相同 nodeId 自连拦截（强行注册同 local_node_id + local_listen） -> SelfLoopback
    pool.upsert_saved_node(&auriga_desktop::desktop::client_config::SavedRemoteNode {
        node_id: local_node_id.clone(),
        label: "Loopback".to_owned(),
        url: format!("https://{local_listen}"),
        spki_sha256: local_spki,
        added_at_ms: 1_700_000_000_000,
    })
    .expect("save loopback");
    let _ = pool.connect_node_async(&local_node_id).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let loop_snap = pool.node_snapshot(&local_node_id).expect("loopback snap");
    assert_eq!(
        loop_snap.disconnect_category,
        Some(RemoteDisconnectCategory::SelfLoopback)
    );
    assert_eq!(loop_snap.auto_reconnect_attempts, 0);

    // 3c) 撤销节点 A 上的本桌面设备 -> 实时断开转为 AuthRejected 且自动重连为 0
    {
        let mut admin_a = support::InProcessProtocolClient::connect_local_owner(&remote_a).await;
        admin_a
            .send_command(CommandPayload::DeviceRevoke(
                auriga_protocol::DeviceRevokeParams {
                    device_id: desktop_dev_id.clone(),
                },
            ))
            .await
            .expect("DeviceRevoke");
    }
    let rev_dl = Instant::now() + Duration::from_secs(4);
    loop {
        let snap = pool.node_snapshot(&node_a_id).expect("snap A");
        if snap.status == RemoteNodeConnectionStatus::Disconnected
            && snap.disconnect_category == Some(RemoteDisconnectCategory::AuthRejected)
        {
            break;
        }
        assert!(
            Instant::now() < rev_dl,
            "设备撤销后应实时断开转为 auth_rejected"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(
        pool.node_snapshot(&node_a_id)
            .expect("snap A")
            .auto_reconnect_attempts,
        0
    );

    // 3d) 停机节点 B 报 NetworkUnreachable
    remote_b.shutdown().await;
    let disc_b_dl = Instant::now() + Duration::from_secs(4);
    loop {
        let snap = pool.node_snapshot(&node_b_id).expect("snap B");
        if snap.status == RemoteNodeConnectionStatus::Disconnected {
            assert_eq!(
                snap.disconnect_category,
                Some(RemoteDisconnectCategory::NetworkUnreachable)
            );
            break;
        }
        assert!(
            Instant::now() < disc_b_dl,
            "节点 B 停机应报 network_unreachable"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 节点移除同步清理 desktop_client.json
    pool.remove_node(&node_b_id).expect("remove B");
    let reloaded_after_remove = load_desktop_client_config(&client_paths.data_dir).expect("reload");
    assert!(
        !reloaded_after_remove
            .remote_nodes
            .iter()
            .any(|n| n.node_id == node_b_id)
    );

    // 4. 全链路脱敏与 JSON 冒号形式验证
    let sample_err = format!(
        r#"{{"pairingToken":"ptok_secret_a1","pollToken":"poll_secret_b2","compactJws":"jws.secret.c3","code":"{code_a}"}}"#
    );
    let clean = redact_sensitive_text(&sample_err);
    assert!(!clean.contains("ptok_secret_a1"));
    assert!(!clean.contains("poll_secret_b2"));
    assert!(!clean.contains("jws.secret.c3"));
    assert!(!clean.contains(&code_a));

    let raw_parsed_a = parse_pairing_code(&code_a).expect("parse a");
    let secret_tok_a = raw_parsed_a.pairing_token.expose_secret().clone();
    assert_dir_zero_secret_occurrences(
        &client_paths.data_dir,
        &[&code_a, &code_b, &secret_tok_a, "BEGIN PRIVATE KEY"],
    );
    assert_dir_zero_secret_occurrences(
        &client_paths.log_dir,
        &[&code_a, &code_b, &secret_tok_a, "BEGIN PRIVATE KEY"],
    );
    assert_ne!(spki_b, "unused");

    pool.shutdown();
    local_slot.close_current();
    remote_a.shutdown().await;
    local_host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_012_multinode_blob_proxy_stage_routing_and_capabilities() {
    let tmp = TempTestDir::new("desk012-blob-proxy");
    let (local_paths, _) = build_test_paths(&tmp, "local");
    let (remote_paths, _) = build_test_paths(&tmp, "remote");
    let (client_paths, _) = build_test_paths(&tmp, "client");
    fs::create_dir_all(&client_paths.data_dir).expect("mkdir");

    let local_host = start_test_host(local_paths.clone());
    let remote_host = start_test_host(remote_paths.clone());
    let (remote_id, remote_listen, _) = enable_remote_gateway_on_host(&remote_host).await;
    let code_r =
        issue_pairing_code_on_host(&remote_host, Some(&format!("https://{remote_listen}"))).await;

    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&local_paths.data_dir, &local_paths.log_dir)
            .expect("desktop roots"),
    );
    let local_client =
        Arc::new(AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach local"));
    let local_node_id = local_client.bootstrap_state().node_id;
    let local_slot = Arc::new(DesktopClientSlot::new(attach_cfg, local_client, None));

    let mut kp = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp.prefer_hardware = false;
    kp.isolated_namespace = Some("desk012-client".to_owned());
    let pool = RemoteNodePool::new(
        &client_paths.data_dir,
        kp,
        Some(Arc::clone(&local_slot)),
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );
    let (ident, _) = pool.desktop_identity_snapshot();
    let desktop_dev_id = ident.expect("ident").device_id;

    let sub = pool
        .submit_pairing_async(&code_r, Some("NodeR"))
        .await
        .expect("submit");
    decide_latest_pairing_on_host(&remote_host, true).await;
    let poll_r = pool
        .poll_pairing_async(&sub.pairing_session_id)
        .await
        .expect("poll approved");
    assert_eq!(poll_r.status, PairingRequestStatusWire::Approved);

    // 配对并连接完成后再写入本机与远端测试 Blob，避免审批临时连接断开触发 release_owner_leases 清理临时租约。
    let mut png_bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    png_bytes.extend_from_slice(&[0x41_u8; 256]);
    let local_ingress =
        blob_ingress_endpoint_for_data_dir(&local_paths.data_dir).expect("local ing");
    upload_ephemeral_blob_via_ingress(
        &local_ingress,
        "local-png-00000001",
        "image/png",
        &png_bytes,
        600,
        Duration::from_secs(5),
    )
    .expect("stage local png");

    let remote_ingress =
        blob_ingress_endpoint_for_data_dir(&remote_paths.data_dir).expect("remote ing");
    // TRNS-040：本机工作台暂存的租约不授予另一台访问设备。
    upload_ephemeral_blob_via_ingress(
        &remote_ingress,
        "remote-local-00001",
        "image/png",
        &png_bytes,
        600,
        Duration::from_secs(5),
    )
    .expect("stage different owner's png");
    let denied = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{remote_id}/remote-local-00001"),
        None,
    )
    .await
    .expect("owner mismatch");
    assert_eq!(denied.status, 404);
    let svg_secret_marker = "REMOTE_SVG_NEVER_CACHE_TO_DISK_MARKER";
    for (id, mime, body) in [
        ("remote-png-0000001", "image/png", png_bytes.clone()),
        (
            "remote-svg-0000001",
            "image/svg+xml",
            format!("<svg><text>{svg_secret_marker}</text></svg>").into_bytes(),
        ),
        (
            "remote-htm-0000001",
            "text/html",
            b"<!DOCTYPE html><script>alert(1)</script>".to_vec(),
        ),
    ] {
        let lease = pool
            .stage_remote_blob_async(&remote_id, id, mime, bytes::Bytes::from(body))
            .await
            .expect("stage over signed channel");
        assert!(lease.owner_client_id.contains(&desktop_dev_id));
    }

    assert!(
        auriga_node::test_support::blob_file_path(&remote_paths.blobs_dir, "remote-png-0000001")
            .expect("path")
            .is_file(),
        "remote-png-0000001 必须已存在于 remote_paths.blobs_dir"
    );
    let r_snap = pool
        .node_snapshot(&remote_id)
        .expect("remote_id must exist in pool");
    assert_eq!(r_snap.status, RemoteNodeConnectionStatus::Connected);

    // 1. 兼容路径、/nodes/<local>/、远端全量、offset-0 Range、非 0 offset Range PNG（含 local_slot=None 防御对照返 404）
    let r_none_local = handle_multinode_blob_request(
        None,
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/local-png-00000001",
        None,
    )
    .await
    .expect("none local slot");
    assert_eq!(r_none_local.status, 404);

    let r_legacy = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        "/local-png-00000001",
        None,
    )
    .await
    .expect("legacy local");
    assert_eq!(r_legacy.status, 200);

    let r_local_node = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{local_node_id}/local-png-00000001"),
        None,
    )
    .await
    .expect("local by node");
    assert_eq!(r_local_node.status, 200);

    let r_remote_full = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{remote_id}/remote-png-0000001"),
        None,
    )
    .await
    .expect("remote full");
    assert_eq!(r_remote_full.status, 200);
    assert!(
        r_remote_full
            .headers
            .iter()
            .any(|(k, v)| *k == "Content-Type" && v == "image/png")
    );

    let r_remote_offset0 = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{remote_id}/remote-png-0000001"),
        Some("bytes=0-63"),
    )
    .await
    .expect("remote range 0");
    assert_eq!(r_remote_offset0.status, 206);
    assert!(
        r_remote_offset0
            .headers
            .iter()
            .any(|(k, v)| *k == "Content-Type" && v == "image/png")
    );

    let r_remote_nonzero = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{remote_id}/remote-png-0000001"),
        Some("bytes=8-127"),
    )
    .await
    .expect("remote nonzero offset");
    assert_eq!(r_remote_nonzero.status, 206);
    assert!(
        r_remote_nonzero
            .headers
            .iter()
            .any(|(k, v)| *k == "Content-Type" && v == "image/png"),
        "非 0 偏移 206 图片分片绝不能被魔数嗅探误降级: {:?}",
        r_remote_nonzero.headers
    );

    let check_paths = |value: &str| {
        let clean = value.replace('\\', "/");
        for root in [
            &local_paths.data_dir,
            &remote_paths.data_dir,
            &client_paths.data_dir,
        ] {
            assert!(
                !clean.contains(&root.to_string_lossy().replace('\\', "/")),
                "private directory in attachment metadata"
            );
        }
    };
    // 2. 主动载荷 SVG / HTML 强降级与安全响应头
    for id in ["remote-svg-0000001", "remote-htm-0000001"] {
        let resp = handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{remote_id}/{id}"),
            None,
        )
        .await
        .expect("active payload");
        for (_, value) in &resp.headers {
            check_paths(value);
        }
        assert_eq!(resp.status, 200);
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Content-Type" && v == "text/plain; charset=utf-8")
        );
        assert!(
            resp.headers
                .iter()
                .any(|(k, v)| *k == "Cache-Control" && v == "no-store")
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
    }

    // 确认远端 Blob 绝不落盘到本地桌面数据或日志目录
    assert_dir_zero_secret_occurrences(&client_paths.data_dir, &[svg_secret_marker]);
    assert_dir_zero_secret_occurrences(&client_paths.log_dir, &[svg_secret_marker]);

    // 3. 越权/穿越/未知节点拦截
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            false,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{remote_id}/remote-png-0000001"),
            None,
        )
        .await
        .expect("non-main")
        .status,
        403
    );
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &["https://evil.example"],
            &format!("/nodes/{remote_id}/remote-png-0000001"),
            None,
        )
        .await
        .expect("bad origin")
        .status,
        403
    );
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{remote_id}/..%2fsecret"),
            None,
        )
        .await
        .expect("traversal")
        .status,
        400
    );
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            "/nodes/unknown_node_xyz/remote-png-0000001",
            None,
        )
        .await
        .expect("unknown node")
        .status,
        404
    );

    // 4. 上行附件按节点分流至远端并校验 >16 MiB 拦截
    let staged = pool
        .stage_remote_blob_async(
            &remote_id,
            "upload-remote-00001",
            "text/plain",
            bytes::Bytes::from_static(b"hello remote blob upload"),
        )
        .await
        .expect("stage remote blob");
    assert_eq!(staged.blob_id, "upload-remote-00001");
    assert!(staged.owner_client_id.contains(&desktop_dev_id));
    let metadata = serde_json::to_value(&staged).expect("stage metadata");
    for value in metadata
        .as_object()
        .expect("object")
        .values()
        .filter_map(serde_json::Value::as_str)
    {
        check_paths(value);
    }
    assert_eq!(staged.sha256_hex, sha256_hex(b"hello remote blob upload"));

    let too_big = vec![0x42_u8; 16 * 1024 * 1024 + 1];
    assert!(
        pool.stage_remote_blob_async(
            &remote_id,
            "upload-too-big-0001",
            "application/octet-stream",
            bytes::Bytes::from(too_big),
        )
        .await
        .is_err()
    );

    // 5. 断开与撤销后立即拒绝拉取远端 Blob（503 / 403）
    {
        let mut admin_r = support::InProcessProtocolClient::connect_local_owner(&remote_host).await;
        admin_r
            .send_command(CommandPayload::DeviceRevoke(
                auriga_protocol::DeviceRevokeParams {
                    device_id: desktop_dev_id.clone(),
                },
            ))
            .await
            .expect("revoke device on remote_host");
    }
    let rev_dl = Instant::now() + Duration::from_secs(4);
    while pool.node_snapshot(&remote_id).expect("snap").status
        == RemoteNodeConnectionStatus::Connected
    {
        assert!(Instant::now() < rev_dl, "撤销后远端节点应立即断开");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{remote_id}/remote-png-0000001"),
            None,
        )
        .await
        .expect("revoked blob")
        .status,
        403
    );

    pool.disconnect_node(&remote_id);
    assert_eq!(
        handle_multinode_blob_request(
            Some(local_slot.as_ref()),
            &pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{remote_id}/remote-png-0000001"),
            None,
        )
        .await
        .expect("disconnected blob")
        .status,
        503
    );

    // 6. 自定义 PEM 证书只读预检工具（合规提取叶 SPKI、坏 PEM 脱敏拒绝）
    let pem_dir = tmp.sub("pem-inspect");
    fs::create_dir_all(&pem_dir).expect("mkdir pem");
    let kp = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("kp");
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .expect("params")
        .self_signed(&kp)
        .expect("self signed");
    let cert_p = pem_dir.join("cert.pem");
    let key_p = pem_dir.join("key.pem");
    let bad_p = pem_dir.join("bad_key.pem");
    fs::write(&cert_p, der_to_pem("CERTIFICATE", cert.der().as_ref())).expect("write cert");
    fs::write(&key_p, der_to_pem("PRIVATE KEY", &kp.serialize_der())).expect("write key");
    fs::write(
        &bad_p,
        "-----BEGIN PRIVATE KEY-----\nBROKEN_SECRET_BODY\n-----END PRIVATE KEY-----",
    )
    .expect("write bad key");

    let inspected = inspect_and_build_custom_tls_config(&cert_p, &key_p).expect("valid custom tls");
    assert_eq!(inspected.spki_fingerprint_hex.len(), 64);
    let bad_err =
        inspect_and_build_custom_tls_config(&cert_p, &bad_p).expect_err("bad key must fail");
    assert!(!bad_err.contains("BROKEN_SECRET_BODY"));

    pool.shutdown();
    local_slot.close_current();
    remote_host.shutdown().await;
    local_host.shutdown().await;
}

/// 可控 TCP 半开中继代理：`blackhole` 置位后静默丢弃对端数据并保持连接挂起（制造真实半开连接）。
struct ControllableHalfOpenProxy {
    listen_addr: SocketAddr,
    blackhole: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

impl ControllableHalfOpenProxy {
    async fn start(upstream: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind proxy");
        let listen_addr = listener.local_addr().expect("proxy addr");
        let blackhole = Arc::new(AtomicBool::new(false));
        let bh_loop = Arc::clone(&blackhole);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut client_tcp, _)) = listener.accept().await else {
                    break;
                };
                let Ok(mut server_tcp) = tokio::net::TcpStream::connect(upstream).await else {
                    continue;
                };
                let bh = Arc::clone(&bh_loop);
                tokio::spawn(async move {
                    let (mut cr, mut cw) = client_tcp.split();
                    let (mut sr, mut sw) = server_tcp.split();
                    let c2s = async {
                        let mut buf = [0_u8; 4096];
                        while let Ok(n) = cr.read(&mut buf).await {
                            if n == 0 {
                                break;
                            }
                            if !bh.load(Ordering::Acquire) && sw.write_all(&buf[..n]).await.is_err()
                            {
                                break;
                            }
                        }
                    };
                    let s2c = async {
                        let mut buf = [0_u8; 4096];
                        while let Ok(n) = sr.read(&mut buf).await {
                            if n == 0 {
                                break;
                            }
                            if !bh.load(Ordering::Acquire) && cw.write_all(&buf[..n]).await.is_err()
                            {
                                break;
                            }
                        }
                    };
                    tokio::join!(c2s, s2c);
                });
            }
        });

        Self {
            listen_addr,
            blackhole,
            task,
        }
    }

    fn set_blackhole(&self, enabled: bool) {
        self.blackhole.store(enabled, Ordering::Release);
    }
}

impl Drop for ControllableHalfOpenProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_013_scheme_a_plus_single_flight_probe_and_fallback() {
    let tmp = TempTestDir::new("desk013-probe");
    let (paths_a, _) = build_test_paths(&tmp, "host-a");
    let (paths_b, _) = build_test_paths(&tmp, "host-b");
    let (client_paths, _) = build_test_paths(&tmp, "client");
    fs::create_dir_all(&client_paths.data_dir).expect("mkdir");

    let host_a = start_test_host(paths_a);
    let host_b = start_test_host(paths_b);
    let (id_a, listen_a_raw, _) = enable_remote_gateway_on_host(&host_a).await;
    let (id_b, listen_b, _) = enable_remote_gateway_on_host(&host_b).await;

    let upstream_a: SocketAddr = listen_a_raw.parse().expect("parse listen_a");
    let proxy_a = ControllableHalfOpenProxy::start(upstream_a).await;

    let code_a =
        issue_pairing_code_on_host(&host_a, Some(&format!("https://{}", proxy_a.listen_addr)))
            .await;
    let code_b = issue_pairing_code_on_host(&host_b, Some(&format!("https://{listen_b}"))).await;

    let mut kp = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp.prefer_hardware = false;
    kp.isolated_namespace = Some("desk013-client".to_owned());

    // 测试路由监听初始化失败静默降级分支（使用 simulated_net_watch_error）。
    let pool = RemoteNodePool::new(
        &client_paths.data_dir,
        kp,
        None,
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions {
            regular_ping_interval: Duration::from_secs(60),
            probe_timeout: Duration::from_millis(600),
            probe_recent_skip: Duration::from_millis(250),
            simulated_net_watch_error: Some("模拟容器禁用 AF_NETLINK".to_owned()),
        },
    );

    let sub_a = pool
        .submit_pairing_async(&code_a, Some("ProxyA"))
        .await
        .expect("sub A");
    decide_latest_pairing_on_host(&host_a, true).await;
    pool.poll_pairing_async(&sub_a.pairing_session_id)
        .await
        .expect("poll A");

    let sub_b = pool
        .submit_pairing_async(&code_b, Some("HealthyB"))
        .await
        .expect("sub B");
    decide_latest_pairing_on_host(&host_b, true).await;
    pool.poll_pairing_async(&sub_b.pairing_session_id)
        .await
        .expect("poll B");

    let gen_a_initial = pool.node_snapshot(&id_a).expect("A").connection_generation;
    let gen_b_initial = pool.node_snapshot(&id_b).expect("B").connection_generation;

    // 等过 250ms 最近入站抑制窗
    tokio::time::sleep(Duration::from_millis(320)).await;

    // 1. 墙钟回拨绝不误触发；正向 >5s 跳变准确触发半开探活断开节点 A 而保留节点 B
    let base_sys = SystemTime::now();
    let base_mono = Instant::now();
    assert!(!pool.check_wall_clock_jump(base_sys - Duration::from_secs(10), base_mono));
    assert_eq!(
        pool.node_snapshot(&id_a).expect("A").status,
        RemoteNodeConnectionStatus::Connected
    );

    proxy_a.set_blackhole(true);
    let jumped = pool.check_wall_clock_jump(
        base_sys + Duration::from_secs(12),
        base_mono + Duration::from_secs(1),
    );
    assert!(jumped);

    let dl1 = Instant::now() + Duration::from_secs(3);
    while pool.node_snapshot(&id_a).expect("A").status == RemoteNodeConnectionStatus::Connected {
        assert!(
            Instant::now() < dl1,
            "墙钟正向跳变后半开节点 A 应在短超时内断开"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        pool.node_snapshot(&id_b).expect("B").connection_generation,
        gen_b_initial,
        "健康节点 B 必须保持原连接代数零中断"
    );

    // 恢复代理等待自动重连上线
    proxy_a.set_blackhole(false);
    let rec_dl = Instant::now() + Duration::from_secs(5);
    while pool.node_snapshot(&id_a).expect("A").status != RemoteNodeConnectionStatus::Connected {
        assert!(Instant::now() < rec_dl, "代理恢复后节点 A 应自动重连上线");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    assert!(
        pool.send_frame_for_generation(
            &id_a,
            gen_a_initial,
            ClientFrame::Unsubscribe {
                subscription_id: "stale".into()
            }
        )
        .await
        .is_err()
    );
    // 2. 连续 5 次调用 probe_all_connections 严格受 single-flight 钳制（对节点 B 仅增发 1 次 Ping）
    tokio::time::sleep(Duration::from_millis(320)).await;
    proxy_a.set_blackhole(true);
    let ping_b_before = pool.ping_sent_count(&id_b);
    for _ in 0..5 {
        pool.probe_all_connections();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let dl2 = Instant::now() + Duration::from_secs(3);
    while pool.node_snapshot(&id_a).expect("A").status == RemoteNodeConnectionStatus::Connected {
        assert!(Instant::now() < dl2, "IPC 主动探活应快速断开半开节点 A");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        pool.ping_sent_count(&id_b) - ping_b_before,
        1,
        "200ms 内连续 5 次触发探活必须被 single-flight 合并为仅 1 次 Ping"
    );
    assert_eq!(
        pool.node_snapshot(&id_b).expect("B").connection_generation,
        gen_b_initial
    );

    // 恢复节点 A
    proxy_a.set_blackhole(false);
    let rec_dl2 = Instant::now() + Duration::from_secs(5);
    while pool.node_snapshot(&id_a).expect("A").status != RemoteNodeConnectionStatus::Connected {
        assert!(Instant::now() < rec_dl2);
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    // 3. NetworkChangeSink 路由变更脉冲独立触发半开探活断开节点 A 而健康节点 B 零中断
    tokio::time::sleep(Duration::from_millis(320)).await;
    proxy_a.set_blackhole(true);
    pool.test_network_sink_handle().on_network_changed();
    let dl3 = Instant::now() + Duration::from_secs(3);
    while pool.node_snapshot(&id_a).expect("A").status == RemoteNodeConnectionStatus::Connected {
        assert!(Instant::now() < dl3, "路由变更脉冲应快速识别半开节点 A");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        pool.node_snapshot(&id_b).expect("B").connection_generation,
        gen_b_initial
    );

    pool.shutdown();
    host_a.shutdown().await;
    host_b.shutdown().await;
}

fn der_to_pem(label: &str, der: &[u8]) -> String {
    use std::fmt::Write as _;
    let b64 = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    let _ = writeln!(out, "-----END {label}-----");
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn desk_011_012_wss_256k_frame_limit_and_blob_2mib_stream_413_bounds() {
    use futures_util::{SinkExt as _, StreamExt as _};
    use http::{Request as HttpReq, Response as HttpResp, StatusCode};
    use http_body_util::Full;
    use hyper::body::Incoming;
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper_util::rt::TokioIo;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[derive(Default)]
    struct Delays {
        requests: std::sync::atomic::AtomicUsize,
        status: std::sync::atomic::AtomicU16,
        polls: std::sync::atomic::AtomicUsize,
        blobs: std::sync::atomic::AtomicUsize,
        close_first: tokio::sync::Notify,
        received: tokio::sync::Notify,
        deny: tokio::sync::Notify,
    }

    let (acceptor, spki_hex) = test_tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let mock_node_id = "node_bounds_test_server".to_owned();
    let node_id_srv = mock_node_id.clone();

    let srv_task = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let acc = acceptor.clone();
            let nid = node_id_srv.clone();
            tokio::spawn(async move {
                let Ok(tls) = acc.accept(tcp).await else {
                    return;
                };
                let io = TokioIo::new(tls);
                let svc = service_fn(move |req: HttpReq<Incoming>| {
                    let nid = nid.clone();
                    async move {
                        let path = req.uri().path().to_owned();
                        if path == "/api/access/v1/ws" {
                            let ws_key = req
                                .headers()
                                .get("sec-websocket-key")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_owned();
                            let accept = derive_accept_key(ws_key.as_bytes());
                            let upgraded = hyper::upgrade::on(req);
                            tokio::spawn(async move {
                                if let Ok(up) = upgraded.await {
                                    let mut ws =
                                        tokio_tungstenite::WebSocketStream::from_raw_socket(
                                            TokioIo::new(up),
                                            Role::Server,
                                            None,
                                        )
                                        .await;
                                    let _ = ws.next().await; // read Hello
                                    let welcome = ServerFrame::Welcome {
                                        welcome: WelcomeFrame {
                                            node_id: nid,
                                            protocol_version: auriga_protocol::PROTOCOL_VERSION,
                                            product_version: "0.1.0".to_owned(),
                                            granted_scope:
                                                auriga_protocol::AccessScope::RemoteClient,
                                            accepted_features: Vec::new(),
                                        },
                                    };
                                    let _ = ws
                                        .send(Message::Text(
                                            serde_json::to_string(&welcome).unwrap().into(),
                                        ))
                                        .await;
                                    // 发送超过 256 KiB 的控制帧检验客户端强制截断
                                    let huge =
                                        "X".repeat(auriga_protocol::MAX_CONTROL_FRAME_BYTES + 4096);
                                    let _ = ws.send(Message::Text(huge.into())).await;
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                }
                            });
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::SWITCHING_PROTOCOLS)
                                    .header("Upgrade", "websocket")
                                    .header("Connection", "Upgrade")
                                    .header("Sec-WebSocket-Accept", accept)
                                    .body(Full::new(bytes::Bytes::new()))
                                    .unwrap(),
                            );
                        }

                        if path.starts_with("/api/access/v1/blobs/") {
                            // 返回超过 2 MiB 的响应体（含超大字节流），验证桌面代理流式 413 保护
                            let huge_body = vec![b'A'; 2 * 1024 * 1024 + 4096];
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::OK)
                                    .header("Content-Type", "text/plain; charset=utf-8")
                                    .body(Full::new(bytes::Bytes::from(huge_body)))
                                    .unwrap(),
                            );
                        }

                        Ok::<_, std::convert::Infallible>(
                            HttpResp::builder()
                                .status(StatusCode::NOT_FOUND)
                                .body(Full::new(bytes::Bytes::new()))
                                .unwrap(),
                        )
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(io, svc)
                    .with_upgrades()
                    .await;
            });
        }
    });

    let tmp = TempTestDir::new("desk-bounds");
    let (client_paths, _) = build_test_paths(&tmp, "client");
    fs::create_dir_all(&client_paths.data_dir).expect("mkdir");
    let mut kp_pol = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp_pol.prefer_hardware = false;
    kp_pol.isolated_namespace = Some("desk-bounds".to_owned());

    let pool = RemoteNodePool::new(
        &client_paths.data_dir,
        kp_pol,
        None,
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );

    // 1. 验证 >2 MiB Blob 代理截断返 413
    pool.upsert_saved_node(&SavedRemoteNode {
        node_id: mock_node_id.clone(),
        label: "BoundsServer".to_owned(),
        url: format!("https://{addr}"),
        spki_sha256: spki_hex,
        added_at_ms: 1_700_000_000_000,
    })
    .expect("upsert");

    let _ = pool.connect_node_async(&mock_node_id).await;
    // 客户端连入后会立刻收到 >256 KiB 帧并被拒为 ProtocolIncompatible
    let dl = Instant::now() + Duration::from_secs(3);
    loop {
        let snap = pool.node_snapshot(&mock_node_id).expect("snap");
        if snap.status == RemoteNodeConnectionStatus::Disconnected
            && snap.disconnect_category == Some(RemoteDisconnectCategory::ProtocolIncompatible)
        {
            assert_eq!(snap.auto_reconnect_attempts, 0);
            break;
        }
        assert!(
            Instant::now() < dl,
            "客户端应拒收 >256 KiB 下行帧并报 protocol_incompatible: {snap:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 再切回一个不立即发超大 WS 帧的路径测试 >2 MiB Blob 413（通过直接使节点进入连接态或单独端口？
    // 上面同一个 srv_task 在 path == /ws 若加查询区分太麻烦，我们直接连向另一监听器测试 2MiB Blob 413）。
    pool.shutdown();
    srv_task.abort();

    // 2. 专用测试 >2 MiB Blob 413（不向 WS 发送超大帧）
    let (acc2, spki2_hex) = test_tls_acceptor();
    let lis2 = TcpListener::bind("127.0.0.1:0").await.expect("bind2");
    let addr2 = lis2.local_addr().expect("addr2");
    let nid2 = "node_blob_413_server".to_owned();
    let lis_b = TcpListener::bind("127.0.0.1:0").await.expect("bind B");
    let addr_b = lis_b.local_addr().expect("B");
    let nid2_srv = nid2.clone();

    let delays = Arc::new(Delays::default());
    let server_delays = Arc::clone(&delays);
    let srv2 = tokio::spawn(async move {
        loop {
            let (tcp, nid) = tokio::select! {
                r=lis2.accept()=>(r.expect("A").0,nid2_srv.clone()),
                r=lis_b.accept()=>(r.expect("B").0,"node-b".to_owned()),
            };
            let acc = acc2.clone();
            let delays = Arc::clone(&server_delays);
            tokio::spawn(async move {
                let Ok(tls) = acc.accept(tcp).await else {
                    return;
                };
                let io = TokioIo::new(tls);
                let svc = service_fn(move |req: HttpReq<Incoming>| {
                    let nid = nid.clone();
                    let delays = Arc::clone(&delays);
                    async move {
                        let path = req.uri().path().to_owned();
                        if path == "/api/access/v1/ws" {
                            let ws_key = req
                                .headers()
                                .get("sec-websocket-key")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_owned();
                            let accept = derive_accept_key(ws_key.as_bytes());
                            let upgraded = hyper::upgrade::on(req);
                            tokio::spawn(async move {
                                if let Ok(up) = upgraded.await {
                                    let mut ws =
                                        tokio_tungstenite::WebSocketStream::from_raw_socket(
                                            TokioIo::new(up),
                                            Role::Server,
                                            None,
                                        )
                                        .await;
                                    let _ = ws.next().await;
                                    let attempt = delays.requests.fetch_add(1, Ordering::SeqCst);
                                    if attempt == 1 {
                                        tokio::time::sleep(Duration::from_millis(500)).await;
                                    }
                                    let welcome = ServerFrame::Welcome {
                                        welcome: WelcomeFrame {
                                            node_id: nid,
                                            protocol_version: auriga_protocol::PROTOCOL_VERSION,
                                            product_version: "0.1.0".to_owned(),
                                            granted_scope:
                                                auriga_protocol::AccessScope::RemoteClient,
                                            accepted_features: Vec::new(),
                                        },
                                    };
                                    let _ = ws
                                        .send(Message::Text(
                                            serde_json::to_string(&welcome).unwrap().into(),
                                        ))
                                        .await;
                                    if attempt == 0 {
                                        delays.close_first.notified().await;
                                    } else {
                                        let _ = ws.next().await;
                                    }
                                }
                            });
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::SWITCHING_PROTOCOLS)
                                    .header("Upgrade", "websocket")
                                    .header("Connection", "Upgrade")
                                    .header("Sec-WebSocket-Accept", accept)
                                    .body(http_body_util::Either::Left(Full::new(
                                        bytes::Bytes::new(),
                                    )))
                                    .unwrap(),
                            );
                        }
                        if path == "/api/access/v1/pair" {
                            return Ok(HttpResp::builder().status(202).body(http_body_util::Either::Left(Full::new(bytes::Bytes::from_static(br#"{"requestId":"pending-1","pollToken":"test-poll","status":"pending","expiresAtMs":1900000000000}"#)))).unwrap());
                        }
                        if path == "/api/access/v1/pair/pending-1" {
                            delays.polls.fetch_add(1, Ordering::SeqCst);
                            return Ok(HttpResp::builder()
                                .status(delays.status.load(Ordering::SeqCst))
                                .body(http_body_util::Either::Left(Full::new(
                                    bytes::Bytes::from_static(b"private-marker"),
                                )))
                                .unwrap());
                        }
                        if path == "/api/access/v1/blobs"
                            || path == "/api/access/v1/blobs/delayed-blob-001"
                        {
                            let upload = path == "/api/access/v1/blobs";
                            delays.blobs.fetch_add(1, Ordering::SeqCst);
                            delays.received.notify_one();
                            delays.deny.notified().await;
                            let status = delays.status.load(Ordering::SeqCst);
                            let body: &'static [u8] = if upload {
                                br#"{"blobId":"delayed-blob-001","byteLen":1,"expiresAtMs":1900000000000}"#
                            } else {
                                b"x"
                            };
                            return Ok(HttpResp::builder()
                                .status(status)
                                .body(http_body_util::Either::Left(Full::new(
                                    bytes::Bytes::from_static(body),
                                )))
                                .unwrap());
                        }
                        if path == "/api/access/v1/blobs/late-auth-0000001" {
                            delays.received.notify_one();
                            delays.deny.notified().await;
                            return Ok(HttpResp::builder()
                                .status(StatusCode::UNAUTHORIZED)
                                .body(http_body_util::Either::Left(Full::new(bytes::Bytes::new())))
                                .unwrap());
                        }
                        if path == "/api/access/v1/blobs/chunked-huge-00001" {
                            let chunks = (0..35).map(|_| {
                                Ok::<_, std::convert::Infallible>(hyper::body::Frame::data(
                                    bytes::Bytes::from(vec![b'C'; 64 * 1024]),
                                ))
                            });
                            let stream_body =
                                http_body_util::StreamBody::new(futures_util::stream::iter(chunks));
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::OK)
                                    .header("Content-Type", "text/plain; charset=utf-8")
                                    .body(http_body_util::Either::Right(stream_body))
                                    .unwrap(),
                            );
                        }
                        if path == "/api/access/v1/blobs/range-oob-00000001" {
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                                    .header("Content-Range", "bytes */16")
                                    .body(http_body_util::Either::Left(Full::new(
                                        bytes::Bytes::new(),
                                    )))
                                    .unwrap(),
                            );
                        }
                        if path.starts_with("/api/access/v1/blobs/") {
                            let huge_body = vec![b'B'; 2 * 1024 * 1024 + 4096];
                            return Ok::<_, std::convert::Infallible>(
                                HttpResp::builder()
                                    .status(StatusCode::OK)
                                    .header("Content-Type", "text/plain; charset=utf-8")
                                    .body(http_body_util::Either::Left(Full::new(
                                        bytes::Bytes::from(huge_body),
                                    )))
                                    .unwrap(),
                            );
                        }
                        Ok::<_, std::convert::Infallible>(
                            HttpResp::builder()
                                .status(StatusCode::NOT_FOUND)
                                .body(http_body_util::Either::Left(Full::new(bytes::Bytes::new())))
                                .unwrap(),
                        )
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(io, svc)
                    .with_upgrades()
                    .await;
            });
        }
    });

    let mut kp_pol2 = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp_pol2.prefer_hardware = false;
    kp_pol2.isolated_namespace = Some("desk-bounds-2".to_owned());
    let pool2 = RemoteNodePool::new(
        &client_paths.data_dir,
        kp_pol2,
        None,
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );
    pool2
        .upsert_saved_node(&SavedRemoteNode {
            node_id: nid2.clone(),
            label: "Blob413".to_owned(),
            url: format!("https://{addr2}"),
            spki_sha256: spki2_hex.clone(),
            added_at_ms: 1_700_000_000_000,
        })
        .expect("upsert2");
    pool2.connect_node_async(&nid2).await.expect("connect nid2");
    let resp_413 = pool2
        .fetch_blob_proxy_async(&nid2, "huge-blob-00000001", None, MAIN_ORIGIN)
        .await;
    assert_eq!(resp_413.status, 413);

    // 验证无 Content-Length 分块流累加超过 2 MiB 时同样中止返回 413，且 Range 越界准确透传 416 与 Content-Range
    let resp_chunked_413 = pool2
        .fetch_blob_proxy_async(&nid2, "chunked-huge-00001", None, MAIN_ORIGIN)
        .await;
    assert_eq!(resp_chunked_413.status, 413);

    let resp_416 = pool2
        .fetch_blob_proxy_async(
            &nid2,
            "range-oob-00000001",
            Some("bytes=100-200"),
            MAIN_ORIGIN,
        )
        .await;
    assert_eq!(resp_416.status, 416);
    assert!(
        resp_416
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("Content-Range") && v == "bytes */16")
    );

    let remote = Arc::clone(&pool2);
    let node = nid2.clone();
    let pending = tokio::spawn(async move {
        remote
            .fetch_blob_proxy_async(&node, "late-auth-0000001", None, MAIN_ORIGIN)
            .await
    });
    tokio::time::timeout(Duration::from_secs(3), delays.received.notified())
        .await
        .expect("download started");
    delays.close_first.notify_one();
    let end = Instant::now() + Duration::from_secs(3);
    while pool2.node_snapshot(&nid2).expect("node").status
        != RemoteNodeConnectionStatus::Disconnected
    {
        assert!(Instant::now() < end, "first connection did not close");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // 手动握手延迟超过第一档自动重连退避时间，旧任务不能抢占。
    let manual = pool2.connect_node_async(&nid2).await;
    delays.deny.notify_one();
    assert_eq!(pending.await.expect("download").status, 403);
    let current = pool2.node_snapshot(&nid2).expect("node");
    assert_eq!(
        (
            manual.is_ok(),
            delays.requests.load(Ordering::SeqCst),
            current.status
        ),
        (true, 2, RemoteNodeConnectionStatus::Connected)
    );
    assert_eq!(
        current.connection_generation,
        manual.expect("manual").connection_generation
    );
    // 申请端只查询一次。失效会话必须在本地清除。
    let code = format!(
        "auriga-pair:v1:{}",
        URL_SAFE_NO_PAD.encode(
            serde_json::json!({
                "v":1,"url":format!("https://{addr2}"),"nodeId":nid2,"spkiSha256":spki2_hex,
                "pairingToken":"test-submit","expiresAtMs":1_900_000_000_000_i64,
            })
            .to_string()
        )
    );
    for status in [401, 404] {
        delays.status.store(status, Ordering::SeqCst);
        let id = pool2
            .submit_pairing_async(&code, None)
            .await
            .expect("submit")
            .pairing_session_id;
        let before = delays.polls.load(Ordering::SeqCst);
        let error = pool2.poll_pairing_async(&id).await.expect_err("rejected");
        assert!(error.contains(&status.to_string()) && !error.contains("private-marker"));
        assert!(pool2.poll_pairing_async(&id).await.is_err());
        assert_eq!(delays.polls.load(Ordering::SeqCst), before + 1);
    }

    // 独立监听第二个节点，确认 A 的授权失败不影响 B。
    pool2
        .upsert_saved_node(&SavedRemoteNode {
            node_id: "node-b".into(),
            label: "B".into(),
            url: format!("https://{addr_b}"),
            spki_sha256: spki2_hex,
            added_at_ms: 1_700_000_000_000,
        })
        .expect("node B");
    let b = pool2.connect_node_async("node-b").await.expect("B");
    for upload in [false, true] {
        for (replace, status) in [
            (true, if upload { 201 } else { 200 }),
            (true, 401),
            (true, 403),
            (false, 401),
            (false, 403),
        ] {
            delays.status.store(status, Ordering::SeqCst);
            let before = delays.blobs.load(Ordering::SeqCst);
            let old = pool2
                .node_snapshot(&nid2)
                .expect("old")
                .connection_generation;
            let request = async {
                if upload {
                    let error = pool2
                        .stage_remote_blob_async(
                            &nid2,
                            "delayed-blob-001",
                            "text/plain",
                            bytes::Bytes::from_static(b"x"),
                        )
                        .await
                        .expect_err("not accepted");
                    if status == 201 {
                        assert!(error.contains("连接已更换"));
                    } else {
                        assert!(error.contains(&status.to_string()));
                    }
                } else {
                    let response = pool2
                        .fetch_blob_proxy_async(&nid2, "delayed-blob-001", None, MAIN_ORIGIN)
                        .await;
                    assert_eq!(response.status, if status == 200 { 503 } else { 403 });
                    assert!(response.body.is_empty());
                }
            };
            let transition = async {
                tokio::time::timeout(Duration::from_secs(3), delays.received.notified())
                    .await
                    .expect("started");
                if replace {
                    pool2.disconnect_node(&nid2);
                    let new = pool2.connect_node_async(&nid2).await.expect("reconnect");
                    assert_ne!(new.connection_generation, old);
                }
                delays.deny.notify_one();
            };
            tokio::join!(request, transition);
            let a = pool2.node_snapshot(&nid2).expect("A");
            if replace {
                assert_eq!(a.status, RemoteNodeConnectionStatus::Connected);
            } else {
                assert_eq!(a.status, RemoteNodeConnectionStatus::Disconnected);
                assert_eq!(
                    a.disconnect_category,
                    Some(RemoteDisconnectCategory::AuthRejected)
                );
                pool2.connect_node_async(&nid2).await.expect("restore");
            }
            let other = pool2.node_snapshot("node-b").expect("B");
            assert_eq!(other.connection_generation, b.connection_generation);
            assert_eq!(other.status, RemoteNodeConnectionStatus::Connected);
            assert_eq!(delays.blobs.load(Ordering::SeqCst), before + 1);
        }
    }
    pool2.shutdown();
    srv2.abort();
    let _ = srv2.await;
}

#[test]
fn desk_021_window_and_bootstrap_share_one_device_key() {
    let tmp = TempTestDir::new("desk021-device");
    let (paths, _) = build_test_paths(&tmp, "device");
    paths.prepare_storage_dirs().expect("storage");
    let mut policy = DesktopDeviceKeyPolicy::for_data_dir(&paths.data_dir, true);
    policy.prefer_hardware = false;
    policy.isolated_namespace = Some("desk021-device".to_owned());
    let pool = RemoteNodePool::for_window(
        &paths.data_dir,
        policy,
        None,
        Arc::new(NoopRemoteEventEmitter),
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    );
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let read_key = || {
            barrier.wait();
            pool.ensure_device_key().expect("desktop key")
        };
        let startup = scope.spawn(read_key);
        let bootstrap = read_key();
        let initialized = startup.join().expect("startup");
        assert!(Arc::ptr_eq(&initialized, &bootstrap));
    });
    pool.shutdown();
}

async fn assert_same_ids_isolated(
    local: &AttachedOwnerClient,
    pool: &RemoteNodePool,
    remote: &str,
    emitter: &RecordingRemoteEmitter,
) {
    use auriga_protocol::{
        CommandOutcome, SessionListParams, SubscriptionTarget, WatchState, WatchTopic,
    };
    let generation = pool
        .node_snapshot(remote)
        .expect("connected")
        .connection_generation;
    let oversized = ClientFrame::Command {
        request_id: "x".repeat(auriga_protocol::MAX_CONTROL_FRAME_BYTES),
        command: CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }),
    };
    assert!(
        pool.send_frame_for_generation(remote, generation, oversized)
            .await
            .expect_err("oversized")
            .contains("未发送")
    );
    for frame in [
        ClientFrame::Subscribe {
            subscription_id: "same-watch".into(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        },
        ClientFrame::Command {
            request_id: "same-list".into(),
            command: CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }),
        },
    ] {
        local.send_frame(frame.clone()).expect("local");
        pool.send_frame_for_generation(remote, generation, frame)
            .await
            .expect("remote");
    }
    let complete = |frames: &[ServerFrame], count: usize| {
        let mut watch = false;
        let mut reply = false;
        for f in frames {
            match f {
                ServerFrame::WatchUpdate {
                    subscription_id,
                    state: WatchState::SessionsSummary(list),
                    ..
                } if subscription_id == "same-watch" => {
                    assert_eq!(list.len(), count);
                    watch = true;
                }
                ServerFrame::CommandResult {
                    request_id,
                    outcome:
                        CommandOutcome::Ok {
                            response: CommandResponse::SessionList(list),
                        },
                } if request_id == "same-list" => {
                    assert_eq!(list.sessions.len(), count);
                    reply = true;
                }
                _ => {}
            }
        }
        watch && reply
    };
    let mut local_frames = Vec::new();
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        local_frames.extend(local.drain_inbound_frames());
        if complete(&local_frames, 0) && complete(&emitter.take_frames_for(remote), 1) {
            break;
        }
        assert!(Instant::now() < end, "same-id watch or result missing");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let cancel = ClientFrame::Unsubscribe {
        subscription_id: "same-watch".into(),
    };
    local.send_frame(cancel.clone()).expect("cancel local");
    pool.send_frame_for_generation(remote, generation, cancel)
        .await
        .expect("cancel remote");
}

fn test_tls_acceptor() -> (tokio_rustls::TlsAcceptor, String) {
    use rustls::ServerConfig;
    use rustls::pki_types::PrivateKeyDer;
    use tokio_rustls::TlsAcceptor;
    let kp = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("kp");
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .expect("params")
        .self_signed(&kp)
        .expect("self signed");
    let cert_der = cert.der().clone();
    let spki_der = extract_cert_spki_der(cert_der.as_ref()).expect("spki");
    let spki_hex = sha256_hex(&spki_der);

    let key_der = PrivateKeyDer::try_from(kp.serialize_der()).expect("key der");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut srv_cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .expect("single cert");
    srv_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(srv_cfg));

    (acceptor, spki_hex)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dcn_009_wss_replays_only_watch_and_applied_cursor() {
    tokio::time::timeout(Duration::from_secs(10), run_recovery_probe())
        .await
        .expect("recovery timeout");
}

async fn run_recovery_probe() {
    use auriga_protocol::{
        AccessScope, ClientKind, CursorStreamFrame, DeltaMergeMode, DeviceAssertion,
        SessionListParams, StreamResumeCursor, SubscriptionTarget, TimelineEventStamp,
        TimelineGeneration, WatchState, WatchTopic,
    };
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message;
    let (acceptor, pin) = test_tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let authority = listener.local_addr().expect("addr").to_string();
    let g = TimelineGeneration::new(1, 1);
    let stamp = move |seq| {
        TimelineEventStamp::try_new_anchor(g, std::num::NonZeroU64::new(seq).expect("seq"))
            .expect("stamp")
    };
    let delta = move |seq| ServerFrame::StreamDelta {
        subscription_id: "stream".into(),
        frame: CursorStreamFrame {
            stream_id: "session".into(),
            stamp: stamp(seq),
            merge_mode: DeltaMergeMode::Append,
            coalesced: false,
            delta: serde_json::from_str(
                r#"{"itemKey":"k","kind":"assistant_message","turnIndex":0,"isComplete":false}"#,
            )
            .expect("delta"),
        },
    };
    let cursor = move |resume_cursor| SubscriptionTarget::CursorStream {
        stream_id: "session".into(),
        resume_cursor,
    };
    let watch = SubscriptionTarget::Watch {
        topic: WatchTopic::SessionsSummary,
    };
    let expected_watch = watch.clone();
    let update = |revision| ServerFrame::WatchUpdate {
        subscription_id: "watch".into(),
        state: WatchState::SessionsSummary(vec![]),
        revision,
    };
    let server = tokio::spawn(async move {
        for resumed in [false, true] {
            let (tcp, _) = listener.accept().await.expect("accept");
            let tls = acceptor.accept(tcp).await.expect("tls");
            let ws = tokio_tungstenite::accept_async(tls).await.expect("ws");
            let (mut tx, mut rx) = ws.split();
            let mut frames = (&mut rx).map(|m| {
                serde_json::from_str::<ClientFrame>(m.expect("read").to_text().expect("text"))
                    .expect("decode")
            });
            let encode =
                |frame| Message::Text(serde_json::to_string(&frame).expect("encode").into());
            assert!(matches!(
                frames.next().await,
                Some(ClientFrame::Hello {
                    device_assertion: Some(_),
                    ..
                })
            ));
            tx.send(encode(ServerFrame::Welcome {
                welcome: WelcomeFrame {
                    node_id: "probe".into(),
                    protocol_version: auriga_protocol::PROTOCOL_VERSION,
                    product_version: "test".into(),
                    granted_scope: AccessScope::RemoteClient,
                    accepted_features: vec![],
                },
            }))
            .await
            .expect("welcome");
            assert_eq!(
                frames.next().await,
                Some(ClientFrame::Subscribe {
                    subscription_id: "stream".into(),
                    target: cursor(resumed.then_some(StreamResumeCursor {
                        generation: g,
                        last_event_seq: 5
                    }))
                })
            );
            assert_eq!(
                frames.next().await,
                Some(ClientFrame::Subscribe {
                    subscription_id: "watch".into(),
                    target: expected_watch.clone()
                })
            );
            tx.send(encode(update(if resumed { 1 } else { 10 })))
                .await
                .expect("watch");
            for seq in [5, 6] {
                tx.send(encode(delta(seq))).await.expect("delta");
            }
            if resumed {
                assert_eq!(
                    frames.next().await,
                    Some(ClientFrame::Unsubscribe {
                        subscription_id: "watch".into()
                    })
                );
            } else {
                assert!(
                    matches!(frames.next().await,Some(ClientFrame::Command{request_id,..}) if request_id=="once")
                );
                // 接收命令后直接丢弃连接，不发送回执。
            }
        }
    });
    let connect = || async {
        let opened = auriga_client::remote::connect(
            &authority,
            "localhost",
            &pin,
            "probe",
            ClientKind::RemoteSessionClient,
            || {
                Some(DeviceAssertion {
                    device_id: "test".into(),
                    compact_jws: "test".into(),
                })
            },
        )
        .await
        .expect("connect");
        auriga_client::Client::from(opened)
    };
    let mut client = connect().await;
    client
        .subscribe("stream".into(), cursor(None))
        .await
        .expect("stream");
    client
        .subscribe("watch".into(), watch)
        .await
        .expect("watch");
    assert_eq!(client.next().await, Ok(update(10)));
    assert_eq!(client.next().await, Ok(delta(5)));
    assert!(client.applied("stream", stamp(5)));
    assert_eq!(client.next().await, Ok(delta(6)));
    client
        .command(
            "once".into(),
            CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }),
        )
        .await
        .expect("command");
    assert_eq!(client.next().await, Err(auriga_client::Error::Closed));
    let mut fresh = client.reconnect(connect().await).await.expect("resume");
    assert_eq!(fresh.sent_frames(), 2);
    assert_eq!(fresh.next().await, Ok(update(1)));
    assert_eq!(fresh.next().await, Ok(delta(6)));
    fresh.unsubscribe("watch").await.expect("unsubscribe");
    server.await.expect("server assertions");
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crt_002_wss_frame_limit_ping_and_protocol_failure() {
    use auriga_client::remote::{ConnectFailure, pump::run_ws_pump_loop};
    use auriga_protocol::{
        AccessScope, ClientKind, DeviceAssertion, MAX_CONTROL_FRAME_BYTES, WatchState,
    };
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_util::sync::CancellationToken;
    let (acceptor, pin) = test_tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address").to_string();
    let watch = || ServerFrame::WatchUpdate {
        subscription_id: "w".into(),
        state: WatchState::SessionsSummary(vec![]),
        revision: 1,
    };
    for pump in [true, false] {
        for malformed in [true, false] {
            let server = async {
                let (tcp, _) = listener.accept().await.expect("accept");
                let tls = acceptor.accept(tcp).await.expect("tls");
                let mut ws = tokio_tungstenite::accept_async(tls).await.expect("ws");
                let hello = ws.next().await.expect("first").expect("hello");
                assert!(matches!(
                    serde_json::from_str::<ClientFrame>(hello.to_text().expect("text")),
                    Ok(ClientFrame::Hello { .. })
                ));
                let welcome = ServerFrame::Welcome {
                    welcome: WelcomeFrame {
                        node_id: "probe".into(),
                        protocol_version: auriga_protocol::PROTOCOL_VERSION,
                        product_version: "test".into(),
                        granted_scope: AccessScope::RemoteClient,
                        accepted_features: vec![],
                    },
                };
                ws.send(Message::Text(
                    serde_json::to_string(&welcome).expect("encode").into(),
                ))
                .await
                .expect("welcome");
                ws.send(Message::Ping(bytes::Bytes::from_static(b"check")))
                    .await
                    .expect("ping");
                assert!(
                    matches!(ws.next().await,Some(Ok(Message::Pong(data))) if data.as_ref()==b"check")
                );
                let mut text = serde_json::to_string(&watch()).expect("encode");
                text.push_str(&" ".repeat(MAX_CONTROL_FRAME_BYTES - text.len()));
                ws.send(Message::Text(text.clone().into()))
                    .await
                    .expect("boundary");
                let invalid = if malformed {
                    "invalid-private-marker".into()
                } else {
                    text + " "
                };
                // 超限消息头到达就可能触发断开，剩余正文不保证写完。
                if let Err(err) = ws.send(Message::Text(invalid.into())).await {
                    assert!(
                        !malformed && matches!(err, tokio_tungstenite::tungstenite::Error::Io(_))
                    );
                }
            };
            let consumer = async {
                let opened = auriga_client::remote::connect(
                    &addr,
                    "localhost",
                    &pin,
                    "probe",
                    ClientKind::RemoteSessionClient,
                    || {
                        Some(DeviceAssertion {
                            device_id: "test".into(),
                            compact_jws: "test".into(),
                        })
                    },
                )
                .await
                .expect("connect");
                let (mut socket, _) = opened.into_parts();
                let error = if pump {
                    let (_tx, rx) = tokio::sync::mpsc::channel(1);
                    let count = std::cell::Cell::new(0);
                    let failure = run_ws_pump_loop(
                        |f| {
                            assert_eq!(f, &watch());
                            count.set(count.get() + 1);
                        },
                        || 0,
                        socket,
                        rx,
                        CancellationToken::new(),
                        CancellationToken::new(),
                        Arc::default(),
                        Arc::default(),
                        Arc::default(),
                        Duration::from_secs(30),
                        Duration::from_secs(2),
                    )
                    .await
                    .expect("disconnect");
                    assert_eq!(count.get(), 1);
                    failure
                } else {
                    assert_eq!(socket.receive().await.expect("boundary"), watch());
                    socket.receive().await.expect_err("protocol")
                };
                assert!(
                    matches!(error,ConnectFailure::ProtocolIncompatible(msg) if !msg.contains("private-marker"))
                );
            };
            Box::pin(tokio::time::timeout(Duration::from_secs(8), async {
                tokio::join!(server, consumer);
            }))
            .await
            .expect("roundtrip");
        }
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crt_002_wss_handshake_deadline_and_cancelled_read() {
    use auriga_client::remote::ConnectFailure;
    use auriga_protocol::{AccessScope, ClientKind, DeviceAssertion};
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message;
    let (acceptor, pin) = test_tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address").to_string();
    for version in [
        None,
        Some(auriga_protocol::PROTOCOL_VERSION + 1),
        Some(auriga_protocol::PROTOCOL_VERSION),
    ] {
        let peer = async {
            let (tcp, _) = listener.accept().await.expect("accept");
            let tls = acceptor.accept(tcp).await.expect("tls");
            let mut ws = tokio_tungstenite::accept_async(tls).await.expect("ws");
            let hello = ws.next().await.expect("first").expect("hello");
            assert!(matches!(
                serde_json::from_str::<ClientFrame>(hello.to_text().expect("text")),
                Ok(ClientFrame::Hello { .. })
            ));
            if let Some(protocol_version) = version {
                let welcome = ServerFrame::Welcome {
                    welcome: WelcomeFrame {
                        node_id: "probe".into(),
                        protocol_version,
                        product_version: "test".into(),
                        granted_scope: AccessScope::RemoteClient,
                        accepted_features: vec![],
                    },
                };
                ws.send(Message::Text(
                    serde_json::to_string(&welcome).expect("encode").into(),
                ))
                .await
                .expect("welcome");
            }
            assert!(
                !matches!(ws.next().await, Some(Ok(Message::Text(_)))),
                "unexpected second frame"
            );
        };
        let client = async {
            let start = Instant::now();
            let result = auriga_client::remote::connect(
                &addr,
                "localhost",
                &pin,
                "probe",
                ClientKind::RemoteSessionClient,
                || {
                    Some(DeviceAssertion {
                        device_id: "test".into(),
                        compact_jws: "test".into(),
                    })
                },
            )
            .await;
            match version {
                None => {
                    assert!(matches!(result, Err(ConnectFailure::Network(_))));
                    assert!(start.elapsed() >= Duration::from_millis(4900));
                }
                Some(auriga_protocol::PROTOCOL_VERSION) => {
                    let (mut connection, _) = result.expect("connected").into_parts();
                    assert!(
                        tokio::time::timeout(Duration::from_millis(100), connection.receive())
                            .await
                            .is_err()
                    );
                    assert_eq!(
                        connection
                            .send(&ClientFrame::Unsubscribe {
                                subscription_id: "stale".into()
                            })
                            .await,
                        Err(auriga_client::Error::Closed)
                    );
                }
                Some(_) => assert!(matches!(
                    result,
                    Err(ConnectFailure::ProtocolIncompatible(_))
                )),
            }
        };
        Box::pin(tokio::time::timeout(Duration::from_secs(8), async {
            tokio::join!(peer, client);
        }))
        .await
        .expect("bounded handshake");
    }
}
