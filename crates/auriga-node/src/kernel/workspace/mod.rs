//! 授权工作区白名单、路径防逃逸、安全 Git 与 Worktree 回收台账边界骨架。
//!
//! 边界纪律：
//! - 拒绝任意绝对路径、裸 `..` 穿越与非法 Windows NTFS ADS；
//! - 节点自调任何 `git` 命令强制注入 `-c core.hooksPath=NUL`；
//! - 诚实定位 Git Worktree 为并发防写冲突隔离（非 OS 强沙箱），并明示 `git diff` 不含 NTFS ADS。

use auriga_platform::fs_guard::{
    PathGuardError, canonical_cli_path, open_workspace_dir, resolve_workspace_path,
    validate_relative_subpath,
};
use std::path::{Path, PathBuf};

pub fn register_root(path: &Path) -> anyhow::Result<PathBuf> {
    let root = canonical_cli_path(path)?;
    anyhow::ensure!(root.is_dir(), "工作区必须是可访问的目录");
    Ok(root)
}

pub(crate) fn authorized_root(root: &Path) -> bool {
    register_root(root).is_ok_and(|current| current == root)
}

/// 缺失的原工作区仅允许按已登记的标识回看原生历史。拒绝替换根和失效链接。
pub(crate) fn missing_root(root: &Path) -> bool {
    root.symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && canonical_cli_path(root).is_ok_and(|current| current == root)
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

pub fn checked_file(root: &Path, relative: &str) -> anyhow::Result<PathBuf> {
    let file = resolve_workspace_path(root, relative)?;
    anyhow::ensure!(file.is_file(), "附件不可用");
    Ok(file)
}

pub fn files(root: &Path) -> anyhow::Result<Vec<String>> {
    let workspace = open_workspace_dir(root)?;
    let mut result = Vec::new();
    let mut queue = std::collections::VecDeque::from([PathBuf::new()]);
    let mut remaining = 8192;
    while let Some(relative) = queue.pop_front() {
        let entries = if relative.as_os_str().is_empty() {
            workspace.entries()?
        } else if let Ok(entries) = workspace.read_dir(&relative) {
            entries
        } else {
            continue;
        };
        for item in entries.flatten() {
            if remaining == 0 || result.len() >= 1000 {
                return Ok(result);
            }
            remaining -= 1;
            let part = item.file_name();
            let name = part.to_string_lossy();
            if matches!(
                name.as_ref(),
                ".git" | "node_modules" | "target" | ".agents"
            ) {
                continue;
            }
            let path = relative.join(&part);
            let Some(text) = path.to_str() else { continue };
            if check_workspace_relative_path(text).is_err() {
                continue;
            }
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_dir() {
                queue.push_back(path)
            } else if kind.is_file() {
                result.push(text.replace('\\', "/"))
            }
        }
    }
    Ok(result)
}

pub fn diff(root: &Path) -> anyhow::Result<String> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    anyhow::ensure!(authorized_root(root), "工作区不可用");
    let mut result = String::new();
    for staged in [false, true] {
        let mut git = Command::new("git");
        git.current_dir(root)
            .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap_or(root))
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(GIT_SAFE_HOOKS_ARGS)
            .args([
                "-c",
                "core.fsmonitor=false",
                "--no-pager",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=all",
                "--no-color",
                "--stat",
                "--patch",
            ]);
        if staged {
            git.arg("--cached");
        }
        let mut child = git
            .args(["--", "."])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut bytes = Vec::new();
        let read = child
            .stdout
            .take()
            .expect("piped")
            .take(512 * 1024 + 1)
            .read_to_end(&mut bytes);
        let truncated = bytes.len() > 512 * 1024;
        if truncated || read.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        read?;
        anyhow::ensure!(truncated || status.success(), "当前目录没有可用的 Git 差异");
        if !bytes.is_empty() {
            result.push_str(if staged { "已暂存\n" } else { "未暂存\n" });
            result.push_str(&String::from_utf8_lossy(&bytes));
            if truncated {
                result.push_str("\n差异已截断，请在本机查看完整内容。\n");
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_and_enumerate_reject_junctions_even_for_future_files() {
        use std::{fs, process::Command};
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        fs::create_dir_all(base.join("root/src")).unwrap();
        fs::create_dir(base.join("root-other")).unwrap();
        fs::write(base.join("root-other/outside.txt"), "private").unwrap();
        fs::write(base.join("root/src/inside.txt"), "public").unwrap();
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path root/link -Target (Get-Item root-other).FullName | Out-Null"])
            .current_dir(base)
            .status().unwrap();
        assert!(status.success());
        let root = register_root(&fs::canonicalize(base.join("root")).unwrap()).unwrap();
        assert!(!root.to_str().unwrap().starts_with(r"\\?\"));
        assert_eq!(files(&root).unwrap(), ["src/inside.txt"]);
        assert!(!auriga_platform::fs_guard::is_same_or_within_root(
            root.join("link/new/file.txt").to_str().unwrap(),
            root.to_str().unwrap(),
        ));
        assert_eq!(
            checked_file(&root, "src/inside.txt").unwrap(),
            root.join("src/inside.txt")
        );
        assert_eq!(
            resolve_workspace_path(&root, "src/new/file.txt").unwrap(),
            root.join("src/new/file.txt")
        );
        assert!(checked_file(&root, "src/new/file.txt").is_err());
        for path in [
            "link/outside.txt",
            "link/new/file.txt",
            "../root-other/x",
            "src/file:stream",
            "C:foo",
            "/absolute",
            r"\\server\share\x",
        ] {
            assert!(resolve_workspace_path(&root, path).is_err(), "{path}");
        }
    }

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
