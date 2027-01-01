#![forbid(unsafe_code)]

//! Auriga 内置官方 Pi 插件（`builtin.pi`）。
//!
//! 边界纪律：
//! - 仅允许依赖 `auriga-plugin-spi` 与 `auriga-platform`，与第三方插件保持 100% SPI 同构；
//! - 运行时拓扑声明为 `NodeManagedSharedHost`（托管本 crate 私有 `host/auriga-pi-host.mjs`
//!   共享单进程 Pi SDK 宿主，并纳入节点 Job Object 兜底清理）；
//! - 尊重 Pi 原生无工具门禁与无沙箱行为，绝不伪造安全能力声明；
//! - 列会话必须按规范化 `cwd` 严格过滤以根治目录编码碰撞（如 `app-one` 与 `app/one`）；
//! - 纯只读历史回看严禁调用 `SessionManager.open()` 改写源文件。

mod direct;
mod transport;

use std::collections::BTreeMap;

use auriga_platform::fs_guard::normalize_for_compare;
use auriga_plugin_spi::{
    ActionDescriptor, ActionRisk, ApprovalMediation, CapabilitySupport, ConfigApplyScope,
    ConfigFieldDescriptor, CoreCapabilities, DriverCapabilities, DriverId, ExtensionValue,
    HarnessPlugin, IsolationLevel, NativeSessionSummary, OpenExtensions, PLUGIN_SPI_VERSION,
    PluginError, PluginManifest, PluginRuntimeTopology, PluginTrustTier, SecurityPosture,
    StandardSlots, WorkspaceSecurityContext, WorkspaceTrustLevel,
};

/// 内置 Pi 插件驱动标识常量。
pub const PI_DRIVER_ID: &str = "builtin.pi";

/// 本 crate 私有 Node.js 共享宿主脚本相对路径。
pub const PI_HOST_SCRIPT_REL_PATH: &str = "host/auriga-pi-host.mjs";

/// 每个节点只注册一个 Pi 插件。
#[derive(Debug)]
pub struct PiPlugin {
    manifest: PluginManifest,
    runtime: transport::Runtime,
}

impl Default for PiPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl PiPlugin {
    /// 构造内置官方 Pi 插件实例。
    pub fn new() -> Self {
        Self {
            runtime: transport::Runtime::default(),
            manifest: PluginManifest {
                driver_id: DriverId::parse(PI_DRIVER_ID).expect("内置 pi 标识合法"),
                display_name: "Pi Coding Agent".to_string(),
                plugin_version: env!("CARGO_PKG_VERSION").to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
                trust_tier: PluginTrustTier::Builtin,
            },
        }
    }

    /// 按授权工作区规范化 `cwd` 过滤原生会话列表，根治 Pi 目录编码碰撞跨工作区串单（R3）。
    pub fn filter_sessions_by_cwd(
        candidates: Vec<NativeSessionSummary>,
        allowed_roots: &[String],
    ) -> Vec<NativeSessionSummary> {
        candidates
            .into_iter()
            .filter(|item| {
                allowed_roots
                    .iter()
                    .filter_map(|root| normalize_for_compare(root))
                    .any(|root| Some(root) == normalize_for_compare(&item.normalized_cwd))
            })
            .collect()
    }
}

impl HarnessPlugin for PiPlugin {
    fn direct(&self) -> Option<&dyn auriga_plugin_spi::direct::DirectDriver> {
        Some(self)
    }

    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    fn probe(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<DriverCapabilities, PluginError> {
        let mut features = BTreeMap::new();
        features.insert("pi.session_tree".to_string(), ExtensionValue::Bool(true));
        features.insert(
            "pi.dual_queue_modes".to_string(),
            ExtensionValue::Bool(true),
        );
        // 审查 #5：可信工作区允许透传用户自装扩展的 ExtensionUI 弹窗；不信任工作区强制禁用项目扩展
        let extension_ui_enabled = workspace.trust_level == WorkspaceTrustLevel::Trusted;

        Ok(DriverCapabilities {
            driver_id: self.manifest.driver_id.clone(),
            display_name: self.manifest.display_name.clone(),
            runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
            core: CoreCapabilities {
                resume: CapabilitySupport::Supported,
                fork: CapabilitySupport::Unsupported,
                steer: CapabilitySupport::Supported,
                follow_up: CapabilitySupport::Unsupported,
                interrupt: CapabilitySupport::Supported,
                native_history_watch: CapabilitySupport::Supported,
                concurrent_multi_writer: CapabilitySupport::Unsupported,
                security_posture: SecurityPosture {
                    isolation_level: IsolationLevel::Unisolated,
                    approval_mediation: ApprovalMediation::Unsupported,
                    security_notes: vec![
                        "Pi 原生无 OS 沙箱且无内置工具审批门禁，工具将以当前 Windows 账户权限直接执行；仅在用户自装扩展触发交互框时透传 ExtensionUI"
                            .to_string(),
                    ],
                },
            },
            standard_slots: StandardSlots {
                skills: true,
                attachments: true,
                models: true,
                native_approvals: false,
                extension_ui: extension_ui_enabled,
                native_sessions: true,
            },
            open_extensions: OpenExtensions {
                config_schema: vec![
                    ConfigFieldDescriptor {
                        key: "model".to_string(),
                        clearable: false,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "thinkingLevel".to_string(),
                        clearable: true,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "steeringMode".to_string(),
                        clearable: true,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "followUpMode".to_string(),
                        clearable: true,
                        scope: ConfigApplyScope::NextTurn,
                    },
                    ConfigFieldDescriptor {
                        key: "autoCompaction".to_string(),
                        clearable: true,
                        scope: ConfigApplyScope::NextTurn,
                    },
                ],
                actions: vec![
                    ActionDescriptor::Structured {
                        action_id: "compact".to_string(),
                        title: "压缩 Pi 会话上下文".to_string(),
                        input_schema: None,
                        risk: ActionRisk::Mutating,
                    },
                    ActionDescriptor::Structured {
                        action_id: "get_tree".to_string(),
                        title: "查看 Pi 会话树".to_string(),
                        input_schema: None,
                        risk: ActionRisk::ReadOnly,
                    },
                ],
                features,
            },
        })
    }

    fn list_native_sessions(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        Ok(Self::filter_sessions_by_cwd(
            self.native_sessions(workspace)?,
            &workspace.allowed_cwd_roots,
        ))
    }

    fn translate_skill_intent(&self, skill_name: &str) -> String {
        format!("/skill:{skill_name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_plugin_declares_honest_unisolated_posture_and_filters_cwd_collisions() {
        let plugin = PiPlugin::new();
        assert_eq!(plugin.manifest().driver_id.as_str(), "builtin.pi");
        assert_eq!(
            plugin.manifest().runtime_topology,
            PluginRuntimeTopology::NodeManagedSharedHost
        );
        assert_eq!(
            plugin.translate_skill_intent("architect"),
            "/skill:architect"
        );

        let ws = WorkspaceSecurityContext {
            workspace_id: "ws-1".to_string(),
            canonical_cli_root: r"D:\Project\app\one".to_string(),
            allowed_cwd_roots: vec![r"D:\Project\app\one".to_string()],
            trust_level: WorkspaceTrustLevel::Trusted,
            worktree_id: None,
        };
        let caps = plugin.probe(&ws).expect("探测能力成功");
        assert_eq!(
            caps.core.security_posture.isolation_level,
            IsolationLevel::Unisolated
        );
        assert_eq!(
            caps.core.security_posture.approval_mediation,
            ApprovalMediation::Unsupported
        );
        assert!(!caps.core.security_posture.security_notes.is_empty());
        let compaction = caps
            .open_extensions
            .config_schema
            .iter()
            .find(|field| field.key == "autoCompaction")
            .unwrap();
        assert!(compaction.clearable);
        assert_eq!(compaction.scope, ConfigApplyScope::NextTurn);

        let filtered = PiPlugin::filter_sessions_by_cwd(
            vec![
                NativeSessionSummary {
                    native_ref: "pi-1".to_string(),
                    normalized_cwd: r"D:\Project\app\.\one".to_string(),
                    title: "正确工作区".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-2".to_string(),
                    normalized_cwd: r"D:\Project\app-one".to_string(),
                    title: "目录编码碰撞会话".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-escape".to_string(),
                    normalized_cwd: r"D:\Project\app\one\..\app-one".to_string(),
                    title: "父目录穿越会话".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-utf8-verbatim".to_string(),
                    normalized_cwd: r"\\?\中文".to_string(),
                    title: "R2-F1 非 ASCII 畸形路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-emoji-verbatim".to_string(),
                    normalized_cwd: r"\\?\a🔥".to_string(),
                    title: "R2-F1 Emoji 畸形路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-volume-device".to_string(),
                    normalized_cwd: r"\\?\D:".to_string(),
                    title: "R2-F2 原始卷设备路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-cjk-space".to_string(),
                    normalized_cwd: "D:\\Project\\app\\one\u{3000}".to_string(),
                    title: "R3-F1 全角空格同级目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-nbsp".to_string(),
                    normalized_cwd: "D:\\Project\\app\\one\u{00A0}".to_string(),
                    title: "R3-F1 NBSP 同级目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-verbatim-space".to_string(),
                    normalized_cwd: "\\\\?\\D:\\Project\\app\\one ".to_string(),
                    title: "R3-F1 verbatim 尾空格目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "pi-newline".to_string(),
                    normalized_cwd: "\nD:\\Project\\app\\one\n".to_string(),
                    title: "R3-F1 换行包裹路径".to_string(),
                },
            ],
            &ws.allowed_cwd_roots,
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].native_ref, "pi-1");
    }
}
