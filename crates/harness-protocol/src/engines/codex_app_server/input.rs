//! Codex 回合输入和无 `jsonrpc` 字段的原生请求。

use super::protocol::{OutgoingCodexRequest, TurnStartParams, TurnSteerParams};
use crate::engines::input::{block, frame_len};
use crate::error::DriverError;
use serde_json::{json, value::RawValue};

impl TurnStartParams {
    pub(super) const METHOD: &'static str = "turn/start";

    /// 按当前全部字段和最大请求编号计算完整帧字节数，不计换行符。
    ///
    /// # Errors
    /// 超过业务或协议限制时返回 `LineTooLarge`，不能序列化时返回 `InvalidPayload`。
    pub fn budgeted_frame_len(&self, budget: usize) -> Result<usize, DriverError> {
        frame_len(
            &OutgoingCodexRequest {
                id: u64::MAX,
                method: Self::METHOD,
                params: self,
            },
            budget,
        )
    }
}

impl TurnSteerParams {
    pub(super) const METHOD: &'static str = "turn/steer";

    /// 按实际目标回合、全部输入及最大请求编号计算帧字节数，不计换行符。
    ///
    /// # Errors
    /// 超过业务或协议限制时返回 `LineTooLarge`，不能序列化时返回 `InvalidPayload`。
    pub fn budgeted_frame_len(&self, budget: usize) -> Result<usize, DriverError> {
        frame_len(
            &OutgoingCodexRequest {
                id: u64::MAX,
                method: Self::METHOD,
                params: self,
            },
            budget,
        )
    }
}

/// 以标准 Base64 数据构造图片数据 URL。
///
/// # Errors
/// 无法序列化时返回协议错误。
pub fn image(mime: &str, base64: &str) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type":"image", "url":format!("data:{mime};base64,{base64}")}))
}

/// 引用本次交付的本地图片副本。
///
/// # Errors
/// 无法序列化时返回协议错误。
pub fn local_image(path: &str) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type":"localImage", "path":path}))
}
