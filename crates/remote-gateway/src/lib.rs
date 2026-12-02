//! Auriga 免配证书热插拔纯协议远程网关边界（Direct TLS + WSS + 设备 JWS 鉴权 `/blobs`）。
//!
//! 本 Crate 仅承载面向外部独立原生客户端（如移动端 App）与外部推送中继的纯协议网络传输壳，
//! **不托管任何前端网页静态资源**：
//! - 默认采用节点身份自动生成自签名 TLS 凭证（配对码内嵌 SPKI SHA-256 指纹供对端执行公钥固定），亦支持自定义证书；
//! - 由自身定义窄后端端口 [`RemoteBackend`]，由顶层 `host` 绑定控制面信任闸门实现。
//!
//! # 准入原则
//!
//! 远程连接的权限范围**只能**来自宿主信任账本中的配对登记：网关把首帧 [`HelloFrame`] 与设备签名断言
//! [`DeviceAssertion`] 原样交给后端核验，`Hello` 自报的客户端形态仅用于交叉校验。
//! 后端返回的会话句柄对网关不透明（关联类型 [`RemoteBackend::Session`]），控制面授权不会穿透到本 Crate。
//!
//! # 编译期物理隔离保证
//!
//! - **Cargo 依赖图隔离**：本 Crate 在依赖层级上**仅依赖纯契约包 `auriga-contract`**，
//!   完全不依赖 `auriga-control-plane`、`auriga-host`、`auriga-platform`、`auriga-harness-driver` 或 `auriga-transcript`
//!   （由 `crates/host/tests/workspace_dependency_rules.rs` 基于 `cargo metadata` 校验传递闭包），从依赖图根源杜绝触碰本机 Owner 令牌或数据库句柄。
//! - **闭合远程范围映射**：[`RemotePeerRole`] 在类型结构上仅可映射为 [`AccessScope::RemoteClient`]
//!   或 [`AccessScope::RemoteNotifier`]，不存在映射为 `LocalOwner` 的分支。

use auriga_contract::{
    AccessScope, BLOB_HTTP_PREFIX, ContractErrorCategory, DeviceAssertion, HelloFrame,
};

pub use auriga_contract::RemotePeerRole;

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

/// 经宿主信任闸门准入的远程对端：账本登记的角色与对网关不透明的会话句柄。
#[derive(Debug)]
pub struct AdmittedRemotePeer<S> {
    role: RemotePeerRole,
    session: S,
}

impl<S> AdmittedRemotePeer<S> {
    /// 由后端在信任账本核验成功后构造（`role` 必须取自配对登记，严禁为 `Unknown`）。
    ///
    /// # Errors
    ///
    /// 当 `role` 为 [`RemotePeerRole::Unknown`] 时按安全失败关闭原则返回 [`ContractErrorCategory::Unauthorized`]。
    pub fn try_new(role: RemotePeerRole, session: S) -> Result<Self, ContractErrorCategory> {
        if role.granted_scope().is_none() || role.expected_client_kind().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(Self { role, session })
    }

    /// 返回账本登记的远程对端角色。
    #[must_use]
    pub const fn role(&self) -> RemotePeerRole {
        self.role
    }

    /// 返回该对端被授予的权限范围（`Unknown` 角色返回 `None`，恒不可能是 `LocalOwner`）。
    #[must_use]
    pub const fn granted_scope(&self) -> Option<AccessScope> {
        self.role.granted_scope()
    }

    /// 取出宿主会话句柄，交由传输层绑定到共享通信入口。
    #[must_use]
    pub fn into_session(self) -> S {
        self.session
    }
}

/// 由远程网关自身定义、由顶层宿主 `auriga-host` 绑定控制面信任闸门实现的窄后端端口。
///
/// 端口保持在传输层：只负责准入，之后的命令、订阅与流全部经会话句柄交给 `auriga_control_plane::ingress`
/// 统一处理，不在本端口逐个镜像业务指令。
pub trait RemoteBackend: Send + Sync {
    /// 宿主为已准入远程连接保存的不透明会话句柄（内部持有控制面授权，网关不可见）。
    type Session: Send;

    /// 将远程连接首帧 `Hello` 与设备签名断言原样交由宿主信任闸门核验。
    ///
    /// # Errors
    ///
    /// - 协议主版本不匹配时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 设备未配对、已撤销、签名无效或自报形态与登记角色不符时返回 [`ContractErrorCategory::Unauthorized`]。
    fn authenticate(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
    ) -> Result<AdmittedRemotePeer<Self::Session>, ContractErrorCategory>;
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

    /// 受理一条远程连接：先在网关侧拦截不兼容版本与本机专属形态，再交由后端核验，
    /// 最后纵深复核后端返回的账本角色与 `Hello` 自报形态一致。
    ///
    /// # Errors
    ///
    /// - 协议主版本不匹配时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 自报本机专属形态、后端拒绝或角色与自报形态不一致时返回 [`ContractErrorCategory::Unauthorized`]。
    pub fn admit(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
    ) -> Result<AdmittedRemotePeer<B::Session>, ContractErrorCategory> {
        hello.validate_version()?;
        // 先显式拒绝未知形态与本机专属形态，杜绝 `Unknown == Unknown` 旁路。
        if !hello.client_kind.is_known_remote() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let admitted = self.backend.authenticate(hello, assertion)?;
        let Some(expected_kind) = admitted.role().expected_client_kind() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        if expected_kind != hello.client_kind {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(admitted)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use auriga_contract::{ClientKind, PROTOCOL_VERSION};

    use super::*;

    /// 测试桩：角色按设备标识查表决定（模拟信任账本），并统计后端被调用次数。
    struct RegistryBackend {
        calls: AtomicUsize,
        lie_about_role: bool,
    }

    impl RemoteBackend for RegistryBackend {
        type Session = String;

        fn authenticate(
            &self,
            _hello: &HelloFrame,
            assertion: &DeviceAssertion,
        ) -> Result<AdmittedRemotePeer<String>, ContractErrorCategory> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let role = match assertion.device_id.as_str() {
                "phone" => RemotePeerRole::Client,
                "relay" => RemotePeerRole::Notifier,
                _ => return Err(ContractErrorCategory::Unauthorized),
            };
            let role = if self.lie_about_role {
                RemotePeerRole::Notifier
            } else {
                role
            };
            AdmittedRemotePeer::try_new(role, assertion.device_id.clone())
        }
    }

    struct UnknownRoleBackend;

    impl RemoteBackend for UnknownRoleBackend {
        type Session = String;

        fn authenticate(
            &self,
            _hello: &HelloFrame,
            assertion: &DeviceAssertion,
        ) -> Result<AdmittedRemotePeer<String>, ContractErrorCategory> {
            AdmittedRemotePeer::try_new(RemotePeerRole::Unknown, assertion.device_id.clone())
        }
    }

    fn assertion(device_id: &str) -> DeviceAssertion {
        DeviceAssertion {
            device_id: device_id.to_owned(),
            compact_jws: "jws".to_owned(),
        }
    }

    #[test]
    fn starts_local_only_and_admits_by_registry_role() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: false,
        });
        assert_eq!(gateway.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(BLOB_ROUTE_PREFIX, "/api/access/v1/blobs");

        let Ok(client) = gateway.admit(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &assertion("phone"),
        ) else {
            unreachable!("已登记客户端必须获准");
        };
        assert_eq!(client.granted_scope(), Some(AccessScope::RemoteClient));
        assert_eq!(client.into_session(), "phone");

        let Ok(relay) = gateway.admit(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &assertion("relay"),
        ) else {
            unreachable!("已登记中继必须获准");
        };
        assert_eq!(relay.role(), RemotePeerRole::Notifier);
        assert_eq!(relay.granted_scope(), Some(AccessScope::RemoteNotifier));

        // 中继自报为协同客户端：账本角色与自报形态不符，拒绝。
        assert_eq!(
            gateway
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("relay"),
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    #[test]
    fn rejects_local_only_kinds_and_incompatible_versions_before_backend() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: false,
        });
        for kind in [
            ClientKind::LocalAdminCli,
            ClientKind::LocalWorkbench,
            ClientKind::Unknown,
        ] {
            assert_eq!(
                gateway
                    .admit(&HelloFrame::current(kind), &assertion("phone"))
                    .err(),
                Some(ContractErrorCategory::Unauthorized)
            );
        }
        let mut future = HelloFrame::current(ClientKind::RemoteSessionClient);
        future.protocol_version = PROTOCOL_VERSION + 1;
        assert_eq!(
            gateway.admit(&future, &assertion("phone")).err(),
            Some(ContractErrorCategory::ProtocolIncompatible)
        );
        assert_eq!(gateway.backend().calls.load(Ordering::SeqCst), 0);

        let unknown_role_gw = RemoteGateway::new(UnknownRoleBackend);
        assert_eq!(
            unknown_role_gw
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        assert_eq!(
            unknown_role_gw
                .admit(
                    &HelloFrame::current(ClientKind::Unknown),
                    &assertion("phone"),
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    #[test]
    fn rejects_backend_role_that_contradicts_hello_claim() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: true,
        });
        assert_eq!(
            gateway
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
}
