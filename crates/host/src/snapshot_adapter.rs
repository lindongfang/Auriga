//! 宿主侧展示快照库（`auriga-transcript`）到控制面恢复端口（`SnapshotRecoverySource`）的桥接适配器。
//!
//! 物理分置的 `transcript.db` 出现任何损坏、缺失或读取故障时，绝不阻塞主会话启动，
//! 保守降级返回 [`SnapshotRecoveryState::unavailable`] 以强制控制面分配全新时间线代际。

use std::collections::VecDeque;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, SessionHistoryPageResult, SessionSubagentsListResult,
    SubagentIndexEntry, TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineHistoryItem,
    TurnPageDirectionWire,
};
use auriga_control_plane::ports::snapshot::{
    RevertSnapshotResult, SessionDirtyState, SnapshotReadSource, SnapshotRecoverySource,
    SnapshotRecoveryState, SnapshotWatermark, SnapshotWriteSink,
};
use auriga_transcript::{
    TranscriptDeltaEntry, TranscriptError, TranscriptStore, TurnPageDirection,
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
    backend: AdapterBackend,
}

impl HostSnapshotReadAdapter {
    /// 基于已打开的 [`TranscriptStore`] 构造只读适配器。
    #[must_use]
    pub const fn new(store: Arc<TranscriptStore>) -> Self {
        Self {
            backend: AdapterBackend::Store(store),
        }
    }

    /// 构造处于降级不可用状态的只读适配器。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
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

impl SnapshotReadSource for HostSnapshotReadAdapter {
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
            .map(|item| {
                let stamp = TimelineEventStamp::try_in_place_update(
                    gen_val,
                    std::num::NonZeroU64::new(item.event_seq).unwrap_or(std::num::NonZeroU64::MIN),
                    std::num::NonZeroU64::new(item.anchor_seq).unwrap_or(std::num::NonZeroU64::MIN),
                )
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                Ok(TimelineHistoryItem {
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
                    payload_raw_bytes: (item.payload_raw_bytes > 0)
                        .then_some(item.payload_raw_bytes),
                    prompt_status: item.prompt_status,
                    plan_checklist: item.plan_checklist,
                    elicitation_card: item.elicitation_card,
                })
            })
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
    MarkActive(String),
    AppendDelta(Box<TranscriptDeltaEntry>),
    FlushClean(String),
    FlushKeepDirty(String, SyncSender<Result<(), ContractErrorCategory>>),
    RecordTurnAnchor(String, TimelineGeneration, u32, String),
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

struct SinkQueueState {
    ops: VecDeque<SnapshotWriteCmd>,
    pending_deltas: usize,
    closed: bool,
}

type SharedSinkQueue = Arc<(Mutex<SinkQueueState>, Condvar)>;

/// 宿主展示快照非阻塞单序写入适配器（严格通过单一 FIFO 队列向 [`TranscriptStore`] 保序转发）。
///
/// 通过同一通道序列化 `mark_session_active`、`append_delta` 与 `flush_session_clean`，
/// 保证高突发增量下永不丢弃会话级脏/净控制指令，增量队列触顶时直接非阻塞提交至底层以触发 `has_write_gap`，
/// 并在停机 Step 4 提供同步排空入口。
pub struct HostSnapshotWriteAdapter {
    store: Option<Arc<TranscriptStore>>,
    queue: Option<SharedSinkQueue>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl HostSnapshotWriteAdapter {
    /// 基于已打开的 [`TranscriptStore`] 启动单一 FIFO 保序转发线程并构建写入适配器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        let queue: SharedSinkQueue = Arc::new((
            Mutex::new(SinkQueueState {
                ops: VecDeque::with_capacity(256),
                pending_deltas: 0,
                closed: false,
            }),
            Condvar::new(),
        ));
        let worker_store = Arc::clone(&store);
        let worker_queue = Arc::clone(&queue);
        let handle = std::thread::Builder::new()
            .name("auriga-host-snapshot-sink".to_owned())
            .spawn(move || run_snapshot_sink_loop(&worker_store, &worker_queue))
            .ok();
        Self {
            store: Some(store),
            queue: Some(queue),
            worker: Mutex::new(handle),
        }
    }

    /// 构造处于降级不可用状态的写入适配器（对应 `transcript.db` 启动损坏时静默跳过落盘）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            store: None,
            queue: None,
            worker: Mutex::new(None),
        }
    }

    /// 等待当前 FIFO 写队列中的全部在途操作处理完毕并落盘（不向库写入任何新脏标记）。
    #[must_use]
    pub fn wait_queue_synced(&self, timeout: Duration) -> bool {
        let Some(shared) = &self.queue else {
            return true;
        };
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let pushed = if let Ok(mut state) = lock.lock()
            && !state.closed
        {
            state.ops.push_back(SnapshotWriteCmd::SyncBarrier(ack_tx));
            cv.notify_one();
            true
        } else {
            false
        };
        if !pushed {
            return false;
        }
        ack_rx.recv_timeout(timeout).is_ok()
    }

    /// 阻塞等待 FIFO 队列内全部先发命令转发落盘，并有序回收内部转发线程（五步停机 Step 4 调用）。
    pub fn drain_and_shutdown(&self) {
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
            if pushed {
                let _ = ack_rx.recv();
            }
        }
        if let Ok(mut guard) = self.worker.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }
}

impl Drop for HostSnapshotWriteAdapter {
    fn drop(&mut self) {
        self.drain_and_shutdown();
    }
}

impl SnapshotWriteSink for HostSnapshotWriteAdapter {
    fn mark_session_active(&self, root_session_id: &str) {
        let Some(shared) = &self.queue else {
            return;
        };
        let (lock, cv) = &**shared;
        if let Ok(mut state) = lock.lock()
            && !state.closed
        {
            // 会话级脏标控制指令低频且不可丢失，无条件入队保持与增量的 FIFO 顺序。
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
        let entry = TranscriptDeltaEntry {
            root_session_id: root_session_id.to_owned(),
            stamp,
            merge_mode,
            delta,
        };
        let queued = if let Some(shared) = &self.queue {
            let (lock, cv) = &**shared;
            if let Ok(mut state) = lock.lock()
                && !state.closed
                && state.pending_deltas < SNAPSHOT_SINK_QUEUE_CAPACITY
            {
                state.pending_deltas += 1;
                state
                    .ops
                    .push_back(SnapshotWriteCmd::AppendDelta(Box::new(entry.clone())));
                cv.notify_one();
                true
            } else {
                false
            }
        } else {
            false
        };
        if !queued && let Some(store) = &self.store {
            // 仅对超过有界容量的突发增量走非阻塞直投并触发 TranscriptStore::append_delta 记缺口。
            let _ = store.append_delta(entry);
        }
    }

    fn flush_session_clean(&self, root_session_id: &str) {
        let Some(shared) = &self.queue else {
            return;
        };
        let (lock, cv) = &**shared;
        if let Ok(mut state) = lock.lock()
            && !state.closed
        {
            // 会话级清脏控制指令必须保序且永不静默丢弃。
            state
                .ops
                .push_back(SnapshotWriteCmd::FlushClean(root_session_id.to_owned()));
            cv.notify_one();
        }
    }

    fn flush_pending_keep_dirty(&self, root_session_id: &str) -> Result<(), ContractErrorCategory> {
        let Some(shared) = &self.queue else {
            return Ok(());
        };
        let (lock, cv) = &**shared;
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(1);
        let pushed = if let Ok(mut state) = lock.lock()
            && !state.closed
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
        let (lock, cv) = &**shared;
        if let Ok(mut state) = lock.lock()
            && !state.closed
        {
            state.ops.push_back(SnapshotWriteCmd::RecordTurnAnchor(
                root_session_id.to_owned(),
                generation,
                turn_index,
                native_turn_id.to_owned(),
            ));
            cv.notify_one();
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
            && !state.closed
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
            && !state.closed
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

fn run_snapshot_sink_loop(store: &TranscriptStore, shared: &SharedSinkQueue) {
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
            SnapshotWriteCmd::MarkActive(sid) => {
                let _ = store.mark_session_active(&sid);
            }
            SnapshotWriteCmd::AppendDelta(entry) => {
                let _ = store.append_delta(*entry);
            }
            SnapshotWriteCmd::FlushClean(sid) => {
                let _ = store.flush_session_clean(&sid);
            }
            SnapshotWriteCmd::FlushKeepDirty(sid, ack) => {
                let res = store
                    .flush_pending_keep_dirty(&sid)
                    .map_err(|err| map_transcript_read_error(&err));
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::RecordTurnAnchor(sid, generation, turn_index, native_turn_id) => {
                let _ = store.record_turn_anchor(&sid, generation, turn_index, &native_turn_id);
            }
            SnapshotWriteCmd::RevertSessionTurns(sid, new_generation, before_turn_index, ack) => {
                let res = store
                    .revert_session_turns(&sid, new_generation, before_turn_index)
                    .map(|report| RevertSnapshotResult {
                        last_event_seq: report.last_event_seq,
                        preserved_anchors: report.preserved_anchors,
                    })
                    .map_err(|err| map_transcript_read_error(&err));
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::SyncBarrier(ack) => {
                let _ = ack.send(());
            }
            SnapshotWriteCmd::DeleteSessionHard(sid, ack) => {
                let res = store
                    .delete_session_hard(&sid)
                    .map_err(|err| map_transcript_read_error(&err));
                let _ = ack.send(res);
            }
            SnapshotWriteCmd::DrainAndShutdown(ack) => {
                let _ = ack.send(());
                break;
            }
        }
    }
}
