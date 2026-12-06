//! 控制面无 Shell Git Worktree 隔离窄端口（依赖反转边界）。
//!
//! 领域与应用编排层通过本端口完成仓库探测、Worktree 创建与受管移除，
//! 不直接耦合系统进程原语或 Git CLI 实现。

use std::fmt;

use auriga_contract::ContractErrorCategory;

use crate::ports::harness::BoxFuture;

/// 创建隔离 Git Worktree 请求参数（自定义脱敏 `Debug` 隐匿源工作区路径）。
#[derive(Clone, Eq, PartialEq)]
pub struct WorktreeCreateRequest {
    /// 源仓库或源工作区物理规范路径。
    pub source_workspace_path: String,
    /// 可选基准分支名（`None` 时取源工作区当前提交 `HEAD`）。
    pub base_branch: Option<String>,
    /// 目标新建分支名（由上层预先生成或来自调用方显式指定）。
    pub new_branch: String,
}

impl fmt::Debug for WorktreeCreateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorktreeCreateRequest")
            .field("source_workspace_path", &"[REDACTED]")
            .field("base_branch", &self.base_branch)
            .field("new_branch", &self.new_branch)
            .finish()
    }
}

/// 成功创建的受管隔离 Git Worktree 结果（自定义脱敏 `Debug` 隐匿物理目录）。
#[derive(Clone, Eq, PartialEq)]
pub struct WorktreePrepared {
    /// 规范化后的隔离 Worktree 物理绝对路径。
    pub canonical_worktree_path: String,
    /// 实际签出的 Git 分支名称。
    pub git_branch: String,
    /// 脱敏相对展示路径（`worktrees/<repo_hash>/<slug>-<branch_hash>`）。
    pub worktree_display_path: String,
}

impl fmt::Debug for WorktreePrepared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorktreePrepared")
            .field("canonical_worktree_path", &"[REDACTED]")
            .field("git_branch", &self.git_branch)
            .field("worktree_display_path", &self.worktree_display_path)
            .finish()
    }
}

/// Git Worktree 管理窄端口（由 `auriga-host` 注入跨平台实现）。
pub trait WorktreePort: Send + Sync {
    /// 是否已启用真实 Worktree 管理能力（未注入真实实现时返回 `false`）。
    fn is_enabled(&self) -> bool {
        true
    }

    /// 探测指定工作区目录当前的 Git 分支名称（非 Git 目录或 detached HEAD 返回 `None`）。
    fn probe_git_branch<'a>(&'a self, _workspace_path: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// 在受控隔离目录创建独立 Git Worktree 并返回规范化目录与脱敏展示标识。
    fn prepare_worktree(
        &self,
        req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>>;

    /// 移除指定规范化路径下的受管 Git Worktree 并清理 Git 元数据。
    fn remove_worktree<'a>(
        &'a self,
        canonical_worktree_path: &'a str,
    ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>>;
}

/// 未启用 Git Worktree 时的默认占位端口（向后兼容 `C-01` 占位拦截语义）。
#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedWorktreePort;

impl WorktreePort for UnsupportedWorktreePort {
    fn is_enabled(&self) -> bool {
        false
    }

    fn prepare_worktree(
        &self,
        _req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    fn remove_worktree<'a>(
        &'a self,
        _canonical_worktree_path: &'a str,
    ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }
}
