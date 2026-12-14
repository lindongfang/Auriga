use serde::{Deserialize, Serialize};
use std::fmt;

/// 工作区文件变更状态分类（非安全敏感开放枚举，保留 `Unknown` 兜底）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceFileChangeKind {
    /// 新增文件。
    Added,
    /// 已修改文件。
    Modified,
    /// 已删除文件。
    Deleted,
    /// 未知未来变更类型（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// `workspace_files_list` 只读工作区文件清单查询参数（自定义 `Debug` 隐匿 `path_prefix`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFilesListParams {
    /// 目标会话标识（按会话归属工作区或 Worktree 查询）。
    pub session_id: String,
    /// 是否仅返回存在工作区变更的文件。
    #[serde(default)]
    pub changed_only: bool,
    /// 可选工作区相对路径前缀过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
}

impl fmt::Debug for WorkspaceFilesListParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFilesListParams")
            .field("session_id", &self.session_id)
            .field("changed_only", &self.changed_only)
            .field(
                "path_prefix",
                &self.path_prefix.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 工作区文件清单单文件条目（自定义 `Debug` 隐匿相对路径 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileEntryWire {
    /// 工作区相对路径。
    pub path: String,
    /// 可选 Git 变更状态（未变更文件为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_kind: Option<WorkspaceFileChangeKind>,
    /// 可选新增行数统计。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    /// 可选删除行数统计。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
}

impl fmt::Debug for WorkspaceFileEntryWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFileEntryWire")
            .field("path", &"[REDACTED]")
            .field("change_kind", &self.change_kind)
            .field("additions", &self.additions)
            .field("deletions", &self.deletions)
            .finish()
    }
}

/// `workspace_files_list` 只读响应载荷（受控帧预算防超 `256 KiB`；自定义 `Debug` 仅打印条目计数与截断标记）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFilesListResult {
    /// 是否成功取得变更清单。旧宿主缺省时保持未知。
    #[serde(
        default,
        deserialize_with = "present_bool",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(test, ts(optional), schemars(with = "bool"))]
    pub changes_available: Option<bool>,
    /// 目标会话标识。
    pub session_id: String,
    /// 当前帧内返回的文件条目列表（服务端优先完整保留变更文件）。
    pub files: Vec<WorkspaceFileEntryWire>,
    /// 是否因单帧条目/字节预算限制而被截断。
    pub truncated: bool,
    /// 可选过滤后的总文件数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_count: Option<u64>,
}

impl fmt::Debug for WorkspaceFilesListResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFilesListResult")
            .field("session_id", &self.session_id)
            .field("changes_available", &self.changes_available)
            .field("files_len", &self.files.len())
            .field("truncated", &self.truncated)
            .field("total_count", &self.total_count)
            .finish()
    }
}

/// `workspace_read_file` 只读源码读取参数（自定义 `Debug` 隐匿相对路径 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceReadFileParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 工作区相对路径。
    pub path: String,
    /// 是否同步返回 Git `HEAD` 基线内容以支撑 Split Diff 对比。
    #[serde(default)]
    pub include_base: bool,
}

impl fmt::Debug for WorkspaceReadFileParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceReadFileParams")
            .field("session_id", &self.session_id)
            .field("path", &"[REDACTED]")
            .field("include_base", &self.include_base)
            .finish()
    }
}

/// `workspace_read_file` 「内联 + Blob 自适应旁路」混合响应载荷（自定义 `Debug` 隐匿路径与源码正文）。
///
/// 当 `content` 与可选 `base_content` 合计 UTF-8 字节 `<= WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`128 KiB`）时内联直返；
/// 当单文件在 `<= WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）合法范围内但总载荷超出内联上限时，内联字符串置 `None`
/// 并经 `content_blob_id` / `base_content_blob_id` 返回只读 Blob 标识，严守 `256 KiB` 控制帧硬上限。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceReadFileResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 工作区相对路径。
    pub path: String,
    /// 当前文件内容内联文本（总载荷 `<= 128 KiB` 时填充，走 Blob 旁路/二进制/超限时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Git 基线文件内容内联文本（`include_base == true` 且总载荷 `<= 128 KiB` 时填充）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    /// 当前文件内容只读 Blob 标识（总载荷 `> 128 KiB` 且 `<= 512 KiB` 时走旁路读取）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blob_id: Option<String>,
    /// Git 基线内容只读 Blob 标识（走旁路读取且存在基线时填充）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content_blob_id: Option<String>,
    /// 是否判定为二进制文件。
    pub is_binary: bool,
    /// 是否超出单文件 `WORKSPACE_READ_FILE_MAX_BYTES`（`512 KiB`）上限。
    pub exceeds_size_limit: bool,
    /// 当前文件字节长度。
    pub byte_len: u64,
    /// 可选 Git 基线文件字节长度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_byte_len: Option<u64>,
}

/// `host_list_directories` 受控目录浏览查询参数（自定义 `Debug` 隐匿 `path`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostListDirectoriesParams {
    /// 待浏览的宿主机目录绝对路径或 `~` 前缀路径（省略或为空时返回宿主默认起始目录）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl fmt::Debug for HostListDirectoriesParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostListDirectoriesParams")
            .field("path", &self.path.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// `host_list_directories` 响应中的单条直接子目录信息（自定义 `Debug` 隐匿名称与路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostDirectoryEntryWire {
    /// 子目录显示名称。
    pub name: String,
    /// 子目录规范绝对路径。
    pub path: String,
    /// 该子目录根下是否存在 `.git` 标记（仅探测元数据，不读取任何文件内容）。
    pub is_git_repo: bool,
}

impl fmt::Debug for HostDirectoryEntryWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostDirectoryEntryWire")
            .field("name", &"[REDACTED]")
            .field("path", &"[REDACTED]")
            .field("is_git_repo", &self.is_git_repo)
            .finish()
    }
}

/// `host_list_directories` 受控目录浏览响应载荷（自定义 `Debug` 仅统计数量与标记，隐匿全部路径）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostListDirectoriesResult {
    /// 当前所在宿主机目录规范绝对路径。
    pub current_path: String,
    /// 可选上级父目录规范绝对路径（位于文件系统根目录时为 `None`）。
    #[serde(default)]
    pub parent_path: Option<String>,
    /// 宿主当前用户主目录规范绝对路径（无法解析时为 `None`）。
    #[serde(default)]
    pub home_path: Option<String>,
    /// 宿主可用根目录入口列表（Windows 为盘符根目录，Unix 为 `["/"]`）。
    #[serde(default)]
    pub roots: Vec<String>,
    /// 当前目录下的直接子目录列表（绝不含普通文件）。
    pub entries: Vec<HostDirectoryEntryWire>,
    /// 是否因条目或控制帧预算限制而截断。
    #[serde(default)]
    pub truncated: bool,
}

impl fmt::Debug for HostListDirectoriesResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostListDirectoriesResult")
            .field("has_current_path", &(!self.current_path.is_empty()))
            .field("has_parent_path", &self.parent_path.is_some())
            .field("has_home_path", &self.home_path.is_some())
            .field("roots_len", &self.roots.len())
            .field("entries_len", &self.entries.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// `host_create_directory` 受控单层目录创建参数（自定义 `Debug` 隐匿 `parent_path` 与 `name`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostCreateDirectoryParams {
    /// 目标已存在宿主机父目录绝对路径或 `~` 前缀路径。
    pub parent_path: String,
    /// 待创建的单层子目录名称（禁止包含路径分隔符或穿越段）。
    pub name: String,
}

impl fmt::Debug for HostCreateDirectoryParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostCreateDirectoryParams")
            .field("parent_path", &"[REDACTED]")
            .field("name", &"[REDACTED]")
            .finish()
    }
}

/// `host_create_directory` 受控单层目录创建响应载荷（自定义 `Debug` 隐匿路径与名称原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostCreateDirectoryResult {
    /// 新建子目录的规范绝对路径。
    pub path: String,
    /// 新建子目录名称。
    pub name: String,
    /// 父目录规范绝对路径。
    pub parent_path: String,
}

impl fmt::Debug for HostCreateDirectoryResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostCreateDirectoryResult")
            .field("has_path", &(!self.path.is_empty()))
            .field("has_name", &(!self.name.is_empty()))
            .field("has_parent_path", &(!self.parent_path.is_empty()))
            .finish()
    }
}

impl fmt::Debug for WorkspaceReadFileResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceReadFileResult")
            .field("session_id", &self.session_id)
            .field("path", &"[REDACTED]")
            .field("content", &self.content.as_ref().map(|_| "[REDACTED]"))
            .field(
                "base_content",
                &self.base_content.as_ref().map(|_| "[REDACTED]"),
            )
            .field("content_blob_id", &self.content_blob_id)
            .field("base_content_blob_id", &self.base_content_blob_id)
            .field("is_binary", &self.is_binary)
            .field("exceeds_size_limit", &self.exceeds_size_limit)
            .field("byte_len", &self.byte_len)
            .field("base_byte_len", &self.base_byte_len)
            .finish()
    }
}

fn present_bool<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(decoder).map(Some)
}
