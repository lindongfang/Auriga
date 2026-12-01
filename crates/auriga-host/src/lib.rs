//! Auriga 原生宿主与多端接入壳层边界。
//!
//! 统一承载单一原生进程内的两类运行形态与两类客户端接入适配器：
//! - **桌面托盘常驻模式（[`HostRunMode::DesktopTray`]）**：系统托盘常驻，按需创建或销毁（`destroy()`）
//!   独立的 `WebView2` 渲染子进程（窗口关闭后零渲染内存占用），并通过 `auriga-blob://` 提供零拷贝大载荷读取；
//! - **无头守护模式（[`HostRunMode::HeadlessDaemon`]）**：面向命令行无桌面场景，通过本机 Owner Named Pipe 受控；
//! - **热插拔同源 Web 网关（[`RemoteGatewayMode`]）**：默认允许本机免 TLS 证书直接启动桌面端，
//!   开启远程访问并校验证书后动态启停 Direct TLS + WSS 服务。

use auriga_contract::product_version;

/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 默认节点配置文件名。
pub const DEFAULT_CONFIG_FILE: &str = "auriga.toml";

/// 本机 Owner 命名管道派生域标签前缀。
pub const LOCAL_PIPE_NAMESPACE: &str = "auriga/local-ipc/v3";

/// 宿主进程运行形态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRunMode {
    /// Tauri v2 桌面托盘常驻 + 按需生灭 `WebView` 窗口形态。
    DesktopTray,
    /// `auri daemon start` 纯命令行无头运行形态。
    HeadlessDaemon,
}

/// 远程同源 Web 网关（HTTPS / WSS）的热插拔运行状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteGatewayMode {
    /// 纯本机模式（不绑定外部网络端口，免配 TLS 证书即可开箱使用本机桌面端与 CLI）。
    LocalOnlyDisabled,
    /// 已加载受信任 TLS 证书并监听指定接口（如 Tailscale 地址），对外提供受限远程伴侣端。
    EnabledDirectTls,
}

/// 返回 `auri --version` 标准输出行。
#[must_use]
pub fn format_cli_version() -> String {
    format!("{CLI_NAME} {}", product_version())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_metadata_matches_auriga_naming() {
        assert_eq!(CLI_NAME, "auri");
        assert_eq!(DEFAULT_CONFIG_FILE, "auriga.toml");
        assert!(format_cli_version().starts_with("auri "));
    }
}
