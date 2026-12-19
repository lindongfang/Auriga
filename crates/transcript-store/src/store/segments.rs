//! 每段独立寻址。普通追加只打开末段，过程窗口滑动时合并已保留的全部段。
use super::{
    BatchWriteTracker, COMPACT_PREVIEW_MAX_BYTES, CasBlobWriteSpec, Connection, DeltaMergeMode,
    ExistingAnchorRow, Path, PendingAnchor, TimelineDelta, TranscriptError, TranscriptStoreConfig,
    build_compact_preview, decompress_tz_blob_bounded, ensure_cas_blob_persisted,
    is_truncatable_kind, offload_text_if_needed, params, sha256_hex,
};
use auriga_protocol::HISTORY_DETAIL_BYTES as SIZE;

fn corrupt() -> TranscriptError {
    TranscriptError::CorruptDatabase {
        reason: "分段正文校验失败".into(),
    }
}

pub(super) fn is_segment(id: &str) -> bool {
    id.starts_with("tz-seg-")
}

pub(super) fn read_piece(dir: &Path, id: &str, len: usize) -> Result<String, TranscriptError> {
    if !is_segment(id) || !(1..=SIZE).contains(&len) {
        return Err(corrupt());
    }
    let text = decompress_tz_blob_bounded(dir, id, len).map_err(|_| corrupt())?;
    if text.len() != len || id != format!("tz-seg-{}", &sha256_hex(text.as_bytes())[..32]) {
        return Err(corrupt());
    }
    Ok(text)
}

pub(super) fn read_all(
    db: &Connection,
    dir: &Path,
    root: &str,
    generation: &str,
    anchor: i64,
    expected: u64,
    last: &str,
) -> Result<String, TranscriptError> {
    let mut stmt = db
        .prepare(
            "SELECT s.byte_offset,s.byte_len,s.blob_id FROM history_segments s
        JOIN session_blob_refs r USING(root_session_id,blob_id) JOIN blobs b USING(blob_id)
        WHERE s.root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='text'
        AND b.storage_kind='offload_text' AND b.compression='zstd' AND b.is_ephemeral=0
        AND b.raw_byte_len=s.byte_len AND b.blob_id='tz-seg-' || substr(b.sha256_hex,1,32)
        ORDER BY byte_offset",
        )
        .map_err(|_| corrupt())?;
    let mut rows = stmt
        .query(params![root, generation, anchor])
        .map_err(|_| corrupt())?;
    let mut text = String::new();
    let mut tail = None;
    while let Some(r) = rows.next().map_err(|_| corrupt())? {
        let offset: usize =
            usize::try_from(r.get::<_, i64>(0).map_err(|_| corrupt())?).map_err(|_| corrupt())?;
        let len: usize =
            usize::try_from(r.get::<_, i64>(1).map_err(|_| corrupt())?).map_err(|_| corrupt())?;
        let id: String = r.get(2).map_err(|_| corrupt())?;
        if offset != text.len() || offset.saturating_add(len) as u64 > expected {
            return Err(corrupt());
        }
        text.push_str(&read_piece(dir, &id, len)?);
        tail = Some(id);
    }
    if text.len() as u64 != expected || tail.as_deref() != Some(last) {
        return Err(corrupt());
    }
    Ok(text)
}

#[derive(Default)]
pub(super) struct Prefix {
    bytes: usize,
    preview: String,
    last: Option<String>,
}

pub(super) fn detach_text(
    tx: &Connection,
    root: &str,
    generation: &str,
    anchor: i64,
    obsolete: &mut super::HashSet<(String, String)>,
) -> Result<(), TranscriptError> {
    let mut stmt = tx
        .prepare(
            "DELETE FROM history_segments WHERE root_session_id=?1 AND generation=?2
         AND anchor_seq=?3 AND field='text' RETURNING blob_id",
        )
        .map_err(|e| TranscriptError::sqlite("撤销正文分段", e))?;
    let mut rows = stmt
        .query(params![root, generation, anchor])
        .map_err(|_| corrupt())?;
    while let Some(row) = rows.next().map_err(|_| corrupt())? {
        obsolete.insert((root.to_owned(), row.get(0).map_err(|_| corrupt())?));
    }
    Ok(())
}

fn prepare(
    tx: &Connection,
    dir: &Path,
    config: &TranscriptStoreConfig,
    item: &PendingAnchor,
    old: &mut Option<ExistingAnchorRow>,
    tracker: &mut BatchWriteTracker,
) -> Result<Prefix, TranscriptError> {
    let mut prefix = Prefix::default();
    let Some(old) = old.as_mut() else {
        return Ok(prefix);
    };
    let Some(id) = old.payload_blob_id.as_deref().filter(|v| is_segment(v)) else {
        return Ok(prefix);
    };
    let anchor = i64::try_from(item.anchor_seq).map_err(|_| corrupt())?;
    let key = params![item.root_session_id, item.generation_token, anchor];
    let replace = item.merge_mode == DeltaMergeMode::Replace;
    let size = usize::try_from(old.payload_raw_bytes).map_err(|_| corrupt())?;
    // 窗口滑动可能改变任意尾段。必须先验证整个保留窗口，再撤下本锚点的引用。
    let sliding = is_truncatable_kind(item.item_kind)
        && (old.truncated_bytes > 0
            || size.saturating_add(item.text.len()) > config.max_item_persist_bytes);
    if replace || sliding {
        if !replace {
            if size > config.max_decompress_bytes {
                return Err(corrupt());
            }
            old.restored_text = Some(read_all(
                tx,
                dir,
                &item.root_session_id,
                &item.generation_token,
                anchor,
                size as u64,
                id,
            )?);
            old.payload_blob_id = None;
        }
        detach_text(
            tx,
            &item.root_session_id,
            &item.generation_token,
            anchor,
            &mut tracker.obsolete_tz_candidates,
        )?;
        return Ok(prefix);
    }
    let (offset,len,tail):(i64,i64,String)=tx.query_row(
        "SELECT byte_offset,byte_len,blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='text' ORDER BY byte_offset DESC LIMIT 1",
        key,|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|corrupt())?;
    let offset = usize::try_from(offset).map_err(|_| corrupt())?;
    let len = usize::try_from(len).map_err(|_| corrupt())?;
    if tail != id || i64::try_from(offset.saturating_add(len)).ok() != Some(old.payload_raw_bytes) {
        return Err(corrupt());
    }
    let last = read_piece(dir, id, len)?;
    let mut delta: TimelineDelta =
        serde_json::from_str(&old.payload_json).map_err(|_| corrupt())?;
    prefix.preview = delta.text_delta.take().unwrap_or_default();
    if len >= SIZE - 3 {
        prefix.bytes = offset + len;
        prefix.last = Some(tail);
    } else {
        prefix.bytes = offset;
        delta.text_delta = Some(last);
        tx.execute("DELETE FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='text' AND byte_offset=?4",
         params![item.root_session_id,item.generation_token,anchor,i64::try_from(offset).map_err(|_|corrupt())?]).map_err(|_|corrupt())?;
        tracker
            .obsolete_tz_candidates
            .insert((item.root_session_id.clone(), tail));
    }
    old.payload_blob_id = None;
    old.payload_json = serde_json::to_string(&delta).map_err(|_| corrupt())?;
    Ok(prefix)
}

#[derive(Clone, Copy)]
struct Key<'a> {
    root_session_id: &'a str,
    generation_token: &'a str,
    anchor_seq: u64,
}
impl<'a> From<&'a PendingAnchor> for Key<'a> {
    fn from(a: &'a PendingAnchor) -> Self {
        Self {
            root_session_id: &a.root_session_id,
            generation_token: &a.generation_token,
            anchor_seq: a.anchor_seq,
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn write_piece(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: Key<'_>,
    prefix: &mut Prefix,
    field: &str,
    piece: &str,
) -> Result<(), TranscriptError> {
    let digest = sha256_hex(piece.as_bytes());
    let id = format!("tz-seg-{}", &digest[..32]);
    ensure_cas_blob_persisted(
        tx,
        dir,
        tracker,
        CasBlobWriteSpec {
            blob_id: &id,
            root_session_id: item.root_session_id,
            media_type: "text/plain; charset=utf-8",
            storage_kind: "offload_text",
            compression: "zstd",
            raw_bytes: piece.as_bytes(),
            raw_sha256_hex: &digest,
            zstd_level: config.zstd_compression_level,
        },
    )?;
    tx.execute(
        "INSERT INTO history_segments VALUES (?1,?2,?3,?7,?4,?5,?6)",
        params![
            item.root_session_id,
            item.generation_token,
            i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
            i64::try_from(prefix.bytes).map_err(|_| corrupt())?,
            i64::try_from(piece.len()).map_err(|_| corrupt())?,
            id,
            field
        ],
    )
    .map_err(|e| TranscriptError::sqlite("登记正文分段", e))?;
    prefix.bytes += piece.len();
    prefix.last = Some(id);

    Ok(())
}

// 窗口内最多保留一个未完成字符，校验失败会撤销此前所有引用与新文件。
fn stream_utf8(
    mut reader: impl std::io::Read,
    expected: u64,
    digest: &str,
    mut emit: impl FnMut(&str) -> Result<(), TranscriptError>,
) -> Result<(), TranscriptError> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; SIZE];
    let mut n = 0;
    let mut bytes = 0u64;
    loop {
        let got = reader.read(&mut buf[n..]).map_err(|_| corrupt())?;
        hash.update(&buf[n..n + got]);
        n += got;
        bytes = bytes
            .checked_add(got as u64)
            .filter(|size| *size <= expected)
            .ok_or_else(corrupt)?;
        if n < SIZE && got > 0 {
            continue;
        }
        let end = match std::str::from_utf8(&buf[..n]) {
            Ok(_) => n,
            Err(e) if got > 0 && e.error_len().is_none() => e.valid_up_to(),
            Err(_) => return Err(corrupt()),
        };
        if end > 0 {
            emit(std::str::from_utf8(&buf[..end]).map_err(|_| corrupt())?)?;
        }
        if got == 0 {
            break;
        }
        buf.copy_within(end..n, 0);
        n -= end;
    }
    if bytes != expected || format!("{:x}", hash.finalize()) != digest {
        return Err(corrupt());
    }
    Ok(())
}

pub(super) fn verified_source(
    tx: &Connection,
    root: &str,
    id: &str,
    kind: &str,
    bytes: u64,
) -> Result<String, TranscriptError> {
    tx.query_row("SELECT sha256_hex FROM blobs b JOIN session_blob_refs r USING(blob_id) WHERE r.root_session_id=?1 AND b.blob_id=?2 AND b.storage_kind=?3 AND b.raw_byte_len=?4 AND b.is_ephemeral=0 AND b.compression=?5",
    params![root,id,kind,i64::try_from(bytes).map_err(|_|corrupt())?,if kind=="diff"{"none"}else{"zstd"}],|r|r.get(0)).map_err(|_|corrupt())
}

pub(super) fn convert_legacy(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
    old: &mut Option<ExistingAnchorRow>,
) -> Result<Prefix, TranscriptError> {
    let Some(row) = old.as_mut() else {
        return Ok(Prefix::default());
    };
    let Some(id) = row.payload_blob_id.as_deref() else {
        return Ok(Prefix::default());
    };
    if is_segment(id) {
        return prepare(tx, dir, config, item, old, tracker);
    }
    if item.merge_mode == DeltaMergeMode::Replace {
        return Ok(Prefix::default());
    }
    if !id.starts_with("tz-") {
        return Err(corrupt());
    }
    let size = u64::try_from(row.payload_raw_bytes).map_err(|_| corrupt())?;
    let digest = verified_source(tx, &item.root_session_id, id, "offload_text", size)?;
    if is_truncatable_kind(item.item_kind) || size < SIZE as u64 {
        if size == 0
            || (is_truncatable_kind(item.item_kind) && size > config.max_decompress_bytes as u64)
        {
            return Err(corrupt());
        }
        let text =
            decompress_tz_blob_bounded(dir, id, usize::try_from(size).map_err(|_| corrupt())?)
                .map_err(|_| corrupt())?;
        if text.len() as u64 != size || sha256_hex(text.as_bytes()) != digest {
            return Err(corrupt());
        }
        row.restored_text = Some(text);
        return Ok(Prefix::default());
    }
    let file = auriga_platform::fs::open_sharded_file(dir, &id[..2], id).map_err(|_| corrupt())?;
    let decoder = zstd::stream::Decoder::new(file).map_err(|_| corrupt())?;
    let mut delta: TimelineDelta =
        serde_json::from_str(&row.payload_json).map_err(|_| corrupt())?;
    let mut prefix = Prefix {
        preview: delta.text_delta.take().unwrap_or_default(),
        ..Prefix::default()
    };
    stream_utf8(decoder, size, &digest, |piece| {
        if piece.len() < SIZE - 3 {
            delta.text_delta = Some(piece.to_owned());
            Ok(())
        } else {
            write_piece(
                tx,
                dir,
                config,
                tracker,
                item.into(),
                &mut prefix,
                "text",
                piece,
            )
        }
    })?;
    tracker
        .obsolete_tz_candidates
        .insert((item.root_session_id.clone(), id.to_owned()));
    row.payload_blob_id = None;
    row.payload_json = serde_json::to_string(&delta).map_err(|_| corrupt())?;
    Ok(prefix)
}

pub(super) fn diff(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
) -> Result<(), TranscriptError> {
    let Some(diff) = item.file_diff.as_ref() else {
        return Ok(());
    };
    write_diff(tx, dir, config, tracker, item.into(), diff)
}

fn write_diff(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: Key<'_>,
    diff: &auriga_protocol::FileDiffPayload,
) -> Result<(), TranscriptError> {
    let mut stmt=tx.prepare("DELETE FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='diff_text' RETURNING blob_id").map_err(|_|corrupt())?;
    let mut rows = stmt
        .query(params![
            item.root_session_id,
            item.generation_token,
            i64::try_from(item.anchor_seq).map_err(|_| corrupt())?
        ])
        .map_err(|_| corrupt())?;
    while let Some(row) = rows.next().map_err(|_| corrupt())? {
        tracker.obsolete_tz_candidates.insert((
            item.root_session_id.to_owned(),
            row.get(0).map_err(|_| corrupt())?,
        ));
    }
    let mut prefix = Prefix::default();
    for f in &diff.files {
        let mut emit = |piece: &str| {
            write_piece(
                tx,
                dir,
                config,
                tracker,
                item,
                &mut prefix,
                "diff_text",
                piece,
            )
        };
        if let Some(id) = f.diff_blob_id.as_deref() {
            if !id.starts_with("df-") {
                return Err(corrupt());
            }
            let digest = verified_source(tx, item.root_session_id, id, "diff", f.byte_len)?;
            let file =
                auriga_platform::fs::open_sharded_file(dir, &id[..2], id).map_err(|_| corrupt())?;
            stream_utf8(file, f.byte_len, &digest, emit)?;
        } else if !f.truncated && !f.preview.is_empty() {
            stream_utf8(
                f.preview.as_bytes(),
                f.preview.len() as u64,
                &sha256_hex(f.preview.as_bytes()),
                &mut emit,
            )?;
        }
    }
    Ok(())
}

pub(super) fn store(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
    mut prefix: Prefix,
    text: String,
) -> Result<(String, Option<String>, u64), TranscriptError> {
    if prefix.bytes == 0 && text.len() < SIZE {
        return offload_text_if_needed(tx, dir, config, tracker, &item.root_session_id, text);
    }
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (piece, next) = rest.split_at(rest.floor_char_boundary(SIZE.min(rest.len())));
        write_piece(
            tx,
            dir,
            config,
            tracker,
            item.into(),
            &mut prefix,
            "text",
            piece,
        )?;
        rest = next;
    }
    let preview = if prefix.preview.is_empty() {
        build_compact_preview(&text, COMPACT_PREVIEW_MAX_BYTES)
    } else {
        let appended = &item.text;
        let start =
            appended.ceil_char_boundary(appended.len().saturating_sub(COMPACT_PREVIEW_MAX_BYTES));
        prefix.preview.push_str(&appended[start..]);
        build_compact_preview(&prefix.preview, COMPACT_PREVIEW_MAX_BYTES)
    };
    Ok((preview, prefix.last, prefix.bytes as u64))
}

// 历史库按行转段，每行独立提交。损坏行保留原引用，详情校验失败，其他行继续可读。
pub(super) fn upgrade(
    conn: &mut Connection,
    dir: &Path,
    config: &TranscriptStoreConfig,
) -> Result<(), TranscriptError> {
    use rusqlite::OptionalExtension;
    let mut cursor = 0i64;
    loop {
        let row=conn.query_row("SELECT rowid,root_session_id,generation,anchor_seq,payload_blob_id,payload_raw_bytes,file_diff_json
            FROM transcript_events e WHERE rowid>?1 AND
            ((payload_blob_id GLOB 'tz-*' AND payload_blob_id NOT GLOB 'tz-seg-*' AND payload_raw_bytes>?2)
              OR (file_diff_json IS NOT NULL AND NOT EXISTS(SELECT 1 FROM history_segments s WHERE
              s.root_session_id=e.root_session_id AND s.generation=e.generation AND s.anchor_seq=e.anchor_seq AND s.field='diff_text')))
            ORDER BY rowid LIMIT 1",params![cursor, i64::try_from(SIZE).map_err(|_| corrupt())?],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,i64>(5)?,r.get::<_,Option<String>>(6)?))).optional().map_err(|e|TranscriptError::sqlite("查找旧正文",e))?;
        let Some((id, root, generation, anchor_seq, blob, size, diff)) = row else {
            return Ok(());
        };
        cursor = id;
        let size = u64::try_from(size).map_err(|_| corrupt())?;
        let anchor_seq = u64::try_from(anchor_seq).map_err(|_| corrupt())?;
        let key = Key {
            root_session_id: &root,
            generation_token: &generation,
            anchor_seq,
        };
        let mut tracker = BatchWriteTracker {
            now_ms: super::now_unix_ms(),
            newly_written_files: vec![],
            obsolete_tz_candidates: super::HashSet::new(),
        };
        let tx = conn
            .transaction()
            .map_err(|e| TranscriptError::sqlite("开始旧正文转段", e))?;
        let result = (|| {
            if let Some(id) =
                blob.filter(|b| b.starts_with("tz-") && !is_segment(b) && size > SIZE as u64)
            {
                let digest = verified_source(&tx, &root, &id, "offload_text", size)?;
                let file = auriga_platform::fs::open_sharded_file(dir, &id[..2], &id)
                    .map_err(|_| corrupt())?;
                let decoder = zstd::stream::Decoder::new(file).map_err(|_| corrupt())?;
                let mut prefix = Prefix::default();
                stream_utf8(decoder, size, &digest, |piece| {
                    write_piece(
                        &tx,
                        dir,
                        config,
                        &mut tracker,
                        key,
                        &mut prefix,
                        "text",
                        piece,
                    )
                })?;
                tx.execute(
                    "UPDATE transcript_events SET payload_blob_id=?2 WHERE rowid=?1",
                    params![cursor, prefix.last],
                )
                .map_err(|e| TranscriptError::sqlite("替换旧正文引用", e))?;
                tracker.obsolete_tz_candidates.insert((root.clone(), id));
            }
            if let Some(json) = diff {
                let payload = serde_json::from_str(&json).map_err(|_| corrupt())?;
                write_diff(&tx, dir, config, &mut tracker, key, &payload)?;
            }
            let stale = super::cleanup_obsolete_tz_refs(&tx, &tracker.obsolete_tz_candidates)?;
            tx.commit()
                .map_err(|e| TranscriptError::sqlite("提交旧正文转段", e))?;
            Ok::<_, TranscriptError>(stale)
        })();
        match result {
            Ok(stale) => {
                for id in tracker.newly_written_files {
                    super::confirm_publication(dir, &id);
                }
                for id in stale {
                    let _ = super::remove_blob_file(dir, &id);
                }
            }
            Err(err) => {
                for id in tracker.newly_written_files {
                    if super::remove_blob_file(dir, &id).is_ok() {
                        super::confirm_publication(dir, &id);
                    }
                }
                if !matches!(err, TranscriptError::CorruptDatabase { .. }) {
                    return Err(err);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trns_035_stream_checks_utf8_size_and_digest() -> Result<(), TranscriptError> {
        let text = format!("{}中🙂{}", "a".repeat(SIZE - 1), "🚆".repeat(SIZE));
        let digest = sha256_hex(text.as_bytes());
        let mut out = String::new();
        stream_utf8(text.as_bytes(), text.len() as u64, &digest, |part| {
            assert!(part.len() <= SIZE);
            out.push_str(part);
            Ok(())
        })?;
        assert_eq!(out, text);
        assert!(stream_utf8(text.as_bytes(), text.len() as u64 - 1, &digest, |_| Ok(())).is_err());
        assert!(stream_utf8(text.as_bytes(), text.len() as u64, "bad", |_| Ok(())).is_err());
        Ok(())
    }
}
