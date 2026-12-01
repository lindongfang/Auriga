//! Auriga 核心控制面与统一响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，内聚三大垂直业务域与单一共享通信入口：
//! - [`trust`]：节点身份密钥、客户端信任账本、单会话控制权（`ControlEpoch`）与 `pub(in crate::trust)` 编译期能力令牌唯一签发；
//! - [`session_hub`]：整棵主子会话树共享 `SessionActor` 的不可克隆事件定序器（[`session_hub::SessionEventSequencer`]，
//!   含宿主级不透明代际分配与稳定条目键原位更新）、主会话容量治理、共享队列与严格权限审批；
//! - [`snapshot`]：展示快照库恢复端口（由 `host` 以 `transcript` 实现注入，`control-plane` 不依赖快照库实现）；
//! - [`ops`]：两级有界命令幂等、最小操作审计、三态原生会话删除清理与一致性备份恢复；
//! - [`gateway`]：单一共享通信入口（闭合枚举 [`gateway::ConnectionGrant`] 物理隔离 `LocalOwner` / `RemoteClient` / `RemoteNotifier`
//!   权限范围，并提供跨主子交错帧按 `anchor_seq` 索引合并与慢连接有界降级的 [`gateway::IndexedStreamCoalescer`]）。

pub mod gateway;
pub mod ops;
pub mod session_hub;
pub mod snapshot;
#[cfg(test)]
mod tests;
pub mod trust;
