//! 目录固定与身份复核，不授予清理权限。
use super::{Fault, File, Identity, Kind, Path, os};

pub struct DirectoryIdentity {
    pub(super) handle: File,
    pub(super) id: Identity,
}

impl DirectoryIdentity {
    pub(super) fn bind(handle: File) -> Result<Self, Fault> {
        let id = os::identity(&handle)?;
        if id.1 == 0 {
            return Err(Fault::new(Kind::Identity));
        }
        Ok(Self { handle, id })
    }
    /// 观察期间允许外部所有者删除目录，不跟随末级链接。
    /// # Errors
    /// 目录缺失、重定向或身份不可用。
    pub fn open(path: &Path) -> Result<Self, Fault> {
        #[cfg(windows)]
        let handle = os::observe(path)?;
        #[cfg(unix)]
        let handle = os::root(path)?;
        Self::bind(handle)
    }
    pub(super) fn check(&self) -> Result<(), Fault> {
        if os::identity(&self.handle)? != self.id {
            return Err(Fault::new(Kind::Identity));
        }
        Ok(())
    }
    #[must_use]
    pub fn matches(&self, path: &Path) -> bool {
        self.check().is_ok() && Self::open(path).is_ok_and(|other| other.id == self.id)
    }
}
