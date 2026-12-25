//! 每版从同一组有效的签名记录和命令出发，只在关库副本内还原历史布局。
use super::*;
use auriga_node::test_support::control_port::{PersistentIdempotencyLookup as Lookup, Receipt};

pub(super) fn backups(dir: &Path) -> Vec<PathBuf> {
    let path = dir.join("backups");
    if !path.is_dir() {
        return vec![];
    }
    fs::read_dir(path)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("control.db.bak.")
        })
        .collect()
}
fn version(db: &Connection) -> u32 {
    db.query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}
pub(super) fn count(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

impl Source {
    fn to_old(&self, db: &Connection) {
        db.execute_batch("DROP TABLE command_idempotency;
            CREATE TABLE command_idempotency(client_id TEXT NOT NULL,request_id TEXT NOT NULL,fingerprint TEXT NOT NULL,
            outcome_json TEXT NOT NULL,created_at_ms INTEGER NOT NULL,PRIMARY KEY(client_id,request_id));
            CREATE INDEX idx_command_idempotency_client_time ON command_idempotency(client_id,created_at_ms DESC);").unwrap();
        for (key, outcome) in &self.commands {
            let (client, fp, time) = &self.rows[*key];
            let mut old = serde_json::to_value(outcome).unwrap();
            if *key == "rename" {
                let data = &mut old["response"]["data"];
                data["title"] = json!("before");
                data["workspacePath"] = json!("/private/old");
                data["idleWarning"] = json!({"triggeredAtMs":1,"idleSecs":34});
            }
            if matches!(outcome, CommandOutcome::Err { .. }) {
                old["message"] = json!("private old failure");
            }
            // 旧端没有绑定主体的证明。
            db.execute(
                "INSERT INTO command_idempotency VALUES(?1,?2,?3,?4,?5)",
                (client, key, &fp[..64], old.to_string(), time),
            )
            .unwrap();
        }
    }

    pub(super) fn build_layout(&mut self) {
        fs::copy(self.data().join("control.db"), self.raw()).unwrap();
        let db = Connection::open(self.raw()).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            DELETE FROM command_idempotency WHERE request_id NOT IN ('rename','failure','grant','invalid','enable','binding');").unwrap();
        for (key, _) in &self.commands {
            let row=db.query_row("SELECT client_id,fingerprint,created_at_ms FROM command_idempotency WHERE request_id=?1",[key],
                |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
            self.rows.insert((*key).into(), row);
        }
        assert_eq!(self.rows.len(), 6);
        assert_eq!(self.rows["binding"].1.len(), 129);
        if !self.layout.typed() {
            self.to_old(&db);
        }
        if self.layout.recovery() {
            db.execute("INSERT OR REPLACE INTO transcript_recovery(session_id,generation,pair_id,watermark) VALUES(?1,'tg1_0000000000000001_0000000000000001','pair',42)",[&self.session]).unwrap();
        } else {
            db.execute_batch("DROP TABLE transcript_recovery;DROP TABLE session_provenance;")
                .unwrap();
        }
        for (letter, accepted) in [("a", true), ("b", false)] {
            let event = letter.repeat(64);
            db.execute("INSERT INTO extension_publication VALUES(?1)", [&event])
                .unwrap();
            assert_eq!(
                db.execute(
                    "INSERT INTO extension_delivery(id,event,kind,epoch,attempts,due,accepted)
                SELECT id,?1,kind,epoch,1,0,?2 FROM extension_grants WHERE id='counter' AND kind=1",
                    (&event, accepted)
                )
                .unwrap(),
                1
            );
        }
        db.pragma_update(None, "user_version", self.layout.version())
            .unwrap();
        self.check_old(&db);
    }

    pub(super) fn versions(&self, db: &Connection, upgraded: bool) {
        assert_eq!(
            version(db),
            if upgraded { 9 } else { self.layout.version() }
        );
        let typed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('command_idempotency') WHERE name='receipt_version')",[],|r|r.get(0)).unwrap();
        assert_eq!(typed, upgraded || self.layout.typed());
        for name in ["transcript_recovery", "session_provenance"] {
            assert_eq!(
                db.table_exists(None, name).unwrap(),
                upgraded || self.layout.recovery()
            );
        }
        if self.layout.recovery() {
            let point: (i64, String) = db
                .query_row(
                    "SELECT watermark,pair_id FROM transcript_recovery WHERE session_id=?1",
                    [&self.session],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(point, (42, "pair".into()));
        }
        let title: String = db
            .query_row(
                "SELECT title FROM sessions WHERE session_id=?1",
                [&self.session],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "later");
    }

    pub(super) fn check_old(&self, db: &Connection) {
        self.versions(db, false);
        assert_eq!(count(db, "command_idempotency"), 6);
        assert_eq!(count(db, "paired_devices"), 2);
        assert_eq!(count(db, "push_targets"), 1);
        assert_eq!(count(db, "extension_delivery"), 2);
        let state: (String, String) = db
            .query_row(
                "SELECT node_id,identity_fingerprint FROM node_identity",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(state.0 == self.node && state.1 == self.fingerprint);
        if !self.layout.typed() {
            let old: String = db
                .query_row(
                    "SELECT outcome_json FROM command_idempotency WHERE request_id='rename'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(old.contains("idleWarning") && old.contains("/private/old"));
        }
    }

    pub(super) fn check_receipts(&self, db: &Connection, restored: bool) {
        self.versions(db, true);
        for (key, (client, hash, time)) in &self.rows {
            let removed = restored && self.cleared(key);
            let n: i64 = db
                .query_row(
                    "SELECT count(*) FROM command_idempotency WHERE request_id=?1 AND client_id=?2",
                    (key, client),
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, i64::from(!removed), "key {key}");
            if removed {
                continue;
            }
            let (fp,kind,v,payload,first):(String,String,u32,String,i64)=db.query_row(
                "SELECT fingerprint,kind,receipt_version,payload,created_at_ms FROM command_idempotency WHERE request_id=?1 AND client_id=?2",
                (key,client),|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
            let expected = if self.layout.typed() {
                hash.as_str()
            } else {
                &hash[..64]
            };
            assert!(fp == expected && first == *time && v == 1);
            assert!(!payload.contains("private") && !payload.contains("idleWarning"));
            let data: Value = serde_json::from_str(&payload).unwrap();
            match key.as_str() {
                "rename" => {
                    assert_eq!(kind, "SessionRename");
                    assert!(data.eq(&json!({"SessionRename":{"session_id":self.session}})));
                }
                "grant" | "enable" => {
                    assert_eq!(kind, "ReadOnlyExtension");
                    let revision = if key == "grant" { 2 } else { 1 };
                    assert_eq!(
                        data["ReadOnlyExtension"]["revision"].as_i64(),
                        self.layout.typed().then_some(revision)
                    );
                }
                "binding" if self.layout.typed() => assert_eq!(kind, "PushTargetRegister"),
                "failure" | "invalid" if self.layout.typed() => {
                    assert_eq!(
                        kind,
                        if key == "invalid" {
                            "ReadOnlyExtension"
                        } else {
                            "Failure"
                        }
                    );
                    assert_eq!(
                        data["Failure"]["extension"].as_bool(),
                        Some(key == "invalid")
                    );
                }
                _ => {
                    assert_eq!(kind, "Unavailable");
                    assert_eq!(data.as_str(), Some("Unavailable"));
                }
            }
        }
    }

    fn cleared(&self, key: &str) -> bool {
        matches!(key, "enable" | "grant") || key == "invalid" && self.layout.typed()
    }

    pub(super) fn indexes(&self, path: &Path, restored: bool, rotated: bool) {
        let store = SqliteControlStore::open(path, ControlStoreConfig::default()).unwrap();
        for (key, (client, hash, _)) in &self.rows {
            let exists = !(rotated || restored && self.cleared(key));
            assert_eq!(
                store
                    .has_persistent_key(client, key, now(), WINDOW)
                    .unwrap(),
                exists
            );
            let result = store
                .check_persistent_idempotency(client, key, hash, now(), WINDOW)
                .unwrap();
            if exists {
                assert!(matches!(result, Lookup::Replay(_)));
                if key == "binding" {
                    let unproven = format!("{}:other", &hash[..64]);
                    assert_eq!(
                        store
                            .check_persistent_idempotency(client, key, &unproven, now(), WINDOW)
                            .unwrap(),
                        Lookup::Replay(Receipt::Unavailable)
                    );
                }
            } else {
                assert_eq!(result, Lookup::Fresh);
            }
        }
        store.shutdown().unwrap();
    }
    pub(super) fn upgrade(&self, path: &Path) {
        assert!(backups(&self.data()).is_empty());
        self.indexes(path, false, false);
        let backups = backups(&self.data());
        assert_eq!(backups.len(), usize::from(self.layout != Layout::V9));
        if let Some(old) = backups.first() {
            self.check_old(&read(old));
        }
        let db = read(path);
        self.check_receipts(&db, false);
        assert_eq!(count(&db, "extension_publication"), 2);
        let detail: (i64, i64, i64) = db
            .query_row(
                "SELECT count(*),sum(accepted),min(epoch) FROM extension_delivery",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(detail, (2, 1, 2));
    }
}
