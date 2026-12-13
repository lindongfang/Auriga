//! 每根执行准入与展示关闭凭据。所有条件更新均在控制库单写线程进行。
use super::{ControlDbRequest, ControlStoreError as Error, SqliteControlStore, map_unavailable};
use rusqlite::{Connection, params};
use std::sync::mpsc::SyncSender;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryPoint {
    pub root: String,
    pub generation: String,
    pub pair: String,
    pub watermark: i64,
    pub receipt: Option<String>,
    pub pending: Option<String>,
    pub run: Option<String>,
    pub revert_from: Option<u32>,
}
type Reply<T> = SyncSender<Result<T, Error>>;
pub(super) enum Request {
    List(Reply<Vec<RecoveryPoint>>),
    Begin(RecoveryPoint, Reply<()>),
    Close(RecoveryPoint, Reply<()>),
    Abort(String, Reply<()>),
}
impl Request {
    pub(super) fn run(self, c: &mut Connection) {
        match self {
            Self::List(reply) => {
                let _ = reply.send(list(c).map_err(|e| map_unavailable(&e)));
            }
            Self::Begin(p, reply) => {
                let _ = reply.send(begin(c, &p).map_err(|e| map_unavailable(&e)));
            }
            Self::Close(p, reply) => {
                let _ = reply.send(close(c, &p).map_err(|e| map_unavailable(&e)));
            }
            Self::Abort(sid, reply) => {
                // 明确取消回退时，只恢复尚未收到关闭回执的执行。旧关闭已到则保持已关闭。
                let result = c.execute(
                    "UPDATE transcript_recovery
                     SET pending_action=CASE WHEN run_id IS NOT NULL AND close_receipt IS NULL THEN 'active' END,
                         revert_from_turn=NULL
                     WHERE session_id=?1 AND pending_action='revert'",
                    [sid],
                );
                let _ = reply.send(result.map(|_| ()).map_err(|e| map_unavailable(&e)));
            }
        }
    }
}
fn list(c: &Connection) -> rusqlite::Result<Vec<RecoveryPoint>> {
    let mut stmt=c.prepare("SELECT session_id,generation,pair_id,watermark,close_receipt,pending_action,run_id,revert_from_turn FROM transcript_recovery")?;
    stmt.query_map([], |r| {
        Ok(RecoveryPoint {
            root: r.get(0)?,
            generation: r.get(1)?,
            pair: r.get(2)?,
            watermark: r.get(3)?,
            receipt: r.get(4)?,
            pending: r.get(5)?,
            run: r.get(6)?,
            revert_from: r.get(7)?,
        })
    })?
    .collect()
}
#[cfg(feature = "test-support")]
type Gate = (String, SyncSender<()>, std::sync::mpsc::Receiver<()>);
#[cfg(feature = "test-support")]
static ADMISSION: std::sync::Mutex<Option<Gate>> = std::sync::Mutex::new(None);
#[cfg(feature = "test-support")]
pub fn block_admission(
    root: String,
    entered: SyncSender<()>,
    release: std::sync::mpsc::Receiver<()>,
) {
    if let Ok(mut slot) = ADMISSION.lock() {
        *slot = Some((root, entered, release));
    }
}
#[cfg(feature = "test-support")]
fn before_commit(root: &str) -> rusqlite::Result<()> {
    let gate = ADMISSION.lock().ok().and_then(|mut slot| {
        if slot.as_ref().is_some_and(|(sid, _, _)| sid == root) {
            slot.take()
        } else {
            None
        }
    });
    if let Some((_, entered, release)) = gate {
        entered
            .send(())
            .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
        release
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
    }
    Ok(())
}
fn begin(c: &mut Connection, p: &RecoveryPoint) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let changed=tx.execute("INSERT INTO transcript_recovery(session_id,generation,pair_id,watermark,pending_action,run_id,revert_from_turn)
 VALUES(?1,?2,?3,?4,?5,?6,?7)
 ON CONFLICT(session_id) DO UPDATE SET generation=excluded.generation,pair_id=CASE WHEN excluded.pending_action='revert' THEN pair_id ELSE excluded.pair_id END,watermark=CASE WHEN excluded.pending_action='revert' THEN watermark ELSE excluded.watermark END,
 pending_action=excluded.pending_action,run_id=CASE WHEN excluded.pending_action='revert' THEN run_id ELSE excluded.run_id END,
 revert_from_turn=excluded.revert_from_turn,close_receipt=CASE WHEN excluded.pending_action='revert' THEN close_receipt END
 WHERE ((pending_action IS NULL OR pending_action='active') AND (excluded.pending_action!='revert' OR generation=excluded.generation)) OR excluded.pending_action='delete'",
 params![p.root,p.generation,p.pair,p.watermark,p.pending,p.run,p.revert_from])?;
    if changed != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    #[cfg(feature = "test-support")]
    before_commit(&p.root)?;
    tx.commit()
}
fn close(c: &Connection, p: &RecoveryPoint) -> rusqlite::Result<()> {
    let changed=c.execute("UPDATE transcript_recovery SET watermark=?4,close_receipt=?5,pending_action=NULL,run_id=NULL,revert_from_turn=NULL,generation=?2
 WHERE session_id=?1 AND pair_id=?3 AND pending_action=?6 AND ?5 IS NOT NULL",
 params![p.root,p.generation,p.pair,p.watermark,p.receipt,p.pending])?;
    if changed == 1 {
        return Ok(());
    }
    // 回退可能在上一轮清脏出队前登记。只更新被封闭执行的关闭证据，不解除回退意图。
    if p.pending.as_deref() == Some("active")
        && c.execute(
            "UPDATE transcript_recovery SET watermark=?4,close_receipt=?5,run_id=NULL
         WHERE session_id=?1 AND generation=?2 AND pair_id=?3 AND pending_action='revert'
           AND revert_from_turn IS NOT NULL AND watermark<=?4 AND ?5 IS NOT NULL",
            params![p.root, p.generation, p.pair, p.watermark, p.receipt],
        )? == 1
    {
        return Ok(());
    }
    // 下一次准入可先于上一轮异步清脏。仅同代且起点覆盖旧水位的新执行可以取代旧关闭。
    if p.pending.as_deref()==Some("active") && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM transcript_recovery WHERE session_id=?1 AND generation=?2 AND pair_id!=?3 AND watermark>=?4 AND ((pending_action='active' AND run_id IS NOT NULL) OR (pending_action='revert' AND revert_from_turn IS NOT NULL)))",
        params![p.root,p.generation,p.pair,p.watermark],|r|r.get::<_,bool>(0))?{
        return Ok(());
    }
    Err(rusqlite::Error::QueryReturnedNoRows)
}
impl SqliteControlStore {
    /// # Errors
    /// 控制库不可用或凭据损坏。
    pub fn transcript_points(&self) -> Result<Vec<RecoveryPoint>, Error> {
        self.send_req(|reply| ControlDbRequest::Transcript(Request::List(reply)))
    }
    /// # Errors
    /// 准入事务失败或已有未决操作。
    pub fn begin_transcript(&self, p: RecoveryPoint) -> Result<(), Error> {
        self.send_req(|reply| ControlDbRequest::Transcript(Request::Begin(p, reply)))
    }
    /// # Errors
    /// 未决操作已变更或控制库不可用。
    pub fn confirm_transcript(&self, p: RecoveryPoint) -> Result<(), Error> {
        self.send_req(|reply| ControlDbRequest::Transcript(Request::Close(p, reply)))
    }
    /// # Errors
    /// 控制库不可用。
    pub fn abort_transcript_revert(&self, root: String) -> Result<(), Error> {
        self.send_req(|reply| ControlDbRequest::Transcript(Request::Abort(root, reply)))
    }
}
