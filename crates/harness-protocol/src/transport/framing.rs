//! 严格 LF (`\n`) 字节帧读取器与分配前硬上限守卫。
//!
//! 本模块仅按字节 `b'\n'` 切分输入流（仅剥离紧邻 `\n` 前的单个 `b'\r'`），严禁将 JSON 字符串内
//! 合法的 Unicode 行分隔符（`U+2028` / `U+2029`）当作换行符，并在向行缓冲区分配拷贝之前
//! 强制实施单行字节硬上限（默认 `4 MiB`）以防止内存溢出。

use std::io::Read;

use tokio_util::sync::CancellationToken;

use crate::error::DriverError;

/// 下行 JSONL 单行报文最大允许字节数（`4 MiB`，分配前拦截防 OOM）。
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// `stdout` 每次系统读调用块大小（`16 KiB`）。
pub const STDOUT_READ_CHUNK_BYTES: usize = 16 * 1024;

/// 严格按 `b'\n'` 切分的增量 JSONL 字节帧读取器。
pub struct JsonlFrameReader {
    line_buf: Vec<u8>,
    max_frame_bytes: usize,
    allow_blank_lines: bool,
}

impl JsonlFrameReader {
    /// 使用默认 `MAX_FRAME_BYTES` 与指定空行策略创建分帧器。
    #[must_use]
    pub const fn new(allow_blank_lines: bool) -> Self {
        Self::with_limit(MAX_FRAME_BYTES, allow_blank_lines)
    }

    /// 使用显式单帧字节上限与空行策略创建分帧器。
    #[must_use]
    pub const fn with_limit(max_frame_bytes: usize, allow_blank_lines: bool) -> Self {
        Self {
            line_buf: Vec::new(),
            max_frame_bytes,
            allow_blank_lines,
        }
    }

    /// 喂入一段原始字节切片；每完成一整帧立即同步回调 `on_frame`。
    ///
    /// 在把分段拷贝进内部行缓冲之前先校检累计长度是否超过 `max_frame_bytes`。
    ///
    /// # Errors
    ///
    /// 累计长度超过硬上限返回 [`DriverError::LineTooLarge`]；回调拒绝时透传其错误。
    pub fn feed_chunk<F>(&mut self, chunk: &[u8], mut on_frame: F) -> Result<(), DriverError>
    where
        F: FnMut(&[u8]) -> Result<(), DriverError>,
    {
        let mut start = 0_usize;
        for (idx, &byte) in chunk.iter().enumerate() {
            if byte == b'\n' {
                let seg = &chunk[start..idx];
                if self.line_buf.len().saturating_add(seg.len()) > self.max_frame_bytes {
                    self.line_buf.clear();
                    return Err(DriverError::LineTooLarge {
                        limit: self.max_frame_bytes,
                    });
                }
                self.line_buf.extend_from_slice(seg);
                // 仅剥离紧邻 '\n' 前的单个可选 '\r'，保留连续 '\r' 以便由方言校验识别。
                if self.line_buf.last() == Some(&b'\r') {
                    self.line_buf.pop();
                }
                let skip =
                    self.allow_blank_lines && self.line_buf.iter().all(u8::is_ascii_whitespace);
                if !skip {
                    on_frame(&self.line_buf)?;
                }
                self.line_buf.clear();
                start = idx + 1;
            }
        }

        if start < chunk.len() {
            let tail = &chunk[start..];
            if self.line_buf.len().saturating_add(tail.len()) > self.max_frame_bytes {
                self.line_buf.clear();
                return Err(DriverError::LineTooLarge {
                    limit: self.max_frame_bytes,
                });
            }
            self.line_buf.extend_from_slice(tail);
        }
        Ok(())
    }

    /// 在输入流 EOF 且未取消时校验是否存在半截未换行残余帧。
    ///
    /// # Errors
    ///
    /// 存在非空未闭合尾行时返回 [`DriverError::InvalidPayload`]。
    pub fn finish(&mut self) -> Result<(), DriverError> {
        if !self.line_buf.is_empty() {
            self.line_buf.clear();
            return Err(DriverError::InvalidPayload {
                context: "标准输出在 JSONL 行报文中途关闭",
            });
        }
        Ok(())
    }
}

/// 阻塞循环读取字节流（显式单帧字节上限）直至 EOF、取消或出错，逐帧回调 `on_frame`。
///
/// # Errors
///
/// 出现半截 EOF、超限帧或 `on_frame` 致命错误时返回 [`DriverError`]。
pub fn read_jsonl_stream_with_limit<R: Read, F>(
    reader: &mut R,
    cancel: &CancellationToken,
    max_frame_bytes: usize,
    allow_blank_lines: bool,
    mut on_frame: F,
) -> Result<(), DriverError>
where
    F: FnMut(&[u8]) -> Result<(), DriverError>,
{
    let mut chunk = [0_u8; STDOUT_READ_CHUNK_BYTES];
    let limit = max_frame_bytes.clamp(1, MAX_FRAME_BYTES);
    let mut framer = JsonlFrameReader::with_limit(limit, allow_blank_lines);

    loop {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let n = match reader.read(&mut chunk) {
            Ok(0) => {
                if !cancel.is_cancelled() {
                    framer.finish()?;
                }
                return Ok(());
            }
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Ok(()),
        };
        framer.feed_chunk(&chunk[..n], &mut on_frame)?;
    }
}

/// 阻塞循环读取字节流直至 EOF、取消或出错，逐帧回调 `on_frame`。
///
/// # Errors
///
/// 出现半截 EOF、超限帧或 `on_frame` 致命错误时返回 [`DriverError`]。
pub fn read_jsonl_stream<R: Read, F>(
    reader: &mut R,
    cancel: &CancellationToken,
    allow_blank_lines: bool,
    on_frame: F,
) -> Result<(), DriverError>
where
    F: FnMut(&[u8]) -> Result<(), DriverError>,
{
    read_jsonl_stream_with_limit(reader, cancel, MAX_FRAME_BYTES, allow_blank_lines, on_frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_lf_preserves_unicode_line_separators_and_handles_cr_and_blank_policies() {
        let mut reader = JsonlFrameReader::with_limit(256, false);
        let mut frames = Vec::new();
        // 跨分片包含 U+2028、U+2029，单前导 \r\n，双 \r\r\n，以及空白行。
        let payload = "{\"t\":\"a\u{2028}b\u{2029}c\"}\r\n{\"x\":1}\r\r\n   \n";
        let bytes = payload.as_bytes();
        let mid = 12;
        reader
            .feed_chunk(&bytes[..mid], |f| {
                frames.push(f.to_vec());
                Ok(())
            })
            .expect("chunk 1");
        reader
            .feed_chunk(&bytes[mid..], |f| {
                frames.push(f.to_vec());
                Ok(())
            })
            .expect("chunk 2");
        reader.finish().expect("clean finish");

        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0], "{\"t\":\"a\u{2028}b\u{2029}c\"}".as_bytes());
        assert_eq!(frames[1], b"{\"x\":1}\r");
        assert_eq!(frames[2], b"   ");

        // 开启 allow_blank_lines 时跳过空白与空行。
        let mut tolerant = JsonlFrameReader::with_limit(256, true);
        let mut tolerant_frames = Vec::new();
        tolerant
            .feed_chunk(b"\n   \r\n{\"ok\":true}\n\n", |f| {
                tolerant_frames.push(f.to_vec());
                Ok(())
            })
            .expect("tolerant feed");
        assert_eq!(tolerant_frames, vec![b"{\"ok\":true}".to_vec()]);
    }

    #[test]
    fn rejects_oversized_frame_before_buffering_and_rejects_unterminated_eof() {
        let mut reader = JsonlFrameReader::with_limit(16, false);
        assert!(reader.feed_chunk(b"1234567890", |_| Ok(())).is_ok());
        let err = reader
            .feed_chunk(b"1234567\n", |_| Ok(()))
            .expect_err("must reject >16 bytes before copy");
        assert_eq!(err, DriverError::LineTooLarge { limit: 16 });
        assert!(reader.finish().is_ok());

        let mut half = JsonlFrameReader::with_limit(64, false);
        half.feed_chunk(b"{\"partial\":1", |_| Ok(()))
            .expect("buffer partial");
        assert!(matches!(
            half.finish(),
            Err(DriverError::InvalidPayload { .. })
        ));
    }
}
