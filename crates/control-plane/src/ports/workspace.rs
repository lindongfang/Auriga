//! 工作区只读文件列表与源码读取窄端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅通过本模块抽象端口向宿主请求受控工作区文件检视，
//! 不直接依赖操作系统文件系统、Git 子进程或 `auriga-transcript-store`：
//! - 生产环境由顶层 `auriga-node` 注入 [`HostWorkspaceFsAdapter`](../../auriga_node/workspace_fs/struct.HostWorkspaceFsAdapter.html) 实现；
//! - 控制面隔离单元测试默认使用返回 [`ContractErrorCategory::CapabilityUnsupported`] 的 [`NoopWorkspaceFsPort`]。

use std::fmt;

use auriga_protocol::{
    ContractErrorCategory, HostCreateDirectoryResult, HostListDirectoriesResult,
    WorkspaceFilesListResult, WorkspaceReadFileResult,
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

/// 经控制面透传给宿主的受控单层目录创建请求（自定义 `Debug` 隐匿 `parent_path` 与 `name`）。
#[derive(Clone, Eq, PartialEq)]
pub struct HostDirectoryCreateRequest {
    /// 目标已存在宿主机父目录路径（支持 `~` 前缀展开）。
    pub parent_path: String,
    /// 待创建的单层子目录名称。
    pub name: String,
}

impl fmt::Debug for HostDirectoryCreateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostDirectoryCreateRequest")
            .field("parent_path", &"[REDACTED]")
            .field("name", &"[REDACTED]")
            .finish()
    }
}

/// 受控单层目录创建的细分错误分类（对外仅返回静态脱敏中文文案，绝不泄漏路径或系统原文）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostCreateDirectoryError {
    /// 父目录路径为空白、含控制字符、不存在、非目录或不可访问。
    InvalidParentPath,
    /// 待创建的目录名称不符合跨平台单层目录名规范。
    InvalidDirectoryName,
    /// 目标父目录下已存在同名目录或同名文件。
    AlreadyExists,
    /// 宿主机父目录无写入权限或位于只读文件系统。
    PermissionDenied,
    /// 当前宿主未装配目录创建能力。
    CapabilityUnsupported,
    /// 底层文件系统或控制面线程执行不可用。
    Unavailable,
}

impl HostCreateDirectoryError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::InvalidParentPath
            | Self::InvalidDirectoryName
            | Self::AlreadyExists
            | Self::PermissionDenied => ContractErrorCategory::InvalidRequest,
            Self::CapabilityUnsupported => ContractErrorCategory::CapabilityUnsupported,
            Self::Unavailable => ContractErrorCategory::InternalUnavailable,
        }
    }

    /// 返回可直接展示给客户端的静态脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::InvalidParentPath => "宿主机父目录不存在、不是有效目录或无法访问",
            Self::InvalidDirectoryName => {
                "文件夹名称不合法：请勿包含空白、. / ..、路径分隔符、控制字符、特殊非法字符、尾部点或空格及系统保留名称"
            }
            Self::AlreadyExists => "当前目录下已存在同名文件或文件夹",
            Self::PermissionDenied => "宿主机父目录无写入权限，无法创建文件夹",
            Self::CapabilityUnsupported => "当前宿主节点暂不支持受控创建目录协议",
            Self::Unavailable => "创建宿主机目录失败，请检查磁盘状态后重试",
        }
    }
}

/// 控制面访问工作区只读文件树与源码读取的依赖反转窄端口。
pub struct WorkspaceQuery {
    pub port: std::sync::Arc<dyn WorkspaceFsPort>,
    pub cancel_on_drop: Box<dyn Send + Sync>,
}
pub trait WorkspaceFsPort: Send + Sync {
    /// 入队前登记，调用方持取消守卫，阻塞任务持专用端口直到退出。
    fn begin_query(
        &self,
    ) -> super::harness::BoxFuture<'_, Result<Option<WorkspaceQuery>, ContractErrorCategory>> {
        Box::pin(async { Ok(None) })
    }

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

    /// 在已存在的宿主机父目录下原子创建单层子目录（严禁跨层递归创建与路径泄漏）。
    ///
    /// # Errors
    ///
    /// 父目录无效、目录名非法、重名已存在或父目录无写权限返回对应 [`HostCreateDirectoryError`]，
    /// 未启用能力返回 [`HostCreateDirectoryError::CapabilityUnsupported`]。
    fn create_directory(
        &self,
        req: &HostDirectoryCreateRequest,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError>;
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

    fn create_directory(
        &self,
        _req: &HostDirectoryCreateRequest,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
        Err(HostCreateDirectoryError::CapabilityUnsupported)
    }
}
