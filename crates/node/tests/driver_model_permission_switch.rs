//! 跨驱动模型与权限模式能力上报、运行时动态切换及真实 CLI L6 探针测试（`B-03`）。
//!
//! 覆盖：`ACP-042`、`ACP-043`、`SESS-026`（宿主 `HeadlessHost` + `SessionsSummary` 端到端）以及 `ACP-044`（`#[ignore]` L6）。
#![allow(clippy::too_many_lines)]

#[path = "support/extension_traffic.rs"]
mod extension_traffic;
#[path = "support/local_pump.rs"]
mod local_pump;
#[path = "driver_model_permission_switch/native_receipts.rs"]
mod native_receipts;
#[path = "driver_model_permission_switch/receipts.rs"]
mod receipts;
mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use auriga_harness_protocol::{
    AcpDiscoveredSessionConfig, AcpLaunchConfig, CodexAppServerLaunchConfig,
    CodexServerNotification, ModelListParams, ThreadStartParams, TurnStartParams, connect_acp,
    connect_codex_app_server,
};
use auriga_node::test_support::harness::{
    HarnessLaunchSpec, HarnessPort, SessionConfigApplyError, SessionOptionPatch, TurnPromptOptions,
};
use auriga_node::test_support::harness_adapter::drivers::codex::resolve_codex_native_command;
use auriga_node::test_support::harness_adapter::{
    HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::login_env::LoginEnvProvider;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_node::test_support::{LocalPeerEvidence, PairedDevice, PairedDeviceKind};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_protocol::{
    AccessScope, ClientKind, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, DriverTrackWire, HarnessCapabilities, HarnessConfigUpdateParams, HelloFrame,
    HostListDirectoriesParams, ServerFrame, SessionConfigUpdateParams, SessionCreateParams,
    SessionListParams, SessionPromptParams, TimelineDelta, WatchState, WatchTopic,
};
use serde_json::Value;
use support::process_identity::{self, Launch, Snapshot};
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
        ..HarnessCommandSpec::default()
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
        ..HarnessCommandSpec::default()
    }
}

fn build_host_config(tmp: &TempTestDir, registry: HarnessRegistryConfig) -> HeadlessHostConfig {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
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

// 只检查本例隔离日志。断言失败也不输出路径、正文、标记或配置。
fn check_receipt_logs(tmp: &TempTestDir, forbidden: &[&str]) {
    let mut control = false;
    let mut files = vec![tmp.sub("logs")];
    while let Some(dir) = files.pop() {
        for entry in std::fs::read_dir(dir).expect("log directory") {
            let path = entry.expect("log entry").path();
            if path.is_dir() {
                files.push(path);
                continue;
            }
            let data = std::fs::read(path).expect("log file");
            let raw = String::from_utf8_lossy(&data);
            control |= raw.contains("receipt log control");
            assert!(
                !forbidden.iter().any(|s| raw.contains(s)),
                "receipt log exposure"
            );
        }
    }
    assert!(control, "log probe absent");
}

fn is_turn_terminal(delta: &TimelineDelta) -> bool {
    delta.subagent_session_id.is_none()
        && (delta.item_key.ends_with(":turn_end") || delta.item_key.ends_with(":error"))
}

async fn wait_turn_end(client: &mut InProcessProtocolClient, session_id: &str) -> TimelineDelta {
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
            return d.delta;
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
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");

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
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data-fallback"))
    .expect("valid config");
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
            session_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("codex cold SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    let upd1 = client.read_summary(&upd1.session_id).await;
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("codex hot SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    let upd2 = client.read_summary(&upd2.session_id).await;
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            auriga_protocol::EmptyCommandParams {},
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("agy hot SessionConfigUpdate")
    else {
        panic!("expected SessionConfigUpdate");
    };
    let agy_upd = client.read_summary(&agy_upd.session_id).await;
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("pi model switch")
    else {
        panic!("expected SessionConfigUpdate");
    };
    let pi_ok = client.read_summary(&pi_ok.session_id).await;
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
        .args(&resolved.fixed_prefix_args)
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
    proc_spec.args = resolved.effective_args();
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
            sandbox_policy: Some(auriga_harness_protocol::CodexSandboxPolicy::ReadOnly),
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
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");
    let runtime_configs = adapter
        .snapshot_runtime_configs()
        .await
        .expect("runtime configs");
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
    let reg = HarnessRegistryConfig::from_env().expect("driver catalog");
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
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");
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
    let reg = HarnessRegistryConfig::from_env().expect("driver catalog");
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
    let probe_args = args.clone();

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
    let discovered = conn.negotiated_info();
    let expected_resume = discovered.supports_resume_session || discovered.supports_load_session;
    drop(conn);
    let adapter = HostHarnessAdapter::with_env_provider_and_timeout(
        ManagedProcessRegistry::new(),
        reg,
        Arc::new(LoginEnvProvider::ready(login_env)),
        Duration::from_secs(15),
    )
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");
    let audit = harness_audit::Audit::default();
    audit.attach(adapter.process_registry());
    audit.begin(probe_args, false);
    adapter
        .probe_single_acp_handshake_for_doctor("pi")
        .await
        .expect("production pi handshake");
    let caps = adapter.capabilities("pi").await;
    assert!(audit.finish(false), "ACP-107 pi");
    assert_eq!(caps.supports_native_resume, expected_resume);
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
            ..HarnessCommandSpec::default()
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
            auriga_protocol::EmptyCommandParams {},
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            ..HarnessCommandSpec::default()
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
    .expect("driver catalog")
    .with_data_dir(&tmp.sub("data-fallback"))
    .expect("valid config");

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
            session_options: std::collections::BTreeMap::new(),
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
            auriga_protocol::EmptyCommandParams {},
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
            auriga_protocol::EmptyCommandParams {},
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            session_options: std::collections::BTreeMap::new(),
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
            auriga_protocol::EmptyCommandParams {},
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
            session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
                session_options: std::collections::BTreeMap::new(),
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
            turn_options: std::collections::BTreeMap::new(),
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
            auriga_protocol::EmptyCommandParams {},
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
            auriga_protocol::EmptyCommandParams {},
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

#[derive(Debug, Clone)]
struct ProbeLogEntry {
    event: String,
    pid: u32,
    created: Option<u64>,
    arg_count: Option<u64>,
    cwd: Option<String>,
    method: Option<String>,
    params: Value,
}

impl ProbeLogEntry {
    fn launch(&self) -> Launch {
        assert_eq!(self.event, "spawn");
        Launch::new(self.pid, self.created)
    }
}

fn read_probe_log(path: &Path) -> Vec<ProbeLogEntry> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|val| ProbeLogEntry {
            event: val["event"].as_str().unwrap_or_default().to_owned(),
            pid: u32::try_from(val["pid"].as_u64().unwrap_or(0)).unwrap_or(0),
            created: val["created"].as_u64(),
            arg_count: val["argCount"].as_u64(),
            cwd: val["cwd"].as_str().map(str::to_owned),
            method: val["method"].as_str().map(str::to_owned),
            params: val["params"].clone(),
        })
        .collect()
}

fn build_probe_acp_spec(
    probe_log: &Path,
    profile: Option<&str>,
    caps_in_init: bool,
    delay_ms: Option<u64>,
    init_fail: Option<&str>,
    dynamic_models_file: Option<&Path>,
) -> HarnessCommandSpec {
    let mut env = BTreeMap::new();
    env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    env.insert(
        "AURIGA_MOCK_ACP_PROBE_LOG".to_owned(),
        probe_log.to_string_lossy().into_owned(),
    );
    if let Some(p) = profile {
        env.insert("AURIGA_MOCK_ACP_B03_PROFILE".to_owned(), p.to_owned());
    }
    if caps_in_init {
        env.insert("AURIGA_MOCK_ACP_CAPS_IN_INIT".to_owned(), "1".to_owned());
    }
    if let Some(ms) = delay_ms {
        env.insert("AURIGA_MOCK_ACP_INIT_DELAY_MS".to_owned(), ms.to_string());
    }
    if let Some(fail) = init_fail {
        env.insert("AURIGA_MOCK_ACP_INIT_FAIL".to_owned(), fail.to_owned());
    }
    if let Some(mf) = dynamic_models_file {
        env.insert(
            "AURIGA_MOCK_ACP_DYNAMIC_MODELS_FILE".to_owned(),
            mf.to_string_lossy().into_owned(),
        );
    }
    HarnessCommandSpec {
        program: find_mock_acp_exe(),
        args: Vec::new(),
        env_overrides: env,
        ..HarnessCommandSpec::default()
    }
}

fn assert_no_managed_or_recorded_pids_alive(host: &HeadlessHost, launches: &[Launch], stage: &str) {
    let (leaked_managed, leaked_recorded) = process_residuals(host, launches);
    assert!(
        leaked_managed.is_empty(),
        "{stage}: OS 进程表仍残留受管进程：{leaked_managed:?}"
    );
    assert!(
        leaked_recorded.is_empty(),
        "{stage}: 探测子进程尚未退出：{leaked_recorded:?}"
    );
    process_identity::report(stage, launches);
}

fn process_residuals(host: &HeadlessHost, launches: &[Launch]) -> (Vec<u32>, Vec<u32>) {
    let live = Snapshot::read(launches).expect("enumerate OS processes");
    let managed = live
        .pids()
        .filter(|&pid| host.process_registry().is_pid_managed(pid))
        .collect();
    (managed, live.remaining(launches))
}

#[tokio::test]
async fn dbnd_011_probe_checks_process_identity() {
    process_identity::assert_identity_controls();
    let tmp = TempTestDir::new("dbnd-011-probe");
    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, HarnessRegistryConfig::new()),
        Box::new(AcceptMatchingTestJws),
    )
    .unwrap();
    host.shutdown().await;
    let prior = Launch::new(std::process::id(), Some(1));
    assert_no_managed_or_recorded_pids_alive(&host, &[prior], "DBND-011 prior identity");
}

fn write_preseeded_harness_config(data_dir: &Path, json: &Value) {
    std::fs::create_dir_all(data_dir).expect("create data_dir");
    std::fs::write(
        data_dir.join("harness-config.json"),
        serde_json::to_string_pretty(json).expect("serialize harness-config"),
    )
    .expect("write harness-config.json");
}

async fn wait_sessions_summary_with_caps(
    client: &mut InProcessProtocolClient,
    session_id: &str,
    expected_model: Option<&str>,
    expected_mode: Option<&str>,
    min_model_count: usize,
    min_permission_mode_count: usize,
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
            && row.capabilities.models.len() >= min_model_count
            && row.capabilities.permission_modes.len() >= min_permission_mode_count
        {
            return;
        }
    }
    panic!(
        "timed out waiting for SessionsSummary({session_id}) -> model={expected_model:?}, mode={expected_mode:?}, min_model_count={min_model_count}, min_permission_mode_count={min_permission_mode_count}"
    );
}

#[tokio::test]
async fn acp_057_standard_acp_ondemand_singleflight_probe_cooldown_and_zero_override() {
    use auriga_platform::paths::canonicalize_workspace_path;
    use auriga_protocol::{EmptyCommandParams, HarnessReloadEnvParams};

    let tmp = TempTestDir::new("acp-057");
    let _log_guard = install_test_logger(&tmp);
    let data_dir = tmp.sub("data");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");

    let agy_probe_log = tmp.sub("agy-probe.jsonl");
    let pi_disabled_log = tmp.sub("pi-disabled-probe.jsonl");
    let agy_fail_log = tmp.sub("agy-fail-probe.jsonl");
    let agy_timeout_log = tmp.sub("agy-timeout-probe.jsonl");
    let agy_models_file = tmp.sub("agy-init-models.json");

    std::fs::write(
        &agy_models_file,
        serde_json::json!({
            "models": {
                "currentModelId": "gemini-3.1-pro",
                "availableModels": [
                    { "modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                    { "modelId": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" }
                ]
            },
            "modes": {
                "currentModeId": "edit",
                "availableModes": [
                    { "id": "plan", "name": "Plan Mode" },
                    { "id": "edit", "name": "Edit Mode" },
                    { "id": "bypass-all", "name": "Bypass All" }
                ]
            }
        })
        .to_string(),
    )
    .expect("write agy dynamic models");

    // 预置启用驱动（agy）、停用驱动（pi-disabled）与缺失二进制驱动（missing-acp）。
    write_preseeded_harness_config(
        &data_dir,
        &serde_json::json!({
            "version": 1,
            "entries": {
                "agy": { "enabled": true },
                "pi": { "enabled": false },
                "missing-acp": {
                    "enabled": true,
                    "customProgram": tmp.sub("nonexistent-acp-bin").to_string_lossy()
                },
                "agy-fail": { "enabled": true },
                "agy-timeout": { "enabled": true }
            }
        }),
    );

    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "agy",
        build_probe_acp_spec(
            &agy_probe_log,
            None,
            false,
            Some(120),
            None,
            Some(&agy_models_file),
        ),
    );
    reg.register(
        "pi",
        build_probe_acp_spec(&pi_disabled_log, Some("pi"), true, None, None, None),
    );
    reg.register(
        "agy-fail",
        build_probe_acp_spec(&agy_fail_log, None, false, None, Some("rpc_error"), None),
    );
    reg.register(
        "agy-timeout",
        build_probe_acp_spec(&agy_timeout_log, None, false, Some(6000), None, None),
    );

    let mut cfg = build_host_config(&tmp, reg);
    // 单次探测超时受限于 min(request_timeout, 5s)，设为 2s 为慢平台子进程启动留足裕度，同时使 6000ms 桩稳定超时。
    cfg.harness_request_timeout = Duration::from_secs(2);
    let host = HeadlessHost::start_with_device_verifier(cfg, Box::new(AcceptMatchingTestJws))
        .expect("start HeadlessHost");

    // === 1. 按需单飞并发探测、受控中立空目录与进程归零 ===
    let mut client1 = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut client2 = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut client3 = InProcessProtocolClient::connect_local_owner(&host).await;

    let (res1, res2, res3) = tokio::join!(
        client1.send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {})),
        client2.send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {})),
        client3.send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {})),
    );
    let CommandResponse::HarnessConfigList(list1) = res1.expect("list1") else {
        panic!("expected HarnessConfigList 1");
    };
    let CommandResponse::HarnessConfigList(list2) = res2.expect("list2") else {
        panic!("expected HarnessConfigList 2");
    };
    let CommandResponse::HarnessConfigList(list3) = res3.expect("list3") else {
        panic!("expected HarnessConfigList 3");
    };

    for list in [&list1, &list2, &list3] {
        let agy_item = list
            .harnesses
            .iter()
            .find(|h| h.harness_id == "agy")
            .expect("agy item");
        assert_eq!(
            agy_item.capabilities.driver_track,
            DriverTrackWire::StandardAcp
        );
        assert!(!agy_item.capabilities.supports_effort);
        assert!(agy_item.capabilities.supported_efforts.is_empty());
        assert_eq!(
            agy_item.capabilities.models,
            vec!["gemini-3.1-pro", "gemini-3.1-flash"]
        );
        assert_eq!(
            agy_item.capabilities.default_model.as_deref(),
            Some("gemini-3.1-pro")
        );
        assert_eq!(
            agy_item.capabilities.default_permission_mode.as_deref(),
            Some("edit")
        );
        assert_eq!(agy_item.capabilities.permission_modes.len(), 3);
    }

    assert!(
        !pi_disabled_log.exists(),
        "停用驱动 pi 在列表刷新时严禁拉起子进程"
    );

    let agy_events_1 = read_probe_log(&agy_probe_log);
    let spawns_1: Vec<&ProbeLogEntry> =
        agy_events_1.iter().filter(|e| e.event == "spawn").collect();
    assert_eq!(
        spawns_1.len(),
        1,
        "并发 3 次 HarnessConfigList 必须 Singleflight 合并为严格 1 次拉起：{agy_events_1:?}"
    );
    let expected_probe_cwd =
        canonicalize_workspace_path(&data_dir.join("runtime").join("acp-probe-cwd"))
            .expect("expected probe cwd")
            .to_string_lossy()
            .into_owned();
    assert_eq!(
        spawns_1[0].cwd.as_deref(),
        Some(expected_probe_cwd.as_str()),
        "探针 cwd 必须精确绑定宿主机 <data_dir>/runtime/acp-probe-cwd"
    );
    let rpcs_1: Vec<&str> = agy_events_1
        .iter()
        .filter(|e| e.event == "rpc")
        .filter_map(|e| e.method.as_deref())
        .collect();
    assert_eq!(rpcs_1, vec!["initialize"], "探测阶段严禁调用 session/new");
    let mut pids_1: Vec<_> = spawns_1.iter().map(|e| e.launch()).collect();

    let fail_spawns_1 = read_probe_log(&agy_fail_log)
        .iter()
        .filter(|e| e.event == "spawn")
        .count();
    assert_eq!(
        fail_spawns_1, 1,
        "agy-fail 并发列表刷新也必须单飞合并为 1 次"
    );
    let timeout_spawns_1 = read_probe_log(&agy_timeout_log)
        .iter()
        .filter(|e| e.event == "spawn")
        .count();
    assert_eq!(
        timeout_spawns_1, 1,
        "agy-timeout 并发列表刷新也必须单飞合并为 1 次"
    );
    for path in [&agy_timeout_log, &agy_fail_log] {
        pids_1.extend(
            read_probe_log(path)
                .into_iter()
                .filter(|e| e.event == "spawn")
                .map(|e| e.launch()),
        );
    }
    assert_no_managed_or_recorded_pids_alive(&host, &pids_1, "单飞与超时探测回收后");

    // === 2. 命中缓存与非白名单字段变更零重探 ===
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list cache hit");
    let CommandResponse::HarnessConfigUpdate(updated_non_wl) = client1
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: Some("edit".to_owned()),
                display_name: Some("Agy Display Updated".to_owned()),
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("update non-whitelist fields")
    else {
        panic!("expected HarnessConfigUpdate");
    };
    assert_eq!(
        updated_non_wl.display_name.as_deref(),
        Some("Agy Display Updated")
    );
    assert_eq!(
        updated_non_wl.default_permission_mode.as_deref(),
        Some("edit")
    );
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after non-whitelist update");
    let agy_spawns_after_non_wl = read_probe_log(&agy_probe_log)
        .iter()
        .filter(|e| e.event == "spawn")
        .count();
    assert_eq!(
        agy_spawns_after_non_wl, 1,
        "缓存命中及仅改 displayName/defaultPermissionMode 后必须保持 0 新增拉起"
    );

    // === 3. 失败/超时冷却窗、冷却过期重探与白名单换代失效 ===
    // 3a. 冷却期内连续刷新，agy-fail 与 agy-timeout 均保持 0 新增拉起。
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list within cooldown");
    assert_eq!(
        read_probe_log(&agy_fail_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        1,
        "失败冷却期内不得重复拉起 agy-fail"
    );
    assert_eq!(
        read_probe_log(&agy_timeout_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        1,
        "超时冷却期内不得重复拉起 agy-timeout"
    );

    // 3b. 缩时冷却至 200ms 并等待越过冷却窗后刷新，验证恢复重探。
    host.harness_adapter()
        .set_acp_capability_probe_failure_cooldown(Duration::from_millis(200));
    tokio::time::sleep(Duration::from_millis(250)).await;
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after cooldown expiry");
    // 立即恢复长冷却，保证后续 3c/3d 白名单换代校验期间严格处于冷却期内。
    host.harness_adapter()
        .set_acp_capability_probe_failure_cooldown(Duration::from_secs(30));
    assert_eq!(
        read_probe_log(&agy_fail_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        2,
        "冷却过期后 agy-fail 应重新发起探测"
    );
    assert_eq!(
        read_probe_log(&agy_timeout_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        2,
        "冷却过期后 agy-timeout 应重新发起探测"
    );

    // 3c. 仍在冷却期内，通过 customArgs 修改触发白名单换代失效，立即重新探测。
    let _ = client1
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy-fail".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: Some(vec!["acp".to_owned(), "--tag=v2".to_owned()]),
                source: None,
            },
        ))
        .await
        .expect("update custom_args for agy-fail");
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list immediately after customArgs bump");
    assert_eq!(
        read_probe_log(&agy_fail_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        3,
        "修改 customArgs 必须立即驱逐失败冷却并在下次刷新重探"
    );

    // 3d. 仍在冷却期内，对照停用再启用触发换代失效，立即重新探测。
    let _ = client1
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy-fail".to_owned(),
                enabled: false,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("disable agy-fail");
    let _ = client1
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy-fail".to_owned(),
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("re-enable agy-fail");
    let _ = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list immediately after disable/enable");
    assert_eq!(
        read_probe_log(&agy_fail_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        4,
        "停用再启用必须清除冷却并在下次刷新重探"
    );

    // 3e. 更新 agy 动态模型文件，分别通过 customProgram 修改与 harness_reload_env 验证换代重探拿到最新能力。
    std::fs::write(
        &agy_models_file,
        serde_json::json!({
            "models": {
                "currentModelId": "gemini-3.1-ultra",
                "availableModels": [
                    { "modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                    { "modelId": "gemini-3.1-ultra", "name": "Gemini 3.1 Ultra" }
                ]
            },
            "modes": {
                "currentModeId": "edit",
                "availableModes": [
                    { "id": "plan", "name": "Plan Mode" },
                    { "id": "edit", "name": "Edit Mode" }
                ]
            }
        })
        .to_string(),
    )
    .expect("update agy dynamic models v2");

    let _ = client1
        .send_command(CommandPayload::HarnessConfigUpdate(
            HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(find_mock_acp_exe().to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            },
        ))
        .await
        .expect("update agy customProgram");
    let CommandResponse::HarnessConfigList(list_after_prog) = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after customProgram")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_after_prog = list_after_prog
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy after customProgram");
    assert_eq!(
        agy_after_prog.capabilities.models,
        vec!["gemini-3.1-pro", "gemini-3.1-ultra"]
    );
    assert_eq!(
        agy_after_prog.capabilities.default_model.as_deref(),
        Some("gemini-3.1-ultra")
    );

    // 再更新模型文件并通过 harness_reload_env 换代，验证重探拿到 v3 模型列表。
    std::fs::write(
        &agy_models_file,
        serde_json::json!({
            "models": {
                "currentModelId": "gemini-3.1-pro",
                "availableModels": [
                    { "modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                    { "modelId": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" },
                    { "modelId": "gemini-3.1-ultra", "name": "Gemini 3.1 Ultra" }
                ]
            },
            "modes": {
                "currentModeId": "edit",
                "availableModes": [
                    { "id": "plan", "name": "Plan Mode" },
                    { "id": "edit", "name": "Edit Mode" },
                    { "id": "bypass-all", "name": "Bypass All" }
                ]
            }
        })
        .to_string(),
    )
    .expect("update agy dynamic models v3");
    let CommandResponse::HarnessReloadEnv(reloaded) = client1
        .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
            harness_id: Some("agy".to_owned()),
        }))
        .await
        .expect("reload_env agy")
    else {
        panic!("expected HarnessReloadEnv");
    };
    assert!(reloaded.reloaded_harness_ids.iter().any(|id| id == "agy"));
    let CommandResponse::HarnessConfigList(list_after_reload) = client1
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after reload_env")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_after_reload = list_after_reload
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy after reload_env");
    assert_eq!(
        agy_after_reload.capabilities.models,
        vec!["gemini-3.1-pro", "gemini-3.1-flash", "gemini-3.1-ultra"]
    );
    assert_eq!(
        agy_after_reload.capabilities.default_model.as_deref(),
        Some("gemini-3.1-pro")
    );

    // === 5. 默认配置建会话零覆写线缆断言 ===
    let spawn_count_before_create = read_probe_log(&agy_probe_log)
        .iter()
        .filter(|e| e.event == "spawn")
        .count();

    // 5a. 使用 (model: None, permission_mode: None) 建会话并发送首轮消息。
    let CommandResponse::SessionCreate(created_none) = client1
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-057 Default None".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create default none session")
    else {
        panic!("expected SessionCreate");
    };
    assert_eq!(
        read_probe_log(&agy_probe_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        spawn_count_before_create,
        "session_create 必须保持零子进程"
    );
    assert!(
        client1
            .subscribe_cursor("sub-057-none", &created_none.session_id, None)
            .await
            .is_none()
    );
    client1
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created_none.session_id.clone(),
            text: "turn-default-none".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt default none");
    wait_turn_end(&mut client1, &created_none.session_id).await;

    // 5b. 传入探测到的相同默认值建会话并发送首轮消息。
    let CommandResponse::SessionCreate(created_same) = client1
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-057 Same Default".to_owned()),
            model: Some("gemini-3.1-pro".to_owned()),
            permission_mode: Some("edit".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create same default session")
    else {
        panic!("expected SessionCreate");
    };
    assert!(
        client1
            .subscribe_cursor("sub-057-same", &created_same.session_id, None)
            .await
            .is_none()
    );
    client1
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created_same.session_id.clone(),
            text: "turn-same-default".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt same default");
    wait_turn_end(&mut client1, &created_same.session_id).await;

    let agy_all_events = read_probe_log(&agy_probe_log);
    let set_model_count = agy_all_events
        .iter()
        .filter(|e| e.event == "rpc" && e.method.as_deref() == Some("session/set_model"))
        .count();
    let set_mode_count = agy_all_events
        .iter()
        .filter(|e| e.event == "rpc" && e.method.as_deref() == Some("session/set_mode"))
        .count();
    assert_eq!(
        set_model_count, 0,
        "以 None 或探测默认模型建会话发送首轮时严禁下发 session/set_model：{agy_all_events:?}"
    );
    assert_eq!(
        set_mode_count, 0,
        "以 None 或探测默认权限模式建会话发送首轮时严禁下发 session/set_mode：{agy_all_events:?}"
    );

    drop(client1);
    drop(client2);
    drop(client3);
    host.shutdown().await;
    let all_agy_pids: Vec<_> = agy_all_events
        .into_iter()
        .chain(read_probe_log(&agy_timeout_log))
        .chain(read_probe_log(&agy_fail_log))
        .filter(|e| e.event == "spawn")
        .map(|e| e.launch())
        .collect();
    assert_no_managed_or_recorded_pids_alive(&host, &all_agy_pids, "ACP-057 主宿主停机后");

    // === 4. 停机取消立即中止阻塞探测并回收受管进程树 ===
    let tmp_hang = TempTestDir::new("acp-057-hang");
    let hang_data = tmp_hang.sub("data");
    let hang_log = tmp_hang.sub("agy-hang-probe.jsonl");
    write_preseeded_harness_config(
        &hang_data,
        &serde_json::json!({
            "version": 1,
            "entries": { "agy": { "enabled": true } }
        }),
    );
    let mut hang_reg = HarnessRegistryConfig::new();
    hang_reg.register(
        "agy",
        build_probe_acp_spec(&hang_log, None, false, Some(60_000), None, None),
    );
    let mut hang_cfg = build_host_config(&tmp_hang, hang_reg);
    hang_cfg.harness_request_timeout = Duration::from_secs(10);
    let hang_host = Arc::new(
        HeadlessHost::start_with_device_verifier(hang_cfg, Box::new(AcceptMatchingTestJws))
            .expect("start hang HeadlessHost"),
    );
    let mut hang_client = InProcessProtocolClient::connect_local_owner(&hang_host).await;
    // 主动停机允许命令通道先于响应关闭。直接投递后检查通道排空，不能吞掉后台任务的 panic。
    hang_client
        .send_raw(auriga_protocol::ClientFrame::Command {
            request_id: "hang-probe".into(),
            command: CommandPayload::HarnessConfigList(EmptyCommandParams {}),
        })
        .await;

    // 等待挂起探针子进程启动并进入 initialize 阻塞。
    let wait_spawn_deadline = Instant::now() + WAIT;
    let hang_pids: Vec<_> = loop {
        let log = read_probe_log(&hang_log);
        if log
            .iter()
            .any(|e| e.method.as_deref() == Some("initialize"))
        {
            break log
                .iter()
                .filter(|e| e.event == "spawn")
                .map(ProbeLogEntry::launch)
                .collect();
        }
        assert!(Instant::now() < wait_spawn_deadline, "等待挂起探针拉起超时");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    let (managed, recorded) = process_residuals(&hang_host, &hang_pids);
    assert_eq!(hang_pids.len(), 1);
    assert!(managed.contains(&hang_pids[0].pid));
    assert_eq!(recorded, [hang_pids[0].pid]);
    tokio::time::timeout(Duration::from_secs(3), hang_host.shutdown())
        .await
        .expect("停机取消必须立即中止挂起探测而不阻塞 5s/10s 超时");
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(frame) = hang_client.recv_frame().await {
            if let ServerFrame::CommandResult { request_id, .. } = frame {
                assert_eq!(request_id, "hang-probe");
            }
        }
    })
    .await
    .expect("停机后命令通道应关闭");
    assert_no_managed_or_recorded_pids_alive(&hang_host, &hang_pids, "ACP-057 停机取消后");
    assert!(hang_host.process_registry().snapshot().drained());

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
        &data_dir,
        &[
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ],
    );
}

#[tokio::test]
async fn acp_058_session_new_only_acp_zero_token_connect_sync_and_non_degrading() {
    use auriga_platform::paths::canonicalize_workspace_path;
    use auriga_protocol::EmptyCommandParams;

    let tmp = TempTestDir::new("acp-058");
    let _log_guard = install_test_logger(&tmp);
    let data_dir = tmp.sub("data");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let probe_log = tmp.sub("agy-058-probe.jsonl");

    write_preseeded_harness_config(
        &data_dir,
        &serde_json::json!({
            "version": 1,
            "entries": { "agy": { "enabled": true } }
        }),
    );

    // 配置 initialize 不声明任何模型/模式，仅在 session/new 返回候选集与默认项的标准 ACP 驱动。
    let mut reg = HarnessRegistryConfig::new();
    reg.register(
        "agy",
        build_probe_acp_spec(&probe_log, Some("agy"), false, None, None, None),
    );
    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut watch_client = InProcessProtocolClient::connect_local_owner(&host).await;

    // === 1. 前置两次 harness_config_list：第 1 次仅 1 次 initialize，第 2 次命中空缓存零拉起 ===
    let CommandResponse::HarnessConfigList(list1) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list1")
    else {
        panic!("expected HarnessConfigList 1");
    };
    let agy1 = list1
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy 1");
    assert!(agy1.capabilities.models.is_empty());
    assert!(agy1.capabilities.permission_modes.is_empty());
    assert!(!agy1.capabilities.supports_effort);

    let CommandResponse::HarnessConfigList(_list2) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list2")
    else {
        panic!("expected HarnessConfigList 2");
    };

    let events_1 = read_probe_log(&probe_log);
    let spawns_1: Vec<&ProbeLogEntry> = events_1.iter().filter(|e| e.event == "spawn").collect();
    assert_eq!(
        spawns_1.len(),
        1,
        "第 2 次必须命中空缓存零拉起：{events_1:?}"
    );
    let expected_probe_cwd =
        canonicalize_workspace_path(&data_dir.join("runtime").join("acp-probe-cwd"))
            .expect("expected probe cwd")
            .to_string_lossy()
            .into_owned();
    assert_eq!(
        spawns_1[0].cwd.as_deref(),
        Some(expected_probe_cwd.as_str())
    );
    let rpcs_1: Vec<&str> = events_1
        .iter()
        .filter(|e| e.event == "rpc")
        .filter_map(|e| e.method.as_deref())
        .collect();
    assert_eq!(rpcs_1, vec!["initialize"], "前置探测严禁调用 session/new");

    // === 2. SessionsSummary 订阅、session_create 零子进程与 session_resume 0 Token 建连同步 ===
    let initial_watch = watch_client
        .subscribe_watch("watch-058", WatchTopic::SessionsSummary)
        .await
        .expect("initial SessionsSummary");
    assert!(matches!(
        initial_watch,
        ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(_),
            ..
        }
    ));

    let CommandResponse::SessionCreate(created_a) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-058 Session A".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session A")
    else {
        panic!("expected SessionCreate A");
    };
    assert_eq!(
        read_probe_log(&probe_log)
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        1,
        "session_create 必须保持 0 子进程"
    );

    // 通过控制面 resume_session_only 仅建连（0 轮 session/prompt），同步能力与观测默认值。
    host.app()
        .session_hub()
        .resume_session_only(&created_a.session_id)
        .await
        .expect("resume_session_only A");
    wait_sessions_summary_with_caps(
        &mut watch_client,
        &created_a.session_id,
        Some("gemini-3.1-pro"),
        Some("edit"),
        2,
        3,
    )
    .await;

    let events_after_resume = read_probe_log(&probe_log);
    assert_eq!(
        events_after_resume
            .iter()
            .filter(|e| e.event == "rpc" && e.method.as_deref() == Some("session/prompt"))
            .count(),
        0,
        "0 Token 建连同步前不得发送任何 session/prompt"
    );
    let spawns_after_resume: Vec<u32> = events_after_resume
        .iter()
        .filter(|e| e.event == "spawn")
        .map(|e| e.pid)
        .collect();
    assert_eq!(spawns_after_resume.len(), 2);
    let pid_a = spawns_after_resume[1];

    // === 3. 会话 A 未改配置首轮零覆写 vs 会话 B 显式单维切换 ===
    assert!(
        client
            .subscribe_cursor("sub-058-a", &created_a.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created_a.session_id.clone(),
            text: "turn-a-zero-override".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt A");
    wait_turn_end(&mut client, &created_a.session_id).await;

    let events_a: Vec<ProbeLogEntry> = read_probe_log(&probe_log)
        .into_iter()
        .filter(|e| e.pid == pid_a && e.event == "rpc")
        .collect();
    assert_eq!(
        events_a
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/set_model"))
            .count(),
        0,
        "会话 A 未改配置首轮严禁发送 session/set_model：{events_a:?}"
    );
    assert_eq!(
        events_a
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/set_mode"))
            .count(),
        0,
        "会话 A 未改配置首轮严禁发送 session/set_mode：{events_a:?}"
    );

    // 会话 B：建连后、首轮前显式调用 session_config_update 仅切换 model。
    let CommandResponse::SessionCreate(created_b) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-058 Session B".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session B")
    else {
        panic!("expected SessionCreate B");
    };
    host.app()
        .session_hub()
        .resume_session_only(&created_b.session_id)
        .await
        .expect("resume_session_only B");
    wait_sessions_summary_with_caps(
        &mut watch_client,
        &created_b.session_id,
        Some("gemini-3.1-pro"),
        Some("edit"),
        2,
        3,
    )
    .await;

    let spawns_after_b: Vec<u32> = read_probe_log(&probe_log)
        .into_iter()
        .filter(|e| e.event == "spawn")
        .map(|e| e.pid)
        .collect();
    assert_eq!(spawns_after_b.len(), 3);
    let pid_b = spawns_after_b[2];

    let _ = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: created_b.session_id.clone(),
                model: Some("gemini-3.1-flash".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await
        .expect("update session B model only");
    wait_sessions_summary_with_caps(
        &mut watch_client,
        &created_b.session_id,
        Some("gemini-3.1-flash"),
        Some("edit"),
        2,
        3,
    )
    .await;

    assert!(
        client
            .subscribe_cursor("sub-058-b", &created_b.session_id, None)
            .await
            .is_none()
    );
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created_b.session_id.clone(),
            text: "turn-b-single-dim".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt B");
    wait_turn_end(&mut client, &created_b.session_id).await;

    let events_b: Vec<ProbeLogEntry> = read_probe_log(&probe_log)
        .into_iter()
        .filter(|e| e.pid == pid_b && e.event == "rpc")
        .collect();
    let set_model_b: Vec<&ProbeLogEntry> = events_b
        .iter()
        .filter(|e| e.method.as_deref() == Some("session/set_model"))
        .collect();
    assert_eq!(set_model_b.len(), 1, "会话 B 仅下发 1 次 session/set_model");
    assert_eq!(set_model_b[0].params["modelId"], "gemini-3.1-flash");
    assert_eq!(
        events_b
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/set_mode"))
            .count(),
        0,
        "会话 B 未修改 permissionMode 严禁下发 session/set_mode：{events_b:?}"
    );

    // === 4. 同世代空 initialize 诊断探针非降级保护与停机清理 ===
    let _ = host
        .harness_adapter()
        .probe_single_acp_handshake_for_doctor("agy")
        .await
        .expect("doctor probe handshake");

    let all_spawns: Vec<ProbeLogEntry> = read_probe_log(&probe_log)
        .into_iter()
        .filter(|e| e.event == "spawn")
        .collect();
    assert_eq!(all_spawns.len(), 4);
    let doctor_spawn = &all_spawns[3];
    assert_eq!(
        doctor_spawn.cwd.as_deref(),
        Some(expected_probe_cwd.as_str()),
        "doctor 探针也必须使用受控中立空目录"
    );
    let doctor_rpcs: Vec<String> = read_probe_log(&probe_log)
        .into_iter()
        .filter(|e| e.pid == doctor_spawn.pid && e.event == "rpc")
        .filter_map(|e| e.method)
        .collect();
    assert_eq!(doctor_rpcs, vec!["initialize"]);

    let CommandResponse::HarnessConfigList(list_after_doctor) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("list after doctor")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_after_doctor = list_after_doctor
        .harnesses
        .iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy after doctor");
    assert_eq!(
        agy_after_doctor.capabilities.models,
        vec!["gemini-3.1-pro", "gemini-3.1-flash"],
        "同世代空 initialize 探针严禁降级覆盖已由 session/new 发现的 models"
    );
    assert_eq!(
        agy_after_doctor.capabilities.default_model.as_deref(),
        Some("gemini-3.1-pro")
    );
    assert_eq!(agy_after_doctor.capabilities.permission_modes.len(), 3);
    assert_eq!(
        agy_after_doctor
            .capabilities
            .default_permission_mode
            .as_deref(),
        Some("edit")
    );
    let direct_caps = host.harness_adapter().capabilities("agy").await;
    assert_eq!(direct_caps, agy_after_doctor.capabilities);

    drop(client);
    drop(watch_client);
    host.shutdown().await;
    let all_pids: Vec<_> = all_spawns.iter().map(ProbeLogEntry::launch).collect();
    assert_no_managed_or_recorded_pids_alive(&host, &all_pids, "ACP-058 停机后");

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
        &data_dir,
        &[
            DECOY_OPENAI_KEY,
            DECOY_OPENAI_URL,
            DECOY_ANTHROPIC_KEY,
            DECOY_GEMINI_KEY,
        ],
    );
}

async fn create_with_mode(
    client: &mut InProcessProtocolClient,
    ws: &Path,
    mode: Option<&str>,
) -> Result<String, ContractErrorCategory> {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: None,
            model: None,
            permission_mode: mode.map(str::to_owned),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }))
        .await
        .map_err(|(category, _)| category)?
    else {
        panic!("expected SessionCreate");
    };
    Ok(created.session_id)
}

async fn saved_permission_after_handshake(client: &mut InProcessProtocolClient) -> Option<String> {
    let CommandResponse::HarnessConfigList(list) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .expect("catalog")
    else {
        panic!("catalog")
    };
    let entry = list
        .harnesses
        .into_iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy");
    assert!(entry.capabilities.supports_interactive_approval);
    assert!(entry.capabilities.permission_modes.is_empty());
    entry.default_permission_mode
}

#[tokio::test]
async fn sess_058_saved_permission_is_checked_only_after_session_new() {
    for mode in [Some("plan"), Some("edit"), None] {
        let tmp = TempTestDir::new("sess-058");
        let ws = tmp.sub("ws");
        std::fs::create_dir_all(&ws).expect("workspace");
        write_preseeded_harness_config(
            &tmp.sub("data"),
            &serde_json::json!({
                "version": 1, "entries": { "agy": { "enabled": true, "defaultPermissionMode": mode } }
            }),
        );
        let log = tmp.sub("probe.jsonl");
        let mut registry = HarnessRegistryConfig::new();
        registry.register(
            "agy",
            build_probe_acp_spec(&log, Some("agy"), false, None, None, None),
        );
        let host = HeadlessHost::start_with_device_verifier(
            build_host_config(&tmp, registry),
            Box::new(AcceptMatchingTestJws),
        )
        .expect("start host");
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let mut watch = InProcessProtocolClient::connect_local_owner(&host).await;
        watch
            .subscribe_watch("w52", WatchTopic::SessionsSummary)
            .await
            .expect("watch");
        let saved = saved_permission_after_handshake(&mut client).await;
        assert_eq!(saved.as_deref(), mode);
        assert_eq!(saved_permission_after_handshake(&mut client).await, saved);
        let probe = read_probe_log(&log);
        assert_eq!(probe.len(), 2);
        assert_eq!(probe[0].arg_count, Some(0));
        assert_eq!(probe[1].method.as_deref(), Some("initialize"));
        assert_no_managed_or_recorded_pids_alive(&host, &[probe[0].launch()], "after initialize");
        let sid = create_with_mode(&mut client, &ws, saved.as_deref())
            .await
            .expect("register saved mode");
        assert_eq!(read_probe_log(&log).len(), 2);
        assert_eq!(
            host.app()
                .session_hub()
                .session_configs()
                .get(&sid)
                .and_then(|s| s.pending_override_permission_mode.as_deref()),
            mode
        );
        assert!(client.subscribe_cursor("s52", &sid, None).await.is_none());
        for _ in 0..2 {
            acp_061_prompt(&mut client, &sid, None).await.expect("turn");
        }
        let expected = mode.or(Some("edit"));
        wait_sessions_summary_with_caps(&mut watch, &sid, Some("gemini-3.1-pro"), expected, 2, 3)
            .await;
        let configs = host.app().session_hub().session_configs();
        assert_eq!(configs[&sid].observed_permission_mode.as_deref(), expected);
        assert!(configs[&sid].pending_override_permission_mode.is_none());
        let wire = read_probe_log(&log);
        assert_eq!(wire[2].arg_count, Some(0));
        let rpc = &wire[3..];
        assert!(rpc.iter().all(|e| e.pid == wire[2].pid));
        let mut methods = vec!["initialize", "session/new"];
        if mode == Some("plan") {
            methods.push("session/set_mode");
            assert_eq!(rpc[2].params["modeId"], "plan");
            assert_eq!(
                rpc[2].params["sessionId"],
                format!("mock-native-{}-1", wire[2].pid)
            );
        }
        methods.extend(["session/prompt", "session/prompt"]);
        assert_eq!(
            rpc.iter()
                .map(|e| e.method.as_deref().expect("rpc"))
                .collect::<Vec<_>>(),
            methods
        );
        drop(client);
        drop(watch);
        host.shutdown().await;
        assert_no_managed_or_recorded_pids_alive(&host, &[wire[2].launch()], "SESS-058");
    }
}

fn permission_host(tmp: &TempTestDir, profile: &str) -> HeadlessHost {
    let mut registry = HarnessRegistryConfig::new();
    registry.register(
        "agy",
        build_probe_acp_spec(
            Path::new("wire.jsonl"),
            Some(profile),
            false,
            None,
            None,
            Some(Path::new("init.json")),
        ),
    );
    HeadlessHost::start_with_device_verifier(
        build_host_config(tmp, registry),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start host")
}

#[tokio::test]
async fn sess_059_open_rejection_closes_process_and_confirms_scope() {
    use ContractErrorCategory::{CapabilityUnsupported, InvalidRequest};
    use serde_json::json;
    for (profile, init, expected, sent) in [
        ("pi", json!({}), CapabilityUnsupported, false),
        ("config-only", json!({}), CapabilityUnsupported, false),
        (
            "custom",
            json!({"modes":["edit"], "defaultMode":"edit"}),
            InvalidRequest,
            false,
        ),
        (
            "agy_unsupported_set",
            json!({}),
            CapabilityUnsupported,
            true,
        ),
    ] {
        let tmp = TempTestDir::new("sess-059");
        let ws = tmp.sub("ws");
        write_handshake(&ws, json!({}), init);
        let host = permission_host(&tmp, profile);
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let sid = create_with_mode(&mut client, &ws, Some("plan"))
            .await
            .expect("register");
        assert_eq!(acp_061_prompt(&mut client, &sid, None).await, Err(expected));
        let wire = read_probe_log(&ws.join("wire.jsonl"));
        let mut methods = vec!["initialize", "session/new"];
        if sent {
            methods.push("session/set_mode");
            assert_eq!(wire[3].params["modeId"], "plan");
        }
        assert_eq!(
            wire.iter()
                .filter_map(|e| e.method.as_deref())
                .collect::<Vec<_>>(),
            methods
        );
        assert_eq!(wire[0].arg_count, Some(0));
        assert_no_managed_or_recorded_pids_alive(&host, &[wire[0].launch()], "rejected connection");
        let hub = host.app().session_hub();
        assert_eq!(hub.live_summaries().len(), 1);
        assert_eq!(
            hub.session_configs()[&sid]
                .pending_override_permission_mode
                .as_deref(),
            Some("plan")
        );
        if !sent {
            assert_eq!(
                create_with_mode(&mut client, &ws.join("."), Some("plan")).await,
                Err(expected)
            );
            assert_eq!(hub.live_summaries().len(), 1);
        }
        create_with_mode(&mut client, &ws, None)
            .await
            .expect("unconfigured");
        assert_eq!(read_probe_log(&ws.join("wire.jsonl")).len(), wire.len());
        drop(client);
        host.shutdown().await;
    }
}

#[tokio::test]
async fn sess_061_workspace_and_generation_isolate_create_permissions() {
    use serde_json::json;
    let tmp = TempTestDir::new("sess-061");
    let a = tmp.sub("a");
    let b = tmp.sub("b");
    let c = tmp.sub("c");
    let d_override = tmp.sub("d-override");
    write_handshake(&a, json!({}), json!({}));
    for (ws, default) in [(&b, "edit"), (&c, "plan"), (&d_override, "edit")] {
        write_handshake(
            ws,
            json!({}),
            json!({"modes":["plan", "edit"], "defaultMode":default}),
        );
    }
    let host = permission_host(&tmp, "custom");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    for ws in [&a, &b] {
        let sid = create_with_mode(&mut client, ws, None)
            .await
            .expect("new scope");
        assert!(
            client
                .subscribe_cursor(&format!("sub-{sid}"), &sid, None)
                .await
                .is_none()
        );
        acp_061_prompt(&mut client, &sid, None)
            .await
            .expect("first connection");
    }
    let catalog = acp_061_catalog(&mut client).await;
    assert_eq!(catalog.default_permission_mode.as_deref(), Some("edit"));
    assert_eq!(
        create_with_mode(&mut client, &a, Some("plan")).await,
        Err(ContractErrorCategory::CapabilityUnsupported)
    );
    // SESS-061：从目录 A 切至自定义独立覆盖目录 d_override 时不得继承目录 A 的拒绝，
    // 且中立目录探测不会覆盖既有新建结论。
    let _catalog_again = acp_061_catalog(&mut client).await;
    assert_eq!(
        create_with_mode(&mut client, &a, Some("plan")).await,
        Err(ContractErrorCategory::CapabilityUnsupported),
        "中立目录探测不得覆写目录 A 既有拒绝结论"
    );
    for (ws, requested) in [(&c, "edit"), (&b, "plan"), (&d_override, "plan")] {
        let sid = create_with_mode(&mut client, ws, Some(requested))
            .await
            .expect("other workspace");
        assert!(
            client
                .subscribe_cursor(&format!("sub-{sid}"), &sid, None)
                .await
                .is_none()
        );
        acp_061_prompt(&mut client, &sid, None)
            .await
            .expect("apply");
        let wire = read_probe_log(&ws.join("wire.jsonl"));
        let sets: Vec<_> = wire
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/set_mode"))
            .collect();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].params["modeId"], requested);
        assert_eq!(sets[0].pid, wire.last().expect("prompt").pid);
    }
    write_handshake(
        &a,
        json!({}),
        json!({"modes":["plan","edit"], "defaultMode":"edit"}),
    );
    client
        .send_command(CommandPayload::HarnessReloadEnv(
            auriga_protocol::HarnessReloadEnvParams {
                harness_id: Some("agy".to_owned()),
            },
        ))
        .await
        .expect("change generation");
    let sid = create_with_mode(&mut client, &a, Some("plan"))
        .await
        .expect("previous empty expired");
    assert!(
        client
            .subscribe_cursor("new-gen", &sid, None)
            .await
            .is_none()
    );
    acp_061_prompt(&mut client, &sid, None)
        .await
        .expect("new generation");
    assert_eq!(
        read_probe_log(&a.join("wire.jsonl"))
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/set_mode"))
            .count(),
        1
    );
    drop(client);
    host.shutdown().await;
    let pids = [&a, &b, &c, &d_override]
        .into_iter()
        .flat_map(|ws| read_probe_log(&ws.join("wire.jsonl")))
        .filter(|e| e.event == "spawn")
        .map(|e| e.launch())
        .collect::<Vec<_>>();
    assert_eq!(pids.len(), 6);
    assert_no_managed_or_recorded_pids_alive(&host, &pids, "SESS-061");
}

// 夹具相对路径由各进程在自身 cwd 解析。同一注册、同一世代，无需重载配置。
fn acp_061_host(tmp: &TempTestDir) -> HeadlessHost {
    let mut spec = build_probe_acp_spec(
        Path::new("wire.jsonl"),
        None,
        false,
        None,
        None,
        Some(Path::new("init.json")),
    );
    spec.env_overrides.insert(
        "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE".to_owned(),
        "restore.json".to_owned(),
    );
    let mut registry = HarnessRegistryConfig::new();
    registry.register("agy", spec);
    HeadlessHost::start_with_device_verifier(
        build_host_config(tmp, registry),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start host")
}

fn write_handshake(ws: &Path, features: Value, mut config: Value) {
    std::fs::create_dir_all(ws).expect("workspace");
    config["agentCapabilities"] = features;
    std::fs::write(ws.join("init.json"), config.to_string()).expect("write handshake");
}

async fn create_acp_061_session(client: &mut InProcessProtocolClient, ws: &Path) -> String {
    create_with_mode(client, ws, None)
        .await
        .expect("create session")
}

async fn acp_061_summary(
    host: &HeadlessHost,
    client: &mut InProcessProtocolClient,
    sid: &str,
) -> HarnessCapabilities {
    let CommandResponse::SessionList(list) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("session list")
    else {
        panic!("expected SessionList");
    };
    let row = list
        .sessions
        .into_iter()
        .find(|s| s.session_id == sid)
        .expect("session summary");
    let configs = host.app().session_hub().session_configs();
    let snapshot = &configs[sid];
    assert_eq!(snapshot.capabilities.as_ref(), Some(&row.capabilities));
    assert_eq!(snapshot.observed_model, row.model);
    assert_eq!(snapshot.observed_permission_mode, row.permission_mode);
    assert_eq!(row.model, row.capabilities.default_model);
    assert_eq!(
        row.permission_mode,
        row.capabilities.default_permission_mode
    );
    assert!(snapshot.pending_override_model.is_none());
    assert!(snapshot.pending_override_permission_mode.is_none());
    assert!(snapshot.retained_override_model.is_none());
    assert!(snapshot.retained_override_permission_mode.is_none());
    assert!(snapshot.pending_override_session_options.is_empty());
    assert!(snapshot.retained_override_session_options.is_empty());
    row.capabilities
}

async fn acp_061_catalog(client: &mut InProcessProtocolClient) -> HarnessCapabilities {
    let CommandResponse::HarnessConfigList(list) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .expect("catalog")
    else {
        panic!("expected HarnessConfigList");
    };
    list.harnesses
        .into_iter()
        .find(|h| h.harness_id == "agy")
        .expect("agy")
        .capabilities
}

// 按工作区分开记录，避免并发进程写入同一日志。只检查最近一次启动的实际请求。
fn acp_061_wire(ws: &Path, methods: &[&str]) -> Vec<ProbeLogEntry> {
    let mut log = read_probe_log(&ws.join("wire.jsonl"));
    let start = log.iter().rposition(|e| e.event == "spawn").expect("spawn");
    let rpc = log.split_off(start + 1);
    let spawn = &log[start];
    assert_eq!(spawn.arg_count, Some(0));
    assert_eq!(
        rpc.iter()
            .filter_map(|e| e.method.as_deref())
            .collect::<Vec<_>>(),
        methods
    );
    for event in &rpc {
        assert_eq!(event.pid, spawn.pid);
        if matches!(
            event.method.as_deref(),
            Some("session/new" | "session/resume" | "session/load")
        ) {
            assert!(event.params["cwd"].as_str().is_some_and(|s| !s.is_empty()));
        }
        for key in [
            "model",
            "modelId",
            "mode",
            "modeId",
            "permissionMode",
            "configOptions",
        ] {
            assert!(
                event.params[key].is_null(),
                "unexpected {key} on {:?}",
                event.method
            );
        }
    }
    rpc
}

async fn acp_061_prompt(
    client: &mut InProcessProtocolClient,
    sid: &str,
    attachment: Option<String>,
) -> Result<(), ContractErrorCategory> {
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: "isolation".to_owned(),
            attachment_blob_ids: attachment.into_iter().collect(),
            effort: None,
            turn_options: BTreeMap::new(),
        }))
        .await
        .map_err(|(category, _)| category)?;
    let terminal = wait_turn_end(client, sid).await;
    assert!(
        terminal.item_key.ends_with(":turn_end"),
        "expected successful turn"
    );
    Ok(())
}

async fn acp_061_check_image(
    host: &HeadlessHost,
    client: &mut InProcessProtocolClient,
    sid: &str,
    ws: &Path,
    supports_image: bool,
) -> String {
    let grant = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("local owner");
    let blob = if supports_image {
        "b00000000000000001"
    } else {
        "b00000000000000002"
    }
    .to_owned();
    host.stage_ephemeral_blob_for_grant(
        &grant,
        blob.clone(),
        "image/png".to_owned(),
        b"\x89PNG\r\n\x1a\n".to_vec(),
        i64::MAX / 2,
    )
    .await
    .expect("stage image");
    assert!(
        client
            .subscribe_cursor(&format!("timeline-{sid}"), sid, None)
            .await
            .is_none()
    );
    acp_061_prompt(client, sid, None)
        .await
        .expect("default first turn");
    let result = acp_061_prompt(client, sid, Some(blob)).await;
    let mut methods = vec!["initialize", "session/new", "session/prompt"];
    if supports_image {
        result.expect("image prompt");
        methods.push("session/prompt");
    } else {
        assert_eq!(result, Err(ContractErrorCategory::CapabilityUnsupported));
    }
    let rpc = acp_061_wire(ws, &methods);
    if supports_image {
        assert_eq!(rpc[3].params["prompt"][1]["type"], "image");
    }
    rpc[2].params["sessionId"]
        .as_str()
        .expect("native id")
        .to_owned()
}

#[derive(Clone, Copy)]
enum AcpProfile {
    Full,
    Restricted,
    ResumeOnly,
    LoadWithImage,
}

fn assert_acp_061_features(caps: &HarnessCapabilities, profile: AcpProfile) {
    let (image, resume, list, load) = match profile {
        AcpProfile::Full => (true, true, true, true),
        AcpProfile::Restricted => (false, false, false, false),
        AcpProfile::ResumeOnly => (false, true, false, false),
        AcpProfile::LoadWithImage => (true, false, false, true),
    };
    assert!(caps.supports_interactive_approval && caps.supports_elicitation);
    assert_eq!(caps.supports_image_attachments, image);
    assert_eq!(caps.supports_native_resume, resume || load);
    assert_eq!(caps.supports_external_sessions, list);
    assert_eq!(caps.supports_external_preview, load);
}

fn assert_acp_061_config(
    caps: &HarnessCapabilities,
    models: &[&str],
    permissions: &[&str],
    defaults: Option<(&str, &str)>,
) {
    assert_eq!(caps.models, models);
    assert_eq!(
        caps.permission_modes
            .iter()
            .map(|mode| mode.id.as_str())
            .collect::<Vec<_>>(),
        permissions
    );
    assert_eq!(caps.default_model.as_deref(), defaults.map(|v| v.0));
    assert_eq!(
        caps.default_permission_mode.as_deref(),
        defaults.map(|v| v.1)
    );
}

#[derive(Clone, Copy)]
enum ConnectOrder {
    RichFirst,
    RestrictedFirst,
    Concurrent,
}

#[tokio::test]
async fn acp_061_same_generation_session_isolation() {
    check_acp_061_pair(ConnectOrder::RichFirst, serde_json::json!({})).await;
}

#[tokio::test]
async fn acp_061_overlapping_candidates_do_not_imply_defaults() {
    check_acp_061_pair(
        ConnectOrder::RichFirst,
        serde_json::json!({
            "models": ["model-a"], "modes": ["edit"]
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_061_reverse_and_concurrent_session_isolation() {
    for order in [ConnectOrder::RestrictedFirst, ConnectOrder::Concurrent] {
        check_acp_061_pair(
            order,
            serde_json::json!({
                "models": ["model-b"], "defaultModel": "model-b",
                "modes": ["plan"], "defaultMode": "plan"
            }),
        )
        .await;
    }
}

async fn check_acp_061_pair(order: ConnectOrder, b_config: Value) {
    use serde_json::json;

    let tmp = TempTestDir::new("acp-061-isolation");
    let _logger = install_test_logger(&tmp);
    let a = tmp.sub("a");
    let b = tmp.sub("b");
    write_handshake(
        &a,
        json!({
            "loadSession": true, "resumeSession": true, "listSessions": true,
            "promptCapabilities": {"image": true}
        }),
        json!({
            "models": ["model-a"], "defaultModel": "model-a",
            "modes": ["edit"], "defaultMode": "edit"
        }),
    );
    let b_empty = b_config.get("models").is_none();
    write_handshake(
        &b,
        json!({
            "loadSession": false, "resumeSession": false, "listSessions": false,
            "promptCapabilities": {"image": false, "resourceLink": false}
        }),
        b_config,
    );
    let host = acp_061_host(&tmp);
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let hub = host.app().session_hub();
    let _ = acp_061_catalog(&mut client).await;
    let probe_dir = tmp.sub("data/runtime/acp-probe-cwd");
    acp_061_wire(&probe_dir, &["initialize"]);

    let (sid_a, sid_b) = match order {
        ConnectOrder::RichFirst => {
            let sid_a = create_acp_061_session(&mut client, &a).await;
            hub.resume_session_only(&sid_a).await.expect("connect A");
            let sid_b = create_acp_061_session(&mut client, &b).await;
            hub.resume_session_only(&sid_b).await.expect("connect B");
            (sid_a, sid_b)
        }
        ConnectOrder::RestrictedFirst => {
            let sid_b = create_acp_061_session(&mut client, &b).await;
            hub.resume_session_only(&sid_b).await.expect("connect B");
            let sid_a = create_acp_061_session(&mut client, &a).await;
            hub.resume_session_only(&sid_a).await.expect("connect A");
            (sid_a, sid_b)
        }
        ConnectOrder::Concurrent => {
            let sid_a = create_acp_061_session(&mut client, &a).await;
            let sid_b = create_acp_061_session(&mut client, &b).await;
            let (left, right) = tokio::join!(
                hub.resume_session_only(&sid_a),
                hub.resume_session_only(&sid_b)
            );
            left.expect("concurrent A");
            right.expect("concurrent B");
            (sid_a, sid_b)
        }
    };

    let caps_a = acp_061_summary(&host, &mut client, &sid_a).await;
    let caps_b = acp_061_summary(&host, &mut client, &sid_b).await;
    assert_acp_061_features(&caps_a, AcpProfile::Full);
    assert_acp_061_features(&caps_b, AcpProfile::Restricted);
    let a_defaults = Some(("model-a", "edit"));
    assert_acp_061_config(&caps_a, &["model-a"], &["edit"], a_defaults);
    let catalog = acp_061_catalog(&mut client).await;
    match order {
        ConnectOrder::RichFirst => {
            assert_acp_061_features(&catalog, AcpProfile::Restricted);
            if b_empty {
                assert_acp_061_config(&caps_b, &[], &[], None);
                assert_acp_061_config(&catalog, &["model-a"], &["edit"], a_defaults);
            } else {
                assert_acp_061_config(&caps_b, &["model-a"], &["edit"], None);
                assert_eq!(catalog, caps_b);
            }
        }
        ConnectOrder::RestrictedFirst | ConnectOrder::Concurrent => {
            assert_acp_061_config(&caps_b, &["model-b"], &["plan"], Some(("model-b", "plan")));
            if matches!(order, ConnectOrder::RestrictedFirst) {
                assert_eq!(catalog, caps_a);
            } else {
                assert!(catalog == caps_a || catalog == caps_b);
            }
        }
    }

    let native_a = acp_061_check_image(&host, &mut client, &sid_a, &a, true).await;
    let native_b = acp_061_check_image(&host, &mut client, &sid_b, &b, false).await;
    if b_empty {
        host.app().unload_session(&sid_b).await;
        assert_eq!(
            hub.resume_session_only(&sid_b).await.unwrap_err(),
            ContractErrorCategory::CapabilityUnsupported
        );
        acp_061_wire(&b, &["initialize"]);

        // A 改为只支持 resume，恢复响应覆盖本次握手的默认项。
        host.app().unload_session(&sid_a).await;
        // 卸载会关闭旧 Actor 的事件流，重新订阅两个会话后再发送恢复后的首轮。
        client = InProcessProtocolClient::connect_local_owner(&host).await;
        assert!(
            client
                .subscribe_cursor("resume-a", &sid_a, None)
                .await
                .is_none()
        );
        assert!(
            client
                .subscribe_cursor("load-b", &sid_b, None)
                .await
                .is_none()
        );
        write_handshake(
            &a,
            json!({"resumeSession": true, "promptCapabilities": {"image": false}}),
            json!({"models":["init"], "defaultModel":"init", "modes":["edit"], "defaultMode":"edit"}),
        );
        std::fs::write(a.join("restore.json"), json!({
            "models":["restored"], "defaultModel":"restored", "modes":["plan"], "defaultMode":"plan"
        }).to_string()).expect("restore response");
        hub.resume_session_only(&sid_a).await.expect("resume A");
        let resumed = acp_061_summary(&host, &mut client, &sid_a).await;
        assert_acp_061_features(&resumed, AcpProfile::ResumeOnly);
        assert_acp_061_config(
            &resumed,
            &["restored"],
            &["plan"],
            Some(("restored", "plan")),
        );
        acp_061_prompt(&mut client, &sid_a, None)
            .await
            .expect("after resume");
        let rpc = acp_061_wire(&a, &["initialize", "session/resume", "session/prompt"]);
        assert_eq!(rpc[1].params["sessionId"], native_a);

        // B 新握手仅支持 load 和图片，仍未提供默认项，不能借用 A 的恢复值。
        write_handshake(
            &b,
            json!({"loadSession": true, "promptCapabilities":{"image":true}}),
            json!({}),
        );
        hub.resume_session_only(&sid_b).await.expect("load B");
        let loaded = acp_061_summary(&host, &mut client, &sid_b).await;
        assert_acp_061_features(&loaded, AcpProfile::LoadWithImage);
        assert_acp_061_config(&loaded, &[], &[], None);
        acp_061_prompt(&mut client, &sid_b, None)
            .await
            .expect("after load");
        let rpc = acp_061_wire(&b, &["initialize", "session/load", "session/prompt"]);
        assert_eq!(rpc[1].params["sessionId"], native_b);
    }
    drop(client);
    host.shutdown().await;
    let pids = [a, b, probe_dir]
        .into_iter()
        .flat_map(|ws| read_probe_log(&ws.join("wire.jsonl")))
        .filter(|event| event.event == "spawn")
        .map(|event| event.launch())
        .collect::<Vec<_>>();
    assert_no_managed_or_recorded_pids_alive(&host, &pids, "ACP-061");
    for dir in ["data", "logs"] {
        assert_dir_zero_secret_occurrences(
            &tmp.sub(dir),
            &[
                DECOY_OPENAI_KEY,
                DECOY_OPENAI_URL,
                DECOY_ANTHROPIC_KEY,
                DECOY_GEMINI_KEY,
            ],
        );
    }
}

#[tokio::test]
async fn acp_061_handshake_capabilities_sync_and_undeclared_options_rejected() {
    let tmp = TempTestDir::new("acp-061-caps-options");
    let _logger = install_test_logger(&tmp);
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    let probe_log = tmp.sub("acp-061-probe.jsonl");

    let mut spec = build_probe_acp_spec(&probe_log, Some("agy"), true, None, None, None);
    spec.env_overrides.insert(
        "AURIGA_MOCK_PROMPT_CAPS_JSON".to_owned(),
        r#"{"image":true,"embeddedContext":false}"#.to_owned(),
    );
    spec.env_overrides
        .insert("AURIGA_MOCK_ACP_LIST_SESSIONS".to_owned(), "1".to_owned());

    let mut reg = HarnessRegistryConfig::new();
    reg.register("agy", spec);
    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    // 1. 前置能力单飞探测同步 6 个新布尔位且保持 option_descriptors 为空。
    let CommandResponse::HarnessConfigList(list_res) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .expect("HarnessConfigList")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_item = list_res
        .harnesses
        .iter()
        .find(|item| item.harness_id == "agy")
        .expect("agy item");
    assert!(agy_item.capabilities.supports_interactive_approval);
    assert!(agy_item.capabilities.supports_elicitation);
    assert!(agy_item.capabilities.supports_native_resume);
    assert!(agy_item.capabilities.supports_external_sessions);
    assert!(agy_item.capabilities.supports_external_preview);
    assert!(agy_item.capabilities.supports_image_attachments);
    assert!(agy_item.capabilities.option_descriptors.is_empty());

    // 2. 控制面前置拒绝标准 ACP 未声明的 sessionOptions（SessionCreate / SessionConfigUpdate）与 turnOptions（SessionPrompt），
    //    且冷态发往未唤醒会话的非法或未声明选项必须零唤醒（不新增子进程、不发 session/new）。
    assert_acp_061_cold_rejections(&mut client, &probe_log, &ws).await;

    // 3. 标准 ACP 句柄底层直调兜底防线同样拒收未声明选项。
    assert_acp_direct_handle_rejects_options(&host, &ws).await;

    drop(client);
    host.shutdown().await;
}

async fn assert_acp_061_cold_rejections(
    client: &mut InProcessProtocolClient,
    probe_log: &Path,
    ws: &Path,
) {
    let create_err = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-061 Rejected".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::from([("undeclared_opt".to_owned(), "x".to_owned())]),
        }))
        .await;
    assert!(matches!(
        create_err,
        Err((ContractErrorCategory::CapabilityUnsupported, _))
    ));

    let spawns_before_cold = read_probe_log(probe_log)
        .iter()
        .filter(|e| e.event == "spawn")
        .count();

    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("ACP-061 Valid".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create valid session")
    else {
        panic!("expected SessionCreate");
    };

    let upd_err = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: created.session_id.clone(),
                model: None,
                permission_mode: None,
                session_options: BTreeMap::from([("undeclared_opt".to_owned(), "y".to_owned())]),
            },
        ))
        .await;
    assert!(matches!(
        upd_err,
        Err((ContractErrorCategory::CapabilityUnsupported, _))
    ));

    let prompt_err = client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "turn option fail".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: BTreeMap::from([("undeclared_turn".to_owned(), "z".to_owned())]),
        }))
        .await;
    assert!(matches!(
        prompt_err,
        Err((ContractErrorCategory::CapabilityUnsupported, _))
    ));

    let probe_after_cold = read_probe_log(probe_log);
    assert_eq!(
        probe_after_cold
            .iter()
            .filter(|e| e.event == "spawn")
            .count(),
        spawns_before_cold,
        "冷态拒绝未声明 sessionOptions/turnOptions 绝不能唤醒子进程"
    );
    assert_eq!(
        probe_after_cold
            .iter()
            .filter(|e| e.method.as_deref() == Some("session/new"))
            .count(),
        0,
        "冷态前置拒收绝不能触发 session/new 绑定原生会话"
    );
}

async fn assert_acp_direct_handle_rejects_options(host: &HeadlessHost, ws: &Path) {
    let direct_opened = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "agy".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("direct start ACP session");
    let direct_set_err = direct_opened
        .handle
        .set_session_config(&SessionOptionPatch {
            session_options: BTreeMap::from([("undeclared_opt".to_owned(), "v".to_owned())]),
            ..SessionOptionPatch::default()
        })
        .await;
    assert_eq!(direct_set_err, Err(SessionConfigApplyError::unsupported()));
    let direct_prompt_err = direct_opened
        .handle
        .prompt_with_options(
            "hi",
            &[],
            &TurnPromptOptions {
                effort: None,
                turn_options: BTreeMap::from([("undeclared_turn".to_owned(), "v".to_owned())]),
            },
        )
        .await;
    assert_eq!(
        direct_prompt_err,
        Err(ContractErrorCategory::CapabilityUnsupported)
    );
    let _ = direct_opened.handle.shutdown().await;
}

#[tokio::test]
async fn acp_061_minimal_handshake_disables_image_list_and_resume_flags() {
    let tmp = TempTestDir::new("acp-061-minimal-caps");
    let _logger = install_test_logger(&tmp);
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    let probe_log = tmp.sub("acp-061-min-probe.jsonl");

    // 显式关闭 image、list 与 load/resume，验证诚实映射为 false，而审批/询问保持 true。
    let mut spec = build_probe_acp_spec(&probe_log, Some("agy"), false, None, None, None);
    spec.env_overrides.insert(
        "AURIGA_MOCK_PROMPT_CAPS_JSON".to_owned(),
        r#"{"image":false,"embeddedContext":false}"#.to_owned(),
    );
    spec.env_overrides
        .insert("AURIGA_MOCK_ACP_LIST_SESSIONS".to_owned(), "0".to_owned());
    spec.env_overrides
        .insert("AURIGA_MOCK_ACP_NO_LOAD_SESSION".to_owned(), "1".to_owned());
    spec.env_overrides
        .insert("AURIGA_MOCK_ACP_REPLAY".to_owned(), "1".to_owned());

    let mut reg = HarnessRegistryConfig::new();
    reg.register("agy", spec);
    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::HarnessConfigList(list_res) = client
        .send_command(CommandPayload::HarnessConfigList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .expect("HarnessConfigList")
    else {
        panic!("expected HarnessConfigList");
    };
    let agy_item = list_res
        .harnesses
        .iter()
        .find(|item| item.harness_id == "agy")
        .expect("agy item");
    assert!(agy_item.capabilities.supports_interactive_approval);
    assert!(agy_item.capabilities.supports_elicitation);
    assert!(!agy_item.capabilities.supports_native_resume);
    assert!(!agy_item.capabilities.supports_external_sessions);
    assert!(!agy_item.capabilities.supports_external_preview);
    assert!(!agy_item.capabilities.supports_image_attachments);
    assert!(agy_item.capabilities.option_descriptors.is_empty());

    drop(client);
    host.shutdown().await;
}

async fn assert_acp_direct_handle_partial_apply(host: &HeadlessHost, ws: &Path) {
    let opened = host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "agy".to_owned(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        })
        .await
        .expect("direct start ACP for partial check");
    let err = opened
        .handle
        .set_session_config(&SessionOptionPatch {
            model: Some("gemini-3.1-flash".to_owned()),
            permission_mode: Some("plan".to_owned()),
            session_options: BTreeMap::new(),
        })
        .await
        .expect_err("expected partial failure from AcpHarnessSessionHandle");
    assert_eq!(err.applied_patch.model, None);
    assert_eq!(err.applied_patch.permission_mode.as_deref(), Some("plan"));
    assert!(err.applied_patch.session_options.is_empty());
    let _ = opened.handle.shutdown().await;
}

#[tokio::test]
async fn sess_041_acp_partial_config_error_syncs_watch_and_summary_cross_process() {
    let tmp = TempTestDir::new("sess-041-partial-sync");
    let _logger = install_test_logger(&tmp);
    let ws = tmp.sub("ws");
    std::fs::create_dir_all(&ws).expect("mkdir ws");
    let probe_log = tmp.sub("sess-041-probe.jsonl");

    let persist_mode_file = tmp.sub("sess-041-mode-state.json");
    let mut agy_spec = build_probe_acp_spec(
        &probe_log,
        Some("agy_partial_model_fail"),
        true,
        None,
        None,
        None,
    );
    agy_spec.env_overrides.insert(
        "AURIGA_MOCK_ACP_PERSIST_MODE_FILE".to_owned(),
        persist_mode_file.to_string_lossy().into_owned(),
    );
    agy_spec.env_overrides.insert(
        "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE".to_owned(),
        persist_mode_file.to_string_lossy().into_owned(),
    );
    let mut reg = HarnessRegistryConfig::new();
    reg.register("agy", agy_spec.clone());
    let host = HeadlessHost::start_with_device_verifier(
        build_host_config(&tmp, reg),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("start HeadlessHost");
    assert_acp_direct_handle_partial_apply(&host, &ws).await;

    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut watch_client = InProcessProtocolClient::connect_local_owner(&host).await;
    let initial_watch = watch_client
        .subscribe_watch("watch-sess-041", WatchTopic::SessionsSummary)
        .await
        .expect("subscribe watch");
    assert!(matches!(
        initial_watch,
        ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(_),
            ..
        }
    ));

    let sid = run_sess_041_partial_and_full_fail_checks(&mut client, &mut watch_client, &ws).await;

    drop(client);
    drop(watch_client);
    host.shutdown().await;

    let persisted_mode_json = std::fs::read_to_string(&persist_mode_file)
        .expect("AURIGA_MOCK_ACP_PERSIST_MODE_FILE must be written on set_mode");
    assert!(
        persisted_mode_json.contains("\"plan\""),
        "persist_mode_file should record plan mode: {persisted_mode_json}"
    );
    verify_sess_041_restart_resume(&tmp, agy_spec, &probe_log, &sid).await;
}

async fn run_sess_041_partial_and_full_fail_checks(
    client: &mut InProcessProtocolClient,
    watch_client: &mut InProcessProtocolClient,
    ws: &Path,
) -> String {
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "agy".to_owned(),
            title: Some("SESS-041 Partial".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let _ = client
        .subscribe_cursor("sub-041", &created.session_id, None)
        .await;
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "warmup".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("warmup prompt");
    wait_turn_end(client, &created.session_id).await;
    wait_sessions_summary(
        watch_client,
        &created.session_id,
        Some("gemini-3.1-pro"),
        Some("edit"),
    )
    .await;

    // 同时切 permission_mode="plan"(成功) 与 model="gemini-3.1-flash"(对端拒绝)，整条命令返回错误但已落地权限模式即时推送 Watch & SessionList。
    let upd_res = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: created.session_id.clone(),
                model: Some("gemini-3.1-flash".to_owned()),
                permission_mode: Some("plan".to_owned()),
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await;
    assert!(
        upd_res.is_err(),
        "partial failure must return error outcome"
    );
    wait_sessions_summary(
        watch_client,
        &created.session_id,
        Some("gemini-3.1-pro"),
        Some("plan"),
    )
    .await;

    // 空 applied_patch 全失败对照：仅改将被拒绝的模型，确认已有 plan 与 gemini-3.1-pro 不漂移。
    let full_fail_res = client
        .send_command(CommandPayload::SessionConfigUpdate(
            SessionConfigUpdateParams {
                session_id: created.session_id.clone(),
                model: Some("gemini-3.1-flash".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
        ))
        .await;
    assert!(
        full_fail_res.is_err(),
        "full failure must return error outcome"
    );

    let CommandResponse::SessionList(list_res) = client
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("SessionList")
    else {
        panic!("expected SessionList");
    };
    let row = list_res
        .sessions
        .iter()
        .find(|s| s.session_id == created.session_id)
        .expect("summary row");
    assert_eq!(row.permission_mode.as_deref(), Some("plan"));
    assert_eq!(row.model.as_deref(), Some("gemini-3.1-pro"));
    created.session_id
}

async fn verify_sess_041_restart_resume(
    tmp: &TempTestDir,
    agy_spec: HarnessCommandSpec,
    probe_log: &Path,
    session_id: &str,
) {
    let entries_before = read_probe_log(probe_log).len();
    let mut reg_restart = HarnessRegistryConfig::new();
    reg_restart.register("agy", agy_spec);
    let host_restarted = HeadlessHost::start_with_device_verifier(
        build_host_config(tmp, reg_restart),
        Box::new(AcceptMatchingTestJws),
    )
    .expect("restart HeadlessHost");
    let mut client2 = InProcessProtocolClient::connect_local_owner(&host_restarted).await;
    let _ = client2
        .subscribe_cursor("sub-041-r", session_id, None)
        .await;
    client2
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: "after restart".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("resume prompt after restart");
    wait_turn_end(&mut client2, session_id).await;

    let CommandResponse::SessionList(list_after) = client2
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        }))
        .await
        .expect("SessionList after restart")
    else {
        panic!("expected SessionList");
    };
    let row_after = list_after
        .sessions
        .iter()
        .find(|s| s.session_id == session_id)
        .expect("summary row after restart");
    assert_eq!(
        row_after.permission_mode.as_deref(),
        Some("plan"),
        "probe_log after restart:\n{:?}",
        read_probe_log(probe_log)
            .into_iter()
            .skip(entries_before)
            .collect::<Vec<_>>()
    );
    assert_eq!(row_after.model.as_deref(), Some("gemini-3.1-pro"));
    let post_restart_methods: Vec<String> = read_probe_log(probe_log)
        .into_iter()
        .skip(entries_before)
        .filter_map(|e| e.method)
        .collect();
    assert!(
        !post_restart_methods
            .iter()
            .any(|m| m == "session/set_model" || m == "session/set_mode"),
        "部分失败恢复后禁止触发二次 set_model/set_mode 覆写回环：{post_restart_methods:?}"
    );

    drop(client2);
    host_restarted.shutdown().await;
}

fn isolated_mode_login(tmp: &TempTestDir) -> LoginEnvSnapshot {
    let mut vars = BTreeMap::new();
    for key in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        "ComSpec",
        "PATHEXT",
        "SystemDrive",
        "PROCESSOR_ARCHITECTURE",
        "LANG",
        "LC_ALL",
    ] {
        if let Ok(value) = std::env::var(key) {
            vars.insert(key.to_owned(), value);
        }
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "TEMP",
        "TMP",
        "TMPDIR",
    ] {
        let dir = tmp.sub(match key {
            "USERPROFILE" => "HOME",
            "TMP" | "TMPDIR" => "TEMP",
            _ => key,
        });
        std::fs::create_dir_all(&dir).expect("isolated directory");
        vars.insert(key.to_owned(), dir.to_string_lossy().into_owned());
    }
    LoginEnvSnapshot::from_filtered_map(vars)
}

#[tokio::test]
#[ignore = "ACP-095 isolated real ACP protocol sample"]
async fn real_acp_session_modes() {
    use auriga_protocol::HarnessIntegrationSource;
    let tmp = TempTestDir::new("mode-sample");
    let observations = ModeEvents::default();
    let _guard = observations.listen();
    let program = std::env::var("AURIGA_MATRIX_CMD").expect("matrix executable");
    assert!(Path::new(&program).is_absolute() && Path::new(&program).is_file());
    let id = std::env::var("AURIGA_MATRIX_ID").unwrap();
    let (source, expected, permissions) = match id.as_str() {
        "matrix-acp" => (HarnessIntegrationSource::DeclarativeAcp, 2, 0),
        "agy" => (HarnessIntegrationSource::BuiltinPlugin, 4, 4),
        _ => panic!("unknown matrix sample"),
    };
    let registry = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&registry),
        HarnessRegistryConfig::new(),
        isolated_mode_login(&tmp),
        Duration::from_secs(45),
    )
    .unwrap()
    .with_data_dir(&tmp.sub("data"))
    .expect("valid config");
    adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: id.clone(),
            enabled: true,
            custom_program: Some(program),
            default_permission_mode: None,
            display_name: None,
            custom_args: Some(vec!["acp".into()]),
            source: Some(source),
        })
        .await
        .expect("matrix registration");
    let ws = tmp.sub("workspace");
    std::fs::create_dir_all(&ws).unwrap();
    let spec = HarnessLaunchSpec {
        harness_id: id,
        workspace_path: ws.to_string_lossy().into_owned(),
        root_session_id: None,
    };
    let mut native_id: Option<String> = None;
    let mut legacy = Vec::new();
    for resumed in [false, true] {
        let session = if let Some(id) = native_id.take() {
            let restored = adapter
                .resume_session(spec.clone(), id.clone())
                .await
                .unwrap();
            let same_id = restored.native_session_id.as_ref() == Some(&id);
            assert!(same_id, "restore changed the native session");
            restored
        } else {
            adapter.start_session(spec.clone()).await.unwrap()
        };
        native_id = session.native_session_id.clone();
        assert!(native_id.is_some());
        legacy.push(
            session
                .session_capabilities
                .as_ref()
                .unwrap()
                .permission_modes
                .len(),
        );
        let before = live_os_process_ids().map(|pids| {
            pids.into_iter()
                .filter(|pid| registry.is_pid_managed(*pid))
                .collect::<Vec<_>>()
        });
        let closed = session.handle.shutdown().await;
        drop(session);
        closed.unwrap();
        let before = before.expect("process enumeration");
        assert!(!before.is_empty());
        assert!(
            !live_os_process_ids()
                .unwrap()
                .iter()
                .any(|p| before.contains(p) || registry.is_pid_managed(*p))
        );
        println!("resumed={resumed} remaining=0");
    }
    adapter.shutdown().await;
    let events = observations.0.lock().unwrap();
    println!("session_modes={events:?} permission_counts={legacy:?}");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], (expected, true));
    assert_eq!(legacy[0], permissions);
}

#[derive(Clone, Default)]
struct ModeEvents(Arc<std::sync::Mutex<Vec<(u64, bool)>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ModeEvents {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        #[derive(Default)]
        struct Counts(Option<u64>, Option<bool>);
        impl tracing::field::Visit for Counts {
            fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
                if field.name() == "session_mode_count" {
                    self.0 = Some(value);
                }
            }
            fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
                if field.name() == "session_mode_current" {
                    self.1 = Some(value);
                }
            }
            fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
        }
        let mut counts = Counts::default();
        event.record(&mut counts);
        if let (Some(n), Some(current)) = (counts.0, counts.1) {
            self.0.lock().unwrap().push((n, current));
        }
    }
}

impl ModeEvents {
    fn listen(&self) -> tracing::subscriber::DefaultGuard {
        use tracing_subscriber::layer::SubscriberExt;
        tracing::subscriber::set_default(tracing_subscriber::registry().with(self.clone()))
    }
}

async fn mode_probe_turn(session: &mut auriga_node::test_support::harness::OpenedHarnessSession) {
    use auriga_node::test_support::harness::HarnessStreamEvent;
    session.handle.prompt("ping", &[]).await.unwrap();
    tokio::time::timeout(WAIT, async {
        loop {
            match session.events.recv().await.unwrap() {
                HarnessStreamEvent::TurnFinished { .. } => break,
                HarnessStreamEvent::Failed { .. } => panic!("mock turn failed"),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
}

async fn cancel_mode_probe(ws: &Path, spec: &HarnessLaunchSpec) {
    let wire = ws.join("cancel.jsonl");
    let mut commands = HarnessRegistryConfig::new();
    commands.register(
        "agy",
        build_probe_acp_spec(&wire, Some("config-only"), false, Some(5000), None, None),
    );
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        commands,
        decoy_login_env(),
        WAIT,
    )
    .unwrap();
    let shutdown = tokio_util::sync::CancellationToken::new();
    adapter.bind_runtime_controls(shutdown.clone());
    let stop = async {
        tokio::time::timeout(WAIT, async {
            while !read_probe_log(&wire)
                .iter()
                .any(|e| e.method.as_deref() == Some("initialize"))
            {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("initialize on wire");
        shutdown.cancel();
    };
    let (opened, ()) = tokio::join!(adapter.start_session(spec.clone()), stop);
    adapter.shutdown().await;
    assert!(opened.is_err());
    assert!(
        !read_probe_log(&wire)
            .iter()
            .any(|e| e.method.as_deref() == Some("session/new"))
    );
}

#[tokio::test]
async fn acp_093_session_modes() {
    let observations = ModeEvents::default();
    let _guard = observations.listen();
    let tmp = TempTestDir::new("modes");
    for load in [false, true] {
        let ws = tmp.sub(if load { "load" } else { "resume" });
        std::fs::create_dir_all(&ws).unwrap();
        let wire = ws.join("wire.jsonl");
        let mut command = build_probe_acp_spec(&wire, Some("modes-only"), false, None, None, None);
        for (key, file) in [
            ("AURIGA_MOCK_ACP_NEW_EXTRA_FILE", "new.json"),
            ("AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE", "restore.json"),
        ] {
            command.env_overrides.insert(key.into(), file.into());
        }
        if load {
            command
                .env_overrides
                .insert("AURIGA_MOCK_UNSUPPORTED_RESUME".into(), "1".into());
        }
        let mut registry = HarnessRegistryConfig::new();
        registry.register("agy", command);
        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            registry,
            decoy_login_env(),
            WAIT,
        )
        .unwrap();
        let spec = HarnessLaunchSpec {
            harness_id: "agy".into(),
            workspace_path: ws.to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let mut fields = serde_json::json!({"configOptions":[{"category":"mode","type":"select","id":"workflow","currentValue":"b","options":[{"value":"a"},{"value":"b"}]}]});
        std::fs::write(ws.join("new.json"), fields.to_string()).unwrap();
        let mut opened = adapter.start_session(spec.clone()).await.unwrap();
        let id = opened.native_session_id.clone().unwrap();
        assert!(opened.initial_permission_mode.is_none());
        assert!(
            opened
                .session_capabilities
                .as_ref()
                .unwrap()
                .permission_modes
                .is_empty()
        );
        assert!(opened.initial_session_options.is_empty());
        if !load {
            cancel_mode_probe(&ws, &spec).await;
        }
        mode_probe_turn(&mut opened).await;
        fields["modes"] =
            serde_json::json!({"availableModes":[{"id":"legacy"}],"currentModeId":"legacy"});
        std::fs::write(ws.join("new.json"), fields.to_string()).unwrap();
        let other = adapter.start_session(spec.clone()).await.unwrap();
        assert_eq!(other.initial_permission_mode.as_deref(), Some("legacy"));
        other.handle.shutdown().await.unwrap();
        opened.handle.shutdown().await.unwrap();
        if load {
            fields["configOptions"][0]["options"] =
                serde_json::json!([{"value":"a"},{"value":"b"},{"value":"c"}]);
            fields["configOptions"][0]["currentValue"] = serde_json::json!("c");
            std::fs::write(ws.join("restore.json"), fields.to_string()).unwrap();
        }
        let mut restored = adapter.resume_session(spec, id.clone()).await.unwrap();
        assert_eq!(restored.native_session_id.as_ref(), Some(&id));
        mode_probe_turn(&mut restored).await;
        restored.handle.shutdown().await.unwrap();
        adapter.shutdown().await;
        let events = std::mem::take(&mut *observations.0.lock().unwrap());
        assert_eq!(
            events,
            [
                (2, true),
                (2, true),
                if load { (3, true) } else { (0, false) }
            ]
        );
        let entries = read_probe_log(&wire);
        assert_eq!(
            entries
                .iter()
                .filter(|e| e.method.as_deref() == Some("session/prompt"))
                .count(),
            2
        );
        assert_eq!(
            entries
                .iter()
                .filter(|e| e.method.as_deref() == Some("session/load"))
                .count(),
            usize::from(load)
        );
        for entry in entries {
            if entry.event == "spawn" {
                assert_eq!(entry.arg_count, Some(0));
            }
            assert!(
                !entry
                    .method
                    .as_deref()
                    .is_some_and(|m| m.starts_with("session/set_"))
            );
            for key in ["modeId", "configOptions", "modelId", "permissionMode"] {
                assert!(entry.params.get(key).is_none());
            }
        }
    }
}

#[path = "support/harness_audit/mod.rs"]
mod harness_audit;
