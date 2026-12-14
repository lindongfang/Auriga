//! 具体端口适配器。装配层通过本模块注入，传输层不可引用。
#[path = "blob_adapter.rs"]
pub mod blob_adapter;
#[path = "control_store.rs"]
pub mod control_store;
#[path = "extensions.rs"]
pub(super) mod extensions;
#[path = "gateway_manager.rs"]
pub(crate) mod gateway_manager;
#[path = "harness_adapter/mod.rs"]
pub mod harness_adapter;
#[path = "keyvault.rs"]
mod keyvault;
#[path = "keyvault_adapter.rs"]
pub mod keyvault_adapter;
#[path = "remote_gateway_adapter.rs"]
pub mod remote_gateway_adapter;
#[path = "snapshot_adapter.rs"]
pub mod snapshot_adapter;
#[path = "storage_ops.rs"]
pub mod storage_ops;
#[path = "workspace_fs.rs"]
pub mod workspace_fs;
#[path = "worktree_adapter.rs"]
pub mod worktree_adapter;
