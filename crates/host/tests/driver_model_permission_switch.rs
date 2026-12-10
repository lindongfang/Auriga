//! 跨驱动模型与权限模式能力上报、运行时动态切换及真实 CLI L6 探针测试（`B-03`）。
//!
//! 覆盖：`ACP-042`、`ACP-043`、`SESS-026`（宿主 `HeadlessHost` + `SessionsSummary` 端到端）以及 `ACP-044`（`#[ignore]` L6）。
#![allow(clippy::too_many_lines)]

mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_contract::{
    AccessScope, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, DriverTrackWire, HarnessCapabilities, HarnessConfigUpdateParams, HelloFrame,
    HostListDirectoriesParams, ServerFrame, SessionConfigUpdateParams, SessionCreateParams,
    SessionListParams, SessionPromptParams, TimelineDelta, WatchState, WatchTopic,
};
use auriga_control_plane::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind};
use auriga_control_plane::ports::harness::{HarnessLaunchSpec, HarnessPort};
use auriga_harness_driver::{
    AcpDiscoveredSessionConfig, AcpLaunchConfig, CodexAppServerLaunchConfig,
    CodexServerNotification, ModelListParams, ThreadStartParams, TurnStartParams, connect_acp,
    connect_codex_app_server,
};
use auriga_host::harness_adapter::drivers::codex_app_server_backend::resolve_codex_native_command;
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter};
use auriga_host::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_host::login_env::LoginEnvProvider;
use auriga_host::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::HostPaths;
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::Value;
use support::{
    AcceptMatchingTestJws, InProcessProtocolClient, TempTestDir,
    assert_dir_zero_secret_occurrences, find_mock_acp_exe, live_os_process_ids,
};

const WAIT: Duration = Duration::from_secs(10);
const DECOY_OPENAI_KEY: &str = "sk-decoy-openai-b03-must-never-leak";
const DECOY_OPENAI_URL: &str = "https://decoy-byo.invalid/v1";
const DECOY_ANTHROPIC_KEY: &str = "sk-ant-decoy-b03-must-never-leak";
const DECOY_GEMINI_KEY: &str = "AIza-decoy-gemini-b03-must-never-leak";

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

    best.map(|(_, path)| path)
        .expect("expected compiled mock_codex_app_server binary in target deps")
}

/// 构造含 BYO-CLI 诱饵凭据环境变量的受限登录环境快照，用于验证驱动子进程严格隔离诱饵 Key/Base URL。
fn decoy_login_env() -> LoginEnvSnapshot {
    let mut vars = BTreeMap::new();
    vars.insert("OPENAI_API_KEY".to_owned(), DECOY_OPENAI_KEY.to_owned());
    vars.insert("OPENAI_BASE_URL".to_owned(), DECOY_OPENAI_URL.to_owned());
    vars.insert(
        "ANTHROPIC_API_KEY".to_owned(),
        DECOY_ANTHROPIC_KEY.to_owned(),
    );
    vars.insert("ANTHROPIC_BASE_URL".to_owned(), DECOY_OPENAI_URL.to_owned());
    vars.insert("GEMINI_API_KEY".to_owned(), DECOY_GEMINI_KEY.to_owned());
    LoginEnvSnapshot::from_filtered_map(vars)
}

fn mock_codex_spec(
    mode: &str,
    log_path: &Path,
    models_file: Option<&Path>,
    capture_turn_config: bool,
) -> HarnessCommandSpec {
    let mut env = BTreeMap::new();
    env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    env.insert("AURIGA_MOCK_CODEX_MODE".to_owned(), mode.to_owned());
    env.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        log_path.to_string_lossy().into_owned(),
    );
    if capture_turn_config {
        env.insert(
            "AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG".to_owned(),
            "1".to_owned(),
        );
    }
    if let Some(mf) = models_file {
        env.insert(
            "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
            mf.to_string_lossy().into_owned(),
        );
    }
    HarnessCommandSpec {
        program: find_mock_codex_exe(),
        args: Vec::new(),
        env_overrides: env,
    }
}

fn mock_acp_spec(profile: &str, wire_log: &Path, caps_in_init: bool) -> HarnessCommandSpec {
    let mut env = BTreeMap::new();
    env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    env.insert("AURIGA_MOCK_ACP_B03_PROFILE".to_owned(), profile.to_owned());
    env.insert(
        "AURIGA_MOCK_ACP_WIRE_LOG".to_owned(),
        wire_log.to_string_lossy().into_owned(),
    );
    if caps_in_init {
        env.insert("AURIGA_MOCK_ACP_CAPS_IN_INIT".to_owned(), "1".to_owned());
    }
    HarnessCommandSpec {
        program: find_mock_acp_exe(),
        args: Vec::new(),
        env_overrides: env,
    }
}

fn build_host_config(tmp: &TempTestDir, registry: HarnessRegistryConfig) -> HeadlessHostConfig {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths);
    cfg.keyvault_prefer_hardware = false;
    cfg.bind_local_ipc = false;
    cfg.harness_registry = registry;
    cfg.harness_request_timeout = WAIT;
    cfg.harness_turn_idle_timeout = WAIT;
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(decoy_login_env())));
    cfg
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

fn is_turn_terminal(delta: &TimelineDelta) -> bool {
    delta.subagent_session_id.is_none()
        && (delta.item_key.ends_with(":turn_end") || delta.item_key.ends_with(":error"))
}

async fn wait_turn_end(client: &mut InProcessProtocolClient, session_id: &str) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        let Some(frame) = client.next_frame(rem).await else {
            break;
        };
        if let ServerFrame::StreamDelta { frame: d, .. } = frame
            && d.stream_id == session_id
            && is_turn_terminal(&d.delta)
        {
            return;
        }
    }
    panic!("timed out waiting for turn terminal frame on session {session_id}");
}

async fn wait_sessions_summary(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    expected_model: Option<&str>,
    expected_mode: Option<&str>,
) {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        let Some(frame) = client.next_frame(rem).await else {
            break;
        };
        if let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(rows),
            ..
        } = frame
            && let Some(row) = rows.iter().find(|r| r.session_id == session_id)
            && row.model.as_deref() == expected_model
            && row.permission_mode.as_deref() == expected_mode
        {
            return;
        }
    }
    panic!(
        "timed out waiting for SessionsSummary({session_id}) -> model={expected_model:?}, mode={expected_mode:?}"
    );
}

#[tokio::test]
async fn acp_042_cross_driver_capability_discovery_fallback_eviction_and_extra_fidelity() {
    let tmp = TempTestDir::new("b03-acp042");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let codex_log = tmp.sub("codex-wire.log");
    let codex_models_file = tmp.sub("codex-models.json");
    let codex_fallback_log = tmp.sub("codex-fallback.log");
    let agy_init_log = tmp.sub("agy-init.log");
    let agy_session_log = tmp.sub("agy-session.log");
    let pi_log = tmp.sub("pi.log");

    std::fs::write(
        &codex_models_file,
        serde_json::json!([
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
            }
        ])
        .to_string(),
    )
    .expect("write initial codex models");

    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "codex",
        mock_codex_spec("b03_caps", &codex_log, Some(&codex_models_file), false),
    );
    reg.register("agy-init", mock_acp_spec("agy", &agy_init_log, true));
    reg.register("agy", mock_acp_spec("agy", &agy_session_log, false));
    reg.register("pi", mock_acp_spec("pi", &pi_log, false));

    let proc_reg = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        Arc::clone(&proc_reg),
        reg,
        Arc::new(LoginEnvProvider::ready(decoy_login_env())),
        WAIT,
    )
    .with_data_dir(&tmp.sub("data"));

    // 1. Codex 冷态零子进程诚实能力（无静态模型名单兜底，冷态未拉取 model/list 前不伪造推理强度）。
    let cold_codex_caps: HarnessCapabilities = adapter.capabilities("codex").await;
    assert_eq!(cold_codex_caps.driver_track, DriverTrackWire::Native);
    assert!(!cold_codex_caps.supports_effort);
    assert!(cold_codex_caps.supported_efforts.is_empty());
    assert!(cold_codex_caps.models.is_empty());
    assert!(cold_codex_caps.default_model.is_none());
    assert_eq!(cold_codex_caps.permission_modes.len(), 3);
    assert_eq!(
        cold_codex_caps
            .permission_modes
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("read-only", "read-only"),
            ("workspace-write", "workspace-write"),
            ("danger-full-access", "danger-full-access"),
        ]
    );
    assert_eq!(
        cold_codex_caps.default_permission_mode.as_deref(),
        Some("workspace-write")
    );
    assert!(
        cold_codex_caps
            .permission_modes
            .iter()
            .any(|m| m.id == "danger-full-access" && m.dangerous)
    );
    assert!(
        cold_codex_caps
            .permission_modes
            .iter()
            .filter(|m| m.id != "danger-full-access")
            .all(|m| !m.dangerous)
    );

    // 2. 启动 Codex 会话触发非阻塞 `model/list`，验证返回动态模型列表并写入缓存。
    let opened_codex = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start codex session");
    let opened_codex_caps = opened_codex
        .session_capabilities
        .as_ref()
        .expect("codex session_capabilities");
    assert_eq!(opened_codex_caps.models, vec!["gpt-5.4", "gpt-5.4-mini"]);
    assert!(opened_codex_caps.supports_effort);
    assert_eq!(
        opened_codex_caps.supported_efforts,
        vec!["low", "medium", "high"]
    );
    assert_eq!(
        adapter.capabilities("codex").await.models,
        vec!["gpt-5.4", "gpt-5.4-mini"]
    );
    opened_codex
        .handle
        .shutdown()
        .await
        .expect("shutdown codex");

    // 3. 更新模型文件并调用 `set_command`（触发 `bump_harness_generation`）验证缓存失效与再次刷新。
    std::fs::write(
        &codex_models_file,
        serde_json::json!([
            {
                "id": "gpt-5.4",
                "isDefault": true,
                "supportedReasoningEfforts": [{ "reasoningEffort": "high" }]
            },
            {
                "id": "codex-b03-preview",
                "isDefault": false,
                "supportedReasoningEfforts": [{ "reasoningEffort": "medium" }]
            }
        ])
        .to_string(),
    )
    .expect("update codex models");
    // 失效前仍读取旧缓存。
    assert_eq!(
        adapter.capabilities("codex").await.models,
        vec!["gpt-5.4", "gpt-5.4-mini"]
    );
    adapter.set_command(
        "codex",
        mock_codex_spec("b03_caps", &codex_log, Some(&codex_models_file), false),
    );
    // 失效后立即退回静态基线，再次启动会话刷新为新模型集合。
    assert_eq!(adapter.capabilities("codex").await, cold_codex_caps);
    let reopened_codex = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("restart codex session");
    let reopened_caps = adapter.capabilities("codex").await;
    assert_eq!(reopened_caps.models, vec!["gpt-5.4", "codex-b03-preview"]);
    assert!(reopened_caps.supports_effort);
    assert_eq!(reopened_caps.supported_efforts, vec!["high", "medium"]);
    reopened_codex
        .handle
        .shutdown()
        .await
        .expect("shutdown reopened codex");

    // 4. 独立 `HostHarnessAdapter` 验证 Codex `model/list` 返回 `-32601` 时诚实返回空模型列表。
    let mut fallback_reg = HarnessRegistryConfig::new();
    fallback_reg.register(
        "codex",
        mock_codex_spec("model_list_unsupported", &codex_fallback_log, None, false),
    );
    let fallback_adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        Arc::clone(&proc_reg),
        fallback_reg,
        Arc::new(LoginEnvProvider::ready(decoy_login_env())),
        WAIT,
    )
    .with_data_dir(&tmp.sub("data-fallback"));
    let opened_fallback = fallback_adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start fallback codex session");
    let fallback_caps = fallback_adapter.capabilities("codex").await;
    assert_eq!(fallback_caps.driver_track, DriverTrackWire::Native);
    assert!(fallback_caps.models.is_empty());
    assert!(fallback_caps.default_model.is_none());
    assert!(!fallback_caps.supports_effort);
    assert!(fallback_caps.supported_efforts.is_empty());
    opened_fallback
        .handle
        .shutdown()
        .await
        .expect("shutdown fallback codex");
    fallback_adapter.shutdown().await;

    // 5. 标准 ACP (`agy-init`) 通过握手 `initialize` 直接提取能力并填充缓存（`supports_effort == false`）。
    let _ = adapter
        .probe_single_acp_handshake_for_doctor("agy-init")
        .await
        .expect("probe agy-init handshake");
    let agy_init_caps = adapter.capabilities("agy-init").await;
    assert_eq!(agy_init_caps.driver_track, DriverTrackWire::StandardAcp);
    assert!(!agy_init_caps.supports_effort);
    assert!(agy_init_caps.supported_efforts.is_empty());
    assert_eq!(
        agy_init_caps.models,
        vec!["gemini-3.1-pro", "gemini-3.1-flash"]
    );
    assert_eq!(
        agy_init_caps.default_model.as_deref(),
        Some("gemini-3.1-pro")
    );
    assert_eq!(
        agy_init_caps.default_permission_mode.as_deref(),
        Some("edit")
    );
    assert_eq!(agy_init_caps.permission_modes.len(), 3);
    assert!(
        agy_init_caps
            .permission_modes
            .iter()
            .any(|m| m.id == "bypass-all" && m.dangerous)
    );
    assert!(
        agy_init_caps
            .permission_modes
            .iter()
            .filter(|m| m.id != "bypass-all")
            .all(|m| !m.dangerous)
    );

    // 6. 标准 ACP (`agy`) 在 `session/new` 首次发现并反哺缓存与初始展示态。
    let agy_cold = adapter.capabilities("agy").await;
    assert!(agy_cold.models.is_empty());
    let opened_agy = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "agy".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start agy session");
    assert_eq!(opened_agy.initial_model.as_deref(), Some("gemini-3.1-pro"));
    assert_eq!(opened_agy.initial_permission_mode.as_deref(), Some("edit"));
    let agy_session_caps = opened_agy
        .session_capabilities
        .as_ref()
        .expect("agy session_capabilities populated");
    assert_eq!(
        agy_session_caps.models,
        vec!["gemini-3.1-pro", "gemini-3.1-flash"]
    );
    let agy_cached_after_open = adapter.capabilities("agy").await;
    assert_eq!(
        agy_cached_after_open.models,
        vec!["gemini-3.1-pro", "gemini-3.1-flash"]
    );
    assert_eq!(agy_cached_after_open.permission_modes.len(), 3);
    opened_agy.handle.shutdown().await.expect("shutdown agy");

    // 7. 标准 ACP (`pi`) 未声明 `modes` 时严格返回空 `permission_modes == []`。
    let opened_pi = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "pi".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("start pi session");
    let pi_caps = adapter.capabilities("pi").await;
    assert_eq!(pi_caps.driver_track, DriverTrackWire::StandardAcp);
    assert!(!pi_caps.supports_effort);
    assert!(pi_caps.supported_efforts.is_empty());
    assert_eq!(pi_caps.models, vec!["claude-sonnet-4", "claude-opus-4"]);
    assert!(pi_caps.permission_modes.is_empty());
    assert_eq!(pi_caps.default_permission_mode, None);
    opened_pi.handle.shutdown().await.expect("shutdown pi");

    // 8. ACP `RawValue` `extra` 大整数透传保真（>2^53 零精度丢失）与诱饵凭据零泄漏。
    let mut extra_map = BTreeMap::new();
    let raw_val = serde_json::value::RawValue::from_string(
        serde_json::json!({
            "currentModelId": "gemini-3.1-pro",
            "availableModels": [{ "modelId": "gemini-3.1-pro" }],
            "xOrder": 9_007_199_254_740_995_u64
        })
        .to_string(),
    )
    .expect("raw value");
    extra_map.insert("models".to_owned(), raw_val);
    extra_map.insert(
        "customBigInt".to_owned(),
        serde_json::value::RawValue::from_string("9007199254740995".to_owned()).expect("raw u64"),
    );
    let parsed_extra = AcpDiscoveredSessionConfig::from_session_extra(&extra_map);
    assert_eq!(parsed_extra.models, vec!["gemini-3.1-pro"]);
    assert_eq!(
        extra_map.get("customBigInt").map(|v| v.get()),
        Some("9007199254740995")
    );

    adapter.shutdown().await;
    for log in [
        &codex_log,
        &codex_fallback_log,
        &agy_init_log,
        &agy_session_log,
        &pi_log,
    ] {
        let content = std::fs::read_to_string(log).unwrap_or_default();
        for secret in [
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ] {
            assert!(
                !content.contains(secret),
                "JSON-RPC 线缆不得传输或干预用户 BYO-CLI 凭据/BaseURL：{log:?}\n{content}"
            );
        }
    }
}

#[tokio::test]
async fn acp_043_and_sess_026_cross_driver_runtime_switch_wire_watch_and_errors() {
    let tmp = TempTestDir::new("b03-acp043-sess026");
    let _log_guard = install_test_logger(&tmp);
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");

    let codex_log = tmp.sub("codex-switch.log");
    let agy_log = tmp.sub("agy-switch.log");
    let agy_unsup_log = tmp.sub("agy-unsup-switch.log");
    let pi_log = tmp.sub("pi-switch.log");

    let mut reg = HarnessRegistryConfig::new();
    reg.register("codex", mock_codex_spec("b03_caps", &codex_log, None, true));
    reg.register("agy", mock_acp_spec("agy", &agy_log, true));
    reg.register(
        "agy-unsup",
        mock_acp_spec("agy_unsupported_set", &agy_unsup_log, true),
    );
    reg.register("pi", mock_acp_spec("pi", &pi_log, true));

    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut watch_client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 使用独立会话连接订阅 SessionsSummary watch 监听实时快照广播。
    let initial_watch = watch_client
        .subscribe_watch("watch-b03", WatchTopic::SessionsSummary)
        .await
        .expect("initial SessionsSummary snapshot");
    assert!(matches!(
        initial_watch,
        ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(_),
            ..
        }
    ));

    // === 1. Codex 全链路：冷态基线切换 -> 首轮打开触发 model/list -> 热切换动态模型 -> 3 轮 Wire 校验 ===
    let CommandResponse::SessionCreate(codex_created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Codex B03".to_owned()),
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
    let codex_sid = codex_created.session_id;
    assert!(
        client
            .subscribe_cursor("sub-codex", &codex_sid, None)
            .await
            .is_none()
    );

    // 冷态配置切换（仅命中静态基线模型与受控 3 档权限，不拉起子进程）。
    let CommandResponse::SessionConfigUpdate(upd1) = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: Some("gpt-5.4-mini".to_owned()),
                permission_mode: Some("read-only".to_owned()),
            },
        ))
        .await
        .expect("codex cold SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(upd1.model.as_deref(), Some("gpt-5.4-mini"));
    assert_eq!(upd1.permission_mode.as_deref(), Some("read-only"));
    wait_sessions_summary(
        &mut watch_client,
        &codex_sid,
        Some("gpt-5.4-mini"),
        Some("read-only"),
    )
    .await;

    // 回合 1：启动进程同时完成 `model/list` 动态发现，并在 Wire 层下发 readOnly + on-request + gpt-5.4-mini。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: codex_sid.clone(),
            text: "turn-1".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("codex prompt 1");
    wait_turn_end(&mut client, &codex_sid).await;

    // 活跃状态二次热切换至 `model/list` 新发现的模型 `codex-b03-preview` + `danger-full-access`。
    let CommandResponse::SessionConfigUpdate(upd2) = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: Some("codex-b03-preview".to_owned()),
                permission_mode: Some("danger-full-access".to_owned()),
            },
        ))
        .await
        .expect("codex hot SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(upd2.model.as_deref(), Some("codex-b03-preview"));
    assert_eq!(upd2.permission_mode.as_deref(), Some("danger-full-access"));
    wait_sessions_summary(
        &mut watch_client,
        &codex_sid,
        Some("codex-b03-preview"),
        Some("danger-full-access"),
    )
    .await;

    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: codex_sid.clone(),
            text: "turn-2".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("codex prompt 2");
    wait_turn_end(&mut client, &codex_sid).await;

    // 三次切回 workspace-write -> sandboxPolicy == {"type":"workspaceWrite"}。
    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: None,
                permission_mode: Some("workspace-write".to_owned()),
            },
        ))
        .await
        .expect("codex switch workspace-write");
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: codex_sid.clone(),
            text: "turn-3".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("codex prompt 3");
    wait_turn_end(&mut client, &codex_sid).await;

    let codex_wire = std::fs::read_to_string(&codex_log).expect("read codex wire log");
    let thread_start_obs: Vec<Value> = codex_wire
        .lines()
        .filter_map(|line| line.strip_prefix("OBSERVED_THREAD_START_CONFIG="))
        .filter_map(|json_str| serde_json::from_str::<Value>(json_str).ok())
        .collect();
    assert_eq!(
        thread_start_obs.len(),
        1,
        "expected 1 codex thread/start: {codex_wire}"
    );
    assert_eq!(thread_start_obs[0]["model"], "gpt-5.4-mini");
    assert!(thread_start_obs[0]["approvalPolicy"].is_null());
    assert_eq!(thread_start_obs[0]["sandbox"], "read-only");

    let turn_obs: Vec<Value> = codex_wire
        .lines()
        .filter_map(|line| line.strip_prefix("OBSERVED_TURN_CONFIG="))
        .filter_map(|json_str| serde_json::from_str::<Value>(json_str).ok())
        .collect();
    assert_eq!(turn_obs.len(), 3, "expected 3 codex turns: {codex_wire}");
    // 回合 1：建连时已于 thread/start 一次定型，常规 turn/start 零覆写。
    assert!(turn_obs[0]["model"].is_null());
    assert!(turn_obs[0]["approvalPolicy"].is_null());
    assert!(turn_obs[0]["sandboxPolicy"].is_null());
    // 回合 2、3：运行期显式热切换后按覆写维稳定下发，不隐式触碰 approvalPolicy。
    assert_eq!(turn_obs[1]["model"], "codex-b03-preview");
    assert!(turn_obs[1]["approvalPolicy"].is_null());
    assert_eq!(turn_obs[1]["sandboxPolicy"]["type"], "dangerFullAccess");
    assert_eq!(turn_obs[2]["model"], "codex-b03-preview");
    assert!(turn_obs[2]["approvalPolicy"].is_null());
    assert_eq!(turn_obs[2]["sandboxPolicy"]["type"], "workspaceWrite");

    // 经 Host Guardrail 命令验证代数刷新不报错。
    let _ = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("harness config reload");

    // === 1.5 验证按驱动持久化 defaultPermissionMode：合法放行、非法拦截、仅改默认权限不踢共享守护 ===
    let pids_before_perm_only: Vec<u32> = live_os_process_ids()
        .expect("live_os_process_ids")
        .into_iter()
        .filter(|&pid| host.process_registry().is_pid_managed(pid))
        .collect();
    let CommandResponse::HarnessConfigUpdate(codex_perm_updated) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("read-only".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("set codex defaultPermissionMode read-only")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(
        codex_perm_updated.default_permission_mode.as_deref(),
        Some("read-only")
    );
    let pids_after_perm_only: Vec<u32> = live_os_process_ids()
        .expect("live_os_process_ids")
        .into_iter()
        .filter(|&pid| host.process_registry().is_pid_managed(pid))
        .collect();
    assert_eq!(
        pids_after_perm_only, pids_before_perm_only,
        "仅修改 defaultPermissionMode 不得触发 Codex 共享守护换代重启"
    );

    // 非法档位（如跨平台旧预设名 accept_edits）与无权限模式驱动 pi 的非空传入均必须被拒绝且不破坏原值。
    let invalid_codex_perm = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("accept_edits".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect_err("invalid codex defaultPermissionMode must fail");
    assert_eq!(invalid_codex_perm.0, ContractErrorCategory::InvalidRequest);

    let invalid_pi_perm = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "pi".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("read-only".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect_err("pi has empty permissionModes and must reject non-empty defaultPermissionMode");
    assert_eq!(invalid_pi_perm.0, ContractErrorCategory::InvalidRequest);

    let CommandResponse::HarnessConfigList(cfg_list_after_perm) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("list harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_listed = cfg_list_after_perm
        .harnesses
        .iter()
        .find(|item| item.harness_id == "codex")
        .expect("codex item");
    assert_eq!(
        codex_listed.default_permission_mode.as_deref(),
        Some("read-only")
    );
    let pi_listed = cfg_list_after_perm
        .harnesses
        .iter()
        .find(|item| item.harness_id == "pi")
        .expect("pi item");
    assert_eq!(pi_listed.default_permission_mode, None);

    // 清空 defaultPermissionMode 应恢复为 None。
    let CommandResponse::HarnessConfigUpdate(codex_perm_cleared) = client
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("clear codex defaultPermissionMode")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(codex_perm_cleared.default_permission_mode, None);

    // === 2. 标准 ACP (`agy`) 成功 `session/set_model` + `session/set_mode` 下发 ===
    let CommandResponse::SessionCreate(agy_created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("Agy B03".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create agy session")
    else {
        panic!("expected SessionCreate");
    };
    let agy_sid = agy_created.session_id;
    assert!(
        client
            .subscribe_cursor("sub-agy", &agy_sid, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: agy_sid.clone(),
            text: "warm-up".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("agy prompt 1");
    wait_turn_end(&mut client, &agy_sid).await;

    let CommandResponse::SessionConfigUpdate(agy_upd) = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: agy_sid.clone(),
                model: Some("gemini-3.1-flash".to_owned()),
                permission_mode: Some("bypass-all".to_owned()),
            },
        ))
        .await
        .expect("agy hot SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(agy_upd.model.as_deref(), Some("gemini-3.1-flash"));
    assert_eq!(agy_upd.permission_mode.as_deref(), Some("bypass-all"));
    let agy_wire = std::fs::read_to_string(&agy_log).expect("read agy wire log");
    assert!(
        agy_wire.contains("RPC:session/set_model:") && agy_wire.contains("gemini-3.1-flash"),
        "agy must receive session/set_model: {agy_wire}"
    );
    assert!(
        agy_wire.contains("RPC:session/set_mode:") && agy_wire.contains("bypass-all"),
        "agy must receive session/set_mode: {agy_wire}"
    );

    // === 3. 标准 ACP (`agy-unsup`) `-32601` 真实透传为 CapabilityUnsupported 且原配置不变 ===
    let CommandResponse::SessionCreate(agy_u_created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy-unsup".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create agy-unsup session")
    else {
        panic!("expected SessionCreate");
    };
    let agy_u_sid = agy_u_created.session_id;
    assert!(
        client
            .subscribe_cursor("sub-agy-u", &agy_u_sid, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: agy_u_sid.clone(),
            text: "warm".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("agy-unsup prompt");
    wait_turn_end(&mut client, &agy_u_sid).await;

    // 先切换 model 成功。
    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: agy_u_sid.clone(),
                model: Some("gemini-3.1-flash".to_owned()),
                permission_mode: None,
            },
        ))
        .await
        .expect("agy-unsup model switch ok");

    // 再切换 permission_mode 遇到 `-32601`，返回 CapabilityUnsupported 且原 model 保持不变。
    let err_unsup = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: agy_u_sid.clone(),
                model: None,
                permission_mode: Some("plan".to_owned()),
            },
        ))
        .await
        .expect_err("agy-unsup -32601 must fail with CapabilityUnsupported");
    assert_eq!(err_unsup.0, ContractErrorCategory::CapabilityUnsupported);
    let CommandResponse::SessionList(list_after_err) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list")
    else {
        panic!("expected SessionList");
    };
    let agy_u_row = list_after_err
        .sessions
        .iter()
        .find(|s| s.session_id == agy_u_sid)
        .expect("agy_u row");
    assert_eq!(agy_u_row.model.as_deref(), Some("gemini-3.1-flash"));
    assert_ne!(agy_u_row.permission_mode.as_deref(), Some("plan"));

    // === 4. Pi 预热后：空 `permission_modes` 拒绝 `permission_mode` 切换但允许 `model` 切换 ===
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
        panic!("expected SessionCreate");
    };
    let pi_sid = pi_created.session_id;
    assert!(
        client
            .subscribe_cursor("sub-pi", &pi_sid, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: pi_sid.clone(),
            text: "warm-pi".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("pi warm prompt");
    wait_turn_end(&mut client, &pi_sid).await;

    let err_pi = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: pi_sid.clone(),
                model: None,
                permission_mode: Some("plan".to_owned()),
            },
        ))
        .await
        .expect_err("pi empty permission_modes must return CapabilityUnsupported");
    assert_eq!(err_pi.0, ContractErrorCategory::CapabilityUnsupported);
    let CommandResponse::SessionConfigUpdate(pi_ok) = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: pi_sid.clone(),
                model: Some("claude-opus-4".to_owned()),
                permission_mode: None,
            },
        ))
        .await
        .expect("pi model switch")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(pi_ok.model.as_deref(), Some("claude-opus-4"));
    let pi_wire = std::fs::read_to_string(&pi_log).expect("read pi wire log");
    assert!(
        pi_wire.contains("RPC:session/set_model:") && pi_wire.contains("claude-opus-4"),
        "pi must receive session/set_model: {pi_wire}"
    );

    // 验证日志目录与所有进程日志零 BYO-CLI 诱饵凭据泄漏，并清理 Host 确定性退出。
    drop(watch_client);
    drop(client);
    host.shutdown().await;
    for log in [&codex_log, &agy_log, &agy_unsup_log, &pi_log] {
        let content = std::fs::read_to_string(log).unwrap_or_default();
        for secret in [
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ] {
            assert!(
                !content.contains(secret),
                "JSON-RPC 线缆不得传输或干预用户 BYO-CLI 凭据/BaseURL：{log:?}\n{content}"
            );
        }
    }
    assert_dir_zero_secret_occurrences(
        &tmp.sub("logs"),
        &[
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ],
    );
    assert_dir_zero_secret_occurrences(
        &tmp.sub("data"),
        &[
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ],
    );
}

#[tokio::test]
#[ignore = "真实本机 codex app-server --stdio L6 探针（要求可执行且已登录的 codex CLI；缺前提立即 panic）"]
async fn acp_044_real_codex_capabilities_and_model_list_probe() {
    let tmp = TempTestDir::new("b03-l6-codex");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");

    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let reg = HarnessRegistryConfig::new();
    let resolved = resolve_codex_native_command(&reg, "codex", &login_env)
        .expect("ACP-044(codex) 前提缺失：未找到可执行 codex 二进制");
    let login_status = std::process::Command::new(&resolved.program)
        .args(["login", "status"])
        .output()
        .expect("ACP-044(codex) 执行 codex login status 失败");
    assert!(
        login_status.status.success(),
        "ACP-044(codex) 前提缺失：codex 尚未登录 (status={})",
        login_status.status
    );

    // 1. 直接验证真实 `model/list` 与 `turn/start` 携带模型及沙箱参数。
    let mut proc_spec = ManagedProcessSpec::new(&resolved.program);
    proc_spec.args.clone_from(&resolved.args);
    proc_spec.cwd = Some(ws.clone());
    proc_spec.base_env = login_env.as_env_map().clone();
    proc_spec.env_overrides.clone_from(&resolved.env_overrides);
    proc_spec.inherit_parent_env = false;
    let mut cfg = CodexAppServerLaunchConfig::new(proc_spec);
    cfg.request_timeout = Duration::from_secs(20);

    let (conn, mut notif_rx) = connect_codex_app_server(ManagedProcessRegistry::new(), cfg)
        .await
        .expect("connect real codex app-server");
    let listed = conn
        .model_list(&ModelListParams::default())
        .await
        .expect("real codex model/list");
    assert!(
        !listed.data.is_empty(),
        "real codex model/list must return >= 1 model"
    );
    let default_model = listed
        .data
        .iter()
        .find(|m| m.is_default == Some(true))
        .or_else(|| listed.data.first())
        .and_then(|m| {
            m.id.as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| m.model.as_deref().filter(|s| !s.is_empty()))
                .map(str::to_owned)
        })
        .expect("real codex default model id");

    let started = conn
        .thread_start(&ThreadStartParams {
            cwd: Some(ws.to_string_lossy().into_owned()),
            model: Some(default_model.clone()),
            approval_policy: Some("on-request".to_owned()),
            sandbox: Some("read-only".to_owned()),
            extra: BTreeMap::new(),
        })
        .await
        .expect("real thread/start");
    let _ = conn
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
            model: Some(default_model),
            approval_policy: Some("on-request".to_owned()),
            sandbox_policy: Some(auriga_harness_driver::CodexSandboxPolicy::ReadOnly),
            extra: BTreeMap::new(),
        })
        .await
        .expect("real turn/start with model+approvalPolicy+sandboxPolicy");
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut turn_done = false;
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
    assert!(turn_done, "real codex turn/start must complete");
    drop(conn);

    // 2. 通过 `HostHarnessAdapter::capabilities("codex")` 校验真实 3 档受控权限与能力上报。
    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        reg,
        Arc::new(LoginEnvProvider::ready(login_env)),
        Duration::from_secs(20),
    )
    .with_data_dir(&tmp.sub("data"));
    let runtime_configs = adapter.snapshot_runtime_configs().await;
    let caps = runtime_configs
        .into_iter()
        .find(|item| item.harness_id == "codex")
        .map(|item| item.capabilities)
        .unwrap_or(adapter.capabilities("codex").await);
    assert_eq!(caps.driver_track, DriverTrackWire::Native);
    assert!(!caps.models.is_empty());
    assert!(caps.supports_effort);
    assert!(!caps.supported_efforts.is_empty());
    assert_eq!(caps.permission_modes.len(), 3);
    assert!(
        caps.permission_modes
            .iter()
            .any(|m| m.id == "danger-full-access" && m.dangerous)
    );
    adapter.shutdown().await;
}

#[tokio::test]
#[ignore = "真实本机 agy ACP L6 探针（要求可执行且支持 stdio ACP 协议的 agy；缺前提或超时立即 panic）"]
async fn acp_044_real_agy_acp_probe() {
    let tmp = TempTestDir::new("b03-l6-agy");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let reg = HarnessRegistryConfig::from_env();
    let program = reg
        .get("agy")
        .map(|s| s.program.clone())
        .or_else(|| {
            login_env
                .probe_paths(&["agy"])
                .binaries
                .get("agy")
                .cloned()
                .flatten()
        })
        .expect("ACP-044(agy) 前提缺失：未找到可执行 agy 二进制或 AURIGA_AGY_ACP_CMD");
    let args = reg
        .get("agy")
        .map_or_else(|| vec![OsString::from("acp")], |s| s.args.clone());

    let mut proc_spec = ManagedProcessSpec::new(&program);
    proc_spec.args = args;
    proc_spec.cwd = Some(ws);
    proc_spec.base_env = login_env.as_env_map().clone();
    proc_spec.inherit_parent_env = false;
    let mut acp_cfg = AcpLaunchConfig::new(proc_spec);
    acp_cfg.request_timeout = Duration::from_secs(12);
    let (conn, _updates) = connect_acp(ManagedProcessRegistry::new(), acp_cfg)
        .await
        .expect("ACP-044(agy) 无法以 stdio ACP 协议握手 agy");
    let _discovered = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
    drop(conn);
    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        reg,
        Arc::new(LoginEnvProvider::ready(login_env)),
        Duration::from_secs(15),
    )
    .with_data_dir(&tmp.sub("data"));
    let caps = adapter.capabilities("agy").await;
    assert_eq!(caps.driver_track, DriverTrackWire::StandardAcp);
    assert!(!caps.supports_effort);
    adapter.shutdown().await;
}

#[tokio::test]
#[ignore = "真实本机 pi ACP L6 探针（要求可执行且支持 stdio ACP 协议的 pi；缺前提或超时立即 panic）"]
async fn acp_044_real_pi_acp_probe() {
    let tmp = TempTestDir::new("b03-l6-pi");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let login_env = LoginEnvSnapshot::from_filtered_map(std::env::vars().collect());
    let reg = HarnessRegistryConfig::from_env();
    let program = reg
        .get("pi")
        .map(|s| s.program.clone())
        .or_else(|| {
            login_env
                .probe_paths(&["pi"])
                .binaries
                .get("pi")
                .cloned()
                .flatten()
        })
        .expect("ACP-044(pi) 前提缺失：未找到可执行 pi 二进制或 AURIGA_PI_ACP_CMD");
    let args = reg.get("pi").map(|s| s.args.clone()).unwrap_or_default();

    let mut proc_spec = ManagedProcessSpec::new(&program);
    proc_spec.args = args;
    proc_spec.cwd = Some(ws);
    proc_spec.base_env = login_env.as_env_map().clone();
    proc_spec.inherit_parent_env = false;
    let mut acp_cfg = AcpLaunchConfig::new(proc_spec);
    acp_cfg.request_timeout = Duration::from_secs(12);
    let (conn, _updates) = connect_acp(ManagedProcessRegistry::new(), acp_cfg)
        .await
        .expect("ACP-044(pi) 无法以 stdio ACP 协议握手 pi");
    let _discovered = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
    drop(conn);
    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        reg,
        Arc::new(LoginEnvProvider::ready(login_env)),
        Duration::from_secs(15),
    )
    .with_data_dir(&tmp.sub("data"));
    let caps = adapter.capabilities("pi").await;
    assert_eq!(caps.driver_track, DriverTrackWire::StandardAcp);
    assert!(!caps.supports_effort);
    adapter.shutdown().await;
}

#[tokio::test]
async fn issue_357_codex_cold_list_aligns_model_list_and_local_config() {
    let tmp = TempTestDir::new("issue-357-codex-align");
    let ws = tmp.sub("workspace");
    let codex_home = tmp.sub("codex-home");
    std::fs::create_dir_all(&ws).expect("create workspace");
    std::fs::create_dir_all(&codex_home).expect("create codex home");

    // 写入本机 Codex 配置（包含自定义模型与诱饵凭据，验证仅读取 model 且严禁泄露密钥）。
    let custom_model = "custom-proxy/gpt-5-enterprise";
    let decoy_toml_secret = "sk-decoy-toml-secret-must-never-leak";
    std::fs::write(
        codex_home.join("config.toml"),
        format!(
            "model = \"{custom_model}\"\n[model_providers.custom]\napi_key = \"{decoy_toml_secret}\"\n"
        ),
    )
    .expect("write config.toml");

    let codex_log = tmp.sub("codex.log");
    let codex_models_file = tmp.sub("codex-models.json");
    std::fs::write(
        &codex_models_file,
        serde_json::json!([
            {
                "id": "gpt-5.4",
                "model": "gpt-5.4",
                "isDefault": true
            },
            {
                "id": "gpt-5.4-mini",
                "model": "gpt-5.4-mini",
                "isDefault": false
            }
        ])
        .to_string(),
    )
    .expect("write codex-models.json");

    let mut env = BTreeMap::new();
    env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    env.insert("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned());
    env.insert(
        "AURIGA_MOCK_CODEX_LOG".to_owned(),
        codex_log.to_string_lossy().into_owned(),
    );
    env.insert(
        "AURIGA_MOCK_CODEX_CAPTURE_TURN_CONFIG".to_owned(),
        "1".to_owned(),
    );
    env.insert(
        "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
        codex_models_file.to_string_lossy().into_owned(),
    );
    env.insert(
        "CODEX_HOME".to_owned(),
        codex_home.to_string_lossy().into_owned(),
    );

    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: env,
        },
    );

    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 零历史会话下查询 harness_config_list：对齐 model/list 与本机配置，且自定义模型设为 default_model。
    let CommandResponse::HarnessConfigList(cfg_list) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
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
    assert_eq!(
        codex_cfg.capabilities.models,
        vec![custom_model, "gpt-5.4", "gpt-5.4-mini"]
    );
    assert_eq!(
        codex_cfg.capabilities.default_model.as_deref(),
        Some(custom_model)
    );

    // 2. 以 model: None 创建会话并执行首轮 prompt：不覆盖本机默认模型配置。
    let CommandResponse::SessionCreate(default_sess) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Default Follow".to_owned()),
            model: None,
            permission_mode: Some("workspace-write".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create default session")
    else {
        panic!("expected SessionCreate");
    };
    assert!(
        client
            .subscribe_cursor("sub-default", &default_sess.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: default_sess.session_id.clone(),
            text: "hello default".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("default prompt");
    wait_turn_end(&mut client, &default_sess.session_id).await;

    let wire_after_default = std::fs::read_to_string(&codex_log).expect("read codex log");
    assert!(
        wire_after_default.contains("\"model\":null,\"sandboxPolicy\"")
            && !wire_after_default.contains(custom_model),
        "默认沿用本机配置时 turn/start 不得显式覆盖 model：{wire_after_default}"
    );

    // 3. 显式传入自定义模型与其它候选模型创建会话均不被控制面误拒且正确透传。
    let CommandResponse::SessionCreate(custom_sess) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Explicit Custom".to_owned()),
            model: Some(custom_model.to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create explicit custom model session")
    else {
        panic!("expected SessionCreate");
    };
    let CommandResponse::SessionList(list_after_custom) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list sessions")
    else {
        panic!("expected SessionList");
    };
    let custom_row = list_after_custom
        .sessions
        .iter()
        .find(|s| s.session_id == custom_sess.session_id)
        .expect("custom session row");
    assert_eq!(custom_row.model.as_deref(), Some(custom_model));
    assert!(
        client
            .subscribe_cursor("sub-custom", &custom_sess.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: custom_sess.session_id.clone(),
            text: "hello custom".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("custom prompt");
    wait_turn_end(&mut client, &custom_sess.session_id).await;

    let wire_after_custom = std::fs::read_to_string(&codex_log).expect("read codex log");
    assert!(
        wire_after_custom
            .matches("\"model\":null,\"sandboxPolicy\"")
            .count()
            >= 2
            && !wire_after_custom.contains(&format!("\"model\":\"{custom_model}\"")),
        "传入等于本机默认模型的配置时应归一为零覆写：{wire_after_custom}"
    );

    // 3b. 显式传入非默认自定义模型时，控制面不做静态白名单拦截并真实透传下发给 Codex。
    let explicit_override_model = "custom/explicit-override-357";
    let CommandResponse::SessionCreate(explicit_sess) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Explicit Non-Default Custom".to_owned()),
            model: Some(explicit_override_model.to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create explicit non-default custom model session")
    else {
        panic!("expected SessionCreate");
    };
    let CommandResponse::SessionList(list_after_explicit) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list sessions")
    else {
        panic!("expected SessionList");
    };
    let explicit_row = list_after_explicit
        .sessions
        .iter()
        .find(|s| s.session_id == explicit_sess.session_id)
        .expect("explicit custom session row");
    assert_eq!(explicit_row.model.as_deref(), Some(explicit_override_model));
    assert!(
        client
            .subscribe_cursor("sub-explicit-custom", &explicit_sess.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: explicit_sess.session_id.clone(),
            text: "hello explicit custom".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("explicit custom prompt");
    wait_turn_end(&mut client, &explicit_sess.session_id).await;

    let wire_after_explicit = std::fs::read_to_string(&codex_log).expect("read codex log");
    assert!(
        wire_after_explicit.contains(&format!("\"model\":\"{explicit_override_model}\"")),
        "显式选择非默认自定义模型时必须正确下发给 Codex：{wire_after_explicit}"
    );

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);
    assert_dir_zero_secret_occurrences(&tmp.sub("data"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);

    // 4. model_list_unsupported 降级场景：list_harness_configs 安全降级为本机模型 + 默认基线且冷却期不反复拉起。
    let fallback_log = tmp.sub("codex-fallback.log");
    let mut fallback_reg = HarnessRegistryConfig::new();
    fallback_reg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_MODE".to_owned(),
                    "model_list_unsupported".to_owned(),
                ),
                (
                    "AURIGA_MOCK_CODEX_LOG".to_owned(),
                    fallback_log.to_string_lossy().into_owned(),
                ),
                (
                    "CODEX_HOME".to_owned(),
                    codex_home.to_string_lossy().into_owned(),
                ),
            ]),
        },
    );
    let fallback_adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        fallback_reg,
        Arc::new(LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
                "CODEX_HOME".to_owned(),
                codex_home.to_string_lossy().into_owned(),
            )])),
        )),
        WAIT,
    )
    .with_data_dir(&tmp.sub("data-fallback"));

    let items_first = fallback_adapter
        .list_harness_configs()
        .await
        .expect("list 1");
    let codex_first = items_first
        .iter()
        .find(|i| i.harness_id == "codex")
        .expect("codex item");
    assert_eq!(
        codex_first.capabilities.default_model.as_deref(),
        Some(custom_model)
    );
    assert_eq!(codex_first.capabilities.models, vec![custom_model]);
    let log_len_after_first = std::fs::read_to_string(&fallback_log)
        .unwrap_or_default()
        .len();

    let items_second = fallback_adapter
        .list_harness_configs()
        .await
        .expect("list 2");
    assert_eq!(items_second, items_first);
    let log_len_after_second = std::fs::read_to_string(&fallback_log)
        .unwrap_or_default()
        .len();
    assert_eq!(
        log_len_after_second, log_len_after_first,
        "失败冷却期内再次 list_harness_configs 不得反复拉起探测"
    );
    fallback_adapter.shutdown().await;
}

#[tokio::test]
async fn issue_355_integrated_session_create_flow_across_dir_browse_codex_permission_and_errors() {
    let tmp = TempTestDir::new("issue-355-integrated");
    let projects_dir = tmp.sub("projects");
    let alpha_dir = projects_dir.join("alpha");
    std::fs::create_dir_all(alpha_dir.join(".git")).expect("create alpha git dir");

    // 准备隔离 CODEX_HOME 配置（仅读取非敏感 model 字段，验证脱敏隔离）。
    let codex_home = tmp.sub("codex-home");
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    let custom_local_model = "custom-local/codex-355";
    let decoy_toml_secret = "sk-decoy-toml-355-must-never-leak";
    std::fs::write(
        codex_home.join("config.toml"),
        format!(
            "model = \"{custom_local_model}\"\n[model_providers.custom]\napi_key = \"{decoy_toml_secret}\"\n"
        ),
    )
    .expect("write codex config.toml");

    let codex_log = tmp.sub("codex-355.log");
    let codex_models_file = tmp.sub("codex-models-355.json");
    std::fs::write(
        &codex_models_file,
        serde_json::json!([
            { "id": "gpt-5.4", "model": "gpt-5.4", "isDefault": true },
            { "id": "gpt-5.4-mini", "model": "gpt-5.4-mini", "isDefault": false }
        ])
        .to_string(),
    )
    .expect("write codex models");

    let mut codex_spec = mock_codex_spec("b03_caps", &codex_log, Some(&codex_models_file), true);
    codex_spec.env_overrides.insert(
        "CODEX_HOME".to_owned(),
        codex_home.to_string_lossy().into_owned(),
    );

    let mut reg = HarnessRegistryConfig::new();
    reg.register("codex", codex_spec);

    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. #356 受控目录浏览：列出 projects 目录并识别 alpha 的 .git 标记，同时验证 RemoteNotifier 越权拒绝。
    let CommandResponse::HostListDirectories(listed_dirs) = owner
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams {
                path: Some(projects_dir.to_string_lossy().into_owned()),
            },
        ))
        .await
        .expect("host_list_directories must succeed for local_owner")
    else {
        panic!("expected HostListDirectories");
    };
    let alpha_entry = listed_dirs
        .entries
        .iter()
        .find(|entry| entry.name == "alpha")
        .expect("alpha directory must be listed");
    assert!(
        alpha_entry.is_git_repo,
        "alpha/.git must set is_git_repo=true"
    );
    let alpha_canonical_path = alpha_entry.path.clone();

    let trust = host.trust_gate();
    let local_grant = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit local admin");
    let admin = local_grant.admin_token().expect("admin token");
    trust
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: "dev-notif-355".to_owned(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: 355,
                },
                public_key: vec![9, 8, 7, 6],
            },
        )
        .expect("approve notifier");
    let notifier_grant = trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &DeviceAssertion {
                device_id: "dev-notif-355".to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("admit remote notifier");
    let mut notifier = InProcessProtocolClient::connect_pre_authorized(
        &host,
        notifier_grant,
        ClientKind::RemoteNotifierRelay,
        AccessScope::RemoteNotifier,
    )
    .await;
    let notifier_err = notifier
        .send_command(CommandPayload::HostListDirectories(
            HostListDirectoriesParams { path: None },
        ))
        .await
        .expect_err("RemoteNotifier must be rejected on host_list_directories");
    assert_eq!(notifier_err.0, ContractErrorCategory::Unauthorized);
    drop(notifier);

    // 2. #356 + #359 `~` 路径不存在细分错误（不触碰真实主目录）。
    let missing_tilde_err = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: format!(
                "~/auriga-issue355-definitely-missing-{}",
                std::process::id()
            ),
            harness_id: "codex".to_owned(),
            title: Some("Missing Path".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect_err("missing tilde directory must fail");
    assert_eq!(missing_tilde_err.0, ContractErrorCategory::InvalidRequest);
    assert!(
        missing_tilde_err.1.contains("目标工作区目录不存在"),
        "expected detailed missing directory error, got: {}",
        missing_tilde_err.1
    );

    // 3. #357 Codex 模型列表与本机配置自动对齐。
    let CommandResponse::HarnessConfigList(cfg_list) = owner
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("list harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_cfg = cfg_list
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item");
    assert_eq!(
        codex_cfg.capabilities.default_model.as_deref(),
        Some(custom_local_model)
    );
    assert!(
        codex_cfg
            .capabilities
            .models
            .iter()
            .any(|m| m == custom_local_model)
            && codex_cfg.capabilities.models.iter().any(|m| m == "gpt-5.4"),
        "codex models must merge local config and model/list: {:?}",
        codex_cfg.capabilities.models
    );

    // 4. #358 按驱动独立配置默认权限模式与非法档位拦截。
    let CommandResponse::HarnessConfigUpdate(updated_perm) = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("read-only".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("update codex default_permission_mode")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(
        updated_perm.default_permission_mode.as_deref(),
        Some("read-only")
    );

    let CommandResponse::HarnessConfigList(cfg_after_perm) = owner
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("re-list harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_after_perm = cfg_after_perm
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item after perm update");
    assert_eq!(
        codex_after_perm.default_permission_mode.as_deref(),
        Some("read-only")
    );

    let invalid_perm_err = owner
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("invalid-mode-355".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect_err("invalid default_permission_mode must be rejected");
    assert_eq!(invalid_perm_err.0, ContractErrorCategory::InvalidRequest);

    // 5. 四项闭环：目录浏览选出路径 + model=None 跟随本机默认 + 独立权限 read-only 创建成功，且越界模型返回细分错误。
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: alpha_canonical_path.clone(),
            harness_id: "codex".to_owned(),
            title: Some("Issue 355 Integrated".to_owned()),
            model: None,
            permission_mode: Some("read-only".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect("create integrated session")
    else {
        panic!("expected SessionCreate");
    };

    let CommandResponse::SessionList(sessions_after) = owner
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list sessions")
    else {
        panic!("expected SessionList");
    };
    let created_row = sessions_after
        .sessions
        .iter()
        .find(|s| s.session_id == created.session_id)
        .expect("created session row");
    assert_eq!(created_row.permission_mode.as_deref(), Some("read-only"));

    assert!(
        owner
            .subscribe_cursor("sub-355", &created.session_id, None)
            .await
            .is_none()
    );
    owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "hello integrated".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("send prompt");
    wait_turn_end(&mut owner, &created.session_id).await;

    let wire_log = std::fs::read_to_string(&codex_log).expect("read codex log");
    assert!(
        wire_log.contains("\"model\":null,\"sandboxPolicy\"")
            && !wire_log.contains(custom_local_model),
        "model: None must preserve local Codex config without overriding wire model: {wire_log}"
    );

    let invalid_model_err = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: alpha_canonical_path,
            harness_id: "codex".to_owned(),
            title: Some("Invalid Control Char Model".to_owned()),
            model: Some("bad\nmodel-355".to_owned()),
            permission_mode: Some("read-only".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }))
        .await
        .expect_err("control char model must fail");
    assert_eq!(invalid_model_err.0, ContractErrorCategory::InvalidRequest);
    assert!(
        invalid_model_err.1.contains("非法控制字符"),
        "expected detailed invalid control char model error, got: {}",
        invalid_model_err.1
    );

    drop(owner);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);
    assert_dir_zero_secret_occurrences(&tmp.sub("data"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);
}

#[tokio::test]
async fn issue_389_codex_local_config_sandbox_mode_and_native_permission_alignment() {
    let tmp = TempTestDir::new("issue-389-sandbox");
    let _log_guard = install_test_logger(&tmp);
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");

    let codex_home = tmp.sub("codex-home");
    std::fs::create_dir_all(&codex_home).expect("create codex home");
    let decoy_toml_secret = "sk-decoy-toml-389-must-never-leak";
    std::fs::write(
        codex_home.join("config.toml"),
        format!(
            "sandbox_mode = \"read-only\"\n[model_providers.custom]\napi_key = \"{decoy_toml_secret}\"\n"
        ),
    )
    .expect("write top-level sandbox_mode config");

    let codex_log = tmp.sub("codex-389.log");
    let mut codex_spec = mock_codex_spec("b03_caps", &codex_log, None, true);
    codex_spec.env_overrides.insert(
        "CODEX_HOME".to_owned(),
        codex_home.to_string_lossy().into_owned(),
    );

    let mut reg = HarnessRegistryConfig::new();
    reg.register("codex", codex_spec);

    let mut host_cfg = build_host_config(&tmp, reg.clone());
    host_cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "CODEX_HOME".to_owned(),
            codex_home.to_string_lossy().into_owned(),
        )])),
    )));
    let host = HeadlessHost::start_with_device_verifier(host_cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 顶层 sandbox_mode = "read-only" 对齐 capabilities.default_permission_mode 与原生标识。
    let CommandResponse::HarnessConfigList(cfg_top) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("list harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_top = cfg_top
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex item");
    assert_eq!(
        codex_top
            .capabilities
            .permission_modes
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("read-only", "read-only"),
            ("workspace-write", "workspace-write"),
            ("danger-full-access", "danger-full-access"),
        ]
    );
    assert_eq!(
        codex_top.capabilities.default_permission_mode.as_deref(),
        Some("read-only")
    );

    // 2. session_create(permission_mode: None) 不覆写，启动后 initial_permission_mode 与 turn/start 不强写 approvalPolicy/sandboxPolicy。
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Codex Local Sandbox".to_owned()),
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
    assert!(
        client
            .subscribe_cursor("sub-389", &created.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "turn-default".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("prompt default");
    wait_turn_end(&mut client, &created.session_id).await;

    let CommandResponse::SessionList(list_after_open) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("list sessions")
    else {
        panic!("expected SessionList");
    };
    let opened_row = list_after_open
        .sessions
        .iter()
        .find(|s| s.session_id == created.session_id)
        .expect("session row");
    assert_eq!(opened_row.permission_mode.as_deref(), Some("read-only"));

    // 显式切换为 read-only 后下发 sandboxPolicy: {"type":"readOnly"} 且仍不覆写 approvalPolicy。
    client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: created.session_id.clone(),
                model: None,
                permission_mode: Some("read-only".to_owned()),
            },
        ))
        .await
        .expect("set read-only");
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "turn-explicit".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
        }))
        .await
        .expect("prompt explicit");
    wait_turn_end(&mut client, &created.session_id).await;

    let wire = std::fs::read_to_string(&codex_log).expect("read codex wire");
    let turn_obs: Vec<Value> = wire
        .lines()
        .filter_map(|line| line.strip_prefix("OBSERVED_TURN_CONFIG="))
        .filter_map(|json_str| serde_json::from_str::<Value>(json_str).ok())
        .collect();
    assert_eq!(turn_obs.len(), 2, "expected 2 turns: {wire}");
    assert!(turn_obs[0]["approvalPolicy"].is_null());
    assert!(turn_obs[0]["sandboxPolicy"].is_null());
    assert!(turn_obs[1]["approvalPolicy"].is_null());
    assert_eq!(turn_obs[1]["sandboxPolicy"]["type"], "readOnly");

    // 3. 活动 profile 覆盖 sandbox_mode = "danger-full-access"，以及非法值安全回退 "workspace-write"。
    std::fs::write(
        codex_home.join("config.toml"),
        "profile = \"work\"\nsandbox_mode = \"read-only\"\n[profiles.work]\nsandbox_mode = \"danger-full-access\"\n",
    )
    .expect("write profile sandbox_mode config");
    let CommandResponse::HarnessConfigList(cfg_profile) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("list profile harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_profile = cfg_profile
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex profile item");
    assert_eq!(
        codex_profile
            .capabilities
            .default_permission_mode
            .as_deref(),
        Some("danger-full-access")
    );

    std::fs::write(
        codex_home.join("config.toml"),
        "sandbox_mode = \"unknown-mode\"\n",
    )
    .expect("write invalid sandbox_mode config");
    let CommandResponse::HarnessConfigList(cfg_invalid) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_contract::EmptyCommandParams {},
        ))
        .await
        .expect("list invalid fallback harness configs")
    else {
        panic!("expected HarnessConfigList");
    };
    let codex_invalid = cfg_invalid
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex invalid item");
    assert_eq!(
        codex_invalid
            .capabilities
            .default_permission_mode
            .as_deref(),
        Some("workspace-write")
    );

    drop(client);
    host.shutdown().await;
    assert_dir_zero_secret_occurrences(&tmp.sub("logs"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);
    assert_dir_zero_secret_occurrences(&tmp.sub("data"), &[DECOY_OPENAI_KEY, decoy_toml_secret]);
}
