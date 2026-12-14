//! 控制库持久化记录、事务输入与存储约束。
pub use crate::receipt::Receipt;
use auriga_protocol::ContractErrorCategory;
use std::fmt;

impl fmt::Debug for WorkspaceRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WorkspaceRecord(..)")
    }
}
impl fmt::Debug for PairedDeviceWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairedDeviceWrite(..)")
    }
}
impl fmt::Debug for PairedDeviceRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairedDeviceRecord(..)")
    }
}
impl fmt::Debug for PersistentIdempotencyEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PersistentIdempotencyEntry(..)")
    }
}

/// 控制面持久存储健康与迁移就绪状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreReadiness {
    /// 当前已应用的 `control.db` 结构版本号（`PRAGMA user_version`）。
    pub schema_version: u32,
}

/// 宿主持久化节点权威身份记录（`control.db` `node_identity` 单例表）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeIdentityRecord {
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 节点身份密钥指纹（与本机 `node_key.anchor` 对齐）。
    pub identity_fingerprint: String,
    /// 首次创建时间（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 最近跨机或重置轮转时间戳（Unix 毫秒）。
    pub rotated_at_ms: Option<i64>,
}

/// 信任账本设备配对或重配对写入请求（落盘前原子分配代际并回调签名）。
#[derive(Clone, Eq, PartialEq)]
pub struct PairedDeviceWrite {
    /// 设备标识。
    pub device_id: String,
    /// 登记角色（`"client"` / `"notifier"`）。
    pub role: String,
    /// 标准 Base64 编码的设备 SPKI 公钥。
    pub public_key_b64: String,
    /// 可选推送目标标识（仅 `"notifier"` 角色使用）。
    pub push_target_id: Option<String>,
    /// 更新时间戳（Unix 毫秒）。
    pub updated_at_ms: i64,
}

/// 在存储事务内获得确定性 `next_auth_generation` 后同步签署 `record_signature` 的对象安全回调。
pub type TrustRecordSignFn = Box<dyn FnOnce(u64) -> Result<String, ControlStoreError> + Send>;

/// 校验 [`PairedDeviceWrite`] 的必填字段与合法角色（供各实现保持一致校验）。
///
/// # Errors
///
/// `device_id`、`public_key_b64` 空白或 `role` 非 `"client"` / `"notifier"` 时返回 [`ControlStoreError::InvalidInput`]。
pub(crate) fn validate_paired_device_write(
    write: &PairedDeviceWrite,
) -> Result<(), ControlStoreError> {
    if write.device_id.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "device_id 不能为空".to_owned(),
        ));
    }
    if write.role != "client" && write.role != "notifier" {
        return Err(ControlStoreError::InvalidInput(format!(
            "非法设备角色：{}",
            write.role
        )));
    }
    if write.public_key_b64.trim().is_empty() {
        return Err(ControlStoreError::InvalidInput(
            "public_key_b64 不能为空".to_owned(),
        ));
    }
    if write
        .push_target_id
        .as_deref()
        .is_some_and(|id| id.trim().is_empty())
    {
        return Err(ControlStoreError::InvalidInput(
            "push_target_id 不能为空白".to_owned(),
        ));
    }
    Ok(())
}

/// 信任账本中持久化的已配对设备记录（`control.db` `paired_devices` 表）。
#[derive(Clone, Eq, PartialEq)]
pub struct PairedDeviceRecord {
    /// 设备标识。
    pub device_id: String,
    /// 登记角色（`"client"` / `"notifier"`）。
    pub role: String,
    /// 设备公钥 Base64 编码。
    pub public_key_b64: String,
    /// 当前认证代际。
    pub auth_generation: u64,
    /// 是否已撤销。
    pub revoked: bool,
    /// 可选推送目标标识。
    pub push_target_id: Option<String>,
    /// 可选节点密钥签名。
    pub record_signature: Option<String>,
    /// 最近更新时间戳（Unix 毫秒）。
    pub updated_at_ms: i64,
}

/// 持久化推送目标绑定记录（`control.db` `push_targets` 表，v5 引入；`Debug` 强制脱敏敏感字段）。
#[derive(Clone, Eq, PartialEq)]
pub struct PushTargetRecord {
    /// 绑定所属移动客户端设备标识（主键，强制匹配 `RemoteClient` 的 `device_id`）。
    pub client_device_id: String,
    /// 委托接收该客户端加密摘要的中继设备标识（须为未撤销 `"notifier"`）。
    pub notifier_device_id: String,
    /// 宿主生成的随机不透明推送路由标识（`pt_<32 位小写十六进制>`，全局唯一）。
    pub push_target_id: String,
    /// 标准 Base64 编码的 65 字节未压缩 P-256 HPKE 通知公钥。
    pub hpke_public_key_b64: String,
    /// 绑定写入时客户端所处的认证代际（供启动与事务一致性核验）。
    pub auth_generation: u64,
    /// 节点身份密钥签发的标准 Base64 ES256 签名。
    pub record_signature: String,
    /// 最近更新时间戳（Unix 毫秒）。
    pub updated_at_ms: i64,
}

impl fmt::Debug for PushTargetRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushTargetRecord")
            .field("client_device_id", &self.client_device_id)
            .field("notifier_device_id", &self.notifier_device_id)
            .field("push_target_id", &"[REDACTED]")
            .field("hpke_public_key_b64", &"[REDACTED]")
            .field("auth_generation", &self.auth_generation)
            .field("record_signature", &"[REDACTED]")
            .field("updated_at_ms", &self.updated_at_ms)
            .finish()
    }
}

/// 校验 [`PushTargetRecord`] 的必填字段非空白且 `auth_generation > 0`。
///
/// # Errors
///
/// 任一必填字段为空白或 `auth_generation == 0` 时返回 [`ControlStoreError::InvalidInput`]。
pub(crate) fn validate_push_target_record(
    record: &PushTargetRecord,
) -> Result<(), ControlStoreError> {
    if record.client_device_id.trim().is_empty()
        || record.notifier_device_id.trim().is_empty()
        || record.push_target_id.trim().is_empty()
        || record.hpke_public_key_b64.trim().is_empty()
        || record.record_signature.trim().is_empty()
    {
        return Err(ControlStoreError::InvalidInput(
            "push_targets 必填字段不能为空".to_owned(),
        ));
    }
    if record.auth_generation == 0 {
        return Err(ControlStoreError::InvalidInput(
            "push_targets.auth_generation 必须大于 0".to_owned(),
        ));
    }
    Ok(())
}

/// `ControlStore::backup_online_to_path` 返回的在线导出数据库元信息。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ControlBackupMetadata {
    /// 源节点权威标识。
    pub node_id: String,
    /// 源节点身份密钥指纹。
    pub identity_fingerprint: String,
    /// 导出的 `control.db` 结构版本号。
    pub control_schema_version: u32,
    /// 导出的 SQLite 副本 SHA-256 十六进制摘要。
    pub control_db_sha256: String,
    /// 导出的 SQLite 副本字节长度。
    pub byte_len: u64,
}

/// 已登记的工作区实体记录。
#[derive(Clone, Eq, PartialEq)]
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

/// 已创建的主会话实体记录（自定义脱敏 `Debug` 隐匿会话标题与隔离目录路径原文）。
#[derive(Clone, Eq, PartialEq)]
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
    /// 关联的 Git 分支名（非 Git 仓库或未探测时为 `None`）。
    pub git_branch: Option<String>,
    /// 是否运行在独立的受管 Git Worktree 隔离目录中。
    pub is_worktree: bool,
    /// 脱敏展示路径或受管 Worktree 相对标识（`None` 表示非 Worktree）。
    pub worktree_path: Option<String>,
    /// 关联受管 Worktree 磁盘目录是否已被按需清理。
    pub worktree_cleaned: bool,
    /// 创建时间戳（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 最近更新时间戳（Unix 毫秒）。
    pub updated_at_ms: i64,
}

impl fmt::Debug for SessionRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionRecord")
            .field("session_id", &self.session_id)
            .field("workspace_id", &self.workspace_id)
            .field("harness_id", &self.harness_id)
            .field("native_session_id", &self.native_session_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("archived", &self.archived)
            .field("git_branch", &self.git_branch)
            .field("is_worktree", &self.is_worktree)
            .field(
                "worktree_path",
                &self.worktree_path.as_ref().map(|_| "[REDACTED]"),
            )
            .field("worktree_cleaned", &self.worktree_cleaned)
            .field("created_at_ms", &self.created_at_ms)
            .field("updated_at_ms", &self.updated_at_ms)
            .finish()
    }
}

/// 持久级指令幂等查询结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PersistentIdempotencyLookup {
    /// 目标 `(client_id, request_id)` 不存在或已过期淘汰，允许作为新请求执行。
    Fresh,
    /// 同键同参数命中，返回已持久化的精简回执。
    Replay(Receipt),
    /// 同键异参冲突，必须拒绝。
    Conflict,
}

/// 持久级指令幂等存储条目。
#[derive(Clone, Eq, PartialEq)]
pub struct PersistentIdempotencyEntry {
    /// 权威客户端标识。
    pub client_id: String,
    /// 客户端请求幂等标识。
    pub request_id: String,
    /// 规范化载荷 SHA-256 十六进制指纹。
    pub fingerprint: String,
    /// 封闭的命令结果。
    pub receipt: Receipt,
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

/// 控制面持久化端口统一错误语义（`InMemoryControlStore` 与宿主 `SqliteControlStore` 必须完全一致）。
#[derive(Clone, Eq, PartialEq)]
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

impl fmt::Debug for ControlStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl fmt::Display for ControlStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(_) => f.write_str("控制面记录冲突"),
            Self::NotFound(_) => f.write_str("控制面记录不存在"),
            Self::InvalidInput(_) => f.write_str("控制面存储参数无效"),
            Self::Unavailable(_) => f.write_str("控制面存储不可用"),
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
pub(crate) fn validate_workspace_record(record: &WorkspaceRecord) -> Result<(), ControlStoreError> {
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
pub(crate) fn validate_session_record(record: &SessionRecord) -> Result<(), ControlStoreError> {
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
/// 当 `client_id`、`request_id` 或 `fingerprint` 为空白时返回 [`ControlStoreError::InvalidInput`]。
pub(crate) fn validate_persistent_idempotency_entry(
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
    Ok(())
}

/// 校验审批审计记录的复合标识。
///
/// # Errors
///
/// 任一标识为空或纯空白时返回 [`ControlStoreError::InvalidInput`]。
pub(crate) fn validate_approval_audit_ids(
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
pub(crate) fn validate_approval_audit_record(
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
