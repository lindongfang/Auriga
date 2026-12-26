//! 原生 `codex app-server`（`stdio` v2）确定性集成验收套件与本机真实 L6 探针（覆盖 `ACP-034`..`ACP-038`）。

#[path = "codex_app_server_interop/codec.rs"]
mod codec;
#[path = "codex_app_server_interop/codec_approval.rs"]
mod codec_approval;
#[path = "codex_app_server_interop/codec_preview.rs"]
mod codec_preview;
#[path = "codex_app_server_interop/probe_idle.rs"]
mod probe_idle;
#[path = "codex_app_server_interop/routed.rs"]
mod routed;
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_harness_protocol::{
    CodexAppServerLaunchConfig, CodexServerNotification, DriverError, ThreadDeleteParams,
    ThreadForkParams, ThreadReadParams, ThreadRevertParams, ThreadStartParams, TurnStartParams,
    connect_codex_app_server,
};
use auriga_node::test_support::control_port::{ApprovalAuditDecision, ControlStore};
use auriga_node::test_support::harness::{
    HarnessLaunchSpec, HarnessPort, HarnessStreamEvent, OpenedHarnessSession,
};
use auriga_node::test_support::harness_adapter::drivers::codex::{
    CODEX_NATIVE_SESSION_PREFIX, decode_codex_native_id, encode_codex_native_id,
    resolve_codex_native_command,
};
use auriga_node::test_support::harness_adapter::kernel::attachments::{
    AttachmentAccessGuard, staged_attachments_dir_for_harness,
};
use auriga_node::test_support::harness_adapter::{
    HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::{
    BlobReadOutcome, HeadlessHost, HeadlessHostConfig, read_blob_range_from_dir,
};
use auriga_node::test_support::{ConnectionGrant, LocalPeerEvidence, OsUserId};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::current_os_user_id;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, ClientKind, CommandPayload, CommandResponse,
    ContractErrorCategory, CursorStreamFrame, DriverTrackWire, ElicitationDecisionInput,
    ElicitationQuestionAnswerWire, ElicitationRespondParams, EmptyCommandParams,
    ExternalSessionPromptParams, FileDiffChangeKind, HarnessConfigUpdateParams, HelloFrame,
    PermissionDecisionInput, ReviewTargetWire, ServerFrame, SessionArchiveParams,
    SessionCancelParams, SessionConfigUpdateParams, SessionCreateParams, SessionDeleteHardParams,
    SessionForkParams, SessionHistoryPageParams, SessionListParams, SessionPromptParams,
    SessionRevertParams, SessionReviewParams, SessionSteerParams, StreamResumeCursor,
    SubagentStatus, TimelineDelta, TimelineItemKind, TurnIdleWarningPayload, TurnPageDirectionWire,
    WatchState, WatchTopic,
};
use auriga_transcript_store::blob_file_path;
use serde_json::Value;
use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, find_mock_acp_exe,
    find_mock_codex_exe, live_os_process_ids,
};

type Delta = CursorStreamFrame<TimelineDelta>;
const SUBSCRIPTION: &str = "codex-app-server-cursor";
const WAIT: Duration = Duration::from_secs(8);

fn mock_codex_registry(env_overrides: BTreeMap<String, String>) -> HarnessRegistryConfig {
    let mut full_env = env_overrides;
    full_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    let mut cfg = HarnessRegistryConfig::new();
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: full_env,
            ..HarnessCommandSpec::default()
        },
    );
    cfg
}

fn build_isolated_host_config(
    tmp: &TempTestDir,
    registry: HarnessRegistryConfig,
    request_timeout: Duration,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
) -> (HeadlessHostConfig, PathBuf) {
    let workspace = tmp.sub("workspace");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = request_timeout;
    cfg.harness_turn_idle_timeout = turn_idle_timeout;
    cfg.harness_approval_timeout = approval_timeout;
    cfg.harness_soft_cancel_grace_timeout = soft_cancel_grace_timeout;
    cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        ),
    ));
    (cfg, workspace)
}

fn install_test_logger(tmp: &TempTestDir) -> tracing::subscriber::DefaultGuard {
    let subscriber = tracing_subscriber::fmt()
        .with_writer(RotatingLogWriter::new(
            RotatingLogConfig::for_dir(tmp.sub("logs")),
            false,
        ))
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_default(subscriber)
}

fn admit_owner_grant(host: &HeadlessHost) -> ConnectionGrant {
    host.trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit owner")
}

async fn create_codex_session(client: &mut InProcessProtocolClient, workspace: &Path) -> String {
    create_driver_session(client, workspace, "codex").await
}

async fn create_unsubscribed_driver_session(
    client: &mut InProcessProtocolClient,
    workspace: &Path,
    driver: &str,
) -> String {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: driver.to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create driver session")
    else {
        panic!("expected SessionCreate");
    };
    created.session_id
}

async fn create_driver_session(
    client: &mut InProcessProtocolClient,
    workspace: &Path,
    driver: &str,
) -> String {
    let sid = create_unsubscribed_driver_session(client, workspace, driver).await;
    let sub_id = format!("{SUBSCRIPTION}-{sid}");
    assert!(client.subscribe_cursor(&sub_id, &sid, None).await.is_none());
    sid
}

fn is_turn_terminal(delta: &TimelineDelta) -> bool {
    delta.subagent_session_id.is_none()
        && (delta.item_key.ends_with(":turn_end") || delta.item_key.ends_with(":error"))
}

async fn collect_until_turn_end(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    timeout: Duration,
) -> (Vec<Delta>, Vec<ApprovalCardPayload>, Delta) {
    let deadline = Instant::now() + timeout;
    let mut deltas = Vec::new();
    let mut approvals = Vec::new();

    while Instant::now() < deadline {
        let remain = deadline.saturating_duration_since(Instant::now());
        let Some(frame) = client.next_frame(remain).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
        {
            if let Some(card) = &d.delta.approval_card {
                approvals.push(card.clone());
            }
            if is_turn_terminal(&d.delta) {
                deltas.push(d.clone());
                return (deltas, approvals, d);
            }
            deltas.push(d);
        }
    }
    panic!("expected TurnFinished or error marker within timeout");
}

#[cfg(windows)]
#[tokio::test]
async fn codex_prompt_after_offline_runtime_backup() {
    use auriga_platform::fs::controlled::{Directory, DirectoryIdentity, Effect, Kind, Stage};
    use auriga_platform::lock::DirectoryLock;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tmp = TempTestDir::new_private("codex-upgrade");
    let wire = tmp.sub("wire.jsonl");
    let data = tmp.sub("data");
    let runtime = data.join("runtime");
    let backup = data.join("runtime.backup");
    for name in ["codex-empty-cwd", "acp-probe-cwd"] {
        fs::create_dir_all(runtime.join(name)).unwrap();
    }
    let original = DirectoryIdentity::open(&runtime).unwrap();
    let start = || {
        let registry = mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire.to_string_lossy().into_owned(),
            ),
        ]));
        let (cfg, ws) = build_isolated_host_config(
            &tmp,
            registry,
            WAIT,
            WAIT,
            None,
            Duration::from_millis(500),
        );
        (HeadlessHost::start(cfg).unwrap(), ws)
    };

    // 旧版留下的普通空目录不满足私有权限。逻辑建会话成功，首条消息在创建进程前被拒绝。
    {
        let (host, ws) = start();
        let count = Arc::new(AtomicUsize::new(0));
        assert!(
            host.process_registry()
                .observe_creations(Arc::new(()), count.clone())
        );
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create_codex_session(&mut client, &ws).await;
        let err = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: "blocked-before-launch".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
            .expect_err("legacy directory must fail closed");
        assert_eq!(err.0, ContractErrorCategory::InternalUnavailable);
        host.shutdown().await;
        assert_eq!(count.load(Ordering::Acquire), 0);
        assert!(!wire.try_exists().unwrap());
    }

    // 只有夹具在停机持锁时备份自己的目录。宿主不得自动接管、改权限或重试旧消息。
    {
        let _lock = DirectoryLock::try_acquire(&data.join("host.lock"), None).unwrap();
        let fault = Directory::runtime(&data).unwrap_err();
        assert_eq!(
            (fault.kind, fault.stage, fault.effect),
            (Kind::Permission, Stage::Validate, Effect::None)
        );
        assert!(original.matches(&runtime));
        fs::rename(&runtime, &backup).unwrap();
    }

    let (host, ws) = start();
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    send_text_prompt(&mut client, &sid, "fresh-after-backup").await;
    let (deltas, _, terminal) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(terminal.delta.item_key.ends_with(":turn_end"));
    assert!(terminal.delta.is_complete && terminal.delta.text_delta.is_none());
    let reply: String = deltas
        .iter()
        .filter(|d| {
            d.delta.turn_index == terminal.delta.turn_index
                && d.delta.subagent_session_id.is_none()
                && d.delta.kind == TimelineItemKind::AssistantMessage
                && !is_turn_terminal(&d.delta)
        })
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(reply.starts_with("ok-pid="));
    host.shutdown().await;

    let recorded = fs::read_to_string(wire).unwrap();
    assert!(!recorded.contains("blocked-before-launch"));
    assert_eq!(recorded.matches("fresh-after-backup").count(), 1);
    assert_eq!(recorded.matches("\"turn/start\"").count(), 1);
    assert!(original.matches(&backup));
    assert!(!original.matches(&runtime));
    assert!(runtime.join("codex-empty-cwd").is_dir());
    Directory::neutral(Some(&data), "codex-empty-cwd", &std::sync::OnceLock::new())
        .unwrap()
        .check_empty()
        .unwrap();
    for name in ["codex-empty-cwd", "acp-probe-cwd"] {
        assert!(fs::read_dir(backup.join(name)).unwrap().next().is_none());
    }
}

#[tokio::test]
async fn acp_034_handshake_headerless_oversize_and_reap_on_failure() {
    verify_acp034_hang_reap_and_reject().await;
    verify_acp034_oversize_and_headerless_roundtrip().await;
}

async fn verify_acp034_hang_reap_and_reject() {
    // 1) 握手挂起派生孙进程超时强杀回收。
    let tmp_hang = TempTestDir::new("codex-034-hang");
    let pid_file = tmp_hang.sub("grandchild.pid");
    let _log_guard = install_test_logger(&tmp_hang);
    let env_hang = BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "handshake_hang".to_owned(),
        ),
        (
            "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
            pid_file.to_string_lossy().into_owned(),
        ),
    ]);
    let (cfg_hang, ws_hang) = build_isolated_host_config(
        &tmp_hang,
        mock_codex_registry(env_hang),
        Duration::from_millis(600),
        Duration::from_secs(4),
        None,
        Duration::from_millis(500),
    );
    let host_hang = HeadlessHost::start(cfg_hang).expect("start hang host");
    let mut client_hang = InProcessProtocolClient::connect_local_owner(&host_hang).await;
    let sid_hang = create_codex_session(&mut client_hang, &ws_hang).await;
    let err = client_hang
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_hang,
            text: "trigger lazy connect".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("handshake hang must timeout");
    assert_eq!(err.0, ContractErrorCategory::InternalUnavailable);

    let pid_dl = Instant::now() + Duration::from_secs(2);
    let raw_pid = loop {
        if let Ok(raw) = std::fs::read_to_string(&pid_file)
            && !raw.trim().is_empty()
        {
            break raw;
        }
        assert!(Instant::now() < pid_dl, "grandchild pid file missing");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let gc_pid = raw_pid.trim().parse::<u32>().expect("parse grandchild pid");
    let reap_dl = Instant::now() + Duration::from_secs(2);
    loop {
        let managed = host_hang.process_registry().is_pid_managed(gc_pid);
        let alive = live_os_process_ids()
            .expect("process list")
            .contains(&gc_pid);
        if !managed && !alive {
            break;
        }
        assert!(Instant::now() < reap_dl, "孙进程 {gc_pid} 未被彻底回收");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    host_hang.shutdown().await;

    // 2) 握手被拒且返回敏感路径/密钥时严格脱敏。
    let tmp_rej = TempTestDir::new("codex-034-reject");
    let _log_guard2 = install_test_logger(&tmp_rej);
    let (cfg_rej, ws_rej) = build_isolated_host_config(
        &tmp_rej,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "handshake_reject".to_owned(),
        )])),
        Duration::from_secs(2),
        Duration::from_secs(2),
        None,
        Duration::from_millis(500),
    );
    let host_rej = HeadlessHost::start(cfg_rej).expect("start reject host");
    let mut client_rej = InProcessProtocolClient::connect_local_owner(&host_rej).await;
    let sid_rej = create_codex_session(&mut client_rej, &ws_rej).await;
    let rej_err = client_rej
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_rej,
            text: "trigger reject".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("handshake reject");
    assert_eq!(rej_err.0, ContractErrorCategory::InternalUnavailable);
    assert!(!rej_err.1.contains("sk-secret-xyz"));
    assert!(!rej_err.1.contains("/etc/passwd"));
    host_rej.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp_rej.sub("logs"), &["sk-secret-xyz", "/etc/passwd"]);

    // 3) 超 4 MiB 单行防 OOM 拦截（直连 adapter 校验精确返回 InvalidRequest）。
    verify_acp034_oversize_line().await;
}

async fn verify_acp034_oversize_line() {
    let tmp_oom = TempTestDir::new("codex-034-oom");
    let (cfg_oom, ws_oom) = build_isolated_host_config(
        &tmp_oom,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "oversize_line".to_owned(),
        )])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host_oom = HeadlessHost::start(cfg_oom).expect("start oom host");
    let oom_err = host_oom
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_oom.to_string_lossy().into_owned(),
            root_session_id: Some("sess-oom-031".to_owned()),
        })
        .await
        .err();
    assert_eq!(oom_err, Some(ContractErrorCategory::InvalidRequest));
    host_oom.shutdown().await;
}

async fn verify_acp034_oversize_and_headerless_roundtrip() {
    // 4) 合规双阶段握手 + 无 jsonrpc 出站 + U+2028/U+2029 + 未知通知/未知 ThreadItem 容错。
    let tmp_ok = TempTestDir::new("codex-034-ok");
    let wire_log = tmp_ok.sub("wire.jsonl");
    let (cfg_ok, ws_ok) = build_isolated_host_config(
        &tmp_ok,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host_ok = HeadlessHost::start(cfg_ok).expect("start ok host");
    let mut client_ok = InProcessProtocolClient::connect_local_owner(&host_ok).await;
    let sid = create_codex_session(&mut client_ok, &ws_ok).await;
    client_ok
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "check headerless".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt ok");
    let (deltas, _, terminal) = collect_until_turn_end(&mut client_ok, &sid, WAIT).await;
    assert!(terminal.delta.item_key.ends_with(":turn_end"));
    let full_text: String = deltas
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::AssistantMessage)
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(full_text.contains('\u{2028}'));
    assert!(full_text.contains('\u{2029}'));

    host_ok.shutdown().await;
    if let Some(pid_str) = full_text
        .split("ok-pid=")
        .nth(1)
        .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
        && let Ok(ok_pid) = pid_str.parse::<u32>()
    {
        assert!(!host_ok.process_registry().is_pid_managed(ok_pid));
        let live = live_os_process_ids().expect("live pids");
        assert!(
            !live.contains(&ok_pid),
            "停机后正常会话进程 {ok_pid} 未退出"
        );
    }
    let recorded = std::fs::read_to_string(&wire_log).expect("read wire log");
    assert!(!recorded.contains("ERROR_UNEXPECTED_JSONRPC_FIELD"));
    assert!(!recorded.contains("ERROR_INITIALIZED_BEFORE_INITIALIZE"));
    let lines: Vec<&str> = recorded.lines().collect();
    assert!(lines[0].contains("\"initialize\""));
    assert!(lines[1].contains("\"initialized\""));
}

#[tokio::test]
async fn acp_035_native_lifecycle_sync_preview_delete_fallback_and_read_pool() {
    verify_acp035_read_pool_sync_preview_and_delete().await;
    verify_acp035_adjacent_approval_isolation().await;
}

async fn verify_acp035_read_pool_sync_preview_and_delete() {
    assert_eq!(encode_codex_native_id("thr-1"), "codex-thread:thr-1");
    assert_eq!(
        encode_codex_native_id("codex-thread:thr-1"),
        "codex-thread:thr-1"
    );
    assert_eq!(decode_codex_native_id("codex-thread:thr-1"), "thr-1");

    // 1) 短 TTL 只读连接池复用、分页、thread/read 无重放同步预览、以及三模式 delete 降级矩阵。
    let tmp = TempTestDir::new("codex-035-read");
    let wire_log = tmp.sub("read-wire.jsonl");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("ws");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            wire_log.to_string_lossy().into_owned(),
        ),
    ]));
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(3),
    )
    .expect("driver catalog");

    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let page1 = adapter
        .list_external_sessions(spec.clone(), None)
        .await
        .expect("list page 1");
    assert_eq!(page1.sessions.len(), 1);
    assert_eq!(
        page1.sessions[0].native_session_id,
        format!("{CODEX_NATIVE_SESSION_PREFIX}ext-thr-1")
    );
    assert_eq!(page1.next_cursor.as_deref(), Some("page-2"));

    let page2 = adapter
        .list_external_sessions(spec.clone(), page1.next_cursor)
        .await
        .expect("list page 2");
    assert_eq!(page2.sessions.len(), 1);
    assert_eq!(page2.next_cursor, None);

    let preview = adapter
        .preview_external_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
        .await
        .expect("sync preview");
    assert!(!preview.truncated);
    assert_eq!(preview.items.len(), 2);
    assert_eq!(preview.items[0].kind, TimelineItemKind::UserPrompt);
    assert_eq!(preview.items[0].text, "历史问题");
    assert_eq!(preview.items[1].kind, TimelineItemKind::AssistantMessage);
    assert_eq!(preview.items[1].text, "历史回答");

    // 同一共享守护直接复用 fork_thread / revert_thread。
    let forked_id = adapter
        .fork_thread(spec.clone(), "codex-thread:ext-thr-1".to_owned())
        .await
        .expect("fork on shared daemon");
    assert_eq!(forked_id, "codex-thread:codex-raw-fork-1");
    adapter
        .revert_thread(spec.clone(), forked_id, "turn-1".to_owned())
        .await
        .expect("revert on shared daemon");

    let recorded = std::fs::read_to_string(&wire_log).expect("wire log");
    let init_count = recorded
        .lines()
        .filter(|l| l.contains("\"method\":\"initialize\""))
        .count();
    assert_eq!(
        init_count, 1,
        "共享守护下连续一元 RPC 仅执行唯一 1 次 initialize 握手：{recorded}"
    );
    assert_eq!(managed_pids_in(&reg).len(), 1, "仅允许存在唯一共享守护 PID");

    verify_acp035_direct_delete_and_resume(&adapter, &spec, &reg, &tmp).await;
    verify_acp035_delete_fallback_matrix(&adapter, &spec, &tmp).await;
}

fn assert_native_delete_requests(wire: &str, thread_id: &str, methods: &[&str]) {
    let requests: Vec<Value> =
        support::parse_mock_codex_wire_log_strict(wire, "native-delete-wire")
            .expect("strict parse Codex wire")
            .protocol_frames
            .into_iter()
            .filter(|request| {
                matches!(
                    request["method"].as_str(),
                    Some("thread/delete" | "thread/archive")
                )
            })
            .collect();
    let observed_methods: Vec<&str> = requests
        .iter()
        .map(|request| request["method"].as_str().expect("request method"))
        .collect();
    assert_eq!(observed_methods, methods);
    for request in requests {
        assert_eq!(request["params"]["threadId"], thread_id);
    }
}

async fn verify_acp035_direct_delete_and_resume(
    adapter: &HostHarnessAdapter,
    spec: &HarnessLaunchSpec,
    reg: &Arc<ManagedProcessRegistry>,
    tmp: &TempTestDir,
) {
    // 0) 验证原生 thread/delete 直接成功（零 thread/archive 调用）、thread/resume 复用同 PID 及 shutdown() thread/unsubscribe 保活。
    let wire_del_ok = tmp.sub("del-ok-wire.jsonl");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_DELETE_MODE".to_owned(), "delete".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_del_ok.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    assert!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .expect("thread/delete direct success")
    );
    let pids_before_resume = managed_pids_in(reg);
    assert_eq!(pids_before_resume.len(), 1);
    let shared_pid = pids_before_resume[0];

    let mut resumed = adapter
        .resume_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
        .await
        .expect("resume native codex thread");
    assert_eq!(
        resumed.native_session_id.as_deref(),
        Some("codex-thread:ext-thr-1")
    );
    resumed
        .handle
        .prompt("after-resume", &[])
        .await
        .expect("prompt on resumed session");
    let mut saw_resume_end = false;
    let resume_deadline = Instant::now() + WAIT;
    while Instant::now() < resume_deadline {
        let Some(ev) = tokio::time::timeout(Duration::from_secs(2), resumed.events.recv())
            .await
            .ok()
            .flatten()
        else {
            break;
        };
        if matches!(
            ev,
            auriga_node::test_support::harness::HarnessStreamEvent::TurnFinished { .. }
        ) {
            saw_resume_end = true;
            break;
        }
    }
    assert!(saw_resume_end, "resumed native thread should complete turn");
    resumed
        .handle
        .shutdown()
        .await
        .expect("shutdown resumed handle");
    assert_eq!(
        managed_pids_in(reg),
        vec![shared_pid],
        "会话句柄 shutdown() 绝不可关闭共享守护进程"
    );
    assert!(
        live_os_process_ids()
            .expect("live pids")
            .contains(&shared_pid),
        "句柄卸载后共享守护 OS PID={shared_pid} 必须持续存活"
    );
    let del_ok_log = std::fs::read_to_string(&wire_del_ok).expect("del ok wire log");
    assert_native_delete_requests(&del_ok_log, "ext-thr-1", &["thread/delete"]);
    assert!(
        del_ok_log.contains("UNSUBSCRIBED=ext-thr-1"),
        "句柄停机必须向共享守护发送 thread/unsubscribe：{del_ok_log}"
    );
    let del_init_count = del_ok_log
        .lines()
        .filter(|l| l.contains("\"method\":\"initialize\""))
        .count();
    assert_eq!(del_init_count, 1, "delete 与 resume 必须复用同代单次握手");
}

async fn verify_acp035_delete_fallback_matrix(
    adapter: &HostHarnessAdapter,
    spec: &HarnessLaunchSpec,
    tmp: &TempTestDir,
) {
    // 切为 delete_mode=archive_only 并更新命令世代以触发驱逐重建。
    let wire_archive = tmp.sub("archive-wire.jsonl");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_DELETE_MODE".to_owned(),
                    "archive_only".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_archive.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let archive_result = adapter
        .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
        .await
        .expect("-32601 should fallback to thread/archive");
    let archive_log = std::fs::read_to_string(&wire_archive).expect("archive wire log");
    assert_native_delete_requests(
        &archive_log,
        "ext-thr-1",
        &["thread/delete", "thread/archive"],
    );
    assert!(
        !archive_result,
        "archive fallback did not delete the thread"
    );

    // 双 -32601 返回 CapabilityUnsupported，非 -32601 直接传播。
    let wire_unsupported = tmp.sub("del-unsupported-wire.jsonl");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_DELETE_MODE".to_owned(), "none".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_unsupported.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    assert_eq!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    let unsupported_log = std::fs::read_to_string(&wire_unsupported).expect("unsupported wire log");
    assert_native_delete_requests(
        &unsupported_log,
        "ext-thr-1",
        &["thread/delete", "thread/archive"],
    );
    let wire_del_err = tmp.sub("del-err-wire.jsonl");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_DELETE_MODE".to_owned(), "error".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    wire_del_err.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    assert_eq!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    let del_err_log = std::fs::read_to_string(&wire_del_err).expect("del err wire log");
    assert_native_delete_requests(&del_err_log, "ext-thr-1", &["thread/delete"]);
    check_malformed_delete_responses(adapter, spec, tmp).await;
    adapter.shutdown().await;

    // 2) thread/start 紧邻到达的绑定根审批与未绑定越权审批原子分流。
}

async fn check_malformed_delete_responses(
    adapter: &HostHarnessAdapter,
    spec: &HarnessLaunchSpec,
    tmp: &TempTestDir,
) {
    let mut samples = Vec::new();
    for mode in [
        "null",
        "conflict",
        "null_method",
        "array_error",
        "null_result_error",
        "null_method_error",
    ] {
        let wire = tmp.sub(&format!("del-{mode}-wire.jsonl"));
        adapter.set_command(
            "codex",
            HarnessCommandSpec {
                program: find_mock_codex_exe(),
                env_overrides: BTreeMap::from([
                    ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                    ("AURIGA_MOCK_DELETE_MODE".to_owned(), mode.to_owned()),
                    (
                        "AURIGA_MOCK_CODEX_LOG".to_owned(),
                        wire.to_string_lossy().into_owned(),
                    ),
                ]),
                ..HarnessCommandSpec::default()
            },
        );
        let outcome = adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await;
        let log = std::fs::read_to_string(&wire).expect("invalid response log");
        eprintln!(
            "NDC-012 response={mode} outcome={outcome:?} archives={}",
            log.matches("\"thread/archive\"").count()
        );
        samples.push((mode, outcome, log));
    }
    for (mode, outcome, log) in samples {
        assert_eq!(
            outcome,
            Err(ContractErrorCategory::InvalidRequest),
            "malformed {mode} response must not confirm deletion or authorize archive"
        );
        assert_native_delete_requests(&log, "ext-thr-1", &["thread/delete"]);
    }
}

async fn verify_acp035_adjacent_approval_isolation() {
    let tmp_adj = TempTestDir::new("codex-035-adj");
    let wire_adj = tmp_adj.sub("adj-wire.jsonl");
    let (cfg_adj, ws_adj) = build_isolated_host_config(
        &tmp_adj,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "adjacent_approval".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_adj.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host_adj = HeadlessHost::start(cfg_adj).expect("start adj host");
    let mut client_adj = InProcessProtocolClient::connect_local_owner(&host_adj).await;
    let sid_adj = create_codex_session(&mut client_adj, &ws_adj).await;
    client_adj
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_adj.clone(),
            text: "trigger adjacent approval".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt adj");
    let mut adj_card = None;
    let adj_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < adj_deadline {
        let Some(frame) = client_adj.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && let Some(card) = d.delta.approval_card
        {
            adj_card = Some(card);
            break;
        }
    }
    let card = adj_card.expect("expected root approval card");
    assert_eq!(card.tool_call_id, "item-adj");
    assert_eq!(card.options.len(), 4);
    client_adj
        .approval_decide(
            &sid_adj,
            &card.approval_id,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("decide adjacent approval");
    let (_, _, adj_term) = collect_until_turn_end(&mut client_adj, &sid_adj, WAIT).await;
    assert!(adj_term.delta.item_key.ends_with(":turn_end"));
    host_adj.shutdown().await;

    let adj_log = std::fs::read_to_string(&wire_adj).expect("adj wire");
    assert!(
        adj_log.contains("\"id\":\"rogue-req-1\"") && adj_log.contains("\"decision\":\"cancel\"")
    );
    assert!(adj_log.contains("\"id\":9901") && adj_log.contains("\"decision\":\"accept\""));
}

#[tokio::test]
async fn acp_036_turn_watchdog_interrupt_keepalive_approvals_and_collab_tree() {
    verify_acp036_interrupt_reuse().await;
    verify_acp036_grace_kill().await;
    verify_acp036_soft_cancel_isolation_preserves_healthy_session().await;
    verify_acp036_noise_rejection().await;
    verify_acp036_approval_matrix().await;
    verify_acp036_collab_suspend().await;
    verify_acp036_finite_approval_timeout().await;
}

async fn verify_acp036_interrupt_reuse() {
    // 1) turn/interrupt 保活复用（两轮同 PID）。
    let tmp_reuse = TempTestDir::new("codex-036-reuse");
    let (cfg_reuse, ws_reuse) = build_isolated_host_config(
        &tmp_reuse,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "soft_cancel_reuse".to_owned(),
        )])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_secs(2),
    );
    let host_reuse = HeadlessHost::start(cfg_reuse).expect("start reuse");
    let mut client_reuse = InProcessProtocolClient::connect_local_owner(&host_reuse).await;
    let sid_reuse = create_codex_session(&mut client_reuse, &ws_reuse).await;

    client_reuse
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_reuse.clone(),
            text: "turn 1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 1");
    loop {
        let f = client_reuse.next_frame(WAIT).await.expect("delta 1");
        if let ServerFrame::StreamDelta { frame: d, .. } = f
            && d.delta
                .text_delta
                .as_deref()
                .is_some_and(|t| t.contains("partial-before-interrupt"))
        {
            break;
        }
    }
    let cancel_started = Instant::now();
    client_reuse
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_reuse.clone(),
        }))
        .await
        .expect("cancel");
    assert!(cancel_started.elapsed() < Duration::from_millis(500));
    let (_, _, term1) = collect_until_turn_end(&mut client_reuse, &sid_reuse, WAIT).await;
    assert!(term1.delta.item_key.ends_with(":turn_end"));

    client_reuse
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_reuse.clone(),
            text: "turn 2".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 2");
    let (d2, _, term2) = collect_until_turn_end(&mut client_reuse, &sid_reuse, WAIT).await;
    assert!(term2.delta.item_key.ends_with(":turn_end"));
    let text2: String = d2
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(text2.contains("reused-pid="));
    host_reuse.shutdown().await;
}

#[tokio::test]
async fn turn_control_codex_cancel_while_turn_start_response_is_held() {
    let tmp = TempTestDir::new("codex-turn-control-cancel-pending-start");
    let workspace = tmp.sub("workspace");
    std::fs::create_dir_all(&workspace).expect("create mock workspace");
    let wire_log = tmp.sub("wire.jsonl");
    let gate_file = tmp.sub("release-start-response");
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "soft_cancel_reuse".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_TURN_START_GATE_FILE".to_owned(),
                gate_file.to_string_lossy().into_owned(),
            ),
        ])),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        WAIT,
    )
    .expect("driver catalog");
    let mut opened = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: workspace.to_string_lossy().into_owned(),
            root_session_id: Some("cancel-pending-start".to_owned()),
        })
        .await
        .expect("start native session");

    let pending_prompt = opened.handle.prompt("cancel this turn", &[]);
    tokio::pin!(pending_prompt);
    let observe_submission = async {
        loop {
            if std::fs::read_to_string(&wire_log)
                .is_ok_and(|wire| wire.contains("\"method\":\"turn/start\""))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        biased;
        result = &mut pending_prompt => panic!("turn/start returned before release: {result:?}"),
        observed = tokio::time::timeout(WAIT, observe_submission) => {
            observed.expect("mock must receive turn/start before cancellation");
        }
    }
    opened.handle.cancel().await.expect("cancel pending start");
    std::fs::write(&gate_file, []).expect("release start response");
    pending_prompt.await.expect("turn start acknowledged");

    let next_terminal = async |events: &mut tokio::sync::mpsc::Receiver<HarnessStreamEvent>| {
        tokio::time::timeout(WAIT, async {
            loop {
                match events.recv().await.expect("session must remain open") {
                    HarnessStreamEvent::TurnFinished { stop_reason } => return stop_reason,
                    HarnessStreamEvent::Failed { category, .. } => {
                        panic!("turn failed: {category:?}")
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("receive native turn terminal")
    };
    assert_eq!(next_terminal(&mut opened.events).await, "cancelled");
    opened
        .handle
        .prompt("follow-up turn", &[])
        .await
        .expect("start follow-up");
    assert_eq!(next_terminal(&mut opened.events).await, "end_turn");
    opened
        .handle
        .shutdown()
        .await
        .expect("shutdown native session");
    adapter.shutdown().await;
    while let Ok(event) = opened.events.try_recv() {
        assert!(!matches!(
            event,
            HarnessStreamEvent::TurnFinished { .. } | HarnessStreamEvent::Failed { .. }
        ));
    }
    assert_pending_cancel_turn_wire(&wire_log);
}

fn assert_pending_cancel_turn_wire(wire_log: &Path) {
    let wire = std::fs::read_to_string(wire_log).expect("read wire log");
    let turn_frames: Vec<Value> = wire
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|frame| {
            matches!(
                frame["method"].as_str(),
                Some("turn/start" | "turn/interrupt")
            )
        })
        .collect();
    let [first, interrupt, follow_up] = turn_frames.as_slice() else {
        panic!("expected two turn starts and one interrupt: {turn_frames:?}");
    };
    assert_eq!(first["method"], "turn/start");
    assert_eq!(first["params"]["input"][0]["text"], "cancel this turn");
    assert_eq!(interrupt["method"], "turn/interrupt");
    assert_eq!(interrupt["params"]["turnId"], "turn-1");
    assert_eq!(interrupt["params"]["threadId"], first["params"]["threadId"]);
    assert_eq!(follow_up["method"], "turn/start");
    assert_eq!(follow_up["params"]["input"][0]["text"], "follow-up turn");
    assert_eq!(follow_up["params"]["threadId"], first["params"]["threadId"]);
}

async fn verify_acp036_grace_kill() {
    // 2) 单会话软取消宽限期超期仅注销自身路由并上报超时，绝不株连强杀健康共享守护进程树（D8）。
    let tmp_kill = TempTestDir::new("codex-036-kill");
    let gc_pid_file = tmp_kill.sub("gc.pid");
    let (cfg_kill, ws_kill) = build_isolated_host_config(
        &tmp_kill,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "hang_ignore_interrupt".to_owned(),
            ),
            (
                "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
                gc_pid_file.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        None,
        Duration::from_millis(500),
    );
    let host_kill = HeadlessHost::start(cfg_kill).expect("start kill");
    let mut client_kill = InProcessProtocolClient::connect_local_owner(&host_kill).await;
    let sid_kill = create_codex_session(&mut client_kill, &ws_kill).await;
    client_kill
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_kill.clone(),
            text: "hang".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt hang");
    let wait_pid_deadline = Instant::now() + Duration::from_secs(5);
    let gc_pid = loop {
        if let Ok(raw) = std::fs::read_to_string(&gc_pid_file)
            && let Ok(pid) = raw.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(
            Instant::now() < wait_pid_deadline,
            "发起软取消前必须先确认孙进程已启动并落盘 PID"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(
        host_kill.process_registry().is_pid_managed(gc_pid),
        "软取消前孙进程 {gc_pid} 必须处于受管进程树中"
    );
    client_kill
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_kill.clone(),
        }))
        .await
        .expect("cancel hang");
    let (_, _, kill_term) = collect_until_turn_end(&mut client_kill, &sid_kill, WAIT).await;
    assert!(kill_term.delta.item_key.ends_with(":error"));
    assert!(
        host_kill.process_registry().is_pid_managed(gc_pid),
        "单会话软取消超时绝不能株连强杀共享守护进程树 {gc_pid}"
    );
    host_kill.shutdown().await;
    let kill_reap_dl = Instant::now() + Duration::from_secs(2);
    loop {
        let managed = host_kill.process_registry().is_pid_managed(gc_pid);
        let alive = live_os_process_ids().expect("pids").contains(&gc_pid);
        if !managed && !alive {
            break;
        }
        assert!(
            Instant::now() < kill_reap_dl,
            "宿主停机后孙进程 {gc_pid} 仍存活"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 3) 未绑定外部噪声绝不重置看门狗。
}

async fn wait_pid_file_value(pid_file: &std::path::Path) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(raw) = std::fs::read_to_string(pid_file)
            && let Ok(pid) = raw.trim().parse::<u32>()
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "grandchild pid missing");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_pids_reaped(registry: &ManagedProcessRegistry, pids: &[u32]) {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let live = live_os_process_ids().expect("pids");
        if pids
            .iter()
            .all(|pid| !registry.is_pid_managed(*pid) && !live.contains(pid))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "健康会话归零后 Draining 旧代主/孙进程 {pids:?} 必须自动强杀回收"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn send_text_prompt(client: &mut InProcessProtocolClient, session_id: &str, text: &str) {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("send text prompt");
}

#[allow(clippy::too_many_lines)]
async fn verify_acp036_soft_cancel_isolation_preserves_healthy_session() {
    // 2b) 共享守护上存在并发健康会话时，单会话软取消超时仅注销自身路由并报错，
    // 严禁将健康的 SharedCodexDaemon 标为 Draining 或强杀同进程内其他健康会话（D8）。
    let tmp = TempTestDir::new("codex-036-iso");
    let gc_pid_file = tmp.sub("gc-iso.pid");
    let daemon_pid_file = tmp.sub("daemon-iso.pid");
    let late_fault_gate = tmp.sub("release-late-fault");
    let (cfg, ws_fault) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_cancel_isolation".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_PID_FILE".to_owned(),
                daemon_pid_file.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LATE_FAULT_GATE_FILE".to_owned(),
                late_fault_gate.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
                gc_pid_file.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        None,
        Duration::from_millis(300),
    );
    let ws_healthy = tmp.sub("ws-healthy");
    std::fs::create_dir_all(&ws_healthy).expect("ws_healthy");

    let host = HeadlessHost::start(cfg).expect("start iso host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid_fault = create_codex_session(&mut client, &ws_fault).await;
    let sid_healthy = create_codex_session(&mut client, &ws_healthy).await;

    send_text_prompt(&mut client, &sid_fault, "hang_fault").await;
    send_text_prompt(&mut client, &sid_healthy, "healthy_stream").await;

    let gc_pid = wait_pid_file_value(&gc_pid_file).await;
    let daemon_pid = wait_pid_file_value(&daemon_pid_file).await;
    let shared_pids = managed_pids_in(host.process_registry());
    assert!(shared_pids.contains(&daemon_pid));
    assert!(shared_pids.contains(&gc_pid));
    assert!(
        shared_pids.len() >= 2,
        "进程集合应包含共享守护主进程与孙进程 {gc_pid}：{shared_pids:?}"
    );

    // 对故障会话发起软取消，宽限期届满后仅故障会话报错，健康会话必须顺利跑完。
    client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_fault.clone(),
        }))
        .await
        .expect("cancel fault");

    observe_interleaved_cancel(&mut client, &sid_fault, &sid_healthy, &late_fault_gate).await;
    assert!(
        host.process_registry().is_pid_managed(gc_pid)
            && host.process_registry().is_pid_managed(daemon_pid),
        "单会话取消超时绝不能把健康的共享守护标为 Draining 或强杀"
    );

    // 卸载健康会话后，共享守护依然健康可复用同进程，新会话命中同一共享守护 PID。
    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_healthy.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete healthy session");
    let sid_reused = create_codex_session(&mut client, &ws_healthy).await;
    send_text_prompt(&mut client, &sid_reused, "reuse_after_cancel_timeout").await;
    let reused_text =
        observe_reuse_after_cancel(&mut client, &sid_fault, &sid_healthy, &sid_reused).await;
    let reused_pid: u32 = reused_text
        .split("iso-pid=")
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .expect("parse iso-pid");
    assert_eq!(
        reused_pid, daemon_pid,
        "reuse the same healthy shared daemon"
    );

    host.shutdown().await;
    wait_pids_reaped(host.process_registry(), &shared_pids).await;
    assert!(
        managed_pids_in(host.process_registry()).is_empty(),
        "宿主机关停后全部受管进程必须零残留"
    );
}

async fn observe_interleaved_cancel(
    client: &mut InProcessProtocolClient,
    sid_fault: &str,
    sid_healthy: &str,
    late_fault_gate: &Path,
) {
    let mut fault_failed = false;
    let mut healthy_turn_end = false;
    let mut healthy_text = String::new();
    let mut released = false;
    let deadline = Instant::now() + WAIT;
    while !fault_failed || !healthy_turn_end {
        let frame = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
            .expect("fault timeout and healthy completion");
        let ServerFrame::StreamDelta { frame: d, .. } = frame else {
            continue;
        };
        assert_no_late_fault_delta(&d.delta);
        if d.stream_id == sid_fault && is_turn_terminal(&d.delta) {
            assert!(!fault_failed, "fault emitted a second terminal");
            assert!(d.delta.item_key.ends_with(":error"));
            assert!(
                d.delta
                    .text_delta
                    .as_deref()
                    .is_some_and(|text| text.contains("软取消宽限期超时")),
                "only the soft-cancel timeout releases the late notifications"
            );
            fault_failed = true;
        }
        if d.stream_id == sid_healthy {
            if is_turn_terminal(&d.delta) {
                assert!(
                    released,
                    "healthy turn must remain active through the fault timeout"
                );
                assert!(d.delta.item_key.ends_with(":turn_end"));
                healthy_turn_end = true;
            } else if d.delta.kind == TimelineItemKind::AssistantMessage
                && let Some(chunk) = d.delta.text_delta
            {
                healthy_text.push_str(&chunk);
            }
        }
        // The protocol client can receive coalesced text frames under backpressure.
        if !released && fault_failed && healthy_text == "h0-h1-h2-h3-" {
            std::fs::write(late_fault_gate, []).expect("release late fault notifications");
            released = true;
        }
    }
    assert_eq!(healthy_text, "h0-h1-h2-h3-h4-h5-h6-h7-");
}

fn assert_no_late_fault_delta(delta: &TimelineDelta) {
    assert!(
        !delta
            .text_delta
            .as_deref()
            .is_some_and(|text| text.contains("late-fault-after-timeout")),
        "a late delta from the unregistered route escaped"
    );
}

async fn observe_reuse_after_cancel(
    client: &mut InProcessProtocolClient,
    sid_fault: &str,
    sid_healthy: &str,
    sid_reused: &str,
) -> String {
    let deadline = Instant::now() + WAIT;
    let mut text = String::new();
    loop {
        let frame = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
            .expect("reused turn completion");
        let ServerFrame::StreamDelta { frame: d, .. } = frame else {
            continue;
        };
        assert_no_late_fault_delta(&d.delta);
        if is_turn_terminal(&d.delta) {
            assert_ne!(d.stream_id, sid_fault, "fault emitted a second terminal");
            assert_ne!(
                d.stream_id, sid_healthy,
                "healthy turn emitted a second terminal"
            );
            if d.stream_id == sid_reused {
                assert!(d.delta.item_key.ends_with(":turn_end"));
                return text;
            }
        }
        if d.stream_id == sid_reused
            && d.delta.kind == TimelineItemKind::AssistantMessage
            && let Some(chunk) = d.delta.text_delta
        {
            text.push_str(&chunk);
        }
    }
}

async fn verify_acp036_noise_rejection() {
    let tmp_noise = TempTestDir::new("codex-036-noise");
    let (cfg_noise, ws_noise) = build_isolated_host_config(
        &tmp_noise,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "unbound_noise_only".to_owned(),
        )])),
        Duration::from_secs(4),
        Duration::from_millis(600),
        None,
        Duration::from_millis(500),
    );
    let host_noise = HeadlessHost::start(cfg_noise).expect("start noise");
    let mut client_noise = InProcessProtocolClient::connect_local_owner(&host_noise).await;
    let mut watch_client = InProcessProtocolClient::connect_local_owner(&host_noise).await;
    let _ = watch_client
        .subscribe_watch("watch-codex-noise", WatchTopic::SessionsSummary)
        .await
        .expect("subscribe SessionsSummary");

    let sid_noise = create_codex_session(&mut client_noise, &ws_noise).await;
    client_noise
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_noise.clone(),
            text: "noise".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt noise");

    // 持续外部噪声不重置看门狗：满 600ms 阈值后仅发出内存态软提示，绝不自动强杀回合。
    let mut warning: Option<TurnIdleWarningPayload> = None;
    let dl = Instant::now() + WAIT;
    while Instant::now() < dl && warning.is_none() {
        let Some(frame) = watch_client.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(summary),
            ..
        } = frame
            && let Some(item) = summary.into_iter().find(|s| s.session_id == sid_noise)
        {
            warning = item.idle_warning;
        }
    }
    let payload = warning.expect("外部噪声下满静默阈值必须发出内存态 TurnIdleWarning");
    assert!(payload.idle_secs >= 1);
    let check_dl = Instant::now() + Duration::from_millis(250);
    while Instant::now() < check_dl {
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) =
            client_noise.next_frame(Duration::from_millis(50)).await
            && d.stream_id == sid_noise
        {
            assert!(
                !is_turn_terminal(&d.delta),
                "静默软提示不得自动中止或强杀活跃回合：{:?}",
                d.delta
            );
        }
    }
    host_noise.shutdown().await;
}

async fn verify_acp036_approval_matrix() {
    // 4) 四态审批矩阵 + serverRequest/resolved + 越权与未知请求隔离 + 两阶段审计。
    let tmp_appr = TempTestDir::new("codex-036-appr");
    let wire_appr = tmp_appr.sub("appr.jsonl");
    let (cfg_appr, ws_appr) = build_isolated_host_config(
        &tmp_appr,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "approval_matrix".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_appr.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host_appr = HeadlessHost::start(cfg_appr).expect("start appr");
    let mut client_appr = InProcessProtocolClient::connect_local_owner(&host_appr).await;
    let sid_appr = create_codex_session(&mut client_appr, &ws_appr).await;
    client_appr
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_appr.clone(),
            text: "approve matrix".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt appr");

    let mut second_approval_id = None;
    let mut saw_resolved_cancel = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client_appr.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && let Some(card) = d.delta.approval_card
        {
            if card.tool_call_id == "cmd-resolved" && card.status == ApprovalCardStatus::Cancelled {
                saw_resolved_cancel = true;
            }
            if card.tool_call_id == "fc-real" && card.status == ApprovalCardStatus::Pending {
                assert_eq!(card.options.len(), 4);
                let option_ids: Vec<&str> = card
                    .options
                    .iter()
                    .map(|opt| opt.option_id.as_str())
                    .collect();
                assert_eq!(
                    option_ids,
                    vec!["accept", "acceptForSession", "decline", "cancel"]
                );
                second_approval_id = Some(card.approval_id.clone());
            }
            if saw_resolved_cancel && second_approval_id.is_some() {
                break;
            }
        }
    }
    assert!(saw_resolved_cancel);
    let real_appr_id = second_approval_id.expect("expected second approval fc-real");
    let decided = client_appr
        .approval_decide(
            &sid_appr,
            &real_appr_id,
            PermissionDecisionInput::Selected {
                option_id: "acceptForSession".to_owned(),
            },
        )
        .await
        .expect("decide fc-real");
    assert!(decided.applied);
    let (_, _, r_appr) = collect_until_turn_end(&mut client_appr, &sid_appr, WAIT).await;
    assert!(r_appr.delta.item_key.ends_with(":turn_end"));
    let audits = host_appr
        .control_store()
        .list_approval_audits(&sid_appr)
        .expect("audit lookup");
    assert!(audits.iter().any(|a| {
        a.approval_id == real_appr_id
            && a.decision == ApprovalAuditDecision::Selected
            && a.selected_option_id.as_deref() == Some("acceptForSession")
    }));
    host_appr.shutdown().await;
    let appr_log = std::fs::read_to_string(&wire_appr).expect("appr wire");
    assert!(
        appr_log.contains("\"id\":\"rogue-99\"") && appr_log.contains("\"decision\":\"cancel\"")
    );
    assert!(appr_log.contains("\"id\":7701") && appr_log.contains("-32601"));
    assert!(
        appr_log.contains("\"id\":7702") && appr_log.contains("\"decision\":\"acceptForSession\"")
    );

    // 5) approval_timeout = None 审批期间挂起不误杀 + collabAgentToolCall 子智能体发布栅栏与终态隔离。
}

async fn verify_acp036_collab_suspend() {
    let tmp_collab = TempTestDir::new("codex-036-collab");
    let (cfg_collab, ws_collab) = build_isolated_host_config(
        &tmp_collab,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "collab_subagent".to_owned(),
        )])),
        Duration::from_secs(4),
        Duration::from_millis(1200),
        None,
        Duration::from_millis(500),
    );
    let host_collab = HeadlessHost::start(cfg_collab).expect("start collab");
    let mut client_collab = InProcessProtocolClient::connect_local_owner(&host_collab).await;
    let sid_collab = create_codex_session(&mut client_collab, &ws_collab).await;
    client_collab
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_collab.clone(),
            text: "spawn subagent".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt collab");

    let mut saw_delegation = false;
    let mut saw_child_delta = false;
    let mut child_card_id = None;
    let deadline_c = Instant::now() + WAIT;
    while Instant::now() < deadline_c {
        let Some(frame) = client_collab.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame {
            assert_ne!(
                d.delta.text_delta.as_deref(),
                Some("stale-old-delta"),
                "旧执行污染当前展示"
            );
            if let Some(sub) = &d.delta.delegation {
                saw_delegation = true;
                assert_eq!(sub.subagent_session_id, "codex-child-thread-1");
                assert_eq!(sub.parent_session_id, sid_collab);
                assert_eq!(sub.status, SubagentStatus::Running);
            }
            if d.delta.subagent_session_id.as_deref() == Some("codex-child-thread-1")
                && d.delta.text_delta.as_deref() == Some("child-output")
            {
                assert!(saw_delegation);
                saw_child_delta = true;
            }
            if let Some(card) = &d.delta.approval_card {
                assert!(saw_delegation);
                assert_eq!(
                    card.subagent_session_id.as_deref(),
                    Some("codex-child-thread-1")
                );
                child_card_id = Some(card.approval_id.clone());
            }
            if saw_delegation && saw_child_delta && child_card_id.is_some() {
                break;
            }
        }
    }
    assert!(saw_delegation);
    assert!(saw_child_delta);
    let cid = child_card_id.expect("child approval card");
    tokio::time::sleep(Duration::from_millis(1600)).await;
    client_collab
        .approval_decide(
            &sid_collab,
            &cid,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("decide child approval");
    let (post_deltas, _, r_collab) =
        collect_until_turn_end(&mut client_collab, &sid_collab, WAIT).await;
    assert!(r_collab.delta.item_key.ends_with(":turn_end"));
    let post_text: String = post_deltas
        .iter()
        .filter(|d| d.delta.subagent_session_id.is_none())
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(post_text.contains("root-continues"));
    host_collab.shutdown().await;
}

async fn verify_acp036_finite_approval_timeout() {
    // 6) approval_timeout = Some(250ms) 有限审批超时自动取消并上报错误终态。
    let tmp_appr_to = TempTestDir::new("codex-036-appr-timeout");
    let wire_appr_to = tmp_appr_to.sub("appr-timeout.jsonl");
    let (cfg_appr_to, ws_appr_to) = build_isolated_host_config(
        &tmp_appr_to,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "approval_suspend".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_appr_to.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        Some(Duration::from_millis(450)),
        Duration::from_millis(500),
    );
    let host_appr_to = HeadlessHost::start(cfg_appr_to).expect("start appr timeout");
    let mut client_appr_to = InProcessProtocolClient::connect_local_owner(&host_appr_to).await;
    let sid_appr_to = create_codex_session(&mut client_appr_to, &ws_appr_to).await;
    client_appr_to
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_appr_to.clone(),
            text: "approval timeout".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt appr timeout");
    let (_to_deltas, to_approvals, to_term) =
        collect_until_turn_end(&mut client_appr_to, &sid_appr_to, WAIT).await;
    assert!(to_term.delta.item_key.ends_with(":error"));
    assert!(to_approvals.iter().any(|c| c.tool_call_id == "cmd-suspend"));
    assert!(
        to_approvals
            .iter()
            .any(|c| c.tool_call_id == "cmd-suspend" && c.status == ApprovalCardStatus::Cancelled)
    );
    host_appr_to.shutdown().await;
    let appr_to_wire = std::fs::read_to_string(&wire_appr_to).expect("appr timeout wire");
    assert!(appr_to_wire.contains("\"method\":\"turn/start\""));
    assert!(!appr_to_wire.contains("\"decision\":\"accept\""));
}

#[tokio::test]
async fn staged_attachment_protocol_finish_and_cancel_keep_separate_grace_windows() {
    let tmp = TempTestDir::new("codex-519-protocol");
    let (host, workspace) = staged_attachment_test_host(&tmp, WAIT);
    let delay = Duration::from_secs(1);
    host.harness_adapter()
        .set_staged_attachment_cleanup_delay(delay);
    let grant = admit_owner_grant(&host);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let session = create_codex_session(&mut client, &workspace).await;
    let first_blob = "0005190000000011";
    let second_blob = "0005190000000012";
    for (blob, fill) in [(first_blob, b'A'), (second_blob, b'B')] {
        host.stage_ephemeral_blob_for_grant(
            &grant,
            blob.to_owned(),
            "image/png".to_owned(),
            attachment_png(fill),
            i64::MAX / 2,
        )
        .await
        .expect("stage protocol upload");
    }

    send_attachment_prompt(&mut client, &session, "attachment-normal", first_blob).await;
    let first = attachment_wire_path(
        &attachment_wire_request(&tmp, "turn/start", "attachment-normal").await,
    );
    assert_staged_attachment(&host, &first, first_blob);
    let first_released = Instant::now();
    release_attachment_gate(&tmp, "finish", "turn-1");
    let (_, _, finished) = collect_until_turn_end(&mut client, &session, WAIT).await;
    assert!(finished.delta.item_key.ends_with(":turn_end"));
    assert_staged_attachment(&host, &first, first_blob);
    tokio::time::sleep_until((first_released + delay / 2).into()).await;
    assert_staged_attachment(&host, &first, first_blob);

    send_attachment_prompt(&mut client, &session, "attachment-cancel", second_blob).await;
    let second = attachment_wire_path(
        &attachment_wire_request(&tmp, "turn/start", "attachment-cancel").await,
    );
    assert_ne!(first, second);
    assert_staged_attachment(&host, &second, second_blob);
    wait_for_attachment_removal(&first, WAIT).await;
    assert!(
        first_released.elapsed() >= delay,
        "normal turn grace ended early"
    );
    assert_staged_attachment(&host, &second, second_blob);

    let cancel_sent = Instant::now();
    client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: session.clone(),
        }))
        .await
        .expect("cancel second attachment prompt");
    let (_, _, cancelled) = collect_until_turn_end(&mut client, &session, WAIT).await;
    assert!(cancelled.delta.item_key.ends_with(":turn_end"));
    let wire = std::fs::read_to_string(tmp.sub("wire.jsonl")).expect("cancel wire");
    assert!(
        wire.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|request| request["method"] == "turn/interrupt"
                && request["params"]["turnId"] == "turn-2")
    );
    assert_staged_attachment(&host, &second, second_blob);
    tokio::time::sleep_until((cancel_sent + delay / 2).into()).await;
    assert_staged_attachment(&host, &second, second_blob);
    wait_for_attachment_removal(&second, WAIT).await;
    assert!(
        cancel_sent.elapsed() >= delay,
        "cancelled turn grace ended early"
    );
    for (blob, fill) in [(first_blob, b'A'), (second_blob, b'B')] {
        let permanent = blob_file_path(&host.paths().blobs_dir, blob).expect("permanent blob path");
        let permanent_bytes = std::fs::read(permanent).expect("permanent bytes");
        assert!(
            permanent_bytes.eq(&attachment_png(fill)),
            "permanent attachment changed"
        );
    }
    host.shutdown().await;
}

#[tokio::test]
async fn staged_attachment_late_steer_response_uses_its_own_cleanup() {
    let tmp = TempTestDir::new("codex-519-late-steer");
    let (host, workspace) = staged_attachment_test_host(&tmp, WAIT);
    let delay = Duration::from_millis(750);
    host.harness_adapter()
        .set_staged_attachment_cleanup_delay(delay);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let session_id = create_codex_session(&mut client, &workspace).await;
    let steer_blob = "0005190000000001".to_owned();
    let next_blob = "0005190000000002".to_owned();
    for (blob, fill) in [(&steer_blob, b'A'), (&next_blob, b'B')] {
        host.transcript_store()
            .expect("store")
            .put_blob(
                blob,
                Some(&session_id),
                "image/png",
                &attachment_png(fill),
                None,
            )
            .expect("persist fixture attachment");
    }
    let mut opened = start_direct_attachment_session(&host, &workspace, Some(session_id)).await;

    let first_turn = start_attachment_turn(&mut opened, "attachment-first", &[]).await;
    assert_eq!(
        opened
            .handle
            .steer(
                "attachment-steer-live",
                std::slice::from_ref(&steer_blob),
                &first_turn
            )
            .await,
        Ok(first_turn.clone())
    );
    let live = attachment_wire_request(&tmp, "turn/steer", "attachment-steer-live").await;
    let live_path = attachment_wire_path(&live);
    assert_eq!(live["params"]["expectedTurnId"], first_turn);
    tokio::time::sleep(delay + Duration::from_millis(100)).await;
    assert_staged_attachment(&host, &live_path, &steer_blob);

    let late = spawn_attachment_steer(
        &opened,
        "attachment-steer-late",
        steer_blob.clone(),
        first_turn.clone(),
    );
    let late_request = attachment_wire_request(&tmp, "turn/steer", "attachment-steer-late").await;
    let late_path = attachment_wire_path(&late_request);
    assert_eq!(late_request["params"]["expectedTurnId"], first_turn);
    assert_ne!(late_path, live_path);
    assert_staged_attachment(&host, &late_path, &steer_blob);
    release_attachment_gate(&tmp, "finish", &first_turn);
    expect_attachment_turn_finished(&mut opened, "end_turn").await;
    assert_staged_attachment(&host, &live_path, &steer_blob);

    let next_turn = start_attachment_turn(
        &mut opened,
        "attachment-hold-after-first",
        std::slice::from_ref(&next_blob),
    )
    .await;
    let next = attachment_wire_request(&tmp, "turn/start", "attachment-hold-after-first").await;
    let next_path = attachment_wire_path(&next);
    assert_ne!(next_turn, first_turn);
    let late_released = Instant::now();
    release_attachment_gate(&tmp, "steer", &first_turn);
    assert_eq!(late.await.expect("late steer task"), Ok(first_turn));
    assert_staged_attachment(&host, &late_path, &steer_blob);
    wait_for_attachment_removal(&live_path, WAIT).await;
    wait_for_attachment_removal(&late_path, WAIT).await;
    assert!(
        late_released.elapsed() >= delay,
        "late steer grace ended early"
    );
    assert_staged_attachment(&host, &next_path, &next_blob);
    replay_previous_attachment_finish(&tmp, &mut opened, &next_turn).await;
    tokio::time::sleep(delay + Duration::from_millis(100)).await;
    assert_staged_attachment(&host, &next_path, &next_blob);
    opened
        .handle
        .cancel()
        .await
        .expect("interrupt live next turn");
    expect_attachment_turn_finished(&mut opened, "cancelled").await;
    assert_staged_attachment(&host, &next_path, &next_blob);
    wait_for_attachment_removal(&next_path, WAIT).await;

    check_attachment_steer_rejected_and_late_while_idle(&host, &tmp, &mut opened, steer_blob).await;
    opened
        .handle
        .shutdown()
        .await
        .expect("close direct session");
    host.shutdown().await;
}

async fn replay_previous_attachment_finish(
    tmp: &TempTestDir,
    opened: &mut OpenedHarnessSession,
    active_turn: &str,
) {
    release_attachment_gate(tmp, "repeat", active_turn);
    read_attachment_event(opened, |event| {
        matches!(
            event,
            HarnessStreamEvent::Delta { text_delta: Some(text), .. }
                if text == "duplicate-turn-finish-sent"
        )
    })
    .await;
}

async fn check_attachment_steer_rejected_and_late_while_idle(
    host: &HeadlessHost,
    tmp: &TempTestDir,
    opened: &mut OpenedHarnessSession,
    blob: String,
) {
    let turn = start_attachment_turn(opened, "attachment-idle-late", &[]).await;
    let rejected_text = "attachment-steer-rejected";
    let rejected = spawn_attachment_steer(opened, rejected_text, blob.clone(), turn.clone());
    let rejected_path =
        attachment_wire_path(&attachment_wire_request(tmp, "turn/steer", rejected_text).await);
    assert_staged_attachment(host, &rejected_path, &blob);
    release_attachment_gate(tmp, "reject", &turn);
    assert_eq!(
        rejected.await.expect("rejected steer task"),
        Err(ContractErrorCategory::InvalidRequest)
    );
    assert!(
        !rejected_path.exists(),
        "rejected attachment should already be removed"
    );

    let late_text = "attachment-steer-late-idle";
    let late = spawn_attachment_steer(opened, late_text, blob.clone(), turn.clone());
    let late_path =
        attachment_wire_path(&attachment_wire_request(tmp, "turn/steer", late_text).await);
    assert_staged_attachment(host, &late_path, &blob);
    release_attachment_gate(tmp, "finish", &turn);
    expect_attachment_turn_finished(opened, "end_turn").await;
    release_attachment_gate(tmp, "steer", &turn);
    assert_eq!(late.await.expect("idle late steer task"), Ok(turn));
    assert_staged_attachment(host, &late_path, &blob);
    wait_for_attachment_removal(&late_path, WAIT).await;
}

#[tokio::test]
async fn staged_attachment_steer_timeout_keeps_file_until_turn_finishes() {
    let tmp = TempTestDir::new("codex-519-steer-timeout");
    let (host, workspace) = staged_attachment_test_host(&tmp, Duration::from_secs(2));
    let delay = Duration::from_millis(750);
    host.harness_adapter()
        .set_staged_attachment_cleanup_delay(delay);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let session = create_codex_session(&mut client, &workspace).await;
    let blob = "0005190000000031".to_owned();
    host.transcript_store()
        .expect("store")
        .put_blob(
            &blob,
            Some(&session),
            "image/png",
            &attachment_png(b'T'),
            None,
        )
        .expect("persist steer attachment");
    let mut opened = start_direct_attachment_session(&host, &workspace, Some(session)).await;
    let turn = start_attachment_turn(&mut opened, "attachment-turn-with-timeout", &[]).await;

    let text = "attachment-steer-timeout";
    let steer = spawn_attachment_steer(&opened, text, blob.clone(), turn.clone());
    let request = attachment_wire_request(&tmp, "turn/steer", text).await;
    assert_eq!(request["params"]["expectedTurnId"], turn);
    let path = attachment_wire_path(&request);
    assert_staged_attachment(&host, &path, &blob);
    assert_eq!(
        steer.await.expect("steer task"),
        Err(ContractErrorCategory::InternalUnavailable)
    );
    tokio::time::sleep(delay + Duration::from_millis(100)).await;
    assert_staged_attachment(&host, &path, &blob);

    let released = Instant::now();
    release_attachment_gate(&tmp, "finish", &turn);
    expect_attachment_turn_finished(&mut opened, "end_turn").await;
    assert_staged_attachment(&host, &path, &blob);
    wait_for_attachment_removal(&path, WAIT).await;
    assert!(
        released.elapsed() >= delay,
        "timed-out steer grace ended early"
    );
    opened
        .handle
        .shutdown()
        .await
        .expect("close attachment session");
    host.shutdown().await;
}

#[tokio::test]
async fn staged_attachment_shutdown_and_disconnect_drain_pending_turns() {
    for active_prompt in ["attachment-hold", "attachment-disconnect"] {
        let tmp = TempTestDir::new(active_prompt);
        let (host, workspace) = staged_attachment_test_host(&tmp, WAIT);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let session = create_codex_session(&mut client, &workspace).await;
        let blob = "0005190000000021".to_owned();
        let png = attachment_png(b'S');
        host.transcript_store()
            .expect("store")
            .put_blob(&blob, Some(&session), "image/png", &png, None)
            .expect("persist fixture attachment");
        let mut opened = start_direct_attachment_session(&host, &workspace, Some(session)).await;
        let blob_ids = std::slice::from_ref(&blob);

        let before_close = "attachment-before-close";
        let waiting_turn = start_attachment_turn(&mut opened, before_close, blob_ids).await;
        let waiting_path =
            attachment_wire_path(&attachment_wire_request(&tmp, "turn/start", before_close).await);
        release_attachment_gate(&tmp, "finish", &waiting_turn);
        expect_attachment_turn_finished(&mut opened, "end_turn").await;

        let active_turn = start_attachment_turn(&mut opened, active_prompt, blob_ids).await;
        let active_path =
            attachment_wire_path(&attachment_wire_request(&tmp, "turn/start", active_prompt).await);
        assert_staged_attachment(&host, &waiting_path, &blob);
        assert_staged_attachment(&host, &active_path, &blob);
        let directory = active_path.parent().expect("session staging directory");
        assert_eq!(waiting_path.parent(), Some(directory));
        let pids = managed_pids_in(host.process_registry());
        assert_eq!(pids.len(), 1);
        let pid = pids[0];

        if active_prompt == "attachment-hold" {
            assert_shared_attachment_session_shutdown(
                &host,
                &tmp,
                &workspace,
                &opened,
                &active_turn,
                &blob,
            )
            .await;
            assert_eq!(managed_pids_in(host.process_registry()), pids);
        } else {
            release_attachment_gate(&tmp, "disconnect", &active_turn);
            read_attachment_event(&mut opened, |event| {
                matches!(event, HarnessStreamEvent::Failed { .. })
            })
            .await;
            assert!(
                !directory.exists(),
                "disconnect must drain attachment work before failure"
            );
        }

        host.shutdown().await;
        wait_until_pid_exited(
            host.process_registry(),
            pid,
            WAIT,
            "staged attachment host shutdown",
        )
        .await;
        let permanent =
            blob_file_path(&host.paths().blobs_dir, &blob).expect("permanent blob path");
        let permanent_bytes = std::fs::read(permanent).expect("permanent bytes");
        assert!(permanent_bytes.eq(&png), "permanent attachment changed");
    }
}

async fn assert_shared_attachment_session_shutdown(
    host: &HeadlessHost,
    tmp: &TempTestDir,
    workspace: &Path,
    opened: &OpenedHarnessSession,
    active_turn: &str,
    blob: &str,
) {
    let mut sibling = start_direct_attachment_session(host, workspace, None).await;
    let late_text = "attachment-steer-late-close";
    let late = spawn_attachment_steer(opened, late_text, blob.to_owned(), active_turn.to_owned());
    let late_path =
        attachment_wire_path(&attachment_wire_request(tmp, "turn/steer", late_text).await);
    assert_staged_attachment(host, &late_path, blob);
    let directory = late_path.parent().expect("session staging directory");

    tokio::time::timeout(WAIT, opened.handle.shutdown())
        .await
        .expect("session shutdown while default grace is pending")
        .expect("close the staging session");
    assert!(
        !directory.exists(),
        "shutdown must drain the session staging directory"
    );
    release_attachment_gate(tmp, "steer", active_turn);
    assert_eq!(
        late.await.expect("close-time steer task"),
        Ok(active_turn.to_owned())
    );
    assert!(
        !directory.exists(),
        "late acknowledgment must not recreate staging"
    );

    let sibling_turn = start_attachment_turn(&mut sibling, "attachment-sibling", &[]).await;
    release_attachment_gate(tmp, "finish", &sibling_turn);
    expect_attachment_turn_finished(&mut sibling, "end_turn").await;
    sibling.handle.shutdown().await.expect("close sibling");
}

async fn send_attachment_prompt(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    text: &str,
    blob: &str,
) {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: vec![blob.to_owned()],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .expect("submit protocol attachment prompt");
}

fn staged_attachment_test_host(
    tmp: &TempTestDir,
    request_timeout: Duration,
) -> (HeadlessHost, PathBuf) {
    let gates = tmp.sub("gates");
    std::fs::create_dir_all(&gates).expect("attachment gates");
    let (config, workspace) = build_isolated_host_config(
        tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "staged_attachment_lifecycle".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                tmp.sub("wire.jsonl").to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_ATTACHMENT_GATES".to_owned(),
                gates.to_string_lossy().into_owned(),
            ),
        ])),
        request_timeout,
        Duration::from_secs(20),
        None,
        Duration::from_secs(1),
    );
    (HeadlessHost::start(config).expect("start host"), workspace)
}

fn attachment_png(fill: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    png.resize(2 * 1024 * 1024 + 64, fill);
    png
}

async fn start_direct_attachment_session(
    host: &HeadlessHost,
    workspace: &Path,
    root_session_id: Option<String>,
) -> OpenedHarnessSession {
    host.harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: workspace.to_string_lossy().into_owned(),
            root_session_id,
        })
        .await
        .expect("start direct attachment session")
}

async fn start_attachment_turn(
    opened: &mut OpenedHarnessSession,
    text: &str,
    blobs: &[String],
) -> String {
    opened
        .handle
        .prompt(text, blobs)
        .await
        .expect("start fixture turn");
    let event = read_attachment_event(opened, |event| {
        matches!(event, HarnessStreamEvent::TurnStarted { .. })
    })
    .await;
    let HarnessStreamEvent::TurnStarted { native_turn_id } = event else {
        unreachable!("event was filtered to TurnStarted");
    };
    native_turn_id
}

async fn expect_attachment_turn_finished(opened: &mut OpenedHarnessSession, reason: &str) {
    let event = read_attachment_event(opened, |event| {
        matches!(event, HarnessStreamEvent::TurnFinished { .. })
    })
    .await;
    assert!(
        matches!(event, HarnessStreamEvent::TurnFinished { stop_reason } if stop_reason == reason)
    );
}

async fn read_attachment_event(
    opened: &mut OpenedHarnessSession,
    accepted: impl Fn(&HarnessStreamEvent) -> bool,
) -> HarnessStreamEvent {
    tokio::time::timeout(WAIT, async {
        loop {
            let event = opened
                .events
                .recv()
                .await
                .expect("attachment session event");
            if accepted(&event) {
                return event;
            }
            assert!(
                !matches!(event, HarnessStreamEvent::Failed { .. }),
                "{event:?}"
            );
        }
    })
    .await
    .expect("timed out waiting for attachment session event")
}

fn spawn_attachment_steer(
    opened: &OpenedHarnessSession,
    text: &'static str,
    blob: String,
    turn: String,
) -> tokio::task::JoinHandle<Result<String, ContractErrorCategory>> {
    let handle = Arc::clone(&opened.handle);
    tokio::spawn(async move { handle.steer(text, &[blob], &turn).await })
}

async fn attachment_wire_request(tmp: &TempTestDir, method: &str, text: &str) -> Value {
    let wire = tmp.sub("wire.jsonl");
    tokio::time::timeout(WAIT, async {
        loop {
            if let Ok(frames) = std::fs::read_to_string(&wire)
                && let Some(request) = frames
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .find(|request| {
                        request["method"] == method && request["params"]["input"][0]["text"] == text
                    })
            {
                return request;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("mock did not receive {method} for {text}"))
}

fn attachment_wire_path(request: &Value) -> PathBuf {
    let image = &request["params"]["input"][1];
    assert_eq!(image["type"], "localImage");
    let path = image["path"].as_str().expect("localImage path");
    assert_eq!(image.as_object().expect("localImage object").len(), 2);
    PathBuf::from(path)
}

fn release_attachment_gate(tmp: &TempTestDir, action: &str, turn: &str) {
    std::fs::write(tmp.sub("gates").join(format!("{action}-{turn}")), [])
        .expect("release attachment gate");
}

fn assert_staged_attachment(host: &HeadlessHost, path: &Path, blob: &str) {
    assert!(
        path.starts_with(
            auriga_platform::paths::canonicalize_workspace_path(&host.paths().data_dir)
                .expect("physical host root")
                .join("runtime")
                .join("staged-attachments")
                .join("codex")
        )
    );
    assert_eq!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("png")
    );
    let staged_meta = std::fs::metadata(path).expect("staged metadata");
    assert!(!staged_meta.permissions().readonly());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            staged_meta.permissions().mode() & 0o777,
            0o600,
            "Unix 暂存副本必须严格保持 0600 私有读写权限"
        );
    }
    let original = blob_file_path(&host.paths().blobs_dir, blob).expect("permanent blob path");
    let staged_bytes = std::fs::read(path).expect("staged bytes");
    let original_bytes = std::fs::read(original).expect("permanent blob bytes");
    assert!(
        staged_bytes.eq(&original_bytes),
        "staged attachment differs from the Blob"
    );
}

async fn wait_for_attachment_removal(path: &Path, timeout: Duration) {
    tokio::time::timeout(timeout, async {
        while path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("attachment path still exists: {}", path.display()));
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_037_codex_attachments_inline_temp_local_image_and_guards_e2e() {
    let tmp = TempTestDir::new("codex-037-att");
    let wire_log = tmp.sub("att-wire.jsonl");
    let _log_guard = install_test_logger(&tmp);
    let (cfg, ws_a) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start host");
    let owner_grant = admit_owner_grant(&host);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let sid_a = create_codex_session(&mut client, &ws_a).await;
    let ws_b = tmp.sub("workspace-b");
    std::fs::create_dir_all(&ws_b).expect("ws_b");
    let CommandResponse::SessionCreate(created_b) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_b.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session b")
    else {
        panic!("expected SessionCreate b");
    };
    let sid_b = created_b.session_id;

    let (id_small, id_big, id_txt, id_svg) =
        stage_and_verify_acp037_guards(&host, &mut client, &ws_a, &sid_a, &sid_b, &owner_grant)
            .await;

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "deliver attachments".to_owned(),
            attachment_blob_ids: vec![id_small, id_big.clone(), id_txt, id_svg],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("deliver valid attachments");
    let (_, _, reason) = collect_until_turn_end(&mut client, &sid_a, WAIT).await;
    assert!(reason.delta.item_key.ends_with(":turn_end"));

    let wire_text = std::fs::read_to_string(&wire_log).expect("read wire");
    assert!(!wire_text.contains("bad-after-staging-first-attachment"));
    let turn_start_line = wire_text
        .lines()
        .rfind(|l| l.contains("\"method\":\"turn/start\"") && l.contains("deliver attachments"))
        .expect("deliver attachments turn/start line");
    let parsed: Value = serde_json::from_str(turn_start_line).expect("parse turn/start");
    let inputs = parsed["params"]["input"].as_array().expect("input array");
    assert_eq!(inputs[0]["type"], "text");
    assert_eq!(inputs[1]["type"], "image");
    assert!(
        inputs[1]["url"]
            .as_str()
            .is_some_and(|u| u.starts_with("data:image/png;base64,"))
    );
    assert_eq!(inputs[2]["type"], "localImage");
    let local_img_path = PathBuf::from(inputs[2]["path"].as_str().expect("localImage path"));
    assert_staged_attachment(&host, &local_img_path, &id_big);
    // ACP-037（现行 spec.md 私有可读写语义）：改写已交付的 localImage 副本绝不影响工作区原件与永久 Blob，
    // 也不影响同图再次交付产生的新副本。
    std::fs::write(&local_img_path, b"mutated-staged-copy").expect("mutate writable staged copy");
    let workspace_original = ws_a.join("source-image.png");
    let permanent = blob_file_path(&host.paths().blobs_dir, &id_big).expect("permanent blob path");
    assert_eq!(
        std::fs::read(&workspace_original).expect("workspace original after mutate"),
        std::fs::read(&permanent).expect("permanent after mutate"),
        "改写交付副本绝不得污染工作区原件或永久 Blob"
    );
    assert_eq!(inputs[3]["type"], "text");
    assert_eq!(inputs[4]["type"], "text");

    let temp_parent = local_img_path.parent().expect("temp parent").to_path_buf();
    host.shutdown().await;
    assert!(
        !temp_parent.exists(),
        "停机后受控临时目录 {temp_parent:?} 必须被彻底删除"
    );
    let original_bytes = std::fs::read(workspace_original).expect("workspace original");
    let permanent_bytes = std::fs::read(permanent).expect("permanent attachment");
    assert!(
        original_bytes.eq(&permanent_bytes),
        "workspace original or permanent attachment changed"
    );
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            "CROSS_SECRET_34",
            "EPHEM_SECRET_34",
            "TEXT_SECRET_34",
            "SECRET_SVG_34",
        ],
    );
    verify_acp037_drop_cleans_readonly_temp_dir().await;
}

async fn verify_acp037_drop_cleans_readonly_temp_dir() {
    let tmp = TempTestDir::new("codex-037-drop");
    let wire_drop = tmp.sub("drop-wire.jsonl");
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_drop.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start drop host");
    let grant = admit_owner_grant(&host);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;

    let mut big_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png.resize(2 * 1024 * 1024 + 64, 0x43);
    let drop_blob_id = "00d0000000000034".to_owned();
    host.stage_ephemeral_blob_for_grant(
        &grant,
        drop_blob_id.clone(),
        "image/png".to_owned(),
        big_png,
        i64::MAX / 2,
    )
    .await
    .expect("stage drop blob");
    host.claim_for_grant_for_test(&grant, std::slice::from_ref(&drop_blob_id), &sid, 1000)
        .expect("claim drop blob");

    let mut opened = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some(sid),
        })
        .await
        .expect("start direct session for drop test");
    opened
        .handle
        .prompt("drop-temp-check", &[drop_blob_id])
        .await
        .expect("submit drop temp check");
    let ev_deadline = Instant::now() + WAIT;
    while Instant::now() < ev_deadline {
        if let Some(auriga_node::test_support::harness::HarnessStreamEvent::TurnFinished {
            ..
        }) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .ok()
            .flatten()
        {
            break;
        }
    }

    let wire_text = std::fs::read_to_string(&wire_drop).expect("read drop wire");
    let line = wire_text
        .lines()
        .find(|l| l.contains("\"method\":\"turn/start\""))
        .expect("drop turn/start line");
    let parsed: Value = serde_json::from_str(line).expect("parse drop turn/start");
    let local_img = PathBuf::from(
        parsed["params"]["input"][1]["path"]
            .as_str()
            .expect("drop localImage path"),
    );
    let drop_temp_dir = local_img.parent().expect("drop temp dir").to_path_buf();
    assert!(local_img.is_file());

    // 不显式调用 shutdown()，直接 Drop 会话句柄触发停机回收与受控私有临时目录清理。
    drop(opened);
    let clean_deadline = Instant::now() + Duration::from_secs(3);
    while drop_temp_dir.exists() && Instant::now() < clean_deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        !drop_temp_dir.exists(),
        "直接 Drop 会话句柄后受控私有临时目录 {} 必须被自动清理",
        drop_temp_dir.display()
    );
    host.shutdown().await;
}

async fn stage_and_verify_acp037_guards(
    host: &HeadlessHost,
    client: &mut InProcessProtocolClient,
    ws_a: &Path,
    sid_a: &str,
    sid_b: &str,
    owner_grant: &ConnectionGrant,
) -> (String, String, String, String) {
    let small_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsmall".to_vec();
    let source = ws_a.join("source-image.png");
    std::fs::write(&source, attachment_png(b'B')).expect("write workspace original");
    let big_png = std::fs::read(source).expect("read workspace attachment");
    let svg_secret =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>SECRET_SVG_34</script></svg>".to_vec();

    let id_b = "00b0000000000034".to_owned();
    let id_ephem = "00e0000000000034".to_owned();
    let id_small = "00a1000000000034".to_owned();
    let id_big = "00a2000000000034".to_owned();
    let id_txt = "00a3000000000034".to_owned();
    let id_svg = "00a4000000000034".to_owned();

    for (bid, mime, data) in [
        (&id_b, "text/plain", b"CROSS_SECRET_34".to_vec()),
        (&id_ephem, "text/plain", b"EPHEM_SECRET_34".to_vec()),
        (&id_small, "image/png", small_png),
        (&id_big, "image/png", big_png),
        (&id_txt, "text/plain", b"TEXT_SECRET_34".to_vec()),
        (&id_svg, "image/png", svg_secret),
    ] {
        host.stage_ephemeral_blob_for_grant(
            owner_grant,
            bid.clone(),
            mime.to_owned(),
            data,
            i64::MAX / 2,
        )
        .await
        .expect("stage blob");
    }
    host.claim_for_grant_for_test(owner_grant, std::slice::from_ref(&id_b), sid_b, 1000)
        .expect("claim b");

    // 1) 控制面第一道防线：拒绝他会话已转正、前缀伪造及路径穿越 ID。
    for bad in [
        id_b.clone(),
        "tz-1234567890abcdef".to_owned(),
        "cm-1234567890abcdef".to_owned(),
        "../secret".to_owned(),
    ] {
        let rej = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid_a.to_owned(),
                text: "bad".to_owned(),
                attachment_blob_ids: vec![bad.clone()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("bad attachment must be rejected by control plane");
        assert_eq!(rej.0, ContractErrorCategory::InvalidRequest, "bad={bad}");
    }

    // 2) 下行 Adapter 第二道纵深防线：直接绕过控制面投递他人已转正/未转正临时/伪造 ID 均被拒绝。
    let opened_direct = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_a.to_string_lossy().into_owned(),
            root_session_id: Some(sid_a.to_owned()),
        })
        .await
        .expect("open direct adapter session for guard check");
    for bad in [
        id_b.clone(),
        id_ephem,
        "tz-1234567890abcdef".to_owned(),
        "cm-1234567890abcdef".to_owned(),
        "../secret".to_owned(),
    ] {
        let err = opened_direct
            .handle
            .prompt("bad-direct", std::slice::from_ref(&bad))
            .await
            .err();
        assert_eq!(
            err,
            Some(ContractErrorCategory::InvalidRequest),
            "direct bad={bad}"
        );
    }
    assert_partial_attachment_rollback(host, &opened_direct, sid_a, id_b).await;
    opened_direct
        .handle
        .prompt("healthy-after-bad-direct", &[])
        .await
        .expect("拦截非法附件后同会话仍应保持健康可继续交互");
    opened_direct
        .handle
        .shutdown()
        .await
        .expect("shutdown direct guard session");

    (id_small, id_big, id_txt, id_svg)
}

async fn assert_partial_attachment_rollback(
    host: &HeadlessHost,
    opened: &OpenedHarnessSession,
    session: &str,
    unowned_blob: String,
) {
    let rollback_blob = "00a5000000000034".to_owned();
    host.transcript_store()
        .expect("store")
        .put_blob(
            &rollback_blob,
            Some(session),
            "image/png",
            &attachment_png(b'R'),
            None,
        )
        .expect("permanent attachment used for rollback check");
    let staging_root = staged_attachments_dir_for_harness(&host.paths().data_dir, "codex");
    assert!(
        !staging_root.exists(),
        "earlier rejected inputs did not stage attachments"
    );
    assert_eq!(
        opened
            .handle
            .prompt(
                "bad-after-staging-first-attachment",
                &[rollback_blob, unowned_blob]
            )
            .await,
        Err(ContractErrorCategory::InvalidRequest)
    );
    let mut staged_sessions =
        std::fs::read_dir(staging_root).expect("the valid first attachment staged in this root");
    let staged_session = staged_sessions
        .next()
        .expect("staged session")
        .expect("staged entry");
    assert!(staged_sessions.next().is_none());
    assert!(
        std::fs::read_dir(staged_session.path())
            .expect("session staging directory")
            .next()
            .is_none(),
        "the first localImage must be rolled back immediately"
    );
}

#[tokio::test]
async fn acp_038_dual_track_routing_no_fallback_and_cross_track_isolation_e2e() {
    let tmp = TempTestDir::new("codex-038-route");
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("ws");
    let reg = ManagedProcessRegistry::new();

    let route_wire_log = tmp.sub("route-wire.jsonl");
    let cfg = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "error_on_thread_start".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            route_wire_log.to_string_lossy().into_owned(),
        ),
    ]));
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(2),
    )
    .expect("driver catalog");

    let err = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some("sess-no-fallback".to_owned()),
        })
        .await
        .err();
    assert_eq!(err, Some(ContractErrorCategory::HarnessQuotaExhausted));
    let route_wire = std::fs::read_to_string(&route_wire_log).expect("route wire log");
    assert!(
        route_wire.contains("\"thread/start\""),
        "必须确认真实走到原生 thread/start 报错且未回退 ACP：{route_wire}"
    );

    assert_eq!(
        adapter
            .delete_native_session(
                HarnessLaunchSpec {
                    harness_id: "mock-acp".to_owned(),
                    workspace_path: ws.to_string_lossy().into_owned(),
                    root_session_id: None,
                },
                "codex-thread:t-999".to_owned(),
            )
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    assert_eq!(
        adapter
            .resume_session(
                HarnessLaunchSpec {
                    harness_id: "codex".to_owned(),
                    workspace_path: ws.to_string_lossy().into_owned(),
                    root_session_id: Some("sess-1".to_owned()),
                },
                "acp:sess-999".to_owned(),
            )
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    adapter.shutdown().await;
}

#[tokio::test]
#[ignore = "真实本机 codex app-server --stdio L6 生命周期探针，缺 codex 二进制时显式 panic 阻断假阳性"]
async fn acp_038_real_codex_app_server_lifecycle_probe() {
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let default_cfg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&default_cfg, "codex", &login_env)
        .expect("L6 生命周期探针前提缺失：PATH 中未发现真实 codex 可执行文件");

    let audit = harness_audit::Audit::default();
    audit.codex();
    let tmp = TempTestDir::new("codex-l6-lifecycle");
    let _log_guard = install_test_logger(&tmp);
    let mut cfg_reg = HarnessRegistryConfig::new();
    cfg_reg.register("codex", resolved.clone());

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(15),
        Duration::from_secs(30),
        None,
        Duration::from_secs(2),
    );
    host_cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(login_env.clone()),
    ));
    let host = HeadlessHost::start(host_cfg).expect("start L6 host");
    audit.attach(host.process_registry());
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };

    let _listed = host
        .harness_adapter()
        .list_external_sessions(spec.clone(), None)
        .await
        .expect("real codex thread/list");
    let opened = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            root_session_id: Some("l6-root-sess".to_owned()),
            ..spec
        })
        .await
        .expect("real codex thread/start");
    let native_id = opened.native_session_id.clone().expect("native thread id");
    assert!(native_id.starts_with(CODEX_NATIVE_SESSION_PREFIX));
    opened
        .handle
        .shutdown()
        .await
        .expect("shutdown session handle");

    // 真实 codex-cli 对未落盘空线程会在进程退出后注销内存态；
    // 因此在同一活跃连接内验证 34 字段 CodexThread 元数据解码（includeTurns: false）及即时 thread/delete 清理。
    let mut proc_spec = ManagedProcessSpec::new(&resolved.program);
    proc_spec.args.clone_from(&resolved.args);
    proc_spec.cwd = Some(ws.clone());
    proc_spec.base_env = login_env.as_env_map().clone();
    proc_spec.env_overrides.clone_from(&resolved.env_overrides);
    proc_spec.inherit_parent_env = false;
    let mut direct_cfg = CodexAppServerLaunchConfig::new(proc_spec);
    direct_cfg.request_timeout = Duration::from_secs(15);

    let (conn, _notif_rx) =
        connect_codex_app_server(Arc::clone(host.process_registry()), direct_cfg)
            .await
            .expect("direct connect real codex app-server");
    let started = conn
        .thread_start(&ThreadStartParams {
            cwd: Some(ws.to_string_lossy().into_owned()),
            model: None,
            approval_policy: None,
            sandbox: None,
            extra: BTreeMap::new(),
        })
        .await
        .expect("direct real thread/start");
    let read_res = conn
        .thread_read(&ThreadReadParams {
            thread_id: started.thread.id.clone(),
            include_turns: Some(false),
            extra: BTreeMap::new(),
        })
        .await
        .expect("direct real thread/read(includeTurns: false)");
    assert_eq!(read_res.thread.id, started.thread.id);
    conn.thread_delete(&ThreadDeleteParams {
        thread_id: started.thread.id,
        extra: BTreeMap::new(),
    })
    .await
    .expect("direct real thread/delete");
    conn.shutdown().await.expect("shutdown direct real conn");

    host.shutdown().await;
    assert!(audit.finish(false), "ACP-107 lifecycle");
}

#[tokio::test]
#[ignore = "真实本机 codex app-server --stdio L6 已认证模型回合探针，缺认证凭据时显式 panic 阻断假阳性"]
async fn acp_038_real_codex_app_server_turn_probe() {
    let login_status = std::process::Command::new("codex")
        .args(["login", "status"])
        .output()
        .expect("L6 回合探针前提缺失：无法执行 codex login status");
    assert!(
        login_status.status.success(),
        "L6 回合探针前提缺失：codex 尚未完成有效认证登录"
    );

    let audit = harness_audit::Audit::default();
    audit.codex();
    let tmp = TempTestDir::new("codex-l6-turn");
    let _log_guard = install_test_logger(&tmp);
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let default_cfg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&default_cfg, "codex", &login_env)
        .expect("L6 回合探针前提缺失：PATH 中未发现 codex");
    let mut cfg_reg = HarnessRegistryConfig::new();
    cfg_reg.register("codex", resolved);
    let cleanup_reg = cfg_reg.clone();

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(20),
        Duration::from_secs(60),
        None,
        Duration::from_secs(3),
    );
    host_cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(login_env.clone()),
    ));
    let host = HeadlessHost::start(host_cfg).expect("start L6 turn host");
    audit.attach(host.process_registry());
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    let sentinel = "AURIGA_L6_PROMPT_SENTINEL_991";
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: format!("Reply with exactly one word: OK. Reference: {sentinel}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("submit real turn");
    let (deltas, _, reason) =
        collect_until_turn_end(&mut client, &sid, Duration::from_secs(45)).await;

    let text: String = deltas
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::AssistantMessage)
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();

    // 先停机释放持有 rollout 句柄的活跃 codex app-server 进程，
    // 再通过独立只读/清理 Adapter 验证跨进程 thread/read(includeTurns: true) 与 thread/delete 清理。
    let native_id = host
        .control_store()
        .get_session(&sid)
        .expect("load persisted session")
        .expect("session exists")
        .native_session_id
        .expect("real turn must persist native_session_id");
    assert!(native_id.starts_with(CODEX_NATIVE_SESSION_PREFIX));
    drop(client);
    host.shutdown().await;

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        audit.registry(),
        cleanup_reg,
        login_env,
        Duration::from_secs(15),
    )
    .expect("driver catalog");
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let preview = adapter
        .preview_external_session(spec.clone(), native_id.clone())
        .await;
    let deleted = adapter.delete_native_session(spec, native_id).await;
    adapter.shutdown().await;

    assert!(deleted.expect("real codex thread/delete"));
    let category = real_turn_error_category(reason.delta.text_delta.as_deref());
    assert!(
        reason.delta.item_key.ends_with(":turn_end"),
        "real turn failed: {category}"
    );
    assert!(!text.trim().is_empty());
    let preview = preview.expect("real codex persisted thread/read(includeTurns: true)");
    assert!(
        preview
            .items
            .iter()
            .any(|e| e.kind == TimelineItemKind::UserPrompt)
            && preview
                .items
                .iter()
                .any(|e| e.kind == TimelineItemKind::AssistantMessage),
        "同步预览应包含用户与助手回合消息"
    );
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[sentinel]);
    assert!(audit.finish(true));
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_040_codex_superset_capabilities_effort_steer_review_diff_and_usage() {
    let tmp = TempTestDir::new("codex-acp-040");
    let log_file = tmp.sub("mock-codex.log");
    let mut env = BTreeMap::new();
    env.insert(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "superset_e2e".to_owned(),
    );
    env.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        log_file.to_string_lossy().into_owned(),
    );
    let pi_counters = tmp.sub("pi-acp.counters");
    let mut cfg_reg = mock_codex_registry(env);
    cfg_reg.register(
        "pi",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
                    pi_counters.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let (host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );
    let host = HeadlessHost::start(host_cfg).expect("start host");

    // 1. 零子进程能力声明校验（HostDoctor 零子进程检查 + LocalAdminCli 查询 harness_config_list）。
    let raw_uid = current_os_user_id().expect("os user id");
    let admin_uid = OsUserId::new(raw_uid).expect("valid os user id");
    let admin_grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(admin_uid),
        )
        .expect("admit local admin");
    let mut admin = InProcessProtocolClient::connect_pre_authorized(
        &host,
        admin_grant,
        ClientKind::LocalAdminCli,
        auriga_protocol::AccessScope::LocalAdmin,
    )
    .await;
    let CommandResponse::HostDoctor(doctor_res) = admin
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor")
    else {
        panic!("expected HostDoctor");
    };
    let doc_codex = doctor_res
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("doctor codex entry");
    assert!(doc_codex.binary_found);
    assert!(doc_codex.binary_path.is_some());
    assert_eq!(doc_codex.capabilities.driver_track, DriverTrackWire::Native);
    assert!(!doc_codex.capabilities.supports_effort);
    assert!(doc_codex.capabilities.supported_efforts.is_empty());
    assert!(
        !log_file.exists(),
        "不开启探针的 HostDoctor 绝不能拉起子进程"
    );
    assert!(
        !pi_counters.exists(),
        "不开启探针的 HostDoctor 绝不能拉起标准 ACP 子进程"
    );

    let CommandResponse::HarnessConfigList(cfg_list) = admin
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("harness_config_list")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_cfg = cfg_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex entry present");
    assert!(
        codex_cfg.detected_program.is_some(),
        "纯 register_native 下 detected_program 必须探测命中"
    );
    assert_eq!(codex_cfg.capabilities.driver_track, DriverTrackWire::Native);
    assert!(codex_cfg.capabilities.supports_effort);
    assert_eq!(
        codex_cfg.capabilities.supported_efforts,
        vec!["low", "medium", "high"]
    );
    assert!(codex_cfg.capabilities.supports_steer);
    assert!(codex_cfg.capabilities.supports_fork);
    assert!(codex_cfg.capabilities.supports_revert);
    assert!(codex_cfg.capabilities.supports_review);
    assert!(codex_cfg.capabilities.supports_structured_diff);
    assert!(codex_cfg.capabilities.supports_usage_telemetry);
    let pi_cfg = cfg_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "pi")
        .expect("pi entry present");
    assert_eq!(
        pi_cfg.capabilities.driver_track,
        DriverTrackWire::StandardAcp
    );
    // ACP-040：完整核验标准 ACP（pi）全部 7 项超集能力标志均为 false 且 supported_efforts 为空。
    assert!(!pi_cfg.capabilities.supports_effort);
    assert!(pi_cfg.capabilities.supported_efforts.is_empty());
    assert!(!pi_cfg.capabilities.supports_steer);
    assert!(!pi_cfg.capabilities.supports_fork);
    assert!(!pi_cfg.capabilities.supports_revert);
    assert!(!pi_cfg.capabilities.supports_review);
    assert!(!pi_cfg.capabilities.supports_structured_diff);
    assert!(!pi_cfg.capabilities.supports_usage_telemetry);
    assert_eq!(
        support::read_mock_counters(&pi_counters),
        vec!["initialize".to_owned()],
        "HarnessConfigList 对标准 ACP 仅允许按需单飞前置 initialize 探测（严禁调用 session/new 或 session/prompt）"
    );

    let mut doctor_probe_reg = HarnessRegistryConfig::new();
    doctor_probe_reg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([(
                "AURIGA_HOST_TEST_MOCK_CODEX".to_owned(),
                "1".to_owned(),
            )]),
            ..HarnessCommandSpec::default()
        },
    );
    let probe_adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        doctor_probe_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(5),
    )
    .expect("driver catalog");
    let probe_entries = probe_adapter
        .inspect_harness_doctor_entries(true)
        .await
        .expect("inspect harnesses");
    let probed_codex = probe_entries
        .iter()
        .find(|e| e.harness_id == "codex")
        .expect("probed codex entry");
    assert!(probed_codex.binary_found);
    assert!(probed_codex.binary_path.is_some());
    assert_eq!(probed_codex.acp_probe_ok, Some(true));
    assert!(probed_codex.version_summary.is_some());
    probe_adapter.shutdown().await;

    // 2. Owner 建立 Codex 会话、携带 effort 提交 prompt，并在活跃期间并发注入 steer。
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session_create")
    else {
        panic!("expected SessionCreate");
    };
    let created = client.read_summary(&created.session_id).await;
    assert_eq!(created.capabilities, codex_cfg.capabilities);
    let sub_id = format!("{SUBSCRIPTION}-{}", created.session_id);
    assert!(
        client
            .subscribe_cursor(&sub_id, &created.session_id, None)
            .await
            .is_none()
    );

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "inspect lib".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt with effort");

    // 等待服务端 TurnDiffUpdated / PatchUpdated / TokenUsageUpdated 发出且首轮阻塞在等 steer。
    let mut saw_turn_diff = false;
    let mut saw_patch_df_blob: Option<String> = None;
    let mut saw_usage = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline && (!saw_turn_diff || saw_patch_df_blob.is_none() || !saw_usage)
    {
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Some(ServerFrame::StreamDelta { frame, .. }) = client.next_frame(rem).await
            && frame.stream_id == created.session_id
        {
            if let Some(fd) = &frame.delta.file_diff {
                if fd.item_id == "turn-diff" {
                    saw_turn_diff = true;
                } else if fd.item_id == "patch-item-1" {
                    assert_eq!(fd.files.len(), 1);
                    let f = &fd.files[0];
                    assert_eq!(f.kind, FileDiffChangeKind::Update);
                    assert_eq!(f.move_path.as_deref(), Some("src/app.rs"));
                    assert!(f.truncated);
                    assert!(f.preview.len() <= 16 * 1024);
                    let bid = f.diff_blob_id.clone().expect("df blob generated");
                    assert!(bid.starts_with("df-"));
                    saw_patch_df_blob = Some(bid);
                }
            }
            if let Some(tu) = &frame.delta.turn_usage {
                saw_usage = true;
                assert_eq!(tu.last.cache_write_input_tokens, 0);
                assert_eq!(tu.total.cache_write_input_tokens, 12);
                assert_eq!(tu.model_context_window, Some(200_000));
            }
        }
    }
    assert!(saw_turn_diff, "must receive TurnDiffUpdated");
    let df_blob_id = saw_patch_df_blob.expect("must receive oversized FileChangePatchUpdated");
    assert!(saw_usage, "must receive ThreadTokenUsageUpdated");

    // 验证 df- 只读 Blob 可从 TranscriptStore 读回完整正文，且绝不能作为 prompt 附件被引用。
    let ts = host.transcript_store().expect("transcript store mounted");
    let full_df = ts
        .read_blob_range(&df_blob_id, 0, 64 * 1024)
        .expect("read df- blob");
    assert_eq!(full_df.len(), 20_001);

    // 验证本地共享 read_blob_range_from_dir（auriga-blob:// 底层）放行 df- 并拦截 tz-。
    let df_range_outcome =
        read_blob_range_from_dir(&host.paths().blobs_dir, &df_blob_id, Some("bytes=0-127"))
            .expect("read_blob_range_from_dir df-");
    let BlobReadOutcome::Found {
        status,
        content_type,
        body,
        ..
    } = df_range_outcome
    else {
        panic!("expected Found 206 for df- blob");
    };
    assert_eq!(status, 206);
    assert_eq!(content_type, "text/plain; charset=utf-8");
    assert_eq!(body.len(), 128);
    let tz_id = "tz-0123456789abcdef0123456789abcdef";
    let tz_path = blob_file_path(&host.paths().blobs_dir, tz_id).expect("tz path");
    std::fs::create_dir_all(tz_path.parent().expect("tz parent")).expect("mkdir tz");
    std::fs::write(&tz_path, b"internal-zstd-payload").expect("write tz");
    assert_eq!(
        read_blob_range_from_dir(&host.paths().blobs_dir, tz_id, None).expect("read tz-"),
        BlobReadOutcome::NotFound
    );
    let att_guard = TranscriptAttachmentGuard::new(Arc::clone(ts));
    let verified = att_guard
        .verify_claimed_attachment(&created.session_id, &df_blob_id)
        .expect("check df- blob");
    assert!(!verified, "df- blob must never pass attachment guard");
    let forged_prompt = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "forge df blob".to_owned(),
            attachment_blob_ids: vec![df_blob_id],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await;
    assert!(matches!(
        forged_prompt,
        Err((ContractErrorCategory::InvalidRequest, _))
    ));

    // 活跃回合注入并发 turn/steer，推进完成首轮。
    let CommandResponse::SessionSteer(steer_res) = client
        .send_command(CommandPayload::SessionSteer(SessionSteerParams {
            session_id: created.session_id.clone(),
            text: "focus auth".to_owned(),
            attachment_blob_ids: Vec::new(),
        }))
        .await
        .expect("concurrent steer")
    else {
        panic!("expected SessionSteer");
    };
    assert_eq!(steer_res.turn_id, "turn-1");
    let (steer_deltas, _, _) = collect_until_turn_end(&mut client, &created.session_id, WAIT).await;
    assert!(steer_deltas.iter().any(|d| {
        d.delta.kind == TimelineItemKind::AssistantMessage
            && d.delta.text_delta.as_deref() == Some("steered-ok")
    }));

    // 提交 review/start 内联审查回合。
    client
        .send_command(CommandPayload::SessionReview(SessionReviewParams {
            session_id: created.session_id.clone(),
            target: ReviewTargetWire::UncommittedChanges,
        }))
        .await
        .expect("session_review");
    let (rev_deltas, _, _) = collect_until_turn_end(&mut client, &created.session_id, WAIT).await;
    assert!(rev_deltas.iter().any(|d| {
        d.delta.kind == TimelineItemKind::AssistantMessage
            && d.delta.text_delta.as_deref() == Some("inline-review-ok")
    }));

    let wire_log = std::fs::read_to_string(&log_file).expect("read mock log");
    assert!(
        wire_log.contains("OBSERVED_EFFORT=high"),
        "wire log must observe effort=high: {wire_log}"
    );
    assert!(wire_log.contains("\"method\":\"turn/steer\""));
    assert!(wire_log.contains("\"method\":\"review/start\""));

    // 4. 标准 ACP 轨（pi）对非空 effort 与超集操作返回 CapabilityUnsupported 且零下行请求，并直接实测 AcpBackend 句柄。
    let CommandResponse::SessionCreate(pi_created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "pi".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create pi session")
    else {
        panic!("expected pi SessionCreate");
    };
    let pi_counters_before = support::read_mock_counters(&pi_counters);
    let pi_err_effort = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: pi_created.session_id.clone(),
            text: "should reject effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("pi effort prompt must reject");
    assert_eq!(
        pi_err_effort.0,
        ContractErrorCategory::CapabilityUnsupported
    );

    let pi_err_ext = client
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "pi".to_owned(),
                native_session_id: "acp:pi-ext-1".to_owned(),
                title: None,
                text: Some("ext effort".to_owned()),
                attachment_blob_ids: Vec::new(),
                effort: Some("medium".to_owned()),
                turn_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect_err("pi external prompt effort must reject");
    assert_eq!(pi_err_ext.0, ContractErrorCategory::CapabilityUnsupported);

    for denied_cmd in [
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: pi_created.session_id.clone(),
            text: "no steer".to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
        CommandPayload::SessionFork(SessionForkParams {
            session_id: pi_created.session_id.clone(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }),
        CommandPayload::SessionRevert(SessionRevertParams {
            session_id: pi_created.session_id.clone(),
            before_turn_index: 0,
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: pi_created.session_id.clone(),
            target: ReviewTargetWire::UncommittedChanges,
        }),
    ] {
        let err = client
            .send_command(denied_cmd)
            .await
            .expect_err("pi superset command must fail");
        assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
    }
    let pi_counter_events = support::read_mock_counters(&pi_counters);
    assert!(
        !pi_counter_events.iter().any(|ev| matches!(
            ev.as_str(),
            "session_prompt"
                | "session_steer"
                | "session_fork"
                | "session_revert"
                | "session_review"
        )),
        "ACP-040 控制面拦截 pi 全部 6 项超集请求后绝不能派发任何提示或超集 RPC：{pi_counter_events:?}"
    );
    assert!(
        pi_counter_events
            .iter()
            .skip(pi_counters_before.len())
            .all(|ev| matches!(ev.as_str(), "initialize" | "session_new" | "session_resume")),
        "冷态控制面按需刷新能力时仅允许初始化/建连，不得出现其他下行请求：{pi_counter_events:?}"
    );

    // 热态复测：会话已建立后再次提交全部 5 项不支持的超集指令，下游驱动总请求计数必须严格零增量。
    let pi_hot_before = support::read_mock_counters(&pi_counters);
    for denied_hot in [
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: pi_created.session_id.clone(),
            text: "hot reject effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }),
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: pi_created.session_id.clone(),
            text: "hot no steer".to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
        CommandPayload::SessionFork(SessionForkParams {
            session_id: pi_created.session_id.clone(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }),
        CommandPayload::SessionRevert(SessionRevertParams {
            session_id: pi_created.session_id.clone(),
            before_turn_index: 0,
        }),
        CommandPayload::SessionReview(SessionReviewParams {
            session_id: pi_created.session_id.clone(),
            target: ReviewTargetWire::UncommittedChanges,
        }),
    ] {
        let err = client
            .send_command(denied_hot)
            .await
            .expect_err("hot pi superset command must fail");
        assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
    }
    let pi_hot_after = support::read_mock_counters(&pi_counters);
    assert_eq!(
        pi_hot_after, pi_hot_before,
        "ACP-040 热态拦截 pi 超集请求后对下游驱动的总请求数必须严格零增量"
    );

    // 直接实测已启动的 AcpBackend 句柄调用 prompt_with_effort(..., Some("high")) 返回 CapabilityUnsupported 且不发 session/prompt。
    let direct_pi_counters = tmp.sub("pi-direct-handle.counters");
    let mut pi_reg = HarnessRegistryConfig::new();
    pi_reg.register(
        "pi",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
                    direct_pi_counters.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let direct_pi_adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        pi_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(5),
    )
    .expect("driver catalog");
    let opened_pi = direct_pi_adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "pi".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start mock acp session");
    let direct_counters_before = support::read_mock_counters(&direct_pi_counters);
    let handle_effort_err = opened_pi
        .handle
        .prompt_with_effort("direct effort", &[], Some("high"))
        .await
        .expect_err("AcpBackend handle must reject Some(effort)");
    assert_eq!(
        handle_effort_err,
        ContractErrorCategory::CapabilityUnsupported
    );
    let direct_counters_after = support::read_mock_counters(&direct_pi_counters);
    assert_eq!(
        direct_counters_after, direct_counters_before,
        "AcpBackend 拒绝非空 effort 时不得向对端发送任何额外请求"
    );
    let _ = opened_pi.handle.shutdown().await;
    direct_pi_adapter.shutdown().await;
    let direct_counters = std::fs::read_to_string(&direct_pi_counters).unwrap_or_default();
    assert!(
        !direct_counters.contains("session_prompt"),
        "AcpBackend 拒绝非空 effort 时绝不能向对端发送 session/prompt: {direct_counters}"
    );

    drop(admin);
    drop(client);
    host.shutdown().await;

    verify_steer_not_steerable_preserves_active_stream().await;
}

async fn verify_steer_not_steerable_preserves_active_stream() {
    let tmp = TempTestDir::new("codex-steer-not-steerable");
    let log_file = tmp.sub("mock-steer.log");
    let mut env = BTreeMap::new();
    env.insert(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "steer_not_steerable".to_owned(),
    );
    env.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        log_file.to_string_lossy().into_owned(),
    );
    let (host_cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(env),
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );
    let host = HeadlessHost::start(host_cfg).expect("start steer_not_steerable host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "long steer test".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");

    // 等候首条增量确认回合活跃。
    let mut saw_pre = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        if let Some(ServerFrame::StreamDelta { frame, .. }) = client.next_frame(rem).await
            && frame.stream_id == sid
            && frame.delta.text_delta.as_deref() == Some("before-bad-steer")
        {
            saw_pre = true;
            break;
        }
    }
    assert!(saw_pre, "must observe before-bad-steer while turn active");

    let steer_err = client
        .send_command(CommandPayload::SessionSteer(SessionSteerParams {
            session_id: sid.clone(),
            text: "rejected steer".to_owned(),
            attachment_blob_ids: Vec::new(),
        }))
        .await
        .expect_err("activeTurnNotSteerable must return InvalidRequest");
    assert_eq!(steer_err.0, ContractErrorCategory::InvalidRequest);

    // 确认不断流且原活跃回合继续吐出后续增量并完结。
    let (tail_deltas, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(tail_deltas.iter().any(|d| {
        d.delta.kind == TimelineItemKind::AssistantMessage
            && d.delta.text_delta.as_deref() == Some("continued-after-rejected-steer")
    }));

    drop(client);
    host.shutdown().await;
}

fn extract_mock_pid(deltas: &[Delta]) -> Option<u32> {
    deltas.iter().find_map(|d| {
        let txt = d.delta.text_delta.as_deref()?;
        let rest = txt.split("ok-pid=").nth(1)?;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    })
}

fn extract_first_df_blob_id(deltas: &[Delta]) -> Option<String> {
    deltas.iter().find_map(|d| {
        let fd = d.delta.file_diff.as_ref()?;
        fd.files.iter().find_map(|f| f.diff_blob_id.clone())
    })
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn sess_020_021_022_fork_revert_filesystem_unchanged_and_no_rollback_fallback() {
    let tmp = TempTestDir::new("codex-sess-020");
    let log_file = tmp.sub("mock-codex.log");
    let mut env = BTreeMap::new();
    env.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        log_file.to_string_lossy().into_owned(),
    );
    env.insert(
        "AURIGA_MOCK_EMIT_BIG_DIFF_ON_TURN".to_owned(),
        "2,3".to_owned(),
    );
    let cfg_reg = mock_codex_registry(env.clone());
    let (host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );

    let sentinel_file = ws.join("keep_me.rs");
    let sentinel_bytes = b"pub fn untouched() -> u32 { 42 }\n";
    std::fs::write(&sentinel_file, sentinel_bytes).expect("write workspace sentinel file");

    let host = HeadlessHost::start(host_cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;

    // 跑 2 轮对话（turn 0, turn 1），记录热进程 PID 与第 2 轮外置生成的独占 df- Blob。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn zero".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 0");
    let (deltas_0, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    let hot_pid_0 = extract_mock_pid(&deltas_0).expect("extract mock pid turn 0");

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn one".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 1");
    let (deltas_1, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    let hot_df_1 = extract_first_df_blob_id(&deltas_1).expect("turn 1 must emit df- blob");
    let hot_df_1_path = blob_file_path(&host.paths().blobs_dir, &hot_df_1).expect("hot_df_1 path");
    assert!(hot_df_1_path.exists(), "hot_df_1 must exist on disk");

    // SESS-020: session_fork 派生独立分支。
    let CommandResponse::SessionFork(fork_res) = client
        .send_command(CommandPayload::SessionFork(SessionForkParams {
            session_id: sid.clone(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("session_fork")
    else {
        panic!("expected SessionFork");
    };
    assert_eq!(fork_res.source_session_id, sid);
    assert_ne!(fork_res.forked_session_id, sid);

    // SESS-021(热会话): session_revert(beforeTurnIndex: 1) 热回退，校验工作区未改与独占 df- 被删除。
    let CommandResponse::SessionRevert(rev_res) = client
        .send_command(CommandPayload::SessionRevert(SessionRevertParams {
            session_id: sid.clone(),
            before_turn_index: 1,
        }))
        .await
        .expect("session_revert hot")
    else {
        panic!("expected SessionRevert");
    };
    assert!(rev_res.filesystem_unchanged);
    assert_eq!(rev_res.reverted_to_turn_index, 1);
    assert_eq!(
        std::fs::read(&sentinel_file).expect("read sentinel after hot revert"),
        sentinel_bytes,
        "session_revert 绝对不能改动本地工作区磁盘文件"
    );
    assert!(
        !hot_df_1_path.exists(),
        "热回退裁剪后被裁回合独占 df- Blob 物理文件必须删除"
    );

    // 热会话续聊下一轮（新 turnIndex = 1，turn_seq = 3），校验仍在同一热进程 PID 执行并产生新独占 df- Blob。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn one regenerated".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt regenerated turn 1");
    let (deltas_regen, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    let hot_pid_after = extract_mock_pid(&deltas_regen).expect("extract mock pid after hot revert");
    assert_eq!(
        hot_pid_after, hot_pid_0,
        "热会话回退与续聊必须沿用同一常驻下游 PID"
    );
    let cold_df_1 =
        extract_first_df_blob_id(&deltas_regen).expect("regen turn 1 must emit df- blob");
    let cold_df_1_path =
        blob_file_path(&host.paths().blobs_dir, &cold_df_1).expect("cold_df_1 path");
    assert!(
        cold_df_1_path.exists(),
        "cold_df_1 must exist before cold revert"
    );

    drop(client);
    host.shutdown().await;

    // SESS-021(冷会话): 重启全新 HeadlessHost 后未拉起热句柄（self.harness == None），直接执行冷 session_revert。
    let (cold_revert_cfg, _) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(env.clone()),
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );
    let cold_host = HeadlessHost::start(cold_revert_cfg).expect("restart host for cold revert");
    let mut cold_client = InProcessProtocolClient::connect_local_owner(&cold_host).await;
    let CommandResponse::SessionRevert(cold_rev_res) = cold_client
        .send_command(CommandPayload::SessionRevert(SessionRevertParams {
            session_id: sid.clone(),
            before_turn_index: 1,
        }))
        .await
        .expect("session_revert cold")
    else {
        panic!("expected cold SessionRevert");
    };
    assert!(cold_rev_res.filesystem_unchanged);
    assert_eq!(cold_rev_res.reverted_to_turn_index, 1);
    assert!(
        !cold_df_1_path.exists(),
        "冷回退后独占 df- Blob 物理文件必须删除"
    );
    assert_eq!(
        std::fs::read(&sentinel_file).expect("read sentinel after cold revert"),
        sentinel_bytes
    );
    drop(cold_client);
    cold_host.shutdown().await;

    // 冷恢复查 SessionHistoryPage 并从 turnIndex=1 续聊下一轮，确认无锚点主键冲突。
    let (recovered_cfg, _) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(env),
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );
    let recovered_host = HeadlessHost::start(recovered_cfg).expect("restart host for recovery");
    let mut recovered_client = InProcessProtocolClient::connect_local_owner(&recovered_host).await;
    assert!(
        recovered_client
            .subscribe_cursor(SUBSCRIPTION, &sid, None)
            .await
            .is_none()
    );
    let CommandResponse::SessionHistoryPage(history_page) = recovered_client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: sid.clone(),
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .expect("history after cold restart")
    else {
        panic!("expected SessionHistoryPage");
    };
    assert!(
        history_page.items.iter().all(|item| item.turn_index < 1),
        "history must preserve only turns < 1: {:?}",
        history_page
            .items
            .iter()
            .map(|i| i.turn_index)
            .collect::<Vec<_>>()
    );

    recovered_client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "post-revert resumed turn".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt after cold revert");
    let (resumed_deltas, _, _) = collect_until_turn_end(&mut recovered_client, &sid, WAIT).await;
    assert!(
        resumed_deltas.iter().any(|d| d.delta.turn_index == 1),
        "冷恢复后新回合必须准确落于 turnIndex = 1"
    );
    assert_eq!(
        std::fs::read(&sentinel_file).expect("read sentinel after resume"),
        sentinel_bytes
    );

    drop(recovered_client);
    recovered_host.shutdown().await;

    // SESS-022: 当对端对 thread/revert 返回 -32601 时，必须严格返回 CapabilityUnsupported 且绝不降级 thread/rollback。
    let tmp_bad = TempTestDir::new("codex-sess-022");
    let log_bad = tmp_bad.sub("mock-codex-bad.log");
    let mut env_bad = BTreeMap::new();
    env_bad.insert("AURIGA_MOCK_REVERT_UNSUPPORTED".to_owned(), "1".to_owned());
    env_bad.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        log_bad.to_string_lossy().into_owned(),
    );
    let (host_bad_cfg, ws_bad) = build_isolated_host_config(
        &tmp_bad,
        mock_codex_registry(env_bad),
        Duration::from_secs(5),
        Duration::from_secs(10),
        None,
        Duration::from_secs(2),
    );
    let host_bad = HeadlessHost::start(host_bad_cfg).expect("start bad host");
    let mut client_bad = InProcessProtocolClient::connect_local_owner(&host_bad).await;
    let sid_bad = create_codex_session(&mut client_bad, &ws_bad).await;
    client_bad
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_bad.clone(),
            text: "turn zero".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt");
    let _ = collect_until_turn_end(&mut client_bad, &sid_bad, WAIT).await;
    let rev_err = client_bad
        .send_command(CommandPayload::SessionRevert(SessionRevertParams {
            session_id: sid_bad,
            before_turn_index: 0,
        }))
        .await
        .expect_err("-32601 revert must fail unsupported");
    assert_eq!(rev_err.0, ContractErrorCategory::CapabilityUnsupported);
    let bad_log = std::fs::read_to_string(&log_bad).expect("read bad log");
    assert!(
        !bad_log.contains("thread/rollback"),
        "严格禁止将 thread/revert 降级为 thread/rollback: {bad_log}"
    );
    drop(client_bad);
    host_bad.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
#[ignore = "真实本机 codex app-server --stdio 超集协议探针，仅要求 codex 可执行（若已登录则附带深测 effort/review/revert）"]
async fn acp_041_real_codex_superset_protocol_probe() {
    let tmp = TempTestDir::new("codex-acp041-proto");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create ws");
    let sentinel_file = ws.join("auriga_revert_sentinel.txt");
    let sentinel_bytes = b"MUST_NOT_BE_MODIFIED_BY_REVERT_4096\n";
    std::fs::write(&sentinel_file, sentinel_bytes).expect("write sentinel");

    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let reg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&reg, "codex", &login_env)
        .expect("ACP-041 前提缺失：未找到可执行 codex 二进制");
    let logged_in = std::process::Command::new(&resolved.program)
        .args(["login", "status"])
        .output()
        .is_ok_and(|o| o.status.success());

    let mut proc_spec = ManagedProcessSpec::new(&resolved.program);
    proc_spec.args.clone_from(&resolved.args);
    proc_spec.cwd = Some(ws.clone());
    proc_spec.base_env = login_env.as_env_map().clone();
    proc_spec.env_overrides.clone_from(&resolved.env_overrides);
    proc_spec.inherit_parent_env = false;
    let mut cfg = CodexAppServerLaunchConfig::new(proc_spec);
    cfg.request_timeout = Duration::from_secs(20);

    let proc_reg = ManagedProcessRegistry::new();
    let (conn, mut notif_rx) = connect_codex_app_server(proc_reg, cfg)
        .await
        .expect("connect real codex app-server");

    let started = conn
        .thread_start(&ThreadStartParams {
            cwd: Some(ws.to_string_lossy().into_owned()),
            model: None,
            approval_policy: Some("never".to_owned()),
            sandbox: Some("read-only".to_owned()),
            extra: BTreeMap::new(),
        })
        .await
        .expect("real thread/start");

    let mut forked_id: Option<String> = None;
    if logged_in {
        let turn_res = conn
            .turn_start(&TurnStartParams {
                thread_id: started.thread.id.clone(),
                input: vec![
                    serde_json::value::RawValue::from_string(
                        r#"{"type":"text","text":"Reply with exactly one word: OK."}"#.to_owned(),
                    )
                    .expect("raw input"),
                ],
                cwd: None,
                effort: Some("low".to_owned()),
                model: None,
                approval_policy: None,
                sandbox_policy: None,
                extra: BTreeMap::new(),
            })
            .await
            .expect("real turn/start with effort=low");

        let mut turn_done = false;
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(Instant::now());
            if let Ok(Some(notif)) = tokio::time::timeout(rem, notif_rx.recv()).await
                && let CodexServerNotification::TurnCompleted { thread_id, .. } = notif
                && thread_id == started.thread.id
            {
                turn_done = true;
                break;
            }
        }
        assert!(turn_done, "real turn/start(effort=low) must complete");

        let forked = conn
            .thread_fork(&ThreadForkParams {
                thread_id: started.thread.id.clone(),
                cwd: Some(ws.to_string_lossy().into_owned()),
                extra: BTreeMap::new(),
            })
            .await
            .expect("real thread/fork");
        assert_ne!(forked.thread.id, started.thread.id);
        forked_id = Some(forked.thread.id);

        match conn
            .thread_revert(&ThreadRevertParams {
                thread_id: started.thread.id.clone(),
                before_turn_id: turn_res.turn.id,
                extra: BTreeMap::new(),
            })
            .await
        {
            Ok(_) | Err(DriverError::CapabilityUnsupported { .. }) => {}
            Err(other) => panic!("unexpected real thread/revert error: {other}"),
        }
        assert_eq!(
            std::fs::read(&sentinel_file).expect("read sentinel"),
            sentinel_bytes,
            "real codex thread/revert must leave workspace untouched"
        );
    } else {
        // 未登录状态下探测 thread/fork 与 thread/revert 能力位（空线程无 rollout 允许返回 RPC 拒绝/Unsupported）。
        if let Ok(forked) = conn
            .thread_fork(&ThreadForkParams {
                thread_id: started.thread.id.clone(),
                cwd: Some(ws.to_string_lossy().into_owned()),
                extra: BTreeMap::new(),
            })
            .await
        {
            assert_ne!(forked.thread.id, started.thread.id);
            forked_id = Some(forked.thread.id);
        }
        match conn
            .thread_revert(&ThreadRevertParams {
                thread_id: started.thread.id.clone(),
                before_turn_id: "turn-nonexistent-probe".to_owned(),
                extra: BTreeMap::new(),
            })
            .await
        {
            Ok(_)
            | Err(DriverError::CapabilityUnsupported { .. } | DriverError::JsonRpcError { .. }) => {
            }
            Err(other) => panic!("unexpected real thread/revert probe error: {other}"),
        }
        assert_eq!(
            std::fs::read(&sentinel_file).expect("read sentinel"),
            sentinel_bytes
        );
    }

    if let Some(fid) = forked_id {
        let _ = conn
            .thread_delete(&ThreadDeleteParams {
                thread_id: fid,
                extra: BTreeMap::new(),
            })
            .await;
    }
    let _ = conn
        .thread_delete(&ThreadDeleteParams {
            thread_id: started.thread.id,
            extra: BTreeMap::new(),
        })
        .await;
    conn.shutdown().await.expect("shutdown real conn");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
#[ignore = "真实本机 codex app-server --stdio 经 HeadlessHost 全链路超集端到端探针"]
async fn acp_041_real_codex_superset_host_e2e_probe() {
    let login_status = std::process::Command::new("codex")
        .args(["login", "status"])
        .output()
        .expect("ACP-041 host 前提缺失：无法执行 codex login status");
    assert!(login_status.status.success());

    let tmp = TempTestDir::new("codex-acp041-host");
    let _log_guard = install_test_logger(&tmp);
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let default_cfg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&default_cfg, "codex", &login_env)
        .expect("未在 PATH 中发现 codex");
    let mut cfg_reg = HarnessRegistryConfig::new();
    cfg_reg.register("codex", resolved);
    let cleanup_reg = cfg_reg.clone();

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(20),
        Duration::from_secs(60),
        None,
        Duration::from_secs(3),
    );
    host_cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(login_env.clone()),
    ));
    let sentinel_file = ws.join("host_keep.txt");
    let sentinel_bytes = b"HOST_REVERT_UNCHANGED_9001\n";
    std::fs::write(&sentinel_file, sentinel_bytes).expect("write host sentinel");

    let host = HeadlessHost::start(host_cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create real codex session")
    else {
        panic!("expected SessionCreate");
    };
    let created = client.read_summary(&created.session_id).await;
    assert!(created.capabilities.supports_fork);
    assert!(created.capabilities.supports_revert);
    let sub_id = format!("{SUBSCRIPTION}-{}", created.session_id);
    assert!(
        client
            .subscribe_cursor(&sub_id, &created.session_id, None)
            .await
            .is_none()
    );

    let secret_sentinel = "AURIGA_ACP041_SECRET_SENTINEL_777";
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("Reply with exactly one word: OK. Ref: {secret_sentinel}"),
            attachment_blob_ids: Vec::new(),
            effort: Some("low".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("real host prompt effort=low");

    // 尝试活跃期间运行期 steer（成功或模型已瞬间完成返回 InvalidRequest 均合规，绝不破流）。
    match client
        .send_command(CommandPayload::SessionSteer(SessionSteerParams {
            session_id: created.session_id.clone(),
            text: "Keep reply brief.".to_owned(),
            attachment_blob_ids: Vec::new(),
        }))
        .await
    {
        Ok(CommandResponse::SessionSteer(_)) | Err((ContractErrorCategory::InvalidRequest, _)) => {}
        other => panic!("unexpected real host session_steer outcome: {other:?}"),
    }
    let (turn_deltas, _, _) =
        collect_until_turn_end(&mut client, &created.session_id, Duration::from_secs(45)).await;
    assert!(
        turn_deltas.iter().any(|d| d.delta.turn_usage.is_some()),
        "real codex turn must emit TurnUsage telemetry"
    );

    client
        .send_command(CommandPayload::SessionReview(SessionReviewParams {
            session_id: created.session_id.clone(),
            target: ReviewTargetWire::Custom {
                instructions: "Reply OK only without modifying any files.".to_owned(),
            },
        }))
        .await
        .expect("real host session_review");
    let _ = collect_until_turn_end(&mut client, &created.session_id, Duration::from_secs(45)).await;

    let CommandResponse::SessionFork(forked) = client
        .send_command(CommandPayload::SessionFork(SessionForkParams {
            session_id: created.session_id.clone(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("real host session_fork")
    else {
        panic!("expected SessionFork");
    };

    match client
        .send_command(CommandPayload::SessionRevert(SessionRevertParams {
            session_id: created.session_id.clone(),
            before_turn_index: 0,
        }))
        .await
    {
        Ok(CommandResponse::SessionRevert(reverted)) => {
            assert!(reverted.filesystem_unchanged);
        }
        Err((ContractErrorCategory::CapabilityUnsupported, _)) => {}
        other => panic!("unexpected real host session_revert outcome: {other:?}"),
    }
    assert_eq!(
        std::fs::read(&sentinel_file).expect("read host sentinel"),
        sentinel_bytes
    );

    let orig_native = host
        .control_store()
        .get_session(&created.session_id)
        .expect("get orig session")
        .and_then(|s| s.native_session_id);
    let fork_native = host
        .control_store()
        .get_session(&forked.forked_session_id)
        .expect("get forked session")
        .and_then(|s| s.native_session_id);

    drop(client);
    host.shutdown().await;

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        cleanup_reg,
        login_env,
        Duration::from_secs(15),
    )
    .expect("driver catalog");
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    for nid in [orig_native, fork_native].into_iter().flatten() {
        let _ = adapter.delete_native_session(spec.clone(), nid).await;
    }
    adapter.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[secret_sentinel]);
}

fn managed_pids_in(reg: &ManagedProcessRegistry) -> Vec<u32> {
    live_os_process_ids()
        .expect("live_os_process_ids")
        .into_iter()
        .filter(|&pid| reg.is_pid_managed(pid))
        .collect()
}

fn process_command_line(pid: u32) -> Result<String, String> {
    #[cfg(windows)]
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "(Get-CimInstance Win32_Process -Filter \"ProcessId = {pid}\" -ErrorAction Stop).CommandLine"
            ),
        ])
        .output();
    #[cfg(unix)]
    let out = std::process::Command::new("ps")
        .args(["-o", "args=", "-p", &pid.to_string()])
        .output();

    let out = out.map_err(|e| format!("查询进程命令行失败：{e}"))?;
    if !out.status.success() {
        return Err(format!("查询进程命令行返回非零状态：{}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn run_git_cmd_checked(cwd: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?} failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn init_temp_git_repo(repo_dir: &Path) {
    std::fs::create_dir_all(repo_dir).expect("mkdir repo");
    run_git_cmd_checked(repo_dir, &["init", "-b", "main"]);
    run_git_cmd_checked(repo_dir, &["config", "user.name", "Auriga Test"]);
    run_git_cmd_checked(repo_dir, &["config", "user.email", "test@auriga.local"]);
    std::fs::write(repo_dir.join("README.md"), "# Codex Shared Daemon Test\n")
        .expect("write readme");
    run_git_cmd_checked(repo_dir, &["add", "."]);
    run_git_cmd_checked(repo_dir, &["commit", "-m", "chore: init"]);
}

fn resolve_session_ws(host: &HeadlessHost, session_id: &str) -> PathBuf {
    let rec = host
        .control_store()
        .get_session(session_id)
        .expect("get session")
        .expect("session exists");
    let ws = host
        .control_store()
        .get_workspace(&rec.workspace_id)
        .expect("get workspace")
        .expect("workspace exists");
    PathBuf::from(ws.canonical_path)
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_050_shared_daemon_multi_workspace_single_pid_singleflight_and_zero_crosstalk() {
    // 1) 并发首次懒启动 Singleflight + 中立空目录 + 零私加默认参数 + 显式参数原样透传。
    let tmp = TempTestDir::new("codex-050-multi");
    let wire_log = tmp.sub("multi-wire.jsonl");
    let meta_log = tmp.sub("multi-meta.log");
    let ws_a = tmp.sub("ws-a");
    let ws_b = tmp.sub("ws-b");
    let ws_c = tmp.sub("ws-c");
    for d in [&ws_a, &ws_b, &ws_c] {
        std::fs::create_dir_all(d).expect("mkdir ws");
    }

    let (cfg, _) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_multi_tenant".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_META_LOG".to_owned(),
                meta_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(5),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let expected_empty_cwd_path = tmp.sub("data").join("runtime").join("codex-empty-cwd");

    let host = HeadlessHost::start(cfg).expect("start multi host");
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 同时向 3 个不同工作区并发建连 + 只读列表，验证 Singleflight 合并为唯一 1 次 initialize 与唯一 OS PID。
    let adapter = host.harness_adapter();
    let (r1, r2, r3, l1) = tokio::join!(
        adapter.start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_a.to_string_lossy().into_owned(),
            root_session_id: Some("root-sf-a".to_owned()),
        }),
        adapter.start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_b.to_string_lossy().into_owned(),
            root_session_id: Some("root-sf-b".to_owned()),
        }),
        adapter.start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_c.to_string_lossy().into_owned(),
            root_session_id: Some("root-sf-c".to_owned()),
        }),
        adapter.list_external_sessions(
            HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ws_a.to_string_lossy().into_owned(),
                root_session_id: None,
            },
            None
        )
    );
    let o1 = r1.expect("sf start a");
    let o2 = r2.expect("sf start b");
    let o3 = r3.expect("sf start c");
    let _ = l1.expect("sf list");
    assert_eq!(managed_pids_in(host.process_registry()).len(), 1);
    let _ = o1.handle.shutdown().await;
    let _ = o2.handle.shutdown().await;
    let _ = o3.handle.shutdown().await;

    let meta_text = std::fs::read_to_string(&meta_log).expect("read meta log");
    let pid_lines: Vec<&str> = meta_text
        .lines()
        .filter(|l| l.starts_with("PID="))
        .collect();
    assert_eq!(
        pid_lines.len(),
        1,
        "并发建连必须仅启动 1 个守护进程：{meta_text}"
    );
    let observed_cwd = meta_text
        .lines()
        .find_map(|l| l.strip_prefix("CWD="))
        .expect("CWD line");
    let observed_cwd_canon =
        auriga_platform::paths::canonicalize_workspace_path(Path::new(observed_cwd))
            .unwrap_or_else(|_| PathBuf::from(observed_cwd));
    // 守护进程懒启动后才会创建 codex-empty-cwd；必须在目录落地后再规范化，避免 macOS /var->/private/var 或 Windows 8.3 短名失配。
    let expected_empty_cwd =
        auriga_platform::paths::canonicalize_workspace_path(&expected_empty_cwd_path)
            .unwrap_or(expected_empty_cwd_path);
    let canon_or_self = |p: &Path| {
        auriga_platform::paths::canonicalize_workspace_path(p).unwrap_or_else(|_| p.to_path_buf())
    };
    assert_eq!(observed_cwd_canon, expected_empty_cwd);
    assert_ne!(observed_cwd_canon, canon_or_self(&ws_a));
    assert_ne!(observed_cwd_canon, canon_or_self(&ws_b));
    assert_ne!(observed_cwd_canon, canon_or_self(&ws_c));

    let args_line = meta_text
        .lines()
        .find_map(|l| l.strip_prefix("ARGS="))
        .expect("ARGS line");
    let args_vec: Vec<String> = serde_json::from_str(args_line).expect("parse args json");
    assert!(
        !args_vec
            .iter()
            .any(|arg| arg.contains("thread_unload_delay_secs")),
        "默认参数绝不能私加 thread_unload_delay_secs：{args_vec:?}"
    );

    // 2) 在真实 HeadlessHost 上对 3 个独立工作区并发跑 multi_concurrent（子智能体 + 四态审批 + 多题提问），校验零串台与单 PID。
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid_a = create_codex_session(&mut client, &ws_a).await;
    let sid_b = create_codex_session(&mut client, &ws_b).await;
    let sid_c = create_codex_session(&mut client, &ws_c).await;

    for sid in [&sid_a, &sid_b, &sid_c] {
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: "multi_concurrent".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("prompt multi_concurrent");
    }

    let mut done_set = std::collections::HashSet::new();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut sub_texts: BTreeMap<String, String> = BTreeMap::new();
    let mut decided_appr = std::collections::HashSet::new();
    let mut decided_ui = std::collections::HashSet::new();
    let deadline = Instant::now() + WAIT;

    while Instant::now() < deadline && done_set.len() < 3 {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        let ServerFrame::StreamDelta { frame: d, .. } = frame else {
            continue;
        };
        let sid = d.stream_id.clone();
        if let Some(sub_id) = d.delta.subagent_session_id.as_deref()
            && let Some(t) = d.delta.text_delta.as_deref()
        {
            sub_texts.entry(sid.clone()).or_default().push_str(t);
            let _ = sub_id;
        } else if let Some(t) = d.delta.text_delta.as_deref() {
            texts.entry(sid.clone()).or_default().push_str(t);
        }

        if let Some(card) = &d.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
            && decided_appr.insert(card.approval_id.clone())
        {
            let opt = if sid == sid_a {
                "accept"
            } else if sid == sid_b {
                "acceptForSession"
            } else {
                "decline"
            };
            client
                .approval_decide(
                    &sid,
                    &card.approval_id,
                    PermissionDecisionInput::Selected {
                        option_id: opt.to_owned(),
                    },
                )
                .await
                .expect("decide multi appr");
        }
        if let Some(elicit) = &d.delta.elicitation_card
            && elicit.status == auriga_protocol::ElicitationCardStatus::Pending
            && decided_ui.insert(elicit.elicitation_id.clone())
        {
            let ans = if sid == sid_a {
                "ans-A"
            } else if sid == sid_b {
                "ans-B"
            } else {
                "ans-C"
            };
            client
                .send_command(CommandPayload::ElicitationRespond(
                    ElicitationRespondParams {
                        session_id: sid.clone(),
                        elicitation_id: elicit.elicitation_id.clone(),
                        decision: ElicitationDecisionInput::Submit {
                            answers: vec![ElicitationQuestionAnswerWire {
                                question_id: "ws_choice".to_owned(),
                                selected_option_ids: vec![ans.to_owned()],
                            }],
                            custom_note: None,
                        },
                    },
                ))
                .await
                .expect("decide multi ui");
        }
        if is_turn_terminal(&d.delta) {
            assert!(d.delta.item_key.ends_with(":turn_end"));
            done_set.insert(sid);
        }
    }

    assert_eq!(done_set.len(), 3, "3 个并发工作区会话均应正常完成");
    let pids_during = managed_pids_in(host.process_registry());
    assert_eq!(pids_during.len(), 1, "全程必须保持唯一 1 个 OS PID");
    let expected_pid_marker = format!("pid={};", pids_during[0]);

    for (sid, ws, exp_appr, exp_ui) in [
        (&sid_a, &ws_a, "appr=accept;", "ui=ans-A;"),
        (&sid_b, &ws_b, "appr=acceptForSession;", "ui=ans-B;"),
        (&sid_c, &ws_c, "appr=decline;", "ui=ans-C;"),
    ] {
        let body = texts.get(sid).expect("session text");
        assert!(body.contains(&expected_pid_marker));
        let observed_ws_cwd = body
            .split("cwd=")
            .nth(1)
            .and_then(|s| s.split(';').next())
            .unwrap_or_else(|| panic!("missing cwd segment in {body}"));
        assert_eq!(
            canon_or_self(Path::new(observed_ws_cwd)),
            canon_or_self(ws),
            "{body}"
        );
        assert!(body.contains(exp_appr), "{body}");
        assert!(body.contains(exp_ui), "{body}");
        let tid_part = body
            .split("tid=")
            .nth(1)
            .and_then(|s| s.split(';').next())
            .expect("tid");
        assert!(
            sub_texts
                .get(sid)
                .is_some_and(|st| st.contains(&format!("child-delta-for:{tid_part}"))),
            "子智能体事件流必须严格归属本工作区会话"
        );
    }

    // 3) 验证用户显式传入 -c 参数时原样透传且绝不私加默认值。
    let meta_override_log = tmp.sub("override-meta.log");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: vec![
                std::ffi::OsString::from("-c"),
                std::ffi::OsString::from("thread_unload_delay_secs=12"),
            ],
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_META_LOG".to_owned(),
                    meta_override_log.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let _ = adapter
        .list_external_sessions(
            HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ws_a.to_string_lossy().into_owned(),
                root_session_id: None,
            },
            None,
        )
        .await
        .expect("override list");
    let override_meta = std::fs::read_to_string(&meta_override_log).expect("override meta");
    let override_args: Vec<String> = serde_json::from_str(
        override_meta
            .lines()
            .find_map(|l| l.strip_prefix("ARGS="))
            .expect("override args"),
    )
    .expect("parse override args");
    assert!(override_args.contains(&"thread_unload_delay_secs=12".to_owned()));
    assert!(!override_args.contains(&"thread_unload_delay_secs=5".to_owned()));

    let wire_text = std::fs::read_to_string(&wire_log).expect("wire log");
    let init_cnt = wire_text
        .lines()
        .filter(|l| l.contains("\"method\":\"initialize\""))
        .count();
    assert_eq!(init_cnt, 1);

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 4) 验证 Singleflight Leader 被调用方中途取消时，Follower 绝不永久挂死且后续可立即恢复。
    let tmp_sf = TempTestDir::new("codex-050-sf-cancel");
    let reg_sf = ManagedProcessRegistry::new();
    let cfg_sf = mock_codex_registry(BTreeMap::from([(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "handshake_hang".to_owned(),
    )]));
    let adapter_sf = Arc::new(
        HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(&reg_sf),
            cfg_sf,
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(5),
        )
        .expect("driver catalog"),
    );
    let spec_sf = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: tmp_sf.path.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let a1 = Arc::clone(&adapter_sf);
    let s1 = spec_sf.clone();
    let leader_task = tokio::spawn(async move { a1.list_external_sessions(s1, None).await });
    tokio::time::sleep(Duration::from_millis(60)).await;
    let follower_task = tokio::spawn({
        let a2 = Arc::clone(&adapter_sf);
        let s2 = spec_sf.clone();
        async move { a2.list_external_sessions(s2, None).await }
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    leader_task.abort();
    let follower_res = tokio::time::timeout(Duration::from_secs(2), follower_task)
        .await
        .expect("follower must wake immediately when leader aborted")
        .expect("join follower");
    assert_eq!(
        follower_res.err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    adapter_sf.shutdown().await;
    assert!(managed_pids_in(&reg_sf).is_empty());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_051_worktree_unsubscribe_and_delete_while_shared_daemon_alive() {
    let tmp = TempTestDir::new("codex-051-wt");
    let repo_dir = tmp.sub("repo");
    init_temp_git_repo(&repo_dir);
    let wire_log = tmp.sub("wt-wire.jsonl");

    let (cfg, _) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_multi_tenant".to_owned(),
            ),
            (
                "AURIGA_MOCK_DELETE_MODE".to_owned(),
                "archive_only".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(2),
        Duration::from_secs(5),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1) 主仓库健康会话 + 两个受管 Git Worktree 会话，全部复用同一共享守护 PID。
    let healthy_sid = create_codex_session(&mut client, &repo_dir).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: healthy_sid.clone(),
            text: "healthy-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt healthy");
    let _ = collect_until_turn_end(&mut client, &healthy_sid, WAIT).await;

    let pids = managed_pids_in(host.process_registry());
    assert_eq!(pids.len(), 1);
    let daemon_pid = pids[0];

    let mut create_wt = async |branch: &str| -> (String, PathBuf) {
        let CommandResponse::SessionCreate(created) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: repo_dir.to_string_lossy().into_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: Some(true),
                base_branch: Some("main".to_owned()),
                new_branch: Some(branch.to_owned()),
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("create wt session")
        else {
            panic!("expected SessionCreate");
        };
        let dir = resolve_session_ws(&host, &created.session_id);
        assert!(
            client
                .subscribe_cursor(branch, &created.session_id, None)
                .await
                .is_none()
        );
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: created.session_id.clone(),
                text: format!("wt-turn-{branch}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("prompt wt");
        let _ = collect_until_turn_end(&mut client, &created.session_id, WAIT).await;
        (created.session_id, dir)
    };

    let (wt_arch_sid, wt_arch_dir) = create_wt("feat/ha02-arch").await;
    let (wt_hard_sid, wt_hard_dir) = create_wt("feat/ha02-hard").await;
    assert_eq!(managed_pids_in(host.process_registry()), vec![daemon_pid]);

    // 2) 归档清理与硬删除秒删核验：共享守护保持同 PID 存活，Worktree 立即彻底清除。
    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: wt_arch_sid,
            archived: true,
            cleanup_worktree: true,
        }))
        .await
        .expect("archive cleanup worktree");
    assert!(
        !wt_arch_dir.exists(),
        "归档后 Worktree 目录必须无锁死立即删除"
    );
    assert_eq!(managed_pids_in(host.process_registry()), vec![daemon_pid]);
    assert!(live_os_process_ids().expect("live").contains(&daemon_pid));

    let native_id = host
        .control_store()
        .get_session(&wt_hard_sid)
        .expect("get session before hard delete")
        .expect("session exists before hard delete")
        .native_session_id
        .expect("native thread ID");
    let CommandResponse::SessionDeleteHard(deleted) = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: wt_hard_sid.clone(),
            cleanup_worktree: true,
        }))
        .await
        .expect("hard delete cleanup worktree")
    else {
        panic!("expected SessionDeleteHard");
    };
    assert_eq!(deleted.session_id, wt_hard_sid);
    assert!(deleted.deleted);
    assert!(deleted.native_delete_attempted);
    assert!(
        !wt_hard_dir.exists(),
        "硬删除后 Worktree 目录必须无锁死立即删除"
    );
    assert_eq!(managed_pids_in(host.process_registry()), vec![daemon_pid]);
    assert!(live_os_process_ids().expect("live").contains(&daemon_pid));

    let wt_list = run_git_cmd_checked(&repo_dir, &["worktree", "list", "--porcelain"]);
    assert!(!wt_list.contains("feat/ha02-arch"));
    assert!(!wt_list.contains("feat/ha02-hard"));

    // 3) 健康会话不受影响并继续使用同一 daemon_pid，且日志记录了 2 次 UNSUBSCRIBED。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: healthy_sid.clone(),
            text: "healthy-after-wt-delete".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt healthy after delete");
    let (d_post, _, _) = collect_until_turn_end(&mut client, &healthy_sid, WAIT).await;
    let post_text: String = d_post
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(post_text.contains(&format!("pid={daemon_pid};")));

    let wire_text = std::fs::read_to_string(&wire_log).expect("wire log");
    assert_native_delete_requests(
        &wire_text,
        decode_codex_native_id(&native_id),
        &["thread/delete", "thread/archive"],
    );
    assert!(
        !deleted.native_delete_succeeded,
        "archive fallback did not delete the native thread"
    );
    let unsub_count = wire_text
        .lines()
        .filter(|l| l.starts_with("UNSUBSCRIBED="))
        .count();
    assert_eq!(
        unsub_count, 2,
        "必须精准发送 2 次 thread/unsubscribe：{wire_text}"
    );

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 4) 验证 thread/unsubscribe 返回 -32601 与挂起超时（request_timeout=400ms）均安全忽略且不阻塞同连接。
    for unsub_mode in ["unsupported", "hang"] {
        let tmp_u = TempTestDir::new(&format!("codex-051-{unsub_mode}"));
        let reg_u = ManagedProcessRegistry::new();
        let cfg_u = mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_UNSUBSCRIBE_MODE".to_owned(),
            unsub_mode.to_owned(),
        )]));
        let adapter_u = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(&reg_u),
            cfg_u,
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_millis(400),
        )
        .expect("driver catalog");
        let spec_u = HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: tmp_u.path.to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let s1 = adapter_u.start_session(spec_u.clone()).await.expect("s1");
        let s2 = adapter_u.start_session(spec_u.clone()).await.expect("s2");
        assert_eq!(managed_pids_in(&reg_u).len(), 1);
        let t0 = Instant::now();
        s1.handle
            .shutdown()
            .await
            .expect("unsubscribe fallback/timeout must return Ok");
        assert!(t0.elapsed() < Duration::from_secs(2));
        // 共享守护仍存活且 s2 仍可正常列出外部会话/交互。
        assert_eq!(managed_pids_in(&reg_u).len(), 1);
        adapter_u
            .list_external_sessions(spec_u, None)
            .await
            .expect("daemon remains healthy after unsubscribe edge case");
        s2.handle.shutdown().await.expect("s2 shutdown");
        adapter_u.shutdown().await;
        assert!(managed_pids_in(&reg_u).is_empty());
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_052_draining_swap_idle_crash_silent_resume_and_shutdown_zero_processes() {
    // 1) 命令变更双代 Draining 平滑换血：旧代在途不中断、新会话切新 PID、旧代归零自动销毁。
    let tmp = TempTestDir::new("codex-052-swap");
    let (cfg, ws_old) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_draining_swap".to_owned(),
            ),
            ("AURIGA_MOCK_CODEX_GEN".to_owned(), "gen1".to_owned()),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let ws_new = tmp.sub("ws-new");
    std::fs::create_dir_all(&ws_new).expect("ws_new");
    let host = HeadlessHost::start(cfg).expect("start swap host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let sid_old = create_codex_session(&mut client, &ws_old).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_old.clone(),
            text: "hold_in_flight".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt hold");

    let mut hold_appr_id = None;
    let dl_hold = Instant::now() + WAIT;
    while Instant::now() < dl_hold {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_old
            && let Some(card) = d.delta.approval_card
        {
            hold_appr_id = Some(card.approval_id);
            break;
        }
    }
    let appr_id = hold_appr_id.expect("hold approval card");
    let gen1_pids = managed_pids_in(host.process_registry());
    assert_eq!(gen1_pids.len(), 1);
    let gen1_pid = gen1_pids[0];

    // 切换配置触发世代递增 -> gen1 标 Draining（保护在途不强杀），s_new 立刻切入 gen2_pid。
    host.harness_adapter().set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODE".to_owned(),
                    "shared_draining_swap".to_owned(),
                ),
                ("AURIGA_MOCK_CODEX_GEN".to_owned(), "gen2".to_owned()),
            ]),
            ..HarnessCommandSpec::default()
        },
    );

    let sid_new = create_codex_session(&mut client, &ws_new).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_new.clone(),
            text: "new_gen_turn".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt new");
    let (d_new, _, _) = collect_until_turn_end(&mut client, &sid_new, WAIT).await;
    let new_text: String = d_new
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(new_text.contains("gen=gen2"), "{new_text}");
    let gen2_pid: u32 = new_text
        .split("swap-pid=")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .and_then(|s| s.parse().ok())
        .expect("parse gen2_pid");
    assert_ne!(gen2_pid, gen1_pid);
    assert!(host.process_registry().is_pid_managed(gen1_pid));
    assert!(host.process_registry().is_pid_managed(gen2_pid));

    // 放行旧代在途回合并卸载旧会话 -> gen1_pid 自动排空销毁，gen2_pid 保持存活。
    client
        .approval_decide(
            &sid_old,
            &appr_id,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("release hold");
    let (d_old, _, _) = collect_until_turn_end(&mut client, &sid_old, WAIT).await;
    let old_text: String = d_old
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(old_text.contains(&format!("in-flight-finished-pid={gen1_pid};gen=gen1")));

    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_old,
            cleanup_worktree: false,
        }))
        .await
        .expect("close old session");

    let drain_dl = Instant::now() + Duration::from_secs(4);
    loop {
        let g1_alive = host.process_registry().is_pid_managed(gen1_pid)
            || live_os_process_ids().expect("pids").contains(&gen1_pid);
        if !g1_alive {
            break;
        }
        assert!(
            Instant::now() < drain_dl,
            "旧代 PID={gen1_pid} 归零后必须自动销毁"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(host.process_registry().is_pid_managed(gen2_pid));

    // 同时测试 update_harness_config（非 codex vs codex）：修改 agy 不得踢出 gen2_pid。
    let _ = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("update agy config");
    assert!(host.process_registry().is_pid_managed(gen2_pid));

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 2) 空闲崩溃无感静默 + 下次发消息自动在新守护上 thread/resume 透明恢复。
    verify_acp052_idle_crash_silent_and_transparent_resume().await;
    // 3) 活跃回合崩溃报 Failed + 复用断连 TransportClosed 单次重试自愈与非 TransportClosed 不重试边界。
    verify_acp052_active_turn_crash_fails().await;
    verify_acp052_reused_transport_closed_retry_boundary().await;
}

async fn verify_acp052_active_turn_crash_fails() {
    let tmp = TempTestDir::new("codex-052-active-crash");
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "hang_ignore_interrupt".to_owned(),
        )])),
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start active crash host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "hang".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt hang");
    let active_pids = managed_pids_in(host.process_registry());
    assert_eq!(active_pids.len(), 1);
    // 强杀共享守护进程模拟活跃回合中守护崩溃，必须收敛 Failed(:error)。
    kill_process_for_test(active_pids[0]);
    let (_, _, term) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(term.delta.item_key.ends_with(":error"));
    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());
}

fn kill_process_for_test(pid: u32) {
    #[cfg(windows)]
    let status = std::process::Command::new("taskkill.exe")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .status()
        .expect("taskkill");
    #[cfg(unix)]
    let status = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .expect("kill -9");
    assert!(status.success(), "kill pid {pid} failed: {status}");
}

async fn verify_acp052_idle_crash_silent_and_transparent_resume() {
    let tmp = TempTestDir::new("codex-052-crash");
    let marker = tmp.sub("crashed-once.marker");
    let wire_log = tmp.sub("crash-wire.jsonl");
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_multi_tenant".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_CRASH_ONCE_MARKER".to_owned(),
                marker.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start crash host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-before-crash".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt before crash");
    let (d1, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    let t1: String = d1
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    let pid1: u32 = t1
        .split("pid=")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .and_then(|s| s.parse().ok())
        .expect("pid1");

    // 等待首代进程在完成后崩溃退出并被检测到；期间订阅流不得发出任何错误帧。
    let crash_dl = Instant::now() + Duration::from_secs(4);
    while Instant::now() < crash_dl {
        if marker.exists() && !live_os_process_ids().expect("pids").contains(&pid1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(marker.exists());
    // 短暂窗口排空流帧，确认空闲态绝无 Failed/error 帧发出。
    while let Some(frame) = client.next_frame(Duration::from_millis(150)).await {
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            assert!(
                !d.delta.item_key.ends_with(":error"),
                "空闲态共享守护崩溃绝不可发出错误帧：{:?}",
                d.delta
            );
        }
    }

    // 再次发送消息：控制面自动调用 resume_session，在新拉起的共享守护上发 thread/resume 透明恢复！
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-after-crash".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt after crash");
    let (d2, _, _) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    let t2: String = d2
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    let pid2: u32 = t2
        .split("pid=")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .and_then(|s| s.parse().ok())
        .expect("pid2");
    assert_ne!(pid2, pid1);

    let wire = std::fs::read_to_string(&wire_log).expect("wire");
    assert!(
        wire.contains("\"method\":\"thread/resume\""),
        "空闲崩溃恢复后必须在新共享守护执行 thread/resume：{wire}"
    );

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());
}

async fn verify_acp052_reused_transport_closed_retry_boundary() {
    let tmp = TempTestDir::new("codex-052-retry");
    let wire_log = tmp.sub("retry-wire.jsonl");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "shared_multi_tenant".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            wire_log.to_string_lossy().into_owned(),
        ),
    ]));
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(3),
    )
    .expect("driver catalog");
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: tmp.path.to_string_lossy().into_owned(),
        root_session_id: None,
    };

    // 先通过无会话泵的一元 RPC 懒拉起首代共享守护，确保没有 CodexSessionPump 提前主动退役实例；
    // 随后从外部强杀首代进程并确认其彻底退出，再复用 guard.active 发起 list_external_sessions，
    // 精确击中 run_with_shared_instance(reused == true) 遇 TransportClosed 退役并重连重试 1 次分支。
    let initial_page = adapter
        .list_external_sessions(spec.clone(), None)
        .await
        .expect("initial list");
    assert_eq!(initial_page.sessions.len(), 1);
    let initial_pids = managed_pids_in(&reg);
    assert_eq!(initial_pids.len(), 1, "首次复用前应仅拉起 1 个共享守护进程");
    let pid1 = initial_pids[0];

    kill_process_for_test(pid1);
    let exit_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < exit_dl && live_os_process_ids().expect("pids").contains(&pid1) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !live_os_process_ids().expect("pids").contains(&pid1),
        "首代进程 {pid1} 必须已从 OS 进程表退出"
    );

    let retried_page = adapter
        .list_external_sessions(spec.clone(), None)
        .await
        .expect("reused dead instance must transparently reconnect once");
    assert_eq!(retried_page.sessions.len(), 1);
    let retried_pids = managed_pids_in(&reg);
    assert_eq!(
        retried_pids.len(),
        1,
        "重连重试后仅应存在 1 个新代共享守护进程"
    );
    assert_ne!(retried_pids[0], pid1, "重连重试后必须切换至新代 OS PID");
    let retry_wire_txt = std::fs::read_to_string(&wire_log).expect("retry wire");
    assert_eq!(
        retry_wire_txt
            .lines()
            .filter(|l| l.contains("\"method\":\"initialize\""))
            .count(),
        2,
        "复用死实例遇 TransportClosed 单次重连重试，initialize 总次数必须严格为 2"
    );

    // 对照非 TransportClosed 错误（429 rate limit）绝不重试：initialize 仅 1 次。
    let err_wire = tmp.sub("no-retry-wire.jsonl");
    adapter.set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODE".to_owned(),
                    "error_on_thread_start".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    err_wire.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let err = adapter.start_session(spec).await.err();
    assert_eq!(err, Some(ContractErrorCategory::HarnessQuotaExhausted));
    let err_wire_txt = std::fs::read_to_string(&err_wire).expect("err wire");
    assert_eq!(
        err_wire_txt
            .lines()
            .filter(|l| l.contains("\"method\":\"initialize\""))
            .count(),
        1,
        "非 TransportClosed 错误绝不可重建共享守护重试"
    );

    adapter.shutdown().await;
    assert!(managed_pids_in(&reg).is_empty());
}

fn managed_codex_app_server_roots(reg: &ManagedProcessRegistry) -> Vec<(u32, String)> {
    let mut roots = Vec::new();
    for pid in managed_pids_in(reg) {
        if let Ok(cmdline) = process_command_line(pid)
            && cmdline.contains("app-server")
            && cmdline.contains("--stdio")
        {
            roots.push((pid, cmdline));
        }
    }
    roots
}

async fn collect_two_sessions_until_turn_end(
    client: &mut InProcessProtocolClient,
    sid_a: &str,
    sid_b: &str,
    timeout: Duration,
) -> (String, String) {
    let deadline = Instant::now() + timeout;
    let mut text_a = String::new();
    let mut text_b = String::new();
    let mut done_a = false;
    let mut done_b = false;

    while Instant::now() < deadline && !(done_a && done_b) {
        let remain = deadline.saturating_duration_since(Instant::now());
        let Some(frame) = client.next_frame(remain).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame {
            if d.stream_id == sid_a {
                if let Some(t) = d.delta.text_delta.as_deref() {
                    text_a.push_str(t);
                }
                if is_turn_terminal(&d.delta) {
                    assert!(
                        d.delta.item_key.ends_with(":turn_end"),
                        "会话 {sid_a} 回合不得以错误终态结束：{:?}",
                        d.delta
                    );
                    done_a = true;
                }
            } else if d.stream_id == sid_b {
                if let Some(t) = d.delta.text_delta.as_deref() {
                    text_b.push_str(t);
                }
                if is_turn_terminal(&d.delta) {
                    assert!(
                        d.delta.item_key.ends_with(":turn_end"),
                        "会话 {sid_b} 回合不得以错误终态结束：{:?}",
                        d.delta
                    );
                    done_b = true;
                }
            }
        }
    }

    assert!(
        done_a && done_b,
        "并发双会话必须在超时内全部完成（done_a={done_a}, text_a={text_a:?}, done_b={done_b}, text_b={text_b:?}）"
    );
    (text_a, text_b)
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
#[ignore = "真实本机 codex app-server --stdio 节点级单 PID 多工作区共享与 Worktree 卸载 L6 探针（缺 codex 或未登录必 panic 阻断假阳性）"]
async fn acp_053_real_codex_shared_daemon_probe() {
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let resolved = resolve_codex_native_command(&HarnessRegistryConfig::new(), "codex", &login_env)
        .expect("ACP-053 前提缺失：未在本机发现可执行 codex 二进制");
    let login_status = std::process::Command::new(&resolved.program)
        .args(["login", "status"])
        .output()
        .expect("ACP-053 执行 codex login status 失败");
    assert!(
        login_status.status.success(),
        "ACP-053 前提缺失：本机 codex 尚未登录 (status={})",
        login_status.status
    );

    let tmp = TempTestDir::new("codex-acp053-real");
    let _log_guard = install_test_logger(&tmp);
    let repo_dir = tmp.sub("real-repo");
    init_temp_git_repo(&repo_dir);

    let mut reg_cfg = HarnessRegistryConfig::new();
    reg_cfg.register("codex", resolved);
    let cleanup_reg = reg_cfg.clone();

    let (mut host_cfg, _) = build_isolated_host_config(
        &tmp,
        reg_cfg,
        Duration::from_secs(20),
        Duration::from_secs(60),
        None,
        Duration::from_secs(3),
    );
    host_cfg.login_env_provider = Some(Arc::new(
        auriga_node::test_support::login_env::LoginEnvProvider::ready(login_env.clone()),
    ));

    let host = HeadlessHost::start(host_cfg).expect("start real shared host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1) 同时开启主仓库与独立 Git Worktree 两个真实 Codex 会话，验证仅启动唯一 1 个 OS PID。
    let ws_main = create_codex_session(&mut client, &repo_dir).await;
    let CommandResponse::SessionCreate(wt_real) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: repo_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: Some(true),
            base_branch: Some("main".to_owned()),
            new_branch: Some("feat/acp053-real".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create real wt session")
    else {
        panic!("expected SessionCreate");
    };
    let wt_dir = resolve_session_ws(&host, &wt_real.session_id);
    assert!(
        client
            .subscribe_cursor("sub-acp053-wt", &wt_real.session_id, None)
            .await
            .is_none()
    );

    let secret_sentinel = "AURIGA_ACP053_REAL_SECRET_SENTINEL";
    for sid in [&ws_main, &wt_real.session_id] {
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid.clone(),
                text: format!("Reply with exactly one word: OK. Ref: {secret_sentinel}"),
                attachment_blob_ids: Vec::new(),
                effort: Some("low".to_owned()),
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("real shared prompt");
    }
    let (main_text, wt_text) = collect_two_sessions_until_turn_end(
        &mut client,
        &ws_main,
        &wt_real.session_id,
        Duration::from_secs(60),
    )
    .await;
    assert!(
        !main_text.trim().is_empty(),
        "真实主仓库会话必须收到非空助手文本响应"
    );
    assert!(
        !wt_text.trim().is_empty(),
        "真实 Worktree 会话必须收到非空助手文本响应"
    );

    let initial_tree_pids = managed_pids_in(host.process_registry());
    let roots = managed_codex_app_server_roots(host.process_registry());
    assert_eq!(
        roots.len(),
        1,
        "真实节点级共享守护根进程（codex app-server --stdio）必须严格唯一，当前匹配={roots:?}，全部受管进程树={initial_tree_pids:?}"
    );
    let (shared_pid, cmdline) = roots[0].clone();
    assert!(
        tmp.sub("data")
            .join("runtime")
            .join("codex-empty-cwd")
            .is_dir(),
        "中立空目录必须已创建并用于挂载真实 codex app-server"
    );
    assert!(
        !cmdline.contains("thread_unload_delay_secs"),
        "真实 codex 命令行绝不能私加 thread_unload_delay_secs：{cmdline}"
    );

    // 2) 删除 Worktree 会话及目录，共享守护保持同 PID 存活且主仓库会话可续聊。
    let main_native = host
        .control_store()
        .get_session(&ws_main)
        .expect("get main")
        .and_then(|s| s.native_session_id);
    let wt_native = host
        .control_store()
        .get_session(&wt_real.session_id)
        .expect("get wt")
        .and_then(|s| s.native_session_id);

    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: wt_real.session_id.clone(),
            cleanup_worktree: true,
        }))
        .await
        .expect("delete real wt session and cleanup dir");
    assert!(!wt_dir.exists(), "真实 Worktree 目录必须被立即彻底删除");
    let roots_after_wt_delete: Vec<u32> = managed_codex_app_server_roots(host.process_registry())
        .into_iter()
        .map(|(pid, _)| pid)
        .collect();
    assert_eq!(
        roots_after_wt_delete,
        vec![shared_pid],
        "删除 Worktree 后共享守护根 PID 必须保持唯一不变"
    );

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: ws_main.clone(),
            text: "Reply OK again.".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("low".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("follow-up on ws_main");
    let (follow_deltas, _, follow_term) =
        collect_until_turn_end(&mut client, &ws_main, Duration::from_secs(60)).await;
    assert!(
        follow_term.delta.item_key.ends_with(":turn_end"),
        "主仓库续聊必须以 :turn_end 正常收尾：{:?}",
        follow_term.delta
    );
    let follow_text: String = follow_deltas
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(
        !follow_text.trim().is_empty(),
        "主仓库续聊必须收到非空助手文本响应"
    );
    let roots_after_followup: Vec<u32> = managed_codex_app_server_roots(host.process_registry())
        .into_iter()
        .map(|(pid, _)| pid)
        .collect();
    assert_eq!(
        roots_after_followup,
        vec![shared_pid],
        "主仓库续聊期间共享守护根 PID 必须始终复用同进程"
    );

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());
    let live_after_shutdown = live_os_process_ids().expect("pids");
    assert!(
        !live_after_shutdown.contains(&shared_pid),
        "停机后真实 codex 守护根 PID={shared_pid} 必须彻底退出"
    );
    for pid in initial_tree_pids {
        assert!(
            !live_after_shutdown.contains(&pid),
            "停机后真实 codex 受管进程树成员 PID={pid} 必须彻底退出归零"
        );
    }

    let cleanup_adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        cleanup_reg,
        login_env,
        Duration::from_secs(15),
    )
    .expect("driver catalog");
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: repo_dir.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    for nid in [main_native, wt_native].into_iter().flatten() {
        let _ = cleanup_adapter
            .delete_native_session(spec.clone(), nid)
            .await;
    }
    cleanup_adapter.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[secret_sentinel]);
}

async fn wait_until_pid_exited(
    reg: &ManagedProcessRegistry,
    pid: u32,
    timeout: Duration,
    stage: &str,
) {
    let deadline = Instant::now() + timeout;
    loop {
        let managed = reg.is_pid_managed(pid);
        if !managed {
            let live_os = live_os_process_ids().expect("live_os_process_ids");
            if !live_os.contains(&pid) {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "[{stage}] 受管共享守护 PID={pid} 未在 {timeout:?} 内退出归零（managed={managed}）"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn parse_shared_mock_pid(deltas: &[Delta]) -> u32 {
    let text: String = deltas
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    text.split("pid=")
        .nth(1)
        .and_then(|s| s.split(';').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("failed to parse shared mock pid from {text:?}"))
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn acp_055_shared_daemon_idle_sleep_reset_transparent_resume_and_race_safety() {
    verify_acp055_partial_unload_keepalive_halfway_rpc_reset().await;
    verify_acp055_runtime_enable_idle_sleep().await;
    verify_acp055_headless_host_idle_reclaim_sleep_and_transparent_resume().await;
    verify_acp055_expiry_boundary_concurrent_race_and_disabled_modes().await;
}

async fn verify_acp055_partial_unload_keepalive_halfway_rpc_reset() {
    let tmp = TempTestDir::new("codex-055-keepalive-reset");
    let ws_a = tmp.sub("ws-a");
    let ws_b = tmp.sub("ws-b");
    std::fs::create_dir_all(&ws_a).expect("ws_a");
    std::fs::create_dir_all(&ws_b).expect("ws_b");
    let wire_log = tmp.sub("055-reset-wire.jsonl");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "shared_multi_tenant".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            wire_log.to_string_lossy().into_owned(),
        ),
    ]));

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_shared_daemon_idle_sleep_timeout(Some(Duration::from_millis(320)));

    let s_a = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_a.to_string_lossy().into_owned(),
            root_session_id: Some("acp055-root-a".to_owned()),
        })
        .await
        .expect("start s_a");
    let s_b = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_b.to_string_lossy().into_owned(),
            root_session_id: Some("acp055-root-b".to_owned()),
        })
        .await
        .expect("start s_b");

    let initial_pids = managed_pids_in(&reg);
    assert_eq!(
        initial_pids.len(),
        1,
        "并发双工作区必须共享唯一 OS PID：{initial_pids:?}"
    );
    let shared_pid1 = initial_pids[0];

    // 1) 仅卸载 s_a，保持 s_b 绑定路由存活；等待超过完整 320ms 阈值仍不得误休眠。
    s_a.handle.shutdown().await.expect("shutdown s_a");
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(
        managed_pids_in(&reg),
        vec![shared_pid1],
        "仍有活跃路由 s_b 时，越过空置阈值共享守护 PID={shared_pid1} 必须保持存活"
    );

    // 2) 卸载 s_b 使全路由归零，在半程点（~140ms）发起短一元 RPC 重置空置倒计时。
    s_b.handle.shutdown().await.expect("shutdown s_b");
    tokio::time::sleep(Duration::from_millis(140)).await;
    let listed = adapter
        .list_external_sessions(
            HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ws_a.to_string_lossy().into_owned(),
                root_session_id: None,
            },
            None,
        )
        .await
        .expect("halfway unary rpc must succeed and reset timer");
    assert_eq!(listed.sessions.len(), 1);

    // 到原第一轮预计过期时刻（距 s_b 卸载约 350ms，距半程 RPC 仅 ~210ms < 320ms），shared_pid1 必须仍在。
    tokio::time::sleep(Duration::from_millis(180)).await;
    assert_eq!(
        managed_pids_in(&reg),
        vec![shared_pid1],
        "半程一元 RPC 重置计时后，原定到期点共享守护 PID={shared_pid1} 必须依然存活"
    );

    // 3) 完全静默等待满完整空置阈值，断言 shared_pid1 自动切入 Draining 并退出归零。
    wait_until_pid_exited(
        &reg,
        shared_pid1,
        Duration::from_secs(3),
        "reset-phase-pid1",
    )
    .await;
    adapter.shutdown().await;
    assert!(managed_pids_in(&reg).is_empty());
}

async fn verify_acp055_runtime_enable_idle_sleep() {
    let tmp = TempTestDir::new("codex-055-rt-enable");
    let ws_a = tmp.sub("ws-a");
    std::fs::create_dir_all(&ws_a).expect("ws_a");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "shared_multi_tenant".to_owned(),
    )]));

    // 4) 运行期从 None 切换为 Some(180ms) 对已存活 active 实例补启监督器并正常休眠回收。
    let adapter_rt = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_shared_daemon_idle_sleep_timeout(None);
    let s_rt = adapter_rt
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws_a.to_string_lossy().into_owned(),
            root_session_id: Some("acp055-root-rt".to_owned()),
        })
        .await
        .expect("start s_rt");
    let rt_pids = managed_pids_in(&reg);
    assert_eq!(rt_pids.len(), 1);
    let pid_rt = rt_pids[0];
    s_rt.handle.shutdown().await.expect("shutdown s_rt");
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(managed_pids_in(&reg), vec![pid_rt]);

    let adapter_rt =
        adapter_rt.with_shared_daemon_idle_sleep_timeout(Some(Duration::from_millis(180)));
    wait_until_pid_exited(
        &reg,
        pid_rt,
        Duration::from_secs(3),
        "runtime-enable-pid_rt",
    )
    .await;
    adapter_rt.shutdown().await;
    assert!(managed_pids_in(&reg).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn acp_055_spurious_same_idle_timeout_update_does_not_reset_sleep_deadline() {
    let tmp = TempTestDir::new("codex-055-spurious-wake");
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("ws");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "shared_multi_tenant".to_owned(),
    )]));

    let timeout = Duration::from_millis(600);
    let mut adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_shared_daemon_idle_sleep_timeout(Some(timeout));

    let session = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some("acp055-spurious-root".to_owned()),
        })
        .await
        .expect("start session");
    let pids = managed_pids_in(&reg);
    assert_eq!(pids.len(), 1);
    let pid = pids[0];

    session.handle.shutdown().await.expect("shutdown session");
    let idle_started = Instant::now();

    // 在原定 600ms 休眠窗口内及之后，每隔 150ms 触发一次同值配置通知（虚假唤醒）。
    // 若监督器因虚假唤醒重置倒计时，守护进程将被无限推迟至循环结束后的 ~1650ms 才退出；
    // 正确实现必须在原定 600ms 截止点附近准时回收。
    let mut reaped_at = None;
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        if !reg.is_pid_managed(pid) {
            reaped_at = Some(idle_started.elapsed());
            break;
        }
        adapter = adapter.with_shared_daemon_idle_sleep_timeout(Some(timeout));
    }

    let elapsed = reaped_at.expect("周期性虚假配置唤醒不得重置并无限推迟守护进程空置休眠回收");
    assert!(
        elapsed >= Duration::from_millis(450) && elapsed <= Duration::from_millis(1200),
        "守护休眠回收时刻偏离原 600ms 截止窗口：{elapsed:?}"
    );
    adapter.shutdown().await;
    assert!(managed_pids_in(&reg).is_empty());
}

async fn wait_for_active_sessions_zero(client: &mut InProcessProtocolClient, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let CommandResponse::HostStatus(status) = client
            .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
            .await
            .expect("host_status")
        else {
            panic!("expected HostStatus");
        };
        if status.active_sessions == 0 {
            return;
        }
        assert!(Instant::now() < deadline, "等待控制面空闲卸载超时");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[allow(clippy::too_many_lines)]
async fn verify_acp055_headless_host_idle_reclaim_sleep_and_transparent_resume() {
    let tmp = TempTestDir::new("codex-055-host-resume");
    let wire_log = tmp.sub("host-resume-wire.jsonl");
    let meta_log = tmp.sub("host-resume-meta.log");
    let (mut cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_multi_tenant".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_META_LOG".to_owned(),
                meta_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    // 控制面空闲 150ms 卸载会话（保留 native_session_id），随后共享守护空置 200ms 自动休眠退出。
    cfg.idle_reclaim_override = Some(Duration::from_millis(150));
    cfg.shared_server_idle_reclaim_override = Some(Duration::from_millis(150));
    cfg.shared_daemon_idle_sleep_timeout =
        auriga_node::test_support::SharedDaemonIdleSleepOverride::After(Duration::from_millis(200));

    let host = HeadlessHost::start(cfg).expect("start acp055 host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-before-idle-sleep".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 1");
    let (d1, _, term1) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(term1.delta.item_key.ends_with(":turn_end"));
    let pid1 = parse_shared_mock_pid(&d1);
    assert!(host.process_registry().is_pid_managed(pid1));

    // 等待控制面空闲卸载（active_sessions == 0）+ SharedCodexDaemon 全空置自动休眠使 pid1 彻底退出归零。
    wait_for_active_sessions_zero(&mut client, Duration::from_secs(4)).await;
    wait_until_pid_exited(
        host.process_registry(),
        pid1,
        Duration::from_secs(5),
        "headless-host-idle-reclaim-pid1",
    )
    .await;
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 确认已登记历史会话保留了 codex-thread: 原生 ID。
    let stored = host
        .control_store()
        .get_session(&sid)
        .expect("get session")
        .expect("session exists");
    let native_id = stored
        .native_session_id
        .as_deref()
        .expect("native_session_id preserved");
    assert!(native_id.starts_with(CODEX_NATIVE_SESSION_PREFIX));

    // 先带上一次终态游标重新订阅，再向该历史会话发送新消息 -> 控制面透明触发 resume_session 并懒拉起全新共享守护 PID2。
    let last_stamp = d1.last().expect("turn 1 deltas").stamp;
    let catchup = client
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-resumed-{sid}"),
            &sid,
            Some(StreamResumeCursor {
                generation: last_stamp.generation(),
                last_event_seq: last_stamp.event_seq().get(),
            }),
        )
        .await;
    assert!(
        catchup.is_none(),
        "干净空闲卸载重订阅不应产生重置快照帧：{catchup:?}"
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-after-idle-sleep".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 2 after sleep");
    let (d2, _, term2) = collect_until_turn_end(&mut client, &sid, WAIT).await;
    assert!(term2.delta.item_key.ends_with(":turn_end"));
    let pid2 = parse_shared_mock_pid(&d2);
    let t2: String = d2
        .iter()
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert_ne!(pid2, pid1, "休眠后透明重拉起必须启动全新共享守护 PID");
    assert!(t2.contains(&format!("tid={}", decode_codex_native_id(native_id))));

    let wire = std::fs::read_to_string(&wire_log).expect("read wire log");
    assert!(
        wire.contains("\"method\":\"thread/resume\""),
        "休眠后重拉起历史会话必须发送 thread/resume：{wire}"
    );
    let meta = std::fs::read_to_string(&meta_log).expect("read meta log");
    assert!(
        meta.contains(&format!("PID={pid1}")) && meta.contains(&format!("PID={pid2}")),
        "meta 日志必须同时记录休眠前后两个独立 PID：{meta}"
    );

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());
    let live = live_os_process_ids().expect("pids");
    assert!(!live.contains(&pid1) && !live.contains(&pid2));
}

async fn verify_acp055_expiry_boundary_concurrent_race_and_disabled_modes() {
    let tmp = TempTestDir::new("codex-055-race-disabled");
    let ws = tmp.sub("ws-race");
    std::fs::create_dir_all(&ws).expect("ws-race");
    let reg = ManagedProcessRegistry::new();
    let cfg_reg = mock_codex_registry(BTreeMap::from([(
        "AURIGA_MOCK_CODEX_MODE".to_owned(),
        "shared_multi_tenant".to_owned(),
    )]));

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_shared_daemon_idle_sleep_timeout(Some(Duration::from_millis(80)));

    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: Some("acp055-race-root".to_owned()),
    };

    // 1) 多轮在 80ms 到期临界点并发涌入 start_session / resume_session / list_external_sessions。
    for round in 0..10_u64 {
        let seed = adapter
            .start_session(spec.clone())
            .await
            .expect("seed session");
        let seed_native = seed
            .native_session_id
            .clone()
            .expect("seed native session id");
        seed.handle.shutdown().await.expect("shutdown seed");

        // 紧贴 80ms 到期临界点（微调 68..=84ms 覆盖切出前后全窗口）并发涌入请求。
        let jitter_ms = 68 + ((round * 3) % 17);
        tokio::time::sleep(Duration::from_millis(jitter_ms)).await;

        let (r_start, r_resume, r_list1, r_list2) = tokio::join!(
            adapter.start_session(spec.clone()),
            adapter.resume_session(spec.clone(), seed_native),
            adapter.list_external_sessions(spec.clone(), None),
            adapter.list_external_sessions(spec.clone(), Some("page-2".to_owned())),
        );

        let opened_start =
            r_start.unwrap_or_else(|e| panic!("round {round} start_session failed: {e:?}"));
        let opened_resume =
            r_resume.unwrap_or_else(|e| panic!("round {round} resume_session failed: {e:?}"));
        let list1 = r_list1.unwrap_or_else(|e| panic!("round {round} list1 failed: {e:?}"));
        let list2 = r_list2.unwrap_or_else(|e| panic!("round {round} list2 failed: {e:?}"));
        assert_eq!(list1.sessions.len(), 1);
        assert_eq!(list2.sessions.len(), 1);

        opened_start
            .handle
            .shutdown()
            .await
            .expect("shutdown start");
        opened_resume
            .handle
            .shutdown()
            .await
            .expect("shutdown resume");
    }

    // 2) 分别验证 Duration::ZERO 与 None 关闭自动休眠：全路由归零后持续常驻直至 shutdown 归零。
    for disabled_cfg in [Some(Duration::ZERO), None] {
        let reg_dis = ManagedProcessRegistry::new();
        let adapter_dis = HostHarnessAdapter::with_env_and_timeout(
            Arc::clone(&reg_dis),
            mock_codex_registry(BTreeMap::from([(
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "shared_multi_tenant".to_owned(),
            )])),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(4),
        )
        .expect("driver catalog")
        .with_shared_daemon_idle_sleep_timeout(disabled_cfg);
        assert_eq!(adapter_dis.shared_daemon_idle_sleep_timeout("codex"), None);

        let opened = adapter_dis
            .start_session(spec.clone())
            .await
            .expect("start disabled mode");
        let pids = managed_pids_in(&reg_dis);
        assert_eq!(pids.len(), 1);
        let pid_dis = pids[0];
        opened.handle.shutdown().await.expect("shutdown disabled");
        tokio::time::sleep(Duration::from_millis(260)).await;
        assert_eq!(
            managed_pids_in(&reg_dis),
            vec![pid_dis],
            "关闭自动休眠（{disabled_cfg:?}）后全空置等待不得自动退出"
        );
        adapter_dis.shutdown().await;
        assert!(managed_pids_in(&reg_dis).is_empty());
    }

    adapter.shutdown().await;
    assert!(managed_pids_in(&reg).is_empty());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn issue_426_codex_resume_observation_blind_approval_and_delayed_temp_cleanup_e2e() {
    // 1) D2: thread/resume 反向观测原生配置仅更新观测态，后续常规 turn/start 零回环覆写。
    let tmp = TempTestDir::new("codex-426-e2e");
    let wire_resume = tmp.sub("resume-wire.jsonl");
    let (mut cfg_resume, ws_resume) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_resume.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL".to_owned(),
                "codex-native-resumed-model".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX".to_owned(),
                "readOnly".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_APPROVAL_POLICY".to_owned(),
                "on-request".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_RESUME_OBSERVED_REASONING_EFFORT".to_owned(),
                "xhigh".to_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        None,
        Duration::from_millis(500),
    );
    cfg_resume.idle_reclaim_override = Some(Duration::from_millis(120));
    cfg_resume.shared_server_idle_reclaim_override = Some(Duration::from_millis(120));
    let host_resume = HeadlessHost::start(cfg_resume).expect("start resume host");
    let mut client_resume = InProcessProtocolClient::connect_local_owner(&host_resume).await;
    let sid_resume = create_codex_session(&mut client_resume, &ws_resume).await;
    send_text_prompt(&mut client_resume, &sid_resume, "first_turn").await;
    let (d_resume_1, _, term1) =
        collect_until_turn_end(&mut client_resume, &sid_resume, WAIT).await;
    assert!(term1.delta.item_key.ends_with(":turn_end"));

    // 等待空闲卸载后带上一次终态游标重新订阅，再发消息触发 thread/resume。
    wait_for_active_sessions_zero(&mut client_resume, WAIT).await;
    let last_stamp = d_resume_1.last().expect("turn 1 delta").stamp;
    let catchup = client_resume
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-resumed-{sid_resume}"),
            &sid_resume,
            Some(StreamResumeCursor {
                generation: last_stamp.generation(),
                last_event_seq: last_stamp.event_seq().get(),
            }),
        )
        .await;
    assert!(catchup.is_none());

    send_text_prompt(&mut client_resume, &sid_resume, "second_after_resume").await;
    let (_, _, term2) = collect_until_turn_end(&mut client_resume, &sid_resume, WAIT).await;
    assert!(term2.delta.item_key.ends_with(":turn_end"));

    // 验证会话摘要已反向刷新为原生观测态，且第二轮 turn/start 零回环覆写。
    let CommandResponse::SessionList(list_res) = client_resume
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list sessions")
    else {
        panic!("expected SessionList");
    };
    let row = list_res
        .sessions
        .iter()
        .find(|s| s.session_id == sid_resume)
        .expect("resume session row");
    assert_eq!(row.model.as_deref(), Some("codex-native-resumed-model"));
    assert_eq!(row.permission_mode.as_deref(), Some("read-only"));

    let resume_wire_text = std::fs::read_to_string(&wire_resume).expect("read resume wire");
    // 直接核对实收请求，避免仅检查测试桩筛选出的部分配置字段。
    let requests: Vec<Value> =
        support::parse_mock_codex_wire_log_strict(&resume_wire_text, "resume-wire")
            .expect("strict parse Codex resume wire")
            .protocol_frames
            .into_iter()
            .filter(|rpc| {
                !matches!(
                    rpc["method"].as_str(),
                    Some("initialize" | "initialized" | "model/list" | "thread/unsubscribe")
                )
            })
            .collect();
    assert_eq!(
        requests
            .iter()
            .map(|rpc| rpc["method"].as_str().expect("method"))
            .collect::<Vec<_>>(),
        ["thread/start", "turn/start", "thread/resume", "turn/start"]
    );
    let cwd = requests[0]["params"]["cwd"].as_str().expect("thread cwd");
    let thread_id = requests[1]["params"]["threadId"]
        .as_str()
        .expect("thread id");
    assert!(!cwd.is_empty() && !thread_id.is_empty());
    let turn = |text: &str| {
        serde_json::json!({
            "threadId": thread_id, "input": [{"type": "text", "text": text}]
        })
    };
    let expected = [
        serde_json::json!({"cwd": cwd}),
        turn("first_turn"),
        serde_json::json!({"threadId": thread_id, "cwd": cwd}),
        turn("second_after_resume"),
    ];
    for (mut rpc, body) in requests.into_iter().zip(expected) {
        rpc["params"]
            .as_object_mut()
            .expect("object")
            .retain(|_, v| !v.is_null());
        assert!(
            rpc["params"] == body,
            "Codex 新建、恢复或回合出现额外载荷或参数不符"
        );
    }
    host_resume.shutdown().await;

    // 2) D10a: availableDecisions 含未知大整数规则对象盲透传原样回写 + 零敏感泄漏。
    let tmp_blind = TempTestDir::new("codex-426-blind");
    let wire_blind = tmp_blind.sub("blind-wire.jsonl");
    let (cfg_blind, ws_blind) = build_isolated_host_config(
        &tmp_blind,
        mock_codex_registry(BTreeMap::from([
            (
                "AURIGA_MOCK_CODEX_MODE".to_owned(),
                "available_decisions_passthrough".to_owned(),
            ),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_blind.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        None,
        Duration::from_millis(500),
    );
    let host_blind = HeadlessHost::start(cfg_blind).expect("start blind host");
    let mut client_blind = InProcessProtocolClient::connect_local_owner(&host_blind).await;
    let sid_blind = create_codex_session(&mut client_blind, &ws_blind).await;
    send_text_prompt(&mut client_blind, &sid_blind, "trigger blind passthrough").await;

    let mut blind_card = None;
    let dl_blind = Instant::now() + WAIT;
    while Instant::now() < dl_blind {
        let Some(frame) = client_blind.next_frame(Duration::from_secs(2)).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid_blind
            && let Some(card) = d.delta.approval_card
            && card.tool_call_id == "cmd-blind-1"
        {
            blind_card = Some(card);
            break;
        }
    }
    let card = blind_card.expect("expected blind passthrough approval card");
    assert_eq!(card.options.len(), 5);
    assert_eq!(card.options[3].option_id, "d3");
    assert!(card.options[3].kind.is_none());
    for opt in &card.options {
        let label = opt.label.as_deref().unwrap_or("");
        assert!(!label.contains("prod.internal.corp") && !label.contains("api.internal.corp"));
        assert!(
            !opt.raw_json.contains("prod.internal.corp")
                && !opt.raw_json.contains("api.internal.corp")
        );
    }

    let decided_blind = client_blind
        .approval_decide(
            &sid_blind,
            &card.approval_id,
            PermissionDecisionInput::Selected {
                option_id: "d3".to_owned(),
            },
        )
        .await
        .expect("decide blind d3");
    assert!(decided_blind.applied);
    let (_, _, blind_term) = collect_until_turn_end(&mut client_blind, &sid_blind, WAIT).await;
    assert!(blind_term.delta.item_key.ends_with(":turn_end"));

    let audits = host_blind
        .control_store()
        .list_approval_audits(&sid_blind)
        .expect("list blind audits");
    assert!(audits.iter().any(|a| {
        a.approval_id == card.approval_id
            && a.decision == ApprovalAuditDecision::Selected
            && a.selected_option_id.as_deref() == Some("d3")
    }));
    host_blind.shutdown().await;
    let blind_wire_text = std::fs::read_to_string(&wire_blind).expect("read blind wire");
    assert!(
        blind_wire_text.contains(r#""futureRule":{"seq":900719925474099312345,"nested":true}"#),
        "线缆回写必须完整保留原生决策原文与超 2^53 大整数：{blind_wire_text}"
    );

    // 3) D11: localImage 落地于 <data_dir>/runtime/codex-attachments/，回合结束后延迟自动删除且不动 blobs 正本。
    let tmp_d11 = TempTestDir::new("codex-426-d11");
    let wire_d11 = tmp_d11.sub("d11-wire.jsonl");
    let (cfg_d11, ws_d11) = build_isolated_host_config(
        &tmp_d11,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_d11.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(4),
        Duration::from_secs(5),
        None,
        Duration::from_millis(500),
    );
    let data_dir_d11 = cfg_d11.paths.data_dir.clone();
    let blobs_dir_d11 = cfg_d11.paths.blobs_dir.clone();
    let host_d11 = HeadlessHost::start(cfg_d11).expect("start d11 host");
    host_d11
        .harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_millis(80));
    let grant_d11 = admit_owner_grant(&host_d11);
    let mut client_d11 = InProcessProtocolClient::connect_local_owner(&host_d11).await;
    let sid_d11 = create_codex_session(&mut client_d11, &ws_d11).await;

    let mut big_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png.resize(2 * 1024 * 1024 + 64, 0x45);
    let big_id = "00d1100000000001".to_owned();
    host_d11
        .stage_ephemeral_blob_for_grant(
            &grant_d11,
            big_id.clone(),
            "image/png".to_owned(),
            big_png,
            i64::MAX / 2,
        )
        .await
        .expect("stage d11 big png");
    let blob_orig = blob_file_path(&blobs_dir_d11, &big_id).expect("orig blob path");
    assert!(blob_orig.is_file());

    client_d11
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_d11.clone(),
            text: "check delayed localImage cleanup".to_owned(),
            attachment_blob_ids: vec![big_id],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt d11");
    let (_, _, d11_term) = collect_until_turn_end(&mut client_d11, &sid_d11, WAIT).await;
    assert!(d11_term.delta.item_key.ends_with(":turn_end"));

    let d11_wire_text = std::fs::read_to_string(&wire_d11).expect("read d11 wire");
    let turn_line = d11_wire_text
        .lines()
        .find(|l| l.contains("\"method\":\"turn/start\""))
        .expect("d11 turn/start");
    let turn_val: Value = serde_json::from_str(turn_line).expect("parse turn/start");
    let staged_path = PathBuf::from(
        turn_val["params"]["input"][1]["path"]
            .as_str()
            .expect("staged localImage path"),
    );
    assert!(
        staged_path.starts_with(
            auriga_platform::paths::canonicalize_workspace_path(&data_dir_d11)
                .expect("physical host root")
                .join("runtime")
                .join("staged-attachments")
                .join("codex")
        ),
        "localImage 必须位于 <data_dir>/runtime/staged-attachments/codex/：{staged_path:?}"
    );

    let clean_dl = Instant::now() + Duration::from_secs(3);
    while staged_path.exists() && Instant::now() < clean_dl {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !staged_path.exists(),
        "回合结束后按缩时延迟必须自动清理 localImage 临时副本：{staged_path:?}"
    );
    assert!(blob_orig.is_file(), "回合临时图清理绝不能删除 blobs 正本");
    host_d11.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn issue461_codex_risk_errors_transparent_redaction_and_zero_circuit_breaker() {
    let tmp = TempTestDir::new("codex-461-risk");
    let _logger = install_test_logger(&tmp);
    let reg = mock_codex_registry(BTreeMap::from([(
        "AURIGA_MOCK_CODEX_THREAD_START_ERROR_SEQUENCE".to_owned(),
        "401,403,429,ok".to_owned(),
    )]));
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        reg,
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start risk host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. thread/start 阶段连续触发 401 / 403 / 429，验证准确分类映射，且第 4 次建连直通成功（零跨会话熔断）。
    for expected_cat in [
        ContractErrorCategory::HarnessAuthRequired,
        ContractErrorCategory::HarnessTosRestricted,
        ContractErrorCategory::HarnessQuotaExhausted,
    ] {
        let sid = create_codex_session(&mut client, &ws).await;
        let err = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: "trigger thread start error".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("thread/start risk error must bubble");
        assert_eq!(err.0, expected_cat);
        assert!(!err.1.contains("sk-codex-risk-secret"));
    }

    // 第 4 个会话在同一宿主/共享守护配置上立刻成功建连。
    let sid_ok = create_codex_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_ok.clone(),
            text: "healthy after thread_start errors".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("subsequent healthy session must pass");
    let (_, _, term_ok) = collect_until_turn_end(&mut client, &sid_ok, WAIT).await;
    assert!(term_ok.delta.item_key.ends_with(":turn_end"));

    // 2. turn/start RPC 阶段返回 401 / 403 / 429 错误，同样单次脱敏透传，不阻断后续正常回合。
    for (marker, expected_cat) in [
        ("[MOCK_RPC_401]", ContractErrorCategory::HarnessAuthRequired),
        (
            "[MOCK_RPC_403]",
            ContractErrorCategory::HarnessTosRestricted,
        ),
        (
            "[MOCK_RPC_429]",
            ContractErrorCategory::HarnessQuotaExhausted,
        ),
    ] {
        let err = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid_ok.clone(),
                text: format!("test {marker}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("turn/start risk rpc error must bubble");
        assert_eq!(err.0, expected_cat);
        assert!(!err.1.contains("sk-codex-risk-secret"));
        let (_, _, err_term) = collect_until_turn_end(&mut client, &sid_ok, WAIT).await;
        assert!(err_term.delta.item_key.ends_with(":error"));
        assert!(
            !err_term
                .delta
                .text_delta
                .as_deref()
                .unwrap_or("")
                .contains("sk-codex-risk-secret")
        );
    }

    // 3. 回合流式通知 TurnCompleted(Failed) 与 Error(willRetry: false) 携带 401 / 403 / 429 信号：
    //    既校验上层控制面流式 :error 零秘文脱敏输出，也直采 HarnessStreamEvent::Failed 校验精确 ContractErrorCategory。
    for (marker, expected_cat) in [
        (
            "[MOCK_TURN_FAILED_401]",
            ContractErrorCategory::HarnessAuthRequired,
        ),
        (
            "[MOCK_TURN_FAILED_403]",
            ContractErrorCategory::HarnessTosRestricted,
        ),
        (
            "[MOCK_ERROR_NOTIF_429]",
            ContractErrorCategory::HarnessQuotaExhausted,
        ),
    ] {
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid_ok.clone(),
                text: format!("stream {marker}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("accepted before stream failure");
        let (_, _, err_term) = collect_until_turn_end(&mut client, &sid_ok, WAIT).await;
        assert!(err_term.delta.item_key.ends_with(":error"));
        let err_msg = err_term.delta.text_delta.as_deref().unwrap_or("");
        assert!(!err_msg.contains("sk-codex-risk-secret"));
        match expected_cat {
            ContractErrorCategory::HarnessAuthRequired => {
                assert!(
                    err_msg.contains("401") || err_msg.contains("鉴权"),
                    "msg={err_msg}"
                );
            }
            ContractErrorCategory::HarnessTosRestricted => {
                assert!(
                    err_msg.contains("403") || err_msg.contains("策略") || err_msg.contains("合规"),
                    "msg={err_msg}"
                );
            }
            ContractErrorCategory::HarnessQuotaExhausted => {
                assert!(
                    err_msg.contains("429") || err_msg.contains("配额"),
                    "msg={err_msg}"
                );
            }
            _ => unreachable!(),
        }

        let mut opened = host
            .harness_adapter()
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                root_session_id: None,
            })
            .await
            .expect("direct start_session for stream category check");
        opened
            .handle
            .prompt(&format!("direct {marker}"), &[])
            .await
            .expect("direct prompt accepted");
        let mut saw_failed_cat = None;
        let dl = Instant::now() + WAIT;
        while Instant::now() < dl {
            let rem = dl.saturating_duration_since(Instant::now());
            if let Ok(Some(ev)) = tokio::time::timeout(rem, opened.events.recv()).await
                && let auriga_node::test_support::harness::HarnessStreamEvent::Failed {
                    category,
                    message,
                } = ev
            {
                assert!(!message.contains("sk-codex-risk-secret"));
                saw_failed_cat = Some(category);
                break;
            }
        }
        assert_eq!(saw_failed_cat, Some(expected_cat));
        let _ = opened.handle.shutdown().await;
    }

    // 4. 上述全套流式失败后，同一会话与新建会话均立即直通成功（零熔断锁死）。
    let sid_after = create_codex_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_after.clone(),
            text: "healthy after stream failures".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("healthy after stream failures");
    let (_, _, term_after) = collect_until_turn_end(&mut client, &sid_after, WAIT).await;
    assert!(term_after.delta.item_key.ends_with(":turn_end"));

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            "sk-codex-risk-secret-401",
            "sk-codex-risk-secret-403",
            "sk-codex-risk-secret-429",
            "sk-codex-risk-secret-rpc-401",
            "sk-codex-risk-secret-rpc-403",
            "sk-codex-risk-secret-rpc-429",
            "sk-codex-risk-secret-turn-401",
            "sk-codex-risk-secret-turn-403",
            "sk-codex-risk-secret-notif-429",
        ],
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn issue461_codex_runtime_config_override_retained_across_unload_and_daemon_idle_sleep() {
    // 只确认新订阅已受理。固定静默窗口会与本例缩短后的空闲卸载窗口交叠。
    async fn create_idle_session(client: &mut InProcessProtocolClient, workspace: &Path) -> String {
        let sid = create_unsubscribed_driver_session(client, workspace, "codex").await;
        let sub_id = format!("{SUBSCRIPTION}-{sid}");
        assert!(
            client
                .subscribe_cursor_confirmed(&sub_id, &sid, None)
                .await
                .is_none()
        );
        sid
    }

    // 空闲卸载现在会明确关闭时间线。核收上一条恢复订阅的终态后，再断言新会话静默挂接。
    async fn expect_idle_end(client: &mut InProcessProtocolClient, sid: &str) {
        let expected = format!("{SUBSCRIPTION}-resumed-{sid}");
        assert!(matches!(
            client.next_frame(Duration::from_secs(4)).await,
            Some(ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: auriga_protocol::SubscriptionCloseReason::StreamEnded,
            }) if subscription_id == expected
        ));
    }

    let tmp = TempTestDir::new("codex-461-retain");
    let wire_log = tmp.sub("wire.log");
    let thread_seq_file = tmp.sub("thread-seq.txt");
    let models_file = tmp.sub("models.json");
    std::fs::write(
        &models_file,
        serde_json::json!([
            {
                "id": "gpt-5.4",
                "isDefault": true,
                "supportedReasoningEfforts": [{ "reasoningEffort": "high" }]
            },
            {
                "id": "gpt-5.4-mini",
                "isDefault": false,
                "supportedReasoningEfforts": [{ "reasoningEffort": "medium" }]
            }
        ])
        .to_string(),
    )
    .expect("write models");

    let reg = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned()),
        (
            "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
            models_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            wire_log.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_THREAD_SEQ_FILE".to_owned(),
            thread_seq_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG".to_owned(),
            "1".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_RESUME_OBSERVED_MODEL".to_owned(),
            "gpt-5.4".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_RESUME_OBSERVED_SANDBOX".to_owned(),
            "workspaceWrite".to_owned(),
        ),
    ]));
    let (mut cfg, ws) = build_isolated_host_config(
        &tmp,
        reg,
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    cfg.idle_reclaim_override = Some(Duration::from_millis(140));
    cfg.shared_server_idle_reclaim_override = Some(Duration::from_millis(140));
    cfg.shared_daemon_idle_sleep_timeout =
        auriga_node::test_support::SharedDaemonIdleSleepOverride::After(Duration::from_millis(200));

    let host = HeadlessHost::start(cfg).expect("start retain host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 会话 1：运行期仅切换 model（切换后不发回合即等待空闲卸载 + 守护休眠），随后恢复发消息验证仅 model 保持、sandboxPolicy/approvalPolicy 严格为 null。
    let sid_model = create_idle_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_model.clone(),
            text: "turn-1-baseline".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 1");
    let (d1, _, _) = collect_until_turn_end(&mut client, &sid_model, WAIT).await;
    let pid1 = d1
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::AssistantMessage)
        .filter_map(|d| d.delta.text_delta.as_deref())
        .find_map(|txt| {
            txt.split("ok-pid=")
                .nth(1)
                .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
                .and_then(|num| num.parse::<u32>().ok())
        })
        .expect("parse mock daemon pid from ok-pid");

    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid_model.clone(),
                model: Some("gpt-5.4-mini".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("runtime update model only");

    wait_for_active_sessions_zero(&mut client, Duration::from_secs(4)).await;
    wait_until_pid_exited(
        host.process_registry(),
        pid1,
        Duration::from_secs(5),
        "issue461-daemon-idle-sleep-1",
    )
    .await;

    let last_model_stamp = d1.last().expect("turn 1 deltas").stamp;
    let _ = client
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-resumed-{sid_model}"),
            &sid_model,
            Some(StreamResumeCursor {
                generation: last_model_stamp.generation(),
                last_event_seq: last_model_stamp.event_seq().get(),
            }),
        )
        .await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_model.clone(),
            text: "turn-2-after-sleep".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt 2 after sleep");
    let (_, _, term2) = collect_until_turn_end(&mut client, &sid_model, WAIT).await;
    assert!(term2.delta.item_key.ends_with(":turn_end"));
    expect_idle_end(&mut client, &sid_model).await;

    // 会话 2：运行期仅切换 permissionMode，触发卸载后恢复，验证仅 sandboxPolicy 保持、model/approvalPolicy 严格为 null。
    let sid_mode = create_idle_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_mode.clone(),
            text: "mode-turn-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("mode prompt 1");
    let (mode_d1, _, _) = collect_until_turn_end(&mut client, &sid_mode, WAIT).await;
    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid_mode.clone(),
                model: None,
                permission_mode: Some("read-only".to_owned()),
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("runtime update mode only");
    wait_for_active_sessions_zero(&mut client, Duration::from_secs(4)).await;

    let mode_cursor_stamp = mode_d1.last().expect("mode turn 1 deltas").stamp;
    let _ = client
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-resumed-{sid_mode}"),
            &sid_mode,
            Some(StreamResumeCursor {
                generation: mode_cursor_stamp.generation(),
                last_event_seq: mode_cursor_stamp.event_seq().get(),
            }),
        )
        .await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_mode.clone(),
            text: "mode-turn-2".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("mode prompt 2");
    let _ = collect_until_turn_end(&mut client, &sid_mode, WAIT).await;
    expect_idle_end(&mut client, &sid_mode).await;

    // 会话 3（对照组）：纯未修改会话，经历卸载 + resume（即使 resume 返回 Observed model/sandbox）后 turn/start 仍保持 100% 零覆写。
    let sid_clean = create_idle_session(&mut client, &ws).await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_clean.clone(),
            text: "clean-turn-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("clean prompt 1");
    let (clean_d1, _, _) = collect_until_turn_end(&mut client, &sid_clean, WAIT).await;
    wait_for_active_sessions_zero(&mut client, Duration::from_secs(4)).await;
    let last_clean_stamp = clean_d1.last().expect("clean turn 1 deltas").stamp;
    let _ = client
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-resumed-{sid_clean}"),
            &sid_clean,
            Some(StreamResumeCursor {
                generation: last_clean_stamp.generation(),
                last_event_seq: last_clean_stamp.event_seq().get(),
            }),
        )
        .await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_clean.clone(),
            text: "clean-turn-2".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("clean prompt 2");
    let _ = collect_until_turn_end(&mut client, &sid_clean, WAIT).await;

    // 校验线缆级 OBSERVED_TURN_CONFIG 精确语义（总共 6 次 turn/start：turn 2=仅model, turn 4=仅sandbox, turn 6=全null）。
    let wire_text = std::fs::read_to_string(&wire_log).expect("read wire log");
    let observed_turns: Vec<Value> = wire_text
        .lines()
        .filter_map(|line| line.strip_prefix("OBSERVED_TURN_CONFIG="))
        .map(|raw| serde_json::from_str::<Value>(raw).expect("parse turn obs"))
        .collect();
    assert_eq!(observed_turns.len(), 6, "expected 6 turns: {wire_text}");
    // turn 1 (sid_model baseline): 全 null
    assert!(observed_turns[0]["model"].is_null());
    assert!(observed_turns[0]["sandboxPolicy"].is_null());
    assert!(observed_turns[0]["approvalPolicy"].is_null());
    // turn 2 (sid_model after sleep): 仅 model == "gpt-5.4-mini"
    assert_eq!(observed_turns[1]["model"], "gpt-5.4-mini");
    assert!(observed_turns[1]["sandboxPolicy"].is_null());
    assert!(observed_turns[1]["approvalPolicy"].is_null());
    // turn 3 (sid_mode baseline): 全 null
    assert!(observed_turns[2]["model"].is_null());
    assert!(observed_turns[2]["sandboxPolicy"].is_null());
    assert!(observed_turns[2]["approvalPolicy"].is_null());
    // turn 4 (sid_mode after unload): 仅 sandboxPolicy == readOnly
    assert!(observed_turns[3]["model"].is_null());
    assert_eq!(observed_turns[3]["sandboxPolicy"]["type"], "readOnly");
    assert!(observed_turns[3]["approvalPolicy"].is_null());
    // turn 5 & 6 (sid_clean before & after unload): 100% 零覆写
    for idx in [4, 5] {
        assert!(observed_turns[idx]["model"].is_null());
        assert!(observed_turns[idx]["sandboxPolicy"].is_null());
        assert!(observed_turns[idx]["approvalPolicy"].is_null());
    }

    // 验证归档彻底清除内存保留状态（归档 -> 取消归档 -> 恢复发消息不再携带旧运行期覆写），以及硬删除彻底移除。
    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: sid_model.clone(),
            archived: true,
            cleanup_worktree: false,
        }))
        .await
        .expect("archive sid_model");
    wait_for_active_sessions_zero(&mut client, Duration::from_secs(4)).await;
    client
        .send_command(CommandPayload::SessionArchive(SessionArchiveParams {
            session_id: sid_model.clone(),
            archived: false,
            cleanup_worktree: false,
        }))
        .await
        .expect("unarchive sid_model");
    let _ = client
        .subscribe_cursor(
            &format!("{SUBSCRIPTION}-after-arch-{sid_model}"),
            &sid_model,
            None,
        )
        .await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_model.clone(),
            text: "turn-after-archive-reset".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt after unarchive");
    let _ = collect_until_turn_end(&mut client, &sid_model, WAIT).await;

    let wire_after_arch = std::fs::read_to_string(&wire_log).expect("read wire log after arch");
    let turns_after_arch: Vec<Value> = wire_after_arch
        .lines()
        .filter_map(|line| line.strip_prefix("OBSERVED_TURN_CONFIG="))
        .map(|raw| serde_json::from_str::<Value>(raw).expect("parse turn obs after arch"))
        .collect();
    assert_eq!(
        turns_after_arch.len(),
        7,
        "expected 7 turns: {wire_after_arch}"
    );
    assert!(turns_after_arch[6]["model"].is_null());
    assert!(turns_after_arch[6]["sandboxPolicy"].is_null());
    assert!(turns_after_arch[6]["approvalPolicy"].is_null());

    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_mode.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete sid_mode");
    let CommandResponse::SessionList(list_after_del) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("list after delete")
    else {
        panic!("expected SessionList");
    };
    assert!(
        !list_after_del
            .sessions
            .iter()
            .any(|s| s.session_id == sid_mode),
        "硬删除后会话不得再出现在列表中"
    );

    drop(client);
    host.shutdown().await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn issue461_codex_dynamic_supported_efforts_and_honest_empty_state() {
    let tmp = TempTestDir::new("codex-461-efforts");
    let models_file = tmp.sub("models.json");
    std::fs::write(
        &models_file,
        serde_json::json!([
            {
                "id": "codex-custom-model",
                "isDefault": true,
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "minimal" },
                    { "reasoningEffort": "turbo" }
                ]
            },
            {
                "id": "hidden-model",
                "hidden": true,
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "xhigh" }
                ]
            }
        ])
        .to_string(),
    )
    .expect("write custom efforts");

    let reg = mock_codex_registry(BTreeMap::from([
        ("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned()),
        (
            "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
            models_file.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        reg,
        Duration::from_secs(4),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start effort host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 通过 HarnessConfigList 刷新真实 model/list 能力，确认不包含隐藏模型的 xhigh。
    let CommandResponse::HarnessConfigList(cfg_list) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("harness_config_list")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_cfg = cfg_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item");
    assert!(codex_cfg.capabilities.supports_effort);
    assert_eq!(
        codex_cfg.capabilities.supported_efforts,
        vec!["minimal", "turbo"]
    );

    let sid = create_codex_session(&mut client, &ws).await;
    let rejected_xhigh = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "should reject unlisted effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("xhigh".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("xhigh not in supported_efforts must return InvalidRequest");
    assert_eq!(rejected_xhigh.0, ContractErrorCategory::InvalidRequest);

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "accept custom effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("turbo".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("custom supported effort must pass");
    let _ = collect_until_turn_end(&mut client, &sid, WAIT).await;

    // 2. 删除旧会话后更新模型列表为全未声明推理强度并触发世代重建，验证诚实返回 supports_effort: false / supported_efforts: []。
    client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid,
            cleanup_worktree: false,
        }))
        .await
        .expect("delete sid before daemon generation bump");
    std::fs::write(
        &models_file,
        serde_json::json!([
            {
                "id": "codex-no-effort",
                "isDefault": true
            }
        ])
        .to_string(),
    )
    .expect("write empty efforts");
    host.harness_adapter().set_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
                    models_file.to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    let CommandResponse::HarnessConfigList(cfg_empty) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("harness_config_list empty efforts")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_empty = cfg_empty
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex empty item");
    assert!(!codex_empty.capabilities.supports_effort);
    assert!(codex_empty.capabilities.supported_efforts.is_empty());

    let sid_empty = create_codex_session(&mut client, &ws).await;
    let err_unsup = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_empty,
            text: "reject effort when unsupported".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("low".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("effort must be rejected as CapabilityUnsupported when empty");
    assert_eq!(err_unsup.0, ContractErrorCategory::CapabilityUnsupported);

    drop(client);
    host.shutdown().await;
}

#[tokio::test]
async fn acp_061_codex_boundary_flags_and_undeclared_options_rejected() {
    let tmp = TempTestDir::new("codex-061-opts");
    let wire_log = tmp.sub("codex-061-wire.jsonl");
    let (cfg, ws) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(5),
        Duration::from_secs(6),
        None,
        Duration::from_millis(500),
    );
    let host = HeadlessHost::start(cfg).expect("start Host for codex options check");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 核对 HarnessConfigList 返回 Codex 完整 6 个能力边界位与空 option_descriptors。
    let CommandResponse::HarnessConfigList(cfg_list) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("harness_config_list")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_cfg = cfg_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item");
    assert!(codex_cfg.capabilities.supports_interactive_approval);
    assert!(codex_cfg.capabilities.supports_elicitation);
    assert!(codex_cfg.capabilities.supports_native_resume);
    assert!(codex_cfg.capabilities.supports_external_sessions);
    assert!(codex_cfg.capabilities.supports_external_preview);
    assert!(codex_cfg.capabilities.supports_image_attachments);
    assert!(codex_cfg.capabilities.option_descriptors.is_empty());

    // 2. 控制面针对 Codex 前置拒绝未声明的 sessionOptions 与 turnOptions（含冷态不触发 thread/start 或新增受管进程）。
    let pids_before_cold = managed_pids_in(host.process_registry());
    let create_err = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::from([("undeclared_opt".to_owned(), "1".to_owned())]),
        }))
        .await
        .expect_err("codex must reject undeclared session_options");
    assert_eq!(create_err.0, ContractErrorCategory::CapabilityUnsupported);

    let sid = create_codex_session(&mut client, &ws).await;
    let upd_err = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: sid.clone(),
                model: None,
                permission_mode: None,
                session_options: BTreeMap::from([("undeclared_opt".to_owned(), "2".to_owned())]),
            },
        ))
        .await
        .expect_err("codex cold SessionConfigUpdate must reject undeclared session_options");
    assert_eq!(upd_err.0, ContractErrorCategory::CapabilityUnsupported);

    let prompt_err = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid,
            text: "should not wake daemon".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: BTreeMap::from([("undeclared_turn".to_owned(), "3".to_owned())]),
        }))
        .await
        .expect_err("codex cold SessionPrompt must reject undeclared turn_options");
    assert_eq!(prompt_err.0, ContractErrorCategory::CapabilityUnsupported);
    assert_eq!(
        managed_pids_in(host.process_registry()),
        pids_before_cold,
        "冷态拦截未声明 Codex 扩展选项绝不能新增受管进程"
    );
    let wire_before_direct = std::fs::read_to_string(&wire_log).unwrap_or_default();
    assert!(
        !wire_before_direct.contains("\"thread/start\"")
            && !wire_before_direct.contains("\"turn/start\""),
        "冷态前置拦截未声明扩展选项绝不能触发 thread/start 或 turn/start：{wire_before_direct}"
    );

    // 3. 直调 CodexHarnessSessionHandle 兜底防线同样拒绝非空扩展选项。
    assert_codex_direct_handle_rejects_options(&host, &ws).await;

    drop(client);
    host.shutdown().await;
}

async fn assert_codex_direct_handle_rejects_options(host: &HeadlessHost, ws: &std::path::Path) {
    let opened = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("direct start codex");
    assert_eq!(
        opened
            .handle
            .set_session_config(&auriga_node::test_support::harness::SessionOptionPatch {
                session_options: BTreeMap::from([("undeclared_opt".to_owned(), "v".to_owned())]),
                ..auriga_node::test_support::harness::SessionOptionPatch::default()
            })
            .await,
        Err(auriga_node::test_support::harness::SessionConfigApplyError::unsupported())
    );
    assert_eq!(
        opened
            .handle
            .prompt_with_options(
                "direct",
                &[],
                &auriga_node::test_support::harness::TurnPromptOptions {
                    effort: None,
                    turn_options: BTreeMap::from([("undeclared_turn".to_owned(), "v".to_owned())]),
                },
            )
            .await,
        Err(ContractErrorCategory::CapabilityUnsupported)
    );
    let _ = opened.handle.shutdown().await;
}

use auriga_node::test_support::harness_adapter::TranscriptAttachmentGuard;

fn real_turn_error_category(message: Option<&str>) -> &'static str {
    match message {
        Some("Codex 回合鉴权失效，请检查本机登录状态") => "auth",
        Some("Codex 回合触发速率限制，请稍后重试") => "rate",
        Some("Codex 账户配额已耗尽") => "quota",
        Some("Codex 回合触发策略或合规限制") => "policy",
        _ => "unclassified",
    }
}

#[path = "support/harness_audit/mod.rs"]
mod harness_audit;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)]
async fn imb_012_sideband_attachments_guards_and_turn_cleanup_e2e() {
    use auriga_node::test_support::read_blob_range_from_dir;
    use auriga_platform::ipc::LocalOwnerStream;
    use auriga_protocol::sideband::BlobIngressResponse;
    use std::sync::atomic::AtomicBool;

    struct TimedIpcReader<'a>(&'a mut LocalOwnerStream);
    impl std::io::Read for TimedIpcReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0
                .read_with_timeout(buf, Duration::from_secs(5))?
                .ok_or_else(|| std::io::ErrorKind::TimedOut.into())
        }
    }

    let tmp = TempTestDir::new("imb-012-sideband");
    let wire_log = tmp.sub("imb12-wire.jsonl");
    let _log_guard = install_test_logger(&tmp);
    let (mut cfg, ws_a) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([
            ("AURIGA_MOCK_CODEX_MODE".to_owned(), "normal".to_owned()),
            (
                "AURIGA_MOCK_CODEX_LOG".to_owned(),
                wire_log.to_string_lossy().into_owned(),
            ),
        ])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    cfg.bind_local_ipc = true;
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().expect("current exe")]);
    let data_dir = cfg.paths.data_dir.clone();
    let blobs_dir = cfg.paths.blobs_dir.clone();
    let host = HeadlessHost::start(cfg).expect("start imb012 host");
    host.harness_adapter()
        .set_staged_attachment_cleanup_delay(Duration::from_millis(90));
    let owner_grant = admit_owner_grant(&host);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid_a = create_codex_session(&mut client, &ws_a).await;

    // 1) 本机旁路上传真实小图与大图，另模拟旁路半途断连（零落盘）。
    let upload_ipc = |id: &str, media: &str, body: &[u8]| {
        let mut s = LocalOwnerStream::connect(host.blob_ingress_endpoint()).expect("connect ipc");
        let meta = serde_json::json!({
            "blobId": id,
            "mediaType": media,
            "byteLen": body.len(),
        });
        let flag = AtomicBool::new(false);
        s.write_client_until(
            &auriga_protocol::encode_frame_bytes(&meta).expect("encode meta"),
            Instant::now() + WAIT,
            &flag,
        )
        .expect("write meta");
        s.write_client_until(body, Instant::now() + WAIT, &flag)
            .expect("write body");
        let resp: BlobIngressResponse = tokio::task::block_in_place(|| {
            auriga_protocol::read_frame(&mut TimedIpcReader(&mut s)).expect("decode resp")
        });
        assert!(resp.ok, "本机旁路上传 {id} 必须成功");
        resp.blob.expect("staged blob info")
    };

    let small_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR-small-imb12".to_vec();
    let mut big_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png.resize(2 * 1024 * 1024 + 128, 0x57);
    let plain_txt = b"plain-text-imb12".to_vec();
    let fake_svg = b"<svg><script>alert('imb12')</script></svg>".to_vec();
    let fake_html = b"<html><body>imb12-html</body></html>".to_vec();

    let id_small = "0012a00000000001";
    let id_big_r1 = "0012a00000000002";
    let id_big_r2 = "0012a00000000003";
    let id_txt = "0012a00000000004";
    let id_svg = "0012a00000000005";
    let id_html = "0012a00000000006";
    let id_aborted = "0012a00000000007";

    let info_small = upload_ipc(id_small, "image/png", &small_png);
    assert_eq!(info_small.owner_client_id, "local:owner");
    let _ = upload_ipc(id_big_r1, "image/png", &big_png);
    let _ = upload_ipc(id_big_r2, "image/png", &big_png);
    let _ = upload_ipc(id_txt, "text/plain", &plain_txt);
    let _ = upload_ipc(id_svg, "image/png", &fake_svg);
    let _ = upload_ipc(id_html, "image/png", &fake_html);

    // 模拟本机旁路发送元数据后不发正文即断开：绝不落盘。
    {
        let mut s = LocalOwnerStream::connect(host.blob_ingress_endpoint()).expect("connect abort");
        let meta = serde_json::json!({
            "blobId": id_aborted,
            "mediaType": "image/png",
            "byteLen": 1024,
        });
        let flag = AtomicBool::new(false);
        s.write_client_until(
            &auriga_protocol::encode_frame_bytes(&meta).expect("encode abort meta"),
            Instant::now() + WAIT,
            &flag,
        )
        .expect("write abort meta");
        drop(s);
    }
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(
        !blob_file_path(&blobs_dir, id_aborted)
            .expect("aborted path")
            .exists(),
        "旁路中途断开不得落盘残缺附件"
    );

    // 2) 分段 blob_read 校验（含 Range 切片与 tz-* 隔离拒绝）。
    let range_res = read_blob_range_from_dir(&blobs_dir, id_big_r1, Some("bytes=0-15"));
    assert!(
        matches!(
            range_res,
            Ok(auriga_node::test_support::BlobReadOutcome::Found {
                status: 206,
                ref body,
                ..
            }) if body.as_slice() == &big_png[..16]
        ),
        "分段 blob_read 必须精确返回 206 与前 16 字节：{range_res:?}"
    );
    assert!(
        matches!(
            read_blob_range_from_dir(&blobs_dir, "tz-0000000000000001", None),
            Ok(auriga_node::test_support::BlobReadOutcome::NotFound)
        ),
        "内部保留 tz-* 标识必须对下行 blob_read 隔离"
    );

    // 3) 跨根、未转正、cm-*、tz-* 保留前缀均在出站前拒绝，且零新增下行。
    let ws_b = tmp.sub("workspace-b-imb12");
    std::fs::create_dir_all(&ws_b).expect("ws_b");
    let sid_b = create_codex_session(&mut client, &ws_b).await;
    let id_cross = "0012b00000000001";
    let _ = upload_ipc(id_cross, "image/png", &small_png);
    host.claim_for_grant_for_test(&owner_grant, &[id_cross.to_owned()], &sid_b, 1000)
        .expect("claim cross to sid_b");

    let wire_before_reject = std::fs::read_to_string(&wire_log).unwrap_or_default();
    for bad_id in [
        id_cross,
        "0012missing000001",
        "cm-0000000000000001",
        "tz-0000000000000001",
    ] {
        let err = client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid_a.clone(),
                text: format!("reject-{bad_id}"),
                attachment_blob_ids: vec![bad_id.to_owned()],
                effort: None,
                turn_options: BTreeMap::new(),
            }))
            .await
            .expect_err("非法归属或保留前缀附件必须出站前拒绝");
        assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    }
    let wire_after_reject = std::fs::read_to_string(&wire_log).unwrap_or_default();
    let _ = &wire_before_reject;
    assert!(
        !wire_after_reject.contains("\"method\":\"turn/start\"")
            && !wire_after_reject.contains("reject-"),
        "全部非法附件在校验阶段即被拒绝，绝不可下发任何 turn/start 或非法附件内容：{wire_after_reject}"
    );

    // 4) 第 1 轮：连发小图、大图、纯文本、伪装 SVG 与 HTML，核对线缆形态、受控暂存路径与正本保护。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "imb12-round-1".to_owned(),
            attachment_blob_ids: vec![
                id_small.to_owned(),
                id_big_r1.to_owned(),
                id_txt.to_owned(),
                id_svg.to_owned(),
                id_html.to_owned(),
            ],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .expect("round 1 prompt");
    let (_, _, term1) = collect_until_turn_end(&mut client, &sid_a, WAIT).await;
    assert!(term1.delta.item_key.ends_with(":turn_end"));

    let wire_after_r1 = std::fs::read_to_string(&wire_log).expect("wire r1");
    let r1_line = wire_after_r1
        .lines()
        .rfind(|l| l.contains("\"method\":\"turn/start\"") && l.contains("imb12-round-1"))
        .expect("r1 turn/start");
    let r1_json: Value = serde_json::from_str(r1_line).expect("parse r1");
    let inputs = r1_json["params"]["input"].as_array().expect("inputs");
    assert_eq!(inputs[0]["type"], "text");
    assert_eq!(inputs[1]["type"], "image");
    assert!(
        inputs[1]["url"]
            .as_str()
            .is_some_and(|u| u.starts_with("data:image/png;base64,"))
    );
    assert_eq!(inputs[2]["type"], "localImage");
    let staged_r1 = PathBuf::from(inputs[2]["path"].as_str().expect("staged_r1 path"));
    assert_staged_attachment(&host, &staged_r1, id_big_r1);
    assert!(
        !staged_r1.starts_with(&ws_a),
        "大图暂存副本绝不可落在工作区目录内"
    );
    // 纯文本、伪装 SVG、伪装 HTML 均降级为 text，绝不伪装成 image/localImage。
    assert_eq!(inputs[3]["type"], "text");
    assert_eq!(inputs[4]["type"], "text");
    assert_eq!(inputs[5]["type"], "text");

    // 改写交付副本（若存在）绝不影响永久 blobs 正本。
    let perm_r1 = blob_file_path(&blobs_dir, id_big_r1).expect("perm r1");
    if staged_r1.exists() {
        let _ = std::fs::write(&staged_r1, b"mutated-copy");
    }
    assert_eq!(
        std::fs::read(&perm_r1).expect("read perm r1"),
        big_png,
        "修改交付副本绝不可损坏永久 Blob 正本"
    );

    // 5) 第 2 轮独立大图回合：验证两轮各自独立延迟清理且不串轮。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_a.clone(),
            text: "imb12-round-2".to_owned(),
            attachment_blob_ids: vec![id_big_r2.to_owned()],
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .expect("round 2 prompt");
    let (_, _, term2) = collect_until_turn_end(&mut client, &sid_a, WAIT).await;
    assert!(term2.delta.item_key.ends_with(":turn_end"));

    let wire_after_r2 = std::fs::read_to_string(&wire_log).expect("wire r2");
    let r2_line = wire_after_r2
        .lines()
        .rfind(|l| l.contains("\"method\":\"turn/start\"") && l.contains("imb12-round-2"))
        .expect("r2 turn/start");
    let r2_json: Value = serde_json::from_str(r2_line).expect("parse r2");
    let staged_r2 = PathBuf::from(
        r2_json["params"]["input"][1]["path"]
            .as_str()
            .expect("staged_r2 path"),
    );
    assert_ne!(staged_r1, staged_r2, "两轮大图暂存副本路径必须严格独立");

    let clean_deadline = Instant::now() + WAIT;
    while Instant::now() < clean_deadline && (staged_r1.exists() || staged_r2.exists()) {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(
        !staged_r1.exists() && !staged_r2.exists(),
        "两轮结束后经过缩时宽限必须均已独立清理"
    );
    assert_eq!(std::fs::read(&perm_r1).expect("perm r1 survives"), big_png);
    let perm_r2 = blob_file_path(&blobs_dir, id_big_r2).expect("perm r2");
    assert_eq!(std::fs::read(&perm_r2).expect("perm r2 survives"), big_png);

    drop(client);
    host.shutdown().await;
    assert!(managed_pids_in(host.process_registry()).is_empty());

    // 6) 停机后植入新/旧版暂存孤儿并持锁重启，验证冷启动只清扫受控孤儿、完好保留永久正本。
    let orphan_new = data_dir.join("runtime/staged-attachments/codex/s-999-1-111/1-orphan.png");
    let orphan_old = data_dir.join("runtime/codex-attachments/s-999-2-222/1-old.png");
    for p in [&orphan_new, &orphan_old] {
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir orphan");
        std::fs::write(p, b"stale").expect("write orphan");
    }
    let (cfg2, _) = build_isolated_host_config(
        &tmp,
        mock_codex_registry(BTreeMap::from([(
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "normal".to_owned(),
        )])),
        Duration::from_secs(3),
        Duration::from_secs(3),
        None,
        Duration::from_millis(500),
    );
    let host2 = HeadlessHost::start(cfg2).expect("restart imb012 host2");
    assert!(
        !orphan_new.exists(),
        "重启持锁必须清扫新版 staged-attachments 孤儿"
    );
    assert!(
        !orphan_old.exists(),
        "重启持锁必须兼容清扫旧版 codex-attachments 孤儿"
    );
    assert_eq!(
        std::fs::read(&perm_r1).expect("perm r1 after restart"),
        big_png
    );
    assert_eq!(
        std::fs::read(&perm_r2).expect("perm r2 after restart"),
        big_png
    );
    host2.shutdown().await;
}
