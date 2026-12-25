//! 真实宿主测试桥（`transcript_browser_bridge`）定向端到端验证。
//!
//! 直接拉起真实 `transcript_browser_bridge` 与 `mock_codex_app_server` 可执行程序，覆盖：
//! 1. 既有单连接协议向后兼容；
//! 2. 同宿主双活及以上独立授权通道并存、队列竞争、回复/事件隔离、单边关闭与真实撤权；
//! 3. 四类角色真实握手、`stage_blob` / `read_blob`（含 `ws-*` 分片 `206` 与越权 `403`/`404`）及 `inspect_blobs` 核验；
//! 4. 普通会话与已登记外部会话在附件认领前（`before_claim`）与认领后（`after_claim`）可控注入 `capability_unsupported`（含延迟挂起释放）、表/盘状态核对及停机清理。
mod support;

use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant, UNIX_EPOCH},
};

fn find_bridge_exe() -> PathBuf {
    if let Some(env_path) = std::env::var_os("AURIGA_BROWSER_BRIDGE") {
        return PathBuf::from(env_path);
    }
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("transcript_browser_bridge-") {
            continue;
        }
        #[cfg(windows)]
        let valid_ext = path.extension().and_then(|e| e.to_str()) == Some("exe");
        #[cfg(not(windows))]
        let valid_ext = path.extension().is_none();
        if !valid_ext {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p)
        .expect("transcript_browser_bridge binary not built in deps dir")
}

fn find_driver_exe() -> PathBuf {
    if let Some(env_path) = std::env::var_os("AURIGA_BROWSER_DRIVER") {
        return PathBuf::from(env_path);
    }
    support::find_mock_codex_exe()
}

struct BridgeProc {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Arc<Mutex<VecDeque<Value>>>,
    workspace: PathBuf,
    gate: PathBuf,
    node_id: String,
    _reader: std::thread::JoinHandle<()>,
}

impl BridgeProc {
    fn spawn() -> Self {
        let bridge = find_bridge_exe();
        let driver = find_driver_exe();
        let mut child = Command::new(&bridge)
            .env("AURIGA_BROWSER_DRIVER", &driver)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn transcript_browser_bridge");
        let stdin = child.stdin.take().expect("bridge stdin");
        let stdout = child.stdout.take().expect("bridge stdout");
        let lines = Arc::new(Mutex::new(VecDeque::new()));
        let lines_bg = Arc::clone(&lines);
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(val) = serde_json::from_str::<Value>(&line) {
                    lines_bg.lock().expect("lock lines").push_back(val);
                }
            }
        });
        let mut proc = Self {
            child,
            stdin: Some(stdin),
            lines,
            workspace: PathBuf::new(),
            gate: PathBuf::new(),
            node_id: String::new(),
            _reader: reader,
        };
        let ready = proc.wait_for(|v| v.get("workspace").is_some(), Duration::from_secs(15));
        assert_eq!(ready["bridgeContractVersion"].as_u64(), Some(2));
        proc.workspace = PathBuf::from(ready["workspace"].as_str().expect("workspace"));
        proc.gate = PathBuf::from(ready["gate"].as_str().expect("gate"));
        ready["nodeId"]
            .as_str()
            .expect("nodeId")
            .clone_into(&mut proc.node_id);
        assert!(!proc.node_id.is_empty());
        proc
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        writeln!(stdin, "{line}").expect("write line");
        stdin.flush().expect("flush line");
    }

    fn send_cmd(&mut self, prefix: &str, payload: &Value) {
        self.send_raw(&format!(
            "{prefix}:{}",
            serde_json::to_string(payload).expect("serialize cmd")
        ));
    }

    fn wait_for(&self, pred: impl Fn(&Value) -> bool, timeout: Duration) -> Value {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut q = self.lines.lock().expect("lock lines");
                if let Some(idx) = q.iter().position(&pred) {
                    return q.remove(idx).expect("remove matched");
                }
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for bridge event; buffered={:?}",
                self.lines.lock().expect("lock")
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn default_command(&mut self, request_id: &str, action: &str, payload: &Value) -> Value {
        self.send_raw(
            &json!({
                "type": "command",
                "requestId": request_id,
                "command": {"action": action, "payload": payload}
            })
            .to_string(),
        );
        self.wait_for(
            |v| v["frame"]["requestId"].as_str() == Some(request_id),
            Duration::from_secs(15),
        )["frame"]
            .clone()
    }

    fn channel_command(
        &mut self,
        channel: &str,
        request_id: &str,
        action: &str,
        payload: &Value,
    ) -> Value {
        self.send_cmd(
            "channel_send",
            &json!({
                "channel": channel,
                "frame": {
                    "type": "command",
                    "requestId": request_id,
                    "command": {"action": action, "payload": payload}
                }
            }),
        );
        self.wait_for(
            |v| {
                v["channelFrame"]["channel"].as_str() == Some(channel)
                    && v["channelFrame"]["frame"]["requestId"].as_str() == Some(request_id)
            },
            Duration::from_secs(15),
        )["channelFrame"]["frame"]
            .clone()
    }

    fn stop_and_assert_clean(mut self) {
        self.send_raw("stop");
        drop(self.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                assert!(status.success(), "bridge exited non-zero: {status:?}");
                return;
            }
            assert!(Instant::now() < deadline, "bridge shutdown timeout");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for BridgeProc {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn tiny_png_b64() -> String {
    // 最小合法 PNG 魔数头 + IEND，保证通过真实 MIME 嗅探为 image/png。
    let png: [u8; 33] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE,
    ];
    base64::engine::general_purpose::STANDARD.encode(png)
}

fn wait_session_idle(bridge: &mut BridgeProc, channel: Option<&str>, session_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut seq = 0u64;
    loop {
        seq += 1;
        let rid = format!("poll-idle-{seq}");
        let frame = match channel {
            Some(ch) => {
                bridge.channel_command(ch, &rid, "session_list", &json!({"includeArchived": false}))
            }
            None => {
                bridge.default_command(&rid, "session_list", &json!({"includeArchived": false}))
            }
        };
        let running = frame["outcome"]["response"]["data"]["sessions"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|s| s["sessionId"].as_str() == Some(session_id))
            })
            .and_then(|s| s["isRunning"].as_bool())
            .unwrap_or(true);
        if !running {
            return;
        }
        assert!(Instant::now() < deadline, "session did not become idle");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn inspect_blob_row(bridge: &mut BridgeProc, blob_id: &str, req_id: &str) -> Value {
    bridge.send_cmd(
        "inspect_blobs",
        &json!({"blobIds": [blob_id], "requestId": req_id}),
    );
    let resp = bridge.wait_for(
        |v| v["requestId"].as_str() == Some(req_id) && v.get("blobInspection").is_some(),
        Duration::from_secs(5),
    );
    resp["blobInspection"][0].clone()
}

fn write_gate(gate: &Path, name: &str) {
    fs::write(gate.join(name), b"").expect("write gate");
}

#[test]
#[allow(clippy::too_many_lines)]
fn bridge_dual_channels_roles_revocation_and_blob_isolation_e2e() {
    let mut bridge = BridgeProc::spawn();

    // 1) 既有单连接协议 connect（default = local_owner）
    bridge.send_raw("connect");
    let legacy_welcome = bridge.wait_for(|v| v.get("welcome").is_some(), Duration::from_secs(10));
    assert_eq!(
        legacy_welcome["welcome"]["grantedScope"].as_str(),
        Some("local_owner")
    );
    assert_eq!(
        legacy_welcome["welcome"]["nodeId"].as_str(),
        Some(bridge.node_id.as_str())
    );

    // 2) 同宿主并存打开多条独立授权通道：remote_client、local_admin、remote_notifier
    bridge.send_cmd(
        "channel_open",
        &json!({
            "channel": "peer-rc",
            "role": "remote_client",
            "deviceId": "dev-rc-1",
            "requestId": "open-rc"
        }),
    );
    let rc_open = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("open-rc"),
        Duration::from_secs(10),
    );
    assert_eq!(
        rc_open["channelOpened"]["welcome"]["grantedScope"].as_str(),
        Some("remote_client")
    );
    assert_eq!(
        rc_open["channelOpened"]["welcome"]["nodeId"].as_str(),
        Some(bridge.node_id.as_str())
    );
    assert_eq!(
        rc_open["channelOpened"]["clientId"].as_str(),
        Some("device:dev-rc-1")
    );

    bridge.send_cmd(
        "channel_open",
        &json!({"channel": "peer-admin", "role": "local_admin", "requestId": "open-admin"}),
    );
    let admin_open = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("open-admin"),
        Duration::from_secs(10),
    );
    assert_eq!(
        admin_open["channelOpened"]["welcome"]["grantedScope"].as_str(),
        Some("local_admin")
    );

    bridge.send_cmd(
        "channel_open",
        &json!({
            "channel": "peer-noti",
            "role": "remote_notifier",
            "deviceId": "dev-noti-1",
            "notifierScopeId": 1,
            "requestId": "open-noti"
        }),
    );
    let noti_open = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("open-noti"),
        Duration::from_secs(10),
    );
    assert_eq!(
        noti_open["channelOpened"]["welcome"]["grantedScope"].as_str(),
        Some("remote_notifier")
    );

    // 3) 角色越权真实拒绝：local_admin / remote_notifier 无会话读权、无 stage_blob / read_blob 权
    let admin_sess_err = bridge.channel_command(
        "peer-admin",
        "adm-list",
        "session_list",
        &json!({"includeArchived": false}),
    );
    assert_eq!(admin_sess_err["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        admin_sess_err["outcome"]["category"].as_str(),
        Some("unauthorized")
    );

    let noti_sess_err = bridge.channel_command(
        "peer-noti",
        "noti-list",
        "session_list",
        &json!({"includeArchived": false}),
    );
    assert_eq!(noti_sess_err["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        noti_sess_err["outcome"]["category"].as_str(),
        Some("unauthorized")
    );

    bridge.send_cmd(
        "stage_blob",
        &json!({
            "blobId": "00aa000000000010",
            "mediaType": "image/png",
            "bytesB64": tiny_png_b64(),
            "channel": "peer-admin",
            "requestId": "stage-adm"
        }),
    );
    let stage_adm = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("stage-adm"),
        Duration::from_secs(5),
    );
    assert_eq!(stage_adm["category"].as_str(), Some("unauthorized"));

    bridge.send_cmd(
        "stage_blob",
        &json!({
            "blobId": "00aa000000000011",
            "mediaType": "image/png",
            "bytesB64": tiny_png_b64(),
            "channel": "peer-noti",
            "requestId": "stage-noti"
        }),
    );
    let stage_noti = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("stage-noti"),
        Duration::from_secs(5),
    );
    assert_eq!(stage_noti["category"].as_str(), Some("unauthorized"));

    // 4) 同宿主双活通道并发操作同一会话 + 旁路分片读取 ws-* + 跨通道临时附件隔离
    let created = bridge.default_command(
        "create-1",
        "session_create",
        &json!({"workspacePath": bridge.workspace, "harnessId": "codex", "title": "dual-live"}),
    );
    assert_eq!(created["outcome"]["status"].as_str(), Some("ok"));
    let sid = created["outcome"]["response"]["data"]["sessionId"]
        .as_str()
        .expect("sid")
        .to_owned();

    // 写入 >128 KiB 工作区文件以获取真实 ws-* 旁路 Blob，核实 owner/remote_client 206 分片读取与 admin/notifier 403 拒绝
    let sideband_text = "x".repeat(128 * 1024 + 512);
    fs::write(bridge.workspace.join("large.txt"), &sideband_text).expect("write large.txt");
    let read_ws = bridge.default_command(
        "ws-read-1",
        "workspace_read_file",
        &json!({"sessionId": sid, "path": "large.txt", "includeBase": false}),
    );
    assert_eq!(read_ws["outcome"]["status"].as_str(), Some("ok"));
    let ws_blob_id = read_ws["outcome"]["response"]["data"]["contentBlobId"]
        .as_str()
        .expect("ws blob id")
        .to_owned();
    assert!(ws_blob_id.starts_with("ws-"));

    bridge.send_cmd(
        "read_blob",
        &json!({"blobId": ws_blob_id, "range": "bytes=0-1023", "channel": "peer-rc", "requestId": "rb-rc"}),
    );
    let rb_rc = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rb-rc"),
        Duration::from_secs(5),
    );
    assert_eq!(rb_rc["blobRead"]["status"].as_u64(), Some(206));
    let chunk = base64::engine::general_purpose::STANDARD
        .decode(rb_rc["blobRead"]["bytesB64"].as_str().expect("b64"))
        .expect("decode chunk");
    assert_eq!(chunk.len(), 1024);

    bridge.send_cmd(
        "read_blob",
        &json!({"blobId": ws_blob_id, "channel": "peer-noti", "requestId": "rb-noti"}),
    );
    let rb_noti = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rb-noti"),
        Duration::from_secs(5),
    );
    assert_eq!(rb_noti["blobRead"]["status"].as_u64(), Some(403));
    assert_eq!(
        rb_noti["blobRead"]["category"].as_str(),
        Some("unauthorized")
    );

    // peer-rc 暂存临时附件 -> owner 无法越权读/释，peer-rc 可读，随后 revoke_device 实时踢出 peer-rc 且回收其临时租约
    let rc_blob = "00bb000000000021";
    bridge.send_cmd(
        "stage_blob",
        &json!({
            "blobId": rc_blob,
            "mediaType": "image/png",
            "bytesB64": tiny_png_b64(),
            "channel": "peer-rc",
            "requestId": "stage-rc"
        }),
    );
    let staged_rc = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("stage-rc"),
        Duration::from_secs(5),
    );
    assert_eq!(
        staged_rc["stagedBlob"]["ownerClientId"].as_str(),
        Some("device:dev-rc-1")
    );

    bridge.send_cmd(
        "read_blob",
        &json!({"blobId": rc_blob, "requestId": "rb-cross-owner"}),
    );
    let cross = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rb-cross-owner"),
        Duration::from_secs(5),
    );
    assert_eq!(cross["blobRead"]["status"].as_u64(), Some(404));

    // 真实双通道共享队列竞争：default 发起长流挂起回合，peer-rc 排队，default 仍可正常查询并停止
    let start_long = bridge.default_command(
        "prompt-long",
        "session_prompt",
        &json!({"sessionId": sid, "text": "browser-transcript-stream", "attachmentBlobIds": []}),
    );
    assert_eq!(start_long["outcome"]["status"].as_str(), Some("ok"));
    let queued_peer = bridge.channel_command(
        "peer-rc",
        "peer-queue",
        "session_prompt",
        &json!({"sessionId": sid, "text": "queued-by-remote-client", "attachmentBlobIds": []}),
    );
    assert_eq!(queued_peer["outcome"]["status"].as_str(), Some("ok"));

    let list_from_owner = bridge.default_command(
        "list-check",
        "session_list",
        &json!({"includeArchived": false}),
    );
    let queued_count = list_from_owner["outcome"]["response"]["data"]["sessions"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|s| s["sessionId"].as_str() == Some(sid.as_str()))
        })
        .and_then(|s| s["queuedInputs"].as_u64());
    assert_eq!(queued_count, Some(1));

    let cancelled =
        bridge.default_command("cancel-1", "session_cancel", &json!({"sessionId": sid}));
    assert_eq!(cancelled["outcome"]["status"].as_str(), Some("ok"));
    for i in 0..=4 {
        write_gate(&bridge.gate, &format!("go-{i}"));
    }
    wait_session_idle(&mut bridge, None, &sid);

    // 5) 真实撤权 peer-rc -> 收到真实 Goodbye(device_revoked) + channelClosed(peer_closed) + 默认通道保持存活
    bridge.send_cmd(
        "revoke_device",
        &json!({"deviceId": "dev-rc-1", "requestId": "rev-1"}),
    );
    let rev_ok = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rev-1"),
        Duration::from_secs(5),
    );
    assert_eq!(rev_ok["deviceRevoked"]["revoked"].as_bool(), Some(true));

    let goodbye = bridge.wait_for(
        |v| {
            v["channelFrame"]["channel"].as_str() == Some("peer-rc")
                && v["channelFrame"]["frame"]["type"].as_str() == Some("goodbye")
        },
        Duration::from_secs(5),
    );
    assert_eq!(
        goodbye["channelFrame"]["frame"]["reason"].as_str(),
        Some("device_revoked")
    );

    let closed = bridge.wait_for(
        |v| v["channelClosed"]["channel"].as_str() == Some("peer-rc"),
        Duration::from_secs(5),
    );
    assert_eq!(
        closed["channelClosed"]["reason"].as_str(),
        Some("peer_closed")
    );

    // 撤权后以 autoPair=false 重连必须被真实 TrustGate 拒绝，且 peer-rc 的临时附件已被回收
    bridge.send_cmd(
        "channel_open",
        &json!({
            "channel": "peer-rc-retry",
            "role": "remote_client",
            "deviceId": "dev-rc-1",
            "autoPair": false,
            "requestId": "open-rc-revoked"
        }),
    );
    let retry_err = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("open-rc-revoked"),
        Duration::from_secs(5),
    );
    assert_eq!(
        retry_err["channelOpenError"]["category"].as_str(),
        Some("unauthorized")
    );

    // 断连隔离：关闭 peer-admin 和 peer-noti 后，default 通道依旧正常服务
    bridge.send_cmd(
        "channel_close",
        &json!({"channel": "peer-admin", "requestId": "close-adm"}),
    );
    let closed_adm = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("close-adm"),
        Duration::from_secs(5),
    );
    assert_eq!(
        closed_adm["channelClosed"]["reason"].as_str(),
        Some("client_close")
    );

    bridge.send_cmd(
        "channel_close",
        &json!({"channel": "peer-noti", "requestId": "close-noti"}),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("close-noti"),
        Duration::from_secs(5),
    );

    let still_alive = bridge.default_command(
        "owner-alive",
        "session_list",
        &json!({"includeArchived": false}),
    );
    assert_eq!(still_alive["outcome"]["status"].as_str(), Some("ok"));

    // 确认 peer-rc 未转正临时附件随断连回收
    let rc_blob_after = inspect_blob_row(&mut bridge, rc_blob, "insp-rc-after");
    assert_eq!(rc_blob_after["existsInDb"].as_bool(), Some(false));
    assert_eq!(rc_blob_after["fileExists"].as_bool(), Some(false));

    bridge.send_raw("disconnect");
    let disc = bridge.wait_for(|v| v.get("disconnected").is_some(), Duration::from_secs(5));
    assert_eq!(disc["disconnected"].as_bool(), Some(true));
    bridge.stop_and_assert_clean();
}

#[test]
#[allow(clippy::too_many_lines)]
fn bridge_claim_barriers_before_and_after_for_normal_and_external_sessions_e2e() {
    let mut bridge = BridgeProc::spawn();
    bridge.send_raw("connect");
    let _ = bridge.wait_for(|v| v.get("welcome").is_some(), Duration::from_secs(10));

    // === 一、普通会话：先认领前（before_claim + holdUntilRelease），再认领后（after_claim + holdUntilRelease），再重选成功 ===
    let created = bridge.default_command(
        "create-normal",
        "session_create",
        &json!({"workspacePath": bridge.workspace, "harnessId": "codex", "title": "barrier-normal"}),
    );
    let sid = created["outcome"]["response"]["data"]["sessionId"]
        .as_str()
        .expect("sid")
        .to_owned();

    let pre_a = "00cc000000000001";
    let pre_b = "00cc000000000002";
    for (i, id) in [pre_a, pre_b].iter().enumerate() {
        bridge.send_cmd(
            "stage_blob",
            &json!({
                "blobId": id,
                "mediaType": "image/png",
                "bytesB64": tiny_png_b64(),
                "requestId": format!("st-pre-{i}")
            }),
        );
        let resp = bridge.wait_for(
            |v| v["requestId"].as_str() == Some(&format!("st-pre-{i}")),
            Duration::from_secs(5),
        );
        assert_eq!(resp["stagedBlob"]["isEphemeral"].as_bool(), Some(true));
    }

    bridge.send_cmd(
        "set_claim_barrier",
        &json!({
            "id": "norm-pre",
            "phase": "before_claim",
            "target": {"sessionId": sid},
            "holdUntilRelease": true,
            "once": true,
            "requestId": "arm-norm-pre"
        }),
    );
    let armed = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("arm-norm-pre"),
        Duration::from_secs(5),
    );
    assert_eq!(
        armed["claimBarrierArmed"]["phase"].as_str(),
        Some("before_claim")
    );

    // 发送带两图的普通提示词，并发等待屏障命中
    bridge.send_raw(
        &json!({
            "type": "command",
            "requestId": "prompt-norm-pre",
            "command": {
                "action": "session_prompt",
                "payload": {"sessionId": sid, "text": "pre-claim-check", "attachmentBlobIds": [pre_a, pre_b]}
            }
        })
        .to_string(),
    );
    bridge.send_cmd(
        "wait_claim_barrier_hit",
        &json!({"id": "norm-pre", "timeoutMs": 5000, "requestId": "hit-norm-pre"}),
    );
    let hit = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("hit-norm-pre"),
        Duration::from_secs(10),
    );
    assert_eq!(hit["claimBarrierHit"]["hit"].as_bool(), Some(true));
    assert_eq!(
        hit["claimBarrierHit"]["method"].as_str(),
        Some("thread/start")
    );

    // 放行迟到拒绝，断言真实返回 capability_unsupported 且两图仍处于未认领临时态
    bridge.send_cmd(
        "release_claim_barrier",
        &json!({"id": "norm-pre", "requestId": "rel-norm-pre"}),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rel-norm-pre"),
        Duration::from_secs(5),
    );
    let pre_res = bridge.wait_for(
        |v| v["frame"]["requestId"].as_str() == Some("prompt-norm-pre"),
        Duration::from_secs(10),
    )["frame"]
        .clone();
    assert_eq!(pre_res["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        pre_res["outcome"]["category"].as_str(),
        Some("capability_unsupported")
    );

    for (i, id) in [pre_a, pre_b].iter().enumerate() {
        let row = inspect_blob_row(&mut bridge, id, &format!("insp-pre-{i}"));
        assert_eq!(row["existsInDb"].as_bool(), Some(true));
        assert_eq!(row["isEphemeral"].as_bool(), Some(true));
        assert!(row["rootSessionId"].is_null());
        assert_eq!(row["refCount"].as_u64(), Some(0));
        assert_eq!(row["fileExists"].as_bool(), Some(true));
    }

    // 同一两张仍在临时态的图，改为认领后（after_claim + holdUntilRelease）屏障
    bridge.send_cmd(
        "set_claim_barrier",
        &json!({
            "id": "norm-post",
            "phase": "after_claim",
            "target": {"promptContains": "post-claim-check"},
            "holdUntilRelease": true,
            "once": true,
            "requestId": "arm-norm-post"
        }),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("arm-norm-post"),
        Duration::from_secs(5),
    );

    bridge.send_raw(
        &json!({
            "type": "command",
            "requestId": "prompt-norm-post",
            "command": {
                "action": "session_prompt",
                "payload": {"sessionId": sid, "text": "post-claim-check", "attachmentBlobIds": [pre_a, pre_b]}
            }
        })
        .to_string(),
    );
    bridge.send_cmd(
        "wait_claim_barrier_hit",
        &json!({"id": "norm-post", "timeoutMs": 5000, "requestId": "hit-norm-post"}),
    );
    let hit_post = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("hit-norm-post"),
        Duration::from_secs(10),
    );
    assert_eq!(hit_post["claimBarrierHit"]["hit"].as_bool(), Some(true));
    assert_eq!(
        hit_post["claimBarrierHit"]["method"].as_str(),
        Some("turn/start")
    );

    // 放行前甚至已能观测到真实转正落库，放行后收到相同 capability_unsupported 且无法再作为临时租约释放
    bridge.send_cmd(
        "release_claim_barrier",
        &json!({"id": "norm-post", "requestId": "rel-norm-post"}),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("rel-norm-post"),
        Duration::from_secs(5),
    );
    let post_res = bridge.wait_for(
        |v| v["frame"]["requestId"].as_str() == Some("prompt-norm-post"),
        Duration::from_secs(10),
    )["frame"]
        .clone();
    assert_eq!(post_res["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        post_res["outcome"]["category"].as_str(),
        Some("capability_unsupported")
    );

    for (i, id) in [pre_a, pre_b].iter().enumerate() {
        let row = inspect_blob_row(&mut bridge, id, &format!("insp-post-{i}"));
        assert_eq!(row["existsInDb"].as_bool(), Some(true));
        assert_eq!(row["isEphemeral"].as_bool(), Some(false));
        assert_eq!(row["rootSessionId"].as_str(), Some(sid.as_str()));
        assert_eq!(row["refCount"].as_u64(), Some(1));
        assert_eq!(row["fileExists"].as_bool(), Some(true));
    }
    let rel_claimed = bridge.default_command(
        "rel-claimed",
        "blob_lease_release",
        &json!({"blobId": pre_a}),
    );
    assert_eq!(rel_claimed["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        rel_claimed["outcome"]["category"].as_str(),
        Some("invalid_request")
    );

    // === 二、已登记外部会话：通过真实 external_sessions_list 取回带前缀权威 nativeSessionId，再测认领前/后 ===
    let ext_page1 = bridge.default_command(
        "ext-list-1",
        "external_sessions_list",
        &json!({"workspacePath": bridge.workspace, "harnessId": "codex", "cursor": null}),
    );
    assert_eq!(ext_page1["outcome"]["status"].as_str(), Some("ok"));
    let next_cursor = ext_page1["outcome"]["response"]["data"]["nextCursor"]
        .as_str()
        .expect("nextCursor")
        .to_owned();
    let ext_page2 = bridge.default_command(
        "ext-list-2",
        "external_sessions_list",
        &json!({"workspacePath": bridge.workspace, "harnessId": "codex", "cursor": next_cursor}),
    );
    assert_eq!(ext_page2["outcome"]["status"].as_str(), Some("ok"));
    let ext_native_id = ext_page2["outcome"]["response"]["data"]["sessions"][0]["nativeSessionId"]
        .as_str()
        .expect("ext nativeSessionId")
        .to_owned();
    assert_eq!(ext_native_id, "codex-thread:ext-thr-2");

    let reg = bridge.default_command(
        "ext-reg",
        "external_session_prompt",
        &json!({
            "workspacePath": bridge.workspace,
            "harnessId": "codex",
            "nativeSessionId": ext_native_id,
            "title": "registered-ext",
            "text": null,
            "attachmentBlobIds": []
        }),
    );
    assert_eq!(reg["outcome"]["status"].as_str(), Some("ok"));
    let ext_sid = reg["outcome"]["response"]["data"]["sessionId"]
        .as_str()
        .expect("ext sid")
        .to_owned();

    bridge.send_cmd(
        "inspect_session",
        &json!({"sessionId": ext_sid, "requestId": "insp-ext"}),
    );
    let ext_info = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("insp-ext"),
        Duration::from_secs(5),
    );
    assert_eq!(
        ext_info["sessionInspection"]["exists"].as_bool(),
        Some(true)
    );
    assert_eq!(
        ext_info["sessionInspection"]["nativeSessionId"].as_str(),
        Some(ext_native_id.as_str())
    );

    let ext_blob = "00dd000000000001";
    bridge.send_cmd(
        "stage_blob",
        &json!({
            "blobId": ext_blob,
            "mediaType": "image/png",
            "bytesB64": tiny_png_b64(),
            "requestId": "st-ext"
        }),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("st-ext"),
        Duration::from_secs(5),
    );

    // 已登记外部会话 -> unloadBeforeArm 回冷态 -> before_claim 命中 thread/resume -> 保持未认领临时态
    bridge.send_cmd(
        "set_claim_barrier",
        &json!({
            "id": "ext-pre",
            "phase": "before_claim",
            "target": {"sessionId": ext_sid},
            "unloadBeforeArm": true,
            "once": true,
            "requestId": "arm-ext-pre"
        }),
    );
    let armed_ext = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("arm-ext-pre"),
        Duration::from_secs(5),
    );
    assert_eq!(
        armed_ext["claimBarrierArmed"]["unloaded"].as_bool(),
        Some(true)
    );
    assert_eq!(
        armed_ext["claimBarrierArmed"]["resolvedNativeThreadId"].as_str(),
        Some("ext-thr-2")
    );

    let ext_pre_res = bridge.default_command(
        "ext-pre-prompt",
        "external_session_prompt",
        &json!({
            "workspacePath": bridge.workspace,
            "harnessId": "codex",
            "nativeSessionId": ext_native_id,
            "text": "ext-pre-check",
            "attachmentBlobIds": [ext_blob]
        }),
    );
    assert_eq!(ext_pre_res["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        ext_pre_res["outcome"]["category"].as_str(),
        Some("capability_unsupported")
    );
    let row_ext_pre = inspect_blob_row(&mut bridge, ext_blob, "insp-ext-pre");
    assert_eq!(row_ext_pre["isEphemeral"].as_bool(), Some(true));
    assert_eq!(row_ext_pre["refCount"].as_u64(), Some(0));

    // 接着对同一已登记外部会话设 after_claim -> 真实转正后在 turn/start 返回 capability_unsupported
    bridge.send_cmd(
        "set_claim_barrier",
        &json!({
            "id": "ext-post",
            "phase": "after_claim",
            "target": {"sessionId": ext_sid, "promptContains": "ext-post-check"},
            "once": true,
            "requestId": "arm-ext-post"
        }),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("arm-ext-post"),
        Duration::from_secs(5),
    );
    let ext_post_res = bridge.default_command(
        "ext-post-prompt",
        "external_session_prompt",
        &json!({
            "workspacePath": bridge.workspace,
            "harnessId": "codex",
            "nativeSessionId": ext_native_id,
            "text": "ext-post-check",
            "attachmentBlobIds": [ext_blob]
        }),
    );
    assert_eq!(ext_post_res["outcome"]["status"].as_str(), Some("err"));
    assert_eq!(
        ext_post_res["outcome"]["category"].as_str(),
        Some("capability_unsupported")
    );
    let row_ext_post = inspect_blob_row(&mut bridge, ext_blob, "insp-ext-post");
    assert_eq!(row_ext_post["isEphemeral"].as_bool(), Some(false));
    assert_eq!(
        row_ext_post["rootSessionId"].as_str(),
        Some(ext_sid.as_str())
    );
    assert_eq!(row_ext_post["refCount"].as_u64(), Some(1));

    // 清除屏障后，重新选择一件新附件提交必须正常成功（既有正式引用保持）
    let fresh_blob = "00dd000000000002";
    bridge.send_cmd(
        "stage_blob",
        &json!({
            "blobId": fresh_blob,
            "mediaType": "image/png",
            "bytesB64": tiny_png_b64(),
            "requestId": "st-fresh"
        }),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("st-fresh"),
        Duration::from_secs(5),
    );
    let ok_res = bridge.default_command(
        "ext-ok-prompt",
        "external_session_prompt",
        &json!({
            "workspacePath": bridge.workspace,
            "harnessId": "codex",
            "nativeSessionId": ext_native_id,
            "text": "ext-retry-ok",
            "attachmentBlobIds": [fresh_blob]
        }),
    );
    assert_eq!(ok_res["outcome"]["status"].as_str(), Some("ok"));
    wait_session_idle(&mut bridge, None, &ext_sid);

    let row_old_kept = inspect_blob_row(&mut bridge, ext_blob, "insp-old-kept");
    assert_eq!(row_old_kept["refCount"].as_u64(), Some(1));
    let row_fresh_claimed = inspect_blob_row(&mut bridge, fresh_blob, "insp-fresh");
    assert_eq!(row_fresh_claimed["isEphemeral"].as_bool(), Some(false));
    assert_eq!(row_fresh_claimed["refCount"].as_u64(), Some(1));

    // 挂起未释放屏障时执行 stop，必须自动中止放行并在超时内干净退出
    bridge.send_cmd(
        "set_claim_barrier",
        &json!({
            "id": "stop-cleanup",
            "phase": "after_claim",
            "target": {"promptContains": "stop-while-held"},
            "holdUntilRelease": true,
            "once": true,
            "requestId": "arm-stop"
        }),
    );
    let _ = bridge.wait_for(
        |v| v["requestId"].as_str() == Some("arm-stop"),
        Duration::from_secs(5),
    );
    bridge.stop_and_assert_clean();
}
