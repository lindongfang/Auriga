//! Independent ordered index witness. A healthy different object cannot stand in for the source page.
//! Both data and witness rows reference the same real CAS object in v7, so normal ref-counting applies.
use super::{Connection, TranscriptError, corrupt, params, sha256_hex};
pub(in crate::store) struct Scope<'a> {
    pub root: &'a str,
    pub generation: &'a str,
    pub anchor: i64,
    pub item: &'a str,
    pub sub: Option<&'a str>,
}
fn prefix(
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    off: u64,
    len: u64,
    digest: &str,
) -> Result<String, TranscriptError> {
    if !matches!(field, "tool_input" | "tool_output" | "raw_message")
        || len == 0
        || len > 65536
        || digest.len() != 64
    {
        return Err(corrupt());
    }
    let encoded = serde_json::to_vec(&(
        "auriga.original.page/1",
        s.root,
        s.generation,
        s.anchor,
        s.item,
        s.sub,
        field,
        epoch,
        off,
        len,
        digest,
    ))
    .map_err(|_| corrupt())?;
    Ok(format!("witness-{field}-{}-", sha256_hex(&encoded)))
}
fn key(pref: &str, seq: u64) -> String {
    let stem = format!("{pref}{seq:016x}");
    format!("{stem}-{}", sha256_hex(stem.as_bytes()))
}
#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn register(
    db: &Connection,
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    seq: u64,
    off: u64,
    raw: &str,
    id: &str,
) -> Result<(), TranscriptError> {
    let digest = sha256_hex(raw.as_bytes());
    if seq < epoch || id != format!("tz-seg-{}", &digest[..32]) {
        return Err(corrupt());
    }
    let len = raw.len() as u64;
    let witness = key(&prefix(s, field, epoch, off, len, &digest)?, seq);
    db.execute("INSERT INTO history_segments(root_session_id,generation,anchor_seq,field,byte_offset,byte_len,blob_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![s.root,s.generation,s.anchor,witness,i64::try_from(off).map_err(|_|corrupt())?,i64::try_from(len).map_err(|_|corrupt())?,id]).map_err(|_|corrupt())?;
    Ok(())
}
#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn verify(
    db: &Connection,
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    latest: u64,
    off: u64,
    len: u64,
    digest: &str,
    id: &str,
) -> Result<(), TranscriptError> {
    verified_seq(db, s, field, epoch, latest, off, len, digest, id).map(|_| ())
}
pub(in crate::store) const VERIFY_SQL: &str = "SELECT field FROM history_segments WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field>=?4 AND field<?5 AND byte_offset=?6 AND byte_len=?7 AND blob_id=?8 LIMIT 2";

#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn verify_with_stmt(
    st: &mut rusqlite::Statement<'_>,
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    latest: u64,
    off: u64,
    len: u64,
    digest: &str,
    id: &str,
) -> Result<(), TranscriptError> {
    verified_seq_with_stmt(st, s, field, epoch, latest, off, len, digest, id).map(|_| ())
}

#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn verified_seq(
    db: &Connection,
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    latest: u64,
    off: u64,
    len: u64,
    digest: &str,
    id: &str,
) -> Result<u64, TranscriptError> {
    let mut st = db.prepare(VERIFY_SQL).map_err(|_| corrupt())?;
    verified_seq_with_stmt(&mut st, s, field, epoch, latest, off, len, digest, id)
}

#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn verified_seq_with_stmt(
    st: &mut rusqlite::Statement<'_>,
    s: &Scope<'_>,
    field: &str,
    epoch: u64,
    latest: u64,
    off: u64,
    len: u64,
    digest: &str,
    id: &str,
) -> Result<u64, TranscriptError> {
    let pref = prefix(s, field, epoch, off, len, digest)?;
    if id != format!("tz-seg-{}", &digest[..32]) {
        return Err(corrupt());
    }
    // BINARY 排序下末尾 '-' (0x2D) 的紧邻后继为 '.' (0x2E)，确保走主键前缀范围索引。
    let Some(stem) = pref.strip_suffix('-') else {
        return Err(corrupt());
    };
    let pref_end = format!("{stem}.");
    let mut rows = st
        .query(params![
            s.root,
            s.generation,
            s.anchor,
            &pref,
            &pref_end,
            i64::try_from(off).map_err(|_| corrupt())?,
            i64::try_from(len).map_err(|_| corrupt())?,
            id
        ])
        .map_err(|_| corrupt())?;
    let got: String = rows
        .next()
        .map_err(|_| corrupt())?
        .ok_or_else(corrupt)?
        .get(0)
        .map_err(|_| corrupt())?;
    let seq = u64::from_str_radix(
        got.strip_prefix(&pref)
            .and_then(|x| x.split_once('-'))
            .ok_or_else(corrupt)?
            .0,
        16,
    )
    .map_err(|_| corrupt())?;
    if seq < epoch
        || seq > latest
        || got != key(&pref, seq)
        || rows.next().map_err(|_| corrupt())?.is_some()
    {
        return Err(corrupt());
    }
    Ok(seq)
}

#[allow(
    clippy::too_many_arguments,
    reason = "事务内逐项绑定原文归属、修订与段位置"
)]
pub(in crate::store) fn rebind(
    db: &Connection,
    old: &Scope<'_>,
    new: &Scope<'_>,
    field: &str,
    epoch: u64,
    latest: u64,
    off: u64,
    len: u64,
    digest: &str,
    id: &str,
) -> Result<(), TranscriptError> {
    let seq = verified_seq(db, old, field, epoch, latest, off, len, digest, id)?;
    let before = key(&prefix(old, field, epoch, off, len, digest)?, seq);
    let after = key(&prefix(new, field, epoch, off, len, digest)?, seq);
    let count=db.execute("UPDATE history_segments SET field=?5 WHERE root_session_id=?1 AND generation=?2 AND anchor_seq=?3 AND field=?4 AND byte_offset=?6 AND byte_len=?7 AND blob_id=?8",params![old.root,old.generation,old.anchor,before,after,i64::try_from(off).map_err(|_|corrupt())?,i64::try_from(len).map_err(|_|corrupt())?,id]).map_err(|_|corrupt())?;
    if count != 1 {
        return Err(corrupt());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_root_equal_length_valid_object_swap_cannot_satisfy_original_page_witness() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE history_segments(root_session_id TEXT,generation TEXT,anchor_seq INTEGER,field TEXT,byte_offset INTEGER,byte_len INTEGER,blob_id TEXT,PRIMARY KEY(root_session_id,generation,anchor_seq,field,byte_offset));").unwrap();
        let sc = Scope {
            root: "A",
            generation: "g",
            anchor: 1,
            item: "tool",
            sub: None,
        };
        let da = sha256_hex(b"abcd");
        let dbb = sha256_hex(b"efgh");
        let ia = format!("tz-seg-{}", &da[..32]);
        let ib = format!("tz-seg-{}", &dbb[..32]);
        register(&db, &sc, "tool_input", 1, 1, 0, "abcd", &ia).unwrap();
        register(&db, &sc, "tool_output", 1, 1, 0, "efgh", &ib).unwrap();
        verify(&db, &sc, "tool_input", 1, 2, 0, 4, &da, &ia).unwrap();
        assert!(verify(&db, &sc, "tool_input", 1, 2, 0, 4, &dbb, &ib).is_err());
        assert!(verify(&db, &sc, "tool_input", 2, 2, 0, 4, &da, &ia).is_err());
        assert!(verify(&db, &sc, "tool_input", 1, 2, 4, 4, &da, &ia).is_err());
        assert!(
            verify(
                &db,
                &Scope {
                    sub: Some("child"),
                    ..sc
                },
                "tool_input",
                1,
                2,
                0,
                4,
                &da,
                &ia
            )
            .is_err()
        );
    }
}
