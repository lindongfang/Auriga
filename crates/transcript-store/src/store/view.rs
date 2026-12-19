//! 固定边界的只读事务。位置属于上层连接，数据库仅接受复合键。
use super::{
    Connection, StoredTimelineItem, TranscriptError as Error, TranscriptStore, decode_turn_row,
    decompress_tz_blob_bounded, map_turn_raw_row, params, segments,
};
use auriga_protocol::{
    HISTORY_DETAIL_BYTES as SIZE, HistoryDetailParams, HistoryField, HistoryScopeRange,
    HistoryStatus, TimelineGeneration, TimelineItemKind,
};
use rusqlite::OptionalExtension;
use std::path::PathBuf;

pub struct ReadView {
    db: Connection,
    dir: PathBuf,
    pub root: String,
    pub generation: TimelineGeneration,
    pub boundary: u64,
    pub gap: bool,
}
fn failed(e: rusqlite::Error) -> Error {
    Error::sqlite("读取固定历史边界", e)
}
fn stale() -> Error {
    Error::InvalidArgument {
        context: "历史位置已失效",
    }
}

impl TranscriptStore {
    /// # Errors
    /// 展示库不可用或代际改变。
    pub fn history_view(&self, root: &str) -> Result<Option<ReadView>, Error> {
        let db = crate::connection::reader(&self.db_path).map_err(failed)?;
        db.execute_batch("BEGIN").map_err(failed)?;
        let point=db.query_row("SELECT generation,last_event_seq,has_write_gap FROM transcript_sessions WHERE root_session_id=?1",[root],
      |r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,bool>(2)?))).optional().map_err(failed)?;
        let Some((token, boundary, gap)) = point else {
            return Ok(None);
        };
        let generation = TimelineGeneration::decode_token(&token).ok_or_else(stale)?;
        Ok(Some(ReadView {
            db,
            dir: self.blobs_dir.clone(),
            root: root.to_owned(),
            generation,
            boundary: u64::try_from(boundary).map_err(|_| stale())?,
            gap: gap
                || self
                    .write_failure(root)
                    .is_some_and(|g| g.generation == token),
        }))
    }
    #[must_use]
    pub fn history_pressure(&self) -> bool {
        std::fs::metadata(self.db_path.with_extension("db-wal"))
            .is_ok_and(|m| m.len() > 128 * 1024 * 1024)
    }
}

const COLUMNS:&str="SELECT te.anchor_seq, te.event_seq, te.turn_index, te.item_kind, te.merge_mode, te.is_complete,
 te.payload_json, te.approval_card_json, te.subagent_session_id, te.delegation_json,
 te.payload_blob_id, te.payload_raw_bytes, te.truncated_bytes, te.extracted_blobs_json,
 b.raw_byte_len, te.compacted_at_ms, te.file_diff_json, te.usage_json, te.created_at_ms
 FROM transcript_events te LEFT JOIN blobs b ON b.blob_id = te.payload_blob_id
 WHERE te.root_session_id = ?1 AND te.generation = ?2 AND te.subagent_session_id = ?3";

pub type Position = (u32, i64);
impl ReadView {
    /// 完成后立即释放 WAL 读锁，仅保留用于交付复验的绑定信息。
    pub fn release(&self) {
        let _ = self.db.execute_batch("ROLLBACK");
    }
    #[must_use]
    pub fn released(&self) -> bool {
        self.db.is_autocommit()
    }

    /// # Errors
    /// 无法验证当前范围。
    pub fn required(&self, scope: Option<&str>, after: u64) -> Result<HistoryScopeRange, Error> {
        let (start,end)=self.db.query_row("SELECT MIN(CASE WHEN event_seq>?4 THEN turn_index END),MAX(turn_index) FROM transcript_events WHERE root_session_id=?1 AND generation=?2 AND subagent_session_id=?3",
    params![self.root,self.generation.encode_token(),scope.unwrap_or_default(),i64::try_from(after).map_err(|_|stale())?],|r|Ok((r.get::<_,Option<u32>>(0)?,r.get::<_,Option<u32>>(1)?))).map_err(failed)?;
        Ok(HistoryScopeRange {
            subagent_session_id: scope.map(str::to_owned),
            required_from_turn: start,
            required_through_turn: start.and(end),
        })
    }
    /// # Errors
    /// 键损坏或数据库读失败。回调返回 false 表示保留该行为下一页首行。
    pub fn scan(
        &self,
        scope: Option<&str>,
        forward: bool,
        start: Position,
        range: (u32, u32),
        mut visit: impl FnMut(StoredTimelineItem) -> bool,
    ) -> Result<Option<Position>, Error> {
        let order = if forward {
            ">=(?4,?5) AND turn_index BETWEEN ?6 AND ?7 ORDER BY turn_index,anchor_seq"
        } else {
            "<=(?4,?5) AND turn_index BETWEEN ?6 AND ?7 ORDER BY turn_index DESC,anchor_seq DESC"
        };
        let mut stmt = self
            .db
            .prepare(&format!(
                "{COLUMNS} AND (turn_index,anchor_seq){order} LIMIT 1001"
            ))
            .map_err(failed)?;
        let mut rows = stmt
            .query(params![
                self.root,
                self.generation.encode_token(),
                scope.unwrap_or_default(),
                start.0,
                start.1,
                range.0,
                range.1
            ])
            .map_err(failed)?;
        while let Some(row) = rows.next().map_err(failed)? {
            let raw = map_turn_raw_row(row).map_err(failed)?;
            let pos = (raw.turn_idx, raw.anchor_i64);
            let mut item =
                decode_turn_row(&self.db, raw, &self.dir, 0, &self.root, self.generation)?;
            if item.payload_blob_id.is_none()
                && item.compacted_at_ms.is_none()
                && item.truncated_bytes > 0
            {
                item.payload_raw_bytes = item.text.len() as u64;
            }
            if !visit(item) {
                return Ok(Some(pos));
            }
        }
        Ok(None)
    }
    /// # Errors
    /// 位置、修订或当前引用不匹配。
    pub fn detail(
        &self,
        p: &HistoryDetailParams,
    ) -> Result<(Vec<u8>, Option<u64>, HistoryStatus), Error> {
        Ok(self.pending_detail(p)?.data)
    }

    /// 只解压当前请求段，保留本次交付所需的只读依据。
    ///
    /// # Errors
    /// 请求、引用或内容无效。
    pub fn pending_detail<'a>(
        &'a self,
        p: &'a HistoryDetailParams,
    ) -> Result<PendingDetail<'a>, Error> {
        let (data, blob) = match self.source(p)? {
            Source::Inline(data) => (data, None),
            Source::External(blob) => (blob.read(self, p.offset)?, Some(blob)),
        };
        Ok(PendingDetail {
            view: self,
            request: p,
            data,
            blob,
        })
    }

    fn source(&self, p: &HistoryDetailParams) -> Result<Source, Error> {
        if self.released() || p.session_id != self.root || p.generation != self.generation {
            return Err(stale());
        }
        let anchor = p
            .revision
            .split('-')
            .next()
            .and_then(|v| v.parse::<i64>().ok())
            .ok_or_else(stale)?;
        let sql = format!("{COLUMNS} AND te.anchor_seq=?4");
        let raw = self
            .db
            .query_row(
                &sql,
                params![
                    self.root,
                    self.generation.encode_token(),
                    p.subagent_session_id.as_deref().unwrap_or_default(),
                    anchor
                ],
                map_turn_raw_row,
            )
            .map_err(failed)?;
        let item = decode_turn_row(&self.db, raw, &self.dir, 0, &self.root, self.generation)?;
        if p.subagent_session_id != item.subagent_session_id
            || p.item_key != item.item_key
            || p.revision != item.revision()
            || item.event_seq > self.boundary
        {
            return Err(stale());
        }
        let ref_data = item.display.as_deref();
        let text = match p.field {
            HistoryField::ToolInput => ref_data
                .and_then(|d| d.input.as_deref())
                .ok_or_else(stale)?,
            HistoryField::ToolOutput => ref_data
                .and_then(|d| d.output.as_deref())
                .ok_or_else(stale)?,
            HistoryField::DiffText => {
                let diff = item.file_diff.as_ref().ok_or_else(stale)?;
                for file in &diff.files {
                    if let Some(id) = file.diff_blob_id.as_deref() {
                        segments::verified_source(&self.db, &self.root, id, "diff", file.byte_len)?;
                    }
                }
                return self.piece(anchor, "diff_text", p.offset, diff.total_raw_bytes);
            }
            HistoryField::Message | HistoryField::Reasoning => {
                if (p.field == HistoryField::Reasoning)
                    != (item.kind == TimelineItemKind::ReasoningBlock)
                {
                    return Err(stale());
                }
                if let Some(id) = item.payload_blob_id {
                    if segments::is_segment(&id) {
                        return self.piece(anchor, "text", p.offset, item.payload_raw_bytes);
                    }
                    return self.external(id, 0, item.payload_raw_bytes, item.payload_raw_bytes);
                }
                &item.text
            }
        };
        let (bytes, next, _) = slice(text.as_bytes(), p.offset)?;
        let status = match p.field {
            HistoryField::ToolInput => ref_data.and_then(|d| d.input_loss.as_ref()),
            HistoryField::ToolOutput => ref_data.and_then(|d| d.output_loss.as_ref()),
            _ => None,
        }
        .map_or(HistoryStatus::Complete, |loss| loss.status);
        Ok(Source::Inline((bytes, next, status)))
    }

    fn piece(&self, anchor: i64, field: &str, offset: u64, total: u64) -> Result<Source, Error> {
        let (start, len, id): (i64, i64, String) = self
            .db
            .query_row(
                "SELECT byte_offset, byte_len, blob_id FROM history_segments
                 WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3
                   AND field=?4 AND byte_offset<=?5 ORDER BY byte_offset DESC LIMIT 1",
                params![
                    self.root,
                    self.generation.encode_token(),
                    anchor,
                    field,
                    i64::try_from(offset).map_err(|_| stale())?
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(failed)?;
        let start = u64::try_from(start).map_err(|_| stale())?;
        let len = u64::try_from(len).map_err(|_| stale())?;
        if !segments::is_segment(&id) || offset.checked_sub(start).is_none_or(|n| n >= len) {
            return Err(stale());
        }
        self.external(id, start, len, total)
    }

    fn external(&self, id: String, start: u64, len: u64, total: u64) -> Result<Source, Error> {
        if !(1..=SIZE as u64).contains(&len) || start.checked_add(len).is_none_or(|end| end > total)
        {
            return Err(stale());
        }
        let digest = segments::verified_source(&self.db, &self.root, &id, "offload_text", len)?;
        crate::validate_blob_id(&id)?;
        let metadata = auriga_platform::fs::open_sharded_file(&self.dir, &id[..2], &id)
            .and_then(|file| file.metadata())
            .map_err(|_| stale())?;
        Ok(Source::External(DetailBlob {
            id,
            digest,
            disk_len: metadata.len(),
            modified: metadata.modified().map_err(|_| stale())?,
            start,
            len,
            total,
        }))
    }
}

type DetailData = (Vec<u8>, Option<u64>, HistoryStatus);

enum Source {
    Inline(DetailData),
    External(DetailBlob),
}

#[derive(PartialEq)]
struct DetailBlob {
    id: String,
    digest: String,
    disk_len: u64,
    modified: std::time::SystemTime,
    start: u64,
    len: u64,
    total: u64,
}

impl DetailBlob {
    fn read(&self, view: &ReadView, offset: u64) -> Result<DetailData, Error> {
        let text = decompress_tz_blob_bounded(
            &view.dir,
            &self.id,
            usize::try_from(self.len).map_err(|_| stale())?,
        )
        .map_err(|_| stale())?;
        let digest = super::sha256_hex(text.as_bytes());
        if text.len() as u64 != self.len
            || digest != self.digest
            || (segments::is_segment(&self.id) && self.id != format!("tz-seg-{}", &digest[..32]))
        {
            return Err(stale());
        }
        let (bytes, _, _) = slice(
            text.as_bytes(),
            offset.checked_sub(self.start).ok_or_else(stale)?,
        )?;
        let end = self.start + self.len;
        Ok((
            bytes,
            (end < self.total).then_some(end),
            HistoryStatus::Complete,
        ))
    }
}

/// 单次读段结果。在新快照上确认前不向宿主暴露正文或内部对象标识。
pub struct PendingDetail<'a> {
    view: &'a ReadView,
    request: &'a HistoryDetailParams,
    data: DetailData,
    blob: Option<DetailBlob>,
}

impl PendingDetail<'_> {
    /// # Errors
    /// 边界不可用、缺口变化或目标不再匹配。
    pub fn confirm(self, latest: &ReadView) -> Result<DetailData, Error> {
        if self.view.released()
            || latest.dir != self.view.dir
            || latest.boundary < self.view.boundary
            || latest.gap != self.view.gap
            || (latest.gap && latest.boundary != self.view.boundary)
        {
            return Err(stale());
        }
        // 即使水位不动也可能发生冷态折叠或引用回收。只重查目标，不再次解压。
        match (self.blob, latest.source(self.request)?) {
            (None, Source::Inline(data)) if data == self.data => {}
            (Some(original), Source::External(current)) if current == original => {}
            _ => return Err(stale()),
        }
        Ok(self.data)
    }
}
fn slice(bytes: &[u8], offset: u64) -> Result<(Vec<u8>, Option<u64>, HistoryStatus), Error> {
    let begin = usize::try_from(offset).map_err(|_| stale())?;
    if begin >= bytes.len() {
        return Err(stale());
    }
    let end = begin.saturating_add(SIZE).min(bytes.len());
    Ok((
        bytes[begin..end].to_vec(),
        (end < bytes.len()).then_some(end as u64),
        HistoryStatus::Complete,
    ))
}
impl StoredTimelineItem {
    #[must_use]
    pub fn revision(&self) -> String {
        format!(
            "{}-{}-{}",
            self.anchor_seq,
            self.event_seq,
            self.compacted_at_ms.unwrap_or_default()
        )
    }
}
