//! Milestone 5-2 `auri probe` 隔离边界、五剧本闭环及三方同连并发抢批总验收集成测试。
//!
//! 覆盖范围：`DAEM-028`、`DAEM-029`。

mod support;
#[path = "m5_probe_and_cross_client_e2e/transcript_recovery.rs"]
mod transcript_recovery;

use std::fs;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::hpke_digest::{self, ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS};
#[path = "support/digest_receiver.rs"]
mod digest_receiver;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, init_host_logging};
use auriga_node::test_support::probe_harness::{
    PROBE_TRIGGER_ELICITATION, PROBE_TRIGGER_FAIL, PROBE_TRIGGER_LAG, PROBE_TRIGGER_PLAN_CHECKLIST,
    PROBE_TRIGGER_STEER, PROBE_TRIGGER_SUBAGENT_APPROVAL, PROBE_UNSUPPORTED_HARNESS_ID,
    ProbeHarnessPort,
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, execute_local_admin_rpc};
use auriga_node::test_support::{
    PAIR_ROUTE_PATH, RemotePairingSubmitOutcome, extract_cert_spki_der, sha256_hex,
};
use auriga_platform::ipc::LocalOwnerEndpoint;
use auriga_protocol::{
    AccessScope, ApprovalCardStatus, ApprovalDecideParams, AttentionDigestEnvelope,
    AttentionUrgency, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceApproveParams, DeviceAssertion, DeviceRevokeParams,
    DisconnectReason, DriverTrackWire, ElicitationCardStatus, ElicitationDecisionInput,
    ElicitationQuestionAnswerWire, ElicitationRespondParams, EmptyCommandParams,
    ExternalSessionPreviewParams, ExternalSessionPromptParams, ExternalSessionsListParams,
    FEATURE_ATTENTION_DIGEST_HPKE_V1, FEATURE_PUSH_TARGET_BINDING_V1, HelloFrame,
    PairingRequestDecideParams, PermissionDecisionInput, PushTargetRegisterParams,
    RemoteEnableParams, RemotePeerRole, ServerFrame, SessionCancelParams,
    SessionConfigUpdateParams, SessionCreateParams, SessionHistoryPageParams, SessionListParams,
    SessionPromptParams, SessionSteerParams, StreamResumeCursor, SubscriptionCloseReason,
    SubscriptionTarget, TimelineItemKind, TurnPageDirectionWire, WatchState, WatchTopic,
    WorkspaceFilesListParams, WorkspaceReadFileParams,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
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
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use auriga_node::test_support::harness_adapter::HarnessRegistryConfig;
use support::{InProcessProtocolClient, TempTestDir, assert_dir_zero_secret_occurrences};

fn auri_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_auri"))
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
    seed[0] = seed_byte.wrapping_add(7).max(1);
    let secret = SecretKey::from_slice(&seed).expect("valid p256 seed");
    let spki_doc = secret.public_key().to_public_key_der().expect("spki der");
    let spki_b64 = STANDARD.encode(spki_doc.as_bytes());
    let pkcs8_der = secret.to_pkcs8_der().expect("pkcs8 der");
    let pkcs8_b64 = STANDARD.encode(pkcs8_der.as_bytes());
    (SigningKey::from(secret), spki_b64, pkcs8_b64)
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

async fn http_post_json(
    addr: SocketAddr,
    expected_spki_hex: &str,
    path: &str,
    body_json: &serde_json::Value,
) -> (u16, String) {
    let tls = connect_tls13_pinned(addr, expected_spki_hex)
        .await
        .expect("tls for http post");
    let (mut sender, conn) = http1::handshake(TokioIo::new(tls))
        .await
        .expect("http1 handshake");
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let payload = serde_json::to_vec(body_json).expect("serialize json body");
    let req = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(http::header::HOST, "localhost")
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(payload)))
        .expect("build http post");
    let resp = sender.send_request(req).await.expect("send http post");
    let status = resp.status().as_u16();
    let body_bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    (status, String::from_utf8_lossy(&body_bytes).into_owned())
}

async fn http_get_blob_with_auth(
    addr: SocketAddr,
    expected_spki_hex: &str,
    path: &str,
    device_id: &str,
    bearer_jws: &str,
    range: Option<&str>,
) -> (u16, Vec<u8>) {
    let tls = connect_tls13_pinned(addr, expected_spki_hex)
        .await
        .expect("tls for http get blob");
    let (mut sender, conn) = http1::handshake(TokioIo::new(tls))
        .await
        .expect("http1 handshake");
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let req = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(http::header::HOST, "localhost")
        .header(http::header::AUTHORIZATION, format!("Bearer {bearer_jws}"))
        .header("x-auriga-device-id", device_id);
    let req = if let Some(range) = range {
        req.header(http::header::RANGE, range)
    } else {
        req
    };
    let req = req
        .body(Full::new(Bytes::new()))
        .expect("build http get blob");
    let resp = sender.send_request(req).await.expect("send http get blob");
    let status = resp.status().as_u16();
    let body_bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect blob body")
        .to_bytes();
    (status, body_bytes.to_vec())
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

async fn ws_send_command_collecting(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    request_id: &str,
    command: CommandPayload,
    buffered: &mut Vec<ServerFrame>,
) -> Result<CommandResponse, (ContractErrorCategory, String)> {
    ws_send_frame(
        ws,
        &ClientFrame::Command {
            request_id: request_id.to_owned(),
            command,
        },
    )
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let now = tokio::time::Instant::now();
        assert!(
            now < deadline,
            "timed out waiting ws command `{request_id}`"
        );
        let frame = ws_recv_server_frame(ws, deadline - now)
            .await
            .unwrap_or_else(|| panic!("ws closed while waiting command `{request_id}`"));
        if let ServerFrame::CommandResult {
            request_id: rid,
            outcome,
        } = &frame
            && rid == request_id
        {
            return match outcome.clone() {
                CommandOutcome::Ok { response } => Ok(response),
                CommandOutcome::Err { category, message } => Err((category, message)),
            };
        }
        buffered.push(frame);
    }
}

async fn ws_send_command(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    request_id: &str,
    command: CommandPayload,
) -> Result<CommandResponse, (ContractErrorCategory, String)> {
    let mut ignored = Vec::new();
    ws_send_command_collecting(ws, request_id, command, &mut ignored).await
}

struct WsEndpoint<'a> {
    addr: SocketAddr,
    spki: &'a str,
    node_id: &'a str,
}

async fn connect_authenticated_ws(
    endpoint: &WsEndpoint<'_>,
    signing_key: &SigningKey,
    device_id: &str,
    kind: ClientKind,
    features: Vec<String>,
    expected_scope: AccessScope,
    jti: &str,
) -> (WebSocketStream<TlsStream<TcpStream>>, Vec<String>, String) {
    let mut ws = connect_remote_wss(endpoint.addr, endpoint.spki).await;
    let now = current_unix_secs();
    let jws = sign_device_es256_jws(
        signing_key,
        device_id,
        endpoint.node_id,
        endpoint.spki,
        now,
        now + 60,
        jti,
        "ws",
    );
    let mut hello = HelloFrame::current(kind);
    hello.features = features;
    ws_send_frame(
        &mut ws,
        &ClientFrame::Hello {
            hello,
            device_assertion: Some(DeviceAssertion {
                device_id: device_id.to_owned(),
                compact_jws: jws.clone(),
            }),
        },
    )
    .await;
    match ws_recv_server_frame(&mut ws, Duration::from_secs(3)).await {
        Some(ServerFrame::Welcome { welcome }) => {
            assert_eq!(welcome.granted_scope, expected_scope);
            (ws, welcome.accepted_features, jws)
        }
        other => panic!("expected Welcome for {device_id}, got {other:?}"),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbeReadyJson {
    mode: String,
    node_id: String,
    identity_fingerprint: String,
    remote_listen_addr: String,
    tls_spki_fingerprint: String,
    pairing_code: String,
    pairing_expires_at_ms: i64,
    local_owner_endpoint: String,
    data_dir: String,
    log_dir: String,
    workspace_dir: String,
    scenarios: Vec<String>,
}

struct ChildKillGuard {
    child: Option<Child>,
    managed_dirs: Vec<PathBuf>,
}

impl ChildKillGuard {
    fn new(child: Child) -> Self {
        Self {
            child: Some(child),
            managed_dirs: Vec::new(),
        }
    }

    fn track_dir(&mut self, dir: PathBuf) {
        self.managed_dirs.push(dir);
    }

    fn wait_exit(&mut self) -> std::process::ExitStatus {
        let mut child = self.child.take().expect("child already taken");
        child.wait().expect("wait child process")
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        for dir in &self.managed_dirs {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn spawn_isolated_probe(extra_args: &[&str]) -> (ChildKillGuard, ProbeReadyJson, String) {
    let mut cmd = Command::new(auri_bin_path());
    cmd.arg("probe");
    for arg in extra_args {
        cmd.arg(arg);
    }
    for key in [
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "GEMINI_API_KEY",
        "CODEX_HOME",
        "PI_CODING_AGENT_DIR",
        "AURIGA_KEYVAULT_PREFER_HARDWARE",
    ] {
        cmd.env_remove(key);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("spawn auri probe");
    let stdout = child.stdout.take().expect("probe stdout pipe");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let n = reader.read_line(&mut line).expect("read ready json line");
    assert!(n > 0, "auri probe 必须向 stdout 输出单行就绪 JSON");
    let parsed: ProbeReadyJson =
        serde_json::from_str(line.trim()).expect("解析 auri probe 就绪 JSON");
    let guard = ChildKillGuard::new(child);
    (guard, parsed, line)
}

fn decode_pairing_token_from_code(code: &str) -> String {
    let payload_b64 = code
        .strip_prefix("auriga-pair:v1:")
        .expect("pairing code prefix");
    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .expect("decode base64url pairing payload");
    let val: serde_json::Value = serde_json::from_slice(&decoded).expect("parse pairing payload");
    val.get("pairingToken")
        .and_then(serde_json::Value::as_str)
        .expect("pairingToken")
        .to_owned()
}

fn run_auri_cli(args: &[&str]) -> (i32, String, String) {
    let mut cmd = Command::new(auri_bin_path());
    for arg in args {
        cmd.arg(arg);
    }
    cmd.env("AURIGA_KEYVAULT_PREFER_HARDWARE", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd.output().expect("run auri cli");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const PROBE_MAIN_SUBSCRIPTION: &str = "sub-main";

// 上一回合的结束帧可能先于本次审批到达。先耗尽命令回执前缓存的帧，再从同一订阅等新卡。
async fn wait_ws_pending_approval(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    session_id: &str,
    prebuffered: Vec<ServerFrame>,
    seen: &mut std::collections::BTreeSet<String>,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    let mut buffered = prebuffered.into_iter();
    loop {
        let remaining = deadline.checked_duration_since(tokio::time::Instant::now())?;
        let next = match buffered.next() {
            Some(frame) => frame,
            None => ws_recv_server_frame(ws, remaining).await?,
        };
        if let ServerFrame::StreamDelta {
            subscription_id,
            frame,
        } = next
            && subscription_id == PROBE_MAIN_SUBSCRIPTION
            && frame.stream_id == session_id
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
            && seen.insert(card.approval_id.clone())
        {
            assert_eq!(card.options.len(), 3);
            assert!(card.subagent_session_id.is_some());
            assert!(!card.approval_id.is_empty());
            return Some(card.approval_id);
        }
    }
}

async fn wait_ws_turn_complete_and_collect_items(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    session_id: &str,
    prebuffered: Vec<ServerFrame>,
) -> (
    Vec<auriga_protocol::TimelineItemKind>,
    Vec<(u64, String)>,
    Option<String>,
) {
    let mut kinds = Vec::new();
    let mut seqs = Vec::new();
    let mut queue: std::collections::VecDeque<ServerFrame> = prebuffered.into();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    loop {
        let now = tokio::time::Instant::now();
        assert!(now < deadline, "等待探针回合结束超时");
        let next = if let Some(f) = queue.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(ws, Duration::from_millis(250)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next {
            kinds.push(frame.delta.kind);
            seqs.push((frame.stamp.event_seq().get(), frame.delta.item_key.clone()));
            if let Some(card) = frame.delta.approval_card
                && card.status == ApprovalCardStatus::Pending
            {
                assert_eq!(card.options.len(), 3);
                assert!(card.subagent_session_id.is_some());
                return (kinds, seqs, Some(card.approval_id));
            }
            if frame.delta.kind == TimelineItemKind::AssistantMessage
                && frame.delta.is_complete
                && (frame.delta.text_delta.is_none()
                    || frame
                        .delta
                        .text_delta
                        .as_deref()
                        .is_some_and(|t| t.contains("[probe-reply:") || t.contains("Root summary")))
            {
                return (kinds, seqs, None);
            }
        } else if next.is_none() {
            let mut poll_buf = Vec::new();
            let poll_res = ws_send_command_collecting(
                ws,
                &format!("poll-idle-{}", current_unix_secs()),
                CommandPayload::SessionList(SessionListParams::default()),
                &mut poll_buf,
            )
            .await;
            queue.extend(poll_buf);
            if let Ok(CommandResponse::SessionList(list)) = poll_res
                && list
                    .sessions
                    .iter()
                    .find(|s| s.session_id == session_id)
                    .is_some_and(|s| !s.is_running)
                && queue.is_empty()
            {
                return (kinds, seqs, None);
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn daem_028_auri_probe_isolation_non_loopback_reject_eight_scenarios_and_cleanup() {
    // 1. 未显式允许 --allow-non-loopback 绑定 0.0.0.0:0 时必须启动即拒斥。
    let (bad_code, _bad_out, bad_err) = run_auri_cli(&["probe", "--listen", "0.0.0.0:0"]);
    assert_ne!(
        bad_code, 0,
        "0.0.0.0:0 未加 --allow-non-loopback 必须非零失败"
    );
    assert!(
        bad_err.contains("回环") || bad_err.contains("allow-non-loopback"),
        "stderr 应清晰说明回环安全限制：{bad_err}"
    );

    // 2. 启动隔离 auri probe，验证单行脱敏就绪 JSON（含 8 大剧本及确定性样本工作区）。
    let (mut probe_guard, ready, raw_ready_line) = spawn_isolated_probe(&[]);
    let auto_root = Path::new(&ready.data_dir)
        .parent()
        .expect("auto temp root")
        .to_path_buf();
    probe_guard.track_dir(auto_root.clone());

    assert_eq!(ready.mode, "probe");
    assert!(!ready.node_id.is_empty());
    assert!(!ready.identity_fingerprint.is_empty());
    assert!(ready.remote_listen_addr.starts_with("127.0.0.1:"));
    assert_eq!(ready.tls_spki_fingerprint.len(), 64);
    assert!(ready.pairing_code.starts_with("auriga-pair:v1:"));
    assert!(ready.pairing_expires_at_ms > 0);
    assert!(!ready.local_owner_endpoint.is_empty());
    assert!(Path::new(&ready.data_dir).exists());
    assert!(Path::new(&ready.log_dir).exists());
    assert!(Path::new(&ready.workspace_dir).exists());
    assert_eq!(
        ready.scenarios,
        vec![
            "standard",
            "subagent_approval",
            "fail",
            "lag",
            "external_sessions",
            "plan_checklist",
            "elicitation",
            "workspace_fs",
        ]
    );
    assert!(Path::new(&ready.workspace_dir).join("README.md").is_file());
    assert!(
        Path::new(&ready.workspace_dir)
            .join("src/probe_sample.rs")
            .is_file()
    );
    assert!(
        Path::new(&ready.workspace_dir)
            .join("docs/probe_large.txt")
            .is_file()
    );
    assert!(!raw_ready_line.contains("PRIVATE KEY"));

    // 3. 用就绪 JSON 中的配对码完成真实 2A 在线配对与批准。
    let listen_addr: SocketAddr = ready.remote_listen_addr.parse().expect("parse listen addr");
    let pairing_token = decode_pairing_token_from_code(&ready.pairing_code);
    let (client_key, client_spki_b64, _pkcs8) = generate_p256_device_material(21);
    let (pair_status, pair_body) = http_post_json(
        listen_addr,
        &ready.tls_spki_fingerprint,
        PAIR_ROUTE_PATH,
        &json!({
            "pairingToken": pairing_token,
            "deviceId": "probe-mobile-1",
            "role": "client",
            "publicKeyB64": client_spki_b64,
        }),
    )
    .await;
    assert_eq!(pair_status, 202, "2A pair submit failed: {pair_body}");
    let submit_out: RemotePairingSubmitOutcome =
        serde_json::from_str(&pair_body).expect("parse 2A submit outcome");

    let data_dir_path = PathBuf::from(&ready.data_dir);
    let req_id_clone = submit_out.request_id.clone();
    let decide_res = tokio::task::spawn_blocking(move || {
        let ep = LocalOwnerEndpoint::for_data_dir(&data_dir_path).expect("local owner endpoint");
        execute_local_admin_rpc(
            &ep,
            CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                request_id: req_id_clone,
                approve: true,
                granted_role: None,
            }),
            Duration::from_secs(3),
        )
    })
    .await
    .expect("approve join")
    .expect("pairing_request_decide via local IPC");
    assert!(matches!(
        decide_res,
        CommandResponse::PairingRequestDecide(_)
    ));

    // 通过本机管理 RPC 查询 HarnessConfigList，校验 codex (Native) 与 pi (StandardAcp) 能力矩阵。
    let cfg_dir = PathBuf::from(&ready.data_dir);
    let CommandResponse::HarnessConfigList(probe_cfgs) = tokio::task::spawn_blocking(move || {
        let ep = LocalOwnerEndpoint::for_data_dir(&cfg_dir).expect("local owner endpoint");
        execute_local_admin_rpc(
            &ep,
            CommandPayload::HarnessConfigList(EmptyCommandParams {}),
            Duration::from_secs(3),
        )
    })
    .await
    .expect("harness_config_list join")
    .expect("harness_config_list rpc") else {
        panic!("expected HarnessConfigList");
    };
    let codex_cfg = probe_cfgs
        .harnesses
        .iter()
        .find(|h| h.harness_id == "codex")
        .expect("codex runtime config");
    assert_eq!(codex_cfg.capabilities.driver_track, DriverTrackWire::Native);
    assert!(codex_cfg.capabilities.supports_steer);
    assert!(codex_cfg.capabilities.supports_effort);
    assert_eq!(
        codex_cfg.capabilities.models,
        vec!["gpt-5.3-codex".to_owned(), "gpt-5.4-codex".to_owned()]
    );
    let pi_cfg = probe_cfgs
        .harnesses
        .iter()
        .find(|h| h.harness_id == "pi")
        .expect("pi runtime config");
    assert_eq!(
        pi_cfg.capabilities.driver_track,
        DriverTrackWire::StandardAcp
    );
    assert!(!pi_cfg.capabilities.supports_steer);
    assert!(!pi_cfg.capabilities.supports_effort);

    // 4. 经真实 Direct TLS 1.3 + ES256 JWS 连接探针节点，演练全五类剧本。
    let endpoint = WsEndpoint {
        addr: listen_addr,
        spki: &ready.tls_spki_fingerprint,
        node_id: &ready.node_id,
    };
    let (mut ws, _, _) = connect_authenticated_ws(
        &endpoint,
        &client_key,
        "probe-mobile-1",
        ClientKind::RemoteSessionClient,
        vec![],
        AccessScope::RemoteClient,
        "jti-daem028-probe-0001",
    )
    .await;

    // 剧本 (a): 常规提示词 3-delta
    let CommandResponse::SessionCreate(created) = ws_send_command(
        &mut ws,
        "daem028-create",
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "codex".to_owned(),
            title: Some("Probe E2E".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("create probe session") else {
        panic!("expected SessionCreate");
    };
    ws_send_frame(
        &mut ws,
        &ClientFrame::Subscribe {
            subscription_id: PROBE_MAIN_SUBSCRIPTION.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: None,
            },
        },
    )
    .await;
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-std-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "hello probe world".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf,
    )
    .await
    .expect("std prompt");
    let (std_kinds, std_seqs, _) =
        wait_ws_turn_complete_and_collect_items(&mut ws, &created.session_id, buf).await;
    assert!(std_kinds.contains(&TimelineItemKind::ReasoningBlock));
    assert!(std_kinds.contains(&TimelineItemKind::ToolCall));
    assert!(std_kinds.contains(&TimelineItemKind::AssistantMessage));
    let early_seq = std_seqs.first().map_or(1, |(s, _)| *s);

    // 剧本 (b): [PROBE_SUBAGENT_APPROVAL] 批准收口 + 取消收口
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-sub-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("run {PROBE_TRIGGER_SUBAGENT_APPROVAL}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf,
    )
    .await
    .expect("subagent approval prompt");
    let mut seen_approvals = std::collections::BTreeSet::new();
    let apr_id =
        wait_ws_pending_approval(&mut ws, &created.session_id, buf, &mut seen_approvals).await;
    let apr_id = apr_id.expect("pending approval id");
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-sub-decide",
        CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: created.session_id.clone(),
            approval_id: apr_id,
            decision: PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        }),
        &mut buf,
    )
    .await
    .expect("approval decide ok");
    let _ = wait_ws_turn_complete_and_collect_items(&mut ws, &created.session_id, buf).await;

    // 剧本 (b-cancelled): 合法提交 ApprovalDecide(Cancelled) 拒批 -> 必须返回 Ok(Cancelled) 而非 InvalidRequest
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-sub-reject-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("reject check {PROBE_TRIGGER_SUBAGENT_APPROVAL}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf,
    )
    .await
    .expect("subagent reject prompt");
    let apr_reject_id =
        wait_ws_pending_approval(&mut ws, &created.session_id, buf, &mut seen_approvals).await;
    let apr_reject_id = apr_reject_id.expect("pending approval id for cancelled decision");
    let mut buf = Vec::new();
    let CommandResponse::ApprovalDecide(decided_cancel) = ws_send_command_collecting(
        &mut ws,
        "daem028-sub-decide-cancelled",
        CommandPayload::ApprovalDecide(ApprovalDecideParams {
            session_id: created.session_id.clone(),
            approval_id: apr_reject_id,
            decision: PermissionDecisionInput::Cancelled,
        }),
        &mut buf,
    )
    .await
    .expect("approval decide Cancelled must commit cleanly") else {
        panic!("expected ApprovalDecide response");
    };
    assert!(decided_cancel.applied, "合法 Cancelled 拒批裁决必须被应用");
    let _ = wait_ws_turn_complete_and_collect_items(&mut ws, &created.session_id, buf).await;

    // 剧本 (b-cancel): 再次触发审批后通过 session_cancel 取消收口
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-sub-cancel-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("cancel check {PROBE_TRIGGER_SUBAGENT_APPROVAL}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf,
    )
    .await
    .expect("subagent cancel prompt");
    let apr_cancel_id =
        wait_ws_pending_approval(&mut ws, &created.session_id, buf, &mut seen_approvals).await;
    assert!(apr_cancel_id.is_some());
    let _ = ws_send_command(
        &mut ws,
        "daem028-cancel",
        CommandPayload::SessionCancel(SessionCancelParams {
            session_id: created.session_id.clone(),
        }),
    )
    .await
    .expect("cancel session");

    // 剧本 (c): [PROBE_FAIL] 校验故障文本增量与失败态收口
    let mut buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-fail-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("trigger {PROBE_TRIGGER_FAIL}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf,
    )
    .await
    .expect("fail prompt");
    let _ = wait_ws_turn_complete_and_collect_items(&mut ws, &created.session_id, buf).await;
    let CommandResponse::SessionHistoryPage(fail_hist) = ws_send_command(
        &mut ws,
        "daem028-fail-hist",
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: created.session_id.clone(),
            generation: None,
            cursor_turn: None,
            turns_per_page: Some(2),
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::BackwardFromLatest),
        }),
    )
    .await
    .expect("fail history page") else {
        panic!("expected SessionHistoryPage");
    };
    assert!(
        fail_hist
            .items
            .iter()
            .any(|it| it.text.contains("probe simulated deterministic failure")),
        "[PROBE_FAIL] 必须记录受控故障文本增量"
    );

    // 剧本 (d): [PROBE_LAG] -> 退订 -> 发射 560 帧独立 Delta 驱逐 512 重放环 -> 过期游标重续触发 StreamLagged
    ws_send_frame(
        &mut ws,
        &ClientFrame::Unsubscribe {
            subscription_id: PROBE_MAIN_SUBSCRIPTION.to_owned(),
        },
    )
    .await;
    for _ in 0..64 {
        match ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await {
            Some(ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: SubscriptionCloseReason::Unsubscribed,
            }) if subscription_id == PROBE_MAIN_SUBSCRIPTION => break,
            Some(_) => {}
            None => break,
        }
    }
    let _ = ws_send_command(
        &mut ws,
        "daem028-lag-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("trigger {PROBE_TRIGGER_LAG}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("lag prompt");

    let lag_idle_deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        assert!(
            tokio::time::Instant::now() < lag_idle_deadline,
            "560帧滞后回合未完结"
        );
        if let Ok(CommandResponse::SessionList(list)) = ws_send_command(
            &mut ws,
            &format!("lag-wait-{}", current_unix_secs()),
            CommandPayload::SessionList(SessionListParams::default()),
        )
        .await
            && list
                .sessions
                .iter()
                .find(|s| s.session_id == created.session_id)
                .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    ws_send_frame(
        &mut ws,
        &ClientFrame::Subscribe {
            subscription_id: "sub-lag-resume".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: Some(StreamResumeCursor {
                    generation: created.generation,
                    last_event_seq: early_seq,
                }),
            },
        },
    )
    .await;
    let mut target = 0;
    let mut saw_lagged = false;
    let mut saw_closed_lagged = false;
    for _ in 0..8 {
        match ws_recv_server_frame(&mut ws, Duration::from_secs(2)).await {
            Some(ServerFrame::StreamLagged { notice, .. }) => {
                saw_lagged = true;
                target = notice.watermark_event_seq;
                assert!(target > early_seq);
            }
            Some(ServerFrame::SubscriptionClosed {
                reason: SubscriptionCloseReason::Lagged,
                ..
            }) => {
                saw_closed_lagged = true;
            }
            Some(_) => {}
            None => break,
        }
        if saw_lagged && saw_closed_lagged {
            break;
        }
    }
    assert!(
        saw_lagged && saw_closed_lagged,
        "携过期游标必须触发 StreamLagged 与 SubscriptionClosed(Lagged)"
    );

    let boundary = recover_probe_history(
        &mut ws,
        &created.session_id,
        created.generation,
        early_seq,
        target,
    )
    .await;
    ws_send_frame(
        &mut ws,
        &ClientFrame::Subscribe {
            subscription_id: "sub-lag-catchup-ok".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: Some(StreamResumeCursor {
                    generation: created.generation,
                    last_event_seq: boundary,
                }),
            },
        },
    )
    .await;
    let mut buf_post_lag = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-post-lag-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "after lag catchup ok".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buf_post_lag,
    )
    .await
    .expect("post lag prompt");
    assert!(
        !buf_post_lag
            .iter()
            .any(|f| matches!(f, ServerFrame::StreamLagged { .. })),
        "按主子共同边界重续不得再次触发 StreamLagged"
    );
    let (post_kinds, _, _) =
        wait_ws_turn_complete_and_collect_items(&mut ws, &created.session_id, buf_post_lag).await;
    assert!(post_kinds.contains(&TimelineItemKind::AssistantMessage));

    // 剧本 (e): 外部原生会话分页 / 预览 / 登记 + unsupported-harness -> CapabilityUnsupported
    let CommandResponse::ExternalSessionsList(ext_p1) = ws_send_command(
        &mut ws,
        "daem028-ext-1",
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "codex".to_owned(),
            cursor: None,
        }),
    )
    .await
    .expect("ext page 1") else {
        panic!("expected ExternalSessionsList");
    };
    assert_eq!(ext_p1.sessions.len(), 2);
    assert_eq!(ext_p1.next_cursor.as_deref(), Some("page-2"));

    let CommandResponse::ExternalSessionsList(ext_p2) = ws_send_command(
        &mut ws,
        "daem028-ext-2",
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "codex".to_owned(),
            cursor: ext_p1.next_cursor,
        }),
    )
    .await
    .expect("ext page 2") else {
        panic!("expected ExternalSessionsList page 2");
    };
    assert_eq!(ext_p2.sessions[0].native_session_id, "probe-ext-03");

    let CommandResponse::ExternalSessionPreview(ext_prev) = ws_send_command(
        &mut ws,
        "daem028-ext-preview",
        CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "codex".to_owned(),
            native_session_id: "probe-ext-01".to_owned(),
        }),
    )
    .await
    .expect("ext preview") else {
        panic!("expected ExternalSessionPreview");
    };
    assert!(
        ext_prev
            .items
            .iter()
            .any(|i| i.kind == TimelineItemKind::ToolCall)
    );

    let CommandResponse::ExternalSessionPrompt(ext_reg) = ws_send_command(
        &mut ws,
        "daem028-ext-prompt",
        CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "codex".to_owned(),
            native_session_id: "probe-ext-01".to_owned(),
            title: Some("Resumed Probe External".to_owned()),
            text: Some("continue external".to_owned()),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("ext resume prompt") else {
        panic!("expected ExternalSessionPrompt");
    };
    assert!(!ext_reg.session_id.is_empty());

    let unsup_err = ws_send_command(
        &mut ws,
        "daem028-unsupported-ext",
        CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: PROBE_UNSUPPORTED_HARNESS_ID.to_owned(),
            cursor: None,
        }),
    )
    .await
    .expect_err("unsupported harness external_sessions_list must fail");
    assert_eq!(unsup_err.0, ContractErrorCategory::CapabilityUnsupported);

    let unsup_prev_err = ws_send_command(
        &mut ws,
        "daem028-unsupported-preview",
        CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: PROBE_UNSUPPORTED_HARNESS_ID.to_owned(),
            native_session_id: "probe-ext-01".to_owned(),
        }),
    )
    .await
    .expect_err("unsupported harness preview must fail");
    assert_eq!(
        unsup_prev_err.0,
        ContractErrorCategory::CapabilityUnsupported
    );

    // 样本工作区文件枚举 + 内联读取 + 大载荷 Blob 分片标记验证。
    let CommandResponse::WorkspaceFilesList(ws_files) = ws_send_command(
        &mut ws,
        "daem028-ws-files",
        CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
            session_id: created.session_id.clone(),
            changed_only: false,
            path_prefix: None,
        }),
    )
    .await
    .expect("workspace_files_list") else {
        panic!("expected WorkspaceFilesList");
    };
    assert!(
        ws_files
            .files
            .iter()
            .any(|f| f.path == "src/probe_sample.rs")
    );
    assert!(
        ws_files
            .files
            .iter()
            .any(|f| f.path == "docs/probe_large.txt")
    );

    let CommandResponse::WorkspaceReadFile(inline_file) = ws_send_command(
        &mut ws,
        "daem028-read-inline",
        CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: created.session_id.clone(),
            path: "src/probe_sample.rs".to_owned(),
            include_base: false,
        }),
    )
    .await
    .expect("read small inline sample") else {
        panic!("expected WorkspaceReadFile inline");
    };
    assert!(
        inline_file
            .content
            .as_deref()
            .is_some_and(|c| c.contains("probe_greeting"))
    );
    assert!(inline_file.content_blob_id.is_none());

    let CommandResponse::WorkspaceReadFile(large_file) = ws_send_command(
        &mut ws,
        "daem028-read-large",
        CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: created.session_id.clone(),
            path: "docs/probe_large.txt".to_owned(),
            include_base: false,
        }),
    )
    .await
    .expect("read large sample") else {
        panic!("expected WorkspaceReadFile blob");
    };
    let large_blob_id = large_file
        .content_blob_id
        .expect("expected content_blob_id");
    let now_blob = current_unix_secs();
    let blob_jws = sign_device_es256_jws(
        &client_key,
        "probe-mobile-1",
        &ready.node_id,
        &ready.tls_spki_fingerprint,
        now_blob,
        now_blob + 60,
        "jti-daem028-blob-read-1",
        "blob",
    );
    let (blob_status, blob_bytes) = http_get_blob_with_auth(
        listen_addr,
        &ready.tls_spki_fingerprint,
        &format!("/api/access/v1/blobs/{large_blob_id}"),
        "probe-mobile-1",
        &blob_jws,
        None,
    )
    .await;
    assert_eq!(blob_status, 200);
    let disk_large_bytes = fs::read(Path::new(&ready.workspace_dir).join("docs/probe_large.txt"))
        .expect("read probe_large.txt");
    assert_eq!(
        blob_bytes, disk_large_bytes,
        "/api/access/v1/blobs 读取字节必须与工作区大文件完全一致"
    );

    // 运行期模型与权限模式切换（正向切换 + 非法模型/权限负向拦截 + pi 能力裁剪校验）。
    let CommandResponse::SessionConfigUpdate(cfg_updated) = ws_send_command(
        &mut ws,
        "daem028-config-update",
        CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
            session_id: created.session_id.clone(),
            model: Some("gpt-5.4-codex".to_owned()),
            permission_mode: Some("danger-full-access".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("session_config_update") else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(cfg_updated.session_id, created.session_id);
    let CommandResponse::SessionList(rows) = ws_send_command(
        &mut ws,
        "read-updated-config",
        CommandPayload::SessionList(auriga_protocol::SessionListParams::default()),
    )
    .await
    .unwrap() else {
        panic!("expected list")
    };
    let cfg_updated = rows
        .sessions
        .iter()
        .find(|row| row.session_id == created.session_id)
        .unwrap();
    assert_eq!(cfg_updated.model.as_deref(), Some("gpt-5.4-codex"));
    assert_eq!(
        cfg_updated.permission_mode.as_deref(),
        Some("danger-full-access")
    );

    let bad_cfg_err = ws_send_command(
        &mut ws,
        "daem028-config-invalid",
        CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
            session_id: created.session_id.clone(),
            model: Some("nonexistent-model".to_owned()),
            permission_mode: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect_err("invalid model must fail");
    assert_eq!(bad_cfg_err.0, ContractErrorCategory::InvalidRequest);

    let CommandResponse::SessionCreate(pi_created) = ws_send_command(
        &mut ws,
        "daem028-create-pi",
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ready.workspace_dir.clone(),
            harness_id: "pi".to_owned(),
            title: Some("Probe Pi".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("create pi session") else {
        panic!("expected pi SessionCreate");
    };
    let pi_effort_err = ws_send_command(
        &mut ws,
        "daem028-pi-effort-unsupported",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: pi_created.session_id.clone(),
            text: "pi with effort".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect_err("pi effort must fail CapabilityUnsupported");
    assert_eq!(
        pi_effort_err.0,
        ContractErrorCategory::CapabilityUnsupported
    );

    let pi_steer_err = ws_send_command(
        &mut ws,
        "daem028-pi-steer-unsupported",
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: pi_created.session_id.clone(),
            text: "pi steer check".to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
    )
    .await
    .expect_err("pi steer must fail CapabilityUnsupported");
    assert_eq!(pi_steer_err.0, ContractErrorCategory::CapabilityUnsupported);

    // 剧本 (f): [PROBE_PLAN_CHECKLIST] 只读计划清单流式推进与回放一致验证
    let mut plan_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-plan-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("run {PROBE_TRIGGER_PLAN_CHECKLIST}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut plan_buf,
    )
    .await
    .expect("plan prompt");
    let mut live_plan = None;
    let mut saw_plan_complete = false;
    let mut plan_queue: std::collections::VecDeque<ServerFrame> = plan_buf.into();
    let plan_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while tokio::time::Instant::now() < plan_deadline {
        let next = if let Some(f) = plan_queue.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(250)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next {
            if let Some(plan) = frame.delta.plan_checklist
                && !plan.items.is_empty()
            {
                live_plan = Some(plan);
            }
            if frame
                .delta
                .text_delta
                .as_deref()
                .is_some_and(|t| t.contains("[probe-plan-complete:"))
            {
                saw_plan_complete = true;
                break;
            }
        }
    }
    let live_plan = live_plan.expect("must emit PlanChecklist");
    assert!(
        saw_plan_complete,
        "[PROBE_PLAN_CHECKLIST] 必须下发 PlanChecklist 并完成收口"
    );
    let CommandResponse::SessionHistoryPage(plan_hist) = ws_send_command(
        &mut ws,
        "daem028-plan-hist",
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
            session_id: created.session_id.clone(),
            generation: None,
            cursor_turn: None,
            turns_per_page: Some(2),
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::BackwardFromLatest),
        }),
    )
    .await
    .expect("plan history") else {
        panic!("expected SessionHistoryPage");
    };
    let replayed_plan = plan_hist
        .items
        .iter()
        .find_map(|it| it.plan_checklist.clone())
        .expect("replayed PlanChecklist");
    assert_eq!(replayed_plan, live_plan);

    // 剧本 (g): [PROBE_ELICITATION] 多子题提问阻塞与回答提交闭环验证
    let mut elicit_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-elicit-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("run {PROBE_TRIGGER_ELICITATION}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut elicit_buf,
    )
    .await
    .expect("elicit prompt");
    let mut elicit_queue: std::collections::VecDeque<ServerFrame> = elicit_buf.into();
    let mut pending_elicit_id = None;
    let elicit_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while tokio::time::Instant::now() < elicit_deadline {
        let next = if let Some(f) = elicit_queue.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(250)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && let Some(card) = frame.delta.elicitation_card
            && card.status == ElicitationCardStatus::Pending
        {
            assert_eq!(card.questions.len(), 2);
            pending_elicit_id = Some(card.elicitation_id);
            break;
        }
    }
    let elicit_id = pending_elicit_id.expect("expected pending elicitation card");
    let mut elicit_reply_buf = Vec::new();
    let CommandResponse::ElicitationRespond(elicit_res) = ws_send_command_collecting(
        &mut ws,
        "daem028-elicit-respond",
        CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: created.session_id.clone(),
            elicitation_id: elicit_id.clone(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![
                    ElicitationQuestionAnswerWire {
                        question_id: "q1".to_owned(),
                        selected_option_ids: vec!["opt_local".to_owned()],
                    },
                    ElicitationQuestionAnswerWire {
                        question_id: "q2".to_owned(),
                        selected_option_ids: vec!["opt_diff".to_owned(), "opt_blob".to_owned()],
                    },
                ],
                custom_note: Some("daem028-custom-note".to_owned()),
            },
        }),
        &mut elicit_reply_buf,
    )
    .await
    .expect("elicitation respond") else {
        panic!("expected ElicitationRespond");
    };
    assert_eq!(elicit_res.status, ElicitationCardStatus::Submitted);

    // 同一 elicitation_id 重复提交必须被单次裁决互斥拦截并返回 InvalidRequest。
    let elicit_dup_err = ws_send_command(
        &mut ws,
        "daem028-elicit-dup",
        CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: created.session_id.clone(),
            elicitation_id: elicit_id,
            decision: ElicitationDecisionInput::Cancelled,
        }),
    )
    .await
    .expect_err("duplicate elicitation respond must fail");
    assert_eq!(elicit_dup_err.0, ContractErrorCategory::InvalidRequest);

    let mut saw_elicit_echo = false;
    let mut elicit_reply_q: std::collections::VecDeque<ServerFrame> = elicit_reply_buf.into();
    while tokio::time::Instant::now() < elicit_deadline {
        let next = if let Some(f) = elicit_reply_q.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(250)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && frame
                .delta
                .text_delta
                .as_deref()
                .is_some_and(|t| t.contains("daem028-custom-note"))
        {
            saw_elicit_echo = true;
            break;
        }
    }
    assert!(
        saw_elicit_echo,
        "[PROBE_ELICITATION] 回答提交后应回显确认内容"
    );

    // 验证 [PROBE_ELICITATION] 取消裁决（Cancelled）与挂起期间 SessionCancel 收口。
    let mut elicit_cancel_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-elicit-cancel-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("cancel {PROBE_TRIGGER_ELICITATION}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut elicit_cancel_buf,
    )
    .await
    .expect("elicit cancel prompt");
    let mut elicit_c_q: std::collections::VecDeque<ServerFrame> = elicit_cancel_buf.into();
    let mut cancel_elicit_id = None;
    let c_dl = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < c_dl {
        let next = if let Some(f) = elicit_c_q.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(200)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && let Some(card) = frame.delta.elicitation_card
            && card.status == ElicitationCardStatus::Pending
        {
            cancel_elicit_id = Some(card.elicitation_id);
            break;
        }
    }
    let cancel_elicit_id = cancel_elicit_id.expect("pending elicit for cancel");
    let CommandResponse::ElicitationRespond(elicit_cancelled) = ws_send_command(
        &mut ws,
        "daem028-elicit-cancel-decide",
        CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: created.session_id.clone(),
            elicitation_id: cancel_elicit_id,
            decision: ElicitationDecisionInput::Cancelled,
        }),
    )
    .await
    .expect("elicitation cancel decide") else {
        panic!("expected ElicitationRespond cancelled");
    };
    assert_eq!(elicit_cancelled.status, ElicitationCardStatus::Cancelled);

    // 挂起期间直接触发 SessionCancel，验证正常退出运行态不出现双终态。
    let mut elicit_abort_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-elicit-abort-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("abort {PROBE_TRIGGER_ELICITATION}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut elicit_abort_buf,
    )
    .await
    .expect("elicit abort prompt");
    let mut abort_q: std::collections::VecDeque<ServerFrame> = elicit_abort_buf.into();
    let abort_dl = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < abort_dl {
        let next = if let Some(f) = abort_q.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(200)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && frame.delta.elicitation_card.is_some()
        {
            break;
        }
    }
    let _ = ws_send_command(
        &mut ws,
        "daem028-elicit-session-cancel",
        CommandPayload::SessionCancel(SessionCancelParams {
            session_id: created.session_id.clone(),
        }),
    )
    .await
    .expect("session_cancel during elicitation");
    let idle_dl = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        assert!(tokio::time::Instant::now() < idle_dl);
        let CommandResponse::SessionList(s_list) = ws_send_command(
            &mut ws,
            "daem028-elicit-idle-check",
            CommandPayload::SessionList(SessionListParams::default()),
        )
        .await
        .expect("list sessions") else {
            panic!("SessionList");
        };
        if s_list
            .sessions
            .iter()
            .find(|s| s.session_id == created.session_id)
            .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 剧本 (h): [PROBE_STEER] 带 effort 发起回合后在活跃期内插话改向
    let mut steer_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-steer-prompt",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("run {PROBE_TRIGGER_STEER}"),
            attachment_blob_ids: Vec::new(),
            effort: Some("high".to_owned()),
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut steer_buf,
    )
    .await
    .expect("steer prompt");
    let mut steer_q: std::collections::VecDeque<ServerFrame> = steer_buf.into();
    let steer_wait_deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < steer_wait_deadline {
        let next = if let Some(f) = steer_q.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(200)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && frame.delta.kind == TimelineItemKind::ReasoningBlock
        {
            break;
        }
    }
    let mut post_steer_buf = Vec::new();
    let _ = ws_send_command_collecting(
        &mut ws,
        "daem028-steer-send",
        CommandPayload::SessionSteer(SessionSteerParams {
            session_id: created.session_id.clone(),
            text: "daem028-steer-target".to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
        &mut post_steer_buf,
    )
    .await
    .expect("session_steer");
    let mut saw_steered_reply = false;
    let mut post_steer_q: std::collections::VecDeque<ServerFrame> = post_steer_buf.into();
    let post_steer_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < post_steer_deadline {
        let next = if let Some(f) = post_steer_q.pop_front() {
            Some(f)
        } else {
            ws_recv_server_frame(&mut ws, Duration::from_millis(250)).await
        };
        if let Some(ServerFrame::StreamDelta { frame, .. }) = next
            && frame
                .delta
                .text_delta
                .as_deref()
                .is_some_and(|t| t.contains("daem028-steer-target"))
        {
            saw_steered_reply = true;
            break;
        }
    }
    assert!(
        saw_steered_reply,
        "[PROBE_STEER] 插话后必须收到改向回显输出"
    );

    drop(ws);

    // 5. 优雅停机（auri stop）后校验进程正常退出且自动临时目录完全清除。
    let d_stop = ready.data_dir.clone();
    let l_stop = ready.log_dir.clone();
    let (stop_code, _stop_out, stop_err) = tokio::task::spawn_blocking(move || {
        run_auri_cli(&["stop", "--data-dir", &d_stop, "--log-dir", &l_stop])
    })
    .await
    .expect("stop join");
    assert_eq!(stop_code, 0, "auri stop 失败：{stop_err}");

    let exit_status = tokio::task::spawn_blocking(move || probe_guard.wait_exit())
        .await
        .expect("wait probe exit");
    assert!(
        exit_status.success(),
        "auri probe 停机退出码必须为 0：{exit_status}"
    );
    assert!(
        !auto_root.exists(),
        "auri probe 正常退出后隔离临时目录必须彻底清除：{}",
        auto_root.display()
    );

    // 6. 验证显式传入 --workspace-dir 时不污染或覆写用户工作区。
    let custom_ws = TempTestDir::new("daem028-custom-ws");
    let custom_ws_arg = custom_ws.path.to_string_lossy().into_owned();
    let (mut custom_guard, custom_ready, _) =
        spawn_isolated_probe(&["--workspace-dir", &custom_ws_arg]);
    let custom_auto_root = Path::new(&custom_ready.data_dir)
        .parent()
        .expect("custom auto root")
        .to_path_buf();
    custom_guard.track_dir(custom_auto_root);
    assert!(
        !custom_ws.path.join("README.md").exists()
            && !custom_ws.path.join("src").exists()
            && !custom_ws.path.join("docs").exists(),
        "显式传入 --workspace-dir 时绝不能向用户目录写入探针样本文件"
    );
    let cd = custom_ready.data_dir.clone();
    let cl = custom_ready.log_dir.clone();
    let (c_stop_code, _, c_stop_err) = tokio::task::spawn_blocking(move || {
        run_auri_cli(&["stop", "--data-dir", &cd, "--log-dir", &cl])
    })
    .await
    .expect("custom stop join");
    assert_eq!(c_stop_code, 0, "custom probe stop failed: {c_stop_err}");
    let _ = tokio::task::spawn_blocking(move || custom_guard.wait_exit()).await;
}

async fn setup_daem029_host(
    tmp: &TempTestDir,
) -> (
    HeadlessHost,
    auriga_node::test_support::logging::RotatingLogWriter,
    InProcessProtocolClient,
    SocketAddr,
    String,
) {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let log_writer = init_host_logging(
        RotatingLogConfig {
            dir: paths.log_dir.clone(),
            file_name: "auriga.log".to_owned(),
            max_file_bytes: 1024,
            retention_days: 7,
            max_rotated_files: 10,
        },
        false,
        None,
    );
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some("m5-2-daem029-test".to_owned());
    cfg.harness_registry = HarnessRegistryConfig::new();
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));

    let host = HeadlessHost::start(cfg).expect("start HeadlessHost with ProbeHarnessPort");
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::RemoteEnable(rg) = owner
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams::default()))
        .await
        .expect("remote enable")
    else {
        panic!("expected RemoteEnable");
    };
    let addr: SocketAddr = rg.listen_addr.expect("listen addr").parse().expect("addr");
    let spki = rg.tls_spki_fingerprint.expect("spki");
    (host, log_writer, owner, addr, spki)
}

async fn recv_attention_envelopes(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    timeout: Duration,
) -> Vec<AttentionDigestEnvelope> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let now = tokio::time::Instant::now();
        assert!(now < deadline, "timed out waiting AttentionDigest");
        if let Some(ServerFrame::WatchUpdate {
            state: WatchState::AttentionDigest(envs),
            ..
        }) = ws_recv_server_frame(ws, deadline - now).await
        {
            return envs;
        }
    }
}

async fn unsubscribe_cursor(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    id: &str,
    max_in_flight: usize,
) {
    ws_send_frame(
        ws,
        &ClientFrame::Unsubscribe {
            subscription_id: id.to_owned(),
        },
    )
    .await;
    for _ in 0..=max_in_flight {
        match ws_recv_server_frame(ws, Duration::from_secs(2)).await {
            Some(ServerFrame::SubscriptionClosed {
                subscription_id,
                reason: SubscriptionCloseReason::Unsubscribed,
            }) if subscription_id == id => return,
            Some(ServerFrame::StreamDelta {
                subscription_id, ..
            }) if subscription_id == id => {}
            _ => panic!("daem029 未收到 {id} 的正常退订确认"),
        }
    }
    panic!("daem029 {id} 退订前收到多余增量");
}

async fn replay_full_ring_and_trigger_failure(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    session_id: &str,
    notice: auriga_protocol::StreamLaggedNotice,
) {
    use auriga_node::test_support::probe_harness::PROBE_LAG_DELTA_COUNT;
    use auriga_protocol::DeltaMergeMode::{Append, Replace};
    use auriga_protocol::TimelineItemKind::{AssistantMessage, ReasoningBlock, UserPrompt};

    const RETAINED: u64 = 512;
    const SUB: &str = "client-s1-full";
    let timeout = Duration::from_secs(3);
    // 单独探测同代最早有效游标，不把滞后通知当作客户端的已应用位置。
    let floor = notice
        .watermark_event_seq
        .checked_sub(RETAINED)
        .expect("full ring");
    ws_send_frame(
        ws,
        &ClientFrame::Subscribe {
            subscription_id: SUB.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: session_id.to_owned(),
                resume_cursor: Some(StreamResumeCursor {
                    generation: notice.generation,
                    last_event_seq: floor,
                }),
            },
        },
    )
    .await;

    // 先读一帧确认已订阅，保留后续命令回执之前抵达的所有增量。
    let first = ws_recv_server_frame(ws, timeout)
        .await
        .expect("first replay frame");
    let mut buffered = vec![first];
    let prompt = format!("trigger {PROBE_TRIGGER_FAIL}");
    ws_send_command_collecting(
        ws,
        "daem029-fail",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: session_id.to_owned(),
            text: prompt.clone(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
        &mut buffered,
    )
    .await
    .expect("fail prompt");

    // 511 条独立增量和回合结束帧之后，依次是新输入、推理和失败终态。
    let count = PROBE_LAG_DELTA_COUNT as u64;
    let retained = (count + 1 - RETAINED..count)
        .map(|i| (AssistantMessage, Append, Some(format!("lag-frame-{i:03}"))));
    let expected = retained.chain([
        (AssistantMessage, Append, None),
        (UserPrompt, Replace, Some(prompt)),
        (
            ReasoningBlock,
            Append,
            Some("Executing probe failure scenario...".to_owned()),
        ),
        (
            AssistantMessage,
            Replace,
            Some("probe simulated deterministic failure".to_owned()),
        ),
    ]);
    let mut pending = buffered.into_iter();
    for (seq, (kind, mode, text)) in (floor + 1..).zip(expected) {
        let next = match pending.next() {
            Some(frame) => Some(frame),
            None => ws_recv_server_frame(ws, timeout).await,
        };
        let Some(ServerFrame::StreamDelta {
            subscription_id,
            frame,
        }) = next
        else {
            panic!("daem029 期望收到序号 {seq} 的增量");
        };
        assert_eq!(subscription_id, SUB);
        assert_eq!(frame.stream_id, session_id);
        assert_eq!(frame.stamp.generation(), notice.generation);
        assert_eq!(frame.stamp.event_seq().get(), seq);
        assert_eq!(frame.stamp.anchor_seq().get(), seq);
        assert!(!frame.coalesced);
        assert_eq!(frame.merge_mode, mode);
        assert_eq!(frame.delta.kind, kind);
        assert!(frame.delta.is_complete);
        assert!(frame.delta.subagent_session_id.is_none());
        assert!(
            frame.delta.text_delta == text,
            "daem029 增量内容不符，序号 {seq}"
        );
    }
    assert!(pending.next().is_none(), "daem029 回执前有多余帧");
    unsubscribe_cursor(ws, SUB, 0).await;
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn daem_029_three_party_concurrent_approval_lag_fail_cascade_and_zero_leak() {
    let tmp = TempTestDir::new("daem029");
    let log_dir = tmp.sub("logs");
    let ws_dir = tmp.sub("ws");
    fs::create_dir_all(&ws_dir).expect("create ws dir");

    let (host, log_writer, mut owner, addr, spki) = setup_daem029_host(&tmp).await;
    let node_id = host.node_id().to_owned();
    let endpoint = WsEndpoint {
        addr,
        spki: &spki,
        node_id: &node_id,
    };

    let (client_key, client_spki, _) = generate_p256_device_material(31);
    let (notifier_key, notifier_spki, _) = generate_p256_device_material(32);

    for (dev_id, role, pk) in [
        (
            "mobile-daem029",
            RemotePeerRole::Client,
            client_spki.as_str(),
        ),
        (
            "relay-daem029",
            RemotePeerRole::Notifier,
            notifier_spki.as_str(),
        ),
    ] {
        let CommandResponse::DeviceApprove(_) = owner
            .send_command(CommandPayload::DeviceApprove(DeviceApproveParams {
                device_id: dev_id.to_owned(),
                role,
                public_key_b64: pk.to_owned(),
            }))
            .await
            .expect("approve device")
        else {
            panic!("expected DeviceApprove");
        };
    }

    let (mut ws_client, _, client_jws) = connect_authenticated_ws(
        &endpoint,
        &client_key,
        "mobile-daem029",
        ClientKind::RemoteSessionClient,
        vec![FEATURE_PUSH_TARGET_BINDING_V1.to_owned()],
        AccessScope::RemoteClient,
        "jti-daem029-client",
    )
    .await;
    let (mut ws_notifier, _, notifier_jws) = connect_authenticated_ws(
        &endpoint,
        &notifier_key,
        "relay-daem029",
        ClientKind::RemoteNotifierRelay,
        vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned()],
        AccessScope::RemoteNotifier,
        "jti-daem029-notifier",
    )
    .await;

    let (sk_hpke, pk_hpke) = DhP256HkdfSha256::gen_keypair();
    let sk_hpke_secret_b64 = STANDARD.encode(sk_hpke.to_bytes());
    let (sk_hpke_ref, k_hpke_secret_b64) = (&sk_hpke, STANDARD.encode(pk_hpke.to_bytes()));
    let _ = sk_hpke_ref;
    let CommandResponse::PushTargetRegister(reg) = ws_send_command(
        &mut ws_client,
        "daem029-bind",
        CommandPayload::PushTargetRegister(PushTargetRegisterParams {
            notifier_device_id: "relay-daem029".to_owned(),
            hpke_public_key_b64: k_hpke_secret_b64.clone(),
        }),
    )
    .await
    .expect("push target register") else {
        panic!("expected PushTargetRegister");
    };
    let pt_secret_id = reg.push_target_id;
    assert!(pt_secret_id.starts_with("pt_"));

    ws_send_frame(
        &mut ws_notifier,
        &ClientFrame::Subscribe {
            subscription_id: "sub-attn".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::AttentionDigest,
            },
        },
    )
    .await;
    let init_envs = recv_attention_envelopes(&mut ws_notifier, Duration::from_secs(3)).await;
    assert!(
        init_envs.is_empty(),
        "初始空闲态订阅 AttentionDigest 必须静默不发多余加密信封"
    );

    // 1. LocalOwner + RemoteClient 交错提示词（含敏感文本哨兵）免顶号排队 + RemoteNotifier 零噪声
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_dir.to_string_lossy().into_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Three-Party".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("session create")
    else {
        panic!("expected SessionCreate");
    };
    let owner_secret_prompt = "AURIGA_M52_PROMPT_SECRET_887766";
    let client_secret_prompt = "AURIGA_M52_CLIENT_SECRET_554433";
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: owner_secret_prompt.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("owner prompt");
    let _ = ws_send_command(
        &mut ws_client,
        "daem029-client-p1",
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: client_secret_prompt.to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }),
    )
    .await
    .expect("remote client queued prompt");

    assert!(
        ws_recv_server_frame(&mut ws_notifier, Duration::from_millis(120))
            .await
            .is_none(),
        "常规提示词与流式期间 RemoteNotifier 不得收到推送帧"
    );

    // 2. [PROBE_SUBAGENT_APPROVAL] -> Alert HPKE 解密 -> tokio::join! 双端并发抢批 -> Silent HPKE 解密
    owner
        .send_raw(ClientFrame::Subscribe {
            subscription_id: "owner-s1".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: None,
            },
        })
        .await;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("need review {PROBE_TRIGGER_SUBAGENT_APPROVAL}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("subagent prompt");

    let alert_envs = recv_attention_envelopes(&mut ws_notifier, Duration::from_secs(4)).await;
    assert_eq!(alert_envs[0].urgency, AttentionUrgency::Alert);
    assert_eq!(
        alert_envs[0].ciphertext.len(),
        ATTENTION_DIGEST_CIPHERTEXT_B64_CHARS
    );
    let alert_plain =
        open_attention_digest_envelope(&node_id, &sk_hpke, &alert_envs[0]).expect("open alert");
    assert_eq!(alert_plain.pending_approval_count, 1);

    let approval_id = loop {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            owner.next_frame(Duration::from_secs(4)).await
            && let Some(card) = frame.delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            break card.approval_id;
        }
    };

    let (owner_res, remote_res) = tokio::join!(
        owner.approval_decide(
            &created.session_id,
            &approval_id,
            PermissionDecisionInput::Selected {
                option_id: "allow_once".to_owned(),
            },
        ),
        ws_send_command(
            &mut ws_client,
            "daem029-race-remote",
            CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: created.session_id.clone(),
                approval_id: approval_id.clone(),
                decision: PermissionDecisionInput::Selected {
                    option_id: "reject_once".to_owned(),
                },
            }),
        )
    );
    match (owner_res, remote_res) {
        (Ok(_), Err((cat, _))) | (Err((cat, _)), Ok(_)) => {
            assert_eq!(
                cat,
                ContractErrorCategory::InvalidRequest,
                "并发抢批被拒绝的一方必须明确返回 InvalidRequest"
            );
        }
        other => panic!("并发抢批必须严格互斥（一方成功、一方 InvalidRequest），实际：{other:?}"),
    }

    let silent_envs = recv_attention_envelopes(&mut ws_notifier, Duration::from_secs(4)).await;
    assert_eq!(silent_envs[0].urgency, AttentionUrgency::Silent);
    let silent_plain =
        open_attention_digest_envelope(&node_id, &sk_hpke, &silent_envs[0]).expect("open silent");
    assert_eq!(silent_plain.pending_approval_count, 0);

    // 2.5 [PROBE_LAG] RemoteClient 记录早期游标后退订 -> 发射 560 帧独立 Delta 滚出 512 环 -> StreamLagged + 快照恢复
    ws_send_frame(
        &mut ws_client,
        &ClientFrame::Subscribe {
            subscription_id: "client-s1".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: None,
            },
        },
    )
    .await;
    let Some(ServerFrame::StreamDelta {
        subscription_id,
        frame,
    }) = ws_recv_server_frame(&mut ws_client, Duration::from_secs(3)).await
    else {
        panic!("daem029 未收到早期游标");
    };
    assert_eq!(subscription_id, "client-s1");
    assert_eq!(frame.stream_id, created.session_id);
    assert_eq!(frame.stamp.generation(), created.generation);
    let client_early_seq = frame.stamp.event_seq().get();
    unsubscribe_cursor(&mut ws_client, "client-s1", 128).await;
    let _ = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: format!("daem029 lag {PROBE_TRIGGER_LAG}"),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("daem029 lag prompt");
    let lag_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    loop {
        assert!(
            tokio::time::Instant::now() < lag_deadline,
            "daem029 lag 等待超时"
        );
        if let Ok(CommandResponse::SessionList(list)) = owner
            .send_command(CommandPayload::SessionList(SessionListParams::default()))
            .await
            && list
                .sessions
                .iter()
                .find(|s| s.session_id == created.session_id)
                .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    ws_send_frame(
        &mut ws_client,
        &ClientFrame::Subscribe {
            subscription_id: "client-s1-lag".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: created.session_id.clone(),
                resume_cursor: Some(StreamResumeCursor {
                    generation: created.generation,
                    last_event_seq: client_early_seq,
                }),
            },
        },
    )
    .await;
    let Some(ServerFrame::StreamLagged {
        subscription_id,
        notice,
    }) = ws_recv_server_frame(&mut ws_client, Duration::from_secs(2)).await
    else {
        panic!("daem029 过期游标的首帧必须为 StreamLagged");
    };
    assert_eq!(subscription_id, "client-s1-lag");
    assert_eq!(notice.generation, created.generation);
    assert!(matches!(
        ws_recv_server_frame(&mut ws_client, Duration::from_secs(2)).await,
        Some(ServerFrame::SubscriptionClosed {
            subscription_id,
            reason: SubscriptionCloseReason::Lagged,
        }) if subscription_id == "client-s1-lag"
    ));

    // 已停在本轮终点，等快照写入后独立核对通知水位。
    let mut extra = Vec::new();
    let CommandResponse::SessionHistoryPage(lag_page) = ws_send_command_collecting(
        &mut ws_client,
        "daem029-lag-hist",
        CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
            continuation: None,
            recovery_id: None,
            recovery_after_seq: Some(client_early_seq),
            target_seq: Some(notice.watermark_event_seq),
            expanded_scopes: Some(Vec::new()),
            session_id: created.session_id.clone(),
            generation: Some(created.generation),
            cursor_turn: None,
            turns_per_page: Some(20),
            subagent_session_id: None,
            direction: Some(TurnPageDirectionWire::BackwardFromLatest),
        }),
        &mut extra,
    )
    .await
    .expect("daem029 history page") else {
        panic!("expected SessionHistoryPage");
    };
    assert!(extra.is_empty(), "daem029 关闭后仍有订阅帧");
    assert!(!lag_page.has_write_gap);
    assert_eq!(lag_page.generation, Some(created.generation));
    assert_eq!(notice.watermark_event_seq, lag_page.persisted_watermark_seq);
    assert!(
        lag_page
            .items
            .iter()
            .any(|i| i.text.contains("lag-frame-559"))
    );

    // 3. 在满环回放中发送一次 [PROBE_FAIL]，验证实时接续，再解密异常 Alert 摘要。
    tokio::time::timeout(
        Duration::from_secs(10),
        replay_full_ring_and_trigger_failure(&mut ws_client, &created.session_id, notice),
    )
    .await
    .expect("daem029 满环回放或实时接续超时");
    let fail_envs = recv_attention_envelopes(&mut ws_notifier, Duration::from_secs(4)).await;
    assert_eq!(fail_envs[0].urgency, AttentionUrgency::Alert);
    let fail_plain =
        open_attention_digest_envelope(&node_id, &sk_hpke, &fail_envs[0]).expect("open fail");
    assert_eq!(fail_plain.failed_run_count, 1);

    // 4. 撤销 RemoteNotifier -> 校验活跃中继收到 Goodbye(DeviceRevoked) 且客户端推送绑定级联清除
    let CommandResponse::DeviceRevoke(_) = owner
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: "relay-daem029".to_owned(),
        }))
        .await
        .expect("revoke relay")
    else {
        panic!("expected DeviceRevoke");
    };
    let mut saw_revoked_goodbye = false;
    for _ in 0..5 {
        match ws_recv_server_frame(&mut ws_notifier, Duration::from_secs(2)).await {
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::DeviceRevoked,
                ..
            }) => {
                saw_revoked_goodbye = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(
        saw_revoked_goodbye,
        "撤销中继后活跃 WS 连接必须收到 Goodbye(DeviceRevoked)"
    );

    let CommandResponse::DeviceList(dev_list) = owner
        .send_command(CommandPayload::DeviceList(
            auriga_protocol::EmptyCommandParams {},
        ))
        .await
        .expect("device list after revoke")
    else {
        panic!("expected DeviceList");
    };
    let mobile = dev_list
        .devices
        .iter()
        .find(|d| d.device_id == "mobile-daem029")
        .expect("mobile device present");
    assert_eq!(mobile.push_target_configured, Some(false));

    drop(ws_client);
    drop(ws_notifier);
    drop(owner);
    host.shutdown().await;
    log_writer.close_and_disable();

    // 5. 全目录日志扫雷：敏感提示词、HPKE 公私钥、pt_* 与紧凑 JWS 原文出现次数严格为 0
    assert_dir_zero_secret_occurrences(
        &log_dir,
        &[
            owner_secret_prompt,
            client_secret_prompt,
            &pt_secret_id,
            &k_hpke_secret_b64,
            &sk_hpke_secret_b64,
            &client_jws,
            &notifier_jws,
        ],
    );
}

#[cfg(unix)]
#[tokio::test]
async fn daem_028_unix_sigterm_graceful_cleanup() {
    let (mut probe_guard, ready, _) = spawn_isolated_probe(&[]);
    let auto_root = Path::new(&ready.data_dir)
        .parent()
        .expect("auto temp root")
        .to_path_buf();
    probe_guard.track_dir(auto_root.clone());

    let pid = probe_guard
        .child
        .as_ref()
        .expect("probe child")
        .id()
        .to_string();
    let sig_status = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("send SIGTERM to probe child");
    assert!(sig_status.success(), "kill -TERM 失败");

    let exit_status = tokio::task::spawn_blocking(move || probe_guard.wait_exit())
        .await
        .expect("wait probe sigterm exit");
    assert!(
        exit_status.success(),
        "Unix SIGTERM 优雅停机退出码必须为 0：{exit_status}"
    );
    assert!(
        !auto_root.exists(),
        "Unix SIGTERM 停机后隔离临时目录必须彻底清除：{}",
        auto_root.display()
    );
}

// TSREF-007：真实签名 WSS 客户端必须应用必要的主子页，不能拿首页水位直接重订。
async fn recover_probe_history(
    ws: &mut WebSocketStream<TlsStream<TcpStream>>,
    root: &str,
    generation: auriga_protocol::TimelineGeneration,
    applied: u64,
    target: u64,
) -> u64 {
    let CommandResponse::SessionSubagentsList(index) = ws_send_command(
        ws,
        "tsref007-list",
        CommandPayload::SessionSubagentsList(auriga_protocol::SessionSubagentsListParams {
            session_id: root.into(),
            generation: Some(generation),
            parent_session_id: None,
        }),
    )
    .await
    .expect("list") else {
        panic!("index")
    };
    let child = index
        .subagents
        .first()
        .expect("delegation")
        .subagent_session_id
        .clone();
    let mut req = SessionHistoryPageParams {
        continuation: None,
        recovery_id: None,
        recovery_after_seq: Some(applied),
        target_seq: Some(target),
        expanded_scopes: Some(vec![child.clone()]),
        session_id: root.into(),
        generation: Some(generation),
        cursor_turn: None,
        turns_per_page: Some(1),
        subagent_session_id: None,
        direction: None,
    };
    let mut boundary = None;
    let mut seen = std::collections::HashSet::new();
    let mut frames = std::collections::HashSet::new();
    let mut count = 0;
    for scope in [None, Some(child)] {
        req.subagent_session_id.clone_from(&scope);
        let mut found = false;
        loop {
            count += 1;
            assert!(count < 64, "pagination did not converge");
            let CommandResponse::SessionHistoryPage(page) = ws_send_command(
                ws,
                &format!("tsref007-page-{count}"),
                CommandPayload::SessionHistoryPage(req.clone()),
            )
            .await
            .expect("page") else {
                panic!("page")
            };
            assert!(!page.has_write_gap);
            assert_eq!(page.generation, Some(generation));
            assert_eq!(page.subagent_session_id, scope);
            let seq = page.boundary_seq.expect("fixed boundary");
            assert!(seq >= target);
            assert_eq!(*boundary.get_or_insert(seq), seq);
            assert_eq!(page.required_scopes.expect("scopes").len(), 2);
            let id = page.recovery_id.expect("id");
            assert_eq!(req.recovery_id.get_or_insert_with(|| id.clone()), &id);
            for item in page.items {
                assert_eq!(item.subagent_session_id, scope);
                assert!(seen.insert(item.stamp.anchor_seq()));
                found = true;
                if item.text.starts_with("lag-frame-") {
                    frames.insert(item.text);
                }
            }
            req.recovery_after_seq = None;
            req.target_seq = None;
            req.expanded_scopes = None;
            req.continuation = page.next_continuation;
            if req.continuation.is_none() {
                assert!(page.next_cursor_turn.is_none());
                break;
            }
        }
        assert!(found, "missing scope");
    }
    for i in 0..560 {
        assert!(frames.contains(&format!("lag-frame-{i:03}")));
    }
    boundary.expect("boundary")
}
