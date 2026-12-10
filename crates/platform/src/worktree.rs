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
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::paths::canonicalize_workspace_path;
use crate::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

/// 单条 `git` 进程输出流内存缓存硬上限（`1 MiB`，超出后继续读空至 `EOF` 防死锁）。
const MAX_CAPTURED_STREAM_BYTES: usize = 1024 * 1024;
/// 默认单次 `git` 命令有界超时时间。
pub const DEFAULT_GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// 主进程退出后等待残余管道读线程到达 `EOF` 的宽限时间。
const PIPE_DRAIN_GRACE_TIMEOUT: Duration = Duration::from_millis(200);
/// 超时或残余孙进程强杀等待上限。
const PROCESS_TREE_KILL_TIMEOUT: Duration = Duration::from_secs(5);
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
            max_total_wait: policy.max_total_wait,
            deadline: None,
            next_delay: initial,
            max_delay,
            retries_performed: 0,
        }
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
            Self::Timeout => write!(f, "Git Worktree 命令执行超时并已回收"),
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

/// 无 Shell `git` 命令执行配置。
#[derive(Clone, Debug)]
pub struct GitWorktreeExecOptions {
    /// 来自登录环境或测试隔离的环境变量覆写（如 `PATH`）。
    pub base_env: BTreeMap<String, String>,
    /// 单条 `git` 命令超时上限（默认 `30s`）。
    pub timeout: Duration,
}

impl Default for GitWorktreeExecOptions {
    fn default() -> Self {
        Self {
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
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
        {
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
    let out = run_git_args(main_repo_root, &["worktree", "list", "--porcelain"], opts)?;
    if out.exit_code != 0 {
        return Err(WorktreeOpError::CommandFailed {
            op: "list_worktrees",
            detail: sanitize_git_stderr_with_paths(&out.stderr, &[main_repo_root]),
        });
    }
    Ok(parse_porcelain_worktrees(&out.stdout_string()))
}

fn parse_porcelain_worktrees(raw: &str) -> Vec<GitWorktreeInfo> {
    let mut items = Vec::new();
    let mut cur_path: Option<PathBuf> = None;
    let mut cur_branch: Option<String> = None;
    let mut cur_bare = false;

    for line in raw.lines().chain(std::iter::once("")) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if let Some(path) = cur_path.take() {
                let norm = canonicalize_workspace_path(&path).unwrap_or(path);
                items.push(GitWorktreeInfo {
                    path: norm,
                    branch: cur_branch.take(),
                    is_bare: cur_bare,
                });
                cur_bare = false;
            }
            continue;
        }
        if let Some(wt_path) = trimmed.strip_prefix("worktree ") {
            cur_path = Some(PathBuf::from(wt_path.trim()));
        } else if let Some(branch_ref) = trimmed.strip_prefix("branch ") {
            let short = branch_ref
                .trim()
                .strip_prefix("refs/heads/")
                .unwrap_or(branch_ref.trim())
                .to_owned();
            cur_branch = Some(short);
        } else if trimmed == "bare" {
            cur_bare = true;
        }
    }
    items
}

/// 在受控隔离目录下创建独立 Git Worktree 并切出新分支。
///
/// 注意：先校验所有分支名参数，任何非法分支名将在拉起任何外部 `git` 进程前拦截返回。
///
/// # Errors
///
/// 分支名非法、非 Git 仓库、基准分支不存在、同名分支/目录冲突或 `git worktree add` 失败时返回错误。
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

    if checked_target.exists() {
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

    let add_args = [
        OsString::from("worktree"),
        OsString::from("add"),
        OsString::from("-b"),
        OsString::from(new_branch),
        OsString::from("--"),
        checked_target.as_os_str().to_os_string(),
        OsString::from(&base_commit_ref),
    ];
    let add_out = run_git_os_args(&main_repo_root, &add_args, opts)?;
    if add_out.exit_code != 0 {
        // 若部分建出目录则尽力清理残余空目录，防止污染隔离区。
        if checked_target.exists() {
            let _ = fs::remove_dir_all(&checked_target);
        }
        return Err(WorktreeOpError::CommandFailed {
            op: "worktree_add",
            detail: sanitize_git_stderr_with_paths(
                &add_out.stderr,
                &[&main_repo_root, &checked_target, managed_root],
            ),
        });
    }

    let canonical_wt = canonicalize_workspace_path(&checked_target)
        .map_err(|_| WorktreeOpError::InvalidPath("新建 Worktree 目录无法规范化"))?;

    Ok(CreatedGitWorktree {
        canonical_worktree_path: canonical_wt,
        display_path,
        git_branch: new_branch.to_owned(),
        main_repo_root,
    })
}

/// 在严格受管两级边界内安全移除指定 Git Worktree 并执行 `git worktree prune`。
///
/// 使用默认有界指数退避策略应对三平台（尤其是 Windows）瞬态文件/目录句柄占用，
/// 对越界、未登记或非瞬态错误立即快速失败而不盲目重试。
///
/// 关键不变量：
/// - 严格禁止移除 `managed_root` 自身、单级父目录或任意外部/主仓库目录；
/// - 始终先定位到 `main_repo_root` 并将 **`cwd` 设为主仓库根目录**再执行 `git worktree remove --force -- <wt>`，
///   严禁以待删除工作树自身作为 `cwd`；
/// - 若两级受管目录本身已残缺（无 `.git`），走受管安全兜底移除，避免残留孤儿；
/// - 若目标目录原本已不存在，幂等返回 `Ok(true)`。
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

/// 使用自定义重试退避策略在严格受管两级边界内安全移除指定 Git Worktree 并执行 `git worktree prune`。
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
    let canon_wt = match ensure_path_within_managed_root(managed_root, worktree_path, true) {
        Ok(p) => p,
        Err(err) => return (Err(err), 0),
    };
    if !canon_wt.exists() {
        return (Ok(true), 0);
    }

    let mut budget = RetryBackoffBudget::new(policy);
    if !canon_wt.join(".git").exists() {
        // 半残缺两级受管隔离目录（已无 .git 指针），经严格边界校验后安全清理。
        let res = remove_dir_with_budget(&canon_wt, &mut budget).map(|()| {
            cleanup_empty_repo_parent(&canon_wt, managed_root, &mut budget);
            true
        });
        return (res, budget.retries_performed());
    }

    let main_repo_root = match resolve_main_repo_root_for_worktree(&canon_wt, opts) {
        Ok(root) => root,
        Err(err) => return (Err(err), 0),
    };
    if canon_wt == main_repo_root {
        return (
            Err(WorktreeOpError::InvalidPath(
                "严禁通过 Worktree 清理移除主仓库根目录",
            )),
            0,
        );
    }

    let initial_worktrees = match list_git_worktrees_for_root(&main_repo_root, opts) {
        Ok(list) => list,
        Err(err) => return (Err(err), 0),
    };
    if !initial_worktrees.iter().any(|w| w.path == canon_wt) {
        return (
            Err(WorktreeOpError::InvalidPath(
                "目标目录不是主仓库已登记的受管 Worktree",
            )),
            0,
        );
    }

    let res = execute_git_worktree_remove_loop(
        managed_root,
        &canon_wt,
        &main_repo_root,
        opts,
        &mut budget,
    );
    (res, budget.retries_performed())
}

fn execute_git_worktree_remove_loop(
    managed_root: &Path,
    canon_wt: &Path,
    main_repo_root: &Path,
    opts: &GitWorktreeExecOptions,
    budget: &mut RetryBackoffBudget,
) -> Result<bool, WorktreeOpError> {
    let remove_args = [
        OsString::from("worktree"),
        OsString::from("remove"),
        OsString::from("--force"),
        OsString::from("--"),
        canon_wt.as_os_str().to_os_string(),
    ];
    let known_paths = [canon_wt, main_repo_root, managed_root];
    let mut last_err_detail;

    loop {
        let out = run_git_os_args(main_repo_root, &remove_args, opts)?;
        if out.exit_code == 0 {
            if canon_wt.exists() {
                remove_dir_with_budget(canon_wt, budget)?;
            }
            let _ = run_git_args(main_repo_root, &["worktree", "prune"], opts);
            cleanup_empty_repo_parent(canon_wt, managed_root, budget);
            return Ok(true);
        }

        let raw_stderr = String::from_utf8_lossy(&out.stderr);
        last_err_detail = sanitize_message_with_paths(&raw_stderr, &known_paths);

        // Windows 上首次 `git worktree remove --force` 若因目标目录内文件短时被占锁而半途失败，
        // Git 可能已解绑工作树元数据并删掉 `.git` 指针；此时校验其已不在工作树列表中且仍属
        // 严格两级受管目录，即可转入残余目录安全移除与 `prune`，避免重试永远报 `is not a working tree`。
        let detached_from_git = !canon_wt.join(".git").exists()
            || list_git_worktrees_for_root(main_repo_root, opts)
                .is_ok_and(|wts| !wts.iter().any(|w| w.path == canon_wt));
        if detached_from_git {
            if canon_wt.exists() {
                remove_dir_with_budget(canon_wt, budget)?;
            }
            let _ = run_git_args(main_repo_root, &["worktree", "prune"], opts);
            cleanup_empty_repo_parent(canon_wt, managed_root, budget);
            return Ok(true);
        }

        if !is_transient_git_remove_stderr(&raw_stderr) {
            return Err(WorktreeOpError::CommandFailed {
                op: "worktree_remove",
                detail: last_err_detail,
            });
        }

        let Some(sleep_dur) = budget.next_sleep_duration() else {
            return Err(WorktreeOpError::CommandFailed {
                op: "worktree_remove",
                detail: last_err_detail,
            });
        };
        REMOVE_RETRY_COUNTER.fetch_add(1, Ordering::Relaxed);
        thread::sleep(sleep_dur);
    }
}

fn is_transient_remove_io_error(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        if let Some(code) = err.raw_os_error() {
            // 5=ERROR_ACCESS_DENIED（Windows 删除竞争/扫描占锁常见返回）,
            // 32=ERROR_SHARING_VIOLATION, 33=ERROR_LOCK_VIOLATION,
            // 145=ERROR_DIR_NOT_EMPTY, 170=ERROR_BUSY, 1224=ERROR_USER_MAPPED_FILE
            if matches!(code, 5 | 32 | 33 | 145 | 170 | 1224) {
                return true;
            }
            return matches!(
                err.kind(),
                io::ErrorKind::DirectoryNotEmpty
                    | io::ErrorKind::ResourceBusy
                    | io::ErrorKind::ExecutableFileBusy
            );
        }
        matches!(
            err.kind(),
            io::ErrorKind::PermissionDenied
                | io::ErrorKind::DirectoryNotEmpty
                | io::ErrorKind::ResourceBusy
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::Interrupted
                | io::ErrorKind::ExecutableFileBusy
        )
    }

    #[cfg(not(windows))]
    {
        if let Some(code) = err.raw_os_error() {
            return code == libc::EBUSY
                || code == libc::ENOTEMPTY
                || code == libc::EAGAIN
                || code == libc::EWOULDBLOCK
                || code == libc::EINTR
                || code == libc::ETXTBSY;
        }
        matches!(
            err.kind(),
            io::ErrorKind::DirectoryNotEmpty
                | io::ErrorKind::ResourceBusy
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::Interrupted
                | io::ErrorKind::ExecutableFileBusy
        )
    }
}

fn is_transient_git_remove_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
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

fn remove_dir_with_budget(
    dir: &Path,
    budget: &mut RetryBackoffBudget,
) -> Result<(), WorktreeOpError> {
    remove_dir_with_budget_using(dir, budget, |p| fs::remove_dir_all(p))
}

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

fn cleanup_empty_repo_parent(
    canon_wt: &Path,
    managed_root: &Path,
    budget: &mut RetryBackoffBudget,
) {
    let Some(parent) = canon_wt.parent() else {
        return;
    };
    let Ok(canon_root) = canonicalize_workspace_path(managed_root) else {
        return;
    };
    if parent == canon_root || !parent.starts_with(&canon_root) {
        return;
    }

    loop {
        match fs::remove_dir(parent) {
            Ok(()) => return,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return,
            Err(err) => {
                let is_empty = fs::read_dir(parent).is_ok_and(|mut it| it.next().is_none());
                if !is_empty || !is_transient_remove_io_error(&err) {
                    return;
                }
                let Some(sleep_dur) = budget.next_sleep_duration() else {
                    return;
                };
                REMOVE_RETRY_COUNTER.fetch_add(1, Ordering::Relaxed);
                thread::sleep(sleep_dur);
            }
        }
    }
}

/// 优先从 `<wt>/.git` 文件中的 `gitdir:` 与 `<gitdir>/commondir` 定位主仓库根路径，
/// 不可解析时再回退调用 `probe_git_repo(&wt)`。
fn resolve_main_repo_root_for_worktree(
    canon_wt: &Path,
    opts: &GitWorktreeExecOptions,
) -> Result<PathBuf, WorktreeOpError> {
    if let Some(parsed) = parse_worktree_gitdir_commondir(canon_wt) {
        return Ok(parsed);
    }
    if let Some(probe) = probe_git_repo(canon_wt, opts)? {
        return Ok(probe.main_repo_root);
    }
    Err(WorktreeOpError::NotGitRepository)
}

fn parse_worktree_gitdir_commondir(canon_wt: &Path) -> Option<PathBuf> {
    let dot_git = canon_wt.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let content = read_small_utf8(&dot_git, 16 * 1024)?;
    let gitdir_raw = content
        .lines()
        .find_map(|line| line.trim().strip_prefix("gitdir:"))?
        .trim();
    if gitdir_raw.is_empty() {
        return None;
    }
    let gitdir_abs = resolve_relative_to(canon_wt, Path::new(gitdir_raw));
    let canon_gitdir = canonicalize_workspace_path(&gitdir_abs).ok()?;

    let commondir_file = canon_gitdir.join("commondir");
    let common_rel = read_small_utf8(&commondir_file, 4 * 1024)
        .map_or_else(|| "../..".to_owned(), |s| s.trim().to_owned());
    let common_abs = resolve_relative_to(&canon_gitdir, Path::new(&common_rel));
    let canon_common = canonicalize_workspace_path(&common_abs).ok()?;
    if canon_common.file_name().is_some_and(|n| n == ".git") {
        let parent = canon_common.parent()?;
        canonicalize_workspace_path(parent).ok()
    } else {
        None
    }
}

fn read_small_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(max_bytes.min(1024));
    let mut chunk = [0_u8; 512];
    loop {
        let n = file.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        let remain = max_bytes.saturating_sub(buf.len());
        if remain == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n.min(remain)]);
    }
    String::from_utf8(buf).ok()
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
    spec.cwd = Some(cwd.to_path_buf());
    spec.base_env = opts.base_env.clone();
    spec.inherit_parent_env = true;
    spec.env_overrides
        .insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    spec.env_overrides
        .insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".to_owned());
    spec.env_overrides
        .insert("LC_ALL".to_owned(), "C".to_owned());
    spec.stdin = ProcessStdio::Null;
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Piped;

    let registry = ManagedProcessRegistry::new();
    let spawned = registry
        .spawn_captured(&spec)
        .map_err(|err| WorktreeOpError::CommandFailed {
            op: "spawn_git",
            detail: sanitize_message(&err.to_string()),
        })?;
    let mut group = spawned.group;

    let (done_tx, done_rx) = mpsc::sync_channel::<()>(2);
    let out_handle = spawn_pipe_drainer(spawned.stdout, done_tx.clone());
    let err_handle = spawn_pipe_drainer(spawned.stderr, done_tx);

    let wait_res = group.wait_timeout(opts.timeout);
    let timed_out = matches!(wait_res, Ok(None));
    if timed_out {
        let _ = group.terminate_and_wait(PROCESS_TREE_KILL_TIMEOUT);
        join_drainer(out_handle);
        join_drainer(err_handle);
        return Err(WorktreeOpError::Timeout);
    }

    let exit_code = match wait_res {
        Ok(Some(code)) => code,
        Ok(None) => unreachable!("handled timed_out above"),
        Err(err) => {
            let _ = group.terminate_and_wait(PROCESS_TREE_KILL_TIMEOUT);
            join_drainer(out_handle);
            join_drainer(err_handle);
            return Err(WorktreeOpError::CommandFailed {
                op: "wait_git",
                detail: sanitize_message(&err.to_string()),
            });
        }
    };

    // 若主进程已退出但衍生孙进程仍握持 stdout/stderr 管道写端，短宽限后强杀整棵进程树防阻塞 join。
    let mut drained = 0_usize;
    let drain_deadline = std::time::Instant::now() + PIPE_DRAIN_GRACE_TIMEOUT;
    while drained < 2 {
        let rem = drain_deadline.saturating_duration_since(std::time::Instant::now());
        if rem.is_zero() || done_rx.recv_timeout(rem).is_err() {
            let _ = group.terminate_and_wait(PROCESS_TREE_KILL_TIMEOUT);
            break;
        }
        drained += 1;
    }

    let stdout = join_drainer(out_handle);
    let stderr = join_drainer(err_handle);

    Ok(GitCommandOutput {
        exit_code,
        stdout,
        stderr,
    })
}

fn spawn_pipe_drainer(
    pipe: Option<File>,
    done_tx: mpsc::SyncSender<()>,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut captured = Vec::new();
        if let Some(mut reader) = pipe {
            let mut buf = [0_u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let remain = MAX_CAPTURED_STREAM_BYTES.saturating_sub(captured.len());
                        if remain > 0 {
                            captured.extend_from_slice(&buf[..n.min(remain)]);
                        }
                        // 超出 1 MiB 后仍持续读空并丢弃直到 EOF，防止管道写满阻塞子进程。
                    }
                }
            }
        }
        let _ = done_tx.send(());
        captured
    })
}

fn join_drainer(handle: thread::JoinHandle<Vec<u8>>) -> Vec<u8> {
    handle.join().unwrap_or_default()
}

fn sanitize_git_stderr_with_paths(stderr: &[u8], known_paths: &[&Path]) -> String {
    let raw = String::from_utf8_lossy(stderr);
    sanitize_message_with_paths(&raw, known_paths)
}

fn sanitize_message(raw: &str) -> String {
    sanitize_message_with_paths(raw, &[])
}

fn sanitize_message_with_paths(raw: &str, known_paths: &[&Path]) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let known_redacted = if known_paths.is_empty() {
        single_line
    } else {
        redact_known_paths(&single_line, known_paths)
    };
    let path_redacted = redact_absolute_paths(&known_redacted);
    let collapsed = path_redacted
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.chars().count() <= 160 {
        collapsed
    } else {
        collapsed.chars().take(160).collect()
    }
}

fn redact_known_paths(text: &str, known_paths: &[&Path]) -> String {
    let mut variants: Vec<String> = Vec::new();
    for path in known_paths {
        let raw = path.to_string_lossy();
        push_path_variant(&mut variants, raw.as_ref());
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            push_path_variant(&mut variants, stripped);
        }
    }
    variants.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    variants.dedup();

    let mut current = text.to_owned();
    for needle in variants {
        if needle.len() <= 1 {
            continue;
        }
        current = replace_path_literal(&current, &needle);
    }
    current
}

fn push_path_variant(variants: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return;
    }
    variants.push(trimmed.to_owned());
    let slash_norm = trimmed.replace('\\', "/");
    if slash_norm != trimmed {
        variants.push(slash_norm);
    }
}

fn replace_path_literal(haystack: &str, needle: &str) -> String {
    #[cfg(windows)]
    {
        let haystack_lower = haystack.to_ascii_lowercase();
        let needle_lower = needle.to_ascii_lowercase();
        let mut out = String::with_capacity(haystack.len());
        let mut cursor = 0;
        while let Some(rel) = haystack_lower
            .get(cursor..)
            .and_then(|rest| rest.find(&needle_lower))
        {
            let start = cursor + rel;
            let end = start + needle_lower.len();
            if let Some(prefix) = haystack.get(cursor..start) {
                out.push_str(prefix);
            }
            out.push_str("<path>");
            cursor = end;
        }
        if let Some(tail) = haystack.get(cursor..) {
            out.push_str(tail);
        }
        out
    }
    #[cfg(not(windows))]
    {
        haystack.replace(needle, "<path>")
    }
}

fn redact_absolute_paths(text: &str) -> String {
    let step1 = redact_quoted_paths(text);
    redact_unquoted_paths(&step1)
}

fn redact_quoted_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < text.len() {
        let Some(rest) = text.get(cursor..) else {
            break;
        };
        let Some(ch) = rest.chars().next() else {
            break;
        };
        let prev = text.get(..cursor).and_then(|s| s.chars().next_back());
        if (ch == '\'' || ch == '"') && is_path_leading_boundary(prev) {
            let after_open = cursor + ch.len_utf8();
            if let Some(close_rel) = text.get(after_open..).and_then(|tail| tail.find(ch)) {
                let close_idx = after_open + close_rel;
                if let Some(inner) = text.get(after_open..close_idx)
                    && looks_like_absolute_path(inner.trim())
                {
                    out.push(ch);
                    out.push_str("<path>");
                    out.push(ch);
                    cursor = close_idx + ch.len_utf8();
                    continue;
                }
            }
        }
        out.push(ch);
        cursor += ch.len_utf8();
    }
    out
}

fn redact_unquoted_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < text.len() {
        let Some(rest) = text.get(cursor..) else {
            break;
        };
        let prev = text.get(..cursor).and_then(|s| s.chars().next_back());
        if is_path_leading_boundary(prev) && looks_like_absolute_path(rest) {
            let mut end_rel = rest.len();
            for (rel_idx, c) in rest.char_indices() {
                if c.is_whitespace() || matches!(c, '\'' | '"' | ')' | ']' | '>' | ',' | ';') {
                    end_rel = rel_idx;
                    break;
                }
            }
            let mut token = rest.get(..end_rel).unwrap_or(rest);
            // 保留尾部紧贴的诊断冒号（如 `C:\foo\bar: Permission denied` 中的 `:`）。
            if token.ends_with(':') && token.len() > 2 {
                token = &token[..token.len() - 1];
                end_rel -= 1;
            }
            if !token.is_empty() {
                out.push_str("<path>");
                cursor += end_rel;
                continue;
            }
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        cursor += ch.len_utf8();
    }
    out
}

fn is_path_leading_boundary(prev: Option<char>) -> bool {
    prev.is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '=' | ':' | ',' | '\'' | '"'))
}

fn looks_like_absolute_path(candidate: &str) -> bool {
    if candidate.starts_with(r"\\?\") || candidate.starts_with(r"\\.\") {
        return true;
    }
    if let Some(after_unc) = candidate.strip_prefix(r"\\") {
        return after_unc
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != '\\' && c != '/');
    }
    let bytes = candidate.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if let Some(after_slash) = candidate.strip_prefix('/') {
        return after_slash
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    }
    false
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

    #[cfg(windows)]
    fn build_fake_git_exe(dir: &Path, rust_src: &str) -> PathBuf {
        let src_path = dir.join("fake_git.rs");
        let exe_path = dir.join("git.exe");
        fs::write(&src_path, rust_src).expect("write fake git source");
        let status = std::process::Command::new("rustc")
            .arg("--edition=2021")
            .arg(&src_path)
            .arg("-o")
            .arg(&exe_path)
            .status()
            .expect("compile fake git with rustc");
        assert!(status.success(), "rustc failed to compile fake git");
        exe_path
    }

    #[cfg(unix)]
    fn build_fake_git_exe(dir: &Path, rust_src: &str) -> PathBuf {
        let src_path = dir.join("fake_git.rs");
        let exe_path = dir.join("git");
        fs::write(&src_path, rust_src).expect("write fake git source");
        let status = std::process::Command::new("rustc")
            .arg("--edition=2021")
            .arg(&src_path)
            .arg("-o")
            .arg(&exe_path)
            .status()
            .expect("compile fake git with rustc");
        assert!(status.success(), "rustc failed to compile fake git");
        exe_path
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

        let out = run_git_args(&temp, &["$HOME", "a;b", "c|d"], &opts).expect("run fake git");
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout.len(), MAX_CAPTURED_STREAM_BYTES);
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

    #[cfg(windows)]
    fn is_os_pid_alive(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: 仅以最小只读权限探测给定 PID 是否仍处于运行态。
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return false;
        }
        let mut code = 0_u32;
        // SAFETY: `h` 为有效进程句柄，`code` 为有效可写指针。
        let ok = unsafe { GetExitCodeProcess(h, &raw mut code) };
        // SAFETY: 立即关闭只读探测句柄。
        unsafe { CloseHandle(h) };
        ok != 0 && code == STILL_ACTIVE as u32
    }

    #[cfg(unix)]
    fn is_os_pid_alive(pid: u32) -> bool {
        let Ok(pid_i32) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: 信号 0 仅向内核探测 PID 是否存活。
        if unsafe { libc::kill(pid_i32, 0) != 0 } {
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            // Linux `/proc/<pid>/stat` 第 3 列为单字符状态，僵尸态 `Z` / 死亡态 `X` 表示已终止等待收割。
            let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
                return false;
            };
            if let Some(after_comm) = stat
                .rfind(')')
                .and_then(|idx| stat.get(idx + 1..))
                .map(str::trim_start)
                && matches!(after_comm.as_bytes().first().copied(), Some(b'Z' | b'X'))
            {
                return false;
            }
        }
        true
    }

    fn assert_os_pid_dead(pid: u32, msg: &str) {
        let deadline = std::time::Instant::now() + Duration::from_millis(500);
        while is_os_pid_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!is_os_pid_alive(pid), "{msg}");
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

        // 幂等再删一次与残缺两级受管目录兜底清理。
        assert!(
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts).unwrap()
        );

        let stale_two_level = managed_root
            .join("deadbeef01234567")
            .join("stale-wt-12345678");
        fs::create_dir_all(&stale_two_level).expect("create stale two level dir");
        fs::write(stale_two_level.join("orphan.txt"), "x").expect("write orphan");
        assert!(remove_git_worktree(&managed_root, &stale_two_level, &opts).unwrap());
        assert!(!stale_two_level.exists());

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
            use std::os::windows::fs::OpenOptionsExt;
            let lock_target = created.canonical_worktree_path.join("held_exclusive.txt");
            // 使用 share_mode(0) 独占打开文件，保证 remove_git_worktree 首次尝试必定遭遇占锁失败。
            let held_file = fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .share_mode(0)
                .open(&lock_target)
                .expect("open exclusive lock file");
            let retries_before = worktree_remove_retry_count();
            let holder = thread::spawn(move || {
                thread::sleep(Duration::from_millis(320));
                drop(held_file);
            });
            assert!(
                remove_git_worktree(&managed_root, &created.canonical_worktree_path, &opts)
                    .unwrap()
            );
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
            assert!(
                worktree_remove_retry_count() > retries_before,
                "expected retry counter increment on transient Windows handle lock"
            );
            let _ = holder.join();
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
                            Err(io::Error::from_raw_os_error(libc::EBUSY))
                        }
                    }
                    3 => {
                        #[cfg(windows)]
                        {
                            Err(io::Error::from_raw_os_error(5))
                        }
                        #[cfg(not(windows))]
                        {
                            Err(io::Error::from_raw_os_error(libc::ENOTEMPTY))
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

        let fake_src = format!(
            r#"
use std::fs;
use std::io::Write;
fn main() {{
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("list")
    {{
        println!("worktree {wt_lit}");
        println!("HEAD 1111111111111111111111111111111111111111");
        println!("branch refs/heads/feat/git-retry");
        println!();
        return;
    }}
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("prune")
    {{
        fs::write("{prune_lit}", "pruned").unwrap();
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
        let _ = fs::remove_dir_all("{wt_lit}");
        return;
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
        let fake_src = format!(
            r#"
fn main() {{
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.get(0).map(String::as_str) == Some("worktree")
        && args.get(1).map(String::as_str) == Some("list")
    {{
        println!("worktree {wt_lit}");
        println!("HEAD 2222222222222222222222222222222222222222");
        println!("branch refs/heads/feat/git-exhaust");
        println!();
        return;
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
            err_text.contains("<path>"),
            "脱敏占位符应存在且保留诊断原因：{err_text}"
        );

        let _ = fs::remove_dir_all(&temp);
    }

    #[cfg(windows)]
    #[test]
    fn windows_real_handle_permanent_lock_exhausts_budget_and_recovers_after_release() {
        use std::os::windows::fs::OpenOptionsExt;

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
        let held = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .share_mode(0)
            .open(&lock_file_path)
            .expect("open perm lock");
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
        assert!(
            remove_git_worktree(&managed_root, &created.canonical_worktree_path, &real_opts)
                .unwrap()
        );
        assert!(!created.canonical_worktree_path.exists());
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
                Err(io::Error::from_raw_os_error(libc::EACCES))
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
    fn sanitize_message_redacts_windows_and_unix_absolute_paths() {
        let known_wt = PathBuf::from(r"C:\Users\Alice Smith\AppData\Local\Auriga\wt-1");
        let raw_win = r"error: failed to delete 'C:\Users\Alice Smith\AppData\Local\Auriga\wt-1\a.txt': Permission denied and \\?\D:\Secret\repo\file.rs";
        let sanitized_win = sanitize_message_with_paths(raw_win, &[&known_wt]);
        assert!(!sanitized_win.contains("Alice Smith"), "{sanitized_win}");
        assert!(!sanitized_win.contains(r"D:\Secret"), "{sanitized_win}");
        assert!(sanitized_win.contains("<path>"), "{sanitized_win}");
        assert!(
            sanitized_win.contains("Permission denied"),
            "{sanitized_win}"
        );

        let raw_unc =
            r"fatal: cannot access \\fileserver\share\private\wt: Device or resource busy";
        let sanitized_unc = sanitize_message(raw_unc);
        assert!(!sanitized_unc.contains("fileserver"), "{sanitized_unc}");
        assert!(
            sanitized_unc.contains("<path>: Device or resource busy"),
            "{sanitized_unc}"
        );

        let raw_unix = "error: failed to unlink '/Users/bob/Library/Application Support/Auriga/wt/lock': Device or resource busy";
        let sanitized_unix = sanitize_message(raw_unix);
        assert!(!sanitized_unix.contains("/Users/bob"), "{sanitized_unix}");
        assert!(
            sanitized_unix.contains("'<path>': Device or resource busy"),
            "{sanitized_unix}"
        );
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
    if std::env::var("GC_PIPE").is_ok() {{
        let mut f = OpenOptions::new().create(true).append(true).open("{pids_lit}").unwrap();
        writeln!(f, "{{}}", std::process::id()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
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
}}
"#
        );
        let _exe = build_fake_git_exe(&bin_dir, &src);
        let mut opts = GitWorktreeExecOptions::default();
        opts.base_env
            .insert("PATH".to_owned(), bin_dir.to_string_lossy().into_owned());
        opts.timeout = Duration::from_secs(5);

        let start = std::time::Instant::now();
        let out =
            run_git_args(&temp, &["status"], &opts).expect("run git with lingering grandchild");
        assert_eq!(out.exit_code, 0);
        assert!(start.elapsed() < Duration::from_secs(4));

        let gc_pid_text = fs::read_to_string(&pids_file).unwrap_or_default();
        for line in gc_pid_text.lines() {
            if let Ok(pid) = line.trim().parse::<u32>() {
                assert_os_pid_dead(
                    pid,
                    &format!("grandchild {pid} still alive after pipe drain kill"),
                );
            }
        }
        let _ = fs::remove_dir_all(&temp);
    }
}
