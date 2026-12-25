//! 控制组和处理组均用同一类工作台连接，核对真实授权、接收计数和控制库快照。
#[path = "../read_only_extensions/owner.rs"]
mod extension_owner;

use crate::support::TempTestDir;
use auriga_node::test_support::{ControlStore, HeadlessHost};
use auriga_protocol::{ExtensionKind as Kind, ExtensionOp as Op};
use extension_owner::{Owner, owner};

const NAME: &str = "completion-counter";

use auriga_node::test_support::extension_probe::{Probe, observe_next_start};
use std::sync::Arc;
pub(super) struct Ready(tokio::sync::Notify);

impl Probe for Ready {
    fn online(&self, id: &str) {
        if id == NAME {
            self.0.notify_one();
        }
    }
}

impl Ready {
    pub fn observe() -> Arc<Self> {
        let ready = Arc::new(Self(tokio::sync::Notify::new()));
        observe_next_start(ready.clone());
        ready
    }
}

pub(super) struct Traffic {
    owner: Owner,
    manage: bool,
    revision: i64,
    received: u32,
    confirmed: u32,
    enabled: bool,
    epoch: Option<i64>,
    index: u32,
}

impl Traffic {
    pub async fn start(
        host: &HeadlessHost,
        tmp: &TempTestDir,
        manage: bool,
        ready: &Ready,
    ) -> Self {
        tokio::time::timeout(std::time::Duration::from_secs(12), ready.0.notified())
            .await
            .expect("subscriber online");
        let mut traffic = Self {
            owner: owner(host, true).await,
            manage,
            revision: 0,
            received: 0,
            confirmed: 0,
            enabled: false,
            epoch: None,
            index: 0,
        };
        traffic.audit(host, tmp).await;
        traffic.change(host, tmp, Op::Enable).await;
        traffic.change(host, tmp, Op::Grant).await;
        traffic
    }

    pub async fn change(&mut self, host: &HeadlessHost, tmp: &TempTestDir, op: Op) {
        if self.manage {
            self.revision += 1;
            let kind = match op {
                Op::Enable => {
                    self.enabled = true;
                    None
                }
                Op::Grant => {
                    self.epoch = Some(self.revision);
                    Some(Kind::TurnCompleted)
                }
                Op::Revoke => {
                    self.epoch = None;
                    self.confirmed = 0;
                    Some(Kind::TurnCompleted)
                }
                Op::Disable => {
                    self.enabled = false;
                    self.epoch = None;
                    self.confirmed = 0;
                    None
                }
                _ => panic!("unexpected op"),
            };
            self.owner
                .change(&format!("policy-{}", self.revision), NAME, op, kind)
                .await;
        }
        self.audit(host, tmp).await;
    }
    pub async fn completed(&mut self, host: &HeadlessHost, tmp: &TempTestDir) {
        if self.epoch.is_some() {
            self.confirmed += 1;
            self.received += 1;
        }
        self.audit(host, tmp).await;
    }
    pub fn count(&self) -> u32 {
        self.received
    }

    async fn audit(&mut self, host: &HeadlessHost, tmp: &TempTestDir) {
        self.owner.wait(NAME, self.received).await;
        let s = self.owner.status(NAME).await;
        assert_eq!(s.enabled, self.enabled);
        assert_eq!(
            s.grants,
            self.epoch
                .map(|_| Kind::TurnCompleted)
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert_eq!(s.pending + s.failures + s.enqueue_errors, 0);
        self.index += 1;
        let path = tmp.sub(&format!("observation-{}.db", self.index));
        assert!(!path.exists());
        let store = Arc::clone(host.control_store());
        // 控制库在线备份与只读审计均为同步磁盘/SQLite 操作，移出异步 worker 避免阻塞宿主定时器。
        let (rev, epoch, rows) = tokio::task::spawn_blocking(move || {
            store.backup_online_to_path(&path).unwrap();
            let db = rusqlite::Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let rev: i64 = db
                .query_row(
                    "SELECT coalesce(max(revision),0) FROM extension_policy WHERE id=?1",
                    [NAME],
                    |r| r.get(0),
                )
                .unwrap();
            let epoch: Option<i64> = db
                .query_row(
                    "SELECT max(epoch) FROM extension_grants WHERE id=?1 AND kind=1",
                    [NAME],
                    |r| r.get(0),
                )
                .unwrap();
            let rows: (u32, u32) = db
                .query_row(
                    "SELECT count(*),count(DISTINCT CASE WHEN accepted=1 AND attempts=0 AND epoch=?2 AND kind=1 THEN event END)
                FROM extension_delivery WHERE id=?1",
                    rusqlite::params![NAME, epoch],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            (rev, epoch, rows)
        })
        .await
        .expect("control store audit blocking task");
        assert_eq!((rev, epoch), (self.revision, self.epoch));
        assert_eq!(rows, (self.confirmed, self.confirmed));
    }
}
