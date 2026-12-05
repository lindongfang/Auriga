//! `auriga-blob` 桌面自定义协议安全处理器。
//!
//! - Windows 主窗口 `Origin` 为 `http://tauri.localhost`，Linux / macOS 为 `tauri://localhost`；
//! - 仅放行主窗口（`webview_label == "main"`）+ 单一匹配 `Origin` + `GET` 请求；
//! - 底层两级分片定位、`share-delete` 只读句柄、安全魔数降级与单区间 `Range` 解析统一委托给 [`crate::blob_read`]。

use std::io;
use std::path::Path;

pub use crate::blob_read::MAX_BLOB_RESPONSE_BYTES;
use crate::blob_read::{BlobReadOutcome, read_blob_range_from_dir};
/// 当前平台 Tauri 主窗口精确 `Origin`。
pub const MAIN_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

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
    match read_blob_range_from_dir(blobs_dir, raw_id, range)? {
        BlobReadOutcome::InvalidId => Ok(BlobProtocolResponse {
            status: 400,
            headers,
            body: Vec::new(),
        }),
        BlobReadOutcome::NotFound => Ok(BlobProtocolResponse {
            status: 404,
            headers,
            body: Vec::new(),
        }),
        BlobReadOutcome::RangeNotSatisfiable { len, content_type } => {
            headers.push(("Content-Type", content_type));
            headers.push(("Content-Range", format!("bytes */{len}")));
            Ok(BlobProtocolResponse {
                status: 416,
                headers,
                body: Vec::new(),
            })
        }
        BlobReadOutcome::PayloadTooLarge { content_type } => {
            headers.push(("Content-Type", content_type));
            Ok(BlobProtocolResponse {
                status: 413,
                headers,
                body: Vec::new(),
            })
        }
        BlobReadOutcome::Found {
            status,
            content_type,
            content_range,
            body,
        } => {
            headers.push(("Content-Type", content_type));
            if let Some(cr) = content_range {
                headers.push(("Content-Range", cr));
            }
            Ok(BlobProtocolResponse {
                status,
                headers,
                body,
            })
        }
    }
}
