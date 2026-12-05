//! 宿主远程纯协议网关适配器：节点 TLS 签名桥、窄后端与热插拔启停控制器。
//!
//! - [`PlatformTlsIdentitySigner`]：把三平台不可导出 [`PlatformSigningKey`] 适配为
//!   [`TlsIdentitySigner`]，用于签发 SPKI 与节点公钥指纹恒等的自签名 Direct TLS 1.3 证书；
//! - [`HostRemoteBackend`]：实现异步 [`RemoteBackend`]，把 WSS 首帧、`/blobs` 读写预检与 2A 配对窗口
//!   桥接到唯一 [`TrustGate`]、[`ControlPlaneApp`] 与共享 [`crate::blob_read`]；
//! - [`HostRemoteGatewayController`]：实现 [`RemoteGatewayPort`]，管理热插拔监听生命周期、
//!   更新 `TrustGate` 活跃 TLS SPKI 指纹并接入宿主五步停机排空序列。

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    ContractErrorCategory, DeviceAssertion, HelloFrame, RemoteTlsProvisioningModeWire,
};
use auriga_control_plane::app::ControlPlaneApp;
use auriga_control_plane::domain::trust::{
    ConnectionGrant, PairingPollError, PairingSubmitError, TrustGate,
};
use auriga_control_plane::ingress::{ConnectionRegistry, open_pre_authenticated_channel};
use auriga_control_plane::ports::remote_gateway::{
    BoxFuture as ControlBoxFuture, RemoteEnableRequest, RemoteGatewayPort,
    RemoteGatewayStatusSnapshot,
};
use auriga_platform::keyvault::PlatformSigningKey;
use auriga_remote_gateway::{
    AdmittedRemotePeer, BoxFuture, RemoteBackend, RemoteBlobReadOutcome, RemoteBlobStagedOutcome,
    RemoteBlobUploadInput, RemoteGatewayConfig, RemoteHttpError, RemotePairingPollOutcome,
    RemotePairingSubmitInput, RemotePairingSubmitOutcome, RemoteWsChannel, RunningRemoteGateway,
    TlsIdentitySigner, TlsProvisioningMode, build_self_signed_tls_config,
    inspect_and_build_custom_tls_config, start_remote_gateway,
};
use p256::ecdsa::Signature as P256Signature;
use tokio_util::sync::CancellationToken;

use crate::blob_read::{BlobReadOutcome, read_blob_range_from_dir};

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

/// 宿主向 `auriga-remote-gateway` 注入的异步窄后端实现。
#[derive(Clone)]
pub struct HostRemoteBackend {
    trust: Arc<TrustGate>,
    app: Arc<ControlPlaneApp>,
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
        app: Arc<ControlPlaneApp>,
        registry: Arc<ConnectionRegistry>,
        blobs_dir: impl Into<PathBuf>,
        shutdown_token: CancellationToken,
    ) -> Self {
        Self {
            trust,
            app,
            registry,
            blobs_dir: blobs_dir.into(),
            shutdown_token,
        }
    }
}

impl RemoteBackend for HostRemoteBackend {
    type Session = RemoteWsChannel;
    type BlobWriteTicket = ConnectionGrant;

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
            let (tx, rx) = open_pre_authenticated_channel(
                Arc::clone(&self.app),
                Arc::clone(&self.registry),
                grant,
                &hello,
                self.shutdown_token.child_token(),
            )?;
            AdmittedRemotePeer::try_new(role, RemoteWsChannel { tx, rx })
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
            let blobs_dir = self.blobs_dir.clone();
            let blob_id_owned = blob_id.to_owned();
            let range_owned = range_header.map(str::to_owned);
            let outcome = tokio::task::spawn_blocking(move || {
                read_blob_range_from_dir(&blobs_dir, &blob_id_owned, range_owned.as_deref())
            })
            .await
            .map_err(|_| RemoteHttpError::internal("附件读取线程异常"))?
            .map_err(|_| RemoteHttpError::internal("附件底层读取失败"))?;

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
            Ok(grant)
        })
    }

    fn stage_ephemeral_blob(
        &self,
        ticket: Self::BlobWriteTicket,
        req: RemoteBlobUploadInput,
    ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>> {
        Box::pin(async move {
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
                .stage_ephemeral_blob(
                    &ticket,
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
            match self.app.submit_remote_pairing_request(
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
            match self.app.poll_remote_pairing_request(request_id, poll_token) {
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

#[derive(Clone)]
struct GatewayRuntimeBindings {
    app: Weak<ControlPlaneApp>,
    trust: Arc<TrustGate>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
}

/// 管理单宿主周期内远程网关热插拔启停与停机排空的控制器（实现 [`RemoteGatewayPort`]）。
pub struct HostRemoteGatewayController {
    signing_key: Arc<PlatformSigningKey>,
    blobs_dir: PathBuf,
    gateway_config: RemoteGatewayConfig,
    bindings: OnceLock<GatewayRuntimeBindings>,
    active: Mutex<Option<Arc<RunningRemoteGateway>>>,
    op_lock: tokio::sync::Mutex<()>,
}

impl fmt::Debug for HostRemoteGatewayController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let snap = self.current_status();
        f.debug_struct("HostRemoteGatewayController")
            .field("enabled", &snap.enabled)
            .field("listen_addr", &snap.listen_addr)
            .field("tls_mode", &snap.tls_mode)
            .field("active_remote_connections", &snap.active_remote_connections)
            .finish_non_exhaustive()
    }
}

impl HostRemoteGatewayController {
    /// 以宿主节点签名密钥、`blobs` 存储目录与网关运行期配置构造控制器（初始未启动监听）。
    #[must_use]
    pub fn new(
        signing_key: Arc<PlatformSigningKey>,
        blobs_dir: impl Into<PathBuf>,
        gateway_config: RemoteGatewayConfig,
    ) -> Self {
        Self {
            signing_key,
            blobs_dir: blobs_dir.into(),
            gateway_config,
            bindings: OnceLock::new(),
            active: Mutex::new(None),
            op_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// 绑定构造完成后的控制面运行时引用（仅在宿主装配阶段调用一次）。
    pub fn bind_runtime(
        &self,
        app: Weak<ControlPlaneApp>,
        trust: Arc<TrustGate>,
        registry: Arc<ConnectionRegistry>,
        shutdown_token: CancellationToken,
    ) {
        let _ = self.bindings.set(GatewayRuntimeBindings {
            app,
            trust,
            registry,
            shutdown_token,
        });
    }

    /// 宿主五步停机 Step 1：立即停止受理新远程连接。
    pub async fn stop_accepting(&self) {
        let running = self
            .active
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(Arc::clone));
        if let Some(gw) = running {
            gw.stop_accepting().await;
        }
    }

    /// 宿主五步停机 Step 2：排空并关闭活跃远程连接，释放绑定监听端口。
    pub async fn drain_and_close(&self, timeout: Duration) {
        let running = self.active.lock().ok().and_then(|mut guard| guard.take());
        if let Some(gw) = running {
            gw.shutdown_and_drain(timeout).await;
        }
    }

    /// 非阻塞立即取消全部监听与连接（供 `HeadlessHost::drop` 安全网使用）。
    pub fn cancel_now(&self) {
        if let Ok(mut guard) = self.active.lock()
            && let Some(gw) = guard.take()
        {
            gw.cancel_now();
        }
    }

    fn build_snapshot(gw: &RunningRemoteGateway) -> RemoteGatewayStatusSnapshot {
        RemoteGatewayStatusSnapshot {
            enabled: true,
            listen_addr: Some(gw.listen_addr().to_string()),
            tls_mode: Some(map_tls_mode(gw.mode())),
            tls_spki_fingerprint: Some(gw.spki_fingerprint_hex().to_owned()),
            active_remote_connections: gw.active_remote_connections(),
        }
    }
}

impl RemoteGatewayPort for HostRemoteGatewayController {
    fn current_status(&self) -> RemoteGatewayStatusSnapshot {
        self.active
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|gw| Self::build_snapshot(gw)))
            .unwrap_or_default()
    }

    fn enable(
        &self,
        req: RemoteEnableRequest,
    ) -> ControlBoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>>
    {
        Box::pin(async move {
            let Some(bindings) = self.bindings.get() else {
                return Err((
                    ContractErrorCategory::InternalUnavailable,
                    "宿主远程网关尚未完成运行时装配".to_owned(),
                ));
            };
            let Some(app) = bindings.app.upgrade() else {
                return Err((
                    ContractErrorCategory::InternalUnavailable,
                    "宿主控制面已停止运行".to_owned(),
                ));
            };

            let custom_pair = parse_custom_cert_pair(&req)?;
            let target_addr = parse_listen_addr(req.listen_addr.as_deref())?;

            let _op_guard = self.op_lock.lock().await;
            if let Some(existing) = self
                .active
                .lock()
                .ok()
                .and_then(|guard| guard.as_ref().map(Arc::clone))
            {
                let requested_explicit = req
                    .listen_addr
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                    || custom_pair.is_some();
                if requested_explicit {
                    return Err((
                        ContractErrorCategory::InvalidRequest,
                        "远程网关已处于开启状态，请先关闭后再更换监听地址或证书".to_owned(),
                    ));
                }
                return Ok(Self::build_snapshot(&existing));
            }

            let tls_materials = if let Some((cert_path, key_path)) = custom_pair {
                tokio::task::spawn_blocking(move || {
                    inspect_and_build_custom_tls_config(&cert_path, &key_path)
                })
                .await
                .map_err(|_| {
                    (
                        ContractErrorCategory::InternalUnavailable,
                        "自定义证书加载线程异常".to_owned(),
                    )
                })?
                .map_err(|err| (ContractErrorCategory::InvalidRequest, err))?
            } else {
                let signing_key = Arc::clone(&self.signing_key);
                let san_ip = non_unspecified_ip(target_addr.ip());
                tokio::task::spawn_blocking(move || {
                    let signer: Arc<dyn TlsIdentitySigner> =
                        Arc::new(PlatformTlsIdentitySigner::new(signing_key));
                    build_self_signed_tls_config(signer, san_ip)
                })
                .await
                .map_err(|_| {
                    (
                        ContractErrorCategory::InternalUnavailable,
                        "自签名 TLS 凭证装配线程异常".to_owned(),
                    )
                })?
                .map_err(|err| (ContractErrorCategory::InternalUnavailable, err))?
            };

            let backend = Arc::new(HostRemoteBackend::new(
                Arc::clone(&bindings.trust),
                app,
                Arc::clone(&bindings.registry),
                self.blobs_dir.clone(),
                bindings.shutdown_token.child_token(),
            ));

            let running = Arc::new(
                start_remote_gateway(target_addr, tls_materials, backend, self.gateway_config)
                    .await
                    .map_err(|err| (ContractErrorCategory::InvalidRequest, err))?,
            );

            let snap = Self::build_snapshot(&running);
            if let Ok(mut guard) = self.active.lock() {
                *guard = Some(running);
            }
            Ok(snap)
        })
    }

    fn disable(
        &self,
    ) -> ControlBoxFuture<'_, Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>>
    {
        Box::pin(async move {
            let _op_guard = self.op_lock.lock().await;
            let running = self.active.lock().ok().and_then(|mut guard| guard.take());
            if let Some(gw) = running {
                gw.shutdown_and_drain(Duration::from_secs(2)).await;
            }
            Ok(RemoteGatewayStatusSnapshot::default())
        })
    }
}

fn parse_custom_cert_pair(
    req: &RemoteEnableRequest,
) -> Result<Option<(PathBuf, PathBuf)>, (ContractErrorCategory, String)> {
    let cert = req
        .tls_cert_pem_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let key = req
        .tls_key_pem_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (cert, key) {
        (None, None) => Ok(None),
        (Some(c), Some(k)) => Ok(Some((
            Path::new(c).to_path_buf(),
            Path::new(k).to_path_buf(),
        ))),
        _ => Err((
            ContractErrorCategory::InvalidRequest,
            "自定义证书模式必须同时成对提供 tls_cert_pem_path 与 tls_key_pem_path".to_owned(),
        )),
    }
}

fn parse_listen_addr(raw: Option<&str>) -> Result<SocketAddr, (ContractErrorCategory, String)> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty());
    match trimmed {
        None => Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)),
        Some(text) => text.parse::<SocketAddr>().map_err(|err| {
            (
                ContractErrorCategory::InvalidRequest,
                format!("监听地址 '{text}' 不是合法 HOST:PORT：{err}"),
            )
        }),
    }
}

const fn non_unspecified_ip(ip: IpAddr) -> Option<IpAddr> {
    if ip.is_unspecified() { None } else { Some(ip) }
}

const fn map_tls_mode(mode: TlsProvisioningMode) -> RemoteTlsProvisioningModeWire {
    match mode {
        TlsProvisioningMode::SelfSignedSpkiPinned => {
            RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned
        }
        TlsProvisioningMode::CustomCertificate => RemoteTlsProvisioningModeWire::CustomCertificate,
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
