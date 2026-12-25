//! 在途凭据随队列元素移动。未确认就释放表示接收后的异步失败。
use super::{Connection, GapMap, TranscriptDeltaEntry, TranscriptStore, params};
use rusqlite::OptionalExtension;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureStage {
    AdapterRejected,
    StoreRejected,
    AdapterExited,
    WriterExited,
    Transaction,
    Registration,
    Clean,
    Anchor,
    Recovery,
}
impl FailureStage {
    const fn name(self) -> &'static str {
        match self {
            Self::AdapterRejected => "adapter_rejected",
            Self::StoreRejected => "store_rejected",
            Self::AdapterExited => "adapter_exited",
            Self::WriterExited => "writer_exited",
            Self::Transaction => "transaction",
            Self::Clean => "close",
            Self::Anchor => "anchor",
            Self::Registration => "registration",
            Self::Recovery => "recovery",
        }
    }
    const fn failed(self) -> bool {
        !matches!(
            self,
            Self::AdapterRejected | Self::StoreRejected | Self::Recovery
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteFailure {
    pub generation: String,
    pub seq: (u64, u64),
    pub turns: Option<(u32, u32)>,
    pub stage: FailureStage,
    pub accepted_failure: bool,
}

impl WriteFailure {
    fn include(&mut self, other: &Self) {
        self.seq = (self.seq.0.min(other.seq.0), self.seq.1.max(other.seq.1));
        self.turns = match (self.turns, other.turns) {
            (Some((a, b)), Some((c, d))) => Some((a.min(c), b.max(d))),
            _ => None,
        };
        self.accepted_failure |= other.accepted_failure;
        if other.accepted_failure {
            self.stage = other.stage;
        }
    }
    pub(super) fn persist(&self, tx: &Connection, root: &str, now: i64) -> rusqlite::Result<()> {
        super::persist_session_gap_row(tx, root, &self.generation, now)?;
        let (start, end) = self.turns.unzip();
        tx.execute("INSERT INTO gap_ranges(root_session_id,generation,first_seq,last_seq,first_turn,last_turn,stage)
        VALUES(?1,?2,?3,?4,?5,?6,?7)
        ON CONFLICT(root_session_id,generation,stage) DO UPDATE SET
        first_seq=min(first_seq,excluded.first_seq),last_seq=max(last_seq,excluded.last_seq),
        first_turn=min(first_turn,excluded.first_turn),last_turn=max(last_turn,excluded.last_turn)",
        params![root,self.generation,i64::try_from(self.seq.0).ok(),i64::try_from(self.seq.1).ok(),start,end,self.stage.name()])?;
        if self.accepted_failure {
            tx.execute("INSERT OR IGNORE INTO active_dirty_sessions(root_session_id,marked_at_ms) VALUES(?1,?2)",params![root,now])?;
        }
        Ok(())
    }
}

pub(super) struct Receipt {
    pub(super) ticket: super::fulltext_budget::Ticket,
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    gaps: GapMap,
    root: String,
    failure: WriteFailure,
    done: bool,
}

impl Receipt {
    pub(super) fn acknowledge(&mut self) {
        self.done = true;
    }
    pub(super) fn change_stage(&mut self, stage: FailureStage) {
        self.failure.stage = stage;
        self.failure.accepted_failure = stage.failed();
    }
    pub(super) fn fail(&mut self, stage: FailureStage) {
        self.change_stage(stage);
        self.record();
    }
    fn record(&mut self) {
        if !self.done {
            self.done = true;
            let mut gaps = self
                .gaps
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(old) = gaps.get_mut(&self.root)
                && old.generation == self.failure.generation
            {
                old.include(&self.failure);
            } else {
                gaps.insert(self.root.clone(), self.failure.clone());
            }
            drop(gaps);
            if let Some(wake) = &self.wake {
                wake();
            }
        }
    }
}
impl Drop for Receipt {
    fn drop(&mut self) {
        self.record();
    }
}

pub struct QueuedDelta {
    pub(super) entry: TranscriptDeltaEntry,
    pub(super) receipt: Receipt,
}
impl QueuedDelta {
    #[must_use]
    pub fn admitted(&self) -> bool {
        self.receipt.ticket.admitted()
    }
    pub fn reject(mut self) {
        self.receipt.fail(FailureStage::AdapterRejected);
    }
}

impl TranscriptStore {
    /// 注册一次非阻塞失效通知。完整故障信息由 `write_failure` 读取。
    pub fn on_failure(&self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        let _ = self.wake.set(wake);
    }
    pub fn note_unknown_gap(&self, root: &str, generation: String, stage: FailureStage) {
        self.note_control_gap(root, generation, stage, 0, None);
    }
    pub fn note_control_gap(
        &self,
        root: &str,
        generation: String,
        stage: FailureStage,
        seq: u64,
        turn: Option<u32>,
    ) {
        let mut receipt = Receipt {
            ticket: super::fulltext_budget::Ticket::Other,
            wake: self.wake.get().cloned(),
            gaps: self.gap_sessions.clone(),
            root: root.to_owned(),
            failure: WriteFailure {
                generation,
                seq: (seq, seq),
                turns: turn.map(|t| (t, t)),
                stage,
                accepted_failure: stage.failed(),
            },
            done: false,
        };
        receipt.record();
    }
    #[must_use]
    pub fn write_failure(&self, root: &str) -> Option<WriteFailure> {
        self.gap_sessions.lock().ok()?.get(root).cloned()
    }
    #[must_use]
    pub fn reserve_delta(&self, entry: TranscriptDeltaEntry) -> QueuedDelta {
        let seq = entry.stamp.event_seq().get();
        let turn = entry.delta.turn_index;
        let receipt = Receipt {
            ticket: self.fulltext_bytes.reserve(&entry),
            wake: self.wake.get().cloned(),
            gaps: self.gap_sessions.clone(),
            root: entry.root_session_id.clone(),
            failure: WriteFailure {
                generation: entry.stamp.generation().encode_token(),
                seq: (seq, seq),
                turns: entry
                    .delta
                    .subagent_session_id
                    .is_none()
                    .then_some((turn, turn)),
                stage: FailureStage::AdapterExited,
                accepted_failure: true,
            },
            done: false,
        };
        QueuedDelta { entry, receipt }
    }
}

pub(super) fn inherit(
    tx: &Connection,
    root: &str,
    old: &str,
    new: &str,
    cutoff: i64,
) -> rusqlite::Result<bool> {
    let has_previous=tx.query_row("SELECT has_write_gap FROM transcript_sessions WHERE root_session_id=?1 AND generation=?2",params![root,old],|r|r.get::<_,bool>(0)).optional()?.unwrap_or(false);
    if has_previous {
        tx.execute(
            "INSERT INTO gap_ranges(root_session_id,generation,stage) SELECT ?1,?2,'legacy'
        WHERE NOT EXISTS(SELECT 1 FROM gap_ranges WHERE root_session_id=?1 AND generation=?2)",
            params![root, old],
        )?;
    }
    tx.execute(
        "DELETE FROM gap_ranges WHERE root_session_id=?1 AND generation=?2 AND first_turn>=?3",
        params![root, old, cutoff],
    )?;
    tx.execute("UPDATE gap_ranges SET generation=?3,last_turn=min(last_turn,?4-1) WHERE root_session_id=?1 AND generation=?2",params![root,old,new,cutoff])?;
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM gap_ranges WHERE root_session_id=?1 AND generation=?2)",
        params![root, new],
        |r| r.get(0),
    )
}

// 只沿同代际内、位于子条目之前的最近一次委派上行。锚点严格递减使环无法成立。
pub(super) fn map_turns(tx: &Connection, root: &str, generation: &str) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS revert_root_turns(anchor INTEGER PRIMARY KEY,root_turn INTEGER);
    DELETE FROM revert_root_turns;")?;
    tx.execute("INSERT INTO revert_root_turns
    WITH RECURSIVE parents(original,anchor,scope,turn) AS (
        SELECT anchor_seq,anchor_seq,subagent_session_id,turn_index FROM transcript_events
        WHERE root_session_id=?1 AND generation=?2
        UNION ALL
        SELECT p.original,t.anchor_seq,t.subagent_session_id,t.turn_index FROM parents p JOIN transcript_events t
        ON t.root_session_id=?1 AND t.generation=?2 AND t.anchor_seq=(
           SELECT MAX(parent_anchor_seq) FROM session_subagents s
           WHERE s.root_session_id=?1 AND s.generation=?2 AND s.subagent_session_id=p.scope AND s.parent_anchor_seq<p.anchor
        ) WHERE p.scope!=''
    ) SELECT original,turn FROM parents WHERE scope=''",params![root,generation])?;
    tx.execute(
        "INSERT OR IGNORE INTO gap_ranges(root_session_id,generation,stage) SELECT ?1,?2,'unmapped'
        WHERE EXISTS(SELECT 1 FROM transcript_events e WHERE root_session_id=?1 AND generation=?2
          AND NOT EXISTS(SELECT 1 FROM revert_root_turns WHERE anchor=e.anchor_seq))",
        params![root, generation],
    )?;
    Ok(())
}
