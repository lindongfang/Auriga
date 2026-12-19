//! 传输无关的控制面协议分发入口（`ingress`）与单连接下行流缓冲合并边界。
//!
//! 本层汇集进程内桌面通道、本机 Owner 通道与免配证书远程网关（`transport::remote`）转交的已解码协议帧，
//! 校验 [`crate::domain::trust::ConnectionGrant`] 后向核心领域分发请求，并维护活跃连接注册表与
//! 单连接下行 [`coalescer::IndexedStreamCoalescer`]。

pub mod coalescer;
pub mod session;

#[cfg(test)]
pub use coalescer::{CoalesceOutcome, IndexedStreamCoalescer};
pub(crate) use session::open_pre_authenticated_channel;
pub use session::{ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection};
#[cfg(test)]
pub use session::{
    HANDSHAKE_TIMEOUT, MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN, MAX_IN_FLIGHT_COMMANDS_PER_CONN,
};
