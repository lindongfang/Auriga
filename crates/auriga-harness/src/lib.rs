#![forbid(unsafe_code)]

//! Auriga Harness 开放驱动抽象与注册表 crate。
//!
//! 边界纪律：仅允许依赖 `auriga-platform`，严禁依赖 `auriga-protocol`、SQLite 或 HTTP 框架。

use std::collections::BTreeMap;

/// 已注册驱动的基础描述信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessDriverDescriptor {
    /// 开放驱动标识（例如 `builtin.codex`、`builtin.pi` 或外部插件标识）。
    pub driver_id: String,
    /// 驱动展示名称。
    pub display_name: String,
    /// 驱动运行的宿主平台标识（来自 `auriga-platform`）。
    pub host_platform: &'static str,
}

/// 驱动注册错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    /// 驱动标识为空。
    EmptyDriverId,
    /// 驱动标识包含协议不允许的字符。
    InvalidDriverIdCharacter(char),
    /// 相同驱动标识已注册。
    DuplicateDriverId(String),
}

/// 开放式 Harness 驱动注册表，同时支撑内置驱动与未来第三方插件驱动。
#[derive(Debug, Default)]
pub struct DriverRegistry {
    drivers: BTreeMap<String, HarnessDriverDescriptor>,
}

impl DriverRegistry {
    /// 创建空注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建包含首版内置驱动（`builtin.codex` 与 `builtin.pi`）的默认注册表骨架。
    pub fn with_builtin_descriptors() -> Self {
        let mut registry = Self::new();
        registry
            .register("builtin.codex", "Codex CLI")
            .expect("内置 codex 驱动注册不应冲突");
        registry
            .register("builtin.pi", "Pi Coding Agent")
            .expect("内置 pi 驱动注册不应冲突");
        registry
    }

    /// 注册一个驱动描述，驱动标识字符集与控制面协议约定保持一致（小写 ASCII 字母、数字及 `.`、`-`、`_`）。
    pub fn register(
        &mut self,
        driver_id: impl Into<String>,
        display_name: impl Into<String>,
    ) -> Result<(), RegistryError> {
        let driver_id = driver_id.into();
        if driver_id.is_empty() {
            return Err(RegistryError::EmptyDriverId);
        }
        for ch in driver_id.chars() {
            let allowed =
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_');
            if !allowed {
                return Err(RegistryError::InvalidDriverIdCharacter(ch));
            }
        }
        if self.drivers.contains_key(&driver_id) {
            return Err(RegistryError::DuplicateDriverId(driver_id));
        }
        self.drivers.insert(
            driver_id.clone(),
            HarnessDriverDescriptor {
                driver_id,
                display_name: display_name.into(),
                host_platform: auriga_platform::TARGET_PLATFORM,
            },
        );
        Ok(())
    }

    /// 按驱动标识查询描述。
    pub fn get(&self, driver_id: &str) -> Option<&HarnessDriverDescriptor> {
        self.drivers.get(driver_id)
    }

    /// 返回按标识有序排列的全部已注册驱动列表。
    pub fn list(&self) -> Vec<&HarnessDriverDescriptor> {
        self.drivers.values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_contains_codex_and_pi_and_accepts_plugins() {
        let mut registry = DriverRegistry::with_builtin_descriptors();
        assert!(registry.get("builtin.codex").is_some());
        assert!(registry.get("builtin.pi").is_some());

        registry
            .register("plugin.acme", "Acme Agent")
            .expect("应允许动态扩展第三方插件驱动");
        assert_eq!(registry.list().len(), 3);
        assert_eq!(
            registry.get("plugin.acme").map(|d| d.host_platform),
            Some("windows")
        );
    }

    #[test]
    fn rejects_empty_invalid_character_or_duplicate_driver_ids() {
        let mut registry = DriverRegistry::with_builtin_descriptors();
        assert_eq!(
            registry.register("", "Empty"),
            Err(RegistryError::EmptyDriverId)
        );
        assert_eq!(
            registry.register("   ", "Blank"),
            Err(RegistryError::InvalidDriverIdCharacter(' '))
        );
        assert_eq!(
            registry.register("plugin.Acme", "Upper"),
            Err(RegistryError::InvalidDriverIdCharacter('A'))
        );
        assert_eq!(
            registry.register("plugin/escape", "Slash"),
            Err(RegistryError::InvalidDriverIdCharacter('/'))
        );
        assert_eq!(
            registry.register("builtin.codex", "Duplicate"),
            Err(RegistryError::DuplicateDriverId(
                "builtin.codex".to_string()
            ))
        );
    }
}
