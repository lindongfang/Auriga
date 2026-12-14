use super::{
    ActorContext, CursorStreamFrame, CursorSubscription, DeltaMergeMode, HarnessNativeLifecycle,
    SessionStreamEvent, StreamLaggedNotice, StreamResumeCursor, TimelineDelta, VecDeque,
    current_unix_ms, mpsc,
};

pub(super) struct ReplayRing {
    frames: VecDeque<CursorStreamFrame<TimelineDelta>>,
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

    pub(super) fn push(&mut self, frame: CursorStreamFrame<TimelineDelta>) {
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
        self.replay_ring.push(frame.clone());
        self.broadcast_event(&SessionStreamEvent::Delta(Box::new(frame)));
    }

    pub(super) fn broadcast_event(&mut self, event: &SessionStreamEvent) {
        let mut drop_ids = Vec::new();
        for (&sub_id, tx) in &self.subscribers {
            match tx.try_send(event.clone()) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_) | mpsc::error::TrySendError::Closed(_)) => {
                    drop_ids.push(sub_id);
                }
            }
        }
        for sub_id in drop_ids {
            self.subscribers.remove(&sub_id);
        }
    }

    pub(super) fn handle_subscribe(
        &mut self,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> CursorSubscription {
        let current_gen = self.sequencer.generation();
        let current_seq = self.sequencer.current_watermark().last_event_seq();
        let resumable_floor = self.replay_ring.resumable_floor(current_seq);

        let (tx, rx) = mpsc::channel(256);
        let mut attach_live = true;

        if let Some(cursor) = resume_cursor {
            if cursor.generation != current_gen {
                let _ = tx.try_send(SessionStreamEvent::Reset(current_gen));
                for frame in &self.replay_ring.frames {
                    if tx
                        .try_send(SessionStreamEvent::Delta(Box::new(frame.clone())))
                        .is_err()
                    {
                        attach_live = false;
                        break;
                    }
                }
            } else if cursor.last_event_seq >= current_seq {
                // 已处于最新水位，直接挂入实时流。
            } else if cursor.last_event_seq >= resumable_floor {
                for frame in &self.replay_ring.frames {
                    if frame.stamp.event_seq().get() > cursor.last_event_seq
                        && tx
                            .try_send(SessionStreamEvent::Delta(Box::new(frame.clone())))
                            .is_err()
                    {
                        attach_live = false;
                        break;
                    }
                }
            } else {
                let _ = tx.try_send(SessionStreamEvent::Lagged(StreamLaggedNotice {
                    generation: current_gen,
                    watermark_event_seq: current_seq,
                }));
                attach_live = false;
            }
        } else {
            for frame in &self.replay_ring.frames {
                if tx
                    .try_send(SessionStreamEvent::Delta(Box::new(frame.clone())))
                    .is_err()
                {
                    attach_live = false;
                    break;
                }
            }
        }

        self.subscribers.retain(|_, tx| !tx.is_closed());
        if attach_live {
            self.next_sub_id = self.next_sub_id.wrapping_add(1);
            self.subscribers.insert(self.next_sub_id, tx);
        }
        if self.native_lifecycle == HarnessNativeLifecycle::SessionProcess {
            self.touch_activity();
        }

        CursorSubscription {
            generation: current_gen,
            events: rx,
        }
    }
}
