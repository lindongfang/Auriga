//! 两级有界命令幂等、最小审计、归档与硬删除及一致性备份恢复边界。

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_protocol::{CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::ports::control_store::{
    ControlStore, ControlStoreError, PersistentIdempotencyEntry, PersistentIdempotencyLookup,
    Receipt,
};

/// 持久级指令幂等默认保留窗口（24 小时）。
pub const DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

/// 单权威客户端持久级指令幂等最大保留条数。
pub const DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT: usize = 512;

/// 同步存储桥接超时保护窗口。
const IDEMPOTENCY_STORE_TIMEOUT: Duration = Duration::from_secs(5);

/// 命令幂等记录的存储持久级别。
///
/// 由宿主按指令类型静态确定，不出现在线上协议中，客户端无法声明或降级（见 ADR-0008）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandDurability {
    /// 涉及 `control.db` 持久状态或向 Harness 派发外部副作用：使用持久回执，事务归属由操作类型决定。
    Persistent,
    /// 权威仅在运行期内存且重启归零的瞬态协调指令（如临时上传槽位释放、环境快照刷新）：在内存有界 LRU 中去重。
    Ephemeral,
}

/// 控制面命令对连接身份授权范围的最小鉴权要求（单一权威表，与 `ControlPlaneApp::dispatch_command` 严格对齐）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandAuthRequirement {
    /// 仅限持有 `LocalOwnerToken` 的本机桌面所有者。
    LocalOwnerOnly,
    /// 仅限持有 `LocalAdminToken` 的本机所有者或本机管理 CLI。
    LocalAdminOnly,
    /// 需要会话只读权限（`SessionReadToken`）。
    SessionRead,
    /// 持有会话只读权限或本机管理权限之一即可。
    SessionReadOrLocalAdmin,
    /// 需要会话写入权限（`SessionWriteToken`）。
    SessionWrite,
    /// 持有会话写入权限或本机管理权限之一即可。
    SessionWriteOrLocalAdmin,
    /// 仅限远程已配对客户端自助执行。
    RemoteClientOnly,
}

/// 控制面命令的稳定操作元数据（操作名、幂等持久级别与鉴权属性）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandOperationMeta {
    /// 线缆协议 `action` 稳定标识。
    pub action: &'static str,
    /// 幂等记录存储持久级别。
    pub durability: CommandDurability,
    /// 该指令的授权边界属性。
    pub auth: CommandAuthRequirement,
}

/// 由强类型指令静态返回统一的操作元数据（名称、幂等持久级别与鉴权属性）。
#[must_use]
#[allow(clippy::too_many_lines)]
pub const fn command_operation_meta(command: &CommandPayload) -> CommandOperationMeta {
    match command {
        CommandPayload::ReadOnlyExtension(cmd) => CommandOperationMeta {
            action: "read_only_extension",
            durability: match cmd.operation {
                auriga_protocol::ExtensionOp::Status => CommandDurability::Ephemeral,
                _ => CommandDurability::Persistent,
            },
            auth: CommandAuthRequirement::LocalOwnerOnly,
        },
        CommandPayload::HostStatus(_) => CommandOperationMeta {
            action: "host_status",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HostShutdown(_) => CommandOperationMeta {
            action: "host_shutdown",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HostDoctor(_) => CommandOperationMeta {
            action: "host_doctor",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HostBackupCreate(_) => CommandOperationMeta {
            action: "host_backup_create",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::DeviceList(_) => CommandOperationMeta {
            action: "device_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::DeviceApprove(_) => CommandOperationMeta {
            action: "device_approve",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::DeviceRevoke(_) => CommandOperationMeta {
            action: "device_revoke",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::RemoteStatus(_) => CommandOperationMeta {
            action: "remote_status",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::RemoteEnable(_) => CommandOperationMeta {
            action: "remote_enable",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::RemoteDisable(_) => CommandOperationMeta {
            action: "remote_disable",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::RemotePairingCode(_) => CommandOperationMeta {
            action: "remote_pairing_code",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::PairingRequestsList(_) => CommandOperationMeta {
            action: "pairing_requests_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::PairingRequestDecide(_) => CommandOperationMeta {
            action: "pairing_request_decide",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HarnessConfigList(_) => CommandOperationMeta {
            action: "harness_config_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionReadOrLocalAdmin,
        },
        CommandPayload::HarnessConfigUpdate(_) => CommandOperationMeta {
            action: "harness_config_update",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HarnessConfigRemove(_) => CommandOperationMeta {
            action: "harness_config_remove",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::HarnessReloadEnv(_) => CommandOperationMeta {
            action: "harness_reload_env",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalAdminOnly,
        },
        CommandPayload::StorageStats(_) => CommandOperationMeta {
            action: "storage_stats",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionReadOrLocalAdmin,
        },
        CommandPayload::StorageCompactCold(_) => CommandOperationMeta {
            action: "storage_compact_cold",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionWriteOrLocalAdmin,
        },
        CommandPayload::PushTargetRegister(_) => CommandOperationMeta {
            action: "push_target_register",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::RemoteClientOnly,
        },
        CommandPayload::PushTargetUnregister(_) => CommandOperationMeta {
            action: "push_target_unregister",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::RemoteClientOnly,
        },
        CommandPayload::HistoryDetail(_) => CommandOperationMeta {
            action: "history_detail",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::SessionHistoryPage(_) => CommandOperationMeta {
            action: "session_history_page",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::SessionSubagentsList(_) => CommandOperationMeta {
            action: "session_subagents_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::SessionList(_) => CommandOperationMeta {
            action: "session_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::ExternalSessionsList(_) => CommandOperationMeta {
            action: "external_sessions_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::ExternalSessionPreview(_) => CommandOperationMeta {
            action: "external_session_preview",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::WorkspaceFilesList(_) => CommandOperationMeta {
            action: "workspace_files_list",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::WorkspaceReadFile(_) => CommandOperationMeta {
            action: "workspace_read_file",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionRead,
        },
        CommandPayload::SessionCreate(_) => CommandOperationMeta {
            action: "session_create",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionRename(_) => CommandOperationMeta {
            action: "session_rename",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionConfigUpdate(_) => CommandOperationMeta {
            action: "session_config_update",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionPrompt(_) => CommandOperationMeta {
            action: "session_prompt",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionCancel(_) => CommandOperationMeta {
            action: "session_cancel",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionSteer(_) => CommandOperationMeta {
            action: "session_steer",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionFork(_) => CommandOperationMeta {
            action: "session_fork",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionRevert(_) => CommandOperationMeta {
            action: "session_revert",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionReview(_) => CommandOperationMeta {
            action: "session_review",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::ApprovalDecide(_) => CommandOperationMeta {
            action: "approval_decide",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::ElicitationRespond(_) => CommandOperationMeta {
            action: "elicitation_respond",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::ElicitationOpenUrl(_) => CommandOperationMeta {
            action: "elicitation_open_url",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::LocalOwnerOnly,
        },
        CommandPayload::BlobLeaseRelease(_) => CommandOperationMeta {
            action: "blob_lease_release",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::HostListDirectories(_) => CommandOperationMeta {
            action: "host_list_directories",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::HostCreateDirectory(_) => CommandOperationMeta {
            action: "host_create_directory",
            durability: CommandDurability::Ephemeral,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionArchive(_) => CommandOperationMeta {
            action: "session_archive",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::SessionDeleteHard(_) => CommandOperationMeta {
            action: "session_delete_hard",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
        CommandPayload::ExternalSessionPrompt(_) => CommandOperationMeta {
            action: "external_session_prompt",
            durability: CommandDurability::Persistent,
            auth: CommandAuthRequirement::SessionWrite,
        },
    }
}

/// 由强类型指令静态判定幂等存储级别（客户端不可声明或降级）。
#[must_use]
pub const fn command_durability(command: &CommandPayload) -> CommandDurability {
    command_operation_meta(command).durability
}

/// 使用 `serde_json` 规范序列化强类型指令后计算 SHA-256 十六进制指纹。
///
/// # Errors
///
/// 序列化失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn command_payload_sha256(command: &CommandPayload) -> Result<String, ContractErrorCategory> {
    let encoded =
        serde_json::to_vec(command).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut hasher = Sha256::new();
    hasher.update(&encoded);
    Ok(format!("{:x}", hasher.finalize()))
}

/// 会话用户自定义标题最大允许字符数（按 Unicode 标量值计）。
pub const MAX_SESSION_TITLE_CHARS: usize = 200;

/// 会话用户自定义标题最大允许 UTF-8 字节数（`O(1)` 体积防御上限，先于字符数遍历生效）。
pub const MAX_SESSION_TITLE_BYTES: usize = 1024;

/// 归一化并校验用户提交的会话标题：
/// - `None`、空串或裁剪首尾空白后为空时归一化为 `Ok(None)`（恢复默认路径派生展示）；
/// - 裁剪后若超过 [`MAX_SESSION_TITLE_BYTES`]（`O(1)` 拦截）、包含控制字符（`char::is_control`）
///   或超过 [`MAX_SESSION_TITLE_CHARS`]，返回 [`ContractErrorCategory::InvalidRequest`]；
/// - 合法则返回裁剪首尾空白后的 `Ok(Some(String))`。
///
/// # Errors
///
/// 标题超长或包含控制字符时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn normalize_session_title(
    raw: Option<String>,
) -> Result<Option<String>, ContractErrorCategory> {
    let Some(text) = raw else {
        return Ok(None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_SESSION_TITLE_BYTES {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let mut char_count = 0usize;
    for ch in trimmed.chars() {
        if ch.is_control() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        char_count += 1;
        if char_count > MAX_SESSION_TITLE_CHARS {
            return Err(ContractErrorCategory::InvalidRequest);
        }
    }
    Ok(Some(trimmed.to_owned()))
}

/// 一致性备份包默认是否仅打包 `control.db` 而排除体积较大的展示快照库（`transcript.db` 与 `blobs/`，见 ADR-0016、ADR-0017）。
#[cfg(test)]
pub const BACKUP_EXCLUDES_TRANSCRIPT_DB: bool = true;

/// 单客户端运行期瞬态命令（[`CommandDurability::Ephemeral`]）内存有界幂等窗口默认容量。
pub const DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY: usize = 128;

/// 有界命令幂等记录查询结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdempotencyLookup {
    /// 该 `request_id` 首次出现，允许继续执行。
    Fresh,
    /// 同键同参数重复请求：直接重放先前的命令结果。
    Replay(Box<CommandOutcome>),
    /// 同键但载荷摘要不匹配：违反幂等契约，必须拒绝。
    Conflict,
}

#[derive(Clone, Debug)]
struct CachedCommandEntry {
    fingerprint: String,
    outcome: CommandOutcome,
}

/// 单个连接作用域内的有界内存命令幂等窗口（按插入/更新顺序淘汰最旧键）。
#[derive(Debug)]
pub struct ConnectionIdempotencyWindow {
    capacity: usize,
    order: VecDeque<String>,
    entries: HashMap<String, CachedCommandEntry>,
}

impl Default for ConnectionIdempotencyWindow {
    fn default() -> Self {
        Self::new(DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY)
    }
}

impl ConnectionIdempotencyWindow {
    /// 以指定最大容量构造有界幂等缓存（至少为 1）。
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::new(),
            entries: HashMap::new(),
        }
    }

    /// 检查给定 `request_id` 与载荷指纹的幂等状态。
    #[must_use]
    pub fn check(&self, request_id: &str, fingerprint: &str) -> IdempotencyLookup {
        match self.entries.get(request_id) {
            None => IdempotencyLookup::Fresh,
            Some(entry) if entry.fingerprint == fingerprint => {
                IdempotencyLookup::Replay(Box::new(entry.outcome.clone()))
            }
            Some(_) => IdempotencyLookup::Conflict,
        }
    }

    /// 登记 `request_id` 的载荷指纹并占位/写入执行结果（超容淘汰最旧记录）。
    pub fn record(&mut self, request_id: &str, fingerprint: String, outcome: CommandOutcome) {
        if self.entries.contains_key(request_id) {
            self.entries.insert(
                request_id.to_owned(),
                CachedCommandEntry {
                    fingerprint,
                    outcome,
                },
            );
            return;
        }
        while self.entries.len() >= self.capacity {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            } else {
                break;
            }
        }
        self.order.push_back(request_id.to_owned());
        self.entries.insert(
            request_id.to_owned(),
            CachedCommandEntry {
                fingerprint,
                outcome,
            },
        );
    }

    /// 若此前仅作占位或需保留冲突错误，构造标准冲突错误响应。
    #[must_use]
    pub fn conflict_outcome() -> CommandOutcome {
        CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            message: "同一 requestId 使用了不同的指令参数".to_owned(),
        }
    }
}

type InFlightKey = (String, String);

struct InFlightEntry {
    fingerprint: String,
    notify: Arc<watch::Sender<Option<CommandOutcome>>>,
}

type InFlightTable = Arc<Mutex<HashMap<InFlightKey, InFlightEntry>>>;

struct InFlightGuard {
    table: InFlightTable,
    key: InFlightKey,
    notify: Arc<watch::Sender<Option<CommandOutcome>>>,
    completed: bool,
}

impl InFlightGuard {
    fn complete(mut self, outcome: CommandOutcome) {
        self.completed = true;
        if let Ok(mut guard) = self.table.lock() {
            guard.remove(&self.key);
        }
        let _ = self.notify.send(Some(outcome));
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if !self.completed {
            if let Ok(mut guard) = self.table.lock() {
                guard.remove(&self.key);
            }
            let _ = self.notify.send(Some(CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                message: "请求执行已取消或中断".to_owned(),
            }));
        }
    }
}

enum AcquireSlot {
    Leader(InFlightGuard),
    Waiter(watch::Receiver<Option<CommandOutcome>>),
    SubjectChanged,
    Conflict,
    Unavailable,
}

#[derive(Clone)]
struct UnpersistedApproval {
    key: InFlightKey,
    fingerprint: String,
    outcome: CommandOutcome,
    created_at_ms: i64,
}

#[cfg(any(test, feature = "test-support"))]
struct ExecutionObserver {
    client: String,
    request: String,
    events: tokio::sync::mpsc::Sender<&'static str>,
    gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

#[cfg(any(test, feature = "test-support"))]
impl ExecutionObserver {
    fn report(&self, stage: &'static str) {
        let _ = self.events.try_send(stage);
    }

    async fn admit(&self) -> bool {
        let gate = self.gate.lock().unwrap().take();
        self.report("leader");
        match gate {
            None => true,
            Some(rx) => matches!(
                tokio::time::timeout(Duration::from_secs(5), rx).await,
                Ok(Ok(()))
            ),
        }
    }
}

/// 跨连接协同的 `(clientId, requestId)` 两级有界幂等与在途防重协调服务。
///
/// - 在单个同步 `std::sync::Mutex` 内完成查表与在途占位，消除 TOCTOU 竞态；
/// - 配 RAII [`InFlightGuard`] 确保任务取消或意外异常时自动释放槽位并唤醒等待者；
/// - `InternalUnavailable` 瞬态失败绝不写入持久表与内存 LRU，确保安全重试。
pub struct TwoTierIdempotencyService {
    control_store: Arc<dyn ControlStore>,
    ephemeral_capacity: usize,
    persistent_window_ms: i64,
    max_persistent_per_client: usize,
    #[cfg(any(test, feature = "test-support"))]
    observer: std::sync::OnceLock<ExecutionObserver>,
    in_flight: InFlightTable,
    ephemeral_windows: Mutex<HashMap<String, ConnectionIdempotencyWindow>>,
    unpersisted_approvals: Mutex<VecDeque<UnpersistedApproval>>,
}

fn is_history_read(command: &CommandPayload) -> bool {
    matches!(
        command,
        CommandPayload::HistoryDetail(_)
            | CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_)
    )
}

impl TwoTierIdempotencyService {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn observe_key(
        &self,
        client: &str,
        request: &str,
        events: tokio::sync::mpsc::Sender<&'static str>,
        release: tokio::sync::oneshot::Receiver<()>,
    ) -> bool {
        self.observer
            .set(ExecutionObserver {
                client: client.into(),
                request: request.into(),
                events,
                gate: Mutex::new(Some(release)),
            })
            .is_ok()
    }
    #[cfg(any(test, feature = "test-support"))]
    fn observer(&self, client: &str, request: &str) -> Option<&ExecutionObserver> {
        self.observer
            .get()
            .filter(|o| o.client == client && o.request == request)
    }

    /// 使用标准默认配置构造两级幂等协调服务。
    #[must_use]
    pub fn new(control_store: Arc<dyn ControlStore>) -> Self {
        Self::with_limits(
            control_store,
            DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY,
            DEFAULT_PERSISTENT_IDEMPOTENCY_WINDOW_MS,
            DEFAULT_MAX_PERSISTENT_IDEMPOTENCY_PER_CLIENT,
        )
    }

    /// 使用自定义窗口与容量限制构造两级幂等协调服务（供测试验证淘汰边界）。
    #[must_use]
    pub fn with_limits(
        control_store: Arc<dyn ControlStore>,
        ephemeral_capacity: usize,
        persistent_window_ms: i64,
        max_persistent_per_client: usize,
    ) -> Self {
        Self {
            control_store,
            ephemeral_capacity: ephemeral_capacity.max(1),
            persistent_window_ms: persistent_window_ms.max(1),
            max_persistent_per_client: max_persistent_per_client.max(1),
            #[cfg(any(test, feature = "test-support"))]
            observer: std::sync::OnceLock::new(),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            ephemeral_windows: Mutex::new(HashMap::new()),
            unpersisted_approvals: Mutex::new(VecDeque::new()),
        }
    }

    /// 按 `(client_id, request_id)` 与命令规范化指纹执行两级有界幂等与并发在途防重合并。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn execute<F, Fut>(
        &self,
        client_id: &str,
        request_id: &str,
        command: &CommandPayload,
        handler: F,
    ) -> CommandOutcome
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CommandOutcome>,
    {
        self.execute_for_subject(client_id, request_id, command, "", handler)
            .await
    }

    pub(crate) async fn execute_for_subject<F, Fut>(
        &self,
        client_id: &str,
        request_id: &str,
        command: &CommandPayload,
        subject: &str,
        handler: F,
    ) -> CommandOutcome
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CommandOutcome>,
    {
        if client_id.trim().is_empty() || request_id.trim().is_empty() {
            return CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                message: "clientId 与 requestId 不能为空".to_owned(),
            };
        }

        let Ok(mut fingerprint) = command_payload_sha256(command) else {
            return unavailable_outcome("计算命令幂等指纹失败");
        };

        if !subject.is_empty() {
            fingerprint.push(':');
            fingerprint.push_str(subject);
        }
        match self.acquire_in_flight(client_id, request_id, &fingerprint) {
            AcquireSlot::SubjectChanged => Receipt::Unavailable.replay(),
            AcquireSlot::Conflict => ConnectionIdempotencyWindow::conflict_outcome(),
            AcquireSlot::Unavailable => unavailable_outcome("幂等在途锁不可用"),
            AcquireSlot::Waiter(rx) => {
                // 此时已取得通知接收端，且 acquire_in_flight 已释放表锁。
                #[cfg(any(test, feature = "test-support"))]
                if let Some(o) = self.observer(client_id, request_id) {
                    o.report("waiter");
                }
                wait_for_leader(rx).await
            }
            AcquireSlot::Leader(guard) => {
                #[cfg(any(test, feature = "test-support"))]
                if let Some(o) = self.observer(client_id, request_id)
                    && !o.admit().await
                {
                    return unavailable_outcome("测试等待已结束");
                }
                #[cfg(any(test, feature = "test-support"))]
                let handler = || {
                    if let Some(o) = self.observer(client_id, request_id) {
                        o.report("dispatch");
                    }
                    handler()
                };
                let outcome = self
                    .execute_as_leader(client_id, request_id, command, fingerprint, handler)
                    .await;
                guard.complete(outcome.clone());
                outcome
            }
        }
    }

    fn acquire_in_flight(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
    ) -> AcquireSlot {
        let key = (client_id.to_owned(), request_id.to_owned());
        let Ok(mut table) = self.in_flight.lock() else {
            return AcquireSlot::Unavailable;
        };
        if let Some(existing) = table.get(&key) {
            if existing.fingerprint == fingerprint {
                return AcquireSlot::Waiter(existing.notify.subscribe());
            }
            if existing.fingerprint.split(':').next() == fingerprint.split(':').next() {
                return AcquireSlot::SubjectChanged;
            }
            return AcquireSlot::Conflict;
        }
        let (tx, _) = watch::channel(None);
        let notify = Arc::new(tx);
        table.insert(
            key.clone(),
            InFlightEntry {
                fingerprint: fingerprint.to_owned(),
                notify: Arc::clone(&notify),
            },
        );
        AcquireSlot::Leader(InFlightGuard {
            table: Arc::clone(&self.in_flight),
            key,
            notify,
            completed: false,
        })
    }

    async fn execute_as_leader<F, Fut>(
        &self,
        client_id: &str,
        request_id: &str,
        command: &CommandPayload,
        fingerprint: String,
        handler: F,
    ) -> CommandOutcome
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CommandOutcome>,
    {
        let durability = command_durability(command);
        let now_ms = current_unix_ms();

        if let Some(approval) = self.find_unpersisted_approval(client_id, request_id, now_ms) {
            if approval.fingerprint != fingerprint {
                if approval.fingerprint.split(':').next() == fingerprint.split(':').next() {
                    return Receipt::Unavailable.replay();
                }
                return ConnectionIdempotencyWindow::conflict_outcome();
            }
            return self
                .replay_unpersisted_approval(approval, command, now_ms)
                .await;
        }

        // 授权和在途协调已完成。瞬态操作只读键索引，不向持久库发起预检。
        let extension = matches!(command, CommandPayload::ReadOnlyExtension(_));
        if durability == CommandDurability::Ephemeral
            && let Some(conflict) = self.persistent_key_conflict(client_id, request_id, now_ms)
        {
            return conflict;
        }
        let history = is_history_read(command);
        if let Some(hit) = self.check_ephemeral(client_id, request_id, &fingerprint)
            && !(history
                && !matches!(command,CommandPayload::SessionHistoryPage(p) if p.generation.is_none() && p.continuation.is_none() && p.recovery_id.is_none())
                && matches!(&hit,CommandOutcome::Err{category:ContractErrorCategory::InternalUnavailable,message} if message==auriga_protocol::HISTORY_RESTART_REQUIRED))
        {
            return hit;
        }
        if durability == CommandDurability::Persistent
            && let Some(hit) = self
                .check_persistent(client_id, request_id, &fingerprint, now_ms, command)
                .await
        {
            return hit;
        }

        // 2. 实际执行命令逻辑。
        let outcome = handler().await;

        // 3. 瞬态 InternalUnavailable 失败绝不写入持久表或内存 LRU，确保安全重试。
        if matches!(
            outcome,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ) {
            return outcome;
        }

        // 扩展授权成功时已在同一事务内提交幂等结果。
        if durability == CommandDurability::Persistent
            && matches!(
                outcome,
                CommandOutcome::Ok {
                    response: CommandResponse::ReadOnlyExtension(_)
                }
            )
        {
            return outcome;
        }
        // 4. 确定性结果落入对应分级窗口。
        match durability {
            CommandDurability::Ephemeral => {
                self.record_ephemeral(
                    client_id,
                    request_id,
                    fingerprint,
                    if history {
                        unavailable_outcome(auriga_protocol::HISTORY_RESTART_REQUIRED)
                    } else {
                        outcome.clone()
                    },
                );
                outcome
            }
            CommandDurability::Persistent => {
                let Some(receipt) = Receipt::capture(&outcome, extension) else {
                    return Receipt::Unavailable.replay();
                };
                let outcome = receipt.clone().replay();
                match self
                    .record_persistent(client_id, request_id, &fingerprint, receipt, now_ms, now_ms)
                    .await
                {
                    None => outcome,
                    Some(_)
                        if matches!(&outcome, CommandOutcome::Ok {
                    response: CommandResponse::ApprovalDecide(result)
                } if result.applied) =>
                    {
                        self.remember_unpersisted_approval(UnpersistedApproval {
                            key: (client_id.to_owned(), request_id.to_owned()),
                            fingerprint,
                            outcome: outcome.clone(),
                            created_at_ms: now_ms,
                        });
                        outcome
                    }
                    Some(failure) => failure,
                }
            }
        }
    }

    fn find_unpersisted_approval(
        &self,
        client_id: &str,
        request_id: &str,
        now_ms: i64,
    ) -> Option<UnpersistedApproval> {
        let mut pending = self.unpersisted_approvals.lock().ok()?;
        let cutoff = now_ms.saturating_sub(self.persistent_window_ms);
        pending.retain(|approval| approval.created_at_ms >= cutoff);
        pending
            .iter()
            .find(|approval| approval.key.0 == client_id && approval.key.1 == request_id)
            .cloned()
    }

    fn remember_unpersisted_approval(&self, approval: UnpersistedApproval) {
        if let Ok(mut pending) = self.unpersisted_approvals.lock() {
            if pending.len() >= self.max_persistent_per_client {
                pending.pop_front();
            }
            pending.push_back(approval);
        }
    }

    async fn replay_unpersisted_approval(
        &self,
        approval: UnpersistedApproval,
        command: &CommandPayload,
        now_ms: i64,
    ) -> CommandOutcome {
        let (client_id, request_id) = &approval.key;
        let persisted = match self
            .check_persistent(
                client_id,
                request_id,
                &approval.fingerprint,
                now_ms,
                command,
            )
            .await
        {
            None => self
                .record_persistent(
                    client_id,
                    request_id,
                    &approval.fingerprint,
                    Receipt::capture(&approval.outcome, false).unwrap_or(Receipt::Unavailable),
                    approval.created_at_ms,
                    now_ms,
                )
                .await
                .is_none(),
            Some(CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }) => false,
            Some(recorded) if recorded == approval.outcome => true,
            Some(
                recorded @ CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                },
            ) => return recorded,
            Some(_) => return Receipt::Unavailable.replay(),
        };
        if persisted && let Ok(mut pending) = self.unpersisted_approvals.lock() {
            pending.retain(|candidate| candidate.key != approval.key);
        }
        approval.outcome
    }

    fn persistent_key_conflict(
        &self,
        client_id: &str,
        request_id: &str,
        now_ms: i64,
    ) -> Option<CommandOutcome> {
        match self.control_store.has_persistent_key(
            client_id,
            request_id,
            now_ms,
            self.persistent_window_ms,
        ) {
            Ok(true) => Some(ConnectionIdempotencyWindow::conflict_outcome()),
            Ok(false) => None,
            Err(_) => Some(unavailable_outcome("回执索引暂不可用")),
        }
    }

    fn check_ephemeral(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
    ) -> Option<CommandOutcome> {
        let Ok(windows) = self.ephemeral_windows.lock() else {
            return Some(unavailable_outcome("内存幂等窗口锁不可用"));
        };
        let window = windows.get(client_id)?;
        match window.check(request_id, fingerprint) {
            IdempotencyLookup::Fresh => None,
            IdempotencyLookup::Replay(outcome) => Some(*outcome),
            IdempotencyLookup::Conflict => Some(ConnectionIdempotencyWindow::conflict_outcome()),
        }
    }

    fn record_ephemeral(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: String,
        outcome: CommandOutcome,
    ) {
        if let Ok(mut windows) = self.ephemeral_windows.lock() {
            let window = windows
                .entry(client_id.to_owned())
                .or_insert_with(|| ConnectionIdempotencyWindow::new(self.ephemeral_capacity));
            window.record(request_id, fingerprint, outcome);
        }
    }

    async fn check_persistent(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        now_ms: i64,
        command: &CommandPayload,
    ) -> Option<CommandOutcome> {
        let store = Arc::clone(&self.control_store);
        let cid = client_id.to_owned();
        let rid = request_id.to_owned();
        let fp = fingerprint.to_owned();
        let window_ms = self.persistent_window_ms;
        let fut = tokio::task::spawn_blocking(move || {
            store.check_persistent_idempotency(&cid, &rid, &fp, now_ms, window_ms)
        });
        let Ok(Ok(joined)) = tokio::time::timeout(IDEMPOTENCY_STORE_TIMEOUT, fut).await else {
            return Some(unavailable_outcome("控制面幂等预检超时或失败"));
        };
        match joined {
            Ok(PersistentIdempotencyLookup::Fresh) => None,
            Ok(PersistentIdempotencyLookup::Conflict) => {
                Some(ConnectionIdempotencyWindow::conflict_outcome())
            }
            Ok(PersistentIdempotencyLookup::Replay(receipt)) => {
                Some(if receipt.matches_command(command) {
                    receipt.replay()
                } else {
                    Receipt::Unavailable.replay()
                })
            }
            Err(err) => Some(CommandOutcome::Err {
                category: ContractErrorCategory::from(&err),
                message: "控制面幂等存储预检失败".to_owned(),
            }),
        }
    }

    async fn record_persistent(
        &self,
        client_id: &str,
        request_id: &str,
        fingerprint: &str,
        receipt: Receipt,
        created_at_ms: i64,
        now_ms: i64,
    ) -> Option<CommandOutcome> {
        let entry = PersistentIdempotencyEntry {
            client_id: client_id.to_owned(),
            request_id: request_id.to_owned(),
            fingerprint: fingerprint.to_owned(),
            receipt,
            created_at_ms,
        };
        let store = Arc::clone(&self.control_store);
        let max_per_client = self.max_persistent_per_client;
        let prune_before_ms = now_ms.saturating_sub(self.persistent_window_ms);
        let fut = tokio::task::spawn_blocking(move || {
            store.record_persistent_idempotency(entry, max_per_client, prune_before_ms)
        });
        match tokio::time::timeout(IDEMPOTENCY_STORE_TIMEOUT, fut).await {
            Ok(Ok(Ok(()))) => None,
            Ok(Ok(Err(ControlStoreError::AlreadyExists(_)))) => {
                Some(ConnectionIdempotencyWindow::conflict_outcome())
            }
            Ok(Ok(Err(err))) => Some(CommandOutcome::Err {
                category: ContractErrorCategory::from(&err),
                message: "操作结果未知，请核实状态，勿自动重发".to_owned(),
            }),
            Ok(Err(_)) | Err(_) => {
                Some(unavailable_outcome("操作结果未知，请核实状态，勿自动重发"))
            }
        }
    }
}

async fn wait_for_leader(mut rx: watch::Receiver<Option<CommandOutcome>>) -> CommandOutcome {
    loop {
        if let Some(outcome) = rx.borrow_and_update().clone() {
            return outcome;
        }
        if rx.changed().await.is_err() {
            return unavailable_outcome("并发在途请求协调异常中断");
        }
    }
}

fn unavailable_outcome(msg: &str) -> CommandOutcome {
    CommandOutcome::Err {
        category: ContractErrorCategory::InternalUnavailable,
        message: msg.to_owned(),
    }
}

pub(crate) fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}
#[cfg(test)]
mod receipt_tests {
    use super::*;
    use crate::ports::control_store::InMemoryControlStore;
    use auriga_protocol::{SessionMutationAck, SessionRenameParams};
    #[tokio::test]
    async fn another_subject_cannot_wait_for_or_replay_a_result() {
        let service = TwoTierIdempotencyService::new(Arc::new(InMemoryControlStore::new()));
        let command = CommandPayload::SessionRename(SessionRenameParams {
            session_id: "s".into(),
            title: Some("PRIVATE".into()),
        });
        let result = CommandOutcome::Ok {
            response: CommandResponse::SessionRename(SessionMutationAck {
                session_id: "s".into(),
            }),
        };
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        let leader =
            service.execute_for_subject("device:d", "key", &command, "subject-a", || async {
                started.send(()).unwrap();
                wait.await.unwrap();
                result.clone()
            });
        let denied = async {
            ready.await.unwrap();
            let response = service
                .execute_for_subject("device:d", "key", &command, "subject-b", || async {
                    panic!("duplicate dispatch")
                })
                .await;
            release.send(()).unwrap();
            response
        };
        let (first, other) = tokio::join!(leader, denied);
        assert_eq!(first, result);
        assert_eq!(other, Receipt::Unavailable.replay());
        for (subject, expected) in [
            ("subject-a", result),
            ("subject-b", Receipt::Unavailable.replay()),
        ] {
            assert_eq!(
                service
                    .execute_for_subject("device:d", "key", &command, subject, || async {
                        panic!("unwanted dispatch")
                    })
                    .await,
                expected
            );
        }
    }
}

#[cfg(test)]
mod hardened_keys {
    use super::*;
    use crate::ports::control_store::InMemoryControlStore;
    use auriga_protocol::{EmptyCommandParams, SessionMutationAck, SessionRenameParams};

    fn rename() -> CommandPayload {
        CommandPayload::SessionRename(SessionRenameParams {
            session_id: "A".into(),
            title: None,
        })
    }
    fn ack(id: &str) -> CommandOutcome {
        CommandOutcome::Ok {
            response: CommandResponse::SessionRename(SessionMutationAck {
                session_id: id.into(),
            }),
        }
    }
    #[tokio::test]
    async fn wrong_target_never_replays() {
        for id in ["B", "", "  "] {
            let svc = TwoTierIdempotencyService::new(Arc::new(InMemoryControlStore::default()));
            svc.execute("client", "key", &rename(), || async { ack(id) })
                .await;
            let result = svc
                .execute("client", "key", &rename(), || async {
                    panic!("redispatched")
                })
                .await;
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: ContractErrorCategory::ReceiptUnavailable,
                    ..
                }
            ));
        }
    }

    #[tokio::test]
    async fn waiter_cancellation_and_per_tier_eviction() {
        let svc = TwoTierIdempotencyService::with_limits(
            Arc::new(InMemoryControlStore::default()),
            1,
            60_000,
            1,
        );
        let cmd = rename();
        let query = CommandPayload::HostStatus(EmptyCommandParams {});
        let (release, blocked) = tokio::sync::oneshot::channel();
        let (ready, started) = tokio::sync::oneshot::channel();
        let leader = svc.execute("c", "a", &cmd, || async {
            ready.send(()).unwrap();
            blocked.await.unwrap();
            ack("A")
        });
        let other = async {
            started.await.unwrap();
            tokio::select! {
                biased;
                _=svc.execute("c","a",&cmd,||async{panic!("duplicate")})=>panic!("waiter finished before leader"),
                ()=std::future::ready(())=>{}
            }
            assert_eq!(
                svc.execute("c", "a", &query, || async { panic!("duplicate") })
                    .await,
                ConnectionIdempotencyWindow::conflict_outcome()
            );
            release.send(()).unwrap();
        };
        assert_eq!(tokio::join!(leader, other).0, ack("A"));
        let run = || async { ack("A") };
        let inspect = || async { unsupported_query() };
        svc.execute("c", "b", &cmd, run).await;
        assert_eq!(
            svc.execute("c", "a", &query, inspect).await,
            unsupported_query()
        );
        svc.execute("c", "z", &query, inspect).await;
        assert_eq!(svc.execute("c", "a", &cmd, run).await, ack("A"));
    }

    fn unsupported_query() -> CommandOutcome {
        CommandOutcome::Err {
            category: ContractErrorCategory::CapabilityUnsupported,
            message: "unsupported".into(),
        }
    }

    #[tokio::test]
    async fn cross_window_conflicts_in_both_directions() {
        let store = Arc::new(InMemoryControlStore::default());
        let svc = TwoTierIdempotencyService::new(store.clone());
        let query = CommandPayload::HostStatus(EmptyCommandParams {});
        let run = || async { ack("A") };
        assert_eq!(svc.execute("client", "p", &rename(), run).await, ack("A"));
        assert_eq!(
            svc.execute("client", "e", &query, || async { unsupported_query() })
                .await,
            unsupported_query()
        );
        let conflict = ConnectionIdempotencyWindow::conflict_outcome();
        let a = svc
            .execute("client", "p", &query, || async {
                panic!("cross-window query dispatched")
            })
            .await;
        let b = svc
            .execute("client", "e", &rename(), || async {
                panic!("cross-window write dispatched")
            })
            .await;
        assert_eq!((a, b), (conflict.clone(), conflict.clone()));
        let new = TwoTierIdempotencyService::new(store);
        assert_eq!(new.execute("client", "p", &query, run).await, conflict);
        assert_eq!(new.execute("client", "e", &rename(), run).await, ack("A"));
        assert_eq!(
            new.execute("other", "p", &query, || async { unsupported_query() })
                .await,
            unsupported_query()
        );
    }
}
