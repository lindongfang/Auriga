//! 节点启动装配层与确定性重启恢复编排器。

pub mod plugins;
mod start;
pub use start::Options;

use auriga_harness::PluginHost;

use crate::domains::direct::DirectChatDomain;
use crate::kernel::approval::ApprovalEngine;
use crate::kernel::events::EventHub;
use crate::kernel::runtime::PluginRuntimeFacade;
use crate::kernel::session::SessionService;
use crate::kernel::store::{BootRecoveryContext, RecoveryContributor, RecoveryReport, WriteTx};

/// 启动诚实恢复编排器：在开放网关网络监听前按确定性拓扑顺序执行各内核与领域恢复钩子。
#[derive(Default)]
pub struct RecoveryCoordinator {
    contributors: Vec<Box<dyn RecoveryContributor>>,
}

impl RecoveryCoordinator {
    /// 创建空恢复编排器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 按依赖拓扑顺序注册恢复贡献者（阶段 1 为 Session/Approval/Worktree，阶段 2/3 增量追加）。
    pub fn register(&mut self, contributor: Box<dyn RecoveryContributor>) {
        self.contributors.push(contributor);
    }

    /// 在单次写事务上下文内依序执行全部恢复贡献者并返回汇总报告。
    pub fn run_all(&self, tx: &mut WriteTx, ctx: &BootRecoveryContext) -> Vec<RecoveryReport> {
        self.contributors
            .iter()
            .map(|c| c.recover_in_tx(tx, ctx))
            .collect()
    }
}

/// 节点装配结果骨架。
pub struct NodeApp {
    /// 阶段 1 直接对话领域入口。
    pub direct: DirectChatDomain,
    /// 横向独立审批引擎。
    pub approval: ApprovalEngine,
    /// 节点单调事件定序中枢。
    pub events: EventHub,
}

/// 按默认配置装配包含内置官方插件与横向内核的节点应用骨架。
pub fn assemble_default_node(boot_id: impl Into<String>) -> NodeApp {
    let mut host = PluginHost::new();
    plugins::register_builtin_plugins(&mut host).expect("默认内置官方插件注册不应冲突");
    let runtime = PluginRuntimeFacade::new(host);
    let session = SessionService::new(runtime);
    NodeApp {
        direct: DirectChatDomain::new(session),
        approval: ApprovalEngine::new(),
        events: EventHub::new(boot_id, 256, 1024),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_protocol::DriverId;

    #[test]
    fn default_assembly_matches_enabled_builtin_plugin_features() {
        let app = assemble_default_node("boot-test-1");
        let codex = DriverId::parse("builtin.codex").expect("合法驱动标识");
        let pi = DriverId::parse("builtin.pi").expect("合法驱动标识");
        let missing = DriverId::parse("plugin.acme.unknown").expect("合法外部驱动标识");

        let expected_count = usize::from(cfg!(feature = "builtin-codex"))
            + usize::from(cfg!(feature = "builtin-pi"));
        assert_eq!(app.direct.registered_plugin_count(), expected_count);
        assert_eq!(
            app.direct.supports_driver(&codex),
            cfg!(feature = "builtin-codex")
        );
        assert_eq!(
            app.direct.supports_driver(&pi),
            cfg!(feature = "builtin-pi")
        );
        assert!(!app.direct.supports_driver(&missing));
    }
}
