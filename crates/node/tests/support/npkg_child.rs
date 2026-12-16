//! 仅用于本轮直接启动的测试子进程。失去退出证据时不把活动目录交给自动删除。
use crate::support::TempTestDir;
use auriga_platform::fs::controlled::DirectoryIdentity;
use std::cell::Cell;
use std::io::Write as _;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

pub(super) struct Root {
    identity: DirectoryIdentity,
    dir: TempTestDir,
    keep: Cell<bool>,
}

impl From<TempTestDir> for Root {
    fn from(mut dir: TempTestDir) -> Self {
        let Ok(identity) = DirectoryIdentity::open(&dir.path) else {
            let _ = dir.preserve();
            panic!("unable to verify isolated root");
        };
        Self {
            identity,
            dir,
            keep: Cell::new(false),
        }
    }
}

impl std::ops::Deref for Root {
    type Target = TempTestDir;
    fn deref(&self) -> &Self::Target {
        &self.dir
    }
}

impl Root {
    pub(super) fn unchanged(&self) -> bool {
        self.identity.matches(&self.dir.path)
    }

    pub(super) fn retain(&self, reason: &'static str) {
        self.keep.set(true);
        let _ = writeln!(
            std::io::stderr(),
            "NPKG cleanup incomplete: {reason}, isolated root retained"
        );
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        if !self.unchanged() {
            self.retain("isolated root identity changed");
        }
        if self.keep.get() {
            let _ = self.dir.preserve();
        }
    }
}

pub(super) fn wait_until(child: &mut Child, end: Instant) -> Result<ExitStatus, &'static str> {
    loop {
        if let Some(status) = child.try_wait().map_err(|_| "child status unavailable")? {
            return Ok(status);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("child exit deadline");
        }
        std::thread::sleep(Duration::from_millis(5).min(left));
    }
}

// 不按 PID 查找替代进程。查询失败时也不能假定旧进程仍归这一轮所有。
pub(super) fn reap(child: &mut Child, end: Instant) -> Result<(), &'static str> {
    drop(child.stdin.take());
    if child
        .try_wait()
        .map_err(|_| "child status unavailable")?
        .is_none()
    {
        let requested = child.kill().is_ok();
        if let Err(reason) = wait_until(child, end) {
            return Err(if requested {
                reason
            } else {
                "child termination unconfirmed"
            });
        }
    }
    Ok(())
}

const SLEEPER: &str = "AURIGA_TEST_NPKG_DIRECT_CHILD";

// 仅在这两个测试目标自身中运行一个有限时的合成子进程，不启动产品。
pub(super) fn delayed_child() -> std::process::Command {
    use std::process::{Command, Stdio};
    let module = module_path!().split_once("::").unwrap().1;
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", &format!("{module}::npkg_direct_child_deadline")])
        .env(SLEEPER, "sleep")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn npkg_direct_child_deadline() {
    if std::env::var(SLEEPER).as_deref() == Ok("sleep") {
        std::thread::sleep(Duration::from_secs(15));
        return;
    }
    let mut child = delayed_child().spawn().expect("synthetic child");
    let start = Instant::now();
    let status = wait_until(&mut child, start + Duration::from_millis(50));
    reap(&mut child, Instant::now() + Duration::from_secs(2)).expect("child cleanup");
    assert_eq!(status, Err("child exit deadline"));
    assert!(child.try_wait().unwrap().is_some());
    assert!(start.elapsed() < Duration::from_secs(4));
}
