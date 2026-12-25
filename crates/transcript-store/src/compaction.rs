//! 展示快照写入防爆截断、内联安全光栅图像去重、Zstd 紧凑预览与流式限长解压。

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;

use auriga_platform::fs::open_sharded_file;
use auriga_protocol::{PlanChecklistItem, PlanChecklistPayload, TimelineItemKind};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::blob::validate_blob_id;

/// 过程时间线条目默认单条目落盘硬上限（`256 KiB`）。
pub const DEFAULT_MAX_ITEM_PERSIST_BYTES: usize = 256 * 1024;

/// 单条目落盘硬上限允许配置的最小下限（`4 KiB`），禁止通过设 `0` 绕过防爆限制。
pub const MIN_ITEM_PERSIST_BYTES: usize = 4_096;

/// 下行文本触发 Zstd 透明外置的默认行内阈值（`16 KiB`）。
pub const DEFAULT_INLINE_OFFLOAD_THRESHOLD_BYTES: usize = 16_384;

/// 下行文本行内外置阈值允许配置的最小下限（`512 B`）。
pub const MIN_INLINE_OFFLOAD_THRESHOLD_BYTES: usize = 512;

/// 默认 Zstd 压缩等级。
pub const DEFAULT_ZSTD_COMPRESSION_LEVEL: i32 = 3;

/// 只读分页与过程条目还原的默认最大解压字节限制（`8 MiB`）。
pub const DEFAULT_MAX_DECOMPRESS_BYTES: usize = 8 * 1024 * 1024;

/// 单条目允许解压的绝对安全内存天花板（`64 MiB`），防止 L0 正文配置下限或磁盘篡改引发 OOM。
pub const HARD_MAX_DECOMPRESS_BYTES: usize = 64 * 1024 * 1024;

/// 内联 Base64 光栅图像触发剥离落盘的默认最小原始二进制阈值（`4 KiB`）。
pub const DEFAULT_INLINE_MEDIA_MIN_BYTES: usize = 4_096;

/// 正文外置至 `tz-*` 后保留在 SQLite 行内的紧凑预览最大字节数。
pub const COMPACT_PREVIEW_MAX_BYTES: usize = 1_024;

/// 已写入历史正文的滑动截断标记。追加时按原文识别，不能随包名变化。
pub const TRUNCATION_MARKER: &str = "\n...[truncated by auriga-transcript]...\n";

/// WP2 行内紧凑预览首尾折叠插入的显式标记。
pub const OFFLOAD_PREVIEW_MARKER: &str = "\n...[offloaded]...\n";

/// WP1 L1 冷态过程条目折叠插入的显式标记。
pub const COLD_COMPACT_MARKER: &str = "\n...[cold-compacted by auriga]...\n";

/// WP1 L1 冷态过程条目折叠的默认最小行内字节门槛（`1024 B`）。
pub const DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES: usize = 1_024;

/// WP1 L1 冷态过程条目折叠允许配置的最小行内字节下限（`256 B`）。
pub const MIN_COLD_COMPACT_MIN_INLINE_BYTES: usize = 256;

/// 单个 `PlanChecklistPayload` 允许持久化的最大任务条目数。
pub const MAX_PLAN_CHECKLIST_ITEMS: usize = 64;

/// 单个 `PlanChecklistPayload` 标题最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_TITLE_BYTES: usize = 512;

/// 单个 `PlanChecklistItem` 条目标识最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_ITEM_ID_BYTES: usize = 64;

/// 单个 `PlanChecklistItem` 正文最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES: usize = 512;

/// 单个 `PlanChecklistPayload` JSON 序列化最大字节上限（`16 KiB`），防击穿单帧预算。
pub const MAX_PLAN_CHECKLIST_PAYLOAD_BYTES: usize = 16 * 1024;

fn truncate_utf8_prefix(raw: &str, max_bytes: usize) -> &str {
    if raw.len() <= max_bytes {
        return raw;
    }
    let end = raw.floor_char_boundary(max_bytes);
    &raw[..end]
}

fn truncate_utf8_with_ellipsis(raw: &str, max_bytes: usize) -> String {
    if raw.len() <= max_bytes {
        return raw.to_owned();
    }
    let ellipsis = "…";
    if max_bytes <= ellipsis.len() {
        return truncate_utf8_prefix(raw, max_bytes).to_owned();
    }
    let prefix = truncate_utf8_prefix(raw, max_bytes - ellipsis.len());
    format!("{prefix}{ellipsis}")
}

/// 按条目上限、字段字节上限及 `16 KiB` 总序列化上限对 [`PlanChecklistPayload`] 执行 UTF-8 安全有界裁剪。
#[must_use]
pub fn bound_plan_checklist_payload(mut payload: PlanChecklistPayload) -> PlanChecklistPayload {
    payload.title = payload
        .title
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .map(|t| truncate_utf8_with_ellipsis(&t, MAX_PLAN_CHECKLIST_TITLE_BYTES));

    if payload.items.len() > MAX_PLAN_CHECKLIST_ITEMS {
        payload.items.truncate(MAX_PLAN_CHECKLIST_ITEMS);
    }
    payload.items = payload
        .items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let trimmed_id = item.id.trim();
            let id_source = if trimmed_id.is_empty() {
                format!("step-{}", idx + 1)
            } else {
                trimmed_id.to_owned()
            };
            let id = truncate_utf8_with_ellipsis(&id_source, MAX_PLAN_CHECKLIST_ITEM_ID_BYTES);
            let text =
                truncate_utf8_with_ellipsis(item.text.trim(), MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES);
            PlanChecklistItem {
                id,
                text,
                status: item.status,
            }
        })
        .collect();

    while !payload.items.is_empty() {
        let encoded_len = serde_json::to_vec(&payload).map_or(usize::MAX, |bytes| bytes.len());
        if encoded_len <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES {
            return payload;
        }
        payload.items.pop();
    }

    if serde_json::to_vec(&payload).map_or(usize::MAX, |bytes| bytes.len())
        > MAX_PLAN_CHECKLIST_PAYLOAD_BYTES
    {
        payload.title = None;
    }
    payload
}

/// 已从时间线正文中剥离并原子落盘的内联安全光栅图像元数据引用。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedBlobRef {
    /// 内容寻址 `Blob` 标识（`cm-<32 hex>`）。
    pub blob_id: String,
    /// 经过魔数二次校验的规范化安全光栅图 MIME 类型。
    pub media_type: String,
    /// 解码后的原始二进制字节数。
    pub raw_bytes: u64,
    /// 原始二进制内容的完整 SHA-256 十六进制摘要。
    pub sha256_hex: String,
}

/// 从正文中成功提取并待持久化的内联光栅图像二进制载荷。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExtractedInlineMedia {
    pub(crate) meta: ExtractedBlobRef,
    pub(crate) bytes: Vec<u8>,
}

/// `tz-*` 流式限长解压失败分类（用于触发保守降级预览而不泄露正文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DecompressError {
    InvalidBlobId,
    NotFound,
    IoError,
    LimitExceeded,
    CorruptStream,
    InvalidUtf8,
}

/// 判断给定条目类型是否属于允许有损 Head+Tail 防爆截断的过程条目。
///
/// 主/子对话核心条目（`UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard`）
/// 严禁任何有损内容截断。
#[must_use]
pub const fn is_truncatable_kind(kind: TimelineItemKind) -> bool {
    matches!(kind, TimelineItemKind::ToolCall | TimelineItemKind::Unknown)
}

/// 计算原始字节内容的完整小写十六进制 SHA-256 摘要。
#[must_use]
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(crate) fn head_len(text: &str, limit: usize) -> usize {
    text.floor_char_boundary((limit - TRUNCATION_MARKER.len()) * 40 / 100)
}

/// 旧行的原始限额可能与当前配置不同，只能根据已核验的保留长度推导头部边界。
pub(crate) fn retained_window(text: &str, head_bytes: Option<usize>) -> Option<(&str, &str)> {
    let at = |end| {
        let (head, rest) = text.split_at_checked(end)?;
        Some((head, rest.strip_prefix(TRUNCATION_MARKER)?))
    };
    if let Some(end) = head_bytes {
        return at(end);
    }
    // 首次裁切两端各向内对齐至多 3 字节。后续锁头，尾部仍可短 3 字节。
    // 因此原头长必在以下窄区间内，区间比标识短，拒绝缺少唯一合法边界的旧行。
    let retained = text.len().checked_sub(TRUNCATION_MARKER.len())?;
    let min = (retained * 40 / 100).saturating_sub(3);
    let max = (retained + 3) * 40 / 100;
    let mut matches = (min..=max).filter_map(at);
    let window = matches.next()?;
    matches.next().is_none().then_some(window)
}

/// 对超长正文执行 UTF-8 字符边界安全的 Head+Tail（`40%` 头 + `60%` 尾）单次截断。
///
/// 返回 `(截断后正文, 本次丢弃的原始字节数)`；输出总字节数严格不超过 `limit`。
#[must_use]
pub fn truncate_head_tail(text: &str, limit: usize) -> (String, u64) {
    if text.len() <= limit {
        return (text.to_owned(), 0);
    }
    let marker_len = TRUNCATION_MARKER.len();
    if limit <= marker_len {
        let end = text.floor_char_boundary(limit);
        let dropped = u64::try_from(text.len().saturating_sub(end)).unwrap_or(u64::MAX);
        return (text[..end].to_owned(), dropped);
    }

    let budget = limit - marker_len;
    let head_budget = (budget * 40) / 100;
    let tail_budget = budget - head_budget;

    let head_end = head_len(text, limit);
    let raw_tail_start = text.len().saturating_sub(tail_budget).max(head_end);
    let tail_start = text.ceil_char_boundary(raw_tail_start);

    let head = &text[..head_end];
    let tail = &text[tail_start..];
    let dropped = u64::try_from(
        text.len()
            .saturating_sub(head.len())
            .saturating_sub(tail.len()),
    )
    .unwrap_or(u64::MAX);
    (format!("{head}{TRUNCATION_MARKER}{tail}"), dropped)
}

/// 保留已有的损失边界，不把旧头末尾拼进尾部，也不对标识重复计损。
#[must_use]
pub(crate) fn truncate_tail_keeping_head(
    old_head: &str,
    tail_combined: &str,
    limit: usize,
) -> (String, usize, u64) {
    let budget = limit - TRUNCATION_MARKER.len();
    let head_len = if old_head.len() <= budget {
        old_head.len()
    } else {
        // 调限后原头放不下。尾部不足时，剩余容量仍可保留原头。
        let tail_budget = budget - budget * 40 / 100;
        old_head.floor_char_boundary(budget - tail_budget.min(tail_combined.len()))
    };
    let start =
        tail_combined.ceil_char_boundary(tail_combined.len().saturating_sub(budget - head_len));
    let head = &old_head[..head_len];
    let tail = &tail_combined[start..];
    let dropped = (old_head.len() - head_len) as u64 + start as u64;
    (
        format!("{head}{TRUNCATION_MARKER}{tail}"),
        head_len,
        dropped,
    )
}

/// 为外置至 `tz-*` 的正文构造总字节严格不超过 `max_bytes`（默认 `1024 B`）的 UTF-8 安全首尾紧凑预览。
#[must_use]
pub fn build_compact_preview(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let marker_len = OFFLOAD_PREVIEW_MARKER.len();
    if max_bytes <= marker_len {
        let end = text.floor_char_boundary(max_bytes);
        return text[..end].to_owned();
    }

    let budget = max_bytes - marker_len;
    let head_budget = (budget / 2).min(450);
    let tail_budget = (budget - head_budget).min(450);

    let head_end = text.floor_char_boundary(head_budget.min(text.len()));
    let raw_tail_start = text.len().saturating_sub(tail_budget).max(head_end);
    let tail_start = text.ceil_char_boundary(raw_tail_start);

    format!(
        "{}{OFFLOAD_PREVIEW_MARKER}{}",
        &text[..head_end],
        &text[tail_start..]
    )
}

/// 为 L1 冷态过程条目构建包含 [`COLD_COMPACT_MARKER`] 的 UTF-8 安全紧凑预览。
///
/// 当源文本含 [`OFFLOAD_PREVIEW_MARKER`]（已外置 `tz-*` 的行内预览）时优先直接替换或重排，
/// 确保总字节数严格不超过 `max_bytes` 且绝不触发外置磁盘文件解压。
#[must_use]
pub fn build_cold_compacted_preview(text: &str, max_bytes: usize) -> String {
    let marker_len = COLD_COMPACT_MARKER.len();
    if max_bytes <= marker_len {
        let end = text.floor_char_boundary(max_bytes);
        return text[..end].to_owned();
    }

    let budget = max_bytes - marker_len;
    if let Some((head_part, tail_part)) = text.split_once(OFFLOAD_PREVIEW_MARKER) {
        if head_part.len().saturating_add(tail_part.len()) <= budget {
            return format!("{head_part}{COLD_COMPACT_MARKER}{tail_part}");
        }
        let head_budget = (budget / 2).min(450);
        let tail_budget = (budget - head_budget).min(450);
        let head_end = head_part.floor_char_boundary(head_budget.min(head_part.len()));
        let tail_start = tail_part.ceil_char_boundary(tail_part.len().saturating_sub(tail_budget));
        return format!(
            "{}{COLD_COMPACT_MARKER}{}",
            &head_part[..head_end],
            &tail_part[tail_start..]
        );
    }

    let head_budget = (budget / 2).min(450);
    let tail_budget = (budget - head_budget).min(450);
    if text.len() > budget {
        let head_end = text.floor_char_boundary(head_budget.min(text.len()));
        let raw_tail_start = text.len().saturating_sub(tail_budget).max(head_end);
        let tail_start = text.ceil_char_boundary(raw_tail_start);
        return format!(
            "{}{COLD_COMPACT_MARKER}{}",
            &text[..head_end],
            &text[tail_start..]
        );
    }

    let short_head = (text.len() / 3).min(head_budget);
    let short_tail = (text.len() / 3).min(tail_budget);
    let head_end = text.floor_char_boundary(short_head);
    let raw_tail_start = text.len().saturating_sub(short_tail).max(head_end);
    let tail_start = text.ceil_char_boundary(raw_tail_start);
    format!(
        "{}{COLD_COMPACT_MARKER}{}",
        &text[..head_end],
        &text[tail_start..]
    )
}

/// 按条目类别与核验后的原始长度计算只读还原与跨批追加的有效流式解压上限。
///
/// - 可截断过程条目或未核验原始长度的条目严格限定为 `config_max_decompress`；
/// - L0 核心条目仅在 `payload_raw_bytes > 0` 且与 `blobs.raw_byte_len` 一致时，允许放宽至
///   `max(config_max_decompress, verified_raw_bytes).min(HARD_MAX_DECOMPRESS_BYTES)`。
#[must_use]
pub fn compute_effective_decompress_limit(
    kind: TimelineItemKind,
    payload_raw_bytes: u64,
    blob_raw_byte_len: Option<u64>,
    config_max_decompress: usize,
) -> usize {
    if !is_truncatable_kind(kind)
        && payload_raw_bytes > 0
        && blob_raw_byte_len == Some(payload_raw_bytes)
    {
        let verified = usize::try_from(payload_raw_bytes).unwrap_or(HARD_MAX_DECOMPRESS_BYTES);
        return config_max_decompress
            .max(verified)
            .min(HARD_MAX_DECOMPRESS_BYTES);
    }
    config_max_decompress
}

/// 扫描并提取下行正文中的安全光栅图像 Base64 Data URI（`image/png`、`image/jpeg`、`image/gif`、`image/webp`）。
///
/// 严格执行标准 Base64 解码、最小字节阈值检查与原始二进制魔数二次核验；
/// 任何 SVG/HTML/XML 主动载荷、魔数不符、非法编码或过小载荷均原样保留不提取。
#[must_use]
pub(crate) fn extract_inline_raster_media(
    text: &str,
    min_bytes: usize,
) -> (String, Vec<ExtractedInlineMedia>) {
    extract_raster_media_window(text, min_bytes, true)
}

/// 未闭合的末尾即使已能解码出魔数也可能还有后续分片，留到合并下一次追加后再判定。
pub(crate) fn extract_raster_media_window(
    text: &str,
    min_bytes: usize,
    finished: bool,
) -> (String, Vec<ExtractedInlineMedia>) {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut extracted = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut copied_up_to = 0_usize;
    let mut scan_pos = 0_usize;

    while let Some(rel_start) = find_ascii_case_insensitive(&bytes[scan_pos..], b"data:image/") {
        let start = scan_pos + rel_start;
        // 仅从合法 UTF-8 边界且紧随前缀后匹配受支持光栅图子类型。
        if !text.is_char_boundary(start) {
            scan_pos = start + 1;
            continue;
        }
        let Some((canonical_mime, payload_start)) = parse_raster_data_uri_header(bytes, start)
        else {
            scan_pos = start + b"data:image/".len();
            continue;
        };

        let payload_end = scan_base64_payload_end(bytes, payload_start);
        if payload_end == bytes.len() && !finished {
            break;
        }
        let b64_slice = &bytes[payload_start..payload_end];
        if b64_slice.is_empty() {
            scan_pos = payload_start;
            continue;
        }

        let Ok(decoded) = STANDARD.decode(b64_slice) else {
            scan_pos = payload_end;
            continue;
        };
        if decoded.len() < min_bytes || sniff_raster_magic(&decoded) != Some(canonical_mime) {
            scan_pos = payload_end;
            continue;
        }

        let digest_hex = sha256_hex(&decoded);
        let blob_id = format!("cm-{}", &digest_hex[..32]);
        let raw_bytes = u64::try_from(decoded.len()).unwrap_or(u64::MAX);

        out.push_str(&text[copied_up_to..start]);
        let _ = write!(out, "[auriga-blob:{blob_id} {canonical_mime} {raw_bytes}B]");

        if seen_ids.insert(blob_id.clone()) {
            extracted.push(ExtractedInlineMedia {
                meta: ExtractedBlobRef {
                    blob_id,
                    media_type: canonical_mime.to_owned(),
                    raw_bytes,
                    sha256_hex: digest_hex,
                },
                bytes: decoded,
            });
        }
        copied_up_to = payload_end;
        scan_pos = payload_end;
    }

    if extracted.is_empty() {
        return (text.to_owned(), Vec::new());
    }
    out.push_str(&text[copied_up_to..]);
    (out, extracted)
}

fn find_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn parse_raster_data_uri_header(bytes: &[u8], start: usize) -> Option<(&'static str, usize)> {
    let prefix_len = b"data:image/".len();
    let after_prefix = start.checked_add(prefix_len)?;
    let rest = bytes.get(after_prefix..)?;

    let candidates: &[(&[u8], &str)] = &[
        (b"png;base64,", "image/png"),
        (b"jpeg;base64,", "image/jpeg"),
        (b"jpg;base64,", "image/jpeg"),
        (b"gif;base64,", "image/gif"),
        (b"webp;base64,", "image/webp"),
    ];
    for (pat, mime) in candidates {
        if rest.len() >= pat.len() && rest[..pat.len()].eq_ignore_ascii_case(pat) {
            return Some((*mime, after_prefix + pat.len()));
        }
    }
    None
}

fn scan_base64_payload_end(bytes: &[u8], start: usize) -> usize {
    let mut idx = start;
    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=') {
            idx += 1;
        } else {
            break;
        }
    }
    idx
}

fn sniff_raster_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

/// 在有效字节上限内流式解压 `tz-*` 外置正文文件，防解压炸弹 OOM。
pub(crate) fn decompress_tz_blob_bounded(
    blobs_dir: &Path,
    blob_id: &str,
    effective_limit: usize,
) -> Result<String, DecompressError> {
    validate_blob_id(blob_id).map_err(|_| DecompressError::InvalidBlobId)?;
    let file = match open_sharded_file(blobs_dir, &blob_id[..2], blob_id) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(DecompressError::NotFound);
        }
        Err(_) => return Err(DecompressError::IoError),
    };

    let decoder = zstd::stream::Decoder::new(file).map_err(|_| DecompressError::CorruptStream)?;
    let take_cap = u64::try_from(effective_limit)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut limited = decoder.take(take_cap);
    let mut raw = Vec::new();
    limited
        .read_to_end(&mut raw)
        .map_err(|_| DecompressError::CorruptStream)?;

    #[cfg(feature = "performance-probe")]
    crate::performance::decoded(raw.len());
    if raw.len() > effective_limit {
        return Err(DecompressError::LimitExceeded);
    }
    String::from_utf8(raw).map_err(|_| DecompressError::InvalidUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_head_tail_preserves_utf8_boundaries_and_byte_budget() {
        let chunk = "中🦀文";
        let text = chunk.repeat(600);
        let limit = 4096;
        let (out, dropped) = truncate_head_tail(&text, limit);
        assert!(out.len() <= limit);
        assert!(out.contains(TRUNCATION_MARKER));
        assert_eq!(
            u64::try_from(text.len() - (out.len() - TRUNCATION_MARKER.len())).unwrap_or(0),
            dropped
        );
    }

    #[test]
    fn extract_inline_raster_media_accepts_valid_and_rejects_svg_or_fake_magic() {
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[1_u8; 64]].concat();
        let png_b64 = STANDARD.encode(&png);
        let svg_b64 = STANDARD.encode(b"<svg><script>alert(1)</script></svg>");
        let fake_png_b64 = STANDARD.encode(b"<svg>fake-png-payload-not-png</svg>");

        let input = format!(
            "ok: DATA:IMAGE/PNG;BASE64,{png_b64} svg: data:image/svg+xml;base64,{svg_b64} fake: data:image/png;base64,{fake_png_b64}"
        );
        let (rewritten, media) = extract_inline_raster_media(&input, 64);
        assert_eq!(media.len(), 1);
        assert!(media[0].meta.blob_id.starts_with("cm-"));
        assert_eq!(media[0].meta.media_type, "image/png");
        assert!(rewritten.contains(&format!("[auriga-blob:{}", media[0].meta.blob_id)));
        assert!(rewritten.contains(&format!("data:image/svg+xml;base64,{svg_b64}")));
        assert!(rewritten.contains(&format!("data:image/png;base64,{fake_png_b64}")));
    }

    #[test]
    fn compute_effective_decompress_limit_respects_l0_and_hard_cap() {
        assert_eq!(
            compute_effective_decompress_limit(
                TimelineItemKind::ToolCall,
                32768,
                Some(32768),
                4096
            ),
            4096
        );
        assert_eq!(
            compute_effective_decompress_limit(
                TimelineItemKind::AssistantMessage,
                32768,
                Some(32768),
                4096
            ),
            32768
        );
        assert_eq!(
            compute_effective_decompress_limit(
                TimelineItemKind::AssistantMessage,
                32768,
                Some(99999),
                4096
            ),
            4096
        );
    }

    #[test]
    fn build_cold_compacted_preview_preserves_utf8_and_replaces_offload_marker() {
        let long_text = format!("START-中文🦀-{}", "中🦀文".repeat(600));
        let compacted = build_cold_compacted_preview(&long_text, COMPACT_PREVIEW_MAX_BYTES);
        assert!(compacted.len() <= COMPACT_PREVIEW_MAX_BYTES);
        assert!(compacted.contains(COLD_COMPACT_MARKER));
        assert!(compacted.starts_with("START-中文🦀-"));

        let offloaded_preview = build_compact_preview(&long_text, COMPACT_PREVIEW_MAX_BYTES);
        assert!(offloaded_preview.contains(OFFLOAD_PREVIEW_MARKER));
        let from_offload =
            build_cold_compacted_preview(&offloaded_preview, COMPACT_PREVIEW_MAX_BYTES);
        assert!(from_offload.len() <= COMPACT_PREVIEW_MAX_BYTES);
        assert!(from_offload.contains(COLD_COMPACT_MARKER));
        assert!(!from_offload.contains(OFFLOAD_PREVIEW_MARKER));
    }

    #[test]
    fn bound_plan_checklist_payload_clamps_items_multibyte_and_json_budget() {
        use auriga_protocol::PlanChecklistItemStatus;

        let bounded = bound_plan_checklist_payload(PlanChecklistPayload {
            title: Some("标题🦀".repeat(200)),
            items: (0..90)
                .map(|i| PlanChecklistItem {
                    id: format!("step-{i}-{}", "a".repeat(80)),
                    text: "正文🦀测试".repeat(200),
                    status: PlanChecklistItemStatus::Pending,
                })
                .collect(),
        });
        assert!(
            bounded
                .title
                .as_ref()
                .is_some_and(|t| t.len() <= MAX_PLAN_CHECKLIST_TITLE_BYTES)
        );
        assert!(bounded.items.len() <= MAX_PLAN_CHECKLIST_ITEMS);
        for item in &bounded.items {
            assert!(item.id.len() <= MAX_PLAN_CHECKLIST_ITEM_ID_BYTES);
            assert!(item.text.len() <= MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES);
        }
        assert!(
            serde_json::to_vec(&bounded).expect("serialize").len()
                <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES
        );
    }
}
