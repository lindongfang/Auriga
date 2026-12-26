//! Milestone 4-2 远程纯协议网关、Direct TLS 1.3、`/blobs` 旁路、2A 配对窗口与脱敏全链路集成测试。
//!
//! 覆盖范围：`RMTG-001` ~ `RMTG-005`、`DAEM-017`、`DAEM-018`、`IVL-003`。

#[path = "m4_remote_gateway_and_tls/sideband.rs"]
mod sideband;
mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::control_port::ControlStore as _;
use auriga_node::test_support::device_cli::{
    approve_pending_with_role_and_terminal, approve_pending_with_terminal,
    list_pending_pairing_requests,
};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::remote_cli::{
    create_pairing_code, disable_remote, enable_remote_with_terminal, remote_status,
};
use auriga_node::test_support::{
    HeadlessHost, HeadlessHostConfig, LocalAdminRpcError, execute_local_admin_rpc_detailed,
};
use auriga_node::test_support::{
    RemoteGatewayConfig, RemotePairingPollOutcome, RemotePairingSubmitOutcome,
    extract_cert_spki_der, sha256_hex,
};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::keyvault::KeyVaultPolicy;
use auriga_protocol::{
    AccessScope, ApprovalCardStatus, ApprovalDecideParams, ClientFrame, ClientKind, CommandOutcome,
    CommandPayload, CommandResponse, ContractErrorCategory, DeviceAssertion, DisconnectReason,
    EmptyCommandParams, HelloFrame, PairingRequestDecideParams, PairingRequestStatusWire,
    PermissionDecisionInput, RemoteEnableParams, RemotePairingCodeParams, RemotePeerRole,
    RemoteTlsProvisioningModeWire, ServerFrame, SessionCreateParams, SessionListParams,
    SessionPromptParams, SessionRenameParams, SubscriptionTarget, TimelineItemKind, WatchState,
    WatchTopic, read_frame, write_frame,
};
use auriga_transcript_store::blob_file_path;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use http::{Method, Request};
use http_body_util::{BodyExt as _, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use p256::SecretKey;
use p256::ecdsa::signature::hazmat::PrehashSigner as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::EncodePrivateKey as _;
use p256::pkcs8::EncodePublicKey as _;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::verify_tls13_signature;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tracing_subscriber::layer::SubscriberExt as _;

use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, mock_harness_registry,
};

fn auri_bin_path() -> PathBufWrapper {
    PathBufWrapper(std::path::PathBuf::from(env!("CARGO_BIN_EXE_auri")))
}

struct PathBufWrapper(std::path::PathBuf);

fn build_test_paths(tmp: &TempTestDir) -> HostPaths {
    HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("host paths")
}

fn new_host_config(paths: HostPaths, ns: &str) -> HeadlessHostConfig {
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(ns.to_owned());
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg
}

fn current_unix_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
    .unwrap_or(i64::MAX)
}

fn generate_p256_device_material(seed_byte: u8) -> (SigningKey, String, String) {
    let mut seed = [seed_byte; 32];
    seed[0] = seed_byte.wrapping_add(3).max(1);
    let secret = SecretKey::from_slice(&seed).expect("valid p256 seed");
    let spki_doc = secret.public_key().to_public_key_der().expect("spki der");
    let spki_b64 = STANDARD.encode(spki_doc.as_bytes());
    let pkcs8_der = secret.to_pkcs8_der().expect("pkcs8 der");
    let pkcs8_b64 = STANDARD.encode(pkcs8_der.as_bytes());
    let pkcs8_pem = format!("-----BEGIN PRIVATE KEY-----\n{pkcs8_b64}\n-----END PRIVATE KEY-----");
    (SigningKey::from(secret), spki_b64, pkcs8_pem)
}

#[allow(clippy::too_many_arguments)]
fn sign_device_es256_jws(
    signing_key: &SigningKey,
    device_id: &str,
    node_id: &str,
    tls_spki_hex: &str,
    iat: i64,
    exp: i64,
    jti: &str,
    scope: &str,
) -> String {
    let header_json =
        serde_json::to_vec(&json!({ "alg": "ES256", "typ": "auriga-device+jwt" })).expect("hdr");
    let claims_json = serde_json::to_vec(&json!({
        "iss": device_id,
        "aud": node_id,
        "spki": tls_spki_hex,
        "iat": iat,
        "exp": exp,
        "jti": jti,
        "scope": scope,
    }))
    .expect("claims");

    let h_b64 = URL_SAFE_NO_PAD.encode(header_json);
    let p_b64 = URL_SAFE_NO_PAD.encode(claims_json);
    let signing_input = format!("{h_b64}.{p_b64}");
    let digest = Sha256::digest(signing_input.as_bytes());
    let sig: Signature = signing_key.sign_prehash(&digest).expect("sign");
    let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
    format!("{signing_input}.{s_b64}")
}

/// 严格 TLS 1.3 + SPKI SHA-256 指纹固定服务端证书核验器（不依赖系统信任根）。
#[derive(Debug)]
struct SpkiPinnedVerifier {
    expected_spki_hex: String,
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
        let spki = extract_cert_spki_der(end_entity.as_ref()).map_err(|_| {
            rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
        })?;
        if sha256_hex(&spki) == self.expected_spki_hex {
            Ok(ServerCertVerified::assertion())
        } else {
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
        let algs = rustls::crypto::ring::default_provider().signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, &algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PSS_SHA256,
        ]
    }
}

fn build_tls13_pinned_connector(expected_spki_hex: &str) -> TlsConnector {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls 1.3 client config")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SpkiPinnedVerifier {
            expected_spki_hex: expected_spki_hex.to_owned(),
        }))
        .with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

async fn connect_tls13_pinned(
    addr: SocketAddr,
    expected_spki_hex: &str,
) -> Result<TlsStream<TcpStream>, String> {
    let tcp = TcpStream::connect(addr)
        .await
        .map_err(|e| format!("tcp connect failed: {e}"))?;
    let connector = build_tls13_pinned_connector(expected_spki_hex);
    let server_name = ServerName::try_from("localhost").expect("localhost");
    connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| format!("tls 1.3 handshake failed: {e}"))
}

async fn connect_remote_wss(
    addr: SocketAddr,
    expected_spki_hex: &str,
) -> Result<WebSocketStream<TlsStream<TcpStream>>, String> {
    let tls = connect_tls13_pinned(addr, expected_spki_hex).await?;
    let (ws, _resp) = tokio_tungstenite::client_async("wss://localhost/api/access/v1/ws", tls)
        .await
        .map_err(|e| format!("ws upgrade failed: {e}"))?;
    Ok(ws)
}

async fn ws_send_frame(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    frame: &ClientFrame,
) -> Result<(), String> {
    let json_text = serde_json::to_string(frame).map_err(|e| e.to_string())?;
    ws.send(Message::Text(json_text.into()))
        .await
        .map_err(|e| format!("ws send failed: {e}"))
}

async fn ws_recv_server_frame(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    timeout: Duration,
) -> Option<ServerFrame> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return None;
        }
        let next = tokio::time::timeout(deadline - now, ws.next()).await.ok()?;
        match next {
            Some(Ok(Message::Text(text))) => {
                if let Ok(frame) = serde_json::from_str::<ServerFrame>(text.as_str()) {
                    return Some(frame);
                }
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            _ => return None,
        }
    }
}

async fn http_remote_call(
    addr: SocketAddr,
    expected_spki_hex: &str,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, http::HeaderMap, Vec<u8>) {
    let tls = connect_tls13_pinned(addr, expected_spki_hex)
        .await
        .expect("tls for http");
    let (mut sender, conn) = http1::handshake(TokioIo::new(tls))
        .await
        .expect("http1 handshake");
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(http::header::HOST, "localhost");
    for &(k, v) in headers {
        builder = builder.header(k, v);
    }
    let req = builder
        .body(Full::new(Bytes::from(body)))
        .expect("build http req");
    let resp = sender.send_request(req).await.expect("send http req");
    let status = resp.status().as_u16();
    let resp_headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec();
    (status, resp_headers, bytes)
}

async fn enable_gateway_via_owner(
    owner: &mut InProcessProtocolClient,
    params: RemoteEnableParams,
) -> (SocketAddr, String, RemoteTlsProvisioningModeWire) {
    let CommandResponse::RemoteEnable(res) = owner
        .send_command(CommandPayload::RemoteEnable(params))
        .await
        .expect("enable remote gateway")
    else {
        panic!("expected RemoteEnable response");
    };
    assert!(res.enabled);
    let addr: SocketAddr = res
        .listen_addr
        .expect("listen addr")
        .parse()
        .expect("socket addr");
    let spki = res.tls_spki_fingerprint.expect("spki");
    let mode = res.tls_mode.expect("tls mode");
    (addr, spki, mode)
}

async fn approve_device_via_owner(
    owner: &mut InProcessProtocolClient,
    device_id: &str,
    role: RemotePeerRole,
    spki_b64: &str,
) {
    let CommandResponse::DeviceApprove(_) = owner
        .send_command(CommandPayload::DeviceApprove(
            auriga_protocol::DeviceApproveParams {
                device_id: device_id.to_owned(),
                role,
                public_key_b64: spki_b64.to_owned(),
            },
        ))
        .await
        .expect("approve device via owner")
    else {
        panic!("expected DeviceApprove response");
    };
}

fn der_to_pem(label: &str, der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    let _ = writeln!(out, "-----END {label}-----");
    out
}

fn write_custom_self_signed_pem_pair(
    dir: &Path,
) -> (std::path::PathBuf, std::path::PathBuf, String, String) {
    let mut params = CertificateParams::new(vec!["localhost".to_owned()]).expect("params");
    params
        .subject_alt_names
        .push(rcgen::SanType::IpAddress(std::net::IpAddr::V4(
            std::net::Ipv4Addr::LOCALHOST,
        )));
    let kp = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).expect("generate keypair");
    let cert = params.self_signed(&kp).expect("self signed cert");
    let spki_der = extract_cert_spki_der(cert.der().as_ref()).expect("extract spki");
    let spki_hex = sha256_hex(&spki_der);
    let cert_pem = der_to_pem("CERTIFICATE", cert.der().as_ref());
    let key_pem = der_to_pem("PRIVATE KEY", &kp.serialize_der());
    let cert_path = dir.join("custom-cert.pem");
    let key_path = dir.join("custom-key.pem");
    fs::write(&cert_path, cert_pem).expect("write cert pem");
    fs::write(&key_path, &key_pem).expect("write key pem");
    (cert_path, key_path, spki_hex, key_pem)
}

fn build_masked_ws_text_frame(payload: &[u8]) -> Vec<u8> {
    let mask = [0x11_u8, 0x22, 0x33, 0x44];
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x81);
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | u8::try_from(len).expect("len < 126"));
    } else if len <= 65535 {
        out.push(0x80 | 0x7E);
        out.extend_from_slice(&u16::try_from(len).expect("u16").to_be_bytes());
    } else {
        out.push(0x80 | 0x7F);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (i, b) in payload.iter().enumerate() {
        out.push(b ^ mask[i % 4]);
    }
    out
}

async fn read_silent_ws_until_goodbye(tls: &mut TlsStream<TcpStream>) -> ServerFrame {
    let mut buf = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Some((opcode, payload_len, header_len)) = try_peek_server_ws_frame(&buf)
            && buf.len() >= header_len + payload_len
        {
            let frame_bytes = buf[header_len..header_len + payload_len].to_vec();
            buf.drain(..header_len + payload_len);
            if opcode == 0x01
                && let Ok(frame) = serde_json::from_slice::<ServerFrame>(&frame_bytes)
                && matches!(frame, ServerFrame::Goodbye { .. })
            {
                return frame;
            }
            continue;
        }
        let mut tmp = [0_u8; 2048];
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for HeartbeatTimeout Goodbye"
        );
        let n = tokio::time::timeout(remaining, tls.read(&mut tmp))
            .await
            .expect("read timeout")
            .expect("tls read");
        assert!(n > 0, "eof before receiving HeartbeatTimeout Goodbye");
        buf.extend_from_slice(&tmp[..n]);
    }
}

fn try_peek_server_ws_frame(buf: &[u8]) -> Option<(u8, usize, usize)> {
    if buf.len() < 2 {
        return None;
    }
    let opcode = buf[0] & 0x0F;
    let len_byte = buf[1] & 0x7F;
    let (payload_len, header_len) = match len_byte {
        0..=125 => (usize::from(len_byte), 2),
        126 => {
            if buf.len() < 4 {
                return None;
            }
            let n = u16::from_be_bytes([buf[2], buf[3]]);
            (usize::from(n), 4)
        }
        _ => {
            if buf.len() < 10 {
                return None;
            }
            let n = u64::from_be_bytes(buf[2..10].try_into().ok()?);
            (usize::try_from(n).ok()?, 10)
        }
    };
    Some((opcode, payload_len, header_len))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rmtg_001_lifecycle_tls13_only_custom_cert_and_spki_pinning() {
    let tmp = TempTestDir::new("m42-rmtg001");
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "m42-rmtg001"))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;

    // 默认保持 LocalOnlyDisabled
    let CommandResponse::RemoteStatus(st0) = owner
        .send_command(CommandPayload::RemoteStatus(EmptyCommandParams {}))
        .await
        .expect("remote status")
    else {
        panic!("expected RemoteStatus");
    };
    assert!(!st0.enabled);
    assert!(st0.listen_addr.is_none());

    // 开启默认自签名 Direct TLS 1.3
    let (addr, spki, mode) =
        enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;
    assert_eq!(mode, RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned);
    assert_eq!(spki, host.identity_fingerprint());

    let CommandResponse::HostStatus(hs) = owner
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("host status")
    else {
        panic!("expected HostStatus");
    };
    assert!(hs.remote_gateway_enabled);
    assert_eq!(
        hs.remote_listen_addr.as_deref(),
        Some(addr.to_string().as_str())
    );
    assert_eq!(
        hs.remote_tls_spki_fingerprint.as_deref(),
        Some(spki.as_str())
    );

    // 错 SPKI 必在握手阶段失败，正确 SPKI 成功完成 TLS 1.3 握手
    let wrong_spki = "ff".repeat(32);
    assert!(connect_tls13_pinned(addr, &wrong_spki).await.is_err());
    assert!(connect_tls13_pinned(addr, &spki).await.is_ok());

    // TLS 1.2 ClientHello（不含 TLS 1.3 supported_versions 扩展）必须被服务端物理拒绝
    let mut tcp12 = TcpStream::connect(addr).await.expect("tcp12");
    let tls12_client_hello: &[u8] = &[
        0x16, 0x03, 0x03, 0x00, 0x2f, 0x01, 0x00, 0x00, 0x2b, 0x03, 0x03, 0x01, 0x02, 0x03, 0x04,
        0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13,
        0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x00, 0x00,
        0x02, 0xc0, 0x2b, 0x01, 0x00, 0x00, 0x00,
    ];
    let _ = tcp12.write_all(tls12_client_hello).await;
    let mut alert_buf = [0_u8; 64];
    let n = tcp12.read(&mut alert_buf).await.unwrap_or(0);
    assert!(
        n == 0 || alert_buf[0] == 0x15,
        "TLS 1.2 handshake must receive alert or EOF, got {n} bytes"
    );

    // 关闭远程网关释放端口
    let CommandResponse::RemoteDisable(dis) = owner
        .send_command(CommandPayload::RemoteDisable(EmptyCommandParams {}))
        .await
        .expect("disable")
    else {
        panic!("expected RemoteDisable");
    };
    assert!(!dis.enabled);
    assert!(
        TcpStream::connect(addr).await.is_err(),
        "port must be released after disable"
    );

    // 切换 CustomCertificate 热重开并校检新叶证书 SPKI
    let (cert_path, key_path, custom_spki, _) = write_custom_self_signed_pem_pair(&tmp.path);
    assert_ne!(custom_spki, spki);
    let (addr2, spki2, mode2) = enable_gateway_via_owner(
        &mut owner,
        RemoteEnableParams {
            listen_addr: Some("127.0.0.1:0".to_owned()),
            tls_cert_pem_path: Some(cert_path.to_string_lossy().into_owned()),
            tls_key_pem_path: Some(key_path.to_string_lossy().into_owned()),
        },
    )
    .await;
    assert_eq!(mode2, RemoteTlsProvisioningModeWire::CustomCertificate);
    assert_eq!(spki2, custom_spki);
    assert!(connect_tls13_pinned(addr2, &spki).await.is_err());
    assert!(connect_tls13_pinned(addr2, &custom_spki).await.is_ok());

    host.shutdown().await;
}

async fn assert_silent_ws_heartbeat_timeout(
    addr: SocketAddr,
    spki: &str,
    client_sk: &SigningKey,
    node_id: &str,
    now_s: i64,
) {
    let mut silent_tls = connect_tls13_pinned(addr, spki).await.expect("silent tls");
    let ws_key = generate_key();
    let req = format!(
        "GET /api/access/v1/ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    silent_tls
        .write_all(req.as_bytes())
        .await
        .expect("upgrade write");
    let mut hdr_buf = [0_u8; 1024];
    let n = silent_tls.read(&mut hdr_buf).await.expect("upgrade read");
    assert!(String::from_utf8_lossy(&hdr_buf[..n]).contains("101 Switching Protocols"));
    let hello_json = serde_json::to_vec(&ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::RemoteSessionClient),
        device_assertion: Some(DeviceAssertion {
            device_id: "rmt-client".to_owned(),
            compact_jws: sign_device_es256_jws(
                client_sk,
                "rmt-client",
                node_id,
                spki,
                now_s,
                now_s + 60,
                "jti-silent-hb-00001",
                "ws",
            ),
        }),
    })
    .expect("hello json");
    silent_tls
        .write_all(&build_masked_ws_text_frame(&hello_json))
        .await
        .expect("send masked hello");
    let goodbye = read_silent_ws_until_goodbye(&mut silent_tls).await;
    assert_eq!(
        goodbye,
        ServerFrame::Goodbye {
            reason: DisconnectReason::HeartbeatTimeout
        }
    );
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rmtg_002_wss_context_auth_role_caps_heartbeat_and_mock_acp_e2e() {
    let tmp = TempTestDir::new("m42-rmtg002");
    let mut cfg = new_host_config(build_test_paths(&tmp), "m42-rmtg002");
    cfg.remote_gateway_config = RemoteGatewayConfig {
        handshake_timeout: Duration::from_millis(250),
        ping_interval: Duration::from_millis(60),
        pong_timeout: Duration::from_millis(180),
        ..RemoteGatewayConfig::default()
    };
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;

    let (client_sign, client_pub, _) = generate_p256_device_material(10);
    let (notif_sign, notif_pub, _) = generate_p256_device_material(11);
    approve_device_via_owner(
        &mut owner,
        "rmt-client",
        RemotePeerRole::Client,
        &client_pub,
    )
    .await;
    approve_device_via_owner(
        &mut owner,
        "rmt-notif",
        RemotePeerRole::Notifier,
        &notif_pub,
    )
    .await;
    let now_s = current_unix_secs();

    // 1. 首帧超时（不发 Hello）
    let mut ws_idle = connect_remote_wss(addr, &spki).await.expect("ws idle");
    assert_eq!(
        ws_recv_server_frame(&mut ws_idle, Duration::from_secs(2)).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        })
    );

    // 2. 错域 scope="blob" / 错 SPKI / 未配对设备
    let bad_spki_claim = "00".repeat(32);
    for (dev_id, sk, spki_claim, scope_claim, jti) in [
        (
            "rmt-client",
            &client_sign,
            spki.as_str(),
            "blob",
            "jti-wrong-scope-0001",
        ),
        (
            "rmt-client",
            &client_sign,
            bad_spki_claim.as_str(),
            "ws",
            "jti-wrong-spki-00001",
        ),
        (
            "unpaired",
            &client_sign,
            spki.as_str(),
            "ws",
            "jti-unpaired-0000001",
        ),
    ] {
        let mut ws_bad = connect_remote_wss(addr, &spki).await.expect("ws bad");
        let jws = sign_device_es256_jws(
            sk,
            dev_id,
            host.node_id(),
            spki_claim,
            now_s,
            now_s + 60,
            jti,
            scope_claim,
        );
        let _ = ws_send_frame(
            &mut ws_bad,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::RemoteSessionClient),
                device_assertion: Some(DeviceAssertion {
                    device_id: dev_id.to_owned(),
                    compact_jws: jws,
                }),
            },
        )
        .await;
        assert!(matches!(
            ws_recv_server_frame(&mut ws_bad, Duration::from_secs(1)).await,
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::Unauthorized
            }) | None
        ));
    }

    // 3. Notifier 只能获 RemoteNotifier 且无法执行会话写/管理指令
    let mut ws_notif = connect_remote_wss(addr, &spki).await.expect("ws notif");
    let jws_notif = sign_device_es256_jws(
        &notif_sign,
        "rmt-notif",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-notif-ws-0000001",
        "ws",
    );
    ws_send_frame(
        &mut ws_notif,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteNotifierRelay),
            device_assertion: Some(DeviceAssertion {
                device_id: "rmt-notif".to_owned(),
                compact_jws: jws_notif,
            }),
        },
    )
    .await
    .expect("send notif hello");
    let Some(ServerFrame::Welcome { welcome }) =
        ws_recv_server_frame(&mut ws_notif, Duration::from_secs(1)).await
    else {
        panic!("expected Welcome for notifier");
    };
    assert_eq!(welcome.granted_scope, AccessScope::RemoteNotifier);
    ws_send_frame(
        &mut ws_notif,
        &ClientFrame::Command {
            request_id: "req-notif-unauth".to_owned(),
            command: CommandPayload::RemoteStatus(EmptyCommandParams {}),
        },
    )
    .await
    .expect("send cmd");
    let Some(ServerFrame::CommandResult { outcome, .. }) =
        ws_recv_server_frame(&mut ws_notif, Duration::from_secs(1)).await
    else {
        panic!("expected CommandResult");
    };
    assert!(matches!(
        outcome,
        CommandOutcome::Err {
            category: ContractErrorCategory::Unauthorized,
            ..
        }
    ));

    // 4. RemoteClient 完整经 WSS 走真实 mock ACP [PERM_ASK] 发起会话 + 订阅 + 审批
    let mut ws_cli = connect_remote_wss(addr, &spki).await.expect("ws cli");
    let jws_cli = sign_device_es256_jws(
        &client_sign,
        "rmt-client",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-cli-ws-000000001",
        "ws",
    );
    ws_send_frame(
        &mut ws_cli,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "rmt-client".to_owned(),
                compact_jws: jws_cli,
            }),
        },
    )
    .await
    .expect("cli hello");
    assert!(matches!(
        ws_recv_server_frame(&mut ws_cli, Duration::from_secs(1)).await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::RemoteClient
    ));

    let ws_path = tmp.sub("workspace");
    fs::create_dir_all(&ws_path).expect("mkdir ws");
    ws_send_frame(
        &mut ws_cli,
        &ClientFrame::Command {
            request_id: "req-sc".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws_path.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("remote-wss-e2e".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        },
    )
    .await
    .expect("session create");
    let session_id = loop {
        match ws_recv_server_frame(&mut ws_cli, Duration::from_secs(3)).await {
            Some(ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(created),
                    },
            }) if request_id == "req-sc" => break created.session_id,
            Some(_) => {}
            None => panic!("expected SessionCreate result"),
        }
    };
    ws_send_frame(
        &mut ws_cli,
        &ClientFrame::Subscribe {
            subscription_id: "sub-stream".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: session_id.clone(),
                resume_cursor: None,
            },
        },
    )
    .await
    .expect("subscribe");
    ws_send_frame(
        &mut ws_cli,
        &ClientFrame::Command {
            request_id: "req-prompt".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: session_id.clone(),
                text: "please run [PERM_ASK]".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        },
    )
    .await
    .expect("prompt");

    let approval_id = loop {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            ws_recv_server_frame(&mut ws_cli, Duration::from_secs(5)).await
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            break card.approval_id;
        }
    };
    ws_send_frame(
        &mut ws_cli,
        &ClientFrame::Command {
            request_id: "req-approve".to_owned(),
            command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: session_id.clone(),
                approval_id,
                decision: PermissionDecisionInput::Selected {
                    option_id: "allow_once".to_owned(),
                },
            }),
        },
    )
    .await
    .expect("approve");
    let mut saw_approved = false;
    let mut saw_assistant_done = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline && !(saw_approved && saw_assistant_done) {
        if let Some(frame) = ws_recv_server_frame(&mut ws_cli, Duration::from_secs(1)).await {
            if let ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::ApprovalDecide(_),
                    },
            } = &frame
                && request_id == "req-approve"
            {
                saw_approved = true;
            }
            if let ServerFrame::StreamDelta { frame: df, .. } = &frame
                && df.delta.kind == TimelineItemKind::AssistantMessage
                && df.delta.is_complete
            {
                saw_assistant_done = true;
            }
        }
    }
    assert!(
        saw_approved && saw_assistant_done,
        "remote WSS must complete mock ACP approval"
    );

    // 5. 静音无 Pong 心跳超时必收 Goodbye(HeartbeatTimeout)
    assert_silent_ws_heartbeat_timeout(addr, &spki, &client_sign, host.node_id(), now_s).await;

    host.shutdown().await;
}

fn read_owner_frame(ipc: &mut LocalOwnerStream) -> ServerFrame {
    read_ipc_frame(ipc)
}

fn read_ipc_frame<T: serde::de::DeserializeOwned>(ipc: &mut LocalOwnerStream) -> T {
    struct TimedReader<'a>(&'a mut LocalOwnerStream);

    impl std::io::Read for TimedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0
                .read_with_timeout(buf, Duration::from_secs(5))?
                .ok_or_else(|| std::io::ErrorKind::TimedOut.into())
        }
    }

    tokio::task::block_in_place(|| read_frame(&mut TimedReader(ipc)).expect("IPC frame"))
}

fn check_owner_summary(ipc: &mut LocalOwnerStream, revision: u64, title: &str) -> WatchState {
    let update = read_owner_frame(ipc);
    let request_id = format!("list-{revision}");
    write_frame(
        ipc,
        &ClientFrame::Command {
            request_id: request_id.clone(),
            command: CommandPayload::SessionList(SessionListParams::default()),
        },
    )
    .unwrap();
    let ServerFrame::CommandResult {
        request_id: result_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(list),
            },
    } = read_owner_frame(ipc)
    else {
        panic!("expected session list");
    };
    assert_eq!(result_id, request_id);
    assert_eq!(list.sessions.len(), 1);
    assert_eq!(list.sessions[0].title.as_deref(), Some(title));
    let state = WatchState::SessionsSummary(list.sessions);
    assert_eq!(
        update,
        ServerFrame::WatchUpdate {
            subscription_id: "local".into(),
            revision,
            state: state.clone(),
        }
    );
    state
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_532_watch_summary_over_owner_ipc_and_wss() {
    const WAIT: Duration = Duration::from_secs(5);
    let tmp = TempTestDir::new("watch532");
    let mut cfg = new_host_config(build_test_paths(&tmp), "watch532");
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    let host = HeadlessHost::start(cfg).unwrap();
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;
    let (key, public, _) = generate_p256_device_material(53);
    approve_device_via_owner(&mut owner, "watch-client", RemotePeerRole::Client, &public).await;

    let workspace = tmp.sub("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".into(),
            title: Some("first".into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }))
        .await
        .unwrap()
    else {
        panic!("expected session creation");
    };
    let rename = |title: &str| {
        CommandPayload::SessionRename(SessionRenameParams {
            session_id: created.session_id.clone(),
            title: Some(title.into()),
        })
    };
    let subscribe = |id: &str| ClientFrame::Subscribe {
        subscription_id: id.into(),
        target: SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    };

    assert_first_command_rejected(&host, addr, &spki, rename("must-not-apply")).await;
    let mut ipc = LocalOwnerStream::connect(host.endpoint()).unwrap();
    write_frame(
        &mut ipc,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        },
    )
    .unwrap();
    assert!(
        matches!(read_owner_frame(&mut ipc), ServerFrame::Welcome { welcome }
        if welcome.granted_scope == AccessScope::LocalOwner)
    );
    write_frame(&mut ipc, &subscribe("local")).unwrap();
    let first = check_owner_summary(&mut ipc, 1, "first");

    let handshake = async |jti: &str| {
        let mut ws = connect_remote_wss(addr, &spki).await.unwrap();
        let now = current_unix_secs();
        ws_send_frame(
            &mut ws,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::RemoteSessionClient),
                device_assertion: Some(DeviceAssertion {
                    device_id: "watch-client".into(),
                    compact_jws: sign_device_es256_jws(
                        &key,
                        "watch-client",
                        host.node_id(),
                        &spki,
                        now,
                        now + 60,
                        jti,
                        "ws",
                    ),
                }),
            },
        )
        .await
        .unwrap();
        ws
    };
    let connect = async |jti: &str| {
        let mut ws = handshake(jti).await;
        assert!(matches!(ws_recv_server_frame(&mut ws, WAIT).await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::RemoteClient));
        ws_send_frame(&mut ws, &subscribe("remote")).await.unwrap();
        ws
    };
    let remote = |revision, state| {
        let frame = ServerFrame::WatchUpdate {
            subscription_id: "remote".into(),
            revision,
            state,
        };
        // WSS 与本机长度前缀协议应能承载同一份完整快照。
        auriga_protocol::encode_frame_bytes(&frame).expect("within the control frame limit");
        frame
    };
    let mut ws = connect("watch-client-jti-001").await;
    assert_eq!(
        ws_recv_server_frame(&mut ws, WAIT).await,
        Some(remote(1, first))
    );
    owner.send_command(rename("second")).await.unwrap();
    let latest = check_owner_summary(&mut ipc, 2, "second");
    assert_eq!(
        ws_recv_server_frame(&mut ws, WAIT).await,
        Some(remote(2, latest.clone()))
    );
    ws.close(None).await.unwrap();
    drop(ws);

    let mut ws = connect("watch-client-jti-002").await;
    assert_eq!(
        ws_recv_server_frame(&mut ws, WAIT).await,
        Some(remote(1, latest))
    );
    owner
        .send_command(CommandPayload::DeviceRevoke(
            auriga_protocol::DeviceRevokeParams {
                device_id: "watch-client".into(),
            },
        ))
        .await
        .unwrap();
    owner.send_command(rename("after-revoke")).await.unwrap();
    assert_eq!(
        ws_recv_server_frame(&mut ws, WAIT).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked,
        })
    );
    assert!(matches!(
        tokio::time::timeout(WAIT, ws.next()).await.unwrap(),
        Some(Ok(Message::Close(_))) | None
    ));
    check_owner_summary(&mut ipc, 3, "after-revoke");
    let mut rejected = handshake("watch-client-jti-003").await;
    assert!(matches!(
        ws_recv_server_frame(&mut rejected, WAIT).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized | DisconnectReason::DeviceRevoked
        })
    ));
    drop(ipc);
    host.shutdown().await;
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rmtg_003_blobs_jws_auth_range_svg_downgrade_upload_limit_and_revocation() {
    let tmp = TempTestDir::new("m42-rmtg003");
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "m42-rmtg003"))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;

    let (client_sign, client_pub, _) = generate_p256_device_material(21);
    let (notif_sign, notif_pub, _) = generate_p256_device_material(22);
    approve_device_via_owner(&mut owner, "blob-cli", RemotePeerRole::Client, &client_pub).await;
    approve_device_via_owner(
        &mut owner,
        "blob-notif",
        RemotePeerRole::Notifier,
        &notif_pub,
    )
    .await;
    let now_s = current_unix_secs();

    // 写入 SVG 与超大 (>2 MiB) 落盘文件供 /blobs 测试读取
    let svg_id = "abcd0123456789ef0123456789abcdef";
    let big_id = "beef0123456789ef0123456789abcdef";
    let store = host.transcript_store().expect("transcript");
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    store
        .put_blob(svg_id, Some("remote-fixture"), "image/svg+xml", svg, None)
        .expect("registered svg");
    store
        .put_blob(
            big_id,
            Some("remote-fixture"),
            "application/octet-stream",
            &vec![0x42_u8; 2_200_000],
            None,
        )
        .expect("registered big");
    let orphan = "cccc0123456789ef0123456789abcdef";
    let orphan_path = blob_file_path(&host.paths().blobs_dir, orphan).expect("raw path");
    fs::create_dir_all(orphan_path.parent().expect("parent")).expect("mkdir");
    fs::write(&orphan_path, svg).expect("simulate residual file");
    let auth = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-orphan-0001",
        "blob",
    );
    let (status, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{orphan}"),
        &[
            ("Authorization", &format!("Bearer {auth}")),
            ("X-Auriga-Device-Id", "blob-cli"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(status, 404, "物理文件自身不授权读取");

    // 1. 无鉴权 -> 401；ws 域 -> 401；Notifier -> 403
    let (st_unauth, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{svg_id}"),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(st_unauth, 401);

    let jws_ws = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-ws-00000001",
        "ws",
    );
    let (st_ws_scope, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{svg_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_ws}")),
            ("X-Auriga-Device-Id", "blob-cli"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_ws_scope, 401);

    let jws_notif_get = sign_device_es256_jws(
        &notif_sign,
        "blob-notif",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-notif-00001",
        "blob",
    );
    let (st_notif_get, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{svg_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_notif_get}")),
            ("X-Auriga-Device-Id", "blob-notif"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_notif_get, 403);

    // 2. Client 读 SVG 必强降级为 text/plain; charset=utf-8 并带 nosniff/no-store
    let jws_svg = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-svg-0000001",
        "blob",
    );
    let (st_svg, hdr_svg, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{svg_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_svg}")),
            ("X-Auriga-Device-Id", "blob-cli"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_svg, 200);
    assert_eq!(
        hdr_svg.get("content-type").and_then(|v| v.to_str().ok()),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(
        hdr_svg
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        hdr_svg.get("cache-control").and_then(|v| v.to_str().ok()),
        Some("no-store")
    );

    // 2b. df- 只读 Diff Blob：合法 RemoteClient + Range 返回 206 + UTF-8 纯文本，无证 401，RemoteNotifier 403
    let df_id = "df-deadbeef0123456789abcdef01234567";

    let df_payload =
        b"--- a/src/lib.rs\n+++ b/src/lib.rs\n+pub fn verified_diff() -> bool { true }\n"
            .repeat(40);
    store
        .put_session_readonly_blob(
            df_id,
            "remote-fixture",
            "text/plain; charset=utf-8",
            &df_payload,
        )
        .expect("registered diff");

    let (st_df_unauth, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{df_id}"),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(st_df_unauth, 401);

    let jws_df_notif = sign_device_es256_jws(
        &notif_sign,
        "blob-notif",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-df-notif-01",
        "blob",
    );
    let (st_df_notif, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{df_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_df_notif}")),
            ("X-Auriga-Device-Id", "blob-notif"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_df_notif, 403);

    let jws_df_cli = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-df-cli-0001",
        "blob",
    );
    let (st_df_rng, hdr_df_rng, body_df_rng) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{df_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_df_cli}")),
            ("X-Auriga-Device-Id", "blob-cli"),
            ("Range", "bytes=0-63"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_df_rng, 206);
    assert_eq!(
        hdr_df_rng.get("content-type").and_then(|v| v.to_str().ok()),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(body_df_rng.as_slice(), &df_payload[..64]);

    // 3. 大文件无 Range -> 413；有 Range -> 206 Content-Range
    let jws_big_full = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-big-0000001",
        "blob",
    );
    let (st_big_413, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{big_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_big_full}")),
            ("X-Auriga-Device-Id", "blob-cli"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_big_413, 413);

    let jws_big_rng = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-big-0000002",
        "blob",
    );
    let (st_rng, hdr_rng, body_rng) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{big_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_big_rng}")),
            ("X-Auriga-Device-Id", "blob-cli"),
            ("Range", "bytes=0-1023"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(
        http_remote_call(
            addr,
            &spki,
            Method::GET,
            &format!("/api/access/v1/blobs/{big_id}"),
            &[
                ("Authorization", &format!("Bearer {jws_big_rng}")),
                ("X-Auriga-Device-Id", "blob-cli"),
                ("Range", "bytes=0-1023")
            ],
            vec![]
        )
        .await
        .0,
        401
    );
    let range_token = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-invalid-range-001",
        "blob",
    );
    assert_eq!(
        http_remote_call(
            addr,
            &spki,
            Method::GET,
            &format!("/api/access/v1/blobs/{big_id}"),
            &[
                ("Authorization", &format!("Bearer {range_token}")),
                ("X-Auriga-Device-Id", "blob-cli"),
                ("Range", "bytes=99999999-")
            ],
            vec![]
        )
        .await
        .0,
        416
    );
    assert_eq!(st_rng, 206);
    assert_eq!(body_rng.len(), 1024);
    assert_eq!(
        hdr_rng.get("content-range").and_then(|v| v.to_str().ok()),
        Some("bytes 0-1023/2200000")
    );

    // 4. POST /blobs 上传后可被同设备 SessionPrompt 认领，超 16 MiB 流式返 413
    let up_id = "cafe0123456789ef0123456789abcdef";
    let jws_up = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-up-00000001",
        "blob",
    );
    let mut png_bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    png_bytes.extend_from_slice(b"mock-png-content");
    let (st_up, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/blobs",
        &[
            ("Authorization", &format!("Bearer {jws_up}")),
            ("X-Auriga-Device-Id", "blob-cli"),
            ("X-Auriga-Blob-Id", up_id),
            ("Content-Type", "image/png"),
        ],
        png_bytes,
    )
    .await;
    assert_eq!(st_up, 201);

    // Notifier 上传即刻 403
    let jws_up_n = sign_device_es256_jws(
        &notif_sign,
        "blob-notif",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-up-n-000001",
        "blob",
    );
    let (st_up_n, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/blobs",
        &[
            ("Authorization", &format!("Bearer {jws_up_n}")),
            ("X-Auriga-Device-Id", "blob-notif"),
            ("X-Auriga-Blob-Id", "cafe9999999999ef0123456789abcdef"),
            ("Content-Type", "application/octet-stream"),
        ],
        b"tiny".to_vec(),
    )
    .await;
    assert_eq!(st_up_n, 403);

    // 超过 16 MiB 分块流式上传立即返 413
    let jws_up_big = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-blob-up-big-0001",
        "blob",
    );
    let tls_stream = connect_tls13_pinned(addr, &spki).await.expect("tls stream");
    let req_hdr = format!(
        "POST /api/access/v1/blobs HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {jws_up_big}\r\nX-Auriga-Device-Id: blob-cli\r\nX-Auriga-Blob-Id: dead0123456789ef0123456789abcdef\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    let (mut rd, mut wr) = tokio::io::split(tls_stream);
    let write_fut = async move {
        let _ = wr.write_all(req_hdr.as_bytes()).await;
        let sixteen_mib = vec![0x55_u8; 16 * 1024 * 1024];
        let _ = wr.write_all(b"1000000\r\n").await;
        let _ = wr.write_all(&sixteen_mib).await;
        let _ = wr.write_all(b"\r\n1\r\nZ").await;
        let _ = wr.flush().await;
    };
    let read_fut = async {
        let mut resp_all = Vec::new();
        let mut buf = [0_u8; 1024];
        let _ = tokio::time::timeout(Duration::from_secs(10), async {
            while let Ok(n) = rd.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                resp_all.extend_from_slice(&buf[..n]);
                if resp_all.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        })
        .await;
        resp_all
    };
    let ((), resp_all) = tokio::join!(write_fut, read_fut);
    assert!(
        String::from_utf8_lossy(&resp_all).starts_with("HTTP/1.1 413 "),
        "oversized chunked upload must return 413: {}",
        String::from_utf8_lossy(&resp_all)
    );

    // 通过 WSS 认领刚上传附件
    let ws_path = tmp.sub("workspace");
    fs::create_dir_all(&ws_path).expect("mkdir ws");
    let mut ws = connect_remote_wss(addr, &spki).await.expect("ws");
    let jws_ws2 = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-ws-claim-0000001",
        "ws",
    );
    ws_send_frame(
        &mut ws,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "blob-cli".to_owned(),
                compact_jws: jws_ws2,
            }),
        },
    )
    .await
    .expect("hello");
    let _ = ws_recv_server_frame(&mut ws, Duration::from_secs(1)).await;
    ws_send_frame(
        &mut ws,
        &ClientFrame::Command {
            request_id: "req-sc".to_owned(),
            command: CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws_path.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        },
    )
    .await
    .expect("sc");
    let sid = loop {
        if let Some(ServerFrame::CommandResult {
            request_id,
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(c),
                },
        }) = ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await
            && request_id == "req-sc"
        {
            break c.session_id;
        }
    };
    ws_send_frame(
        &mut ws,
        &ClientFrame::Command {
            request_id: "req-claim".to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: sid,
                text: "describe image".to_owned(),
                attachment_blob_ids: vec![up_id.to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }),
        },
    )
    .await
    .expect("prompt claim");
    let claim_res = loop {
        if let Some(ServerFrame::CommandResult {
            request_id,
            outcome,
        }) = ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await
            && request_id == "req-claim"
        {
            break outcome;
        }
    };
    assert!(matches!(claim_res, CommandOutcome::Ok { .. }));

    // 100 Continue 由服务端在预检通过后首次读取正文时发送。
    let interrupted_id = "face0123456789ef0123456789abcdef";
    let token = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-before-revoke-001",
        "blob",
    );
    let mut interrupted = connect_tls13_pinned(addr, &spki).await.unwrap();
    let header = format!(
        "POST /api/access/v1/blobs HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nX-Auriga-Device-Id: blob-cli\r\nX-Auriga-Blob-Id: {interrupted_id}\r\nContent-Type: image/png\r\nExpect: 100-continue\r\nContent-Length: 8\r\nConnection: close\r\n\r\n"
    );
    interrupted.write_all(header.as_bytes()).await.unwrap();
    let mut interim = [0; 25];
    tokio::time::timeout(Duration::from_secs(3), interrupted.read_exact(&mut interim))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
    // 5. 吊销设备后立即读 /blobs 返 401
    let _ = owner
        .send_command(CommandPayload::DeviceRevoke(
            auriga_protocol::DeviceRevokeParams {
                device_id: "blob-cli".to_owned(),
            },
        ))
        .await
        .expect("revoke");
    interrupted.write_all(b"\x89PNG\r\n\x1a\n").await.unwrap();
    let mut response = [0; 12];
    tokio::time::timeout(
        Duration::from_secs(3),
        interrupted.read_exact(&mut response),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(&response, b"HTTP/1.1 401");
    assert!(
        !blob_file_path(&host.paths().blobs_dir, interrupted_id)
            .unwrap()
            .exists()
    );

    let db = rusqlite::Connection::open_with_flags(
        &host.paths().transcript_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blobs WHERE blob_id=?1)",
            [interrupted_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!exists, "no lease or persistent blob after revoke");
    drop(db);
    let jws_after_rev = sign_device_es256_jws(
        &client_sign,
        "blob-cli",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-b-after-rev-0001",
        "blob",
    );
    let (st_rev, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/blobs/{svg_id}"),
        &[
            ("Authorization", &format!("Bearer {jws_after_rev}")),
            ("X-Auriga-Device-Id", "blob-cli"),
        ],
        Vec::new(),
    )
    .await;
    assert_eq!(st_rev, 401);

    host.shutdown().await;
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rmtg_004_2a_pairing_window_rate_limit_poll_and_instant_revoke() {
    let tmp = TempTestDir::new("m42-rmtg004");
    let mut cfg = new_host_config(build_test_paths(&tmp), "m42-rmtg004");
    cfg.min_pairing_ttl_seconds = Some(1);
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;

    let (dev_sign, dev_pub, _) = generate_p256_device_material(31);
    let submit_payload = |tok: &str, dev_id: &str| {
        serde_json::to_vec(&json!({
            "pairingToken": tok,
            "deviceId": dev_id,
            "role": "client",
            "publicKeyB64": dev_pub,
        }))
        .expect("pair json")
    };

    // 1. 未开窗返 404
    let (st_closed, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload("no-window", "dev-2a"),
    )
    .await;
    assert_eq!(st_closed, 404);

    // 2. 开窗（TTL 300s），测试错令牌 -> 401，提交成功 -> 202，错轮询令牌 -> 401，正确轮询 -> pending
    let CommandResponse::RemotePairingCode(code) = owner
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(format!("https://{addr}")),
            ttl_seconds: Some(300),
        }))
        .await
        .expect("pairing code")
    else {
        panic!("expected RemotePairingCode");
    };
    assert!(code.pairing_code.starts_with("auriga-pair:v1:"));

    let (st_bad_tok, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload("wrong-token", "dev-2a"),
    )
    .await;
    assert_eq!(st_bad_tok, 401);

    let (st_sub, _, sub_body) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload(&code.pairing_token, "dev-2a"),
    )
    .await;
    assert_eq!(st_sub, 202);
    let submitted: RemotePairingSubmitOutcome =
        serde_json::from_slice(&sub_body).expect("submit json");
    assert_eq!(submitted.status, PairingRequestStatusWire::Pending);

    let (st_bad_poll, _, _) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/pair/{}", submitted.request_id),
        &[("X-Auriga-Poll-Token", "wrong-poll-token")],
        Vec::new(),
    )
    .await;
    assert_eq!(st_bad_poll, 401);

    let (st_poll1, _, poll1_body) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/pair/{}", submitted.request_id),
        &[("X-Auriga-Poll-Token", &submitted.poll_token)],
        Vec::new(),
    )
    .await;
    assert_eq!(st_poll1, 200);
    let poll1: RemotePairingPollOutcome = serde_json::from_slice(&poll1_body).expect("poll1");
    assert_eq!(poll1.status, PairingRequestStatusWire::Pending);

    let now = current_unix_secs();
    let pending_sign = |scope: &str| {
        sign_device_es256_jws(
            &dev_sign,
            "dev-2a",
            host.node_id(),
            &spki,
            now,
            now + 60,
            &format!("pending-0000000001-{scope}"),
            scope,
        )
    };
    let mut pending_ws = connect_remote_wss(addr, &spki).await.unwrap();
    ws_send_frame(
        &mut pending_ws,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-2a".into(),
                compact_jws: pending_sign("ws"),
            }),
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        ws_recv_server_frame(&mut pending_ws, Duration::from_secs(3)).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        })
    ));
    assert_eq!(
        http_remote_call(
            addr,
            &spki,
            Method::GET,
            "/api/access/v1/blobs/abcd0123456789ef0123456789abcdef",
            &[
                ("X-Auriga-Device-Id", "dev-2a"),
                ("Authorization", &format!("Bearer {}", pending_sign("blob")))
            ],
            vec![]
        )
        .await
        .0,
        401
    );
    assert_eq!(
        http_remote_call(
            addr,
            &spki,
            Method::POST,
            "/api/access/v1/pair",
            &[("Content-Type", "application/json")],
            vec![b'x'; 8193]
        )
        .await
        .0,
        413
    );
    // 3. 通过 CLI 通道查询 pending + 非 TTY/错口令拒批 + 正确 APPROVE 落库
    let data_dir = host.paths().data_dir.clone();
    let req_id_clone = submitted.request_id.clone();
    let pending = tokio::task::spawn_blocking(move || list_pending_pairing_requests(&data_dir))
        .await
        .expect("join")
        .expect("list pending");
    assert!(
        pending
            .requests
            .iter()
            .any(|r| r.request_id == req_id_clone)
    );

    let data_dir_bad = host.paths().data_dir.clone();
    let req_id_bad = submitted.request_id.clone();
    let non_tty = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        approve_pending_with_terminal(
            &data_dir_bad,
            &req_id_bad,
            false,
            &mut Cursor::new("APPROVE\n"),
            &mut out,
        )
    })
    .await
    .expect("join");
    assert!(non_tty.is_err());

    let data_dir_ok = host.paths().data_dir.clone();
    let req_id_ok = submitted.request_id.clone();
    let mut term_out = Vec::new();
    let approved = tokio::task::spawn_blocking(move || {
        let res = approve_pending_with_terminal(
            &data_dir_ok,
            &req_id_ok,
            true,
            &mut Cursor::new("APPROVE\n"),
            &mut term_out,
        );
        (res, term_out)
    })
    .await
    .expect("join");
    assert_eq!(
        approved.0.expect("approve").status,
        PairingRequestStatusWire::Approved
    );

    // 4. 轮询转为 Approved 且可用新设备密钥连接 WSS，随后执行 DeviceRevoke 即时踢断
    let (st_poll2, _, poll2_body) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/pair/{}", submitted.request_id),
        &[("X-Auriga-Poll-Token", &submitted.poll_token)],
        Vec::new(),
    )
    .await;
    assert_eq!(st_poll2, 200);
    let poll2: RemotePairingPollOutcome = serde_json::from_slice(&poll2_body).expect("poll2");
    assert_eq!(poll2.status, PairingRequestStatusWire::Approved);

    let now_s = current_unix_secs();
    let mut ws = connect_remote_wss(addr, &spki).await.expect("ws");
    let jws = sign_device_es256_jws(
        &dev_sign,
        "dev-2a",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-2a-ws-0000000001",
        "ws",
    );
    ws_send_frame(
        &mut ws,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-2a".to_owned(),
                compact_jws: jws,
            }),
        },
    )
    .await
    .expect("hello");
    let first_frame = ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await;
    assert!(
        matches!(first_frame, Some(ServerFrame::Welcome { .. })),
        "expected Welcome, got {first_frame:?}"
    );

    let id = "abcd0123456789ef0123456789abcdef";
    host.transcript_store()
        .expect("store")
        .put_blob(
            id,
            Some("paired-session"),
            "application/octet-stream",
            b"paired",
            None,
        )
        .expect("registered attachment");
    let blob_call = async |jti: &str| {
        let token = sign_device_es256_jws(
            &dev_sign,
            "dev-2a",
            host.node_id(),
            &spki,
            now_s,
            now_s + 60,
            jti,
            "blob",
        );
        http_remote_call(
            addr,
            &spki,
            Method::GET,
            &format!("/api/access/v1/blobs/{id}"),
            &[
                ("X-Auriga-Device-Id", "dev-2a"),
                ("Authorization", &format!("Bearer {token}")),
            ],
            vec![],
        )
        .await
    };
    let (status, _, bytes) = blob_call("pairing-approved-00000001").await;
    assert_eq!(status, 200);
    assert_eq!(bytes, b"paired");
    let _ = owner
        .send_command(CommandPayload::DeviceRevoke(
            auriga_protocol::DeviceRevokeParams {
                device_id: "dev-2a".to_owned(),
            },
        ))
        .await
        .expect("revoke");
    assert_eq!(
        ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::DeviceRevoked
        })
    );

    assert_eq!(blob_call("pairing-revoked-00000002").await.0, 401);
    // 先达到八条待审容量，尚未达到每分钟十六次的请求限制。
    for idx in 0..9 {
        let (status, _, _) = http_remote_call(
            addr,
            &spki,
            Method::POST,
            "/api/access/v1/pair",
            &[("Content-Type", "application/json")],
            submit_payload(&code.pairing_token, &format!("queue-{idx}")),
        )
        .await;
        assert_eq!(status, if idx < 8 { 202 } else { 429 });
    }
    // 5. 高频错令牌触发 429 限流，并在独立宿主演示 1s 短窗口过期后返回 404
    for _ in 0..16 {
        let _ = http_remote_call(
            addr,
            &spki,
            Method::POST,
            "/api/access/v1/pair",
            &[("Content-Type", "application/json")],
            submit_payload("wrong-token", "dev-spam"),
        )
        .await;
    }
    let (st_429, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload("wrong-token", "dev-spam"),
    )
    .await;
    assert_eq!(st_429, 429);

    host.shutdown().await;

    let tmp_exp = TempTestDir::new("m42-rmtg004-exp");
    let mut cfg_exp = new_host_config(build_test_paths(&tmp_exp), "m42-rmtg004-exp");
    cfg_exp.min_pairing_ttl_seconds = Some(1);
    let host_exp = HeadlessHost::start(cfg_exp).expect("host exp");
    let mut owner_exp = InProcessProtocolClient::connect_local_owner(&host_exp).await;
    let (addr_e, spki_e, _) =
        enable_gateway_via_owner(&mut owner_exp, RemoteEnableParams::default()).await;
    let CommandResponse::RemotePairingCode(short_code) = owner_exp
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(format!("https://{addr_e}")),
            ttl_seconds: Some(1),
        }))
        .await
        .expect("short code")
    else {
        panic!("expected RemotePairingCode");
    };

    let (status, _, body) = http_remote_call(
        addr_e,
        &spki_e,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload(&short_code.pairing_token, "dev-open"),
    )
    .await;
    assert_eq!(status, 202);
    let live: RemotePairingSubmitOutcome = serde_json::from_slice(&body).unwrap();
    let poll = async || {
        http_remote_call(
            addr_e,
            &spki_e,
            Method::GET,
            &format!("/api/access/v1/pair/{}", live.request_id),
            &[("X-Auriga-Poll-Token", &live.poll_token)],
            vec![],
        )
        .await
        .0
    };
    let missing = async || {
        http_remote_call(
            addr_e,
            &spki_e,
            Method::GET,
            &format!("/api/access/v1/pair/{}", live.request_id),
            &[],
            vec![],
        )
        .await
        .0
    };
    assert_eq!(missing().await, 401);
    assert_eq!(poll().await, 200);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(poll().await, 404);
    assert_eq!(missing().await, 404);
    let (st_expired, _, _) = http_remote_call(
        addr_e,
        &spki_e,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        submit_payload(&short_code.pairing_token, "dev-late"),
    )
    .await;
    assert_eq!(st_expired, 404);
    host_exp.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rmtg_005_no_static_web_assets_strict_404_and_405() {
    let tmp = TempTestDir::new("m42-rmtg005");
    let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "m42-rmtg005"))
        .expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;

    for path in [
        "/",
        "/index.html",
        "/assets/app.js",
        "/styles.css",
        "/api/v1/ui",
    ] {
        let (st, hdr, body) =
            http_remote_call(addr, &spki, Method::GET, path, &[], Vec::new()).await;
        assert_eq!(st, 404, "path {path} must return 404");
        let text = String::from_utf8_lossy(&body).to_ascii_lowercase();
        assert!(
            !text.contains("<html") && !text.contains("<script") && !text.contains("<!doctype")
        );
        assert_eq!(
            hdr.get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
    }

    let (st_405_ws, _, _) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/ws",
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(st_405_ws, 405);
    let (st_405_blob, _, _) = http_remote_call(
        addr,
        &spki,
        Method::DELETE,
        "/api/access/v1/blobs/deadbeef01234567",
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(st_405_blob, 405);

    host.shutdown().await;
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_017_cli_remote_and_device_approve_guards() {
    let bin = auri_bin_path();
    let help = Command::new(&bin.0).arg("--help").output().expect("help");
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(
        help_out.contains("remote")
            && help_out.contains("pairing-code")
            && help_out.contains("--request-id")
    );

    for bad_flag in ["--yes", "-y", "--force", "-f", "--non-interactive"] {
        let out = Command::new(&bin.0)
            .args(["remote", "enable", bad_flag])
            .output()
            .expect("bad flag");
        assert_eq!(out.status.code(), Some(2), "flag {bad_flag} must exit 2");
    }

    let single_cert = Command::new(&bin.0)
        .args(["remote", "enable", "--tls-cert", "only.pem"])
        .output()
        .expect("single cert");
    assert_eq!(single_cert.status.code(), Some(2));

    let mixed_approve = Command::new(&bin.0)
        .args([
            "device",
            "approve",
            "--request-id",
            "req-1",
            "--device-id",
            "dev-1",
        ])
        .output()
        .expect("mixed approve");
    assert_eq!(mixed_approve.status.code(), Some(2));

    let tmp = TempTestDir::new("m42-daem017");
    let paths = build_test_paths(&tmp);
    let data_dir_str = paths.data_dir.to_string_lossy().into_owned();
    let non_tty = Command::new(&bin.0)
        .args(["--data-dir", &data_dir_str, "remote", "enable"])
        .stdin(Stdio::piped())
        .output()
        .expect("non tty");
    assert_eq!(non_tty.status.code(), Some(1));

    let host = HeadlessHost::start(new_host_config(paths.clone(), "m42-daem017")).expect("host");
    let rel_dir = TempTestDir::new("m42-daem017-cert");
    let (cert_abs, key_abs, expected_spki, _) = write_custom_self_signed_pem_pair(&rel_dir.path);

    let policy = KeyVaultPolicy {
        prefer_hardware: false,
        allow_linux_keyfile_fallback: true,
        isolated_namespace: Some("m42-daem017".to_owned()),
        ..KeyVaultPolicy::for_data_dir(&paths.data_dir)
    };
    let d_abort = paths.data_dir.clone();
    let p_abort = policy.clone();
    let aborted = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        enable_remote_with_terminal(
            &d_abort,
            &p_abort,
            Some("127.0.0.1:0"),
            None,
            None,
            true,
            &mut Cursor::new("enable\n"),
            &mut out,
        )
    })
    .await
    .expect("join");
    assert!(aborted.is_err(), "lowercase enable must abort");

    let d_ok = paths.data_dir.clone();
    let p_ok = policy;
    let enabled = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let res = enable_remote_with_terminal(
            &d_ok,
            &p_ok,
            Some("127.0.0.1:0"),
            Some(&cert_abs),
            Some(&key_abs),
            true,
            &mut Cursor::new("ENABLE\n"),
            &mut out,
        )?;
        Ok::<_, String>((res, String::from_utf8_lossy(&out).into_owned()))
    })
    .await
    .expect("join")
    .expect("enable ok");
    assert!(enabled.0.enabled);
    assert_eq!(
        enabled.0.tls_spki_fingerprint.as_deref(),
        Some(expected_spki.as_str())
    );
    assert!(enabled.1.contains(&expected_spki));

    let d_pair = paths.data_dir.clone();
    let pair = tokio::task::spawn_blocking(move || create_pairing_code(&d_pair, Some(90), None))
        .await
        .expect("join")
        .expect("pairing code");
    assert!(pair.pairing_code.starts_with("auriga-pair:v1:"));
    assert!(pair.advertise_url.starts_with("https://127.0.0.1:"));

    let d_stat = paths.data_dir.clone();
    let stat = tokio::task::spawn_blocking(move || remote_status(&d_stat))
        .await
        .expect("join")
        .expect("status");
    assert_eq!(stat.active_pairing_windows, 1);

    let d_dis = paths.data_dir.clone();
    let dis = tokio::task::spawn_blocking(move || disable_remote(&d_dis))
        .await
        .expect("join")
        .expect("disable");
    assert!(!dis.enabled);

    host.shutdown().await;
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_018_host_shutdown_drains_remote_wss_and_zero_secret_leakage() {
    let tmp = TempTestDir::new("m42-daem018");
    let paths = build_test_paths(&tmp);
    let writer = RotatingLogWriter::new(RotatingLogConfig::for_dir(&paths.log_dir), false);
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false);
    let subscriber = tracing_subscriber::registry().with(layer);
    let _dispatch_guard = tracing::subscriber::set_default(subscriber);

    let host = HeadlessHost::start(new_host_config(paths.clone(), "m42-daem018")).expect("host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (_, _, _, custom_key_pem) = write_custom_self_signed_pem_pair(&tmp.path);
    let key_pem_line = custom_key_pem
        .lines()
        .nth(1)
        .expect("key pem body")
        .to_owned();

    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;
    let (dev_sign, dev_pub, _) = generate_p256_device_material(44);
    approve_device_via_owner(&mut owner, "shut-dev", RemotePeerRole::Client, &dev_pub).await;

    let CommandResponse::RemotePairingCode(code) = owner
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(format!("https://{addr}")),
            ttl_seconds: Some(120),
        }))
        .await
        .expect("pairing code")
    else {
        panic!("expected RemotePairingCode");
    };
    assert!(
        !format!("{code:?}").contains(&code.pairing_token),
        "Debug must redact pairing_token"
    );
    assert!(
        !format!("{code:?}").contains(&code.pairing_code),
        "Debug must redact pairing_code"
    );

    let now_s = current_unix_secs();
    let bad_sub = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        serde_json::to_vec(&json!({
            "pairingToken": "SECRET_BAD_PAIR_TOK_9876",
            "deviceId": "x",
            "role": "client",
            "publicKeyB64": dev_pub,
        }))
        .expect("json"),
    )
    .await;
    assert_eq!(bad_sub.0, 401);

    let mut ws = connect_remote_wss(addr, &spki).await.expect("ws");
    let jws = sign_device_es256_jws(
        &dev_sign,
        "shut-dev",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-shut-ws-00000001",
        "ws",
    );
    ws_send_frame(
        &mut ws,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "shut-dev".to_owned(),
                compact_jws: jws.clone(),
            }),
        },
    )
    .await
    .expect("hello");
    let first_frame = ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await;
    assert!(
        matches!(first_frame, Some(ServerFrame::Welcome { .. })),
        "expected Welcome, got {first_frame:?}"
    );

    // 五步停机必须向活跃远程 WSS 推送 Goodbye(HostShutdown) 并释放端口
    let drain_fut = host.shutdown();
    let ws_goodbye_fut = ws_recv_server_frame(&mut ws, Duration::from_secs(2));
    let ((), maybe_goodbye) = tokio::join!(drain_fut, ws_goodbye_fut);
    assert_eq!(
        maybe_goodbye,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::HostShutdown
        })
    );
    assert!(
        StdTcpListener::bind(addr).is_ok(),
        "port {addr} must be fully released after host shutdown"
    );

    // 验证全链路脱敏（日志、doctor --json、脱敏日志函数）
    let doc = Command::new(&auri_bin_path().0)
        .args([
            "doctor",
            "--json",
            "--data-dir",
            &paths.data_dir.to_string_lossy(),
            "--log-dir",
            &paths.log_dir.to_string_lossy(),
        ])
        .output()
        .expect("doctor");
    let doc_text = String::from_utf8_lossy(&doc.stdout);
    for secret in [
        code.pairing_token.as_str(),
        code.pairing_code.as_str(),
        jws.as_str(),
        key_pem_line.as_str(),
        "SECRET_BAD_PAIR_TOK_9876",
    ] {
        assert!(!doc_text.contains(secret), "doctor json leaked secret");
    }
    assert_dir_zero_secret_occurrences(
        &paths.log_dir,
        &[
            &code.pairing_token,
            &code.pairing_code,
            &jws,
            &key_pem_line,
            "SECRET_BAD_PAIR_TOK_9876",
        ],
    );
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trst_009_host_e2e_pairing_role_downgrade_cli_and_welcome_scope_lock() {
    let tmp = TempTestDir::new("m42-trst009");
    let paths = build_test_paths(&tmp);
    let writer = RotatingLogWriter::new(RotatingLogConfig::for_dir(&paths.log_dir), false);
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false);
    let subscriber = tracing_subscriber::registry().with(layer);
    let _dispatch_guard = tracing::subscriber::set_default(subscriber);

    let mut cfg = new_host_config(paths.clone(), "m42-trst009");
    cfg.min_pairing_ttl_seconds = Some(1);
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;

    let CommandResponse::RemotePairingCode(code) = owner
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(format!("https://{addr}")),
            ttl_seconds: Some(300),
        }))
        .await
        .expect("pairing code")
    else {
        panic!("expected RemotePairingCode");
    };

    let (dev_a_sign, dev_alpha_pub, _) = generate_p256_device_material(71);
    let (dev_a_same_sign, dev_a_same_pub, _) = generate_p256_device_material(72);
    let (_dev_b_sign, dev_beta_pub, _) = generate_p256_device_material(73);

    // 1. 设备 A 提交 client 申请
    let (st_sub_a, _, pair_alpha_body) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        serde_json::to_vec(&json!({
            "pairingToken": code.pairing_token,
            "deviceId": "dev-a-client",
            "role": "client",
            "publicKeyB64": dev_alpha_pub,
        }))
        .expect("pair a json"),
    )
    .await;
    assert_eq!(st_sub_a, 202);
    let sub_a: RemotePairingSubmitOutcome =
        serde_json::from_slice(&pair_alpha_body).expect("sub_a json");
    assert_eq!(sub_a.status, PairingRequestStatusWire::Pending);

    let mut collected_outputs = Vec::<String>::new();

    // 1a. 非 TTY 终端拒启
    let d_non_tty = paths.data_dir.clone();
    let req_a_id = sub_a.request_id.clone();
    let non_tty_err = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let res = approve_pending_with_role_and_terminal(
            &d_non_tty,
            &req_a_id,
            Some("notifier"),
            false,
            &mut Cursor::new("APPROVE\n"),
            &mut out,
        );
        (res, String::from_utf8_lossy(&out).into_owned())
    })
    .await
    .expect("join")
    .0
    .expect_err("non-tty must reject");
    collected_outputs.push(non_tty_err);

    // 1b. 在 is_terminal = true 下验证非法 --role 参数被拒（覆盖 "", "admin", "unknown"）
    for bad_role in ["", "admin", "unknown"] {
        let d_bad_role = paths.data_dir.clone();
        let req_bad_role = sub_a.request_id.clone();
        let role_owned = bad_role.to_owned();
        let err = tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            approve_pending_with_role_and_terminal(
                &d_bad_role,
                &req_bad_role,
                Some(&role_owned),
                true,
                &mut Cursor::new("APPROVE\n"),
                &mut out,
            )
        })
        .await
        .expect("join")
        .expect_err("invalid --role must reject");
        assert!(err.contains("非法授权角色"), "unexpected err: {err}");
        collected_outputs.push(err);
    }

    // 1c. 错误确认口令（小写 approve）必须中止并保持账本零写入
    let d_bad_phrase = paths.data_dir.clone();
    let req_bad_phrase = sub_a.request_id.clone();
    let bad_phrase_err = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        approve_pending_with_role_and_terminal(
            &d_bad_phrase,
            &req_bad_phrase,
            Some("notifier"),
            true,
            &mut Cursor::new("approve\n"),
            &mut out,
        )
    })
    .await
    .expect("join")
    .expect_err("wrong confirmation phrase must abort");
    collected_outputs.push(bad_phrase_err);

    // 1d. 精确输入 APPROVE 通过 --role notifier 执行最小权限降级批准
    let d_down = paths.data_dir.clone();
    let req_down = sub_a.request_id.clone();
    let (down_res, down_term_out) = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let res = approve_pending_with_role_and_terminal(
            &d_down,
            &req_down,
            Some("notifier"),
            true,
            &mut Cursor::new("APPROVE\n"),
            &mut out,
        );
        (res, String::from_utf8_lossy(&out).into_owned())
    })
    .await
    .expect("join");
    let down_decided = down_res.expect("downgrade approve must succeed");
    assert_eq!(down_decided.status, PairingRequestStatusWire::Approved);
    let down_dev = down_decided.approved_device.expect("approved_device");
    assert_eq!(down_dev.device_id, "dev-a-client");
    assert_eq!(down_dev.role, RemotePeerRole::Notifier);
    assert!(down_term_out.contains("申请角色: client"));
    assert!(down_term_out.contains("授予角色: notifier [最小权限降级]"));
    collected_outputs.push(down_term_out);

    // 校验真实 SqliteControlStore paired_devices 落库为 notifier 并带节点签名
    let db_recs = host
        .control_store()
        .list_paired_device_records()
        .expect("list paired records");
    let rec_a = db_recs
        .iter()
        .find(|r| r.device_id == "dev-a-client")
        .expect("dev-a-client record");
    assert_eq!(rec_a.role, "notifier");
    assert!(rec_a.record_signature.is_some());

    // 2. HTTPS 轮询确认状态转为 Approved 且 role == Notifier
    let (st_poll_a, _, poll_a_body) = http_remote_call(
        addr,
        &spki,
        Method::GET,
        &format!("/api/access/v1/pair/{}", sub_a.request_id),
        &[("X-Auriga-Poll-Token", &sub_a.poll_token)],
        Vec::new(),
    )
    .await;
    assert_eq!(st_poll_a, 200);
    let poll_a: RemotePairingPollOutcome =
        serde_json::from_slice(&poll_a_body).expect("poll_a json");
    assert_eq!(poll_a.status, PairingRequestStatusWire::Approved);
    assert_eq!(poll_a.role, RemotePeerRole::Notifier);

    // 3. Direct TLS 1.3 WSS 握手：自报 RemoteSessionClient 被拒；RemoteNotifierRelay 获 RemoteNotifier 且会话读写返 Unauthorized
    let now_s = current_unix_secs();
    let jws_a_bad_kind = sign_device_es256_jws(
        &dev_a_sign,
        "dev-a-client",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-trst009-cli-0001",
        "ws",
    );
    let mut ws_bad = connect_remote_wss(addr, &spki).await.expect("ws bad");
    ws_send_frame(
        &mut ws_bad,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-a-client".to_owned(),
                compact_jws: jws_a_bad_kind.clone(),
            }),
        },
    )
    .await
    .expect("send bad hello");
    let bad_first = ws_recv_server_frame(&mut ws_bad, Duration::from_secs(2)).await;
    assert!(
        !matches!(bad_first, Some(ServerFrame::Welcome { .. })),
        "downgraded device must not be admitted as RemoteSessionClient, got {bad_first:?}"
    );
    let _ = ws_bad.close(None).await;

    let jws_a_notif = sign_device_es256_jws(
        &dev_a_sign,
        "dev-a-client",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-trst009-not-0001",
        "ws",
    );
    let mut ws_notif = connect_remote_wss(addr, &spki).await.expect("ws notif");
    ws_send_frame(
        &mut ws_notif,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteNotifierRelay),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-a-client".to_owned(),
                compact_jws: jws_a_notif.clone(),
            }),
        },
    )
    .await
    .expect("send notif hello");
    let Some(ServerFrame::Welcome { welcome }) =
        ws_recv_server_frame(&mut ws_notif, Duration::from_secs(2)).await
    else {
        panic!("expected Welcome for downgraded notifier");
    };
    assert_eq!(welcome.granted_scope, AccessScope::RemoteNotifier);

    for (req_id, cmd) in [
        (
            "req-not-slist",
            CommandPayload::SessionList(SessionListParams {
                include_archived: false,
            }),
        ),
        (
            "req-not-screate",
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: tmp.sub("ws-denied").to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        ),
    ] {
        ws_send_frame(
            &mut ws_notif,
            &ClientFrame::Command {
                request_id: req_id.to_owned(),
                command: cmd,
            },
        )
        .await
        .expect("send denied cmd");
        let Some(ServerFrame::CommandResult {
            request_id,
            outcome,
        }) = ws_recv_server_frame(&mut ws_notif, Duration::from_secs(2)).await
        else {
            panic!("expected CommandResult for {req_id}");
        };
        assert_eq!(request_id, req_id);
        match outcome {
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message,
                ..
            } => collected_outputs.push(message),
            other => panic!("expected Unauthorized for {req_id}, got {other:?}"),
        }
    }
    let _ = ws_notif.close(None).await;

    // 4. 另测显式 --role client 保持路径（dev-a-same）
    let (st_sub_same, _, sub_same_body) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        serde_json::to_vec(&json!({
            "pairingToken": code.pairing_token,
            "deviceId": "dev-a-same",
            "role": "client",
            "publicKeyB64": dev_a_same_pub,
        }))
        .expect("pair same json"),
    )
    .await;
    assert_eq!(st_sub_same, 202);
    let sub_same: RemotePairingSubmitOutcome =
        serde_json::from_slice(&sub_same_body).expect("sub_same json");
    let d_same = paths.data_dir.clone();
    let req_same = sub_same.request_id.clone();
    let (same_res, same_term_out) = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let res = approve_pending_with_role_and_terminal(
            &d_same,
            &req_same,
            Some("client"),
            true,
            &mut Cursor::new("APPROVE\n"),
            &mut out,
        );
        (res, String::from_utf8_lossy(&out).into_owned())
    })
    .await
    .expect("join");
    let same_decided = same_res.expect("--role client must succeed");
    assert_eq!(
        same_decided.approved_device.expect("same dev").role,
        RemotePeerRole::Client
    );
    assert!(!same_term_out.contains("[最小权限降级]"));
    collected_outputs.push(same_term_out);

    let jws_same_cli = sign_device_es256_jws(
        &dev_a_same_sign,
        "dev-a-same",
        host.node_id(),
        &spki,
        now_s,
        now_s + 60,
        "jti-trst009-same-0001",
        "ws",
    );
    let mut ws_same = connect_remote_wss(addr, &spki).await.expect("ws same");
    ws_send_frame(
        &mut ws_same,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "dev-a-same".to_owned(),
                compact_jws: jws_same_cli.clone(),
            }),
        },
    )
    .await
    .expect("send same hello");
    assert!(matches!(
        ws_recv_server_frame(&mut ws_same, Duration::from_secs(2)).await,
        Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == AccessScope::RemoteClient
    ));
    let _ = ws_same.close(None).await;

    // 5. 设备 B 提交 notifier 申请：CLI --role client 与本机 Admin RPC 越权提级均被硬拒，原记录留存后正常批准
    let (st_sub_b, _, pair_beta_body) = http_remote_call(
        addr,
        &spki,
        Method::POST,
        "/api/access/v1/pair",
        &[("Content-Type", "application/json")],
        serde_json::to_vec(&json!({
            "pairingToken": code.pairing_token,
            "deviceId": "dev-b-notifier",
            "role": "notifier",
            "publicKeyB64": dev_beta_pub,
        }))
        .expect("pair b json"),
    )
    .await;
    assert_eq!(st_sub_b, 202);
    let sub_b: RemotePairingSubmitOutcome =
        serde_json::from_slice(&pair_beta_body).expect("sub_b json");

    let d_esc_cli = paths.data_dir.clone();
    let req_b_cli = sub_b.request_id.clone();
    let esc_cli_err = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        approve_pending_with_role_and_terminal(
            &d_esc_cli,
            &req_b_cli,
            Some("client"),
            true,
            &mut Cursor::new(""),
            &mut out,
        )
    })
    .await
    .expect("join")
    .expect_err("CLI escalation must reject");
    assert!(esc_cli_err.contains("禁止越权提级"));
    collected_outputs.push(esc_cli_err);

    let d_esc_rpc = paths.data_dir.clone();
    let req_b_rpc = sub_b.request_id.clone();
    let esc_rpc_err = tokio::task::spawn_blocking(move || {
        let endpoint = LocalOwnerEndpoint::for_data_dir(&d_esc_rpc).expect("endpoint");
        execute_local_admin_rpc_detailed(
            &endpoint,
            CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                request_id: req_b_rpc,
                approve: true,
                granted_role: Some(RemotePeerRole::Client),
            }),
            Duration::from_secs(5),
        )
    })
    .await
    .expect("join");
    match esc_rpc_err {
        Err(LocalAdminRpcError::Command(msg)) => collected_outputs.push(msg),
        other => panic!("expected LocalAdminRpcError::Command on escalation, got {other:?}"),
    }

    // 确认设备 B 仍留在待审列表并可正常按 notifier 批准
    let d_list_b = paths.data_dir.clone();
    let req_b_check = sub_b.request_id.clone();
    let still_pending =
        tokio::task::spawn_blocking(move || list_pending_pairing_requests(&d_list_b))
            .await
            .expect("join")
            .expect("list pending");
    assert!(
        still_pending
            .requests
            .iter()
            .any(|item| item.request_id == req_b_check && item.role == RemotePeerRole::Notifier)
    );

    let d_b_ok = paths.data_dir.clone();
    let req_b_ok = sub_b.request_id.clone();
    let b_ok = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        approve_pending_with_role_and_terminal(
            &d_b_ok,
            &req_b_ok,
            Some("notifier"),
            true,
            &mut Cursor::new("APPROVE\n"),
            &mut out,
        )
    })
    .await
    .expect("join")
    .expect("notifier approve must succeed");
    assert_eq!(
        b_ok.approved_device.expect("dev b").role,
        RemotePeerRole::Notifier
    );

    host.shutdown().await;

    // 6. 零泄露校验：auriga.log*、终端输出与错误信息绝不含 pairingToken / pollToken / compact_jws 原文
    let secrets = [
        code.pairing_token.as_str(),
        code.pairing_code.as_str(),
        sub_a.poll_token.as_str(),
        sub_same.poll_token.as_str(),
        sub_b.poll_token.as_str(),
        jws_a_bad_kind.as_str(),
        jws_a_notif.as_str(),
        jws_same_cli.as_str(),
    ];
    let joined_outputs = collected_outputs.join("\n");
    for secret in secrets {
        assert!(
            !joined_outputs.contains(secret),
            "CLI/error output leaked secret"
        );
    }
    assert_dir_zero_secret_occurrences(&paths.log_dir, &secrets);
}

async fn assert_first_command_rejected(
    host: &HeadlessHost,
    addr: std::net::SocketAddr,
    spki: &str,
    command: CommandPayload,
) {
    let frame = ClientFrame::Command {
        request_id: "before-hello".into(),
        command,
    };
    let rejected = ServerFrame::Goodbye {
        reason: DisconnectReason::Unauthorized,
    };
    let wait = Duration::from_secs(5);
    let (tx, mut rx) = host.open_in_process_channel();
    tx.send(frame.clone()).await.unwrap();
    assert_eq!(
        tokio::time::timeout(wait, rx.recv()).await.unwrap(),
        Some(rejected.clone())
    );
    assert!(
        tokio::time::timeout(wait, rx.recv())
            .await
            .unwrap()
            .is_none()
    );
    let mut ipc = LocalOwnerStream::connect(host.endpoint()).unwrap();
    write_frame(&mut ipc, &frame).unwrap();
    assert_eq!(read_owner_frame(&mut ipc), rejected);
    assert_eq!(
        tokio::task::block_in_place(|| ipc.read_with_timeout(&mut [0; 1], wait)).expect("IPC EOF"),
        Some(0)
    );
    let mut ws = connect_remote_wss(addr, spki).await.unwrap();
    ws_send_frame(&mut ws, &frame).await.unwrap();
    assert_eq!(ws_recv_server_frame(&mut ws, wait).await, Some(rejected));
    assert!(matches!(
        tokio::time::timeout(wait, ws.next()).await.unwrap(),
        Some(Ok(Message::Close(_))) | None
    ));
}

#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn rngw_004_hot_disable_preserves_owner_ipc_and_live_turn() {
    let tmp = TempTestDir::new("gateway-ipc");
    let mut cfg = new_host_config(build_test_paths(&tmp), "gateway-ipc");
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    let host = HeadlessHost::start(cfg).unwrap();
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;
    let (key, public, _) = generate_p256_device_material(53);
    approve_device_via_owner(&mut owner, "watch-client", RemotePeerRole::Client, &public).await;

    let workspace = tmp.sub("workspace");
    fs::create_dir_all(&workspace).unwrap();
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".into(),
            title: Some("first".into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: BTreeMap::new(),
        }))
        .await
        .unwrap()
    else {
        panic!("expected session creation");
    };
    let mut ipc = LocalOwnerStream::connect(host.endpoint()).unwrap();
    write_frame(
        &mut ipc,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalWorkbench),
            device_assertion: None,
        },
    )
    .unwrap();
    assert!(
        matches!(read_owner_frame(&mut ipc), ServerFrame::Welcome { welcome }
        if welcome.granted_scope == AccessScope::LocalOwner)
    );
    let handshake = async |jti: &str| {
        let mut ws = connect_remote_wss(addr, &spki).await.unwrap();
        let now = current_unix_secs();
        ws_send_frame(
            &mut ws,
            &ClientFrame::Hello {
                hello: HelloFrame::current(ClientKind::RemoteSessionClient),
                device_assertion: Some(DeviceAssertion {
                    device_id: "watch-client".into(),
                    compact_jws: sign_device_es256_jws(
                        &key,
                        "watch-client",
                        host.node_id(),
                        &spki,
                        now,
                        now + 60,
                        jti,
                        "ws",
                    ),
                }),
            },
        )
        .await
        .unwrap();
        ws
    };

    let mut ws = handshake("gateway-disable-0000001").await;
    assert!(matches!(
        ws_recv_server_frame(&mut ws, Duration::from_secs(3)).await,
        Some(ServerFrame::Welcome { .. })
    ));
    for (key, cmd) in [
        (
            "forbid-enable",
            CommandPayload::RemoteEnable(RemoteEnableParams::default()),
        ),
        (
            "forbid-disable",
            CommandPayload::RemoteDisable(EmptyCommandParams {}),
        ),
    ] {
        ws_send_frame(
            &mut ws,
            &ClientFrame::Command {
                request_id: key.into(),
                command: cmd,
            },
        )
        .await
        .unwrap();
        assert!(
            matches!(ws_recv_server_frame(&mut ws,Duration::from_secs(3)).await,Some(ServerFrame::CommandResult{request_id,outcome:CommandOutcome::Err{category:ContractErrorCategory::Unauthorized,..}}) if request_id==key)
        );
    }
    let CommandResponse::RemoteStatus(status) = owner
        .send_command(CommandPayload::RemoteStatus(EmptyCommandParams {}))
        .await
        .unwrap()
    else {
        panic!("status")
    };
    assert!(status.enabled && status.active_remote_connections > 0);
    write_frame(
        &mut ipc,
        &ClientFrame::Subscribe {
            subscription_id: "ipc".into(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: None,
            },
        },
    )
    .unwrap();
    for i in 0..2 {
        write_frame(
            &mut ipc,
            &ClientFrame::Command {
                request_id: format!("prompt-{i}"),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: format!("turn {i} [PERM_ASK]"),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: BTreeMap::new(),
                }),
            },
        )
        .unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut saw_pending = false;
        loop {
            assert!(tokio::time::Instant::now() < deadline, "turn {i}");
            let frame = read_owner_frame(&mut ipc);
            assert!(!matches!(
                frame,
                ServerFrame::CommandResult {
                    outcome: CommandOutcome::Err { .. },
                    ..
                }
            ));
            let ServerFrame::StreamDelta { frame, .. } = frame else {
                continue;
            };
            if let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                saw_pending = true;
                if i == 0 {
                    let CommandResponse::RemoteDisable(closed) = owner
                        .send_command(CommandPayload::RemoteDisable(EmptyCommandParams {}))
                        .await
                        .unwrap()
                    else {
                        panic!("disable")
                    };
                    assert!(
                        !closed.enabled
                            && closed.listen_addr.is_none()
                            && closed.tls_mode.is_none()
                            && closed.tls_spki_fingerprint.is_none()
                            && closed.active_remote_connections == 0
                    );
                    assert!(matches!(
                        ws_recv_server_frame(&mut ws, Duration::from_secs(3)).await,
                        Some(ServerFrame::Goodbye { .. })
                    ));
                    assert!(connect_remote_wss(addr, &spki).await.is_err());
                    assert!(std::net::TcpListener::bind(addr).is_ok());
                }
                write_frame(
                    &mut ipc,
                    &ClientFrame::Command {
                        request_id: format!("approve-{i}"),
                        command: CommandPayload::ApprovalDecide(ApprovalDecideParams {
                            session_id: created.session_id.clone(),
                            approval_id: card.approval_id,
                            decision: PermissionDecisionInput::Selected {
                                option_id: "allow_once".into(),
                            },
                        }),
                    },
                )
                .unwrap();
            }
            if frame.delta.kind == TimelineItemKind::AssistantMessage && frame.delta.is_complete {
                assert!(saw_pending);
                break;
            }
        }
    }
    drop(ipc);
    tokio::time::timeout(Duration::from_secs(10), host.shutdown())
        .await
        .expect("host shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rngw_005_default_wss_hello_deadline_and_fragment_limit() {
    let tmp = TempTestDir::new("gateway-hello");
    let host =
        HeadlessHost::start(new_host_config(build_test_paths(&tmp), "gateway-hello")).unwrap();
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki, _) = enable_gateway_via_owner(&mut owner, RemoteEnableParams::default()).await;
    let mut idle = connect_remote_wss(addr, &spki).await.unwrap();
    let start = tokio::time::Instant::now();
    assert_eq!(
        ws_recv_server_frame(&mut idle, Duration::from_secs(8)).await,
        Some(ServerFrame::Goodbye {
            reason: DisconnectReason::Unauthorized
        })
    );
    assert!(start.elapsed() >= Duration::from_millis(4800));
    for (kind, version, missing, reason) in [
        (
            ClientKind::RemoteSessionClient,
            false,
            true,
            DisconnectReason::Unauthorized,
        ),
        (
            ClientKind::LocalWorkbench,
            false,
            false,
            DisconnectReason::Unauthorized,
        ),
        (
            ClientKind::RemoteSessionClient,
            true,
            false,
            DisconnectReason::ProtocolIncompatible,
        ),
    ] {
        let mut ws = connect_remote_wss(addr, &spki).await.unwrap();
        let mut hello = HelloFrame::current(kind);
        if version {
            hello.protocol_version += 1;
        }
        ws_send_frame(
            &mut ws,
            &ClientFrame::Hello {
                hello,
                device_assertion: (!missing).then(|| DeviceAssertion {
                    device_id: "unknown".into(),
                    compact_jws: "invalid".into(),
                }),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await,
            Some(ServerFrame::Goodbye { reason })
        );
    }
    verify_fragment_limit(&host, &mut owner, addr, &spki).await;
    host.shutdown().await;
}

async fn verify_fragment_limit(
    host: &HeadlessHost,
    owner: &mut InProcessProtocolClient,
    addr: SocketAddr,
    spki: &str,
) {
    let (key, public, _) = generate_p256_device_material(71);
    approve_device_via_owner(owner, "fragment-device", RemotePeerRole::Client, &public).await;
    let limit = 256 * 1024;
    for size in [limit, limit + 1] {
        let now = current_unix_secs();
        let mut payload = serde_json::to_vec(&ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::RemoteSessionClient),
            device_assertion: Some(DeviceAssertion {
                device_id: "fragment-device".into(),
                compact_jws: sign_device_es256_jws(
                    &key,
                    "fragment-device",
                    host.node_id(),
                    spki,
                    now,
                    now + 60,
                    &format!("fragment-jti-0000-{size}"),
                    "ws",
                ),
            }),
        })
        .unwrap();
        assert!(payload.len() < size);
        payload.resize(size, b' ');
        assert!(serde_json::from_slice::<ClientFrame>(&payload).is_ok());
        // 在真实 TLS 和回环网关之间限制写入容量，覆盖密文尚未排空的情况。
        let mut tcp = TcpStream::connect(addr).await.unwrap();
        let (client, mut relay) = tokio::io::duplex(4096);
        let pump =
            tokio::spawn(async move { tokio::io::copy_bidirectional(&mut relay, &mut tcp).await });
        let tls = build_tls13_pinned_connector(spki)
            .connect(ServerName::try_from("localhost").unwrap(), client)
            .await
            .unwrap();
        let (mut ws, _) = tokio_tungstenite::client_async("wss://localhost/api/access/v1/ws", tls)
            .await
            .unwrap();
        let (first, last) = payload.split_at(limit / 2);
        for (opcode, data) in [(0x01, first), (0x80, last)] {
            let mut part = build_masked_ws_text_frame(data);
            part[0] = opcode;
            ws.get_mut().write_all(&part).await.unwrap();
        }
        // 直接写入 TLS 绕过了 WebSocket 的自动刷新。发送和接收共用原回复期限。
        let response = tokio::time::timeout(Duration::from_secs(2), async {
            ws.get_mut().flush().await.expect("flush fragmented Hello");
            ws.next().await
        })
        .await
        .expect("fragment reply deadline");
        if size == limit {
            let Some(Ok(Message::Text(text))) = response else {
                panic!("expected welcome at limit")
            };
            assert!(
                matches!(serde_json::from_str::<ServerFrame>(&text),Ok(ServerFrame::Welcome{welcome}) if welcome.granted_scope==AccessScope::RemoteClient)
            );
            ws.close(None).await.unwrap();
        } else {
            match response {
                Some(Ok(Message::Close(_)) | Err(_)) | None => {}
                Some(Ok(Message::Text(text))) => assert!(matches!(
                    serde_json::from_str::<ServerFrame>(&text),
                    Ok(ServerFrame::Goodbye {
                        reason: DisconnectReason::Unauthorized
                    })
                )),
                _ => panic!("expected oversize rejection"),
            }
        }
        drop(ws);
        pump.abort();
        let _ = pump.await;
    }
}
