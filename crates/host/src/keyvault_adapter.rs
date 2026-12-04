//! 宿主密钥保管适配器与 Linux 显式降级策略解析。
//!
//! - 将 `auriga-platform::keyvault` 的三平台 P-256 签名密钥句柄适配为控制面 [`NodeKeySigner`] 窄端口；
//! - 解析 Linux 无桌面密钥环时是否允许降级至 `0600` 本地密钥文件的三层显式优先级：
//!   1. CLI 参数 `--allow-linux-keyfile-fallback`；
//!   2. 环境变量 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK`（`"1"`/`"true"` 启用，`"0"`/`"false"` 显式禁用）；
//!   3. `<data_dir>/auriga.toml` 中 `[security]` 节 `allow_linux_keyfile_fallback = true`。

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use auriga_contract::{ContractErrorCategory, KeyProtectionLevel};
use auriga_control_plane::domain::trust::NodeKeySigner;
use auriga_platform::keyvault::{
    KeyProtectionLevel as PlatformKeyProtectionLevel, KeyVaultPolicy, PlatformSigningKey,
};

use crate::DEFAULT_CONFIG_FILE;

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

/// 基于 [`PlatformSigningKey`] 实现控制面 [`NodeKeySigner`] 的脱敏适配器。
pub struct PlatformNodeKeySigner {
    node_id: String,
    signing_key: Arc<PlatformSigningKey>,
    protection_level: KeyProtectionLevel,
}

impl PlatformNodeKeySigner {
    /// 以宿主权威 `node_id` 与平台签名密钥句柄构造节点签名器。
    #[must_use]
    pub fn new(node_id: impl Into<String>, signing_key: Arc<PlatformSigningKey>) -> Self {
        let protection_level = map_key_protection_level(signing_key.metadata().protection_level);
        Self {
            node_id: node_id.into(),
            signing_key,
            protection_level,
        }
    }
}

impl fmt::Debug for PlatformNodeKeySigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformNodeKeySigner")
            .field("node_id", &self.node_id)
            .field(
                "identity_fingerprint",
                &self.signing_key.metadata().fingerprint_sha256,
            )
            .field("protection_level", &self.protection_level)
            .finish_non_exhaustive()
    }
}

impl NodeKeySigner for PlatformNodeKeySigner {
    fn node_id(&self) -> &str {
        &self.node_id
    }

    fn identity_fingerprint(&self) -> &str {
        &self.signing_key.metadata().fingerprint_sha256
    }

    fn spki_der(&self) -> &[u8] {
        &self.signing_key.metadata().spki_der
    }

    fn protection_level(&self) -> KeyProtectionLevel {
        self.protection_level
    }

    fn sign_es256(&self, payload: &[u8]) -> Result<[u8; 64], ContractErrorCategory> {
        self.signing_key
            .sign_es256(payload)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard(std::path::PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "auriga-kv-adapter-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolves_linux_keyfile_fallback_priority_and_toml_parsing() {
        let dir = TempDirGuard::new("priority");
        assert!(!resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0, false, None
        ));

        // 配置文件在 [other] 节同名键不生效，仅 [security] 生效
        std::fs::write(
            dir.0.join(DEFAULT_CONFIG_FILE),
            "[general]\nallow_linux_keyfile_fallback = true\n# [security]\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(!resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0, false, None
        ));

        std::fs::write(
            dir.0.join(DEFAULT_CONFIG_FILE),
            "[security]\n# allow_linux_keyfile_fallback = false\nallow_linux_keyfile_fallback = true # explicit\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0, false, None
        ));

        // 环境变量 "0"/"false" 可显式覆盖配置文件中的 true
        assert!(!resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0,
            false,
            Some("0")
        ));
        assert!(!resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0,
            false,
            Some("false")
        ));

        // CLI 显式参数最高优先级覆盖环境禁用
        assert!(resolve_allow_linux_keyfile_fallback_with_env(
            &dir.0,
            true,
            Some("0")
        ));

        // 仅环境变量启用，无需配置文件
        let empty = TempDirGuard::new("env-only");
        assert!(resolve_allow_linux_keyfile_fallback_with_env(
            &empty.0,
            false,
            Some("1")
        ));
        assert!(resolve_allow_linux_keyfile_fallback_with_env(
            &empty.0,
            false,
            Some("TRUE")
        ));
    }
}
