//! 仅测试编译的纯净标准 ACP 模拟子进程桩与 `DAEM-005` 强杀工作子进程。
//!
//! 本目标设置了 `harness = false`，不输出任何 Rust 测试框架文本污染 stdout，
//! 通过环境变量或 `--role=...` 参数进入对应模式。

use std::collections::VecDeque;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

static PERM_REQ_SEQ: AtomicU64 = AtomicU64::new(9001);
const DIRTY_HOLD_PROMPT: &str = "[DIRTY_HOLD_UNTIL_EOF] keep active";
const NEW_PERMISSION_ID: &str = "new-root-approval";

use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig,
    harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig},
};
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{
    ClientFrame, CommandOutcome, CommandPayload, CommandResponse, HelloFrame, ServerFrame,
    SessionCreateParams, SessionPromptParams, StreamResumeCursor, SubscriptionTarget,
};
use serde_json::Value;

#[path = "fixtures/desktop/mod.rs"]
mod package_driver;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if package_driver::run_if_selected("agy", &args) {
        return;
    }
    if args.iter().any(|a| a == "--role=grandchild-sleep") {
        run_grandchild_sleep();
        return;
    }
    if args.iter().any(|a| a == "--role=crash-worker") {
        #[cfg(windows)]
        observe_crash_worker_launch();
        run_crash_worker(false);
        return;
    }
    if args.iter().any(|a| a == "--role=crash-store-worker") {
        run_crash_worker(true);
        return;
    }
    if args.iter().any(|a| a == "--role=pi-mock") {
        run_mock_acp_stdio(true);
        return;
    }
    if args.iter().any(|a| a == "--role=ipc-workbench-probe") {
        run_ipc_workbench_probe();
        return;
    }
    if args.iter().any(|a| a == "acp") || env::var_os("AURIGA_HOST_TEST_MOCK_ACP").is_some() {
        run_mock_acp_stdio(false);
        if env::var_os("AURI_TEST_HOLD_EOF").is_some() {
            std::thread::sleep(Duration::from_secs(15));
        }
        return;
    }
    println!("mock_acp_harness: standby (requires role arg or AURIGA_HOST_TEST_MOCK_ACP=1)");
}

fn run_grandchild_sleep() {
    record_fixture_launch("AURIGA_TEST_GRANDCHILD_LOG");
    let _lock = env::var_os("AURIGA_GRANDCHILD_LOCK_PATH").and_then(|p| {
        let lock_path = PathBuf::from(p);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Ok(guard) = DirectoryLock::try_acquire(&lock_path, Some("grandchild")) {
                return Some(guard);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    if let Some(pid_path) = env::var_os("AURIGA_GRANDCHILD_PID_FILE") {
        let _ = fs::write(pid_path, std::process::id().to_string());
    }
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

fn crash_registry(
    mock_exe: PathBuf,
    ids_out: &std::path::Path,
    grandchild_lock: &std::path::Path,
) -> HarnessRegistryConfig {
    let mut harness_reg = HarnessRegistryConfig::new();
    let mut envs = std::collections::BTreeMap::new();
    envs.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    envs.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        ids_out
            .with_added_extension("pids")
            .to_str()
            .expect("PID log path")
            .to_owned(),
    );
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
            ..HarnessCommandSpec::default()
        },
    );
    harness_reg
}

// 只取本次工作进程的受控启动类别。独立 cwd 对照不能代表实际请求的系统错误。
#[cfg(windows)]
fn observe_crash_worker_launch() {
    use tracing_subscriber::{filter::filter_fn, prelude::*};
    let launch = tracing_subscriber::fmt::layer()
        .without_time()
        .with_target(false)
        .with_writer(std::io::stderr)
        .with_filter(filter_fn(|meta| {
            meta.target().ends_with("::harness_adapter::bridge")
                && meta.fields().field("category").is_some()
        }));
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(launch))
        .expect("crash worker diagnostics");
}

fn run_crash_worker(distinct_workspace: bool) {
    let data_dir = PathBuf::from(env::var_os("AURIGA_CRASH_DATA_DIR").expect("data_dir"));
    let mock_exe = PathBuf::from(env::var_os("AURIGA_CRASH_MOCK_EXE").expect("mock_exe"));
    let signal_file = PathBuf::from(env::var_os("AURIGA_CRASH_SIGNAL_FILE").expect("signal"));
    let ids_out = PathBuf::from(env::var_os("AURIGA_CRASH_IDS_OUT").expect("ids_out"));
    let workspace = if distinct_workspace {
        let ws = ids_out.with_added_extension("workspace");
        fs::create_dir(&ws).expect("independent workspace");
        ws
    } else {
        data_dir.clone()
    };
    let grandchild_lock = PathBuf::from(
        env::var_os("AURIGA_CRASH_GRANDCHILD_LOCK")
            .unwrap_or_else(|| data_dir.join("gc.lock").into()),
    );

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio rt");

    rt.block_on(async move {
        let harness_reg = crash_registry(mock_exe, &ids_out, &grandchild_lock);
        let paths = HostPaths::from_data_dir(&data_dir, data_dir.join("logs")).expect("paths");
        let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
        cfg.keyvault_prefer_hardware = false;
        cfg.harness_registry = harness_reg;
        let host = HeadlessHost::start(cfg).expect("start crash-worker host");

        let (tx, mut rx) = host.open_in_process_channel();
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
            device_assertion: None,
        })
        .await
        .expect("send hello");
        assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));

        let mut buffered: VecDeque<ServerFrame> = VecDeque::new();

        // 会话 B：完成一整轮后卸载排空，确保从 active_dirty_sessions 移除。
        let sid_b = create_session_rpc(&tx, &mut rx, &mut buffered, &workspace, "clean-b").await;
        sub_session_rpc(&tx, "sub-b", &sid_b, None).await;
        send_prompt_rpc(&tx, &mut rx, &mut buffered, &sid_b, "hello clean").await;
        let last_b = wait_turn_done(&mut rx, &mut buffered, "sub-b").await;
        host.app().unload_session(&sid_b).await;
        let ts = host.transcript_store().expect("transcript");
        let mark_b = wait_for_persisted(ts, &sid_b, false, last_b).await;

        // 会话 A：发送阻塞慢提示词，收到首条流式输出且确认落入 active_dirty_sessions 后挂起等待被强杀。
        let sid_a = create_session_rpc(&tx, &mut rx, &mut buffered, &workspace, "dirty-a").await;
        sub_session_rpc(&tx, "sub-a", &sid_a, None).await;
        send_prompt_rpc(&tx, &mut rx, &mut buffered, &sid_a, DIRTY_HOLD_PROMPT).await;
        let last_a = loop {
            let next = if let Some(f) = buffered.pop_front() {
                Some(f)
            } else {
                rx.recv().await
            };
            if let ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } = next.expect("live dirty stream")
                && subscription_id == "sub-a"
                && frame.delta.text_delta.as_deref() == Some("holding-chunk-1")
            {
                break frame.stamp;
            }
        };
        let mark_a = wait_for_persisted(ts, &sid_a, true, last_a).await;
        fs::write(&ids_out, format!("{sid_a}\n{sid_b}")).expect("write ids");
        fs::write(
            ids_out.with_added_extension("points"),
            format!(
                "{} {}\n{} {}\n",
                mark_a.generation.encode_token(),
                mark_a.last_event_seq,
                mark_b.generation.encode_token(),
                mark_b.last_event_seq
            ),
        )
        .expect("save observed watermarks");
        let pending = signal_file.with_added_extension("pending");
        fs::write(&pending, "READY").expect("write signal");
        fs::rename(pending, &signal_file).expect("publish ready");

        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

// 读取真正落盘的水位，不主动排空 A，也不把仅有脏标当作首条输出已落盘。
async fn wait_for_persisted(
    ts: &auriga_transcript_store::TranscriptStore,
    sid: &str,
    dirty: bool,
    observed: auriga_protocol::TimelineEventStamp,
) -> auriga_transcript_store::TranscriptWatermark {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(snap) = ts.recovery_snapshot(sid)
            && snap.is_dirty == dirty
            && let Some(mark) = snap.watermark
            && mark.generation == observed.generation()
            && mark.last_event_seq >= observed.event_seq().get()
            && !mark.has_write_gap
        {
            return mark;
        }
        assert!(
            Instant::now() < deadline,
            "等待真实落盘水位超时，dirty={dirty}"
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
    // 独立工作进程可在已有历史的同一数据根发起不同创建请求。
    let req_id = format!("cr-{}-{title}", std::process::id());
    tx.send(ClientFrame::Command {
        request_id: req_id.clone(),
        command: CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some(title.to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    })
    .await
    .expect("send create");
    while let Some(frame) = rx.recv().await {
        if let ServerFrame::CommandResult {
            request_id,
            outcome,
        } = &frame
            && request_id == &req_id
        {
            match outcome {
                CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(res),
                } => return res.session_id.clone(),
                CommandOutcome::Err { category, .. } => {
                    panic!("DAEM-005 create rejected {category:?}")
                }
                CommandOutcome::Ok { .. } => panic!("unexpected create response"),
            }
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
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    })
    .await
    .expect("send prompt");
    while let Some(frame) = rx.recv().await {
        if let ServerFrame::CommandResult {
            request_id,
            outcome,
        } = &frame
            && request_id == &req_id
        {
            if let CommandOutcome::Err { category, .. } = outcome {
                panic!("DAEM-005 prompt rejected {category:?}");
            }
            return;
        }
        buffered.push_back(frame);
    }
    panic!("prompt channel closed");
}

async fn wait_turn_done(
    rx: &mut tokio::sync::mpsc::Receiver<ServerFrame>,
    buffered: &mut VecDeque<ServerFrame>,
    sub_id: &str,
) -> auriga_protocol::TimelineEventStamp {
    loop {
        let next = if let Some(f) = buffered.pop_front() {
            Some(f)
        } else {
            rx.recv().await
        };
        let frame = next.expect("clean terminal delta");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame: f,
        } = frame
            && subscription_id == sub_id
            && f.delta.item_key.ends_with(":turn_end")
        {
            return f.stamp;
        }
    }
}

// ============================= 纯净 ACP stdio 模拟桩 =============================

/// 跨进程与多线程安全的单次完整字节块追加写入。
///
/// 进程内通过静态互斥锁串行，跨进程通过同目录边车锁文件（`<path>.lock`）调用标准库
/// `File::lock` 获取 OS 级排他锁：既满足 Windows `LockFileEx` 所需读写访问权限，
/// 又避免 Windows 强制字节范围锁阻塞测试进程对目标日志/计数文件的并发只读轮询。
fn append_bytes_locked(path: &Path, bytes: &[u8]) {
    static FILE_APPEND_LOCK: Mutex<()> = Mutex::new(());
    let _guard = FILE_APPEND_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let lock_path = path.with_added_extension("lock");
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .unwrap_or_else(|err| panic!("open mock acp lock {}: {err}", lock_path.display()));
    lock_file
        .lock()
        .unwrap_or_else(|err| panic!("lock mock acp lock {}: {err}", lock_path.display()));
    let write_res = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.flush()));
    let unlock_res = lock_file.unlock();
    write_res.unwrap_or_else(|err| panic!("write mock acp log {}: {err}", path.display()));
    unlock_res.unwrap_or_else(|err| panic!("unlock mock acp lock {}: {err}", lock_path.display()));
}

fn append_line_locked(path: &Path, line: &str) {
    let mut buf = Vec::with_capacity(line.len() + 1);
    buf.extend_from_slice(line.as_bytes());
    buf.push(b'\n');
    append_bytes_locked(path, &buf);
}

fn mock_stdin() -> mpsc::Receiver<String> {
    let (line_tx, line_rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        // 审批回复和回合取消会被内层循环直接消费，在分发前记录一致性测试的受控输入。
        let capture_path = env::var_os("AURIGA_MOCK_ACP_STDIN_LOG").map(PathBuf::from);
        // 仅为计数夹具记录方法，覆盖内层等待和外层循环之间的重复取消。
        let count_input = env::var_os("AURIGA_MOCK_COUNT_DISPATCH").is_some();
        let stdin = std::io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        let mut buf = String::new();
        while reader.read_line(&mut buf).unwrap_or(0) > 0 {
            if let Some(path) = capture_path.as_deref() {
                append_bytes_locked(path, format!("{}\t{buf}", std::process::id()).as_bytes());
            }
            let trimmed = buf.trim().to_owned();
            buf.clear();
            if count_input && let Ok(message) = serde_json::from_str::<Value>(&trimmed) {
                match message["method"].as_str() {
                    Some("session/cancel") => record_counter_event("wire_cancel"),
                    Some("session/new") => record_counter_event("wire_new"),
                    Some("session/prompt") => record_counter_event("wire_prompt"),
                    _ => {}
                }
            }
            if !trimmed.is_empty() && line_tx.send(trimmed).is_err() {
                break;
            }
        }
    });
    line_rx
}

fn record_fixture_launch(variable: &str) {
    if let Some(pid_log) = env::var_os(variable).map(PathBuf::from) {
        let pid = std::process::id();
        let creation = auriga_platform::process::test_current_process_creation().unwrap_or(0);
        append_line_locked(
            &pid_log.with_added_extension("creation"),
            &format!("{pid} {creation}"),
        );
        append_line_locked(&pid_log, &pid.to_string());
    }
}

fn record_mock_pid_log() {
    record_fixture_launch("AURIGA_MOCK_PID_LOG");
    if let Some(spawn_file) = env::var_os("MOCK_ACP_SPAWN_COUNT_FILE").map(PathBuf::from) {
        append_line_locked(&spawn_file, &format!("spawn:{}", std::process::id()));
    }
    if let Some(dump_path) = env::var_os("AURIGA_MOCK_ENV_DUMP_FILE") {
        let path_val = env::var("PATH").unwrap_or_default();
        let marker = env::var("AURIGA_TEST_LOGIN_MARKER").unwrap_or_default();
        let args: Vec<String> = env::args().skip(1).collect();
        let mut env_keys: Vec<String> = env::vars().map(|(k, _)| k).collect();
        env_keys.sort();
        let payload = serde_json::json!({
            "pid": std::process::id(),
            "path": path_val,
            "marker": marker,
            "args": args,
            "env_keys": env_keys,
        });
        let _ = fs::write(dump_path, serde_json::to_vec(&payload).unwrap_or_default());
    }
}

fn run_ipc_workbench_probe() {
    use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
    use auriga_protocol::codec::{encode_frame_bytes, read_frame};
    use auriga_protocol::{ClientKind, SubscriptionTarget, WatchTopic};
    use std::io::Write as _;

    let data_dir = PathBuf::from(env::var_os("AURIGA_PROBE_DATA_DIR").expect("data_dir"));
    let workspace = env::var("AURIGA_PROBE_WORKSPACE").unwrap_or_else(|_| ".".to_owned());
    let mode = env::var("AURIGA_PROBE_MODE").unwrap_or_else(|_| "workbench_session".to_owned());

    if mode == "blob_ingress_spoof" {
        let ingress_ep =
            auriga_node::test_support::blob_ingress::blob_ingress_endpoint_for_data_dir(&data_dir)
                .expect("ep");
        let mut bstream = LocalOwnerStream::connect(&ingress_ep).expect("connect blob ingress");
        let payload = vec![0x5Au8; 512 * 1024];
        let meta = serde_json::json!({
            "blobId": "ab1234567890cdef1234",
            "mediaType": "application/octet-stream",
            "byteLen": payload.len(),
            "ttlSeconds": 120,
            "ownerClientId": "remote:spoofed",
        });
        let meta_bytes = serde_json::to_vec(&meta).expect("meta");
        let len_be = u32::try_from(meta_bytes.len()).expect("u32").to_be_bytes();
        bstream.write_all(&len_be).expect("len");
        bstream.write_all(&meta_bytes).expect("meta");
        bstream.write_all(&payload).expect("body");
        bstream.flush().expect("flush");
        let mut rlen_buf = [0_u8; 4];
        std::io::Read::read_exact(&mut bstream, &mut rlen_buf).expect("resp len");
        let rlen = usize::try_from(u32::from_be_bytes(rlen_buf)).expect("rlen");
        let mut rbuf = vec![0_u8; rlen];
        std::io::Read::read_exact(&mut bstream, &mut rbuf).expect("resp body");
        println!("{}", String::from_utf8_lossy(&rbuf));
        return;
    }

    let client_kind = if env::var("AURIGA_PROBE_KIND").as_deref() == Ok("cli") {
        ClientKind::LocalAdminCli
    } else {
        ClientKind::LocalWorkbench
    };

    let endpoint = LocalOwnerEndpoint::for_data_dir(&data_dir).expect("endpoint");
    let mut stream = LocalOwnerStream::connect(&endpoint).expect("connect local endpoint");
    let hello_bytes = encode_frame_bytes(&ClientFrame::Hello {
        hello: HelloFrame::current(client_kind),
        device_assertion: None,
    })
    .expect("encode hello");
    stream.write_all(&hello_bytes).expect("write hello");
    stream.flush().expect("flush hello");

    let welcome = read_frame::<_, ServerFrame>(&mut stream).expect("read welcome");
    let granted_scope = match &welcome {
        ServerFrame::Welcome { welcome } => format!("{:?}", welcome.granted_scope),
        other => panic!("expected Welcome frame, got {other:?}"),
    };

    let req1 = encode_frame_bytes(&ClientFrame::Command {
        request_id: "probe-create".to_owned(),
        command: CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace,
            harness_id: "mock".to_owned(),
            title: Some("probe".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    })
    .expect("encode create");
    stream.write_all(&req1).expect("write create");
    stream.flush().expect("flush create");
    let create_res = read_frame::<_, ServerFrame>(&mut stream).expect("read create");

    let mut sub_res = Value::Null;
    if mode == "workbench_session" {
        let sub_bytes = encode_frame_bytes(&ClientFrame::Subscribe {
            subscription_id: "probe-watch".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .expect("encode watch");
        stream.write_all(&sub_bytes).expect("write watch");
        stream.flush().expect("flush watch");
        let ack = read_frame::<_, ServerFrame>(&mut stream).expect("read watch ack");
        sub_res = serde_json::json!(format!("{ack:?}"));
    }

    let report = serde_json::json!({
        "grantedScope": granted_scope,
        "createResult": format!("{create_res:?}"),
        "subResult": sub_res,
    });
    println!("{report}");
}

fn dispatch_mock_session_restore(
    method: &str,
    msg: &Value,
    id: Option<&Value>,
    active_session: &mut String,
    stdout: &mut impl Write,
    v2: bool,
    replay: bool,
) -> bool {
    match method {
        "session/resume"
            if env::var("AURIGA_MOCK_UNSUPPORTED_RESUME").as_deref() == Ok("1")
                || env::var("AURIGA_MOCK_FAIL_RESUME_AND_LOAD").as_deref() == Ok("1") =>
        {
            handle_mock_session_resume(msg, id, active_session, stdout);
            false
        }
        "session/load"
            if env::var("AURIGA_MOCK_UNSUPPORTED_EXTERNAL").as_deref() == Ok("1")
                || env::var("AURIGA_MOCK_FAIL_RESUME_AND_LOAD").as_deref() == Ok("1")
                || env::var_os("AURIGA_MOCK_LOAD_UPDATE_COUNT").is_some()
                || env::var_os("AURIGA_MOCK_LOAD_ITEM_BYTES").is_some()
                || env::var_os("AURIGA_MOCK_PREVIEW_ITEMS").is_some()
                || env::var_os("MOCK_ACP_PREVIEW_DELAY_MS").is_some()
                || env::var_os("MOCK_ACP_PREVIEW_HOLD").is_some() =>
        {
            handle_mock_session_load(msg, id, active_session, stdout);
            false
        }
        _ => mock_restore(stdout, method, msg, active_session, v2, replay),
    }
}

fn maybe_exit_on_mock_stderr() {
    if let Ok(stderr_msg) = env::var("MOCK_ACP_EXIT_STDERR")
        && !stderr_msg.is_empty()
    {
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "{stderr_msg}");
        let _ = stderr.flush();
        std::process::exit(1);
    }
}

fn run_mock_acp_stdio(pi_compat_mode: bool) {
    record_mock_pid_log();
    maybe_exit_on_mock_stderr();
    let line_rx = mock_stdin();

    let mut stdout = std::io::stdout();
    let mut seq = 0u64;
    let mut active_session = String::new();
    let new_session_flags = MockNewSessionFlags::from_env(pi_compat_mode);
    let v2 = new_session_flags.v2;
    let replay = env::var_os("AURIGA_MOCK_ACP_REPLAY").is_some();
    let b03_profile = env::var("AURIGA_MOCK_ACP_B03_PROFILE").ok();
    let wire_log_path = env::var_os("AURIGA_MOCK_ACP_WIRE_LOG").map(PathBuf::from);
    let probe_log_path = env::var_os("AURIGA_MOCK_ACP_PROBE_LOG").map(PathBuf::from);
    record_probe_spawn_event(probe_log_path.as_deref());
    let mut initialized = false;
    let mut prompt_seq = 0u64;
    let mut autonomous_active = false;
    let mut restored_child_pending = false;

    while let Ok(raw_line) = line_rx.recv() {
        let Ok(msg) = serde_json::from_str::<Value>(&raw_line) else {
            continue;
        };
        let method = msg["method"].as_str().unwrap_or("");
        record_b03_wire(wire_log_path.as_deref(), method, &msg["params"]);
        record_probe_rpc_event(probe_log_path.as_deref(), method, &msg["params"]);
        let id = msg.get("id");

        match method {
            "initialize" => handle_mock_initialize(
                &msg["params"],
                id,
                &mut stdout,
                v2,
                replay,
                pi_compat_mode,
                b03_profile.as_deref(),
                &mut initialized,
            ),
            "session/new" => handle_mock_session_new(
                &msg,
                id,
                &mut seq,
                &mut active_session,
                &mut stdout,
                initialized,
                new_session_flags,
                b03_profile.as_deref(),
            ),
            "session/set_mode" | "session/set_model" if b03_profile.is_some() => {
                handle_b03_session_config_rpc(
                    &msg,
                    &mut stdout,
                    id,
                    method,
                    b03_profile.as_deref(),
                );
            }
            "session/resume" | "session/load" => {
                restored_child_pending = dispatch_mock_session_restore(
                    method,
                    &msg,
                    id,
                    &mut active_session,
                    &mut stdout,
                    v2,
                    replay,
                );
            }
            "session/close" if v2 => {
                mock_result(&mut stdout, id, &serde_json::json!({}));
            }
            "session/cancel" if autonomous_active => {
                assert_eq!(msg["params"]["sessionId"], active_session);
                assert!(id.is_none());
                mock_cancel_autonomous(&mut stdout, &line_rx, &active_session);
                autonomous_active = false;
            }
            "session/list" => handle_mock_session_list(&msg, id, &mut stdout),
            "session/delete" => handle_mock_session_delete(&msg, id, &mut stdout),
            "session/prompt" => {
                if !dispatch_mock_session_prompt(
                    &msg,
                    id,
                    &active_session,
                    &line_rx,
                    &mut stdout,
                    v2,
                    &mut prompt_seq,
                    &mut autonomous_active,
                    &mut restored_child_pending,
                ) {
                    return;
                }
            }
            _ => mock_unknown_rpc(&mut stdout, id, method),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_mock_session_prompt(
    msg: &Value,
    id: Option<&Value>,
    active_session: &str,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
    v2: bool,
    prompt_seq: &mut u64,
    autonomous_active: &mut bool,
    restored_child_pending: &mut bool,
) -> bool {
    record_counter_event("session_prompt");
    if let Some(capture_path) = env::var_os("AURIGA_MOCK_CAPTURED_PROMPTS_FILE").map(PathBuf::from)
    {
        append_line_locked(&capture_path, &msg.to_string());
    }
    let text = mock_prompt_text(msg);
    if let Ok(stderr_msg) = env::var("MOCK_ACP_PROMPT_EXIT_STDERR")
        && !stderr_msg.is_empty()
    {
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "{stderr_msg}");
        let _ = stderr.flush();
        std::process::exit(1);
    }
    if let Some(rest) = text.strip_prefix("[STDERR_EXIT:")
        && let Some(msg) = rest.strip_suffix(']')
    {
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "{msg}");
        let _ = stderr.flush();
        std::process::exit(1);
    }
    if let Ok(code_raw) = env::var("MOCK_ACP_PROMPT_RPC_ERROR_CODE")
        && let Ok(code) = code_raw.trim().parse::<i64>()
    {
        let err_msg = env::var("MOCK_ACP_PROMPT_RPC_ERROR_MSG")
            .unwrap_or_else(|_| "mock rpc prompt error".to_owned());
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": err_msg }
            }),
        );
        return false;
    }
    if let Some(rest) = text.strip_prefix("[RPC_ERR:")
        && let Some((code_str, err_msg)) = rest.strip_suffix(']').and_then(|s| s.split_once(':'))
        && let Ok(code) = code_str.trim().parse::<i64>()
    {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": err_msg }
            }),
        );
        return false;
    }
    let sid = msg["params"]["sessionId"]
        .as_str()
        .unwrap_or(active_session);
    assert_eq!(sid, active_session);
    if std::mem::take(restored_child_pending) {
        mock_expect_adjacent_child_reply(stdout, line_rx, sid);
    }
    if text == "delegated-child-activity"
        && mock_finish_adjacent_child(stdout, line_rx, sid, id, v2)
    {
        return true;
    }
    if v2 {
        *prompt_seq += 1;
        let message_id = format!("user-{}", *prompt_seq);
        if !handle_v2_prompt(sid, &message_id, text, id, line_rx, stdout) {
            return false;
        }
        mock_after_v2_prompt(stdout, line_rx, sid, text, autonomous_active);
    } else if text == DIRTY_HOLD_PROMPT {
        hold_dirty_until_eof(sid, line_rx, stdout);
    } else {
        handle_mock_prompt(sid, text, id, line_rx, stdout);
    }
    true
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
    if let Some(log_path) = env::var_os("AURIGA_MOCK_RESUME_LOG").map(PathBuf::from) {
        append_line_locked(&log_path, &format!("resume:{req_sid}"));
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

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)]
struct MockNewSessionFlags {
    v2: bool,
    adjacent_child: bool,
    prompt_backlog: bool,
    adjacent_permission: bool,
}

impl MockNewSessionFlags {
    fn from_env(pi_compat_mode: bool) -> Self {
        let prompt_backlog = env::var_os("AURIGA_MOCK_ACP_V2_PROMPT_BACKLOG").is_some();
        let adjacent_permission = env::var_os("AURIGA_MOCK_ACP_V2_ADJACENT_PERMISSION").is_some();
        let tree_v2 = env::var_os("AURIGA_MOCK_ACP_V2_ADJACENT_CHILD").is_some();
        let adjacent_child = tree_v2 || env::var_os("AURIGA_MOCK_ACP_V1_ADJACENT_CHILD").is_some();
        let v2 = !pi_compat_mode
            && (prompt_backlog
                || adjacent_permission
                || tree_v2
                || env::var_os("AURIGA_MOCK_ACP_V2").is_some());
        Self {
            v2,
            adjacent_child,
            prompt_backlog,
            adjacent_permission,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mock_session_new(
    msg: &Value,
    id: Option<&Value>,
    seq: &mut u64,
    active_session: &mut String,
    stdout: &mut impl Write,
    initialized: bool,
    flags: MockNewSessionFlags,
    b03_profile: Option<&str>,
) {
    record_counter_event("session_new");
    assert!(initialized);
    assert_new_session_params(&msg["params"], flags.v2);
    *seq += 1;
    *active_session = format!("mock-native-{}-{}", std::process::id(), *seq);
    if flags.adjacent_child {
        mock_adjacent_child(
            stdout,
            id,
            &serde_json::json!({ "sessionId": *active_session }),
            active_session,
            flags.v2,
        );
        return;
    }
    if b03_profile.is_some() {
        let mut result = serde_json::json!({ "sessionId": *active_session });
        merge_b03_fields(&mut result, b03_profile);
        merge_session_extra_file(&mut result, "AURIGA_MOCK_ACP_NEW_EXTRA_FILE");
        mock_result(stdout, id, &result);
    } else {
        mock_new_session(
            stdout,
            id,
            active_session,
            flags.v2,
            flags.prompt_backlog,
            flags.adjacent_permission,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mock_initialize(
    params: &Value,
    id: Option<&Value>,
    stdout: &mut impl Write,
    v2: bool,
    replay: bool,
    pi_compat_mode: bool,
    b03_profile: Option<&str>,
    initialized: &mut bool,
) {
    record_counter_event("initialize");
    assert!(!*initialized, "initialize must only be sent once");
    *initialized = true;
    if let Ok(delay_raw) = env::var("AURIGA_MOCK_ACP_INIT_DELAY_MS")
        && let Ok(delay_ms) = delay_raw.trim().parse::<u64>()
        && delay_ms > 0
    {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
    if env::var_os("AURIGA_MOCK_ACP_INIT_UNSUPPORTED").is_some() {
        write_json(
            stdout,
            &serde_json::json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"SYN_RECOVERY_PRIVATE"}}),
        );
        return;
    }
    if let Ok(fail_mode) = env::var("AURIGA_MOCK_ACP_INIT_FAIL") {
        let mode = fail_mode.trim();
        if !mode.is_empty() {
            if mode.eq_ignore_ascii_case("exit") {
                let mut stderr = std::io::stderr();
                let _ = writeln!(stderr, "mock initialize forced exit");
                let _ = stderr.flush();
                std::process::exit(1);
            }
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32000, "message": "mock initialize error" }
                }),
            );
            return;
        }
    }
    let mut result = mock_init(params, v2, replay, pi_compat_mode);
    if env::var_os("AURIGA_MOCK_ACP_CAPS_IN_INIT").is_some() {
        merge_b03_fields(&mut result, b03_profile);
    }
    merge_dynamic_models_file(&mut result);
    mock_result(stdout, id, &result);
}

fn record_b03_wire(wire_log_path: Option<&Path>, method: &str, params: &Value) {
    if let Some(lp) = wire_log_path
        && !method.is_empty()
    {
        append_line_locked(lp, &format!("RPC:{method}:{params}"));
    }
}

fn record_probe_spawn_event(probe_log_path: Option<&Path>) {
    let Some(lp) = probe_log_path else {
        return;
    };
    let cwd = env::current_dir()
        .ok()
        .map(|p| {
            auriga_platform::paths::canonicalize_workspace_path(&p)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let mut entry = serde_json::json!({
        "event": "spawn",
        "pid": std::process::id(),
        "created": auriga_platform::process::test_current_process_creation(),
        "cwd": cwd,
        "argCount": env::args_os().skip(1).count(),
    });
    if env::var_os("AURIGA_MOCK_ACP_STDIN_LOG").is_some() {
        entry["args"] = serde_json::json!(env::args().skip(1).collect::<Vec<_>>());
        entry["environmentMatches"] = serde_json::json!(
            env::var_os("AURIGA_LOCAL_IPC_ENDPOINT").is_none()
                && env::var("AURIGA_TEST_OVERRIDE").as_deref() == Ok("hdzoverride")
                && env::var("AURIGA_TEST_PASSTHROUGH").as_deref() == Ok("hdz透传")
        );
    }
    append_line_locked(lp, &entry.to_string());
}

fn record_probe_rpc_event(probe_log_path: Option<&Path>, method: &str, params: &Value) {
    let Some(lp) = probe_log_path else {
        return;
    };
    if method.is_empty() {
        return;
    }
    let entry = serde_json::json!({
        "event": "rpc",
        "pid": std::process::id(),
        "method": method,
        "params": params,
    });
    append_line_locked(lp, &entry.to_string());
}

fn merge_dynamic_models_file(result: &mut Value) {
    let Some(path) = env::var_os("AURIGA_MOCK_ACP_DYNAMIC_MODELS_FILE") else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(Value::Object(extra_obj)) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    if let Some(obj) = result.as_object_mut() {
        for (k, v) in extra_obj {
            obj.insert(k, v);
        }
    }
}

fn merge_b03_fields(result: &mut Value, profile: Option<&str>) {
    if let Some(p) = profile
        && let Some(obj) = result.as_object_mut()
        && let Some(extra_obj) = b03_acp_session_config_fields(p).as_object()
    {
        for (k, v) in extra_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
}

fn handle_b03_session_config_rpc(
    msg: &Value,
    stdout: &mut impl Write,
    id: Option<&Value>,
    method: &str,
    profile: Option<&str>,
) {
    if (method == "session/set_mode" && profile == Some("agy_unsupported_set"))
        || (method == "session/set_model" && profile == Some("agy_partial_model_fail"))
    {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method rejected: {method} DCR_NATIVE_PRIVATE") }
            }),
        );
    } else {
        if method == "session/set_mode"
            && let Some(persist_path) = env::var_os("AURIGA_MOCK_ACP_PERSIST_MODE_FILE")
            && let Some(mode_id) = msg["params"]["modeId"].as_str()
            && let Some(prof) = profile
        {
            let mut state_val = b03_acp_session_config_fields(prof);
            if let Some(modes_obj) = state_val.get_mut("modes").and_then(Value::as_object_mut) {
                modes_obj.insert(
                    "currentModeId".to_owned(),
                    Value::String(mode_id.to_owned()),
                );
            }
            let _ = fs::write(persist_path, state_val.to_string());
        }
        mock_result(stdout, id, &serde_json::json!({ "ok": true }));
    }
}

fn b03_acp_session_config_fields(profile: &str) -> Value {
    match profile {
        "config-only" => serde_json::json!({
            "configOptions": [{"category":"mode","type":"select","id":"workflow",
                "currentValue":"work","options":[{"value":"work"},{"value":"plan"}]}]
        }),
        "agy" | "agy_unsupported_set" | "agy_partial_model_fail" => serde_json::json!({
            "models": {
                "currentModelId": "gemini-3.1-pro",
                "availableModels": [
                    { "modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                    { "modelId": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" }
                ],
                "xOrder": 9_007_199_254_740_995_u64
            },
            "modes": {
                "currentModeId": "edit",
                "availableModes": [
                    { "id": "plan", "name": "Plan Mode" },
                    { "id": "edit", "name": "Edit Mode" },
                    { "id": "bypass-all", "name": "Bypass All" }
                ]
            }
        }),
        "pi" => serde_json::json!({
            "models": {
                "currentModelId": "claude-sonnet-4",
                "availableModels": [
                    { "modelId": "claude-sonnet-4", "name": "Claude Sonnet 4" },
                    { "modelId": "claude-opus-4", "name": "Claude Opus 4" }
                ]
            }
        }),
        _ => serde_json::json!({}),
    }
}

fn mock_unknown_rpc(stdout: &mut impl Write, id: Option<&Value>, method: &str) {
    if let Some(id) = id {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        );
    }
}

fn mock_finish_adjacent_child(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
    id: Option<&Value>,
    v2: bool,
) -> bool {
    mock_expect_adjacent_child_reply(stdout, line_rx, sid);
    if !v2 {
        mock_result(stdout, id, &serde_json::json!({ "stopReason": "end_turn" }));
    }
    !v2
}

fn mock_init(params: &Value, v2: bool, replay: bool, pi_compat_mode: bool) -> Value {
    if let Some(cap_path) = env::var_os("AURIGA_MOCK_CAPTURE_INITIALIZE_FILE").map(PathBuf::from) {
        append_line_locked(&cap_path, &params.to_string());
    }
    if pi_compat_mode {
        assert_eq!(params["protocolVersion"], 2);
        serde_json::json!({
            "protocolVersion": 1,
            "agentInfo": { "name": "pi-agent" },
            "agentCapabilities": {}
        })
    } else {
        mock_initialize_result(params, v2, replay)
    }
}

fn mock_prompt_text(msg: &Value) -> &str {
    let text = msg["params"]["prompt"][0]["text"].as_str().unwrap_or("");
    assert_ne!(
        text, "cancelled-deferred-prompt",
        "host sent a cancelled local prompt"
    );
    text
}

fn mock_after_v2_prompt(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
    text: &str,
    autonomous_active: &mut bool,
) {
    match text {
        "start-autonomous-after-turn" => {
            wait_v2_gate(text);
            *autonomous_active = true;
            v2_state(stdout, sid, "running", None);
            v2_text(stdout, sid, "autonomous-started");
        }
        "start-autonomous-approval" => mock_autonomous_approval(stdout, line_rx, sid),
        "start-autonomous-deferred-cancel" => mock_autonomous_deferred_cancel(stdout, line_rx, sid),
        "start-autonomous-drain-watchdog" => mock_autonomous_drain_watchdog(stdout, line_rx, sid),
        "start-autonomous-drain-approval" => mock_autonomous_drain_approval(stdout, line_rx, sid),
        _ => {}
    }
}

fn mock_cancel_autonomous(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    session_id: &str,
) {
    record_counter_event("session_cancel_autonomous");
    wait_v2_gate("finish-autonomous-cancel");
    assert!(
        matches!(
            line_rx.recv_timeout(Duration::from_millis(250)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ),
        "host sent the next prompt before autonomous activity reached idle"
    );
    v2_state(stdout, session_id, "idle", Some(Value::from("cancelled")));
}

fn mock_autonomous_approval(stdout: &mut impl Write, line_rx: &mpsc::Receiver<String>, sid: &str) {
    wait_v2_gate("start-autonomous-approval");
    v2_state(stdout, sid, "requires_action", None);
    let id = Value::from("autonomous-approval");
    v2_approval(stdout, sid, &id, "autonomous-write-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id));
    v2_text(stdout, sid, "autonomous-selected-on-wire");
    wait_v2_gate("finish-autonomous-approval");
    assert!(matches!(line_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
}

fn mock_autonomous_deferred_cancel(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
) {
    wait_v2_gate("start-autonomous-deferred-cancel");
    v2_state(stdout, sid, "running", None);
    v2_text(stdout, sid, "autonomous-started");
    let cancel = read_mock_rpc(line_rx);
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], sid);
    assert!(cancel.get("id").is_none());
    record_counter_event("session_cancel_autonomous");
    v2_text(stdout, sid, "autonomous-cancel-on-wire");
    wait_v2_gate("finish-autonomous-deferred-cancel");
    v2_state(stdout, sid, "idle", Some(Value::from("cancelled")));
}

fn mock_autonomous_drain_watchdog(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
) {
    wait_v2_gate("start-autonomous-drain-watchdog");
    v2_state(stdout, sid, "running", None);
    v2_text(stdout, sid, "drain-started|");
    for idx in 0..4 {
        std::thread::sleep(Duration::from_millis(520));
        assert!(matches!(line_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        v2_text(stdout, sid, &format!("drain-step-{idx}|"));
    }
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
}

fn mock_autonomous_drain_approval(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
) {
    wait_v2_gate("start-autonomous-drain-approval");
    v2_state(stdout, sid, "requires_action", None);
    let id = Value::from("drain-susp-appr");
    v2_approval(stdout, sid, &id, "drain-susp-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id));
    std::thread::sleep(Duration::from_millis(400));
    v2_text(stdout, sid, "drain-approved-step");
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
}

fn assert_new_session_params(params: &Value, v2: bool) {
    assert!(params["cwd"].is_string());
    if v2 {
        assert!(params.get("mcpServers").is_none());
    } else {
        assert_eq!(params["mcpServers"], serde_json::json!([]));
    }
}

fn mock_new_session(
    stdout: &mut impl Write,
    id: Option<&Value>,
    session_id: &str,
    v2: bool,
    prompt_backlog: bool,
    adjacent_permission: bool,
) {
    if prompt_backlog {
        // Fill the driver queue before its consumer can start on session/new.
        v2_background_updates(stdout, session_id, 256);
    }
    let result = serde_json::json!({ "sessionId": session_id });
    if adjacent_permission {
        let mut frames = Vec::new();
        mock_result(&mut frames, id, &result);
        v2_approval(
            &mut frames,
            session_id,
            &Value::from(NEW_PERMISSION_ID),
            "new-root-tool",
        );
        stdout
            .write_all(&frames)
            .expect("write adjacent session/new frames");
        stdout.flush().expect("flush adjacent session/new frames");
    } else {
        mock_result(stdout, id, &result);
    }
    if prompt_backlog {
        // Keep old events pending while the host binds the session and submits.
        v2_background_updates(stdout, session_id, 32);
    }
    if v2 {
        v2_state(stdout, session_id, "idle", None);
    }
}

fn mock_adjacent_child(
    stdout: &mut impl Write,
    id: Option<&Value>,
    result: &Value,
    root: &str,
    v2: bool,
) {
    const CHILD: &str = "startup-child";
    let permission_id = Value::from("startup-child-approval-id");
    let mut frames = Vec::new();
    mock_result(&mut frames, id, result);
    let delegation = if v2 {
        serde_json::json!({
            "sessionUpdate": "subagent_update", "sessionId": CHILD, "title": "Startup child",
            "capabilities": {}
        })
    } else {
        serde_json::json!({
            "sessionUpdate": "subagent_delegated", "delegationId": "startup-delegation",
            "subagentSessionId": null, "childSessionId": " startup-child ",
            "parentSessionId": root, "title": "Startup child"
        })
    };
    v2_update(&mut frames, root, &delegation);
    let tool_call =
        serde_json::json!({ "toolCallId": "startup-child-tool", "toolName": "write_file" });
    let mut params = serde_json::json!({
        "sessionId": CHILD,
        "options": [
            { "optionId": "reject", "kind": "reject_once", "name": "Reject" },
            { "optionId": "second-option", "kind": "allow_once", "name": "Allow once" }
        ]
    });
    if v2 {
        params["title"] = Value::from("Write demo file");
        params["subject"] = serde_json::json!({ "type": "tool_call", "toolCall": tool_call });
    } else {
        params["toolCall"] = tool_call;
    }
    write_json(
        &mut frames,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": permission_id, "method": "session/request_permission", "params": params
        }),
    );
    stdout
        .write_all(&frames)
        .expect("write startup child batch");
    stdout.flush().expect("flush startup child batch");
}

fn mock_expect_adjacent_child_reply(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    root: &str,
) {
    let permission_id = Value::from("startup-child-approval-id");
    assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&permission_id));
    emit_scoped_chunk(
        stdout,
        "startup-child",
        "startup-child-message",
        "child-selected-on-wire",
        true,
    );
    emit_scoped_chunk(
        stdout,
        root,
        "startup-root-message",
        "root-after-child-selection",
        true,
    );
}

fn mock_result(stdout: &mut impl Write, id: Option<&Value>, result: &Value) {
    write_json(
        stdout,
        &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
    );
}

fn mock_initialize_result(params: &Value, v2: bool, replay: bool) -> Value {
    assert_eq!(params["protocolVersion"], 2);
    let agent_name = env::var("AURIGA_MOCK_AGENT_NAME").unwrap_or_else(|_| "mock-acp".to_owned());
    let agent_ver = env::var("AURIGA_MOCK_AGENT_VERSION").unwrap_or_else(|_| "1".to_owned());
    let info = serde_json::json!({ "name": agent_name, "version": agent_ver });
    let custom_prompt_caps = env::var("AURIGA_MOCK_PROMPT_CAPS_JSON")
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    let list_sessions = env::var("AURIGA_MOCK_ACP_LIST_SESSIONS").is_ok_and(|v| v == "1");
    if v2 {
        assert!(params["info"]["name"].is_string());
        assert!(params["info"]["version"].is_string());
        assert!(params.get("clientInfo").is_none());
        assert!(params.get("clientCapabilities").is_none());
        if env::var_os("AURIGA_MOCK_ACP_NO_RESUME_SESSION").is_some() {
            let mut capabilities = serde_json::json!({ "loadSession": true });
            if let Some(prompt_caps) = custom_prompt_caps {
                capabilities["promptCapabilities"] = prompt_caps;
            }
            return serde_json::json!({
                "protocolVersion": 2,
                "info": info,
                "agentCapabilities": capabilities
            });
        }
        let mut session_obj = serde_json::Map::new();
        if list_sessions {
            session_obj.insert("list".to_owned(), serde_json::json!({}));
        }
        let mut capabilities = serde_json::json!({ "session": Value::Object(session_obj) });
        if let Some(prompt_caps) = custom_prompt_caps {
            capabilities["promptCapabilities"] = prompt_caps;
        }
        return serde_json::json!({ "protocolVersion": 2, "info": info, "capabilities": capabilities });
    }
    let no_load = env::var("AURIGA_MOCK_ACP_NO_LOAD_SESSION").is_ok_and(|v| v == "1");
    let mut capabilities = serde_json::json!({ "loadSession": !no_load });
    let mut session_caps = serde_json::Map::new();
    if !replay && env::var_os("AURIGA_MOCK_ACP_NO_RESUME_SESSION").is_none() {
        session_caps.insert("resume".to_owned(), serde_json::json!({}));
    }
    if list_sessions {
        session_caps.insert("list".to_owned(), serde_json::json!({}));
    }
    if !session_caps.is_empty() {
        capabilities["sessionCapabilities"] = Value::Object(session_caps);
    }
    if let Some(prompt_caps) = custom_prompt_caps {
        capabilities["promptCapabilities"] = prompt_caps;
    }
    serde_json::json!({ "protocolVersion": 1, "agentInfo": info, "agentCapabilities": capabilities })
}

fn merge_session_extra_file(result: &mut Value, key: &str) {
    let Some(path) = env::var_os(key) else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(Value::Object(extra_obj)) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    if let Some(obj) = result.as_object_mut() {
        for (k, v) in extra_obj {
            obj.insert(k, v);
        }
    }
}

fn mock_restore(
    stdout: &mut impl Write,
    method: &str,
    msg: &Value,
    active_session: &mut String,
    v2: bool,
    replay: bool,
) -> bool {
    let load = method == "session/load";
    let id = msg.get("id");
    if let Some(path) = env::var_os("AURIGA_MOCK_RESTORE_FAULT")
        && let Ok(fault) = std::fs::read_to_string(path)
        && (!load || fault == "both")
    {
        record_counter_event(if load { "load_failed" } else { "resume_failed" });
        if fault == "timeout" {
            // 保持连接可用但不回复本次方法，直到宿主主动关闭。
            return false;
        }
        if fault == "disconnect" {
            std::process::exit(0);
        }
        let code = fault.parse::<i64>().unwrap_or(-32601);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": code, "message": "SYN_RECOVERY_PRIVATE" }
            }),
        );
        return false;
    }
    if !load && replay {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": "Resume unsupported" }
            }),
        );
        return false;
    }
    record_counter_event(if load {
        "session_load"
    } else {
        "session_resume"
    });
    assert!(msg["params"]["cwd"].is_string());
    if load && !v2 {
        assert_eq!(msg["params"]["mcpServers"], serde_json::json!([]));
    }
    let sid = msg["params"]["sessionId"].as_str().unwrap_or("missing");
    sid.clone_into(active_session);
    if load && replay {
        for _ in 0..300 {
            emit_chunk(stdout, sid, "replayed-history");
        }
    }
    if let Some(log_path) = env::var_os("AURIGA_MOCK_RESUME_LOG").map(PathBuf::from) {
        append_line_locked(&log_path, &format!("resume:{sid}"));
    }
    let mut result = serde_json::json!({});
    merge_session_extra_file(&mut result, "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE");
    if load && replay {
        mock_adjacent_child(stdout, id, &result, sid, v2);
        true
    } else {
        mock_result(stdout, id, &result);
        false
    }
}

fn mock_expect_adjacent_permission_reply(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
) {
    assert_eq!(
        read_mock_rpc(line_rx),
        v2_selected_reply(&Value::from(NEW_PERMISSION_ID))
    );
    v2_text(stdout, sid, "new-permission-selected-on-wire");
}

fn mock_expect_foreign_cancellations(
    stdout: &mut impl Write,
    line_rx: &mpsc::Receiver<String>,
    sid: &str,
) {
    v2_update(
        stdout,
        "unowned-parent",
        &serde_json::json!({ "sessionUpdate": "subagent_update", "sessionId": "child-session" }),
    );
    let id = Value::from("child-approval-original-id");
    v2_approval(stdout, "child-session", &id, "child-write-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_cancelled_reply(&id));
    let blank_id = Value::from("blank-session-approval");
    v2_approval(stdout, " ", &blank_id, "blank-session-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_cancelled_reply(&blank_id));
    v2_text(stdout, sid, "child-cancelled-on-wire");
}

fn emit_standard_child_terminal(stdout: &mut impl Write, sid: &str) {
    v2_state(stdout, "startup-child", "running", None);
    v2_state(
        stdout,
        "startup-child",
        "idle",
        Some(Value::from("end_turn")),
    );
    let finished = serde_json::json!({
        "sessionUpdate": "subagent_update", "sessionId": "startup-child",
        "state": { "state": "idle", "stopReason": "end_turn" }
    });
    v2_update(stdout, sid, &finished);
    v2_update(stdout, sid, &finished);
    v2_user(stdout, "startup-child", "", false);
}

fn handle_v2_prompt(
    sid: &str,
    message_id: &str,
    scenario: &str,
    id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) -> bool {
    let send_ack = |stdout: &mut _| v2_ack(stdout, id, message_id);
    let ack_late = is_v2_ack_late(scenario);
    if let Some(connected) = v2_initial_response(stdout, sid, id, message_id, scenario, ack_late) {
        return connected;
    }

    v2_state(stdout, sid, "idle", Some(Value::from("cancelled")));
    emit_v2_scenario_prelude(stdout, sid, message_id, scenario);
    if scenario == "delegated-child-activity" {
        emit_standard_child_terminal(stdout, sid);
    }
    if handle_wp2_v2_watchdog_scenario(stdout, sid, scenario)
        || handle_wp2_v2_approval_scenario(stdout, sid, line_rx, scenario)
        || handle_wp2_v2_delegation_scenario(stdout, sid, line_rx, scenario)
    {
        return true;
    }
    if matches!(scenario, "late-ack" | "foreign-idle") {
        v2_state(
            stdout,
            "foreign-session",
            "idle",
            Some(Value::from("cancelled")),
        );
    }
    if scenario == "foreign-permission" {
        mock_expect_foreign_cancellations(stdout, line_rx, sid);
    }
    if scenario == "finish-after-new-permission" {
        mock_expect_adjacent_permission_reply(stdout, line_rx, sid);
    }
    if matches!(
        scenario,
        "approval-pair" | "approval-timeout" | "approval-cancel-wins"
    ) && !v2_handle_approvals(stdout, sid, line_rx, scenario)
    {
        return true;
    }
    if handle_agy_guardrail_v2_scenario(stdout, sid, scenario) {
        return true;
    }
    if matches!(scenario, "cancel-before" | "cancel-after" | "cancel-early") {
        v2_handle_run_cancel(stdout, sid, id, line_rx, ack_late);
        return true;
    }
    v2_text(stdout, sid, "assistant-part-1");
    v2_text(stdout, sid, "assistant-part-2");
    if scenario == "ack-first" {
        wait_v2_gate("finish-ack-first");
    }
    if scenario == "foreign-idle" {
        return true;
    }
    let stop = match scenario {
        "stop-error" => Some(Value::from("error")),
        "stop-missing" => None,
        "stop-null" => Some(Value::Null),
        "stop-unknown" => Some(Value::from("new-stop-reason")),
        _ => Some(Value::from("end_turn")),
    };
    v2_state(stdout, sid, "idle", stop);
    v2_state(stdout, sid, "idle", Some(Value::from("cancelled")));
    if scenario == "late-ack" {
        v2_text(stdout, sid, "terminal-before-ack");
        wait_v2_gate("release-late-ack");
        send_ack(stdout);
    } else if scenario == "no-ack" {
        v2_text(stdout, sid, "terminal-without-ack");
        // A late response on an invalidated connection must never be observed by the next turn.
        let _ = line_rx.recv_timeout(Duration::from_secs(6));
        record_counter_event("attempted_stale_ack");
        send_ack(stdout);
        v2_text(stdout, sid, "stale-assistant-text");
        v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
    }
    true
}

fn v2_initial_response(
    stdout: &mut impl Write,
    sid: &str,
    id: Option<&Value>,
    message_id: &str,
    scenario: &str,
    ack_late: bool,
) -> Option<bool> {
    if matches!(scenario, "bad-ack" | "v1-ack") {
        let result = if scenario == "bad-ack" {
            serde_json::json!({})
        } else {
            serde_json::json!({ "stopReason": "end_turn" })
        };
        write_json(
            stdout,
            &serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        );
        return Some(true);
    }
    if scenario == "close-before" {
        return Some(false);
    }
    if !ack_late {
        v2_ack(stdout, id, message_id);
    }
    match scenario {
        "close-after" => {
            v2_user(stdout, sid, message_id, false);
            v2_state(stdout, sid, "running", None);
            v2_text(stdout, sid, "active-before-close");
            wait_v2_gate("close-active");
            Some(false)
        }
        "bad-state" => {
            v2_update(
                stdout,
                sid,
                &serde_json::json!({ "sessionUpdate": "state_update", "state": 4 }),
            );
            Some(true)
        }
        "bad-envelope" => {
            write_json(
                stdout,
                &serde_json::json!({ "jsonrpc": "not-json-rpc", "method": "session/update" }),
            );
            Some(true)
        }
        "oversized" => {
            let block = [b'x'; 4096];
            for _ in 0..=1024 {
                if stdout.write_all(&block).is_err() {
                    break;
                }
            }
            let _ = stdout.flush();
            Some(true)
        }
        "soft-cancel-hang" => v2_run_soft_cancel_hang(stdout, sid, message_id),
        "acp029-ansi-dup-delegation" => {
            Some(v2_run_acp029_ansi_dup_delegation(stdout, sid, message_id))
        }
        "b05-plan-checklist-r1" | "b05-plan-checklist-r2" => Some(
            v2_run_b05_plan_checklist_scenario(stdout, sid, message_id, scenario),
        ),
        "d8-mid-turn-resume-gate" => {
            v2_user(stdout, sid, message_id, false);
            v2_state(stdout, sid, "running", None);
            v2_text(stdout, sid, "d8-first-chunk|");
            wait_v2_gate("emit-second-chunk");
            v2_text(stdout, sid, "d8-second-chunk");
            wait_v2_gate("finish-turn");
            v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
            Some(true)
        }
        _ => None,
    }
}

fn v2_run_b05_plan_checklist_scenario(
    stdout: &mut impl Write,
    sid: &str,
    message_id: &str,
    scenario: &str,
) -> bool {
    v2_user(stdout, sid, message_id, false);
    v2_state(stdout, sid, "running", None);
    if scenario == "b05-plan-checklist-r1" {
        // 1) 未绑定外部 sessionId 噪声（必须丢弃）
        v2_update(
            stdout,
            "foreign-unbound-session",
            &serde_json::json!({
                "sessionUpdate": "plan",
                "title": "FOREIGN_ACP_MUST_DROP",
                "entries": [
                    { "content": "FOREIGN_ACP_STEP_DROP", "status": "in_progress" }
                ]
            }),
        );
        // 2) v1 扁平 plan 通知（含 todo / in_progress / 未知状态）
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan",
                "title": "ACP_PLAN_TITLE_SENTINEL_R1",
                "entries": [
                    { "id": "e1", "content": "ACP_STEP_1_SENTINEL", "status": "todo" },
                    { "content": { "type": "text", "text": "ACP_STEP_2_SENTINEL" }, "status": "in_progress" },
                    { "content": "ACP_STEP_3_SENTINEL", "status": "future_acp_state" }
                ]
            }),
        );
        // 3) v2 嵌套 plan_update 覆写为全完成（is_complete = true）
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan_update",
                "plan": {
                    "type": "items",
                    "title": "ACP_PLAN_TITLE_SENTINEL_R1",
                    "entries": [
                        { "id": "e1", "content": "ACP_STEP_1_SENTINEL", "status": "done" },
                        { "id": "e2", "content": "ACP_STEP_2_SENTINEL", "status": "completed" }
                    ]
                }
            }),
        );
        // 4) 显式空数组清空，验证回落为 items: [] 与 is_complete = false
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan_update",
                "plan": { "type": "items", "entries": [] }
            }),
        );
        // 5) Markdown checklist 格式 plan 通知（最终定稿）
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan",
                "plan": {
                    "type": "markdown",
                    "title": "ACP_MD_TITLE_SENTINEL",
                    "content": "- [x] ACP_MD_DONE_SENTINEL\n- [ ] ACP_MD_TODO_SENTINEL"
                }
            }),
        );
        // 6) 无结构化条目的非 checklist 纯文本 plan，验证安全回退 ReasoningBlock
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan",
                "itemKey": "legacy-plain-plan",
                "isComplete": true,
                "text": "legacy-plain-plan-text"
            }),
        );
    } else {
        v2_update(
            stdout,
            sid,
            &serde_json::json!({
                "sessionUpdate": "plan_update",
                "plan": {
                    "title": "ACP_PLAN_TITLE_SENTINEL_R2",
                    "entries": [
                        { "id": "r2-1", "content": "ACP_R2_STEP_SENTINEL", "status": "completed" }
                    ]
                }
            }),
        );
    }
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
    true
}

fn v2_run_soft_cancel_hang(stdout: &mut impl Write, sid: &str, message_id: &str) -> Option<bool> {
    v2_user(stdout, sid, message_id, false);
    v2_state(stdout, sid, "running", None);
    if let Ok(exe) = env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--role=grandchild-sleep")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(gate_dir) = env::var_os("AURIGA_MOCK_ACP_GATE_DIR") {
            let pid_file = PathBuf::from(gate_dir).join("grandchild.pid");
            cmd.env("AURIGA_GRANDCHILD_PID_FILE", pid_file);
        }
        let _ = cmd.spawn();
    }
    v2_text(stdout, sid, "hanging-turn-started");
    // 故意忽略后续所有 stdin 通知（含 session/cancel）并阻塞保持进程树存活，验证后台泵宽限强杀。
    loop {
        std::thread::sleep(Duration::from_secs(30));
    }
}

fn v2_run_acp029_ansi_dup_delegation(stdout: &mut impl Write, sid: &str, message_id: &str) -> bool {
    v2_user(stdout, sid, message_id, false);
    v2_state(stdout, sid, "running", None);
    let huge_ansi = format!(
        r#"{{"sessionUpdate":"tool_call_update","toolCallId":"tc-ansi","content":{{"text":"\u001b[38;5;196m{}\u4e2d\u001b[0m"}}}}"#,
        "A".repeat(64 * 1024)
    );
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": serde_json::value::RawValue::from_string(huge_ansi).expect("raw huge ansi"),
            }
        }),
    );
    let dup_subagent = format!(
        r#"{{"sessionUpdate":"agent_message_chunk","meta":{{"sessionUpdate":"tool_call"}},"content":{{"text":"\u001b[32m{}\u001b[0m"}},"\u0073essionUpdate":"\u0073ubagent_update","sessionId":"ansi-dup-child","title":"ANSI Dup Child","state":{{"state":"running"}}}}"#,
        "B".repeat(32 * 1024)
    );
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": sid,
                "update": serde_json::value::RawValue::from_string(dup_subagent).expect("raw dup subagent"),
            }
        }),
    );
    v2_text(stdout, "ansi-dup-child", "ansi-dup-child-ok");
    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "ansi-dup-child",
            "state": { "state": "idle", "stopReason": "end_turn" }
        }),
    );
    v2_text(stdout, sid, "ansi-dup-root-ok");
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
    true
}

fn v2_handle_approvals(
    stdout: &mut impl Write,
    sid: &str,
    line_rx: &mpsc::Receiver<String>,
    scenario: &str,
) -> bool {
    let first_id = Value::from("first-approval");
    v2_approval(stdout, sid, &first_id, "first-tool");
    if scenario == "approval-timeout" {
        if let Ok(line) = line_rx.recv_timeout(Duration::from_secs(6)) {
            let reply: Value = serde_json::from_str(&line).expect("valid timeout response");
            assert_eq!(reply, v2_cancelled_reply(&first_id));
        }
        return false;
    }
    if scenario == "approval-pair" {
        v2_approval(stdout, sid, &Value::from(9002), "second-tool");
    }
    wait_v2_gate("cancel-approval");
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "method": "$/cancel_request", "params": { "requestId": first_id }
        }),
    );
    assert_eq!(read_mock_rpc(line_rx), v2_cancelled_reply(&first_id));
    v2_text(stdout, sid, "first-cancelled-on-wire");
    if scenario == "approval-cancel-wins" {
        wait_v2_gate("finish-approval-cancel-wins");
        assert!(matches!(line_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        return true;
    }
    assert_eq!(
        read_mock_rpc(line_rx),
        v2_selected_reply(&Value::from(9002))
    );
    v2_text(stdout, sid, "second-selected-on-wire");
    true
}

fn is_v2_ack_late(scenario: &str) -> bool {
    matches!(
        scenario,
        "late-ack"
            | "no-ack"
            | "close-before"
            | "cancel-before"
            | "cancel-early"
            | "approval-timeout"
    )
}

fn emit_v2_scenario_prelude(stdout: &mut impl Write, sid: &str, message_id: &str, scenario: &str) {
    if matches!(scenario, "late-ack" | "autonomous" | "foreign-idle") {
        v2_state(stdout, "foreign-session", "running", None);
        v2_state(
            stdout,
            "foreign-session",
            "idle",
            Some(Value::from("cancelled")),
        );
    }
    if scenario == "autonomous" {
        v2_state(stdout, sid, "running", None);
        v2_user(stdout, sid, "foreign-insertion", false);
        v2_user(stdout, "foreign-session", message_id, false);
        v2_state(stdout, sid, "idle", Some(Value::from("cancelled")));
        v2_text(stdout, sid, "autonomous-observed");
        wait_v2_gate("autonomous-release");
    }
    if scenario == "late-ack" {
        v2_state(stdout, sid, "requires_action", None);
        v2_user(stdout, sid, message_id, true);
    } else {
        if !matches!(scenario, "cancel-before" | "cancel-early") {
            v2_user(stdout, sid, message_id, false);
        }
        v2_state(stdout, sid, "running", None);
    }
}

fn handle_wp2_v2_watchdog_scenario(stdout: &mut impl Write, sid: &str, scenario: &str) -> bool {
    if scenario != "acp022-v2-long-turn" {
        return false;
    }
    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "watch-child",
            "title": "Watchdog child",
            "state": { "state": "running" }
        }),
    );
    for idx in 0..5 {
        std::thread::sleep(Duration::from_millis(450));
        if idx == 1 {
            // 合法根状态通知（无事件产出）也必须重置看门狗。
            v2_state(stdout, sid, "running", None);
        } else if idx == 3 {
            v2_text(stdout, "watch-child", "child-progress|");
        } else {
            v2_text(stdout, sid, &format!("v2-step-{idx}|"));
        }
    }
    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "watch-child",
            "title": "Watchdog child",
            "state": { "state": "idle", "stopReason": "end_turn" }
        }),
    );
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
    true
}

fn handle_wp2_v2_approval_scenario(
    stdout: &mut impl Write,
    sid: &str,
    line_rx: &mpsc::Receiver<String>,
    scenario: &str,
) -> bool {
    match scenario {
        "acp023-v2-root-approval-normal" => {
            v2_state(stdout, sid, "requires_action", None);
            let id = Value::from("root-susp-appr");
            v2_approval(stdout, sid, &id, "root-susp-tool");
            assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id));
            std::thread::sleep(Duration::from_millis(450));
            v2_text(stdout, sid, "v2-root-resumed");
            v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
            true
        }
        "acp023-v2-child-approval-normal" => {
            v2_update(
                stdout,
                sid,
                &serde_json::json!({
                    "sessionUpdate": "subagent_update",
                    "sessionId": "susp-child",
                    "title": "Suspended child",
                    "state": { "state": "running" }
                }),
            );
            let id = Value::from("child-susp-appr");
            v2_approval(stdout, "susp-child", &id, "child-susp-tool");
            assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id));
            std::thread::sleep(Duration::from_millis(450));
            v2_text(stdout, "susp-child", "child-resumed");
            v2_update(
                stdout,
                sid,
                &serde_json::json!({
                    "sessionUpdate": "subagent_update",
                    "sessionId": "susp-child",
                    "title": "Suspended child",
                    "state": { "state": "idle", "stopReason": "end_turn" }
                }),
            );
            v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
            true
        }
        "acp023-v2-requires-action-stall-after-clear" => {
            v2_state(stdout, sid, "requires_action", None);
            let id = Value::from("stall-after-appr");
            v2_approval(stdout, sid, &id, "stall-after-tool");
            assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id));
            true
        }
        "acp023-v2-requires-action-without-permission" => {
            v2_state(stdout, sid, "requires_action", None);
            true
        }
        "acp023-v2-multi-approval-cancel" => {
            let first = Value::from("multi-1");
            let second = Value::from("multi-2");
            v2_approval(stdout, sid, &first, "multi-tool-1");
            v2_approval(stdout, sid, &second, "multi-tool-2");
            wait_v2_gate("cancel-multi-1");
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "method": "$/cancel_request",
                    "params": { "requestId": first }
                }),
            );
            assert_eq!(read_mock_rpc(line_rx), v2_cancelled_reply(&first));
            assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&second));
            std::thread::sleep(Duration::from_millis(450));
            v2_text(stdout, sid, "multi-done");
            v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
            true
        }
        "acp023-v2-foreign-approval-idle" => {
            let foreign_id = Value::from("foreign-unbound-appr");
            v2_approval(
                stdout,
                "unbound-foreign-session",
                &foreign_id,
                "foreign-tool",
            );
            assert_eq!(read_mock_rpc(line_rx), v2_cancelled_reply(&foreign_id));
            true
        }
        _ => false,
    }
}

fn handle_wp2_v2_delegation_scenario(
    stdout: &mut impl Write,
    sid: &str,
    line_rx: &mpsc::Receiver<String>,
    scenario: &str,
) -> bool {
    if scenario != "acp024-unicode-mixed-delegation" {
        return false;
    }
    let legacy_raw = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"sessionUpdate":"\u0073ubagent_delegated","sessionId":123,"parentSessionId":null,"meta":{{"arr":[1,true]}},"subagentSessionId":"  child-\u0075ni  ","title":"Unicode Legacy Child"}}}}}}"#
    );
    writeln!(stdout, "{legacy_raw}").expect("write unicode legacy delegation");
    stdout.flush().expect("flush unicode legacy delegation");

    let std_raw = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid}","update":{{"sessionUpdate":"subagent_\u0075pdate","sessionId":"  child\"std  ","title":"Unicode Std Child","state":{{"state":"running"}}}}}}}}"#
    );
    writeln!(stdout, "{std_raw}").expect("write unicode std delegation");
    stdout.flush().expect("flush unicode std delegation");

    v2_text(stdout, "child-uni", "uni-child-text");
    v2_text(stdout, "child\"std", "std-child-text");

    let id1 = Value::from("uni-child-appr");
    v2_approval(stdout, "child-uni", &id1, "uni-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id1));

    let id2 = Value::from("std-child-appr");
    v2_approval(stdout, "child\"std", &id2, "std-tool");
    assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&id2));

    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "subagent_update",
            "sessionId": "child\"std",
            "title": "Unicode Std Child",
            "state": { "state": "idle", "stopReason": "end_turn" }
        }),
    );
    v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
    true
}

fn v2_handle_run_cancel(
    stdout: &mut impl Write,
    sid: &str,
    id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    before_ack: bool,
) {
    v2_text(stdout, sid, "cancel-ready");
    let cancel = read_mock_rpc(line_rx);
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], sid);
    assert!(cancel.get("id").is_none());
    record_counter_event("session_cancel_after_prompt");
    if before_ack {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32800, "message": "Request cancelled" }
            }),
        );
        v2_text(stdout, sid, "cancel-rpc-error-sent");
        wait_v2_gate("cancel-terminal");
    }
    v2_state(stdout, sid, "idle", Some(Value::from("cancelled")));
}

fn wait_v2_gate(name: &str) {
    let dir = env::var_os("AURIGA_MOCK_ACP_GATE_DIR").expect("v2 gate directory");
    let path = std::path::PathBuf::from(dir).join(name);
    let deadline = Instant::now() + Duration::from_secs(6);
    while !path.exists() {
        assert!(Instant::now() < deadline, "gate {name} was never released");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read_mock_rpc(line_rx: &mpsc::Receiver<String>) -> Value {
    let line = line_rx
        .recv_timeout(Duration::from_secs(6))
        .expect("expected host RPC");
    serde_json::from_str(&line).expect("valid host RPC")
}

fn v2_ack(stdout: &mut impl Write, id: Option<&Value>, message_id: &str) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": id, "result": { "messageId": message_id }
        }),
    );
}

fn v2_update(stdout: &mut impl Write, sid: &str, update: &Value) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": sid, "update": update }
        }),
    );
}

fn v2_state(stdout: &mut impl Write, sid: &str, state: &str, stop: Option<Value>) {
    let mut update = serde_json::json!({ "sessionUpdate": "state_update", "state": state });
    if let Some(stop) = stop {
        update["stopReason"] = stop;
    }
    v2_update(stdout, sid, &update);
}

fn v2_user(stdout: &mut impl Write, sid: &str, message_id: &str, chunk: bool) {
    let content = serde_json::json!({ "type": "text", "text": "user-echo-must-not-be-assistant" });
    let update = if chunk {
        serde_json::json!({ "sessionUpdate": "user_message_chunk", "messageId": message_id, "content": content })
    } else {
        serde_json::json!({ "sessionUpdate": "user_message", "messageId": message_id, "content": [content] })
    };
    v2_update(stdout, sid, &update);
}

fn v2_text(stdout: &mut impl Write, sid: &str, text: &str) {
    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "agent_message_chunk", "messageId": "mock-assistant-message",
            "content": { "type": "text", "text": text }
        }),
    );
}

fn v2_background_updates(stdout: &mut impl Write, sid: &str, count: usize) {
    let update = serde_json::json!({
        "sessionUpdate": "agent_thought_chunk", "messageId": "old-background-thought",
        "content": { "type": "text", "text": "background reasoning" }
    });
    for _ in 0..count {
        v2_update(stdout, sid, &update);
    }
}

fn v2_approval(stdout: &mut impl Write, sid: &str, id: &Value, tool_call_id: &str) {
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
                "sessionId": sid, "title": "Write demo file", "subject": {
                    "type": "tool_call", "toolCall": { "toolCallId": tool_call_id, "toolName": "write_file" }
                },
                "options": [
                    { "optionId": "reject", "kind": "reject_once", "name": "Reject" },
                    { "optionId": "second-option", "kind": "allow_once", "name": "Allow once" }
                ]
            }
        }),
    );
}

fn v2_selected_reply(id: &Value) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0", "id": id,
        "result": { "outcome": { "outcome": "selected", "optionId": "second-option" } }
    })
}

fn v2_cancelled_reply(id: &Value) -> Value {
    serde_json::json!({
        "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } }
    })
}

fn handle_mock_session_list(msg: &Value, id: Option<&Value>, stdout: &mut impl Write) {
    if let Ok(ms_str) = env::var("AURIGA_MOCK_EXTERNAL_TIMEOUT_MS")
        && let Ok(ms) = ms_str.parse::<u64>()
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
    if let Ok(delay_raw) = env::var("MOCK_ACP_LIST_DELAY_MS")
        && let Ok(delay_ms) = delay_raw.trim().parse::<u64>()
        && delay_ms > 0
    {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
    if let Ok(code_raw) = env::var("MOCK_ACP_LIST_RPC_ERROR_CODE")
        && let Ok(code) = code_raw.trim().parse::<i64>()
    {
        let err_msg = env::var("MOCK_ACP_LIST_RPC_ERROR_MSG")
            .unwrap_or_else(|_| "mock list rpc error".to_owned());
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": err_msg }
            }),
        );
        return;
    }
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
    if env::var("AURIGA_MOCK_EXTERNAL_RPC_ERROR").as_deref() == Ok("1") {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": "Simulated external RPC failure" }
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

fn emit_mock_cross_scope_noise(active_session: &str, stdout: &mut impl Write) {
    // 混入前次会话 A、未声明第三方 sessionId、纯空白、以及自环/非法父节点委派噪声。
    for (noise_sid, update_val) in [
        (
            "ext-nat-1",
            serde_json::json!({
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "LEAK_FROM_SESSION_A" }
            }),
        ),
        (
            "ext-undeclared-99",
            serde_json::json!({
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "LEAK_FROM_UNDECLARED" }
            }),
        ),
        (
            "   ",
            serde_json::json!({
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "LEAK_FROM_BLANK" }
            }),
        ),
        (
            active_session,
            serde_json::json!({
                "sessionUpdate": "subagent_delegated",
                "subagentSessionId": active_session,
                "parentSessionId": active_session,
                "title": "SELF_LOOP_ROOT"
            }),
        ),
        (
            active_session,
            serde_json::json!({
                "sessionUpdate": "subagent_delegated",
                "subagentSessionId": "ext-bad-child",
                "parentSessionId": "nonexistent-parent",
                "title": "FORGED_PARENT"
            }),
        ),
    ] {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": noise_sid,
                    "update": update_val
                }
            }),
        );
    }
    // 发送合法委派及其子会话增量。
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": active_session,
                "update": {
                    "sessionUpdate": "subagent_delegated",
                    "delegationId": "ext-del-1",
                    "subagentSessionId": "ext-sub-1",
                    "parentSessionId": active_session,
                    "title": "Valid External Child",
                    "status": "completed"
                }
            }
        }),
    );
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "ext-sub-1",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "itemKey": "sub_msg_1",
                    "isComplete": true,
                    "content": { "type": "text", "text": "valid-child-output" }
                }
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
    if env::var_os("MOCK_ACP_PREVIEW_HOLD").is_some() {
        record_counter_event("session_load_hold");
        loop {
            std::thread::sleep(Duration::from_secs(30));
        }
    }
    if let Ok(ms_str) = env::var("AURIGA_MOCK_EXTERNAL_TIMEOUT_MS")
        && let Ok(ms) = ms_str.parse::<u64>()
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
    if let Ok(delay_raw) = env::var("MOCK_ACP_PREVIEW_DELAY_MS")
        && let Ok(delay_ms) = delay_raw.trim().parse::<u64>()
        && delay_ms > 0
    {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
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
    if env::var("AURIGA_MOCK_EXTERNAL_RPC_ERROR").as_deref() == Ok("1") {
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": "Simulated load RPC failure" }
            }),
        );
        return;
    }
    record_counter_event("session_load");
    let req_sid = msg["params"]["sessionId"].as_str().unwrap_or("missing");
    req_sid.clone_into(active_session);
    if let Some(log_path) = env::var_os("AURIGA_MOCK_RESUME_LOG").map(PathBuf::from) {
        append_line_locked(&log_path, &format!("load:{req_sid}"));
    }
    emit_mock_history(active_session, stdout);
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "sessionId": active_session }
        }),
    );
    emit_trailing_self_b_after_a(active_session, stdout);
}

fn emit_mock_history(active_session: &str, stdout: &mut impl Write) {
    let update_count: usize = env::var("AURIGA_MOCK_LOAD_UPDATE_COUNT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2);
    let item_min_bytes: usize = env::var("AURIGA_MOCK_LOAD_ITEM_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let inject_cross_scope = env::var("AURIGA_MOCK_LOAD_CROSS_SCOPE_NOISE").as_deref() == Ok("1")
        && active_session == "ext-nat-2";
    if inject_cross_scope {
        emit_mock_cross_scope_noise(active_session, stdout);
    }
    let custom: Option<Vec<String>> = env::var_os("AURIGA_MOCK_PREVIEW_ITEMS")
        .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap());
    for idx in 0..custom.as_ref().map_or(update_count, Vec::len) {
        let update_kind = if idx == 0 {
            "user_message_chunk"
        } else {
            "agent_message_chunk"
        };
        let msg_text = custom.as_ref().map_or_else(
            || build_mock_load_message_text(idx, item_min_bytes),
            |items| items[idx].clone(),
        );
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
                            "text": msg_text
                        }
                    }
                }
            }),
        );
    }
}

fn build_mock_load_message_text(idx: usize, item_min_bytes: usize) -> String {
    let mut msg_text = format!("hist-msg-{idx}");
    if item_min_bytes > msg_text.len() {
        msg_text.push('-');
        let chunk = "汉a";
        let remain = item_min_bytes.saturating_sub(msg_text.len());
        let repeats = remain.div_ceil(chunk.len());
        msg_text.reserve(repeats * chunk.len());
        for _ in 0..repeats {
            msg_text.push_str(chunk);
        }
    }
    msg_text
}

fn emit_trailing_self_b_after_a(active_session: &str, stdout: &mut impl Write) {
    if env::var("AURIGA_MOCK_TRAIL_SELF_B_AFTER_A").as_deref() == Ok("1")
        && active_session == "ext-nat-1"
    {
        // 在 A 的 session/load 返回、连接归还入池之后延迟推入携带 B 自身 ID 的滞留尾通知。
        std::thread::sleep(Duration::from_millis(20));
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "ext-nat-2",
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "itemKey": "stale_self_b",
                        "isComplete": true,
                        "content": { "type": "text", "text": "STALE_SELF_B_TRAIL" }
                    }
                }
            }),
        );
        if let Some(marker_path) = env::var_os("AURIGA_MOCK_TRAIL_MARKER_PATH") {
            let _ = std::fs::write(marker_path, b"sent\n");
        }
    }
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
    if let Some(log_path) = env::var_os("AURIGA_MOCK_DELETE_LOG").map(PathBuf::from) {
        append_line_locked(&log_path, &format!("delete:{req_sid}"));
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

fn handle_measured_chunk(sid: &str, seq: &str, id: Option<&Value>, stdout: &mut impl Write) {
    let sent_us = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_micros();
    emit_chunk(stdout, sid, &format!("measure:{seq}:{sent_us}"));
    write_json(
        stdout,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn" }
        }),
    );
}

fn handle_slow_cancel_prompt(
    sid: &str,
    id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    emit_chunk(stdout, sid, "started-work ");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cancelled = false;
    while Instant::now() < deadline {
        match line_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v["method"].as_str() == Some("session/cancel")
                {
                    if env::var_os("AURIGA_MOCK_COUNT_DISPATCH").is_some() {
                        record_counter_event("slow_cancel_received");
                    }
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
}

// IVW-023 的固定合成资源由配对客户端正常暂存。仅在专用请求中发出工具引用。
fn handle_ivw_023_scenario(
    sid: &str,
    text: &str,
    id: Option<&Value>,
    stdout: &mut impl Write,
) -> bool {
    if text != "[IVW023_TOOL_LINK]" {
        return false;
    }
    v2_update(
        stdout,
        sid,
        &serde_json::json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "ivw023-read",
            "kind": "read", "status": "completed", "isComplete": true,
            "content": { "type": "text", "text": "[Read] auriga-blob://localhost/ivw023-tool-0001" }
        }),
    );
    mock_result(stdout, id, &serde_json::json!({ "stopReason": "end_turn" }));
    true
}

fn hold_dirty_until_eof(sid: &str, line_rx: &mpsc::Receiver<String>, stdout: &mut impl Write) {
    emit_chunk(stdout, sid, "holding-chunk-1");
    // 崩溃前保持脏回合，不发送终态。宿主被强杀后由标准输入关闭结束替身。
    while line_rx.recv().is_ok() {}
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
        handle_slow_cancel_prompt(sid, id, line_rx, stdout);
        return;
    }

    if text.starts_with("[HANG_GRANDCHILD]") {
        if text != "[HANG_GRANDCHILD][MARKER_ONLY]"
            && let Ok(exe) = env::current_exe()
        {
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

    if let Some(seq) = text.strip_prefix("[MEASURE_CHUNK]") {
        handle_measured_chunk(sid, seq, id, stdout);
        return;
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

    if text.starts_with("[FAIL_RUN]") {
        emit_chunk(stdout, sid, "failing-turn ");
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": "simulated_run_failure" }
            }),
        );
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

    if text.starts_with("[ELICIT_") || text.starts_with("[UNKNOWN_REVERSE_REQUEST]") {
        handle_elicitation_prompt(sid, text, id, line_rx, stdout);
        return;
    }

    if handle_ivw_023_scenario(sid, text, id, stdout)
        || handle_wp2_v1_scenario(sid, text, id, line_rx, stdout)
        || handle_agy_guardrail_v1_scenario(sid, text, id, stdout)
    {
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

fn handle_agy_guardrail_v2_scenario(stdout: &mut impl Write, sid: &str, scenario: &str) -> bool {
    if scenario == "[SUBAGENT_GUARDRAIL_BURST]" {
        let mut parent = sid.to_owned();
        for depth in 1..=4 {
            let child = format!("v2-depth-{depth}");
            v2_update(
                stdout,
                &parent,
                &serde_json::json!({
                    "sessionUpdate": "subagent_update",
                    "sessionId": child,
                    "title": format!("Depth {depth}"),
                    "state": { "state": "running" }
                }),
            );
            parent = format!("v2-depth-{depth}");
        }
        for idx in 0..20 {
            let child = format!("v2-burst-{idx}");
            v2_update(
                stdout,
                sid,
                &serde_json::json!({
                    "sessionUpdate": "subagent_update",
                    "sessionId": child,
                    "title": format!("Burst {idx}"),
                    "state": { "state": "running" }
                }),
            );
        }
        v2_text(stdout, sid, "root-after-guardrail-ok");
        v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
        return true;
    }
    if let Some(ms_str) = scenario
        .strip_prefix("[HOLD_MS:")
        .and_then(|s| s.strip_suffix(']'))
        && let Ok(ms) = ms_str.trim().parse::<u64>()
    {
        v2_text(stdout, sid, "hold-started|");
        std::thread::sleep(Duration::from_millis(ms));
        v2_text(stdout, sid, "hold-done");
        v2_state(stdout, sid, "idle", Some(Value::from("end_turn")));
        return true;
    }
    false
}

fn handle_agy_guardrail_v1_scenario(
    sid: &str,
    text: &str,
    id: Option<&Value>,
    stdout: &mut impl Write,
) -> bool {
    if text == "[SUBAGENT_GUARDRAIL_BURST]" {
        let mut parent = sid.to_owned();
        for depth in 1..=4 {
            let child = format!("v1-depth-{depth}");
            emit_delegation_update(
                stdout,
                sid,
                &format!("del-d-{depth}"),
                Some(&child),
                Some(&parent),
                &format!("Depth {depth}"),
                "running",
            );
            parent = child;
        }
        for idx in 0..20 {
            let child = format!("v1-burst-{idx}");
            emit_delegation_update(
                stdout,
                sid,
                &format!("del-b-{idx}"),
                Some(&child),
                Some(sid),
                &format!("Burst {idx}"),
                "running",
            );
        }
        emit_chunk(stdout, sid, "root-after-guardrail-ok");
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return true;
    }
    if let Some(ms_str) = text
        .strip_prefix("[HOLD_MS:")
        .and_then(|s| s.strip_suffix(']'))
        && let Ok(ms) = ms_str.trim().parse::<u64>()
    {
        emit_chunk(stdout, sid, "hold-started|");
        std::thread::sleep(Duration::from_millis(ms));
        emit_chunk(stdout, sid, "hold-done");
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return true;
    }
    false
}

fn handle_wp2_v1_scenario(
    sid: &str,
    text: &str,
    id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) -> bool {
    match text {
        "[ACP022_V1_LONG_TURN]" => {
            for idx in 0..4 {
                std::thread::sleep(Duration::from_millis(550));
                emit_chunk(stdout, sid, &format!("v1-step-{idx}|"));
            }
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "stopReason": "end_turn" }
                }),
            );
            true
        }
        "[ACP022_V1_IDLE_STALL]" => {
            emit_chunk(stdout, sid, "v1-stalled-start");
            let _ = id;
            loop {
                std::thread::sleep(Duration::from_secs(10));
            }
        }
        "[ACP023_V1_APPROVAL_SUSPEND]" => {
            let perm_id = Value::from("v1-susp-appr");
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": perm_id,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": sid,
                        "toolCall": { "toolCallId": "tc-v1-susp", "toolName": "write_file" },
                        "options": [
                            { "optionId": "reject", "kind": "reject_once", "label": "Reject" },
                            { "optionId": "second-option", "kind": "allow_once", "label": "Allow once" }
                        ]
                    }
                }),
            );
            assert_eq!(read_mock_rpc(line_rx), v2_selected_reply(&perm_id));
            std::thread::sleep(Duration::from_millis(450));
            emit_chunk(stdout, sid, "v1-after-suspend");
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "stopReason": "end_turn" }
                }),
            );
            true
        }
        _ => false,
    }
}

fn handle_interactive_permission_prompt(
    sid: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    let perm_req_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    emit_chunk(stdout, sid, "perm-before ");
    send_interactive_permission(sid, perm_req_id, stdout);
    finish_interactive_permission(sid, perm_req_id, prompt_rpc_id, line_rx, stdout);
}

fn send_interactive_permission(sid: &str, perm_req_id: u64, stdout: &mut impl Write) {
    if let Ok(options) = env::var("AURIGA_MOCK_PERMISSION_OPTIONS") {
        let session = serde_json::to_string(sid).unwrap();
        writeln!(stdout,r#"{{"jsonrpc":"2.0","id":{perm_req_id},"method":"session/request_permission","params":{{"sessionId":{session},"toolCall":{{"toolCallId":"chosen-id","id":"other-id","toolName":"chosen-name","name":"other"}},"options":{options}}}}}"#).unwrap();
        stdout.flush().unwrap();
        return;
    }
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
}

fn finish_interactive_permission(
    sid: &str,
    perm_req_id: u64,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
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
    // 跨进程及同进程读取/审批线程可同时记录事件，统一经排他文件锁整行落盘。
    let Some(path) = env::var_os("AURIGA_MOCK_COUNTERS_FILE").map(PathBuf::from) else {
        return;
    };
    append_line_locked(&path, tag);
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
        "foreign-owner",
        "forged-ownership",
        Some("unbound-child"),
        Some(sid),
        "Unbound Child",
        "running",
    );
    let unbound_req = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    send_permission_req(stdout, unbound_req, "unbound-child", "unbound");
    assert_eq!(
        read_permission_reply(line_rx, unbound_req, Duration::from_secs(5)).as_deref(),
        Some("cancelled"),
    );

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

fn record_elicitation_mock_event(line: &str) {
    if let Some(path) = env::var_os("AURIGA_MOCK_ELICITATION_LOG").map(PathBuf::from) {
        append_line_locked(&path, line);
    }
}

fn read_rpc_response_by_id(
    line_rx: &mpsc::Receiver<String>,
    target_id: u64,
    timeout: Duration,
) -> Option<Value> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match line_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v.get("id").and_then(Value::as_u64) == Some(target_id)
                {
                    return Some(v);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    None
}

fn wait_elicit_gate_file(gate_dir: &std::path::Path, name: &str) -> bool {
    let path = gate_dir.join(name);
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if path.is_file() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[allow(clippy::too_many_lines)]
fn handle_elicitation_prompt(
    sid: &str,
    text: &str,
    prompt_rpc_id: Option<&Value>,
    line_rx: &mpsc::Receiver<String>,
    stdout: &mut impl Write,
) {
    if text.starts_with("[ELICIT_IDLE_WARN_THEN_HOLD") {
        let gate_dir = env::var_os("AURIGA_MOCK_ELICIT_GATE_DIR").map(PathBuf::from);
        let gate_tag = text
            .strip_prefix("[ELICIT_IDLE_WARN_THEN_HOLD:")
            .and_then(|rest| rest.split(']').next())
            .filter(|tag| !tag.is_empty());
        if let (Some(dir), Some(tag)) = (&gate_dir, gate_tag) {
            if !wait_elicit_gate_file(dir, &format!("emit_{tag}")) {
                return;
            }
        } else {
            // 向后兼容无门控场景：先静默超过缩时 turn_idle_timeout（600ms）触发 TurnIdleWarning 软提示。
            std::thread::sleep(Duration::from_millis(900));
        }
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "form",
                    "message": "请确认静默软提示后挂起的部署参数",
                    "allowCustomInput": true,
                    "requestedSchema": {
                        "type": "object",
                        "properties": {
                            "region": {
                                "type": "string",
                                "title": "目标区域",
                                "oneOf": [
                                    { "const": "us-east", "title": "美东集群" },
                                    { "const": "eu-west", "title": "欧洲集群" }
                                ]
                            }
                        },
                        "required": ["region"]
                    }
                }
            }),
        );
        if let Some(resp) = read_rpc_response_by_id(line_rx, elicit_id, Duration::from_secs(15)) {
            let action = resp["result"]["action"].as_str().unwrap_or("missing");
            if let (Some(dir), Some(tag)) = (&gate_dir, gate_tag) {
                if !wait_elicit_gate_file(dir, &format!("finish_{tag}")) {
                    return;
                }
            } else {
                // 提问归零后停顿 350ms（< 600ms 满额窗口），证明看门狗按完整窗口重起算而非沿用旧计时。
                std::thread::sleep(Duration::from_millis(350));
            }
            emit_chunk(stdout, sid, &format!("idle-warn-elicit-resumed:{action}"));
            write_json(
                stdout,
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": prompt_rpc_id,
                    "result": { "stopReason": "end_turn" }
                }),
            );
        }
        return;
    }

    if text.starts_with("[ELICIT_FORM_HAPPY]") {
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "form",
                    "message": "请确认部署参数（包含单选与多选）",
                    "allowCustomInput": true,
                    "requestedSchema": {
                        "type": "object",
                        "properties": {
                            "region": {
                                "type": "string",
                                "title": "目标区域",
                                "description": "选择目标集群",
                                "oneOf": [
                                    { "const": "us-east", "title": "美东集群 [AURIGA_E2E_ELICIT_SECRET_OPT_A]" },
                                    { "const": "eu-west", "title": "欧洲集群" }
                                ]
                            },
                            "features": {
                                "type": "array",
                                "title": "附加组件",
                                "items": {
                                    "anyOf": [
                                        { "const": "metrics", "title": "指标采集" },
                                        { "const": "audit", "title": "审计归档 [AURIGA_E2E_ELICIT_SECRET_OPT_B]" }
                                    ]
                                }
                            }
                        },
                        "required": ["region"]
                    }
                }
            }),
        );
        let resp = read_rpc_response_by_id(line_rx, elicit_id, Duration::from_secs(15))
            .expect("elicitation response");
        record_elicitation_mock_event(&format!("happy_elicit_resp={}", resp["result"]));
        let perm_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        send_permission_req(stdout, perm_id, sid, "AURIGA_E2E_AFTER_ELICIT_SECRET");
        let perm_reply = read_permission_reply(line_rx, perm_id, Duration::from_secs(15))
            .unwrap_or_else(|| "timeout".to_owned());
        let action = resp["result"]["action"].as_str().unwrap_or("missing");
        emit_chunk(
            stdout,
            sid,
            &format!("elicit-ok:{action}:perm-{perm_reply}"),
        );
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": prompt_rpc_id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.starts_with("[ELICIT_URL_AND_INVALID]") {
        let url_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": url_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "url",
                    "message": "blocked dangerous scheme redirect",
                    "url": "javascript:alert('AURIGA_E2E_BLOCKED_URL_SECRET')"
                }
            }),
        );
        let url_resp = read_rpc_response_by_id(line_rx, url_id, Duration::from_secs(5))
            .expect("url mode blocked response");

        let http_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": http_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "url",
                    "message": "blocked non-loopback http redirect",
                    "url": "http://evil.example/oauth?code=AURIGA_E2E_BLOCKED_URL_SECRET"
                }
            }),
        );
        let http_resp = read_rpc_response_by_id(line_rx, http_id, Duration::from_secs(5))
            .expect("http url mode blocked response");

        let empty_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": empty_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "form",
                    "message": "",
                    "requestedSchema": { "type": "object", "properties": {} }
                }
            }),
        );
        let empty_resp = read_rpc_response_by_id(line_rx, empty_id, Duration::from_secs(5))
            .expect("empty elicitation response");

        let blank_sid_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": blank_sid_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": "   ",
                    "mode": "form",
                    "message": "blank session id should cancel",
                    "requestedSchema": {
                        "type": "object",
                        "properties": {
                            "k": { "type": "string", "title": "自由文本" }
                        }
                    }
                }
            }),
        );
        let blank_resp = read_rpc_response_by_id(line_rx, blank_sid_id, Duration::from_secs(5))
            .expect("blank sessionId response");

        let rogue_sid_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": rogue_sid_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": "rogue-acp-session",
                    "mode": "form",
                    "message": "unregistered session id should cancel",
                    "requestedSchema": {
                        "type": "object",
                        "properties": {
                            "k": { "type": "string", "title": "自由文本" }
                        }
                    }
                }
            }),
        );
        let rogue_resp = read_rpc_response_by_id(line_rx, rogue_sid_id, Duration::from_secs(5))
            .expect("rogue sessionId response");

        emit_chunk(
            stdout,
            sid,
            &format!(
                "invalid-modes:{}:{}:{}:{}:{}",
                url_resp["result"]["action"].as_str().unwrap_or("missing"),
                http_resp["result"]["action"].as_str().unwrap_or("missing"),
                empty_resp["error"]["code"].as_i64().unwrap_or(0),
                blank_resp["error"]["code"].as_i64().unwrap_or(0),
                rogue_resp["result"]["action"].as_str().unwrap_or("missing"),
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
        return;
    }

    if text.starts_with("[UNKNOWN_REVERSE_REQUEST]") {
        let unk_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": unk_id,
                "method": "experimental/futureInteraction",
                "params": {
                    "sessionId": sid,
                    "secret": "AURIGA_E2E_UNKNOWN_REQ_SECRET"
                }
            }),
        );
        let unk_resp = read_rpc_response_by_id(line_rx, unk_id, Duration::from_secs(5))
            .expect("unknown reverse request response");
        let code = unk_resp["error"]["code"].as_i64().unwrap_or(0);
        emit_chunk(stdout, sid, &format!("acp-unknown-reverse:{code}"));
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": prompt_rpc_id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.starts_with("[ELICIT_URL_HAPPY]") {
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "url",
                    "elicitationId": "upstream-oauth-1",
                    "message": "请前往授权站点完成 OAuth 认证",
                    "url": "https://oauth.example.com/authorize?code=AURIGA_E2E_URL_SECRET_CODE&state=AURIGA_E2E_URL_SECRET_STATE#AURIGA_E2E_HTTPS_FRAGMENT"
                }
            }),
        );
        let resp = read_rpc_response_by_id(line_rx, elicit_id, Duration::from_secs(15))
            .expect("url elicitation accept response");
        let action = resp["result"]["action"].as_str().unwrap_or("missing");
        record_elicitation_mock_event(&format!("url_happy_resp={}", resp["result"]));
        emit_chunk(stdout, sid, &format!("acp-url-auth:{action}"));
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": prompt_rpc_id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.starts_with("[ELICIT_URL_CANCEL]") {
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "url",
                    "message": "本地回环回调认证",
                    "url": format!("http://127.0.0.1:4312/callback/{}AURIGA_E2E_PATH_TAIL?code=AURIGA_E2E_URL_LOOPBACK_SECRET#AURIGA_E2E_HTTP_FRAGMENT", "x".repeat(128))
                }
            }),
        );
        let resp = read_rpc_response_by_id(line_rx, elicit_id, Duration::from_secs(15))
            .expect("url elicitation cancel response");
        let action = resp["result"]["action"].as_str().unwrap_or("missing");
        record_elicitation_mock_event(&format!("url_cancel_resp={}", resp["result"]));
        emit_chunk(stdout, sid, &format!("acp-url-auth-cancel:{action}"));
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": prompt_rpc_id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.starts_with("[ELICIT_SUBAGENT]") {
        let child_sid = "sub-elicit-1";
        emit_delegation_update(
            stdout,
            sid,
            "del-elicit-1",
            Some(child_sid),
            Some(sid),
            "Subagent Elicit Task",
            "running",
        );
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": child_sid,
                    "mode": "form",
                    "message": "子代理提问确认",
                    "questions": [{
                        "id": "choice",
                        "prompt": "是否继续执行子任务",
                        "multiSelect": false,
                        "required": true,
                        "allowCustomInput": true,
                        "options": [
                            { "id": "go", "label": "继续" },
                            { "id": "stop", "label": "终止" }
                        ]
                    }]
                }
            }),
        );
        let resp = read_rpc_response_by_id(line_rx, elicit_id, Duration::from_secs(15))
            .expect("subagent elicitation response");
        record_elicitation_mock_event(&format!("subagent_elicit_resp={}", resp["result"]));
        // 再发一笔不作答直接由 subagent_turn_finished 结束清理的提问，以及主会话并行审批。
        let pending_child_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": pending_child_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": child_sid,
                    "mode": "form",
                    "message": "子回合结束待自动取消的提问",
                    "questions": [{
                        "id": "orphan_q",
                        "prompt": "应随子回合结束自动取消",
                        "multiSelect": false,
                        "required": true,
                        "allowCustomInput": false,
                        "options": [{ "id": "yes", "label": "是" }]
                    }]
                }
            }),
        );
        if let Some(gate_path) = env::var_os("AURIGA_MOCK_ELICIT_SUBAGENT_GATE_FILE") {
            let gate = std::path::PathBuf::from(gate_path);
            let gate_deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < gate_deadline && !gate.exists() {
                std::thread::sleep(Duration::from_millis(15));
            }
        } else {
            std::thread::sleep(Duration::from_millis(350));
        }
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": child_sid,
                    "update": {
                        "sessionUpdate": "subagent_turn_finished",
                        "subagentSessionId": child_sid,
                        "stopReason": "end_turn"
                    }
                }
            }),
        );
        let orphan_resp =
            read_rpc_response_by_id(line_rx, pending_child_id, Duration::from_secs(5))
                .expect("subagent finish auto cancel response");
        record_elicitation_mock_event(&format!("subagent_finish_resp={}", orphan_resp["result"]));
        emit_delegation_update(
            stdout,
            sid,
            "del-elicit-1",
            Some(child_sid),
            Some(sid),
            "Subagent Elicit Task",
            "completed",
        );
        emit_chunk(stdout, sid, "subagent-elicit-done");
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": prompt_rpc_id,
                "result": { "stopReason": "end_turn" }
            }),
        );
        return;
    }

    if text.starts_with("[ELICIT_PEER_CANCEL]") {
        let perm_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        send_permission_req(stdout, perm_id, sid, "AURIGA_E2E_PEER_CANCEL_PERM_SECRET");
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "form",
                    "message": "即将被对端主动撤回的提问",
                    "questions": [{
                        "id": "cancel_me",
                        "prompt": "对端将发起 cancel_request",
                        "multiSelect": false,
                        "required": true,
                        "allowCustomInput": false,
                        "options": [{ "id": "a", "label": "选项A" }]
                    }]
                }
            }),
        );
        std::thread::sleep(Duration::from_millis(250));
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "method": "$/cancel_request",
                "params": { "requestId": elicit_id }
            }),
        );
        let mut elicit_action = "missing".to_owned();
        let mut perm_outcome: Option<String> = None;
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline && (elicit_action == "missing" || perm_outcome.is_none()) {
            match line_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(line) => {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if v.get("id").and_then(Value::as_u64) == Some(elicit_id) {
                        v["result"]["action"]
                            .as_str()
                            .unwrap_or("missing")
                            .clone_into(&mut elicit_action);
                        record_elicitation_mock_event(&format!("peer_cancel_resp={}", v["result"]));
                    } else if v.get("id").and_then(Value::as_u64) == Some(perm_id)
                        && let Some(outcome) = v.get("result").and_then(|r| r.get("outcome"))
                    {
                        perm_outcome =
                            Some(outcome["outcome"].as_str().unwrap_or("unknown").to_owned());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        emit_chunk(
            stdout,
            sid,
            &format!(
                "peer-cancelled:{}:perm-{}",
                elicit_action,
                perm_outcome.as_deref().unwrap_or("timeout")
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
        return;
    }

    if text.starts_with("[ELICIT_HANG_GRANDCHILD]") {
        if let Ok(exe) = env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--role=grandchild-sleep")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let _ = cmd.spawn();
        }
        let elicit_id = PERM_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        write_json(
            stdout,
            &serde_json::json!({
                "jsonrpc": "2.0",
                "id": elicit_id,
                "method": "elicitation/create",
                "params": {
                    "sessionId": sid,
                    "mode": "form",
                    "message": "挂起等待取消或停机",
                    "questions": [{
                        "id": "hang_q",
                        "prompt": "等待中断 [AURIGA_E2E_ELICIT_SECRET_HANG]",
                        "multiSelect": false,
                        "required": true,
                        "allowCustomInput": true,
                        "options": [{ "id": "opt1", "label": "恢复选项" }]
                    }]
                }
            }),
        );
        while let Ok(line) = line_rx.recv() {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if v.get("id").and_then(Value::as_u64) == Some(elicit_id) {
                    record_elicitation_mock_event(&format!("hang_elicit_resp={}", v["result"]));
                } else if v["method"].as_str() == Some("session/cancel") {
                    write_json(
                        stdout,
                        &serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": prompt_rpc_id,
                            "result": { "stopReason": "cancelled" }
                        }),
                    );
                    return;
                }
            }
        }
    }
}
