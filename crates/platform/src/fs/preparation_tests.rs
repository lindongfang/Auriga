//! Windows 共享目录的创建窗口。只暂停本线程指定的那次创建。
use super::*;
use std::{
    cell::Cell,
    fs,
    sync::{OnceLock, mpsc},
    thread,
};

const ACP: &str = "acp-probe-cwd";
const CODEX: &str = "codex-empty-cwd";
const LIMIT: Duration = Duration::from_secs(10);

struct Pause {
    name: &'static str,
    ready: mpsc::Sender<Identity>,
    resume: mpsc::Receiver<()>,
}

thread_local! {
    static CREATOR: Cell<Option<Pause>> = const { Cell::new(None) };
    static WAITER: Cell<Option<mpsc::Sender<Identity>>> = const { Cell::new(None) };
}

pub(super) fn created(name: &str, id: Identity) {
    if let Some(pause) = CREATOR.take() {
        if name == pause.name {
            pause.ready.send(id).unwrap();
            pause.resume.recv_timeout(LIMIT).unwrap();
        } else {
            CREATOR.set(Some(pause));
        }
    }
}

pub(super) fn waiting(parent: Identity) {
    if let Some(sender) = WAITER.take() {
        let _ = sender.send(parent);
    }
}

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        let root = Directory::temporary("vpd").unwrap();
        // neutral 会用独立的父句柄重新绑定，先释放夹具自己的删除权。
        Self(root.directory().path().to_owned())
    }
    fn prepare(&self, name: &str) -> Result<Arc<Directory>, Fault> {
        let dir = Directory::neutral(Some(&self.0), name, &OnceLock::new())?;
        assert!(dir.pin.matches(&self.0.join("runtime").join(name)));
        dir.check_empty()?;
        Ok(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn overlap(first: &'static str, second: &'static str, same_leaf: bool) {
    let root = Root::new();
    let other = Root::new();
    let name = if same_leaf {
        drop(Directory::runtime(&root.0).unwrap());
        first
    } else {
        "runtime"
    };
    let (ready, holding) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let (waiting, blocked) = mpsc::channel();
    thread::scope(|scope| {
        let creator = scope.spawn(|| {
            CREATOR.set(Some(Pause {
                name,
                ready,
                resume,
            }));
            root.prepare(first)
        });
        let original = holding.recv_timeout(LIMIT).unwrap();
        let follower = scope.spawn(|| {
            WAITER.set(Some(waiting));
            root.prepare(second)
        });
        // 原实现会直接结束线程并断开通道。只有实际遇到同键的等待者才报告。
        let contention = blocked.recv_timeout(LIMIT);
        if same_leaf {
            let (done, results) = mpsc::channel();
            for (base, leaf) in [(&root, CODEX), (&other, first)] {
                let done = done.clone();
                scope.spawn(move || done.send(base.prepare(leaf)).unwrap());
            }
            for _ in 0..2 {
                let independent = results.recv_timeout(LIMIT).unwrap().unwrap();
                assert_ne!(original, independent.pin.id);
            }
        }
        release.send(()).unwrap();
        let left = creator.join().unwrap().unwrap();
        let right = follower.join().unwrap().unwrap();
        let parent = left.parent.as_ref().unwrap();
        assert_eq!(
            original,
            if same_leaf {
                left.pin.id
            } else {
                parent.pin.id
            }
        );
        assert_eq!(
            contention.unwrap(),
            if same_leaf {
                parent.pin.id
            } else {
                parent.parent.as_ref().unwrap().pin.id
            }
        );
        assert_eq!(parent.pin.id, right.parent.as_ref().unwrap().pin.id);
        assert_eq!(left.pin.id == right.pin.id, same_leaf);
        let again = scope.spawn(|| root.prepare(first));
        assert_eq!(root.prepare(second).unwrap().pin.id, right.pin.id);
        assert_eq!(again.join().unwrap().unwrap().pin.id, left.pin.id);
        let fault = os::open(parent.path(), true, true).unwrap_err();
        assert_eq!((fault.kind, fault.code), (Kind::Occupied, Some(32)));
    });
}

#[test]
fn vpd_001_acp_creates_runtime() {
    overlap(ACP, CODEX, false);
}

#[test]
fn vpd_001_codex_creates_runtime() {
    overlap(CODEX, ACP, false);
}

#[test]
fn vpd_002_fresh_sequential_and_existing_runtime() {
    for round in 0..18 {
        let root = Root::new();
        if round >= 15 {
            drop(Directory::runtime(&root.0).unwrap());
        }
        let (acp, codex) = if (12..15).contains(&round) {
            (root.prepare(ACP), root.prepare(CODEX))
        } else {
            let start = std::sync::Barrier::new(2);
            thread::scope(|scope| {
                let prepare = |name| {
                    start.wait();
                    root.prepare(name)
                };
                let left = scope.spawn(move || prepare(ACP));
                let right = scope.spawn(move || prepare(CODEX));
                (left.join().unwrap(), right.join().unwrap())
            })
        };
        let acp = acp.expect("ACP");
        let codex = codex.expect("Codex");
        assert_ne!(acp.pin.id, codex.pin.id);
        assert_eq!(
            acp.parent.as_ref().unwrap().pin.id,
            codex.parent.as_ref().unwrap().pin.id
        );
    }
}

#[test]
fn vpd_003_independent_names_and_roots_progress() {
    overlap(ACP, ACP, true);
    let root = Root::new();
    let runtime = Directory::runtime(&root.0).unwrap();
    if runtime.pin.matches(&root.0.join("RUNTIME")) {
        overlap(ACP, "ACP-PROBE-CWD", true);
    }
}

#[test]
fn vpd_004_external_delete_handle_is_not_a_peer() {
    let root = Root::new();
    let parent = Directory::root(&root.0).unwrap();
    let occupied = parent.exclusive("runtime").unwrap();
    let fault = root.prepare(ACP).unwrap_err();
    assert_eq!(
        (fault.kind, fault.stage, fault.code, fault.effect),
        (Kind::Occupied, Stage::Validate, Some(32), Effect::None)
    );
    assert!(!preparation::active(parent.pin.id, "runtime"));
    assert_eq!(parent.exclusive("runtime").unwrap_err().kind, Kind::Exists);
    let id = occupied.directory().pin.id;
    drop(occupied);
    assert_eq!(
        root.prepare(ACP).unwrap().parent.as_ref().unwrap().pin.id,
        id
    );
}

#[test]
fn vpd_004_pollution_is_retained() {
    let root = Root::new();
    let dir = root.prepare(CODEX).unwrap();
    let sentinel = dir.path().join("sentinel");
    fs::write(&sentinel, b"keep").unwrap();
    let fault = root.prepare(CODEX).unwrap_err();
    assert_eq!((fault.kind, fault.stage), (Kind::NotEmpty, Stage::Validate));
    assert_eq!(fs::read(&sentinel).unwrap(), b"keep");
    fs::remove_file(sentinel).unwrap();
    assert_eq!(root.prepare(CODEX).unwrap().pin.id, dir.pin.id);
}

#[test]
fn vpd_004_junction_is_rejected_without_following() {
    let root = Root::new();
    let target = root.0.join("sentinel");
    fs::create_dir(&target).unwrap();
    // 仅在合成根内用固定字面量创建测试联接，不要求符号链接特权。
    let fixture = std::process::Command::new("cmd.exe")
        .current_dir(&root.0)
        .args(["/d", "/c", "mklink", "/J", "runtime", "sentinel"])
        .output()
        .unwrap();
    assert!(fixture.status.success());
    let fault = root.prepare(ACP).unwrap_err();
    assert_eq!((fault.kind, fault.stage), (Kind::Redirect, Stage::Validate));
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    fs::remove_dir(root.0.join("runtime")).unwrap();
    root.prepare(ACP).unwrap();
}

#[test]
fn vpd_005_unwind_releases_key_and_handle() {
    let root = Root::new();
    let parent = Directory::root(&root.0).unwrap();
    let (ready, holding) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let original = thread::scope(|scope| {
        let creator = scope.spawn(|| {
            CREATOR.set(Some(Pause {
                name: "runtime",
                ready,
                resume,
            }));
            root.prepare(ACP)
        });
        let id = holding.recv_timeout(LIMIT).unwrap();
        assert!(preparation::active(parent.pin.id, "runtime"));
        // 模拟持有删除句柄时异常退栈。
        drop(release);
        assert!(creator.join().is_err());
        id
    });
    assert!(!preparation::active(parent.pin.id, "runtime"));
    let leaf = root.prepare(ACP).unwrap();
    let runtime = leaf.parent.as_ref().unwrap();
    assert_eq!(original, runtime.pin.id);
    assert!(!preparation::active(parent.pin.id, "runtime"));
    assert!(!preparation::active(runtime.pin.id, ACP));
}
