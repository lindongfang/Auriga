//! 与控制库独立提交的展示恢复点。
use super::{
    Connection, OpenFlags, TranscriptError as Error, TranscriptStore, WriteCmd, WriterLoopContext,
    now_unix_ms, params,
};
use rusqlite::OptionalExtension;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Marker {
    pub root: String,
    pub generation: String,
    pub pair: String,
    pub watermark: i64,
    pub receipt: Option<String>,
}
impl TranscriptStore {
    /// # Errors
    /// 写线程退出或恢复点事务失败。
    pub fn register_marker(&self, marker: Marker) -> Result<(), Error> {
        self.send_sync_cmd(|reply| WriteCmd::RegisterMarker { marker, reply })
    }
    /// # Errors
    /// 恢复点不可读取。
    pub fn markers(&self) -> Result<Vec<Marker>, Error> {
        let db = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| Error::sqlite("读取展示凭据", e))?;
        list(&db).map_err(|e| Error::sqlite("列出展示凭据", e))
    }
}
fn list(db: &Connection) -> rusqlite::Result<Vec<Marker>> {
    let mut s=db.prepare("SELECT r.root_session_id,r.generation,r.pair_id,r.watermark,
    CASE WHEN t.last_event_seq=r.watermark AND t.generation=r.generation AND d.root_session_id IS NULL THEN r.close_receipt END
    FROM transcript_recovery r LEFT JOIN transcript_sessions t USING(root_session_id)
    LEFT JOIN active_dirty_sessions d USING(root_session_id)")?;
    s.query_map([], |r| {
        Ok(Marker {
            root: r.get(0)?,
            generation: r.get(1)?,
            pair: r.get(2)?,
            watermark: r.get(3)?,
            receipt: r.get(4)?,
        })
    })?
    .collect()
}
pub(super) fn register(ctx: &mut WriterLoopContext, p: &Marker) -> rusqlite::Result<()> {
    let tx = ctx.conn.transaction()?;
    tx.execute(
        "INSERT INTO active_dirty_sessions(root_session_id,marked_at_ms) VALUES(?1,?2)
    ON CONFLICT(root_session_id) DO UPDATE SET marked_at_ms=excluded.marked_at_ms",
        params![p.root, now_unix_ms()],
    )?;
    tx.execute("INSERT INTO transcript_recovery(root_session_id,generation,pair_id,watermark) VALUES(?1,?2,?3,?4)
    ON CONFLICT(root_session_id) DO UPDATE SET generation=excluded.generation,pair_id=excluded.pair_id,watermark=excluded.watermark,close_receipt=NULL",
    params![p.root,p.generation,p.pair,p.watermark])?;
    tx.execute("INSERT INTO transcript_sessions(root_session_id,generation,last_event_seq,has_write_gap,updated_at_ms) VALUES(?1,?2,?3,0,?4) ON CONFLICT(root_session_id) DO UPDATE SET generation=excluded.generation,last_event_seq=excluded.last_event_seq,has_write_gap=0,updated_at_ms=excluded.updated_at_ms WHERE transcript_sessions.generation!=excluded.generation",params![p.root,p.generation,p.watermark,now_unix_ms()])?;
    tx.commit()?;
    if let Ok(mut gaps) = ctx.gap_sessions.lock()
        && gaps.get(&p.root).is_some_and(|g| {
            g.generation != p.generation && g.stage == super::FailureStage::Recovery
        })
    {
        gaps.remove(&p.root);
    }
    Ok(())
}
pub(super) fn close(tx: &Connection, root: &str) -> Result<(), Error> {
    let row = tx
        .query_row(
            "SELECT generation,last_event_seq FROM transcript_sessions WHERE root_session_id=?1",
            [root],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(|e| Error::sqlite("读取关闭水位", e))?;
    if let Some((generation, seq)) = row {
        let receipt = auriga_platform::random::generate_host_boot_id()
            .map_err(|_| Error::StoreClosed)?
            .to_string();
        tx.execute("UPDATE transcript_recovery SET close_receipt=?2,watermark=?3,generation=?4 WHERE root_session_id=?1",params![root,receipt,seq,generation]).map_err(|e|Error::sqlite("登记关闭凭据",e))?;
    }
    Ok(())
}
