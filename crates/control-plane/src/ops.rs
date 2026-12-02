//! 两级有界命令幂等、最小审计、会话数据生命周期清理与一致性备份恢复边界。

/// 命令幂等记录的存储持久级别。
///
/// 由宿主按指令类型静态确定，不出现在线上协议中，客户端无法声明或降级（见 ADR-0008）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandDurability {
    /// 涉及 `control.db` 持久状态或向 Harness 派发外部副作用：幂等记录与业务变更在同一 `control.db` 事务内写入。
    Persistent,
    /// 权威仅在运行期内存且重启归零的瞬态协调指令（如 `controlEpoch` 接管 / 释放）：在内存有界 LRU 中去重。
    Ephemeral,
}

/// 备份包是否显式排除系统缓存目录下可重建的展示快照库（`transcript.db`）。
pub const BACKUP_EXCLUDES_TRANSCRIPT_CACHE: bool = true;

/// 单客户端运行期瞬态命令（[`CommandDurability::Ephemeral`]）内存有界幂等窗口默认容量。
pub const DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY: usize = 128;
