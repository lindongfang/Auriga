//! 会话、回合与统一审批编排模块骨架。
//!
//! 边界纪律：严禁依赖 HTTP/Axum 类型；仅通过 `auriga-harness` 与 `auriga-protocol` 协作。

use auriga_harness::DriverRegistry;
use auriga_protocol::DriverId;

/// 节点会话编排服务骨架。
#[derive(Debug)]
pub struct SessionService {
    registry: DriverRegistry,
}

impl SessionService {
    /// 使用首版内置驱动描述初始化会话服务骨架。
    pub fn with_builtin_drivers() -> Self {
        Self {
            registry: DriverRegistry::with_builtin_descriptors(),
        }
    }

    /// 检查给定协议驱动标识是否已在当前节点注册。
    pub fn supports_driver(&self, driver_id: &DriverId) -> bool {
        self.registry.get(driver_id.as_str()).is_some()
    }

    /// 返回当前已注册驱动数量。
    pub fn registered_driver_count(&self) -> usize {
        self.registry.list().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_builtin_drivers_from_registry() {
        let service = SessionService::with_builtin_drivers();
        let codex = DriverId::parse("builtin.codex").expect("合法驱动标识");
        let unknown = DriverId::parse("plugin.missing").expect("合法驱动标识");
        assert!(service.supports_driver(&codex));
        assert!(!service.supports_driver(&unknown));
    }
}
