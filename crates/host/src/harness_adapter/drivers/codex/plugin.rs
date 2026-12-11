//! Codex 原生逻辑驱动插件注册入口与宿主启动/配置同步钩子。

use std::sync::Arc;

use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::descriptor::HarnessDescriptor;
use crate::harness_adapter::spi::{
    HarnessDriverBackend, HarnessDriverPlugin, HostStartContext, PluginHostOptions,
    SharedDaemonIdleSleepOverride,
};
use crate::harness_adapter::topology::shared_server::resolve_shared_daemon_idle_sleep_override;

use super::CODEX_NATIVE_SESSION_PREFIX;
use super::daemon::{
    CodexAppServerBackend, ENV_CODEX_DAEMON_IDLE_SLEEP_SECS, parse_codex_idle_sleep_timeout_env,
};
use super::descriptor::CodexDescriptor;

/// Codex 原生逻辑插件封装：向 [`crate::harness_adapter::registry::DriverPluginRegistry`] 挂载 [`CodexDescriptor`] 与 [`CodexAppServerBackend`]。
pub struct CodexDriverPlugin {
    descriptor: CodexDescriptor,
    backend: Arc<CodexAppServerBackend>,
}

impl CodexDriverPlugin {
    /// 构造默认 Codex 原生逻辑插件实例（读取 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 默认休眠阈值）。
    #[must_use]
    pub fn new(commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>) -> Self {
        Self::from_env_lookup(commands, &|key| std::env::var(key).ok())
    }

    /// 使用纯注入环境变量读取回调构造 Codex 原生逻辑插件实例（便于并发无竞态单测）。
    #[must_use]
    pub fn from_env_lookup(
        commands: Arc<std::sync::RwLock<HarnessRegistryConfig>>,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let backend = Arc::new(CodexAppServerBackend::new(commands));
        let raw_env = lookup(ENV_CODEX_DAEMON_IDLE_SLEEP_SECS);
        let timeout = parse_codex_idle_sleep_timeout_env(raw_env.as_deref());
        backend.set_idle_sleep_timeout(timeout);
        Self {
            descriptor: CodexDescriptor,
            backend,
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

    fn native_session_prefix(&self) -> Option<&'static str> {
        Some(CODEX_NATIVE_SESSION_PREFIX)
    }

    fn on_host_start(&self, ctx: &HostStartContext<'_>) {
        super::attachments::sweep_orphan_codex_attachments(ctx.data_dir);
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
}
