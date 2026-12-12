//! 宿主驱动目录。原生主项、别名和内置 ACP 共用名称空间，只有主项持有原生前缀。

use std::collections::BTreeMap;
use std::sync::Arc;

use super::descriptor::declarative_builtin_descriptors;
use super::spi::{HarnessDriverBackend, HarnessDriverPlugin, is_reserved_session_prefix};

/// 装配失败仅暴露错误种类，不回显插件提供的标识、路径或配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistrationError {
    EmptyId,
    DescriptorIdMismatch,
    DuplicateId,
    BuiltinIdConflict,
    AliasConflict,
    UnknownPrimary,
    EmptyPrefix,
    ReservedPrefix,
    PrefixConflict,
    RegistryUnavailable,
}

impl std::fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "驱动目录注册失败（{self:?}）")
    }
}

impl std::error::Error for RegistrationError {}

enum Entry {
    Primary {
        plugin: Arc<dyn HarnessDriverPlugin>,
        prefix: Option<&'static str>,
    },
    Alias(String),
    BuiltinAcp,
}

/// 主项与别名参与原生路由。内置 ACP 仅占名，仍走标准引擎。
pub struct DriverPluginRegistry {
    entries: BTreeMap<String, Entry>,
}

fn checked_id(raw: &str) -> Result<&str, RegistrationError> {
    let id = raw.trim();
    if id.is_empty() {
        Err(RegistrationError::EmptyId)
    } else {
        Ok(id)
    }
}

impl DriverPluginRegistry {
    /// 创建已保护内置 ACP 名称的空原生目录。
    ///
    /// # Errors
    /// 内置 ACP 声明为空或重名时拒绝装配。
    pub fn new() -> Result<Self, RegistrationError> {
        Self::from_plugins([])
    }

    /// 先装配原生插件，再登记 ACP。所有声明通过前不会发布局部目录。
    pub(super) fn from_plugins(
        plugins: impl IntoIterator<Item = Arc<dyn HarnessDriverPlugin>>,
    ) -> Result<Self, RegistrationError> {
        let mut registry = Self {
            entries: BTreeMap::new(),
        };
        for plugin in plugins {
            registry.register(plugin)?;
        }
        for descriptor in declarative_builtin_descriptors() {
            registry.reserve_acp(descriptor.harness_id())?;
        }
        Ok(registry)
    }

    fn reserve_acp(&mut self, id: &str) -> Result<(), RegistrationError> {
        let id = checked_id(id)?;
        if self.entries.contains_key(id) {
            return Err(RegistrationError::BuiltinIdConflict);
        }
        self.entries.insert(id.to_owned(), Entry::BuiltinAcp);
        Ok(())
    }

    fn require_vacant(&self, id: &str, alias: bool) -> Result<(), RegistrationError> {
        match self.entries.get(id) {
            None => Ok(()),
            Some(Entry::BuiltinAcp) => Err(RegistrationError::BuiltinIdConflict),
            Some(Entry::Primary { .. }) if !alias => Err(RegistrationError::DuplicateId),
            Some(_) => Err(RegistrationError::AliasConflict),
        }
    }

    /// 登记独立主插件。共享后端不赋予共享前缀的权利。
    ///
    /// # Errors
    /// 标识不一致、名称被占用或前缀非法时原表保持不变。
    pub fn register(
        &mut self,
        plugin: Arc<dyn HarnessDriverPlugin>,
    ) -> Result<(), RegistrationError> {
        let id = checked_id(plugin.harness_id())?;
        if id != checked_id(plugin.descriptor().harness_id())? {
            return Err(RegistrationError::DescriptorIdMismatch);
        }
        self.require_vacant(id, false)?;
        let prefix = plugin.native_session_prefix().map(str::trim);
        if let Some(value) = prefix {
            if value.is_empty() {
                return Err(RegistrationError::EmptyPrefix);
            }
            if is_reserved_session_prefix(value) {
                return Err(RegistrationError::ReservedPrefix);
            }
            if self.prefixes().any(|existing| existing == value) {
                return Err(RegistrationError::PrefixConflict);
            }
        }
        self.entries
            .insert(id.to_owned(), Entry::Primary { plugin, prefix });
        Ok(())
    }

    /// 别名只引用已登记的主 ID，不接受外部传入的插件对象。
    ///
    /// # Errors
    /// 空白标识、非主项目标或已占用的名称均被拒绝。
    pub fn register_alias(
        &mut self,
        alias: &str,
        primary_id: &str,
    ) -> Result<(), RegistrationError> {
        let alias = checked_id(alias)?;
        let primary_id = checked_id(primary_id)?;
        if !matches!(self.entries.get(primary_id), Some(Entry::Primary { .. })) {
            return Err(RegistrationError::UnknownPrimary);
        }
        self.require_vacant(alias, true)?;
        self.entries
            .insert(alias.to_owned(), Entry::Alias(primary_id.to_owned()));
        Ok(())
    }

    pub(super) fn resolve(
        &self,
        id: &str,
    ) -> Option<(&Arc<dyn HarnessDriverPlugin>, Option<&'static str>)> {
        let mut entry = self.entries.get(id.trim())?;
        if let Entry::Alias(primary) = entry {
            entry = self.entries.get(primary)?;
        }
        match entry {
            Entry::Primary { plugin, prefix } => Some((plugin, *prefix)),
            _ => None,
        }
    }

    #[must_use]
    pub fn contains(&self, harness_id: &str) -> bool {
        self.resolve(harness_id).is_some()
    }

    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&Arc<dyn HarnessDriverPlugin>> {
        self.resolve(harness_id).map(|(plugin, _)| plugin)
    }

    #[must_use]
    pub fn backend_for(&self, harness_id: &str) -> Option<Arc<dyn HarnessDriverBackend>> {
        self.get(harness_id).map(|plugin| plugin.backend())
    }

    /// 字典序列举全部原生主 ID 及其显式别名。
    #[must_use]
    pub fn plugin_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, entry)| !matches!(entry, Entry::BuiltinAcp))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// 每个插件仅主项参与宿主启动与选项通知。
    #[must_use]
    pub fn unique_plugins(&self) -> Vec<Arc<dyn HarnessDriverPlugin>> {
        self.entries
            .values()
            .filter_map(|entry| match entry {
                Entry::Primary { plugin, .. } => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    fn prefixes(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.values().filter_map(|entry| match entry {
            Entry::Primary { prefix, .. } => *prefix,
            _ => None,
        })
    }

    #[must_use]
    pub fn registered_native_prefixes(&self) -> Vec<&'static str> {
        self.prefixes().collect()
    }

    /// 独立插件也可能共享同一个后端，只取消、排空一次。
    #[must_use]
    pub fn unique_backends(&self) -> Vec<Arc<dyn HarnessDriverBackend>> {
        let mut unique = Vec::new();
        for plugin in self.unique_plugins() {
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

    #[cfg(test)]
    pub(super) fn replace_backend_for_test(
        &mut self,
        id: &str,
        backend: Arc<dyn HarnessDriverBackend>,
    ) {
        let Some(Entry::Primary { plugin, prefix }) = self.entries.get_mut(id) else {
            panic!("替换目标必须为已注册主插件");
        };
        let descriptor = Arc::new(super::PluginDescriptorProxy(Arc::clone(plugin)));
        *plugin = Arc::new(
            super::StaticDriverPlugin::new(descriptor, backend).with_native_session_prefix(*prefix),
        );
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

    fn native(id: &str, prefix: &'static str) -> Arc<dyn HarnessDriverPlugin> {
        Arc::new(
            StaticDriverPlugin::new(
                Arc::new(GenericAcpDescriptor::new(id)),
                Arc::new(DummyBackend),
            )
            .with_native_session_prefix(Some(prefix)),
        )
    }

    #[test]
    fn registration_conflict_preserves_first_plugin() {
        for (a, b) in [("first:", "second:"), ("second:", "first:")] {
            let mut registry = DriverPluginRegistry::new().unwrap();
            let first = native("owner", a);
            registry.register(Arc::clone(&first)).unwrap();
            assert_eq!(
                registry.register(Arc::clone(&first)),
                Err(RegistrationError::DuplicateId)
            );
            assert_eq!(
                registry.register(native(" owner ", b)),
                Err(RegistrationError::DuplicateId)
            );
            assert!(Arc::ptr_eq(
                registry.get("owner").expect("registered"),
                &first
            ));
            assert_eq!(registry.registered_native_prefixes(), [a]);
            registry.register(native("other", b)).unwrap();
        }
    }

    #[test]
    fn registration_conflict_rejects_second_prefix_owner() {
        for (a, b) in [("one", "two"), ("two", "one")] {
            for shared in [false, true] {
                let mut registry = DriverPluginRegistry::new().unwrap();
                let first = native(a, " shared: ");
                let second = if shared {
                    Arc::new(
                        StaticDriverPlugin::new(
                            Arc::new(GenericAcpDescriptor::new(b)),
                            first.backend(),
                        )
                        .with_native_session_prefix(Some("shared:")),
                    ) as Arc<dyn HarnessDriverPlugin>
                } else {
                    native(b, "shared:")
                };
                registry.register(Arc::clone(&first)).unwrap();
                assert_eq!(
                    registry.register(second),
                    Err(RegistrationError::PrefixConflict)
                );
                assert!(!registry.contains(b));
                assert!(Arc::ptr_eq(registry.get(a).unwrap(), &first));
                assert_eq!(registry.registered_native_prefixes(), ["shared:"]);
                registry.register(native(b, "Shared:")).unwrap();
                assert_eq!(registry.unique_backends().len(), 2);
            }
        }
    }

    #[test]
    fn builtin_names_are_reserved_in_both_orders() {
        let mut registry = DriverPluginRegistry::new().unwrap();
        assert_eq!(registry.reserve_acp(" "), Err(RegistrationError::EmptyId));
        for descriptor in declarative_builtin_descriptors() {
            let id = descriptor.harness_id();
            let plugin = native(&format!(" {id} "), "shared:");
            assert_eq!(
                DriverPluginRegistry::from_plugins([Arc::clone(&plugin)]).err(),
                Some(RegistrationError::BuiltinIdConflict)
            );
            assert_eq!(
                registry.register(plugin),
                Err(RegistrationError::BuiltinIdConflict)
            );
            assert_eq!(
                registry.reserve_acp(id),
                Err(RegistrationError::BuiltinIdConflict)
            );
            assert!(!registry.contains(id));
        }
        assert!(registry.plugin_ids().is_empty());
        assert!(registry.registered_native_prefixes().is_empty());
    }

    struct MismatchedPlugin(GenericAcpDescriptor);

    impl HarnessDriverPlugin for MismatchedPlugin {
        fn harness_id(&self) -> &'static str {
            "different"
        }
        fn descriptor(&self) -> &dyn super::super::HarnessDescriptor {
            &self.0
        }
        fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
            Arc::new(DummyBackend)
        }
    }

    #[test]
    fn malformed_declarations_do_not_claim_ids_or_prefixes() {
        let mut registry = DriverPluginRegistry::new().unwrap();
        assert_eq!(
            registry.register(native("  ", "a:")),
            Err(RegistrationError::EmptyId)
        );
        for (id, error) in [
            (" ", RegistrationError::EmptyId),
            ("other", RegistrationError::DescriptorIdMismatch),
        ] {
            assert_eq!(
                registry.register(Arc::new(MismatchedPlugin(GenericAcpDescriptor::new(id)))),
                Err(error)
            );
        }
        assert_eq!(
            registry.register(native("different", "  ")),
            Err(RegistrationError::EmptyPrefix)
        );
        for prefix in [" acp: ", "auriga-native:", "pi-rpc:", "claude-stream:"] {
            assert_eq!(
                registry.register(native("different", prefix)),
                Err(RegistrationError::ReservedPrefix)
            );
        }
        assert!(registry.plugin_ids().is_empty());
        registry
            .register(native(" different ", "acp:custom:"))
            .unwrap();
        registry.register(native("Different", "a:")).unwrap();
        assert_eq!(registry.plugin_ids(), ["Different", "different"]);
    }

    #[test]
    fn aliases_cannot_shadow_or_rebind_entries() {
        let mut registry = DriverPluginRegistry::new().unwrap();
        let first = native("first", "a:");
        registry.register(Arc::clone(&first)).unwrap();
        registry.register(native("second", "b:")).unwrap();
        registry.register_alias(" alt ", " first ").unwrap();
        for (alias, target, error) in [
            (" ", "first", RegistrationError::EmptyId),
            ("free", " ", RegistrationError::EmptyId),
            ("free", "missing", RegistrationError::UnknownPrimary),
            ("free", "pi", RegistrationError::UnknownPrimary),
            ("free", "alt", RegistrationError::UnknownPrimary),
            ("first", "second", RegistrationError::AliasConflict),
            ("alt", "first", RegistrationError::AliasConflict),
            ("alt", "second", RegistrationError::AliasConflict),
            ("pi", "first", RegistrationError::BuiltinIdConflict),
        ] {
            assert_eq!(registry.register_alias(alias, target), Err(error));
        }
        assert_eq!(
            registry.register(native("alt", "new:")),
            Err(RegistrationError::AliasConflict)
        );
        assert_eq!(
            registry.reserve_acp(" alt "),
            Err(RegistrationError::BuiltinIdConflict)
        );
        registry.register_alias("free", "first").unwrap();
        for key in ["first", "alt", "free"] {
            assert!(Arc::ptr_eq(registry.get(key).unwrap(), &first));
            assert!(Arc::ptr_eq(
                &registry.backend_for(key).unwrap(),
                &first.backend()
            ));
        }
        assert_eq!(registry.plugin_ids(), ["alt", "first", "free", "second"]);
        assert_eq!(registry.unique_plugins().len(), 2);
        assert_eq!(registry.registered_native_prefixes(), ["a:", "b:"]);
    }
}
