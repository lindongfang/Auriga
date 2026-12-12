//! 协议中立的子 Agent 路由登记、发布屏障与去重查询内核构件。
//!
//! 通过泛型扩展字段 `M` 保持标准 ACP 与原生多路复用方言各自的元数据，
//! 统一收口并发读写锁管理、防重复插入与发布状态广播原语。

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use auriga_control_plane::ports::harness::HarnessStreamEvent;
use tokio::sync::watch;

/// 单个子 Agent 路由登记条目（含上行发布屏障与方言专属元数据 `M`）。
#[derive(Clone)]
pub(crate) struct SubagentPublicationEntry<M> {
    /// 上行委派事件发布就绪广播通道（仅在主泵把委派事件放入上行事件流后置 `true`）。
    pub published: watch::Sender<bool>,
    /// 方言专属元数据（如标准 parent ID 或终态去重标记）。
    pub meta: M,
}

/// 并发安全的子 Agent 登记去重表。
#[derive(Clone)]
pub(crate) struct SubagentRegistry<M> {
    entries: Arc<RwLock<BTreeMap<String, SubagentPublicationEntry<M>>>>,
}

impl<M> Default for SubagentRegistry<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M> SubagentRegistry<M> {
    /// 创建空的子 Agent 登记表。
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            entries: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }

    /// 检查给定子 Agent ID 是否已在本根会话树登记。
    #[must_use]
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.entries
            .read()
            .is_ok_and(|guard| guard.contains_key(id))
    }

    /// 订阅目标子 Agent 委派事件的发布就绪信号。
    #[must_use]
    pub(crate) fn publication_receiver(&self, id: &str) -> Option<watch::Receiver<bool>> {
        self.publication_sender(id).map(|sender| sender.subscribe())
    }

    /// 获取目标子 Agent 委派事件的发布发送端（供上行主泵标为就绪）。
    #[must_use]
    pub(crate) fn publication_sender(&self, id: &str) -> Option<watch::Sender<bool>> {
        Some(self.entries.read().ok()?.get(id)?.published.clone())
    }

    /// Open the publication barrier only after the event has entered the stream.
    pub(crate) async fn publish_event(
        &self,
        event: HarnessStreamEvent,
        enqueue: impl AsyncFnOnce(HarnessStreamEvent) -> bool,
    ) -> bool {
        let publication = match &event {
            HarnessStreamEvent::SubagentDelegated {
                subagent_session_id,
                ..
            } => self.publication_sender(subagent_session_id),
            _ => None,
        };
        let sent = enqueue(event).await;
        if sent && let Some(published) = publication {
            published.send_replace(true);
        }
        sent
    }

    /// 以只读回调检视目标子 Agent 的方言专属元数据。
    #[must_use]
    pub(crate) fn inspect_meta<R>(&self, id: &str, f: impl FnOnce(&M) -> R) -> Option<R> {
        let guard = self.entries.read().ok()?;
        guard.get(id).map(|entry| f(&entry.meta))
    }

    /// 在通过合法性校验（如非自指、非跨树）后，幂等登记新子 Agent；若写锁受污染则返回 `false`。
    pub(crate) fn insert_if_absent_with_guard(
        &self,
        child_id: String,
        guard_check: impl FnOnce(&BTreeMap<String, SubagentPublicationEntry<M>>) -> bool,
        build_meta: impl FnOnce() -> M,
    ) -> bool {
        let Ok(mut guard) = self.entries.write() else {
            return false;
        };
        if guard.contains_key(&child_id) || !guard_check(&guard) {
            return false;
        }
        guard.insert(
            child_id,
            SubagentPublicationEntry {
                published: watch::Sender::new(false),
                meta: build_meta(),
            },
        );
        true
    }

    /// 仅供单元测试核验当前已登记的子 Agent 数量。
    #[cfg(test)]
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.entries.read().map_or(0, |guard| guard.len())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[test]
    fn subagent_registry_deduplicates_and_tracks_publication_ready() {
        let reg = SubagentRegistry::new();
        assert!(reg.insert_if_absent_with_guard(
            "child-1".to_owned(),
            |_| true,
            || AtomicBool::new(false),
        ));
        // 二次同 ID 插入幂等拒绝，保留原通道与元数据
        assert!(!reg.insert_if_absent_with_guard(
            "child-1".to_owned(),
            |_| true,
            || AtomicBool::new(true),
        ));
        assert!(reg.contains("child-1"));
        let rx = reg.publication_receiver("child-1").expect("rx");
        assert!(!*rx.borrow());
        let tx = reg.publication_sender("child-1").expect("tx");
        let _ = tx.send(true);
        assert!(*rx.borrow());
        assert_eq!(
            reg.inspect_meta("child-1", |flag| !flag.swap(true, Ordering::AcqRel)),
            Some(true)
        );
        assert_eq!(
            reg.inspect_meta("child-1", |flag| flag.load(Ordering::Acquire)),
            Some(true)
        );
    }
}
