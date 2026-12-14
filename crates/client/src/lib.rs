//! 本机和远程控制通道。
pub use auriga_protocol as protocol;
#[cfg(any(feature = "local", feature = "remote"))]
pub mod device_auth;
#[cfg(feature = "local")]
pub mod local;
#[cfg(feature = "remote")]
mod redacted;
#[cfg(feature = "remote")]
pub mod remote;
use protocol::{AccessScope, ClientKind, PROTOCOL_VERSION, WelcomeFrame};

/// 仅成功完成首帧校验后产生。
/// ```compile_fail
/// use auriga_client::Connected;
/// fn forge<T>(transport:T,welcome:auriga_client::protocol::WelcomeFrame)->Connected<T>{
///     Connected {transport,welcome}
/// }
/// ```
pub struct Connected<T> {
    transport: T,
    welcome: WelcomeFrame,
}
impl<T> Connected<T> {
    fn verify(
        transport: T,
        welcome: WelcomeFrame,
        kind: ClientKind,
        node: Option<&str>,
    ) -> Result<Self, String> {
        let expected = match kind {
            ClientKind::LocalAdminCli => AccessScope::LocalAdmin,
            ClientKind::LocalWorkbench => AccessScope::LocalOwner,
            ClientKind::RemoteSessionClient => AccessScope::RemoteClient,
            ClientKind::RemoteNotifierRelay => AccessScope::RemoteNotifier,
            ClientKind::Unknown => return Err("未知客户端类型".into()),
        };
        if welcome.protocol_version != PROTOCOL_VERSION
            || welcome.node_id.is_empty()
            || node.is_some_and(|n| n != welcome.node_id)
        {
            return Err("节点标识或协议主版本不匹配".into());
        }
        if welcome.granted_scope != expected {
            return Err(format!("未授予 {expected:?}"));
        }
        Ok(Self { transport, welcome })
    }
    #[must_use]
    pub fn welcome(&self) -> &WelcomeFrame {
        &self.welcome
    }
    /// 移交给自行管理命令、订阅与重连的桌面事件循环。
    pub fn into_parts(self) -> (T, WelcomeFrame) {
        (self.transport, self.welcome)
    }
}
mod client;
mod state;
pub use client::{Client, Error};
pub use state::{IdentifierBudget, IdentifierUsage};
#[cfg(all(test, feature = "local"))]
mod peer;
#[cfg(all(test, feature = "local"))]
mod tests;

#[cfg(feature = "local")]
pub mod blob_ingress;
#[cfg(feature = "local")]
pub mod keyvault;
#[cfg(feature = "native")]
pub mod logging;
