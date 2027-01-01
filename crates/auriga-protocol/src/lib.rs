#![forbid(unsafe_code)]

//! Auriga 前后端唯一共享协议契约 crate。
//!
//! 本 crate 不依赖任何其他内部 crate、HTTP 框架或数据库。

/// 当前控制面协议主版本号。
pub const PROTOCOL_VERSION: &str = "v1";

/// 开放式 Harness 驱动标识符（如 `builtin.codex`、`builtin.pi` 或自定义插件标识）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriverId(String);

/// 协议标识校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolValidationError {
    /// 标识符为空。
    EmptyIdentifier,
    /// 标识符包含不允许的字符。
    InvalidCharacter(char),
}

impl DriverId {
    /// 校验并构造开放式驱动标识符，仅允许小写 ASCII 字母、数字及 `.`、`-`、`_`。
    pub fn parse(raw: &str) -> Result<Self, ProtocolValidationError> {
        if raw.is_empty() {
            return Err(ProtocolValidationError::EmptyIdentifier);
        }
        for ch in raw.chars() {
            let allowed =
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_');
            if !allowed {
                return Err(ProtocolValidationError::InvalidCharacter(ch));
            }
        }
        Ok(Self(raw.to_string()))
    }

    /// 返回底层字符串切片。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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

/// 统一审批请求作用域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalScope {
    /// 工具调用原生审批。
    ToolCall,
    /// Harness 交互式用户输入或扩展弹窗。
    UserInput,
    /// 流程步骤审批闸门。
    WorkflowGate,
}

/// 驱动真实隔离能力声明，禁止为无沙箱 Harness 伪造高等级安全声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationLevel {
    /// 操作系统级强制沙箱。
    OsEnforcedSandbox,
    /// 进程级策略门禁。
    ProcessPolicyGate,
    /// 无强制隔离。
    Unisolated,
}

/// 驱动原生审批介导能力声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMediation {
    /// 原生双向审批回调。
    NativeCallback,
    /// 仅透传用户自装扩展的交互弹窗。
    UserExtensionPassthrough,
    /// 原生不支持工具级审批拦截。
    Unsupported,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_id_accepts_builtin_and_custom_plugin_ids() {
        let codex = DriverId::parse("builtin.codex").expect("合法的内置驱动标识");
        let custom = DriverId::parse("plugin.my_custom-agent").expect("合法的自定义插件标识");
        assert_eq!(codex.as_str(), "builtin.codex");
        assert_eq!(custom.as_str(), "plugin.my_custom-agent");
    }

    #[test]
    fn driver_id_rejects_empty_and_invalid_characters() {
        assert_eq!(
            DriverId::parse(""),
            Err(ProtocolValidationError::EmptyIdentifier)
        );
        assert_eq!(
            DriverId::parse("Builtin.Codex"),
            Err(ProtocolValidationError::InvalidCharacter('B'))
        );
        assert_eq!(
            DriverId::parse("plugin/escape"),
            Err(ProtocolValidationError::InvalidCharacter('/'))
        );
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
