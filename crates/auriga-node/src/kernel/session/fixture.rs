use auriga_harness::{GuardedPlugin, PluginHost};
use auriga_plugin_spi::{
    ApprovalMediation,
    CapabilitySupport::Unsupported,
    CoreCapabilities, DriverCapabilities, DriverId, HarnessPlugin, IsolationLevel,
    NativeSessionSummary, OpenSessionSpec, PLUGIN_SPI_VERSION, PluginError, PluginManifest,
    PluginRuntimeTopology, PluginTrustTier, SecurityPosture, TurnInput, WorkspaceSecurityContext,
    WorkspaceTrustLevel,
    direct::{Catalog, DirectDriver, DriverEvent, Finish, HistoryEntry, Reply, Sink},
};

struct Echo(PluginManifest);

const ID: &str = "plugin.test.echo";

pub(crate) fn host() -> PluginHost {
    let mut host = PluginHost::new();
    host.register(Box::new(Echo(PluginManifest {
        driver_id: DriverId::parse(ID).unwrap(),
        display_name: "Echo".into(),
        plugin_version: "0.1.0".into(),
        spi_version: PLUGIN_SPI_VERSION.into(),
        runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
        trust_tier: PluginTrustTier::UserTrusted,
    })))
    .unwrap();
    host
}

pub(crate) fn driver() -> GuardedPlugin {
    let mut driver = host().get(&DriverId::parse(ID).unwrap()).unwrap().clone();
    let root = env!("CARGO_MANIFEST_DIR");
    driver
        .probe(&WorkspaceSecurityContext {
            workspace_id: "test".into(),
            canonical_cli_root: root.into(),
            allowed_cwd_roots: vec![root.into()],
            trust_level: WorkspaceTrustLevel::Untrusted,
            worktree_id: None,
        })
        .unwrap();
    driver
}

impl HarnessPlugin for Echo {
    fn manifest(&self) -> &PluginManifest {
        &self.0
    }

    fn direct(&self) -> Option<&dyn DirectDriver> {
        Some(self)
    }

    fn probe(&self, _: &WorkspaceSecurityContext) -> Result<DriverCapabilities, PluginError> {
        Ok(DriverCapabilities {
            driver_id: self.0.driver_id.clone(),
            display_name: self.0.display_name.clone(),
            runtime_topology: self.0.runtime_topology,
            core: CoreCapabilities {
                resume: Unsupported,
                fork: Unsupported,
                steer: Unsupported,
                follow_up: Unsupported,
                interrupt: Unsupported,
                native_history_watch: Unsupported,
                concurrent_multi_writer: Unsupported,
                security_posture: SecurityPosture {
                    isolation_level: IsolationLevel::Unisolated,
                    approval_mediation: ApprovalMediation::Unsupported,
                    security_notes: vec!["内存测试驱动，无沙箱。".into()],
                },
            },
            standard_slots: Default::default(),
            open_extensions: Default::default(),
        })
    }

    fn list_native_sessions(
        &self,
        _: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        Ok(Vec::new())
    }

    fn translate_skill_intent(&self, name: &str) -> String {
        name.into()
    }
}

fn interaction() -> DriverEvent {
    DriverEvent::Interaction {
        request_id: "request".into(),
        kind: "tool_call".into(),
        title: "secret-interaction-text".into(),
        options: vec!["approve".into(), "deny".into()],
        detail_json: "{}".into(),
        expires_at: Some(0),
    }
}

pub(crate) static RELEASED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl DirectDriver for Echo {
    fn unobserve(&self, id: &str) -> Result<(), PluginError> {
        RELEASED.lock().unwrap().push(id.into());
        Ok(())
    }

    fn catalog(&self, _: &WorkspaceSecurityContext) -> Result<Catalog, PluginError> {
        Ok(Catalog::default())
    }

    fn history(&self, _: &OpenSessionSpec) -> Result<Vec<HistoryEntry>, PluginError> {
        Ok(Vec::new())
    }

    fn start(
        &self,
        _: &str,
        _: OpenSessionSpec,
        input: TurnInput,
        sink: Sink,
    ) -> Result<(), PluginError> {
        if input.text == "wait" {
            sink(interaction());
        } else {
            sink(DriverEvent::Finished(Finish::Completed));
        }
        Ok(())
    }

    fn steer(&self, _: &str, _: &str) -> Result<(), PluginError> {
        Err(PluginError::Unsupported("steer".into()))
    }

    fn interrupt(&self, _: &str) -> Result<(), PluginError> {
        Err(PluginError::Unsupported("interrupt".into()))
    }

    fn respond(&self, _: &str, _: &str, reply: Reply) -> Result<(), PluginError> {
        assert!(matches!(reply, Reply::Deny));
        Ok(())
    }

    fn close(&self, _: &str) -> Result<(), PluginError> {
        Ok(())
    }
}
