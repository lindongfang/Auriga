use auriga_platform::{
    PlatformError,
    paths::{ensure_non_root_user, resolve_os_default_dirs},
};
use std::path::PathBuf;

/// 桌面自身的配置和日志根。仅在附着、只读访问时派生兼容路径。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopPaths {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub(crate) blobs_dir: PathBuf,
    pub(crate) lock_file: PathBuf,
}
impl DesktopPaths {
    /// # Errors
    /// 非普通用户或系统目录不可用时拒绝初始化。
    pub fn resolve_default() -> Result<Self, PlatformError> {
        ensure_non_root_user()?;
        let (data, logs) = resolve_os_default_dirs()?;
        Self::from_data_dir(data, logs)
    }
    /// # Errors
    /// 拒绝特权身份和空路径。
    pub fn from_data_dir(
        data: impl Into<PathBuf>,
        logs: impl Into<PathBuf>,
    ) -> Result<Self, PlatformError> {
        ensure_non_root_user()?;
        let data_dir = data.into();
        let log_dir = logs.into();
        if data_dir.as_os_str().is_empty() || log_dir.as_os_str().is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "桌面数据或日志目录不能为空",
            });
        }
        #[cfg(windows)]
        let data_dir = auriga_platform::paths::absolute_directory(data_dir)?;
        #[cfg(windows)]
        let log_dir = auriga_platform::paths::absolute_directory(log_dir)?;
        Ok(Self {
            blobs_dir: data_dir.join("blobs"),
            lock_file: data_dir.join("host.lock"),
            data_dir,
            log_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_client::local::LocalOwnerEndpoint;
    use auriga_node::test_support::host_paths::HostPaths;

    type PolicyCase = (bool, Option<&'static str>, Option<&'static str>, bool);

    fn policy_cases() -> [PolicyCase; 21] {
        let allow = "[security] # opt in\nallow_linux_keyfile_fallback = true # explicit";
        let deny = "[security]\nallow_linux_keyfile_fallback=false";
        [
            (false, None, None, false),
            (true, Some("false"), Some(deny), true),
            (false, Some(" 1 "), Some(deny), true),
            (false, Some("TrUe"), Some(deny), true),
            (false, Some("0"), Some(allow), false),
            (false, Some(" FaLsE "), Some(allow), false),
            (false, Some("  "), Some(allow), true),
            (false, Some("invalid"), Some(allow), true),
            (false, None, Some(allow), true),
            (
                false,
                None,
                Some("[other]\nallow_linux_keyfile_fallback=true"),
                false,
            ),
            (
                false,
                None,
                Some("[security]\nallow_linux_keyfile_fallback=\"true\""),
                false,
            ),
            (
                false,
                None,
                Some(
                    "[security]\nallow_linux_keyfile_fallback=false\n[\"other#section\"]\nallow_linux_keyfile_fallback=true",
                ),
                false,
            ),
            (
                false,
                None,
                Some("[security]\n['other#section'] # comment\nallow_linux_keyfile_fallback=true"),
                false,
            ),
            (
                false,
                None,
                Some(
                    "[security]\n[\"other\\\"#section\"] # comment\nallow_linux_keyfile_fallback=true",
                ),
                false,
            ),
            (
                false,
                None,
                Some("note='''\n[security]\nallow_linux_keyfile_fallback=true\n'''"),
                false,
            ),
            (
                false,
                None,
                Some("[security]\nnote=\"\"\"\nallow_linux_keyfile_fallback=true\n\"\"\""),
                false,
            ),
            (
                false,
                None,
                Some("[security]\nnote='''\n[other]\n'''\nallow_linux_keyfile_fallback=true"),
                true,
            ),
            (
                false,
                None,
                Some("security.allow_linux_keyfile_fallback=true"),
                false,
            ),
            (
                false,
                None,
                Some("[\"security\"]\nallow_linux_keyfile_fallback=true"),
                false,
            ),
            (
                false,
                None,
                Some("[security]\n'allow_linux_keyfile_fallback'=true"),
                false,
            ),
            (
                false,
                None,
                Some("[security]\nallow_linux_keyfile_fallback=true\ninvalid"),
                false,
            ),
        ]
    }

    #[test]
    fn keyvault_entry_points_agree() -> Result<(), Box<dyn std::error::Error>> {
        use crate::keyvault_adapter as desktop;
        use auriga_node::test_support::keyvault_adapter as node;
        use auriga_platform::keyvault::KeyProtectionLevel as Platform;
        use auriga_protocol::KeyProtectionLevel as Wire;

        let root = std::env::temp_dir().join(format!(
            "auriga-policy-{:x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        let file = root.join("auriga.toml");
        std::fs::create_dir(&root)?;
        for (cli, env, config, expected) in policy_cases() {
            if let Some(config) = config {
                std::fs::write(&file, config)?;
            }
            let d = desktop::resolve_allow_linux_keyfile_fallback_with_env(&root, cli, env);
            let n = node::resolve_allow_linux_keyfile_fallback_with_env(&root, cli, env);
            for policy in [
                desktop::build_keyvault_policy(&root, false, d, Some("test".into())),
                node::build_keyvault_policy(&root, false, n, Some("test".into())),
            ] {
                assert_eq!(policy.allow_linux_keyfile_fallback, expected);
                assert!(!policy.prefer_hardware);
                assert_eq!(policy.isolated_namespace.as_deref(), Some("test"));
            }
        }
        std::fs::remove_file(file)?;
        std::fs::remove_dir(root)?;
        for (level, wire, available) in [
            (
                Platform::HardwareNonExportable,
                Wire::HardwareNonExportable,
                true,
            ),
            (
                Platform::OsProtectedUserStore,
                Wire::OsProtectedUserStore,
                true,
            ),
            (Platform::DegradedKeyFile, Wire::DegradedKeyFile, false),
        ] {
            assert_eq!(desktop::map_key_protection_level(level), wire);
            assert_eq!(node::map_key_protection_level(level), wire);
            assert_eq!(node::is_keyring_available(wire), available);
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn explicit_roots_match_node_and_preserve_absolute_spelling() -> Result<(), PlatformError> {
        for root in [r"br05\data", r"C:\br05\.\data", r"\\?\C:\br05\data"] {
            let desktop = DesktopPaths::from_data_dir(root, "logs")?;
            let node = HostPaths::from_data_dir(root, "logs")?;
            assert_eq!(desktop.data_dir.as_os_str(), node.data_dir.as_os_str());
            assert_eq!(desktop.log_dir, node.log_dir);
            assert!(desktop.data_dir.is_absolute() && desktop.log_dir.is_absolute());
            if std::path::Path::new(root).is_absolute() {
                assert_eq!(desktop.data_dir.as_os_str(), root);
            }
        }
        Ok(())
    }

    #[test]
    fn attachment_matches_node_without_creating_storage() -> Result<(), PlatformError> {
        let root = std::env::temp_dir().join(format!(
            "auriga-attach-{:x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        let logs = root.join("logs");
        let desktop = DesktopPaths::from_data_dir(&root, &logs)?;
        let host = HostPaths::from_data_dir(&root, &logs)?;
        assert_eq!(desktop.lock_file, host.lock_file);
        assert_eq!(desktop.blobs_dir, host.blobs_dir);
        let address =
            |p: &std::path::Path| LocalOwnerEndpoint::for_data_dir(p).map(|e| e.as_display_path());
        assert_eq!(address(&desktop.data_dir)?, address(&host.data_dir)?);
        assert_ne!(address(&desktop.data_dir)?, address(&root.join("other"))?);
        assert!(!root.exists());
        assert!(DesktopPaths::from_data_dir("", &logs).is_err());
        Ok(())
    }
}
