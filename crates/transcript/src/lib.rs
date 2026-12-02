//! 物理分置的结构化展示快照库（`transcript.db`）与轮次分页引擎边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），统一存放在宿主节点本地应用数据目录（排除操作系统云同步，
//! 不置于易被系统自动抹除的临时缓存目录），承担首屏快照秒开（查看历史零进程开销）、流式增量窗口批量合并落盘
//! （Write Coalescing）、`session_subagents` 侧表维护、可证明轮次游标切片与大块 `Blob` 引用存储。
//!
//! 用户对话历史时间线默认永久保留，不做按天数或总容量的自动淘汰，仅在用户主动彻底删除会话时硬删对应记录与关联 `Blob`
//! （启用 SQLite `PRAGMA auto_vacuum = INCREMENTAL` 回收空间）；读写故障在模块内降级，不阻塞控制面安全裁决。
//!
//! # 统一事件编号与会话级崩溃缺口隔离
//!
//! 本模块**不独立生成事件序号或时间线代际**，原样持久化控制面 `SessionActor` 统一签发的 [`TimelineEventStamp`]
//! （不透明 `generation`、`event_seq`、`anchor_seq`）。为避免全库粗粒度脏标记在系统断电时误伤未激活的冷会话，
//! `transcript.db` 按活跃加载会话维护轻量 `active_dirty_sessions` 表，并记录每个会话的落盘水位与写入缺口标记。
//!
//! # 依赖方向
//!
//! 本 Crate 不依赖 `auriga-control-plane`，`auriga-control-plane` 也不依赖本 Crate：恢复依据由 `auriga-host` 适配为
//! `auriga_control_plane::ports::snapshot::SnapshotRecoverySource` 注入，读取失败时降级为“快照不可用”，由控制面保守换代。

pub use auriga_contract::TimelineEventStamp;

/// 默认单页轮次数量。
pub const DEFAULT_TURNS_PER_PAGE: u16 = 10;

/// 会话历史轮次分页方向。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TurnPageDirection {
    /// 父主会话默认分页方向：从最新一页往早倒序翻页，页内保持从早到晚顺序。
    BackwardFromLatest,
    /// 子 Agent 会话在父步骤内展开时的分页方向：从第 1 轮开始正序分页。
    ForwardFromFirst,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_turn_page_size_and_directions_preserve_invariants() {
        assert_eq!(DEFAULT_TURNS_PER_PAGE, 10);
        assert_ne!(
            TurnPageDirection::BackwardFromLatest,
            TurnPageDirection::ForwardFromFirst
        );
    }
}
