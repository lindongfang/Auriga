//! Auriga 核心控制面与统一响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，按“协议入口 → 领域 → 依赖反转端口”单向分层（见 ADR-0013）：
//! - [`gateway`]：单一共享通信入口（闭合枚举 [`gateway::ConnectionGrant`] 物理隔离 `LocalOwner` / `LocalAdmin` /
//!   `RemoteClient` / `RemoteNotifier` 权限范围，并提供跨主子交错帧按 `anchor_seq` 索引合并与慢连接有界降级的 [`gateway::IndexedStreamCoalescer`]）；
//! - [`trust`]：节点身份、客户端信任账本、单会话控制权（`ControlEpoch`）与 `pub(in crate::trust)` 编译期能力令牌唯一签发；
//! - [`session_hub`]：整棵主子会话树共享 `SessionActor` 的不可克隆事件定序器（[`session_hub::SessionEventSequencer`]）、
//!   可注入资源治理策略（[`session_hub::SessionResourcePolicy`]）、共享队列与严格权限审批；
//! - [`ops`]：两级有界命令幂等（宿主决定持久级别）、最小操作审计、三态原生会话删除清理与一致性备份恢复；
//! - 依赖反转端口（由 `host` 适配注入）：[`store`]（`control.db` 端口）、[`snapshot`]（`transcript.db` 恢复端口）与 [`harness`]（下行 ACP 驱动端口）。

pub mod gateway;
pub mod harness;
pub mod ops;
pub mod session_hub;
pub mod snapshot;
pub mod store;
#[cfg(test)]
mod tests;
pub mod trust;
