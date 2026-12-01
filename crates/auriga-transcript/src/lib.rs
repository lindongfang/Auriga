//! 物理隔离的受管展示快照库（`transcript.db`）与轮次分页引擎边界。
//!
//! 本模块独立于核心控制面数据库（`control.db`），仅承担首屏快照秒开、离线阅读、
//! 可证明轮次游标切片与大块 `Blob` 引用缓存；读写故障在模块内降级，不阻塞控制面安全裁决。

/// 默认展示快照滑动保留天数（仅随实际写入或发现实质变更的原生同步刷新）。
pub const DEFAULT_RETENTION_DAYS: u32 = 30;

/// 默认展示快照库总磁盘容量上限（10 GiB）。
pub const DEFAULT_MAX_STORAGE_BYTES: u64 = 10 * 1024 * 1024 * 1024;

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

/// 展示快照库治理策略配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TranscriptRetentionPolicy {
    /// 滑动保留期（天）。
    pub retention_days: u32,
    /// 总磁盘占用上限（字节）。
    pub max_storage_bytes: u64,
}

impl TranscriptRetentionPolicy {
    /// 返回架构规格定义的默认快照保留策略。
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            retention_days: DEFAULT_RETENTION_DAYS,
            max_storage_bytes: DEFAULT_MAX_STORAGE_BYTES,
        }
    }
}

impl Default for TranscriptRetentionPolicy {
    fn default() -> Self {
        Self::standard()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_retention_matches_architecture_budget() {
        let policy = TranscriptRetentionPolicy::default();
        assert_eq!(policy.retention_days, 30);
        assert_eq!(policy.max_storage_bytes, 10_737_418_240);
        assert_eq!(DEFAULT_TURNS_PER_PAGE, 10);
    }
}
