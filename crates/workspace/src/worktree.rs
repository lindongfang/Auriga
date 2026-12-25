//! 跨平台无 Shell Git Worktree 隔离创建、探测与受限目录回收原语。
//!
//! 安全与生命周期铁律：
//! - 100% 经可执行文件绝对路径与参数数组直接执行 `git`，严禁通过 Shell 字符串拼接；
//! - 严格校验 Git 分支名白名单，拦截前导 `-` 参数注入、`..` 穿越、控制字符与 Shell/Git 元字符；
//! - 清理操作严格限定在 `managed_root` 下精确两级受管目录内，且以主仓库根目录为 `cwd` 执行移除。

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(test)]
use auriga_platform::fs::is_transient_remove_io_error;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};

/// 单条 `git` 进程输出流内存缓存硬上限（`1 MiB`，超出后继续读空至 `EOF` 防死锁）。
const MAX_CAPTURED_STREAM_BYTES: usize = 1024 * 1024;
/// 默认单次 `git` 命令有界超时时间。
pub const DEFAULT_GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// 受管 Worktree 移除遇到瞬态句柄占用时的默认初始退避间隔。
pub const DEFAULT_REMOVE_RETRY_INITIAL_DELAY: Duration = Duration::from_millis(100);
/// 受管 Worktree 移除指数退避的单次最大等待间隔。
pub const DEFAULT_REMOVE_RETRY_MAX_DELAY: Duration = Duration::from_millis(800);
/// 受管 Worktree 移除短重试的总等待时间上限（封顶 4 秒）。
pub const DEFAULT_REMOVE_RETRY_MAX_TOTAL_WAIT: Duration = Duration::from_secs(4);
/// `worktree remove` 短重试累计计数器（供测试防假阳性校验）。
static REMOVE_RETRY_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// 返回受管 Worktree 移除短重试累计次数（供测试断言重试分支真实触发）。
#[must_use]
pub fn worktree_remove_retry_count() -> usize {
    REMOVE_RETRY_COUNTER.load(Ordering::Relaxed)
}

/// 受管 Git Worktree 删除遭遇瞬态句柄占用时的有界指数退避策略。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorktreeRemoveRetryPolicy {
    /// 首次重试前的初始等待时长。
    pub initial_delay: Duration,
    /// 单次退避等待的封顶时长。
    pub max_delay: Duration,
    /// 整次移除流程允许花费的重试等待总预算上限。
    pub max_total_wait: Duration,
}

impl Default for WorktreeRemoveRetryPolicy {
    fn default() -> Self {
        Self {
            initial_delay: DEFAULT_REMOVE_RETRY_INITIAL_DELAY,
            max_delay: DEFAULT_REMOVE_RETRY_MAX_DELAY,
            max_total_wait: DEFAULT_REMOVE_RETRY_MAX_TOTAL_WAIT,
        }
    }
}

/// 绑定单次删除调用的总时长预算与指数退避状态机。
///
/// 截止时间在首次遭遇瞬态失败申请重试睡眠时才懒启动，避免前置 `git worktree list`
/// 校验或首次子进程冷启动耗时提前吞噬重试窗口。
struct RetryBackoffBudget {
    #[cfg(all(test, windows))]
    release_on_retry: Option<File>,
    max_total_wait: Duration,
    deadline: Option<Instant>,
    next_delay: Duration,
    max_delay: Duration,
    retries_performed: usize,
}

impl RetryBackoffBudget {
    fn new(policy: WorktreeRemoveRetryPolicy) -> Self {
        let initial = policy.initial_delay.max(Duration::from_millis(1));
        let max_delay = policy.max_delay.max(initial);
        Self {
            #[cfg(all(test, windows))]
            release_on_retry: None,
            max_total_wait: policy
                .max_total_wait
                .min(DEFAULT_REMOVE_RETRY_MAX_TOTAL_WAIT),
            deadline: None,
            next_delay: initial,
            max_delay,
            retries_performed: 0,
        }
    }

    fn cleanup_budget(&self) -> auriga_platform::fs::controlled::Budget {
        use auriga_platform::fs::controlled::Budget;
        if self.max_total_wait.is_zero() {
            let mut budget = Budget::default();
            budget.disable_retries();
            return budget;
        }
        Budget::until(
            self.deadline
                .unwrap_or_else(|| Instant::now() + self.max_total_wait),
        )
    }
    fn next_sleep_duration(&mut self) -> Option<Duration> {
        self.next_sleep_duration_at(Instant::now())
    }

    fn next_sleep_duration_at(&mut self, now: Instant) -> Option<Duration> {
        if self.max_total_wait.is_zero() {
            return None;
        }
        let deadline = *self
            .deadline
            .get_or_insert_with(|| now + self.max_total_wait);
        let remaining = deadline.saturating_duration_since(now);
        if remaining.is_zero() {
            return None;
        }
        let sleep_dur = self.next_delay.min(remaining);
        self.next_delay = self.next_delay.saturating_mul(2).min(self.max_delay);
        self.retries_performed += 1;
        Some(sleep_dur)
    }

    const fn retries_performed(&self) -> usize {
        self.retries_performed
    }
}

/// Git Worktree 原语语义化错误（对敏感物理路径与原始环境变量保持脱敏）。
#[derive(Debug)]
pub enum WorktreeOpError {
    /// 分支或 Ref 名称未通过严格白名单校验。
    InvalidBranchName(&'static str),
    /// 工作区或受管 Worktree 路径不合法、越界或包含非法段。
    InvalidPath(&'static str),
    /// 目标工作区不是有效的 Git 工作树仓库。
    NotGitRepository,
    /// 目标分支已存在或已被其他活跃 Worktree 检出占用。
    BranchConflict(&'static str),
    /// 目标受管 Worktree 隔离路径已存在或已被登记占用。
    WorktreePathConflict,
    /// 指定的基准分支不存在或仓库尚无有效提交（unborn HEAD）。
    BaseRefNotFound,
    /// 在生效搜索路径中未找到 `git` 可执行文件。
    GitNotFound,
    /// `git` 子进程超出有界超时并已被强杀回收。
    Timeout,
    /// 已尝试创建，但无法确认最终状态。
    CreationUnconfirmed,
    /// 捕获或回收失败。对外仅报告通用执行失败。
    Capture(auriga_platform::process::CaptureError),
    /// `git` 命令返回非零退出状态（附脱敏简短错误摘要）。
    CommandFailed {
        /// 出错操作阶段名称。
        op: &'static str,
        /// 脱敏且限长的失败说明。
        detail: String,
    },
    /// 文件系统或受管进程拉起 I/O 错误。
    Io {
        /// 操作阶段说明。
        op: &'static str,
        /// 底层系统错误。
        source: io::Error,
    },
}

impl From<auriga_platform::process::CaptureError> for WorktreeOpError {
    fn from(error: auriga_platform::process::CaptureError) -> Self {
        use auriga_platform::process::{CaptureCause, ReapState};
        match (error.cause, error.reap) {
            (Some(CaptureCause::Timeout), Some(ReapState::Confirmed)) => Self::Timeout,
            _ => Self::Capture(error),
        }
    }
}
impl WorktreeOpError {
    fn io(op: &'static str, source: io::Error) -> Self {
        Self::Io { op, source }
    }
}

impl fmt::Display for WorktreeOpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBranchName(reason) => write!(f, "非法 Git 分支名：{reason}"),
            Self::InvalidPath(reason) => write!(f, "非法 Worktree 路径：{reason}"),
            Self::NotGitRepository => write!(f, "目标工作区不是有效的 Git 仓库"),
            Self::BranchConflict(reason) => write!(f, "Git 分支冲突：{reason}"),
            Self::WorktreePathConflict => write!(f, "受管 Git Worktree 目标目录已存在或被占用"),
            Self::BaseRefNotFound => write!(f, "基准 Git 分支不存在或仓库尚无初始提交"),
            Self::GitNotFound => write!(f, "未在可用 PATH 中找到 git 可执行文件"),
            Self::CreationUnconfirmed => write!(f, "工作树创建结果未确认，未自动清理目标目录"),
            Self::Timeout => write!(f, "Git Worktree 命令执行超时并已回收"),
            Self::Capture(_) => write!(f, "Git Worktree 操作失败（git）：执行失败或输出不完整"),
            Self::CommandFailed { op, detail } => {
                if detail.is_empty() {
                    write!(f, "Git Worktree 操作失败（{op}）")
                } else {
                    write!(f, "Git Worktree 操作失败（{op}）：{detail}")
                }
            }
            Self::Io { op, source } => write!(f, "Git Worktree I/O 失败（{op}）：{source}"),
        }
    }
}

impl std::error::Error for WorktreeOpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(all(test, windows))]
type BeforeOwner = std::sync::Arc<dyn Fn(&Path) + Send + Sync>;

/// 无 Shell `git` 命令执行配置。
#[derive(Clone)]
pub struct GitWorktreeExecOptions {
    #[cfg(all(test, windows))]
    before_owner: Option<BeforeOwner>,
    pub operation: std::sync::Arc<crate::GitOperation>,
    /// 来自登录环境或测试隔离的环境变量覆写（如 `PATH`）。
    pub base_env: BTreeMap<String, String>,
    /// 单条 `git` 命令超时上限（默认 `30s`）。
    pub timeout: Duration,
}

impl Default for GitWorktreeExecOptions {
    fn default() -> Self {
        Self {
            #[cfg(all(test, windows))]
            before_owner: None,
            operation: crate::GitHost::standalone(ManagedProcessRegistry::new()),
            base_env: BTreeMap::new(),
            timeout: DEFAULT_GIT_COMMAND_TIMEOUT,
        }
    }
}

/// Git 仓库探测结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitRepoProbe {
    /// 规范化后的主仓库根目录物理路径。
    pub main_repo_root: PathBuf,
    /// 当前工作树所在分支名（detached HEAD 或无提交时为 `None`）。
    pub current_branch: Option<String>,
    /// 仓库内本地分支名列表（`refs/heads/*`）。
    pub local_branches: Vec<String>,
}

/// `git worktree list --porcelain` 单条工作树元数据。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GitWorktreeInfo {
    /// 规范化或原始的工作树目录路径。
    pub path: PathBuf,
    /// 检出分支短名（若为 detached/bare 则为 `None`）。
    pub branch: Option<String>,
    /// 是否为主工作树或锁定的工作树状态标记。
    pub is_bare: bool,
}

/// 成功创建的受管隔离 Git Worktree 描述。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreatedGitWorktree {
    /// 规范化后的新建隔离 Worktree 物理路径。
    pub canonical_worktree_path: PathBuf,
    /// 脱敏相对展示路径（`worktrees/<repo_hash>/<slug>-<branch_hash>`）。
    pub display_path: String,
    /// 新建分支名称。
    pub git_branch: String,
    /// 规范化后的主仓库根目录。
    pub main_repo_root: PathBuf,
}

/// 严格校验 Git Ref / 分支名白名单（适用于基准分支与目标分支）。
///
/// 规则：
/// - 长度 `1..=255`；
/// - 严禁以 `-` 开头（防 `--upload-pack` 等参数注入）；
/// - 严禁包含空白符或 ASCII 控制字符；
/// - 字符严格限定在 `[A-Za-z0-9._/-]`；
/// - 严禁首尾为 `/` 或 `.`，严禁 `..`、`//`、`/.`、`./` 及任何以 `.lock` 结尾的分段。
///
/// # Errors
///
/// 分支名违反上述任一规则时返回 [`WorktreeOpError::InvalidBranchName`]。
pub fn validate_git_branch_name(name: &str) -> Result<(), WorktreeOpError> {
    if name.is_empty() {
        return Err(WorktreeOpError::InvalidBranchName("分支名不能为空"));
    }
    if name.len() > 255 {
        return Err(WorktreeOpError::InvalidBranchName(
            "分支名长度不能超过 255 字节",
        ));
    }
    if name.starts_with('-') {
        return Err(WorktreeOpError::InvalidBranchName(
            "分支名严禁以 '-' 开头（防参数注入）",
        ));
    }
    if name.starts_with('/') || name.ends_with('/') {
        return Err(WorktreeOpError::InvalidBranchName(
            "分支名不能以 '/' 开头或结尾",
        ));
    }
    if name.starts_with('.') || name.ends_with('.') {
        return Err(WorktreeOpError::InvalidBranchName(
            "分支名不能以 '.' 开头或结尾",
        ));
    }
    if name.contains("..") || name.contains("//") || name.contains("/.") || name.contains("./") {
        return Err(WorktreeOpError::InvalidBranchName(
            "分支名包含非法路径段（.. / // / /. / ./）",
        ));
    }

    for byte in name.bytes() {
        if byte < 0x20 || byte == 0x7F {
            return Err(WorktreeOpError::InvalidBranchName("分支名包含控制字符"));
        }
        if byte.is_ascii_whitespace() {
            return Err(WorktreeOpError::InvalidBranchName("分支名不能包含空白字符"));
        }
        let allowed = byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'/' | b'-');
        if !allowed {
            return Err(WorktreeOpError::InvalidBranchName(
                "分支名包含白名单外的特殊或元字符",
            ));
        }
    }

    for segment in name.split('/') {
        if segment.is_empty() {
            return Err(WorktreeOpError::InvalidBranchName("分支名存在空分段"));
        }
        if segment.starts_with('.') {
            return Err(WorktreeOpError::InvalidBranchName(
                "分支分段不能以 '.' 开头",
            ));
        }
        if Path::new(segment)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lock"))
        {
            return Err(WorktreeOpError::InvalidBranchName(
                "分支分段不能以 '.lock' 结尾",
            ));
        }
    }

    Ok(())
}

/// 严格校验新建 Git 分支名（在 [`validate_git_branch_name`] 基础上额外拒绝保留字 `HEAD`）。
///
/// # Errors
///
/// 当名称非法或等于 `"HEAD"` 时返回 [`WorktreeOpError::InvalidBranchName`]。
pub fn validate_new_branch_name(name: &str) -> Result<(), WorktreeOpError> {
    validate_git_branch_name(name)?;
    if name == "HEAD" {
        return Err(WorktreeOpError::InvalidBranchName(
            "新建分支名不能为保留字 HEAD",
        ));
    }
    Ok(())
}

/// 从给定环境变量映射（或回退当前进程 `PATH`）检索 `git` 可执行文件绝对路径。
///
/// 严禁依赖 Shell 进行命令解析。
///
/// # Errors
///
/// 无法在搜索路径中找到常规 `git` 可执行文件时返回 [`WorktreeOpError::GitNotFound`]。
pub use crate::git::resolve_git_executable;
/// 基于规范化主仓库路径与新建分支名计算受控两级隔离目录及脱敏相对展示路径。
///
/// 目录布局：`<managed_root>/<repo_hash_16hex>/<slug_max40>-<branch_hash_8hex>`。
///
/// # Errors
///
/// 分支名非法或路径组件校验失败时返回 [`WorktreeOpError`]。
pub fn compute_managed_worktree_path(
    managed_root: &Path,
    main_repo_root: &Path,
    new_branch: &str,
) -> Result<(PathBuf, String), WorktreeOpError> {
    if managed_root.as_os_str().is_empty() {
        return Err(WorktreeOpError::InvalidPath("受管 Worktree 根目录不能为空"));
    }
    validate_new_branch_name(new_branch)?;
    let canon_repo = canonicalize_workspace_path(main_repo_root)
        .map_err(|_| WorktreeOpError::InvalidPath("无法规范化主仓库根目录"))?;

    let repo_hash = fnv1a_64(canon_repo.to_string_lossy().as_bytes());
    let branch_hash_u32 = u32::try_from(fnv1a_64(new_branch.as_bytes()) & 0xFFFF_FFFF).unwrap_or(0);

    let mut slug = String::with_capacity(40);
    for ch in new_branch.chars() {
        if slug.len() >= 40 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            slug.push(ch);
        } else {
            slug.push('-');
        }
    }
    let trimmed_slug = slug.trim_matches('-');
    let safe_slug = if trimmed_slug.is_empty() {
        "wt"
    } else {
        trimmed_slug
    };

    let repo_dir_name = format!("{repo_hash:016x}");
    let wt_dir_name = format!("{safe_slug}-{branch_hash_u32:08x}");

    let full_path = managed_root.join(&repo_dir_name).join(&wt_dir_name);
    let display_path = format!("worktrees/{repo_dir_name}/{wt_dir_name}");
    Ok((full_path, display_path))
}

/// 校验目标路径严格位于 `managed_root` 之下且不含符号链接越界或 `..` 穿越。
///
/// 当 `require_two_level` 为 `true` 时，额外要求相对 `managed_root` 精确为两级普通子目录
/// `<repo_hash>/<wt_dir>`（严禁匹配 `managed_root` 自身或单级 `<repo_hash>` 父目录）。
///
/// # Errors
///
/// 根目录不存在、目标越界、含 `..` 段、本身为符号链接或不符合层级要求时返回 [`WorktreeOpError::InvalidPath`]。
pub fn ensure_path_within_managed_root(
    managed_root: &Path,
    target: &Path,
    require_two_level: bool,
) -> Result<PathBuf, WorktreeOpError> {
    if managed_root.as_os_str().is_empty() || target.as_os_str().is_empty() {
        return Err(WorktreeOpError::InvalidPath("受管路径或目标路径不能为空"));
    }
    if !managed_root.exists() {
        return Err(WorktreeOpError::InvalidPath("受管 Worktree 根目录尚未建立"));
    }
    let canon_root = canonicalize_workspace_path(managed_root)
        .map_err(|_| WorktreeOpError::InvalidPath("无法规范化受管 Worktree 根目录"))?;

    if target
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(WorktreeOpError::InvalidPath(
            "目标路径禁止包含 '..' 父目录穿越段",
        ));
    }

    let canon_target = canonicalize_allowing_missing_leaf(target)?;
    if !canon_target.starts_with(&canon_root) || canon_target == canon_root {
        return Err(WorktreeOpError::InvalidPath(
            "目标路径越界，不在受管 Worktree 根目录子树内",
        ));
    }

    let rel = canon_target
        .strip_prefix(&canon_root)
        .map_err(|_| WorktreeOpError::InvalidPath("目标路径无法相对受管根目录定位"))?;
    let normal_count = rel
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if require_two_level && normal_count != 2 {
        return Err(WorktreeOpError::InvalidPath(
            "清理目标必须精确位于受管根目录下的两级隔离目录",
        ));
    }

    Ok(canon_target)
}

fn canonicalize_allowing_missing_leaf(target: &Path) -> Result<PathBuf, WorktreeOpError> {
    if let Ok(meta) = fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return Err(WorktreeOpError::InvalidPath(
                "受管 Worktree 清理目标禁止为符号链接或连接点",
            ));
        }
        return canonicalize_workspace_path(target)
            .map_err(|_| WorktreeOpError::InvalidPath("无法规范化目标路径"));
    }

    let mut tail: Vec<OsString> = Vec::new();
    let mut cursor = target.to_path_buf();
    loop {
        if let Ok(meta) = fs::symlink_metadata(&cursor) {
            if meta.file_type().is_symlink() {
                return Err(WorktreeOpError::InvalidPath(
                    "目标路径祖先链包含受限符号链接",
                ));
            }
            let mut base = canonicalize_workspace_path(&cursor)
                .map_err(|_| WorktreeOpError::InvalidPath("无法规范化目标已存在祖先"))?;
            for seg in tail.iter().rev() {
                base.push(seg);
            }
            return Ok(base);
        }
        let Some(name) = cursor.file_name().map(OsStr::to_os_string) else {
            return Err(WorktreeOpError::InvalidPath(
                "目标路径没有有效已存在祖先目录",
            ));
        };
        tail.push(name);
        if !cursor.pop() {
            return Err(WorktreeOpError::InvalidPath("目标路径无法回溯到已存在祖先"));
        }
    }
}

/// 探测指定目录是否为有效 Git 仓库并返回主仓库根目录、当前分支及本地分支列表。
///
/// 若目录不存在返回 `InvalidPath`，若目录存在但非 Git 仓库返回 `Ok(None)`。
///
/// # Errors
///
/// `git` 缺失、执行超时或读取元数据异常时返回 [`WorktreeOpError`]。
pub fn probe_git_repo(
    dir: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<Option<GitRepoProbe>, WorktreeOpError> {
    let canon_dir = canonicalize_workspace_path(dir)
        .map_err(|_| WorktreeOpError::InvalidPath("待探测工作区目录不存在或无法访问"))?;

    let inside = run_git_args(&canon_dir, &["rev-parse", "--is-inside-work-tree"], opts)?;
    if inside.exit_code != 0 || inside.stdout_trimmed() != "true" {
        return Ok(None);
    }

    let toplevel_out = run_git_args(&canon_dir, &["rev-parse", "--show-toplevel"], opts)?;
    if toplevel_out.exit_code != 0 {
        return Ok(None);
    }
    let toplevel_raw = toplevel_out.stdout_trimmed();
    if toplevel_raw.is_empty() {
        return Ok(None);
    }
    let toplevel = canonicalize_workspace_path(Path::new(toplevel_raw))
        .map_err(|_| WorktreeOpError::InvalidPath("无法规范化 Git 仓库根目录"))?;

    let common_out = run_git_args(&canon_dir, &["rev-parse", "--git-common-dir"], opts)?;
    let main_repo_root = if common_out.exit_code == 0 {
        let common_raw = common_out.stdout_trimmed();
        let common_abs = resolve_relative_to(&canon_dir, Path::new(common_raw));
        if let Ok(canon_common) = canonicalize_workspace_path(&common_abs)
            && canon_common.file_name().is_some_and(|n| n == ".git")
            && let Some(parent) = canon_common.parent()
        {
            canonicalize_workspace_path(parent).unwrap_or(toplevel)
        } else {
            toplevel
        }
    } else {
        toplevel
    };

    let head_out = run_git_args(&canon_dir, &["rev-parse", "--abbrev-ref", "HEAD"], opts)?;
    let current_branch = if head_out.exit_code == 0 {
        let b = head_out.stdout_trimmed();
        if b.is_empty() || b == "HEAD" {
            None
        } else {
            Some(b.to_owned())
        }
    } else {
        None
    };

    let refs_out = run_git_args(
        &main_repo_root,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        opts,
    )?;
    let local_branches = if refs_out.exit_code == 0 {
        refs_out
            .stdout_string()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };

    Ok(Some(GitRepoProbe {
        main_repo_root,
        current_branch,
        local_branches,
    }))
}

/// 列出仓库当前登记的全部 Git Worktree 元数据。
///
/// # Errors
///
/// 非 Git 仓库或 `git` 执行失败时返回 [`WorktreeOpError`]。
pub fn list_git_worktrees(
    repo_dir: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<Vec<GitWorktreeInfo>, WorktreeOpError> {
    let Some(probe) = probe_git_repo(repo_dir, opts)? else {
        return Err(WorktreeOpError::NotGitRepository);
    };
    list_git_worktrees_for_root(&probe.main_repo_root, opts)
}

fn list_git_worktrees_for_root(
    main_repo_root: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<Vec<GitWorktreeInfo>, WorktreeOpError> {
    let out = run_git_args(
        main_repo_root,
        &["worktree", "list", "--porcelain", "-z"],
        opts,
    )?;
    if out.exit_code != 0 {
        return Err(WorktreeOpError::CommandFailed {
            op: "list_worktrees",
            detail: sanitize_git_stderr_with_paths(&out.stderr, &[main_repo_root]),
        });
    }

    let raw = std::str::from_utf8(&out.stdout).map_err(|_| unproven())?;
    let mut rows = Vec::new();
    for record in raw.strip_suffix("\0\0").ok_or_else(unproven)?.split("\0\0") {
        let mut parts = record.split('\0');
        let path = PathBuf::from(
            parts
                .next()
                .and_then(|v| v.strip_prefix("worktree "))
                .ok_or_else(unproven)?,
        );
        if !path.is_absolute() {
            return Err(unproven());
        }
        let head = parts.next().ok_or_else(unproven)?;
        let bare = head == "bare";
        let mut branch = None;
        if !bare {
            let oid = head.strip_prefix("HEAD ").ok_or_else(unproven)?;
            if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|v| v.is_ascii_hexdigit()) {
                return Err(unproven());
            }
            let item = parts.next().ok_or_else(unproven)?;
            if item != "detached" {
                branch = Some(
                    item.strip_prefix("branch refs/heads/")
                        .filter(|s| !s.is_empty())
                        .ok_or_else(unproven)?
                        .to_owned(),
                );
            }
        }
        if !parts.all(|v| matches!(v.split(' ').next(), Some("locked" | "prunable"))) {
            return Err(unproven());
        }
        rows.push(GitWorktreeInfo {
            path: canonicalize_workspace_path(&path).unwrap_or(path),
            branch,
            is_bare: bare,
        });
    }
    if rows.first().is_none_or(|item| item.path != main_repo_root) {
        return Err(unproven());
    }
    Ok(rows)
}

/// 在受控隔离目录下创建独立 Git Worktree 并切出新分支。
///
/// 注意：先校验所有分支名参数，任何非法分支名将在拉起任何外部 `git` 进程前拦截返回。
///
/// # Errors
///
/// 分支名非法、非 Git 仓库、基准分支不存在、同名分支/目录冲突或 `git worktree add` 失败时返回错误。
#[allow(clippy::too_many_lines)]
pub fn create_git_worktree(
    repo_dir: &Path,
    managed_root: &Path,
    new_branch: &str,
    base_branch: Option<&str>,
    opts: &GitWorktreeExecOptions,
) -> Result<CreatedGitWorktree, WorktreeOpError> {
    // 1. 先执行纯内存白名单校验，确保任何非法分支名零外部进程拉起。
    validate_new_branch_name(new_branch)?;
    if let Some(base) = base_branch {
        validate_git_branch_name(base)?;
    }

    if managed_root.as_os_str().is_empty() {
        return Err(WorktreeOpError::InvalidPath("受管 Worktree 根目录不能为空"));
    }

    // 2. 探测主仓库根目录。
    let Some(probe) = probe_git_repo(repo_dir, opts)? else {
        return Err(WorktreeOpError::NotGitRepository);
    };
    let main_repo_root = probe.main_repo_root;

    // worktree list 读取整仓登记，不得与本宿主同仓的另一条 add 交错。
    let _creation = opts
        .operation
        .begin_creation(&main_repo_root, opts.timeout)?;

    // 3. 确定受管隔离路径并校验不越界。
    fs::create_dir_all(managed_root)
        .map_err(|err| WorktreeOpError::io("创建受管 Worktree 根目录", err))?;
    let (target_path, display_path) =
        compute_managed_worktree_path(managed_root, &main_repo_root, new_branch)?;
    let checked_target = ensure_path_within_managed_root(managed_root, &target_path, true)?;

    // 4. 先拦截同分支已被其他活跃 Worktree 检出或本地分支已存在，再拦截目标隔离目录冲突。
    let existing = list_git_worktrees_for_root(&main_repo_root, opts)?;
    if existing
        .iter()
        .any(|w| w.branch.as_deref() == Some(new_branch))
    {
        return Err(WorktreeOpError::BranchConflict(
            "目标分支已被其他活跃工作树检出",
        ));
    }

    let new_ref = format!("refs/heads/{new_branch}");
    let show_new = run_git_args(
        &main_repo_root,
        &["show-ref", "--verify", "--quiet", &new_ref],
        opts,
    )?;
    if show_new.exit_code == 0 {
        return Err(WorktreeOpError::BranchConflict("目标本地分支已存在"));
    }

    if !missing(&checked_target)? {
        return Err(WorktreeOpError::WorktreePathConflict);
    }
    if existing.iter().any(|w| w.path == checked_target) {
        return Err(WorktreeOpError::WorktreePathConflict);
    }

    // 6. 解析并校验基准提交（支持指定本地分支或默认 HEAD；unborn 仓库报 BaseRefNotFound）。
    let base_commit_ref = if let Some(base) = base_branch {
        let full_base = format!("refs/heads/{base}^{{commit}}");
        let verify_base = run_git_args(
            &main_repo_root,
            &["rev-parse", "--verify", "--quiet", &full_base],
            opts,
        )?;
        if verify_base.exit_code != 0 {
            return Err(WorktreeOpError::BaseRefNotFound);
        }
        format!("refs/heads/{base}")
    } else {
        let verify_head = run_git_args(
            &main_repo_root,
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            opts,
        )?;
        if verify_head.exit_code != 0 {
            return Err(WorktreeOpError::BaseRefNotFound);
        }
        "HEAD".to_owned()
    };

    // 7. 创建父目录后无 Shell 执行 `git worktree add -b <new_branch> -- <wt_path> <base_ref>`。
    if let Some(parent) = checked_target.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| WorktreeOpError::io("创建受管 Worktree 仓库隔离父目录", err))?;
    }

    let parent = checked_target.parent().ok_or_else(unproven)?;
    let canonical_root = canonicalize_workspace_path(managed_root).map_err(|_| unproven())?;
    let expected = compute_managed_worktree_path(&canonical_root, &main_repo_root, new_branch)?.0;
    if checked_target != expected || !missing(&checked_target)? {
        return Err(unproven());
    }
    let root_id =
        auriga_platform::fs::DirectoryIdentity::open(managed_root).map_err(|_| unproven())?;
    let parent_id = auriga_platform::fs::DirectoryIdentity::open(parent).map_err(|_| unproven())?;
    let add_args = [
        OsString::from("worktree"),
        OsString::from("add"),
        OsString::from("-b"),
        OsString::from(new_branch),
        OsString::from("--"),
        checked_target.as_os_str().to_os_string(),
        OsString::from(&base_commit_ref),
    ];
    // 只在单测和集成测试中区分确认失败阶段，不向调用方暴露参数、物理路径或 Git 输出。
    let uncertain = |stage: &'static str| {
        #[cfg(any(test, feature = "test-support"))]
        eprintln!("CreationUnconfirmed stage={stage}");
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = stage;
        WorktreeOpError::CreationUnconfirmed
    };
    let add_out =
        run_git_os_args(&main_repo_root, &add_args, opts).map_err(|_| uncertain("add.execute"))?;
    if add_out.exit_code != 0 {
        return Err(uncertain("add.exit"));
    }
    let canonical_wt =
        canonicalize_workspace_path(&checked_target).map_err(|_| uncertain("target.open"))?;
    #[cfg(windows)]
    let original = auriga_platform::fs::DirectoryIdentity::open(&canonical_wt)
        .map_err(|_| uncertain("target.open"))?;
    let same = || {
        #[cfg(windows)]
        if !original.matches(&canonical_wt) {
            return false;
        }
        root_id.matches(managed_root) && parent_id.matches(parent) && canonical_wt == checked_target
    };
    let repo =
        confirm_created_owner(&canonical_root, &canonical_wt, opts, same).map_err(uncertain)?;
    if repo != main_repo_root {
        return Err(uncertain("owner.mismatch"));
    }
    if !registered(&main_repo_root, &canonical_wt, opts).map_err(|err| {
        uncertain(match err {
            WorktreeOpError::InvalidPath(_) => "list.parse",
            WorktreeOpError::CommandFailed {
                op: "list_worktrees",
                ..
            } => "list.exit",
            _ => "list.execute",
        })
    })? {
        return Err(uncertain("list.absent"));
    }
    if !same() {
        return Err(uncertain("target.identity"));
    }
    Ok(CreatedGitWorktree {
        canonical_worktree_path: canonical_wt,
        display_path,
        git_branch: new_branch.to_owned(),
        main_repo_root,
    })
}

/// 在严格受管两级边界内安全移除指定 Git Worktree 并执行 `git worktree prune --dry-run`。
///
/// 使用默认有界指数退避策略应对三平台（尤其是 Windows）瞬态文件/目录句柄占用，
/// 对越界、未登记或非瞬态错误立即快速失败而不盲目重试。
///
/// 关键不变量：
/// - 严格禁止移除 `managed_root` 自身、单级父目录或任意外部/主仓库目录；
/// - 始终先定位到 `main_repo_root` 并将 **`cwd` 设为主仓库根目录**再执行 `git worktree remove --force -- <wt>`，
///   严禁以待删除工作树自身作为 `cwd`；
/// - 首次缺证或目录消失时拒绝继续。
///
/// # Errors
///
/// 路径越界、属主仓库根目录冲突、非瞬态执行错误或超出指数退避总预算仍被占锁失败时返回 [`WorktreeOpError`]。
pub fn remove_git_worktree(
    managed_root: &Path,
    worktree_path: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<bool, WorktreeOpError> {
    remove_git_worktree_with_policy(
        managed_root,
        worktree_path,
        opts,
        WorktreeRemoveRetryPolicy::default(),
    )
}

/// 使用自定义重试退避策略在严格受管两级边界内安全移除指定 Git Worktree 并执行 `git worktree prune --dry-run`。
///
/// 主要用于测试注入短预算窗口以验证瞬态重试、超预算超时及非瞬态零重试边界。
///
/// # Errors
///
/// 路径越界、属主仓库根目录冲突、非瞬态执行错误或超出指数退避总预算仍被占锁失败时返回 [`WorktreeOpError`]。
pub fn remove_git_worktree_with_policy(
    managed_root: &Path,
    worktree_path: &Path,
    opts: &GitWorktreeExecOptions,
    policy: WorktreeRemoveRetryPolicy,
) -> Result<bool, WorktreeOpError> {
    remove_git_worktree_inner(managed_root, worktree_path, opts, policy).0
}

fn remove_git_worktree_inner(
    managed_root: &Path,
    worktree_path: &Path,
    opts: &GitWorktreeExecOptions,
    policy: WorktreeRemoveRetryPolicy,
) -> (Result<bool, WorktreeOpError>, usize) {
    let mut budget = RetryBackoffBudget::new(policy);
    let result = remove_verified(managed_root, worktree_path, opts, &mut budget);
    (result, budget.retries_performed())
}
fn unproven() -> WorktreeOpError {
    WorktreeOpError::InvalidPath("工作树归属或解绑未确认")
}
fn missing(path: &Path) -> Result<bool, WorktreeOpError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(_) => Err(unproven()),
    }
}
fn registered(
    repo: &Path,
    wt: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<bool, WorktreeOpError> {
    let rows = list_git_worktrees_for_root(repo, opts)?;
    Ok(rows.iter().any(|row| row.path == wt))
}

// 只重读本地归属证明。add 和登记查询均在循环外，移除路径不使用此预算。
fn confirm_created_owner(
    root: &Path,
    wt: &Path,
    opts: &GitWorktreeExecOptions,
    same: impl Fn() -> bool,
) -> Result<PathBuf, &'static str> {
    let mut delays = [20, 40, 80, 120].into_iter();
    loop {
        #[cfg(all(test, windows))]
        if let Some(hook) = &opts.before_owner {
            hook(wt);
        }
        if opts.operation.stopped() {
            return Err("owner.cancelled");
        }
        if !same() {
            return Err("target.identity");
        }
        match read_owner(root, wt) {
            Ok(repo) => return Ok(repo),
            Err(err) if auriga_platform::fs::is_windows_sharing_violation(&err) => {
                let delay = delays.next().ok_or("owner.sharing")?;
                thread::sleep(Duration::from_millis(delay));
            }
            Err(_) => return Err("owner.read"),
        }
    }
}

fn owner(root: &Path, wt: &Path) -> Result<PathBuf, WorktreeOpError> {
    read_owner(root, wt).map_err(|_| unproven())
}

fn read_owner(root: &Path, wt: &Path) -> io::Result<PathBuf> {
    let repo = parse_worktree_gitdir_commondir(wt)?;
    let hash = format!("{:016x}", fnv1a_64(repo.to_string_lossy().as_bytes()));
    if wt == repo || wt.parent() != Some(root.join(hash).as_path()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(repo)
}
fn remove_verified(
    root: &Path,
    wt: &Path,
    opts: &GitWorktreeExecOptions,
    budget: &mut RetryBackoffBudget,
) -> Result<bool, WorktreeOpError> {
    use auriga_platform::fs::DirectoryIdentity;
    let canonical = ensure_path_within_managed_root(root, wt, true)?;
    if canonical != wt {
        return Err(unproven());
    }
    let parent = wt.parent().ok_or_else(unproven)?;
    let root_id = DirectoryIdentity::open(root).map_err(|_| unproven())?;
    let parent_id = DirectoryIdentity::open(parent).map_err(|_| unproven())?;
    let original = DirectoryIdentity::open(wt).map_err(|_| unproven())?;
    let root = canonicalize_workspace_path(root).map_err(|_| unproven())?;
    let repo = owner(&root, wt)?;
    let repo_id = DirectoryIdentity::open(&repo).map_err(|_| unproven())?;
    let ancestors =
        || root_id.matches(&root) && parent_id.matches(parent) && repo_id.matches(&repo);
    let same = || ancestors() && original.matches(wt);
    let args = ["worktree", "remove", "--force", "--"].map(OsString::from);
    let mut args = args.to_vec();
    args.push(wt.as_os_str().to_owned());
    loop {
        if !same()
            || owner(&root, wt)? != repo
            || !registered(&repo, wt, opts)?
            || !same()
            || owner(&root, wt)? != repo
        {
            return Err(unproven());
        }
        let out = run_git_os_args(&repo, &args, opts)?;
        if out.exit_code != 0
            && !is_transient_git_remove_stderr(&String::from_utf8_lossy(&out.stderr))
        {
            return Err(WorktreeOpError::CommandFailed {
                op: "worktree_remove",
                detail: "目标未移除".into(),
            });
        }
        if !ancestors() {
            return Err(unproven());
        }
        let listed = registered(&repo, wt, opts)?;
        if !listed {
            if !missing(wt)? {
                if !same()
                    || !missing(&wt.join(".git"))?
                    || registered(&repo, wt, opts)?
                    || !same()
                    || !missing(&wt.join(".git"))?
                {
                    return Err(unproven());
                }
                let mut cleanup = budget.cleanup_budget();
                #[cfg(all(test, windows))]
                cleanup.release_on_retry(budget.release_on_retry.take());
                let grant =
                    auriga_platform::fs::TreeCleanup::bind(&parent_id, &original, wt, &mut cleanup)
                        .map_err(|_| unproven())?;
                let report = grant.remove();
                budget.retries_performed += cleanup.retries_performed();
                REMOVE_RETRY_COUNTER.fetch_add(cleanup.retries_performed(), Ordering::Relaxed);
                if report.incomplete != 0 || report.unknown_total {
                    return Err(WorktreeOpError::CommandFailed {
                        op: "worktree_remove",
                        detail: format!(
                            "残留清理未完成（已删除 {}，未完成 {}，失败 {}）",
                            report.deleted, report.incomplete, report.failed
                        ),
                    });
                }
            }
            break;
        }
        if out.exit_code == 0 || !same() || owner(&root, wt)? != repo {
            return Err(unproven());
        }
        retry(budget)?;
    }
    drop(original);
    if !ancestors()
        || !missing(wt)?
        || run_git_args(&repo, &["worktree", "prune", "--dry-run"], opts)?.exit_code != 0
        || registered(&repo, wt, opts)?
        || !ancestors()
        || !missing(wt)?
    {
        return Err(unproven());
    }
    let _ = fs::remove_dir(parent);
    Ok(true)
}
fn retry(budget: &mut RetryBackoffBudget) -> Result<(), WorktreeOpError> {
    let sleep = budget
        .next_sleep_duration()
        .ok_or_else(|| WorktreeOpError::CommandFailed {
            op: "worktree_remove",
            detail: "占用重试预算耗尽".into(),
        })?;
    REMOVE_RETRY_COUNTER.fetch_add(1, Ordering::Relaxed);
    #[cfg(all(test, windows))]
    drop(budget.release_on_retry.take());
    thread::sleep(sleep);
    Ok(())
}

fn is_transient_git_remove_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    #[cfg(windows)]
    if lower
        .lines()
        .any(|line| line.contains("failed to delete") && line.ends_with(": invalid argument"))
    {
        return true;
    }
    let non_transient_markers = [
        "is not a working tree",
        "not a git repository",
        "is locked",
        "locked working tree",
        "main working tree",
        "read-only file system",
        "invalid argument",
        "unknown option",
        "usage:",
    ];
    if non_transient_markers.iter().any(|m| lower.contains(m)) {
        return false;
    }

    let common_transient_markers = [
        "device or resource busy",
        "resource busy",
        "text file busy",
        "directory not empty",
        "being used by another process",
        "sharing violation",
        "lock violation",
    ];
    if common_transient_markers.iter().any(|m| lower.contains(m)) {
        return true;
    }

    #[cfg(windows)]
    {
        let windows_transient_markers = [
            "permission denied",
            "access is denied",
            "access denied",
            "cannot access the file",
            "delete pending",
        ];
        if windows_transient_markers.iter().any(|m| lower.contains(m)) {
            return true;
        }
    }

    false
}

#[cfg(test)]
fn remove_dir_with_budget_using<F>(
    dir: &Path,
    budget: &mut RetryBackoffBudget,
    remover: F,
) -> Result<(), WorktreeOpError>
where
    F: FnMut(&Path) -> io::Result<()>,
{
    remove_dir_with_budget_with_clock(dir, budget, remover, Instant::now, thread::sleep)
}

#[cfg(test)]
fn remove_dir_with_budget_with_clock<F, Now, Sleep>(
    dir: &Path,
    budget: &mut RetryBackoffBudget,
    mut remover: F,
    mut now: Now,
    mut sleep: Sleep,
) -> Result<(), WorktreeOpError>
where
    F: FnMut(&Path) -> io::Result<()>,
    Now: FnMut() -> Instant,
    Sleep: FnMut(Duration),
{
    loop {
        match remover(dir) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) if !is_transient_remove_io_error(&err) => {
                return Err(WorktreeOpError::io("移除受管 Worktree 目录", err));
            }
            Err(err) => {
                let Some(sleep_dur) = budget.next_sleep_duration_at(now()) else {
                    return Err(WorktreeOpError::io("移除受管 Worktree 目录", err));
                };
                REMOVE_RETRY_COUNTER.fetch_add(1, Ordering::Relaxed);
                sleep(sleep_dur);
            }
        }
    }
}

fn canonical_pointer_path(path: &Path) -> io::Result<PathBuf> {
    canonicalize_workspace_path(path).map_err(|err| match err {
        auriga_platform::PlatformError::Io { source, .. } => source,
        _ => io::ErrorKind::InvalidData.into(),
    })
}

fn parse_worktree_gitdir_commondir(canon_wt: &Path) -> io::Result<PathBuf> {
    let dot_git = canon_wt.join(".git");
    let content = read_small_utf8(&dot_git, 16 * 1024)?;

    let gitdir_raw = content
        .trim_end()
        .strip_prefix("gitdir: ")
        .ok_or(io::ErrorKind::InvalidData)?;
    let canon_gitdir = resolve_git_pointer(canon_wt, gitdir_raw)?;
    let back = read_small_utf8(&canon_gitdir.join("gitdir"), 16 * 1024)?;
    if resolve_git_pointer(&canon_gitdir, back.trim_end())? != dot_git {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let common = read_small_utf8(&canon_gitdir.join("commondir"), 4096)?;
    let canon_common = resolve_git_pointer(&canon_gitdir, common.trim_end())?;
    if canon_gitdir.parent() != Some(canon_common.join("worktrees").as_path()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if canon_common.file_name().is_some_and(|n| n == ".git") {
        let parent = canon_common.parent().ok_or(io::ErrorKind::InvalidData)?;
        canonical_pointer_path(parent)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

// Git 相对指针从所在目录起算。逐段检查，避免先折叠 .. 掩盖链接替换。
fn resolve_git_pointer(base: &Path, raw: &str) -> io::Result<PathBuf> {
    let path = resolve_relative_to(base, Path::new(raw));
    if raw.is_empty() || !path.is_absolute() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut normalized = PathBuf::new();
    let mut components = path.components().peekable();
    while let Some(component) = components.next() {
        match component {
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Component::Normal(name) => {
                normalized.push(name);
                let meta = fs::symlink_metadata(&normalized)?;
                if meta.is_symlink() || (components.peek().is_some() && !meta.is_dir()) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            part => normalized.push(part),
        }
    }
    let physical = canonical_pointer_path(&path)?;
    (physical == normalized)
        .then_some(physical)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn read_small_utf8(path: &Path, max_bytes: usize) -> io::Result<String> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buf = Vec::new();
    File::open(path)?
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(io::ErrorKind::InvalidData.into());
    }
    String::from_utf8(buf).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn resolve_relative_to(base: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        target.to_path_buf()
    } else {
        base.join(target)
    }
}

struct GitCommandOutput {
    exit_code: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl GitCommandOutput {
    fn stdout_string(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    fn stdout_trimmed(&self) -> &str {
        std::str::from_utf8(&self.stdout).map_or("", str::trim)
    }
}

fn run_git_args(
    cwd: &Path,
    args: &[&str],
    opts: &GitWorktreeExecOptions,
) -> Result<GitCommandOutput, WorktreeOpError> {
    let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
    run_git_os_args(cwd, &owned, opts)
}

fn run_git_os_args(
    cwd: &Path,
    args: &[OsString],
    opts: &GitWorktreeExecOptions,
) -> Result<GitCommandOutput, WorktreeOpError> {
    let git_exe = resolve_git_executable(&opts.base_env)?;
    let mut spec = ManagedProcessSpec::new(git_exe);
    spec.args = args.to_vec();
    spec.base_env = opts.base_env.clone();
    let output = opts
        .operation
        .run(
            spec,
            cwd,
            opts.timeout,
            MAX_CAPTURED_STREAM_BYTES,
            crate::GitCommandKind::Worktree,
        )
        .map_err(WorktreeOpError::from)?;
    Ok(GitCommandOutput {
        exit_code: output.exit_code,
        stdout: output.stdout,
        stderr: output.stderr.unwrap_or_default(),
    })
}
fn sanitize_git_stderr_with_paths(_: &[u8], _: &[&Path]) -> String {
    "Git 命令未成功完成".into()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    mod confirmation;
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "auriga-wt-plat-{prefix}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn build_fake_git_exe(dir: &Path, rust_src: &str) -> PathBuf {
        let src_path = dir.join("fake_git.rs");
        let exe_path = dir.join(format!("git{}", std::env::consts::EXE_SUFFIX));
        fs::write(&src_path, rust_src).expect("write fake git source");
        let mut spec = ManagedProcessSpec::new(
            std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|d| d.join(format!("rustc{}", std::env::consts::EXE_SUFFIX)))
                .find(|path| path.is_file())
                .unwrap(),
        );
        spec.args = vec![
            "--edition=2021".into(),
            src_path.into_os_string(),
            "-o".into(),
            exe_path.clone().into_os_string(),
        ];
        spec.inherit_parent_env = true;
        let mut compiler = ManagedProcessRegistry::new().spawn(&spec).unwrap();
        assert_eq!(
            compiler.wait_timeout(Duration::from_secs(30)).unwrap(),
            Some(0)
        );
        exe_path
    }

    #[test]
    fn wgit_capture_classification() {
        use auriga_platform::process::{CaptureCause, CaptureError, ReapState};
        for (cause, reap) in [
            (Some(CaptureCause::Spawn), None),
            (None, Some(ReapState::Failed)),
            (Some(CaptureCause::Timeout), Some(ReapState::Failed)),
            (Some(CaptureCause::Cancelled), Some(ReapState::Unconfirmed)),
            (Some(CaptureCause::PipeRead), Some(ReapState::Confirmed)),
        ] {
            let input = CaptureError { cause, reap };
            let error = WorktreeOpError::from(input);
            assert!(matches!(error, WorktreeOpError::Capture(actual) if actual == input));
            assert_eq!(
                error.to_string(),
                "Git Worktree 操作失败（git）：执行失败或输出不完整"
            );
        }
    }

    #[test]
    fn wgit_mapped_reap_failure() {
        use auriga_platform::process::{CaptureError, ReapState};
        let cwd = std::env::current_dir().unwrap();
        let registry = ManagedProcessRegistry::new();
        let expected = CaptureError {
            cause: None,
            reap: Some(ReapState::Failed),
        };
        let (host, observed) = crate::git::recording_host(registry.clone());
        let operation = host.enter().unwrap();
        registry.inject_termination_failure(true);
        let opts = GitWorktreeExecOptions {
            operation,
            ..Default::default()
        };
        let error = run_git_args(&cwd, &["--version"], &opts).err().unwrap();
        registry.inject_termination_failure(false);
        registry.retry_pending(1, Duration::from_secs(3));
        assert!(registry.snapshot().drained());
        assert!(matches!(error, WorktreeOpError::Capture(actual) if actual == expected));
        assert_eq!(
            observed(),
            Some((crate::GitCommandKind::Worktree, expected))
        );
        assert_eq!(observed(), None);
    }

    fn real_git_opts() -> GitWorktreeExecOptions {
        GitWorktreeExecOptions::default()
    }

    fn run_real_git(cwd: &Path, args: &[&str]) {
        let out = run_git_args(cwd, args, &real_git_opts()).expect("run real git");
        assert_eq!(
            out.exit_code,
            0,
            "git {:?} failed: {}",
            args,
            out.stdout_string()
        );
    }

    fn init_real_repo(repo_dir: &Path) {
        fs::create_dir_all(repo_dir).expect("create repo dir");
        run_real_git(repo_dir, &["init", "-b", "main"]);
        run_real_git(repo_dir, &["config", "user.name", "Auriga Test"]);
        run_real_git(repo_dir, &["config", "user.email", "auriga@example.com"]);
        fs::write(repo_dir.join("README.md"), "hello main\n").expect("write readme");
        run_real_git(repo_dir, &["add", "README.md"]);
        run_real_git(repo_dir, &["commit", "-m", "initial commit"]);
    }

    #[test]
    fn clean_env_filters_equals_and_replaces_case_insensitive_path_on_windows() {
        let mut spec = ManagedProcessSpec::new("git");
        spec.inherit_parent_env = true;
        spec.base_env
            .insert("=C:".to_owned(), "D:\\secret".to_owned());
        spec.base_env
            .insert("=ExitCode".to_owned(), "00000000".to_owned());
        spec.base_env.insert("BAD\0KEY".to_owned(), "v".to_owned());
        spec.base_env
            .insert("GOOD".to_owned(), "bad\0val".to_owned());
        spec.base_env
            .insert("AURIGA_LOCAL_IPC_SECRET".to_owned(), "leak".to_owned());
        spec.base_env
            .insert("PATH".to_owned(), "C:\\Isolated\\Bin".to_owned());
        spec.env_overrides
            .insert("=D:".to_owned(), "oops".to_owned());

        let clean = spec.build_clean_env();
        assert!(!clean.keys().any(|k| k.contains('=')));
        assert!(!clean.contains_key("BAD\0KEY"));
        assert!(!clean.contains_key("GOOD"));
        assert!(!clean.contains_key("AURIGA_LOCAL_IPC_SECRET"));
        assert_eq!(
            clean.get("PATH").map(String::as_str),
            Some("C:\\Isolated\\Bin")
        );
        #[cfg(windows)]
        {
            let path_matches: Vec<&String> = clean
                .keys()
                .filter(|k| k.eq_ignore_ascii_case("PATH"))
                .collect();
            assert_eq!(path_matches, vec!["PATH"]);
        }
    }

    #[test]
    fn branch_whitelist_rejects_all_malicious_inputs_and_zero_spawns() {
        let temp = make_temp_dir("whitelist");
        let fake_bin = temp.join("bin");
        fs::create_dir_all(&fake_bin).expect("create fake bin");
        let counter_file = temp.join("spawn_count.txt");
        let repo = temp.join("repo");
        init_real_repo(&repo);
        let managed_root = temp.join("managed");

        let counter_lit = counter_file.to_string_lossy().replace('\\', "\\\\");

        let fake_src = format!(
            r#"
use std::fs::OpenOptions;
use std::io::Write;
fn main() {{
    let mut f = OpenOptions::new().create(true).append(true).open("{counter_lit}").unwrap();
    writeln!(f, "1").unwrap();
}}
"#
        );
        let _exe = build_fake_git_exe(&fake_bin, &fake_src);
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), fake_bin.to_string_lossy().into_owned());

        let long_branch = "a".repeat(256);
        let invalid_cases = vec![
            "",
            long_branch.as_str(),
            "-u",
            "--upload-pack=evil",
            "feat branch",
            "feat\tbranch",
            "feat\nbranch",
            "bad\x00name",
            "bad\x1bname",
            "bad\x7fname",
            "a..b",
            "a/../b",
            "/feat",
            "feat/",
            ".feat",
            "feat.",
            "a//b",
            "a/./b",
            "a/.hidden",
            "feat.lock",
            "feat.lock/sub",
            "feat;rm",
            "feat&calc",
            "feat|cat",
            "feat$HOME",
            "feat(x)",
            "feat<x>",
            "feat'q",
            "feat\"q",
            "feat`id`",
            "feat\\bar",
            "feat!x",
            "feat%x",
            "feat#x",
            "feat~1",
            "feat^1",
            "feat:x",
            "feat?x",
            "feat*x",
            "feat[0]",
            "feat{a}",
            "feat@1",
        ];

        for bad in &invalid_cases {
            assert!(
                validate_git_branch_name(bad).is_err(),
                "expected invalid branch rejected: {bad:?}"
            );
            assert!(
                create_git_worktree(&repo, &managed_root, bad, None, &opts).is_err(),
                "expected create_git_worktree reject: {bad:?}"
            );
        }
        assert!(validate_new_branch_name("HEAD").is_err());
        assert!(create_git_worktree(&repo, &managed_root, "HEAD", None, &opts).is_err());
        assert!(
            !counter_file.exists(),
            "invalid branch must trigger 0 git spawns"
        );

        assert!(validate_new_branch_name("main").is_ok());
        assert!(validate_new_branch_name("feat/issue-304_test.1").is_ok());
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn no_shell_exec_env_injection_overflow_drain_and_timeout_kill_tree() {
        let temp = make_temp_dir("exec");
        let bin_dir = temp.join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        let record_file = temp.join("argv_env.txt");
        let record_lit = record_file.to_string_lossy().replace('\\', "\\\\");

        // 验证绝对路径解析、无 Shell 参数传递、固定环境变量注入与 >1 MiB 输出读空不阻塞。
        let record_src = format!(
            r#"
use std::io::Write;
fn main() {{
    let args: Vec<String> = std::env::args().skip(1).collect();
    let prompt = std::env::var("GIT_TERMINAL_PROMPT").unwrap_or_default();
    let locks = std::env::var("GIT_OPTIONAL_LOCKS").unwrap_or_default();
    let lc = std::env::var("LC_ALL").unwrap_or_default();
    std::fs::write("{record_lit}", format!("args={{args:?}}|prompt={{prompt}}|locks={{locks}}|lc={{lc}}")).unwrap();
    let chunk = vec![b'X'; 65536];
    let mut out = std::io::stdout().lock();
    for _ in 0..32 {{
        out.write_all(&chunk).unwrap();
    }}
}}
"#
        );
        let exe = build_fake_git_exe(&bin_dir, &record_src);
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());
        assert_eq!(resolve_git_executable(&opts.base_env).unwrap(), exe);

        assert!(
            run_git_args(&temp, &["$HOME", "a;b", "c|d"], &opts).is_err(),
            "overflow prefix accepted"
        );
        let recorded = fs::read_to_string(&record_file).expect("read recorded env");
        assert!(recorded.contains(r#"args=["$HOME", "a;b", "c|d"]"#));
        assert!(recorded.contains("prompt=0|locks=0|lc=C"));

        // 构造会派生孙进程并挂起的测试桩，校验超时强杀整树。
        let pids_file = temp.join("pids.txt");
        let pids_lit = pids_file.to_string_lossy().replace('\\', "\\\\");
        let hang_src = format!(
            r#"
use std::fs::OpenOptions;
use std::io::Write;
use std::process::Command;
fn main() {{
    if std::env::var("IS_GRANDCHILD").is_ok() {{
        let mut f = OpenOptions::new().create(true).append(true).open("{pids_lit}").unwrap();
        writeln!(f, "child={{}}", std::process::id()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
        return;
    }}
    let mut f = OpenOptions::new().create(true).append(true).open("{pids_lit}").unwrap();
    writeln!(f, "parent={{}}", std::process::id()).unwrap();
    let self_exe = std::env::current_exe().unwrap();
    let mut child = Command::new(self_exe).env("IS_GRANDCHILD", "1").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(30));
    let _ = child.wait();
}}
"#
        );
        let _hang_exe = build_fake_git_exe(&bin_dir, &hang_src);
        opts.timeout = Duration::from_millis(250);
        let start = std::time::Instant::now();
        let err = run_git_args(&temp, &["status"], &opts)
            .err()
            .expect("expected timeout error");
        assert!(matches!(err, WorktreeOpError::Timeout));
        assert!(start.elapsed() < Duration::from_secs(4));

        let pid_text = fs::read_to_string(&pids_file).unwrap_or_default();
        let reg = ManagedProcessRegistry::new();
        for line in pid_text.lines() {
            if let Some((_, pid_s)) = line.split_once('=')
                && let Ok(pid) = pid_s.trim().parse::<u32>()
            {
                assert!(!reg.is_pid_managed(pid));
                assert_os_pid_dead(pid, &format!("pid {pid} still alive after timeout kill"));
            }
        }

        let _ = fs::remove_dir_all(&temp);
    }

    use auriga_platform::test_support::is_os_pid_alive;
    fn assert_os_pid_dead(pid: u32, msg: &str) {
        let deadline = std::time::Instant::now() + Duration::from_millis(500);
        while is_os_pid_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!is_os_pid_alive(pid), "{msg}");
    }

    const STREAM_PROXY: &str = r#"
 use std::io::{Read,Write};
 fn main(){
 assert_eq!(std::env::var("GIT_TERMINAL_PROMPT").unwrap(),"0");
 assert_eq!(std::env::var("GIT_OPTIONAL_LOCKS").unwrap(),"0");
 assert!(std::env::var_os("AURIGA_OWNER_CHANNEL").is_none());
 assert_eq!(std::io::stdin().read(&mut [0]).unwrap(),0);
 let exe=std::env::current_exe().unwrap();
 std::fs::write(exe.parent().unwrap().join("invoked"),"ok").unwrap();
 let n:usize=std::env::var("SIZE").unwrap().parse().unwrap();
 let bytes=vec![b'x';n];
 if std::env::args().any(|s|s=="rev-parse"){println!("{}\n",std::env::current_dir().unwrap().display());return}
 if std::env::args().any(|s|s=="status"){
 if std::env::var_os("BAD_STATUS").is_some(){print!(" M ordinary\0?? ../invalid\0");return}
 print!(" M ordinary\0");return}
 if std::env::args().any(|s|s=="diff"){std::process::exit(1)}
 let task=std::thread::spawn(move||std::io::stderr().write_all(&vec![b'e';n]).unwrap());
 std::io::stdout().write_all(&bytes).unwrap();task.join().unwrap();
 }
 "#;

    #[test]
    fn wgit_per_host_search_and_dual_stream_limits() {
        let tmp = make_temp_dir("two hosts");
        let a = tmp.join("first git");
        let b = tmp.join("second git");
        for dir in [&a, &b] {
            fs::create_dir_all(dir).unwrap();
        }
        let exe = build_fake_git_exe(&a, STREAM_PROXY);
        fs::copy(&exe, b.join(exe.file_name().unwrap())).unwrap();
        for (selected, other) in [(&a, &b), (&b, &a)] {
            let host = crate::GitHost::new(ManagedProcessRegistry::new());
            let mut opts = real_git_opts();
            opts.operation = host.enter().unwrap();
            opts.base_env.insert(
                "PATH".into(),
                std::env::join_paths([selected, other])
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            );
            opts.base_env
                .insert("AURIGA_OWNER_CHANNEL".into(), "sentinel".into());
            opts.base_env
                .insert("SIZE".into(), MAX_CAPTURED_STREAM_BYTES.to_string());
            let out = run_git_args(&tmp, &["streams"], &opts).unwrap();
            assert_eq!(out.stdout.len(), MAX_CAPTURED_STREAM_BYTES);
            assert_eq!(out.stderr.len(), MAX_CAPTURED_STREAM_BYTES);
            fs::remove_file(selected.join("invoked")).unwrap();
            let files = crate::files::WorkspaceFiles::for_operation(host.enter().unwrap())
                .with_environment(opts.base_env.clone());
            let listing = files
                .list_files(&tmp.to_string_lossy(), None, true, 1)
                .unwrap();
            assert!(listing.changes_available);
            assert_eq!(listing.changed.len(), 1);
            assert_eq!(listing.changed[0].additions, None);
            fs::write(tmp.join("ordinary"), "safe").unwrap();
            let mut invalid = opts.base_env.clone();
            invalid.insert("BAD_STATUS".into(), "yes".into());
            for changed_only in [true, false] {
                let bad = crate::files::WorkspaceFiles::for_operation(host.enter().unwrap())
                    .with_environment(invalid.clone())
                    .list_files(&tmp.to_string_lossy(), None, changed_only, 10)
                    .unwrap();
                assert!(!bad.changes_available && bad.changed.is_empty());
                assert_eq!(bad.unchanged.iter().any(|p| p == "ordinary"), !changed_only);
            }
            assert!(!other.join("invoked").exists());
            fs::remove_file(selected.join("invoked")).unwrap();
            let queued = host.enter().unwrap();
            host.close();
            assert!(host.enter().is_none());
            assert!(run_git_args(&tmp, &["streams"], &opts).is_err());
            assert!(!selected.join("invoked").exists());
            drop(queued);
            drop(opts);
            drop(files);
            host.wait_idle();
        }
        for limit in [512 * 1024, crate::files::MAX_GIT_OUTPUT_BYTES] {
            let host = crate::GitHost::new(ManagedProcessRegistry::new());
            let cancelled = host.enter().unwrap();
            cancelled.cancel();
            let live = host.enter().unwrap();
            for n in [limit, limit + 1] {
                let mut spec = ManagedProcessSpec::new(&exe);
                spec.base_env.insert("SIZE".into(), n.to_string());
                assert!(matches!(
                    cancelled.run(
                        spec.clone(),
                        &tmp,
                        Duration::from_secs(5),
                        limit,
                        crate::GitCommandKind::Files
                    ),
                    Err(auriga_platform::process::CaptureError {
                        cause: Some(auriga_platform::process::CaptureCause::Cancelled),
                        reap: None
                    })
                ));
                let result = live.run(
                    spec,
                    &tmp,
                    Duration::from_secs(5),
                    limit,
                    crate::GitCommandKind::Files,
                );
                if n == limit {
                    assert_eq!(result.unwrap().stdout.len(), limit);
                } else {
                    assert!(matches!(
                        result,
                        Err(auriga_platform::process::CaptureError {
                            cause: Some(auriga_platform::process::CaptureCause::Overflow),
                            reap: Some(auriga_platform::process::ReapState::Confirmed)
                        })
                    ));
                }
            }
        }
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn wgit_unavailable_is_not_clean() {
        let temp = make_temp_dir("unavailable");
        let files = crate::files::WorkspaceFiles::new(ManagedProcessRegistry::new()).with_git(
            Some(temp.join("absent")),
            Vec::new(),
            Duration::from_secs(1),
        );
        fs::write(temp.join("ordinary"), "safe").unwrap();
        let full = files
            .list_files(&temp.to_string_lossy(), None, false, 2)
            .unwrap();
        let changes = files
            .list_files(&temp.to_string_lossy(), None, true, 2)
            .unwrap();
        fs::remove_dir_all(temp).unwrap();
        assert_eq!(full.unchanged, ["ordinary"]);
        assert!(changes.unchanged.is_empty());
        assert!(!full.changes_available && !changes.changes_available);
    }
    #[test]
    fn wgit_unproven_and_missing() {
        let temp = make_temp_dir("unproven");
        let wt = temp.join("repo/tree");
        fs::create_dir_all(&wt).unwrap();
        fs::write(wt.join("sentinel"), "safe").unwrap();
        let opts = real_git_opts();
        let rejected = remove_git_worktree(&temp, &wt, &opts).is_err();
        let preserved = wt.join("sentinel").exists();
        let missing = remove_git_worktree(&temp, &temp.join("repo/missing"), &opts).is_err();
        fs::remove_dir_all(temp).unwrap();
        assert!(
            rejected && preserved && missing,
            "rejected={rejected} preserved={preserved} missing_rejected={missing}"
        );
    }

    const DETACH_PROXY: &str = r#"
use std::{env,fs,path::PathBuf,process::{Command,exit}};
fn main(){
 let args:Vec<_>=env::args().skip(1).collect();
 let mode=env::var("MODE").unwrap();
 let wt=PathBuf::from(env::var_os("TARGET").unwrap());
 let pointer=wt.join(".git");
 let removed=std::path::Path::new("removed");
 if args[1]=="remove" {
    assert!(!removed.exists());
    fs::write(removed,"yes").unwrap();
    let text=fs::read_to_string(&pointer).unwrap();
    let admin=PathBuf::from(text.trim().strip_prefix("gitdir: ").unwrap());
    if mode!="pointer" && mode!="retry" {fs::rename(admin,"saved-admin").unwrap();}
    if mode!="registration" && mode!="retry" {fs::remove_file(pointer).unwrap();}
    if mode=="retry" {

        eprintln!("Device or resource busy");exit(1)
    }
    return
 }
 if args[1]=="prune" {assert_eq!(args[2],"--dry-run");fs::write("pruned","yes").unwrap();
    if mode=="recreated" {fs::create_dir(&wt).unwrap();fs::write(wt.join("replacement"),"safe").unwrap();}
 }
 if args[1]=="list" && mode.starts_with("initial-") {
    fs::write("queried","yes").unwrap();
    match mode.as_str() {
        "initial-failure"=>exit(2),
        "initial-overflow"=>print!("{}","x".repeat(1024*1024+1)),
        _=>print!("worktree partial\0"),
    }
    return
 }
 if args[1]=="list" && removed.exists() {
   if mode=="failure"{exit(2)}
   if mode=="overflow"{print!("{}","x".repeat(1024*1024+1));return}
   if mode=="partial"{print!("worktree invalid\0");return}
   if !std::path::Path::new("listed").exists(){fs::write("listed","1").unwrap();}
   else if matches!(mode.as_str(),"target"|"ancestor"|"link"|"retry"){
      let dest=if mode=="ancestor"{wt.parent().unwrap()}else{wt.as_path()};
      if mode=="ancestor" {fs::rename(&wt,"parked").unwrap();}
      fs::rename(dest,"saved").unwrap();
      if mode=="ancestor" {
         fs::create_dir(dest).unwrap();
         fs::rename("parked",&wt).unwrap();
      }
      if mode=="link" {
        #[cfg(unix)] std::os::unix::fs::symlink(env::current_dir().unwrap().join("outside"),dest).unwrap();
        #[cfg(windows)] fs::rename("junction",dest).unwrap();
      } else {fs::create_dir_all(&wt).unwrap();}
      fs::write(wt.join("replacement"),"safe").unwrap();
   }
 }
 exit(Command::new(env::var_os("REAL_GIT").unwrap()).args(args).status().unwrap().code().unwrap());
}"#;

    fn assert_initial_listing_failures(
        root: &Path,
        wt: &Path,
        repo: &Path,
        opts: &mut GitWorktreeExecOptions,
    ) {
        for initial in ["initial-failure", "initial-overflow", "initial-partial"] {
            opts.base_env.insert("MODE".into(), initial.into());
            assert!(remove_git_worktree(root, wt, opts).is_err());
            fs::remove_file(repo.join("queried")).unwrap();
            assert!(!repo.join("removed").exists() && !repo.join("pruned").exists());
            assert_eq!(fs::read(wt.join("sentinel")).unwrap(), b"safe");
        }
    }

    #[test]
    fn wgit_detached_residual_requires_original_and_complete_listing() {
        let temp = make_temp_dir("detached");
        let bin = temp.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let real = real_git_opts();
        let git = resolve_git_executable(&real.base_env).unwrap();
        build_fake_git_exe(&bin, DETACH_PROXY);
        for mode in [
            "ok",
            "recreated",
            "pointer",
            "registration",
            "failure",
            "overflow",
            "partial",
            "target",
            "ancestor",
            "retry",
            "link",
        ] {
            let repo = temp.join(mode);
            init_real_repo(&repo);
            let root = temp.join(format!("root-{mode}"));
            let wt = create_git_worktree(&repo, &root, "target", None, &real)
                .unwrap()
                .canonical_worktree_path;
            let other = create_git_worktree(&repo, &root, "other", None, &real)
                .unwrap()
                .canonical_worktree_path;
            fs::create_dir(repo.join("outside")).unwrap();
            #[cfg(windows)]
            if mode == "link" {
                assert!(
                    std::process::Command::new("cmd")
                        .current_dir(&repo)
                        .args(["/D", "/C", "mklink", "/J", "junction", "outside"])
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
            }
            fs::write(other.join("sibling"), "safe").unwrap();
            fs::write(wt.join("sentinel"), "safe").unwrap();
            let mut opts = real_git_opts();
            for (name, value) in [
                ("PATH", bin.as_path()),
                ("REAL_GIT", &git),
                ("TARGET", &wt),
                ("MODE", Path::new(mode)),
            ] {
                opts.base_env
                    .insert(name.into(), value.to_string_lossy().into_owned());
            }
            if mode == "ok" {
                assert_initial_listing_failures(&root, &wt, &repo, &mut opts);
                opts.base_env.insert("MODE".into(), mode.into());
            }
            let result = remove_git_worktree(&root, &wt, &opts);
            assert!(repo.join("removed").exists(), "{mode}");
            assert_eq!(
                repo.join("pruned").exists(),
                matches!(mode, "ok" | "recreated"),
                "{mode}"
            );
            let old = repo.join("saved");
            let original = match mode {
                "target" | "retry" | "link" => old.clone(),
                _ => wt.clone(),
            };
            if mode == "ok" {
                assert!(result.unwrap());
                assert!(!wt.exists());
            } else if mode == "recreated" {
                assert!(result.is_err());
                assert_eq!(fs::read(wt.join("replacement")).unwrap(), b"safe");
            } else {
                assert!(result.is_err(), "{mode}");
                assert_eq!(fs::read(original.join("sentinel")).unwrap(), b"safe");
                if matches!(mode, "ancestor" | "target" | "retry" | "link") {
                    assert_eq!(fs::read(wt.join("replacement")).unwrap(), b"safe");
                }
            }
            if mode == "link" {
                assert_eq!(fs::read(repo.join("outside/replacement")).unwrap(), b"safe");
            }
            let sibling = if mode == "ancestor" {
                old.join(other.file_name().unwrap())
            } else {
                other
            };
            assert_eq!(fs::read(sibling.join("sibling")).unwrap(), b"safe");
            assert!(
                list_git_worktrees(&repo, &real)
                    .unwrap()
                    .iter()
                    .any(|row| row.branch.as_deref() == Some("other"))
            );
        }
        fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn wgit_add_race_replace_and_prune() {
        let temp = make_temp_dir("race");
        let repo = temp.join("repo");
        init_real_repo(&repo);
        let root = temp.join("worktrees");
        let bin = temp.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let mut opts = real_git_opts();
        let real = resolve_git_executable(&opts.base_env).unwrap();
        build_fake_git_exe(
            &bin,
            r#"fn main(){
let args:Vec<_>=std::env::args().skip(1).collect();
if args.starts_with(&["worktree".into(),"add".into()]){
let p=std::path::Path::new(&args[5]);std::fs::create_dir_all(p).unwrap();std::fs::write(p.join("sentinel"),"safe").unwrap();std::process::exit(1);
}
if args.starts_with(&["worktree".into(),"remove".into()]){
let p=std::path::Path::new(&args[4]);std::fs::rename(p,p.with_extension("moved")).unwrap();std::fs::create_dir(p).unwrap();std::fs::write(p.join("sentinel"),"safe").unwrap();return;
}
std::process::exit(std::process::Command::new(std::env::var_os("REAL_GIT").unwrap()).args(args).status().unwrap().code().unwrap());
}"#,
        );
        opts.base_env
            .insert("REAL_GIT".into(), real.to_string_lossy().into_owned());
        opts.base_env
            .insert("PATH".into(), bin.to_string_lossy().into_owned());
        assert!(matches!(
            create_git_worktree(&repo, &root, "race", None, &opts),
            Err(WorktreeOpError::CreationUnconfirmed)
        ));
        let add_safe = compute_managed_worktree_path(&root, &repo, "race")
            .unwrap()
            .0
            .join("sentinel")
            .exists();
        let real = real_git_opts();
        let replaced = create_git_worktree(&repo, &root, "replace", None, &real)
            .unwrap()
            .canonical_worktree_path;
        let replace_safe = remove_git_worktree(&root, &replaced, &opts).is_err()
            && replaced.join("sentinel").exists();
        let target = create_git_worktree(&repo, &root, "target", None, &real)
            .unwrap()
            .canonical_worktree_path;
        let pointer = target.join(".git");
        let admin = PathBuf::from(
            fs::read_to_string(&pointer)
                .unwrap()
                .trim()
                .strip_prefix("gitdir: ")
                .unwrap(),
        );
        fs::write(target.join("sentinel"), "safe").unwrap();
        for record in [pointer, admin.join("gitdir"), admin.join("commondir")] {
            let saved = fs::read(&record).unwrap();
            fs::write(&record, "invalid").unwrap();
            assert!(remove_git_worktree(&root, &target, &real).is_err());
            assert!(target.join("sentinel").exists());
            fs::write(record, saved).unwrap();
        }
        let other = create_git_worktree(&repo, &root, "other", None, &real)
            .unwrap()
            .canonical_worktree_path;
        fs::rename(&other, temp.join("moved")).unwrap();
        let preview = run_git_args(
            &repo,
            &["worktree", "prune", "--dry-run", "--verbose"],
            &real,
        )
        .unwrap();
        assert!(
            preview.exit_code == 0 && (!preview.stdout.is_empty() || !preview.stderr.is_empty())
        );
        assert!(remove_git_worktree(&root, &target, &real).unwrap());
        let preserved = list_git_worktrees(&repo, &real)
            .unwrap()
            .iter()
            .any(|item| item.branch.as_deref() == Some("other"));
        fs::remove_dir_all(temp).unwrap();
        assert!(
            add_safe && replace_safe && preserved,
            "add_safe={add_safe} replace_safe={replace_safe} unrelated_registration={preserved}"
        );
    }
    #[test]
    fn repo_probe_create_conflict_boundary_and_remove_lifecycle() {
        let temp = make_temp_dir("lifecycle");
        let non_git = temp.join("non_git");
        fs::create_dir_all(&non_git).expect("create non_git");
        let opts = real_git_opts();

        assert_eq!(probe_git_repo(&non_git, &opts).unwrap(), None);

        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let sub_dir = repo_root.join("nested");
        fs::create_dir_all(&sub_dir).expect("create sub dir");

        let probe = probe_git_repo(&sub_dir, &opts)
            .expect("probe repo")
            .expect("must detect git repo");
        assert_eq!(
            probe.main_repo_root,
            canonicalize_workspace_path(&repo_root).unwrap()
        );
        assert_eq!(probe.current_branch.as_deref(), Some("main"));
        assert!(probe.local_branches.contains(&"main".to_owned()));

        let managed_root = temp.join("data").join("worktrees");
        let created = create_git_worktree(
            &repo_root,
            &managed_root,
            "feat/wt-alpha",
            Some("main"),
            &opts,
        )
        .expect("create managed worktree");
        assert!(created.canonical_worktree_path.exists());
        assert!(created.display_path.starts_with("worktrees/"));
        assert!(created.canonical_worktree_path.join("README.md").exists());

        // 验证独立写隔离且分支冲突、基准不存在均明确报错。
        fs::write(
            created.canonical_worktree_path.join("wt_only.txt"),
            "isolated\n",
        )
        .expect("write wt file");
        assert!(!repo_root.join("wt_only.txt").exists());

        assert!(matches!(
            create_git_worktree(&repo_root, &managed_root, "feat/wt-alpha", None, &opts),
            Err(WorktreeOpError::BranchConflict(_))
        ));
        assert!(matches!(
            create_git_worktree(
                &repo_root,
                &managed_root,
                "feat/wt-bad-base",
                Some("missing-base"),
                &opts
            ),
            Err(WorktreeOpError::BaseRefNotFound)
        ));

        // 越界防误删：managed_root 自身、单级 repo_hash 父目录、主仓库根、非受管目录与 .. 均被拦截。
        let repo_parent = created.canonical_worktree_path.parent().unwrap();
        for forbidden in [
            managed_root.as_path(),
            repo_parent,
            repo_root.as_path(),
            non_git.as_path(),
            &managed_root.join("a/../b"),
        ] {
            assert!(
                remove_git_worktree(&managed_root, forbidden, &opts).is_err(),
                "expected forbidden remove rejected: {}",
                forbidden.display()
            );
        }
        assert!(repo_root.join("README.md").exists());
        assert!(non_git.exists());

        // 写入未跟踪文件与子目录后执行合法受管清理。
        let extra_dir = created.canonical_worktree_path.join("untracked_sub");
        fs::create_dir_all(&extra_dir).expect("create untracked dir");
        fs::write(extra_dir.join("dirty.txt"), "dirty").expect("write dirty");
        assert!(
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts).unwrap()
        );
        assert!(!created.canonical_worktree_path.exists());

        assert!(
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts).is_err()
        );
        let stale_two_level = managed_root
            .join("deadbeef01234567")
            .join("stale-wt-12345678");
        fs::create_dir_all(&stale_two_level).expect("create stale two level dir");
        fs::write(stale_two_level.join("orphan.txt"), "x").expect("write orphan");
        assert!(remove_git_worktree(&managed_root, &stale_two_level, &opts).is_err());
        assert!(stale_two_level.join("orphan.txt").exists());

        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn remove_retries_on_transient_handle_lock_and_cleans_up() {
        let temp = make_temp_dir("retry-lock");
        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let managed_root = temp.join("worktrees");
        let opts = real_git_opts();
        let created = create_git_worktree(&repo_root, &managed_root, "feat/retry", None, &opts)
            .expect("create retry worktree");

        #[cfg(windows)]
        {
            use auriga_platform::test_support::create_exclusive_file;
            let lock_target = created.canonical_worktree_path.join("held_exclusive.txt");
            // 使用 share_mode(0) 独占打开文件，保证 remove_git_worktree 首次尝试必定遭遇占锁失败。
            let held_file = create_exclusive_file(&lock_target).expect("open exclusive lock file");
            let mut budget = RetryBackoffBudget::new(WorktreeRemoveRetryPolicy::default());
            budget.release_on_retry = Some(held_file);
            remove_verified(
                &managed_root,
                &created.canonical_worktree_path,
                &opts,
                &mut budget,
            )
            .unwrap();
            assert!(budget.retries_performed() >= 1);
            assert!(budget.release_on_retry.is_none());
            assert!(!created.canonical_worktree_path.exists());
            assert!(
                created
                    .canonical_worktree_path
                    .parent()
                    .is_some_and(|p| !p.exists()),
                "空的仓库隔离父目录也必须清理干净"
            );
            assert!(
                list_git_worktrees(&repo_root, &opts)
                    .unwrap()
                    .iter()
                    .all(|w| w.path != created.canonical_worktree_path),
                "worktree 元数据必须彻底 prune"
            );
        }
        #[cfg(not(windows))]
        {
            assert!(
                remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts)
                    .unwrap()
            );
            assert!(!created.canonical_worktree_path.exists());
        }
        let _ = fs::remove_dir_all(&temp);
    }

    /// 确定性测试虚拟时钟：记录退避睡眠时长并推进虚拟时间，避免单测受宿主机调度抖动影响。
    struct FakeClock {
        base: Instant,
        elapsed: Duration,
        sleeps: Vec<Duration>,
    }

    impl FakeClock {
        fn new() -> Self {
            Self {
                base: Instant::now(),
                elapsed: Duration::ZERO,
                sleeps: Vec::new(),
            }
        }

        fn now(&self) -> Instant {
            self.base + self.elapsed
        }

        fn sleep(&mut self, duration: Duration) {
            self.sleeps.push(duration);
            self.elapsed += duration;
        }
    }

    #[test]
    fn remove_dir_retries_on_transient_errors_with_exponential_backoff_and_succeeds() {
        let temp = make_temp_dir("exp-backoff-ok");
        let wt_dir = temp.join("worktrees").join("repo1234").join("wt-abc");
        fs::create_dir_all(&wt_dir).expect("create wt_dir");
        fs::write(wt_dir.join("file.txt"), "busy").expect("write file");

        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(20),
            max_delay: Duration::from_millis(80),
            max_total_wait: Duration::from_secs(2),
        };
        let mut budget = RetryBackoffBudget::new(policy);
        let mut calls = 0_usize;
        let clock = std::cell::RefCell::new(FakeClock::new());
        let res = remove_dir_with_budget_with_clock(
            &wt_dir,
            &mut budget,
            |path| {
                calls += 1;
                match calls {
                    1 => Err(io::Error::new(
                        io::ErrorKind::DirectoryNotEmpty,
                        "transient dir not empty",
                    )),
                    2 => {
                        #[cfg(windows)]
                        {
                            Err(io::Error::from_raw_os_error(32))
                        }
                        #[cfg(not(windows))]
                        {
                            Err(io::Error::from(io::ErrorKind::ResourceBusy))
                        }
                    }
                    3 => {
                        #[cfg(windows)]
                        {
                            Err(io::Error::from_raw_os_error(5))
                        }
                        #[cfg(not(windows))]
                        {
                            Err(io::Error::from(io::ErrorKind::DirectoryNotEmpty))
                        }
                    }
                    _ => fs::remove_dir_all(path),
                }
            },
            || clock.borrow().now(),
            |dur| clock.borrow_mut().sleep(dur),
        );
        let clock = clock.into_inner();

        assert!(res.is_ok(), "预期第 4 次成功删除：{res:?}");
        assert_eq!(calls, 4);
        assert_eq!(budget.retries_performed(), 3);
        assert!(!wt_dir.exists());
        assert_eq!(
            clock.sleeps,
            vec![
                Duration::from_millis(20),
                Duration::from_millis(40),
                Duration::from_millis(80),
            ]
        );
        assert_eq!(clock.elapsed, Duration::from_millis(140));
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn git_worktree_remove_retries_transient_git_errors_and_prunes() {
        let temp = make_temp_dir("git-retry-ok");
        let bin_dir = temp.join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let managed_root = temp.join("worktrees");
        let created = create_git_worktree(
            &repo_root,
            &managed_root,
            "feat/git-retry",
            None,
            &real_git_opts(),
        )
        .expect("create git worktree");

        let state_file = temp.join("attempts.txt");
        let prune_file = temp.join("pruned.txt");
        let state_lit = state_file.to_string_lossy().replace('\\', "\\\\");
        let prune_lit = prune_file.to_string_lossy().replace('\\', "\\\\");
        let wt_lit = created
            .canonical_worktree_path
            .to_string_lossy()
            .replace('\\', "\\\\");

        let real_git = resolve_git_executable(&BTreeMap::new()).unwrap();
        let fake_src = format!(
            r#"
use std::fs;
use std::io::Write;
fn main() {{
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("list")
    {{
        std::process::exit(std::process::Command::new({real_git:?}).args(args).status().unwrap().code().unwrap());
    }}
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("prune")
    {{
        assert_eq!(args[2],"--dry-run");fs::write("{prune_lit}", "pruned").unwrap();
        return;
    }}
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("remove")
    {{
        let prev = fs::read_to_string("{state_lit}").unwrap_or_default();
        let count = prev.lines().count() + 1;
        let mut f = fs::OpenOptions::new().create(true).append(true).open("{state_lit}").unwrap();
        writeln!(f, "attempt={{count}}").unwrap();
        if count <= 2 {{
            eprintln!("error: failed to delete '{wt_lit}': Device or resource busy");
            std::process::exit(1);
        }}
        std::process::exit(std::process::Command::new({real_git:?}).args(args).status().unwrap().code().unwrap());
    }}
    std::process::exit(1);
}}
"#
        );
        let _fake = build_fake_git_exe(&bin_dir, &fake_src);
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());

        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(20),
            max_delay: Duration::from_millis(60),
            max_total_wait: Duration::from_secs(2),
        };
        let (res, retries) = remove_git_worktree_inner(
            &managed_root,
            &created.canonical_worktree_path,
            &opts,
            policy,
        );
        assert!(res.unwrap());
        assert_eq!(retries, 2);
        assert!(!created.canonical_worktree_path.exists());
        assert!(prune_file.exists(), "重试成功后必须执行 git worktree prune");
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn remove_dir_permanent_transient_lock_fails_within_budget() {
        let temp = make_temp_dir("budget-exhaust-io");
        let wt_dir = temp.join("worktrees").join("repo").join("wt");
        fs::create_dir_all(&wt_dir).expect("create wt");

        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(15),
            max_delay: Duration::from_millis(40),
            max_total_wait: Duration::from_millis(120),
        };
        let mut budget = RetryBackoffBudget::new(policy);
        let clock = std::cell::RefCell::new(FakeClock::new());
        let res = remove_dir_with_budget_with_clock(
            &wt_dir,
            &mut budget,
            |_| {
                Err(io::Error::new(
                    io::ErrorKind::DirectoryNotEmpty,
                    "permanent busy simulation",
                ))
            },
            || clock.borrow().now(),
            |dur| clock.borrow_mut().sleep(dur),
        );
        let clock = clock.into_inner();

        assert!(matches!(res, Err(WorktreeOpError::Io { .. })));
        assert_eq!(
            clock.sleeps,
            vec![
                Duration::from_millis(15),
                Duration::from_millis(30),
                Duration::from_millis(40),
                Duration::from_millis(35),
            ]
        );
        assert_eq!(budget.retries_performed(), 4);
        assert_eq!(clock.elapsed, Duration::from_millis(120));
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn git_worktree_remove_exhausts_budget_deterministically_and_redacts_paths() {
        let temp = make_temp_dir("budget-exhaust-git");
        let bin_dir = temp.join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let managed_root = temp.join("worktrees");
        let created = create_git_worktree(
            &repo_root,
            &managed_root,
            "feat/git-exhaust",
            None,
            &real_git_opts(),
        )
        .expect("create git worktree");

        let wt_lit = created
            .canonical_worktree_path
            .to_string_lossy()
            .replace('\\', "\\\\");
        let real_git = resolve_git_executable(&BTreeMap::new()).unwrap();
        let fake_src = format!(
            r#"
fn main() {{
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("list")
    {{
        std::process::exit(std::process::Command::new({real_git:?}).args(args).status().unwrap().code().unwrap());
    }}
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("remove")
    {{
        eprintln!("error: failed to unlink '{wt_lit}/held.bin': Device or resource busy");
        std::process::exit(1);
    }}
    std::process::exit(1);
}}
"#
        );
        let _fake = build_fake_git_exe(&bin_dir, &fake_src);
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());

        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(20),
            max_delay: Duration::from_millis(60),
            max_total_wait: Duration::from_millis(800),
        };
        let start = Instant::now();
        let (res, retries) = remove_git_worktree_inner(
            &managed_root,
            &created.canonical_worktree_path,
            &opts,
            policy,
        );
        let elapsed = start.elapsed();

        let err = res.expect_err("永久瞬态占用超总预算必须失败");
        // 多轮指数退避与尾段预算截断已由虚拟时钟单测精确覆盖，此处聚焦真实子进程链路的超预算终止与错误路径脱敏。
        assert!(retries >= 1, "预期至少重试 1 次，实际={retries}");
        assert!(
            elapsed < Duration::from_secs(4),
            "超预算失败耗时过长：{elapsed:?}"
        );
        let err_text = err.to_string();
        assert!(
            matches!(err, WorktreeOpError::CommandFailed { .. }),
            "unexpected error variant: {err_text}"
        );
        let wt_str = created.canonical_worktree_path.to_string_lossy();
        let temp_str = temp.to_string_lossy();
        assert!(
            !err_text.contains(wt_str.as_ref()) && !err_text.contains(temp_str.as_ref()),
            "错误摘要绝不能泄露物理绝对路径：{err_text}"
        );
        assert!(
            err_text.contains("预算耗尽"),
            "脱敏占位符应存在且保留诊断原因：{err_text}"
        );

        let _ = fs::remove_dir_all(&temp);
    }

    #[cfg(windows)]
    #[test]
    fn windows_real_handle_permanent_lock_exhausts_budget_and_preserves_unproven_residue() {
        use auriga_platform::test_support::create_exclusive_file;

        let temp = make_temp_dir("win-perm-lock");
        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let managed_root = temp.join("worktrees");
        let real_opts = real_git_opts();
        let created = create_git_worktree(
            &repo_root,
            &managed_root,
            "feat/win-perm-lock",
            None,
            &real_opts,
        )
        .expect("create win perm lock worktree");

        let lock_file_path = created.canonical_worktree_path.join("perm_lock.txt");
        let held = create_exclusive_file(&lock_file_path).expect("open perm lock");
        let short_policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(25),
            max_delay: Duration::from_millis(60),
            max_total_wait: Duration::from_millis(350),
        };
        let win_start = Instant::now();
        let (win_res, win_retries) = remove_git_worktree_inner(
            &managed_root,
            &created.canonical_worktree_path,
            &real_opts,
            short_policy,
        );
        let win_err = win_res.expect_err("真实永久持锁超预算必须返回错误");
        assert!(win_retries >= 1, "真实 Windows 持锁应触发至少 1 次重试");
        assert!(win_start.elapsed() < Duration::from_secs(2));
        let win_err_text = win_err.to_string();
        let temp_str = temp.to_string_lossy();
        assert!(!win_err_text.contains(temp_str.as_ref()), "{win_err_text}");

        drop(held);
        let retry =
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &real_opts);
        assert!(retry.is_err());
        assert!(lock_file_path.exists(), "跨次调用不得沿用解绑证明");
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn remove_non_transient_errors_fail_fast_with_zero_retries() {
        let temp = make_temp_dir("non-transient-zero-retry");
        let repo_root = temp.join("repo");
        init_real_repo(&repo_root);
        let managed_root = temp.join("worktrees");
        let opts = real_git_opts();

        let created = create_git_worktree(&repo_root, &managed_root, "feat/locked-wt", None, &opts)
            .expect("create locked worktree");
        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(50),
            max_delay: Duration::from_millis(200),
            max_total_wait: Duration::from_secs(2),
        };

        // 1. 越界路径 / .. / 单级父目录 / 主仓库目录：零重试立即失败。
        let parent_dir = created
            .canonical_worktree_path
            .parent()
            .unwrap()
            .to_path_buf();
        for forbidden in [
            managed_root.as_path(),
            parent_dir.as_path(),
            repo_root.as_path(),
            &managed_root.join("a/../b"),
        ] {
            let (res, retries) = remove_git_worktree_inner(&managed_root, forbidden, &opts, policy);
            assert!(res.is_err(), "越界路径必须被拒：{forbidden:?}");
            assert_eq!(retries, 0, "越界路径严禁重试：{forbidden:?}");
        }

        // 2. 伪造带 .git 文件但未登记在主仓库工作树列表的受管目录：零重试立即失败。
        let unregistered = managed_root
            .join("deadbeef00001111")
            .join("unregistered-wt");
        fs::create_dir_all(&unregistered).expect("create unregistered");
        let dot_git_content = fs::read_to_string(created.canonical_worktree_path.join(".git"))
            .expect("read created .git");
        fs::write(unregistered.join(".git"), dot_git_content).expect("write fake .git");
        let (unreg_res, unreg_retries) =
            remove_git_worktree_inner(&managed_root, &unregistered, &opts, policy);
        assert!(matches!(unreg_res, Err(WorktreeOpError::InvalidPath(_))));
        assert_eq!(unreg_retries, 0, "未登记工作树严禁重试");

        // 3. `git worktree lock` 显式锁定的工作树：非瞬态错误，零重试立即失败。
        run_real_git(
            &repo_root,
            &[
                "worktree",
                "lock",
                "--reason",
                "pinned",
                &created.canonical_worktree_path.to_string_lossy(),
            ],
        );
        let (locked_res, locked_retries) = remove_git_worktree_inner(
            &managed_root,
            &created.canonical_worktree_path,
            &opts,
            policy,
        );
        assert!(matches!(
            locked_res,
            Err(WorktreeOpError::CommandFailed { .. })
        ));
        assert_eq!(
            locked_retries, 0,
            "locked working tree 属于非瞬态错误，严禁重试"
        );

        // 解锁后应能正常删除。
        run_real_git(
            &repo_root,
            &[
                "worktree",
                "unlock",
                &created.canonical_worktree_path.to_string_lossy(),
            ],
        );
        assert!(
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts).unwrap()
        );
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn transient_error_classification_matrix_and_zero_retry_io() {
        let temp = make_temp_dir("err-matrix-zero-retry");
        let policy = WorktreeRemoveRetryPolicy {
            initial_delay: Duration::from_millis(50),
            max_delay: Duration::from_millis(200),
            max_total_wait: Duration::from_secs(2),
        };

        // 1. `remove_dir_with_budget_using` 对非瞬态 io::Error 严格执行 1 次调用 + 0 次重试。
        let non_transient_dir = temp.join("non_transient_dir");
        fs::create_dir_all(&non_transient_dir).expect("create non_transient_dir");
        let mut budget = RetryBackoffBudget::new(policy);
        let mut attempts = 0_usize;
        let io_err = remove_dir_with_budget_using(&non_transient_dir, &mut budget, |_| {
            attempts += 1;
            #[cfg(windows)]
            {
                Err(io::Error::from_raw_os_error(123)) // ERROR_INVALID_NAME
            }
            #[cfg(not(windows))]
            {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            }
        });
        assert!(matches!(io_err, Err(WorktreeOpError::Io { .. })));
        assert_eq!(attempts, 1);
        assert_eq!(budget.retries_performed(), 0);

        // 2. 错误分类边界矩阵校验。
        assert!(is_transient_git_remove_stderr(
            "error: failed to unlink '/tmp/wt/file': Device or resource busy"
        ));
        assert!(!is_transient_git_remove_stderr(
            "fatal: '/tmp/wt' is not a working tree"
        ));
        assert!(!is_transient_git_remove_stderr(
            "fatal: cannot remove a locked working tree; use 'remove -f -f' to override"
        ));
        assert!(!is_transient_git_remove_stderr(
            "fatal: '/tmp/repo' is a main working tree"
        ));

        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn diagnostic_never_copies_stderr() {
        assert!(!sanitize_git_stderr_with_paths(b"secret", &[]).contains("secret"));
    }
    fn warmup_fake_git_without_side_effects(exe: &Path, pids_file: &Path) -> Duration {
        let warmup_start = std::time::Instant::now();
        let warmup_status = std::process::Command::new(exe)
            .arg("--warmup")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("warmup fake_git");
        let warmup_elapsed = warmup_start.elapsed();
        assert!(
            warmup_status.success(),
            "fake_git --warmup 必须成功退出，实际={warmup_status:?}"
        );
        assert!(
            !pids_file.exists(),
            "fake_git --warmup 不得产生任何子进程或 PID 文件污染"
        );
        eprintln!(
            "WGIT-002 fake_git_warmup_ms={} side_effects=none",
            warmup_elapsed.as_millis()
        );
        warmup_elapsed
    }

    #[test]
    fn orphaned_grandchild_holding_pipe_triggers_grace_kill() {
        let temp = make_temp_dir("pipe-grace");
        let bin_dir = temp.join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        let pids_file = temp.join("gc_pid.txt");
        let pids_lit = pids_file.to_string_lossy().replace('\\', "\\\\");
        // 主进程拉起继承 stdout 的孙进程后立即退出，孙进程持续睡眠；
        // 验证 PIPE_DRAIN_GRACE_TIMEOUT 触发兜底强杀关闭管道写端，不会永久阻塞 join。
        let src = format!(
            r#"
use std::fs::OpenOptions;
use std::io::Write;
use std::process::{{Command, Stdio}};
fn main() {{
    // 安全无副作用预热入口：用于剥离刚编译完的新 exe 首次冷启动/杀软首扫抖动，
    // 严禁在此分支派生子进程或写入任何 PID 文件。
    if std::env::args().skip(1).any(|arg| arg == "--warmup") {{
        return;
    }}
    if std::env::var("GC_PIPE").is_ok() {{
        let mut f = OpenOptions::new().create(true).append(true).open("{pids_lit}").unwrap();
        writeln!(f, "{{}}", std::process::id()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(6));
        return;
    }}
    let self_exe = std::env::current_exe().unwrap();
    let _child = Command::new(self_exe)
        .env("GC_PIPE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    for _ in 0..200 {{ if std::path::Path::new("{pids_lit}").exists() {{ break; }} std::thread::sleep(std::time::Duration::from_millis(5)); }}
}}
"#
        );
        let exe = build_fake_git_exe(&bin_dir, &src);
        let warmup_elapsed = warmup_fake_git_without_side_effects(&exe, &pids_file);

        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());
        opts.timeout = Duration::from_secs(5);

        let start = std::time::Instant::now();
        assert!(matches!(
            run_git_args(&temp, &["status"], &opts),
            Err(WorktreeOpError::Timeout)
        ));
        let elapsed = start.elapsed();
        eprintln!(
            "WGIT-002 grace_kill_elapsed_ms={} warmup_ms={} pids_file_exists={}",
            elapsed.as_millis(),
            warmup_elapsed.as_millis(),
            pids_file.exists()
        );
        assert!(
            elapsed < Duration::from_secs(4),
            "PIPE_DRAIN_GRACE_TIMEOUT 回收耗时超限：elapsed={elapsed:?} warmup={warmup_elapsed:?} pids_file_exists={}",
            pids_file.exists()
        );

        let child_pid = || {
            fs::read_to_string(&pids_file)
                .expect("grandchild started")
                .trim()
                .parse::<u32>()
                .expect("one child PID")
        };
        assert_os_pid_dead(child_pid(), "worktree Git child still alive");
        fs::remove_file(&pids_file).expect("reset child evidence");

        // 文件读取另走共享进程登记表，同样必须回收根进程退出后仍持有管道的后代。
        let root = temp.clone();
        let registry = ManagedProcessRegistry::new();
        let files = crate::files::WorkspaceFiles::new(registry.clone()).with_git(
            Some(exe),
            Vec::new(),
            Duration::from_secs(2),
        );
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            let ok = files
                .list_files(&root.to_string_lossy(), None, true, 1)
                .is_ok();
            let _ = tx.send(ok);
        });
        let completed = rx.recv_timeout(Duration::from_secs(4));
        handle.join().expect("file Git worker");
        let pid = child_pid();
        assert_os_pid_dead(pid, "file Git child still alive");
        assert!(!registry.is_pid_managed(pid));
        let _ = fs::remove_dir_all(&temp);
        assert_eq!(
            completed,
            Ok(true),
            "file Git reader blocked after parent exit"
        );
    }

    #[test]
    fn wgit_registry_and_shutdown() {
        let temp = make_temp_dir("registry");
        build_fake_git_exe(
            &temp,
            r#"fn main(){std::fs::write("pid",std::process::id().to_string()).unwrap();std::thread::sleep(std::time::Duration::from_secs(2));}"#,
        );
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".into(), temp.to_string_lossy().into_owned());
        let host = crate::GitHost::new(ManagedProcessRegistry::new());
        opts.operation = host.enter().unwrap();
        let copy = opts.clone();
        let root = temp.clone();
        let worker = thread::spawn(move || run_git_args(&root, &["status"], &copy));
        let start = Instant::now();
        let pid = loop {
            if let Some(pid) = fs::read_to_string(temp.join("pid"))
                .ok()
                .and_then(|s| s.parse().ok())
            {
                break pid;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(5));
        };
        let managed = host.registry.is_pid_managed(pid);
        host.close();
        drop(opts);
        host.wait_idle();
        let cancelled = worker.join().unwrap().is_err();
        assert_os_pid_dead(pid, "shutdown leaked");
        fs::remove_dir_all(temp).unwrap();
        assert!(
            managed && cancelled,
            "managed={managed} cancelled={cancelled}"
        );
    }
    #[test]
    fn file_git_registers_process_and_reaps_it_on_timeout() {
        let root = make_temp_dir("file-timeout");
        let exe = build_fake_git_exe(
            &root,
            r#"
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--warmup"] {
        return;
    }
    assert_eq!(std::env::var("GIT_OPTIONAL_LOCKS").unwrap(),"0");
    assert_eq!(std::env::var("GIT_TERMINAL_PROMPT").unwrap(),"0");
    assert_eq!(args, ["-c","core.quotepath=false","rev-parse","--show-toplevel","--show-prefix"]);
    std::fs::write("pid.tmp",std::process::id().to_string()).unwrap();
    std::fs::rename("pid.tmp","pid").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(10));
}"#,
        );
        // 先完成一次独立预热启动，避免 Windows 对新编译临时可执行文件的首次扫描
        // 挤占 2 秒文件 Git 超时窗口，导致子进程尚未进入 main 即被按时限回收。
        let mut warmup_spec = ManagedProcessSpec::new(&exe);
        warmup_spec.args = vec!["--warmup".into()];
        let mut warmup = ManagedProcessRegistry::new().spawn(&warmup_spec).unwrap();
        assert_eq!(
            warmup.wait_timeout(Duration::from_secs(30)).unwrap(),
            Some(0)
        );
        let registry = ManagedProcessRegistry::new();
        let files = crate::files::WorkspaceFiles::new(registry.clone()).with_git(
            Some(exe),
            Vec::new(),
            Duration::from_secs(2),
        );
        let dir = root.clone();
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = files.list_files(&dir.to_string_lossy(), None, true, 1);
            let _ = tx.send(
                result
                    .is_ok_and(|listing| !listing.changes_available && listing.changed.is_empty()),
            );
        });
        let reg_deadline = Instant::now() + Duration::from_secs(4);
        let mut registered = None;
        let mut early_result = None;
        while Instant::now() < reg_deadline {
            if let Some(pid) = fs::read_to_string(root.join("pid"))
                .ok()
                .and_then(|s| s.parse().ok())
                && registry.is_pid_managed(pid)
            {
                registered = Some(pid);
                break;
            }
            if let Ok(done) = rx.try_recv() {
                early_result = Some(Ok(done));
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let result = early_result.unwrap_or_else(|| rx.recv_timeout(Duration::from_secs(6)));
        worker.join().expect("file worker");
        let _ = fs::remove_dir_all(root);
        let pid = registered.expect("file Git process registered");
        assert_eq!(result, Ok(true));
        assert_os_pid_dead(pid, "file Git timeout");
        assert!(!registry.is_pid_managed(pid));
        assert!(registry.snapshot().drained());
    }
}
