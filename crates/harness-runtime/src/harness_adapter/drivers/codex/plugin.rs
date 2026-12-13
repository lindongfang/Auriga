//! Codex 原生逻辑驱动插件注册入口与宿主启动/配置同步钩子。

use std::ffi::OsString;
use std::sync::Arc;

use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::descriptor::{HarnessDescriptor, NativeLifecycle};
use crate::harness_adapter::spi::{
    DriverTrack, HarnessDriverBackend, HarnessDriverPlugin, HostStartContext, PluginHostOptions,
    SharedDaemonIdleSleepOverride,
};
use crate::harness_adapter::topology::shared_server::resolve_shared_daemon_idle_sleep_override;

use super::CODEX_NATIVE_SESSION_PREFIX;
use super::daemon::{
    CodexAppServerBackend, ENV_CODEX_DAEMON_IDLE_SLEEP_SECS, parse_codex_idle_sleep_timeout_env,
};
use super::descriptor::CodexDescriptor;

fn ascii_upper_env_segment(harness_id: &str) -> String {
    harness_id
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// 绑定特定 `harness_id` 的 Codex 原生描述符（保留 Codex 协议特性并按实例标识解析命令与环境变量）。
#[derive(Clone, Debug)]
pub(crate) struct CodexBoundDescriptor {
    harness_id: String,
    display_name: String,
}

impl CodexBoundDescriptor {
    /// 构造绑定目标 `harness_id` 的 Codex 描述符；空白或 `"codex"` 将归一化复用默认 [`CodexDescriptor`] 元数据。
    #[must_use]
    pub(crate) fn new(harness_id: impl Into<String>) -> Self {
        let raw = harness_id.into();
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == CodexDescriptor.harness_id() {
            Self {
                harness_id: CodexDescriptor.harness_id().to_owned(),
                display_name: CodexDescriptor.display_name().to_owned(),
            }
        } else {
            Self {
                harness_id: trimmed.to_owned(),
                display_name: trimmed.to_owned(),
            }
        }
    }

    fn is_default_codex_id(&self) -> bool {
        self.harness_id == CodexDescriptor.harness_id()
    }
}

impl HarnessDescriptor for CodexBoundDescriptor {
    fn harness_id(&self) -> &str {
        &self.harness_id
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    fn driver_track(&self) -> DriverTrack {
        CodexDescriptor.driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        CodexDescriptor.native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        CodexDescriptor.default_args()
    }

    fn cmd_env_var(&self) -> String {
        if self.is_default_codex_id() {
            CodexDescriptor.cmd_env_var()
        } else {
            format!(
                "AURIGA_{}_APP_SERVER_CMD",
                ascii_upper_env_segment(&self.harness_id)
            )
        }
    }

    fn args_env_var(&self) -> String {
        if self.is_default_codex_id() {
            CodexDescriptor.args_env_var()
        } else {
            format!(
                "AURIGA_{}_APP_SERVER_ARGS",
                ascii_upper_env_segment(&self.harness_id)
            )
        }
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        CodexDescriptor.allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        CodexDescriptor.native_storage_dir_spec()
    }
}

/// Codex 原生逻辑插件封装：向 [`crate::harness_adapter::registry::DriverPluginRegistry`] 挂载描述符与 [`CodexAppServerBackend`]。
///
/// # 多别名隔离契约
///
/// 显式别名引用已登记主插件，共享守护世代与模型缓存。独立实例拥有独立后端，
/// 但相同原生会话前缀只能在不同目录中分别登记。
pub struct CodexDriverPlugin {
    descriptor: Arc<dyn HarnessDescriptor>,
    backend: Arc<CodexAppServerBackend>,
}

impl CodexDriverPlugin {
    /// 构造默认 Codex 原生逻辑插件实例（读取 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 默认休眠阈值）。
    #[must_use]
    pub fn new(commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>) -> Self {
        Self::from_env_lookup(commands, &|key| std::env::var(key).ok())
    }

    /// 使用纯注入环境变量读取回调构造默认 Codex 原生逻辑插件实例（便于并发无竞态单测）。
    #[must_use]
    pub fn from_env_lookup(
        commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        Self::with_descriptor_and_env_lookup(commands, Arc::new(CodexDescriptor), lookup)
    }

    /// 构造绑定指定 `harness_id` 的独立 Codex 原生逻辑插件实例（独占后端守护进程与模型发现缓存）。
    #[must_use]
    pub fn with_harness_id(
        commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>,
        harness_id: impl Into<String>,
    ) -> Self {
        Self::with_descriptor(commands, Arc::new(CodexBoundDescriptor::new(harness_id)))
    }

    /// 使用自定义描述符构造独立的 Codex 原生逻辑插件实例（读取标准环境变量配置休眠阈值）。
    #[must_use]
    pub fn with_descriptor(
        commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>,
        descriptor: Arc<dyn HarnessDescriptor>,
    ) -> Self {
        Self::with_descriptor_and_env_lookup(commands, descriptor, &|key| std::env::var(key).ok())
    }

    /// 使用自定义描述符与环境变量读取回调构造独立的 Codex 原生逻辑插件实例。
    #[must_use]
    pub fn with_descriptor_and_env_lookup(
        commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>,
        descriptor: Arc<dyn HarnessDescriptor>,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let backend = Arc::new(CodexAppServerBackend::with_descriptor(
            commands,
            Arc::clone(&descriptor),
        ));
        let raw_env = lookup(ENV_CODEX_DAEMON_IDLE_SLEEP_SECS);
        let timeout = parse_codex_idle_sleep_timeout_env(raw_env.as_deref());
        backend.set_idle_sleep_timeout(timeout);
        Self {
            descriptor,
            backend,
        }
    }
}

impl HarnessDriverPlugin for CodexDriverPlugin {
    fn harness_id(&self) -> &str {
        self.descriptor.harness_id()
    }

    fn descriptor(&self) -> &dyn HarnessDescriptor {
        self.descriptor.as_ref()
    }

    fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
        Arc::clone(&self.backend) as Arc<dyn HarnessDriverBackend>
    }

    fn native_session_prefix(&self) -> Option<&'static str> {
        Some(CODEX_NATIVE_SESSION_PREFIX)
    }

    fn staging_cleanup_scopes(&self) -> Vec<std::path::PathBuf> {
        let root = std::path::Path::new("");
        vec![
            crate::harness_adapter::kernel::attachments::staged_attachments_dir_for_harness(
                root,
                self.harness_id(),
            ),
            super::attachments::legacy_codex_attachments_runtime_dir_for_data_dir(root),
        ]
    }

    fn on_host_start(&self, ctx: &HostStartContext<'_>) {
        crate::harness_adapter::kernel::attachments::sweep_orphan_staged_attachments_for_harness(
            ctx.lock,
            self.harness_id(),
        );
        super::attachments::sweep_legacy_orphan_codex_attachments(ctx.lock);
    }

    fn apply_host_options(&self, opts: &PluginHostOptions) {
        if !matches!(
            opts.shared_daemon_idle_sleep_timeout,
            SharedDaemonIdleSleepOverride::Inherit
        ) {
            let resolved = resolve_shared_daemon_idle_sleep_override(
                opts.shared_daemon_idle_sleep_timeout,
                None,
            );
            self.backend.set_idle_sleep_timeout(resolved);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_adapter::{DriverTrack, NativeLifecycle};
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    #[test]
    fn codex_descriptor_and_plugin_env_and_host_options_match_contract() {
        let codex = CodexDescriptor;
        assert_eq!(codex.harness_id(), "codex");
        assert_eq!(codex.display_name(), "Codex");
        assert_eq!(codex.driver_track(), DriverTrack::Native);
        assert_eq!(codex.native_lifecycle(), NativeLifecycle::SharedServer);
        assert_eq!(
            codex.default_args(),
            vec![
                std::ffi::OsString::from("app-server"),
                std::ffi::OsString::from("--stdio")
            ]
        );
        assert_eq!(codex.cmd_env_var(), "AURIGA_CODEX_APP_SERVER_CMD");
        assert_eq!(codex.args_env_var(), "AURIGA_CODEX_APP_SERVER_ARGS");
        assert!(!codex.allows_legacy_acp_subagents());
        assert_eq!(
            codex.native_storage_dir_spec(),
            Some(("CODEX_HOME", ".codex"))
        );

        let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
        // 缺失、非法回退默认 1800s；"0" 关闭；合法秒数生效
        let p_default = CodexDriverPlugin::from_env_lookup(Arc::clone(&commands), &|_| None);
        assert_eq!(
            p_default.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_mins(30))
        );
        assert_eq!(p_default.native_session_prefix(), Some("codex-thread:"));

        let p_invalid = CodexDriverPlugin::from_env_lookup(Arc::clone(&commands), &|_| {
            Some("not-a-number".to_owned())
        });
        assert_eq!(
            p_invalid.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_mins(30))
        );

        let p_zero = CodexDriverPlugin::from_env_lookup(Arc::clone(&commands), &|k| {
            (k == ENV_CODEX_DAEMON_IDLE_SLEEP_SECS).then(|| "0".to_owned())
        });
        assert_eq!(p_zero.backend().shared_daemon_idle_sleep_timeout(), None);

        let p_custom = CodexDriverPlugin::from_env_lookup(commands, &|k| {
            (k == ENV_CODEX_DAEMON_IDLE_SLEEP_SECS).then(|| "120".to_owned())
        });
        assert_eq!(
            p_custom.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(120))
        );

        // Inherit 保持构造期值；After(d) 覆盖；After(ZERO) 与 Disabled 关闭
        p_custom.apply_host_options(&PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::Inherit,
        });
        assert_eq!(
            p_custom.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(120))
        );
        p_custom.apply_host_options(&PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::After(
                Duration::from_secs(45),
            ),
        });
        assert_eq!(
            p_custom.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(45))
        );
        p_custom.apply_host_options(&PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::After(Duration::ZERO),
        });
        assert_eq!(p_custom.backend().shared_daemon_idle_sleep_timeout(), None);
        p_custom.apply_host_options(&PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::After(
                Duration::from_secs(15),
            ),
        });
        assert_eq!(
            p_custom.backend().shared_daemon_idle_sleep_timeout(),
            Some(Duration::from_secs(15))
        );
        p_custom.apply_host_options(&PluginHostOptions {
            shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride::Disabled,
        });
        assert_eq!(p_custom.backend().shared_daemon_idle_sleep_timeout(), None);
    }

    #[test]
    fn codex_driver_plugin_custom_harness_id_and_descriptor_constructors() {
        #[derive(Debug)]
        struct CustomTestDescriptor;

        impl HarnessDescriptor for CustomTestDescriptor {
            #[allow(clippy::unnecessary_literal_bound)]
            fn harness_id(&self) -> &str {
                "codex-custom-desc"
            }

            #[allow(clippy::unnecessary_literal_bound)]
            fn display_name(&self) -> &str {
                "Codex Custom Desc"
            }

            fn driver_track(&self) -> DriverTrack {
                DriverTrack::Native
            }

            fn native_lifecycle(&self) -> NativeLifecycle {
                NativeLifecycle::SharedServer
            }

            fn default_args(&self) -> Vec<OsString> {
                vec![OsString::from("app-server"), OsString::from("--stdio")]
            }

            fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
                Some(("CUSTOM_CODEX_HOME", ".custom-codex"))
            }
        }

        let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
        let staging = CodexDriverPlugin::with_harness_id(Arc::clone(&commands), " codex-staging ");
        assert_eq!(staging.harness_id(), "codex-staging");
        assert_eq!(staging.display_name(), "codex-staging");
        assert_eq!(staging.descriptor().driver_track(), DriverTrack::Native);
        assert_eq!(
            staging.descriptor().native_lifecycle(),
            NativeLifecycle::SharedServer
        );
        assert_eq!(
            staging.descriptor().default_args(),
            vec![OsString::from("app-server"), OsString::from("--stdio")]
        );
        assert_eq!(
            staging.descriptor().cmd_env_var(),
            "AURIGA_CODEX_STAGING_APP_SERVER_CMD"
        );
        assert_eq!(
            staging.descriptor().args_env_var(),
            "AURIGA_CODEX_STAGING_APP_SERVER_ARGS"
        );
        assert_eq!(
            staging.descriptor().native_storage_dir_spec(),
            Some(("CODEX_HOME", ".codex"))
        );
        assert!(!staging.descriptor().allows_legacy_acp_subagents());
        assert_eq!(staging.native_session_prefix(), Some("codex-thread:"));

        // 空白 ID 归一化回退默认 CodexDescriptor 元数据，但仍为独立后端实例。
        let fallback = CodexDriverPlugin::with_harness_id(Arc::clone(&commands), "   ");
        assert_eq!(fallback.harness_id(), "codex");
        assert_eq!(fallback.display_name(), "Codex");
        assert_eq!(
            fallback.descriptor().cmd_env_var(),
            "AURIGA_CODEX_APP_SERVER_CMD"
        );
        assert!(!Arc::ptr_eq(&staging.backend(), &fallback.backend()));

        let custom = CodexDriverPlugin::with_descriptor(commands, Arc::new(CustomTestDescriptor));
        assert_eq!(custom.harness_id(), "codex-custom-desc");
        assert_eq!(custom.display_name(), "Codex Custom Desc");
        assert_eq!(
            custom.descriptor().native_storage_dir_spec(),
            Some(("CUSTOM_CODEX_HOME", ".custom-codex"))
        );
        assert!(!Arc::ptr_eq(&staging.backend(), &custom.backend()));
    }
}
