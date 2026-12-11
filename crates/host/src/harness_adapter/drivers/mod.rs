//! L3 下行驱动后端具体转换器集合。

pub mod acp;
pub mod codex;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

use auriga_contract::ContractErrorCategory;
use auriga_platform::env::LoginEnvSnapshot;

use crate::harness_adapter::descriptor::{
    HarnessDescriptor, NativeLifecycle, declarative_builtin_descriptors,
};
use crate::harness_adapter::drivers::codex::CodexDriverPlugin;
use crate::harness_adapter::registry::DriverPluginRegistry;
use crate::harness_adapter::spi::{DriverTrack, HarnessDriverPlugin};
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, PluginDescriptorProxy};
use crate::harness_guardrails::HarnessRuntimeStore;

/// 装配宿主内置原生逻辑驱动插件注册中心（宿主门面通过本工厂装配，不直接硬编码具体厂商类型）。
#[must_use]
pub fn builtin_plugin_registry(
    commands: Arc<RwLock<HarnessRegistryConfig>>,
) -> DriverPluginRegistry {
    let mut registry = DriverPluginRegistry::new();
    registry.register(Arc::new(CodexDriverPlugin::new(commands)));
    registry
}

/// 由内置原生逻辑插件注册中心推导出全部内置插件 ID 列表（唯一事实来源）。
#[must_use]
pub fn builtin_plugin_ids() -> Vec<String> {
    static BUILTIN_PLUGIN_IDS: OnceLock<Vec<String>> = OnceLock::new();
    BUILTIN_PLUGIN_IDS
        .get_or_init(|| {
            let dummy_commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
            builtin_plugin_registry(dummy_commands).plugin_ids()
        })
        .clone()
}

struct StaticDescriptorRef(&'static dyn HarnessDescriptor);

impl HarnessDescriptor for StaticDescriptorRef {
    fn harness_id(&self) -> &str {
        self.0.harness_id()
    }

    fn display_name(&self) -> &str {
        self.0.display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.0.driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.0.native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.0.default_args()
    }

    fn cmd_env_var(&self) -> String {
        self.0.cmd_env_var()
    }

    fn args_env_var(&self) -> String {
        self.0.args_env_var()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.0.allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.0.native_storage_dir_spec()
    }

    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        self.0.register_from_lookup(cfg, lookup);
    }

    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        self.0.detect_binary_in_env(login_env)
    }

    fn detect_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        self.0.detect_command(commands, login_env)
    }

    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        self.0.resolve_command(commands, login_env, runtime_store)
    }
}

/// 按稳定顺序返回全仓内置目录描述符列表（已注册内置原生插件在前，其余声明式内置 ACP 在后，去重并缓存）。
#[must_use]
pub fn builtin_catalog_descriptors() -> Vec<Arc<dyn HarnessDescriptor>> {
    static CATALOG_DESCRIPTORS: OnceLock<Vec<Arc<dyn HarnessDescriptor>>> = OnceLock::new();
    CATALOG_DESCRIPTORS
        .get_or_init(|| {
            let dummy_commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
            let registry = builtin_plugin_registry(dummy_commands);
            let mut out: Vec<Arc<dyn HarnessDescriptor>> = registry
                .unique_plugins()
                .into_iter()
                .map(|plugin: Arc<dyn HarnessDriverPlugin>| {
                    Arc::new(PluginDescriptorProxy(plugin)) as Arc<dyn HarnessDescriptor>
                })
                .collect();
            let mut seen: BTreeSet<String> =
                out.iter().map(|d| d.harness_id().to_owned()).collect();
            for desc in declarative_builtin_descriptors() {
                if seen.insert(desc.harness_id().to_owned()) {
                    out.push(Arc::new(StaticDescriptorRef(desc)));
                }
            }
            out
        })
        .clone()
}
