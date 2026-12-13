//! 本机附件上传旁路。
use auriga_platform::{
    PlatformError,
    ipc::{LocalOwnerEndpoint, LocalOwnerStream},
};
use auriga_protocol::sideband::{
    BlobIngressRequestMeta, BlobIngressResponse, DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, StagedBlobInfo,
};

pub use auriga_platform::ipc::read_exact_with_timeout;
pub use auriga_protocol::sideband::{DEFAULT_INGRESS_IO_TIMEOUT, MAX_INGRESS_METADATA_BYTES};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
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
    if meta_json.len() > MAX_INGRESS_METADATA_BYTES {
        return Err("元数据长度越界".into());
    }
    let never_stop = AtomicBool::new(false);
    let end = Instant::now().checked_add(timeout).ok_or("旁路超时无效")?;
    for part in [&meta_len.to_be_bytes()[..], meta_json.as_slice(), bytes] {
        stream
            .write_client_until(part, end, &never_stop)
            .map_err(|err| format!("发送附件失败：{err}"))?;
    }
    let mut hdr = [0_u8; 4];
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
    Ok(payload)
}
