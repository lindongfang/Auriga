//! 无条件编译的共享 `Blob` 安全读取与魔数内容探测模块。
//!
//! 桌面同用户只读访问本机附件，
//! 统一复用：
//! - `is_valid_blob_id` 两级分片寻址与防路径穿越校验；
//! - `auriga_platform::open_readonly_share_delete` 并发删后读完语义；
//! - 基于文件魔数与合法 UTF-8 前缀的 `Content-Type` 安全降级（绝不盲信 SVG/HTML/XML）；
//! - HTTP 单区间 `Range` 解析与 `2 MiB` 单次响应硬上限控制。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use auriga_platform::ipc::LocalOwnerStream;
use auriga_protocol::sideband::is_valid_blob_id;

/// 单次下行响应硬上限（`2 MiB`）。
pub const MAX_BLOB_RESPONSE_BYTES: u64 = auriga_protocol::sideband::MAX_BLOB_RESPONSE_BYTES as u64;

pub use auriga_protocol::sideband::BlobReadOutcome;

/// 通过已核验进程身份的本机旁路向宿主逐段申请。客户端不打开宿主对象文件。
/// # Errors
/// 连接、限长编解码或读取失败时返回 I/O 错误。
pub fn read_blob_range_from_dir(
    blobs_dir: &Path,
    raw_blob_id: &str,
    range: Option<&str>,
) -> io::Result<BlobReadOutcome> {
    use crate::blob_ingress::{
        DEFAULT_INGRESS_IO_TIMEOUT, MAX_INGRESS_METADATA_BYTES, blob_ingress_endpoint_for_data_dir,
        read_exact_with_timeout,
    };
    use auriga_protocol::{
        ClientKind, HelloFrame,
        sideband::{BlobRangeHeader, BlobRangeQuery},
    };
    use std::sync::atomic::AtomicBool;
    if !is_valid_blob_id(raw_blob_id) {
        return Ok(BlobReadOutcome::InvalidId);
    }
    if raw_blob_id.starts_with("tz-") {
        return Ok(BlobReadOutcome::NotFound);
    }
    let data_dir = blobs_dir.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let ep =
        blob_ingress_endpoint_for_data_dir(data_dir).map_err(|_| io::ErrorKind::InvalidInput)?;
    let request = BlobRangeQuery {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        blob_id: raw_blob_id.to_owned(),
        range: range.map(str::to_owned),
    };
    let bytes = serde_json::to_vec(&request)?;
    if bytes.len() > MAX_INGRESS_METADATA_BYTES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut stream =
        LocalOwnerStream::connect(&ep).map_err(|_| io::ErrorKind::ConnectionRefused)?;
    let stop = AtomicBool::new(false);
    let end = std::time::Instant::now() + DEFAULT_INGRESS_IO_TIMEOUT;
    let len = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    stream.write_client_until(&len.to_be_bytes(), end, &stop)?;
    stream.write_client_until(&bytes, end, &stop)?;
    let mut read = |buf: &mut [u8]| {
        read_exact_with_timeout(&mut stream, buf, DEFAULT_INGRESS_IO_TIMEOUT, &stop)
    };
    let mut hdr = [0; 4];
    read(&mut hdr)?;
    let len = usize::try_from(u32::from_be_bytes(hdr)).map_err(io::Error::other)?;
    if !(1..=MAX_INGRESS_METADATA_BYTES).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut raw = vec![0; len];
    read(&mut raw)?;
    let BlobRangeHeader {
        mut outcome,
        byte_len,
    } = serde_json::from_slice(&raw)?;
    if byte_len as u64 > MAX_BLOB_RESPONSE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let BlobReadOutcome::Found { body, .. } = &mut outcome {
        body.resize(byte_len, 0);
        read(body)?;
    }
    Ok(outcome)
}

/// 基于文件开头魔数安全白名单判定响应 `Content-Type`（绝不信任文件名或盲目放行 SVG/HTML/XML）。
///
/// # Errors
///
/// 文件定位或前缀读取失败时返回 [`io::Error`]。
pub fn sniff_safe_content_type(file: &mut File) -> io::Result<&'static str> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0_u8; 4096];
    let n = file.read(&mut head)?;
    Ok(sniff_safe_content_type_bytes(&head[..n]))
}

/// 基于内存字节样本魔数安全白名单判定响应 `Content-Type`（可供本地读取与远端 `auriga-blob` 代理共用）。
#[must_use]
pub fn sniff_safe_content_type_bytes(sample: &[u8]) -> &'static str {
    let sample = &sample[..sample.len().min(4096)];

    if sample.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if sample.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if sample.starts_with(b"GIF87a") || sample.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if sample.len() >= 12 && &sample[0..4] == b"RIFF" && &sample[8..12] == b"WEBP" {
        return "image/webp";
    }

    if is_valid_utf8_prefix(sample) {
        return "text/plain; charset=utf-8";
    }

    "application/octet-stream"
}

/// 判断字节样本是否为合法 UTF-8 文本前缀。
#[must_use]
pub fn is_valid_utf8_prefix(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        // 若恰好在 4 KiB 边界截断了一个多字节 UTF-8 字符，只要有效前缀存在且剩余尾部 <= 3 字节视为 UTF-8 文本。
        Err(err) => err.error_len().is_none() && sample.len() - err.valid_up_to() <= 3,
    }
}

/// 解析 HTTP 单字节范围头 `bytes=...` 并钳制单次最多 [`MAX_BLOB_RESPONSE_BYTES`] 字节。
#[must_use]
pub fn parse_byte_range(raw: &str, len: u64) -> Option<(u64, u64)> {
    let (start_raw, end_raw) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (start, end) = if start_raw.is_empty() {
        let suffix = end_raw.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        (len.saturating_sub(suffix), last)
    } else {
        let start = start_raw.parse::<u64>().ok()?;
        if start > last {
            return None;
        }
        let end = if end_raw.is_empty() {
            last
        } else {
            end_raw.parse::<u64>().ok()?.min(last)
        };
        (start, end)
    };
    if start > end {
        return None;
    }
    Some((
        start,
        end.min(start.saturating_add(MAX_BLOB_RESPONSE_BYTES - 1)),
    ))
}

#[cfg(test)]
mod tests {
    use auriga_node::test_support::blob_read as server;
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn local_and_remote_reads_agree_on_ranges_and_active_content() {
        assert_eq!(
            super::MAX_BLOB_RESPONSE_BYTES,
            server::MAX_BLOB_RESPONSE_BYTES
        );
        for raw in [
            "bytes=0-7",
            "bytes=-3",
            "bytes=7-",
            "bytes=0-1,3-5",
            "bytes=9-2",
            "bytes=0-9999999",
        ] {
            for len in [0, 8, 10_000_000] {
                assert_eq!(
                    super::parse_byte_range(raw, len),
                    server::parse_byte_range(raw, len)
                );
            }
        }
        compare_file_reads().await;
        compare_content_types();
    }

    async fn compare_file_reads() {
        use super::BlobReadOutcome as D;
        use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig, host_paths::HostPaths};
        use server::BlobReadOutcome as N;
        use std::fs;
        let temp = std::env::temp_dir().join(format!(
            "auriga-read-{:x}",
            auriga_platform::random::generate_host_boot_id().expect("id")
        ));
        let paths = HostPaths::from_data_dir(temp.join("data"), temp.join("logs")).expect("paths");
        let root = paths.blobs_dir.clone();
        assert!(matches!(
            super::read_blob_range_from_dir(&root, "../bad", None),
            Ok(D::InvalidId)
        ));
        assert!(matches!(
            server::read_blob_range_from_dir(&root, "../bad", None),
            Ok(N::InvalidId)
        ));
        assert!(!root.exists());
        let mut config = HeadlessHostConfig::for_paths(paths).expect("config");
        config.keyvault_prefer_hardware = false;
        let exe = std::env::current_exe().expect("exe");
        config.trusted_desktop_executables = Some(vec![
            auriga_platform::paths::canonicalize_workspace_path(&exe).unwrap_or(exe),
        ]);
        let host = HeadlessHost::start(config).expect("host");
        check_registered_ranges(&host, &root);
        host.shutdown().await;
        drop(host);
        fs::remove_dir_all(temp).expect("fixture cleanup");
    }

    fn check_registered_ranges(
        host: &auriga_node::test_support::HeadlessHost,
        root: &std::path::Path,
    ) {
        use super::BlobReadOutcome as D;
        use server::BlobReadOutcome as N;
        use std::fs;
        let register = |id: &str, bytes: &[u8]| {
            host.transcript_store()
                .expect("store")
                .put_blob(
                    id,
                    Some("range-test"),
                    "application/octet-stream",
                    bytes,
                    None,
                )
                .expect("register");
        };
        let read = |id: &str, range| {
            (
                super::read_blob_range_from_dir(root, id, range).expect("desktop"),
                server::read_blob_range_from_dir(root, id, range).expect("node"),
            )
        };
        register("entry-blob-00001", b"");
        assert!(matches!(
            read("entry-blob-00001", Some("bytes=0-")),
            (
                D::RangeNotSatisfiable { len: 0, .. },
                N::RangeNotSatisfiable { len: 0, .. }
            )
        ));
        register("entry-blob-00002", b"abcdefgh");
        for (range, expected) in [("bytes=-3", b"fgh".as_slice()), ("bytes=7-", b"h")] {
            let (
                D::Found {
                    status: 206,
                    body: d,
                    content_range: dr,
                    ..
                },
                N::Found {
                    status: 206,
                    body: n,
                    content_range: nr,
                    ..
                },
            ) = read("entry-blob-00002", Some(range))
            else {
                panic!("expected partial")
            };
            assert_eq!(d, expected);
            assert_eq!(n, expected);
            assert_eq!(dr, nr);
        }
        for bad in ["bytes=9-2", "bytes=0-1,3-5", "bytes=8-"] {
            assert!(matches!(
                read("entry-blob-00002", Some(bad)),
                (
                    D::RangeNotSatisfiable { len: 8, .. },
                    N::RangeNotSatisfiable { len: 8, .. }
                )
            ));
        }
        let large = vec![b'a'; 2_097_153];
        let id = "entry-blob-00003";
        register(id, &large);
        let path = auriga_node::test_support::blob_file_path(root, id).expect("path");
        assert!(matches!(
            read(id, None),
            (D::PayloadTooLarge { .. }, N::PayloadTooLarge { .. })
        ));
        let (
            D::Found {
                status: 206,
                body: d,
                content_range: dr,
                ..
            },
            N::Found {
                status: 206,
                body: n,
                content_range: nr,
                ..
            },
        ) = read(id, Some("bytes=0-9999999"))
        else {
            panic!("limit")
        };
        assert_eq!(dr.as_deref(), Some("bytes 0-2097151/2097153"));
        assert_eq!(dr, nr);
        assert!(d == large[..2_097_152] && n == d);
        assert_eq!(fs::read(&path).expect("unchanged"), large);
    }

    fn compare_content_types() {
        for (sample, expected) in [
            (b"<svg>".as_slice(), "text/plain; charset=utf-8"),
            (b"<html>", "text/plain; charset=utf-8"),
            (b"\x89PNG\r\n\x1a\n", "image/png"),
            (b"\0\xff", "application/octet-stream"),
        ] {
            assert_eq!(super::sniff_safe_content_type_bytes(sample), expected);
            assert_eq!(server::sniff_safe_content_type_bytes(sample), expected);
        }
    }
}
