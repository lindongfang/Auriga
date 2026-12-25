//! 受控根、独占文件和有界清理。上层决定何时以及哪些遗留资源可清理。
use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(windows)]
#[path = "windows.rs"]
mod os;
#[cfg(unix)]
#[path = "unix.rs"]
mod os;
type Identity = (u64, u64);
#[path = "cleanup.rs"]
mod cleanup;
#[path = "identity.rs"]
mod identity;
#[cfg(windows)]
#[path = "preparation.rs"]
mod preparation;
#[cfg(all(test, windows))]
#[path = "preparation_tests.rs"]
mod preparation_tests;
pub use cleanup::TreeCleanup;
pub use identity::DirectoryIdentity;

pub use crate::operation::{Effect, Kind, Stage};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub kind: Kind,
    pub stage: Stage,
    pub code: Option<i32>,
    pub effect: Effect,
    pub rollback: Option<Kind>,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Disposition {
    Stop,
    RetryWithIdentity,
    Reconcile,
    RolledBack,
}
impl Fault {
    #[must_use]
    pub fn disposition(self) -> Disposition {
        match (self.effect, self.rollback, self.kind) {
            (_, Some(_), _) | (Effect::Possible | Effect::Unknown, _, _) => Disposition::Reconcile,
            (Effect::Created, None, _) => Disposition::RolledBack,
            (Effect::None, None, Kind::Occupied) => Disposition::RetryWithIdentity,
            _ => Disposition::Stop,
        }
    }
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            stage: Stage::Validate,
            code: None,
            effect: Effect::None,
            rollback: None,
        }
    }
    fn at(mut self, stage: Stage) -> Self {
        self.stage = stage;
        self
    }
}
impl From<io::Error> for Fault {
    fn from(err: io::Error) -> Self {
        let kind = match err.kind() {
            io::ErrorKind::PermissionDenied => Kind::Permission,
            io::ErrorKind::NotFound => Kind::Missing,
            io::ErrorKind::AlreadyExists => Kind::Exists,
            io::ErrorKind::DirectoryNotEmpty => Kind::NotEmpty,
            io::ErrorKind::Unsupported => Kind::Unsupported,
            io::ErrorKind::ResourceBusy => Kind::Occupied,
            _ => Kind::Io,
        };
        #[cfg(windows)]
        let kind = match err.raw_os_error() {
            Some(32 | 33) => Kind::Occupied,
            Some(1 | 50) => Kind::Unsupported,
            _ => kind,
        };
        Self {
            code: err.raw_os_error(),
            ..Self::new(kind)
        }
    }
}

fn valid(name: &str) -> Result<(), Fault> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '\0', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].chars().count() == 1
            && stem.ends_with(|c: char| c.is_numeric())
    {
        return Err(Fault::new(Kind::Range));
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    static TEST_FAILURE: std::cell::Cell<Option<Stage>> = const {std::cell::Cell::new(None)};
}

#[cfg(test)]
fn fail_at(stage: Stage) -> Result<(), Fault> {
    if TEST_FAILURE.get() == Some(stage) {
        TEST_FAILURE.set(None);
        return Err(Fault::new(Kind::Io).at(stage));
    }
    Ok(())
}

pub struct Directory {
    path: PathBuf,
    // 创建时使用系统返回的绝对路径。对外的工作目录沿用规范拼写。
    #[cfg(windows)]
    native_path: PathBuf,
    pin: DirectoryIdentity,
    #[cfg(windows)]
    _ancestors: Vec<File>,
    parent: Option<Arc<Self>>,
    private: bool,
}
impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Directory([REDACTED])")
    }
}
impl Directory {
    /// # Errors
    /// 宿主提供的基目录不可用或运行目录未通过私有权限核验。
    pub fn runtime(base: &Path) -> Result<Arc<Self>, Fault> {
        // 宿主提供可信基目录。受控子项从这里开始逐层校验。
        if !base.try_exists()? {
            std::fs::create_dir_all(base)?;
        }
        Self::root(base)?.private("runtime")
    }
    /// # Errors
    /// 目录不为空、无法枚举或身份变化。
    pub fn neutral(
        base: Option<&Path>,
        name: &str,
        fallback: &std::sync::OnceLock<Exclusive>,
    ) -> Result<Arc<Self>, Fault> {
        let dir = if let Some(path) = base {
            Self::runtime(path)?.private(name)?
        } else {
            if fallback.get().is_none()
                && let Err(unused) = fallback.set(Self::temporary(name)?)
            {
                unused.remove_empty()?;
            }
            Arc::clone(
                fallback
                    .get()
                    .ok_or_else(|| Fault::new(Kind::Identity))?
                    .directory(),
            )
        };
        dir.check_empty()?;
        Ok(dir)
    }
    /// # Errors
    /// 根目录不是可信实体目录。
    pub fn root(path: &Path) -> Result<Arc<Self>, Fault> {
        Self::bind(path, false)
    }
    fn bind(path: &Path, temporary: bool) -> Result<Arc<Self>, Fault> {
        if path.as_os_str().is_empty() {
            return Err(Fault::new(Kind::Range));
        }
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(Fault::new(Kind::Redirect));
        }
        #[cfg(windows)]
        let original = (temporary, os::open(path, true, false)?);
        let path = path.canonicalize()?;
        #[cfg(windows)]
        let native_path = path;
        #[cfg(windows)]
        let path = crate::paths::normalize_windows_canonical_path(&native_path);
        #[cfg(windows)]
        let ancestors = os::pin_ancestors(&path, || Ok(()))?;
        #[cfg(windows)]
        let handle = os::open(&path, true, false)?;
        #[cfg(windows)]
        if os::identity(&original.1)? != os::identity(&handle)? {
            return Err(Fault::new(Kind::Identity));
        }
        #[cfg(unix)]
        let handle = os::root(&path)?;
        #[cfg(unix)]
        os::trust_root(&handle, temporary)?;
        Ok(Arc::new(Self {
            pin: DirectoryIdentity::bind(handle)?,
            path,
            #[cfg(windows)]
            _ancestors: ancestors,
            #[cfg(windows)]
            native_path,
            parent: None,
            private: false,
        }))
    }
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// # Errors
    /// 根链上有身份变化或私有权限失效。
    pub fn check(&self) -> Result<(), Fault> {
        if let Some(parent) = &self.parent {
            parent.check()?;
        }
        #[cfg(unix)]
        if os::identity(&os::root(&self.path)?)? != self.pin.id {
            return Err(Fault::new(Kind::Identity));
        }
        self.pin.check()?;
        if self.private {
            os::verify(&self.pin.handle, true)?;
        }
        Ok(())
    }
    /// # Errors
    /// 分别返回目录污染、枚举失败和身份错误。
    pub fn check_empty(&self) -> Result<(), Fault> {
        self.check()?;
        match std::fs::read_dir(&self.path)
            .map_err(|e| Fault::from(e).at(Stage::Enumerate))?
            .next()
        {
            None => self.check(),
            Some(Ok(_)) => Err(Fault::new(Kind::NotEmpty)),
            Some(Err(e)) => Err(Fault::from(e).at(Stage::Enumerate)),
        }
    }
    fn open(&self, name: &str, dir: bool, remove: bool) -> Result<File, Fault> {
        valid(name)?;
        self.check()?;
        #[cfg(windows)]
        {
            os::open(&self.path.join(name), dir, remove)
        }
        #[cfg(unix)]
        {
            let _ = remove;
            os::open(self, name, dir)
        }
    }
    fn child(
        self: &Arc<Self>,
        name: &str,
        private: bool,
        remove: bool,
    ) -> Result<Arc<Self>, Fault> {
        let handle = self.open(name, true, remove)?;
        let result = Arc::new(Self {
            pin: DirectoryIdentity::bind(handle)?,
            #[cfg(windows)]
            _ancestors: Vec::new(),
            #[cfg(windows)]
            native_path: self.native_path.join(name),
            path: self.path.join(name),
            private,
            parent: Some(Arc::clone(self)),
        });
        result.check()?;
        Ok(result)
    }
    /// # Errors
    /// 分量非法、目标缺失或类型不符。
    pub fn existing(self: &Arc<Self>, name: &str) -> Result<Arc<Self>, Fault> {
        self.child(name, false, false)
    }
    /// # Errors
    /// 创建失败或复用时权限不满足。
    pub fn private(self: &Arc<Self>, name: &str) -> Result<Arc<Self>, Fault> {
        valid(name)?;
        #[cfg(windows)]
        let _preparation = preparation::Preparation::acquire(self.pin.id, name);
        self.check()?;
        match self.exclusive(name) {
            Ok(created) => {
                // 共享目录复用时不保留独占删除权。先核验重开后的身份。
                let id = created.dir.pin.id;
                #[cfg(all(test, windows))]
                preparation_tests::created(name, id);
                drop(created);
                let dir = self.child(name, true, false)?;
                if dir.pin.id != id {
                    return Err(Fault::new(Kind::Identity));
                }
                Ok(dir)
            }
            Err(e) if e.kind == Kind::Exists => self.child(name, true, false),
            Err(e) => Err(e),
        }
    }
    /// # Errors
    /// 已存在、创建或权限校验失败。不接管冲突项。
    pub fn exclusive(self: &Arc<Self>, name: &str) -> Result<Exclusive, Fault> {
        valid(name)?;
        self.check()?;
        os::mkdir(self, name).map_err(|e| e.at(Stage::Create))?;
        let dir = self.child(name, false, true).map_err(|e| Fault {
            effect: Effect::Created,
            rollback: Some(Kind::Identity),
            ..e
        })?;
        let mut owned = Exclusive { dir };
        if let Err(e) = os::verify(&owned.dir.pin.handle, true) {
            let rollback = owned.remove_empty().err().map(|e| e.kind);
            return Err(Fault {
                effect: Effect::Created,
                rollback,
                ..e.at(Stage::Verify)
            });
        }
        Arc::get_mut(&mut owned.dir)
            .ok_or_else(|| Fault::new(Kind::Identity))?
            .private = true;
        Ok(owned)
    }
    /// # Errors
    /// 系统随机源失败、冲突耗尽或独占创建失败。
    pub fn random(self: &Arc<Self>, prefix: &str) -> Result<Exclusive, Fault> {
        for _ in 0..8 {
            let suffix =
                crate::random::generate_host_boot_id().map_err(|_| Fault::new(Kind::Query))?;
            match self.exclusive(&format!("{prefix}-{suffix}")) {
                Err(e) if e.kind == Kind::Exists => {}
                other => return other,
            }
        }
        Err(Fault::new(Kind::Exists))
    }
    /// # Errors
    /// 临时根不可信或随机目录创建失败。
    pub fn temporary(prefix: &str) -> Result<Exclusive, Fault> {
        Self::bind(&std::env::temp_dir().canonicalize()?, true)?.random(prefix)
    }
}

#[derive(Debug)]
pub struct Exclusive {
    dir: Arc<Directory>,
}
impl Exclusive {
    #[must_use]
    pub fn directory(&self) -> &Arc<Directory> {
        &self.dir
    }
    /// # Errors
    /// 目录非空、身份变化或删除失败。
    pub fn remove_empty(&self) -> Result<(), Fault> {
        self.remove_with_budget(&Budget::default())
    }
    /// # Errors
    /// 校验或删除前预算不足时保留目录。
    pub fn remove_with_budget(&self, budget: &Budget) -> Result<(), Fault> {
        budget.check()?;
        let d = &self.dir;
        let parent = d.parent.as_ref().ok_or_else(|| Fault::new(Kind::Range))?;
        parent.check()?;
        let name = d
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Fault::new(Kind::Range))?;
        budget.check()?;
        os::unlink(parent, name, &d.pin.handle, true, budget)
    }
    fn remove_pinned(&self, budget: &mut Budget) -> Result<(), Fault> {
        loop {
            budget.check()?;
            self.dir.check()?;
            match self.remove_with_budget(budget) {
                Err(e) if budget.should_retry(e) => budget.retry()?,
                other => return other,
            }
        }
    }
    /// # Errors
    /// 独占创建、写入、刷新或交付检查失败，保留回滚错误。
    pub fn copy(&self, name: &str, src: &mut impl io::Read) -> Result<OwnedFile, Fault> {
        self.copy_until(name, src, || false)
    }
    /// # Errors
    /// 取消后不再调度新写入，已创建的副本按独立预算补偿。
    pub fn copy_until(
        &self,
        name: &str,
        src: &mut impl io::Read,
        stopped: impl Fn() -> bool,
    ) -> Result<OwnedFile, Fault> {
        let active = || {
            if stopped() {
                Err(Fault::new(Kind::Budget))
            } else {
                Ok(())
            }
        };
        active()?;
        valid(name)?;
        self.dir.check()?;
        active()?;
        #[cfg(test)]
        fail_at(Stage::Create)?;
        let mut dst = os::create(&self.dir, name).map_err(|e| e.at(Stage::Create))?;
        let id = os::identity(&dst).map_err(|e| Fault {
            effect: Effect::Created,
            rollback: Some(Kind::Identity),
            ..e
        })?;
        let owned = OwnedFile {
            pin: std::sync::Mutex::new(None),
            parent: Arc::clone(&self.dir),
            name: name.to_owned(),
            id,
        };
        let result = (|| {
            os::verify(&dst, false).map_err(|e| e.at(Stage::Verify))?;
            let mut buffer = [0_u8; 8192];
            loop {
                active()?;
                let n = src
                    .read(&mut buffer)
                    .map_err(|e| Fault::from(e).at(Stage::Write))?;
                if n == 0 {
                    break;
                }
                let mut rest = &buffer[..n];
                while !rest.is_empty() {
                    active()?;
                    #[cfg(test)]
                    fail_at(Stage::Write)?;
                    let written = dst
                        .write(rest)
                        .map_err(|e| Fault::from(e).at(Stage::Write))?;
                    if written == 0 {
                        return Err(Fault::new(Kind::Io).at(Stage::Write));
                    }
                    rest = &rest[written..];
                }
            }
            active()?;
            #[cfg(test)]
            fail_at(Stage::Flush)?;
            dst.flush().map_err(|e| Fault::from(e).at(Stage::Flush))?;
            active()?;
            let pin = self.dir.open(name, false, false)?;
            if os::identity(&pin)? != id {
                return Err(Fault::new(Kind::Identity));
            }
            *owned
                .pin
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(pin);
            drop(dst);
            #[cfg(test)]
            fail_at(Stage::Verify)?;
            owned.verify()
        })();
        if let Err(e) = result {
            let rollback = owned.remove(&mut Budget::default()).err().map(|e| e.kind);
            return Err(Fault {
                effect: Effect::Created,
                rollback,
                ..e
            });
        }
        Ok(owned)
    }
}
pub struct OwnedFile {
    pin: std::sync::Mutex<Option<File>>,
    parent: Arc<Directory>,
    name: String,
    id: Identity,
}
impl OwnedFile {
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.parent.path.join(&self.name)
    }
    /// # Errors
    /// 目标被替换或不满足私有读写要求。
    pub fn verify(&self) -> Result<(), Fault> {
        let file = self.parent.open(&self.name, false, false)?;
        if os::identity(&file)? != self.id {
            return Err(Fault::new(Kind::Identity));
        }
        os::verify(&file, false).map_err(|e| e.at(Stage::Verify))
    }
    /// # Errors
    /// 身份变化、删除失败或批次预算耗尽。
    pub fn remove(&self, budget: &mut Budget) -> Result<bool, Fault> {
        budget.step()?;
        loop {
            budget.check()?;
            let outcome = (|| {
                self.parent
                    .check()
                    .map_err(|_| Fault::new(Kind::Identity))?;
                let file = self.parent.open(&self.name, false, true)?;
                if os::identity(&file)? != self.id {
                    return Err(Fault::new(Kind::Identity));
                }
                budget.check()?;
                let mut pin = self
                    .pin
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                budget.check()?;
                os::unlink(&self.parent, &self.name, &file, false, budget)?;
                pin.take();
                Ok(())
            })();
            match outcome {
                Ok(()) => return Ok(true),
                Err(e) if e.kind == Kind::Missing => {
                    self.parent.check()?;
                    return Ok(false);
                }
                Err(e) if budget.should_retry(e) => budget.retry()?,
                Err(e) => return Err(e.at(Stage::Remove)),
            }
        }
    }
}

pub struct Budget {
    deadline: Instant,
    retries: u8,
    attempts: u8,
    single_attempt: bool,
    #[cfg(all(windows, feature = "test-support"))]
    release_on_retry: Option<File>,
    wait: Duration,
    remaining: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self::until(Instant::now() + Duration::from_secs(2))
    }
}
impl Budget {
    #[must_use]
    pub fn until(deadline: Instant) -> Self {
        Self {
            deadline: deadline.min(Instant::now() + Duration::from_secs(2)),
            retries: 8,
            attempts: 0,
            single_attempt: false,
            #[cfg(all(windows, feature = "test-support"))]
            release_on_retry: None,
            wait: Duration::from_millis(200),
            remaining: 10000,
        }
    }
    /// # Errors
    /// 批次截止后禁止继续调度变更。
    pub fn check(&self) -> Result<(), Fault> {
        if Instant::now() >= self.deadline {
            Err(Fault::new(Kind::Budget))
        } else {
            Ok(())
        }
    }
    fn step(&mut self) -> Result<(), Fault> {
        self.check()?;
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| Fault::new(Kind::Budget))?;
        Ok(())
    }
    /// 每项只尝试一次，保留原生拒绝。正常的次数或时限耗尽仍报告预算不足。
    #[must_use]
    pub fn single_attempt() -> Self {
        Self {
            single_attempt: true,
            ..Self::default()
        }
    }

    fn should_retry(&self, fault: Fault) -> bool {
        !self.single_attempt && fault.disposition() == Disposition::RetryWithIdentity
    }

    /// 禁止文件系统重试，首次清理仍受原遍历预算约束。
    pub fn disable_retries(&mut self) {
        self.retries = 0;
    }
    #[must_use]
    pub fn retries_performed(&self) -> usize {
        usize::from(self.attempts)
    }
    #[cfg(all(windows, feature = "test-support"))]
    pub fn release_on_retry(&mut self, file: Option<File>) {
        self.release_on_retry = file;
    }
    fn retry(&mut self) -> Result<(), Fault> {
        self.check()?;
        let delay = self
            .wait
            .min(Duration::from_millis(25))
            .min(self.deadline.saturating_duration_since(Instant::now()));
        if self.retries == 0 || delay.is_zero() {
            return Err(Fault::new(Kind::Budget));
        }
        self.retries -= 1;
        self.attempts += 1;
        #[cfg(all(windows, feature = "test-support"))]
        drop(self.release_on_retry.take());
        self.wait -= delay;
        std::thread::sleep(delay);
        self.check()
    }
}

/// 每个目标都经上层识别后绑定实际父目录与目标。根目录不接受删除授权。
pub enum Selection {
    Keep,
    Inspect,
    RemoveTree,
    RemoveFile,
}
#[derive(Debug, Default)]
pub struct Report {
    pub deleted: usize,
    pub missing: usize,
    pub skipped: usize,
    pub failed: usize,
    pub incomplete: usize,
    pub unknown_total: bool,
    pub truncated: bool,
    pub by_kind: std::collections::BTreeMap<Kind, usize>,
    pub samples: Vec<Fault>,
}
impl Report {
    fn fail(&mut self, e: Fault) {
        *self.by_kind.entry(e.kind).or_default() += 1;
        self.failed += 1;
        self.incomplete += 1;
        const {
            assert!(std::mem::size_of::<Fault>() <= 128);
        }
        if self.samples.len() < 16 {
            self.samples.push(e);
        } else {
            self.truncated = true;
        }
    }
}
/// 历史清扫权限仅在实例锁有效期间借用。
/// ```compile_fail
/// use auriga_platform::fs::controlled::{Directory,Budget,Selection};
/// let root=Directory::root(std::path::Path::new(".")).unwrap();
/// root.sweep(&mut Budget::default(),|_,_,_|Selection::RemoveTree);
/// ```
pub struct History<'a> {
    lock: &'a crate::lock::DirectoryLock,
    dir: Arc<Directory>,
}
impl History<'_> {
    pub fn sweep(
        &self,
        budget: &mut Budget,
        select: impl Fn(usize, &str, bool) -> Selection,
    ) -> Report {
        if let Err(fault) = self.dir.validate_lock(self.lock) {
            let mut report = Report {
                unknown_total: true,
                ..Report::default()
            };
            report.fail(fault);
            return report;
        }
        self.dir.sweep(budget, select)
    }
}
impl Exclusive {
    pub fn sweep(
        &self,
        budget: &mut Budget,
        select: impl Fn(usize, &str, bool) -> Selection,
    ) -> Report {
        self.dir.sweep(budget, select)
    }
}
impl Directory {
    fn validate_lock(&self, lock: &crate::lock::DirectoryLock) -> Result<(), Fault> {
        self.check()?;
        let mut root = self;
        while let Some(parent) = &root.parent {
            root = parent;
        }
        let valid_scope = lock.history.iter().any(|p| root.path.join(p) == self.path);
        if !valid_scope
            || lock.lock_path().file_name() != Some(std::ffi::OsStr::new("host.lock"))
            || os::identity(&root.open("host.lock", false, false)?)?
                != os::identity(&lock.lock_file)?
        {
            return Err(Fault::new(Kind::Range));
        }
        Ok(())
    }
    /// # Errors
    /// 必须持有同一受控根的实例锁，仅接受获取锁时绑定的确切目录。
    pub fn history<'a>(
        self: &Arc<Self>,
        lock: &'a crate::lock::DirectoryLock,
    ) -> Result<History<'a>, Fault> {
        self.validate_lock(lock)?;
        Ok(History {
            lock,
            dir: self.clone(),
        })
    }
    fn sweep(
        self: &Arc<Self>,
        budget: &mut Budget,
        select: impl Fn(usize, &str, bool) -> Selection,
    ) -> Report {
        let mut report = Report::default();
        if let Err(e) = self.walk(budget, &select, 0, &mut report) {
            report.fail(e);
            report.unknown_total = true;
        }
        report
    }
    fn walk(
        self: &Arc<Self>,
        budget: &mut Budget,
        select: &impl Fn(usize, &str, bool) -> Selection,
        depth: usize,
        report: &mut Report,
    ) -> Result<(), Fault> {
        // 每层只持有目录及流式枚举器。限制长路径累计缓冲，预留系统枚举空间。
        if depth >= 32 || self.path.as_os_str().len() > 8192 {
            return Err(Fault::new(Kind::Budget));
        }
        budget.check()?;
        self.check()?;
        budget.check()?;
        let mut entries =
            std::fs::read_dir(self.path()).map_err(|e| Fault::from(e).at(Stage::Enumerate))?;
        loop {
            budget.check()?;
            #[cfg(test)]
            fail_at(Stage::Enumerate)?;
            let Some(entry) = entries.next() else {
                return Ok(());
            };
            budget.step()?;
            let entry = entry.map_err(|e| Fault::from(e).at(Stage::Enumerate))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                report.incomplete += 1;
                report.skipped += 1;
                continue;
            };
            let ty = entry
                .file_type()
                .map_err(|e| Fault::from(e).at(Stage::Enumerate))?;
            if !ty.is_file() && !ty.is_dir() {
                report.incomplete += 1;
                report.skipped += 1;
                continue;
            }
            budget.check()?;
            let observed = self.open(name, ty.is_dir(), false)?;
            let expected = os::identity(&observed)?;
            let selection = select(depth, name, ty.is_dir());
            budget.check()?;
            let result = match selection {
                Selection::Inspect | Selection::RemoveTree if ty.is_dir() => {
                    let remove = matches!(selection, Selection::RemoveTree);
                    drop(observed);
                    let child = self.child(name, false, remove)?;
                    if child.pin.id != expected {
                        return Err(Fault::new(Kind::Identity));
                    }
                    child.walk(budget, select, depth + 1, report)?;
                    if !remove {
                        continue;
                    }
                    budget.check()?;
                    Exclusive { dir: child }
                        .remove_pinned(budget)
                        .map(|()| true)
                }
                Selection::RemoveFile if ty.is_file() => {
                    let handle = observed;
                    let owned = OwnedFile {
                        pin: std::sync::Mutex::new(Some(handle.try_clone()?)),
                        parent: Arc::clone(self),
                        name: name.into(),
                        id: expected,
                    };
                    let result = owned.remove(budget);
                    drop(handle);
                    result
                }
                _ => {
                    report.incomplete += 1;
                    report.skipped += 1;
                    continue;
                }
            };
            match result {
                Ok(true) => report.deleted += 1,
                Ok(false) => report.missing += 1,
                Err(e) if matches!(e.kind, Kind::Identity | Kind::Budget) => return Err(e),
                Err(e) => report.fail(e),
            }
        }
    }
}

#[cfg(test)]
mod bounds {
    use super::*;
    #[test]
    fn plat_109_each_failure_rolls_back_only_the_new_copy() {
        let root = Directory::temporary("auri-rollback").unwrap();
        let keep = root.copy("keep", &mut &b"keep"[..]).unwrap();
        for stage in [Stage::Create, Stage::Write, Stage::Flush, Stage::Verify] {
            TEST_FAILURE.set(Some(stage));
            let fault = root.copy("copy", &mut &b"sample"[..]).err().unwrap();
            assert_eq!(fault.stage, stage);
            assert_eq!(fault.rollback, None);
            assert_eq!(
                fault.effect,
                if stage == Stage::Create {
                    Effect::None
                } else {
                    Effect::Created
                }
            );
            assert!(!root.directory().path().join("copy").exists());
            keep.verify().unwrap();
        }
        TEST_FAILURE.set(Some(Stage::Enumerate));
        let report = root.sweep(&mut Budget::default(), |_, _, _| Selection::RemoveFile);
        assert!(report.unknown_total);
        assert_eq!(report.samples[0].stage, Stage::Enumerate);
        assert_eq!(
            (report.failed, report.incomplete, report.deleted),
            (1, 1, 0)
        );
        assert_eq!(std::fs::read(keep.path()).unwrap(), b"keep");
        keep.remove(&mut Budget::default()).unwrap();
        drop(keep);
        root.remove_empty().unwrap();
    }

    #[test]
    fn plat_111_partial_walk_exhausts_one_budget_and_resumes_with_a_new_batch() {
        let root = Directory::temporary("auri-batch").unwrap();
        for i in 0..8 {
            root.copy(&format!("item{i}"), &mut &b"value"[..]).unwrap();
        }
        let mut budget = Budget {
            remaining: 5,
            ..Budget::default()
        };
        let first = root.sweep(&mut budget, |_, _, _| Selection::RemoveFile);
        let remaining = std::fs::read_dir(root.directory().path()).unwrap().count();
        assert!(first.deleted > 0 && remaining > 0);
        assert_eq!(first.deleted + remaining, 8);
        assert!(first.unknown_total);
        assert_eq!(first.by_kind.get(&Kind::Budget), Some(&1));
        let again = root.sweep(&mut budget, |_, _, _| Selection::RemoveFile);
        assert_eq!(again.deleted, 0);
        let next = root.sweep(&mut Budget::default(), |_, _, _| Selection::RemoveFile);
        assert_eq!(next.deleted, remaining);
        assert_eq!(
            (next.failed, next.incomplete, next.unknown_total),
            (0, 0, false)
        );
        root.remove_empty().unwrap();
    }

    #[test]
    fn plat_106_components_and_exclusive_creation_are_atomic() {
        let root = Directory::temporary("auri-range").unwrap();
        let dir = root.directory();
        for invalid in [
            ".", "..", "/", "C:", "NUL.txt", "CONIN$", "CONOUT$", "LPT1.log", "COM9", "a/b",
            "a\\b", "a:b", "x ", "x.", "x\0", "a\n", "*", "?", "<", ">", "|",
        ] {
            assert_eq!(dir.exclusive(invalid).unwrap_err().kind, Kind::Range);
        }
        let barrier = std::sync::Barrier::new(8);
        let results = std::thread::scope(|s| {
            let workers: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        dir.exclusive("once")
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        for result in results {
            match result {
                Ok(child) => child.remove_empty().unwrap(),
                Err(e) => assert_eq!(e.kind, Kind::Exists),
            }
        }
        root.remove_empty().unwrap();
    }

    #[test]
    fn work_and_retry_are_shared_and_reports_stay_bounded() {
        let mut budget = Budget::default();
        for _ in 0..10000 {
            budget.step().unwrap();
        }
        assert_eq!(budget.step().unwrap_err().kind, Kind::Budget);
        for _ in 0..8 {
            budget.retry().unwrap();
        }
        assert_eq!(budget.retry().unwrap_err().kind, Kind::Budget);
        assert_eq!(budget.wait, Duration::ZERO);
        let mut report = Report::default();
        for _ in 0..10000 {
            report.fail(Fault::new(Kind::Permission));
        }
        assert_eq!(report.samples.len(), 16);
        assert!(report.truncated);
        assert_eq!(report.by_kind[&Kind::Permission], 10000);
    }
    #[test]
    fn depth_limit_keeps_deeper_resources() {
        let root = Directory::temporary("auri-depth").unwrap();
        let mut dir = root.directory().clone();
        let mut levels = Vec::new();
        for _ in 0..33 {
            let next = dir.exclusive("d").unwrap();
            dir = next.directory().clone();
            levels.push(next);
        }
        drop(dir);
        let path = levels.last().unwrap().directory().path().to_owned();
        drop(levels);
        let report = root.sweep(&mut Budget::default(), |_, _, _| Selection::RemoveTree);
        assert_eq!(report.by_kind.get(&Kind::Budget), Some(&1));
        assert!(report.unknown_total && path.exists());
        for item in path.ancestors().take(33) {
            std::fs::remove_dir(item).unwrap();
        }
        root.remove_empty().unwrap();
    }
}
