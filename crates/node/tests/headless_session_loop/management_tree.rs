//! 父进程与孙进程各自写启动记录。实时核对系统身份及组归属，最后核对所有登记排空。
use super::*;
use support::process_identity::{self, Launch, Snapshot, read_pid_log};

pub(super) struct Records {
    parent: PathBuf,
    child: PathBuf,
}

impl Records {
    pub(super) fn new(tmp: &TempTestDir) -> Self {
        Self {
            parent: tmp.sub("parent.pid"),
            child: tmp.sub("child.pid"),
        }
    }

    pub(super) fn env(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "AURIGA_MOCK_PID_LOG".into(),
                self.parent.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_TEST_GRANDCHILD_LOG".into(),
                self.child.to_string_lossy().into_owned(),
            ),
        ])
    }

    pub(super) async fn observe(&self, host: &HeadlessHost, marker_only: bool) -> Vec<Launch> {
        // 挂起标记由父进程发出，可能先于子进程启动。
        if !marker_only {
            tokio::time::timeout(Duration::from_secs(5), async {
                while !fs::read(&self.child).is_ok_and(|v| v.last() == Some(&b'\n')) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("missing grandchild launch");
        }
        let mut tree = read_pid_log(&self.parent);
        assert_eq!(tree.len(), 1);
        let child = read_pid_log(&self.child);
        assert_eq!(child.len(), usize::from(!marker_only));
        tree.extend(child);
        process_identity::report("DAEM-006 live", &tree);
        let before = Snapshot::read(&tree).expect("OS snapshot before shutdown");
        let group = host.process_registry();
        let managed: Vec<_> = support::live_os_process_ids()
            .expect("processes before shutdown")
            .into_iter()
            .filter(|&pid| group.is_pid_managed(pid))
            .collect();
        assert!(
            tree.iter()
                .all(|p| before.confirms(*p) && managed.contains(&p.pid))
        );
        assert_eq!(managed.len(), tree.len(), "unexpected managed process");
        let pair = tree.len() == 2 && tree[0].pid != tree[1].pid;
        assert_eq!(pair, !marker_only);
        let registered = group.snapshot().registered;
        assert!(registered > 0);
        eprintln!(
            "DAEM-006 managed={} registered={registered} pair={pair} marker_only={marker_only}",
            managed.len()
        );
        tree
    }
}

pub(super) fn verify_reaped(host: &HeadlessHost, tree: &[Launch]) {
    let group = host.process_registry();
    let after = Snapshot::read(tree).expect("OS snapshot after shutdown");
    assert!(
        after.remaining(tree).is_empty(),
        "original process survived shutdown"
    );
    assert!(tree.iter().all(|p| !group.is_pid_managed(p.pid)));
    let state = group.snapshot();
    assert!(state.drained(), "{state:?}");
    drop(
        DirectoryLock::try_acquire(&host.paths().lock_file, None)
            .expect("daemon released host.lock"),
    );
    eprintln!(
        "DAEM-006 remaining=0 registered={} drained={} unlocked=true",
        state.registered,
        state.drained()
    );
}
