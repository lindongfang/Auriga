#![forbid(unsafe_code)]

//! Auriga 后台节点核心库。
//!
//! 阶段 1 仅包含 4 个核心内部模块：`gateway`、`session`、`store`、`workspace`。
//! 不提前创建阶段 2（`collaboration`）与阶段 3（`workflow`）空壳模块。

pub mod gateway;
pub mod session;
pub mod store;
pub mod workspace;

/// 返回节点版本与协议版本摘要字符串。
pub fn node_identity() -> String {
    format!(
        "auriga-node {} (protocol {}, platform {})",
        env!("CARGO_PKG_VERSION"),
        auriga_protocol::PROTOCOL_VERSION,
        auriga_platform::TARGET_PLATFORM
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_identity_exposes_protocol_and_platform() {
        let id = node_identity();
        assert!(id.contains("auriga-node 0.1.0"));
        assert!(id.contains("protocol v1"));
        assert!(id.contains("platform windows"));
    }
}
