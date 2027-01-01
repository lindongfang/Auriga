//! 节点唯一对外网络入口模块骨架。
//!
//! 边界纪律：全节点仅允许本模块依赖 HTTP/WebSocket 框架（如后续引入的 Axum），
//! 严禁在本模块内编写领域状态机或直接操作数据库。

/// 节点静态前端资源托管模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebAssetMode {
    /// 前后端一体部署（默认）：托管或内嵌纯净 Web/PWA 静态资源。
    EmbeddedOrDir,
    /// 纯无头自部署（`--no-web`）：仅提供 HTTP Control API 与 WebSocket 事件流。
    Headless,
}

/// 节点对外网关基础配置骨架。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayConfig {
    /// 默认本地监听地址。
    pub bind_addr: String,
    /// 静态前端资源模式。
    pub web_mode: WebAssetMode,
}

impl GatewayConfig {
    /// 按部署形态构造默认网关配置。
    pub fn for_mode(web_mode: WebAssetMode) -> Self {
        Self {
            bind_addr: "127.0.0.1:8787".to_string(),
            web_mode,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_integrated_and_headless_modes() {
        let integrated = GatewayConfig::for_mode(WebAssetMode::EmbeddedOrDir);
        let headless = GatewayConfig::for_mode(WebAssetMode::Headless);
        assert_eq!(integrated.web_mode, WebAssetMode::EmbeddedOrDir);
        assert_eq!(headless.web_mode, WebAssetMode::Headless);
    }
}
