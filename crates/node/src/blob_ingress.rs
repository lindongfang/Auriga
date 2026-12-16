//! 经 `TrustGate` 与 `ControlPlaneApp` 鉴权的本机临时附件上行旁路（`LocalBlobIngressEndpoint`）。
//!
//! - 端点标签严格为 `"b-{hash:016x}"`（总长 `18 <= 24` 字符，防截断碰撞）；
//! - 服务端受理连接时经 `LocalOwnerListener` 拒绝受管进程树并查出对端物理可执行文件路径，
//!   随后强制调用 `TrustGate::admit_local` 签发 [`ConnectionGrant`] 并提取 [`SessionWriteToken`]；
//! - 彻底忽略客户端元数据中的任何自报 `ownerClientId`，租约归属恒由权威 `grant.client_id()` 确定；
//! - 对长度头（`<= 4096 B`）、附件大小（`<= 16 MiB`）与读写超（`5 s`）实施内存分配前硬守卫。

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::app::ControlPlaneApp;
use crate::domain::trust::{LocalPeerEvidence, OsUserId};

use auriga_platform::PlatformError;
use auriga_platform::ipc::{
    LocalOwnerEndpoint, LocalOwnerListener, LocalOwnerStream, LocalPeerIdentity,
    resolve_peer_executable_path,
};
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;
use auriga_protocol::{AccessScope, ClientKind, HelloFrame};
use auriga_transcript_store::validate_blob_id;

use tokio::runtime::Handle;
use tracing::warn;

pub use auriga_platform::ipc::read_exact_with_timeout;
pub use auriga_protocol::sideband::{DEFAULT_INGRESS_IO_TIMEOUT, MAX_INGRESS_METADATA_BYTES};
/// 为宿主数据目录派生确定性的本机 `Blob` 上行旁路短路径端点（`"b-{hash:016x}"`）。
///
/// # Errors
///
/// 数据目录为空或路径超限时返回 [`PlatformError`]。
pub fn blob_ingress_endpoint_for_data_dir(
    data_dir: &Path,
) -> Result<LocalOwnerEndpoint, PlatformError> {
    let hash = LocalOwnerEndpoint::data_dir_hash(data_dir)?;
    LocalOwnerEndpoint::from_tag(&format!("b-{hash:016x}"))
}

use auriga_protocol::sideband::{BlobIngressRequestMeta, BlobIngressResponse};

/// 在已核验的旁路连接上处理单次 `Blob` 暂存请求。
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_blob_ingress_accept_thread(
    endpoint: &LocalOwnerEndpoint,
    process_registry: &Arc<ManagedProcessRegistry>,
    app: &Arc<ControlPlaneApp>,
    stop_flag: &Arc<AtomicBool>,
    conn_threads: &Arc<Mutex<Vec<JoinHandle<()>>>>,
    rt_handle: Handle,
) -> Result<JoinHandle<()>, String> {
    let listener = LocalOwnerListener::bind(endpoint.clone(), Arc::clone(process_registry))
        .map_err(|err| format!("绑定 LocalBlobIngressEndpoint 失败：{err}"))?;
    let app = Arc::clone(app);
    let stop_flag = Arc::clone(stop_flag);
    let conn_threads = Arc::clone(conn_threads);
    std::thread::Builder::new()
        .name("auriga-blob-ingress-accept".to_owned())
        .spawn(move || {
            run_blob_ingress_accept_loop(listener, &app, &stop_flag, &conn_threads, &rt_handle);
        })
        .map_err(|err| format!("启动 Blob 旁路监听线程失败：{err}"))
}

fn run_blob_ingress_accept_loop(
    mut listener: LocalOwnerListener,
    app: &Arc<ControlPlaneApp>,
    stop_flag: &Arc<AtomicBool>,
    conn_threads: &Arc<Mutex<Vec<JoinHandle<()>>>>,
    rt_handle: &Handle,
) {
    while !stop_flag.load(Ordering::Acquire) {
        match listener.accept_interruptible(stop_flag) {
            Ok(Some((stream, peer))) => {
                let app = Arc::clone(app);
                let rt = rt_handle.clone();
                let stop = Arc::clone(stop_flag);
                if let Ok(handle) = std::thread::Builder::new()
                    .name("auriga-blob-ingress-conn".to_owned())
                    .spawn(move || {
                        handle_blob_ingress_connection(
                            stream,
                            peer,
                            &app,
                            &stop,
                            &rt,
                            |stream, flag, resp| {
                                let _ = write_ingress_response(stream, flag, resp);
                            },
                        );
                    })
                    && let Ok(mut guard) = conn_threads.lock()
                {
                    guard.retain(|h| !h.is_finished());
                    guard.push(handle);
                }
            }
            Ok(None) => break,
            Err(err) => {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                match err {
                    PlatformError::PeerRejected { .. } => {
                        warn!("拒绝非法或受管进程树连接 Blob 上行旁路：{err}");
                    }
                    other => {
                        warn!("Blob 上行旁路受理异常（保持监听）：{other}");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        }
    }
}

enum Request {
    Upload(BlobIngressRequestMeta),
    Read(auriga_protocol::sideband::BlobRangeQuery),
}
fn read_validated_ingress_meta(
    stream: &mut LocalOwnerStream,
    stop_flag: &AtomicBool,
) -> Option<Request> {
    let mut len_buf = [0_u8; 4];
    read_exact_with_timeout(stream, &mut len_buf, DEFAULT_INGRESS_IO_TIMEOUT, stop_flag).ok()?;
    let meta_len = usize::try_from(u32::from_be_bytes(len_buf)).unwrap_or(usize::MAX);
    if meta_len == 0 || meta_len > MAX_INGRESS_METADATA_BYTES {
        let _ = write_ingress_response(
            stream,
            stop_flag,
            &BlobIngressResponse {
                ok: false,
                error: Some("元数据长度越界".to_owned()),
                blob: None,
            },
        );
        return None;
    }

    let mut meta_bytes = vec![0_u8; meta_len];
    read_exact_with_timeout(
        stream,
        &mut meta_bytes,
        DEFAULT_INGRESS_IO_TIMEOUT,
        stop_flag,
    )
    .ok()?;
    if let Ok(query) =
        serde_json::from_slice::<auriga_protocol::sideband::BlobRangeQuery>(&meta_bytes)
    {
        return Some(Request::Read(query));
    }
    let Ok(meta) = serde_json::from_slice::<BlobIngressRequestMeta>(&meta_bytes) else {
        let _ = write_ingress_response(
            stream,
            stop_flag,
            &BlobIngressResponse {
                ok: false,
                error: Some("旁路元数据 JSON 非法".to_owned()),
                blob: None,
            },
        );
        return None;
    };

    if validate_blob_id(&meta.blob_id).is_err() || meta.media_type.trim().is_empty() {
        let _ = write_ingress_response(
            stream,
            stop_flag,
            &BlobIngressResponse {
                ok: false,
                error: Some("blobId 或 mediaType 非法".to_owned()),
                blob: None,
            },
        );
        return None;
    }
    if meta.byte_len > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
        let _ = write_ingress_response(
            stream,
            stop_flag,
            &BlobIngressResponse {
                ok: false,
                error: Some("临时附件超过 16 MiB 上限".to_owned()),
                blob: None,
            },
        );
        return None;
    }
    Some(Request::Upload(meta))
}

fn handle_blob_ingress_connection(
    mut stream: LocalOwnerStream,
    peer: LocalPeerIdentity,
    app: &Arc<ControlPlaneApp>,
    stop_flag: &AtomicBool,
    rt_handle: &Handle,
    reply: impl FnOnce(&mut LocalOwnerStream, &AtomicBool, &BlobIngressResponse),
) {
    if stop_flag.load(Ordering::Acquire) {
        return;
    }
    // 第一步：强制通过 TrustGate 核验对端是否具备 LocalOwner 与 SessionWriteToken；
    // 未通过核验或无写令牌时在读取任意载荷前立即断开！
    let Some(peer_uid) = OsUserId::new(peer.os_user_id) else {
        return;
    };
    let evidence = match resolve_peer_executable_path(peer.pid) {
        Ok(peer_executable) => LocalPeerEvidence::VerifiedDesktopPeer {
            user: peer_uid,
            peer_executable,
        },
        Err(_) => LocalPeerEvidence::OsPeerCredential(peer_uid),
    };
    let Ok(grant) = app
        .trust()
        .admit_local(&HelloFrame::current(ClientKind::LocalWorkbench), &evidence)
    else {
        return;
    };
    if grant.access_scope() != AccessScope::LocalOwner {
        return;
    }
    let Some(write_token) = grant.write_token() else {
        return;
    };

    let owner = app.lease_owner(&grant);
    // 第二步：带超时校验并解析请求元数据及大小上限（先校验再分配）。
    let meta = match read_validated_ingress_meta(&mut stream, stop_flag) {
        Some(Request::Upload(meta)) => meta,
        Some(Request::Read(query)) => {
            use auriga_protocol::sideband::{BlobRangeHeader, BlobReadOutcome};
            if query.hello.client_kind != ClientKind::LocalWorkbench {
                return;
            }
            let Ok(read_grant) = app.trust().admit_local(&query.hello, &evidence) else {
                return;
            };
            let Ok(outcome) =
                rt_handle.block_on(app.read_blob_range(&read_grant, query.blob_id, query.range))
            else {
                return;
            };
            let byte_len = match &outcome {
                BlobReadOutcome::Found { body, .. } => body.len(),
                _ => 0,
            };
            let response = BlobRangeHeader { outcome, byte_len };
            let _ = write_range_response(
                &mut stream,
                &response,
                stop_flag,
                DEFAULT_INGRESS_IO_TIMEOUT,
            );
            return;
        }
        None => return,
    };

    #[cfg(feature = "test-support")]
    app.notify_local_blob_body();
    let mut body = vec![0_u8; meta.byte_len];
    if read_exact_with_timeout(
        &mut stream,
        &mut body,
        DEFAULT_INGRESS_IO_TIMEOUT,
        stop_flag,
    )
    .is_err()
        || stop_flag.load(Ordering::Acquire)
    {
        return;
    }

    let ttl_ms = blob_ttl_ms(meta.ttl_seconds);
    let expires_at_ms = current_unix_ms().saturating_add(ttl_ms);
    let staged = rt_handle.block_on(app.stage_ephemeral_blob(
        owner,
        write_token,
        meta.blob_id,
        meta.media_type,
        body,
        expires_at_ms,
    ));

    let resp = match staged {
        Ok(info) => BlobIngressResponse {
            ok: true,
            error: None,
            blob: Some(info),
        },
        Err(cat) => BlobIngressResponse {
            ok: false,
            error: Some(format!("暂存临时附件被拒绝: {cat:?}")),
            blob: None,
        },
    };
    reply(&mut stream, stop_flag, &resp);
}

fn write_range_response(
    stream: &mut LocalOwnerStream,
    response: &auriga_protocol::sideband::BlobRangeHeader,
    stop: &AtomicBool,
    timeout: Duration,
) -> io::Result<()> {
    let end = std::time::Instant::now() + timeout;
    let header = auriga_protocol::encode_frame_bytes(response).map_err(io::Error::other)?;
    stream.write_until(&header, end, stop)?;
    if let auriga_protocol::sideband::BlobReadOutcome::Found { body, .. } = &response.outcome {
        stream.write_until(body, end, stop)?;
    }
    Ok(())
}

fn write_ingress_response(
    stream: &mut LocalOwnerStream,
    stop_flag: &AtomicBool,
    resp: &BlobIngressResponse,
) -> io::Result<()> {
    let json = serde_json::to_vec(&resp).map_err(io::Error::other)?;
    let len = u32::try_from(json.len()).map_err(io::Error::other)?;
    let end = std::time::Instant::now() + DEFAULT_INGRESS_IO_TIMEOUT;
    stream.write_until(&len.to_be_bytes(), end, stop_flag)?;
    stream.write_until(&json, end, stop_flag)
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

fn blob_ttl_ms(seconds: i64) -> i64 {
    seconds.clamp(1, 3600) * 1000
}

#[test]
fn blob_ingress_clamps_explicit_ttl() {
    assert_eq!(
        [0, 60, 600, 3601].map(blob_ttl_ms),
        [1_000, 60_000, 600_000, 3_600_000]
    );
}

#[cfg(all(test, feature = "test-support"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn committed_upload_survives_failed_reply_until_expiry() {
    use super::{HeadlessHost, HeadlessHostConfig, host_paths::HostPaths};
    use std::io::Write as _;
    let root = std::env::temp_dir().join(format!(
        "auriga-upload-{}-{}",
        std::process::id(),
        current_unix_ms()
    ));
    let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).expect("paths");
    let id = "reply-0000000001";
    let file = auriga_transcript_store::blob_file_path(&paths.blobs_dir, id).expect("path");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("config");
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().expect("exe")]);
    cfg.keyvault_prefer_hardware = false;
    let host = HeadlessHost::start(cfg).expect("start");
    let app = Arc::clone(host.app());
    let endpoint = blob_ingress_endpoint_for_data_dir(&root).expect("endpoint");
    let mut listener =
        LocalOwnerListener::bind(endpoint.clone(), Arc::clone(host.process_registry()))
            .expect("listen");
    let rt = Handle::current();
    let worker = std::thread::spawn(move || {
        let (stream, peer) = listener.accept().expect("accept");
        let stop = AtomicBool::new(false);
        let mut failed = false;
        handle_blob_ingress_connection(stream, peer, &app, &stop, &rt, |stream, flag, resp| {
            assert!(resp.ok);
            flag.store(true, Ordering::Release);
            failed = write_ingress_response(stream, flag, resp).is_err();
        });
        assert!(failed, "reply must fail after staging");
    });
    let mut client = LocalOwnerStream::connect(&endpoint).expect("connect");
    let meta = serde_json::to_vec(
        &serde_json::json!({"blobId":id,"mediaType":"application/octet-stream","byteLen":4}),
    )
    .expect("meta");
    client
        .write_all(&u32::try_from(meta.len()).expect("len").to_be_bytes())
        .expect("length");
    client.write_all(&meta).expect("body header");
    client.write_all(b"done").expect("body");
    worker.join().expect("worker");
    let store = host.transcript_store().expect("store");
    let now = current_unix_ms();
    store
        .purge_expired_ephemeral_blobs(now + 500_000)
        .expect("before");
    assert_eq!(std::fs::read(&file).expect("retained"), b"done");
    store
        .purge_expired_ephemeral_blobs(now + 610_000)
        .expect("after");
    assert!(!file.exists());
    drop(client);
    host.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn blob_range_stalled_reader_obeys_deadline_and_shutdown() -> Result<(), Box<dyn std::error::Error>>
{
    use auriga_protocol::sideband::{BlobRangeHeader, BlobReadOutcome, MAX_BLOB_RESPONSE_BYTES};
    for cancel in [false, true] {
        let endpoint =
            LocalOwnerEndpoint::from_tag(&format!("br-{}-{cancel}", std::process::id()))?;
        let mut listener =
            LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new())?;
        let client = std::thread::spawn(move || LocalOwnerStream::connect(&endpoint));
        let (mut server, _) = listener.accept()?;
        let reader = client.join().map_err(|_| "client panicked")??;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let (tx, rx) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            let response = BlobRangeHeader {
                outcome: BlobReadOutcome::Found {
                    status: 200,
                    content_type: "application/octet-stream".into(),
                    content_range: None,
                    body: vec![1; MAX_BLOB_RESPONSE_BYTES],
                },
                byte_len: MAX_BLOB_RESPONSE_BYTES,
            };
            let timeout = if cancel {
                Duration::from_secs(5)
            } else {
                Duration::from_millis(200)
            };
            let result = write_range_response(&mut server, &response, &flag, timeout);
            let _ = tx.send(result.err().map(|e| e.kind()));
        });
        if cancel {
            assert!(matches!(
                rx.recv_timeout(Duration::from_millis(80)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ));
            stop.store(true, Ordering::Release);
        }
        let result = rx.recv_timeout(Duration::from_secs(3));
        drop(reader);
        writer.join().map_err(|_| "writer panicked")?;
        assert_eq!(
            result?,
            Some(if cancel {
                io::ErrorKind::Interrupted
            } else {
                io::ErrorKind::TimedOut
            })
        );
    }
    Ok(())
}
