//! 宿主密钥保管适配器与 Linux 显式降级策略解析。
//!
//! - 将 `auriga-platform::keyvault` 的三平台 P-256 签名密钥句柄适配为控制面 [`NodeKeySigner`] 窄端口；
//! - 解析 Linux 无桌面密钥环时是否允许降级至 `0600` 本地密钥文件的三层显式优先级：
//!   1. CLI 参数 `--allow-linux-keyfile-fallback`；
//!   2. 环境变量 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK`（`"1"`/`"true"` 启用，`"0"`/`"false"` 显式禁用）；
//!   3. `<data_dir>/auriga.toml` 中 `[security]` 节 `allow_linux_keyfile_fallback = true`。

use std::fmt;
use std::sync::Arc;

use auriga_control_plane::domain::trust::NodeKeySigner;
use auriga_platform::keyvault::PlatformSigningKey;
use auriga_protocol::{ContractErrorCategory, KeyProtectionLevel};

#[cfg(test)]
use crate::DEFAULT_CONFIG_FILE;
pub use auriga_client::keyvault::*;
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
