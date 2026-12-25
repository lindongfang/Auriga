//! 核心控制面应用服务编排层（`app`）。
//!
//! 严格遵循四层单向目录约束：`ingress → app → domain → ports`（严禁引用 `crate::ingress`）。
//! 对外所有用例操作均强制要求由 `domain::trust` 唯一签发的不可伪造能力令牌。

mod devices;
mod dispatch;
mod external;
mod leases;
mod operations;
mod session_catalog;
mod sessions;
mod snapshots;
mod workspace;

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use auriga_protocol::{
    AccessScope, ApprovalDecideParams, ApprovalDecidedResult, AttentionDigestEnvelope,
    AttentionUrgency, BlobLeaseReleaseParams, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceApproveParams, DeviceListResult, DeviceRevokeParams,
    DeviceRevokeResult, ElicitationRespondParams, ElicitationRespondedResult, EmptyCommandAck,
    ExternalNativeSessionSummary, ExternalPreviewItem, ExternalSessionPreviewParams,
    ExternalSessionPreviewResult, ExternalSessionPromptParams, ExternalSessionPromptResult,
    ExternalSessionsListParams, ExternalSessionsListResult, HarnessCapabilities,
    HarnessConfigListResult, HarnessConfigRemoveParams, HarnessConfigRemoveResult,
    HarnessConfigUpdateParams, HarnessReloadEnvParams, HarnessReloadEnvResult,
    HarnessRuntimeConfigItem, HostBackupCreateParams, HostBackupCreatedResult,
    HostCreateDirectoryParams, HostCreateDirectoryResult, HostDoctorSummary,
    HostListDirectoriesParams, HostListDirectoriesResult, HostLogLevel, HostStatusSnapshot,
    KeyProtectionLevel, PRODUCT_VERSION, PROTOCOL_VERSION, PairedDeviceSummary,
    PairingRequestDecideParams, PairingRequestDecidedResult, PairingRequestsListResult,
    PushTargetRegisterParams, PushTargetRegisteredResult, PushTargetUnregisteredResult,
    RemoteEnableParams, RemoteGatewayStatusResult, RemotePairingCodeParams,
    RemotePairingCodeResult, RemotePeerRole, SessionArchiveParams, SessionArchivedResult,
    SessionCancelParams, SessionConfigUpdateParams, SessionCreateParams, SessionCreatedResult,
    SessionDeleteHardParams, SessionDeletedResult, SessionForkParams, SessionListParams,
    SessionListResult, SessionPromptAcceptedResult, SessionPromptParams, SessionRenameParams,
    SessionRevertParams, SessionRevertedResult, SessionReviewParams, SessionReviewStartedResult,
    SessionSteerParams, SessionSteeredResult, SessionSubagentsListParams,
    SessionSubagentsListResult, SessionSummary, StorageCompactColdParams, StorageCompactColdResult,
    StorageStatsResult, StreamResumeCursor, TimelineGeneration, WatchState, WatchTopic,
    WorkspaceFilesListParams, WorkspaceFilesListResult, WorkspaceReadFileParams,
    WorkspaceReadFileResult,
};
use base64::engine::general_purpose::STANDARD;
use tokio::sync::{Mutex, broadcast, watch};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::domain::attention::{AttentionSnapshot, AttentionTransition};
use crate::domain::hpke_digest::seal_attention_digest_envelope_sec1;
use crate::domain::ops::{TwoTierIdempotencyService, normalize_session_title};
use crate::domain::session_config::validate_turn_options;
use crate::domain::session_hub::{
    CursorSubscription, DEFAULT_REPLAY_RING_CAPACITY, DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
    PromptError, SessionConfigSnapshot, SessionCreateError, SessionHub, SessionLiveSummary,
    SessionResourcePolicy, WorkspaceCanonicalizer, default_workspace_canonicalizer,
};
use crate::domain::trust::{
    ClientReadToken, ConnectionGrant, DEFAULT_MIN_PAIRING_TTL_SECONDS, DEFAULT_PAIRING_TTL_SECONDS,
    LocalAdminToken, NodeKeySigner, NotifierWatchToken, PairingPollError, PairingPollOutcome,
    PairingSubmitError, PairingSubmitOutcome, PendingPairingRegistry, SessionWriteToken, TrustGate,
    decode_and_canonicalize_p256_spki_b64, decode_and_validate_p256_hpke_public_key_b64,
    generate_random_push_target_id, resolve_pairing_granted_role, sign_push_target_record,
    sign_trust_record,
};
pub(crate) use crate::ports::blob::LeaseOwner;
#[cfg(any(test, feature = "test-support"))]
use crate::ports::blob::NoopBlobLeasePort;
use crate::ports::blob::{BlobLeasePort, StagedBlobInfo};
use crate::ports::browser::{ExternalBrowserPort, UnsupportedExternalBrowserPort};
use crate::ports::control_store::{
    ControlStore, ControlStoreError, HostBackupPort, NoopHostBackupPort, PairedDeviceWrite,
    PushTargetRecord, SessionRecord,
};
use crate::ports::harness::{
    ExternalPreviewBudget, HarnessLaunchSpec, HarnessPort, TurnPromptOptions,
};
use crate::ports::remote_gateway::{
    DisabledRemoteGatewayPort, RemoteEnableRequest, RemoteGatewayPort, RemoteGatewayStatusSnapshot,
};
use crate::ports::snapshot::{
    NoopSnapshotReadSource, NoopStorageMaintenancePort, SnapshotReadSource, SnapshotRecoverySource,
    SnapshotWriteSink, StorageMaintenancePort,
};
use crate::ports::workspace::{
    HostCreateDirectoryError, HostDirectoriesListRequest, HostDirectoryCreateRequest,
    NoopWorkspaceFsPort, WorkspaceFilesListRequest, WorkspaceFsPort, WorkspaceReadFileRequest,
};
use crate::ports::worktree::{UnsupportedWorktreePort, WorktreePort};

/// 单连接待发流合并缓冲区默认硬上限（`4 MiB`）。
pub const DEFAULT_APP_STREAM_COALESCER_MAX_BYTES: usize = 4 * 1024 * 1024;

/// 异步环境诊断探针返回的 Future 类型。
pub type DoctorProbeFuture =
    Pin<Box<dyn Future<Output = Result<HostDoctorSummary, ContractErrorCategory>> + Send>>;

/// 脱敏环境诊断异步探测回调类型。
pub type AsyncDoctorProbe = Arc<dyn Fn() -> DoctorProbeFuture + Send + Sync>;

/// 控制面应用服务运行时配置。
#[derive(Clone)]
pub struct AppConfig {
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 会话生命周期与输入队列策略。
    pub policy: SessionResourcePolicy,
    /// 测试或宿主可控的 `SessionProcess` 空闲卸载周期覆写（`None` 时按 `policy.idle_reclaim_seconds`）。
    pub idle_reclaim_override: Option<Duration>,
    /// 测试或宿主可控的 `SharedServer` 单会话空闲卸载周期覆写（`None` 时按 2 小时，当 `policy.idle_reclaim_seconds == 0` 时关闭）。
    pub shared_server_idle_reclaim_override: Option<Duration>,
    /// `SharedServer` 形态最近活跃热线程 LRU 容量上限（默认 8）。
    pub shared_server_hot_lru_capacity: usize,
    /// 工作区路径规范化回调（默认采用纯词法归一，宿主装配时注入跨平台物理路径规范化）。
    pub workspace_canonicalizer: WorkspaceCanonicalizer,
    /// 在线一致性备份封包宿主窄端口（默认占位拒绝，宿主装配时注入真实 `backup::create_online_backup`）。
    pub host_backup_port: Arc<dyn HostBackupPort>,
    /// 内存回放环最大缓存帧数。
    pub replay_ring_capacity: usize,
    /// 单连接流合并器字节硬上限。
    pub stream_coalescer_max_bytes: usize,
    /// 首帧 `Hello` 握手超时上限（默认 5 秒）。
    pub handshake_timeout: Duration,
    /// 单连接最大并发订阅数（默认 16）。
    pub max_concurrent_subscriptions_per_conn: usize,
    /// 单连接最大在途命令数（默认 16）。
    pub max_in_flight_commands_per_conn: usize,
    /// 远程网关当前热开关状态探测回调。
    pub remote_gateway_enabled_probe: Arc<dyn Fn() -> bool + Send + Sync>,
    /// 远程纯协议网关热插拔窄端口（默认占位禁用，由 `auriga-node` 注入控制器）。
    pub remote_gateway_port: Arc<dyn RemoteGatewayPort>,
    /// 2A 短期配对窗口最小允许有效期（默认 30 秒，测试夹具可显式下调以加速过期验证）。
    pub min_pairing_ttl_seconds: u32,
    /// 脱敏环境诊断信息异步探测回调。
    pub doctor_probe: AsyncDoctorProbe,
    /// 可选节点身份密钥签名端口（宿主装配时注入真实平台密钥；未注入时设备写操作失败关闭）。
    pub node_key_signer: Option<Arc<dyn NodeKeySigner>>,
    /// 宿主机存储拆解账单与 L1 冷态瘦身维护端口（默认空降级，宿主装配时注入真实适配器）。
    pub storage_maintenance_port: Arc<dyn StorageMaintenancePort>,
    /// 无 Shell Git Worktree 隔离管理端口（默认占位拒绝，兼容 `C-01`）。
    pub worktree_port: Arc<dyn WorktreePort>,
    /// 受控系统默认浏览器拉起端口（默认占位拒绝，由宿主通过 `auriga-platform` 注入）。
    pub external_browser_port: Arc<dyn ExternalBrowserPort>,
    /// 当前宿主生效的最大日志级别（严格枚举化，缺省为 `HostLogLevel::Info`）。
    pub effective_log_level: HostLogLevel,
    /// 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    pub log_level_elevated: bool,
}

impl AppConfig {
    /// 构造默认 M1-3 应用配置（含 5s 握手超时、16 并发订阅/在途命令限流）。
    #[must_use]
    pub fn new(node_id: impl Into<String>) -> Self {
        Self {
            node_id: node_id.into(),
            policy: SessionResourcePolicy::standard(),
            idle_reclaim_override: None,
            shared_server_idle_reclaim_override: None,
            shared_server_hot_lru_capacity: DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
            workspace_canonicalizer: default_workspace_canonicalizer(),
            host_backup_port: Arc::new(NoopHostBackupPort),
            replay_ring_capacity: DEFAULT_REPLAY_RING_CAPACITY,
            stream_coalescer_max_bytes: DEFAULT_APP_STREAM_COALESCER_MAX_BYTES,
            handshake_timeout: Duration::from_secs(5),
            max_concurrent_subscriptions_per_conn: 16,
            max_in_flight_commands_per_conn: 16,
            remote_gateway_enabled_probe: Arc::new(|| false),
            remote_gateway_port: Arc::new(DisabledRemoteGatewayPort),
            min_pairing_ttl_seconds: DEFAULT_MIN_PAIRING_TTL_SECONDS,
            doctor_probe: Arc::new(|| {
                Box::pin(async {
                    Ok(HostDoctorSummary {
                        os: std::env::consts::OS.to_owned(),
                        arch: std::env::consts::ARCH.to_owned(),
                        data_dir_ok: true,
                        path_entries_count: 0,
                        keyring_available: false,
                        key_protection: KeyProtectionLevel::Unknown,
                        key_degraded: false,
                        identity_fingerprint: None,
                        trust_tampered_count: 0,
                        harnesses: Vec::new(),
                        effective_log_level: HostLogLevel::Info,
                        log_level_elevated: false,
                    })
                })
            }),
            node_key_signer: None,
            storage_maintenance_port: Arc::new(NoopStorageMaintenancePort),
            worktree_port: Arc::new(UnsupportedWorktreePort),
            external_browser_port: Arc::new(UnsupportedExternalBrowserPort),
            effective_log_level: HostLogLevel::Info,
            log_level_elevated: false,
        }
    }
}

/// 控制面应用编排门面。
pub struct ControlPlaneApp {
    config: AppConfig,
    trust: Arc<TrustGate>,
    control_store: Arc<dyn ControlStore>,
    harness_port: Arc<dyn HarnessPort>,
    blob_lease: Arc<dyn BlobLeasePort>,
    lease_groups: leases::LeaseGroups,
    #[cfg(feature = "test-support")]
    local_body_ready: std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    snapshot_reader: Arc<dyn SnapshotReadSource>,
    workspace_fs: Arc<dyn WorkspaceFsPort>,
    idempotency: Arc<TwoTierIdempotencyService>,
    session_hub: Arc<SessionHub>,
    device_revisions: watch::Sender<u64>,
    session_catalog: session_catalog::SessionCatalogCache,
    pending_pairings: Arc<PendingPairingRegistry>,
    trust_write_lock: Mutex<()>,
    shutdown_trigger: CancellationToken,
}

impl ControlPlaneApp {
    /// 装配控制面应用编排层并初始化核心会话监督中枢（默认使用零磁盘空租约端口与空只读快照端口）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(
        config: AppConfig,
        trust: Arc<TrustGate>,
        control_store: Arc<dyn ControlStore>,
        snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
        snapshot_sink: Arc<dyn SnapshotWriteSink>,
        harness_port: Arc<dyn HarnessPort>,
    ) -> Self {
        Self::with_blob_lease(
            config,
            trust,
            control_store,
            snapshot_recovery,
            snapshot_sink,
            harness_port,
            Arc::new(NoopBlobLeasePort),
        )
    }

    /// 装配控制面应用编排层，注入自定义 [`BlobLeasePort`] 与默认两级幂等协调服务。
    #[must_use]
    pub fn with_blob_lease(
        config: AppConfig,
        trust: Arc<TrustGate>,
        control_store: Arc<dyn ControlStore>,
        snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
        snapshot_sink: Arc<dyn SnapshotWriteSink>,
        harness_port: Arc<dyn HarnessPort>,
        blob_lease: Arc<dyn BlobLeasePort>,
    ) -> Self {
        let idempotency = Arc::new(TwoTierIdempotencyService::new(Arc::clone(&control_store)));
        Self::with_services(
            config,
            trust,
            control_store,
            snapshot_recovery,
            snapshot_sink,
            harness_port,
            blob_lease,
            idempotency,
        )
    }

    /// 完全注入控制面全部窄端口与幂等服务实例（供自定义窗口策略单测或宿主装配）。
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn with_services(
        config: AppConfig,
        trust: Arc<TrustGate>,
        control_store: Arc<dyn ControlStore>,
        snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
        snapshot_sink: Arc<dyn SnapshotWriteSink>,
        harness_port: Arc<dyn HarnessPort>,
        blob_lease: Arc<dyn BlobLeasePort>,
        idempotency: Arc<TwoTierIdempotencyService>,
    ) -> Self {
        let session_hub = Arc::new(
            SessionHub::new(
                trust.host_boot_id(),
                config.policy,
                config.replay_ring_capacity,
                Arc::clone(&control_store),
                snapshot_recovery,
                Arc::clone(&snapshot_sink),
                Arc::clone(&harness_port),
            )
            .with_idle_reclaim_override(config.idle_reclaim_override)
            .with_shared_server_idle_reclaim_override(config.shared_server_idle_reclaim_override)
            .with_shared_server_hot_lru_capacity(config.shared_server_hot_lru_capacity)
            .with_workspace_canonicalizer(Arc::clone(&config.workspace_canonicalizer))
            .with_blob_lease(Arc::clone(&blob_lease))
            .with_worktree_port(Arc::clone(&config.worktree_port))
            .with_external_browser_port(Arc::clone(&config.external_browser_port)),
        );
        Self {
            config,
            trust,
            control_store,
            harness_port,
            blob_lease,
            lease_groups: leases::LeaseGroups::default(),
            #[cfg(feature = "test-support")]
            local_body_ready: std::sync::Mutex::default(),
            snapshot_sink,
            snapshot_reader: Arc::new(NoopSnapshotReadSource),
            workspace_fs: Arc::new(NoopWorkspaceFsPort),
            idempotency,
            session_hub,
            device_revisions: watch::Sender::new(1),
            session_catalog: session_catalog::SessionCatalogCache::default(),
            pending_pairings: Arc::new(PendingPairingRegistry::new()),
            trust_write_lock: Mutex::new(()),
            shutdown_trigger: CancellationToken::new(),
        }
    }

    /// 注入自定义 2A 配对请求注册表（供测试注入确定性时钟或共享状态）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_pending_pairings(mut self, pending_pairings: Arc<PendingPairingRegistry>) -> Self {
        self.pending_pairings = pending_pairings;
        self
    }

    /// 返回当前应用内置 2A 待审配对注册表引用。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn pending_pairings(&self) -> &Arc<PendingPairingRegistry> {
        &self.pending_pairings
    }

    /// 注入持久化快照零进程只读端口（由 `auriga-node` 运行时装配调用）。
    #[must_use]
    pub fn with_snapshot_reader(mut self, snapshot_reader: Arc<dyn SnapshotReadSource>) -> Self {
        self.session_hub
            .set_snapshot_read(Arc::clone(&snapshot_reader));
        self.snapshot_reader = snapshot_reader;
        self
    }

    /// 注入节点存储拆解账单与 L1 冷态瘦身维护端口。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_storage_maintenance(
        mut self,
        storage_maintenance_port: Arc<dyn StorageMaintenancePort>,
    ) -> Self {
        self.config.storage_maintenance_port = storage_maintenance_port;
        self
    }

    /// 注入工作区沙箱只读文件列表与源码读取端口（由 `auriga-node` 运行时装配调用）。
    #[must_use]
    pub fn with_workspace_fs(mut self, workspace_fs: Arc<dyn WorkspaceFsPort>) -> Self {
        self.workspace_fs = workspace_fs;
        self
    }

    /// 返回当前应用配置引用。
    #[must_use]
    pub const fn config(&self) -> &AppConfig {
        &self.config
    }

    /// 返回唯一信任闸门引用。
    #[must_use]
    pub fn trust(&self) -> &TrustGate {
        &self.trust
    }

    /// 返回当前应用挂载的会话监督枢纽引用。
    #[must_use]
    pub const fn session_hub(&self) -> &Arc<SessionHub> {
        &self.session_hub
    }

    #[cfg(test)]
    pub(crate) fn begin_deleting_session_for_test(
        &self,
        session_id: &str,
    ) -> Result<crate::domain::session_hub::DeletingSessionGuard, ContractErrorCategory> {
        self.session_hub.begin_deleting_session(session_id)
    }

    /// 克隆返回唯一信任闸门共享句柄（供连接注册表等后台任务订阅撤销事件）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn trust_arc(&self) -> Arc<TrustGate> {
        Arc::clone(&self.trust)
    }

    /// 订阅会话与宿主状态动态修订通知（供连接 `Watch` 推送循环使用）。
    #[must_use]
    pub fn subscribe_watch_revisions(&self) -> watch::Receiver<u64> {
        self.session_hub.subscribe_watch_revisions()
    }

    pub(crate) fn subscribe_topic_revisions(
        &self,
        topic: WatchTopic,
    ) -> Option<watch::Receiver<u64>> {
        match topic {
            WatchTopic::HostStatus => Some(self.subscribe_watch_revisions()),
            WatchTopic::PairedDevices => Some(self.device_revisions.subscribe()),
            WatchTopic::SessionsSummary => Some(self.session_hub.subscribe_summary_revisions()),
            WatchTopic::AttentionDigest | WatchTopic::Unknown => None,
        }
    }

    pub(crate) fn notify_devices_updated(&self) {
        self.device_revisions
            .send_modify(|rev| *rev = rev.wrapping_add(1));
        // 修复或撤销信任记录也可能改变宿主的篡改计数。
        self.session_hub.notify_host_updated();
    }

    /// 返回当前活跃驻留内存的会话数量（供宿主后台空闲维护周期安全判定，零副作用）。
    #[must_use]
    pub async fn active_session_count(&self) -> u32 {
        self.session_hub.active_session_count().await
    }

    /// 每个测试节点最多选择一个合成请求键。只暂停第一次取得执行资格的调用。
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn observe_test_command(
        &self,
        client: &str,
        request: &str,
        events: tokio::sync::mpsc::Sender<&'static str>,
        release: tokio::sync::oneshot::Receiver<()>,
    ) -> bool {
        self.idempotency
            .observe_key(client, request, events, release)
    }

    /// 显式卸载指定空闲会话（停机或测试构造干净冷会话恢复）。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn unload_session(&self, session_id: &str) {
        self.session_hub.unload_session(session_id).await;
    }

    /// 收敛并释放全部活跃会话的 `SessionActor` 与受管子进程组。
    pub async fn shutdown_sessions(&self) {
        self.session_hub.shutdown_all().await;
    }
}

fn map_prompt_outcome<T>(
    result: Result<T, PromptError>,
    wrap: impl FnOnce(T) -> CommandResponse,
    fallback: &str,
) -> CommandOutcome {
    use crate::ports::harness::RecoveryError;
    let message = match &result {
        Err(PromptError::Recovery(RecoveryError::MethodsUnavailable)) => {
            "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。"
        }
        Err(PromptError::Recovery(RecoveryError::Failed(
            ContractErrorCategory::InternalUnavailable,
        ))) => "本次会话恢复失败，请稍后重试原会话。",
        _ => fallback,
    };
    map_outcome(result.map_err(Into::into), wrap, message)
}

fn map_outcome<T, F>(
    res: Result<T, ContractErrorCategory>,
    wrap: F,
    err_msg: &str,
) -> CommandOutcome
where
    F: FnOnce(T) -> CommandResponse,
{
    match res {
        Ok(val) => CommandOutcome::Ok {
            response: wrap(val),
        },
        Err(category) => {
            let public_msg = match category {
                ContractErrorCategory::HarnessAuthRequired => "Harness 凭证未认证 (401)",
                ContractErrorCategory::HarnessTosRestricted => {
                    "Harness 触发服务条款或账号限制 (403/ToS)"
                }
                ContractErrorCategory::HarnessQuotaExhausted => "Harness 触发配额或速率上限 (429)",
                _ => err_msg,
            };
            err_outcome(category, public_msg)
        }
    }
}

fn unauthorized_outcome(msg: &str) -> CommandOutcome {
    CommandOutcome::Err {
        category: ContractErrorCategory::Unauthorized,
        message: msg.to_owned(),
    }
}

fn err_outcome(category: ContractErrorCategory, msg: &str) -> CommandOutcome {
    CommandOutcome::Err {
        category,
        message: msg.to_owned(),
    }
}

fn build_session_summary(
    record: SessionRecord,
    workspace_path: String,
    live: Option<&SessionLiveSummary>,
    cfg_snap: Option<&SessionConfigSnapshot>,
    fallback_gen: TimelineGeneration,
    default_caps: Option<&HarnessCapabilities>,
) -> SessionSummary {
    let capabilities = live
        .and_then(|l| l.capabilities.clone())
        .or_else(|| cfg_snap.and_then(|c| c.capabilities.clone()))
        .or_else(|| default_caps.cloned())
        .unwrap_or_default();
    let model = live
        .and_then(|l| l.model.clone())
        .or_else(|| cfg_snap.and_then(|c| c.display_model().map(str::to_owned)))
        .or_else(|| capabilities.default_model.clone());
    let permission_mode = live
        .and_then(|l| l.permission_mode.clone())
        .or_else(|| cfg_snap.and_then(|c| c.display_permission_mode().map(str::to_owned)))
        .or_else(|| capabilities.default_permission_mode.clone());
    let session_options = live
        .map(|l| l.session_options.clone())
        .or_else(|| cfg_snap.map(SessionConfigSnapshot::display_session_options))
        .unwrap_or_default();
    SessionSummary {
        session_id: record.session_id,
        workspace_path,
        harness_id: record.harness_id,
        title: record.title,
        archived: record.archived,
        generation: live.map_or(fallback_gen, |l| l.generation),
        is_running: live.is_some_and(|l| l.is_running),
        pending_approvals: live.map_or(0, |l| l.pending_approvals),
        queued_inputs: live.map_or(0, |l| l.queued_inputs),
        capabilities,
        model,
        permission_mode,
        session_options,
        git_branch: record.git_branch,
        is_worktree: record.is_worktree,
        worktree_path: record.worktree_path,
        worktree_cleaned: record.worktree_cleaned,
        idle_warning: live.and_then(|l| l.idle_warning),
    }
}

/// 校验 `host_backup_create` 输出路径必须为包含文件名的合法物理绝对路径，拦截控制字符、`~` 与相对路径。
fn validate_host_backup_output_path(raw: &str) -> Result<&str, ContractErrorCategory> {
    if raw.chars().any(char::is_control) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('~')
        || trimmed.ends_with('/')
        || trimmed.ends_with('\\')
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(trimmed)
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}
