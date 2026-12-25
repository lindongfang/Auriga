//! ACP 提示词的原生块和完整 JSON-RPC 信封。

use super::protocol::{OutgoingRpcRequest, SessionPromptParams};
use crate::engines::input::{block, frame_len};
use crate::error::DriverError;
use serde_json::{json, value::RawValue};

impl SessionPromptParams {
    pub(super) const METHOD: &'static str = "session/prompt";

    /// 含最大请求编号的完整帧字节数，不含换行符。v1、v2 使用相同请求格式。
    ///
    /// # Errors
    /// 超过调用方预算或协议上限时返回 `LineTooLarge`，不能序列化时返回 `InvalidPayload`。
    pub fn budgeted_frame_len(&self, budget: usize) -> Result<usize, DriverError> {
        frame_len(
            &OutgoingRpcRequest::new(u64::MAX, Self::METHOD, self),
            budget,
        )
    }
}

/// 构造使用标准 Base64 的图片块。
///
/// # Errors
/// 无法序列化时返回协议错误。
pub fn image(mime: &str, base64: &str) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type":"image", "data":base64, "mimeType":mime}))
}

/// 构造带原始 URI 的内嵌文本资源。
///
/// # Errors
/// 无法序列化时返回协议错误。
pub fn text_resource(uri: &str, mime: &str, text: &str) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type":"resource", "resource":{"uri":uri,"mimeType":mime,"text":text}}))
}

/// 构造外部资源引用，文件授权与可访问性由调用者核对。
///
/// # Errors
/// 无法序列化时返回协议错误。
pub fn resource_link(
    uri: &str,
    name: &str,
    mime: &str,
    size: u64,
) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type":"resource_link","uri":uri,"name":name,"mimeType":mime,"size":size}))
}
