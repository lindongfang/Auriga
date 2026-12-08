//! 工作区只读文件列表与源码读取窄端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅通过本模块抽象端口向宿主请求受控工作区文件检视，
//! 不直接依赖操作系统文件系统、Git 子进程或 `auriga-transcript`：
//! - 生产环境由顶层 `auriga-host` 注入 [`HostWorkspaceFsAdapter`](../../auriga_host/workspace_fs/struct.HostWorkspaceFsAdapter.html) 实现；
//! - 控制面隔离单元测试默认使用返回 [`ContractErrorCategory::CapabilityUnsupported`] 的 [`NoopWorkspaceFsPort`]。

use std::fmt;

use auriga_contract::{
    ContractErrorCategory, HostListDirectoriesResult, WorkspaceFilesListResult,
    WorkspaceReadFileResult,
};

/// 经控制面校验与绑定可信工作区物理路径后的文件列表请求。
#[derive(Clone, Eq, PartialEq)]
pub struct WorkspaceFilesListRequest {
    /// 已校验存在的目标主会话标识。
    pub session_id: String,
    /// 从控制面存储解析得到的规范工作区物理根目录绝对路径。
    pub canonical_workspace_path: String,
    /// 是否仅返回 Git 变更文件。
    pub changed_only: bool,
    /// 可选工作区相对路径前缀过滤（按路径段边界过滤）。
    pub path_prefix: Option<String>,
}

impl fmt::Debug for WorkspaceFilesListRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceFilesListRequest")
            .field("session_id", &self.session_id)
            .field("canonical_workspace_path", &"[REDACTED]")
            .field("changed_only", &self.changed_only)
            .field(
                "path_prefix",
                &self.path_prefix.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// 经控制面校验与绑定可信工作区物理路径后的单文件源码读取请求。
#[derive(Clone, Eq, PartialEq)]
pub struct WorkspaceReadFileRequest {
    /// 已校验存在的目标主会话标识。
    pub session_id: String,
    /// 从控制面存储解析得到的规范工作区物理根目录绝对路径。
    pub canonical_workspace_path: String,
    /// 待读取的工作区相对路径。
    pub path: String,
    /// 是否同步读取 Git `HEAD` 变更前基线文本。
    pub include_base: bool,
}

impl fmt::Debug for WorkspaceReadFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceReadFileRequest")
            .field("session_id", &self.session_id)
            .field("canonical_workspace_path", &"[REDACTED]")
            .field("path", &"[REDACTED]")
            .field("include_base", &self.include_base)
            .finish()
    }
}

/// 经控制面透传给宿主的受控直接子目录浏览请求（自定义 `Debug` 隐匿 `path`）。
#[derive(Clone, Eq, PartialEq)]
pub struct HostDirectoriesListRequest {
    /// 可选宿主机目标路径（支持 `~` 前缀；为 `None` 或空白时由宿主返回默认起始目录）。
    pub path: Option<String>,
}

impl fmt::Debug for HostDirectoriesListRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostDirectoriesListRequest")
            .field("path", &self.path.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// 控制面访问工作区只读文件树与源码读取的依赖反转窄端口。
pub trait WorkspaceFsPort: Send + Sync {
    /// 枚举指定会话工作区内的受控文件列表与按需 Git 变更统计。
    ///
    /// # Errors
    ///
    /// 路径非法、越界或工作区无效返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未启用能力返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn list_files(
        &self,
        req: &WorkspaceFilesListRequest,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory>;

    /// 安全只读读取工作区文件当前内容及可选 Git `HEAD` 基线文本（内联或短期只读 Blob 旁路）。
    ///
    /// # Errors
    ///
    /// 路径穿越、软链逃逸或目标无效返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未启用能力返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn read_file(
        &self,
        req: &WorkspaceReadFileRequest,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory>;

    /// 受控只读枚举宿主机指定路径下的直接子目录与 `.git` 标记（绝不读取任何文件内容）。
    ///
    /// # Errors
    ///
    /// 路径非法、不存在或不可读返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未启用能力返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn list_directories(
        &self,
        req: &HostDirectoriesListRequest,
    ) -> Result<HostListDirectoriesResult, ContractErrorCategory>;
}

/// 默认未装配工作区适配器的空操作占位实现（返回 [`ContractErrorCategory::CapabilityUnsupported`]）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWorkspaceFsPort;

impl WorkspaceFsPort for NoopWorkspaceFsPort {
    fn list_files(
        &self,
        _req: &WorkspaceFilesListRequest,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
        Err(ContractErrorCategory::CapabilityUnsupported)
    }

    fn read_file(
        &self,
        _req: &WorkspaceReadFileRequest,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
        Err(ContractErrorCategory::CapabilityUnsupported)
    }

    fn list_directories(
        &self,
        _req: &HostDirectoriesListRequest,
    ) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
        Err(ContractErrorCategory::CapabilityUnsupported)
    }
}
