//! 核心控制面应用服务编排层（`app`）。
//!
//! 严格遵循四层单向目录约束：`ingress → app → domain → ports`（严禁引用 `crate::ingress`）。
//! 对外所有用例操作均强制要求由 `domain::trust` 唯一签发的不可伪造能力令牌。

use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{
    ApprovalDecideParams, ApprovalDecidedResult, BlobLeaseReleaseParams, CommandOutcome,
    CommandPayload, CommandResponse, ContractErrorCategory, EmptyCommandAck, HostDoctorSummary,
    HostStatusSnapshot, PRODUCT_VERSION, PROTOCOL_VERSION, SessionCancelParams,
    SessionCreateParams, SessionCreatedResult, SessionHistoryPageParams, SessionHistoryPageResult,
    SessionPromptAcceptedResult, SessionPromptParams, SessionSubagentsListParams,
    SessionSubagentsListResult, SessionSummary, StreamResumeCursor, TimelineGeneration,
    TurnPageDirectionWire, WatchState, WatchTopic,
};
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::domain::ops::TwoTierIdempotencyService;
use crate::domain::session_hub::{
    CursorSubscription, DEFAULT_REPLAY_RING_CAPACITY, SessionHub, SessionResourcePolicy,
};
use crate::domain::trust::{
    ClientReadToken, ConnectionGrant, LocalAdminToken, SessionWriteToken, TrustGate,
};
use crate::ports::blob::{BlobLeasePort, NoopBlobLeasePort, StagedBlobInfo};
use crate::ports::control_store::ControlStore;
use crate::ports::harness::HarnessPort;
use crate::ports::snapshot::{
    NoopSnapshotReadSource, SnapshotReadSource, SnapshotRecoverySource, SnapshotWriteSink,
};

/// 单连接待发流合并缓冲区默认硬上限（`4 MiB`）。
pub const DEFAULT_APP_STREAM_COALESCER_MAX_BYTES: usize = 4 * 1024 * 1024;

/// 控制面应用服务运行时配置。
#[derive(Clone)]
pub struct AppConfig {
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 会话生命周期与输入队列策略。
    pub policy: SessionResourcePolicy,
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
    /// 脱敏环境诊断信息探测回调。
    pub doctor_probe: Arc<dyn Fn() -> HostDoctorSummary + Send + Sync>,
}

impl AppConfig {
    /// 构造默认 M1-3 应用配置（含 5s 握手超时、16 并发订阅/在途命令限流）。
    #[must_use]
    pub fn new(node_id: impl Into<String>) -> Self {
        Self {
            node_id: node_id.into(),
            policy: SessionResourcePolicy::standard(),
            replay_ring_capacity: DEFAULT_REPLAY_RING_CAPACITY,
            stream_coalescer_max_bytes: DEFAULT_APP_STREAM_COALESCER_MAX_BYTES,
            handshake_timeout: Duration::from_secs(5),
            max_concurrent_subscriptions_per_conn: 16,
            max_in_flight_commands_per_conn: 16,
            remote_gateway_enabled_probe: Arc::new(|| false),
            doctor_probe: Arc::new(|| HostDoctorSummary {
                os: std::env::consts::OS.to_owned(),
                arch: std::env::consts::ARCH.to_owned(),
                data_dir_ok: true,
                path_entries_count: 0,
                keyring_available: false,
            }),
        }
    }
}

/// 控制面应用编排门面。
pub struct ControlPlaneApp {
    config: AppConfig,
    trust: Arc<TrustGate>,
    control_store: Arc<dyn ControlStore>,
    blob_lease: Arc<dyn BlobLeasePort>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    snapshot_reader: Arc<dyn SnapshotReadSource>,
    idempotency: Arc<TwoTierIdempotencyService>,
    session_hub: Arc<SessionHub>,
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
        let session_hub = Arc::new(SessionHub::new(
            trust.host_boot_id(),
            config.policy,
            config.replay_ring_capacity,
            Arc::clone(&control_store),
            snapshot_recovery,
            Arc::clone(&snapshot_sink),
            harness_port,
        ));
        Self {
            config,
            trust,
            control_store,
            blob_lease,
            snapshot_sink,
            snapshot_reader: Arc::new(NoopSnapshotReadSource),
            idempotency,
            session_hub,
            shutdown_trigger: CancellationToken::new(),
        }
    }

    /// 注入持久化快照零进程只读端口（由 `auriga-host` 运行时装配调用）。
    #[must_use]
    pub fn with_snapshot_reader(mut self, snapshot_reader: Arc<dyn SnapshotReadSource>) -> Self {
        self.snapshot_reader = snapshot_reader;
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
            | CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_) => {
                self.dispatch_admin_or_read_command(grant, command).await
            }
            CommandPayload::SessionCreate(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话写入权限");
                };
                map_outcome(
                    self.session_create(write, params).await,
                    CommandResponse::SessionCreate,
                    "创建会话失败",
                )
            }
            CommandPayload::SessionPrompt(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话写入权限");
                };
                map_outcome(
                    self.session_prompt(grant, write, params).await,
                    CommandResponse::SessionPrompt,
                    "提交提示词失败",
                )
            }
            CommandPayload::SessionCancel(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话写入权限");
                };
                map_outcome(
                    self.session_cancel(write, params).await,
                    CommandResponse::SessionCancel,
                    "取消会话失败",
                )
            }
            CommandPayload::ApprovalDecide(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无权限审批裁决资格");
                };
                map_outcome(
                    self.approval_decide(grant, write, params).await,
                    CommandResponse::ApprovalDecide,
                    "权限审批裁决被拒绝",
                )
            }
            CommandPayload::BlobLeaseRelease(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无附件租约释放权限");
                };
                map_outcome(
                    self.release_ephemeral_blob(grant, write, params).await,
                    CommandResponse::BlobLeaseRelease,
                    "释放临时附件租约失败",
                )
            }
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
                    self.host_doctor(admin),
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
            CommandPayload::SessionHistoryPage(params) => {
                let Some(read) = grant.read_token() else {
                    return unauthorized_outcome("当前连接范围无会话历史只读权限");
                };
                map_outcome(
                    self.session_history_page(read, params).await,
                    CommandResponse::SessionHistoryPage,
                    "查询会话历史分页失败",
                )
            }
            CommandPayload::SessionSubagentsList(params) => {
                let Some(read) = grant.read_token() else {
                    return unauthorized_outcome("当前连接范围无子 Agent 侧表只读权限");
                };
                map_outcome(
                    self.session_subagents_list(read, params).await,
                    CommandResponse::SessionSubagentsList,
                    "查询子 Agent 侧表失败",
                )
            }
            _ => err_outcome(
                ContractErrorCategory::InvalidRequest,
                "未受支持的只读或管理命令",
            ),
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
        Ok(HostStatusSnapshot {
            node_id: self.config.node_id.clone(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions,
            remote_gateway_enabled: (self.config.remote_gateway_enabled_probe)(),
        })
    }

    /// 执行脱敏宿主环境诊断汇总（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn host_doctor(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<HostDoctorSummary, ContractErrorCategory> {
        let _ = self.control_store.readiness()?;
        Ok((self.config.doctor_probe)())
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

    /// 创建主会话并初始化唯一 `SessionActor`（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、存储失败或定序器溢出时返回 [`ContractErrorCategory`]。
    pub async fn session_create(
        &self,
        _write: &SessionWriteToken,
        params: SessionCreateParams,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.session_hub
            .create_session(params.workspace_path, params.harness_id, params.title)
            .await
    }

    /// 向目标会话提交用户输入并校验转正携带的临时附件（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数无效、临时附件非法/过期/越权或驱动不可用时返回 [`ContractErrorCategory`]。
    pub async fn session_prompt(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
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
            .prompt_session(
                &params.session_id,
                params.text,
                params.attachment_blob_ids,
                grant.client_id().to_owned(),
            )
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
            sink.flush_pending_keep_dirty(&root_sid);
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
            sink.flush_pending_keep_dirty(&root_sid);
            reader.list_subagents(&root_sid, gen_opt, parent_sid.as_deref())
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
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
        match topic {
            WatchTopic::HostStatus => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let active_sessions = self.session_hub.active_session_count().await;
                Ok(WatchState::HostStatus(HostStatusSnapshot {
                    node_id: self.config.node_id.clone(),
                    protocol_version: PROTOCOL_VERSION,
                    product_version: PRODUCT_VERSION.to_owned(),
                    active_sessions,
                    remote_gateway_enabled: (self.config.remote_gateway_enabled_probe)(),
                }))
            }
            WatchTopic::PairedDevices => {
                if grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                Ok(WatchState::PairedDevices(Vec::new()))
            }
            WatchTopic::SessionsSummary => {
                if grant.read_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let store = Arc::clone(&self.control_store);
                let sessions = spawn_blocking(move || store.list_sessions(false))
                    .await
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                    .map_err(|err| ContractErrorCategory::from(&err))?;
                let store_ws = Arc::clone(&self.control_store);
                let workspaces = spawn_blocking(move || store_ws.list_workspaces())
                    .await
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                    .map_err(|err| ContractErrorCategory::from(&err))?;
                let fallback_gen = TimelineGeneration::new(self.trust.host_boot_id(), 0);
                let live_map = self.session_hub.live_summaries();
                let summaries = sessions
                    .into_iter()
                    .map(|s| {
                        let ws_path = workspaces
                            .iter()
                            .find(|w| w.workspace_id == s.workspace_id)
                            .map_or_else(String::new, |w| w.canonical_path.clone());
                        let live = live_map.get(&s.session_id).copied();
                        SessionSummary {
                            session_id: s.session_id,
                            workspace_path: ws_path,
                            harness_id: s.harness_id,
                            title: s.title,
                            generation: live.map_or(fallback_gen, |l| l.generation),
                            is_running: live.is_some_and(|l| l.is_running),
                            pending_approvals: live.map_or(0, |l| l.pending_approvals),
                            queued_inputs: live.map_or(0, |l| l.queued_inputs),
                        }
                    })
                    .collect();
                Ok(WatchState::SessionsSummary(summaries))
            }
            WatchTopic::AttentionDigest => {
                if grant.notifier_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                Ok(WatchState::AttentionDigest(Vec::new()))
            }
            WatchTopic::Unknown => Err(ContractErrorCategory::InvalidRequest),
        }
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
        Err(category) => err_outcome(category, err_msg),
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

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}
