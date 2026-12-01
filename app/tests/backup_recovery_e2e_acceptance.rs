#![cfg(windows)]
#![allow(
    clippy::too_many_lines,
    reason = "End-to-end real-binary backup and isolated restore lifecycle test"
)]

use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acp_remote::{
    backup::{
        BackupManifest, BackupVerificationReport, ComponentVerifyStatus, NativeBackupSpec,
        NativeScopeSpec, RestoreActivationReport, RestoreOverallStatus, RestoreVerificationReport,
    },
    claims::{
        Id128, NodeId, Nonce256, PairStatusValue, PublicKeySec1, UnixSeconds, verify_auth_host,
        verify_claim_result, verify_status_result,
    },
    config::TranscriptCacheConfig,
    domain::EntityId,
    ipc::{self, LocalIpcAddress},
    jws::{JwsType, sign},
    transcript_cache::{ManualRetentionClock, NoProtectedSessions, TranscriptCacheStore},
};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::SigningKey;
use rustls::pki_types::{CertificateDer, ServerName};
use sqlx::{sqlite::SqliteConnectOptions, sqlite::SqlitePoolOptions};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::{
    client_async,
    tungstenite::{ClientRequestBuilder, Message as WsMessage},
};

const CONTROL_PATH: &str = "/api/access/v1/control";
const CONTROL_PROTOCOL: &str = "acpr.access.v1";

struct ProcessJob(std::os::windows::io::OwnedHandle);

impl ProcessJob {
    fn new() -> Self {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // SAFETY: anonymous job owned exclusively by this test process.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        assert!(!raw.is_null(), "CreateJobObjectW failed");
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: valid job handle and correctly sized limit struct.
        let set_ok = unsafe {
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                u32::try_from(std::mem::size_of_val(&limits)).expect("struct size"),
            )
        };
        assert_ne!(set_ok, 0, "SetInformationJobObject failed");
        // SAFETY: `raw` is a newly created handle wrapped once here.
        Self(unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    fn assign(&self, child: &Child) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        // SAFETY: both handles are valid and live during this call.
        let ok = unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) };
        assert_ne!(ok, 0, "AssignProcessToJobObject failed");
    }

    fn active_processes(&self) -> u32 {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: valid job handle and accounting struct buffer.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut counts).cast(),
                u32::try_from(std::mem::size_of_val(&counts)).expect("struct size"),
                std::ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0, "QueryInformationJobObject failed");
        counts.ActiveProcesses
    }
}

struct E2eArea {
    root: PathBuf,
    orig_data: PathBuf,
    iso_data: PathBuf,
    orig_config: PathBuf,
    iso_config: PathBuf,
    orig_ipc: LocalIpcAddress,
    iso_ipc: LocalIpcAddress,
    orig_port: u16,
    iso_port: u16,
    tls_roots: Arc<rustls::RootCertStore>,
}

impl Drop for E2eArea {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn free_loopback_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback port");
    listener.local_addr().expect("local addr").port()
}

fn toml_escaped(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

fn write_node_config(
    config_path: &Path,
    data_dir: &Path,
    port: u16,
    cert_path: &Path,
    key_path: &Path,
) {
    let origin = format!("https://localhost:{port}");
    let toml_text = format!(
        "data_dir = \"{}\"\nlisten = \"127.0.0.1:{port}\"\ncanonical_origin = \"{origin}\"\ntls_cert = \"{}\"\ntls_key = \"{}\"\n",
        toml_escaped(data_dir),
        toml_escaped(cert_path),
        toml_escaped(key_path),
    );
    fs::write(config_path, toml_text).expect("write node config");
}

fn setup_area() -> E2eArea {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("acp-remote-bkr-e2e-{}-{nanos}", std::process::id()));
    let orig_data = root.join("orig-data");
    let iso_data = root.join("iso-data");
    fs::create_dir_all(&orig_data).expect("create orig_data");

    let cert =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])
            .expect("generate self-signed cert");
    let cert_path = root.join("node.crt.pem");
    let key_path = root.join("node.key.pem");
    fs::write(&cert_path, cert.cert.pem()).expect("write cert");
    fs::write(&key_path, cert.signing_key.serialize_pem()).expect("write key");

    let mut tls_roots = rustls::RootCertStore::empty();
    tls_roots
        .add(CertificateDer::from(cert.cert.der().to_vec()))
        .expect("add root cert");

    let orig_port = free_loopback_port();
    let iso_port = free_loopback_port();
    let orig_config = root.join("orig.toml");
    let iso_config = root.join("iso.toml");
    write_node_config(&orig_config, &orig_data, orig_port, &cert_path, &key_path);
    write_node_config(&iso_config, &iso_data, iso_port, &cert_path, &key_path);

    let orig_ipc = LocalIpcAddress::for_data_directory(&orig_data).expect("orig ipc");
    // iso_data does not exist yet; create & resolve after restore verify creates it.
    fs::create_dir_all(&iso_data).expect("temp iso_data for ipc");
    let iso_ipc = LocalIpcAddress::for_data_directory(&iso_data).expect("iso ipc");
    fs::remove_dir(&iso_data).expect("remove empty iso_data before restore verify");

    E2eArea {
        root,
        orig_data,
        iso_data,
        orig_config,
        iso_config,
        orig_ipc,
        iso_ipc,
        orig_port,
        iso_port,
        tls_roots: Arc::new(tls_roots),
    }
}

fn spawn_daemon(bin: &Path, config: &Path, job: &ProcessJob) -> Child {
    let child = Command::new(bin)
        .arg("--config")
        .arg(config)
        .arg("daemon")
        .arg("start")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn acp-remote daemon");
    job.assign(&child);
    child
}

async fn wait_daemon_ready(ipc_addr: &LocalIpcAddress) -> ipc::NodeStatus {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(status) = ipc::status(ipc_addr).await
            && status.state == "ready"
        {
            return status;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for daemon ready at {}",
            ipc_addr.pipe_name
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}

async fn stop_daemon(ipc_addr: &LocalIpcAddress, mut child: Child) {
    let _ = timeout(Duration::from_secs(10), ipc::stop(ipc_addr)).await;
    let status = tokio::task::block_in_place(|| child.wait()).expect("wait stopped daemon");
    assert!(status.success(), "daemon exit status: {status}");
}

fn run_cli_json<T: serde::de::DeserializeOwned>(bin: &Path, args: &[&str]) -> T {
    let output = Command::new(bin)
        .args(args)
        .output()
        .expect("run acp-remote CLI");
    assert!(
        output.status.success(),
        "command {:?} failed ({}):\nstdout: {}\nstderr: {}",
        args,
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("parse CLI JSON output")
}

fn binary_scan_dir(dir: &Path, needle: &[u8]) -> usize {
    let mut hits = 0_usize;
    if !dir.exists() {
        return 0;
    }
    for entry in fs::read_dir(dir).expect("read_dir") {
        let entry = entry.expect("entry");
        let path = entry.path();
        if path.is_dir() {
            hits += binary_scan_dir(&path, needle);
        } else if path.is_file() {
            let bytes = fs::read(&path).expect("read file");
            if bytes.windows(needle.len()).any(|w| w == needle) {
                hits += 1;
            }
        }
    }
    hits
}

async fn https_post_json(
    roots: Arc<rustls::RootCertStore>,
    port: u16,
    path: &str,
    body: &serde_json::Value,
) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let cfg = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect https");
    let mut tls = TlsConnector::from(Arc::new(cfg))
        .connect(
            ServerName::try_from("localhost").expect("server name"),
            stream,
        )
        .await
        .expect("tls handshake");
    let body_bytes = serde_json::to_vec(body).expect("json");
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: https://localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    );
    tls.write_all(req.as_bytes()).await.expect("write req");
    tls.write_all(&body_bytes).await.expect("write body");
    tls.flush().await.expect("flush");
    let mut resp = Vec::new();
    tls.read_to_end(&mut resp).await.expect("read resp");
    let header_end = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let status_line = std::str::from_utf8(&resp[..header_end])
        .expect("utf8 headers")
        .lines()
        .next()
        .expect("status line");
    let code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("parse code");
    let payload: serde_json::Value =
        serde_json::from_slice(&resp[header_end + 4..]).expect("json response");
    (code, payload)
}

struct PairedClient {
    client_id: String,
    signing_key: SigningKey,
    public_key: Vec<u8>,
}

async fn pair_client_e2e(
    ipc_addr: &LocalIpcAddress,
    roots: Arc<rustls::RootCertStore>,
    port: u16,
    seed: [u8; 32],
    display_name: &str,
) -> PairedClient {
    let signing_key = SigningKey::from_slice(&seed).expect("signing key");
    let public_key = signing_key
        .verifying_key()
        .to_sec1_point(false)
        .as_bytes()
        .to_vec();
    let pub_sec1 =
        PublicKeySec1::new(public_key.clone().try_into().expect("65 bytes")).expect("sec1");

    let (mut session, start) = ipc::begin_pairing(ipc_addr).await.expect("begin pairing");

    // Step 1: lookup
    let req_id_lookup = Id128::new([seed[0]; 16]);
    let (code, lookup_json) = https_post_json(
        Arc::clone(&roots),
        port,
        "/api/access/v1/pair/lookup",
        &serde_json::json!({
            "v": 1,
            "code": start.code,
            "requestId": req_id_lookup,
        }),
    )
    .await;
    assert_eq!(code, 200, "lookup failed: {lookup_json}");
    let node_id_str = lookup_json["nodeId"].as_str().expect("nodeId");
    let node_pub_str = lookup_json["nodePublicKey"]
        .as_str()
        .expect("nodePublicKey");
    let pairing_id = lookup_json["pairingId"].as_str().expect("pairingId");
    let challenge_id = lookup_json["challengeId"].as_str().expect("challengeId");
    let nonce = lookup_json["nonce"].as_str().expect("nonce");
    let iat = lookup_json["iat"].as_u64().expect("iat");
    let exp = lookup_json["exp"].as_u64().expect("exp");

    let node_pub: PublicKeySec1 =
        serde_json::from_value(serde_json::Value::String(node_pub_str.to_owned()))
            .expect("node pub");
    let node_id: NodeId =
        serde_json::from_value(serde_json::Value::String(node_id_str.to_owned())).expect("node id");

    // Step 2: claim
    let claim_payload = serde_json::json!({
        "v": 1,
        "pairingId": pairing_id,
        "requestId": req_id_lookup,
        "challengeId": challenge_id,
        "nodeId": node_id,
        "origin": format!("https://localhost:{port}"),
        "clientPublicKey": pub_sec1,
        "displayName": display_name,
        "nonce": nonce,
        "iat": iat,
        "exp": exp,
    });
    let claim_jws = sign(
        JwsType::PairClaim,
        &serde_json::to_vec(&claim_payload).expect("claim bytes"),
        &signing_key,
    )
    .expect("sign claim");
    let (code, claim_json) = https_post_json(
        Arc::clone(&roots),
        port,
        "/api/access/v1/pair/claim",
        &serde_json::json!({ "v": 1, "proof": claim_jws }),
    )
    .await;
    assert_eq!(code, 200, "claim failed: {claim_json}");
    let host_proof = claim_json["hostProof"].as_str().expect("hostProof");
    verify_claim_result(host_proof, &node_pub).expect("verify host claim proof");

    let ev = session.next_event().await.expect("pending_confirmation");
    assert_eq!(ev.event, "pending_confirmation");
    session.approve().await.expect("approve");
    let approved = session.next_event().await.expect("approved event");
    assert_eq!(approved.event, "approved");
    let client_id = approved.client_id.expect("client_id");

    // Confirm status via HTTP challenge + status endpoint as well
    let req_id_status = Id128::new([seed[0].wrapping_add(1); 16]);
    let (code, chall_json) = https_post_json(
        Arc::clone(&roots),
        port,
        "/api/access/v1/pair/challenge",
        &serde_json::json!({
            "v": 1,
            "pairingId": pairing_id,
            "clientPublicKey": pub_sec1,
            "requestId": req_id_status,
        }),
    )
    .await;
    assert_eq!(code, 200, "challenge failed: {chall_json}");
    let status_challenge_id = chall_json["challengeId"].as_str().expect("challengeId");
    let status_nonce = chall_json["nonce"].as_str().expect("nonce");
    let status_iat = chall_json["iat"].as_u64().expect("iat");
    let status_exp = chall_json["exp"].as_u64().expect("exp");
    let status_req_id = chall_json["requestId"].as_str().expect("requestId");
    let status_jws = sign(
        JwsType::PairStatus,
        &serde_json::to_vec(&serde_json::json!({
            "v": 1,
            "nodeId": node_id,
            "origin": format!("https://localhost:{port}"),
            "requestId": status_req_id,
            "challengeId": status_challenge_id,
            "nonce": status_nonce,
            "iat": UnixSeconds::from_unix_seconds(status_iat).expect("iat"),
            "exp": UnixSeconds::from_unix_seconds(status_exp).expect("exp"),
            "pairingId": pairing_id,
            "clientPublicKey": pub_sec1,
        }))
        .expect("status payload"),
        &signing_key,
    )
    .expect("sign status");
    let (code, status_json) = https_post_json(
        roots,
        port,
        "/api/access/v1/pair/status",
        &serde_json::json!({ "v": 1, "proof": status_jws }),
    )
    .await;
    assert_eq!(code, 200, "status failed: {status_json}");
    let status_proof = status_json["hostProof"].as_str().expect("hostProof");
    let verified_status =
        verify_status_result(status_proof, &node_pub).expect("verify host status proof");
    assert_eq!(verified_status.status, PairStatusValue::Approved);

    PairedClient {
        client_id,
        signing_key,
        public_key,
    }
}

type AuthWsStream = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;

async fn connect_wss_authenticated(
    roots: Arc<rustls::RootCertStore>,
    port: u16,
    expected_node_pub: &PublicKeySec1,
    client: &PairedClient,
) -> Option<AuthWsStream> {
    let cfg = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect wss tcp");
    let tls = TlsConnector::from(Arc::new(cfg))
        .connect(
            ServerName::try_from("localhost").expect("server name"),
            stream,
        )
        .await
        .expect("tls connect");
    let request = ClientRequestBuilder::new(
        format!("wss://localhost:{port}{CONTROL_PATH}")
            .parse()
            .expect("uri"),
    )
    .with_sub_protocol(CONTROL_PROTOCOL)
    .with_header("Origin", format!("https://localhost:{port}"));
    let (mut ws, _) = client_async(request, tls).await.expect("ws connect");
    let pub_sec1 =
        PublicKeySec1::new(client.public_key.clone().try_into().expect("65 bytes")).expect("sec1");
    ws.send(WsMessage::Text(
        serde_json::json!({
            "v": 1,
            "type": "hello",
            "clientId": client.client_id,
            "clientPublicKey": pub_sec1,
            "clientNonce": Nonce256::new([42; 32]),
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("send hello");

    let Ok(Some(Ok(WsMessage::Text(txt)))) = timeout(Duration::from_secs(5), ws.next()).await
    else {
        return None;
    };
    let msg: serde_json::Value = serde_json::from_str(&txt).expect("parse challenge");
    if msg["type"] != "challenge" {
        return None;
    }
    let host_proof = msg["hostProof"].as_str()?;
    let proof = verify_auth_host(host_proof, expected_node_pub).ok()?;
    let signed = sign(
        JwsType::AuthClient,
        &serde_json::to_vec(&proof).expect("proof bytes"),
        &client.signing_key,
    )
    .expect("sign auth proof");
    ws.send(WsMessage::Text(
        serde_json::json!({ "v": 1, "type": "proof", "proof": signed })
            .to_string()
            .into(),
    ))
    .await
    .ok()?;
    match timeout(Duration::from_secs(5), ws.next()).await {
        Ok(Some(Ok(WsMessage::Text(resp_txt)))) => {
            let resp: serde_json::Value =
                serde_json::from_str(&resp_txt).expect("parse auth response");
            (resp["type"] == "authenticated").then_some(ws)
        }
        _ => None,
    }
}

async fn try_wss_auth(
    roots: Arc<rustls::RootCertStore>,
    port: u16,
    expected_node_pub: &PublicKeySec1,
    client: &PairedClient,
) -> bool {
    connect_wss_authenticated(roots, port, expected_node_pub, client)
        .await
        .is_some()
}

async fn send_wss_command(
    ws: &mut AuthWsStream,
    request_id: &str,
    action: &str,
    payload: serde_json::Value,
) -> serde_json::Value {
    ws.send(WsMessage::Text(
        serde_json::json!({
            "v": 1,
            "type": "command",
            "requestId": request_id,
            "action": action,
            "payload": payload,
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("send wss command");

    timeout(Duration::from_secs(10), async {
        loop {
            match ws.next().await.expect("ws next").expect("ws msg") {
                WsMessage::Text(txt) => {
                    let frame: serde_json::Value =
                        serde_json::from_str(&txt).expect("parse ws frame");
                    if frame.get("requestId").and_then(|v| v.as_str()) == Some(request_id) {
                        return frame;
                    }
                }
                WsMessage::Ping(_)
                | WsMessage::Pong(_)
                | WsMessage::Frame(_)
                | WsMessage::Binary(_) => {}
                WsMessage::Close(f) => panic!("ws closed unexpectedly during {action}: {f:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {action}"))
}

async fn read_node_public_key(db_path: &Path) -> PublicKeySec1 {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .create_if_missing(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("open db");
    let raw: Vec<u8> = sqlx::query_scalar("SELECT public_key FROM node_meta WHERE singleton = 1")
        .fetch_one(&pool)
        .await
        .expect("query public_key");
    pool.close().await;
    PublicKeySec1::new(raw.try_into().expect("65 bytes")).expect("sec1")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "PV4 L6 E2E: run after npm run build:rust"]
async fn bkr_009_real_binary_online_offline_backup_isolated_restore_and_activation_e2e() {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_acp-remote"));
    assert!(
        bin.is_file(),
        "missing acp-remote binary at {}",
        bin.display()
    );

    let area = setup_area();
    let job = ProcessJob::new();

    // 1. Start original node and pair Client A over real IPC + HTTPS
    let orig_child = spawn_daemon(&bin, &area.orig_config, &job);
    let orig_status = wait_daemon_ready(&area.orig_ipc).await;
    let orig_node_id = orig_status.node_id.clone();

    let client_a = pair_client_e2e(
        &area.orig_ipc,
        Arc::clone(&area.tls_roots),
        area.orig_port,
        [11_u8; 32],
        "E2E-Client-A",
    )
    .await;
    let orig_pub = read_node_public_key(&area.orig_data.join("node.sqlite3")).await;
    assert!(
        try_wss_auth(
            Arc::clone(&area.tls_roots),
            area.orig_port,
            &orig_pub,
            &client_a
        )
        .await,
        "paired Client A must authenticate on original node"
    );

    // Populate transcript-cache.sqlite3 with high-entropy sentinel
    let tc_store = TranscriptCacheStore::open_or_degrade(
        area.orig_data.join("transcript-cache.sqlite3"),
        TranscriptCacheConfig::default(),
        Arc::new(ManualRetentionClock::new(1_700_000_000_000)),
        Arc::new(NoProtectedSessions),
    )
    .await;
    let src_id = EntityId::from_bytes([7; 16]);
    let sess_key =
        acp_remote::domain::native::NativeSessionKey::from_config(Some(src_id), "e2e-native-sess")
            .expect("session key");
    let raw_msg = acp_remote::adapters::acp::RawMessage::parse(
        br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"e2e-native-sess","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"BKR_E2E_CACHE_SECRET_5512"}}}}"#
            .to_vec(),
    )
    .expect("raw message");
    let writer = tc_store.writer();
    assert!(writer.try_enqueue_frame(
        &sess_key,
        acp_remote::adapters::acp::Version::V2,
        1,
        raw_msg
    ));
    writer.flush().await.expect("flush tc");
    tc_store.shutdown().await.expect("shutdown tc");

    // 2a. Online backup while original node is running (IPC VACUUM INTO)
    let online_backup = area.root.join("backup-online");
    let orig_cfg_str = area.orig_config.to_string_lossy().into_owned();
    let online_out_str = online_backup.to_string_lossy().into_owned();
    let online_manifest: BackupManifest = run_cli_json(
        &bin,
        &[
            "--config",
            &orig_cfg_str,
            "backup",
            "create",
            "--output",
            &online_out_str,
            "--json",
        ],
    );
    assert_eq!(online_manifest.source_node.node_id, orig_node_id);
    assert!(
        !online_manifest
            .recovery_promise
            .restores_chat_history_or_model_context
    );

    // Stop original node, wire a controlled fake ACP peer executable + pending management facts, and take offline backup
    stop_daemon(&area.orig_ipc, orig_child).await;
    let peer_dispatch_log = area.root.join("controlled-peer-dispatch.log");
    let peer_script = area.root.join("controlled-acp-peer.cmd");
    fs::write(
        &peer_script,
        "@echo off\r\necho DISPATCHED %*>>\"%~dp0controlled-peer-dispatch.log\"\r\nexit /b 0\r\n",
    )
    .expect("write controlled fake peer script");
    let seeded_target_id = EntityId::from_bytes([9; 16]).encode();
    let seeded_input_reg_id = EntityId::from_bytes([10; 16]).encode();
    let seeded_approval_reg_id = EntityId::from_bytes([11; 16]).encode();
    let seeded_body_id = EntityId::from_bytes([12; 16]).encode();
    {
        let opts = SqliteConnectOptions::new()
            .filename(area.orig_data.join("node.sqlite3"))
            .create_if_missing(false)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .expect("open orig db");
        let ws_id = EntityId::from_bytes([8; 16]).encode();
        let harness_id = EntityId::from_bytes([31; 16]).encode();
        let profile_id = EntityId::from_bytes([32; 16]).encode();
        let cfg_rev = vec![0, 0, 0, 0, 0, 0, 0, 1];
        let req_install = EntityId::from_bytes([33; 16]).encode();
        let req_bind = EntityId::from_bytes([34; 16]).encode();
        let digest_32 = vec![0xAB_u8; 32];
        sqlx::query(
            "INSERT INTO workspaces(workspace_id, canonical_path) VALUES (?, 'D:\\\\E2E\\\\Ws')",
        )
        .bind(&ws_id)
        .execute(&pool)
        .await
        .expect("insert workspace");
        sqlx::query("INSERT INTO product_sources(source_id, name) VALUES (?, 'e2e-src')")
            .bind(src_id.encode())
            .execute(&pool)
            .await
            .expect("insert source");
        sqlx::query(
            "INSERT INTO harnesses(harness_id, name, executable, arguments_json, config_ref) VALUES (?, 'controlled-peer-harness', ?, '[]', NULL)",
        )
        .bind(&harness_id)
        .bind(peer_script.to_string_lossy().into_owned())
        .execute(&pool)
        .await
        .expect("insert harness");
        sqlx::query("INSERT INTO product_harness_sources(harness_id, source_id) VALUES (?, ?)")
            .bind(&harness_id)
            .bind(src_id.encode())
            .execute(&pool)
            .await
            .expect("insert harness source");
        sqlx::query("INSERT INTO product_targets(target_id, source_id, native_id, workspace_id) VALUES (?, ?, 'e2e-native-sess', ?)")
            .bind(&seeded_target_id)
            .bind(src_id.encode())
            .bind(&ws_id)
            .execute(&pool)
            .await
            .expect("insert target");
        let mut conn = pool.acquire().await.expect("conn");
        sqlx::query("PRAGMA defer_foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .expect("defer fk");
        let mut tx = sqlx::Connection::begin(&mut *conn).await.expect("tx");
        sqlx::query(
            "INSERT INTO node_catalog_commands(request_id, actor_id, register_auth_generation, action, state, registered_at_ms, intent_cipher, intent_digest, admission_auth_generation, result_kind, result_id, profile_id, profile_revision, result_at_ms)
             VALUES (?, ?, 1, 'harness.install', 'committed', 8000, NULL, ?, 1, 'harness', ?, ?, ?, 8001),
                    (?, ?, 1, 'target.bind', 'committed', 8002, NULL, ?, 1, 'target', ?, ?, ?, 8003)",
        )
        .bind(&req_install)
        .bind(&client_a.client_id)
        .bind(&digest_32)
        .bind(&harness_id)
        .bind(&profile_id)
        .bind(&cfg_rev)
        .bind(&req_bind)
        .bind(&client_a.client_id)
        .bind(&digest_32)
        .bind(&seeded_target_id)
        .bind(&profile_id)
        .bind(&cfg_rev)
        .execute(&mut *tx)
        .await
        .expect("insert catalog commands");
        sqlx::query(
            "INSERT INTO node_launch_profiles(profile_id, revision, harness_id, source_id, payload_format, protected_payload, payload_digest, created_by_request_id, created_at_ms)
             VALUES (?, ?, ?, ?, 1, X'01020304', ?, ?, 8001)",
        )
        .bind(&profile_id)
        .bind(&cfg_rev)
        .bind(&harness_id)
        .bind(src_id.encode())
        .bind(&digest_32)
        .bind(&req_install)
        .execute(&mut *tx)
        .await
        .expect("insert launch profile");
        sqlx::query(
            "INSERT INTO node_target_launch_selection(target_id, profile_id, profile_revision, workspace_id, launch_path, observed_canonical_path, selected_by_request_id, selected_at_ms)
             VALUES (?, ?, ?, ?, ?, 'D:\\\\E2E\\\\Ws', ?, 8003)",
        )
        .bind(&seeded_target_id)
        .bind(&profile_id)
        .bind(&cfg_rev)
        .bind(&ws_id)
        .bind(peer_script.to_string_lossy().into_owned())
        .bind(&req_bind)
        .execute(&mut *tx)
        .await
        .expect("insert launch selection");
        tx.commit().await.expect("commit profile selection");
        drop(conn);
        sqlx::query(
            "INSERT INTO node_request_registrations(request_id, intent_version, actor_id, register_auth_generation, action, target_id, item_id, expected_revision, body_digest, registered_at_ms, retired)
             VALUES (?, 1, ?, 1, 'input.submit', ?, NULL, NULL, ?, 9000, 0)",
        )
        .bind(&seeded_input_reg_id)
        .bind(&client_a.client_id)
        .bind(&seeded_target_id)
        .bind(vec![0xCD_u8; 32])
        .execute(&pool)
        .await
        .expect("insert request registration");
        pool.close().await;
    }

    let offline_backup = area.root.join("backup-offline");
    let offline_out_str = offline_backup.to_string_lossy().into_owned();
    let offline_manifest: BackupManifest = run_cli_json(
        &bin,
        &[
            "--config",
            &orig_cfg_str,
            "backup",
            "create",
            "--output",
            &offline_out_str,
            "--json",
        ],
    );
    assert_eq!(offline_manifest.source_node.node_id, orig_node_id);

    let tls_key_bytes = fs::read(area.root.join("node.key.pem")).expect("read tls key");
    for bdir in [&online_backup, &offline_backup] {
        let bdir_str = bdir.to_string_lossy().into_owned();
        let report: BackupVerificationReport =
            run_cli_json(&bin, &["backup", "verify", "--backup", &bdir_str, "--json"]);
        assert!(report.valid);
        assert_eq!(binary_scan_dir(bdir, b"BKR_E2E_CACHE_SECRET_5512"), 0);
        assert_eq!(binary_scan_dir(bdir, &tls_key_bytes), 0);
        assert!(!bdir.join("identity.key").exists());
        assert!(!bdir.join("transcript-cache.sqlite3").exists());
    }

    // 3. Isolated restore verify + unactivated daemon start rejection + SR-005 native failure
    let iso_str = area.iso_data.to_string_lossy().into_owned();
    let restore_report: RestoreVerificationReport = run_cli_json(
        &bin,
        &[
            "--config",
            &orig_cfg_str,
            "restore",
            "verify",
            "--backup",
            &offline_out_str,
            "--target-dir",
            &iso_str,
            "--json",
        ],
    );
    assert_eq!(
        restore_report.overall_status,
        RestoreOverallStatus::PlatformOnlyVerified
    );
    assert!(restore_report.activatable);
    assert!(!restore_report.restores_chat_history_or_model_context);
    assert!(!area.iso_data.join("identity.key").exists());

    // Starting unactivated restore target must fail closed with KeyMissing
    let unactivated_start = Command::new(&bin)
        .arg("--config")
        .arg(&area.iso_config)
        .arg("daemon")
        .arg("start")
        .output()
        .expect("run unactivated daemon start");
    assert!(
        !unactivated_start.status.success(),
        "unactivated restore target must refuse to start"
    );

    // SR-005 check via CLI: declared native backup with missing file fails overall
    let nat_src = area.root.join("nat-src");
    fs::create_dir_all(&nat_src).expect("mkdir");
    fs::write(nat_src.join("sess.json"), b"{\"ok\":true}").expect("write");
    let spec_path = area.root.join("nat-spec.json");
    let spec = NativeBackupSpec {
        scopes: vec![NativeScopeSpec {
            scope_id: "e2e-nat".to_owned(),
            source_kind: "codex".to_owned(),
            source_path: nat_src.display().to_string(),
            consistency_mode: "quiescent_snapshot".to_owned(),
            quiescence_attested: true,
            source_lock_dir: None,
        }],
    };
    fs::write(&spec_path, serde_json::to_vec(&spec).expect("json")).expect("write spec");
    let nat_backup = area.root.join("backup-native");
    let nat_out_str = nat_backup.to_string_lossy().into_owned();
    let spec_str = spec_path.to_string_lossy().into_owned();
    let _: BackupManifest = run_cli_json(
        &bin,
        &[
            "--config",
            &orig_cfg_str,
            "backup",
            "create",
            "--output",
            &nat_out_str,
            "--native-spec",
            &spec_str,
            "--json",
        ],
    );
    let manifest_bytes_before =
        fs::read(nat_backup.join("manifest.json")).expect("manifest before");
    fs::remove_file(nat_backup.join("native/e2e-nat/sess.json")).expect("remove native file");
    let iso_broken = area.root.join("iso-broken");
    let broken_out = Command::new(&bin)
        .args([
            "restore",
            "verify",
            "--backup",
            &nat_out_str,
            "--target-dir",
            &iso_broken.to_string_lossy(),
            "--json",
        ])
        .output()
        .expect("run broken restore verify");
    assert!(
        !broken_out.status.success(),
        "missing declared native component must fail CLI restore verify"
    );
    let manifest_bytes_after = fs::read(nat_backup.join("manifest.json")).expect("manifest after");
    assert_eq!(manifest_bytes_before, manifest_bytes_after);
    let broken_report: RestoreVerificationReport = serde_json::from_slice(
        &fs::read(iso_broken.join("restore-verification.json")).expect("broken report"),
    )
    .expect("parse broken report");
    assert_eq!(
        broken_report.platform_management,
        ComponentVerifyStatus::Verified
    );
    assert_eq!(broken_report.native, ComponentVerifyStatus::Failed);
    assert_eq!(broken_report.overall_status, RestoreOverallStatus::Failed);

    // 4. Activate isolated restore target & start new node instance
    let act_report: RestoreActivationReport = run_cli_json(
        &bin,
        &[
            "restore",
            "activate",
            "--target-dir",
            &iso_str,
            "--confirm-new-identity",
            "--json",
        ],
    );
    assert_eq!(act_report.previous_node_id, orig_node_id);
    assert_ne!(act_report.new_node_id, orig_node_id);
    assert_eq!(act_report.revoked_client_count, 1);

    let iso_child = spawn_daemon(&bin, &area.iso_config, &job);
    let iso_status = wait_daemon_ready(&area.iso_ipc).await;
    assert_eq!(iso_status.node_id, act_report.new_node_id);

    // Old Client A must be rejected on new node
    let new_pub = read_node_public_key(&area.iso_data.join("node.sqlite3")).await;
    assert!(
        !try_wss_auth(
            Arc::clone(&area.tls_roots),
            area.iso_port,
            &new_pub,
            &client_a
        )
        .await,
        "revoked legacy Client A must NOT authenticate on activated target"
    );

    // New Client B can pair, authenticate, observe zeroed SessionControlState, and legacy replays fail with 0 peer dispatches
    let client_b = pair_client_e2e(
        &area.iso_ipc,
        Arc::clone(&area.tls_roots),
        area.iso_port,
        [22_u8; 32],
        "E2E-Client-B",
    )
    .await;
    let mut ws_b = connect_wss_authenticated(
        Arc::clone(&area.tls_roots),
        area.iso_port,
        &new_pub,
        &client_b,
    )
    .await
    .expect("newly paired Client B must authenticate on activated target");

    let inspect_resp = send_wss_command(
        &mut ws_b,
        &EntityId::from_bytes([50; 16]).encode(),
        "session.control.inspect",
        serde_json::json!({ "targetId": seeded_target_id }),
    )
    .await;
    assert_eq!(inspect_resp["ok"], true, "control inspect: {inspect_resp}");
    assert!(
        inspect_resp["result"]["controllerClientId"].is_null(),
        "SessionControlState must start zeroed: {inspect_resp}"
    );

    let replay_approval = send_wss_command(
        &mut ws_b,
        &EntityId::from_bytes([51; 16]).encode(),
        "approval.decide",
        serde_json::json!({ "approvalRegistrationId": seeded_approval_reg_id }),
    )
    .await;
    assert_eq!(
        replay_approval["ok"], false,
        "legacy approval.decide must be rejected: {replay_approval}"
    );

    let replay_delete = send_wss_command(
        &mut ws_b,
        &EntityId::from_bytes([52; 16]).encode(),
        "session.delete.execute",
        serde_json::json!({
            "targetId": seeded_target_id,
            "scopeTargets": ["e2e-native-sess"],
            "scopeDigest": "legacy-scope-digest"
        }),
    )
    .await;
    assert_eq!(
        replay_delete["ok"], false,
        "legacy session.delete.execute must be rejected: {replay_delete}"
    );

    let replay_input = send_wss_command(
        &mut ws_b,
        &EntityId::from_bytes([53; 16]).encode(),
        "input.consume",
        serde_json::json!({
            "targetId": seeded_target_id,
            "registrationId": seeded_input_reg_id,
            "bodyId": seeded_body_id
        }),
    )
    .await;
    assert_eq!(
        replay_input["ok"], false,
        "retired legacy input.consume must be rejected: {replay_input}"
    );

    assert!(
        !peer_dispatch_log.exists(),
        "controlled ACP peer must receive 0 dispatches after isolated restore & activation"
    );
    drop(ws_b);

    // Verify retired tombstone persisted on activated node
    {
        let opts = SqliteConnectOptions::new()
            .filename(area.iso_data.join("node.sqlite3"))
            .read_only(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .expect("open iso db");
        let retired: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM node_retired_request_identities")
                .fetch_one(&pool)
                .await
                .expect("retired count");
        assert!(retired >= 1);
        let floor: i64 =
            sqlx::query_scalar("SELECT time_floor_ms FROM product_control WHERE singleton = 1")
                .fetch_one(&pool)
                .await
                .expect("floor");
        assert_eq!(floor, 0);
        let dev_page = ipc::device_list(&area.iso_ipc, None)
            .await
            .expect("device list on new node");
        assert!(dev_page.items.iter().any(|c| {
            c.client_id == client_a.client_id
                && c.status == acp_remote::trust::ClientStatus::Revoked
        }));
        pool.close().await;
    }
    stop_daemon(&area.iso_ipc, iso_child).await;

    // 5. Restart original node and confirm original identity + trusted Client A remain intact
    let orig_restarted_child = spawn_daemon(&bin, &area.orig_config, &job);
    let orig_restarted_status = wait_daemon_ready(&area.orig_ipc).await;
    assert_eq!(orig_restarted_status.node_id, orig_node_id);
    assert!(
        try_wss_auth(
            Arc::clone(&area.tls_roots),
            area.orig_port,
            &orig_pub,
            &client_a
        )
        .await,
        "original node restart must preserve trusted Client A"
    );
    stop_daemon(&area.orig_ipc, orig_restarted_child).await;

    // 6. Verify Job Object ActiveProcesses == 0 and record gitignored evidence
    assert_eq!(job.active_processes(), 0, "no daemon processes may remain");
    let evidence_path = repo_root().join("testing/runs/deliver-backup-recovery/bkr-009-e2e.json");
    if let Some(parent) = evidence_path.parent() {
        fs::create_dir_all(parent).expect("create runs dir");
    }
    let controlled_dispatches = usize::from(peer_dispatch_log.exists());
    assert_eq!(controlled_dispatches, 0);
    let summary = serde_json::json!({
        "case": "BKR-009",
        "origNodeId": orig_node_id,
        "newNodeId": act_report.new_node_id,
        "onlineBackupId": online_manifest.backup_id,
        "offlineBackupId": offline_manifest.backup_id,
        "controlledPeerDispatchCount": controlled_dispatches,
        "activeProcessesAfterStop": job.active_processes(),
        "status": "passed",
    });
    fs::write(
        evidence_path,
        serde_json::to_vec_pretty(&summary).expect("encode evidence"),
    )
    .expect("write evidence");

    // Ensure temp area can be removed without locked handles
    let _ = fs::remove_dir_all(&area.root);
    assert!(!area.root.exists(), "temp root must be cleanly removable");
}
