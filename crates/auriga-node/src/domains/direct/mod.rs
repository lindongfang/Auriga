use auriga_harness::GuardedPlugin;
use auriga_plugin_spi::{
    ActionDescriptor, ConfigFieldDescriptor, ConfigFieldPatch, DriverCapabilities, OpenSessionSpec,
    PluginError, WorkspaceSecurityContext, WorkspaceTrustLevel,
};
use auriga_protocol::DriverId;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::kernel::session::{Session, SessionOwnerHook, SessionService, TurnFinishedNotice};

impl SessionOwnerHook for DirectChatDomain {
    fn owner_kind(&self) -> auriga_protocol::OwnerKind {
        auriga_protocol::OwnerKind::Direct
    }

    fn on_turn_finished(&self, notice: &TurnFinishedNotice, idle_driver: Option<&GuardedPlugin>) {
        if let Some(driver) = idle_driver {
            self.release_if_unviewed(&notice.session_id, driver);
        }
    }
}

pub struct DirectChatDomain {
    session: SessionService,
}

impl DirectChatDomain {
    pub(crate) fn release_if_unviewed(&self, id: &str, driver: &GuardedPlugin) {
        if !self.session.runtime().viewed(id)
            && let Ok(runtime) = driver.direct()
        {
            let _ = runtime.unobserve(id);
        }
    }

    pub fn probe(
        &self,
        id: &str,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<Driver, PluginError> {
        let key = DriverId::parse(id)
            .map_err(|_| PluginError::InvalidCapability("驱动标识无效".into()))?;
        let mut guarded = self
            .session
            .runtime()
            .get_plugin(&key)
            .cloned()
            .ok_or_else(|| PluginError::Unsupported("未登记驱动".into()))?;
        let caps = guarded.probe(workspace)?;
        guarded.direct()?;
        Ok(Driver { guarded, caps })
    }

    /// 基于内核会话服务构造直接对话域。
    pub fn new(session: SessionService) -> Self {
        Self { session }
    }

    /// 检查给定驱动标识是否在当前节点可用。
    pub fn supports_driver(&self, driver_id: &DriverId) -> bool {
        self.session.supports_driver(driver_id)
    }

    /// 返回当前已注册可用插件数量。
    pub fn registered_plugin_count(&self) -> usize {
        self.session.registered_plugin_count()
    }

    /// 返回底层内核会话服务只读引用。
    pub fn session_service(&self) -> &SessionService {
        &self.session
    }

    /// 返回底层内核会话服务可变引用。
    pub fn session_service_mut(&mut self) -> &mut SessionService {
        &mut self.session
    }
}
pub struct Driver {
    pub guarded: GuardedPlugin,
    pub caps: DriverCapabilities,
}

impl Driver {
    pub(crate) fn draft(
        &self,
        id: String,
        node_id: &str,
        w: &WorkspaceSecurityContext,
        native: Option<String>,
    ) -> Result<Option<Session>, PluginError> {
        if let Some(id) = &native
            && !self
                .guarded
                .list_native_sessions(w)?
                .iter()
                .any(|s| s.native_ref == *id)
        {
            return Ok(None);
        }
        Ok(Some(Session {
            session_id: id.clone(),
            node_id: node_id.to_owned(),
            owner_kind: "direct".into(),
            owner_id: id,
            workspace_id: w.workspace_id.clone(),
            driver_id: self.caps.driver_id.as_str().into(),
            native_ref: native,
            lease_epoch: 0,
            state: "idle".into(),
            input_tokens: 0,
            output_tokens: 0,
            capabilities: self.describe(),
        }))
    }

    fn fields(&self) -> impl Iterator<Item = &ConfigFieldDescriptor> {
        self.caps
            .open_extensions
            .config_schema
            .iter()
            .filter(|f| !matches!(f.key.as_str(), "sandbox" | "sandboxPolicy"))
    }

    fn actions(&self) -> impl Iterator<Item = String> + '_ {
        self.caps
            .open_extensions
            .actions
            .iter()
            .map(|item| match item {
                ActionDescriptor::Structured { action_id, .. } => action_id.clone(),
                ActionDescriptor::SlashCommand { command, .. } => {
                    format!("/{}", command.trim_start_matches('/'))
                }
            })
    }

    pub(crate) fn config_patch(
        &self,
        config: BTreeMap<String, Option<String>>,
    ) -> Option<BTreeMap<String, ConfigFieldPatch>> {
        let mut patch = BTreeMap::new();
        for (key, value) in config {
            let allowed = if key == "action" {
                value
                    .as_ref()
                    .is_some_and(|name| self.actions().any(|action| &action == name))
            } else {
                self.fields().any(|f| f.key == key)
            };
            if !allowed
                || value
                    .as_ref()
                    .is_some_and(|v| v.len() > 256 || v.chars().any(char::is_control))
            {
                return None;
            }
            patch.insert(
                key,
                value.map_or(ConfigFieldPatch::Clear, ConfigFieldPatch::Set),
            );
        }
        GuardedPlugin::validate_config_patch(&self.caps, &patch).ok()?;
        Some(patch)
    }

    pub fn describe(&self) -> Value {
        let caps = &self.caps;
        let posture = &caps.core.security_posture;
        let fields: Vec<_> = self.fields().collect();
        let config: Vec<_> = fields.iter().map(|f| &f.key).collect();
        let schema: Vec<_> = fields
            .iter()
            .map(|f| json!({"key":f.key,"scope":format!("{:?}",f.scope),"clearable":f.clearable}))
            .collect();
        let actions: Vec<_> = self.actions().collect();
        let slots = &caps.standard_slots;
        json!({"driver_id":caps.driver_id.as_str(),"name":caps.display_name,
            "isolation_level":format!("{:?}",posture.isolation_level),
            "approval_mediation":format!("{:?}",posture.approval_mediation),
            "notes":posture.security_notes,"config_keys":config,"config_schema":schema,"actions":actions,
            "core":{"resume":format!("{:?}",caps.core.resume),"interrupt":format!("{:?}",caps.core.interrupt),"steer":format!("{:?}",caps.core.steer)},
            "slots":{"skills":slots.skills,"attachments":slots.attachments,"models":slots.models,"native_approvals":slots.native_approvals,"extension_ui":slots.extension_ui,"native_sessions":slots.native_sessions}
        })
    }
}

pub fn open_spec(
    workspace: WorkspaceSecurityContext,
    native_session_ref: Option<String>,
) -> OpenSessionSpec {
    let untrusted = workspace.trust_level == WorkspaceTrustLevel::Untrusted;
    GuardedPlugin::enforce_open_session_spec(OpenSessionSpec {
        workspace,
        native_session_ref,
        disable_project_extensions: untrusted,
        force_global_default_session_dir: untrusted,
    })
}
