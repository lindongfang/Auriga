//! Codex `~/.codex/config.toml` 本地配置默认值解析、权限模式映射与模型列表归一化。

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use auriga_control_plane::ports::harness::HarnessInitialSessionConfig;
use auriga_harness_protocol::{CodexSandboxPolicy, ModelListResult};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::{ContractErrorCategory, HarnessPermissionModeWire};
use serde_json::value::RawValue;

use crate::harness_adapter::HarnessRegistryConfig;

pub(crate) const MAX_CODEX_CONFIG_BYTES: u64 = 256 * 1024;
pub(crate) const MAX_CODEX_MODEL_LEN: usize = 256;

pub(crate) fn codex_permission_modes() -> Vec<HarnessPermissionModeWire> {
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

pub(crate) fn resolve_codex_turn_policy(mode_id: &str) -> Option<CodexSandboxPolicy> {
    match mode_id {
        "read-only" => Some(CodexSandboxPolicy::ReadOnly),
        "workspace-write" => Some(CodexSandboxPolicy::WorkspaceWrite),
        "danger-full-access" => Some(CodexSandboxPolicy::DangerFullAccess),
        _ => None,
    }
}

pub(crate) fn normalize_sandbox_mode_token(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "read-only" | "readOnly" => Some("read-only"),
        "workspace-write" | "workspaceWrite" => Some("workspace-write"),
        "danger-full-access" | "dangerFullAccess" => Some("danger-full-access"),
        _ => None,
    }
}

/// 从 `thread/start` 或 `thread/resume` 响应的 `sandbox` 原始 JSON 提取归一化受控权限档位（仅作观测态）。
pub(crate) fn extract_observed_sandbox_mode(raw: Option<&RawValue>) -> Option<String> {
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
pub(crate) fn normalize_initial_session_config(
    initial: &HarnessInitialSessionConfig,
) -> Result<(Option<String>, Option<String>), ContractErrorCategory> {
    if !initial.session_options.is_empty() {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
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
pub(crate) struct CodexDiscoveredModels {
    pub(crate) models: Vec<String>,
    pub(crate) default_model: Option<String>,
    pub(crate) supported_efforts: Vec<String>,
}

pub(crate) fn validate_codex_reasoning_effort(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_CODEX_MODEL_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub(crate) fn extract_codex_models_from_list(
    res: &ModelListResult,
) -> Option<CodexDiscoveredModels> {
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

pub(crate) fn lookup_env_value<'a>(
    map: &'a BTreeMap<String, String>,
    key: &str,
) -> Option<&'a str> {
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
pub(crate) fn resolve_codex_config_toml_path(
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
pub(crate) enum TomlMultilineQuote {
    Basic,
    Literal,
}

pub(crate) enum ConfigSection {
    TopLevel,
    Profile(String),
    Other,
}

pub(crate) fn validate_codex_config_model(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_CODEX_MODEL_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub(crate) fn strip_toml_inline_comment(line: &str) -> &str {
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

pub(crate) fn unquote_toml_key_segment(raw: &str) -> Option<String> {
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

pub(crate) fn parse_toml_dotted_segments(raw: &str) -> Option<Vec<String>> {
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

pub(crate) fn parse_toml_section_header(line: &str) -> Option<ConfigSection> {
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

pub(crate) fn parse_toml_single_line_string(raw: &str) -> Option<String> {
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

pub(crate) fn advance_multiline_quote_state(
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
pub(crate) struct CodexLocalConfigDefaults {
    pub(crate) model: Option<String>,
    pub(crate) sandbox_mode: Option<String>,
}

pub(crate) fn validate_codex_config_sandbox_mode(raw: &str) -> Option<String> {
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
pub(crate) fn extract_codex_config_defaults_from_toml(content: &str) -> CodexLocalConfigDefaults {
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

pub(crate) fn read_codex_local_config_defaults(path: &Path) -> CodexLocalConfigDefaults {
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

pub(crate) fn merge_codex_models(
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

#[cfg(test)]
mod tests {
    use super::super::daemon::CodexAppServerBackend;
    use crate::harness_adapter::spi::HarnessDriverBackend;
    use std::sync::{Arc, RwLock};

    use super::*;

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
                ..crate::harness_adapter::HarnessCommandSpec::default()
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
    fn extract_codex_models_from_list_aggregates_real_efforts_and_handles_empty() {
        use auriga_harness_protocol::{CodexModelEntry, CodexReasoningEffortOption};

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
