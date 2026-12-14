//! 无条件编译的共享 `Blob` 安全读取与魔数内容探测模块。
//!
//! 同时服务桌面端 `auriga-blob` 自定义协议与远程网关 `/api/access/v1/blobs/<blob-id>`，
//! 统一复用：
//! - `auriga_transcript_store::blob_file_path` 两级分片寻址与防路径穿越校验；
//! - `auriga_platform::open_readonly_share_delete` 并发删后读完语义；
//! - 基于文件魔数与合法 UTF-8 前缀的 `Content-Type` 安全降级（绝不盲信 SVG/HTML/XML）；
//! - HTTP 单区间 `Range` 解析与 `2 MiB` 单次响应硬上限控制。

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use auriga_platform::fs::open_sharded_file;
use auriga_transcript_store::validate_blob_id;

/// 单次下行响应硬上限（`2 MiB`）。
pub const MAX_BLOB_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

pub use auriga_protocol::sideband::BlobReadOutcome;

/// 从 `blobs_dir` 读取指定 `blob_id` 的完整内容或单字节区间。
///
/// # Errors
///
/// 底层文件元数据查询或读取遇到非 `NotFound` I/O 异常时返回 [`io::Error`]。
pub(crate) fn read_verified_range(
    blobs_dir: &Path,
    raw_blob_id: &str,
    range: Option<&str>,
) -> io::Result<BlobReadOutcome> {
    if validate_blob_id(raw_blob_id).is_err() {
        return Ok(BlobReadOutcome::InvalidId);
    }
    // 严禁经外部下行端点（auriga-blob:// 与远程 /blobs）读取内部 Zstd 压缩正文外置帧。
    if raw_blob_id.starts_with("tz-") {
        return Ok(BlobReadOutcome::NotFound);
    }

    let mut file = match open_sharded_file(blobs_dir, &raw_blob_id[..2], raw_blob_id) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(BlobReadOutcome::NotFound);
        }
        Err(err) => return Err(err),
    };

    let len = file.metadata()?.len();
    let content_type = sniff_safe_content_type(&mut file)?;

    let (status, offset, count, content_range) = match range {
        Some(raw_range) => {
            let Some((start, end)) = parse_byte_range(raw_range, len) else {
                return Ok(BlobReadOutcome::RangeNotSatisfiable {
                    len,
                    content_type: content_type.to_owned(),
                });
            };
            (
                206,
                start,
                end - start + 1,
                Some(format!("bytes {start}-{end}/{len}")),
            )
        }
        None if len <= MAX_BLOB_RESPONSE_BYTES => (200, 0, len, None),
        None => {
            return Ok(BlobReadOutcome::PayloadTooLarge {
                content_type: content_type.to_owned(),
            });
        }
    };

    let count_usize = usize::try_from(count).map_err(io::Error::other)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut body = vec![0_u8; count_usize];
    file.read_exact(&mut body)?;

    Ok(BlobReadOutcome::Found {
        status,
        content_type: content_type.to_owned(),
        content_range,
        body,
    })
}

pub use auriga_client::blob_read::{parse_byte_range, sniff_safe_content_type};
#[cfg(feature = "test-support")]
pub use read_test_fixture_range as read_blob_range_from_dir;

/// 仅供既有 MIME 和 Range 夹具使用。
/// # Errors
/// 读取失败时返回 I/O 错误。
#[cfg(feature = "test-support")]
pub fn read_test_fixture_range(
    dir: &Path,
    id: &str,
    range: Option<&str>,
) -> io::Result<BlobReadOutcome> {
    read_verified_range(dir, id, range)
}
