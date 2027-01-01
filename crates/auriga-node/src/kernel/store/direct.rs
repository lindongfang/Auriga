use super::{AccessStore, Change};
use crate::kernel::approval::{NativeDecision, Pending};
use crate::kernel::session::{RunningTurn, Session, TurnFinishedNotice};
use anyhow::{Result, ensure};
use auriga_harness::GuardedPlugin;
use auriga_plugin_spi::{
    EphemeralStreamEvent,
    direct::{DriverEvent, Finish},
};
use auriga_protocol::OwnerKind;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;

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
    let next: String = tx.query_row(
        "SELECT CASE WHEN count(*)=0 THEN 'running' WHEN max(scope='tool_call') THEN
                    'waiting_approval' ELSE 'waiting_input' END FROM approval_requests WHERE
                    session_id=? AND lease_epoch=? AND decision IS NULL",
        params![id, epoch],
        |r| r.get(0),
    )?;
    state(tx, id, epoch, &next)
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

    pub fn snapshot(&self, allowed: &HashSet<String>) -> Result<(Vec<Session>, Vec<&Pending>)> {
        let mut sessions = self.sessions(None)?;
        sessions.retain(|s| allowed.contains(&s.workspace_id));
        let approvals = self
            .pending
            .values()
            .filter(|p| sessions.iter().any(|s| s.session_id == p.session_id))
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
        if let Action::Start(turn, driver) = action {
            self.running.insert(
                id.to_owned(),
                RunningTurn {
                    lease_epoch: receipt.lease_epoch,
                    turn_id: turn.into(),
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

    pub(crate) fn on_event(
        &mut self,
        id: &str,
        epoch: i64,
        event: DriverEvent,
        expires: i64,
    ) -> Result<Option<(TurnFinishedNotice, GuardedPlugin)>> {
        let active = self
            .running
            .get(id)
            .is_some_and(|turn| turn.lease_epoch == epoch);
        if !active {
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
                if let Some(p) = self.pending.values().find(|p| p.session_id == id && p.request_id == request).cloned() {
                    self.timeout(&p)?;
                }
            }
            DriverEvent::Dismiss(request) => {
                if let Some(p) = self.pending.values().find(|p| p.session_id == id && p.request_id == request).cloned() {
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
                self.write(|tx| {
                    state(tx, id, epoch, status)?;
                    tx.execute(
                        "UPDATE approval_requests SET decision='invalidated',decided_at=unixepoch()
                    WHERE session_id=? AND lease_epoch=? AND decision IS NULL",
                        params![id, epoch],
                    )?;
                    Ok(((), change))
                })?;
                let turn = self.running.remove(id).ok_or(Conflict)?;
                self.pending.retain(|_, p| p.session_id != id);
                if let Finish::Failed(text) = finish {
                    self.ephemeral(id, json!({"type":"error","text":text}))
                }
                return Ok(Some((TurnFinishedNotice {
                    session_id: id.to_owned(),
                    owner_kind: OwnerKind::Direct,
                    owner_id: id.to_owned(),
                    turn_id: turn.turn_id,
                }, turn.driver)));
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
    use super::*;
    use crate::kernel::events::ReplayCheck;
    use crate::kernel::session::fixture::driver;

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
        let (notice, _) = db.on_event("s", 1, completed(), 0)?.unwrap();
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
        let (notice, _) = db.on_event("s", next.lease_epoch, completed(), 0)?.unwrap();
        assert_eq!(notice.turn_id, "next");
        Ok(())
    }
}
