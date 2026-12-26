//! Elicitation 多题结构化提问卡与单次裁决屏障端到端验收测试（ACP-045 / ACP-046 / SESS-031 / SESS-032）。

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::browser::ExternalBrowserPort;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::login_env::LoginEnvProvider;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_node::test_support::{LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::current_os_user_id;
use auriga_protocol::{
    AccessScope, ApprovalCardStatus, ClientKind, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceAssertion, DiagnosticNoticeKind, DiagnosticNoticePayload,
    ElicitationCardPayload, ElicitationCardStatus, ElicitationDecisionInput, ElicitationMode,
    ElicitationOpenUrlParams, ElicitationQuestionAnswerWire, ElicitationRespondParams,
    ElicitationRespondedResult, EmptyCommandParams, HelloFrame, PermissionDecisionInput,
    ServerFrame, SessionCancelParams, SessionCreateParams, SessionDeleteHardParams,
    SessionHistoryPageParams, SessionPromptParams, SubagentStatus, TimelineItemKind,
    TurnPageDirectionWire,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, live_os_process_ids, mock_harness_registry,
};

const WAIT: Duration = Duration::from_secs(12);
const ACP_OPT_SECRET_A: &str = "AURIGA_E2E_ELICIT_SECRET_OPT_A";
const ACP_OPT_SECRET_B: &str = "AURIGA_E2E_ELICIT_SECRET_OPT_B";
const ACP_AFTER_PERM_SECRET: &str = "AURIGA_E2E_AFTER_ELICIT_SECRET";
const ACP_HANG_SECRET: &str = "AURIGA_E2E_ELICIT_SECRET_HANG";
const CODEX_OPT_SECRET: &str = "AURIGA_E2E_CODEX_SECRET_OPT";
const CODEX_SUSPEND_SECRET: &str = "AURIGA_E2E_CODEX_SECRET_SUSPEND";
const CODEX_UNKNOWN_SECRET: &str = "AURIGA_E2E_CODEX_UNKNOWN_SECRET";
const E2E_NOTE_SECRET: &str = "AURIGA_E2E_ELICIT_SECRET_CUSTOM_NOTE_904";

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(SystemTime, PathBuf)> = None;

    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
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
            .unwrap_or(UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p)
        .expect("mock_codex_app_server executable not found")
}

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
    turn_idle_timeout: Duration,
) -> (HeadlessHostConfig, PathBuf) {
    let workspace = tmp.sub("workspace");
    fs::create_dir_all(&workspace).expect("create workspace");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = Duration::from_secs(5);
    cfg.harness_turn_idle_timeout = turn_idle_timeout;
    cfg.harness_approval_timeout = None;
    cfg.harness_soft_cancel_grace_timeout = Duration::from_millis(800);
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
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

fn admit_owner_grant(host: &HeadlessHost) -> auriga_node::test_support::ConnectionGrant {
    host.trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit owner")
}

async fn connect_local_admin(host: &HeadlessHost) -> InProcessProtocolClient {
    let admin_uid =
        OsUserId::new(current_os_user_id().expect("os user id")).expect("valid os user id");
    let grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(admin_uid),
        )
        .expect("admit LocalAdmin cli");
    InProcessProtocolClient::connect_pre_authorized(
        host,
        grant,
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await
}

async fn connect_remote_notifier(host: &HeadlessHost, device_id: &str) -> InProcessProtocolClient {
    let owner = admit_owner_grant(host);
    let admin = owner.admin_token().expect("owner admin token");
    host.trust_gate()
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: device_id.to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 901,
                },
                public_key: vec![7, 8, 9, 10],
            },
        )
        .expect("approve notifier pairing");
    let grant = host
        .trust_gate()
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: device_id.to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("admit remote notifier");
    InProcessProtocolClient::connect_pre_authorized(
        host,
        grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await
}

async fn create_and_subscribe_session(
    client: &mut InProcessProtocolClient,
    workspace: &Path,
    harness_id: &str,
    sub_id: &str,
) -> String {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: harness_id.to_owned(),
            title: Some(format!("elicit-e2e-{harness_id}")),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("SessionCreate")
    else {
        panic!("expected SessionCreate");
    };
    assert!(
        client
            .subscribe_cursor(sub_id, &created.session_id, None)
            .await
            .is_none()
    );
    created.session_id
}

async fn send_prompt(client: &mut InProcessProtocolClient, session_id: &str, text: &str) {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("SessionPrompt");
}

async fn respond_elicitation(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    elicitation_id: &str,
    decision: ElicitationDecisionInput,
) -> Result<ElicitationRespondedResult, (ContractErrorCategory, String)> {
    match client
        .send_command(CommandPayload::ElicitationRespond(
            ElicitationRespondParams {
                session_id: session_id.to_owned(),
                elicitation_id: elicitation_id.to_owned(),
                decision,
            },
        ))
        .await
    {
        Ok(CommandResponse::ElicitationRespond(res)) => Ok(res),
        Ok(other) => panic!("expected ElicitationRespond, got {other:?}"),
        Err(err) => Err(err),
    }
}

async fn respond_elicitation_with_id(
    client: &mut InProcessProtocolClient,
    req_id: &str,
    session_id: &str,
    elicitation_id: &str,
    decision: ElicitationDecisionInput,
) -> Result<ElicitationRespondedResult, (ContractErrorCategory, String)> {
    match client
        .send_command_with_id(
            req_id,
            CommandPayload::ElicitationRespond(ElicitationRespondParams {
                session_id: session_id.to_owned(),
                elicitation_id: elicitation_id.to_owned(),
                decision,
            }),
        )
        .await
    {
        Ok(CommandResponse::ElicitationRespond(res)) => Ok(res),
        Ok(other) => panic!("expected ElicitationRespond, got {other:?}"),
        Err(err) => Err(err),
    }
}

async fn wait_for_pending_elicitation(
    client: &mut InProcessProtocolClient,
    session_id: &str,
) -> ElicitationCardPayload {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
            && let Some(card) = d.delta.elicitation_card
            && card.status == ElicitationCardStatus::Pending
        {
            return card;
        }
    }
    panic!("timeout waiting for pending elicitation card on {session_id}");
}

/// 严格等待常规回合正常成功终态（`:turn_end`），严禁 `:error` 或 `:cancelled` 顶替成功。
async fn wait_for_turn_end_collecting(
    client: &mut InProcessProtocolClient,
    session_id: &str,
) -> (Vec<ElicitationCardPayload>, Vec<String>) {
    let deadline = Instant::now() + WAIT;
    let mut cards = Vec::new();
    let mut texts = Vec::new();
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
        {
            if let Some(card) = d.delta.elicitation_card {
                cards.push(card);
            }
            if let Some(text) = d.delta.text_delta {
                texts.push(text);
            }
            if d.delta.subagent_session_id.is_none() {
                assert!(
                    !d.delta.item_key.ends_with(":error")
                        && !d.delta.item_key.ends_with(":cancelled"),
                    "常规成功路径不得由错误或取消终态顶替：session={session_id} key={} texts={texts:?}",
                    d.delta.item_key
                );
                if d.delta.item_key.ends_with(":turn_end") {
                    return (cards, texts);
                }
            }
        }
    }
    panic!("timeout waiting for normal :turn_end on {session_id}");
}

/// 专用于显式取消场景的终态等待器（允许 `:cancelled` / `:turn_end` / `:error`）。
async fn wait_for_turn_cancelled_collecting(
    client: &mut InProcessProtocolClient,
    session_id: &str,
) -> (Vec<ElicitationCardPayload>, Vec<String>) {
    let deadline = Instant::now() + WAIT;
    let mut cards = Vec::new();
    let mut texts = Vec::new();
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
        {
            if let Some(card) = d.delta.elicitation_card {
                cards.push(card);
            }
            if let Some(text) = d.delta.text_delta {
                texts.push(text);
            }
            if d.delta.subagent_session_id.is_none()
                && (d.delta.item_key.ends_with(":cancelled")
                    || d.delta.item_key.ends_with(":turn_end")
                    || d.delta.item_key.ends_with(":error"))
            {
                return (cards, texts);
            }
        }
    }
    panic!("timeout waiting for cancelled turn terminal on {session_id}");
}

async fn query_history_elicitations(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    subagent_session_id: Option<&str>,
) -> Vec<ElicitationCardPayload> {
    let CommandResponse::SessionHistoryPage(page) = client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: session_id.to_owned(),
                generation: None,
                subagent_session_id: subagent_session_id.map(str::to_owned),
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("SessionHistoryPage")
    else {
        panic!("expected SessionHistoryPage");
    };
    page.items
        .into_iter()
        .filter(|item| item.kind == TimelineItemKind::ElicitationCard)
        .filter_map(|item| item.elicitation_card)
        .collect()
}

fn assert_control_db_zero_secret_occurrences(data_dir: &Path, forbidden_secrets: &[&str]) {
    for entry in fs::read_dir(data_dir).expect("read data_dir").flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.starts_with("control.db"))
        {
            let bytes = fs::read(&path).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            for secret in forbidden_secrets {
                assert!(
                    !text.contains(secret),
                    "control.db 文件 {} 中发现未脱敏违禁秘文 '{}'",
                    path.display(),
                    secret
                );
            }
        }
    }
}

async fn wait_for_pid_file(pid_file: &Path) -> u32 {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Ok(raw) = fs::read_to_string(pid_file)
            && let Ok(pid) = raw.trim().parse::<u32>()
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "pid file was not written");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

async fn assert_pid_reaped(pid: u32) {
    let reap_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if !live_os_process_ids()
            .expect("list os pids after shutdown")
            .contains(&pid)
        {
            return;
        }
        assert!(
            Instant::now() < reap_deadline,
            "grandchild process {pid} leaked after five-step shutdown"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn verify_acp044_happy_part(
    client: &mut InProcessProtocolClient,
    sid: &str,
    cap_init_file: &Path,
) -> String {
    send_prompt(client, sid, "[ELICIT_FORM_HAPPY] deploy").await;
    let card = wait_for_pending_elicitation(client, sid).await;
    assert_eq!(card.questions.len(), 2);
    let q_region = card
        .questions
        .iter()
        .find(|q| q.id == "region")
        .expect("region question");
    let q_features = card
        .questions
        .iter()
        .find(|q| q.id == "features")
        .expect("features question");
    assert!(!q_region.multi_select);
    assert!(q_features.multi_select);
    assert!(card.allow_custom_input);

    let init_raw = fs::read_to_string(cap_init_file).expect("read initialize capture");
    let last_init = init_raw.lines().last().unwrap_or(init_raw.trim());
    let init_params: Value = serde_json::from_str(last_init).expect("parse initialize");
    assert_eq!(
        init_params["capabilities"]["elicitation"]["form"],
        serde_json::json!({})
    );
    assert_eq!(
        init_params["capabilities"]["elicitation"]["url"],
        serde_json::json!({})
    );

    tokio::time::sleep(Duration::from_millis(2600)).await;
    let res = respond_elicitation(
        client,
        sid,
        &card.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: vec![
                ElicitationQuestionAnswerWire {
                    question_id: "region".to_owned(),
                    selected_option_ids: vec!["us-east".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "features".to_owned(),
                    selected_option_ids: vec!["metrics".to_owned(), "audit".to_owned()],
                },
            ],
            custom_note: Some(E2E_NOTE_SECRET.to_owned()),
        },
    )
    .await
    .expect("submit happy elicitation");
    assert_eq!(res.status, ElicitationCardStatus::Submitted);

    let deadline = Instant::now() + WAIT;
    let mut perm_answered = false;
    let mut final_texts = Vec::new();
    let mut saw_submitted_card = false;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(ec) = d.delta.elicitation_card
                && ec.elicitation_id == card.elicitation_id
                && ec.status == ElicitationCardStatus::Submitted
            {
                saw_submitted_card = true;
            }
            if let Some(appr) = d.delta.approval_card
                && !perm_answered
            {
                client
                    .approval_decide(
                        sid,
                        &appr.approval_id,
                        PermissionDecisionInput::Selected {
                            option_id: "allow_once".to_owned(),
                        },
                    )
                    .await
                    .expect("approve subsequent perm");
                perm_answered = true;
            }
            if let Some(text) = d.delta.text_delta {
                final_texts.push(text);
            }
            if d.delta.subagent_session_id.is_none() && d.delta.item_key.ends_with(":turn_end") {
                break;
            }
        }
    }
    assert!(saw_submitted_card);
    assert!(perm_answered);
    let combined = final_texts.concat();
    assert!(
        combined.contains("elicit-ok:accept:perm-selected")
            || combined.contains("elicit-ok:accept"),
        "unexpected happy text: {combined}"
    );
    card.elicitation_id
}

async fn verify_acp044_subagent_part(
    client: &mut InProcessProtocolClient,
    sid: &str,
    subagent_gate_file: &Path,
) {
    send_prompt(client, sid, "[ELICIT_SUBAGENT] child elicit").await;
    let mut saw_delegation = false;
    let mut first_child_card: Option<ElicitationCardPayload> = None;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(del) = d.delta.delegation
                && del.subagent_session_id == "sub-elicit-1"
                && del.status == SubagentStatus::Running
            {
                saw_delegation = true;
            }
            if let Some(ec) = d.delta.elicitation_card
                && ec.status == ElicitationCardStatus::Pending
            {
                assert!(
                    saw_delegation,
                    "subagent elicitation card must follow subagent_delegated publication"
                );
                assert_eq!(ec.subagent_session_id.as_deref(), Some("sub-elicit-1"));
                first_child_card = Some(ec);
                break;
            }
        }
    }
    let first_child = first_child_card.expect("first subagent card");
    respond_elicitation(
        client,
        sid,
        &first_child.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "choice".to_owned(),
                selected_option_ids: vec!["go".to_owned()],
            }],
            custom_note: None,
        },
    )
    .await
    .expect("submit first subagent elicitation");

    let second_child = wait_for_pending_elicitation(client, sid).await;
    assert_eq!(
        second_child.subagent_session_id.as_deref(),
        Some("sub-elicit-1")
    );
    fs::write(subagent_gate_file, "release").expect("write subagent finish gate");

    let (sub_cards, sub_texts) = wait_for_turn_end_collecting(client, sid).await;
    assert!(sub_texts.concat().contains("subagent-elicit-done"));
    assert!(
        sub_cards.iter().any(|c| {
            c.elicitation_id == second_child.elicitation_id
                && c.status == ElicitationCardStatus::Cancelled
        }),
        "second subagent card must transition to Cancelled on subagent_turn_finished"
    );
}

fn acp_045_registry(
    cap_init_file: &Path,
    elicit_log_file: &Path,
    subagent_gate_file: &Path,
) -> HarnessRegistryConfig {
    mock_harness_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CAPTURE_INITIALIZE_FILE".to_owned(),
            cap_init_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICITATION_LOG".to_owned(),
            elicit_log_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICIT_SUBAGENT_GATE_FILE".to_owned(),
            subagent_gate_file.to_string_lossy().into_owned(),
        ),
    ]))
}

#[tokio::test]
async fn acp_045_capabilities_normalization_subagent_and_invalid() {
    let tmp = TempTestDir::new("e2e-acp044");
    let _logger = install_test_logger(&tmp);
    let cap_init_file = tmp.sub("initialize_params.json");
    let elicit_log_file = tmp.sub("acp_elicit.log");
    let subagent_gate_file = tmp.sub("subagent_finish.gate");

    let registry = acp_045_registry(&cap_init_file, &elicit_log_file, &subagent_gate_file);
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_millis(1200));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut client, &ws, "mock", "sub-044").await;

    let happy_id = verify_acp044_happy_part(&mut client, &sid, &cap_init_file).await;

    send_prompt(&mut client, &sid, "[ELICIT_URL_AND_INVALID] test").await;
    let (invalid_cards, invalid_texts) = wait_for_turn_end_collecting(&mut client, &sid).await;
    assert!(
        invalid_cards.is_empty(),
        "blocked url/empty/blank sessionId requests must not surface cards"
    );
    assert!(
        invalid_texts
            .concat()
            .contains("invalid-modes:cancel:cancel:-32602:-32602:cancel"),
        "unexpected invalid modes text: {}",
        invalid_texts.concat()
    );
    let CommandResponse::SessionHistoryPage(blocked_hist) = client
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
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("query blocked notice history")
    else {
        panic!("expected SessionHistoryPage");
    };
    let blocked_notices: Vec<_> = blocked_hist
        .items
        .into_iter()
        .filter_map(|it| it.diagnostic_notice)
        .filter(|n| n.kind == DiagnosticNoticeKind::BlockedExternalUrlAuth)
        .collect();
    assert!(
        blocked_notices.len() >= 2,
        "dangerous url elicitation must emit BlockedExternalUrlAuth notices: {blocked_notices:?}"
    );
    for notice in &blocked_notices {
        assert!(!notice.summary.contains("AURIGA_E2E_BLOCKED_URL_SECRET"));
        assert!(!notice.summary.contains("javascript:"));
        assert!(!notice.summary.contains("evil.example"));
    }

    verify_acp044_subagent_part(&mut client, &sid, &subagent_gate_file).await;

    let mock_log = fs::read_to_string(&elicit_log_file).expect("read mock elicit log");
    assert!(mock_log.contains("happy_elicit_resp={\"action\":\"accept\""));
    assert!(mock_log.contains("subagent_finish_resp={\"action\":\"cancel\"}"));

    let history_cards = query_history_elicitations(&mut client, &sid, None).await;
    assert!(
        history_cards
            .iter()
            .any(|c| c.elicitation_id == happy_id && c.status == ElicitationCardStatus::Submitted)
    );

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            ACP_OPT_SECRET_A,
            ACP_OPT_SECRET_B,
            ACP_AFTER_PERM_SECRET,
            E2E_NOTE_SECRET,
        ],
    );
    assert_control_db_zero_secret_occurrences(
        &tmp.sub("data"),
        &[
            ACP_OPT_SECRET_A,
            ACP_OPT_SECRET_B,
            ACP_AFTER_PERM_SECRET,
            E2E_NOTE_SECRET,
        ],
    );
}

async fn wait_turn_end_approving_once(
    client: &mut InProcessProtocolClient,
    sid: &str,
    approve_option_id: &str,
) -> Vec<String> {
    let deadline = Instant::now() + WAIT;
    let mut perm_decided = false;
    let mut texts = Vec::new();
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(ref appr) = d.delta.approval_card
                && !perm_decided
                && appr.status == ApprovalCardStatus::Pending
            {
                client
                    .approval_decide(
                        sid,
                        &appr.approval_id,
                        PermissionDecisionInput::Selected {
                            option_id: approve_option_id.to_owned(),
                        },
                    )
                    .await
                    .expect("approve perm");
                perm_decided = true;
            }
            if let Some(ref text) = d.delta.text_delta {
                texts.push(text.clone());
            }
            assert!(
                !(d.delta.subagent_session_id.is_none() && d.delta.item_key.ends_with(":error")),
                "unexpected error before turn_end on {sid}: key={} text={:?}",
                d.delta.item_key,
                d.delta.text_delta
            );
            if d.delta.subagent_session_id.is_none() && d.delta.item_key.ends_with(":turn_end") {
                assert!(
                    perm_decided,
                    "expected subsequent approval card before turn_end"
                );
                return texts;
            }
        }
    }
    panic!("timeout waiting for turn_end with approval on {sid}");
}

async fn verify_acp045_codex_happy_part() {
    let tmp = TempTestDir::new("e2e-acp045-codex-happy");
    let _logger = install_test_logger(&tmp);
    let codex_log = tmp.sub("codex_wire.log");
    let registry = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "elicit_happy".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            codex_log.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_millis(1200));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start codex happy host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut client, &ws, "codex", "sub-045-a").await;

    send_prompt(&mut client, &sid, "ask structured user input").await;
    let card = wait_for_pending_elicitation(&mut client, &sid).await;
    assert_eq!(card.questions.len(), 2);
    assert_eq!(card.questions[0].id, "deploy_env");
    assert_eq!(card.questions[0].short_stem.as_deref(), Some("环境选择"));
    assert_eq!(card.questions[0].options[0].id, "opt_1");
    assert_eq!(card.questions[1].id, "confirm_mode");
    assert_eq!(card.questions[1].options[0].id, "dup");
    assert_eq!(card.questions[1].options[1].id, "dup#2");

    tokio::time::sleep(Duration::from_millis(2600)).await;
    respond_elicitation(
        &mut client,
        &sid,
        &card.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: vec![
                ElicitationQuestionAnswerWire {
                    question_id: "deploy_env".to_owned(),
                    selected_option_ids: vec!["opt_1".to_owned()],
                },
                ElicitationQuestionAnswerWire {
                    question_id: "confirm_mode".to_owned(),
                    selected_option_ids: vec!["dup#2".to_owned()],
                },
            ],
            custom_note: Some(E2E_NOTE_SECRET.to_owned()),
        },
    )
    .await
    .expect("submit codex elicitation");

    let texts = wait_turn_end_approving_once(&mut client, &sid, "accept").await;
    assert!(texts.concat().contains("codex-elicit-answered"));

    let raw_wire = fs::read_to_string(&codex_log).expect("read codex wire log");
    let answer_line = raw_wire
        .lines()
        .find(|line| line.contains("\"id\":9101") && line.contains("\"result\""))
        .expect("9101 response in codex wire log");
    let parsed: Value = serde_json::from_str(answer_line).expect("parse 9101 response");
    assert_eq!(
        parsed["result"]["answers"]["deploy_env"]["answers"],
        serde_json::json!([format!("Staging [{CODEX_OPT_SECRET}]"), E2E_NOTE_SECRET])
    );
    assert_eq!(
        parsed["result"]["answers"]["confirm_mode"]["answers"],
        serde_json::json!(["第二选项"])
    );

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[CODEX_OPT_SECRET, E2E_NOTE_SECRET]);
    assert_control_db_zero_secret_occurrences(
        &tmp.sub("data"),
        &[CODEX_OPT_SECRET, E2E_NOTE_SECRET],
    );
}

async fn verify_acp045_codex_subagent_and_resolved_part() {
    let tmp = TempTestDir::new("e2e-acp045-codex-sub");
    let codex_log = tmp.sub("codex_sub_wire.log");
    let registry = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "elicit_subagent_and_unbound_and_resolved".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".to_owned(),
            codex_log.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_secs(3));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start codex sub host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut client, &ws, "codex", "sub-045-b").await;

    send_prompt(&mut client, &sid, "subagent and resolved").await;
    let mut saw_resolved_pending = false;
    let mut saw_resolved_cancelled = false;
    let mut live_card: Option<ElicitationCardPayload> = None;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
            && let Some(card) = d.delta.elicitation_card
        {
            assert_ne!(
                card.questions[0].id, "q_rogue",
                "unbound thread request must never surface"
            );
            assert_eq!(
                card.subagent_session_id.as_deref(),
                Some("codex-elicit-child-1")
            );
            if card.questions[0].id == "q_res" {
                if card.status == ElicitationCardStatus::Pending {
                    saw_resolved_pending = true;
                } else if card.status == ElicitationCardStatus::Cancelled {
                    saw_resolved_cancelled = true;
                }
            } else if card.questions[0].id == "q_live"
                && card.status == ElicitationCardStatus::Pending
            {
                live_card = Some(card);
                if saw_resolved_cancelled {
                    break;
                }
            }
        }
    }
    assert!(saw_resolved_pending && saw_resolved_cancelled);
    let live = live_card.expect("live child user input card");
    respond_elicitation(
        &mut client,
        &sid,
        &live.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: Vec::new(),
            custom_note: Some("subagent-note".to_owned()),
        },
    )
    .await
    .expect("submit child user input");

    let (_, texts) = wait_for_turn_end_collecting(&mut client, &sid).await;
    assert!(texts.concat().contains("codex-subagent-elicit-complete"));

    let wire = fs::read_to_string(&codex_log).expect("read codex sub wire");
    assert!(
        wire.lines()
            .any(|l| l.contains("\"id\":\"rogue-ui-1\"") && l.contains("\"answers\":{}")),
        "rogue thread must receive immediate empty answers"
    );

    drop(client);
    host.shutdown().await;
}

async fn verify_acp045_peer_cancel_watchdog_part() {
    let tmp = TempTestDir::new("e2e-acp045-peer-cancel");
    let registry = mock_harness_registry(BTreeMap::new());
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_millis(1200));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start acp peer cancel host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut client, &ws, "mock", "sub-045-c").await;

    send_prompt(&mut client, &sid, "[ELICIT_PEER_CANCEL] concurrent").await;
    let mut perm_id: Option<String> = None;
    let mut elicit_cancelled = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline && !(perm_id.is_some() && elicit_cancelled) {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == sid
        {
            if let Some(appr) = d.delta.approval_card {
                perm_id = Some(appr.approval_id);
            }
            if let Some(ec) = d.delta.elicitation_card
                && ec.status == ElicitationCardStatus::Cancelled
            {
                elicit_cancelled = true;
            }
        }
    }
    assert!(elicit_cancelled);
    let appr_id = perm_id.expect("concurrent approval must stay open");
    tokio::time::sleep(Duration::from_millis(2600)).await;
    client
        .approval_decide(
            &sid,
            &appr_id,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        )
        .await
        .expect("approve remaining permission");
    let (_, texts) = wait_for_turn_end_collecting(&mut client, &sid).await;
    assert!(texts.concat().contains("peer-cancelled:cancel"));

    drop(client);
    host.shutdown().await;
}

#[tokio::test]
async fn acp_046_codex_user_input_and_peer_cancel_watchdog() {
    verify_acp045_codex_happy_part().await;
    verify_acp045_codex_subagent_and_resolved_part().await;
    verify_acp045_peer_cancel_watchdog_part().await;
    verify_acp046_idle_warning_cleared_by_elicitation_and_crash_cleanup().await;
    verify_acp046_codex_idle_warning_rearm_peer_resolved_and_crash_cleanup().await;
}

async fn wait_for_idle_warning_state(
    owner: &mut InProcessProtocolClient,
    sid: &str,
    expect_present: bool,
    timeout: Duration,
    context: &str,
) -> Instant {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let sum = owner.read_summary(sid).await;
        if sum.idle_warning.is_some() == expect_present {
            return Instant::now();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout waiting for idle_warning.is_some()=={expect_present} ({context})");
}

async fn wait_for_last_pid_in_file(path: &Path) -> u32 {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Ok(raw) = fs::read_to_string(path)
            && let Some(pid) = raw
                .lines()
                .rev()
                .find_map(|line| line.trim().parse::<u32>().ok())
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "target driver pid file {} was not written",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn verify_acp046_idle_warning_cleared_by_elicitation_and_crash_cleanup() {
    let tmp = TempTestDir::new("acp046-elicit-crash");
    let pid_log = tmp.sub("mock_acp.pid");
    let gate_dir = tmp.sub("acp_gates");
    fs::create_dir_all(&gate_dir).expect("create acp gate dir");
    let registry = mock_harness_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_PID_LOG".to_owned(),
            pid_log.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICIT_GATE_DIR".to_owned(),
            gate_dir.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_millis(600));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start acp046 host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut owner, &ws, "mock", "sub-acp046-seq").await;

    let card_a_id = verify_acp046_phase_a_idle_warning_timing(&mut owner, &sid, &gate_dir).await;
    verify_acp046_phase_b_crash_cancels_same_card(
        &host, &mut owner, &sid, &card_a_id, &gate_dir, &pid_log,
    )
    .await;

    drop(owner);
    host.shutdown().await;
    assert!(host.process_registry().snapshot().drained());
}

async fn verify_acp046_phase_a_idle_warning_timing(
    owner: &mut InProcessProtocolClient,
    sid: &str,
    gate_dir: &Path,
) -> String {
    // 阶段 A（标准 ACP）：先警告 -> 提问清除软提示 -> 挂起 > 2 * 600ms 保活 ->
    // Submit 回答 -> < 600ms 无误报 -> 满 600ms 重新触发软提示 -> 放行后严格 :turn_end 正常完结
    send_prompt(
        owner,
        sid,
        "[ELICIT_IDLE_WARN_THEN_HOLD:t1] verify warning timing then resume",
    )
    .await;

    let t_warn = wait_for_idle_warning_state(
        owner,
        sid,
        true,
        Duration::from_secs(5),
        "ACP 静默跨越 600ms 后必须先触发 TurnIdleWarning 软提示",
    )
    .await;
    fs::write(gate_dir.join("emit_t1"), "go").expect("release ACP elicit t1");

    let card_a = wait_for_pending_elicitation(owner, sid).await;
    let t_elicit = Instant::now();
    assert_eq!(card_a.status, ElicitationCardStatus::Pending);
    assert!(t_elicit >= t_warn, "提问必须在软提示触发之后到达");

    // 提问入队后必须立即清除 idle_warning（TurnIdleWarningCleared）
    let _ = wait_for_idle_warning_state(
        owner,
        sid,
        false,
        Duration::from_secs(2),
        "ACP 提问入队挂起瞬间必须立即发射 TurnIdleWarningCleared 清除软提示",
    )
    .await;

    // 保持提问待决超过 2 * turn_idle_timeout（1300ms），确认绝不误杀也不再重新触发软提示
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let mid_sum = owner.read_summary(sid).await;
    assert!(mid_sum.is_running, "提问待决期间回合必须持续运行不被误杀");
    assert!(
        mid_sum.idle_warning.is_none(),
        "提问待决期间看门狗暂停，不得再次触发静默软提示"
    );
    let mid_cards = query_history_elicitations(owner, sid, None).await;
    assert!(
        mid_cards
            .iter()
            .any(|c| c.elicitation_id == card_a.elicitation_id
                && c.status == ElicitationCardStatus::Pending),
        "提问挂起 > 2*turn_idle_timeout 期间，card_a 必须仍保持 Pending 待决态"
    );

    let t_submit = Instant::now();
    let submit_res = respond_elicitation(
        owner,
        sid,
        &card_a.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["us-east".to_owned()],
            }],
            custom_note: None,
        },
    )
    .await
    .expect("submit answer after idle warning cleared");
    assert_eq!(submit_res.status, ElicitationCardStatus::Submitted);

    // 回答后 350ms (< 600ms 满额窗口) 内绝不得提前误报软提示，证明按完整窗口重新计时
    tokio::time::sleep(Duration::from_millis(350)).await;
    let pre_rearm = owner.read_summary(sid).await;
    assert!(
        pre_rearm.is_running,
        "回答后未满 600ms 窗口时回合应继续运行"
    );
    assert!(
        pre_rearm.idle_warning.is_none(),
        "回答后仅经过 350ms (< 600ms) 不得沿用旧计时提前触发软提示"
    );

    // 继续等待跨过完整 600ms 窗口，确认看门狗确实恢复倒计时并重新触发 TurnIdleWarning
    let t_rearm_warn = wait_for_idle_warning_state(
        owner,
        sid,
        true,
        Duration::from_secs(4),
        "ACP 提问回答归零后须按完整 600ms 窗口重新起算并再次触发 TurnIdleWarning",
    )
    .await;
    assert!(
        t_rearm_warn.duration_since(t_submit) >= Duration::from_millis(450),
        "ACP 回答后重新触发软提示时间过早，未按完整窗口重起算：{:?}",
        t_rearm_warn.duration_since(t_submit)
    );

    // 放行驱动完成输出，严格校验正常成功终态 :turn_end（不允许 :error 顶替）
    fs::write(gate_dir.join("finish_t1"), "go").expect("release ACP finish t1");
    let (_, texts_a) = wait_for_turn_end_collecting(owner, sid).await;
    assert!(
        texts_a.concat().contains("idle-warn-elicit-resumed:accept"),
        "回答归零后须正常完结，实际={texts_a:?}"
    );
    let after_a = owner.read_summary(sid).await;
    assert!(!after_a.is_running);
    assert_eq!(after_a.pending_approvals, 0);
    assert!(after_a.idle_warning.is_none());
    card_a.elicitation_id
}

async fn verify_acp046_phase_b_crash_cancels_same_card(
    host: &HeadlessHost,
    owner: &mut InProcessProtocolClient,
    sid: &str,
    prev_card_id: &str,
    gate_dir: &Path,
    pid_log: &Path,
) {
    // 阶段 B（标准 ACP）：先警告 -> 提问清除软提示 -> 精确定位目标受管进程并强杀（核对退出码）->
    // 断言进程退出、同一提问卡解除、故障终止终态与迟到回应拒绝
    send_prompt(
        owner,
        sid,
        "[ELICIT_IDLE_WARN_THEN_HOLD:crash] hold before crash",
    )
    .await;
    let _ = wait_for_idle_warning_state(
        owner,
        sid,
        true,
        Duration::from_secs(5),
        "ACP 阶段 B 静默跨过 600ms 应触发软提示",
    )
    .await;
    fs::write(gate_dir.join("emit_crash"), "go").expect("release ACP elicit crash");

    let card_b = wait_for_pending_elicitation(owner, sid).await;
    assert_eq!(card_b.status, ElicitationCardStatus::Pending);
    assert_ne!(card_b.elicitation_id, prev_card_id);
    let _ = wait_for_idle_warning_state(
        owner,
        sid,
        false,
        Duration::from_secs(2),
        "ACP 阶段 B 提问入队必须清除软提示",
    )
    .await;

    let target_pid = wait_for_last_pid_in_file(pid_log).await;
    verify_fault_injection_crash_cleanup(
        host,
        owner,
        sid,
        &card_b.elicitation_id,
        target_pid,
        "ACP",
    )
    .await;
}

#[allow(clippy::too_many_lines)]
async fn verify_acp046_codex_idle_warning_rearm_peer_resolved_and_crash_cleanup() {
    let tmp = TempTestDir::new("acp046-codex-seq");
    let pid_file = tmp.sub("mock_codex.pid");
    let gate_dir = tmp.sub("codex_gates");
    fs::create_dir_all(&gate_dir).expect("create codex gate dir");
    let registry = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "elicit_idle_warn_then_hold".to_owned(),
        ),
        (
            "AURIGA_MOCK_CODEX_PID_FILE".to_owned(),
            pid_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICIT_GATE_DIR".to_owned(),
            gate_dir.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_millis(600));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start acp046 codex host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut owner, &ws, "codex", "sub-acp046-codex").await;

    // Turn 1（Codex 原生）：先警告 -> 提问清除软提示 -> 挂起 > 2 * 600ms 保活 ->
    // Submit 回答 -> < 600ms 无误报 -> 满 600ms 重新触发软提示 -> 放行后严格 :turn_end 正常完结
    send_prompt(&mut owner, &sid, "codex turn 1 idle warning then hold").await;
    let t_warn = wait_for_idle_warning_state(
        &mut owner,
        &sid,
        true,
        Duration::from_secs(5),
        "Codex 静默跨越 600ms 后必须先触发 TurnIdleWarning 软提示",
    )
    .await;
    fs::write(gate_dir.join("codex_emit_elicit_t1"), "go").expect("release codex elicit t1");

    let card_t1 = wait_for_pending_elicitation(&mut owner, &sid).await;
    let t_elicit = Instant::now();
    assert_eq!(card_t1.status, ElicitationCardStatus::Pending);
    assert!(t_elicit >= t_warn, "Codex 提问必须在软提示触发之后到达");

    let _ = wait_for_idle_warning_state(
        &mut owner,
        &sid,
        false,
        Duration::from_secs(2),
        "Codex 提问入队挂起瞬间必须立即发射 TurnIdleWarningCleared 清除软提示",
    )
    .await;

    tokio::time::sleep(Duration::from_millis(1300)).await;
    let mid_sum = owner.read_summary(&sid).await;
    assert!(
        mid_sum.is_running,
        "Codex 提问待决期间回合必须持续运行不被误杀"
    );
    assert!(
        mid_sum.idle_warning.is_none(),
        "Codex 提问待决期间看门狗暂停，不得再次触发静默软提示"
    );
    let mid_cards = query_history_elicitations(&mut owner, &sid, None).await;
    assert!(
        mid_cards
            .iter()
            .any(|c| c.elicitation_id == card_t1.elicitation_id
                && c.status == ElicitationCardStatus::Pending),
        "Codex 提问挂起 > 2*turn_idle_timeout 期间必须保持 Pending"
    );

    let t_submit = Instant::now();
    let submit_res = respond_elicitation(
        &mut owner,
        &sid,
        &card_t1.elicitation_id,
        ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["us-east".to_owned()],
            }],
            custom_note: None,
        },
    )
    .await
    .expect("submit codex answer after idle warning cleared");
    assert_eq!(submit_res.status, ElicitationCardStatus::Submitted);

    tokio::time::sleep(Duration::from_millis(350)).await;
    let pre_rearm = owner.read_summary(&sid).await;
    assert!(
        pre_rearm.is_running,
        "Codex 回答后未满 600ms 窗口时回合应继续运行"
    );
    assert!(
        pre_rearm.idle_warning.is_none(),
        "Codex 回答后仅经过 350ms (< 600ms) 不得提前触发软提示"
    );

    let t_rearm_warn = wait_for_idle_warning_state(
        &mut owner,
        &sid,
        true,
        Duration::from_secs(4),
        "Codex 回答归零后须按完整 600ms 窗口重新起算并再次触发 TurnIdleWarning",
    )
    .await;
    assert!(
        t_rearm_warn.duration_since(t_submit) >= Duration::from_millis(450),
        "Codex 回答后重新触发软提示时间过早，未按完整窗口重起算：{:?}",
        t_rearm_warn.duration_since(t_submit)
    );

    fs::write(gate_dir.join("codex_finish_after_rearm_t1"), "go").expect("release codex finish t1");
    let (_, texts_t1) = wait_for_turn_end_collecting(&mut owner, &sid).await;
    assert!(
        texts_t1.concat().contains("codex-idle-warn-elicit-resumed"),
        "Codex Turn 1 必须正常完结，实际={texts_t1:?}"
    );
    let after_t1 = owner.read_summary(&sid).await;
    assert!(!after_t1.is_running);
    assert_eq!(after_t1.pending_approvals, 0);
    assert!(after_t1.idle_warning.is_none());

    // Turn 2（Codex 原生）：并发权限审批 + 结构化提问 -> 对端 serverRequest/resolved 撤回提问 ->
    // 剩余审批仍保持看门狗挂起 > 2 * 600ms -> 审批放行后严格 :turn_end 正常完结
    send_prompt(&mut owner, &sid, "codex turn 2 concurrent perm and elicit").await;
    let mut perm_id: Option<String> = None;
    let mut elicit_t2_id: Option<String> = None;
    let dl_t2 = Instant::now() + WAIT;
    while Instant::now() < dl_t2 && !(perm_id.is_some() && elicit_t2_id.is_some()) {
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) =
            owner.next_frame(Duration::from_millis(250)).await
            && d.stream_id == sid
        {
            if let Some(appr) = d.delta.approval_card
                && appr.status == ApprovalCardStatus::Pending
            {
                perm_id = Some(appr.approval_id);
            }
            if let Some(ec) = d.delta.elicitation_card
                && ec.status == ElicitationCardStatus::Pending
            {
                elicit_t2_id = Some(ec.elicitation_id);
            }
        }
    }
    let appr_id = perm_id.expect("Codex Turn 2 pending approval");
    let elicit_t2_id = elicit_t2_id.expect("Codex Turn 2 pending elicitation");
    fs::write(gate_dir.join("codex_resolve_elicit_t2"), "go").expect("release codex resolve t2");

    let dl_cancel = Instant::now() + WAIT;
    let mut saw_elicit_cancelled = false;
    while Instant::now() < dl_cancel && !saw_elicit_cancelled {
        if let Some(ServerFrame::StreamDelta { frame: d, .. }) =
            owner.next_frame(Duration::from_millis(250)).await
            && d.stream_id == sid
            && let Some(ec) = d.delta.elicitation_card
            && ec.elicitation_id == elicit_t2_id
            && ec.status == ElicitationCardStatus::Cancelled
        {
            saw_elicit_cancelled = true;
        }
    }
    assert!(
        saw_elicit_cancelled,
        "Codex serverRequest/resolved 必须将同一提问卡转为 Cancelled"
    );

    // 提问撤回后，剩余 1 条审批仍须维持看门狗挂起 > 2 * 600ms（1300ms）且零软提示
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let mid_t2 = owner.read_summary(&sid).await;
    assert!(mid_t2.is_running, "剩余审批待决期间 Codex 回合不得被误杀");
    assert!(
        mid_t2.idle_warning.is_none(),
        "剩余审批待决期间 Codex 看门狗必须持续挂起，不得触发软提示"
    );
    assert_eq!(mid_t2.pending_approvals, 1, "剩余待决审批计数应严格为 1");

    owner
        .approval_decide(
            &sid,
            &appr_id,
            PermissionDecisionInput::Selected {
                option_id: "accept".to_owned(),
            },
        )
        .await
        .expect("approve remaining codex permission");
    let (_, texts_t2) = wait_for_turn_end_collecting(&mut owner, &sid).await;
    assert!(
        texts_t2.concat().contains("codex-peer-resolved-perm-kept"),
        "Codex Turn 2 必须正常完结，实际={texts_t2:?}"
    );
    let after_t2 = owner.read_summary(&sid).await;
    assert!(!after_t2.is_running);
    assert_eq!(after_t2.pending_approvals, 0);

    // Turn 3（Codex 原生）：先警告 -> 提问清除软提示 -> 强杀精确 Codex PID 并核对退出码与回收
    send_prompt(&mut owner, &sid, "codex turn 3 hold before crash").await;
    let _ = wait_for_idle_warning_state(
        &mut owner,
        &sid,
        true,
        Duration::from_secs(5),
        "Codex Turn 3 静默跨过 600ms 应触发软提示",
    )
    .await;
    fs::write(gate_dir.join("codex_emit_elicit_t3"), "go").expect("release codex elicit t3");

    let card_t3 = wait_for_pending_elicitation(&mut owner, &sid).await;
    assert_eq!(card_t3.status, ElicitationCardStatus::Pending);
    assert_ne!(card_t3.elicitation_id, card_t1.elicitation_id);
    let _ = wait_for_idle_warning_state(
        &mut owner,
        &sid,
        false,
        Duration::from_secs(2),
        "Codex Turn 3 提问入队必须清除软提示",
    )
    .await;

    let target_pid = wait_for_last_pid_in_file(&pid_file).await;
    verify_fault_injection_crash_cleanup(
        &host,
        &mut owner,
        &sid,
        &card_t3.elicitation_id,
        target_pid,
        "Codex",
    )
    .await;

    drop(owner);
    host.shutdown().await;
    assert!(host.process_registry().snapshot().drained());
}

async fn verify_fault_injection_crash_cleanup(
    host: &HeadlessHost,
    owner: &mut InProcessProtocolClient,
    sid: &str,
    card_id: &str,
    target_pid: u32,
    driver_label: &str,
) {
    assert!(
        host.process_registry().is_pid_managed(target_pid),
        "{driver_label} 目标故障注入进程 PID={target_pid} 必须由当前宿主 process_registry 纳管"
    );
    assert!(
        live_os_process_ids()
            .expect("list os pids before fault injection")
            .contains(&target_pid),
        "{driver_label} 目标故障注入进程 PID={target_pid} 在终止前必须在 OS 进程表存活"
    );

    let kill_status = kill_exact_os_pid_for_test(target_pid);
    assert!(
        kill_status.success(),
        "{driver_label} 终止命令必须返回成功退出状态，实际={kill_status:?}"
    );
    assert_pid_reaped(target_pid).await;

    let deadline = Instant::now() + WAIT;
    let mut saw_same_elicitation_cancelled = false;
    let mut terminal_item_key: Option<String> = None;
    while Instant::now() < deadline
        && !(saw_same_elicitation_cancelled && terminal_item_key.is_some())
    {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            owner.next_frame(Duration::from_millis(250)).await
            && frame.stream_id == sid
        {
            if let Some(ec) = &frame.delta.elicitation_card
                && ec.elicitation_id == card_id
                && ec.status == ElicitationCardStatus::Cancelled
            {
                saw_same_elicitation_cancelled = true;
            }
            if frame.delta.subagent_session_id.is_none()
                && (frame.delta.item_key.ends_with(":error")
                    || frame.delta.item_key.ends_with(":cancelled"))
            {
                terminal_item_key = Some(frame.delta.item_key.clone());
            }
        }
    }
    assert!(
        saw_same_elicitation_cancelled,
        "{driver_label} 受管进程 PID={target_pid} 崩溃后必须精确将同一提问卡 {card_id} 转为 Cancelled"
    );
    assert!(
        terminal_item_key.is_some(),
        "{driver_label} 受管进程崩溃后必须收到明确故障终止事件（:error / :cancelled）"
    );

    let summary_after = owner.read_summary(sid).await;
    assert_eq!(
        summary_after.pending_approvals, 0,
        "{driver_label} 崩溃后待决计数必须归零"
    );
    assert!(
        !summary_after.is_running,
        "{driver_label} 崩溃后会话必须处于非运行终态"
    );
    assert!(
        summary_after.idle_warning.is_none(),
        "{driver_label} 崩溃后软提示必须清除"
    );

    let hist_cards = query_history_elicitations(owner, sid, None).await;
    assert!(
        hist_cards
            .iter()
            .any(|c| c.elicitation_id == card_id && c.status == ElicitationCardStatus::Cancelled),
        "{driver_label} 持久化历史中也必须保留同一提问卡 {card_id} 的 Cancelled 终态"
    );
    let late_submit = respond_elicitation(
        owner,
        sid,
        card_id,
        ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["us-east".to_owned()],
            }],
            custom_note: None,
        },
    )
    .await
    .expect_err("崩溃自动清理后同一提问卡槽位必须已清除，不得再接受回答");
    assert_eq!(
        late_submit.0,
        ContractErrorCategory::InvalidRequest,
        "{driver_label} 崩溃清理后迟到回答应返回 InvalidRequest，实际={late_submit:?}"
    );
}

fn kill_exact_os_pid_for_test(pid: u32) -> std::process::ExitStatus {
    #[cfg(windows)]
    let output = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .output()
        .expect("spawn taskkill for ACP-046 fault injection");
    #[cfg(unix)]
    let output = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .output()
        .expect("spawn kill for ACP-046 fault injection");
    assert!(
        output.status.success(),
        "ACP-046 故障注入终止目标进程 PID={pid} 失败，exit={:?}",
        output.status.code()
    );
    output.status
}

async fn verify_sess027_auth_and_validation(
    admin: &mut InProcessProtocolClient,
    notifier: &mut InProcessProtocolClient,
    owner: &mut InProcessProtocolClient,
    sid: &str,
    elicit_id: &str,
) {
    let dummy_submit = ElicitationDecisionInput::Submit {
        answers: vec![ElicitationQuestionAnswerWire {
            question_id: "region".to_owned(),
            selected_option_ids: vec!["us-east".to_owned()],
        }],
        custom_note: None,
    };
    let (admin_cat, _) = respond_elicitation(admin, sid, elicit_id, dummy_submit.clone())
        .await
        .expect_err("LocalAdmin must be rejected");
    assert_eq!(admin_cat, ContractErrorCategory::Unauthorized);
    let (notif_cat, _) = respond_elicitation(notifier, sid, elicit_id, dummy_submit)
        .await
        .expect_err("RemoteNotifier must be rejected");
    assert_eq!(notif_cat, ContractErrorCategory::Unauthorized);

    let (invalid_cat, _) = respond_elicitation(
        owner,
        sid,
        elicit_id,
        ElicitationDecisionInput::Submit {
            answers: vec![ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["us-east".to_owned(), "eu-west".to_owned()],
            }],
            custom_note: None,
        },
    )
    .await
    .expect_err("multi-select on single-choice must fail");
    assert_eq!(invalid_cat, ContractErrorCategory::InvalidRequest);

    let (too_long_cat, _) = respond_elicitation(
        owner,
        sid,
        elicit_id,
        ElicitationDecisionInput::Submit {
            answers: Vec::new(),
            custom_note: Some("x".repeat(16_385)),
        },
    )
    .await
    .expect_err("oversize customNote must fail");
    assert_eq!(too_long_cat, ContractErrorCategory::InvalidRequest);
}

async fn verify_sess027_restart_history_v5(tmp: &TempTestDir, sid: &str, elicit_id: &str) {
    let transcript_db = tmp.sub("data").join("transcript.db");
    let conn = Connection::open_with_flags(&transcript_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("open transcript.db");
    let schema_ver: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("query PRAGMA user_version");
    assert_eq!(
        schema_ver,
        i64::from(auriga_transcript_store::CURRENT_TRANSCRIPT_SCHEMA_VERSION),
        "transcript.db schema version must match CURRENT_TRANSCRIPT_SCHEMA_VERSION"
    );
    drop(conn);

    let (restarted_cfg, _) = build_isolated_host_config(
        tmp,
        mock_harness_registry(BTreeMap::new()),
        Duration::from_secs(5),
    );
    let restarted_host =
        HeadlessHost::start_with_device_verifier(restarted_cfg, Box::new(AcceptMatchingTestJws))
            .expect("restart host");
    let mut restarted_client = InProcessProtocolClient::connect_local_owner(&restarted_host).await;
    let restored = query_history_elicitations(&mut restarted_client, sid, None).await;
    let restored_card = restored
        .into_iter()
        .find(|c| c.elicitation_id == elicit_id)
        .expect("restored elicitation card after restart");
    assert_eq!(restored_card.status, ElicitationCardStatus::Submitted);
    assert_eq!(restored_card.questions.len(), 2);
    assert!(restored_card.submitted_answer.is_some());

    drop(restarted_client);
    restarted_host.shutdown().await;
}

async fn verify_sess027_race_and_replay(
    owner: &mut InProcessProtocolClient,
    remote: &mut InProcessProtocolClient,
    sid: &str,
    elicitation_id: &str,
) {
    let win_req_id = "elicit-race-winner-req-1";
    let lose_req_id = "elicit-race-loser-req-1";
    let win_decision = ElicitationDecisionInput::Submit {
        answers: vec![
            ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["eu-west".to_owned()],
            },
            ElicitationQuestionAnswerWire {
                question_id: "features".to_owned(),
                selected_option_ids: vec!["metrics".to_owned()],
            },
        ],
        custom_note: Some("chosen-by-winner".to_owned()),
    };
    let lose_decision = ElicitationDecisionInput::Submit {
        answers: vec![
            ElicitationQuestionAnswerWire {
                question_id: "region".to_owned(),
                selected_option_ids: vec!["us-east".to_owned()],
            },
            ElicitationQuestionAnswerWire {
                question_id: "features".to_owned(),
                selected_option_ids: vec!["audit".to_owned()],
            },
        ],
        custom_note: None,
    };

    let (res_a, res_b) = tokio::join!(
        respond_elicitation_with_id(owner, win_req_id, sid, elicitation_id, win_decision.clone()),
        respond_elicitation_with_id(
            remote,
            lose_req_id,
            sid,
            elicitation_id,
            lose_decision.clone()
        ),
    );
    let (winner_outcome, loser_err, owner_won) = match (res_a, res_b) {
        (Ok(ok), Err(err)) => (ok, err, true),
        (Err(err), Ok(ok)) => (ok, err, false),
        other => panic!("concurrent race must yield exactly 1 Ok and 1 Err, got {other:?}"),
    };
    assert_eq!(winner_outcome.status, ElicitationCardStatus::Submitted);
    assert_eq!(loser_err.0, ContractErrorCategory::InvalidRequest);

    let (replay_req, replay_same, replay_diff, winner_client) = if owner_won {
        (win_req_id, win_decision, lose_decision, owner)
    } else {
        (lose_req_id, lose_decision, win_decision, remote)
    };
    let replay_ok =
        respond_elicitation_with_id(winner_client, replay_req, sid, elicitation_id, replay_same)
            .await
            .expect("replayed winner request must return Persistent cached result");
    assert_eq!(replay_ok.status, ElicitationCardStatus::Submitted);
    let conflict =
        respond_elicitation_with_id(winner_client, replay_req, sid, elicitation_id, replay_diff)
            .await
            .expect_err("reused requestId with modified payload must return InvalidRequest");
    assert_eq!(conflict.0, ContractErrorCategory::InvalidRequest);
}

#[tokio::test]
async fn sess_031_auth_validation_race_idempotency_and_history_restore() {
    let tmp = TempTestDir::new("e2e-sess027");
    let elicit_log = tmp.sub("sess027_elicit.log");
    let registry = mock_harness_registry(BTreeMap::from([(
        "AURIGA_MOCK_ELICITATION_LOG".to_owned(),
        elicit_log.to_string_lossy().into_owned(),
    )]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_secs(5));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start sess027 host");

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "remote-phone-27");
    let mut remote = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let mut admin = connect_local_admin(&host).await;
    let mut notifier = connect_remote_notifier(&host, "notifier-27").await;

    let sid = create_and_subscribe_session(&mut owner, &ws, "mock", "sub-027-owner").await;
    assert!(
        remote
            .subscribe_cursor("sub-027-remote", &sid, None)
            .await
            .is_none()
    );

    send_prompt(&mut owner, &sid, "[ELICIT_FORM_HAPPY] race check").await;
    let card = wait_for_pending_elicitation(&mut owner, &sid).await;

    verify_sess027_auth_and_validation(
        &mut admin,
        &mut notifier,
        &mut owner,
        &sid,
        &card.elicitation_id,
    )
    .await;
    verify_sess027_race_and_replay(&mut owner, &mut remote, &sid, &card.elicitation_id).await;

    let _ = wait_turn_end_approving_once(&mut owner, &sid, "allow_once").await;

    let mock_log = fs::read_to_string(&elicit_log).expect("read sess027 mock log");
    assert_eq!(mock_log.matches("happy_elicit_resp=").count(), 1);

    drop((owner, remote, admin, notifier));
    host.shutdown().await;
    verify_sess027_restart_history_v5(&tmp, &sid, &card.elicitation_id).await;
}

async fn verify_sess028_cancel_and_hard_delete(client: &mut InProcessProtocolClient, ws: &Path) {
    let sid_cancel = create_and_subscribe_session(client, ws, "mock", "sub-028-cancel").await;
    send_prompt(client, &sid_cancel, "[ELICIT_HANG_GRANDCHILD] cancel").await;
    let pending_cancel = wait_for_pending_elicitation(client, &sid_cancel).await;
    client
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_cancel.clone(),
        }))
        .await
        .expect("SessionCancel");
    let (cancel_cards, _) = wait_for_turn_cancelled_collecting(client, &sid_cancel).await;
    assert!(cancel_cards.iter().any(|c| {
        c.elicitation_id == pending_cancel.elicitation_id
            && c.status == ElicitationCardStatus::Cancelled
    }));

    let sid_delete = create_and_subscribe_session(client, ws, "mock", "sub-028-delete").await;
    send_prompt(client, &sid_delete, "[ELICIT_HANG_GRANDCHILD] delete").await;
    let _pending_del = wait_for_pending_elicitation(client, &sid_delete).await;
    let CommandResponse::SessionDeleteHard(del_res) = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: sid_delete.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("SessionDeleteHard")
    else {
        panic!("expected SessionDeleteHard");
    };
    assert!(del_res.deleted);
}

async fn verify_sess028_acp_cancel_delete_and_shutdown_reap() {
    let tmp = TempTestDir::new("e2e-sess028");
    let _logger = install_test_logger(&tmp);
    let grandchild_pid_file = tmp.sub("acp_grandchild.pid");
    let elicit_log = tmp.sub("sess028_elicit.log");

    let registry = mock_harness_registry(BTreeMap::from([
        (
            "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
            grandchild_pid_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICITATION_LOG".to_owned(),
            elicit_log.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_secs(10));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start sess028 host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    verify_sess028_cancel_and_hard_delete(&mut client, &ws).await;

    let _ = fs::remove_file(&grandchild_pid_file);
    let sid_shutdown = create_and_subscribe_session(&mut client, &ws, "mock", "sub-028-sd").await;
    send_prompt(
        &mut client,
        &sid_shutdown,
        "[ELICIT_HANG_GRANDCHILD] shutdown",
    )
    .await;
    let pending_sd = wait_for_pending_elicitation(&mut client, &sid_shutdown).await;
    let grandchild_pid = wait_for_pid_file(&grandchild_pid_file).await;
    assert!(
        live_os_process_ids()
            .expect("list os pids")
            .contains(&grandchild_pid)
    );

    host.shutdown().await;
    let mut saw_goodbye = false;
    while let Some(frame) = client.next_frame(Duration::from_millis(250)).await {
        if matches!(
            frame,
            ServerFrame::Goodbye {
                reason: auriga_protocol::DisconnectReason::HostShutdown
            }
        ) {
            saw_goodbye = true;
            break;
        }
    }
    assert!(
        saw_goodbye,
        "online client must receive Goodbye(HostShutdown)"
    );
    drop(client);
    assert_pid_reaped(grandchild_pid).await;

    let (restarted_cfg, _) = build_isolated_host_config(
        &tmp,
        mock_harness_registry(BTreeMap::new()),
        Duration::from_secs(5),
    );
    let restarted_host =
        HeadlessHost::start_with_device_verifier(restarted_cfg, Box::new(AcceptMatchingTestJws))
            .expect("restart sess028 host");
    let mut restarted_client = InProcessProtocolClient::connect_local_owner(&restarted_host).await;
    let restored = query_history_elicitations(&mut restarted_client, &sid_shutdown, None).await;
    let restored_card = restored
        .into_iter()
        .find(|c| c.elicitation_id == pending_sd.elicitation_id)
        .expect("shutdown elicitation card must be restored");
    assert_eq!(restored_card.status, ElicitationCardStatus::Cancelled);
    assert!(restored_card.submitted_answer.is_none());

    drop(restarted_client);
    restarted_host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[ACP_HANG_SECRET]);
    assert_control_db_zero_secret_occurrences(&tmp.sub("data"), &[ACP_HANG_SECRET]);
}

async fn verify_sess028_codex_shutdown_reap() {
    let tmp_codex = TempTestDir::new("e2e-sess028-codex");
    let _codex_logger = install_test_logger(&tmp_codex);
    let codex_pid_file = tmp_codex.sub("codex_grandchild.pid");
    let registry_codex = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".to_owned(),
            "elicit_suspend_grandchild".to_owned(),
        ),
        (
            "AURIGA_GRANDCHILD_PID_FILE".to_owned(),
            codex_pid_file.to_string_lossy().into_owned(),
        ),
    ]));
    let (codex_cfg, codex_ws) =
        build_isolated_host_config(&tmp_codex, registry_codex, Duration::from_secs(10));
    let codex_host =
        HeadlessHost::start_with_device_verifier(codex_cfg, Box::new(AcceptMatchingTestJws))
            .expect("start codex shutdown host");
    let mut codex_client = InProcessProtocolClient::connect_local_owner(&codex_host).await;
    let codex_sid =
        create_and_subscribe_session(&mut codex_client, &codex_ws, "codex", "sub-028-cx").await;
    send_prompt(&mut codex_client, &codex_sid, "suspend codex").await;
    let _codex_pending = wait_for_pending_elicitation(&mut codex_client, &codex_sid).await;

    let codex_gc_pid = wait_for_pid_file(&codex_pid_file).await;
    assert!(
        live_os_process_ids()
            .expect("list codex os pids")
            .contains(&codex_gc_pid)
    );
    codex_host.shutdown().await;
    drop(codex_client);
    assert_pid_reaped(codex_gc_pid).await;
    assert_dir_zero_secret_occurrences(&tmp_codex.sub("logs"), &[CODEX_SUSPEND_SECRET]);
}

#[tokio::test]
async fn sess_032_lifecycle_fail_close_reap_and_zero_secret_leak() {
    verify_sess028_acp_cancel_delete_and_shutdown_reap().await;
    verify_sess028_codex_shutdown_reap().await;
}

#[derive(Default)]
struct RecordingE2eBrowserPort {
    opened_urls: Mutex<Vec<String>>,
}

impl ExternalBrowserPort for RecordingE2eBrowserPort {
    fn open_external_url(&self, raw_url: &str) -> Result<(), ContractErrorCategory> {
        self.opened_urls
            .lock()
            .expect("lock opened urls")
            .push(raw_url.to_owned());
        Ok(())
    }
}

fn assert_data_dbs_zero_secret_occurrences(data_dir: &Path, forbidden_secrets: &[&str]) {
    for entry in fs::read_dir(data_dir).expect("read data_dir").flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_file() && (name.starts_with("control.db") || name.starts_with("transcript.db")) {
            let bytes = fs::read(&path).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            for secret in forbidden_secrets {
                assert!(
                    !text.contains(secret),
                    "数据库 {} 中发现未脱敏违禁秘文 '{}'",
                    path.display(),
                    secret
                );
            }
        }
    }
}

async fn wait_for_diagnostic_notice(
    client: &mut InProcessProtocolClient,
    session_id: &str,
) -> (DiagnosticNoticePayload, Vec<String>) {
    let deadline = Instant::now() + WAIT;
    let mut found_notice: Option<DiagnosticNoticePayload> = None;
    let mut texts = Vec::new();
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
        {
            if let Some(notice) = d.delta.diagnostic_notice {
                found_notice = Some(notice);
            }
            if let Some(text) = d.delta.text_delta {
                texts.push(text);
            }
            if d.delta.subagent_session_id.is_none()
                && (d.delta.item_key.ends_with(":turn_end") || d.delta.item_key.ends_with(":error"))
            {
                return (
                    found_notice.expect("expected diagnostic notice before turn end"),
                    texts,
                );
            }
        }
    }
    panic!("timeout waiting for diagnostic notice + turn_end on {session_id}");
}

async fn wait_for_browser_opened_update(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    elicitation_id: &str,
) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let Some(frame) = client.next_frame(Duration::from_secs(2)).await else {
            continue;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
            && let Some(card) = d.delta.elicitation_card
            && card.elicitation_id == elicitation_id
            && card.url_auth.as_ref().is_some_and(|u| u.browser_opened)
        {
            let serialized = serde_json::to_string(&card).expect("serialize opened card");
            assert!(!serialized.contains("AURIGA_E2E_URL_SECRET_CODE"));
            assert!(!serialized.contains("AURIGA_E2E_URL_SECRET_STATE"));
            assert!(!serialized.contains("AURIGA_E2E_URL_LOOPBACK_SECRET"));
            assert!(!serialized.contains("AURIGA_E2E_PATH_TAIL"));
            assert!(!serialized.contains("AURIGA_E2E_HTTP_FRAGMENT"));
            assert!(!serialized.contains("AURIGA_E2E_HTTPS_FRAGMENT"));
            return;
        }
    }
    panic!("timeout waiting for browser_opened=true update");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d10b_url_mode_browser_auth_rbac_and_zero_leak() {
    let tmp = TempTestDir::new("e2e-d10b-url");
    let _logger = install_test_logger(&tmp);
    let cap_init_file = tmp.sub("initialize_params.json");
    let elicit_log_file = tmp.sub("acp_url_elicit.log");
    let browser_port = Arc::new(RecordingE2eBrowserPort::default());

    let registry = mock_harness_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CAPTURE_INITIALIZE_FILE".to_owned(),
            cap_init_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ELICITATION_LOG".to_owned(),
            elicit_log_file.to_string_lossy().into_owned(),
        ),
    ]));
    let (mut cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_secs(10));
    cfg.external_browser_port = Some(Arc::clone(&browser_port) as Arc<dyn ExternalBrowserPort>);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-d10b-remote");
    let mut remote = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 1. 先启用 "mock" 并执行 HarnessConfigList（仅冷探针 initialize 不含 elicitation.url）
    assert!(matches!(
        owner
            .send_command(CommandPayload::HarnessConfigUpdate(
                auriga_protocol::HarnessConfigUpdateParams {
                    harness_id: "mock".to_owned(),
                    enabled: true,
                    display_name: None,
                    default_permission_mode: None,
                    custom_program: None,
                    custom_args: None,
                    source: None,
                },
            ))
            .await
            .expect("enable mock harness"),
        CommandResponse::HarnessConfigUpdate(_)
    ));
    assert!(matches!(
        owner
            .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
            .await
            .expect("harness_config_list"),
        CommandResponse::HarnessConfigList(_)
    ));
    let sid = create_and_subscribe_session(&mut owner, &ws, "mock", "sub-d10b-url").await;

    // 2. 启动 url 模式认证并校验 initialize 能力协商差异与脱敏元数据
    send_prompt(&mut owner, &sid, "[ELICIT_URL_HAPPY] oauth").await;
    let card = wait_for_pending_elicitation(&mut owner, &sid).await;
    assert_eq!(card.mode, ElicitationMode::Url);
    assert!(card.questions.is_empty());
    let wire = card.url_auth.as_ref().expect("url_auth wire");
    assert_eq!(wire.scheme, "https");
    assert_eq!(wire.display_origin, "https://oauth.example.com");
    assert_eq!(wire.display_host, "oauth.example.com");
    assert_eq!(wire.display_path, "/authorize");
    assert!(wire.has_query_params);
    assert!(!wire.browser_opened);

    let init_lines: Vec<Value> = fs::read_to_string(&cap_init_file)
        .expect("read initialize capture")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l.trim()).expect("parse init line"))
        .collect();
    assert!(init_lines.len() >= 2);
    // ACP-045：冷启动短探测未配置 elicitation_router 时，initialize.capabilities.elicitation 整体必须为 None。
    assert!(
        init_lines[0]["capabilities"].get("elicitation").is_none(),
        "冷启动探针不应宣告任何 elicitation 能力：{}",
        init_lines[0]["capabilities"]
    );
    assert_eq!(
        init_lines.last().expect("session init")["capabilities"]["elicitation"]["url"],
        serde_json::json!({})
    );

    // 3. 远程客户端严禁打开浏览器或裁决 url 模式授权（必须返回 Unauthorized 且不消费）
    let (rem_open_cat, _) = remote
        .send_command(CommandPayload::ElicitationOpenUrl(
            ElicitationOpenUrlParams {
                session_id: sid.clone(),
                elicitation_id: card.elicitation_id.clone(),
            },
        ))
        .await
        .expect_err("remote open_url must be unauthorized");
    assert_eq!(rem_open_cat, ContractErrorCategory::Unauthorized);
    for dec in [
        ElicitationDecisionInput::UrlAuthCompleted,
        ElicitationDecisionInput::Cancelled,
    ] {
        let (cat, _) = respond_elicitation(&mut remote, &sid, &card.elicitation_id, dec)
            .await
            .expect_err("remote respond url auth must be unauthorized");
        assert_eq!(cat, ContractErrorCategory::Unauthorized);
    }
    assert!(browser_port.opened_urls.lock().expect("lock").is_empty());

    // 4. LocalOwner 打开浏览器 + 提交 UrlAuthCompleted
    let CommandResponse::ElicitationOpenUrl(open_res) = owner
        .send_command(CommandPayload::ElicitationOpenUrl(
            ElicitationOpenUrlParams {
                session_id: sid.clone(),
                elicitation_id: card.elicitation_id.clone(),
            },
        ))
        .await
        .expect("owner elicitation_open_url")
    else {
        panic!("expected ElicitationOpenUrl");
    };
    assert!(open_res.opened);
    let https = "https://oauth.example.com/authorize?code=AURIGA_E2E_URL_SECRET_CODE&state=AURIGA_E2E_URL_SECRET_STATE#AURIGA_E2E_HTTPS_FRAGMENT";
    // 逐项核实完整地址，失败时也不将授权参数格式化到测试输出。
    let check_opened = |expected: &[&str]| {
        let urls = browser_port.opened_urls.lock().expect("lock");
        assert!(
            urls.iter().map(String::as_str).eq(expected.iter().copied()),
            "browser URL mismatch"
        );
    };
    check_opened(&[https]);
    wait_for_browser_opened_update(&mut owner, &sid, &card.elicitation_id).await;

    let done = respond_elicitation(
        &mut owner,
        &sid,
        &card.elicitation_id,
        ElicitationDecisionInput::UrlAuthCompleted,
    )
    .await
    .expect("complete url auth");
    assert_eq!(done.status, ElicitationCardStatus::Submitted);
    let (happy_cards, happy_texts) = wait_for_turn_end_collecting(&mut owner, &sid).await;
    assert!(happy_cards.iter().any(|c| {
        c.elicitation_id == card.elicitation_id && c.status == ElicitationCardStatus::Submitted
    }));
    assert!(happy_texts.concat().contains("acp-url-auth:accept"));

    // 5. 测试回环 HTTP URL + Cancelled 路径
    send_prompt(&mut owner, &sid, "[ELICIT_URL_CANCEL] loopback").await;
    let loopback_card = wait_for_pending_elicitation(&mut owner, &sid).await;
    assert_eq!(loopback_card.mode, ElicitationMode::Url);
    let loopback = loopback_card.url_auth.as_ref().expect("loopback summary");
    assert_eq!(loopback.scheme, "http");
    assert_eq!(loopback.display_origin, "http://127.0.0.1:4312");
    assert_eq!(loopback.display_host, "127.0.0.1:4312");
    assert!(
        loopback
            .display_path
            .eq(&format!("/callback/{}…", "x".repeat(118))),
        "display path mismatch"
    );
    assert!(loopback.has_query_params && !loopback.browser_opened);
    let open = CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
        session_id: sid.clone(),
        elicitation_id: loopback_card.elicitation_id.clone(),
    });
    assert_eq!(
        remote.send_command(open.clone()).await.unwrap_err().0,
        ContractErrorCategory::Unauthorized
    );
    assert_eq!(browser_port.opened_urls.lock().expect("lock").len(), 1);
    assert!(
        matches!(owner.send_command(open).await, Ok(CommandResponse::ElicitationOpenUrl(response)) if response.opened)
    );
    let http = format!(
        "http://127.0.0.1:4312/callback/{}AURIGA_E2E_PATH_TAIL?code=AURIGA_E2E_URL_LOOPBACK_SECRET#AURIGA_E2E_HTTP_FRAGMENT",
        "x".repeat(128)
    );
    check_opened(&[https, &http]);
    wait_for_browser_opened_update(&mut owner, &sid, &loopback_card.elicitation_id).await;
    let cancel_done = respond_elicitation(
        &mut owner,
        &sid,
        &loopback_card.elicitation_id,
        ElicitationDecisionInput::Cancelled,
    )
    .await
    .expect("cancel url auth");
    assert_eq!(cancel_done.status, ElicitationCardStatus::Cancelled);
    let (_, cancel_texts) = wait_for_turn_end_collecting(&mut owner, &sid).await;
    assert!(cancel_texts.concat().contains("acp-url-auth-cancel:cancel"));

    // 6. 校验 history page 也绝不含任何 OAuth 参数秘文
    let history_cards = query_history_elicitations(&mut owner, &sid, None).await;
    let history_json = serde_json::to_string(&history_cards).expect("ser history cards");
    assert!(!history_json.contains("AURIGA_E2E_URL_SECRET_CODE"));
    assert!(!history_json.contains("AURIGA_E2E_URL_SECRET_STATE"));
    assert!(!history_json.contains("AURIGA_E2E_URL_LOOPBACK_SECRET"));

    drop(remote);
    drop(owner);
    let url_pids_before = live_os_process_ids().expect("enumerate before shutdown");
    let url_managed_before: Vec<u32> = url_pids_before
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect();
    host.shutdown().await;
    let url_pids_after = live_os_process_ids().expect("enumerate after shutdown");
    for pid in url_managed_before {
        assert!(
            !url_pids_after.contains(&pid),
            "停机后受管 PID {pid} 仍存活"
        );
    }

    let forbidden = &[
        "AURIGA_E2E_URL_SECRET_CODE",
        "AURIGA_E2E_URL_SECRET_STATE",
        "AURIGA_E2E_URL_LOOPBACK_SECRET",
        "AURIGA_E2E_HTTPS_FRAGMENT",
        "AURIGA_E2E_HTTP_FRAGMENT",
        "AURIGA_E2E_PATH_TAIL",
    ];
    for marker in forbidden {
        assert!(!history_json.contains(marker));
        for card in [&card, &loopback_card] {
            assert!(!serde_json::to_string(card).unwrap().contains(marker));
        }
    }
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), forbidden);
    assert_data_dbs_zero_secret_occurrences(&tmp.sub("data"), forbidden);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn d10b_unknown_reverse_request_acp_and_codex_diagnostic_notice() {
    // 1. ACP 未知反向请求回 -32601 且发只读 DiagnosticNotice、不阻塞后续执行
    let tmp_acp = TempTestDir::new("e2e-d10b-unk-acp");
    let _logger_acp = install_test_logger(&tmp_acp);
    let (acp_cfg, acp_ws) = build_isolated_host_config(
        &tmp_acp,
        mock_harness_registry(BTreeMap::new()),
        Duration::from_secs(10),
    );
    let acp_host =
        HeadlessHost::start_with_device_verifier(acp_cfg, Box::new(AcceptMatchingTestJws))
            .expect("start acp host");
    let mut acp_client = InProcessProtocolClient::connect_local_owner(&acp_host).await;
    let acp_sid =
        create_and_subscribe_session(&mut acp_client, &acp_ws, "mock", "sub-unk-acp").await;
    send_prompt(&mut acp_client, &acp_sid, "[UNKNOWN_REVERSE_REQUEST] ping").await;
    let (acp_notice, acp_texts) = wait_for_diagnostic_notice(&mut acp_client, &acp_sid).await;
    assert_eq!(
        acp_notice.kind,
        DiagnosticNoticeKind::UnsupportedReverseRequest
    );
    assert_eq!(
        acp_notice.method.as_deref(),
        Some("experimental/futureInteraction")
    );
    assert!(!acp_notice.summary.contains("AURIGA_E2E_UNKNOWN_REQ_SECRET"));
    assert!(acp_texts.concat().contains("acp-unknown-reverse:-32601"));
    drop(acp_client);
    acp_host.shutdown().await;

    // 1b. 同数据目录重启 HeadlessHost，通过 session_history_page 无损回读 DiagnosticNotice 且核对 transcript.db schema 维持基线 v6
    let (acp_restarted_cfg, _) = build_isolated_host_config(
        &tmp_acp,
        mock_harness_registry(BTreeMap::new()),
        Duration::from_secs(10),
    );
    let acp_restarted_host = HeadlessHost::start_with_device_verifier(
        acp_restarted_cfg,
        Box::new(AcceptMatchingTestJws),
    )
    .expect("restart acp host");
    let mut acp_restarted_client =
        InProcessProtocolClient::connect_local_owner(&acp_restarted_host).await;
    let CommandResponse::SessionHistoryPage(restarted_hist) = acp_restarted_client
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: acp_sid,
                generation: None,
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
                cursor_turn: None,
                turns_per_page: Some(20),
            },
        ))
        .await
        .expect("query restarted history page")
    else {
        panic!("expected SessionHistoryPage");
    };
    let persisted_notices: Vec<_> = restarted_hist
        .items
        .into_iter()
        .filter_map(|it| it.diagnostic_notice)
        .filter(|n| n.kind == DiagnosticNoticeKind::UnsupportedReverseRequest)
        .collect();
    assert!(
        persisted_notices.iter().any(|n| n.method.as_deref()
            == Some("experimental/futureInteraction")
            && !n.summary.contains("AURIGA_E2E_UNKNOWN_REQ_SECRET")),
        "expected persisted UnsupportedReverseRequest after host restart: {persisted_notices:?}"
    );
    drop(acp_restarted_client);
    acp_restarted_host.shutdown().await;

    let transcript_conn = Connection::open_with_flags(
        tmp_acp.sub("data").join("transcript.db"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("open transcript.db");
    let user_version: u32 = transcript_conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("query user_version");
    assert_eq!(
        user_version,
        auriga_transcript_store::CURRENT_TRANSCRIPT_SCHEMA_VERSION,
        "transcript.db must keep baseline v6 schema without migration"
    );
    assert_dir_zero_secret_occurrences(&tmp_acp.sub("logs"), &["AURIGA_E2E_UNKNOWN_REQ_SECRET"]);
    assert_data_dbs_zero_secret_occurrences(
        &tmp_acp.sub("data"),
        &["AURIGA_E2E_UNKNOWN_REQ_SECRET"],
    );

    // 2. Codex App Server 未知反向请求回 -32601 且发只读 DiagnosticNotice、不阻塞后续执行
    let tmp_cx = TempTestDir::new("e2e-d10b-unk-codex");
    let _logger_cx = install_test_logger(&tmp_cx);
    let (cx_cfg, cx_ws) = build_isolated_host_config(
        &tmp_cx,
        mock_codex_registry(BTreeMap::new()),
        Duration::from_secs(10),
    );
    let cx_host = HeadlessHost::start_with_device_verifier(cx_cfg, Box::new(AcceptMatchingTestJws))
        .expect("start codex host");
    let mut cx_client = InProcessProtocolClient::connect_local_owner(&cx_host).await;
    let cx_sid = create_and_subscribe_session(&mut cx_client, &cx_ws, "codex", "sub-unk-cx").await;
    send_prompt(&mut cx_client, &cx_sid, "[UNKNOWN_REVERSE_REQUEST] ping").await;
    let (cx_notice, cx_texts) = wait_for_diagnostic_notice(&mut cx_client, &cx_sid).await;
    assert_eq!(
        cx_notice.kind,
        DiagnosticNoticeKind::UnsupportedReverseRequest
    );
    assert_eq!(
        cx_notice.method.as_deref(),
        Some("experimental/futureInteraction")
    );
    assert!(!cx_notice.summary.contains(CODEX_UNKNOWN_SECRET));
    assert!(cx_texts.concat().contains("codex-unknown-reverse:-32601"));
    drop(cx_client);
    cx_host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp_cx.sub("logs"), &[CODEX_UNKNOWN_SECRET]);
    assert_data_dbs_zero_secret_occurrences(&tmp_cx.sub("data"), &[CODEX_UNKNOWN_SECRET]);
}

fn assert_subagent_diagnostic_wire(path: &Path) {
    let wire = fs::read_to_string(path).expect("Codex stdin");
    assert!(!wire.contains(CODEX_UNKNOWN_SECRET));
    let frames: Vec<Value> =
        support::parse_mock_codex_wire_log_strict(&wire, &path.display().to_string())
            .expect("strict parse Codex subagent wire")
            .protocol_frames;
    for method in ["thread/start", "turn/start"] {
        let frame = frames
            .iter()
            .find(|f| f["method"] == method)
            .expect("start");
        for key in [
            "model",
            "effort",
            "sandbox",
            "sandboxPolicy",
            "approvalPolicy",
        ] {
            assert!(frame["params"][key].is_null(), "unexpected {method} {key}");
        }
    }
    let reply = |id: &str| {
        let mut matches = frames.iter().filter(|f| f["id"] == id);
        let frame = matches.next().expect("missing reverse request reply");
        assert!(matches.next().is_none(), "duplicate reply for {id}");
        frame
    };
    for id in ["first", "foreign", "second", "parent", "third"] {
        let frame = reply(id);
        assert_eq!(frame["error"]["code"], -32601);
        assert!(frame.get("result").is_none());
    }
    assert_eq!(reply("child-approval")["result"]["decision"], "cancel");
    assert_eq!(
        reply("child-question")["result"]["answers"],
        serde_json::json!({})
    );
}

#[tokio::test]
async fn codex_subagent_diagnostic_matches_delegation_approval_and_question() {
    let tmp = TempTestDir::new("codex-subagent-diagnostics");
    let _logger = install_test_logger(&tmp);
    let wire = tmp.sub("codex.log");
    let registry = mock_codex_registry(BTreeMap::from([
        (
            "AURIGA_MOCK_CODEX_MODE".into(),
            "subagent_diagnostics".into(),
        ),
        (
            "AURIGA_MOCK_CODEX_LOG".into(),
            wire.to_string_lossy().into_owned(),
        ),
    ]));
    let (cfg, ws) = build_isolated_host_config(&tmp, registry, Duration::from_secs(10));
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start Codex host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_and_subscribe_session(&mut client, &ws, "codex", "sub-diag").await;
    send_prompt(&mut client, &sid, "child diagnostics").await;
    assert_subagent_diagnostic_stream(&mut client, &sid).await;
    drop(client);
    host.shutdown().await;
    assert_subagent_diagnostic_wire(&wire);
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[CODEX_UNKNOWN_SECRET]);
    let data = tmp.sub("data");
    assert!(data.join("control.db").is_file() && data.join("transcript.db").is_file());
    assert_data_dbs_zero_secret_occurrences(&data, &[CODEX_UNKNOWN_SECRET]);
}

async fn assert_subagent_diagnostic_stream(client: &mut InProcessProtocolClient, sid: &str) {
    let mut children = Vec::new();
    let mut expected = BTreeMap::from([
        ("future/first", Some("child-a")),
        ("future/second", Some("child-b")),
        ("future/parent", None),
        ("future/third", Some("child-a")),
    ]);
    let mut interactions = Vec::new();
    let deadline = Instant::now() + WAIT;
    loop {
        let next = client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await;
        let ServerFrame::StreamDelta { frame, .. } = next.expect("expected root turn end") else {
            continue;
        };
        assert_eq!(frame.stream_id, sid);
        let delta = frame.delta;
        assert!(
            !serde_json::to_string(&delta)
                .expect("delta")
                .contains(CODEX_UNKNOWN_SECRET)
        );
        let child = delta.subagent_session_id.as_deref();
        if let Some(delegation) = delta.delegation {
            children.push(delegation.subagent_session_id);
        }
        if let Some(notice) = delta.diagnostic_notice {
            assert_eq!(notice.kind, DiagnosticNoticeKind::UnsupportedReverseRequest);
            let method = notice.method.as_deref().expect("sanitized method");
            let owner = expected
                .remove(method)
                .expect("unexpected or duplicate diagnostic");
            assert_eq!(child, owner, "{method}");
            assert_eq!(notice.subagent_session_id.as_deref(), owner);
        }
        if let Some(card) = delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            assert!(children.iter().any(|id| id == "child-a"));
            assert_eq!(child, Some("child-a"));
            assert_eq!(card.subagent_session_id.as_deref(), child);
            interactions.push("approval");
            client
                .approval_decide(sid, &card.approval_id, PermissionDecisionInput::Cancelled)
                .await
                .expect("cancel child approval");
        }
        if let Some(card) = delta.elicitation_card
            && card.status == ElicitationCardStatus::Pending
        {
            assert!(children.iter().any(|id| id == "child-a"));
            assert_eq!(child, Some("child-a"));
            assert_eq!(card.subagent_session_id.as_deref(), child);
            interactions.push("question");
            respond_elicitation(
                client,
                sid,
                &card.elicitation_id,
                ElicitationDecisionInput::Cancelled,
            )
            .await
            .expect("cancel child question");
        }
        assert!(!delta.item_key.ends_with(":error"));
        if child.is_none() && delta.item_key.ends_with(":turn_end") {
            break;
        }
    }
    assert_eq!(children, ["child-a", "child-b"]);
    assert!(expected.is_empty(), "missing diagnostics: {expected:?}");
    assert_eq!(interactions, ["approval", "question"]);
}
