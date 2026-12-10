//! L3 下行驱动后端具体转换器集合。

pub mod acp_backend;
pub mod codex_app_server_backend;

use std::sync::{Arc, RwLock};

use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::drivers::codex_app_server_backend::CodexDriverPlugin;
use crate::harness_adapter::spi::DriverPluginRegistry;

/// 装配宿主内置原生逻辑驱动插件注册中心（宿主门面通过本工厂装配，不直接硬编码具体厂商类型）。
#[must_use]
pub(crate) fn builtin_plugin_registry(
    commands: Arc<RwLock<HarnessRegistryConfig>>,
) -> DriverPluginRegistry {
    let mut registry = DriverPluginRegistry::new();
    registry.register(Arc::new(CodexDriverPlugin::new(commands)));
    registry
}
