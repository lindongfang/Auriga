//! Identify a raster only at its actual delimiter (or completion), including across original UTF-8 events.
use super::{
    Connection, Path, PendingAnchor, SIZE, TranscriptError, corrupt, params, proofs, read_piece,
    sha256_hex,
};
const HEADERS: [&[u8]; 5] = [
    b"data:image/png;base64,",
    b"data:image/jpeg;base64,",
    b"data:image/jpg;base64,",
    b"data:image/webp;base64,",
    b"data:image/gif;base64,",
];
fn b64(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')
}
pub(super) fn scan(
    old_tail: &str,
    old_open: Option<u64>,
    start: u64,
    new: &str,
    finished: bool,
    mut complete: impl FnMut(u64, u64) -> Result<(), TranscriptError>,
) -> Result<Option<u64>, TranscriptError> {
    let base = start
        .checked_sub(old_tail.len() as u64)
        .ok_or_else(corrupt)?;
    let joined = format!("{old_tail}{new}");
    let bytes = joined.as_bytes();
    let mut i = 0usize;
    if let Some(open) = old_open {
        if open >= start {
            return Err(corrupt());
        }
        let n = new.bytes().take_while(|x| b64(*x)).count();
        if n == new.len() && !finished {
            return Ok(Some(open));
        }
        complete(open, start + n as u64)?;
        i = old_tail.len() + n;
    }
    while i < bytes.len() {
        let Some(h) = HEADERS.iter().find(|h| {
            bytes
                .get(i..i + h.len())
                .is_some_and(|v| v.eq_ignore_ascii_case(h))
        }) else {
            i += 1;
            continue;
        };
        let payload = i + h.len();
        if payload <= old_tail.len() {
            i += 1;
            continue;
        }
        let end = payload + bytes[payload..].iter().take_while(|x| b64(**x)).count();
        let begin = base + i as u64;
        if end == bytes.len() && !finished {
            return Ok(Some(begin));
        }
        complete(begin, base + end as u64)?;
        i = end.max(i + 1);
    }
    Ok(None)
}
pub(super) fn range(
    db: &Connection,
    dir: &Path,
    item: &PendingAnchor,
    epoch: u64,
    begin: u64,
    end: u64,
    limit: usize,
) -> Result<String, TranscriptError> {
    let size =
        usize::try_from(end.checked_sub(begin).ok_or_else(corrupt)?).map_err(|_| corrupt())?;
    if size > limit {
        return Err(TranscriptError::InvalidArgument {
            context: "跨事件媒体候选超过有界分类空间；原事件未确认",
        });
    }
    let scope = proofs::Scope {
        root: &item.root_session_id,
        generation: &item.generation_token,
        anchor: i64::try_from(item.anchor_seq).map_err(|_| corrupt())?,
        item: &item.item_key,
        sub: item.subagent_session_id.as_deref(),
    };
    let mut out = Vec::with_capacity(size);
    let mut at = begin;
    while at < end {
        let (off,len,id):(u64,usize,String)=db.query_row("SELECT byte_offset,byte_len,blob_id FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field='raw_message' AND byte_offset<=?4 ORDER BY byte_offset DESC LIMIT 1",params![scope.root,scope.generation,scope.anchor,i64::try_from(at).map_err(|_|corrupt())?],|r|{let off:i64=r.get(0)?;let n:i64=r.get(1)?;Ok((u64::try_from(off).unwrap_or(u64::MAX),usize::try_from(n).unwrap_or(usize::MAX),r.get(2)?))}).map_err(|_|corrupt())?;
        if len == 0 || len > SIZE || off > at || at - off >= len as u64 {
            return Err(corrupt());
        }
        let page = read_piece(dir, &id, len)?;
        let digest = sha256_hex(page.as_bytes());
        proofs::verify(
            db,
            &scope,
            "raw_message",
            epoch,
            item.event_seq,
            off,
            len as u64,
            &digest,
            &id,
        )?;
        let next = end.min(off + len as u64);
        let from = usize::try_from(at - off).map_err(|_| corrupt())?;
        let to = usize::try_from(next - off).map_err(|_| corrupt())?;
        out.extend_from_slice(page.as_bytes().get(from..to).ok_or_else(corrupt)?);
        at = next;
    }
    String::from_utf8(out).map_err(|_| corrupt())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_header_and_payload_classify_real_and_fake_without_permanent_taint() {
        for (wire, is_media) in [
            ("before DATA:image/png;base64,iVBORw0KGgo= after", true),
            ("before data:image/png;base64,YWJjZA== after", false),
        ] {
            for cut in 8..wire.len() {
                let mut found = Vec::new();
                let first = &wire[..cut];
                let rest = &wire[cut..];
                let mut hit = |a: u64, b: u64| {
                    found.push((a, b));
                    Ok(())
                };
                let open = scan("", None, 0, first, false, &mut hit).unwrap();
                let tail = &first[first.len().saturating_sub(32)..];
                let pending = scan(tail, open, cut as u64, rest, true, &mut hit).unwrap();
                assert_eq!(pending, None);
                assert_eq!(found.len(), 1);
                let (a, b) = found[0];
                assert_eq!(
                    !super::super::super::extract_inline_raster_media(
                        &wire[usize::try_from(a).unwrap()..usize::try_from(b).unwrap()],
                        0
                    )
                    .1
                    .is_empty(),
                    is_media
                );
            }
        }
    }
}
