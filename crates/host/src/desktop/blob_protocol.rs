//! `auriga-blob` 桌面自定义协议安全处理器。
//!
//! - Windows 主窗口 `Origin` 为 `http://tauri.localhost`，Linux / macOS 为 `tauri://localhost`；
//! - 仅放行主窗口（`webview_label == "main"`）+ 单一匹配 `Origin` + `GET` 请求；
//! - 复用 `auriga_transcript::blob_file_path` 做无扩展名两级分片定位与防路径穿越；
//! - 使用 `auriga_platform::open_readonly_share_delete` 支持并发删后读完；
//! - 基于文件魔数与合法 UTF-8 判定 `Content-Type`，将 `<svg>`/`<html>`/`<?xml>` 等主动载荷强制降级为 `text/plain; charset=utf-8`。

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use auriga_platform::open_readonly_share_delete;
use auriga_transcript::blob_file_path;

/// 当前平台 Tauri 主窗口精确 `Origin`。
pub const MAIN_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

/// 单次下行响应硬上限（`2 MiB`）。
pub const MAX_BLOB_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

/// `auriga-blob` 结构化响应对象（便于单元测试与 Tauri 异步协议桥接共用）。
#[derive(Debug, Eq, PartialEq)]
pub struct BlobProtocolResponse {
    /// HTTP 状态码。
    pub status: u16,
    /// 响应头集合。
    pub headers: Vec<(&'static str, String)>,
    /// 响应正文字节。
    pub body: Vec<u8>,
}

/// 处理单个 `auriga-blob` 自定义协议请求并生成完整安全响应。
///
/// # Errors
///
/// 底层文件读取或元数据查询遇到非 `NotFound` I/O 错误时返回 [`io::Error`]。
pub fn handle_blob_request(
    blobs_dir: &Path,
    main_window: bool,
    main_origin: &str,
    method: &str,
    origins: &[&str],
    uri_path: &str,
    range: Option<&str>,
) -> io::Result<BlobProtocolResponse> {
    let base_headers = vec![
        ("Cache-Control", "no-store".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Cross-Origin-Resource-Policy", "same-site".to_owned()),
    ];

    if !method.eq_ignore_ascii_case("GET") {
        return Ok(BlobProtocolResponse {
            status: 405,
            headers: base_headers,
            body: Vec::new(),
        });
    }

    if !main_window || origins.len() != 1 || origins[0] != main_origin {
        return Ok(BlobProtocolResponse {
            status: 403,
            headers: base_headers,
            body: Vec::new(),
        });
    }

    let mut headers = base_headers;
    headers.extend([
        ("Access-Control-Allow-Origin", main_origin.to_owned()),
        ("Vary", "Origin".to_owned()),
        (
            "Access-Control-Expose-Headers",
            "Content-Range, Cache-Control, X-Content-Type-Options, Cross-Origin-Resource-Policy"
                .to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ]);

    let raw_id = uri_path.strip_prefix('/').unwrap_or(uri_path);
    let Ok(target_path) = blob_file_path(blobs_dir, raw_id) else {
        return Ok(BlobProtocolResponse {
            status: 400,
            headers,
            body: Vec::new(),
        });
    };

    let mut file = match open_readonly_share_delete(&target_path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(BlobProtocolResponse {
                status: 404,
                headers,
                body: Vec::new(),
            });
        }
        Err(err) => return Err(err),
    };

    let len = file.metadata()?.len();
    let content_type = sniff_safe_content_type(&mut file)?;
    headers.push(("Content-Type", content_type.to_owned()));

    let (status, offset, count) = match range {
        Some(raw_range) => {
            let Some((start, end)) = parse_byte_range(raw_range, len) else {
                headers.push(("Content-Range", format!("bytes */{len}")));
                return Ok(BlobProtocolResponse {
                    status: 416,
                    headers,
                    body: Vec::new(),
                });
            };
            headers.push(("Content-Range", format!("bytes {start}-{end}/{len}")));
            (206, start, end - start + 1)
        }
        None if len <= MAX_BLOB_RESPONSE_BYTES => (200, 0, len),
        None => {
            return Ok(BlobProtocolResponse {
                status: 413,
                headers,
                body: Vec::new(),
            });
        }
    };

    let count_usize = usize::try_from(count).map_err(io::Error::other)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut body = vec![0_u8; count_usize];
    file.read_exact(&mut body)?;
    Ok(BlobProtocolResponse {
        status,
        headers,
        body,
    })
}

/// 基于文件开头魔数安全白名单判定响应 `Content-Type`（绝不信任文件名或盲目放行 SVG/HTML/XML）。
fn sniff_safe_content_type(file: &mut std::fs::File) -> io::Result<&'static str> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0_u8; 4096];
    let n = file.read(&mut head)?;
    let sample = &head[..n];

    if sample.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("image/png");
    }
    if sample.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok("image/jpeg");
    }
    if sample.starts_with(b"GIF87a") || sample.starts_with(b"GIF89a") {
        return Ok("image/gif");
    }
    if sample.len() >= 12 && &sample[0..4] == b"RIFF" && &sample[8..12] == b"WEBP" {
        return Ok("image/webp");
    }

    if is_valid_utf8_prefix(sample) {
        return Ok("text/plain; charset=utf-8");
    }

    Ok("application/octet-stream")
}

fn is_valid_utf8_prefix(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        // 若恰好在 4 KiB 边界截断了一个多字节 UTF-8 字符，只要有效前缀存在且剩余尾部 <= 3 字节视为 UTF-8 文本。
        Err(err) => err.error_len().is_none() && sample.len() - err.valid_up_to() <= 3,
    }
}

fn parse_byte_range(raw: &str, len: u64) -> Option<(u64, u64)> {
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
