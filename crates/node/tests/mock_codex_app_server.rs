//! 仅测试编译的纯净原生 `codex app-server`（`stdio` v2）确定性模拟子进程桩。
//!
//! 本目标设置 `harness = false`，绝不向 stdout 输出测试框架文本。

use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[path = "codex_app_server_interop/routed_server.rs"]
mod routed_server;

type StdoutWriter = Arc<Mutex<std::io::Stdout>>;

fn insert_observed_sandbox(result: &mut Value) {
    if let Some(path) = env::var_os("AURIGA_MOCK_OBSERVED_SANDBOX_JSON") {
        result["sandbox"] = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    }
}

fn history_items() -> Value {
    if let Some(path) = env::var_os("AURIGA_MOCK_PREVIEW_ITEMS") {
        return serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    }
    json!([
        { "type": "userMessage", "id": "u1", "content": [{ "type": "text", "text": "历史问题" }] },
        { "type": "agentMessage", "id": "a1", "text": "历史回答" }
    ])
}

#[path = "fixtures/desktop/mod.rs"]
mod package_driver;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if package_driver::run_if_selected("codex", &args) {
        return;
    }
    if args.iter().any(|a| a == "--role=grandchild-sleep") {
        if let Some(pid_path) = env::var_os("AURIGA_GRANDCHILD_PID_FILE") {
            let _ = fs::write(pid_path, std::process::id().to_string());
        }
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    if env::var_os("AURIGA_HOST_TEST_MOCK_CODEX").is_none() {
        println!("mock_codex_app_server: standby (requires AURIGA_HOST_TEST_MOCK_CODEX=1)");
        return;
    }
    run_mock_codex_app_server(&args);
    if env::var_os("AURI_TEST_HOLD_EOF").is_some() {
        std::thread::sleep(Duration::from_secs(15));
    }
}

fn append_log(path: Option<&PathBuf>, line: &str) {
    if let Some(p) = path
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

fn write_frame(stdout: &StdoutWriter, val: &Value) {
    let line = serde_json::to_string(val).expect("serialize frame");
    if let Ok(mut guard) = stdout.lock() {
        let _ = writeln!(guard, "{line}");
        let _ = guard.flush();
    }
}

fn write_raw_line(stdout: &StdoutWriter, raw: &str) {
    if let Ok(mut guard) = stdout.lock() {
        let _ = writeln!(guard, "{raw}");
        let _ = guard.flush();
    }
}

fn send_subagent_diagnostics(stdout: &StdoutWriter, root: &str, turn: &str) {
    write_frame(
        stdout,
        &json!({
            "method": "item/started",
            "params": { "threadId": root, "turnId": turn, "item": {
                "type": "collabAgentToolCall", "id": "spawn", "tool": "spawnAgent",
                "status": "inProgress", "senderThreadId": root,
                "receiverThreadIds": ["child-a", "child-b"]
            }}
        }),
    );
    for (id, thread) in [
        ("first", "child-a"),
        ("foreign", "unregistered"),
        ("second", "child-b"),
        ("parent", root),
        ("third", "child-a"),
    ] {
        write_frame(
            stdout,
            &json!({
                "id": id, "method": format!("future/\n{id}"),
                "params": { "threadId": thread, "secret": "AURIGA_E2E_CODEX_UNKNOWN_SECRET" }
            }),
        );
    }
    write_frame(
        stdout,
        &json!({
            "id": "child-approval", "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "child-a", "turnId": "child-turn", "itemId": "cmd", "startedAtMs": 1 }
        }),
    );
}

fn spawn_grandchild_if_configured() {
    if env::var_os("AURIGA_GRANDCHILD_PID_FILE").is_none() {
        return;
    }
    if let Ok(exe) = env::current_exe() {
        let _ = Command::new(exe)
            .arg("--role=grandchild-sleep")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

fn extract_prompt_text(msg: &Value) -> String {
    msg["params"]["input"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|item| item["text"].as_str())
        .unwrap_or("")
        .to_owned()
}

fn maybe_crash_once_after_turn() {
    let Some(marker) = env::var_os("AURIGA_MOCK_CODEX_CRASH_ONCE_MARKER") else {
        return;
    };
    let marker_path = PathBuf::from(marker);
    if !marker_path.exists() {
        let _ = fs::write(&marker_path, format!("{}", std::process::id()));
        std::process::exit(1);
    }
}

fn after_attachment_gate(name: String, action: impl FnOnce() + Send + 'static) {
    let gate = PathBuf::from(
        env::var_os("AURIGA_MOCK_CODEX_ATTACHMENT_GATES").expect("attachment gates directory"),
    )
    .join(name);
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !gate.is_file() {
            assert!(
                Instant::now() < deadline,
                "gate not released: {}",
                gate.display()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        action();
    });
}

fn complete_staged_attachment_turn(stdout: &StdoutWriter, thread_id: &str, turn_id: &str) {
    write_frame(
        stdout,
        &json!({
            "method": "turn/completed",
            "params": {
                "threadId": thread_id,
                "turn": { "id": turn_id, "status": "completed" }
            }
        }),
    );
}

fn unknown_between_deltas(out: &StdoutWriter, thread: &str, turn: &str) {
    let visible = |text: &str| {
        json!({"method":"item/agentMessage/delta",
        "params":{"threadId":thread,"turnId":turn,"itemId":"visible","delta":text}})
    };
    let unknown = json!({"method":"ndc-private-method","ndc-private-top":true,
        "params":{"threadId":thread,"turnId":turn,"delta":"ndc-private-body"}});
    write_raw_line(
        out,
        &format!(
            "{}\n{unknown}\n{}",
            visible("first-part"),
            visible("last-part")
        ),
    );
    complete_staged_attachment_turn(out, thread, turn);
}

fn run_staged_attachment_turn(stdout: &StdoutWriter, thread_id: String, turn_seq: u64, text: &str) {
    let turn_id = format!("turn-{turn_seq}");
    match text {
        "attachment-cancel" | "attachment-hold" => {}
        "attachment-hold-after-first" => {
            let stdout = Arc::clone(stdout);
            let previous_turn = format!("turn-{}", turn_seq - 1);
            after_attachment_gate(format!("repeat-{turn_id}"), move || {
                complete_staged_attachment_turn(&stdout, &thread_id, &previous_turn);
                write_frame(
                    &stdout,
                    &json!({
                        "method": "error",
                        "params": {
                            "threadId": thread_id,
                            "turnId": previous_turn,
                            "willRetry": false,
                            "error": { "message": "late fixture error from prior turn" }
                        }
                    }),
                );
                write_frame(
                    &stdout,
                    &json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": thread_id,
                            "turnId": turn_id,
                            "itemId": "duplicate-turn-finish-marker",
                            "delta": "duplicate-turn-finish-sent"
                        }
                    }),
                );
            });
        }
        "attachment-disconnect" => {
            after_attachment_gate(format!("disconnect-{turn_id}"), || std::process::exit(1));
        }
        _ => {
            let stdout = Arc::clone(stdout);
            after_attachment_gate(format!("finish-{turn_id}"), move || {
                complete_staged_attachment_turn(&stdout, &thread_id, &turn_id);
            });
        }
    }
}

fn reply_to_staged_attachment_steer(
    stdout: &StdoutWriter,
    request_id: &Value,
    turn_id: &str,
    text: &str,
) {
    if text == "attachment-steer-timeout" {
        return;
    }
    let (response, gate) = if text == "attachment-steer-rejected" {
        (
            json!({
                 "id": request_id,
                 "error": {
                     "code": -32000,
                     "message": "cannot steer inactive turn",
                     "data": { "codexErrorInfo": "activeTurnNotSteerable" }
                 }
            }),
            Some(format!("reject-{turn_id}")),
        )
    } else {
        (
            json!({ "id": request_id, "result": { "turnId": turn_id } }),
            text.starts_with("attachment-steer-late")
                .then(|| format!("steer-{turn_id}")),
        )
    };
    if let Some(gate) = gate {
        let stdout = Arc::clone(stdout);
        after_attachment_gate(gate, move || {
            write_frame(&stdout, &response);
        });
    } else {
        write_frame(stdout, &response);
    }
}

fn release_late_fault_notifications(stdout: &StdoutWriter, thread_id: &str, turn_id: &str) {
    let gate = env::var_os("AURIGA_MOCK_CODEX_LATE_FAULT_GATE_FILE")
        .map(PathBuf::from)
        .expect("late-fault gate path");
    wait_for_mock_gate(&gate);
    write_frame(
        stdout,
        &json!({
            "method": "item/agentMessage/delta",
            "params": {
                "threadId": thread_id,
                "turnId": turn_id,
                "itemId": "late-fault-message",
                "delta": "late-fault-after-timeout"
            }
        }),
    );
    write_frame(
        stdout,
        &json!({
            "method": "turn/completed",
            "params": {
                "threadId": thread_id,
                "turn": { "id": turn_id, "status": "interrupted" }
            }
        }),
    );
}

fn wait_for_first_turn_response_release() {
    let Some(gate) = env::var_os("AURIGA_MOCK_CODEX_TURN_START_GATE_FILE").map(PathBuf::from)
    else {
        return;
    };
    wait_for_mock_gate(&gate);
}

fn wait_for_mock_gate(gate: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !gate.exists() {
        assert!(
            Instant::now() < deadline,
            "mock gate was never released: {}",
            gate.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[allow(clippy::too_many_lines)]
fn run_mock_codex_app_server(args: &[String]) {
    if let Some(pid_path) = env::var_os("AURIGA_MOCK_CODEX_PID_FILE") {
        let _ = fs::write(pid_path, std::process::id().to_string());
    }
    if let Some(meta_path) = env::var_os("AURIGA_MOCK_CODEX_META_LOG").map(PathBuf::from) {
        let cwd = env::current_dir().map_or_else(|_| String::new(), |p| p.display().to_string());
        let args_json = serde_json::to_string(args).unwrap_or_else(|_| "[]".to_owned());
        append_log(Some(&meta_path), &format!("PID={}", std::process::id()));
        #[cfg(windows)]
        {
            let time = auriga_platform::process::test_current_process_creation().unwrap_or(0);
            append_log(
                Some(&meta_path),
                &format!("CREATED={} {time}", std::process::id()),
            );
        }
        append_log(Some(&meta_path), &format!("CWD={cwd}"));
        append_log(Some(&meta_path), &format!("ARGS={args_json}"));
        if env::var_os("AURIGA_TEST_PASSTHROUGH").is_some() {
            let matches = env::var_os("AURIGA_LOCAL_IPC_ENDPOINT").is_none()
                && env::var("AURIGA_TEST_OVERRIDE").as_deref() == Ok("hdzoverride")
                && env::var("AURIGA_TEST_PASSTHROUGH").as_deref() == Ok("hdz透传");
            append_log(Some(&meta_path), &format!("ENV_MATCH={matches}"));
        }
    }

    let mode = env::var("AURIGA_MOCK_CODEX_MODE").unwrap_or_else(|_| "normal".to_owned());
    if mode == "browser_transcript" {
        let gate = PathBuf::from(env::var_os("AURIGA_BROWSER_GATE").expect("test gate"));
        append_log(Some(&gate.join("drivers")), &std::process::id().to_string());
    }
    let delete_mode = env::var("AURIGA_MOCK_DELETE_MODE").unwrap_or_else(|_| "delete".to_owned());
    let unsubscribe_mode =
        env::var("AURIGA_MOCK_UNSUBSCRIBE_MODE").unwrap_or_else(|_| "ok".to_owned());
    let log_path = env::var_os("AURIGA_MOCK_CODEX_LOG").map(PathBuf::from);
    let wire_path = env::var_os("AURIGA_MOCK_CODEX_STDIN_LOG").map(PathBuf::from);
    // 仅测试副本旁的标记注入启动故障。旧进程不受影响。
    if let Ok(exe) = env::current_exe() {
        let marker = exe.with_extension("reject-start");
        if mode == "shared_draining_swap"
            && exe
                .file_stem()
                .is_some_and(|name| name == "mock-codex-gen2")
        {
            if !marker.exists() {
                fs::write(
                    exe.with_extension("started"),
                    serde_json::to_vec(args).expect("argv"),
                )
                .expect("record start");
            } else if fs::read(&marker).is_ok_and(|v| v == b"pending") {
                fs::write(marker, serde_json::to_vec(args).expect("argv"))
                    .expect("record rejected start");
                return;
            }
        }
    }
    let mut first_model_gate = env::var_os("AURIGA_MOCK_CODEX_MODEL_LIST_GATE_FILE");
    let stdin = std::io::stdin();
    let stdout: StdoutWriter = Arc::new(Mutex::new(std::io::stdout()));
    let mut reader = BufReader::new(stdin.lock());
    let mut raw_line = String::new();
    let mut capture = wire_path.map(|path| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open fixture log")
    });

    let mut initialize_done = false;
    let mut initialized_notified = false;
    let mut thread_start_call_idx: usize = 0;
    let mut thread_seq: u64 = 0;
    let mut turn_seq: u64 = 0;
    let mut thread_cwds: HashMap<String, String> = HashMap::new();
    let mut pending_multi_requests: HashMap<String, (String, String, String)> = HashMap::new();
    let mut pending_swap_requests: HashMap<String, (String, String)> = HashMap::new();
    let mut fault_hanging_threads: HashMap<String, String> = HashMap::new();
    let mut routes = routed_server::Routes::default();

    loop {
        raw_line.clear();
        if reader.read_line(&mut raw_line).unwrap_or(0) == 0 {
            break;
        }
        if let Some(file) = &mut capture {
            file.write_all(format!("{}\t{raw_line}", std::process::id()).as_bytes())
                .expect("capture fixture request");
        }
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        append_log(log_path.as_ref(), trimmed);
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            break;
        };
        // 校验出站均省略 "jsonrpc" 字段。
        if msg.get("jsonrpc").is_some() {
            append_log(log_path.as_ref(), "ERROR_UNEXPECTED_JSONRPC_FIELD");
        }

        let id = msg.get("id").cloned();
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        if id.is_none() {
            if method == "initialized" {
                if !initialize_done {
                    append_log(log_path.as_ref(), "ERROR_INITIALIZED_BEFORE_INITIALIZE");
                    break;
                }
                initialized_notified = true;
            }
            continue;
        }
        let req_id = id.expect("checked");

        match method.as_str() {
            "initialize" => {
                if mode == "handshake_hang" {
                    spawn_grandchild_if_configured();
                    std::thread::sleep(Duration::from_secs(30));
                    return;
                }
                if mode == "handshake_reject" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32000, "message": "handshake rejected sk-secret-xyz /etc/passwd" }
                        }),
                    );
                    return;
                }
                if mode == "oversize_line" {
                    let huge = "X".repeat(4 * 1024 * 1024 + 512);
                    if let Ok(mut guard) = stdout.lock() {
                        let _ = guard.write_all(huge.as_bytes());
                        let _ = guard.flush();
                    }
                    std::thread::sleep(Duration::from_secs(10));
                    return;
                }
                initialize_done = true;
                // 故意混入空行心跳与大整数扩展字段验证 Headerless + 容错。
                write_raw_line(&stdout, "");
                write_raw_line(&stdout, "   ");
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "userAgent": "mock-codex/0.172.0",
                            "platformOs": env::consts::OS,
                            "bigInt": 9_007_199_254_740_993_u64,
                            "pid": std::process::id()
                        }
                    }),
                );
            }
            _ if !initialized_notified => {
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32600, "message": "not initialized: initialized notification missing" }
                    }),
                );
            }
            "thread/start" => {
                thread_start_call_idx += 1;
                if let Ok(seq_raw) = env::var("AURIGA_MOCK_CODEX_THREAD_START_ERROR_SEQUENCE")
                    && let Some(token) = seq_raw
                        .split(',')
                        .nth(thread_start_call_idx - 1)
                        .map(str::trim)
                {
                    match token {
                        "401" => {
                            write_frame(
                                &stdout,
                                &json!({
                                    "id": req_id,
                                    "error": { "code": 401, "message": "401 unauthorized sk-codex-risk-secret-401" }
                                }),
                            );
                            continue;
                        }
                        "403" => {
                            write_frame(
                                &stdout,
                                &json!({
                                    "id": req_id,
                                    "error": { "code": 403, "message": "HTTP 403 Forbidden sk-codex-risk-secret-403" }
                                }),
                            );
                            continue;
                        }
                        "429" => {
                            write_frame(
                                &stdout,
                                &json!({
                                    "id": req_id,
                                    "error": { "code": 429, "message": "rate limit exceeded sk-codex-risk-secret-429" }
                                }),
                            );
                            continue;
                        }
                        _ => {}
                    }
                }
                if mode == "error_on_thread_start" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": 429, "message": "rate limit exceeded" }
                        }),
                    );
                    continue;
                }
                thread_seq =
                    if let Some(seq_path) = env::var_os("AURIGA_MOCK_CODEX_THREAD_SEQ_FILE") {
                        let next = fs::read_to_string(&seq_path)
                            .ok()
                            .and_then(|s| s.trim().parse::<u64>().ok())
                            .unwrap_or(thread_seq)
                            + 1;
                        let _ = fs::write(&seq_path, next.to_string());
                        next
                    } else {
                        thread_seq + 1
                    };
                let root_id = format!("codex-raw-root-{thread_seq}");
                let req_cwd = msg["params"]["cwd"].as_str().unwrap_or("").to_owned();
                thread_cwds.insert(root_id.clone(), req_cwd);
                if env::var_os("AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG").is_some() {
                    let obs = json!({
                        "model": msg["params"].get("model").cloned().unwrap_or(Value::Null),
                        "approvalPolicy": msg["params"].get("approvalPolicy").cloned().unwrap_or(Value::Null),
                        "sandbox": msg["params"].get("sandbox").cloned().unwrap_or(Value::Null),
                    });
                    append_log(
                        log_path.as_ref(),
                        &format!("OBSERVED_THREAD_START_CONFIG={obs}"),
                    );
                }
                let mut result = json!({
                    "thread": {
                        "id": root_id,
                        "cwd": msg["params"]["cwd"],
                        "updatedAt": 1_764_900_000_i64,
                        "x_pid": std::process::id()
                    }
                });
                insert_observed_sandbox(&mut result);
                write_frame(&stdout, &json!({"id":req_id,"result":result}));
                if mode == "routed-lifecycle" {
                    routes.established(&stdout, &root_id, false);
                }
                if mode == "adjacent_approval" {
                    // 先发一条未绑定线程的越权审批，再发一条绑定根线程的紧邻审批。
                    write_frame(
                        &stdout,
                        &json!({
                            "id": "rogue-req-1",
                            "method": "item/commandExecution/requestApproval",
                            "params": {
                                "threadId": "external-rogue-thread",
                                "turnId": "t0",
                                "itemId": "item-rogue",
                                "command": "rm -rf /",
                                "startedAtMs": 1
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "id": 9901,
                            "method": "item/fileChange/requestApproval",
                            "params": {
                                "threadId": root_id,
                                "turnId": "t0",
                                "itemId": "item-adj",
                                "reason": "allow edit",
                                "startedAtMs": 2
                            }
                        }),
                    );
                }
            }
            "thread/resume" => {
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1")
                    .to_owned();
                let req_cwd = msg["params"]["cwd"].as_str().unwrap_or("").to_owned();
                thread_cwds.insert(tid.clone(), req_cwd);
                let mut res_obj = serde_json::Map::new();
                res_obj.insert(
                    "thread".to_owned(),
                    json!({ "id": tid, "cwd": msg["params"]["cwd"] }),
                );
                if let Ok(m) = env::var("AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL") {
                    res_obj.insert("model".to_owned(), json!(m));
                }
                if let Ok(s) = env::var("AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX") {
                    res_obj.insert("sandbox".to_owned(), json!(s));
                }
                if let Ok(ap) = env::var("AURIGA_MOCK_CODEX_RESUME_OBSERVED_APPROVAL_POLICY") {
                    res_obj.insert("approvalPolicy".to_owned(), json!(ap));
                }
                if let Ok(re) = env::var("AURIGA_MOCK_CODEX_RESUME_OBSERVED_REASONING_EFFORT") {
                    res_obj.insert("reasoningEffort".to_owned(), json!(re));
                }
                let mut res_obj = Value::Object(res_obj);
                insert_observed_sandbox(&mut res_obj);
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": res_obj
                    }),
                );
                if mode == "routed-lifecycle" {
                    routes.established(&stdout, &tid, true);
                }
            }
            "thread/unsubscribe" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("").to_owned();
                if mode == "routed-lifecycle" {
                    routes.late(&stdout, &tid);
                }
                append_log(log_path.as_ref(), &format!("UNSUBSCRIBED={tid}"));
                match unsubscribe_mode.as_str() {
                    "unsupported" => write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32601, "message": "method not found: thread/unsubscribe" }
                        }),
                    ),
                    "hang" => {
                        let out = Arc::clone(&stdout);
                        let rid = req_id.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(10));
                            write_frame(
                                &out,
                                &json!({
                                    "id": rid,
                                    "result": { "status": "unsubscribed" }
                                }),
                            );
                        });
                    }
                    _ => write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": { "status": "unsubscribed" }
                        }),
                    ),
                }
            }
            "thread/list" => {
                let cursor = msg["params"]["cursor"].as_str();
                if cursor.is_none() {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "data": [
                                    {
                                        "id": "ext-thr-1",
                                        "cwd": msg["params"]["cwd"],
                                        "name": "会话一",
                                        "updatedAt": 1_764_900_100_i64,
                                        "mockPid": std::process::id()
                                    }
                                ],
                                "nextCursor": "page-2"
                            }
                        }),
                    );
                } else {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "data": [
                                    {
                                        "id": "ext-thr-2",
                                        "cwd": msg["params"]["cwd"],
                                        "preview": "第二页摘要",
                                        "updatedAt": 1_764_900_200_i64,
                                        "mockPid": std::process::id()
                                    }
                                ],
                                "nextCursor": Value::Null
                            }
                        }),
                    );
                }
            }
            "thread/read" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("ext-thr-1");
                let include_turns = msg["params"]["includeTurns"].as_bool().unwrap_or(false);
                if !include_turns {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32602, "message": "expected includeTurns=true" }
                        }),
                    );
                    continue;
                }
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "thread": {
                                "id": tid,
                                "mockPid": std::process::id(),
                                "turns": [
                                    {
                                        "id": "turn-hist-1",
                                        "status": "completed",
                                        "items": history_items()
                                    }
                                ]
                            }
                        }
                    }),
                );
            }
            "thread/delete" => match delete_mode.as_str() {
                "delete" => write_frame(&stdout, &json!({ "id": req_id, "result": {} })),
                "null" => write_frame(&stdout, &json!({"id":req_id,"result":null})),
                "conflict" => write_frame(&stdout, &json!({"id":req_id,"result":{},"error":null})),
                "null_method" => {
                    write_frame(&stdout, &json!({"id":req_id,"method":null,"result":{}}));
                }
                "array_error" => write_frame(
                    &stdout,
                    &json!({"id":req_id,"error":[-32601,"unsupported",null]}),
                ),
                "null_result_error" => write_frame(
                    &stdout,
                    &json!({
                        "id":req_id,"result":null,"error":{"code":-32601,"message":"unsupported"}
                    }),
                ),
                "null_method_error" => write_frame(
                    &stdout,
                    &json!({
                        "id":req_id,"method":null,"error":{"code":-32601,"message":"unsupported"}
                    }),
                ),
                "archive_only" | "none" => write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32601, "message": "method not found: thread/delete" }
                    }),
                ),
                _ => write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32010, "message": "permission denied" }
                    }),
                ),
            },
            "thread/archive" => {
                if delete_mode == "none" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32601, "message": "method not found: thread/archive" }
                        }),
                    );
                } else {
                    write_frame(&stdout, &json!({ "id": req_id, "result": {} }));
                }
            }
            "model/list" => {
                // 孙进程 PID 同时证明请求已抵达。每个守护只创建一次，避免后续请求覆盖 PID。
                if let Some(gate) = first_model_gate.take() {
                    spawn_grandchild_if_configured();
                    wait_for_mock_gate(std::path::Path::new(&gate));
                }
                if mode == "model_list_silent" {
                    // 只搁置此请求，保持连接和其他 RPC 正常。
                    continue;
                }
                if mode == "b03_caps" {
                    let data = if let Some(path) = env::var_os("AURIGA_MOCK_CODEX_MODELS_FILE")
                        && let Ok(raw) = fs::read_to_string(path)
                        && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
                    {
                        parsed
                    } else {
                        json!([
                            {
                                "id": "gpt-5.4",
                                "model": "gpt-5.4",
                                "isDefault": true,
                                "defaultReasoningEffort": "high",
                                "supportedReasoningEfforts": [
                                    { "reasoningEffort": "low" },
                                    { "reasoningEffort": "medium" },
                                    { "reasoningEffort": "high" }
                                ],
                                "xOrder": 9_007_199_254_740_993_u64
                            },
                            {
                                "id": "gpt-5.4-mini",
                                "model": "gpt-5.4-mini",
                                "isDefault": false,
                                "defaultReasoningEffort": "low",
                                "supportedReasoningEfforts": [
                                    { "reasoningEffort": "low" },
                                    { "reasoningEffort": "medium" }
                                ]
                            },
                            {
                                "id": "codex-b03-preview",
                                "model": "codex-b03-preview",
                                "isDefault": false,
                                "defaultReasoningEffort": "medium",
                                "supportedReasoningEfforts": [
                                    { "reasoningEffort": "medium" },
                                    { "reasoningEffort": "high" }
                                ]
                            }
                        ])
                    };
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "data": data,
                                "nextCursor": null
                            }
                        }),
                    );
                } else if mode == "superset_e2e" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "data": [
                                    {
                                        "id": "gpt-5.4",
                                        "model": "gpt-5.4",
                                        "isDefault": true,
                                        "defaultReasoningEffort": "high",
                                        "supportedReasoningEfforts": [
                                            { "reasoningEffort": "low" },
                                            { "reasoningEffort": "medium" },
                                            { "reasoningEffort": "high" }
                                        ]
                                    }
                                ],
                                "nextCursor": null
                            }
                        }),
                    );
                } else {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32601, "message": format!("unknown method: {method}") }
                        }),
                    );
                }
            }
            "turn/start" => {
                turn_seq += 1;
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1")
                    .to_owned();
                let turn_id = if mode == "codec_boundary" && turn_seq == 1 {
                    env::var("AURIGA_MOCK_CODEX_FIRST_TURN").unwrap_or_else(|_| "turn-1".into())
                } else {
                    format!("turn-{turn_seq}")
                };
                let prompt_text = extract_prompt_text(&msg);

                let effort = msg["params"]["effort"].as_str().unwrap_or("");
                if !effort.is_empty() {
                    append_log(log_path.as_ref(), &format!("OBSERVED_EFFORT={effort}"));
                }
                if env::var_os("AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG").is_some() {
                    let obs = json!({
                        "turnSeq": turn_seq,
                        "model": msg["params"].get("model").cloned().unwrap_or(Value::Null),
                        "approvalPolicy": msg["params"].get("approvalPolicy").cloned().unwrap_or(Value::Null),
                        "sandboxPolicy": msg["params"].get("sandboxPolicy").cloned().unwrap_or(Value::Null),
                    });
                    append_log(log_path.as_ref(), &format!("OBSERVED_TURN_CONFIG={obs}"));
                }
                if mode == "turn_start_hang" {
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                }
                if prompt_text.contains("[MOCK_RPC_401]") {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": 401, "message": "401 unauthorized sk-codex-risk-secret-rpc-401" }
                        }),
                    );
                    continue;
                }
                if prompt_text.contains("[MOCK_RPC_403]") {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": 403, "message": "HTTP 403 PolicyRestricted sk-codex-risk-secret-rpc-403" }
                        }),
                    );
                    continue;
                }
                if prompt_text.contains("[MOCK_RPC_429]") {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32002, "message": "insufficient_quota sk-codex-risk-secret-rpc-429" }
                        }),
                    );
                    continue;
                }
                if mode == "soft_cancel_reuse" && turn_seq == 1 {
                    wait_for_first_turn_response_release();
                }
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );
                write_raw_line(&stdout, "");
                write_frame(
                    &stdout,
                    &json!({
                        "method": "turn/started",
                        "params": {
                            "threadId": tid,
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );

                match mode.as_str() {
                    "codec_unknown" => unknown_between_deltas(&stdout, &tid, &turn_id),
                    "codec_boundary" if prompt_text == "hold-codec-turn" => {
                        let output = Arc::clone(&stdout);
                        after_attachment_gate(format!("finish-{turn_seq}"), move || {
                            complete_staged_attachment_turn(&output, &tid, &turn_id);
                        });
                    }
                    "codec_boundary" => complete_staged_attachment_turn(&stdout, &tid, &turn_id),
                    "routed" => routes.start(&stdout, &tid, &turn_id, &prompt_text),
                    "routed-lifecycle" => routes.turn(&stdout, tid, turn_id, &prompt_text),
                    "browser_transcript" => browser_turn(&stdout, &tid, &turn_id, &prompt_text),
                    "staged_attachment_lifecycle" => {
                        run_staged_attachment_turn(&stdout, tid, turn_seq, &prompt_text);
                    }
                    "shared_multi_tenant" => {
                        let cwd_val = thread_cwds.get(&tid).cloned().unwrap_or_default();
                        if prompt_text.contains("multi_concurrent") {
                            let appr_id = format!("multi-appr-{tid}");
                            let ui_id = format!("multi-ui-{tid}");
                            let child_id = format!("sub-{tid}");
                            pending_multi_requests.insert(
                                appr_id.clone(),
                                (tid.clone(), turn_id.clone(), "appr".to_owned()),
                            );
                            pending_multi_requests.insert(
                                ui_id.clone(),
                                (tid.clone(), turn_id.clone(), "ui".to_owned()),
                            );
                            let out = Arc::clone(&stdout);
                            let tid_bg = tid.clone();
                            let turn_bg = turn_id.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(30));
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "item/started",
                                        "params": {
                                            "threadId": tid_bg,
                                            "turnId": turn_bg,
                                            "item": {
                                                "type": "collabAgentToolCall",
                                                "id": format!("collab-{tid_bg}"),
                                                "tool": "spawnAgent",
                                                "status": "inProgress",
                                                "senderThreadId": tid_bg,
                                                "receiverThreadIds": [child_id],
                                                "prompt": format!("subtask for {tid_bg}"),
                                                "agentsStates": {
                                                    child_id.clone(): { "status": "running" }
                                                }
                                            }
                                        }
                                    }),
                                );
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "item/agentMessage/delta",
                                        "params": {
                                            "threadId": child_id,
                                            "turnId": format!("child-turn-{tid_bg}"),
                                            "itemId": format!("child-msg-{tid_bg}"),
                                            "delta": format!("child-delta-for:{tid_bg}")
                                        }
                                    }),
                                );
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "turn/completed",
                                        "params": {
                                            "threadId": child_id,
                                            "turn": { "id": format!("child-turn-{tid_bg}"), "status": "completed" }
                                        }
                                    }),
                                );
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "item/agentMessage/delta",
                                        "params": {
                                            "threadId": tid_bg,
                                            "turnId": turn_bg,
                                            "itemId": format!("msg-{tid_bg}"),
                                            "delta": format!("pid={};tid={tid_bg};cwd={cwd_val};", std::process::id())
                                        }
                                    }),
                                );
                                write_frame(
                                    &out,
                                    &json!({
                                        "id": appr_id,
                                        "method": "item/commandExecution/requestApproval",
                                        "params": {
                                            "threadId": tid_bg,
                                            "turnId": turn_bg,
                                            "itemId": format!("cmd-{tid_bg}"),
                                            "startedAtMs": 1
                                        }
                                    }),
                                );
                                write_frame(
                                    &out,
                                    &json!({
                                        "id": ui_id,
                                        "method": "item/tool/requestUserInput",
                                        "params": {
                                            "threadId": tid_bg,
                                            "turnId": turn_bg,
                                            "itemId": format!("ui-{tid_bg}"),
                                            "questions": [{
                                                "id": "ws_choice",
                                                "header": "确认",
                                                "question": format!("确认 {tid_bg}"),
                                                "isOther": true,
                                                "options": [
                                                    { "id": "ans-A", "label": "ans-A" },
                                                    { "id": "ans-B", "label": "ans-B" },
                                                    { "id": "ans-C", "label": "ans-C" }
                                                ]
                                            }]
                                        }
                                    }),
                                );
                            });
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": format!("msg-{turn_seq}"),
                                        "delta": format!("pid={};tid={tid};cwd={cwd_val}", std::process::id())
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                            maybe_crash_once_after_turn();
                        }
                    }
                    "shared_cancel_isolation" => {
                        if prompt_text.contains("hang_fault") {
                            fault_hanging_threads.insert(tid.clone(), turn_id.clone());
                            spawn_grandchild_if_configured();
                        } else if prompt_text.contains("healthy_stream") {
                            let out = Arc::clone(&stdout);
                            let tid_bg = tid.clone();
                            let turn_bg = turn_id.clone();
                            let (fault_thread, fault_turn) = fault_hanging_threads
                                .iter()
                                .next()
                                .expect("fault turn must be running before the healthy turn");
                            let (fault_thread, fault_turn) =
                                (fault_thread.clone(), fault_turn.clone());
                            std::thread::spawn(move || {
                                for step in 0..8 {
                                    if step == 4 {
                                        release_late_fault_notifications(
                                            &out,
                                            &fault_thread,
                                            &fault_turn,
                                        );
                                    }
                                    write_frame(
                                        &out,
                                        &json!({
                                            "method": "item/agentMessage/delta",
                                            "params": {
                                                "threadId": tid_bg,
                                                "turnId": turn_bg,
                                                "itemId": "healthy-msg",
                                                "delta": format!("h{step}-")
                                            }
                                        }),
                                    );
                                }
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "turn/completed",
                                        "params": {
                                            "threadId": tid_bg,
                                            "turn": { "id": turn_bg, "status": "completed" }
                                        }
                                    }),
                                );
                            });
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": format!("msg-iso-{turn_seq}"),
                                        "delta": format!("iso-pid={}", std::process::id())
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        }
                    }
                    "shared_draining_swap" => {
                        let gen_tag =
                            env::var("AURIGA_MOCK_CODEX_GEN").unwrap_or_else(|_| "gen1".to_owned());
                        if prompt_text.contains("hold_in_flight") {
                            let req_key = format!("swap-appr-{tid}-{turn_seq}");
                            pending_swap_requests
                                .insert(req_key.clone(), (tid.clone(), turn_id.clone()));
                            write_frame(
                                &stdout,
                                &json!({
                                    "id": req_key,
                                    "method": "item/commandExecution/requestApproval",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": "swap-hold-item",
                                        "startedAtMs": 1
                                    }
                                }),
                            );
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": format!("msg-swap-{turn_seq}"),
                                        "delta": format!("swap-pid={};gen={gen_tag}", std::process::id())
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        }
                    }
                    "unbound_noise_only" => {
                        let out = Arc::clone(&stdout);
                        let turn_bg = turn_id.clone();
                        std::thread::spawn(move || {
                            for idx in 0..8 {
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "item/agentMessage/delta",
                                        "params": {
                                            "threadId": "noise-external-thread",
                                            "turnId": turn_bg,
                                            "itemId": format!("noise-{idx}"),
                                            "delta": "should be ignored"
                                        }
                                    }),
                                );
                                std::thread::sleep(Duration::from_millis(80));
                            }
                        });
                    }
                    "hang_ignore_interrupt" => {
                        fault_hanging_threads.insert(tid.clone(), turn_id.clone());
                        spawn_grandchild_if_configured();
                    }
                    "soft_cancel_reuse" => {
                        if turn_seq == 1 {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": "msg-1",
                                        "delta": "partial-before-interrupt"
                                    }
                                }),
                            );
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": "msg-2",
                                        "delta": format!("reused-pid={}", std::process::id())
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        }
                    }
                    "approval_matrix" => {
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "rogue-99",
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": "rogue-thread",
                                    "turnId": turn_id,
                                    "itemId": "rogue-item",
                                    "startedAtMs": 1
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": 7701,
                                "method": "experimental/clientQuery",
                                "params": { "threadId": tid }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "req-str-resolve",
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "cmd-resolved",
                                    "command": "echo secret-cmd",
                                    "startedAtMs": 2
                                }
                            }),
                        );
                        std::thread::sleep(Duration::from_millis(250));
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "serverRequest/resolved",
                                "params": {
                                    "threadId": tid,
                                    "requestId": "req-str-resolve"
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": 7702,
                                "method": "item/fileChange/requestApproval",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "fc-real",
                                    "startedAtMs": 3
                                }
                            }),
                        );
                    }
                    "approval_suspend" => {
                        write_frame(
                            &stdout,
                            &json!({
                                "id": 8801,
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "cmd-suspend",
                                    "startedAtMs": 1
                                }
                            }),
                        );
                    }
                    "available_decisions_passthrough" => {
                        let raw_line = format!(
                            r#"{{"id":9951,"method":"item/commandExecution/requestApproval","params":{{"threadId":"{tid}","turnId":"{turn_id}","itemId":"cmd-blind-1","reason":"SECRET_PASSTHROUGH_CMD ssh prod.internal.corp","availableDecisions":["accept",{{"acceptWithExecpolicyAmendment":{{"execpolicy_amendment":["ssh","prod.internal.corp"]}}}},{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"api.internal.corp","action":"allow"}}}}}},{{"futureRule":{{"seq":900719925474099312345,"nested":true}}}},"cancel"]}}}}"#
                        );
                        write_raw_line(&stdout, &raw_line);
                    }
                    "subagent_diagnostics" => send_subagent_diagnostics(&stdout, &tid, &turn_id),
                    "collab_subagent" => {
                        // TRNS-033：同根前一轮通知迟到。子线程随后有独立的有效 turnId。
                        write_frame(
                            &stdout,
                            &json!({
                                "method":"item/agentMessage/delta",
                                "params":{"threadId":tid,"turnId":"stale-old-turn","itemId":"late-item","delta":"stale-old-delta"}
                            }),
                        );
                        let child_id = "codex-child-thread-1";
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/started",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "item": {
                                        "type": "collabAgentToolCall",
                                        "id": "collab-1",
                                        "tool": "spawnAgent",
                                        "status": "inProgress",
                                        "senderThreadId": tid,
                                        "receiverThreadIds": [child_id],
                                        "prompt": "subtask alpha",
                                        "agentsStates": {
                                            child_id: { "status": "running", "message": "working" }
                                        }
                                    }
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": child_id,
                                    "turnId": "child-turn-1",
                                    "itemId": "child-msg-1",
                                    "delta": "child-output"
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "child-appr-1",
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": child_id,
                                    "turnId": "child-turn-1",
                                    "itemId": "child-cmd-1",
                                    "startedAtMs": 5
                                }
                            }),
                        );
                    }
                    "adjacent_approval" => {}
                    "elicit_happy" => {
                        write_frame(
                            &stdout,
                            &json!({
                                "id": 9101,
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "elicit-q-1",
                                    "questions": [
                                        {
                                            "id": "deploy_env",
                                            "header": "环境选择",
                                            "question": "请选择目标发布环境",
                                            "isOther": true,
                                            "options": [
                                                { "label": "Staging [AURIGA_E2E_CODEX_SECRET_OPT]", "description": "预发布环境" },
                                                { "label": "Production", "description": "生产环境" }
                                            ]
                                        },
                                        {
                                            "id": "confirm_mode",
                                            "header": "确认方式",
                                            "question": "确认重复ID去重与单选",
                                            "isOther": false,
                                            "options": [
                                                { "id": "dup", "label": "第一选项", "description": "desc1" },
                                                { "id": "dup", "label": "第二选项", "description": "desc2" }
                                            ]
                                        }
                                    ]
                                }
                            }),
                        );
                    }
                    "elicit_subagent_and_unbound_and_resolved" => {
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "rogue-ui-1",
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": "rogue-codex-thread",
                                    "turnId": turn_id,
                                    "itemId": "rogue-ui-item",
                                    "questions": [{
                                        "id": "q_rogue",
                                        "question": "should be rejected immediately",
                                        "options": [{ "id": "x", "label": "X" }]
                                    }]
                                }
                            }),
                        );
                        let child_id = "codex-elicit-child-1";
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/started",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "item": {
                                        "type": "collabAgentToolCall",
                                        "id": "collab-elicit-1",
                                        "tool": "spawnAgent",
                                        "status": "inProgress",
                                        "senderThreadId": tid,
                                        "receiverThreadIds": [child_id],
                                        "prompt": "subagent elicit check"
                                    }
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "child-ui-resolved",
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": child_id,
                                    "turnId": "child-turn-1",
                                    "itemId": "child-ui-item-1",
                                    "questions": [{
                                        "id": "q_res",
                                        "question": "待服务端主动撤回",
                                        "options": [{ "id": "opt1", "label": "选项1" }]
                                    }]
                                }
                            }),
                        );
                        std::thread::sleep(Duration::from_millis(250));
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "serverRequest/resolved",
                                "params": {
                                    "threadId": child_id,
                                    "requestId": "child-ui-resolved"
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "id": "child-ui-live",
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": child_id,
                                    "turnId": "child-turn-1",
                                    "itemId": "child-ui-item-2",
                                    "questions": [{
                                        "id": "q_live",
                                        "question": "请前端完成此子会话提问",
                                        "isOther": true,
                                        "options": [{ "id": "ok", "label": "继续执行" }]
                                    }]
                                }
                            }),
                        );
                    }
                    "elicit_suspend_grandchild" => {
                        spawn_grandchild_if_configured();
                        write_frame(
                            &stdout,
                            &json!({
                                "id": 9201,
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "elicit-suspend-item",
                                    "questions": [{
                                        "id": "suspend_q",
                                        "question": "挂起等待取消或停机 [AURIGA_E2E_CODEX_SECRET_SUSPEND]",
                                        "isOther": false,
                                        "options": [{ "id": "ok", "label": "确认" }]
                                    }]
                                }
                            }),
                        );
                    }
                    "superset_e2e" => {
                        if turn_seq == 1 {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/diff/updated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "diff": "--- a/x.txt\n+++ b/x.txt\n+preview"
                                    }
                                }),
                            );
                            let huge_patch = "+".to_owned() + &"x".repeat(20_000);
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/fileChange/patchUpdated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": "patch-item-1",
                                        "changes": [
                                            {
                                                "path": "src/main.rs",
                                                "kind": { "type": "update", "move_path": "src/app.rs" },
                                                "diff": huge_patch
                                            }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "thread/tokenUsage/updated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "tokenUsage": {
                                            "last": {
                                                "inputTokens": 50,
                                                "cachedInputTokens": 10,
                                                "outputTokens": 20,
                                                "reasoningOutputTokens": 5,
                                                "totalTokens": 70
                                            },
                                            "total": {
                                                "inputTokens": 150,
                                                "cachedInputTokens": 40,
                                                "cacheWriteInputTokens": 12,
                                                "outputTokens": 60,
                                                "reasoningOutputTokens": 15,
                                                "totalTokens": 210
                                            },
                                            "modelContextWindow": 200_000
                                        }
                                    }
                                }),
                            );
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": "msg-2",
                                        "delta": "after-turn-two"
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        }
                    }
                    "plan_checklist_unbound_watchdog" => {
                        let out = Arc::clone(&stdout);
                        let turn_bg = turn_id.clone();
                        std::thread::spawn(move || {
                            for idx in 0..8 {
                                write_frame(
                                    &out,
                                    &json!({
                                        "method": "turn/plan/updated",
                                        "params": {
                                            "threadId": "external-rogue-thread",
                                            "turnId": turn_bg,
                                            "explanation": "ROGUE_WATCHDOG_SENTINEL",
                                            "plan": [
                                                { "step": format!("ROGUE_STEP_{idx}"), "status": "inProgress" }
                                            ]
                                        }
                                    }),
                                );
                                std::thread::sleep(Duration::from_millis(80));
                            }
                        });
                    }
                    "plan_checklist_e2e" => {
                        if turn_seq == 1 {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": "external-rogue-thread",
                                        "turnId": turn_id,
                                        "explanation": "ROGUE_TITLE_MUST_DROP",
                                        "plan": [
                                            { "step": "ROGUE_STEP_MUST_DROP", "status": "inProgress" }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "explanation": "CODEX_PLAN_TITLE_SENTINEL_R1",
                                        "plan": [
                                            { "step": "CODEX_STEP_1_SENTINEL", "status": "inProgress" },
                                            { "step": "   ", "status": "pending" },
                                            { "step": "CODEX_STEP_2_SENTINEL", "status": "pending" }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "explanation": "CODEX_PLAN_TITLE_SENTINEL_R1",
                                        "plan": [
                                            { "step": "CODEX_STEP_1_SENTINEL", "status": "completed" },
                                            { "step": "CODEX_STEP_2_SENTINEL", "status": "future_codex_state" }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/started",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "item": {
                                            "type": "collabAgentToolCall",
                                            "id": "collab-plan-1",
                                            "tool": "spawnAgent",
                                            "status": "inProgress",
                                            "senderThreadId": tid,
                                            "receiverThreadIds": ["codex-sub-plan-1"],
                                            "prompt": "Subagent Plan Task",
                                            "agentsStates": {
                                                "codex-sub-plan-1": { "status": "running" }
                                            }
                                        }
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": "codex-sub-plan-1",
                                        "turnId": "sub-turn-1",
                                        "explanation": null,
                                        "plan": [
                                            { "step": "CODEX_SUB_STEP_SENTINEL", "status": "completed" }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": "codex-sub-plan-1",
                                        "turn": { "id": "sub-turn-1", "status": "completed" }
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "item": {
                                            "type": "plan",
                                            "id": "plan-item-compat-1",
                                            "text": "compat-item-plan-text"
                                        }
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        } else {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "explanation": "CODEX_PLAN_TITLE_SENTINEL_R2",
                                        "plan": [
                                            { "step": "CODEX_R2_STEP_SENTINEL", "status": "completed" }
                                        ]
                                    }
                                }),
                            );
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        }
                    }
                    "steer_not_steerable" => {
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "msg-pre-steer",
                                    "delta": "before-bad-steer"
                                }
                            }),
                        );
                    }
                    _ => {
                        if prompt_text.contains("[UNKNOWN_REVERSE_REQUEST]") {
                            write_frame(
                                &stdout,
                                &json!({
                                    "id": "codex-unk-1",
                                    "method": "experimental/futureInteraction",
                                    "params": {
                                        "threadId": tid,
                                        "secret": "AURIGA_E2E_CODEX_UNKNOWN_SECRET"
                                    }
                                }),
                            );
                            continue;
                        }
                        if prompt_text.contains("[MOCK_TURN_FAILED_401]") {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": {
                                            "id": turn_id,
                                            "status": "failed",
                                            "error": {
                                                "message": "401 unauthorized sk-codex-risk-secret-turn-401"
                                            }
                                        }
                                    }
                                }),
                            );
                            continue;
                        }
                        if prompt_text.contains("[MOCK_TURN_FAILED_403]") {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": {
                                            "id": turn_id,
                                            "status": "failed",
                                            "error": {
                                                "message": "request rejected",
                                                "additionalDetails": "403 PolicyRestricted sk-codex-risk-secret-turn-403"
                                            }
                                        }
                                    }
                                }),
                            );
                            continue;
                        }
                        if prompt_text.contains("[MOCK_ERROR_NOTIF_429]") {
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "error",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "willRetry": false,
                                        "error": {
                                            "message": "upstream failure",
                                            "codexErrorInfo": {
                                                "code": "usageLimitExceeded",
                                                "token": "sk-codex-risk-secret-notif-429"
                                            }
                                        }
                                    }
                                }),
                            );
                            continue;
                        }
                        let emit_big_diff = env::var("AURIGA_MOCK_EMIT_BIG_DIFF_ON_TURN")
                            .is_ok_and(|v| {
                                v.split(',')
                                    .filter_map(|s| s.trim().parse::<u64>().ok())
                                    .any(|n| n == turn_seq)
                            });
                        if emit_big_diff {
                            let huge_patch = "+".to_owned() + &"y".repeat(20_000);
                            write_frame(
                                &stdout,
                                &json!({
                                    "method": "item/fileChange/patchUpdated",
                                    "params": {
                                        "threadId": tid,
                                        "turnId": turn_id,
                                        "itemId": format!("patch-big-{turn_seq}"),
                                        "changes": [
                                            {
                                                "path": "src/generated_big.rs",
                                                "kind": { "type": "update", "move_path": null },
                                                "diff": huge_patch
                                            }
                                        ]
                                    }
                                }),
                            );
                        }
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "experimental/telemetry",
                                "params": { "threadId": tid, "metric": 42 }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/started",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "item": {
                                        "type": "experimentalFutureItem",
                                        "id": "fut-1",
                                        "big": 9_007_199_254_740_993_u64
                                    }
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": tid,
                                    "turnId": turn_id,
                                    "itemId": "msg-main",
                                    "delta": format!("ok-pid={}\u{2028}line2\u{2029}line3", std::process::id())
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "turn/completed",
                                "params": {
                                    "threadId": tid,
                                    "turn": { "id": turn_id, "status": "completed" }
                                }
                            }),
                        );
                        maybe_crash_once_after_turn();
                    }
                }
            }
            "turn/interrupt" => {
                if mode == "routed-lifecycle" {
                    routes.finish_sibling(&stdout);
                }
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1");
                if mode == "hang_ignore_interrupt" || fault_hanging_threads.contains_key(tid) {
                    continue;
                }
                let turn_id = msg["params"]["turnId"].as_str().unwrap_or("turn-1");
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {}
                    }),
                );
                write_frame(
                    &stdout,
                    &json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": tid,
                            "turn": { "id": turn_id, "status": "interrupted" }
                        }
                    }),
                );
            }
            "turn/steer" => {
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1")
                    .to_owned();
                let expected = msg["params"]["expectedTurnId"]
                    .as_str()
                    .unwrap_or("turn-1")
                    .to_owned();
                if matches!(
                    mode.as_str(),
                    "staged_attachment_lifecycle" | "codec_boundary"
                ) {
                    reply_to_staged_attachment_steer(
                        &stdout,
                        &req_id,
                        &expected,
                        &extract_prompt_text(&msg),
                    );
                } else if mode == "steer_not_steerable" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": {
                                "code": -32000,
                                "message": "cannot steer inactive turn",
                                "data": { "codexErrorInfo": "activeTurnNotSteerable" }
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": tid,
                                "turnId": expected,
                                "itemId": "msg-after-bad-steer",
                                "delta": "continued-after-rejected-steer"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": tid,
                                "turn": { "id": expected, "status": "completed" }
                            }
                        }),
                    );
                } else {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": { "turnId": expected }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": tid,
                                "turnId": expected,
                                "itemId": "msg-steered",
                                "delta": "steered-ok"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": tid,
                                "turn": { "id": expected, "status": "completed" }
                            }
                        }),
                    );
                }
            }
            "thread/fork" => {
                if env::var("AURIGA_MOCK_FORK_FAILURE").as_deref() == Ok("1") {
                    write_frame(
                        &stdout,
                        &json!({"id":req_id,"error":{"code":-32000,"message":"fixture failure"}}),
                    );
                    continue;
                }
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "thread": {
                                "id": "codex-raw-fork-1",
                                "cwd": msg["params"]["cwd"]
                            }
                        }
                    }),
                );
            }
            "thread/revert" => {
                let mut browser_reject = false;
                if mode == "browser_transcript" {
                    let gate = PathBuf::from(env::var_os("AURIGA_BROWSER_GATE").expect("gate"));
                    append_log(Some(&gate.join("calls")), "revert");
                    browser_reject = gate.join("reject").exists();
                }
                if browser_reject
                    || mode == "revert_unsupported"
                    || env::var("AURIGA_MOCK_REVERT_UNSUPPORTED").as_deref() == Ok("1")
                {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32601, "message": "method not found: thread/revert" }
                        }),
                    );
                } else {
                    let tid = msg["params"]["threadId"]
                        .as_str()
                        .unwrap_or("codex-raw-root-1")
                        .to_owned();
                    write_frame(
                        &stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "thread": { "id": tid }
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "thread/reverted",
                            "params": {
                                "threadId": tid,
                                "thread": { "id": tid }
                            }
                        }),
                    );
                }
            }
            "review/start" => {
                turn_seq += 1;
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1")
                    .to_owned();
                let turn_id = format!("review-turn-{turn_seq}");
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "reviewThreadId": tid,
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );
                write_frame(
                    &stdout,
                    &json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": tid,
                            "turnId": turn_id,
                            "itemId": "rev-msg-1",
                            "delta": "inline-review-ok"
                        }
                    }),
                );
                write_frame(
                    &stdout,
                    &json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": tid,
                            "turn": { "id": turn_id, "status": "completed" }
                        }
                    }),
                );
            }
            "" => {
                if mode == "routed" {
                    routes.reply(&stdout, &req_id);
                    continue;
                }
                let resp_id = req_id.clone();
                if let Some(id_str) = resp_id.as_str()
                    && let Some((tid, t_id, kind)) = pending_multi_requests.remove(id_str)
                {
                    if kind == "appr" {
                        let decision = msg["result"]["decision"].as_str().unwrap_or("");
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": tid,
                                    "turnId": t_id,
                                    "itemId": format!("appr-ack-{tid}"),
                                    "delta": format!("appr={decision};")
                                }
                            }),
                        );
                    } else if kind == "ui" {
                        let ans = msg["result"]["answers"]["ws_choice"]["answers"]
                            .as_array()
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": tid,
                                    "turnId": t_id,
                                    "itemId": format!("ui-ack-{tid}"),
                                    "delta": format!("ui={ans};")
                                }
                            }),
                        );
                        write_frame(
                            &stdout,
                            &json!({
                                "method": "turn/completed",
                                "params": {
                                    "threadId": tid,
                                    "turn": { "id": t_id, "status": "completed" }
                                }
                            }),
                        );
                    }
                    continue;
                }
                if let Some(id_str) = resp_id.as_str()
                    && let Some((tid, t_id)) = pending_swap_requests.remove(id_str)
                {
                    let gen_tag =
                        env::var("AURIGA_MOCK_CODEX_GEN").unwrap_or_else(|_| "gen1".to_owned());
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": tid,
                                "turnId": t_id,
                                "itemId": format!("swap-done-{tid}"),
                                "delta": format!("in-flight-finished-pid={};gen={gen_tag}", std::process::id())
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": tid,
                                "turn": { "id": t_id, "status": "completed" }
                            }
                        }),
                    );
                    continue;
                }

                if (mode == "approval_matrix" && resp_id == json!(7702))
                    || (mode == "available_decisions_passthrough" && resp_id == json!(9951))
                {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "approval_suspend" && resp_id == json!(8801) {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "msg-after-appr",
                                "delta": "resumed-after-approval"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "adjacent_approval" && resp_id == json!(9901) {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "elicit_happy" && resp_id == json!(9101) {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "msg-after-codex-elicit",
                                "delta": "codex-elicit-answered"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "id": 9102,
                            "method": "item/commandExecution/requestApproval",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "cmd-after-elicit",
                                "startedAtMs": 10
                            }
                        }),
                    );
                } else if mode == "elicit_happy" && resp_id == json!(9102) {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "elicit_subagent_and_unbound_and_resolved"
                    && resp_id == json!("child-ui-live")
                {
                    let child_id = "codex-elicit-child-1";
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": child_id,
                                "turn": { "id": "child-turn-1", "status": "completed" }
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "root-after-sub-ui",
                                "delta": "codex-subagent-elicit-complete"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "subagent_diagnostics" && resp_id == "child-approval" {
                    write_frame(
                        &stdout,
                        &json!({
                            "id": "child-question", "method": "item/tool/requestUserInput",
                            "params": {
                                "threadId": "child-a", "turnId": "child-turn", "itemId": "ask",
                                "questions": [{ "id": "q", "question": "Continue?",
                                    "options": [{ "id": "no", "label": "No" }] }]
                            }
                        }),
                    );
                } else if mode == "subagent_diagnostics" && resp_id == "child-question" {
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": { "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if resp_id == json!("codex-unk-1") {
                    let code = msg["error"]["code"].as_i64().unwrap_or(0);
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "msg-after-codex-unk",
                                "delta": format!("codex-unknown-reverse:{code}")
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                } else if mode == "collab_subagent" && resp_id == json!("child-appr-1") {
                    let child_id = "codex-child-thread-1";
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": child_id,
                                "turn": { "id": "child-turn-1", "status": "completed" }
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turnId": format!("turn-{turn_seq}"),
                                "itemId": "root-after-child",
                                "delta": "root-continues"
                            }
                        }),
                    );
                    write_frame(
                        &stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "codex-raw-root-1",
                                "turn": { "id": format!("turn-{turn_seq}"), "status": "completed" }
                            }
                        }),
                    );
                }
            }
            _ => {
                write_frame(
                    &stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32601, "message": format!("unknown method: {method}") }
                    }),
                );
            }
        }
    }
}

fn browser_delta(stdout: &StdoutWriter, tid: &str, turn: &str, text: &str) {
    write_frame(
        stdout,
        &json!({
            "method":"item/agentMessage/delta",
            "params":{"threadId":tid,"turnId":turn,"itemId":format!("msg-{tid}"),"delta":text}
        }),
    );
}

fn browser_turn(stdout: &StdoutWriter, tid: &str, turn: &str, prompt: &str) {
    use sha2::{Digest, Sha256};
    let gate = PathBuf::from(env::var_os("AURIGA_BROWSER_GATE").expect("isolated gate"));
    append_log(
        Some(&gate.join("calls")),
        &format!("turn {:x}", Sha256::digest(prompt.as_bytes())),
    );
    if prompt == "browser-transcript-stream" {
        let child = "codex-child-thread-1";
        write_frame(
            stdout,
            &json!({
                "method":"item/started","params":{"threadId":tid,"turnId":turn,
                "item":{"type":"collabAgentToolCall","id":"collab-1","tool":"spawnAgent",
                "status":"inProgress","senderThreadId":tid,"receiverThreadIds":[child],
                "prompt":"child","agentsStates":{child:{"status":"running","message":"working"}}}}
            }),
        );
        let scopes = [
            (tid, turn, "main", b'A'),
            (child, "child-turn-1", "child", b'B'),
        ];
        for (thread, turn_id, scope, ch) in scopes {
            let mut bytes = vec![ch; 2_097_151];
            bytes[65535..65538].copy_from_slice("海".as_bytes());
            let marker = format!("middle-{scope}");
            bytes[1_048_576..1_048_576 + marker.len()].copy_from_slice(marker.as_bytes());
            for chunk in bytes.chunks(131_072) {
                browser_delta(
                    stdout,
                    thread,
                    turn_id,
                    std::str::from_utf8(chunk).expect("fixture"),
                );
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        for n in 0..=4 {
            std::fs::write(gate.join(format!("ready-{n}")), []).expect("notify");
            let started = Instant::now();
            while !gate.join(format!("go-{n}")).exists() {
                if started.elapsed() > Duration::from_secs(120) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if n == 0 {
                for (thread, turn_id, _, ch) in scopes {
                    browser_delta(stdout, thread, turn_id, &char::from(ch).to_string());
                }
            } else if n < 4 {
                for (thread, turn_id, scope, _) in scopes {
                    if n == 2 && gate.join("replace").exists() {
                        write_frame(
                            stdout,
                            &json!({
                                "method":"item/completed","params":{"threadId":thread,"turnId":turn_id,
                                "item":{"type":"agentMessage","id":format!("msg-{thread}"),"text":format!("replacement-{scope}")}}
                            }),
                        );
                    } else {
                        browser_delta(stdout, thread, turn_id, &format!("-{scope}-part-{n}"));
                    }
                    if n == 1 && gate.join("replace").exists() {
                        for text in [format!("short-{scope}"), "-tail".to_owned()] {
                            write_frame(
                                stdout,
                                &json!({"method":"item/agentMessage/delta",
                            "params":{"threadId":thread,"turnId":turn_id,"itemId":format!("short-{thread}"),"delta":text}}),
                            );
                        }
                    }
                }
            }
        }
    } else if gate.join("staged").exists() && prompt.len() > 100_000 {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !gate.join("during").exists() {
            if Instant::now() > deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        browser_delta(stdout, tid, turn, "marker-during");
        let started = Instant::now();
        while !gate.join("after").exists() {
            if started.elapsed() > Duration::from_secs(60) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        browser_delta(stdout, tid, turn, "marker-after");
    } else {
        browser_delta(stdout, tid, turn, "accepted");
    }
    write_frame(
        stdout,
        &json!({"method":"turn/completed","params":{"threadId":tid,"turn":{"id":turn,"status":"completed"}}}),
    );
}
