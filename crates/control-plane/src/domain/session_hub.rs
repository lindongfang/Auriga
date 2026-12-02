//! 整棵主子会话树共享 `SessionActor` 的统一事件定序器、运行期监督中枢与有界回放环。

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, CursorStreamFrame, DeltaMergeMode, MAX_SAFE_TIMELINE_SEQ,
    SessionCreatedResult, SessionPromptAcceptedResult, StreamLaggedNotice, StreamResumeCursor,
    TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::ports::control_store::{ControlStore, SessionRecord, WorkspaceRecord};
use crate::ports::harness::{
    HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
};
use crate::ports::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWatermark,
    SnapshotWriteSink,
};

/// 人工交互主会话连续无活动自动卸载底层进程的默认阈值（1 小时，`0` 表示关闭自动空闲卸载）。
pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 60 * 60;

/// 单个主会话共享输入队列的默认最大等待槽位数。
pub const MAX_QUEUED_INPUTS_PER_SESSION: usize = 3;

/// 单根会话内存回放环默认最大缓存帧数。
pub const DEFAULT_REPLAY_RING_CAPACITY: usize = 512;

/// 单根会话内存回放环默认最大字节数（2 MiB）。
pub const DEFAULT_REPLAY_RING_MAX_BYTES: usize = 2 * 1024 * 1024;

/// 单个 `SessionActor` 有界控制邮箱容量。
const SESSION_ACTOR_MAILBOX_CAPACITY: usize = 64;

/// 控制面同步存储桥接 `spawn_blocking` 的超时保护窗口。
const STORE_BRIDGE_TIMEOUT: Duration = Duration::from_secs(5);

/// 由宿主配置文件解析并注入控制面监督者的会话运行期策略（见 ADR-0017）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionResourcePolicy {
    /// 人工交互主会话连续无活动自动卸载阈值（秒，`0` 表示不自动卸载）。
    pub idle_reclaim_seconds: u64,
    /// 单个活跃主会话允许排队的待发送输入槽位数（至少为 1）。
    pub max_queued_inputs_per_session: usize,
}

impl SessionResourcePolicy {
    /// 返回架构规格定义的标准默认会话运行期策略。
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            idle_reclaim_seconds: DEFAULT_IDLE_RECLAIM_SECONDS,
            max_queued_inputs_per_session: MAX_QUEUED_INPUTS_PER_SESSION,
        }
    }

    /// 归一化配置值，确保输入队列容量至少为 1。
    #[must_use]
    pub const fn sanitized(self) -> Self {
        Self {
            idle_reclaim_seconds: self.idle_reclaim_seconds,
            max_queued_inputs_per_session: if self.max_queued_inputs_per_session == 0 {
                1
            } else {
                self.max_queued_inputs_per_session
            },
        }
    }
}

impl Default for SessionResourcePolicy {
    fn default() -> Self {
        Self::standard()
    }
}

/// 会话接入统一事件定序器可能返回的错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SequencerError {
    /// 按稳定条目键原位更新时传入了空键字符串。
    EmptyItemKey,
    /// 事件序号达到跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`），或宿主代际计数耗尽。
    CounterOverflow,
}

impl fmt::Display for SequencerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyItemKey => f.write_str("原位更新稳定条目键不得为空字符串"),
            Self::CounterOverflow => write!(
                f,
                "会话时间线事件序号超出跨语言安全上限 ({MAX_SAFE_TIMELINE_SEQ}) 或宿主代际计数耗尽"
            ),
        }
    }
}

impl std::error::Error for SequencerError {}

const fn checked_next_safe_nonzero(current: u64) -> Result<NonZeroU64, SequencerError> {
    if current >= MAX_SAFE_TIMELINE_SEQ {
        return Err(SequencerError::CounterOverflow);
    }
    match NonZeroU64::new(current + 1) {
        Some(nz) => Ok(nz),
        None => Err(SequencerError::CounterOverflow),
    }
}

/// 宿主级时间线代际分配器（全部 `SessionActor` 共享，单次运行内全局单调）。
#[derive(Debug)]
pub struct TimelineGenerationAllocator {
    host_boot_id: u64,
    next_counter: AtomicU64,
}

impl TimelineGenerationAllocator {
    /// 以本次宿主启动标识创建分配器（计数从 1 开始）。
    #[must_use]
    pub const fn new(host_boot_id: u64) -> Self {
        Self {
            host_boot_id,
            next_counter: AtomicU64::new(1),
        }
    }

    /// 分配一个本次运行内从未使用过的新代际。
    ///
    /// # Errors
    ///
    /// 运行期计数耗尽（`u64` 溢出）时返回 [`SequencerError::CounterOverflow`]。
    pub fn allocate(&self) -> Result<TimelineGeneration, SequencerError> {
        self.next_counter
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map(|counter| TimelineGeneration::new(self.host_boot_id, counter))
            .map_err(|_| SequencerError::CounterOverflow)
    }
}

/// 从展示快照恢复依据重建定序器的结果。
#[derive(Debug)]
pub struct SequencerRecovery {
    /// 已对齐代际与水位的唯一事件定序器实例。
    pub sequencer: SessionEventSequencer,
    /// 是否沿用了快照中的原代际续接（`false` 表示已分配新代际，客户端旧游标将收到换代重置）。
    pub resumed: bool,
}

/// 主子会话树共享 `SessionActor` 独占的唯一事件定序器（不可克隆）。
#[derive(Debug)]
pub struct SessionEventSequencer {
    generation: TimelineGeneration,
    last_event_seq: u64,
    anchor_by_key: HashMap<Box<str>, NonZeroU64>,
}

impl SessionEventSequencer {
    /// 结合展示快照水位与会话级脏状态恢复定序器。
    ///
    /// # Errors
    ///
    /// 需要分配新代际而宿主代际计数耗尽时返回 [`SequencerError::CounterOverflow`]。
    pub fn recover(
        recovery: SnapshotRecoveryState,
        allocator: &TimelineGenerationAllocator,
    ) -> Result<SequencerRecovery, SequencerError> {
        if recovery.dirty == SessionDirtyState::Clean
            && let Some(wm) = recovery.watermark
            && !wm.has_write_gap()
            && wm.last_event_seq() <= MAX_SAFE_TIMELINE_SEQ
        {
            return Ok(SequencerRecovery {
                sequencer: Self {
                    generation: wm.generation(),
                    last_event_seq: wm.last_event_seq(),
                    anchor_by_key: HashMap::new(),
                },
                resumed: true,
            });
        }

        Ok(SequencerRecovery {
            sequencer: Self {
                generation: allocator.allocate()?,
                last_event_seq: 0,
                anchor_by_key: HashMap::new(),
            },
            resumed: false,
        })
    }

    /// 当标准重放发现外部 CLI 改写原生历史并重建快照时，切换到新代际、重置序号并清空旧代条目锚点表。
    ///
    /// # Errors
    ///
    /// 宿主代际计数耗尽时返回 [`SequencerError::CounterOverflow`]。
    pub fn advance_generation(
        &mut self,
        allocator: &TimelineGenerationAllocator,
    ) -> Result<TimelineGeneration, SequencerError> {
        let next_gen = allocator.allocate()?;
        self.generation = next_gen;
        self.last_event_seq = 0;
        self.anchor_by_key.clear();
        Ok(next_gen)
    }

    /// 为无需后续原位更新的独立时间线条目分配新锚点编号（`anchor_seq == event_seq`）。
    ///
    /// # Errors
    ///
    /// 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
    pub fn assign_new_anchor(&mut self) -> Result<TimelineEventStamp, SequencerError> {
        let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
        let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
            .map_err(|_| SequencerError::CounterOverflow)?;
        self.last_event_seq = next_seq.get();
        Ok(stamp)
    }

    /// 按稳定条目键分配首次锚点或原位更新编号。
    ///
    /// # Errors
    ///
    /// - 当 `item_key` 为空字符串时返回 [`SequencerError::EmptyItemKey`]；
    /// - 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
    pub fn upsert_keyed_item(
        &mut self,
        item_key: &str,
    ) -> Result<TimelineEventStamp, SequencerError> {
        if item_key.is_empty() {
            return Err(SequencerError::EmptyItemKey);
        }
        let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
        if let Some(&existing_anchor) = self.anchor_by_key.get(item_key) {
            let stamp =
                TimelineEventStamp::try_in_place_update(self.generation, next_seq, existing_anchor)
                    .map_err(|_| SequencerError::CounterOverflow)?;
            self.last_event_seq = next_seq.get();
            Ok(stamp)
        } else {
            let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
                .map_err(|_| SequencerError::CounterOverflow)?;
            self.last_event_seq = next_seq.get();
            self.anchor_by_key.insert(item_key.into(), next_seq);
            Ok(stamp)
        }
    }

    /// 返回当前时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回当前定序器的连续水位快照。
    #[must_use]
    pub const fn current_watermark(&self) -> SnapshotWatermark {
        SnapshotWatermark::continuous(self.generation, self.last_event_seq)
    }
}

/// 单根会话向已挂接订阅者推送的内部实时流事件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionStreamEvent {
    /// 时间线发生换代，客户端须重置当前代际缓冲。
    Reset(TimelineGeneration),
    /// 有序时间线增量帧。
    Delta(CursorStreamFrame<TimelineDelta>),
    /// 订阅游标落后或下游接收阻塞，触发流滞后降级。
    Lagged(StreamLaggedNotice),
}

/// 已成功挂接单根会话增量流的订阅消费端句柄。
pub struct CursorSubscription {
    /// 当前会话定序器代际。
    pub generation: TimelineGeneration,
    /// 流事件异步接收端。
    pub events: mpsc::Receiver<SessionStreamEvent>,
}

enum ActorCommand {
    Prompt {
        text: String,
        reply: oneshot::Sender<Result<SessionPromptAcceptedResult, ContractErrorCategory>>,
    },
    Cancel {
        reply: oneshot::Sender<Result<(), ContractErrorCategory>>,
    },
    Subscribe {
        resume_cursor: Option<StreamResumeCursor>,
        reply: oneshot::Sender<Result<CursorSubscription, ContractErrorCategory>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
struct SessionActorHandle {
    tx: mpsc::Sender<ActorCommand>,
    join: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl SessionActorHandle {
    async fn prompt(
        &self,
        text: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Prompt {
                text,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        reply_rx
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    async fn cancel(&self) -> Result<(), ContractErrorCategory> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Cancel { reply: reply_tx })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        reply_rx
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    async fn subscribe(
        &self,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ContractErrorCategory> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Subscribe {
                resume_cursor,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        reply_rx
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    async fn shutdown(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::Shutdown { reply: reply_tx })
            .await
            .is_ok()
        {
            let _ = tokio::time::timeout(Duration::from_secs(10), reply_rx).await;
        }
        let handle = self.join.lock().ok().and_then(|mut g| g.take());
        if let Some(h) = handle {
            let _ = h.await;
        }
    }
}

struct ReplayRing {
    frames: VecDeque<CursorStreamFrame<TimelineDelta>>,
    max_frames: usize,
    max_bytes: usize,
    total_bytes: usize,
}

impl ReplayRing {
    fn new(max_frames: usize, max_bytes: usize) -> Self {
        Self {
            frames: VecDeque::with_capacity(max_frames.min(1024)),
            max_frames: max_frames.max(1),
            max_bytes: max_bytes.max(128),
            total_bytes: 0,
        }
    }

    fn frame_bytes(frame: &CursorStreamFrame<TimelineDelta>) -> usize {
        frame.delta.item_key.len() + frame.delta.text_delta.as_ref().map_or(0, String::len) + 64
    }

    fn push(&mut self, frame: CursorStreamFrame<TimelineDelta>) {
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

struct ActorContext {
    session_id: String,
    workspace_path: String,
    harness_id: String,
    native_session_id: Option<String>,
    sequencer: SessionEventSequencer,
    replay_ring: ReplayRing,
    next_sub_id: u64,
    subscribers: HashMap<u64, mpsc::Sender<SessionStreamEvent>>,
    harness: Option<Arc<dyn HarnessSessionHandle>>,
    harness_events: Option<mpsc::Receiver<HarnessStreamEvent>>,
    active_run_id: Option<String>,
    max_queued_inputs: usize,
    queued_prompts: VecDeque<(String, String)>,
    next_run_seq: u64,
    turn_index: u32,
    prompt_seq: u64,
    is_dirty: bool,
    control_store: Arc<dyn ControlStore>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    harness_port: Arc<dyn HarnessPort>,
}

impl ActorContext {
    fn emit_delta(
        &mut self,
        item_key: Option<&str>,
        delta: TimelineDelta,
        merge_mode: DeltaMergeMode,
    ) {
        let stamp = match item_key {
            Some(key) if !key.is_empty() => self.sequencer.upsert_keyed_item(key),
            _ => self.sequencer.assign_new_anchor(),
        };
        let Ok(stamp) = stamp else {
            return;
        };

        self.snapshot_sink
            .append_delta(&self.session_id, stamp, merge_mode, delta.clone());

        let frame = CursorStreamFrame {
            stream_id: self.session_id.clone(),
            stamp,
            merge_mode,
            coalesced: false,
            delta,
        };
        self.replay_ring.push(frame.clone());
        self.broadcast_event(&SessionStreamEvent::Delta(frame));
    }

    fn broadcast_event(&mut self, event: &SessionStreamEvent) {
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

    fn handle_subscribe(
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
                        .try_send(SessionStreamEvent::Delta(frame.clone()))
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
                            .try_send(SessionStreamEvent::Delta(frame.clone()))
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
                    .try_send(SessionStreamEvent::Delta(frame.clone()))
                    .is_err()
                {
                    attach_live = false;
                    break;
                }
            }
        }

        if attach_live {
            self.next_sub_id = self.next_sub_id.wrapping_add(1);
            self.subscribers.insert(self.next_sub_id, tx);
        }

        CursorSubscription {
            generation: current_gen,
            events: rx,
        }
    }

    async fn ensure_harness_ready(
        &mut self,
    ) -> Result<Arc<dyn HarnessSessionHandle>, ContractErrorCategory> {
        if let Some(existing) = &self.harness {
            return Ok(Arc::clone(existing));
        }

        let spec = HarnessLaunchSpec {
            harness_id: self.harness_id.clone(),
            workspace_path: self.workspace_path.clone(),
        };
        let opened = if let Some(native_id) = &self.native_session_id {
            self.harness_port
                .resume_session(spec, native_id.clone())
                .await?
        } else {
            self.harness_port.start_session(spec).await?
        };

        if let Some(new_native_id) = opened.native_session_id {
            self.native_session_id = Some(new_native_id.clone());
            let store = Arc::clone(&self.control_store);
            let sid = self.session_id.clone();
            let now_ms = current_unix_ms();
            let bind_fut = tokio::task::spawn_blocking(move || {
                store.bind_native_session_id(&sid, &new_native_id, now_ms)
            });
            let joined = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bind_fut)
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            if let Err(err) = joined {
                let _ = opened.handle.shutdown().await;
                return Err(ContractErrorCategory::from(&err));
            }
        }

        let handle = Arc::clone(&opened.handle);
        self.harness = Some(opened.handle);
        self.harness_events = Some(opened.events);
        Ok(handle)
    }

    async fn handle_prompt(
        &mut self,
        text: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        if text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if self.active_run_id.is_some() {
            if self.queued_prompts.len() >= self.max_queued_inputs {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.next_run_seq = self.next_run_seq.wrapping_add(1);
            let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
            self.queued_prompts.push_back((run_id.clone(), text));
            return Ok(SessionPromptAcceptedResult {
                session_id: self.session_id.clone(),
                run_id,
            });
        }

        self.next_run_seq = self.next_run_seq.wrapping_add(1);
        let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
        self.dispatch_prompt_now(&run_id, text).await?;

        Ok(SessionPromptAcceptedResult {
            session_id: self.session_id.clone(),
            run_id,
        })
    }

    async fn dispatch_prompt_now(
        &mut self,
        run_id: &str,
        text: String,
    ) -> Result<(), ContractErrorCategory> {
        if !self.is_dirty {
            self.snapshot_sink.mark_session_active(&self.session_id);
            self.is_dirty = true;
        }

        let handle = self.ensure_harness_ready().await?;

        self.prompt_seq = self.prompt_seq.wrapping_add(1);
        let user_item_key = format!("user_{}", self.prompt_seq);
        let turn_index = self.turn_index;

        self.emit_delta(
            Some(&user_item_key),
            TimelineDelta {
                item_key: user_item_key.clone(),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(text.clone()),
            },
            DeltaMergeMode::Replace,
        );

        self.active_run_id = Some(run_id.to_owned());
        if let Err(err) = handle.prompt(&text).await {
            self.active_run_id = None;
            return Err(err);
        }
        Ok(())
    }

    async fn handle_cancel(&mut self) -> Result<(), ContractErrorCategory> {
        self.queued_prompts.clear();
        let Some(handle) = &self.harness else {
            return Ok(());
        };
        handle.cancel().await
    }

    async fn handle_harness_event(&mut self, event: HarnessStreamEvent) {
        let turn_index = self.turn_index;
        match event {
            HarnessStreamEvent::Delta {
                item_key,
                kind,
                is_complete,
                merge_mode,
                text_delta,
            } => {
                let scoped_key = format!("t{turn_index}:{item_key}");
                self.emit_delta(
                    Some(&scoped_key),
                    TimelineDelta {
                        item_key: scoped_key.clone(),
                        kind,
                        turn_index,
                        is_complete,
                        text_delta,
                    },
                    merge_mode,
                );
            }
            HarnessStreamEvent::TurnFinished { stop_reason } => {
                let end_key = format!("t{turn_index}:turn_end");
                self.emit_delta(
                    Some(&end_key),
                    TimelineDelta {
                        item_key: end_key.clone(),
                        kind: TimelineItemKind::AssistantMessage,
                        turn_index,
                        is_complete: true,
                        text_delta: if stop_reason == "cancelled" {
                            Some(String::new())
                        } else {
                            None
                        },
                    },
                    DeltaMergeMode::Append,
                );
                self.active_run_id = None;
                self.turn_index = self.turn_index.saturating_add(1);
                if let Some((next_run_id, next_text)) = self.queued_prompts.pop_front() {
                    if let Err(cat) = self.dispatch_prompt_now(&next_run_id, next_text).await {
                        self.emit_failed_delta(cat, "派发排队提示词失败".to_owned());
                    }
                } else if self.is_dirty {
                    self.snapshot_sink.flush_session_clean(&self.session_id);
                    self.is_dirty = false;
                }
            }
            HarnessStreamEvent::Failed { category, message } => {
                self.queued_prompts.clear();
                self.emit_failed_delta(category, message);
                self.harness = None;
                self.harness_events = None;
            }
        }
    }

    fn emit_failed_delta(&mut self, _category: ContractErrorCategory, message: String) {
        let turn_index = self.turn_index;
        let err_key = format!("t{turn_index}:error");
        self.emit_delta(
            Some(&err_key),
            TimelineDelta {
                item_key: err_key.clone(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index,
                is_complete: true,
                text_delta: Some(message),
            },
            DeltaMergeMode::Replace,
        );
        self.active_run_id = None;
    }

    async fn handle_shutdown(&mut self) {
        self.queued_prompts.clear();
        if let Some(handle) = self.harness.take() {
            let _ = handle.shutdown().await;
        }
        self.harness_events = None;
        self.active_run_id = None;
        if self.is_dirty {
            self.snapshot_sink.flush_session_clean(&self.session_id);
            self.is_dirty = false;
        }
        self.subscribers.clear();
    }
}

async fn run_session_actor(
    mut ctx: ActorContext,
    mut rx: mpsc::Receiver<ActorCommand>,
    cancel: CancellationToken,
) {
    loop {
        let has_events = ctx.harness_events.is_some();
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                ctx.handle_shutdown().await;
                break;
            }
            cmd = rx.recv() => {
                let Some(cmd) = cmd else {
                    ctx.handle_shutdown().await;
                    break;
                };
                match cmd {
                    ActorCommand::Prompt { text, reply } => {
                        let res = ctx.handle_prompt(text).await;
                        let _ = reply.send(res);
                    }
                    ActorCommand::Cancel { reply } => {
                        let res = ctx.handle_cancel().await;
                        let _ = reply.send(res);
                    }
                    ActorCommand::Subscribe { resume_cursor, reply } => {
                        let sub = ctx.handle_subscribe(resume_cursor);
                        let _ = reply.send(Ok(sub));
                    }
                    ActorCommand::Shutdown { reply } => {
                        ctx.handle_shutdown().await;
                        let _ = reply.send(());
                        break;
                    }
                }
            }
            ev = async {
                match ctx.harness_events.as_mut() {
                    Some(events) => events.recv().await,
                    None => std::future::pending::<Option<HarnessStreamEvent>>().await,
                }
            }, if has_events => {
                if let Some(event) = ev {
                    ctx.handle_harness_event(event).await;
                } else {
                    ctx.harness_events = None;
                    if ctx.active_run_id.is_some() {
                        ctx.handle_harness_event(HarnessStreamEvent::Failed {
                            category: ContractErrorCategory::InternalUnavailable,
                            message: "下行 Harness 连接意外关闭".to_owned(),
                        }).await;
                    }
                }
            }
        }
    }
}

/// 监督并按需恢复全部单根活跃会话 `SessionActor` 的控制面运行时中枢。
pub struct SessionHub {
    allocator: Arc<TimelineGenerationAllocator>,
    policy: SessionResourcePolicy,
    replay_ring_capacity: usize,
    replay_ring_max_bytes: usize,
    control_store: Arc<dyn ControlStore>,
    snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    harness_port: Arc<dyn HarnessPort>,
    next_session_seq: AtomicU64,
    actors: tokio::sync::Mutex<HashMap<String, SessionActorHandle>>,
    shutdown_token: CancellationToken,
}

impl SessionHub {
    /// 构造会话监督中枢。
    #[must_use]
    pub fn new(
        host_boot_id: u64,
        policy: SessionResourcePolicy,
        replay_ring_capacity: usize,
        control_store: Arc<dyn ControlStore>,
        snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
        snapshot_sink: Arc<dyn SnapshotWriteSink>,
        harness_port: Arc<dyn HarnessPort>,
    ) -> Self {
        Self {
            allocator: Arc::new(TimelineGenerationAllocator::new(host_boot_id)),
            policy: policy.sanitized(),
            replay_ring_capacity: replay_ring_capacity.max(1),
            replay_ring_max_bytes: DEFAULT_REPLAY_RING_MAX_BYTES,
            control_store,
            snapshot_recovery,
            snapshot_sink,
            harness_port,
            next_session_seq: AtomicU64::new(1),
            actors: tokio::sync::Mutex::new(HashMap::new()),
            shutdown_token: CancellationToken::new(),
        }
    }

    /// 返回监督器配置的会话策略。
    #[must_use]
    pub const fn policy(&self) -> SessionResourcePolicy {
        self.policy
    }

    /// 返回当前已装配并常驻内存的活跃会话数量。
    pub async fn active_session_count(&self) -> u32 {
        let guard = self.actors.lock().await;
        u32::try_from(guard.len()).unwrap_or(u32::MAX)
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录，同时分配首个时间线代际与监督 `SessionActor`。
    ///
    /// # Errors
    ///
    /// 参数空白、存储不可用或代际计数耗尽时返回 [`ContractErrorCategory`]。
    pub async fn create_session(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        if workspace_path.trim().is_empty() || harness_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let seq = self.next_session_seq.fetch_add(1, Ordering::Relaxed);
        let now_ms = current_unix_ms();
        let workspace_id = format!("ws_{:016x}", fnv1a_64(workspace_path.as_bytes()));
        let session_id = format!("sess_{}_{seq}", self.allocator.host_boot_id);
        let ws_record = WorkspaceRecord {
            workspace_id: workspace_id.clone(),
            canonical_path: workspace_path.clone(),
            display_name: workspace_path.clone(),
            created_at_ms: now_ms,
        };
        let sess_record = SessionRecord {
            session_id: session_id.clone(),
            workspace_id,
            harness_id: harness_id.clone(),
            native_session_id: None,
            title,
            archived: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };

        let store = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(move || {
            store.register_workspace(ws_record)?;
            store.create_session(sess_record)
        });
        let stored = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        let handle = self.ensure_actor_for_record(stored, workspace_path).await?;
        let sub = handle.subscribe(None).await?;
        Ok(SessionCreatedResult {
            session_id,
            generation: sub.generation,
        })
    }

    /// 向指定主会话派发用户输入提示词。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数非法或下行驱动失败时返回 [`ContractErrorCategory`]。
    pub async fn prompt_session(
        &self,
        session_id: &str,
        text: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        handle.prompt(text).await
    }

    /// 请求取消指定主会话当前运行中任务。
    ///
    /// # Errors
    ///
    /// 会话不存在或内部通信故障时返回 [`ContractErrorCategory`]。
    pub async fn cancel_session(&self, session_id: &str) -> Result<(), ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        handle.cancel().await
    }

    /// 订阅指定主会话的时间线 `CursorStream`。
    ///
    /// # Errors
    ///
    /// 会话不存在或内部通信故障时返回 [`ContractErrorCategory`]。
    pub async fn subscribe_session(
        &self,
        session_id: &str,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        handle.subscribe(resume_cursor).await
    }

    /// 显式卸载指定空闲会话（从内存监督表移除，停机或测试构造干净冷会话恢复场景）。
    pub async fn unload_session(&self, session_id: &str) {
        let removed = {
            let mut guard = self.actors.lock().await;
            guard.remove(session_id)
        };
        if let Some(handle) = removed {
            handle.shutdown().await;
        }
    }

    /// 收敛全部活跃 `SessionActor` 并等待底层受管进程组全部回收完成。
    pub async fn shutdown_all(&self) {
        self.shutdown_token.cancel();
        let handles: Vec<SessionActorHandle> = {
            let mut guard = self.actors.lock().await;
            guard.drain().map(|(_, h)| h).collect()
        };
        for handle in handles {
            handle.shutdown().await;
        }
    }

    async fn get_or_recover_actor(
        &self,
        session_id: &str,
    ) -> Result<SessionActorHandle, ContractErrorCategory> {
        if session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        {
            let guard = self.actors.lock().await;
            if let Some(handle) = guard.get(session_id) {
                return Ok(handle.clone());
            }
        }

        let store = Arc::clone(&self.control_store);
        let sid = session_id.to_owned();
        let bridge = tokio::task::spawn_blocking(
            move || -> Result<Option<(SessionRecord, String)>, ContractErrorCategory> {
                let session = store
                    .get_session(&sid)
                    .map_err(|err| ContractErrorCategory::from(&err))?;
                let Some(session) = session else {
                    return Ok(None);
                };
                let ws = store
                    .get_workspace(&session.workspace_id)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                    .ok_or(ContractErrorCategory::InternalUnavailable)?;
                Ok(Some((session, ws.canonical_path)))
            },
        );
        let loaded = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

        let Some((record, workspace_path)) = loaded else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        self.ensure_actor_for_record(record, workspace_path).await
    }

    async fn ensure_actor_for_record(
        &self,
        record: SessionRecord,
        workspace_path: String,
    ) -> Result<SessionActorHandle, ContractErrorCategory> {
        let mut guard = self.actors.lock().await;
        if let Some(existing) = guard.get(&record.session_id) {
            return Ok(existing.clone());
        }

        let recovery_src = Arc::clone(&self.snapshot_recovery);
        let sid_for_recovery = record.session_id.clone();
        let recovery_state =
            tokio::task::spawn_blocking(move || recovery_src.recovery_state(&sid_for_recovery))
                .await
                .unwrap_or_else(|_| SnapshotRecoveryState::unavailable());

        let recovered = SessionEventSequencer::recover(recovery_state, &self.allocator)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;

        let (tx, rx) = mpsc::channel(SESSION_ACTOR_MAILBOX_CAPACITY);
        let ctx = ActorContext {
            session_id: record.session_id.clone(),
            workspace_path,
            harness_id: record.harness_id,
            native_session_id: record.native_session_id,
            sequencer: recovered.sequencer,
            replay_ring: ReplayRing::new(self.replay_ring_capacity, self.replay_ring_max_bytes),
            next_sub_id: 0,
            subscribers: HashMap::new(),
            harness: None,
            harness_events: None,
            active_run_id: None,
            max_queued_inputs: self.policy.max_queued_inputs_per_session,
            queued_prompts: VecDeque::new(),
            next_run_seq: 0,
            turn_index: 0,
            prompt_seq: 0,
            is_dirty: false,
            control_store: Arc::clone(&self.control_store),
            snapshot_sink: Arc::clone(&self.snapshot_sink),
            harness_port: Arc::clone(&self.harness_port),
        };
        let child_cancel = self.shutdown_token.child_token();
        let join = tokio::spawn(run_session_actor(ctx, rx, child_cancel));
        let handle = SessionActorHandle {
            tx,
            join: Arc::new(Mutex::new(Some(join))),
        };
        guard.insert(record.session_id, handle.clone());
        drop(guard);
        Ok(handle)
    }
}

fn current_unix_ms() -> i64 {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

const fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut idx = 0;
    while idx < bytes.len() {
        hash ^= bytes[idx] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        idx += 1;
    }
    hash
}
