//! 远程入站窄适配器和宿主证书读取。
use std::fmt;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::transport::remote::{
    AdmittedRemotePeer, BoxFuture, ProvisionedTlsMaterials, RemoteBackend, RemoteBlobReadOutcome,
    RemoteBlobStagedOutcome, RemoteBlobUploadInput, RemoteHttpError, RemotePairingPollOutcome,
    RemotePairingSubmitInput, RemotePairingSubmitOutcome, RemoteWsChannel, TlsIdentitySigner,
    parse_custom_tls_config,
};
pub use super::gateway_manager::HostRemoteGatewayController;
use crate::app::ControlPlaneApp;
use crate::domain::trust::{ConnectionGrant, PairingPollError, PairingSubmitError, TrustGate};
use crate::ingress::{ConnectionRegistry, open_pre_authenticated_channel};
use auriga_platform::keyvault::PlatformSigningKey;
use auriga_protocol::{ContractErrorCategory, DeviceAssertion, HelloFrame};
use p256::ecdsa::Signature as P256Signature;
use tokio_util::sync::CancellationToken;

use crate::blob_read::BlobReadOutcome;

/// 远程上行临时 `Blob` 默认租约 TTL（10 分钟）。
const DEFAULT_REMOTE_EPHEMERAL_BLOB_TTL_MS: i64 = 10 * 60 * 1000;

/// 基于宿主平台 P-256 节点密钥实现的远程 TLS 身份签名器。
pub struct PlatformTlsIdentitySigner {
    signing_key: Arc<PlatformSigningKey>,
}

impl PlatformTlsIdentitySigner {
    /// 基于已加载的宿主 [`PlatformSigningKey`] 构造 TLS 身份签名适配器。
    #[must_use]
    pub const fn new(signing_key: Arc<PlatformSigningKey>) -> Self {
        Self { signing_key }
    }
}

impl fmt::Debug for PlatformTlsIdentitySigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformTlsIdentitySigner")
            .field(
                "spki_fingerprint_hex",
                &self.signing_key.metadata().fingerprint_sha256,
            )
            .finish_non_exhaustive()
    }
}

impl TlsIdentitySigner for PlatformTlsIdentitySigner {
    fn spki_der(&self) -> &[u8] {
        &self.signing_key.metadata().spki_der
    }

    fn spki_fingerprint_hex(&self) -> &str {
        &self.signing_key.metadata().fingerprint_sha256
    }

    fn sign_es256_der(&self, message: &[u8]) -> Result<Vec<u8>, String> {
        let raw = self
            .signing_key
            .sign_es256(message)
            .map_err(|err| format!("节点密钥签发 TLS 握手失败：{err}"))?;
        let sig = P256Signature::from_slice(&raw)
            .map_err(|err| format!("转换节点 P-256 签名为 ASN.1 DER 失败：{err}"))?;
        Ok(sig.to_der().as_bytes().to_vec())
    }
}

/// 宿主向远程传输 注入的异步窄后端实现。
#[derive(Clone)]
pub struct HostRemoteBackend {
    trust: Arc<TrustGate>,
    app: Weak<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    blobs_dir: PathBuf,
    shutdown_token: CancellationToken,
}

impl fmt::Debug for HostRemoteBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostRemoteBackend")
            .field("blobs_dir", &self.blobs_dir)
            .finish_non_exhaustive()
    }
}

impl HostRemoteBackend {
    /// 使用控制面信任闸门、应用门面、连接注册表与 `blobs` 目录构造异步远程后端。
    #[must_use]
    pub fn new(
        trust: Arc<TrustGate>,
        app: &Arc<ControlPlaneApp>,
        registry: Arc<ConnectionRegistry>,
        blobs_dir: impl Into<PathBuf>,
        shutdown_token: CancellationToken,
    ) -> Self {
        Self {
            trust,
            app: Arc::downgrade(app),
            registry,
            blobs_dir: blobs_dir.into(),
            shutdown_token,
        }
    }
}

impl From<crate::ingress::session::PreAuthenticatedChannel> for RemoteWsChannel {
    fn from(channel: crate::ingress::session::PreAuthenticatedChannel) -> Self {
        Self {
            tx: channel.tx,
            rx: channel.rx,
            host_shutdown: channel.host_shutdown,
            invalidated: channel.invalidated,
            check: channel.check,
        }
    }
}

#[cfg(test)]
pub(crate) async fn pump_test_channel(
    stream: tokio::io::DuplexStream,
    channel: crate::ingress::session::PreAuthenticatedChannel,
) {
    super::super::transport::remote::server::pump_test_channel(stream, channel.into()).await;
}

impl RemoteBackend for HostRemoteBackend {
    type Session = RemoteWsChannel;
    type BlobWriteTicket = (ConnectionGrant, crate::ports::blob::LeaseOwner);

    fn authenticate_ws<'a>(
        &'a self,
        hello: HelloFrame,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
    ) -> BoxFuture<'a, Result<AdmittedRemotePeer<Self::Session>, ContractErrorCategory>> {
        Box::pin(async move {
            let grant = self.trust.admit_remote_with_context(
                &hello,
                &assertion,
                active_tls_spki_hex,
                "ws",
            )?;
            let role = grant
                .remote_role()
                .ok_or(ContractErrorCategory::InternalUnavailable)?;
            let channel = open_pre_authenticated_channel(
                self.app
                    .upgrade()
                    .ok_or(ContractErrorCategory::InternalUnavailable)?,
                Arc::clone(&self.registry),
                grant,
                &hello,
                self.shutdown_token.child_token(),
                64,
            )
            .await?;
            AdmittedRemotePeer::try_new(role, channel.into())
        })
    }

    fn read_blob_range<'a>(
        &'a self,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
        blob_id: &'a str,
        range_header: Option<&'a str>,
    ) -> BoxFuture<'a, Result<RemoteBlobReadOutcome, RemoteHttpError>> {
        Box::pin(async move {
            let grant = self
                .trust
                .authorize_remote_blob_access(&assertion, active_tls_spki_hex)
                .map_err(map_auth_category)?;
            if grant.read_token().is_none() {
                return Err(RemoteHttpError::forbidden(
                    "当前远程设备角色无权读取会话附件",
                ));
            }
            let outcome = self
                .app
                .upgrade()
                .ok_or_else(|| map_auth_category(ContractErrorCategory::InternalUnavailable))?
                .read_blob_range(&grant, blob_id.to_owned(), range_header.map(str::to_owned))
                .await
                .map_err(map_auth_category)?;
            match outcome {
                BlobReadOutcome::Found {
                    status,
                    content_type,
                    content_range,
                    body,
                } => Ok(RemoteBlobReadOutcome {
                    status,
                    content_type,
                    content_range,
                    body,
                }),
                BlobReadOutcome::RangeNotSatisfiable { len, content_type } => {
                    Ok(RemoteBlobReadOutcome {
                        status: 416,
                        content_type,
                        content_range: Some(format!("bytes */{len}")),
                        body: Vec::new(),
                    })
                }
                BlobReadOutcome::InvalidId => Err(RemoteHttpError::bad_request("非法 blobId")),
                BlobReadOutcome::NotFound => {
                    Err(RemoteHttpError::not_found("请求附件不存在或已过期"))
                }
                BlobReadOutcome::PayloadTooLarge { .. } => Err(RemoteHttpError::payload_too_large(
                    "单次附件响应超过 2 MiB 上限，请使用 Range 分块下载",
                )),
            }
        })
    }

    fn authorize_blob_write<'a>(
        &'a self,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
    ) -> BoxFuture<'a, Result<Self::BlobWriteTicket, RemoteHttpError>> {
        Box::pin(async move {
            let grant = self
                .trust
                .authorize_remote_blob_access(&assertion, active_tls_spki_hex)
                .map_err(map_auth_category)?;
            if grant.write_token().is_none() {
                return Err(RemoteHttpError::forbidden(
                    "当前远程设备角色无权上传会话附件",
                ));
            }
            let owner = self
                .app
                .upgrade()
                .ok_or_else(|| RemoteHttpError::internal("宿主已关闭"))?
                .lease_owner(&grant);
            Ok((grant, owner))
        })
    }

    fn stage_ephemeral_blob(
        &self,
        ticket: Self::BlobWriteTicket,
        req: RemoteBlobUploadInput,
    ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>> {
        Box::pin(async move {
            let (ticket, owner) = ticket;
            if !self.trust.is_grant_current(&ticket) {
                return Err(RemoteHttpError::unauthorized("授权代态已失效或设备已撤销"));
            }
            let Some(write_token) = ticket.write_token() else {
                return Err(RemoteHttpError::forbidden(
                    "当前远程设备角色无权上传会话附件",
                ));
            };
            let expires_at_ms =
                current_unix_ms().saturating_add(DEFAULT_REMOTE_EPHEMERAL_BLOB_TTL_MS);
            let info = self
                .app
                .upgrade()
                .ok_or_else(|| RemoteHttpError::internal("宿主已关闭"))?
                .stage_ephemeral_blob(
                    owner,
                    write_token,
                    req.blob_id,
                    req.media_type,
                    req.bytes,
                    expires_at_ms,
                )
                .await
                .map_err(|cat| match cat {
                    ContractErrorCategory::Unauthorized => {
                        RemoteHttpError::unauthorized("设备授权已失效")
                    }
                    ContractErrorCategory::InvalidRequest => {
                        RemoteHttpError::bad_request("附件参数不合法或超过大小限制")
                    }
                    _ => RemoteHttpError::internal("附件暂存服务当前不可用"),
                })?;
            Ok(RemoteBlobStagedOutcome {
                blob_id: info.blob_id,
                byte_len: info.byte_len,
                expires_at_ms: info.expires_at_ms.unwrap_or(expires_at_ms),
            })
        })
    }

    fn submit_pairing_request(
        &self,
        input: RemotePairingSubmitInput,
    ) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>> {
        Box::pin(async move {
            match self
                .app
                .upgrade()
                .ok_or_else(|| RemoteHttpError::internal("宿主已关闭"))?
                .submit_remote_pairing_request(
                    &input.pairing_token,
                    &input.device_id,
                    &input.role,
                    &input.public_key_b64,
                ) {
                Ok(out) => Ok(RemotePairingSubmitOutcome {
                    request_id: out.request_id,
                    poll_token: out.poll_token,
                    status: out.status,
                    expires_at_ms: out.expires_at_ms,
                }),
                Err(PairingSubmitError::WindowClosed) => {
                    Err(RemoteHttpError::not_found("当前无有效配对窗口"))
                }
                Err(PairingSubmitError::InvalidPairingToken) => {
                    Err(RemoteHttpError::unauthorized("配对令牌无效"))
                }
                Err(PairingSubmitError::RateLimitedOrFull) => {
                    Err(RemoteHttpError::too_many_requests(
                        "配对请求过于频繁或待审队列已满，请稍后再试",
                    ))
                }
                Err(PairingSubmitError::InvalidInput(msg)) => {
                    Err(RemoteHttpError::bad_request(msg))
                }
                Err(PairingSubmitError::Internal(msg)) => Err(RemoteHttpError::internal(msg)),
            }
        })
    }

    fn poll_pairing_request<'a>(
        &'a self,
        request_id: &'a str,
        poll_token: &'a str,
    ) -> BoxFuture<'a, Result<RemotePairingPollOutcome, RemoteHttpError>> {
        Box::pin(async move {
            match self
                .app
                .upgrade()
                .ok_or_else(|| RemoteHttpError::internal("宿主已关闭"))?
                .poll_remote_pairing_request(request_id, poll_token)
            {
                Ok(out) => Ok(RemotePairingPollOutcome {
                    request_id: out.request_id,
                    status: out.status,
                    device_id: out.device_id,
                    role: out.role,
                    expires_at_ms: out.expires_at_ms,
                }),
                Err(PairingPollError::NotFound) => {
                    Err(RemoteHttpError::not_found("配对请求不存在或已过期"))
                }
                Err(PairingPollError::Unauthorized) => {
                    Err(RemoteHttpError::unauthorized("轮询令牌无效"))
                }
                Err(PairingPollError::Internal(msg)) => Err(RemoteHttpError::internal(msg)),
            }
        })
    }
}

fn map_auth_category(cat: ContractErrorCategory) -> RemoteHttpError {
    match cat {
        ContractErrorCategory::Unauthorized => {
            RemoteHttpError::unauthorized("设备签名或上下文未通过核验")
        }
        ContractErrorCategory::InvalidRequest => {
            RemoteHttpError::bad_request("设备鉴权请求参数不合法")
        }
        _ => RemoteHttpError::internal("鉴权服务当前不可用"),
    }
}

fn current_unix_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

/// 打开用户指定的证书和密钥，只把读取器交给远程传输。
///
/// # Errors
/// 文件不可读或材料不匹配时返回脱敏错误。
pub fn inspect_and_build_custom_tls_config(
    cert: &Path,
    key: &Path,
) -> Result<ProvisionedTlsMaterials, String> {
    let cert = std::fs::File::open(cert).map_err(|_| "读取 TLS 证书文件失败".to_owned())?;
    let key = std::fs::File::open(key).map_err(|_| "读取 TLS 私钥文件失败".to_owned())?;
    parse_custom_tls_config(cert, key)
}
