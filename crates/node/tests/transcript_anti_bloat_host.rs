//! `auriga-node` 无头宿主防膨胀底座端到端集成测试（覆盖 `DAEM-019`、`DAEM-020` 与 `SqliteControlStore` 大绑定回归）。

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::blob_read::{BlobReadOutcome, read_blob_range_from_dir};
use auriga_node::test_support::control_port::{
    ControlStore as _, PersistentIdempotencyEntry, PersistentIdempotencyLookup,
};
use auriga_node::test_support::control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_node::test_support::extract_cert_spki_der;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::sha256_hex as rg_sha256_hex;
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{
    CommandPayload, CommandResponse, DeltaMergeMode, RemoteEnableParams, RemotePeerRole,
    SessionCreateParams, SessionPromptParams, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{
    TranscriptDeltaEntry, TranscriptStore, TranscriptStoreConfig, TurnPageDirection,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bytes::Bytes;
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

use support::{InProcessProtocolClient, TempTestDir, live_os_process_ids, mock_harness_registry};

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
        if rg_sha256_hex(&spki) == self.expected_spki_hex {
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

fn new_host_config(paths: HostPaths, ns: &str) -> HeadlessHostConfig {
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(ns.to_owned());
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg.trusted_desktop_executables = Some(Vec::new());
    cfg
}

fn generate_p256_device(seed_byte: u8) -> (SigningKey, String) {
    let mut seed = [seed_byte; 32];
    seed[0] = seed_byte.wrapping_add(5).max(1);
    let secret = SecretKey::from_slice(&seed).expect("valid p256 seed");
    let spki_doc = secret.public_key().to_public_key_der().expect("spki der");
    (
        SigningKey::from(secret),
        STANDARD.encode(spki_doc.as_bytes()),
    )
}

fn sign_blob_jws(
    signing_key: &SigningKey,
    device_id: &str,
    node_id: &str,
    tls_spki_hex: &str,
    jti: &str,
) -> String {
    let now_s = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
    .unwrap_or(i64::MAX);
    let hdr =
        serde_json::to_vec(&json!({ "alg": "ES256", "typ": "auriga-device+jwt" })).expect("hdr");
    let claims = serde_json::to_vec(&json!({
        "iss": device_id,
        "aud": node_id,
        "spki": tls_spki_hex,
        "iat": now_s,
        "exp": now_s + 120,
        "jti": jti,
        "scope": "blob",
    }))
    .expect("claims");
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(hdr),
        URL_SAFE_NO_PAD.encode(claims)
    );
    let digest = Sha256::digest(signing_input.as_bytes());
    let sig: Signature = signing_key.sign_prehash(&digest).expect("sign");
    format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
}

async fn http_blob_get(
    addr: SocketAddr,
    expected_spki_hex: &str,
    path: &str,
    jws: &str,
    range: Option<&str>,
) -> (u16, http::HeaderMap, Vec<u8>) {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SpkiPinnedVerifier {
            expected_spki_hex: expected_spki_hex.to_owned(),
        }))
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(cfg));
    let tcp = TcpStream::connect(addr).await.expect("tcp connect");
    let server_name = ServerName::try_from("localhost").expect("localhost");
    let tls = connector.connect(server_name, tcp).await.expect("tls");
    let (mut sender, conn) = http1::handshake(TokioIo::new(tls)).await.expect("http1");
    tokio::spawn(async move {
        let _ = conn.await;
    });

    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(http::header::HOST, "localhost")
        .header("Authorization", format!("Bearer {jws}"))
        .header("X-Auriga-Device-Id", "blob-cli");
    if let Some(r) = range {
        builder = builder.header("Range", r);
    }
    let req = builder.body(Full::new(Bytes::new())).expect("req");
    let resp = sender.send_request(req).await.expect("send");
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes()
        .to_vec();
    (status, headers, body)
}

fn build_png_and_webp_samples(size: usize) -> (Vec<u8>, Vec<u8>) {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend((0..size).map(|i| u8::try_from(i % 251).unwrap_or(0)));
    let mut webp = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
    webp.extend((0..size).map(|i| u8::try_from((i * 3) % 251).unwrap_or(0)));
    (png, webp)
}

fn seed_transcript_media_and_tz(
    store: &TranscriptStore,
    png: &[u8],
    webp: &[u8],
    text_len: usize,
) -> (String, String, String) {
    let gen_val = TimelineGeneration::new(0x2001, 1);
    let media_text = format!(
        "png: data:image/png;base64,{} webp: data:image/webp;base64,{}",
        STANDARD.encode(png),
        STANDARD.encode(webp)
    );
    let offload_text = format!("OFFLOAD_TXT_{}", "A".repeat(text_len));

    store
        .append_delta(TranscriptDeltaEntry {
            root_session_id: "s-blob-20".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_val, NonZeroU64::MIN).expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "media".to_owned(),
                kind: TimelineItemKind::ToolCall,
                turn_index: 0,
                is_complete: true,
                text_delta: Some(media_text),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        })
        .expect("append media");
    store
        .append_delta(TranscriptDeltaEntry {
            root_session_id: "s-blob-20".to_owned(),
            stamp: TimelineEventStamp::try_new_anchor(gen_val, NonZeroU64::new(2).expect("nz"))
                .expect("stamp"),
            merge_mode: DeltaMergeMode::Append,
            delta: TimelineDelta {
                display: None,
                item_key: "tz".to_owned(),
                kind: TimelineItemKind::ToolCall,
                turn_index: 0,
                is_complete: true,
                text_delta: Some(offload_text),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        })
        .expect("append offload");
    store.flush_session_clean("s-blob-20").expect("flush");
    store
        .put_blob(
            "ab1234567890cdef",
            Some("s-blob-20"),
            "text/plain",
            b"normal-attachment-bytes",
            None,
        )
        .expect("put normal blob");

    let page = store
        .query_turns_page(
            "s-blob-20",
            gen_val,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .expect("query");
    let cm_png = page.items[0].extracted_blobs[0].blob_id.clone();
    let cm_webp = page.items[0].extracted_blobs[1].blob_id.clone();
    let tz_id = page.items[1].payload_blob_id.clone().expect("tz id");
    (cm_png, cm_webp, tz_id)
}

fn verify_direct_blob_read_from_dir(
    blobs_dir: &Path,
    cm_png: &str,
    cm_webp: &str,
    tz_id: &str,
    png: &[u8],
) {
    match read_blob_range_from_dir(blobs_dir, cm_png, None).expect("png 200") {
        BlobReadOutcome::Found {
            status,
            content_type,
            body,
            ..
        } => {
            assert_eq!(status, 200);
            assert_eq!(content_type, "image/png");
            assert_eq!(body, png);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    match read_blob_range_from_dir(blobs_dir, cm_webp, Some("bytes=0-15")).expect("webp 206") {
        BlobReadOutcome::Found {
            status,
            content_type,
            content_range,
            body,
        } => {
            assert_eq!(status, 206);
            assert_eq!(content_type, "image/webp");
            assert!(content_range.is_some());
            assert_eq!(body.len(), 16);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(matches!(
        read_blob_range_from_dir(blobs_dir, cm_png, Some("bytes=999999-")).expect("oob"),
        BlobReadOutcome::RangeNotSatisfiable { .. }
    ));
    assert_eq!(
        read_blob_range_from_dir(blobs_dir, tz_id, None).expect("tz blocked"),
        BlobReadOutcome::NotFound
    );
    assert_eq!(
        read_blob_range_from_dir(blobs_dir, &format!("../{tz_id}"), None).expect("traversal"),
        BlobReadOutcome::InvalidId
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_020_blob_endpoint_allows_cm_range_and_isolates_internal_tz() {
    let tmp = TempTestDir::new("daem020");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");

    // 1. 独立小阈值验证 read_blob_range_from_dir 放行 >64B cm-* 与拦截 tz-*
    let unit_dir = tmp.sub("unit_store");
    let unit_blobs = unit_dir.join("blobs");
    let unit_store = TranscriptStore::open(
        unit_dir.join("transcript.db"),
        &unit_blobs,
        TranscriptStoreConfig {
            inline_media_min_bytes: 64,
            inline_offload_threshold_bytes: 512,
            ..TranscriptStoreConfig::default()
        },
    )
    .expect("unit store");
    let (small_png, small_webp) = build_png_and_webp_samples(96);
    let (u_png, u_webp, u_tz) =
        seed_transcript_media_and_tz(&unit_store, &small_png, &small_webp, 800);
    verify_direct_blob_read_from_dir(&unit_blobs, &u_png, &u_webp, &u_tz, &small_png);
    unit_store.shutdown().expect("shutdown unit store");

    // 2. 真实 HeadlessHost + 远程网关 /api/access/v1/blobs/<blob_id> 端到端校验
    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("host paths");
    let host = HeadlessHost::start(new_host_config(paths, "auriga-daem020")).expect("start host");
    let (png, webp) = build_png_and_webp_samples(4200);
    let ts = host.transcript_store().expect("transcript store");
    let (cm_png, cm_webp, tz_id) = seed_transcript_media_and_tz(ts, &png, &webp, 17_500);

    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let (client_sign, client_pub) = generate_p256_device(21);
    let auriga_protocol::CommandResponse::DeviceApprove(_) = owner
        .send_command(auriga_protocol::CommandPayload::DeviceApprove(
            auriga_protocol::DeviceApproveParams {
                device_id: "blob-cli".to_owned(),
                role: RemotePeerRole::Client,
                public_key_b64: client_pub,
            },
        ))
        .await
        .expect("approve")
    else {
        panic!("expected DeviceApprove");
    };
    let auriga_protocol::CommandResponse::RemoteEnable(enable_res) = owner
        .send_command(auriga_protocol::CommandPayload::RemoteEnable(
            RemoteEnableParams {
                listen_addr: Some("127.0.0.1:0".to_owned()),
                tls_cert_pem_path: None,
                tls_key_pem_path: None,
            },
        ))
        .await
        .expect("enable gateway")
    else {
        panic!("expected RemoteEnable");
    };
    let addr: SocketAddr = enable_res
        .listen_addr
        .expect("addr")
        .parse()
        .expect("parse");
    let spki = enable_res.tls_spki_fingerprint.expect("spki");
    assert_remote_blob_endpoint_behaviors(
        addr,
        &spki,
        host.node_id(),
        &client_sign,
        &cm_png,
        &cm_webp,
        &tz_id,
        &png,
        &webp,
    )
    .await;
    host.shutdown().await;
}

#[allow(clippy::too_many_arguments)]
async fn assert_remote_blob_endpoint_behaviors(
    addr: SocketAddr,
    spki: &str,
    node_id: &str,
    client_sign: &SigningKey,
    cm_png: &str,
    cm_webp: &str,
    tz_id: &str,
    png: &[u8],
    webp: &[u8],
) {
    let jws = |n: u32| {
        sign_blob_jws(
            client_sign,
            "blob-cli",
            node_id,
            spki,
            &format!("jti-daem020-blob-{n:04}"),
        )
    };

    let (st_png, hdr_png, body_png) = http_blob_get(
        addr,
        spki,
        &format!("/api/access/v1/blobs/{cm_png}"),
        &jws(1),
        None,
    )
    .await;
    assert_eq!(st_png, 200);
    assert_eq!(
        hdr_png.get("content-type").and_then(|v| v.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(body_png, png);

    let (st_r1, hdr_r1, body_r1) = http_blob_get(
        addr,
        spki,
        &format!("/api/access/v1/blobs/{cm_png}"),
        &jws(2),
        Some("bytes=0-15"),
    )
    .await;
    assert_eq!(st_r1, 206);
    assert_eq!(body_r1, png[..16]);
    assert_eq!(
        hdr_r1.get("content-range").and_then(|v| v.to_str().ok()),
        Some(format!("bytes 0-15/{}", png.len()).as_str())
    );

    let (st_r2, _, body_r2) = http_blob_get(
        addr,
        spki,
        &format!("/api/access/v1/blobs/{cm_webp}"),
        &jws(3),
        Some("bytes=16-31"),
    )
    .await;
    assert_eq!(st_r2, 206);
    assert_eq!(body_r2, webp[16..32]);

    let (st_oob, _, _) = http_blob_get(
        addr,
        spki,
        &format!("/api/access/v1/blobs/{cm_png}"),
        &jws(4),
        Some("bytes=999999-"),
    )
    .await;
    assert_eq!(st_oob, 416);

    let (st_norm, _, body_norm) = http_blob_get(
        addr,
        spki,
        "/api/access/v1/blobs/ab1234567890cdef",
        &jws(5),
        None,
    )
    .await;
    assert_eq!(st_norm, 200);
    assert_eq!(body_norm, b"normal-attachment-bytes");

    let (st_tz, _, _) = http_blob_get(
        addr,
        spki,
        &format!("/api/access/v1/blobs/{tz_id}"),
        &jws(6),
        None,
    )
    .await;
    assert_eq!(st_tz, 404, "tz-* 内部压缩帧绝不可经外部 /blobs 暴露");

    let (st_bad, _, _) = http_blob_get(
        addr,
        spki,
        "/api/access/v1/blobs/..%2Ftz-0123456789abcdef0123456789abcdef",
        &jws(7),
        None,
    )
    .await;
    assert_eq!(st_bad, 400);
}

fn seed_host_freelist_pages(store: &TranscriptStore, gen_val: TimelineGeneration) {
    let body_12k = "H".repeat(12_000);
    for idx in 1_u64..=40 {
        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "s-daem19-seed".to_owned(),
                stamp: TimelineEventStamp::try_new_anchor(
                    gen_val,
                    NonZeroU64::new(idx).expect("nz"),
                )
                .expect("stamp"),
                merge_mode: DeltaMergeMode::Append,
                delta: TimelineDelta {
                    display: None,
                    item_key: format!("seed-{idx}"),
                    kind: TimelineItemKind::AssistantMessage,
                    turn_index: u32::try_from(idx - 1).unwrap_or(0),
                    is_complete: true,
                    text_delta: Some(body_12k.clone()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            })
            .expect("append seed");
    }
    store.flush_session_clean("s-daem19-seed").expect("flush");
    for idx in 1_u64..=40 {
        store
            .append_delta(TranscriptDeltaEntry {
                root_session_id: "s-daem19-seed".to_owned(),
                stamp: TimelineEventStamp::try_in_place_update(
                    gen_val,
                    NonZeroU64::new(100 + idx).expect("nz"),
                    NonZeroU64::new(idx).expect("nz"),
                )
                .expect("stamp"),
                merge_mode: DeltaMergeMode::Replace,
                delta: TimelineDelta {
                    display: None,
                    item_key: format!("seed-{idx}"),
                    kind: TimelineItemKind::AssistantMessage,
                    turn_index: u32::try_from(idx - 1).unwrap_or(0),
                    is_complete: true,
                    text_delta: Some("short-seed".to_owned()),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: None,
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
            })
            .expect("replace seed");
    }
    store.flush_session_clean("s-daem19-seed").expect("flush");
}

fn read_freelist_readonly(db_path: &Path) -> u64 {
    let conn =
        rusqlite::Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open readonly");
    let raw: i64 = conn
        .query_row("PRAGMA freelist_count;", [], |r| r.get(0))
        .expect("freelist");
    u64::try_from(raw).unwrap_or(0)
}

async fn create_active_mock_session(owner: &mut InProcessProtocolClient, ws: &Path) -> String {
    let CommandResponse::SessionCreate(created) = owner
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: Some("idle-maint-test".to_owned()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    let CommandResponse::SessionPrompt(_) = owner
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "hello idle maintenance".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt")
    else {
        panic!("expected SessionPrompt");
    };
    sid
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daem_019_headless_host_idle_maintenance_skips_active_runs_idle_and_cancels_on_shutdown() {
    let tmp = TempTestDir::new("daem019");
    let data_dir = tmp.sub("data");
    let log_dir = tmp.sub("logs");
    let ws = tmp.sub("ws");
    fs::create_dir_all(&data_dir).expect("data_dir");
    fs::create_dir_all(&log_dir).expect("log_dir");
    fs::create_dir_all(&ws).expect("ws");

    let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("paths");
    let lock_file = paths.lock_file.clone();
    let transcript_db = paths.transcript_db.clone();
    let wal_path = transcript_db.with_file_name("transcript.db-wal");

    let mut cfg = new_host_config(paths, "auriga-daem019");
    cfg.idle_maintenance_interval = Duration::from_millis(50);
    cfg.idle_maintenance_max_pages = 64;
    let host = HeadlessHost::start(cfg).expect("start host");

    // 1. 先创建 1 个活跃模拟 ACP 会话并使其保持 active_sessions > 0
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_active_mock_session(&mut owner, &ws).await;
    assert!(host.app().active_session_count().await > 0);

    // 在存在活跃会话期间制造 freelist 页与膨胀 WAL，等待 > 4 倍周期确认自愈必须被跳过
    let ts = host.transcript_store().expect("transcript store");
    let gen_seed = TimelineGeneration::new(0x1901, 1);
    seed_host_freelist_pages(ts, gen_seed);
    let freelist_while_active = read_freelist_readonly(&transcript_db);
    let wal_while_active = fs::metadata(&wal_path).map_or(0, |m| m.len());
    assert!(freelist_while_active >= 32);
    assert!(wal_while_active > 0);

    tokio::time::sleep(Duration::from_millis(280)).await;
    assert_eq!(
        read_freelist_readonly(&transcript_db),
        freelist_while_active,
        "活跃会话存在期间宿主不得执行存储自愈"
    );

    // 2. 卸载会话使 active_sessions == 0 并等待周期自愈自动清零 freelist 与截断 WAL
    host.app().unload_session(&sid).await;
    assert_eq!(host.app().active_session_count().await, 0);

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if read_freelist_readonly(&transcript_db) == 0
            && fs::metadata(&wal_path).map_or(0, |m| m.len()) < wal_while_active
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "空闲期未能在预期周期内自动完成 incremental_vacuum 与 wal_checkpoint"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    let check_page = ts
        .query_turns_page(
            "s-daem19-seed",
            gen_seed,
            TurnPageDirection::ForwardFromFirst,
            None,
            10,
        )
        .expect("query after idle maintenance");
    assert_eq!(check_page.items.len(), 10);
    assert_eq!(check_page.items[0].text, "short-seed");

    // 3. 五步停机立即确定性取消后台调度、释放 host.lock 且受管进程 PID 归零
    let shutdown_start = Instant::now();
    host.shutdown().await;
    assert!(
        shutdown_start.elapsed() < Duration::from_secs(5),
        "停机后台任务退出不应阻塞"
    );
    let relock = DirectoryLock::try_acquire(&lock_file, None).expect("host.lock 应已释放");
    drop(relock);

    let live_pids = live_os_process_ids().expect("live pids");
    let surviving: Vec<_> = live_pids
        .into_iter()
        .filter(|pid| host.process_registry().is_pid_managed(*pid))
        .collect();
    assert!(
        surviving.is_empty(),
        "停机后不应有受管子进程残留：{surviving:?}"
    );
}

#[test]
fn trns_018_control_store_large_bindings_regression() {
    let tmp = TempTestDir::new("ctrl-bigbind");
    let db_path = tmp.sub("control.db");
    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .expect("open control store");

    let big_outcome = auriga_node::test_support::control_port::Receipt::SessionRename(
        auriga_protocol::SessionMutationAck {
            session_id: "B".repeat(70_000),
        },
    );
    for round in 1_u64..=36 {
        store
            .record_persistent_idempotency(
                PersistentIdempotencyEntry {
                    client_id: "cli-big".to_owned(),
                    request_id: format!("req-big-{round:03}"),
                    fingerprint: format!("fp-{round:03}"),
                    receipt: big_outcome.clone(),
                    created_at_ms: 1_700_000_000_000 + i64::try_from(round).unwrap_or(0),
                },
                128,
                1_600_000_000_000,
            )
            .expect("record large idempotency payload");
    }
    store.shutdown().expect("shutdown control store");

    let reopened = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .expect("reopen control store");
    for round in 1_u64..=36 {
        let lookup = reopened
            .check_persistent_idempotency(
                "cli-big",
                &format!("req-big-{round:03}"),
                &format!("fp-{round:03}"),
                1_700_000_001_000,
                600_000,
            )
            .expect("check large idempotency payload");
        assert_eq!(
            lookup,
            PersistentIdempotencyLookup::Replay(big_outcome.clone())
        );
    }
    reopened.shutdown().expect("shutdown reopened");
}

#[tokio::test]
async fn trns_030_two_queues_and_async_feedback() {
    use auriga_node::test_support::HostSnapshotWriteAdapter;
    use auriga_node::test_support::snapshot::SnapshotWriteSink;
    use auriga_transcript_store::store::FailureStage;
    use std::sync::Arc;
    let tmp = support::TempTestDir::new("two-queues");
    let store = Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig {
                queue_capacity: 4,
                flush_window: std::time::Duration::from_millis(25),
                ..Default::default()
            },
        )
        .expect("store"),
    );
    let sink = HostSnapshotWriteAdapter::new(store.clone());
    let g = TimelineGeneration::new(31, 1);
    let submit = |root: &str, seq: u64| {
        let seq = NonZeroU64::new(seq).expect("seq");
        let stamp = if seq.get() == 1 {
            TimelineEventStamp::try_new_anchor(g, seq)
        } else {
            TimelineEventStamp::try_in_place_update(g, seq, NonZeroU64::MIN)
        }
        .expect("stamp");
        sink.try_submit(
            root,
            stamp,
            DeltaMergeMode::Append,
            TimelineDelta {
                display: None,
                item_key: "media".to_owned(),
                kind: TimelineItemKind::ToolCall,
                turn_index: 0,
                is_complete: true,
                text_delta: Some("x".into()),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
        )
    };
    let mut errors = sink.subscribe_errors().expect("feedback");
    store.set_block_writer_for_test(true);
    sink.mark_session_active("a");
    sink.mark_session_active("a");
    let first = (1..3000).find(|i| !submit("a", *i));
    let feedback = store.write_failure("a");
    store.set_block_writer_for_test(false);
    assert_eq!(first, Some(2049));
    assert_eq!(
        feedback.expect("first queue").stage,
        FailureStage::AdapterRejected
    );
    assert!(sink.wait_queue_synced(std::time::Duration::from_secs(8)));
    assert!(store.write_failure("a").expect("second queue").seq.0 < 2049);
    errors.borrow_and_update();
    store.inject_fail_next_write_for_test();
    assert!(submit("b", 1));
    assert!(submit("c", 1));
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while store.write_failure("b").is_none() || store.write_failure("c").is_none() {
            errors.changed().await.expect("feedback");
        }
    })
    .await
    .expect("before drain");
    for root in ["b", "c"] {
        let err = store.write_failure(root).expect("failure");
        assert_eq!(err.stage, FailureStage::Transaction);
        assert_eq!(err.seq, (1, 1));
    }
    assert!(store.write_failure("d").is_none());
    assert!(
        sink.drain_timeout(std::time::Duration::from_secs(3))
            .is_err()
    );
    assert!(store.shutdown().is_err());
}

// D18-RV-03：只占一个队列名额。两段各一个字节的正文实际保留 34 MiB 容量。
#[test]
fn d18_rv_03_original_budget_spans_adapter_and_store() -> Result<(), Box<dyn std::error::Error>> {
    use auriga_node::test_support::{HostSnapshotWriteAdapter, snapshot::SnapshotWriteSink};
    use auriga_transcript_store::{WriteAcceptance, store::FailureStage};

    let tmp = TempTestDir::new_private("d18-rv-03");
    let open = || {
        TranscriptStore::open(
            tmp.sub("transcript.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig::default(),
        )
    };
    let store = Arc::new(open()?);
    let sink = HostSnapshotWriteAdapter::new(store.clone());
    let g = TimelineGeneration::new(18, 3);
    let entry = |root: &str| {
        let mut e = history_entry(g, 1);
        root.clone_into(&mut e.root_session_id);
        let mut body = String::with_capacity(17 * 1024 * 1024);
        body.push('x');
        e.delta.text_delta = Some(body);
        e
    };
    let submit = |root: &str| {
        let e = entry(root);
        sink.try_submit(root, e.stamp, e.merge_mode, e.delta)
    };

    // 先由 Store 占用预算，适配器应同步拒绝第二段，不能先入队再失败。
    let held = store.reserve_delta(entry("held-store"));
    assert!(held.admitted());
    assert!(!submit("over-adapter"));
    assert!(sink.has_write_gap("over-adapter", g));
    assert_eq!(store.try_submit(held)?, WriteAcceptance::Queued);
    store.flush_session_clean("held-store")?;

    // 反向验证。先阻塞写线程上的登记，使第一段留在适配器 FIFO。
    store.set_block_writer_for_test(true);
    sink.mark_session_active("held-adapter");
    let accepted = submit("held-adapter");
    let refused = store.append_delta(entry("over-store"));
    store.set_block_writer_for_test(false);
    assert!(accepted);
    assert_eq!(refused?, WriteAcceptance::DroppedWithWriteGap);
    for (root, stage) in [
        ("over-adapter", FailureStage::AdapterRejected),
        ("over-store", FailureStage::StoreRejected),
    ] {
        let failure = store.write_failure(root).expect("budget rejection");
        assert_eq!((failure.stage, failure.seq), (stage, (1, 1)));
        assert!(!failure.accepted_failure && sink.has_write_gap(root, g));
    }
    sink.flush_session_clean("held-adapter");
    assert!(sink.wait_queue_synced(Duration::from_secs(10)));
    assert!(submit("next"));
    sink.flush_session_clean("next");
    sink.drain_timeout(Duration::from_secs(10)).expect("drain");
    drop(sink);
    store.shutdown()?;
    drop(store);

    let reopened = open()?;
    for root in [
        "held-store",
        "held-adapter",
        "next",
        "over-adapter",
        "over-store",
    ] {
        let rejected = root.starts_with("over-");
        let wm = reopened
            .recovery_snapshot(root)?
            .watermark
            .expect("watermark");
        assert_eq!((wm.generation, wm.has_write_gap), (g, rejected));
        let rows = reopened
            .query_turns_page(root, g, TurnPageDirection::ForwardFromFirst, None, 1)?
            .items;
        if rejected {
            assert!(rows.is_empty());
        } else {
            assert_eq!(wm.last_event_seq, 1);
            assert!(rows.len() == 1 && rows[0].text == "x");
        }
    }
    reopened.shutdown()?;
    Ok(())
}

#[tokio::test]
async fn trns_031_timeout_revokes_late_clean() {
    use auriga_node::test_support::HostSnapshotWriteAdapter;
    use auriga_node::test_support::snapshot::SnapshotWriteSink;
    let tmp = support::TempTestDir::new("late-clean");
    let store = std::sync::Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("store"),
    );
    let sink = HostSnapshotWriteAdapter::new(store.clone());
    store.mark_session_active("pending").expect("dirty");
    store.set_block_writer_for_test(true);
    sink.mark_session_active("pending");
    let mut feedback = sink.subscribe_errors().expect("watch");
    assert!(sink.try_flush_clean("pending", TimelineGeneration::new(22, 2), 7));
    let result = sink.drain_timeout(std::time::Duration::from_millis(50));
    store.set_block_writer_for_test(false);
    assert!(result.is_err());
    assert!(store.closes_revoked());
    tokio::time::timeout(Duration::from_secs(3), feedback.changed())
        .await
        .expect("failure timeout")
        .expect("feedback");
    assert_eq!(
        store.write_failure("pending").expect("failed close").seq,
        (7, 7)
    );
    drop(sink);
    assert!(store.shutdown().is_err());
    assert!(
        store
            .recovery_snapshot("pending")
            .expect("recovery")
            .is_dirty
    );
}

fn history_entry(g: TimelineGeneration, seq: u64) -> TranscriptDeltaEntry {
    TranscriptDeltaEntry {
        root_session_id: "r".into(),
        stamp: TimelineEventStamp::try_new_anchor(g, NonZeroU64::new(seq).expect("seq"))
            .expect("stamp"),
        merge_mode: DeltaMergeMode::Append,
        delta: TimelineDelta {
            display: None,
            item_key: seq.to_string(),
            kind: TimelineItemKind::ToolCall,
            turn_index: 0,
            is_complete: true,
            text_delta: Some("x".into()),
            subagent_session_id: (seq > 10000).then(|| "x".into()),
            delegation: None,
            approval_card: None,
            file_diff: None,
            turn_usage: None,
            prompt_status: None,
            plan_checklist: None,
            elicitation_card: None,
            diagnostic_notice: None,
            created_at_ms: None,
        },
    }
}
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "同一快照跨主子分页与并发写入的完整时序"
)]
fn tsref_003_ten_thousand_per_scope_and_bound_snapshot() {
    use auriga_node::test_support::HostSnapshotReadAdapter;
    use auriga_node::test_support::snapshot::{HistoryError, SnapshotReadSource};
    use auriga_protocol::SessionHistoryPageParams;
    use std::sync::Arc;
    let tmp = support::TempTestDir::new("fixed-view");
    let store = Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig {
                queue_capacity: 20480,
                max_batch_size: 256,
                ..Default::default()
            },
        )
        .expect("store"),
    );
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owner = Arc::new(());
    let g = TimelineGeneration::new(42, 3);
    for seq in 1..=20000 {
        assert_eq!(
            store.append_delta(history_entry(g, seq)).expect("submit"),
            auriga_transcript_store::WriteAcceptance::Queued
        );
    }
    store.flush_session_clean("r").expect("flush");
    let mut request = SessionHistoryPageParams {
        session_id: "r".into(),
        generation: Some(g),
        subagent_session_id: None,
        direction: None,
        cursor_turn: None,
        turns_per_page: None,
        recovery_after_seq: Some(0),
        target_seq: Some(20000),
        expanded_scopes: Some(vec!["x".into()]),
        continuation: None,
        recovery_id: None,
    };
    let mut keys = std::collections::HashSet::new();
    for scope in [None, Some("x")] {
        request.subagent_session_id = scope.map(str::to_owned);
        for n in 0..10 {
            let page = reader
                .bound_page(Arc::downgrade(&owner), &request)
                .expect("page");
            assert_eq!(page.boundary_seq, Some(20000));
            assert_eq!(page.items.len(), 1000);
            // NSA-004 同一轮拆成十页。主域从后往前取，子域从前往后取。
            let forward = scope.is_some();
            assert_eq!((page.first_turn, page.last_turn), (Some(0), Some(0)));
            assert_eq!(
                page.first_turn_complete,
                Some(if forward { n == 0 } else { n == 9 })
            );
            assert_eq!(
                page.last_turn_complete,
                Some(if forward { n == 9 } else { n == 0 })
            );
            assert!(page.next_cursor_turn.is_none());
            assert_eq!(page.next_continuation.is_some(), n < 9);
            let first = if scope.is_some() {
                10001 + 1000 * n
            } else {
                9001 - 1000 * n
            };
            for (i, v) in page.items.iter().enumerate() {
                assert_eq!(v.item_key, (first + i).to_string());
                assert_eq!(v.text, "x");
                assert!(keys.insert(v.item_key.clone()));
            }
            request.continuation = page.next_continuation;
            request.recovery_id = page.recovery_id;
            request.recovery_after_seq = None;
            request.target_seq = None;
            request.expanded_scopes = None;
            if n == 0 {
                let wrong = Arc::new(());
                assert!(matches!(
                    reader.bound_page(Arc::downgrade(&wrong), &request),
                    Err(HistoryError::Denied)
                ));
                let base = 20001 + 3 * u64::from(scope.is_some());
                for (idx, anchor) in if scope.is_some() {
                    [10001, 20000]
                } else {
                    [9001, 1]
                }
                .into_iter()
                .enumerate()
                {
                    let mut replaced = history_entry(g, anchor);
                    replaced.stamp = TimelineEventStamp::try_in_place_update(
                        g,
                        NonZeroU64::new(base + idx as u64).expect("seq"),
                        NonZeroU64::new(anchor).expect("anchor"),
                    )
                    .expect("stamp");
                    replaced.merge_mode = DeltaMergeMode::Replace;
                    replaced.delta.text_delta = Some("concurrent".into());
                    store.append_delta(replaced).expect("replace");
                }
                let entry = history_entry(g, base + 2);
                store.append_delta(entry).expect("append");
                store.flush_session_clean("r").expect("commit");
            }
        }
    }
    assert_eq!(keys.len(), 20000);
    for scope in [None, Some("x")] {
        let current = store
            .query_turns_page_scoped("r", g, scope, TurnPageDirection::ForwardFromFirst, None, 1)
            .expect("fresh");
        assert_eq!(
            current
                .items
                .iter()
                .filter(|i| i.text == "concurrent")
                .count(),
            2
        );
    }
    request.subagent_session_id = None;
    request.recovery_id = None;
    request.continuation = None;
    let first = reader
        .bound_page(Arc::downgrade(&owner), &request)
        .expect("split");
    request.continuation = Some(first.next_continuation.expect("continuation"));
    store
        .revert_session_turns("r", TimelineGeneration::new(42, 4), 1)
        .expect("new generation");
    assert!(matches!(
        reader.bound_page(Arc::downgrade(&owner), &request),
        Err(HistoryError::Restart)
    ));
    store.shutdown().expect("stop");
}

#[test]
fn tsref_001_detail_cross_node_stale_and_sliced() {
    for scope in [None, Some("child")] {
        long_details(scope);
    }
}
#[allow(clippy::too_many_lines)]
fn long_details(scope: Option<&str>) {
    use auriga_node::test_support::HostSnapshotReadAdapter;
    use auriga_node::test_support::snapshot::SnapshotReadSource;
    use auriga_protocol::{HistoryDetailParams, HistoryField, SessionHistoryPageParams};
    let tmp = support::TempTestDir::new("verified-detail");
    let store = std::sync::Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("store"),
    );
    let other = std::sync::Arc::new(
        TranscriptStore::open(
            tmp.sub("o.db"),
            tmp.sub("objects"),
            TranscriptStoreConfig::default(),
        )
        .expect("other"),
    );
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owner = std::sync::Arc::new(());
    let read = || std::sync::Arc::downgrade(&owner);
    let g = TimelineGeneration::new(42, 3);
    let mut initial = history_entry(g, 1);
    initial.delta.kind = TimelineItemKind::ReasoningBlock;
    initial.delta.subagent_session_id = scope.map(str::to_owned);
    let body = "🙂中
"
    .repeat(40_000);
    initial.delta.text_delta = Some(body.clone());
    store.append_delta(initial.clone()).expect("append");
    store.flush_session_clean("r").expect("commit");
    let page = reader
        .bound_page(
            read(),
            &SessionHistoryPageParams {
                session_id: "r".into(),
                generation: Some(g),
                subagent_session_id: scope.map(str::to_owned),
                direction: None,
                cursor_turn: None,
                turns_per_page: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                continuation: None,
                recovery_id: None,
            },
        )
        .expect("page");
    let field = &page.items[0].details.as_ref().expect("reference")[0];
    let mut request = HistoryDetailParams {
        session_id: "r".into(),
        generation: g,
        subagent_session_id: scope.map(str::to_owned),
        item_key: "1".into(),
        field: HistoryField::Reasoning,
        revision: field.revision.clone(),
        offset: 0,
    };
    assert!(
        HostSnapshotReadAdapter::new(other)
            .detail(read(), &request)
            .is_err()
    );
    let mut body = body;
    initial.stamp = TimelineEventStamp::try_in_place_update(
        g,
        NonZeroU64::new(2).expect("seq"),
        NonZeroU64::MIN,
    )
    .expect("stamp");
    initial.delta.text_delta = Some("追加".into());
    body.push_str("追加");
    store.append_delta(initial.clone()).expect("append");
    store.flush_session_clean("r").expect("flush");
    assert!(reader.detail(read(), &request).is_err());
    request.revision = "1-2-0".into();
    let mut bytes = vec![];
    loop {
        let response = reader.detail(read(), &request).expect("detail");
        let part = STANDARD.decode(response.data_base64).expect("bytes");
        assert!(part.len() <= 65536);
        bytes.extend_from_slice(&part);
        let Some(offset) = response.next_offset else {
            break;
        };
        assert_eq!(offset, bytes.len() as u64);
        request.offset = offset;
    }
    assert_eq!(bytes, body.as_bytes());
    initial.stamp = TimelineEventStamp::try_in_place_update(
        g,
        NonZeroU64::new(3).expect("seq"),
        NonZeroU64::MIN,
    )
    .expect("stamp");
    initial.merge_mode = DeltaMergeMode::Replace;
    initial.delta.text_delta = Some("new".into());
    store.append_delta(initial).expect("replace");
    store.flush_session_clean("r").expect("commit");
    assert!(reader.detail(read(), &request).is_err());
}

#[test]
fn trns_033_sealed_and_duplicate_execution() {
    use auriga_node::test_support::HostSnapshotWriteAdapter;
    use auriga_node::test_support::snapshot::SnapshotWriteSink;
    let tmp = support::TempTestDir::new("sealed-run");
    let store = std::sync::Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("store"),
    );
    let sink = HostSnapshotWriteAdapter::new(store.clone());
    let g = TimelineGeneration::new(31, 1);
    let submit = |run: &str, seq: u64| {
        let entry = history_entry(g, seq);
        sink.submit_execution("r", Some(run), entry.stamp, entry.merge_mode, entry.delta)
    };
    sink.admit_execution("r", g, 0, "a").expect("admission");
    assert!(submit("a", 1));
    assert!(!submit("a", 1));
    sink.begin_change("r", Some((g, 1))).expect("seal");
    assert!(!submit("a", 2));
    sink.abort_revert("r").expect("abort");
    sink.admit_execution("r", g, 1, "b").expect("admission");
    assert!(!submit("a", 2));
    assert!(submit("b", 2));
    sink.begin_change("r", None).expect("delete");
    assert!(!submit("b", 3));
    sink.delete_session_hard("r").expect("delete");
    assert!(
        store
            .recovery_snapshot("r")
            .expect("snapshot")
            .watermark
            .is_none()
    );
}

#[cfg(feature = "transcript-performance")]
#[path = "transcript_anti_bloat_host/profile.rs"]
mod profile;

#[cfg(feature = "transcript-performance")]
#[test]
#[ignore = "TRNS-038 独占进程 Release 压测。可选已脱敏文本，禁止指向真实库"]
fn trns_038_profile() {
    profile::run();
}

#[test]
fn tsref_002_active_views_reject_mismatches_and_release_completed_slots() {
    use auriga_node::test_support::HostSnapshotReadAdapter;
    use auriga_node::test_support::snapshot::{HistoryError, SnapshotReadSource};
    use auriga_protocol::{SessionHistoryPageParams, TurnPageDirectionWire};
    let tmp = TempTestDir::new("view-slots");
    let store = Arc::new(
        TranscriptStore::open(
            tmp.sub("t.db"),
            tmp.sub("blobs"),
            TranscriptStoreConfig::default(),
        )
        .expect("store"),
    );
    let g = TimelineGeneration::new(44, 1);
    store.append_delta(history_entry(g, 1)).expect("append");
    store.flush_session_clean("r").expect("commit");
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owners: Vec<_> = (0..17).map(|_| Arc::new(())).collect();
    let start = |i: usize| {
        let mut req = SessionHistoryPageParams {
            session_id: "r".into(),
            generation: Some(g),
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
            recovery_after_seq: Some(0),
            target_seq: Some(1),
            expanded_scopes: Some(vec!["empty".into()]),
            continuation: None,
            recovery_id: None,
        };
        let head = reader
            .bound_page(Arc::downgrade(&owners[i]), &req)
            .expect("first");
        req.recovery_id = head.recovery_id;
        req.recovery_after_seq = None;
        req.target_seq = None;
        req.expanded_scopes = None;
        req.subagent_session_id = Some("empty".into());
        req
    };
    let fetch = |i: usize, req: &SessionHistoryPageParams| {
        reader.bound_page(Arc::downgrade(&owners[i]), req)
    };
    let a = start(0);
    let b = start(0);
    let mut wrong = a.clone();
    wrong.session_id = "other-root".into();
    assert!(matches!(fetch(0, &wrong), Err(HistoryError::Invalid)));
    wrong = a.clone();
    wrong.direction = Some(TurnPageDirectionWire::BackwardFromLatest);
    assert!(matches!(fetch(0, &wrong), Err(HistoryError::Invalid)));
    assert!(matches!(fetch(1, &a), Err(HistoryError::Denied)));
    assert!(fetch(0, &b).expect("child").items.is_empty());
    let c = start(0);
    assert!(fetch(0, &a).is_ok(), "已结束组不得驱逐更早的活跃组");
    assert!(fetch(0, &c).is_ok());
    let a = start(0);
    let b = start(0);
    let c = start(0);
    assert!(matches!(fetch(0, &a), Err(HistoryError::Restart)));
    assert!(fetch(0, &b).is_ok());
    assert!(fetch(0, &c).is_ok());
    let requests: Vec<_> = (0..17).map(start).collect();
    assert!(matches!(fetch(0, &requests[0]), Err(HistoryError::Restart)));
    for (i, request) in requests.iter().enumerate().skip(1) {
        assert!(fetch(i, request).is_ok());
    }
    store.shutdown().expect("shutdown");
}

#[path = "transcript_anti_bloat_host/recovery.rs"]
mod recovery;

#[path = "transcript_anti_bloat_host/barriers.rs"]
mod barriers;

#[path = "transcript_anti_bloat_host/failure_matrix.rs"]
mod failure_matrix;
