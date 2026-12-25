//! `auriga-harness-protocol` 标准 ACP（v1/v2）集成验收测试（含纯净 stdio 确定性模拟子进程桩）。
//!
//! 当环境变量 `AURIGA_TEST_ACP_MOCK_MODE` 存在时，本可执行文件立即作为确定性模拟 ACP Harness 运行
//! （输出纯净 JSON-RPC 2.0 行协议，无测试框架标准输出污染）；否则顺序运行全部 `ACP-001`~`ACP-011` 用例。

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_harness_protocol::{
    AcpDriverError, AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest,
    AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration, DriverErrorHint, JsonRpcId,
    MAX_ACP_LINE_BYTES, PermissionCallback, PermissionDecisionOutcome, SessionCancelParams,
    SessionDeleteParams, SessionListParams, SessionLoadParams, SessionNewParams,
    SessionPromptParams, SessionResumeParams, connect_acp,
};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

const MOCK_MODE_ENV: &str = "AURIGA_TEST_ACP_MOCK_MODE";
const MOCK_OUT_ENV: &str = "AURIGA_TEST_ACP_MOCK_OUT";

#[path = "acp_driver_integration/budget.rs"]
mod budget;

fn main() {
    if let Ok(mode) = env::var(MOCK_MODE_ENV) {
        run_mock_acp_harness(&mode);
        return;
    }

    let tests: &[(&str, fn())] = &[
        ("NDC-001_acp_complete_prompt_frames", budget::run),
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
            "ACP-009_reverse_permission_cancel",
            test_reverse_permission_cancel,
        ),
        ("ACP-010_fatal_transport", test_fatal_transport),
        (
            "ACP-011_pending_permission_shutdown",
            test_pending_permission_shutdown,
        ),
        (
            "ACP-021_session_list_delete_raw_extensions_and_32601",
            test_acp_021_session_list_delete_and_unsupported,
        ),
        (
            "ACP-022_023_025_wp1_timeout_split_permissions_and_prompt_caps",
            test_wp1_timeout_split_permissions_and_prompt_caps,
        ),
        (
            "ACP-031_driver_risk_signal_stderr_drain_and_redaction",
            test_driver_risk_signal_stderr_drain_and_redaction,
        ),
    ];

    let filter = env::args().nth(1);
    let mut executed = 0;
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
    assert!(executed > 0, "no matching ACP driver integration cases");
    eprintln!("acp_driver_integration: {executed} tests passed");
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
        "ndc1" | "ndc2" => budget::serve(mode, &mut reader, &mut stdout),
        "hang_with_grandchild" => mock_hang_with_grandchild(&mut reader, &mut stdout),
        "non_acp_with_grandchild" => mock_non_acp_with_grandchild(&mut stdout),
        "oversized_line" => mock_oversized_line(&mut reader, &mut stdout),
        "stderr_tos_exit" => mock_stderr_tos_exit(&mut reader, &mut stdout),
        "rpc_quota_secret" => mock_rpc_quota_secret(&mut reader, &mut stdout),
        _ => mock_standard_loop(mode, &mut reader, &mut stdout),
    }
}

fn mock_stderr_tos_exit(reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut line = String::new();
    if reader.read_line(&mut line).is_ok()
        && let Ok(val) = serde_json::from_str::<Value>(&line)
    {
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": val["id"],
            "result": { "protocolVersion": 2, "info": { "name": "agy-mock", "version": "2.0" } }
        });
        write_rpc(stdout, &resp);
    }
    line.clear();
    if reader.read_line(&mut line).is_ok() {
        let mut stderr = std::io::stderr();
        let _ = writeln!(
            stderr,
            "403 Terms of Service restricted SYNTHETIC_SECRET_STDERR_NO_PREFIX"
        );
        let _ = stderr.flush();
    }
}

fn mock_rpc_quota_secret(reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok() {
        if line.is_empty() {
            break;
        }
        if let Ok(val) = serde_json::from_str::<Value>(&line) {
            let method = val["method"].as_str().unwrap_or("");
            if method == "initialize" {
                write_rpc(
                    stdout,
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": val["id"],
                        "result": { "protocolVersion": 2, "info": { "name": "agy-mock", "version": "2.0" } }
                    }),
                );
            } else {
                write_rpc(
                    stdout,
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": val["id"],
                        "error": {
                            "code": 429,
                            "message": "Quota exhausted SYNTHETIC_SECRET_RPC_NO_PREFIX"
                        }
                    }),
                );
            }
        }
        line.clear();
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
                "result": { "protocolVersion": 2, "info": { "name": "strict-mock", "version": "1" } }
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
            "result": { "protocolVersion": 2, "info": { "name": "strict-mock", "version": "1" } }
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
                for _ in 0..=MAX_ACP_LINE_BYTES / block.len() {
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
    let mut initialized = false;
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
        if method == "initialize" {
            assert!(!initialized, "unexpected second initialize");
            initialized = true;
        }

        match method {
            "initialize" => mock_handle_initialize(mode, trimmed, &msg, id.as_ref(), stdout),
            "session/new" => {
                if mode == "hang_session_rpc" {
                    std::thread::sleep(Duration::from_secs(10));
                    return;
                }
                assert!(msg["params"]["cwd"].as_str().is_some());
                if mock_uses_v1(mode) {
                    assert_eq!(msg["params"]["mcpServers"], serde_json::json!([]));
                } else {
                    assert!(msg["params"].get("mcpServers").is_none());
                }
                mock_handle_session_new(trimmed, &msg, &active_session, id.as_ref(), stdout);
            }
            "session/resume" | "session/load" => {
                if mode == "hang_session_resume" {
                    std::thread::sleep(Duration::from_secs(10));
                    return;
                }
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
                if env::var_os("AURIGA_TEST_ACP_CHECK_BLOCKS").is_some()
                    && !trimmed.contains("TRIGGER_CRASH_WITH_SECRET")
                {
                    let expected = r#""prompt":[{"type":"text","text":" hdz输入\n "},{"type":"hdzblock", "seq":900719925474099312345}],"hdzextension":{ "hdzkey" : true }"#;
                    assert!(trimmed.contains(expected), "structured input bytes changed");
                }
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
            "" if matches!(mode, "reverse_cancel" | "permission_shutdown") => {
                panic!("unexpected permission reply")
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
        let _ = fs::write(
            &out_path,
            format!(
                "REQ={trimmed}\nKEYS={}\nPID={}",
                keys.join(","),
                std::process::id()
            ),
        );
    }
    let req_ver = msg["params"]["protocolVersion"].as_u64().unwrap_or(0);
    assert_eq!(req_ver, 2);
    let params = &msg["params"];
    assert_eq!(params["info"]["name"], "auriga-harness-driver");
    assert_eq!(params["info"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(params.get("clientInfo").is_none());
    assert!(params.get("clientCapabilities").is_none());
    assert!(params.get("capabilities").is_none());
    let reply_ver = match mode {
        "unsupported_version" => 99,
        _ if mock_uses_v1(mode) => 1,
        _ => 2,
    };
    if let Some(id) = id {
        if mode == "reject_initialize" {
            write_rpc(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32602, "message": "Rejected initialize" }
                }),
            );
            return;
        }

        let info = r#"{"name":"strict-mock","version":"1","x_large":900719925474099312345}"#;
        let result = mock_initialize_result_json(mode, info, reply_ver);
        writeln!(stdout, r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#)
            .expect("write initialize response");
        stdout.flush().expect("flush initialize response");
    }
}

fn mock_initialize_result_json(mode: &str, info: &str, reply_ver: u64) -> String {
    match mode {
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
        })
        .to_string(),
        "v2_agent_info_no_ver" => serde_json::json!({
            "protocolVersion": 2,
            "agentInfo": {
                "name": "pi-acp-adapter",
                "title": "Pi ACP"
            },
            "agentCapabilities": { "loadSession": false }
        })
        .to_string(),
        "pi_acp_compat" => serde_json::json!({
            "protocolVersion": 1,
            "agentInfo": {
                "name": "pi-acp",
                "title": "Pi External ACP",
                "version": "0.99.0-custom"
            },
            "agentCapabilities": { "loadSession": true }
        })
        .to_string(),
        "v1_long_turn" => {
            let capabilities = r#"{"loadSession":true,"promptCapabilities":{"image":true,"embeddedContext":false,"resourceLink":true}}"#;
            format!(
                r#"{{"protocolVersion":1,"agentInfo":{info},"agentCapabilities":{capabilities}}}"#
            )
        }
        _ if reply_ver == 1 => {
            let capabilities = match mode {
                "v1_load_only" => r#"{"loadSession":true}"#,
                "v1_no_capability" => "{}",
                _ => r#"{"loadSession":true,"sessionCapabilities":{"resume":{}}}"#,
            };
            format!(
                r#"{{"protocolVersion":1,"agentInfo":{info},"agentCapabilities":{capabilities},"x_trace":900719925474099312345}}"#
            )
        }
        "v2_prompt_caps" => serde_json::json!({
            "protocolVersion": 2,
            "info": { "name": "strict-mock", "version": "1" },
            "capabilities": {
                "session": {},
                "promptCapabilities": {
                    "image": true,
                    "embeddedContext": true,
                    "resourceLink": false
                }
            }
        })
        .to_string(),
        _ if reply_ver == 2 => format!(
            r#"{{"protocolVersion":2,"info":{info},"capabilities":{{"session":{{}},"x_large":900719925474099312345}},"x_trace":900719925474099312345}}"#
        ),
        _ => format!(r#"{{"protocolVersion":{reply_ver}}}"#),
    }
}

fn mock_uses_v1(mode: &str) -> bool {
    mode.starts_with("v1_") || mode == "pi_acp_compat"
}

fn write_rpc(stdout: &mut impl Write, message: &Value) {
    writeln!(stdout, "{message}").expect("write mock message");
    stdout.flush().expect("flush mock message");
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
    assert_ne!(
        mode, "v1_no_capability",
        "unsupported v1 method reached the wire"
    );
    if mock_uses_v1(mode) {
        assert_eq!(msg["params"]["mcpServers"], serde_json::json!([]));
        assert!(msg["params"]["cwd"].as_str().is_some());
        assert!(msg["params"]["sessionId"].as_str().is_some());
        assert!(mode != "v1_load_only" || method == "session/load");
    }
    if mode == "missing_capability" || mode == "v1_missing_load" {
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
    let result = if mode == "v1_fallback" && method == "session/resume" {
        serde_json::json!({ "x_resume_tag": extra_echo })
    } else {
        serde_json::json!({ "sessionId": active_session, "x_resume_tag": extra_echo })
    };
    let resp = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    });
    let _ = writeln!(stdout, "{resp}");
    let _ = stdout.flush();
}

fn mock_pending_permission(session_id: &Value, id: Option<&Value>, stdout: &mut impl Write) {
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "session/request_permission",
            "params": { "sessionId": session_id, "title": "Pending permission", "options": [] }
        }),
    );
}

fn mock_prompt_failure(stdout: &mut impl Write, id: Option<&Value>, prompt_text: &str) {
    let mut stderr = std::io::stderr();
    let _ = writeln!(stderr, "fatal\nerror\tcode=500 {prompt_text}");
    let _ = stderr.flush();
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": format!("internal\nexecution\tfailed: {prompt_text}") }
        }),
    );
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
        mock_prompt_failure(stdout, id, prompt_text);
        return;
    }
    if prompt_text.contains("DROP_TRANSPORT_IMMEDIATELY") {
        std::process::exit(2);
    }
    if prompt_text == "WAIT_FOR_CANCEL" {
        mock_prompt_cancel(&msg["params"]["sessionId"], id, reader, stdout);
        return;
    }
    if mode == "reverse_cancel" {
        mock_reverse_cancel(msg, id, reader, stdout);
        return;
    }
    if mode == "permission_shutdown" {
        mock_pending_permission(&msg["params"]["sessionId"], id, stdout);
        return;
    }
    if mode.starts_with("fatal_") {
        mock_fatal_transport(mode, id, stdout);
        return;
    }
    if mode == "hang_request" {
        std::thread::sleep(Duration::from_secs(10));
        return;
    }
    if mode == "v1_long_turn" {
        let sid = msg["params"]["sessionId"]
            .as_str()
            .unwrap_or(active_session);
        return mock_handle_prompt_v1_long_turn(sid, prompt_text, id, stdout);
    }
    if mode == "permission_watch_count" {
        let sid = msg["params"]["sessionId"]
            .as_str()
            .unwrap_or(active_session);
        return mock_handle_prompt_watch_count(sid, id, reader, stdout);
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
    mock_handle_prompt_default(mode, sid, id, reader, stdout);
}

fn mock_handle_prompt_default(
    mode: &str,
    sid: &str,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    let update_message_id = if mock_uses_v1(mode) {
        ""
    } else {
        r#", "messageId":"assistant-1""#
    };
    let upd1 = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"part-1"}}{update_message_id}}},"x_seq":900719925474099312345}}}}"#
    );
    let upd2 = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"part-2"}}{update_message_id}}}}}}}"#
    );
    let _ = writeln!(stdout, "{upd1}");
    let _ = writeln!(stdout, "{upd2}");
    let _ = stdout.flush();

    let mut permission = serde_json::json!({
        "sessionId": sid,
        "options": [
            { "optionId": "allow_once", "kind": "allow_once", "name": "Allow Once" },
            { "optionId": "reject", "kind": "reject_once", "name": "Reject" }
        ],
        "x_perm_context": { "risk": "low" }
    });
    let tool =
        serde_json::json!({ "toolCallId": "tc-99", "title": "Write file", "name": "write_file" });
    if mock_uses_v1(mode) {
        permission["toolCall"] = tool;
    } else {
        permission["title"] = serde_json::json!("Allow file edit?");
        permission["subject"] =
            serde_json::json!({"type": "tool_call", "toolCall": tool, "x_subject": true});
    }
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": "perm-99", "method": "session/request_permission", "params": permission
        }),
    );
    let mut perm_reply = String::new();
    if reader.read_line(&mut perm_reply).unwrap_or(0) > 0 {
        let reply_val: Value = serde_json::from_str(perm_reply.trim()).unwrap_or_default();
        let chosen = reply_val["result"]["outcome"]["optionId"]
            .as_str()
            .unwrap_or("none");
        assert_eq!(reply_val["id"], "perm-99");
        let result = if mock_uses_v1(mode) {
            serde_json::json!({ "stopReason": "end_turn", "x_approved_option": chosen })
        } else {
            serde_json::json!({ "messageId": "user-1", "x_approved_option": chosen })
        };
        write_rpc(
            stdout,
            &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        );
    }
}

fn mock_prompt_cancel(
    session_id: &Value,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    let mut cancel_line = String::new();
    reader
        .read_line(&mut cancel_line)
        .expect("read session/cancel");
    let cancel: Value = serde_json::from_str(&cancel_line).expect("valid cancel request");
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(&cancel["params"]["sessionId"], session_id);
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": id, "result": { "stopReason": "cancelled" }
        }),
    );
}

fn mock_reverse_cancel(
    prompt: &Value,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    write_rpc(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "method": "_demo/notify", "params": [1] }),
    );
    let sid = &prompt["params"]["sessionId"];
    writeln!(stdout, r#"{{"jsonrpc":"2.0","id":"42","method":"session/request_permission","params":{{"sessionId":{sid},"title":"Edit file?","subject":{{"type":"tool_call","toolCall":{{"toolCallId":"tc-42","x_large":900719925474099312345}}}},"options":[{{"optionId":"\u0061llow","name":"Allow","kind":"allow_once"}}]}}}}"#).expect("write first permission request");
    stdout.flush().expect("flush first permission request");
    let mut started = String::new();
    assert!(
        reader
            .read_line(&mut started)
            .expect("read callback barrier")
            > 0
    );
    let started: Value = serde_json::from_str(&started).expect("valid callback barrier");
    assert_eq!(started["method"], "session/cancel");
    assert_eq!(&started["params"]["sessionId"], sid);
    write_rpc(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "id": -7, "method": "_demo/request" }),
    );
    writeln!(stdout, r#"{{"jsonrpc":"2.0","id":42,"method":"session/request_permission","params":{{"sessionId":{sid},"title":"Allow conversation?","subject":null,"options":[{{"optionId":"\u0061llow","name":"Allow","kind":"allow_once"}}]}}}}"#).expect("write second permission request");
    for request_id in ["unknown", "42", "42"] {
        write_rpc(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0", "method": "$/cancel_request", "params": { "requestId": request_id }
            }),
        );
    }

    let mut replies = BTreeMap::new();
    for _ in 0..3 {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).expect("read response") > 0);
        let response: Value = serde_json::from_str(&line).expect("valid response");
        let key = response["id"].to_string();
        if response["id"] == 42 {
            assert!(
                line.contains(r#""optionId":"\u0061llow""#),
                "option ID changed lexically"
            );
        }
        assert!(
            replies.insert(key, response).is_none(),
            "duplicate approval reply"
        );
    }
    assert_eq!(replies["-7"]["error"]["code"], -32601);
    assert_eq!(
        replies["\"42\""]["result"]["outcome"],
        serde_json::json!({ "outcome": "cancelled" })
    );
    assert_eq!(
        replies["42"]["result"]["outcome"],
        serde_json::json!({ "outcome": "selected", "optionId": "allow" })
    );
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "method": "$/cancel_request", "params": { "requestId": 42 }
        }),
    );
    write_rpc(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "user-1" } }),
    );
}

fn mock_fatal_transport(mode: &str, id: Option<&Value>, stdout: &mut impl Write) {
    if mode == "fatal_v1_outcome" {
        write_rpc(
            stdout,
            &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn" } }),
        );
        return;
    }
    if mode != "fatal_pending" {
        write_rpc(
            stdout,
            &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "user-1" } }),
        );
    }
    if mode == "fatal_oversize_after_ack" {
        let block = vec![b'x'; 64 * 1024];
        for _ in 0..=MAX_ACP_LINE_BYTES / block.len() {
            stdout
                .write_all(&block)
                .expect("write oversized line block");
        }
        stdout.flush().expect("flush oversized frame");
    } else {
        write_rpc(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": id, "result": null,
                "error": { "code": -32000, "message": "a second response outcome" }
            }),
        );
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
            "params": { "sessionId": sid, "update": { "sessionUpdate": "agent_message_chunk", "messageId": "root-1", "content": { "type": "text", "text": "root-step" } } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0", "id": "perm-sub-early", "method": "session/request_permission",
            "params": { "sessionId": sub_sid, "title": "Unbound child", "options": [] }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": sub_sid, "update": { "sessionUpdate": "agent_message_chunk", "messageId": "sub-1", "content": { "type": "text", "text": "sub-step" } } }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": "perm-root-1",
            "method": "session/request_permission",
            "params": {
                "sessionId": sid,
                "title": "Approve root operation",
                "subject": { "type": "tool_call", "toolCall": { "toolCallId": "tc-root", "title": "root_op" } },
                "options": [{ "optionId": "allow_root", "kind": "allow_once", "name": "Allow Root" }]
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": "perm-sub-1",
            "method": "session/request_permission",
            "params": {
                "sessionId": sub_sid,
                "title": "Approve child operation",
                "subject": { "type": "tool_call", "toolCall": { "toolCallId": "tc-sub", "title": "sub_op" } },
                "options": [{ "optionId": "allow_sub", "kind": "allow_once", "name": "Allow Sub" }],
                "x_sub_meta": "keep-raw"
            }
        }),
    ] {
        let _ = writeln!(stdout, "{payload}");
        let _ = stdout.flush();
    }
    let mut choices = Vec::new();
    for _ in 0..3 {
        let mut reply_line = String::new();
        assert!(
            reader
                .read_line(&mut reply_line)
                .expect("read approval response")
                > 0
        );
        let reply: Value = serde_json::from_str(&reply_line).expect("valid approval response");
        let rid = reply["id"].as_str().expect("approval response id");
        let outcome = &reply["result"]["outcome"];
        if rid == "perm-sub-early" {
            assert_eq!(outcome["outcome"], "cancelled");
        } else {
            let opt = outcome["optionId"].as_str().expect("approval option");
            choices.push(format!("{rid}:{opt}"));
        }
    }
    let resp = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "messageId": "user-1", "x_perm_choices": choices }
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
    let result = c2.initialize_result();
    assert_eq!(result.protocol_version, 2);
    assert!(
        result
            .agent_info
            .as_ref()
            .is_some_and(|raw| raw.get().contains("900719925474099312345")),
        "握手代理信息丢失大整数"
    );
    assert!(
        result
            .agent_capabilities
            .as_ref()
            .is_some_and(|raw| raw.get().contains("900719925474099312345")),
        "握手能力丢失大整数"
    );
    let info = c2.negotiated_info();
    assert!(info.supports_resume_session);
    assert!(!info.supports_load_session);
    assert!(!info.supports_list_sessions);
    assert!(c2.is_alive());
    assert!(
        info.agent_info.expect("v2 implementation info").extra["x_large"].get()
            == "900719925474099312345",
        "代理信息扩展异常"
    );
    assert!(
        result.extra["x_trace"].get() == "900719925474099312345",
        "第二版握手扩展异常"
    );
    rt.block_on(c2.shutdown()).unwrap_or_else(|e| panic!("{e}"));
    assert!(!c2.is_alive());

    let (c1, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v1_fallback", None)),
        ))
        .unwrap_or_else(|e| panic!("v1 回退握手失败：{e}"));
    assert!(c1.is_alive());
    assert_eq!(c1.protocol_generation(), AcpProtocolGeneration::V1);
    let result = c1.initialize_result();
    assert_eq!(result.protocol_version, 1);
    assert!(
        result
            .agent_info
            .as_ref()
            .is_some_and(|raw| raw.get().contains("strict-mock"))
    );
    assert!(
        result
            .agent_capabilities
            .as_ref()
            .is_some_and(|raw| raw.get().contains("loadSession"))
    );
    assert!(
        result.extra["x_trace"].get() == "900719925474099312345",
        "第一版握手扩展异常"
    );
    rt.block_on(c1.shutdown()).unwrap_or_else(|e| panic!("{e}"));
    assert!(!c1.is_alive());

    let root = unique_temp_dir("acp002");
    assert!(fs::create_dir_all(&root).is_ok());
    let inspect = root.join("inspect.txt");
    for mode in ["unsupported_version", "reject_initialize"] {
        let err = rt
            .block_on(connect_acp(
                Arc::clone(&registry),
                AcpLaunchConfig::new(mock_spec(mode, Some(&inspect))),
            ))
            .err()
            .expect("incompatible or refused initialize must fail");
        assert!(
            matches!(err, AcpDriverError::ProtocolIncompatible { .. }),
            "{err:?}"
        );
        let evidence = fs::read_to_string(&inspect).expect("mock process identity");
        let pid = evidence
            .lines()
            .find_map(|line| line.strip_prefix("PID="))
            .expect("mock PID")
            .parse::<u32>()
            .expect("numeric mock PID");
        assert!(!registry.is_pid_managed(pid));
        assert!(!is_os_pid_alive(pid));
    }
    let _ = fs::remove_dir_all(root);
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
    let AcpPromptResponse::Inserted(outcome) = outcome else {
        panic!("expected v2 insert response")
    };
    assert_eq!(outcome.message_id, "user-1");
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

    let mut perms = captured_perms.lock().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(perms.len(), 1);
    let request = perms.pop().expect("captured permission request");
    drop(perms);
    assert_permission_payload(&request);
    let committed = rt.block_on(async {
        timeout(Duration::from_secs(3), request.response_committed)
            .await
            .expect("response commit receipt")
            .expect("driver completed the receipt")
    });
    assert!(committed);

    rt.block_on(conn.shutdown()).expect("v2 shutdown");

    verify_v1_session_observer(&rt, &registry, &cwd_str);
    let _ = fs::remove_dir_all(&root);
}

fn verify_v1_session_observer(
    rt: &tokio::runtime::Runtime,
    registry: &Arc<ManagedProcessRegistry>,
    cwd_str: &str,
) {
    for mode in ["v1_fallback", "v1_load_only"] {
        let observed = Arc::new(Mutex::new(Vec::new()));
        let mut config = AcpLaunchConfig::new(mock_spec(mode, None));
        let captured = Arc::clone(&observed);
        config.session_established_observer = Some(Arc::new(move |session_id, generation| {
            captured
                .lock()
                .expect("session observer lock")
                .push((session_id.to_owned(), generation));
        }));
        let (conn, _) = rt
            .block_on(connect_acp(Arc::clone(registry), config))
            .expect("v1 connect");
        let created = rt
            .block_on(conn.session_new(&SessionNewParams {
                cwd: cwd_str.to_owned(),
                mcp_servers: None,
                extra: BTreeMap::new(),
            }))
            .expect("v1 session/new");
        verify_resume_load_and_cancel(
            rt,
            &conn,
            &created.session_id,
            cwd_str,
            mode == "v1_fallback",
        );
        let expected_count = if mode == "v1_fallback" { 3 } else { 2 };
        assert_eq!(
            *observed.lock().expect("session observer lock"),
            vec![(created.session_id, AcpProtocolGeneration::V1); expected_count],
        );
        rt.block_on(conn.shutdown()).expect("v1 shutdown");
    }
}

fn assert_permission_payload(request: &AcpPermissionRequest) {
    let params = &request.params;
    assert_eq!(params.options.len(), 2);
    assert_eq!(params.title.as_deref(), Some("Allow file edit?"));
    assert!(
        params
            .subject
            .as_ref()
            .is_some_and(|subject| subject.get().contains("x_subject"))
    );
    assert!(
        params
            .tool_call()
            .is_some_and(|tool_call| tool_call.get().contains("write_file"))
    );
    assert!(params.extra.contains_key("x_perm_context"));
}

fn verify_resume_load_and_cancel(
    rt: &tokio::runtime::Runtime,
    conn: &auriga_harness_protocol::AcpConnection,
    session_id: &str,
    cwd_str: &str,
    has_resume: bool,
) {
    let mut resume_extra = BTreeMap::new();
    resume_extra.insert("x_resume_tag".to_owned(), raw(r#""resumed-ok""#));
    let resumed = rt.block_on(conn.session_resume(&SessionResumeParams {
        session_id: session_id.to_owned(),
        cwd: cwd_str.to_owned(),
        extra: resume_extra,
    }));
    if has_resume {
        let resumed = resumed.expect("v1 native resume");
        assert_eq!(resumed.session_id, None);
        assert_eq!(
            resumed.extra.get("x_resume_tag").map(|value| value.get()),
            Some(r#""resumed-ok""#)
        );
    } else {
        assert!(matches!(
            resumed,
            Err(AcpDriverError::CapabilityUnsupported { .. })
        ));
    }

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
    assert!(
        matches!(outcome2, AcpPromptResponse::Finished(outcome) if outcome.stop_reason == "end_turn")
    );

    let sid_for_cancel = session_id.to_owned();
    let cancelled = rt.block_on(async {
        let cancel_params = SessionPromptParams {
            session_id: sid_for_cancel.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"WAIT_FOR_CANCEL"}"#)],
            extra: BTreeMap::new(),
        };
        let prompt_fut = conn.submit_prompt(&cancel_params).expect("enqueue prompt");
        conn.session_cancel(&SessionCancelParams {
            session_id: sid_for_cancel,
            extra: BTreeMap::new(),
        })
        .expect("enqueue cancellation before polling the prompt result");
        prompt_fut.await.expect("v1 cancel response")
    });
    assert!(
        matches!(cancelled, AcpPromptResponse::Finished(outcome) if outcome.stop_reason == "cancelled")
    );
}

#[allow(clippy::too_many_lines)]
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

    let (conn, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v1_no_capability", None)),
        ))
        .expect("v1 connect without recovery capabilities");
    assert!(matches!(
        rt.block_on(conn.session_load(&SessionLoadParams {
            session_id: "s1".to_owned(),
            cwd: "/tmp".to_owned(),
            extra: BTreeMap::new(),
        })),
        Err(AcpDriverError::CapabilityUnsupported { .. })
    ));
    rt.block_on(conn.shutdown()).expect("v1 shutdown");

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
    assert!(
        registry.snapshot().drained(),
        "ACP-005/ACP-016 initialize 超时后受管连接与子进程必须回收归零"
    );

    // ACP-005 / ACP-016：声明 loadSession=true 但对端对 session/load 返回 -32601 -> CapabilityUnsupported。
    let (conn_v1_load, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("v1_missing_load", None)),
        ))
        .expect("v1_missing_load connect");
    let load_err = rt
        .block_on(conn_v1_load.session_load(&SessionLoadParams {
            session_id: "s1".to_owned(),
            cwd: "/tmp".to_owned(),
            extra: BTreeMap::new(),
        }))
        .expect_err("declared loadSession with -32601 must return CapabilityUnsupported");
    assert!(
        matches!(load_err, AcpDriverError::CapabilityUnsupported { .. }),
        "实际返回：{load_err:?}"
    );
    rt.block_on(conn_v1_load.shutdown())
        .expect("shutdown v1_missing_load");

    // ACP-005 / ACP-016：已建连后分别扣住 session/new 与 session/resume 跨过 request_timeout，
    // 精确返回 Timeout、立即释放待决请求槽位且停机回收归零。
    let mut hang_new_cfg = AcpLaunchConfig::new(mock_spec("hang_session_rpc", None));
    hang_new_cfg.request_timeout = Duration::from_millis(150);
    let (conn_hang_new, _) = rt
        .block_on(connect_acp(Arc::clone(&registry), hang_new_cfg))
        .expect("connect hang_session_rpc");
    let new_timeout = rt
        .block_on(conn_hang_new.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .expect_err("hung session/new must timeout");
    assert!(matches!(
        new_timeout,
        AcpDriverError::Timeout {
            operation: "session/new"
        }
    ));
    assert!(
        !conn_hang_new.has_pending_requests(),
        "session/new 超时后待决槽位必须清空"
    );
    rt.block_on(conn_hang_new.shutdown())
        .expect("shutdown hang_session_rpc");

    let mut hang_res_cfg = AcpLaunchConfig::new(mock_spec("hang_session_resume", None));
    hang_res_cfg.request_timeout = Duration::from_millis(150);
    let (conn_hang_res, _) = rt
        .block_on(connect_acp(Arc::clone(&registry), hang_res_cfg))
        .expect("connect hang_session_resume");
    let res_timeout = rt
        .block_on(conn_hang_res.session_resume(&SessionResumeParams {
            session_id: "s1".to_owned(),
            cwd: "/tmp".to_owned(),
            extra: BTreeMap::new(),
        }))
        .expect_err("hung session/resume must timeout");
    assert!(matches!(
        res_timeout,
        AcpDriverError::Timeout {
            operation: "session/resume"
        }
    ));
    assert!(
        !conn_hang_res.has_pending_requests(),
        "session/resume 超时后待决槽位必须清空"
    );
    rt.block_on(conn_hang_res.shutdown())
        .expect("shutdown hang_session_resume");
    assert!(
        registry.snapshot().drained(),
        "ACP-005/ACP-016 全部分支结束后受管注册表必须归零"
    );
}

fn test_acp_006_raw_extensions_bignum_and_redaction() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let mut spec = mock_spec("v2_full", None);
    spec.env_overrides
        .insert("AURIGA_TEST_ACP_CHECK_BLOCKS".into(), "1".into());
    let (conn, mut update_rx) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(spec),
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
    assert!(
        created.extra.get("x_big_int").map(|v| v.get()) == Some("900719925474099312345"),
        "超 2^53 大整数字面量必须 100% 原样词法保真"
    );
    assert!(
        created.extra.get("x_vendor_meta").map(|v| v.get()) == Some(r#"{"nested":true}"#),
        "会话扩展未原样返回"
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
    for output in [&disp, &dbg] {
        assert!(
            !output.contains("TRIGGER_CRASH_WITH_SECRET_PROMPT_DO_NOT_LEAK"),
            "ACP 回合错误含提示正文"
        );
    }
    assert!(!disp.contains('\n') && !disp.contains('\t'));

    let _ = rt
        .block_on(conn.session_prompt(&SessionPromptParams {
            session_id: created.session_id,
            prompt: vec![
                raw(r#"{"type":"text","text":" hdz输入\n "}"#),
                raw(r#"{"type":"hdzblock", "seq":900719925474099312345}"#),
            ],
            extra: [("hdzextension".into(), raw(r#"{ "hdzkey" : true }"#))].into(),
        }))
        .unwrap_or_else(|e| panic!("{e}"));
    let upd1 = rt
        .block_on(update_rx.recv())
        .unwrap_or_else(|| panic!("缺少 update"));
    assert!(
        upd1.extra.get("x_seq").map(|v| v.get()) == Some("900719925474099312345"),
        "更新序号未原样返回"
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
    let handler: PermissionCallback = Arc::new(move |req| {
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
    });
    let observed_sessions = Arc::new(Mutex::new(Vec::new()));
    let observed_by_reader = Arc::clone(&observed_sessions);
    cfg.update_observer = Some(Arc::new(move |event| {
        observed_by_reader
            .lock()
            .expect("observed sessions")
            .push(event.session_id.clone());
    }));
    cfg.permission_router = Some(Arc::new(move |params| {
        observed_sessions
            .lock()
            .expect("observed sessions")
            .contains(&params.session_id)
            .then(|| Arc::clone(&handler))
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
    let AcpPromptResponse::Inserted(outcome) = outcome else {
        panic!("expected v2 insert response");
    };
    assert_eq!(outcome.message_id, "user-1");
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
    assert!(info.supports_load_session);
    assert!(!info.supports_resume_session);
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
    let AcpPromptResponse::Finished(outcome) = outcome else {
        panic!("expected v1 prompt outcome");
    };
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
        matches!(err, AcpDriverError::InvalidPayload { .. }),
        "预期非 ACP 报文解析失败，实际：{err:?}"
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

fn verify_acp_021_list_and_delete(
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

fn verify_acp_021_unsupported_and_timeout(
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
        .unwrap_or_else(|| panic!("session/list 挂起必须超时"));
    assert!(matches!(
        timeout_err,
        AcpDriverError::Timeout {
            operation: "session/list"
        }
    ));
    assert!(
        !conn_hang.has_pending_requests(),
        "session/list 超时后待决请求槽位必须立即释放"
    );
    rt.block_on(conn_hang.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(!is_os_pid_alive(pid_hang));

    // ACP-021：独立验证 session/delete 挂起超时、待决槽位释放、错误类型、shutdown 及进程/注册表回收。
    let mut hang_del_cfg = AcpLaunchConfig::new(mock_spec("hang_list_delete", None));
    hang_del_cfg.request_timeout = Duration::from_millis(150);
    let (conn_hang_del, _rx_hang_del) = rt
        .block_on(connect_acp(Arc::clone(registry), hang_del_cfg))
        .unwrap_or_else(|e| panic!("{e}"));
    let pid_hang_del = conn_hang_del.pid().unwrap_or(0);
    assert!(pid_hang_del > 0);
    let del_timeout_err = rt
        .block_on(conn_hang_del.session_delete(&SessionDeleteParams {
            session_id: "nat-hang-del".to_owned(),
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("session/delete 挂起必须超时"));
    assert!(matches!(
        del_timeout_err,
        AcpDriverError::Timeout {
            operation: "session/delete"
        }
    ));
    assert!(
        !conn_hang_del.has_pending_requests(),
        "session/delete 超时后待决请求槽位必须立即释放"
    );
    rt.block_on(conn_hang_del.shutdown())
        .unwrap_or_else(|e| panic!("session/delete 超时后 shutdown 必须成功：{e}"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(
        !is_os_pid_alive(pid_hang_del),
        "session/delete 超时关闭后受管子进程必须彻底退出"
    );
    assert!(
        registry.snapshot().drained(),
        "session/delete 超时关闭后受管进程注册表必须彻底归零"
    );
}

fn test_acp_021_session_list_delete_and_unsupported() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    verify_acp_021_list_and_delete(&rt, &registry);
    verify_acp_021_unsupported_and_timeout(&rt, &registry);
}

fn test_reverse_permission_cancel() {
    exercise_pending_permission("reverse_cancel");
}

fn test_pending_permission_shutdown() {
    exercise_pending_permission("permission_shutdown");
}

fn assert_pending_tool_metadata(request: &AcpPermissionRequest) {
    let tool = request.params.tool_call().expect("v2 subject tool call");
    assert!(
        tool.get().contains("900719925474099312345"),
        "工具元数据丢失大整数"
    );
    assert!(
        request.params.options[0].get().contains(r#""\u0061llow""#),
        "原生审批选项转义改变"
    );
    assert!(!format!("{request:?}").contains("42"), "审批请求泄漏编号");
}

fn exercise_pending_permission(mode: &str) {
    build_rt().block_on(async {
        let shutdown = mode == "permission_shutdown";
        let deadline = Duration::from_secs(3);
        let mut cfg = AcpLaunchConfig::new(mock_spec(mode, None));
        cfg.request_timeout = deadline;
        let (pending_tx, mut pending_rx) = mpsc::unbounded_channel();
        cfg.permission_handler = Some(Arc::new(move |request| {
            let pending_tx = pending_tx.clone();
            Box::pin(async move {
                match &request.request_id {
                    JsonRpcId::String(id) if !shutdown && id == "42" => {
                        assert_pending_tool_metadata(&request);
                    }
                    JsonRpcId::Number(42) if !shutdown => {
                        assert!(request.params.tool_call().is_none());
                        assert!(request.params.subject.is_none());
                        assert!(!request.cancellation.is_cancelled());
                        assert!(
                            request.params.options[0].get().contains(r#""\u0061llow""#),
                            "原生审批选项转义改变"
                        );
                        return AcpPermissionDecision {
                            outcome: PermissionDecisionOutcome::Selected {
                                option_id: raw(r#""\u0061llow""#),
                            },
                            extra: BTreeMap::new(),
                        };
                    }
                    JsonRpcId::Number(_) if shutdown => {}
                    _ => panic!("unexpected reverse permission request ID"),
                }
                let (lifetime_tx, lifetime_rx) = oneshot::channel::<()>();
                assert!(!request.cancellation.is_cancelled());
                pending_tx
                    .send((
                        request.response_committed,
                        lifetime_tx,
                        request.cancellation,
                    ))
                    .expect("report callback started");
                let _ = lifetime_rx.await;
                panic!("the driver must drop the pending callback");
            })
        }));
        let (conn, _) = connect_acp(ManagedProcessRegistry::new(), cfg)
            .await
            .expect("v2 connect");
        let session = SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        };
        let created = conn.session_new(&session).await.expect("session/new");
        let prompt = conn
            .submit_prompt(&SessionPromptParams {
                session_id: created.session_id.clone(),
                prompt: vec![raw(r#"{"type":"text","text":"hello"}"#)],
                extra: BTreeMap::new(),
            })
            .expect("enqueue prompt");
        let (committed, mut lifetime, cancellation) = timeout(deadline, pending_rx.recv())
            .await
            .expect("callback started before cancellation")
            .expect("callback reported its lifetime");
        if shutdown {
            conn.shutdown().await.expect("shutdown");
            assert!(matches!(
                prompt.await,
                Err(AcpDriverError::TransportClosed { .. })
            ));
        } else {
            conn.session_cancel(&SessionCancelParams {
                session_id: created.session_id,
                extra: BTreeMap::new(),
            })
            .expect("release the peer cancellation barrier");
            let response = prompt
                .await
                .expect("exact approval replies accepted by the peer");
            assert!(matches!(response, AcpPromptResponse::Inserted(_)));
            conn.session_new(&session)
                .await
                .expect("peer observed no extra approval reply before session/new");
        }
        assert!(
            !timeout(deadline, committed)
                .await
                .expect("response commit receipt")
                .expect("driver completed the receipt")
        );
        timeout(deadline, lifetime.closed())
            .await
            .expect("driver dropped the uncooperative callback");
        assert!(cancellation.is_cancelled());
        if !shutdown {
            conn.shutdown().await.expect("shutdown");
        }
    });
}

fn test_fatal_transport() {
    build_rt().block_on(async {
        for mode in [
            "fatal_pending",
            "fatal_malformed_after_ack",
            "fatal_oversize_after_ack",
            "fatal_v1_outcome",
        ] {
            let mut cfg = AcpLaunchConfig::new(mock_spec(mode, None));
            cfg.request_timeout = Duration::from_secs(3);
            let (conn, mut updates) = connect_acp(ManagedProcessRegistry::new(), cfg)
                .await
                .expect("v2 connect");
            let created = conn
                .session_new(&SessionNewParams {
                    cwd: "/tmp".to_owned(),
                    mcp_servers: None,
                    extra: BTreeMap::new(),
                })
                .await
                .expect("session/new");
            let response = conn
                .session_prompt(&SessionPromptParams {
                    session_id: created.session_id,
                    prompt: vec![raw(r#"{"type":"text","text":"hello"}"#)],
                    extra: BTreeMap::new(),
                })
                .await;
            if matches!(mode, "fatal_pending" | "fatal_v1_outcome") {
                assert!(
                    matches!(response, Err(AcpDriverError::InvalidPayload { .. })),
                    "{mode}: {response:?}"
                );
            } else {
                assert!(
                    matches!(response, Ok(AcpPromptResponse::Inserted(_))),
                    "{mode}: {response:?}"
                );
            }
            if mode != "fatal_v1_outcome" {
                assert!(
                    tokio::time::timeout(Duration::from_secs(3), updates.recv())
                        .await
                        .expect("updates close on fatal frame")
                        .is_none()
                );
                let error = conn.transport_error();
                if mode == "fatal_oversize_after_ack" {
                    assert_eq!(
                        error,
                        AcpDriverError::LineTooLarge {
                            limit: MAX_ACP_LINE_BYTES
                        }
                    );
                } else {
                    assert!(
                        matches!(error, AcpDriverError::InvalidPayload { .. }),
                        "{mode}: {error:?}"
                    );
                }
            }
            conn.shutdown().await.expect("shutdown");
        }
    });
}

fn test_wp1_timeout_split_permissions_and_prompt_caps() {
    build_rt().block_on(async {
        verify_wp1_v1_timeout_split().await;
        verify_wp1_v2_prompt_caps().await;
        verify_wp1_permission_watch_count().await;
    });
}

fn mock_handle_prompt_v1_long_turn(
    sid: &str,
    prompt_text: &str,
    id: Option<&Value>,
    stdout: &mut impl Write,
) {
    if prompt_text == "HANG_LONG_TURN" {
        std::thread::sleep(Duration::from_secs(5));
        return;
    }
    std::thread::sleep(Duration::from_millis(380));
    let upd = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"v1-slow-chunk"}}}}}}}}"#
    );
    let _ = writeln!(stdout, "{upd}");
    let _ = stdout.flush();
    std::thread::sleep(Duration::from_millis(380));
    write_rpc(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn" } }),
    );
}

fn mock_handle_prompt_watch_count(
    sid: &str,
    id: Option<&Value>,
    reader: &mut impl BufRead,
    stdout: &mut impl Write,
) {
    for (perm_id, target_sid, tool_id) in [
        ("watch-1", sid, "tc-w1"),
        ("watch-2", sid, "tc-w2"),
        ("watch-foreign", "foreign-session", "tc-wf"),
    ] {
        write_rpc(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": perm_id,
                "method": "session/request_permission",
                "params": {
                    "sessionId": target_sid,
                    "title": perm_id,
                    "subject": { "type": "tool_call", "toolCall": { "toolCallId": tool_id, "title": tool_id } },
                    "options": [{ "optionId": "allow_w", "kind": "allow_once", "name": "Allow" }]
                }
            }),
        );
    }
    let mut got_foreign = false;
    let mut got_barrier = false;
    while !(got_foreign && got_barrier) {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).expect("read setup replies") > 0);
        let msg: Value = serde_json::from_str(&line).expect("setup json");
        if msg.get("id") == Some(&Value::from("watch-foreign")) {
            assert_eq!(msg["result"]["outcome"]["outcome"], "cancelled");
            got_foreign = true;
        } else if msg.get("method") == Some(&Value::from("session/cancel")) {
            got_barrier = true;
        } else {
            panic!("unexpected setup message before cancel barrier: {msg}");
        }
    }
    write_rpc(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "$/cancel_request",
            "params": { "requestId": "watch-1" }
        }),
    );
    let mut got_w1 = false;
    let mut got_w2 = false;
    while !(got_w1 && got_w2) {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).expect("read perm replies") > 0);
        let reply: Value = serde_json::from_str(&line).expect("perm reply json");
        if reply["id"] == "watch-1" {
            assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
            got_w1 = true;
        } else if reply["id"] == "watch-2" {
            assert_eq!(reply["result"]["outcome"]["outcome"], "selected");
            got_w2 = true;
        }
    }
    write_rpc(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "messageId": "user-watch" } }),
    );
}

async fn verify_wp1_v1_timeout_split() {
    let mut cfg_v1 = AcpLaunchConfig::new(mock_spec("v1_long_turn", None));
    cfg_v1.request_timeout = Duration::from_millis(250);
    let (conn_v1, mut updates_v1) = connect_acp(ManagedProcessRegistry::new(), cfg_v1)
        .await
        .expect("v1 connect");
    assert_eq!(
        conn_v1.prompt_capabilities(),
        AcpPromptCapabilities {
            image: true,
            embedded_context: false,
            resource_link: true,
        }
    );
    let created_v1 = conn_v1
        .session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("v1 session/new");

    let oversized_text = "x".repeat(MAX_ACP_LINE_BYTES);
    let err = conn_v1
        .submit_prompt(&SessionPromptParams {
            session_id: created_v1.session_id.clone(),
            prompt: vec![raw(
                &serde_json::json!({ "type": "text", "text": oversized_text }).to_string(),
            )],
            extra: BTreeMap::new(),
        })
        .err()
        .expect("oversized outgoing prompt must fail before enqueue");
    assert_eq!(
        err,
        AcpDriverError::LineTooLarge {
            limit: MAX_ACP_LINE_BYTES
        }
    );

    let started = Instant::now();
    let outcome = conn_v1
        .submit_prompt(&SessionPromptParams {
            session_id: created_v1.session_id.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"slow-v1-turn"}"#)],
            extra: BTreeMap::new(),
        })
        .expect("enqueue v1 prompt")
        .await
        .expect("v1 submit_prompt must outlive request_timeout");
    assert!(started.elapsed() > Duration::from_millis(500));
    assert!(matches!(
        outcome,
        AcpPromptResponse::Finished(ref f) if f.stop_reason == "end_turn"
    ));
    let upd = timeout(Duration::from_secs(1), updates_v1.recv())
        .await
        .expect("receive v1 update")
        .expect("v1 update event");
    assert!(upd.update.get().contains("v1-slow-chunk"));

    let err = conn_v1
        .session_prompt(&SessionPromptParams {
            session_id: created_v1.session_id,
            prompt: vec![raw(r#"{"type":"text","text":"HANG_LONG_TURN"}"#)],
            extra: BTreeMap::new(),
        })
        .await
        .expect_err("direct session_prompt must still timeout");
    assert!(matches!(
        err,
        AcpDriverError::Timeout {
            operation: "session/prompt"
        }
    ));
    conn_v1.shutdown().await.expect("shutdown v1");
}

async fn verify_wp1_v2_prompt_caps() {
    let mut cfg_v2 = AcpLaunchConfig::new(mock_spec("v2_prompt_caps", None));
    cfg_v2.request_timeout = Duration::from_secs(2);
    let (conn_v2, _) = connect_acp(ManagedProcessRegistry::new(), cfg_v2)
        .await
        .expect("v2 prompt_caps connect");
    assert_eq!(
        conn_v2.prompt_capabilities(),
        AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: false,
        }
    );
    conn_v2.shutdown().await.expect("shutdown v2 prompt_caps");
}

fn build_watch_permission_callback(
    gate_rx: Arc<tokio::sync::Mutex<Option<oneshot::Receiver<()>>>>,
    w1_started_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    w2_started_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
) -> PermissionCallback {
    Arc::new(move |req| {
        let gate_rx = Arc::clone(&gate_rx);
        let w1_started_tx = Arc::clone(&w1_started_tx);
        let w2_started_tx = Arc::clone(&w2_started_tx);
        Box::pin(async move {
            match &req.request_id {
                JsonRpcId::String(id) if id == "watch-1" => {
                    if let Ok(mut guard) = w1_started_tx.lock()
                        && let Some(tx) = guard.take()
                    {
                        let _ = tx.send(());
                    }
                    req.cancellation.cancelled().await;
                    AcpPermissionDecision {
                        outcome: PermissionDecisionOutcome::Cancelled,
                        extra: BTreeMap::new(),
                    }
                }
                JsonRpcId::String(id) if id == "watch-2" => {
                    if let Ok(mut guard) = w2_started_tx.lock()
                        && let Some(tx) = guard.take()
                    {
                        let _ = tx.send(());
                    }
                    let rx = gate_rx.lock().await.take();
                    if let Some(rx) = rx {
                        let _ = rx.await;
                    }
                    AcpPermissionDecision {
                        outcome: PermissionDecisionOutcome::Selected {
                            option_id: raw(r#""allow_w2""#),
                        },
                        extra: BTreeMap::new(),
                    }
                }
                _ => AcpPermissionDecision {
                    outcome: PermissionDecisionOutcome::Cancelled,
                    extra: BTreeMap::new(),
                },
            }
        })
    })
}

async fn verify_wp1_permission_watch_count() {
    let mut cfg_watch = AcpLaunchConfig::new(mock_spec("permission_watch_count", None));
    cfg_watch.request_timeout = Duration::from_secs(4);
    let (gate_tx, gate_rx) = oneshot::channel::<()>();
    let (w1_started_tx, w1_started_rx) = oneshot::channel::<()>();
    let (w2_started_tx, w2_started_rx) = oneshot::channel::<()>();
    let owner_callback = build_watch_permission_callback(
        Arc::new(tokio::sync::Mutex::new(Some(gate_rx))),
        Arc::new(Mutex::new(Some(w1_started_tx))),
        Arc::new(Mutex::new(Some(w2_started_tx))),
    );
    cfg_watch.permission_router = Some(Arc::new(move |params| {
        if params.session_id == "foreign-session" {
            None
        } else {
            Some(Arc::clone(&owner_callback))
        }
    }));
    let (conn_watch, _) = connect_acp(ManagedProcessRegistry::new(), cfg_watch)
        .await
        .expect("watch connect");
    let mut perm_rx = conn_watch.subscribe_pending_permissions();
    assert_eq!(*perm_rx.borrow_and_update(), 0);
    let created_watch = conn_watch
        .session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("watch session/new");
    let prompt_fut = conn_watch
        .submit_prompt(&SessionPromptParams {
            session_id: created_watch.session_id.clone(),
            prompt: vec![raw(r#"{"type":"text","text":"watch"}"#)],
            extra: BTreeMap::new(),
        })
        .expect("enqueue watch prompt");
    timeout(Duration::from_secs(2), w1_started_rx)
        .await
        .expect("watch-1 started")
        .expect("w1 tx");
    timeout(Duration::from_secs(2), w2_started_rx)
        .await
        .expect("watch-2 started")
        .expect("w2 tx");
    let _ = timeout(Duration::from_secs(2), perm_rx.wait_for(|&c| c == 2))
        .await
        .expect("pending count must reach 2 and ignore foreign-session")
        .expect("watch open");
    conn_watch
        .session_cancel(&SessionCancelParams {
            session_id: created_watch.session_id,
            extra: BTreeMap::new(),
        })
        .expect("send barrier");
    let _ = timeout(Duration::from_secs(2), perm_rx.wait_for(|&c| c == 1))
        .await
        .expect("pending count must drop 2 -> 1 on $/cancel_request")
        .expect("watch open");
    let _ = gate_tx.send(());
    let _ = timeout(Duration::from_secs(2), perm_rx.wait_for(|&c| c == 0))
        .await
        .expect("pending count must drop 1 -> 0 after selection")
        .expect("watch open");
    let watch_resp = prompt_fut.await.expect("watch prompt inserted");
    assert!(matches!(watch_resp, AcpPromptResponse::Inserted(_)));
    conn_watch.shutdown().await.expect("shutdown watch");
}

fn test_driver_risk_signal_stderr_drain_and_redaction() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();

    // 1. 瞬态 stderr 写入 403 ToS + 无前缀合成秘文后立即退出，stdout EOF 前必须排空提取信号且零泄漏原文。
    let (conn1, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("stderr_tos_exit", None)),
        ))
        .unwrap_or_else(|e| panic!("stderr_tos_exit 建连失败：{e}"));
    let err1 = rt
        .block_on(conn1.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("stderr_tos_exit 必须失败"));
    assert_eq!(err1.risk_hint(), DriverErrorHint::PolicyRestricted);
    for output in [err1.to_string(), format!("{err1:?}")] {
        assert!(
            !output.contains("SYNTHETIC_SECRET_STDERR_NO_PREFIX"),
            "错误输出含标准错误原文"
        );
    }
    rt.block_on(conn1.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));

    // 2. JSON-RPC 错误携带 429 + 无前缀合成秘文必须识别 QuotaExhausted 且零泄漏原文。
    let (conn2, _) = rt
        .block_on(connect_acp(
            Arc::clone(&registry),
            AcpLaunchConfig::new(mock_spec("rpc_quota_secret", None)),
        ))
        .unwrap_or_else(|e| panic!("rpc_quota_secret 建连失败：{e}"));
    let err2 = rt
        .block_on(conn2.session_new(&SessionNewParams {
            cwd: "/tmp".to_owned(),
            mcp_servers: None,
            extra: BTreeMap::new(),
        }))
        .err()
        .unwrap_or_else(|| panic!("rpc_quota_secret 必须失败"));
    assert_eq!(err2.risk_hint(), DriverErrorHint::QuotaExceeded);
    for output in [err2.to_string(), format!("{err2:?}")] {
        assert!(
            !output.contains("SYNTHETIC_SECRET_RPC_NO_PREFIX"),
            "错误输出含 RPC 原文"
        );
    }
    rt.block_on(conn2.shutdown())
        .unwrap_or_else(|e| panic!("{e}"));
}
