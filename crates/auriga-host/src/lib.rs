//! Auriga 原生宿主、统一本机接入与远程网关装配边界。
//!
//! 统一承载单一节点运行时的宿主形态、桌面端双模接入（进程内或管道附着）以及远程网关装配：
//! - **桌面托盘宿主模式（[`HostRunMode::DesktopTray`]）**：本机尚无运行中宿主时获取数据目录独占锁，
//!   系统托盘常驻，关窗 `destroy()` 销毁 `WebView2` 渲染子进程，同时暴露本机 Owner Named Pipe；
//! - **无头守护模式（[`HostRunMode::HeadlessDaemon`]）**：`auri daemon start` 纯命令行宿主，获取同一数据目录独占锁并暴露相同的本机 Owner Named Pipe；
//! - **桌面无冲突附着机制（[`DesktopConnectionBacking::AttachedOwnerPipe`]）**：当后台无头宿主已在运行并持有目录锁时，
//!   桌面应用不再报错冲突退出，而是经本机 Owner Named Pipe（`AccessScope::LocalOwner`）接入同一共享通信入口，消除桌面端与后台守护进程并存冲突；
//! - **热插拔同源 Web 网关（[`RemoteGatewayMode`]）**：由编译期依赖图物理隔离的独立 Crate `auriga-remote-gateway` 实现，
//!   宿主仅注入固定 `AccessScope::RemoteClient` 的远程受限端点。

use auriga_contract::{AccessScope, product_version};
use auriga_control_plane::gateway::RemoteClientConnector;
pub use auriga_remote_gateway::{RemoteGateway, RemoteGatewayEndpoint, RemoteGatewayMode};

/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 默认节点配置文件名。
pub const DEFAULT_CONFIG_FILE: &str = "auriga.toml";

/// 本机 Owner 命名管道派生域标签前缀。
pub const LOCAL_PIPE_NAMESPACE: &str = "auriga/local-ipc/v3";

/// 持有数据目录独占锁的原生宿主运行形态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRunMode {
    /// Tauri v2 桌面托盘常驻 + 按需生灭 `WebView` 窗口形态。
    DesktopTray,
    /// `auri daemon start` 纯命令行无头运行形态。
    HeadlessDaemon,
}

/// 桌面工作台启动时接入统一共享通信入口的底层承载方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DesktopConnectionBacking {
    /// 本进程成功取得数据目录独占锁，通过进程内 IPC 直接接入本进程控制面（授予 `AccessScope::LocalOwner`）。
    InProcessHost,
    /// 检测到当前用户的后台宿主已持有目录锁且本机 Owner Named Pipe 可达，作为本机客户端经命名管道附着接入（同样授予 `AccessScope::LocalOwner`）。
    AttachedOwnerPipe,
}

impl DesktopConnectionBacking {
    /// 无论进程内承载还是附着已有后台宿主，桌面端连接均走统一通信入口并获得 [`AccessScope::LocalOwner`] 权限范围。
    #[must_use]
    pub const fn granted_scope(self) -> AccessScope {
        match self {
            Self::InProcessHost | Self::AttachedOwnerPipe => AccessScope::LocalOwner,
        }
    }
}

/// 装配受限远程网关与控制面远程连接受理器（初始处于纯本机关闭状态）。
#[must_use]
pub const fn assemble_remote_gateway() -> (RemoteClientConnector, RemoteGateway) {
    (
        RemoteClientConnector::new(),
        RemoteGateway::new(RemoteGatewayEndpoint::standard()),
    )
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
    fn cli_metadata_and_gateway_assembly_preserve_scope_boundaries() {
        assert_eq!(CLI_NAME, "auri");
        assert_eq!(DEFAULT_CONFIG_FILE, "auriga.toml");
        assert!(format_cli_version().starts_with("auri "));

        assert_eq!(
            DesktopConnectionBacking::InProcessHost.granted_scope(),
            AccessScope::LocalOwner
        );
        assert_eq!(
            DesktopConnectionBacking::AttachedOwnerPipe.granted_scope(),
            AccessScope::LocalOwner
        );

        let (_connector, remote_gw) = assemble_remote_gateway();
        assert_eq!(remote_gw.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(remote_gw.access_scope(), AccessScope::RemoteClient);
    }
}
