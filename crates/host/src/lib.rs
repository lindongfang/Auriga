//! Auriga 跨平台原生宿主、本机守护附着与免配证书远程网关装配边界。
//!
//! 统一承载三平台单一节点运行时的宿主形态、桌面端连接接入（优先收敛为独立守护进程 + 本机通道始终附着，见 ADR-0017）、
//! 强制 `Origin` 核验的 `auriga-blob` 旁路响应契约以及窄后端远程网关装配：
//! - **无头守护模式（[`HostRunMode::HeadlessDaemon`]，首选本地宿主形态）**：`auri daemon` 纯命令行宿主，获取目录独占锁并暴露本机 Owner 通道；桌面界面升级、刷新或退出均不中断后台运行中任务；
//! - **本机通道附着模式（[`DesktopConnectionBacking::AttachedOwnerPipe`]，首选桌面接入形态）**：桌面端检测或自动拉起后台守护进程后，经有界退避窗口接入本机 Owner 通道，`auriga-blob` 走旁路分流避免控制管道队头阻塞；
//! - **桌面托盘进程内候选回退形态（[`HostRunMode::DesktopTray`] / [`DesktopConnectionBacking::InProcessHost`]）**：按 S1 三平台桌面拓扑验证结论暂缓移除，保留作为备选双工接入路径（待 Milestone 3 全量落地并完成复验后再评估去留）；
//! - **免配证书纯协议远程网关（[`RemoteGateway`]）**：注入绑定控制面 [`TrustGate`] 的 [`HostRemoteBackend`]，
//!   远程权限范围以信任账本配对登记为准，会话句柄为控制面 [`ConnectionGrant`]。

use std::sync::Arc;

pub mod backup;
pub mod blob_adapter;
pub mod blob_ingress;
pub mod control_store;
#[cfg(feature = "desktop-shell")]
pub mod desktop;
pub mod device_cli;
pub mod harness_adapter;
pub mod keyvault_adapter;
pub mod logging;
pub mod login_env;
pub mod runtime;
pub mod snapshot_adapter;

pub use blob_adapter::HostBlobLeaseAdapter;
pub use runtime::{
    HeadlessHost, HeadlessHostConfig, HostStartError, LocalAdminRpcError, execute_local_admin_rpc,
    execute_local_admin_rpc_detailed,
};
pub use snapshot_adapter::{
    HostSnapshotReadAdapter, HostSnapshotRecoveryAdapter, HostSnapshotWriteAdapter,
};

use auriga_contract::{
    AccessScope, ContractErrorCategory, DeviceAssertion, HelloFrame, product_version,
};
use auriga_control_plane::domain::trust::{ConnectionGrant, TrustGate};
pub use auriga_remote_gateway::{
    AdmittedRemotePeer, RemoteBackend, RemoteGateway, RemoteGatewayMode, RemotePeerRole,
    TlsProvisioningMode,
};

/// CLI 命令名称常量。
pub const CLI_NAME: &str = "auri";

/// 默认节点配置文件名。
pub const DEFAULT_CONFIG_FILE: &str = "auriga.toml";

/// 本机 Owner 通道派生域标签前缀（Windows Named Pipe / macOS & Linux 短路径 UDS）。
pub const LOCAL_IPC_NAMESPACE: &str = "auriga/local-ipc/v3";

/// 桌面端 `auriga-blob` 自定义协议响应强制附带的安全响应头集合（配合主窗口 `Origin` 精确核验）。
pub const BLOB_RESPONSE_SECURITY_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Cross-Origin-Resource-Policy", "same-site"),
];

/// 持有数据目录独占锁的原生宿主运行形态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRunMode {
    /// Tauri v2 桌面托盘常驻 + 按需生灭 `WebView` 窗口形态。
    DesktopTray,
    /// `auri daemon start` 纯命令行无头运行形态。
    HeadlessDaemon,
}

/// 桌面工作台启动时接入统一共享通信入口的底层承载方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DesktopConnectionBacking {
    /// 本进程非阻塞抢锁成功，通过进程内双工通道直接接入本进程控制面（授予 `AccessScope::LocalOwner`）。
    InProcessHost,
    /// 内核文件锁已被当前用户后台宿主持有，经有界退避窗口连接本机 Owner 通道附着接入
    /// （经 Milestone 3 对端桌面程序核验通过后授予 `AccessScope::LocalOwner`；未通过核验的本机通道连接只获 `LocalAdmin`）。
    AttachedOwnerPipe,
}

impl DesktopConnectionBacking {
    /// 桌面工作台在进程内承载或经桌面程序核验附着本机宿主时，目标授予 [`AccessScope::LocalOwner`] 权限范围。
    #[must_use]
    pub const fn granted_scope(self) -> AccessScope {
        match self {
            Self::InProcessHost | Self::AttachedOwnerPipe => AccessScope::LocalOwner,
        }
    }
}

/// 宿主向 `remote-gateway` 注入的窄后端适配器：把远程准入委托给控制面唯一信任闸门。
///
/// 适配器本身不做任何权限判断，远程角色与权限范围完全取自 [`TrustGate`] 的配对登记。
#[derive(Clone, Debug)]
pub struct HostRemoteBackend {
    trust: Arc<TrustGate>,
}

impl HostRemoteBackend {
    /// 以控制面信任闸门构造远程后端适配器。
    #[must_use]
    pub const fn new(trust: Arc<TrustGate>) -> Self {
        Self { trust }
    }
}

impl RemoteBackend for HostRemoteBackend {
    type Session = ConnectionGrant;

    fn authenticate(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
    ) -> Result<AdmittedRemotePeer<ConnectionGrant>, ContractErrorCategory> {
        let grant = self.trust.admit_remote(hello, assertion)?;
        let role = grant
            .remote_role()
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        AdmittedRemotePeer::try_new(role, grant)
    }
}

/// 装配远程协议网关（初始处于纯本机关闭状态，不绑定外部端口）。
#[must_use]
pub const fn assemble_remote_gateway(trust: Arc<TrustGate>) -> RemoteGateway<HostRemoteBackend> {
    RemoteGateway::new(HostRemoteBackend::new(trust))
}

/// 返回 `auri --version` 标准输出行。
#[must_use]
pub fn format_cli_version() -> String {
    format!("{CLI_NAME} {}", product_version())
}

#[cfg(test)]
mod tests {
    use auriga_contract::ClientKind;
    use auriga_control_plane::domain::trust::{
        DeviceSignatureVerifier, LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind,
        RejectAllDeviceSignatures,
    };

    use super::*;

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

    #[test]
    fn assembled_gateway_admits_remote_peers_only_through_trust_gate_registry() {
        let trust = Arc::new(TrustGate::new(7, owner(), Box::new(AcceptValidJws)));
        let remote_gw = assemble_remote_gateway(Arc::clone(&trust));
        assert_eq!(remote_gw.mode(), RemoteGatewayMode::LocalOnlyDisabled);

        let external = HelloFrame::current(ClientKind::RemoteSessionClient);
        // 未配对时即使自报为远程协同客户端也拒绝。
        assert_eq!(
            remote_gw.admit(&external, &assertion("relay")).err(),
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
            remote_gw.admit(&external, &assertion("relay")).err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        let Ok(admitted) = remote_gw.admit(
            &HelloFrame::current(ClientKind::RemoteNotifierRelay),
            &assertion("relay"),
        ) else {
            unreachable!("已登记推送中继必须获准");
        };
        assert_eq!(admitted.granted_scope(), Some(AccessScope::RemoteNotifier));
        let grant = admitted.into_session();
        assert!(grant.read_token().is_none());
        assert!(trust.is_grant_current(&grant));
    }

    #[test]
    fn fail_closed_verifier_rejects_paired_devices() {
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
        let remote_gw = assemble_remote_gateway(trust);
        assert_eq!(
            remote_gw
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                )
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
}
