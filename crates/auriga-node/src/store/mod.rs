//! 最小必要控制元数据存储与游标状态骨架。
//!
//! 边界纪律：严禁在 `node.db` 囤积会话正文、Prompt 历史或逐字流式 delta，
//! 会话正文权威始终归所属节点上的 Harness 原生存储所有。

use auriga_protocol::NodeCursor;

/// 节点启动批次与复合游标状态骨架。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeStreamState {
    boot_id: String,
    next_sequence: u64,
}

impl NodeStreamState {
    /// 创建单次节点启动的事件流状态。
    pub fn new(boot_id: impl Into<String>) -> Self {
        Self {
            boot_id: boot_id.into(),
            next_sequence: 0,
        }
    }

    /// 分配下一个单调递增的复合游标。
    pub fn allocate_cursor(&mut self) -> NodeCursor {
        self.next_sequence += 1;
        NodeCursor {
            node_boot_id: self.boot_id.clone(),
            node_sequence: self.next_sequence,
        }
    }

    /// 判断客户端重连游标是否属于当前启动批次。
    pub fn can_resume_without_reset(&self, client_cursor: &NodeCursor) -> bool {
        client_cursor.matches_boot(&self.boot_id)
            && client_cursor.node_sequence <= self.next_sequence
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_reset_when_boot_id_changes() {
        let mut state = NodeStreamState::new("boot-2");
        let current = state.allocate_cursor();
        assert!(state.can_resume_without_reset(&current));

        let stale = NodeCursor {
            node_boot_id: "boot-1".to_string(),
            node_sequence: 1,
        };
        assert!(!state.can_resume_without_reset(&stale));
    }
}
