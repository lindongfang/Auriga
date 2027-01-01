//! 授权工作区白名单、路径防逃逸、安全 Git 与 Worktree 回收台账边界骨架。
//!
//! 边界纪律：
//! - 拒绝任意绝对路径、裸 `..` 穿越与非法 Windows NTFS ADS；
//! - 节点自调任何 `git` 命令强制注入 `-c core.hooksPath=NUL`；
//! - 诚实定位 Git Worktree 为并发防写冲突隔离（非 OS 强沙箱），并明示 `git diff` 不含 NTFS ADS。

use auriga_platform::fs_guard::{PathGuardError, validate_relative_subpath};
use std::path::{Path, PathBuf};

pub fn register_root(path: &Path) -> anyhow::Result<PathBuf> {
    let root = dunce::canonicalize(path)?;
    anyhow::ensure!(
        root.is_dir() && root.to_str().is_some(),
        "工作区必须是可访问的目录"
    );
    Ok(root)
}

pub(crate) fn authorized_root(root: &Path) -> bool {
    register_root(root).is_ok_and(|current| current == root)
}

/// 节点自调 Git 命令时必须强制注入的禁用外部 hook 参数。
pub const GIT_SAFE_HOOKS_ARGS: [&str; 2] = ["-c", "core.hooksPath=NUL"];

/// `node.db` 中 `worktree_ledger` 回收台账状态机（防 Windows 文件句柄占用导致孤儿脱管）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeLifecycleState {
    /// 正在创建 Worktree。
    Allocating,
    /// 已绑定活跃会话并上锁，禁止自动清理。
    LockedActive,
    /// 正在检查未提交改动、停止关联进程并清理目录。
    Releasing,
    /// 遇 Windows 句柄占用清理失败，保留台账由后台定时重试直至磁盘清空。
    PendingCleanup,
    /// 已彻底清理并执行 `git worktree prune`。
    Cleaned,
}

/// 校验工作区内相对路径请求，复用 `auriga-platform::fs_guard` 单一路径守卫。
pub fn check_workspace_relative_path(relative_path: &str) -> Result<(), PathGuardError> {
    validate_relative_subpath(relative_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegates_workspace_subpath_validation_and_exposes_safe_git_flags() {
        assert_eq!(check_workspace_relative_path("crates/auriga-node"), Ok(()));
        assert_eq!(
            check_workspace_relative_path("..\\escape.txt"),
            Err(PathGuardError::ParentTraversal)
        );
        assert_eq!(GIT_SAFE_HOOKS_ARGS, ["-c", "core.hooksPath=NUL"]);
    }
}
