//! 核心控制面数据库（`control.db`）存储端口（依赖反转边界）与纯内存参考实现。
//!
//! 领域模块通过本端口提交类型化原子变更与持久级记录，不直接耦合底层 SQLite 连接（见 ADR-0013）：
//! - 生产环境由 `auriga-node` 绑定专用单写线程与独占锁的 `SqliteControlStore` 实现注入；
//! - 控制面领域单测使用零磁盘 I/O 的 [`InMemoryControlStore`] 验证状态转换与语义一致性。

pub use super::receipt::Receipt;
#[cfg(any(test, feature = "test-support"))]
use std::collections::BTreeMap;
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
use std::path::Path;
#[cfg(any(test, feature = "test-support"))]
use std::sync::Mutex;
#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicU64, Ordering};

use auriga_protocol::{ContractErrorCategory, HostBackupCreatedResult};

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
#[cfg(any(test, feature = "test-support"))]
pub fn validate_paired_device_write(write: &PairedDeviceWrite) -> Result<(), ControlStoreError> {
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
#[allow(dead_code, reason = "仅由 auri 离线设备管理和控制库测试使用")]
pub fn validate_push_target_record(record: &PushTargetRecord) -> Result<(), ControlStoreError> {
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
    #[cfg(any(test, feature = "test-support"))]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProcess => "in_process",
            Self::LocalOwnerIpc => "local_owner_ipc",
            Self::RemoteWss => "remote_wss",
        }
    }

    /// 从存储字符串解析来源通道枚举。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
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
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    Selected,
    /// 取消或失败关闭。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    Cancelled,
}

impl ApprovalAuditDecision {
    /// 编码为控制面库统一存储的字符串表示。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Selected => "selected",
            Self::Cancelled => "cancelled",
        }
    }

    /// 从存储字符串解析审批裁决枚举。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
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
#[cfg(any(test, feature = "test-support"))]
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
#[cfg(any(test, feature = "test-support"))]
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
/// 当 `client_id`、`request_id` 或 `fingerprint` 为空白时返回 [`ControlStoreError::InvalidInput`]。
#[cfg(any(test, feature = "test-support"))]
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
    Ok(())
}

/// 校验审批审计记录的复合标识。
///
/// # Errors
///
/// 任一标识为空或纯空白时返回 [`ControlStoreError::InvalidInput`]。
#[cfg(any(test, feature = "test-support"))]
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
#[cfg(any(test, feature = "test-support"))]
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

    /// 返回当前存储实例的会话与工作区列表版本，供只读查询在本机复用。
    ///
    /// 任何可能改变列表内容或顺序的写入都必须在新结果可见前使旧版本失效。
    /// 此方法不做 I/O，无法保证版本有效时返回 `None`，调用方须重新读取。
    fn session_catalog_revision(&self) -> Option<u64> {
        None
    }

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

    /// 只读检查有效持久键，不等待控制库写线程。
    /// # Errors
    /// 键索引不可用时拒绝执行。
    fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError>;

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
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    fn list_approval_audits(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError>;

    /// 切换指定主会话归档标记并更新时间戳。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError>;

    /// 更新指定主会话的受管 Worktree 清理标记（`worktree_cleaned`）并刷新更新时间。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，会话不存在返回 [`ControlStoreError::NotFound`]。
    fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
        updated_at_ms: i64,
    ) -> Result<SessionRecord, ControlStoreError>;

    /// 从 `sessions` 表硬删除指定主会话记录（保留脱敏 `approval_audit` 最小审计）；存在并删除返回 `true`，不存在返回 `false`。
    ///
    /// # Errors
    ///
    /// `session_id` 空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError>;

    /// 按 `(workspace_id, harness_id, native_session_id)` 检索已绑定的逻辑主会话记录。
    ///
    /// # Errors
    ///
    /// 参数空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError>;

    /// 读取或首次初始化持久化节点身份记录（单例 `singleton = 1`）。
    ///
    /// # Errors
    ///
    /// 默认标识或指纹空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError>;

    /// 在单事务内旋转节点权威身份并彻底清空旧 `paired_devices` 记录（见 ADR-0016）。
    ///
    /// # Errors
    ///
    /// 新标识或指纹空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError>;

    /// 写入或更新一条已配对设备记录（供双轨一致性验证与恢复测试）。
    ///
    /// # Errors
    ///
    /// 设备标识或角色空白返回 [`ControlStoreError::InvalidInput`]，存储不可用返回 [`ControlStoreError::Unavailable`]。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError>;

    /// 列出全部已配对设备记录（按 `device_id` 升序）。
    ///
    /// # Errors
    ///
    /// 存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError>;

    /// 在单事务内原子批准或重配对设备：读取旧代际计算 `next_auth_generation`、重置 `revoked = false`，
    /// 调用 `sign_fn(next_auth_generation)` 生成节点签名后落盘；若 `sign_fn` 失败则整笔回滚。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ControlStoreError::InvalidInput`]，存储不可用或回调失败返回相应 [`ControlStoreError`]。
    fn approve_or_repair_device_record(
        &self,
        write: PairedDeviceWrite,
        sign_fn: TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError>;

    /// 在单事务内原子撤销指定已配对且未撤销设备：推进 `auth_generation + 1`、置 `revoked = true`，
    /// 调用 `sign_fn(next_auth_generation)` 更新节点签名并落盘；若设备不存在或已撤销则返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// `device_id` 空白返回 [`ControlStoreError::InvalidInput`]，存储不可用或回调失败返回相应 [`ControlStoreError`]。
    fn revoke_paired_device_record(
        &self,
        device_id: &str,
        updated_at_ms: i64,
        sign_fn: TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError>;

    /// 在运行期单写线程通过在线备份导出一致 `control.db` 副本至目标隔离文件并返回元数据。
    ///
    /// # Errors
    ///
    /// 目标路径非法/碰撞返回 [`ControlStoreError::InvalidInput`]，无磁盘能力或备份失败返回 [`ControlStoreError::Unavailable`]。
    fn backup_online_to_path(
        &self,
        dest_sqlite_path: &Path,
    ) -> Result<ControlBackupMetadata, ControlStoreError>;

    /// 在单事务内登记或覆盖指定客户端的 HPKE 推送目标绑定（事务内强校验 `client` 未撤销且代际匹配、`notifier` 存在且未撤销）。
    ///
    /// # Errors
    ///
    /// 字段非法或 `push_target_id` 碰撞返回 [`ControlStoreError::InvalidInput`] / [`ControlStoreError::AlreadyExists`]，
    /// 设备不存在或已撤销返回 [`ControlStoreError::NotFound`] / [`ControlStoreError::InvalidInput`]。
    fn upsert_push_target_record(
        &self,
        record: PushTargetRecord,
    ) -> Result<PushTargetRecord, ControlStoreError>;

    /// 按移动客户端设备标识注销其推送目标绑定；若原先存在记录则返回被删除的原 `push_target_id`。
    ///
    /// # Errors
    ///
    /// `client_device_id` 空白返回 [`ControlStoreError::InvalidInput`]。
    fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError>;

    /// 列出全部持久化的推送目标绑定记录（含完整 `record_signature` 供启动验签，按 `client_device_id` 升序）。
    ///
    /// # Errors
    ///
    /// 存储不可用返回 [`ControlStoreError::Unavailable`]。
    fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError>;
}

/// 控制面向宿主注入的“在线一致性备份封包”窄端口（确保 `HostBackupCreate` IPC 产出完整 `AURIGABK\x00\x01` 封包）。
pub trait HostBackupPort: Send + Sync {
    /// 将当前宿主运行期 `control.db` 在线导出并打包为完整自包含封包写至 `output_path`。
    ///
    /// # Errors
    ///
    /// 目标路径为空、碰撞或越界返回 `InvalidRequest`；底层导出或写盘失败返回 `InternalUnavailable`。
    fn create_consistent_backup(
        &self,
        output_path: &str,
    ) -> Result<HostBackupCreatedResult, ContractErrorCategory>;
}

/// 空宿主备份端口（纯内存控制面单测默认使用）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHostBackupPort;

impl HostBackupPort for NoopHostBackupPort {
    fn create_consistent_backup(
        &self,
        _output_path: &str,
    ) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }
}

#[derive(Debug)]
#[cfg(any(test, feature = "test-support"))]
struct MemoryState {
    schema_version: u32,
    workspaces_by_id: BTreeMap<String, WorkspaceRecord>,
    workspace_id_by_path: BTreeMap<String, String>,
    sessions_by_id: BTreeMap<String, SessionRecord>,
    idempotency: BTreeMap<(String, String), PersistentIdempotencyEntry>,
    approval_audits: Vec<(u64, ApprovalAuditRecord)>,
    next_audit_id: u64,
    node_identity: Option<NodeIdentityRecord>,
    paired_devices: BTreeMap<String, PairedDeviceRecord>,
    push_targets: BTreeMap<String, PushTargetRecord>,
}

/// 线程安全、零磁盘 I/O 的纯内存 [`ControlStore`] 参考实现。
#[derive(Debug)]
#[cfg(any(test, feature = "test-support"))]
pub struct InMemoryControlStore {
    #[cfg(test)]
    pub(crate) create_gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    state: Mutex<MemoryState>,
    catalog_revision: AtomicU64,
}

#[cfg(any(test, feature = "test-support"))]
impl Default for InMemoryControlStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl InMemoryControlStore {
    /// 构造与当前控制库结构版本一致的内存存储。
    #[must_use]
    pub const fn new() -> Self {
        Self::with_schema_version(9)
    }

    /// 以指定结构版本号构造纯内存控制面存储。
    #[must_use]
    pub const fn with_schema_version(schema_version: u32) -> Self {
        Self {
            #[cfg(test)]
            create_gate: Mutex::new(None),
            catalog_revision: AtomicU64::new(0),
            state: Mutex::new(MemoryState {
                schema_version,
                workspaces_by_id: BTreeMap::new(),
                workspace_id_by_path: BTreeMap::new(),
                sessions_by_id: BTreeMap::new(),
                idempotency: BTreeMap::new(),
                approval_audits: Vec::new(),
                next_audit_id: 1,
                node_identity: None,
                paired_devices: BTreeMap::new(),
                push_targets: BTreeMap::new(),
            }),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl ControlStore for InMemoryControlStore {
    fn session_catalog_revision(&self) -> Option<u64> {
        (!self.state.is_poisoned()).then(|| self.catalog_revision.load(Ordering::Acquire))
    }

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
        self.catalog_revision.fetch_add(1, Ordering::Release);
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
        #[cfg(test)]
        if let Some(gate) = self.create_gate.lock().unwrap().take() {
            gate.recv_timeout(std::time::Duration::from_secs(15))
                .unwrap();
        }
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
        if let Some(ref native_id) = record.native_session_id
            && !native_id.trim().is_empty()
            && guard.sessions_by_id.values().any(|existing| {
                existing.workspace_id == record.workspace_id
                    && existing.harness_id == record.harness_id
                    && existing.native_session_id.as_deref() == Some(native_id.as_str())
            })
        {
            return Err(ControlStoreError::AlreadyExists(format!(
                "原生会话 ({}, {}, {}) 已绑定其他逻辑会话",
                record.workspace_id, record.harness_id, native_id
            )));
        }

        guard
            .sessions_by_id
            .insert(record.session_id.clone(), record.clone());
        self.catalog_revision.fetch_add(1, Ordering::Release);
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
        self.catalog_revision.fetch_add(1, Ordering::Release);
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
        let Some(existing_target) = guard.sessions_by_id.get(session_id) else {
            return Err(ControlStoreError::NotFound(format!(
                "session_id={session_id} 不存在"
            )));
        };
        let target_ws = existing_target.workspace_id.clone();
        let target_harness = existing_target.harness_id.clone();
        if guard.sessions_by_id.values().any(|other| {
            other.session_id != session_id
                && other.workspace_id == target_ws
                && other.harness_id == target_harness
                && other.native_session_id.as_deref() == Some(native_session_id)
        }) {
            return Err(ControlStoreError::AlreadyExists(format!(
                "原生会话 ({target_ws}, {target_harness}, {native_session_id}) 已绑定其他逻辑会话"
            )));
        }
        let row = guard.sessions_by_id.get_mut(session_id).ok_or_else(|| {
            ControlStoreError::NotFound(format!("session_id={session_id} 不存在"))
        })?;
        row.native_session_id = Some(native_session_id.to_owned());
        row.updated_at_ms = updated_at_ms;
        self.catalog_revision.fetch_add(1, Ordering::Release);
        Ok(row.clone())
    }

    fn has_persistent_key(
        &self,
        client: &str,
        request: &str,
        now: i64,
        window: i64,
    ) -> Result<bool, ControlStoreError> {
        let state = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".into()))?;
        Ok(state
            .idempotency
            .get(&(client.into(), request.into()))
            .is_some_and(|r| now.saturating_sub(r.created_at_ms) < window))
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
            Ok(PersistentIdempotencyLookup::Replay(existing.receipt))
        } else if existing.fingerprint.split(':').next() == fingerprint.split(':').next() {
            Ok(PersistentIdempotencyLookup::Replay(Receipt::Unavailable))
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
        if let Some(existing) = guard.idempotency.get(&key) {
            if existing.fingerprint == entry.fingerprint && existing.receipt == entry.receipt {
                return Ok(());
            }
            return Err(ControlStoreError::AlreadyExists("回执冲突".into()));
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

    fn set_session_archived(
        &self,
        session_id: &str,
        archived: bool,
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
        row.archived = archived;
        row.updated_at_ms = updated_at_ms;
        self.catalog_revision.fetch_add(1, Ordering::Release);
        Ok(row.clone())
    }

    fn mark_session_worktree_cleaned(
        &self,
        session_id: &str,
        cleaned: bool,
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
        row.worktree_cleaned = cleaned;
        row.updated_at_ms = updated_at_ms;
        self.catalog_revision.fetch_add(1, Ordering::Release);
        Ok(row.clone())
    }

    fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
        if session_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "session_id 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let deleted = guard.sessions_by_id.remove(session_id).is_some();
        if deleted {
            self.catalog_revision.fetch_add(1, Ordering::Release);
        }
        Ok(deleted)
    }

    fn find_session_by_native_id(
        &self,
        workspace_id: &str,
        harness_id: &str,
        native_session_id: &str,
    ) -> Result<Option<SessionRecord>, ControlStoreError> {
        if workspace_id.trim().is_empty()
            || harness_id.trim().is_empty()
            || native_session_id.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "workspace_id / harness_id / native_session_id 不能为空".to_owned(),
            ));
        }
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard
            .sessions_by_id
            .values()
            .find(|s| {
                s.workspace_id == workspace_id
                    && s.harness_id == harness_id
                    && s.native_session_id.as_deref() == Some(native_session_id)
            })
            .cloned())
    }

    fn get_or_init_node_identity(
        &self,
        default_node_id: &str,
        default_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        if default_node_id.trim().is_empty() || default_fingerprint.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "node_id 与 identity_fingerprint 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        if let Some(existing) = &guard.node_identity {
            return Ok(existing.clone());
        }
        let created = NodeIdentityRecord {
            node_id: default_node_id.to_owned(),
            identity_fingerprint: default_fingerprint.to_owned(),
            created_at_ms: now_ms,
            rotated_at_ms: None,
        };
        guard.node_identity = Some(created.clone());
        Ok(created)
    }

    fn rotate_node_identity_and_clear_paired_devices(
        &self,
        new_node_id: &str,
        new_fingerprint: &str,
        now_ms: i64,
    ) -> Result<NodeIdentityRecord, ControlStoreError> {
        if new_node_id.trim().is_empty() || new_fingerprint.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "新 node_id 与 identity_fingerprint 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let created_at = guard
            .node_identity
            .as_ref()
            .map_or(now_ms, |prev| prev.created_at_ms);
        let updated = NodeIdentityRecord {
            node_id: new_node_id.to_owned(),
            identity_fingerprint: new_fingerprint.to_owned(),
            created_at_ms: created_at,
            rotated_at_ms: Some(now_ms),
        };
        guard.node_identity = Some(updated.clone());
        guard.paired_devices.clear();
        guard.idempotency.clear();
        guard.push_targets.clear();
        Ok(updated)
    }

    fn upsert_paired_device_record(
        &self,
        record: PairedDeviceRecord,
    ) -> Result<(), ControlStoreError> {
        if record.device_id.trim().is_empty()
            || record.role.trim().is_empty()
            || record.public_key_b64.trim().is_empty()
        {
            return Err(ControlStoreError::InvalidInput(
                "paired_devices 必填字段不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        guard
            .paired_devices
            .insert(record.device_id.clone(), record);
        Ok(())
    }

    fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard.paired_devices.values().cloned().collect())
    }

    fn approve_or_repair_device_record(
        &self,
        write: PairedDeviceWrite,
        sign_fn: TrustRecordSignFn,
    ) -> Result<PairedDeviceRecord, ControlStoreError> {
        validate_paired_device_write(&write)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let prev_gen = guard
            .paired_devices
            .get(&write.device_id)
            .map_or(0, |r| r.auth_generation);
        let next_gen = prev_gen
            .checked_add(1)
            .ok_or_else(|| ControlStoreError::InvalidInput("auth_generation 溢出".to_owned()))?;
        let sig = sign_fn(next_gen)?;
        if sig.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "record_signature 不能为空".to_owned(),
            ));
        }
        let record = PairedDeviceRecord {
            device_id: write.device_id.clone(),
            role: write.role.clone(),
            public_key_b64: write.public_key_b64,
            auth_generation: next_gen,
            revoked: false,
            push_target_id: write.push_target_id,
            record_signature: Some(sig),
            updated_at_ms: write.updated_at_ms,
        };
        guard
            .paired_devices
            .insert(write.device_id.clone(), record.clone());
        if write.role == "notifier" {
            guard.push_targets.remove(&write.device_id);
        } else {
            guard.push_targets.retain(|client_id, pt| {
                client_id != &write.device_id && pt.notifier_device_id != write.device_id
            });
        }
        Ok(record)
    }

    fn revoke_paired_device_record(
        &self,
        device_id: &str,
        updated_at_ms: i64,
        sign_fn: TrustRecordSignFn,
    ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
        if device_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "device_id 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let Some(existing) = guard.paired_devices.get(device_id).cloned() else {
            return Ok(None);
        };
        if existing.revoked {
            return Ok(None);
        }
        let next_gen = existing
            .auth_generation
            .checked_add(1)
            .ok_or_else(|| ControlStoreError::InvalidInput("auth_generation 溢出".to_owned()))?;
        let sig = sign_fn(next_gen)?;
        if sig.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "record_signature 不能为空".to_owned(),
            ));
        }
        let updated = PairedDeviceRecord {
            revoked: true,
            auth_generation: next_gen,
            record_signature: Some(sig),
            updated_at_ms,
            ..existing
        };
        guard
            .paired_devices
            .insert(device_id.to_owned(), updated.clone());
        guard
            .push_targets
            .retain(|client_id, pt| client_id != device_id && pt.notifier_device_id != device_id);
        Ok(Some(updated))
    }

    fn backup_online_to_path(
        &self,
        dest_sqlite_path: &Path,
    ) -> Result<ControlBackupMetadata, ControlStoreError> {
        if dest_sqlite_path.as_os_str().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "备份输出路径不能为空".to_owned(),
            ));
        }
        Err(ControlStoreError::Unavailable(
            "纯内存 ControlStore 不支持 SQLite 文件在线导出".to_owned(),
        ))
    }

    fn upsert_push_target_record(
        &self,
        record: PushTargetRecord,
    ) -> Result<PushTargetRecord, ControlStoreError> {
        validate_push_target_record(&record)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        let Some(client) = guard.paired_devices.get(&record.client_device_id) else {
            return Err(ControlStoreError::NotFound(format!(
                "客户端设备 {} 不存在",
                record.client_device_id
            )));
        };
        if client.revoked
            || client.role != "client"
            || client.auth_generation != record.auth_generation
        {
            return Err(ControlStoreError::InvalidInput(format!(
                "客户端设备 {} 状态或认证代际无效",
                record.client_device_id
            )));
        }
        let Some(notifier) = guard.paired_devices.get(&record.notifier_device_id) else {
            return Err(ControlStoreError::NotFound(format!(
                "中继设备 {} 不存在",
                record.notifier_device_id
            )));
        };
        if notifier.revoked || notifier.role != "notifier" {
            return Err(ControlStoreError::InvalidInput(format!(
                "目标设备 {} 不是有效未撤销 notifier",
                record.notifier_device_id
            )));
        }
        if guard.push_targets.iter().any(|(cid, existing)| {
            cid != &record.client_device_id && existing.push_target_id == record.push_target_id
        }) {
            return Err(ControlStoreError::AlreadyExists(format!(
                "push_target_id={} 冲突",
                record.push_target_id
            )));
        }
        guard
            .push_targets
            .insert(record.client_device_id.clone(), record.clone());
        Ok(record)
    }

    fn delete_push_target_for_client(
        &self,
        client_device_id: &str,
    ) -> Result<Option<String>, ControlStoreError> {
        if client_device_id.trim().is_empty() {
            return Err(ControlStoreError::InvalidInput(
                "client_device_id 不能为空".to_owned(),
            ));
        }
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard
            .push_targets
            .remove(client_device_id)
            .map(|removed| removed.push_target_id))
    }

    fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| ControlStoreError::Unavailable("内存存储锁不可用".to_owned()))?;
        Ok(guard.push_targets.values().cloned().collect())
    }
}
