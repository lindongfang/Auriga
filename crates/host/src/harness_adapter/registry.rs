//! L3 逻辑驱动插件注册中心（唯一事实来源）。
//!
//! 集中维护已注册原生驱动插件集合，负责按稳定字典序提供去重插件实例、
//! 后端实例与动态原生会话前缀集合，消除宿主共享层对内置插件的手工名单硬编码。

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::harness_adapter::spi::{HarnessDriverBackend, HarnessDriverPlugin};

/// 宿主逻辑驱动插件注册中心（取代历史硬编码与双轨路由表，路线 1）。
#[derive(Default)]
pub struct DriverPluginRegistry {
    plugins: BTreeMap<String, Arc<dyn HarnessDriverPlugin>>,
}

impl DriverPluginRegistry {
    /// 创建空的逻辑插件注册中心。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册或覆盖指定 `harness_id` 对应的逻辑驱动插件。
    pub fn register(&mut self, plugin: Arc<dyn HarnessDriverPlugin>) {
        let id = plugin.harness_id().trim().to_owned();
        if !id.is_empty() {
            self.plugins.insert(id, plugin);
        }
    }

    /// 使用指定 `harness_id`（可用于测试多别名共享同一后端实例）注册逻辑插件。
    pub fn register_for_id(
        &mut self,
        harness_id: impl Into<String>,
        plugin: Arc<dyn HarnessDriverPlugin>,
    ) {
        let id = harness_id.into();
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            self.plugins.insert(trimmed.to_owned(), plugin);
        }
    }

    /// 判断目标 `harness_id` 是否已作为内置/注册插件挂载。
    #[must_use]
    pub fn contains(&self, harness_id: &str) -> bool {
        self.plugins.contains_key(harness_id.trim())
    }

    /// 按 `harness_id` 检索已注册插件。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&Arc<dyn HarnessDriverPlugin>> {
        self.plugins.get(harness_id.trim())
    }

    /// 按 `harness_id` 同步查表获取对应异步后端实例。
    #[must_use]
    pub fn backend_for(&self, harness_id: &str) -> Option<Arc<dyn HarnessDriverBackend>> {
        self.get(harness_id).map(|plugin| plugin.backend())
    }

    /// 按稳定字典序返回全部已注册插件标识。
    #[must_use]
    pub fn plugin_ids(&self) -> Vec<String> {
        self.plugins.keys().cloned().collect()
    }

    /// 按 `BTreeMap` 字典序与数据指针地址去重返回当前注册的独立插件实例列表。
    #[must_use]
    pub fn unique_plugins(&self) -> Vec<Arc<dyn HarnessDriverPlugin>> {
        let mut unique: Vec<Arc<dyn HarnessDriverPlugin>> = Vec::with_capacity(self.plugins.len());
        for plugin in self.plugins.values() {
            let ptr = Arc::as_ptr(plugin).cast::<()>();
            if !unique
                .iter()
                .any(|existing| std::ptr::eq(Arc::as_ptr(existing).cast::<()>(), ptr))
            {
                unique.push(Arc::clone(plugin));
            }
        }
        unique
    }

    /// 收集当前全部已注册原生插件声明的保留会话 ID 前缀（按注册表稳定顺序去重）。
    #[must_use]
    pub fn registered_native_prefixes(&self) -> Vec<&'static str> {
        let mut prefixes = Vec::new();
        for plugin in self.plugins.values() {
            if let Some(prefix) = plugin.native_session_prefix()
                && !prefixes.contains(&prefix)
            {
                prefixes.push(prefix);
            }
        }
        prefixes
    }

    /// 按指针去重返回当前注册的独立后端实例列表（用于停机排空与同步取消）。
    #[must_use]
    pub fn unique_backends(&self) -> Vec<Arc<dyn HarnessDriverBackend>> {
        let mut unique: Vec<Arc<dyn HarnessDriverBackend>> = Vec::with_capacity(self.plugins.len());
        for plugin in self.plugins.values() {
            let backend = plugin.backend();
            if !unique
                .iter()
                .any(|existing| Arc::ptr_eq(existing, &backend))
            {
                unique.push(backend);
            }
        }
        unique
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use auriga_contract::ContractErrorCategory;
    use auriga_control_plane::ports::harness::{
        BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessLaunchSpec,
        OpenedHarnessSession, StartedHarnessSession,
    };

    use crate::harness_adapter::descriptor::GenericAcpDescriptor;
    use crate::harness_adapter::spi::{DriverRuntimeConfig, DriverTrack, StaticDriverPlugin};

    use super::*;

    struct DummyBackend;

    impl HarnessDriverBackend for DummyBackend {
        fn track(&self) -> DriverTrack {
            DriverTrack::Native
        }

        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn start_session_with_config(
            &self,
            _spec: HarnessLaunchSpec,
            _initial_config: auriga_control_plane::ports::harness::HarnessInitialSessionConfig,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn list_external_sessions(
            &self,
            _spec: HarnessLaunchSpec,
            _cursor: Option<String>,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn preview_external_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn delete_native_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _runtime: DriverRuntimeConfig,
        ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }
    }

    #[test]
    fn registry_deduplicates_plugins_and_collects_unique_prefixes() {
        let mut reg = DriverPluginRegistry::new();
        let backend: Arc<dyn HarnessDriverBackend> = Arc::new(DummyBackend);
        let plugin_a: Arc<dyn HarnessDriverPlugin> = Arc::new(
            StaticDriverPlugin::new(
                Arc::new(GenericAcpDescriptor::new("alpha-native")),
                Arc::clone(&backend),
            )
            .with_native_session_prefix(Some("alpha-native:")),
        );
        let plugin_b: Arc<dyn HarnessDriverPlugin> = Arc::new(
            StaticDriverPlugin::new(
                Arc::new(GenericAcpDescriptor::new("beta-native")),
                Arc::clone(&backend),
            )
            .with_native_session_prefix(Some("alpha-native:")),
        );

        reg.register(Arc::clone(&plugin_a));
        reg.register_for_id("alpha-alias", Arc::clone(&plugin_a));
        reg.register(plugin_b);

        assert_eq!(
            reg.plugin_ids(),
            vec![
                "alpha-alias".to_owned(),
                "alpha-native".to_owned(),
                "beta-native".to_owned()
            ]
        );
        assert_eq!(reg.unique_plugins().len(), 2);
        assert_eq!(reg.unique_backends().len(), 1);
        assert_eq!(reg.registered_native_prefixes(), vec!["alpha-native:"]);
    }
}
