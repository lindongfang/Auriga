//! 核心控制面数据库（`control.db`）存储端口（依赖反转边界）。
//!
//! 领域模块通过本端口提交类型化原子变更与持久级幂等记录，不直接耦合底层 SQLite 连接（见 ADR-0013）：
//! - 生产环境由 `auriga-host` 绑定专用单写线程批量提交（group commit）实现注入；
//! - 控制面领域单测使用纯内存存储实现，零磁盘 I/O 验证状态转换。
//!
//! 具体事务请求枚举随 Milestone 1 存储模型定案落地。

use auriga_contract::ContractErrorCategory;

/// 控制面持久存储健康与迁移就绪状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreReadiness {
    /// 当前已应用的 `control.db` 结构版本号（`PRAGMA user_version`）。
    pub schema_version: u32,
}

/// 核心控制面持久层窄端口。
pub trait ControlStore: Send + Sync {
    /// 读取当前控制面存储就绪与结构版本状态。
    ///
    /// # Errors
    ///
    /// 存储工作线程不可用或已停机时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory>;
}
