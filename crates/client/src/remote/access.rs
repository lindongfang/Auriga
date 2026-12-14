//! 固定节点公钥的单次访问。调用方保管设备密钥，决定何时轮询和重连。
use super::{
    ConnectFailure,
    https::{RemoteHttpsError, RemoteHttpsResponse, ResponseBody, request},
};
use crate::device_auth::encode_jws;
use auriga_protocol::{
    BLOB_HTTP_PREFIX, DeviceAssertion,
    sideband::{
        self, RemoteBlobStagedOutcome, RemotePairingPollOutcome, RemotePairingSubmitOutcome,
        StagedBlobInfo,
    },
};
use bytes::Bytes;
use http::{Method, StatusCode, header};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

mod address;
pub use address::{ParsedPairingCode, parse_and_normalize_remote_url, parse_pairing_code};

const MAX_RECEIPT: usize = 64 * 1024;
use sideband::MAX_BLOB_RESPONSE_BYTES as MAX_DOWNLOAD;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub enum AccessError {
    InvalidInput,
    Signing,
    Transport(ConnectFailure),
    Http(StatusCode),
    TooLarge,
    InvalidResponse,
}

impl From<RemoteHttpsError> for AccessError {
    fn from(error: RemoteHttpsError) -> Self {
        match error {
            RemoteHttpsError::PayloadTooLarge => Self::TooLarge,
            RemoteHttpsError::Connect(e) => Self::Transport(e),
        }
    }
}

fn receipt<T: serde::de::DeserializeOwned>(
    response: &RemoteHttpsResponse,
    expected: StatusCode,
) -> Result<T, AccessError> {
    if response.status != expected {
        return Err(AccessError::Http(response.status));
    }
    serde_json::from_slice(&response.body).map_err(|_| AccessError::InvalidResponse)
}

impl ParsedPairingCode {
    /// 提交会话客户端配对申请，不保存审批状态。
    /// # Errors
    /// 连接、拒绝或回执错误，不返回响应正文。
    pub async fn submit(
        &self,
        device_id: &str,
        public_key_b64: &str,
    ) -> Result<RemotePairingSubmitOutcome, AccessError> {
        let body = serde_json::json!({
            "pairingToken": self.pairing_token.expose_secret(),
            "deviceId": device_id,
            "role":"client",
            "publicKeyB64":public_key_b64,
        });
        let response = request(
            &self.authority,
            &self.server_host,
            &self.spki_sha256,
            Method::POST,
            sideband::PAIR_ROUTE_PATH,
            vec![(header::CONTENT_TYPE.to_string(), "application/json".into())],
            Bytes::from(body.to_string()),
            ResponseBody::Success(MAX_RECEIPT),
        )
        .await?;
        receipt(&response, StatusCode::ACCEPTED)
    }
}

/// 查询一次配对审批状态。令牌只放入专用请求头。
/// # Errors
/// 非法标识、网络错误、HTTP 拒绝或无效回执。
pub async fn poll_pairing(
    authority: &str,
    host: &str,
    pin: &str,
    request_id: &str,
    token: &str,
) -> Result<RemotePairingPollOutcome, AccessError> {
    if request_id.is_empty()
        || !request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(AccessError::InvalidInput);
    }
    let response = request(
        authority,
        host,
        pin,
        Method::GET,
        &format!("{}{request_id}", sideband::PAIR_ROUTE_PREFIX),
        vec![("x-auriga-poll-token".into(), token.into())],
        Bytes::new(),
        ResponseBody::Success(MAX_RECEIPT),
    )
    .await?;
    let outcome: RemotePairingPollOutcome = receipt(&response, StatusCode::OK)?;
    if outcome.request_id != request_id {
        return Err(AccessError::InvalidResponse);
    }
    Ok(outcome)
}

/// 控制握手和附件访问使用各自的断言。
#[derive(Clone, Copy)]
pub enum Scope {
    Ws,
    Blob,
}

/// 构建单次设备断言，签名回调须返回 ES256 固定长度签名。
/// # Errors
/// 时间异常或签名失败。丢弃回调的内部错误，避免泄露密钥信息。
pub fn assertion<E>(
    device_id: &str,
    node_id: &str,
    pin: &str,
    scope: Scope,
    sign: impl FnOnce(&[u8]) -> Result<[u8; 64], E>,
) -> Result<DeviceAssertion, AccessError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| AccessError::Signing)?;
    let secs = i64::try_from(now.as_secs()).map_err(|_| AccessError::Signing)?;
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let jti = format!(
        "jti-{}-{seq:08x}-{:08x}",
        std::process::id(),
        now.subsec_nanos()
    );
    let scope = match scope {
        Scope::Ws => "ws",
        Scope::Blob => "blob",
    };
    let compact_jws = encode_jws(
        device_id,
        node_id,
        pin,
        scope,
        secs,
        secs.saturating_add(60),
        &jti,
        sign,
    )
    .map_err(|_| AccessError::Signing)?;
    Ok(DeviceAssertion {
        device_id: device_id.into(),
        compact_jws,
    })
}

/// 消耗一次附件断言。每个请求由调用方单独签名。
pub struct BlobAccess<'a> {
    pub authority: &'a str,
    pub server_host: &'a str,
    pub spki_sha256: &'a str,
    pub assertion: DeviceAssertion,
}

impl BlobAccess<'_> {
    fn headers(&self) -> Vec<(String, String)> {
        vec![
            (
                header::AUTHORIZATION.to_string(),
                format!("Bearer {}", self.assertion.compact_jws),
            ),
            (
                "x-auriga-device-id".into(),
                self.assertion.device_id.clone(),
            ),
        ]
    }
    /// 返回下载状态、区间、类型和受限正文，展示策略由应用决定。
    /// # Errors
    /// 非法标识、传输失败或响应超限。
    pub async fn download(
        self,
        id: &str,
        range: Option<&str>,
    ) -> Result<RemoteHttpsResponse, AccessError> {
        if !sideband::is_valid_blob_id(id) {
            return Err(AccessError::InvalidInput);
        }
        let mut headers = self.headers();
        if let Some(range) = range {
            headers.push((header::RANGE.to_string(), range.into()));
        }
        Ok(request(
            self.authority,
            self.server_host,
            self.spki_sha256,
            Method::GET,
            &format!("{BLOB_HTTP_PREFIX}/{id}"),
            headers,
            Bytes::new(),
            ResponseBody::Success(MAX_DOWNLOAD),
        )
        .await?)
    }

    /// 上传单份临时附件，核对回执后返回本地摘要。
    /// # Errors
    /// 非法标识、超限、传输失败、拒绝或回执错误。
    pub async fn stage(
        self,
        id: &str,
        media_type: &str,
        bytes: Bytes,
    ) -> Result<StagedBlobInfo, AccessError> {
        if !sideband::is_valid_blob_id(id) {
            return Err(AccessError::InvalidInput);
        }
        if bytes.len() > sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
            return Err(AccessError::TooLarge);
        }
        let mut headers = self.headers();
        headers.push(("x-auriga-blob-id".into(), id.into()));
        headers.push((header::CONTENT_TYPE.to_string(), media_type.into()));
        let sha256_hex = super::sha256_hex(&bytes);
        let len = bytes.len() as u64;
        let response = request(
            self.authority,
            self.server_host,
            self.spki_sha256,
            Method::POST,
            BLOB_HTTP_PREFIX,
            headers,
            bytes,
            ResponseBody::Success(MAX_RECEIPT),
        )
        .await?;
        let staged: RemoteBlobStagedOutcome = receipt(&response, StatusCode::CREATED)?;
        if staged.blob_id != id || staged.byte_len != len {
            return Err(AccessError::InvalidResponse);
        }
        Ok(StagedBlobInfo {
            blob_id: staged.blob_id,
            owner_client_id: format!("remote:{}", self.assertion.device_id),
            media_type: media_type.into(),
            byte_len: staged.byte_len,
            sha256_hex,
            is_ephemeral: true,
            expires_at_ms: Some(staged.expires_at_ms),
            root_session_id: None,
        })
    }
}

#[cfg(test)]
mod tests;
