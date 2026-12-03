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

/// 持久级指令幂等查询结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PersistentIdempotencyLookup {
    /// 目标 `(client_id, request_id)` 不存在或已过期淘汰，允许作为新请求执行。
    Fresh,
    /// 同键同参数命中，返回已持久化的 `CommandOutcome` JSON。
    Replay(String),
    /// 同键异参冲突，必须拒绝。
    Conflict,
}

/// 持久级指令幂等存储条目。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersistentIdempotencyEntry {
    /// 权威客户端标识。
    pub client_id: String,
    /// 客户端请求幂等标识。
    pub request_id: String,
    /// 规范化载荷 SHA-256 十六进制指纹。
    pub fingerprint: String,
    /// 序列化后的 `CommandOutcome` JSON 文本。
    pub outcome_json: String,
    /// 写入时间戳（Unix 毫秒）。
    pub created_at_ms: i64,
}

/// 权限审批操作来源通道分类（用于脱敏最小审计）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApprovalSourceChannel {
    /// 桌面工作台进程内通道。
    InProcess,
    /// 本机授权管理/Owner IPC 通道。
    LocalOwnerIpc,
    /// 免配证书远程 WSS 通道。
    RemoteWss,
}

impl ApprovalSourceChannel {
    /// 编码为控制面库统一存储的字符串表示。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in_process",
            Self::LocalOwnerIpc => "local_owner_ipc",
            Self::RemoteWss => "remote_wss",
        }
    }

    /// 从存储字符串解析来源通道枚举。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "in_process" => Some(Self::InProcess),
            "local_owner_ipc" => Some(Self::LocalOwnerIpc),
            "remote_wss" => Some(Self::RemoteWss),
            _ => None,
        }
    }
}

/// 权限审批审计裁决分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApprovalAuditDecision {
    /// 已持久化提议裁决，等待提交结果。
    Prepared,
    /// 选定了某个候选 `optionId`。
    Selected,
    /// 取消或失败关闭。
    Cancelled,
}

impl ApprovalAuditDecision {
    /// 编码为控制面库统一存储的字符串表示。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Selected => "selected",
            Self::Cancelled => "cancelled",
        }
    }

    /// 从存储字符串解析审批裁决枚举。
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "prepared" => Some(Self::Prepared),
            "selected" => Some(Self::Selected),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// 严格权限审批最小来源审计记录（严禁包含提示词、工具参数、工具输出或敏感密钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalAuditRecord {
    /// 目标会话标识。
    pub session_id: String,
    /// 可选关联子 Agent 会话标识（根主会话审批为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 权限审批唯一标识（与 `session_id` 共同构成唯一约束）。
    pub approval_id: String,
    /// 审批审计裁决状态。
    pub decision: ApprovalAuditDecision,
    /// `Prepared` 时为提议的 `optionId`（`None` 表示本地取消），`Selected` 时为选定的 `optionId`。
    pub selected_option_id: Option<String>,
    /// 裁决来源通道分类。
    pub source_channel: ApprovalSourceChannel,
    /// 脱敏来源主体标识（如 `"local:owner"`、`"device:<device_id>"`）。
    pub source_actor: String,
    /// 裁决时间戳（Unix 毫秒）。
    pub decided_at_ms: i64,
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

/// 校验 [`PersistentIdempotencyEntry`] 的必填字段非空白（供各实现保持一致校验）。
///
/// # Errors
///
/// 当 `client_id`、`request_id`、`fingerprint` 或 `outcome_json` 为空白时返回 [`ControlStoreError::InvalidInput`]。
pub fn validate_persistent_idempotency_entry(
    entry: &PersistentIdempotencyEntry,
) -> Result<(), ControlStoreError> {
    if entry.client_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "client_id 不能为空".to_owned(),
        ));
    }
    if entry.request_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "request_id 不能为空".to_owned(),
        ));
    }
    if entry.fingerprint.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "fingerprint 不能为空".to_owned(),
        ));
    }
    if entry.outcome_json.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "outcome_json 不能为空".to_owned(),
        ));
    }
    Ok(())
}

/// 校验审批审计记录的复合标识。
///
/// # Errors
///
/// 任一标识为空或纯空白时返回 [`ControlStoreError::InvalidInput`]。
pub fn validate_approval_audit_ids(
    session_id: &str,
    approval_id: &str,
) -> Result<(), ControlStoreError> {
    if session_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "session_id 不能为空".to_owned(),
        ));
    }
    if approval_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "approval_id 不能为空".to_owned(),
        ));
    }
    Ok(())
}

/// 校验 [`ApprovalAuditRecord`] 的必填字段及裁决一致性（供各实现保持一致校验）。
///
/// # Errors
///
/// 必填字段为空、`Selected` 缺少选项或 `Prepared`/`Selected` 提供空白选项时返回 [`ControlStoreError::InvalidInput`]。
pub fn validate_approval_audit_record(
    record: &ApprovalAuditRecord,
) -> Result<(), ControlStoreError> {
    validate_approval_audit_ids(&record.session_id, &record.approval_id)?;
    if record
        .subagent_session_id
        .as_deref()
        .is_some_and(|id| id.trim().is_empty())
    {
        return Err(ControlStoreError::InvalidInput(
            "subagent_session_id 不能为空白".to_owned(),
        ));
    }
    if record.source_actor.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "source_actor 不能为空".to_owned(),
        ));
    }
    match record.decision {
        ApprovalAuditDecision::Prepared => {
            if record
                .selected_option_id
                .as_deref()
                .is_some_and(|option| option.trim().is_empty())
            {
                return Err(ControlStoreError::InvalidInput(
                    "Prepared 审批审计的 selected_option_id 不能为空白".to_owned(),
                ));
            }
        }
        ApprovalAuditDecision::Selected => {
            if record
                .selected_option_id
                .as_deref()
                .is_none_or(|opt| opt.trim().is_empty())
            {
                return Err(ControlStoreError::InvalidInput(
                    "Selected 审批审计必须提供非空 selected_option_id".to_owned(),
                ));
            }
        }
        ApprovalAuditDecision::Cancelled => {}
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

    /// 在指定窗口内查询持久级命令幂等状态（超出 `window_ms` 的过期条目视作已淘汰并返回 `Fresh`）。
    ///
    /// # Errors
    ///
    /// 参数空白或窗口非法返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError>;

    /// 持久化一条已完成的命令幂等记录，并按 `prune_before_ms` 与单客户端 `max_per_client` 上限静默淘汰旧记录。
    ///
    /// # Errors
    ///
    /// - 参数空白返回 [`ControlStoreError::InvalidInput`]；
    /// - 窗口内存在同 `(client_id, request_id)` 但不同 `fingerprint` 碰撞时返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn record_persistent_idempotency(
        &self,
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError>;

    /// 原子记录权限审批最小来源审计（同 `(session_id, approval_id)` 重复写入必须拒绝）。
    ///
    /// # Errors
    ///
    /// - 参数空白或裁决不一致返回 [`ControlStoreError::InvalidInput`]；
    /// - 同 `(session_id, approval_id)` 已存在返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn record_approval_audit(&self, record: ApprovalAuditRecord) -> Result<(), ControlStoreError>;

    /// 原子终结 `Prepared` 记录。已提交且有提议选项时选定该选项，其余情况记为取消并清除选项。
    /// 保留原有审计来源及时间戳。
    ///
    /// # Errors
    ///
    /// - 标识空白返回 [`ControlStoreError::InvalidInput`]；
    /// - 记录不存在返回 [`ControlStoreError::NotFound`]；
    /// - 记录已经终结返回 [`ControlStoreError::AlreadyExists`]；
    /// - 存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError>;

    /// 按 `decided_at_ms` 升序查询指定会话全部审批来源审计记录。
    ///
    /// # Errors
    ///
    /// 会话标识空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError>;
}

#[derive(Debug)]
struct MemoryState {
    schema_version: u32,
    workspaces_by_id: BTreeMap<String, WorkspaceRecord>,
    workspace_id_by_path: BTreeMap<String, String>,
    sessions_by_id: BTreeMap<String, SessionRecord>,
    idempotency: BTreeMap<(String, String), PersistentIdempotencyEntry>,
    approval_audits: Vec<(u64, ApprovalAuditRecord)>,
    next_audit_id: u64,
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
    /// 构造默认结构版本为 `3` 的纯内存控制面存储（与 `control.db` v3 契约对齐）。
    #[must_use]
    pub const fn new() -> Self {
        Self::with_schema_version(3)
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
                idempotency: BTreeMap::new(),
                approval_audits: Vec::new(),
                next_audit_id: 1,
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

    fn check_persistent_idempotency(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        window_ms: i64,
    ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
        if client_id.trim().is_empty()
            || request_id.trim().is_empty()
            || fingerprint.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "client_id / request_id / fingerprint 不能为空".to_owned(),
            ));
        }
        if window_ms <= 0 {
            return Err(ControlStoreError::InvalidInput(
                "window_ms 必须大于 0".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let key = (client_id.to_owned(), request_id.to_owned());
        let Some(existing) = guard.idempotency.get(&key).cloned() else {
            return Ok(PersistentIdempotencyLookup::Fresh);
        };
        if now_ms.saturating_sub(existing.created_at_ms) >= window_ms {
            guard.idempotency.remove(&key);
            return Ok(PersistentIdempotencyLookup::Fresh);
        }
        if existing.fingerprint == fingerprint {
            Ok(PersistentIdempotencyLookup::Replay(existing.outcome_json))
        } else {
            Ok(PersistentIdempotencyLookup::Conflict)
        }
    }

    fn record_persistent_idempotency(
        &self,
        entry: PersistentIdempotencyEntry,
        max_per_client: usize,
        prune_before_ms: i64,
    ) -> Result<(), ControlStoreError> {
        validate_persistent_idempotency_entry(&entry)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;

        // 1. 按时间窗口淘汰过期记录。
        guard
            .idempotency
            .retain(|_, existing| existing.created_at_ms > prune_before_ms);

        // 2. 若窗口内已存在同键记录，同指纹幂等覆盖，异指纹拒绝冲突。
        let key = (entry.client_id.clone(), entry.request_id.clone());
        if let Some(existing) = guard.idempotency.get(&key)
            && existing.fingerprint != entry.fingerprint
        {
            return Err(ControlStoreError::AlreadyExists(format!(
                "client_id={} request_id={} 指纹冲突",
                entry.client_id, entry.request_id
            )));
        }

        let client_id = entry.client_id.clone();
        guard.idempotency.insert(key, entry);

        // 3. 按单客户端条数上限淘汰最旧条目。
        let cap = max_per_client.max(1);
        let mut client_entries: Vec<(i64, String)> = guard
            .idempotency
            .iter()
            .filter(|((cid, _), _)| cid == &client_id)
            .map(|((_, rid), item)| (item.created_at_ms, rid.clone()))
            .collect();
        if client_entries.len() > cap {
            client_entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let remove_count = client_entries.len() - cap;
            for (_, rid) in client_entries.into_iter().take(remove_count) {
                guard.idempotency.remove(&(client_id.clone(), rid));
            }
        }
        Ok(())
    }

    fn record_approval_audit(&self, record: ApprovalAuditRecord) -> Result<(), ControlStoreError> {
        validate_approval_audit_record(&record)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        if guard.approval_audits.iter().any(|(_, existing)| {
            existing.session_id == record.session_id && existing.approval_id == record.approval_id
        }) {
            return Err(ControlStoreError::AlreadyExists(format!(
                "session_id={} approval_id={} 审计记录已存在",
                record.session_id, record.approval_id
            )));
        }
        let audit_id = guard.next_audit_id;
        guard.next_audit_id = guard.next_audit_id.saturating_add(1);
        guard.approval_audits.push((audit_id, record));
        Ok(())
    }

    fn finalize_approval_audit(
        &self,
        session_id: &str,
        approval_id: &str,
        committed: bool,
    ) -> Result<(), ControlStoreError> {
        validate_approval_audit_ids(session_id, approval_id)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let (_, record) = guard
            .approval_audits
            .iter_mut()
            .find(|(_, record)| {
                record.session_id == session_id && record.approval_id == approval_id
            })
            .ok_or_else(|| {
                ControlStoreError::NotFound(format!(
                    "session_id={session_id} approval_id={approval_id} 审计记录不存在"
                ))
            })?;
        if record.decision != ApprovalAuditDecision::Prepared {
            return Err(ControlStoreError::AlreadyExists(format!(
                "session_id={session_id} approval_id={approval_id} 审计记录已终结"
            )));
        }
        record.decision = if committed && record.selected_option_id.is_some() {
            ApprovalAuditDecision::Selected
        } else {
            record.selected_option_id = None;
            ApprovalAuditDecision::Cancelled
        };
        Ok(())
    }

    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let mut rows: Vec<(u64, ApprovalAuditRecord)> = guard
            .approval_audits
            .iter()
            .filter(|(_, r)| r.session_id == session_id)
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            a.1.decided_at_ms
                .cmp(&b.1.decided_at_ms)
                .then_with(|| a.0.cmp(&b.0))
        });
        Ok(rows.into_iter().map(|(_, r)| r).collect())
    }
}
