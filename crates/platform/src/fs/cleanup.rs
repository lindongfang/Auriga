//! 普通目录单次清理权。业务方已经证明归属，平台仅验证目录与身份。
use super::{
    Arc, Budget, Directory, DirectoryIdentity, Exclusive, Fault, Kind, Path, Report, Selection, os,
    valid,
};

/// 一次性授权不能用于重建的同名对象。
/// ```compile_fail,E0382
/// fn reuse(grant:auriga_platform::fs::TreeCleanup<'_>){
///     let _=grant.remove();
///     let _=grant.remove();
/// }
/// ```
#[must_use]
pub struct TreeCleanup<'a> {
    scope: Binding<'a>,
    budget: &'a mut Budget,
}
struct Binding<'a> {
    parent: &'a DirectoryIdentity,
    target: &'a DirectoryIdentity,
    path: &'a Path,
}

impl<'a> TreeCleanup<'a> {
    /// 绑定已观察的父目录、目标及其直接子项名称。
    /// # Errors
    /// 不接受根、重定向、无效名称、身份不符或超出预算。
    pub fn bind(
        parent: &'a DirectoryIdentity,
        target: &'a DirectoryIdentity,
        path: &'a Path,
        budget: &'a mut Budget,
    ) -> Result<Self, Fault> {
        let scope = Binding {
            parent,
            target,
            path,
        };
        scope.verify(budget)?;
        Ok(Self { scope, budget })
    }
}
impl Binding<'_> {
    fn verify(&self, budget: &Budget) -> Result<(&Path, &str), Fault> {
        budget.check()?;
        let base = self.path.parent().ok_or_else(|| Fault::new(Kind::Range))?;
        let name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Fault::new(Kind::Range))?;
        valid(name)?;
        if !base.is_absolute() || self.parent.id == self.target.id || !self.parent.matches(base) {
            return Err(Fault::new(Kind::Identity));
        }
        budget.check()?;
        if !self.target.matches(self.path) {
            return Err(Fault::new(Kind::Identity));
        }
        Ok((base, name))
    }

    fn pin(&self, budget: &Budget) -> Result<Arc<Directory>, Fault> {
        let (base, name) = self.verify(budget)?;
        budget.check()?;
        #[cfg(windows)]
        let ancestors = os::pin_ancestors(base, || budget.check())?;
        budget.check()?;
        #[cfg(windows)]
        let handle = os::open(base, true, false)?;
        #[cfg(unix)]
        let handle = os::root(base)?;
        let parent = Arc::new(Directory {
            path: base.into(),
            #[cfg(windows)]
            native_path: base.into(),
            pin: DirectoryIdentity::bind(handle)?,
            parent: None,
            private: false,
            #[cfg(windows)]
            _ancestors: ancestors,
        });
        if parent.pin.id != self.parent.id {
            return Err(Fault::new(Kind::Identity));
        }
        budget.check()?;
        let child = parent.child(name, false, true)?;
        if child.pin.id != self.target.id {
            return Err(Fault::new(Kind::Identity));
        }
        Ok(child)
    }
}
impl TreeCleanup<'_> {
    /// 消耗本次授权。未核实的子项保留，调用者仍需在观察句柄释放后复查缺失。
    #[must_use]
    pub fn remove(self) -> Report {
        let Self { scope, budget } = self;
        let mut report = Report::default();
        let result = (|| {
            let dir = loop {
                match scope.pin(budget) {
                    Err(e) if budget.should_retry(e) => {
                        budget.retry()?;
                    }
                    other => break other?,
                }
            };
            dir.walk(
                budget,
                &|_, _, is_dir| {
                    if is_dir {
                        Selection::RemoveTree
                    } else {
                        Selection::RemoveFile
                    }
                },
                0,
                &mut report,
            )?;
            if report.incomplete == 0 {
                Exclusive { dir }.remove_pinned(budget)?;
                report.deleted += 1;
            } else {
                report.incomplete += 1;
            }
            Ok(())
        })();
        if let Err(e) = result {
            report.fail(e);
            report.unknown_total = true;
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn wgit_grant_refuses_replaced_target_and_parent() {
        for swap_parent in [false, true] {
            let fixture = Directory::temporary("auri-swap").unwrap();
            let root = fixture.directory().path().to_owned();
            drop(fixture);
            let base = root.join("base");
            let path = base.join("target");
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("original"), b"keep").unwrap();
            let parent = DirectoryIdentity::open(&base).unwrap();
            let target = DirectoryIdentity::open(&path).unwrap();
            let mut budget = Budget::default();
            let grant = TreeCleanup::bind(&parent, &target, &path, &mut budget).unwrap();
            let saved = root.join("saved");
            if swap_parent {
                fs::rename(&path, root.join("parked")).unwrap();
                fs::rename(&base, &saved).unwrap();
                fs::create_dir(&base).unwrap();
                fs::rename(root.join("parked"), &path).unwrap();
            } else {
                fs::rename(&path, &saved).unwrap();
                fs::create_dir(&path).unwrap();
            }
            fs::write(path.join("sentinel"), b"keep").unwrap();
            let report = grant.remove();
            assert_eq!(report.by_kind.get(&Kind::Identity), Some(&1));
            assert_eq!(report.deleted, 0);
            assert!(path.join("sentinel").is_file());
            assert!(
                if swap_parent { &path } else { &saved }
                    .join("original")
                    .is_file()
            );
            drop((parent, target));
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[cfg(all(windows, feature = "test-support"))]
    #[test]
    fn wgit_multiple_locks_consume_one_retry_allowance() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = Directory::temporary("auri-locks").unwrap();
        let root = fixture.directory().path();
        let hold = |name: &str| {
            let path = root.join(name);
            fs::write(&path, b"locked").unwrap();
            fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(path)
                .unwrap()
        };
        let mut budget = Budget {
            retries: 2,
            ..Budget::default()
        };
        budget.release_on_retry(Some(hold("a")));
        let second = hold("b");
        let first = fixture.sweep(&mut budget, |_, name, _| {
            if name == "a" {
                Selection::RemoveFile
            } else {
                Selection::Keep
            }
        });
        assert_eq!(first.deleted, 1);
        assert_eq!(budget.retries_performed(), 1);
        let next = fixture.sweep(&mut budget, |_, _, _| Selection::RemoveFile);
        assert_eq!(next.by_kind.get(&Kind::Budget), Some(&1));
        assert_eq!(budget.retries_performed(), 2);
        assert!(root.join("b").exists());
        drop(second);
        fs::remove_file(root.join("b")).unwrap();
        fixture.remove_empty().unwrap();
    }
    #[test]
    fn wgit_partial_cleanup_preserves_remaining_and_shared_budget() {
        let fixture = Directory::temporary("auri-batch").unwrap();
        let root = fixture.directory().path().to_owned();
        drop(fixture);
        let path = root.join("target");
        fs::create_dir(&path).unwrap();
        for i in 0..8 {
            fs::write(path.join(i.to_string()), b"x").unwrap();
        }
        let parent = DirectoryIdentity::open(&root).unwrap();
        let target = DirectoryIdentity::open(&path).unwrap();
        let mut budget = Budget {
            remaining: 5,
            ..Budget::default()
        };
        let report = TreeCleanup::bind(&parent, &target, &path, &mut budget)
            .unwrap()
            .remove();
        assert!(report.deleted > 0 && report.unknown_total && report.incomplete > 0);
        assert_eq!(report.deleted + fs::read_dir(&path).unwrap().count(), 8);
        assert_eq!(report.by_kind.get(&Kind::Budget), Some(&1));
        drop((parent, target));
        fs::remove_dir_all(root).unwrap();
    }
}
