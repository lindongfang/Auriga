//! 经 `TrustGate` 与 `ControlPlaneApp` 鉴权的本机临时附件上行旁路（`LocalBlobIngressEndpoint`）。
//!
//! - 端点标签严格为 `"b-{hash:016x}"`（总长 `18 <= 24` 字符，防截断碰撞）；
//! - 服务端受理连接时经 `LocalOwnerListener` 拒绝受管进程树并查出对端物理可执行文件路径，
//!   随后强制调用 `TrustGate::admit_local` 签发 [`ConnectionGrant`] 并提取 [`SessionWriteToken`]；
//! - 彻底忽略客户端元数据中的任何自报 `ownerClientId`，租约归属恒由权威 `grant.client_id()` 确定；
//! - 对长度头（`<= 4096 B`）、附件大小（`<= 16 MiB`）与读写超（`5 s`）实施内存分配前硬守卫。

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use auriga_control_plane::app::ControlPlaneApp;
use auriga_control_plane::domain::trust::{LocalPeerEvidence, OsUserId};
use auriga_control_plane::ports::blob::StagedBlobInfo;
use auriga_platform::PlatformError;
use auriga_platform::ipc::{
    LocalOwnerEndpoint, LocalOwnerListener, LocalOwnerStream, LocalPeerIdentity,
    resolve_peer_executable_path,
};
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{AccessScope, ClientKind, HelloFrame};
use auriga_transcript_store::{DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, validate_blob_id};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tracing::warn;

/// 旁路 JSON 元数据头部最大允许字节数（先校验再分配）。
pub const MAX_INGRESS_METADATA_BYTES: usize = 4096;

/// 旁路单次连接读超时（防慢速半开连接占用资源）。
pub const DEFAULT_INGRESS_IO_TIMEOUT: Duration = Duration::from_secs(5);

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

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BlobIngressRequestMeta {
    blob_id: String,
    media_type: String,
    byte_len: usize,
    #[serde(default = "default_ttl_seconds")]
    ttl_seconds: i64,
    // 保留显式反序列化字段以便日志与测试验证，但服务端永远忽略该自报值。
    #[serde(default)]
    #[allow(dead_code)]
    owner_client_id: Option<String>,
}

const fn default_ttl_seconds() -> i64 {
    600
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BlobIngressResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blob: Option<StagedBlobPayload>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StagedBlobPayload {
    blob_id: String,
    owner_client_id: String,
    media_type: String,
    byte_len: u64,
    sha256_hex: String,
    is_ephemeral: bool,
    expires_at_ms: Option<i64>,
    root_session_id: Option<String>,
}

impl From<StagedBlobInfo> for StagedBlobPayload {
    fn from(info: StagedBlobInfo) -> Self {
        Self {
            blob_id: info.blob_id,
            owner_client_id: info.owner_client_id,
            media_type: info.media_type,
            byte_len: info.byte_len,
            sha256_hex: info.sha256_hex,
            is_ephemeral: info.is_ephemeral,
            expires_at_ms: info.expires_at_ms,
            root_session_id: info.root_session_id,
        }
    }
}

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
                    .spawn(move || handle_blob_ingress_connection(stream, peer, &app, &stop, &rt))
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

fn read_validated_ingress_meta(
    stream: &mut LocalOwnerStream,
    stop_flag: &AtomicBool,
) -> Option<BlobIngressRequestMeta> {
    let mut len_buf = [0_u8; 4];
    read_exact_with_timeout(stream, &mut len_buf, DEFAULT_INGRESS_IO_TIMEOUT, stop_flag).ok()?;
    let meta_len = usize::try_from(u32::from_be_bytes(len_buf)).unwrap_or(usize::MAX);
    if meta_len == 0 || meta_len > MAX_INGRESS_METADATA_BYTES {
        let _ = write_ingress_response(
            stream,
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
    let Ok(meta) = serde_json::from_slice::<BlobIngressRequestMeta>(&meta_bytes) else {
        let _ = write_ingress_response(
            stream,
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
            &BlobIngressResponse {
                ok: false,
                error: Some("临时附件超过 16 MiB 上限".to_owned()),
                blob: None,
            },
        );
        return None;
    }
    Some(meta)
}

fn handle_blob_ingress_connection(
    mut stream: LocalOwnerStream,
    peer: LocalPeerIdentity,
    app: &Arc<ControlPlaneApp>,
    stop_flag: &AtomicBool,
    rt_handle: &Handle,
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

    // 第二步：带超时校验并解析请求元数据及大小上限（先校验再分配）。
    let Some(meta) = read_validated_ingress_meta(&mut stream, stop_flag) else {
        return;
    };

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

    let ttl_ms = meta.ttl_seconds.clamp(1, 3600).saturating_mul(1000);
    let expires_at_ms = current_unix_ms().saturating_add(ttl_ms);
    let staged = rt_handle.block_on(app.stage_ephemeral_blob(
        &grant,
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
            blob: Some(info.into()),
        },
        Err(cat) => BlobIngressResponse {
            ok: false,
            error: Some(format!("暂存临时附件被拒绝: {cat:?}")),
            blob: None,
        },
    };
    let _ = write_ingress_response(&mut stream, &resp);
}

/// 通过本机 `LocalBlobIngressEndpoint` 上行暂存临时 `Blob`（超过控制帧 `256 KiB` 上限的附件走此旁路）。
///
/// # Errors
///
/// 连接失败、通道拒绝、协议编解码失败或服务端拒绝暂存时返回错误。
pub fn upload_ephemeral_blob_via_ingress(
    endpoint: &LocalOwnerEndpoint,
    blob_id: &str,
    media_type: &str,
    bytes: &[u8],
    ttl_seconds: i64,
    timeout: Duration,
) -> Result<StagedBlobInfo, String> {
    if bytes.len() > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
        return Err("临时附件超过 16 MiB 上限".to_owned());
    }
    let mut stream =
        LocalOwnerStream::connect(endpoint).map_err(|err| format!("连接 Blob 旁路失败：{err}"))?;
    let meta = BlobIngressRequestMeta {
        blob_id: blob_id.to_owned(),
        media_type: media_type.to_owned(),
        byte_len: bytes.len(),
        ttl_seconds,
        owner_client_id: None,
    };
    let meta_json =
        serde_json::to_vec(&meta).map_err(|err| format!("编码旁路元数据失败：{err}"))?;
    let meta_len =
        u32::try_from(meta_json.len()).map_err(|_| "旁路元数据长度超出 u32 范围".to_owned())?;
    stream
        .write_all(&meta_len.to_be_bytes())
        .map_err(|err| format!("发送元数据长度失败：{err}"))?;
    stream
        .write_all(&meta_json)
        .map_err(|err| format!("发送元数据失败：{err}"))?;
    stream
        .write_all(bytes)
        .map_err(|err| format!("发送附件正文失败：{err}"))?;
    stream
        .flush()
        .map_err(|err| format!("刷新旁路流失败：{err}"))?;

    let mut hdr = [0_u8; 4];
    let never_stop = AtomicBool::new(false);
    read_exact_with_timeout(&mut stream, &mut hdr, timeout, &never_stop)
        .map_err(|err| format!("读取旁路响应头失败：{err}"))?;
    let resp_len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    if resp_len == 0 || resp_len > 64 * 1024 {
        return Err(format!("旁路响应长度非法：{resp_len}"));
    }
    let mut resp_buf = vec![0_u8; resp_len];
    read_exact_with_timeout(&mut stream, &mut resp_buf, timeout, &never_stop)
        .map_err(|err| format!("读取旁路响应体失败：{err}"))?;
    let resp: BlobIngressResponse = serde_json::from_slice(&resp_buf)
        .map_err(|err| format!("解析旁路响应 JSON 失败：{err}"))?;
    if !resp.ok {
        return Err(resp.error.unwrap_or_else(|| "旁路拒绝暂存".to_owned()));
    }
    let payload = resp
        .blob
        .ok_or_else(|| "旁路响应缺少 blob 元数据".to_owned())?;
    Ok(StagedBlobInfo {
        blob_id: payload.blob_id,
        owner_client_id: payload.owner_client_id,
        media_type: payload.media_type,
        byte_len: payload.byte_len,
        sha256_hex: payload.sha256_hex,
        is_ephemeral: payload.is_ephemeral,
        expires_at_ms: payload.expires_at_ms,
        root_session_id: payload.root_session_id,
    })
}

fn write_ingress_response(
    stream: &mut LocalOwnerStream,
    resp: &BlobIngressResponse,
) -> io::Result<()> {
    let json = serde_json::to_vec(&resp).map_err(io::Error::other)?;
    let len = u32::try_from(json.len()).map_err(io::Error::other)?;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(&json)?;
    stream.flush()
}

fn read_exact_with_timeout(
    stream: &mut LocalOwnerStream,
    mut buf: &mut [u8],
    timeout: Duration,
    stop_flag: &AtomicBool,
) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    while !buf.is_empty() {
        if stop_flag.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "宿主停机取消旁路读取",
            ));
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "旁路读取超时"));
        }
        match stream.read_with_timeout(buf, rem.min(Duration::from_millis(50)))? {
            Some(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "对端提前断开连接",
                ));
            }
            Some(n) => {
                buf = &mut buf[n..];
            }
            None => {}
        }
    }
    Ok(())
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}
