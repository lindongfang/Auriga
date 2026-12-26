use super::{
    ActorContext, Arc, CursorStreamFrame, CursorSubscription, DeltaMergeMode,
    HarnessNativeLifecycle, Mutex, SessionStreamEvent, StreamLaggedNotice, StreamResumeCursor,
    TimelineDelta, TimelineGeneration, VecDeque, current_unix_ms, mpsc, watch,
};

type Frame = CursorStreamFrame<TimelineDelta>;
const LIVE_CAPACITY: usize = 256;

// 控制状态只有一个槽位。换代直接置换邮箱，旧代积压不占用新代容量。
enum Control {
    Open,
    Reset(
        TimelineGeneration,
        Mutex<Option<mpsc::Receiver<Arc<Frame>>>>,
    ),
    Lagged(StreamLaggedNotice),
    Deleted,
}

pub(super) struct Subscriber {
    live: mpsc::Sender<Arc<Frame>>,
    control: watch::Sender<Control>,
}

impl Subscriber {
    pub(super) fn is_closed(&self) -> bool {
        self.control.is_closed()
    }

    pub(super) async fn closed(&self) {
        self.control.closed().await;
    }

    pub(super) fn deleted(self) {
        self.control.send_replace(Control::Deleted);
    }

    pub(super) fn reset(&mut self, generation: TimelineGeneration) {
        let (tx, rx) = mpsc::channel(LIVE_CAPACITY);
        self.control
            .send_replace(Control::Reset(generation, Mutex::new(Some(rx))));
        self.live = tx;
    }

    fn publish(&self, frame: &Arc<Frame>) -> bool {
        if self.is_closed() {
            return false;
        }
        match self.live.try_send(Arc::clone(frame)) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Closed(_)) => false,
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.control
                    .send_replace(Control::Lagged(StreamLaggedNotice {
                        generation: frame.stamp.generation(),
                        watermark_event_seq: frame.stamp.event_seq().get(),
                    }));
                false
            }
        }
    }
}

enum State {
    Receiving,
    LaggedAfterReset(StreamLaggedNotice),
    Ended,
}

/// 单个订阅独占消费端。快照只保存提交分界时的环内引用。
pub struct CursorEvents {
    initial_reset: Option<TimelineGeneration>,
    live_generation: TimelineGeneration,
    replay: VecDeque<Arc<Frame>>,
    live: mpsc::Receiver<Arc<Frame>>,
    control: watch::Receiver<Control>,
    state: State,
}

impl CursorEvents {
    /// 发送者已退出，可能还有留存帧或终止通知可读。
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.control.has_changed().is_err()
    }

    pub(crate) fn has_replay(&self) -> bool {
        self.initial_reset.is_some() || !self.replay.is_empty()
    }

    pub(crate) fn control_pending(&self) -> bool {
        self.control.borrow().has_changed()
    }

    fn take_control(&mut self) -> Option<SessionStreamEvent> {
        let update = self.control.borrow_and_update();
        if !update.has_changed() {
            return self.initial_reset.take().map(SessionStreamEvent::Reset);
        }
        self.replay.clear();
        let reset_pending = self.initial_reset.take().is_some();
        match &*update {
            Control::Open => None,
            Control::Reset(generation, next) => {
                // watch 只提供共享引用。仅本接收者取走新邮箱，执行体从不获取此锁。
                self.live = next
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()?;
                self.live_generation = *generation;
                Some(SessionStreamEvent::Reset(*generation))
            }
            Control::Lagged(notice)
                if reset_pending || notice.generation != self.live_generation =>
            {
                // 首次跨代或换代后还没取走新邮箱就已溢出，不能沿用旧代游标补新代缺口。
                self.state = State::LaggedAfterReset(*notice);
                Some(SessionStreamEvent::Reset(notice.generation))
            }
            Control::Lagged(notice) => {
                self.state = State::Ended;
                Some(SessionStreamEvent::Lagged(*notice))
            }
            Control::Deleted => {
                self.state = State::Ended;
                Some(SessionStreamEvent::Deleted)
            }
        }
    }

    /// 重置与终止优先于尚未交付的数据。正常源结束仍排空已接收的帧。
    pub async fn recv(&mut self) -> Option<SessionStreamEvent> {
        match self.state {
            State::Receiving => {}
            State::LaggedAfterReset(notice) => {
                self.state = State::Ended;
                return Some(SessionStreamEvent::Lagged(notice));
            }
            State::Ended => return None,
        }
        if let Some(event) = self.take_control() {
            return Some(event);
        }
        let frame = if let Some(frame) = self.replay.pop_front() {
            frame
        } else {
            // 换代会置换发送端，终止会移除发送端，都会唤醒旧邮箱的等待者。
            // 即使旧邮箱仍有排队帧，也须先确认它没有被新控制状态取代。
            let frame = self.live.recv().await;
            if let Some(event) = self.take_control() {
                return Some(event);
            }
            frame?
        };
        Some(SessionStreamEvent::Delta(Box::new(Arc::unwrap_or_clone(
            frame,
        ))))
    }
}

pub(super) struct ReplayRing {
    frames: VecDeque<Arc<Frame>>,
    max_frames: usize,
    max_bytes: usize,
    total_bytes: usize,
}

impl ReplayRing {
    pub(super) fn new(max_frames: usize, max_bytes: usize) -> Self {
        Self {
            frames: VecDeque::with_capacity(max_frames.min(1024)),
            max_frames: max_frames.max(1),
            max_bytes: max_bytes.max(128),
            total_bytes: 0,
        }
    }

    fn frame_bytes(frame: &CursorStreamFrame<TimelineDelta>) -> usize {
        let card_bytes = frame.delta.approval_card.as_ref().map_or(0, |c| {
            c.approval_id.len()
                + c.tool_name.len()
                + c.options
                    .iter()
                    .map(|o| o.raw_json.len() + 32)
                    .sum::<usize>()
        });
        let del_bytes = frame.delta.delegation.as_ref().map_or(0, |d| {
            d.delegation_id.len()
                + d.subagent_session_id.len()
                + d.parent_session_id.len()
                + d.title.len()
                + 32
        });
        let diff_bytes = frame.delta.file_diff.as_ref().map_or(0, |fd| {
            fd.item_id.len()
                + fd.files
                    .iter()
                    .map(|f| {
                        f.path.len()
                            + f.move_path.as_ref().map_or(0, String::len)
                            + f.preview.len()
                            + f.diff_blob_id.as_ref().map_or(0, String::len)
                            + 64
                    })
                    .sum::<usize>()
        });
        let usage_bytes = usize::from(frame.delta.turn_usage.is_some()) * 128;
        frame.delta.item_key.len()
            + frame.delta.text_delta.as_ref().map_or(0, String::len)
            + frame
                .delta
                .subagent_session_id
                .as_ref()
                .map_or(0, String::len)
            + card_bytes
            + del_bytes
            + diff_bytes
            + usage_bytes
            + 64
    }

    pub(super) fn clear(&mut self) {
        self.frames.clear();
        self.total_bytes = 0;
    }

    pub(super) fn push(&mut self, frame: Arc<Frame>) {
        let bytes = Self::frame_bytes(&frame);
        self.frames.push_back(frame);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        while self.frames.len() > 1
            && (self.frames.len() > self.max_frames || self.total_bytes > self.max_bytes)
        {
            if let Some(evicted) = self.frames.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(Self::frame_bytes(&evicted));
            }
        }
    }

    /// 计算内存回放环当前可无缺口续接的最小水位下界（永不下溢）。
    fn resumable_floor(&self, current_seq: u64) -> u64 {
        self.frames
            .front()
            .map_or(current_seq, |f| f.stamp.event_seq().get() - 1)
    }
}

impl ActorContext {
    pub(super) fn emit_delta(
        &mut self,
        item_key: Option<&str>,
        delta: TimelineDelta,
        merge_mode: DeltaMergeMode,
    ) {
        self.emit_with_notification(item_key, delta, merge_mode, None);
    }

    pub(super) fn emit_with_notification(
        &mut self,
        item_key: Option<&str>,
        delta: TimelineDelta,
        merge_mode: DeltaMergeMode,
        notification: Option<auriga_protocol::ExtensionKind>,
    ) {
        self.emit_projection(item_key, delta, merge_mode, notification, true);
    }
    pub(super) fn emit_projection(
        &mut self,
        item_key: Option<&str>,
        mut delta: TimelineDelta,
        merge_mode: DeltaMergeMode,
        notification: Option<auriga_protocol::ExtensionKind>,
        persist: bool,
    ) {
        let stamp = match item_key {
            Some(key) if !key.is_empty() => self.sequencer.upsert_keyed_item(key),
            _ => self.sequencer.assign_new_anchor(),
        };
        let Ok(stamp) = stamp else {
            return;
        };
        if let (Some(bus), Some(kind)) = (self.extensions.get(), notification) {
            self.publisher.publish(bus, &self.session_id, stamp, kind);
        }
        let anchor_seq = stamp.anchor_seq().get();
        let created_at_ms = match delta.created_at_ms {
            Some(ts) => *self.anchor_created_at_ms.entry(anchor_seq).or_insert(ts),
            None => *self
                .anchor_created_at_ms
                .entry(anchor_seq)
                .or_insert_with(current_unix_ms),
        };
        delta.created_at_ms = Some(created_at_ms);

        // 结构化工具正文仅投递至展示库，不能放大实时帧或留在回放环。
        let display = delta.display.take();
        if persist {
            let mut stored = delta.clone();
            stored.display = display;
            self.snapshot_sink.submit_execution(
                &self.session_id,
                self.active_run_id.as_deref(),
                stamp,
                merge_mode,
                stored,
            );
        }

        let frame = CursorStreamFrame {
            stream_id: self.session_id.clone(),
            stamp,
            merge_mode,
            coalesced: false,
            delta,
        };
        let frame = Arc::new(frame);
        self.replay_ring.push(frame.clone());
        self.subscribers.retain(|_, sub| sub.publish(&frame));
    }

    pub(super) fn handle_subscribe(
        &mut self,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> CursorSubscription {
        let current_gen = self.sequencer.generation();
        let current_seq = self.sequencer.current_watermark().last_event_seq();
        let resumable_floor = self.replay_ring.resumable_floor(current_seq);

        let (tx, live) = mpsc::channel(LIVE_CAPACITY);
        let (control, updates) = watch::channel(Control::Open);
        let reset = resume_cursor.is_some_and(|c| c.generation != current_gen);
        let after = resume_cursor.filter(|_| !reset).map(|c| c.last_event_seq);

        self.subscribers.retain(|_, sub| !sub.is_closed());
        let replay = if after.is_some_and(|seq| seq < resumable_floor) {
            control.send_replace(Control::Lagged(StreamLaggedNotice {
                generation: current_gen,
                watermark_event_seq: current_seq,
            }));
            VecDeque::new()
        } else {
            // 与登记实时接收者处于同一次执行体消息处理，不等待任何读者。
            let retained = self
                .replay_ring
                .frames
                .iter()
                .filter(|f| after.is_none_or(|seq| f.stamp.event_seq().get() > seq))
                .cloned()
                .collect();
            self.next_sub_id = self.next_sub_id.wrapping_add(1);
            self.subscribers
                .insert(self.next_sub_id, Subscriber { live: tx, control });
            retained
        };
        if self.native_lifecycle == HarnessNativeLifecycle::SessionProcess {
            self.touch_activity();
        }

        CursorSubscription {
            generation: current_gen,
            events: CursorEvents {
                initial_reset: reset.then_some(current_gen),
                live_generation: current_gen,
                replay,
                live,
                control: updates,
                state: State::Receiving,
            },
        }
    }
}
