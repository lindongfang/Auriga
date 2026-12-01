//! Auriga 免配证书热插拔纯协议远程网关边界（Direct TLS + WSS + 设备 JWS 鉴权 `/blobs`）。
//!
//! 本 Crate 仅承载面向外部独立原生客户端（如移动端 App）与外部推送中继的纯协议网络传输壳，
//! **不托管任何前端网页静态资源**：
//! - 默认采用节点身份自动生成自签名 TLS 凭证（配对码内嵌 SPKI SHA-256 指纹供对端执行公钥固定），亦支持自定义证书；
//! - 由自身定义窄后端端口 [`RemoteBackend`]，由顶层 `host` 注入受限连接器实现。
//!
//! # 编译期物理隔离保证
//!
//! - **Cargo 依赖图隔离**：本 Crate 在依赖层级上**仅依赖纯契约包 `contract`**，
//!   完全不依赖 `control-plane`、`host`、`platform`、`harness-driver` 或 `transcript`
//!   （由 `tests/owner_isolation.rs` 强制守护），从编译器根源杜绝触碰本机 Owner 令牌或数据库句柄。
//! - **闭合远程范围映射**：[`RemotePeerKind`] 在类型结构上仅可映射为 [`AccessScope::RemoteClient`]
//!   或 [`AccessScope::RemoteNotifier`]，不存在映射为 `LocalOwner` 的分支。

use contract::{AccessScope, BLOB_HTTP_PREFIX, ContractErrorCategory, HelloFrame};

/// 外部原生客户端大载荷旁路读取路由前缀（设备 JWS 请求头鉴权，支持 HTTP `Range`）。
pub const BLOB_ROUTE_PREFIX: &str = BLOB_HTTP_PREFIX;

/// 远程网关开启时的 TLS 证书供应方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsProvisioningMode {
    /// 默认开箱即用模式：节点自动生成自签名 TLS 凭证，对端按配对码内嵌 SPKI 指纹执行公钥固定。
    SelfSignedSpkiPinned,
    /// 可选自定义证书模式：加载用户显式配置的证书链与私钥。
    CustomCertificate,
}

/// 免配证书纯协议远程网关的热插拔运行状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteGatewayMode {
    /// 纯本机模式（默认关闭，不绑定任何外部网络端口）。
    LocalOnlyDisabled,
    /// 已开启远程接入并监听指定地址。
    EnabledDirectTls(TlsProvisioningMode),
}

/// 经远程网关接入的对端角色分类（在类型结构上物理排除 `LocalOwner`）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemotePeerKind {
    /// 外部独立原生协同客户端（授予 [`AccessScope::RemoteClient`]）。
    Client,
    /// 外部只读推送中继服务（授予 [`AccessScope::RemoteNotifier`]）。
    Notifier,
}

impl RemotePeerKind {
    /// 返回该远程对端角色对应的契约权限范围（恒不可能是 `LocalOwner`）。
    #[must_use]
    pub const fn granted_scope(self) -> AccessScope {
        match self {
            Self::Client => AccessScope::RemoteClient,
            Self::Notifier => AccessScope::RemoteNotifier,
        }
    }
}

/// 由远程网关自身定义、由顶层宿主 `host` 绑定受限连接器实现的窄后端端口。
pub trait RemoteBackend: Send + Sync {
    /// 校验远程连接首帧 `Hello` 握手并解析其对应的受限远程对端角色。
    ///
    /// # Errors
    ///
    /// - 协议主版本不匹配时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 声明为本机专属客户端形态（如桌面端或本机 CLI 试图走外部远程端口接入）时返回 [`ContractErrorCategory::Unauthorized`]。
    fn classify_remote_hello(
        &self,
        hello: &HelloFrame,
    ) -> Result<RemotePeerKind, ContractErrorCategory>;
}

/// 免配证书热插拔纯协议远程网关骨架。
#[derive(Debug)]
pub struct RemoteGateway<B: RemoteBackend> {
    backend: B,
    mode: RemoteGatewayMode,
}

impl<B: RemoteBackend> RemoteGateway<B> {
    /// 以宿主注入的窄后端实现创建远程网关（初始处于 [`RemoteGatewayMode::LocalOnlyDisabled`]，不绑定端口）。
    #[must_use]
    pub const fn new(backend: B) -> Self {
        Self {
            backend,
            mode: RemoteGatewayMode::LocalOnlyDisabled,
        }
    }

    /// 返回当前热插拔运行状态。
    #[must_use]
    pub const fn mode(&self) -> RemoteGatewayMode {
        self.mode
    }

    /// 返回注入的窄后端引用。
    #[must_use]
    pub const fn backend(&self) -> &B {
        &self.backend
    }
}

#[cfg(test)]
mod tests {
    use contract::ClientKind;

    use super::*;

    struct StubBackend;

    impl RemoteBackend for StubBackend {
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

    #[test]
    fn starts_local_only_and_restricts_remote_peer_scopes() {
        let gateway = RemoteGateway::new(StubBackend);
        assert_eq!(gateway.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(BLOB_ROUTE_PREFIX, "/api/access/v1/blobs");

        assert_eq!(
            RemotePeerKind::Client.granted_scope(),
            AccessScope::RemoteClient
        );
        assert_eq!(
            RemotePeerKind::Notifier.granted_scope(),
            AccessScope::RemoteNotifier
        );

        let ext_hello = HelloFrame::current(ClientKind::ExternalClient);
        assert_eq!(
            gateway.backend().classify_remote_hello(&ext_hello),
            Ok(RemotePeerKind::Client)
        );

        let notifier_hello = HelloFrame::current(ClientKind::NotifierRelay);
        assert_eq!(
            gateway.backend().classify_remote_hello(&notifier_hello),
            Ok(RemotePeerKind::Notifier)
        );

        let local_cli_over_remote = HelloFrame::current(ClientKind::LocalCli);
        assert_eq!(
            gateway
                .backend()
                .classify_remote_hello(&local_cli_over_remote),
            Err(ContractErrorCategory::Unauthorized)
        );
    }
}
