//! 节点装配仅供本包和集成测试。
#[path = "backup.rs"]
pub mod backup;
pub use auriga_client::{blob_read, logging};
#[path = "blob_adapter.rs"]
pub mod blob_adapter;
#[path = "blob_ingress.rs"]
pub mod blob_ingress;

#[path = "control_store.rs"]
pub mod control_store;
#[path = "device_cli.rs"]
pub mod device_cli;
#[path = "harness_adapter/mod.rs"]
pub mod harness_adapter;
#[path = "harness_guardrails.rs"]
pub mod harness_guardrails;
#[path = "keyvault_adapter.rs"]
pub mod keyvault_adapter;

#[path = "login_env.rs"]
pub mod login_env;
#[path = "probe_harness.rs"]
pub mod probe_harness;
#[path = "remote_cli.rs"]
pub mod remote_cli;
#[path = "remote_gateway_adapter.rs"]
pub mod remote_gateway_adapter;
#[path = "runtime.rs"]
pub mod runtime;
#[path = "snapshot_adapter.rs"]
pub mod snapshot_adapter;
#[path = "storage_ops.rs"]
pub mod storage_ops;
#[path = "workspace_fs.rs"]
pub mod workspace_fs;
#[path = "worktree_adapter.rs"]
pub mod worktree_adapter;

#[cfg(feature = "test-support")]
pub use blob_adapter::HostBlobLeaseAdapter;
#[cfg(feature = "test-support")]
pub use blob_read::{BlobReadOutcome, MAX_BLOB_RESPONSE_BYTES, read_blob_range_from_dir};
#[cfg(feature = "test-support")]
pub use harness_adapter::SharedDaemonIdleSleepOverride;
#[cfg(feature = "test-support")]
pub use remote_gateway_adapter::{
    HostRemoteBackend, HostRemoteGatewayController, PlatformTlsIdentitySigner,
};
pub use runtime::{
    HeadlessHost, HeadlessHostConfig, HostStartError, LocalAdminRpcError, execute_local_admin_rpc,
    execute_local_admin_rpc_detailed,
};
#[cfg(feature = "test-support")]
pub use snapshot_adapter::{
    HostSnapshotReadAdapter, HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter,
};
#[cfg(feature = "test-support")]
pub use storage_ops::{HostStorageMaintenanceAdapter, StorageOpsConfig, load_storage_ops_config};
#[cfg(feature = "test-support")]
pub use workspace_fs::HostWorkspaceFsAdapter;
#[cfg(feature = "test-support")]
pub use worktree_adapter::{DEFAULT_MANAGED_WORKTREES_DIR_NAME, HostWorktreeAdapter};

#[cfg(feature = "test-support")]
use auriga_protocol::AccessScope;
use auriga_protocol::product_version;
#[cfg(feature = "test-support")]
pub use auriga_remote_gateway::RemoteBackend;
#[cfg(feature = "test-support")]
pub use auriga_remote_gateway::{
    AdmittedRemotePeer, RemoteGateway, RemoteGatewayMode, RemotePeerRole, TlsProvisioningMode,
};

/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 默认节点配置文件名。
pub const DEFAULT_CONFIG_FILE: &str = "auriga.toml";

/// 本机 Owner 通道派生域标签前缀（Windows Named Pipe / macOS & Linux 短路径 UDS）。
#[cfg(feature = "test-support")]
pub const LOCAL_IPC_NAMESPACE: &str = "auriga/local-ipc/v3";

/// 桌面端 `auriga-blob` 自定义协议响应强制附带的安全响应头集合（配合主窗口 `Origin` 精确核验）。
#[cfg(feature = "test-support")]
pub const BLOB_RESPONSE_SECURITY_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Cross-Origin-Resource-Policy", "same-site"),
];

/// 持有数据目录独占锁的原生宿主运行形态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(feature = "test-support")]
pub enum HostRunMode {
    /// Tauri v2 桌面托盘常驻 + 按需生灭 `WebView` 窗口形态。
    DesktopTray,
    /// `auri daemon start` 纯命令行无头运行形态。
    HeadlessDaemon,
}

/// 桌面工作台启动时接入统一共享通信入口的底层承载方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(feature = "test-support")]
pub enum DesktopConnectionBacking {
    /// 本进程非阻塞抢锁成功，通过进程内双工通道直接接入本进程控制面（授予 `AccessScope::LocalOwner`）。
    InProcessHost,
    /// 内核文件锁已被当前用户后台宿主持有，经有界退避窗口连接本机 Owner 通道附着接入
    /// （经 Milestone 3 对端桌面程序核验通过后授予 `AccessScope::LocalOwner`；未通过核验的本机通道连接只获 `LocalAdmin`）。
    AttachedOwnerPipe,
}

#[cfg(feature = "test-support")]
impl DesktopConnectionBacking {
    /// 桌面工作台在进程内承载或经桌面程序核验附着本机宿主时，目标授予 [`AccessScope::LocalOwner`] 权限范围。
    #[must_use]
    pub const fn granted_scope(self) -> AccessScope {
        match self {
            Self::InProcessHost | Self::AttachedOwnerPipe => AccessScope::LocalOwner,
        }
    }
}

/// 返回 `auri --version` 标准输出行。
#[must_use]
pub fn format_cli_version() -> String {
    format!("{CLI_NAME} {}", product_version())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    use auriga_control_plane::app::{AppConfig, ControlPlaneApp};
    use auriga_control_plane::domain::trust::{
        DeviceSignatureVerifier, LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind,
        RejectAllDeviceSignatures, TrustGate,
    };
    use auriga_control_plane::ingress::ConnectionRegistry;
    use auriga_control_plane::ports::control_store::ControlStore;
    use auriga_platform::process::ManagedProcessRegistry;
    use auriga_protocol::{ClientKind, ContractErrorCategory, DeviceAssertion, HelloFrame};
    use tokio_util::sync::CancellationToken;

    use crate::control_store::{ControlStoreConfig, SqliteControlStore};
    use crate::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
    use crate::snapshot_adapter::{HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter};

    use super::*;

    struct TempDbDir(PathBuf);

    impl TempDbDir {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "auriga-node-lib-unit-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
            Self(dir)
        }
    }

    impl Drop for TempDbDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct AcceptValidJws;

    impl DeviceSignatureVerifier for AcceptValidJws {
        fn verify(&self, _public_key: &[u8], assertion: &DeviceAssertion) -> bool {
            assertion.compact_jws == "valid-jws"
        }
    }

    fn owner() -> OsUserId {
        OsUserId::new("1000").unwrap_or_else(|| unreachable!())
    }

    fn assertion(device_id: &str) -> DeviceAssertion {
        DeviceAssertion {
            device_id: device_id.to_owned(),
            compact_jws: "valid-jws".to_owned(),
        }
    }

    fn test_app_and_registry(
        dir: &TempDbDir,
        trust: Arc<TrustGate>,
    ) -> (Arc<ControlPlaneApp>, Arc<ConnectionRegistry>) {
        let store: Arc<dyn ControlStore> = Arc::new(
            SqliteControlStore::open(dir.0.join("control.db"), ControlStoreConfig::default())
                .unwrap_or_else(|e| panic!("{e}")),
        );
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("node-host-unit"),
            trust,
            store,
            Arc::new(HostSnapshotRecoveryAdapter::unavailable()),
            Arc::new(HostSnapshotWriteAdapter::unavailable()),
            Arc::new(
                HostHarnessAdapter::new(
                    ManagedProcessRegistry::new(),
                    HarnessRegistryConfig::default(),
                )
                .expect("driver catalog"),
            ),
        ));
        (app, ConnectionRegistry::new())
    }

    #[test]
    fn cli_metadata_blob_headers_and_desktop_scope_preserve_boundaries() {
        assert_eq!(CLI_NAME, "auri");
        assert_eq!(DEFAULT_CONFIG_FILE, "auriga.toml");
        assert!(format_cli_version().starts_with("auri "));
        assert!(
            BLOB_RESPONSE_SECURITY_HEADERS
                .iter()
                .any(|&(k, v)| k == "X-Content-Type-Options" && v == "nosniff")
        );

        assert_eq!(
            DesktopConnectionBacking::InProcessHost.granted_scope(),
            AccessScope::LocalOwner
        );
        assert_eq!(
            DesktopConnectionBacking::AttachedOwnerPipe.granted_scope(),
            AccessScope::LocalOwner
        );
    }

    #[tokio::test]
    async fn assembled_gateway_admits_remote_peers_only_through_trust_gate_registry() {
        let tmp = TempDbDir::new("admit");
        let trust = Arc::new(TrustGate::new(7, owner(), Box::new(AcceptValidJws)));
        let (app, registry) = test_app_and_registry(&tmp, Arc::clone(&trust));
        let backend = HostRemoteBackend::new(
            Arc::clone(&trust),
            app,
            registry,
            tmp.0.clone(),
            CancellationToken::new(),
        );
        let remote_gw = RemoteGateway::new(backend);
        assert_eq!(remote_gw.mode(), RemoteGatewayMode::LocalOnlyDisabled);

        let external = HelloFrame::current(ClientKind::RemoteSessionClient);
        // 未配对时即使自报为远程协同客户端也拒绝。
        assert_eq!(
            remote_gw
                .admit(&external, &assertion("relay"), "")
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );

        let Ok(local) = trust.admit_local(
            &HelloFrame::current(ClientKind::LocalAdminCli),
            &LocalPeerEvidence::OsPeerCredential(owner()),
        ) else {
            unreachable!("所有者本机 CLI 必须获准");
        };
        assert_eq!(local.access_scope(), AccessScope::LocalAdmin);
        assert!(local.read_token().is_none());
        let Some(admin_token) = local.admin_token() else {
            unreachable!("本机 CLI 连接必须持有管理令牌");
        };
        assert_eq!(
            trust.approve_pairing(
                admin_token,
                PairedDevice {
                    device_id: "relay".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 9,
                    },
                    public_key: vec![1],
                },
            ),
            Ok(())
        );

        // 已登记为推送中继的设备自报远程协同客户端，不能获得会话读权限。
        assert_eq!(
            remote_gw
                .admit(&external, &assertion("relay"), "")
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        let Ok(admitted) = remote_gw
            .admit(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &assertion("relay"),
                "",
            )
            .await
        else {
            unreachable!("已登记推送中继必须获准");
        };
        assert_eq!(admitted.granted_scope(), Some(AccessScope::RemoteNotifier));
        assert_eq!(admitted.role(), RemotePeerRole::Notifier);
    }

    #[tokio::test]
    async fn fail_closed_verifier_rejects_paired_devices() {
        let tmp = TempDbDir::new("reject");
        let trust = Arc::new(TrustGate::new(
            7,
            owner(),
            Box::new(RejectAllDeviceSignatures),
        ));
        let Ok(local) = trust.admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        ) else {
            unreachable!("进程内桌面通道必须获准");
        };
        let Some(admin_token) = local.admin_token() else {
            unreachable!("本机桌面连接必须持有管理令牌");
        };
        assert_eq!(
            trust.approve_pairing(
                admin_token,
                PairedDevice {
                    device_id: "phone".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1],
                },
            ),
            Ok(())
        );
        let (app, registry) = test_app_and_registry(&tmp, Arc::clone(&trust));
        let backend = HostRemoteBackend::new(
            trust,
            app,
            registry,
            tmp.0.clone(),
            CancellationToken::new(),
        );
        let remote_gw = RemoteGateway::new(backend);
        assert_eq!(
            remote_gw
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                    "",
                )
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
}
