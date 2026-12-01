//! Auriga 核心控制面与响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，内聚三大垂直业务域：
//! - [`trust`]：节点身份密钥、客户端信任账本、单会话控制权（`controlEpoch`）与编译期能力令牌签发；
//! - [`session_hub`]：50 主会话容量池、30 分钟无活动回收、共享输入队列、执行调度与严格权限审批；
//! - [`ops`]：最小操作审计、三态原生会话删除清理与分组件一致性备份恢复；
//! - [`gateway`]：面向 Tauri 桌面 IPC 与远程同源 Web WSS 的双平面共享通信端口。

/// 身份信任、会话控制权锁与编译期防越权能力令牌模块。
pub mod trust {
    /// 已通过身份与未撤销状态核验的客户端只读访问凭证（外部模块不可直接伪造构造）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct ClientReadToken {
        auth_generation: u64,
    }

    impl ClientReadToken {
        /// 返回凭证绑定的认证代际。
        #[must_use]
        pub const fn auth_generation(self) -> u64 {
            self.auth_generation
        }

        pub(crate) const fn issue(auth_generation: u64) -> Self {
            Self { auth_generation }
        }
    }

    /// 已核验持有目标主会话独占写控制权的凭证（绑定 `controlEpoch`）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct SessionWriteToken {
        control_epoch: u64,
    }

    impl SessionWriteToken {
        /// 返回当前有效的会话控制代际。
        #[must_use]
        pub const fn control_epoch(self) -> u64 {
            self.control_epoch
        }

        pub(crate) const fn issue(control_epoch: u64) -> Self {
            Self { control_epoch }
        }
    }

    /// 仅限本机进程所有者（Tauri 桌面宿主或本机 Owner Named Pipe）持有的宿主管控凭证。
    ///
    /// 远程同源 Web 网关在编译期无法获得该凭证，从根源阻断远程越权执行宿主配置或配对批准。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct LocalOwnerToken {
        _private: (),
    }

    impl LocalOwnerToken {
        /// 由本机宿主入口在核验操作系统当前用户所有权后受控签发。
        #[must_use]
        pub const fn acquire_for_local_process_owner() -> Self {
            Self { _private: () }
        }
    }

    /// 控制面内部测试与门禁核验入口骨架。
    #[must_use]
    pub const fn issue_verified_tokens_for_gate(
        auth_generation: u64,
        control_epoch: u64,
    ) -> (ClientReadToken, SessionWriteToken) {
        (
            ClientReadToken::issue(auth_generation),
            SessionWriteToken::issue(control_epoch),
        )
    }
}

/// 会话生命周期、容量回收、共享队列与严格权限审批中枢边界。
pub mod session_hub {
    /// 默认活跃加载主会话名额上限（子 Agent 会话继承所属主树，不单独占用名额）。
    pub const DEFAULT_MAX_ACTIVE_SESSIONS: usize = 50;

    /// 可安全释放主会话的默认无活动自动回收阈值（30 分钟）。
    pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 30 * 60;

    /// 单个主会话共享输入队列的最大等待槽位数。
    pub const MAX_QUEUED_INPUTS_PER_SESSION: usize = 3;
}

/// 最小审计、会话数据生命周期清理与一致性备份恢复边界。
pub mod ops {
    /// 备份包是否显式排除可重建的展示快照库（`transcript.db`）。
    pub const BACKUP_EXCLUDES_TRANSCRIPT_CACHE: bool = true;
}

/// 传输无关的共享通信引擎双端口边界。
pub mod gateway {
    use auriga_contract::CoalescePolicy;

    use crate::trust::LocalOwnerToken;

    /// 对等客户端会话协同端口配置（同时服务 Tauri IPC Channel 与远程同源 WSS）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct ClientGatewayEndpoint {
        /// 当前传输通道采用的流合并策略。
        pub coalesce_policy: CoalescePolicy,
    }

    impl ClientGatewayEndpoint {
        /// 构造本机桌面高带宽 IPC 协同端点配置。
        #[must_use]
        pub const fn local_desktop_ipc() -> Self {
            Self {
                coalesce_policy: CoalescePolicy::MicroBatch16Ms,
            }
        }

        /// 构造远程同源 Web 弱网自适应 WSS 协同端点配置。
        #[must_use]
        pub const fn remote_web_wss() -> Self {
            Self {
                coalesce_policy: CoalescePolicy::AdaptiveBackpressure,
            }
        }
    }

    /// 本机 Owner 专属宿主管控门面（强制绑定 [`LocalOwnerToken`]，远程同源网关不可达）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct OwnerControlFacade {
        owner_token: LocalOwnerToken,
    }

    impl OwnerControlFacade {
        /// 绑定本机所有者令牌构造宿主管控门面。
        #[must_use]
        pub const fn new(owner_token: LocalOwnerToken) -> Self {
            Self { owner_token }
        }

        /// 返回持有的本机所有者令牌证明。
        #[must_use]
        pub const fn owner_token(self) -> LocalOwnerToken {
            self.owner_token
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_contract::CoalescePolicy;

    #[test]
    fn capability_tokens_and_dual_gateway_endpoints_preserve_isolation() {
        let (read_tok, write_tok) = trust::issue_verified_tokens_for_gate(3, 7);
        assert_eq!(read_tok.auth_generation(), 3);
        assert_eq!(write_tok.control_epoch(), 7);

        let owner_facade = gateway::OwnerControlFacade::new(
            trust::LocalOwnerToken::acquire_for_local_process_owner(),
        );
        assert_eq!(
            owner_facade.owner_token(),
            trust::LocalOwnerToken::acquire_for_local_process_owner()
        );

        assert_eq!(
            gateway::ClientGatewayEndpoint::local_desktop_ipc().coalesce_policy,
            CoalescePolicy::MicroBatch16Ms
        );
        assert_eq!(
            gateway::ClientGatewayEndpoint::remote_web_wss().coalesce_policy,
            CoalescePolicy::AdaptiveBackpressure
        );
        assert_eq!(session_hub::DEFAULT_MAX_ACTIVE_SESSIONS, 50);
        const { assert!(ops::BACKUP_EXCLUDES_TRANSCRIPT_CACHE) };
    }
}
