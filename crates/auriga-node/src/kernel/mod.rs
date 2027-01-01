//! 三阶段共享的横向稳定内核底座。
//!
//! 边界纪律：严禁依赖 `crate::domains`、`crate::gateway`、`crate::bootstrap` 或 HTTP 框架。

pub mod approval;
pub mod events;
pub mod runtime;
pub mod session;
pub mod store;
pub mod workspace;
