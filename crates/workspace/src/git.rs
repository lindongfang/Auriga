use crate::worktree::WorktreeOpError;
use auriga_platform::process::{
    CaptureCause, CaptureError, CaptureResult, ManagedProcessRegistry, ManagedProcessSpec,
    ProcessStdio,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Activity {
    count: usize,
    creating: BTreeSet<PathBuf>,
}

impl std::fmt::Debug for Activity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Activity")
            .field("count", &self.count)
            .field("creating", &self.creating.len())
            .finish()
    }
}

// 仅在登记和释放时持有宿主锁，执行 Git 时不阻塞其他仓库或停机。
pub(crate) struct CreationGuard<'a> {
    host: &'a GitHost,
    repo: PathBuf,
}

impl Drop for CreationGuard<'_> {
    fn drop(&mut self) {
        let mut active = self
            .host
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active.creating.remove(&self.repo);
        self.host.creation_ready.notify_all();
    }
}

/// 只标识命令用途，不携带参数、工作目录或输出。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitCommandKind {
    Files,
    FileProbe,
    FileStatus,
    FileDiff,
    FileShow,
    Worktree,
}

#[derive(Debug)]
pub struct GitHost {
    observe: fn(GitCommandKind, CaptureError),
    pub(crate) registry: Arc<ManagedProcessRegistry>,
    closed: AtomicBool,
    active: Mutex<Activity>,
    creation_ready: Condvar,
    idle: Condvar,
}
#[derive(Debug)]
pub struct GitOperation {
    host: Arc<GitHost>,
    cancelled: AtomicBool,
}
impl GitHost {
    #[must_use]
    pub fn new(registry: Arc<ManagedProcessRegistry>) -> Arc<Self> {
        Self::with_capture_observer(registry, |_, _| {})
    }
    /// 在业务降级前同步交付一次失败分类。观察函数不应阻塞或发起重试。
    #[must_use]
    pub fn with_capture_observer(
        registry: Arc<ManagedProcessRegistry>,
        observe: fn(GitCommandKind, CaptureError),
    ) -> Arc<Self> {
        Arc::new(Self {
            observe,
            registry,
            closed: false.into(),
            active: Mutex::new(Activity::default()),
            creation_ready: Condvar::new(),
            idle: Condvar::new(),
        })
    }
    pub(crate) fn standalone(registry: Arc<ManagedProcessRegistry>) -> Arc<GitOperation> {
        Self::new(registry)
            .enter()
            .expect("fresh operation registry")
    }
    #[must_use]
    pub fn enter(self: &Arc<Self>) -> Option<Arc<GitOperation>> {
        let mut active = self.active.lock().ok()?;
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        active.count += 1;
        Some(Arc::new(GitOperation {
            host: self.clone(),
            cancelled: false.into(),
        }))
    }
    pub fn close(&self) {
        let _guard = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.closed.store(true, Ordering::Release);
        self.creation_ready.notify_all();
    }
    pub fn wait_idle(&self) {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while active.count != 0 {
            active = self
                .idle
                .wait(active)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}
impl Drop for GitOperation {
    fn drop(&mut self) {
        let mut active = self
            .host
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active.count -= 1;
        if active.count == 0 {
            self.host.idle.notify_all();
        }
    }
}
impl GitOperation {
    pub fn cancel(&self) {
        let _guard = self.host.active.lock();
        self.cancelled.store(true, Ordering::Release);
        self.host.creation_ready.notify_all();
    }
    pub(crate) fn stopped(&self) -> bool {
        self.host.closed.load(Ordering::Acquire) || self.cancelled.load(Ordering::Acquire)
    }
    pub(crate) fn begin_creation(
        &self,
        repo: &Path,
        timeout: Duration,
    ) -> Result<CreationGuard<'_>, WorktreeOpError> {
        let unavailable = || WorktreeOpError::CommandFailed {
            op: "create_worktree",
            detail: "创建已取消或宿主已停止".into(),
        };
        let active = self.host.active.lock().map_err(|_| unavailable())?;
        let (mut active, wait) = self
            .host
            .creation_ready
            .wait_timeout_while(active, timeout, |state| {
                !self.stopped() && state.creating.contains(repo)
            })
            .map_err(|_| unavailable())?;
        if self.stopped() {
            return Err(unavailable());
        }
        if wait.timed_out() || !active.creating.insert(repo.to_owned()) {
            return Err(WorktreeOpError::Timeout);
        }
        Ok(CreationGuard {
            host: &self.host,
            repo: repo.to_owned(),
        })
    }

    pub(crate) fn run(
        &self,
        spec: ManagedProcessSpec,
        cwd: &Path,
        timeout: Duration,
        limit: usize,
        kind: GitCommandKind,
    ) -> Result<CaptureResult, CaptureError> {
        self.execute(spec, cwd, timeout, limit, kind == GitCommandKind::Worktree)
            .inspect_err(|error| {
                #[cfg(any(test, feature = "test-support"))]
                eprintln!("Git capture failed: {error:?} kind={kind:?}");
                (self.host.observe)(kind, *error);
            })
    }

    fn execute(
        &self,
        mut spec: ManagedProcessSpec,
        cwd: &Path,
        timeout: Duration,
        limit: usize,
        diagnostics: bool,
    ) -> Result<CaptureResult, CaptureError> {
        spec.cwd = Some(cwd.to_owned());
        spec.inherit_parent_env = true;
        for (k, v) in [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("LC_ALL", "C"),
        ] {
            spec.env_overrides.insert(k.into(), v.into());
        }
        spec.stdin = ProcessStdio::Null;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = if diagnostics {
            ProcessStdio::Piped
        } else {
            ProcessStdio::Null
        };
        let deadline = Instant::now() + timeout;
        let child = {
            let _guard = self
                .host
                .active
                .lock()
                .map_err(|_| CaptureError::not_started(CaptureCause::Admission))?;
            if self.stopped() {
                return Err(CaptureError::not_started(CaptureCause::Cancelled));
            }
            self.host.registry.spawn_for_capture(&spec)?
        };
        child.capture(deadline, Duration::from_millis(200), limit, || {
            self.stopped()
        })
    }
}
/// # Errors
/// 当前环境无可执行的 Git 时返回 `GitNotFound`。
pub fn resolve_git_executable(
    base_env: &BTreeMap<String, String>,
) -> Result<PathBuf, WorktreeOpError> {
    #[cfg(windows)]
    const GIT_EXE_NAME: &str = "git.exe";
    #[cfg(not(windows))]
    const GIT_EXE_NAME: &str = "git";

    let path_os: OsString = find_env_case_insensitive(base_env, "PATH")
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();

    for dir in std::env::split_paths(&path_os) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(GIT_EXE_NAME);
        if candidate.is_absolute() && auriga_platform::fs::is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }

    Err(WorktreeOpError::GitNotFound)
}

fn find_env_case_insensitive<'a>(
    env: &'a BTreeMap<String, String>,
    target: &str,
) -> Option<&'a str> {
    #[cfg(windows)]
    {
        env.iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(target))
            .map(|(_, v)| v.as_str())
    }
    #[cfg(not(windows))]
    {
        env.get(target).map(String::as_str)
    }
}

#[cfg(test)]
pub(crate) fn recording_host(
    registry: Arc<ManagedProcessRegistry>,
) -> (
    Arc<GitHost>,
    impl Fn() -> Option<(GitCommandKind, CaptureError)>,
) {
    thread_local! {
        static LAST: std::cell::Cell<Option<(GitCommandKind, CaptureError)>> = const { std::cell::Cell::new(None) };
    }
    let host = GitHost::with_capture_observer(registry, |kind, error| {
        assert!(LAST.replace(Some((kind, error))).is_none());
    });
    (host, || LAST.take())
}

#[cfg(test)]
mod creation_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn wgit_partial_start_reports_reap() {
        use auriga_platform::process::ReapState;
        for fail in [true, false] {
            let registry = ManagedProcessRegistry::new();
            let operation = GitHost::standalone(registry.clone());
            let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
            spec.args.push("--list".into());
            registry.inject_partial_start(true);
            registry.inject_termination_failure(fail);
            let result = operation.run(
                spec,
                &std::env::current_dir().unwrap(),
                Duration::from_secs(5),
                1024,
                GitCommandKind::Worktree,
            );
            let tracked = registry.snapshot().registered;
            registry.inject_termination_failure(false);
            registry.retry_pending(1, Duration::from_secs(3));
            assert!(registry.snapshot().drained());
            assert_eq!(tracked, usize::from(fail));
            assert_eq!(
                result.err(),
                Some(CaptureError {
                    cause: Some(CaptureCause::Spawn),
                    reap: Some(if fail {
                        ReapState::Failed
                    } else {
                        ReapState::Confirmed
                    })
                })
            );
        }
    }

    #[test]
    fn creation_is_scoped_to_host_and_repository_and_released_on_drop() {
        let host = GitHost::new(ManagedProcessRegistry::new());
        let first = host.enter().unwrap();
        let second = host.enter().unwrap();
        let repo = Path::new("private-repo");
        let guard = first.begin_creation(repo, Duration::ZERO).unwrap();
        assert!(!format!("{host:?}").contains("private-repo"));
        assert!(matches!(
            second.begin_creation(repo, Duration::from_millis(5)),
            Err(WorktreeOpError::Timeout)
        ));
        let other = GitHost::new(ManagedProcessRegistry::new()).enter().unwrap();
        let _independent = other.begin_creation(repo, Duration::ZERO).unwrap();
        let _different = second
            .begin_creation(Path::new("other"), Duration::ZERO)
            .unwrap();
        drop(guard);
        let _next = second.begin_creation(repo, Duration::ZERO).unwrap();
    }

    #[test]
    fn queued_creation_stops_on_cancel_or_host_shutdown() {
        for shutdown in [false, true] {
            let host = GitHost::new(ManagedProcessRegistry::new());
            let first = host.enter().unwrap();
            let second = host.enter().unwrap();
            let repo = Path::new("repo");
            let _guard = first.begin_creation(repo, Duration::ZERO).unwrap();
            std::thread::scope(|scope| {
                let (tx, rx) = std::sync::mpsc::channel();
                let waiting = &second;
                scope.spawn(move || {
                    let result = waiting.begin_creation(repo, Duration::from_secs(5));
                    tx.send(matches!(result, Err(WorktreeOpError::CommandFailed { .. })))
                        .unwrap();
                });
                assert!(matches!(
                    rx.recv_timeout(Duration::from_millis(30)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ));
                if shutdown {
                    host.close();
                } else {
                    second.cancel();
                }
                assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
            });
        }
    }
}
