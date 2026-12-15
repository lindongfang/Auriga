//! DREG-007/008 宿主命令、控制端口及真实磁盘行分层验证。
use super::{
    ControlStore, ControlStoreConfig, PersistentIdempotencyEntry, SessionRecord,
    SqliteControlStore, WorkspaceRecord, tests::TempTestDir,
};
use crate::domain::ops::{
    CommandDurability, TwoTierIdempotencyService as Service, command_durability, current_unix_ms,
};
use crate::ports::control_store::Receipt;
use auriga_protocol::{
    self as w, CommandOutcome as O, CommandPayload as C, CommandResponse as R,
    ContractErrorCategory as Error,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, sync::Arc};

mod samples;
mod window;

const OWNER: &str = "local:owner";

fn open(path: &Path) -> Arc<SqliteControlStore> {
    Arc::new(SqliteControlStore::open(path, ControlStoreConfig::default()).unwrap())
}

fn fingerprint(command: &C, subject: &str) -> String {
    let encoded = serde_json::to_vec(command).unwrap();
    let hash = format!("{:x}", Sha256::digest(encoded));
    if subject.is_empty() {
        hash
    } else {
        format!("{hash}:{subject}")
    }
}

fn rename(session: &str, title: &str) -> C {
    C::SessionRename(w::SessionRenameParams {
        session_id: session.into(),
        title: Some(title.into()),
    })
}
fn extension(operation: w::ExtensionOp) -> C {
    C::ReadOnlyExtension(w::ExtensionCommand {
        node_id: "n".into(),
        extension_id: "observer".into(),
        operation,
        kind: None,
    })
}

struct Expected {
    client: &'static str,
    key: String,
    subject: String,
    command: C,
    result: O,
    kind: &'static str,
    payload: Value,
}

fn cases() -> Vec<Expected> {
    use p256::pkcs8::EncodePublicKey as _;
    let public = p256::SecretKey::from_slice(&[0x31; 32])
        .unwrap()
        .public_key()
        .to_public_key_der()
        .unwrap();
    let public = public.as_bytes();
    let digest = format!("{:x}", Sha256::digest(public));
    let mut kinds = BTreeSet::new();
    let mut cases: Vec<_> = samples::all(public)
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            kinds.insert(s.kind);
            let (client, subject) = match &s.command {
                C::PushTargetRegister(_) | C::PushTargetUnregister(_) => {
                    ("device:d", digest.clone())
                }
                C::DeviceApprove(_) | C::DeviceRevoke(_) => ("local:admin", String::new()),
                _ => (OWNER, String::new()),
            };
            Expected {
                client,
                key: format!("sample-{i}"),
                subject,
                command: s.command,
                result: O::Ok {
                    response: s.response,
                },
                kind: s.kind,
                payload: s.payload,
            }
        })
        .collect();
    assert_eq!(kinds.len(), 19);
    for (is_extension, command, kind) in [
        (false, rename("s", "private"), "Failure"),
        (true, extension(w::ExtensionOp::Enable), "ReadOnlyExtension"),
    ] {
        cases.push(Expected{client:OWNER,key:format!("failure-{kind}"),subject:String::new(),command,
            result:O::Err{category:Error::InvalidRequest,message:"操作未完成，请核实当前状态".into()},kind,
            payload:json!({"Failure":{"category":"invalid_request","hint":0,"extension":is_extension}})});
    }
    cases.push(Expected {
        client: OWNER,
        key: "marker".into(),
        subject: String::new(),
        command: rename("s", "unknown"),
        result: O::Err {
            category: Error::ReceiptUnavailable,
            message: "原操作结果不可用，请核实状态，勿自动重发".into(),
        },
        kind: "Unavailable",
        payload: json!("Unavailable"),
    });
    cases
}

impl Expected {
    fn entry(&self, receipt: Receipt, created_at_ms: i64) -> PersistentIdempotencyEntry {
        PersistentIdempotencyEntry {
            client_id: self.client.into(),
            request_id: self.key.clone(),
            fingerprint: fingerprint(&self.command, &self.subject),
            receipt,
            created_at_ms,
        }
    }
    async fn check(&self, service: &Service, first: bool) {
        assert_eq!(
            command_durability(&self.command),
            CommandDurability::Persistent
        );
        let mut calls = 0;
        let outcome = service
            .execute_for_subject(self.client, &self.key, &self.command, &self.subject, || {
                calls += 1;
                async {
                    assert!(first, "re-dispatch {}", self.key);
                    match &self.result {
                        O::Ok { .. } => self.result.clone(),
                        O::Err { .. } => O::Err {
                            category: Error::InvalidRequest,
                            message: "private failure".into(),
                        },
                    }
                }
            })
            .await;
        assert!(outcome.eq(&self.result), "result {}", self.key);
        assert_eq!(calls, usize::from(first));
    }
    fn row(&self, db: &Connection, start: i64, end: i64) -> i64 {
        let (hash,kind,version,raw,time):(String,String,i64,String,i64)=db.query_row(
            "SELECT fingerprint,kind,receipt_version,payload,created_at_ms FROM command_idempotency WHERE client_id=?1 AND request_id=?2",
            (self.client,&self.key),|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
        assert_eq!(hash, fingerprint(&self.command, &self.subject));
        assert_eq!(kind, self.kind);
        assert_eq!(version, 1);
        let actual: Value = serde_json::from_str(&raw).unwrap();
        assert!(actual.eq(&self.payload), "unexpected fields {}", self.key);
        assert!((start..=end).contains(&time));
        let fields = actual
            .as_object()
            .and_then(|o| o.values().next())
            .and_then(Value::as_object)
            .map(|o| o.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        eprintln!(
            "DREG-007 client={} key={} fingerprint={hash} kind={kind} version={version} fields={fields:?} time={time}",
            self.client, self.key
        );
        time
    }
}

fn read_rows(path: &Path, expected: &[Expected], start: i64, end: i64) -> Vec<i64> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM command_idempotency", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, i64::try_from(expected.len()).unwrap());
    expected.iter().map(|e| e.row(&db, start, end)).collect()
}

fn setup(store: &dyn ControlStore) {
    store
        .register_workspace(WorkspaceRecord {
            workspace_id: "ws".into(),
            canonical_path: "/private/workspace".into(),
            display_name: "test".into(),
            created_at_ms: 1,
        })
        .unwrap();
    store
        .create_session(SessionRecord {
            session_id: "s".into(),
            workspace_id: "ws".into(),
            harness_id: "mock".into(),
            native_session_id: None,
            title: None,
            archived: false,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            created_at_ms: 1,
            updated_at_ms: 1,
        })
        .unwrap();
}

async fn queries(service: &Service) {
    for (key, command, response) in [
        (
            "list",
            C::SessionList(w::SessionListParams::default()),
            R::SessionList(w::SessionListResult { sessions: vec![] }),
        ),
        (
            "status",
            extension(w::ExtensionOp::Status),
            R::ReadOnlyExtension(w::ExtensionStatus {
                extension_id: "observer".into(),
                version: "1".into(),
                subscriptions: vec![w::ExtensionKind::TurnCompleted],
                enabled: false,
                grants: vec![],
                pending: 0,
                received: 0,
                failures: 0,
                enqueue_errors: 0,
            }),
        ),
    ] {
        assert_eq!(command_durability(&command), CommandDurability::Ephemeral);
        let result = O::Ok { response };
        let mut calls = 0;
        for _ in 0..2 {
            let actual = service
                .execute(OWNER, key, &command, || {
                    calls += 1;
                    async { result.clone() }
                })
                .await;
            assert!(actual.eq(&result));
        }
        assert_eq!(calls, 1);
    }
}

#[tokio::test]
async fn dreg_007_minimal_receipt_rows_and_reopen() {
    let dir = TempTestDir::new("receipts");
    let path = dir.0.join("control.db");
    let expected = cases();
    let start = current_unix_ms();
    {
        let store = open(&path);
        setup(&*store);
        let service = Service::new(store.clone());
        for sample in &expected {
            if sample.kind == "Unavailable" {
                store
                    .record_persistent_idempotency(
                        sample.entry(Receipt::Unavailable, current_unix_ms()),
                        512,
                        0,
                    )
                    .unwrap();
                sample.check(&service, false).await;
            } else {
                sample.check(&service, true).await;
            }
        }
        queries(&service).await;
    }
    let end = current_unix_ms();
    let times = read_rows(&path, &expected, start, end);
    {
        let store = open(&path);
        for updated in [false, true] {
            if updated {
                store
                    .update_session_title("s", Some("later".into()), 2)
                    .unwrap();
            }
            let service = Service::new(store.clone());
            for sample in &expected {
                sample.check(&service, false).await;
                eprintln!(
                    "DREG-007 replay key={} changed={updated} dispatch=0",
                    sample.key
                );
            }
            assert_eq!(
                store.get_session("s").unwrap().unwrap().title.as_deref(),
                updated.then_some("later")
            );
        }
    }
    assert_eq!(read_rows(&path, &expected, start, end), times);
    eprintln!(
        "DREG-007 kinds=19 rows={} initial_dispatches={} transient_rows=0 replay_dispatches=0",
        expected.len(),
        expected.len() - 1
    );
}
