//! 待关注摘要状态差分聚合器（`AttentionTracker`）。
//!
//! 职责边界：
//! - 仅追踪需要外部提醒或消角标的状态跃迁（待决严格权限审批 + 异常中断失败会话），
//!   彻底屏蔽普通提示词、流式文本增量与无关列表刷新通知；
//! - 所有状态变更方法在单一短临界区 `Mutex` 内完成状态更新、构建不可变摘要快照并同步
//!   非阻塞写入 `tokio::sync::broadcast::Sender`，配合 [`AttentionTracker::subscribe_with_snapshot`]
//!   保证并发变更全序可见、首帧零重复且 `TransitionFailed` 零虚假 `Silent` 闪烁；
//! - 为每个 `pushTargetId` 独立维护从 `1` 起算的单调递增 `revision`，供 HPKE AAD 绑定防重放。

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::{AttentionDigestPlaintext, AttentionUrgency};
use tokio::sync::broadcast;

/// 订阅广播通道容量（超出时接收端触发 `RecvError::Lagged` 并回落快照补齐）。
const ATTENTION_BROADCAST_CAPACITY: usize = 128;

/// 待关注聚合器对外发布的不可变快照（供首帧与 `Lagged` 恢复读取）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttentionSnapshot {
    /// 当前活跃待关注总数（待决审批数 + 异常失败会话数）。
    pub total_count: usize,
    /// 不含任何敏感正文的结构化内层摘要明文。
    pub plaintext: AttentionDigestPlaintext,
}

/// 经单一短锁发布的关注状态差分事件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttentionTransition {
    /// 本次跃迁对应的紧急度（`Alert` 或 `Silent`）。
    pub urgency: AttentionUrgency,
    /// 跃迁完成瞬间的不可变摘要快照。
    pub snapshot: AttentionSnapshot,
    /// 若为新目标绑定定向唤醒，限定投递的目标 `(notifier_device_id, push_target_id)`；
    /// 为 `None` 表示全量广播至所有有效中继与绑定目标。
    pub target_filter: Option<(String, String)>,
}

#[derive(Default)]
struct AttentionState {
    pending_approvals: BTreeSet<(String, String)>,
    pending_elicitations: BTreeSet<(String, String)>,
    failed_sessions: BTreeSet<String>,
    push_revisions: HashMap<Box<str>, u64>,
}

impl AttentionState {
    fn snapshot(&self, generated_at_ms: i64) -> AttentionSnapshot {
        let mut session_set = BTreeSet::new();
        let mut pending_approval_ids = Vec::with_capacity(self.pending_approvals.len());
        for (session_id, approval_id) in &self.pending_approvals {
            session_set.insert(session_id.clone());
            pending_approval_ids.push(approval_id.clone());
        }
        for (session_id, _) in &self.pending_elicitations {
            session_set.insert(session_id.clone());
        }
        for session_id in &self.failed_sessions {
            session_set.insert(session_id.clone());
        }
        let pending_approval_count =
            u32::try_from(self.pending_approvals.len()).unwrap_or(u32::MAX);
        let failed_run_count = u32::try_from(self.failed_sessions.len()).unwrap_or(u32::MAX);
        let session_ids: Vec<String> = session_set.into_iter().collect();
        let total_count = self
            .pending_approvals
            .len()
            .saturating_add(self.pending_elicitations.len())
            .saturating_add(self.failed_sessions.len());

        AttentionSnapshot {
            total_count,
            plaintext: AttentionDigestPlaintext {
                schema_version: 1,
                pending_approval_count,
                failed_run_count,
                pending_approval_ids,
                session_ids,
                generated_at_ms,
            },
        }
    }

    fn next_revision(&mut self, push_target_id: &str) -> u64 {
        let rev = self
            .push_revisions
            .entry(push_target_id.into())
            .or_insert(0);
        *rev = rev.saturating_add(1).max(1);
        *rev
    }
}

/// 全局待关注状态差分聚合器（由 `SessionHub` 持有并与 `ControlPlaneApp` / `ingress` 共享）。
pub struct AttentionTracker {
    state: Mutex<AttentionState>,
    broadcast_tx: broadcast::Sender<AttentionTransition>,
}

impl Default for AttentionTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AttentionTracker {
    /// 创建全新的待关注差分聚合器。
    #[must_use]
    pub fn new() -> Self {
        let (broadcast_tx, _) = broadcast::channel(ATTENTION_BROADCAST_CAPACITY);
        Self {
            state: Mutex::new(AttentionState::default()),
            broadcast_tx,
        }
    }

    /// 在同一短临界区内原子采样当前快照并建立广播订阅（杜绝首帧重复与订阅窗口丢失跃迁）。
    #[must_use]
    pub fn subscribe_with_snapshot(
        &self,
    ) -> (AttentionSnapshot, broadcast::Receiver<AttentionTransition>) {
        let now_ms = current_unix_ms();
        let guard = lock_state(&self.state);
        let rx = self.broadcast_tx.subscribe();
        let snapshot = guard.snapshot(now_ms);
        (snapshot, rx)
    }

    /// 读取当前最新不可变关注摘要快照（供 `Lagged` 恢复与单次快照读取复用）。
    #[must_use]
    pub fn current_snapshot(&self) -> AttentionSnapshot {
        let now_ms = current_unix_ms();
        let guard = lock_state(&self.state);
        guard.snapshot(now_ms)
    }

    /// 为指定 `pushTargetId` 分配严格单调递增的修订号（从 `1` 起算，参与 HPKE AAD 防重放）。
    #[must_use]
    pub fn allocate_revision(&self, push_target_id: &str) -> u64 {
        let mut guard = lock_state(&self.state);
        guard.next_revision(push_target_id)
    }

    /// 记录新增的严格权限审批请求；仅首次插入该 `(session_id, approval_id)` 时广播 `Alert`。
    pub fn record_pending_approval(&self, session_id: &str, approval_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        let inserted = guard
            .pending_approvals
            .insert((session_id.to_owned(), approval_id.to_owned()));
        if inserted {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Alert,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 移除指定已裁决或已取消的待决审批；仅在原本存在时广播 `Silent`。
    pub fn resolve_pending_approval(&self, session_id: &str, approval_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        let removed = guard
            .pending_approvals
            .remove(&(session_id.to_owned(), approval_id.to_owned()));
        if removed {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Silent,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 记录新增的待决结构化提问请求；仅首次插入该 `(session_id, elicitation_id)` 时广播 `Alert`。
    pub fn record_pending_elicitation(&self, session_id: &str, elicitation_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        let inserted = guard
            .pending_elicitations
            .insert((session_id.to_owned(), elicitation_id.to_owned()));
        if inserted {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Alert,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 移除指定已裁决或已取消的待决结构化提问；仅在原本存在时广播 `Silent`。
    pub fn resolve_pending_elicitation(&self, session_id: &str, elicitation_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        let removed = guard
            .pending_elicitations
            .remove(&(session_id.to_owned(), elicitation_id.to_owned()));
        if removed {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Silent,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 原子处理会话运行异常终态：在同一锁内清除该会话挂起审批与挂起提问并标为失败，仅发布一次 `Alert`（零 `Silent` 闪烁）。
    pub fn transition_session_failed(&self, session_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        guard.pending_approvals.retain(|(sid, _)| sid != session_id);
        guard
            .pending_elicitations
            .retain(|(sid, _)| sid != session_id);
        guard.failed_sessions.insert(session_id.to_owned());
        let transition = AttentionTransition {
            urgency: AttentionUrgency::Alert,
            snapshot: guard.snapshot(now_ms),
            target_filter: None,
        };
        let _ = self.broadcast_tx.send(transition);
    }

    /// 原子清除指定会话的全部待决审批、待决提问与异常失败标记（供热删除、冷删除与归档调用）；
    /// 仅在实际清除至少一项关注状态时广播 `Silent`。
    pub fn clear_session_attention(&self, session_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        let before_pending = guard.pending_approvals.len();
        guard.pending_approvals.retain(|(sid, _)| sid != session_id);
        let pending_removed = guard.pending_approvals.len() != before_pending;
        let before_elicit = guard.pending_elicitations.len();
        guard
            .pending_elicitations
            .retain(|(sid, _)| sid != session_id);
        let elicit_removed = guard.pending_elicitations.len() != before_elicit;
        let failed_removed = guard.failed_sessions.remove(session_id);
        if pending_removed || elicit_removed || failed_removed {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Silent,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 会话收到新提示词或外部恢复时清除先前异常失败标记；仅原本处于失败态时广播 `Silent`。
    pub fn clear_session_failed(&self, session_id: &str) {
        let now_ms = current_unix_ms();
        let mut guard = lock_state(&self.state);
        if guard.failed_sessions.remove(session_id) {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Silent,
                snapshot: guard.snapshot(now_ms),
                target_filter: None,
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }

    /// 新推送目标登记成功后，若当前全局活跃待关注数 `> 0`，发布定向 `Alert` 唤醒（不打扰其他中继与旧目标）。
    pub fn notify_target_registered(&self, notifier_device_id: &str, push_target_id: &str) {
        let now_ms = current_unix_ms();
        let guard = lock_state(&self.state);
        let snapshot = guard.snapshot(now_ms);
        if snapshot.total_count > 0 {
            let transition = AttentionTransition {
                urgency: AttentionUrgency::Alert,
                snapshot,
                target_filter: Some((notifier_device_id.to_owned(), push_target_id.to_owned())),
            };
            let _ = self.broadcast_tx.send(transition);
        }
    }
}

fn lock_state(state: &Mutex<AttentionState>) -> std::sync::MutexGuard<'_, AttentionState> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn current_unix_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attention_tracker_delta_suppression_and_atomic_failure_transition() {
        let tracker = AttentionTracker::new();
        let (snap0, mut rx) = tracker.subscribe_with_snapshot();
        assert_eq!(snap0.total_count, 0);

        // 普通 clear_session_failed 对非失败会话零广播
        tracker.clear_session_failed("sess-normal");
        assert!(rx.try_recv().is_err());

        // 新增审批发 Alert
        tracker.record_pending_approval("sess-1", "appr-1");
        let t1 = rx.try_recv().expect("alert 1");
        assert_eq!(t1.urgency, AttentionUrgency::Alert);
        assert_eq!(t1.snapshot.total_count, 1);

        // 重复插入同一审批静默忽略
        tracker.record_pending_approval("sess-1", "appr-1");
        assert!(rx.try_recv().is_err());

        // transition_session_failed 原子取代待决审批，只发 1 次 Alert，绝无 Silent 闪烁
        tracker.transition_session_failed("sess-1");
        let t2 = rx.try_recv().expect("single alert on failure");
        assert_eq!(t2.urgency, AttentionUrgency::Alert);
        assert_eq!(t2.snapshot.plaintext.pending_approval_count, 0);
        assert_eq!(t2.snapshot.plaintext.failed_run_count, 1);
        assert!(rx.try_recv().is_err());

        // clear_session_attention 归零发 Silent，二次清理静默
        tracker.clear_session_attention("sess-1");
        let t3 = rx.try_recv().expect("silent clear");
        assert_eq!(t3.urgency, AttentionUrgency::Silent);
        assert_eq!(t3.snapshot.total_count, 0);
        tracker.clear_session_attention("sess-1");
        assert!(rx.try_recv().is_err());

        // 无待关注时新目标绑定不唤醒；有待关注时定向唤醒
        tracker.notify_target_registered("notifier-1", "pt_a");
        assert!(rx.try_recv().is_err());
        tracker.record_pending_approval("sess-2", "appr-2");
        let _ = rx.try_recv().expect("alert 2");
        tracker.notify_target_registered("notifier-1", "pt_a");
        let t4 = rx.try_recv().expect("targeted wakeup");
        assert_eq!(t4.urgency, AttentionUrgency::Alert);
        assert_eq!(
            t4.target_filter,
            Some(("notifier-1".to_owned(), "pt_a".to_owned()))
        );

        // Per-target revision 从 1 严格单调递增
        assert_eq!(tracker.allocate_revision("pt_a"), 1);
        assert_eq!(tracker.allocate_revision("pt_a"), 2);
        assert_eq!(tracker.allocate_revision("pt_b"), 1);

        // 待决结构化提问计入 total_count 与 session_ids，但不污染 pending_approval_count / pending_approval_ids
        tracker.record_pending_elicitation("sess-el", "el-1");
        let t_el = rx.try_recv().expect("alert elicitation");
        assert_eq!(t_el.urgency, AttentionUrgency::Alert);
        assert_eq!(t_el.snapshot.total_count, 2);
        assert_eq!(t_el.snapshot.plaintext.pending_approval_count, 1);
        assert_eq!(
            t_el.snapshot.plaintext.pending_approval_ids,
            vec!["appr-2".to_owned()]
        );
        assert!(
            t_el.snapshot
                .plaintext
                .session_ids
                .contains(&"sess-el".to_owned())
        );

        // 故障跃迁同锁原子清理挂起提问，仅发 1 次 Alert
        tracker.transition_session_failed("sess-el");
        let t_el_fail = rx.try_recv().expect("single alert on elicitation failure");
        assert_eq!(t_el_fail.urgency, AttentionUrgency::Alert);
        assert_eq!(t_el_fail.snapshot.plaintext.failed_run_count, 1);
        assert_eq!(t_el_fail.snapshot.total_count, 2);
        assert!(rx.try_recv().is_err());

        // clear_session_attention 与 resolve_pending_elicitation 准确消角标
        tracker.clear_session_attention("sess-el");
        let _ = rx.try_recv().expect("silent clear sess-el");
        tracker.record_pending_elicitation("sess-el-2", "el-2");
        let _ = rx.try_recv().expect("alert el-2");
        tracker.resolve_pending_elicitation("sess-el-2", "el-2");
        let t_el_res = rx.try_recv().expect("silent resolve el-2");
        assert_eq!(t_el_res.urgency, AttentionUrgency::Silent);
        assert_eq!(t_el_res.snapshot.total_count, 1);
    }
}
