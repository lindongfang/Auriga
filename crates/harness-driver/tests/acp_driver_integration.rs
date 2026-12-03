//! `auriga-harness-driver` 标准 ACP（v1/v2）集成验收测试（含纯净 stdio 确定性模拟子进程桩）。
//!
//! 当环境变量 `AURIGA_TEST_ACP_MOCK_MODE` 存在时，本可执行文件立即作为确定性模拟 ACP Harness 运行
//! （输出纯净 JSON-RPC 2.0 行协议，无测试框架标准输出污染）；否则顺序运行全部 `ACP-001`~`ACP-006` 用例。

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_harness_driver::{
    AcpDriverError, AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest,
    AcpProtocolGeneration, MAX_ACP_LINE_BYTES, PermissionCallback, PermissionDecisionOutcome,
    SessionCancelParams, SessionDeleteParams, SessionListParams, SessionLoadParams,
    SessionNewParams, SessionPromptParams, SessionResumeParams, connect_acp,
};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::Value;
use serde_json::value::RawValue;

const MOCK_MODE_ENV: &str = "AURIGA_TEST_ACP_MOCK_MODE";
const MOCK_OUT_ENV: &str = "AURIGA_TEST_ACP_MOCK_OUT";

fn main() {
    if let Ok(mode) = env::var(MOCK_MODE_ENV) {
        run_mock_acp_harness(&mode);
        return;
    }

    let tests: &[(&str, fn())] = &[
        (
            "ACP-001_lifecycle_spawner_and_tree_reap",
            test_acp_001_lifecycle_and_reap,
        ),
        (
            "ACP-002_version_negotiation_and_reject",
            test_acp_002_version_negotiation,
        ),
        (
            "ACP-003_line_limit_4mib_prevents_oom",
            test_acp_003_line_limit_prevents_oom,
        ),
        (
            "ACP-004_session_lifecycle_resume_load_and_permission",
            test_acp_004_session_lifecycle_and_permission,
        ),
        (
            "ACP-005_unsupported_capability_and_timeouts",
            test_acp_005_unsupported_and_timeouts,
        ),
        (
            "ACP-006_raw_extensions_bignum_and_redaction",
            test_acp_006_raw_extensions_bignum_and_redaction,
        ),
        (
            "ACP-007_agent_info_capabilities_and_multi_session_routing",
            test_acp_007_agent_info_and_multi_session_routing,
        ),
        (
            "ACP-008_pi_acp_compat_delegation_isolation_and_non_acp_reap",
            test_acp_008_pi_acp_compat_and_non_acp_reap,
        ),
        (
            "ACP-010_session_list_delete_raw_extensions_and_32601",
            test_acp_010_session_list_delete_and_unsupported,
        ),
    ];

    let filter = env::args().nth(1);
    for (name, func) in tests {
        if let Some(f) = &filter
            && !f.starts_with('-')
            && !name.contains(f.as_str())
        {
            continue;
        }
        eprintln!("running {name} ...");
        func();
        eprintln!("ok {name}");
    }
    eprintln!("acp_driver_integration: {} tests passed", tests.len());
}

// ================================= 确定性模拟 ACP Harness 桩 =================================

fn run_mock_acp_harness(mode: &str) {
    if mode == "grandchild_hold" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());

    match mode {
        "hang_with_grandchild" => mock_hang_with_grandchild(&mut reader, &mut stdout),
        "non_acp_with_grandchild" => mock_non_acp_with_grandchild(&mut stdout),
        "oversized_line" => mock_oversized_line(&mut reader, &mut stdout),
        _ => mock_standard_loop(mode, &mut reader, &mut stdout),
    }
}

fn mock_non_acp_with_grandchild(stdout: &mut impl Write) {
    if let Ok(out_path) = env::var(MOCK_OUT_ENV)
        && let Ok(exe) = env::current_exe()
        && let Ok(mut grand) = std::process::Command::new(exe)
            .env(MOCK_MODE_ENV, "grandchild_hold")
            .spawn()
    {
        let _ = fs::write(&out_path, format!("{}\n{}", std::process::id(), grand.id()));
        // 模拟输出非 ACP 文本或 Pi RPC 非标准响应后挂起，验证建连立即快败并整树回收。
        let _ = writeln!(stdout, "pi-rpc-banner: not an ACP server");
        let _ = writeln!(
            stdout,
            r#"{{"type":"response","command":"prompt","success":true}}"#
        );
        let _ = stdout.flush();
        std::thread::sleep(Duration::from_secs(10));
        let _ = grand.kill();
    }
}

fn mock_hang_with_grandchild(reader: &mut impl BufRead, stdout: &mut impl Write) {
    if let Ok(out_path) = env::var(MOCK_OUT_ENV)
        && let Ok(exe) = env::current_exe()
        && let Ok(mut grand) = std::process::Command::new(exe)
            .env(MOCK_MODE_ENV, "grandchild_hold")
            .spawn()
    {
        let _ = fs::write(&out_path, format!("{}\n{}", std::process::id(), grand.id()));
        let mut line = String::new();
        if reader.read_line(&mut line).is_ok()
            && let Ok(val) = serde_json::from_str::<Value>(&line)
        {
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": val["id"],
                "result": { "protocolVersion": 2 }
            });
            let _ = writeln!(stdout, "{resp}");
            let _ = stdout.flush();
        }
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            line.clear();
        }
        loop {
            std::thread::sleep(Duration::from_secs(10));
            if grand.try_wait().ok().flatten().is_some() {
                break;
            }
        }
    }
    std::process::exit(1);
}

fn mock_oversized_line(reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut line = String::new();
    if reader.read_line(&mut line).is_ok()
        && let Ok(val) = serde_json::from_str::<Value>(&line)
    {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": val["id"],
            "result": { "protocolVersion": 2 }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
    line.clear();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if let Ok(val) = serde_json::from_str::<Value>(&line) {
            if val["method"].as_str() == Some("session/new") {
                let pad = "a".repeat(MAX_ACP_LINE_BYTES - 512);
                let resp = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": val["id"],
                    "result": { "sessionId": "sess-large-ok", "padding": pad }
                });
                let _ = writeln!(stdout, "{resp}");
                let _ = stdout.flush();
            } else {
                let block = vec![b'x'; 64 * 1024];
                for _ in 0..128 {
                    if stdout.write_all(&block).is_err() || stdout.flush().is_err() {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_secs(30));
                return;
            }
        }
        line.clear();
    }
}

fn mock_standard_loop(mode: &str, reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut line = String::new();
    let mut active_session = String::from("sess-v2-1");
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let method = msg["method"].as_str().unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => mock_handle_initialize(mode, trimmed, &msg, id.as_ref(), stdout),
            "session/new" => {
                mock_handle_session_new(trimmed, &msg, &active_session, id.as_ref(), stdout);
            }
            "session/resume" | "session/load" => {
                mock_handle_resume_or_load(
                    mode,
                    method,
                    &msg,
                    &mut active_session,
                    id.as_ref(),
                    stdout,
                );
            }
            "session/prompt" => {
                mock_handle_prompt(mode, &msg, &active_session, id.as_ref(), reader, stdout);
            }
            "session/list" => {
                if !mock_handle_session_list(mode, &msg, id.as_ref(), stdout) {
                    return;
                }
            }
            "session/delete" => {
                if !mock_handle_session_delete(mode, &msg, id.as_ref(), stdout) {
                    return;
                }
            }
            _ => {
                if let Some(id) = id {
                    let resp = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32601, "message": "Method not found" }
                    });
                    let _ = writeln!(stdout, "{resp}");
                    let _ = stdout.flush();
                }
            }
        }
    }
}

fn mock_handle_session_list(
    mode: &str,
    msg: &Value,
    id: Option<&Value>,
    stdout: &mut impl Write,
) -> bool {
    if mode == "ext_list_delete_ok"
        && let Some(id) = id
    {
        let cursor = msg["params"]["cursor"].as_str();
        let resp_raw = if cursor == Some("page-2") {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"result":{{"sessions":[{{"sessionId":"nat-2","cwd":"{}","title":"Second","updatedAt":"2026-12-03T02:00:00Z"}}],"x_vendor_list":{{"tag":7}},"x_big_int":900719925474099312345}}}}"#,
                msg["params"]["cwd"].as_str().unwrap_or("")
            )
        } else {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"result":{{"sessions":[{{"sessionId":"nat-1","cwd":"{}","title":"First","updatedAt":"2026-12-03T01:00:00Z","x_item_tag":42}}],"nextCursor":"page-2","x_vendor_list":{{"tag":7}},"x_big_int":900719925474099312345}}}}"#,
                msg["params"]["cwd"].as_str().unwrap_or("")
            )
        };
        let _ = writeln!(stdout, "{resp_raw}");
        let _ = stdout.flush();
    } else if mode == "hang_list_delete" {
        std::thread::sleep(Duration::from_secs(10));
        return false;
    } else if let Some(id) = id {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "session/list not supported" }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
    true
}

fn mock_handle_session_delete(
    mode: &str,
    msg: &Value,
    id: Option<&Value>,
    stdout: &mut impl Write,
) -> bool {
    if mode == "ext_list_delete_ok"
        && let Some(id) = id
    {
        let sid = msg["params"]["sessionId"].as_str().unwrap_or("");
        let resp_raw = if sid == "nat-omit-deleted" {
            format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"x_delete_tag":"ok"}}}}"#)
        } else {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"result":{{"deleted":true,"x_delete_big":900719925474099312345}}}}"#
            )
        };
        let _ = writeln!(stdout, "{resp_raw}");
        let _ = stdout.flush();
    } else if mode == "hang_list_delete" {
        std::thread::sleep(Duration::from_secs(10));
        return false;
    } else if let Some(id) = id {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "session/delete not supported" }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
    true
}

fn mock_handle_initialize(
    mode: &str,
    trimmed: &str,
    msg: &Value,
    id: Option<&Value>,
    stdout: &mut impl Write,
) {
    if mode == "hang_request" {
        std::thread::sleep(Duration::from_secs(10));
        return;
    }
    if let Ok(out_path) = env::var(MOCK_OUT_ENV) {
        let keys: Vec<String> = env::vars().map(|(k, _)| k).collect();
        let _ = fs::write(&out_path, format!("REQ={trimmed}\nKEYS={}", keys.join(",")));
    }
    let req_ver = msg["params"]["protocolVersion"].as_u64().unwrap_or(0);
    let reply_ver = match mode {
        "v1_fallback" | "pi_acp_compat" => {
            assert_eq!(req_ver, 2, "客户端必须优先以 protocolVersion 2 发起协商");
            1
        }
        "unsupported_version" => 99,
        _ => 2,
    };
    if let Some(id) = id {
        let result = match mode {
            "v2_agent_info" => serde_json::json!({
                "protocolVersion": 2,
                "agentInfo": {
                    "name": "codex-acp",
                    "title": "Codex ACP",
                    "version": "1.2.3",
                    "xVendorTier": "plus"
                },
                "agentCapabilities": {
                    "loadSession": true,
                    "sessionCapabilities": { "resume": {} }
                }
            }),
            "v2_agent_info_no_ver" => serde_json::json!({
                "protocolVersion": 2,
                "agentInfo": {
                    "name": "pi-acp-adapter",
                    "title": "Pi ACP"
                },
                "agentCapabilities": {
                    "loadSession": false
                }
            }),
            "pi_acp_compat" => serde_json::json!({
                "protocolVersion": 1,
                "agentInfo": {
                    "name": "pi-acp",
                    "title": "Pi External ACP",
                    "version": "0.99.0-custom"
                },
                "agentCapabilities": {
                    "loadSession": true
                }
            }),
            _ => serde_json::json!({ "protocolVersion": reply_ver }),
        };
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
}

fn mock_handle_session_new(
    trimmed: &str,
    msg: &Value,
    active_session: &str,
    id: Option<&Value>,
    stdout: &mut impl Write,
) {
    let extra_echo = msg["params"]
        .get("x_vendor_meta")
        .cloned()
        .unwrap_or(Value::Null);
    let raw_resp = if trimmed.contains("\"x_big_int\":900719925474099312345") {
        // 核实驱动无损发出了原始大整数字面量后，模拟桩以原始字面量回显而不经过 Value 浮点转换。
        format!(
            r#"{{"jsonrpc":"2.0","id":{},"result":{{"sessionId":"{active_session}","x_vendor_meta":{},"x_big_int":900719925474099312345}}}}"#,
            id.unwrap_or(&Value::Null),
            extra_echo,
        )
    } else {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "sessionId": active_session, "x_vendor_meta": extra_echo }
        })
        .to_string()
    };
    let _ = writeln!(stdout, "{raw_resp}");
    let _ = stdout.flush();
}

fn mock_handle_resume_or_load(
    mode: &str,
    method: &str,
    msg: &Value,
    active_session: &mut String,
    id: Option<&Value>,
    stdout: &mut impl Write,
) {
    if mode == "missing_capability" {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
        return;
    }
    if let Some(sid) = msg["params"]["sessionId"].as_str() {
        sid.clone_into(active_session);
    }
    let extra_echo = msg["params"]
        .get("x_resume_tag")
        .cloned()
        .unwrap_or(Value::Null);
    let resp = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "sessionId": active_session, "x_resume_tag": extra_echo }
    });
    let _ = writeln!(stdout, "{resp}");
    let _ = stdout.flush();
}

fn mock_handle_prompt(
    mode: &str,
    msg: &Value,
    active_session: &str,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    let prompt_text = msg["params"]["prompt"][0]["text"].as_str().unwrap_or("");
    if prompt_text.contains("TRIGGER_CRASH_WITH_SECRET") {
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "fatal\nerror\tcode=500");
        let _ = stderr.flush();
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": "internal\nexecution\tfailed" }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
        return;
    }
    if prompt_text.contains("DROP_TRANSPORT_IMMEDIATELY") {
        std::process::exit(2);
    }
    if prompt_text.contains("WAIT_FOR_CANCEL") {
        let mut cancel_line = String::new();
        while reader.read_line(&mut cancel_line).unwrap_or(0) > 0 {
            if cancel_line.contains("session/cancel") {
                let resp = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "stopReason": "cancelled" }
                });
                let _ = writeln!(stdout, "{resp}");
                let _ = stdout.flush();
                break;
            }
            cancel_line.clear();
        }
        return;
    }
    if mode == "hang_request" {
        std::thread::sleep(Duration::from_secs(10));
        return;
    }

    let sid = msg["params"]["sessionId"]
        .as_str()
        .unwrap_or(active_session);
    if mode == "multi_session_tree" {
        mock_handle_prompt_multi_tree(sid, id, reader, stdout);
        return;
    }
    if mode == "pi_acp_compat" {
        mock_handle_prompt_pi_compat(sid, id, reader, stdout);
        return;
    }
    let upd1 = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"chunk":"part-1"}},"x_seq":900719925474099312345}}}}"#
    );
    let upd2 = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"chunk":"part-2"}}}}}}"#
    );
    let _ = writeln!(stdout, "{upd1}");
    let _ = writeln!(stdout, "{upd2}");
    let _ = stdout.flush();

    let perm_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "perm-99",
        "method": "session/request_permission",
        "params": {
            "sessionId": sid,
            "toolCall": { "tool": "write_file", "path": "demo.txt" },
            "options": [
                { "optionId": "allow_once", "kind": "allow_once", "label": "Allow Once" },
                { "optionId": "reject", "kind": "reject", "label": "Reject" }
            ],
            "x_perm_context": { "risk": "low" }
        }
    });
    let _ = writeln!(stdout, "{perm_req}");
    let _ = stdout.flush();

    let mut perm_reply = String::new();
    if reader.read_line(&mut perm_reply).unwrap_or(0) > 0 {
        let reply_val: Value = serde_json::from_str(perm_reply.trim()).unwrap_or_default();
        let chosen = reply_val["result"]["outcome"]["optionId"]
            .as_str()
            .unwrap_or("none");
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "stopReason": "end_turn",
                "x_approved_option": chosen
            }
        });
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
}

fn mock_handle_prompt_multi_tree(
    sid: &str,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    let sub_sid = "sub-native-1";
    for payload in [
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": sid, "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "root-step" } } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": sub_sid, "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "sub-step" } } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": "perm-root-1",
            "method": "session/request_permission",
            "params": {
                "sessionId": sid,
                "toolCall": { "toolCallId": "tc-root", "title": "root_op" },
                "options": [{ "optionId": "allow_root", "kind": "allow_once", "name": "Allow Root" }]
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": "perm-sub-1",
            "method": "session/request_permission",
            "params": {
                "sessionId": sub_sid,
                "toolCall": { "toolCallId": "tc-sub", "title": "sub_op" },
                "options": [{ "optionId": "allow_sub", "kind": "allow_once", "name": "Allow Sub" }],
                "x_sub_meta": "keep-raw"
            }
        }),
    ] {
        let _ = writeln!(stdout, "{payload}");
        let _ = stdout.flush();
    }
    let mut choices = Vec::new();
    for _ in 0..2 {
        let mut reply_line = String::new();
        if reader.read_line(&mut reply_line).unwrap_or(0) > 0 {
            let val: Value = serde_json::from_str(reply_line.trim()).unwrap_or_default();
            let rid = val["id"].as_str().unwrap_or("").to_owned();
            let opt = val["result"]["outcome"]["optionId"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            choices.push(format!("{rid}:{opt}"));
        }
    }
    let resp = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "stopReason": "end_turn", "x_perm_choices": choices }
    });
    let _ = writeln!(stdout, "{resp}");
    let _ = stdout.flush();
}

fn mock_handle_prompt_pi_compat(
    sid: &str,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    let undeclared_fs = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "pi-fs-1",
        "method": "fs/read_text_file",
        "params": { "sessionId": sid, "path": "/etc/passwd" }
    });
    let _ = writeln!(stdout, "{undeclared_fs}");
    let _ = stdout.flush();
    let mut fs_reply = String::new();
    let fs_err_code = if reader.read_line(&mut fs_reply).unwrap_or(0) > 0 {
        let v: Value = serde_json::from_str(fs_reply.trim()).unwrap_or_default();
        v["error"]["code"].as_i64().unwrap_or(0)
    } else {
        0
    };

    let undeclared_term = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "pi-term-1",
        "method": "terminal/create",
        "params": { "sessionId": sid, "command": "echo hi" }
    });
    let _ = writeln!(stdout, "{undeclared_term}");
    let _ = stdout.flush();
    let mut term_reply = String::new();
    let term_err_code = if reader.read_line(&mut term_reply).unwrap_or(0) > 0 {
        let v: Value = serde_json::from_str(term_reply.trim()).unwrap_or_default();
        v["error"]["code"].as_i64().unwrap_or(0)
    } else {
        0
    };

    let upd = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": sid, "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": format!("pi-ok:{fs_err_code}:{term_err_code}") } } }
    });
    let _ = writeln!(stdout, "{upd}");
    let _ = stdout.flush();

    let resp = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "stopReason": "end_turn", "x_fs_code": fs_err_code, "x_term_code": term_err_code }
    });
    let _ = writeln!(stdout, "{resp}");
    let _ = stdout.flush();
}

// ================================= 测试支撑工具 =================================

fn unique_temp_dir(label: &str) -> PathBuf {
    let id = auriga_platform::random::generate_host_boot_id().unwrap_or(1);
    env::temp_dir().join(format!("auriga-acp-{label}-{}-{id:x}", std::process::id()))
}

fn build_rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|e| panic!("创建 Tokio 运行时失败：{e}"))
}

fn mock_spec(mode: &str, out_file: Option<&PathBuf>) -> ManagedProcessSpec {
    let exe = env::current_exe().unwrap_or_else(|e| panic!("获取测试可执行路径失败：{e}"));
    let mut spec = ManagedProcessSpec::new(exe);
    spec.env_overrides
        .insert(MOCK_MODE_ENV.to_owned(), mode.to_owned());
    spec.env_overrides.insert(
        "AURIGA_LOCAL_IPC_TOKEN".to_owned(),
        "leak-guard-token".to_owned(),
    );
    spec.env_overrides.insert(
        "AURIGA_OWNER_CHANNEL".to_owned(),
        "leak-guard-channel".to_owned(),
    );
    if let Some(p) = out_file {
        spec.env_overrides
            .insert(MOCK_OUT_ENV.to_owned(), p.to_string_lossy().into_owned());
    }
    spec
}

fn is_os_pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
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
        let out = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "stat="])
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            return !s.is_empty() && !s.starts_with('Z');
        }
        false
    }
}

fn raw(json_literal: &str) -> Box<RawValue> {
    RawValue::from_string(json_literal.to_owned())
        .unwrap_or_else(|e| panic!("非法 JSON 字面量：{e}"))
}

// ================================= 用例 ACP-001 ~ ACP-006 =================================

fn test_acp_001_lifecycle_and_reap() {
    let rt = build_rt();
    let root = unique_temp_dir("acp001");
    assert!(fs::create_dir_all(&root).is_ok());
    let inspect_file = root.join("inspect.txt");
    let pid_file = root.join("pids.txt");
    let registry = ManagedProcessRegistry::new();

    // 1. 临时工作线程发起拉起后立即退出：子进程必须经内部常驻线程拉起而保持存活（Linux PR_SET_PDEATHSIG 防误杀）。
    let reg_clone = Arc::clone(&registry);
    let handle = rt.handle().clone();
    let spec = mock_spec("v2_full", Some(&inspect_file));
    let join = std::thread::spawn(move || {
        handle.block_on(connect_acp(reg_clone, AcpLaunchConfig::new(spec)))
    });
    let (conn, _rx) = join
        .join()
        .unwrap_or_else(|_| panic!("临时线程异常"))
        .unwrap_or_else(|e| panic!("连接模拟 ACP 失败：{e}"));

    std::thread::sleep(Duration::from_millis(120));
    let child_pid = conn.pid().unwrap_or_else(|| panic!("应返回子进程 PID"));
    assert!(registry.is_pid_managed(child_pid));

    let created = rt
        .block_on(conn.session_new(&SessionNewParams {
            cwd: root.to_string_lossy().into_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("临时线程退出后 session/new 应继续正常：{e}"));
    assert_eq!(created.session_id, "sess-v2-1");

    let env_dump = fs::read_to_string(&inspect_file).unwrap_or_default();
    assert!(!env_dump.contains("AURIGA_LOCAL_IPC_TOKEN"));
    assert!(!env_dump.contains("AURIGA_OWNER_CHANNEL"));

    rt.block_on(conn.shutdown())
        .unwrap_or_else(|e| panic!("优雅关闭失败：{e}"));
    assert!(!registry.is_pid_managed(child_pid));

    // 2. 挂起且派生孙进程：shutdown 必须在 grace_timeout 到期后强杀整树不遗留孤儿。
    let mut cfg = AcpLaunchConfig::new(mock_spec("hang_with_grandchild", Some(&pid_file)));
    cfg.shutdown_grace_timeout = Duration::from_millis(150);
    cfg.shutdown_force_timeout = Duration::from_secs(3);
    let (hang_conn, _rx2) = rt
        .block_on(connect_acp(Arc::clone(&registry), cfg))
        .unwrap_or_else(|e| panic!("连接挂起模拟桩失败：{e}"));

    let deadline = Instant::now() + Duration::from_secs(5);
    let (p_pid, g_pid) = loop {
        if let Ok(raw_text) = fs::read_to_string(&pid_file) {
            let nums: Vec<u32> = raw_text
                .lines()
                .filter_map(|l| l.trim().parse::<u32>().ok())
                .collect();
            if nums.len() == 2 {
                break (nums[0], nums[1]);
            }
        }
        assert!(
            Instant::now() < deadline,
            "等待 hang_with_grandchild 写出 PID 超时"
        );
        std::thread::sleep(Duration::from_millis(20));
    };

    assert!(registry.is_pid_managed(p_pid));
    assert!(registry.is_pid_managed(g_pid));

    rt.block_on(hang_conn.shutdown())
        .unwrap_or_else(|e| panic!("强杀回收挂起树失败：{e}"));
    assert!(!registry.is_pid_managed(p_pid));
    assert!(!registry.is_pid_managed(g_pid));

    std::thread::sleep(Duration::from_millis(100));
    assert!(!is_os_pid_alive(p_pid), "挂起主进程应当已被终止");
    assert!(!is_os_pid_alive(g_pid), "挂起派生孙进程应当已被终止");

    let _ = fs::remove_dir_all(&root);
}

fn test_acp_002_version_negotiation() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();

    let (c2, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v2_full", None)),
        ))
        .unwrap_or_else(|e| panic!("v2 握手失败：{e}"));
    assert_eq!(c2.protocol_generation(), AcpProtocolGeneration::V2);
    rt.block_on(c2.shutdown()).unwrap_or_else(|e| panic!("{e}"));

    let (c1, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v1_fallback", None)),
        ))
        .unwrap_or_else(|e| panic!("v1 回退握手失败：{e}"));
    assert_eq!(c1.protocol_generation(), AcpProtocolGeneration::V1);
    rt.block_on(c1.shutdown()).unwrap_or_else(|e| panic!("{e}"));

    let err = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("unsupported_version", None)),
        ))
        .err()
        .unwrap_or_else(|| panic!("不兼容版本必须拒绝连接"));
    assert!(
        matches!(err, AcpDriverError::ProtocolIncompatible { .. }),
        "预期 ProtocolIncompatible，实际：{err:?}"
    );
}

fn test_acp_003_line_limit_prevents_oom() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let mut cfg = AcpLaunchConfig::new(mock_spec("oversized_line", None));
    cfg.request_timeout = Duration::from_secs(5);
    let (conn, _) = rt
        .block_on(connect_acp(Arc::clone(&registry), cfg))
        .unwrap_or_else(|e| panic!("连接 oversized_line 桩失败：{e}"));
    let pid = conn.pid().unwrap_or(0);

    let ok_res = rt
        .block_on(conn.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("小于 4 MiB 合法大报文必须成功：{e}"));
    assert_eq!(ok_res.session_id, "sess-large-ok");

    let start = Instant::now();
    let err = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: ok_res.session_id,
            prompt: vec![raw(r#"{"type":"text","text":"trigger"}"#)],
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("超 4 MiB 单行报文必须被拒绝"));
    assert!(
        matches!(
            err,
            AcpDriverError::LineTooLarge {
                limit: MAX_ACP_LINE_BYTES
            }
        ),
        "预期 LineTooLarge，实际：{err:?}"
    );
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "超限行截断耗时过长"
    );

    rt.block_on(conn.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!registry.is_pid_managed(pid));
}

fn test_acp_004_session_lifecycle_and_permission() {
    let rt = build_rt();
    let root = unique_temp_dir("acp004");
    assert!(fs::create_dir_all(&root).is_ok());
    let registry = ManagedProcessRegistry::new();

    let captured_perms: Arc<Mutex<Vec<AcpPermissionRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let cap_clone = Arc::clone(&captured_perms);
    let handler: PermissionCallback = Arc::new(move |req| {
        let cap = Arc::clone(&cap_clone);
        Box::pin(async move {
            if let Ok(mut g) = cap.lock() {
                g.push(req);
            }
            AcpPermissionDecision {
                outcome: PermissionDecisionOutcome::Selected {
                    option_id: raw(r#""allow_once""#),
                },
                extra: BTreeMap::new(),
            }
        })
    });

    let mut cfg = AcpLaunchConfig::new(mock_spec("v2_full", None));
    cfg.permission_handler = Some(handler);
    let (conn, mut update_rx) = rt
        .block_on(connect_acp(Arc::clone(&registry), cfg))
        .unwrap_or_else(|e| panic!("连接失败：{e}"));

    let cwd_str = root.to_string_lossy().into_owned();
    let created = rt
        .block_on(conn.session_new(&SessionNewParams {
            cwd: cwd_str.clone(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/new 失败：{e}"));

    let outcome = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: created.session_id.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"hello"}"#)],
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/prompt 失败：{e}"));
    assert_eq!(outcome.stop_reason, "end_turn");
    assert_eq!(
        outcome.extra.get("x_approved_option").map(|v| v.get()),
        Some(r#""allow_once""#)
    );

    let u1 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("应收到第 1 条 update"));
    let u2 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("应收到第 2 条 update"));
    assert!(u1.update.get().contains("part-1"));
    assert!(u2.update.get().contains("part-2"));

    let perms = captured_perms.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(perms.len(), 1);
    assert_eq!(perms[0].params.options.len(), 2);
    assert!(perms[0].params.tool_call.get().contains("write_file"));
    assert!(perms[0].params.extra.contains_key("x_perm_context"));
    drop(perms);

    verify_resume_load_and_cancel(&rt, &conn, &created.session_id, &cwd_str);

    rt.block_on(conn.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    let _ = fs::remove_dir_all(&root);
}

fn verify_resume_load_and_cancel(
    rt: &tokio::runtime::Runtime,
    conn: &auriga_harness_driver::AcpConnection,
    session_id: &str,
    cwd_str: &str,
) {
    let mut resume_extra = BTreeMap::new();
    resume_extra.insert("x_resume_tag".to_owned(), raw(r#""resumed-ok""#));
    let resumed = rt
        .block_on(conn.session_resume(&SessionResumeParams {
            session_id: session_id.to_owned(),
            cwd: cwd_str.to_owned(),
            extra: resume_extra,
        }))
        .unwrap_or_else(|e| panic!("session/resume 正向恢复失败：{e}"));
    assert_eq!(
        resumed.extra.get("x_resume_tag").map(|v| v.get()),
        Some(r#""resumed-ok""#)
    );

    let loaded = rt
        .block_on(conn.session_load(&SessionLoadParams {
            session_id: session_id.to_owned(),
            cwd: cwd_str.to_owned(),
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/load 正向加载失败：{e}"));
    assert_eq!(loaded.session_id.as_deref(), Some(session_id));

    let outcome2 = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: session_id.to_owned(),
            prompt: vec![raw(r#"{"type":"text","text":"after resume"}"#)],
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("恢复后继续 prompt 失败：{e}"));
    assert_eq!(outcome2.stop_reason, "end_turn");

    let sid_for_cancel = session_id.to_owned();
    let cancelled = rt.block_on(async {
        let cancel_params = SessionPromptParams {
            session_id: sid_for_cancel.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"WAIT_FOR_CANCEL"}"#)],
            extra: BTreeMap::new(),
        };
        let prompt_fut = conn.session_prompt(&cancel_params);
        let cancel_fut = async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            conn.session_cancel(&SessionCancelParams {
                session_id: sid_for_cancel,
                extra: BTreeMap::new(),
            })
        };
        let (p_res, c_res) = tokio::join!(prompt_fut, cancel_fut);
        c_res.unwrap_or_else(|e| panic!("发送取消通知失败：{e}"));
        p_res.unwrap_or_else(|e| panic!("等待取消终态失败：{e}"))
    });
    assert_eq!(cancelled.stop_reason, "cancelled");
}

fn test_acp_005_unsupported_and_timeouts() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();

    let (conn, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("missing_capability", None)),
        ))
        .unwrap_or_else(|e| panic!("连接失败：{e}"));
    let err = rt
        .block_on(conn.session_resume(&SessionResumeParams {
            session_id: "s1".to_owned(),
            cwd: "/tmp".to_owned(),
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("不支持的方法必须返回 CapabilityUnsupported"));
    assert!(
        matches!(err, AcpDriverError::CapabilityUnsupported { .. }),
        "实际返回：{err:?}"
    );

    let closed_err = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: "s1".to_owned(),
            prompt: vec![raw(
                r#"{"type":"text","text":"DROP_TRANSPORT_IMMEDIATELY"}"#,
            )],
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("子进程崩溃断开时在途请求必须返回 TransportClosed"));
    assert!(
        matches!(closed_err, AcpDriverError::TransportClosed { .. }),
        "实际返回：{closed_err:?}"
    );
    rt.block_on(conn.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));

    let mut cfg = AcpLaunchConfig::new(mock_spec("hang_request", None));
    cfg.request_timeout = Duration::from_millis(150);
    let err_timeout = rt
        .block_on(connect_acp(Arc::clone(&registry), cfg))
        .err()
        .unwrap_or_else(|| panic!("hang_request 必须超时返回"));
    assert!(
        matches!(err_timeout, AcpDriverError::Timeout { .. }),
        "实际返回：{err_timeout:?}"
    );
}

fn test_acp_006_raw_extensions_bignum_and_redaction() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let (conn, mut update_rx) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v2_full", None)),
        ))
        .unwrap_or_else(|e| panic!("连接失败：{e}"));

    let mut extra = BTreeMap::new();
    extra.insert("x_vendor_meta".to_owned(), raw(r#"{"nested":true}"#));
    extra.insert("x_big_int".to_owned(), raw("900719925474099312345"));

    let created = rt
        .block_on(conn.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra,
        }))
        .unwrap_or_else(|e| panic!("session/new 失败：{e}"));
    assert_eq!(
        created.extra.get("x_big_int").map(|v| v.get()),
        Some("900719925474099312345"),
        "超 2^53 大整数字面量必须 100% 原样词法保真"
    );
    assert_eq!(
        created.extra.get("x_vendor_meta").map(|v| v.get()),
        Some(r#"{"nested":true}"#)
    );

    let err = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: created.session_id.clone(),
            prompt: vec![raw(
                r#"{"type":"text","text":"TRIGGER_CRASH_WITH_SECRET_PROMPT_DO_NOT_LEAK"}"#,
            )],
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("应返回对端业务错误"));
    let disp = err.to_string();
    let dbg = format!("{err:?}");
    assert!(!disp.contains("TRIGGER_CRASH_WITH_SECRET_PROMPT_DO_NOT_LEAK"));
    assert!(!dbg.contains("TRIGGER_CRASH_WITH_SECRET_PROMPT_DO_NOT_LEAK"));
    assert!(!disp.contains('\n') && !disp.contains('\t'));

    let _ = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: created.session_id,
            prompt: vec![raw(r#"{"type":"text","text":"ok"}"#)],
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("{e}"));
    let upd1 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("缺少 update"));
    assert_eq!(
        upd1.extra.get("x_seq").map(|v| v.get()),
        Some("900719925474099312345")
    );

    rt.block_on(conn.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
}

fn test_acp_007_agent_info_and_multi_session_routing() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    verify_acp_007_agent_info(&rt, &registry);
    verify_acp_007_multi_session_tree(&rt, &registry);
}

fn verify_acp_007_agent_info(rt: &tokio::runtime::Runtime, registry: &Arc<ManagedProcessRegistry>) {
    let (conn_v2, _) = rt
        .block_on(connect_acp(
            Arc::clone(registry),
            AcpLaunchConfig::new(mock_spec("v2_agent_info", None)),
        ))
        .unwrap_or_else(|e| panic!("v2_agent_info 连接失败：{e}"));
    let info = conn_v2.negotiated_info();
    assert_eq!(info.protocol_generation, AcpProtocolGeneration::V2);
    assert!(info.supports_load_session);
    assert!(info.supports_resume_session);
    let agent = info
        .agent_info
        .as_ref()
        .unwrap_or_else(|| panic!("应保留 agentInfo"));
    assert_eq!(agent.name.as_deref(), Some("codex-acp"));
    assert_eq!(agent.title.as_deref(), Some("Codex ACP"));
    assert_eq!(agent.version.as_deref(), Some("1.2.3"));
    assert_eq!(
        agent.extra.get("xVendorTier").map(|v| v.get()),
        Some(r#""plus""#)
    );
    rt.block_on(conn_v2.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));

    let (conn_no_ver, _) = rt
        .block_on(connect_acp(
            Arc::clone(registry),
            AcpLaunchConfig::new(mock_spec("v2_agent_info_no_ver", None)),
        ))
        .unwrap_or_else(|e| panic!("缺少可选 version 字段不得拒绝握手：{e}"));
    let info_no_ver = conn_no_ver.negotiated_info();
    assert_eq!(
        info_no_ver
            .agent_info
            .as_ref()
            .and_then(|a| a.name.as_deref()),
        Some("pi-acp-adapter")
    );
    assert_eq!(
        info_no_ver
            .agent_info
            .as_ref()
            .and_then(|a| a.version.as_deref()),
        None
    );
    assert!(!info_no_ver.supports_load_session);
    rt.block_on(conn_no_ver.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
}

fn verify_acp_007_multi_session_tree(
    rt: &tokio::runtime::Runtime,
    registry: &Arc<ManagedProcessRegistry>,
) {
    let seen_perms: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen_perms);
    let mut cfg = AcpLaunchConfig::new(mock_spec("multi_session_tree", None));
    cfg.permission_handler = Some(Arc::new(move |req| {
        let seen = Arc::clone(&seen_clone);
        Box::pin(async move {
            let sid = req.params.session_id.clone();
            let opt = if sid == "sub-native-1" {
                assert!(req.params.extra.contains_key("x_sub_meta"));
                "allow_sub"
            } else {
                "allow_root"
            };
            if let Ok(mut g) = seen.lock() {
                g.push((sid, format!("{:?}", req.request_id)));
            }
            AcpPermissionDecision {
                outcome: PermissionDecisionOutcome::Selected {
                    option_id: raw(&format!(r#""{opt}""#)),
                },
                extra: BTreeMap::new(),
            }
        })
    }));
    let (conn_multi, mut update_rx) = rt
        .block_on(connect_acp(Arc::clone(registry), cfg))
        .unwrap_or_else(|e| panic!("multi_session_tree 连接失败：{e}"));
    let created = rt
        .block_on(conn_multi.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("{e}"));
    let outcome = rt
        .block_on(conn_multi.session_prompt(&SessionPromptParams {
            session_id: created.session_id.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"run tree"}"#)],
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(outcome.stop_reason, "end_turn");
    let raw_choices = outcome
        .extra
        .get("x_perm_choices")
        .unwrap_or_else(|| panic!("missing x_perm_choices in outcome.extra"))
        .get();
    let mut choices: Vec<String> =
        serde_json::from_str(raw_choices).unwrap_or_else(|e| panic!("bad x_perm_choices: {e}"));
    choices.sort();
    assert_eq!(
        choices,
        vec![
            "perm-root-1:allow_root".to_owned(),
            "perm-sub-1:allow_sub".to_owned(),
        ]
    );
    let u1 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("missing u1"));
    let u2 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("missing u2"));
    let mut got_sids = vec![u1.session_id, u2.session_id];
    got_sids.sort();
    let mut expected_sids = vec![created.session_id, "sub-native-1".to_owned()];
    expected_sids.sort();
    assert_eq!(got_sids, expected_sids);
    let guard = seen_perms.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(guard.len(), 2);
    drop(guard);
    rt.block_on(conn_multi.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
}

fn test_acp_008_pi_acp_compat_and_non_acp_reap() {
    let rt = build_rt();
    let root = unique_temp_dir("acp008");
    assert!(fs::create_dir_all(&root).is_ok());
    let registry = ManagedProcessRegistry::new();

    // 1. Pi 外部标准 ACP 无版本绑定接入与未声明委托 (-32601) 隔离不影响后续会话输出。
    let (conn_pi, mut update_rx) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("pi_acp_compat", None)),
        ))
        .unwrap_or_else(|e| panic!("Pi ACP 接入失败：{e}"));
    let info = conn_pi.negotiated_info();
    assert_eq!(info.protocol_generation, AcpProtocolGeneration::V1);
    assert_eq!(
        info.agent_info.as_ref().and_then(|a| a.version.as_deref()),
        Some("0.99.0-custom")
    );
    let created = rt
        .block_on(conn_pi.session_new(&SessionNewParams {
            cwd: root.to_string_lossy().into_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("{e}"));
    let outcome = rt
        .block_on(conn_pi.session_prompt(&SessionPromptParams {
            session_id: created.session_id.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"hello pi"}"#)],
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("未声明委托被拒绝后会话必须继续成功：{e}"));
    assert_eq!(outcome.stop_reason, "end_turn");
    assert_eq!(
        outcome.extra.get("x_fs_code").map(|v| v.get()),
        Some("-32601")
    );
    assert_eq!(
        outcome.extra.get("x_term_code").map(|v| v.get()),
        Some("-32601")
    );
    let upd = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("missing pi update"));
    assert!(upd.update.get().contains("pi-ok:-32601:-32601"));
    rt.block_on(conn_pi.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));

    // 2. 非 ACP / Pi RPC 风格输出进程在建连阶段快败并确定性回收含派生孙进程的整树。
    let pid_file = root.join("non_acp_pids.txt");
    let mut cfg = AcpLaunchConfig::new(mock_spec("non_acp_with_grandchild", Some(&pid_file)));
    cfg.request_timeout = Duration::from_millis(250);
    let err = rt
        .block_on(connect_acp(Arc::clone(&registry), cfg))
        .err()
        .unwrap_or_else(|| panic!("非 ACP 输出进程必须拒绝建连"));
    assert!(
        matches!(
            err,
            AcpDriverError::Timeout { .. }
                | AcpDriverError::TransportClosed { .. }
                | AcpDriverError::ProtocolIncompatible { .. }
        ),
        "预期建连错误，实际：{err:?}"
    );

    let raw_pids = fs::read_to_string(&pid_file)
        .unwrap_or_else(|e| panic!("未记录派生进程 PID 文件 {}：{e}", pid_file.display()));
    let nums: Vec<u32> = raw_pids
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .collect();
    assert_eq!(nums.len(), 2, "必须采集到非 ACP 主/孙进程两个 PID");
    std::thread::sleep(Duration::from_millis(100));
    for pid in nums {
        assert!(!registry.is_pid_managed(pid), "PID {pid} 不应仍在管理表");
        assert!(
            !is_os_pid_alive(pid),
            "非 ACP 派生进程 PID {pid} 必须已被回收"
        );
    }
    let _ = fs::remove_dir_all(&root);
}

fn verify_acp_010_list_and_delete(
    rt: &tokio::runtime::Runtime,
    registry: &Arc<ManagedProcessRegistry>,
) {
    let (conn_ok, _rx_ok) = rt
        .block_on(connect_acp(
            Arc::clone(registry),
            AcpLaunchConfig::new(mock_spec("ext_list_delete_ok", None)),
        ))
        .unwrap_or_else(|e| panic!("ext_list_delete_ok 建连失败：{e}"));
    let pid_ok = conn_ok.pid().unwrap_or(0);
    assert!(pid_ok > 0);

    let page1 = rt
        .block_on(conn_ok.session_list(&SessionListParams {
            cwd: "/workspace/demo".to_owned(),
            cursor: None,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/list 第一页失败：{e}"));
    assert_eq!(page1.sessions.len(), 1);
    assert_eq!(page1.sessions[0].session_id, "nat-1");
    assert_eq!(
        page1.sessions[0].extra.get("x_item_tag").map(|v| v.get()),
        Some("42")
    );
    assert_eq!(page1.next_cursor.as_deref(), Some("page-2"));
    assert_eq!(
        page1.extra.get("x_big_int").map(|v| v.get()),
        Some("900719925474099312345")
    );
    assert_eq!(
        page1.extra.get("x_vendor_list").map(|v| v.get()),
        Some(r#"{"tag":7}"#)
    );

    let page2 = rt
        .block_on(conn_ok.session_list(&SessionListParams {
            cwd: "/workspace/demo".to_owned(),
            cursor: page1.next_cursor,
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/list 第二页失败：{e}"));
    assert_eq!(page2.sessions.len(), 1);
    assert_eq!(page2.sessions[0].session_id, "nat-2");
    assert!(page2.next_cursor.is_none());

    let del_yes = rt
        .block_on(conn_ok.session_delete(&SessionDeleteParams {
            session_id: "nat-1".to_owned(),
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/delete 失败：{e}"));
    assert_eq!(del_yes.deleted, Some(true));
    assert_eq!(
        del_yes.extra.get("x_delete_big").map(|v| v.get()),
        Some("900719925474099312345")
    );

    let del_omit = rt
        .block_on(conn_ok.session_delete(&SessionDeleteParams {
            session_id: "nat-omit-deleted".to_owned(),
            extra: BTreeMap::new(),
        }))
        .unwrap_or_else(|e| panic!("session/delete 省略 deleted 应兼容：{e}"));
    assert_eq!(del_omit.deleted, None);
    assert_eq!(
        del_omit.extra.get("x_delete_tag").map(|v| v.get()),
        Some(r#""ok""#)
    );

    rt.block_on(conn_ok.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(!is_os_pid_alive(pid_ok));
}

fn verify_acp_010_unsupported_and_timeout(
    rt: &tokio::runtime::Runtime,
    registry: &Arc<ManagedProcessRegistry>,
) {
    let (conn_unsup, _rx_unsup) = rt
        .block_on(connect_acp(
            Arc::clone(registry),
            AcpLaunchConfig::new(mock_spec("v2_agent_info", None)),
        ))
        .unwrap_or_else(|e| panic!("{e}"));
    let pid_unsup = conn_unsup.pid().unwrap_or(0);
    let list_err = rt
        .block_on(conn_unsup.session_list(&SessionListParams {
            cwd: "/workspace/demo".to_owned(),
            cursor: None,
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("-32601 session/list 必须报错"));
    assert!(matches!(
        list_err,
        AcpDriverError::CapabilityUnsupported { .. }
    ));
    let del_err = rt
        .block_on(conn_unsup.session_delete(&SessionDeleteParams {
            session_id: "nat-1".to_owned(),
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("-32601 session/delete 必须报错"));
    assert!(matches!(
        del_err,
        AcpDriverError::CapabilityUnsupported { .. }
    ));
    rt.block_on(conn_unsup.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(!is_os_pid_alive(pid_unsup));

    let mut hang_cfg = AcpLaunchConfig::new(mock_spec("hang_list_delete", None));
    hang_cfg.request_timeout = Duration::from_millis(150);
    let (conn_hang, _rx_hang) = rt
        .block_on(connect_acp(Arc::clone(registry), hang_cfg))
        .unwrap_or_else(|e| panic!("{e}"));
    let pid_hang = conn_hang.pid().unwrap_or(0);
    let timeout_err = rt
        .block_on(conn_hang.session_list(&SessionListParams {
            cwd: "/workspace/demo".to_owned(),
            cursor: None,
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("挂起必须超时"));
    assert!(matches!(
        timeout_err,
        AcpDriverError::Timeout {
            operation: "session/list"
        }
    ));
    rt.block_on(conn_hang.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(!is_os_pid_alive(pid_hang));
}

fn test_acp_010_session_list_delete_and_unsupported() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    verify_acp_010_list_and_delete(&rt, &registry);
    verify_acp_010_unsupported_and_timeout(&rt, &registry);
}
