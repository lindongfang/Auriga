//! 控制面无 Shell Git Worktree 隔离窄端口（依赖反转边界）。
//!
//! 领域与应用编排层通过本端口完成仓库探测、Worktree 创建与受管移除，
//! 不直接耦合系统进程原语或 Git CLI 实现。

use std::fmt;

use auriga_protocol::ContractErrorCategory;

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

/// 成功创建的受管隔离 Git Worktree 结果（自定义脱敏 `Debug` 隐匿物理目录与相对展示路径，业务字段仍原样保留供存储与 UI 展示）。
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
            .field("worktree_display_path", &"[REDACTED]")
            .finish()
    }
}

/// Git Worktree 端口细粒度语义错误（仅返回脱敏提示，不含物理路径或环境信息）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorktreePortError {
    /// 当前宿主未启用 Git Worktree 隔离能力。
    Unsupported,
    /// 目标工作区目录不是有效的 Git 仓库。
    NotGitRepository,
    /// 指定的基准分支不存在或仓库尚无有效提交。
    BaseBranchNotFound,
    /// 目标分支已存在或已被其他 Worktree 占用。
    BranchConflict,
    /// 隔离 Worktree 目标目录已存在或被占用。
    WorktreePathConflict,
    /// 分支或 Ref 名称未通过白名单校验。
    InvalidBranchName,
    /// 工作区或隔离目录路径无效或越界。
    InvalidPath,
    /// 仅覆写旧版 `prepare_worktree` 接口的桩实现返回的通用请求参数错误。
    InvalidRequest,
    /// 宿主机未在可用 `PATH` 中找到 `git` 可执行文件。
    GitNotFound,
    /// `git` 命令执行超时并已被回收。
    Timeout,
    /// 底层 `git` 执行失败或文件系统不可用。
    ExecutionFailed,
    /// 已尝试创建，但无法确认最终状态。
    CreationUnconfirmed,
}

impl WorktreePortError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::Unsupported => ContractErrorCategory::CapabilityUnsupported,
            Self::NotGitRepository
            | Self::BaseBranchNotFound
            | Self::BranchConflict
            | Self::WorktreePathConflict
            | Self::InvalidBranchName
            | Self::InvalidPath
            | Self::InvalidRequest => ContractErrorCategory::InvalidRequest,
            Self::GitNotFound
            | Self::Timeout
            | Self::CreationUnconfirmed
            | Self::ExecutionFailed => ContractErrorCategory::InternalUnavailable,
        }
    }

    /// 从兼容的契约错误分类回退构造（供未覆写 [`WorktreePort::prepare_worktree_detailed`] 的桩使用）。
    #[must_use]
    pub const fn from_category(category: ContractErrorCategory) -> Self {
        match category {
            ContractErrorCategory::CapabilityUnsupported => Self::Unsupported,
            ContractErrorCategory::InvalidRequest => Self::InvalidRequest,
            _ => Self::ExecutionFailed,
        }
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::Unsupported => "当前宿主未启用 Git Worktree 隔离能力",
            Self::NotGitRepository => "Git Worktree 创建失败：目标工作区目录不是有效的 Git 仓库",
            Self::BaseBranchNotFound => {
                "Git Worktree 创建失败：指定的基准分支不存在或仓库尚无有效提交"
            }
            Self::BranchConflict => "Git Worktree 创建失败：目标分支已存在或已被其他 Worktree 占用",
            Self::WorktreePathConflict => "Git Worktree 创建失败：隔离 Worktree 目录已存在或被占用",
            Self::InvalidBranchName => "Git Worktree 创建失败：分支名称不合法",
            Self::InvalidPath => "Git Worktree 创建失败：工作区或隔离目录路径无效",
            Self::InvalidRequest => "Git Worktree 创建失败：参数无效或当前仓库状态不满足创建条件",
            Self::GitNotFound => "Git Worktree 创建失败：宿主机未找到可用的 git 可执行文件",
            Self::Timeout => "Git Worktree 创建失败：git 命令执行超时",
            Self::CreationUnconfirmed => "工作树创建结果未确认，未自动清理目标目录",
            Self::ExecutionFailed => "Git Worktree 创建失败：底层 git 执行或文件系统不可用",
        }
    }
}

/// Git Worktree 管理窄端口（由 `auriga-node` 注入跨平台实现）。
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

    /// 在受控隔离目录创建独立 Git Worktree 并返回细粒度脱敏错误（默认委派 [`Self::prepare_worktree`]）。
    fn prepare_worktree_detailed(
        &self,
        req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, WorktreePortError>> {
        Box::pin(async move {
            self.prepare_worktree(req)
                .await
                .map_err(WorktreePortError::from_category)
        })
    }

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

    fn prepare_worktree_detailed(
        &self,
        _req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, WorktreePortError>> {
        Box::pin(async { Err(WorktreePortError::Unsupported) })
    }

    fn remove_worktree<'a>(
        &'a self,
        _canonical_worktree_path: &'a str,
    ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }
}
