//! `auriga-host` M3-1 Tauri v2 桌面壳安全守卫、管道附着、`auriga-blob` 与 Release 启动基准测试（`DESK-002`~`DESK-005`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_contract::{
    CommandPayload, CommandResponse, EmptyCommandParams, SessionCreateParams, SessionPromptParams,
};
use auriga_control_plane::ports::blob::BlobLeasePort as _;
use auriga_host::blob_ingress::blob_ingress_endpoint_for_data_dir;
use auriga_host::desktop::attached_pipe::{AttachedClientConfig, AttachedOwnerClient};
use auriga_host::desktop::blob_protocol::{
    MAIN_ORIGIN, MAX_BLOB_RESPONSE_BYTES, handle_blob_request,
};
use auriga_host::desktop::security::{
    is_allowed_navigation_url, validate_capabilities_json, validate_csp_policy,
};
use auriga_host::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::{HostPaths, open_readonly_share_delete};
use auriga_transcript::blob_file_path;
use serde_json::Value;

use support::{TempTestDir, mock_harness_registry};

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

    // 1. 启动受控 HeadlessHost 并将当前测试可执行文件加入受托桌面路径白名单，校验热附着全契约。
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone());
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);

    let host = HeadlessHost::start(cfg).expect("start host");

    let disconnected = Arc::new(AtomicBool::new(false));
    let disconnect_reason = Arc::new(Mutex::new(None::<String>));
    let disc_flag = Arc::clone(&disconnected);
    let disc_msg = Arc::clone(&disconnect_reason);

    let attach_cfg = AttachedClientConfig::for_paths(paths.clone());
    let client = AttachedOwnerClient::connect_or_spawn(
        &attach_cfg,
        Some(Arc::new(move |reason| {
            disc_flag.store(true, Ordering::Release);
            if let Ok(mut g) = disc_msg.lock() {
                *g = Some(reason);
            }
        })),
    )
    .expect("热附着必须成功授予 LocalOwner");

    let boot = client.bootstrap_state();
    assert!(boot.connected);
    assert_eq!(boot.backing, "attached_owner_pipe");
    assert_eq!(boot.granted_scope, "local_owner");

    // HostStatus 指令往返。
    let status = client
        .send_command(
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("HostStatus via AttachedOwnerClient");
    assert!(matches!(status, CommandResponse::HostStatus(_)));

    // 初始关窗守卫为空闲。
    let idle_guard = client
        .query_close_guard(Duration::from_secs(5))
        .expect("idle close guard");
    assert!(!idle_guard.should_warn);
    assert_eq!(idle_guard.active_runs, 0);

    // 创建一个运行中任务（[SLOW_CANCEL]），校验 query_close_guard 返回 active_runs >= 1 && should_warn。
    let created = client
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.display().to_string(),
                harness_id: "mock".to_owned(),
                title: Some("close-guard-session".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("SessionCreate");
    let session_id = match created {
        CommandResponse::SessionCreate(res) => res.session_id,
        other => panic!("unexpected create response: {other:?}"),
    };
    let _prompt = client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id,
                text: "[SLOW_CANCEL] guard active check".to_owned(),
                attachment_blob_ids: Vec::new(),
            }),
            Duration::from_secs(5),
        )
        .expect("SessionPrompt accepted");

    let active_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let guard = client
            .query_close_guard(Duration::from_secs(3))
            .expect("active close guard");
        if guard.active_runs >= 1 && guard.should_warn {
            break;
        }
        assert!(
            Instant::now() < active_deadline,
            "运行中任务期间 query_close_guard 应触发提醒: {guard:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 校验通过 LocalBlobIngressEndpoint 暂存大附件并经 BlobLeasePort 归属 local:owner。
    let big_payload = vec![0x42_u8; 512 * 1024];
    let staged = client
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
    assert!(
        blob_file_path(&host.paths().blobs_dir, "desk002-blob-000001")
            .expect("blob path")
            .is_file()
    );
    assert!(
        host.blob_lease_adapter()
            .release_ephemeral("desk002-blob-000001", "local:owner")
            .is_ok()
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
    assert!(client.disconnect_notice().is_some());
    drop(client);

    // 2. 独占锁存在但通道不可达时，绝不私自删除或覆写 host.lock。
    let tmp_lock = TempTestDir::new("desk002-lock-safety");
    let (lock_paths, _) = build_test_paths(&tmp_lock);
    let held_lock =
        DirectoryLock::try_acquire(&lock_paths.lock_file, Some("stuck-daemon")).expect("hold lock");
    let lock_cfg = AttachedClientConfig {
        paths: lock_paths.clone(),
        daemon_exe: Some(PathBuf::from(env!("CARGO_BIN_EXE_auri"))),
        attach_deadline: Duration::from_millis(450),
    };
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

    // 3. 真实跨进程 auri-desktop --smoke-exit-after-ready 冷启动自动拉起 auri daemon + 关窗不杀 + 热附着。
    let debug_desktop = PathBuf::from(env!("CARGO_BIN_EXE_auri-desktop"));
    let debug_auri = PathBuf::from(env!("CARGO_BIN_EXE_auri"));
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

    // 确认关闭桌面窗口后，后台 auri daemon 仍保持运行（不随窗口退出而死）。
    let smoke_endpoint = LocalOwnerEndpoint::for_data_dir(&smoke_data).expect("smoke endpoint");
    assert!(
        LocalOwnerStream::try_connect(&smoke_endpoint).is_ok(),
        "桌面壳关窗退出后，后台守护进程应继续存活"
    );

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
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    let release_dir = repo_root.join("target").join("release");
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
        "DESK-003 前置失败：未找到 Release 桌面二进制 {}（请先执行 `npm run build:web && cargo build --release -p auriga-host --features desktop-shell --bin auri-desktop --bin auri --locked`）",
        desktop_bin.display()
    );
    assert!(
        daemon_bin.is_file(),
        "DESK-003 前置失败：未找到 Release 守护二进制 {}",
        daemon_bin.display()
    );

    // 5 轮冷启动样本：每轮从全新隔离 data/log 目录冷启 auri-desktop（自动拉起 auri daemon 并完成 WebView 首屏就绪）到 --smoke-exit-after-ready 退出。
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
        let (_attach_ms, first_ready_ms) = parse_smoke_metrics(&output.stdout);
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

    // 1. 真实加载并校验 crates/host/tauri.conf.json 中的 CSP 与 frontendDist。
    let tauri_conf_raw =
        fs::read_to_string(manifest_dir.join("tauri.conf.json")).expect("read tauri.conf.json");
    let tauri_conf: Value = serde_json::from_str(&tauri_conf_raw).expect("parse tauri.conf.json");
    let csp = tauri_conf["app"]["security"]["csp"]
        .as_str()
        .expect("app.security.csp must be string");
    validate_csp_policy(csp).expect("生产 tauri.conf.json CSP 必须符合封闭基线");
    assert_eq!(
        tauri_conf["build"]["frontendDist"].as_str(),
        Some("../../clients/apps/desktop-workbench/dist/web")
    );

    // 2. 真实加载并校验 crates/host/capabilities/main.json 最小权限白名单。
    let caps_raw = fs::read_to_string(manifest_dir.join("capabilities").join("main.json"))
        .expect("read capabilities/main.json");
    validate_capabilities_json(&caps_raw)
        .expect("生产 capabilities/main.json 必须通过最小权限检验");

    // 3. 验证反例均被守卫拒绝。
    assert!(validate_csp_policy("default-src 'self'; script-src 'self' 'unsafe-inline'").is_err());
    assert!(
        validate_capabilities_json(
            r#"{"windows":["main"],"permissions":["core:event:allow-listen","shell:allow-execute"]}"#
        )
        .is_err()
    );
    assert!(
        validate_capabilities_json(
            r#"{"windows":["main","extra"],"permissions":["core:event:allow-listen","core:event:allow-unlisten","allow-desktop-bootstrap-state","allow-desktop-send-frame","allow-desktop-stage-ephemeral-blob","allow-desktop-query-close-guard","allow-desktop-pick-directory"]}"#
        )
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
    let blobs_dir = tmp.sub("blobs");
    fs::create_dir_all(&blobs_dir).expect("create blobs_dir");

    let write_sample = |blob_id: &str, bytes: &[u8]| -> PathBuf {
        let p = blob_file_path(&blobs_dir, blob_id).expect("shard blob path");
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create shard dir");
        }
        fs::write(&p, bytes).expect("write sample blob");
        p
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

    // 6. LocalBlobIngressEndpoint 分配前超限防线（元数据 > 4096 B 拒绝、载荷声明 > 16 MiB 拒绝）。
    let tmp_ing = TempTestDir::new("desk005-ingress-guard");
    let (ing_paths, _) = build_test_paths(&tmp_ing);
    let self_exe = std::env::current_exe().expect("current test exe");
    let mut cfg = HeadlessHostConfig::for_paths(ing_paths.clone());
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);
    let host = HeadlessHost::start(cfg).expect("start ingress guard host");
    let ingress_ep = blob_ingress_endpoint_for_data_dir(&ing_paths.data_dir).expect("ingress ep");

    // 6.1 元数据头超 4096 B -> 直接拒绝，不分配超大缓冲。
    {
        let mut s = LocalOwnerStream::connect(&ingress_ep).expect("connect ingress meta limit");
        let bad_len = 8192_u32.to_be_bytes();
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
            "byteLen": 32 * 1024 * 1024_usize,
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

    host.shutdown().await;
}
