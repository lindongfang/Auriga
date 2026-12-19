//! 每个活动连接最多两个固定边界。游标仅描述服务端选择的复合键。
use super::{AdapterBackend, HostSnapshotReadAdapter, stored_item_to_history};
use crate::ports::snapshot::{HistoryError as Error, SnapshotReadSource};
use auriga_protocol::{
    HISTORY_PAGE_ITEMS, HistoryDetailParams, HistoryDetailResult, HistoryField as Field,
    HistoryFieldRef, HistoryScopeRange, HistoryStatus as Status, MAX_CONTROL_FRAME_BYTES,
    SessionHistoryPageParams as Params, SessionHistoryPageResult as Page,
    TimelineHistoryItem as Item, TimelineItemKind as Kind, TurnPageDirectionWire as Direction,
};
use auriga_transcript_store::{
    StoredTimelineItem, TranscriptStore,
    store::view::{Position, ReadView},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

type Owner = Weak<()>;
pub(super) fn groups() -> Arc<Mutex<VecDeque<Group>>> {
    let groups: Arc<Mutex<VecDeque<Group>>> = Arc::default();
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let weak = Arc::downgrade(&groups);
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let Some(pool) = weak.upgrade() else { break };
                if let Ok(mut pool) = pool.try_lock() {
                    pool.retain(|g| {
                        g.created.elapsed() < Duration::from_secs(30) && g.owner.strong_count() > 0
                    });
                }
            }
        });
    }
    groups
}
struct Cursor {
    token: String,
    scope: Option<String>,
    forward: bool,
    start: Position,
    split: bool,
}
pub(super) struct Group {
    id: String,
    owner: Owner,
    created: Instant,
    view: ReadView,
    ranges: Option<Vec<HistoryScopeRange>>,
    positions: VecDeque<Cursor>,
    finished: Vec<Option<String>>,
}
fn token() -> Result<String, Error> {
    let random = || auriga_platform::random::generate_host_boot_id().map_err(|_| Error::Restart);
    Ok(format!("{:016x}{:016x}", random()?, random()?))
}
fn direction(p: &Params) -> Direction {
    p.direction.unwrap_or(if p.subagent_session_id.is_some() {
        Direction::ForwardFromFirst
    } else {
        Direction::BackwardFromLatest
    })
}
fn new_group(store: &TranscriptStore, owner: &Owner, p: &Params) -> Result<Option<Group>, Error> {
    let Some(view) = store
        .history_view(&p.session_id)
        .map_err(|_| Error::Restart)?
    else {
        return Ok(None);
    };
    if p.generation.is_some_and(|g| g != view.generation) {
        return Err(Error::Restart);
    }
    if !view.gap && p.target_seq.is_some_and(|target| view.boundary < target) {
        return Err(Error::Pending);
    }
    let ranges = if let Some(after) = p.recovery_after_seq {
        let scopes = p.expanded_scopes.as_deref().unwrap_or_default();
        if scopes.len() > 128 {
            return Err(Error::Limit);
        }
        let mut ranges = vec![view.required(None, after).map_err(|_| Error::Restart)?];
        for scope in scopes {
            if ranges
                .iter()
                .any(|r| r.subagent_session_id.as_ref() == Some(scope))
            {
                return Err(Error::Invalid);
            }
            ranges.push(
                view.required(Some(scope), after)
                    .map_err(|_| Error::Restart)?,
            );
        }
        Some(ranges)
    } else {
        None
    };
    Ok(Some(Group {
        id: token()?,
        owner: owner.clone(),
        created: Instant::now(),
        view,
        ranges,
        positions: VecDeque::new(),
        finished: Vec::new(),
    }))
}
fn size(value: &impl serde::Serialize) -> Result<usize, Error> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(b.len());
            if self.0 > MAX_CONTROL_FRAME_BYTES {
                return Err(std::io::ErrorKind::FileTooLarge.into());
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut out = Counter(0);
    serde_json::to_writer(&mut out, value).map_err(|_| Error::Limit)?;
    Ok(out.0)
}
fn field_ref(field: Field, rev: &str, len: u64, status: Status) -> HistoryFieldRef {
    HistoryFieldRef {
        field,
        revision: rev.to_owned(),
        status,
        raw_bytes: Some(len),
        discarded_bytes: None,
        discarded_from: None,
        discarded_through: None,
    }
}
fn preview(text: &mut String) {
    text.truncate(text.floor_char_boundary(1024.min(text.len())));
}
fn project(mut item: StoredTimelineItem) -> Result<Item, Error> {
    let rev = item.revision();
    let mut refs = Vec::new();
    if item.payload_blob_id.is_some()
        || item.text.len() > 4096
        || item.compacted_at_ms.is_some()
        || item.truncated_bytes > 0
    {
        let field = if item.kind == Kind::ReasoningBlock {
            Field::Reasoning
        } else {
            Field::Message
        };
        let status = if item.compacted_at_ms.is_some() {
            Status::Compacted
        } else if item.truncated_bytes > 0 {
            Status::Truncated
        } else {
            Status::Available
        };
        // 行内完整正文没有外置对象长度。截取预览前按实际 UTF-8 字节计量。
        let raw_bytes = if item.payload_blob_id.is_none() && status == Status::Available {
            item.text.len() as u64
        } else {
            item.payload_raw_bytes
        };
        let mut meta = field_ref(field, &rev, raw_bytes, status);
        meta.discarded_bytes = (item.truncated_bytes > 0).then_some(item.truncated_bytes);
        refs.push(meta);
        preview(&mut item.text);
    }
    if let Some(d) = item.display.as_mut() {
        for (field, value, loss) in [
            (Field::ToolInput, &mut d.input, d.input_loss.as_ref()),
            (Field::ToolOutput, &mut d.output, d.output_loss.as_ref()),
        ] {
            if let Some(v) = value
                && (v.len() > 4096 || loss.is_some())
            {
                let mut meta = loss
                    .cloned()
                    .unwrap_or_else(|| field_ref(field, &rev, v.len() as u64, Status::Available));
                meta.revision.clone_from(&rev);
                refs.push(meta);
                preview(v);
            }
        }
    }
    if let Some(diff) = item.file_diff.as_mut() {
        let mut status = Status::Available;
        for file in &mut diff.files {
            if file.truncated && file.diff_blob_id.is_none() {
                status = Status::SourceMissing;
            }
            preview(&mut file.preview);
            file.truncated |= (file.preview.len() as u64) < file.byte_len;
        }
        refs.push(field_ref(
            Field::DiffText,
            &rev,
            diff.total_raw_bytes,
            status,
        ));
    }
    let mut wire = stored_item_to_history(item.generation, item).map_err(|_| Error::Restart)?;
    wire.details = (!refs.is_empty()).then_some(refs);
    Ok(wire)
}
impl Group {
    fn cursor(&self, p: &Params, forward: bool) -> Result<(Position, bool), Error> {
        if p.session_id != self.view.root
            || p.generation.is_some_and(|g| g != self.view.generation)
            || p.recovery_id.as_ref().is_some_and(|id| id != &self.id)
        {
            return Err(Error::Invalid);
        }
        if let Some(key) = &p.continuation {
            let c = self
                .positions
                .iter()
                .find(|c| &c.token == key)
                .ok_or(Error::Restart)?;
            if c.scope != p.subagent_session_id || c.forward != forward {
                return Err(Error::Invalid);
            }
            return Ok((c.start, c.split));
        }
        Ok((
            if forward {
                (p.cursor_turn.unwrap_or_default(), 0)
            } else {
                (p.cursor_turn.unwrap_or(u32::MAX), i64::MAX)
            },
            false,
        ))
    }
    fn header(&self, p: &Params) -> Page {
        Page {
            session_id: self.view.root.clone(),
            generation: Some(self.view.generation),
            subagent_session_id: p.subagent_session_id.clone(),
            items: vec![],
            next_cursor_turn: None,
            persisted_watermark_seq: self.view.boundary,
            has_write_gap: self.view.gap,
            boundary_seq: Some(self.view.boundary),
            recovery_id: self.ranges.as_ref().map(|_| self.id.clone()),
            required_scopes: self.ranges.clone(),
            first_turn: None,
            last_turn: None,
            first_turn_complete: Some(true),
            last_turn_complete: Some(true),
            next_continuation: None,
        }
    }
    fn page(&mut self, p: &Params) -> Result<Page, Error> {
        let forward = direction(p) == Direction::ForwardFromFirst;
        let (start, split) = self.cursor(p, forward)?;
        if self.ranges.is_some()
            && (forward != p.subagent_session_id.is_some()
                || p.continuation.is_some() && p.recovery_id.as_ref() != Some(&self.id))
        {
            return Err(Error::Invalid);
        }
        let mut page = self.header(p);
        let range = if let Some(ranges) = &self.ranges {
            let r = ranges
                .iter()
                .find(|r| r.subagent_session_id == p.subagent_session_id)
                .ok_or(Error::Invalid)?;
            let Some(range) = r.required_from_turn.zip(r.required_through_turn) else {
                return Ok(page);
            };
            range
        } else {
            (0, u32::MAX)
        };
        let mut used = size(&page)?.saturating_add(2048);
        let mut turns = 0;
        let mut failure = None;
        let next = self
            .view
            .scan(
                p.subagent_session_id.as_deref(),
                forward,
                start,
                range,
                |item| {
                    if page.items.len() == HISTORY_PAGE_ITEMS {
                        return false;
                    }
                    if page
                        .items
                        .last()
                        .is_none_or(|v| v.turn_index != item.turn_index)
                    {
                        turns += 1;
                    }
                    if turns > p.turn_limit() {
                        return false;
                    }
                    let value = match project(item) {
                        Ok(v) => v,
                        Err(e) => {
                            failure = Some(e);
                            return false;
                        }
                    };
                    let Ok(bytes) = size(&value) else {
                        return false;
                    };
                    used = used.saturating_add(bytes + 1);
                    if used > MAX_CONTROL_FRAME_BYTES {
                        return false;
                    }
                    page.items.push(value);
                    true
                },
            )
            .map_err(|_| Error::Restart)?;
        if let Some(e) = failure {
            return Err(e);
        }
        let mut incomplete = false;
        if let Some(pos) = next {
            let last = page.items.last().ok_or(Error::Limit)?;
            incomplete = last.turn_index == pos.0;
            if !incomplete {
                page.next_cursor_turn = Some(pos.0);
            }
            if incomplete || self.ranges.is_some() || split {
                let key = token()?;
                if self.positions.len() >= 256 {
                    self.positions.pop_front();
                }
                self.positions.push_back(Cursor {
                    token: key.clone(),
                    scope: p.subagent_session_id.clone(),
                    forward,
                    start: pos,
                    split: incomplete,
                });
                page.next_continuation = Some(key);
            }
        }
        if !forward {
            page.items.reverse();
        }
        page.first_turn = page.items.first().map(|v| v.turn_index);
        page.last_turn = page.items.last().map(|v| v.turn_index);
        page.first_turn_complete = Some(if forward { !split } else { !incomplete });
        page.last_turn_complete = Some(if forward { !incomplete } else { !split });
        if size(&page)? > MAX_CONTROL_FRAME_BYTES - 1024 {
            return Err(Error::Limit);
        }
        Ok(page)
    }
}

impl HostSnapshotReadAdapter {
    pub(super) fn bounded(&self, owner: &Owner, p: &Params) -> Result<Page, Error> {
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(Error::Restart);
        };
        if owner.strong_count() == 0 {
            return Err(Error::Denied);
        }
        if !p.valid_position() {
            return Err(Error::Invalid);
        }
        let mut groups = self.groups.lock().map_err(|_| Error::Restart)?;
        groups.retain(|g| {
            g.created.elapsed() < Duration::from_secs(30) && g.owner.strong_count() > 0
        });
        if store.history_pressure() {
            groups.clear();
        }
        let key = p.continuation.as_ref().or(p.recovery_id.as_ref());
        let mut group = if let Some(key) = key {
            let index = groups
                .iter()
                .position(|g| &g.id == key || g.positions.iter().any(|c| &c.token == key))
                .ok_or(Error::Restart)?;
            if !groups[index].owner.ptr_eq(owner) {
                return Err(Error::Denied);
            }
            groups.remove(index).ok_or(Error::Restart)?
        } else {
            let Some(group) = new_group(store, owner, p)? else {
                if p.target_seq.is_some() {
                    return Err(Error::Pending);
                }
                if p.generation.is_some() {
                    return Err(Error::Restart);
                }
                return self
                    .query_history_page(
                        &p.session_id,
                        None,
                        p.subagent_session_id.as_deref(),
                        direction(p),
                        p.cursor_turn,
                        p.turn_limit(),
                    )
                    .map_err(|_| Error::Restart);
            };
            group
        };
        if group.view.released() {
            groups.push_back(group);
            return Err(Error::Restart);
        }
        let result = group.page(p);
        if let Ok(page) = &result
            && page.next_continuation.is_none()
            && !group.finished.contains(&p.subagent_session_id)
        {
            group.finished.push(p.subagent_session_id.clone());
            if group
                .ranges
                .as_ref()
                .is_none_or(|ranges| ranges.len() == group.finished.len())
            {
                group.view.release();
            }
        }
        if group.ranges.is_some() || !group.positions.is_empty() {
            // 已完成组只保留短时交付凭据，不能挤占仍需续读的快照。
            let completed = group.view.released();
            let same_class = |g: &&Group| g.view.released() == completed;
            if groups
                .iter()
                .filter(same_class)
                .filter(|g| g.owner.ptr_eq(owner))
                .count()
                >= 2
                && let Some(i) = groups
                    .iter()
                    .position(|g| same_class(&g) && g.owner.ptr_eq(owner))
            {
                groups.remove(i);
            }
            if groups.iter().filter(same_class).count() >= 16
                && let Some(i) = groups.iter().position(|g| same_class(&g))
            {
                groups.remove(i);
            }
            groups.push_back(group);
        }
        drop(groups);
        let mut page = result?;
        let latest = store
            .recovery_snapshot(&p.session_id)
            .map_err(|_| Error::Restart)?
            .watermark
            .ok_or(Error::Restart)?;
        if Some(latest.generation) != page.generation {
            return Err(Error::Restart);
        }
        page.has_write_gap |= latest.has_write_gap;
        Ok(page)
    }
    /// 只在本适配器下一次取段后、打开复验快照前运行一次。
    #[cfg(feature = "test-support")]
    pub fn before_next_detail_check(&self, hook: impl FnOnce() + Send + 'static) {
        if let Ok(mut slot) = self.before_detail_check.lock() {
            *slot = Some(Box::new(hook));
        }
    }

    pub(super) fn read_detail(
        &self,
        owner: &Owner,
        p: &HistoryDetailParams,
    ) -> Result<HistoryDetailResult, Error> {
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(Error::Restart);
        };
        if owner.strong_count() == 0 {
            return Err(Error::Denied);
        }
        let current = || {
            store
                .history_view(&p.session_id)
                .map_err(|_| Error::Restart)?
                .ok_or(Error::Restart)
        };
        let view = current()?;
        let pending = view.pending_detail(p).map_err(|_| Error::Restart)?;
        #[cfg(feature = "test-support")]
        {
            let hook = self
                .before_detail_check
                .lock()
                .map_err(|_| Error::Restart)?
                .take();
            if let Some(hook) = hook {
                hook();
            }
        }
        let latest = current()?;
        let (bytes, next_offset, status) = pending.confirm(&latest).map_err(|_| Error::Restart)?;
        if owner.strong_count() == 0 {
            return Err(Error::Denied);
        }
        Ok(HistoryDetailResult {
            data_base64: STANDARD.encode(bytes),
            status: if view.gap { Status::WriteGap } else { status },
            next_offset,
        })
    }
}

impl HostSnapshotReadAdapter {
    pub(super) fn verify(
        &self,
        owner: &Owner,
        command: &auriga_protocol::CommandPayload,
        result: &mut auriga_protocol::CommandResponse,
    ) -> Result<(), Error> {
        use auriga_protocol::{CommandPayload as C, CommandResponse as R};
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(Error::Restart);
        };
        if owner.strong_count() == 0 {
            return Err(Error::Denied);
        }
        match (command, result) {
            (C::SessionHistoryPage(p), R::SessionHistoryPage(page)) => {
                let key = page
                    .recovery_id
                    .as_ref()
                    .or(page.next_continuation.as_ref())
                    .or(p.continuation.as_ref());
                if let Some(key) = key {
                    let groups = self.groups.lock().map_err(|_| Error::Restart)?;
                    let group = groups
                        .iter()
                        .find(|g| &g.id == key || g.positions.iter().any(|v| &v.token == key))
                        .ok_or(Error::Restart)?;
                    if !group.owner.ptr_eq(owner) {
                        return Err(Error::Denied);
                    }
                    if group.created.elapsed() >= Duration::from_secs(30) {
                        return Err(Error::Restart);
                    }
                }
                let latest = store
                    .recovery_snapshot(&p.session_id)
                    .map_err(|_| Error::Restart)?
                    .watermark;
                if latest.map(|v| v.generation) != page.generation {
                    return Err(Error::Restart);
                }
                page.has_write_gap |= latest.is_some_and(|v| v.has_write_gap);
            }
            (C::SessionSubagentsList(p), R::SessionSubagentsList(list)) => {
                let latest = store
                    .recovery_snapshot(&p.session_id)
                    .map_err(|_| Error::Restart)?
                    .watermark;
                if latest.map(|v| v.generation) != list.generation {
                    return Err(Error::Restart);
                }
            }
            (C::HistoryDetail(p), R::HistoryDetail(detail)) => {
                let current = self.read_detail(owner, p)?;
                if &current != detail {
                    return Err(Error::Restart);
                }
            }
            _ => return Err(Error::Invalid),
        }
        Ok(())
    }
}
