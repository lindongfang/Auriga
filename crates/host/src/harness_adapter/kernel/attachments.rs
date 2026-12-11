//! 协议中立的只读附件归属守卫、通用字节预算、文件路径安全校验与 `file://` URI 编码。
//!
//! 严格保持协议中立：不包含任何特定厂商驱动的帧预算、临时目录或孤儿清扫逻辑。

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

use auriga_contract::ContractErrorCategory;
use auriga_harness_driver::MAX_ACP_LINE_BYTES;
use auriga_platform::open_readonly_share_delete;
use auriga_transcript::{TranscriptStore, blob_file_path, validate_blob_id};
use serde_json::value::RawValue;

/// 单个及单请求累计附件内联默认原始字节上限（`2 MiB`）。
pub const DEFAULT_MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 出站通用提示词帧默认最大安全字节数（在 `4 MiB` 行上限基础上预留 JSON-RPC 信封安全余量）。
pub const DEFAULT_MAX_OUTGOING_PROMPT_FRAME_BYTES: usize = MAX_ACP_LINE_BYTES - 256 * 1024;

/// 协议可配置的提示词内联附件与出站帧字节预算。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlobPromptBudget {
    /// 单个附件允许内联的最大原始字节数。
    pub max_single_inline_bytes: u64,
    /// 单次提示词请求允许累计内联的最大原始字节总和。
    pub max_total_inline_bytes: u64,
    /// 整条出站提示词 JSON-RPC 帧最大允许字节数。
    pub max_outgoing_frame_bytes: usize,
}

impl BlobPromptBudget {
    /// 标准 ACP 轨道默认预算（`2 MiB` 单/总内联上限 + `3.75 MiB` 出站帧预算）。
    pub const ACP_DEFAULT: Self = Self {
        max_single_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_total_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
        max_outgoing_frame_bytes: DEFAULT_MAX_OUTGOING_PROMPT_FRAME_BYTES,
    };

    /// 以指定行字节上限构造共享默认预算（保留 `256 KiB` JSON-RPC 信封安全余量）。
    #[must_use]
    pub const fn for_max_line_bytes(max_line_bytes: usize) -> Self {
        Self {
            max_single_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
            max_total_inline_bytes: DEFAULT_MAX_INLINE_ATTACHMENT_BYTES,
            max_outgoing_frame_bytes: max_line_bytes.saturating_sub(256 * 1024),
        }
    }

    /// 以显式累计内联上限覆盖默认预算（主要供多附件降级边界测试使用）。
    #[must_use]
    pub const fn with_total_inline_bytes(mut self, total_bytes: u64) -> Self {
        self.max_total_inline_bytes = total_bytes;
        self
    }
}

impl Default for BlobPromptBudget {
    fn default() -> Self {
        Self::ACP_DEFAULT
    }
}

/// 附件归属与存储类别只读校验窄端口（隔离 `HostHarnessAdapter` 与数据库事务细节）。
pub trait AttachmentAccessGuard: Send + Sync {
    /// 核验目标 `blob_id` 是否已合法关联到当前 `root_session_id` 且满足未压缩非临时 `attachment`。
    ///
    /// # Errors
    ///
    /// 底层只读存储访问失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn verify_claimed_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, ContractErrorCategory>;
}

/// 基于 [`TranscriptStore::is_claimed_session_attachment`] 的生产只读附件校验器。
pub struct TranscriptAttachmentGuard {
    store: Arc<TranscriptStore>,
}

impl TranscriptAttachmentGuard {
    /// 构造绑定 `TranscriptStore` 的只读附件校验器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        Self { store }
    }
}

impl AttachmentAccessGuard for TranscriptAttachmentGuard {
    fn verify_claimed_attachment(
        &self,
        root_session_id: &str,
        blob_id: &str,
    ) -> Result<bool, ContractErrorCategory> {
        self.store
            .is_claimed_session_attachment(root_session_id, blob_id)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)
    }
}

pub(crate) fn to_raw_value_block(
    value: &serde_json::Value,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    RawValue::from_string(value.to_string()).map_err(|_| ContractErrorCategory::InvalidRequest)
}

pub(crate) fn build_text_prompt_block(text: &str) -> Result<Box<RawValue>, ContractErrorCategory> {
    to_raw_value_block(&serde_json::json!({ "type": "text", "text": text }))
}

/// 校验并按只读共享删除模式打开已声明归属的附件，返回 `(物理路径, 只读句柄, 字节数, 安全 MIME)`。
pub(crate) fn validate_and_open_claimed_attachment(
    root_session_id: &str,
    blob_id: &str,
    blobs_dir: &Path,
    access_guard: &dyn AttachmentAccessGuard,
) -> Result<(PathBuf, std::fs::File, u64, &'static str), ContractErrorCategory> {
    if blob_id.starts_with("tz-")
        || blob_id.starts_with("cm-")
        || blob_id.starts_with("df-")
        || validate_blob_id(blob_id).is_err()
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !access_guard.verify_claimed_attachment(root_session_id, blob_id)? {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let path =
        blob_file_path(blobs_dir, blob_id).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let mut file = open_readonly_share_delete(&path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ContractErrorCategory::InvalidRequest
        } else {
            ContractErrorCategory::InternalUnavailable
        }
    })?;
    let len = file
        .metadata()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .len();
    let mime = if len == 0 {
        "application/octet-stream"
    } else {
        crate::blob_read::sniff_safe_content_type(&mut file)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    };
    Ok((path, file, len, mime))
}

/// 在给定原始字节上限内读取文件内容（超限返回 `Ok(None)` 以防内存放大）。
pub(crate) fn read_bounded_inline_bytes(
    file: &mut std::fs::File,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, ContractErrorCategory> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut *file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    if buf.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

pub(crate) fn path_to_file_uri(path: &Path) -> Result<String, ContractErrorCategory> {
    let resolved = match std::fs::canonicalize(path) {
        Ok(canon) => canon,
        Err(_) if path.is_relative() => std::env::current_dir()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .join(path),
        Err(_) => path.to_path_buf(),
    };
    components_to_file_uri(resolved.components())
}

pub(crate) fn components_to_file_uri<'a>(
    components: impl Iterator<Item = Component<'a>>,
) -> Result<String, ContractErrorCategory> {
    let mut uri = String::from("file://");
    let mut has_root_or_drive = false;
    let mut has_segments = false;

    for comp in components {
        match comp {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                    let letter = (drive as char).to_ascii_uppercase();
                    uri.push('/');
                    uri.push(letter);
                    uri.push(':');
                    has_root_or_drive = true;
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    let server_str = server
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    let share_str = share
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    pct_encode_segment_into(&mut uri, server_str);
                    uri.push('/');
                    pct_encode_segment_into(&mut uri, share_str);
                    has_root_or_drive = true;
                }
                _ => return Err(ContractErrorCategory::InvalidRequest),
            },
            Component::RootDir => {
                if uri == "file://" || !uri.ends_with('/') {
                    uri.push('/');
                }
                has_root_or_drive = true;
            }
            Component::CurDir => {}
            Component::ParentDir => return Err(ContractErrorCategory::InvalidRequest),
            Component::Normal(seg) => {
                let seg_str = seg.to_str().ok_or(ContractErrorCategory::InvalidRequest)?;
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                pct_encode_segment_into(&mut uri, seg_str);
                has_segments = true;
            }
        }
    }

    if !has_root_or_drive {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !has_segments && !uri.ends_with('/') {
        uri.push('/');
    }
    Ok(uri)
}

fn pct_encode_segment_into(out: &mut String, segment: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in segment.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
}

#[cfg(test)]
mod tests {
    use auriga_transcript::TranscriptStoreConfig;

    use super::*;

    #[test]
    fn acp_025_cross_platform_file_uri_encoding_and_relative_fallback() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("auriga uri 中文-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp uri dir");
        let file = dir.join("sample file.png");
        std::fs::write(&file, b"png").expect("write temp file");
        let uri = path_to_file_uri(&file).expect("canonical file uri");
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.contains("auriga%20uri%20%E4%B8%AD%E6%96%87-"), "{uri}");
        assert!(uri.ends_with("/sample%20file.png"), "{uri}");
        let _ = std::fs::remove_dir_all(&dir);

        let rel_uri = path_to_file_uri(Path::new("nonexistent dir/中文:name.bin"))
            .expect("relative fallback uri");
        assert!(rel_uri.starts_with("file:///"), "{rel_uri}");
        assert!(rel_uri.ends_with("/nonexistent%20dir/%E4%B8%AD%E6%96%87%3Aname.bin"));

        let unix_uri =
            components_to_file_uri(Path::new("/tmp/my:dir/hello world/测试.txt").components())
                .expect("unix uri");
        assert_eq!(
            unix_uri,
            "file:///tmp/my%3Adir/hello%20world/%E6%B5%8B%E8%AF%95.txt"
        );

        #[cfg(windows)]
        {
            let disk_uri =
                components_to_file_uri(Path::new(r"\\?\c:\dir name\中文\blob:1.dat").components())
                    .expect("windows verbatim disk uri");
            assert_eq!(
                disk_uri,
                "file:///C:/dir%20name/%E4%B8%AD%E6%96%87/blob%3A1.dat"
            );

            let unc_uri = components_to_file_uri(
                Path::new(r"\\?\UNC\file server\shared folder\中文.txt").components(),
            )
            .expect("windows unc uri");
            assert_eq!(
                unc_uri,
                "file://file%20server/shared%20folder/%E4%B8%AD%E6%96%87.txt"
            );
        }
    }

    #[test]
    fn validate_and_open_claimed_attachment_rejects_reserved_prefixes_and_unclaimed_blobs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-kernel-att-{nanos}"));
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("blobs dir");
        let store = Arc::new(
            TranscriptStore::open(
                root.join("transcript.db"),
                &blobs_dir,
                TranscriptStoreConfig::default(),
            )
            .expect("store"),
        );
        let guard = TranscriptAttachmentGuard::new(Arc::clone(&store));
        store
            .stage_ephemeral_blob(
                "00aa000000000099",
                "cli-a",
                "text/plain",
                b"hello",
                i64::MAX / 2,
            )
            .expect("stage");
        store
            .claim_for_session(&["00aa000000000099".to_owned()], "sess-1", "cli-a", 1000)
            .expect("claim");

        assert_eq!(
            validate_and_open_claimed_attachment(
                "sess-1",
                "tz-1234567890abcdef",
                &blobs_dir,
                &guard,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            validate_and_open_claimed_attachment(
                "sess-other",
                "00aa000000000099",
                &blobs_dir,
                &guard,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );

        let (_path, mut file, len, mime) =
            validate_and_open_claimed_attachment("sess-1", "00aa000000000099", &blobs_dir, &guard)
                .expect("claimed ok");
        assert_eq!(len, 5);
        assert_eq!(mime, "text/plain; charset=utf-8");
        assert_eq!(
            read_bounded_inline_bytes(&mut file, 4).expect("bounded"),
            None
        );
        assert_eq!(
            read_bounded_inline_bytes(&mut file, 5).expect("bounded"),
            Some(b"hello".to_vec())
        );

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }
}
