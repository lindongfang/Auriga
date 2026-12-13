//! 本机凭据保管策略与保护等级映射。
use auriga_platform::keyvault::{KeyProtectionLevel as PlatformKeyProtectionLevel, KeyVaultPolicy};
use auriga_protocol::KeyProtectionLevel;
use std::path::Path;
const DEFAULT_CONFIG_FILE: &str = "auriga.toml";
/// 控制 Linux 无桌面密钥环时是否允许显式降级为 `0600` 密钥文件的环境变量名。
pub const ENV_ALLOW_LINUX_KEYFILE_FALLBACK: &str = "AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK";

/// 将平台层密钥保护级别映射为协议层 [`KeyProtectionLevel`]。
#[must_use]
pub const fn map_key_protection_level(level: PlatformKeyProtectionLevel) -> KeyProtectionLevel {
    match level {
        PlatformKeyProtectionLevel::HardwareNonExportable => {
            KeyProtectionLevel::HardwareNonExportable
        }
        PlatformKeyProtectionLevel::OsProtectedUserStore => {
            KeyProtectionLevel::OsProtectedUserStore
        }
        PlatformKeyProtectionLevel::DegradedKeyFile => KeyProtectionLevel::DegradedKeyFile,
    }
}

/// 依据保护级别判断宿主是否拥有有效密钥环或硬件保管能力（非降级裸文件）。
#[must_use]
pub const fn is_keyring_available(level: KeyProtectionLevel) -> bool {
    matches!(
        level,
        KeyProtectionLevel::HardwareNonExportable | KeyProtectionLevel::OsProtectedUserStore
    )
}

/// 解析 Linux 密钥文件降级授权（按 CLI 参数 > 环境变量 > `<data_dir>/auriga.toml` > `false` 优先级）。
#[must_use]
pub fn resolve_allow_linux_keyfile_fallback(data_dir: &Path, cli_flag: bool) -> bool {
    let env_val = std::env::var(ENV_ALLOW_LINUX_KEYFILE_FALLBACK).ok();
    resolve_allow_linux_keyfile_fallback_with_env(data_dir, cli_flag, env_val.as_deref())
}

/// 可注入环境变量字符串的纯函数解析入口（便于并发单测无全局环境污染验证优先级）。
#[must_use]
pub fn resolve_allow_linux_keyfile_fallback_with_env(
    data_dir: &Path,
    cli_flag: bool,
    env_value: Option<&str>,
) -> bool {
    if cli_flag {
        return true;
    }
    if let Some(raw) = env_value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
                return true;
            }
            if trimmed == "0" || trimmed.eq_ignore_ascii_case("false") {
                return false;
            }
        }
    }
    let config_path = data_dir.join(DEFAULT_CONFIG_FILE);
    let Ok(raw_cfg) = std::fs::read_to_string(config_path) else {
        return false;
    };
    parse_auriga_toml_linux_keyfile_fallback(&raw_cfg)
}

fn parse_auriga_toml_linux_keyfile_fallback(content: &str) -> bool {
    let mut in_security_section = false;
    let mut allowed = false;
    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_security_section = section == "security";
            continue;
        }
        if !in_security_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "allow_linux_keyfile_fallback"
        {
            let val = value.trim();
            if val == "true" {
                allowed = true;
            } else if val == "false" {
                allowed = false;
            }
        }
    }
    allowed
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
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

/// 构造统一 [`KeyVaultPolicy`]。
#[must_use]
pub fn build_keyvault_policy(
    data_dir: &Path,
    prefer_hardware: bool,
    allow_linux_keyfile_fallback: bool,
    isolated_namespace: Option<String>,
) -> KeyVaultPolicy {
    let mut policy = KeyVaultPolicy::for_data_dir(data_dir);
    policy.prefer_hardware = prefer_hardware;
    policy.allow_linux_keyfile_fallback = allow_linux_keyfile_fallback;
    policy.isolated_namespace = isolated_namespace;
    policy
}
