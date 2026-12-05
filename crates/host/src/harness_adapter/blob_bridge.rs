//! 绑定 `root_session_id` 与 `session_blob_refs` 强校验的只读附件窄桥及字节预算守卫。

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, Prefix};
use std::sync::Arc;

use auriga_contract::ContractErrorCategory;
use auriga_harness_driver::{AcpPromptCapabilities, MAX_ACP_LINE_BYTES};
use auriga_platform::open_readonly_share_delete;
use auriga_transcript::{TranscriptStore, blob_file_path, validate_blob_id};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::value::RawValue;

/// 单个及单请求累计附件内联（`image` Base64 / `resource` UTF-8 文本）默认原始字节上限（`2 MiB`）。
pub const DEFAULT_MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 出站 `session/prompt` 帧默认最大安全字节数（在 `4 MiB` 行上限基础上预留 JSON-RPC 信封安全余量）。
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

pub(crate) fn validate_outgoing_prompt_frame_len(
    native_session_id: &str,
    blocks: &[Box<RawValue>],
    max_frame_bytes: usize,
) -> Result<usize, ContractErrorCategory> {
    #[derive(serde::Serialize)]
    struct FrameEnvelope<'a> {
        jsonrpc: &'static str,
        id: u64,
        method: &'static str,
        params: SessionPromptParamsRef<'a>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionPromptParamsRef<'a> {
        session_id: &'a str,
        prompt: &'a [Box<RawValue>],
    }

    let envelope = FrameEnvelope {
        jsonrpc: "2.0",
        id: u64::MAX,
        method: "session/prompt",
        params: SessionPromptParamsRef {
            session_id: native_session_id,
            prompt: blocks,
        },
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if bytes.len() > max_frame_bytes {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(bytes.len())
}

/// 校检附件归属并按协议预算及对端能力组装标准 ACP 提示词内容块数组。
///
/// fail-closed 错误边界：
/// - 若 `blobs_dir` 或 `access_guard` 未就绪（`None`），返回 [`ContractErrorCategory::InternalUnavailable`]；
/// - 若存储守卫已就绪但 `root_session_id` 为 `None`、ID 非法、`cm-*`/`tz-*` 保留前缀或
///   `verify_claimed_attachment` 返回 `false`（跨会话、未转正临时 Blob），在读取磁盘文件前即返回
///   [`ContractErrorCategory::InvalidRequest`]。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_prompt_blocks_with_attachments(
    native_session_id: &str,
    root_session_id: Option<&str>,
    text: &str,
    attachment_blob_ids: &[String],
    blobs_dir: Option<&Path>,
    access_guard: Option<&dyn AttachmentAccessGuard>,
    caps: AcpPromptCapabilities,
    budget: BlobPromptBudget,
) -> Result<Vec<Box<RawValue>>, ContractErrorCategory> {
    let text_block = build_text_prompt_block(text)?;
    let mut blocks = Vec::with_capacity(1 + attachment_blob_ids.len());
    blocks.push(text_block);
    let base_len = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    if attachment_blob_ids.is_empty() {
        return Ok(blocks);
    }

    let (Some(blobs_dir), Some(access_guard)) = (blobs_dir, access_guard) else {
        return Err(ContractErrorCategory::InternalUnavailable);
    };
    let Some(root_session_id) = root_session_id.filter(|s| !s.trim().is_empty()) else {
        return Err(ContractErrorCategory::InvalidRequest);
    };

    let mut remaining_frame_budget = budget.max_outgoing_frame_bytes - base_len;
    let mut remaining_inline_bytes = budget.max_total_inline_bytes;

    for blob_id in attachment_blob_ids {
        // 严禁把内部存储前缀（tz-* / cm-*）当作外部附件透传；非法或路径穿越 ID 一律拒绝。
        if blob_id.starts_with("tz-")
            || blob_id.starts_with("cm-")
            || validate_blob_id(blob_id).is_err()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        // 读取磁盘前先通过 session_blob_refs + storage_kind == 'attachment' 强校验归属。
        if !access_guard.verify_claimed_attachment(root_session_id, blob_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let path = blob_file_path(blobs_dir, blob_id)
            .map_err(|_| ContractErrorCategory::InvalidRequest)?;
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
        let mut mime = if len == 0 {
            "application/octet-stream"
        } else {
            crate::blob_read::sniff_safe_content_type(&mut file)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        };

        let single_inline_limit = budget.max_single_inline_bytes.min(remaining_inline_bytes);

        let (block, consumed_inline_bytes) = match mime {
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" => {
                build_image_or_fallback_block(
                    &mut file,
                    &path,
                    blob_id,
                    mime,
                    len,
                    caps,
                    single_inline_limit,
                    remaining_frame_budget,
                )?
            }
            "text/plain; charset=utf-8" => build_text_or_fallback_block(
                &mut file,
                &path,
                blob_id,
                &mut mime,
                len,
                caps,
                single_inline_limit,
                remaining_frame_budget,
            )?,
            _ => (
                build_resource_link_if_supported(&path, blob_id, mime, len, caps)?,
                0,
            ),
        };

        let needed = 1 + block.get().len();
        if needed > remaining_frame_budget {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        remaining_frame_budget -= needed;
        remaining_inline_bytes = remaining_inline_bytes.saturating_sub(consumed_inline_bytes);
        blocks.push(block);
    }

    let _ = validate_outgoing_prompt_frame_len(
        native_session_id,
        &blocks,
        budget.max_outgoing_frame_bytes,
    )?;
    Ok(blocks)
}

fn read_bounded_inline_bytes(
    file: &mut std::fs::File,
    max_bytes: u64,
) -> Result<Option<Vec<u8>>, ContractErrorCategory> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut buf = Vec::new();
    file.by_ref()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    if buf.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

#[allow(clippy::too_many_arguments)]
fn build_image_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), ContractErrorCategory> {
    if caps.image && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
        if est_b64.saturating_add(64) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            let encoded = BASE64_STANDARD.encode(&bytes);
            let block = to_raw_value_block(&serde_json::json!({
                "type": "image",
                "data": encoded,
                "mimeType": mime,
            }))?;
            if block.get().len() < remaining_frame_budget {
                return Ok((block, len));
            }
        }
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_text_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &mut &'static str,
    len: u64,
    caps: AcpPromptCapabilities,
    max_inline_bytes: u64,
    remaining_frame_budget: usize,
) -> Result<(Box<RawValue>, u64), ContractErrorCategory> {
    if caps.embedded_context && len <= max_inline_bytes {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        if len_usize.saturating_add(128) <= remaining_frame_budget
            && let Some(bytes) = read_bounded_inline_bytes(file, max_inline_bytes)?
        {
            match std::str::from_utf8(&bytes) {
                Ok(utf8_text) => {
                    let uri = path_to_file_uri(path)?;
                    let block = to_raw_value_block(&serde_json::json!({
                        "type": "resource",
                        "resource": {
                            "uri": uri,
                            "mimeType": *mime,
                            "text": utf8_text,
                        }
                    }))?;
                    if block.get().len() < remaining_frame_budget {
                        return Ok((block, len));
                    }
                }
                Err(_) => {
                    // 前 4 KiB 看似合法 UTF-8 但后续存在非 UTF-8 字节：按二进制降级，避免伪造文本 MIME。
                    *mime = "application/octet-stream";
                }
            }
        }
    } else if len > max_inline_bytes && !caps.resource_link {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    Ok((
        build_resource_link_if_supported(path, blob_id, mime, len, caps)?,
        0,
    ))
}

fn build_resource_link_if_supported(
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    if !caps.resource_link {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    let uri = path_to_file_uri(path)?;
    to_raw_value_block(&serde_json::json!({
        "type": "resource_link",
        "uri": uri,
        "name": blob_id,
        "mimeType": mime,
        "size": len,
    }))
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
    use auriga_transcript::{TranscriptStoreConfig, blob_file_path};
    use serde_json::Value;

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

    fn open_test_guard_store(
        tag: &str,
    ) -> (
        std::path::PathBuf,
        std::path::PathBuf,
        Arc<TranscriptStore>,
        TranscriptAttachmentGuard,
    ) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("auriga-att-bridge-{tag}-{nanos}"));
        let db_path = root.join("transcript.db");
        let blobs_dir = root.join("blobs");
        std::fs::create_dir_all(&blobs_dir).expect("create blobs dir");
        let store = Arc::new(
            TranscriptStore::open(&db_path, &blobs_dir, TranscriptStoreConfig::default())
                .expect("open transcript store"),
        );
        let guard = TranscriptAttachmentGuard::new(Arc::clone(&store));
        (root, blobs_dir, store, guard)
    }

    #[test]
    fn acp_030_guard_enforces_session_ownership_and_missing_store() {
        let (root, blobs_dir, store, guard) = open_test_guard_store("own");
        store
            .stage_ephemeral_blob(
                "00aa000000000001",
                "cli-a",
                "text/plain",
                b"a1",
                i64::MAX / 2,
            )
            .expect("stage a1");
        store
            .claim_for_session(&["00aa000000000001".to_owned()], "sess-a", "cli-a", 1000)
            .expect("claim a");
        store
            .stage_ephemeral_blob(
                "00bb000000000003",
                "cli-b",
                "text/plain",
                b"secret-b",
                i64::MAX / 2,
            )
            .expect("stage b");
        store
            .claim_for_session(&["00bb000000000003".to_owned()], "sess-b", "cli-b", 1000)
            .expect("claim b");
        store
            .stage_ephemeral_blob(
                "00ee000000000004",
                "cli-a",
                "text/plain",
                b"temp",
                i64::MAX / 2,
            )
            .expect("stage temp");

        let caps = AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: true,
        };
        for bad_id in [
            "tz-1234567890abcdef",
            "cm-1234567890abcdef",
            "../etc/passwd",
            "00bb000000000003",
            "00ee000000000004",
            "00ff000000000005",
        ] {
            assert_eq!(
                build_prompt_blocks_with_attachments(
                    "nat-1",
                    Some("sess-a"),
                    "hi",
                    &[bad_id.to_owned()],
                    Some(&blobs_dir),
                    Some(&guard),
                    caps,
                    BlobPromptBudget::ACP_DEFAULT,
                )
                .err(),
                Some(ContractErrorCategory::InvalidRequest),
                "bad_id={bad_id}"
            );
        }
        assert_eq!(
            build_prompt_blocks_with_attachments(
                "nat-1",
                None,
                "hi",
                &["00aa000000000001".to_owned()],
                Some(&blobs_dir),
                Some(&guard),
                caps,
                BlobPromptBudget::ACP_DEFAULT,
            )
            .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            build_prompt_blocks_with_attachments(
                "nat-1",
                Some("sess-a"),
                "hi",
                &["00aa000000000001".to_owned()],
                Some(&blobs_dir),
                None,
                caps,
                BlobPromptBudget::ACP_DEFAULT,
            )
            .err(),
            Some(ContractErrorCategory::InternalUnavailable)
        );

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn acp_030_guard_enforces_total_inline_budget_and_mixed_binary_fallback() {
        let (root, blobs_dir, store, guard) = open_test_guard_store("budget");
        let buf_a = vec![b'A'; 40_000];
        let buf_b = vec![b'B'; 40_000];
        store
            .stage_ephemeral_blob(
                "00aa000000000001",
                "cli-a",
                "text/plain",
                &buf_a,
                i64::MAX / 2,
            )
            .expect("stage a1");
        store
            .stage_ephemeral_blob(
                "00aa000000000002",
                "cli-a",
                "text/plain",
                &buf_b,
                i64::MAX / 2,
            )
            .expect("stage a2");
        store
            .claim_for_session(
                &["00aa000000000001".to_owned(), "00aa000000000002".to_owned()],
                "sess-a",
                "cli-a",
                1000,
            )
            .expect("claim a");

        let caps = AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: true,
        };
        let low_budget = BlobPromptBudget::ACP_DEFAULT.with_total_inline_bytes(64 * 1024);
        let blocks = build_prompt_blocks_with_attachments(
            "nat-1",
            Some("sess-a"),
            "check",
            &["00aa000000000001".to_owned(), "00aa000000000002".to_owned()],
            Some(&blobs_dir),
            Some(&guard),
            caps,
            low_budget,
        )
        .expect("budget downgrade succeeds");
        assert_eq!(blocks.len(), 3);
        let parsed: Vec<Value> = blocks
            .iter()
            .map(|b| serde_json::from_str(b.get()).expect("json"))
            .collect();
        assert_eq!(parsed[1]["type"], "resource");
        assert_eq!(parsed[2]["type"], "resource_link");
        assert_eq!(parsed[2]["name"], "00aa000000000002");

        let mut mixed_bin = vec![b'a'; 5000];
        mixed_bin[4500] = 0xFF;
        mixed_bin[4501] = 0xFE;
        store
            .put_blob(
                "00cc000000000006",
                Some("sess-a"),
                "text/plain",
                &mixed_bin,
                None,
            )
            .expect("put mixed");
        assert!(
            blob_file_path(&blobs_dir, "00cc000000000006")
                .expect("p")
                .is_file()
        );
        let mixed_blocks = build_prompt_blocks_with_attachments(
            "nat-1",
            Some("sess-a"),
            "mix",
            &["00cc000000000006".to_owned()],
            Some(&blobs_dir),
            Some(&guard),
            caps,
            BlobPromptBudget::ACP_DEFAULT,
        )
        .expect("mixed binary fallback");
        let mixed_val: Value = serde_json::from_str(mixed_blocks[1].get()).expect("json");
        assert_eq!(mixed_val["type"], "resource_link");
        assert_eq!(mixed_val["mimeType"], "application/octet-stream");

        let _ = store.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }
}
