use super::{AccessStore, Change};
use crate::kernel::approval::{NativeDecision, Pending};
use crate::kernel::session::{
    Observation, RunningTurn, Session, SessionSnapshot, TurnFinishedNotice,
};
use anyhow::{Result, ensure};
use auriga_harness::GuardedPlugin;
use auriga_plugin_spi::{
    EphemeralStreamEvent,
    direct::{Activity, DriverEvent, Finish},
};
use auriga_protocol::OwnerKind;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub struct RequestKey {
    pub hash: [u8; 32],
    pub fingerprint: [u8; 32],
}

#[derive(Debug, Clone, Serialize)]
pub struct Receipt {
    pub session_id: String,
    pub lease_epoch: i64,
    pub outcome: String,
}

#[derive(Debug)]
pub struct Conflict;
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("请求已处理或会话状态已变化")
    }
}
impl std::error::Error for Conflict {}

pub enum Action<'a> {
    Create(&'a Session),
    Start(&'a str, &'a GuardedPlugin),
    Close,
    Interrupt,
    Steer,
    Decide(&'a Pending, &'a NativeDecision, &'a str),
}

pub(crate) enum TurnChange {
    Finished(TurnFinishedNotice, GuardedPlugin),
    BackgroundEnded(GuardedPlugin),
}

pub(super) fn recover(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "
        UPDATE commands SET outcome='undelivered' WHERE outcome='dispatching';
        UPDATE approval_requests SET decision='invalidated',decided_at=unixepoch() WHERE decision IS NULL;
        UPDATE turns SET state='interrupted' WHERE state IN ('running','waiting_approval','waiting_input');
        UPDATE managed_sessions SET state='interrupted',lease_epoch=lease_epoch+1
            WHERE state IN ('running','waiting_approval','waiting_input');",
    )?;
    Ok(())
}

pub(super) fn recover_observations(tx: &Transaction<'_>) -> Result<HashMap<String, Observation>> {
    let mut query = tx.prepare(
        "SELECT session_id FROM control_events WHERE topic='tasks_open' AND rowid IN (
            SELECT max(rowid) FROM control_events WHERE topic IN ('tasks_open','tasks_settled')
            GROUP BY session_id
        ) AND session_id IN (SELECT session_id FROM managed_sessions WHERE state <> 'closed')",
    )?;
    Ok(query
        .query_map([], |r| Ok((r.get(0)?, Observation::interrupted())))?
        .collect::<rusqlite::Result<_>>()?)
}

fn state(tx: &Transaction<'_>, id: &str, epoch: i64, value: &str) -> Result<()> {
    ensure!(
        tx.execute(
            "UPDATE managed_sessions SET state=? WHERE session_id=? AND lease_epoch=?",
            params![value, id, epoch]
        )? == 1,
        Conflict
    );
    ensure!(
        tx.execute(
            "UPDATE turns SET state=? WHERE session_id=? AND lease_epoch=?",
            params![value, id, epoch]
        )? == 1,
        Conflict
    );
    Ok(())
}

fn waiting(tx: &Transaction<'_>, id: &str, epoch: i64) -> Result<()> {
    // 后台任务仍可交互，但不能把已经结束的主回合改回运行中。
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM managed_sessions WHERE session_id=? AND lease_epoch=?
        AND state IN ('running','waiting_approval','waiting_input'))",
        params![id, epoch],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    let next: String = tx.query_row(
        "SELECT CASE WHEN count(*)=0 THEN 'running' WHEN max(scope='tool_call') THEN
                    'waiting_approval' ELSE 'waiting_input' END FROM approval_requests WHERE
                    session_id=? AND lease_epoch=? AND decision IS NULL",
        params![id, epoch],
        |r| r.get(0),
    )?;
    state(tx, id, epoch, &next)
}

fn invalidate(tx: &Transaction<'_>, approvals: &[String]) -> Result<()> {
    for id in approvals {
        tx.execute(
            "UPDATE approval_requests SET decision='invalidated',decided_at=unixepoch()
            WHERE approval_id=? AND decision IS NULL",
            [id],
        )?;
    }
    Ok(())
}

fn decide(
    tx: &Transaction<'_>,
    pending: &Pending,
    outcome: &str,
    device: Option<&str>,
) -> Result<()> {
    let changed = tx.execute(
        "UPDATE approval_requests SET decision=?1,device_id=?2,decided_at=unixepoch()
                    WHERE approval_id=?3 AND lease_epoch=?4 AND decision IS NULL AND (?1<>'approve'
                    AND ?1<>'input' OR expires_at>unixepoch())",
        params![outcome, device, pending.approval_id, pending.lease_epoch],
    )?;
    ensure!(changed == 1, Conflict);
    waiting(tx, &pending.session_id, pending.lease_epoch)
}

impl AccessStore {
    fn sessions(&self, id: Option<&str>) -> Result<Vec<Session>> {
        let mut q = self.db.prepare(
            "SELECT session_id,node_id,owner_kind,owner_id,workspace_id,driver_id,
                    native_ref,lease_epoch,state,input_tokens,output_tokens,capabilities FROM
                    managed_sessions WHERE (?1 IS NULL OR session_id=?1) AND state<>'closed' AND
                    workspace_id IN (SELECT workspace_id FROM workspaces) ORDER BY rowid DESC",
        )?;
        let rows = q.query_map([id], |r| {
            Ok(Session {
                session_id: r.get(0)?,
                node_id: r.get(1)?,
                owner_kind: r.get(2)?,
                owner_id: r.get(3)?,
                workspace_id: r.get(4)?,
                driver_id: r.get(5)?,
                native_ref: r.get(6)?,
                lease_epoch: r.get(7)?,
                state: r.get(8)?,
                input_tokens: r.get(9)?,
                output_tokens: r.get(10)?,
                capabilities: serde_json::from_str(&r.get::<_, String>(11)?).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        11,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn session(&self, id: &str) -> Result<Option<Session>> {
        Ok(self.sessions(Some(id))?.pop())
    }

    pub fn snapshot(
        &self,
        allowed: &HashSet<String>,
        now: i64,
    ) -> Result<(Vec<SessionSnapshot>, Vec<&Pending>)> {
        let mut sessions = self.sessions(None)?;
        sessions.retain(|s| allowed.contains(&s.workspace_id));
        let approvals: Vec<_> = self
            .pending
            .values()
            .filter(|p| {
                p.expires_at > now
                    && sessions
                        .iter()
                        .any(|s| s.session_id == p.session_id && s.lease_epoch == p.lease_epoch)
            })
            .collect();
        let main = Observation::default();
        let sessions = sessions
            .into_iter()
            .map(|s| {
                self.observations
                    .get(&s.session_id)
                    .unwrap_or(&main)
                    .snapshot(s, &approvals)
            })
            .collect();
        Ok((sessions, approvals))
    }

    pub fn approval(&self, id: &str) -> Option<Pending> {
        self.pending.get(id).cloned()
    }

    pub fn expired(&self, now: i64) -> Vec<Pending> {
        self.pending
            .values()
            .filter(|p| p.expires_at <= now)
            .cloned()
            .collect()
    }

    pub fn timeout(&mut self, p: &Pending) -> Result<()> {
        self.write(|tx| {
            decide(tx, p, "timeout", None)?;
            Ok(((), Some(Change::Session(p.session_id.clone()))))
        })?;
        self.pending.remove(&p.approval_id);
        Ok(())
    }

    pub fn receipt(&self, key: &RequestKey) -> Result<Option<Receipt>> {
        let found = self
            .db
            .query_row(
                "SELECT fingerprint,session_id,lease_epoch,outcome FROM commands WHERE
                    key_hash=?",
                [key.hash],
                |r| {
                    Ok((
                        r.get::<_, [u8; 32]>(0)?,
                        Receipt {
                            session_id: r.get(1)?,
                            lease_epoch: r.get(2)?,
                            outcome: r.get(3)?,
                        },
                    ))
                },
            )
            .optional()?;
        let Some((fingerprint, receipt)) = found else {
            return Ok(None);
        };
        ensure!(fingerprint == key.fingerprint, Conflict);
        Ok(Some(receipt))
    }

    pub fn delivered(&mut self, key: &RequestKey, result: Option<&str>) -> Result<()> {
        ensure!(
            self.db.execute(
                "UPDATE commands SET outcome=? WHERE key_hash=? AND outcome='dispatching'",
                params![result.unwrap_or("undelivered"), key.hash]
            )? == 1,
            Conflict
        );
        Ok(())
    }

    pub(crate) fn check_writer(&self, id: &str, action: Option<&str>) -> Result<()> {
        ensure!(
            self.observations
                .get(id)
                .is_none_or(|s| s.allows_start(action)),
            Conflict
        );
        Ok(())
    }

    pub fn accept(
        &mut self,
        key: &RequestKey,
        id: &str,
        epoch: i64,
        action: Action<'_>,
    ) -> Result<Receipt> {
        let mut receipt = Receipt {
            session_id: id.into(),
            lease_epoch: epoch,
            outcome: "accepted".into(),
        };
        self.write(|tx| {
            if matches!(action, Action::Start(..) | Action::Close) {
                // 切换租约会切断旧请求的回复路径。先完成原生回复或超时拒绝。
                let pending = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM approval_requests WHERE session_id=? AND lease_epoch=? AND decision IS NULL)",
                    params![id,epoch], |row| row.get::<_, bool>(0),
                )?;
                ensure!(!pending, Conflict);
            }
            let change = match action {
                Action::Create(s) => {
                    let count = tx.execute(
                        "INSERT OR IGNORE INTO managed_sessions(session_id,node_id,owner_kind,owner_id,
                    workspace_id,driver_id,native_ref,capabilities,state) VALUES (?,?, 'direct',?,?,
                    ?,?,?,'idle')",
                        params![id, s.node_id, id, s.workspace_id, s.driver_id, s.native_ref, s.capabilities.to_string()],
                    )?;
                    ensure!(count == 1, Conflict);
                    true
                }
                Action::Start(turn, _) => {
                    let changed = tx.execute(
                        "UPDATE managed_sessions SET state='running', lease_epoch=lease_epoch+1,
                    input_tokens=0,output_tokens=0 WHERE session_id=? AND lease_epoch=? AND state IN
                    ('idle','completed','failed','cancelled','interrupted')",
                        params![id, epoch],
                    )?;
                    ensure!(changed == 1, Conflict);
                    receipt.lease_epoch += 1;
                    tx.execute(
                        "INSERT INTO turns(turn_id,session_id,lease_epoch,state) VALUES (?,?,?,
                    'running')",
                        params![turn, id, receipt.lease_epoch],
                    )?;
                    true
                }
                Action::Close => {
                    let changed = tx.execute(
                        "UPDATE managed_sessions SET state='closed' WHERE session_id=? AND lease_epoch=?
                    AND state IN ('idle','completed','failed','cancelled','interrupted')",
                        params![id, epoch],
                    )?;
                    ensure!(changed == 1, Conflict);
                    true
                }
                Action::Interrupt | Action::Steer => {
                    let changed = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM managed_sessions WHERE session_id=? AND
                    lease_epoch=? AND state IN ('running','waiting_input','waiting_approval'))",
                        params![id, epoch],
                        |r| r.get::<_, bool>(0),
                    )?;
                    ensure!(changed, Conflict);
                    false
                }
                Action::Decide(p, result, device) => {
                    ensure!(p.lease_epoch == epoch && p.session_id == id, Conflict);
                    decide(tx, p, result.outcome(), Some(device))?;
                    receipt.outcome = result.outcome().into();
                    true
                }
            };
            let provisional = if matches!(action, Action::Create(_)) { "accepted" } else { "dispatching" };
            let count = tx.execute(
                "INSERT OR IGNORE INTO commands VALUES (?,?,?,?,?)",
                params![key.hash, key.fingerprint, id, receipt.lease_epoch, provisional],
            )?;
            ensure!(count == 1, Conflict);
            Ok(((), change.then(|| Change::Session(id.into()))))
        })?;
        if matches!(action, Action::Close) {
            self.running.remove(id);
            self.observations.remove(id);
        }
        if let Action::Start(turn, driver) = action {
            self.observations
                .entry(id.to_owned())
                .or_default()
                .next_turn();
            self.running.insert(
                id.to_owned(),
                RunningTurn {
                    lease_epoch: receipt.lease_epoch,
                    turn_id: Some(turn.into()),
                    driver: driver.clone(),
                    seen_requests: HashSet::new(),
                },
            );
        }
        if let Action::Decide(p, ..) = action {
            self.pending.remove(&p.approval_id);
        }
        Ok(receipt)
    }

    fn ephemeral(&mut self, id: &str, mut data: Value) {
        data["session_id"] = json!(id);
        self.events.publish_ephemeral(data.to_string());
        self.changed.send_replace(());
    }

    pub(crate) fn active_driver(&self, id: &str, epoch: i64) -> Result<GuardedPlugin> {
        self.running
            .get(id)
            .filter(|turn| turn.lease_epoch == epoch)
            .map(|turn| turn.driver.clone())
            .ok_or(Conflict.into())
    }

    pub(crate) fn running(&self, id: &str) -> bool {
        self.running.contains_key(id)
    }

    fn update_activity(&mut self, id: &str, event: Activity) -> Result<Option<TurnChange>> {
        let current = &self.observations[id];
        let mut next = current.clone();
        next.apply(&event);
        if &next == current {
            return Ok(None);
        }
        let ended: Vec<_> = self
            .pending
            .values()
            .filter(|p| {
                p.session_id == id && p.task_id.as_ref().is_some_and(|task| !next.contains(task))
            })
            .map(|p| p.approval_id.clone())
            .collect();
        let epoch = self.running[id].lease_epoch;
        self.write(|tx| {
            if !ended.is_empty() {
                invalidate(tx, &ended)?;
                waiting(tx, id, epoch)?;
            }
            Ok((
                (),
                Some(Change::Activity {
                    session: id.to_owned(),
                    settled: next.settled(),
                }),
            ))
        })?;
        for key in ended {
            self.pending.remove(&key);
        }
        let release = self.running[id].turn_id.is_none() && !next.running();
        self.observations.insert(id.to_owned(), next);
        Ok(if release {
            Some(TurnChange::BackgroundEnded(
                self.running.remove(id).ok_or(Conflict)?.driver,
            ))
        } else {
            None
        })
    }

    pub(crate) fn on_event(
        &mut self,
        id: &str,
        epoch: i64,
        event: DriverEvent,
        expires: i64,
    ) -> Result<Option<TurnChange>> {
        let lease = self
            .running
            .get(id)
            .filter(|turn| turn.lease_epoch == epoch);
        let (task_id, event) = match event {
            DriverEvent::Activity(_) if lease.is_none() => return Ok(None),
            DriverEvent::Activity(Activity::Signal { task_id, event }) => {
                if !self.observations[id].contains(&task_id)
                    || !matches!(
                        *event,
                        DriverEvent::Interaction { .. }
                            | DriverEvent::Dismiss(_)
                            | DriverEvent::TimedOut(_)
                            | DriverEvent::Stream(_)
                            | DriverEvent::Extension(_)
                    )
                {
                    return Ok(None);
                }
                (Some(task_id), *event)
            }
            DriverEvent::Activity(activity) => return self.update_activity(id, activity),
            other => (None, other),
        };
        if task_id.is_none() && !lease.is_some_and(|turn| turn.turn_id.is_some()) {
            if !matches!(
                &event,
                DriverEvent::ExternalUpdated | DriverEvent::Diverged(_)
            ) {
                return Ok(None);
            }
            // A rejected start can leave the native observer on the preceding lease.
            // Its invalidation carries no contents and never changes the session state.
            if !self.session(id)?.is_some_and(|s| {
                s.state != "closed"
                    && (s.lease_epoch == epoch
                        || (matches!(&event, DriverEvent::ExternalUpdated)
                            && epoch < s.lease_epoch))
            }) {
                return Ok(None);
            }
        }
        let change = Some(Change::Session(id.into()));
        match event {
            DriverEvent::Activity(_) => unreachable!("activity already routed"),
            DriverEvent::Bound(native) => {
                ensure!(!native.is_empty() && native.len() <= 4096, "原生会话标识无效");
                if self.session(id)?.and_then(|s| s.native_ref).as_ref() == Some(&native) {
                    return Ok(None);
                }
                self.write(|tx| {
                    let changed = tx.execute(
                        "UPDATE managed_sessions SET native_ref=? WHERE session_id=? AND native_ref IS NULL",
                        params![native, id],
                    )?;
                    ensure!(changed == 1, Conflict);
                    Ok(((), change))
                })?;
            }
            DriverEvent::Usage { input, output } => {
                self.write(|tx| {
                    tx.execute("UPDATE managed_sessions SET input_tokens=?,output_tokens=? WHERE session_id=?", params![input, output, id])?;
                    tx.execute(
                        "UPDATE turns SET input_tokens=?,output_tokens=? WHERE session_id=? AND
                    lease_epoch=?",
                        params![input, output, id, epoch],
                    )?;
                    Ok(((), change))
                })?;
            }
            DriverEvent::Interaction {
                request_id,
                kind,
                title,
                options,
                detail_json,
                expires_at,
            } => {
                let expires = expires_at.map_or(expires, |deadline| expires.min(deadline));
                let scope = Pending::scope_for(&kind)?;
                if self.running[id].seen_requests.contains(&request_id) {
                    return Ok(None);
                }
                let approval_id = hex::encode(super::access::random::<16>()?);
                self.write(|tx| {
                    tx.execute(
                        "INSERT INTO approval_requests(approval_id,session_id,lease_epoch,scope,kind,
                    expires_at) VALUES (?,?,?,?,?,?)",
                        params![approval_id, id, epoch, scope, kind, expires],
                    )?;
                    waiting(tx, id, epoch)?;
                    Ok(((), change))
                })?;
                self.running.get_mut(id).ok_or(Conflict)?.seen_requests.insert(request_id.clone());
                self.pending.insert(
                    approval_id.clone(),
                    Pending {
                        approval_id,
                        session_id: id.into(),
                        lease_epoch: epoch,
                        request_id,
                        task_id,
                        kind,
                        title,
                        options,
                        detail_json,
                        expires_at: expires,
                        scope,
                    },
                );
            }
            DriverEvent::TimedOut(request) => {
                if let Some(p) = self.pending.values().find(|p| p.session_id == id && p.task_id == task_id && p.request_id == request).cloned() {
                    self.timeout(&p)?;
                }
            }
            DriverEvent::Dismiss(request) => {
                if let Some(p) = self.pending.values().find(|p| p.session_id == id && p.task_id == task_id && p.request_id == request).cloned() {
                    self.write(|tx| {
                        decide(tx, &p, "dismissed", None)?;
                        Ok(((), change))
                    })?;
                    self.pending.remove(&p.approval_id);
                }
            }
            DriverEvent::Finished(finish) => {
                let status = match &finish {
                    Finish::Completed => "completed",
                    Finish::Cancelled => "cancelled",
                    Finish::Failed(_) => "failed",
                };
                let closed: Vec<_> = self.pending.values().filter(|p| {
                    p.session_id == id && p.task_id.is_none()
                }).map(|p| p.approval_id.clone()).collect();
                self.write(|tx| {
                    state(tx, id, epoch, status)?;
                    invalidate(tx,&closed)?;
                    Ok(((), change))
                })?;
                for key in closed {
                    self.pending.remove(&key);
                }
                let turn = self.running.get_mut(id).ok_or(Conflict)?;
                let turn_id = turn.turn_id.take().ok_or(Conflict)?;
                let driver = turn.driver.clone();
                if !self.observations[id].running() {
                    self.running.remove(id);
                }
                if let Finish::Failed(text) = finish {
                    self.ephemeral(id, json!({"type":"error","text":text}))
                }
                return Ok(Some(TurnChange::Finished(TurnFinishedNotice {
                    session_id: id.to_owned(),
                    owner_kind: OwnerKind::Direct,
                    owner_id: id.to_owned(),
                    turn_id,
                }, driver)));
            }
            DriverEvent::Stream(chunk) => {
                let (role, text) = match chunk {
                    EphemeralStreamEvent::TextDelta(v) => ("assistant", v),
                    EphemeralStreamEvent::ReasoningDelta(v) => ("reasoning", v),
                    EphemeralStreamEvent::ToolOutputChunk(v) => ("tool", v),
                };
                self.ephemeral(id, json!({"type":"stream","role":role,"text":text}))
            }
            DriverEvent::Extension(x) => self.ephemeral(
                id,
                json!({
                    "type":"extension","text":x.summary,"namespace":x.namespace,
                    "event_type":x.event_type,"payload_json":x.payload_json,"display_hint":x.display_hint
                }),
            ),
            DriverEvent::ExternalUpdated => self.ephemeral(id, json!({"type":"external"})),
            DriverEvent::Diverged(text) => self.ephemeral(id, json!({"type":"diverged","text":text})),
        }
        Ok(None)
    }
}
#[cfg(test)]
mod tests {
    mod boundaries;

    use super::*;
    use crate::kernel::events::ReplayCheck;
    use crate::kernel::session::fixture::driver;
    use auriga_plugin_spi::direct::Activity;

    fn key(n: u8) -> RequestKey {
        RequestKey {
            hash: [n; 32],
            fingerprint: [n; 32],
        }
    }

    fn begin(dir: &std::path::Path) -> Result<AccessStore> {
        let mut db = AccessStore::open(dir, Some(&[dir.to_owned()]))?;
        let session = Session {
            session_id: "s".into(),
            owner_id: "s".into(),
            node_id: db.node_id().into(),
            owner_kind: "direct".into(),
            workspace_id: db.workspaces()?.remove(0).workspace_id,
            driver_id: "plugin.test.echo".into(),
            native_ref: None,
            lease_epoch: 0,
            state: "idle".into(),
            input_tokens: 0,
            output_tokens: 0,
            capabilities: json!({}),
        };
        db.accept(&key(1), "s", 0, Action::Create(&session))?;
        let receipt = db.accept(&key(2), "s", 0, Action::Start("t", &driver()))?;
        assert_eq!(receipt.lease_epoch, 1);
        assert!(
            db.accept(&key(3), "s", 0, Action::Start("duplicate", &driver()))
                .is_err()
        );
        assert!(db.receipt(&key(3))?.is_none());
        db.on_event("s", 1, DriverEvent::Bound("ref".into()), 0)?;
        Ok(db)
    }

    fn request(db: &mut AccessStore, expires: i64) -> Result<Pending> {
        db.on_event("s", 1, interaction(), expires)?;
        Ok(db.expired(expires).remove(0))
    }

    fn snapshot(db: &AccessStore, now: i64) -> Result<Value> {
        let allowed = HashSet::from([db.workspaces()?.remove(0).workspace_id]);
        let (sessions, approvals) = db.snapshot(&allowed, now)?;
        Ok(json!({"session":sessions[0],"approvals":approvals}))
    }

    fn task(event: DriverEvent) -> DriverEvent {
        DriverEvent::Activity(Activity::Signal {
            task_id: "child".into(),
            event: Box::new(event),
        })
    }

    #[test]
    fn child_approval_and_wake_do_not_reopen_or_mask_the_main_result() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let emit = |db: &mut AccessStore, e| db.on_event("s", 1, e, i64::MAX);
        let start = || DriverEvent::Activity(Activity::Started("child".into()));
        let end = || DriverEvent::Activity(Activity::Ended("child".into()));
        assert_eq!(snapshot(&db, 0)?["session"]["activity"]["scope"], "main");
        emit(&mut db, task(interaction()))?;
        assert!(db.pending.is_empty());
        emit(&mut db, start())?;
        let before = db.events().cursor();
        emit(&mut db, start())?;
        assert_eq!(db.events().cursor(), before);
        let mut confirm = interaction();
        if let DriverEvent::Interaction {
            request_id, kind, ..
        } = &mut confirm
        {
            *request_id = "parent".into();
            *kind = "confirm".into();
        }
        emit(&mut db, confirm)?;
        emit(&mut db, task(interaction()))?;
        let data = snapshot(&db, 0)?;
        assert_eq!(data["session"]["activity"]["status"], "waiting_approval");
        assert_eq!(data["approvals"].as_array().unwrap().len(), 2);
        let p = db
            .pending
            .values()
            .find(|p| p.scope == "tool_call")
            .unwrap()
            .clone();
        assert!(emit(&mut db, DriverEvent::Finished(Finish::Completed))?.is_some());
        assert!(db.running("s"));
        let data = snapshot(&db, 0)?;
        assert_eq!(data["session"]["state"], "completed");
        assert_eq!(data["session"]["activity"]["status"], "waiting_approval");
        assert_eq!(data["approvals"].as_array().unwrap().len(), 1);
        db.accept(
            &key(4),
            "s",
            1,
            Action::Decide(&p, &NativeDecision::Deny, "phone"),
        )?;
        assert_eq!(db.session("s")?.unwrap().state, "completed");
        assert_eq!(
            snapshot(&db, 0)?["session"]["activity"]["status"],
            "running"
        );
        emit(&mut db, task(interaction()))?;
        assert!(db.pending.is_empty());
        let before = db.events().cursor();
        let chunk = || DriverEvent::Stream(EphemeralStreamEvent::TextDelta("woken".into()));
        emit(&mut db, chunk())?;
        emit(&mut db, task(DriverEvent::Finished(Finish::Cancelled)))?;
        assert_eq!(db.events().cursor(), before);
        emit(&mut db, task(chunk()))?;
        assert!(
            matches!(db.events().replay_since(&before),ReplayCheck::Resume{missed_events} if missed_events.len()==1 && missed_events[0].payload.contains("woken"))
        );
        emit(&mut db, end())?;
        assert!(!db.running("s"));
        let before = db.events().cursor();
        emit(&mut db, end())?;
        emit(&mut db, start())?;
        assert_eq!(db.events().cursor(), before);
        let data = snapshot(&db, 0)?;
        assert_eq!(
            data["session"]["activity"],
            json!({"scope":"tasks","sync":"current","status":"idle"})
        );
        assert_eq!(data["session"]["state"], "completed");
        Ok(())
    }

    #[test]
    fn pending_priority_uses_only_live_requests_and_never_replaces_an_unknown_state_with_idle()
    -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        db.on_event(
            "s",
            1,
            DriverEvent::Activity(Activity::Started("child".into())),
            0,
        )?;
        let mut confirm = interaction();
        if let DriverEvent::Interaction {
            request_id, kind, ..
        } = &mut confirm
        {
            *request_id = "reply".into();
            *kind = "confirm".into();
        }
        db.on_event("s", 1, confirm, 25)?;
        db.on_event("s", 1, task(interaction()), 10)?;
        let status = |db: &AccessStore, t| -> Result<Value> {
            Ok(snapshot(db, t)?["session"]["activity"]["status"].clone())
        };
        assert_eq!(status(&db, 1)?, "waiting_approval");
        assert_eq!(status(&db, 10)?, "waiting_input");
        assert_eq!(status(&db, 25)?, "running");
        assert_eq!(snapshot(&db, 25)?["approvals"], json!([]));
        db.on_event("s", 1, DriverEvent::Activity(Activity::Lost), 0)?;
        assert_eq!(status(&db, 1)?, "waiting_input");
        assert_eq!(db.pending.len(), 1);
        assert_eq!(db.session("s")?.unwrap().state, "waiting_input");
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        assert_eq!(snapshot(&db, 1)?["session"]["activity"]["sync"], "unknown");
        assert_eq!(status(&db, 1)?, Value::Null);
        drop(db);
        let db = AccessStore::open(tmp.path(), None)?;
        assert_eq!(status(&db, 1)?, Value::Null);
        Ok(())
    }

    #[test]
    fn only_the_new_lease_can_reestablish_a_task_and_accept_its_requests() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let start = || DriverEvent::Activity(Activity::Started("child".into()));
        let end = || DriverEvent::Activity(Activity::Ended("child".into()));
        let done = || DriverEvent::Finished(Finish::Completed);
        db.on_event("s", 1, start(), 0)?;
        db.on_event("s", 1, done(), 0)?;
        db.on_event("s", 1, task(interaction()), i64::MAX)?;
        let original = db.expired(i64::MAX).pop().unwrap();
        assert!(db.accept(&key(8), "s", 1, Action::Close).is_err());
        assert!(
            db.accept(&key(8), "s", 1, Action::Start("new", &driver()))
                .is_err()
        );
        assert!(db.approval(&original.approval_id).is_some());
        db.accept(
            &key(7),
            "s",
            1,
            Action::Decide(&original, &NativeDecision::Deny, "phone"),
        )?;
        let next = db
            .accept(&key(8), "s", 1, Action::Start("new", &driver()))?
            .lease_epoch;
        assert_eq!(snapshot(&db, 0)?["session"]["activity"]["sync"], "unknown");
        assert!(db.approval(&original.approval_id).is_none());
        assert!(
            db.accept(
                &key(9),
                "s",
                1,
                Action::Decide(&original, &NativeDecision::Approve, "phone")
            )
            .is_err()
        );
        db.on_event("s", next, start(), 0)?;
        db.on_event("s", next, done(), 0)?;
        db.on_event("s", next, task(interaction()), i64::MAX)?;
        let current = db.expired(i64::MAX).pop().unwrap();
        assert_ne!(current.approval_id, original.approval_id);
        let cursor = db.events().cursor();
        db.on_event("s", 1, end(), 0)?;
        db.on_event("s", 1, task(DriverEvent::Dismiss("request".into())), 0)?;
        db.on_event("s", 1, DriverEvent::Activity(Activity::Lost), 0)?;
        assert_eq!(db.events().cursor(), cursor);
        assert!(db.approval(&current.approval_id).is_some());
        db.on_event("s", next, end(), 0)?;
        assert!(db.approval(&current.approval_id).is_none());
        assert_eq!(snapshot(&db, 0)?["session"]["activity"]["status"], "idle");
        drop(db);
        let db = AccessStore::open(tmp.path(), None)?;
        assert_eq!(snapshot(&db, 0)?["session"]["activity"]["status"], "idle");
        Ok(())
    }

    #[test]
    fn a_native_writer_keeps_its_channel_for_reads_and_releases_it_on_commit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        db.on_event(
            "s",
            1,
            DriverEvent::Activity(Activity::Writer {
                task_id: "writer".into(),
                read_only_actions: vec!["inspect".into()],
            }),
            0,
        )?;
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        db.check_writer("s", Some("inspect"))?;
        assert!(db.check_writer("s", None).is_err());
        assert!(db.check_writer("s", Some("compact")).is_err());
        let end = || DriverEvent::Activity(Activity::Ended("writer".into()));
        db.db.execute_batch("CREATE TEMP TRIGGER reject_activity BEFORE INSERT ON control_events BEGIN SELECT RAISE(ABORT,'test'); END;")?;
        let before = db.events().cursor();
        assert!(db.on_event("s", 1, end(), 0).is_err());
        assert_eq!(db.events().cursor(), before);
        assert!(db.check_writer("s", None).is_err());
        db.db.execute_batch("DROP TRIGGER reject_activity")?;
        assert!(matches!(
            db.on_event("s", 1, end(), 0)?,
            Some(TurnChange::BackgroundEnded(_))
        ));
        db.check_writer("s", None)?;
        assert_eq!(snapshot(&db, 0)?["session"]["activity"]["status"], "idle");
        Ok(())
    }

    #[test]
    fn unconfirmed_background_work_survives_restart_as_unknown_without_native_identifiers()
    -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let marker = "private-native-task-identity";
        db.on_event(
            "s",
            1,
            DriverEvent::Activity(Activity::Started(marker.into())),
            0,
        )?;
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        drop(db);
        let db = AccessStore::open(tmp.path(), None)?;
        let data = snapshot(&db, 0)?;
        assert_eq!(data["session"]["state"], "completed");
        assert_eq!(data["session"]["activity"]["status"], Value::Null);
        assert_eq!(data["session"]["activity"]["sync"], "unknown");
        assert!(db.snapshot(&HashSet::new(), 0)?.0.is_empty());
        drop(db);
        for file in std::fs::read_dir(tmp.path())? {
            let bytes = std::fs::read(file?.path())?;
            assert!(!bytes.windows(marker.len()).any(|w| w == marker.as_bytes()));
        }
        Ok(())
    }

    #[test]
    fn conflicting_decisions_do_not_overwrite_first_audit_or_reopen_approval() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let p = request(&mut db, i64::MAX)?;
        assert_eq!(db.session("s")?.unwrap().state, "waiting_approval");
        assert_eq!(
            p.response("input", Some("yes".into()), 1),
            NativeDecision::Deny
        );
        assert!(
            db.accept(
                &key(4),
                "s",
                2,
                Action::Decide(&p, &NativeDecision::Approve, "phone")
            )
            .is_err()
        );
        db.accept(
            &key(4),
            "s",
            1,
            Action::Decide(&p, &NativeDecision::Deny, "phone"),
        )?;
        assert!(
            db.accept(
                &key(5),
                "s",
                1,
                Action::Decide(&p, &NativeDecision::Approve, "desktop")
            )
            .is_err()
        );
        assert!(db.timeout(&p).is_err());
        db.delivered(&key(4), Some("deny"))?;
        assert_eq!(db.receipt(&key(4))?.unwrap().outcome, "deny");
        assert!(
            db.receipt(&RequestKey {
                hash: key(4).hash,
                fingerprint: key(5).fingerprint
            })
            .is_err()
        );
        let audit: String = db.db.query_row(
            "SELECT decision||device_id FROM approval_requests",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(audit, "denyphone");
        assert_eq!(db.session("s")?.unwrap().state, "running");
        Ok(())
    }

    #[test]
    fn stale_leases_can_only_invalidate_native_history_while_open() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        assert!(
            db.accept(&key(3), "s", 0, Action::Start("stale", &driver()))
                .is_err()
        );
        db.accept(&key(4), "s", 1, Action::Start("new", &driver()))?;
        db.on_event(
            "s",
            2,
            DriverEvent::Finished(Finish::Failed("busy".into())),
            0,
        )?;
        let before = db.events().cursor();
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        db.on_event("s", 1, DriverEvent::ExternalUpdated, 0)?;
        assert!(
            matches!(db.events().replay_since(&before), ReplayCheck::Resume { missed_events }
            if missed_events.len() == 1 && missed_events[0].payload.contains("external"))
        );
        assert_eq!(db.session("s")?.unwrap().state, "failed");
        db.accept(&key(5), "s", 2, Action::Close)?;
        let closed = db.events().cursor();
        db.on_event("s", 1, DriverEvent::ExternalUpdated, 0)?;
        assert_eq!(closed, db.events().cursor());
        Ok(())
    }

    #[test]
    fn crash_recovery_invalidates_old_requests_without_copying_messages() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let cursor = db.events().cursor();
        let marker = "secret-stream-\u{2028}\u{2029}";
        db.on_event(
            "s",
            1,
            DriverEvent::Stream(EphemeralStreamEvent::TextDelta(marker.into())),
            0,
        )?;
        assert!(
            matches!(db.events().replay_since(&cursor),ReplayCheck::Resume{missed_events} if missed_events[0].payload.contains(marker))
        );
        let p = request(&mut db, i64::MAX)?;
        drop(db);
        let mut db = AccessStore::open(tmp.path(), None)?;
        let s = db.session("s")?.unwrap();
        assert_eq!(s.state, "interrupted");
        assert_eq!(s.native_ref.as_deref(), Some("ref"));
        assert!(db.approval(&p.approval_id).is_none());
        assert!(
            db.accept(
                &key(5),
                "s",
                1,
                Action::Decide(&p, &NativeDecision::Approve, "phone")
            )
            .is_err()
        );
        let next = db.accept(
            &key(6),
            "s",
            s.lease_epoch,
            Action::Start("resume", &driver()),
        )?;
        db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
        assert_eq!(db.session("s")?.unwrap().state, "running");
        db.on_event(
            "s",
            next.lease_epoch,
            DriverEvent::Finished(Finish::Cancelled),
            0,
        )?;
        assert_eq!(db.session("s")?.unwrap().state, "cancelled");
        drop(db);
        for file in std::fs::read_dir(tmp.path())? {
            let bytes = std::fs::read(file?.path())?;
            for text in [marker, "secret-interaction-text"] {
                assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
            }
        }
        Ok(())
    }

    #[test]
    fn timed_out_interactions_can_never_be_approved() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let p = request(&mut db, 50)?;
        assert!(db.expired(49).is_empty());
        assert!(matches!(
            p.response("approve", None, 50),
            NativeDecision::Timeout
        ));
        assert!(
            db.accept(
                &key(7),
                "s",
                1,
                Action::Decide(&p, &NativeDecision::Approve, "phone")
            )
            .is_err()
        );
        db.timeout(&p)?;
        assert!(db.expired(51).is_empty());
        assert_eq!(db.session("s")?.unwrap().state, "running");
        Ok(())
    }

    fn interaction() -> DriverEvent {
        DriverEvent::Interaction {
            request_id: "request".into(),
            kind: "tool_call".into(),
            title: "secret-interaction-text".into(),
            options: vec!["approve".into(), "deny".into()],
            detail_json: "{}".into(),
            expires_at: None,
        }
    }

    #[test]
    fn resolved_interactions_stay_closed_until_the_next_turn() -> Result<()> {
        for outcome in ["approve", "deny", "timeout", "dismissed"] {
            let tmp = tempfile::tempdir()?;
            let mut db = begin(tmp.path())?;
            let p = request(&mut db, i64::MAX)?;
            match outcome {
                "timeout" => {
                    db.on_event("s", 1, DriverEvent::TimedOut(p.request_id.clone()), 0)?;
                }
                "dismissed" => {
                    db.on_event("s", 1, DriverEvent::Dismiss(p.request_id.clone()), 0)?;
                }
                _ => {
                    db.accept(
                        &key(4),
                        "s",
                        1,
                        Action::Decide(&p, &p.response(outcome, None, 1), "phone"),
                    )?;
                    db.delivered(&key(4), Some(outcome))?;
                }
            }
            let before = db.events().cursor();
            db.on_event("s", 1, interaction(), i64::MAX)?;
            assert!(db.expired(i64::MAX).is_empty(), "{outcome}");
            assert_eq!(db.session("s")?.unwrap().state, "running");
            assert_eq!(db.events().cursor(), before);

            db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
            let next = db.accept(&key(5), "s", 1, Action::Start("next", &driver()))?;
            db.on_event("s", next.lease_epoch, interaction(), i64::MAX)?;
            let cards = db.expired(i64::MAX);
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].lease_epoch, next.lease_epoch);
            assert_ne!(cards[0].approval_id, p.approval_id);
        }
        Ok(())
    }

    #[test]
    fn rolled_back_interaction_can_be_registered_again() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let before = db.events().cursor();
        db.db.execute_batch(
            "CREATE TEMP TRIGGER reject_change BEFORE INSERT ON control_events
             BEGIN SELECT RAISE(ABORT,'test'); END;",
        )?;
        assert!(db.on_event("s", 1, interaction(), i64::MAX).is_err());
        assert_eq!(db.events().cursor(), before);
        assert!(db.expired(i64::MAX).is_empty());
        assert_eq!(db.session("s")?.unwrap().state, "running");
        db.db.execute_batch("DROP TRIGGER reject_change")?;
        db.on_event("s", 1, interaction(), i64::MAX)?;
        assert_eq!(db.expired(i64::MAX).len(), 1);
        assert_eq!(db.session("s")?.unwrap().state, "waiting_approval");
        Ok(())
    }

    #[test]
    fn finish_notifies_once_after_commit_and_never_ends_the_next_turn() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let p = request(&mut db, i64::MAX)?;
        let before = db.events().cursor();
        let completed = || DriverEvent::Finished(Finish::Completed);
        db.db.execute_batch(
            "CREATE TEMP TRIGGER reject_finish BEFORE INSERT ON control_events
             BEGIN SELECT RAISE(ABORT,'test'); END;",
        )?;
        assert!(db.on_event("s", 1, completed(), 0).is_err());
        assert_eq!(db.events().cursor(), before);
        assert!(db.running("s"));
        assert_eq!(db.session("s")?.unwrap().state, "waiting_approval");
        assert!(db.approval(&p.approval_id).is_some());

        db.db.execute_batch("DROP TRIGGER reject_finish")?;
        let Some(TurnChange::Finished(notice, _)) = db.on_event("s", 1, completed(), 0)? else {
            panic!("missing turn completion");
        };
        assert_eq!(notice.session_id, "s");
        assert_eq!(notice.owner_kind, OwnerKind::Direct);
        assert_eq!(notice.owner_id, "s");
        assert_eq!(notice.turn_id, "t");
        assert!(!db.running("s"));
        assert_eq!(db.session("s")?.unwrap().state, "completed");
        assert!(db.approval(&p.approval_id).is_none());
        assert!(db.timeout(&p).is_err());
        assert!(db.on_event("s", 1, completed(), 0)?.is_none());

        let next = db.accept(&key(4), "s", 1, Action::Start("next", &driver()))?;
        let cursor = db.events().cursor();
        let late = DriverEvent::Finished(Finish::Failed("late".into()));
        for event in [late, completed()] {
            assert!(db.on_event("s", 1, event, 0)?.is_none());
        }
        assert_eq!(db.events().cursor(), cursor);
        let active = db.session("s")?.unwrap();
        assert_eq!(active.lease_epoch, next.lease_epoch);
        assert_eq!(active.state, "running");
        let Some(TurnChange::Finished(notice, _)) =
            db.on_event("s", next.lease_epoch, completed(), 0)?
        else {
            panic!("missing next turn completion");
        };
        assert_eq!(notice.turn_id, "next");
        Ok(())
    }
}
