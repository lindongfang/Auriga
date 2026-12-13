use crate::worktree::WorktreeOpError;
use auriga_platform::process::{
    CaptureError, CaptureResult, ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio,
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct GitHost {
    pub(crate) registry: Arc<ManagedProcessRegistry>,
    closed: AtomicBool,
    active: Mutex<usize>,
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
        Arc::new(Self {
            registry,
            closed: false.into(),
            active: Mutex::new(0),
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
        let mut count = self.active.lock().ok()?;
        if self.closed.load(Ordering::Acquire) {
            return None;
        }
        *count += 1;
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
    }
    pub fn wait_idle(&self) {
        let mut count = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *count != 0 {
            count = self
                .idle
                .wait(count)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}
impl Drop for GitOperation {
    fn drop(&mut self) {
        let mut count = self
            .host
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *count -= 1;
        if *count == 0 {
            self.host.idle.notify_all();
        }
    }
}
impl GitOperation {
    pub fn cancel(&self) {
        let _guard = self.host.active.lock();
        self.cancelled.store(true, Ordering::Release);
    }
    pub(crate) fn stopped(&self) -> bool {
        self.host.closed.load(Ordering::Acquire) || self.cancelled.load(Ordering::Acquire)
    }
    pub(crate) fn run(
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
            let _guard = self.host.active.lock().map_err(|_| CaptureError::Failed)?;
            if self.stopped() {
                return Err(CaptureError::Cancelled);
            }
            self.host
                .registry
                .spawn_captured(&spec)
                .map_err(|_| CaptureError::Failed)?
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
