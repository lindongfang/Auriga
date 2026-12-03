//! 仅测试编译的纯净标准 ACP 模拟子进程桩与 `DAEM-005` 强杀工作子进程。
//!
//! 本目标设置了 `harness = false`，不输出任何 Rust 测试框架文本污染 stdout，
//! 通过环境变量或 `--role=...` 参数进入对应模式。

use std::collections::VecDeque;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

static PERM_REQ_SEQ: AtomicU64 = AtomicU64::new(9001);

use auriga_contract::{
    ClientFrame, CommandOutcome, CommandPayload, CommandResponse, HelloFrame, ServerFrame,
    SessionCreateParams, SessionPromptParams, StreamResumeCursor, SubscriptionTarget,
};
use auriga_host::{
    HeadlessHost, HeadlessHostConfig,
    harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig},
};
use auriga_platform::HostPaths;
use auriga_platform::lock::DirectoryLock;
use serde_json::Value;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--role=grandchild-sleep") {
        run_grandchild_sleep();
        return;
    }
    if args.iter().any(|a| a == "--role=crash-worker") {
        run_crash_worker();
        return;
    }
    if args.iter().any(|a| a == "--role=pi-mock") {
        run_mock_acp_stdio(true);
        return;
    }
    if env::var_os("AURIGA_HOST_TEST_MOCK_ACP").is_some() {
        run_mock_acp_stdio(false);
        return;
    }
    println!("mock_acp_harness: standby (requires role arg or AURIGA_HOST_TEST_MOCK_ACP=1)");
}

fn run_grandchild_sleep() {
    let _lock = env::var_os("AURIGA_GRANDCHILD_LOCK_PATH")
        .and_then(|p| DirectoryLock::try_acquire(&PathBuf::from(p), Some("grandchild")).ok());
    if let Some(pid_path) = env::var_os("AURIGA_GRANDCHILD_PID_FILE") {
        let _ = fs::write(pid_path, std::process::id().to_string());
    }
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

fn run_crash_worker() {
    let data_dir = PathBuf::from(env::var_os("AURIGA_CRASH_DATA_DIR").expect("data_dir"));
    let mock_exe = PathBuf::from(env::var_os("AURIGA_CRASH_MOCK_EXE").expect("mock_exe"));
    let signal_file = PathBuf::from(env::var_os("AURIGA_CRASH_SIGNAL_FILE").expect("signal"));
    let ids_out = PathBuf::from(env::var_os("AURIGA_CRASH_IDS_OUT").expect("ids_out"));
    let grandchild_lock = PathBuf::from(
        env::var_os("AURIGA_CRASH_GRANDCHILD_LOCK")
            .unwrap_or_else(|| data_dir.join("gc.lock").into()),
    );

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio rt");

    rt.block_on(async move {
        let mut harness_reg = HarnessRegistryConfig::new();
        let mut envs = std::collections::BTreeMap::new();
        envs.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
        envs.insert(
            "AURIGA_GRANDCHILD_LOCK_PATH".to_owned(),
            grandchild_lock.to_string_lossy().into_owned(),
        );
        harness_reg.register(
            "mock",
            HarnessCommandSpec {
                program: mock_exe,
                args: Vec::new(),
                env_overrides: envs,
            },
        );
        let paths = HostPaths::from_data_dir(&data_dir, data_dir.join("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths);
        cfg.harness_registry = harness_reg;
        let host = HeadlessHost::start(cfg).expect("start crash-worker host");

        let (tx, mut rx) = host.open_in_process_channel();
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(auriga_contract::ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await
        .expect("send hello");
        assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));

        let mut buffered: VecDeque<ServerFrame> = VecDeque::new();

        // 会话 B：完成一整轮后卸载排空，确保从 active_dirty_sessions 移除。
        let sid_b = create_session_rpc(&tx, &mut rx, &mut buffered, &data_dir, "clean-b").await;
        sub_session_rpc(&tx, "sub-b", &sid_b, None).await;
        send_prompt_rpc(&tx, &mut rx, &mut buffered, &sid_b, "hello clean").await;
        wait_turn_done(&mut rx, &mut buffered, "sub-b").await;
        host.app().unload_session(&sid_b).await;
        let ts = host.transcript_store().expect("transcript");
        wait_until_dirty_state(ts, &sid_b, false).await;

        // 会话 A：发送阻塞慢提示词，收到首条流式输出且确认落入 active_dirty_sessions 后挂起等待被强杀。
        let sid_a = create_session_rpc(&tx, &mut rx, &mut buffered, &data_dir, "dirty-a").await;
        sub_session_rpc(&tx, "sub-a", &sid_a, None).await;
        send_prompt_rpc(
            &tx,
            &mut rx,
            &mut buffered,
            &sid_a,
            "[SLOW_HOLD] keep active",
        )
        .await;
        loop {
            let next = if let Some(f) = buffered.pop_front() {
                Some(f)
            } else {
                rx.recv().await
            };
            let Some(frame) = next else {
                break;
            };
            if let ServerFrame::StreamDelta {
                subscription_id, ..
            } = frame
                && subscription_id == "sub-a"
            {
                break;
            }
        }
        wait_until_dirty_with_watermark(ts, &sid_a).await;

        fs::write(&ids_out, format!("{sid_a}\n{sid_b}")).expect("write ids");
        fs::write(&signal_file, "READY").expect("write signal");

        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

async fn wait_until_dirty_with_watermark(ts: &auriga_transcript::TranscriptStore, sid: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(snap) = ts.recovery_snapshot(sid)
            && snap.is_dirty
            && snap.watermark.is_some()
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "等待会话 {sid} dirty=true 且写入水位落盘超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_until_dirty_state(
    ts: &auriga_transcript::TranscriptStore,
    sid: &str,
    expected_dirty: bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(snap) = ts.recovery_snapshot(sid)
            && snap.is_dirty == expected_dirty
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "等待会话 {sid} dirty={expected_dirty} 超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn create_session_rpc(
    tx: &tokio::sync::mpsc::Sender<ClientFrame>,
    rx: &mut tokio::sync::mpsc::Receiver<ServerFrame>,
    buffered: &mut VecDeque<ServerFrame>,
    ws: &std::path::Path,
    title: &str,
) -> String {
    let req_id = format!("cr-{title}");
    tx.send(ClientFrame::Command {
        request_id: req_id.clone(),
        command: CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some(title.to_owned()),
        }),
    })
    .await
    .expect("send create");
    while let Some(frame) = rx.recv().await {
        if let ServerFrame::CommandResult {
            request_id,
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(res),
                },
        } = &frame
            && request_id == &req_id
        {
            return res.session_id.clone();
        }
        buffered.push_back(frame);
    }
    panic!("create_session_rpc closed unexpectedly");
}

async fn sub_session_rpc(
    tx: &tokio::sync::mpsc::Sender<ClientFrame>,
    sub_id: &str,
    sid: &str,
    cursor: Option<StreamResumeCursor>,
) {
    tx.send(ClientFrame::Subscribe {
        subscription_id: sub_id.to_owned(),
        target: SubscriptionTarget::CursorStream {
            stream_id: sid.to_owned(),
            resume_cursor: cursor,
        },
    })
    .await
    .expect("send sub");
    tokio::time::sleep(Duration::from_millis(50)).await;
}

async fn send_prompt_rpc(
    tx: &tokio::sync::mpsc::Sender<ClientFrame>,
    rx: &mut tokio::sync::mpsc::Receiver<ServerFrame>,
    buffered: &mut VecDeque<ServerFrame>,
    sid: &str,
    text: &str,
) {
    let req_id = format!("pr-{sid}");
    tx.send(ClientFrame::Command {
        request_id: req_id.clone(),
        command: CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
    })
    .await
    .expect("send prompt");
    while let Some(frame) = rx.recv().await {
        if let ServerFrame::CommandResult { request_id, .. } = &frame
            && request_id == &req_id
        {
            return;
        }
        buffered.push_back(frame);
    }
}

async fn wait_turn_done(
    rx: &mut tokio::sync::mpsc::Receiver<ServerFrame>,
    buffered: &mut VecDeque<ServerFrame>,
    sub_id: &str,
) {
    loop {
        let next = if let Some(f) = buffered.pop_front() {
            Some(f)
        } else {
            rx.recv().await
        };
        let Some(frame) = next else {
            break;
        };
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame: f,
        } = frame
            && subscription_id == sub_id
            && f.delta.item_key.ends_with(":turn_end")
        {
            return;
        }
    }
}

// ============================= 纯净 ACP stdio 模拟桩 =============================

fn spawn_stdin_line_reader() -> mpsc::Receiver<String> {
    let (line_tx, line_rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        let mut buf = String::new();
        while reader.read_line(&mut buf).unwrap_or(0) > 0 {
            let trimmed = buf.trim().to_owned();
            buf.clear();
            if !trimmed.is_empty() && line_tx.send(trimmed).is_err() {
                break;
            }
        }
    });
    line_rx
}

fn run_mock_acp_stdio(pi_compat_mode: bool) {
    if let Some(pid_log) = env::var_os("AURIGA_MOCK_PID_LOG")
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(pid_log)
    {
        let _ = writeln!(f, "{}", std::process::id());
    }
    let line_rx = spawn_stdin_line_reader();

    let mut stdout = std::io::stdout();
    let mut seq = 0u64;
    let mut active_session = String::new();

    while let Ok(raw_line) = line_rx.recv() {
        let Ok(msg) = serde_json::from_str::<Value>(&raw_line) else {
            continue;
        };
        let method = msg["method"].as_str().unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => {
                record_counter_event("initialize");
                let result = if pi_compat_mode {
                    serde_json::json!({
                        "protocolVersion": 2,
                        "agentInfo": { "name": "pi-agent" },
                        "capabilities": {}
                    })
                } else {
                    serde_json::json!({
                        "protocolVersion": 2,
                        "agentInfo": { "name": "mock-acp", "version": "1.0.0" }
                    })
                };
                write_json(
                    &mut stdout,
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": result
                    }),
                );
            }
            "session/new" => {
                record_counter_event("session_new");
                seq += 1;
                active_session = format!("mock-native-{}-{}", std::process::id(), seq);
                write_json(
                    &mut stdout,
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "sessionId": active_session }
                    }),
                );
            }
            "session/resume" => {
                handle_mock_session_resume(&msg, id.as_ref(), &mut active_session, &mut stdout);
            }
            "session/list" => handle_mock_session_list(&msg, id.as_ref(), &mut stdout),
            "session/load" => {
                handle_mock_session_load(&msg, id.as_ref(), &mut active_session, &mut stdout);
            }
            "session/delete" => handle_mock_session_delete(&msg, id.as_ref(), &mut stdout),
            "session/prompt" => {
                record_counter_event("session_prompt");
                let text = msg["params"]["prompt"][0]["text"].as_str().unwrap_or("");
                let sid = msg["params"]["sessionId"]
                    .as_str()
                    .unwrap_or(&active_session);
                handle_mock_prompt(sid, text, id.as_ref(), &line_rx, &mut stdout);
            }
            _ => {
                if let Some(id) = id {
                    write_json(
                        &mut stdout,
                        &serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": format!("Method not found: {method}") }
                        }),
                    );
                }
            }
        }
    }
}

fn handle_mock_session_resume(
    msg: &Value,
    id: Option<&Value>,
    active_session: &mut String,
    stdout: &mut impl Write,
) {
    if env::var("AURIGA_MOCK_UNSUPPORTED_RESUME").as_deref() == Ok("1")
        || env::var("AURIGA_MOCK_FAIL_RESUME_AND_LOAD").as_deref() == Ok("1")
    {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found: session/resume" }
            }),
        );
        return;
    }
    record_counter_event("session_resume");
    let req_sid = msg["params"]["sessionId"].as_str().unwrap_or("missing");
    req_sid.clone_into(active_session);
    if let Some(log_path) = env::var_os("AURIGA_MOCK_RESUME_LOG")
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path)
    {
        let _ = writeln!(f, "resume:{req_sid}");
    }
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "sessionId": active_session }
        }),
    );
}

fn handle_mock_session_list(msg: &Value, id: Option<&Value>, stdout: &mut impl Write) {
    if env::var("AURIGA_MOCK_UNSUPPORTED_EXTERNAL").as_deref() == Ok("1") {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found: session/list" }
            }),
        );
        return;
    }
    record_counter_event("session_list");
    let cwd = msg["params"]["cwd"].as_str().unwrap_or("");
    let cursor = msg["params"]["cursor"].as_str();
    let (sessions, next_cursor) = match cursor {
        None => (
            vec![
                serde_json::json!({
                    "sessionId": "ext-nat-1",
                    "cwd": cwd,
                    "title": "External One",
                    "updatedAt": "2026-12-03T10:00:00Z"
                }),
                serde_json::json!({
                    "sessionId": "ext-nat-2",
                    "cwd": cwd,
                    "title": "External Two",
                    "updatedAt": "2026-12-03T10:05:00Z"
                }),
            ],
            Value::String("ext-page-2".to_owned()),
        ),
        Some("ext-page-2") => (
            vec![serde_json::json!({
                "sessionId": "ext-nat-3",
                "cwd": cwd,
                "title": "External Three",
                "updatedAt": "2026-12-03T10:10:00Z"
            })],
            Value::Null,
        ),
        Some(_) => (Vec::new(), Value::Null),
    };
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "sessions": sessions,
                "nextCursor": next_cursor
            }
        }),
    );
}

fn handle_mock_session_load(
    msg: &Value,
    id: Option<&Value>,
    active_session: &mut String,
    stdout: &mut impl Write,
) {
    if env::var("AURIGA_MOCK_UNSUPPORTED_EXTERNAL").as_deref() == Ok("1")
        || env::var("AURIGA_MOCK_FAIL_RESUME_AND_LOAD").as_deref() == Ok("1")
    {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found: session/load" }
            }),
        );
        return;
    }
    record_counter_event("session_load");
    let req_sid = msg["params"]["sessionId"].as_str().unwrap_or("missing");
    req_sid.clone_into(active_session);
    if let Some(log_path) = env::var_os("AURIGA_MOCK_RESUME_LOG")
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path)
    {
        let _ = writeln!(f, "load:{req_sid}");
    }
    let update_count: usize = env::var("AURIGA_MOCK_LOAD_UPDATE_COUNT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2);
    for idx in 0..update_count {
        let update_kind = if idx == 0 {
            "user_message_chunk"
        } else {
            "agent_message_chunk"
        };
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": active_session,
                    "update": {
                        "sessionUpdate": update_kind,
                        "itemKey": format!("hist_{idx}"),
                        "isComplete": true,
                        "content": {
                            "type": "text",
                            "text": format!("hist-msg-{idx}")
                        }
                    }
                }
            }),
        );
    }
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "sessionId": active_session }
        }),
    );
}

fn handle_mock_session_delete(msg: &Value, id: Option<&Value>, stdout: &mut impl Write) {
    if env::var("AURIGA_MOCK_UNSUPPORTED_DELETE").as_deref() == Ok("1") {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found: session/delete" }
            }),
        );
        return;
    }
    record_counter_event("session_delete");
    let req_sid = msg["params"]["sessionId"].as_str().unwrap_or("missing");
    if let Some(log_path) = env::var_os("AURIGA_MOCK_DELETE_LOG")
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path)
    {
        let _ = writeln!(f, "delete:{req_sid}");
    }
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "deleted": true }
        }),
    );
}

fn handle_mock_prompt(
    sid: &str,
    text: &str,
    id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    if text.starts_with("[SLOW_HOLD]") {
        emit_chunk(stdout, sid, "holding-chunk-1");
        let _ = id;
        loop {
            std::thread::sleep(Duration::from_secs(30));
        }
    }

    if text.starts_with("[SLOW_CANCEL]") {
        emit_chunk(stdout, sid, "started-work ");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut cancelled = false;
        while Instant::now() < deadline {
            match line_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(line) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&line)
                        && v["method"].as_str() == Some("session/cancel")
                    {
                        cancelled = true;
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let reason = if cancelled { "cancelled" } else { "end_turn" };
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "stopReason": reason }
            }),
        );
        return;
    }

    if text.starts_with("[HANG_GRANDCHILD]") {
        if let Ok(exe) = env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--role=grandchild-sleep")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let _ = cmd.spawn();
        }
        emit_chunk(stdout, sid, "grandchild-spawned");
        let _ = id;
        loop {
            std::thread::sleep(Duration::from_secs(30));
        }
    }

    if let Some(rest) = text.strip_prefix("[BURST:")
        && let Some((num_str, _)) = rest.split_once(']')
    {
        let count: usize = num_str.trim().parse().unwrap_or(50);
        for i in 0..count {
            emit_chunk(stdout, sid, &format!("b{i}|"));
        }
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.contains("[PERM_ASK]") {
        handle_interactive_permission_prompt(sid, id, line_rx, stdout);
        return;
    }

    if text.contains("[SUBAGENT_TREE]") {
        handle_subagent_tree_prompt(sid, id, line_rx, stdout);
        return;
    }

    if text.contains("[SUBAGENT_FINISH_ISOLATION]") {
        handle_subagent_finish_isolation_prompt(sid, id, line_rx, stdout);
        return;
    }

    if text.contains("[PI_PLAN_CHECK]") {
        handle_pi_plan_check_prompt(sid, id, line_rx, stdout);
        return;
    }

    // 默认回复时，刻意不把原文秘文原封不动写进任何日志；正常分三块返回固定格式或脱敏安全响应。
    emit_chunk(stdout, sid, "ack:");
    emit_chunk(stdout, sid, "safe-chunk-1 ");
    emit_chunk(stdout, sid, "safe-chunk-2");
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "stopReason": "end_turn" }
        }),
    );
}

fn handle_interactive_permission_prompt(
    sid: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    let perm_req_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    emit_chunk(stdout, sid, "perm-before ");
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": perm_req_id,
            "method": "session/request_permission",
            "params": {
                "sessionId": sid,
                "toolCall": {
                    "toolCallId": format!("tc-mock-{perm_req_id}"),
                    "toolName": "write_file",
                    "arguments": {
                        "secret": "AURIGA_E2E_TOOL_ARG_SECRET_9911",
                        "path": "demo.txt"
                    }
                },
                "options": [
                    {
                        "optionId": "allow_once",
                        "kind": "allow_once",
                        "label": "Allow Once",
                        "scope": "turn"
                    },
                    {
                        "optionId": 42,
                        "kind": "allow_always",
                        "label": "Allow Numeric 42",
                        "extraMeta": { "tier": "elevated" }
                    },
                    {
                        "optionId": "reject",
                        "kind": "reject",
                        "label": "Reject"
                    }
                ]
            }
        }),
    );

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut decision_outcome: Option<Value> = None;
    while Instant::now() < deadline {
        match line_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if v.get("id").and_then(Value::as_u64) == Some(perm_req_id)
                    && let Some(result) = v.get("result")
                {
                    decision_outcome = result.get("outcome").cloned();
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let stop_reason = match decision_outcome.as_ref() {
        Some(outcome) if outcome["outcome"].as_str() == Some("selected") => {
            let opt = &outcome["optionId"];
            let valid_repr = if opt.as_str() == Some("allow_once") {
                Some("str:allow_once".to_owned())
            } else if opt.as_i64() == Some(42) || opt.as_u64() == Some(42) {
                Some("num:42".to_owned())
            } else if opt.as_str() == Some("reject") {
                Some("str:reject".to_owned())
            } else {
                None
            };
            if let Some(repr) = valid_repr {
                record_counter_event(&format!("perm_decision:selected:{repr}"));
                emit_chunk(stdout, sid, &format!("perm-selected:{repr}"));
                "end_turn"
            } else {
                record_counter_event("perm_decision:invalid_option");
                emit_chunk(stdout, sid, "perm-invalid");
                "error"
            }
        }
        Some(outcome) if outcome["outcome"].as_str() == Some("cancelled") => {
            record_counter_event("perm_decision:cancelled");
            emit_chunk(stdout, sid, "perm-cancelled");
            "cancelled"
        }
        _ => {
            record_counter_event("perm_decision:timeout_or_closed");
            emit_chunk(stdout, sid, "perm-timeout");
            "cancelled"
        }
    };

    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "result": { "stopReason": stop_reason }
        }),
    );
}

fn record_counter_event(tag: &str) {
    if let Some(path) = env::var_os("AURIGA_MOCK_COUNTERS_FILE")
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path)
    {
        let _ = writeln!(f, "{tag}");
    }
}

fn emit_chunk(stdout: &mut impl Write, sid: &str, chunk_text: &str) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": chunk_text }
                }
            }
        }),
    );
}

fn write_json(stdout: &mut impl Write, val: &Value) {
    let _ = writeln!(stdout, "{val}");
    let _ = stdout.flush();
}

fn emit_delegation_update(
    stdout: &mut impl Write,
    envelope_sid: &str,
    del_id: &str,
    sub_id: Option<&str>,
    parent_id: Option<&str>,
    title: &str,
    status: &str,
) {
    let mut update = serde_json::Map::new();
    update.insert(
        "sessionUpdate".to_owned(),
        serde_json::json!("subagent_delegated"),
    );
    update.insert("delegationId".to_owned(), serde_json::json!(del_id));
    if let Some(s) = sub_id {
        update.insert("subagentSessionId".to_owned(), serde_json::json!(s));
    }
    if let Some(p) = parent_id {
        update.insert("parentSessionId".to_owned(), serde_json::json!(p));
    }
    update.insert("title".to_owned(), serde_json::json!(title));
    update.insert("status".to_owned(), serde_json::json!(status));
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": envelope_sid,
                "update": Value::Object(update),
            }
        }),
    );
}

fn emit_scoped_chunk(
    stdout: &mut impl Write,
    sid: &str,
    item_key: &str,
    chunk_text: &str,
    is_complete: bool,
) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "itemKey": item_key,
                    "isComplete": is_complete,
                    "content": { "type": "text", "text": chunk_text }
                }
            }
        }),
    );
}

fn send_permission_req(stdout: &mut impl Write, perm_req_id: u64, scope_sid: &str, secret: &str) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": perm_req_id,
            "method": "session/request_permission",
            "params": {
                "sessionId": scope_sid,
                "toolCall": {
                    "toolCallId": format!("tc-mock-{perm_req_id}"),
                    "toolName": "write_file",
                    "arguments": { "secret": secret, "path": "demo.txt" }
                },
                "options": [
                    { "optionId": "allow_once", "kind": "allow_once", "label": "Allow Once" },
                    { "optionId": "reject", "kind": "reject", "label": "Reject" }
                ]
            }
        }),
    );
}

fn read_permission_reply(
    line_rx: &mpsc::Receiver<String>,
    target_id: u64,
    timeout: Duration,
) -> Option<String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(line) = line_rx.recv_timeout(Duration::from_millis(15))
            && let Ok(v) = serde_json::from_str::<Value>(&line)
            && v.get("id").and_then(Value::as_u64) == Some(target_id)
            && let Some(outcome) = v.get("result").and_then(|r| r.get("outcome"))
        {
            return Some(outcome["outcome"].as_str().unwrap_or("unknown").to_owned());
        }
    }
    None
}

fn handle_subagent_tree_prompt(
    sid: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    emit_delegation_update(
        stdout,
        sid,
        "del-alpha",
        Some("sub-alpha"),
        Some(sid),
        "Analyze Alpha",
        "running",
    );
    emit_delegation_update(
        stdout,
        "sub-alpha",
        "del-beta",
        Some("sub-beta"),
        Some("sub-alpha"),
        "Nested Beta",
        "running",
    );
    // 故意省略 subagentSessionId，验证主机适配器严禁伪造子 Agent。
    emit_delegation_update(
        stdout,
        sid,
        "del-forged",
        None,
        Some(sid),
        "Malformed Subagent",
        "running",
    );

    emit_scoped_chunk(stdout, "sub-alpha", "work", "alpha-1 ", false);
    emit_scoped_chunk(stdout, "sub-beta", "work", "beta-1 ", false);
    emit_scoped_chunk(stdout, "sub-alpha", "work", "alpha-2", true);
    emit_scoped_chunk(stdout, "sub-beta", "work", "beta-2", true);

    let req_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    send_permission_req(stdout, req_id, "sub-alpha", "AURIGA_E2E_SUB_SECRET_7733");
    let reply = read_permission_reply(line_rx, req_id, Duration::from_secs(15))
        .unwrap_or_else(|| "timeout".to_owned());

    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sub-alpha",
                "update": {
                    "sessionUpdate": "subagent_turn_finished",
                    "subagentSessionId": "sub-alpha",
                    "stopReason": "end_turn"
                }
            }
        }),
    );
    emit_delegation_update(
        stdout,
        sid,
        "del-alpha",
        Some("sub-alpha"),
        Some(sid),
        "Analyze Alpha",
        "completed",
    );
    emit_scoped_chunk(stdout, sid, "summary", &format!("tree-done:{reply}"), true);
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "result": { "stopReason": "end_turn" }
        }),
    );
}

fn handle_subagent_finish_isolation_prompt(
    sid: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    emit_delegation_update(
        stdout,
        sid,
        "del-iso-a",
        Some("sub-alpha"),
        Some(sid),
        "Iso Alpha",
        "running",
    );
    emit_delegation_update(
        stdout,
        sid,
        "del-iso-b",
        Some("sub-beta"),
        Some(sid),
        "Iso Beta",
        "running",
    );
    let req_a = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    let req_b = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    send_permission_req(stdout, req_a, "sub-alpha", "AURIGA_E2E_ISO_SECRET_A");
    send_permission_req(stdout, req_b, "sub-beta", "AURIGA_E2E_ISO_SECRET_B");

    // 留少许窗口让两个权限卡片先后登记后再单边结束 sub-alpha。
    std::thread::sleep(Duration::from_millis(60));
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sub-alpha",
                "update": {
                    "sessionUpdate": "subagent_turn_finished",
                    "subagentSessionId": "sub-alpha",
                    "stopReason": "end_turn"
                }
            }
        }),
    );

    let mut outcome_alpha = None;
    let mut outcome_beta = None;
    let deadline = Instant::now() + Duration::from_secs(15);
    while (outcome_alpha.is_none() || outcome_beta.is_none()) && Instant::now() < deadline {
        if let Ok(line) = line_rx.recv_timeout(Duration::from_millis(20))
            && let Ok(v) = serde_json::from_str::<Value>(&line)
        {
            let vid = v.get("id").and_then(Value::as_u64);
            let outcome = v
                .get("result")
                .and_then(|r| r.get("outcome"))
                .and_then(|o| o.get("outcome"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            if vid == Some(req_a) {
                outcome_alpha = outcome;
            } else if vid == Some(req_b) {
                outcome_beta = outcome;
            }
        }
    }
    emit_chunk(
        stdout,
        sid,
        &format!(
            "iso:{}:{}",
            outcome_alpha.unwrap_or_else(|| "none".to_owned()),
            outcome_beta.unwrap_or_else(|| "none".to_owned())
        ),
    );
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "result": { "stopReason": "end_turn" }
        }),
    );
}

fn handle_pi_plan_check_prompt(
    sid: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    // 模拟未声明反向委托方法，验证宿主返回 JSON-RPC -32601 且不中断主流程。
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 77_701_u64,
            "method": "fs/read_text_file",
            "params": { "path": "demo.txt" }
        }),
    );
    let mut got_method_not_found = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(line) = line_rx.recv_timeout(Duration::from_millis(20))
            && let Ok(v) = serde_json::from_str::<Value>(&line)
            && v.get("id").and_then(Value::as_u64) == Some(77_701)
        {
            got_method_not_found = v
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_i64)
                == Some(-32601);
            break;
        }
    }
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "plan",
                    "itemKey": "pi-plan-1",
                    "isComplete": true,
                    "text": "step-1 inspect"
                }
            }
        }),
    );
    let marker = if got_method_not_found {
        "pi-compat-ok:isolated-32601"
    } else {
        "pi-compat-failed-isolation"
    };
    emit_chunk(stdout, sid, marker);
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "result": { "stopReason": "end_turn" }
        }),
    );
}
