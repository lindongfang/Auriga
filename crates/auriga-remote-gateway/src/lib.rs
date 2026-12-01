//! Auriga 热插拔同源远程 Web 网关边界（Direct TLS + WSS）。
//!
//! 本 Crate 只承载远程伴侣端（`@auriga/remote-companion`）的网络传输壳：内嵌静态资源的 HTTPS 服务、
//! 转发至统一共享通信入口的 WSS 通道，以及受鉴权的大载荷旁路读取路径（[`BLOB_ROUTE_PREFIX`]）。
//!
//! # 编译期物理隔离保证
//!
//! - **Cargo 依赖图隔离**：本 Crate 在依赖层级上**仅依赖纯契约包 `auriga-contract`**，
//!   完全不依赖 `auriga-control-plane`、`auriga-host`、`auriga-harness-driver` 或 `auriga-transcript`
//!   （由 `tests/owner_isolation.rs` 强制守护）。因此在编译器层面，本 Crate 根本无法访问任何本机 Owner
//!   令牌、控制面内部状态或数据库句柄。
//! - **固定远程受限范围**：网关对外建立的连接在协议语义上固定为 [`AccessScope::RemoteClient`] 与
//!   [`CoalescePolicy::AdaptiveBackpressure`]，由顶层宿主 `auriga-host` 将受限远程连接通道注入本网关。

use auriga_contract::{AccessScope, BLOB_HTTP_PREFIX, CoalescePolicy};

/// 远程同源 Web 端大载荷旁路读取路由前缀（与契约常量保持一致）。
pub const BLOB_ROUTE_PREFIX: &str = BLOB_HTTP_PREFIX;

/// 远程同源 Web 网关（HTTPS / WSS）的热插拔运行状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteGatewayMode {
    /// 纯本机模式（不绑定外部网络端口，免配 TLS 证书即可开箱使用本机桌面端与 CLI）。
    LocalOnlyDisabled,
    /// 已加载受信任 TLS 证书并监听指定接口（如 Tailscale 地址），对外提供受限远程伴侣端。
    EnabledDirectTls,
}

/// 顶层宿主向远程网关装配的受限通道配置描述符。
///
/// 权限范围固定锁定为 [`AccessScope::RemoteClient`]，帧合并策略固定锁定为
/// [`CoalescePolicy::AdaptiveBackpressure`]，不存在切换为 `LocalOwner` 的构造入口。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoteGatewayEndpoint {
    access_scope: AccessScope,
    coalesce_policy: CoalescePolicy,
}

impl RemoteGatewayEndpoint {
    /// 构造标准远程同源 Web 协同端点描述符。
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            access_scope: AccessScope::RemoteClient,
            coalesce_policy: CoalescePolicy::AdaptiveBackpressure,
        }
    }

    /// 返回该端点固定授予的连接权限范围（恒为 [`AccessScope::RemoteClient`]）。
    #[must_use]
    pub const fn access_scope(self) -> AccessScope {
        self.access_scope
    }

    /// 返回该端点固定采用的弱网自适应帧合并策略（恒为 [`CoalescePolicy::AdaptiveBackpressure`]）。
    #[must_use]
    pub const fn coalesce_policy(self) -> CoalescePolicy {
        self.coalesce_policy
    }
}

/// 远程同源 Web 网关骨架。
///
/// 由宿主注入 [`RemoteGatewayEndpoint`] 创建；创建后处于 [`RemoteGatewayMode::LocalOnlyDisabled`]，
/// 不绑定任何端口。监听、证书加载与优雅排空随 Milestone 2 落地。
#[derive(Debug)]
pub struct RemoteGateway {
    endpoint: RemoteGatewayEndpoint,
    mode: RemoteGatewayMode,
}

impl RemoteGateway {
    /// 以宿主注入的受限远程端点创建网关（初始为纯本机关闭状态）。
    #[must_use]
    pub const fn new(endpoint: RemoteGatewayEndpoint) -> Self {
        Self {
            endpoint,
            mode: RemoteGatewayMode::LocalOnlyDisabled,
        }
    }

    /// 返回当前热插拔运行状态。
    #[must_use]
    pub const fn mode(&self) -> RemoteGatewayMode {
        self.mode
    }

    /// 返回网关连接固定授予的权限范围。
    #[must_use]
    pub const fn access_scope(&self) -> AccessScope {
        self.endpoint.access_scope()
    }

    /// 返回网关连接采用的增量帧合并策略。
    #[must_use]
    pub const fn coalesce_policy(&self) -> CoalescePolicy {
        self.endpoint.coalesce_policy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_local_only_and_locks_remote_client_scope() {
        let gateway = RemoteGateway::new(RemoteGatewayEndpoint::standard());
        assert_eq!(gateway.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(gateway.access_scope(), AccessScope::RemoteClient);
        assert_eq!(
            gateway.coalesce_policy(),
            CoalescePolicy::AdaptiveBackpressure
        );
        assert_eq!(BLOB_ROUTE_PREFIX, "/api/access/v1/blobs");
    }
}
