//! 无头守护宿主装配与确定性五步停机运行时。
//!
//! 严格按职责边界装配：
//! `HostPaths` → `DirectoryLock` → `SqliteControlStore` + `TranscriptStore` →
//! `TrustGate` → `ControlPlaneApp` → `LocalOwnerListener`。
//! 收到停机信号（Ctrl+C / SIGTERM / `HostShutdown`）后严格执行五步确定性停机，
//! 确保活跃连接送出 `Goodbye`、全部 `SessionActor` 与受管子进程树归零、双轨 SQLite 安全排空并释放目录锁。

use std::fmt;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use auriga_contract::codec::{FrameCodecError, encode_frame_bytes};
use auriga_contract::{
    ClientFrame, ContractErrorCategory, HostDoctorSummary, MAX_CONTROL_FRAME_BYTES, ServerFrame,
};
use auriga_control_plane::app::{AppConfig, ControlPlaneApp};
use auriga_control_plane::domain::session_hub::SessionResourcePolicy;
use auriga_control_plane::domain::trust::{
    ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, OsUserId,
    RejectAllDeviceSignatures, TrustGate,
};
use auriga_control_plane::ingress::{
    ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection,
};
use auriga_control_plane::ports::blob::{BlobLeasePort, StagedBlobInfo};
use auriga_control_plane::ports::control_store::{ControlStore, HostBackupPort};
use auriga_control_plane::ports::harness::HarnessPort;
use auriga_control_plane::ports::snapshot::{
    SnapshotReadSource, SnapshotRecoverySource, SnapshotWriteSink,
};
use auriga_platform::HostPaths;
use auriga_platform::env::{LoginEnvSnapshot, capture_login_shell_env};
use auriga_platform::ipc::{
    LocalOwnerEndpoint, LocalOwnerListener, LocalOwnerStream, LocalPeerIdentity, current_os_user_id,
};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_platform::random::generate_host_boot_id;
use auriga_transcript::{TranscriptStore, TranscriptStoreConfig};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::backup::{HostBackupService, load_or_init_node_anchor};
use crate::blob_adapter::HostBlobLeaseAdapter;
use crate::control_store::{ControlStoreConfig, ControlStoreInitError, SqliteControlStore};
use crate::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
use crate::snapshot_adapter::{
    HostSnapshotReadAdapter, HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter,
};

/// 无头守护宿主启动配置。
#[derive(Clone, Debug)]
pub struct HeadlessHostConfig {
    /// 跨平台目录布局。
    pub paths: HostPaths,
    /// 宿主权威节点名称。
    pub node_id: String,
    /// 会话与输入队列策略。
    pub policy: SessionResourcePolicy,
    /// 可配置下行 ACP 命令注册表。
    pub harness_registry: HarnessRegistryConfig,
    /// 下行 ACP RPC 默认超时。
    pub harness_request_timeout: Duration,
    /// 是否监听本机 Owner IPC 端点（测试可关闭或开启）。
    pub bind_local_ipc: bool,
    /// 孤儿过期临时 `Blob` 周期回收间隔（默认 60 秒）。
    pub ephemeral_blob_purge_interval: Duration,
    /// 测试可控的空闲自动卸载周期覆写（默认 `None` 按策略秒数计算）。
    pub idle_reclaim_override: Option<Duration>,
    /// Canonical executable allowlist entry for the isolated S1 daemon.
    #[cfg(feature = "s1-topology-probe")]
    pub s1_desktop_exe: Option<std::path::PathBuf>,
}

impl HeadlessHostConfig {
    /// 构建指定路径的默认 M1-3 无头守护启动配置。
    #[must_use]
    pub fn for_paths(paths: HostPaths) -> Self {
        Self {
            paths,
            node_id: default_node_id(),
            policy: SessionResourcePolicy::standard(),
            harness_registry: HarnessRegistryConfig::from_env(),
            harness_request_timeout: Duration::from_secs(30),
            bind_local_ipc: true,
            ephemeral_blob_purge_interval: Duration::from_secs(60),
            idle_reclaim_override: None,
            #[cfg(feature = "s1-topology-probe")]
            s1_desktop_exe: None,
        }
    }
}

fn default_node_id() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "auriga-local".to_owned())
}

/// 宿主启动阶段错误。
#[derive(Debug)]
pub enum HostStartError {
    /// 平台目录、锁或本机通道绑定错误。
    Platform(auriga_platform::PlatformError),
    /// 核心控制面数据库打开或迁移错误。
    ControlStore(ControlStoreInitError),
    /// 运行时状态初始化错误。
    Runtime(String),
}

impl fmt::Display for HostStartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Platform(err) => write!(f, "宿主平台初始化失败：{err}"),
            Self::ControlStore(err) => write!(f, "控制面数据库初始化失败：{err}"),
            Self::Runtime(msg) => write!(f, "宿主运行时初始化失败：{msg}"),
        }
    }
}

impl std::error::Error for HostStartError {}

impl From<auriga_platform::PlatformError> for HostStartError {
    fn from(value: auriga_platform::PlatformError) -> Self {
        Self::Platform(value)
    }
}

impl From<ControlStoreInitError> for HostStartError {
    fn from(value: ControlStoreInitError) -> Self {
        Self::ControlStore(value)
    }
}

/// 跨平台无头守护宿主运行时实例。
pub struct HeadlessHost {
    paths: HostPaths,
    endpoint: LocalOwnerEndpoint,
    control_store: Arc<SqliteControlStore>,
    transcript_store: Option<Arc<TranscriptStore>>,
    snapshot_write_adapter: Arc<HostSnapshotWriteAdapter>,
    blob_lease_adapter: Arc<HostBlobLeaseAdapter>,
    process_registry: Arc<ManagedProcessRegistry>,
    harness_adapter: Arc<HostHarnessAdapter>,
    trust: Arc<TrustGate>,
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
    dir_lock: Mutex<Option<DirectoryLock>>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    bg_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    shutdown_completed: AtomicBool,
}

impl HeadlessHost {
    /// 按架构初始化顺序启动无头守护宿主（默认使用失败关闭签名核验器，必须在 Tokio 运行时上下文内调用）。
    ///
    /// # Errors
    ///
    /// 当数据目录被其他存活宿主独占、系统环境不合法或 `control.db` 初始化失败时立即拒启并返回 [`HostStartError`]。
    pub fn start(config: HeadlessHostConfig) -> Result<Self, HostStartError> {
        Self::start_with_device_verifier(config, Box::new(RejectAllDeviceSignatures))
    }

    /// 按架构初始化顺序并以显式设备签名核验器启动无头守护宿主（必须在 Tokio 运行时上下文内调用）。
    ///
    /// # Errors
    ///
    /// 当数据目录被其他存活宿主独占、系统环境不合法或 `control.db` 初始化失败时立即拒启并返回 [`HostStartError`]。
    pub fn start_with_device_verifier(
        config: HeadlessHostConfig,
        verifier: Box<dyn DeviceSignatureVerifier>,
    ) -> Result<Self, HostStartError> {
        let rt_handle = Handle::try_current()
            .map_err(|err| HostStartError::Runtime(format!("缺少活跃 Tokio 运行时：{err}")))?;

        #[cfg(feature = "s1-topology-probe")]
        let s1_phase = {
            let started = config.s1_desktop_exe.as_ref().map(|_| Instant::now());
            move |phase: &str| {
                if let Some(started) = started {
                    info!(target: "s1_startup", phase, elapsed_us = %started.elapsed().as_micros());
                }
            }
        };
        #[cfg(feature = "s1-topology-probe")]
        s1_phase("host_start");

        let storage = open_host_storage(
            &config,
            #[cfg(feature = "s1-topology-probe")]
            s1_phase,
        )?;

        let trust = init_trust_gate(verifier)?;
        let process_registry = ManagedProcessRegistry::new();
        #[cfg(feature = "s1-topology-probe")]
        s1_phase("capture_login_env");
        let (harness_adapter, env_path_count) = build_harness_adapter(
            &process_registry,
            config.harness_registry,
            config.harness_request_timeout,
        );
        #[cfg(feature = "s1-topology-probe")]
        s1_phase("harness_ready");

        let assembled = assemble_control_plane_runtime(
            HostRuntimeAssemblyInputs {
                data_dir: &config.paths.data_dir,
                node_id: &storage.node_id,
                policy: config.policy,
                idle_reclaim_override: config.idle_reclaim_override,
                purge_interval: config.ephemeral_blob_purge_interval,
                env_path_count,
            },
            Arc::clone(&storage.control_store),
            Arc::clone(&trust),
            (
                storage.recovery_adapter,
                storage.snapshot_read_adapter,
                Arc::clone(&storage.snapshot_write_adapter),
            ),
            (
                Arc::clone(&harness_adapter),
                Arc::clone(&storage.blob_lease_adapter),
            ),
        );
        #[cfg(feature = "s1-topology-probe")]
        s1_phase("control_plane_ready");

        let accept_thread = if config.bind_local_ipc {
            Some(spawn_ipc_accept_thread(
                &storage.endpoint,
                &process_registry,
                &assembled.app,
                &assembled.registry,
                &assembled.shutdown_token,
                &assembled.stop_flag,
                rt_handle,
                &assembled.conn_threads,
                #[cfg(feature = "s1-topology-probe")]
                config.s1_desktop_exe,
            )?)
        } else {
            None
        };
        #[cfg(feature = "s1-topology-probe")]
        s1_phase("owner_listener_started");

        info!(
            endpoint = %storage.endpoint.as_display_path(),
            data_dir = %config.paths.data_dir.display(),
            "Auriga 无头守护宿主初始化完成"
        );

        Ok(Self {
            paths: config.paths,
            endpoint: storage.endpoint,
            control_store: storage.control_store,
            transcript_store: storage.transcript_store,
            snapshot_write_adapter: storage.snapshot_write_adapter,
            blob_lease_adapter: storage.blob_lease_adapter,
            process_registry,
            harness_adapter,
            trust,
            app: assembled.app,
            registry: assembled.registry,
            shutdown_token: assembled.shutdown_token,
            stop_flag: assembled.stop_flag,
            dir_lock: Mutex::new(Some(storage.dir_lock)),
            accept_thread: Mutex::new(accept_thread),
            conn_threads: assembled.conn_threads,
            bg_tasks: assembled.bg_tasks,
            shutdown_completed: AtomicBool::new(false),
        })
    }

    /// 返回当前宿主目录布局。
    #[must_use]
    pub const fn paths(&self) -> &HostPaths {
        &self.paths
    }

    /// 返回当前绑定的本机 Owner 通道端点。
    #[must_use]
    pub const fn endpoint(&self) -> &LocalOwnerEndpoint {
        &self.endpoint
    }

    /// 返回控制面应用门面引用。
    #[must_use]
    pub const fn app(&self) -> &Arc<ControlPlaneApp> {
        &self.app
    }

    /// 返回连接注册表引用。
    #[must_use]
    pub const fn connection_registry(&self) -> &Arc<ConnectionRegistry> {
        &self.registry
    }

    /// 返回可选 `TranscriptStore` 句柄引用（仅当初始化未损坏降级时存在）。
    #[must_use]
    pub fn transcript_store(&self) -> Option<&Arc<TranscriptStore>> {
        self.transcript_store.as_ref()
    }

    /// 返回控制面 SQLite 存储句柄引用。
    #[must_use]
    pub const fn control_store(&self) -> &Arc<SqliteControlStore> {
        &self.control_store
    }

    /// 返回下行 Harness 适配器（支持测试覆盖桩路径）。
    #[must_use]
    pub const fn harness_adapter(&self) -> &Arc<HostHarnessAdapter> {
        &self.harness_adapter
    }

    /// 返回受管进程树注册表。
    #[must_use]
    pub const fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.process_registry
    }

    /// 返回唯一信任闸门引用（供测试及配对准入控制使用）。
    #[must_use]
    pub const fn trust_gate(&self) -> &Arc<TrustGate> {
        &self.trust
    }

    /// 返回临时 `Blob` 租约旁路适配器引用。
    #[must_use]
    pub const fn blob_lease_adapter(&self) -> &Arc<HostBlobLeaseAdapter> {
        &self.blob_lease_adapter
    }

    /// 开启一条直接接入本宿主控制面的进程内双工测试/内部通道。
    #[must_use]
    pub fn open_in_process_channel(
        &self,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        open_in_process_channel(
            Arc::clone(&self.app),
            Arc::clone(&self.registry),
            self.shutdown_token.child_token(),
        )
    }

    /// 以已由 `TrustGate` 预授权的不可伪造 [`ConnectionGrant`] 开启受控协议通道（测试多客户端协同专用）。
    #[must_use]
    pub fn open_pre_authorized_channel(
        &self,
        grant: ConnectionGrant,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        let (client_tx, server_rx) = mpsc::channel(64);
        let (server_tx, client_rx) = mpsc::channel(64);
        let app = Arc::clone(&self.app);
        let registry = Arc::clone(&self.registry);
        let cancel = self.shutdown_token.child_token();
        tokio::spawn(async move {
            serve_connection(
                app,
                registry,
                IngressPeerAuth::PreAuthorized(grant),
                server_rx,
                server_tx,
                cancel,
            )
            .await;
        });
        (client_tx, client_rx)
    }

    /// 受控测试旁路：按已授权 [`ConnectionGrant`] 的权威 `client_id` 暂存临时上行 `Blob`。
    ///
    /// # Errors
    ///
    /// 当授权缺少会话写权限、参数超限、标识冲突或底层存储不可用时返回 [`ContractErrorCategory`]。
    pub async fn stage_ephemeral_blob_for_grant(
        &self,
        grant: &ConnectionGrant,
        blob_id: String,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let Some(write) = grant.write_token() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        self.app
            .stage_ephemeral_blob(grant, write, blob_id, media_type, bytes, expires_at_ms)
            .await
    }

    /// 阻塞运行宿主主循环，直至通过 `HostShutdown` 或外部 `os_signal` 触发停机，随后完成五步确定性退出。
    pub async fn run_until_shutdown<F>(&self, os_signal: F)
    where
        F: std::future::Future<Output = ()>,
    {
        let ctrl_trigger = self.app.shutdown_trigger();
        tokio::select! {
            () = ctrl_trigger.cancelled() => {
                info!("收到控制面 HostShutdown 指令，准备停机");
                // 让出短暂调度时间，确保 HostShutdown CommandResult 先入站写出后再触发停机广播。
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            () = os_signal => {
                info!("收到系统终止信号，准备停机");
            }
        }
        self.shutdown().await;
    }

    /// 严格按架构五步顺序执行确定性停机（幂等可重入）：
    /// 1. 停止受理新连接并唤醒监听器退出；
    /// 2. 触发全局停机广播，向活跃连接发送 `Goodbye(HostShutdown)` 并等待排空；
    /// 3. 收敛全部 `SessionActor` 并整树终止回收受管子进程组；
    /// 4. 排空快照 FIFO 队列并退出 `TranscriptStore`（同步清理干净脏标）；
    /// 5. 退出 `SqliteControlStore` 并释放目录独占锁。
    pub async fn shutdown(&self) {
        if self.shutdown_completed.swap(true, Ordering::AcqRel) {
            return;
        }

        // Step 1: 停止受理新连接并立即唤醒本机监听线程。
        self.stop_flag.store(true, Ordering::Release);
        LocalOwnerListener::wake_for_shutdown(&self.endpoint, &self.stop_flag);
        let accept_join = self.accept_thread.lock().ok().and_then(|mut g| g.take());
        if let Some(handle) = accept_join {
            let _ = tokio::task::spawn_blocking(move || handle.join()).await;
        }

        // Step 2: 广播停机取消令牌并在宽限窗口内等待各通道送出 Goodbye 并排空注销。
        self.shutdown_token.cancel();
        let bg_joins = self
            .bg_tasks
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for task in bg_joins {
            let _ = task.await;
        }
        self.registry
            .broadcast_goodbye_and_drain(
                auriga_contract::DisconnectReason::HostShutdown,
                Duration::from_secs(1),
            )
            .await;
        let conn_joins = self
            .conn_threads
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if !conn_joins.is_empty() {
            let _ = tokio::task::spawn_blocking(move || {
                for handle in conn_joins {
                    let _ = handle.join();
                }
            })
            .await;
        }

        // Step 3: 收敛全部 SessionActor 并调用各自 HarnessSessionHandle::shutdown() 回收整树进程。
        self.app.shutdown_sessions().await;

        // Step 4: 排空 SnapshotWriteAdapter FIFO 队列，并关闭 TranscriptStore 专用写线程。
        let sink = Arc::clone(&self.snapshot_write_adapter);
        let ts = self.transcript_store.clone();
        let _ = tokio::task::spawn_blocking(move || {
            sink.drain_and_shutdown();
            if let Some(store) = ts {
                let _ = store.shutdown();
            }
        })
        .await;

        // Step 5: 排空关闭 ControlStore 独占单写线程并释放文件目录锁。
        let cs = Arc::clone(&self.control_store);
        let _ = tokio::task::spawn_blocking(move || cs.shutdown()).await;
        if let Ok(mut guard) = self.dir_lock.lock() {
            guard.take();
        }
        info!("Auriga 无头守护宿主已完成五步确定性停机");
    }
}

impl Drop for HeadlessHost {
    fn drop(&mut self) {
        if !self.shutdown_completed.swap(true, Ordering::AcqRel) {
            self.stop_flag.store(true, Ordering::Release);
            LocalOwnerListener::wake_for_shutdown(&self.endpoint, &self.stop_flag);
            self.shutdown_token.cancel();
            if let Ok(mut guard) = self.bg_tasks.lock() {
                for task in std::mem::take(&mut *guard) {
                    task.abort();
                }
            }
            if let Some(handle) = self.accept_thread.lock().ok().and_then(|mut g| g.take()) {
                let _ = handle.join();
            }
            if let Ok(mut guard) = self.conn_threads.lock() {
                for handle in std::mem::take(&mut *guard) {
                    let _ = handle.join();
                }
            }
            self.snapshot_write_adapter.drain_and_shutdown();
            if let Some(store) = &self.transcript_store {
                let _ = store.shutdown();
            }
            let _ = self.control_store.shutdown();
            if let Ok(mut guard) = self.dir_lock.lock() {
                guard.take();
            }
        }
    }
}

struct AcceptLoopContext {
    listener: LocalOwnerListener,
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
    rt_handle: Handle,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    #[cfg(feature = "s1-topology-probe")]
    s1_desktop_exe: Option<std::path::PathBuf>,
}

fn run_ipc_accept_loop(mut ctx: AcceptLoopContext) {
    while !ctx.stop_flag.load(Ordering::Acquire) {
        match ctx.listener.accept_interruptible(&ctx.stop_flag) {
            Ok(Some((stream, peer))) => {
                spawn_ipc_connection(&ctx, stream, peer);
            }
            Ok(None) => break,
            Err(err) => {
                if ctx.stop_flag.load(Ordering::Acquire) {
                    break;
                }
                match err {
                    auriga_platform::PlatformError::PeerRejected { .. } => {
                        warn!("拒绝非法本机 Owner 通道连接: {err}");
                    }
                    other => {
                        // 单次客户端在内核读取对端凭据前秒断等瞬时 I/O 异常不得终止监听器或删除套接字。
                        warn!("本机 Owner 通道单次连接受理异常（保持监听）: {other}");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        }
    }
}

fn spawn_ipc_connection(
    ctx: &AcceptLoopContext,
    stream: LocalOwnerStream,
    peer: LocalPeerIdentity,
) {
    let Some(peer_uid) = OsUserId::new(peer.os_user_id) else {
        return;
    };
    #[cfg(feature = "s1-topology-probe")]
    let evidence = if ctx.s1_desktop_exe.as_ref().is_some_and(|expected| {
        auriga_platform::s1_topology::executable_path(peer.pid)
            .is_ok_and(|actual| actual == *expected)
    }) {
        LocalPeerEvidence::S1VerifiedDesktop(peer_uid)
    } else {
        LocalPeerEvidence::OsPeerCredential(peer_uid)
    };
    #[cfg(not(feature = "s1-topology-probe"))]
    let evidence = LocalPeerEvidence::OsPeerCredential(peer_uid);
    let (in_tx, in_rx) = mpsc::channel::<ClientFrame>(64);
    let (out_tx, out_rx) = mpsc::channel::<ServerFrame>(256);
    let conn_cancel = ctx.shutdown_token.child_token();

    ctx.rt_handle.spawn(serve_connection(
        Arc::clone(&ctx.app),
        Arc::clone(&ctx.registry),
        IngressPeerAuth::Local(evidence),
        in_rx,
        out_tx,
        conn_cancel.clone(),
    ));

    if let Ok(handle) = std::thread::Builder::new()
        .name("auriga-ipc-conn".to_owned())
        .spawn(move || pump_local_owner_stream(stream, &in_tx, out_rx, &conn_cancel))
        && let Ok(mut guard) = ctx.conn_threads.lock()
    {
        guard.retain(|h| !h.is_finished());
        guard.push(handle);
    }
}

struct HostStorage {
    blob_lease_adapter: Arc<HostBlobLeaseAdapter>,
    snapshot_write_adapter: Arc<HostSnapshotWriteAdapter>,
    snapshot_read_adapter: Arc<HostSnapshotReadAdapter>,
    recovery_adapter: Arc<HostSnapshotRecoveryAdapter>,
    transcript_store: Option<Arc<TranscriptStore>>,
    node_id: String,
    control_store: Arc<SqliteControlStore>,
    endpoint: LocalOwnerEndpoint,
    // Keep the data directory locked until storage drops on startup failure.
    dir_lock: DirectoryLock,
}

fn open_host_storage(
    config: &HeadlessHostConfig,
    #[cfg(feature = "s1-topology-probe")] s1_phase: impl Fn(&str),
) -> Result<HostStorage, HostStartError> {
    config.paths.prepare_storage_dirs()?;
    let endpoint = LocalOwnerEndpoint::for_data_dir(&config.paths.data_dir)?;
    let meta = endpoint.as_display_path();
    let dir_lock = DirectoryLock::try_acquire(&config.paths.lock_file, Some(&meta))?;
    #[cfg(feature = "s1-topology-probe")]
    s1_phase("storage_locked");

    let control_store = Arc::new(SqliteControlStore::open(
        &config.paths.control_db,
        ControlStoreConfig::default(),
    )?);
    let anchor =
        load_or_init_node_anchor(&config.paths.data_dir).map_err(HostStartError::Runtime)?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let identity = control_store
        .get_or_init_node_identity(&config.node_id, &anchor.fingerprint, now_ms)
        .map_err(|err| HostStartError::Runtime(format!("加载持久化节点身份失败：{err}")))?;
    #[cfg(feature = "s1-topology-probe")]
    s1_phase("control_db_ready");

    let (transcript_store, recovery_adapter, snapshot_read_adapter, snapshot_write_adapter) =
        open_transcript_adapters(&config.paths);
    let blob_lease_adapter = transcript_store.as_ref().map_or_else(
        || Arc::new(HostBlobLeaseAdapter::unavailable()),
        |ts| Arc::new(HostBlobLeaseAdapter::new(Arc::clone(ts))),
    );
    #[cfg(feature = "s1-topology-probe")]
    s1_phase("transcript_ready");

    Ok(HostStorage {
        endpoint,
        dir_lock,
        control_store,
        node_id: identity.node_id,
        transcript_store,
        recovery_adapter,
        snapshot_read_adapter,
        snapshot_write_adapter,
        blob_lease_adapter,
    })
}

fn init_trust_gate(
    verifier: Box<dyn DeviceSignatureVerifier>,
) -> Result<Arc<TrustGate>, HostStartError> {
    let host_boot_id = generate_host_boot_id()?;
    let raw_uid = current_os_user_id()?;
    let owner_uid = OsUserId::new(raw_uid)
        .ok_or_else(|| HostStartError::Runtime("当前操作系统用户标识为空".to_owned()))?;
    Ok(Arc::new(TrustGate::new(host_boot_id, owner_uid, verifier)))
}

fn build_harness_adapter(
    process_registry: &Arc<ManagedProcessRegistry>,
    harness_registry: HarnessRegistryConfig,
    harness_request_timeout: Duration,
) -> (Arc<HostHarnessAdapter>, usize) {
    let login_env = capture_login_shell_env(Duration::from_secs(3))
        .unwrap_or_else(|_| LoginEnvSnapshot::from_filtered_map(std::env::vars().collect()));
    let env_path_count = login_env.path_entries().len();
    let adapter = Arc::new(HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(process_registry),
        harness_registry,
        login_env,
        harness_request_timeout,
    ));
    (adapter, env_path_count)
}

#[derive(Clone, Copy)]
struct HostRuntimeAssemblyInputs<'a> {
    data_dir: &'a std::path::Path,
    node_id: &'a str,
    policy: SessionResourcePolicy,
    idle_reclaim_override: Option<Duration>,
    purge_interval: Duration,
    env_path_count: usize,
}

struct AssembledControlPlane {
    app: Arc<ControlPlaneApp>,
    registry: Arc<ConnectionRegistry>,
    shutdown_token: CancellationToken,
    stop_flag: Arc<AtomicBool>,
    conn_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    bg_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

fn assemble_control_plane_runtime(
    inputs: HostRuntimeAssemblyInputs<'_>,
    control_store: Arc<SqliteControlStore>,
    trust: Arc<TrustGate>,
    snapshot_adapters: (
        Arc<HostSnapshotRecoveryAdapter>,
        Arc<HostSnapshotReadAdapter>,
        Arc<HostSnapshotWriteAdapter>,
    ),
    io_adapters: (Arc<HostHarnessAdapter>, Arc<HostBlobLeaseAdapter>),
) -> AssembledControlPlane {
    let (recovery_adapter, snapshot_read_adapter, snapshot_write_adapter) = snapshot_adapters;
    let (harness_adapter, blob_lease_adapter) = io_adapters;
    let backup_port: Arc<dyn HostBackupPort> = Arc::new(HostBackupService::new(
        inputs.data_dir.to_path_buf(),
        Arc::clone(&control_store),
    ));
    let app_cfg = build_app_config(
        inputs.node_id.to_owned(),
        inputs.policy,
        inputs.idle_reclaim_override,
        backup_port,
        inputs.env_path_count,
    );
    let rec_port: Arc<dyn SnapshotRecoverySource> = recovery_adapter;
    let read_port: Arc<dyn SnapshotReadSource> = snapshot_read_adapter;
    let sink_port: Arc<dyn SnapshotWriteSink> = snapshot_write_adapter;
    let harness_port: Arc<dyn HarnessPort> = harness_adapter;
    let registry = ConnectionRegistry::new();
    let shutdown_token = CancellationToken::new();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let conn_threads = Arc::new(Mutex::new(Vec::new()));
    let invalidation_task =
        registry.spawn_invalidation_listener(Arc::clone(&trust), shutdown_token.child_token());
    let purge_task = spawn_ephemeral_blob_purge_task(
        Arc::clone(&blob_lease_adapter),
        inputs.purge_interval,
        shutdown_token.child_token(),
    );
    let blob_port: Arc<dyn BlobLeasePort> = blob_lease_adapter;
    let app = Arc::new(
        ControlPlaneApp::with_blob_lease(
            app_cfg,
            trust,
            control_store,
            rec_port,
            sink_port,
            harness_port,
            blob_port,
        )
        .with_snapshot_reader(read_port),
    );
    let bg_tasks = Mutex::new(vec![invalidation_task, purge_task]);
    AssembledControlPlane {
        app,
        registry,
        shutdown_token,
        stop_flag,
        conn_threads,
        bg_tasks,
    }
}

fn build_app_config(
    node_id: String,
    policy: SessionResourcePolicy,
    idle_reclaim_override: Option<Duration>,
    host_backup_port: Arc<dyn HostBackupPort>,
    env_path_count: usize,
) -> AppConfig {
    let mut app_cfg = AppConfig::new(node_id);
    app_cfg.policy = policy;
    app_cfg.idle_reclaim_override = idle_reclaim_override;
    app_cfg.host_backup_port = host_backup_port;
    app_cfg.workspace_canonicalizer = Arc::new(|raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        canonicalize_workspace_path(std::path::Path::new(trimmed))
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|_| ContractErrorCategory::InvalidRequest)
    });
    let path_count_u32 = u32::try_from(env_path_count).unwrap_or(u32::MAX);
    app_cfg.doctor_probe = Arc::new(move || HostDoctorSummary {
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        data_dir_ok: true,
        path_entries_count: path_count_u32,
        keyring_available: false,
    });
    app_cfg
}

#[allow(clippy::too_many_arguments)]
fn spawn_ipc_accept_thread(
    endpoint: &LocalOwnerEndpoint,
    process_registry: &Arc<ManagedProcessRegistry>,
    app: &Arc<ControlPlaneApp>,
    registry: &Arc<ConnectionRegistry>,
    shutdown_token: &CancellationToken,
    stop_flag: &Arc<AtomicBool>,
    rt_handle: Handle,
    conn_threads: &Arc<Mutex<Vec<JoinHandle<()>>>>,
    #[cfg(feature = "s1-topology-probe")] s1_desktop_exe: Option<std::path::PathBuf>,
) -> Result<JoinHandle<()>, HostStartError> {
    let listener = LocalOwnerListener::bind(endpoint.clone(), Arc::clone(process_registry))?;
    let ctx = AcceptLoopContext {
        listener,
        app: Arc::clone(app),
        registry: Arc::clone(registry),
        shutdown_token: shutdown_token.clone(),
        stop_flag: Arc::clone(stop_flag),
        rt_handle,
        conn_threads: Arc::clone(conn_threads),
        #[cfg(feature = "s1-topology-probe")]
        s1_desktop_exe,
    };
    std::thread::Builder::new()
        .name("auriga-local-ipc-accept".to_owned())
        .spawn(move || run_ipc_accept_loop(ctx))
        .map_err(|err| HostStartError::Runtime(format!("启动 IPC 监听线程失败: {err}")))
}

fn spawn_ephemeral_blob_purge_task(
    blob_lease: Arc<HostBlobLeaseAdapter>,
    interval: Duration,
    shutdown: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let tick_interval = if interval.is_zero() {
        Duration::from_millis(20)
    } else {
        interval
    };
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(tick_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // 消耗 tokio::time::interval 首次立即触发的空 tick，等待实际周期后才开始清理。
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let lease = Arc::clone(&blob_lease);
                    let now_ms = current_unix_ms();
                    let _ = tokio::task::spawn_blocking(move || lease.purge_expired(now_ms)).await;
                }
            }
        }
    })
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

fn open_transcript_adapters(
    paths: &HostPaths,
) -> (
    Option<Arc<TranscriptStore>>,
    Arc<HostSnapshotRecoveryAdapter>,
    Arc<HostSnapshotReadAdapter>,
    Arc<HostSnapshotWriteAdapter>,
) {
    let transcript_res = TranscriptStore::open(
        &paths.transcript_db,
        &paths.blobs_dir,
        TranscriptStoreConfig::default(),
    );
    match transcript_res {
        Ok(ts) => {
            let ts_arc = Arc::new(ts);
            let sink = Arc::new(HostSnapshotWriteAdapter::new(Arc::clone(&ts_arc)));
            let rec = Arc::new(HostSnapshotRecoveryAdapter::with_write_barrier(
                Arc::clone(&ts_arc),
                Arc::clone(&sink),
            ));
            let reader = Arc::new(HostSnapshotReadAdapter::new(Arc::clone(&ts_arc)));
            (Some(ts_arc), rec, reader, sink)
        }
        Err(err) => {
            warn!("transcript.db 打开失败，保守降级为不可用状态: {err}");
            (
                None,
                Arc::new(HostSnapshotRecoveryAdapter::unavailable()),
                Arc::new(HostSnapshotReadAdapter::unavailable()),
                Arc::new(HostSnapshotWriteAdapter::unavailable()),
            )
        }
    }
}

fn pump_local_owner_stream(
    mut stream: LocalOwnerStream,
    in_tx: &mpsc::Sender<ClientFrame>,
    mut out_rx: mpsc::Receiver<ServerFrame>,
    cancel: &CancellationToken,
) {
    let mut cancel_deadline: Option<Instant> = None;
    loop {
        let mut channel_disconnected = false;
        let mut goodbye_sent = false;
        loop {
            match out_rx.try_recv() {
                Ok(frame) => {
                    let is_goodbye = matches!(frame, ServerFrame::Goodbye { .. });
                    if write_contract_frame(&mut stream, &frame).is_err() {
                        return;
                    }
                    if is_goodbye {
                        goodbye_sent = true;
                        break;
                    }
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    channel_disconnected = true;
                    break;
                }
            }
        }
        if goodbye_sent || channel_disconnected {
            break;
        }
        if cancel.is_cancelled() {
            let deadline =
                cancel_deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
            if Instant::now() >= *deadline {
                break;
            }
        }
        match read_client_frame_poll(&mut stream, Duration::from_millis(20)) {
            Ok(Some(client_frame)) => {
                if in_tx.blocking_send(client_frame).is_err() {
                    break;
                }
            }
            Ok(None) => {}
            Err(PollReadOutcome::Eof | PollReadOutcome::ProtocolError) => break,
        }
    }
}

enum PollReadOutcome {
    Eof,
    ProtocolError,
}

fn read_client_frame_poll(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<Option<ClientFrame>, PollReadOutcome> {
    let mut first = [0u8; 1];
    match stream.read_with_timeout(&mut first, timeout) {
        Ok(Some(0)) => return Err(PollReadOutcome::Eof),
        Ok(Some(_)) => {}
        Ok(None) => return Ok(None),
        Err(_) => return Err(PollReadOutcome::ProtocolError),
    }

    let mut hdr = [0u8; 4];
    hdr[0] = first[0];
    if stream.read_exact(&mut hdr[1..]).is_err() {
        return Err(PollReadOutcome::ProtocolError);
    }
    let len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    // 分配载荷缓冲前严格按契约硬上限检查（防恶意长度头 OOM）。
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(PollReadOutcome::ProtocolError);
    }
    let mut payload = vec![0u8; len];
    if stream.read_exact(&mut payload).is_err() {
        return Err(PollReadOutcome::ProtocolError);
    }
    serde_json::from_slice::<ClientFrame>(&payload)
        .map(Some)
        .map_err(|_| PollReadOutcome::ProtocolError)
}

fn write_contract_frame<T: serde::Serialize>(
    stream: &mut LocalOwnerStream,
    frame: &T,
) -> Result<(), FrameCodecError> {
    let bytes = encode_frame_bytes(frame)?;
    stream.write_all(&bytes).map_err(FrameCodecError::Io)?;
    stream.flush().map_err(FrameCodecError::Io)?;
    Ok(())
}

/// 同步通过本机 Owner 通道完成 `LocalAdminCli` 握手并发送一条单发控制指令，随后等待并关闭连接。
///
/// # Errors
///
/// 本机 `LocalAdminCli` RPC 细粒度错误分类（区分连接端点不可达与在线宿主业务拒绝）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalAdminRpcError {
    /// 目标本机通道无在线宿主在监听（可判定当前离线）。
    Connect(String),
    /// 已连上宿主但协议交互或指令执行失败。
    Command(String),
}

impl fmt::Display for LocalAdminRpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(msg) | Self::Command(msg) => f.write_str(msg),
        }
    }
}

/// 经本机 Owner 通道以 `LocalAdminCli` 身份执行单次管理命令并返回细粒度错误分类。
///
/// # Errors
///
/// 区分端点不可达（`Connect`）与已建立通道后的拒绝/报错（`Command`）。
pub fn execute_local_admin_rpc_detailed(
    endpoint: &LocalOwnerEndpoint,
    command: auriga_contract::CommandPayload,
    timeout: Duration,
) -> Result<auriga_contract::CommandResponse, LocalAdminRpcError> {
    use auriga_contract::{ClientKind, CommandOutcome, HelloFrame};

    let mut stream = LocalOwnerStream::connect(endpoint)
        .map_err(|err| LocalAdminRpcError::Connect(format!("连接本机宿主通道失败：{err}")))?;

    write_contract_frame(
        &mut stream,
        &ClientFrame::Hello {
            hello: HelloFrame::current(ClientKind::LocalAdminCli),
            device_assertion: None,
        },
    )
    .map_err(|err| LocalAdminRpcError::Command(format!("发送握手帧失败：{err}")))?;

    let welcome: ServerFrame =
        read_frame_bounded(&mut stream, timeout).map_err(LocalAdminRpcError::Command)?;
    if !matches!(welcome, ServerFrame::Welcome { .. }) {
        return Err(LocalAdminRpcError::Command(format!(
            "本机宿主拒绝管理连接：{welcome:?}"
        )));
    }

    let req_id = format!(
        "cli-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    write_contract_frame(
        &mut stream,
        &ClientFrame::Command {
            request_id: req_id.clone(),
            command,
        },
    )
    .map_err(|err| LocalAdminRpcError::Command(format!("发送管理指令失败：{err}")))?;

    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(LocalAdminRpcError::Command(
                "等待宿主返回指令结果超时".to_owned(),
            ));
        }
        let frame: ServerFrame =
            read_frame_bounded(&mut stream, rem).map_err(LocalAdminRpcError::Command)?;
        match frame {
            ServerFrame::CommandResult {
                request_id: got_id,
                outcome,
            } if got_id == req_id => match outcome {
                CommandOutcome::Ok { response } => return Ok(response),
                CommandOutcome::Err { category, message } => {
                    return Err(LocalAdminRpcError::Command(format!(
                        "宿主拒绝指令 ({category:?}): {message}"
                    )));
                }
            },
            ServerFrame::Goodbye { reason } => {
                return Err(LocalAdminRpcError::Command(format!(
                    "连接在收到结果前被宿主关闭 ({reason:?})"
                )));
            }
            _ => {}
        }
    }
}

/// 经本机 Owner 通道以 `LocalAdminCli` 身份执行单次管理命令（供 `auri status` / `auri stop` / 集成测试使用）。
///
/// # Errors
///
/// 连接端点失败、握手拒绝、编解码失败或命令被对端拒绝时返回可读错误说明。
pub fn execute_local_admin_rpc(
    endpoint: &LocalOwnerEndpoint,
    command: auriga_contract::CommandPayload,
    timeout: Duration,
) -> Result<auriga_contract::CommandResponse, String> {
    execute_local_admin_rpc_detailed(endpoint, command, timeout).map_err(|err| err.to_string())
}

fn read_frame_bounded(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<ServerFrame, String> {
    let deadline = Instant::now() + timeout;
    let mut first = [0u8; 1];
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("读取本机宿主响应超时".to_owned());
        }
        match stream.read_with_timeout(&mut first, rem.min(Duration::from_millis(50))) {
            Ok(Some(0)) => return Err("本机宿主提前关闭了连接".to_owned()),
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(err) => return Err(format!("读取本机宿主响应失败：{err}")),
        }
    }
    let mut hdr = [0u8; 4];
    hdr[0] = first[0];
    stream
        .read_exact(&mut hdr[1..])
        .map_err(|err| format!("读取响应长度头失败：{err}"))?;
    let len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(format!("非法服务端帧长度：{len}"));
    }
    let mut payload = vec![0u8; len];
    stream
        .read_exact(&mut payload)
        .map_err(|err| format!("读取响应载荷失败：{err}"))?;
    serde_json::from_slice::<ServerFrame>(&payload)
        .map_err(|err| format!("解析服务端响应帧失败：{err}"))
}
