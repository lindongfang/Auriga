//! 下行 ACP Harness 运行时端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅依赖本模块定义的窄端口与生命周期事件，不依赖 `auriga-harness-driver` 具体实现（见 ADR-0013）：
//! - 生产环境由顶层 `auriga-host` 将 `auriga-harness-driver` 适配注入；
//! - 控制面单元与并发测试注入确定性的假 Harness，可复现验证 `0ms` 连发子会话审批、异常中断不盲目重发等时序不变量。
//!
//! 会话创建、流式提示与权限请求回调方法随 Milestone 1 单会话闭环落地。

use auriga_contract::ContractErrorCategory;

/// 受管 Harness 实例连接健康状态摘要。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarnessConnectionHealth {
    /// ACP 握手已完成，可承载会话请求。
    Ready,
    /// 连接已断开或受管子进程组已退出。
    Disconnected,
}

/// 控制面向下行 ACP 驱动发起调度的依赖反转端口。
pub trait HarnessPort: Send + Sync {
    /// 查询指定 Harness 连接实例当前的运行健康状态。
    ///
    /// # Errors
    ///
    /// 连接标识不存在或底层驱动不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory>;
}
