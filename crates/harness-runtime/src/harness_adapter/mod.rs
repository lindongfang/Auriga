pub mod descriptor;
pub mod drivers;
mod factory;
pub mod kernel;
#[cfg(test)]
mod redact;
pub mod registry;
pub mod spi;
pub mod topology;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::harness_guardrails::HarnessRuntimeStore;
use auriga_harness_api::DriverError;
use auriga_platform::env::LoginEnvSnapshot;
use descriptor::{HarnessDescriptor, NativeLifecycle};
use drivers::builtin_catalog_descriptors;
pub use kernel::attachments::BlobPromptBudget;
pub use registry::{DriverPluginRegistry, RegistrationError};
use spi::{DriverTrack, HarnessDriverPlugin};

/// 单个已知 Harness 的可执行路径、固定入口前缀、驱动参数及可选覆写环境变量配置。
#[derive(Clone, Default, Eq, PartialEq)]
pub struct HarnessCommandSpec {
    /// Harness 可执行文件路径（直接以 `Command::new` / `CreateProcessW` 拉起，禁止 Shell 字符串拼接）。
    pub program: PathBuf,
    /// 不可被 `customArgs` 覆盖的固定入口前缀（如经 `.cmd` shim 静态解析出的 Node 标志与入口 JS 脚本）。
    pub fixed_prefix_args: Vec<OsString>,
    /// 启动附带驱动参数列表（可被 `customArgs` 覆写）。
    pub args: Vec<OsString>,
    /// 面向展示与 `doctor` 诊断的原始命令路径（命中 `.cmd` shim 时保留 `.cmd` 路径；原生直连为 `None`）。
    pub display_program: Option<PathBuf>,
    /// 测试或诊断覆写环境变量（严禁打印至日志）。
    pub env_overrides: BTreeMap<String, String>,
}

impl fmt::Debug for HarnessCommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessCommandSpec")
            .field("prefix_count", &self.fixed_prefix_args.len())
            .field("arg_count", &self.args.len())
            .field("env_count", &self.env_overrides.len())
            .field("has_display_program", &self.display_program.is_some())
            .finish_non_exhaustive()
    }
}

impl HarnessCommandSpec {
    /// 按序拼接固定入口前缀与有效驱动参数，供进程拉起原语直接透传。
    #[must_use]
    pub fn effective_args(&self) -> Vec<OsString> {
        let mut out = Vec::with_capacity(self.fixed_prefix_args.len() + self.args.len());
        out.extend(self.fixed_prefix_args.iter().cloned());
        out.extend(self.args.iter().cloned());
        out
    }

    /// 返回面向配置展示与诊断的原始程序路径（优先保留 `.cmd` shim 原始路径）。
    #[must_use]
    pub fn display_program_path(&self) -> &Path {
        self.display_program.as_deref().unwrap_or(&self.program)
    }
}

/// 宿主可配置 Harness 统一命令注册表（按 `harness_id` 单表索引，清退双轨命令表）。
#[derive(Clone, Default)]
pub struct HarnessRegistryConfig {
    entries: BTreeMap<String, HarnessCommandSpec>,
}

impl fmt::Debug for HarnessRegistryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessRegistryConfig")
            .field("entry_count", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl HarnessRegistryConfig {
    /// 创建空的注册表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 从标准环境变量构建默认注册表（由全部内置 [`HarnessDescriptor`] 统一装配）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn from_env() -> Result<Self, RegistrationError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// 基于给定键值读取回调构建注册表（内部及无竞态测试共用）。
    ///
    /// # Errors
    /// 内置驱动目录不合法时拒绝装配。
    pub fn from_lookup<F>(lookup: F) -> Result<Self, RegistrationError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::new();
        for desc in builtin_catalog_descriptors()? {
            desc.register_from_lookup(&mut cfg, &lookup);
        }
        Ok(cfg)
    }

    /// 登记或覆盖指定 `harness_id` 的可执行启动配置。
    pub fn register(&mut self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        let id = harness_id.into();
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            self.entries.insert(trimmed.to_owned(), spec);
        }
    }

    /// 查询指定 `harness_id` 的启动配置。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&HarnessCommandSpec> {
        self.entries.get(harness_id.trim())
    }

    /// 返回当前已显式登记的所有 `harness_id`。
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }
}

pub(crate) fn parse_env_args(raw: Option<&str>) -> Vec<OsString> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[')
        && let Ok(items) = serde_json::from_str::<Vec<String>>(trimmed)
    {
        return items.into_iter().map(OsString::from).collect();
    }
    trimmed.split_whitespace().map(OsString::from).collect()
}

/// 将共享插件描述符按实际生效的 `harness_id` 别名动态绑定，
/// 使 `cmd_env_var`/`args_env_var`/`detect_command`/`resolve_command` 按别名独立查表与探测。
pub struct AliasedDescriptor<'a> {
    inner: &'a dyn HarnessDescriptor,
    effective_id: &'a str,
}

impl<'a> AliasedDescriptor<'a> {
    #[must_use]
    pub const fn new(inner: &'a dyn HarnessDescriptor, effective_id: &'a str) -> Self {
        Self {
            inner,
            effective_id,
        }
    }
}

impl HarnessDescriptor for AliasedDescriptor<'_> {
    fn harness_id(&self) -> &str {
        self.effective_id
    }

    fn display_name(&self) -> &str {
        self.inner.display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.inner.driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.inner.native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.inner.default_args()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.inner.allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.inner.native_storage_dir_spec()
    }
}

#[derive(Clone, Debug)]
pub struct CustomPluginDescriptor {
    pub harness_id: String,
    pub lifecycle: NativeLifecycle,
}

impl HarnessDescriptor for CustomPluginDescriptor {
    fn harness_id(&self) -> &str {
        &self.harness_id
    }

    fn driver_track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.lifecycle
    }
}

/// 通过持有 `Arc<dyn HarnessDriverPlugin>` 将其 `&dyn HarnessDescriptor` 完整转发为独立 `Arc<dyn HarnessDescriptor>`。
pub struct PluginDescriptorProxy(pub Arc<dyn HarnessDriverPlugin>);

impl HarnessDescriptor for PluginDescriptorProxy {
    fn harness_id(&self) -> &str {
        self.0.descriptor().harness_id()
    }

    fn display_name(&self) -> &str {
        self.0.descriptor().display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.0.descriptor().driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.0.descriptor().native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.0.descriptor().default_args()
    }

    fn cmd_env_var(&self) -> String {
        self.0.descriptor().cmd_env_var()
    }

    fn args_env_var(&self) -> String {
        self.0.descriptor().args_env_var()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.0.descriptor().allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.0.descriptor().native_storage_dir_spec()
    }

    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        self.0.descriptor().register_from_lookup(cfg, lookup);
    }

    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        self.0.descriptor().detect_binary_in_env(login_env)
    }

    fn detect_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, DriverError> {
        self.0.descriptor().detect_command(commands, login_env)
    }

    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, DriverError> {
        self.0
            .descriptor()
            .resolve_command(commands, login_env, runtime_store)
    }
}

use descriptor::{BorrowedDescriptor, GenericAcpDescriptor};
use spi::HarnessDriverBackend;

pub struct DriverRoute {
    pub id: String,
    pub descriptor: Arc<dyn HarnessDescriptor>,
    pub backend: Arc<dyn HarnessDriverBackend>,
    pub track: DriverTrack,
    pub builtin: bool,
    pub native_prefix: Option<&'static str>,
}

impl DriverPluginRegistry {
    /// 解析静态登记、最长前缀及声明式 ACP，并核对描述符和后端轨道。
    /// # Errors
    /// 内置登记缺失或轨道不符时拒绝降级。
    pub fn route(
        &self,
        id: &str,
        acp_backend: &Arc<drivers::acp::AcpBackend>,
        builtin_ids: &[String],
    ) -> Result<DriverRoute, DriverError> {
        let id = id.trim();
        let (descriptor, backend, native_prefix, source, expected_track): (
            Arc<dyn HarnessDescriptor>,
            Arc<dyn HarnessDriverBackend>,
            _,
            _,
            _,
        ) = if let Some((plugin, prefix)) = self.resolve(id) {
            (
                Arc::new(PluginDescriptorProxy(Arc::clone(plugin))),
                plugin.backend(),
                prefix,
                true,
                DriverTrack::Native,
            )
        } else {
            let (descriptor, source): (Arc<dyn HarnessDescriptor>, _) =
                if let Some(desc) = self.builtin_acp_descriptor(id) {
                    (Arc::new(BorrowedDescriptor(desc)), true)
                } else if builtin_ids.iter().any(|builtin| builtin == id) {
                    tracing::error!("harness_builtin_route_missing");
                    return Err(DriverError::InternalUnavailable);
                } else {
                    (Arc::new(GenericAcpDescriptor::new(id)), false)
                };
            (
                descriptor,
                acp_backend.clone(),
                None,
                source,
                DriverTrack::StandardAcp,
            )
        };
        if descriptor.driver_track() != expected_track || backend.track() != expected_track {
            tracing::error!("harness_driver_track_mismatch");
            return Err(DriverError::InternalUnavailable);
        }
        Ok(DriverRoute {
            id: id.to_owned(),
            descriptor,
            backend,
            track: expected_track,
            builtin: source,
            native_prefix,
        })
    }
}
