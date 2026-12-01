//! Auriga 跨平台原生宿主、双模本机接入与免配证书远程网关装配边界。
//!
//! 统一承载三平台单一节点运行时的宿主形态、桌面端双模接入（进程内或本机通道退避附着）、
//! 强制 `Origin` 核验的 `auriga-blob` 旁路响应契约以及窄后端远程网关装配：
//! - **桌面托盘宿主模式（[`HostRunMode::DesktopTray`]）**：非阻塞 `try_lock_exclusive` 抢锁成功后暴露本机 Owner 通道并驻留托盘，关窗 `destroy()` 释放 `WebView` 渲染资源；
//! - **无头守护模式（[`HostRunMode::HeadlessDaemon`]）**：`auri daemon start` 纯命令行宿主，获取同一目录锁并暴露一致的本机 Owner 通道；
//! - **本机通道附着模式（[`DesktopConnectionBacking::AttachedOwnerPipe`]）**：当后台宿主已持有内核文件锁时，经有界退避窗口接入本机 Owner 通道，`auriga-blob` 走旁路分流避免控制管道队头阻塞；
//! - **免配证书纯协议远程网关（[`RemoteGateway`]）**：注入仅含 `RemoteClientConnector` 与 `RemoteNotifierConnector` 的 [`HostRemoteBackend`]。

use contract::{AccessScope, ClientKind, ContractErrorCategory, HelloFrame, product_version};
use control_plane::gateway::{RemoteClientConnector, RemoteNotifierConnector};
pub use remote_gateway::{
    RemoteBackend, RemoteGateway, RemoteGatewayMode, RemotePeerKind, TlsProvisioningMode,
};

/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 默认节点配置文件名。
pub const DEFAULT_CONFIG_FILE: &str = "auriga.toml";

/// 本机 Owner 通道派生域标签前缀（Windows Named Pipe / macOS & Linux 短路径 UDS）。
pub const LOCAL_IPC_NAMESPACE: &str = "auriga/local-ipc/v3";

/// 桌面端 `auriga-blob` 自定义协议响应强制附带的安全响应头集合（配合主窗口 `Origin` 精确核验）。
pub const BLOB_RESPONSE_SECURITY_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Cross-Origin-Resource-Policy", "same-site"),
];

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
    /// 本进程非阻塞抢锁成功，通过进程内双工通道直接接入本进程控制面（授予 `AccessScope::LocalOwner`）。
    InProcessHost,
    /// 内核文件锁已被当前用户后台宿主持有，经有界退避窗口连接本机 Owner 通道附着接入（同样授予 `AccessScope::LocalOwner`）。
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

/// 宿主向 `remote-gateway` 注入的受限窄后端适配器（内部零 `LocalOwnerConnector`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HostRemoteBackend {
    client_connector: RemoteClientConnector,
    notifier_connector: RemoteNotifierConnector,
}

impl HostRemoteBackend {
    /// 构造仅承载 `RemoteClient` 与 `RemoteNotifier` 受理器的受限远程后端。
    #[must_use]
    pub const fn new() -> Self {
        Self {
            client_connector: RemoteClientConnector::new(),
            notifier_connector: RemoteNotifierConnector::new(),
        }
    }

    /// 返回远程协同客户端连接器。
    #[must_use]
    pub const fn client_connector(self) -> RemoteClientConnector {
        self.client_connector
    }

    /// 返回外部推送中继受限连接器。
    #[must_use]
    pub const fn notifier_connector(self) -> RemoteNotifierConnector {
        self.notifier_connector
    }
}

impl RemoteBackend for HostRemoteBackend {
    fn classify_remote_hello(
        &self,
        hello: &HelloFrame,
    ) -> Result<RemotePeerKind, ContractErrorCategory> {
        hello.validate_version()?;
        match hello.client_kind {
            ClientKind::ExternalClient => Ok(RemotePeerKind::Client),
            ClientKind::NotifierRelay => Ok(RemotePeerKind::Notifier),
            ClientKind::DesktopWorkbench | ClientKind::LocalCli => {
                Err(ContractErrorCategory::Unauthorized)
            }
        }
    }
}

/// 装配受限远程协议网关（初始处于纯本机关闭状态，不绑定外部端口）。
#[must_use]
pub const fn assemble_remote_gateway() -> RemoteGateway<HostRemoteBackend> {
    RemoteGateway::new(HostRemoteBackend::new())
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
    fn cli_metadata_blob_headers_and_gateway_assembly_preserve_boundaries() {
        assert_eq!(CLI_NAME, "auri");
        assert_eq!(DEFAULT_CONFIG_FILE, "auriga.toml");
        assert!(format_cli_version().starts_with("auri "));
        assert!(
            BLOB_RESPONSE_SECURITY_HEADERS
                .iter()
                .any(|&(k, v)| k == "X-Content-Type-Options" && v == "nosniff")
        );

        assert_eq!(
            DesktopConnectionBacking::InProcessHost.granted_scope(),
            AccessScope::LocalOwner
        );
        assert_eq!(
            DesktopConnectionBacking::AttachedOwnerPipe.granted_scope(),
            AccessScope::LocalOwner
        );

        let remote_gw = assemble_remote_gateway();
        assert_eq!(remote_gw.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(
            remote_gw
                .backend()
                .classify_remote_hello(&HelloFrame::current(ClientKind::ExternalClient)),
            Ok(RemotePeerKind::Client)
        );
        assert_eq!(
            remote_gw
                .backend()
                .classify_remote_hello(&HelloFrame::current(ClientKind::DesktopWorkbench)),
            Err(ContractErrorCategory::Unauthorized)
        );
    }
}
