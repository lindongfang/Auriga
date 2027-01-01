#![forbid(unsafe_code)]

//! Auriga 后台节点核心库。
//!
//! 内部严格按四层单向依赖组织：
//! - `bootstrap/`：唯一组合根与启动恢复编排器（唯一允许导入内置插件 crate）；
//! - `kernel/`：三阶段共享的横向稳定底座（`store`、`events`、`workspace`、`runtime`、`session`、`approval`）；
//! - `domains/`：纵向业务域（阶段 1 仅建 `direct`，严禁预建阶段 2/3 空壳）；
//! - `gateway/`：节点唯一对外 HTTP/WebSocket 网络边界。

pub mod bootstrap;
pub mod domains;
pub mod gateway;
pub mod kernel;

/// 返回节点版本、协议版本、SPI 版本与目标平台摘要字符串。
pub fn node_identity() -> String {
    format!(
        "auriga-node {} (protocol {}, spi {}, platform {})",
        env!("CARGO_PKG_VERSION"),
        auriga_protocol::PROTOCOL_VERSION,
        auriga_plugin_spi::PLUGIN_SPI_VERSION,
        auriga_platform::TARGET_PLATFORM
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_identity_exposes_protocol_spi_and_platform() {
        let id = node_identity();
        assert!(id.contains("auriga-node 0.1.0"));
        assert!(id.contains("protocol v1"));
        assert!(id.contains("spi 1.0"));
        assert!(id.contains("platform windows"));
    }
}
