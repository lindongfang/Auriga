//! 原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）节点级单进程共享守护下行驱动适配器（L3）。
//!
//! 负责按需经 `Singleflight` 懒启动全节点唯一 1 个受管 `codex app-server --stdio` 守护进程组、
//! 固定绑定宿主机中立空目录以零持有业务工作区或 Git Worktree 句柄（绝不私加调优配置参数）、
//! 维护 `codex-thread:` 前缀跨轨隔离与多工作区按 `threadId` 零串台路由复用、
//! 通过 `thread/unsubscribe` 原生释放单写者锁并在单会话软取消超时仅注销自身路由（绝不株连共享守护）、
//! 按回合将 `localImage` 临时副本隔离至 `<data_dir>/runtime/codex-attachments/` 并延迟 30 秒解只读清理、
//! 支持共享进程崩溃时活跃回合失败与空闲会话无感静默透明 `thread/resume` 自愈、
//! 以及宿主机停机 Step 3 确定性回收全部活跃与 `Draining` 代受管进程树。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, DriverTrackWire, FileDiffChangeKind,
    HarnessCapabilities, HarnessPermissionModeWire, PlanChecklistItem, PlanChecklistItemStatus,
    PlanChecklistPayload, ReviewTargetWire, SubagentStatus, TimelineItemKind,
    TokenUsageBreakdownWire, TurnUsagePayload,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewBudget, ExternalPreviewEntry, ExternalPreviewResult,
    ExternalSessionEntry, ExternalSessionPage, HarnessConnectionHealth, HarnessElicitationDecision,
    HarnessElicitationRequest, HarnessFileDiffItem, HarnessInitialSessionConfig, HarnessLaunchSpec,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession, StartedHarnessSession,
};
use auriga_harness_driver::{
    CodexAppServerConnection, CodexAppServerLaunchConfig, CodexApprovalCallback,
    CodexApprovalDecision, CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest,
    CodexFilePatchChange, CodexMultiplexClient, CodexMultiplexConfig, CodexPatchChangeKind,
    CodexReviewTarget, CodexSandboxPolicy, CodexServerNotification, CodexThreadItem,
    CodexThreadRouteConfig, CodexThreadRouteHandle, CodexThreadTokenUsage,
    CodexTokenUsageBreakdown, CodexTurn, CodexTurnPlanStep, CodexTurnPlanStepStatus,
    CodexTurnStatus, CodexUserInputCallback, CodexUserInputParamsWire, CodexUserInputRequest,
    CollabAgentStatus, DriverElicitationDecision, DriverError, DriverErrorHint, ModelListParams,
    ModelListResult, ReviewStartParams, ThreadArchiveParams, ThreadDeleteParams, ThreadForkParams,
    ThreadListParams, ThreadReadParams, ThreadResumeParams, ThreadRevertParams, ThreadStartParams,
    ThreadUnsubscribeParams, TurnInterruptParams, TurnStartParams, TurnSteerParams,
    connect_codex_app_server, connect_codex_multiplex_client, sanitize_turn_error_message,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessSpec;
use serde_json::value::RawValue;
use tokio::sync::{Notify, OnceCell, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::blob_bridge::{
    AttachmentAccessGuard, BlobPromptBudget, CodexAttachmentTempDir,
    DEFAULT_LOCAL_IMAGE_CLEANUP_DELAY, build_codex_turn_inputs_with_attachments,
};
use crate::harness_adapter::descriptor::{
    CodexDescriptor, HarnessDescriptor, NativeLifecycle, descriptor_for,
    find_preferred_binary_in_env,
};
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, DriverTrack, HarnessDriverBackend, HarnessDriverPlugin,
    driver_questions_to_wire, harness_decision_to_driver,
};
use crate::harness_adapter::watchdog::{
    TurnIdleWatchdog, WatchdogDeadlineOutcome, WatchdogWarningTransition,
};
use crate::harness_guardrails::HarnessRuntimeStore;
use crate::logging::redact_sensitive_text;

/// Codex 原生线程标识保留前缀（与 `spi::NATIVE_TRACK_PREFIXES` 严格对齐）。
pub const CODEX_NATIVE_SESSION_PREFIX: &str = "codex-thread:";

const DEFAULT_CODEX_PERMISSION_MODE: &str = "workspace-write";
const DEFAULT_UNSUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_CODEX_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_CODEX_MODEL_LEN: usize = 256;
const MODEL_DISCOVERY_FAILURE_COOLDOWN: Duration = Duration::from_secs(30);

/// `SharedCodexDaemon` 全路由空置自动休眠默认阈值（30 分钟）。
pub(crate) const DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_mins(30);
/// 防止 `tokio::time::sleep` 内部 `Instant::now() + dur` 溢出 panic 的安全上界（30 天）。
const MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT: Duration = Duration::from_hours(720);
/// 环境变量：全路由空置自动休眠秒数（`"0"` 关闭，缺失/非法安全回退默认）。
pub(crate) const ENV_CODEX_DAEMON_IDLE_SLEEP_SECS: &str = "AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS";

/// 归一化空置休眠阈值：`None` 与零时长表示关闭自动休眠，正值钳制至安全上界。
pub(crate) fn normalize_codex_idle_sleep_timeout(timeout: Option<Duration>) -> Option<Duration> {
    match timeout {
        None => None,
        Some(d) if d.is_zero() => None,
        Some(d) => Some(d.min(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)),
    }
}

/// 从环境变量字符串解析空置休眠阈值（缺失/空白/非法值安全回退默认 1800s，`"0"` 关闭）。
pub(crate) fn parse_codex_idle_sleep_timeout_env(raw: Option<&str>) -> Option<Duration> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT);
    };
    let Ok(secs) = raw.parse::<u64>() else {
        return Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT);
    };
    normalize_codex_idle_sleep_timeout(Some(Duration::from_secs(secs)))
}

fn codex_permission_modes() -> Vec<HarnessPermissionModeWire> {
    vec![
        HarnessPermissionModeWire {
            id: "read-only".to_owned(),
            label: "read-only".to_owned(),
            description: Some("仅允许只读浏览与分析，禁止修改工作区文件".to_owned()),
            dangerous: false,
        },
        HarnessPermissionModeWire {
            id: "workspace-write".to_owned(),
            label: "workspace-write".to_owned(),
            description: Some("允许读写当前工作区目录内的文件".to_owned()),
            dangerous: false,
        },
        HarnessPermissionModeWire {
            id: "danger-full-access".to_owned(),
            label: "danger-full-access".to_owned(),
            description: Some("解除沙箱限制，允许完全文件系统与网络访问（高危）".to_owned()),
            dangerous: true,
        },
    ]
}

fn resolve_codex_turn_policy(mode_id: &str) -> Option<CodexSandboxPolicy> {
    match mode_id {
        "read-only" => Some(CodexSandboxPolicy::ReadOnly),
        "workspace-write" => Some(CodexSandboxPolicy::WorkspaceWrite),
        "danger-full-access" => Some(CodexSandboxPolicy::DangerFullAccess),
        _ => None,
    }
}

fn normalize_sandbox_mode_token(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "read-only" | "readOnly" => Some("read-only"),
        "workspace-write" | "workspaceWrite" => Some("workspace-write"),
        "danger-full-access" | "dangerFullAccess" => Some("danger-full-access"),
        _ => None,
    }
}

/// 从 `thread/start` 或 `thread/resume` 响应的 `sandbox` 原始 JSON 提取归一化受控权限档位（仅作观测态）。
fn extract_observed_sandbox_mode(raw: Option<&RawValue>) -> Option<String> {
    let raw = raw?;
    let val: serde_json::Value = serde_json::from_str(raw.get()).ok()?;
    match val {
        serde_json::Value::String(s) => normalize_sandbox_mode_token(&s).map(str::to_owned),
        serde_json::Value::Object(map) => map
            .get("type")
            .and_then(serde_json::Value::as_str)
            .or_else(|| map.get("mode").and_then(serde_json::Value::as_str))
            .and_then(normalize_sandbox_mode_token)
            .map(str::to_owned),
        _ => None,
    }
}

/// 校验并归一化建连阶段一次性透传的显式初始配置（未指定项保持 `None`，绝不补填默认覆写）。
fn normalize_initial_session_config(
    initial: &HarnessInitialSessionConfig,
) -> Result<(Option<String>, Option<String>), ContractErrorCategory> {
    let model = match initial.model.as_deref() {
        Some(raw) => {
            Some(validate_codex_config_model(raw).ok_or(ContractErrorCategory::InvalidRequest)?)
        }
        None => None,
    };
    let permission_mode = match initial.permission_mode.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if resolve_codex_turn_policy(trimmed).is_none() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };
    Ok((model, permission_mode))
}

#[derive(Clone, Debug, Default)]
struct CodexDiscoveredModels {
    models: Vec<String>,
    default_model: Option<String>,
    supported_efforts: Vec<String>,
}

fn validate_codex_reasoning_effort(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_CODEX_MODEL_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn extract_codex_models_from_list(res: &ModelListResult) -> Option<CodexDiscoveredModels> {
    let mut models = Vec::new();
    let mut default_model = None;
    let mut supported_efforts = Vec::new();
    for entry in &res.data {
        if entry.hidden == Some(true) {
            continue;
        }
        let Some(model_id) = entry.canonical_model_id() else {
            continue;
        };
        if entry.is_default == Some(true) && default_model.is_none() {
            default_model = Some(model_id.to_owned());
        }
        if !models.iter().any(|existing| existing == model_id) {
            models.push(model_id.to_owned());
        }
        if let Some(options) = &entry.supported_reasoning_efforts {
            for option in options {
                if let Some(effort_id) = option
                    .reasoning_effort
                    .as_deref()
                    .and_then(validate_codex_reasoning_effort)
                    && !supported_efforts
                        .iter()
                        .any(|existing| existing == &effort_id)
                {
                    supported_efforts.push(effort_id);
                }
            }
        }
    }
    if models.is_empty() {
        return None;
    }
    if default_model.is_none() {
        default_model = models.first().cloned();
    }
    Some(CodexDiscoveredModels {
        models,
        default_model,
        supported_efforts,
    })
}

fn lookup_env_value<'a>(map: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    if let Some(val) = map.get(key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    map.iter().find_map(|(k, v)| {
        if k.eq_ignore_ascii_case(key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        None
    })
}

/// 严格从受控注册表环境变量覆盖与 [`LoginEnvSnapshot`] 解析本机 Codex `config.toml` 路径，
/// 绝不读取宿主进程未受控全局环境变量以免污染隔离测试。
fn resolve_codex_config_toml_path(
    commands: &HarnessRegistryConfig,
    harness_id: &str,
    env_snap: &LoginEnvSnapshot,
) -> Option<PathBuf> {
    if let Some(spec) = commands.get(harness_id)
        && let Some(codex_home) = lookup_env_value(&spec.env_overrides, "CODEX_HOME")
    {
        return Some(PathBuf::from(codex_home).join("config.toml"));
    }
    let env_map = env_snap.as_env_map();
    if let Some(codex_home) = lookup_env_value(env_map, "CODEX_HOME") {
        return Some(PathBuf::from(codex_home).join("config.toml"));
    }
    #[cfg(windows)]
    let home =
        lookup_env_value(env_map, "USERPROFILE").or_else(|| lookup_env_value(env_map, "HOME"));
    #[cfg(not(windows))]
    let home = lookup_env_value(env_map, "HOME");
    home.map(|dir| PathBuf::from(dir).join(".codex").join("config.toml"))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum TomlMultilineQuote {
    Basic,
    Literal,
}

enum ConfigSection {
    TopLevel,
    Profile(String),
    Other,
}

fn validate_codex_config_model(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_CODEX_MODEL_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn strip_toml_inline_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn unquote_toml_key_segment(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    't' => out.push('\t'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push(ch);
            }
        }
        return Some(out);
    }
    if let Some(inner) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(inner.to_owned());
    }
    Some(trimmed.to_owned())
}

fn parse_toml_dotted_segments(raw: &str) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in raw.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '.' => {
                segments.push(unquote_toml_key_segment(&raw[start..idx])?);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if in_double || in_single {
        return None;
    }
    segments.push(unquote_toml_key_segment(&raw[start..])?);
    Some(segments)
}

fn parse_toml_section_header(line: &str) -> Option<ConfigSection> {
    let no_comment = strip_toml_inline_comment(line).trim();
    if !no_comment.starts_with('[') || no_comment.starts_with("[[") {
        return None;
    }
    let inner = no_comment.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(ConfigSection::Other);
    }
    let Some(segments) = parse_toml_dotted_segments(inner) else {
        return Some(ConfigSection::Other);
    };
    if segments.len() == 2 && segments[0] == "profiles" && !segments[1].is_empty() {
        Some(ConfigSection::Profile(segments[1].clone()))
    } else {
        Some(ConfigSection::Other)
    }
}

fn parse_toml_single_line_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim_start();
    if trimmed.starts_with("\"\"\"") || trimmed.starts_with("'''") {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let chars = rest.char_indices();
        let mut escaped = false;
        for (idx, ch) in chars {
            if escaped {
                match ch {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                let tail = rest[idx + 1..].trim();
                if tail.is_empty() || tail.starts_with('#') {
                    return Some(out);
                }
                return None;
            } else {
                out.push(ch);
            }
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('\'')
        && let Some(end_idx) = rest.find('\'')
    {
        let tail = rest[end_idx + 1..].trim();
        if tail.is_empty() || tail.starts_with('#') {
            return Some(rest[..end_idx].to_owned());
        }
    }
    None
}

fn advance_multiline_quote_state(
    mut state: Option<TomlMultilineQuote>,
    line: &str,
) -> Option<TomlMultilineQuote> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    while i < bytes.len() {
        match state {
            Some(TomlMultilineQuote::Basic) => {
                if escaped {
                    escaped = false;
                    i += 1;
                } else if bytes[i] == b'\\' {
                    escaped = true;
                    i += 1;
                } else if bytes[i..].starts_with(b"\"\"\"") {
                    state = None;
                    i += 3;
                } else {
                    i += 1;
                }
            }
            Some(TomlMultilineQuote::Literal) => {
                if bytes[i..].starts_with(b"'''") {
                    state = None;
                    i += 3;
                } else {
                    i += 1;
                }
            }
            None => {
                if in_double {
                    if escaped {
                        escaped = false;
                    } else if bytes[i] == b'\\' {
                        escaped = true;
                    } else if bytes[i] == b'"' {
                        in_double = false;
                    }
                    i += 1;
                } else if in_single {
                    if bytes[i] == b'\'' {
                        in_single = false;
                    }
                    i += 1;
                } else if bytes[i] == b'#' {
                    break;
                } else if bytes[i..].starts_with(b"\"\"\"") {
                    state = Some(TomlMultilineQuote::Basic);
                    i += 3;
                } else if bytes[i..].starts_with(b"'''") {
                    state = Some(TomlMultilineQuote::Literal);
                    i += 3;
                } else if bytes[i] == b'"' {
                    in_double = true;
                    i += 1;
                } else if bytes[i] == b'\'' {
                    in_single = true;
                    i += 1;
                } else {
                    i += 1;
                }
            }
        }
    }
    state
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct CodexLocalConfigDefaults {
    model: Option<String>,
    sandbox_mode: Option<String>,
}

fn validate_codex_config_sandbox_mode(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if resolve_codex_turn_policy(trimmed).is_some() {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// 仅从 Codex `config.toml` 提取非敏感 `model` 与 `sandbox_mode` 配置（支持顶层 `profile` 对应的 `[profiles.<name>]`）。
///
/// 严禁解析、保存或暴露任何凭据、Token、Key 或 Provider 敏感字段。
fn extract_codex_config_defaults_from_toml(content: &str) -> CodexLocalConfigDefaults {
    let text = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut section = ConfigSection::TopLevel;
    let mut multiline_state: Option<TomlMultilineQuote> = None;
    let mut top_level_model: Option<String> = None;
    let mut top_level_sandbox_mode: Option<String> = None;
    let mut active_profile: Option<String> = None;
    let mut profile_model: Option<String> = None;
    let mut profile_sandbox_mode: Option<String> = None;

    for raw_line in text.lines() {
        if multiline_state.is_some() {
            multiline_state = advance_multiline_quote_state(multiline_state, raw_line);
            continue;
        }
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(next_section) = parse_toml_section_header(trimmed) {
            section = next_section;
            continue;
        }
        multiline_state = advance_multiline_quote_state(None, raw_line);

        let Some((raw_key, raw_val)) = trimmed.split_once('=') else {
            continue;
        };
        let Some(key) = unquote_toml_key_segment(raw_key) else {
            continue;
        };
        match &section {
            ConfigSection::TopLevel => {
                if key == "profile" {
                    if let Some(parsed) = parse_toml_single_line_string(raw_val)
                        && let Some(valid) = validate_codex_config_model(&parsed)
                    {
                        active_profile = Some(valid);
                    }
                } else if key == "model" {
                    if let Some(parsed) = parse_toml_single_line_string(raw_val)
                        && let Some(valid) = validate_codex_config_model(&parsed)
                    {
                        top_level_model = Some(valid);
                    }
                } else if key == "sandbox_mode"
                    && let Some(parsed) = parse_toml_single_line_string(raw_val)
                    && let Some(valid) = validate_codex_config_sandbox_mode(&parsed)
                {
                    top_level_sandbox_mode = Some(valid);
                }
            }
            ConfigSection::Profile(name) if active_profile.as_deref() == Some(name.as_str()) => {
                if key == "model" {
                    if let Some(parsed) = parse_toml_single_line_string(raw_val)
                        && let Some(valid) = validate_codex_config_model(&parsed)
                    {
                        profile_model = Some(valid);
                    }
                } else if key == "sandbox_mode"
                    && let Some(parsed) = parse_toml_single_line_string(raw_val)
                    && let Some(valid) = validate_codex_config_sandbox_mode(&parsed)
                {
                    profile_sandbox_mode = Some(valid);
                }
            }
            ConfigSection::Profile(_) | ConfigSection::Other => {}
        }
    }

    CodexLocalConfigDefaults {
        model: profile_model.or(top_level_model),
        sandbox_mode: profile_sandbox_mode.or(top_level_sandbox_mode),
    }
}

fn read_codex_local_config_defaults(path: &Path) -> CodexLocalConfigDefaults {
    let Ok(file) = std::fs::File::open(path) else {
        return CodexLocalConfigDefaults::default();
    };
    let mut buf = Vec::new();
    if file
        .take(MAX_CODEX_CONFIG_BYTES)
        .read_to_end(&mut buf)
        .is_err()
    {
        return CodexLocalConfigDefaults::default();
    }
    let Ok(text) = String::from_utf8(buf) else {
        return CodexLocalConfigDefaults::default();
    };
    extract_codex_config_defaults_from_toml(&text)
}

fn merge_codex_models(
    discovered: Option<&CodexDiscoveredModels>,
    local_config_model: Option<String>,
) -> (Vec<String>, Option<String>) {
    let (mut models, mut default_model) = match discovered {
        Some(found) if !found.models.is_empty() => (
            found.models.clone(),
            found
                .default_model
                .clone()
                .or_else(|| found.models.first().cloned()),
        ),
        _ => (Vec::new(), None),
    };

    if let Some(cfg_model) = local_config_model.and_then(|m| validate_codex_config_model(&m)) {
        if !models.iter().any(|existing| existing == &cfg_model) {
            models.insert(0, cfg_model.clone());
        }
        default_model = Some(cfg_model);
    }

    (models, default_model)
}

static NEXT_CODEX_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static NEXT_CODEX_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static NEXT_CODEX_EMPTY_CWD_SEQ: AtomicU64 = AtomicU64::new(1);

/// 幂等为原生 Codex `threadId` 加上 `codex-thread:` 前缀。
#[must_use]
pub fn encode_codex_native_id(raw_thread_id: &str) -> String {
    let trimmed = raw_thread_id.trim();
    if trimmed.starts_with(CODEX_NATIVE_SESSION_PREFIX) {
        trimmed.to_owned()
    } else {
        format!("{CODEX_NATIVE_SESSION_PREFIX}{trimmed}")
    }
}

/// 幂等剥离 `codex-thread:` 前缀还原底层 `threadId`。
#[must_use]
pub fn decode_codex_native_id(native_session_id: &str) -> &str {
    let trimmed = native_session_id.trim();
    trimmed
        .strip_prefix(CODEX_NATIVE_SESSION_PREFIX)
        .unwrap_or(trimmed)
}

/// 依据登录环境与显式注册表静态解析可执行的 Codex 原生启动配置（Windows 优先解析 `.exe`）。
#[must_use]
pub fn resolve_codex_native_command(
    commands: &HarnessRegistryConfig,
    harness_id: &str,
    login_env: &LoginEnvSnapshot,
) -> Option<crate::harness_adapter::HarnessCommandSpec> {
    if let Some(mut spec) = commands.get(harness_id).cloned() {
        if spec.program.components().count() <= 1
            && let Some(raw_name) = spec.program.to_str()
            && let Some(resolved) = find_preferred_binary_in_env(raw_name, login_env)
        {
            spec.program = resolved;
        }
        return Some(spec);
    }
    descriptor_for(harness_id)
        .detect_command(commands, login_env)
        .ok()
        .flatten()
}

/// 依据 `blobs_dir` 解析守护进程中立空目录 `<data_dir>/runtime/codex-empty-cwd`（含相对路径兜底）。
fn resolve_neutral_empty_cwd_from_blobs(blobs_dir: Option<&Path>) -> Option<PathBuf> {
    let blobs = blobs_dir?;
    let abs_blobs = if blobs.is_absolute() {
        blobs.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(blobs)
    };
    let data_dir = abs_blobs.parent().filter(|p| !p.as_os_str().is_empty())?;
    Some(data_dir.join("runtime").join("codex-empty-cwd"))
}

struct InFlightOpGate {
    ops: AtomicUsize,
    activity_epoch: AtomicU64,
    notify: Notify,
}

impl InFlightOpGate {
    fn new() -> Self {
        Self {
            ops: AtomicUsize::new(0),
            activity_epoch: AtomicU64::new(0),
            notify: Notify::new(),
        }
    }

    fn count(&self) -> usize {
        self.ops.load(Ordering::Acquire)
    }

    fn activity_epoch(&self) -> u64 {
        self.activity_epoch.load(Ordering::Acquire)
    }

    fn acquire_lease(self: &Arc<Self>) -> DaemonOpLease {
        self.ops.fetch_add(1, Ordering::AcqRel);
        self.activity_epoch.fetch_add(1, Ordering::AcqRel);
        self.notify.notify_waiters();
        DaemonOpLease {
            gate: Arc::clone(self),
        }
    }

    fn notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.notify.notified()
    }
}

struct SharedDaemonInstance {
    id: u64,
    command_generation: u64,
    client: CodexMultiplexClient,
    op_gate: Arc<InFlightOpGate>,
    draining_cancel: CancellationToken,
    idle_watcher_spawned: AtomicBool,
    draining: AtomicBool,
    retired: AtomicBool,
    shutdown_started: AtomicBool,
    shutdown_once: OnceCell<()>,
}

impl SharedDaemonInstance {
    fn new(id: u64, command_generation: u64, client: CodexMultiplexClient) -> Self {
        Self {
            id,
            command_generation,
            client,
            op_gate: Arc::new(InFlightOpGate::new()),
            draining_cancel: CancellationToken::new(),
            idle_watcher_spawned: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            retired: AtomicBool::new(false),
            shutdown_started: AtomicBool::new(false),
            shutdown_once: OnceCell::new(),
        }
    }

    fn is_reusable_for(&self, expected_generation: u64) -> bool {
        self.command_generation == expected_generation
            && !self.retired.load(Ordering::Acquire)
            && !self.draining.load(Ordering::Acquire)
            && !self.shutdown_started.load(Ordering::Acquire)
    }

    fn is_shutdown_started(&self) -> bool {
        self.shutdown_started.load(Ordering::Acquire)
    }

    fn in_flight_ops(&self) -> usize {
        self.op_gate.count()
    }

    async fn shutdown_once(&self) {
        self.shutdown_started.store(true, Ordering::Release);
        let () = self
            .shutdown_once
            .get_or_init(|| async {
                let _ = self.client.shutdown().await;
            })
            .await;
    }
}

/// 保护在途操作与 `unregister() -> thread/unsubscribe()` 窗口不被 `Draining` 提前强杀的 RAII 租约。
struct DaemonOpLease {
    gate: Arc<InFlightOpGate>,
}

impl DaemonOpLease {
    /// 对给定实例原子递增在途操作计数并构造租约（必须优先于或替代空窗口操作获取）。
    fn acquire_existing(instance: &Arc<SharedDaemonInstance>) -> Self {
        instance.op_gate.acquire_lease()
    }
}

impl Drop for DaemonOpLease {
    fn drop(&mut self) {
        let prev = self.gate.ops.fetch_sub(1, Ordering::AcqRel);
        if prev <= 1 {
            self.gate.notify.notify_waiters();
        }
    }
}

struct ConnectingFlight {
    generation: u64,
    cancel: CancellationToken,
    done_tx: watch::Sender<Option<Result<(), ContractErrorCategory>>>,
}

struct ConnectFlightGuard {
    daemon: Arc<SharedCodexDaemon>,
    flight: Arc<ConnectingFlight>,
    armed: bool,
}

impl ConnectFlightGuard {
    fn new(daemon: Arc<SharedCodexDaemon>, flight: Arc<ConnectingFlight>) -> Self {
        Self {
            daemon,
            flight,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ConnectFlightGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut guard) = self.daemon.inner.lock()
            && guard
                .connecting
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &self.flight))
        {
            guard.connecting = None;
        }
        let _ = self
            .flight
            .done_tx
            .send(Some(Err(ContractErrorCategory::InternalUnavailable)));
    }
}

struct DaemonInner {
    active: Option<Arc<SharedDaemonInstance>>,
    connecting: Option<Arc<ConnectingFlight>>,
    draining: HashMap<u64, Arc<SharedDaemonInstance>>,
    command_generation: u64,
    idle_sleep_timeout: Option<Duration>,
    shutting_down: bool,
    next_instance_id: u64,
}

impl DaemonInner {
    fn new() -> Self {
        Self {
            active: None,
            connecting: None,
            draining: HashMap::new(),
            command_generation: 0,
            idle_sleep_timeout: Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT),
            shutting_down: false,
            next_instance_id: 1,
        }
    }
}

enum AcquireStep {
    Reused(Arc<SharedDaemonInstance>, DaemonOpLease),
    Wait(
        Arc<ConnectingFlight>,
        watch::Receiver<Option<Result<(), ContractErrorCategory>>>,
    ),
    BecomeLeader(Arc<ConnectingFlight>, u64),
}

struct SharedCodexDaemon {
    inner: Mutex<DaemonInner>,
    drain_tasks: Mutex<Vec<JoinHandle<()>>>,
    idle_config_notify: Arc<Notify>,
    shutdown_cancel: CancellationToken,
    fallback_empty_cwd: OnceLock<PathBuf>,
}

impl Drop for SharedCodexDaemon {
    fn drop(&mut self) {
        self.cancel_now();
        // 必须先取出并销毁全部活跃与 Draining 实例以强杀进程树、释放 Windows 目录句柄，再清理后备目录。
        let instances = self.take_all_instances_for_drop();
        drop(instances);
        if let Some(dir) = self.fallback_empty_cwd.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl SharedCodexDaemon {
    fn new() -> Self {
        Self {
            inner: Mutex::new(DaemonInner::new()),
            drain_tasks: Mutex::new(Vec::new()),
            idle_config_notify: Arc::new(Notify::new()),
            shutdown_cancel: CancellationToken::new(),
            fallback_empty_cwd: OnceLock::new(),
        }
    }

    fn idle_sleep_timeout(&self) -> Option<Duration> {
        self.inner.lock().ok().and_then(|g| g.idle_sleep_timeout)
    }

    fn current_generation(&self) -> u64 {
        self.inner.lock().map_or(0, |g| g.command_generation)
    }

    fn set_idle_sleep_timeout(self: &Arc<Self>, timeout: Option<Duration>) {
        let normalized = normalize_codex_idle_sleep_timeout(timeout);
        let active_to_watch = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.idle_sleep_timeout = normalized;
            if normalized.is_some() {
                guard.active.as_ref().map(Arc::clone)
            } else {
                None
            }
        };
        if let Some(active) = active_to_watch {
            self.ensure_idle_sleep_watcher(active);
        }
        self.idle_config_notify.notify_waiters();
    }

    fn is_shutting_down(&self) -> bool {
        self.shutdown_cancel.is_cancelled() || self.inner.lock().map_or(true, |g| g.shutting_down)
    }

    fn cancel_now(&self) {
        self.shutdown_cancel.cancel();
        if let Ok(mut guard) = self.inner.lock() {
            guard.shutting_down = true;
            if let Some(ref active) = guard.active {
                active.draining_cancel.cancel();
            }
            for inst in guard.draining.values() {
                inst.draining_cancel.cancel();
            }
            if let Some(flight) = guard.connecting.take() {
                flight.cancel.cancel();
                let _ = flight
                    .done_tx
                    .send(Some(Err(ContractErrorCategory::InternalUnavailable)));
            }
        }
    }

    fn take_all_instances_for_drop(&self) -> Vec<Arc<SharedDaemonInstance>> {
        let mut all = Vec::new();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(active) = guard.active.take() {
                active.draining_cancel.cancel();
                active.shutdown_started.store(true, Ordering::Release);
                all.push(active);
            }
            for (_, inst) in guard.draining.drain() {
                inst.draining_cancel.cancel();
                inst.shutdown_started.store(true, Ordering::Release);
                all.push(inst);
            }
        }
        all
    }

    fn resolve_or_create_empty_cwd(
        &self,
        blobs_dir: Option<&Path>,
    ) -> Result<PathBuf, ContractErrorCategory> {
        let dir = if let Some(preferred) = resolve_neutral_empty_cwd_from_blobs(blobs_dir) {
            preferred
        } else {
            self.fallback_empty_cwd
                .get_or_init(|| {
                    let seq = NEXT_CODEX_EMPTY_CWD_SEQ.fetch_add(1, Ordering::Relaxed);
                    std::env::temp_dir().join(format!(
                        "auriga-codex-empty-cwd-{}-{seq}",
                        std::process::id()
                    ))
                })
                .clone()
        };
        std::fs::create_dir_all(&dir).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(canonicalize_workspace_path(&dir).unwrap_or(dir))
    }

    fn record_drain_task(&self, handle: JoinHandle<()>) {
        if let Ok(mut guard) = self.drain_tasks.lock() {
            guard.retain(|h| !h.is_finished());
            guard.push(handle);
        }
    }

    fn spawn_drain_task(self: &Arc<Self>, instance: Arc<SharedDaemonInstance>) {
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            let weak = Arc::downgrade(self);
            let handle = rt.spawn(drain_instance(weak, instance));
            self.record_drain_task(handle);
        }
    }

    fn ensure_idle_sleep_watcher(self: &Arc<Self>, instance: Arc<SharedDaemonInstance>) {
        if self.shutdown_cancel.is_cancelled()
            || instance.draining_cancel.is_cancelled()
            || instance.draining.load(Ordering::Acquire)
            || instance.retired.load(Ordering::Acquire)
            || instance.is_shutdown_started()
        {
            return;
        }
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if !instance.idle_watcher_spawned.swap(true, Ordering::AcqRel) {
            let weak = Arc::downgrade(self);
            let handle = rt.spawn(watch_active_idle_sleep(weak, instance));
            self.record_drain_task(handle);
        }
    }

    /// 若实例仍处于纯净全空置状态（`active_route_count == 0 && in_flight_ops == 0` 且活动纪元未变），
    /// 则在互斥锁内将其原子切出至 `draining` 并启动排空回收。返回 `true` 表示监督任务应退出。
    fn try_sleep_idle_active_instance(
        self: &Arc<Self>,
        instance: &Arc<SharedDaemonInstance>,
        expected_epoch: u64,
    ) -> bool {
        let moved = {
            let Ok(mut guard) = self.inner.lock() else {
                return true;
            };
            if guard.shutting_down {
                return true;
            }
            if guard
                .active
                .as_ref()
                .is_none_or(|cur| cur.id != instance.id)
            {
                return true;
            }
            if guard.idle_sleep_timeout.is_none() {
                return false;
            }
            if instance.client.active_route_count() != 0
                || instance.in_flight_ops() != 0
                || instance.op_gate.activity_epoch() != expected_epoch
            {
                return false;
            }
            let Some(inst) = guard.active.take() else {
                return true;
            };
            Self::move_to_draining_locked(&mut guard, Arc::clone(&inst)).then_some(inst)
        };
        if let Some(inst) = moved {
            self.spawn_drain_task(inst);
        }
        true
    }

    fn move_to_draining_locked(
        guard: &mut DaemonInner,
        instance: Arc<SharedDaemonInstance>,
    ) -> bool {
        instance.draining.store(true, Ordering::Release);
        instance.draining_cancel.cancel();
        let id = instance.id;
        if guard.draining.contains_key(&id) {
            return false;
        }
        guard.draining.insert(id, instance);
        true
    }

    fn bump_codex_generation(self: &Arc<Self>) {
        let moved_active = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.command_generation = guard.command_generation.wrapping_add(1);
            if let Some(flight) = guard.connecting.take() {
                flight.cancel.cancel();
                let _ = flight
                    .done_tx
                    .send(Some(Err(ContractErrorCategory::InternalUnavailable)));
            }
            if let Some(active) = guard.active.take() {
                let inserted = Self::move_to_draining_locked(&mut guard, Arc::clone(&active));
                inserted.then_some(active)
            } else {
                None
            }
        };
        if let Some(old_active) = moved_active {
            self.spawn_drain_task(old_active);
        }
    }

    /// 将指定实例标记为 `Draining`（若仍为 `active` 则切出并启动排空任务）。
    fn mark_instance_draining(self: &Arc<Self>, instance: &Arc<SharedDaemonInstance>) {
        let moved = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            instance.draining.store(true, Ordering::Release);
            if guard
                .active
                .as_ref()
                .is_some_and(|cur| cur.id == instance.id)
            {
                let taken = guard.active.take();
                if let Some(inst) = taken {
                    Self::move_to_draining_locked(&mut guard, Arc::clone(&inst)).then_some(inst)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(inst) = moved {
            self.spawn_drain_task(inst);
        }
    }

    /// 标记崩溃/失活实例退役：从 `active` 摘除并移入 `draining` 排空回收，绝不跳过 `shutdown_once()`。
    fn retire_dead_instance(self: &Arc<Self>, instance: &Arc<SharedDaemonInstance>) {
        instance.retired.store(true, Ordering::Release);
        self.mark_instance_draining(instance);
    }

    fn remove_drained_instance(&self, instance_id: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.draining.remove(&instance_id);
        }
    }

    fn next_acquire_step(&self) -> Result<AcquireStep, ContractErrorCategory> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if guard.shutting_down {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        let current_gen = guard.command_generation;
        if let Some(ref active) = guard.active
            && active.is_reusable_for(current_gen)
        {
            let lease = DaemonOpLease::acquire_existing(active);
            return Ok(AcquireStep::Reused(Arc::clone(active), lease));
        }
        if let Some(ref flight) = guard.connecting
            && flight.generation == current_gen
            && !flight.cancel.is_cancelled()
        {
            let rx = flight.done_tx.subscribe();
            return Ok(AcquireStep::Wait(Arc::clone(flight), rx));
        }
        let (done_tx, _) = watch::channel(None);
        let flight = Arc::new(ConnectingFlight {
            generation: current_gen,
            cancel: self.shutdown_cancel.child_token(),
            done_tx,
        });
        guard.connecting = Some(Arc::clone(&flight));
        Ok(AcquireStep::BecomeLeader(flight, current_gen))
    }

    async fn wait_connecting_flight(
        &self,
        runtime: &DriverRuntimeConfig,
        flight: &ConnectingFlight,
        rx: &mut watch::Receiver<Option<Result<(), ContractErrorCategory>>>,
    ) -> Result<(), ContractErrorCategory> {
        let wait_res = tokio::select! {
            biased;
            () = self.shutdown_cancel.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            () = runtime.shutdown_token.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            () = flight.cancel.cancelled() => Ok(None),
            changed = rx.wait_for(Option::is_some) => match changed {
                Ok(v) => Ok(*v),
                Err(_) => Err(ContractErrorCategory::InternalUnavailable),
            }
        }?;
        match wait_res {
            Some(Ok(())) | None => Ok(()),
            Some(Err(err)) => Err(err),
        }
    }

    async fn connect_as_leader<F, Fut>(
        self: &Arc<Self>,
        runtime: &DriverRuntimeConfig,
        flight: Arc<ConnectingFlight>,
        leader_gen: u64,
        build_cfg: &F,
    ) -> Result<Option<(Arc<SharedDaemonInstance>, DaemonOpLease)>, ContractErrorCategory>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<CodexMultiplexConfig, ContractErrorCategory>>,
    {
        let mut guard_drop = ConnectFlightGuard::new(Arc::clone(self), Arc::clone(&flight));
        let connect_res = tokio::select! {
            biased;
            () = self.shutdown_cancel.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            () = runtime.shutdown_token.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            () = flight.cancel.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            res = async {
                let cfg = build_cfg().await?;
                connect_codex_multiplex_client(Arc::clone(&runtime.registry), cfg)
                    .await
                    .map_err(|err| map_codex_driver_error(&err))
            } => res,
        };

        let client = match connect_res {
            Ok(c) => c,
            Err(err) => {
                if let Ok(mut guard) = self.inner.lock()
                    && guard
                        .connecting
                        .as_ref()
                        .is_some_and(|cur| Arc::ptr_eq(cur, &flight))
                {
                    guard.connecting = None;
                }
                guard_drop.disarm();
                let stale_or_cancelled = flight.cancel.is_cancelled()
                    && !self.shutdown_cancel.is_cancelled()
                    && !runtime.shutdown_token.is_cancelled();
                if stale_or_cancelled {
                    let _ = flight.done_tx.send(Some(Ok(())));
                    return Ok(None);
                }
                let _ = flight.done_tx.send(Some(Err(err)));
                return Err(err);
            }
        };

        let (commit, idle_sleep_enabled) = {
            let Ok(mut guard) = self.inner.lock() else {
                let _ = client.shutdown().await;
                return Err(ContractErrorCategory::InternalUnavailable);
            };
            if guard
                .connecting
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &flight))
            {
                guard.connecting = None;
            }
            let enabled = guard.idle_sleep_timeout.is_some();
            let res = if guard.shutting_down {
                Err((true, client))
            } else if guard.command_generation != leader_gen {
                Err((false, client))
            } else {
                let inst_id = guard.next_instance_id;
                guard.next_instance_id = guard.next_instance_id.wrapping_add(1);
                let instance = Arc::new(SharedDaemonInstance::new(inst_id, leader_gen, client));
                let lease = DaemonOpLease::acquire_existing(&instance);
                guard.active = Some(Arc::clone(&instance));
                Ok((instance, lease))
            };
            (res, enabled)
        };

        guard_drop.disarm();
        match commit {
            Ok((instance, lease)) => {
                if idle_sleep_enabled {
                    self.ensure_idle_sleep_watcher(Arc::clone(&instance));
                }
                let _ = flight.done_tx.send(Some(Ok(())));
                Ok(Some((instance, lease)))
            }
            Err((is_shutting_down, stale_client)) => {
                let _ = stale_client.shutdown().await;
                if is_shutting_down {
                    let _ = flight
                        .done_tx
                        .send(Some(Err(ContractErrorCategory::InternalUnavailable)));
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
                // 建连期间配置已切换至新代：通知并发等待者随自己重入下一代。
                let _ = flight.done_tx.send(Some(Ok(())));
                Ok(None)
            }
        }
    }

    async fn acquire_lease<F, Fut>(
        self: &Arc<Self>,
        runtime: &DriverRuntimeConfig,
        build_cfg: F,
    ) -> Result<(Arc<SharedDaemonInstance>, DaemonOpLease, bool), ContractErrorCategory>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<CodexMultiplexConfig, ContractErrorCategory>>,
    {
        loop {
            if self.shutdown_cancel.is_cancelled() || runtime.shutdown_token.is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }

            match self.next_acquire_step()? {
                AcquireStep::Reused(inst, lease) => return Ok((inst, lease, true)),
                AcquireStep::Wait(flight, mut rx) => {
                    self.wait_connecting_flight(runtime, &flight, &mut rx)
                        .await?;
                }
                AcquireStep::BecomeLeader(flight, leader_gen) => {
                    if let Some((instance, lease)) = self
                        .connect_as_leader(runtime, flight, leader_gen, &build_cfg)
                        .await?
                    {
                        return Ok((instance, lease, false));
                    }
                }
            }
        }
    }

    async fn shutdown(&self) {
        self.cancel_now();
        let instances = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.shutting_down = true;
            let mut list = Vec::new();
            if let Some(active) = guard.active.take() {
                active.draining_cancel.cancel();
                list.push(active);
            }
            for (_, inst) in guard.draining.drain() {
                inst.draining_cancel.cancel();
                list.push(inst);
            }
            list
        };
        for inst in instances {
            inst.shutdown_once().await;
        }
        loop {
            let tasks = self
                .drain_tasks
                .lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if tasks.is_empty() {
                break;
            }
            for handle in tasks {
                let _ = handle.await;
            }
        }
        if let Some(dir) = self.fallback_empty_cwd.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

async fn watch_active_idle_sleep(
    weak_daemon: Weak<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
) {
    let mut route_rx = instance.client.subscribe_active_route_count();
    loop {
        let Some(daemon) = weak_daemon.upgrade() else {
            return;
        };
        if daemon.shutdown_cancel.is_cancelled()
            || instance.draining_cancel.is_cancelled()
            || instance.draining.load(Ordering::Acquire)
            || instance.retired.load(Ordering::Acquire)
            || instance.is_shutdown_started()
        {
            return;
        }
        let shutdown_cancel = daemon.shutdown_cancel.clone();
        let draining_cancel = instance.draining_cancel.clone();
        let cfg_notify = Arc::clone(&daemon.idle_config_notify);
        let timeout = daemon.idle_sleep_timeout();

        // 先注册全部异步通知再读取状态快照，并在进入 .await 前释放 Arc<SharedCodexDaemon> 防止阻塞 Drop。
        let op_notified = instance.op_gate.notified();
        tokio::pin!(op_notified);
        op_notified.as_mut().enable();

        let cfg_notified = cfg_notify.notified();
        tokio::pin!(cfg_notified);
        cfg_notified.as_mut().enable();

        let route_count = *route_rx.borrow_and_update();
        let in_flight = instance.in_flight_ops();
        let epoch = instance.op_gate.activity_epoch();
        drop(daemon);

        let Some(sleep_dur) = timeout else {
            tokio::select! {
                biased;
                () = shutdown_cancel.cancelled() => return,
                () = draining_cancel.cancelled() => return,
                () = &mut cfg_notified => {}
            }
            continue;
        };

        if route_count > 0 || in_flight > 0 {
            tokio::select! {
                biased;
                () = shutdown_cancel.cancelled() => return,
                () = draining_cancel.cancelled() => return,
                res = route_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                () = &mut op_notified => {}
                () = &mut cfg_notified => {}
            }
            continue;
        }

        let sleep = tokio::time::sleep(sleep_dur);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            () = shutdown_cancel.cancelled() => return,
            () = draining_cancel.cancelled() => return,
            res = route_rx.changed() => {
                if res.is_err() {
                    return;
                }
            }
            () = &mut op_notified => {}
            () = &mut cfg_notified => {}
            () = &mut sleep => {
                let Some(daemon) = weak_daemon.upgrade() else {
                    return;
                };
                if daemon.try_sleep_idle_active_instance(&instance, epoch) {
                    return;
                }
            }
        }
    }
}

async fn drain_instance(weak_daemon: Weak<SharedCodexDaemon>, instance: Arc<SharedDaemonInstance>) {
    let mut route_rx = instance.client.subscribe_active_route_count();
    loop {
        let Some(daemon) = weak_daemon.upgrade() else {
            instance.shutdown_once().await;
            return;
        };
        let cancel = daemon.shutdown_cancel.clone();
        // 先注册 Notify 与刷新 watch 版本，再读取原子计数，防止最后租约释放造成丢唤醒。
        let notified = instance.op_gate.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let _ = route_rx.borrow_and_update();

        let route_count = instance.client.active_route_count();
        let in_flight = instance.in_flight_ops();
        if route_count == 0 && in_flight == 0 {
            instance.shutdown_once().await;
            daemon.remove_drained_instance(instance.id);
            return;
        }
        drop(daemon);

        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                instance.shutdown_once().await;
                if let Some(d) = weak_daemon.upgrade() {
                    d.remove_drained_instance(instance.id);
                }
                return;
            }
            res = route_rx.changed() => {
                if res.is_err() && instance.in_flight_ops() == 0 {
                    instance.shutdown_once().await;
                    if let Some(d) = weak_daemon.upgrade() {
                        d.remove_drained_instance(instance.id);
                    }
                    return;
                }
            }
            () = &mut notified => {}
        }
    }
}

/// 原生 `codex app-server` 协议节点级共享守护下行后端实现。
pub struct CodexAppServerBackend {
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    daemon: Arc<SharedCodexDaemon>,
    discovered_models: Arc<RwLock<Option<CodexDiscoveredModels>>>,
    model_refresh_lock: Arc<tokio::sync::Mutex<()>>,
    last_model_discovery_failure: Arc<Mutex<Option<(u64, Instant)>>>,
    local_image_cleanup_delay: Arc<Mutex<Duration>>,
}

impl CodexAppServerBackend {
    /// 创建共享命令注册表的原生 Codex App Server 后端。
    #[must_use]
    pub fn new(commands: Arc<RwLock<HarnessRegistryConfig>>) -> Self {
        Self {
            commands,
            daemon: Arc::new(SharedCodexDaemon::new()),
            discovered_models: Arc::new(RwLock::new(None)),
            model_refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            last_model_discovery_failure: Arc::new(Mutex::new(None)),
            local_image_cleanup_delay: Arc::new(Mutex::new(DEFAULT_LOCAL_IMAGE_CLEANUP_DELAY)),
        }
    }

    /// 配置回合结束后清理 `localImage` 临时副本的延迟时间（默认 30 秒，测试可缩时）。
    pub(crate) fn set_local_image_cleanup_delay(&self, delay: Duration) {
        if let Ok(mut guard) = self.local_image_cleanup_delay.lock() {
            *guard = delay;
        }
    }

    fn current_local_image_cleanup_delay(&self) -> Duration {
        self.local_image_cleanup_delay
            .lock()
            .map_or(DEFAULT_LOCAL_IMAGE_CLEANUP_DELAY, |g| *g)
    }

    /// 配置共享守护全路由空置自动休眠阈值（`None` 或 `Duration::ZERO` 关闭自动休眠）。
    pub fn set_idle_sleep_timeout(&self, timeout: Option<Duration>) {
        self.daemon.set_idle_sleep_timeout(timeout);
    }

    /// 查询当前生效的全路由空置自动休眠阈值（`None` 表示已关闭）。
    #[must_use]
    pub fn idle_sleep_timeout(&self) -> Option<Duration> {
        self.daemon.idle_sleep_timeout()
    }
    async fn refresh_discovered_models_nonblocking(
        &self,
        client: &CodexMultiplexClient,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), ContractErrorCategory> {
        let timeout = runtime.request_timeout.min(Duration::from_secs(2));
        let params = ModelListParams::default();
        let outcome = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            res = tokio::time::timeout(timeout, client.model_list(&params)) => res,
        };
        if let Ok(Ok(page)) = outcome
            && let Some(discovered) = extract_codex_models_from_list(&page)
        {
            self.store_discovered_models(discovered);
        }
        Ok(())
    }

    async fn refresh_probe_models_nonblocking(
        &self,
        conn: &CodexAppServerConnection,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), ContractErrorCategory> {
        let timeout = runtime.request_timeout.min(Duration::from_secs(2));
        let params = ModelListParams::default();
        let outcome = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            res = tokio::time::timeout(timeout, conn.model_list(&params)) => res,
        };
        if let Ok(Ok(page)) = outcome
            && let Some(discovered) = extract_codex_models_from_list(&page)
        {
            self.store_discovered_models(discovered);
        }
        Ok(())
    }

    fn store_discovered_models(&self, discovered: CodexDiscoveredModels) {
        if let Ok(mut guard) = self.discovered_models.write() {
            *guard = Some(discovered);
        }
        if let Ok(mut guard) = self.last_model_discovery_failure.lock() {
            *guard = None;
        }
    }

    fn has_discovered_models(&self) -> bool {
        self.discovered_models
            .read()
            .is_ok_and(|guard| guard.as_ref().is_some_and(|m| !m.models.is_empty()))
    }

    fn is_in_model_discovery_cooldown(&self, current_gen: u64) -> bool {
        self.last_model_discovery_failure
            .lock()
            .ok()
            .and_then(|guard| *guard)
            .is_some_and(|(failed_gen, failed_at)| {
                failed_gen == current_gen && failed_at.elapsed() < MODEL_DISCOVERY_FAILURE_COOLDOWN
            })
    }

    fn record_model_discovery_failure(&self, failed_gen: u64) {
        if let Ok(mut guard) = self.last_model_discovery_failure.lock() {
            *guard = Some((failed_gen, Instant::now()));
        }
    }

    fn resolve_local_config_defaults(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> CodexLocalConfigDefaults {
        let Some(path) = self
            .commands
            .read()
            .ok()
            .and_then(|guard| resolve_codex_config_toml_path(&guard, harness_id, env_snap))
        else {
            return CodexLocalConfigDefaults::default();
        };
        read_codex_local_config_defaults(&path)
    }

    fn build_codex_capabilities(
        &self,
        local_config: &CodexLocalConfigDefaults,
    ) -> HarnessCapabilities {
        let cached = self
            .discovered_models
            .read()
            .ok()
            .and_then(|guard| guard.clone());
        let (models, default_model) =
            merge_codex_models(cached.as_ref(), local_config.model.clone());
        let default_permission_mode = Some(
            local_config
                .sandbox_mode
                .clone()
                .unwrap_or_else(|| DEFAULT_CODEX_PERMISSION_MODE.to_owned()),
        );
        let supported_efforts = cached
            .as_ref()
            .map(|found| found.supported_efforts.clone())
            .unwrap_or_default();
        let supports_effort = !supported_efforts.is_empty();
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_effort,
            supported_efforts,
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            models,
            default_model,
            permission_modes: codex_permission_modes(),
            default_permission_mode,
        }
    }

    /// 结合运行时开关、`custom_program` 覆盖与原生探测结果解析最终启动命令规格。
    ///
    /// # Errors
    ///
    /// Harness 被禁用、未命中原生命令、或路径校验失败时返回 [`ContractErrorCategory`]。
    pub(crate) fn resolve_native_command_spec(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<crate::harness_adapter::HarnessCommandSpec, ContractErrorCategory> {
        let guard = self
            .commands
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        descriptor_for(harness_id).resolve_command(&guard, env_snap, runtime_store)
    }

    /// 对原生 `codex app-server` 执行一次受控 `initialize` / `initialized` 独立短握手探针。
    ///
    /// # Errors
    ///
    /// 命令不可用、握手超时或协议不兼容时返回 [`ContractErrorCategory`]。
    async fn probe_single_initialize_handshake(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Option<String>, ContractErrorCategory> {
        let proc_spec = self.build_shared_process_spec(harness_id, runtime).await?;
        let mut cfg = CodexAppServerLaunchConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout.min(Duration::from_secs(5));
        cfg.approval_handler = Some(Arc::new(|_req| {
            Box::pin(async { CodexApprovalDecision::Cancel })
        }));
        let (conn, _) = connect_codex_app_server(Arc::clone(&runtime.registry), cfg)
            .await
            .map_err(|err| map_codex_driver_error(&err))?;
        let version_summary = conn
            .initialize_result()
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(redact_sensitive_text)
            .or_else(|| Some("codex app-server (native)".to_owned()));
        if let Err(err) = self.refresh_probe_models_nonblocking(&conn, runtime).await {
            let _ = conn.shutdown().await;
            return Err(err);
        }
        let _ = conn.shutdown().await;
        Ok(version_summary)
    }

    async fn build_shared_process_spec(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<ManagedProcessSpec, ContractErrorCategory> {
        let env_snap = runtime.login_env.get_or_capture().await;
        let cmd =
            self.resolve_native_command_spec(harness_id, &env_snap, &runtime.runtime_store)?;
        let empty_cwd = self
            .daemon
            .resolve_or_create_empty_cwd(runtime.blobs_dir.as_deref())?;

        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args.clone_from(&cmd.args);
        proc_spec.cwd = Some(empty_cwd);
        proc_spec.base_env = env_snap.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;
        Ok(proc_spec)
    }

    async fn build_shared_multiplex_config(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<CodexMultiplexConfig, ContractErrorCategory> {
        let proc_spec = self.build_shared_process_spec(harness_id, runtime).await?;
        let mut cfg = CodexMultiplexConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout;
        Ok(cfg)
    }

    /// 获取或复用共享守护实例并执行一次 RPC/建路由操作；仅当复用旧实例遇 `TransportClosed` 时退役并重试一次。
    async fn run_with_shared_instance<T, F, Fut>(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
        mut op: F,
    ) -> Result<(Arc<SharedDaemonInstance>, DaemonOpLease, T), ContractErrorCategory>
    where
        F: FnMut(Arc<SharedDaemonInstance>) -> Fut,
        Fut: Future<Output = Result<T, DriverError>>,
    {
        let (instance, lease, reused) = self
            .daemon
            .acquire_lease(runtime, || {
                self.build_shared_multiplex_config(harness_id, runtime)
            })
            .await?;

        match op(Arc::clone(&instance)).await {
            Ok(val) => Ok((instance, lease, val)),
            Err(DriverError::TransportClosed { .. })
                if reused && !runtime.shutdown_token.is_cancelled() =>
            {
                drop(lease);
                self.daemon.retire_dead_instance(&instance);
                let (fresh_inst, fresh_lease, _) = self
                    .daemon
                    .acquire_lease(runtime, || {
                        self.build_shared_multiplex_config(harness_id, runtime)
                    })
                    .await?;
                match op(Arc::clone(&fresh_inst)).await {
                    Ok(val) => Ok((fresh_inst, fresh_lease, val)),
                    Err(retry_err) => {
                        if matches!(retry_err, DriverError::TransportClosed { .. }) {
                            drop(fresh_lease);
                            self.daemon.retire_dead_instance(&fresh_inst);
                        }
                        Err(map_codex_driver_error(&retry_err))
                    }
                }
            }
            Err(err) => {
                if matches!(err, DriverError::TransportClosed { .. }) {
                    drop(lease);
                    self.daemon.retire_dead_instance(&instance);
                }
                Err(map_codex_driver_error(&err))
            }
        }
    }

    async fn open_session_with_initial_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> Result<StartedHarnessSession, ContractErrorCategory> {
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let route_lock = Arc::new(OnceLock::new());
        let (start_model, start_sandbox) = normalize_initial_session_config(&initial_config)?;
        let initial_config_applied = start_model.is_some() || start_sandbox.is_some();
        let workspace_path = spec.workspace_path.clone();

        let (instance, _op_lease, (res, route_handle, notif_rx)) = self
            .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                let route_cfg = build_codex_thread_route_config(&runtime, &events_tx, &route_lock);
                let params = ThreadStartParams {
                    cwd: Some(workspace_path.clone()),
                    model: start_model.clone(),
                    approval_policy: None,
                    sandbox: start_sandbox.clone(),
                    extra: BTreeMap::new(),
                };
                async move { inst.client.thread_start(&params, route_cfg).await }
            })
            .await?;

        if let Err(err) = self
            .refresh_discovered_models_nonblocking(&instance.client, &runtime)
            .await
        {
            route_handle.unregister();
            return Err(err);
        }

        let route = route_lock
            .get_or_init(|| NativeThreadRoute::new(res.thread.id.clone()))
            .clone();

        let env_snap = runtime.login_env.get_or_capture().await;
        let mut caps = self.capabilities_with_env(&spec.harness_id, &env_snap);
        let active_res_model = res
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let observed_sandbox = extract_observed_sandbox_mode(res.sandbox.as_deref());
        let observed_reasoning_effort = res
            .reasoning_effort
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        tracing::debug!(
            has_observed_model = active_res_model.is_some(),
            has_observed_sandbox = observed_sandbox.is_some(),
            has_observed_approval_policy = res.approval_policy.is_some(),
            has_observed_reasoning_effort = observed_reasoning_effort.is_some(),
            initial_config_applied,
            "codex_thread_start_observed"
        );
        if let Some(ref model_id) = active_res_model
            && !caps.models.iter().any(|existing| existing == model_id)
        {
            caps.models.insert(0, model_id.clone());
        }
        let initial_model = active_res_model
            .or(start_model)
            .or_else(|| caps.default_model.clone());
        let initial_permission_mode = observed_sandbox
            .or(start_sandbox)
            .or_else(|| caps.default_permission_mode.clone());
        let cleanup_delay = self.current_local_image_cleanup_delay();

        let session = wrap_opened_codex_session(
            Arc::clone(&self.daemon),
            instance,
            route,
            route_handle,
            notif_rx,
            events_tx,
            events_rx,
            spec.root_session_id,
            runtime,
            cleanup_delay,
            Some(caps),
            initial_model,
            initial_permission_mode,
        );
        Ok(StartedHarnessSession {
            session,
            initial_config_applied,
        })
    }
}

async fn wait_subagent_publication_and_upgrade(
    route_lock: &OnceLock<NativeThreadRoute>,
    weak_events: &mpsc::WeakSender<HarnessStreamEvent>,
    thread_id: &str,
    publication_timeout: Duration,
) -> Option<mpsc::Sender<HarnessStreamEvent>> {
    let mut published = route_lock.get()?.subagent_publication(thread_id)?;
    tokio::time::timeout(publication_timeout, published.wait_for(|sent| *sent))
        .await
        .ok()?
        .ok()?;
    weak_events.upgrade()
}

type CodexApprovalRouter =
    Arc<dyn Fn(&CodexApprovalMeta) -> Option<CodexApprovalCallback> + Send + Sync>;
type CodexUserInputRouter =
    Arc<dyn Fn(&CodexUserInputParamsWire) -> Option<CodexUserInputCallback> + Send + Sync>;

fn build_codex_approval_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexApprovalRouter {
    let root_events = events_tx.downgrade();
    let root_callback: CodexApprovalCallback = Arc::new(move |req| {
        let weak_events = root_events.clone();
        Box::pin(async move {
            let Some(events_tx) = weak_events.upgrade() else {
                return CodexApprovalDecision::Cancel;
            };
            forward_codex_approval(req, events_tx, None).await
        })
    });

    let child_route = Arc::clone(route_lock);
    let child_events = events_tx.downgrade();
    let child_callback: CodexApprovalCallback = Arc::new(move |req| {
        let weak_events = child_events.clone();
        let child_route = Arc::clone(&child_route);
        Box::pin(async move {
            let Some(events_tx) = wait_subagent_publication_and_upgrade(
                &child_route,
                &weak_events,
                &req.meta.thread_id,
                publication_timeout,
            )
            .await
            else {
                return CodexApprovalDecision::Cancel;
            };
            let subagent_id = req.meta.thread_id.clone();
            forward_codex_approval(req, events_tx, Some(subagent_id)).await
        })
    });

    let appr_router_route = Arc::clone(route_lock);
    Arc::new(move |meta: &CodexApprovalMeta| {
        let thread_id = meta.thread_id.trim();
        if thread_id.is_empty() {
            return None;
        }
        let route = appr_router_route.get()?;
        if route.raw_root_id == thread_id {
            Some(Arc::clone(&root_callback))
        } else if route.owns_subagent(thread_id) {
            Some(Arc::clone(&child_callback))
        } else {
            None
        }
    })
}

fn build_codex_user_input_router(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
    publication_timeout: Duration,
) -> CodexUserInputRouter {
    let elicit_root_events = events_tx.downgrade();
    let elicit_root_cb: CodexUserInputCallback = Arc::new(move |req| {
        let weak_events = elicit_root_events.clone();
        Box::pin(async move {
            let Some(events_tx) = weak_events.upgrade() else {
                return DriverElicitationDecision::Cancelled;
            };
            forward_codex_user_input(req, events_tx, None).await
        })
    });

    let elicit_child_route = Arc::clone(route_lock);
    let elicit_child_events = events_tx.downgrade();
    let elicit_child_cb: CodexUserInputCallback = Arc::new(move |req| {
        let weak_events = elicit_child_events.clone();
        let child_route = Arc::clone(&elicit_child_route);
        Box::pin(async move {
            let Some(events_tx) = wait_subagent_publication_and_upgrade(
                &child_route,
                &weak_events,
                &req.thread_id,
                publication_timeout,
            )
            .await
            else {
                return DriverElicitationDecision::Cancelled;
            };
            let subagent_id = req.thread_id.clone();
            forward_codex_user_input(req, events_tx, Some(subagent_id)).await
        })
    });

    let elicit_router_route = Arc::clone(route_lock);
    Arc::new(move |wire: &CodexUserInputParamsWire| {
        let thread_id = wire.thread_id.trim();
        if thread_id.is_empty() {
            return None;
        }
        let route = elicit_router_route.get()?;
        if route.raw_root_id == thread_id {
            Some(Arc::clone(&elicit_root_cb))
        } else if route.owns_subagent(thread_id) {
            Some(Arc::clone(&elicit_child_cb))
        } else {
            None
        }
    })
}

fn build_codex_thread_route_config(
    runtime: &DriverRuntimeConfig,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    route_lock: &Arc<OnceLock<NativeThreadRoute>>,
) -> CodexThreadRouteConfig {
    let mut cfg = CodexThreadRouteConfig::default();

    let established_route = Arc::clone(route_lock);
    cfg.thread_established_observer = Some(Arc::new(move |raw_id| {
        let _ = established_route.set(NativeThreadRoute::new(raw_id.to_owned()));
    }));

    let notif_route = Arc::clone(route_lock);
    cfg.notification_observer = Some(Arc::new(move |notif| {
        if let Some(route) = notif_route.get() {
            route.observe_notification(notif);
        }
    }));

    // 避免测试或外部配置缩短 RPC request_timeout 时误取消子代理审批/提问发布屏障。
    let publication_timeout = runtime.request_timeout.max(Duration::from_secs(2));
    cfg.user_input_router = Some(build_codex_user_input_router(
        events_tx,
        route_lock,
        publication_timeout,
    ));
    cfg.approval_router = Some(build_codex_approval_router(
        events_tx,
        route_lock,
        publication_timeout,
    ));

    let unk_route = Arc::clone(route_lock);
    let unk_events = events_tx.downgrade();
    cfg.unknown_reverse_request_observer = Some(Arc::new(move |notice| {
        let subagent_session_id = match notice.native_session_id.as_deref().map(str::trim) {
            None | Some("") => Some(None),
            Some(tid) => {
                let Some(route) = unk_route.get() else {
                    return;
                };
                if route.raw_root_id == tid {
                    Some(None)
                } else if route.owns_subagent(tid) {
                    Some(Some(encode_codex_native_id(tid)))
                } else {
                    None
                }
            }
        };
        if let Some(sub) = subagent_session_id
            && let Some(tx) = unk_events.upgrade()
        {
            let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id: sub,
                method: notice.method,
            });
        }
    }));

    cfg
}

#[derive(Clone)]
struct SubagentEntry {
    published: watch::Sender<bool>,
    terminal_sent: Arc<AtomicBool>,
}

#[derive(Clone)]
struct NativeThreadRoute {
    raw_root_id: String,
    prefixed_root_id: String,
    subagents: Arc<RwLock<BTreeMap<String, SubagentEntry>>>,
}

impl NativeThreadRoute {
    fn new(raw_root_id: String) -> Self {
        let prefixed_root_id = encode_codex_native_id(&raw_root_id);
        Self {
            raw_root_id,
            prefixed_root_id,
            subagents: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }

    fn owns_subagent(&self, thread_id: &str) -> bool {
        self.subagents
            .read()
            .is_ok_and(|entries| entries.contains_key(thread_id))
    }

    fn owns_thread(&self, thread_id: Option<&str>) -> bool {
        let Some(id) = thread_id else {
            return false;
        };
        id == self.raw_root_id || self.owns_subagent(id)
    }

    fn subagent_publication(&self, thread_id: &str) -> Option<watch::Receiver<bool>> {
        self.subagents
            .read()
            .ok()?
            .get(thread_id)
            .map(|e| e.published.subscribe())
    }

    fn subagent_publisher(&self, thread_id: &str) -> Option<watch::Sender<bool>> {
        self.subagents
            .read()
            .ok()?
            .get(thread_id)
            .map(|e| e.published.clone())
    }

    fn try_mark_terminal_sent(&self, thread_id: &str) -> bool {
        self.subagents
            .read()
            .ok()
            .and_then(|entries| {
                entries
                    .get(thread_id)
                    .map(|e| !e.terminal_sent.swap(true, Ordering::AcqRel))
            })
            .unwrap_or(false)
    }

    fn accepts_delegation(&self, sender: &str, child: &str) -> bool {
        let valid_sender = sender == self.raw_root_id || self.owns_subagent(sender);
        let trimmed_child = child.trim();
        valid_sender
            && !trimmed_child.is_empty()
            && trimmed_child != self.raw_root_id
            && trimmed_child != sender
    }

    fn register_subagent_if_valid(&self, sender: &str, child: &str) -> bool {
        if !self.accepts_delegation(sender, child) {
            return false;
        }
        if let Ok(mut entries) = self.subagents.write() {
            entries
                .entry(child.to_owned())
                .or_insert_with(|| SubagentEntry {
                    published: watch::Sender::new(false),
                    terminal_sent: Arc::new(AtomicBool::new(false)),
                });
            true
        } else {
            false
        }
    }

    fn observe_notification(&self, notif: &CodexServerNotification) {
        if let CodexServerNotification::ItemStarted {
            thread_id, item, ..
        }
        | CodexServerNotification::ItemCompleted {
            thread_id, item, ..
        } = notif
            && let CodexThreadItem::CollabAgentToolCall {
                sender_thread_id,
                receiver_thread_ids,
                ..
            } = item
            && thread_id == sender_thread_id
        {
            for child in receiver_thread_ids {
                let _ = self.register_subagent_if_valid(sender_thread_id, child);
            }
        }
    }
}

impl HarnessDriverBackend for CodexAppServerBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn capabilities(&self) -> HarnessCapabilities {
        self.build_codex_capabilities(&CodexLocalConfigDefaults::default())
    }

    fn capabilities_with_env(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> HarnessCapabilities {
        let local_config = self.resolve_local_config_defaults(harness_id, env_snap);
        self.build_codex_capabilities(&local_config)
    }

    fn refresh_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if harness_id.trim() != "codex"
                || runtime.shutdown_token.is_cancelled()
                || self.daemon.is_shutting_down()
            {
                return;
            }
            if self.has_discovered_models() {
                return;
            }
            let current_gen = self.daemon.current_generation();
            if self.is_in_model_discovery_cooldown(current_gen) {
                return;
            }

            let _refresh_guard = tokio::select! {
                biased;
                () = runtime.shutdown_token.cancelled() => return,
                () = self.daemon.shutdown_cancel.cancelled() => return,
                guard = self.model_refresh_lock.lock() => guard,
            };

            if self.has_discovered_models() {
                return;
            }
            let gen_now = self.daemon.current_generation();
            if self.is_in_model_discovery_cooldown(gen_now) {
                return;
            }

            let timeout = runtime.request_timeout.min(Duration::from_secs(2));
            let outcome = tokio::select! {
                biased;
                () = runtime.shutdown_token.cancelled() => return,
                () = self.daemon.shutdown_cancel.cancelled() => return,
                res = self.run_with_shared_instance(harness_id, runtime, |inst| async move {
                    tokio::time::timeout(timeout, inst.client.model_list(&ModelListParams::default()))
                        .await
                        .unwrap_or(Err(DriverError::TransportClosed { stderr_summary: None }))
                }) => res,
            };

            if let Ok((_inst, _lease, page)) = outcome
                && let Some(discovered) = extract_codex_models_from_list(&page)
            {
                self.store_discovered_models(discovered);
            } else {
                self.record_model_discovery_failure(gen_now);
            }
        })
    }

    fn native_lifecycle(&self) -> Option<NativeLifecycle> {
        Some(NativeLifecycle::SharedServer)
    }

    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        if self.daemon.is_shutting_down() {
            Ok(HarnessConnectionHealth::Disconnected)
        } else {
            Ok(HarnessConnectionHealth::Ready)
        }
    }

    fn bump_harness_generation(&self, harness_id: &str) {
        if harness_id.trim() != "codex" {
            return;
        }
        self.daemon.bump_codex_generation();
        if let Ok(mut guard) = self.discovered_models.write() {
            *guard = None;
        }
        if let Ok(mut guard) = self.last_model_discovery_failure.lock() {
            *guard = None;
        }
    }

    fn probe_handshake<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, ContractErrorCategory>> {
        Box::pin(async move {
            self.probe_single_initialize_handshake(harness_id, runtime)
                .await
        })
    }

    fn cancel_now(&self) {
        self.daemon.cancel_now();
    }

    fn set_shared_daemon_idle_sleep_timeout(&self, timeout: Option<Duration>) {
        self.set_idle_sleep_timeout(timeout);
    }

    fn shared_daemon_idle_sleep_timeout(&self) -> Option<Duration> {
        self.idle_sleep_timeout()
    }

    fn set_local_image_cleanup_delay(&self, delay: Duration) {
        CodexAppServerBackend::set_local_image_cleanup_delay(self, delay);
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            let started = self
                .open_session_with_initial_config(
                    spec,
                    HarnessInitialSessionConfig::default(),
                    runtime,
                )
                .await?;
            Ok(started.session)
        })
    }

    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
        Box::pin(async move {
            self.open_session_with_initial_config(spec, initial_config, runtime)
                .await
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let route_lock = Arc::new(OnceLock::new());
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let workspace_path = spec.workspace_path.clone();
            let (instance, _op_lease, (res, route_handle, notif_rx)) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let route_cfg =
                        build_codex_thread_route_config(&runtime, &events_tx, &route_lock);
                    let params = ThreadResumeParams {
                        thread_id: raw_id.clone(),
                        cwd: Some(workspace_path.clone()),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_resume(&params, route_cfg).await }
                })
                .await?;

            if let Err(err) = self
                .refresh_discovered_models_nonblocking(&instance.client, &runtime)
                .await
            {
                route_handle.unregister();
                return Err(err);
            }

            let established_id = if res.thread.id.trim().is_empty() {
                raw_id
            } else {
                res.thread.id
            };
            let route = route_lock
                .get_or_init(|| NativeThreadRoute::new(established_id))
                .clone();

            let env_snap = runtime.login_env.get_or_capture().await;
            let mut caps = self.capabilities_with_env(&spec.harness_id, &env_snap);
            let active_res_model = res
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let observed_sandbox = extract_observed_sandbox_mode(res.sandbox.as_deref());
            let observed_reasoning_effort = res
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            tracing::debug!(
                has_observed_model = active_res_model.is_some(),
                has_observed_sandbox = observed_sandbox.is_some(),
                has_observed_approval_policy = res.approval_policy.is_some(),
                has_observed_reasoning_effort = observed_reasoning_effort.is_some(),
                "codex_thread_resume_observed_only"
            );
            if let Some(ref model_id) = active_res_model
                && !caps.models.iter().any(|existing| existing == model_id)
            {
                caps.models.insert(0, model_id.clone());
            }
            let initial_model = active_res_model.or_else(|| caps.default_model.clone());
            let initial_permission_mode =
                observed_sandbox.or_else(|| caps.default_permission_mode.clone());
            let cleanup_delay = self.current_local_image_cleanup_delay();
            Ok(wrap_opened_codex_session(
                Arc::clone(&self.daemon),
                instance,
                route,
                route_handle,
                notif_rx,
                events_tx,
                events_rx,
                spec.root_session_id,
                runtime,
                cleanup_delay,
                Some(caps),
                initial_model,
                initial_permission_mode,
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async move {
            let canonical_cwd = canonicalize_workspace_path(Path::new(&spec.workspace_path))
                .map_or_else(|_| spec.workspace_path.clone(), |p| p.display().to_string());
            let (_inst, _lease, result) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadListParams {
                        cwd: Some(canonical_cwd.clone()),
                        cursor: cursor.clone(),
                        archived: Some(false),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_list(&params).await }
                })
                .await?;

            let sessions = result
                .data
                .into_iter()
                .map(|thread| ExternalSessionEntry {
                    native_session_id: encode_codex_native_id(&thread.id),
                    workspace_path: thread.cwd.unwrap_or_else(|| spec.workspace_path.clone()),
                    title: thread
                        .name
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| thread.preview.filter(|s| !s.trim().is_empty())),
                    updated_at: thread.updated_at.map(|secs| secs.to_string()),
                })
                .collect();
            Ok(ExternalSessionPage {
                sessions,
                next_cursor: result.next_cursor,
            })
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let (_inst, _lease, result) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadReadParams {
                        thread_id: raw_id.clone(),
                        include_turns: Some(true),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_read(&params).await }
                })
                .await?;

            Ok(collect_codex_thread_preview(
                result.thread.turns.unwrap_or_default(),
            ))
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let (_inst, _lease, deleted) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let raw_id = raw_id.clone();
                    async move {
                        let delete_outcome = inst
                            .client
                            .thread_delete(&ThreadDeleteParams {
                                thread_id: raw_id.clone(),
                                extra: BTreeMap::new(),
                            })
                            .await;
                        match delete_outcome {
                            Ok(()) => Ok(true),
                            Err(DriverError::CapabilityUnsupported { .. }) => inst
                                .client
                                .thread_archive(&ThreadArchiveParams {
                                    thread_id: raw_id,
                                    extra: BTreeMap::new(),
                                })
                                .await
                                .map(|()| true),
                            Err(err) => Err(err),
                        }
                    }
                })
                .await?;
            Ok(deleted)
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.daemon.shutdown().await;
        })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&source_native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let workspace_path = spec.workspace_path.clone();
            let (_inst, _lease, forked) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadForkParams {
                        thread_id: raw_id.clone(),
                        cwd: Some(workspace_path.clone()),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_fork(&params).await }
                })
                .await?;
            if forked.thread.id.trim().is_empty() {
                return Err(ContractErrorCategory::ProtocolIncompatible);
            }
            Ok(encode_codex_native_id(&forked.thread.id))
        })
    }

    fn revert_thread(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        before_native_turn_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            let before_turn_id = before_native_turn_id.trim().to_owned();
            if raw_id.is_empty() || before_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let (_inst, _lease, _) = self
                .run_with_shared_instance(&spec.harness_id, &runtime, |inst| {
                    let params = ThreadRevertParams {
                        thread_id: raw_id.clone(),
                        before_turn_id: before_turn_id.clone(),
                        extra: BTreeMap::new(),
                    };
                    async move { inst.client.thread_revert(&params).await }
                })
                .await?;
            Ok(())
        })
    }
}

fn collect_codex_thread_preview(turns: Vec<CodexTurn>) -> ExternalPreviewResult {
    let mut collector = ExternalPreviewBudget::new();
    'turns: for turn in turns {
        for item in turn.items.unwrap_or_default() {
            if let Some(entry) = map_thread_item_to_preview(&item) {
                let _ = collector.push(entry);
                if collector.should_drop_remaining() {
                    break 'turns;
                }
            }
        }
    }
    collector.finish()
}

fn map_thread_item_to_preview(item: &CodexThreadItem) -> Option<ExternalPreviewEntry> {
    match item {
        CodexThreadItem::UserMessage { content, .. } => {
            let text = extract_user_message_preview_text(content);
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::UserPrompt,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::AgentMessage { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::AssistantMessage,
            text: text.clone(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::Reasoning {
            summary, content, ..
        } => {
            let text = if summary.is_empty() {
                content.join("\n")
            } else {
                summary.join("\n")
            };
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::ReasoningBlock,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::Plan { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: if text.is_empty() {
                "计划更新".to_owned()
            } else {
                text.clone()
            },
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CommandExecution { status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!("终端命令 ({})", status.as_deref().unwrap_or("completed")),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::FileChange {
            status, changes, ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "文件变更（{} 项，{}）",
                changes.len(),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::McpToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "MCP 工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::DynamicToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "动态工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::WebSearch { .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: "网络检索".to_owned(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CollabAgentToolCall {
            receiver_thread_ids,
            ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::SubagentDelegation,
            text: format!("协同子智能体（{} 个）", receiver_thread_ids.len()),
            is_complete: true,
            subagent_session_id: receiver_thread_ids.first().cloned(),
        }),
        CodexThreadItem::Unknown { .. } => None,
    }
}

fn extract_user_message_preview_text(content: &[Box<RawValue>]) -> String {
    #[derive(serde::Deserialize)]
    struct TextOnly<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        #[serde(default)]
        text: Option<String>,
    }
    let mut parts = Vec::new();
    for raw in content {
        if let Ok(item) = serde_json::from_str::<TextOnly<'_>>(raw.get()) {
            if item.kind == "text"
                && let Some(t) = item.text
                && !t.is_empty()
            {
                parts.push(t);
            } else if item.kind == "image" || item.kind == "localImage" {
                parts.push("[图片附件]".to_owned());
            }
        }
    }
    parts.join("\n")
}

struct PumpFailure {
    category: ContractErrorCategory,
    message: String,
}

impl From<DriverError> for PumpFailure {
    fn from(err: DriverError) -> Self {
        Self {
            category: map_codex_driver_error(&err),
            message: redact_sensitive_text(&err.to_string()),
        }
    }
}

#[derive(Clone, Default, Eq, PartialEq)]
enum PromptSubmission {
    #[default]
    Idle,
    Submitting,
    Cancelled,
}

enum TurnLaunchKind {
    Prompt {
        inputs: Vec<Box<RawValue>>,
        effort: Option<String>,
        staged_local_images: Vec<PathBuf>,
    },
    Review {
        target: CodexReviewTarget,
    },
}

struct QueuedTurnRequest {
    launch: TurnLaunchKind,
    ack: oneshot::Sender<Result<String, ContractErrorCategory>>,
}

#[derive(Clone, Default)]
struct CodexSessionRuntimeConfig {
    model: Option<String>,
    permission_mode: Option<String>,
}

struct CodexSessionPump {
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route: NativeThreadRoute,
    route_handle: Arc<CodexThreadRouteHandle>,
    notif_rx: mpsc::Receiver<CodexServerNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    pending_permissions_rx: watch::Receiver<usize>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn_id: Arc<Mutex<Option<String>>>,
    soft_cancel_rx: watch::Receiver<u64>,
    soft_cancel_baseline: u64,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    local_image_cleanup_delay: Duration,
    skip_unsubscribe: Arc<AtomicBool>,
    temp_dir: Arc<CodexAttachmentTempDir>,
    active_turn_staged_images: Arc<Mutex<Vec<PathBuf>>>,
    cleanup_cancel: CancellationToken,
    cleanup_tasks: Vec<JoinHandle<()>>,
    item_kinds: HashMap<String, TimelineItemKind>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
}

struct CodexHarnessSessionHandle {
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route_handle: Arc<CodexThreadRouteHandle>,
    raw_root_id: String,
    root_session_id: Option<String>,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    temp_dir: Arc<CodexAttachmentTempDir>,
    active_turn_staged_images: Arc<Mutex<Vec<PathBuf>>>,
    local_image_cleanup_delay: Duration,
    prompts: mpsc::Sender<QueuedTurnRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn_id: Arc<Mutex<Option<String>>>,
    soft_cancel_tx: watch::Sender<u64>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<()>>>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
    request_timeout: Duration,
    skip_unsubscribe: Arc<AtomicBool>,
}

#[allow(clippy::too_many_arguments)]
fn wrap_opened_codex_session(
    daemon: Arc<SharedCodexDaemon>,
    instance: Arc<SharedDaemonInstance>,
    route: NativeThreadRoute,
    route_handle: CodexThreadRouteHandle,
    notif_rx: mpsc::Receiver<CodexServerNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
    root_session_id: Option<String>,
    runtime: DriverRuntimeConfig,
    local_image_cleanup_delay: Duration,
    session_capabilities: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    initial_permission_mode: Option<String>,
) -> OpenedHarnessSession {
    let raw_root_id = route.raw_root_id.clone();
    let prefixed_id = route.prefixed_root_id.clone();
    let route_handle = Arc::new(route_handle);
    // 严格通过每会话独立路由句柄订阅挂起审批/提问计数，确保多会话看门狗隔离。
    let pending_permissions_rx = route_handle.subscribe_pending_approvals();
    let (prompts_tx, prompts_rx) = mpsc::channel(8);
    let stop = CancellationToken::new();
    let cleanup_cancel = stop.child_token();
    let submission = Arc::new(Mutex::new(PromptSubmission::Idle));
    let active_turn_id = Arc::new(Mutex::new(None));
    let (soft_cancel_tx, soft_cancel_rx) = watch::channel(0_u64);
    let temp_dir = Arc::new(CodexAttachmentTempDir::for_blobs_dir(
        runtime.blobs_dir.as_deref(),
    ));
    let active_turn_staged_images = Arc::new(Mutex::new(Vec::new()));
    let runtime_config = Arc::new(Mutex::new(CodexSessionRuntimeConfig::default()));
    let skip_unsubscribe = Arc::new(AtomicBool::new(false));

    let mut pump = CodexSessionPump {
        daemon: Arc::clone(&daemon),
        instance: Arc::clone(&instance),
        route,
        route_handle: Arc::clone(&route_handle),
        notif_rx,
        events_tx,
        pending_permissions_rx,
        submission: Arc::clone(&submission),
        active_turn_id: Arc::clone(&active_turn_id),
        soft_cancel_rx,
        soft_cancel_baseline: 0,
        turn_idle_timeout: runtime.turn_idle_timeout,
        approval_timeout: runtime.approval_timeout,
        soft_cancel_grace_timeout: runtime.soft_cancel_grace_timeout,
        local_image_cleanup_delay,
        skip_unsubscribe: Arc::clone(&skip_unsubscribe),
        temp_dir: Arc::clone(&temp_dir),
        active_turn_staged_images: Arc::clone(&active_turn_staged_images),
        cleanup_cancel,
        cleanup_tasks: Vec::new(),
        item_kinds: HashMap::new(),
        runtime_config: Arc::clone(&runtime_config),
    };
    let pump_stop = stop.clone();
    let pump_task = tokio::spawn(async move {
        pump.run(prompts_rx, pump_stop).await;
    });

    OpenedHarnessSession {
        native_session_id: Some(prefixed_id),
        handle: Arc::new(CodexHarnessSessionHandle {
            daemon,
            instance,
            route_handle,
            raw_root_id,
            root_session_id,
            blobs_dir: runtime.blobs_dir,
            attachment_guard: runtime.attachment_guard,
            attachment_budget: runtime.attachment_budget,
            temp_dir,
            active_turn_staged_images,
            local_image_cleanup_delay,
            prompts: prompts_tx,
            submission,
            active_turn_id,
            soft_cancel_tx,
            stop,
            pump_task: Mutex::new(Some(pump_task)),
            runtime_config,
            request_timeout: runtime.request_timeout,
            skip_unsubscribe,
        }),
        events: events_rx,
        session_capabilities,
        initial_model,
        initial_permission_mode,
    }
}

enum ThreadScope {
    Root,
    Subagent(String),
    External,
}

impl ThreadScope {
    fn into_subagent_id_opt(self) -> Option<String> {
        match self {
            Self::Root | Self::External => None,
            Self::Subagent(id) => Some(id),
        }
    }
}

fn is_slot_overflow_isolation_error(err: &DriverError) -> bool {
    matches!(
        err,
        DriverError::TransportClosed {
            stderr_summary: Some(summary)
        } if summary.contains("缓冲区溢出")
    )
}

impl CodexSessionPump {
    fn current_transport_error(&self) -> DriverError {
        self.route_handle
            .transport_error()
            .unwrap_or_else(|| self.instance.client.transport_error())
    }

    fn retire_instance_unless_slot_overflow(&self, err: &DriverError) {
        if !is_slot_overflow_isolation_error(err) {
            self.daemon.retire_dead_instance(&self.instance);
        }
    }

    async fn run(
        &mut self,
        mut prompts: mpsc::Receiver<QueuedTurnRequest>,
        stop: CancellationToken,
    ) {
        let outcome = self.pump_loop(&mut prompts, &stop).await;
        prompts.close();
        // 绝不关闭共享守护连接：先注销路由并停止延迟清理协程，再统一清除会话独占只读临时目录。
        self.route_handle.unregister();
        self.cleanup_cancel.cancel();
        for task in self.cleanup_tasks.drain(..) {
            let _ = task.await;
        }
        self.temp_dir.cleanup();
        if let Err(err) = outcome {
            let _ = self
                .events_tx
                .send(HarnessStreamEvent::Failed {
                    category: err.category,
                    message: err.message,
                })
                .await;
        }
    }

    fn record_active_turn_staged_images(&self, paths: Vec<PathBuf>) {
        if let Ok(mut guard) = self.active_turn_staged_images.lock() {
            guard.extend(paths);
        }
    }

    fn schedule_active_turn_image_cleanup(&mut self) {
        let paths = self
            .active_turn_staged_images
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if paths.is_empty() || self.cleanup_cancel.is_cancelled() {
            return;
        }
        self.cleanup_tasks.retain(|h| !h.is_finished());
        if let Some(handle) = self.temp_dir.schedule_turn_files_cleanup(
            paths,
            self.local_image_cleanup_delay,
            self.cleanup_cancel.clone(),
        ) {
            self.cleanup_tasks.push(handle);
        }
    }

    async fn emit_warning_cleared_if_needed(&self, transition: WatchdogWarningTransition) -> bool {
        if transition == WatchdogWarningTransition::Cleared {
            self.send_event(HarnessStreamEvent::TurnIdleWarningCleared)
                .await
        } else {
            true
        }
    }

    async fn handle_watchdog_deadline(
        &self,
        watchdog: &mut TurnIdleWatchdog,
    ) -> Result<bool, PumpFailure> {
        match watchdog.on_deadline_elapsed() {
            WatchdogDeadlineOutcome::SoftIdleWarning(warning) => {
                tracing::debug!(
                    idle_secs = warning.idle_secs,
                    "codex_turn_idle_warning_emitted"
                );
                Ok(self
                    .send_event(HarnessStreamEvent::TurnIdleWarning { warning })
                    .await)
            }
            WatchdogDeadlineOutcome::FatalApprovalTimeout(err) => Err(PumpFailure::from(err)),
            WatchdogDeadlineOutcome::Noop => Ok(true),
        }
    }

    async fn pump_loop(
        &mut self,
        prompts: &mut mpsc::Receiver<QueuedTurnRequest>,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => return Ok(()),
                notif = self.notif_rx.recv() => {
                    let Some(notif) = notif else {
                        // 空闲态共享守护崩溃或通道关闭：标记坏实例退役（非单槽慢消费溢出时），
                        // 不发 HarnessStreamEvent::Failed，保持空闲无感静默以便下次发消息透明 resume。
                        self.skip_unsubscribe.store(true, Ordering::Release);
                        let err = self.current_transport_error();
                        self.retire_instance_unless_slot_overflow(&err);
                        return Ok(());
                    };
                    self.forward_idle_notification(&notif).await?;
                }
                req = prompts.recv() => match req {
                    Some(req) => self.run_turn(req, stop).await?,
                    None => return Ok(()),
                }
            }
        }
    }

    async fn forward_idle_notification(
        &mut self,
        notif: &CodexServerNotification,
    ) -> Result<(), PumpFailure> {
        let mapped = self.map_notification(notif);
        for event in mapped {
            if !self.send_event(event).await {
                return Ok(());
            }
        }
        Ok(())
    }

    /// 读取当前会话的运行时模型与受控沙箱策略快照，映射为 Codex `turn/start` 参数（不隐式覆盖 `approvalPolicy`）。
    fn snapshot_turn_runtime_config(&self) -> (Option<String>, Option<CodexSandboxPolicy>) {
        let guard = self.runtime_config.lock().ok();
        let model = guard.as_ref().and_then(|g| g.model.clone());
        let sandbox_policy = guard
            .as_ref()
            .and_then(|g| g.permission_mode.as_deref())
            .and_then(resolve_codex_turn_policy);
        (model, sandbox_policy)
    }

    async fn launch_turn(&self, launch: TurnLaunchKind) -> Result<String, DriverError> {
        match launch {
            TurnLaunchKind::Prompt {
                inputs,
                effort,
                staged_local_images,
            } => {
                self.record_active_turn_staged_images(staged_local_images);
                let (selected_model, sandbox_policy) = self.snapshot_turn_runtime_config();
                self.instance
                    .client
                    .turn_start(&TurnStartParams {
                        thread_id: self.route.raw_root_id.clone(),
                        input: inputs,
                        cwd: None,
                        effort,
                        model: selected_model,
                        approval_policy: None,
                        sandbox_policy,
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map(|started| started.turn.id)
            }
            TurnLaunchKind::Review { target } => self
                .instance
                .client
                .review_start(&ReviewStartParams {
                    thread_id: self.route.raw_root_id.clone(),
                    target,
                    delivery: Some("inline".to_owned()),
                    extra: BTreeMap::new(),
                })
                .await
                .map(|started| started.turn.id),
        }
    }

    async fn run_turn(
        &mut self,
        mut req: QueuedTurnRequest,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let pre_cancelled = if let Ok(mut guard) = self.submission.lock() {
            if *guard == PromptSubmission::Cancelled {
                *guard = PromptSubmission::Idle;
                true
            } else {
                *guard = PromptSubmission::Submitting;
                false
            }
        } else {
            false
        };
        if pre_cancelled {
            if let TurnLaunchKind::Prompt {
                ref mut staged_local_images,
                ..
            } = req.launch
            {
                self.record_active_turn_staged_images(std::mem::take(staged_local_images));
            }
            self.schedule_active_turn_image_cleanup();
            let _ = req.ack.send(Ok(String::new()));
            let _ = self
                .send_event(HarnessStreamEvent::TurnFinished {
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            return Ok(());
        }

        let start_res = self.launch_turn(req.launch).await;

        let started_turn_id = match start_res {
            Ok(turn_id) => {
                if !turn_id.trim().is_empty() {
                    let _ = self
                        .send_event(HarnessStreamEvent::TurnStarted {
                            native_turn_id: turn_id.clone(),
                        })
                        .await;
                }
                let _ = req.ack.send(Ok(turn_id.clone()));
                turn_id
            }
            Err(err) => {
                if let Ok(mut guard) = self.submission.lock() {
                    *guard = PromptSubmission::Idle;
                }
                self.schedule_active_turn_image_cleanup();
                if matches!(err, DriverError::TransportClosed { .. }) {
                    self.skip_unsubscribe.store(true, Ordering::Release);
                    self.daemon.retire_dead_instance(&self.instance);
                }
                let cat = map_codex_driver_error(&err);
                let _ = req.ack.send(Err(cat));
                return Err(err.into());
            }
        };

        if let Ok(mut turn_guard) = self.active_turn_id.lock() {
            *turn_guard = Some(started_turn_id.clone());
        }
        if let Ok(mut sub_guard) = self.submission.lock() {
            if *sub_guard == PromptSubmission::Cancelled {
                let _ = self
                    .instance
                    .client
                    .turn_interrupt_nonblocking(&TurnInterruptParams {
                        thread_id: self.route.raw_root_id.clone(),
                        turn_id: started_turn_id,
                        extra: BTreeMap::new(),
                    });
            }
            *sub_guard = PromptSubmission::Idle;
        }

        let turn_outcome = self.await_turn(stop).await;
        if let Ok(mut turn_guard) = self.active_turn_id.lock() {
            *turn_guard = None;
        }
        self.schedule_active_turn_image_cleanup();
        let stop_reason = turn_outcome?;
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let _ = self
            .send_event(HarnessStreamEvent::TurnFinished { stop_reason })
            .await;
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    async fn await_turn(&mut self, stop: &CancellationToken) -> Result<String, PumpFailure> {
        let initial_pending = *self.pending_permissions_rx.borrow_and_update();
        let mut watchdog = TurnIdleWatchdog::new(
            self.turn_idle_timeout,
            self.approval_timeout,
            initial_pending,
        );
        let idle_sleep = tokio::time::sleep_until(watchdog.sleep_deadline());
        tokio::pin!(idle_sleep);
        let mut watch_open = true;
        let mut grace_deadline = (*self.soft_cancel_rx.borrow_and_update()
            != self.soft_cancel_baseline)
            .then(|| tokio::time::Instant::now() + self.soft_cancel_grace_timeout);
        let mut soft_cancel_open = true;

        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => {
                    return Err(PumpFailure {
                        category: ContractErrorCategory::InternalUnavailable,
                        message: "Codex 会话已关闭".to_owned(),
                    });
                }
                notif = self.notif_rx.recv() => {
                    let Some(notif) = notif else {
                        self.skip_unsubscribe.store(true, Ordering::Release);
                        let err = self.current_transport_error();
                        self.retire_instance_unless_slot_overflow(&err);
                        return Err(PumpFailure::from(err));
                    };
                    let owned = self.route.owns_thread(notif.thread_id());
                    if owned {
                        if !self
                            .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                            .await
                        {
                            return Err(PumpFailure {
                                category: ContractErrorCategory::InternalUnavailable,
                                message: "控制面事件通道已关闭".to_owned(),
                            });
                        }
                        idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                    }

                    // 优先向控制面交付增量，再裁决终态。
                    let mapped = self.map_notification(&notif);
                    for event in mapped {
                        if !self.send_event(event).await {
                            return Err(PumpFailure {
                                category: ContractErrorCategory::InternalUnavailable,
                                message: "控制面事件通道已关闭".to_owned(),
                            });
                        }
                    }

                    if let CodexServerNotification::TurnCompleted { thread_id, turn } = &notif
                        && thread_id == &self.route.raw_root_id
                    {
                        match turn.status {
                            CodexTurnStatus::Completed => return Ok("end_turn".to_owned()),
                            CodexTurnStatus::Interrupted => return Ok("cancelled".to_owned()),
                            CodexTurnStatus::Failed => {
                                let (hint, msg) = turn
                                    .error
                                    .as_ref()
                                    .map_or((DriverErrorHint::None, "Codex 回合执行失败"), sanitize_turn_error_message);
                                return Err(PumpFailure {
                                    category: map_codex_error_hint(hint)
                                        .unwrap_or(ContractErrorCategory::InternalUnavailable),
                                    message: msg.to_owned(),
                                });
                            }
                            CodexTurnStatus::InProgress | CodexTurnStatus::Unknown => {
                                return Ok("end_turn".to_owned());
                            }
                        }
                    }
                    if let CodexServerNotification::Error {
                        thread_id,
                        will_retry: false,
                        error,
                        ..
                    } = &notif
                        && thread_id == &self.route.raw_root_id
                    {
                        let (hint, msg) = sanitize_turn_error_message(error);
                        return Err(PumpFailure {
                            category: map_codex_error_hint(hint)
                                .unwrap_or(ContractErrorCategory::InternalUnavailable),
                            message: msg.to_owned(),
                        });
                    }
                }
                changed = self.pending_permissions_rx.changed(), if watch_open => {
                    match changed {
                        Ok(()) => {
                            let count = *self.pending_permissions_rx.borrow_and_update();
                            if !self
                                .emit_warning_cleared_if_needed(watchdog.sync_pending_approvals(count))
                                .await
                            {
                                return Err(PumpFailure {
                                    category: ContractErrorCategory::InternalUnavailable,
                                    message: "控制面事件通道已关闭".to_owned(),
                                });
                            }
                            idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                        }
                        Err(_) => watch_open = false,
                    }
                }
                changed = self.soft_cancel_rx.changed(), if grace_deadline.is_none() && soft_cancel_open => {
                    match changed {
                        Ok(()) => {
                            if *self.soft_cancel_rx.borrow_and_update() != self.soft_cancel_baseline {
                                grace_deadline = Some(
                                    tokio::time::Instant::now() + self.soft_cancel_grace_timeout,
                                );
                            }
                        }
                        Err(_) => soft_cancel_open = false,
                    }
                }
                () = async {
                    if let Some(deadline) = grace_deadline {
                        tokio::time::sleep_until(deadline).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }, if grace_deadline.is_some() => {
                    // 单会话取消超期绝不株连共享守护（D8）：仅注销本会话自身路由并上报超时失败，
                    // 严禁将健康的 SharedCodexDaemon 标为 Draining 或强杀同进程内其他项目会话。
                    self.skip_unsubscribe.store(true, Ordering::Release);
                    self.route_handle.unregister();
                    return Err(PumpFailure::from(DriverError::Timeout {
                        operation: "Codex App Server 单会话软取消宽限期超时，已注销该会话路由",
                    }));
                }
                () = &mut idle_sleep, if watchdog.is_timer_armed() => {
                    if !self.handle_watchdog_deadline(&mut watchdog).await? {
                        return Err(PumpFailure {
                            category: ContractErrorCategory::InternalUnavailable,
                            message: "控制面事件通道已关闭".to_owned(),
                        });
                    }
                }
            }
        }
    }

    async fn send_event(&self, event: HarnessStreamEvent) -> bool {
        let Ok(permit) = self.events_tx.reserve().await else {
            return false;
        };
        let publication = match &event {
            HarnessStreamEvent::SubagentDelegated {
                subagent_session_id,
                ..
            } => self.route.subagent_publisher(subagent_session_id),
            _ => None,
        };
        permit.send(event);
        if let Some(published) = publication {
            published.send_replace(true);
        }
        true
    }

    fn thread_scope_for(&self, thread_id: &str) -> ThreadScope {
        if thread_id == self.route.raw_root_id {
            ThreadScope::Root
        } else if self.route.owns_subagent(thread_id) {
            ThreadScope::Subagent(thread_id.to_owned())
        } else {
            ThreadScope::External
        }
    }

    #[allow(clippy::too_many_lines)]
    fn map_notification(&mut self, notif: &CodexServerNotification) -> Vec<HarnessStreamEvent> {
        let mut out = Vec::new();
        match notif {
            CodexServerNotification::ItemStarted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    thread_id,
                    scope.into_subagent_id_opt(),
                    item,
                    false,
                    &mut out,
                );
            }
            CodexServerNotification::ItemCompleted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    thread_id,
                    scope.into_subagent_id_opt(),
                    item,
                    true,
                    &mut out,
                );
            }
            CodexServerNotification::AgentMessageDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: scope.into_subagent_id_opt(),
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::ReasoningTextDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::ReasoningSummaryTextDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: scope.into_subagent_id_opt(),
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::PlanDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::CommandExecutionOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::FileChangeOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let sub_scope = scope.into_subagent_id_opt();
                    let kind = self
                        .item_kinds
                        .get(item_id)
                        .copied()
                        .unwrap_or(TimelineItemKind::ToolCall);
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: sub_scope,
                        kind,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::TurnCompleted { thread_id, turn }
                if thread_id != &self.route.raw_root_id
                    && self.route.owns_subagent(thread_id)
                    && turn.status != CodexTurnStatus::InProgress
                    && self.route.try_mark_terminal_sent(thread_id) =>
            {
                let stop_reason = match turn.status {
                    CodexTurnStatus::Interrupted => "cancelled",
                    CodexTurnStatus::Failed => "error",
                    _ => "end_turn",
                };
                out.push(HarnessStreamEvent::SubagentTurnFinished {
                    subagent_session_id: thread_id.clone(),
                    stop_reason: stop_reason.to_owned(),
                });
            }
            CodexServerNotification::TurnStarted { thread_id, turn } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root)
                    && !turn.id.trim().is_empty()
                {
                    out.push(HarnessStreamEvent::TurnStarted {
                        native_turn_id: turn.id.clone(),
                    });
                }
            }
            CodexServerNotification::TurnDiffUpdated {
                thread_id, diff, ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: "turn-diff".to_owned(),
                        item_id: "turn-diff".to_owned(),
                        files: vec![HarnessFileDiffItem {
                            path: String::new(),
                            kind: FileDiffChangeKind::Update,
                            move_path: None,
                            diff: diff.clone(),
                        }],
                        is_complete: false,
                    });
                }
            }
            CodexServerNotification::FileChangePatchUpdated {
                thread_id,
                item_id,
                changes,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    let files = changes.iter().map(map_codex_patch_change).collect();
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: format!("diff:{item_id}"),
                        item_id: item_id.clone(),
                        files,
                        is_complete: true,
                    });
                }
            }
            CodexServerNotification::ThreadTokenUsageUpdated {
                thread_id,
                token_usage,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::TurnUsage {
                        usage: map_codex_token_usage(token_usage),
                    });
                }
            }
            CodexServerNotification::TurnPlanUpdated {
                thread_id,
                explanation,
                plan,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let payload = map_codex_turn_plan(explanation.as_deref(), plan);
                    tracing::debug!(
                        item_count = payload.items.len(),
                        has_title = payload.title.is_some(),
                        "codex_turn_plan_mapped"
                    );
                    out.push(HarnessStreamEvent::PlanChecklist {
                        subagent_session_id: scope.into_subagent_id_opt(),
                        payload,
                    });
                }
            }
            CodexServerNotification::TurnCompleted { .. }
            | CodexServerNotification::ThreadReverted { .. }
            | CodexServerNotification::ServerRequestResolved { .. }
            | CodexServerNotification::Error { .. }
            | CodexServerNotification::Unknown { .. } => {}
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn project_item(
        &mut self,
        source_thread_id: &str,
        sub_scope: Option<String>,
        item: &CodexThreadItem,
        is_complete: bool,
        out: &mut Vec<HarnessStreamEvent>,
    ) {
        match item {
            CodexThreadItem::CollabAgentToolCall {
                id,
                sender_thread_id,
                receiver_thread_ids,
                prompt,
                agents_states,
                ..
            } => {
                if sender_thread_id != source_thread_id {
                    return;
                }
                for child in receiver_thread_ids {
                    if !self
                        .route
                        .register_subagent_if_valid(sender_thread_id, child)
                    {
                        continue;
                    }
                    let parent_session_id = if sender_thread_id == &self.route.raw_root_id {
                        self.route.prefixed_root_id.clone()
                    } else {
                        sender_thread_id.clone()
                    };
                    let status = agents_states
                        .get(child)
                        .map_or(SubagentStatus::Running, |state| {
                            map_collab_status(state.status)
                        });
                    let title = prompt
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map_or_else(
                            || format!("子智能体 {child}"),
                            |s| {
                                let preview: String = s.chars().take(64).collect();
                                preview
                            },
                        );
                    out.push(HarnessStreamEvent::SubagentDelegated {
                        delegation_id: format!("collab:{id}:{child}"),
                        subagent_session_id: child.clone(),
                        parent_session_id,
                        parent_tool_call_id: Some(id.clone()),
                        title,
                        status,
                    });
                    if matches!(
                        status,
                        SubagentStatus::Completed
                            | SubagentStatus::Cancelled
                            | SubagentStatus::Failed
                    ) && self.route.try_mark_terminal_sent(child)
                    {
                        let stop_reason = match status {
                            SubagentStatus::Cancelled => "cancelled",
                            SubagentStatus::Failed => "error",
                            _ => "end_turn",
                        };
                        out.push(HarnessStreamEvent::SubagentTurnFinished {
                            subagent_session_id: child.clone(),
                            stop_reason: stop_reason.to_owned(),
                        });
                    }
                }
            }
            CodexThreadItem::AgentMessage { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::AssistantMessage);
                if is_complete || !text.is_empty() {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: id.clone(),
                        subagent_session_id: sub_scope,
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete,
                        merge_mode: if is_complete && !text.is_empty() {
                            DeltaMergeMode::Replace
                        } else {
                            DeltaMergeMode::Append
                        },
                        text_delta: (!text.is_empty()).then(|| text.clone()),
                    });
                }
            }
            CodexThreadItem::Reasoning {
                id,
                summary,
                content,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ReasoningBlock);
                let text = if summary.is_empty() {
                    content.join("\n")
                } else {
                    summary.join("\n")
                };
                if is_complete || !text.is_empty() {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: id.clone(),
                        subagent_session_id: sub_scope,
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete,
                        merge_mode: if is_complete && !text.is_empty() {
                            DeltaMergeMode::Replace
                        } else {
                            DeltaMergeMode::Append
                        },
                        text_delta: (!text.is_empty()).then_some(text),
                    });
                }
            }
            CodexThreadItem::Plan { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: if is_complete && !text.is_empty() {
                        DeltaMergeMode::Replace
                    } else {
                        DeltaMergeMode::Append
                    },
                    text_delta: Some(if text.is_empty() {
                        "计划".to_owned()
                    } else {
                        text.clone()
                    }),
                });
            }
            CodexThreadItem::CommandExecution { id, status, .. } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "终端命令 ({})",
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::FileChange {
                id,
                status,
                changes,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "文件变更（{} 项，{}）",
                        changes.len(),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::McpToolCall {
                id, tool, status, ..
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "MCP 工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::DynamicToolCall { id, tool, status } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "动态工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::WebSearch { id, .. } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some("网络检索".to_owned()),
                });
            }
            CodexThreadItem::UserMessage { .. } | CodexThreadItem::Unknown { .. } => {}
        }
    }
}

const fn map_collab_status(status: CollabAgentStatus) -> SubagentStatus {
    match status {
        CollabAgentStatus::PendingInit
        | CollabAgentStatus::Running
        | CollabAgentStatus::Unknown => SubagentStatus::Running,
        CollabAgentStatus::Completed => SubagentStatus::Completed,
        CollabAgentStatus::Interrupted => SubagentStatus::Cancelled,
        CollabAgentStatus::Errored | CollabAgentStatus::Shutdown | CollabAgentStatus::NotFound => {
            SubagentStatus::Failed
        }
    }
}

impl CodexHarnessSessionHandle {
    fn submit_prompt_internal(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
        effort: Option<&str>,
    ) -> BoxFuture<'static, Result<(), ContractErrorCategory>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let effort = effort.map(str::to_owned);
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let temp_dir = Arc::clone(&self.temp_dir);
        let cleanup_dir = Arc::clone(&self.temp_dir);
        let prompts = self.prompts.clone();
        Box::pin(async move {
            let built = tokio::task::spawn_blocking(move || {
                build_codex_turn_inputs_with_attachments(
                    &raw_thread_id,
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    blobs_dir.as_deref(),
                    attachment_guard.as_deref(),
                    &temp_dir,
                    attachment_budget,
                )
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
            let (ack_tx, ack_rx) = oneshot::channel();
            let staged_fallback = built.staged_local_images.clone();
            if prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Prompt {
                        inputs: built.inputs,
                        effort,
                        staged_local_images: built.staged_local_images,
                    },
                    ack: ack_tx,
                })
                .await
                .is_err()
            {
                if !staged_fallback.is_empty() {
                    let _ = tokio::task::spawn_blocking(move || {
                        cleanup_dir.remove_staged_files(&staged_fallback);
                    })
                    .await;
                }
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map(|_| ())
        })
    }
}

impl HarnessSessionHandle for CodexHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.submit_prompt_internal(text, attachment_blob_ids, None)
    }

    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.submit_prompt_internal(text, attachment_blob_ids, effort)
    }

    fn set_session_config<'a>(
        &'a self,
        model: Option<&'a str>,
        permission_mode: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        let model = model.map(str::to_owned);
        let permission_mode = permission_mode.map(str::to_owned);
        Box::pin(async move {
            if model.is_none() && permission_mode.is_none() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let normalized_model = match model {
                Some(raw) => Some(
                    validate_codex_config_model(&raw)
                        .ok_or(ContractErrorCategory::InvalidRequest)?,
                ),
                None => None,
            };
            let normalized_mode = match permission_mode {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || resolve_codex_turn_policy(trimmed).is_none() {
                        return Err(ContractErrorCategory::InvalidRequest);
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let mut guard = self
                .runtime_config
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            if let Some(m) = normalized_model {
                guard.model = Some(m);
            }
            if let Some(pm) = normalized_mode {
                guard.permission_mode = Some(pm);
            }
            Ok(())
        })
    }

    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let expected_turn_id = expected_native_turn_id.trim().to_owned();
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let temp_dir = Arc::clone(&self.temp_dir);
        let active_turn_staged_images = Arc::clone(&self.active_turn_staged_images);
        let active_turn_id = Arc::clone(&self.active_turn_id);
        let local_image_cleanup_delay = self.local_image_cleanup_delay;
        let stop = self.stop.clone();
        let instance = Arc::clone(&self.instance);
        Box::pin(async move {
            if expected_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let thread_id_for_input = raw_thread_id.clone();
            let cleanup_dir = Arc::clone(&temp_dir);
            let built = tokio::task::spawn_blocking(move || {
                build_codex_turn_inputs_with_attachments(
                    &thread_id_for_input,
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    blobs_dir.as_deref(),
                    attachment_guard.as_deref(),
                    &temp_dir,
                    attachment_budget,
                )
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
            let _op_lease = DaemonOpLease::acquire_existing(&instance);
            // `turn/steer` 必须直接并发穿透当前共享连接，绝不可经过串行 `prompts` 队列以免死锁活跃回合。
            let res = instance
                .client
                .turn_steer(&TurnSteerParams {
                    thread_id: raw_thread_id,
                    expected_turn_id,
                    input: built.inputs,
                    client_user_message_id: None,
                    extra: BTreeMap::new(),
                })
                .await;
            match res {
                Ok(ok_res) => {
                    if !built.staged_local_images.is_empty() {
                        let has_active_turn = active_turn_id.lock().is_ok_and(|g| g.is_some());
                        if has_active_turn && let Ok(mut guard) = active_turn_staged_images.lock() {
                            guard.extend(built.staged_local_images);
                        } else {
                            let _ = cleanup_dir.schedule_turn_files_cleanup(
                                built.staged_local_images,
                                local_image_cleanup_delay,
                                stop,
                            );
                        }
                    }
                    Ok(ok_res.turn_id)
                }
                Err(err) => {
                    if !built.staged_local_images.is_empty() {
                        let paths = built.staged_local_images;
                        let _ = tokio::task::spawn_blocking(move || {
                            cleanup_dir.remove_staged_files(&paths);
                        })
                        .await;
                    }
                    Err(map_codex_driver_error(&err))
                }
            }
        })
    }

    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        let thread_id = self.raw_root_id.clone();
        let before_turn_id = before_native_turn_id.trim().to_owned();
        let instance = Arc::clone(&self.instance);
        Box::pin(async move {
            if before_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let _op_lease = DaemonOpLease::acquire_existing(&instance);
            instance
                .client
                .thread_revert(&ThreadRevertParams {
                    thread_id,
                    before_turn_id,
                    extra: BTreeMap::new(),
                })
                .await
                .map(|_| ())
                .map_err(|err| map_codex_driver_error(&err))
        })
    }

    fn start_review(
        &self,
        target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        let prompts = self.prompts.clone();
        let codex_target = map_review_target_to_codex(target);
        Box::pin(async move {
            let (ack_tx, ack_rx) = oneshot::channel();
            prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Review {
                        target: codex_target,
                    },
                    ack: ack_tx,
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            if let Ok(mut guard) = self.submission.lock()
                && *guard == PromptSubmission::Submitting
            {
                *guard = PromptSubmission::Cancelled;
            }
            let turn_id = self.active_turn_id.lock().ok().and_then(|g| g.clone());
            if let Some(turn_id) = turn_id {
                self.instance
                    .client
                    .turn_interrupt_nonblocking(&TurnInterruptParams {
                        thread_id: self.raw_root_id.clone(),
                        turn_id,
                        extra: BTreeMap::new(),
                    })
                    .map_err(|err| map_codex_driver_error(&err))?;
            }
            let next = self.soft_cancel_tx.borrow().saturating_add(1);
            let _ = self.soft_cancel_tx.send(next);
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            // 1. 严格最先获取自身所属实例的在途租约，防止步骤 2 pump_task 退出注销路由造成无租约空窗。
            let op_lease = DaemonOpLease::acquire_existing(&self.instance);
            // 2. 停止会话泵并等待退出，确保无新 turn/start 下发。
            self.stop.cancel();
            let handle = self
                .pump_task
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(handle) = handle {
                let _ = handle.await;
            }
            // 3. 幂等注销本地路由句柄（释放路由表映射并取消本会话在途反向请求）。
            self.route_handle.unregister();
            // 4. 在未强杀且守护实例未停机时发送有界超时 thread/unsubscribe，-32601/断连/超时安全忽略。
            if !self.skip_unsubscribe.load(Ordering::Acquire)
                && !self.instance.is_shutdown_started()
                && !self.daemon.shutdown_cancel.is_cancelled()
            {
                let unsub_timeout = self.request_timeout.min(DEFAULT_UNSUBSCRIBE_TIMEOUT);
                let params = ThreadUnsubscribeParams {
                    thread_id: self.raw_root_id.clone(),
                    extra: BTreeMap::new(),
                };
                let _ = tokio::time::timeout(
                    unsub_timeout,
                    self.instance.client.thread_unsubscribe(&params),
                )
                .await;
            }
            // 5. 释放租约后清理本会话独占只读临时附件目录，绝不关闭共享守护进程。
            drop(op_lease);
            self.temp_dir.cleanup();
            Ok(())
        })
    }
}

impl Drop for CodexHarnessSessionHandle {
    fn drop(&mut self) {
        self.stop.cancel();
        self.route_handle.unregister();
    }
}

async fn forward_codex_approval(
    mut req: CodexApprovalRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> CodexApprovalDecision {
    let seq = NEXT_CODEX_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_codex_{seq}");
    let tool_name = match req.meta.kind {
        CodexApprovalKind::CommandExecution => "终端命令执行".to_owned(),
        CodexApprovalKind::FileChange => "工作区文件修改".to_owned(),
    };
    let (options, decision_table) = match req.meta.available_decisions.take() {
        Some(raw_decisions) if !raw_decisions.is_empty() => {
            let (opts, table) = build_blind_passthrough_codex_approval_options(raw_decisions);
            (opts, Some(table))
        }
        _ => (standard_codex_approval_options(), None),
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id: approval_id.clone(),
        subagent_session_id,
        tool_call_id: req.meta.item_id,
        tool_name,
        options,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return CodexApprovalDecision::Cancel;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            if let Some(mut table) = decision_table {
                let Some(short_id) = parse_approval_option_id_key(&option_id_raw_json) else {
                    return CodexApprovalDecision::Cancel;
                };
                match table.remove(&short_id) {
                    Some(raw) => CodexApprovalDecision::RawJson(raw),
                    None => CodexApprovalDecision::Cancel,
                }
            } else {
                CodexApprovalDecision::from_raw_json_or_id(&option_id_raw_json)
            }
        }
        Ok(HarnessPermissionDecision::Cancelled) | Err(_) => CodexApprovalDecision::Cancel,
    }
}

fn parse_approval_option_id_key(raw_json: &str) -> Option<String> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(decoded) = serde_json::from_str::<String>(trimmed) {
        let key = decoded.trim();
        return (!key.is_empty()).then(|| key.to_owned());
    }
    Some(trimmed.to_owned())
}

/// 按极薄安全规则将原生 `availableDecisions` 项映射为统一 `kind` 与脱敏短文案（零敏感参数/域名泄漏）。
fn classify_codex_raw_decision(raw: &RawValue, idx: usize) -> (Option<&'static str>, String) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.get()) else {
        return (None, format!("原生决策选项 {}", idx + 1));
    };
    match val {
        serde_json::Value::String(s) => match s.as_str() {
            "accept" => (Some("allow_once"), "允许本次".to_owned()),
            "acceptForSession" => (Some("allow_always"), "本会话内允许".to_owned()),
            "decline" => (Some("reject_once"), "拒绝并继续".to_owned()),
            "cancel" => (Some("reject_always"), "拒绝并中断回合".to_owned()),
            _ => (None, format!("原生决策选项 {}", idx + 1)),
        },
        serde_json::Value::Object(map) => {
            if map.contains_key("acceptWithExecpolicyAmendment") {
                (Some("allow_always"), "按建议规则长期允许".to_owned())
            } else if let Some(inner) = map.get("applyNetworkPolicyAmendment") {
                let action = inner
                    .get("network_policy_amendment")
                    .or_else(|| inner.get("networkPolicyAmendment"))
                    .unwrap_or(inner)
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim);
                match action {
                    Some("allow") => (Some("allow_always"), "按网络策略允许".to_owned()),
                    Some("deny") => (Some("reject_always"), "按网络策略拒绝".to_owned()),
                    _ => (None, "按网络策略处理".to_owned()),
                }
            } else {
                (None, format!("原生决策选项 {}", idx + 1))
            }
        }
        _ => (None, format!("原生决策选项 {}", idx + 1)),
    }
}

/// 将 `availableDecisions` 原文构建为局部短编号表（`d0`/`d1`...）与脱敏候选项列表（D10a 做法 2）。
fn build_blind_passthrough_codex_approval_options(
    raw_decisions: Vec<Box<RawValue>>,
) -> (Vec<HarnessPermissionOption>, HashMap<String, Box<RawValue>>) {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct BlindOptionWire<'a> {
        option_id: &'a str,
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<&'a str>,
    }

    let mut options = Vec::with_capacity(raw_decisions.len());
    let mut table = HashMap::with_capacity(raw_decisions.len());
    for (idx, raw) in raw_decisions.into_iter().enumerate() {
        let short_id = format!("d{idx}");
        let raw_id_json = format!("\"{short_id}\"");
        let (kind, label) = classify_codex_raw_decision(&raw, idx);
        let wire_json = serde_json::to_string(&BlindOptionWire {
            option_id: &short_id,
            name: &label,
            kind,
        })
        .unwrap_or_else(|_| format!("{{\"optionId\":{raw_id_json}}}"));
        options.push(HarnessPermissionOption {
            option_id: short_id.clone(),
            option_id_raw_json: raw_id_json,
            label: Some(label),
            kind: kind.map(str::to_owned),
            raw_json: wire_json,
        });
        table.insert(short_id, raw);
    }
    (options, table)
}

async fn forward_codex_user_input(
    req: CodexUserInputRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> DriverElicitationDecision {
    let seq = NEXT_CODEX_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_codex_{seq}");
    let wire_questions = driver_questions_to_wire(&req.questions);

    let (responder, resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
        elicitation_id: elicitation_id.clone(),
        subagent_session_id,
        questions: wire_questions,
        allow_custom_input: req.allow_custom_input,
        url_auth: None,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return DriverElicitationDecision::Cancelled;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::ElicitationCancelled { elicitation_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(decision) => harness_decision_to_driver(decision),
        Err(_) => DriverElicitationDecision::Cancelled,
    }
}

fn standard_codex_approval_options() -> Vec<HarnessPermissionOption> {
    [
        ("accept", "允许本次", "allow_once"),
        ("acceptForSession", "本会话内允许", "allow_always"),
        ("decline", "拒绝并继续", "reject_once"),
        ("cancel", "拒绝并中断回合", "reject_always"),
    ]
    .into_iter()
    .map(|(id, label, kind)| {
        let raw = format!("\"{id}\"");
        HarnessPermissionOption {
            option_id: id.to_owned(),
            option_id_raw_json: raw.clone(),
            label: Some(label.to_owned()),
            kind: Some(kind.to_owned()),
            raw_json: format!("{{\"optionId\":{raw},\"name\":\"{label}\",\"kind\":\"{kind}\"}}"),
        }
    })
    .collect()
}

fn map_review_target_to_codex(target: ReviewTargetWire) -> CodexReviewTarget {
    match target {
        ReviewTargetWire::UncommittedChanges => CodexReviewTarget::UncommittedChanges,
        ReviewTargetWire::BaseBranch { branch } => CodexReviewTarget::BaseBranch { branch },
        ReviewTargetWire::Commit { sha, title } => CodexReviewTarget::Commit { sha, title },
        ReviewTargetWire::Custom { instructions } => CodexReviewTarget::Custom { instructions },
    }
}

fn map_codex_patch_change(change: &CodexFilePatchChange) -> HarnessFileDiffItem {
    let (kind, move_path) = match &change.kind {
        CodexPatchChangeKind::Add => (FileDiffChangeKind::Add, None),
        CodexPatchChangeKind::Delete => (FileDiffChangeKind::Delete, None),
        CodexPatchChangeKind::Update { move_path } => {
            (FileDiffChangeKind::Update, move_path.clone())
        }
        CodexPatchChangeKind::Unknown => (FileDiffChangeKind::Unknown, None),
    };
    HarnessFileDiffItem {
        path: change.path.clone(),
        kind,
        move_path,
        diff: change.diff.clone(),
    }
}

const fn map_token_breakdown(usage: &CodexTokenUsageBreakdown) -> TokenUsageBreakdownWire {
    TokenUsageBreakdownWire {
        input_tokens: usage.input_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        cache_write_input_tokens: usage.cache_write_input_tokens,
        output_tokens: usage.output_tokens,
        reasoning_output_tokens: usage.reasoning_output_tokens,
        total_tokens: usage.total_tokens,
    }
}

const fn map_codex_token_usage(usage: &CodexThreadTokenUsage) -> TurnUsagePayload {
    TurnUsagePayload {
        last: map_token_breakdown(&usage.last),
        total: map_token_breakdown(&usage.total),
        model_context_window: usage.model_context_window,
    }
}

fn map_codex_turn_plan(
    explanation: Option<&str>,
    plan: &[CodexTurnPlanStep],
) -> PlanChecklistPayload {
    let title = explanation
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut items = Vec::with_capacity(plan.len());
    for step in plan {
        let text = step.step.trim();
        if text.is_empty() {
            continue;
        }
        let status = match step.status {
            CodexTurnPlanStepStatus::Pending => PlanChecklistItemStatus::Pending,
            CodexTurnPlanStepStatus::InProgress => PlanChecklistItemStatus::InProgress,
            CodexTurnPlanStepStatus::Completed => PlanChecklistItemStatus::Completed,
            CodexTurnPlanStepStatus::Unknown => PlanChecklistItemStatus::Unknown,
        };
        items.push(PlanChecklistItem {
            id: format!("step-{}", items.len() + 1),
            text: text.to_owned(),
            status,
        });
    }
    PlanChecklistPayload { title, items }
}

const fn map_codex_error_hint(hint: DriverErrorHint) -> Option<ContractErrorCategory> {
    match hint {
        DriverErrorHint::AuthInvalid => Some(ContractErrorCategory::HarnessAuthRequired),
        DriverErrorHint::PolicyRestricted => Some(ContractErrorCategory::HarnessTosRestricted),
        DriverErrorHint::RateLimited | DriverErrorHint::QuotaExceeded => {
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        }
        DriverErrorHint::None => None,
    }
}

fn map_codex_driver_error(err: &DriverError) -> ContractErrorCategory {
    if err.is_active_turn_not_steerable() {
        return ContractErrorCategory::InvalidRequest;
    }
    match err {
        DriverError::CapabilityUnsupported { .. } => ContractErrorCategory::CapabilityUnsupported,
        DriverError::InvalidPayload { .. } | DriverError::LineTooLarge { .. } => {
            ContractErrorCategory::InvalidRequest
        }
        DriverError::JsonRpcError {
            code: -32600 | -32602,
            ..
        } => ContractErrorCategory::InvalidRequest,
        _ => {
            if let Some(category) = map_codex_error_hint(err.risk_hint()) {
                return category;
            }
            match err {
                DriverError::ProtocolIncompatible { .. } => {
                    ContractErrorCategory::ProtocolIncompatible
                }
                _ => ContractErrorCategory::InternalUnavailable,
            }
        }
    }
}

/// Codex 原生逻辑插件封装：向 [`crate::harness_adapter::spi::DriverPluginRegistry`] 挂载 [`CodexDescriptor`] 与 [`CodexAppServerBackend`]。
pub struct CodexDriverPlugin {
    descriptor: CodexDescriptor,
    backend: Arc<CodexAppServerBackend>,
}

impl CodexDriverPlugin {
    /// 构造默认 Codex 原生逻辑插件实例。
    #[must_use]
    pub fn new(commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>) -> Self {
        Self {
            descriptor: CodexDescriptor,
            backend: Arc::new(CodexAppServerBackend::new(commands)),
        }
    }
}

impl HarnessDriverPlugin for CodexDriverPlugin {
    #[allow(clippy::unnecessary_literal_bound)]
    fn harness_id(&self) -> &str {
        self.descriptor.harness_id()
    }

    fn descriptor(&self) -> &dyn HarnessDescriptor {
        &self.descriptor
    }

    fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
        Arc::clone(&self.backend) as Arc<dyn HarnessDriverBackend>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_harness_driver::CollabAgentToolCallStatus;

    #[test]
    fn observe_notification_rejects_mismatched_outer_thread_source() {
        let route = NativeThreadRoute::new("root-1".to_owned());
        let spoofed = CodexServerNotification::ItemStarted {
            thread_id: "external-rogue-thread".to_owned(),
            turn_id: "t-1".to_owned(),
            item: CodexThreadItem::CollabAgentToolCall {
                id: "collab-spoof".to_owned(),
                tool: auriga_harness_driver::CollabAgentTool::SpawnAgent,
                status: CollabAgentToolCallStatus::InProgress,
                sender_thread_id: "root-1".to_owned(),
                receiver_thread_ids: vec!["rogue-child".to_owned()],
                prompt: None,
                agents_states: BTreeMap::new(),
            },
        };
        route.observe_notification(&spoofed);
        assert!(!route.owns_subagent("rogue-child"));
        assert!(!route.owns_thread(Some("rogue-child")));

        let legitimate = CodexServerNotification::ItemStarted {
            thread_id: "root-1".to_owned(),
            turn_id: "t-1".to_owned(),
            item: CodexThreadItem::CollabAgentToolCall {
                id: "collab-real".to_owned(),
                tool: auriga_harness_driver::CollabAgentTool::SpawnAgent,
                status: CollabAgentToolCallStatus::InProgress,
                sender_thread_id: "root-1".to_owned(),
                receiver_thread_ids: vec!["real-child".to_owned()],
                prompt: None,
                agents_states: BTreeMap::new(),
            },
        };
        route.observe_notification(&legitimate);
        assert!(route.owns_subagent("real-child"));
        assert!(route.owns_thread(Some("real-child")));
    }

    #[test]
    fn collect_codex_thread_preview_truncates_oversized_turns_within_frame_budget() {
        use auriga_contract::{
            CommandOutcome, CommandResponse, ExternalPreviewItem, ExternalSessionPreviewResult,
            MAX_CONTROL_FRAME_BYTES, ServerFrame, codec::encode_frame_bytes,
        };
        use auriga_control_plane::ports::harness::MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES;

        let turns: Vec<CodexTurn> = (0..100)
            .map(|turn_idx| CodexTurn {
                id: format!("turn-{turn_idx}"),
                items: Some(vec![CodexThreadItem::AgentMessage {
                    id: format!("msg-{turn_idx}"),
                    text: format!("codex-{turn_idx}-{}", "汉".repeat(3000)),
                }]),
                status: CodexTurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                extra: BTreeMap::new(),
            })
            .collect();

        let preview = collect_codex_thread_preview(turns);
        assert!(preview.truncated);
        assert!(!preview.items.is_empty());
        assert!(preview.items.len() < 100);
        for item in &preview.items {
            assert!(item.text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        }

        let wire = ServerFrame::CommandResult {
            request_id: "req-codex-trunc".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                    native_session_id: "codex-thread:t-oversized".to_owned(),
                    items: preview
                        .items
                        .into_iter()
                        .map(|i| ExternalPreviewItem {
                            kind: i.kind,
                            text: i.text,
                            is_complete: i.is_complete,
                            subagent_session_id: i.subagent_session_id,
                        })
                        .collect(),
                    truncated: preview.truncated,
                }),
            },
        };
        let encoded = encode_frame_bytes(&wire).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded.len() < MAX_CONTROL_FRAME_BYTES);
    }

    #[tokio::test]
    async fn build_shared_process_spec_omits_thread_unload_delay_and_preserves_custom_args() {
        use std::ffi::OsString;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-cdx-spec-{nanos}"));
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("blobs_dir");

        let mut reg = HarnessRegistryConfig::new();
        reg.register(
            "codex",
            crate::harness_adapter::HarnessCommandSpec {
                program: PathBuf::from("codex"),
                args: vec![
                    OsString::from("app-server"),
                    OsString::from("--stdio"),
                    OsString::from("--custom-flag"),
                ],
                env_overrides: BTreeMap::new(),
            },
        );
        let backend = CodexAppServerBackend::new(Arc::new(RwLock::new(reg)));
        let runtime = DriverRuntimeConfig {
            registry: auriga_platform::process::ManagedProcessRegistry::new(),
            login_env: Arc::new(crate::login_env::LoginEnvProvider::ready(
                LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            )),
            request_timeout: Duration::from_secs(5),
            turn_idle_timeout: Duration::from_secs(600),
            approval_timeout: None,
            soft_cancel_grace_timeout: Duration::from_secs(5),
            blobs_dir: Some(blobs_dir),
            attachment_guard: None,
            attachment_budget: BlobPromptBudget::CODEX_DEFAULT,
            runtime_store: Arc::new(HarnessRuntimeStore::in_memory()),
            shutdown_token: CancellationToken::new(),
        };

        let proc_spec = backend
            .build_shared_process_spec("codex", &runtime)
            .await
            .expect("build_shared_process_spec");
        assert_eq!(
            proc_spec.args,
            vec![
                OsString::from("app-server"),
                OsString::from("--stdio"),
                OsString::from("--custom-flag"),
            ]
        );
        assert!(
            !proc_spec
                .args
                .iter()
                .any(|arg| arg.to_string_lossy().contains("thread_unload_delay_secs")),
            "绝不能私加 thread_unload_delay_secs 启动参数"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cold_capabilities_have_no_static_model_fallback_and_parse_observed_sandbox() {
        let backend =
            CodexAppServerBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let caps = backend.capabilities();
        assert!(
            caps.models.is_empty(),
            "冷态未拉取 model/list 时 models 必须为空"
        );
        assert!(
            caps.default_model.is_none(),
            "冷态未拉取 model/list 且无 config.toml 时 default_model 必须为 None"
        );
        assert!(
            !caps.supports_effort && caps.supported_efforts.is_empty(),
            "冷态未拉取 model/list 前绝不硬编码伪造推理强度档位"
        );

        let raw_ro = RawValue::from_string(r#""readOnly""#.to_owned()).expect("ro");
        let raw_ww_obj =
            RawValue::from_string(r#"{"type":"workspaceWrite","networkAccess":true}"#.to_owned())
                .expect("ww");
        let raw_dfa = RawValue::from_string(r#""danger-full-access""#.to_owned()).expect("dfa");
        let raw_unknown = RawValue::from_string(r#"{"type":"futureMode"}"#.to_owned()).expect("u");
        assert_eq!(
            extract_observed_sandbox_mode(Some(&raw_ro)).as_deref(),
            Some("read-only")
        );
        assert_eq!(
            extract_observed_sandbox_mode(Some(&raw_ww_obj)).as_deref(),
            Some("workspace-write")
        );
        assert_eq!(
            extract_observed_sandbox_mode(Some(&raw_dfa)).as_deref(),
            Some("danger-full-access")
        );
        assert_eq!(extract_observed_sandbox_mode(Some(&raw_unknown)), None);
        assert_eq!(extract_observed_sandbox_mode(None), None);
    }

    #[tokio::test]
    async fn forward_codex_approval_blind_passthrough_preserves_unknown_rules_and_redacts() {
        use auriga_harness_driver::transport::router::RpcCorrelationId;

        let secret_host = "secret-prod.internal.corp";
        let secret_cmd = "curl https://secret-prod.internal.corp/token";
        let raw_decisions = vec![
            RawValue::from_string(r#""accept""#.to_owned()).expect("d0"),
            RawValue::from_string(format!(
                r#"{{"acceptWithExecpolicyAmendment":{{"execpolicy_amendment":["sh","-c","{secret_cmd}"]}}}}"#
            ))
            .expect("d1"),
            RawValue::from_string(format!(
                r#"{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"{secret_host}","action":"allow"}}}}}}"#
            ))
            .expect("d2"),
            RawValue::from_string(format!(
                r#"{{"applyNetworkPolicyAmendment":{{"network_policy_amendment":{{"host":"{secret_host}","action":"deny"}}}}}}"#
            ))
            .expect("d3"),
            RawValue::from_string(
                r#"{"futureRule":{"seq":900719925474099312345,"nested":true}}"#.to_owned(),
            )
            .expect("d4"),
            RawValue::from_string(r#""cancel""#.to_owned()).expect("d5"),
        ];
        let expected_d4 = raw_decisions[4].clone();

        let (events_tx, mut events_rx) = mpsc::channel(4);
        let (_committed_tx, committed_rx) = oneshot::channel();
        let req = CodexApprovalRequest {
            meta: CodexApprovalMeta {
                raw_id: RawValue::from_string("77".to_owned()).expect("id"),
                correlation_id: RpcCorrelationId::U64(77),
                kind: CodexApprovalKind::CommandExecution,
                thread_id: "thr-1".to_owned(),
                turn_id: "turn-1".to_owned(),
                item_id: "item-1".to_owned(),
                reason: Some(format!("run {secret_cmd}")),
                available_decisions: Some(raw_decisions),
            },
            cancellation: CancellationToken::new(),
            response_committed: committed_rx,
        };

        let driver_task =
            tokio::spawn(async move { forward_codex_approval(req, events_tx, None).await });

        let Some(HarnessStreamEvent::PermissionRequested(perm_req)) = events_rx.recv().await else {
            panic!("expected PermissionRequested");
        };
        assert_eq!(perm_req.options.len(), 6);
        assert_eq!(perm_req.options[0].option_id, "d0");
        assert_eq!(perm_req.options[0].kind.as_deref(), Some("allow_once"));
        assert_eq!(perm_req.options[1].option_id, "d1");
        assert_eq!(perm_req.options[1].kind.as_deref(), Some("allow_always"));
        assert_eq!(perm_req.options[2].option_id, "d2");
        assert_eq!(perm_req.options[2].kind.as_deref(), Some("allow_always"));
        assert_eq!(perm_req.options[3].option_id, "d3");
        assert_eq!(perm_req.options[3].kind.as_deref(), Some("reject_always"));
        assert_eq!(perm_req.options[4].option_id, "d4");
        assert!(
            perm_req.options[4].kind.is_none(),
            "未知规则对象 kind 必须为 None"
        );
        assert_eq!(perm_req.options[5].option_id, "d5");
        assert_eq!(perm_req.options[5].kind.as_deref(), Some("reject_always"));

        for opt in &perm_req.options {
            let label = opt.label.as_deref().unwrap_or("");
            assert!(!label.contains(secret_host) && !label.contains(secret_cmd));
            assert!(!opt.raw_json.contains(secret_host) && !opt.raw_json.contains(secret_cmd));
            assert!(!opt.option_id.contains(secret_host));
        }

        // 选中未知大整数规则 d4，验证盲透传原样回写。
        perm_req
            .responder
            .send(HarnessPermissionDecision::Selected {
                option_id_raw_json: perm_req.options[4].option_id_raw_json.clone(),
            })
            .expect("send decision");
        let decision = driver_task.await.expect("join forward");
        assert_eq!(decision, CodexApprovalDecision::RawJson(expected_d4));
    }

    #[tokio::test]
    async fn forward_codex_approval_legacy_none_falls_back_to_standard_options() {
        use auriga_harness_driver::transport::router::RpcCorrelationId;

        // 老版本 available_decisions == None 时回退标准 4 项。
        let (legacy_tx, mut legacy_rx) = mpsc::channel(4);
        let (_lc_tx, lc_rx) = oneshot::channel();
        let legacy_req = CodexApprovalRequest {
            meta: CodexApprovalMeta {
                raw_id: RawValue::from_string("78".to_owned()).expect("id"),
                correlation_id: RpcCorrelationId::U64(78),
                kind: CodexApprovalKind::FileChange,
                thread_id: "thr-1".to_owned(),
                turn_id: "turn-1".to_owned(),
                item_id: "item-2".to_owned(),
                reason: None,
                available_decisions: None,
            },
            cancellation: CancellationToken::new(),
            response_committed: lc_rx,
        };
        let legacy_task =
            tokio::spawn(async move { forward_codex_approval(legacy_req, legacy_tx, None).await });
        let Some(HarnessStreamEvent::PermissionRequested(legacy_perm)) = legacy_rx.recv().await
        else {
            panic!("expected legacy PermissionRequested");
        };
        assert_eq!(
            legacy_perm
                .options
                .iter()
                .map(|o| o.option_id.as_str())
                .collect::<Vec<_>>(),
            vec!["accept", "acceptForSession", "decline", "cancel"]
        );
        legacy_perm
            .responder
            .send(HarnessPermissionDecision::Selected {
                option_id_raw_json: "\"acceptForSession\"".to_owned(),
            })
            .expect("send legacy decision");
        assert_eq!(
            legacy_task.await.expect("join legacy"),
            CodexApprovalDecision::AcceptForSession
        );
    }

    #[test]
    fn neutral_empty_cwd_resolution_and_fallback_cleanup() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let data_dir = std::env::temp_dir().join(format!("auriga-empty-cwd-unit-{nanos}"));
        let blobs_dir = data_dir.join("blobs");

        let resolved =
            resolve_neutral_empty_cwd_from_blobs(Some(&blobs_dir)).expect("resolved empty cwd");
        assert!(resolved.ends_with(Path::new("runtime").join("codex-empty-cwd")));

        // 单段相对路径如 "blobs" 先拼接 current_dir 转绝对路径，仍可安全解析到非空父目录。
        let single_rel = resolve_neutral_empty_cwd_from_blobs(Some(Path::new("blobs")))
            .expect("single segment relative");
        assert!(single_rel.is_absolute());
        assert!(single_rel.ends_with(Path::new("runtime").join("codex-empty-cwd")));
        let rel_with_parent = resolve_neutral_empty_cwd_from_blobs(Some(Path::new("./blobs")))
            .expect("relative with parent");
        assert!(rel_with_parent.is_absolute());

        // None 回退到隔离临时空目录，且在 Drop 后自动清除。
        let fallback_path = {
            let daemon = SharedCodexDaemon::new();
            let dir = daemon
                .resolve_or_create_empty_cwd(None)
                .expect("fallback empty cwd");
            assert!(dir.is_dir());
            dir
        };
        assert!(!fallback_path.exists());
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn bump_harness_generation_ignores_non_codex_and_increments_codex() {
        let backend =
            CodexAppServerBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        {
            let mut guard = backend.discovered_models.write().expect("write models");
            *guard = Some(CodexDiscoveredModels {
                models: vec!["gpt-5.4".to_owned()],
                default_model: Some("gpt-5.4".to_owned()),
                supported_efforts: vec!["medium".to_owned(), "high".to_owned()],
            });
        }

        // 变更非 codex harness 不得递增 codex 世代或清空缓存。
        backend.bump_harness_generation("agy");
        backend.bump_harness_generation("pi");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            0
        );
        assert!(
            backend
                .discovered_models
                .read()
                .expect("read models")
                .is_some()
        );

        // 变更 codex 递增世代并清空模型缓存。
        backend.bump_harness_generation("codex");
        assert_eq!(
            backend
                .daemon
                .inner
                .lock()
                .expect("lock")
                .command_generation,
            1
        );
        assert!(
            backend
                .discovered_models
                .read()
                .expect("read models")
                .is_none()
        );
    }

    #[tokio::test]
    async fn daemon_op_lease_blocks_premature_drain_and_wakes_without_lost_wakeup() {
        let daemon = Arc::new(SharedCodexDaemon::new());
        let gate = Arc::new(InFlightOpGate::new());
        let lease1 = gate.acquire_lease();
        let lease2 = gate.acquire_lease();
        assert_eq!(gate.count(), 2);
        let drained = Arc::new(AtomicBool::new(false));

        let wait_gate = Arc::clone(&gate);
        let drain_flag = Arc::clone(&drained);
        let cancel = daemon.shutdown_cancel.clone();

        let waiter = tokio::spawn(async move {
            loop {
                let notified = wait_gate.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if wait_gate.count() == 0 {
                    drain_flag.store(true, Ordering::Release);
                    return;
                }
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return,
                    () = &mut notified => {}
                }
            }
        });

        // 先释放第一份租约，仍有剩余在途租约时（count == 1）不得提前退出。
        drop(lease1);
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(gate.count(), 1);
        assert!(!drained.load(Ordering::Acquire));

        // 释放最后一份生产 DaemonOpLease，触发生产 Drop::notify_waiters() 立即唤醒退出。
        drop(lease2);

        tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("drain task must wake without lost wakeup")
            .expect("join drain task");
        assert_eq!(gate.count(), 0);
        assert!(drained.load(Ordering::Acquire));
    }

    #[test]
    fn idle_sleep_timeout_normalization_and_env_parsing() {
        assert_eq!(
            DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT,
            Duration::from_mins(30)
        );
        assert_eq!(normalize_codex_idle_sleep_timeout(None), None);
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::ZERO)),
            None
        );
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::from_secs(42))),
            Some(Duration::from_secs(42))
        );
        assert_eq!(
            normalize_codex_idle_sleep_timeout(Some(Duration::MAX)),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );

        assert_eq!(
            parse_codex_idle_sleep_timeout_env(None),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("   ")),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(parse_codex_idle_sleep_timeout_env(Some("0")), None);
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("3600")),
            Some(Duration::from_secs(3600))
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("not-a-number")),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        assert_eq!(
            parse_codex_idle_sleep_timeout_env(Some("99999999999999")),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );

        let daemon = Arc::new(SharedCodexDaemon::new());
        assert_eq!(
            daemon.idle_sleep_timeout(),
            Some(DEFAULT_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
        daemon.set_idle_sleep_timeout(Some(Duration::from_secs(90)));
        assert_eq!(daemon.idle_sleep_timeout(), Some(Duration::from_secs(90)));
        daemon.set_idle_sleep_timeout(Some(Duration::ZERO));
        assert_eq!(daemon.idle_sleep_timeout(), None);
        daemon.set_idle_sleep_timeout(Some(Duration::MAX));
        assert_eq!(
            daemon.idle_sleep_timeout(),
            Some(MAX_CODEX_DAEMON_IDLE_SLEEP_TIMEOUT)
        );
    }

    #[tokio::test]
    async fn in_flight_op_gate_activity_epoch_and_acquire_wakes_idle_waiter() {
        let gate = Arc::new(InFlightOpGate::new());
        assert_eq!(gate.activity_epoch(), 0);
        let woken = Arc::new(AtomicBool::new(false));
        let wait_gate = Arc::clone(&gate);
        let woken_flag = Arc::clone(&woken);
        let (armed_tx, armed_rx) = oneshot::channel();

        let waiter = tokio::spawn(async move {
            let inner_notified = wait_gate.notified();
            tokio::pin!(inner_notified);
            inner_notified.as_mut().enable();
            let _ = armed_tx.send(());
            inner_notified.await;
            woken_flag.store(true, Ordering::Release);
        });
        armed_rx.await.expect("waiter armed");

        let lease = gate.acquire_lease();
        assert_eq!(gate.count(), 1);
        assert_eq!(gate.activity_epoch(), 1);

        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("acquire_lease must wake idle watcher immediately")
            .expect("join waiter");
        assert!(woken.load(Ordering::Acquire));

        let release_notified = gate.notified();
        tokio::pin!(release_notified);
        release_notified.as_mut().enable();
        drop(lease);
        tokio::time::timeout(Duration::from_secs(1), release_notified)
            .await
            .expect("drop of last lease must notify waiters");
        assert_eq!(gate.count(), 0);
        assert_eq!(gate.activity_epoch(), 1);
    }

    #[test]
    fn shared_codex_daemon_weak_watcher_pattern_does_not_block_drop() {
        let daemon = Arc::new(SharedCodexDaemon::new());
        let weak = Arc::downgrade(&daemon);
        let cfg_notify = Arc::clone(&daemon.idle_config_notify);
        drop(daemon);
        assert!(weak.upgrade().is_none(), "Arc 释放后 Weak 必须立即失效");
        cfg_notify.notify_waiters();
    }

    #[test]
    fn codex_permission_modes_use_native_ids_and_turn_policy_preserves_approval_policy() {
        let modes = codex_permission_modes();
        assert_eq!(modes.len(), 3);
        for mode in &modes {
            assert_eq!(mode.label, mode.id);
        }
        assert_eq!(
            modes
                .iter()
                .map(|m| (m.id.as_str(), m.dangerous))
                .collect::<Vec<_>>(),
            vec![
                ("read-only", false),
                ("workspace-write", false),
                ("danger-full-access", true),
            ]
        );
        assert_eq!(
            resolve_codex_turn_policy("read-only"),
            Some(CodexSandboxPolicy::ReadOnly)
        );
        assert_eq!(
            resolve_codex_turn_policy("workspace-write"),
            Some(CodexSandboxPolicy::WorkspaceWrite)
        );
        assert_eq!(
            resolve_codex_turn_policy("danger-full-access"),
            Some(CodexSandboxPolicy::DangerFullAccess)
        );
        assert_eq!(resolve_codex_turn_policy("accept_edits"), None);
    }

    #[test]
    fn extract_codex_config_defaults_handles_profiles_sandbox_mode_and_ignores_secrets() {
        let basic = "\u{FEFF}# 注释\r\nmodel = \"custom-proxy/gpt-5-enterprise\" # inline comment\r\nsandbox_mode = \"read-only\" # comment\r\n";
        let basic_cfg = extract_codex_config_defaults_from_toml(basic);
        assert_eq!(
            basic_cfg.model.as_deref(),
            Some("custom-proxy/gpt-5-enterprise")
        );
        assert_eq!(basic_cfg.sandbox_mode.as_deref(), Some("read-only"));

        let literal_with_profile = r#"
model = 'top-level-model'
sandbox_mode = 'read-only'
profile = "work"
developer_instructions = """
[profiles.work]
model = "fake-inside-multiline"
sandbox_mode = "workspace-write"
"""

[model_providers.custom]
api_key = "sk-decoy-secret-key"
openai_api_key = "sk-decoy-openai"
bearer_token = "tok-decoy"
model = "provider-model-must-be-ignored"
sandbox_mode = "danger-full-access"

[profiles.other]
model = "other-profile-model"
sandbox_mode = "workspace-write"

[profiles.work]
model = 'work-profile/codex-max' # profile override
sandbox_mode = " danger-full-access " # profile sandbox override
"#;
        let profile_cfg = extract_codex_config_defaults_from_toml(literal_with_profile);
        assert_eq!(profile_cfg.model.as_deref(), Some("work-profile/codex-max"));
        assert_eq!(
            profile_cfg.sandbox_mode.as_deref(),
            Some("danger-full-access")
        );

        // 空白、控制字符、超长模型名或非白名单 sandbox_mode 被安全过滤返回 None。
        let invalid = format!(
            "model = \"{}\"\nsandbox_mode = \"unknown-mode\"\n",
            "a".repeat(MAX_CODEX_MODEL_LEN + 1)
        );
        assert_eq!(
            extract_codex_config_defaults_from_toml(&invalid),
            CodexLocalConfigDefaults::default()
        );
        assert_eq!(
            extract_codex_config_defaults_from_toml("model = \"   \"\nsandbox_mode = \"   \""),
            CodexLocalConfigDefaults::default()
        );
        assert_eq!(
            extract_codex_config_defaults_from_toml(
                "model = \"bad\\nmodel\"\nsandbox_mode = \"read-only\\n\""
            ),
            CodexLocalConfigDefaults::default()
        );
    }

    #[test]
    fn resolve_codex_config_toml_path_prioritizes_overrides_and_login_env() {
        let mut reg = HarnessRegistryConfig::new();
        let mut vars = BTreeMap::new();
        vars.insert("HOME".to_owned(), "/home/tester".to_owned());
        #[cfg(windows)]
        vars.insert("USERPROFILE".to_owned(), "C:\\Users\\tester".to_owned());
        let env_without_codex_home = LoginEnvSnapshot::from_filtered_map(vars.clone());

        let home_path = resolve_codex_config_toml_path(&reg, "codex", &env_without_codex_home)
            .expect("home path");
        assert!(home_path.ends_with(Path::new(".codex").join("config.toml")));

        vars.insert("CODEX_HOME".to_owned(), "/custom/codex-home".to_owned());
        let env_with_codex_home = LoginEnvSnapshot::from_filtered_map(vars);
        let env_path =
            resolve_codex_config_toml_path(&reg, "codex", &env_with_codex_home).expect("env path");
        assert_eq!(
            env_path,
            PathBuf::from("/custom/codex-home").join("config.toml")
        );

        reg.register(
            "codex",
            crate::harness_adapter::HarnessCommandSpec {
                program: PathBuf::from("codex"),
                args: Vec::new(),
                env_overrides: BTreeMap::from([(
                    "CODEX_HOME".to_owned(),
                    "/override/codex-home".to_owned(),
                )]),
            },
        );
        let override_path = resolve_codex_config_toml_path(&reg, "codex", &env_with_codex_home)
            .expect("override path");
        assert_eq!(
            override_path,
            PathBuf::from("/override/codex-home").join("config.toml")
        );

        let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
        assert_eq!(
            resolve_codex_config_toml_path(&HarnessRegistryConfig::new(), "codex", &empty_env),
            None
        );
    }

    #[test]
    fn merge_codex_models_deduplicates_and_promotes_local_config_default() {
        let discovered = CodexDiscoveredModels {
            models: vec!["gpt-5.4".to_owned(), "gpt-5.4-mini".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
        };

        // 命中已发现模型时不重复插入，仅切换 default_model。
        let (models_hit, def_hit) =
            merge_codex_models(Some(&discovered), Some("gpt-5.4-mini".to_owned()));
        assert_eq!(models_hit, vec!["gpt-5.4", "gpt-5.4-mini"]);
        assert_eq!(def_hit.as_deref(), Some("gpt-5.4-mini"));

        // 自定义模型自动插入首位并设为 default_model。
        let (models_custom, def_custom) = merge_codex_models(
            Some(&discovered),
            Some("custom-proxy/gpt-5-enterprise".to_owned()),
        );
        assert_eq!(
            models_custom,
            vec!["custom-proxy/gpt-5-enterprise", "gpt-5.4", "gpt-5.4-mini"]
        );
        assert_eq!(def_custom.as_deref(), Some("custom-proxy/gpt-5-enterprise"));

        // 尚未发现 model/list 时，仅保留本机配置模型，绝不回退任何静态默认名单。
        let (models_fallback, def_fallback) =
            merge_codex_models(None, Some("custom-local-model".to_owned()));
        assert_eq!(models_fallback, vec!["custom-local-model"]);
        assert_eq!(def_fallback.as_deref(), Some("custom-local-model"));

        // 无 model/list 且无本机配置时诚实返回空列表与 None。
        let (models_empty, def_empty) = merge_codex_models(None, None);
        assert!(models_empty.is_empty());
        assert!(def_empty.is_none());
    }

    #[test]
    fn map_codex_driver_error_and_hint_classify_auth_policy_quota_preserving_non_risk() {
        assert_eq!(
            map_codex_error_hint(DriverErrorHint::AuthInvalid),
            Some(ContractErrorCategory::HarnessAuthRequired)
        );
        assert_eq!(
            map_codex_error_hint(DriverErrorHint::PolicyRestricted),
            Some(ContractErrorCategory::HarnessTosRestricted)
        );
        assert_eq!(
            map_codex_error_hint(DriverErrorHint::RateLimited),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(
            map_codex_error_hint(DriverErrorHint::QuotaExceeded),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(map_codex_error_hint(DriverErrorHint::None), None);

        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 401,
                message: "unauthorized".to_owned(),
            }),
            ContractErrorCategory::HarnessAuthRequired
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 403,
                message: "forbidden".to_owned(),
            }),
            ContractErrorCategory::HarnessTosRestricted
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: 429,
                message: "rate limit".to_owned(),
            }),
            ContractErrorCategory::HarnessQuotaExhausted
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: -32002,
                message: "insufficient_quota".to_owned(),
            }),
            ContractErrorCategory::HarnessQuotaExhausted
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::JsonRpcError {
                code: -32602,
                message: "invalid params".to_owned(),
            }),
            ContractErrorCategory::InvalidRequest
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::ProtocolIncompatible {
                detail: "version mismatch".to_owned(),
            }),
            ContractErrorCategory::ProtocolIncompatible
        );
        assert_eq!(
            map_codex_driver_error(&DriverError::Timeout {
                operation: "turn/start",
            }),
            ContractErrorCategory::InternalUnavailable
        );
    }

    #[test]
    fn extract_codex_models_from_list_aggregates_real_efforts_and_handles_empty() {
        use auriga_harness_driver::{CodexModelEntry, CodexReasoningEffortOption};

        let hidden_model = CodexModelEntry {
            id: Some("hidden-x".to_owned()),
            hidden: Some(true),
            supported_reasoning_efforts: Some(vec![CodexReasoningEffortOption {
                reasoning_effort: Some("xhigh".to_owned()),
                ..Default::default()
            }]),
            ..Default::default()
        };

        let model_a = CodexModelEntry {
            id: Some("gpt-5.4".to_owned()),
            is_default: Some(true),
            supported_reasoning_efforts: Some(vec![
                CodexReasoningEffortOption {
                    reasoning_effort: Some(" minimal ".to_owned()),
                    ..Default::default()
                },
                CodexReasoningEffortOption {
                    reasoning_effort: Some("high".to_owned()),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };

        let model_b = CodexModelEntry {
            id: Some("gpt-5.4-mini".to_owned()),
            supported_reasoning_efforts: Some(vec![
                CodexReasoningEffortOption {
                    reasoning_effort: Some("high".to_owned()),
                    ..Default::default()
                },
                CodexReasoningEffortOption {
                    reasoning_effort: Some("turbo".to_owned()),
                    ..Default::default()
                },
                CodexReasoningEffortOption {
                    reasoning_effort: Some("   ".to_owned()),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };

        let list = ModelListResult {
            data: vec![hidden_model, model_a, model_b],
            ..Default::default()
        };
        let discovered = extract_codex_models_from_list(&list).expect("discovered");
        assert_eq!(discovered.models, vec!["gpt-5.4", "gpt-5.4-mini"]);
        assert_eq!(
            discovered.supported_efforts,
            vec!["minimal", "high", "turbo"]
        );

        let backend =
            CodexAppServerBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        backend.store_discovered_models(discovered);
        let caps = backend.capabilities();
        assert!(caps.supports_effort);
        assert_eq!(caps.supported_efforts, vec!["minimal", "high", "turbo"]);

        // 全部模型均未声明推理强度时，必须如实置 supports_effort = false 且 supported_efforts = []。
        let plain_model = CodexModelEntry {
            id: Some("gpt-plain".to_owned()),
            ..Default::default()
        };
        let plain_discovered = extract_codex_models_from_list(&ModelListResult {
            data: vec![plain_model],
            ..Default::default()
        })
        .expect("plain discovered");
        assert!(plain_discovered.supported_efforts.is_empty());
        backend.store_discovered_models(plain_discovered);
        let plain_caps = backend.capabilities();
        assert!(!plain_caps.supports_effort);
        assert!(plain_caps.supported_efforts.is_empty());

        // 世代刷新后回到诚实空态。
        backend.bump_harness_generation("codex");
        let cold_after_bump = backend.capabilities();
        assert!(!cold_after_bump.supports_effort);
        assert!(cold_after_bump.supported_efforts.is_empty());
    }
}
