//! 仅由管理命令和集成夹具编译。
#[path = "device_cli.rs"]
pub mod device_cli;
#[path = "probe_harness.rs"]
pub mod probe_harness;
#[path = "remote_cli.rs"]
pub mod remote_cli;
use auriga_protocol::product_version;
/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 返回 `auri --version` 标准输出行。
#[must_use]
pub fn format_cli_version() -> String {
    format!("{CLI_NAME} {}", product_version())
}

pub use crate::runtime::{
    LocalAdminRpcError, execute_local_admin_rpc, execute_local_admin_rpc_detailed,
};
