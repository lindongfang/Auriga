//! 连接内请求匹配和订阅恢复。
use auriga_protocol::{
    AccessScope, FEATURE_ATTENTION_DIGEST_HPKE_V1, ServerFrame, StreamResumeCursor,
    SubscriptionTarget, TimelineEventStamp, TimelineGeneration, WatchState, WatchTopic,
    WelcomeFrame,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn allowed(w: &WelcomeFrame, t: &SubscriptionTarget) -> bool {
    use AccessScope::{LocalAdmin, LocalOwner, RemoteClient, RemoteNotifier};
    let scope = w.granted_scope;
    match t {
        SubscriptionTarget::Watch {
            topic: WatchTopic::AttentionDigest,
        } => {
            scope == RemoteNotifier
                && w.accepted_features
                    .iter()
                    .any(|v| v == FEATURE_ATTENTION_DIGEST_HPKE_V1)
        }
        SubscriptionTarget::Watch {
            topic: WatchTopic::PairedDevices,
        } => matches!(scope, LocalAdmin | LocalOwner),
        SubscriptionTarget::Watch {
            topic: WatchTopic::HostStatus,
        } => matches!(scope, LocalAdmin | LocalOwner | RemoteClient),
        SubscriptionTarget::Watch {
            topic: WatchTopic::Unknown,
        } => false,
        _ => matches!(scope, LocalOwner | RemoteClient),
    }
}

pub(crate) struct Intent {
    pub target: SubscriptionTarget,
    revision: Option<u64>,
    generation: Option<TimelineGeneration>,
    last: u64,
    pending: BTreeSet<u64>,
}

impl Intent {
    pub fn new(target: SubscriptionTarget) -> Self {
        let cursor = match &target {
            SubscriptionTarget::CursorStream { resume_cursor, .. } => resume_cursor.as_ref(),
            SubscriptionTarget::Watch { .. } => None,
        };
        Self {
            revision: None,
            generation: cursor.map(|c| c.generation),
            last: cursor.map_or(0, |c| c.last_event_seq),
            pending: BTreeSet::new(),
            target,
        }
    }
    pub fn applied(&mut self, stamp: TimelineEventStamp) -> bool {
        let SubscriptionTarget::CursorStream { resume_cursor, .. } = &mut self.target else {
            return false;
        };
        let seq = stamp.event_seq().get();
        if self.generation != Some(stamp.generation()) || !self.pending.contains(&seq) {
            return false;
        }
        self.pending = self.pending.split_off(&(seq + 1));
        *resume_cursor = Some(StreamResumeCursor {
            generation: stamp.generation(),
            last_event_seq: seq,
        });
        true
    }
    pub(crate) fn accept(&mut self, frame: &ServerFrame) -> Result<bool, ()> {
        match (&mut self.target, frame) {
            (
                SubscriptionTarget::Watch { topic },
                ServerFrame::WatchUpdate {
                    revision, state, ..
                },
            ) => {
                let actual = match state {
                    WatchState::HostStatus(_) => WatchTopic::HostStatus,
                    WatchState::PairedDevices(_) => WatchTopic::PairedDevices,
                    WatchState::SessionsSummary(_) => WatchTopic::SessionsSummary,
                    WatchState::AttentionDigest(_) => WatchTopic::AttentionDigest,
                };
                if actual != *topic {
                    return Err(());
                }
                if self.revision.is_some_and(|r| r >= *revision) {
                    return Ok(false);
                }
                self.revision = Some(*revision);
            }
            (
                SubscriptionTarget::CursorStream { resume_cursor, .. },
                ServerFrame::StreamReset { generation, .. },
            ) => {
                *resume_cursor = None;
                self.generation = Some(*generation);
                self.last = 0;
                self.pending.clear();
            }
            (
                SubscriptionTarget::CursorStream { stream_id, .. },
                ServerFrame::StreamDelta { frame, .. },
            ) => {
                if frame.stream_id != *stream_id {
                    return Err(());
                }
                let g = frame.stamp.generation();
                if self.generation.is_some_and(|old| old != g) {
                    return Ok(false);
                }
                let seq = frame.stamp.event_seq().get();
                if seq <= self.last {
                    return Ok(false);
                }
                self.generation = Some(g);
                self.last = seq;
                self.pending.insert(seq);
            }
            _ => return Err(()),
        }
        Ok(true)
    }
}

/// 调用方选择的每连接历史编号上限，按 UTF-8 文本字节计量。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IdentifierBudget {
    pub max_count: Option<usize>,
    pub max_bytes: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IdentifierUsage {
    pub count: usize,
    pub bytes: usize,
}

impl IdentifierUsage {
    pub(crate) fn add(self, id: &str, budget: IdentifierBudget) -> Result<Self, crate::Error> {
        let count = self
            .count
            .checked_add(1)
            .ok_or(crate::Error::BudgetExceeded)?;
        let bytes = self
            .bytes
            .checked_add(id.len())
            .ok_or(crate::Error::BudgetExceeded)?;
        if budget.max_count.is_some_and(|max| count > max)
            || budget.max_bytes.is_some_and(|max| bytes > max)
        {
            return Err(crate::Error::BudgetExceeded);
        }
        Ok(Self { count, bytes })
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub budget: IdentifierBudget,
    pub usage: IdentifierUsage,
    pub requests: BTreeSet<String>,
    pub active: BTreeMap<String, Intent>,
    pub used_subscriptions: BTreeSet<String>,
    pub used_requests: BTreeSet<String>,
}
impl State {
    pub fn route(&mut self, frame: &ServerFrame) -> Result<bool, ()> {
        match frame {
            ServerFrame::CommandResult { request_id, .. } => Ok(self.requests.remove(request_id)),
            ServerFrame::WatchUpdate {
                subscription_id, ..
            }
            | ServerFrame::StreamReset {
                subscription_id, ..
            }
            | ServerFrame::StreamDelta {
                subscription_id, ..
            } => self
                .active
                .get_mut(subscription_id)
                .map_or(Ok(false), |i| i.accept(frame)),
            ServerFrame::SubscriptionClosed {
                subscription_id, ..
            }
            | ServerFrame::SubscriptionRejected {
                subscription_id, ..
            }
            | ServerFrame::StreamLagged {
                subscription_id, ..
            } => {
                if matches!(frame, ServerFrame::StreamLagged { .. })
                    && self
                        .active
                        .get(subscription_id)
                        .is_some_and(|i| matches!(i.target, SubscriptionTarget::Watch { .. }))
                {
                    return Err(());
                }
                Ok(self.active.remove(subscription_id).is_some())
            }
            ServerFrame::Welcome { .. } | ServerFrame::Goodbye { .. } => Err(()),
        }
    }
}
