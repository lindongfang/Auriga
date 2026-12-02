//! 宿主侧展示快照库（`auriga-transcript`）到控制面恢复端口（`SnapshotRecoverySource`）的桥接适配器。
//!
//! 物理分置的 `transcript.db` 出现任何损坏、缺失或读取故障时，绝不阻塞主会话启动，
//! 保守降级返回 [`SnapshotRecoveryState::unavailable`] 以强制控制面分配全新时间线代际。

use std::sync::Arc;

use auriga_control_plane::ports::snapshot::{
    SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWatermark,
};
use auriga_transcript::{TranscriptError, TranscriptStore};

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
