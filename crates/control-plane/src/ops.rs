//! 两级有界命令幂等、最小审计、会话数据生命周期清理与一致性备份恢复边界。

/// 备份包是否显式排除系统缓存目录下可重建的展示快照库（`transcript.db`）。
pub const BACKUP_EXCLUDES_TRANSCRIPT_CACHE: bool = true;

/// 单客户端运行期瞬态命令（`CommandDurability::Ephemeral`）内存有界幂等窗口默认容量。
pub const DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY: usize = 128;
