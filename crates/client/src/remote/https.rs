//! 使用节点公钥指纹固定的单次 HTTPS 请求。
use super::{ConnectFailure, connect_tls13_pinned};
use bytes::Bytes;
use http::{Method, Request, StatusCode, header};
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use std::time::Duration;
pub struct RemoteHttpsResponse {
    pub status: StatusCode,
    pub content_type: Option<String>,
    pub content_range: Option<String>,
    pub body: Vec<u8>,
}

pub enum RemoteHttpsError {
    PayloadTooLarge,
    Connect(ConnectFailure),
}

#[allow(clippy::too_many_arguments)]
/// # Errors
/// 连接失败、请求超时或响应超过约定上限时返回错误。
pub async fn send_https_request(
    authority: &str,
    server_host: &str,
    spki_sha256: &str,
    method: Method,
    path: &str,
    extra_headers: Vec<(String, String)>,
    body: Bytes,
    max_resp_bytes: usize,
) -> Result<(StatusCode, Vec<u8>), ConnectFailure> {
    let detailed = send_https_request_detailed(
        authority,
        server_host,
        spki_sha256,
        method,
        path,
        extra_headers,
        body,
        max_resp_bytes,
    )
    .await;
    match detailed {
        Ok(ok) => Ok((ok.status, ok.body)),
        Err(RemoteHttpsError::PayloadTooLarge) => Ok((StatusCode::PAYLOAD_TOO_LARGE, Vec::new())),
        Err(RemoteHttpsError::Connect(err)) => Err(err),
    }
}

#[allow(clippy::too_many_arguments)]
/// # Errors
/// 连接失败、请求超时或响应超过约定上限时返回错误。
pub async fn send_https_request_detailed(
    authority: &str,
    server_host: &str,
    spki_sha256: &str,
    method: Method,
    path: &str,
    extra_headers: Vec<(String, String)>,
    body: Bytes,
    max_resp_bytes: usize,
) -> Result<RemoteHttpsResponse, RemoteHttpsError> {
    request(
        authority,
        server_host,
        spki_sha256,
        method,
        path,
        extra_headers,
        body,
        ResponseBody::All(max_resp_bytes),
    )
    .await
}

/// 兼容原始 HTTPS 接口。节点操作只读取成功正文，拒绝状态优先于正文大小。
pub(super) enum ResponseBody {
    All(usize),
    Success(usize),
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn request(
    authority: &str,
    server_host: &str,
    spki_sha256: &str,
    method: Method,
    path: &str,
    extra_headers: Vec<(String, String)>,
    body: Bytes,
    policy: ResponseBody,
) -> Result<RemoteHttpsResponse, RemoteHttpsError> {
    let tls_stream = connect_tls13_pinned(authority, server_host, spki_sha256)
        .await
        .map_err(RemoteHttpsError::Connect)?;
    let io = TokioIo::new(tls_stream);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|err| {
            RemoteHttpsError::Connect(ConnectFailure::Network(format!("HTTP/1.1 握手失败：{err}")))
        })?;
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, authority);
    for (k, v) in extra_headers {
        builder = builder.header(k, v);
    }
    let req = builder.body(Full::new(body)).map_err(|err| {
        RemoteHttpsError::Connect(ConnectFailure::Network(format!("构造请求失败：{err}")))
    })?;

    let resp = tokio::time::timeout(Duration::from_secs(10), sender.send_request(req))
        .await
        .map_err(|_| {
            RemoteHttpsError::Connect(ConnectFailure::Network("HTTPS 请求超时".to_owned()))
        })?
        .map_err(|err| {
            RemoteHttpsError::Connect(ConnectFailure::Network(format!("HTTPS 发送失败：{err}")))
        })?;

    let status = resp.status();
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_range = resp
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let bounded = matches!(policy, ResponseBody::Success(_));
    let max_resp_bytes = match policy {
        ResponseBody::Success(_) if !status.is_success() => {
            return Ok(RemoteHttpsResponse {
                status,
                content_type: None,
                content_range: if status == StatusCode::RANGE_NOT_SATISFIABLE {
                    content_range
                } else {
                    None
                },
                body: Vec::new(),
            });
        }
        ResponseBody::All(n) | ResponseBody::Success(n) => n,
    };
    if let Some(cl_val) = resp.headers().get(header::CONTENT_LENGTH)
        && let Ok(cl_str) = cl_val.to_str()
        && let Ok(cl) = cl_str.trim().parse::<usize>()
        && cl > max_resp_bytes
    {
        return Err(RemoteHttpsError::PayloadTooLarge);
    }

    let mut incoming = resp.into_body();
    let mut out = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while let Some(frame_res) = if bounded {
        tokio::time::timeout_at(deadline, incoming.frame())
            .await
            .map_err(|_| {
                RemoteHttpsError::Connect(ConnectFailure::Network("HTTPS 响应体超时".into()))
            })?
    } else {
        incoming.frame().await
    } {
        let frame = frame_res.map_err(|err| {
            RemoteHttpsError::Connect(ConnectFailure::Network(format!("读取响应体失败：{err}")))
        })?;
        if let Ok(chunk) = frame.into_data() {
            if out.len().saturating_add(chunk.len()) > max_resp_bytes {
                return Err(RemoteHttpsError::PayloadTooLarge);
            }
            out.extend_from_slice(&chunk);
        }
    }

    Ok(RemoteHttpsResponse {
        status,
        content_type,
        content_range,
        body: out,
    })
}
