#![forbid(unsafe_code)]

//! Auriga 内置官方 Codex CLI 插件（`builtin.codex`）。
//!
//! 边界纪律：
//! - 仅允许依赖 `auriga-plugin-spi` 与 `auriga-platform`，与第三方插件保持 100% SPI 同构；
//! - 运行时拓扑固定声明为 `ExternalSharedDaemon`（直连本机唯一官方共享 `codex app-server daemon`，
//!   绝不纳入节点 `KILL_ON_JOB_CLOSE` Job Object）；
//! - 通过 `auriga-platform::ipc` 守住 Windows AF_UNIX 108 字节 `SUN_LEN` 路径上限。

use std::collections::BTreeMap;

use auriga_platform::ipc::{IpcPathError, validate_af_unix_socket_path};
use auriga_plugin_spi::{
    ActionDescriptor, ActionRisk, ApprovalMediation, CapabilitySupport, ConfigApplyScope,
    ConfigFieldDescriptor, CoreCapabilities, DriverCapabilities, DriverId, ExtensionValue,
    HarnessPlugin, IsolationLevel, NativeSessionSummary, OpenExtensions, PLUGIN_SPI_VERSION,
    PluginError, PluginManifest, PluginRuntimeTopology, PluginTrustTier, SecurityPosture,
    StandardSlots, WorkspaceSecurityContext,
};

/// 内置 Codex 插件驱动标识常量。
pub const CODEX_DRIVER_ID: &str = "builtin.codex";

/// 内置官方 Codex 插件骨架实现。
#[derive(Debug)]
pub struct CodexPlugin {
    manifest: PluginManifest,
}

impl Default for CodexPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexPlugin {
    /// 构造内置官方 Codex 插件实例。
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                driver_id: DriverId::parse(CODEX_DRIVER_ID).expect("内置 codex 标识合法"),
                display_name: "Codex CLI".to_string(),
                plugin_version: env!("CARGO_PKG_VERSION").to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::ExternalSharedDaemon,
                trust_tier: PluginTrustTier::Builtin,
            },
        }
    }

    /// 校验官方共享 `codex app-server daemon` 控制套接字路径是否符合 Windows AF_UNIX 上限。
    pub fn validate_daemon_socket_path(socket_path: &str) -> Result<(), IpcPathError> {
        validate_af_unix_socket_path(socket_path)
    }
}

impl HarnessPlugin for CodexPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    fn probe(
        &self,
        _workspace: &WorkspaceSecurityContext,
    ) -> Result<DriverCapabilities, PluginError> {
        let mut features = BTreeMap::new();
        features.insert("codex.plan_stream".to_string(), ExtensionValue::Bool(true));
        features.insert(
            "codex.guardian_review".to_string(),
            ExtensionValue::Bool(true),
        );

        Ok(DriverCapabilities {
            driver_id: self.manifest.driver_id.clone(),
            display_name: self.manifest.display_name.clone(),
            runtime_topology: PluginRuntimeTopology::ExternalSharedDaemon,
            core: CoreCapabilities {
                resume: CapabilitySupport::Supported,
                fork: CapabilitySupport::Supported,
                steer: CapabilitySupport::Supported,
                follow_up: CapabilitySupport::Supported,
                interrupt: CapabilitySupport::Supported,
                native_history_watch: CapabilitySupport::Supported,
                concurrent_multi_writer: CapabilitySupport::Supported,
                security_posture: SecurityPosture {
                    isolation_level: IsolationLevel::OsEnforcedSandbox,
                    approval_mediation: ApprovalMediation::NativeCallback,
                    security_notes: vec![
                        "复用 Codex 原生 Windows Sandbox 与服务端审批回调（运行期以 windowsSandbox/readiness 实测为准）"
                            .to_string(),
                    ],
                },
            },
            standard_slots: StandardSlots {
                skills: true,
                attachments: true,
                models: true,
                native_approvals: true,
                extension_ui: false,
                native_sessions: true,
            },
            open_extensions: OpenExtensions {
                config_schema: vec![
                    ConfigFieldDescriptor {
                        key: "sandbox".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::SessionCreate,
                    },
                    ConfigFieldDescriptor {
                        key: "sandboxPolicy".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "effort".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "summary".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "serviceTier".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::NextTurn,
                    },
                ],
                actions: vec![
                    ActionDescriptor::Structured {
                        action_id: "review/start".to_string(),
                        title: "启动 Codex 代码评审".to_string(),
                        input_schema: Some(
                            r#"{"type":"object","properties":{"target":{"type":"string"}}}"#
                                .to_string(),
                        ),
                        risk: ActionRisk::ReadOnly,
                    },
                    ActionDescriptor::Structured {
                        action_id: "thread/compact/start".to_string(),
                        title: "压缩会话上下文".to_string(),
                        input_schema: None,
                        risk: ActionRisk::Mutating,
                    },
                ],
                features,
            },
        })
    }

    fn list_native_sessions(
        &self,
        _workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        // 阶段 1 垂直切片接入共享 daemon 的 `thread/list` 后返回真实原生会话列表。
        Ok(Vec::new())
    }

    fn translate_skill_intent(&self, skill_name: &str) -> String {
        format!("${skill_name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_plugin_spi::WorkspaceTrustLevel;

    #[test]
    fn codex_plugin_declares_external_shared_daemon_and_native_dialect() {
        let plugin = CodexPlugin::new();
        assert_eq!(plugin.manifest().driver_id.as_str(), "builtin.codex");
        assert_eq!(
            plugin.manifest().runtime_topology,
            PluginRuntimeTopology::ExternalSharedDaemon
        );
        assert_eq!(plugin.translate_skill_intent("architect"), "$architect");
        assert!(
            CodexPlugin::validate_daemon_socket_path(r"C:\Users\dev\.codex\control.sock").is_ok()
        );

        let ws = WorkspaceSecurityContext {
            workspace_id: "ws-1".to_string(),
            canonical_cli_root: r"D:\Project\Auriga".to_string(),
            allowed_cwd_roots: vec![r"D:\Project\Auriga".to_string()],
            trust_level: WorkspaceTrustLevel::Trusted,
            worktree_id: None,
        };
        let caps = plugin.probe(&ws).expect("探测能力成功");
        assert_eq!(
            caps.core.security_posture.isolation_level,
            IsolationLevel::OsEnforcedSandbox
        );
        assert!(
            caps.open_extensions
                .config_schema
                .iter()
                .all(|f| !f.clearable)
        );
    }
}
