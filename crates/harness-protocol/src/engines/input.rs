//! 两轨共有的文本块和请求字节计数。只遍历序列化字节，不向连接申请编号。

use crate::error::DriverError;
use crate::transport::framing::MAX_FRAME_BYTES;
use serde_json::{Value, json, value::RawValue};
use std::io::{self, Write};

/// 两轨均接受的用户原文块。
///
/// # Errors
/// 内容无法序列化时返回协议错误。
pub fn text(text: &str) -> Result<Box<RawValue>, DriverError> {
    block(&json!({"type": "text", "text": text}))
}

pub(super) fn block(value: &Value) -> Result<Box<RawValue>, DriverError> {
    serde_json::value::to_raw_value(value).map_err(|_| DriverError::InvalidPayload {
        context: "输入块序列化失败",
    })
}

struct ByteCount(usize);

impl Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn frame_len(
    request: &impl serde::Serialize,
    budget: usize,
) -> Result<usize, DriverError> {
    let mut count = ByteCount(0);
    serde_json::to_writer(&mut count, request).map_err(|_| DriverError::InvalidPayload {
        context: "输入请求序列化失败",
    })?;
    let limit = budget.min(MAX_FRAME_BYTES);
    if count.0 > limit {
        return Err(DriverError::LineTooLarge { limit });
    }
    Ok(count.0)
}
