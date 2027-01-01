#![forbid(unsafe_code)]

//! Auriga 前后端唯一共享控制面协议契约 crate。
//!
//! 边界纪律：仅允许依赖纯安全契约底基 `auriga-plugin-spi`（零 `tokio`、零 HTTP、零数据库），
//! 并直接重导出插件三环共享值类型以消除双重定义。

pub use auriga_plugin_spi::{
    ActionDescriptor, ActionRisk, ApprovalMediation, CapabilitySupport, ConfigApplyScope,
    ConfigFieldDescriptor, ConfigFieldPatch, ControlStateEvent, CoreCapabilities,
    DriverCapabilities, DriverId, EphemeralStreamEvent, ExtensionEvent, ExtensionValue,
    IsolationLevel, OpenExtensions, PluginManifest, PluginRuntimeTopology, PluginSessionEvent,
    PluginTrustTier, SecurityPosture, SpiValidationError as ProtocolValidationError, StandardSlots,
    TurnInput, WorkspaceTrustLevel,
};

/// 当前控制面协议主版本号。
pub const PROTOCOL_VERSION: &str = "v1";

/// 会话归属类别（支撑三阶段复用同一 `ManagedSession` 底座）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerKind {
    /// 阶段 1：直接对话。
    Direct,
    /// 阶段 2：多 Harness 群聊成员。
    GroupMember,
    /// 阶段 3：节点内流程编排步骤。
    WorkflowStep,
}

/// 统一持久化审批请求作用域（完整覆盖三阶段四类审批）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalScope {
    /// 阶段 1+：工具调用原生审批。
    ToolCall,
    /// 阶段 1+：Harness 交互式用户输入或扩展弹窗。
    UserInput,
    /// 阶段 2+：平台控制层高风险委派或 Worktree 合并确认。
    Delegation,
    /// 阶段 3+：流程步骤审批闸门。
    WorkflowGate,
}

/// 阶段 3 多路并行审批闸门可切入纠偏的上游会话目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntervenableTarget {
    /// 对应的流程步骤标识。
    pub work_item_id: String,
    /// 关联的底层受控会话标识。
    pub session_id: String,
    /// 关联的工作区或独立 Worktree 引用。
    pub worktree_ref: String,
}

/// 受控会话绑定的工作区引用（阶段 1 支持主工作区，阶段 2/3 无缝扩展至独立 Git Worktree）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceRef {
    /// 授权主工作区。
    Primary { workspace_id: String },
    /// 绑定在授权工作区下的隔离 Git Worktree。
    Worktree {
        workspace_id: String,
        worktree_id: String,
    },
}

/// 节点事件流复合游标，避免节点重启后序号归零导致静默丢流。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeCursor {
    /// 节点每次启动生成的唯一实例标识。
    pub node_boot_id: String,
    /// 节点单次运行期内的单调递增事件序号。
    pub node_sequence: u64,
}

impl NodeCursor {
    /// 判断客户端传入的游标是否与当前节点启动批次匹配。
    pub fn matches_boot(&self, current_boot_id: &str) -> bool {
        self.node_boot_id == current_boot_id
    }
}

/// 触发客户端 `RESET_REQUIRED` 全量控制快照与原生历史回源的原因分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventStreamResetReason {
    /// 节点已重启，启动批次 `node_boot_id` 发生变化。
    BootIdChanged,
    /// 客户端游标已滑出内存有界环形缓冲窗口。
    CursorOutOfWindow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexports_single_source_driver_id_and_supports_all_approval_scopes() {
        let codex = DriverId::parse("builtin.codex").expect("合法的内置驱动标识");
        let custom = DriverId::parse("plugin.acme.custom-agent").expect("合法的自定义插件标识");
        assert_eq!(codex.as_str(), "builtin.codex");
        assert_eq!(custom.as_str(), "plugin.acme.custom-agent");
        assert!(custom.is_external_plugin());
        assert_eq!(
            DriverId::parse("Builtin.Codex"),
            Err(ProtocolValidationError::InvalidCharacter('B'))
        );

        let scopes = [
            ApprovalScope::ToolCall,
            ApprovalScope::UserInput,
            ApprovalScope::Delegation,
            ApprovalScope::WorkflowGate,
        ];
        assert_eq!(scopes.len(), 4);

        // 审查 #6 回归：顶层重导出第 3 环结构化动作 input_schema、多类型 ExtensionValue 与 ExtensionEvent
        let action = ActionDescriptor::Structured {
            action_id: "review/start".to_string(),
            title: "启动评审".to_string(),
            input_schema: Some(r#"{"type":"object"}"#.to_string()),
            risk: ActionRisk::ReadOnly,
        };
        assert!(matches!(
            action,
            ActionDescriptor::Structured {
                input_schema: Some(_),
                ..
            }
        ));
        let feature_flag: ExtensionValue = true.into();
        assert_eq!(feature_flag, ExtensionValue::Bool(true));
        let ext_event = PluginSessionEvent::Extension(ExtensionEvent {
            namespace: "codex".to_string(),
            event_type: "turn/plan/updated".to_string(),
            summary: "计划更新".to_string(),
            payload_json: "{}".to_string(),
            display_hint: Some("plan_card".to_string()),
        });
        assert!(matches!(ext_event, PluginSessionEvent::Extension(_)));
    }

    #[test]
    fn node_cursor_detects_boot_id_mismatch() {
        let cursor = NodeCursor {
            node_boot_id: "boot-1".to_string(),
            node_sequence: 42,
        };
        assert!(cursor.matches_boot("boot-1"));
        assert!(!cursor.matches_boot("boot-2"));
    }
}
