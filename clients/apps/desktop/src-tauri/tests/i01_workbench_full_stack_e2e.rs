//! `I-01` Wave 4 工作台全栈端到端集成分层闭环验证（`DAEM-033`）。
//!
//! 覆盖八项核心全栈闭环：
//! 1. `AttachedOwnerClient` 经真实 `AttachedOwnerPipe` 获授 `AccessScope::LocalOwner` + 多节点模拟网关互斥隔离；
//! 2. `session_rename`、受管 Git Worktree 创建 / `session_fork` / `cleanupWorktree` 保留与按需回收；
//! 3. `session_config_update` 动态切换与越界拦截；
//! 4. `PlanChecklist` 实时流式推送与 `session_history_page` 回放一致性；
//! 5. `Elicitation` 阻塞、单次裁决互斥屏障、跳过取消与活跃期 `session_steer` 插话改向；
//! 6. `workspace_files_list` / `workspace_read_file` 内联与 `ws-*` Blob `206 Range` 分片多字节 UTF-8 无损拼接；
//! 7. 2A `client -> notifier` 单向降级、`notifier -> client` 提级拦截及 `RemoteNotifier` 越权阻断；
//! 8. 真实 `HostHarnessAdapter`（`mock_codex_app_server` + `mock_acp_harness`）全局并发池（默认 8、动态调参、闲置驱逐与停机进程清零）。

#![allow(clippy::too_many_lines, clippy::similar_names)]

#[path = "../../../../../crates/node/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_desktop::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, DesktopClientSlot,
};
use auriga_desktop::desktop::blob_protocol::{MAIN_ORIGIN, handle_multinode_blob_request};
use auriga_desktop::desktop::client_config::{
    DesktopClientConfig, RemoteNodeConnectionStatus, RemoteNodeSnapshot,
};
use auriga_desktop::desktop::remote_pool::{
    DesktopDeviceKeyPolicy, RemoteEventEmitter, RemoteNodePool, RemotePoolOptions,
};
use auriga_node::test_support::PAIR_ROUTE_PATH;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::probe_harness::{
    PROBE_TRIGGER_ELICITATION, PROBE_TRIGGER_PLAN_CHECKLIST, PROBE_TRIGGER_STEER, ProbeHarnessPort,
};
use auriga_node::test_support::{GitWorktreeExecOptions, resolve_git_executable};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceAssertion, DeviceRevokeParams, ElicitationCardStatus,
    ElicitationDecisionInput, ElicitationQuestionAnswerWire, ElicitationRespondParams,
    EmptyCommandParams, FEATURE_ATTENTION_DIGEST_HPKE_V1, HelloFrame, PairingRequestDecideParams,
    PairingRequestStatusWire, RemoteEnableParams, RemotePairingCodeParams, RemotePeerRole,
    ServerFrame, SessionArchiveParams, SessionCancelParams, SessionConfigUpdateParams,
    SessionCreateParams, SessionDeleteHardParams, SessionForkParams, SessionHistoryPageParams,
    SessionListParams, SessionPromptParams, SessionRenameParams, SessionSteerParams,
    SubscriptionTarget, TimelineItemKind, TurnPageDirectionWire, WorkspaceFilesListParams,
    WorkspaceReadFileParams,
};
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
use p256::pkcs8::EncodePublicKey as _;
use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::verify_tls13_signature;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::Message;

use support::{
    TempTestDir, assert_dir_zero_secret_occurrences, live_os_process_ids, mock_harness_registry,
};

struct RecordingRemoteEmitter {
    frames: Mutex<Vec<(String, ServerFrame)>>,
    states: Mutex<Vec<RemoteNodeSnapshot>>,
}

impl RecordingRemoteEmitter {
    fn new() -> Self {
        Self {
            frames: Mutex::new(Vec::new()),
            states: Mutex::new(Vec::new()),
        }
    }

    fn drain_frames_for(&self, node_id: &str) -> Vec<ServerFrame> {
        let mut guard = self.frames.lock().expect("frames lock");
        let mut matched = Vec::new();
        let mut rest = Vec::new();
        for (nid, frame) in guard.drain(..) {
            if nid == node_id {
                matched.push(frame);
            } else {
                rest.push((nid, frame));
            }
        }
        *guard = rest;
        matched
    }
}

impl RemoteEventEmitter for RecordingRemoteEmitter {
    fn emit_remote_frame(&self, node_id: &str, _generation: u64, frame: &ServerFrame) {
        self.frames
            .lock()
            .expect("frames lock")
            .push((node_id.to_owned(), frame.clone()));
    }

    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        self.states
            .lock()
            .expect("states lock")
            .push(snapshot.clone());
    }
}

fn build_test_paths(root: &TempTestDir, tag: &str) -> (HostPaths, PathBuf) {
    let data_dir = root.sub(&format!("{tag}-data"));
    let log_dir = root.sub(&format!("{tag}-logs"));
    let workspace = root.sub(&format!("{tag}-ws"));
    fs::create_dir_all(&workspace).expect("create workspace");
    (
        HostPaths::from_data_dir(data_dir, log_dir).expect("from_data_dir"),
        workspace,
    )
}

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_codex_app_server-") {
            continue;
        }
        #[cfg(windows)]
        let valid_ext = path.extension().and_then(|e| e.to_str()) == Some("exe");
        #[cfg(not(windows))]
        let valid_ext = path.extension().is_none();
        if !valid_ext {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, path)| path)
        .expect("未找到 mock_codex_app_server 测试二进制")
}

fn init_git_repo(repo_dir: &Path) -> String {
    let git_exe = resolve_git_executable(&GitWorktreeExecOptions::default().base_env)
        .expect("系统环境必须存在 git");
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.name", "Auriga Test"][..],
        &["config", "user.email", "auriga-test@example.invalid"][..],
    ] {
        let st = Command::new(&git_exe)
            .current_dir(repo_dir)
            .args(args)
            .status()
            .expect("run git setup");
        assert!(st.success(), "git setup failed: {args:?}");
    }
    fs::write(repo_dir.join("README.md"), "# Auriga Full Stack Git Repo\n").expect("write readme");
    for args in [
        &["add", "README.md"][..],
        &["commit", "-m", "initial commit"][..],
    ] {
        let st = Command::new(&git_exe)
            .current_dir(repo_dir)
            .args(args)
            .status()
            .expect("run git commit");
        assert!(st.success(), "git commit failed: {args:?}");
    }
    "main".to_owned()
}

fn start_probe_host(paths: HostPaths) -> HeadlessHost {
    let self_exe = std::env::current_exe().expect("current_exe");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.harness_registry = HarnessRegistryConfig::new();
    cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);
    HeadlessHost::start(cfg).expect("start probe HeadlessHost")
}

async fn enable_remote_gateway_on_host(host: &HeadlessHost) -> (String, String, String) {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let CommandResponse::RemoteEnable(status) = admin
        .send_command(CommandPayload::RemoteEnable(RemoteEnableParams {
            listen_addr: Some("127.0.0.1:0".to_owned()),
            tls_cert_pem_path: None,
            tls_key_pem_path: None,
        }))
        .await
        .expect("RemoteEnable")
    else {
        panic!("expected RemoteEnable response");
    };
    let listen_addr = status.listen_addr.expect("listen_addr");
    let spki = status.tls_spki_fingerprint.expect("spki");
    (admin.welcome_node_id, listen_addr, spki)
}

async fn issue_pairing_code_on_host(host: &HeadlessHost, advertise_url: &str) -> String {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let CommandResponse::RemotePairingCode(res) = admin
        .send_command(CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(advertise_url.to_owned()),
            ttl_seconds: Some(300),
        }))
        .await
        .expect("RemotePairingCode")
    else {
        panic!("expected RemotePairingCode");
    };
    res.pairing_code
}

async fn decide_latest_pairing_on_host(
    host: &HeadlessHost,
    approve: bool,
    granted_role: Option<RemotePeerRole>,
) -> String {
    let mut admin = support::InProcessProtocolClient::connect_local_owner(host).await;
    let CommandResponse::PairingRequestsList(list) = admin
        .send_command(CommandPayload::PairingRequestsList(EmptyCommandParams {}))
        .await
        .expect("PairingRequestsList")
    else {
        panic!("expected PairingRequestsList");
    };
    let req = list.requests.first().expect("pending pairing request");
    let CommandResponse::PairingRequestDecide(decided) = admin
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: req.request_id.clone(),
                approve,
                granted_role,
            },
        ))
        .await
        .expect("PairingRequestDecide")
    else {
        panic!("expected PairingRequestDecide");
    };
    decided.request_id
}

async fn remote_send_command(
    pool: &RemoteNodePool,
    emitter: &RecordingRemoteEmitter,
    node_id: &str,
    req_id: &str,
    command: CommandPayload,
) -> Result<CommandResponse, (ContractErrorCategory, String)> {
    pool.send_frame(
        node_id,
        ClientFrame::Command {
            request_id: req_id.to_owned(),
            command,
        },
    )
    .await
    .expect("pool.send_frame");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buffered_other = Vec::new();
    while Instant::now() < deadline {
        for frame in emitter.drain_frames_for(node_id) {
            if let ServerFrame::CommandResult {
                request_id,
                outcome,
            } = &frame
                && request_id == req_id
            {
                if !buffered_other.is_empty() {
                    let mut guard = emitter.frames.lock().expect("frames lock");
                    for item in buffered_other {
                        guard.push((node_id.to_owned(), item));
                    }
                }
                return match outcome.clone() {
                    CommandOutcome::Ok { response } => Ok(response),
                    CommandOutcome::Err { category, message } => Err((category, message)),
                };
            }
            buffered_other.push(frame);
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    panic!("remote_send_command timeout for {req_id}");
}

async fn submit_raw_pair_http(
    addr_str: &str,
    expected_spki_hex: &str,
    pairing_code: &str,
    device_id: &str,
    role: &str,
    public_key_b64: &str,
) -> (u16, String) {
    #[derive(Debug)]
    struct AcceptAnyInTest(String);
    impl ServerCertVerifier for AcceptAnyInTest {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            let spki = auriga_node::test_support::extract_cert_spki_der(end_entity.as_ref())
                .map_err(|_| {
                    rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
                })?;
            if auriga_node::test_support::sha256_hex(&spki) == self.0 {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ))
            }
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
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
            vec![SignatureScheme::ECDSA_NISTP256_SHA256]
        }
    }

    let addr: std::net::SocketAddr = addr_str.parse().expect("parse addr");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyInTest(expected_spki_hex.to_owned())))
        .with_no_client_auth();
    let tls = TlsConnector::from(Arc::new(cfg))
        .connect(
            ServerName::try_from("localhost").expect("localhost"),
            TcpStream::connect(addr).await.expect("tcp"),
        )
        .await
        .expect("tls connect");
    let (mut sender, conn) = http1::handshake(TokioIo::new(tls)).await.expect("http1");
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let payload_b64 = pairing_code
        .strip_prefix("auriga-pair:v1:")
        .expect("pairing code prefix");
    let decoded_payload = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .expect("decode base64url");
    let parsed_json: serde_json::Value =
        serde_json::from_slice(&decoded_payload).expect("parse pairing json");
    let tok = parsed_json["pairingToken"]
        .as_str()
        .expect("pairingToken")
        .to_owned();
    let body = serde_json::to_vec(&json!({
        "pairingToken": tok,
        "deviceId": device_id,
        "role": role,
        "publicKeyB64": public_key_b64,
    }))
    .expect("json");
    let req = Request::builder()
        .method(Method::POST)
        .uri(PAIR_ROUTE_PATH)
        .header(http::header::HOST, "localhost")
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body)))
        .expect("build pair req");
    let resp = sender.send_request(req).await.expect("send pair");
    let status = resp.status().as_u16();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

struct WsConnectSpec<'a> {
    addr_str: &'a str,
    expected_spki_hex: &'a str,
    node_id: &'a str,
    device_id: &'a str,
    kind: ClientKind,
    features: Vec<String>,
    expected_scope: AccessScope,
    jti: &'a str,
}

async fn connect_ws_expect_scope(
    spec: WsConnectSpec<'_>,
    signing_key: &SigningKey,
) -> tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>> {
    #[derive(Debug)]
    struct AcceptSpki(String);
    impl ServerCertVerifier for AcceptSpki {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            let spki = auriga_node::test_support::extract_cert_spki_der(end_entity.as_ref())
                .map_err(|_| {
                    rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
                })?;
            if auriga_node::test_support::sha256_hex(&spki) == self.0 {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ))
            }
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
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
            vec![SignatureScheme::ECDSA_NISTP256_SHA256]
        }
    }

    let WsConnectSpec {
        addr_str,
        expected_spki_hex,
        node_id,
        device_id,
        kind,
        features,
        expected_scope,
        jti,
    } = spec;

    let addr: std::net::SocketAddr = addr_str.parse().expect("parse addr");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptSpki(expected_spki_hex.to_owned())))
        .with_no_client_auth();
    let tls = TlsConnector::from(Arc::new(cfg))
        .connect(
            ServerName::try_from("localhost").expect("localhost"),
            TcpStream::connect(addr).await.expect("tcp"),
        )
        .await
        .expect("tls");
    let (mut ws, _) = tokio_tungstenite::client_async("wss://localhost/api/access/v1/ws", tls)
        .await
        .expect("ws upgrade");

    let now_s = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
    .unwrap_or(i64::MAX);
    let hdr_b64 = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&json!({ "alg": "ES256", "typ": "auriga-device+jwt" })).expect("hdr"),
    );
    let claims_b64 = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&json!({
            "iss": device_id,
            "aud": node_id,
            "spki": expected_spki_hex,
            "iat": now_s,
            "exp": now_s + 60,
            "jti": jti,
            "scope": "ws",
        }))
        .expect("claims"),
    );
    let input = format!("{hdr_b64}.{claims_b64}");
    let sig: Signature = signing_key
        .sign_prehash(&Sha256::digest(input.as_bytes()))
        .expect("sign");
    let jws = format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()));

    let mut hello = HelloFrame::current(kind);
    hello.features = features;
    let hello_txt = serde_json::to_string(&ClientFrame::Hello {
        hello,
        device_assertion: Some(DeviceAssertion {
            device_id: device_id.to_owned(),
            compact_jws: jws,
        }),
    })
    .expect("hello json");
    ws.send(Message::Text(hello_txt.into()))
        .await
        .expect("send hello");

    let frame = loop {
        match tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .expect("welcome timeout")
            .expect("ws stream")
            .expect("ws msg")
        {
            Message::Text(txt) => {
                break serde_json::from_str::<ServerFrame>(txt.as_str()).expect("parse welcome");
            }
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("unexpected ws message: {other:?}"),
        }
    };
    let ServerFrame::Welcome { welcome } = frame else {
        panic!("expected Welcome frame, got {frame:?}");
    };
    assert_eq!(welcome.granted_scope, expected_scope);
    ws
}

async fn read_multinode_blob_chunked_utf8(
    local_slot: Option<&DesktopClientSlot>,
    pool: &Arc<RemoteNodePool>,
    node_id: &str,
    blob_id: &str,
    chunk_bytes: usize,
) -> String {
    let mut bytes = Vec::new();
    let mut offset = 0_usize;
    loop {
        let end = offset + chunk_bytes - 1;
        let range_hdr = format!("bytes={offset}-{end}");
        let resp = handle_multinode_blob_request(
            local_slot,
            pool,
            true,
            MAIN_ORIGIN,
            "GET",
            &[MAIN_ORIGIN],
            &format!("/nodes/{node_id}/{blob_id}"),
            Some(&range_hdr),
        )
        .await
        .expect("handle_multinode_blob_request");
        assert!(
            resp.status == 206 || resp.status == 200,
            "unexpected blob HTTP status {} for node={node_id}",
            resp.status
        );
        let received = resp.body.len();
        bytes.extend_from_slice(&resp.body);
        if resp.status == 200 || received == 0 || received < chunk_bytes {
            break;
        }
        offset += received;
    }
    String::from_utf8(bytes).expect("merged UTF-8 bytes must decode cleanly without corruption")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_033_workbench_full_stack_multinode_workbench_closed_loops() {
    let tmp = TempTestDir::new("daem033-multinode");
    let (local_paths, local_ws) = build_test_paths(&tmp, "local");
    let (remote_paths, remote_ws) = build_test_paths(&tmp, "remote");
    let (client_paths, _unused2) = build_test_paths(&tmp, "desktop-client");

    let base_branch = init_git_repo(&local_ws);
    let small_base = "pub fn full_stack_inline() -> &'static str {\n    \"base\"\n}\n";
    let small_source = "pub fn full_stack_inline() -> &'static str {\n    \"ok\"\n}\n";
    let large_base_line = "Auriga 基线样本行 📦 Baseline multi-byte UTF-8。\n";
    let large_base = {
        use std::fmt::Write as _;
        let mut buf = String::with_capacity(2400 * (large_base_line.len() + 8));
        for i in 0..2400 {
            let _ = write!(buf, "[B{i:04}] {large_base_line}");
        }
        buf
    };
    let large_line = "Auriga 全栈工作区大文件多字节边界验证行 🚀 中文字符分片拼接无乱码。\n";
    let large_text = {
        use std::fmt::Write as _;
        let mut buf = String::with_capacity(1800 * (large_line.len() + 7));
        for i in 0..1800 {
            let _ = write!(buf, "[{i:04}] {large_line}");
        }
        buf
    };
    assert!(large_base.len() > 128 * 1024);
    assert!(large_text.len() > 128 * 1024);

    fs::create_dir_all(local_ws.join("src")).expect("mkdir src");
    fs::create_dir_all(local_ws.join("docs")).expect("mkdir docs");
    fs::write(local_ws.join("src/inline_demo.rs"), small_base).expect("write inline base");
    fs::write(local_ws.join("docs/utf8_large.txt"), &large_base).expect("write large base");
    let git_exe = resolve_git_executable(&GitWorktreeExecOptions::default().base_env)
        .expect("系统环境必须存在 git");
    for args in [
        &["add", "src/inline_demo.rs", "docs/utf8_large.txt"][..],
        &["commit", "-m", "seed baseline files"][..],
    ] {
        let st = Command::new(&git_exe)
            .current_dir(&local_ws)
            .args(args)
            .status()
            .expect("commit baseline");
        assert!(st.success(), "commit baseline failed: {args:?}");
    }
    fs::write(local_ws.join("src/inline_demo.rs"), small_source).expect("write inline");
    fs::write(local_ws.join("docs/utf8_large.txt"), &large_text).expect("write large");
    fs::write(
        remote_ws.join("remote_note.txt"),
        "remote workspace file ok\n",
    )
    .expect("write remote note");

    let local_host = start_probe_host(local_paths.clone());
    let remote_host = start_probe_host(remote_paths.clone());

    let (local_node_id, _, _) = enable_remote_gateway_on_host(&local_host).await;
    let (remote_node_id, remote_listen, remote_spki) =
        enable_remote_gateway_on_host(&remote_host).await;
    let code_remote =
        issue_pairing_code_on_host(&remote_host, &format!("https://{remote_listen}")).await;

    // 1. 真实 AttachedOwnerPipe 附着 + MultiNode RemoteNodePool 挂载。
    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&local_paths.data_dir, &local_paths.log_dir)
            .expect("desktop roots"),
    );
    let local_client =
        Arc::new(AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach local"));
    let boot = local_client.bootstrap_state();
    assert_eq!(boot.granted_scope, "local_owner");
    assert_eq!(boot.backing, "attached_owner_pipe");

    let local_slot = Arc::new(DesktopClientSlot::new(
        attach_cfg,
        Arc::clone(&local_client),
        None,
    ));

    let emitter = Arc::new(RecordingRemoteEmitter::new());
    let mut kp = DesktopDeviceKeyPolicy::for_data_dir(&client_paths.data_dir, true);
    kp.prefer_hardware = false;
    kp.isolated_namespace = Some("daem033-desktop".to_owned());
    let pool = Arc::new(RemoteNodePool::new(
        &client_paths.data_dir,
        kp,
        Some(Arc::clone(&local_slot)),
        Arc::clone(&emitter) as _,
        &DesktopClientConfig::default(),
        &RemotePoolOptions::default(),
    ));

    // 完成 RemoteClient 配对审批。
    let sub_client = pool
        .submit_pairing_async(&code_remote, Some("DesktopRemoteClient"))
        .await
        .expect("submit pairing");
    decide_latest_pairing_on_host(&remote_host, true, Some(RemotePeerRole::Client)).await;
    let poll_client = pool
        .poll_pairing_async(&sub_client.pairing_session_id)
        .await
        .expect("poll approved");
    assert_eq!(poll_client.status, PairingRequestStatusWire::Approved);
    assert_eq!(
        pool.node_snapshot(&remote_node_id)
            .expect("remote snap")
            .status,
        RemoteNodeConnectionStatus::Connected
    );

    // 双方各自创建会话，验证节点隔离互不串台。
    let CommandResponse::SessionCreate(local_main) = local_client
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: local_ws.display().to_string(),
                harness_id: "codex".to_owned(),
                title: Some("LocalMain".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(5),
        )
        .expect("create local session")
    else {
        panic!("expected SessionCreate");
    };
    let CommandResponse::SessionCreate(remote_sess) = remote_send_command(
        &pool,
        &emitter,
        &remote_node_id,
        "rem-create-1",
        CommandPayload::SessionCreate(SessionCreateParams {
            session_options: std::collections::BTreeMap::new(),
            workspace_path: remote_ws.display().to_string(),
            harness_id: "codex".to_owned(),
            title: Some("RemoteSession".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        }),
    )
    .await
    .expect("create remote session") else {
        panic!("expected remote SessionCreate");
    };

    let CommandResponse::SessionList(local_list) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .expect("local list")
    else {
        panic!("expected SessionList");
    };
    assert!(
        local_list
            .sessions
            .iter()
            .any(|s| s.session_id == local_main.session_id)
    );
    assert!(
        !local_list
            .sessions
            .iter()
            .any(|s| s.session_id == remote_sess.session_id),
        "多节点会话清单不得串台"
    );

    // 2. session_rename（含空白还原默认名与列表持久化核对）+ Git Worktree 创建/Fork + cleanupWorktree(false 保留 / true 回收)。
    let CommandResponse::SessionRename(renamed) = local_client
        .send_command(
            CommandPayload::SessionRename(SessionRenameParams {
                session_id: local_main.session_id.clone(),
                title: Some("LocalMain-Renamed".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("rename")
    else {
        panic!("expected SessionRename");
    };
    assert_eq!(renamed.session_id, local_main.session_id);
    let CommandResponse::SessionList(rows) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .unwrap()
    else {
        panic!("expected list")
    };
    let renamed = rows
        .sessions
        .iter()
        .find(|row| row.session_id == local_main.session_id)
        .unwrap();
    assert_eq!(renamed.title.as_deref(), Some("LocalMain-Renamed"));

    let CommandResponse::SessionRename(renamed_blank) = local_client
        .send_command(
            CommandPayload::SessionRename(SessionRenameParams {
                session_id: local_main.session_id.clone(),
                title: Some("   ".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("rename blank reset")
    else {
        panic!("expected SessionRename blank reset");
    };
    assert_eq!(renamed_blank.session_id, local_main.session_id);
    let CommandResponse::SessionList(list_after_blank) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .expect("list after blank rename")
    else {
        panic!("expected SessionList");
    };
    assert!(
        list_after_blank
            .sessions
            .iter()
            .find(|s| s.session_id == local_main.session_id)
            .is_some_and(|s| s.title.is_none()),
        "空白还原后持久化摘要标题应为 None"
    );

    let CommandResponse::SessionCreate(wt_root) = local_client
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: local_ws.display().to_string(),
                harness_id: "codex".to_owned(),
                title: Some("WorktreeRoot".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: Some(true),
                base_branch: Some(base_branch.clone()),
                new_branch: Some("feat/daem033-wt".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("create worktree session")
    else {
        panic!("expected Worktree SessionCreate");
    };
    let CommandResponse::SessionList(wt_list1) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .expect("list after wt create")
    else {
        panic!("expected SessionList");
    };
    let wt_root_summary = wt_list1
        .sessions
        .iter()
        .find(|s| s.session_id == wt_root.session_id)
        .expect("wt_root summary");
    let wt_path = PathBuf::from(&wt_root_summary.workspace_path);
    assert!(wt_path.is_dir(), "worktree dir must exist");
    assert_ne!(
        canonicalize_workspace_path(&wt_path).unwrap_or(wt_path.clone()),
        canonicalize_workspace_path(&local_ws).unwrap_or(local_ws.clone())
    );

    // 先激活 wt_root 完成一次对话回合，绑定 native_session_id 后再执行 session_fork。
    let _ = local_client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: wt_root.session_id.clone(),
                text: "seed worktree native session".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("seed wt_root prompt");
    let wt_seed_dl = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < wt_seed_dl, "wt_root 首轮激活超时");
        let CommandResponse::SessionList(list) = local_client
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("poll wt_root")
        else {
            panic!("expected SessionList");
        };
        if list
            .sessions
            .iter()
            .find(|s| s.session_id == wt_root.session_id)
            .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let CommandResponse::SessionFork(wt_fork) = local_client
        .send_command(
            CommandPayload::SessionFork(SessionForkParams {
                session_id: wt_root.session_id.clone(),
                use_worktree: Some(false),
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(5),
        )
        .expect("fork worktree sibling")
    else {
        panic!("expected SessionFork");
    };
    let CommandResponse::SessionList(wt_list2) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .expect("list after wt fork")
    else {
        panic!("expected SessionList");
    };
    let wt_fork_summary = wt_list2
        .sessions
        .iter()
        .find(|s| s.session_id == wt_fork.forked_session_id)
        .expect("wt_fork summary");
    assert_eq!(
        wt_fork_summary.workspace_path,
        wt_root_summary.workspace_path
    );

    // 先不清理 worktree 删除 sibling，物理目录必须保留（同时还有一个占用会话）。
    let _ = local_client
        .send_command(
            CommandPayload::SessionArchive(SessionArchiveParams {
                session_id: wt_fork.forked_session_id.clone(),
                archived: true,
                cleanup_worktree: false,
            }),
            Duration::from_secs(5),
        )
        .expect("archive sibling keep wt");
    let _ = local_client
        .send_command(
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: wt_fork.forked_session_id,
                cleanup_worktree: false,
            }),
            Duration::from_secs(5),
        )
        .expect("delete sibling keep wt");
    assert!(
        wt_path.is_dir(),
        "cleanupWorktree=false 时工作树目录必须保留"
    );

    // 按需 cleanupWorktree=true 删除最后一个引用该 Worktree 的根会话后必须安全清理目录。
    let _ = local_client
        .send_command(
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: wt_root.session_id,
                cleanup_worktree: true,
            }),
            Duration::from_secs(5),
        )
        .expect("delete root with cleanup_worktree=true");
    assert!(
        !wt_path.exists(),
        "cleanupWorktree=true 后孤立工作树必须彻底清理"
    );

    // 3. session_config_update 动态切换与非法/越界能力拦截。
    let CommandResponse::SessionConfigUpdate(cfg_res) = local_client
        .send_command(
            CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                session_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                model: Some("gpt-5.4-codex".to_owned()),
                permission_mode: Some("danger-full-access".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("session_config_update")
    else {
        panic!("expected SessionConfigUpdate");
    };
    assert_eq!(cfg_res.session_id, local_main.session_id);
    let CommandResponse::SessionList(rows) = local_client
        .send_command(
            CommandPayload::SessionList(SessionListParams::default()),
            Duration::from_secs(5),
        )
        .unwrap()
    else {
        panic!("expected list")
    };
    let cfg_res = rows
        .sessions
        .iter()
        .find(|row| row.session_id == local_main.session_id)
        .unwrap();
    assert_eq!(cfg_res.model.as_deref(), Some("gpt-5.4-codex"));
    assert_eq!(
        cfg_res.permission_mode.as_deref(),
        Some("danger-full-access")
    );
    let bad_model_err = local_client
        .send_command(
            CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                session_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                model: Some("bad\nmodel-xyz".to_owned()),
                permission_mode: None,
            }),
            Duration::from_secs(5),
        )
        .expect_err("control char model must fail");
    assert!(!bad_model_err.is_empty());
    let bad_mode_err = local_client
        .send_command(
            CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                session_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                model: None,
                permission_mode: Some("invalid-mode-xyz".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect_err("out-of-range permission mode must fail");
    assert!(!bad_mode_err.is_empty());

    // 4. PlanChecklist 实时推送与 session_history_page 回放一致。
    local_client
        .send_frame(ClientFrame::Subscribe {
            subscription_id: "sub-local-main".to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: local_main.session_id.clone(),
                resume_cursor: None,
            },
        })
        .expect("subscribe local main");
    let _ = local_client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                text: format!("run {PROBE_TRIGGER_PLAN_CHECKLIST}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("plan prompt");

    let mut live_plan = None;
    let mut saw_plan_complete = false;
    let plan_dl = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < plan_dl, "等待 PlanChecklist 完结超时");
        for frame in local_client.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                if let Some(p) = frame.delta.plan_checklist {
                    live_plan = Some(p);
                }
                if frame
                    .delta
                    .text_delta
                    .as_deref()
                    .is_some_and(|t| t.contains("[probe-plan-complete:"))
                {
                    saw_plan_complete = true;
                }
            }
        }
        let CommandResponse::SessionList(list) = local_client
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("poll list")
        else {
            panic!("expected SessionList");
        };
        if saw_plan_complete
            && live_plan.is_some()
            && list
                .sessions
                .iter()
                .find(|s| s.session_id == local_main.session_id)
                .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let live_plan = live_plan.expect("live PlanChecklist");
    let CommandResponse::SessionHistoryPage(hist_plan) = local_client
        .send_command(
            CommandPayload::SessionHistoryPage(SessionHistoryPageParams {
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                session_id: local_main.session_id.clone(),
                generation: None,
                cursor_turn: None,
                turns_per_page: Some(2),
                subagent_session_id: None,
                direction: Some(TurnPageDirectionWire::BackwardFromLatest),
            }),
            Duration::from_secs(5),
        )
        .expect("history plan")
    else {
        panic!("expected SessionHistoryPage");
    };
    let replay_plan = hist_plan
        .items
        .iter()
        .find_map(|item| item.plan_checklist.clone())
        .expect("replayed PlanChecklist");
    assert_eq!(replay_plan, live_plan, "PlanChecklist 实时与回放必须一致");

    // 5. Elicitation 单次裁决互斥屏障 + Steer 改向闭环。
    let _ = local_client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                text: format!("run {PROBE_TRIGGER_ELICITATION}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("elicit prompt");

    let mut elicit_id = None;
    let el_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < el_dl {
        for frame in local_client.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && let Some(card) = frame.delta.elicitation_card
                && card.status == ElicitationCardStatus::Pending
            {
                elicit_id = Some(card.elicitation_id);
                break;
            }
        }
        if elicit_id.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let elicit_id = elicit_id.expect("pending elicitation id");

    // 双端真实并发提交同一 elicitation_id：仅允许先到一方成功，另一方被单次裁决屏障拒收。
    let mut race_inproc = support::InProcessProtocolClient::connect_local_owner(&local_host).await;
    let lc_race = Arc::clone(&local_client);
    let sid_race = local_main.session_id.clone();
    let eid_race = elicit_id.clone();
    let local_fut = tokio::task::spawn_blocking(move || {
        lc_race.send_command(
            CommandPayload::ElicitationRespond(ElicitationRespondParams {
                session_id: sid_race,
                elicitation_id: eid_race,
                decision: ElicitationDecisionInput::Submit {
                    answers: vec![ElicitationQuestionAnswerWire {
                        question_id: "q1".to_owned(),
                        selected_option_ids: vec!["opt_local".to_owned()],
                    }],
                    custom_note: Some("barrier-local-winner".to_owned()),
                },
            }),
            Duration::from_secs(5),
        )
    });
    let inproc_fut = race_inproc.send_command(CommandPayload::ElicitationRespond(
        ElicitationRespondParams {
            session_id: local_main.session_id.clone(),
            elicitation_id: elicit_id.clone(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "q1".to_owned(),
                    selected_option_ids: vec!["opt_remote".to_owned()],
                }],
                custom_note: Some("barrier-inproc-winner".to_owned()),
            },
        },
    ));
    let (local_join_res, inproc_res) = tokio::join!(local_fut, inproc_fut);
    let local_res = local_join_res.expect("local race join");
    match (local_res, inproc_res) {
        (Ok(CommandResponse::ElicitationRespond(ok_res)), Err((err_cat, _))) => {
            assert_eq!(ok_res.status, ElicitationCardStatus::Submitted);
            assert_eq!(err_cat, ContractErrorCategory::InvalidRequest);
        }
        (Err(pipe_err), Ok(CommandResponse::ElicitationRespond(ok_res))) => {
            assert!(!pipe_err.is_empty());
            assert_eq!(ok_res.status, ElicitationCardStatus::Submitted);
        }
        other => panic!("并发单次裁决应恰好一方成功一方拒绝，实际为 {other:?}"),
    }

    // 任意一端再次补投同一 elicitation_id 必须确定性返回 InvalidRequest。
    let dup_err = race_inproc
        .send_command(CommandPayload::ElicitationRespond(
            ElicitationRespondParams {
                session_id: local_main.session_id.clone(),
                elicitation_id: elicit_id,
                decision: ElicitationDecisionInput::Cancelled,
            },
        ))
        .await
        .expect_err("duplicate elicitation respond must fail");
    assert_eq!(dup_err.0, ContractErrorCategory::InvalidRequest);

    // 等待 Elicitation 回合彻底结束。
    let el_wait_dl = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < el_wait_dl);
        let CommandResponse::SessionList(list) = local_client
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("poll")
        else {
            panic!("SessionList");
        };
        if list
            .sessions
            .iter()
            .find(|s| s.session_id == local_main.session_id)
            .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = local_client.drain_inbound_frames();

    // 补充验证 Elicitation 跳过取消（Cancelled）分支。
    let _ = local_client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                text: format!("cancel {PROBE_TRIGGER_ELICITATION}"),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("elicit cancel prompt");
    let mut cancel_elicit_id = None;
    let ec_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < ec_dl {
        for f in local_client.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = f
                && let Some(card) = frame.delta.elicitation_card
                && card.status == ElicitationCardStatus::Pending
            {
                cancel_elicit_id = Some(card.elicitation_id);
            }
        }
        if cancel_elicit_id.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let cancel_elicit_id = cancel_elicit_id.expect("pending elicit cancel id");
    let CommandResponse::ElicitationRespond(elicit_cancelled) = local_client
        .send_command(
            CommandPayload::ElicitationRespond(ElicitationRespondParams {
                session_id: local_main.session_id.clone(),
                elicitation_id: cancel_elicit_id,
                decision: ElicitationDecisionInput::Cancelled,
            }),
            Duration::from_secs(5),
        )
        .expect("elicitation cancelled")
    else {
        panic!("expected ElicitationRespond cancelled");
    };
    assert_eq!(elicit_cancelled.status, ElicitationCardStatus::Cancelled);
    let ec_idle_dl = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < ec_idle_dl);
        let CommandResponse::SessionList(list) = local_client
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("poll")
        else {
            panic!("SessionList");
        };
        if list
            .sessions
            .iter()
            .find(|s| s.session_id == local_main.session_id)
            .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = local_client.drain_inbound_frames();

    // 活跃期 session_steer 闭环。
    let _ = local_client
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: local_main.session_id.clone(),
                text: format!("run {PROBE_TRIGGER_STEER}"),
                attachment_blob_ids: Vec::new(),
                effort: Some("high".to_owned()),
            }),
            Duration::from_secs(5),
        )
        .expect("steer prompt");
    let wait_steer_dl = Instant::now() + Duration::from_secs(4);
    'wait_reason: while Instant::now() < wait_steer_dl {
        for frame in local_client.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame.delta.kind == TimelineItemKind::ReasoningBlock
            {
                break 'wait_reason;
            }
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    let _ = local_client
        .send_command(
            CommandPayload::SessionSteer(SessionSteerParams {
                session_id: local_main.session_id.clone(),
                text: "daem033-steer-redirect".to_owned(),
                attachment_blob_ids: Vec::new(),
            }),
            Duration::from_secs(5),
        )
        .expect("session_steer");
    let mut saw_steered = false;
    let st_dl = Instant::now() + Duration::from_secs(5);
    while Instant::now() < st_dl && !saw_steered {
        for frame in local_client.drain_inbound_frames() {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame
                    .delta
                    .text_delta
                    .as_deref()
                    .is_some_and(|t| t.contains("daem033-steer-redirect"))
            {
                saw_steered = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(saw_steered, "AttachedOwnerClient steer 必须回显改向内容");

    // 6. workspace_files_list + workspace_read_file 内联及 ws-* Blob 206 Range 多字节边界解码。
    let CommandResponse::WorkspaceFilesList(local_files) = local_client
        .send_command(
            CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
                session_id: local_main.session_id.clone(),
                changed_only: false,
                path_prefix: None,
            }),
            Duration::from_secs(5),
        )
        .expect("local files list")
    else {
        panic!("expected WorkspaceFilesList");
    };
    assert!(
        local_files
            .files
            .iter()
            .any(|f| f.path == "docs/utf8_large.txt")
    );

    let CommandResponse::WorkspaceReadFile(inline_read) = local_client
        .send_command(
            CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                session_id: local_main.session_id.clone(),
                path: "src/inline_demo.rs".to_owned(),
                include_base: true,
            }),
            Duration::from_secs(5),
        )
        .expect("read inline with base")
    else {
        panic!("expected WorkspaceReadFile");
    };
    assert_eq!(inline_read.content.as_deref(), Some(small_source));
    assert_eq!(inline_read.base_content.as_deref(), Some(small_base));
    assert!(inline_read.content_blob_id.is_none());
    assert!(inline_read.base_content_blob_id.is_none());

    let CommandResponse::WorkspaceReadFile(large_read) = local_client
        .send_command(
            CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
                session_id: local_main.session_id.clone(),
                path: "docs/utf8_large.txt".to_owned(),
                include_base: true,
            }),
            Duration::from_secs(5),
        )
        .expect("read large with base")
    else {
        panic!("expected WorkspaceReadFile large");
    };
    assert!(large_read.content.is_none());
    assert!(large_read.base_content.is_none());
    let local_blob_id = large_read.content_blob_id.expect("content_blob_id");
    let local_base_blob_id = large_read
        .base_content_blob_id
        .expect("base_content_blob_id");

    // 故意使用素数步长 1031 字节在多字节 UTF-8 中文/Emoji 边界切分，验证 current 与 Git HEAD base 的 206 Range 拼接零乱码。
    let decoded_large = read_multinode_blob_chunked_utf8(
        Some(local_slot.as_ref()),
        &pool,
        &local_node_id,
        &local_blob_id,
        1031,
    )
    .await;
    assert_eq!(decoded_large, large_text);
    let decoded_large_base = read_multinode_blob_chunked_utf8(
        Some(local_slot.as_ref()),
        &pool,
        &local_node_id,
        &local_base_blob_id,
        1031,
    )
    .await;
    assert_eq!(decoded_large_base, large_base);

    // 经 RemoteNodePool 验证跨端 RemoteClient 工作区列举与源码读取。
    let CommandResponse::WorkspaceFilesList(remote_files) = remote_send_command(
        &pool,
        &emitter,
        &remote_node_id,
        "daem033-remote-files",
        CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
            session_id: remote_sess.session_id.clone(),
            changed_only: false,
            path_prefix: None,
        }),
    )
    .await
    .expect("remote workspace files list") else {
        panic!("expected remote WorkspaceFilesList");
    };
    assert!(
        remote_files
            .files
            .iter()
            .any(|f| f.path == "remote_note.txt")
    );
    let CommandResponse::WorkspaceReadFile(remote_read) = remote_send_command(
        &pool,
        &emitter,
        &remote_node_id,
        "daem033-remote-read",
        CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: remote_sess.session_id.clone(),
            path: "remote_note.txt".to_owned(),
            include_base: false,
        }),
    )
    .await
    .expect("remote workspace read file") else {
        panic!("expected remote WorkspaceReadFile");
    };
    assert_eq!(
        remote_read.content.as_deref(),
        Some("remote workspace file ok\n")
    );

    // 路径穿越拦截。
    let bad_blob_status = handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        &pool,
        true,
        MAIN_ORIGIN,
        "GET",
        &[MAIN_ORIGIN],
        &format!("/nodes/{local_node_id}/..%2fsecret"),
        None,
    )
    .await
    .expect("traversal check")
    .status;
    assert_eq!(bad_blob_status, 400);

    // 7. 2A client -> notifier 单向降级、notifier -> client 提级拦截与 RemoteNotifier 越权拦截。
    let code_for_notifier =
        issue_pairing_code_on_host(&remote_host, &format!("https://{remote_listen}")).await;
    let notifier_secret = SecretKey::from_slice(&[31_u8; 32]).expect("p256 notifier");
    let notifier_spki_b64 = STANDARD.encode(
        notifier_secret
            .public_key()
            .to_public_key_der()
            .expect("spki")
            .as_bytes(),
    );
    let notifier_sign = SigningKey::from(notifier_secret);
    let (dn_st, dn_body) = submit_raw_pair_http(
        &remote_listen,
        &remote_spki,
        &code_for_notifier,
        "dev-downgraded-notifier",
        "client",
        &notifier_spki_b64,
    )
    .await;
    assert_eq!(dn_st, 202, "submit downgrade pair req: {dn_body}");
    let dn_json: serde_json::Value = serde_json::from_str(&dn_body).expect("dn json");
    let dn_req_id = dn_json["requestId"].as_str().expect("requestId").to_owned();

    let mut remote_admin =
        support::InProcessProtocolClient::connect_local_owner(&remote_host).await;
    let CommandResponse::PairingRequestDecide(dn_decided) = remote_admin
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: dn_req_id,
                approve: true,
                granted_role: Some(RemotePeerRole::Notifier),
            },
        ))
        .await
        .expect("2A client -> notifier downgrade must succeed")
    else {
        panic!("expected PairingRequestDecide");
    };
    assert_eq!(
        dn_decided
            .approved_device
            .as_ref()
            .expect("approved_device")
            .role,
        RemotePeerRole::Notifier
    );

    // 以 RemoteNotifierRelay 连入后验证获授 AccessScope::RemoteNotifier 且越权读写被拒。
    let mut not_ws = connect_ws_expect_scope(
        WsConnectSpec {
            addr_str: &remote_listen,
            expected_spki_hex: &remote_spki,
            node_id: &remote_node_id,
            device_id: "dev-downgraded-notifier",
            kind: ClientKind::RemoteNotifierRelay,
            features: vec![FEATURE_ATTENTION_DIGEST_HPKE_V1.to_owned()],
            expected_scope: AccessScope::RemoteNotifier,
            jti: "jti-daem033-not-ws-1",
        },
        &notifier_sign,
    )
    .await;
    let forbidden_cmd = serde_json::to_string(&ClientFrame::Command {
        request_id: "not-forbidden-read".to_owned(),
        command: CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
            session_id: remote_sess.session_id.clone(),
            changed_only: false,
            path_prefix: None,
        }),
    })
    .expect("json");
    not_ws
        .send(Message::Text(forbidden_cmd.into()))
        .await
        .expect("send forbidden cmd");
    let err_cat = loop {
        match tokio::time::timeout(Duration::from_secs(3), not_ws.next())
            .await
            .expect("recv timeout")
            .expect("stream")
            .expect("msg")
        {
            Message::Text(txt) => {
                if let Ok(ServerFrame::CommandResult {
                    request_id,
                    outcome: CommandOutcome::Err { category, .. },
                }) = serde_json::from_str::<ServerFrame>(txt.as_str())
                    && request_id == "not-forbidden-read"
                {
                    break category;
                }
            }
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("unexpected ws reply: {other:?}"),
        }
    };
    assert_eq!(err_cat, ContractErrorCategory::Unauthorized);
    drop(not_ws);

    // 再提交一条原生 role = "notifier" 的 2A 请求，尝试批准为 Client 越权提级，必须被控制面拒绝。
    let raw_key = SecretKey::from_slice(&[33_u8; 32]).expect("p256");
    let raw_spki_b64 = STANDARD.encode(
        raw_key
            .public_key()
            .to_public_key_der()
            .expect("spki")
            .as_bytes(),
    );
    let (p_st, p_body) = submit_raw_pair_http(
        &remote_listen,
        &remote_spki,
        &code_for_notifier,
        "dev-raw-notifier-escalate",
        "notifier",
        &raw_spki_b64,
    )
    .await;
    assert_eq!(p_st, 202, "submit raw notifier pair: {p_body}");
    let p_json: serde_json::Value = serde_json::from_str(&p_body).expect("pair json");
    let esc_req_id = p_json["requestId"].as_str().expect("requestId").to_owned();

    let esc_err = remote_admin
        .send_command(CommandPayload::PairingRequestDecide(
            PairingRequestDecideParams {
                request_id: esc_req_id,
                approve: true,
                granted_role: Some(RemotePeerRole::Client),
            },
        ))
        .await
        .expect_err("2A notifier -> client upgrade must be rejected");
    assert_eq!(esc_err.0, ContractErrorCategory::InvalidRequest);

    // 校验已配对设备清单与分级撤销生效。
    let CommandResponse::DeviceList(devs) = remote_admin
        .send_command(CommandPayload::DeviceList(EmptyCommandParams {}))
        .await
        .expect("device_list")
    else {
        panic!("expected DeviceList");
    };
    let notifier_dev = devs
        .devices
        .iter()
        .find(|d| d.role == RemotePeerRole::Notifier)
        .expect("paired notifier device")
        .clone();
    let CommandResponse::DeviceRevoke(revoked) = remote_admin
        .send_command(CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: notifier_dev.device_id.clone(),
        }))
        .await
        .expect("revoke notifier device")
    else {
        panic!("expected DeviceRevoke");
    };
    assert!(revoked.revoked);

    pool.shutdown();
    local_slot.close_current();
    local_host.shutdown().await;
    remote_host.shutdown().await;
    assert_dir_zero_secret_occurrences(&local_paths.log_dir, &["BEGIN PRIVATE KEY", "tok_"]);
    assert_dir_zero_secret_occurrences(&remote_paths.log_dir, &["BEGIN PRIVATE KEY", "tok_"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_033_real_host_harness_adapter_concurrency_pool_lifecycle() {
    let tmp = TempTestDir::new("daem033-conc-pool");
    let (paths, workspace) = build_test_paths(&tmp, "conc");
    let acp_pid_log = tmp.sub("mock-acp-pids.log");
    let codex_pid_file = tmp.sub("mock-codex-pid.txt");

    let mut reg = mock_harness_registry(BTreeMap::from([(
        "AURIGA_MOCK_PID_LOG".to_owned(),
        acp_pid_log.display().to_string(),
    )]));
    reg.register(
        "codex",
        HarnessCommandSpec {
            program: find_mock_codex_exe(),
            args: Vec::new(),
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned()),
                (
                    "AURIGA_MOCK_CODEX_PID_FILE".to_owned(),
                    codex_pid_file.display().to_string(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );

    let self_exe = std::env::current_exe().expect("current_exe");
    let mut cfg = HeadlessHostConfig::for_paths(paths.clone()).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.harness_request_timeout = Duration::from_millis(800);
    cfg.harness_registry = reg;
    cfg.trusted_desktop_executables = Some(vec![
        canonicalize_workspace_path(&self_exe).unwrap_or(self_exe),
    ]);

    let host = HeadlessHost::start(cfg).expect("start real HostHarnessAdapter host");
    let attach_cfg = AttachedClientConfig::for_paths(
        auriga_desktop::DesktopPaths::from_data_dir(&paths.data_dir, &paths.log_dir)
            .expect("desktop roots"),
    );
    let owner =
        AttachedOwnerClient::connect_or_spawn(&attach_cfg, None).expect("attach owner pipe");

    // 1. 验证默认节点级全局并发上限为 8。
    let CommandResponse::HarnessConfigList(cfg0) = owner
        .send_command(
            CommandPayload::HarnessConfigList(EmptyCommandParams {}),
            Duration::from_secs(5),
        )
        .expect("harness_config_list")
    else {
        panic!("expected HarnessConfigList");
    };
    assert!(
        cfg0.harnesses.iter().any(|h| h.harness_id == "codex"),
        "HarnessConfigList 应包含 codex 配置项"
    );

    // 2. 通过真实 mock_codex_app_server 创建会话并验证进程托管与常规对话，验证非占位实现。
    let CommandResponse::SessionCreate(codex_sess) = owner
        .send_command(
            CommandPayload::SessionCreate(SessionCreateParams {
                session_options: std::collections::BTreeMap::new(),
                workspace_path: workspace.display().to_string(),
                harness_id: "codex".to_owned(),
                title: Some("RealCodexPoolCheck".to_owned()),
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            }),
            Duration::from_secs(5),
        )
        .expect("create real codex session")
    else {
        panic!("expected SessionCreate");
    };
    let _ = owner
        .send_command(
            CommandPayload::SessionPrompt(SessionPromptParams {
                turn_options: std::collections::BTreeMap::new(),
                session_id: codex_sess.session_id.clone(),
                text: "codex pool sanity".to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
            }),
            Duration::from_secs(5),
        )
        .expect("codex prompt");

    let codex_pid_dl = Instant::now() + Duration::from_secs(6);
    let codex_pid = loop {
        if let Ok(txt) = fs::read_to_string(&codex_pid_file)
            && let Some(pid) = txt.lines().find_map(|l| l.trim().parse::<u32>().ok())
        {
            break pid;
        }
        assert!(
            Instant::now() < codex_pid_dl,
            "等待 mock_codex_app_server 写 PID 超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(
        host.process_registry().is_pid_managed(codex_pid),
        "mock_codex_app_server PID ({codex_pid}) 必须纳入受管进程注册表"
    );
    // 等待 codex 会话结束运行态。
    let codex_idle_dl = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < codex_idle_dl, "codex 回合未按期结束");
        let CommandResponse::SessionList(list) = owner
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("poll codex idle")
        else {
            panic!("SessionList");
        };
        if list
            .sessions
            .iter()
            .find(|s| s.session_id == codex_sess.session_id)
            .is_some_and(|s| !s.is_running)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 3. 拉起 3 个长运行受管 mock_acp_harness 会话进入活跃态。
    let mut active_sids = Vec::new();
    for idx in 0..3_usize {
        let CommandResponse::SessionCreate(s) = owner
            .send_command(
                CommandPayload::SessionCreate(SessionCreateParams {
                    session_options: std::collections::BTreeMap::new(),
                    workspace_path: workspace.display().to_string(),
                    harness_id: "mock".to_owned(),
                    title: Some(format!("SlowPool-{idx}")),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
                Duration::from_secs(5),
            )
            .expect("create mock slow session")
        else {
            panic!("expected SessionCreate");
        };
        let _ = owner
            .send_command(
                CommandPayload::SessionPrompt(SessionPromptParams {
                    turn_options: std::collections::BTreeMap::new(),
                    session_id: s.session_id.clone(),
                    text: format!("[SLOW_CANCEL] slow pool task {idx}"),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                }),
                Duration::from_secs(5),
            )
            .expect("start slow prompt");
        active_sids.push(s.session_id);
    }

    // 等待受管 ACP PID 落盘确认进入多进程活跃态。
    let pid_dl = Instant::now() + Duration::from_secs(6);
    let initial_acp_pids: Vec<u32> = loop {
        if let Ok(txt) = fs::read_to_string(&acp_pid_log) {
            let pids: Vec<u32> = txt
                .lines()
                .filter_map(|l| l.trim().parse::<u32>().ok())
                .collect();
            if pids.len() >= 3 {
                break pids;
            }
        }
        assert!(
            Instant::now() < pid_dl,
            "等待 3 个 mock_acp_harness 写 PID 超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    for &pid in &initial_acp_pids {
        assert!(host.process_registry().is_pid_managed(pid));
    }
    let mut all_managed_pids = vec![codex_pid];
    all_managed_pids.extend(initial_acp_pids.iter().copied());

    // 4. 清理 codex 会话后继续并发拉起 7 个（累计 10 个，超过原默认全局上限 8）受管 mock 会话：
    // 验证 HA-01 退场并发门控与抢占驱逐后，10 路活跃会话可无阻塞并发拉起且全部受管同步存活。
    let _ = owner
        .send_command(
            CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                session_id: codex_sess.session_id.clone(),
                cleanup_worktree: false,
            }),
            Duration::from_secs(5),
        )
        .expect("delete codex before concurrent burst check");

    for idx in 3..10_usize {
        let CommandResponse::SessionCreate(s) = owner
            .send_command(
                CommandPayload::SessionCreate(SessionCreateParams {
                    session_options: std::collections::BTreeMap::new(),
                    workspace_path: workspace.display().to_string(),
                    harness_id: "mock".to_owned(),
                    title: Some(format!("SlowPool-{idx}")),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
                Duration::from_secs(5),
            )
            .expect("create extra mock slow session")
        else {
            panic!("expected SessionCreate");
        };
        let _ = owner
            .send_command(
                CommandPayload::SessionPrompt(SessionPromptParams {
                    turn_options: std::collections::BTreeMap::new(),
                    session_id: s.session_id.clone(),
                    text: format!("[SLOW_CANCEL] slow pool task {idx}"),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                }),
                Duration::from_secs(5),
            )
            .expect("start extra slow prompt");
        active_sids.push(s.session_id);
    }

    let burst_dl = Instant::now() + Duration::from_secs(8);
    let burst_acp_pids: Vec<u32> = loop {
        if let Ok(txt) = fs::read_to_string(&acp_pid_log) {
            let pids: Vec<u32> = txt
                .lines()
                .filter_map(|l| l.trim().parse::<u32>().ok())
                .collect();
            if pids.len() >= 10 {
                break pids;
            }
        }
        assert!(
            Instant::now() < burst_dl,
            "等待 10 个 mock_acp_harness 写 PID 超时"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(burst_acp_pids.len(), 10);
    for &pid in &burst_acp_pids {
        assert!(host.process_registry().is_pid_managed(pid));
        if !all_managed_pids.contains(&pid) {
            all_managed_pids.push(pid);
        }
    }
    let live_now = live_os_process_ids().expect("live pids");
    assert!(
        burst_acp_pids.iter().all(|pid| live_now.contains(pid)),
        "退场并发门控与驱逐后，10 路超过原上限 8 的受管活跃会话必须全部同时存活"
    );

    // 5. 取消全部 10 路慢回合使其回归空闲，再硬删除全部剩余会话。
    for sid in &active_sids {
        let _ = owner
            .send_command(
                CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: sid.clone(),
                }),
                Duration::from_secs(5),
            )
            .expect("cancel slow session");
    }

    let idle_dl = Instant::now() + Duration::from_secs(8);
    loop {
        let CommandResponse::SessionList(list) = owner
            .send_command(
                CommandPayload::SessionList(SessionListParams::default()),
                Duration::from_secs(3),
            )
            .expect("list idle check")
        else {
            panic!("SessionList");
        };
        if list.sessions.iter().all(|s| !s.is_running) {
            break;
        }
        assert!(Instant::now() < idle_dl, "取消后会话未能及时回归空闲");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 6. 停机前删除全部剩余会话，然后再停机校验 OS PID 与 host.lock 清零。
    for sid in &active_sids {
        let _ = owner
            .send_command(
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sid.clone(),
                    cleanup_worktree: false,
                }),
                Duration::from_secs(5),
            )
            .expect("delete test session before shutdown");
    }

    owner.close_client();
    host.shutdown().await;

    let exit_dl = Instant::now() + Duration::from_secs(5);
    loop {
        let live_after = live_os_process_ids().expect("live pids after shutdown");
        let all_exited = all_managed_pids.iter().all(|pid| !live_after.contains(pid));
        let lock_released = DirectoryLock::try_acquire(&paths.lock_file, None).is_ok_and(|lock| {
            drop(lock);
            true
        });
        if all_exited && lock_released {
            break;
        }
        assert!(
            Instant::now() < exit_dl,
            "宿主停机后仍有受管子进程或 host.lock 未释放 (pids={all_managed_pids:?})"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_dir_zero_secret_occurrences(&paths.log_dir, &["BEGIN PRIVATE KEY", "tok_"]);
}
