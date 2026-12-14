//! 控制面依赖反转窄端口层（只定义抽象 Trait 与纯值对象，严禁引用 [`crate::domain`] 或 [`crate::ingress`]）。

pub mod blob;
pub mod browser;
pub mod control_store;
pub mod extensions;
pub mod harness;
mod receipt;
pub mod remote_gateway;
pub mod snapshot;
pub mod workspace;
pub mod worktree;
