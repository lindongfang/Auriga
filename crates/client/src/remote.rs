//! 远程端固定公钥、升级与首帧校验。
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
pub type Socket = tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>;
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
pub async fn connect_tls13_pinned(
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
) -> Result<Connected<Socket>, ConnectFailure> {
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
    let json = serde_json::to_string(&first)
        .map_err(|_| ConnectFailure::ProtocolIncompatible("首帧编码失败".into()))?;
    if json.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(ConnectFailure::ProtocolIncompatible("首帧过大".into()));
    }
    tokio::time::timeout(CONNECT_TIMEOUT, ws.send(Message::Text(json.into())))
        .await
        .map_err(|_| ConnectFailure::Network("首帧发送超时".into()))?
        .map_err(|_| ConnectFailure::Network("发送失败".into()))?;
    let frame = tokio::time::timeout(CONNECT_TIMEOUT, receive(&mut ws))
        .await
        .map_err(|_| ConnectFailure::Network("握手超时".into()))??;
    match frame {
        ServerFrame::Welcome { welcome } => Connected::verify(ws, welcome, kind, Some(node))
            .map_err(ConnectFailure::ProtocolIncompatible),
        ServerFrame::Goodbye { reason } => Err(map_goodbye_failure(reason)),
        _ => Err(ConnectFailure::ProtocolIncompatible(
            "握手帧类型错误".into(),
        )),
    }
}
/// 主动关闭已握手通道，超过握手窗口后直接释放连接。
pub async fn close(mut ws: Socket) {
    let _ = tokio::time::timeout(CONNECT_TIMEOUT, ws.close(None)).await;
}

pub(crate) async fn receive(ws: &mut Socket) -> Result<ServerFrame, ConnectFailure> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(txt))) => {
                return serde_json::from_str(&txt)
                    .map_err(|_| ConnectFailure::ProtocolIncompatible("无效控制帧".into()));
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Binary(_) | Message::Frame(_))) => {
                return Err(ConnectFailure::ProtocolIncompatible("非法帧类型".into()));
            }
            _ => return Err(ConnectFailure::Network("连接中断".into())),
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
