//! 无条件编译的共享 `Blob` 安全读取与魔数内容探测模块。
//!
//! 桌面同用户只读访问本机附件，
//! 统一复用：
//! - `is_valid_blob_id` 两级分片寻址与防路径穿越校验；
//! - `auriga_platform::open_readonly_share_delete` 并发删后读完语义；
//! - 基于文件魔数与合法 UTF-8 前缀的 `Content-Type` 安全降级（绝不盲信 SVG/HTML/XML）；
//! - HTTP 单区间 `Range` 解析与 `2 MiB` 单次响应硬上限控制。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use auriga_platform::open_readonly_share_delete;
use auriga_protocol::sideband::is_valid_blob_id;

/// 单次下行响应硬上限（`2 MiB`）。
pub const MAX_BLOB_RESPONSE_BYTES: u64 = auriga_protocol::sideband::MAX_BLOB_RESPONSE_BYTES as u64;

/// 共享 `Blob` 区间读取结果（与传输协议解耦）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BlobReadOutcome {
    /// 读取成功（`200 OK` 或 `206 Partial Content`）。
    Found {
        /// `200` 或 `206`。
        status: u16,
        /// 经魔数探测与安全降级后的 MIME 类型。
        content_type: String,
        /// 仅 `206` 时携带的 `bytes <start>-<end>/<total>`。
        content_range: Option<String>,
        /// 响应正文字节。
        body: Vec<u8>,
    },
    /// 非法 `blob_id`（路径穿越或格式错误）。
    InvalidId,
    /// `Blob` 文件不存在。
    NotFound,
    /// `Range` 请求无法满足（含总长度与探测类型用于回送 `416`）。
    RangeNotSatisfiable {
        /// 文件总字节数。
        len: u64,
        /// 探测后的安全 MIME 类型。
        content_type: String,
    },
    /// 未带 `Range` 且文件体积超过 [`MAX_BLOB_RESPONSE_BYTES`]。
    PayloadTooLarge {
        /// 探测后的安全 MIME 类型。
        content_type: String,
    },
}

/// 从 `blobs_dir` 读取指定 `blob_id` 的完整内容或单字节区间。
///
/// # Errors
///
/// 底层文件元数据查询或读取遇到非 `NotFound` I/O 异常时返回 [`io::Error`]。
pub fn read_blob_range_from_dir(
    blobs_dir: &Path,
    raw_blob_id: &str,
    range: Option<&str>,
) -> io::Result<BlobReadOutcome> {
    if !is_valid_blob_id(raw_blob_id) {
        return Ok(BlobReadOutcome::InvalidId);
    }
    // 严禁经外部下行端点（auriga-blob:// 与远程 /blobs）读取内部 Zstd 压缩正文外置帧。
    if raw_blob_id.starts_with("tz-") {
        return Ok(BlobReadOutcome::NotFound);
    }

    let target_path = blobs_dir.join(&raw_blob_id[..2]).join(raw_blob_id);
    let mut file = match open_readonly_share_delete(&target_path) {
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

#[cfg(test)]
mod tests {
    use auriga_node::test_support::blob_read as server;
    #[test]
    fn local_and_remote_reads_agree_on_ranges_and_active_content() {
        assert_eq!(
            super::MAX_BLOB_RESPONSE_BYTES,
            server::MAX_BLOB_RESPONSE_BYTES
        );
        for raw in [
            "bytes=0-7",
            "bytes=-3",
            "bytes=7-",
            "bytes=0-1,3-5",
            "bytes=9-2",
            "bytes=0-9999999",
        ] {
            for len in [0, 8, 10_000_000] {
                assert_eq!(
                    super::parse_byte_range(raw, len),
                    server::parse_byte_range(raw, len)
                );
            }
        }
        compare_file_reads();
        compare_content_types();
    }

    fn compare_file_reads() {
        use super::BlobReadOutcome as D;
        use server::BlobReadOutcome as N;
        use std::fs;
        let root = std::env::temp_dir().join(format!(
            "auriga-read-{:x}",
            auriga_platform::random::generate_host_boot_id().expect("id")
        ));
        let id = "entry-blob-00001";
        let path = root.join("en").join(id);
        assert!(matches!(
            super::read_blob_range_from_dir(&root, "../bad", None),
            Ok(D::InvalidId)
        ));
        assert!(matches!(
            server::read_blob_range_from_dir(&root, "../bad", None),
            Ok(N::InvalidId)
        ));
        assert!(!root.exists());
        fs::create_dir(&root).expect("root");
        fs::create_dir(root.join("en")).expect("shard");
        let read = |range| {
            (
                super::read_blob_range_from_dir(&root, id, range).expect("desktop"),
                server::read_blob_range_from_dir(&root, id, range).expect("node"),
            )
        };
        fs::write(&path, b"").expect("empty");
        assert!(matches!(
            read(Some("bytes=0-")),
            (
                D::RangeNotSatisfiable { len: 0, .. },
                N::RangeNotSatisfiable { len: 0, .. }
            )
        ));
        fs::write(&path, b"abcdefgh").expect("fixture");
        for (range, expected) in [("bytes=-3", b"fgh".as_slice()), ("bytes=7-", b"h")] {
            let (
                D::Found {
                    status: 206,
                    body: d,
                    content_range: dr,
                    ..
                },
                N::Found {
                    status: 206,
                    body: n,
                    content_range: nr,
                    ..
                },
            ) = read(Some(range))
            else {
                panic!("expected partial")
            };
            assert_eq!(d, expected);
            assert_eq!(n, expected);
            assert_eq!(dr, nr);
        }
        for bad in ["bytes=9-2", "bytes=0-1,3-5", "bytes=8-"] {
            assert!(matches!(
                read(Some(bad)),
                (
                    D::RangeNotSatisfiable { len: 8, .. },
                    N::RangeNotSatisfiable { len: 8, .. }
                )
            ));
        }
        let large = vec![b'a'; 2_097_153];
        fs::write(&path, &large).expect("oversize");
        assert!(matches!(
            read(None),
            (D::PayloadTooLarge { .. }, N::PayloadTooLarge { .. })
        ));
        let (
            D::Found {
                status: 206,
                body: d,
                content_range: dr,
                ..
            },
            N::Found {
                status: 206,
                body: n,
                content_range: nr,
                ..
            },
        ) = read(Some("bytes=0-9999999"))
        else {
            panic!("limit")
        };
        assert_eq!(dr.as_deref(), Some("bytes 0-2097151/2097153"));
        assert_eq!(dr, nr);
        assert!(d == large[..2_097_152] && n == d);
        assert_eq!(fs::read(&path).expect("unchanged"), large);
        fs::remove_dir_all(root).expect("fixture cleanup");
    }

    fn compare_content_types() {
        for (sample, expected) in [
            (b"<svg>".as_slice(), "text/plain; charset=utf-8"),
            (b"<html>", "text/plain; charset=utf-8"),
            (b"\x89PNG\r\n\x1a\n", "image/png"),
            (b"\0\xff", "application/octet-stream"),
        ] {
            assert_eq!(super::sniff_safe_content_type_bytes(sample), expected);
            assert_eq!(server::sniff_safe_content_type_bytes(sample), expected);
        }
    }
}
