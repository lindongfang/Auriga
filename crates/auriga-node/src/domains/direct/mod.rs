//! 阶段 1 纵向业务域：直接对话与原生会话接管编排骨架。
//!
//! 边界纪律：只单向依赖 `crate::kernel` 与 `auriga-protocol`，严禁感知具体内置插件实现或 HTTP 网关。

use auriga_protocol::DriverId;

use crate::kernel::session::SessionService;

/// 阶段 1 直接对话领域服务骨架。
pub struct DirectChatDomain {
    session: SessionService,
}

impl DirectChatDomain {
    /// 基于内核会话服务构造直接对话域。
    pub fn new(session: SessionService) -> Self {
        Self { session }
    }

    /// 检查给定驱动标识是否在当前节点可用。
    pub fn supports_driver(&self, driver_id: &DriverId) -> bool {
        self.session.supports_driver(driver_id)
    }

    /// 返回当前已注册可用插件数量。
    pub fn registered_plugin_count(&self) -> usize {
        self.session.registered_plugin_count()
    }

    /// 返回底层内核会话服务只读引用。
    pub fn session_service(&self) -> &SessionService {
        &self.session
    }

    /// 返回底层内核会话服务可变引用。
    pub fn session_service_mut(&mut self) -> &mut SessionService {
        &mut self.session
    }
}
