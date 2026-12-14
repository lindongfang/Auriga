//! 协议中立的 L3 会话共享内核构件（通过组合供各驱动方言复用）。
//!
//! 本层严禁反向依赖具体协议驱动实现（`drivers/*`）。

pub mod approvals;
pub mod attachments;
pub(super) mod config;
pub mod lifecycle;
pub mod probe_cache;
pub mod subagents;
pub mod turn_wait;
pub mod watchdog;
