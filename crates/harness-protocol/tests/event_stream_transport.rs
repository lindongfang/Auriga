//! `EventStreamTransport` 与 `StdioPipeRuntime` 集成验收测试。
//!
//! 当环境变量 `AURIGA_TEST_EVENT_STREAM_MOCK_MODE` 存在时，本可执行文件作为确定性流式
//! 协议子进程桩运行；否则顺序运行全部 `EST-001`~`EST-007` 用例。

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use auriga_harness_protocol::{
    DriverError, DriverErrorHint, EventStreamConfig, EventStreamTransport,
    RawTaggedFrameClassifier, RpcCorrelationId, RpcTimeout, TaggedFrameClassifier,
    TaggedInboundFrame,
};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::Value;
use tokio::time::timeout;

const MOCK_MODE_ENV: &str = "AURIGA_TEST_EVENT_STREAM_MOCK_MODE";
const MOCK_OUT_ENV: &str = "AURIGA_TEST_EVENT_STREAM_MOCK_OUT";

fn main() {
    if let Ok(mode) = env::var(MOCK_MODE_ENV) {
        run_mock_process(&mode);
        return;
    }

    let tests: &[(&str, fn())] = &[
        (
            "EST-001_uncorrelated_stream_frames_and_blank_skip",
            test_uncorrelated_stream_frames_and_blank_skip,
        ),
        (
            "EST-002_correlated_control_requests_sync_hook_and_timeouts",
            test_correlated_control_requests_sync_hook_and_timeouts,
        ),
        (
            "EST-003_reverse_control_permit_watch_count_cancel_and_drop",
            test_reverse_control_permit_watch_count_cancel_and_drop,
        ),
        (
            "EST-004_oversized_inbound_and_outbound_frame_rejection",
            test_oversized_inbound_and_outbound_frame_rejection,
        ),
        (
            "EST-005_unterminated_eof_rejected_as_invalid_payload",
            test_unterminated_eof_rejected_as_invalid_payload,
        ),
        (
            "EST-006_stderr_risk_diagnosis_and_redaction",
            test_stderr_risk_diagnosis_and_redaction,
        ),
        (
            "EST-007_cancel_shutdown_and_drop_reap_process_tree",
            test_cancel_shutdown_and_drop_reap_process_tree,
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
    assert!(executed > 0, "no matching event_stream_transport cases");
    eprintln!("event_stream_transport: {executed} tests passed");
}

// ================================= 确定性模拟流式桩进程 =================================

fn run_mock_process(mode: &str) {
    if mode == "grandchild_hold" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());

    match mode {
        "echo_with_blanks" => mock_echo_with_blanks(&mut reader, &mut stdout),
        "mixed_control_and_reverse" => mock_mixed_control_and_reverse(&mut reader, &mut stdout),
        "oversized_inbound" => mock_oversized_inbound(&mut stdout),
        "half_eof" => mock_half_eof(&mut stdout),
        "stderr_rate_limit" => mock_stderr_rate_limit(&mut stdout),
        "hang_with_grandchild" => mock_hang_with_grandchild(&mut reader, &mut stdout),
        _ => {}
    }
}

fn mock_echo_with_blanks(reader: &mut impl BufRead, stdout: &mut impl Write) {
    let _ = writeln!(stdout);
    let _ = writeln!(stdout, "   ");
    let _ = writeln!(stdout, r#"{{"type":"session_ready"}}"#);
    let _ = stdout.flush();

    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let _ = writeln!(stdout);
            let _ = writeln!(stdout, r#"{{"type":"echo","raw":{trimmed}}}"#);
            let _ = stdout.flush();
        }
        line.clear();
    }
}

fn mock_mixed_control_and_reverse(reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if let Ok(val) = serde_json::from_str::<Value>(&line) {
            let kind = val.get("kind").and_then(Value::as_str).unwrap_or("");
            match kind {
                "control" => {
                    let op = val.get("op").and_then(Value::as_str).unwrap_or("");
                    let id = val.get("id").cloned().unwrap_or(Value::Null);
                    if op == "slow_hang" {
                        // 故意不回复，供 Bounded 超时测试使用。
                    } else if op == "delayed_ok" {
                        std::thread::sleep(Duration::from_millis(30));
                        let resp = serde_json::json!({
                            "type": "control_response",
                            "id": id,
                            "payload": { "ok": true, "op": op }
                        });
                        let _ = writeln!(stdout, "{resp}");
                        let _ = stdout.flush();
                    } else {
                        let resp = serde_json::json!({
                            "type": "control_response",
                            "id": id,
                            "payload": { "ok": true, "op": op }
                        });
                        let _ = writeln!(stdout, "{resp}");
                        let _ = stdout.flush();
                    }
                }
                "trigger_reverse" => {
                    // 发送两笔反向请求，并故意发送一笔重复 ID 测试去重，随后等待客户端回复或取消。
                    let _ = writeln!(
                        stdout,
                        r#"{{"type":"reverse_request","id":"rev-1","action":"approve_write"}}"#
                    );
                    let _ = writeln!(
                        stdout,
                        r#"{{"type":"reverse_request","id":"rev-1","action":"duplicate_should_ignore"}}"#
                    );
                    let _ = writeln!(
                        stdout,
                        r#"{{"type":"reverse_request","id":42,"action":"ask_user"}}"#
                    );
                    let _ = writeln!(
                        stdout,
                        r#"{{"type":"reverse_request","id":"rev-drop","action":"consumer_drop"}}"#
                    );
                    let _ = stdout.flush();
                }
                "cancel_reverse_42" => {
                    let _ = writeln!(stdout, r#"{{"type":"reverse_cancel","id":42}}"#);
                    let _ = stdout.flush();
                }
                "reverse_response" => {
                    let id = val.get("id").cloned().unwrap_or(Value::Null);
                    let decision = val.get("decision").cloned().unwrap_or(Value::Null);
                    let ev = serde_json::json!({
                        "type": "event",
                        "tag": "reverse_ack",
                        "id": id,
                        "decision": decision
                    });
                    let _ = writeln!(stdout, "{ev}");
                    let _ = stdout.flush();
                }
                _ => {}
            }
        }
        line.clear();
    }
}

fn mock_oversized_inbound(stdout: &mut impl Write) {
    let huge = "x".repeat(256);
    let _ = writeln!(stdout, r#"{{"type":"event","blob":"{huge}"}}"#);
    let _ = stdout.flush();
}

fn mock_half_eof(stdout: &mut impl Write) {
    let _ = write!(stdout, r#"{{"type":"event","partial":true"#);
    let _ = stdout.flush();
}

fn mock_stderr_rate_limit(stdout: &mut impl Write) {
    let mut stderr = std::io::stderr();
    let _ = writeln!(
        stderr,
        "HTTP 429 too many requests SYNTHETIC_SECRET_EVENT_STREAM"
    );
    let _ = stderr.flush();
    let _ = stdout.flush();
}

fn mock_hang_with_grandchild(reader: &mut impl BufRead, stdout: &mut impl Write) {
    if let Ok(out_path) = env::var(MOCK_OUT_ENV)
        && let Ok(exe) = env::current_exe()
        && let Ok(mut grand) = std::process::Command::new(exe)
            .env(MOCK_MODE_ENV, "grandchild_hold")
            .spawn()
    {
        let _ = fs::write(&out_path, format!("{}\n{}", std::process::id(), grand.id()));
        let _ = writeln!(stdout, r#"{{"type":"ready"}}"#);
        let _ = stdout.flush();
        let mut line = String::new();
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

// ================================= 测试分类器与辅助工具 =================================

#[derive(Clone, Debug, PartialEq)]
struct MixedReversePayload {
    action: String,
}

struct MixedClassifier;

impl TaggedFrameClassifier for MixedClassifier {
    type Event = Value;
    type ControlResponse = Value;
    type ReverseRequest = MixedReversePayload;

    fn classify(
        &mut self,
        frame: &[u8],
    ) -> Result<
        TaggedInboundFrame<Self::Event, Self::ControlResponse, Self::ReverseRequest>,
        DriverError,
    > {
        let val: Value =
            serde_json::from_slice(frame).map_err(|_| DriverError::InvalidPayload {
                context: "测试分类器解析 JSON 失败",
            })?;
        let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "control_response" => {
                let id = parse_correlation_id(val.get("id"))?;
                let payload = val.get("payload").cloned().unwrap_or(Value::Null);
                Ok(TaggedInboundFrame::ControlResponse {
                    id,
                    outcome: Ok(payload),
                })
            }
            "reverse_request" => {
                let id = parse_correlation_id(val.get("id"))?;
                let action = val
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Ok(TaggedInboundFrame::ReverseRequest {
                    id,
                    request: MixedReversePayload { action },
                })
            }
            "reverse_cancel" => {
                let id = parse_correlation_id(val.get("id"))?;
                Ok(TaggedInboundFrame::ReverseRequestCancel { id })
            }
            "ignore" => Ok(TaggedInboundFrame::Ignore),
            _ => Ok(TaggedInboundFrame::Event(val)),
        }
    }
}

fn parse_correlation_id(raw: Option<&Value>) -> Result<RpcCorrelationId, DriverError> {
    match raw {
        Some(Value::Number(num)) => {
            if let Some(u) = num.as_u64() {
                Ok(RpcCorrelationId::U64(u))
            } else if let Some(i) = num.as_i64() {
                Ok(RpcCorrelationId::I64(i))
            } else {
                Err(DriverError::InvalidPayload {
                    context: "无效数值关联 ID",
                })
            }
        }
        Some(Value::String(s)) => Ok(RpcCorrelationId::from(s.as_str())),
        _ => Err(DriverError::InvalidPayload {
            context: "缺少合法关联 ID",
        }),
    }
}

fn build_rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|e| panic!("创建 tokio 运行时失败：{e}"))
}

fn mock_spec(mode: &str, out_file: Option<&std::path::Path>) -> ManagedProcessSpec {
    let exe = env::current_exe().unwrap_or_else(|e| panic!("获取测试自身路径失败：{e}"));
    let mut spec = ManagedProcessSpec::new(exe);
    spec.inherit_parent_env = false;
    spec.env_overrides
        .insert(MOCK_MODE_ENV.to_owned(), mode.to_owned());
    if let Some(path) = out_file {
        spec.env_overrides
            .insert(MOCK_OUT_ENV.to_owned(), path.to_string_lossy().into_owned());
    }
    spec
}

fn temp_pid_file(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    env::temp_dir().join(format!(
        "auriga-est-{tag}-{}-{nanos}.pid",
        std::process::id()
    ))
}

fn wait_pid_pair(path: &std::path::Path) -> (u32, u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(text) = fs::read_to_string(path) {
            let mut lines = text.lines();
            if let (Some(p), Some(g)) = (lines.next(), lines.next())
                && let (Ok(p_pid), Ok(g_pid)) = (p.trim().parse::<u32>(), g.trim().parse::<u32>())
            {
                return (p_pid, g_pid);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("等待子/孙进程写出 PID 文件超时：{}", path.display());
}

// ======================================= 验收测试用例 =======================================

fn test_uncorrelated_stream_frames_and_blank_skip() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let mut cfg = EventStreamConfig::new(mock_spec("echo_with_blanks", None), "est-echo");
    cfg.reverse_request_channel_capacity = 0;

    rt.block_on(async {
        let (transport, mut event_rx, mut reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, RawTaggedFrameClassifier)
                .await
                .expect("spawn raw event stream");

        // reverse_request_channel_capacity == 0 时反向接收端应已直接关闭。
        assert!(reverse_rx.recv().await.is_none());

        let first = timeout(Duration::from_secs(2), event_rx.recv())
            .await
            .expect("first recv timeout")
            .expect("first frame");
        assert_eq!(first, br#"{"type":"session_ready"}"#);

        // 验证出站裸换行符拦截。
        assert!(matches!(
            transport.send_frame(b"{\"bad\":\"line1\nline2\"}".to_vec()),
            Err(DriverError::InvalidPayload { .. })
        ));
        assert!(matches!(
            transport.send_frame(b"{\"bad\":\"line1\rline2\"}".to_vec()),
            Err(DriverError::InvalidPayload { .. })
        ));

        transport
            .send_frame(br#"{"msg":"hello"}"#.to_vec())
            .expect("send frame");
        let echoed = timeout(Duration::from_secs(2), event_rx.recv())
            .await
            .expect("echo recv timeout")
            .expect("echo frame");
        assert_eq!(echoed, br#"{"type":"echo","raw":{"msg":"hello"}}"#);

        transport.shutdown().await.expect("shutdown");
    });
}

fn test_correlated_control_requests_sync_hook_and_timeouts() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let cfg = EventStreamConfig::new(mock_spec("mixed_control_and_reverse", None), "est-ctrl");

    rt.block_on(async {
        let (transport, _event_rx, _reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, MixedClassifier)
                .await
                .expect("spawn mixed control");

        // 1. U64 ID + 同步钩子。
        let hook_fired = Arc::new(AtomicBool::new(false));
        let hook_flag = Arc::clone(&hook_fired);
        let id_num = transport.next_u64_id();
        let req_bytes = serde_json::to_vec(&serde_json::json!({
            "kind": "control",
            "id": id_num,
            "op": "ping"
        }))
        .expect("json");
        let pending_num = transport
            .send_control_request(
                RpcCorrelationId::U64(id_num),
                "ping",
                req_bytes,
                RpcTimeout::Bounded(Duration::from_secs(2)),
                Some(Box::new(move |val| {
                    if val.get("ok").and_then(Value::as_bool) == Some(true) {
                        hook_flag.store(true, Ordering::Release);
                    }
                })),
            )
            .expect("enqueue u64 control");
        let res_num = pending_num.wait().await.expect("wait u64 control");
        assert!(hook_fired.load(Ordering::Acquire));
        assert_eq!(res_num.get("op").and_then(Value::as_str), Some("ping"));

        // 2. Str ID + Unbounded 超时 + 重复 ID 拦截。
        let delayed_bytes = serde_json::to_vec(&serde_json::json!({
            "kind": "control",
            "id": "ctrl-str-1",
            "op": "delayed_ok"
        }))
        .expect("json");
        let pending_str = transport
            .send_control_request(
                RpcCorrelationId::from("ctrl-str-1"),
                "delayed_ok",
                delayed_bytes.clone(),
                RpcTimeout::Unbounded,
                None,
            )
            .expect("enqueue str control");
        let dup_err = transport
            .send_control_request(
                RpcCorrelationId::from("ctrl-str-1"),
                "dup",
                delayed_bytes,
                RpcTimeout::Bounded(Duration::from_secs(1)),
                None,
            )
            .err();
        assert!(matches!(dup_err, Some(DriverError::InvalidPayload { .. })));
        let res_str = pending_str.wait().await.expect("wait str control");
        assert_eq!(
            res_str.get("op").and_then(Value::as_str),
            Some("delayed_ok")
        );

        // 3. Bounded 超时触发 Timeout。
        let hang_id = transport.next_u64_id();
        let hang_bytes = serde_json::to_vec(&serde_json::json!({
            "kind": "control",
            "id": hang_id,
            "op": "slow_hang"
        }))
        .expect("json");
        let pending_hang = transport
            .send_control_request(
                RpcCorrelationId::U64(hang_id),
                "slow_hang",
                hang_bytes,
                RpcTimeout::Bounded(Duration::from_millis(30)),
                None,
            )
            .expect("enqueue hang");
        assert_eq!(
            pending_hang.wait().await.err(),
            Some(DriverError::Timeout {
                operation: "slow_hang"
            })
        );

        transport.shutdown().await.expect("shutdown");
    });
}

fn test_reverse_control_permit_watch_count_cancel_and_drop() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let cfg = EventStreamConfig::new(mock_spec("mixed_control_and_reverse", None), "est-rev");

    rt.block_on(async {
        let (transport, mut event_rx, mut reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, MixedClassifier)
                .await
                .expect("spawn mixed reverse");

        let mut count_rx = transport.subscribe_pending_reverse_requests();
        assert_eq!(*count_rx.borrow_and_update(), 0);

        transport
            .send_frame(br#"{"kind":"trigger_reverse"}"#.to_vec())
            .expect("trigger reverse");

        let p1 = timeout(Duration::from_secs(2), reverse_rx.recv())
            .await
            .expect("recv p1 timeout")
            .expect("p1");
        let p2 = timeout(Duration::from_secs(2), reverse_rx.recv())
            .await
            .expect("recv p2 timeout")
            .expect("p2");
        let p3 = timeout(Duration::from_secs(2), reverse_rx.recv())
            .await
            .expect("recv p3 timeout")
            .expect("p3");

        assert_eq!(p1.id(), &RpcCorrelationId::from("rev-1"));
        assert_eq!(p1.request().action, "approve_write");
        assert_eq!(p2.id(), &RpcCorrelationId::U64(42));
        assert_eq!(p3.id(), &RpcCorrelationId::from("rev-drop"));
        // 重复的 "rev-1" 已被忽略，所以计数恰好为 3。
        timeout(Duration::from_secs(2), count_rx.wait_for(|&c| c == 3))
            .await
            .expect("count reaches 3")
            .expect("watch open");

        // 1) 对端发 cancel_reverse_42：取消 p2 派生令牌且计数 3 -> 2。
        let p2_cancel = p2.cancellation();
        transport
            .send_frame(br#"{"kind":"cancel_reverse_42"}"#.to_vec())
            .expect("send cancel_reverse_42");
        timeout(Duration::from_secs(2), p2_cancel.cancelled())
            .await
            .expect("p2 token cancelled");
        timeout(Duration::from_secs(2), count_rx.wait_for(|&c| c == 2))
            .await
            .expect("count drops 3 -> 2")
            .expect("watch open");
        // 已取消的 p2 再调用 respond 必须返回 Ok(false) 且不写回桩进程。
        assert!(!p2.respond(b"{}".to_vec()).expect("respond cancelled"));

        // 2) 未回复直接 Drop p3：Guard 自动归还计数 2 -> 1。
        drop(p3);
        timeout(Duration::from_secs(2), count_rx.wait_for(|&c| c == 1))
            .await
            .expect("count drops 2 -> 1")
            .expect("watch open");

        // 3) 正常提交 p1 响应：回写桩进程并触发 ack 事件，计数 1 -> 0。
        let resp_bytes = serde_json::to_vec(&serde_json::json!({
            "kind": "reverse_response",
            "id": "rev-1",
            "decision": "allow"
        }))
        .expect("json");
        assert!(p1.respond(resp_bytes).expect("respond p1"));
        timeout(Duration::from_secs(2), count_rx.wait_for(|&c| c == 0))
            .await
            .expect("count drops 1 -> 0")
            .expect("watch open");

        let ack = timeout(Duration::from_secs(2), event_rx.recv())
            .await
            .expect("ack timeout")
            .expect("ack event");
        assert_eq!(ack.get("tag").and_then(Value::as_str), Some("reverse_ack"));
        assert_eq!(ack.get("decision").and_then(Value::as_str), Some("allow"));

        // 4) 关闭 reverse_rx 后再触发反向请求不得抬高挂起计数。
        drop(reverse_rx);
        transport
            .send_frame(br#"{"kind":"trigger_reverse"}"#.to_vec())
            .expect("trigger after close");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(*count_rx.borrow_and_update(), 0);

        transport.shutdown().await.expect("shutdown");
    });
}

fn test_oversized_inbound_and_outbound_frame_rejection() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let mut cfg = EventStreamConfig::new(mock_spec("oversized_inbound", None), "est-limit");
    cfg.pipe.max_frame_bytes = 128;

    rt.block_on(async {
        let (transport, mut event_rx, _reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, RawTaggedFrameClassifier)
                .await
                .expect("spawn oversized");

        let oversized_out = vec![b'a'; 129];
        assert_eq!(
            transport.send_frame(oversized_out.clone()),
            Err(DriverError::LineTooLarge { limit: 128 })
        );
        let ctrl_err = transport
            .send_control_request(
                RpcCorrelationId::U64(1),
                "too_big",
                oversized_out,
                RpcTimeout::Bounded(Duration::from_secs(1)),
                None,
            )
            .err();
        assert_eq!(ctrl_err, Some(DriverError::LineTooLarge { limit: 128 }));

        assert!(
            timeout(Duration::from_secs(2), event_rx.recv())
                .await
                .expect("close wait")
                .is_none()
        );
        assert_eq!(
            transport.transport_error(),
            DriverError::LineTooLarge { limit: 128 }
        );
        transport.shutdown().await.expect("shutdown");
    });
}

fn test_unterminated_eof_rejected_as_invalid_payload() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let cfg = EventStreamConfig::new(mock_spec("half_eof", None), "est-half");

    rt.block_on(async {
        let (transport, mut event_rx, _reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, RawTaggedFrameClassifier)
                .await
                .expect("spawn half_eof");
        assert!(
            timeout(Duration::from_secs(2), event_rx.recv())
                .await
                .expect("eof wait")
                .is_none()
        );
        assert!(matches!(
            transport.transport_error(),
            DriverError::InvalidPayload { .. }
        ));
        transport.shutdown().await.expect("shutdown");
    });
}

fn test_stderr_risk_diagnosis_and_redaction() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();
    let cfg = EventStreamConfig::new(mock_spec("stderr_rate_limit", None), "est-stderr");

    rt.block_on(async {
        let (transport, mut event_rx, _reverse_rx) =
            EventStreamTransport::spawn(registry, cfg, RawTaggedFrameClassifier)
                .await
                .expect("spawn stderr_rate_limit");
        assert!(
            timeout(Duration::from_secs(2), event_rx.recv())
                .await
                .expect("eof wait")
                .is_none()
        );
        let err = transport.transport_error();
        assert_eq!(err.risk_hint(), DriverErrorHint::RateLimited);
        for output in [err.to_string(), format!("{err:?}")] {
            assert!(
                !output.contains("SYNTHETIC_SECRET_EVENT_STREAM"),
                "事件流错误含敏感内容"
            );
        }
        transport.shutdown().await.expect("shutdown");
    });
}

fn test_cancel_shutdown_and_drop_reap_process_tree() {
    let rt = build_rt();
    let registry = ManagedProcessRegistry::new();

    // 1. cancel() + shutdown() 回收子进程与孙进程。
    let pid_file_1 = temp_pid_file("shutdown");
    let cfg_1 = EventStreamConfig::new(
        mock_spec("hang_with_grandchild", Some(&pid_file_1)),
        "est-reap-1",
    );
    rt.block_on(async {
        let (transport, mut event_rx, _reverse_rx) =
            EventStreamTransport::spawn(Arc::clone(&registry), cfg_1, RawTaggedFrameClassifier)
                .await
                .expect("spawn hang 1");
        let ready = timeout(Duration::from_secs(2), event_rx.recv())
            .await
            .expect("ready wait")
            .expect("ready frame");
        assert_eq!(ready, br#"{"type":"ready"}"#);
        let (p_pid, g_pid) = wait_pid_pair(&pid_file_1);
        assert_eq!(transport.pid(), Some(p_pid));
        assert!(registry.is_pid_managed(p_pid));
        assert!(registry.is_pid_managed(g_pid));

        transport.cancel();
        transport.shutdown().await.expect("shutdown hang 1");
        assert!(transport.pid().is_none());
        assert!(!registry.is_pid_managed(p_pid));
        assert!(!registry.is_pid_managed(g_pid));
    });
    let _ = fs::remove_file(&pid_file_1);

    // 2. 直接 Drop transport 也能确定性回收整棵进程树。
    let pid_file_2 = temp_pid_file("drop");
    let cfg_2 = EventStreamConfig::new(
        mock_spec("hang_with_grandchild", Some(&pid_file_2)),
        "est-reap-2",
    );
    let (transport2, mut event_rx2, _reverse_rx2) = rt
        .block_on(EventStreamTransport::spawn(
            Arc::clone(&registry),
            cfg_2,
            RawTaggedFrameClassifier,
        ))
        .expect("spawn hang 2");
    let ready2 = rt
        .block_on(async { timeout(Duration::from_secs(2), event_rx2.recv()).await })
        .expect("ready 2 wait")
        .expect("ready 2 frame");
    assert_eq!(ready2, br#"{"type":"ready"}"#);
    let (p_pid2, g_pid2) = wait_pid_pair(&pid_file_2);
    assert!(registry.is_pid_managed(p_pid2));
    assert!(registry.is_pid_managed(g_pid2));

    drop(transport2);
    assert!(!registry.is_pid_managed(p_pid2));
    assert!(!registry.is_pid_managed(g_pid2));
    let _ = fs::remove_file(&pid_file_2);
}
