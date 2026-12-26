//! 宿主无 Shell Git Worktree 控制面端口适配器。
//!
//! 将控制面 [`WorktreePort`] 契约委派给 `auriga_workspace::worktree` 的无 Shell 执行原语，
//! 并基于异步预热 [`LoginEnvProvider`] 注入生效运行环境（如用户扩展 `PATH`）。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ports::harness::BoxFuture;
use crate::ports::worktree::{
    WorktreeCreateRequest, WorktreePort, WorktreePortError, WorktreePrepared,
};
use auriga_protocol::ContractErrorCategory;
use auriga_workspace::worktree::{
    DEFAULT_GIT_COMMAND_TIMEOUT, GitWorktreeExecOptions, WorktreeOpError, create_git_worktree,
    probe_git_repo, remove_git_worktree,
};
use tracing::warn;

use crate::login_env::LoginEnvProvider;

/// 默认受管 Worktree 隔离根目录名（位于 `<data_dir>/worktrees`）。
pub const DEFAULT_MANAGED_WORKTREES_DIR_NAME: &str = "worktrees";

/// 基于 `auriga_workspace::worktree` 的跨平台 `WorktreePort` 宿主实现。
#[derive(Clone)]
pub struct HostWorktreeAdapter {
    host: Arc<auriga_workspace::GitHost>,
    managed_root: PathBuf,
    login_env: Arc<LoginEnvProvider>,
}

impl fmt::Debug for HostWorktreeAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostWorktreeAdapter")
            .field("managed_root", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

impl HostWorktreeAdapter {
    /// 构造绑定受管隔离根目录与异步登录环境提供器的 Worktree 适配器。
    #[must_use]
    pub fn new(
        host: Arc<auriga_workspace::GitHost>,
        managed_root: PathBuf,
        login_env: Arc<LoginEnvProvider>,
    ) -> Self {
        Self {
            host,
            managed_root,
            login_env,
        }
    }

    async fn build_exec_options(&self) -> Option<GitWorktreeExecOptions> {
        let snap = self.login_env.get_or_capture().await;
        Some(GitWorktreeExecOptions {
            operation: self.host.enter()?,
            base_env: snap.as_env_map().clone(),
            timeout: DEFAULT_GIT_COMMAND_TIMEOUT,
        })
    }
}

pub(crate) fn git_host(
    registry: Arc<auriga_platform::process::ManagedProcessRegistry>,
) -> Arc<auriga_workspace::GitHost> {
    use auriga_platform::process::ReapState;
    auriga_workspace::GitHost::with_capture_observer(registry, |kind, error| {
        let auriga_platform::process::CaptureError { cause, reap } = error;
        if matches!(reap, Some(ReapState::Failed | ReapState::Unconfirmed)) {
            warn!(?kind, ?cause, ?reap, "Git 进程组回收未确认");
        } else {
            tracing::debug!(?kind, ?cause, ?reap, "Git 短命令未完成");
        }
    })
}

fn map_worktree_op_error_detailed(err: &WorktreeOpError) -> WorktreePortError {
    match err {
        WorktreeOpError::InvalidBranchName(_) => WorktreePortError::InvalidBranchName,
        WorktreeOpError::CreationUnconfirmed => WorktreePortError::CreationUnconfirmed,
        WorktreeOpError::InvalidPath(_) => WorktreePortError::InvalidPath,
        WorktreeOpError::NotGitRepository => WorktreePortError::NotGitRepository,
        WorktreeOpError::BranchConflict(_) => WorktreePortError::BranchConflict,
        WorktreeOpError::WorktreePathConflict => WorktreePortError::WorktreePathConflict,
        WorktreeOpError::BaseRefNotFound => WorktreePortError::BaseBranchNotFound,
        WorktreeOpError::GitNotFound => WorktreePortError::GitNotFound,
        WorktreeOpError::Timeout => WorktreePortError::Timeout,
        WorktreeOpError::Capture(_)
        | WorktreeOpError::CommandFailed { .. }
        | WorktreeOpError::Io { .. } => WorktreePortError::ExecutionFailed,
    }
}

impl WorktreePort for HostWorktreeAdapter {
    fn is_enabled(&self) -> bool {
        true
    }

    fn probe_git_branch<'a>(&'a self, workspace_path: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let trimmed = workspace_path.trim();
            if trimmed.is_empty() {
                return None;
            }
            let started = std::time::Instant::now();
            let opts = self.build_exec_options().await?;
            let env_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _cancel = CancelQuery(Arc::downgrade(&opts.operation));
            let path = PathBuf::from(trimmed);
            let probe_started = std::time::Instant::now();
            let join_res = tokio::task::spawn_blocking(move || probe_git_repo(&path, &opts)).await;
            let probe_ms = u64::try_from(probe_started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let total_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let (outcome, branch) = match join_res {
                Ok(Ok(Some(probe))) => {
                    let has_branch = probe.current_branch.is_some();
                    (
                        if has_branch {
                            "branch"
                        } else {
                            "detached_head"
                        },
                        probe.current_branch,
                    )
                }
                Ok(Ok(None)) => ("non_repo", None),
                Ok(Err(_)) => ("probe_error", None),
                Err(_) => ("join_error", None),
            };
            if total_ms >= 1000 || matches!(outcome, "probe_error" | "join_error") {
                warn!(
                    env_ms,
                    probe_ms, total_ms, outcome, "Git 分支探测耗时偏高或未完成"
                );
            } else {
                tracing::debug!(env_ms, probe_ms, total_ms, outcome, "Git 分支探测完成");
            }
            branch
        })
    }

    fn prepare_worktree(
        &self,
        req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
        Box::pin(async move {
            self.prepare_worktree_detailed(req)
                .await
                .map_err(WorktreePortError::category)
        })
    }

    fn prepare_worktree_detailed(
        &self,
        req: WorktreeCreateRequest,
    ) -> BoxFuture<'_, Result<WorktreePrepared, WorktreePortError>> {
        Box::pin(async move {
            let opts = self
                .build_exec_options()
                .await
                .ok_or(WorktreePortError::ExecutionFailed)?;
            let managed_root = self.managed_root.clone();
            let result = tokio::task::spawn_blocking(move || {
                create_git_worktree(
                    Path::new(req.source_workspace_path.trim()),
                    &managed_root,
                    &req.new_branch,
                    req.base_branch.as_deref(),
                    &opts,
                )
            })
            .await
            .map_err(|err| {
                warn!(error = %err, "阻塞式创建 Git Worktree 后台任务失败");
                WorktreePortError::ExecutionFailed
            })?;

            match result {
                Ok(created) => Ok(WorktreePrepared {
                    canonical_worktree_path: created
                        .canonical_worktree_path
                        .to_string_lossy()
                        .into_owned(),
                    git_branch: created.git_branch,
                    worktree_display_path: created.display_path,
                }),
                Err(err) => {
                    let mapped = map_worktree_op_error_detailed(&err);
                    let category = mapped.category();
                    warn!(?category, "Git Worktree 隔离创建失败");
                    Err(mapped)
                }
            }
        })
    }

    fn remove_worktree<'a>(
        &'a self,
        canonical_worktree_path: &'a str,
    ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
        Box::pin(async move {
            let opts = self
                .build_exec_options()
                .await
                .ok_or(ContractErrorCategory::InternalUnavailable)?;
            let managed_root = self.managed_root.clone();
            let wt_path = PathBuf::from(canonical_worktree_path.trim());
            let result = tokio::task::spawn_blocking(move || {
                remove_git_worktree(&managed_root, &wt_path, &opts)
            })
            .await
            .map_err(|err| {
                warn!(error = %err, "阻塞式移除 Git Worktree 后台任务失败");
                ContractErrorCategory::InternalUnavailable
            })?;

            match result {
                Ok(removed) => Ok(removed),
                Err(err) => {
                    let category = map_worktree_op_error_detailed(&err).category();
                    warn!(?category, "Git Worktree 受管回收失败");
                    Err(category)
                }
            }
        })
    }
}

pub(crate) struct CancelQuery(pub std::sync::Weak<auriga_workspace::GitOperation>);
impl Drop for CancelQuery {
    fn drop(&mut self) {
        if let Some(op) = self.0.upgrade() {
            op.cancel();
        }
    }
}

#[test]
fn wgit_capture_diagnostics_do_not_change_port_errors() {
    use auriga_platform::process::{CaptureCause, CaptureError, ReapState};
    for (cause, reap, expected) in [
        (
            Some(CaptureCause::Timeout),
            Some(ReapState::Confirmed),
            WorktreePortError::Timeout,
        ),
        (
            Some(CaptureCause::Timeout),
            Some(ReapState::Failed),
            WorktreePortError::ExecutionFailed,
        ),
        (
            None,
            Some(ReapState::Failed),
            WorktreePortError::ExecutionFailed,
        ),
        (
            Some(CaptureCause::Cancelled),
            Some(ReapState::Unconfirmed),
            WorktreePortError::ExecutionFailed,
        ),
        (
            Some(CaptureCause::Spawn),
            None,
            WorktreePortError::ExecutionFailed,
        ),
        (
            Some(CaptureCause::PipeRead),
            Some(ReapState::Confirmed),
            WorktreePortError::ExecutionFailed,
        ),
    ] {
        let error = WorktreeOpError::from(CaptureError { cause, reap });
        let mapped = map_worktree_op_error_detailed(&error);
        assert_eq!(mapped, expected);
        assert_eq!(
            mapped.category(),
            ContractErrorCategory::InternalUnavailable
        );
    }
}
