//! 核心控制面应用服务编排层（`app`）。
//!
//! 严格遵循四层单向目录约束：`ingress → app → domain → ports`（严禁引用 `crate::ingress`）。
//! 对外所有用例操作均强制要求由 `domain::trust` 唯一签发的不可伪造能力令牌。

mod session_catalog;

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{
    AccessScope, ApprovalDecideParams, ApprovalDecidedResult, AttentionDigestEnvelope,
    AttentionUrgency, BlobLeaseReleaseParams, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, DeviceApproveParams, DeviceListResult, DeviceRevokeParams,
    DeviceRevokeResult, ElicitationOpenUrlParams, ElicitationOpenUrlResult,
    ElicitationRespondParams, ElicitationRespondedResult, EmptyCommandAck,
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
    SessionDeleteHardParams, SessionDeletedResult, SessionForkParams, SessionForkedResult,
    SessionHistoryPageParams, SessionHistoryPageResult, SessionListParams, SessionListResult,
    SessionPromptAcceptedResult, SessionPromptParams, SessionRenameParams, SessionRevertParams,
    SessionRevertedResult, SessionReviewParams, SessionReviewStartedResult, SessionSteerParams,
    SessionSteeredResult, SessionSubagentsListParams, SessionSubagentsListResult, SessionSummary,
    StorageCompactColdParams, StorageCompactColdResult, StorageStatsResult, StreamResumeCursor,
    TimelineGeneration, TurnPageDirectionWire, WatchState, WatchTopic, WorkspaceFilesListParams,
    WorkspaceFilesListResult, WorkspaceReadFileParams, WorkspaceReadFileResult,
};
use base64::Engine as _;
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
use crate::ports::blob::{BlobLeasePort, NoopBlobLeasePort, StagedBlobInfo};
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
    /// 远程纯协议网关热插拔窄端口（默认占位禁用，由 `auriga-host` 注入控制器）。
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
    pub fn with_pending_pairings(mut self, pending_pairings: Arc<PendingPairingRegistry>) -> Self {
        self.pending_pairings = pending_pairings;
        self
    }

    /// 返回当前应用内置 2A 待审配对注册表引用。
    #[must_use]
    pub const fn pending_pairings(&self) -> &Arc<PendingPairingRegistry> {
        &self.pending_pairings
    }

    /// 注入持久化快照零进程只读端口（由 `auriga-host` 运行时装配调用）。
    #[must_use]
    pub fn with_snapshot_reader(mut self, snapshot_reader: Arc<dyn SnapshotReadSource>) -> Self {
        self.session_hub
            .set_snapshot_read(Arc::clone(&snapshot_reader));
        self.snapshot_reader = snapshot_reader;
        self
    }

    /// 注入节点存储拆解账单与 L1 冷态瘦身维护端口。
    #[must_use]
    pub fn with_storage_maintenance(
        mut self,
        storage_maintenance_port: Arc<dyn StorageMaintenancePort>,
    ) -> Self {
        self.config.storage_maintenance_port = storage_maintenance_port;
        self
    }

    /// 注入工作区沙箱只读文件列表与源码读取端口（由 `auriga-host` 运行时装配调用）。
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

    /// 在受 `(clientId, requestId)` 两级有界幂等与在途防重保护下执行控制指令。
    pub async fn execute_idempotent_command(
        &self,
        grant: &ConnectionGrant,
        request_id: &str,
        command: CommandPayload,
    ) -> CommandOutcome {
        if !self.trust.is_grant_current(grant) {
            return CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message: "连接授权已失效".to_owned(),
            };
        }
        let client_id = grant.client_id();
        let command_for_exec = command.clone();
        self.idempotency
            .execute(client_id, request_id, &command, move || async move {
                self.dispatch_authorized_command(grant, command_for_exec)
                    .await
            })
            .await
    }

    async fn dispatch_authorized_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        if !self.trust.is_grant_current(grant) {
            return CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message: "连接授权已失效".to_owned(),
            };
        }
        match command {
            CommandPayload::HostStatus(_)
            | CommandPayload::HostDoctor(_)
            | CommandPayload::HostShutdown(_)
            | CommandPayload::HostBackupCreate(_)
            | CommandPayload::HarnessConfigList(_)
            | CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_)
            | CommandPayload::SessionList(_)
            | CommandPayload::ExternalSessionsList(_)
            | CommandPayload::ExternalSessionPreview(_)
            | CommandPayload::WorkspaceFilesList(_)
            | CommandPayload::WorkspaceReadFile(_) => {
                self.dispatch_admin_or_read_command(grant, command).await
            }
            CommandPayload::DeviceList(_)
            | CommandPayload::DeviceApprove(_)
            | CommandPayload::DeviceRevoke(_)
            | CommandPayload::RemoteStatus(_)
            | CommandPayload::RemoteEnable(_)
            | CommandPayload::RemoteDisable(_)
            | CommandPayload::RemotePairingCode(_)
            | CommandPayload::PairingRequestsList(_)
            | CommandPayload::PairingRequestDecide(_)
            | CommandPayload::HarnessConfigUpdate(_)
            | CommandPayload::HarnessConfigRemove(_)
            | CommandPayload::HarnessReloadEnv(_) => {
                self.dispatch_device_admin_command(grant, command).await
            }
            CommandPayload::SessionCreate(_)
            | CommandPayload::SessionRename(_)
            | CommandPayload::SessionConfigUpdate(_)
            | CommandPayload::SessionPrompt(_)
            | CommandPayload::SessionCancel(_)
            | CommandPayload::SessionSteer(_)
            | CommandPayload::SessionFork(_)
            | CommandPayload::SessionRevert(_)
            | CommandPayload::SessionReview(_)
            | CommandPayload::ApprovalDecide(_)
            | CommandPayload::ElicitationRespond(_)
            | CommandPayload::BlobLeaseRelease(_)
            | CommandPayload::HostListDirectories(_)
            | CommandPayload::HostCreateDirectory(_) => {
                self.dispatch_session_write_command(grant, command).await
            }
            CommandPayload::PushTargetRegister(params) => map_outcome(
                self.push_target_register(grant, params).await,
                CommandResponse::PushTargetRegister,
                "绑定推送目标失败",
            ),
            CommandPayload::PushTargetUnregister(_) => map_outcome(
                self.push_target_unregister(grant).await,
                CommandResponse::PushTargetUnregister,
                "注销推送目标失败",
            ),
            CommandPayload::SessionArchive(_)
            | CommandPayload::SessionDeleteHard(_)
            | CommandPayload::ExternalSessionPrompt(_) => {
                self.dispatch_lifecycle_write_command(grant, command).await
            }
            CommandPayload::StorageStats(_) | CommandPayload::StorageCompactCold(_) => {
                self.dispatch_storage_command(grant, command).await
            }
            CommandPayload::ElicitationOpenUrl(params) => {
                if grant.owner_token().is_none() {
                    return unauthorized_outcome("仅本机桌面所有者可执行外部网页授权跳转");
                }
                map_outcome(
                    self.session_hub.open_elicitation_url(params).await,
                    CommandResponse::ElicitationOpenUrl,
                    "打开外部授权页面失败",
                )
            }
        }
    }

    async fn dispatch_session_write_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(write) = grant.write_token() else {
            let msg = match command {
                CommandPayload::ApprovalDecide(_) => "当前连接范围无权限审批裁决资格",
                CommandPayload::ElicitationRespond(_) => "当前连接范围无结构化提问回答权限",
                CommandPayload::BlobLeaseRelease(_) => "当前连接范围无附件租约释放权限",
                CommandPayload::HostListDirectories(_) => "当前连接范围无宿主机目录浏览权限",
                CommandPayload::HostCreateDirectory(_) => "当前连接范围无宿主机目录创建权限",
                _ => "当前连接范围无会话写入权限",
            };
            return unauthorized_outcome(msg);
        };
        match command {
            CommandPayload::SessionCreate(params) => {
                match self.session_create_detailed(write, params).await {
                    Ok(res) => CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(res),
                    },
                    Err(err) => err_outcome(err.category(), err.public_message()),
                }
            }
            CommandPayload::SessionRename(params) => map_outcome(
                self.session_rename(write, params).await,
                CommandResponse::SessionRename,
                "重命名会话失败",
            ),
            CommandPayload::SessionConfigUpdate(params) => map_outcome(
                self.session_config_update(write, params).await,
                CommandResponse::SessionConfigUpdate,
                "更新会话配置失败",
            ),
            CommandPayload::SessionPrompt(params) => map_prompt_outcome(
                self.session_prompt_detailed(grant, write, params).await,
                CommandResponse::SessionPrompt,
                "提交提示词失败",
            ),
            CommandPayload::SessionCancel(params) => map_outcome(
                self.session_cancel(write, params).await,
                CommandResponse::SessionCancel,
                "取消会话失败",
            ),
            CommandPayload::SessionSteer(params) => map_outcome(
                self.session_steer(grant, write, params).await,
                CommandResponse::SessionSteer,
                "活跃回合实时插话失败",
            ),
            CommandPayload::SessionFork(params) => map_outcome(
                self.session_fork(write, params).await,
                CommandResponse::SessionFork,
                "派生分支会话失败",
            ),
            CommandPayload::SessionRevert(params) => map_outcome(
                self.session_revert(write, params).await,
                CommandResponse::SessionRevert,
                "回退会话历史失败",
            ),
            CommandPayload::SessionReview(params) => map_outcome(
                self.session_review(write, params).await,
                CommandResponse::SessionReview,
                "启动原生代码审查失败",
            ),
            CommandPayload::ApprovalDecide(params) => map_outcome(
                self.approval_decide(grant, write, params).await,
                CommandResponse::ApprovalDecide,
                "权限审批裁决被拒绝",
            ),
            CommandPayload::ElicitationRespond(params) => map_outcome(
                self.elicitation_respond(write, grant.owner_token().is_some(), params)
                    .await,
                CommandResponse::ElicitationRespond,
                "提交结构化提问裁决失败",
            ),
            CommandPayload::BlobLeaseRelease(params) => map_outcome(
                self.release_ephemeral_blob(grant, write, params).await,
                CommandResponse::BlobLeaseRelease,
                "释放临时附件租约失败",
            ),
            CommandPayload::HostListDirectories(params) => map_outcome(
                self.host_list_directories(write, params).await,
                CommandResponse::HostListDirectories,
                "浏览宿主机目录失败",
            ),
            CommandPayload::HostCreateDirectory(params) => {
                match self.host_create_directory_detailed(write, params).await {
                    Ok(res) => CommandOutcome::Ok {
                        response: CommandResponse::HostCreateDirectory(res),
                    },
                    Err(err) => err_outcome(err.category(), err.public_message()),
                }
            }
            _ => unreachable!("仅会话写入与审批/租约指令应分发到此路由"),
        }
    }

    async fn dispatch_storage_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::StorageStats(_) => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无存储账单查看权限");
                }
                map_outcome(
                    self.storage_stats(grant).await,
                    CommandResponse::StorageStats,
                    "查询节点存储账单失败",
                )
            }
            CommandPayload::StorageCompactCold(params) => {
                if grant.write_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无冷态存储瘦身权限");
                }
                map_outcome(
                    self.storage_compact_cold(grant, params).await,
                    CommandResponse::StorageCompactCold,
                    "执行冷态存储瘦身失败",
                )
            }
            _ => unreachable!("仅存储账单与冷态瘦身指令应分发到存储维护路由"),
        }
    }

    async fn dispatch_lifecycle_write_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::SessionArchive(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话归档权限");
                };
                map_outcome(
                    self.session_archive(write, params).await,
                    CommandResponse::SessionArchive,
                    "更新会话归档状态失败",
                )
            }
            CommandPayload::SessionDeleteHard(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话删除权限");
                };
                map_outcome(
                    self.session_delete_hard(write, params).await,
                    CommandResponse::SessionDeleteHard,
                    "硬删除会话失败",
                )
            }
            CommandPayload::ExternalSessionPrompt(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无外部会话恢复与写入权限");
                };
                map_prompt_outcome(
                    self.external_session_prompt_detailed(grant, write, params)
                        .await,
                    CommandResponse::ExternalSessionPrompt,
                    "恢复或提示外部原生会话失败",
                )
            }
            _ => unreachable!("仅归档、硬删除与外部会话提示应分发到生命周期写命令路由"),
        }
    }

    async fn dispatch_admin_or_read_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::HostStatus(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_status(admin).await,
                    CommandResponse::HostStatus,
                    "查询宿主状态失败",
                )
            }
            CommandPayload::HostDoctor(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_doctor(admin).await,
                    CommandResponse::HostDoctor,
                    "执行宿主诊断失败",
                )
            }
            CommandPayload::HostShutdown(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.request_host_shutdown(admin),
                    CommandResponse::HostShutdown,
                    "请求宿主停机失败",
                )
            }
            CommandPayload::HostBackupCreate(params) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_backup_create(admin, params).await,
                    CommandResponse::HostBackupCreate,
                    "创建宿主一致性备份失败",
                )
            }
            CommandPayload::HarnessConfigList(_) => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无 Harness 能力查询权限");
                }
                map_outcome(
                    self.harness_config_list(grant).await,
                    CommandResponse::HarnessConfigList,
                    "查询 Harness 运行配置失败",
                )
            }
            CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_)
            | CommandPayload::SessionList(_)
            | CommandPayload::ExternalSessionsList(_)
            | CommandPayload::ExternalSessionPreview(_)
            | CommandPayload::WorkspaceFilesList(_)
            | CommandPayload::WorkspaceReadFile(_) => {
                self.dispatch_read_command(grant, command).await
            }
            _ => err_outcome(
                ContractErrorCategory::InvalidRequest,
                "未受支持的只读或管理命令",
            ),
        }
    }

    async fn dispatch_read_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(read) = grant.read_token() else {
            let msg = match command {
                CommandPayload::SessionHistoryPage(_) => "当前连接范围无会话历史只读权限",
                CommandPayload::SessionSubagentsList(_) => "当前连接范围无子 Agent 侧表只读权限",
                CommandPayload::SessionList(_) => "当前连接范围无会话列表只读权限",
                CommandPayload::ExternalSessionsList(_) => "当前连接范围无外部原生会话列表只读权限",
                CommandPayload::ExternalSessionPreview(_) => {
                    "当前连接范围无外部原生会话只读预览权限"
                }
                CommandPayload::WorkspaceFilesList(_) => "当前连接范围无工作区文件列表只读权限",
                CommandPayload::WorkspaceReadFile(_) => "当前连接范围无工作区文件只读读取权限",
                _ => "当前连接范围无只读查询权限",
            };
            return unauthorized_outcome(msg);
        };
        match command {
            CommandPayload::SessionHistoryPage(params) => map_outcome(
                self.session_history_page(read, params).await,
                CommandResponse::SessionHistoryPage,
                "查询会话历史分页失败",
            ),
            CommandPayload::SessionSubagentsList(params) => map_outcome(
                self.session_subagents_list(read, params).await,
                CommandResponse::SessionSubagentsList,
                "查询子 Agent 侧表失败",
            ),
            CommandPayload::SessionList(params) => map_outcome(
                self.session_list(read, params).await,
                CommandResponse::SessionList,
                "查询会话列表失败",
            ),
            CommandPayload::ExternalSessionsList(params) => map_outcome(
                self.external_sessions_list(read, params).await,
                CommandResponse::ExternalSessionsList,
                "列举外部原生会话失败",
            ),
            CommandPayload::ExternalSessionPreview(params) => map_outcome(
                self.external_session_preview(read, params).await,
                CommandResponse::ExternalSessionPreview,
                "预览外部原生会话失败",
            ),
            CommandPayload::WorkspaceFilesList(params) => map_outcome(
                self.workspace_files_list(read, params).await,
                CommandResponse::WorkspaceFilesList,
                "查询工作区文件列表失败",
            ),
            CommandPayload::WorkspaceReadFile(params) => map_outcome(
                self.workspace_read_file(read, params).await,
                CommandResponse::WorkspaceReadFile,
                "读取工作区文件失败",
            ),
            _ => unreachable!("仅只读查询指令应分发到此路由"),
        }
    }

    async fn dispatch_device_admin_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(admin) = grant.admin_token() else {
            return unauthorized_outcome("缺少本机管理令牌");
        };
        match command {
            CommandPayload::DeviceList(_) => map_outcome(
                self.device_list(admin),
                CommandResponse::DeviceList,
                "查询已配对设备列表失败",
            ),
            CommandPayload::DeviceApprove(params) => map_outcome(
                self.device_approve(admin, params).await,
                CommandResponse::DeviceApprove,
                "批准设备配对失败",
            ),
            CommandPayload::DeviceRevoke(params) => map_outcome(
                self.device_revoke(admin, params).await,
                CommandResponse::DeviceRevoke,
                "撤销设备授权失败",
            ),
            CommandPayload::RemoteStatus(_) => CommandOutcome::Ok {
                response: CommandResponse::RemoteStatus(self.remote_status(admin)),
            },
            CommandPayload::RemoteEnable(params) => match self.remote_enable(admin, params).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::RemoteEnable(res),
                },
                Err((cat, msg)) => err_outcome(cat, &msg),
            },
            CommandPayload::RemoteDisable(_) => match self.remote_disable(admin).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::RemoteDisable(res),
                },
                Err((cat, msg)) => err_outcome(cat, &msg),
            },
            CommandPayload::RemotePairingCode(params) => map_outcome(
                self.remote_pairing_code(admin, params),
                CommandResponse::RemotePairingCode,
                "生成远程配对窗口码失败",
            ),
            CommandPayload::PairingRequestsList(_) => map_outcome(
                self.pairing_requests_list(admin),
                CommandResponse::PairingRequestsList,
                "查询待审配对请求列表失败",
            ),
            CommandPayload::PairingRequestDecide(params) => map_outcome(
                self.pairing_request_decide(admin, params).await,
                CommandResponse::PairingRequestDecide,
                "裁决待审配对请求失败",
            ),
            CommandPayload::HarnessConfigUpdate(params) => map_outcome(
                self.harness_config_update(admin, params).await,
                CommandResponse::HarnessConfigUpdate,
                "更新本地 Harness 运行配置失败",
            ),
            CommandPayload::HarnessConfigRemove(params) => map_outcome(
                self.harness_config_remove(admin, params).await,
                CommandResponse::HarnessConfigRemove,
                "移除本地 Harness 集成配置失败",
            ),
            CommandPayload::HarnessReloadEnv(params) => map_outcome(
                self.harness_reload_env(admin, params).await,
                CommandResponse::HarnessReloadEnv,
                "重载本机登录环境失败",
            ),
            _ => unreachable!("仅设备与 Harness 管理指令应进入管理分发路由"),
        }
    }

    /// 返回宿主停机通知取消令牌（当受理 `HostShutdown` 指令时触发）。
    #[must_use]
    pub fn shutdown_trigger(&self) -> CancellationToken {
        self.shutdown_trigger.clone()
    }

    /// 查询宿主实时运行概要状态（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 内部状态异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn host_status(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<HostStatusSnapshot, ContractErrorCategory> {
        let active_sessions = self.session_hub.active_session_count().await;
        Ok(self.build_host_status_snapshot(active_sessions))
    }

    fn build_host_status_snapshot(&self, active_sessions: u32) -> HostStatusSnapshot {
        let (identity_fingerprint, key_protection) =
            self.config.node_key_signer.as_ref().map_or_else(
                || (None, KeyProtectionLevel::Unknown),
                |signer| {
                    (
                        Some(signer.identity_fingerprint().to_owned()),
                        signer.protection_level(),
                    )
                },
            );
        let remote_snap = self.config.remote_gateway_port.current_status();
        let remote_gateway_enabled =
            remote_snap.enabled || (self.config.remote_gateway_enabled_probe)();
        HostStatusSnapshot {
            node_id: self.config.node_id.clone(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions,
            remote_gateway_enabled,
            identity_fingerprint,
            key_protection,
            trust_tampered_count: self.trust.tampered_record_count(),
            remote_listen_addr: remote_snap.listen_addr,
            remote_tls_spki_fingerprint: remote_snap.tls_spki_fingerprint,
            effective_log_level: self.config.effective_log_level,
            log_level_elevated: self.config.log_level_elevated
                || self.config.effective_log_level.is_elevated(),
        }
    }

    /// 执行脱敏宿主环境异步诊断汇总（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]，并透传宿主诊断错误。
    pub async fn host_doctor(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<HostDoctorSummary, ContractErrorCategory> {
        let control_store = Arc::clone(&self.control_store);
        spawn_blocking(move || control_store.readiness())
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        let mut summary = (self.config.doctor_probe)().await?;
        if let Some(signer) = &self.config.node_key_signer {
            if summary.identity_fingerprint.is_none() {
                summary.identity_fingerprint = Some(signer.identity_fingerprint().to_owned());
            }
            if summary.key_protection == KeyProtectionLevel::Unknown {
                summary.key_protection = signer.protection_level();
            }
            if summary.key_protection == KeyProtectionLevel::DegradedKeyFile {
                summary.key_degraded = true;
            }
        }
        summary.trust_tampered_count = summary
            .trust_tampered_count
            .max(self.trust.tampered_record_count());
        if self.config.effective_log_level != HostLogLevel::Info
            && summary.effective_log_level == HostLogLevel::Info
            && !summary.log_level_elevated
        {
            summary.effective_log_level = self.config.effective_log_level;
            summary.log_level_elevated = self.config.log_level_elevated;
        }
        summary.log_level_elevated |= summary.effective_log_level.is_elevated();
        Ok(summary)
    }

    /// 查询节点内置 Harness 配置与能力状态。
    ///
    /// - 持有 [`LocalAdminToken`]（`LocalOwner` / `LocalAdmin`）：返回包含 `custom_program`、`detected_program` 与 `default_permission_mode` 的完整视图；
    /// - 仅持有会话读权限（如 `RemoteClient`）：允许只读获取 `{ harnessId, enabled, defaultPermissionMode, capabilities }`，并强制抹除宿主机本地物理路径；
    /// - 无管理及读权限（如 `RemoteNotifier`）：拒绝并返回 [`ContractErrorCategory::Unauthorized`]。
    ///
    /// # Errors
    ///
    /// 权限不足或底层适配器不支持/不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn harness_config_list(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<HarnessConfigListResult, ContractErrorCategory> {
        if grant.read_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let mut harnesses = self.harness_port.list_harness_configs().await?;
        let mut available_catalog = self.harness_port.list_harness_catalog().await?;
        // 失败关闭：无本机管理令牌（如 RemoteClient）一律抹除宿主机本地物理路径与自定义启动参数。
        if grant.admin_token().is_none() {
            for item in &mut harnesses {
                item.custom_program = None;
                item.detected_program = None;
                item.custom_args.clear();
            }
            for entry in &mut available_catalog {
                entry.detected_program = None;
                entry.default_args.clear();
            }
        }
        Ok(HarnessConfigListResult {
            harnesses,
            available_catalog,
        })
    }

    /// 更新本机节点指定 Harness 运行配置（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、包含被禁用的批处理扩展名或底层不可用时返回 [`ContractErrorCategory`]。
    pub async fn harness_config_update(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessConfigUpdateParams,
    ) -> Result<HarnessRuntimeConfigItem, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        self.harness_port.update_harness_config(params).await
    }

    /// 按需移除本地声明式 Harness 集成项（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// `harness_id` 空白时返回 [`ContractErrorCategory::InvalidRequest`]；底层适配器未实现时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn harness_config_remove(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessConfigRemoveParams,
    ) -> Result<HarnessConfigRemoveResult, ContractErrorCategory> {
        let trimmed = params.harness_id.trim();
        if trimmed.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        self.harness_port
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: trimmed.to_owned(),
            })
            .await
    }

    /// 显式重载本机登录环境并平滑换代受影响驱动（需持 [`LocalAdminToken`]，D9）。
    ///
    /// # Errors
    ///
    /// 指定了空白 `harness_id` 时返回 [`ContractErrorCategory::InvalidRequest`]；底层适配器未实现时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn harness_reload_env(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessReloadEnvParams,
    ) -> Result<HarnessReloadEnvResult, ContractErrorCategory> {
        let normalized_id = match params.harness_id {
            Some(id) => {
                let trimmed = id.trim();
                if trimmed.is_empty() {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        self.harness_port
            .reload_env(HarnessReloadEnvParams {
                harness_id: normalized_id,
            })
            .await
    }

    /// 查询已配对与已撤销设备列表及启动篡改计数（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 信任账本内存锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn device_list(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<DeviceListResult, ContractErrorCategory> {
        let devices = self.trust.list_device_summaries()?;
        Ok(DeviceListResult {
            devices,
            tampered_record_count: self.trust.tampered_record_count(),
        })
    }

    /// 批准新设备配对或重配对已有设备（持 `trust_write_lock` 串行化持久化签名提交、单调更新内存、广播失效与通知 Watch）。
    ///
    /// # Errors
    ///
    /// 设备标识空白、角色非法、公钥无效或持久化/节点密钥不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn device_approve(
        &self,
        admin: &LocalAdminToken,
        params: DeviceApproveParams,
    ) -> Result<PairedDeviceSummary, ContractErrorCategory> {
        let _write_guard = self.trust_write_lock.lock().await;
        self.device_approve_holding_lock(admin, params).await
    }

    async fn device_approve_holding_lock(
        &self,
        admin: &LocalAdminToken,
        params: DeviceApproveParams,
    ) -> Result<PairedDeviceSummary, ContractErrorCategory> {
        if params.device_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let role_str = match params.role {
            RemotePeerRole::Client => "client",
            RemotePeerRole::Notifier => "notifier",
            RemotePeerRole::Unknown => return Err(ContractErrorCategory::InvalidRequest),
        };
        let spki_der = decode_and_canonicalize_p256_spki_b64(&params.public_key_b64)?;
        let canonical_b64 = STANDARD.encode(&spki_der);
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let now_ms = current_unix_ms();
        let store = Arc::clone(&self.control_store);
        let write_req = PairedDeviceWrite {
            device_id: params.device_id,
            role: role_str.to_owned(),
            public_key_b64: canonical_b64.clone(),
            push_target_id: None,
            updated_at_ms: now_ms,
        };
        let dev_id_for_sign = write_req.device_id.clone();
        let role_for_sign = write_req.role.clone();
        let sign_fn = Box::new(move |next_gen: u64| {
            sign_trust_record(
                signer.as_ref(),
                &dev_id_for_sign,
                &role_for_sign,
                &canonical_b64,
                next_gen,
                false,
                None,
            )
            .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
        });
        let persisted =
            spawn_blocking(move || store.approve_or_repair_device_record(write_req, sign_fn))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

        let summary = self
            .trust
            .apply_persisted_device_record(admin, &persisted)?;
        self.notify_devices_updated();
        Ok(summary)
    }

    fn map_remote_status_snapshot(
        &self,
        snap: RemoteGatewayStatusSnapshot,
    ) -> RemoteGatewayStatusResult {
        RemoteGatewayStatusResult {
            enabled: snap.enabled,
            listen_addr: snap.listen_addr,
            tls_mode: snap.tls_mode,
            tls_spki_fingerprint: snap.tls_spki_fingerprint,
            active_remote_connections: snap.active_remote_connections,
            active_pairing_windows: self.pending_pairings.active_window_count(),
        }
    }

    /// 查询远程纯协议网关当前运行状态（需持 [`LocalAdminToken`]）。
    #[must_use]
    pub fn remote_status(&self, _admin: &LocalAdminToken) -> RemoteGatewayStatusResult {
        let snap = self.config.remote_gateway_port.current_status();
        self.map_remote_status_snapshot(snap)
    }

    /// 热开启 Direct TLS 1.3 纯协议远程网关（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、证书加载或端口绑定失败时返回 `(ContractErrorCategory, String)`。
    pub async fn remote_enable(
        &self,
        _admin: &LocalAdminToken,
        params: RemoteEnableParams,
    ) -> Result<RemoteGatewayStatusResult, (ContractErrorCategory, String)> {
        let req = RemoteEnableRequest {
            listen_addr: params.listen_addr,
            tls_cert_pem_path: params.tls_cert_pem_path,
            tls_key_pem_path: params.tls_key_pem_path,
        };
        let snap = self.config.remote_gateway_port.enable(req).await?;
        self.session_hub.notify_host_updated();
        Ok(self.map_remote_status_snapshot(snap))
    }

    /// 热关闭远程纯协议网关、排空并释放监听端口（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 网关排空关闭失败时返回 `(ContractErrorCategory, String)`。
    pub async fn remote_disable(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<RemoteGatewayStatusResult, (ContractErrorCategory, String)> {
        let snap = self.config.remote_gateway_port.disable().await?;
        self.session_hub.notify_host_updated();
        Ok(self.map_remote_status_snapshot(snap))
    }

    /// 签发短期 2A 在线配对码窗口（需持 [`LocalAdminToken`] 且远程网关处于开启状态）。
    ///
    /// # Errors
    ///
    /// 远程网关未开启或 `ttl_seconds` 超出 `[min_pairing_ttl_seconds, 600]` 返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn remote_pairing_code(
        &self,
        _admin: &LocalAdminToken,
        params: RemotePairingCodeParams,
    ) -> Result<RemotePairingCodeResult, ContractErrorCategory> {
        let snap = self.config.remote_gateway_port.current_status();
        if !snap.enabled {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let spki_hex = snap
            .tls_spki_fingerprint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        let advertise_url = if let Some(url) = params.advertise_url {
            let trimmed = url.trim().to_owned();
            if trimmed.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            trimmed
        } else {
            let listen_addr = snap
                .listen_addr
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or(ContractErrorCategory::InvalidRequest)?;
            format!("https://{listen_addr}")
        };
        let ttl = params.ttl_seconds.unwrap_or(DEFAULT_PAIRING_TTL_SECONDS);
        self.pending_pairings.issue_window(
            &self.config.node_id,
            &advertise_url,
            spki_hex,
            ttl,
            self.config.min_pairing_ttl_seconds,
        )
    }

    /// 查询当前未过期在线待审配对请求列表（需持 [`LocalAdminToken`]，绝不含 `pollToken`）。
    ///
    /// # Errors
    ///
    /// 内部锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn pairing_requests_list(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<PairingRequestsListResult, ContractErrorCategory> {
        let requests = self.pending_pairings.list_pending_summaries()?;
        Ok(PairingRequestsListResult { requests })
    }

    /// 在本机管理端裁决待审在线配对请求（无死锁、支持单向最小权限降级、先原子写签名信任账本后再移出待审队列）。
    ///
    /// # Errors
    ///
    /// 携带 `Unknown`、拒绝配对附带 `granted_role`、尝试 `Notifier -> Client` 越权提级或请求不存在/已过期，
    /// 返回 [`ContractErrorCategory::InvalidRequest`]；写库失败保持原 `Pending` 状态并返回对应错误。
    pub async fn pairing_request_decide(
        &self,
        admin: &LocalAdminToken,
        params: PairingRequestDecideParams,
    ) -> Result<PairingRequestDecidedResult, ContractErrorCategory> {
        // 入口前置失败关闭：Unknown 与拒绝时携带 granted_role 不等待锁、不查询队列，直接拒绝。
        if matches!(params.granted_role, Some(RemotePeerRole::Unknown))
            || (!params.approve && params.granted_role.is_some())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let _write_guard = self.trust_write_lock.lock().await;
        let pending = self
            .pending_pairings
            .get_pending_for_decision(&params.request_id)?;
        let effective_role_opt =
            resolve_pairing_granted_role(pending.role, params.approve, params.granted_role)?;

        if params.approve {
            let effective_role = effective_role_opt.ok_or(ContractErrorCategory::InvalidRequest)?;
            let summary = self
                .device_approve_holding_lock(
                    admin,
                    DeviceApproveParams {
                        device_id: pending.device_id.clone(),
                        role: effective_role,
                        public_key_b64: pending.public_key_b64.clone(),
                    },
                )
                .await?;
            let status = self
                .pending_pairings
                .finalize_approved_decision(pending, effective_role)?;
            Ok(PairingRequestDecidedResult {
                request_id: params.request_id,
                status,
                approved_device: Some(summary),
            })
        } else {
            let status = self
                .pending_pairings
                .mark_decided(&params.request_id, false)?;
            Ok(PairingRequestDecidedResult {
                request_id: params.request_id,
                status,
                approved_device: None,
            })
        }
    }

    /// 供宿主远程网关适配器提交在线 2A 待审配对请求（无任何控制面授权）。
    ///
    /// # Errors
    ///
    /// 转发 [`PendingPairingRegistry::submit_request`] 的结构化 HTTP 映射错误。
    pub fn submit_remote_pairing_request(
        &self,
        pairing_token: &str,
        device_id: &str,
        role_raw: &str,
        public_key_b64: &str,
    ) -> Result<PairingSubmitOutcome, PairingSubmitError> {
        self.pending_pairings
            .submit_request(pairing_token, device_id, role_raw, public_key_b64)
    }

    /// 供宿主远程网关适配器查询在线 2A 配对请求状态（需携带匹配的 `poll_token`）。
    ///
    /// # Errors
    ///
    /// 转发 [`PendingPairingRegistry::poll_request`] 的结构化 HTTP 映射错误。
    pub fn poll_remote_pairing_request(
        &self,
        request_id: &str,
        poll_token: &str,
    ) -> Result<PairingPollOutcome, PairingPollError> {
        self.pending_pairings.poll_request(request_id, poll_token)
    }

    /// 撤销指定已配对设备并广播 `DeviceRevoked` 主动断开活跃连接（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// `device_id` 空白或持久化/签名不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn device_revoke(
        &self,
        admin: &LocalAdminToken,
        params: DeviceRevokeParams,
    ) -> Result<DeviceRevokeResult, ContractErrorCategory> {
        if params.device_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        let now_ms = current_unix_ms();
        let store = Arc::clone(&self.control_store);
        let device_id = params.device_id.clone();
        let persisted_opt = spawn_blocking(move || {
            let existing = store
                .list_paired_device_records()?
                .into_iter()
                .find(|r| r.device_id == device_id);
            let Some(prev) = existing else {
                return Ok(None);
            };
            if prev.revoked {
                return Ok(None);
            }
            let dev_for_sign = prev.device_id;
            let role_for_sign = prev.role;
            let pubkey_for_sign = prev.public_key_b64;
            let push_for_sign = prev.push_target_id;
            let sign_fn = Box::new(move |next_gen: u64| {
                sign_trust_record(
                    signer.as_ref(),
                    &dev_for_sign,
                    &role_for_sign,
                    &pubkey_for_sign,
                    next_gen,
                    true,
                    push_for_sign.as_deref(),
                )
                .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
            });
            store.revoke_paired_device_record(&device_id, now_ms, sign_fn)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|err| ContractErrorCategory::from(&err))?;

        let Some(persisted) = persisted_opt else {
            return Ok(DeviceRevokeResult {
                device_id: params.device_id,
                revoked: false,
                auth_generation: None,
            });
        };

        let summary = self
            .trust
            .apply_persisted_device_record(admin, &persisted)?;
        self.notify_devices_updated();
        Ok(DeviceRevokeResult {
            device_id: summary.device_id,
            revoked: true,
            auth_generation: Some(summary.auth_generation),
        })
    }

    /// 移动客户端（`RemoteClient`）为其自身自助登记或覆盖推送目标与 HPKE 公钥（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// 非 `RemoteClient`、连接授权失效、中继不存在或非活跃、HPKE 公钥不合法或持久化/签名失败时返回协议错误分类。
    pub async fn push_target_register(
        &self,
        grant: &ConnectionGrant,
        params: PushTargetRegisterParams,
    ) -> Result<PushTargetRegisteredResult, ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(client_device_id) = grant.device_id().map(str::to_owned) else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        let notifier_device_id = params.notifier_device_id.trim().to_owned();
        if notifier_device_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let (_raw_pk, canonical_hpke_b64) =
            decode_and_validate_p256_hpke_public_key_b64(&params.hpke_public_key_b64)?;
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let auth_generation = grant.auth_generation();
        let push_target_id = generate_random_push_target_id()?;
        let record_signature = sign_push_target_record(
            signer.as_ref(),
            &client_device_id,
            &notifier_device_id,
            &push_target_id,
            &canonical_hpke_b64,
            auth_generation,
        )?;
        let now_ms = current_unix_ms();
        let record = PushTargetRecord {
            client_device_id,
            notifier_device_id,
            push_target_id,
            hpke_public_key_b64: canonical_hpke_b64,
            auth_generation,
            record_signature,
            updated_at_ms: now_ms,
        };
        let store = Arc::clone(&self.control_store);
        let persisted = spawn_blocking(move || store.upsert_push_target_record(record))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        self.trust.apply_persisted_push_target(grant, &persisted)?;
        self.notify_devices_updated();
        self.session_hub
            .attention_tracker()
            .notify_target_registered(&persisted.notifier_device_id, &persisted.push_target_id);
        Ok(PushTargetRegisteredResult {
            push_target_id: persisted.push_target_id,
            notifier_device_id: persisted.notifier_device_id,
            updated_at_ms: persisted.updated_at_ms,
        })
    }

    /// 移动客户端（`RemoteClient`）为其自身自助注销推送目标绑定（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// 非 `RemoteClient`、连接授权失效或持久化存储失败时返回协议错误分类。
    pub async fn push_target_unregister(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<PushTargetUnregisteredResult, ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(client_device_id) = grant.device_id().map(str::to_owned) else {
            return Err(ContractErrorCategory::Unauthorized);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let removed_id =
            spawn_blocking(move || store.delete_push_target_for_client(&client_device_id))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

        let _ = self.trust.remove_push_target_for_client(grant)?;
        self.notify_devices_updated();
        Ok(PushTargetUnregisteredResult {
            removed: removed_id.is_some(),
            push_target_id: removed_id,
        })
    }

    /// 触发宿主确定性停机流程（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 当前实现总返回受理成功。
    pub fn request_host_shutdown(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        self.shutdown_trigger.cancel();
        Ok(EmptyCommandAck { accepted: true })
    }

    /// 创建主会话并初始化唯一 `SessionActor`（需持 [`SessionWriteToken`]），返回细粒度脱敏错误。
    ///
    /// # Errors
    ///
    /// 目录校验、Harness 可用性、初始配置校验、Worktree 创建、存储或执行器初始化失败时返回 [`SessionCreateError`]。
    pub async fn session_create_detailed(
        &self,
        _write: &SessionWriteToken,
        params: SessionCreateParams,
    ) -> Result<SessionCreatedResult, SessionCreateError> {
        self.session_hub
            .create_session_with_patch_detailed(
                params.workspace_path,
                params.harness_id,
                params.title,
                params.model,
                params.permission_mode,
                params.session_options,
                params.use_worktree,
                params.base_branch,
                params.new_branch,
            )
            .await
    }

    /// 创建主会话并初始化唯一 `SessionActor`（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、驱动不支持所选初始配置维度、存储失败或定序器溢出时返回 [`ContractErrorCategory`]。
    pub async fn session_create(
        &self,
        write: &SessionWriteToken,
        params: SessionCreateParams,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.session_create_detailed(write, params)
            .await
            .map_err(SessionCreateError::category)
    }

    /// 重命名指定会话展示标题（需持 [`SessionWriteToken`]，持久化更新并触发摘要广播）。
    ///
    /// # Errors
    ///
    /// 会话标识空白/不存在/正在硬删除、标题含控制字符或超长返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 存储不可用或超时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_rename(
        &self,
        _write: &SessionWriteToken,
        params: SessionRenameParams,
    ) -> Result<SessionSummary, ContractErrorCategory> {
        if params.session_id.trim().is_empty()
            || self.session_hub.is_deleting_session(&params.session_id)?
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let normalized_title = normalize_session_title(params.title)?;
        let sid = params.session_id;
        let store = Arc::clone(&self.control_store);
        let now_ms = current_unix_ms();
        let bridge = spawn_blocking(move || {
            let updated = store.update_session_title(&sid, normalized_title, now_ms)?;
            let ws_path = store
                .get_workspace(&updated.workspace_id)?
                .map_or_else(String::new, |w| w.canonical_path);
            Ok::<_, ControlStoreError>((updated, ws_path))
        });
        let (updated, ws_path) = tokio::time::timeout(Duration::from_secs(5), bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        self.session_hub.notify_watch_updated();
        let live_map = self.session_hub.live_summaries();
        let live = live_map.get(&updated.session_id);
        let cfg_map = self.session_hub.session_configs();
        let cfg_snap = cfg_map.get(&updated.session_id);
        let capabilities = self.harness_port.capabilities(&updated.harness_id).await;
        let fallback_gen = TimelineGeneration::new(self.trust.host_boot_id(), 0);
        Ok(build_session_summary(
            updated,
            ws_path,
            live,
            cfg_snap,
            fallback_gen,
            Some(&capabilities),
        ))
    }

    /// 运行期动态更新会话模型或受控权限模式（需持 [`SessionWriteToken`]，走 `Persistent` 幂等）。
    ///
    /// # Errors
    ///
    /// 参数非法、会话不存在/已归档、越界枚举返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 驱动不支持目标维度或返回 `-32601` 时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn session_config_update(
        &self,
        _write: &SessionWriteToken,
        params: SessionConfigUpdateParams,
    ) -> Result<SessionSummary, ContractErrorCategory> {
        let sid = params.session_id.clone();
        self.session_hub.update_session_config(params).await?;
        let summaries = self.load_session_summaries(true).await?;
        summaries
            .into_iter()
            .find(|item| item.session_id == sid)
            .ok_or(ContractErrorCategory::InvalidRequest)
    }

    /// 向目标会话提交用户输入并校验转正携带的临时附件（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数无效、临时附件非法/过期/越权或驱动不可用时返回 [`ContractErrorCategory`]。
    pub async fn session_prompt(
        &self,
        grant: &ConnectionGrant,
        write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.session_prompt_detailed(grant, write, params)
            .await
            .map_err(Into::into)
    }

    async fn session_prompt_detailed(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, PromptError> {
        if params.text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        // 临时 Blob 认领统一收口至 SessionActor 串行边界内，避免队满或唤醒失败产生孤儿转正。
        self.session_hub
            .prompt_session_with_options_detailed(
                &params.session_id,
                params.text,
                params.attachment_blob_ids,
                TurnPromptOptions {
                    effort: params.effort,
                    turn_options: params.turn_options,
                },
                grant.client_id().to_owned(),
            )
            .await
    }

    /// 向处于活跃执行中的原生回合发送实时插话纠偏（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// 复用与 `session_prompt` 一致的附件租约转正机制（严格校验权威 `grant.client_id()`），随后并发注入活跃连接。
    ///
    /// # Errors
    ///
    /// 会话无活跃可插话回合、引擎不支持、附件非法/越权或对端业务拒绝时返回对应错误。
    pub async fn session_steer(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: SessionSteerParams,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        if params.text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !params.attachment_blob_ids.is_empty() {
            self.session_hub
                .ensure_session_ready(&params.session_id)
                .await?;
            let blob_lease = Arc::clone(&self.blob_lease);
            let blob_ids = params.attachment_blob_ids.clone();
            let sid = params.session_id.clone();
            let owner = grant.client_id().to_owned();
            let now_ms = current_unix_ms();
            spawn_blocking(move || blob_lease.claim_for_session(&blob_ids, &sid, &owner, now_ms))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        }
        self.session_hub
            .steer_session(&params.session_id, params.text, params.attachment_blob_ids)
            .await
    }

    /// 从既有原生会话派生独立分支新会话（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 源会话忙碌、未绑定原生会话、不支持分支派生或落库失败时返回对应错误。
    pub async fn session_fork(
        &self,
        _write: &SessionWriteToken,
        params: SessionForkParams,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        self.session_hub
            .fork_session_with_worktree(
                &params.session_id,
                params.use_worktree,
                params.base_branch,
                params.new_branch,
            )
            .await
    }

    /// 在空闲态回退指定会话历史至指定轮次边界，同步推进时间线代际且绝不改写磁盘文件（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、目标轮次无效、不支持或回退失败时返回对应错误。
    pub async fn session_revert(
        &self,
        _write: &SessionWriteToken,
        params: SessionRevertParams,
    ) -> Result<SessionRevertedResult, ContractErrorCategory> {
        self.session_hub
            .revert_session(&params.session_id, params.before_turn_index)
            .await
    }

    /// 在空闲态发起原生内联代码审查回合（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、目标参数非法、引擎不支持或驱动失败时返回对应错误。
    pub async fn session_review(
        &self,
        _write: &SessionWriteToken,
        params: SessionReviewParams,
    ) -> Result<SessionReviewStartedResult, ContractErrorCategory> {
        self.session_hub
            .review_session(&params.session_id, params.target)
            .await
    }

    /// 对目标会话待决权限审批提交唯一裁决（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// # Errors
    ///
    /// 会话或审批不存在、选项不在候选集合内或审计持久化失败时返回 [`ContractErrorCategory`]。
    pub async fn approval_decide(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: ApprovalDecideParams,
    ) -> Result<ApprovalDecidedResult, ContractErrorCategory> {
        let (source_channel, source_actor) = grant.audit_source();
        self.session_hub
            .decide_approval(
                &params.session_id,
                params.approval_id,
                params.decision,
                source_channel,
                source_actor,
            )
            .await
    }

    /// 对指定会话下待决的结构化提问或外部网页授权卡执行单次串行裁决（需持 [`SessionWriteToken`]；`url` 模式还要求为本机桌面所有者）。
    ///
    /// # Errors
    ///
    /// 会话不存在、提问卡已决/不存在或答案不合规时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 非本机所有者裁决 `url` 模式提问卡时返回 [`ContractErrorCategory::Unauthorized`]。
    pub async fn elicitation_respond(
        &self,
        _write: &SessionWriteToken,
        is_local_owner: bool,
        params: ElicitationRespondParams,
    ) -> Result<ElicitationRespondedResult, ContractErrorCategory> {
        self.session_hub
            .respond_elicitation(params, is_local_owner)
            .await
    }

    /// 仅限本机桌面所有者触发以系统默认浏览器打开待决 `url` 模式外部认证链接。
    ///
    /// # Errors
    ///
    /// 非本机所有者应在上游鉴权拦截至 [`ContractErrorCategory::Unauthorized`]；
    /// 会话不存在、提问卡非待决 `url` 模式返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 宿主未装配或系统浏览器拉起失败返回对应 [`ContractErrorCategory`]。
    pub async fn elicitation_open_url(
        &self,
        owner: &crate::domain::trust::LocalOwnerToken,
        params: ElicitationOpenUrlParams,
    ) -> Result<ElicitationOpenUrlResult, ContractErrorCategory> {
        let _ = owner;
        self.session_hub.open_elicitation_url(params).await
    }

    /// 只读查询目标会话对应的已登记工作区规范物理路径（同时拦截空会话、不存在会话与并发硬删除会话）。
    async fn resolve_session_workspace_path(
        &self,
        session_id: &str,
    ) -> Result<String, ContractErrorCategory> {
        if session_id.trim().is_empty() || self.session_hub.is_deleting_session(session_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let sid = session_id.to_owned();
        let store = Arc::clone(&self.control_store);
        let bridge = spawn_blocking(move || {
            let Some(session) = store.get_session(&sid)? else {
                return Err(ControlStoreError::NotFound("会话不存在".to_owned()));
            };
            let Some(workspace) = store.get_workspace(&session.workspace_id)? else {
                return Err(ControlStoreError::NotFound("工作区不存在".to_owned()));
            };
            Ok::<_, ControlStoreError>(workspace.canonical_path)
        });
        tokio::time::timeout(Duration::from_secs(5), bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))
    }

    /// 只读查询工作区文件树与按需 Git 变更统计（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在/正在硬删除或参数非法返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层存储或线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn workspace_files_list(
        &self,
        _read: &ClientReadToken,
        params: WorkspaceFilesListParams,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
        let canonical_workspace_path = self
            .resolve_session_workspace_path(&params.session_id)
            .await?;
        let req = WorkspaceFilesListRequest {
            session_id: params.session_id,
            canonical_workspace_path,
            changed_only: params.changed_only,
            path_prefix: params.path_prefix,
        };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.list_files(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 安全只读读取工作区文件源码及可选 Git `HEAD` 基线（`<= 128 KiB` 内联 + 短期只读 `ws-*` Blob 旁路，需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在/正在硬删除、路径穿越或外链逃逸返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层存储或线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn workspace_read_file(
        &self,
        _read: &ClientReadToken,
        params: WorkspaceReadFileParams,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
        let canonical_workspace_path = self
            .resolve_session_workspace_path(&params.session_id)
            .await?;
        let req = WorkspaceReadFileRequest {
            session_id: params.session_id,
            canonical_workspace_path,
            path: params.path,
            include_base: params.include_base,
        };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.read_file(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 受控只读浏览宿主机直接子目录列表（仅限持有 [`SessionWriteToken`] 的 `LocalOwner` / `RemoteClient`）。
    ///
    /// # Errors
    ///
    /// 路径非法、不存在或不可读返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn host_list_directories(
        &self,
        _write: &SessionWriteToken,
        params: HostListDirectoriesParams,
    ) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
        let req = HostDirectoriesListRequest { path: params.path };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.list_directories(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 受控在宿主机指定已存在父目录下创建单层子目录并返回细分脱敏错误（仅限 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 父目录无效、名称非法、重名已存在、无写权限或端口不可用时返回对应 [`HostCreateDirectoryError`]。
    pub async fn host_create_directory_detailed(
        &self,
        _write: &SessionWriteToken,
        params: HostCreateDirectoryParams,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
        let req = HostDirectoryCreateRequest {
            parent_path: params.parent_path,
            name: params.name,
        };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.create_directory(&req))
            .await
            .map_err(|_| HostCreateDirectoryError::Unavailable)?
    }

    /// 由受控旁路入口为已授权连接暂存临时上行 `Blob`（归属严格取自 [`ConnectionGrant::client_id`]）。
    ///
    /// # Errors
    ///
    /// 标识非法、超出字节硬上限、碰撞冲突或底层存储不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn stage_ephemeral_blob(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        blob_id: String,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = grant.client_id().to_owned();
        spawn_blocking(move || {
            blob_lease.stage_ephemeral_blob(&blob_id, &owner, &media_type, &bytes, expires_at_ms)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 显式释放属于当前连接的未转正临时 `Blob` 租约（幂等；已转正或越权拒绝）。
    ///
    /// # Errors
    ///
    /// 标识非法、越权或目标已转正时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn release_ephemeral_blob(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: BlobLeaseReleaseParams,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = grant.client_id().to_owned();
        spawn_blocking(move || blob_lease.release_ephemeral(&params.blob_id, &owner))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        Ok(EmptyCommandAck { accepted: true })
    }

    /// 当指定 `client_id` 的活跃连接数归零时清理该客户端尚未转正的临时 `Blob`。
    ///
    /// # Errors
    ///
    /// 底层存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn release_owner_leases(
        &self,
        client_id: &str,
    ) -> Result<usize, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = client_id.to_owned();
        spawn_blocking(move || blob_lease.release_owner_leases(&owner))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 请求取消目标会话当前运行中任务（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在或驱动不可用时返回 [`ContractErrorCategory`]。
    pub async fn session_cancel(
        &self,
        _write: &SessionWriteToken,
        params: SessionCancelParams,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        self.session_hub.cancel_session(&params.session_id).await?;
        Ok(EmptyCommandAck { accepted: true })
    }

    /// 订阅指定会话的有序时间线增量流（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在或内部异常时返回 [`ContractErrorCategory`]。
    pub async fn subscribe_cursor_stream(
        &self,
        _read: &ClientReadToken,
        stream_id: String,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ContractErrorCategory> {
        self.session_hub
            .subscribe_session(&stream_id, resume_cursor)
            .await
    }

    /// 零进程只读分页查询历史时间线（需持 [`ClientReadToken`]，先以非清脏语义对齐待写批量后再查快照）。
    ///
    /// # Errors
    ///
    /// 会话 ID、子作用域或分页方向非法时返回 [`ContractErrorCategory::InvalidRequest`]；底层库故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_history_page(
        &self,
        _read: &ClientReadToken,
        params: SessionHistoryPageParams,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory> {
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params
            .subagent_session_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if matches!(params.direction, Some(TurnPageDirectionWire::Unknown)) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if matches!(params.turns_per_page, Some(0)) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let direction = params.direction.unwrap_or_else(|| {
            if params.subagent_session_id.is_some() {
                TurnPageDirectionWire::ForwardFromFirst
            } else {
                TurnPageDirectionWire::BackwardFromLatest
            }
        });
        let turns_per_page = params.turns_per_page.unwrap_or(10).clamp(1, 50);
        let control_store = Arc::clone(&self.control_store);
        let sink = Arc::clone(&self.snapshot_sink);
        let reader = Arc::clone(&self.snapshot_reader);
        let root_sid = params.session_id;
        let sub_sid = params.subagent_session_id;
        let gen_opt = params.generation;
        let cursor_turn = params.cursor_turn;
        spawn_blocking(move || {
            let exists = control_store
                .get_session(&root_sid)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .is_some();
            if !exists {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            // 运行期若存在滞后写批，在不移除 active_dirty_sessions 脏标的前提下对齐至最新落盘水位。
            let _ = sink.flush_pending_keep_dirty(&root_sid);
            reader.query_history_page(
                &root_sid,
                gen_opt,
                sub_sid.as_deref(),
                direction,
                cursor_turn,
                turns_per_page,
            )
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 零进程只读检索指定主/子父节点派生的子 Agent 侧表索引（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话 ID 或 `parent_session_id` 为空白字符串时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn session_subagents_list(
        &self,
        _read: &ClientReadToken,
        params: SessionSubagentsListParams,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory> {
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params
            .parent_session_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let control_store = Arc::clone(&self.control_store);
        let sink = Arc::clone(&self.snapshot_sink);
        let reader = Arc::clone(&self.snapshot_reader);
        let root_sid = params.session_id;
        let parent_sid = params.parent_session_id;
        let gen_opt = params.generation;
        spawn_blocking(move || {
            let exists = control_store
                .get_session(&root_sid)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .is_some();
            if !exists {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let _ = sink.flush_pending_keep_dirty(&root_sid);
            reader.list_subagents(&root_sid, gen_opt, parent_sid.as_deref())
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 零进程只读列举控制面会话摘要（需持 [`ClientReadToken`]，支持归档过滤）。
    ///
    /// # Errors
    ///
    /// 控制面数据库不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_list(
        &self,
        _read: &ClientReadToken,
        params: SessionListParams,
    ) -> Result<SessionListResult, ContractErrorCategory> {
        let summaries = self.load_session_summaries(params.include_archived).await?;
        Ok(SessionListResult {
            sessions: summaries,
        })
    }

    /// 切换指定主会话归档标记（需持 [`SessionWriteToken`]，不强制停止运行中进程；`cleanup_worktree == true` 时先排空进程句柄再移除受管 Worktree）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数非法或共享工作区存在其他关联会话返回 [`ContractErrorCategory::InvalidRequest`]；
    /// Worktree 未启用返回 [`ContractErrorCategory::CapabilityUnsupported`]；存储故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_archive(
        &self,
        _write: &SessionWriteToken,
        params: SessionArchiveParams,
    ) -> Result<SessionArchivedResult, ContractErrorCategory> {
        if params.cleanup_worktree && !self.config.worktree_port.is_enabled() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params.cleanup_worktree && !params.archived {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let sid = params.session_id;
        let archived = params.archived;
        let now_ms = current_unix_ms();

        if params.cleanup_worktree {
            let store_meta = Arc::clone(&self.control_store);
            let sid_meta = sid.clone();
            let meta = spawn_blocking(
                move || -> Result<Option<(bool, bool, String, usize)>, ContractErrorCategory> {
                    let Some(sess) = store_meta
                        .get_session(&sid_meta)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                    else {
                        return Ok(None);
                    };
                    let ws_path = store_meta
                        .get_workspace(&sess.workspace_id)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                        .ok_or(ContractErrorCategory::InternalUnavailable)?
                        .canonical_path;
                    let other_sessions_in_ws = store_meta
                        .list_sessions(true)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                        .into_iter()
                        .filter(|other| {
                            other.workspace_id == sess.workspace_id && other.session_id != sid_meta
                        })
                        .count();
                    Ok(Some((
                        sess.is_worktree,
                        sess.worktree_cleaned,
                        ws_path,
                        other_sessions_in_ws,
                    )))
                },
            )
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let Some((is_worktree, worktree_cleaned, ws_path, other_sessions_in_ws)) = meta else {
                return Err(ContractErrorCategory::InvalidRequest);
            };

            if is_worktree && !worktree_cleaned {
                if other_sessions_in_ws > 0 {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                let _cleaning_guard = self.session_hub.begin_cleaning_workspace(&ws_path)?;
                let _ = self
                    .session_hub
                    .shutdown_actors_for_workspace(&ws_path)
                    .await;
                let _ = self.config.worktree_port.remove_worktree(&ws_path).await?;

                let store_cleaned = Arc::clone(&self.control_store);
                let sid_cleaned = sid.clone();
                spawn_blocking(move || {
                    store_cleaned.mark_session_worktree_cleaned(&sid_cleaned, true, now_ms)
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;
            }
        }

        let store = Arc::clone(&self.control_store);
        let updated = spawn_blocking(move || store.set_session_archived(&sid, archived, now_ms))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;
        self.session_hub.notify_watch_updated();
        if updated.archived {
            self.session_hub
                .clear_archived_session_runtime(&updated.session_id)
                .await;
        }
        Ok(SessionArchivedResult {
            session_id: updated.session_id,
            archived: updated.archived,
        })
    }

    /// 彻底硬删除指定会话（停用 Actor 与受管进程组、发 `SessionDeleted` 关订阅、排空删快照及 `Blob`、删控制面记录、尽力原生删除；`cleanup_worktree == true` 时先排空全部同路径 Actor 与受管进程句柄再移除受管 Worktree）。
    ///
    /// # Errors
    ///
    /// 会话不存在、正并发删除或存在共享兄弟会话阻断清理返回 [`ContractErrorCategory::InvalidRequest`]；
    /// Worktree 未启用返回 [`ContractErrorCategory::CapabilityUnsupported`]；底层库或排空故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[allow(clippy::too_many_lines)]
    pub async fn session_delete_hard(
        &self,
        _write: &SessionWriteToken,
        params: SessionDeleteHardParams,
    ) -> Result<SessionDeletedResult, ContractErrorCategory> {
        struct DeleteSessionMeta {
            harness_id: String,
            native_session_id: Option<String>,
            workspace_path: String,
            is_worktree: bool,
            worktree_cleaned: bool,
            other_sessions_in_ws: usize,
        }

        if params.cleanup_worktree && !self.config.worktree_port.is_enabled() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let _deleting_guard = self
            .session_hub
            .begin_deleting_session(&params.session_id)?;

        let store = Arc::clone(&self.control_store);
        let sid_lookup = params.session_id.clone();
        let meta = spawn_blocking(
            move || -> Result<Option<DeleteSessionMeta>, ContractErrorCategory> {
                let Some(sess) = store
                    .get_session(&sid_lookup)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                else {
                    return Ok(None);
                };
                let ws_path = store
                    .get_workspace(&sess.workspace_id)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                    .ok_or(ContractErrorCategory::InternalUnavailable)?
                    .canonical_path;
                let other_sessions_in_ws = store
                    .list_sessions(true)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                    .into_iter()
                    .filter(|other| {
                        other.workspace_id == sess.workspace_id && other.session_id != sid_lookup
                    })
                    .count();
                Ok(Some(DeleteSessionMeta {
                    harness_id: sess.harness_id,
                    native_session_id: sess.native_session_id,
                    workspace_path: ws_path,
                    is_worktree: sess.is_worktree,
                    worktree_cleaned: sess.worktree_cleaned,
                    other_sessions_in_ws,
                }))
            },
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

        let Some(DeleteSessionMeta {
            harness_id,
            native_session_id,
            workspace_path,
            is_worktree,
            worktree_cleaned,
            other_sessions_in_ws,
        }) = meta
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        let should_cleanup_wt = params.cleanup_worktree && is_worktree && !worktree_cleaned;
        if should_cleanup_wt && other_sessions_in_ws > 0 {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let _cleaning_guard = if should_cleanup_wt {
            Some(self.session_hub.begin_cleaning_workspace(&workspace_path)?)
        } else {
            None
        };

        self.session_hub
            .delete_active_session(&params.session_id)
            .await;

        let (native_delete_attempted, native_delete_succeeded) = if should_cleanup_wt {
            // 当需移除受管 Worktree 时，先在目录尚存阶段尽力完成原生会话删除（避免 cwd 不存在），
            // 再紧接着排空全部同路径 Actor 与受管进程句柄后执行目录移除。
            let native_res = if let Some(native_id) = native_session_id {
                let spec = HarnessLaunchSpec {
                    harness_id,
                    workspace_path: workspace_path.clone(),
                    root_session_id: None,
                };
                match self
                    .harness_port
                    .delete_native_session(spec, native_id)
                    .await
                {
                    Ok(succeeded) => (true, succeeded),
                    Err(_) => (true, false),
                }
            } else {
                (false, false)
            };

            let _ = self
                .session_hub
                .shutdown_actors_for_workspace(&workspace_path)
                .await;
            let _ = self
                .config
                .worktree_port
                .remove_worktree(&workspace_path)
                .await?;

            let sink = Arc::clone(&self.snapshot_sink);
            let sid_snap = params.session_id.clone();
            spawn_blocking(move || sink.delete_session_hard(&sid_snap))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let store_del = Arc::clone(&self.control_store);
            let sid_ctrl = params.session_id.clone();
            spawn_blocking(move || store_del.delete_session_hard(&sid_ctrl))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

            native_res
        } else {
            let sink = Arc::clone(&self.snapshot_sink);
            let sid_snap = params.session_id.clone();
            spawn_blocking(move || sink.delete_session_hard(&sid_snap))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let store_del = Arc::clone(&self.control_store);
            let sid_ctrl = params.session_id.clone();
            spawn_blocking(move || store_del.delete_session_hard(&sid_ctrl))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

            if let Some(native_id) = native_session_id {
                let spec = HarnessLaunchSpec {
                    harness_id,
                    workspace_path,
                    root_session_id: None,
                };
                match self
                    .harness_port
                    .delete_native_session(spec, native_id)
                    .await
                {
                    Ok(succeeded) => (true, succeeded),
                    Err(_) => (true, false),
                }
            } else {
                (false, false)
            }
        };

        self.session_hub.clear_session_attention(&params.session_id);
        self.session_hub.notify_watch_updated();
        Ok(SessionDeletedResult {
            session_id: params.session_id,
            deleted: true,
            native_delete_attempted,
            native_delete_succeeded,
        })
    }

    /// 零副作用只读列举指定工作区与 Harness 的外部原生会话（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 工作区路径或 `harness_id` 非法返回 [`ContractErrorCategory::InvalidRequest`]；底层不支持返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn external_sessions_list(
        &self,
        _read: &ClientReadToken,
        params: ExternalSessionsListParams,
    ) -> Result<ExternalSessionsListResult, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let canonical_ws = self
            .session_hub
            .canonicalize_workspace(&params.workspace_path)?;
        if self.session_hub.is_cleaning_workspace(&canonical_ws)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let workspace_id = SessionHub::workspace_id_for_canonical(&canonical_ws);
        let spec = HarnessLaunchSpec {
            harness_id: params.harness_id.clone(),
            workspace_path: canonical_ws,
            root_session_id: None,
        };
        let page = self
            .harness_port
            .list_external_sessions(spec, params.cursor)
            .await?;

        let store = Arc::clone(&self.control_store);
        let all_sessions = spawn_blocking(move || store.list_sessions(true))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        let sessions = page
            .sessions
            .into_iter()
            .map(|entry| {
                let registered_session_id = all_sessions
                    .iter()
                    .find(|s| {
                        s.workspace_id == workspace_id
                            && s.harness_id == params.harness_id
                            && s.native_session_id.as_deref()
                                == Some(entry.native_session_id.as_str())
                    })
                    .map(|s| s.session_id.clone());
                ExternalNativeSessionSummary {
                    native_session_id: entry.native_session_id,
                    workspace_path: entry.workspace_path,
                    harness_id: params.harness_id.clone(),
                    title: entry.title,
                    updated_at: entry.updated_at,
                    registered_session_id,
                }
            })
            .collect();

        Ok(ExternalSessionsListResult {
            sessions,
            next_cursor: page.next_cursor,
        })
    }

    /// 零副作用只读预览指定外部原生会话内容（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法返回 [`ContractErrorCategory::InvalidRequest`]；底层不支持返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn external_session_preview(
        &self,
        _read: &ClientReadToken,
        params: ExternalSessionPreviewParams,
    ) -> Result<ExternalSessionPreviewResult, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() || params.native_session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let canonical_ws = self
            .session_hub
            .canonicalize_workspace(&params.workspace_path)?;
        if self.session_hub.is_cleaning_workspace(&canonical_ws)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let spec = HarnessLaunchSpec {
            harness_id: params.harness_id,
            workspace_path: canonical_ws,
            root_session_id: None,
        };
        let raw_preview = self
            .harness_port
            .preview_external_session(spec, params.native_session_id.clone())
            .await?;
        let guarded = ExternalPreviewBudget::enforce_for_session_preview(
            raw_preview,
            &params.native_session_id,
        );

        let items = guarded
            .items
            .into_iter()
            .map(|item| ExternalPreviewItem {
                kind: item.kind,
                text: item.text,
                is_complete: item.is_complete,
                subagent_session_id: item.subagent_session_id,
            })
            .collect();

        Ok(ExternalSessionPreviewResult {
            native_session_id: params.native_session_id,
            items,
            truncated: guarded.truncated,
        })
    }

    /// 自动登记或复用既有逻辑会话并执行 `session/resume` 唤醒及可选提示词派发（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 空白提示词、`text: None` 时非空附件、越权附件或驱动不支持时返回对应错误（若首次登记后失败自动回滚孤儿会话记录）。
    pub async fn external_session_prompt(
        &self,
        grant: &ConnectionGrant,
        write: &SessionWriteToken,
        params: ExternalSessionPromptParams,
    ) -> Result<ExternalSessionPromptResult, ContractErrorCategory> {
        self.external_session_prompt_detailed(grant, write, params)
            .await
            .map_err(Into::into)
    }

    async fn external_session_prompt_detailed(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: ExternalSessionPromptParams,
    ) -> Result<ExternalSessionPromptResult, PromptError> {
        if params.harness_id.trim().is_empty() || params.native_session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        if let Some(ref text) = params.text {
            if text.trim().is_empty() {
                return Err(ContractErrorCategory::InvalidRequest.into());
            }
        } else if !params.attachment_blob_ids.is_empty()
            || params.effort.is_some()
            || !params.turn_options.is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }

        let turn_options = if params.turn_options.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            let caps = self.harness_port.capabilities(&params.harness_id).await;
            validate_turn_options(&params.turn_options, &caps)?
        };

        let reg = self
            .session_hub
            .find_or_register_external_session(
                &params.workspace_path,
                &params.harness_id,
                &params.native_session_id,
                params.title,
            )
            .await?;
        let sid = reg.session.session_id.clone();

        let outcome: Result<(Option<String>, TimelineGeneration), PromptError> = match params.text {
            None => match self.session_hub.resume_session_only_detailed(&sid).await {
                Ok(generation) => Ok((None, generation)),
                Err(err) => Err(err),
            },
            Some(text) => {
                async {
                    // 临时 Blob 认领统一交由 SessionActor 在唤醒就绪与队列校验后串行执行。
                    let accepted = self
                        .session_hub
                        .prompt_session_with_options_detailed(
                            &sid,
                            text,
                            params.attachment_blob_ids,
                            TurnPromptOptions {
                                effort: params.effort,
                                turn_options,
                            },
                            grant.client_id().to_owned(),
                        )
                        .await?;
                    let generation = match self.session_hub.session_generation(&sid) {
                        Some(generation) => generation,
                        None => {
                            self.session_hub
                                .subscribe_session(&sid, None)
                                .await?
                                .generation
                        }
                    };
                    Ok((Some(accepted.run_id), generation))
                }
                .await
            }
        };

        match outcome {
            Ok((run_id, generation)) => Ok(ExternalSessionPromptResult {
                session_id: sid,
                generation,
                run_id,
                newly_registered: reg.newly_registered,
            }),
            Err(err) => {
                if reg.newly_registered {
                    self.session_hub.rollback_new_session(&sid).await;
                }
                Err(err)
            }
        }
    }

    /// 经由宿主在线写线程导出一致性 `control.db` 封包（需持 [`LocalAdminToken`]，`LocalOwner`/`LocalAdmin` 均可用）。
    ///
    /// # Errors
    ///
    /// 目标路径非物理绝对路径（含相对路径、`~` 开头未展开路径、控制字符、空白或尾部目录斜杠）、
    /// 自覆写冲突或写盘失败时返回对应 [`ContractErrorCategory`]。
    pub async fn host_backup_create(
        &self,
        _admin: &LocalAdminToken,
        params: HostBackupCreateParams,
    ) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
        let output_path = validate_host_backup_output_path(&params.output_path)?.to_owned();
        let port = Arc::clone(&self.config.host_backup_port);
        spawn_blocking(move || port.create_consistent_backup(&output_path))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 只读查询节点存储拆解账单与软水位提示（对 `RemoteClient` 强制脱敏隐匿宿主机本地绝对路径）。
    ///
    /// # Errors
    ///
    /// 权限不足或底层存储不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn storage_stats(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<StorageStatsResult, ContractErrorCategory> {
        if grant.read_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let port = Arc::clone(&self.config.storage_maintenance_port);
        let redact_paths = grant.admin_token().is_none()
            && matches!(grant.access_scope(), AccessScope::RemoteClient);
        let mut res = spawn_blocking(move || {
            let archived_ids: Vec<String> = store
                .list_sessions(true)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .into_iter()
                .filter(|record| record.archived)
                .map(|record| record.session_id)
                .collect();
            port.query_storage_stats(&archived_ids)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

        if redact_paths {
            for entry in &mut res.native_harness_dirs {
                entry.display_path = None;
            }
        }
        Ok(res)
    }

    /// 触发无损 L1 冷态过程条目折叠（根据 `archived_min_age_days` 从控制库筛选已归档会话范围）。
    ///
    /// # Errors
    ///
    /// 权限不足、参数非法或底层存储维护失败时返回对应 [`ContractErrorCategory`]。
    pub async fn storage_compact_cold(
        &self,
        grant: &ConnectionGrant,
        params: StorageCompactColdParams,
    ) -> Result<StorageCompactColdResult, ContractErrorCategory> {
        if grant.write_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let port = Arc::clone(&self.config.storage_maintenance_port);
        let days = params.archived_min_age_days.unwrap_or(0);
        let cutoff_ms = if days == 0 {
            None
        } else {
            let age_ms = i64::from(days).saturating_mul(86_400_000);
            Some(current_unix_ms().saturating_sub(age_ms))
        };
        spawn_blocking(move || {
            let archived_ids: Vec<String> = store
                .list_sessions(true)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .into_iter()
                .filter(|record| {
                    record.archived && cutoff_ms.is_none_or(|cutoff| record.updated_at_ms <= cutoff)
                })
                .map(|record| record.session_id)
                .collect();
            port.compact_cold_history(&archived_ids, params)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    async fn load_session_summaries(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionSummary>, ContractErrorCategory> {
        let catalog = self
            .session_catalog
            .read(&self.control_store, include_archived)
            .await?;
        let fallback_gen = TimelineGeneration::new(self.trust.host_boot_id(), 0);
        let live_map = self.session_hub.live_summaries();
        let cfg_map = self.session_hub.session_configs();
        let mut cap_cache = HashMap::new();
        let mut summaries = Vec::with_capacity(catalog.sessions.len());
        for s in &catalog.sessions {
            let live = live_map.get(&s.session_id);
            let cfg_snap = cfg_map.get(&s.session_id);
            if live.is_none_or(|l| l.capabilities.is_none())
                && cfg_snap.is_none_or(|c| c.capabilities.is_none())
                && !cap_cache.contains_key(&s.harness_id)
            {
                let caps = self.harness_port.capabilities(&s.harness_id).await;
                cap_cache.insert(&s.harness_id, caps);
            }
            let ws_path = catalog
                .paths
                .get(&s.workspace_id)
                .cloned()
                .unwrap_or_default();
            summaries.push(build_session_summary(
                s.clone(),
                ws_path,
                live,
                cfg_snap,
                fallback_gen,
                cap_cache.get(&s.harness_id),
            ));
        }
        Ok(summaries)
    }

    /// 读取指定 `Watch` 主题的当前状态快照（按 [`ConnectionGrant`] 校验主题权限）。
    ///
    /// # Errors
    ///
    /// 权限不足返回 [`ContractErrorCategory::Unauthorized`]，未知主题返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn read_watch_snapshot(
        &self,
        grant: &ConnectionGrant,
        topic: WatchTopic,
    ) -> Result<WatchState, ContractErrorCategory> {
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        match topic {
            WatchTopic::HostStatus => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let active_sessions = self.session_hub.active_session_count().await;
                Ok(WatchState::HostStatus(
                    self.build_host_status_snapshot(active_sessions),
                ))
            }
            WatchTopic::PairedDevices => {
                if grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let devices = self.trust.list_device_summaries()?;
                Ok(WatchState::PairedDevices(devices))
            }
            WatchTopic::SessionsSummary => {
                if grant.read_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let summaries = self.load_session_summaries(false).await?;
                Ok(WatchState::SessionsSummary(summaries))
            }
            WatchTopic::AttentionDigest => {
                let Some(notifier) = grant.notifier_token() else {
                    return Err(ContractErrorCategory::Unauthorized);
                };
                let snapshot = self.session_hub.attention_tracker().current_snapshot();
                if snapshot.total_count == 0 {
                    return Ok(WatchState::AttentionDigest(Vec::new()));
                }
                let envelopes = self.seal_attention_envelopes_for_notifier(
                    notifier,
                    AttentionUrgency::Alert,
                    &snapshot,
                    None,
                )?;
                Ok(WatchState::AttentionDigest(envelopes))
            }
            WatchTopic::Unknown => Err(ContractErrorCategory::InvalidRequest),
        }
    }

    /// 读取当前关注状态聚合器快照（供 `AttentionDigest` 滞后恢复复用）。
    #[must_use]
    pub fn current_attention_snapshot(&self) -> AttentionSnapshot {
        self.session_hub.attention_tracker().current_snapshot()
    }

    /// 返回待关注状态差分聚合器引用（供控制面订阅任务与集成验证使用）。
    #[must_use]
    pub fn attention_tracker(&self) -> &Arc<crate::domain::attention::AttentionTracker> {
        self.session_hub.attention_tracker()
    }

    /// 针对目标 `NotifierWatchToken` 过滤并加密签发其授权范围内的 `AttentionDigestEnvelope` 列表。
    ///
    /// # Errors
    ///
    /// 若信任查询失败或 HPKE 封装异常返回 [`ContractErrorCategory`]。
    pub fn seal_attention_envelopes_for_notifier(
        &self,
        notifier: &NotifierWatchToken,
        urgency: AttentionUrgency,
        snapshot: &AttentionSnapshot,
        target_push_id_filter: Option<&str>,
    ) -> Result<Vec<AttentionDigestEnvelope>, ContractErrorCategory> {
        let mut targets = self.trust.list_push_targets_for_notifier(notifier)?;
        if let Some(only_push_id) = target_push_id_filter {
            targets.retain(|target| target.push_target_id == only_push_id);
        }
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let tracker = self.session_hub.attention_tracker();
        let mut envelopes = Vec::with_capacity(targets.len());
        for target in targets {
            let revision = tracker.allocate_revision(&target.push_target_id);
            let env = seal_attention_digest_envelope_sec1(
                &self.config.node_id,
                &target.push_target_id,
                &target.hpke_public_key_sec1,
                revision,
                urgency,
                &snapshot.plaintext,
            )?;
            envelopes.push(env);
        }
        Ok(envelopes)
    }

    /// 在同一原子短锁内采样首帧快照、生成首帧加密信封并返回关注事件广播接收端。
    ///
    /// # Errors
    ///
    /// 非 `RemoteNotifier` 调用返回 [`ContractErrorCategory::Unauthorized`]；加密异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn subscribe_attention_digest(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<
        (
            Vec<AttentionDigestEnvelope>,
            bool,
            broadcast::Receiver<AttentionTransition>,
        ),
        ContractErrorCategory,
    > {
        let Some(notifier) = grant.notifier_token() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        let (snapshot, rx) = self
            .session_hub
            .attention_tracker()
            .subscribe_with_snapshot();
        if snapshot.total_count == 0 {
            return Ok((Vec::new(), false, rx));
        }
        let envelopes = self.seal_attention_envelopes_for_notifier(
            notifier,
            AttentionUrgency::Alert,
            &snapshot,
            None,
        )?;
        let has_active_badge = !envelopes.is_empty();
        Ok((envelopes, has_active_badge, rx))
    }

    /// 返回当前活跃驻留内存的会话数量（供宿主后台空闲维护周期安全判定，零副作用）。
    #[must_use]
    pub async fn active_session_count(&self) -> u32 {
        self.session_hub.active_session_count().await
    }

    /// 显式卸载指定空闲会话（停机或测试构造干净冷会话恢复）。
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
