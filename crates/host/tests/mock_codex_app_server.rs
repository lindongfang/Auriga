//! 仅测试编译的纯净原生 `codex app-server`（`stdio` v2）确定性模拟子进程桩。
//!
//! 本目标设置 `harness = false`，绝不向 stdout 输出测试框架文本。

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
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
    run_mock_codex_app_server();
}

fn append_log(path: Option<&PathBuf>, line: &str) {
    if let Some(p) = path
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

fn write_frame(stdout: &mut impl Write, val: &Value) {
    let line = serde_json::to_string(val).expect("serialize frame");
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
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

#[allow(clippy::too_many_lines)]
fn run_mock_codex_app_server() {
    if let Some(pid_path) = env::var_os("AURIGA_MOCK_CODEX_PID_FILE") {
        let _ = fs::write(pid_path, std::process::id().to_string());
    }
    let mode = env::var("AURIGA_MOCK_CODEX_MODE").unwrap_or_else(|_| "normal".to_owned());
    let delete_mode = env::var("AURIGA_MOCK_DELETE_MODE").unwrap_or_else(|_| "delete".to_owned());
    let log_path = env::var_os("AURIGA_MOCK_CODEX_LOG").map(PathBuf::from);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut lines = BufReader::new(stdin.lock()).lines();

    let mut initialize_done = false;
    let mut initialized_notified = false;
    let mut turn_seq: u64 = 0;

    while let Some(Ok(raw_line)) = lines.next() {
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
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32000, "message": "handshake rejected sk-secret-xyz /etc/passwd" }
                        }),
                    );
                    return;
                }
                if mode == "oversize_line" {
                    let huge = "X".repeat(4 * 1024 * 1024 + 512);
                    let _ = stdout.write_all(huge.as_bytes());
                    let _ = stdout.flush();
                    std::thread::sleep(Duration::from_secs(10));
                    return;
                }
                initialize_done = true;
                // 故意混入空行心跳与大整数扩展字段验证 Headerless + 容错。
                let _ = writeln!(stdout);
                let _ = writeln!(stdout, "   ");
                write_frame(
                    &mut stdout,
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
                let _ = stdout.flush();
            }
            _ if !initialized_notified => {
                write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32600, "message": "not initialized: initialized notification missing" }
                    }),
                );
            }
            "thread/start" => {
                if mode == "error_on_thread_start" {
                    write_frame(
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": 429, "message": "rate limit exceeded" }
                        }),
                    );
                    continue;
                }
                let root_id = "codex-raw-root-1";
                write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "thread": {
                                "id": root_id,
                                "cwd": msg["params"]["cwd"],
                                "updatedAt": 1_764_900_000_i64,
                                "x_pid": std::process::id()
                            }
                        }
                    }),
                );
                if mode == "adjacent_approval" {
                    // 先发一条未绑定线程的越权审批，再发一条绑定根线程的紧邻审批。
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                    .unwrap_or("codex-raw-root-1");
                write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "thread": { "id": tid, "cwd": msg["params"]["cwd"] }
                        }
                    }),
                );
            }
            "thread/list" => {
                let cursor = msg["params"]["cursor"].as_str();
                if cursor.is_none() {
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32602, "message": "expected includeTurns=true" }
                        }),
                    );
                    continue;
                }
                write_frame(
                    &mut stdout,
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
                                        "items": [
                                            { "type": "userMessage", "id": "u1", "content": [{ "type": "text", "text": "历史问题" }] },
                                            { "type": "agentMessage", "id": "a1", "text": "历史回答" }
                                        ]
                                    }
                                ]
                            }
                        }
                    }),
                );
            }
            "thread/delete" => match delete_mode.as_str() {
                "delete" => write_frame(&mut stdout, &json!({ "id": req_id, "result": {} })),
                "archive_only" | "none" => write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32601, "message": "method not found: thread/delete" }
                    }),
                ),
                _ => write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32010, "message": "permission denied" }
                    }),
                ),
            },
            "thread/archive" => {
                if delete_mode == "none" {
                    write_frame(
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "error": { "code": -32601, "message": "method not found: thread/archive" }
                        }),
                    );
                } else {
                    write_frame(&mut stdout, &json!({ "id": req_id, "result": {} }));
                }
            }
            "model/list" => {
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
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "data": data,
                                "nextCursor": null
                            }
                        }),
                    );
                } else {
                    write_frame(
                        &mut stdout,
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
                let turn_id = format!("turn-{turn_seq}");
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
                write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );
                let _ = writeln!(stdout);
                write_frame(
                    &mut stdout,
                    &json!({
                        "method": "turn/started",
                        "params": {
                            "threadId": tid,
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );

                match mode.as_str() {
                    "unbound_noise_only" => {
                        for idx in 0..8 {
                            write_frame(
                                &mut stdout,
                                &json!({
                                    "method": "item/agentMessage/delta",
                                    "params": {
                                        "threadId": "noise-external-thread",
                                        "turnId": turn_id,
                                        "itemId": format!("noise-{idx}"),
                                        "delta": "should be ignored"
                                    }
                                }),
                            );
                            std::thread::sleep(Duration::from_millis(80));
                        }
                    }
                    "hang_ignore_interrupt" => {
                        spawn_grandchild_if_configured();
                    }
                    "soft_cancel_reuse" => {
                        if turn_seq == 1 {
                            write_frame(
                                &mut stdout,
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
                                &mut stdout,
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
                                &mut stdout,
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
                        // 1) 未绑定审批（立即 cancel）
                        write_frame(
                            &mut stdout,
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
                        // 2) 未知反向请求（立即 -32601）
                        write_frame(
                            &mut stdout,
                            &json!({
                                "id": 7701,
                                "method": "experimental/clientQuery",
                                "params": { "threadId": tid }
                            }),
                        );
                        // 3) 第一笔合法审批，紧接着发送 serverRequest/resolved 撤回
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
                            &json!({
                                "method": "serverRequest/resolved",
                                "params": {
                                    "threadId": tid,
                                    "requestId": "req-str-resolve"
                                }
                            }),
                        );
                        // 4) 第二笔合法审批（int64 ID），等待决策回包后完成回合
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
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
                    "collab_subagent" => {
                        let child_id = "codex-child-thread-1";
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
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
                            &mut stdout,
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
                    "adjacent_approval" => {
                        // 等待 9901 紧邻审批决策回包后再完成回合，消除并发竞态。
                    }
                    "elicit_happy" => {
                        write_frame(
                            &mut stdout,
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
                        // 1) 未登记线程应立即返回空答案
                        write_frame(
                            &mut stdout,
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
                        // 2) 建立 collab subagent 后派发两条子线程提问，其中一条由 serverRequest/resolved 撤回
                        let child_id = "codex-elicit-child-1";
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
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
                            &mut stdout,
                            &json!({
                                "method": "serverRequest/resolved",
                                "params": {
                                    "threadId": child_id,
                                    "requestId": "child-ui-resolved"
                                }
                            }),
                        );
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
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
                                &mut stdout,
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
                                &mut stdout,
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
                                &mut stdout,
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
                            // 等待 turn/steer 到来后才结束第一回合！
                        } else {
                            write_frame(
                                &mut stdout,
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
                                &mut stdout,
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
                        // 持续仅发送未绑定外部 threadId 的 turn/plan/updated，验证不得重设看门狗且绝不入库。
                        for idx in 0..8 {
                            write_frame(
                                &mut stdout,
                                &json!({
                                    "method": "turn/plan/updated",
                                    "params": {
                                        "threadId": "external-rogue-thread",
                                        "turnId": turn_id,
                                        "explanation": "ROGUE_WATCHDOG_SENTINEL",
                                        "plan": [
                                            { "step": format!("ROGUE_STEP_{idx}"), "status": "inProgress" }
                                        ]
                                    }
                                }),
                            );
                            std::thread::sleep(Duration::from_millis(80));
                        }
                    }
                    "plan_checklist_e2e" => {
                        if turn_seq == 1 {
                            // 1) 未绑定外部 threadId 噪声必须被直接丢弃
                            write_frame(
                                &mut stdout,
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
                            // 2) 根回合首次计划更新（含空白条目过滤、inProgress 与未知未来状态）
                            write_frame(
                                &mut stdout,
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
                            // 3) 根回合第二次原位覆写（含未知状态与 null 兼容测试）
                            write_frame(
                                &mut stdout,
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
                            // 4) 注册并推送子线程计划清单
                            write_frame(
                                &mut stdout,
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
                                &mut stdout,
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
                                &mut stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": "codex-sub-plan-1",
                                        "turn": { "id": "sub-turn-1", "status": "completed" }
                                    }
                                }),
                            );
                            // 5) 对照保留 CodexThreadItem::Plan 原有 ToolCall 映射兼容
                            write_frame(
                                &mut stdout,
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
                                &mut stdout,
                                &json!({
                                    "method": "turn/completed",
                                    "params": {
                                        "threadId": tid,
                                        "turn": { "id": turn_id, "status": "completed" }
                                    }
                                }),
                            );
                        } else {
                            // 第二回合独立生成新 PlanChecklist 条目
                            write_frame(
                                &mut stdout,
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
                                &mut stdout,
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
                            &mut stdout,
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
                        // 等待 turn/steer 返回 activeTurnNotSteerable 后再继续输出并完成回合。
                    }
                    _ => {
                        // 可选按轮次注入超大 Diff 用于触发 df- CAS 落盘与回退清理测试。
                        let emit_big_diff = env::var("AURIGA_MOCK_EMIT_BIG_DIFF_ON_TURN")
                            .is_ok_and(|v| {
                                v.split(',')
                                    .filter_map(|s| s.trim().parse::<u64>().ok())
                                    .any(|n| n == turn_seq)
                            });
                        if emit_big_diff {
                            let huge_patch = "+".to_owned() + &"y".repeat(20_000);
                            write_frame(
                                &mut stdout,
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
                        // 默认发射未知通知、未知 ThreadItem、U+2028/U+2029 与正常增量后结束。
                        write_frame(
                            &mut stdout,
                            &json!({
                                "method": "experimental/telemetry",
                                "params": { "threadId": tid, "metric": 42 }
                            }),
                        );
                        write_frame(
                            &mut stdout,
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
                            &mut stdout,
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
                            &mut stdout,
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
            }
            "turn/interrupt" => {
                if mode == "hang_ignore_interrupt" {
                    continue;
                }
                let tid = msg["params"]["threadId"]
                    .as_str()
                    .unwrap_or("codex-raw-root-1");
                let turn_id = msg["params"]["turnId"].as_str().unwrap_or("turn-1");
                write_frame(
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "result": {}
                    }),
                );
                write_frame(
                    &mut stdout,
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
                if mode == "steer_not_steerable" {
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "result": { "turnId": expected }
                        }),
                    );
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                write_frame(
                    &mut stdout,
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
                if mode == "revert_unsupported"
                    || env::var("AURIGA_MOCK_REVERT_UNSUPPORTED").as_deref() == Ok("1")
                {
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
                        &json!({
                            "id": req_id,
                            "result": {
                                "thread": { "id": tid }
                            }
                        }),
                    );
                    write_frame(
                        &mut stdout,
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
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "result": {
                            "reviewThreadId": tid,
                            "turn": { "id": turn_id, "status": "inProgress" }
                        }
                    }),
                );
                write_frame(
                    &mut stdout,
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
                    &mut stdout,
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
                // 对端对我们发起的反向请求发回了响应！
                let resp_id = req_id.clone();
                if mode == "approval_matrix" && resp_id == json!(7702) {
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": child_id,
                                "turn": { "id": "child-turn-1", "status": "completed" }
                            }
                        }),
                    );
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                        &mut stdout,
                        &json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": child_id,
                                "turn": { "id": "child-turn-1", "status": "completed" }
                            }
                        }),
                    );
                    write_frame(
                        &mut stdout,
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
                        &mut stdout,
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
                    &mut stdout,
                    &json!({
                        "id": req_id,
                        "error": { "code": -32601, "message": format!("unknown method: {method}") }
                    }),
                );
            }
        }
    }
}
