#![forbid(unsafe_code)]

//! 插件同构性契约测试：验证内置 `codex`、`pi` 插件（按 Cargo features 自适应）与外部第三方 `plugin.*` 插件
//! 通过统一 `PluginHost` 与 `GuardedPlugin` 呈现完全一致的 SPI 行为、安全姿态检验与边界守卫。

use auriga_harness::{PluginHost, PluginLifecycleState};
use auriga_node::bootstrap::plugins::register_builtin_plugins;
use auriga_plugin_spi::{
    ApprovalMediation, CapabilitySupport, CoreCapabilities, DriverCapabilities, DriverId,
    HarnessPlugin, IsolationLevel, NativeSessionSummary, OpenExtensions, PLUGIN_SPI_VERSION,
    PluginError, PluginManifest, PluginRuntimeTopology, PluginTrustTier, SecurityPosture,
    StandardSlots, WorkspaceSecurityContext, WorkspaceTrustLevel,
};

#[cfg(any(feature = "builtin-codex", feature = "builtin-pi"))]
use std::collections::BTreeMap;

#[cfg(any(feature = "builtin-codex", feature = "builtin-pi"))]
use auriga_harness::GuardedPlugin;

#[cfg(any(feature = "builtin-codex", feature = "builtin-pi"))]
use auriga_plugin_spi::ConfigFieldPatch;

struct FakeExternalPlugin {
    manifest: PluginManifest,
}

impl FakeExternalPlugin {
    fn new() -> Self {
        Self {
            manifest: PluginManifest {
                driver_id: DriverId::parse("plugin.acme.external").expect("合法外部插件标识"),
                display_name: "Acme External Agent".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
                trust_tier: PluginTrustTier::UserTrusted,
            },
        }
    }
}

impl HarnessPlugin for FakeExternalPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    fn probe(
        &self,
        _workspace: &WorkspaceSecurityContext,
    ) -> Result<DriverCapabilities, PluginError> {
        Ok(DriverCapabilities {
            driver_id: self.manifest.driver_id.clone(),
            display_name: self.manifest.display_name.clone(),
            runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
            core: CoreCapabilities {
                resume: CapabilitySupport::Supported,
                fork: CapabilitySupport::Unsupported,
                steer: CapabilitySupport::Supported,
                follow_up: CapabilitySupport::Supported,
                interrupt: CapabilitySupport::Supported,
                native_history_watch: CapabilitySupport::Unsupported,
                concurrent_multi_writer: CapabilitySupport::Unsupported,
                security_posture: SecurityPosture {
                    isolation_level: IsolationLevel::ProcessPolicyGate,
                    approval_mediation: ApprovalMediation::NativeCallback,
                    security_notes: vec!["外部插件策略门禁".to_string()],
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
            open_extensions: OpenExtensions::default(),
        })
    }

    fn list_native_sessions(
        &self,
        _workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        Ok(vec![
            NativeSessionSummary {
                native_ref: "ext-ok".to_string(),
                normalized_cwd: r"D:\Project\app\.\one".to_string(),
                title: "合规外部会话".to_string(),
            },
            NativeSessionSummary {
                native_ref: "ext-escape".to_string(),
                normalized_cwd: r"D:\Project\app-one".to_string(),
                title: "碰撞目录越界会话".to_string(),
            },
            NativeSessionSummary {
                native_ref: "ext-traversal".to_string(),
                normalized_cwd: r"D:\Project\app\one\..\..\..\Windows\System32".to_string(),
                title: "父目录穿越越界会话".to_string(),
            },
        ])
    }

    fn translate_skill_intent(&self, skill_name: &str) -> String {
        format!("@{skill_name}")
    }
}

#[test]
fn builtin_and_external_plugins_share_identical_spi_host_and_guards() {
    let mut host = PluginHost::new();
    register_builtin_plugins(&mut host).expect("注册内置插件成功");
    host.register(Box::new(FakeExternalPlugin::new()))
        .expect("注册外部插件成功");

    let expected_builtins =
        usize::from(cfg!(feature = "builtin-codex")) + usize::from(cfg!(feature = "builtin-pi"));
    assert_eq!(host.len(), expected_builtins + 1);

    let ws = WorkspaceSecurityContext {
        workspace_id: "ws-1".to_string(),
        canonical_cli_root: r"D:\Project\app\one".to_string(),
        allowed_cwd_roots: vec![r"D:\Project\app\one".to_string()],
        trust_level: WorkspaceTrustLevel::Trusted,
        worktree_id: None,
    };

    #[cfg(feature = "builtin-codex")]
    {
        let codex_id = DriverId::parse("builtin.codex").expect("合法标识");
        let codex_caps = host
            .get_mut(&codex_id)
            .expect("codex 已注册")
            .probe(&ws)
            .expect("codex 探活通过");
        assert_eq!(
            *host.get(&codex_id).expect("存在").state(),
            PluginLifecycleState::Ready
        );
        let mut codex_patch = BTreeMap::new();
        codex_patch.insert("sandboxPolicy".to_string(), ConfigFieldPatch::Clear);
        assert!(matches!(
            GuardedPlugin::validate_config_patch(&codex_caps, &codex_patch),
            Err(PluginError::DisallowedClearPatch { .. })
        ));
        assert_eq!(
            host.get(&codex_id)
                .expect("存在")
                .translate_skill_intent("plan"),
            "$plan"
        );
    }

    #[cfg(feature = "builtin-pi")]
    {
        let pi_id = DriverId::parse("builtin.pi").expect("合法标识");
        let pi_caps = host
            .get_mut(&pi_id)
            .expect("pi 已注册")
            .probe(&ws)
            .expect("pi 探活通过");
        assert_eq!(
            *host.get(&pi_id).expect("存在").state(),
            PluginLifecycleState::Ready
        );
        let mut pi_patch = BTreeMap::new();
        pi_patch.insert("thinkingLevel".to_string(), ConfigFieldPatch::Clear);
        assert_eq!(
            GuardedPlugin::validate_config_patch(&pi_caps, &pi_patch),
            Ok(())
        );
        assert_eq!(
            pi_caps.core.security_posture.isolation_level,
            IsolationLevel::Unisolated
        );
        // 审查 #5 回归：Pi 可在可信工作区同时诚实声明无工具审批并启用扩展交互 UI 弹窗
        assert!(!pi_caps.standard_slots.native_approvals);
        assert!(pi_caps.standard_slots.extension_ui);
        assert_eq!(
            host.get(&pi_id)
                .expect("存在")
                .translate_skill_intent("plan"),
            "/skill:plan"
        );
    }

    // 外部插件在任何内置 feature 组合下均走完全相同的探活、cwd 防穿越与技能意图翻译管线
    let ext_id = DriverId::parse("plugin.acme.external").expect("合法标识");
    let ext_caps = host
        .get_mut(&ext_id)
        .expect("external 已注册")
        .probe(&ws)
        .expect("external 探活通过");
    assert_eq!(
        *host.get(&ext_id).expect("存在").state(),
        PluginLifecycleState::Ready
    );
    assert_eq!(
        ext_caps.core.security_posture.isolation_level,
        IsolationLevel::ProcessPolicyGate
    );
    let ext_sessions = host
        .get(&ext_id)
        .expect("存在")
        .list_native_sessions(&ws)
        .expect("列会话通过");
    assert_eq!(ext_sessions.len(), 1);
    assert_eq!(ext_sessions[0].native_ref, "ext-ok");
    assert_eq!(
        host.get(&ext_id)
            .expect("存在")
            .translate_skill_intent("plan"),
        "@plan"
    );
}
