//! 桌面多节点远程客户端连接池（Direct TLS 1.3 Only + SPKI 固定 + 1A ES256 JWS + 2A 配对 + 方案 A+ 探活）。
//!
//! # 安全与协议红线
//! - 严格仅使用 TLS 1.3（`rustls::version::TLS13` + `ring` 后端）并对叶证书 SPKI 做常量时间比对；
//! - `WebSocketConfig` 对齐服务端 `256 KiB`（`MAX_CONTROL_FRAME_BYTES`）帧与消息硬上限；
//! - 严禁在本模块保存或向 IPC 透传 `pairingToken`、`pollToken`、设备私钥与 ES256 JWS 原文；
//! - 依据权威 `Welcome.nodeId` 严格拦截与当前本机宿主 `local_node_id` 相同的自连回环；
//! - 仅对 `network_unreachable` 执行有界退避重连，对 `tls_spki_mismatch`、`auth_rejected`、`self_loopback`、`protocol_incompatible` 停止重连计数恒为 `0`。

use std::collections::HashMap;
use std::net::IpAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    ClientFrame, ClientKind, ContractErrorCategory, DeviceAssertion, DisconnectReason, HelloFrame,
    MAX_CONTROL_FRAME_BYTES, PairingRequestStatusWire, ServerFrame,
};
use auriga_control_plane::ports::blob::StagedBlobInfo;
use auriga_platform::PlatformError;
use auriga_platform::keyvault::{
    KeyPurpose, KeyVaultPolicy, PlatformSigningKey, format_fingerprint_grouped, load_key_if_exists,
    load_or_init_key,
};
use auriga_platform::net_watch::{NetworkChangeSink, NetworkChangeWatcher};
use auriga_remote_gateway::{
    BLOB_ROUTE_PREFIX, PAIR_ROUTE_PATH, PAIR_ROUTE_PREFIX, RemoteBlobStagedOutcome,
    RemotePairingPollOutcome, RemotePairingSubmitOutcome, WS_ROUTE_PATH, extract_cert_spki_der,
    sha256_hex,
};
use auriga_transcript::{DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, validate_blob_id};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use http::{Method, Request, StatusCode, header};
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
#[allow(deprecated)]
use rustls::crypto::ring::default_provider;
use rustls::crypto::verify_tls13_signature;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::blob_read::{MAX_BLOB_RESPONSE_BYTES, sniff_safe_content_type_bytes};
use crate::desktop::attached_pipe::OptionalLocalClientSlot;
use crate::desktop::blob_protocol::BlobProtocolResponse;
use crate::desktop::client_config::{
    DesktopClientConfig, DesktopStartupMode, PersistedStartupMode, RemoteDisconnectCategory,
    RemoteNodeConnectionStatus, RemoteNodeSnapshot, SavedRemoteNode, load_desktop_client_config,
    save_desktop_client_config_atomic,
};
use crate::keyvault_adapter::{build_keyvault_policy, map_key_protection_level};
use crate::logging::{Redacted, redact_sensitive_text};

const PAIRING_CODE_PREFIX: &str = "auriga-pair:v1:";
const RECONNECT_BACKOFF_MS: &[u64] = &[200, 500, 1000, 2000, 5000];
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_RECENT_INBOUND_SKIP: Duration = Duration::from_secs(1);
const DEFAULT_REGULAR_PING_INTERVAL: Duration = Duration::from_secs(15);
const WALL_CLOCK_POLL_INTERVAL: Duration = Duration::from_secs(2);
const WALL_CLOCK_JUMP_THRESHOLD: Duration = Duration::from_secs(5);
const NETWORK_WATCH_DEBOUNCE: Duration = Duration::from_millis(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(1);

/// 桌面设备密钥初始化策略参数。
#[derive(Clone, Debug)]
pub struct DesktopDeviceKeyPolicy {
    /// 桌面数据目录（密钥槽位绑定根）。
    pub data_dir: std::path::PathBuf,
    /// 是否优先尝试硬件保护。
    pub prefer_hardware: bool,
    /// Linux 无可用密钥环时是否允许显式降级为 `0600` 文件。
    pub allow_linux_keyfile_fallback: bool,
    /// 测试用隔离命名空间。
    pub isolated_namespace: Option<String>,
}

impl DesktopDeviceKeyPolicy {
    /// 构建生产默认策略。
    #[must_use]
    pub fn for_data_dir(
        data_dir: impl Into<std::path::PathBuf>,
        allow_linux_keyfile_fallback: bool,
    ) -> Self {
        Self {
            data_dir: data_dir.into(),
            prefer_hardware: true,
            allow_linux_keyfile_fallback,
            isolated_namespace: None,
        }
    }

    fn to_platform_policy(&self) -> KeyVaultPolicy {
        build_keyvault_policy(
            &self.data_dir,
            self.prefer_hardware,
            self.allow_linux_keyfile_fallback,
            self.isolated_namespace.clone(),
        )
    }
}

/// 远程节点连接池行为参数（生产使用默认值，测试可按需缩短心跳周期或注入失败监听器）。
#[derive(Clone, Debug)]
pub struct RemotePoolOptions {
    /// 常规 WebSocket Ping 保活周期（默认 `15 s`）。
    pub regular_ping_interval: Duration,
    /// 短超时 Ping 探测超时（默认 `2 s`）。
    pub probe_timeout: Duration,
    /// 最近入站活动免探测抑制窗（默认 `1 s`）。
    pub probe_recent_skip: Duration,
    /// 测试可注入模拟网络监听初始化失败的错误，用于验证静默降级不阻塞启动。
    pub simulated_net_watch_error: Option<String>,
}

impl Default for RemotePoolOptions {
    fn default() -> Self {
        Self {
            regular_ping_interval: DEFAULT_REGULAR_PING_INTERVAL,
            probe_timeout: PROBE_TIMEOUT,
            probe_recent_skip: PROBE_RECENT_INBOUND_SKIP,
            simulated_net_watch_error: None,
        }
    }
}

/// 主窗口远程事件发射抽象（解耦 Tauri `AppHandle` 便于端到端测试）。
pub trait RemoteEventEmitter: Send + Sync + 'static {
    /// 定向向主窗口发射远程服务端协议控制帧。
    fn emit_remote_frame(&self, node_id: &str, frame: &ServerFrame);
    /// 定向向主窗口发射远程节点连接状态快照。
    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot);
}

/// 默认空事件发射器（供未挂载主窗口前的测试场景使用）。
#[derive(Debug, Default)]
pub struct NoopRemoteEventEmitter;

impl RemoteEventEmitter for NoopRemoteEventEmitter {
    fn emit_remote_frame(&self, _node_id: &str, _frame: &ServerFrame) {}

    fn emit_remote_node_state(&self, _snapshot: &RemoteNodeSnapshot) {}
}

/// 桌面设备脱敏公开身份信息（绝对不含私钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopDeviceIdentity {
    /// 派生设备标识（`node_...`）。
    pub device_id: String,
    /// 标准 Base64 编码 P-256 SPKI 公钥。
    pub public_key_b64: String,
    /// 生效密钥保护级别标识（`hardware_non_exportable` / `os_protected_user_store` / `degraded_key_file`）。
    pub protection_level: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPairingCodePayload {
    v: u32,
    url: String,
    node_id: String,
    spki_sha256: String,
    pairing_token: String,
    expires_at_ms: i64,
}

/// 解析且校验通过的 `auriga-pair:v1:` 配对码内部载体（含脱敏 `pairing_token`）。
#[derive(Clone, Debug)]
pub struct ParsedPairingCode {
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 规范化后的基础 `https://` / `wss://` 访问地址。
    pub url: String,
    /// 规范化 `HOST:PORT` authority（保留 IPv6 方括号形式如 `[::1]:9443`）。
    pub authority: String,
    /// TLS SNI / 校验用 `ServerName` 主机字符串（IPv6 已剥离方括号）。
    pub server_host: String,
    /// 64 位小写十六进制 SPKI SHA-256 指纹。
    pub spki_sha256: String,
    /// 4 字符分组展示 SPKI 指纹。
    pub spki_grouped_fingerprint: String,
    /// 短期高熵配对令牌（`Debug`/`Display` 恒打印 `[REDACTED]`）。
    pub pairing_token: Redacted<String>,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 返回给前端的脱敏配对码预览（物理不含 `pairingToken`）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCodePreview {
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 规范化目标访问地址。
    pub url: String,
    /// 64 位小写十六进制 SPKI 指纹。
    pub spki_sha256: String,
    /// 4 字符分组展示 SPKI 指纹。
    pub spki_grouped_fingerprint: String,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 提交 2A 配对后的脱敏响应（`pollToken` 仅存 Rust 内存，绝对不跨越 IPC）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSubmitView {
    /// 不透明本地轮询会话 ID。
    pub pairing_session_id: String,
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 远端分配的待审请求 ID。
    pub request_id: String,
    /// 当前审批状态（`pending`）。
    pub status: PairingRequestStatusWire,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 轮询 2A 配对状态的返回结果。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingPollView {
    /// 本地轮询会话 ID。
    pub pairing_session_id: String,
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 远端请求 ID。
    pub request_id: String,
    /// 当前状态（`pending` / `approved` / `rejected` / `expired`）。
    pub status: PairingRequestStatusWire,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
    /// 批准后自动写入配置并生成的远程节点快照（仅 `approved` 时返回）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<RemoteNodeSnapshot>,
}

/// 解析并严格校验 `auriga-pair:v1:` 配对码（支持 `https://` 主协议与 `wss://` 兼容，拒绝明文与非法格式）。
///
/// # Errors
///
/// 前缀、Base64、JSON 结构、协议方案（非 `https://`/`wss://`）、SPKI 格式或必要字段非法时返回脱敏错误。
pub fn parse_pairing_code(raw: &str) -> Result<ParsedPairingCode, String> {
    let trimmed = raw.trim();
    let Some(b64) = trimmed.strip_prefix(PAIRING_CODE_PREFIX) else {
        return Err("配对码前缀非法：必须以 `auriga-pair:v1:` 开头".to_owned());
    };
    if b64.is_empty() || b64.chars().any(char::is_whitespace) {
        return Err("配对码载荷为空或包含非法空白".to_owned());
    }
    let b64_clean = b64.trim_end_matches('=');
    let json_bytes = URL_SAFE_NO_PAD
        .decode(b64_clean)
        .map_err(|_| "配对码 Base64URL 解码失败".to_owned())?;
    let payload: RawPairingCodePayload =
        serde_json::from_slice(&json_bytes).map_err(|_| "配对码 JSON 结构非法".to_owned())?;

    if payload.v != 1 {
        return Err(format!("不支持的配对码版本：{}", payload.v));
    }
    let node_id = payload.node_id.trim().to_owned();
    if node_id.is_empty()
        || node_id.contains('/')
        || node_id.contains("..")
        || node_id.chars().any(char::is_whitespace)
    {
        return Err("配对码中的 nodeId 非法".to_owned());
    }
    let pairing_token = payload.pairing_token.trim().to_owned();
    if pairing_token.is_empty() {
        return Err("配对码缺少有效 pairingToken".to_owned());
    }
    let spki_sha256 = payload.spki_sha256.trim().to_ascii_lowercase();
    if spki_sha256.len() != 64 || !spki_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("配对码 SPKI 指纹必须为 64 位十六进制 SHA-256".to_owned());
    }

    let (canonical_url, authority, server_host) = parse_and_normalize_remote_url(&payload.url)?;
    let spki_grouped_fingerprint = format_fingerprint_grouped(&spki_sha256);

    Ok(ParsedPairingCode {
        node_id,
        url: canonical_url,
        authority,
        server_host,
        spki_sha256,
        spki_grouped_fingerprint,
        pairing_token: Redacted::new(pairing_token),
        expires_at_ms: payload.expires_at_ms,
    })
}

/// 校验并规范化远程节点访问 URL（仅接受 `https://` 与 `wss://`，拒绝明文、userinfo、query/fragment 与多余路径）。
///
/// 返回 `(canonical_https_url, authority_with_port, tls_server_host_without_brackets)`。
///
/// # Errors
///
/// URL 不符合上述安全要求时返回可读原因说明。
pub fn parse_and_normalize_remote_url(raw: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    let rest = if let Some(after) = trimmed.strip_prefix("https://") {
        after
    } else if let Some(after) = trimmed.strip_prefix("wss://") {
        after
    } else if trimmed.starts_with("http://") || trimmed.starts_with("ws://") {
        return Err("安全策略拒绝明文协议（仅允许 https:// 或 wss://）".to_owned());
    } else {
        return Err("远程地址必须以 https:// 或 wss:// 开头".to_owned());
    };

    if rest.contains('?') || rest.contains('#') {
        return Err("远程地址禁止包含 query 或 fragment".to_owned());
    }
    let authority_raw = match rest.find('/') {
        Some(idx) => {
            let trailing = &rest[idx..];
            if trailing != "/" {
                return Err("远程基础地址禁止包含额外子路径".to_owned());
            }
            &rest[..idx]
        }
        None => rest,
    };
    if authority_raw.is_empty()
        || authority_raw.contains('@')
        || authority_raw.chars().any(char::is_whitespace)
    {
        return Err("远程地址主机部分为空或包含禁止的认证信息/空白".to_owned());
    }

    let (host_bracketed, server_host, port) = split_authority(authority_raw)?;
    let canonical_authority = format!("{host_bracketed}:{port}");
    let canonical_url = format!("https://{canonical_authority}");
    Ok((canonical_url, canonical_authority, server_host))
}

fn split_authority(authority: &str) -> Result<(String, String, u16), String> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err("IPv6 地址缺少闭合方括号".to_owned());
        };
        let ipv6_inner = &after_open[..close_idx];
        let _: IpAddr = ipv6_inner
            .parse::<std::net::Ipv6Addr>()
            .map(IpAddr::V6)
            .map_err(|_| "非法的 IPv6 地址字面量".to_owned())?;
        let remainder = &after_open[close_idx + 1..];
        let port = if remainder.is_empty() {
            443
        } else if let Some(raw_port) = remainder.strip_prefix(':') {
            parse_valid_port(raw_port)?
        } else {
            return Err("IPv6 主机端口格式非法".to_owned());
        };
        return Ok((format!("[{ipv6_inner}]"), ipv6_inner.to_owned(), port));
    }

    if let Some((host_raw, port_raw)) = authority.rsplit_once(':') {
        if host_raw.contains(':') {
            return Err("未加方括号的 IPv6 地址格式非法".to_owned());
        }
        if host_raw.is_empty() {
            return Err("远程主机名不能为空".to_owned());
        }
        let port = parse_valid_port(port_raw)?;
        return Ok((host_raw.to_owned(), host_raw.to_owned(), port));
    }

    Ok((authority.to_owned(), authority.to_owned(), 443))
}

fn parse_valid_port(raw: &str) -> Result<u16, String> {
    let port = raw
        .parse::<u16>()
        .map_err(|_| format!("非法的端口号：`{raw}`"))?;
    if port == 0 {
        return Err("端口号不能为 0".to_owned());
    }
    Ok(port)
}

fn build_server_name(server_host: &str) -> Result<ServerName<'static>, String> {
    if let Ok(ip) = server_host.parse::<IpAddr>() {
        return Ok(ServerName::IpAddress(ip.into()));
    }
    ServerName::try_from(server_host.to_owned())
        .map_err(|err| format!("构造 TLS ServerName 失败：{err}"))
}

#[derive(Debug)]
struct SpkiPinnedVerifier {
    expected_spki_hex: String,
    spki_mismatched: AtomicBool,
}

impl SpkiPinnedVerifier {
    fn new(expected_spki_hex: &str) -> Self {
        Self {
            expected_spki_hex: expected_spki_hex.to_ascii_lowercase(),
            spki_mismatched: AtomicBool::new(false),
        }
    }

    fn was_spki_mismatch(&self) -> bool {
        self.spki_mismatched.load(Ordering::Acquire)
    }
}

impl ServerCertVerifier for SpkiPinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let spki_der = extract_cert_spki_der(end_entity.as_ref()).map_err(|_| {
            self.spki_mismatched.store(true, Ordering::Release);
            rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
        })?;
        let actual_hex = sha256_hex(&spki_der);
        if constant_time_bytes_eq(actual_hex.as_bytes(), self.expected_spki_hex.as_bytes()) {
            Ok(ServerCertVerified::assertion())
        } else {
            self.spki_mismatched.store(true, Ordering::Release);
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        #[allow(deprecated)]
        let algs = default_provider().signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, &algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::ED25519,
        ]
    }
}

fn build_tls13_pinned_client_config(
    expected_spki_hex: &str,
) -> Result<(Arc<ClientConfig>, Arc<SpkiPinnedVerifier>), String> {
    #[allow(deprecated)]
    let provider = Arc::new(default_provider());
    let verifier = Arc::new(SpkiPinnedVerifier::new(expected_spki_hex));
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|err| format!("配置客户端 TLS 1.3 Only 失败：{err}"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::clone(&verifier) as Arc<dyn ServerCertVerifier>)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok((Arc::new(cfg), verifier))
}

#[derive(Clone, Debug)]
enum ConnectFailure {
    SpkiMismatch(String),
    AuthRejected(String),
    ProtocolIncompatible(String),
    Network(String),
}

async fn connect_tls13_pinned(
    authority: &str,
    server_host: &str,
    expected_spki_hex: &str,
) -> Result<TlsStream<TcpStream>, ConnectFailure> {
    let (tls_cfg, verifier) =
        build_tls13_pinned_client_config(expected_spki_hex).map_err(ConnectFailure::Network)?;
    let server_name = build_server_name(server_host).map_err(ConnectFailure::Network)?;

    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(authority))
        .await
        .map_err(|_| ConnectFailure::Network(format!("连接 {authority} 超时")))?
        .map_err(|err| ConnectFailure::Network(format!("连接 {authority} 失败：{err}")))?;
    let _ = tcp.set_nodelay(true);

    let connector = TlsConnector::from(tls_cfg);
    match tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(err)) => {
            if verifier.was_spki_mismatch() {
                Err(ConnectFailure::SpkiMismatch(
                    "服务端 TLS 证书 SPKI 指纹与本地固定记录不匹配".to_owned(),
                ))
            } else {
                Err(ConnectFailure::Network(format!(
                    "Direct TLS 1.3 握手失败：{err}"
                )))
            }
        }
        Err(_) => Err(ConnectFailure::Network(
            "Direct TLS 1.3 握手超时".to_owned(),
        )),
    }
}

struct PairingSessionEntry {
    request_id: String,
    poll_token: Redacted<String>,
    node_id: String,
    label: String,
    url: String,
    authority: String,
    server_host: String,
    spki_sha256: String,
}

#[derive(Debug)]
enum NodeCommandControl {
    SendFrame(ClientFrame),
    ProbeNow,
}

struct ActiveNodeRuntime {
    cmd_tx: mpsc::Sender<NodeCommandControl>,
    cancel: CancellationToken,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
}

struct ManagedNodeEntry {
    saved: SavedRemoteNode,
    authority: String,
    server_host: String,
    status: RemoteNodeConnectionStatus,
    disconnect_category: Option<RemoteDisconnectCategory>,
    error_message: Option<String>,
    granted_scope: Option<String>,
    accepted_features: Vec<String>,
    auto_reconnect_attempts: u64,
    connection_generation: u64,
    desired_connected: bool,
    active: Option<ActiveNodeRuntime>,
    ping_sent_total: u64,
    reconnect_task_active: bool,
    task_cancel: CancellationToken,
}

impl ManagedNodeEntry {
    fn from_saved(saved: SavedRemoteNode) -> Result<Self, String> {
        let (canonical_url, authority, server_host) = parse_and_normalize_remote_url(&saved.url)?;
        let mut normalized = saved;
        normalized.url = canonical_url;
        normalized.spki_sha256 = normalized.spki_sha256.trim().to_ascii_lowercase();
        Ok(Self {
            saved: normalized,
            authority,
            server_host,
            status: RemoteNodeConnectionStatus::Disconnected,
            disconnect_category: None,
            error_message: None,
            granted_scope: None,
            accepted_features: Vec::new(),
            auto_reconnect_attempts: 0,
            connection_generation: 0,
            desired_connected: false,
            active: None,
            ping_sent_total: 0,
            reconnect_task_active: false,
            task_cancel: CancellationToken::new(),
        })
    }

    fn snapshot(&self) -> RemoteNodeSnapshot {
        RemoteNodeSnapshot {
            node_id: self.saved.node_id.clone(),
            label: self.saved.label.clone(),
            url: self.saved.url.clone(),
            spki_sha256: self.saved.spki_sha256.clone(),
            spki_grouped_fingerprint: format_fingerprint_grouped(&self.saved.spki_sha256),
            status: self.status,
            disconnect_category: self.disconnect_category,
            error_message: self.error_message.clone(),
            granted_scope: self.granted_scope.clone(),
            accepted_features: self.accepted_features.clone(),
            auto_reconnect_attempts: self.auto_reconnect_attempts,
            connection_generation: self.connection_generation,
            added_at_ms: self.saved.added_at_ms,
        }
    }
}

struct PoolNetWatchSink {
    probe_notify: Arc<Notify>,
}

impl NetworkChangeSink for PoolNetWatchSink {
    fn on_network_changed(&self) {
        self.probe_notify.notify_one();
    }
}

/// 桌面端多节点远程客户端池：管理设备身份、2A 配对、TLS 1.3 SPKI 固定长连接、方案 A+ 探活及安全 `Blob` 代理。
pub struct RemoteNodePool {
    data_dir: std::path::PathBuf,
    key_policy: DesktopDeviceKeyPolicy,
    options: RemotePoolOptions,
    local_slot: Arc<OptionalLocalClientSlot>,
    emitter: Arc<RwLock<Arc<dyn RemoteEventEmitter>>>,
    device_key: Mutex<Option<Arc<PlatformSigningKey>>>,
    device_key_error: Mutex<Option<String>>,
    nodes: Arc<Mutex<HashMap<String, ManagedNodeEntry>>>,
    pairing_sessions: Mutex<HashMap<String, PairingSessionEntry>>,
    pool_cancel: CancellationToken,
    probe_notify: Arc<Notify>,
    base_instant: Instant,
    wall_clock_state: Mutex<(SystemTime, Instant)>,
    net_watcher: Mutex<Option<NetworkChangeWatcher>>,
    rt: Mutex<Option<tokio::runtime::Runtime>>,
}

impl RemoteNodePool {
    /// 初始化桌面多节点连接池；若处于 `PendingModeChoice` 阶段，严禁提前创建设备密钥文件。
    #[must_use]
    pub fn new(
        data_dir: impl Into<std::path::PathBuf>,
        key_policy: DesktopDeviceKeyPolicy,
        local_slot: Arc<OptionalLocalClientSlot>,
        emitter: Arc<dyn RemoteEventEmitter>,
        startup_mode: DesktopStartupMode,
        initial_config: &DesktopClientConfig,
        options: &RemotePoolOptions,
    ) -> Arc<Self> {
        let data_dir = data_dir.into();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("auriga-remote-pool")
            .build()
            .ok();

        let mut initial_key = None;
        let mut initial_key_err = None;
        if startup_mode != DesktopStartupMode::PendingModeChoice {
            let p_policy = key_policy.to_platform_policy();
            match load_or_init_key(KeyPurpose::DesktopDevice, &p_policy) {
                Ok(k) => initial_key = Some(Arc::new(k)),
                Err(err) => {
                    let msg = redact_sensitive_text(&err.to_string());
                    tracing::warn!("初始化桌面设备密钥失败（不阻塞窗口启动）：{msg}");
                    initial_key_err = Some(msg);
                }
            }
        }

        let mut nodes_map = HashMap::new();
        for saved in &initial_config.remote_nodes {
            if let Ok(entry) = ManagedNodeEntry::from_saved(saved.clone()) {
                nodes_map.insert(entry.saved.node_id.clone(), entry);
            }
        }

        let pool_cancel = CancellationToken::new();
        let probe_notify = Arc::new(Notify::new());
        let now_sys = SystemTime::now();
        let now_mono = Instant::now();

        let pool = Arc::new(Self {
            data_dir,
            key_policy,
            options: options.clone(),
            local_slot,
            emitter: Arc::new(RwLock::new(emitter)),
            device_key: Mutex::new(initial_key),
            device_key_error: Mutex::new(initial_key_err),
            nodes: Arc::new(Mutex::new(nodes_map)),
            pairing_sessions: Mutex::new(HashMap::new()),
            pool_cancel,
            probe_notify: Arc::clone(&probe_notify),
            base_instant: now_mono,
            wall_clock_state: Mutex::new((now_sys, now_mono)),
            net_watcher: Mutex::new(None),
            rt: Mutex::new(rt),
        });

        pool.start_background_monitors(options);
        pool
    }

    fn start_background_monitors(self: &Arc<Self>, options: &RemotePoolOptions) {
        let sink = Arc::new(PoolNetWatchSink {
            probe_notify: Arc::clone(&self.probe_notify),
        });
        let watch_res = if let Some(sim_err) = &options.simulated_net_watch_error {
            NetworkChangeWatcher::start_with_backend_for_test(
                NETWORK_WATCH_DEBOUNCE,
                sink,
                Some(PlatformError::KeyVaultOperationFailed {
                    reason: sim_err.clone(),
                }),
            )
            .map(|(w, _)| w)
        } else {
            NetworkChangeWatcher::start(NETWORK_WATCH_DEBOUNCE, sink)
        };
        match watch_res {
            Ok(watcher) => {
                if let Ok(mut g) = self.net_watcher.lock() {
                    *g = Some(watcher);
                }
            }
            Err(err) => {
                let safe_msg = redact_sensitive_text(&err.to_string());
                tracing::warn!(
                    "系统网络路由变动监听器初始化失败，已自动降级为墙钟跳变与前台探测：{safe_msg}"
                );
            }
        }

        let rt_handle = self
            .rt
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.handle().clone()));
        if let Some(handle) = rt_handle {
            let pool_for_probe = Arc::downgrade(self);
            let cancel_for_probe = self.pool_cancel.clone();
            let notify_for_probe = Arc::clone(&self.probe_notify);
            handle.spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        () = cancel_for_probe.cancelled() => break,
                        () = notify_for_probe.notified() => {
                            if let Some(p) = pool_for_probe.upgrade() {
                                p.probe_all_connections();
                            } else {
                                break;
                            }
                        }
                    }
                }
            });

            let pool_for_clock = Arc::downgrade(self);
            let cancel_for_clock = self.pool_cancel.clone();
            handle.spawn(async move {
                let mut ticker = tokio::time::interval(WALL_CLOCK_POLL_INTERVAL);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        biased;
                        () = cancel_for_clock.cancelled() => break,
                        _ = ticker.tick() => {
                            if let Some(p) = pool_for_clock.upgrade() {
                                p.check_wall_clock_jump(SystemTime::now(), Instant::now());
                            } else {
                                break;
                            }
                        }
                    }
                }
            });
        }
    }

    /// 评估墙钟与单调时钟样本差：仅当正向跳变超过 `5s` 才触发休眠恢复探活；回拨仅重锚基线不误判。
    pub fn check_wall_clock_jump(&self, now_sys: SystemTime, now_mono: Instant) -> bool {
        let should_probe = {
            let mut guard = self
                .wall_clock_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (prev_sys, prev_mono) = *guard;
            *guard = (now_sys, now_mono);

            let d_mono = now_mono.saturating_duration_since(prev_mono);
            match now_sys.duration_since(prev_sys) {
                Ok(d_sys) => d_sys > d_mono.saturating_add(WALL_CLOCK_JUMP_THRESHOLD),
                // NTP 或系统校时导致时间回拨：只重新锚定基线，绝不 panic 或误触发探活。
                Err(_) => false,
            }
        };
        if should_probe {
            self.probe_all_connections();
        }
        should_probe
    }

    /// 替换运行期主窗口事件发射器（供 Tauri `setup` 完成后绑定真实窗口句柄）。
    pub fn set_event_emitter(&self, emitter: Arc<dyn RemoteEventEmitter>) {
        if let Ok(mut g) = self.emitter.write() {
            *g = emitter;
        }
    }

    fn emit_frame(&self, node_id: &str, frame: &ServerFrame) {
        if let Ok(g) = self.emitter.read() {
            g.emit_remote_frame(node_id, frame);
        }
    }

    fn emit_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        if let Ok(g) = self.emitter.read() {
            g.emit_remote_node_state(snapshot);
        }
    }

    /// 仅在已缓存或磁盘已存在（非 `PendingModeChoice` 时可按需）返回脱敏桌面设备身份；
    /// 若尚未初始化且 `init_if_missing == false`，绝不提前落盘创建密钥。
    pub fn desktop_identity_snapshot(
        &self,
        init_if_missing: bool,
    ) -> (Option<DesktopDeviceIdentity>, Option<String>) {
        if let Ok(g) = self.device_key.lock()
            && let Some(key) = g.as_ref()
        {
            return (Some(identity_from_key(key)), None);
        }
        if !init_if_missing {
            let p_policy = self.key_policy.to_platform_policy();
            match load_key_if_exists(KeyPurpose::DesktopDevice, &p_policy) {
                Ok(Some(k)) => {
                    let arc_k = Arc::new(k);
                    let id = identity_from_key(&arc_k);
                    if let Ok(mut g) = self.device_key.lock() {
                        *g = Some(arc_k);
                    }
                    return (Some(id), None);
                }
                Ok(None) => return (None, None),
                Err(err) => {
                    let msg = redact_sensitive_text(&err.to_string());
                    return (None, Some(msg));
                }
            }
        }
        match self.ensure_device_key() {
            Ok(k) => (Some(identity_from_key(&k)), None),
            Err(err) => (None, Some(err)),
        }
    }

    /// 懒加载或初始化桌面设备签名密钥。
    ///
    /// # Errors
    ///
    /// 系统密钥保管不可用（如 Linux 无密钥环且未授权降级）时返回脱敏错误。
    pub fn ensure_device_key(&self) -> Result<Arc<PlatformSigningKey>, String> {
        if let Ok(g) = self.device_key.lock()
            && let Some(k) = g.as_ref()
        {
            return Ok(Arc::clone(k));
        }
        let policy = self.key_policy.to_platform_policy();
        match load_or_init_key(KeyPurpose::DesktopDevice, &policy) {
            Ok(key) => {
                let arc_key = Arc::new(key);
                if let Ok(mut g) = self.device_key.lock() {
                    *g = Some(Arc::clone(&arc_key));
                }
                if let Ok(mut err_g) = self.device_key_error.lock() {
                    *err_g = None;
                }
                Ok(arc_key)
            }
            Err(err) => {
                let msg = redact_sensitive_text(&err.to_string());
                if let Ok(mut err_g) = self.device_key_error.lock() {
                    *err_g = Some(msg.clone());
                }
                Err(msg)
            }
        }
    }

    /// 返回当前全部已保存远程节点的最新状态快照列表（按 `nodeId` 升序排列）。
    #[must_use]
    pub fn list_nodes(&self) -> Vec<RemoteNodeSnapshot> {
        let mut out: Vec<RemoteNodeSnapshot> = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(ManagedNodeEntry::snapshot)
            .collect();
        out.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        out
    }

    /// 返回单个远程节点状态快照（测试与状态探测用）。
    #[must_use]
    pub fn node_snapshot(&self, node_id: &str) -> Option<RemoteNodeSnapshot> {
        self.nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(node_id)
            .map(ManagedNodeEntry::snapshot)
    }

    /// 查询指定节点测试观测用已发送 Ping 帧总计数。
    #[must_use]
    pub fn ping_sent_count(&self, node_id: &str) -> u64 {
        let guard = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = guard.get(node_id) else {
            return 0;
        };
        let active_count = entry
            .active
            .as_ref()
            .map_or(0, |a| a.ping_sent_count.load(Ordering::Acquire));
        entry.ping_sent_total.saturating_add(active_count)
    }

    /// 供 `DESK-013` 使用：测试可直连调用模拟外部路由脉冲触发单飞探活。
    #[must_use]
    pub fn test_network_sink_handle(self: &Arc<Self>) -> Arc<dyn NetworkChangeSink> {
        Arc::new(PoolNetWatchSink {
            probe_notify: Arc::clone(&self.probe_notify),
        })
    }

    /// 解析配对码并返回不含 `pairingToken` 的预览信息。
    ///
    /// # Errors
    ///
    /// 配对码非法、包含明文协议或 SPKI 格式错误时返回脱敏错误。
    pub fn preview_pairing_code(raw_code: &str) -> Result<PairingCodePreview, String> {
        let parsed = parse_pairing_code(raw_code)?;
        Ok(PairingCodePreview {
            node_id: parsed.node_id,
            url: parsed.url,
            spki_sha256: parsed.spki_sha256,
            spki_grouped_fingerprint: parsed.spki_grouped_fingerprint,
            expires_at_ms: parsed.expires_at_ms,
        })
    }

    /// 同步阻塞包装：提交 2A 配对请求并保存 `pollToken` 至 Rust 内存。
    ///
    /// # Errors
    ///
    /// 自连拦截、配对码非法、密钥初始化失败或远端拒绝提交时返回脱敏错误。
    pub fn submit_pairing(
        self: &Arc<Self>,
        raw_code: &str,
        label: Option<&str>,
    ) -> Result<PairingSubmitView, String> {
        self.block_on_pool(self.submit_pairing_async(raw_code, label))
    }

    /// 异步版本：向远端 `/api/access/v1/pair` 提交 2A 配对请求（严格遵守 `RemotePairingSubmitInput` 契约）。
    ///
    /// # Errors
    ///
    /// 同 [`Self::submit_pairing`]。
    pub async fn submit_pairing_async(
        self: &Arc<Self>,
        raw_code: &str,
        label: Option<&str>,
    ) -> Result<PairingSubmitView, String> {
        let parsed = parse_pairing_code(raw_code)?;
        if let Some(local_id) = self.local_slot.current_local_node_id()
            && local_id == parsed.node_id
        {
            return Err("self_loopback: 禁止将当前本机宿主添加为远程节点".to_owned());
        }

        let key = self.ensure_device_key()?;
        let device_id = key.metadata().derived_node_id.clone();
        let public_key_b64 = key.metadata().spki_b64.clone();

        let body_json = serde_json::json!({
            "pairingToken": parsed.pairing_token.expose_secret(),
            "deviceId": device_id,
            "role": "client",
            "publicKeyB64": public_key_b64,
        });
        let body_bytes =
            serde_json::to_vec(&body_json).map_err(|err| format!("序列化配对请求失败：{err}"))?;

        let (status, resp_bytes) = self
            .send_https_request(
                &parsed.authority,
                &parsed.server_host,
                &parsed.spki_sha256,
                Method::POST,
                PAIR_ROUTE_PATH,
                vec![(
                    header::CONTENT_TYPE.as_str().to_owned(),
                    "application/json".to_owned(),
                )],
                Bytes::from(body_bytes),
                1024 * 64,
            )
            .await
            .map_err(|err| connect_failure_message(&err))?;

        if status != StatusCode::ACCEPTED {
            return Err(format_remote_http_error(
                "提交配对请求被远端拒绝",
                status,
                &resp_bytes,
            ));
        }

        let outcome: RemotePairingSubmitOutcome = serde_json::from_slice(&resp_bytes)
            .map_err(|err| format!("解析远端配对响应失败：{err}"))?;

        let pairing_session_id = format!(
            "pair-{}-{}",
            std::process::id(),
            SEQ_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let clean_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| parsed.node_id.clone(), str::to_owned);

        let view = PairingSubmitView {
            pairing_session_id: pairing_session_id.clone(),
            node_id: parsed.node_id.clone(),
            request_id: outcome.request_id.clone(),
            status: outcome.status,
            expires_at_ms: outcome.expires_at_ms,
        };

        let entry = PairingSessionEntry {
            request_id: outcome.request_id,
            poll_token: Redacted::new(outcome.poll_token),
            node_id: parsed.node_id,
            label: clean_label,
            url: parsed.url,
            authority: parsed.authority,
            server_host: parsed.server_host,
            spki_sha256: parsed.spki_sha256,
        };
        self.pairing_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(pairing_session_id, entry);

        Ok(view)
    }

    /// 同步阻塞包装：轮询 2A 配对状态；批准后写入 `desktop_client.json` 并自动连入池。
    ///
    /// # Errors
    ///
    /// 轮询会话不存在、远端拒绝或配置文件持久化失败时返回脱敏错误。
    pub fn poll_pairing(
        self: &Arc<Self>,
        pairing_session_id: &str,
    ) -> Result<PairingPollView, String> {
        self.block_on_pool(self.poll_pairing_async(pairing_session_id))
    }

    /// 异步版本：轮询 2A 配对请求状态。
    ///
    /// # Errors
    ///
    /// 同 [`Self::poll_pairing`]。
    pub async fn poll_pairing_async(
        self: &Arc<Self>,
        pairing_session_id: &str,
    ) -> Result<PairingPollView, String> {
        let (request_id, poll_token, node_id, label, url, authority, server_host, spki_sha256) = {
            let guard = self
                .pairing_sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = guard.get(pairing_session_id) else {
                return Err("未找到对应的配对轮询会话（可能已失效或已结束）".to_owned());
            };
            (
                entry.request_id.clone(),
                entry.poll_token.expose_secret().clone(),
                entry.node_id.clone(),
                entry.label.clone(),
                entry.url.clone(),
                entry.authority.clone(),
                entry.server_host.clone(),
                entry.spki_sha256.clone(),
            )
        };

        let path = format!("{PAIR_ROUTE_PREFIX}{request_id}");
        let (status, resp_bytes) = self
            .send_https_request(
                &authority,
                &server_host,
                &spki_sha256,
                Method::GET,
                &path,
                vec![("x-auriga-poll-token".to_owned(), poll_token)],
                Bytes::new(),
                64 * 1024,
            )
            .await
            .map_err(|err| connect_failure_message(&err))?;

        if status != StatusCode::OK {
            if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND) {
                self.pairing_sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(pairing_session_id);
            }
            return Err(format_remote_http_error(
                "查询配对审批状态失败",
                status,
                &resp_bytes,
            ));
        }

        let poll_res: RemotePairingPollOutcome = serde_json::from_slice(&resp_bytes)
            .map_err(|err| format!("解析配对轮询响应失败：{err}"))?;

        if poll_res.status == PairingRequestStatusWire::Pending {
            return Ok(PairingPollView {
                pairing_session_id: pairing_session_id.to_owned(),
                node_id,
                request_id: poll_res.request_id,
                status: poll_res.status,
                expires_at_ms: poll_res.expires_at_ms,
                node: None,
            });
        }

        // 终态：立即清理内存中的 pollToken。
        self.pairing_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(pairing_session_id);

        if poll_res.status != PairingRequestStatusWire::Approved {
            return Ok(PairingPollView {
                pairing_session_id: pairing_session_id.to_owned(),
                node_id,
                request_id: poll_res.request_id,
                status: poll_res.status,
                expires_at_ms: poll_res.expires_at_ms,
                node: None,
            });
        }

        let saved = SavedRemoteNode {
            node_id: node_id.clone(),
            label,
            url,
            spki_sha256,
            added_at_ms: current_unix_ms(),
        };
        self.upsert_saved_node(&saved)?;
        let snapshot = self.connect_node_async(&node_id).await?;

        Ok(PairingPollView {
            pairing_session_id: pairing_session_id.to_owned(),
            node_id,
            request_id: poll_res.request_id,
            status: PairingRequestStatusWire::Approved,
            expires_at_ms: poll_res.expires_at_ms,
            node: Some(snapshot),
        })
    }

    /// 持久化新增或更新远端节点非敏感元数据，并写入内存节点表。
    ///
    /// # Errors
    ///
    /// URL 非法或写入 `desktop_client.json` 失败时返回错误。
    pub fn upsert_saved_node(&self, saved: &SavedRemoteNode) -> Result<(), String> {
        let entry = ManagedNodeEntry::from_saved(saved.clone())?;
        let mut cfg = load_desktop_client_config(&self.data_dir)?;
        if let Some(existing) = cfg
            .remote_nodes
            .iter_mut()
            .find(|n| n.node_id == entry.saved.node_id)
        {
            *existing = entry.saved.clone();
        } else {
            cfg.remote_nodes.push(entry.saved.clone());
        }
        save_desktop_client_config_atomic(&self.data_dir, &cfg)?;

        let mut nodes = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(prev) = nodes.get_mut(&entry.saved.node_id) {
            prev.saved = entry.saved;
            prev.authority = entry.authority;
            prev.server_host = entry.server_host;
        } else {
            nodes.insert(entry.saved.node_id.clone(), entry);
        }
        Ok(())
    }

    /// 启动并等待单个已保存远程节点完成 Direct TLS 1.3 + `Hello`/`Welcome` 首帧握手。
    ///
    /// # Errors
    ///
    /// 节点未知、自连回环、SPKI 固定不匹配、认证拒绝或网络不可达时返回可读分类错误。
    pub fn connect_node(self: &Arc<Self>, node_id: &str) -> Result<RemoteNodeSnapshot, String> {
        self.block_on_pool(self.connect_node_async(node_id))
    }

    /// 异步版本：建连指定远程节点并等待首帧握手完成。
    ///
    /// # Errors
    ///
    /// 同 [`Self::connect_node`]。
    pub async fn connect_node_async(
        self: &Arc<Self>,
        node_id: &str,
    ) -> Result<RemoteNodeSnapshot, String> {
        if let Some(local_id) = self.local_slot.current_local_node_id()
            && local_id == node_id
        {
            self.mark_self_loopback(node_id, "self_loopback: 目标节点与当前本机宿主一致，已拦截");
            return Err("self_loopback: 目标节点与当前本机宿主相同，禁止自连".to_owned());
        }

        let key = self.ensure_device_key()?;
        let (saved, authority, server_host, generation) = self.begin_connect_attempt(node_id)?;

        match self
            .open_and_handshake_ws(&saved, &authority, &server_host, &key)
            .await
        {
            Ok(opened) => {
                self.finalize_connected_node(node_id, &saved, generation, opened)
                    .await
            }
            Err(fail) => {
                let (cat, msg) = map_connect_failure(&fail);
                self.mark_disconnected_with_category(node_id, generation, cat, &msg, false);
                Err(msg)
            }
        }
    }

    fn begin_connect_attempt(
        &self,
        node_id: &str,
    ) -> Result<(SavedRemoteNode, String, String, u64), String> {
        let mut nodes = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = nodes.get_mut(node_id) else {
            return Err(format!("未知远程节点：{node_id}"));
        };
        entry.task_cancel.cancel();
        if let Some(active) = entry.active.take() {
            entry.ping_sent_total = entry
                .ping_sent_total
                .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
            active.cancel.cancel();
        }
        entry.task_cancel = CancellationToken::new();
        entry.desired_connected = true;
        entry.reconnect_task_active = false;
        entry.connection_generation = entry.connection_generation.saturating_add(1);
        entry.status = RemoteNodeConnectionStatus::Connecting;
        entry.disconnect_category = None;
        entry.error_message = None;
        let snap = entry.snapshot();
        self.emit_node_state(&snap);
        Ok((
            entry.saved.clone(),
            entry.authority.clone(),
            entry.server_host.clone(),
            entry.connection_generation,
        ))
    }

    async fn finalize_connected_node(
        self: &Arc<Self>,
        node_id: &str,
        saved: &SavedRemoteNode,
        generation: u64,
        opened: OpenedWsConnection,
    ) -> Result<RemoteNodeSnapshot, String> {
        let OpenedWsConnection {
            mut ws,
            welcome,
            active_cancel,
            cmd_tx,
            cmd_rx,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        } = opened;

        if welcome.node_id != saved.node_id {
            let _ = ws.close(None).await;
            let msg = format!(
                "auth_rejected: 远端 Welcome.nodeId ({}) 与预期 ({}) 不一致",
                welcome.node_id, saved.node_id
            );
            self.mark_disconnected_with_category(
                node_id,
                generation,
                RemoteDisconnectCategory::AuthRejected,
                &msg,
                false,
            );
            return Err(msg);
        }
        if let Some(local_id) = self.local_slot.current_local_node_id()
            && welcome.node_id == local_id
        {
            let _ = ws.close(None).await;
            let msg = "self_loopback: 远端 Welcome.nodeId 与当前本机宿主相同，已发送 Close 帧断开"
                .to_owned();
            self.mark_self_loopback(node_id, &msg);
            return Err(msg);
        }

        let scope_str = access_scope_to_str(welcome.granted_scope);
        let task_cancel = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return Err("节点在握手期间已被移除".to_owned());
            };
            if entry.connection_generation != generation {
                return Err("节点连接已被更新的重连任务取代".to_owned());
            }
            entry.status = RemoteNodeConnectionStatus::Connected;
            entry.disconnect_category = None;
            entry.error_message = None;
            entry.granted_scope = Some(scope_str.to_owned());
            entry.accepted_features = welcome.accepted_features;
            entry.active = Some(ActiveNodeRuntime {
                cmd_tx,
                cancel: active_cancel,
                last_inbound_ms: Arc::clone(&last_inbound_ms),
                probe_in_flight: Arc::clone(&probe_in_flight),
                ping_sent_count: Arc::clone(&ping_sent_count),
            });
            entry.task_cancel.clone()
        };

        let snap = self
            .node_snapshot(node_id)
            .ok_or_else(|| "节点已移除".to_owned())?;
        self.emit_node_state(&snap);

        self.spawn_ws_pump(
            Arc::clone(self),
            saved.node_id.clone(),
            generation,
            ws,
            cmd_rx,
            task_cancel,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        );
        Ok(snap)
    }

    /// 供池启动或测试触发自动重连（对全部已保存节点尝试建连）。
    pub fn connect_all_saved(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let pool = Arc::clone(self);
            if let Ok(g) = self.rt.lock()
                && let Some(rt) = g.as_ref()
            {
                rt.spawn(async move {
                    let _ = pool.connect_node_async(&id).await;
                });
            }
        }
    }

    /// 主动断开指定远程节点（停止自动重连并置为 `user_disconnected`）。
    pub fn disconnect_node(&self, node_id: &str) {
        let snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            entry.desired_connected = false;
            entry.reconnect_task_active = false;
            entry.connection_generation = entry.connection_generation.saturating_add(1);
            entry.task_cancel.cancel();
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                let tx = active.cmd_tx.clone();
                let cancel = active.cancel.clone();
                // 尽量通知底层泵发送 Close 帧后退出。
                drop(tx);
                cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(RemoteDisconnectCategory::UserDisconnected);
            entry.error_message = Some("用户已主动断开远程连接".to_owned());
            entry.snapshot()
        };
        self.emit_node_state(&snap);
    }

    /// 从客户端配置与连接池中移除指定远程节点并断开其传输句柄。
    ///
    /// # Errors
    ///
    /// 更新 `desktop_client.json` 失败时返回错误。
    pub fn remove_node(&self, node_id: &str) -> Result<(), String> {
        let removed_snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(mut entry) = nodes.remove(node_id) {
                entry.desired_connected = false;
                entry.task_cancel.cancel();
                if let Some(active) = entry.active.take() {
                    active.cancel.cancel();
                }
                Some(entry.snapshot())
            } else {
                None
            }
        };

        let mut cfg = load_desktop_client_config(&self.data_dir)?;
        let before = cfg.remote_nodes.len();
        cfg.remote_nodes.retain(|n| n.node_id != node_id);
        if cfg.remote_nodes.len() != before {
            save_desktop_client_config_atomic(&self.data_dir, &cfg)?;
        }

        if let Some(mut snap) = removed_snap {
            snap.status = RemoteNodeConnectionStatus::Disconnected;
            snap.disconnect_category = Some(RemoteDisconnectCategory::UserDisconnected);
            snap.error_message = Some("节点已移除".to_owned());
            self.emit_node_state(&snap);
        }
        Ok(())
    }

    /// 启用本机宿主后立即排查并踢除池内相同 `nodeId` 的自连远程连接（发送 WS Close 帧并停止重连）。
    pub fn disconnect_self_loopback(&self, local_node_id: &str) {
        self.mark_self_loopback(
            local_node_id,
            "self_loopback: 已启用同节点本机宿主，已踢除自连远程会话",
        );
    }

    fn mark_self_loopback(&self, node_id: &str, message: &str) {
        let maybe_snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            entry.desired_connected = false;
            entry.reconnect_task_active = false;
            entry.connection_generation = entry.connection_generation.saturating_add(1);
            entry.task_cancel.cancel();
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                active.cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(RemoteDisconnectCategory::SelfLoopback);
            entry.error_message = Some(message.to_owned());
            Some(entry.snapshot())
        };
        if let Some(snap) = maybe_snap {
            self.emit_node_state(&snap);
        }
    }

    /// 向指定已连接远程节点发送一条控制帧。
    ///
    /// # Errors
    ///
    /// 节点未就绪、未知或发送队列关闭时返回脱敏错误。
    pub fn send_frame(&self, node_id: &str, frame: ClientFrame) -> Result<(), String> {
        let tx = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get(node_id) else {
                return Err(format!("未知远程节点：{node_id}"));
            };
            if entry.status != RemoteNodeConnectionStatus::Connected {
                return Err(format!("远程节点 {node_id} 当前未连接"));
            }
            entry
                .active
                .as_ref()
                .map(|a| a.cmd_tx.clone())
                .ok_or_else(|| format!("远程节点 {node_id} 通道不可用"))?
        };
        tx.try_send(NodeCommandControl::SendFrame(frame))
            .map_err(|err| format!("发送远程控制帧失败：{err}"))
    }

    /// 方案 A+ 四源合一单飞探活：对全部处于 `Connected` 的远程连接发起短超时 `2s` Ping 探测。
    pub fn probe_all_connections(&self) {
        let now_rel_ms = self.relative_ms_now();
        let recent_skip_ms =
            u64::try_from(self.options.probe_recent_skip.as_millis()).unwrap_or(1000);

        let targets: Vec<mpsc::Sender<NodeCommandControl>> = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            nodes
                .values()
                .filter_map(|entry| {
                    if entry.status != RemoteNodeConnectionStatus::Connected {
                        return None;
                    }
                    let active = entry.active.as_ref()?;
                    let last_ms = active.last_inbound_ms.load(Ordering::Acquire);
                    if now_rel_ms.saturating_sub(last_ms) < recent_skip_ms {
                        return None;
                    }
                    if active.probe_in_flight.load(Ordering::Acquire) {
                        return None;
                    }
                    Some(active.cmd_tx.clone())
                })
                .collect()
        };

        for tx in targets {
            let _ = tx.try_send(NodeCommandControl::ProbeNow);
        }
    }

    /// 为远端节点代理 `auriga-blob` 下行读取（不写盘缓存、强制 MIME 白名单 + offset-0 魔数复检 + 2 MiB 流式上限）。
    pub fn fetch_blob_proxy(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        range: Option<&str>,
        main_origin: &str,
    ) -> BlobProtocolResponse {
        self.block_on_pool(self.fetch_blob_proxy_async(node_id, blob_id, range, main_origin))
    }

    /// 异步版本：`auriga-blob` 远端代理读取。
    pub async fn fetch_blob_proxy_async(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        range: Option<&str>,
        main_origin: &str,
    ) -> BlobProtocolResponse {
        let headers = blob_security_base_headers(main_origin);
        let (authority, server_host, spki_sha256, jws, device_id) =
            match self.prepare_blob_proxy_target(node_id, blob_id, headers.clone()) {
                Ok(target) => target,
                Err(early) => return early,
            };

        let mut req_headers = vec![
            (
                header::AUTHORIZATION.as_str().to_owned(),
                format!("Bearer {jws}"),
            ),
            ("x-auriga-device-id".to_owned(), device_id),
        ];
        if let Some(r) = range {
            req_headers.push((header::RANGE.as_str().to_owned(), r.to_owned()));
        }
        let path = format!("{BLOB_ROUTE_PREFIX}/{blob_id}");

        let resp = match self
            .send_https_request_detailed(
                &authority,
                &server_host,
                &spki_sha256,
                Method::GET,
                &path,
                req_headers,
                Bytes::new(),
                usize::try_from(MAX_BLOB_RESPONSE_BYTES).unwrap_or(2 * 1024 * 1024),
            )
            .await
        {
            Ok(r) => r,
            Err(RemoteHttpsError::PayloadTooLarge) => {
                return empty_blob_response(413, headers);
            }
            Err(RemoteHttpsError::Connect(ConnectFailure::SpkiMismatch(msg))) => {
                self.mark_node_failed_external(
                    node_id,
                    RemoteDisconnectCategory::TlsSpkiMismatch,
                    &msg,
                );
                return empty_blob_response(503, headers);
            }
            Err(RemoteHttpsError::Connect(_)) => {
                return empty_blob_response(503, headers);
            }
        };

        self.build_proxied_blob_response(node_id, headers, resp)
    }

    fn prepare_blob_proxy_target(
        &self,
        node_id: &str,
        blob_id: &str,
        headers: Vec<(&'static str, String)>,
    ) -> Result<(String, String, String, String, String), BlobProtocolResponse> {
        if validate_blob_id(blob_id).is_err() {
            return Err(empty_blob_response(400, headers));
        }
        let node_state = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            nodes.get(node_id).map(|entry| {
                (
                    entry.status,
                    entry.disconnect_category,
                    entry.authority.clone(),
                    entry.server_host.clone(),
                    entry.saved.spki_sha256.clone(),
                )
            })
        };
        let Some((status, disc_cat, authority, server_host, spki_sha256)) = node_state else {
            return Err(empty_blob_response(404, headers));
        };
        if disc_cat == Some(RemoteDisconnectCategory::AuthRejected) {
            return Err(empty_blob_response(403, headers));
        }
        if status != RemoteNodeConnectionStatus::Connected {
            return Err(empty_blob_response(503, headers));
        }
        let Ok(key) = self.ensure_device_key() else {
            return Err(empty_blob_response(403, headers));
        };
        let device_id = key.metadata().derived_node_id.clone();
        let Ok(jws) = sign_scoped_jws(&key, &device_id, node_id, &spki_sha256, "blob") else {
            return Err(empty_blob_response(500, headers));
        };
        Ok((authority, server_host, spki_sha256, jws, device_id))
    }

    fn build_proxied_blob_response(
        self: &Arc<Self>,
        node_id: &str,
        mut headers: Vec<(&'static str, String)>,
        resp: RemoteHttpsResponse,
    ) -> BlobProtocolResponse {
        match resp.status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                self.mark_node_failed_external(
                    node_id,
                    RemoteDisconnectCategory::AuthRejected,
                    "远端拒绝了 Blob 读取鉴权（设备可能已被撤销）",
                );
                empty_blob_response(403, headers)
            }
            StatusCode::NOT_FOUND => empty_blob_response(404, headers),
            StatusCode::PAYLOAD_TOO_LARGE => empty_blob_response(413, headers),
            StatusCode::RANGE_NOT_SATISFIABLE => {
                if let Some(cr) = resp.content_range {
                    headers.push(("Content-Range", cr));
                }
                empty_blob_response(416, headers)
            }
            StatusCode::OK | StatusCode::PARTIAL_CONTENT => {
                let code = resp.status.as_u16();
                let safe_mime = sanitize_proxied_blob_mime(
                    code,
                    resp.content_type.as_deref(),
                    resp.content_range.as_deref(),
                    &resp.body,
                );
                headers.push(("Content-Type", safe_mime));
                if let Some(cr) = resp.content_range {
                    headers.push(("Content-Range", cr));
                }
                BlobProtocolResponse {
                    status: code,
                    headers,
                    body: resp.body,
                }
            }
            _ => empty_blob_response(502, headers),
        }
    }

    /// 向上传到指定已连接远程节点的 `/api/access/v1/blobs` 暂存临时附件（`<= 16 MiB`）。
    ///
    /// # Errors
    ///
    /// 超限、节点未连接、鉴权拒绝或网络失败时返回脱敏错误。
    pub fn stage_remote_blob(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, String> {
        if bytes.len() > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
            return Err(format!(
                "临时附件字节数 {} 超过硬上限 {} 字节",
                bytes.len(),
                DEFAULT_MAX_EPHEMERAL_BLOB_BYTES
            ));
        }
        let body = Bytes::copy_from_slice(bytes);
        self.block_on_pool(self.stage_remote_blob_async(node_id, blob_id, media_type, body))
    }

    /// 异步版本：上传临时附件至远程节点。
    ///
    /// # Errors
    ///
    /// 同 [`Self::stage_remote_blob`]。
    pub async fn stage_remote_blob_async(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        media_type: &str,
        bytes: Bytes,
    ) -> Result<StagedBlobInfo, String> {
        if bytes.len() > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
            return Err(format!(
                "临时附件字节数 {} 超过硬上限 {} 字节",
                bytes.len(),
                DEFAULT_MAX_EPHEMERAL_BLOB_BYTES
            ));
        }
        validate_blob_id(blob_id).map_err(|err| format!("非法 blobId：{err}"))?;

        let (status, authority, server_host, spki_sha256) = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get(node_id) else {
                return Err(format!("未知远程节点：{node_id}"));
            };
            (
                entry.status,
                entry.authority.clone(),
                entry.server_host.clone(),
                entry.saved.spki_sha256.clone(),
            )
        };
        if status != RemoteNodeConnectionStatus::Connected {
            return Err(format!("远程节点 {node_id} 未连接，无法上传临时附件"));
        }

        let key = self.ensure_device_key()?;
        let device_id = key.metadata().derived_node_id.clone();
        let jws = sign_scoped_jws(&key, &device_id, node_id, &spki_sha256, "blob")?;

        let mut sha = Sha256::new();
        sha.update(&bytes);
        let sha256_hex_str = hex_lower(&sha.finalize());

        let (resp_status, resp_bytes) = self
            .send_https_request(
                &authority,
                &server_host,
                &spki_sha256,
                Method::POST,
                BLOB_ROUTE_PREFIX,
                vec![
                    (
                        header::AUTHORIZATION.as_str().to_owned(),
                        format!("Bearer {jws}"),
                    ),
                    ("x-auriga-device-id".to_owned(), device_id.clone()),
                    ("x-auriga-blob-id".to_owned(), blob_id.to_owned()),
                    (
                        header::CONTENT_TYPE.as_str().to_owned(),
                        media_type.to_owned(),
                    ),
                ],
                bytes,
                64 * 1024,
            )
            .await
            .map_err(|err| connect_failure_message(&err))?;

        if resp_status != StatusCode::CREATED {
            if matches!(
                resp_status,
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            ) {
                self.mark_node_failed_external(
                    node_id,
                    RemoteDisconnectCategory::AuthRejected,
                    "远端拒绝上传附件（未授权或设备已被撤销）",
                );
            }
            return Err(format_remote_http_error(
                "远端暂存临时附件失败",
                resp_status,
                &resp_bytes,
            ));
        }

        let staged: RemoteBlobStagedOutcome = serde_json::from_slice(&resp_bytes)
            .map_err(|err| format!("解析远端暂存响应失败：{err}"))?;

        Ok(StagedBlobInfo {
            blob_id: staged.blob_id,
            owner_client_id: format!("remote:{device_id}"),
            media_type: media_type.to_owned(),
            byte_len: staged.byte_len,
            sha256_hex: sha256_hex_str,
            is_ephemeral: true,
            expires_at_ms: Some(staged.expires_at_ms),
            root_session_id: None,
        })
    }

    /// 同步优雅停机：先撤销全部节点连接、停止网络监听器等待在途回调完成、最后关闭线程池。
    pub fn shutdown(&self) {
        self.pool_cancel.cancel();
        {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for entry in nodes.values_mut() {
                entry.desired_connected = false;
                entry.task_cancel.cancel();
                if let Some(active) = entry.active.take() {
                    active.cancel.cancel();
                }
            }
        }
        if let Some(watcher) = self
            .net_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            watcher.shutdown();
        }
        if let Some(rt) = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            if tokio::runtime::Handle::try_current().is_ok() {
                let _ = std::thread::Builder::new()
                    .name("auriga-pool-rt-shutdown".to_owned())
                    .spawn(move || {
                        rt.shutdown_timeout(Duration::from_secs(2));
                    })
                    .map(std::thread::JoinHandle::join);
            } else {
                rt.shutdown_timeout(Duration::from_secs(2));
            }
        }
    }

    fn relative_ms_now(&self) -> u64 {
        u64::try_from(self.base_instant.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn block_on_pool<F, T>(&self, fut: F) -> T
    where
        F: std::future::Future<Output = T>,
    {
        let handle = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or_else(
                || unreachable!("RemoteNodePool runtime 已停机"),
                |r| r.handle().clone(),
            );
        handle.block_on(fut)
    }

    async fn open_and_handshake_ws(
        &self,
        saved: &SavedRemoteNode,
        authority: &str,
        server_host: &str,
        key: &PlatformSigningKey,
    ) -> Result<OpenedWsConnection, ConnectFailure> {
        let tls_stream = connect_tls13_pinned(authority, server_host, &saved.spki_sha256).await?;

        let ws_url = format!("wss://{authority}{WS_ROUTE_PATH}");
        let request = ws_url
            .into_client_request()
            .map_err(|err| ConnectFailure::Network(format!("构造 WS 请求失败：{err}")))?;

        let mut ws_cfg = WebSocketConfig::default();
        ws_cfg.max_frame_size = Some(MAX_CONTROL_FRAME_BYTES);
        ws_cfg.max_message_size = Some(MAX_CONTROL_FRAME_BYTES);

        let (mut ws, _resp) = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio_tungstenite::client_async_with_config(request, tls_stream, Some(ws_cfg)),
        )
        .await
        .map_err(|_| ConnectFailure::Network("WS 升级握手超时".to_owned()))?
        .map_err(|err| match err {
            tokio_tungstenite::tungstenite::Error::Http(resp)
                if matches!(
                    resp.status(),
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
                ) =>
            {
                ConnectFailure::AuthRejected(format!("WS 握手鉴权被拒绝 (HTTP {})", resp.status()))
            }
            other => ConnectFailure::Network(format!("WS 升级失败：{other}")),
        })?;

        let device_id = &key.metadata().derived_node_id;
        let compact_jws = sign_scoped_jws(key, device_id, &saved.node_id, &saved.spki_sha256, "ws")
            .map_err(ConnectFailure::AuthRejected)?;

        let hello = HelloFrame::current(ClientKind::RemoteSessionClient);
        let hello_frame = ClientFrame::Hello {
            hello,
            device_assertion: Some(DeviceAssertion {
                device_id: device_id.clone(),
                compact_jws,
            }),
        };
        let hello_json = serde_json::to_string(&hello_frame)
            .map_err(|err| ConnectFailure::Network(format!("序列化 Hello 失败：{err}")))?;
        ws.send(Message::Text(hello_json.into()))
            .await
            .map_err(|err| ConnectFailure::Network(format!("发送首帧 Hello 失败：{err}")))?;

        // 等待服务端单次首帧 Welcome 或 Goodbye（限定 5s）。
        let welcome = tokio::time::timeout(CONNECT_TIMEOUT, async {
            loop {
                match ws.next().await {
                    Some(Ok(Message::Text(txt))) => {
                        let frame: ServerFrame =
                            serde_json::from_str(txt.as_str()).map_err(|err| {
                                ConnectFailure::ProtocolIncompatible(format!(
                                    "解析 Welcome 帧失败：{err}"
                                ))
                            })?;
                        return match frame {
                            ServerFrame::Welcome { welcome } => Ok(welcome),
                            ServerFrame::Goodbye { reason } => Err(map_goodbye_failure(reason)),
                            other => Err(ConnectFailure::ProtocolIncompatible(format!(
                                "首帧握手收到非 Welcome 帧：{other:?}"
                            ))),
                        };
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = ws.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => {
                        return Err(ConnectFailure::Network(
                            "首帧握手期间对端关闭连接".to_owned(),
                        ));
                    }
                    Some(Ok(Message::Binary(_) | Message::Frame(_))) => {
                        return Err(ConnectFailure::ProtocolIncompatible(
                            "首帧握手收到非法二进制帧".to_owned(),
                        ));
                    }
                    Some(Err(err)) => {
                        return Err(ConnectFailure::Network(format!(
                            "读取 Welcome 帧失败：{err}"
                        )));
                    }
                }
            }
        })
        .await
        .map_err(|_| ConnectFailure::Network("等待服务端 Welcome 握手超时".to_owned()))??;

        let active_cancel = CancellationToken::new();
        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let last_inbound_ms = Arc::new(AtomicU64::new(self.relative_ms_now()));
        let probe_in_flight = Arc::new(AtomicBool::new(false));
        let ping_sent_count = Arc::new(AtomicU64::new(0));

        Ok(OpenedWsConnection {
            ws,
            welcome,
            active_cancel,
            cmd_tx,
            cmd_rx,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_ws_pump(
        &self,
        pool: Arc<Self>,
        node_id: String,
        generation: u64,
        ws: tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
        cmd_rx: mpsc::Receiver<NodeCommandControl>,
        task_cancel: CancellationToken,
        last_inbound_ms: Arc<AtomicU64>,
        probe_in_flight: Arc<AtomicBool>,
        ping_sent_count: Arc<AtomicU64>,
    ) {
        let pool_cancel = self.pool_cancel.clone();
        let ping_interval = self
            .options
            .regular_ping_interval
            .max(Duration::from_millis(50));
        let probe_timeout = self.options.probe_timeout.max(Duration::from_millis(50));

        let Some(rt_handle) = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|r| r.handle().clone())
        else {
            return;
        };

        rt_handle.spawn(run_ws_pump_loop(
            pool,
            node_id,
            generation,
            ws,
            cmd_rx,
            pool_cancel,
            task_cancel,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
            ping_interval,
            probe_timeout,
        ));
    }

    fn mark_node_failed_external(
        self: &Arc<Self>,
        node_id: &str,
        category: RemoteDisconnectCategory,
        message: &str,
    ) {
        let conn_gen = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get(node_id) else {
                return;
            };
            entry.connection_generation
        };
        self.mark_disconnected_with_category(node_id, conn_gen, category, message, false);
    }

    fn mark_disconnected_with_category(
        self: &Arc<Self>,
        node_id: &str,
        generation: u64,
        category: RemoteDisconnectCategory,
        message: &str,
        schedule_retry_if_reachable: bool,
    ) {
        let clean_msg = redact_sensitive_text(message);
        let (maybe_snap, start_reconnect) = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            if entry.connection_generation != generation {
                return;
            }
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                active.cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(category);
            entry.error_message = Some(clean_msg);

            let can_retry = schedule_retry_if_reachable
                && category == RemoteDisconnectCategory::NetworkUnreachable
                && entry.desired_connected
                && !entry.reconnect_task_active;
            if !can_retry && category != RemoteDisconnectCategory::NetworkUnreachable {
                entry.desired_connected = false;
            }
            if can_retry {
                entry.reconnect_task_active = true;
            }
            (Some(entry.snapshot()), can_retry)
        };

        if let Some(snap) = maybe_snap {
            self.emit_node_state(&snap);
        }

        if start_reconnect {
            let pool = Arc::clone(self);
            let target_id = node_id.to_owned();
            if let Ok(g) = self.rt.lock()
                && let Some(rt) = g.as_ref()
            {
                rt.spawn(async move {
                    pool.run_reconnect_loop(target_id).await;
                });
            }
        }
    }

    async fn run_reconnect_loop(self: Arc<Self>, node_id: String) {
        let mut idx = 0_usize;
        loop {
            if self.pool_cancel.is_cancelled() {
                break;
            }
            let wait_ms = RECONNECT_BACKOFF_MS[idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
            idx = idx.saturating_add(1);

            tokio::select! {
                biased;
                () = self.pool_cancel.cancelled() => break,
                () = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
            }

            let should_continue = {
                let mut nodes = self
                    .nodes
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let Some(entry) = nodes.get_mut(&node_id) else {
                    break;
                };
                if !entry.desired_connected || entry.status == RemoteNodeConnectionStatus::Connected
                {
                    entry.reconnect_task_active = false;
                    false
                } else {
                    entry.auto_reconnect_attempts = entry.auto_reconnect_attempts.saturating_add(1);
                    true
                }
            };
            if !should_continue {
                break;
            }

            if self.connect_node_async(&node_id).await.is_ok() {
                if let Ok(mut nodes) = self.nodes.lock()
                    && let Some(entry) = nodes.get_mut(&node_id)
                {
                    entry.reconnect_task_active = false;
                }
                break;
            }

            // 如果建连尝试失败且已转为非 NetworkUnreachable（如 SPKI 不匹配或撤销），立即终止自动重连。
            let stop_now = {
                let mut nodes = self
                    .nodes
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                match nodes.get_mut(&node_id) {
                    Some(entry)
                        if entry.desired_connected
                            && entry.disconnect_category
                                == Some(RemoteDisconnectCategory::NetworkUnreachable) =>
                    {
                        false
                    }
                    Some(entry) => {
                        entry.reconnect_task_active = false;
                        true
                    }
                    None => true,
                }
            };
            if stop_now {
                break;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_https_request(
        &self,
        authority: &str,
        server_host: &str,
        spki_sha256: &str,
        method: Method,
        path: &str,
        extra_headers: Vec<(String, String)>,
        body: Bytes,
        max_resp_bytes: usize,
    ) -> Result<(StatusCode, Vec<u8>), ConnectFailure> {
        let detailed = self
            .send_https_request_detailed(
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
            Err(RemoteHttpsError::PayloadTooLarge) => {
                Ok((StatusCode::PAYLOAD_TOO_LARGE, Vec::new()))
            }
            Err(RemoteHttpsError::Connect(err)) => Err(err),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_https_request_detailed(
        &self,
        authority: &str,
        server_host: &str,
        spki_sha256: &str,
        method: Method,
        path: &str,
        extra_headers: Vec<(String, String)>,
        body: Bytes,
        max_resp_bytes: usize,
    ) -> Result<RemoteHttpsResponse, RemoteHttpsError> {
        let tls_stream = connect_tls13_pinned(authority, server_host, spki_sha256)
            .await
            .map_err(RemoteHttpsError::Connect)?;
        let io = TokioIo::new(tls_stream);
        let (mut sender, conn) =
            hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|err| {
                    RemoteHttpsError::Connect(ConnectFailure::Network(format!(
                        "HTTP/1.1 握手失败：{err}"
                    )))
                })?;
        tokio::spawn(async move {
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

        if let Some(cl_val) = resp.headers().get(header::CONTENT_LENGTH)
            && let Ok(cl_str) = cl_val.to_str()
            && let Ok(cl) = cl_str.trim().parse::<usize>()
            && cl > max_resp_bytes
        {
            return Err(RemoteHttpsError::PayloadTooLarge);
        }

        let mut incoming = resp.into_body();
        let mut out = Vec::new();
        while let Some(frame_res) = pin!(incoming.frame()).await {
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
}

impl Drop for RemoteNodePool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct RemoteHttpsResponse {
    status: StatusCode,
    content_type: Option<String>,
    content_range: Option<String>,
    body: Vec<u8>,
}

enum RemoteHttpsError {
    PayloadTooLarge,
    Connect(ConnectFailure),
}

fn identity_from_key(key: &PlatformSigningKey) -> DesktopDeviceIdentity {
    let meta = key.metadata();
    let level = match map_key_protection_level(meta.protection_level) {
        auriga_contract::KeyProtectionLevel::HardwareNonExportable => "hardware_non_exportable",
        auriga_contract::KeyProtectionLevel::OsProtectedUserStore => "os_protected_user_store",
        auriga_contract::KeyProtectionLevel::DegradedKeyFile => "degraded_key_file",
        auriga_contract::KeyProtectionLevel::Unknown => "unknown",
    };
    DesktopDeviceIdentity {
        device_id: meta.derived_node_id.clone(),
        public_key_b64: meta.spki_b64.clone(),
        protection_level: level.to_owned(),
    }
}

fn sign_scoped_jws(
    key: &PlatformSigningKey,
    device_id: &str,
    audience_node_id: &str,
    spki_hex: &str,
    scope: &str,
) -> Result<String, String> {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let seq = SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let jti = format!("jti-{}-{seq:08x}-{nanos:08x}", std::process::id());
    key.sign_jws_es256(
        device_id,
        audience_node_id,
        spki_hex,
        scope,
        now_secs,
        now_secs.saturating_add(60),
        &jti,
    )
    .map_err(|err| redact_sensitive_text(&err.to_string()))
}

fn access_scope_to_str(scope: auriga_contract::AccessScope) -> &'static str {
    match scope {
        auriga_contract::AccessScope::LocalOwner => "local_owner",
        auriga_contract::AccessScope::LocalAdmin => "local_admin",
        auriga_contract::AccessScope::RemoteClient => "remote_client",
        auriga_contract::AccessScope::RemoteNotifier => "remote_notifier",
        auriga_contract::AccessScope::Unknown => "unknown",
    }
}

fn map_goodbye_failure(reason: DisconnectReason) -> ConnectFailure {
    match reason {
        DisconnectReason::DeviceRevoked => ConnectFailure::AuthRejected(
            "auth_rejected: 设备授权已被撤销 (device_revoked)".to_owned(),
        ),
        DisconnectReason::RepairingInvalidated => ConnectFailure::AuthRejected(
            "auth_rejected: 配对代际已失效 (repairing_invalidated)".to_owned(),
        ),
        DisconnectReason::Unauthorized => ConnectFailure::AuthRejected(
            "auth_rejected: 远端拒绝设备鉴权 (unauthorized)".to_owned(),
        ),
        DisconnectReason::ProtocolIncompatible => ConnectFailure::ProtocolIncompatible(
            "protocol_incompatible: 通信协议版本与远端不兼容".to_owned(),
        ),
        DisconnectReason::HostShutdown => {
            ConnectFailure::Network("远程宿主已停机并关闭连接".to_owned())
        }
        DisconnectReason::HeartbeatTimeout | DisconnectReason::Unknown => {
            ConnectFailure::Network("远程控制通道心跳超时或已关闭".to_owned())
        }
    }
}

fn map_connect_failure(fail: &ConnectFailure) -> (RemoteDisconnectCategory, String) {
    match fail {
        ConnectFailure::SpkiMismatch(m) => (RemoteDisconnectCategory::TlsSpkiMismatch, m.clone()),
        ConnectFailure::AuthRejected(m) => (RemoteDisconnectCategory::AuthRejected, m.clone()),
        ConnectFailure::ProtocolIncompatible(m) => {
            (RemoteDisconnectCategory::ProtocolIncompatible, m.clone())
        }
        ConnectFailure::Network(m) => (RemoteDisconnectCategory::NetworkUnreachable, m.clone()),
    }
}

fn connect_failure_message(fail: &ConnectFailure) -> String {
    let (_, msg) = map_connect_failure(fail);
    redact_sensitive_text(&msg)
}

fn classify_ws_read_error(
    err: &tokio_tungstenite::tungstenite::Error,
) -> (RemoteDisconnectCategory, String, bool) {
    match err {
        tokio_tungstenite::tungstenite::Error::Capacity(cap) => (
            RemoteDisconnectCategory::ProtocolIncompatible,
            format!(
                "protocol_incompatible: 远端消息超过 {MAX_CONTROL_FRAME_BYTES} 字节硬上限 ({cap})"
            ),
            false,
        ),
        other => (
            RemoteDisconnectCategory::NetworkUnreachable,
            redact_sensitive_text(&format!("远程连接读取异常：{other}")),
            true,
        ),
    }
}

struct OpenedWsConnection {
    ws: tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
    welcome: auriga_contract::WelcomeFrame,
    active_cancel: CancellationToken,
    cmd_tx: mpsc::Sender<NodeCommandControl>,
    cmd_rx: mpsc::Receiver<NodeCommandControl>,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
}

fn empty_blob_response(status: u16, headers: Vec<(&'static str, String)>) -> BlobProtocolResponse {
    BlobProtocolResponse {
        status,
        headers,
        body: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_ws_pump_loop(
    pool: Arc<RemoteNodePool>,
    node_id: String,
    generation: u64,
    mut ws: tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
    mut cmd_rx: mpsc::Receiver<NodeCommandControl>,
    pool_cancel: CancellationToken,
    task_cancel: CancellationToken,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
    ping_interval: Duration,
    probe_timeout: Duration,
) {
    let mut ping_ticker =
        tokio::time::interval_at(tokio::time::Instant::now() + ping_interval, ping_interval);
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut probe_deadline: Option<tokio::time::Instant> = None;
    let mut disconnect_result: Option<(RemoteDisconnectCategory, String, bool)> = None;

    loop {
        tokio::select! {
            biased;
            () = pool_cancel.cancelled() => {
                let _ = ws.close(None).await;
                break;
            }
            () = task_cancel.cancelled() => {
                let _ = ws.close(None).await;
                break;
            }
            () = async {
                if let Some(dl) = probe_deadline {
                    tokio::time::sleep_until(dl).await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if probe_deadline.is_some() => {
                probe_in_flight.store(false, Ordering::Release);
                let _ = ws.close(None).await;
                disconnect_result = Some((
                    RemoteDisconnectCategory::NetworkUnreachable,
                    "远程连接心跳探活超时，判定为半开死连接".to_owned(),
                    true,
                ));
                break;
            }
            _ = ping_ticker.tick() => {
                if let Err(reason) = send_ping_if_idle(&mut ws, &mut probe_deadline, &probe_in_flight, &ping_sent_count, probe_timeout, "发送常规心跳 Ping 失败").await {
                    disconnect_result = Some(reason);
                    break;
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                match handle_ws_outbound_cmd(&mut ws, maybe_cmd, &mut probe_deadline, &probe_in_flight, &ping_sent_count, probe_timeout).await {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(reason) => {
                        disconnect_result = Some(reason);
                        break;
                    }
                }
            }
            maybe_in = ws.next() => {
                match handle_ws_inbound_msg(&pool, &node_id, &mut ws, maybe_in, &mut probe_deadline, &last_inbound_ms, &probe_in_flight).await {
                    Ok(()) => {}
                    Err(reason) => {
                        disconnect_result = Some(reason);
                        break;
                    }
                }
            }
        }
    }

    if let Some((cat, msg, should_retry)) = disconnect_result {
        pool.mark_disconnected_with_category(&node_id, generation, cat, &msg, should_retry);
    }
}

async fn send_ping_if_idle(
    ws: &mut tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
    probe_deadline: &mut Option<tokio::time::Instant>,
    probe_in_flight: &AtomicBool,
    ping_sent_count: &AtomicU64,
    probe_timeout: Duration,
    err_msg: &'static str,
) -> Result<(), (RemoteDisconnectCategory, String, bool)> {
    if probe_deadline.is_none() {
        if ws.send(Message::Ping(Bytes::new())).await.is_err() {
            return Err((
                RemoteDisconnectCategory::NetworkUnreachable,
                err_msg.to_owned(),
                true,
            ));
        }
        ping_sent_count.fetch_add(1, Ordering::AcqRel);
        probe_in_flight.store(true, Ordering::Release);
        *probe_deadline = Some(tokio::time::Instant::now() + probe_timeout);
    }
    Ok(())
}

async fn handle_ws_outbound_cmd(
    ws: &mut tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
    maybe_cmd: Option<NodeCommandControl>,
    probe_deadline: &mut Option<tokio::time::Instant>,
    probe_in_flight: &AtomicBool,
    ping_sent_count: &AtomicU64,
    probe_timeout: Duration,
) -> Result<bool, (RemoteDisconnectCategory, String, bool)> {
    match maybe_cmd {
        Some(NodeCommandControl::SendFrame(frame)) => {
            if let Ok(json) = serde_json::to_string(&frame)
                && ws.send(Message::Text(json.into())).await.is_err()
            {
                return Err((
                    RemoteDisconnectCategory::NetworkUnreachable,
                    "发送上行协议帧失败".to_owned(),
                    true,
                ));
            }
            Ok(true)
        }
        Some(NodeCommandControl::ProbeNow) => {
            send_ping_if_idle(
                ws,
                probe_deadline,
                probe_in_flight,
                ping_sent_count,
                probe_timeout,
                "发送探活 Ping 失败",
            )
            .await?;
            Ok(true)
        }
        None => {
            let _ = ws.close(None).await;
            Ok(false)
        }
    }
}

async fn handle_ws_inbound_msg(
    pool: &RemoteNodePool,
    node_id: &str,
    ws: &mut tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>,
    maybe_in: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    probe_deadline: &mut Option<tokio::time::Instant>,
    last_inbound_ms: &AtomicU64,
    probe_in_flight: &AtomicBool,
) -> Result<(), (RemoteDisconnectCategory, String, bool)> {
    match maybe_in {
        Some(Ok(Message::Text(txt))) => {
            last_inbound_ms.store(pool.relative_ms_now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            let Ok(frame) = serde_json::from_str::<ServerFrame>(txt.as_str()) else {
                return Err((
                    RemoteDisconnectCategory::ProtocolIncompatible,
                    "收到无法解析的服务端协议帧".to_owned(),
                    false,
                ));
            };
            pool.emit_frame(node_id, &frame);
            if let ServerFrame::Goodbye { reason } = frame {
                let fail = map_goodbye_failure(reason);
                let (cat, msg) = map_connect_failure(&fail);
                let should_retry = cat == RemoteDisconnectCategory::NetworkUnreachable;
                let _ = ws.close(None).await;
                return Err((cat, msg, should_retry));
            }
            Ok(())
        }
        Some(Ok(Message::Pong(_))) => {
            last_inbound_ms.store(pool.relative_ms_now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            Ok(())
        }
        Some(Ok(Message::Ping(p))) => {
            last_inbound_ms.store(pool.relative_ms_now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            if ws.send(Message::Pong(p)).await.is_err() {
                return Err((
                    RemoteDisconnectCategory::NetworkUnreachable,
                    "回复远程 Pong 失败".to_owned(),
                    true,
                ));
            }
            Ok(())
        }
        Some(Ok(Message::Binary(_))) => {
            let _ = ws.close(None).await;
            Err((
                RemoteDisconnectCategory::ProtocolIncompatible,
                "协议拒绝非文本控制帧".to_owned(),
                false,
            ))
        }
        Some(Ok(Message::Frame(_))) => Ok(()),
        Some(Ok(Message::Close(_))) | None => Err((
            RemoteDisconnectCategory::NetworkUnreachable,
            "远程节点连接已关闭".to_owned(),
            true,
        )),
        Some(Err(err)) => Err(classify_ws_read_error(&err)),
    }
}

fn format_remote_http_error(prefix: &str, status: StatusCode, body: &[u8]) -> String {
    #[derive(Deserialize)]
    struct ErrBody {
        error: Option<String>,
    }
    let detail = serde_json::from_slice::<ErrBody>(body)
        .ok()
        .and_then(|e| e.error)
        .unwrap_or_else(|| String::from_utf8_lossy(body).trim().to_owned());
    let clean = redact_sensitive_text(&detail);
    if clean.is_empty() {
        format!("{prefix} (HTTP {})", status.as_u16())
    } else {
        format!("{prefix} (HTTP {}): {clean}", status.as_u16())
    }
}

fn blob_security_base_headers(main_origin: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Cache-Control", "no-store".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Cross-Origin-Resource-Policy", "same-site".to_owned()),
        ("Access-Control-Allow-Origin", main_origin.to_owned()),
        ("Vary", "Origin".to_owned()),
        (
            "Access-Control-Expose-Headers",
            "Content-Range, Cache-Control, X-Content-Type-Options, Cross-Origin-Resource-Policy"
                .to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ]
}

/// 严格按白名单校验远端 Blob 响应的 `Content-Type`，对 `200` 与 `offset == 0` 的 `206` 执行字节魔数复检。
#[must_use]
pub fn sanitize_proxied_blob_mime(
    status: u16,
    declared_content_type: Option<&str>,
    content_range: Option<&str>,
    body: &[u8],
) -> String {
    let base_mime = declared_content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let safe_declared = match base_mime.as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "text/plain" => Some("text/plain; charset=utf-8"),
        "application/octet-stream" => Some("application/octet-stream"),
        _ => None,
    };

    let starts_at_zero = status == 200
        || (status == 206 && content_range.is_some_and(|cr| cr.trim().starts_with("bytes 0-")));

    if starts_at_zero {
        let sniffed = sniff_safe_content_type_bytes(body);
        match (safe_declared, sniffed) {
            (None | Some("text/plain; charset=utf-8"), _) => "text/plain; charset=utf-8".to_owned(),
            (Some(decl), snf) if decl == snf => decl.to_owned(),
            (Some(_), snf) => snf.to_owned(),
        }
    } else {
        safe_declared
            .unwrap_or("text/plain; charset=utf-8")
            .to_owned()
    }
}

fn constant_time_bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// 持久化更新桌面客户端 `startupMode`（供模式选择界面或开启本机按钮调用）。
///
/// # Errors
///
/// 读写或原子替换 `desktop_client.json` 失败时返回错误。
pub fn persist_startup_mode(
    data_dir: &std::path::Path,
    mode: PersistedStartupMode,
) -> Result<(), String> {
    let mut cfg = load_desktop_client_config(data_dir)?;
    cfg.startup_mode = Some(mode);
    save_desktop_client_config_atomic(data_dir, &cfg)
}

/// 检验本地权限范围异常归类辅助（透出给错误断言）。
#[must_use]
pub const fn is_auth_category(cat: ContractErrorCategory) -> bool {
    matches!(cat, ContractErrorCategory::Unauthorized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_accepts_https_wss_and_ipv6_and_rejects_plaintext_or_malformed() {
        let spki = "a1b2c3d4".repeat(8);
        let mk_code = |url: &str, spki_val: &str| {
            let json = serde_json::json!({
                "v": 1,
                "url": url,
                "nodeId": "node_remote_01",
                "spkiSha256": spki_val,
                "pairingToken": "tok_secret_value_1234",
                "expiresAtMs": 1_800_000_000_000_i64,
            });
            format!(
                "auriga-pair:v1:{}",
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json).expect("json"))
            )
        };

        let parsed_https =
            parse_pairing_code(&mk_code("https://[::1]:9443", &spki)).expect("https ipv6");
        assert_eq!(parsed_https.authority, "[::1]:9443");
        assert_eq!(parsed_https.server_host, "::1");
        assert_eq!(parsed_https.url, "https://[::1]:9443");
        assert_eq!(format!("{:?}", parsed_https.pairing_token), "[REDACTED]");

        let parsed_wss =
            parse_pairing_code(&mk_code("wss://100.64.0.12:8443", &spki)).expect("wss ipv4");
        assert_eq!(parsed_wss.authority, "100.64.0.12:8443");
        assert_eq!(parsed_wss.url, "https://100.64.0.12:8443");

        for bad_url in [
            "http://127.0.0.1:8080",
            "ws://127.0.0.1:8080",
            "https://user:pass@127.0.0.1:9443",
            "https://127.0.0.1:9443?foo=bar",
            "https://127.0.0.1:9443/extra",
        ] {
            assert!(
                parse_pairing_code(&mk_code(bad_url, &spki)).is_err(),
                "must reject {bad_url}"
            );
        }

        assert!(parse_pairing_code("invalid-prefix:123").is_err());
        assert!(parse_pairing_code(&mk_code("https://127.0.0.1:9443", "not-64-hex")).is_err());
    }

    #[test]
    fn sanitize_proxied_blob_mime_downgrades_svg_html_and_preserves_nonzero_offset_206_png() {
        assert_eq!(
            sanitize_proxied_blob_mime(200, Some("image/svg+xml"), None, b"<svg/>"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(200, Some("text/html"), None, b"<html><script/></html>"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(
                206,
                Some("image/png"),
                Some("bytes 8-127/256"),
                b"chunk_middle_bytes"
            ),
            "image/png"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(
                206,
                Some("image/png"),
                Some("bytes 0-63/256"),
                b"\x89PNG\r\n\x1a\nchunk0"
            ),
            "image/png"
        );
    }
}
