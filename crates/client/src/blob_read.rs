//! 无条件编译的共享 `Blob` 安全读取与魔数内容探测模块。
//!
//! 同时服务桌面端 `auriga-blob` 自定义协议与远程网关 `/api/access/v1/blobs/<blob-id>`，
//! 统一复用：
//! - `is_valid_blob_id` 两级分片寻址与防路径穿越校验；
//! - `auriga_platform::open_readonly_share_delete` 并发删后读完语义；
//! - 基于文件魔数与合法 UTF-8 前缀的 `Content-Type` 安全降级（绝不盲信 SVG/HTML/XML）；
//! - HTTP 单区间 `Range` 解析与 `2 MiB` 单次响应硬上限控制。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::sideband::is_valid_blob_id;

/// 单次下行响应硬上限（`2 MiB`）。
pub const MAX_BLOB_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

pub use auriga_protocol::sideband::BlobReadOutcome;

/// 通过已核验进程身份的本机旁路向宿主逐段申请。客户端不打开宿主对象文件。
/// # Errors
/// 连接、限长编解码或读取失败时返回 I/O 错误。
pub fn read_blob_range_from_dir(
    blobs_dir: &Path,
    raw_blob_id: &str,
    range: Option<&str>,
) -> io::Result<BlobReadOutcome> {
    use crate::blob_ingress::{
        DEFAULT_INGRESS_IO_TIMEOUT, MAX_INGRESS_METADATA_BYTES, blob_ingress_endpoint_for_data_dir,
        read_exact_with_timeout,
    };
    use auriga_protocol::{
        ClientKind, HelloFrame,
        sideband::{BlobRangeHeader, BlobRangeQuery},
    };
    use std::io::Write;
    use std::sync::atomic::AtomicBool;
    if !is_valid_blob_id(raw_blob_id) {
        return Ok(BlobReadOutcome::InvalidId);
    }
    if raw_blob_id.starts_with("tz-") {
        return Ok(BlobReadOutcome::NotFound);
    }
    let data_dir = blobs_dir.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let ep =
        blob_ingress_endpoint_for_data_dir(data_dir).map_err(|_| io::ErrorKind::InvalidInput)?;
    let request = BlobRangeQuery {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        blob_id: raw_blob_id.to_owned(),
        range: range.map(str::to_owned),
    };
    let bytes = serde_json::to_vec(&request)?;
    if bytes.len() > MAX_INGRESS_METADATA_BYTES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut stream =
        LocalOwnerStream::connect(&ep).map_err(|_| io::ErrorKind::ConnectionRefused)?;
    stream.write_all(
        &u32::try_from(bytes.len())
            .map_err(io::Error::other)?
            .to_be_bytes(),
    )?;
    stream.write_all(&bytes)?;
    stream.flush()?;
    let stop = AtomicBool::new(false);
    let mut read = |buf: &mut [u8]| {
        read_exact_with_timeout(&mut stream, buf, DEFAULT_INGRESS_IO_TIMEOUT, &stop)
    };
    let mut hdr = [0; 4];
    read(&mut hdr)?;
    let len = usize::try_from(u32::from_be_bytes(hdr)).map_err(io::Error::other)?;
    if !(1..=MAX_INGRESS_METADATA_BYTES).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut raw = vec![0; len];
    read(&mut raw)?;
    let BlobRangeHeader {
        mut outcome,
        byte_len,
    } = serde_json::from_slice(&raw)?;
    if byte_len as u64 > MAX_BLOB_RESPONSE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let BlobReadOutcome::Found { body, .. } = &mut outcome {
        body.resize(byte_len, 0);
        read(body)?;
    }
    Ok(outcome)
}

/// 基于文件开头魔数安全白名单判定响应 `Content-Type`（绝不信任文件名或盲目放行 SVG/HTML/XML）。
///
/// # Errors
///
/// 文件定位或前缀读取失败时返回 [`io::Error`]。
pub fn sniff_safe_content_type(file: &mut File) -> io::Result<&'static str> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0_u8; 4096];
    let n = file.read(&mut head)?;
    Ok(sniff_safe_content_type_bytes(&head[..n]))
}

/// 基于内存字节样本魔数安全白名单判定响应 `Content-Type`（可供本地读取与远端 `auriga-blob` 代理共用）。
#[must_use]
pub fn sniff_safe_content_type_bytes(sample: &[u8]) -> &'static str {
    let sample = &sample[..sample.len().min(4096)];

    if sample.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if sample.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if sample.starts_with(b"GIF87a") || sample.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if sample.len() >= 12 && &sample[0..4] == b"RIFF" && &sample[8..12] == b"WEBP" {
        return "image/webp";
    }

    if is_valid_utf8_prefix(sample) {
        return "text/plain; charset=utf-8";
    }

    "application/octet-stream"
}

/// 判断字节样本是否为合法 UTF-8 文本前缀。
#[must_use]
pub fn is_valid_utf8_prefix(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        // 若恰好在 4 KiB 边界截断了一个多字节 UTF-8 字符，只要有效前缀存在且剩余尾部 <= 3 字节视为 UTF-8 文本。
        Err(err) => err.error_len().is_none() && sample.len() - err.valid_up_to() <= 3,
    }
}

/// 解析 HTTP 单字节范围头 `bytes=...` 并钳制单次最多 [`MAX_BLOB_RESPONSE_BYTES`] 字节。
#[must_use]
pub fn parse_byte_range(raw: &str, len: u64) -> Option<(u64, u64)> {
    let (start_raw, end_raw) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (start, end) = if start_raw.is_empty() {
        let suffix = end_raw.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        (len.saturating_sub(suffix), last)
    } else {
        let start = start_raw.parse::<u64>().ok()?;
        if start > last {
            return None;
        }
        let end = if end_raw.is_empty() {
            last
        } else {
            end_raw.parse::<u64>().ok()?.min(last)
        };
        (start, end)
    };
    if start > end {
        return None;
    }
    Some((
        start,
        end.min(start.saturating_add(MAX_BLOB_RESPONSE_BYTES - 1)),
    ))
}
