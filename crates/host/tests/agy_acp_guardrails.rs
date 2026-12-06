//! `auriga-host` Google Antigravity (`agy`) 官方 ACP 运行时及防封号风控护栏端到端集成测试
//! （`ACP-031`、`ACP-032`、`ACP-033`、`DAEM-024`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    AccessScope, ClientFrame, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, EmptyCommandParams, ExternalSessionPreviewParams, ExternalSessionPromptParams,
    ExternalSessionsListParams, HarnessCircuitReasonWire, HarnessCircuitResetParams,
    HarnessCircuitStateWire, HarnessConfigUpdateParams, HarnessDeploymentAdvisoryWire, HelloFrame,
    HostConcurrencyUpdateParams, PermissionDecisionInput, RemoteEnableParams, ServerFrame,
    SessionCancelParams, SessionCreateParams, SessionDeleteHardParams, SessionHistoryPageParams,
    SessionListParams, SessionPrewarmParams, SessionPromptParams, TimelineItemKind,
};
use auriga_control_plane::domain::trust::{
    LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind,
};
use auriga_control_plane::ports::blob::BlobLeasePort as _;
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_host::harness_guardrails::HARNESS_CONFIG_FILE_NAME;
use auriga_host::logging::{RotatingLogConfig, init_host_logging, redact_sensitive_text};
use auriga_host::login_env::LoginEnvProvider;
use auriga_host::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::HostPaths;
use auriga_platform::env::LoginEnvSnapshot;
use serde_json::Value;
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir, admit_remote_client_grant,
    assert_dir_zero_secret_occurrences, find_mock_acp_exe, live_os_process_ids,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn build_mock_agy_registry(extra_env: BTreeMap<String, String>) -> HarnessRegistryConfig {
    let mut agy_env = extra_env.clone();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());

    let mut codex_env = extra_env;
    codex_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());

    let mock_exe = find_mock_acp_exe();
    let mut cfg = HarnessRegistryConfig::new();
    cfg.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env,
        },
    );
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: mock_exe,
            args: Vec::new(),
            env_overrides: codex_env,
        },
    );
    cfg
}

fn build_isolated_host_config(
    tmp: &TempTestDir,
    registry: HarnessRegistryConfig,
    login_env: LoginEnvSnapshot,
) -> (HostPaths, PathBuf, HeadlessHostConfig) {
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("workspace");
    let paths = HostPaths::from_data_dir(data_dir, &log_dir).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone());
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(login_env)));
    (paths, ws, cfg)
}

fn count_lines_non_empty(path: &Path) -> usize {
    let Ok(text) = fs::read_to_string(path) else {
        return 0;
    };
    text.lines().filter(|l| !l.trim().is_empty()).count()
}

async fn run_command_async(mut cmd: Command) -> std::process::Output {
    tokio::task::spawn_blocking(move || cmd.output().expect("run command"))
        .await
        .expect("join command task")
}

fn collect_source_files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_source_files_under(&p, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str())
            && matches!(ext, "rs" | "ts" | "tsx")
        {
            out.push(p);
        }
    }
}

fn assert_zero_credential_touch_in_production_src() {
    let root = repo_root();
    let mut src_files = Vec::new();
    for entry in fs::read_dir(root.join("crates"))
        .expect("crates dir")
        .flatten()
    {
        let src_dir = entry.path().join("src");
        if src_dir.is_dir() {
            collect_source_files_under(&src_dir, &mut src_files);
        }
    }
    collect_source_files_under(
        &root.join("clients/packages/contract-client/src"),
        &mut src_files,
    );
    collect_source_files_under(
        &root.join("clients/apps/desktop-workbench/src"),
        &mut src_files,
    );

    let forbidden = [".config/antigravity", "antigravity-cli"];
    for file in src_files {
        let content = fs::read_to_string(&file).expect("read source file");
        let prod_slice = content.split("#[cfg(test)]").next().unwrap_or(&content);
        let code_only: String = prod_slice
            .lines()
            .filter(|line| {
                let t = line.trim_start();
                !t.starts_with("//")
            })
            .collect::<Vec<_>>()
            .join("\n");
        for needle in forbidden {
            assert!(
                !code_only.contains(needle),
                "生产源码 {} 不得触碰 Antigravity 凭证目录 {needle}",
                file.display()
            );
        }
    }
}

async fn run_prompt_until_terminal(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    session_id: &str,
    text: &str,
    auto_approve: bool,
) -> Result<(String, Vec<String>), (ContractErrorCategory, String)> {
    let mut buffered_non_sub = Vec::new();
    let _ = client.subscribe_cursor(sub_id, session_id, None).await;
    // 清空订阅初始空态探测期间进入 buffer 的旧帧后正式发问
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await?;

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut collected_text = String::new();
    let mut subagents_seen = Vec::new();
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(
            !rem.is_zero(),
            "等待 {session_id} 回合结束超时，当前文本={collected_text}"
        );
        let frame = tokio::time::timeout(rem, client.recv_frame())
            .await
            .expect("stream recv timeout")
            .expect("stream closed");
        match frame {
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == sub_id => {
                if let Some(sub_id_ev) = frame
                    .delta
                    .delegation
                    .as_ref()
                    .map(|d| &d.subagent_session_id)
                    .or(frame.delta.subagent_session_id.as_ref())
                    && !subagents_seen.contains(sub_id_ev)
                {
                    subagents_seen.push(sub_id_ev.clone());
                }
                if let Some(card) = frame.delta.approval_card.as_ref()
                    && auto_approve
                {
                    let opt = card
                        .options
                        .first()
                        .map_or_else(|| "allow_once".to_owned(), |o| o.option_id.clone());
                    let _ = client
                        .approval_decide(
                            session_id,
                            &card.approval_id,
                            PermissionDecisionInput::Selected { option_id: opt },
                        )
                        .await;
                }
                if frame.delta.item_key.ends_with(":turn_end") {
                    if let Some(t) = frame.delta.text_delta.as_deref() {
                        collected_text.push_str(t);
                    }
                    break;
                }
                if frame.delta.item_key.ends_with(":error") {
                    return Err((
                        ContractErrorCategory::InternalUnavailable,
                        frame.delta.text_delta.clone().unwrap_or_default(),
                    ));
                }
                if frame.delta.kind == TimelineItemKind::AssistantMessage
                    && let Some(chunk) = frame.delta.text_delta.as_deref()
                {
                    collected_text.push_str(chunk);
                }
            }
            other => {
                buffered_non_sub.push(other);
            }
        }
    }
    let _ = buffered_non_sub;
    Ok((collected_text, subagents_seen))
}

async fn create_test_session(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    harness_id: &str,
    title: &str,
) -> String {
    match client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: harness_id.to_owned(),
            title: Some(title.to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create session")
    {
        CommandResponse::SessionCreate(r) => r.session_id,
        other => panic!("expected SessionCreate, got {other:?}"),
    }
}

async fn start_busy_perm_session(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    session_id: &str,
) -> String {
    let _ = client.subscribe_cursor(sub_id, session_id, None).await;
    let prompt_res = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: "[PERM_ASK] hold-busy".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("start busy perm prompt");
    assert!(matches!(prompt_res, CommandResponse::SessionPrompt(_)));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "等待 {session_id} 进入待审批忙碌态超时");
        let frame = tokio::time::timeout(rem, client.recv_frame())
            .await
            .expect("recv approval timeout")
            .expect("stream closed");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == sub_id
            && let Some(card) = frame.delta.approval_card
        {
            return card.approval_id;
        }
    }
}

async fn finish_busy_perm_session(
    client: &mut InProcessProtocolClient,
    sub_id: &str,
    session_id: &str,
    approval_id: &str,
) {
    let _ = client
        .approval_decide(
            session_id,
            approval_id,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        )
        .await
        .expect("approve busy session");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "等待 {session_id} 审批后回合结束超时");
        let frame = tokio::time::timeout(rem, client.recv_frame())
            .await
            .expect("recv turn_end timeout")
            .expect("stream closed");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == sub_id
            && frame.delta.item_key.ends_with(":turn_end")
        {
            break;
        }
    }
}

async fn connect_local_admin_cli(host: &HeadlessHost) -> InProcessProtocolClient {
    let trust = host.trust_gate();
    let uid =
        OsUserId::new(auriga_platform::ipc::current_os_user_id().expect("current os user id"))
            .expect("non-empty os user id");
    let grant = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(uid),
        )
        .expect("admit local admin cli");
    InProcessProtocolClient::connect_pre_authorized(
        host,
        grant,
        ClientKind::LocalAdminCli,
        AccessScope::LocalAdmin,
    )
    .await
}

async fn connect_remote_notifier(host: &HeadlessHost, device_id: &str) -> InProcessProtocolClient {
    let trust = host.trust_gate();
    let local = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit local owner for notifier pairing");
    let admin = local.admin_token().expect("admin token");
    trust
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: device_id.to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 42,
                },
                public_key: vec![5, 6, 7, 8],
            },
        )
        .expect("approve notifier");
    let grant = trust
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

#[tokio::test]
async fn acp_031_agy_env_sanitization_zero_credentials_agent_loop_and_subagent_guardrails() {
    // 1. 验证命令解析优先级与 AURIGA_AGY_ACP_CMD/ARGS 规格
    let reg_default = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some(" /usr/local/bin/agy ".to_owned()),
        _ => None,
    });
    let agy_spec = reg_default.get("agy").expect("agy registered");
    assert_eq!(agy_spec.args, vec![OsString::from("acp")]);

    let reg_override = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some("/opt/agy-custom".to_owned()),
        "AURIGA_AGY_ACP_ARGS" => Some("--acp --stdio".to_owned()),
        _ => None,
    });
    assert_eq!(
        reg_override.get("agy").expect("agy override").args,
        vec![OsString::from("--acp"), OsString::from("--stdio")]
    );

    // 2. 源码级零凭证触碰校验
    assert_zero_credential_touch_in_production_src();

    // 3. 启动隔离宿主并校验环境最小化净化 + Windows .cmd 拒斥 + v2/v1 Loop + 子代理护栏
    let tmp = TempTestDir::new("acp026-agy");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_host=debug"),
    );

    let decoy_home = tmp.sub("decoy-home");
    let decoy_agy_dir = decoy_home.join(".config/antigravity");
    let decoy_cli_dir = decoy_home.join(".gemini/antigravity-cli");
    fs::create_dir_all(&decoy_agy_dir).expect("decoy agy");
    fs::create_dir_all(&decoy_cli_dir).expect("decoy cli");
    let secret_sentinel = "ANTIGRAVITY_SECRET_SENTINEL_9981";
    fs::write(decoy_agy_dir.join("tokens.json"), secret_sentinel).expect("write decoy");
    fs::write(decoy_cli_dir.join("session.json"), secret_sentinel).expect("write decoy cli");

    let dump_file = tmp.sub("env_dump.json");
    let mock_exe = find_mock_acp_exe();
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned());
    agy_env.insert(
        "AURIGA_MOCK_ENV_DUMP_FILE".to_owned(),
        dump_file.to_string_lossy().into_owned(),
    );

    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env.clone(),
        },
    );

    let mut raw_env = BTreeMap::new();
    raw_env.insert("PATH".to_owned(), String::new());
    raw_env.insert(
        "AURIGA_LOCAL_IPC_ENDPOINT".to_owned(),
        "\\\\.\\pipe\\secret-ipc".to_owned(),
    );
    raw_env.insert(
        "AURIGA_OWNER_CHANNEL".to_owned(),
        "secret-owner-chan".to_owned(),
    );
    raw_env.insert("HOME".to_owned(), decoy_home.to_string_lossy().into_owned());
    raw_env.insert(
        "USERPROFILE".to_owned(),
        decoy_home.to_string_lossy().into_owned(),
    );
    let login_snap = LoginEnvSnapshot::from_filtered_map(raw_env);

    let (paths, ws, cfg) = build_isolated_host_config(&tmp, registry, login_snap);

    // Windows 无 Shell 边界测试：.cmd 拒斥 + doctor 过滤不误报
    #[cfg(windows)]
    {
        let cmd_dir = tmp.sub("win-cmd-bin");
        fs::create_dir_all(&cmd_dir).expect("cmd_dir");
        let agy_cmd_path = cmd_dir.join("agy.cmd");
        fs::write(&agy_cmd_path, "@echo off\r\nexit /b 0\r\n").expect("write agy.cmd");

        let mut env_map = BTreeMap::new();
        env_map.insert("PATH".to_owned(), cmd_dir.to_string_lossy().into_owned());
        let cmd_only_snap = LoginEnvSnapshot::from_filtered_map(env_map);
        let cmd_probe = cmd_only_snap.probe_paths(&["agy"]);
        assert!(
            auriga_host::harness_guardrails::filter_detected_binary_path(
                cmd_probe.binaries.get("agy").cloned().flatten()
            )
            .is_none(),
            "Windows .cmd 脚本不得被判定为直接可执行二进制"
        );
    }

    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    #[cfg(windows)]
    {
        let bad_cmd_err = client
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: Some(
                        tmp.sub("win-cmd-bin/agy.cmd")
                            .to_string_lossy()
                            .into_owned(),
                    ),
                    max_concurrent_processes: Some(2),
                },
            ))
            .await
            .expect_err("Windows .cmd custom_program 必须拒绝");
        assert_eq!(bad_cmd_err.0, ContractErrorCategory::InvalidRequest);
    }

    // 校验 custom_program 覆盖优先级与非空参数规范
    let upd = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(mock_exe.to_string_lossy().into_owned()),
                max_concurrent_processes: Some(2),
            },
        ))
        .await
        .expect("custom_program update ok");
    let CommandResponse::HarnessConfigUpdate(item) = upd else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(
        item.custom_program,
        Some(mock_exe.to_string_lossy().into_owned())
    );

    // 跑通 v2 会话 + 子代理深度(3)与速率(16/10s)突发护栏
    let created = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("agy-v2-guardrail".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create agy v2 session");
    let CommandResponse::SessionCreate(created) = created else {
        panic!("expected SessionCreate");
    };

    let (text_v2, subagents_v2) = run_prompt_until_terminal(
        &mut client,
        "sub-v2",
        &created.session_id,
        "[SUBAGENT_GUARDRAIL_BURST]",
        false,
    )
    .await
    .expect("v2 guardrail turn ok");
    assert!(
        text_v2.contains("root-after-guardrail-ok"),
        "子代理超深/超频拦截后根会话仍须正常收敛：{text_v2}"
    );
    // depth 1..=3 共 3 个，plus burst 前 13 个（总限 16），第 4 层与第 17.. 个被截断
    assert_eq!(
        subagents_v2.len(),
        16,
        "仅允许最多 16 个（含深度 1..=3）合法子代理建立路由：{subagents_v2:?}"
    );
    assert!(
        subagents_v2.iter().any(|s| s == "v2-depth-3"),
        "第 3 层合法子代理必须建立路由"
    );
    assert!(
        !subagents_v2.iter().any(|s| s == "v2-depth-4"),
        "第 4 层超深子代理绝对禁止建路"
    );

    // 核查子进程环境变量净化（零 IPC 线索、传入 ["acp"] 参数）
    let dump_bytes = fs::read(&dump_file).expect("read env_dump.json");
    let dump_json: Value = serde_json::from_slice(&dump_bytes).expect("parse env_dump");
    assert_eq!(
        dump_json["args"],
        serde_json::json!(["acp"]),
        "agy 必须接收标准 acp 子命令参数"
    );
    let env_keys: Vec<String> = serde_json::from_value(dump_json["env_keys"].clone()).unwrap();
    assert!(
        !env_keys
            .iter()
            .any(|k| k == "AURIGA_OWNER_CHANNEL" || k.starts_with("AURIGA_LOCAL_IPC_")),
        "agy 子进程环境不得泄漏本机 IPC 线索：{env_keys:?}"
    );

    // 验证 v1 回退与反向审批（mock_acp_harness 不开 AURIGA_MOCK_ACP_V2 时自动协商 v1）
    let tmp_v1 = TempTestDir::new("acp026-v1");
    let mut v1_env = BTreeMap::new();
    v1_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    let mut reg_v1 = HarnessRegistryConfig::new();
    reg_v1.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe,
            args: vec![OsString::from("acp")],
            env_overrides: v1_env,
        },
    );
    let (_, ws_v1, cfg_v1) = build_isolated_host_config(
        &tmp_v1,
        reg_v1,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host_v1 = HeadlessHost::start(cfg_v1).expect("start v1 host");
    let mut client_v1 = InProcessProtocolClient::connect_local_owner(&host_v1).await;
    let c_v1 = client_v1
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_v1.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("agy-v1-loop".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create v1 session");
    let CommandResponse::SessionCreate(c_v1) = c_v1 else {
        panic!("expected SessionCreate");
    };
    let (v1_perm_text, _) = run_prompt_until_terminal(
        &mut client_v1,
        "sub-v1-perm",
        &c_v1.session_id,
        "[PERM_ASK]",
        true,
    )
    .await
    .expect("v1 approval turn ok");
    assert!(!v1_perm_text.is_empty(), "v1 审批完成后应收到文本响应");

    host_v1.shutdown().await;
    let managed_before = live_os_process_ids().map(|mut p| {
        p.retain(|pid| host.process_registry().is_pid_managed(*pid));
        p
    });
    host.shutdown().await;
    let live_after = live_os_process_ids().expect("live pids");
    if let Ok(managed) = managed_before {
        let alive: Vec<_> = managed
            .into_iter()
            .filter(|p| live_after.contains(p))
            .collect();
        assert!(alive.is_empty(), "停机后受管进程树必须归零：{alive:?}");
    }
    let _ = paths;
    assert_dir_zero_secret_occurrences(&log_dir, &[secret_sentinel, "\\\\.\\pipe\\secret-ipc"]);
}

#[tokio::test]
async fn acp_032_concurrency_gate_dynamic_resize_singleflight_and_shutdown_cleanup() {
    let tmp = TempTestDir::new("acp027-concurrency");
    let spawn_file = tmp.sub("spawns.log");
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    agy_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "200".to_owned());
    agy_env.insert("MOCK_ACP_PREVIEW_DELAY_MS".to_owned(), "200".to_owned());

    let registry = build_mock_agy_registry(agy_env);
    let (_paths, ws, mut cfg) = build_isolated_host_config(
        &tmp,
        registry,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_request_timeout = Duration::from_millis(1200);
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 校验 agy 默认并发 2 及边界 0/1/3/4 强钳制至 1..=3（codex 不受限）
    let CommandResponse::HarnessConfigList(list0) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list0")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_default = list0
        .harnesses
        .iter()
        .find(|i| i.harness_id == "agy")
        .expect("agy item");
    assert_eq!(agy_default.max_concurrent_processes, 2);
    assert_eq!(agy_default.min_concurrent_processes, 1);
    assert_eq!(agy_default.max_concurrent_processes_limit, 3);

    for (raw_limit, clamped) in [(0_u32, 1_u32), (1, 1), (3, 3), (4, 3), (2, 2)] {
        let CommandResponse::HarnessConfigUpdate(updated) = client
            .send_command(CommandPayload::HarnessConfigUpdate(
                HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: None,
                    max_concurrent_processes: Some(raw_limit),
                },
            ))
            .await
            .expect("update clamp")
        else {
            panic!("expected HarnessConfigUpdate");
        };
        assert_eq!(updated.max_concurrent_processes, clamped);
    }

    // codex 上限不受 agy 1..=3 限制（允许设为 12）
    let CommandResponse::HarnessConfigUpdate(codex_upd) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                max_concurrent_processes: Some(12),
            },
        ))
        .await
        .expect("codex update")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(codex_upd.max_concurrent_processes, 12);

    // 2. 只读 Singleflight 去重合并：5 并发同键 list + 5 并发同键 preview 均只拉起 1 次子进程，且零落库 transcript.db
    let _ = fs::remove_file(&spawn_file);
    let mut list_clients = Vec::new();
    for _ in 0..5 {
        list_clients.push(InProcessProtocolClient::connect_local_owner(&host).await);
    }
    let list_futs = list_clients.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
    });
    let list_results = futures_util::future::join_all(list_futs).await;
    for res in &list_results {
        let CommandResponse::ExternalSessionsList(page) = res.as_ref().expect("list ok") else {
            panic!("expected ExternalSessionsList");
        };
        assert_eq!(page.sessions.len(), 2);
    }
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        1,
        "5 次同键 external_sessions_list 仅可拉起 1 次子进程"
    );

    // 异键 list 不合并（再起 1 次）
    let _ = client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: Some("ext-page-2".to_owned()),
            },
        ))
        .await
        .expect("different cursor list");
    assert_eq!(count_lines_non_empty(&spawn_file), 2);

    // 5 次同键 preview 仅拉起 1 次，且零持久化 transcript.db
    let preview_futs = list_clients.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
    });
    let preview_results = futures_util::future::join_all(preview_futs).await;
    for res in &preview_results {
        let CommandResponse::ExternalSessionPreview(prev) = res.as_ref().expect("preview ok")
        else {
            panic!("expected ExternalSessionPreview");
        };
        assert!(!prev.items.is_empty());
    }
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        3,
        "5 次同键 external_session_preview 仅可额外拉起 1 次子进程"
    );
    let ts = host.transcript_store().expect("transcript_store");
    let snap = ts
        .recovery_snapshot("ext-nat-1")
        .expect("recovery_snapshot");
    assert!(
        !snap.is_dirty && snap.watermark.is_none(),
        "只读预览绝不能向 transcript.db 落库"
    );

    // 3. 闲置热会话优先驱逐放行对照：上限设为 2，先跑完两个闲置短回合 s_idle_1/s_idle_2，再发起第 3 个 s_idle_3 自动驱逐并透明 resume
    let _ = fs::remove_file(&spawn_file);
    let resume_log = tmp.sub("acp032-resume.log");
    let mut agy_env_with_resume = BTreeMap::new();
    agy_env_with_resume.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env_with_resume.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    agy_env_with_resume.insert(
        "AURIGA_MOCK_RESUME_LOG".to_owned(),
        resume_log.to_string_lossy().into_owned(),
    );
    host.harness_adapter().set_command(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env_with_resume,
        },
    );

    let s_idle_1 = create_test_session(&mut client, &ws, "agy", "idle-1").await;
    let s_idle_2 = create_test_session(&mut client, &ws, "agy", "idle-2").await;
    let s_idle_3 = create_test_session(&mut client, &ws, "agy", "idle-3").await;
    let _ = run_prompt_until_terminal(&mut client, "sub-idle-1", &s_idle_1, "warm-1", false)
        .await
        .expect("warm idle-1");
    tokio::time::sleep(Duration::from_millis(20)).await;
    let _ = run_prompt_until_terminal(&mut client, "sub-idle-2", &s_idle_2, "warm-2", false)
        .await
        .expect("warm idle-2");

    // 仅存在闲置热保活 agy 会话时，发起第 3 个 s_idle_3 必须自动优先驱逐最旧闲置会话 s_idle_1 并放行。
    let (res3, _) =
        run_prompt_until_terminal(&mut client, "sub-idle-3", &s_idle_3, "evict-ok", false)
            .await
            .expect("第 3 个请求应自动驱逐闲置热会话并放行");
    assert!(res3.contains("ack:"));

    // 向已被驱逐的 s_idle_1 再发一条消息（将触发驱逐当前最旧闲置 s_idle_2 并通过 session/resume 恢复 s_idle_1）。
    let (res1_after, _) = run_prompt_until_terminal(
        &mut client,
        "sub-idle-1-resume",
        &s_idle_1,
        "after-evict-resume",
        false,
    )
    .await
    .expect("被驱逐会话后续消息应透明 session/resume 续接");
    assert!(res1_after.contains("ack:"));
    let resume_content = fs::read_to_string(&resume_log).unwrap_or_default();
    assert!(
        resume_content.contains("resume:"),
        "被驱逐会话再次唤醒必须触发 session/resume：{resume_content}"
    );
    for sid in [s_idle_1, s_idle_2, s_idle_3] {
        let _ = client
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await
            .expect("cleanup idle sessions");
    }

    // 4. 真实活跃/待审批会话占满确定性拒绝 + 动态降限为 1 不超发
    let s1 = create_test_session(&mut client, &ws, "agy", "slot-1").await;
    let s2 = create_test_session(&mut client, &ws, "agy", "slot-2").await;
    let s3 = create_test_session(&mut client, &ws, "agy", "slot-3").await;
    let mut c_busy_1 = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut c_busy_2 = InProcessProtocolClient::connect_local_owner(&host).await;
    let appr_1 = start_busy_perm_session(&mut c_busy_1, "sub-busy-1", &s1).await;
    let appr_2 = start_busy_perm_session(&mut c_busy_2, "sub-busy-2", &s2).await;

    // 真实待审批忙碌态占满 2/2 后，第 3 个 SessionPrompt 绝不误杀在途会话并在 500ms 门控超时返回 InternalUnavailable。
    let s3_err = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "blocked-by-gate".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("真实活跃占满上限 2 时第 3 个 SessionPrompt 应超时受阻");
    assert_eq!(s3_err.0, ContractErrorCategory::InternalUnavailable);

    // 2 个在途时动态下调上限为 1，批准并删除 s1 后仍剩 1 个真实忙碌 s2（active == 1 >= limit == 1），s3 仍受阻不超发。
    let CommandResponse::HarnessConfigUpdate(resized) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: None,
                max_concurrent_processes: Some(1),
            },
        ))
        .await
        .expect("resize down to 1")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(resized.max_concurrent_processes, 1);

    finish_busy_perm_session(&mut c_busy_1, "sub-busy-1", &s1, &appr_1).await;
    let _ = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: s1.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete s1");
    // 硬删除 s1 后仍剩 1 个真实活跃（active == 1 >= limit == 1），等待其回收降至 1 后 s3 仍受阻不超发
    let s1_reap_dl = Instant::now() + Duration::from_secs(3);
    while host.harness_adapter().total_active_process_count() > 1 && Instant::now() < s1_reap_dl {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let still_full = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "still-blocked-by-limit-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("动态降限为 1 且仍有 1 个真实忙碌会话时不应超发第 2 个");
    assert_eq!(still_full.0, ContractErrorCategory::InternalUnavailable);

    // 批准并硬删除 s2 后等待活跃数归零（active == 0 < limit == 1），立即放行 s3。
    finish_busy_perm_session(&mut c_busy_2, "sub-busy-2", &s2, &appr_2).await;
    let _ = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: s2.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete s2");
    let s2_reap_dl = Instant::now() + Duration::from_secs(3);
    while host.harness_adapter().total_active_process_count() > 0 && Instant::now() < s2_reap_dl {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let s3_ok = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s3.clone(),
            text: "released-ok".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("归零后立即恢复放行");
    assert!(matches!(s3_ok, CommandResponse::SessionPrompt(_)));

    // 停机后检查 active_processes 指标与 OS 进程表归零
    let managed_before_stop: Vec<u32> = live_os_process_ids()
        .expect("live pids")
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect();
    host.shutdown().await;
    assert_eq!(host.harness_adapter().total_active_process_count(), 0);
    let live_after_stop = live_os_process_ids().expect("live pids after stop");
    assert!(
        managed_before_stop
            .iter()
            .all(|pid| !live_after_stop.contains(pid)),
        "停机后受管进程树必须全部退出归零"
    );

    // 4. 独立验证 Singleflight Leader 报错与停机取消下 Drop 守卫立即唤醒全部 Follower
    let tmp_sf = TempTestDir::new("acp027-sf-fail");
    let mut err_env = BTreeMap::new();
    err_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    err_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "120".to_owned());
    err_env.insert(
        "MOCK_ACP_LIST_RPC_ERROR_CODE".to_owned(),
        "-32601".to_owned(),
    );
    let (_p2, ws2, cfg2) = build_isolated_host_config(
        &tmp_sf,
        build_mock_agy_registry(err_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host2 = HeadlessHost::start(cfg2).expect("start host2");
    let mut cs = Vec::new();
    for _ in 0..4 {
        cs.push(InProcessProtocolClient::connect_local_owner(&host2).await);
    }
    let fail_res = futures_util::future::join_all(cs.iter_mut().map(|c| {
        c.send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws2.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
    }))
    .await;
    for r in fail_res {
        let err = r.expect_err("all followers fail cleanly");
        assert_eq!(err.0, ContractErrorCategory::CapabilityUnsupported);
    }
    host2.shutdown().await;

    // 5. 停机取消场景下 Singleflight Leader 与全部 Follower 同步唤醒返回且不阻塞或遗留子进程
    let tmp_hold = TempTestDir::new("acp027-sf-cancel");
    let mut hold_env = BTreeMap::new();
    hold_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    hold_env.insert("MOCK_ACP_PREVIEW_HOLD".to_owned(), "1".to_owned());
    let (_p3, ws3, mut cfg3) = build_isolated_host_config(
        &tmp_hold,
        build_mock_agy_registry(hold_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg3.harness_request_timeout = Duration::from_secs(10);
    let host3 = HeadlessHost::start(cfg3).expect("start host3");
    let mut c3_a = InProcessProtocolClient::connect_local_owner(&host3).await;
    let mut c3_b = InProcessProtocolClient::connect_local_owner(&host3).await;
    let ws3_str = ws3.to_string_lossy().into_owned();
    c3_a.send_raw(ClientFrame::Command {
        request_id: "hold-1".to_owned(),
        command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            harness_id: "agy".to_owned(),
            workspace_path: ws3_str.clone(),
            native_session_id: "ext-hold-1".to_owned(),
        }),
    })
    .await;
    c3_b.send_raw(ClientFrame::Command {
        request_id: "hold-2".to_owned(),
        command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            harness_id: "agy".to_owned(),
            workspace_path: ws3_str,
            native_session_id: "ext-hold-1".to_owned(),
        }),
    })
    .await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    host3.shutdown().await;
    let r1 = tokio::time::timeout(Duration::from_secs(3), c3_a.recv_frame())
        .await
        .expect("shutdown unblocks leader");
    let r2 = tokio::time::timeout(Duration::from_secs(3), c3_b.recv_frame())
        .await
        .expect("shutdown unblocks follower");
    assert!(
        !matches!(
            r1,
            Some(ServerFrame::CommandResult {
                outcome: auriga_contract::CommandOutcome::Ok { .. },
                ..
            })
        ) && !matches!(
            r2,
            Some(ServerFrame::CommandResult {
                outcome: auriga_contract::CommandOutcome::Ok { .. },
                ..
            })
        ),
        "停机取消应立刻解除 Leader 与 Follower 而不返回成功"
    );
}

#[tokio::test]
async fn acp_033_circuit_breaker_classification_short_circuit_immunity_and_manual_reset() {
    let tmp = TempTestDir::new("acp028-circuit");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_host=debug"),
    );

    let spawn_file = tmp.sub("spawns.log");
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );

    let (_paths, ws, mut cfg) = build_isolated_host_config(
        &tmp,
        build_mock_agy_registry(agy_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_turn_idle_timeout = Duration::from_millis(800);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "dev-remote-circuit");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    // 辅助：创建新会话并跑特定风险提示词
    let raw_secret_401 = "ANTIGRAVITY_RAW_SECRET_401_UNPREFIXED";
    let raw_secret_403 = "ANTIGRAVITY_RAW_SECRET_403_UNPREFIXED";
    let raw_secret_429 = "ANTIGRAVITY_RAW_SECRET_429_UNPREFIXED";

    for (idx, (prompt_cmd, expected_reason)) in [
        (
            format!("[RPC_ERR:401:Unauthorized {raw_secret_401}]"),
            HarnessCircuitReasonWire::AuthRequired,
        ),
        (
            format!("[STDERR_EXIT:403 Terms of Service restricted {raw_secret_403}]"),
            HarnessCircuitReasonWire::TosRestricted,
        ),
        (
            format!("[RPC_ERR:429:Quota exhausted rate limit {raw_secret_429}]"),
            HarnessCircuitReasonWire::QuotaExhausted,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let CommandResponse::SessionCreate(created) = owner
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws.to_string_lossy().into_owned(),
                harness_id: "agy".to_owned(),
                title: Some(format!("risk-probe-{idx}")),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }))
            .await
            .expect("create session")
        else {
            panic!("expected SessionCreate");
        };
        let sub_name = format!("sub-risk-{idx}");
        let err = run_prompt_until_terminal(
            &mut owner,
            &sub_name,
            &created.session_id,
            &prompt_cmd,
            false,
        )
        .await
        .expect_err("must trigger risk error");
        assert!(
            !err.1.contains(raw_secret_401)
                && !err.1.contains(raw_secret_403)
                && !err.1.contains(raw_secret_429),
            "上行错误消息绝不得泄漏原始自由文本秘文：{}",
            err.1
        );

        let CommandResponse::HarnessConfigList(cfg_list) = owner
            .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
            .await
            .expect("list after trip")
        else {
            panic!("expected HarnessConfigList");
        };
        let agy_state = cfg_list
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy item");
        assert_eq!(agy_state.circuit_state, HarnessCircuitStateWire::Open);
        assert_eq!(agy_state.circuit_reason, expected_reason);
        let detail = agy_state.circuit_detail.as_deref().unwrap_or("");
        assert!(
            !detail.contains("ANTIGRAVITY_RAW_SECRET"),
            "circuit_detail 不得包含合成秘文：{detail}"
        );

        // 重置恢复 Closed 以测下一类风控
        let _ = owner
            .send_command(CommandPayload::HarnessCircuitReset(
                HarnessCircuitResetParams {
                    harness_id: "agy".to_owned(),
                },
            ))
            .await
            .expect("reset circuit");
    }

    // 创建一个既有正常 agy 会话（留作只读订阅/分页对照与在途 Open 短路验证）
    let CommandResponse::SessionCreate(kept_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("kept-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create kept agy")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-kept-1",
        &kept_agy.session_id,
        "hello",
        false,
    )
    .await
    .expect("kept agy first normal turn");

    // 验证非风控错误免疫（-32601、普通超时、用户主动取消）
    let CommandResponse::SessionCreate(imm_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("imm-32601-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create imm_agy")
    else {
        panic!("expected SessionCreate");
    };
    let _err_32601 = run_prompt_until_terminal(
        &mut owner,
        "sub-32601",
        &imm_agy.session_id,
        "[RPC_ERR:-32601:Method not found]",
        false,
    )
    .await
    .expect_err("-32601 err");

    let CommandResponse::HarnessConfigList(after_imm) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after -32601")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        after_imm
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy")
            .circuit_state,
        HarnessCircuitStateWire::Closed,
        "-32601 绝不可误触发风控熔断"
    );

    // 验证用户主动 cancel 也不触发熔断
    let CommandResponse::SessionCreate(cancel_agy) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("cancel-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create cancel_agy")
    else {
        panic!("expected SessionCreate");
    };
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: cancel_agy.session_id.clone(),
            text: "[SLOW_CANCEL]".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await;
    let _ = owner
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: cancel_agy.session_id.clone(),
        }))
        .await;
    let CommandResponse::HarnessConfigList(after_cancel) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after cancel")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        after_cancel
            .harnesses
            .iter()
            .find(|i| i.harness_id == "agy")
            .expect("agy")
            .circuit_state,
        HarnessCircuitStateWire::Closed
    );
    let _ = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: cancel_agy.session_id.clone(),
            cleanup_worktree: false,
        }))
        .await
        .expect("delete cancel_agy");
    tokio::time::sleep(Duration::from_millis(120)).await;

    // 再次打开熔断（429），然后严格校验 Open 态短路与零子进程拉起
    let CommandResponse::SessionCreate(trip_open_sess) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("trip-open-429".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create trip_open_sess")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-trip-open",
        &trip_open_sess.session_id,
        "[RPC_ERR:429:rate limit exceeded]",
        false,
    )
    .await
    .expect_err("trip open");

    // 清零 spawn 计数器，核查后续所有路径均短路且不消费临时 Blob / 不入库外部会话
    let _ = fs::remove_file(&spawn_file);

    let err_create = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("blocked-create".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect_err("blocked create");
    assert_eq!(err_create.0, ContractErrorCategory::HarnessQuotaExhausted);

    // 暂存临时 Blob，发往 kept_agy，核查短路后该临时 Blob 仍保持可释放未转正状态
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    host.blob_lease_adapter()
        .stage_ephemeral_blob(
            "acp028-open-blob-1",
            "local:owner",
            "text/plain",
            b"do-not-claim-on-open-circuit",
            now_ms + 120_000,
        )
        .expect("stage blob");
    let err_prompt_blob = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: kept_agy.session_id.clone(),
            text: "should short circuit".to_owned(),
            attachment_blob_ids: vec!["acp028-open-blob-1".to_owned()],
            effort: None,
        }))
        .await
        .expect_err("blocked prompt with blob");
    assert_eq!(
        err_prompt_blob.0,
        ContractErrorCategory::HarnessQuotaExhausted
    );
    owner
        .blob_lease_release("acp028-open-blob-1")
        .await
        .expect("熔断短路期间临时 Blob 绝不能被提前认领转正，必须仍可正常释放");

    // 外部列举/预览/接管全部短路且不写 control.db
    let err_ext_list = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
        .await
        .expect_err("blocked ext list");
    assert_eq!(err_ext_list.0, ContractErrorCategory::HarnessQuotaExhausted);

    let err_ext_prev = owner
        .send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-1".to_owned(),
            },
        ))
        .await
        .expect_err("blocked ext preview");
    assert_eq!(err_ext_prev.0, ContractErrorCategory::HarnessQuotaExhausted);

    let CommandResponse::SessionList(before_ext_prompt) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list before")
    else {
        panic!("expected SessionList");
    };
    let err_ext_prompt = owner
        .send_command(CommandPayload::ExternalSessionPrompt(
            ExternalSessionPromptParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws.to_string_lossy().into_owned(),
                native_session_id: "ext-nat-unregistered".to_owned(),
                title: None,
                text: Some("blocked takeover".to_owned()),
                attachment_blob_ids: Vec::new(),
                effort: None,
            },
        ))
        .await
        .expect_err("blocked ext prompt");
    assert_eq!(
        err_ext_prompt.0,
        ContractErrorCategory::HarnessQuotaExhausted
    );
    let CommandResponse::SessionList(after_ext_prompt) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list after")
    else {
        panic!("expected SessionList");
    };
    assert_eq!(
        before_ext_prompt.sessions.len(),
        after_ext_prompt.sessions.len(),
        "熔断短路时 ExternalSessionPrompt 绝不可在 control.db 登记未授权外部会话"
    );

    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "agy 熔断开启期间所有写/执行/外部路径均必须短路且零拉起 agy 子进程"
    );

    // 同一时刻只读历史分页 & codex 会话照常工作
    let CommandResponse::SessionHistoryPage(hist) = owner
        .send_command(CommandPayload::SessionHistoryPage(
            SessionHistoryPageParams {
                session_id: kept_agy.session_id.clone(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
            },
        ))
        .await
        .expect("open 态只读历史分页仍须正常工作")
    else {
        panic!("expected SessionHistoryPage");
    };
    assert!(!hist.items.is_empty());

    let CommandResponse::SessionCreate(codex_sess) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("codex-isolated".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("codex 不受 agy 熔断影响")
    else {
        panic!("expected SessionCreate codex");
    };
    let (codex_text, _) =
        run_prompt_until_terminal(&mut owner, "sub-codex", &codex_sess.session_id, "hi", false)
            .await
            .expect("codex turn ok");
    assert!(!codex_text.is_empty());

    // RemoteClient 无权重置熔断，仅 LocalOwner 可重置
    let remote_reset_err = remote_client
        .send_command(CommandPayload::HarnessCircuitReset(
            HarnessCircuitResetParams {
                harness_id: "agy".to_owned(),
            },
        ))
        .await
        .expect_err("RemoteClient 禁止重置熔断");
    assert_eq!(remote_reset_err.0, ContractErrorCategory::Unauthorized);

    let CommandResponse::HarnessCircuitReset(reset_ok) = owner
        .send_command(CommandPayload::HarnessCircuitReset(
            HarnessCircuitResetParams {
                harness_id: "agy".to_owned(),
            },
        ))
        .await
        .expect("LocalOwner reset circuit")
    else {
        panic!("expected HarnessCircuitReset");
    };
    assert_eq!(reset_ok.circuit_state, HarnessCircuitStateWire::Closed);

    // 重置后 agy 立即恢复可新建并跑通回合
    let CommandResponse::SessionCreate(reopened) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("reopened-agy".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create after reset")
    else {
        panic!("expected SessionCreate");
    };
    let (reopen_text, _) = run_prompt_until_terminal(
        &mut owner,
        "sub-reopen",
        &reopened.session_id,
        "recovered",
        false,
    )
    .await
    .expect("recovered agy turn ok");
    assert!(!reopen_text.is_empty());

    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&log_dir, &[raw_secret_401, raw_secret_403, raw_secret_429]);

    // 补充启动阶段瞬态 stderr 崩溃直接同步映射风控枚举并触发熔断的校验
    let tmp_boot = TempTestDir::new("acp028-boot-stderr");
    let mut boot_env = BTreeMap::new();
    boot_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    boot_env.insert(
        "MOCK_ACP_EXIT_STDERR".to_owned(),
        "403 Terms of Service suspended ANTIGRAVITY_RAW_SECRET_BOOT".to_owned(),
    );
    let (_pb, ws_boot, cfg_boot) = build_isolated_host_config(
        &tmp_boot,
        build_mock_agy_registry(boot_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host_boot = HeadlessHost::start(cfg_boot).expect("start host_boot");
    let mut owner_boot = InProcessProtocolClient::connect_local_owner(&host_boot).await;
    let CommandResponse::SessionCreate(s_boot) = owner_boot
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_boot.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("boot-stderr".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create boot session")
    else {
        panic!("expected SessionCreate");
    };
    let boot_err = owner_boot
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s_boot.session_id,
            text: "trigger boot stderr".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("启动瞬态 stderr 必须直接返回 HarnessTosRestricted");
    assert_eq!(boot_err.0, ContractErrorCategory::HarnessTosRestricted);
    assert!(!boot_err.1.contains("ANTIGRAVITY_RAW_SECRET_BOOT"));
    host_boot.shutdown().await;
}

#[tokio::test]
async fn daem_024_doctor_online_offline_probe_acp_byok_and_backup_isolation() {
    let tmp = TempTestDir::new("daem021-doctor");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    let backup_file = tmp.sub("ctrl.aurigabak");
    let spawn_file = tmp.sub("spawns.log");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");

    let mock_exe = find_mock_acp_exe();
    let token_sentinel = "ANTIGRAVITY_TOKEN_SENTINEL_DAEM021";

    // 1. 离线 doctor + --probe-acp（注入敏感哨兵与 SSH_CONNECTION 探测无头合规切换）
    let auri = auri_bin_path();
    let off_doc = Command::new(&auri)
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("AURIGA_MOCK_AGENT_NAME", "antigravity-acp")
        .env("AURIGA_MOCK_AGENT_VERSION", "2.4.0")
        .env("ANTIGRAVITY_TEST_TOKEN", token_sentinel)
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_CLIENT")
        .env_remove("SSH_TTY")
        .env_remove("AURIGA_REMOTE_HEADLESS")
        .output()
        .expect("offline doctor --probe-acp");
    assert!(off_doc.status.success());
    let off_stdout = String::from_utf8_lossy(&off_doc.stdout);
    let off_stderr = String::from_utf8_lossy(&off_doc.stderr);
    assert!(
        !off_stdout.contains(token_sentinel) && !off_stderr.contains(token_sentinel),
        "doctor 输出绝不可泄漏环境变量秘文"
    );
    let off_json: Value = serde_json::from_str(&off_stdout).expect("doctor json");
    let off_harnesses = off_json["harnesses"].as_array().expect("harnesses array");
    for expected_id in ["codex", "pi", "agy"] {
        assert!(
            off_harnesses.iter().any(|h| h["harnessId"] == expected_id),
            "doctor 缺少内置 Harness {expected_id}"
        );
    }
    let off_agy = off_harnesses
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("off agy");
    assert_eq!(off_agy["binaryFound"], Value::Bool(true));
    assert_eq!(off_agy["acpProbeOk"], Value::Bool(true));
    assert_eq!(off_agy["deploymentAdvisory"], "local_single_tenant");
    assert!(
        off_agy["versionSummary"]
            .as_str()
            .is_some_and(|v| v.contains("antigravity-acp")),
        "应包含脱敏 versionSummary：{off_agy}"
    );

    // 注入 SSH_CONNECTION 离线检测无头合规推荐
    let ssh_doc = Command::new(&auri)
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("SSH_CONNECTION", "192.0.2.1 12345 192.0.2.2 22")
        .output()
        .expect("ssh offline doctor");
    assert!(ssh_doc.status.success());
    let ssh_json: Value = serde_json::from_slice(&ssh_doc.stdout).expect("ssh doctor json");
    let ssh_agy = ssh_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("ssh agy");
    assert_eq!(
        ssh_agy["deploymentAdvisory"],
        "remote_headless_byok_recommended"
    );

    // 2. 启动在线 HeadlessHost：校验 harness-config.json 持久化、备份隔离、remote_enable 动态切换与熔断跳过 --probe-acp
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    let paths = HostPaths::from_data_dir(data_dir.clone(), log_dir.clone()).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths);
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = build_mock_agy_registry(agy_env);
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    let host = HeadlessHost::start(cfg).expect("start online host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::HarnessConfigUpdate(_) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(mock_exe.to_string_lossy().into_owned()),
                max_concurrent_processes: Some(3),
            },
        ))
        .await
        .expect("persist harness-config")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    let persisted_raw =
        fs::read_to_string(data_dir.join("harness-config.json")).expect("read harness-config.json");
    let persisted_json: Value = serde_json::from_str(&persisted_raw).expect("parse harness-config");
    let agy_persisted = persisted_json["entries"]["agy"]
        .as_object()
        .expect("agy obj");
    assert_eq!(agy_persisted["enabled"], Value::Bool(true));
    assert_eq!(agy_persisted["maxConcurrentProcesses"], Value::from(3));
    assert!(!persisted_raw.contains("token") && !persisted_raw.contains("cookie"));

    // 校验 auri backup create + verify 不含本机绝对路径污染
    let mut bak_create_cmd = Command::new(&auri);
    bak_create_cmd.args([
        "backup",
        "create",
        "--data-dir",
        &data_dir.to_string_lossy(),
        "--output",
        &backup_file.to_string_lossy(),
    ]);
    let bak_out = run_command_async(bak_create_cmd).await;
    assert!(
        bak_out.status.success(),
        "backup create failed: stdout={} stderr={}",
        String::from_utf8_lossy(&bak_out.stdout),
        String::from_utf8_lossy(&bak_out.stderr)
    );
    let mut bak_ver_cmd = Command::new(&auri);
    bak_ver_cmd.args([
        "backup",
        "verify",
        "--input",
        &backup_file.to_string_lossy(),
        "--json",
    ]);
    let bak_ver = run_command_async(bak_ver_cmd).await;
    assert!(
        bak_ver.status.success(),
        "backup verify failed: stderr={}",
        String::from_utf8_lossy(&bak_ver.stderr)
    );
    let bak_text = String::from_utf8_lossy(&bak_ver.stdout);
    assert!(
        !bak_text.contains(&mock_exe.to_string_lossy().to_string()),
        "control.db 备份不得包含本机绝对 binary 路径配置：{bak_text}"
    );

    // 3. 在线 host_doctor 与 auri doctor 随 remote_enable 动态切换 BYOK 合规建议
    let CommandResponse::HostDoctor(doc_local) = owner
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor local")
    else {
        panic!("expected HostDoctor");
    };
    let doc_local_agy = doc_local
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("doc local agy");
    assert_eq!(
        doc_local_agy.deployment_advisory,
        HarnessDeploymentAdvisoryWire::LocalSingleTenant
    );

    let remote_en_res = owner
        .send_command(CommandPayload::RemoteEnable(
            auriga_contract::RemoteEnableParams {
                listen_addr: Some("127.0.0.1:0".to_owned()),
                tls_cert_pem_path: None,
                tls_key_pem_path: None,
            },
        ))
        .await
        .expect("remote_enable via local owner");
    assert!(matches!(remote_en_res, CommandResponse::RemoteEnable(_)));

    let CommandResponse::HostDoctor(doc_remote) = owner
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor remote")
    else {
        panic!("expected HostDoctor");
    };
    let doc_remote_agy = doc_remote
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("doc remote agy");
    assert_eq!(
        doc_remote_agy.deployment_advisory,
        HarnessDeploymentAdvisoryWire::RemoteHeadlessByokRecommended
    );

    // 4. 触发在线 agy 熔断 -> 归零计数 -> 在线 auri doctor --probe-acp 必须跳过拉起子进程并标记 acpProbeOk=false
    let CommandResponse::SessionCreate(s_open) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("doctor-trip".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create for doctor trip")
    else {
        panic!("expected SessionCreate");
    };
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-doc-trip",
        &s_open.session_id,
        "[RPC_ERR:403:Terms of Service suspended]",
        false,
    )
    .await
    .expect_err("trip 403");

    let _ = fs::remove_file(&spawn_file);
    let mut open_doc_cmd = Command::new(&auri);
    open_doc_cmd
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &mock_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("MOCK_ACP_SPAWN_COUNT_FILE", &spawn_file)
        .env("ANTIGRAVITY_TEST_TOKEN", token_sentinel);
    let open_doc = run_command_async(open_doc_cmd).await;
    assert!(open_doc.status.success());
    let open_stdout = String::from_utf8_lossy(&open_doc.stdout);
    assert!(
        !open_stdout.contains(token_sentinel),
        "在线 doctor 输出不得泄漏环境变量秘文"
    );
    let open_json: Value = serde_json::from_str(&open_stdout).expect("open doctor json");
    let open_agy = open_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("open agy");
    assert_eq!(open_agy["circuitState"], "open");
    assert_eq!(open_agy["acpProbeOk"], Value::Bool(false));
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "熔断开启态执行 auri doctor --probe-acp 绝对禁止拉起子进程"
    );

    host.shutdown().await;
    let _ = redact_sensitive_text(&off_stdout);
    assert_dir_zero_secret_occurrences(&log_dir, &[token_sentinel]);
}

#[tokio::test]
async fn acp_047_global_concurrency_pool_rbac_agy_cap_and_root_tree_accounting() {
    // 1. 全新宿主默认全局上限为 8，权限矩阵校验 LocalOwner/LocalAdmin 放行、RemoteClient/RemoteNotifier 拒绝，0/17 越界拒绝
    let tmp = TempTestDir::new("acp042-global-pool");
    let spawn_file = tmp.sub("spawns.log");
    let mut shared_env = BTreeMap::new();
    shared_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    shared_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );

    let (paths, _ws, mut cfg) = build_isolated_host_config(
        &tmp,
        build_mock_agy_registry(shared_env.clone()),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_request_timeout = Duration::from_millis(1000);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut admin = connect_local_admin_cli(&host).await;
    let remote_grant = admit_remote_client_grant(&host, "remote-b02-cli");
    let mut remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let mut remote_notifier = connect_remote_notifier(&host, "remote-b02-not").await;

    let CommandResponse::HarnessConfigList(list0) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list0")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(list0.global_max_concurrent_processes, 8);
    assert_eq!(list0.active_root_processes, 0);

    for bad in [0_u32, 17] {
        let err = owner
            .send_command(CommandPayload::HostConcurrencyUpdate(
                HostConcurrencyUpdateParams {
                    global_max_concurrent_processes: bad,
                },
            ))
            .await
            .expect_err("越界并发必须拒绝");
        assert_eq!(err.0, ContractErrorCategory::InvalidRequest);
    }

    for (tag, cli) in [
        ("RemoteClient", &mut remote_client),
        ("RemoteNotifier", &mut remote_notifier),
    ] {
        let err = cli
            .send_command(CommandPayload::HostConcurrencyUpdate(
                HostConcurrencyUpdateParams {
                    global_max_concurrent_processes: 10,
                },
            ))
            .await
            .expect_err("远程角色严禁修改全局并发池");
        assert_eq!(
            err.0,
            ContractErrorCategory::Unauthorized,
            "{tag} 应返回 Unauthorized"
        );
    }

    // LocalAdmin 设置 12 -> 检查无残留 .tmp 且重启后精确保留 12
    let CommandResponse::HostConcurrencyUpdate(upd12) = admin
        .send_command(CommandPayload::HostConcurrencyUpdate(
            HostConcurrencyUpdateParams {
                global_max_concurrent_processes: 12,
            },
        ))
        .await
        .expect("admin update 12")
    else {
        panic!("expected HostConcurrencyUpdate");
    };
    assert_eq!(upd12.global_max_concurrent_processes, 12);
    host.shutdown().await;

    for entry in fs::read_dir(&paths.data_dir)
        .expect("read data_dir")
        .flatten()
    {
        assert!(
            !entry.file_name().to_string_lossy().contains(".tmp."),
            "原子写盘后不得残留临时文件：{:?}",
            entry.path()
        );
    }
    let persisted_raw =
        fs::read_to_string(paths.data_dir.join(HARNESS_CONFIG_FILE_NAME)).expect("read config");
    let persisted_json: Value = serde_json::from_str(&persisted_raw).expect("parse config");
    assert_eq!(persisted_json["globalMaxConcurrentProcesses"], 12);

    let mut cfg_reload = HeadlessHostConfig::for_paths(paths.clone());
    cfg_reload.keyvault_prefer_hardware = false;
    cfg_reload.bind_local_ipc = false;
    cfg_reload.harness_registry = build_mock_agy_registry(shared_env.clone());
    cfg_reload.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    cfg_reload.harness_request_timeout = Duration::from_millis(1000);
    let host_reloaded = HeadlessHost::start(cfg_reload).expect("restart host");
    let mut owner_reloaded = InProcessProtocolClient::connect_local_owner(&host_reloaded).await;
    let CommandResponse::HarnessConfigList(list_reloaded) = owner_reloaded
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list reloaded")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(list_reloaded.global_max_concurrent_processes, 12);
    host_reloaded.shutdown().await;

    // 2. 旧版缺失 globalMaxConcurrentProcesses 兼容回填 8，更新全局 16 后清除非 agy 旧覆写
    let tmp_legacy = TempTestDir::new("acp042-legacy");
    let (legacy_paths, legacy_ws, mut legacy_cfg) = build_isolated_host_config(
        &tmp_legacy,
        build_mock_agy_registry(shared_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    legacy_cfg.harness_request_timeout = Duration::from_millis(1000);
    let legacy_json = r#"{
  "version": 1,
  "entries": {
    "codex": { "enabled": true, "maxConcurrentProcesses": 5 },
    "agy": { "enabled": true, "maxConcurrentProcesses": 2 }
  }
}"#;
    fs::write(
        legacy_paths.data_dir.join(HARNESS_CONFIG_FILE_NAME),
        legacy_json,
    )
    .expect("write legacy config");
    let host2 = HeadlessHost::start(legacy_cfg).expect("start legacy host");
    let mut owner2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let CommandResponse::HarnessConfigList(legacy_list) = owner2
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("legacy list")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(legacy_list.global_max_concurrent_processes, 8);
    assert_eq!(
        legacy_list
            .harnesses
            .iter()
            .find(|h| h.harness_id == "codex")
            .expect("codex")
            .max_concurrent_processes,
        5
    );

    let CommandResponse::HostConcurrencyUpdate(upd16) = owner2
        .send_command(CommandPayload::HostConcurrencyUpdate(
            HostConcurrencyUpdateParams {
                global_max_concurrent_processes: 16,
            },
        ))
        .await
        .expect("update 16")
    else {
        panic!("expected HostConcurrencyUpdate");
    };
    assert_eq!(upd16.global_max_concurrent_processes, 16);
    let CommandResponse::HarnessConfigList(list16) = owner2
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list16")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        list16
            .harnesses
            .iter()
            .find(|h| h.harness_id == "codex")
            .expect("codex")
            .max_concurrent_processes,
        16,
        "调高全局至 16 后非 agy 历史覆写必须清除并随全局放开"
    );
    assert!(
        list16
            .harnesses
            .iter()
            .find(|h| h.harness_id == "agy")
            .expect("agy")
            .max_concurrent_processes
            <= 3,
        "agy 必须永远受限于 <= 3"
    );

    // 3. 全局池为 16 时，并发拉起 3 个真实活跃 agy 根会话，第 4 个确定性被 <= 3 拦截，而 codex 可同时并发 4 个活跃根会话
    let mut agy_busy = Vec::new();
    for idx in 0..3 {
        let sid = create_test_session(&mut owner2, &legacy_ws, "agy", &format!("agy-{idx}")).await;
        let sub_id = format!("sub-agy-{idx}");
        let mut c = InProcessProtocolClient::connect_local_owner(&host2).await;
        let aid = start_busy_perm_session(&mut c, &sub_id, &sid).await;
        agy_busy.push((c, sub_id, sid, aid));
    }
    assert_eq!(host2.harness_adapter().active_process_count("agy"), 3);

    let agy_4 = create_test_session(&mut owner2, &legacy_ws, "agy", "agy-4").await;
    let agy_4_err = owner2
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: agy_4,
            text: "exceed-agy-cap-3".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect_err("全局 16 下 agy 第 4 个活跃根会话仍须被 <= 3 拦截");
    assert_eq!(agy_4_err.0, ContractErrorCategory::InternalUnavailable);

    let mut codex_busy = Vec::new();
    for idx in 0..4 {
        let sid =
            create_test_session(&mut owner2, &legacy_ws, "codex", &format!("codex-{idx}")).await;
        let sub_id = format!("sub-codex-{idx}");
        let mut c = InProcessProtocolClient::connect_local_owner(&host2).await;
        let aid = start_busy_perm_session(&mut c, &sub_id, &sid).await;
        codex_busy.push((c, sub_id, sid, aid));
    }
    assert_eq!(host2.harness_adapter().active_process_count("codex"), 4);

    // 清理上述并发测试占用并验证 active_root_processes 归零
    for (mut c, sub_id, sid, aid) in agy_busy {
        finish_busy_perm_session(&mut c, &sub_id, &sid, &aid).await;
        let _ = owner2
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await;
    }
    for (mut c, sub_id, sid, aid) in codex_busy {
        finish_busy_perm_session(&mut c, &sub_id, &sid, &aid).await;
        let _ = owner2
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await;
    }

    // 4. 按根会话树计费：单根会话派生多个子代理委派且在途待审批期间 activeRootProcesses 严格计为 1，开启第 2 个独立根会话递增为 2
    let root_tree_sid = create_test_session(&mut owner2, &legacy_ws, "agy", "root-tree").await;
    let mut c_tree = InProcessProtocolClient::connect_local_owner(&host2).await;
    let _ = c_tree
        .subscribe_cursor("sub-root-tree", &root_tree_sid, None)
        .await;
    let _ = c_tree
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: root_tree_sid.clone(),
            text: "[SUBAGENT_TREE] multi-child-accounting".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("start subagent tree");
    let mut subagents_observed = Vec::new();
    let mut sub_approval_id = None;
    let tree_deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < tree_deadline {
        let frame = tokio::time::timeout(Duration::from_secs(3), c_tree.recv_frame())
            .await
            .expect("recv tree delta")
            .expect("tree stream open");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == "sub-root-tree"
        {
            if let Some(sub_id_ev) = frame
                .delta
                .delegation
                .as_ref()
                .map(|d| &d.subagent_session_id)
                .or(frame.delta.subagent_session_id.as_ref())
                && !subagents_observed.contains(sub_id_ev)
            {
                subagents_observed.push(sub_id_ev.clone());
            }
            if let Some(card) = frame.delta.approval_card {
                sub_approval_id = Some(card.approval_id);
                break;
            }
        }
    }
    assert!(
        subagents_observed.len() >= 2,
        "应已观测到多个子代理委派事件：{subagents_observed:?}"
    );
    let CommandResponse::HarnessConfigList(list_tree_1) = owner2
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list during subagent tree")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        list_tree_1.active_root_processes, 1,
        "单根主会话树包含多个在途子代理时 activeRootProcesses 必须仅计为 1"
    );

    // 再开第 2 个独立根会话，activeRootProcesses 递增为 2
    let second_root_sid = create_test_session(&mut owner2, &legacy_ws, "codex", "root-2").await;
    let mut c_root2 = InProcessProtocolClient::connect_local_owner(&host2).await;
    let appr_root2 = start_busy_perm_session(&mut c_root2, "sub-root-2", &second_root_sid).await;
    let CommandResponse::HarnessConfigList(list_tree_2) = owner2
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list with 2 roots")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(list_tree_2.active_root_processes, 2);

    // 收尾并停机验证归零
    finish_busy_perm_session(
        &mut c_tree,
        "sub-root-tree",
        &root_tree_sid,
        &sub_approval_id.expect("subagent approval"),
    )
    .await;
    finish_busy_perm_session(&mut c_root2, "sub-root-2", &second_root_sid, &appr_root2).await;

    let managed_before = live_os_process_ids()
        .expect("live pids")
        .into_iter()
        .filter(|pid| host2.process_registry().is_pid_managed(*pid))
        .collect::<Vec<_>>();
    host2.shutdown().await;
    assert_eq!(host2.harness_adapter().total_active_process_count(), 0);
    assert_eq!(host2.harness_adapter().active_root_process_count(), 0);
    let live_after = live_os_process_ids().expect("live pids after shutdown");
    assert!(
        managed_before.iter().all(|pid| !live_after.contains(pid)),
        "停机后受管进程树必须全部退出归零"
    );
}

#[tokio::test]
async fn acp_048_three_tier_idle_eviction_cross_driver_isolation_and_guardrail_regression() {
    // 1. 验证 ExternalReadWarmer WarmCache 占槽、命中复用零增量与 try_lock 借出跳过
    let tmp = TempTestDir::new("acp043-evict");
    let spawn_file = tmp.sub("spawns.log");
    let resume_log = tmp.sub("resume.log");
    let mock_exe = find_mock_acp_exe();

    let mut pi_env = BTreeMap::new();
    pi_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    pi_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    pi_env.insert(
        "AURIGA_MOCK_RESUME_LOG".to_owned(),
        resume_log.to_string_lossy().into_owned(),
    );
    pi_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "180".to_owned());

    let mut agy_env = pi_env.clone();
    agy_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "0".to_owned());
    let codex_env = agy_env.clone();

    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "pi",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: Vec::new(),
            env_overrides: pi_env,
        },
    );
    registry.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: vec![OsString::from("acp")],
            env_overrides: agy_env,
        },
    );
    registry.register(
        "codex",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: Vec::new(),
            env_overrides: codex_env,
        },
    );

    let (_paths, ws_main, mut cfg) = build_isolated_host_config(
        &tmp,
        registry,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let ws_read = tmp.sub("ws-read");
    let ws_read_2 = tmp.sub("ws-read-2");
    fs::create_dir_all(&ws_read).expect("ws_read");
    fs::create_dir_all(&ws_read_2).expect("ws_read_2");
    cfg.harness_request_timeout = Duration::from_millis(1200);
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    // 设全局并发池为 2，验证 ExternalReadWarmer WarmCache 占槽、命中复用零增量，以及借出锁定跳过不死锁
    let _ = owner
        .send_command(CommandPayload::HostConcurrencyUpdate(
            HostConcurrencyUpdateParams {
                global_max_concurrent_processes: 2,
            },
        ))
        .await
        .expect("set global 2");

    let _ = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "pi".to_owned(),
                workspace_path: ws_read.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("list ws_read 1");
    assert_eq!(count_lines_non_empty(&spawn_file), 1);
    assert_eq!(host.harness_adapter().warm_cache_process_count(), 1);
    assert_eq!(host.harness_adapter().total_active_process_count(), 1);

    // 命中复用同一 WarmCache，不增加 spawn 次数也不双倍占槽
    let _ = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "pi".to_owned(),
                workspace_path: ws_read.to_string_lossy().into_owned(),
                cursor: Some("p2".to_owned()),
            },
        ))
        .await
        .expect("list ws_read cache hit");
    assert_eq!(count_lines_non_empty(&spawn_file), 1);
    assert_eq!(host.harness_adapter().warm_cache_process_count(), 1);

    // 占 1 个活跃 pi 会话 + 发起另 1 个工作区 ws_read_2 的耗时 list（借出槽位锁 180ms 期间），同期新起第 2 个 pi 活跃会话：
    // try_lock 会安全跳过借出中的 ws_read_2，等 ws_read_2 完成后回池再驱逐并放行！
    let s_pi_hold = create_test_session(&mut owner, &ws_main, "pi", "pi-hold").await;
    let mut c_pi_hold = InProcessProtocolClient::connect_local_owner(&host).await;
    let appr_pi_hold = start_busy_perm_session(&mut c_pi_hold, "sub-pi-hold", &s_pi_hold).await;

    let mut c_list = InProcessProtocolClient::connect_local_owner(&host).await;
    let ws_read_2_str = ws_read_2.to_string_lossy().into_owned();
    let list_fut = c_list.send_command(CommandPayload::ExternalSessionsList(
        ExternalSessionsListParams {
            harness_id: "pi".to_owned(),
            workspace_path: ws_read_2_str,
            cursor: None,
        },
    ));
    let s_pi_wait = create_test_session(&mut owner, &ws_main, "pi", "pi-wait").await;
    let mut c_wait = InProcessProtocolClient::connect_local_owner(&host).await;
    let prompt_fut = async {
        tokio::time::sleep(Duration::from_millis(40)).await;
        run_prompt_until_terminal(
            &mut c_wait,
            "sub-pi-wait",
            &s_pi_wait,
            "after-borrow",
            false,
        )
        .await
    };
    let (list_res, prompt_res) = tokio::join!(list_fut, prompt_fut);
    assert!(list_res.is_ok(), "借出中的只读连接绝不可被误杀或死锁");
    assert!(prompt_res.is_ok(), "只读归还后应立即被驱逐放行后续会话");

    // 释放 pi 占用并清理
    finish_busy_perm_session(&mut c_pi_hold, "sub-pi-hold", &s_pi_hold, &appr_pi_hold).await;
    for sid in [s_pi_hold, s_pi_wait] {
        let _ = owner
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await;
    }

    // 2. 三级优先驱逐顺序：设全局池为 3，同时存在 WarmCache + PrewarmOnly + PromptActive 闲置会话
    let _ = owner
        .send_command(CommandPayload::HostConcurrencyUpdate(
            HostConcurrencyUpdateParams {
                global_max_concurrent_processes: 3,
            },
        ))
        .await
        .expect("set global 3");

    let s_warm_prompt = create_test_session(&mut owner, &ws_main, "pi", "warm-prompt").await;
    let mut c_sub_keep = InProcessProtocolClient::connect_local_owner(&host).await;
    let (warm_text, _) = run_prompt_until_terminal(
        &mut c_sub_keep,
        "sub-keep-stream",
        &s_warm_prompt,
        "seed-warm-prompt",
        false,
    )
    .await
    .expect("seed warm prompt");
    assert!(warm_text.contains("ack:"));

    let s_prewarm = create_test_session(&mut owner, &ws_main, "pi", "prewarm-only").await;
    let CommandResponse::SessionPrewarm(pw0) = owner
        .send_command(CommandPayload::SessionPrewarm(SessionPrewarmParams {
            session_id: s_prewarm.clone(),
        }))
        .await
        .expect("prewarm")
    else {
        panic!("expected SessionPrewarm");
    };
    assert!(!pw0.already_warm);

    let _ = owner
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "pi".to_owned(),
                workspace_path: ws_read.to_string_lossy().into_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("seed read cache");
    assert_eq!(host.harness_adapter().total_active_process_count(), 3);
    assert_eq!(host.harness_adapter().warm_cache_process_count(), 1);

    // (a) 第 1 个新活跃请求 act1 必须最先驱逐只读缓存（warm_cache 归零，s_prewarm 仍热）
    let act1 = create_test_session(&mut owner, &ws_main, "pi", "act1").await;
    let mut c_act1 = InProcessProtocolClient::connect_local_owner(&host).await;
    let appr_act1 = start_busy_perm_session(&mut c_act1, "sub-act1", &act1).await;
    assert_eq!(host.harness_adapter().warm_cache_process_count(), 0);
    let CommandResponse::SessionPrewarm(pw_still_warm) = owner
        .send_command(CommandPayload::SessionPrewarm(SessionPrewarmParams {
            session_id: s_prewarm.clone(),
        }))
        .await
        .expect("check prewarm still warm")
    else {
        panic!("expected SessionPrewarm");
    };
    assert!(
        pw_still_warm.already_warm,
        "第一级仅驱逐只读缓存，s_prewarm 不应被误驱逐"
    );

    // (b) 第 2 个新活跃请求 act2 必须优先驱逐空预热 s_prewarm（而 s_warm_prompt 仍热）
    let act2 = create_test_session(&mut owner, &ws_main, "pi", "act2").await;
    let mut c_act2 = InProcessProtocolClient::connect_local_owner(&host).await;
    let appr_act2 = start_busy_perm_session(&mut c_act2, "sub-act2", &act2).await;
    let CommandResponse::SessionPrewarm(pw_prompt_still_warm) = owner
        .send_command(CommandPayload::SessionPrewarm(SessionPrewarmParams {
            session_id: s_warm_prompt.clone(),
        }))
        .await
        .expect("check warm_prompt still warm")
    else {
        panic!("expected SessionPrewarm");
    };
    assert!(
        pw_prompt_still_warm.already_warm,
        "第二级应优先驱逐 PrewarmOnly，保留已完成回合的 s_warm_prompt"
    );

    // (c) 第 3 个新活跃请求 act3 驱逐 s_warm_prompt（随后再向原 s_warm_prompt 订阅流发消息验证不断流恢复）
    let act3 = create_test_session(&mut owner, &ws_main, "pi", "act3").await;
    let mut c_act3 = InProcessProtocolClient::connect_local_owner(&host).await;
    let appr_act3 = start_busy_perm_session(&mut c_act3, "sub-act3", &act3).await;

    // 释放 act1 腾出 1 个槽位，并在原 s_warm_prompt 订阅流上继续发送新提示词，确认透明 session/resume
    let _ = fs::remove_file(&resume_log);
    finish_busy_perm_session(&mut c_act1, "sub-act1", &act1, &appr_act1).await;
    let _ = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: act1,
            cleanup_worktree: false,
        }))
        .await;
    c_sub_keep
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s_warm_prompt.clone(),
            text: "resume-on-original-stream".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("prompt evicted session on existing stream");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_resumed_end = false;
    while Instant::now() < deadline {
        let frame = tokio::time::timeout(Duration::from_secs(3), c_sub_keep.recv_frame())
            .await
            .expect("recv resumed frame")
            .expect("stream open");
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = frame
            && subscription_id == "sub-keep-stream"
            && frame.delta.item_key.ends_with(":turn_end")
        {
            saw_resumed_end = true;
            break;
        }
    }
    assert!(
        saw_resumed_end,
        "被驱逐会话原订阅流必须无缝收到后续 turn_end"
    );
    assert!(
        fs::read_to_string(&resume_log)
            .unwrap_or_default()
            .contains(&s_warm_prompt)
            || !fs::read_to_string(&resume_log)
                .unwrap_or_default()
                .is_empty(),
        "被驱逐会话续接必须触发 session/resume"
    );

    finish_busy_perm_session(&mut c_act2, "sub-act2", &act2, &appr_act2).await;
    finish_busy_perm_session(&mut c_act3, "sub-act3", &act3, &appr_act3).await;
    for sid in [s_warm_prompt, s_prewarm, act2, act3] {
        let _ = owner
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await;
    }

    // 3. agy <= 3 单驱动触顶跨驱动隔离保护（绝不误驱逐 codex）
    let _ = owner
        .send_command(CommandPayload::HostConcurrencyUpdate(
            HostConcurrencyUpdateParams {
                global_max_concurrent_processes: 8,
            },
        ))
        .await
        .expect("set global 8");
    let codex_idle = create_test_session(&mut owner, &ws_main, "codex", "codex-keep").await;
    let _ = run_prompt_until_terminal(&mut owner, "sub-cx-idle", &codex_idle, "seed-cx", false)
        .await
        .expect("seed codex idle");
    for idx in 0..3 {
        let sid =
            create_test_session(&mut owner, &ws_main, "agy", &format!("agy-fill-{idx}")).await;
        let _ = run_prompt_until_terminal(
            &mut owner,
            &format!("sub-af-{idx}"),
            &sid,
            "seed-agy",
            false,
        )
        .await
        .expect("seed agy idle");
    }
    let agy_next = create_test_session(&mut owner, &ws_main, "agy", "agy-4th").await;
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-agy-4th",
        &agy_next,
        "evict-agy-only",
        false,
    )
    .await
    .expect("第 4 个 agy 应仅驱逐 agy 闲置会话");
    let CommandResponse::SessionPrewarm(cx_still_warm) = owner
        .send_command(CommandPayload::SessionPrewarm(SessionPrewarmParams {
            session_id: codex_idle.clone(),
        }))
        .await
        .expect("codex still warm")
    else {
        panic!("expected SessionPrewarm");
    };
    assert!(
        cx_still_warm.already_warm,
        "agy <= 3 触顶绝不可误驱逐 codex 闲置会话"
    );

    // 4. 保留红线回归：开启远程网关时 agy 合规提醒切换为 RemoteHeadlessByokRecommended
    let _ = owner
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams {
            listen_addr: Some("127.0.0.1:0".to_owned()),
            tls_cert_pem_path: None,
            tls_key_pem_path: None,
        }))
        .await
        .expect("remote enable");
    let CommandResponse::HarnessConfigList(list_remote) = owner
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list remote")
    else {
        panic!("expected HarnessConfigList");
    };
    assert_eq!(
        list_remote
            .harnesses
            .iter()
            .find(|h| h.harness_id == "agy")
            .expect("agy item")
            .deployment_advisory,
        HarnessDeploymentAdvisoryWire::RemoteHeadlessByokRecommended
    );

    let managed_before = live_os_process_ids()
        .expect("live pids")
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect::<Vec<_>>();
    host.shutdown().await;
    assert_eq!(host.harness_adapter().total_active_process_count(), 0);
    assert_eq!(host.harness_adapter().active_root_process_count(), 0);
    let live_after = live_os_process_ids().expect("live pids after shutdown");
    assert!(
        managed_before.iter().all(|pid| !live_after.contains(pid)),
        "停机后受管进程树必须全部退出归零"
    );
}
