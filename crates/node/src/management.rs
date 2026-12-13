//! 仅由管理命令和集成夹具编译。
#[path = "device_cli.rs"]
pub mod device_cli;
#[path = "logging.rs"]
pub mod logging;
#[path = "probe_harness.rs"]
pub mod probe_harness;
#[path = "remote_cli.rs"]
pub mod remote_cli;
use crate::internal::host_paths::HostPaths;
use auriga_platform::{PlatformError, paths::resolve_os_default_dirs};
use auriga_protocol::product_version;
impl HostPaths {
    /// 按当前操作系统的标准用户目录约定解析宿主数据与日志目录。
    ///
    /// - Windows：`%LOCALAPPDATA%\Auriga` 及 `%LOCALAPPDATA%\Auriga\logs`；
    /// - macOS：`~/Library/Application Support/Auriga` 及 `~/Library/Logs/Auriga`；
    /// - Linux：`$XDG_DATA_HOME/auriga`（回退 `~/.local/share/auriga`）及 `$XDG_STATE_HOME/auriga/logs`（回退 `~/.local/state/auriga/logs`）。
    ///
    /// # Errors
    ///
    /// 当当前进程以超级用户或系统服务账户运行、或标准用户目录环境变量缺失时返回错误。
    pub fn resolve_default() -> Result<Self, PlatformError> {
        auriga_platform::paths::ensure_non_root_user()?;
        let (data_dir, log_dir) = resolve_os_default_dirs()?;
        Self::from_data_dir(data_dir, log_dir)
    }
}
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

/// 仅用于管理命令展示。
#[must_use]
pub fn format_fingerprint_grouped(fingerprint_sha256: &str) -> String {
    let clean = fingerprint_sha256.trim();
    let mut out = String::with_capacity(clean.len() + clean.len() / 4);
    for (idx, ch) in clean.chars().enumerate() {
        if idx > 0 && idx % 4 == 0 {
            out.push('-');
        }
        out.push(ch);
    }
    out
}

#[test]
fn grouped_fingerprint_matches_desktop() {
    for raw in [
        "",
        "  aB23c  ",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ] {
        assert_eq!(
            format_fingerprint_grouped(raw),
            auriga_client::device_auth::format_fingerprint_grouped(raw)
        );
    }
}
