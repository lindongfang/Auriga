//! 节点控制元数据与启动恢复。会话正文由 Harness 原生存储维护。

mod access;
pub mod direct;
mod journal;
use journal::Change;

pub use access::{AccessStore, Credentials, Device, Grant, REFRESH_TTL_SECS, Refresh, Workspace};

/// 启动恢复上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootRecoveryContext {
    /// 本次节点启动生成的全新实例标识。
    pub new_boot_id: String,
}

/// 单个恢复贡献者的执行摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    /// 恢复贡献者名称。
    pub contributor: &'static str,
    /// 标记为 `interrupted` 或清理的记录条数。
    pub affected_records: usize,
}

/// 强类型单写入者事务单元骨架（阶段 1 接入 SQLite 事务后封装提交前控制面事件收集）。
#[derive(Debug, Default)]
pub struct WriteTx {
    pending_control_events: Vec<String>,
}

impl WriteTx {
    /// 创建写事务上下文骨架。
    pub fn new() -> Self {
        Self::default()
    }

    /// 记录事务内待提交的控制面事件摘要（事务 `COMMIT` 成功后同步推送至 `EventHub`）。
    pub fn record_control_event(&mut self, event_tag: impl Into<String>) {
        self.pending_control_events.push(event_tag.into());
    }

    /// 消费并取出已收集的控制面事件列表。
    pub fn take_pending_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_control_events)
    }
}

/// 节点启动诚实恢复扩展端口（阶段 1 注册会话/审批/工作树恢复，阶段 2/3 增量追加）。
pub trait RecoveryContributor: Send + Sync {
    /// 返回恢复贡献者名称。
    fn name(&self) -> &'static str;

    /// 在单写入者事务内执行诚实恢复逻辑。
    fn recover_in_tx(&self, tx: &mut WriteTx, ctx: &BootRecoveryContext) -> RecoveryReport;
}
