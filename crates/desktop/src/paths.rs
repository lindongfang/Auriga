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

    #[test]
    fn entry_points_agree_on_key_policy_and_logging() -> Result<(), PlatformError> {
        use auriga_node::test_support as node;
        let root = std::env::temp_dir().join(format!(
            "auriga-policy-{:x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        for (cli, env, expected) in [
            (false, None, false),
            (false, Some(" true "), true),
            (false, Some("0"), false),
            (true, Some("false"), true),
        ] {
            assert_eq!(
                crate::keyvault_adapter::resolve_allow_linux_keyfile_fallback_with_env(
                    &root, cli, env
                ),
                expected
            );
            assert_eq!(
                node::keyvault_adapter::resolve_allow_linux_keyfile_fallback_with_env(
                    &root, cli, env
                ),
                expected
            );
        }
        for filter in [
            None,
            Some("warn"),
            Some("info,auriga_node=debug"),
            Some("trace"),
        ] {
            let (_, desktop) = crate::logging::parse_targets_with_summary(filter);
            let (_, host) = node::logging::parse_targets_with_summary(filter);
            assert_eq!(desktop.effective_log_level, host.effective_log_level);
            assert_eq!(desktop.log_level_elevated, host.log_level_elevated);
        }
        assert!(!root.exists());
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
