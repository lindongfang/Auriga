//! 宿主侧展示快照库（`auriga-transcript`）到控制面恢复端口（`SnapshotRecoverySource`）的桥接适配器。
//!
//! 物理分置的 `transcript.db` 出现任何损坏、缺失或读取故障时，绝不阻塞主会话启动，
//! 保守降级返回 [`SnapshotRecoveryState::unavailable`] 以强制控制面分配全新时间线代际。

use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use auriga_contract::{DeltaMergeMode, TimelineDelta, TimelineEventStamp};
use auriga_control_plane::ports::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWatermark,
    SnapshotWriteSink,
};
use auriga_transcript::{TranscriptDeltaEntry, TranscriptError, TranscriptStore};

const SNAPSHOT_SINK_QUEUE_CAPACITY: usize = 2048;

/// 宿主展示快照恢复适配器：将 [`TranscriptStore`] 或只读故障安全映射为 [`SnapshotRecoveryState`]。
pub struct HostSnapshotRecoveryAdapter {
    backend: AdapterBackend,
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
        }
    }

    /// 构造处于降级不可用状态的恢复适配器（如 `transcript.db` 文件损坏无法打开时）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            backend: AdapterBackend::Unavailable,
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

        let Ok(snap) = store.recovery_snapshot(root_session_id) else {
            return SnapshotRecoveryState::unavailable();
        };

        let watermark = snap.watermark.map(|wm| {
            if wm.has_write_gap {
                SnapshotWatermark::with_write_gap(wm.generation, wm.last_event_seq)
            } else {
                SnapshotWatermark::continuous(wm.generation, wm.last_event_seq)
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

enum SnapshotWriteCmd {
    MarkActive(String),
    AppendDelta(TranscriptDeltaEntry),
    FlushClean(String),
    DrainAndShutdown(SyncSender<()>),
}

/// 宿主展示快照非阻塞单序写入适配器（严格通过单一有界 FIFO 队列向 [`TranscriptStore`] 保序转发）。
///
/// 通过同一通道序列化 `mark_session_active`、`append_delta` 与 `flush_session_clean`，
/// 避免脏标切换与增量写入之间产生乱序竞态，并在停机 Step 4 提供同步排空入口。
pub struct HostSnapshotWriteAdapter {
    store: Option<Arc<TranscriptStore>>,
    tx: Mutex<Option<SyncSender<SnapshotWriteCmd>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl HostSnapshotWriteAdapter {
    /// 基于已打开的 [`TranscriptStore`] 启动单一 FIFO 保序转发线程并构建写入适配器。
    #[must_use]
    pub fn new(store: Arc<TranscriptStore>) -> Self {
        let (tx, rx) = mpsc::sync_channel::<SnapshotWriteCmd>(SNAPSHOT_SINK_QUEUE_CAPACITY);
        let worker_store = Arc::clone(&store);
        let handle = std::thread::Builder::new()
            .name("auriga-host-snapshot-sink".to_owned())
            .spawn(move || run_snapshot_sink_loop(&worker_store, &rx))
            .ok();
        Self {
            store: Some(store),
            tx: Mutex::new(Some(tx)),
            worker: Mutex::new(handle),
        }
    }

    /// 构造处于降级不可用状态的写入适配器（对应 `transcript.db` 启动损坏时静默跳过落盘）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            store: None,
            tx: Mutex::new(None),
            worker: Mutex::new(None),
        }
    }

    /// 阻塞等待 FIFO 队列内全部先发命令转发落盘，并有序回收内部转发线程（五步停机 Step 4 调用）。
    pub fn drain_and_shutdown(&self) {
        let sender = {
            let Ok(mut guard) = self.tx.lock() else {
                return;
            };
            guard.take()
        };
        if let Some(tx) = sender {
            let (ack_tx, ack_rx) = mpsc::sync_channel(1);
            if tx.send(SnapshotWriteCmd::DrainAndShutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
            drop(tx);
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
        let Ok(guard) = self.tx.lock() else {
            return;
        };
        let Some(tx) = guard.as_ref() else {
            return;
        };
        let _ = tx.try_send(SnapshotWriteCmd::MarkActive(root_session_id.to_owned()));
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
        let sent = {
            let Ok(guard) = self.tx.lock() else {
                return;
            };
            if let Some(tx) = guard.as_ref() {
                tx.try_send(SnapshotWriteCmd::AppendDelta(entry.clone()))
                    .is_ok()
            } else {
                false
            }
        };
        if !sent && let Some(store) = &self.store {
            // 适配队列瞬时饱和时直接非阻塞提交（允许底层 TranscriptStore 记入写入缺口，绝不阻塞会话主循环）。
            let _ = store.append_delta(entry);
        }
    }

    fn flush_session_clean(&self, root_session_id: &str) {
        let Ok(guard) = self.tx.lock() else {
            return;
        };
        let Some(tx) = guard.as_ref() else {
            return;
        };
        let _ = tx.try_send(SnapshotWriteCmd::FlushClean(root_session_id.to_owned()));
    }
}

fn run_snapshot_sink_loop(store: &TranscriptStore, rx: &mpsc::Receiver<SnapshotWriteCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            SnapshotWriteCmd::MarkActive(sid) => {
                let _ = store.mark_session_active(&sid);
            }
            SnapshotWriteCmd::AppendDelta(entry) => {
                let _ = store.append_delta(entry);
            }
            SnapshotWriteCmd::FlushClean(sid) => {
                let _ = store.flush_session_clean(&sid);
            }
            SnapshotWriteCmd::DrainAndShutdown(ack) => {
                let _ = ack.send(());
                break;
            }
        }
    }
}
