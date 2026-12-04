//! Auriga 核心控制面与统一响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，物理目录严格按
//! “协议入口（`ingress`）→ 核心领域（`domain`）→ 依赖反转窄端口（`ports`）”单向分层（见 ADR-0013、ADR-0018；
//! Milestone 1 引入用例编排时增设中间 `app` 层）：
//! - [`ingress`]：传输无关的单一协议分发入口、活跃连接注册表边界及跨主子交错帧按 `anchor_seq` 索引合并与慢流有界降级的
//!   [`ingress::IndexedStreamCoalescer`]；
//! - [`domain::trust`]：节点身份、客户端信任账本、唯一准入闸门 [`domain::trust::TrustGate`]，以及通过
//!   `pub(in crate::domain::trust)` 编译期隐私边界唯一签发的能力令牌与连接授权凭证 [`domain::trust::ConnectionGrant`]；
//! - [`domain::session_hub`]：整棵主子会话树共享 `SessionActor` 的不可克隆事件定序器（[`domain::session_hub::SessionEventSequencer`]）、
//!   空闲进程卸载与运行期策略（[`domain::session_hub::SessionResourcePolicy`]）、共享队列与严格权限审批；
//! - [`domain::ops`]：两级有界命令幂等（宿主决定持久级别）、最小操作审计、会话归档与硬删除及一致性备份恢复；
//! - [`ports`]：依赖反转窄端口（由 `auriga-host` 适配注入）：[`ports::control_store`]（`control.db` 端口）、
//!   [`ports::snapshot`]（`transcript.db` 恢复端口）、[`ports::blob`]（临时 `Blob` 租约端口）、
//!   [`ports::harness`]（下行 ACP 驱动端口）与 [`ports::remote_gateway`]（远程纯协议网关热插拔端口）。

pub mod app;
pub mod domain;
pub mod ingress;
#[cfg(test)]
mod m2_tests;
#[cfg(test)]
mod m4_trust_tests;
pub mod ports;
#[cfg(test)]
mod tests;
