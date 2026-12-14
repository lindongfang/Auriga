//! `blobs/` 大载荷原子写入、路径防穿越校验、区间只读与安全清理。

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::error::TranscriptError;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 严格校验 `blob_id` 合法性（仅允许 `16..=64` 位 ASCII 小写字母、数字或连字符 `-`）。
///
/// 从源头彻底拦截 `..`、`/`、`\`、`:`、空字节等任何路径穿越或盘符伪造输入。
///
/// # Errors
///
/// 格式不合法时返回 [`TranscriptError::InvalidBlobId`]。
pub fn validate_blob_id(blob_id: &str) -> Result<(), TranscriptError> {
    if !auriga_protocol::sideband::is_valid_blob_id(blob_id) {
        return Err(TranscriptError::InvalidBlobId);
    }
    Ok(())
}

/// 判断 `blob_id` 是否属于内部保留前缀（`cm-` 内联媒体、`tz-` 压缩文本或 `df-` 只读 Diff）。
///
/// 上行临时暂存入口必须拒绝此类前缀，避免外部客户端抢占或污染内部 CAS 对象。
#[must_use]
pub fn is_reserved_internal_blob_id(blob_id: &str) -> bool {
    blob_id.starts_with("cm-") || blob_id.starts_with("tz-") || blob_id.starts_with("df-")
}

/// 校验并计算合法 `blob_id` 在 `blobs_dir` 下的两级分片物理文件路径（`blobs_dir/<prefix>/<blob_id>`）。
///
/// # Errors
///
/// `blob_id` 不满足 `16..=64` 位 ASCII 小写字母、数字或连字符规则时返回 [`TranscriptError::InvalidBlobId`]。
pub fn blob_file_path(blobs_dir: &Path, blob_id: &str) -> Result<PathBuf, TranscriptError> {
    validate_blob_id(blob_id)?;
    let prefix = &blob_id[..2];
    Ok(blobs_dir.join(prefix).join(blob_id))
}

/// 将字节载荷经临时文件 `sync_all()` + 原子 `rename` 落盘，返回 `(sha256_hex, byte_len)`。
pub(crate) fn write_blob_atomic(
    blobs_dir: &Path,
    blob_id: &str,
    data: &[u8],
) -> Result<(String, u64), TranscriptError> {
    let target_path = blob_file_path(blobs_dir, blob_id)?;
    let Some(parent_dir) = target_path.parent() else {
        return Err(TranscriptError::InvalidBlobId);
    };
    fs::create_dir_all(parent_dir).map_err(|err| TranscriptError::io("创建 Blob 分片目录", err))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = blobs_dir.join(format!(".tmp-{}-{seq}", std::process::id()));

    let mut hasher = Sha256::new();
    hasher.update(data);
    let sha256_hex = format!("{:x}", hasher.finalize());
    let byte_len = u64::try_from(data.len()).map_err(|_| TranscriptError::InvalidArgument {
        context: "Blob 长度超出 u64 范围",
    })?;

    let write_res = (|| -> Result<(), TranscriptError> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|err| TranscriptError::io("创建临时 Blob 文件", err))?;
        file.write_all(data)
            .map_err(|err| TranscriptError::io("写入临时 Blob 内容", err))?;
        #[cfg(feature = "performance-probe")]
        crate::performance::written(blob_id, byte_len);
        file.sync_all()
            .map_err(|err| TranscriptError::io("刷盘同步临时 Blob", err))?;
        drop(file);
        // 数据文件先于 SQL 提交发布，崩溃窗口由独立的空标记覆盖。重启只复核已标记对象。
        let marker = blobs_dir.join(format!(".publishing-{blob_id}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
        {
            Ok(f) => f
                .sync_all()
                .map_err(|err| TranscriptError::io("同步发布标记", err))?,
            Err(err)
                if err.kind() == std::io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 0) => {
            }
            Err(err) => return Err(TranscriptError::io("创建发布标记", err)),
        }
        fs::rename(&tmp_path, &target_path)
            .map_err(|err| TranscriptError::io("原子重命名 Blob 文件", err))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok((sha256_hex, byte_len))
}

/// 按起始偏移量与最大字节数只读读取合法 `Blob` 切片。
pub(crate) fn read_blob_slice(
    blobs_dir: &Path,
    blob_id: &str,
    offset: u64,
    max_len: usize,
) -> Result<Vec<u8>, TranscriptError> {
    validate_blob_id(blob_id)?;
    let mut file = match auriga_platform::fs::open_sharded_file(blobs_dir, &blob_id[..2], blob_id) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(TranscriptError::BlobNotFound);
        }
        Err(err) => return Err(TranscriptError::io("打开 Blob 文件", err)),
    };
    file.seek(SeekFrom::Start(offset))
        .map_err(|err| TranscriptError::io("定位 Blob 偏移", err))?;
    let mut out = Vec::new();
    file.take(u64::try_from(max_len).unwrap_or(u64::MAX))
        .read_to_end(&mut out)
        .map_err(|err| TranscriptError::io("读取 Blob 切片", err))?;
    Ok(out)
}

/// 删除单个合法 `Blob` 文件（不存在视为幂等已删除）。
pub(crate) fn remove_blob_file(blobs_dir: &Path, blob_id: &str) -> Result<(), TranscriptError> {
    let target_path = blob_file_path(blobs_dir, blob_id)?;
    let _guard = match auriga_platform::fs::open_sharded_file(blobs_dir, &blob_id[..2], blob_id) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(TranscriptError::io("复核回收对象", err)),
    };
    match fs::remove_file(&target_path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(TranscriptError::io("删除 Blob 文件", err)),
    }
}

/// 清理 `blobs/` 根目录下修改时间早于 `now_ms - grace` 的孤儿 `.tmp-*` 临时文件。
pub(crate) fn remove_stale_orphan_tmps(blobs_dir: &Path, now_ms: i64, grace: Duration) -> usize {
    let Ok(entries) = fs::read_dir(blobs_dir) else {
        return 0;
    };
    let cutoff = now_ms.saturating_sub(i64::try_from(grace.as_millis()).unwrap_or(i64::MAX));
    let mut removed = 0_usize;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if !name.starts_with(".tmp-") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let mtime_ms = modified
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        if mtime_ms <= cutoff && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}
