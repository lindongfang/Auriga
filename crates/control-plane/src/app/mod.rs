//! 核心控制面应用服务编排层（`app`）。
//!
//! 严格遵循四层单向目录约束：`ingress → app → domain → ports`（严禁引用 `crate::ingress`）。
//! 对外所有用例操作均强制要求由 `domain::trust` 唯一签发的不可伪造能力令牌。

use std::sync::Arc;
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, EmptyCommandAck, HostDoctorSummary, HostStatusSnapshot, PRODUCT_VERSION,
    PROTOCOL_VERSION, SessionCancelParams, SessionCreateParams, SessionCreatedResult,
    SessionPromptAcceptedResult, SessionPromptParams, SessionSummary, StreamResumeCursor,
    TimelineGeneration, WatchState, WatchTopic,
};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::domain::session_hub::{
    CursorSubscription, DEFAULT_REPLAY_RING_CAPACITY, SessionHub, SessionResourcePolicy,
};
use crate::domain::trust::{
    ClientReadToken, ConnectionGrant, LocalAdminToken, SessionWriteToken, TrustGate,
};
use crate::ports::control_store::ControlStore;
use crate::ports::harness::HarnessPort;
use crate::ports::snapshot::{SnapshotRecoverySource, SnapshotWriteSink};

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
    session_hub: Arc<SessionHub>,
    shutdown_trigger: CancellationToken,
}

impl ControlPlaneApp {
    /// 装配控制面应用编排层并初始化核心会话监督中枢。
    #[must_use]
    pub fn new(
        config: AppConfig,
        trust: Arc<TrustGate>,
        control_store: Arc<dyn ControlStore>,
        snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
        snapshot_sink: Arc<dyn SnapshotWriteSink>,
        harness_port: Arc<dyn HarnessPort>,
    ) -> Self {
        let session_hub = Arc::new(SessionHub::new(
            trust.host_boot_id(),
            config.policy,
            config.replay_ring_capacity,
            Arc::clone(&control_store),
            snapshot_recovery,
            snapshot_sink,
            harness_port,
        ));
        Self {
            config,
            trust,
            control_store,
            session_hub,
            shutdown_trigger: CancellationToken::new(),
        }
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

    /// 向目标会话提交用户输入（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数无效或驱动不可用时返回 [`ContractErrorCategory`]。
    pub async fn session_prompt(
        &self,
        _write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.session_hub
            .prompt_session(&params.session_id, params.text)
            .await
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
                let summaries = sessions
                    .into_iter()
                    .map(|s| {
                        let ws_path = workspaces
                            .iter()
                            .find(|w| w.workspace_id == s.workspace_id)
                            .map_or_else(String::new, |w| w.canonical_path.clone());
                        SessionSummary {
                            session_id: s.session_id,
                            workspace_path: ws_path,
                            harness_id: s.harness_id,
                            title: s.title,
                            generation: fallback_gen,
                            is_running: false,
                            pending_approvals: 0,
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
