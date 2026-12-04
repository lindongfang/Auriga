//! 控制面向外操纵免配证书远程网关热插拔启停的依赖反转窄端口。
//!
//! 保持 `auriga-control-plane` 对 `auriga-remote-gateway` 零编译依赖：
//! 真实实现由顶层 `auriga-host` 注入并覆盖 [`RemoteGatewayPort`]。

use std::future::Future;
use std::pin::Pin;

use auriga_contract::{ContractErrorCategory, RemoteTlsProvisioningModeWire};

/// 窄端口异步 Future 别名。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 热开启远程网关时由本机管理端提交的配置参数。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RemoteEnableRequest {
    /// 可选监听地址（`HOST:PORT`，空时使用宿主默认回环或端口）。
    pub listen_addr: Option<String>,
    /// 可选自定义 PEM 证书链文件路径。
    pub tls_cert_pem_path: Option<String>,
    /// 可选自定义 PEM 私钥文件路径。
    pub tls_key_pem_path: Option<String>,
}

/// 远程网关运行态即时快照。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RemoteGatewayStatusSnapshot {
    /// 远程网关当前是否已开启监听。
    pub enabled: bool,
    /// 当前实际监听地址（关闭时为 `None`）。
    pub listen_addr: Option<String>,
    /// 当前生效的 TLS 供应模式（关闭时为 `None`）。
    pub tls_mode: Option<RemoteTlsProvisioningModeWire>,
    /// 当前活跃 TLS 叶证书 SPKI SHA-256 64 位小写十六进制指纹（关闭时为 `None`）。
    pub tls_spki_fingerprint: Option<String>,
    /// 当前活跃远程传输连接数。
    pub active_remote_connections: u32,
}

/// 远程纯协议网关热插拔控制端口（默认占位保持关闭，由 `auriga-host` 注入真实实现）。
pub trait RemoteGatewayPort: Send + Sync {
    /// 查询远程网关当前实时运行快照。
    fn current_status(&self) -> RemoteGatewayStatusSnapshot;

    /// 热开启远程网关并绑定配置端口与 TLS 凭证。
    fn enable(
        &self,
        req: RemoteEnableRequest,
    ) -> BoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>>;

    /// 热关闭远程网关、发送停机通知并排空释放端口。
    fn disable(
        &self,
    ) -> BoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>>;
}

/// 默认未挂载远程网关实现（纯本机测试或关闭形态使用）。
#[derive(Clone, Copy, Debug, Default)]
pub struct DisabledRemoteGatewayPort;

impl RemoteGatewayPort for DisabledRemoteGatewayPort {
    fn current_status(&self) -> RemoteGatewayStatusSnapshot {
        RemoteGatewayStatusSnapshot::default()
    }

    fn enable(
        &self,
        _req: RemoteEnableRequest,
    ) -> BoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>> {
        Box::pin(async {
            Err((
                ContractErrorCategory::CapabilityUnsupported,
                "当前宿主实例未装配远程网关控制器".to_owned(),
            ))
        })
    }

    fn disable(
        &self,
    ) -> BoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>> {
        Box::pin(async { Ok(RemoteGatewayStatusSnapshot::default()) })
    }
}
