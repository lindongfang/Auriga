//! Milestone 5-1 外部推送中继隔离、`auri device list` 脱敏展示与端到端 HPKE 提醒闭环集成测试。
//!
//! 覆盖范围：`DAEM-026`、`DAEM-027`。

#[path = "m5_remote_notifier_and_hpke/extension_access.rs"]
mod extension_access;
#[path = "read_only_extensions/owner.rs"]
mod extension_owner;
#[path = "m5_remote_notifier_and_hpke/greeting.rs"]
mod greeting;
#[path = "m5_remote_notifier_and_hpke/history/mod.rs"]
mod history;
#[allow(dead_code, reason = "此目标只复用有时限的本机协议读写")]
#[path = "support/local_pump.rs"]
mod local_pump;
#[path = "m5_remote_notifier_and_hpke/receipts.rs"]
mod receipts;
#[allow(dead_code, reason = "此目标复用双注册夹具，不驱动回合或挂起接收者")]
#[path = "read_only_extensions/registration.rs"]
mod registration;
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::hpke_digest::{self, ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS};
#[path = "support/digest_receiver.rs"]
mod digest_receiver;
use auriga_node::test_support::control_port::ControlStore;
use auriga_node::test_support::control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{
    RotatingLogConfig, RotatingLogWriter, redact_sensitive_text,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_node::test_support::{extract_cert_spki_der, sha256_hex};
use auriga_protocol::{
    AccessScope, ApprovalDecideParams, AttentionDigestEnvelope, AttentionUrgency, ClientFrame,
    ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceApproveParams, DeviceAssertion, DeviceListResult, DeviceRevokeParams, DisconnectReason,
    FEATURE_ATTENTION_DIGEST_HPKE_V1, HelloFrame, PermissionDecisionInput,
    PushTargetRegisterParams, RemoteEnableParams, RemotePeerRole, ServerFrame, SessionCreateParams,
    SessionPromptParams, SubscriptionTarget, TimelineItemKind, WatchState, WatchTopic,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use digest_receiver::open_attention_digest_envelope;
use futures_util::{SinkExt as _, StreamExt as _};
use hpke::{Kem as KemTrait, Serializable as _, kem::DhP256HkdfSha256};
use http::{Method, Request};
use http_body_util::{BodyExt as _, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use p256::SecretKey;
use p256::ecdsa::signature::hazmat::PrehashSigner as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::{EncodePrivateKey as _, EncodePublicKey as _};
use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::verify_tls13_signature;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tracing_subscriber::layer::SubscriberExt as _;

use support::{
    InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences, mock_harness_registry,
};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
}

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
    seed[0] = seed_byte.wrapping_add(5).max(1);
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

    let h_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(header_json);
    let p_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims_json);
    let signing_input = format!("{h_b64}.{p_b64}");
    let digest = Sha256::digest(signing_input.as_bytes());
    let sig: Signature = signing_key.sign_prehash(&digest).expect("sign");
    let s_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sig.to_bytes());
    format!("{signing_input}.{s_b64}")
}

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

async fn connect_tls13_pinned(
    addr: SocketAddr,
    expected_spki_hex: &str,
) -> Result<TlsStream<TcpStream>, String> {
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
    let connector = TlsConnector::from(Arc::new(cfg));
    let tcp = TcpStream::connect(addr)
        .await
        .map_err(|e| format!("tcp connect failed: {e}"))?;
    let server_name = ServerName::try_from("localhost").expect("localhost");
    connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| format!("tls 1.3 handshake failed: {e}"))
}

async fn connect_remote_wss(
    addr: SocketAddr,
    expected_spki_hex: &str,
) -> WebSocketStream<TlsStream<TcpStream>> {
    let tls = connect_tls13_pinned(addr, expected_spki_hex)
        .await
        .expect("tls 1.3 handshake");
    let (ws, _resp) = tokio_tungstenite::client_async("wss://localhost/api/access/v1/ws", tls)
        .await
        .expect("ws upgrade");
    ws
}

async fn ws_send_frame(ws: &mut WebSocketStream<TlsStream<TcpStream>>, frame: &ClientFrame) {
    let json_text = serde_json::to_string(frame).expect("serialize client frame");
    ws.send(Message::Text(json_text.into()))
        .await
        .expect("ws send frame");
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

async fn http_remote_get(
    addr: SocketAddr,
    expected_spki_hex: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> u16 {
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
        .method(Method::GET)
        .uri(path)
        .header(http::header::HOST, "localhost");
    for &(k, v) in headers {
        builder = builder.header(k, v);
    }
    let req = builder
        .body(Full::new(Bytes::new()))
        .expect("build http req");
    let resp = sender.send_request(req).await.expect("send http req");
    let status = resp.status().as_u16();
    let _ = resp.into_body().collect().await;
    status
}

async fn enable_gateway_via_owner(owner: &mut InProcessProtocolClient) -> (SocketAddr, String) {
    let CommandResponse::RemoteEnable(res) = owner
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams::default()))
        .await
        .expect("enable remote gateway")
    else {
        panic!("expected RemoteEnable response");
    };
    let addr: SocketAddr = res
        .listen_addr
        .expect("listen addr")
        .parse()
        .expect("socket addr");
    let spki = res.tls_spki_fingerprint.expect("spki");
    (addr, spki)
}

async fn approve_device_via_owner(
    owner: &mut InProcessProtocolClient,
    device_id: &str,
    role: RemotePeerRole,
    spki_b64: &str,
) {
    let CommandResponse::DeviceApprove(_) = owner
        .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: device_id.to_owned(),
            role,
            public_key_b64: spki_b64.to_owned(),
        }))
        .await
        .expect("approve device")
    else {
        panic!("expected DeviceApprove response");
    };
}

struct WsEndpoint<'a> {
    addr: SocketAddr,
    spki: &'a str,
    node_id: &'a str,
}

struct WsPeerCreds<'a> {
    signing_key: &'a SigningKey,
    device_id: &'a str,
    kind: ClientKind,
    features: Vec<String>,
    expected_scope: AccessScope,
    jti: &'a str,
}

async fn connect_authenticated_ws(
    endpoint: &WsEndpoint<'_>,
    creds: WsPeerCreds<'_>,
) -> (WebSocketStream<TlsStream<TcpStream>>, Vec<String>, String) {
    let mut ws = connect_remote_wss(endpoint.addr, endpoint.spki).await;
    let now = current_unix_secs();
    let jws = sign_device_es256_jws(
        creds.signing_key,
        creds.device_id,
        endpoint.node_id,
        endpoint.spki,
        now,
        now + 60,
        creds.jti,
        "ws",
    );
    let mut hello = HelloFrame::current(creds.kind);
    hello.features = creds.features;
    ws_send_frame(
        &mut ws,
        &ClientFrame::Hello {
            hello,
            device_assertion: Some(DeviceAssertion {
                device_id: creds.device_id.to_owned(),
                compact_jws: jws.clone(),
            }),
        },
    )
    .await;
    match ws_recv_server_frame(&mut ws, Duration::from_secs(3)).await {
        Some(ServerFrame::Welcome { welcome }) => {
            assert_eq!(welcome.granted_scope, creds.expected_scope);
            (ws, welcome.accepted_features, jws)
        }
        other => panic!("expected Welcome for {}, got {other:?}", creds.device_id),
    }
}

async fn recv_attention_envelopes(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    timeout: Duration,
) -> Vec<AttentionDigestEnvelope> {
    match ws_recv_server_frame(ws, timeout).await {
        Some(ServerFrame::WatchUpdate {
            state: WatchState::AttentionDigest(envs),
            ..
        }) => envs,
        other => panic!("expected AttentionDigest WatchUpdate, got {other:?}"),
    }
}

fn run_auri_device_list(paths: &HostPaths, json_flag: bool) -> (i32, String, String) {
    let mut cmd = Command::new(auri_bin_path());
    cmd.arg("device")
        .arg("list")
        .arg("--data-dir")
        .arg(&paths.data_dir)
        .arg("--log-dir")
        .arg(&paths.log_dir)
        .arg("--allow-linux-keyfile-fallback")
        .env("AURIGA_KEYVAULT_PREFER_HARDWARE", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if json_flag {
        cmd.arg("--json");
    }
    let out = cmd.output().expect("spawn auri device list");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (code, stdout, stderr)
}

async fn run_auri_device_list_async(paths: &HostPaths, json_flag: bool) -> (i32, String, String) {
    let p = paths.clone();
    tokio::task::spawn_blocking(move || run_auri_device_list(&p, json_flag))
        .await
        .expect("spawn_blocking auri device list")
}

fn assert_daem026_hpke_text_and_debug_redaction() {
    let sample_kv = r#"{"hpkePublicKeyB64": "BSECRET_HPKE_PUB_1122"} \
        hpkePublicKeyB64=BSECRET_HPKE_PUB_2233 \
        hpke_public_key_b64=BSECRET_HPKE_PUB_3344 \
        hpke_public_key_b64: BSECRET_HPKE_PUB_4455"#;
    let redacted = redact_sensitive_text(sample_kv);
    for secret in [
        "BSECRET_HPKE_PUB_1122",
        "BSECRET_HPKE_PUB_2233",
        "BSECRET_HPKE_PUB_3344",
        "BSECRET_HPKE_PUB_4455",
    ] {
        assert!(!redacted.contains(secret), "leaked {secret}: {redacted}");
    }
    let debug_params = format!(
        "{:?}",
        PushTargetRegisterParams {
            notifier_device_id: "notifier-1".to_owned(),
            hpke_public_key_b64: "BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK".to_owned(),
        }
    );
    assert!(!debug_params.contains("BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK"));
    assert!(debug_params.contains("[REDACTED]"));
}

fn assert_daem026_device_list_clean(
    code: i32,
    stdout: &str,
    stderr: &str,
    json_mode: bool,
    hpke_secret_b64: &str,
    pt_secret_id: &str,
) {
    assert_eq!(code, 0, "auri failed stderr={stderr}");
    assert!(
        !stdout.contains(hpke_secret_b64) && !stderr.contains(hpke_secret_b64),
        "stdout/stderr leaked HPKE pubkey"
    );
    assert!(
        !stdout.contains(pt_secret_id) && !stderr.contains(pt_secret_id),
        "stdout/stderr leaked pushTargetId"
    );
    if json_mode {
        let parsed: DeviceListResult =
            serde_json::from_str(stdout).expect("parse device list json");
        let client_one = parsed
            .devices
            .iter()
            .find(|d| d.device_id == "client-1")
            .expect("client-1 present");
        assert_eq!(client_one.push_target_configured, Some(true));
        assert_eq!(
            client_one.push_binding_notifier_id.as_deref(),
            Some("notifier-1")
        );
        let client_two = parsed
            .devices
            .iter()
            .find(|d| d.device_id == "client-2")
            .expect("client-2 present");
        assert_eq!(client_two.push_target_configured, Some(false));
        assert_eq!(client_two.push_binding_notifier_id, None);
        let notifier_one = parsed
            .devices
            .iter()
            .find(|d| d.device_id == "notifier-1")
            .expect("notifier-1 present");
        assert_eq!(notifier_one.bound_push_target_count, Some(1));
    } else {
        assert!(stdout.contains("push_target_configured=true push_binding_notifier=notifier-1"));
        assert!(stdout.contains("push_target_configured=false push_binding_notifier=-"));
        assert!(stdout.contains("bound_push_target_count=1"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_026_device_list_redacted_binding_and_hpke_log_redaction() {
    assert_daem026_hpke_text_and_debug_redaction();

    let tmp = TempTestDir::new("m51-daem026");
    let paths = build_test_paths(&tmp);
    let mut cfg = new_host_config(paths.clone(), "m51-daem026");
    cfg.keyvault_isolated_namespace = None;
    let host = HeadlessHost::start(cfg).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (addr, spki) = enable_gateway_via_owner(&mut owner).await;
    let node_id = owner.welcome_node_id.clone();

    let (client_key, client_pub, _) = generate_p256_device_material(11);
    let (_, second_pub, _) = generate_p256_device_material(12);
    let (_, notifier_pub, _) = generate_p256_device_material(13);

    approve_device_via_owner(&mut owner, "client-1", RemotePeerRole::Client, &client_pub).await;
    approve_device_via_owner(&mut owner, "client-2", RemotePeerRole::Client, &second_pub).await;
    approve_device_via_owner(
        &mut owner,
        "notifier-1",
        RemotePeerRole::Notifier,
        &notifier_pub,
    )
    .await;

    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: &node_id,
    };

    let (_, pk_hpke) = DhP256HkdfSha256::derive_keypair(&[0x77_u8; 32]);
    let k_hpke_secret_b64 = STANDARD.encode(pk_hpke.to_bytes());

    let (mut ws_c1, _, _) = connect_authenticated_ws(
        &endpoint,
        WsPeerCreds {
            signing_key: &client_key,
            device_id: "client-1",
            kind: ClientKind::RemoteSessionClient,
            features: vec![],
            expected_scope: AccessScope::RemoteClient,
            jti: "jti-daem026-client1-01",
        },
    )
    .await;
    ws_send_frame(
        &mut ws_c1,
        &ClientFrame::Command {
            request_id: "req-bind-daem026".to_owned(),
            command: CommandPayload::PushTargetRegister(PushTargetRegisterParams {
                notifier_device_id: "notifier-1".to_owned(),
                hpke_public_key_b64: k_hpke_secret_b64.clone(),
            }),
        },
    )
    .await;
    let pt_secret_id = match ws_recv_server_frame(&mut ws_c1, Duration::from_secs(3)).await {
        Some(ServerFrame::CommandResult {
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::PushTargetRegister(reg),
                },
            ..
        }) => reg.push_target_id,
        other => panic!("expected PushTargetRegister ok, got {other:?}"),
    };
    assert!(pt_secret_id.starts_with("pt_"));

    for json_mode in [true, false] {
        let (code, stdout, stderr) = run_auri_device_list_async(&paths, json_mode).await;
        assert_daem026_device_list_clean(
            code,
            &stdout,
            &stderr,
            json_mode,
            &k_hpke_secret_b64,
            &pt_secret_id,
        );
    }

    drop(ws_c1);
    drop(owner);
    host.shutdown().await;

    for json_mode in [true, false] {
        let (code, stdout, stderr) = run_auri_device_list_async(&paths, json_mode).await;
        assert_daem026_device_list_clean(
            code,
            &stdout,
            &stderr,
            json_mode,
            &k_hpke_secret_b64,
            &pt_secret_id,
        );
    }
}

struct Daem027Sessions<'a> {
    owner: &'a mut InProcessProtocolClient,
    ws_primary_client: &'a mut WebSocketStream<TlsStream<TcpStream>>,
    ws_secondary_client: &'a mut WebSocketStream<TlsStream<TcpStream>>,
    ws_primary_relay: &'a mut WebSocketStream<TlsStream<TcpStream>>,
    ws_secondary_relay: &'a mut WebSocketStream<TlsStream<TcpStream>>,
}

#[allow(clippy::too_many_lines)]
async fn assert_daem027_notifier_unauthorized_boundaries(
    ws_relay: &mut WebSocketStream<TlsStream<TcpStream>>,
    ws_dir: &Path,
    endpoint: &WsEndpoint<'_>,
    relay_signing_key: &SigningKey,
) -> String {
    for (request_id, command) in [
        (
            "req-n1-create",
            CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws_dir.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("illegal".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }),
        ),
        (
            "req-n1-list",
            CommandPayload::SessionList(auriga_protocol::SessionListParams::default()),
        ),
    ] {
        ws_send_frame(
            ws_relay,
            &ClientFrame::Command {
                request_id: request_id.to_owned(),
                command,
            },
        )
        .await;
        assert!(matches!(
            ws_recv_server_frame(ws_relay, Duration::from_secs(2)).await,
            Some(ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            })
        ));
    }

    for (sub_id, target) in [
        (
            "n1-bad-sess",
            SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        ),
        (
            "n1-bad-devs",
            SubscriptionTarget::Watch {
                topic: WatchTopic::PairedDevices,
            },
        ),
        (
            "n1-bad-cur",
            SubscriptionTarget::CursorStream {
                stream_id: "s-none".to_owned(),
                resume_cursor: None,
            },
        ),
    ] {
        ws_send_frame(
            ws_relay,
            &ClientFrame::Subscribe {
                subscription_id: sub_id.to_owned(),
                target,
            },
        )
        .await;
        assert!(matches!(
            ws_recv_server_frame(ws_relay, Duration::from_secs(2)).await,
            Some(ServerFrame::SubscriptionRejected {
                category: ContractErrorCategory::Unauthorized,
                ..
            })
        ));
    }

    let now_blob = current_unix_secs();
    let blob_jws = sign_device_es256_jws(
        relay_signing_key,
        "notifier-1",
        endpoint.node_id,
        endpoint.spki,
        now_blob,
        now_blob + 60,
        "jti-daem027-n1-blob",
        "blob",
    );
    let auth_header = format!("Bearer {blob_jws}");
    let blob_status = http_remote_get(
        endpoint.addr,
        endpoint.spki,
        "/api/access/v1/blobs/test-id",
        &[
            ("Authorization", &auth_header),
            ("X-Auriga-Device-Id", "notifier-1"),
        ],
    )
    .await;
    assert_eq!(blob_status, 403);
    blob_jws
}

async fn register_daem027_targets_and_subscribe(
    peers: &mut Daem027Sessions<'_>,
    alpha_pub_b64: &str,
    beta_pub_b64: &str,
) -> (String, String) {
    for (ws, rid, nid, pk) in [
        (
            &mut *peers.ws_primary_client,
            "reg-a",
            "notifier-1",
            alpha_pub_b64,
        ),
        (
            &mut *peers.ws_secondary_client,
            "reg-b",
            "notifier-2",
            beta_pub_b64,
        ),
    ] {
        ws_send_frame(
            ws,
            &ClientFrame::Command {
                request_id: rid.to_owned(),
                command: CommandPayload::PushTargetRegister(PushTargetRegisterParams {
                    notifier_device_id: nid.to_owned(),
                    hpke_public_key_b64: pk.to_owned(),
                }),
            },
        )
        .await;
    }
    let primary_target =
        match ws_recv_server_frame(peers.ws_primary_client, Duration::from_secs(3)).await {
            Some(ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::PushTargetRegister(r),
                    },
                ..
            }) => r.push_target_id,
            other => panic!("primary register failed: {other:?}"),
        };
    let secondary_target =
        match ws_recv_server_frame(peers.ws_secondary_client, Duration::from_secs(3)).await {
            Some(ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::PushTargetRegister(r),
                    },
                ..
            }) => r.push_target_id,
            other => panic!("secondary register failed: {other:?}"),
        };

    for (ws, sub_id) in [
        (&mut *peers.ws_primary_relay, "n1-att"),
        (&mut *peers.ws_secondary_relay, "n2-att"),
    ] {
        ws_send_frame(
            ws,
            &ClientFrame::Subscribe {
                subscription_id: sub_id.to_owned(),
                target: SubscriptionTarget::Watch {
                    topic: WatchTopic::AttentionDigest,
                },
            },
        )
        .await;
        assert!(
            recv_attention_envelopes(ws, Duration::from_secs(2))
                .await
                .is_empty()
        );
    }
    (primary_target, secondary_target)
}

async fn assert_daem027_silent_burst(peers: &mut Daem027Sessions<'_>, ws_dir: &Path) -> String {
    let CommandResponse::SessionCreate(s1) = peers
        .owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_dir.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("DAEM-027 S1".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create s1")
    else {
        panic!("expected SessionCreate");
    };
    peers
        .owner
        .send_raw(ClientFrame::Subscribe {
            subscription_id: "owner-s1".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: s1.session_id.clone(),
                resume_cursor: None,
            },
        })
        .await;
    let _ = peers
        .owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s1.session_id.clone(),
            text: "[BURST:20]AURIGA_M5_PROMPT_SECRET_991122".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("burst prompt");

    let mut delta_count = 0usize;
    let burst_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let now = tokio::time::Instant::now();
        assert!(
            now < burst_deadline,
            "timed out waiting for burst turn_end (deltas={delta_count})"
        );
        match tokio::time::timeout(burst_deadline - now, peers.owner.recv_frame()).await {
            Ok(Some(ServerFrame::StreamDelta { frame, .. })) => {
                delta_count += 1;
                if frame.delta.kind == TimelineItemKind::AssistantMessage
                    && frame.delta.is_complete
                    && (frame.delta.text_delta.is_none()
                        || frame.delta.item_key.ends_with(":turn_end"))
                {
                    break;
                }
            }
            Ok(Some(_)) => {}
            _ => panic!("stream closed or timed out waiting for burst turn_end"),
        }
    }
    assert!(delta_count >= 1, "expected stream deltas");
    let _ = peers
        .owner
        .send_command(CommandPayload::SessionList(
            auriga_protocol::SessionListParams::default(),
        ))
        .await;
    assert!(
        ws_recv_server_frame(peers.ws_primary_relay, Duration::from_millis(120))
            .await
            .is_none()
    );
    assert!(
        ws_recv_server_frame(peers.ws_secondary_relay, Duration::from_millis(120))
            .await
            .is_none()
    );
    s1.session_id
}

async fn recv_next_pending_approval_id(owner: &mut InProcessProtocolClient) -> String {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(4), owner.recv_frame())
            .await
            .expect("recv approval card timeout")
            .expect("approval card frame");
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && let Some(card) = frame.delta.approval_card
            && card.status == auriga_protocol::ApprovalCardStatus::Pending
        {
            return card.approval_id;
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn assert_daem027_perm_ask_race_and_fail_run(
    peers: &mut Daem027Sessions<'_>,
    ws_dir: &Path,
    node_id: &str,
    session_id: &str,
    target_ids: (&str, &str),
    hpke_keys: (
        &<DhP256HkdfSha256 as KemTrait>::PrivateKey,
        &<DhP256HkdfSha256 as KemTrait>::PrivateKey,
    ),
) {
    let (primary_target, secondary_target) = target_ids;
    let (alpha_sk, beta_sk) = hpke_keys;
    let _ = peers
        .owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: "[PERM_ASK]".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("perm ask prompt");

    let primary_alerts =
        recv_attention_envelopes(peers.ws_primary_relay, Duration::from_secs(4)).await;
    let secondary_alerts =
        recv_attention_envelopes(peers.ws_secondary_relay, Duration::from_secs(4)).await;
    assert_eq!(primary_alerts.len(), 1);
    assert_eq!(secondary_alerts.len(), 1);
    assert_eq!(primary_alerts[0].push_target_id, primary_target);
    assert_eq!(secondary_alerts[0].push_target_id, secondary_target);
    assert_eq!(primary_alerts[0].urgency, AttentionUrgency::Alert);
    assert_eq!(
        primary_alerts[0].ciphertext.len(),
        ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
    );
    assert_eq!(
        secondary_alerts[0].ciphertext.len(),
        ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
    );

    let alpha_plain = open_attention_digest_envelope(node_id, alpha_sk, &primary_alerts[0])
        .expect("open primary alert");
    let beta_plain = open_attention_digest_envelope(node_id, beta_sk, &secondary_alerts[0])
        .expect("open secondary alert");
    assert_eq!(alpha_plain.pending_approval_count, 1);
    assert_eq!(beta_plain.pending_approval_count, 1);
    let ser_plain = serde_json::to_string(&alpha_plain).unwrap_or_default();
    assert!(!ser_plain.contains("AURIGA_M5_PROMPT_SECRET_991122"));
    assert!(!ser_plain.contains("AURIGA_E2E_TOOL_ARG_SECRET_9911"));

    assert!(open_attention_digest_envelope(node_id, beta_sk, &primary_alerts[0]).is_err());
    let mut tamper_urg = primary_alerts[0].clone();
    tamper_urg.urgency = AttentionUrgency::Silent;
    assert!(open_attention_digest_envelope(node_id, alpha_sk, &tamper_urg).is_err());
    let mut tamper_rev = primary_alerts[0].clone();
    tamper_rev.revision += 1;
    assert!(open_attention_digest_envelope(node_id, alpha_sk, &tamper_rev).is_err());
    assert!(open_attention_digest_envelope("wrong-node", alpha_sk, &primary_alerts[0]).is_err());

    let approval_id = recv_next_pending_approval_id(peers.owner).await;
    let _ = peers
        .owner
        .send_command(CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: session_id.to_owned(),
            approval_id,
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }))
        .await
        .expect("owner decide approval");

    let primary_silents =
        recv_attention_envelopes(peers.ws_primary_relay, Duration::from_secs(4)).await;
    let secondary_silents =
        recv_attention_envelopes(peers.ws_secondary_relay, Duration::from_secs(4)).await;
    assert_eq!(primary_silents[0].urgency, AttentionUrgency::Silent);
    assert_eq!(secondary_silents[0].urgency, AttentionUrgency::Silent);
    let silent_plain = open_attention_digest_envelope(node_id, alpha_sk, &primary_silents[0])
        .expect("open silent");
    assert_eq!(silent_plain.pending_approval_count, 0);
    assert_eq!(silent_plain.failed_run_count, 0);

    let CommandResponse::SessionCreate(s2) = peers
        .owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_dir.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("DAEM-027 S2 Fail".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create s2")
    else {
        panic!("expected SessionCreate s2");
    };
    let _ = peers
        .owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: s2.session_id.clone(),
            text: "[FAIL_RUN]".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await;
    let envs_fail = recv_attention_envelopes(peers.ws_primary_relay, Duration::from_secs(5)).await;
    let _ = recv_attention_envelopes(peers.ws_secondary_relay, Duration::from_secs(5)).await;
    assert_eq!(envs_fail[0].urgency, AttentionUrgency::Alert);
    let fail_plain = open_attention_digest_envelope(node_id, alpha_sk, &envs_fail[0])
        .expect("open failed alert");
    assert_eq!(fail_plain.failed_run_count, 1);
}

async fn assert_daem027_cascade_revoke_and_goodbye(
    peers: &mut Daem027Sessions<'_>,
    session_id: &str,
    secondary_target: &str,
) {
    let _ = peers
        .owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "client-a".to_owned(),
        }))
        .await
        .expect("revoke client-a");
    let _ = peers
        .owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: "[PERM_ASK]".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("perm ask after revoke client-a");
    let secondary_only =
        recv_attention_envelopes(peers.ws_secondary_relay, Duration::from_secs(4)).await;
    assert_eq!(secondary_only[0].push_target_id, secondary_target);
    assert!(
        ws_recv_server_frame(peers.ws_primary_relay, Duration::from_millis(120))
            .await
            .is_none()
    );

    let approval_id_2 = recv_next_pending_approval_id(peers.owner).await;
    let _ = peers
        .owner
        .send_command(CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: session_id.to_owned(),
            approval_id: approval_id_2,
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }))
        .await
        .expect("approve second perm");
    let _ = recv_attention_envelopes(peers.ws_secondary_relay, Duration::from_secs(4)).await;

    let _ = peers
        .owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "notifier-2".to_owned(),
        }))
        .await
        .expect("revoke notifier-2");
    let mut saw_revoked_goodbye = false;
    while let Some(frame) =
        ws_recv_server_frame(peers.ws_secondary_relay, Duration::from_secs(3)).await
    {
        if let ServerFrame::Goodbye { reason } = frame {
            assert_eq!(reason, DisconnectReason::DeviceRevoked);
            saw_revoked_goodbye = true;
            break;
        }
    }
    assert!(saw_revoked_goodbye);
}

fn assert_daem027_offline_rotate_and_logs(paths: &HostPaths, secrets: &[&str]) {
    let store = SqliteControlStore::open(
        paths.data_dir.join("control.db"),
        ControlStoreConfig::default(),
    )
    .expect("reopen control.db offline");
    store
        .rotate_node_identity_and_clear_paired_devices(
            "node-rot-daem027",
            "fp-rot-daem027",
            999_999,
        )
        .expect("rotate clear");
    assert!(
        store
            .list_paired_device_records()
            .unwrap_or_default()
            .is_empty()
    );
    assert!(
        store
            .list_push_target_records()
            .unwrap_or_default()
            .is_empty()
    );
    store.shutdown().expect("shutdown store");
    assert_dir_zero_secret_occurrences(&paths.log_dir, secrets);
}

async fn connect_daem027_ws_peer(
    endpoint: &WsEndpoint<'_>,
    key: &SigningKey,
    device_id: &str,
    role: RemotePeerRole,
    jti: &str,
) -> (WebSocketStream<TlsStream<TcpStream>>, String) {
    let (kind, features, expected_scope) = match role {
        RemotePeerRole::Client => (
            ClientKind::RemoteSessionClient,
            Vec::new(),
            AccessScope::RemoteClient,
        ),
        RemotePeerRole::Notifier => (
            ClientKind::RemoteNotifierRelay,
            vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned()],
            AccessScope::RemoteNotifier,
        ),
        RemotePeerRole::Unknown => panic!("unexpected Unknown role"),
    };
    let (ws, accepted, jws) = connect_authenticated_ws(
        endpoint,
        WsPeerCreds {
            signing_key: key,
            device_id,
            kind,
            features: features.clone(),
            expected_scope,
            jti,
        },
    )
    .await;
    assert_eq!(accepted, features);
    (ws, jws)
}

struct Daem027Setup {
    node_id: String,
    alpha_hpke_b64: String,
    beta_hpke_b64: String,
    alpha_secret_key: <DhP256HkdfSha256 as KemTrait>::PrivateKey,
    beta_secret_key: <DhP256HkdfSha256 as KemTrait>::PrivateKey,
    ws_primary_client: WebSocketStream<TlsStream<TcpStream>>,
    ws_secondary_client: WebSocketStream<TlsStream<TcpStream>>,
    ws_primary_relay: WebSocketStream<TlsStream<TcpStream>>,
    ws_secondary_relay: WebSocketStream<TlsStream<TcpStream>>,
    relay_blob_jws: String,
    secret_audit_tokens: Vec<String>,
}

async fn setup_daem027_peers(owner: &mut InProcessProtocolClient, ws_dir: &Path) -> Daem027Setup {
    let (addr, spki) = enable_gateway_via_owner(owner).await;
    let node_id = owner.welcome_node_id.clone();

    let (alpha_client_key, alpha_client_pub, alpha_client_pem) = generate_p256_device_material(31);
    let (beta_client_key, beta_client_pub, beta_client_pem) = generate_p256_device_material(32);
    let (alpha_relay_key, alpha_relay_pub, alpha_relay_pem) = generate_p256_device_material(33);
    let (beta_relay_key, beta_relay_pub, beta_relay_pem) = generate_p256_device_material(34);
    for (dev, role, pk) in [
        ("client-a", RemotePeerRole::Client, &alpha_client_pub),
        ("client-b", RemotePeerRole::Client, &beta_client_pub),
        ("notifier-1", RemotePeerRole::Notifier, &alpha_relay_pub),
        ("notifier-2", RemotePeerRole::Notifier, &beta_relay_pub),
    ] {
        approve_device_via_owner(owner, dev, role, pk).await;
    }

    let (alpha_secret_key, alpha_pub_key) = DhP256HkdfSha256::derive_keypair(&[0x51_u8; 32]);
    let (beta_secret_key, beta_pub_key) = DhP256HkdfSha256::derive_keypair(&[0x52_u8; 32]);
    let alpha_hpke_b64 = STANDARD.encode(alpha_pub_key.to_bytes());
    let beta_hpke_b64 = STANDARD.encode(beta_pub_key.to_bytes());

    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: &node_id,
    };
    let (ws_primary_client, alpha_client_jws) = connect_daem027_ws_peer(
        &endpoint,
        &alpha_client_key,
        "client-a",
        RemotePeerRole::Client,
        "jti-daem027-ca-0001",
    )
    .await;
    let (ws_secondary_client, beta_client_jws) = connect_daem027_ws_peer(
        &endpoint,
        &beta_client_key,
        "client-b",
        RemotePeerRole::Client,
        "jti-daem027-cb-0001",
    )
    .await;
    let (mut ws_primary_relay, alpha_relay_jws) = connect_daem027_ws_peer(
        &endpoint,
        &alpha_relay_key,
        "notifier-1",
        RemotePeerRole::Notifier,
        "jti-daem027-n1-0001",
    )
    .await;
    let (ws_secondary_relay, beta_relay_jws) = connect_daem027_ws_peer(
        &endpoint,
        &beta_relay_key,
        "notifier-2",
        RemotePeerRole::Notifier,
        "jti-daem027-n2-0001",
    )
    .await;

    let relay_blob_jws = assert_daem027_notifier_unauthorized_boundaries(
        &mut ws_primary_relay,
        ws_dir,
        &endpoint,
        &alpha_relay_key,
    )
    .await;

    let secret_audit_tokens = vec![
        "AURIGA_M5_PROMPT_SECRET_991122".to_owned(),
        "AURIGA_E2E_TOOL_ARG_SECRET_9911".to_owned(),
        alpha_hpke_b64.clone(),
        beta_hpke_b64.clone(),
        alpha_client_jws,
        beta_client_jws,
        alpha_relay_jws,
        beta_relay_jws,
        relay_blob_jws.clone(),
        alpha_client_pem.lines().nth(1).unwrap_or("").to_owned(),
        beta_client_pem.lines().nth(1).unwrap_or("").to_owned(),
        alpha_relay_pem.lines().nth(1).unwrap_or("").to_owned(),
        beta_relay_pem.lines().nth(1).unwrap_or("").to_owned(),
    ];

    Daem027Setup {
        node_id,
        alpha_hpke_b64,
        beta_hpke_b64,
        alpha_secret_key,
        beta_secret_key,
        ws_primary_client,
        ws_secondary_client,
        ws_primary_relay,
        ws_secondary_relay,
        relay_blob_jws,
        secret_audit_tokens,
    }
}

#[tokio::test]
async fn daem_027_headless_tls13_dual_notifier_hpke_desktop_race_and_log_scan() {
    let tmp = TempTestDir::new("m51-daem027");
    let paths = build_test_paths(&tmp);
    let ws_dir = tmp.sub("workspace");
    fs::create_dir_all(&ws_dir).expect("workspace dir");

    let mut log_cfg = RotatingLogConfig::for_dir(&paths.log_dir);
    log_cfg.max_file_bytes = 1024;
    let log_writer = RotatingLogWriter::new(log_cfg, false);
    let log_layer = tracing_subscriber::fmt::layer()
        .with_writer(log_writer)
        .with_ansi(false);
    let subscriber = tracing_subscriber::registry().with(log_layer);
    let _log_guard = tracing::subscriber::set_default(subscriber);

    let host =
        HeadlessHost::start(new_host_config(paths.clone(), "m51-daem027")).expect("start host");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let mut setup = setup_daem027_peers(&mut owner, &ws_dir).await;
    assert!(!setup.relay_blob_jws.is_empty());

    let mut sessions = Daem027Sessions {
        owner: &mut owner,
        ws_primary_client: &mut setup.ws_primary_client,
        ws_secondary_client: &mut setup.ws_secondary_client,
        ws_primary_relay: &mut setup.ws_primary_relay,
        ws_secondary_relay: &mut setup.ws_secondary_relay,
    };
    let (primary_target, secondary_target) = register_daem027_targets_and_subscribe(
        &mut sessions,
        &setup.alpha_hpke_b64,
        &setup.beta_hpke_b64,
    )
    .await;
    let s1_id = assert_daem027_silent_burst(&mut sessions, &ws_dir).await;
    assert_daem027_perm_ask_race_and_fail_run(
        &mut sessions,
        &ws_dir,
        &setup.node_id,
        &s1_id,
        (&primary_target, &secondary_target),
        (&setup.alpha_secret_key, &setup.beta_secret_key),
    )
    .await;
    assert_daem027_cascade_revoke_and_goodbye(&mut sessions, &s1_id, &secondary_target).await;

    drop(setup.ws_primary_client);
    drop(setup.ws_secondary_client);
    drop(setup.ws_primary_relay);
    drop(setup.ws_secondary_relay);
    drop(owner);
    let host = std::sync::Arc::new(host);
    host.shutdown_with_timeout(Duration::from_secs(15))
        .await
        .expect("DAEM-027 drain");

    let token_refs: Vec<&str> = setup
        .secret_audit_tokens
        .iter()
        .map(String::as_str)
        .collect();
    assert_daem027_offline_rotate_and_logs(&paths, &token_refs);
}

#[path = "m5_remote_notifier_and_hpke/shared_client/recovery.rs"]
mod recovery;

#[path = "m5_remote_notifier_and_hpke/external_client.rs"]
mod external_client;

mod shared_client {
    use super::*;
    use auriga_client::{
        Client, Error, local,
        protocol::{CommandOutcome, SessionListParams, SubscriptionTarget, WatchTopic},
        remote,
    };
    fn list() -> CommandPayload {
        CommandPayload::SessionList(SessionListParams {
            include_archived: false,
        })
    }
    pub(super) async fn event(client: &mut Client) -> ServerFrame {
        tokio::time::timeout(Duration::from_secs(5), client.next())
            .await
            .expect("deadline")
            .expect("event")
    }
    async fn exercise(mut client: Client) -> Client {
        client.command("list".into(), list()).await.expect("send");
        assert!(matches!(
            event(&mut client).await,
            ServerFrame::CommandResult {
                outcome: CommandOutcome::Ok { .. },
                ..
            }
        ));
        for (id, topic) in [
            ("host", WatchTopic::HostStatus),
            ("sessions", WatchTopic::SessionsSummary),
        ] {
            client
                .subscribe(id.into(), SubscriptionTarget::Watch { topic })
                .await
                .expect("subscribe");
            assert!(
                matches!(event(&mut client).await,ServerFrame::WatchUpdate{subscription_id,..}if subscription_id==id)
            );
        }
        client.unsubscribe("sessions").await.expect("unsubscribe");
        client
    }
    pub(super) async fn connect(
        endpoint: &WsEndpoint<'_>,
        key: &SigningKey,
        device: &str,
        kind: ClientKind,
        jti: &str,
    ) -> Result<Client, remote::ConnectFailure> {
        let now = current_unix_secs();
        remote::connect(
            &endpoint.addr.to_string(),
            &endpoint.addr.ip().to_string(),
            endpoint.spki,
            endpoint.node_id,
            kind,
            || {
                Some(DeviceAssertion {
                    device_id: device.into(),
                    compact_jws: sign_device_es256_jws(
                        key,
                        device,
                        endpoint.node_id,
                        endpoint.spki,
                        now,
                        now + 60,
                        jti,
                        "ws",
                    ),
                })
            },
        )
        .await
        .map(Into::into)
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cltr_007_local() {
        let tmp = TempTestDir::new("cltr-local");
        let paths = build_test_paths(&tmp);
        let mut cfg = new_host_config(paths.clone(), "cltr-local");
        cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().expect("exe")]);
        let host = HeadlessHost::start(cfg).expect("host");
        let endpoint = local::LocalOwnerEndpoint::for_data_dir(&paths.data_dir).expect("endpoint");
        let open = || {
            Client::from(
                local::handshake(
                    local::LocalOwnerStream::try_connect(&endpoint).expect("ipc"),
                    ClientKind::LocalWorkbench,
                    None,
                    Duration::from_secs(5),
                )
                .expect("welcome"),
            )
        };
        let old = exercise(open()).await;
        let mut fresh = old.reconnect(open()).await.expect("resume");
        assert!(
            matches!(event(&mut fresh).await,ServerFrame::WatchUpdate{subscription_id,..}if subscription_id=="host")
        );
        drop(fresh);
        host.shutdown().await;
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cltr_007_remote() {
        let tmp = TempTestDir::new("cltr-remote");
        let host = HeadlessHost::start(new_host_config(build_test_paths(&tmp), "cltr-remote"))
            .expect("host");
        let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
        let (addr, spki) = enable_gateway_via_owner(&mut owner).await;
        let node = owner.welcome_node_id.clone();
        let ep = WsEndpoint {
            addr,
            spki: &spki,
            node_id: &node,
        };
        let (key, public, _) = generate_p256_device_material(61);
        approve_device_via_owner(&mut owner, "cltr-client", RemotePeerRole::Client, &public).await;
        let kind = ClientKind::RemoteSessionClient;
        assert!(matches!(
            remote::connect(
                &addr.to_string(),
                &addr.ip().to_string(),
                &"0".repeat(64),
                &node,
                kind,
                || panic!("must not sign")
            )
            .await,
            Err(remote::ConnectFailure::SpkiMismatch(_))
        ));
        let dial = |jti| connect(&ep, &key, "cltr-client", kind, jti);
        let old = exercise(dial("jti-cltr-client-0001").await.expect("dial")).await;
        let mut fresh = old
            .reconnect(dial("jti-cltr-client-0002").await.expect("dial"))
            .await
            .expect("resume");
        assert!(
            matches!(event(&mut fresh).await,ServerFrame::WatchUpdate{subscription_id,..}if subscription_id=="host")
        );
        owner
            .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
                device_id: "cltr-client".into(),
            }))
            .await
            .expect("revoke");
        tokio::time::timeout(Duration::from_secs(5), async {
            while fresh.next().await.is_ok() {}
        })
        .await
        .expect("closed");
        assert_eq!(
            fresh.command("again".into(), list()).await,
            Err(Error::Closed)
        );
        assert!(dial("jti-cltr-client-0003").await.is_err());

        let ws_dir = tmp.sub("workspace");
        fs::create_dir_all(&ws_dir).expect("dir");
        check_relay(&mut owner, &ep, &ws_dir).await;
        host.shutdown().await;
    }
    async fn check_relay(owner: &mut InProcessProtocolClient, ep: &WsEndpoint<'_>, ws_dir: &Path) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        auriga_node::test_support::FRAME_OBSERVER
            .set(|id| {
                if id == "cltr-relay" {
                    COUNT.fetch_add(1, Ordering::Relaxed);
                }
            })
            .expect("observer");
        let kind = ClientKind::RemoteSessionClient;
        let (relay, public, _) = generate_p256_device_material(62);
        approve_device_via_owner(owner, "cltr-relay", RemotePeerRole::Notifier, &public).await;
        assert!(
            connect(ep, &relay, "cltr-relay", kind, "jti-cltr-relay-0001")
                .await
                .is_err()
        );
        let mut client = connect(
            ep,
            &relay,
            "cltr-relay",
            ClientKind::RemoteNotifierRelay,
            "jti-cltr-relay-0002",
        )
        .await
        .expect("relay");
        assert_eq!(client.sent_frames(), 0);
        assert_eq!(
            client.command("list".into(), list()).await,
            Err(Error::Denied)
        );
        for t in [
            SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
            SubscriptionTarget::CursorStream {
                stream_id: "test".into(),
                resume_cursor: None,
            },
        ] {
            assert_eq!(
                client.subscribe("denied".into(), t).await,
                Err(Error::Denied)
            );
        }
        for (key, command) in extension_access::relay_commands() {
            assert_eq!(
                client.command(key.into(), command).await,
                Err(Error::Denied)
            );
            assert_eq!(client.sent_frames(), 0);
        }
        assert_eq!(client.sent_frames(), 0);
        client
            .subscribe(
                "digest".into(),
                SubscriptionTarget::Watch {
                    topic: WatchTopic::AttentionDigest,
                },
            )
            .await
            .expect("digest");
        assert!(matches!(
            event(&mut client).await,
            ServerFrame::WatchUpdate {
                state: WatchState::AttentionDigest(_),
                ..
            }
        ));
        assert_eq!(client.sent_frames(), 1);
        assert_eq!(COUNT.load(Ordering::Relaxed), 1);
        trigger_alert(owner, ep, ws_dir, &mut client).await;
        assert_eq!(COUNT.load(Ordering::Relaxed), 1);
    }
    async fn trigger_alert(
        owner: &mut InProcessProtocolClient,
        ep: &WsEndpoint<'_>,
        ws_dir: &Path,
        client: &mut Client,
    ) {
        let (key, public, _) = generate_p256_device_material(63);
        approve_device_via_owner(owner, "cltr-target", RemotePeerRole::Client, &public).await;
        let mut target = connect(
            ep,
            &key,
            "cltr-target",
            ClientKind::RemoteSessionClient,
            "jti-cltr-target-0001",
        )
        .await
        .expect("target");
        let (sk, pk) = DhP256HkdfSha256::derive_keypair(&[0x73; 32]);
        target
            .command(
                "register".into(),
                CommandPayload::PushTargetRegister(PushTargetRegisterParams {
                    notifier_device_id: "cltr-relay".into(),
                    hpke_public_key_b64: STANDARD.encode(pk.to_bytes()),
                }),
            )
            .await
            .expect("register");
        let ServerFrame::CommandResult {
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::PushTargetRegister(reg),
                },
            ..
        } = event(&mut target).await
        else {
            panic!("register")
        };
        let CommandResponse::SessionCreate(s1) = owner
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: ws_dir.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: Some("DAEM-027 S1".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("create s1")
        else {
            panic!("expected SessionCreate");
        };
        let _ = owner
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: s1.session_id,
                text: "[PERM_ASK]".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("perm ask prompt");

        let ServerFrame::WatchUpdate {
            state: WatchState::AttentionDigest(alerts),
            ..
        } = event(client).await
        else {
            panic!("alert")
        };
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].push_target_id, reg.push_target_id);
        assert_eq!(
            alerts[0].ciphertext.len(),
            ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
        );
        assert_eq!(
            open_attention_digest_envelope(ep.node_id, &sk, &alerts[0])
                .expect("decrypt")
                .pending_approval_count,
            1
        );
    }
}
