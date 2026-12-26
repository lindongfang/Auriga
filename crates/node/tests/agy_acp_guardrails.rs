//! `auriga-node` 声明式描述符、无门控并发直通、风控单次脱敏透传及诊断集成测试
//! （`ACP-031`、`ACP-032`、`ACP-033`、`DAEM-024`）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_node::test_support::harness_adapter::descriptor::{
    HarnessDescriptor, NativeLifecycle, declarative_descriptor_for,
};
use auriga_node::test_support::harness_adapter::drivers::builtin_catalog_descriptors;
use auriga_node::test_support::harness_adapter::drivers::codex::CodexDescriptor;
use auriga_node::test_support::harness_adapter::spi::DriverTrack;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::harness_guardrails::HARNESS_CONFIG_FILE_NAME;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{
    RotatingLogConfig, init_host_logging, redact_sensitive_text,
};
use auriga_node::test_support::login_env::LoginEnvProvider;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_node::test_support::{LocalPeerEvidence, PairedDevice, PairedDeviceKind};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, EmptyCommandParams, ExternalSessionPreviewParams, ExternalSessionsListParams,
    HarnessConfigUpdateParams, HelloFrame, PermissionDecisionInput, ServerFrame,
    SessionCreateParams, SessionDeleteHardParams, SessionPromptParams, TimelineItemKind,
};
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
            ..HarnessCommandSpec::default()
        },
    );
    cfg.register(
        "codex",
        HarnessCommandSpec {
            program: mock_exe,
            args: Vec::new(),
            env_overrides: codex_env,
            ..HarnessCommandSpec::default()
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
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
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

fn read_pid_lines(path: &Path) -> Vec<u32> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .collect()
}

async fn assert_all_logged_pids_dead(pid_log: &Path, context: &str) {
    let pids = read_pid_lines(pid_log);
    assert!(!pids.is_empty(), "{context}: 预期至少记录 1 个 PID");
    let dl = Instant::now() + Duration::from_secs(3);
    loop {
        let live = live_os_process_ids().expect("live os pids");
        if pids.iter().all(|p| !live.contains(p)) {
            return;
        }
        assert!(
            Instant::now() < dl,
            "{context}: 只读或停机子进程未按期退出 (pids={pids:?})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn run_command_async(mut cmd: Command) -> std::process::Output {
    tokio::task::spawn_blocking(move || cmd.output().expect("run command"))
        .await
        .expect("join command task")
}

fn collect_source_files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read production directory") {
        let entry = entry.expect("read production entry");
        let file = entry.path();
        if entry.file_type().expect("source type").is_dir() {
            collect_source_files_under(&file, out);
        } else if matches!(
            file.extension().and_then(|ext| ext.to_str()),
            Some("rs" | "ts" | "tsx" | "vue")
        ) {
            out.push(file);
        }
    }
}

const REQUIRED_SOURCES: &[&str] = &[
    "clients/packages/contract-client/src/index.ts",
    "clients/apps/desktop/vue/main.ts",
    "clients/apps/desktop/vue/App.vue",
    "clients/apps/desktop/vue/shell/layout/PanelDivider.vue",
    "clients/apps/desktop/code/density.ts",
    "clients/apps/desktop/code/diff-engine.ts",
    "clients/apps/desktop/markdown/highlight.ts",
    "clients/apps/desktop/markdown/parser.ts",
    "clients/apps/desktop/src-tauri/src/lib.rs",
    "clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs",
];

fn production_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("crates")).expect("crates dir") {
        let src_dir = entry.expect("crate entry").path().join("src");
        if src_dir.is_dir() {
            collect_source_files_under(&src_dir, &mut files);
        }
    }
    for dir in [
        "clients/packages/contract-client/src",
        "clients/apps/desktop/vue",
        "clients/apps/desktop/code",
        "clients/apps/desktop/markdown",
        "clients/apps/desktop/src-tauri/src",
    ] {
        collect_source_files_under(&root.join(dir), &mut files);
    }
    files
}

fn missing_guard_source(root: &Path, files: &[PathBuf]) -> Option<PathBuf> {
    REQUIRED_SOURCES
        .iter()
        .map(|path| root.join(path))
        .find(|path| !files.contains(path))
}

fn forbidden_source_access(file: &Path, content: &str) -> Option<&'static str> {
    let source = if file.extension().is_some_and(|ext| ext == "rs") {
        content.split("#[cfg(test)]").next().unwrap_or(content)
    } else {
        content
    };
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .find_map(|line| {
            [".config/antigravity", "antigravity-cli"]
                .into_iter()
                .find(|needle| line.contains(needle))
        })
}

fn assert_zero_credential_touch_in_production_src() {
    let root = repo_root();
    let files = production_sources(&root);
    if let Some(entry) = missing_guard_source(&root, &files) {
        panic!("生产凭据检查未覆盖 {}", entry.display());
    }
    for file in files {
        let content = fs::read_to_string(&file).expect("read source file");
        if let Some(needle) = forbidden_source_access(&file, &content) {
            panic!(
                "生产源码 {} 不得触碰 Antigravity 凭证目录 {needle}",
                file.display()
            );
        }
    }
}

#[test]
fn production_guard_collects_vue_components() {
    let root = repo_root();
    let mut files = production_sources(&root);
    assert_eq!(missing_guard_source(&root, &files), None);
    for path in REQUIRED_SOURCES {
        let file = root.join(path);
        let index = files.iter().position(|p| p == &file).expect("entry");
        let removed = files.swap_remove(index);
        assert_eq!(missing_guard_source(&root, &files), Some(file));
        files.push(removed);
    }
    for name in ["main.ts", "Nested.vue", "shared.ts"] {
        let file = Path::new(name);
        assert_eq!(forbidden_source_access(file, "const safe = true;"), None);
        for needle in [".config/antigravity", "antigravity-cli"] {
            let sample = format!("// #[cfg(test)]\nconst value = '{needle}';");
            assert_eq!(forbidden_source_access(file, &sample), Some(needle));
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
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
async fn acp_031_declarative_descriptors_env_passthrough_and_unbounded_subagent_tree() {
    // 1. 验证声明式 HarnessDescriptor 默认契约、内置描述符与 AURIGA_*_ACP_CMD/ARGS 推导
    let builtins = builtin_catalog_descriptors().expect("driver catalog");
    assert_eq!(builtins.len(), 3);
    let codex_desc = CodexDescriptor;
    assert_eq!(codex_desc.driver_track(), DriverTrack::Native);
    assert_eq!(codex_desc.native_lifecycle(), NativeLifecycle::SharedServer);
    assert_eq!(
        declarative_descriptor_for("pi").driver_track(),
        DriverTrack::StandardAcp
    );
    assert_eq!(
        declarative_descriptor_for("pi").native_lifecycle(),
        NativeLifecycle::SessionProcess
    );
    assert!(declarative_descriptor_for("pi").default_args().is_empty());
    assert_eq!(
        declarative_descriptor_for("agy").default_args(),
        vec![OsString::from("acp")]
    );
    assert_eq!(
        declarative_descriptor_for("mock").cmd_env_var(),
        "AURIGA_MOCK_ACP_CMD"
    );

    let reg_default = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some(" /usr/local/bin/agy ".to_owned()),
        _ => None,
    })
    .expect("driver catalog");
    let agy_spec = reg_default.get("agy").expect("agy registered");
    assert_eq!(agy_spec.args, vec![OsString::from("acp")]);

    let reg_override = HarnessRegistryConfig::from_lookup(|k| match k {
        "AURIGA_AGY_ACP_CMD" => Some("/opt/agy-custom".to_owned()),
        "AURIGA_AGY_ACP_ARGS" => Some("--acp --stdio".to_owned()),
        _ => None,
    })
    .expect("driver catalog");
    assert_eq!(
        reg_override.get("agy").expect("agy override").args,
        vec![OsString::from("--acp"), OsString::from("--stdio")]
    );

    // 2. 源码级零凭证触碰校验
    assert_zero_credential_touch_in_production_src();

    // 3. 启动隔离宿主并校验 LoginEnvSnapshot 原样透传（仅剥离 IPC 线索）+ Windows .cmd 防遮蔽/拦截 + v2/v1 无拦截子代理树
    let tmp = TempTestDir::new("acp031-desc");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_node=debug"),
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
            env_overrides: agy_env,
            ..HarnessCommandSpec::default()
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
    raw_env.insert("ANTIGRAVITY_USER_ENV".to_owned(), "preserve_me".to_owned());
    raw_env.insert(
        "AURIGA_TEST_LOGIN_MARKER".to_owned(),
        "login_snapshot_preserved_ok".to_owned(),
    );
    raw_env.insert("HOME".to_owned(), decoy_home.to_string_lossy().into_owned());
    raw_env.insert(
        "USERPROFILE".to_owned(),
        decoy_home.to_string_lossy().into_owned(),
    );
    let login_snap = LoginEnvSnapshot::from_filtered_map(raw_env);

    let (paths, ws, cfg) = build_isolated_host_config(&tmp, registry, login_snap);

    // Windows 无 Shell 边界：前置 .cmd 不遮蔽原生 .exe，纯 .cmd 不误报发现
    #[cfg(windows)]
    {
        let cmd_dir = tmp.sub("win-cmd-bin");
        let exe_dir = tmp.sub("win-exe-bin");
        fs::create_dir_all(&cmd_dir).expect("cmd_dir");
        fs::create_dir_all(&exe_dir).expect("exe_dir");
        let agy_cmd_path = cmd_dir.join("agy.cmd");
        let agy_exe_path = exe_dir.join("agy.exe");
        fs::write(&agy_cmd_path, "@echo off\r\nexit /b 0\r\n").expect("write agy.cmd");
        fs::write(&agy_exe_path, b"dummy").expect("write agy.exe");

        let batch_only_snap = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            cmd_dir.to_string_lossy().into_owned(),
        )]));
        assert_eq!(
            declarative_descriptor_for("agy").detect_binary_in_env(&batch_only_snap),
            None,
            "纯 .cmd 目录不得误报发现原生可执行文件"
        );

        let shadowed_path = std::env::join_paths([&cmd_dir, &exe_dir])
            .expect("join paths")
            .to_string_lossy()
            .into_owned();
        let shadowed_snap = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            shadowed_path,
        )]));
        assert_eq!(
            declarative_descriptor_for("agy").detect_binary_in_env(&shadowed_snap),
            Some(agy_exe_path),
            "前置 .cmd 不得遮蔽后序目录中的原生 .exe"
        );
    }

    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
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
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: None,
                    source: None,
                },
            ))
            .await
            .expect_err("Windows .cmd custom_program 必须拒绝");
        assert_eq!(bad_cmd_err.0, ContractErrorCategory::InvalidRequest);
    }

    let upd = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(mock_exe.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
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

    // 跑通 v2 会话并核验深度 > 3（第 4 层）与突发 > 16（20 次）全部合法子代理无拦截完整透传
    let created = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("agy-v2-unbounded".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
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
    .expect("v2 unbounded subagents turn ok");
    assert!(
        text_v2.contains("root-after-guardrail-ok"),
        "子代理透传完成后根会话必须正常收敛：{text_v2}"
    );
    assert_eq!(
        subagents_v2.len(),
        24,
        "深度 1..=4（4 个）+ 突发 20 个（共 24 个）合法子代理必须 100% 透传：{subagents_v2:?}"
    );
    assert!(
        subagents_v2.iter().any(|s| s == "v2-depth-4"),
        "第 4 层合法子代理必须建立路由而不被宿主拦截"
    );
    assert!(
        subagents_v2.iter().any(|s| s == "v2-burst-19"),
        "突发第 20 个合法子代理必须建立路由而不被宿主拦截"
    );

    // 核查子进程环境变量：剥离 IPC 线索且原样透传其余 LoginEnvSnapshot，传入 ["acp"] 参数
    let dump_bytes = fs::read(&dump_file).expect("read env_dump.json");
    let dump_json: Value = serde_json::from_slice(&dump_bytes).expect("parse env_dump");
    assert_eq!(
        dump_json["args"],
        serde_json::json!(["acp"]),
        "agy 必须接收标准 acp 子命令参数"
    );
    assert_eq!(
        dump_json["marker"],
        Value::String("login_snapshot_preserved_ok".to_owned()),
        "LoginEnvSnapshot 环境变量必须原样透传至受管子进程"
    );
    let env_keys: Vec<String> = serde_json::from_value(dump_json["env_keys"].clone()).unwrap();
    assert!(
        env_keys.iter().any(|k| k == "ANTIGRAVITY_USER_ENV"),
        "宿主机常规环境变量不得被误删：{env_keys:?}"
    );
    assert!(
        !env_keys
            .iter()
            .any(|k| k == "AURIGA_OWNER_CHANNEL" || k.starts_with("AURIGA_LOCAL_IPC_")),
        "agy 子进程环境不得泄漏本机 IPC 线索：{env_keys:?}"
    );

    // 验证 v1 回退与反向审批
    let tmp_v1 = TempTestDir::new("acp031-v1");
    let mut v1_env = BTreeMap::new();
    v1_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    let mut reg_v1 = HarnessRegistryConfig::new();
    reg_v1.register(
        "agy",
        HarnessCommandSpec {
            program: mock_exe,
            args: vec![OsString::from("acp")],
            env_overrides: v1_env,
            ..HarnessCommandSpec::default()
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
            session_options: std::collections::BTreeMap::new(),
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
async fn acp_032_unbounded_passthrough_lean_persistence_and_singleflight_ephemeral_read() {
    // 静态验证无引用 read_pool.rs 已物理删除
    assert!(
        !repo_root()
            .join("crates/node/src/harness_adapter/read_pool.rs")
            .exists(),
        "crates/node/src/harness_adapter/read_pool.rs 必须已物理删除"
    );

    let tmp = TempTestDir::new("acp032-passthrough");
    let data_dir = tmp.sub("data");
    fs::create_dir_all(&data_dir).expect("data_dir");

    // 1. 预先写入含历史并发上限残留字段的旧版 harness-config.json，校验平滑加载与瘦身持久化
    let legacy_json = r#"{
  "version": 1,
  "globalMaxConcurrentProcesses": 8,
  "entries": {
    "codex": { "enabled": true, "maxConcurrentProcesses": 6 },
    "agy": { "enabled": true, "maxConcurrentProcesses": 2 }
  },
  "explicitLimits": { "codex": 6 }
}"#;
    fs::write(data_dir.join(HARNESS_CONFIG_FILE_NAME), legacy_json).expect("write legacy config");

    let spawn_file = tmp.sub("spawns.log");
    let pid_log = tmp.sub("pids.log");
    let mut shared_env = BTreeMap::new();
    shared_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    shared_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    shared_env.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    shared_env.insert("MOCK_ACP_LIST_DELAY_MS".to_owned(), "200".to_owned());
    shared_env.insert("MOCK_ACP_PREVIEW_DELAY_MS".to_owned(), "200".to_owned());

    let mock_exe = find_mock_acp_exe();
    let mut registry = build_mock_agy_registry(shared_env.clone());
    registry.register(
        "mock",
        HarnessCommandSpec {
            program: mock_exe,
            args: Vec::new(),
            env_overrides: shared_env,
            ..HarnessCommandSpec::default()
        },
    );

    let (_paths, ws, mut cfg) = build_isolated_host_config(
        &tmp,
        registry,
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    cfg.harness_request_timeout = Duration::from_secs(10);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::HarnessConfigList(list0) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list0")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy0 = list0
        .harnesses
        .iter()
        .find(|i| i.harness_id == "agy")
        .expect("agy item");
    assert!(agy0.enabled);

    // 先在启用状态下创建一个冷会话，再禁用 agy 开关，校验：
    // 1) 禁用后新发起 SessionCreate 返回细粒度未启用提示与 CapabilityUnsupported；
    // 2) 对已有冷会话发起 SessionPrompt 与 ExternalSessionsList 仍返回 CapabilityUnsupported。
    let disabled_sid = create_test_session(&mut client, &ws, "agy", "disabled-agy").await;

    // 禁用 agy 开关 -> 校验更新后仅持久化 { enabled, customProgram }，且新建/启动/只读返回 CapabilityUnsupported
    let _ = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: false,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("disable agy");
    let persisted_raw =
        fs::read_to_string(data_dir.join(HARNESS_CONFIG_FILE_NAME)).expect("read harness-config");
    assert!(!persisted_raw.contains("maxConcurrentProcesses"));
    assert!(!persisted_raw.contains("globalMaxConcurrentProcesses"));
    assert!(!persisted_raw.contains("explicitLimits"));

    let (create_disabled_cat, create_disabled_msg) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("disabled-create".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("disabled harness session_create must fail");
    assert_eq!(
        create_disabled_cat,
        ContractErrorCategory::CapabilityUnsupported
    );
    assert!(
        create_disabled_msg.contains("未启用") && create_disabled_msg != "创建会话失败",
        "unexpected disabled message: {create_disabled_msg}"
    );
    assert_eq!(
        client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: disabled_sid.clone(),
                text: "disabled prompt".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("disabled prompt must fail")
            .0,
        ContractErrorCategory::CapabilityUnsupported
    );
    assert_eq!(
        client
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    harness_id: "agy".to_owned(),
                    workspace_path: ws.to_string_lossy().into_owned(),
                    cursor: None,
                },
            ))
            .await
            .expect_err("disabled list must fail")
            .0,
        ContractErrorCategory::CapabilityUnsupported
    );
    let _ = client
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: disabled_sid,
            cleanup_worktree: false,
        }))
        .await
        .expect("delete disabled session");

    // 恢复启用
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
        .expect("re-enable agy");

    // 2. 只读 Singleflight 并发去重（含工作区等效路径 ws vs ws/.）与单次查询即用即关（零后台常驻）
    let _ = fs::remove_file(&spawn_file);
    let _ = fs::remove_file(&pid_log);
    let ws_canon_str = ws.to_string_lossy().into_owned();
    let ws_dot_str = ws.join(".").to_string_lossy().into_owned();

    let mut list_clients = Vec::new();
    for _ in 0..5 {
        list_clients.push(InProcessProtocolClient::connect_local_owner(&host).await);
    }
    let list_futs = list_clients.iter_mut().enumerate().map(|(idx, c)| {
        let wp = if idx % 2 == 0 {
            ws_canon_str.clone()
        } else {
            ws_dot_str.clone()
        };
        c.send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: wp,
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
        "5 次同键（含等效工作区路径）external_sessions_list 仅可拉起 1 次子进程"
    );
    assert_all_logged_pids_dead(
        &pid_log,
        "external_sessions_list singleflight 结束后立即退出",
    )
    .await;

    // 异键 list 独立执行并立即退出
    let _ = client
        .send_command(CommandPayload::ExternalSessionsList(
            ExternalSessionsListParams {
                harness_id: "agy".to_owned(),
                workspace_path: ws_canon_str.clone(),
                cursor: Some("ext-page-2".to_owned()),
            },
        ))
        .await
        .expect("different cursor list");
    assert_eq!(count_lines_non_empty(&spawn_file), 2);
    assert_all_logged_pids_dead(&pid_log, "异键 list 结束后立即退出").await;

    // 5 次同键（含等效路径）preview 仅拉起 1 次，结束后立即退出且零持久化 transcript.db
    let preview_futs = list_clients.iter_mut().enumerate().map(|(idx, c)| {
        let wp = if idx % 2 == 0 {
            ws_dot_str.clone()
        } else {
            ws_canon_str.clone()
        };
        c.send_command(CommandPayload::ExternalSessionPreview(
            ExternalSessionPreviewParams {
                harness_id: "agy".to_owned(),
                workspace_path: wp,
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
        "5 次同键（含等效路径）external_session_preview 仅可额外拉起 1 次子进程"
    );
    assert_all_logged_pids_dead(&pid_log, "preview singleflight 结束后立即退出").await;

    let ts = host.transcript_store().expect("transcript_store");
    let snap = ts
        .recovery_snapshot("ext-nat-1")
        .expect("recovery_snapshot");
    assert!(
        !snap.is_dirty && snap.watermark.is_none(),
        "只读预览绝不能向 transcript.db 落库"
    );

    // RemoteNotifier 越权拦截
    let mut notifier = connect_remote_notifier(&host, "dev-notif-ro").await;
    assert_eq!(
        notifier
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    harness_id: "agy".to_owned(),
                    workspace_path: ws_canon_str,
                    cursor: None,
                },
            ))
            .await
            .expect_err("RemoteNotifier must be unauthorized")
            .0,
        ContractErrorCategory::Unauthorized
    );

    // 3. 超原配额并发直通：同时拉起 10 个真实忙碌/待审批根会话（含 4 个 agy + 6 个 mock），全部零门控放行且无驱逐
    let _ = fs::remove_file(&pid_log);
    let mut busy_entries = Vec::new();
    for idx in 0..10_usize {
        let hid = if idx < 4 { "agy" } else { "mock" };
        let sid = create_test_session(&mut client, &ws, hid, &format!("concurrent-{idx}")).await;
        let mut c_busy = InProcessProtocolClient::connect_local_owner(&host).await;
        let sub_id = format!("sub-conc-{idx}");
        let approval_id = start_busy_perm_session(&mut c_busy, &sub_id, &sid).await;
        busy_entries.push((c_busy, sub_id, sid, approval_id));
    }
    let concurrent_pids = read_pid_lines(&pid_log);
    assert_eq!(
        concurrent_pids.len(),
        10,
        "10 个并发活跃/待审批根会话（含 4 个 agy > 原 3 上限）必须全部零门控放行"
    );
    let live_mid = live_os_process_ids().expect("live pids mid");
    assert!(
        concurrent_pids.iter().all(|p| live_mid.contains(p)),
        "10 个并发活跃会话对应受管子进程必须全部同步存活（无驱逐误杀）"
    );

    for (mut c_busy, sub_id, sid, approval_id) in busy_entries {
        finish_busy_perm_session(&mut c_busy, &sub_id, &sid, &approval_id).await;
        let _ = client
            .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: sid,
                cleanup_worktree: false,
            }))
            .await
            .expect("delete concurrent session");
    }

    let managed_before_stop: Vec<u32> = live_os_process_ids()
        .expect("live pids")
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect();
    host.shutdown().await;
    let live_after_stop = live_os_process_ids().expect("live pids after stop");
    assert!(
        managed_before_stop
            .iter()
            .all(|pid| !live_after_stop.contains(pid)),
        "停机后受管进程树必须全部退出归零"
    );

    // 4. Singleflight Leader 报错（-32601）唤醒全部 Follower
    let tmp_sf = TempTestDir::new("acp032-sf-fail");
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

    // 5. 停机取消场景下 Singleflight Leader 与 Follower 同步唤醒且子进程回收
    let tmp_hold = TempTestDir::new("acp032-sf-cancel");
    let hold_pid_log = tmp_hold.sub("hold_pids.log");
    let mut hold_env = BTreeMap::new();
    hold_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    hold_env.insert("MOCK_ACP_PREVIEW_HOLD".to_owned(), "1".to_owned());
    hold_env.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        hold_pid_log.to_string_lossy().into_owned(),
    );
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
    let hold_spawn_dl = Instant::now() + Duration::from_secs(3);
    while read_pid_lines(&hold_pid_log).is_empty() && Instant::now() < hold_spawn_dl {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !read_pid_lines(&hold_pid_log).is_empty(),
        "挂起预览命令应已启动受管子进程"
    );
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
                outcome: auriga_protocol::CommandOutcome::Ok { .. },
                ..
            })
        ) && !matches!(
            r2,
            Some(ServerFrame::CommandResult {
                outcome: auriga_protocol::CommandOutcome::Ok { .. },
                ..
            })
        ),
        "停机取消应立刻解除 Leader 与 Follower 而不返回成功"
    );
    assert_all_logged_pids_dead(
        &hold_pid_log,
        "停机取消 Singleflight 后挂起子进程必须全部退出",
    )
    .await;
}

#[tokio::test]
async fn acp_033_risk_error_passthrough_without_cross_session_circuit_lockout() {
    let tmp = TempTestDir::new("acp033-risk");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&log_dir).expect("log_dir");
    let _log_guard = init_host_logging(
        RotatingLogConfig {
            max_file_bytes: 64 * 1024,
            ..RotatingLogConfig::for_dir(&log_dir)
        },
        false,
        Some("info,auriga_node=debug"),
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
    let remote_grant = admit_remote_client_grant(&host, "dev-remote-risk");
    let remote_client = InProcessProtocolClient::connect_pre_authorized(
        &host,
        remote_grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;

    let raw_secret_401 = "ANTIGRAVITY_RAW_SECRET_401_UNPREFIXED";
    let raw_secret_403 = "ANTIGRAVITY_RAW_SECRET_403_UNPREFIXED";
    let raw_secret_429 = "ANTIGRAVITY_RAW_SECRET_429_UNPREFIXED";

    // 1. 触发 401 / 403 ToS / 429 速率受限 / 配额耗尽：均当次脱敏返回（校验精准安全提示），全程无需任何重置即立即允许后续新建与外部只读查询
    for (idx, (prompt_cmd, expected_notice_tag)) in [
        (
            format!("[RPC_ERR:401:Unauthorized {raw_secret_401}]"),
            "(401)",
        ),
        (
            format!("[STDERR_EXIT:403 Terms of Service restricted {raw_secret_403}]"),
            "(403/ToS)",
        ),
        (
            format!("[RPC_ERR:429:Too many requests rate limit {raw_secret_429}]"),
            "速率受限 (429)",
        ),
        (
            format!("[RPC_ERR:429:Quota exhausted {raw_secret_429}]"),
            "配额或额度耗尽",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let sid_fail =
            create_test_session(&mut owner, &ws, "agy", &format!("risk-fail-{idx}")).await;
        let sub_name = format!("sub-risk-{idx}");
        let err = run_prompt_until_terminal(&mut owner, &sub_name, &sid_fail, &prompt_cmd, false)
            .await
            .expect_err("must trigger risk error");
        assert!(
            err.1.contains(expected_notice_tag),
            "上行错误消息必须包含脱敏分类提示 {expected_notice_tag}：{}",
            err.1
        );
        assert!(
            !err.1.contains(raw_secret_401)
                && !err.1.contains(raw_secret_403)
                && !err.1.contains(raw_secret_429),
            "上行错误消息绝不得泄漏原始无前缀秘文：{}",
            err.1
        );

        // 全局配置与诊断视图无跨会话熔断字段阻断
        let CommandResponse::HarnessConfigList(cfg_list) = owner
            .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
            .await
            .expect("list after risk error")
        else {
            panic!("expected HarnessConfigList");
        };
        assert!(cfg_list.harnesses.iter().any(|i| i.harness_id == "agy"));

        // 未调用任何重置，紧接着新建 agy 会话 + 跑正常回合 + 只读列表/预览必须直接放行成功
        let sid_next =
            create_test_session(&mut owner, &ws, "agy", &format!("after-risk-{idx}")).await;
        let (ok_text, _) = run_prompt_until_terminal(
            &mut owner,
            &format!("sub-ok-{idx}"),
            &sid_next,
            "recovered-immediately",
            false,
        )
        .await
        .expect("风控错误绝不得锁死后续会话");
        assert!(ok_text.contains("ack:"));

        let CommandResponse::ExternalSessionsList(page) = owner
            .send_command(CommandPayload::ExternalSessionsList(
                ExternalSessionsListParams {
                    harness_id: "agy".to_owned(),
                    workspace_path: ws.to_string_lossy().into_owned(),
                    cursor: None,
                },
            ))
            .await
            .expect("风控错误绝不得阻塞后续外部只读列表")
        else {
            panic!("expected ExternalSessionsList");
        };
        assert_eq!(page.sessions.len(), 2);
    }

    // 2. 验证启动阶段瞬态 stderr 403/401/429 精确 ContractErrorCategory 分类映射，且之后依然零跨会话锁死
    let tmp_boot = TempTestDir::new("acp033-boot-stderr");
    let mut boot_env = BTreeMap::new();
    boot_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    boot_env.insert(
        "MOCK_ACP_EXIT_STDERR".to_owned(),
        "403 Terms of Service suspended ANTIGRAVITY_RAW_SECRET_BOOT_403".to_owned(),
    );
    let (_pb, ws_boot, cfg_boot) = build_isolated_host_config(
        &tmp_boot,
        build_mock_agy_registry(boot_env),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    );
    let host_boot = HeadlessHost::start(cfg_boot).expect("start host_boot");
    let mut owner_boot = InProcessProtocolClient::connect_local_owner(&host_boot).await;

    for (idx, (stderr_msg, secret_sentinel, expected_cat)) in [
        (
            "403 Terms of Service suspended ANTIGRAVITY_RAW_SECRET_BOOT_403",
            "ANTIGRAVITY_RAW_SECRET_BOOT_403",
            ContractErrorCategory::HarnessTosRestricted,
        ),
        (
            "401 Unauthorized invalid credentials ANTIGRAVITY_RAW_SECRET_BOOT_401",
            "ANTIGRAVITY_RAW_SECRET_BOOT_401",
            ContractErrorCategory::HarnessAuthRequired,
        ),
        (
            "429 Quota exhausted rate limit ANTIGRAVITY_RAW_SECRET_BOOT_429",
            "ANTIGRAVITY_RAW_SECRET_BOOT_429",
            ContractErrorCategory::HarnessQuotaExhausted,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if idx > 0 {
            let mut next_env = BTreeMap::new();
            next_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
            next_env.insert("MOCK_ACP_EXIT_STDERR".to_owned(), stderr_msg.to_owned());
            host_boot.harness_adapter().set_command(
                "agy",
                HarnessCommandSpec {
                    program: find_mock_acp_exe(),
                    args: vec![OsString::from("acp")],
                    env_overrides: next_env,
                    ..HarnessCommandSpec::default()
                },
            );
        }
        let s_boot =
            create_test_session(&mut owner_boot, &ws_boot, "agy", &format!("boot-err-{idx}")).await;
        let boot_err = owner_boot
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: s_boot,
                text: "trigger boot stderr".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect_err("启动瞬态 stderr 必须返回精确风控分类");
        assert_eq!(boot_err.0, expected_cat, "stderr={stderr_msg}");
        assert!(!boot_err.1.contains(secret_sentinel));
    }

    // 切换模拟桩恢复正常后（无任何重置），同一宿主立即允许新建会话跑通，
    // 且验证冷会话恢复续聊、ExternalSessionPreview 只读预览与非风控取消后直通放行（ACP-033）。
    let mut ok_env = BTreeMap::new();
    ok_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    ok_env.insert("AURIGA_MOCK_ACP_LIST_SESSIONS".to_owned(), "1".to_owned());
    ok_env.insert("AURIGA_MOCK_LOAD_UPDATE_COUNT".to_owned(), "2".to_owned());
    host_boot.harness_adapter().set_command(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: vec![OsString::from("acp")],
            env_overrides: ok_env.clone(),
            ..HarnessCommandSpec::default()
        },
    );
    let s_boot_next = create_test_session(&mut owner_boot, &ws_boot, "agy", "boot-ok-next").await;
    let (ok_after_boot_err, _) = run_prompt_until_terminal(
        &mut owner_boot,
        "sub-boot-ok",
        &s_boot_next,
        "after-boot-err",
        false,
    )
    .await
    .expect("瞬态启动风控报错后后续会话不得锁死");
    assert!(ok_after_boot_err.contains("ack:"));

    // 1) 卸载该会话使其进入冷态，再次制造一次 429 风控报错后切回正常，验证冷会话恢复续聊与外部预览直通放行。
    host_boot.app().unload_session(&s_boot_next).await;
    let mut err_env_again = BTreeMap::new();
    err_env_again.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    err_env_again.insert(
        "MOCK_ACP_EXIT_STDERR".to_owned(),
        "429 Quota exhausted ANTIGRAVITY_RAW_SECRET_AGAIN".to_owned(),
    );
    host_boot.harness_adapter().set_command(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: vec![OsString::from("acp")],
            env_overrides: err_env_again,
            ..HarnessCommandSpec::default()
        },
    );
    let s_fail_again =
        create_test_session(&mut owner_boot, &ws_boot, "agy", "boot-err-again").await;
    let err_again = owner_boot
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s_fail_again,
            text: "trigger 429 again".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("429 必须返回 HarnessQuotaExhausted");
    assert_eq!(err_again.0, ContractErrorCategory::HarnessQuotaExhausted);

    host_boot.harness_adapter().set_command(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: vec![OsString::from("acp")],
            env_overrides: ok_env,
            ..HarnessCommandSpec::default()
        },
    );
    // 冷会话恢复续聊直通放行。
    let (resumed_text, _) = run_prompt_until_terminal(
        &mut owner_boot,
        "sub-boot-resume",
        &s_boot_next,
        "resume-after-429",
        false,
    )
    .await
    .expect("风控报错恢复正常后冷会话恢复续聊必须直通放行");
    assert!(resumed_text.contains("ack:"));

    // ExternalSessionPreview 外部只读预览直通放行。
    let CommandResponse::ExternalSessionsList(ext_list) = owner_boot
        .send_command(CommandPayload::ExternalSessionsList(
            auriga_protocol::ExternalSessionsListParams {
                workspace_path: ws_boot.to_string_lossy().into_owned(),
                harness_id: "agy".to_owned(),
                cursor: None,
            },
        ))
        .await
        .expect("风控后 external_sessions_list 必须放行")
    else {
        panic!("expected ExternalSessionsList");
    };
    assert!(!ext_list.sessions.is_empty());
    let first_native = ext_list.sessions[0].native_session_id.clone();
    let CommandResponse::ExternalSessionPreview(preview) = owner_boot
        .send_command(CommandPayload::ExternalSessionPreview(
            auriga_protocol::ExternalSessionPreviewParams {
                workspace_path: ws_boot.to_string_lossy().into_owned(),
                harness_id: "agy".to_owned(),
                native_session_id: first_native,
            },
        ))
        .await
        .expect("风控后 external_session_preview 必须直通放行")
    else {
        panic!("expected ExternalSessionPreview");
    };
    assert!(!preview.items.is_empty());

    // 非风控错误（用户主动取消 / 不支持超集）后，同一 harness_id 后续回合仍直通放行。
    let unsup_err = owner_boot
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s_boot_next.clone(),
            text: "non-risk unsupported".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect_err("标准 ACP 传 effort 必须返回 CapabilityUnsupported");
    assert_eq!(unsup_err.0, ContractErrorCategory::CapabilityUnsupported);
    let (after_non_risk, _) = run_prompt_until_terminal(
        &mut owner_boot,
        "sub-after-non-risk",
        &s_boot_next,
        "after-non-risk-ok",
        false,
    )
    .await
    .expect("非风控报错后后续回合必须直通放行");
    assert!(after_non_risk.contains("ack:"));
    host_boot.shutdown().await;

    let _ = &remote_client;
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(
        &log_dir,
        &[
            raw_secret_401,
            raw_secret_403,
            raw_secret_429,
            "ANTIGRAVITY_RAW_SECRET_BOOT",
        ],
    );
}

#[tokio::test]
async fn daem_024_doctor_online_offline_probe_acp_and_zero_secret_leak() {
    let tmp = TempTestDir::new("daem024-doctor");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    let backup_file = tmp.sub("ctrl.aurigabak");
    let spawn_file = tmp.sub("spawns.log");
    let pid_log = tmp.sub("probe-pids.log");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");

    let mock_exe = find_mock_acp_exe();
    let token_sentinel = "ANTIGRAVITY_TOKEN_SENTINEL_DAEM024";

    // 预写入含旧版并发上限字段的 harness-config.json
    fs::write(
        data_dir.join(HARNESS_CONFIG_FILE_NAME),
        r#"{"version":1,"globalMaxConcurrentProcesses":8,"entries":{"agy":{"enabled":true,"maxConcurrentProcesses":2}}}"#,
    )
    .expect("write legacy config");

    // 1. 离线 doctor + --probe-acp（覆盖 codex/pi/agy 三内置驱动，探测后立即退出）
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
        .env("AURIGA_MOCK_PID_LOG", &pid_log)
        .env("ANTIGRAVITY_TEST_TOKEN", token_sentinel)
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
    assert!(
        off_agy["versionSummary"]
            .as_str()
            .is_some_and(|v| v.contains("antigravity-acp")),
        "应包含脱敏 versionSummary：{off_agy}"
    );
    assert_all_logged_pids_dead(&pid_log, "离线 doctor --probe-acp 探测后子进程必须立即退出").await;

    // 2. 启动在线 HeadlessHost：校验精简 harness-config.json 持久化与备份隔离
    let _ = fs::remove_file(&pid_log);
    let mut agy_env = BTreeMap::new();
    agy_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    agy_env.insert(
        "MOCK_ACP_SPAWN_COUNT_FILE".to_owned(),
        spawn_file.to_string_lossy().into_owned(),
    );
    agy_env.insert(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        pid_log.to_string_lossy().into_owned(),
    );
    let paths = HostPaths::from_data_dir(data_dir.clone(), log_dir.clone()).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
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
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("persist harness-config")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    let persisted_raw =
        fs::read_to_string(data_dir.join(HARNESS_CONFIG_FILE_NAME)).expect("read harness-config");
    let persisted_json: Value = serde_json::from_str(&persisted_raw).expect("parse harness-config");
    let agy_persisted = persisted_json["entries"]["agy"]
        .as_object()
        .expect("agy obj");
    assert_eq!(agy_persisted["enabled"], Value::Bool(true));
    assert!(!agy_persisted.contains_key("maxConcurrentProcesses"));
    assert!(!persisted_raw.contains("globalMaxConcurrentProcesses"));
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
        "backup create failed: stderr={}",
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
    assert!(bak_ver.status.success());
    let bak_text = String::from_utf8_lossy(&bak_ver.stdout);
    assert!(
        !bak_text.contains(&mock_exe.to_string_lossy().to_string()),
        "control.db 备份不得包含本机绝对 binary 路径配置：{bak_text}"
    );

    // 3. 触发一次 403 ToS 后清零计数 -> 在线 host_doctor 与 auri doctor --probe-acp 仍正常执行握手并立即退出
    let s_risk = create_test_session(&mut owner, &ws, "agy", "doctor-after-risk").await;
    let _ = run_prompt_until_terminal(
        &mut owner,
        "sub-doc-risk",
        &s_risk,
        "[RPC_ERR:403:Terms of Service suspended]",
        false,
    )
    .await
    .expect_err("trigger 403");
    let _ = owner
        .send_command(CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
            session_id: s_risk,
            cleanup_worktree: false,
        }))
        .await
        .expect("delete risk session");

    let CommandResponse::HostDoctor(doc_online) = owner
        .send_command(CommandPayload::HostDoctor(EmptyCommandParams {}))
        .await
        .expect("host_doctor online")
    else {
        panic!("expected HostDoctor");
    };
    let doc_agy = doc_online
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("doc agy");
    assert!(doc_agy.binary_found);

    let _ = fs::remove_file(&spawn_file);
    let _ = fs::remove_file(&pid_log);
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
        .env("AURIGA_MOCK_PID_LOG", &pid_log)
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
    assert_eq!(open_agy["acpProbeOk"], Value::Bool(true));
    assert!(
        count_lines_non_empty(&spawn_file) >= 1,
        "风控错误后 auri doctor --probe-acp 不再被跳过，应执行单次握手探测"
    );
    assert_all_logged_pids_dead(&pid_log, "在线 doctor --probe-acp 探测后子进程必须立即退出").await;

    // 4. ACP-082 跨进程在线双路径实证（P1 != P2 且 CLI 无程序时零借用 P1）：
    //    先清除第 2 节写入共享 harness-config.json 的 custom_program（持久化覆盖对所有进程生效，优先级高于环境变量），
    //    使在线宿主继续由自身注册表解析 P1（mock_exe），而 CLI 进程按自身环境解析独立 P2 或缺失路径。
    let _ = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(String::new()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("clear shared custom_program before P1/P2 divergence check");
    let p2_dir = tmp.sub("cli-p2-bin");
    fs::create_dir_all(&p2_dir).expect("p2 dir");
    let p2_exe = p2_dir.join(if cfg!(windows) {
        "p2-cli-mock-acp.exe"
    } else {
        "p2-cli-mock-acp"
    });
    fs::copy(&mock_exe, &p2_exe).expect("copy executable P2 mock_acp_harness");
    let p2_spawn_file = tmp.sub("p2-spawns.log");
    let p2_pid_log = tmp.sub("p2-pids.log");
    let _ = fs::remove_file(&spawn_file);

    // 4a) 普通在线 auri doctor（无 --probe-acp）：完整保留宿主整行（P1），且 P1/P2 均零启动
    let mut ord_online_cmd = Command::new(&auri);
    ord_online_cmd
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &p2_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("MOCK_ACP_SPAWN_COUNT_FILE", &p2_spawn_file);
    let ord_online = run_command_async(ord_online_cmd).await;
    assert!(ord_online.status.success());
    let ord_json: Value =
        serde_json::from_str(&String::from_utf8_lossy(&ord_online.stdout)).expect("ord json");
    let ord_agy = ord_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("ord agy");
    assert_eq!(ord_agy["binaryFound"], Value::Bool(true));
    assert_eq!(
        ord_agy["binaryPath"].as_str(),
        Some(mock_exe.to_string_lossy().as_ref()),
        "普通在线 doctor 必须原样保留宿主 P1 路径"
    );
    assert!(ord_agy["acpProbeOk"].is_null());
    assert_eq!(count_lines_non_empty(&spawn_file), 0);
    assert_eq!(count_lines_non_empty(&p2_spawn_file), 0);

    // 4b) 在线 auri doctor --probe-acp（CLI 指向 P2 != 宿主 P1）：握手与能力真实来自 P2 且 P1 零启动
    let mut probe_p2_cmd = Command::new(&auri);
    probe_p2_cmd
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env("AURIGA_AGY_ACP_CMD", &p2_exe)
        .env("AURIGA_HOST_TEST_MOCK_ACP", "1")
        .env("AURIGA_MOCK_AGENT_NAME", "cli-p2-distinct")
        .env("AURIGA_MOCK_AGENT_VERSION", "7.7.7-p2")
        .env("MOCK_ACP_SPAWN_COUNT_FILE", &p2_spawn_file)
        .env("AURIGA_MOCK_PID_LOG", &p2_pid_log);
    let probe_p2 = run_command_async(probe_p2_cmd).await;
    assert!(probe_p2.status.success());
    let p2_json: Value =
        serde_json::from_str(&String::from_utf8_lossy(&probe_p2.stdout)).expect("p2 json");
    let p2_agy = p2_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("p2 agy");
    assert_eq!(p2_agy["binaryFound"], Value::Bool(true));
    assert_eq!(p2_agy["acpProbeOk"], Value::Bool(true));
    assert_eq!(
        p2_agy["binaryPath"].as_str(),
        Some(p2_exe.to_string_lossy().as_ref()),
        "在线 --probe-acp 必须使用 CLI 自身可执行路径 P2"
    );
    assert!(
        p2_agy["versionSummary"]
            .as_str()
            .is_some_and(|v| v.contains("cli-p2-distinct") && v.contains("7.7.7-p2")),
        "在线 --probe-acp 必须返回 P2 实收握手版本摘要：{p2_agy}"
    );
    assert_eq!(
        count_lines_non_empty(&p2_spawn_file),
        1,
        "CLI 可执行 P2 必须实际完成一次握手"
    );
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "在线 --probe-acp 绝不得借用宿主 P1 启动探测"
    );
    assert_all_logged_pids_dead(&p2_pid_log, "P2 探测子进程必须立即退出").await;

    // 4c) 在线 auri doctor --probe-acp（宿主仍持 P1，但 CLI 隔离空 PATH 且无环境覆盖）：
    //     验证 CLI 缺失程序时绝不借用宿主 P1。
    let empty_path_dir = tmp.sub("empty-path");
    fs::create_dir_all(&empty_path_dir).expect("empty path dir");
    let mut probe_missing_cmd = Command::new(&auri);
    probe_missing_cmd
        .args([
            "doctor",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--log-dir",
            &log_dir.to_string_lossy(),
            "--probe-acp",
            "--json",
        ])
        .env_remove("AURIGA_AGY_ACP_CMD")
        .env("PATH", &empty_path_dir);
    let probe_missing = run_command_async(probe_missing_cmd).await;
    assert!(probe_missing.status.success());
    let missing_json: Value = serde_json::from_str(&String::from_utf8_lossy(&probe_missing.stdout))
        .expect("missing json");
    let missing_agy = missing_json["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|h| h["harnessId"] == "agy")
        .expect("missing agy");
    assert_eq!(missing_agy["binaryFound"], Value::Bool(false));
    assert!(missing_agy["binaryPath"].is_null());
    assert!(missing_agy["acpProbeOk"].is_null());
    assert_eq!(
        count_lines_non_empty(&spawn_file),
        0,
        "CLI 缺程序时绝不得借用宿主 P1"
    );

    host.shutdown().await;
    let _ = redact_sensitive_text(&off_stdout);
    assert_dir_zero_secret_occurrences(&log_dir, &[token_sentinel]);
}

#[cfg(windows)]
#[tokio::test]
async fn windows_host_adapter_preserves_npm_cmd_display_path_in_catalog_doctor_and_updates() {
    use auriga_node::test_support::harness::HarnessPort;
    use auriga_node::test_support::harness_adapter::HostHarnessAdapter;
    use auriga_platform::process::ManagedProcessRegistry;

    let tmp = TempTestDir::new("win-npm-adapter");
    let npm_dir = tmp.sub("npm global");
    let node_dir = tmp.sub("nodejs");
    let data_dir = tmp.sub("data");
    fs::create_dir_all(npm_dir.join("node_modules/pi")).expect("npm pi dir");
    fs::create_dir_all(&node_dir).expect("node dir");
    fs::create_dir_all(&data_dir).expect("data dir");

    let node_exe = node_dir.join("node.exe");
    let pi_entry = npm_dir.join("node_modules/pi/cli.js");
    let pi_cmd = npm_dir.join("pi.cmd");
    let pi_posix = npm_dir.join("pi");
    let pi_ps1 = npm_dir.join("pi.ps1");
    let evil_cmd = npm_dir.join("evil.cmd");
    let evil_bat = npm_dir.join("evil.bat");
    let evil_ps1 = npm_dir.join("evil.ps1");

    fs::write(&node_exe, b"node").expect("write node.exe");
    fs::write(&pi_entry, b"console.log('pi');").expect("write cli.js");
    fs::write(&pi_posix, b"#!/bin/sh\necho posix\n").expect("write posix sh");
    fs::write(&pi_ps1, b"node cli.js").expect("write ps1");
    fs::write(
        &pi_cmd,
        "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\" --no-warnings \"%dp0%\\node_modules\\pi\\cli.js\" %*\r\n",
    )
    .expect("write pi.cmd");
    fs::write(&evil_cmd, b"@echo off\ncalc.exe\n").expect("write evil.cmd");
    fs::write(&evil_bat, b"@echo off\nexit /b 0\n").expect("write evil.bat");
    fs::write(&evil_ps1, b"Write-Host evil").expect("write evil.ps1");

    let login_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
        "PATH".to_owned(),
        std::env::join_paths([&npm_dir, &node_dir])
            .expect("join paths")
            .to_string_lossy()
            .into_owned(),
    )]));

    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        Arc::new(LoginEnvProvider::ready(login_env)),
        Duration::from_secs(5),
    )
    .expect("driver catalog")
    .with_data_dir(&data_dir)
    .expect("valid config");

    let pi_cmd_str = pi_cmd.to_string_lossy().into_owned();
    let catalog = adapter
        .snapshot_harness_catalog()
        .await
        .expect("inspect catalog");
    let pi_cat = catalog
        .iter()
        .find(|item| item.harness_id == "pi")
        .expect("pi catalog entry");
    assert!(pi_cat.installed);
    assert!(pi_cat.integrated);
    assert_eq!(
        pi_cat.detected_program.as_deref(),
        Some(pi_cmd_str.as_str())
    );

    let configs = adapter
        .snapshot_runtime_configs()
        .await
        .expect("inspect configs");
    let pi_cfg = configs
        .iter()
        .find(|item| item.harness_id == "pi")
        .expect("pi runtime config");
    assert_eq!(
        pi_cfg.detected_program.as_deref(),
        Some(pi_cmd_str.as_str())
    );

    let doctor = adapter
        .inspect_harness_doctor_entries(false)
        .await
        .expect("inspect harnesses");
    let pi_doc = doctor
        .iter()
        .find(|item| item.harness_id == "pi")
        .expect("pi doctor entry");
    assert!(pi_doc.binary_found);
    assert_eq!(pi_doc.binary_path.as_deref(), Some(pi_cmd_str.as_str()));

    // 显式更新为合法 .cmd 且清空 custom_args 时放行，保留固定入口前缀并继续展示原始 .cmd。
    let updated = adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: "pi".to_owned(),
            enabled: true,
            custom_program: Some(pi_cmd_str.clone()),
            default_permission_mode: None,
            display_name: None,
            custom_args: Some(Vec::new()),
            source: None,
        })
        .await
        .expect("合法 npm .cmd 配置必须放行");
    assert_eq!(updated.custom_program.as_deref(), Some(pi_cmd_str.as_str()));
    assert_eq!(
        updated.detected_program.as_deref(),
        Some(pi_cmd_str.as_str())
    );

    // 非法 .cmd / .bat / .ps1 全部返回 InvalidRequest。
    for bad in [evil_cmd, evil_bat, evil_ps1] {
        let err = adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "pi".to_owned(),
                enabled: true,
                custom_program: Some(bad.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .await
            .expect_err("非法脚本必须被 Fail-Close 拦截");
        assert_eq!(err, ContractErrorCategory::InvalidRequest);
    }

    adapter.shutdown().await;
}

#[test]
fn daem_039_offline_diagnostics_reject_invalid_configuration_without_overwriting() {
    let tmp = TempTestDir::new("daem039-private-path");
    let dir = tmp.sub("data");
    fs::create_dir_all(&dir).expect("data");
    let file = dir.join("harness-config.json");
    let run = || {
        let out = Command::new(auri_bin_path())
            .args(["doctor", "--data-dir"])
            .arg(&dir)
            .arg("--log-dir")
            .arg(tmp.sub("logs"))
            .arg("--json")
            .output()
            .expect("doctor");
        assert!(!out.status.success());
        let msg = String::from_utf8_lossy(&out.stderr);
        assert!(!msg.contains("private-"));
        assert!(out.stdout.is_empty());
        msg.into_owned()
    };
    for bytes in [
        r#"{"entries":{"private-body":"#,
        r#"{"entries":{"private-body invalid":{}}}"#,
        r#"{"version":99,"private-body":true}"#,
    ] {
        fs::write(&file, bytes).expect("fixture");
        assert!(run().contains("格式"));
        assert_eq!(fs::read(&file).expect("unchanged"), bytes.as_bytes());
    }
    fs::remove_file(&file).expect("fixture");
    fs::create_dir(&file).expect("directory");
    assert!(run().contains("读取"));
    assert!(file.is_dir());
}
