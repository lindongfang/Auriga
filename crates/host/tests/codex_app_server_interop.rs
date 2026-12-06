//! 原生 `codex app-server`（`stdio` v2）确定性集成验收套件与本机真实 L6 探针（覆盖 `ACP-034`..`ACP-038`）。

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_contract::{
    ApprovalCardPayload, ApprovalCardStatus, ClientKind, CommandPayload, CommandResponse,
    ContractErrorCategory, CursorStreamFrame, DriverTrackWire, EmptyCommandParams,
    ExternalSessionPromptParams, FileDiffChangeKind, HelloFrame, PermissionDecisionInput,
    ReviewTargetWire, ServerFrame, SessionCancelParams, SessionCreateParams, SessionForkParams,
    SessionHistoryPageParams, SessionPromptParams, SessionRevertParams, SessionReviewParams,
    SessionSteerParams, SubagentStatus, TimelineDelta, TimelineItemKind, TurnPageDirectionWire,
};
use auriga_control_plane::domain::trust::{ConnectionGrant, LocalPeerEvidence, OsUserId};
use auriga_control_plane::ports::control_store::{ApprovalAuditDecision, ControlStore};
use auriga_control_plane::ports::harness::{HarnessLaunchSpec, HarnessPort};
use auriga_harness_driver::{
    CodexAppServerLaunchConfig, CodexServerNotification, DriverError, ThreadDeleteParams,
    ThreadForkParams, ThreadReadParams, ThreadRevertParams, ThreadStartParams, TurnStartParams,
    connect_codex_app_server,
};
use auriga_host::harness_adapter::blob_bridge::{AttachmentAccessGuard, TranscriptAttachmentGuard};
use auriga_host::harness_adapter::drivers::codex_app_server_backend::{
    CODEX_NATIVE_SESSION_PREFIX, decode_codex_native_id, encode_codex_native_id,
    resolve_codex_native_command,
};
use auriga_host::harness_adapter::spi::DriverTrack;
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter};
use auriga_host::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_host::{BlobReadOutcome, HeadlessHost, HeadlessHostConfig, read_blob_range_from_dir};
use auriga_platform::HostPaths;
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::current_os_user_id;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_transcript::blob_file_path;
use serde_json::Value;
use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, find_mock_acp_exe,
    live_os_process_ids,
};

type Delta = CursorStreamFrame<TimelineDelta>;
const SUBSCRIPTION: &str = "codex-app-server-cursor";
const WAIT: Duration = Duration::from_secs(8);

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in std::fs::read_dir(deps_dir)
        .expect("read deps_dir")
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_codex_app_server-") {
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
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p).expect(
        "未在 target deps 找到 mock_codex_app_server 可执行文件（请用 cargo test -p auriga-host 运行）",
    )
}

fn mock_codex_registry(env_overrides: BTreeMap<String, String>) -> HarnessRegistryConfig {
    let mut full_env = env_overrides;
    full_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    let mut cfg = HarnessRegistryConfig::new();
    cfg.register_native(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: full_env,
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
    let mut cfg = HeadlessHostConfig::for_paths(paths);
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = request_timeout;
    cfg.harness_turn_idle_timeout = turn_idle_timeout;
    cfg.harness_approval_timeout = approval_timeout;
    cfg.harness_soft_cancel_grace_timeout = soft_cancel_grace_timeout;
    cfg.login_env_provider = Some(Arc::new(auriga_host::login_env::LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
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
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create codex session")
    else {
        panic!("expected SessionCreate");
    };
    assert!(
        client
            .subscribe_cursor(SUBSCRIPTION, &created.session_id, None)
            .await
            .is_none()
    );
    created.session_id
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
    .with_external_read_warmer_ttl(Duration::from_millis(600));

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

    let recorded = std::fs::read_to_string(&wire_log).expect("wire log");
    let init_count = recorded
        .lines()
        .filter(|l| l.contains("\"method\":\"initialize\""))
        .count();
    assert_eq!(init_count, 1, "只读池应复用同一条热连接：{recorded}");

    verify_acp035_direct_delete_and_resume(&adapter, &spec, &tmp).await;
    verify_acp035_delete_fallback_matrix(&adapter, &spec, &wire_log, &tmp).await;
}

async fn verify_acp035_direct_delete_and_resume(
    adapter: &HostHarnessAdapter,
    spec: &HarnessLaunchSpec,
    tmp: &TempTestDir,
) {
    // 0) 验证原生 thread/delete 直接成功（零 thread/archive 调用）及 thread/resume 恢复会话可用性。
    let wire_del_ok = tmp.sub("del-ok-wire.jsonl");
    adapter.set_native_command(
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
        },
    );
    assert!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .expect("thread/delete direct success")
    );
    let del_ok_log = std::fs::read_to_string(&wire_del_ok).expect("del ok wire log");
    assert!(del_ok_log.contains("\"thread/delete\""));
    assert!(!del_ok_log.contains("\"thread/archive\""));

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
            auriga_control_plane::ports::harness::HarnessStreamEvent::TurnFinished { .. }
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
}

async fn verify_acp035_delete_fallback_matrix(
    adapter: &HostHarnessAdapter,
    spec: &HarnessLaunchSpec,
    wire_log: &Path,
    tmp: &TempTestDir,
) {
    // 切为 delete_mode=archive_only 并更新命令世代以触发驱逐重建。
    adapter.set_native_command(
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
                    wire_log.to_string_lossy().into_owned(),
                ),
            ]),
        },
    );
    assert!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .expect("-32601 should fallback to thread/archive")
    );
    let recorded2 = std::fs::read_to_string(wire_log).expect("wire log 2");
    assert!(recorded2.contains("\"thread/delete\""));
    assert!(recorded2.contains("\"thread/archive\""));

    // 双双 -32601 => CapabilityUnsupported；非 -32601 => InternalUnavailable（绝不降级调 archive）。
    adapter.set_native_command(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                ("AURIGA_MOCK_DELETE_MODE".to_owned(), "none".to_owned()),
            ]),
        },
    );
    assert_eq!(
        adapter
            .delete_native_session(spec.clone(), "codex-thread:ext-thr-1".to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    let wire_del_err = tmp.sub("del-err-wire.jsonl");
    adapter.set_native_command(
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
    assert!(del_err_log.contains("\"thread/delete\""));
    assert!(
        !del_err_log.contains("\"thread/archive\""),
        "非 -32601 权限错误绝不允许降级调用 thread/archive：{del_err_log}"
    );
    adapter.shutdown().await;

    // 2) thread/start 紧邻到达的绑定根审批与未绑定越权审批原子分流。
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

async fn verify_acp036_grace_kill() {
    // 2) 软取消宽限期超期强杀受管进程树。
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
        "强杀前孙进程 {gc_pid} 必须处于受管进程树中"
    );
    client_kill
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_kill.clone(),
        }))
        .await
        .expect("cancel hang");
    let (_, _, kill_term) = collect_until_turn_end(&mut client_kill, &sid_kill, WAIT).await;
    assert!(kill_term.delta.item_key.ends_with(":error"));
    let kill_reap_dl = Instant::now() + Duration::from_secs(2);
    loop {
        let managed = host_kill.process_registry().is_pid_managed(gc_pid);
        let alive = live_os_process_ids().expect("pids").contains(&gc_pid);
        if !managed && !alive {
            break;
        }
        assert!(
            Instant::now() < kill_reap_dl,
            "超时强杀后孙进程 {gc_pid} 仍存活"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    host_kill.shutdown().await;

    // 3) 未绑定外部噪声绝不重置看门狗。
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
        Duration::from_millis(800),
        None,
        Duration::from_millis(500),
    );
    let host_noise = HeadlessHost::start(cfg_noise).expect("start noise");
    let mut client_noise = InProcessProtocolClient::connect_local_owner(&host_noise).await;
    let sid_noise = create_codex_session(&mut client_noise, &ws_noise).await;
    client_noise
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_noise.clone(),
            text: "noise".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("prompt noise");
    let (_, _, noise_term) = collect_until_turn_end(&mut client_noise, &sid_noise, WAIT).await;
    assert!(noise_term.delta.item_key.ends_with(":error"));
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
            attachment_blob_ids: vec![id_small, id_big, id_txt, id_svg],
            effort: None,
        }))
        .await
        .expect("deliver valid attachments");
    let (_, _, reason) = collect_until_turn_end(&mut client, &sid_a, WAIT).await;
    assert!(reason.delta.item_key.ends_with(":turn_end"));

    let wire_text = std::fs::read_to_string(&wire_log).expect("read wire");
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
    assert!(local_img_path.is_file());
    assert_eq!(
        local_img_path.extension().and_then(|e| e.to_str()),
        Some("png")
    );
    assert!(!local_img_path.starts_with(&ws_a));
    assert_eq!(inputs[3]["type"], "text");
    assert_eq!(inputs[4]["type"], "text");
    assert_ne!(inputs[4]["type"], "image");

    let temp_parent = local_img_path.parent().expect("temp parent").to_path_buf();
    host.shutdown().await;
    assert!(
        !temp_parent.exists(),
        "停机后受控临时目录 {temp_parent:?} 必须被彻底删除"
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
    host.transcript_store()
        .expect("store")
        .claim_for_session(
            std::slice::from_ref(&drop_blob_id),
            &sid,
            grant.client_id(),
            1000,
        )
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
        if let Some(auriga_control_plane::ports::harness::HarnessStreamEvent::TurnFinished {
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

    // 不显式调用 shutdown()，直接 Drop 会话句柄触发停机回收与受控只读临时目录清理。
    drop(opened);
    let clean_deadline = Instant::now() + Duration::from_secs(3);
    while drop_temp_dir.exists() && Instant::now() < clean_deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        !drop_temp_dir.exists(),
        "直接 Drop 会话句柄后受控只读临时目录 {} 必须被自动清理",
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
    let store = host.transcript_store().expect("transcript store");
    let small_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsmall".to_vec();
    let mut big_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    big_png.resize(2 * 1024 * 1024 + 64, 0x42);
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
    store
        .claim_for_session(
            std::slice::from_ref(&id_b),
            sid_b,
            owner_grant.client_id(),
            1000,
        )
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
        id_b,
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

#[tokio::test]
async fn acp_038_dual_track_routing_no_fallback_and_cross_track_isolation_e2e() {
    let tmp = TempTestDir::new("codex-038-route");
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("ws");
    let reg = ManagedProcessRegistry::new();

    let route_wire_log = tmp.sub("route-wire.jsonl");
    let mut cfg = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "error_on_thread_start".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            route_wire_log.to_string_lossy().into_owned(),
        ),
    ]));
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: PathBuf::from("/nonexistent-acp-should-never-run"),
            args: Vec::new(),
            env_overrides: BTreeMap::new(),
        },
    );
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&reg),
        cfg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(2),
    );

    let err = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: Some("sess-no-fallback".to_owned()),
        })
        .await
        .err();
    assert_eq!(err, Some(ContractErrorCategory::InternalUnavailable));
    let route_wire = std::fs::read_to_string(&route_wire_log).expect("route wire log");
    assert!(
        route_wire.contains("\"thread/start\""),
        "必须确认真实走到原生 thread/start 报错且未回退 ACP：{route_wire}"
    );

    adapter.set_track("codex", DriverTrack::StandardAcp);
    assert_eq!(
        adapter
            .delete_native_session(
                HarnessLaunchSpec {
                    harness_id: "codex".to_owned(),
                    workspace_path: ws.to_string_lossy().into_owned(),
                    root_session_id: None,
                },
                "codex-thread:t-999".to_owned(),
            )
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    adapter.set_track("codex", DriverTrack::Native);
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

    let tmp = TempTestDir::new("codex-l6-lifecycle");
    let _log_guard = install_test_logger(&tmp);
    let mut cfg_reg = HarnessRegistryConfig::new();
    cfg_reg.register_native("codex", resolved.clone());

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(15),
        Duration::from_secs(30),
        None,
        Duration::from_secs(2),
    );
    host_cfg.login_env_provider = Some(Arc::new(auriga_host::login_env::LoginEnvProvider::ready(
        login_env.clone(),
    )));
    let host = HeadlessHost::start(host_cfg).expect("start L6 host");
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

    let tmp = TempTestDir::new("codex-l6-turn");
    let _log_guard = install_test_logger(&tmp);
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let default_cfg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&default_cfg, "codex", &login_env)
        .expect("L6 回合探针前提缺失：PATH 中未发现 codex");
    let mut cfg_reg = HarnessRegistryConfig::new();
    cfg_reg.register_native("codex", resolved);
    let cleanup_reg = cfg_reg.clone();

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(20),
        Duration::from_secs(60),
        None,
        Duration::from_secs(3),
    );
    host_cfg.login_env_provider = Some(Arc::new(auriga_host::login_env::LoginEnvProvider::ready(
        login_env.clone(),
    )));
    let host = HeadlessHost::start(host_cfg).expect("start L6 turn host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_codex_session(&mut client, &ws).await;
    let sentinel = "AURIGA_L6_PROMPT_SENTINEL_991";
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: format!("Reply with exactly one word: OK. Reference: {sentinel}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("submit real turn");
    let (deltas, _, reason) =
        collect_until_turn_end(&mut client, &sid, Duration::from_secs(45)).await;
    assert!(reason.delta.item_key.ends_with(":turn_end"));
    let text: String = deltas
        .iter()
        .filter(|d| d.delta.kind == TimelineItemKind::AssistantMessage)
        .filter_map(|d| d.delta.text_delta.as_deref())
        .collect();
    assert!(!text.trim().is_empty());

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
        ManagedProcessRegistry::new(),
        cleanup_reg,
        login_env,
        Duration::from_secs(15),
    );
    let spec = HarnessLaunchSpec {
        harness_id: "codex".to_owned(),
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let preview = adapter
        .preview_external_session(spec.clone(), native_id.clone())
        .await
        .expect("real codex persisted thread/read(includeTurns: true)");
    assert!(
        preview
            .items
            .iter()
            .any(|e| e.kind == TimelineItemKind::UserPrompt)
            && preview
                .items
                .iter()
                .any(|e| e.kind == TimelineItemKind::AssistantMessage),
        "同步预览应包含用户与助手回合消息：{preview:?}"
    );
    let deleted = adapter
        .delete_native_session(spec, native_id)
        .await
        .expect("real codex thread/delete");
    assert!(deleted);
    adapter.shutdown().await;

    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[sentinel]);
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

    // 1. 零子进程能力声明校验（LocalAdminCli 查询 harness_config_list & host_doctor）。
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
        auriga_contract::AccessScope::LocalAdmin,
    )
    .await;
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
    assert!(!pi_cfg.capabilities.supports_steer);
    assert!(!log_file.exists(), "能力探测与列表绝不能拉起下行子进程");

    // 1b. HostDoctor（零子进程）与带探针的 HostHarnessAdapter::inspect_harness_doctor_entries(true) 校验。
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
    assert_eq!(doc_codex.capabilities, codex_cfg.capabilities);
    assert!(
        !log_file.exists(),
        "不开启探针的 HostDoctor 绝不能拉起子进程"
    );

    let mut doctor_probe_reg = HarnessRegistryConfig::new();
    doctor_probe_reg.register_native(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([(
                "AURIGA_HOST_TEST_MOCK_CODEX".to_owned(),
                "1".to_owned(),
            )]),
        },
    );
    let probe_adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        doctor_probe_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(5),
    );
    let probe_entries = probe_adapter.inspect_harness_doctor_entries(true).await;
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
        }))
        .await
        .expect("session_create")
    else {
        panic!("expected SessionCreate");
    };
    assert_eq!(created.capabilities, codex_cfg.capabilities);
    assert!(
        client
            .subscribe_cursor(SUBSCRIPTION, &created.session_id, None)
            .await
            .is_none()
    );

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "inspect lib".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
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
        }))
        .await
        .expect("create pi session")
    else {
        panic!("expected pi SessionCreate");
    };
    let pi_err_effort = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: pi_created.session_id.clone(),
            text: "should reject effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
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
    assert!(
        !pi_counters.exists(),
        "控制面拦截 pi 不支持能力前绝不能拉起 mock_acp_harness"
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
        },
    );
    let direct_pi_adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        pi_reg,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(5),
    );
    let opened_pi = direct_pi_adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "pi".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start mock acp session");
    let handle_effort_err = opened_pi
        .handle
        .prompt_with_effort("direct effort", &[], Some("high"))
        .await
        .expect_err("AcpBackend handle must reject Some(effort)");
    assert_eq!(
        handle_effort_err,
        ContractErrorCategory::CapabilityUnsupported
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
    cfg_reg.register_native("codex", resolved);
    let cleanup_reg = cfg_reg.clone();

    let (mut host_cfg, ws) = build_isolated_host_config(
        &tmp,
        cfg_reg,
        Duration::from_secs(20),
        Duration::from_secs(60),
        None,
        Duration::from_secs(3),
    );
    host_cfg.login_env_provider = Some(Arc::new(auriga_host::login_env::LoginEnvProvider::ready(
        login_env.clone(),
    )));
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
        }))
        .await
        .expect("create real codex session")
    else {
        panic!("expected SessionCreate");
    };
    assert!(created.capabilities.supports_fork);
    assert!(created.capabilities.supports_revert);
    assert!(
        client
            .subscribe_cursor(SUBSCRIPTION, &created.session_id, None)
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
    );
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
