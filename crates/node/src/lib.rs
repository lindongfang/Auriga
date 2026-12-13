//! 无头节点的嵌入入口。调用方通过协议通道访问业务能力。
mod internal;
use internal::{
    CLI_NAME, DEFAULT_CONFIG_FILE, HeadlessHost, HeadlessHostConfig, HostStartError,
    LocalAdminRpcError, backup, blob_adapter, blob_ingress, blob_read, control_store, device_cli,
    execute_local_admin_rpc, execute_local_admin_rpc_detailed, format_cli_version, harness_adapter,
    harness_guardrails, keyvault_adapter, logging, login_env, probe_harness, remote_cli,
    remote_gateway_adapter, runtime, snapshot_adapter, storage_ops, workspace_fs, worktree_adapter,
};
mod cli;
#[doc(hidden)]
pub use cli::run_cli;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use crate::internal::*;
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
use auriga_platform::{HostPaths, ipc::LocalOwnerEndpoint};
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
pub struct Node(HeadlessHost);
impl Node {
    /// 在调用方 `Tokio` 运行时中启动节点，不安装进程信号或全局日志。
    /// # Errors
    /// 目录被占、配置无效或服务不可用时启动失败。
    pub fn start(config: NodeConfig) -> Result<Self, NodeError> {
        HeadlessHost::start(config.0)
            .map(Self)
            .map_err(NodeError::from)
    }
    #[must_use]
    pub fn node_id(&self) -> &str {
        self.0.node_id()
    }
    #[must_use]
    pub fn identity_fingerprint(&self) -> &str {
        self.0.identity_fingerprint()
    }
    #[must_use]
    pub const fn endpoint(&self) -> &LocalOwnerEndpoint {
        self.0.endpoint()
    }
    /// 返回尚未握手的进程内通道。每条通道均须独立完成 Hello。
    #[must_use]
    pub fn open_in_process_channel(
        &self,
    ) -> (mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>) {
        self.0.open_in_process_channel()
    }
    /// 停止接入，排空会话和驱动后释放目录锁。
    pub async fn shutdown(self) {
        self.0.shutdown().await;
    }
}
