//! 标准 ACP（Agent Client Protocol）下行协议驱动与受管进程树运行时边界。
//!
//! 本模块仅依赖 `auriga-platform` 与异步 JSON-RPC 传输原语，不耦合上行客户端契约
//! （`auriga-contract`）或控制面数据库：负责以常驻监督线程无 Shell 拉起受管子进程组、
//! 协商 ACP v1/v2、通过有界 `4 MiB` 单行硬上限读取防 OOM、双向透传权限审批请求、
//! 完整保真未知扩展字段与超 `2^53` 大整数词法，以及在停机或异常时确定性回收整棵进程树。

pub mod connection;
pub mod error;
pub mod protocol;
mod spawner;

pub use connection::{
    AcpConnection, AcpLaunchConfig, PermissionCallback, PermissionRouter,
    SessionEstablishedObserver, UpdateObserver, connect_acp,
};
pub use error::{AcpDriverError, AcpRiskSignal};
pub use protocol::{
    AcpListedSession, AcpNegotiatedInfo, AcpPermissionDecision, AcpPermissionParams,
    AcpPermissionRequest, AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration,
    AcpUpdateEvent, AgentInfo, ClientInfo, InitializeParams, InitializeResult, JsonRpcId,
    MAX_ACP_LINE_BYTES, PermissionDecisionOutcome, PromptAccepted, PromptOutcome,
    SessionCancelParams, SessionDeleteParams, SessionDeleteResult, SessionListParams,
    SessionListResult, SessionLoadParams, SessionNewParams, SessionPromptParams,
    SessionResumeParams, SessionResumed, clone_extra_map,
};

/// 受管子进程沙箱的隔离与回收约束配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessSandboxPolicy {
    /// 是否强制要求无 Shell 直接执行绝对路径可执行文件。
    pub direct_exec_without_shell: bool,
    /// 是否强制要求根进程挂起绑定作业对象并在关闭时确认整树活动进程归零。
    pub enforce_process_tree_reap: bool,
}

impl Default for ProcessSandboxPolicy {
    fn default() -> Self {
        Self {
            direct_exec_without_shell: true,
            enforce_process_tree_reap: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_highest_protocol_and_strict_sandbox_by_default() {
        assert_eq!(
            AcpProtocolGeneration::preferred_highest(),
            AcpProtocolGeneration::V2
        );
        let policy = ProcessSandboxPolicy::default();
        assert!(policy.direct_exec_without_shell);
        assert!(policy.enforce_process_tree_reap);
    }
}
