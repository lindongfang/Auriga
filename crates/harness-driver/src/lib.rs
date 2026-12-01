//! 标准 ACP（Agent Client Protocol）下行协议驱动与受管进程树运行时边界。
//!
//! 本模块仅负责拉起受控子进程（如 Windows Job Object 整树归属）并与 Codex / Pi 等
//! Harness 进行原始 JSON 保真的 ACP v1/v2 协商与通信，不感知上层多客户端权限或业务数据库。

/// 平台已纳入兼容范围的标准 ACP 协议主版本。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AcpProtocolGeneration {
    /// ACP v1 标准协议。
    V1,
    /// ACP v2 标准协议（含原生前后台生命周期与子身份扩展）。
    V2,
}

impl AcpProtocolGeneration {
    /// 返回新连接初始化时优先发起协商的最高已声明协议版本。
    #[must_use]
    pub const fn preferred_highest() -> Self {
        Self::V2
    }
}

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
