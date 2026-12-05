//! `auriga-blob` 桌面自定义协议安全处理器。
//!
//! - Windows 主窗口 `Origin` 为 `http://tauri.localhost`，Linux / macOS 为 `tauri://localhost`；
//! - 仅放行主窗口（`webview_label == "main"`）+ 单一匹配 `Origin` + `GET` 请求；
//! - 底层两级分片定位、`share-delete` 只读句柄、安全魔数降级与单区间 `Range` 解析统一委托给 [`crate::blob_read`]。

use std::io;
use std::path::Path;
use std::sync::Arc;

pub use crate::blob_read::MAX_BLOB_RESPONSE_BYTES;
use crate::blob_read::{BlobReadOutcome, read_blob_range_from_dir};
use crate::desktop::attached_pipe::OptionalLocalClientSlot;
use crate::desktop::remote_pool::RemoteNodePool;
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

/// 解析后的 `auriga-blob` 路由目标。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BlobRouteTarget {
    /// 兼容旧版单节点本机请求 `/<blobId>`。
    LegacyLocal {
        /// 目标附件标识。
        blob_id: String,
    },
    /// 多节点显式路由请求 `/nodes/<nodeId>/<blobId>`。
    ByNode {
        /// 目标宿主 `nodeId`。
        node_id: String,
        /// 目标附件标识。
        blob_id: String,
    },
}

/// 解析 `auriga-blob` 请求路径（支持 `/<blobId>` 与 `/nodes/<nodeId>/<blobId>`，并拦截路径穿越）。
///
/// # Errors
///
/// 路径段数非法、包含 `..`/`/`/`\` 穿越或非法百分号编码时返回错误。
pub fn parse_blob_uri_path(uri_path: &str) -> Result<BlobRouteTarget, &'static str> {
    let trimmed = uri_path.strip_prefix('/').unwrap_or(uri_path);
    if trimmed.is_empty() {
        return Err("缺少 blobId");
    }
    if let Some(rest) = trimmed.strip_prefix("nodes/") {
        let mut parts = rest.split('/');
        let raw_node = parts.next().unwrap_or("");
        let raw_blob = parts.next().unwrap_or("");
        if raw_node.is_empty() || raw_blob.is_empty() || parts.next().is_some() {
            return Err("多节点 Blob 路径段非法");
        }
        let node_id = decode_safe_segment(raw_node)?;
        let blob_id = decode_safe_segment(raw_blob)?;
        return Ok(BlobRouteTarget::ByNode { node_id, blob_id });
    }
    if trimmed.contains('/') {
        return Err("单节点兼容路径禁止包含额外斜杠");
    }
    let blob_id = decode_safe_segment(trimmed)?;
    Ok(BlobRouteTarget::LegacyLocal { blob_id })
}

fn decode_safe_segment(raw: &str) -> Result<String, &'static str> {
    let mut bytes = Vec::with_capacity(raw.len());
    let raw_bytes = raw.as_bytes();
    let mut i = 0_usize;
    while i < raw_bytes.len() {
        if raw_bytes[i] == b'%' {
            if i + 2 >= raw_bytes.len() {
                return Err("非法百分号编码");
            }
            let hi = from_hex_digit(raw_bytes[i + 1]).ok_or("非法百分号编码")?;
            let lo = from_hex_digit(raw_bytes[i + 2]).ok_or("非法百分号编码")?;
            bytes.push((hi << 4) | lo);
            i += 3;
        } else {
            bytes.push(raw_bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(bytes).map_err(|_| "路径段不是合法 UTF-8")?;
    if decoded.is_empty()
        || decoded == "."
        || decoded == ".."
        || decoded.contains("..")
        || decoded.contains('/')
        || decoded.contains('\\')
        || decoded.chars().any(char::is_control)
    {
        return Err("路径段包含非法字符或穿越片段");
    }
    Ok(decoded)
}

const fn from_hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 动态处理多节点 `auriga-blob` 请求：每次动态查询当前本机激活态，远端请求由 [`RemoteNodePool`] 代理。
///
/// # Errors
///
/// 本地磁盘读取遇到非 `NotFound` I/O 异常时返回 [`io::Error`]。
#[allow(clippy::too_many_arguments)]
pub async fn handle_multinode_blob_request(
    local_slot: &OptionalLocalClientSlot,
    remote_pool: &Arc<RemoteNodePool>,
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

    let mut cors_headers = base_headers;
    cors_headers.extend([
        ("Access-Control-Allow-Origin", main_origin.to_owned()),
        ("Vary", "Origin".to_owned()),
        (
            "Access-Control-Expose-Headers",
            "Content-Range, Cache-Control, X-Content-Type-Options, Cross-Origin-Resource-Policy"
                .to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ]);

    let Ok(target) = parse_blob_uri_path(uri_path) else {
        return Ok(BlobProtocolResponse {
            status: 400,
            headers: cors_headers,
            body: Vec::new(),
        });
    };

    match target {
        BlobRouteTarget::LegacyLocal { blob_id } => {
            let Some(blobs_dir) = local_slot.current_blobs_dir() else {
                return Ok(BlobProtocolResponse {
                    status: 404,
                    headers: cors_headers,
                    body: Vec::new(),
                });
            };
            handle_blob_request(
                &blobs_dir,
                main_window,
                main_origin,
                method,
                origins,
                &format!("/{blob_id}"),
                range,
            )
        }
        BlobRouteTarget::ByNode { node_id, blob_id } => {
            if local_slot.current_local_node_id().as_deref() == Some(node_id.as_str())
                && let Some(blobs_dir) = local_slot.current_blobs_dir()
            {
                return handle_blob_request(
                    &blobs_dir,
                    main_window,
                    main_origin,
                    method,
                    origins,
                    &format!("/{blob_id}"),
                    range,
                );
            }
            Ok(remote_pool
                .fetch_blob_proxy_async(&node_id, &blob_id, range, main_origin)
                .await)
        }
    }
}
