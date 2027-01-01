//! 节点统一事件定序中枢与真正隔离的双分区有界环形缓冲。
//!
//! 边界纪律：
//! - 全节点单次启动批次内的 `node_sequence` 仅由本模块单点分配；
//! - 控制面事件在 `kernel::store` 事务 `COMMIT` 成功后、处理下一条写命令前同步入环；
//! - 高频流式 delta 严禁写 SQLite，且使用独立淘汰水位 `ephemeral_evicted_max_sequence`，
//!   绝不挤出或击穿控制面补帧窗口（F8 修复）。

use std::collections::VecDeque;

use auriga_protocol::{EventStreamResetReason, NodeCursor};

/// 事件轨道分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTrack {
    /// 控制面状态事件（事务提交后同步发布）。
    Control,
    /// 运行期瞬时流式事件（绝不写 DB）。
    Ephemeral,
}

/// 已分配复合游标的有序事件信封骨架。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequencedEvent {
    /// 复合游标 `(node_boot_id, node_sequence)`。
    pub cursor: NodeCursor,
    /// 所属轨道。
    pub track: EventTrack,
    /// 事件标签或摘要负载。
    pub payload: String,
}

/// 断线重连游标判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayCheck {
    /// 双分区均未丢事件，可直接按游标无损补齐全部控制与瞬时流事件。
    Resume { missed_events: Vec<SequencedEvent> },
    /// 瞬时流因高频输出已发生淘汰，但控制面分区依然完整：返回全部遗漏控制事件并提示瞬时流缺口，
    /// 前端仅按需回源单个查看会话的原生历史，无需全节点 `RESET_REQUIRED`。
    ResumeControlOnly {
        missed_control_events: Vec<SequencedEvent>,
        dropped_ephemeral_up_to: u64,
    },
    /// 节点已重启或连控制面分区也已超窗，必须下发 `RESET_REQUIRED` 触发控制快照与原生历史回源。
    ResetRequired {
        reason: EventStreamResetReason,
        current_boot_id: String,
        latest_sequence: u64,
    },
}

/// 双分区独立淘汰水位的有界环形缓冲事件定序器。
#[derive(Debug)]
pub struct EventHub {
    boot_id: String,
    next_sequence: u64,
    control_capacity: usize,
    ephemeral_capacity: usize,
    ephemeral_bytes: usize,
    control_ring: VecDeque<SequencedEvent>,
    ephemeral_ring: VecDeque<SequencedEvent>,
    control_evicted_max_sequence: u64,
    ephemeral_evicted_max_sequence: u64,
}

impl EventHub {
    /// 创建单次节点启动的事件定序中枢。
    pub fn new(
        boot_id: impl Into<String>,
        control_capacity: usize,
        ephemeral_capacity: usize,
    ) -> Self {
        Self {
            boot_id: boot_id.into(),
            next_sequence: 0,
            control_capacity: control_capacity.max(1),
            ephemeral_capacity: ephemeral_capacity.max(1),
            ephemeral_bytes: 0,
            control_ring: VecDeque::new(),
            ephemeral_ring: VecDeque::new(),
            control_evicted_max_sequence: 0,
            ephemeral_evicted_max_sequence: 0,
        }
    }

    /// 返回当前启动批次标识。
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    pub fn cursor(&self) -> NodeCursor {
        NodeCursor {
            node_boot_id: self.boot_id.clone(),
            node_sequence: self.next_sequence,
        }
    }

    /// 事务提交后同步发布控制面事件。
    pub fn publish_control(&mut self, payload: impl Into<String>) -> NodeCursor {
        self.publish(EventTrack::Control, payload.into())
    }

    /// 发布运行期瞬时流式事件（绝不写库，且绝不抬高控制面分区淘汰水位）。
    pub fn publish_ephemeral(&mut self, payload: impl Into<String>) -> NodeCursor {
        self.publish(EventTrack::Ephemeral, payload.into())
    }

    fn publish(&mut self, track: EventTrack, payload: String) -> NodeCursor {
        self.next_sequence += 1;
        let cursor = NodeCursor {
            node_boot_id: self.boot_id.clone(),
            node_sequence: self.next_sequence,
        };
        let entry = SequencedEvent {
            cursor: cursor.clone(),
            track,
            payload,
        };

        match track {
            EventTrack::Control => {
                if self.control_ring.len() >= self.control_capacity
                    && let Some(evicted) = self.control_ring.pop_front()
                {
                    self.control_evicted_max_sequence = self
                        .control_evicted_max_sequence
                        .max(evicted.cursor.node_sequence);
                }
                self.control_ring.push_back(entry);
            }
            EventTrack::Ephemeral => {
                self.ephemeral_bytes += entry.payload.len();
                self.ephemeral_ring.push_back(entry);
                while self.ephemeral_ring.len() > self.ephemeral_capacity
                    || self.ephemeral_bytes > 8 * 1024 * 1024
                {
                    let evicted = self.ephemeral_ring.pop_front().expect("nonempty buffer");
                    self.ephemeral_bytes -= evicted.payload.len();
                    self.ephemeral_evicted_max_sequence = evicted.cursor.node_sequence;
                }
            }
        }
        cursor
    }

    /// 判断客户端重连游标是否可全量补帧、仅控制面连续补帧，或必须触发 `RESET_REQUIRED`。
    pub fn replay_since(&self, client_cursor: &NodeCursor) -> ReplayCheck {
        if !client_cursor.matches_boot(&self.boot_id) {
            return ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::BootIdChanged,
                current_boot_id: self.boot_id.clone(),
                latest_sequence: self.next_sequence,
            };
        }
        if client_cursor.node_sequence > self.next_sequence
            || client_cursor.node_sequence < self.control_evicted_max_sequence
        {
            return ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::CursorOutOfWindow,
                current_boot_id: self.boot_id.clone(),
                latest_sequence: self.next_sequence,
            };
        }

        if client_cursor.node_sequence < self.ephemeral_evicted_max_sequence {
            let missed_control_events: Vec<SequencedEvent> = self
                .control_ring
                .iter()
                .filter(|ev| ev.cursor.node_sequence > client_cursor.node_sequence)
                .cloned()
                .collect();
            return ReplayCheck::ResumeControlOnly {
                missed_control_events,
                dropped_ephemeral_up_to: self.ephemeral_evicted_max_sequence,
            };
        }

        let mut missed: Vec<SequencedEvent> = self
            .control_ring
            .iter()
            .chain(self.ephemeral_ring.iter())
            .filter(|ev| ev.cursor.node_sequence > client_cursor.node_sequence)
            .cloned()
            .collect();
        missed.sort_by_key(|ev| ev.cursor.node_sequence);
        ReplayCheck::Resume {
            missed_events: missed,
        }
    }

    /// 纯控制面补帧入口：只受控制面分区淘汰水位约束，完全不受瞬时日志洪峰影响。
    pub fn replay_control_since(&self, client_cursor: &NodeCursor) -> ReplayCheck {
        if !client_cursor.matches_boot(&self.boot_id) {
            return ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::BootIdChanged,
                current_boot_id: self.boot_id.clone(),
                latest_sequence: self.next_sequence,
            };
        }
        if client_cursor.node_sequence > self.next_sequence
            || client_cursor.node_sequence < self.control_evicted_max_sequence
        {
            return ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::CursorOutOfWindow,
                current_boot_id: self.boot_id.clone(),
                latest_sequence: self.next_sequence,
            };
        }
        let missed: Vec<SequencedEvent> = self
            .control_ring
            .iter()
            .filter(|ev| ev.cursor.node_sequence > client_cursor.node_sequence)
            .cloned()
            .collect();
        ReplayCheck::Resume {
            missed_events: missed,
        }
    }

    /// 返回当前保留在控制面分区的事件数。
    pub fn retained_control_count(&self) -> usize {
        self.control_ring.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_control_replay_window_from_ephemeral_flood_and_resets_on_boot_or_control_eviction()
    {
        let mut hub = EventHub::new("boot-2", 4, 2);
        let c1 = hub.publish_control("turn.started");
        let _e1 = hub.publish_ephemeral("delta-1");
        let _e2 = hub.publish_ephemeral("delta-2");
        let _e3 = hub.publish_ephemeral("delta-3");
        let c2 = hub.publish_control("approval.requested");

        // 高频瞬时流溢出既不挤出控制面记录，也不击穿控制面补帧 API（F8 回归）
        assert_eq!(hub.retained_control_count(), 2);
        match hub.replay_since(&c1) {
            ReplayCheck::ResumeControlOnly {
                missed_control_events,
                dropped_ephemeral_up_to,
            } => {
                assert_eq!(missed_control_events.len(), 1);
                assert_eq!(missed_control_events[0].cursor, c2);
                assert_eq!(dropped_ephemeral_up_to, 2);
            }
            other => panic!("瞬时区超窗但控制区完整时应返回 ResumeControlOnly，实际为 {other:?}"),
        }

        // seq=0 同样可完整拉回未满控制分区的 c1 与 c2
        match hub.replay_control_since(&NodeCursor {
            node_boot_id: "boot-2".to_string(),
            node_sequence: 0,
        }) {
            ReplayCheck::Resume { missed_events } => {
                assert_eq!(missed_events.len(), 2);
                assert_eq!(missed_events[0].cursor, c1);
                assert_eq!(missed_events[1].cursor, c2);
            }
            other => panic!("控制区未满时纯控制补帧不应重置，实际为 {other:?}"),
        }

        // 仅当控制面自身也被挤满淘汰或节点重启时，才触发 ResetRequired
        let _c3 = hub.publish_control("c3");
        let _c4 = hub.publish_control("c4");
        let _c5 = hub.publish_control("c5"); // 挤出 c1
        assert!(matches!(
            hub.replay_since(&NodeCursor {
                node_boot_id: "boot-2".to_string(),
                node_sequence: 0,
            }),
            ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::CursorOutOfWindow,
                ..
            }
        ));

        let stale = NodeCursor {
            node_boot_id: "boot-1".to_string(),
            node_sequence: 1,
        };
        assert!(matches!(
            hub.replay_since(&stale),
            ReplayCheck::ResetRequired {
                reason: EventStreamResetReason::BootIdChanged,
                ..
            }
        ));

        // 窗口内近期游标无损全量补帧
        let recent = hub.publish_ephemeral("delta-fresh");
        match hub.replay_since(&NodeCursor {
            node_boot_id: "boot-2".to_string(),
            node_sequence: recent.node_sequence - 1,
        }) {
            ReplayCheck::Resume { missed_events } => {
                assert_eq!(missed_events.len(), 1);
                assert_eq!(missed_events[0].cursor, recent);
            }
            other => panic!("窗口内游标应无损 Resume，实际为 {other:?}"),
        }
    }
}
