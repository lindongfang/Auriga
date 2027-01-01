//! 阶段 1 纵向业务域：直接对话与原生会话接管编排骨架。
//!
//! 边界纪律：只单向依赖 `crate::kernel` 与 `auriga-protocol`，严禁感知具体内置插件实现或 HTTP 网关。

use auriga_harness::GuardedPlugin;
use auriga_plugin_spi::{
    ActionDescriptor, DriverCapabilities, OpenSessionSpec, PluginError, WorkspaceSecurityContext,
    WorkspaceTrustLevel,
};
use auriga_protocol::DriverId;
use serde_json::{Value, json};

use crate::kernel::session::SessionService;

/// 阶段 1 直接对话领域服务骨架。
pub struct DirectChatDomain {
    session: SessionService,
}

impl DirectChatDomain {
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
    pub fn describe(&self) -> Value {
        let caps = &self.caps;
        let posture = &caps.core.security_posture;
        let fields: Vec<_> = caps
            .open_extensions
            .config_schema
            .iter()
            .filter(|f| !matches!(f.key.as_str(), "sandbox" | "sandboxPolicy"))
            .collect();
        let config: Vec<_> = fields.iter().map(|f| &f.key).collect();
        let schema: Vec<_> = fields
            .iter()
            .map(|f| json!({"key":f.key,"scope":format!("{:?}",f.scope),"clearable":f.clearable}))
            .collect();
        let actions: Vec<_> = caps
            .open_extensions
            .actions
            .iter()
            .map(|item| match item {
                ActionDescriptor::Structured { action_id, .. } => action_id.clone(),
                ActionDescriptor::SlashCommand { command, .. } => {
                    format!("/{}", command.trim_start_matches('/'))
                }
            })
            .collect();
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
