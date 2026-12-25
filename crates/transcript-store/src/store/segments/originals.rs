//! Store-private input/output source manifests. Raw source is never accepted from wire metadata.
use super::{
    BatchWriteTracker, Connection, DeltaMergeMode, Path, PendingAnchor, Prefix, SIZE,
    TimelineDelta, TranscriptError, TranscriptStoreConfig, corrupt, decompress_tz_blob_bounded,
    is_segment, params, read_all, read_piece, sha256_hex, verified_source, write_piece,
};
use auriga_protocol::{DisplayFacts, HistoryField, HistoryFieldRef, HistoryStatus};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::store) struct Field {
    pub(in crate::store) bytes: u64,
    pub(in crate::store) supplied: u64,
    pub(in crate::store) restricted: bool,
    pub(in crate::store) digest: String,
    media: Vec<super::super::ExtractedBlobRef>,
}
#[derive(Default, Serialize, Deserialize)]
pub(in crate::store) struct Manifest {
    #[serde(default)]
    pub(in crate::store) last_event: Option<String>,
    #[serde(default)]
    pub(in crate::store) body: Option<Body>,
    pub(in crate::store) input: Option<Field>,
    pub(in crate::store) output: Option<Field>,
}

// All ownership decisions share this structural test. During a revert the copied
// payload belongs to the new row but its source indexes still belong to the OLD generation.
macro_rules! owner_evidence_sql {
    ($p:literal, $r:literal, $g:literal, $a:literal) => {
        concat!(
            "(json_type(",
            $p,
            ") != 'object' OR EXISTS(SELECT 1 FROM json_each(",
            $p,
            ") WHERE key IN ('aurigaOriginalsV1','aurigaOriginalsMask','aurigaOriginalEnds'))",
            " OR EXISTS(SELECT 1 FROM history_segments h WHERE h.root_session_id=",
            $r,
            " AND h.generation=",
            $g,
            " AND h.anchor_seq=",
            $a,
            " AND (h.field IN ('raw_message','tool_input','tool_output')",
            " OR h.field GLOB 'witness-raw_message-*' OR h.field GLOB 'witness-tool_input-*'",
            " OR h.field GLOB 'witness-tool_output-*')))"
        )
    };
}

pub(in crate::store) fn rebind_prefix(
    tx: &rusqlite::Transaction<'_>,
    root: &str,
    old: &str,
    new: &str,
) -> Result<(), TranscriptError> {
    let mut after = 0i64;
    loop {
        let row: Option<(i64,String,String)> = tx.query_row(concat!(
            "SELECT e.anchor_seq,json_extract(e.payload_json,'$.itemKey'),e.subagent_session_id ",
            "FROM transcript_events e WHERE e.root_session_id=?1 AND e.generation=?2 AND e.anchor_seq>?3 AND ",
            owner_evidence_sql!("e.payload_json","e.root_session_id","?4","e.anchor_seq"),
            " ORDER BY e.anchor_seq LIMIT 1"
        ), params![root,new,after,old],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|_|corrupt())?;
        let Some((anchor, item, sub)) = row else {
            break;
        };
        after = anchor;
        let sub = (!sub.is_empty()).then_some(sub.as_str());
        let prior = super::proofs::Scope {
            root,
            generation: old,
            anchor,
            item: &item,
            sub,
        };
        let next = super::proofs::Scope {
            root,
            generation: new,
            anchor,
            item: &item,
            sub,
        };
        let man = load(tx, root, old, anchor)?;
        for (field, meta) in [
            (
                "raw_message",
                man.body.as_ref().map(|v| (v.epoch, v.supplied, v.bytes)),
            ),
            (
                "tool_input",
                man.input
                    .as_ref()
                    .map(|v| (v.supplied, v.supplied, v.bytes)),
            ),
            (
                "tool_output",
                man.output
                    .as_ref()
                    .map(|v| (v.supplied, v.supplied, v.bytes)),
            ),
        ] {
            let Some((epoch, latest, total)) = meta else {
                continue;
            };
            let mut off = 0u64;
            while off < total {
                let (len,id):(i64,String)=tx.query_row("SELECT byte_len,blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field=?4 AND byte_offset=?5",params![root,old,anchor,field,i64::try_from(off).map_err(|_|corrupt())?],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|corrupt())?;
                let len = u64::try_from(len).map_err(|_| corrupt())?;
                if len == 0 || len > SIZE as u64 || off.checked_add(len).is_none_or(|v| v > total) {
                    return Err(corrupt());
                }
                let digest = super::verified_source(tx, root, &id, "offload_text", len)?;
                super::proofs::rebind(
                    tx, &prior, &next, field, epoch, latest, off, len, &digest, &id,
                )?;
                off += len;
            }
        }
        tx.execute("UPDATE history_segments SET generation=?4 WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3",params![root,old,anchor,new]).map_err(|_|corrupt())?;
        let ends = serde_json::to_string(&extent(tx, &next, &man)?).map_err(|_| corrupt())?;
        let n=tx.execute("UPDATE transcript_events SET payload_json=json_set(payload_json,'$.aurigaOriginalEnds',json(?4)) WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3",params![root,new,anchor,ends]).map_err(|_|corrupt())?;
        if n != 1 {
            return Err(corrupt());
        }
        load(tx, root, new, anchor)?;
    }
    Ok(())
}

/// 仅在单笔批量事务或单页扫描栈帧内临时存活的短键语句集（严禁跨操作缓存或绑定大块正文）。
pub(in crate::store) struct OriginalsQueries<'c> {
    tail: rusqlite::Statement<'c>,
    source: rusqlite::Statement<'c>,
    proof: rusqlite::Statement<'c>,
    residual: rusqlite::Statement<'c>,
    event_row: rusqlite::Statement<'c>,
}

impl<'c> OriginalsQueries<'c> {
    pub(in crate::store) fn new(db: &'c Connection) -> Result<Self, TranscriptError> {
        Ok(Self {
            tail: db
                .prepare("SELECT byte_offset,byte_len,blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field=?4 ORDER BY byte_offset DESC LIMIT 1")
                .map_err(|_| corrupt())?,
            source: db
                .prepare("SELECT sha256_hex FROM blobs b JOIN session_blob_refs r USING(blob_id) WHERE r.root_session_id=?1 AND b.blob_id=?2 AND b.storage_kind=?3 AND b.raw_byte_len=?4 AND b.is_ephemeral=0 AND b.compression=?5")
                .map_err(|_| corrupt())?,
            proof: db
                .prepare(super::proofs::VERIFY_SQL)
                .map_err(|_| corrupt())?,
            residual: db
                .prepare("SELECT EXISTS(SELECT 1 FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field=?4) OR EXISTS(SELECT 1 FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field>=?5 AND field<?6)")
                .map_err(|_| corrupt())?,
            event_row: db
                .prepare("SELECT payload_json, subagent_session_id FROM transcript_events WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3")
                .map_err(|_| corrupt())?,
        })
    }

    fn verified_source(
        &mut self,
        root: &str,
        id: &str,
        kind: &str,
        bytes: u64,
    ) -> Result<String, TranscriptError> {
        let comp = if kind == "diff" { "none" } else { "zstd" };
        self.source
            .query_row(
                params![
                    root,
                    id,
                    kind,
                    i64::try_from(bytes).map_err(|_| corrupt())?,
                    comp
                ],
                |r| r.get(0),
            )
            .map_err(|_| corrupt())
    }

    fn has_residual_fields(
        &mut self,
        root: &str,
        generation: &str,
        anchor: i64,
        check_body: bool,
        check_input: bool,
        check_output: bool,
    ) -> Result<bool, TranscriptError> {
        for (check, name, w_start, w_end) in [
            (
                check_body,
                "raw_message",
                "witness-raw_message-",
                "witness-raw_message.",
            ),
            (
                check_input,
                "tool_input",
                "witness-tool_input-",
                "witness-tool_input.",
            ),
            (
                check_output,
                "tool_output",
                "witness-tool_output-",
                "witness-tool_output.",
            ),
        ] {
            if !check {
                continue;
            }
            let hit: bool = self
                .residual
                .query_row(
                    params![root, generation, anchor, name, w_start, w_end],
                    |r| r.get(0),
                )
                .map_err(|_| corrupt())?;
            if hit {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Clone)]
struct VerifiedTail {
    off: u64,
    len: u64,
    id: String,
    digest: String,
}

fn extent(
    db: &Connection,
    sc: &super::proofs::Scope<'_>,
    man: &Manifest,
) -> Result<Vec<String>, TranscriptError> {
    let mut q = OriginalsQueries::new(db)?;
    extent_with_tails_q(&mut q, sc, man).map(|(ends, _)| ends)
}

fn serialize_field_classification(
    man: &Manifest,
    key: &str,
    total: u64,
) -> Result<Vec<u8>, TranscriptError> {
    match key {
        "raw_message" => {
            let b = man.body.as_ref().ok_or_else(corrupt)?;
            if b.restricted != (!b.media.is_empty() || b.open_at.is_some())
                || b.open_at.is_some_and(|o| o >= total)
                || b.media.len() > 256
            {
                return Err(corrupt());
            }
            serde_json::to_vec(b)
        }
        "tool_input" | "tool_output" => {
            let f = if key == "tool_input" {
                man.input.as_ref()
            } else {
                man.output.as_ref()
            }
            .ok_or_else(corrupt)?;
            if f.restricted == f.media.is_empty() || f.media.len() > 256 {
                return Err(corrupt());
            }
            serde_json::to_vec(f)
        }
        _ => return Err(corrupt()),
    }
    .map_err(|_| corrupt())
}

fn extent_with_tails_q(
    q: &mut OriginalsQueries<'_>,
    sc: &super::proofs::Scope<'_>,
    man: &Manifest,
) -> Result<(Vec<String>, [Option<VerifiedTail>; 3]), TranscriptError> {
    let mut ends = Vec::with_capacity(3);
    let mut tails: [Option<VerifiedTail>; 3] = [None, None, None];
    for (idx, (key, meta)) in [
        (
            "raw_message",
            man.body.as_ref().map(|v| (v.epoch, v.supplied, v.bytes)),
        ),
        (
            "tool_input",
            man.input
                .as_ref()
                .map(|v| (v.supplied, v.supplied, v.bytes)),
        ),
        (
            "tool_output",
            man.output
                .as_ref()
                .map(|v| (v.supplied, v.supplied, v.bytes)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let Some((epoch, latest, total)) = meta else {
            continue;
        };
        let tail: Option<(i64, i64, String)> = q
            .tail
            .query_row(params![sc.root, sc.generation, sc.anchor, key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()
            .map_err(|_| corrupt())?;
        let tail_ref = if let Some((off, len, id)) = tail {
            let off = u64::try_from(off).map_err(|_| corrupt())?;
            let len = u64::try_from(len).map_err(|_| corrupt())?;
            if len == 0 || len > SIZE as u64 || off.checked_add(len) != Some(total) {
                return Err(corrupt());
            }
            let digest = q.verified_source(sc.root, &id, "offload_text", len)?;
            super::proofs::verify_with_stmt(
                &mut q.proof,
                sc,
                key,
                epoch,
                latest,
                off,
                len,
                &digest,
                &id,
            )?;
            tails[idx] = Some(VerifiedTail {
                off,
                len,
                id: id.clone(),
                digest: digest.clone(),
            });
            Some((off, len, id, digest))
        } else {
            if total != 0 {
                return Err(corrupt());
            }
            None
        };
        // Classification controls text access. Bind the complete bounded source descriptor
        // as well as the indexed extent; an independently mutable bit is not authority.
        let classification = serialize_field_classification(man, key, total)?;
        let identity = serde_json::to_vec(&(
            "original-end/2",
            sc.root,
            sc.generation,
            sc.anchor,
            sc.item,
            sc.sub,
            key,
            epoch,
            latest,
            total,
            tail_ref,
            sha256_hex(&classification),
        ))
        .map_err(|_| corrupt())?;
        ends.push(sha256_hex(&identity));
    }
    Ok((ends, tails))
}

impl Manifest {
    fn mask(&self) -> i64 {
        i64::from(self.body.is_some())
            | (i64::from(self.input.is_some()) << 1)
            | (i64::from(self.output.is_some()) << 2)
    }
    pub(in crate::store) fn media(&self) -> Vec<super::super::ExtractedBlobRef> {
        let mut refs = std::collections::BTreeMap::new();
        for v in self
            .body
            .as_ref()
            .map(|b| &b.media)
            .into_iter()
            .chain(self.input.as_ref().map(|f| &f.media))
            .chain(self.output.as_ref().map(|f| &f.media))
        {
            for r in v {
                refs.insert(r.blob_id.clone(), r.clone());
            }
        }
        refs.into_values().collect()
    }
}

fn deserialize_present<'de, D>(
    deserializer: D,
) -> Result<Option<&'de serde_json::value::RawValue>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    <&'de serde_json::value::RawValue>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct RowHeader<'a> {
    #[serde(
        borrow,
        rename = "itemKey",
        default,
        deserialize_with = "deserialize_present"
    )]
    item_key: Option<&'a serde_json::value::RawValue>,
    #[serde(
        borrow,
        rename = "aurigaOriginalsV1",
        default,
        deserialize_with = "deserialize_present"
    )]
    v1: Option<&'a serde_json::value::RawValue>,
    #[serde(
        borrow,
        rename = "aurigaOriginalsMask",
        default,
        deserialize_with = "deserialize_present"
    )]
    mask: Option<&'a serde_json::value::RawValue>,
    #[serde(
        borrow,
        rename = "aurigaOriginalEnds",
        default,
        deserialize_with = "deserialize_present"
    )]
    ends: Option<&'a serde_json::value::RawValue>,
}

enum ParsedOriginalsHeader {
    Absent,
    Registered {
        manifest: Box<Manifest>,
        ends: Vec<String>,
        item_key: String,
    },
}

fn parse_originals_header(payload_json: &str) -> Result<ParsedOriginalsHeader, TranscriptError> {
    let header: RowHeader<'_> = serde_json::from_str(payload_json).map_err(|_| corrupt())?;
    let has_v1 = header.v1.is_some();
    let has_mask = header.mask.is_some();
    let has_ends = header.ends.is_some();
    if !has_v1 && !has_mask && !has_ends {
        return Ok(ParsedOriginalsHeader::Absent);
    }
    if !(has_v1 && has_mask && has_ends) {
        return Err(corrupt());
    }
    let v1_raw = header.v1.ok_or_else(corrupt)?.get().trim_start();
    if !v1_raw.starts_with('{') {
        return Err(corrupt());
    }
    let mask_raw = header.mask.ok_or_else(corrupt)?.get().trim();
    let mask: i64 = serde_json::from_str(mask_raw).map_err(|_| corrupt())?;
    let ends_raw = header.ends.ok_or_else(corrupt)?.get().trim_start();
    if !ends_raw.starts_with('[') {
        return Err(corrupt());
    }
    let ends: Vec<String> = serde_json::from_str(ends_raw).map_err(|_| corrupt())?;
    let item_raw = header.item_key.ok_or_else(corrupt)?.get().trim_start();
    if !item_raw.starts_with('"') {
        return Err(corrupt());
    }
    let item_key: String = serde_json::from_str(item_raw).map_err(|_| corrupt())?;
    let manifest: Manifest = serde_json::from_str(v1_raw).map_err(|_| corrupt())?;
    if mask != manifest.mask() {
        return Err(corrupt());
    }
    Ok(ParsedOriginalsHeader::Registered {
        manifest: Box::new(manifest),
        ends,
        item_key,
    })
}

pub(in crate::store) fn has_retained_ownership(
    q: &mut OriginalsQueries<'_>,
    item: &PendingAnchor,
    payload: &str,
) -> Result<bool, TranscriptError> {
    // 严格核对顶层 JSON 成员名，禁止扫描正文子串；显式 null 或非对象均按持有证据拦截。
    let has_header = match serde_json::from_str::<RowHeader<'_>>(payload) {
        Ok(h) => h.v1.is_some() || h.mask.is_some() || h.ends.is_some(),
        Err(_) => true,
    };
    if has_header {
        return Ok(true);
    }
    let anchor = i64::try_from(item.anchor_seq).map_err(|_| corrupt())?;
    q.has_residual_fields(
        &item.root_session_id,
        &item.generation_token,
        anchor,
        true,
        true,
        true,
    )
}

pub(in crate::store) fn load(
    db: &Connection,
    root: &str,
    generation: &str,
    anchor: i64,
) -> Result<Manifest, TranscriptError> {
    let mut q = OriginalsQueries::new(db)?;
    load_with_tails_q(&mut q, root, generation, anchor).map(|(m, _)| m)
}

fn load_with_tails_q(
    q: &mut OriginalsQueries<'_>,
    root: &str,
    generation: &str,
    anchor: i64,
) -> Result<(Manifest, [Option<VerifiedTail>; 3]), TranscriptError> {
    let row: Option<(String, String)> = q
        .event_row
        .query_row(params![root, generation, anchor], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .map_err(|_| corrupt())?;
    if let Some((payload_json, sub)) = row {
        load_from_row_with_tails_q(q, root, generation, anchor, &payload_json, &sub)
    } else {
        if q.has_residual_fields(root, generation, anchor, true, true, true)? {
            return Err(corrupt());
        }
        Ok((Manifest::default(), [None, None, None]))
    }
}

pub(in crate::store) fn load_from_existing(
    q: &mut OriginalsQueries<'_>,
    root: &str,
    generation: &str,
    anchor: i64,
    existing: Option<&super::super::ExistingAnchorRow>,
) -> Result<Manifest, TranscriptError> {
    if let Some(row) = existing {
        load_from_row_with_tails_q(
            q,
            root,
            generation,
            anchor,
            &row.payload_json,
            &row.subagent_str,
        )
        .map(|(m, _)| m)
    } else {
        if q.has_residual_fields(root, generation, anchor, true, true, true)? {
            return Err(corrupt());
        }
        Ok(Manifest::default())
    }
}

fn load_from_row_with_tails_q(
    q: &mut OriginalsQueries<'_>,
    root: &str,
    generation: &str,
    anchor: i64,
    payload_json: &str,
    sub: &str,
) -> Result<(Manifest, [Option<VerifiedTail>; 3]), TranscriptError> {
    match parse_originals_header(payload_json)? {
        ParsedOriginalsHeader::Absent => {
            if q.has_residual_fields(root, generation, anchor, true, true, true)? {
                return Err(corrupt());
            }
            Ok((Manifest::default(), [None, None, None]))
        }
        ParsedOriginalsHeader::Registered {
            manifest,
            ends,
            item_key,
        } => {
            if q.has_residual_fields(
                root,
                generation,
                anchor,
                manifest.body.is_none(),
                manifest.input.is_none(),
                manifest.output.is_none(),
            )? {
                return Err(corrupt());
            }
            let sc = super::proofs::Scope {
                root,
                generation,
                anchor,
                item: &item_key,
                sub: (!sub.is_empty()).then_some(sub),
            };
            let (want, tails) = extent_with_tails_q(q, &sc, &manifest)?;
            if ends != want {
                return Err(corrupt());
            }
            Ok((*manifest, tails))
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(in crate::store) struct Body {
    pub(in crate::store) epoch: u64,
    pub(in crate::store) bytes: u64,
    pub(in crate::store) supplied: u64,
    pub(in crate::store) restricted: bool,
    /// SHA of this supplying event; not claimed to be SHA of a multi-event concatenation.
    event_sha: String,
    preview: String,
    header_tail: String,
    open_at: Option<u64>,
    private_head: String,
    media: Vec<super::super::ExtractedBlobRef>,
}
impl Body {
    pub(in crate::store) fn has_media(&self) -> bool {
        self.open_at.is_none() && !self.media.is_empty()
    }
}
/// List lengths are verified against this row's SQLite index, never the preview.
#[cfg(test)]
fn project(
    db: &Connection,
    root: &str,
    generation: &str,
    anchor: i64,
    display: &mut Option<Box<DisplayFacts>>,
) -> Option<(u64, bool)> {
    project_list(db, root, generation, anchor, display).0
}

pub(in crate::store) fn project_list_from_row(
    q: &mut OriginalsQueries<'_>,
    root: &str,
    generation: &str,
    anchor: i64,
    payload_json: &str,
    sub: &str,
    display: &mut Option<Box<DisplayFacts>>,
) -> (Option<(u64, bool)>, bool) {
    let checked =
        load_from_row_with_tails_q(q, root, generation, anchor, payload_json, sub).map(|(m, _)| m);
    project_manifest(checked, display)
}

#[cfg(test)]
pub(in crate::store) fn project_list(
    db: &Connection,
    root: &str,
    generation: &str,
    anchor: i64,
    display: &mut Option<Box<DisplayFacts>>,
) -> (Option<(u64, bool)>, bool) {
    let checked = load(db, root, generation, anchor);
    project_manifest(checked, display)
}

fn project_manifest(
    checked: Result<Manifest, TranscriptError>,
    display: &mut Option<Box<DisplayFacts>>,
) -> (Option<(u64, bool)>, bool) {
    let unreadable = checked.is_err();
    let manifest = checked.unwrap_or_default();
    if (manifest.input.is_some() || manifest.output.is_some()) && display.is_none() {
        *display = Some(Box::default());
    }
    if let Some(d) = display.as_mut() {
        for (field, value, marker, src) in [
            (
                HistoryField::ToolInput,
                &mut d.input,
                &mut d.input_loss,
                manifest.input,
            ),
            (
                HistoryField::ToolOutput,
                &mut d.output,
                &mut d.output_loss,
                manifest.output,
            ),
        ] {
            let unbacked = marker.as_ref().is_some_and(|r| {
                matches!(
                    r.status,
                    HistoryStatus::Available | HistoryStatus::ReadFailed
                )
            });
            if src.is_none() && !unbacked && !(unreadable && value.is_some()) {
                continue;
            }
            let revision = marker
                .as_mut()
                .map(|r| std::mem::take(&mut r.revision))
                .unwrap_or_default();
            let allowed = src.as_ref().is_some_and(|s| !s.restricted);
            if !allowed || value.is_none() {
                *value = Some(String::new());
            }
            *marker = Some(HistoryFieldRef {
                field,
                revision,
                status: if allowed {
                    HistoryStatus::Available
                } else {
                    HistoryStatus::ReadFailed
                },
                raw_bytes: src.map(|v| v.bytes),
                discarded_bytes: None,
                discarded_from: None,
                discarded_through: None,
            });
        }
    }
    if unreadable {
        (Some((0, true)), false)
    } else {
        let cleaned = manifest.body.as_ref().is_some_and(Body::has_media);
        (manifest.body.map(|v| (v.bytes, v.restricted)), cleaned)
    }
}
fn verify_piece_in_tx(
    dir: &Path,
    tracker: &mut BatchWriteTracker,
    id: &str,
    piece: &str,
) -> Result<(), TranscriptError> {
    let digest = sha256_hex(piece.as_bytes());
    if tracker.is_tx_verified_or_staged_segment(id, piece.len(), &digest) {
        return Ok(());
    }
    if read_piece(dir, id, piece.len())?.as_bytes() != piece.as_bytes() {
        return Err(corrupt());
    }
    tracker.mark_tx_verified(id, piece.len(), digest);
    Ok(())
}

pub(in crate::store) fn confirm_event(
    db: &Connection,
    q: &mut OriginalsQueries<'_>,
    dir: &Path,
    tracker: &mut BatchWriteTracker,
    e: &super::super::TranscriptDeltaEntry,
) -> Result<(), TranscriptError> {
    let token = e.stamp.generation().encode_token();
    let anchor = i64::try_from(e.stamp.anchor_seq().get()).map_err(|_| corrupt())?;
    let seq = e.stamp.event_seq().get();
    let scope = super::proofs::Scope {
        root: &e.root_session_id,
        generation: &token,
        anchor,
        item: &e.delta.item_key,
        sub: e.delta.subagent_session_id.as_deref(),
    };
    let (m, tails) = load_with_tails_q(q, &e.root_session_id, &token, anchor)?;
    if m.last_event.is_none() || m.last_event != fingerprint(e) {
        return Err(corrupt());
    }
    let facts = e.delta.display.as_deref();
    for (idx, (key, src)) in [
        ("raw_message", e.delta.text_delta.as_deref()),
        ("tool_input", facts.and_then(|d| d.input.as_deref())),
        ("tool_output", facts.and_then(|d| d.output.as_deref())),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(raw) = src else { continue };
        let sha = sha256_hex(raw.as_bytes());
        let (epoch, latest, total, expected) = if key == "raw_message" {
            let f = m.body.as_ref().ok_or_else(corrupt)?;
            (f.epoch, f.supplied, f.bytes, &f.event_sha)
        } else {
            let f = if key == "tool_input" {
                m.input.as_ref()
            } else {
                m.output.as_ref()
            }
            .ok_or_else(corrupt)?;
            (f.supplied, f.supplied, f.bytes, &f.digest)
        };
        if latest != seq || *expected != sha || total < raw.len() as u64 {
            return Err(corrupt());
        }
        let mut off = total - raw.len() as u64;
        let mut rest = raw;
        while !rest.is_empty() {
            let (part, next) = rest.split_at(rest.floor_char_boundary(SIZE.min(rest.len())));
            if let Some(tail) = tails[idx].as_ref()
                && tail.off == off
                && tail.len == part.len() as u64
            {
                // 同一次 load_with_tails 中已对尾段完成 history_segments / verified_source / proofs::verify 核验。
                let part_sha = if next.is_empty() && off == total - raw.len() as u64 {
                    sha.as_str()
                } else {
                    ""
                };
                if !part_sha.is_empty() && tail.digest != part_sha {
                    return Err(corrupt());
                }
                if part_sha.is_empty() && tail.digest != sha256_hex(part.as_bytes()) {
                    return Err(corrupt());
                }
                verify_piece_in_tx(dir, tracker, &tail.id, part)?;
            } else {
                let (len,id):(i64,String)=db.query_row("SELECT byte_len,blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field=?4 AND byte_offset=?5",params![e.root_session_id,token,anchor,key,i64::try_from(off).map_err(|_|corrupt())?],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|corrupt())?;
                if usize::try_from(len).ok() != Some(part.len()) {
                    return Err(corrupt());
                }
                verify_piece_in_tx(dir, tracker, &id, part)?;
                let full =
                    q.verified_source(&e.root_session_id, &id, "offload_text", part.len() as u64)?;
                super::proofs::verify_with_stmt(
                    &mut q.proof,
                    &scope,
                    key,
                    epoch,
                    latest,
                    off,
                    part.len() as u64,
                    &full,
                    &id,
                )?;
            }
            off += part.len() as u64;
            rest = next;
        }
        if off != total {
            return Err(corrupt());
        }
    }
    Ok(())
}

fn carry_tail(s: &str) -> String {
    s[s.ceil_char_boundary(s.len().saturating_sub(32))..].to_owned()
}
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "与展示窗口共用事务，按原文顺序处理旧段、追加和跨段媒体"
)]
pub(in crate::store) fn body(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    cfg: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &mut PendingAnchor,
    old: Option<&super::super::ExistingAnchorRow>,
    man: &mut Manifest,
    more: &mut Vec<super::super::ExtractedInlineMedia>,
) -> Result<(), TranscriptError> {
    if !(item.has_text
        || item.is_complete && man.body.as_ref().is_some_and(|b| b.open_at.is_some()))
    {
        return Ok(());
    }
    let replacing = item.has_text && item.merge_mode == DeltaMergeMode::Replace;

    // v7 旧行可能只有首尾窗口或带占位的媒体。只有经长度、摘要和归属校验的完整前缀可以成为原文。
    if !replacing
        && man.body.is_none()
        && let Some(old) = old
    {
        let prior: TimelineDelta =
            serde_json::from_str(&old.payload_json).map_err(|_| corrupt())?;
        // 先收到的工具输入或输出也可能持有媒体。只有已复核登记、空正文窗口且
        // 全部引用均来自这两个字段时，才允许从零开始追加第一段正文。
        let has_media = old
            .extracted_blobs_json
            .as_deref()
            .is_some_and(|s| s != "[]");
        let fields_only = has_media
            && man.last_event.is_some()
            && old.payload_blob_id.is_none()
            && old.payload_raw_bytes == 0
            && prior.text_delta.as_deref() == Some("")
            && old.extracted_blobs_json.as_deref().is_some_and(|s| {
                let known = man.media();
                !known.is_empty()
                    && serde_json::from_str::<Vec<super::super::ExtractedBlobRef>>(s).is_ok_and(
                        |mut refs| {
                            refs.sort_unstable_by(|a, b| a.blob_id.cmp(&b.blob_id));
                            refs == known
                        },
                    )
            });
        if old.truncated_bytes != 0 || (has_media && !fields_only) {
            return Err(TranscriptError::InvalidArgument {
                context: "旧窗口缺少完整前缀",
            });
        }
        let old_text = match old.payload_blob_id.as_deref() {
            Some(id) => {
                let size = usize::try_from(old.payload_raw_bytes).map_err(|_| corrupt())?;
                if size > cfg.max_decompress_bytes {
                    return Err(corrupt());
                }
                if is_segment(id) {
                    read_all(
                        tx,
                        dir,
                        &item.root_session_id,
                        &item.generation_token,
                        i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
                        size as u64,
                        id,
                    )?
                } else {
                    let digest = verified_source(
                        tx,
                        &item.root_session_id,
                        id,
                        "offload_text",
                        size as u64,
                    )?;
                    let raw = decompress_tz_blob_bounded(dir, id, size).map_err(|_| corrupt())?;
                    if raw.len() != size || sha256_hex(raw.as_bytes()) != digest {
                        return Err(corrupt());
                    }
                    raw
                }
            }
            None => prior.text_delta.unwrap_or_default(),
        };
        if !old_text.is_empty() {
            let delta = std::mem::replace(&mut item.text, old_text);
            let complete = std::mem::replace(&mut item.is_complete, false);
            body(tx, dir, cfg, tracker, item, None, man, more)?;
            item.text = delta;
            item.is_complete = complete;
        }
    }
    let raw = item.text.as_str();
    let previous = if replacing { None } else { man.body.as_ref() };
    let epoch = previous.map_or(item.event_seq, |b| b.epoch);
    let start = previous.map_or(0, |b| b.bytes);
    let total = start.checked_add(raw.len() as u64).ok_or_else(corrupt)?;
    let mut prefix = Prefix {
        bytes: usize::try_from(start).map_err(|_| corrupt())?,
        ..Prefix::default()
    };
    if previous.is_none() {
        replace(
            tx,
            dir,
            cfg,
            tracker,
            item,
            "raw_message",
            raw,
            old.is_none(),
        )?;
    } else {
        // Appending does not decode/rewrite the prior full source. Last offset is checked independently.
        let known:i64=tx.query_row("SELECT COALESCE(MAX(byte_offset+byte_len),0) FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='raw_message'",params![item.root_session_id,item.generation_token,i64::try_from(item.anchor_seq).map_err(|_|corrupt())?],|r|r.get(0)).map_err(|_|corrupt())?;
        if u64::try_from(known).ok() != Some(start) {
            return Err(corrupt());
        }
        let mut rest = raw;
        while !rest.is_empty() {
            let (piece, next) = rest.split_at(rest.floor_char_boundary(SIZE.min(rest.len())));
            write_piece(
                tx,
                dir,
                cfg,
                tracker,
                (&*item).into(),
                &mut prefix,
                "raw_message",
                piece,
            )?;
            proof(tx, item, "raw_message", epoch, &prefix, piece)?;
            verify_piece_in_tx(
                dir,
                tracker,
                prefix.last.as_deref().ok_or_else(corrupt)?,
                piece,
            )?;
            rest = next;
        }
    }
    let mut refs = previous.map_or_else(Vec::new, |b| b.media.clone());
    let mut observed = Vec::new();
    let open = super::media_scan::scan(
        previous.map_or("", |b| b.header_tail.as_str()),
        previous.and_then(|b| b.open_at),
        start,
        raw,
        item.is_complete,
        |from, to| {
            let owned;
            let candidate = if from >= start {
                raw.get(
                    usize::try_from(from - start).map_err(|_| corrupt())?
                        ..usize::try_from(to - start).map_err(|_| corrupt())?,
                )
                .ok_or_else(corrupt)?
            } else {
                tracker.publish_staged_blobs(dir)?;
                owned = super::media_scan::range(
                    tx,
                    dir,
                    item,
                    epoch,
                    from,
                    to,
                    cfg.max_decompress_bytes,
                )?;
                &owned
            };
            let (_, images) = super::super::extract_inline_raster_media(candidate, 0);
            for image in images {
                if !refs.iter().any(|r| r.blob_id == image.meta.blob_id) {
                    refs.push(image.meta.clone());
                }
                observed.push(image);
            }
            Ok(())
        },
    )?;
    if refs.len() > 256 {
        return Err(TranscriptError::InvalidArgument {
            context: "媒体引用超过有界清单；未提交",
        });
    }
    more.extend(observed);
    let restricted = !refs.is_empty() || open.is_some();
    let mut head = previous.map_or_else(String::new, |b| b.private_head.clone());
    if head.len() < 1024 {
        head.push_str(&raw[..raw.floor_char_boundary((1024 - head.len()).min(raw.len()))]);
    }
    let preview = if restricted {
        String::from("[原字段含媒体或媒体尚未收完，不能通过文本详情读取]")
    } else {
        head.clone()
    };
    let header_tail = if raw.len() >= 32 {
        carry_tail(raw)
    } else {
        carry_tail(&format!(
            "{}{}",
            previous.map_or("", |b| b.header_tail.as_str()),
            raw
        ))
    };
    let supplied = if item.has_text {
        item.event_seq
    } else {
        previous.ok_or_else(corrupt)?.supplied
    };
    let event_sha = if item.has_text {
        sha256_hex(raw.as_bytes())
    } else {
        previous.ok_or_else(corrupt)?.event_sha.clone()
    };
    man.body = Some(Body {
        epoch,
        bytes: total,
        supplied,
        restricted,
        event_sha,
        preview,
        header_tail,
        open_at: open,
        private_head: head,
        media: refs,
    });
    Ok(())
}

pub(in crate::store) fn fingerprint(entry: &super::super::TranscriptDeltaEntry) -> Option<String> {
    use sha2::{Digest, Sha256};
    struct Sink(Sha256);
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.update(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut s = Sink(Sha256::new());
    serde_json::to_writer(
        &mut s,
        &(
            &entry.root_session_id,
            &entry.stamp,
            &entry.merge_mode,
            &entry.delta,
        ),
    )
    .ok()?;
    Some(format!("{:x}", s.0.finalize()))
}
pub(in crate::store) fn accept(
    db: &Connection,
    item: &PendingAnchor,
    old: &Manifest,
) -> Result<bool, TranscriptError> {
    let key = item.event_key.as_deref().ok_or_else(corrupt)?;
    let seq = i64::try_from(item.event_seq).map_err(|_| corrupt())?;
    let a = i64::try_from(item.anchor_seq).map_err(|_| corrupt())?;
    let row:Option<(i64,String,String,String,i64)>=db.query_row("SELECT event_seq,item_kind,subagent_session_id,json_extract(payload_json,'$.itemKey'),turn_index FROM transcript_events WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3",params![item.root_session_id,item.generation_token,a],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(|_|corrupt())?;
    if let Some((was, kind, sub, item_key, turn)) = row {
        if item_key != item.item_key
            || turn != i64::from(item.turn_index)
            || sub != item.subagent_session_id.as_deref().unwrap_or("")
            || kind != super::super::enum_to_snake_str(&item.item_kind)
        {
            return Err(corrupt());
        }
        if was == seq && old.last_event.as_deref() == Some(key) {
            return Ok(false);
        }
        if was >= seq {
            return Err(TranscriptError::InvalidArgument {
                context: "陈旧或冲突的原文字段事件",
            });
        }
    }
    let old_water: Option<(String, i64)> = db
        .query_row(
            "SELECT generation,last_event_seq FROM transcript_sessions WHERE root_session_id=?1",
            [&item.root_session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| corrupt())?;
    if old_water.is_some_and(|(generation, n)| generation != item.generation_token || n >= seq) {
        return Err(TranscriptError::InvalidArgument {
            context: "原文事件不在当前有序写入范围",
        });
    }
    Ok(true)
}

#[cfg(test)]
pub(in crate::store) fn sc6_index_fixture(db: &mut Connection) {
    tests::seed_three_nonempty_indices(db);
}

fn proof(
    db: &Connection,
    item: &PendingAnchor,
    key: &str,
    epoch: u64,
    prefix: &Prefix,
    piece: &str,
) -> Result<(), TranscriptError> {
    let s = super::proofs::Scope {
        root: &item.root_session_id,
        generation: &item.generation_token,
        anchor: i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
        item: &item.item_key,
        sub: item.subagent_session_id.as_deref(),
    };
    super::proofs::register(
        db,
        &s,
        key,
        epoch,
        item.event_seq,
        prefix.bytes.checked_sub(piece.len()).ok_or_else(corrupt)? as u64,
        piece,
        prefix.last.as_deref().ok_or_else(corrupt)?,
    )
}
#[allow(clippy::too_many_arguments)]
fn replace(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    config: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
    key: &str,
    raw: &str,
    is_new_anchor: bool,
) -> Result<(), TranscriptError> {
    let anchor = i64::try_from(item.anchor_seq).map_err(|_| corrupt())?;
    if !is_new_anchor {
        let witness_start = format!("witness-{key}-");
        let witness_end = format!("witness-{key}.");
        {
            let mut stmt=tx.prepare("DELETE FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND (field=?4 OR (field>=?5 AND field<?6)) RETURNING blob_id").map_err(|_|corrupt())?;
            let mut rows = stmt
                .query(params![
                    item.root_session_id,
                    item.generation_token,
                    anchor,
                    key,
                    witness_start,
                    witness_end
                ])
                .map_err(|_| corrupt())?;
            while let Some(row) = rows.next().map_err(|_| corrupt())? {
                tracker.obsolete_tz_candidates.insert((
                    item.root_session_id.clone(),
                    row.get(0).map_err(|_| corrupt())?,
                ));
            }
        }
    }
    let mut prefix = Prefix::default();
    let mut rest = raw;
    while !rest.is_empty() {
        let (piece, next) = rest.split_at(rest.floor_char_boundary(SIZE.min(rest.len())));
        write_piece(
            tx,
            dir,
            config,
            tracker,
            item.into(),
            &mut prefix,
            key,
            piece,
        )?;
        proof(tx, item, key, item.event_seq, &prefix, piece)?;
        // Re-open the published object and verify these exact bytes before the SQL transaction can commit.
        verify_piece_in_tx(
            dir,
            tracker,
            prefix.last.as_deref().ok_or_else(corrupt)?,
            piece,
        )?;
        rest = next;
    }
    if prefix.bytes != raw.len() {
        return Err(corrupt());
    }
    Ok(())
}
#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn stage(
    tx: &rusqlite::Transaction<'_>,
    dir: &Path,
    cfg: &TranscriptStoreConfig,
    tracker: &mut BatchWriteTracker,
    item: &PendingAnchor,
    old: Manifest,
    display: &mut Option<Box<DisplayFacts>>,
    refs: &mut Vec<super::super::ExtractedBlobRef>,
    original: Option<&mut DisplayFacts>,
) -> Result<Manifest, TranscriptError> {
    let mut man = old;
    let Some(out) = display.as_deref_mut() else {
        return Ok(man);
    };
    let original = original.ok_or_else(corrupt)?;
    for (field, key, source, preview, marker, received) in [
        (
            HistoryField::ToolInput,
            "tool_input",
            &mut man.input,
            &mut out.input,
            &mut out.input_loss,
            &mut original.input,
        ),
        (
            HistoryField::ToolOutput,
            "tool_output",
            &mut man.output,
            &mut out.output,
            &mut out.output_loss,
            &mut original.output,
        ),
    ] {
        let Some(raw) = preview.take() else { continue };
        if marker.is_some() {
            return Err(TranscriptError::InvalidArgument {
                context: "工具字段已经带有损失或非本库来源，不能当作完整原件",
            });
        }
        replace(tx, dir, cfg, tracker, item, key, &raw, source.is_none())?;
        let (safe, images) = super::super::extract_inline_raster_media(&raw, 0);
        super::super::persist_extracted_media(
            tx,
            dir,
            tracker,
            &item.root_session_id,
            &images,
            refs,
        )?;
        if images.len() > 256 {
            return Err(TranscriptError::InvalidArgument {
                context: "工具字段媒体引用超过有界清单；未提交",
            });
        }
        let restricted = !images.is_empty();
        *source = Some(Field {
            bytes: raw.len() as u64,
            supplied: item.event_seq,
            digest: sha256_hex(raw.as_bytes()),
            media: images.iter().map(|v| v.meta.clone()).collect(),
            restricted,
        });
        // The listing only carries text suitable for this interface, never a raw raster's encoding.
        *preview = Some(if restricted {
            String::from("[媒体原件须单独授权]")
        } else {
            safe[..safe.floor_char_boundary(safe.len().min(1024))].to_owned()
        });
        *marker = (restricted || raw.len() > 1024).then(|| HistoryFieldRef {
            field,
            revision: item.event_seq.to_string(),
            status: if restricted {
                HistoryStatus::ReadFailed
            } else {
                HistoryStatus::Available
            },
            raw_bytes: Some(raw.len() as u64),
            discarded_bytes: None,
            discarded_from: None,
            discarded_through: None,
        });
        *received = Some(raw);
    }
    Ok(man)
}
pub(in crate::store) fn prepare_save(
    q: &mut OriginalsQueries<'_>,
    item: &PendingAnchor,
    man: &Manifest,
) -> Result<Option<(i64, Vec<String>)>, TranscriptError> {
    if man.last_event.is_none() && man.body.is_none() && man.input.is_none() && man.output.is_none()
    {
        return Ok(None);
    }
    let sc = super::proofs::Scope {
        root: &item.root_session_id,
        generation: &item.generation_token,
        anchor: i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
        item: &item.item_key,
        sub: item.subagent_session_id.as_deref(),
    };
    let (ends, _) = extent_with_tails_q(q, &sc, man)?;
    Ok(Some((man.mask(), ends)))
}

#[cfg(test)]
fn save(tx: &Connection, item: &PendingAnchor, man: &Manifest) -> Result<(), TranscriptError> {
    if man.last_event.is_none() && man.body.is_none() && man.input.is_none() && man.output.is_none()
    {
        return Ok(());
    }
    let json = serde_json::to_string(man).map_err(|_| corrupt())?;
    let mut q = OriginalsQueries::new(tx)?;
    let Some((mask, ends_vec)) = prepare_save(&mut q, item, man)? else {
        return Ok(());
    };
    let ends = serde_json::to_string(&ends_vec).map_err(|_| corrupt())?;
    let n = tx.execute(
        "UPDATE transcript_events SET payload_json=json_set(payload_json,'$.aurigaOriginalsV1',json(?4),'$.aurigaOriginalsMask',?6,'$.aurigaOriginalEnds',json(?7)) WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND event_seq=?5",
        params![
            item.root_session_id,
            item.generation_token,
            i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
            json,
            i64::try_from(item.event_seq).map_err(|_| corrupt())?,
            mask,
            ends
        ],
    ).map_err(|_| corrupt())?;
    if n != 1 {
        return Err(corrupt());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{
        GapMap, TranscriptDeltaEntry, apply_batch_tx, fulltext_budget, merge_into_batch,
    };
    use auriga_protocol::{TimelineEventStamp, TimelineGeneration, TimelineItemKind};
    use std::{collections::BTreeMap, num::NonZeroU64, sync::Arc};
    fn event(
        root: &str,
        seq: u64,
        text: Option<&str>,
        input: Option<&str>,
        output: Option<&str>,
    ) -> TranscriptDeltaEntry {
        let g = TimelineGeneration::new(0x726, 1);
        let stamp = if seq == 1 {
            TimelineEventStamp::try_new_anchor(g, NonZeroU64::MIN).unwrap()
        } else {
            TimelineEventStamp::try_in_place_update(
                g,
                NonZeroU64::new(seq).unwrap(),
                NonZeroU64::MIN,
            )
            .unwrap()
        };
        let delta=serde_json::from_value(serde_json::json!({"itemKey":"tool","kind":"tool_call","turnIndex":0,"isComplete":false,"textDelta":text,
            "display":{"input":input,"output":output}})).unwrap();
        TranscriptDeltaEntry {
            root_session_id: root.to_owned(),
            stamp,
            merge_mode: DeltaMergeMode::Append,
            delta,
        }
    }
    fn write(db: &mut Connection, q: TranscriptDeltaEntry) -> Result<(), TranscriptError> {
        let mut batch = BTreeMap::new();
        merge_into_batch(&mut batch, q);
        let mut items: Vec<_> = batch.into_values().collect();
        apply_batch_tx(
            db,
            Path::new("\0no-physical-storage"),
            &TranscriptStoreConfig::default(),
            &GapMap::default(),
            &mut items,
        )
    }

    fn test_context(db: Connection) -> crate::store::WriterLoopContext {
        crate::store::WriterLoopContext {
            close_state: Arc::default(),
            lease_tags: std::collections::HashMap::default(),
            conn: db,
            blobs_dir: "\0never-touch-files".into(),
            config: TranscriptStoreConfig::default(),
            gap_sessions: Arc::default(),
            fail_next_write: Arc::default(),
            block_writer_flag: Arc::default(),
        }
    }

    fn damaged_rollback_case(damage: &str) {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let old = seed_three_nonempty_indices(&mut db);
        let new = TimelineGeneration::new(0x726, 2);
        let value = match damage {
            "ends" => "json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask')",
            "index" | "witness" => {
                "json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds')"
            }
            _ => unreachable!(),
        };
        db.execute(
            &format!("UPDATE transcript_events SET payload_json={value}"),
            [],
        )
        .unwrap();
        if damage == "witness" {
            db.execute("DELETE FROM history_segments WHERE field IN ('raw_message','tool_input','tool_output')",[]).unwrap();
        }
        let count = |d: &Connection, g: &str| {
            d.query_row(
                "SELECT count(*) FROM history_segments WHERE root_session_id='A' AND generation=?1",
                [g],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        let before = count(&db, &old);
        let mut ctx = test_context(db);
        assert!(
            crate::store::exec_revert_session_turns(&mut ctx, "A", new, 1).is_err(),
            "{damage}"
        );
        let current: String = ctx
            .conn
            .query_row(
                "SELECT generation FROM transcript_sessions WHERE root_session_id='A'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(current, old);
        assert_eq!(count(&ctx.conn, &old), before);
        assert_eq!(count(&ctx.conn, &new.encode_token()), 0);
        assert_eq!(
            ctx.conn
                .query_row(
                    "SELECT generation FROM transcript_events WHERE root_session_id='A'",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            old
        );
    }
    #[test]
    fn ends_only_does_not_move_generation() {
        damaged_rollback_case("ends");
    }
    #[test]
    fn index_only_does_not_move_generation() {
        damaged_rollback_case("index");
    }
    #[test]
    fn witness_only_does_not_move_generation() {
        damaged_rollback_case("witness");
    }

    #[test]
    fn explicit_null_is_not_an_absent_registration_on_sparse_update() {
        for key in [
            "aurigaOriginalsV1",
            "aurigaOriginalsMask",
            "aurigaOriginalEnds",
        ] {
            let mut db = Connection::open_in_memory().unwrap();
            crate::schema::initialize_schema(&mut db).unwrap();
            let e = event("A", 1, Some(""), None, None);
            write(&mut db, e).unwrap();
            db.execute("UPDATE transcript_events SET payload_json=json_set(json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds'),?1,NULL)",[format!("$.{key}")]).unwrap();
            let current = |d: &Connection| {
                d.query_row(
                    "SELECT event_seq,payload_json FROM transcript_events",
                    [],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
                .unwrap()
            };
            let before = current(&db);
            assert!(
                write(&mut db, event("A", 2, None, None, None)).is_err(),
                "{key}"
            );
            assert_eq!(current(&db), before);
        }
    }

    #[test]
    fn truly_unregistered_legacy_sparse_and_revert_still_work() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        write(&mut db, event("A", 1, None, None, None)).unwrap();
        let remove = "UPDATE transcript_events SET payload_json=json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds')";
        db.execute(remove, []).unwrap();
        write(&mut db, event("A", 2, None, None, None)).unwrap();
        db.execute(remove, []).unwrap();
        let mut ctx = test_context(db);
        let next = TimelineGeneration::new(0x726, 2);
        let r = crate::store::exec_revert_session_turns(&mut ctx, "A", next, 1).unwrap();
        assert_eq!(r.last_event_seq, 2);
        assert_eq!(
            ctx.conn
                .query_row("SELECT generation FROM transcript_events", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            next.encode_token()
        );
    }

    pub(super) fn seed_three_nonempty_indices(db: &mut Connection) -> String {
        let e = event("A", 1, Some(""), Some(""), Some(""));
        let g = e.stamp.generation().encode_token();
        write(db, e.clone()).unwrap();
        let mut batch = BTreeMap::new();
        merge_into_batch(&mut batch, e);
        let item = batch.into_values().next().unwrap();
        let tx = db.transaction().unwrap();
        let mut m = load(&tx, "A", &g, 1).unwrap();
        let sc = crate::store::segments::proofs::Scope {
            root: "A",
            generation: &g,
            anchor: 1,
            item: "tool",
            sub: None,
        };
        for (field, data) in [
            ("raw_message", "abcdWXYZ"),
            ("tool_input", "ij12UV34"),
            ("tool_output", "mn56KL78"),
        ] {
            for (i, raw) in [(&data[..4]), (&data[4..])].into_iter().enumerate() {
                let digest = sha256_hex(raw.as_bytes());
                let id = format!("tz-seg-{}", &digest[..32]);
                tx.execute("INSERT INTO blobs(blob_id,media_type,byte_len,sha256_hex,created_at_ms,compression,raw_byte_len,storage_kind) VALUES(?1,'text/plain',4,?2,0,'zstd',4,'offload_text')",params![id,digest]).unwrap();
                tx.execute("INSERT INTO session_blob_refs(root_session_id,blob_id,created_at_ms) VALUES('A',?1,0)",[&id]).unwrap();
                tx.execute(
                    "INSERT INTO history_segments VALUES('A',?1,1,?2,?3,4,?4)",
                    params![g, field, i64::try_from(i * 4).unwrap(), id],
                )
                .unwrap();
                crate::store::segments::proofs::register(
                    &tx,
                    &sc,
                    field,
                    1,
                    1,
                    (i * 4) as u64,
                    raw,
                    &id,
                )
                .unwrap();
            }
            if field == "raw_message" {
                let b = m.body.as_mut().unwrap();
                b.bytes = 8;
                b.event_sha = sha256_hex(data.as_bytes());
            } else {
                let f = if field == "tool_input" {
                    m.input.as_mut()
                } else {
                    m.output.as_mut()
                }
                .unwrap();
                f.bytes = 8;
                f.digest = sha256_hex(data.as_bytes());
            }
        }
        save(&tx, &item, &m).unwrap();
        tx.commit().unwrap();
        g
    }
    #[test]
    fn real_revert_generation_rebinds_all_retained_field_witnesses_without_files() {
        use crate::store::exec_revert_session_turns;
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let old = seed_three_nonempty_indices(&mut db);
        let mut ctx = test_context(db);
        let next = TimelineGeneration::new(0x726, 2);
        let tok = next.encode_token();
        let r = exec_revert_session_turns(&mut ctx, "A", next, 1).unwrap();
        assert_eq!(r.last_event_seq, 1);
        let x = load(&ctx.conn, "A", &tok, 1).unwrap();
        assert_eq!(x.mask(), 7);
        let sc = crate::store::segments::proofs::Scope {
            root: "A",
            generation: &tok,
            anchor: 1,
            item: "tool",
            sub: None,
        };
        for (field, raw) in [
            ("raw_message", "abcd"),
            ("tool_input", "ij12"),
            ("tool_output", "mn56"),
        ] {
            let h = sha256_hex(raw.as_bytes());
            let id = format!("tz-seg-{}", &h[..32]);
            crate::store::segments::proofs::verify(&ctx.conn, &sc, field, 1, 1, 0, 4, &h, &id)
                .unwrap();
            assert!(
                crate::store::segments::proofs::verify(
                    &ctx.conn,
                    &crate::store::segments::proofs::Scope {
                        generation: &old,
                        ..sc
                    },
                    field,
                    1,
                    1,
                    0,
                    4,
                    &h,
                    &id
                )
                .is_err()
            );
        }
    }
    #[test]
    fn shortened_or_zero_manifest_never_ends_after_a_valid_first_page() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let g = seed_three_nonempty_indices(&mut db);
        for v in [4, 0] {
            let tx = db.transaction().unwrap();
            tx.execute("UPDATE transcript_events SET payload_json=json_set(payload_json,'$.aurigaOriginalsV1.input.bytes',?1)",[v]).unwrap();
            assert!(load(&tx, "A", &g, 1).is_err());
            let mut disp = event("A", 1, None, Some("preview"), None).delta.display;
            assert_eq!(project(&tx, "A", &g, 1, &mut disp), Some((0, true)));
            let marker = disp.unwrap().input_loss.unwrap();
            assert_eq!(marker.status, HistoryStatus::ReadFailed);
            assert_eq!(marker.raw_bytes, None);
            tx.rollback().unwrap();
        }
        assert_eq!(load(&db, "A", &g, 1).unwrap().input.unwrap().bytes, 8);
        let mut disp = None;
        assert_eq!(project(&db, "A", &g, 1, &mut disp), Some((8, false)));
        let d = disp.unwrap();
        assert_eq!(d.input_loss.unwrap().raw_bytes, Some(8));
        assert_eq!(d.output_loss.unwrap().raw_bytes, Some(8));
        db.execute("UPDATE transcript_events SET payload_json=json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds')",[]).unwrap();
        assert_eq!(project(&db, "A", &g, 1, &mut None), Some((0, true)));
    }

    #[test]
    fn media_classification_is_verified() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let g = seed_three_nonempty_indices(&mut db);
        // The scanner's trusted pending classification may not be detached from its original.
        let tx = db.transaction().unwrap();
        let mut m = load(&tx, "A", &g, 1).unwrap();
        let body = m.body.as_mut().unwrap();
        body.open_at = Some(1);
        body.restricted = true;
        let mut pending = BTreeMap::new();
        merge_into_batch(&mut pending, event("A", 1, Some(""), Some(""), Some("")));
        save(&tx, &pending.into_values().next().unwrap(), &m).unwrap();
        assert_eq!(project(&tx, "A", &g, 1, &mut None), Some((8, true)));
        tx.execute("UPDATE transcript_events SET payload_json=json_set(payload_json,'$.aurigaOriginalsV1.body.open_at',null,'$.aurigaOriginalsV1.body.restricted',json('false'))",[]).unwrap();
        assert!(load(&tx, "A", &g, 1).is_err());
        assert_eq!(project(&tx, "A", &g, 1, &mut None), Some((0, true)));
        tx.rollback().unwrap();
        assert_eq!(project(&db, "A", &g, 1, &mut None), Some((8, false)));
    }

    #[test]
    fn old_generation_exact_replay_cannot_move_current_watermark_or_clear_gap() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let a = event("A", 1, Some(""), Some(""), Some(""));
        write(&mut db, a.clone()).unwrap();
        let next = TimelineGeneration::new(0x726, 2).encode_token();
        db.execute("UPDATE transcript_sessions SET generation=?1,last_event_seq=9,has_write_gap=1 WHERE root_session_id='A'",[&next]).unwrap();
        write(&mut db, a).unwrap();
        let live:(String,i64,i64)=db.query_row("SELECT generation,last_event_seq,has_write_gap FROM transcript_sessions WHERE root_session_id='A'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(live, (next, 9, 1));
    }
    #[test]
    fn missing_source_never_becomes_a_readable_preview() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let a = event("A", 1, Some(""), Some(""), None);
        let token = a.stamp.generation().encode_token();
        write(&mut db, a).unwrap();
        db.execute("UPDATE transcript_events SET payload_json=json_remove(payload_json,'$.aurigaOriginalsV1')",[]).unwrap();
        assert!(load(&db, "A", &token, 1).is_err());
    }
    #[test]
    fn extra_owned_metadata_cannot_hide_behind_short_source() {
        let q = event("A", 1, Some("x"), None, None);
        let b = Arc::new(fulltext_budget::Budget::new(4096));
        assert!(b.reserve(&q).admitted());
        let mut extra = q;
        extra.delta.display.as_mut().unwrap().target = Some(String::with_capacity(64 * 1024));
        assert!(!b.reserve(&extra).admitted());
    }

    #[test]
    fn default_reserves_three_distinct_700022_byte_originals_and_keeps_owner() {
        let b = Arc::new(fulltext_budget::Budget::new(
            fulltext_budget::DEFAULT_IN_FLIGHT_BYTES,
        ));
        let message = "m".repeat(700_022);
        let input = "i".repeat(700_022);
        let output = "o".repeat(700_022);
        let q = event("A", 1, Some(&message), Some(&input), Some(&output));
        let proof = fingerprint(&q).unwrap();
        let ticket = b.reserve(&q);
        assert!(ticket.admitted() && ticket.belongs_to(&b));
        assert_eq!(fingerprint(&q).unwrap(), proof);
        let changed = event("A", 1, Some(&message), Some(&output), Some(&input));
        assert_ne!(fingerprint(&changed).unwrap(), proof);
    }

    #[test]
    fn ordinary_marker_values_do_not_block_later_anchor_updates() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let marker = "aurigaOriginalsV1";
        for (root, kind, text) in [
            ("chat", TimelineItemKind::AssistantMessage, Some(marker)),
            ("plan", TimelineItemKind::PlanChecklist, None),
        ] {
            let mut first = event(root, 1, text, None, None);
            first.delta.kind = kind;
            if root == "plan" {
                first.delta.plan_checklist = Some(
                    serde_json::from_value(serde_json::json!({
                        "title":"next", "items":[{"id":"1","text":marker,"status":"pending"}]
                    }))
                    .unwrap(),
                );
            }
            write(&mut db, first).unwrap();
            let mut second = event(root, 2, Some("!"), None, None);
            second.delta.kind = kind;
            write(&mut db, second).unwrap();
            let (seq, json): (i64, String) = db
                .query_row(
                    "SELECT event_seq,payload_json FROM transcript_events WHERE root_session_id=?1",
                    [root],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(seq, 2);
            let p: serde_json::Value = serde_json::from_str(&json).unwrap();
            if root == "chat" {
                assert_eq!(p["textDelta"], "aurigaOriginalsV1!");
            } else {
                assert_eq!(p["planChecklist"]["items"][0]["text"], marker);
            }
        }
    }

    #[test]
    fn protected_top_level_fields_block_type_replacement_even_if_damaged() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        for root in ["real", "null", "mask-only", "ends-only"] {
            write(&mut db, event(root, 1, Some(""), None, None)).unwrap();
            let change = match root {
                "null" => Some("json_set(payload_json,'$.aurigaOriginalsV1',NULL)"),
                "mask-only" => {
                    Some("json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalEnds')")
                }
                "ends-only" => {
                    Some("json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask')")
                }
                _ => None,
            };
            if let Some(x) = change {
                db.execute(
                    &format!(
                        "UPDATE transcript_events SET payload_json={x} WHERE root_session_id=?1"
                    ),
                    [root],
                )
                .unwrap();
            }
            let read =
                |db: &Connection| -> (i64, String) {
                    db.query_row(
                "SELECT event_seq,payload_json FROM transcript_events WHERE root_session_id=?1",
                [root], |r| Ok((r.get(0)?,r.get(1)?)),
            ).unwrap()
                };
            let before = read(&db);
            let mut other = event(root, 2, Some("new"), None, None);
            other.delta.kind = TimelineItemKind::AssistantMessage;
            assert!(write(&mut db, other).is_err(), "{root}");
            assert_eq!(read(&db), before);
        }
        // A damaged row can lose all wrapper keys while retaining actual field index rows.
        let generation = seed_three_nonempty_indices(&mut db);
        db.execute("UPDATE transcript_events SET payload_json=json_remove(payload_json,'$.aurigaOriginalsV1','$.aurigaOriginalsMask','$.aurigaOriginalEnds') WHERE root_session_id='A'", []).unwrap();
        let mut other = event("A", 2, Some("new"), None, None);
        other.delta.kind = TimelineItemKind::AssistantMessage;
        assert!(write(&mut db, other).is_err());
        let after: (i64,i64) = db.query_row("SELECT event_seq,(SELECT count(*) FROM history_segments WHERE root_session_id='A' AND generation=?1 AND field IN ('raw_message','tool_input','tool_output')) FROM transcript_events WHERE root_session_id='A'", [&generation], |r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(after, (1, 6));
    }

    #[test]
    fn empty_originals_real_transaction_exact_duplicate_conflict_sparse_and_control() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::schema::initialize_schema(&mut db).unwrap();
        let a = event("A", 1, Some(""), Some(""), Some(""));
        let token = a.stamp.generation().encode_token();
        let before = fingerprint(&a).unwrap();
        write(&mut db, a.clone()).unwrap();
        write(&mut db, a.clone()).unwrap();
        let read = load(&db, "A", &token, 1).unwrap();
        assert_eq!(read.last_event.as_deref(), Some(before.as_str()));
        assert_eq!(read.body.unwrap().bytes, 0);
        assert_eq!(read.input.unwrap().bytes, 0);
        assert_eq!(read.output.unwrap().bytes, 0);
        let mut conflict = a;
        conflict.delta.is_complete = true;
        assert!(write(&mut db, conflict).is_err());
        let b = event("B", 1, Some(""), None, None);
        write(&mut db, b).unwrap();
        let new = event("A", 2, None, None, None);
        write(&mut db, new).unwrap();
        let m = load(&db, "A", &token, 1).unwrap();
        assert_eq!(m.body.unwrap().supplied, 1);
        assert_eq!(m.input.unwrap().supplied, 1);
        assert_eq!(m.output.unwrap().supplied, 1);
        assert_eq!(load(&db, "B", &token, 1).unwrap().body.unwrap().bytes, 0);
        assert_eq!(
            db.query_row("SELECT count(*) FROM history_segments", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
