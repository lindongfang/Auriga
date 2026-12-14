//! 远程端固定公钥、升级与首帧校验。
pub mod access;
pub mod https;
pub mod pump;
use crate::Connected;
use auriga_protocol::{
    ClientFrame, ClientKind, DeviceAssertion, DisconnectReason, FEATURE_ATTENTION_DIGEST_HPKE_V1,
    HelloFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame,
};
use der::{AnyRef, Encode as _, Reader as _, SliceReader, Tag, TagNumber};
use futures_util::{SinkExt as _, StreamExt as _};
use http::StatusCode;
use ring::digest::{SHA256, digest};
use std::{
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::net::TcpStream;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WS_ROUTE_PATH: &str = "/api/access/v1/ws";
#[cfg(not(test))]
type TransportIo = TlsStream<TcpStream>;
#[cfg(test)]
trait TestIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Sync + Unpin {}
#[cfg(test)]
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Sync + Unpin> TestIo for T {}
#[cfg(test)]
type TransportIo = Box<dyn TestIo>;
type Wire = tokio_tungstenite::WebSocketStream<TransportIo>;

/// 已握手的远程控制通道。读写中断后不得复用底层流。
pub struct RemoteConnection {
    inner: Option<Wire>,
}

/// 保留原类型名称，调用方通过连接方法收发协议帧。
pub type Socket = RemoteConnection;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
#[allow(deprecated)]
use rustls::crypto::ring::default_provider;
use rustls::crypto::verify_tls13_signature;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
fn extract_cert_spki_der(cert_der: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader =
        SliceReader::new(cert_der).map_err(|err| format!("解析 X.509 证书 DER 失败：{err}"))?;
    let spki_der = reader
        .sequence(|cert| {
            let spki_bytes = cert.sequence(|tbs| {
                // version [0] EXPLICIT Version DEFAULT v1
                if Tag::peek(tbs).ok()
                    == Some(Tag::ContextSpecific {
                        constructed: true,
                        number: TagNumber(0),
                    })
                {
                    let _version: AnyRef<'_> = tbs.decode()?;
                }
                let _serial: AnyRef<'_> = tbs.decode()?;
                let _sig_alg: AnyRef<'_> = tbs.decode()?;
                let _issuer: AnyRef<'_> = tbs.decode()?;
                let _validity: AnyRef<'_> = tbs.decode()?;
                let _subject: AnyRef<'_> = tbs.decode()?;
                let spki: AnyRef<'_> = tbs.decode()?;
                let encoded = spki.to_der()?;
                // 消费余下可选扩展字段，保证序列边界正确。
                while !tbs.is_finished() {
                    let _rest: AnyRef<'_> = tbs.decode()?;
                }
                Ok::<Vec<u8>, der::Error>(encoded)
            })?;
            let _sig_alg: AnyRef<'_> = cert.decode()?;
            let _sig_val: AnyRef<'_> = cert.decode()?;
            Ok(spki_bytes)
        })
        .map_err(|err: der::Error| format!("从 X.509 证书提取 SubjectPublicKeyInfo 失败：{err}"))?;
    if !reader.is_finished() {
        return Err("X.509 证书 DER 存在多余尾随字节".to_owned());
    }
    Ok(spki_der)
}

/// 计算 DER 字节流的 64 位小写十六进制 SHA-256 指纹。
#[must_use]
fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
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
pub enum ConnectFailure {
    SpkiMismatch(String),
    AuthRejected(String),
    ProtocolIncompatible(String),
    Network(String),
}

/// # Errors
/// 建连、握手或证书固定失败。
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

#[must_use]
pub fn map_goodbye_failure(reason: DisconnectReason) -> ConnectFailure {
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

/// 在固定公钥和升级成功后才请求签名。
/// # Errors
/// 连接、签名、握手或授权校验失败时关闭连接。
pub async fn connect(
    authority: &str,
    server_host: &str,
    pin: &str,
    node: &str,
    kind: ClientKind,
    sign: impl FnOnce() -> Option<DeviceAssertion>,
) -> Result<Connected<RemoteConnection>, ConnectFailure> {
    if !kind.is_known_remote() {
        return Err(ConnectFailure::AuthRejected("无效远程角色".into()));
    }
    let tls_stream = connect_tls13_pinned(authority, server_host, pin).await?;

    let ws_url = format!("wss://{authority}{WS_ROUTE_PATH}");
    let request = ws_url
        .into_client_request()
        .map_err(|err| ConnectFailure::Network(format!("构造 WS 请求失败：{err}")))?;

    let mut ws_cfg = WebSocketConfig::default();
    ws_cfg.max_frame_size = Some(MAX_CONTROL_FRAME_BYTES);
    ws_cfg.max_message_size = Some(MAX_CONTROL_FRAME_BYTES);

    let (mut ws, _resp) = tokio::time::timeout(CONNECT_TIMEOUT, {
        #[cfg(test)]
        let tls_stream = Box::new(tls_stream) as TransportIo;
        tokio_tungstenite::client_async_with_config(request, tls_stream, Some(ws_cfg))
    })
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
        _ => ConnectFailure::Network("WS 升级失败".into()),
    })?;

    let assertion = sign().ok_or_else(|| ConnectFailure::AuthRejected("设备签名失败".into()))?;
    let mut hello = HelloFrame::current(kind);
    if kind == ClientKind::RemoteNotifierRelay {
        hello
            .features
            .push(FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned());
    }
    let first = ClientFrame::Hello {
        hello,
        device_assertion: Some(assertion),
    };
    let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
    write_message(&mut ws, encode_wire(&first)?, deadline).await?;
    let frame = tokio::time::timeout_at(deadline, receive(&mut ws))
        .await
        .map_err(|_| ConnectFailure::Network("握手超时".into()))??;
    match frame {
        ServerFrame::Welcome { welcome } => Connected::verify(
            RemoteConnection { inner: Some(ws) },
            welcome,
            kind,
            Some(node),
        )
        .map_err(ConnectFailure::ProtocolIncompatible),
        ServerFrame::Goodbye { reason } => Err(map_goodbye_failure(reason)),
        _ => Err(ConnectFailure::ProtocolIncompatible(
            "握手帧类型错误".into(),
        )),
    }
}
/// 主动关闭，超时后释放流。
pub async fn close(ws: RemoteConnection) {
    ws.close().await;
}

impl RemoteConnection {
    /// # Errors
    /// 编码或上限检查失败时未发送。写入中断后执行结果未知。
    pub async fn send(&mut self, frame: &ClientFrame) -> Result<(), crate::Error> {
        let message = encode(frame).map_err(|_| crate::Error::NotSent)?;
        self.send_message(message).await
    }

    pub(super) async fn send_message(&mut self, message: Message) -> Result<(), crate::Error> {
        let mut ws = self.inner.take().ok_or(crate::Error::Closed)?;
        write_message(
            &mut ws,
            message,
            tokio::time::Instant::now() + CONNECT_TIMEOUT,
        )
        .await
        .map_err(|_| crate::Error::WriteInterrupted)?;
        self.inner = Some(ws);
        Ok(())
    }

    /// # Errors
    /// 连接中断或协议错误时释放连接。取消等待同样不能复用流。
    pub async fn receive(&mut self) -> Result<ServerFrame, ConnectFailure> {
        let mut ws = self
            .inner
            .take()
            .ok_or_else(|| ConnectFailure::Network("连接已关闭".into()))?;
        let frame = receive(&mut ws).await?;
        if matches!(frame, ServerFrame::Welcome { .. }) {
            return Err(ConnectFailure::ProtocolIncompatible("重复握手响应".into()));
        }
        if !matches!(frame, ServerFrame::Goodbye { .. }) {
            self.inner = Some(ws);
        }
        Ok(frame)
    }

    /// 仅等待有限时间完成关闭握手。
    pub async fn close(self) {
        if let Some(mut ws) = self.inner {
            let _ = tokio::time::timeout(CONNECT_TIMEOUT, ws.close(None)).await;
        }
    }
}

pub(super) fn encode(frame: &ClientFrame) -> Result<Message, ConnectFailure> {
    if matches!(frame, ClientFrame::Hello { .. }) {
        return Err(ConnectFailure::ProtocolIncompatible("连接已经握手".into()));
    }
    encode_wire(frame)
}

fn encode_wire(frame: &ClientFrame) -> Result<Message, ConnectFailure> {
    let json = serde_json::to_string(frame)
        .map_err(|_| ConnectFailure::ProtocolIncompatible("上行帧编码失败".into()))?;
    if json.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(ConnectFailure::ProtocolIncompatible("上行帧超限".into()));
    }
    Ok(Message::Text(json.into()))
}

async fn write_message<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    ws: &mut tokio_tungstenite::WebSocketStream<S>,
    message: Message,
    deadline: tokio::time::Instant,
) -> Result<(), ConnectFailure> {
    let end = deadline.min(tokio::time::Instant::now() + CONNECT_TIMEOUT);
    if tokio::time::Instant::now() >= end {
        return Err(ConnectFailure::Network("控制帧写入超时".into()));
    }
    tokio::time::timeout_at(end, ws.send(message))
        .await
        .map_err(|_| ConnectFailure::Network("控制帧写入超时".into()))?
        .map_err(|_| ConnectFailure::Network("控制帧写入中断".into()))
}

enum Inbound {
    Frame(Box<ServerFrame>),
    Ping(bytes::Bytes),
    Pong,
}

fn decode(
    input: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Result<Inbound, ConnectFailure> {
    use tokio_tungstenite::tungstenite::Error as WsError;
    match input {
        Some(Ok(Message::Text(txt))) if txt.len() <= MAX_CONTROL_FRAME_BYTES => {
            serde_json::from_str(&txt)
                .map(Inbound::Frame)
                .map_err(|_| ConnectFailure::ProtocolIncompatible("无效控制帧".into()))
        }
        Some(Ok(Message::Ping(bytes))) => Ok(Inbound::Ping(bytes)),
        Some(Ok(Message::Pong(_))) => Ok(Inbound::Pong),
        Some(Ok(Message::Close(_))) | None => Err(ConnectFailure::Network("远程连接关闭".into())),
        Some(Err(WsError::Protocol(
            tokio_tungstenite::tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
        ))) => Err(ConnectFailure::Network("远程连接中断".into())),
        Some(Ok(_) | Err(WsError::Capacity(_) | WsError::Utf8(_) | WsError::Protocol(_))) => Err(
            ConnectFailure::ProtocolIncompatible("远端控制帧非法或超限".into()),
        ),
        Some(Err(_)) => Err(ConnectFailure::Network("远程读取失败".into())),
    }
}

async fn receive<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    ws: &mut tokio_tungstenite::WebSocketStream<S>,
) -> Result<ServerFrame, ConnectFailure> {
    loop {
        match decode(ws.next().await)? {
            Inbound::Frame(frame) => return Ok(*frame),
            Inbound::Ping(data) => {
                write_message(
                    ws,
                    Message::Pong(data),
                    tokio::time::Instant::now() + CONNECT_TIMEOUT,
                )
                .await?;
            }
            Inbound::Pong => {}
        }
    }
}

/// 核验桌面选取的证书链和私钥，返回叶证书公钥指纹。
/// # Errors
/// 证书文件不可用、格式错误或密钥不匹配时拒绝。
pub fn inspect_certificate(
    cert_pem_path: &std::path::Path,
    key_pem_path: &std::path::Path,
) -> Result<String, String> {
    use rustls::{
        crypto::ring::sign::any_supported_type,
        pki_types::{PrivateKeyDer, pem::PemObject as _},
        sign::CertifiedKey,
    };
    use std::{fs::File, io::BufReader};
    let cert_file = File::open(cert_pem_path).map_err(|err| {
        format!(
            "读取 TLS 证书文件失败（{}）：{err}",
            cert_pem_path.display()
        )
    })?;
    let mut cert_reader = BufReader::new(cert_file);
    let cert_chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_reader_iter(&mut cert_reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| {
                "解析自定义 TLS PEM 证书链失败（请确认证书格式为有效的 X.509 PEM）".to_owned()
            })?;
    let Some(leaf_cert) = cert_chain.first() else {
        return Err("自定义 TLS PEM 证书链为空，至少需要一张叶证书".to_owned());
    };

    let key_file = File::open(key_pem_path)
        .map_err(|err| format!("读取 TLS 私钥文件失败（{}）：{err}", key_pem_path.display()))?;
    let mut key_reader = BufReader::new(key_file);
    let private_key: PrivateKeyDer<'static> = PrivateKeyDer::from_pem_reader(&mut key_reader)
        .map_err(|_| {
            "解析自定义 TLS PEM 私钥失败（仅支持 PKCS#8 / SEC1 / PKCS#1 PEM，且已拒绝暴露私钥正文）"
                .to_owned()
        })?;

    let signing_key = any_supported_type(&private_key)
        .map_err(|_| "自定义 TLS 私钥算法不受支持或已损坏".to_owned())?;
    let leaf_spki_der = extract_cert_spki_der(leaf_cert.as_ref())?;
    let spki_fingerprint_hex = sha256_hex(&leaf_spki_der);

    let certified = CertifiedKey::new(cert_chain, signing_key);
    certified
        .keys_match()
        .map_err(|_| "自定义 TLS 私钥与叶证书公钥不匹配".to_owned())?;

    Ok(spki_fingerprint_hex)
}
#[cfg(test)]
fn test_command() -> ClientFrame {
    ClientFrame::Command {
        request_id: "partial".into(),
        command: auriga_protocol::CommandPayload::SessionList(auriga_protocol::SessionListParams {
            include_archived: false,
        }),
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    use tokio::io::AsyncReadExt as _;
    use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

    async fn pair() -> (RemoteConnection, tokio::io::DuplexStream) {
        let (stream, peer) = tokio::io::duplex(1);
        let ws =
            WebSocketStream::from_raw_socket(Box::new(stream) as TransportIo, Role::Client, None)
                .await;
        (RemoteConnection { inner: Some(ws) }, peer)
    }

    #[tokio::test(start_paused = true)]
    async fn interrupted_commands_release_the_original_connection() {
        for mode in ["cancel", "disconnect", "timeout"] {
            let (mut conn, mut peer) = pair().await;
            let frame = test_command();
            let start = tokio::time::Instant::now();
            {
                let mut send = Box::pin(conn.send(&frame));
                tokio::select! {
                    result=&mut send=>panic!("early result {result:?}"),
                    header=peer.read_u8()=>assert_eq!(header.expect("partial")&15,1),
                }
                if mode == "disconnect" {
                    drop(peer);
                }
                if mode != "cancel" {
                    assert_eq!(send.await, Err(crate::Error::WriteInterrupted));
                    if mode == "timeout" {
                        assert_eq!(start.elapsed(), CONNECT_TIMEOUT);
                    }
                }
            }
            assert_eq!(conn.send(&frame).await, Err(crate::Error::Closed));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn blocked_close_is_bounded_and_idle_sdk_does_not_probe() {
        let (conn, mut peer) = pair().await;
        assert!(
            tokio::time::timeout(Duration::from_secs(120), peer.read_u8())
                .await
                .is_err()
        );
        let start = tokio::time::Instant::now();
        conn.close().await;
        assert_eq!(start.elapsed(), CONNECT_TIMEOUT);
        let mut bytes = Vec::new();
        peer.read_to_end(&mut bytes).await.expect("released");
        assert_eq!(bytes[0] & 15, 8);
    }
}
