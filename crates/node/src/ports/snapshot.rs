//! 展示快照库恢复端口（依赖反转边界）。
//!
//! `Node 控制面` 只依赖本模块定义的端口与类型，不依赖 `auriga-transcript-store` 具体实现：
//! 由 `auriga-node` 把 `transcript.db` 适配为 [`SnapshotRecoverySource`] 注入。展示快照库独立于 `control.db`，
//! 端口实现**不得因 I/O 异常阻塞或报错**，读取失败时返回 [`SnapshotRecoveryState::unavailable`]，
//! 由定序器保守地分配新代际。
//!
//! 写入侧端口（有界通道批量合并落盘与写入缺口标记）随 Milestone 1 存储设计落地。

use auriga_protocol::{
    ContractErrorCategory, DeltaMergeMode, SessionHistoryPageResult, SessionSubagentsListResult,
    StorageCompactColdParams, StorageCompactColdResult, StorageStatsResult, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TurnPageDirectionWire,
};

/// 单个主会话在 `transcript.db` `active_dirty_sessions` 表中的持久化排空状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionDirtyState {
    /// 上次卸载或停机时已完整排空落盘，无未决内存窗口。
    Clean,
    /// 宿主异常断电或强杀时尚处于活跃写入态（残留在 `active_dirty_sessions` 中），可能丢失尾部批量合并帧。
    DirtyUnclosed,
}

/// 单个会话在 `transcript.db` 中已持久化的统一事件水位快照。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotWatermark {
    generation: TimelineGeneration,
    last_event_seq: u64,
    has_write_gap: bool,
    next_turn_index: u32,
}

impl SnapshotWatermark {
    /// 构造无缺口的已落盘事件水位（默认 `next_turn_index = 0`）。
    #[must_use]
    pub const fn continuous(generation: TimelineGeneration, last_event_seq: u64) -> Self {
        Self::continuous_with_next_turn(generation, last_event_seq, 0)
    }

    /// 构造无缺口的已落盘事件水位，并携带干净恢复时应续接的下一轮次起始索引。
    #[must_use]
    pub const fn continuous_with_next_turn(
        generation: TimelineGeneration,
        last_event_seq: u64,
        next_turn_index: u32,
    ) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: false,
            next_turn_index,
        }
    }

    /// 构造标记存在持久化写入缺口的水位（实时流未受阻，但快照丢失部分增量，下次恢复须换代）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn with_write_gap(generation: TimelineGeneration, last_event_seq: u64) -> Self {
        Self::with_write_gap_and_next_turn(generation, last_event_seq, 0)
    }

    /// 构造带下一轮次起始索引的写入缺口水位。
    #[must_use]
    pub const fn with_write_gap_and_next_turn(
        generation: TimelineGeneration,
        last_event_seq: u64,
        next_turn_index: u32,
    ) -> Self {
        Self {
            generation,
            last_event_seq,
            has_write_gap: true,
            next_turn_index,
        }
    }

    /// 返回快照所属的时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回该代际内已连续落盘的最大 `event_seq`（`0` 表示该代际尚无已落盘事件）。
    #[must_use]
    pub const fn last_event_seq(&self) -> u64 {
        self.last_event_seq
    }

    /// 返回快照是否在落盘期间发生过写入缺口。
    #[must_use]
    pub const fn has_write_gap(&self) -> bool {
        self.has_write_gap
    }

    /// 返回当前代际根主会话下次恢复时应续接的轮次起始索引。
    #[must_use]
    pub const fn next_turn_index(&self) -> u32 {
        self.next_turn_index
    }
}

/// 打开会话时从展示快照库读取的恢复依据。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotRecoveryState {
    /// 已落盘的事件水位（缓存被系统清理或从未写入时为 `None`）。
    pub watermark: Option<SnapshotWatermark>,
    /// 会话级脏关闭状态。
    pub dirty: SessionDirtyState,
}

impl SnapshotRecoveryState {
    /// 快照库不可用（I/O 异常、损坏或被清理）时的保守恢复依据：视为无快照且脏关闭，强制换代。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            watermark: None,
            dirty: SessionDirtyState::DirtyUnclosed,
        }
    }
}

/// 展示快照库恢复读取端口（由 `auriga-node` 以 `auriga-transcript-store` 实现注入）。
pub trait SnapshotRecoverySource: Send + Sync {
    /// 读取指定根主会话的恢复依据；任何读取故障都必须降级为 [`SnapshotRecoveryState::unavailable`]。
    fn recovery_state(&self, root_session_id: &str) -> SnapshotRecoveryState;
}

/// 展示快照回退历史前缀迁移后返回给 `SessionActor` 的新水位与保留轮次锚点清单。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevertSnapshotResult {
    /// 新代际内保留的最大事件序号（全量回退至 0 时为 `0`）。
    pub last_event_seq: u64,
    /// 按 `turn_index` 升序排列的保留 `(turn_index, native_turn_id)` 锚点列表。
    pub preserved_anchors: Vec<(u32, String)>,
}

/// 展示快照库非阻塞写入端口（由 `auriga-node` 以单一 FIFO 有界队列适配 `auriga-transcript-store`）。
///
/// 遵循 ADR-0012 / ADR-0013：所有方法绝不反向阻塞上游 `SessionActor` 事件派发。
pub trait SnapshotWriteSink: Send + Sync {
    /// # Errors
    /// 回退或删除意图未能登记，禁止后续派发。
    fn begin_change(
        &self,
        _root: &str,
        _revert: Option<(TimelineGeneration, u32)>,
    ) -> Result<(), ContractErrorCategory> {
        Ok(())
    }
    /// # Errors
    /// 明确失败后未能解除回退封闭。
    fn abort_revert(&self, _root: &str) -> Result<(), ContractErrorCategory> {
        Ok(())
    }
    fn submit_execution(
        &self,
        root: &str,
        _run: Option<&str>,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) -> bool {
        self.try_submit(root, stamp, mode, delta)
    }
    fn subscribe_errors(&self) -> Option<tokio::sync::watch::Receiver<()>> {
        None
    }
    /// # Errors
    /// 控制库执行准入未提交。展示登记失败不得阻断原生执行。
    fn admit_execution(
        &self,
        root: &str,
        _generation: TimelineGeneration,
        _seq: u64,
        _run: &str,
    ) -> Result<(), ContractErrorCategory> {
        self.mark_session_active(root);
        Ok(())
    }
    /// 测试和空实现沿用旧回调，宿主返回明确接收状态。
    fn try_submit(
        &self,
        root: &str,
        stamp: TimelineEventStamp,
        mode: DeltaMergeMode,
        delta: TimelineDelta,
    ) -> bool {
        self.append_delta(root, stamp, mode, delta);
        true
    }
    fn has_write_gap(&self, _root: &str, _generation: TimelineGeneration) -> bool {
        false
    }
    /// 登记会话进入活跃脏状态（`active_dirty_sessions`），实现须按 FIFO 顺序处理激活与清理。
    fn mark_session_active(&self, root_session_id: &str);

    /// 非阻塞投递一条已定序的时间线增量记录。
    fn append_delta(
        &self,
        root_session_id: &str,
        stamp: TimelineEventStamp,
        merge_mode: DeltaMergeMode,
        delta: TimelineDelta,
    );

    /// 排空目标会话缓冲并移除 `active_dirty_sessions` 脏标记（按 FIFO 顺序在激活之后执行）。
    fn flush_session_clean(&self, root_session_id: &str);

    /// 仅表示清脏请求已进入保序队列。持久化结果另由故障通知与排空确认。
    fn try_flush_clean(&self, root: &str, _generation: TimelineGeneration, _seq: u64) -> bool {
        self.flush_session_clean(root);
        true
    }

    /// 排空待写合并缓冲区但**保留** `active_dirty_sessions` 脏标记，并将当次真实写盘错误上抛。
    ///
    /// # Errors
    ///
    /// 若排空批写入或落盘失败，返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn flush_pending_keep_dirty(
        &self,
        _root_session_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        Ok(())
    }

    /// 持久化指定代际下逻辑轮次索引与原生回合 `native_turn_id` 的锚点映射。
    fn record_turn_anchor(
        &self,
        _root_session_id: &str,
        _generation: TimelineGeneration,
        _turn_index: u32,
        _native_turn_id: &str,
    ) {
    }

    /// 单事务裁剪历史至 `< before_turn_index` 并推进新代际，同时清理孤儿 Blob 与写缺口标。
    ///
    /// # Errors
    ///
    /// 写盘失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn revert_session_turns(
        &self,
        _root_session_id: &str,
        _new_generation: TimelineGeneration,
        _before_turn_index: u32,
    ) -> Result<RevertSnapshotResult, ContractErrorCategory> {
        Ok(RevertSnapshotResult {
            last_event_seq: 0,
            preserved_anchors: Vec::new(),
        })
    }

    /// 排空目标会话前序异步写请求后，彻底硬删除其展示快照明细、子表记录与关联磁盘 `Blob` 并触发增量空间回收。
    ///
    /// # Errors
    ///
    /// 标识非法或删除失败时返回对应 [`ContractErrorCategory`]。
    fn delete_session_hard(&self, _root_session_id: &str) -> Result<(), ContractErrorCategory> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub enum HistoryError {
    Pending,
    Invalid,
    Restart,
    Limit,
    Denied,
}

impl HistoryError {
    #[must_use]
    pub const fn public(self) -> (ContractErrorCategory, &'static str) {
        use auriga_protocol::{HISTORY_LIMIT, HISTORY_POSITION_INVALID, HISTORY_RESTART_REQUIRED};
        match self {
            Self::Invalid => (
                ContractErrorCategory::InvalidRequest,
                HISTORY_POSITION_INVALID,
            ),
            Self::Pending => (
                ContractErrorCategory::InternalUnavailable,
                "history_wait_timeout",
            ),
            Self::Restart => (
                ContractErrorCategory::InternalUnavailable,
                HISTORY_RESTART_REQUIRED,
            ),
            Self::Limit => (ContractErrorCategory::InvalidRequest, HISTORY_LIMIT),
            Self::Denied => (ContractErrorCategory::Unauthorized, "无历史读取权限"),
        }
    }
}

/// 展示快照库零进程只读历史分页与子 Agent 侧表查询端口（由 `auriga-node` 实现注入）。
pub trait SnapshotReadSource: Send + Sync {
    /// # Errors
    /// 原连接、代际或固定快照已失效。
    fn validate_delivery(
        &self,
        _owner: std::sync::Weak<()>,
        _command: &auriga_protocol::CommandPayload,
        _result: &mut auriga_protocol::CommandResponse,
    ) -> Result<(), HistoryError> {
        Ok(())
    }

    /// # Errors
    /// 所属连接、授权或位置失效。
    fn bound_page(
        &self,
        _owner: std::sync::Weak<()>,
        p: &auriga_protocol::SessionHistoryPageParams,
    ) -> Result<SessionHistoryPageResult, HistoryError> {
        if p.continuation.is_some() || p.target_seq.is_some() || p.recovery_id.is_some() {
            return Err(HistoryError::Restart);
        }
        let dir = p.direction.unwrap_or(if p.subagent_session_id.is_some() {
            TurnPageDirectionWire::ForwardFromFirst
        } else {
            TurnPageDirectionWire::BackwardFromLatest
        });
        self.query_history_page(
            &p.session_id,
            p.generation,
            p.subagent_session_id.as_deref(),
            dir,
            p.cursor_turn,
            p.turn_limit(),
        )
        .map_err(|_| HistoryError::Restart)
    }
    /// # Errors
    /// 条目修订、授权或引用失效。
    fn detail(
        &self,
        _owner: std::sync::Weak<()>,
        _p: &auriga_protocol::HistoryDetailParams,
    ) -> Result<auriga_protocol::HistoryDetailResult, HistoryError> {
        Err(HistoryError::Restart)
    }

    /// 只读分页查询根会话或指定子 Agent 作用域下的历史条目（不拉起 `SessionActor` 或 Harness）。
    ///
    /// # Errors
    ///
    /// 传入空白作用域等非法参数返回 `InvalidRequest`；底层库故障/不可用返回 `InternalUnavailable`。
    fn query_history_page(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        subagent_session_id: Option<&str>,
        direction: TurnPageDirectionWire,
        cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory>;

    /// 只读检索指定直接父作用域下的子 Agent 委派侧表记录（按 `parent_anchor_seq` 升序）。
    ///
    /// # Errors
    ///
    /// 传入空白 `parent_session_id` 返回 `InvalidRequest`；底层库故障/不可用返回 `InternalUnavailable`。
    fn list_subagents(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        parent_session_id: Option<&str>,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory>;

    /// 只读检索目标会话在指定代际下的 `(turn_index, native_turn_id)` 轮次锚点清单。
    ///
    /// # Errors
    ///
    /// 底层数据库不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn list_turn_anchors(
        &self,
        _root_session_id: &str,
        _generation: TimelineGeneration,
    ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
        Ok(Vec::new())
    }
}

/// 空快照只读端口（默认用于无需持久化的纯内存控制面单元测试）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSnapshotReadSource;

impl SnapshotReadSource for NoopSnapshotReadSource {
    fn query_history_page(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        subagent_session_id: Option<&str>,
        _direction: TurnPageDirectionWire,
        _cursor_turn: Option<u32>,
        _turns_per_page: u16,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory> {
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
            generation,
            subagent_session_id: subagent_session_id.map(str::to_owned),
            items: Vec::new(),
            next_cursor_turn: None,
            persisted_watermark_seq: 0,
            has_write_gap: false,
        })
    }

    fn list_subagents(
        &self,
        root_session_id: &str,
        generation: Option<TimelineGeneration>,
        _parent_session_id: Option<&str>,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory> {
        Ok(SessionSubagentsListResult {
            session_id: root_session_id.to_owned(),
            generation,
            subagents: Vec::new(),
        })
    }
}

/// 不执行任何落盘的空快照写入端口（供无需持久化的控制面测试或降级回退使用）。
#[derive(Clone, Copy, Debug, Default)]
#[cfg(test)]
pub struct NoopSnapshotWriteSink;

#[cfg(test)]
impl SnapshotWriteSink for NoopSnapshotWriteSink {
    fn mark_session_active(&self, _root_session_id: &str) {}

    fn append_delta(
        &self,
        _root_session_id: &str,
        _stamp: TimelineEventStamp,
        _merge_mode: DeltaMergeMode,
        _delta: TimelineDelta,
    ) {
    }

    fn flush_session_clean(&self, _root_session_id: &str) {}
}

/// 宿主机存储拆解账单与 L1 冷态无损瘦身运维端口（由 `auriga-node` 实现注入）。
pub trait StorageMaintenancePort: Send + Sync {
    /// 只读查询宿主存储拆解账单与软水位提示（由控制面按连接授权执行后置路径脱敏）。
    ///
    /// # Errors
    ///
    /// 底层快照库或文件系统探测失败时返回对应 [`ContractErrorCategory`]。
    fn query_storage_stats(
        &self,
        archived_session_ids: &[String],
    ) -> Result<StorageStatsResult, ContractErrorCategory>;

    /// 对目标已归档会话及完结子代理执行无损 L1 冷态过程条目折叠。
    ///
    /// # Errors
    ///
    /// 参数非法或底层快照存储维护失败时返回对应 [`ContractErrorCategory`]。
    fn compact_cold_history(
        &self,
        archived_session_ids: &[String],
        params: StorageCompactColdParams,
    ) -> Result<StorageCompactColdResult, ContractErrorCategory>;
}

/// 默认空存储维护端口（供纯内存控制面测试与降级场景使用）。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopStorageMaintenancePort;

impl StorageMaintenancePort for NoopStorageMaintenancePort {
    fn query_storage_stats(
        &self,
        _archived_session_ids: &[String],
    ) -> Result<StorageStatsResult, ContractErrorCategory> {
        Ok(StorageStatsResult::default())
    }

    fn compact_cold_history(
        &self,
        _archived_session_ids: &[String],
        _params: StorageCompactColdParams,
    ) -> Result<StorageCompactColdResult, ContractErrorCategory> {
        Ok(StorageCompactColdResult::default())
    }
}

/// 仅在测试宿主报告恢复请求观测到尚未提交的目标。
#[cfg(feature = "test-support")]
pub static PENDING_OBSERVER: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();
