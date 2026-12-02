//! 核心控制面数据库（`control.db`）存储端口（依赖反转边界）与纯内存参考实现。
//!
//! 领域模块通过本端口提交类型化原子变更与持久级记录，不直接耦合底层 SQLite 连接（见 ADR-0013）：
//! - 生产环境由 `auriga-host` 绑定专用单写线程与独占锁的 `SqliteControlStore` 实现注入；
//! - 控制面领域单测使用零磁盘 I/O 的 [`InMemoryControlStore`] 验证状态转换与语义一致性。

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

use auriga_contract::ContractErrorCategory;

/// 控制面持久存储健康与迁移就绪状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreReadiness {
    /// 当前已应用的 `control.db` 结构版本号（`PRAGMA user_version`）。
    pub schema_version: u32,
}

/// 已登记的工作区实体记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceRecord {
    /// 工作区稳定唯一标识。
    pub workspace_id: String,
    /// 规范化后的工作区物理绝对路径。
    pub canonical_path: String,
    /// 展示名称。
    pub display_name: String,
    /// 创建时间戳（Unix 毫秒）。
    pub created_at_ms: i64,
}

/// 已创建的主会话实体记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionRecord {
    /// 主会话稳定唯一标识。
    pub session_id: String,
    /// 所属工作区标识（外键关联 `WorkspaceRecord::workspace_id`）。
    pub workspace_id: String,
    /// 绑定的下行 Harness 配置标识。
    pub harness_id: String,
    /// 下行 Harness 原生会话标识（未创建或未绑定前可为 `None`）。
    pub native_session_id: Option<String>,
    /// 会话展示标题（可选）。
    pub title: Option<String>,
    /// 是否已归档。
    pub archived: bool,
    /// 创建时间戳（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 最近更新时间戳（Unix 毫秒）。
    pub updated_at_ms: i64,
}

/// 控制面持久化端口统一错误语义（[`InMemoryControlStore`] 与宿主 `SqliteControlStore` 必须完全一致）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControlStoreError {
    /// 主键或唯一约束冲突（如同 `workspace_id` 绑定不同路径或重复 `session_id`）。
    AlreadyExists(String),
    /// 目标实体或外键引用的父实体不存在。
    NotFound(String),
    /// 参数违反非空或格式不变量。
    InvalidInput(String),
    /// 存储工作线程不可用、队列故障或已停机关闭。
    Unavailable(String),
}

impl fmt::Display for ControlStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(msg) => write!(f, "控制面记录冲突：{msg}"),
            Self::NotFound(msg) => write!(f, "控制面记录不存在：{msg}"),
            Self::InvalidInput(msg) => write!(f, "控制面存储参数无效：{msg}"),
            Self::Unavailable(msg) => write!(f, "控制面存储不可用：{msg}"),
        }
    }
}

impl std::error::Error for ControlStoreError {}

impl From<ControlStoreError> for ContractErrorCategory {
    fn from(err: ControlStoreError) -> Self {
        Self::from(&err)
    }
}

impl From<&ControlStoreError> for ContractErrorCategory {
    fn from(err: &ControlStoreError) -> Self {
        match err {
            ControlStoreError::AlreadyExists(_)
            | ControlStoreError::NotFound(_)
            | ControlStoreError::InvalidInput(_) => Self::InvalidRequest,
            ControlStoreError::Unavailable(_) => Self::InternalUnavailable,
        }
    }
}

/// 校验 [`WorkspaceRecord`] 的必填字段非空白（供各实现保持一致校验）。
///
/// # Errors
///
/// 当 `workspace_id`、`canonical_path` 或 `display_name` 为空或纯空白时返回 [`ControlStoreError::InvalidInput`]。
pub fn validate_workspace_record(record: &WorkspaceRecord) -> Result<(), ControlStoreError> {
    if record.workspace_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "workspace_id 不能为空".to_owned(),
        ));
    }
    if record.canonical_path.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "canonical_path 不能为空".to_owned(),
        ));
    }
    if record.display_name.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "display_name 不能为空".to_owned(),
        ));
    }
    Ok(())
}

/// 校验 [`SessionRecord`] 的必填字段非空白（供各实现保持一致校验）。
///
/// # Errors
///
/// 当 `session_id`、`workspace_id` 或 `harness_id` 为空或纯空白时返回 [`ControlStoreError::InvalidInput`]。
pub fn validate_session_record(record: &SessionRecord) -> Result<(), ControlStoreError> {
    if record.session_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "session_id 不能为空".to_owned(),
        ));
    }
    if record.workspace_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "workspace_id 不能为空".to_owned(),
        ));
    }
    if record.harness_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "harness_id 不能为空".to_owned(),
        ));
    }
    Ok(())
}

/// 核心控制面持久层窄端口。
pub trait ControlStore: Send + Sync {
    /// 读取当前控制面存储就绪与结构版本状态。
    ///
    /// # Errors
    ///
    /// 存储工作线程不可用或已停机时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory>;

    /// 幂等登记工作区记录。
    ///
    /// - 若相同 `canonical_path` 已登记：直接返回已有工作区记录；
    /// - 若同 `workspace_id` 已存在但绑定不同 `canonical_path`：返回 [`ControlStoreError::AlreadyExists`]。
    ///
    /// # Errors
    ///
    /// 必填字段空白返回 [`ControlStoreError::InvalidInput`]，冲突返回 [`ControlStoreError::AlreadyExists`]。
    fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError>;

    /// 按 `workspace_id` 查询工作区记录。
    ///
    /// # Errors
    ///
    /// 查询不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError>;

    /// 查询全部已登记工作区（按 `created_at_ms` 升序、`workspace_id` 升序排列）。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError>;

    /// 创建主会话记录（要求目标 `workspace_id` 已存在）。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ControlStoreError::InvalidInput`]，工作区不存在返回 [`ControlStoreError::NotFound`]，
    /// `session_id` 已存在返回 [`ControlStoreError::AlreadyExists`]。
    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError>;

    /// 按 `session_id` 查询主会话记录。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError>;

    /// 查询主会话列表（按 `updated_at_ms` 倒序、`session_id` 升序排列）。
    ///
    /// 当 `include_archived == false` 时仅返回未归档会话。
    ///
    /// # Errors
    ///
    /// 存储不可用或停机时返回 [`ControlStoreError::Unavailable`]。
    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError>;

    /// 更新指定主会话的展示标题与最近更新时间。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError>;

    /// 为指定主会话绑定下行 Harness 返回的原生会话标识并更新时间戳。
    ///
    /// # Errors
    ///
    /// `session_id` 或 `native_session_id` 空白返回 [`ControlStoreError::InvalidInput`]，
    /// 会话不存在返回 [`ControlStoreError::NotFound`]。
    fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError>;
}

#[derive(Debug)]
struct MemoryState {
    schema_version: u32,
    workspaces_by_id: BTreeMap<String, WorkspaceRecord>,
    workspace_id_by_path: BTreeMap<String, String>,
    sessions_by_id: BTreeMap<String, SessionRecord>,
}

/// 线程安全、零磁盘 I/O 的纯内存 [`ControlStore`] 参考实现。
#[derive(Debug)]
pub struct InMemoryControlStore {
    state: Mutex<MemoryState>,
}

impl Default for InMemoryControlStore {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryControlStore {
    /// 构造默认结构版本为 `1` 的纯内存控制面存储。
    #[must_use]
    pub const fn new() -> Self {
        Self::with_schema_version(1)
    }

    /// 以指定结构版本号构造纯内存控制面存储。
    #[must_use]
    pub const fn with_schema_version(schema_version: u32) -> Self {
        Self {
            state: Mutex::new(MemoryState {
                schema_version,
                workspaces_by_id: BTreeMap::new(),
                workspace_id_by_path: BTreeMap::new(),
                sessions_by_id: BTreeMap::new(),
            }),
        }
    }
}

impl ControlStore for InMemoryControlStore {
    fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(StoreReadiness {
            schema_version: guard.schema_version,
        })
    }

    fn register_workspace(
        &self,
        record: WorkspaceRecord,
    ) -> Result<WorkspaceRecord, ControlStoreError> {
        validate_workspace_record(&record)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;

        if let Some(existing) = guard.workspaces_by_id.get(&record.workspace_id) {
            if existing.canonical_path == record.canonical_path {
                return Ok(existing.clone());
            }
            return Err(ControlStoreError::AlreadyExists(format!(
                "workspace_id={} 已绑定其他路径",
                record.workspace_id
            )));
        }

        if let Some(existing_id) = guard.workspace_id_by_path.get(&record.canonical_path)
            && let Some(existing) = guard.workspaces_by_id.get(existing_id)
        {
            return Ok(existing.clone());
        }

        guard
            .workspace_id_by_path
            .insert(record.canonical_path.clone(), record.workspace_id.clone());
        guard
            .workspaces_by_id
            .insert(record.workspace_id.clone(), record.clone());
        Ok(record)
    }

    fn get_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard.workspaces_by_id.get(workspace_id).cloned())
    }

    fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let mut rows: Vec<WorkspaceRecord> = guard.workspaces_by_id.values().cloned().collect();
        rows.sort_by(|a, b| {
            a.created_at_ms
                .cmp(&b.created_at_ms)
                .then_with(|| a.workspace_id.cmp(&b.workspace_id))
        });
        Ok(rows)
    }

    fn create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError> {
        validate_session_record(&record)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;

        if !guard.workspaces_by_id.contains_key(&record.workspace_id) {
            return Err(ControlStoreError::NotFound(format!(
                "workspace_id={} 不存在",
                record.workspace_id
            )));
        }
        if guard.sessions_by_id.contains_key(&record.session_id) {
            return Err(ControlStoreError::AlreadyExists(format!(
                "session_id={} 已存在",
                record.session_id
            )));
        }

        guard
            .sessions_by_id
            .insert(record.session_id.clone(), record.clone());
        Ok(record)
    }

    fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard.sessions_by_id.get(session_id).cloned())
    }

    fn list_sessions(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let mut rows: Vec<SessionRecord> = guard
            .sessions_by_id
            .values()
            .filter(|row| include_archived || !row.archived)
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        Ok(rows)
    }

    fn update_session_title(
        &self,
        session_id: &str,
        title: Option<String>,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let row = guard.sessions_by_id.get_mut(session_id).ok_or_else(|| {
            ControlStoreError::NotFound(format!("session_id={session_id} 不存在"))
        })?;
        row.title = title;
        row.updated_at_ms = updated_at_ms;
        Ok(row.clone())
    }

    fn bind_native_session_id(
        &self,
        session_id: &str,
        native_session_id: &str,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        if native_session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "native_session_id 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let row = guard.sessions_by_id.get_mut(session_id).ok_or_else(|| {
            ControlStoreError::NotFound(format!("session_id={session_id} 不存在"))
        })?;
        row.native_session_id = Some(native_session_id.to_owned());
        row.updated_at_ms = updated_at_ms;
        Ok(row.clone())
    }
}
