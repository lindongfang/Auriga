//! `auriga-harness-protocol` 原生 `codex app-server` 单连接多会话分流器（Mux）与
//! `thread/unsubscribe` 跨进程模拟桩集成验收测试（`CMUX-001`..`CMUX-005`）。
//!
//! 当环境变量 `AURIGA_TEST_CODEX_MUX_MOCK_MODE` 存在时，本可执行文件（`harness = false`）
//! 直接作为纯净无帧头 JSONL `codex app-server` 模拟子进程桩运行，零 `libtest` 标准输出污染。

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_harness_protocol::transport::router::RpcCorrelationId;
use auriga_harness_protocol::{
    CodexAppServerLaunchConfig, CodexApprovalDecision, CodexApprovalKind, CodexApprovalRequest,
    CodexMultiplexClient, CodexMultiplexConfig, CodexServerNotification, CodexThreadRouteConfig,
    CodexTurnStatus, CodexUserInputRequest, DriverElicitationAnswer, DriverElicitationDecision,
    DriverError, DriverErrorHint, MAX_CODEX_LINE_BYTES, ThreadListParams, ThreadResumeParams,
    ThreadStartParams, ThreadUnsubscribeParams, ThreadUnsubscribeStatus, TurnStartParams,
    connect_codex_app_server, connect_codex_multiplex_client,
};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::{Value, json, value::RawValue};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const MOCK_MODE_ENV: &str = "AURIGA_TEST_CODEX_MUX_MOCK_MODE";
const MOCK_STDIN_LOG_ENV: &str = "AURIGA_TEST_CODEX_MUX_STDIN_LOG";
const MOCK_PID_FILE_ENV: &str = "AURIGA_TEST_CODEX_MUX_PID_FILE";
const MOCK_ENV_DUMP_ENV: &str = "AURIGA_TEST_CODEX_MUX_ENV_DUMP";

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

#[path = "codex_app_server_mux/budget.rs"]
mod budget;
#[path = "codex_app_server_mux/frames.rs"]
mod frames;
#[path = "codex_app_server_mux/routed.rs"]
mod routed;

fn main() {
    if let Ok(mode) = env::var(MOCK_MODE_ENV) {
        run_mock_codex_server(&mode);
        return;
    }

    let tests: &[(&str, fn())] = &[
        ("NDC-001_codex_complete_turn_frames", budget::run),
        ("NDC-010_legacy_unknown_is_lossy", legacy_unknown_is_lossy),
        ("NDC-010_single_unknown_frames", frames::single),
        ("NDC-011_routed_unknown_frames", frames::routed),
        ("NDC-012_invalid_and_limit_frames", frames::boundaries),
        (
            "CMUX-001_backward_compatible_single_session_and_exports",
            test_cmux_001_backward_compat_single_session,
        ),
        (
            "CMUX-002_thread_unsubscribe_cross_process_wire_statuses_and_redaction",
            test_cmux_002_thread_unsubscribe_cross_process,
        ),
        (
            "CMUX-003_zero_window_sync_hook_conflicts_and_cancel_rollback",
            test_cmux_003_zero_window_conflicts_and_cancel_rollback,
        ),
        (
            "CMUX-004_multi_session_collab_approvals_elicitation_and_rogue_cancel",
            test_cmux_004_multi_session_routing_and_isolated_counts,
        ),
        (
            "CMUX-005_single_route_unregister_drop_slow_consumer_and_fatal_reap",
            test_cmux_005_unregister_slow_consumer_and_fatal_reap,
        ),
        (
            "P3HD1_thread_start_resume_config_and_raw_approval_passthrough",
            test_p3hd1_thread_start_resume_config_and_raw_approval_passthrough,
        ),
        ("CDRT-002_routed_start_resume_and_rollback", routed::run),
    ];

    let filter = env::args().nth(1);
    let mut executed = 0_usize;
    for (name, func) in tests {
        if let Some(f) = &filter
            && !f.starts_with('-')
            && !name.contains(f.as_str())
        {
            continue;
        }
        eprintln!("running {name} ...");
        func();
        executed += 1;
        eprintln!("ok {name}");
    }
    assert!(executed > 0, "no matching codex_app_server_mux test cases");
    eprintln!("codex_app_server_mux: {executed} tests passed");
}

fn legacy_unknown_is_lossy() {
    use auriga_harness_protocol::{CodexAppServerCodec, IncomingCodexMessage, WireEnvelopeCodec};
    let old_view = |line: &[u8]| {
        let IncomingCodexMessage::Notification { method, params } =
            CodexAppServerCodec::parse_line(line).unwrap()
        else {
            panic!("expected notification");
        };
        let CodexServerNotification::Unknown { method, thread_id } =
            CodexServerNotification::parse(&method, params.as_deref()).unwrap()
        else {
            panic!("expected unknown notification");
        };
        (method, thread_id)
    };
    let first = br#" {"method":"custom/future"} "#;
    let second = br#"{"params":null, "method":"custom/future","x":900719925474099312345}"#;
    assert!(first.as_slice() != second.as_slice() && old_view(first) == old_view(second));
    eprintln!("NDC-010 distinct_frames=2 distinct_legacy_results=1");
}

// ================================= 纯净 stdio 确定性模拟桩 =================================

fn run_mock_codex_server(mode: &str) {
    if mode == "grandchild_hold" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }

    if let Ok(dump_path) = env::var(MOCK_ENV_DUMP_ENV) {
        let keys: Vec<String> = env::vars().map(|(k, _)| k).collect();
        let _ = fs::write(dump_path, keys.join("\n"));
    }

    let spawns_grandchild = mode == "fatal_oversize" || mode == "fatal_malformed";
    let grand_pid = if env::var_os(MOCK_PID_FILE_ENV).is_some() && spawns_grandchild {
        spawn_grandchild_holder()
    } else {
        None
    };

    if let Ok(pid_path) = env::var(MOCK_PID_FILE_ENV) {
        let content = match grand_pid {
            Some(g) => format!("{}\n{g}", std::process::id()),
            None => std::process::id().to_string(),
        };
        let _ = fs::write(pid_path, content);
    }

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let log_path = env::var_os(MOCK_STDIN_LOG_ENV).map(PathBuf::from);

    match mode {
        "ndc-budget" => budget::serve(&mut reader, &mut stdout, log_path.as_deref()),
        m if m.starts_with("ndc-frame-") => {
            frames::serve(m, &mut reader, &mut stdout, log_path.as_deref());
        }
        "routed" => routed::serve(&mut reader, &mut stdout, log_path.as_deref()),
        "legacy_single" => mock_legacy_single(&mut reader, &mut stdout, log_path.as_deref()),
        "unsubscribe_and_errors" => {
            mock_unsubscribe_and_errors(&mut reader, &mut stdout, log_path.as_deref());
        }
        "zero_window_and_races" => {
            mock_zero_window_and_races(&mut reader, &mut stdout, log_path.as_deref());
        }
        "multiplex_matrix" => {
            mock_multiplex_matrix(&mut reader, &mut stdout, log_path.as_deref());
        }
        "unregister_and_slow" => {
            mock_unregister_and_slow(&mut reader, &mut stdout, log_path.as_deref());
        }
        "fatal_eof" | "fatal_oversize" | "fatal_malformed" => {
            mock_fatal_transport(mode, &mut reader, &mut stdout, log_path.as_deref());
        }
        "p3_hd1_config_and_approval" => {
            mock_p3_hd1_config_and_approval(&mut reader, &mut stdout, log_path.as_deref());
        }
        _ => panic!("unknown mock mode"),
    }
}

fn spawn_grandchild_holder() -> Option<u32> {
    let exe = env::current_exe().ok()?;
    let child = Command::new(exe)
        .env(MOCK_MODE_ENV, "grandchild_hold")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    Some(child.id())
}

fn write_json_line(stdout: &mut impl Write, val: &Value) {
    let s = serde_json::to_string(val).expect("serialize mock json");
    let _ = writeln!(stdout, "{s}");
    let _ = stdout.flush();
}

fn read_next_json(reader: &mut impl BufRead, log_path: Option<&Path>) -> Option<Value> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line).ok()?;
        if n == 0 {
            return None;
        }
        // 先保存实收字节，保留空行、非法输入和末帧是否有分隔符。
        if let Some(path) = log_path {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut log| log.write_all(&line))
                .expect("capture mock input");
        }
        if line == b"\n" || line == b"\r\n" {
            continue;
        }
        return serde_json::from_slice(&line).ok();
    }
}

fn complete_mock_handshake(reader: &mut impl BufRead, stdout: &mut impl Write, log: Option<&Path>) {
    let Some(init_req) = read_next_json(reader, log) else {
        return;
    };
    assert!(init_req["method"] == "initialize", "握手请求方法异常");
    let init_id = &init_req["id"];
    let raw_init = format!(
        r#"{{"id":{init_id},"result":{{"userAgent":"codex-mux-mock/0.172.0","bigCap":900719925474099312345}}}}"#
    );
    let _ = writeln!(stdout, "{raw_init}");
    let _ = stdout.flush();
    let Some(init_notif) = read_next_json(reader, log) else {
        return;
    };
    assert!(init_notif["method"] == "initialized", "握手通知方法异常");
    assert!(init_notif.get("id").is_none());
}

fn mock_legacy_single(reader: &mut impl BufRead, stdout: &mut impl Write, log: Option<&Path>) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let method = msg["method"].as_str().unwrap_or("");
        match method {
            "thread/start" => {
                write_json_line(
                    stdout,
                    &json!({
                        "id": msg["id"],
                        "result": { "thread": { "id": "thr_legacy_1" } }
                    }),
                );
            }
            "turn/start" => {
                write_json_line(
                    stdout,
                    &json!({
                        "id": msg["id"],
                        "result": { "turn": { "id": "turn_legacy_1", "status": "inProgress" } }
                    }),
                );
                write_json_line(
                    stdout,
                    &json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": "thr_legacy_1",
                            "turnId": "turn_legacy_1",
                            "itemId": "msg_1",
                            "delta": "legacy-ok"
                        }
                    }),
                );
                write_json_line(
                    stdout,
                    &json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thr_legacy_1",
                            "turn": { "id": "turn_legacy_1", "status": "completed" }
                        }
                    }),
                );
            }
            "thread/unsubscribe" => {
                write_json_line(
                    stdout,
                    &json!({
                        "id": msg["id"],
                        "result": { "status": "unsubscribed" }
                    }),
                );
            }
            _ => {}
        }
    }
}

fn mock_unsubscribe_and_errors(
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        if msg["method"].as_str() != Some("thread/unsubscribe") {
            continue;
        }
        let tid = msg["params"]["threadId"].as_str().unwrap_or("");
        let id = msg["id"].clone();
        match tid {
            "thr_ok_unsub" => {
                let raw = format!(
                    r#"{{"id":{id},"result":{{"status":"unsubscribed","bigSeq":900719925474099312345}}}}"#
                );
                let _ = writeln!(stdout, "{raw}");
                let _ = stdout.flush();
            }
            "thr_not_sub" => write_json_line(
                stdout,
                &json!({ "id": id, "result": { "status": "notSubscribed" } }),
            ),
            "thr_not_loaded" => write_json_line(
                stdout,
                &json!({ "id": id, "result": { "status": "notLoaded" } }),
            ),
            "thr_unknown_status" => write_json_line(
                stdout,
                &json!({ "id": id, "result": { "status": "experimentalUnloading" } }),
            ),
            "thr_unsupported" => write_json_line(
                stdout,
                &json!({
                    "id": id,
                    "error": { "code": -32601, "message": "Method not found: thread/unsubscribe" }
                }),
            ),
            "thr_err_401" => write_json_line(
                stdout,
                &json!({
                    "id": id,
                    "error": {
                        "code": 401,
                        "message": "401 unauthorized sk-secret-unsub-9981 /Users/alice/.codex/auth.json\u{0007} SECRET_UNSUB_PROMPT"
                    }
                }),
            ),
            "thr_err_429" => write_json_line(
                stdout,
                &json!({
                    "id": id,
                    "error": {
                        "code": 429,
                        "message": "429 rate limit sk-secret-unsub-9981 /Users/alice/.codex/auth.json\nSECRET_UNSUB_PROMPT"
                    }
                }),
            ),
            "thr_err_generic" => write_json_line(
                stdout,
                &json!({
                    "id": id,
                    "error": {
                        "code": -32000,
                        "message": "internal error sk-secret-unsub-9981 /Users/alice/.codex/session_state.json SECRET_UNSUB_PROMPT"
                    }
                }),
            ),
            "thr_hang_timeout" => {
                std::thread::sleep(Duration::from_millis(450));
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_lines)]
fn mock_zero_window_and_races(
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, stdout, log);
    let mut deferred_pair: Vec<(Value, String)> = Vec::new();
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            // 客户端对紧邻反向审批的响应回执。
            continue;
        };
        let id = msg["id"].clone();
        let cwd = msg["params"]["cwd"].as_str().unwrap_or("");
        match (method, cwd) {
            ("thread/start", "zero_win_start") => {
                // 单次 write_all 同批次连发响应 + 紧邻通知 + 紧邻反向审批！
                let batch = format!(
                    "{}\n{}\n{}\n",
                    json!({ "id": id, "result": { "thread": { "id": "thr_zw_1" } } }),
                    json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": "thr_zw_1",
                            "turnId": "u_zw",
                            "itemId": "m_zw",
                            "delta": "adjacent-start-delta"
                        }
                    }),
                    json!({
                        "id": "srv-zw-1",
                        "method": "item/commandExecution/requestApproval",
                        "params": {
                            "threadId": "thr_zw_1",
                            "turnId": "u_zw",
                            "itemId": "cmd_zw",
                            "reason": "ls"
                        }
                    }),
                );
                let _ = stdout.write_all(batch.as_bytes());
                let _ = stdout.flush();
            }
            ("thread/resume", "zero_win_resume_blank_id") => {
                // 响应 thread.id 为空白串，验证回退 params.threadId 并在同批次接住紧邻通知！
                let batch = format!(
                    "{}\n{}\n",
                    json!({ "id": id, "result": { "thread": { "id": "   " } } }),
                    json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": "thr_zw_resume_fb",
                            "turnId": "u_fb",
                            "itemId": "m_fb",
                            "delta": "adjacent-fallback-delta"
                        }
                    }),
                );
                let _ = stdout.write_all(batch.as_bytes());
                let _ = stdout.flush();
            }
            ("thread/start", "concurrent_1" | "concurrent_2") => {
                let tid = if cwd == "concurrent_1" {
                    "thr_conc_1"
                } else {
                    "thr_conc_2"
                };
                deferred_pair.push((id, tid.to_owned()));
                if deferred_pair.len() == 2 {
                    // 故意逆序写回响应以验证请求级 OnResponseSync 按各自 id 精确绑定！
                    for (resp_id, resp_tid) in deferred_pair.drain(..).rev() {
                        write_json_line(
                            stdout,
                            &json!({ "id": resp_id, "result": { "thread": { "id": resp_tid } } }),
                        );
                    }
                }
            }
            ("thread/start", "duplicate_active_id") => {
                // 故意返回已被活跃槽位占用的 thr_zw_1。
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "thread": { "id": "thr_zw_1" } } }),
                );
            }
            ("thread/start", "slow_cancel_me") => {
                std::thread::sleep(Duration::from_millis(120));
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "thread": { "id": "thr_cancelled_ghost" } } }),
                );
            }
            ("turn/start", _) => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("");
                write_json_line(
                    stdout,
                    &json!({
                        "id": id,
                        "result": { "turn": { "id": "u_alive", "status": "inProgress" } }
                    }),
                );
                write_json_line(
                    stdout,
                    &json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": tid,
                            "turnId": "u_alive",
                            "itemId": "m_alive",
                            "delta": "still-healthy"
                        }
                    }),
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_lines)]
fn mock_multiplex_matrix(reader: &mut impl BufRead, stdout: &mut impl Write, log: Option<&Path>) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            continue;
        };
        let id = msg["id"].clone();
        match method {
            "thread/start" => {
                let cwd = msg["params"]["cwd"].as_str().unwrap_or("default");
                let tid = format!("thr_{cwd}");
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "thread": { "id": tid } } }),
                );
            }
            "turn/start" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("");
                if tid == "thr_matrix_trigger" {
                    write_json_line(
                        stdout,
                        &json!({
                            "id": id,
                            "result": { "turn": { "id": "turn_trig", "status": "inProgress" } }
                        }),
                    );
                    emit_multiplex_matrix_wave(stdout);
                } else if tid == "thr_resolve_peer_a" {
                    write_json_line(
                        stdout,
                        &json!({
                            "id": id,
                            "result": { "turn": { "id": "turn_res", "status": "inProgress" } }
                        }),
                    );
                    // 先发跨树伪造 resolved（外层 thr_b 企图取消会话 A 的 5001），再发合法同树 resolved！
                    write_json_line(
                        stdout,
                        &json!({
                            "method": "serverRequest/resolved",
                            "params": { "threadId": "thr_b", "requestId": 5001 }
                        }),
                    );
                    write_json_line(
                        stdout,
                        &json!({
                            "method": "item/agentMessage/delta",
                            "params": {
                                "threadId": "thr_b",
                                "turnId": "u_b",
                                "itemId": "m_b_after_forged",
                                "delta": "forged-sent"
                            }
                        }),
                    );
                } else if tid == "thr_legit_resolve_a" {
                    write_json_line(
                        stdout,
                        &json!({
                            "id": id,
                            "result": { "turn": { "id": "turn_res2", "status": "inProgress" } }
                        }),
                    );
                    write_json_line(
                        stdout,
                        &json!({
                            "method": "serverRequest/resolved",
                            "params": { "threadId": "thr_a", "requestId": 5001 }
                        }),
                    );
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_lines)]
fn emit_multiplex_matrix_wave(stdout: &mut impl Write) {
    // 1. 为 thr_a、thr_b、thr_c 分别注册合法子智能体（含二级子智能体），并注入跨树伪造尝试。
    for (root, child) in [
        ("thr_a", "sub_a1"),
        ("thr_b", "sub_b1"),
        ("thr_c", "sub_c1"),
    ] {
        write_json_line(
            stdout,
            &json!({
                "method": "item/started",
                "params": {
                    "threadId": root,
                    "turnId": "u1",
                    "item": {
                        "type": "collabAgentToolCall",
                        "id": format!("collab_{root}"),
                        "tool": "spawnAgent",
                        "status": "inProgress",
                        "senderThreadId": root,
                        "receiverThreadIds": [child]
                    }
                }
            }),
        );
    }
    // sub_a1 派生二级 sub_a1_1；同时 thr_b 企图跨树抢占 sub_a1（必须被拦截）
    write_json_line(
        stdout,
        &json!({
            "method": "item/started",
            "params": {
                "threadId": "sub_a1",
                "turnId": "u1",
                "item": {
                    "type": "collabAgentToolCall",
                    "id": "collab_sub_a1",
                    "tool": "spawnAgent",
                    "status": "inProgress",
                    "senderThreadId": "sub_a1",
                    "receiverThreadIds": ["sub_a1_1"]
                }
            }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "method": "item/started",
            "params": {
                "threadId": "thr_b",
                "turnId": "u1",
                "item": {
                    "type": "collabAgentToolCall",
                    "id": "collab_hijack",
                    "tool": "spawnAgent",
                    "status": "inProgress",
                    "senderThreadId": "thr_b",
                    "receiverThreadIds": ["sub_a1", "thr_a"]
                }
            }
        }),
    );

    // 2. 交错发送三棵会话树（根 + 子）的流式 delta。
    for (tid, tag) in [
        ("thr_a", "A-root"),
        ("sub_b1", "B-child"),
        ("sub_a1_1", "A-grandchild"),
        ("thr_c", "C-root"),
        ("sub_c1", "C-child"),
        ("thr_b", "B-root"),
    ] {
        write_json_line(
            stdout,
            &json!({
                "method": "item/agentMessage/delta",
                "params": {
                    "threadId": tid,
                    "turnId": "u1",
                    "itemId": "msg_1",
                    "delta": tag
                }
            }),
        );
    }

    // 3. 发送越权/畸形/无回调/重复 id 反向请求与未知方法（均应在读线程立即回写，不挂起任何计数）：
    // (a) 未绑定 threadId 审批 + 提问
    write_json_line(
        stdout,
        &json!({
            "id": "rogue-app-1",
            "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "thr_rogue", "turnId": "u1", "itemId": "i1" }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "id": "rogue-ui-1",
            "method": "item/tool/requestUserInput",
            "params": {
                "threadId": "thr_rogue",
                "turnId": "u1",
                "itemId": "i1",
                "questions": [{ "id": "q1", "question": "Rogue?" }]
            }
        }),
    );
    // (b) 畸形参数审批 + 提问
    write_json_line(
        stdout,
        &json!({
            "id": "malformed-app-1",
            "method": "item/fileChange/requestApproval",
            "params": { "missingThread": true }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "id": "malformed-ui-1",
            "method": "item/tool/requestUserInput",
            "params": { "threadId": "thr_a", "questions": [] }
        }),
    );
    // (c) 路由至未配置 user_input_handler 的会话 C
    write_json_line(
        stdout,
        &json!({
            "id": "nohandler-ui-c",
            "method": "item/tool/requestUserInput",
            "params": {
                "threadId": "thr_c",
                "turnId": "u1",
                "itemId": "i1",
                "questions": [{ "id": "q1", "question": "No handler?" }]
            }
        }),
    );
    // (d) 未知服务端反向方法 -> -32601
    write_json_line(
        stdout,
        &json!({
            "id": "unknown-srv-1",
            "method": "experimental/serverPing",
            "params": { "threadId": "thr_a" }
        }),
    );

    // 4. 向会话 B、C 发送四态审批（覆盖整数与字符串 id，验证立即完成），向会话 A（根 + 子）发送挂起审批 5001 与挂起提问 5002，并再发一条重复 id 5001 测试去重！
    write_json_line(
        stdout,
        &json!({
            "id": "b-app-accept-session",
            "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "sub_b1", "turnId": "u1", "itemId": "ib1", "reason": "npm test" }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "id": 6001,
            "method": "item/fileChange/requestApproval",
            "params": { "threadId": "thr_c", "turnId": "u1", "itemId": "ic1", "reason": "patch" }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "id": 5001,
            "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "sub_a1", "turnId": "u1", "itemId": "ia1" }
        }),
    );
    // 重复 id 5001 到达会话 B：不得覆盖在途 5001，立即回写 cancel！
    write_json_line(
        stdout,
        &json!({
            "id": 5001,
            "method": "item/commandExecution/requestApproval",
            "params": { "threadId": "thr_b", "turnId": "u1", "itemId": "ib_dup" }
        }),
    );
    write_json_line(
        stdout,
        &json!({
            "id": 5002,
            "method": "item/tool/requestUserInput",
            "params": {
                "threadId": "thr_a",
                "turnId": "u1",
                "itemId": "ia2",
                "questions": [{
                    "id": "q_env",
                    "header": "Env",
                    "question": "Select target?",
                    "options": [
                        { "id": "staging", "label": "Staging" },
                        { "id": "prod", "label": "Prod" }
                    ]
                }]
            }
        }),
    );
}

#[allow(clippy::too_many_lines)]
fn mock_unregister_and_slow(
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            // 若收到会话 B 的审批放行（id == 8002），发送 thr_b 的 TurnCompleted！
            if msg["id"] == json!(8002) && msg["result"]["decision"] == json!("accept") {
                write_json_line(
                    stdout,
                    &json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thr_b",
                            "turn": { "id": "turn_b", "status": "completed" }
                        }
                    }),
                );
            }
            continue;
        };
        let id = msg["id"].clone();
        match method {
            "thread/start" => {
                let cwd = msg["params"]["cwd"].as_str().unwrap_or("x");
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "thread": { "id": format!("thr_{cwd}") } } }),
                );
            }
            "turn/start" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("");
                write_json_line(
                    stdout,
                    &json!({
                        "id": id,
                        "result": { "turn": { "id": format!("turn_{tid}"), "status": "inProgress" } }
                    }),
                );
                match tid {
                    "thr_setup_pending" => {
                        // 为 thr_a 绑定 sub_a，并在 thr_a(8001, 8004)、thr_b(8002)、thr_c(8003) 各自挂起请求！
                        write_json_line(
                            stdout,
                            &json!({
                                "method": "item/started",
                                "params": {
                                    "threadId": "thr_a",
                                    "turnId": "u1",
                                    "item": {
                                        "type": "collabAgentToolCall",
                                        "id": "ca",
                                        "tool": "spawnAgent",
                                        "status": "inProgress",
                                        "senderThreadId": "thr_a",
                                        "receiverThreadIds": ["sub_a"]
                                    }
                                }
                            }),
                        );
                        write_json_line(
                            stdout,
                            &json!({
                                "id": 8001,
                                "method": "item/commandExecution/requestApproval",
                                "params": { "threadId": "sub_a", "turnId": "u1", "itemId": "ia1" }
                            }),
                        );
                        write_json_line(
                            stdout,
                            &json!({
                                "id": 8004,
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": "thr_a",
                                    "turnId": "u1",
                                    "itemId": "ia2",
                                    "questions": [{ "id": "q1", "question": "Hold A?" }]
                                }
                            }),
                        );
                        write_json_line(
                            stdout,
                            &json!({
                                "id": 8002,
                                "method": "item/fileChange/requestApproval",
                                "params": { "threadId": "thr_b", "turnId": "turn_b", "itemId": "ib1" }
                            }),
                        );
                        write_json_line(
                            stdout,
                            &json!({
                                "id": 8003,
                                "method": "item/commandExecution/requestApproval",
                                "params": { "threadId": "thr_c", "turnId": "u1", "itemId": "ic1" }
                            }),
                        );
                    }
                    "thr_after_unreg_tail" => {
                        // 向已注销的 thr_a / sub_a 发送尾帧通知与新反向请求！
                        write_json_line(
                            stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": { "threadId": "sub_a", "turnId": "u1", "itemId": "m", "delta": "tail" }
                            }),
                        );
                        write_json_line(
                            stdout,
                            &json!({
                                "id": 8099,
                                "method": "item/commandExecution/requestApproval",
                                "params": { "threadId": "sub_a", "turnId": "u1", "itemId": "ia_late" }
                            }),
                        );
                    }
                    "thr_flood_slow_d" => {
                        for idx in 0..24 {
                            write_json_line(
                                stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": "thr_d",
                                        "turnId": "u_d",
                                        "itemId": "m_d",
                                        "delta": format!("chunk_{idx}")
                                    }
                                }),
                            );
                        }
                        write_json_line(
                            stdout,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": "thr_e",
                                    "turnId": "u_e",
                                    "itemId": "m_e",
                                    "delta": "healthy-e-after-d-overflow"
                                }
                            }),
                        );
                    }
                    _ => {}
                }
            }
            "thread/unsubscribe" => {
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "status": "unsubscribed" } }),
                );
            }
            "thread/list" => {
                write_json_line(
                    stdout,
                    &json!({ "id": id, "result": { "data": [{ "id": "thr_listed_1" }] } }),
                );
            }
            _ => {}
        }
    }
}

fn mock_fatal_transport(
    mode: &str,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            continue;
        };
        let id = msg["id"].clone();
        if method == "thread/start" {
            let cwd = msg["params"]["cwd"].as_str().unwrap_or("f");
            let tid = format!("thr_{cwd}");
            write_json_line(
                stdout,
                &json!({ "id": id, "result": { "thread": { "id": tid } } }),
            );
            // 每个线程建连后立即挂起一条未决审批。
            let srv_id = format!("hang_{cwd}");
            write_json_line(
                stdout,
                &json!({
                    "id": srv_id,
                    "method": "item/commandExecution/requestApproval",
                    "params": { "threadId": tid, "turnId": "u1", "itemId": "i1" }
                }),
            );
        } else if method == "turn/start" {
            write_json_line(
                stdout,
                &json!({
                    "id": id,
                    "result": { "turn": { "id": "u_boom", "status": "inProgress" } }
                }),
            );
            match mode {
                "fatal_eof" => {
                    return;
                }
                "fatal_oversize" => {
                    let chunk = vec![b'a'; 64 * 1024];
                    let total = MAX_CODEX_LINE_BYTES + 256 * 1024;
                    let mut written = 0_usize;
                    while written < total {
                        if stdout.write_all(&chunk).is_err() {
                            break;
                        }
                        written += chunk.len();
                    }
                    let _ = stdout.flush();
                    std::thread::sleep(Duration::from_secs(15));
                    return;
                }
                "fatal_malformed" => {
                    let _ = writeln!(stdout, "{{\"jsonrpc\":\"1.0\",\"id\":1,\"result\":{{}}}}");
                    let _ = stdout.flush();
                    // 故意挂起不退出，检验读线程在解析失败后立即中止并触发强杀回收！
                    std::thread::sleep(Duration::from_secs(15));
                    return;
                }
                _ => {}
            }
        }
    }
}

fn mock_p3_hd1_config_and_approval(
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
    log: Option<&Path>,
) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let Some(method) = msg["method"].as_str() else {
            continue;
        };
        let id = msg["id"].clone();
        match method {
            "thread/start" => {
                let model = msg["params"]
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or("gpt-5.4");
                let sandbox = msg["params"]
                    .get("sandbox")
                    .and_then(Value::as_str)
                    .unwrap_or("default");
                let raw = format!(
                    r#"{{"id":{id},"result":{{"thread":{{"id":"thr_p3hd1_{sandbox}"}},"model":"{model}","modelProvider":"openai","approvalPolicy":"on-request","sandbox":{{"type":"workspaceWrite","networkAccess":false}},"reasoningEffort":"medium"}}}}"#
                );
                let _ = writeln!(stdout, "{raw}");
                let _ = stdout.flush();
            }
            "thread/resume" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("thr_resumed");
                let raw = format!(
                    r#"{{"id":{id},"result":{{"thread":{{"id":"{tid}"}},"model":"o3-pro","modelProvider":"openai","cwd":"/repo/resumed","approvalPolicy":{{"granular":{{"sandbox_approval":true,"rules":true}}}},"sandbox":{{"type":"readOnly","networkAccess":false}},"reasoningEffort":"high","resumeBigSeq":900719925474099312345}}}}"#
                );
                let _ = writeln!(stdout, "{raw}");
                let _ = stdout.flush();
            }
            "turn/start" => {
                let tid = msg["params"]["threadId"].as_str().unwrap_or("");
                write_json_line(
                    stdout,
                    &json!({
                        "id": id,
                        "result": { "turn": { "id": format!("turn_{tid}"), "status": "inProgress" } }
                    }),
                );
                if tid == "thr_p3hd1_workspace-write" {
                    emit_p3_hd1_approval_wave(stdout, tid);
                } else if tid == "thr_p3hd1_single" {
                    let raw_fc = format!(
                        r#"{{"id":9101,"method":"item/fileChange/requestApproval","params":{{"threadId":"{tid}","turnId":"turn_{tid}","itemId":"item_single_fc","reason":"chmod +x /tmp/secret.sh","availableDecisions":["accept",{{"futureSingleRule":{{"seq":900719925474099312345}}}},"cancel"]}}}}"#
                    );
                    let _ = writeln!(stdout, "{raw_fc}");
                    let _ = stdout.flush();
                }
            }
            _ => {}
        }
    }
}

fn emit_p3_hd1_approval_wave(stdout: &mut impl Write, tid: &str) {
    // (a) 命令审批：混合基础词 + 规则对象 + 网络策略域名 + 超 2^53 大整数未知规则
    let raw_cmd = format!(
        r#"{{"id":9001,"method":"item/commandExecution/requestApproval","params":{{"threadId":"{tid}","turnId":"turn_{tid}","itemId":"item_cmd_mix","reason":"curl https://secret.internal.corp/admin --token=tok123","availableDecisions":["accept","acceptForSession",{{"acceptWithExecpolicyAmendment":{{"execpolicy_amendment":["curl","https://secret.internal.corp/admin"]}}}},{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"secret.internal.corp","action":"allow"}}}}}},{{"futureRuleV2":{{"ruleSeq":900719925474099312345,"scope":"repo"}}}},"decline","cancel"]}}}}"#
    );
    let _ = writeln!(stdout, "{raw_cmd}");
    // (b) 文件修改审批：含未知对象与大整数
    let raw_fc = format!(
        r#"{{"id":9002,"method":"item/fileChange/requestApproval","params":{{"threadId":"{tid}","turnId":"turn_{tid}","itemId":"item_fc_mix","reason":"patch internal.corp.pem","availableDecisions":["accept",{{"acceptWithPathRule":{{"root":"/etc/internal.corp","seq":900719925474099312345}}}},"decline"]}}}}"#
    );
    let _ = writeln!(stdout, "{raw_fc}");
    // (c) 老版本省略 availableDecisions
    write_json_line(
        stdout,
        &json!({
            "id": 9003,
            "method": "item/commandExecution/requestApproval",
            "params": {
                "threadId": tid,
                "turnId": format!("turn_{tid}"),
                "itemId": "item_legacy_omitted"
            }
        }),
    );
    // (d) availableDecisions 为空数组 []
    write_json_line(
        stdout,
        &json!({
            "id": 9004,
            "method": "item/fileChange/requestApproval",
            "params": {
                "threadId": tid,
                "turnId": format!("turn_{tid}"),
                "itemId": "item_legacy_empty",
                "availableDecisions": []
            }
        }),
    );
    let _ = stdout.flush();
}

// ================================= 测试辅助工具 =================================

fn build_rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("build tokio test runtime")
}

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = env::temp_dir().join(format!(
            "auriga-{prefix}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self { path: dir }
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn mock_spec(
    mode: &str,
    stdin_log: Option<&Path>,
    pid_file: Option<&Path>,
    env_dump: Option<&Path>,
) -> ManagedProcessSpec {
    let exe = env::current_exe().expect("resolve current test exe");
    let mut spec = ManagedProcessSpec::new(exe);
    spec.inherit_parent_env = false;
    // 预设诱饵 IPC 与合成敏感变量，验证平台层自动剥离 AURIGA_* 内部通道线索。
    spec.base_env.insert(
        "AURIGA_LOCAL_IPC_TOKEN".to_owned(),
        "DECOY_IPC_TOKEN_MUST_BE_STRIPPED".to_owned(),
    );
    spec.base_env.insert(
        "AURIGA_OWNER_CHANNEL".to_owned(),
        "DECOY_OWNER_PIPE".to_owned(),
    );
    spec.env_overrides
        .insert(MOCK_MODE_ENV.to_owned(), mode.to_owned());
    if let Some(p) = stdin_log {
        spec.env_overrides.insert(
            MOCK_STDIN_LOG_ENV.to_owned(),
            p.to_string_lossy().into_owned(),
        );
    }
    if let Some(p) = pid_file {
        spec.env_overrides.insert(
            MOCK_PID_FILE_ENV.to_owned(),
            p.to_string_lossy().into_owned(),
        );
    }
    if let Some(p) = env_dump {
        spec.env_overrides.insert(
            MOCK_ENV_DUMP_ENV.to_owned(),
            p.to_string_lossy().into_owned(),
        );
    }
    spec
}

fn is_os_pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout);
            return s.contains(&pid.to_string());
        }
        false
    }
    #[cfg(unix)]
    {
        let out = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "stat="])
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            return !s.is_empty() && !s.starts_with('Z');
        }
        false
    }
}

fn wait_until_pid_exited(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_os_pid_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "PID {pid} 在规定超时内仍未从操作系统进程表消失"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn read_logged_stdin_values(path: &Path) -> Vec<Value> {
    let raw = fs::read_to_string(path).unwrap_or_default();
    raw.lines()
        .map(|l| {
            let frame = serde_json::from_str::<Value>(l).expect("valid logged json");
            assert!(
                frame.get("jsonrpc").is_none(),
                "出站报文出现意外的 jsonrpc 字段"
            );
            frame
        })
        .collect()
}

fn wait_for_logged_response_id(path: &Path, expected_id: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        for item in read_logged_stdin_values(path) {
            if item.get("method").is_none() && item.get("id") == Some(expected_id) {
                return item;
            }
        }
        assert!(Instant::now() < deadline, "等待模拟桩收到指定响应超时");
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn raw(s: &str) -> Box<RawValue> {
    RawValue::from_string(s.to_owned()).expect("valid raw json")
}

async fn futures_poll_once<F: std::future::Future + Unpin>(fut: &mut F) -> Option<F::Output> {
    std::future::poll_fn(|cx| match std::pin::Pin::new(&mut *fut).poll(cx) {
        std::task::Poll::Ready(val) => std::task::Poll::Ready(Some(val)),
        std::task::Poll::Pending => std::task::Poll::Ready(None),
    })
    .await
}

// ================================= CMUX-001 ~ CMUX-005 =================================

fn test_cmux_001_backward_compat_single_session() {
    let rt = build_rt();
    let dir = TempTestDir::new("cmux001");
    let stdin_log = dir.path.join("stdin.jsonl");
    let env_dump = dir.path.join("env.txt");
    let registry = ManagedProcessRegistry::new();

    rt.block_on(async {
        let cfg = CodexAppServerLaunchConfig::new(mock_spec(
            "legacy_single",
            Some(&stdin_log),
            None,
            Some(&env_dump),
        ));
        let (conn, mut notif_rx) = connect_codex_app_server(Arc::clone(&registry), cfg)
            .await
            .expect("legacy connect_codex_app_server");

        let child_pid = conn.pid().expect("active pid");
        assert!(registry.is_pid_managed(child_pid));
        assert!(
            conn.initialize_result().user_agent.as_deref() == Some("codex-mux-mock/0.172.0"),
            "握手响应的程序标识异常"
        );

        let dumped_env = fs::read_to_string(&env_dump).unwrap_or_default();
        assert!(
            !dumped_env.contains("AURIGA_LOCAL_IPC_TOKEN"),
            "子进程收到本机通信令牌"
        );
        assert!(
            !dumped_env.contains("AURIGA_OWNER_CHANNEL"),
            "子进程收到内部通道"
        );

        let started = conn
            .thread_start(&ThreadStartParams::default())
            .await
            .expect("legacy thread_start");
        assert!(started.thread.id == "thr_legacy_1", "旧入口线程编号异常");

        let turn = conn
            .turn_start(&TurnStartParams {
                thread_id: "thr_legacy_1".to_owned(),
                input: vec![raw(r#"{"type":"text","text":"ping"}"#)],
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("legacy turn_start");
        assert!(turn.turn.id == "turn_legacy_1", "旧入口回合编号异常");

        let mut deltas = Vec::new();
        while let Some(notif) = timeout(Duration::from_secs(3), notif_rx.recv())
            .await
            .expect("notif timeout")
        {
            match notif {
                CodexServerNotification::AgentMessageDelta { delta, .. } => deltas.push(delta),
                CodexServerNotification::TurnCompleted { turn, .. } => {
                    assert_eq!(turn.status, CodexTurnStatus::Completed);
                    break;
                }
                _ => {}
            }
        }
        assert!(deltas == ["legacy-ok"], "旧入口增量异常");

        let unsub = conn
            .thread_unsubscribe(&ThreadUnsubscribeParams {
                thread_id: "thr_legacy_1".to_owned(),
                extra: BTreeMap::new(),
            })
            .await
            .expect("legacy thread_unsubscribe");
        assert_eq!(unsub.status, ThreadUnsubscribeStatus::Unsubscribed);

        conn.shutdown().await.expect("legacy shutdown");
        assert!(conn.pid().is_none());
        assert!(!registry.is_pid_managed(child_pid));
        wait_until_pid_exited(child_pid);
    });
}

fn test_cmux_002_thread_unsubscribe_cross_process() {
    let rt = build_rt();
    let dir = TempTestDir::new("cmux002");
    let stdin_log = dir.path.join("stdin.jsonl");
    let registry = ManagedProcessRegistry::new();

    rt.block_on(async {
        let mut cfg = CodexMultiplexConfig::new(mock_spec(
            "unsubscribe_and_errors",
            Some(&stdin_log),
            None,
            None,
        ));
        cfg.request_timeout = Duration::from_millis(200);
        let mux: CodexMultiplexClient = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
            .await
            .expect("connect mux");
        let pid = mux.pid().expect("mux pid");

        for (tid, expected_status) in [
            ("thr_ok_unsub", ThreadUnsubscribeStatus::Unsubscribed),
            ("thr_not_sub", ThreadUnsubscribeStatus::NotSubscribed),
            ("thr_not_loaded", ThreadUnsubscribeStatus::NotLoaded),
            ("thr_unknown_status", ThreadUnsubscribeStatus::Unknown),
        ] {
            let res = mux
                .thread_unsubscribe(&ThreadUnsubscribeParams {
                    thread_id: tid.to_owned(),
                    extra: BTreeMap::new(),
                })
                .await
                .expect("unsubscribe status");
            assert_eq!(res.status, expected_status);
            if tid == "thr_ok_unsub" {
                assert!(
                    res.extra.get("bigSeq").map(|v| v.get()) == Some("900719925474099312345"),
                    "取消订阅响应的扩展大整数异常"
                );
            }
        }

        // -32601 -> CapabilityUnsupported
        let unsupported = mux
            .thread_unsubscribe(&ThreadUnsubscribeParams {
                thread_id: "thr_unsupported".to_owned(),
                extra: BTreeMap::new(),
            })
            .await
            .expect_err("must map -32601");
        assert_eq!(
            unsupported,
            DriverError::CapabilityUnsupported {
                capability: "thread/unsubscribe".to_owned(),
            }
        );

        // 401 / 429 / -32000 脱敏与风控分类
        for (tid, expected_hint) in [
            ("thr_err_401", DriverErrorHint::AuthInvalid),
            ("thr_err_429", DriverErrorHint::RateLimited),
            ("thr_err_generic", DriverErrorHint::None),
        ] {
            let err = mux
                .thread_unsubscribe(&ThreadUnsubscribeParams {
                    thread_id: tid.to_owned(),
                    extra: BTreeMap::new(),
                })
                .await
                .expect_err("must fail with sanitized error");
            assert_eq!(err.risk_hint(), expected_hint);
            let rendered = format!("{err} {err:?}");
            for marker in [
                "sk-secret-unsub-9981",
                "/Users/alice",
                "SECRET_UNSUB_PROMPT",
            ] {
                assert!(!rendered.contains(marker), "取消订阅错误含敏感内容");
            }
            assert!(!rendered.contains('\u{0007}'));
        }

        // 超时分支
        let timeout_err = mux
            .thread_unsubscribe(&ThreadUnsubscribeParams {
                thread_id: "thr_hang_timeout".to_owned(),
                extra: BTreeMap::new(),
            })
            .await
            .expect_err("must time out");
        assert_eq!(
            timeout_err,
            DriverError::Timeout {
                operation: "thread/unsubscribe",
            }
        );

        let logged = read_logged_stdin_values(&stdin_log);
        assert!(logged.iter().any(|v| {
            v["method"] == "thread/unsubscribe" && v["params"]["threadId"] == "thr_ok_unsub"
        }));

        mux.shutdown().await.expect("shutdown mux");
        assert!(!registry.is_pid_managed(pid));
        wait_until_pid_exited(pid);
    });
}

#[allow(clippy::too_many_lines)]
fn test_cmux_003_zero_window_conflicts_and_cancel_rollback() {
    // 使用单线程 Tokio Runtime 配合受控挂起窗口，100% 确定性证明：即使调用方异步 Future
    // 尚未恢复 poll，后台独立 stdout 读线程已通过 OnResponseSync 完成零窗口原子注册并接住同批紧邻帧。
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current_thread runtime for deterministic zero-window proof");
    let dir = TempTestDir::new("cmux003");
    let stdin_log = dir.path.join("stdin.jsonl");
    let registry = ManagedProcessRegistry::new();

    rt.block_on(async {
        let cfg = CodexMultiplexConfig::new(mock_spec(
            "zero_window_and_races",
            Some(&stdin_log),
            None,
            None,
        ));
        let mux: CodexMultiplexClient = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
            .await
            .expect("connect mux");
        let pid = mux.pid().expect("mux pid");
        let mut active_watch = mux.subscribe_active_route_count();
        assert_eq!(*active_watch.borrow_and_update(), 0);

        // 1. thread/start 单次同批写入响应 + 紧邻通知 + 紧邻反向审批，且观察器锁外重入查询 active_route_count
        let (adj_approval_tx, adj_approval_rx) = oneshot::channel::<String>();
        let adj_approval_tx = Arc::new(Mutex::new(Some(adj_approval_tx)));
        let mux_in_est = mux.clone();
        let mux_in_notif = mux.clone();
        let route_cfg_zw = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                let tx = adj_approval_tx.lock().expect("lock").take();
                Box::pin(async move {
                    if let Some(tx) = tx {
                        let _ = tx.send(req.meta.thread_id.clone());
                    }
                    CodexApprovalDecision::Accept
                })
            })),
            thread_established_observer: Some(Arc::new(move |tid| {
                assert!(tid == "thr_zw_1", "同步注册线程编号异常");
                assert_eq!(mux_in_est.active_route_count(), 1);
            })),
            notification_observer: Some(Arc::new(move |_n| {
                assert!(mux_in_notif.active_route_count() >= 1);
            })),
            ..CodexThreadRouteConfig::default()
        };
        let start_zw_params = ThreadStartParams {
            cwd: Some("zero_win_start".to_owned()),
            ..ThreadStartParams::default()
        };
        let mut start_zw_fut =
            Box::pin(mux.thread_start(&start_zw_params, route_cfg_zw));
        // 首次 poll 将请求推入 stdin_queue，随后冻结当前唯一异步线程 60ms，
        // 迫使后台独立 stdout 读线程在 start_zw_fut 恢复执行前完整消费响应 + 紧邻通知 + 紧邻审批三行！
        let first_poll = futures_poll_once(&mut start_zw_fut).await;
        if first_poll.is_none() {
            std::thread::sleep(Duration::from_millis(60));
        }
        let (started_zw, handle_zw, mut rx_zw) = match first_poll {
            Some(done) => done.expect("zero window thread_start immediate"),
            None => start_zw_fut.await.expect("zero window thread_start"),
        };
        assert!(started_zw.thread.id == "thr_zw_1", "创建线程编号异常");
        assert!(handle_zw.root_thread_id() == "thr_zw_1", "创建句柄根线程异常");

        let first_notif = timeout(Duration::from_secs(3), rx_zw.recv())
            .await
            .expect("adjacent delta timeout")
            .expect("adjacent delta present");
        assert!(matches!(
            first_notif,
            CodexServerNotification::AgentMessageDelta { ref delta, .. } if delta == "adjacent-start-delta"
        ));
        let approved_tid = timeout(Duration::from_secs(3), adj_approval_rx)
            .await
            .expect("adjacent approval timeout")
            .expect("adjacent approval tid");
        assert!(approved_tid == "thr_zw_1", "相邻审批线程异常");
        let reply_zw = wait_for_logged_response_id(&stdin_log, &json!("srv-zw-1"));
        assert!(reply_zw["result"]["decision"] == "accept", "相邻审批结果异常");

        // 2. thread/resume 响应空白 thread.id 时回退 params.threadId 并零窗口接住紧邻通知
        let (_res_fb, handle_fb, mut rx_fb) = mux
            .thread_resume(
                &ThreadResumeParams {
                    thread_id: "  thr_zw_resume_fb  ".to_owned(),
                    cwd: Some("zero_win_resume_blank_id".to_owned()),
                    extra: BTreeMap::new(),
                },
                CodexThreadRouteConfig::default(),
            )
            .await
            .expect("fallback resume");
        assert!(handle_fb.root_thread_id() == "thr_zw_resume_fb", "恢复句柄根线程异常");
        let fb_notif = timeout(Duration::from_secs(3), rx_fb.recv())
            .await
            .expect("fb notif timeout")
            .expect("fb notif");
        assert!(matches!(
            fb_notif,
            CodexServerNotification::AgentMessageDelta { ref delta, .. } if delta == "adjacent-fallback-delta"
        ));

        // 3. 并发乱序 thread/start 各自精确绑定
        let mux_c1 = mux.clone();
        let mux_c2 = mux.clone();
        let params_c1 = ThreadStartParams {
            cwd: Some("concurrent_1".to_owned()),
            ..ThreadStartParams::default()
        };
        let params_c2 = ThreadStartParams {
            cwd: Some("concurrent_2".to_owned()),
            ..ThreadStartParams::default()
        };
        let (r1, r2) = tokio::join!(
            mux_c1.thread_start(&params_c1, CodexThreadRouteConfig::default()),
            mux_c2.thread_start(&params_c2, CodexThreadRouteConfig::default()),
        );
        let (_, h_c1, _) = r1.expect("conc 1");
        let (_, h_c2, _) = r2.expect("conc 2");
        assert!(h_c1.root_thread_id() == "thr_conc_1", "第一并发句柄根线程异常");
        assert!(h_c2.root_thread_id() == "thr_conc_2", "第二并发句柄根线程异常");
        assert_eq!(mux.active_route_count(), 4);

        // 4. 空白 thread_resume、已占用 thread_resume 与对端返回重复活跃 threadId 均安全拒绝且不伤原会话
        assert!(matches!(
            mux.thread_resume(
                &ThreadResumeParams {
                    thread_id: "   ".to_owned(),
                    cwd: None,
                    extra: BTreeMap::new(),
                },
                CodexThreadRouteConfig::default()
            )
            .await,
            Err(DriverError::InvalidPayload { .. })
        ));
        assert!(matches!(
            mux.thread_resume(
                &ThreadResumeParams {
                    thread_id: "thr_zw_1".to_owned(),
                    cwd: None,
                    extra: BTreeMap::new(),
                },
                CodexThreadRouteConfig::default()
            )
            .await,
            Err(DriverError::InvalidPayload { .. })
        ));
        assert!(matches!(
            mux.thread_start(
                &ThreadStartParams {
                    cwd: Some("duplicate_active_id".to_owned()),
                    ..ThreadStartParams::default()
                },
                CodexThreadRouteConfig::default()
            )
            .await,
            Err(DriverError::InvalidPayload { .. })
        ));

        // 5. Future 中途主动取消（timeout drop），迟到响应返回后零僵尸残留
        let cancel_attempt = timeout(
            Duration::from_millis(25),
            mux.thread_start(
                &ThreadStartParams {
                    cwd: Some("slow_cancel_me".to_owned()),
                    ..ThreadStartParams::default()
                },
                CodexThreadRouteConfig::default(),
            ),
        )
        .await;
        assert!(cancel_attempt.is_err(), "outer timeout must cancel Future");
        tokio::time::sleep(Duration::from_millis(160)).await;
        assert_eq!(mux.active_route_count(), 4);

        // 验证原 handle_zw 依然 100% 健康收发！
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_zw_1".to_owned(),
                input: vec![raw(r#"{"type":"text","text":"check"}"#)],
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("turn on surviving handle_zw");
        let healthy = timeout(Duration::from_secs(3), rx_zw.recv())
            .await
            .expect("surviving notif timeout")
            .expect("surviving notif");
        assert!(matches!(
            healthy,
            CodexServerNotification::AgentMessageDelta { ref delta, .. } if delta == "still-healthy"
        ));

        drop(handle_zw);
        drop(handle_fb);
        drop(h_c1);
        drop(h_c2);
        let _ = timeout(Duration::from_secs(2), active_watch.wait_for(|&c| c == 0))
            .await
            .expect("active_route_count must drop to 0");

        mux.shutdown().await.expect("shutdown mux");
        wait_until_pid_exited(pid);
    });
}

#[allow(clippy::too_many_lines)]
fn test_cmux_004_multi_session_routing_and_isolated_counts() {
    let rt = build_rt();
    let dir = TempTestDir::new("cmux004");
    let stdin_log = dir.path.join("stdin.jsonl");
    let registry = ManagedProcessRegistry::new();

    rt.block_on(async {
        let cfg = CodexMultiplexConfig::new(mock_spec(
            "multiplex_matrix",
            Some(&stdin_log),
            None,
            None,
        ));
        let mux: CodexMultiplexClient = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
            .await
            .expect("connect mux");
        let single_pid = mux.pid().expect("shared pid");

        // 会话 A：挂起审批 5001 与挂起提问 5002，直至我们显式发信号放行
        let (a_app_arrived_tx, a_app_arrived_rx) = oneshot::channel::<(
            CancellationTokenProbe,
            oneshot::Receiver<bool>,
        )>();
        let a_app_arrived_tx = Arc::new(Mutex::new(Some(a_app_arrived_tx)));

        let (a_ui_release_tx, a_ui_release_rx) = oneshot::channel::<DriverElicitationDecision>();
        let a_ui_release_rx = Arc::new(tokio::sync::Mutex::new(Some(a_ui_release_rx)));
        let (a_ui_committed_tx, a_ui_committed_rx) = oneshot::channel::<oneshot::Receiver<bool>>();
        let a_ui_committed_tx = Arc::new(Mutex::new(Some(a_ui_committed_tx)));

        let cfg_a = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                let tx = a_app_arrived_tx.lock().expect("lock").take();
                Box::pin(async move {
                    assert!(req.meta.correlation_id == RpcCorrelationId::U64(5001), "审批请求编号异常");
                    assert!(req.meta.thread_id == "sub_a1", "会话 A 审批线程异常");
                    assert!(req.meta.kind == CodexApprovalKind::CommandExecution, "会话 A 审批类别异常");
                    if let Some(tx) = tx {
                        let _ = tx.send((
                            CancellationTokenProbe(req.cancellation.clone()),
                            req.response_committed,
                        ));
                    }
                    std::future::pending::<CodexApprovalDecision>().await
                })
            })),
            user_input_handler: Some(Arc::new(move |req: CodexUserInputRequest| {
                let rel = Arc::clone(&a_ui_release_rx);
                let comm_tx = a_ui_committed_tx.lock().expect("lock").take();
                Box::pin(async move {
                    assert!(req.thread_id == "thr_a", "会话 A 提问线程异常");
                    assert_eq!(req.questions.len(), 1);
                    if let Some(tx) = comm_tx {
                        let _ = tx.send(req.response_committed);
                    }
                    let rx = rel.lock().await.take().expect("ui release rx");
                    rx.await.unwrap_or(DriverElicitationDecision::Cancelled)
                })
            })),
            ..CodexThreadRouteConfig::default()
        };

        // 会话 B：立即回传 AcceptForSession
        let (b_committed_tx, b_committed_rx) = oneshot::channel::<oneshot::Receiver<bool>>();
        let b_committed_tx = Arc::new(Mutex::new(Some(b_committed_tx)));
        let cfg_b = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                let tx = b_committed_tx.lock().expect("lock").take();
                Box::pin(async move {
                    assert!(req.meta.thread_id == "sub_b1", "会话 B 审批线程异常");
                    if let Some(tx) = tx {
                        let _ = tx.send(req.response_committed);
                    }
                    CodexApprovalDecision::AcceptForSession
                })
            })),
            ..CodexThreadRouteConfig::default()
        };

        // 会话 C：仅设 approval_handler（回传 Decline），故意不设 user_input_handler 以测无回调立即空答案取消
        let (c_committed_tx, c_committed_rx) = oneshot::channel::<oneshot::Receiver<bool>>();
        let c_committed_tx = Arc::new(Mutex::new(Some(c_committed_tx)));
        let cfg_c = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                let tx = c_committed_tx.lock().expect("lock").take();
                Box::pin(async move {
                    assert!(req.meta.thread_id == "thr_c", "会话 C 审批线程异常");
                    assert!(req.meta.kind == CodexApprovalKind::FileChange, "会话 C 审批类别异常");
                    if let Some(tx) = tx {
                        let _ = tx.send(req.response_committed);
                    }
                    CodexApprovalDecision::Decline
                })
            })),
            user_input_handler: None,
            ..CodexThreadRouteConfig::default()
        };

        let (_, handle_a, mut rx_a) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("a".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_a,
            )
            .await
            .expect("start a");
        let (_, handle_b, mut rx_b) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("b".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_b,
            )
            .await
            .expect("start b");
        let (_, handle_c, mut rx_c) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("c".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_c,
            )
            .await
            .expect("start c");

        assert_eq!(mux.pid(), Some(single_pid));
        assert_eq!(mux.active_route_count(), 3);

        let mut watch_a = handle_a.subscribe_pending_approvals();
        let mut watch_b = handle_b.subscribe_pending_interactive();
        let mut watch_c = handle_c.subscribe_pending_approvals();
        assert_eq!(*watch_a.borrow_and_update(), 0);
        assert_eq!(*watch_b.borrow_and_update(), 0);
        assert_eq!(*watch_c.borrow_and_update(), 0);

        // 触发全矩阵波次
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_matrix_trigger".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("trigger wave");

        // 等待会话 B、C 的审批提交回执为 true
        let b_comm_rx = timeout(Duration::from_secs(3), b_committed_rx)
            .await
            .expect("b cb")
            .expect("b rx");
        assert!(b_comm_rx.await.expect("b committed"));
        let c_comm_rx = timeout(Duration::from_secs(3), c_committed_rx)
            .await
            .expect("c cb")
            .expect("c rx");
        assert!(c_comm_rx.await.expect("c committed"));

        assert!(
            wait_for_logged_response_id(&stdin_log, &json!("b-app-accept-session"))["result"]
                ["decision"] == "acceptForSession",
            "会话审批结果异常"
        );
        assert!(
            wait_for_logged_response_id(&stdin_log, &json!(6001))["result"]["decision"] == "decline",
            "拒绝审批结果异常"
        );

        // 核验越权、畸形、无回调、重复 id 与未知方法即时回包
        for cancel_app_id in [json!("rogue-app-1"), json!("malformed-app-1"), json!(5001)] {
            let r = wait_for_logged_response_id(&stdin_log, &cancel_app_id);
            assert!(r["result"]["decision"] == "cancel", "审批未取消");
        }
        for cancel_ui_id in [
            json!("rogue-ui-1"),
            json!("malformed-ui-1"),
            json!("nohandler-ui-c"),
        ] {
            let r = wait_for_logged_response_id(&stdin_log, &cancel_ui_id);
            assert!(r["result"]["answers"] == json!({}), "取消提问回复非空");
        }
        let unknown_srv = wait_for_logged_response_id(&stdin_log, &json!("unknown-srv-1"));
        assert!(unknown_srv["error"]["code"] == -32601, "未知请求错误码异常");

        // 会话 A 必须精确挂起 2 条（5001 + 5002），而会话 B、C 严格保持 0！
        let _ = timeout(Duration::from_secs(3), watch_a.wait_for(|&c| c == 2))
            .await
            .expect("session A pending must reach 2");
        assert_eq!(*watch_b.borrow_and_update(), 0);
        assert_eq!(*watch_c.borrow_and_update(), 0);

        let (a_app_cancel_probe, a_app_comm_rx) = timeout(Duration::from_secs(3), a_app_arrived_rx)
            .await
            .expect("a app arrived")
            .expect("probe");
        let a_ui_comm_rx = timeout(Duration::from_secs(3), a_ui_committed_rx)
            .await
            .expect("a ui arrived")
            .expect("ui comm");

        // 触发跨树伪造 serverRequest/resolved（外层 thr_b 企图取消 5001）-> 必须被拦截！
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_resolve_peer_a".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("trigger forged resolve");

        // 收集各会话流式 delta，确认零串台、零漏接（且确认 forged-sent 已流经管道但未误取消 5001）！
        let deltas_a = collect_n_deltas(&mut rx_a, 2).await;
        let deltas_b = collect_n_deltas(&mut rx_b, 3).await;
        let deltas_c = collect_n_deltas(&mut rx_c, 2).await;
        assert!(deltas_a == ["A-root", "A-grandchild"], "会话 A 增量归属异常");
        assert!(deltas_b == ["B-child", "B-root", "forged-sent"], "会话 B 增量归属异常");
        assert!(deltas_c == ["C-root", "C-child"], "会话 C 增量归属异常");
        assert!(handle_a.owns_subagent("sub_a1"));
        assert!(handle_a.owns_subagent("sub_a1_1"));
        assert!(!handle_b.owns_subagent("sub_a1"));

        // 确认伪造 resolved 后会话 A 的 5001 依然活跃，计数仍为 2！
        assert!(!a_app_cancel_probe.0.is_cancelled());
        assert_eq!(handle_a.pending_interactive_count(), 2);

        // 触发同树合法 serverRequest/resolved（外层 thr_a 取消 5001）-> 计数立即变为 1，committed 返回 false！
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_legit_resolve_a".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("trigger legit resolve");
        let _ = timeout(Duration::from_secs(3), watch_a.wait_for(|&c| c == 1))
            .await
            .expect("session A count must drop 2 -> 1");
        timeout(Duration::from_secs(3), a_app_cancel_probe.0.cancelled())
            .await
            .expect("approval 5001 cancellation token must be cancelled");
        assert!(!a_app_comm_rx.await.expect("app comm rx"));

        // 正常提交 5002 结构化提问答案 -> 计数归 0，committed 返回 true！
        a_ui_release_tx
            .send(DriverElicitationDecision::Submit {
                answers: vec![DriverElicitationAnswer {
                    question_id: "q_env".to_owned(),
                    selected_option_ids: vec!["staging".to_owned()],
                }],
                custom_note: None,
            })
            .expect("send ui answer");
        let _ = timeout(Duration::from_secs(3), watch_a.wait_for(|&c| c == 0))
            .await
            .expect("session A count must drop 1 -> 0");
        assert!(a_ui_comm_rx.await.expect("ui comm true"));
        let ui_reply = wait_for_logged_response_id(&stdin_log, &json!(5002));
        assert!(
            ui_reply["result"]["answers"]["q_env"]["answers"] == json!(["Staging"]),
            "提问回复内容异常"
        );

        // 核验 id=5001 仅因前面重复 id 拒收写过 1 次响应，合法 serverRequest/resolved 未二次写响应！
        let count_5001_replies = read_logged_stdin_values(&stdin_log)
            .iter()
            .filter(|v| v.get("method").is_none() && v.get("id") == Some(&json!(5001)))
            .count();
        assert_eq!(count_5001_replies, 1);

        mux.shutdown().await.expect("shutdown mux");
        wait_until_pid_exited(single_pid);
    });
}

struct CancellationTokenProbe(CancellationToken);

async fn collect_n_deltas(
    rx: &mut mpsc::Receiver<CodexServerNotification>,
    expected: usize,
) -> Vec<String> {
    let mut out = Vec::with_capacity(expected);
    while out.len() < expected {
        let notif = timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("delta recv timeout")
            .expect("channel open");
        if let CodexServerNotification::AgentMessageDelta { delta, .. } = notif {
            out.push(delta);
        }
    }
    out
}

#[allow(clippy::too_many_lines)]
fn test_cmux_005_unregister_slow_consumer_and_fatal_reap() {
    let rt = build_rt();
    let dir = TempTestDir::new("cmux005");
    let stdin_log = dir.path.join("stdin_unreg.jsonl");
    let registry = ManagedProcessRegistry::new();

    // 第一部分：单会话 unregister() / Drop 补写取消保活 + 慢消费有界通道满队舱壁隔离
    rt.block_on(async {
        let cfg = CodexMultiplexConfig::new(mock_spec(
            "unregister_and_slow",
            Some(&stdin_log),
            None,
            None,
        ));
        let mux: CodexMultiplexClient = connect_codex_multiplex_client(Arc::clone(&registry), cfg)
            .await
            .expect("connect mux");
        let shared_pid = mux.pid().expect("shared pid");

        let committed_map: Arc<Mutex<HashMap<u64, oneshot::Receiver<bool>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (b_release_tx, b_release_rx) = oneshot::channel::<CodexApprovalDecision>();
        let b_release_rx = Arc::new(tokio::sync::Mutex::new(Some(b_release_rx)));

        let cm_a = Arc::clone(&committed_map);
        let cfg_a = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                if let RpcCorrelationId::U64(n) = req.meta.correlation_id {
                    cm_a.lock().expect("lock").insert(n, req.response_committed);
                }
                Box::pin(async { std::future::pending::<CodexApprovalDecision>().await })
            })),
            user_input_handler: Some(Arc::new({
                let cm_ui = Arc::clone(&committed_map);
                move |req: CodexUserInputRequest| {
                    if let RpcCorrelationId::U64(n) = req.correlation_id {
                        cm_ui
                            .lock()
                            .expect("lock")
                            .insert(n, req.response_committed);
                    }
                    Box::pin(async { std::future::pending::<DriverElicitationDecision>().await })
                }
            })),
            ..CodexThreadRouteConfig::default()
        };

        let cfg_b = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |_req: CodexApprovalRequest| {
                let rel = Arc::clone(&b_release_rx);
                Box::pin(async move {
                    let rx = rel.lock().await.take().expect("b release");
                    rx.await.unwrap_or(CodexApprovalDecision::Cancel)
                })
            })),
            ..CodexThreadRouteConfig::default()
        };

        let cm_c = Arc::clone(&committed_map);
        let cfg_c = CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
                if let RpcCorrelationId::U64(n) = req.meta.correlation_id {
                    cm_c.lock().expect("lock").insert(n, req.response_committed);
                }
                Box::pin(async { std::future::pending::<CodexApprovalDecision>().await })
            })),
            ..CodexThreadRouteConfig::default()
        };

        let (_, handle_a, mut rx_a) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("a".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_a,
            )
            .await
            .expect("start a");
        let (_, handle_b, mut rx_b) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("b".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_b,
            )
            .await
            .expect("start b");
        let (_, handle_c, _rx_c) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("c".to_owned()),
                    ..ThreadStartParams::default()
                },
                cfg_c,
            )
            .await
            .expect("start c");

        let mut watch_a = handle_a.subscribe_pending_approvals();
        let mut watch_b = handle_b.subscribe_pending_approvals();
        let mut watch_c = handle_c.subscribe_pending_approvals();

        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_setup_pending".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("setup pending");

        let _ = timeout(Duration::from_secs(3), watch_a.wait_for(|&c| c == 2))
            .await
            .expect("A reaches 2");
        let _ = timeout(Duration::from_secs(3), watch_b.wait_for(|&c| c == 1))
            .await
            .expect("B reaches 1");
        let _ = timeout(Duration::from_secs(3), watch_c.wait_for(|&c| c == 1))
            .await
            .expect("C reaches 1");

        // 显式注销会话 A + 直接 Drop 会话 C！
        handle_a.unregister();
        drop(handle_c);

        assert_eq!(*watch_a.borrow_and_update(), 0);
        assert_eq!(*watch_c.borrow_and_update(), 0);
        assert_eq!(*watch_b.borrow_and_update(), 1);
        assert!(rx_a.recv().await.is_none() || rx_a.recv().await.is_none());

        // 核验模拟桩立即收到 8001(cancel)、8004(空答案)、8003(cancel) 补写回包，且 response_committed 为 false！
        assert!(
            wait_for_logged_response_id(&stdin_log, &json!(8001))["result"]["decision"] == "cancel",
            "注销后的审批未取消"
        );
        assert!(
            wait_for_logged_response_id(&stdin_log, &json!(8004))["result"]["answers"] == json!({}),
            "注销后的提问回复非空"
        );
        assert!(
            wait_for_logged_response_id(&stdin_log, &json!(8003))["result"]["decision"] == "cancel",
            "释放后的审批未取消"
        );
        for req_num in [8001_u64, 8004, 8003] {
            let comm = committed_map
                .lock()
                .expect("lock")
                .remove(&req_num)
                .expect("committed rx");
            assert!(!comm.await.expect("committed false on unregister/drop"));
        }

        // 向已注销的 sub_a 发送尾帧与新反向请求 8099，并对 thr_a 调用 thread_unsubscribe
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_after_unreg_tail".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("tail trigger");
        assert!(
            wait_for_logged_response_id(&stdin_log, &json!(8099))["result"]["decision"] == "cancel",
            "迟到审批未取消"
        );
        let unsub_a = mux
            .thread_unsubscribe(&ThreadUnsubscribeParams {
                thread_id: "thr_a".to_owned(),
                extra: BTreeMap::new(),
            })
            .await
            .expect("thread_unsubscribe thr_a");
        assert_eq!(unsub_a.status, ThreadUnsubscribeStatus::Unsubscribed);

        // 底层共享 PID 保持存活，放行会话 B 的审批并完整收完回合！
        assert_eq!(mux.pid(), Some(shared_pid));
        assert!(is_os_pid_alive(shared_pid));
        b_release_tx
            .send(CodexApprovalDecision::Accept)
            .expect("release B");
        let b_done = timeout(Duration::from_secs(3), rx_b.recv())
            .await
            .expect("b turn completed timeout")
            .expect("b notif");
        assert!(matches!(
            b_done,
            CodexServerNotification::TurnCompleted { turn, .. } if turn.status == CodexTurnStatus::Completed
        ));

        // 慢消费会话 D（容量传入 4 钳位至 16）与正常会话 E 同连接舱壁隔离测试
        let (_, handle_d, _rx_d_paused) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("d".to_owned()),
                    ..ThreadStartParams::default()
                },
                CodexThreadRouteConfig {
                    event_channel_capacity: 4,
                    ..CodexThreadRouteConfig::default()
                },
            )
            .await
            .expect("start slow d");
        let (_, handle_e, mut rx_e) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("e".to_owned()),
                    ..ThreadStartParams::default()
                },
                CodexThreadRouteConfig::default(),
            )
            .await
            .expect("start healthy e");

        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_flood_slow_d".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("flood slow d");

        let e_delta = collect_n_deltas(&mut rx_e, 1).await;
        assert!(e_delta == ["healthy-e-after-d-overflow"], "健康会话增量异常");
        assert!(!handle_d.is_registered());
        assert!(matches!(
            handle_d.transport_error(),
            Some(DriverError::TransportClosed { .. })
        ));
        assert!(handle_e.is_registered());

        let listed = mux
            .thread_list(&ThreadListParams::default())
            .await
            .expect("unary rpc healthy after slow consumer isolation");
        assert_eq!(listed.data.len(), 1);

        drop(handle_b);
        drop(handle_e);
        mux.shutdown().await.expect("shutdown mux");
        wait_until_pid_exited(shared_pid);
    });

    // 第二部分：三类致命传输故障（EOF / 超 4 MiB / 非法报文）全局广播与主/孙受管进程整树回收
    for mode in ["fatal_eof", "fatal_oversize", "fatal_malformed"] {
        verify_fatal_mode_broadcast_and_tree_reap(&rt, &dir.path, &registry, mode);
    }
}

#[allow(clippy::too_many_lines)]
fn verify_fatal_mode_broadcast_and_tree_reap(
    rt: &tokio::runtime::Runtime,
    base_dir: &Path,
    registry: &Arc<ManagedProcessRegistry>,
    mode: &str,
) {
    let pid_file = base_dir.join(format!("{mode}_pids.txt"));
    rt.block_on(async {
        let mut cfg = CodexMultiplexConfig::new(mock_spec(mode, None, Some(&pid_file), None));
        cfg.shutdown_grace_timeout = Duration::from_millis(120);
        cfg.shutdown_force_timeout = Duration::from_secs(3);
        let mux = connect_codex_multiplex_client(Arc::clone(registry), cfg)
            .await
            .expect("connect fatal mux");

        let (parent_pid, grand_pid) = wait_for_pids(&pid_file, mode != "fatal_eof");
        assert!(registry.is_pid_managed(parent_pid));
        if let Some(g_pid) = grand_pid {
            assert!(is_os_pid_alive(g_pid));
        }

        let hang_cfg = || CodexThreadRouteConfig {
            approval_handler: Some(Arc::new(|_req| {
                Box::pin(async { std::future::pending::<CodexApprovalDecision>().await })
            })),
            ..CodexThreadRouteConfig::default()
        };

        let (_, h1, mut rx1) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("f1".to_owned()),
                    ..ThreadStartParams::default()
                },
                hang_cfg(),
            )
            .await
            .expect("start f1");
        let (_, h2, mut rx2) = mux
            .thread_start(
                &ThreadStartParams {
                    cwd: Some("f2".to_owned()),
                    ..ThreadStartParams::default()
                },
                hang_cfg(),
            )
            .await
            .expect("start f2");

        let mut w1 = h1.subscribe_pending_approvals();
        let mut w2 = h2.subscribe_pending_approvals();
        let _ = timeout(Duration::from_secs(3), w1.wait_for(|&c| c == 1))
            .await
            .expect("h1 pending 1");
        let _ = timeout(Duration::from_secs(3), w2.wait_for(|&c| c == 1))
            .await
            .expect("h2 pending 1");

        // 触发故障！
        let _ = mux
            .turn_start(&TurnStartParams {
                thread_id: "thr_f1".to_owned(),
                input: Vec::new(),
                cwd: None,
                effort: None,
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await;

        assert!(
            timeout(Duration::from_secs(4), rx1.recv())
                .await
                .expect("rx1 close timeout")
                .is_none()
        );
        assert!(
            timeout(Duration::from_secs(4), rx2.recv())
                .await
                .expect("rx2 close timeout")
                .is_none()
        );
        assert_eq!(*w1.borrow_and_update(), 0);
        assert_eq!(*w2.borrow_and_update(), 0);

        match mode {
            "fatal_eof" => {
                assert!(matches!(
                    h1.transport_error(),
                    Some(DriverError::TransportClosed { .. })
                ));
                assert!(matches!(
                    h2.transport_error(),
                    Some(DriverError::TransportClosed { .. })
                ));
            }
            "fatal_oversize" => {
                assert_eq!(
                    h1.transport_error(),
                    Some(DriverError::LineTooLarge {
                        limit: MAX_CODEX_LINE_BYTES
                    })
                );
                assert_eq!(
                    h2.transport_error(),
                    Some(DriverError::LineTooLarge {
                        limit: MAX_CODEX_LINE_BYTES
                    })
                );
            }
            "fatal_malformed" => {
                assert!(matches!(
                    h1.transport_error(),
                    Some(DriverError::InvalidPayload { .. })
                ));
                assert!(matches!(
                    h2.transport_error(),
                    Some(DriverError::InvalidPayload { .. })
                ));
            }
            _ => unreachable!(),
        }

        mux.shutdown().await.expect("shutdown fatal mux");
        assert!(!registry.is_pid_managed(parent_pid));
        wait_until_pid_exited(parent_pid);
        if let Some(g_pid) = grand_pid {
            wait_until_pid_exited(g_pid);
        }
    });
}

fn wait_for_pids(pid_file: &Path, expect_grandchild: bool) -> (u32, Option<u32>) {
    let expected_len = if expect_grandchild { 2 } else { 1 };
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(raw_text) = fs::read_to_string(pid_file) {
            let nums: Vec<u32> = raw_text
                .lines()
                .filter_map(|l| l.trim().parse::<u32>().ok())
                .collect();
            if nums.len() >= expected_len {
                return (nums[0], nums.get(1).copied());
            }
        }
        assert!(Instant::now() < deadline, "等待模拟桩写出 PID 文件超时");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn test_p3hd1_thread_start_resume_config_and_raw_approval_passthrough() {
    let rt = build_rt();
    let dir = TempTestDir::new("p3hd1");
    let mux_stdin_log = dir.path.join("mux_stdin.jsonl");
    let single_stdin_log = dir.path.join("single_stdin.jsonl");
    let registry = ManagedProcessRegistry::new();

    rt.block_on(async {
        verify_p3hd1_multiplex_roundtrip(&registry, &mux_stdin_log).await;
        verify_p3hd1_single_session_roundtrip(&registry, &single_stdin_log).await;
    });
}

async fn verify_p3hd1_multiplex_roundtrip(
    registry: &Arc<ManagedProcessRegistry>,
    stdin_log: &Path,
) {
    let cfg = CodexMultiplexConfig::new(mock_spec(
        "p3_hd1_config_and_approval",
        Some(stdin_log),
        None,
        None,
    ));
    let mux = connect_codex_multiplex_client(Arc::clone(registry), cfg)
        .await
        .expect("connect p3hd1 mux");
    let pid = mux.pid().expect("mux pid");

    // 1. thread/start 携带 model + sandbox + approval_policy 与全省略默认对照
    let start_with_cfg = ThreadStartParams {
        cwd: Some("/repo/app".to_owned()),
        model: Some("gpt-5.4-codex".to_owned()),
        approval_policy: Some("on-request".to_owned()),
        sandbox: Some("workspace-write".to_owned()),
        extra: BTreeMap::new(),
    };
    let (res_cfg, handle_cfg, _rx_cfg) = mux
        .thread_start(&start_with_cfg, build_p3hd1_mux_route_cfg())
        .await
        .expect("thread_start with config");
    assert!(
        res_cfg.model.as_deref() == Some("gpt-5.4-codex"),
        "创建模型异常"
    );
    assert!(
        res_cfg.reasoning_effort.as_deref() == Some("medium"),
        "创建推理强度异常"
    );

    let (_res_def, handle_def, _rx_def) = mux
        .thread_start(
            &ThreadStartParams::default(),
            CodexThreadRouteConfig::default(),
        )
        .await
        .expect("thread_start default");

    // 2. thread/resume 仅发 threadId，校验 ThreadResumeResult 保留策略/沙箱/模型/大整数
    let (resumed, handle_resumed, _rx_resumed) = mux
        .thread_resume(
            &ThreadResumeParams {
                thread_id: "thr_existing_423".to_owned(),
                cwd: None,
                extra: BTreeMap::new(),
            },
            CodexThreadRouteConfig::default(),
        )
        .await
        .expect("thread_resume");
    assert_p3hd1_resume(&resumed);

    // 3. 触发 4 条审批波形（混合规则/大整数/文件审批/老版本省略/空数组）
    let _ = mux
        .turn_start(&TurnStartParams {
            thread_id: res_cfg.thread.id.clone(),
            input: Vec::new(),
            cwd: None,
            effort: None,
            model: None,
            approval_policy: None,
            sandbox_policy: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("trigger p3hd1 wave");

    let r9001 = wait_for_logged_response_id(stdin_log, &json!(9001));
    assert!(
        r9001["result"]["decision"]["futureRuleV2"]["scope"] == "repo",
        "扩展审批范围异常"
    );
    let r9002 = wait_for_logged_response_id(stdin_log, &json!(9002));
    assert!(
        r9002["result"]["decision"]["acceptWithPathRule"]["root"] == "/etc/internal.corp",
        "审批路径规则异常"
    );
    let r9003 = wait_for_logged_response_id(stdin_log, &json!(9003));
    assert!(r9003["result"]["decision"] == "accept", "同意审批回复异常");
    let r9004 = wait_for_logged_response_id(stdin_log, &json!(9004));
    assert!(r9004["result"]["decision"] == "decline", "拒绝审批回复异常");

    assert_p3hd1_mux_stdin_log(stdin_log);

    drop(handle_cfg);
    drop(handle_def);
    drop(handle_resumed);
    mux.shutdown().await.expect("shutdown p3hd1 mux");
    assert!(!registry.is_pid_managed(pid));
    wait_until_pid_exited(pid);
}

fn assert_p3hd1_resume(resumed: &auriga_harness_protocol::ThreadResumeResult) {
    assert!(resumed.thread.id == "thr_existing_423", "恢复线程编号异常");
    assert!(resumed.model.as_deref() == Some("o3-pro"), "恢复模型异常");
    assert!(
        resumed.model_provider.as_deref() == Some("openai"),
        "恢复提供者异常"
    );
    assert!(
        resumed.cwd.as_deref() == Some("/repo/resumed"),
        "恢复工作目录异常"
    );
    assert!(
        resumed.reasoning_effort.as_deref() == Some("high"),
        "恢复推理强度异常"
    );
    assert!(
        resumed
            .approval_policy
            .as_ref()
            .is_some_and(|v| v.get().contains("\"granular\""))
    );
    assert!(
        resumed
            .sandbox
            .as_ref()
            .is_some_and(|v| v.get().contains("\"readOnly\""))
    );
    assert!(
        resumed.extra.get("resumeBigSeq").map(|v| v.get()) == Some("900719925474099312345"),
        "恢复响应的扩展大整数异常"
    );
}

fn assert_p3hd1_mux_stdin_log(stdin_log: &Path) {
    let raw_stdin = fs::read_to_string(stdin_log).expect("read mux stdin log");
    assert!(!raw_stdin.contains("\"jsonrpc\""));
    assert!(
        raw_stdin.contains("900719925474099312345"),
        "共享连接实收内容丢失大整数"
    );

    let logged = read_logged_stdin_values(stdin_log);
    let starts: Vec<&Value> = logged
        .iter()
        .filter(|v| v["method"] == "thread/start")
        .collect();
    assert_eq!(starts.len(), 2);
    assert!(
        starts[0]["params"]["model"] == "gpt-5.4-codex"
            && starts[0]["params"]["sandbox"] == "workspace-write"
            && starts[0]["params"]["approvalPolicy"] == "on-request",
        "共享连接实收初始配置异常"
    );
    assert!(starts[1]["params"].get("model").is_none());
    assert!(starts[1]["params"].get("sandbox").is_none());
    assert!(starts[1]["params"].get("approvalPolicy").is_none());

    let resume_reqs: Vec<&Value> = logged
        .iter()
        .filter(|v| v["method"] == "thread/resume")
        .collect();
    assert_eq!(resume_reqs.len(), 1);
    assert!(
        resume_reqs[0]["params"]["threadId"] == "thr_existing_423",
        "恢复的线程编号异常"
    );
    assert!(resume_reqs[0]["params"].get("model").is_none());
    assert!(resume_reqs[0]["params"].get("sandbox").is_none());
}

fn build_p3hd1_mux_route_cfg() -> CodexThreadRouteConfig {
    CodexThreadRouteConfig {
        approval_handler: Some(Arc::new(move |req: CodexApprovalRequest| {
            Box::pin(async move {
                let dbg_req = format!("{req:?}");
                let dbg_meta = format!("{:?}", req.meta);
                for text in [&dbg_req, &dbg_meta] {
                    for marker in ["secret.internal.corp", "tok123", "internal.corp.pem"] {
                        assert!(!text.contains(marker), "共享审批调试输出含敏感内容");
                    }
                }
                let decision = match req.meta.correlation_id {
                    RpcCorrelationId::U64(9001) => {
                        let list = req
                            .meta
                            .available_decisions
                            .as_ref()
                            .expect("9001 available_decisions");
                        assert_eq!(list.len(), 7);
                        assert!(dbg_meta.contains("[REDACTED; count=7]"));
                        CodexApprovalDecision::RawJson(list[4].clone())
                    }
                    RpcCorrelationId::U64(9002) => {
                        let list = req
                            .meta
                            .available_decisions
                            .as_ref()
                            .expect("9002 available_decisions");
                        assert_eq!(list.len(), 3);
                        CodexApprovalDecision::RawJson(list[1].clone())
                    }
                    RpcCorrelationId::U64(9003) => {
                        assert!(req.meta.available_decisions.is_none());
                        CodexApprovalDecision::Accept
                    }
                    RpcCorrelationId::U64(9004) => {
                        assert!(req.meta.available_decisions.is_none());
                        CodexApprovalDecision::Decline
                    }
                    _ => panic!("unexpected approval id"),
                };
                let dbg_dec = format!("{decision:?}");
                assert!(!dbg_dec.contains("internal.corp"), "审批决策调试输出含域名");
                let committed = req.response_committed;
                tokio::spawn(async move {
                    assert!(committed.await.expect("response_committed"));
                });
                decision
            })
        })),
        ..CodexThreadRouteConfig::default()
    }
}

async fn verify_p3hd1_single_session_roundtrip(
    registry: &Arc<ManagedProcessRegistry>,
    stdin_log: &Path,
) {
    let mut cfg = CodexAppServerLaunchConfig::new(mock_spec(
        "p3_hd1_config_and_approval",
        Some(stdin_log),
        None,
        None,
    ));
    cfg.approval_handler = Some(Arc::new(move |req: CodexApprovalRequest| {
        Box::pin(async move {
            let dbg = format!("{req:?}");
            assert!(!dbg.contains("secret.sh"), "单会话审批调试输出含路径");
            let list = req
                .meta
                .available_decisions
                .as_ref()
                .expect("single session available_decisions");
            assert_eq!(list.len(), 3);
            let decision = CodexApprovalDecision::RawJson(list[1].clone());
            assert!(
                !format!("{decision:?}").contains("futureSingleRule"),
                "审批决策泄漏未知字段"
            );
            let committed = req.response_committed;
            tokio::spawn(async move {
                assert!(committed.await.expect("single committed"));
            });
            decision
        })
    }));
    let (conn, _rx) = connect_codex_app_server(Arc::clone(registry), cfg)
        .await
        .expect("connect single session");
    let pid = conn.pid().expect("single pid");

    let started = conn
        .thread_start(&ThreadStartParams {
            cwd: None,
            model: Some("gpt-5.4".to_owned()),
            approval_policy: None,
            sandbox: Some("single".to_owned()),
            extra: BTreeMap::new(),
        })
        .await
        .expect("single thread_start");
    let _ = conn
        .turn_start(&TurnStartParams {
            thread_id: started.thread.id,
            input: Vec::new(),
            cwd: None,
            effort: None,
            model: None,
            approval_policy: None,
            sandbox_policy: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("single turn_start");

    let r9101 = wait_for_logged_response_id(stdin_log, &json!(9101));
    assert!(
        r9101["result"]["decision"]
            .get("futureSingleRule")
            .is_some()
    );
    let raw_stdin = fs::read_to_string(stdin_log).expect("read single stdin log");
    assert!(!raw_stdin.contains("\"jsonrpc\""));
    assert!(
        raw_stdin.contains("900719925474099312345"),
        "单连接实收内容丢失大整数"
    );

    conn.shutdown().await.expect("shutdown single");
    assert!(!registry.is_pid_managed(pid));
    wait_until_pid_exited(pid);
}
