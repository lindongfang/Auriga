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
/// Which fields in this specific committed row have a Store-owned originals manifest.
/// This is a classification, never proof of permission or permission to deliver bytes.
pub struct FulltextOrigins {
    message: bool,
    input: bool,
    output: bool,
}
impl FulltextOrigins {
    #[must_use]
    pub const fn has(&self, field: HistoryField) -> bool {
        match field {
            HistoryField::Message => self.message,
            HistoryField::ToolInput => self.input,
            HistoryField::ToolOutput => self.output,
            _ => false,
        }
    }
}
impl ReadView {
    /// # Errors
    /// Released view, stale composite identity or damaged ownership evidence.
    pub fn fulltext_origins(&self, item: &StoredTimelineItem) -> Result<FulltextOrigins, Error> {
        if item.root_session_id != self.root || item.generation != self.generation {
            return Err(stale());
        }
        self.fulltext_origins_for_revision(
            item.subagent_session_id.as_deref(),
            &item.item_key,
            &item.revision(),
        )
    }
    /// Resolve an exact Store revision on this view, including the private row check.
    /// # Errors
    /// Missing/contradictory evidence cannot be treated as an ordinary row.
    pub fn fulltext_origins_for_revision(
        &self,
        sub: Option<&str>,
        key: &str,
        revision: &str,
    ) -> Result<FulltextOrigins, Error> {
        if self.released() || key.is_empty() || sub == Some("") || revision.len() > 128 {
            return Err(stale());
        }
        let anchor = revision
            .split('-')
            .next()
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|n| *n > 0)
            .ok_or_else(stale)?;
        let generation = self.generation.encode_token();
        let (event,compacted):(i64,i64)=self.db.query_row("SELECT event_seq,COALESCE(compacted_at_ms,0) FROM transcript_events WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND subagent_session_id=?4 AND json_extract(payload_json,'$.itemKey')=?5",params![self.root,generation,anchor,sub.unwrap_or(""),key],|r|Ok((r.get(0)?,r.get(1)?))).map_err(failed)?;
        if u64::try_from(event).ok().is_none_or(|e| e > self.boundary)
            || revision != format!("{anchor}-{event}-{compacted}")
        {
            return Err(stale());
        }
        let m = segments::originals::load(&self.db, &self.root, &generation, anchor)?;
        Ok(FulltextOrigins {
            message: m.body.is_some(),
            input: m.input.is_some(),
            output: m.output.is_some(),
        })
    }
}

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
        let mut queries = segments::originals::OriginalsQueries::new(&self.db)?;
        while let Some(row) = rows.next().map_err(failed)? {
            let raw = map_turn_raw_row(row).map_err(failed)?;
            let pos = (raw.turn_idx, raw.anchor_i64);
            let mut item = decode_turn_row(
                &self.db,
                &mut queries,
                raw,
                &self.dir,
                0,
                &self.root,
                self.generation,
            )?;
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
        let mut queries = segments::originals::OriginalsQueries::new(&self.db)?;
        let item = decode_turn_row(
            &self.db,
            &mut queries,
            raw,
            &self.dir,
            0,
            &self.root,
            self.generation,
        )?;
        if p.subagent_session_id != item.subagent_session_id
            || p.item_key != item.item_key
            || p.revision != item.revision()
            || item.event_seq > self.boundary
        {
            return Err(stale());
        }
        if let Some(source) = self.original_source(p, &item, anchor)? {
            return Ok(source);
        }
        let ref_data = item.display.as_deref();
        if matches!(p.field, HistoryField::ToolInput | HistoryField::ToolOutput) {
            let former = if p.field == HistoryField::ToolInput {
                ref_data.and_then(|d| d.input_loss.as_ref())
            } else {
                ref_data.and_then(|d| d.output_loss.as_ref())
            };
            // A preview carrying Available is not itself a source if the private manifest went missing.
            if former.is_some_and(|r| {
                matches!(
                    r.status,
                    HistoryStatus::Available | HistoryStatus::ReadFailed
                )
            }) {
                return Err(stale());
            }
        }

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

    fn original_source(
        &self,
        p: &HistoryDetailParams,
        item: &StoredTimelineItem,
        anchor: i64,
    ) -> Result<Option<Source>, Error> {
        let gen_token = self.generation.encode_token();
        let load = || segments::originals::load(&self.db, &self.root, &gen_token, anchor);
        let gap = || {
            Ok(Some(Source::Inline((
                Vec::new(),
                None,
                HistoryStatus::WriteGap,
            ))))
        };
        let (field, total, epoch, latest) = match p.field {
            HistoryField::Message => {
                let Some(body) = load()?.body else {
                    return Ok(None);
                };
                if self.gap {
                    return gap();
                }
                // 只允许已提取并绑定的媒体走清洗后的展示字段，禁止从原文通道读取媒体。
                if body.has_media()
                    && !item.extracted_blobs.is_empty()
                    && item.truncated_bytes == 0
                    && item.compacted_at_ms.is_none()
                {
                    return Ok(None);
                }
                if body.restricted || body.supplied > item.event_seq {
                    return Err(stale());
                }
                ("raw_message", body.bytes, body.epoch, body.supplied)
            }
            HistoryField::ToolInput | HistoryField::ToolOutput => {
                let manifest = load()?;
                let (source, key) = if p.field == HistoryField::ToolInput {
                    (manifest.input, "tool_input")
                } else {
                    (manifest.output, "tool_output")
                };
                let Some(source) = source else {
                    return Ok(None);
                };
                if self.gap {
                    return gap();
                }
                if source.restricted || source.supplied > item.event_seq {
                    return Err(stale());
                }
                (key, source.bytes, source.supplied, source.supplied)
            }
            HistoryField::DiffText | HistoryField::Reasoning => return Ok(None),
        };
        if total == 0 && p.offset == 0 {
            return Ok(Some(Source::Inline((
                Vec::new(),
                None,
                HistoryStatus::Complete,
            ))));
        }
        let src = self.piece(anchor, field, p.offset, total)?;
        let Source::External(blob) = &src else {
            return Err(stale());
        };
        let scope = segments::proofs::Scope {
            root: &self.root,
            generation: &gen_token,
            anchor,
            item: &item.item_key,
            sub: item.subagent_session_id.as_deref(),
        };
        segments::proofs::verify(
            &self.db,
            &scope,
            field,
            epoch,
            latest,
            blob.start,
            blob.len,
            &blob.digest,
            &blob.id,
        )?;
        Ok(Some(src))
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

#[cfg(test)]
mod sc6_tests {
    use super::*;
    use crate::store::{
        GapMap, TranscriptDeltaEntry, TranscriptStoreConfig, apply_batch_tx, merge_into_batch,
    };
    use auriga_protocol::{DeltaMergeMode, TimelineEventStamp};
    fn view(nonempty_indices: bool) -> ReadView {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let generation = TimelineGeneration::new(0x726, 1);
        if nonempty_indices {
            super::segments::originals::sc6_index_fixture(&mut db);
        } else {
            let delta=serde_json::from_value(serde_json::json!({"itemKey":"tool","kind":"tool_call","turnIndex":0,"isComplete":true,"textDelta":"","display":{"input":"","output":""}})).unwrap();
            let mut entries = std::collections::BTreeMap::new();
            merge_into_batch(
                &mut entries,
                TranscriptDeltaEntry {
                    root_session_id: "A".into(),
                    stamp: TimelineEventStamp::try_new_anchor(
                        generation,
                        std::num::NonZeroU64::MIN,
                    )
                    .unwrap(),
                    merge_mode: DeltaMergeMode::Replace,
                    delta,
                },
            );
            apply_batch_tx(
                &mut db,
                std::path::Path::new("\0invalid-memory-only"),
                &TranscriptStoreConfig::default(),
                &GapMap::default(),
                &mut entries.into_values().collect::<Vec<_>>(),
            )
            .unwrap();
        }
        db.execute_batch("BEGIN").unwrap();
        ReadView {
            db,
            dir: "\0invalid-memory-only".into(),
            root: "A".into(),
            generation,
            boundary: 1,
            gap: false,
        }
    }
    fn request(v: &ReadView, field: HistoryField) -> HistoryDetailParams {
        HistoryDetailParams {
            session_id: v.root.clone(),
            generation: v.generation,
            subagent_session_id: None,
            item_key: "tool".into(),
            field,
            revision: "1-1-0".into(),
            offset: 0,
        }
    }
    #[test]
    fn authenticated_origin_is_not_a_wire_claim_and_is_bound_to_exact_item() {
        let mut v = view(false);
        let origins = v
            .fulltext_origins_for_revision(None, "tool", "1-1-0")
            .unwrap();
        for field in [
            HistoryField::Message,
            HistoryField::ToolInput,
            HistoryField::ToolOutput,
        ] {
            assert!(origins.has(field));
        }
        assert!(!origins.has(HistoryField::DiffText));
        assert!(
            v.fulltext_origins_for_revision(None, "tool", "1-2-0")
                .is_err()
        );
        assert!(
            v.fulltext_origins_for_revision(Some("elsewhere"), "tool", "1-1-0")
                .is_err()
        );
        assert!(
            v.fulltext_origins_for_revision(None, "other", "1-1-0")
                .is_err()
        );
        v.gap = true;
        v.db.execute_batch("UPDATE transcript_events SET payload_json=json_remove(payload_json,'$.aurigaOriginalsMask')").unwrap();
        assert!(
            v.fulltext_origins_for_revision(None, "tool", "1-1-0")
                .is_err()
        );
        assert!(v.detail(&request(&v, HistoryField::Message)).is_err());
    }
    #[test]
    fn gap_refuses_registered_sources_before_segment_access_and_preserves_empty_without_gap() {
        for nonempty in [false, true] {
            let mut v = view(nonempty);
            for field in [
                HistoryField::Message,
                HistoryField::ToolInput,
                HistoryField::ToolOutput,
            ] {
                let p = request(&v, field);
                if !nonempty {
                    v.gap = false;
                    assert_eq!(
                        v.detail(&p).unwrap(),
                        (vec![], None, HistoryStatus::Complete)
                    );
                }
                v.gap = true;
                for offset in [0, 4] {
                    let mut q = p.clone();
                    q.offset = offset;
                    let data = v.pending_detail(&q).unwrap().confirm(&v).unwrap();
                    assert_eq!(data, (vec![], None, HistoryStatus::WriteGap));
                }
            }
        }
    }
    #[test]
    fn absent_field_with_residual_indexes_or_witness_is_not_unregistered() {
        for (name, slot, key, field) in [
            ("body", 0, "raw_message", HistoryField::Message),
            ("input", 1, "tool_input", HistoryField::ToolInput),
            ("output", 2, "tool_output", HistoryField::ToolOutput),
        ] {
            for keep_index in [false, true] {
                let mut v = view(true);
                // Remove just this declared field and its extent, leaving its siblings' fully
                // valid registrations and either a source index OR a per-field witness.
                v.db.execute("UPDATE transcript_events SET payload_json=json_set(json_remove(payload_json,?1),'$.aurigaOriginalsMask',?2,'$.aurigaOriginalEnds',json_remove(json_extract(payload_json,'$.aurigaOriginalEnds'),?3),'$.textDelta','untrusted preview')",
                    params![format!("$.aurigaOriginalsV1.{name}"),7i64^(1i64<<slot),format!("$[{slot}]")]).unwrap();
                if keep_index {
                    v.db.execute(
                        "DELETE FROM history_segments WHERE field GLOB ?1",
                        [format!("witness-{key}-*")],
                    )
                    .unwrap();
                } else {
                    v.db.execute("DELETE FROM history_segments WHERE field=?1", [key])
                        .unwrap();
                }
                v.gap = true;
                assert!(
                    v.fulltext_origins_for_revision(None, "tool", "1-1-0")
                        .is_err(),
                    "{name} {keep_index}"
                );
                assert!(v.detail(&request(&v, field)).is_err());
            }
        }
    }
    #[test]
    fn valid_other_field_only_and_empty_child_alias_are_distinguished() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let generation = TimelineGeneration::new(0x726, 1);
        let delta=serde_json::from_value(serde_json::json!({"itemKey":"tool","kind":"tool_call","turnIndex":0,"isComplete":true,"display":{"input":""}})).unwrap();
        let mut entries = std::collections::BTreeMap::new();
        merge_into_batch(
            &mut entries,
            TranscriptDeltaEntry {
                root_session_id: "A".into(),
                stamp: TimelineEventStamp::try_new_anchor(generation, std::num::NonZeroU64::MIN)
                    .unwrap(),
                merge_mode: DeltaMergeMode::Replace,
                delta,
            },
        );
        apply_batch_tx(
            &mut db,
            std::path::Path::new("\0invalid-memory-only"),
            &TranscriptStoreConfig::default(),
            &GapMap::default(),
            &mut entries.into_values().collect::<Vec<_>>(),
        )
        .unwrap();
        db.execute_batch("BEGIN").unwrap();
        let v = ReadView {
            db,
            dir: "\0invalid-memory-only".into(),
            root: "A".into(),
            generation,
            boundary: 1,
            gap: true,
        };
        let row = v
            .fulltext_origins_for_revision(None, "tool", "1-1-0")
            .unwrap();
        assert!(row.has(HistoryField::ToolInput));
        assert!(!row.has(HistoryField::Message));
        assert!(!row.has(HistoryField::ToolOutput));
        assert!(
            v.fulltext_origins_for_revision(Some(""), "tool", "1-1-0")
                .is_err()
        );
        let mut q = request(&v, HistoryField::ToolInput);
        q.subagent_session_id = Some(String::new());
        assert!(v.detail(&q).is_err());
    }

    #[test]
    fn truly_unregistered_ordinary_fields_keep_their_old_detail_under_gap() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let generation = TimelineGeneration::new(0x726, 1);
        let delta=serde_json::from_value(serde_json::json!({"itemKey":"tool","kind":"assistant_message","turnIndex":0,"isComplete":true,"textDelta":"old ordinary bytes"})).unwrap();
        let mut entries = std::collections::BTreeMap::new();
        merge_into_batch(
            &mut entries,
            TranscriptDeltaEntry {
                root_session_id: "A".into(),
                stamp: TimelineEventStamp::try_new_anchor(generation, std::num::NonZeroU64::MIN)
                    .unwrap(),
                merge_mode: DeltaMergeMode::Replace,
                delta,
            },
        );
        apply_batch_tx(
            &mut db,
            std::path::Path::new("\0invalid-memory-only"),
            &TranscriptStoreConfig::default(),
            &GapMap::default(),
            &mut entries.into_values().collect::<Vec<_>>(),
        )
        .unwrap();
        db.execute_batch("BEGIN").unwrap();
        let mut v = ReadView {
            db,
            dir: "\0invalid-memory-only".into(),
            root: "A".into(),
            generation,
            boundary: 1,
            gap: false,
        };
        assert!(
            !v.fulltext_origins_for_revision(None, "tool", "1-1-0")
                .unwrap()
                .has(HistoryField::Message)
        );
        v.gap = true;
        let data = v.detail(&request(&v, HistoryField::Message)).unwrap();
        assert_eq!(
            data,
            (
                b"old ordinary bytes".to_vec(),
                None,
                HistoryStatus::Complete
            )
        );
    }
}
