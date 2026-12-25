//! 宿主侧展示快照库（`auriga-transcript-store`）到控制面恢复端口（`SnapshotRecoverySource`）的桥接适配器。
//!
//! 物理分置的 `transcript.db` 出现任何损坏、缺失或读取故障时，绝不阻塞主会话启动，
//! 保守降级返回 [`SnapshotRecoveryState::unavailable`] 以强制控制面分配全新时间线代际。

use crate::control_store::SqliteControlStore;
use auriga_control_store::recovery::RecoveryPoint;
use auriga_transcript_store::store::{FailureStage, Marker};
#[path = "snapshot_adapter/history.rs"]
mod history;
use std::collections::VecDeque;

use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::ports::snapshot::{
    RevertSnapshotResult, SessionDirtyState, SnapshotReadSource, SnapshotRecoverySource,
    SnapshotRecoveryState, SnapshotWatermark, SnapshotWriteSink,
};
use auriga_protocol::{
    ContractErrorCategory, DeltaMergeMode, SessionHistoryPageResult, SessionSubagentsListResult,
    SubagentIndexEntry, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineHistoryItem,
    TurnPageDirectionWire,
};
use auriga_transcript_store::{
    StoredTimelineItem, TranscriptDeltaEntry, TranscriptError, TranscriptStore, TurnPageDirection,
};

const SNAPSHOT_SINK_QUEUE_CAPACITY: usize = 2048;

/// 宿主展示快照恢复适配器：将 [`TranscriptStore`] 或只读故障安全映射为 [`SnapshotRecoveryState`]。
pub struct HostSnapshotRecoveryAdapter {
    backend: AdapterBackend,
    write_barrier: Option<Arc<HostSnapshotWriteAdapter>>,
}

enum AdapterBackend {
    Store(Arc<TranscriptStore>),
    /// 当启动期打开 `transcript.db` 已检测到损坏或不可用时，保留只读降级状态而无需阻塞控制面启动。
    Unavailable,
}

impl HostSnapshotRecoveryAdapter {
    /// 基于已打开的 [`TranscriptStore`] 构造恢复适配器。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub const fn new(store: Arc<TranscriptStore>) -> Self {
        Self {
            backend: AdapterBackend::Store(store),
            write_barrier: None,
        }
    }

    /// 构造绑定异步写队列排空屏障的恢复适配器，消除快速卸载与立即唤醒间误读残留脏标的竞态。
    #[must_use]
    pub const fn with_write_barrier(
        store: Arc<TranscriptStore>,
        write_adapter: Arc<HostSnapshotWriteAdapter>,
    ) -> Self {
        Self {
            backend: AdapterBackend::Store(store),
            write_barrier: Some(write_adapter),
        }
    }

    /// 构造处于降级不可用状态的恢复适配器（如 `transcript.db` 文件损坏无法打开时）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            backend: AdapterBackend::Unavailable,
            write_barrier: None,
        }
    }

    /// 根据打开 `TranscriptStore` 的结果直接构建恢复适配器：若打开失败则无阻塞降级为不可用状态。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn from_open_result(result: Result<TranscriptStore, TranscriptError>) -> Self {
        match result {
            Ok(store) => Self::new(Arc::new(store)),
            Err(_) => Self::unavailable(),
        }
    }
}

impl SnapshotRecoverySource for HostSnapshotRecoveryAdapter {
    fn recovery_state(&self, root_session_id: &str) -> SnapshotRecoveryState {
        let AdapterBackend::Store(store) = &self.backend else {
            return SnapshotRecoveryState::unavailable();
        };

        if let Some(write_adapter) = &self.write_barrier
            && !write_adapter.wait_queue_synced(Duration::from_secs(2))
        {
            return SnapshotRecoveryState::unavailable();
        }

        let Ok(snap) = store.recovery_snapshot(root_session_id) else {
            return SnapshotRecoveryState::unavailable();
        };

        let watermark = snap.watermark.map(|wm| {
            if wm.has_write_gap {
                SnapshotWatermark::with_write_gap_and_next_turn(
                    wm.generation,
                    wm.last_event_seq,
                    wm.next_turn_index,
                )
            } else {
                SnapshotWatermark::continuous_with_next_turn(
                    wm.generation,
                    wm.last_event_seq,
                    wm.next_turn_index,
                )
            }
        });

        let dirty = if snap.is_dirty {
            SessionDirtyState::DirtyUnclosed
        } else {
            SessionDirtyState::Clean
        };

        SnapshotRecoveryState { watermark, dirty }
    }
}

/// 宿主展示快照零进程只读分页与子 Agent 侧表适配器（实现 [`SnapshotReadSource`]）。
pub struct HostSnapshotReadAdapter {
    #[cfg(feature = "test-support")]
    pub(crate) before_delivery: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    #[cfg(feature = "test-support")]
    before_detail_check: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    backend: AdapterBackend,
    groups: Arc<Mutex<VecDeque<history::Group>>>,
}

impl HostSnapshotReadAdapter {
    #[cfg(feature = "test-support")]
    fn delivery_gate(&self) {
        let hook = self.before_delivery.lock().ok().and_then(|v| v.clone());
        if let Some(hook) = hook {
            hook();
        }
    }
    /// 基于已打开的 [`TranscriptStore`] 构造只读适配器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        Self {
            #[cfg(feature = "test-support")]
            before_delivery: Mutex::new(None),
            #[cfg(feature = "test-support")]
            before_detail_check: Mutex::new(None),
            groups: history::groups(),
            backend: AdapterBackend::Store(store),
        }
    }

    /// 构造处于降级不可用状态的只读适配器。
    #[must_use]
    pub fn unavailable() -> Self {
        Self {
            #[cfg(feature = "test-support")]
            before_delivery: Mutex::new(None),
            #[cfg(feature = "test-support")]
            before_detail_check: Mutex::new(None),
            groups: Arc::default(),
            backend: AdapterBackend::Unavailable,
        }
    }
}

fn map_transcript_read_error(err: &TranscriptError) -> ContractErrorCategory {
    match err {
        TranscriptError::InvalidArgument { .. } => ContractErrorCategory::InvalidRequest,
        _ => ContractErrorCategory::InternalUnavailable,
    }
}

fn stored_item_to_history(
    gen_val: TimelineGeneration,
    item: StoredTimelineItem,
) -> Result<TimelineHistoryItem, ContractErrorCategory> {
    let stamp = TimelineEventStamp::try_in_place_update(
        gen_val,
        std::num::NonZeroU64::new(item.event_seq).unwrap_or(std::num::NonZeroU64::MIN),
        std::num::NonZeroU64::new(item.anchor_seq).unwrap_or(std::num::NonZeroU64::MIN),
    )
    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    Ok(TimelineHistoryItem {
        display: item.display,
        details: None,
        stamp,
        turn_index: item.turn_index,
        item_key: item.item_key,
        kind: item.kind,
        merge_mode: item.merge_mode,
        is_complete: item.is_complete,
        text: item.text,
        subagent_session_id: item.subagent_session_id,
        delegation: item.delegation,
        approval_card: item.approval_card,
        file_diff: item.file_diff,
        turn_usage: item.turn_usage,
        compacted_at_ms: item.compacted_at_ms,
        created_at_ms: item.created_at_ms,
        payload_raw_bytes: (item.payload_raw_bytes > 0).then_some(item.payload_raw_bytes),
        prompt_status: item.prompt_status,
        plan_checklist: item.plan_checklist,
        elicitation_card: item.elicitation_card,
        diagnostic_notice: item.diagnostic_notice,
    })
}

impl SnapshotReadSource for HostSnapshotReadAdapter {
    fn validate_delivery(
        &self,
        owner: std::sync::Weak<()>,
        command: &auriga_protocol::CommandPayload,
        result: &mut auriga_protocol::CommandResponse,
    ) -> Result<(), crate::ports::snapshot::HistoryError> {
        self.verify(&owner, command, result)
    }

    fn bound_page(
        &self,
        owner: std::sync::Weak<()>,
        p: &auriga_protocol::SessionHistoryPageParams,
    ) -> Result<SessionHistoryPageResult, crate::ports::snapshot::HistoryError> {
        let result = self.bounded(&owner, p);
        #[cfg(feature = "test-support")]
        self.delivery_gate();
        result
    }
    fn detail(
        &self,
        owner: std::sync::Weak<()>,
        p: &auriga_protocol::HistoryDetailParams,
    ) -> Result<auriga_protocol::HistoryDetailResult, crate::ports::snapshot::HistoryError> {
        let result = self.read_detail(&owner, p);
        #[cfg(feature = "test-support")]
        self.delivery_gate();
        result
    }

    fn query_history_page(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        subagent_session_id: Option<&str>,
        direction: TurnPageDirectionWire,
        cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory> {
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        if root_session_id.trim().is_empty()
            || subagent_session_id.is_some_and(|s| s.trim().is_empty())
            || turns_per_page == 0
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let dir = match direction {
            TurnPageDirectionWire::ForwardFromFirst => TurnPageDirection::ForwardFromFirst,
            TurnPageDirectionWire::BackwardFromLatest => TurnPageDirection::BackwardFromLatest,
            TurnPageDirectionWire::Unknown => return Err(ContractErrorCategory::InvalidRequest),
        };
        let snap = store
            .recovery_snapshot(root_session_id)
            .map_err(|err| map_transcript_read_error(&err))?;
        let target_gen = generation.or_else(|| snap.watermark.map(|w| w.generation));
        let Some(gen_val) = target_gen else {
            return Ok(SessionHistoryPageResult {
                boundary_seq: Some(0),
                recovery_id: None,
                required_scopes: None,
                first_turn: None,
                last_turn: None,
                first_turn_complete: Some(true),
                last_turn_complete: Some(true),
                next_continuation: None,
                session_id: root_session_id.to_owned(),
                generation: None,
                subagent_session_id: subagent_session_id.map(str::to_owned),
                items: Vec::new(),
                next_cursor_turn: None,
                persisted_watermark_seq: 0,
                has_write_gap: false,
            });
        };

        let bounded_page_size = turns_per_page.clamp(1, 50);
        let page = store
            .query_turns_page_scoped(
                root_session_id,
                gen_val,
                subagent_session_id,
                dir,
                cursor_turn,
                bounded_page_size,
            )
            .map_err(|err| map_transcript_read_error(&err))?;
        let items: Vec<TimelineHistoryItem> = page
            .items
            .into_iter()
            .map(|item| stored_item_to_history(gen_val, item))
            .collect::<Result<Vec<_>, ContractErrorCategory>>()?;

        let (persisted_watermark_seq, has_write_gap) = match snap.watermark {
            Some(wm) if wm.generation == gen_val => (wm.last_event_seq, wm.has_write_gap),
            _ => (
                store
                    .query_turns_page_scoped(
                        root_session_id,
                        gen_val,
                        None,
                        TurnPageDirection::BackwardFromLatest,
                        None,
                        1,
                    )
                    .ok()
                    .and_then(|p| p.items.into_iter().map(|i| i.event_seq).max())
                    .unwrap_or(0),
                false,
            ),
        };
        Ok(SessionHistoryPageResult {
            boundary_seq: None,
            recovery_id: None,
            required_scopes: None,
            first_turn: None,
            last_turn: None,
            first_turn_complete: None,
            last_turn_complete: None,
            next_continuation: None,
            session_id: root_session_id.to_owned(),
            generation: Some(gen_val),
            subagent_session_id: subagent_session_id.map(str::to_owned),
            items,
            next_cursor_turn: page.next_cursor_turn,
            persisted_watermark_seq,
            has_write_gap,
        })
    }

    fn list_subagents(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        parent_session_id: Option<&str>,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory> {
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        if root_session_id.trim().is_empty()
            || parent_session_id.is_some_and(|s| s.trim().is_empty())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let snap = store
            .recovery_snapshot(root_session_id)
            .map_err(|err| map_transcript_read_error(&err))?;
        let target_gen = generation.or_else(|| snap.watermark.map(|w| w.generation));
        let Some(gen_val) = target_gen else {
            return Ok(SessionSubagentsListResult {
                session_id: root_session_id.to_owned(),
                generation: None,
                subagents: Vec::new(),
            });
        };
        let records = store
            .list_subagents(root_session_id, gen_val, parent_session_id)
            .map_err(|err| map_transcript_read_error(&err))?;
        let subagents = records
            .into_iter()
            .map(|r| SubagentIndexEntry {
                delegation_id: r.delegation_id,
                subagent_session_id: r.subagent_session_id,
                parent_session_id: r.parent_session_id,
                parent_anchor_seq: r.parent_anchor_seq,
                parent_turn_index: r.parent_turn_index,
                parent_tool_call_id: r.parent_tool_call_id,
                title: r.title,
                status: r.status,
                has_history: r.has_history,
            })
            .collect();
        Ok(SessionSubagentsListResult {
            session_id: root_session_id.to_owned(),
            generation: Some(gen_val),
            subagents,
        })
    }

    fn list_turn_anchors(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
    ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
        let AdapterBackend::Store(store) = &self.backend else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        store
            .list_turn_anchors(root_session_id, generation)
            .map_err(|err| map_transcript_read_error(&err))
    }
}

enum SnapshotWriteCmd {
    Register(Marker),
    MarkActive(String),
    AppendDelta(Box<auriga_transcript_store::store::QueuedDelta>),
    FlushClean(String, String, u64),
    FlushKeepDirty(String, SyncSender<Result<(), ContractErrorCategory>>),
    RecordTurnAnchor(String, TimelineGeneration, u32, String, u64),
    RevertSessionTurns(
        String,
        TimelineGeneration,
        u32,
        SyncSender<Result<RevertSnapshotResult, ContractErrorCategory>>,
    ),
    SyncBarrier(SyncSender<()>),
    DeleteSessionHard(String, SyncSender<Result<(), ContractErrorCategory>>),
    DrainAndShutdown(SyncSender<()>),
}

struct Execution {
    generation: String,
    run: String,
    last: u64,
    sealed: bool,
}
struct SinkQueueState {
    runs: std::collections::HashMap<String, Execution>,
    ops: VecDeque<SnapshotWriteCmd>,
    pending_deltas: usize,
    closed: bool,
}

impl SinkQueueState {
    fn can_control(&self) -> bool {
        !self.closed && self.ops.len().saturating_sub(self.pending_deltas) < 128
    }
}
type SharedSinkQueue = Arc<(Mutex<SinkQueueState>, Condvar)>;

/// 展示快照写队列同步屏障失败分类（脱敏静态枚举）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncBarrierFailure {
    /// 写队列状态锁损坏。
    QueueLockPoisoned,
    /// 写队列已进入关闭态。
    QueueClosed,
    /// 控制指令保留队列已满。
    ControlQueueFull,
    /// 后台转发线程刷盘失败或异常退出导致回执通道断开。
    FlushFailedDisconnected,
    /// 在指定超时时间内未收到刷盘完成回执。
    RecvTimeout,
}

/// 宿主展示快照非阻塞单序写入适配器（严格通过单一 FIFO 队列向 [`TranscriptStore`] 保序转发）。
///
/// 通过同一通道序列化 `mark_session_active`、`append_delta` 与 `flush_session_clean`，
/// 控制指令与增量使用同一个 FIFO，控制指令另有保留容量，普通队列满时原地拒绝并登记缺口，
/// 并在停机 Step 4 提供同步排空入口。
pub struct HostSnapshotWriteAdapter {
    errors: Option<tokio::sync::watch::Receiver<()>>,
    control: Option<Arc<SqliteControlStore>>,
    store: Option<Arc<TranscriptStore>>,
    queue: Option<SharedSinkQueue>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl HostSnapshotWriteAdapter {
    fn queue_clean(&self, root: &str, stamp: Option<(String, u64)>) -> bool {
        let Some(shared) = &self.queue else {
            return false;
        };
        let mut state = shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (generation, seq) = stamp
            .or_else(|| state.runs.get(root).map(|r| (r.generation.clone(), r.last)))
            .unwrap_or_default();
        if state.can_control() {
            state.ops.push_back(SnapshotWriteCmd::FlushClean(
                root.to_owned(),
                generation,
                seq,
            ));
            shared.1.notify_one();
            return true;
        }
        drop(state);
        if let Some(store) = &self.store {
            store.note_control_gap(root, generation, FailureStage::Clean, seq, None);
        }
        false
    }
    #[cfg(feature = "test-support")]
    /// 基于已打开的 [`TranscriptStore`] 启动单一 FIFO 保序转发线程并构建写入适配器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        Self::start(store, None)
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn await_registration_dispatch(&self, timeout: Duration) -> bool {
        self.queue.as_ref().is_some_and(|q| {
            let Ok(state) = q.0.lock() else { return false };
            q.1.wait_timeout_while(state, timeout, |state| {
                state
                    .ops
                    .iter()
                    .any(|cmd| matches!(cmd, SnapshotWriteCmd::Register(_)))
            })
            .is_ok_and(|(_, result)| !result.timed_out())
        })
    }
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn paired_for_test(store: Arc<TranscriptStore>, control: Arc<SqliteControlStore>) -> Self {
        Self::paired(store, control)
    }
    pub(crate) fn paired(store: Arc<TranscriptStore>, control: Arc<SqliteControlStore>) -> Self {
        if reconcile(&control, &store).is_err() {
            return Self::degraded(control);
        }
        Self::start(store, Some(control))
    }
    pub(crate) fn degraded(control: Arc<SqliteControlStore>) -> Self {
        let mut sink = Self::unavailable();
        sink.control = Some(control);
        sink
    }
    fn start(store: Arc<TranscriptStore>, control: Option<Arc<SqliteControlStore>>) -> Self {
        let (wake, errors) = tokio::sync::watch::channel(());
        store.on_failure(Arc::new(move || {
            wake.send_replace(());
        }));
        let worker_control = control.clone();
        let queue: SharedSinkQueue = Arc::new((
            Mutex::new(SinkQueueState {
                runs: std::collections::HashMap::new(),
                ops: VecDeque::with_capacity(256),
                pending_deltas: 0,
                closed: false,
            }),
            Condvar::new(),
        ));
        let worker_store = Arc::clone(&store);
        let worker_queue = Arc::clone(&queue);
        let handle = std::thread::Builder::new()
            .name("auriga-node-snapshot-sink".to_owned())
            .spawn(move || {
                let _monitor = SinkMonitor(&worker_queue);
                run_snapshot_sink_loop(&worker_store, &worker_queue, worker_control.as_deref());
            })
            .ok();
        if handle.is_none() {
            return control.map_or_else(Self::unavailable, Self::degraded);
        }
        Self {
            errors: Some(errors),
            control,
            store: Some(store),
            queue: Some(queue),
            worker: Mutex::new(handle),
        }
    }

    /// 构造处于降级不可用状态的写入适配器（对应 `transcript.db` 启动损坏时静默跳过落盘）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            errors: None,
            control: None,
            store: None,
            queue: None,
            worker: Mutex::new(None),
        }
    }

    /// 等待当前 FIFO 写队列中的全部在途操作处理完毕并落盘，失败时返回具体脱敏原因分类。
    ///
    /// # Errors
    /// 当队列锁异常、队列关闭、控制保留容量已满、底层刷盘失败断开或等待超时时返回 [`SyncBarrierFailure`]。
    pub fn wait_queue_synced_detailed(&self, timeout: Duration) -> Result<(), SyncBarrierFailure> {
        let Some(shared) = &self.queue else {
            return Ok(());
        };
        let started = std::time::Instant::now();
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let push_res = match lock.lock() {
            Ok(mut state) => {
                if state.closed {
                    Err(SyncBarrierFailure::QueueClosed)
                } else if !state.can_control() {
                    Err(SyncBarrierFailure::ControlQueueFull)
                } else {
                    state.ops.push_back(SnapshotWriteCmd::SyncBarrier(ack_tx));
                    cv.notify_one();
                    Ok(())
                }
            }
            Err(_) => Err(SyncBarrierFailure::QueueLockPoisoned),
        };
        if let Err(failure) = push_res {
            tracing::warn!(
                ?failure,
                elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "展示写队列同步屏障入队失败"
            );
            return Err(failure);
        }
        match ack_rx.recv_timeout(timeout) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let failure = SyncBarrierFailure::RecvTimeout;
                tracing::warn!(
                    ?failure,
                    elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                    "展示写队列同步屏障等待超时"
                );
                Err(failure)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let failure = SyncBarrierFailure::FlushFailedDisconnected;
                tracing::warn!(
                    ?failure,
                    elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "展示写队列同步屏障刷盘失败或通道断开"
                );
                Err(failure)
            }
        }
    }

    /// 等待当前 FIFO 写队列中的全部在途操作处理完毕并落盘（不向库写入任何新脏标记）。
    #[must_use]
    pub fn wait_queue_synced(&self, timeout: Duration) -> bool {
        self.wait_queue_synced_detailed(timeout).is_ok()
    }

    /// 阻塞等待 FIFO 队列内全部先发命令转发落盘，并有序回收内部转发线程（五步停机 Step 4 调用）。
    pub fn drain_and_shutdown(&self) {
        let _ = self.drain_timeout(Duration::from_secs(5));
    }
    /// # Errors
    /// 存在已接收未确认写入、超时或转发线程异常退出。
    pub fn drain_timeout(&self, timeout: Duration) -> Result<(), ContractErrorCategory> {
        if let Some(shared) = &self.queue {
            let (lock, cv) = &**shared;
            let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
            let pushed = if let Ok(mut state) = lock.lock() {
                if state.closed {
                    false
                } else {
                    state.closed = true;
                    state
                        .ops
                        .push_back(SnapshotWriteCmd::DrainAndShutdown(ack_tx));
                    cv.notify_one();
                    true
                }
            } else {
                false
            };
            if pushed && ack_rx.recv_timeout(timeout).is_err() {
                if let Some(store) = &self.store {
                    store.revoke_closes();
                }
                return Err(ContractErrorCategory::InternalUnavailable);
            }
        }
        if let Ok(mut guard) = self.worker.lock()
            && let Some(handle) = guard.take()
        {
            if self.store.as_ref().is_some_and(|s| s.closes_revoked()) && !handle.is_finished() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            handle
                .join()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        }
        if self
            .store
            .as_ref()
            .is_some_and(|s| s.closes_revoked() || !s.unfinished().is_empty())
        {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        Ok(())
    }
}

impl Drop for HostSnapshotWriteAdapter {
    fn drop(&mut self) {
        self.drain_and_shutdown();
    }
}

impl SnapshotWriteSink for HostSnapshotWriteAdapter {
    fn begin_change(
        &self,
        root: &str,
        revert: Option<(TimelineGeneration, u32)>,
    ) -> Result<(), ContractErrorCategory> {
        if let Some(q) = &self.queue
            && let Ok(mut state) = q.0.lock()
            && let Some(actor) = state.runs.get_mut(root)
        {
            actor.sealed = true;
        }
        let Some(control) = &self.control else {
            return Ok(());
        };
        let (generation, turn) = revert.unzip();
        control
            .0
            .begin_transcript(RecoveryPoint {
                root: root.to_owned(),
                generation: generation.map(|g| g.encode_token()).unwrap_or_default(),
                pair: "legacy".into(),
                watermark: 0,
                receipt: None,
                pending: Some(if turn.is_none() { "delete" } else { "revert" }.into()),
                run: None,
                revert_from: turn,
            })
            .map_err(|_| ContractErrorCategory::InternalUnavailable)
    }
    fn abort_revert(&self, root: &str) -> Result<(), ContractErrorCategory> {
        if let Some(control) = &self.control {
            control
                .0
                .abort_transcript_revert(root.to_owned())
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        }
        if let Some(q) = &self.queue
            && let Ok(mut state) = q.0.lock()
            && let Some(actor) = state.runs.get_mut(root)
        {
            actor.sealed = false;
        }
        Ok(())
    }

    fn subscribe_errors(&self) -> Option<tokio::sync::watch::Receiver<()>> {
        self.errors.clone()
    }
    fn admit_execution(
        &self,
        root: &str,
        generation: TimelineGeneration,
        seq: u64,
        run: &str,
    ) -> Result<(), ContractErrorCategory> {
        let Some(control) = &self.control else {
            if let Some(q) = &self.queue
                && let Ok(mut state) = q.0.lock()
            {
                state.runs.insert(
                    root.to_owned(),
                    Execution {
                        generation: generation.encode_token(),
                        run: run.to_owned(),
                        last: seq,
                        sealed: false,
                    },
                );
            }
            self.mark_session_active(root);
            return Ok(());
        };
        let pair = auriga_platform::random::generate_host_boot_id()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .to_string();
        let generation = generation.encode_token();
        let watermark =
            i64::try_from(seq).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        control
            .0
            .begin_transcript(RecoveryPoint {
                root: root.to_owned(),
                generation: generation.clone(),
                pair: pair.clone(),
                watermark,
                receipt: None,
                pending: Some("active".into()),
                run: Some(run.to_owned()),
                revert_from: None,
            })
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if let Some(shared) = &self.queue {
            let (lock, cv) = &**shared;
            if let Ok(mut state) = lock.lock()
                && state.can_control()
            {
                state.runs.insert(
                    root.to_owned(),
                    Execution {
                        generation: generation.clone(),
                        run: run.to_owned(),
                        last: seq,
                        sealed: false,
                    },
                );
                state.ops.push_back(SnapshotWriteCmd::Register(Marker {
                    root: root.to_owned(),
                    generation,
                    pair,
                    watermark,
                    receipt: None,
                }));
                cv.notify_one();
                return Ok(());
            }
        }
        if let Some(store) = &self.store {
            store.note_unknown_gap(root, generation, FailureStage::Registration);
        }
        Ok(())
    }

    fn mark_session_active(&self, root_session_id: &str) {
        let Some(shared) = &self.queue else {
            return;
        };
        let (lock, cv) = &**shared;
        if let Ok(mut state) = lock.lock()
            && state.can_control()
        {
            // 低频命令在保留容量内与普通增量共用 FIFO。
            state
                .ops
                .push_back(SnapshotWriteCmd::MarkActive(root_session_id.to_owned()));
            cv.notify_one();
        }
    }

    fn append_delta(
        &self,
        root_session_id: &str,
        stamp: TimelineEventStamp,
        merge_mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) {
        self.try_submit(root_session_id, stamp, merge_mode, delta);
    }
    fn try_submit(
        &self,
        root: &str,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) -> bool {
        self.submit_execution(root, None, stamp, mode, delta)
    }
    fn submit_execution(
        &self,
        root: &str,
        run: Option<&str>,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) -> bool {
        let Some(store) = self.store.as_ref() else {
            return false;
        };
        let Some(shared) = &self.queue else {
            return false;
        };
        let (lock, cv) = &**shared;
        let Ok(mut state) = lock.lock() else {
            return false;
        };
        if let Some(actor) = state.runs.get_mut(root) {
            if actor.sealed
                || actor.generation != stamp.generation().encode_token()
                || run.is_some_and(|r| r != actor.run)
                || actor.last >= stamp.event_seq().get()
            {
                return false;
            }
            actor.last = stamp.event_seq().get();
        }
        let queued = store.reserve_delta(TranscriptDeltaEntry {
            root_session_id: root.to_owned(),
            stamp,
            merge_mode: mode,
            delta,
        });
        {
            if queued.admitted()
                && !state.closed
                && state.pending_deltas < SNAPSHOT_SINK_QUEUE_CAPACITY
            {
                state.pending_deltas += 1;
                state
                    .ops
                    .push_back(SnapshotWriteCmd::AppendDelta(Box::new(queued)));
                cv.notify_one();
                return true;
            }
        }
        queued.reject();
        false
    }
    fn has_write_gap(&self, root: &str, generation: TimelineGeneration) -> bool {
        self.store.as_ref().is_none_or(|store| {
            store
                .write_failure(root)
                .is_some_and(|f| f.generation == generation.encode_token())
        })
    }

    fn flush_session_clean(&self, root_session_id: &str) {
        self.queue_clean(root_session_id, None);
    }
    fn try_flush_clean(&self, root: &str, generation: TimelineGeneration, seq: u64) -> bool {
        self.queue_clean(root, Some((generation.encode_token(), seq)))
    }

    fn flush_pending_keep_dirty(&self, root_session_id: &str) -> Result<(), ContractErrorCategory> {
        let Some(shared) = &self.queue else {
            return Ok(());
        };
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let pushed = if let Ok(mut state) = lock.lock()
            && state.can_control()
        {
            state.ops.push_back(SnapshotWriteCmd::FlushKeepDirty(
                root_session_id.to_owned(),
                ack_tx,
            ));
            cv.notify_one();
            true
        } else {
            false
        };
        if !pushed {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        ack_rx
            .recv()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    fn record_turn_anchor(
        &self,
        root_session_id: &str,
        generation: TimelineGeneration,
        turn_index: u32,
        native_turn_id: &str,
    ) {
        let Some(shared) = &self.queue else {
            return;
        };
        let mut state = shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let seq = state.runs.get(root_session_id).map_or(0, |run| run.last);
        if state.can_control() {
            state.ops.push_back(SnapshotWriteCmd::RecordTurnAnchor(
                root_session_id.to_owned(),
                generation,
                turn_index,
                native_turn_id.to_owned(),
                seq,
            ));
            shared.1.notify_one();
        } else if let Some(store) = &self.store {
            drop(state);
            store.note_control_gap(
                root_session_id,
                generation.encode_token(),
                FailureStage::Anchor,
                seq,
                Some(turn_index),
            );
        }
    }

    fn revert_session_turns(
        &self,
        root_session_id: &str,
        new_generation: TimelineGeneration,
        before_turn_index: u32,
    ) -> Result<RevertSnapshotResult, ContractErrorCategory> {
        let Some(shared) = &self.queue else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let pushed = if let Ok(mut state) = lock.lock()
            && state.can_control()
        {
            state.ops.push_back(SnapshotWriteCmd::RevertSessionTurns(
                root_session_id.to_owned(),
                new_generation,
                before_turn_index,
                ack_tx,
            ));
            cv.notify_one();
            true
        } else {
            false
        };
        if !pushed {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        ack_rx
            .recv()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    fn delete_session_hard(&self, root_session_id: &str) -> Result<(), ContractErrorCategory> {
        let Some(shared) = &self.queue else {
            return Ok(());
        };
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let pushed = if let Ok(mut state) = lock.lock()
            && state.can_control()
        {
            state.ops.push_back(SnapshotWriteCmd::DeleteSessionHard(
                root_session_id.to_owned(),
                ack_tx,
            ));
            cv.notify_one();
            true
        } else {
            false
        };
        if !pushed {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        ack_rx
            .recv()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }
}

struct SinkMonitor<'a>(&'a SharedSinkQueue);
impl Drop for SinkMonitor<'_> {
    fn drop(&mut self) {
        let (lock, cv) = &**self.0;
        let mut state = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed = true;
        state.ops.clear();
        state.pending_deltas = 0;
        cv.notify_all();
    }
}
fn reconcile(
    control: &SqliteControlStore,
    store: &TranscriptStore,
) -> Result<(), ContractErrorCategory> {
    let mut markers: std::collections::HashMap<_, _> = store
        .markers()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .into_iter()
        .map(|m| (m.root.clone(), m))
        .collect();
    for p in control
        .0
        .transcript_points()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    {
        let m = markers.remove(&p.root);
        if p.pending.as_deref() == Some("delete") {
            store
                .delete_session_hard(&p.root)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            control
                .0
                .delete_session_hard(&p.root)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            continue;
        }
        if p.pending.is_some()
            || p.receipt.is_none()
            || !m.as_ref().is_some_and(|m| {
                m.generation == p.generation
                    && m.watermark == p.watermark
                    && m.receipt == p.receipt
                    && m.pair == p.pair
            })
        {
            let generation = store
                .recovery_snapshot(&p.root)
                .ok()
                .and_then(|v| v.watermark)
                .map_or(p.generation, |w| w.generation.encode_token());
            store.note_unknown_gap(&p.root, generation, FailureStage::Recovery);
        }
    }
    for m in markers.into_values() {
        store.note_unknown_gap(&m.root, m.generation, FailureStage::Recovery);
    }
    store
        .flush_pending_keep_dirty("__barrier__")
        .map_err(|_| ContractErrorCategory::InternalUnavailable)
}
fn confirm(
    action: &str,
    control: &SqliteControlStore,
    store: &TranscriptStore,
    sid: &str,
) -> Result<(), ContractErrorCategory> {
    let m = store
        .markers()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .into_iter()
        .find(|m| m.root == sid && m.receipt.is_some())
        .ok_or(ContractErrorCategory::InternalUnavailable)?;
    {
        control
            .0
            .confirm_transcript(RecoveryPoint {
                root: m.root,
                generation: m.generation,
                pair: m.pair,
                watermark: m.watermark,
                receipt: m.receipt,
                pending: Some(action.into()),
                run: None,
                revert_from: None,
            })
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    }
    Ok(())
}
fn flush_root(store: &TranscriptStore, sid: &str) -> Result<(), ContractErrorCategory> {
    store
        .flush_pending_keep_dirty(sid)
        .map_err(|e| map_transcript_read_error(&e))?;
    if store.write_failure(sid).is_some_and(|f| f.accepted_failure) {
        return Err(ContractErrorCategory::InternalUnavailable);
    }
    Ok(())
}
fn write_anchor(
    store: &TranscriptStore,
    sid: &str,
    generation: TimelineGeneration,
    turn_index: u32,
    native_turn_id: &str,
    seq: u64,
) {
    if store
        .record_turn_anchor(sid, generation, turn_index, native_turn_id)
        .is_err()
    {
        store.note_control_gap(
            sid,
            generation.encode_token(),
            FailureStage::Anchor,
            seq,
            Some(turn_index),
        );
    }
}
fn flush_barrier_with_diag(store: &TranscriptStore, ack: &SyncSender<()>, stage: &'static str) {
    let started = std::time::Instant::now();
    match store.flush_pending_keep_dirty("__barrier__") {
        Ok(()) => {
            let _ = ack.send(());
        }
        Err(err) => {
            tracing::warn!(
                stage,
                elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                category = ?map_transcript_read_error(&err),
                "展示写队列同步屏障刷盘失败"
            );
        }
    }
}

fn run_snapshot_sink_loop(
    store: &TranscriptStore,
    shared: &SharedSinkQueue,
    control: Option<&SqliteControlStore>,
) {
    let (lock, cv) = &**shared;
    loop {
        let cmd = {
            let Ok(mut state) = lock.lock() else {
                break;
            };
            loop {
                if let Some(next) = state.ops.pop_front() {
                    if matches!(next, SnapshotWriteCmd::AppendDelta(_)) {
                        state.pending_deltas = state.pending_deltas.saturating_sub(1);
                    }
                    #[cfg(feature = "test-support")]
                    cv.notify_all();
                    break next;
                }
                if state.closed {
                    return;
                }
                let Ok(next_state) = cv.wait(state) else {
                    return;
                };
                state = next_state;
            }
        };

        match cmd {
            SnapshotWriteCmd::Register(marker) => {
                if store.register_marker(marker.clone()).is_err() {
                    store.note_unknown_gap(
                        &marker.root,
                        marker.generation,
                        FailureStage::Registration,
                    );
                }
            }
            SnapshotWriteCmd::MarkActive(sid) => {
                let _ = store.mark_session_active(&sid);
            }
            SnapshotWriteCmd::AppendDelta(entry) => {
                let _ = store.try_submit(*entry);
            }
            SnapshotWriteCmd::FlushClean(sid, generation, seq) => {
                if (store.flush_session_clean(&sid).is_err()
                    || store.closes_revoked()
                    || control.is_some_and(|c| confirm("active", c, store, &sid).is_err()))
                    && store
                        .write_failure(&sid)
                        .is_none_or(|f| !f.accepted_failure)
                {
                    store.note_control_gap(&sid, generation, FailureStage::Clean, seq, None);
                }
            }
            SnapshotWriteCmd::FlushKeepDirty(sid, ack) => {
                let res = flush_root(store, &sid);
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::RecordTurnAnchor(
                sid,
                generation,
                turn_index,
                native_turn_id,
                seq,
            ) => {
                write_anchor(store, &sid, generation, turn_index, &native_turn_id, seq);
            }
            SnapshotWriteCmd::RevertSessionTurns(sid, new_generation, before_turn_index, ack) => {
                let res = store
                    .revert_session_turns(&sid, new_generation, before_turn_index)
                    .map_err(|e| map_transcript_read_error(&e))
                    .and_then(|report| {
                        if let Some(control) = control {
                            confirm("revert", control, store, &sid)?;
                        }
                        Ok(RevertSnapshotResult {
                            last_event_seq: report.last_event_seq,
                            preserved_anchors: report.preserved_anchors,
                        })
                    });
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::SyncBarrier(ack) => {
                flush_barrier_with_diag(store, &ack, "sync_barrier");
            }
            SnapshotWriteCmd::DeleteSessionHard(sid, ack) => {
                let res = store
                    .delete_session_hard(&sid)
                    .map_err(|err| map_transcript_read_error(&err));
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::DrainAndShutdown(ack) => {
                flush_barrier_with_diag(store, &ack, "drain_and_shutdown");
                break;
            }
        }
    }
}
