use auriga_protocol::ContractErrorCategory;

/// 宿主向控制面注入的外部浏览器安全拉起端口。
///
/// 宿主复用 ACP 外部授权白名单复核原文，再由平台检查浏览器调用安全性，
/// 严禁在远程客户端通道、WebView 或任何日志/持久化路径暴露完整授权 URL。
pub trait ExternalBrowserPort: Send + Sync {
    /// 使用本地默认浏览器安全打开已通过控制面权限裁决的外部认证 URL。
    ///
    /// # Errors
    ///
    /// 当 URL 复检失败、当前宿主无可用浏览器环境或拉起系统默认浏览器失败时返回 [`ContractErrorCategory`]。
    fn open_external_url(&self, raw_url: &str) -> Result<(), ContractErrorCategory>;
}

/// 不支持拉起外部默认浏览器的占位端口（默认用于无桌面环境或未注入宿主适配的单元测试）。
#[derive(Debug, Default)]
pub struct UnsupportedExternalBrowserPort;

impl ExternalBrowserPort for UnsupportedExternalBrowserPort {
    fn open_external_url(&self, _raw_url: &str) -> Result<(), ContractErrorCategory> {
        Err(ContractErrorCategory::CapabilityUnsupported)
    }
}
