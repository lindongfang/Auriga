//! 节点启动装配层与确定性重启恢复编排器。

pub mod plugins;
mod start;
pub use start::Options;

use auriga_harness::PluginHost;

use crate::domains::direct::DirectChatDomain;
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

/// 装配直聊域，控制事件和待审批请求由已打开的节点存储持有。
pub fn assemble_default_node() -> DirectChatDomain {
    let mut host = PluginHost::new();
    plugins::register_builtin_plugins(&mut host).expect("默认内置官方插件注册不应冲突");
    let runtime = PluginRuntimeFacade::new(host);
    let session = SessionService::new(runtime);
    DirectChatDomain::new(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_protocol::DriverId;

    #[test]
    fn default_assembly_matches_enabled_builtin_plugin_features() {
        let direct = assemble_default_node();
        let codex = DriverId::parse("builtin.codex").expect("合法驱动标识");
        let pi = DriverId::parse("builtin.pi").expect("合法驱动标识");
        let missing = DriverId::parse("plugin.acme.unknown").expect("合法外部驱动标识");

        let expected_count = usize::from(cfg!(feature = "builtin-codex"))
            + usize::from(cfg!(feature = "builtin-pi"));
        assert_eq!(direct.registered_plugin_count(), expected_count);
        assert_eq!(
            direct.supports_driver(&codex),
            cfg!(feature = "builtin-codex")
        );
        assert_eq!(direct.supports_driver(&pi), cfg!(feature = "builtin-pi"));
        assert!(!direct.supports_driver(&missing));
    }
}
