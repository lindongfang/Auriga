//! 无头节点的嵌入入口。调用方通过协议通道访问业务能力。
mod app;
mod domain;
mod ingress;
#[cfg(test)]
#[path = "tests/m2_tests/mod.rs"]
mod m2_tests;
#[cfg(test)]
#[path = "tests/m4_trust_tests.rs"]
mod m4_trust_tests;
mod ports;
#[cfg(test)]
use domain::hpke_digest;
#[cfg(test)]
#[path = "../tests/support/digest_receiver.rs"]
mod digest_receiver;
mod internal;
#[cfg(feature = "test-support")]
mod management;
#[cfg(test)]
mod tests;
#[cfg(feature = "test-support")]
use management::logging;
#[cfg(not(feature = "test-support"))]
mod logging {
    pub use crate::internal::log_summary::EffectiveLogLevelSummary;
    pub use auriga_platform::redaction::redact_sensitive_text;
    pub fn recorded_effective_log_level_summary() -> EffectiveLogLevelSummary {
        EffectiveLogLevelSummary::default()
    }
}
#[cfg(feature = "test-support")]
use internal::runtime;
use internal::{
    DEFAULT_CONFIG_FILE, HeadlessHost, HeadlessHostConfig, HostStartError, backup, blob_adapter,
    blob_ingress, blob_read, control_store, harness_adapter, harness_guardrails, keyvault_adapter,
    login_env, remote_gateway_adapter, snapshot_adapter, storage_ops, workspace_fs,
    worktree_adapter,
};
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use crate::domain::ops::TwoTierIdempotencyService;
    pub use crate::domain::trust::{
        ClientReadToken, LocalAdminToken, LocalOwnerToken, NotifierWatchToken, OsUserId,
        SessionWriteToken,
    };
    pub use crate::domain::trust::{
        ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, PairedDevice, PairedDeviceKind,
    };
    pub use crate::domain::{extensions, hpke_digest, session_hub};
    pub use crate::ingress::session::CANDIDATE_OBSERVER;
    pub use crate::internal::{
        AdmittedRemotePeer, BLOB_RESPONSE_SECURITY_HEADERS, BlobReadOutcome, DEFAULT_CONFIG_FILE,
        DEFAULT_MANAGED_WORKTREES_DIR_NAME, DesktopConnectionBacking, HeadlessHost,
        HeadlessHostConfig, HostBlobLeaseAdapter, HostRemoteBackend, HostRemoteGatewayController,
        HostRunMode, HostSnapshotReadAdapter, HostSnapshotRecoveryAdapter,
        HostSnapshotWriteAdapter, HostStartError, HostStorageMaintenanceAdapter,
        HostWorkspaceFsAdapter, HostWorktreeAdapter, LOCAL_IPC_NAMESPACE, MAX_BLOB_RESPONSE_BYTES,
        PlatformTlsIdentitySigner, RemoteBackend, RemoteGateway, RemoteGatewayMode, RemotePeerRole,
        SharedDaemonIdleSleepOverride, StorageOpsConfig, TlsProvisioningMode, backup, blob_adapter,
        blob_ingress, blob_read, control_store, extension_probe, harness_adapter,
        harness_guardrails, host_paths, keyvault_adapter, load_storage_ops_config, log_summary,
        login_env, read_blob_range_from_dir, remote_gateway_adapter, runtime, snapshot_adapter,
        storage_ops, workspace_fs, worktree_adapter,
    };
    pub use crate::internal::{
        FRAME_OBSERVER, PAIR_ROUTE_PATH, RemoteGatewayConfig, RemotePairingPollOutcome,
        RemotePairingSubmitOutcome, extract_cert_spki_der, sha256_hex,
    };
    pub use crate::management::{
        CLI_NAME, LocalAdminRpcError, device_cli, execute_local_admin_rpc,
        execute_local_admin_rpc_detailed, format_cli_version, format_fingerprint_grouped, logging,
        probe_harness, remote_cli,
    };
    pub use crate::ports::control_store::ControlStore;
    pub use crate::ports::{
        blob, browser, control_store as control_port, harness, snapshot, workspace,
    };
    pub use crate::remote_gateway_adapter::inspect_and_build_custom_tls_config;
    pub use auriga_transcript_store::blob_file_path;
    pub use auriga_workspace::worktree::{GitWorktreeExecOptions, resolve_git_executable};
}
use crate::internal::host_paths::HostPaths;
use auriga_platform::ipc::LocalOwnerEndpoint;
use auriga_protocol::{ClientFrame, ServerFrame};
use tokio::sync::mpsc;

/// 节点目录与运行配置。密钥保管遵守本机策略。
pub struct NodeConfig(HeadlessHostConfig);
impl NodeConfig {
    /// 使用显式数据目录和日志目录。
    /// # Errors
    /// 目录不合法或运行配置不可用时拒绝创建。
    pub fn new(
        data_dir: impl Into<std::path::PathBuf>,
        log_dir: impl Into<std::path::PathBuf>,
    ) -> Result<Self, NodeError> {
        let paths =
            HostPaths::from_data_dir(data_dir, log_dir).map_err(|_| NodeError::InvalidDirectory)?;
        HeadlessHostConfig::for_paths(paths)
            .map(Self)
            .map_err(NodeError::from)
    }
}
/// 启动阶段的脱敏错误。完整诊断由节点本地管理入口提供。
#[derive(Debug, PartialEq, Eq)]
pub enum NodeError {
    InvalidDirectory,
    PlatformUnavailable,
    StorageUnavailable,
    RuntimeUnavailable,
}
impl From<HostStartError> for NodeError {
    fn from(err: HostStartError) -> Self {
        match err {
            HostStartError::Platform(_) => Self::PlatformUnavailable,
            HostStartError::ControlStore(_) => Self::StorageUnavailable,
            HostStartError::Runtime(_) => Self::RuntimeUnavailable,
        }
    }
}
impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "节点启动失败 ({self:?})")
    }
}
impl std::error::Error for NodeError {}
/// 运行中的独占节点。退出前调用 [`Node::shutdown`]。
///
/// ```compile_fail
/// fn access(node:&auriga_node::Node){let _=node.app();}
/// ```
/// ```compile_fail
/// fn access(node:&auriga_node::Node){let _=node.control_store();}
/// ```
/// ```compile_fail
/// fn access(node:&auriga_node::Node){let _=node.trust_gate();}
/// ```
/// ```compile_fail
/// use auriga_node::run_cli;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::internal::transport;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::internal::adapters;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::internal::runtime::HeadlessHost;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::app;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::domain;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::ingress;
/// ```
/// ```compile_fail,E0603
/// use auriga_node::ports;
/// ```
pub struct Node {
    host: std::sync::Arc<HeadlessHost>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    owner: tokio::task::JoinHandle<()>,
}
impl Node {
    /// 在调用方 `Tokio` 运行时中启动节点，不安装进程信号或全局日志。
    /// # Errors
    /// 目录被占、配置无效或服务不可用时启动失败。
    pub fn start(config: NodeConfig) -> Result<Self, NodeError> {
        let host = std::sync::Arc::new(HeadlessHost::start(config.0)?);
        let worker = host.clone();
        let (stop, request) = tokio::sync::oneshot::channel();
        // 调用方等待的 future 可以取消，节点的五步停机仍由同一任务负责。
        let owner = tokio::spawn(async move {
            worker
                .run_until_shutdown(async {
                    let _ = request.await;
                })
                .await;
        });
        Ok(Self {
            host,
            stop: Some(stop),
            owner,
        })
    }
    #[must_use]
    pub fn node_id(&self) -> &str {
        self.host.node_id()
    }
    #[must_use]
    pub fn identity_fingerprint(&self) -> &str {
        self.host.identity_fingerprint()
    }
    #[must_use]
    pub fn endpoint(&self) -> &LocalOwnerEndpoint {
        self.host.endpoint()
    }
    /// 返回尚未握手的进程内通道。每条通道均须独立完成 Hello。
    #[must_use]
    pub fn open_in_process_channel(
        &self,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        self.host.open_in_process_channel()
    }
    /// 在同一实例上可以反复等待。等待者退出不取消已交给宿主的停机。
    /// # Errors
    /// 期限内未确认完成时返回本实例的资源计数，目录锁仍归宿主管理。
    pub async fn shutdown_with_timeout(
        &mut self,
        limit: std::time::Duration,
    ) -> Result<(), Box<auriga_platform::process::spawner::Snapshot>> {
        self.request_stop();
        self.host.shutdown_with_timeout(limit).await
    }
    fn request_stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// 停止接入，排空会话和驱动后释放目录锁。
    /// 收到 `auri stop` 也会启动同一清理流程。取消等待不会取消清理，
    /// 调用方应保持 Tokio 运行时存活直到清理完成。
    pub async fn shutdown(mut self) {
        self.request_stop();
        if let Err(err) = self.owner.await
            && err.is_panic()
        {
            std::panic::resume_unwind(err.into_panic());
        }
    }
}
