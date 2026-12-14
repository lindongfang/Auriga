//! 无头节点的嵌入入口。调用方通过协议通道访问业务能力。
mod internal;
#[cfg(feature = "test-support")]
mod management;
#[cfg(feature = "test-support")]
use internal::runtime;
use internal::{
    DEFAULT_CONFIG_FILE, HeadlessHost, HeadlessHostConfig, HostStartError, backup, blob_adapter,
    blob_ingress, blob_read, control_store, harness_adapter, harness_guardrails, keyvault_adapter,
    logging, login_env, remote_gateway_adapter, snapshot_adapter, storage_ops, workspace_fs,
    worktree_adapter,
};
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use crate::internal::*;
    pub use crate::management::*;
    pub use auriga_control_plane::domain::trust::{
        ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, PairedDevice, PairedDeviceKind,
    };
    pub use auriga_control_plane::ports::control_store::ControlStore;
    pub use auriga_remote_gateway::{
        PAIR_ROUTE_PATH, extract_cert_spki_der, inspect_and_build_custom_tls_config, sha256_hex,
    };
    pub use auriga_transcript_store::blob_file_path;
    pub use auriga_workspace::worktree::{GitWorktreeExecOptions, resolve_git_executable};
}
use auriga_client::host_paths::HostPaths;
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
