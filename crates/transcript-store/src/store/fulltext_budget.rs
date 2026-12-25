//! In-flight byte ownership for the original process fields across both queues and writer.
use super::{TimelineItemKind, TranscriptDeltaEntry};
use std::{
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Concurrent original-text allocations, not a retention or detail-page limit.
pub(super) const DEFAULT_IN_FLIGHT_BYTES: usize = 32 * 1024 * 1024;
pub(super) struct Budget {
    used: AtomicUsize,
    max: usize,
}
struct Meter(usize, usize);
impl Meter {
    fn add(&mut self, n: usize) -> Option<()> {
        self.0 = self.0.checked_add(n)?;
        (self.0 <= self.1).then_some(())
    }
    fn s(&mut self, s: &String) -> Option<()> {
        self.add(s.capacity())
    }
    fn opt(&mut self, s: Option<&String>) -> Option<()> {
        if let Some(s) = s {
            self.s(s)?;
        }
        Some(())
    }
    fn list<T>(
        &mut self,
        v: &Vec<T>,
        mut f: impl FnMut(&mut Self, &T) -> Option<()>,
    ) -> Option<()> {
        self.add(v.capacity().checked_mul(size_of::<T>())?)?;
        for x in v {
            f(self, x)?;
        }
        Some(())
    }
}
impl Budget {
    pub(super) fn new(max: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            max,
        }
    }
    fn take(self: &Arc<Self>, bytes: usize) -> Option<Charge> {
        self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(bytes).filter(|new| *new <= self.max)
            })
            .ok()?;
        Some(Charge {
            source: Arc::clone(self),
            bytes,
        })
    }

    fn metadata(entry: &TranscriptDeltaEntry, remaining: usize) -> Option<usize> {
        let d = &entry.delta;
        let mut m = Meter(0, remaining);
        if let Some(x) = d.display.as_deref() {
            for s in [
                &x.format,
                &x.call_id,
                &x.category,
                &x.target,
                &x.status,
                &x.size_decimal,
                &x.fingerprint,
                &x.model,
                &x.effort,
            ] {
                m.opt(s.as_ref())?;
            }
            for s in [x.input_loss.as_ref(), x.output_loss.as_ref()]
                .into_iter()
                .flatten()
            {
                m.s(&s.revision)?;
            }
            for v in [x.files.as_ref(), x.failure_names.as_ref()]
                .into_iter()
                .flatten()
            {
                m.list(v, Meter::s)?;
            }
        }
        if let Some(x) = &d.file_diff {
            m.s(&x.item_id)?;
            m.list(&x.files, |m, f| {
                m.s(&f.path)?;
                m.opt(f.move_path.as_ref())?;
                m.s(&f.preview)?;
                m.opt(f.diff_blob_id.as_ref())
            })?;
        }
        if let Some(x) = &d.delegation {
            for s in [
                &x.delegation_id,
                &x.subagent_session_id,
                &x.parent_session_id,
                &x.title,
            ] {
                m.s(s)?;
            }
            m.opt(x.parent_tool_call_id.as_ref())?;
        }
        if let Some(x) = &d.approval_card {
            for s in [&x.approval_id, &x.tool_call_id, &x.tool_name] {
                m.s(s)?;
            }
            m.opt(x.selected_option_id.as_ref())?;
            m.opt(x.subagent_session_id.as_ref())?;
            m.list(&x.options, |m, v| {
                m.s(&v.option_id)?;
                m.s(&v.option_id_raw_json)?;
                m.s(&v.raw_json)?;
                m.opt(v.label.as_ref())?;
                m.opt(v.kind.as_ref())
            })?;
        }
        if let Some(x) = &d.plan_checklist {
            m.opt(x.title.as_ref())?;
            m.list(&x.items, |m, i| {
                m.s(&i.id)?;
                m.s(&i.text)
            })?;
        }
        if let Some(x) = &d.diagnostic_notice {
            m.s(&x.notice_id)?;
            m.opt(x.method.as_ref())?;
            m.s(&x.summary)?;
            m.opt(x.subagent_session_id.as_ref())?;
        }
        Self::measure_questions(&mut m, entry)?;
        Some(m.0)
    }
    fn measure_questions(m: &mut Meter, entry: &TranscriptDeltaEntry) -> Option<()> {
        if let Some(x) = &entry.delta.elicitation_card {
            m.s(&x.elicitation_id)?;
            m.opt(x.subagent_session_id.as_ref())?;
            m.list(&x.questions, |m, q| {
                m.s(&q.id)?;
                m.opt(q.short_stem.as_ref())?;
                m.s(&q.prompt)?;
                m.list(&q.options, |m, o| {
                    m.s(&o.id)?;
                    m.s(&o.label)?;
                    m.opt(o.description.as_ref())
                })
            })?;
            if let Some(a) = &x.submitted_answer {
                m.opt(a.custom_note.as_ref())?;
                m.list(&a.answers, |m, a| {
                    m.s(&a.question_id)?;
                    m.list(&a.selected_option_ids, Meter::s)
                })?;
            }
            if let Some(u) = &x.url_auth {
                for s in [
                    &u.scheme,
                    &u.display_origin,
                    &u.display_host,
                    &u.display_path,
                ] {
                    m.s(s)?;
                }
                m.opt(u.message.as_ref())?;
            }
        }
        Some(())
    }

    #[cfg(any(test, feature = "performance-probe"))]
    pub(super) fn usage(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }
    pub(super) fn reserve(self: &Arc<Self>, entry: &TranscriptDeltaEntry) -> Ticket {
        let frame = &entry.delta;
        if !matches!(
            frame.kind,
            TimelineItemKind::ToolCall | TimelineItemKind::Unknown
        ) {
            return Ticket::Other;
        }
        if frame
            .subagent_session_id
            .as_ref()
            .is_some_and(|s| s.trim().is_empty() || s.trim() != s)
        {
            return Ticket::Refused;
        }
        // Charge allocated capacity even when a short string retains a large allocation.
        let facts = frame.display.as_deref();
        // 队列自身由条目数封顶。另计原文和其他堆分配，仅在存在时计入盒装展示事实。
        let mut bytes = facts
            .map_or(0, size_of_val)
            .saturating_add(entry.root_session_id.capacity().saturating_mul(2))
            .saturating_add(frame.item_key.capacity());
        for s in [
            frame.subagent_session_id.as_ref(),
            frame.text_delta.as_ref(),
            facts.and_then(|f| f.input.as_ref()),
            facts.and_then(|f| f.output.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            bytes = bytes.saturating_add(s.capacity());
        }
        let Some(extra) = Self::metadata(entry, self.max.saturating_sub(bytes)) else {
            return Ticket::Refused;
        };
        // 等待复验的事件结构与展示字段各持有一份附加元数据。
        self.take(bytes.saturating_add(extra.saturating_mul(2)))
            .map_or(Ticket::Refused, Ticket::Reserved)
    }
}
pub(super) struct Charge {
    source: Arc<Budget>,
    bytes: usize,
}
impl Drop for Charge {
    fn drop(&mut self) {
        self.source.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}
pub(super) enum Ticket {
    Other,
    Reserved(Charge),
    Refused,
}
impl Ticket {
    pub(super) fn admitted(&self) -> bool {
        !matches!(self, Self::Refused)
    }
    pub(super) fn belongs_to(&self, budget: &Arc<Budget>) -> bool {
        match self {
            Self::Other => true,
            Self::Reserved(c) => Arc::ptr_eq(&c.source, budget),
            Self::Refused => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_budget_follows_owner_and_does_not_cross_instances() {
        let a = Arc::new(Budget::new(700_022));
        let b = Arc::new(Budget::new(700_022));
        let ticket = Ticket::Reserved(a.take(700_022).expect("fits"));
        assert!(ticket.belongs_to(&a));
        assert!(!ticket.belongs_to(&b));
        assert!(a.take(1).is_none());
        assert!(b.take(700_023).is_none());
        let moved = ticket;
        assert!(a.take(1).is_none());
        drop(moved);
        assert_eq!(a.used.load(Ordering::Acquire), 0);
        assert_eq!(a.usage(), 0);
        assert!(a.take(700_022).is_some());
    }
}
