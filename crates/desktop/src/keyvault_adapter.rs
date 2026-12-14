//! 桌面设备密钥的策略来源与保护等级映射。
use auriga_platform::keyvault::{KeyProtectionLevel as PlatformKeyProtectionLevel, KeyVaultPolicy};
use auriga_protocol::KeyProtectionLevel;
use std::path::Path;
const DEFAULT_CONFIG_FILE: &str = "auriga.toml";
/// 控制 Linux 无桌面密钥环时是否允许显式降级为 `0600` 密钥文件的环境变量名。
const ENV_ALLOW_LINUX_KEYFILE_FALLBACK: &str = "AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK";

/// 将平台层密钥保护级别映射为协议层 [`KeyProtectionLevel`]。
#[must_use]
pub(crate) const fn map_key_protection_level(
    level: PlatformKeyProtectionLevel,
) -> KeyProtectionLevel {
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

/// 解析 Linux 密钥文件降级授权（按 CLI 参数 > 环境变量 > `<data_dir>/auriga.toml` > `false` 优先级）。
#[must_use]
pub fn resolve_allow_linux_keyfile_fallback(data_dir: &Path, cli_flag: bool) -> bool {
    let env_val = std::env::var(ENV_ALLOW_LINUX_KEYFILE_FALLBACK).ok();
    resolve_allow_linux_keyfile_fallback_with_env(data_dir, cli_flag, env_val.as_deref())
}

/// 可注入环境变量字符串的纯函数解析入口（便于并发单测无全局环境污染验证优先级）。
#[must_use]
pub(crate) fn resolve_allow_linux_keyfile_fallback_with_env(
    data_dir: &Path,
    cli_flag: bool,
    env_value: Option<&str>,
) -> bool {
    if cli_flag {
        return true;
    }
    if let Some(value) = env_value.map(str::trim) {
        if value == "1" || value.eq_ignore_ascii_case("true") {
            return true;
        }
        if value == "0" || value.eq_ignore_ascii_case("false") {
            return false;
        }
    }
    let config_path = data_dir.join(DEFAULT_CONFIG_FILE);
    let Ok(raw_cfg) = std::fs::read_to_string(config_path) else {
        return false;
    };
    parse_auriga_toml_linux_keyfile_fallback(&raw_cfg)
}

// 与节点只认同一分区中的未加引号布尔字面量。
fn parse_auriga_toml_linux_keyfile_fallback(content: &str) -> bool {
    let mut security = false;
    let mut allowed = false;
    for raw in content.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if let Some(section) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            security = section.trim() == "security";
        } else if security
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "allow_linux_keyfile_fallback"
            && let Ok(v) = value.trim().parse::<bool>()
        {
            allowed = v;
        }
    }
    allowed
}

/// 构造统一 [`KeyVaultPolicy`]。
#[must_use]
pub(crate) fn build_keyvault_policy(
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
