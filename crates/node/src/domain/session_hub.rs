//! 整棵主子会话树共享 `SessionActor` 的统一事件定序器、运行期监督中枢与有界回放环。

mod binding;
mod denial;
mod events;
mod input;
mod interaction;
mod replay;
mod supervision;
use replay::ReplayRing;

#[cfg(test)]
pub use supervision::DeletingSessionGuard;
use supervision::{ConfigUpdate, Prepared, Supervisor, run_idle_coordinator};

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, ApprovalDecidedResult, ContractErrorCategory,
    CursorStreamFrame, DeltaMergeMode, DiagnosticNoticeKind, DiagnosticNoticePayload,
    ElicitationCardStatus, ElicitationDecisionInput, ElicitationMode, ElicitationOpenUrlParams,
    ElicitationOpenUrlResult, ElicitationRespondParams, ElicitationRespondedResult, FileDiffEntry,
    FileDiffPayload, HarnessCapabilities, MAX_SAFE_TIMELINE_SEQ, PermissionDecisionInput,
    PermissionOptionWire, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
    ReviewTargetWire, SessionConfigUpdateParams, SessionCreatedResult, SessionForkedResult,
    SessionOptionScopeWire, SessionPromptAcceptedResult, SessionRevertedResult,
    SessionReviewStartedResult, SessionSteeredResult, StreamLaggedNotice, StreamResumeCursor,
    SubagentDelegationPayload, SubagentStatus, TimelineDelta, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind, TurnIdleWarningPayload, UserPromptStatus,
};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::domain::attention::AttentionTracker;
use crate::domain::elicitation::{
    ElicitationTracker, PendingElicitation, build_elicitation_timeline_delta,
};
use crate::domain::session_config::{
    HarnessOpenConfig, SessionConfigValidationError, ValidatedHarnessConfig,
    validate_initial_session_config_with_source, validate_options_for_scope_detailed,
    validate_options_syntax_detailed, validate_session_config_syntax,
    validate_session_override_patch, validate_turn_options,
};
use crate::ports::blob::{BlobLeasePort, LeaseOwner, NoopBlobLeasePort};
use crate::ports::browser::{ExternalBrowserPort, UnsupportedExternalBrowserPort};
use crate::ports::control_store::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
    ControlStoreError, SessionRecord, WorkspaceRecord,
};
use crate::ports::harness::{
    HarnessAvailabilityError, HarnessElicitationDecision, HarnessElicitationRequest,
    HarnessFileDiffItem, HarnessLaunchSpec, HarnessNativeLifecycle, HarnessPermissionDecision,
    HarnessPermissionOption, HarnessPermissionRequest, HarnessPort, HarnessSessionHandle,
    HarnessStreamEvent, OpenedHarnessSession, PermissionModeSource, RecoveryError,
    SessionCapabilities, SessionOptionPatch, StartedHarnessSession, TurnPromptOptions,
};
use crate::ports::snapshot::{
    NoopSnapshotReadSource, SessionDirtyState, SnapshotReadSource, SnapshotRecoverySource,
    SnapshotRecoveryState, SnapshotWatermark, SnapshotWriteSink,
};
use crate::ports::worktree::{
    UnsupportedWorktreePort, WorktreeCreateRequest, WorktreePort, WorktreePortError,
};

/// 控制面单文件结构化 Diff 控制流内联预览预算上限（`16 KiB`）。
pub const MAX_SINGLE_DIFF_PREVIEW_BYTES: usize = 16 * 1024;

/// 控制面单帧结构化 Diff 所有文件内联预览合计预算上限（`64 KiB`）。
pub const MAX_FRAME_DIFF_PREVIEW_BYTES: usize = 64 * 1024;

/// 单个 `PlanChecklistPayload` 允许保留的最大任务条目数。
pub const MAX_PLAN_CHECKLIST_ITEMS: usize = 64;

/// 单个 `PlanChecklistPayload` 标题最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_TITLE_BYTES: usize = 512;

/// 单个 `PlanChecklistItem` 条目标识最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_ITEM_ID_BYTES: usize = 64;

/// 单个 `PlanChecklistItem` 正文最大 UTF-8 字节数。
pub const MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES: usize = 512;

/// 单个 `PlanChecklistPayload` JSON 序列化最大字节上限（`16 KiB`），防击穿控制帧预算。
pub const MAX_PLAN_CHECKLIST_PAYLOAD_BYTES: usize = 16 * 1024;

/// 人工交互主会话（`SessionProcess` 形态）连续无活动自动卸载底层进程的默认阈值（30 分钟，`0` 表示关闭自动空闲卸载）。
pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 30 * 60;

/// 节点级长驻共享服务形态（`SharedServer`）单会话彻底静默后温和退订卸载的默认阈值（2 小时）。
pub const DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS: u64 = 2 * 60 * 60;

/// 节点级长驻共享服务形态（`SharedServer`）默认维持常驻保热的最近活跃会话 LRU 容量上限。
pub const DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY: usize = 8;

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
const APPROVAL_AUDIT_RETRY_DELAY: Duration = Duration::from_secs(1);

/// 单个 `SessionActor` 向空闲卸载协调器汇报到期事件的有界通道容量。
const IDLE_NOTICE_CHANNEL_CAPACITY: usize = 256;

/// 工作区路径规范化与存在性校验的细粒度脱敏错误（不携带原始物理路径）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspacePathError {
    /// 工作区路径为空或仅含空白字符。
    Empty,
    /// 目标工作区目录不存在。
    NotFound,
    /// 目标路径存在但不是有效目录（例如普通文件）。
    NotADirectory,
    /// 目标工作区目录因权限不足而不可访问。
    PermissionDenied,
    /// 目标工作区路径格式无效或底层无法访问。
    Invalid,
}

impl WorkspacePathError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        let _ = self;
        ContractErrorCategory::InvalidRequest
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::Empty => "工作区目录路径不能为空",
            Self::NotFound => "目标工作区目录不存在",
            Self::NotADirectory => "目标工作区路径不是有效目录",
            Self::PermissionDenied => "目标工作区目录不可访问（权限不足）",
            Self::Invalid => "目标工作区目录路径无效或无法访问",
        }
    }
}

/// `session_create` 失败时的细粒度领域语义错误（全链路脱敏，不含原始路径或凭据）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionCreateError {
    IncompleteCleanup,
    /// 目标 Harness 驱动标识为空白。
    EmptyHarnessId,
    /// 请求使用 Git Worktree 但当前宿主未启用该能力。
    WorktreeUnsupported,
    /// 显式传入的基准分支名为空白。
    BlankBaseBranch,
    /// 显式传入的新建分支名为空白。
    BlankNewBranch,
    /// 未启用 `use_worktree` 时附带了分支参数。
    WorktreeBranchWithoutFlag,
    /// 目标工作区路径校验或规范化失败。
    WorkspacePath(WorkspacePathError),
    /// 目标工作区正在执行清理回收，暂不允许创建新会话。
    WorkspaceCleaning,
    /// 目标 Harness 未启用、未就绪或不可用。
    HarnessUnavailable(HarnessAvailabilityError),
    /// 初始模型或权限模式配置不合法或不受驱动支持。
    InitialConfig(SessionConfigValidationError),
    /// Git Worktree 隔离创建失败。
    Worktree(WorktreePortError),
    /// 控制面存储写入遭遇主键或唯一约束冲突。
    StoreConflict,
    /// 控制面存储写入参数无效。
    StoreInvalidInput,
    /// 控制面存储不可用或后台任务异常中止。
    StoreUnavailable,
    /// 控制面存储写入超时。
    StoreTimeout,
    /// 初始化 `SessionActor` 执行器失败。
    ActorInitFailed(ContractErrorCategory),
    /// 初始化或订阅会话增量事件流失败。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    ActorSubscribeFailed(ContractErrorCategory),
    /// 控制面内部状态锁或运行态不可用。
    InternalStateUnavailable,
}

impl SessionCreateError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::EmptyHarnessId
            | Self::BlankBaseBranch
            | Self::BlankNewBranch
            | Self::WorktreeBranchWithoutFlag
            | Self::WorkspaceCleaning
            | Self::StoreConflict
            | Self::StoreInvalidInput => ContractErrorCategory::InvalidRequest,
            Self::WorktreeUnsupported => ContractErrorCategory::CapabilityUnsupported,
            Self::WorkspacePath(err) => err.category(),
            Self::HarnessUnavailable(err) => err.category(),
            Self::InitialConfig(err) => err.category(),
            Self::IncompleteCleanup => ContractErrorCategory::InternalUnavailable,
            Self::Worktree(err) => err.category(),
            Self::StoreUnavailable | Self::StoreTimeout | Self::InternalStateUnavailable => {
                ContractErrorCategory::InternalUnavailable
            }
            Self::ActorInitFailed(cat) | Self::ActorSubscribeFailed(cat) => cat,
        }
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::EmptyHarnessId => "目标 Harness 驱动标识不能为空",
            Self::WorktreeUnsupported => "当前宿主未启用 Git Worktree 隔离能力",
            Self::BlankBaseBranch => "基准分支名称不能为空白",
            Self::BlankNewBranch => "目标新建分支名称不能为空白",
            Self::WorktreeBranchWithoutFlag => {
                "未启用 Git Worktree 隔离时不能指定基准分支或目标分支"
            }
            Self::WorkspacePath(err) => err.public_message(),
            Self::WorkspaceCleaning => "目标工作区正在执行清理回收，请稍后重试",
            Self::HarnessUnavailable(err) => err.public_message(),
            Self::InitialConfig(err) => err.public_message(),
            Self::IncompleteCleanup => "会话创建失败，工作树补偿未完成",
            Self::Worktree(err) => err.public_message(),
            Self::StoreConflict => "会话或工作区记录冲突，请重试",
            Self::StoreInvalidInput => "会话或工作区存储参数无效",
            Self::StoreUnavailable => "控制面存储不可用，请检查宿主状态后重试",
            Self::StoreTimeout => "控制面存储写入超时，请稍后重试",
            Self::ActorInitFailed(ContractErrorCategory::InvalidRequest) => {
                "目标会话状态冲突，无法初始化会话执行器"
            }
            Self::ActorInitFailed(_) => "控制面会话执行器初始化失败，请稍后重试",
            Self::ActorSubscribeFailed(_) => "控制面会话事件流初始化失败，请稍后重试",
            Self::InternalStateUnavailable => "控制面内部状态不可用，请稍后重试",
        }
    }
}

/// 工作区路径规范化回调（由宿主注入跨平台真实路径规范化实现，内存单测采用轻量词法归一）。
pub type WorkspaceCanonicalizer =
    Arc<dyn Fn(&str) -> Result<String, WorkspacePathError> + Send + Sync>;

/// 默认轻量工作区路径词法规范化（校验非空并将反斜杠转为正斜杠、去除非根目录尾斜杠，返回细粒度错误）。
///
/// # Errors
///
/// 路径为空或仅含空白字符时返回 [`WorkspacePathError::Empty`]。
pub fn lexical_canonicalize_workspace_path_detailed(
    raw: &str,
) -> Result<String, WorkspacePathError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WorkspacePathError::Empty);
    }
    let normalized = trimmed.replace('\\', "/");
    let stripped = if normalized.len() > 1 && !normalized.ends_with(":/") {
        normalized.trim_end_matches('/').to_owned()
    } else {
        normalized
    };
    if stripped.is_empty() {
        return Err(WorkspacePathError::Empty);
    }
    Ok(stripped)
}

/// 默认轻量工作区路径词法规范化（校验非空并将反斜杠转为正斜杠、去除非根目录尾斜杠）。
///
/// # Errors
///
/// 路径为空或仅含空白字符时返回 [`ContractErrorCategory::InvalidRequest`]。
#[cfg(test)]
pub fn lexical_canonicalize_workspace_path(raw: &str) -> Result<String, ContractErrorCategory> {
    lexical_canonicalize_workspace_path_detailed(raw).map_err(WorkspacePathError::category)
}

/// 返回默认的词法路径规范化回调。
#[must_use]
pub fn default_workspace_canonicalizer() -> WorkspaceCanonicalizer {
    Arc::new(lexical_canonicalize_workspace_path_detailed)
}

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

    /// 计算有效空闲自动卸载超时时长（优先采用测试覆写，`0` 表示关闭自动卸载）。
    #[must_use]
    pub fn effective_idle_timeout(self, override_dur: Option<Duration>) -> Option<Duration> {
        if let Some(dur) = override_dur {
            if dur.is_zero() { None } else { Some(dur) }
        } else if self.idle_reclaim_seconds == 0 {
            None
        } else {
            Some(Duration::from_secs(self.idle_reclaim_seconds))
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
    #[cfg(test)]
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

    /// 回退裁剪后将定序器同步重置为新代际及迁移后保留水位，并清空旧条目锚点映射。
    pub fn reset_to_generation(&mut self, generation: TimelineGeneration, last_event_seq: u64) {
        self.generation = generation;
        self.last_event_seq = last_event_seq.min(MAX_SAFE_TIMELINE_SEQ);
        self.anchor_by_key.clear();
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
    Delta(Box<CursorStreamFrame<TimelineDelta>>),
    /// 订阅游标落后或下游接收阻塞，触发流滞后降级。
    Lagged(StreamLaggedNotice),
    /// 目标会话已被彻底硬删除，订阅流须立即清理缓冲并向下游发送 `SessionDeleted` 终止。
    Deleted,
}

/// 已成功挂接单根会话增量流的订阅消费端句柄。
pub struct CursorSubscription {
    /// 当前会话定序器代际。
    pub generation: TimelineGeneration,
    /// 流事件异步接收端。
    pub events: replay::CursorEvents,
}

fn merge_display_session_options(
    observed: &BTreeMap<String, String>,
    retained: &BTreeMap<String, String>,
    pending: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut merged = observed.clone();
    for (k, v) in retained {
        merged.insert(k.clone(), v.clone());
    }
    for (k, v) in pending {
        merged.insert(k.clone(), v.clone());
    }
    merged
}

/// 会话跨空闲卸载内存配置快照（严格隔离“仅用于展示的底层观测态”、“尚未落定的显式覆写态”与“仅句柄内存生效需跨 `resume` 保持的显式覆写态”，D2）。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SessionConfigSnapshot {
    /// 底层观测或已生效落定的模型标识（仅用于界面展示，绝不在 `resume` 时作为显式覆写回传）。
    pub observed_model: Option<String>,
    /// 底层观测或已生效落定的权限模式标识（仅用于界面展示，绝不在 `resume` 时作为显式覆写回传）。
    pub observed_permission_mode: Option<String>,
    /// 底层观测或已生效落定的扩展会话选项集合（仅用于展示，绝不在 `resume` 时作为覆写回传）。
    pub observed_session_options: BTreeMap<String, String>,
    /// 仅由用户在建态非默认项或冷态 `session_config_update` 提交、尚未落定到底层的显式模型覆写。
    pub pending_override_model: Option<String>,
    /// 仅由用户在建态非默认项或冷态 `session_config_update` 提交、尚未落定到底层的显式权限模式覆写。
    pub pending_override_permission_mode: Option<String>,
    /// 仅由用户在建态非默认项或冷态 `session_config_update` 提交、尚未落定到底层的扩展会话选项覆写。
    pub pending_override_session_options: BTreeMap<String, String>,
    /// 创建或运行期明确生效且仅由句柄保存的模型覆写。
    pub retained_override_model: Option<String>,
    /// 创建或运行期明确生效且仅由句柄保存的权限模式覆写。
    pub retained_override_permission_mode: Option<String>,
    /// 创建或运行期明确生效且仅由句柄保存的扩展会话选项覆写。
    pub retained_override_session_options: BTreeMap<String, String>,
    /// 最近一次发现或同步的会话级驱动能力。
    pub capabilities: Option<HarnessCapabilities>,
    // 仅供执行体在重绑前检查首个同名描述，不参与界面投影或配置回放。
    original_options: Option<Vec<auriga_protocol::SessionOptionDescriptorWire>>,
}

impl SessionConfigSnapshot {
    /// 返回当前面向界面展示的模型标识（优先待下发显式覆写，其次运行期保留覆写，否则取底层观测态）。
    #[must_use]
    pub fn display_model(&self) -> Option<&str> {
        self.pending_override_model
            .as_deref()
            .or(self.retained_override_model.as_deref())
            .or(self.observed_model.as_deref())
    }

    /// 返回当前面向界面展示的权限模式标识（优先待下发显式覆写，其次运行期保留覆写，否则取底层观测态）。
    #[must_use]
    pub fn display_permission_mode(&self) -> Option<&str> {
        self.pending_override_permission_mode
            .as_deref()
            .or(self.retained_override_permission_mode.as_deref())
            .or(self.observed_permission_mode.as_deref())
    }

    /// 返回当前面向界面展示的扩展会话选项集合。
    #[must_use]
    pub fn display_session_options(&self) -> BTreeMap<String, String> {
        merge_display_session_options(
            &self.observed_session_options,
            &self.retained_override_session_options,
            &self.pending_override_session_options,
        )
    }
}

/// 单个活跃会话在控制面内存中的实时运行摘要快照。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionLiveSummary {
    /// 当前会话定序器代际。
    pub generation: TimelineGeneration,
    /// 是否正在运行轮次。
    pub is_running: bool,
    /// 当前待决权限审批数量。
    pub pending_approvals: u32,
    /// 当前共享输入队列排队数。
    pub queued_inputs: u32,
    /// 当前展示生效的模型标识。
    pub model: Option<String>,
    /// 当前展示生效的权限模式标识。
    pub permission_mode: Option<String>,
    /// 当前展示生效的扩展会话选项集合。
    pub session_options: BTreeMap<String, String>,
    /// 当前会话最新能力清单。
    pub capabilities: Option<HarnessCapabilities>,
    /// 活跃回合长时间静默无新输出时的内存态软提示（不落 `transcript.db`）。
    pub idle_warning: Option<TurnIdleWarningPayload>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PromptError {
    Other(ContractErrorCategory),
    Recovery(RecoveryError),
}

impl From<ContractErrorCategory> for PromptError {
    fn from(category: ContractErrorCategory) -> Self {
        Self::Other(category)
    }
}

impl From<PromptError> for ContractErrorCategory {
    fn from(error: PromptError) -> Self {
        match error {
            PromptError::Other(category) => category,
            PromptError::Recovery(error) => error.category(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActorCallError<E = ContractErrorCategory> {
    ActorClosed,
    Command(E),
}

impl ActorCallError {
    const fn into_contract_error(self) -> ContractErrorCategory {
        match self {
            Self::ActorClosed => ContractErrorCategory::InternalUnavailable,
            Self::Command(cat) => cat,
        }
    }
}

impl ActorCallError<PromptError> {
    fn into_prompt_error(self) -> PromptError {
        match self {
            Self::ActorClosed => ContractErrorCategory::InternalUnavailable.into(),
            Self::Command(error) => error,
        }
    }
}

/// 仅在 `test-support` 特性下提供的 `SessionActor` 提示词实际收序只读观测事件（严格脱敏，不含正文）。
#[cfg(feature = "test-support")]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PromptActorOrderEvent {
    /// 目标根会话唯一运行中的 `SessionActor` 实例编号。
    pub actor_instance_id: u64,
    /// 根会话标识。
    pub session_id: String,
    /// 该 `SessionActor` 内部单调递增的提示词接收序号（从 1 开始，在 `handle_prompt` 进入时分配）。
    pub prompt_recv_seq: u64,
    /// 客户端请求号（由控制面分派层透传，用于跨端与回执库关联）。
    pub request_id: Option<String>,
    /// 准入主体标识（如 `local:owner`）。
    pub client_id: String,
    /// 本次 `handle_prompt` 处理前队列条数。
    pub queued_before: usize,
    /// 本次 `handle_prompt` 处理后队列条数。
    pub queued_after: usize,
    /// 本次 `SessionActor` 串行裁决结果：`accepted_active` / `accepted_queued` / `rejected`。
    pub outcome: &'static str,
    /// 接纳时分配的 `run_id`（拒绝时为 `None`）。
    pub run_id: Option<String>,
    /// 拒绝时的契约错误分类（接纳时为 `None`）。
    pub error_category: Option<ContractErrorCategory>,
}

#[cfg(feature = "test-support")]
type PromptOrderObserverFn = Arc<dyn Fn(&PromptActorOrderEvent) + Send + Sync>;

#[cfg(feature = "test-support")]
static PROMPT_ORDER_OBSERVER: Mutex<Option<PromptOrderObserverFn>> = Mutex::new(None);

/// 卸载 `SessionActor` 提示词收序只读观察器的 RAII 守卫（仅 `test-support` 特性下编译）。
#[cfg(feature = "test-support")]
pub struct PromptOrderObserverGuard {
    previous: Option<PromptOrderObserverFn>,
}

#[cfg(feature = "test-support")]
impl Drop for PromptOrderObserverGuard {
    fn drop(&mut self) {
        if let Ok(mut slot) = PROMPT_ORDER_OBSERVER.lock() {
            *slot = self.previous.take();
        }
    }
}

/// 注册 `SessionActor` 提示词收序只读观察回调（仅 `test-support`，无业务副作用）。
#[cfg(feature = "test-support")]
#[must_use]
pub fn install_prompt_order_observer<F>(observer: F) -> PromptOrderObserverGuard
where
    F: Fn(&PromptActorOrderEvent) + Send + Sync + 'static,
{
    let next: PromptOrderObserverFn = Arc::new(observer);
    let previous = PROMPT_ORDER_OBSERVER
        .lock()
        .ok()
        .and_then(|mut slot| slot.replace(next));
    PromptOrderObserverGuard { previous }
}

enum ActorCommand {
    Prompt {
        started: Arc<AtomicBool>,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: LeaseOwner,
        #[cfg(feature = "test-support")]
        request_id: Option<String>,
        reply: oneshot::Sender<Result<SessionPromptAcceptedResult, PromptError>>,
    },
    Steer {
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: LeaseOwner,
        started: Arc<AtomicBool>,
        reply: oneshot::Sender<Result<SessionSteeredResult, ContractErrorCategory>>,
    },
    Revert {
        before_turn_index: u32,
        reply: oneshot::Sender<Result<SessionRevertedResult, ContractErrorCategory>>,
    },
    Review {
        target: ReviewTargetWire,
        reply: oneshot::Sender<Result<SessionReviewStartedResult, ContractErrorCategory>>,
    },
    UpdateConfig {
        params: SessionConfigUpdateParams,
        update: Arc<ConfigUpdate>,
        reply: oneshot::Sender<Result<(), ContractErrorCategory>>,
    },
    RefreshFork {
        check: crate::ports::harness::ForkDenialCheck,
        reply: oneshot::Sender<()>,
    },
    InspectForFork {
        reply: oneshot::Sender<Result<(String, HarnessCapabilities), ContractErrorCategory>>,
    },
    ApprovalDecide {
        approval_id: String,
        decision: PermissionDecisionInput,
        source_channel: ApprovalSourceChannel,
        source_actor: String,
        reply: oneshot::Sender<Result<ApprovalDecidedResult, ContractErrorCategory>>,
    },
    ElicitationRespond {
        elicitation_id: String,
        decision: ElicitationDecisionInput,
        is_local_owner: bool,
        reply: oneshot::Sender<Result<ElicitationRespondedResult, ContractErrorCategory>>,
    },
    ElicitationOpenUrl {
        elicitation_id: String,
        reply: oneshot::Sender<Result<ElicitationOpenUrlResult, ContractErrorCategory>>,
    },
    Cancel {
        reply: oneshot::Sender<Result<(), ContractErrorCategory>>,
    },
    Subscribe {
        resume_cursor: Option<StreamResumeCursor>,
        reply: oneshot::Sender<Result<CursorSubscription, ContractErrorCategory>>,
    },
    ResumeOnly {
        started: Arc<AtomicBool>,
        reply: oneshot::Sender<Result<TimelineGeneration, PromptError>>,
    },
    TryIdleShutdown {
        reply: oneshot::Sender<()>,
    },
    ClearRetainedConfigOverrides {
        reply: oneshot::Sender<()>,
    },
    DeleteShutdown,
    Shutdown,
}

#[derive(Clone)]
struct SessionActorHandle {
    actor_instance_id: u64,
    harness_id: String,
    canonical_workspace_path: String,
    attaching: Option<watch::Sender<()>>,
    tx: mpsc::Sender<ActorCommand>,
    exit_done: watch::Receiver<bool>,
    join: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl SessionActorHandle {
    /// 等待执行体正常退出完成，或在执行体异常中止（`watch::Sender` 与 `mpsc::Receiver` 均已析构）时立刻唤醒。
    async fn wait_exit_signal(&self) {
        let mut rx = self.exit_done.clone();
        while !*rx.borrow() {
            if rx.changed().await.is_err() {
                // 兼容仅持有 `mpsc::Receiver` 的单元测试句柄：仅在接收端亦已关闭时视为执行体终止。
                self.tx.closed().await;
                break;
            }
        }
    }

    /// 向执行体投递命令并等待应答。
    ///
    /// 在发送与等待应答两阶段均监听执行体退出信号，避免在途 `Permit` 交错或执行体异常中止
    /// 导致 `reply_tx` 滞留 `Chan` 链表时调用方永久挂起。
    async fn send_and_recv<T>(
        &self,
        cmd: ActorCommand,
        reply_rx: oneshot::Receiver<T>,
    ) -> Option<T> {
        let sent = tokio::select! {
            biased;
            res = self.tx.send(cmd) => res.is_ok(),
            () = self.wait_exit_signal() => false,
        };
        if !sent {
            return None;
        }
        tokio::pin!(reply_rx);
        tokio::select! {
            biased;
            res = &mut reply_rx => res.ok(),
            () = self.wait_exit_signal() => reply_rx.try_recv().ok(),
        }
    }

    async fn prompt_with_options(
        &self,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: LeaseOwner,
        #[cfg(feature = "test-support")] request_id: Option<String>,
    ) -> Result<SessionPromptAcceptedResult, ActorCallError<PromptError>> {
        let started = Arc::new(AtomicBool::new(false));
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::Prompt {
                    text,
                    attachment_blob_ids,
                    options,
                    submitted_by,
                    #[cfg(feature = "test-support")]
                    request_id,
                    started: Arc::clone(&started),
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            // 回收可能丢弃邮箱中未处理的命令。仅在执行体尚未接手时允许重新投递。
            None if !started.load(Ordering::Acquire) => Err(ActorCallError::ActorClosed),
            None => Err(ActorCallError::Command(
                ContractErrorCategory::InternalUnavailable.into(),
            )),
        }
    }

    async fn steer(
        &self,
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: LeaseOwner,
    ) -> Result<SessionSteeredResult, ActorCallError> {
        let started = Arc::new(AtomicBool::new(false));
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::Steer {
                    text,
                    attachment_blob_ids,
                    submitted_by,
                    started: Arc::clone(&started),
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None if !started.load(Ordering::Acquire) => Err(ActorCallError::ActorClosed),
            // 接手后可能已经认领附件或交付追加，丢失应答不能当作未投递。
            None => Err(ActorCallError::Command(
                ContractErrorCategory::InternalUnavailable,
            )),
        }
    }

    async fn revert(
        &self,
        before_turn_index: u32,
    ) -> Result<SessionRevertedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::Revert {
                    before_turn_index,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn review(
        &self,
        target: ReviewTargetWire,
    ) -> Result<SessionReviewStartedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::Review {
                    target,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn update_config(
        &self,
        params: SessionConfigUpdateParams,
        update: Arc<ConfigUpdate>,
    ) -> Result<(), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::UpdateConfig {
                    params,
                    update,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(())) => Ok(()),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn refresh_fork(&self, check: crate::ports::harness::ForkDenialCheck) {
        let (reply_tx, reply_rx) = oneshot::channel();
        let _ = self
            .send_and_recv(
                ActorCommand::RefreshFork {
                    check,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await;
    }

    async fn inspect_for_fork(&self) -> Result<(String, HarnessCapabilities), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(ActorCommand::InspectForFork { reply: reply_tx }, reply_rx)
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn approval_decide(
        &self,
        approval_id: String,
        decision: PermissionDecisionInput,
        source_channel: ApprovalSourceChannel,
        source_actor: String,
    ) -> Result<ApprovalDecidedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::ApprovalDecide {
                    approval_id,
                    decision,
                    source_channel,
                    source_actor,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn cancel(&self) -> Result<(), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(ActorCommand::Cancel { reply: reply_tx }, reply_rx)
            .await
        {
            Some(Ok(())) => Ok(()),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn subscribe(
        &self,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::Subscribe {
                    resume_cursor,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(sub)) => Ok(sub),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn resume_only(&self) -> Result<TimelineGeneration, ActorCallError<PromptError>> {
        let started = Arc::new(AtomicBool::new(false));
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::ResumeOnly {
                    started: Arc::clone(&started),
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(generation)) => Ok(generation),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            // 回收可能丢弃邮箱中未处理的命令。仅在执行体尚未接手时允许重新投递。
            None if !started.load(Ordering::Acquire) => Err(ActorCallError::ActorClosed),
            None => Err(ActorCallError::Command(
                ContractErrorCategory::InternalUnavailable.into(),
            )),
        }
    }

    async fn elicitation_respond(
        &self,
        elicitation_id: String,
        decision: ElicitationDecisionInput,
        is_local_owner: bool,
    ) -> Result<ElicitationRespondedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::ElicitationRespond {
                    elicitation_id,
                    decision,
                    is_local_owner,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn elicitation_open_url(
        &self,
        elicitation_id: String,
    ) -> Result<ElicitationOpenUrlResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        match self
            .send_and_recv(
                ActorCommand::ElicitationOpenUrl {
                    elicitation_id,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await
        {
            Some(Ok(res)) => Ok(res),
            Some(Err(cat)) => Err(ActorCallError::Command(cat)),
            None => Err(ActorCallError::ActorClosed),
        }
    }

    async fn try_idle_shutdown(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        let _ = self
            .send_and_recv(ActorCommand::TryIdleShutdown { reply: reply_tx }, reply_rx)
            .await;
    }

    async fn clear_retained_config_overrides(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        let _ = self
            .send_and_recv(
                ActorCommand::ClearRetainedConfigOverrides { reply: reply_tx },
                reply_rx,
            )
            .await;
    }

    async fn delete_shutdown(&self) {
        tokio::select! {
            biased;
            _ = self.tx.send(ActorCommand::DeleteShutdown) => {}
            () = self.wait_exit_signal() => {}
        }
        self.wait_exit().await;
    }

    async fn shutdown(&self) {
        tokio::select! {
            biased;
            _ = self.tx.send(ActorCommand::Shutdown) => {}
            () = self.wait_exit_signal() => {}
        }
        self.wait_exit().await;
    }

    async fn wait_exit(&self) {
        self.wait_exit_signal().await;
        let handle = self.join.lock().ok().and_then(|mut g| g.take());
        if let Some(h) = handle {
            let _ = h.await;
        }
    }
}

struct PendingApproval {
    approval_id: String,
    subagent_session_id: Option<String>,
    tool_call_id: String,
    tool_name: String,
    options: Vec<HarnessPermissionOption>,
    responder: oneshot::Sender<HarnessPermissionDecision>,
    response_committed: oneshot::Receiver<bool>,
    turn_index: u32,
}

#[derive(Clone)]
struct QueuedPrompt {
    run_id: String,
    text: String,
    attachment_blob_ids: Vec<String>,
    options: TurnPromptOptions,
    _submitted_by: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DispatchPromptError {
    BeforeUserPrompt(PromptError),
    AfterUserPrompt(ContractErrorCategory),
}

impl DispatchPromptError {
    fn into_prompt_error(self) -> PromptError {
        match self {
            Self::BeforeUserPrompt(error) => error,
            Self::AfterUserPrompt(category) => category.into(),
        }
    }
}

struct ActorContext {
    actor_instance_id: u64,
    session_id: String,
    workspace_path: String,
    harness_id: String,
    native_lifecycle: HarnessNativeLifecycle,
    native_session_id: Option<String>,
    capabilities: HarnessCapabilities,
    // 首次隐藏选项时保留建连描述，防止同名的次项变为新的准入依据。
    original_options: Option<Vec<auriga_protocol::SessionOptionDescriptorWire>>,
    observed_model: Option<String>,
    observed_permission_mode: Option<String>,
    observed_session_options: BTreeMap<String, String>,
    pending_override_model: Option<String>,
    pending_override_permission_mode: Option<String>,
    pending_override_session_options: BTreeMap<String, String>,
    retained_override_model: Option<String>,
    retained_override_permission_mode: Option<String>,
    retained_override_session_options: BTreeMap<String, String>,
    idle_warning: Option<TurnIdleWarningPayload>,
    sequencer: SessionEventSequencer,
    publisher: crate::domain::extensions::Publisher,
    anchor_created_at_ms: HashMap<u64, i64>,
    allocator: Arc<TimelineGenerationAllocator>,
    replay_ring: ReplayRing,
    next_sub_id: u64,
    subscribers: HashMap<u64, replay::Subscriber>,
    harness: Option<Arc<dyn HarnessSessionHandle>>,
    harness_events: Option<mpsc::Receiver<HarnessStreamEvent>>,
    active_run_id: Option<String>,
    current_turn_native_id: Option<String>,
    turn_anchors: BTreeMap<u32, String>,
    max_queued_inputs: usize,
    queued_prompts: VecDeque<QueuedPrompt>,
    pending_approvals: BTreeMap<String, PendingApproval>,
    elicitations: ElicitationTracker,
    subagent_turns: HashMap<String, u32>,
    approval_audit_finalizer: Option<JoinHandle<()>>,
    stop_approval_audit: CancellationToken,
    next_run_seq: u64,
    next_diagnostic_notice_seq: u64,
    turn_index: u32,
    reserved_turns_after_active: u32,
    prompt_seq: u64,
    #[cfg(feature = "test-support")]
    prompt_recv_seq: u64,
    is_dirty: bool,
    last_activity: tokio::time::Instant,
    standard_idle_timeout: Option<Duration>,
    idle_notice_pending: bool,
    idle_backoff_until: Option<tokio::time::Instant>,
    idle_tx: mpsc::Sender<(String, u64)>,
    control_store: Arc<dyn ControlStore>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    blob_lease: Arc<dyn BlobLeasePort>,
    harness_port: Arc<dyn HarnessPort>,
    external_browser_port: Arc<dyn ExternalBrowserPort>,
    live_summaries: Arc<Mutex<HashMap<String, (u64, SessionLiveSummary)>>>,
    session_configs: Arc<Mutex<HashMap<String, SessionConfigSnapshot>>>,
    supervisor: Weak<Supervisor>,
    reclaim_state: ReclaimState,
    hot_capacity: usize,
    hot_signal: Option<Arc<Notify>>,
    attaching: Option<watch::Sender<()>>,
    watch_tx: Arc<SessionRevisions>,
    extensions: Arc<std::sync::OnceLock<Arc<crate::domain::extensions::Broadcast>>>,
    attention: Arc<AttentionTracker>,
}

enum ReclaimState {
    Ready,
    Deleting(CancellationToken),
    Closing,
}

enum ReclaimTrigger {
    IdleTimeout,
    Resource,
}

impl ActorContext {
    fn touch_activity(&mut self) {
        self.reset_idle_timer();
        self.update_hot(true);
    }

    fn reset_idle_timer(&mut self) {
        self.last_activity = tokio::time::Instant::now();
        self.idle_notice_pending = false;
        self.idle_backoff_until = None;
    }

    fn effective_display_model(&self) -> Option<&str> {
        self.pending_override_model
            .as_deref()
            .or(self.retained_override_model.as_deref())
            .or(self.observed_model.as_deref())
    }

    fn effective_display_permission_mode(&self) -> Option<&str> {
        self.pending_override_permission_mode
            .as_deref()
            .or(self.retained_override_permission_mode.as_deref())
            .or(self.observed_permission_mode.as_deref())
    }

    fn effective_display_session_options(&self) -> BTreeMap<String, String> {
        merge_display_session_options(
            &self.observed_session_options,
            &self.retained_override_session_options,
            &self.pending_override_session_options,
        )
    }

    fn record_applied_config_patch(&mut self, patch: SessionOptionPatch, retain_on_resume: bool) {
        // 原生已保存的新值取代同一字段的旧易失覆写。未确认的字段仍按原意图恢复。
        if let Some(model_id) = patch.model {
            self.observed_model = Some(model_id.clone());
            self.pending_override_model = None;
            self.retained_override_model = retain_on_resume.then_some(model_id);
        }
        if let Some(mode_id) = patch.permission_mode {
            self.observed_permission_mode = Some(mode_id.clone());
            self.pending_override_permission_mode = None;
            self.retained_override_permission_mode = retain_on_resume.then_some(mode_id);
        }
        for (key, value) in patch.session_options {
            self.observed_session_options
                .insert(key.clone(), value.clone());
            self.pending_override_session_options.remove(&key);
            if retain_on_resume {
                self.retained_override_session_options.insert(key, value);
            } else {
                self.retained_override_session_options.remove(&key);
            }
        }
    }

    fn clear_idle_warning(&mut self) -> bool {
        self.idle_warning.take().is_some()
    }

    const fn active_idle_timeout(&self) -> Option<Duration> {
        self.standard_idle_timeout
    }

    fn is_idle_for_reclaim(&self) -> bool {
        self.active_run_id.is_none()
            && self.pending_approvals.is_empty()
            && self.elicitations.is_empty()
            && self.queued_prompts.is_empty()
    }

    fn idle_sleep_deadline(&self) -> Option<tokio::time::Instant> {
        if self.attaching.is_some() || !matches!(self.reclaim_state, ReclaimState::Ready) {
            return None;
        }
        let timeout = self.active_idle_timeout()?;
        if self.idle_notice_pending || !self.is_idle_for_reclaim() {
            return None;
        }
        let target = self.last_activity + timeout;
        Some(match self.idle_backoff_until {
            Some(backoff) if backoff > target => backoff,
            _ => target,
        })
    }

    fn can_idle_shutdown_now(&self) -> bool {
        self.is_idle_for_reclaim()
            && self
                .active_idle_timeout()
                .is_some_and(|dur| self.last_activity.elapsed() >= dur)
    }

    fn notify_idle_reclaim_due(&mut self) {
        if self.idle_notice_pending || !self.is_idle_for_reclaim() {
            return;
        }
        let Some(dur) = self.active_idle_timeout() else {
            return;
        };
        let elapsed = self.last_activity.elapsed();
        if elapsed < dur {
            let remaining = dur.saturating_sub(elapsed).max(Duration::from_millis(2));
            self.idle_backoff_until = Some(tokio::time::Instant::now() + remaining);
            return;
        }
        match self
            .idle_tx
            .try_send((self.session_id.clone(), self.actor_instance_id))
        {
            Ok(()) => {
                self.idle_notice_pending = true;
                self.idle_backoff_until = None;
            }
            Err(_) => {
                self.idle_backoff_until =
                    Some(tokio::time::Instant::now() + Duration::from_millis(50));
            }
        }
    }

    fn persist_session_config_snapshot(&self) {
        let snap = SessionConfigSnapshot {
            observed_model: self.observed_model.clone(),
            observed_permission_mode: self.observed_permission_mode.clone(),
            observed_session_options: self.observed_session_options.clone(),
            pending_override_model: self.pending_override_model.clone(),
            pending_override_permission_mode: self.pending_override_permission_mode.clone(),
            pending_override_session_options: self.pending_override_session_options.clone(),
            retained_override_model: self.retained_override_model.clone(),
            retained_override_permission_mode: self.retained_override_permission_mode.clone(),
            retained_override_session_options: self.retained_override_session_options.clone(),
            capabilities: Some(self.capabilities.clone()),
            original_options: self.original_options.clone(),
        };
        if let Ok(mut guard) = self.session_configs.lock() {
            guard.insert(self.session_id.clone(), snap);
        }
    }

    fn sync_live_state_and_bump_watch(&self) {
        let summary = SessionLiveSummary {
            generation: self.sequencer.generation(),
            is_running: self.active_run_id.is_some(),
            pending_approvals: u32::try_from(self.pending_approvals.len()).unwrap_or(u32::MAX),
            queued_inputs: u32::try_from(self.queued_prompts.len()).unwrap_or(u32::MAX),
            model: self.effective_display_model().map(str::to_owned),
            permission_mode: self.effective_display_permission_mode().map(str::to_owned),
            session_options: self.effective_display_session_options(),
            capabilities: Some(self.capabilities.clone()),
            idle_warning: self.idle_warning,
        };
        if let Ok(mut guard) = self.live_summaries.lock() {
            let can_write = match guard.get(&self.session_id) {
                Some((inst, _)) => *inst == self.actor_instance_id,
                None => true,
            };
            if can_write {
                guard.insert(self.session_id.clone(), (self.actor_instance_id, summary));
            }
        }
        self.watch_tx.sessions_changed();
    }

    async fn prepare_revert(&self, before_turn_index: u32) -> Result<(), ContractErrorCategory> {
        let root = self.session_id.clone();
        let generation = self.sequencer.generation();
        let sink = self.snapshot_sink.clone();
        tokio::task::spawn_blocking(move || {
            sink.begin_change(&root, Some((generation, before_turn_index)))
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        Ok(())
    }
    async fn handle_revert(
        &mut self,
        before_turn_index: u32,
    ) -> Result<SessionRevertedResult, ContractErrorCategory> {
        self.reset_idle_timer();
        if self.active_run_id.is_some()
            || !self.queued_prompts.is_empty()
            || !self.pending_approvals.is_empty()
            || !self.elicitations.is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !self.capabilities.supports_revert {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let Some(before_native_turn_id) = self.turn_anchors.get(&before_turn_index).cloned() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Some(native_id) = self.native_session_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        self.prepare_revert(before_turn_index).await?;
        let result = if let Some(handle) = self.harness.as_ref().map(Arc::clone) {
            self.touch_activity();
            handle
                .revert_thread(&before_native_turn_id)
                .await
                .inspect_err(|e| {
                    if *e == ContractErrorCategory::CapabilityUnsupported {
                        self.refresh_denial(|c| &mut c.supports_revert);
                    }
                })
        } else {
            let spec = HarnessLaunchSpec {
                harness_id: self.harness_id.clone(),
                workspace_path: self.workspace_path.clone(),
                root_session_id: Some(self.session_id.clone()),
            };
            self.harness_port
                .revert_thread(spec, native_id, before_native_turn_id)
                .await
        };
        if let Err(category) = result {
            if !matches!(
                category,
                ContractErrorCategory::InternalUnavailable | ContractErrorCategory::Unknown
            ) {
                let sink = self.snapshot_sink.clone();
                let root = self.session_id.clone();
                tokio::task::spawn_blocking(move || sink.abort_revert(&root))
                    .await
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
            }
            return Err(category);
        }
        // 先排空前序异步落盘并上抛真实写错，防写失败后伪造新代际；随后在单事务内裁剪并清理脏标记。
        let sink_flush = Arc::clone(&self.snapshot_sink);
        let sid_flush = self.session_id.clone();
        let flush_res = tokio::time::timeout(
            STORE_BRIDGE_TIMEOUT,
            tokio::task::spawn_blocking(move || sink_flush.flush_pending_keep_dirty(&sid_flush)),
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if flush_res.is_err() {
            return Err(ContractErrorCategory::InternalUnavailable);
        }

        let new_gen = self
            .allocator
            .allocate()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let sink_revert = Arc::clone(&self.snapshot_sink);
        let sid_revert = self.session_id.clone();
        let report = tokio::time::timeout(
            STORE_BRIDGE_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                sink_revert.revert_session_turns(&sid_revert, new_gen, before_turn_index)
            }),
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;

        self.is_dirty = false;
        self.turn_index = before_turn_index;
        self.reserved_turns_after_active = 0;
        self.current_turn_native_id = None;
        self.turn_anchors = report.preserved_anchors.into_iter().collect();
        self.anchor_created_at_ms.clear();
        self.sequencer
            .reset_to_generation(new_gen, report.last_event_seq);
        self.replay_ring.clear();
        for subscriber in self.subscribers.values_mut() {
            subscriber.reset(new_gen);
        }
        self.sync_live_state_and_bump_watch();

        Ok(SessionRevertedResult {
            session_id: self.session_id.clone(),
            generation: new_gen,
            reverted_to_turn_index: before_turn_index,
            filesystem_unchanged: true,
        })
    }

    async fn handle_review(
        &mut self,
        target: ReviewTargetWire,
    ) -> Result<SessionReviewStartedResult, ContractErrorCategory> {
        self.reset_idle_timer();
        if self.active_run_id.is_some()
            || !self.queued_prompts.is_empty()
            || !self.pending_approvals.is_empty()
            || !self.elicitations.is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        match &target {
            ReviewTargetWire::BaseBranch { branch } if branch.trim().is_empty() => {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            ReviewTargetWire::Commit { sha, .. } if sha.trim().is_empty() => {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            ReviewTargetWire::Custom { instructions } if instructions.trim().is_empty() => {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            _ => {}
        }
        self.operation_capabilities(crate::ports::harness::ColdOperation::Review)
            .await?;
        let handle = self.ensure_harness_ready().await?;
        if !self.capabilities.supports_review
            || handle
                .dispatch_capabilities()
                .is_some_and(|c| !c.supports_review)
        {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        self.next_run_seq = self.next_run_seq.wrapping_add(1);
        let run_id = format!("rev_{}_{}", self.session_id, self.next_run_seq);
        self.admit_execution(&run_id).await?;
        self.active_run_id = Some(run_id.clone());
        self.touch_activity();
        self.sync_live_state_and_bump_watch();
        let review_summary = match &target {
            ReviewTargetWire::UncommittedChanges => "[代码审查] 未提交工作区改动".to_owned(),
            ReviewTargetWire::BaseBranch { branch } => {
                format!("[代码审查] 基准分支：{branch}")
            }
            ReviewTargetWire::Commit { sha, .. } => {
                let short_sha: String = sha.chars().take(12).collect();
                format!("[代码审查] 提交：{short_sha}")
            }
            ReviewTargetWire::Custom { .. } => "[代码审查] 自定义审查指令".to_owned(),
        };
        if let Err(err) = handle.start_review(target).await {
            if err == ContractErrorCategory::CapabilityUnsupported {
                self.refresh_denial(|c| &mut c.supports_review);
            }
            self.active_run_id = None;
            self.sync_live_state_and_bump_watch();
            return Err(err);
        }
        self.prompt_seq = self.prompt_seq.wrapping_add(1);
        let user_item_key = format!("review_{}", self.prompt_seq);
        let turn_index = self.turn_index;
        self.emit_delta(
            Some(&user_item_key),
            TimelineDelta {
                display: None,
                item_key: user_item_key.clone(),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(review_summary),
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
        self.attention.clear_session_failed(&self.session_id);
        Ok(SessionReviewStartedResult {
            session_id: self.session_id.clone(),
            run_id,
            generation: self.sequencer.generation(),
        })
    }

    async fn handle_resume_only(&mut self) -> Result<TimelineGeneration, PromptError> {
        self.reset_idle_timer();
        let _ = self.ensure_harness_ready().await?;
        Ok(self.sequencer.generation())
    }

    async fn handle_delete_shutdown(&mut self) {
        for (_, subscriber) in self.subscribers.drain() {
            subscriber.deleted();
        }
        self.queued_prompts.clear();
        let drained = std::mem::take(&mut self.pending_approvals);
        for (_, pending) in drained {
            let _ = pending.responder.send(HarnessPermissionDecision::Cancelled);
        }
        for pending in self.elicitations.drain_all() {
            let _ = pending
                .responder
                .send(HarnessElicitationDecision::Cancelled);
        }
        self.attention.clear_session_attention(&self.session_id);
        self.release_hot();
        if let Some(handle) = self.harness.take() {
            let _ = handle.shutdown().await;
        }
        self.harness_events = None;
        self.active_run_id = None;
        self.clear_idle_warning();
        self.is_dirty = false;
        if let Ok(mut guard) = self.live_summaries.lock()
            && guard
                .get(&self.session_id)
                .is_some_and(|(inst, _)| *inst == self.actor_instance_id)
        {
            guard.remove(&self.session_id);
        }
        if let Ok(mut configs) = self.session_configs.lock() {
            configs.remove(&self.session_id);
        }
        self.watch_tx.sessions_changed();
    }

    async fn handle_inspect_for_fork(
        &mut self,
    ) -> Result<(String, HarnessCapabilities), ContractErrorCategory> {
        if self.active_run_id.is_some()
            || !self.queued_prompts.is_empty()
            || !self.pending_approvals.is_empty()
            || !self.elicitations.is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let Some(native_id) = self.native_session_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        self.operation_capabilities(crate::ports::harness::ColdOperation::Fork)
            .await?;
        let mut caps = self.capabilities.clone();
        caps.supports_fork = true;
        Ok((native_id, caps))
    }

    async fn cold_session_capabilities(&self) -> SessionCapabilities {
        // 已绑定的原生会话需由恢复响应确认，不能套用同一目录的新建结论。
        self.harness_port
            .session_capabilities(
                &self.harness_id,
                self.native_session_id
                    .is_none()
                    .then_some(self.workspace_path.as_str()),
            )
            .await
    }

    async fn handle_update_config(
        &mut self,
        params: SessionConfigUpdateParams,
    ) -> Result<(), ContractErrorCategory> {
        let mut patch = SessionOptionPatch::from(validate_session_config_syntax(&params)?);
        self.check_original_options(&patch.session_options, SessionOptionScopeWire::Session)?;
        if self.harness.is_none()
            && (patch.permission_mode.is_some() || !patch.session_options.is_empty())
        {
            let snapshot = self.cold_session_capabilities().await;
            validate_options_for_scope_detailed(
                &patch.session_options,
                SessionOptionScopeWire::Session,
                &snapshot.capabilities,
                false,
            )
            .map_err(SessionConfigValidationError::category)?;
            if patch.permission_mode.is_some()
                && snapshot.permission_source == PermissionModeSource::Pending
            {
                self.open_harness(patch, snapshot).await?;
                self.publish_config_update();
                return Ok(());
            }
            validate_session_override_patch(&mut patch, &snapshot.capabilities)?;
        } else {
            validate_session_override_patch(&mut patch, &self.capabilities)?;
        }

        if let Some(handle) = self.harness.as_ref().map(Arc::clone) {
            let retain_on_resume = handle.requires_runtime_config_reapply_on_resume();
            match handle.set_session_config(&patch).await {
                Ok(()) => self.record_applied_config_patch(patch, retain_on_resume),
                Err(error) => {
                    if !error.applied_patch.is_empty() {
                        self.record_applied_config_patch(error.applied_patch, retain_on_resume);
                        self.publish_config_update();
                    } else if error.category == ContractErrorCategory::CapabilityUnsupported {
                        self.refresh_config_denial(&patch);
                    }
                    return Err(error.category);
                }
            }
        } else {
            if let Some(model_id) = patch.model {
                self.pending_override_model = Some(model_id);
            }
            if let Some(mode_id) = patch.permission_mode {
                self.pending_override_permission_mode = Some(mode_id);
            }
            self.pending_override_session_options
                .extend(patch.session_options);
        }
        self.publish_config_update();
        Ok(())
    }

    fn publish_config_update(&mut self) {
        self.persist_session_config_snapshot();
        self.touch_activity();
        self.sync_live_state_and_bump_watch();
    }

    async fn handle_shutdown(&mut self) {
        self.clear_idle_warning();
        if self.active_run_id.is_some() {
            self.active_run_id = None;
            self.advance_turn_past_active();
        }
        self.drain_queued_prompts_as_cancelled();
        self.fail_close_pending_approvals();
        self.fail_close_pending_elicitations();
        self.stop_approval_audit.cancel();
        self.release_hot();
        if let Some(handle) = self.harness.take() {
            let _ = handle.shutdown().await;
        }
        if let Some(task) = self.approval_audit_finalizer.take() {
            let _ = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, task).await;
        }
        self.harness_events = None;
        if self.is_dirty {
            self.is_dirty = !self.snapshot_sink.try_flush_clean(
                &self.session_id,
                self.sequencer.generation(),
                self.sequencer.current_watermark().last_event_seq(),
            );
        }
        self.sync_live_state_and_bump_watch();
        self.subscribers.clear();
    }
}

fn refresh_observed_config_value(
    observed: &mut Option<String>,
    reported: Option<String>,
    default: Option<&str>,
    is_resume: bool,
) {
    if is_resume && reported.is_some() {
        *observed = reported;
    } else if observed.is_none() {
        *observed = reported.or_else(|| default.map(str::to_owned));
    }
}

fn to_wire_options(options: &[HarnessPermissionOption]) -> Vec<PermissionOptionWire> {
    options
        .iter()
        .map(|opt| PermissionOptionWire {
            option_id: opt.option_id.clone(),
            option_id_raw_json: opt.option_id_raw_json.clone(),
            label: opt.label.clone(),
            kind: opt.kind.clone(),
            raw_json: opt.raw_json.clone(),
        })
        .collect()
}

#[allow(clippy::too_many_lines)]
async fn dispatch_actor_command(
    ctx: &mut ActorContext,
    rx: &mut mpsc::Receiver<ActorCommand>,
    cmd: ActorCommand,
) -> bool {
    match cmd {
        ActorCommand::Prompt {
            started,
            text,
            attachment_blob_ids,
            options,
            submitted_by,
            #[cfg(feature = "test-support")]
            request_id,
            reply,
        } => {
            started.store(true, Ordering::Release);
            #[cfg(feature = "test-support")]
            let (recv_seq, queued_before, had_active_run, client_id) = {
                ctx.prompt_recv_seq = ctx.prompt_recv_seq.saturating_add(1);
                (
                    ctx.prompt_recv_seq,
                    ctx.queued_prompts.len(),
                    ctx.active_run_id.is_some(),
                    submitted_by.client_id.clone(),
                )
            };
            let res = ctx
                .handle_prompt(text, attachment_blob_ids, options, submitted_by)
                .await;
            #[cfg(feature = "test-support")]
            {
                let observer = PROMPT_ORDER_OBSERVER
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone());
                if let Some(observe) = observer {
                    let (outcome, run_id, error_category) = match &res {
                        Ok(accepted) => (
                            if had_active_run {
                                "accepted_queued"
                            } else {
                                "accepted_active"
                            },
                            Some(accepted.run_id.clone()),
                            None,
                        ),
                        Err(err) => (
                            "rejected",
                            None,
                            Some(match err {
                                PromptError::Other(category) => *category,
                                PromptError::Recovery(rec) => rec.category(),
                            }),
                        ),
                    };
                    let event = PromptActorOrderEvent {
                        actor_instance_id: ctx.actor_instance_id,
                        session_id: ctx.session_id.clone(),
                        prompt_recv_seq: recv_seq,
                        request_id,
                        client_id,
                        queued_before,
                        queued_after: ctx.queued_prompts.len(),
                        outcome,
                        run_id,
                        error_category,
                    };
                    observe(&event);
                }
            }
            let _ = reply.send(res);
            true
        }
        ActorCommand::Steer {
            text,
            attachment_blob_ids,
            submitted_by,
            started,
            reply,
        } => {
            started.store(true, Ordering::Release);
            let res = ctx
                .handle_steer(text, attachment_blob_ids, &submitted_by)
                .await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::Revert {
            before_turn_index,
            reply,
        } => {
            let res = ctx.handle_revert(before_turn_index).await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::Review { target, reply } => {
            let res = ctx.handle_review(target).await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::UpdateConfig {
            params,
            update,
            reply,
        } => {
            let res = if update.is_current() {
                ctx.handle_update_config(params).await
            } else {
                Err(ContractErrorCategory::InvalidRequest)
            };
            let _ = reply.send(res);
            true
        }
        ActorCommand::RefreshFork { check, reply } => {
            ctx.refresh_fork_denial(check);
            let _ = reply.send(());
            true
        }
        ActorCommand::InspectForFork { reply } => {
            let res = ctx.handle_inspect_for_fork().await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::ApprovalDecide {
            approval_id,
            decision,
            source_channel,
            source_actor,
            reply,
        } => {
            let res = ctx
                .handle_approval_decide(approval_id, decision, source_channel, source_actor)
                .await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::ElicitationRespond {
            elicitation_id,
            decision,
            is_local_owner,
            reply,
        } => {
            let res = ctx
                .handle_elicitation_respond(elicitation_id, decision, is_local_owner)
                .await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::ElicitationOpenUrl {
            elicitation_id,
            reply,
        } => {
            let res = ctx.handle_elicitation_open_url(elicitation_id).await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::Cancel { reply } => {
            let res = ctx.handle_cancel().await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::Subscribe {
            resume_cursor,
            reply,
        } => {
            let sub = ctx.handle_subscribe(resume_cursor);
            let _ = reply.send(Ok(sub));
            true
        }
        ActorCommand::ResumeOnly { started, reply } => {
            started.store(true, Ordering::Release);
            let res = ctx.handle_resume_only().await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::TryIdleShutdown { reply } => {
            ctx.idle_notice_pending = false;
            ctx.idle_backoff_until = None;
            let closed = ctx.reclaim_if_needed(ReclaimTrigger::IdleTimeout).await;
            let _ = reply.send(());
            !closed
        }
        ActorCommand::ClearRetainedConfigOverrides { reply } => {
            ctx.pending_override_model = None;
            ctx.pending_override_permission_mode = None;
            ctx.pending_override_session_options.clear();
            ctx.retained_override_model = None;
            ctx.retained_override_permission_mode = None;
            ctx.retained_override_session_options.clear();
            let _ = reply.send(());
            true
        }
        ActorCommand::DeleteShutdown => {
            rx.close();
            ctx.handle_delete_shutdown().await;
            false
        }
        ActorCommand::Shutdown => {
            rx.close();
            ctx.handle_shutdown().await;
            false
        }
    }
}

async fn run_session_actor(
    mut ctx: ActorContext,
    mut rx: mpsc::Receiver<ActorCommand>,
    cancel: CancellationToken,
    exit_tx: watch::Sender<bool>,
) {
    let mut write_failures = ctx.snapshot_sink.subscribe_errors();
    loop {
        let has_events = ctx.harness_events.is_some();
        let reclaim_ready = matches!(ctx.reclaim_state, ReclaimState::Ready);
        let read_only = ctx.attaching.is_some() && ctx.is_idle_for_reclaim();
        let idle_deadline = ctx.idle_sleep_deadline();
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                rx.close();
                ctx.handle_shutdown().await;
                break;
            }
            cmd = rx.recv() => {
                let Some(cmd) = cmd else {
                    ctx.handle_shutdown().await;
                    break;
                };
                if !dispatch_actor_command(&mut ctx, &mut rx, cmd).await {
                    break;
                }
            }
            result = async {
                if let Some(errors)=write_failures.as_mut(){errors.changed().await}
                else{std::future::pending().await}
            }=>{
               if result.is_err(){write_failures=None;}
               if ctx.snapshot_sink.has_write_gap(&ctx.session_id,ctx.sequencer.generation()){ctx.watch_tx.sessions_changed();}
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
                    ctx.release_hot();
                    ctx.harness = None;
                    if ctx.active_run_id.is_some() {
                        ctx.handle_harness_event(HarnessStreamEvent::Failed {
                            category: ContractErrorCategory::InternalUnavailable,
                            message: "下行 Harness 连接意外关闭".to_owned(),
                        })
                        .await;
                    } else {
                        ctx.fail_close_pending_approvals();
                        ctx.fail_close_pending_elicitations();
                    }
                }
            }
            () = async {
                if let ReclaimState::Deleting(released) = &ctx.reclaim_state {
                    released.cancelled().await;
                } else if let Some(signal) = &ctx.hot_signal {
                    signal.notified().await;
                } else {
                    // 仅订阅恢复时，不依赖原生空闲阈值或后续消息来发现退订。
                    if let Some(attaching) = &ctx.attaching {
                        attaching.closed().await;
                    }
                    for sender in ctx.subscribers.values() {
                        sender.closed().await;
                    }
                }
            }, if (reclaim_ready && (read_only || ctx.hot_signal.is_some()))
                || matches!(ctx.reclaim_state, ReclaimState::Deleting(_)) => {
                ctx.reclaim_state = ReclaimState::Ready;
                if ctx.reclaim_if_needed(ReclaimTrigger::Resource).await {
                    break;
                }
            }
            () = async {
                match idle_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            }, if idle_deadline.is_some() => {
                ctx.notify_idle_reclaim_due();
            }
        }
        ctx.update_hot(false);
    }
    // 严格遵守 Tokio 有界 `mpsc` 关闭协议：先关闭接收端阻止新许可，再持续排空直至全部在途
    // `Permit` 推入的命令弹出析构（立即释放携带的 `oneshot::Sender`），最后再通知退出完成。
    rx.close();
    while rx.recv().await.is_some() {}
    let _ = exit_tx.send(true);
}

/// 外部原生会话自动登记或复用的结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalRegistration {
    /// 控制面持久化会话记录。
    pub session: SessionRecord,
    /// 经规范化后的工作区路径。
    pub workspace_path: String,
    /// 是否由本次调用首次自动写入控制面登记。
    pub newly_registered: bool,
}

/// 会话状态也可能改变宿主活跃数。仅宿主变更时无需唤醒会话阅读者。
struct SessionRevisions {
    summaries: watch::Sender<u64>,
    host: watch::Sender<u64>,
}

impl SessionRevisions {
    fn sessions_changed(&self) {
        self.summaries.send_modify(|rev| *rev = rev.wrapping_add(1));
        self.host_changed();
    }

    fn host_changed(&self) {
        self.host.send_modify(|rev| *rev = rev.wrapping_add(1));
    }
}

/// 监督并按需恢复全部单根活跃会话 `SessionActor` 的控制面运行时中枢。
pub struct SessionHub {
    allocator: Arc<TimelineGenerationAllocator>,
    policy: SessionResourcePolicy,
    idle_reclaim_override: Option<Duration>,
    shared_server_idle_reclaim_override: Option<Duration>,
    shared_server_hot_lru_capacity: usize,
    workspace_canonicalizer: WorkspaceCanonicalizer,
    replay_ring_capacity: usize,
    replay_ring_max_bytes: usize,
    control_store: Arc<dyn ControlStore>,
    snapshot_recovery: Arc<dyn SnapshotRecoverySource>,
    snapshot_sink: Arc<dyn SnapshotWriteSink>,
    snapshot_read: std::sync::RwLock<Arc<dyn SnapshotReadSource>>,
    blob_lease: Arc<dyn BlobLeasePort>,
    harness_port: Arc<dyn HarnessPort>,
    worktree_port: Arc<dyn WorktreePort>,
    external_browser_port: Arc<dyn ExternalBrowserPort>,
    next_session_seq: AtomicU64,
    next_actor_instance_id: AtomicU64,
    supervisor: Arc<Supervisor>,
    live_summaries: Arc<Mutex<HashMap<String, (u64, SessionLiveSummary)>>>,
    session_configs: Arc<Mutex<HashMap<String, SessionConfigSnapshot>>>,
    watch_tx: Arc<SessionRevisions>,
    extensions: Arc<std::sync::OnceLock<Arc<crate::domain::extensions::Broadcast>>>,
    attention: Arc<AttentionTracker>,
    idle_tx: mpsc::Sender<(String, u64)>,
    idle_rx: Mutex<Option<mpsc::Receiver<(String, u64)>>>,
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
        let (idle_tx, idle_rx) = mpsc::channel(IDLE_NOTICE_CHANNEL_CAPACITY);
        let live_summaries = Arc::new(Mutex::new(HashMap::new()));
        let watch_tx = Arc::new(SessionRevisions {
            summaries: watch::Sender::new(1),
            host: watch::Sender::new(1),
        });
        let shutdown_token = CancellationToken::new();

        let hub = Self {
            allocator: Arc::new(TimelineGenerationAllocator::new(host_boot_id)),
            policy: policy.sanitized(),
            idle_reclaim_override: None,
            shared_server_idle_reclaim_override: None,
            shared_server_hot_lru_capacity: DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
            workspace_canonicalizer: default_workspace_canonicalizer(),
            replay_ring_capacity: replay_ring_capacity.max(1),
            replay_ring_max_bytes: DEFAULT_REPLAY_RING_MAX_BYTES,
            control_store,
            snapshot_recovery,
            snapshot_sink,
            snapshot_read: std::sync::RwLock::new(Arc::new(NoopSnapshotReadSource)),
            blob_lease: Arc::new(NoopBlobLeasePort),
            harness_port,
            worktree_port: Arc::new(UnsupportedWorktreePort),
            external_browser_port: Arc::new(UnsupportedExternalBrowserPort),
            next_session_seq: AtomicU64::new(1),
            next_actor_instance_id: AtomicU64::new(1),
            supervisor: Arc::new(Supervisor::default()),
            live_summaries,
            session_configs: Arc::new(Mutex::new(HashMap::new())),
            watch_tx,
            extensions: Arc::default(),
            attention: Arc::new(AttentionTracker::new()),
            idle_tx,
            idle_rx: Mutex::new(Some(idle_rx)),
            shutdown_token,
        };
        hub.ensure_idle_coordinator_started();
        hub
    }

    /// 配置 `SessionProcess` 形态空闲自动卸载时间覆写（主要供测试加速验证）。
    #[must_use]
    pub fn with_idle_reclaim_override(mut self, override_dur: Option<Duration>) -> Self {
        self.idle_reclaim_override = override_dur;
        self
    }

    /// 配置 `SharedServer` 形态单会话空闲自动卸载时间覆写（主要供测试加速验证）。
    #[must_use]
    pub fn with_shared_server_idle_reclaim_override(
        mut self,
        override_dur: Option<Duration>,
    ) -> Self {
        self.shared_server_idle_reclaim_override = override_dur;
        self
    }

    /// 配置 `SharedServer` 形态最近活跃热线程 LRU 容量上限（至少为 1，默认 8）。
    #[must_use]
    pub fn with_shared_server_hot_lru_capacity(mut self, capacity: usize) -> Self {
        self.shared_server_hot_lru_capacity = capacity.max(1);
        self
    }

    /// 运行期装配或替换展示快照只读端口（供恢复制备锚点映射使用）。
    pub fn set_snapshot_read(&self, snapshot_read: Arc<dyn SnapshotReadSource>) {
        if let Ok(mut guard) = self.snapshot_read.write() {
            *guard = snapshot_read;
        }
    }

    /// 注入工作区路径规范化回调（由宿主装配跨平台物理路径规范化逻辑）。
    #[must_use]
    pub fn with_workspace_canonicalizer(mut self, canonicalizer: WorkspaceCanonicalizer) -> Self {
        self.workspace_canonicalizer = canonicalizer;
        self
    }

    /// 注入临时上行 `Blob` 租约与控制面只读受管 Diff Blob 存储窄端口。
    #[must_use]
    pub fn with_blob_lease(mut self, blob_lease: Arc<dyn BlobLeasePort>) -> Self {
        self.blob_lease = blob_lease;
        self
    }

    /// 注入 Git Worktree 管理窄端口。
    #[must_use]
    pub fn with_worktree_port(mut self, worktree_port: Arc<dyn WorktreePort>) -> Self {
        self.worktree_port = worktree_port;
        self
    }

    /// 注入受控系统默认浏览器拉起窄端口。
    #[must_use]
    pub fn with_external_browser_port(
        mut self,
        external_browser_port: Arc<dyn ExternalBrowserPort>,
    ) -> Self {
        self.external_browser_port = external_browser_port;
        self
    }

    /// 触发会话摘要和宿主状态修订号递增。
    pub fn notify_watch_updated(&self) {
        self.watch_tx.sessions_changed();
    }

    /// 返回监督器持有的待关注差分聚合器。
    #[must_use]
    pub const fn attention_tracker(&self) -> &Arc<AttentionTracker> {
        &self.attention
    }

    /// 原子清除指定会话的待关注摘要状态（供冷会话硬删除路径使用）。
    pub fn clear_session_attention(&self, session_id: &str) {
        self.attention.clear_session_attention(session_id);
    }

    /// 读取指定活跃会话当前在内存中的时间线代际（若活跃）。
    #[must_use]
    pub fn session_generation(&self, session_id: &str) -> Option<TimelineGeneration> {
        self.live_summaries
            .lock()
            .ok()
            .and_then(|g| g.get(session_id).map(|(_, s)| s.generation))
    }

    /// 由已规范化的工作区路径计算确定性控制面 `workspace_id`。
    #[must_use]
    pub fn workspace_id_for_canonical(canonical_workspace_path: &str) -> String {
        format!("ws_{:016x}", fnv1a_64(canonical_workspace_path.as_bytes()))
    }

    /// 规范化目标工作区路径（返回细粒度路径错误）。
    ///
    /// # Errors
    ///
    /// 路径空白、不存在、非目录或不可访问（由注入的规范化器决定）时返回 [`WorkspacePathError`]。
    pub fn canonicalize_workspace_detailed(
        &self,
        raw_path: &str,
    ) -> Result<String, WorkspacePathError> {
        (self.workspace_canonicalizer)(raw_path)
    }

    /// 规范化目标工作区路径。
    ///
    /// # Errors
    ///
    /// 路径空白或物理目录不存在（由注入的规范化器决定）时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn canonicalize_workspace(&self, raw_path: &str) -> Result<String, ContractErrorCategory> {
        self.canonicalize_workspace_detailed(raw_path)
            .map_err(WorkspacePathError::category)
    }

    fn ensure_idle_coordinator_started(&self) {
        let Ok(rt) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let rx = self.idle_rx.lock().ok().and_then(|mut g| g.take());
        if let Some(idle_rx) = rx {
            let actors_weak = Arc::downgrade(&self.supervisor);
            let child_cancel = self.shutdown_token.child_token();
            rt.spawn(run_idle_coordinator(idle_rx, actors_weak, child_cancel));
        }
    }

    /// 返回监督器配置的会话策略。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub const fn policy(&self) -> SessionResourcePolicy {
        self.policy
    }

    /// 订阅全局动态状态修订通知（会话创建、运行启停、排队与待决审批变更时递增）。
    #[must_use]
    pub fn subscribe_watch_revisions(&self) -> watch::Receiver<u64> {
        self.watch_tx.host.subscribe()
    }

    pub(crate) fn subscribe_summary_revisions(&self) -> watch::Receiver<u64> {
        self.watch_tx.summaries.subscribe()
    }

    /// 供外部集成测试在去重前核对会话摘要的发布时序。
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn summary_revisions_for_test(&self) -> watch::Receiver<u64> {
        self.subscribe_summary_revisions()
    }

    pub(crate) fn notify_host_updated(&self) {
        self.watch_tx.host_changed();
    }

    /// 读取全部内存活跃会话实时状态摘要快照。
    #[must_use]
    pub fn live_summaries(&self) -> HashMap<String, SessionLiveSummary> {
        self.live_summaries
            .lock()
            .map(|g| {
                g.iter()
                    .map(|(k, (_, summary))| (k.clone(), summary.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取跨空闲卸载保留的会话级配置与能力快照表。
    #[must_use]
    pub fn session_configs(&self) -> HashMap<String, SessionConfigSnapshot> {
        self.session_configs
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    #[cfg(any(test, feature = "test-support"))]
    /// 在恢复测试中等待目标会话就绪。
    ///
    /// # Errors
    ///
    /// 会话不存在或不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn ensure_session_ready(
        &self,
        session_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        let _ = self.get_or_recover_actor(session_id).await?;
        Ok(())
    }

    /// 只读查询已登记会话的 `harness_id`（不拉起或恢复执行体）。
    ///
    /// # Errors
    ///
    /// 会话不存在返回 [`ContractErrorCategory::InvalidRequest`]；存储不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn session_harness_id(
        &self,
        session_id: &str,
    ) -> Result<String, ContractErrorCategory> {
        if session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let store = Arc::clone(&self.control_store);
        let sid = session_id.to_owned();
        let bridge = tokio::task::spawn_blocking(move || store.get_session(&sid));
        let rec = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;
        let Some(rec) = rec else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        Ok(rec.harness_id)
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录，同时分配首个时间线代际与监督 `SessionActor`。
    ///
    /// # Errors
    ///
    /// 参数空白、目标工作区正清理中、存储不可用或代际计数耗尽时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn create_session(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.create_session_with_worktree(workspace_path, harness_id, title, None, None, None)
            .await
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录（支持按需创建并绑定隔离 Git Worktree）。
    ///
    /// # Errors
    ///
    /// 参数非法、分支名冲突/不合规、Worktree 未启用、存储故障或后续启动失败时返回 [`ContractErrorCategory`]
    /// （创建 Worktree 后若落库或启动失败会自动补偿移除新建工作树）。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn create_session_with_worktree(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.create_session_with_options(
            workspace_path,
            harness_id,
            title,
            None,
            None,
            use_worktree,
            base_branch,
            new_branch,
        )
        .await
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录（支持初始模型/权限模式前置校验与可选隔离 Git Worktree）。
    ///
    /// # Errors
    ///
    /// 参数非法、驱动不支持所选配置维度、分支名冲突/不合规、Worktree 未启用、存储故障或后续启动失败时
    /// 返回 [`ContractErrorCategory`]（创建前完成配置校验，绝不提前创建 Worktree 或拉起子进程）。
    #[allow(clippy::too_many_arguments)]
    #[cfg(any(test, feature = "test-support"))]
    pub async fn create_session_with_options(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
        model: Option<String>,
        permission_mode: Option<String>,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.create_session_with_options_detailed(
            workspace_path,
            harness_id,
            title,
            model,
            permission_mode,
            use_worktree,
            base_branch,
            new_branch,
        )
        .await
        .map_err(SessionCreateError::category)
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录，并返回细粒度脱敏错误（供控制面入口向客户端透传精确原因）。
    ///
    /// # Errors
    ///
    /// 目录校验失败、Harness 不可用、初始配置越界/不支持、Git Worktree 创建失败、存储异常或执行器初始化失败时
    /// 返回对应 [`SessionCreateError`]（前置校验均在创建 Worktree 与落库之前完成，绝不泄漏物理路径或凭据）。
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    #[cfg(any(test, feature = "test-support"))]
    pub async fn create_session_with_options_detailed(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
        model: Option<String>,
        permission_mode: Option<String>,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionCreatedResult, SessionCreateError> {
        self.create_session_with_patch_detailed(
            workspace_path,
            harness_id,
            title,
            model,
            permission_mode,
            BTreeMap::new(),
            use_worktree,
            base_branch,
            new_branch,
        )
        .await
    }

    /// 在 `ControlStore` 登记工作区并创建主会话记录（完整支持扩展 `session_options`）。
    ///
    /// # Errors
    ///
    /// 同 [`Self::create_session_with_options_detailed`]。
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub async fn create_session_with_patch_detailed(
        &self,
        workspace_path: String,
        harness_id: String,
        title: Option<String>,
        model: Option<String>,
        permission_mode: Option<String>,
        session_options: BTreeMap<String, String>,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionCreatedResult, SessionCreateError> {
        if harness_id.trim().is_empty() {
            return Err(SessionCreateError::EmptyHarnessId);
        }
        let wants_worktree = use_worktree == Some(true);
        if (wants_worktree || base_branch.is_some() || new_branch.is_some())
            && !self.worktree_port.is_enabled()
        {
            return Err(SessionCreateError::WorktreeUnsupported);
        }
        if let Some(ref base) = base_branch
            && base.trim().is_empty()
        {
            return Err(SessionCreateError::BlankBaseBranch);
        }
        if let Some(ref nb) = new_branch
            && nb.trim().is_empty()
        {
            return Err(SessionCreateError::BlankNewBranch);
        }
        if !wants_worktree && (base_branch.is_some() || new_branch.is_some()) {
            return Err(SessionCreateError::WorktreeBranchWithoutFlag);
        }

        let canonical_ws = self
            .canonicalize_workspace_detailed(&workspace_path)
            .map_err(SessionCreateError::WorkspacePath)?;
        if self
            .is_cleaning_workspace(&canonical_ws)
            .map_err(|_| SessionCreateError::InternalStateUnavailable)?
        {
            return Err(SessionCreateError::WorkspaceCleaning);
        }

        // 在创建磁盘 Worktree 与写控制库之前校验目标 Harness 可用性与初始配置并复用能力快照。
        self.harness_port
            .check_session_create_availability(&harness_id)
            .await
            .map_err(SessionCreateError::HarnessUnavailable)?;

        // 新工作树的实际路径尚未确定，不得继承源工作区的权限结论。
        let SessionCapabilities {
            capabilities,
            permission_source,
        } = self
            .harness_port
            .session_capabilities(
                &harness_id,
                (!wants_worktree).then_some(canonical_ws.as_str()),
            )
            .await;
        let initial_cfg = validate_initial_session_config_with_source(
            model.as_deref(),
            permission_mode.as_deref(),
            &session_options,
            &capabilities,
            permission_source,
        )
        .map_err(SessionCreateError::InitialConfig)?;

        let seq = self.next_session_seq.fetch_add(1, Ordering::Relaxed);
        let now_ms = current_unix_ms();
        let session_id = format!("sess_{}_{seq}", self.allocator.host_boot_id);

        let (
            bound_ws_path,
            git_branch,
            is_worktree,
            worktree_display_path,
            created_wt_cleanup_path,
        ) = if wants_worktree {
            let target_branch = match new_branch {
                Some(explicit) => explicit,
                None => format!(
                    "auriga/wt-{:08x}-{seq}",
                    self.allocator.host_boot_id & 0xFFFF_FFFF
                ),
            };
            let prepared = self
                .worktree_port
                .prepare_worktree_detailed(WorktreeCreateRequest {
                    source_workspace_path: canonical_ws,
                    base_branch,
                    new_branch: target_branch,
                })
                .await
                .map_err(SessionCreateError::Worktree)?;
            let wt_path = prepared.canonical_worktree_path.clone();
            (
                prepared.canonical_worktree_path,
                Some(prepared.git_branch),
                true,
                Some(prepared.worktree_display_path),
                Some(wt_path),
            )
        } else {
            let probed_branch = if self.worktree_port.is_enabled() {
                self.worktree_port.probe_git_branch(&canonical_ws).await
            } else {
                None
            };
            (canonical_ws, probed_branch, false, None, None)
        };

        let binding = self.begin_binding(&bound_ws_path).map_err(|_| {
            if is_worktree {
                SessionCreateError::IncompleteCleanup
            } else {
                SessionCreateError::WorkspaceCleaning
            }
        })?;
        let reservation = match self.reserve_creation(&session_id, &bound_ws_path) {
            Ok(ticket) => ticket,
            Err(err) => {
                drop(binding);
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| SessionCreateError::IncompleteCleanup)?;
                return Err(SessionCreateError::ActorInitFailed(err));
            }
        };
        let workspace_id = format!("ws_{:016x}", fnv1a_64(bound_ws_path.as_bytes()));
        let ws_record = WorkspaceRecord {
            workspace_id: workspace_id.clone(),
            canonical_path: bound_ws_path.clone(),
            display_name: worktree_display_path
                .clone()
                .unwrap_or_else(|| bound_ws_path.clone()),
            created_at_ms: now_ms,
        };
        let sess_record = SessionRecord {
            session_id: session_id.clone(),
            workspace_id,
            harness_id: harness_id.clone(),
            native_session_id: None,
            title,
            archived: false,
            git_branch,
            is_worktree,
            worktree_path: worktree_display_path,
            worktree_cleaned: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };

        let store = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(move || {
            let _binding = binding;
            store.register_workspace(ws_record)?;
            store.create_session(sess_record)
        });
        let stored = match tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge).await {
            Ok(Ok(Ok(rec))) => rec,
            Ok(Ok(Err(err))) => {
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| SessionCreateError::IncompleteCleanup)?;
                return Err(match err {
                    ControlStoreError::AlreadyExists(_) => SessionCreateError::StoreConflict,
                    ControlStoreError::NotFound(_) | ControlStoreError::InvalidInput(_) => {
                        SessionCreateError::StoreInvalidInput
                    }
                    ControlStoreError::Unavailable(_) => SessionCreateError::StoreUnavailable,
                });
            }
            Ok(Err(_)) => {
                if created_wt_cleanup_path.is_some() {
                    return Err(SessionCreateError::IncompleteCleanup);
                }
                return Err(SessionCreateError::StoreUnavailable);
            }
            Err(_) => {
                if created_wt_cleanup_path.is_some() {
                    return Err(SessionCreateError::IncompleteCleanup);
                }
                return Err(SessionCreateError::StoreTimeout);
            }
        };

        // 动态驱动的历史默认值仅用于展示，必须等本连接确认后才能剥离显式权限请求。
        let pending_model = initial_cfg
            .model
            .filter(|m| capabilities.default_model.as_deref() != Some(m.as_str()));
        let pending_mode = initial_cfg.permission_mode.filter(|pm| {
            permission_source != PermissionModeSource::Static
                || capabilities.default_permission_mode.as_deref() != Some(pm.as_str())
        });
        let pending_session_options = initial_cfg.session_options;
        let config = if pending_model.is_some()
            || pending_mode.is_some()
            || !pending_session_options.is_empty()
        {
            Some(SessionConfigSnapshot {
                observed_model: None,
                observed_permission_mode: None,
                observed_session_options: BTreeMap::new(),
                pending_override_model: pending_model,
                pending_override_permission_mode: pending_mode,
                pending_override_session_options: pending_session_options,
                retained_override_model: None,
                retained_override_permission_mode: None,
                retained_override_session_options: BTreeMap::new(),
                capabilities: Some(capabilities.clone()),
                original_options: None,
            })
        } else {
            None
        };
        let generation = match self
            .initialize_created(&reservation, stored, bound_ws_path, config)
            .await
        {
            Ok(generation) => generation,
            Err(err) => {
                self.rollback_new_session(&session_id).await;
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| SessionCreateError::IncompleteCleanup)?;
                return Err(SessionCreateError::ActorInitFailed(err));
            }
        };
        self.watch_tx.sessions_changed();
        Ok(SessionCreatedResult {
            session_id,
            generation,
        })
    }

    /// 查找或首次自动登记与原生会话 `(workspace_path, harness_id, native_session_id)` 关联的逻辑主会话。
    ///
    /// # Errors
    ///
    /// 参数空白、工作区规范化失败或存储不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn find_or_register_external_session(
        &self,
        workspace_path: &str,
        harness_id: &str,
        native_session_id: &str,
        title: Option<String>,
    ) -> Result<ExternalRegistration, ContractErrorCategory> {
        if harness_id.trim().is_empty() || native_session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let canonical_ws = self.canonicalize_workspace(workspace_path)?;
        let binding = self.begin_binding(&canonical_ws)?;
        let workspace_id = format!("ws_{:016x}", fnv1a_64(canonical_ws.as_bytes()));
        let seq = self.next_session_seq.fetch_add(1, Ordering::Relaxed);
        let candidate_session_id = format!("sess_{}_{seq}", self.allocator.host_boot_id);
        let now_ms = current_unix_ms();
        let harness_owned = harness_id.to_owned();
        let native_owned = native_session_id.to_owned();
        let canonical_clone = canonical_ws.clone();

        let store = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(
            move || -> Result<(SessionRecord, bool), crate::ports::control_store::ControlStoreError> {
                let _binding=binding;
                if let Some(existing) =
                    store.find_session_by_native_id(&workspace_id, &harness_owned, &native_owned)?
                {
                    return Ok((existing, false));
                }
                let ws_record = WorkspaceRecord {
                    workspace_id: workspace_id.clone(),
                    canonical_path: canonical_clone.clone(),
                    display_name: canonical_clone,
                    created_at_ms: now_ms,
                };
                store.register_workspace(ws_record)?;
                let sess_record = SessionRecord {
                    session_id: candidate_session_id,
                    workspace_id: workspace_id.clone(),
                    harness_id: harness_owned.clone(),
                    native_session_id: Some(native_owned.clone()),
                    title,
                    archived: false,
                    git_branch: None,
                    is_worktree: false,
                    worktree_path: None,
                    worktree_cleaned: false,
                    created_at_ms: now_ms,
                    updated_at_ms: now_ms,
                };
                match store.create_session(sess_record) {
                    Ok(created) => Ok((created, true)),
                    Err(err @ crate::ports::control_store::ControlStoreError::AlreadyExists(_)) => {
                        if let Some(existing) = store.find_session_by_native_id(
                            &workspace_id,
                            &harness_owned,
                            &native_owned,
                        )? {
                            Ok((existing, false))
                        } else {
                            Err(err)
                        }
                    }
                    Err(other) => Err(other),
                }
            },
        );
        let (session, newly_registered) = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        if newly_registered {
            self.watch_tx.sessions_changed();
        }

        Ok(ExternalRegistration {
            session,
            workspace_path: canonical_ws,
            newly_registered,
        })
    }

    /// 首次自动登记外部会话后若后续校验或唤醒失败，回滚刚创建的孤儿会话记录及内存状态。
    pub async fn rollback_new_session(&self, session_id: &str) {
        let Ok(guard) = self.guard_deletion(session_id, true) else {
            return;
        };
        self.delete_active_session(session_id).await;
        let sink = Arc::clone(&self.snapshot_sink);
        let store = Arc::clone(&self.control_store);
        let sid = session_id.to_owned();
        let watch = self.watch_tx.clone();
        // 等待方取消或超时时，已提交的阻塞写仍持有删除权，直到两次补偿都返回。
        let bridge = tokio::task::spawn_blocking(move || {
            let _ = sink.delete_session_hard(&sid);
            let _ = store.delete_session_hard(&sid);
            drop(guard);
            watch.sessions_changed();
        });
        let _ = tokio::time::timeout(STORE_BRIDGE_TIMEOUT * 2, bridge).await;
    }

    /// 仅唤醒/确认已绑定原生会话的恢复能力（不发送新提示词）。
    ///
    /// # Errors
    ///
    /// 会话不存在或底层 `session/resume` 失败/不支持时返回对应 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn resume_session_only(
        &self,
        session_id: &str,
    ) -> Result<TimelineGeneration, ContractErrorCategory> {
        self.resume_session_only_detailed(session_id)
            .await
            .map_err(Into::into)
    }

    pub(crate) async fn resume_session_only_detailed(
        &self,
        session_id: &str,
    ) -> Result<TimelineGeneration, PromptError> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.resume_only().await {
            Ok(generation) => Ok(generation),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .resume_only()
                    .await
                    .map_err(ActorCallError::into_prompt_error)
            }
        }
    }

    /// 向指定主会话派发用户输入提示词及已认领附件列表。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数非法或下行驱动失败时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn prompt_session(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.prompt_session_with_effort(session_id, text, attachment_blob_ids, None, submitted_by)
            .await
    }

    /// 带可选推理强度 `effort` 向指定主会话派发提示词及已认领附件列表。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数或 `effort` 非法或下行驱动失败时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn prompt_session_with_effort(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        effort: Option<String>,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.prompt_session_with_options(
            session_id,
            text,
            attachment_blob_ids,
            TurnPromptOptions {
                effort,
                turn_options: BTreeMap::new(),
            },
            submitted_by,
        )
        .await
    }

    /// 携带完整 [`TurnPromptOptions`]（含单轮受控扩展选项）向指定主会话派发提示词及已认领附件列表。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数/`effort`/`turn_options` 非法或不支持或下行驱动失败时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn prompt_session_with_options(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.prompt_session_with_options_detailed(
            session_id,
            text,
            attachment_blob_ids,
            options,
            submitted_by.into(),
            #[cfg(feature = "test-support")]
            None,
        )
        .await
        .map_err(Into::into)
    }

    pub(crate) async fn prompt_session_with_options_detailed(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: LeaseOwner,
        #[cfg(feature = "test-support")] request_id: Option<String>,
    ) -> Result<SessionPromptAcceptedResult, PromptError> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .prompt_with_options(
                text.clone(),
                attachment_blob_ids.clone(),
                options.clone(),
                submitted_by.clone(),
                #[cfg(feature = "test-support")]
                request_id.clone(),
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .prompt_with_options(
                        text,
                        attachment_blob_ids,
                        options,
                        submitted_by,
                        #[cfg(feature = "test-support")]
                        request_id,
                    )
                    .await
                    .map_err(ActorCallError::into_prompt_error)
            }
        }
    }

    /// 在目标会话活跃回合中执行实时插话纠偏（`session_steer`）。
    ///
    /// # Errors
    ///
    /// 会话无活跃可插话回合、引擎不支持或对端业务拒收（如 `activeTurnNotSteerable`）时返回对应错误。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn steer_session(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: String,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        self.steer_session_in_group(session_id, text, attachment_blob_ids, submitted_by.into())
            .await
    }

    pub(crate) async fn steer_session_in_group(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        submitted_by: LeaseOwner,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .steer(
                text.clone(),
                attachment_blob_ids.clone(),
                submitted_by.clone(),
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .steer(text, attachment_blob_ids, submitted_by)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 从现有会话派生独立新逻辑与原生分支会话（`session_fork`）。
    ///
    /// # Errors
    ///
    /// 源会话忙碌、未绑定原生会话、不支持分支派生或存储失败时返回对应错误。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn fork_session(
        &self,
        source_session_id: &str,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        self.fork_session_with_worktree(source_session_id, None, None, None)
            .await
    }

    pub(crate) async fn claim_cleanup(
        &self,
        path: &str,
        owner: Option<&str>,
    ) -> Result<supervision::WorkspaceCleaningGuard, ContractErrorCategory> {
        let guard = self.begin_cleaning_workspace(path)?;
        let store = Arc::clone(&self.control_store);
        let id = Self::workspace_id_for_canonical(path);
        let sessions = tokio::task::spawn_blocking(move || store.list_sessions(true))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;
        let mut found = owner.is_none();
        for session in sessions.into_iter().filter(|s| s.workspace_id == id) {
            if Some(session.session_id.as_str()) != owner
                || !session.is_worktree
                || session.worktree_cleaned
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            found = true;
        }
        if !found {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(guard)
    }

    async fn compensate_creation(&self, created: Option<&str>) -> Result<(), ()> {
        let Some(path) = created else { return Ok(()) };
        let _guard = self.claim_cleanup(path, None).await.map_err(|_| ())?;
        self.shutdown_actors_for_workspace(path).await;
        if matches!(self.worktree_port.remove_worktree(path).await, Ok(true)) {
            Ok(())
        } else {
            Err(())
        }
    }
    /// 从既有原生会话派生独立分支新会话，并支持按需挂载独立受管 Git Worktree。
    ///
    /// # Errors
    ///
    /// 参数非法、源会话忙碌、未绑定原生会话、Worktree 未启用、分支冲突或派生/落库失败时返回对应错误
    /// （创建 Worktree 后若后续步骤失败会自动补偿移除新建工作树）。
    #[allow(clippy::too_many_lines)]
    #[cfg(any(test, feature = "test-support"))]
    pub async fn fork_session_with_worktree(
        &self,
        source_session_id: &str,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        self.fork_detailed(source_session_id, use_worktree, base_branch, new_branch)
            .await
            .map_err(ForkFailure::category)
    }
    #[allow(clippy::too_many_lines)]
    pub(crate) async fn fork_detailed(
        &self,
        source_session_id: &str,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionForkedResult, ForkFailure> {
        if source_session_id.trim().is_empty() || self.is_deleting_session(source_session_id)? {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        let wants_worktree = use_worktree == Some(true);
        if (wants_worktree || base_branch.is_some() || new_branch.is_some())
            && !self.worktree_port.is_enabled()
        {
            return Err(ContractErrorCategory::CapabilityUnsupported.into());
        }
        if let Some(ref base) = base_branch
            && base.trim().is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        if let Some(ref nb) = new_branch
            && nb.trim().is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        if !wants_worktree && (base_branch.is_some() || new_branch.is_some()) {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }

        let handle = self.get_or_recover_actor(source_session_id).await?;
        let (source_native_id, _caps) = handle
            .inspect_for_fork()
            .await
            .map_err(ActorCallError::into_contract_error)?;

        let store = Arc::clone(&self.control_store);
        let src_id_for_store = source_session_id.to_owned();
        let loaded = tokio::time::timeout(
            STORE_BRIDGE_TIMEOUT,
            tokio::task::spawn_blocking(
                move || -> Result<Option<(SessionRecord, String)>, ControlStoreError> {
                    let Some(sess) = store.get_session(&src_id_for_store)? else {
                        return Ok(None);
                    };
                    let Some(ws) = store.get_workspace(&sess.workspace_id)? else {
                        return Ok(None);
                    };
                    Ok(Some((sess, ws.canonical_path)))
                },
            ),
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|err| ContractErrorCategory::from(&err))?;

        let Some((src_record, workspace_path)) = loaded else {
            return Err(ContractErrorCategory::InvalidRequest.into());
        };
        if self.is_cleaning_workspace(&workspace_path)? {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }

        let seq = self.next_session_seq.fetch_add(1, Ordering::Relaxed);
        let now_ms = current_unix_ms();
        let source_workspace = workspace_path.clone();
        let forked_session_id = format!("sess_{}_{seq}", self.allocator.host_boot_id);

        let (
            target_ws_id,
            target_ws_path,
            git_branch,
            is_worktree,
            worktree_display_path,
            created_wt_cleanup_path,
        ) = if wants_worktree {
            let target_branch = match new_branch {
                Some(explicit) => explicit,
                None => format!(
                    "auriga/wt-{:08x}-{seq}",
                    self.allocator.host_boot_id & 0xFFFF_FFFF
                ),
            };
            let prepared = self
                .worktree_port
                .prepare_worktree_detailed(WorktreeCreateRequest {
                    source_workspace_path: workspace_path,
                    base_branch,
                    new_branch: target_branch,
                })
                .await
                .map_err(ForkFailure::Worktree)?;
            let wt_path = prepared.canonical_worktree_path.clone();
            let ws_id = Self::workspace_id_for_canonical(&wt_path);
            (
                ws_id,
                prepared.canonical_worktree_path,
                Some(prepared.git_branch),
                true,
                Some(prepared.worktree_display_path),
                Some(wt_path),
            )
        } else {
            (
                src_record.workspace_id,
                workspace_path,
                src_record.git_branch,
                false,
                None,
                None,
            )
        };

        let binding = self.begin_binding(&target_ws_path).map_err(|err| {
            if is_worktree {
                ForkFailure::IncompleteCleanup
            } else {
                err.into()
            }
        })?;
        let reservation = match self.reserve_creation(&forked_session_id, &target_ws_path) {
            Ok(ticket) => ticket,
            Err(err) => {
                drop(binding);
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| ForkFailure::IncompleteCleanup)?;
                return Err(err.into());
            }
        };
        let mut denial_check = None;
        let new_native_id = match self
            .harness_port
            .fork_with_denial_check(
                source_workspace,
                HarnessLaunchSpec {
                    harness_id: src_record.harness_id.clone(),
                    workspace_path: target_ws_path.clone(),
                    root_session_id: Some(source_session_id.to_owned()),
                },
                source_native_id,
                &mut denial_check,
            )
            .await
        {
            Ok(native_id) => native_id,
            Err(err) => {
                drop(binding);
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| ForkFailure::IncompleteCleanup)?;
                if err == ContractErrorCategory::CapabilityUnsupported
                    && let Some(check) = denial_check
                {
                    handle.refresh_fork(check).await;
                }
                return Err(err.into());
            }
        };

        let new_title = src_record.title.map(|t| format!("{t} (Fork)"));
        let ws_record_opt = if is_worktree {
            Some(WorkspaceRecord {
                workspace_id: target_ws_id.clone(),
                canonical_path: target_ws_path.clone(),
                display_name: worktree_display_path
                    .clone()
                    .unwrap_or_else(|| target_ws_path.clone()),
                created_at_ms: now_ms,
            })
        } else {
            None
        };
        let new_record = SessionRecord {
            session_id: forked_session_id.clone(),
            workspace_id: target_ws_id,
            harness_id: src_record.harness_id,
            native_session_id: Some(new_native_id),
            title: new_title,
            archived: false,
            git_branch,
            is_worktree,
            worktree_path: worktree_display_path,
            worktree_cleaned: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        let store_create = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(move || {
            let _binding = binding;
            if let Some(ws_rec) = ws_record_opt {
                store_create.register_workspace(ws_rec)?;
            }
            store_create.create_session(new_record)
        });
        let stored = match tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge).await {
            Ok(Ok(Ok(rec))) => rec,
            Ok(Ok(Err(err))) => {
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| ForkFailure::IncompleteCleanup)?;
                return Err(ContractErrorCategory::from(&err).into());
            }
            Ok(Err(_)) | Err(_) => {
                if created_wt_cleanup_path.is_some() {
                    return Err(ForkFailure::IncompleteCleanup);
                }
                return Err(ContractErrorCategory::InternalUnavailable.into());
            }
        };

        let generation = match self
            .initialize_created(&reservation, stored, target_ws_path, None)
            .await
        {
            Ok(generation) => generation,
            Err(err) => {
                self.rollback_new_session(&forked_session_id).await;
                self.compensate_creation(created_wt_cleanup_path.as_deref())
                    .await
                    .map_err(|()| ForkFailure::IncompleteCleanup)?;
                return Err(err.into());
            }
        };
        self.watch_tx.sessions_changed();

        Ok(SessionForkedResult {
            source_session_id: source_session_id.to_owned(),
            forked_session_id,
            generation,
        })
    }

    /// 串行执行历史回退（`session_revert`：先原生后本地，绝不触碰磁盘文件）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、目标轮次无效、不支持或回退失败时返回对应错误。
    pub async fn revert_session(
        &self,
        session_id: &str,
        before_turn_index: u32,
    ) -> Result<SessionRevertedResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.revert(before_turn_index).await {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .revert(before_turn_index)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 串行启动原生内联代码审查回合（`session_review`）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、参数非法、引擎不支持或驱动失败时返回对应错误。
    pub async fn review_session(
        &self,
        session_id: &str,
        target: ReviewTargetWire,
    ) -> Result<SessionReviewStartedResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.review(target.clone()).await {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .review(target)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 在目标主会话 `SessionActor` 内串行执行严格权限审批裁决。
    ///
    /// # Errors
    ///
    /// 会话或审批不存在、选定项不在候选集内或审计落盘失败时返回对应 [`ContractErrorCategory`]。
    pub async fn decide_approval(
        &self,
        session_id: &str,
        approval_id: String,
        decision: PermissionDecisionInput,
        source_channel: ApprovalSourceChannel,
        source_actor: String,
    ) -> Result<ApprovalDecidedResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .approval_decide(
                approval_id.clone(),
                decision.clone(),
                source_channel,
                source_actor.clone(),
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .approval_decide(approval_id, decision, source_channel, source_actor)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 对指定主会话下的待决结构化提问提交回答或跳过裁决（同一主子会话树共享串行定序）。
    ///
    /// # Errors
    ///
    /// 会话不存在、提问卡不存在/已决或输入答案校验不通过时返回 [`ContractErrorCategory`]。
    pub async fn respond_elicitation(
        &self,
        params: ElicitationRespondParams,
        is_local_owner: bool,
    ) -> Result<ElicitationRespondedResult, ContractErrorCategory> {
        let session_id = params.session_id.trim();
        let elicitation_id = params.elicitation_id.trim();
        if session_id.is_empty() || elicitation_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .elicitation_respond(
                params.elicitation_id.clone(),
                params.decision.clone(),
                is_local_owner,
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .elicitation_respond(params.elicitation_id, params.decision, is_local_owner)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 仅限本机桌面所有者拉起本地默认浏览器打开待决 `url` 模式外部认证链接。
    ///
    /// # Errors
    ///
    /// 会话或提问卡不存在/非待决 `url` 模式时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 宿主未装配或浏览器拉起失败返回对应 [`ContractErrorCategory`]。
    pub async fn open_elicitation_url(
        &self,
        params: ElicitationOpenUrlParams,
    ) -> Result<ElicitationOpenUrlResult, ContractErrorCategory> {
        let session_id = params.session_id.trim();
        let elicitation_id = params.elicitation_id.trim();
        if session_id.is_empty() || elicitation_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .elicitation_open_url(params.elicitation_id.clone())
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .elicitation_open_url(params.elicitation_id)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 请求取消指定主会话当前运行中任务。
    ///
    /// # Errors
    ///
    /// 会话不存在或内部通信故障时返回 [`ContractErrorCategory`]。
    pub async fn cancel_session(&self, session_id: &str) -> Result<(), ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.cancel().await {
            Ok(()) => Ok(()),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .cancel()
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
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
        let (handle, _guard) = self.resolve_actor(session_id, true).await?;
        match handle.subscribe(resume_cursor).await {
            Ok(sub) => Ok(sub),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let (recovered, _retry_guard) = self.resolve_actor(session_id, true).await?;
                recovered
                    .subscribe(resume_cursor)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 串行校验并更新目标会话运行期模型或受控权限模式。
    ///
    /// # Errors
    ///
    /// 参数非法、会话不存在或已归档、越界枚举返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 驱动不支持目标维度或透传返回 `-32601` 时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn update_session_config(
        &self,
        params: SessionConfigUpdateParams,
    ) -> Result<(), ContractErrorCategory> {
        let _ = validate_session_config_syntax(&params)?;
        let update = self.supervisor.begin_config_update(&params.session_id)?;
        let store = Arc::clone(&self.control_store);
        let sid = params.session_id.clone();
        let record = tokio::time::timeout(
            STORE_BRIDGE_TIMEOUT,
            tokio::task::spawn_blocking(move || store.get_session(&sid)),
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|err| ContractErrorCategory::from(&err))?;
        let Some(record) = record else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        if record.archived {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let handle = self.get_or_recover_actor(&params.session_id).await?;
        match handle
            .update_config(params.clone(), Arc::clone(&update))
            .await
        {
            Ok(()) => Ok(()),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(&params.session_id).await?;
                recovered
                    .update_config(params, update)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 仅由监督表在确认预留有效后调用，所有端口读取已在锁外完成。
    #[allow(clippy::too_many_lines)]
    fn spawn_actor(
        &self,
        prepared: Prepared,
        actor_instance_id: u64,
        attaching: Option<watch::Sender<()>>,
    ) -> SessionActorHandle {
        let Prepared {
            record,
            workspace_path,
            sequencer,
            initial_gen,
            resumed_next_turn,
            capabilities,
            native_lifecycle,
            turn_anchors,
        } = prepared;
        let saved_cfg = self
            .session_configs
            .lock()
            .ok()
            .and_then(|g| g.get(&record.session_id).cloned());
        let (
            capabilities,
            original_options,
            observed_model,
            observed_permission_mode,
            observed_session_options,
            pending_override_model,
            pending_override_permission_mode,
            pending_override_session_options,
            retained_override_model,
            retained_override_permission_mode,
            retained_override_session_options,
        ) = match saved_cfg {
            Some(snap) => (
                snap.capabilities.unwrap_or(capabilities),
                snap.original_options,
                snap.observed_model,
                snap.observed_permission_mode,
                snap.observed_session_options,
                snap.pending_override_model,
                snap.pending_override_permission_mode,
                snap.pending_override_session_options,
                snap.retained_override_model,
                snap.retained_override_permission_mode,
                snap.retained_override_session_options,
            ),
            None => (
                capabilities,
                None,
                None,
                None,
                BTreeMap::new(),
                None,
                None,
                BTreeMap::new(),
                None,
                None,
                BTreeMap::new(),
            ),
        };
        let initial_display_model = pending_override_model
            .clone()
            .or_else(|| retained_override_model.clone())
            .or_else(|| observed_model.clone());
        let initial_display_permission_mode = pending_override_permission_mode
            .clone()
            .or_else(|| retained_override_permission_mode.clone())
            .or_else(|| observed_permission_mode.clone());
        let initial_display_session_options = merge_display_session_options(
            &observed_session_options,
            &retained_override_session_options,
            &pending_override_session_options,
        );
        let standard_idle_timeout = match native_lifecycle {
            HarnessNativeLifecycle::SessionProcess => self
                .policy
                .effective_idle_timeout(self.idle_reclaim_override),
            HarnessNativeLifecycle::SharedServer => {
                if let Some(override_dur) = self.shared_server_idle_reclaim_override {
                    if override_dur.is_zero() {
                        None
                    } else {
                        Some(override_dur)
                    }
                } else if self.policy.idle_reclaim_seconds == 0 {
                    None
                } else {
                    Some(Duration::from_secs(
                        DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS,
                    ))
                }
            }
        };

        let (tx, rx) = mpsc::channel(SESSION_ACTOR_MAILBOX_CAPACITY);
        let (exit_tx, exit_done) = watch::channel(false);
        let ctx = ActorContext {
            actor_instance_id,
            session_id: record.session_id.clone(),
            workspace_path: workspace_path.clone(),
            harness_id: record.harness_id.clone(),
            native_lifecycle,
            native_session_id: record.native_session_id,
            capabilities: capabilities.clone(),
            original_options,
            observed_model,
            observed_permission_mode,
            observed_session_options,
            pending_override_model,
            pending_override_permission_mode,
            pending_override_session_options,
            retained_override_model,
            retained_override_permission_mode,
            retained_override_session_options,
            idle_warning: None,
            sequencer,
            publisher: crate::domain::extensions::Publisher::default(),
            anchor_created_at_ms: HashMap::new(),
            allocator: Arc::clone(&self.allocator),
            replay_ring: ReplayRing::new(self.replay_ring_capacity, self.replay_ring_max_bytes),
            next_sub_id: 0,
            subscribers: HashMap::new(),
            harness: None,
            harness_events: None,
            active_run_id: None,
            current_turn_native_id: None,
            turn_anchors,
            max_queued_inputs: self.policy.max_queued_inputs_per_session,
            queued_prompts: VecDeque::new(),
            pending_approvals: BTreeMap::new(),
            elicitations: ElicitationTracker::new(),
            subagent_turns: HashMap::new(),
            approval_audit_finalizer: None,
            stop_approval_audit: CancellationToken::new(),
            next_run_seq: u64::from(resumed_next_turn),
            next_diagnostic_notice_seq: 1,
            turn_index: resumed_next_turn,
            reserved_turns_after_active: 0,
            prompt_seq: u64::from(resumed_next_turn),
            #[cfg(feature = "test-support")]
            prompt_recv_seq: 0,
            is_dirty: false,
            last_activity: tokio::time::Instant::now(),
            standard_idle_timeout,
            idle_notice_pending: false,
            idle_backoff_until: None,
            idle_tx: self.idle_tx.clone(),
            control_store: Arc::clone(&self.control_store),
            snapshot_sink: Arc::clone(&self.snapshot_sink),
            blob_lease: Arc::clone(&self.blob_lease),
            harness_port: Arc::clone(&self.harness_port),
            external_browser_port: Arc::clone(&self.external_browser_port),
            live_summaries: Arc::clone(&self.live_summaries),
            session_configs: Arc::clone(&self.session_configs),
            supervisor: Arc::downgrade(&self.supervisor),
            reclaim_state: ReclaimState::Ready,
            hot_capacity: self.shared_server_hot_lru_capacity,
            hot_signal: None,
            attaching: attaching.clone(),
            watch_tx: Arc::clone(&self.watch_tx),
            extensions: Arc::clone(&self.extensions),
            attention: Arc::clone(&self.attention),
        };
        if let Ok(mut summaries) = self.live_summaries.lock() {
            summaries.insert(
                record.session_id.clone(),
                (
                    actor_instance_id,
                    SessionLiveSummary {
                        generation: initial_gen,
                        is_running: false,
                        pending_approvals: 0,
                        queued_inputs: 0,
                        model: initial_display_model,
                        permission_mode: initial_display_permission_mode,
                        session_options: initial_display_session_options,
                        capabilities: Some(capabilities),
                        idle_warning: None,
                    },
                ),
            );
        }
        let child_cancel = self.shutdown_token.child_token();
        let join = tokio::spawn(run_session_actor(ctx, rx, child_cancel, exit_tx));
        SessionActorHandle {
            actor_instance_id,
            harness_id: record.harness_id,
            canonical_workspace_path: workspace_path,
            attaching,
            tx,
            exit_done,
            join: Arc::new(Mutex::new(Some(join))),
        }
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

fn truncate_diff_utf8_prefix(raw: &str, max_bytes: usize) -> &str {
    if raw.len() <= max_bytes {
        return raw;
    }
    let mut end = max_bytes;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    &raw[..end]
}

fn truncate_utf8_with_ellipsis(raw: &str, max_bytes: usize) -> String {
    if raw.len() <= max_bytes {
        return raw.to_owned();
    }
    let ellipsis = "…";
    if max_bytes <= ellipsis.len() {
        return truncate_diff_utf8_prefix(raw, max_bytes).to_owned();
    }
    let prefix = truncate_diff_utf8_prefix(raw, max_bytes - ellipsis.len());
    format!("{prefix}{ellipsis}")
}

/// 按条目上限、字段字节上限及 `16 KiB` 总序列化上限对 [`PlanChecklistPayload`] 执行 UTF-8 安全有界裁剪。
#[must_use]
pub fn bound_plan_checklist_payload(mut payload: PlanChecklistPayload) -> PlanChecklistPayload {
    payload.title = payload
        .title
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .map(|t| truncate_utf8_with_ellipsis(&t, MAX_PLAN_CHECKLIST_TITLE_BYTES));

    if payload.items.len() > MAX_PLAN_CHECKLIST_ITEMS {
        payload.items.truncate(MAX_PLAN_CHECKLIST_ITEMS);
    }
    payload.items = payload
        .items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let trimmed_id = item.id.trim();
            let id_source = if trimmed_id.is_empty() {
                format!("step-{}", idx + 1)
            } else {
                trimmed_id.to_owned()
            };
            let id = truncate_utf8_with_ellipsis(&id_source, MAX_PLAN_CHECKLIST_ITEM_ID_BYTES);
            let text =
                truncate_utf8_with_ellipsis(item.text.trim(), MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES);
            PlanChecklistItem {
                id,
                text,
                status: item.status,
            }
        })
        .collect();

    while !payload.items.is_empty() {
        let encoded_len = serde_json::to_vec(&payload).map_or(usize::MAX, |bytes| bytes.len());
        if encoded_len <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES {
            return payload;
        }
        payload.items.pop();
    }

    if serde_json::to_vec(&payload).map_or(usize::MAX, |bytes| bytes.len())
        > MAX_PLAN_CHECKLIST_PAYLOAD_BYTES
    {
        payload.title = None;
    }
    payload
}

#[cfg(test)]
mod plan_checklist_unit_tests {
    use super::*;

    #[test]
    fn bound_plan_checklist_payload_clamps_multibyte_and_total_json_budget() {
        let long_title = "标题🦀".repeat(200);
        let long_text = "步骤中文🦀文本".repeat(200);
        let items = (0..100)
            .map(|i| PlanChecklistItem {
                id: format!("step-{i}-{}", "x".repeat(80)),
                text: long_text.clone(),
                status: PlanChecklistItemStatus::InProgress,
            })
            .collect();
        let bounded = bound_plan_checklist_payload(PlanChecklistPayload {
            title: Some(long_title),
            items,
        });
        assert!(
            bounded
                .title
                .as_ref()
                .is_some_and(|t| t.len() <= MAX_PLAN_CHECKLIST_TITLE_BYTES)
        );
        assert!(bounded.items.len() <= MAX_PLAN_CHECKLIST_ITEMS);
        for item in &bounded.items {
            assert!(item.id.len() <= MAX_PLAN_CHECKLIST_ITEM_ID_BYTES);
            assert!(item.text.len() <= MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES);
        }
        let json_len = serde_json::to_vec(&bounded).expect("serialize").len();
        assert!(json_len <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES);

        // 即使因大量双引号/反斜杠转义膨胀，总字节仍必须被压至 <= 16 KiB
        let escaping_items = (0..MAX_PLAN_CHECKLIST_ITEMS)
            .map(|i| PlanChecklistItem {
                id: format!("id-{i}"),
                text: "\"".repeat(MAX_PLAN_CHECKLIST_ITEM_TEXT_BYTES),
                status: PlanChecklistItemStatus::Pending,
            })
            .collect();
        let escaped_bounded = bound_plan_checklist_payload(PlanChecklistPayload {
            title: Some("\"".repeat(MAX_PLAN_CHECKLIST_TITLE_BYTES)),
            items: escaping_items,
        });
        let escaped_len = serde_json::to_vec(&escaped_bounded)
            .expect("serialize")
            .len();
        assert!(escaped_len <= MAX_PLAN_CHECKLIST_PAYLOAD_BYTES);
        assert!(escaped_bounded.items.len() < MAX_PLAN_CHECKLIST_ITEMS);
    }
}

#[cfg(test)]
mod prompt_delivery_tests {
    use super::*;

    #[tokio::test]
    async fn dbnd_007_dispatch_steer_closed_before_send_and_lost_before_claim() {
        let (tx, mut inbox) = mpsc::channel(1);
        let handle = SessionActorHandle {
            actor_instance_id: 1,
            harness_id: "mock".into(),
            canonical_workspace_path: String::new(),
            attaching: None,
            tx,
            exit_done: watch::channel(false).1,
            join: Arc::new(Mutex::new(None)),
        };
        let send = || {
            handle.steer(
                "  append\n".into(),
                vec!["z".into(), "a".into()],
                "owner".to_owned().into(),
            )
        };
        let (result, ()) = tokio::join!(send(), async {
            let Some(ActorCommand::Steer {
                text,
                attachment_blob_ids,
                submitted_by,
                started,
                reply,
            }) = inbox.recv().await
            else {
                panic!("expected steer")
            };
            assert_eq!(text, "  append\n");
            assert_eq!(attachment_blob_ids, ["z", "a"]);
            assert_eq!(submitted_by.client_id, "owner");
            assert!(!started.load(Ordering::Acquire));
            started.store(true, Ordering::Release);
            drop(reply);
        });
        assert_eq!(
            result.err(),
            Some(ActorCallError::Command(
                ContractErrorCategory::InternalUnavailable
            ))
        );
        drop(inbox);
        assert_eq!(send().await.err(), Some(ActorCallError::ActorClosed));
    }

    #[tokio::test]
    async fn sess_071_lost_reply_is_not_an_unsent_prompt() {
        let (tx, mut inbox) = mpsc::channel(1);
        let handle = SessionActorHandle {
            actor_instance_id: 1,
            harness_id: "mock".into(),
            canonical_workspace_path: String::new(),
            attaching: None,
            tx,
            exit_done: watch::channel(false).1,
            join: Arc::new(Mutex::new(None)),
        };
        let send = || {
            handle.prompt_with_options(
                "prompt".into(),
                vec![],
                TurnPromptOptions::default(),
                "owner".to_owned().into(),
                #[cfg(feature = "test-support")]
                None,
            )
        };
        let (result, ()) = tokio::join!(send(), async {
            let Some(ActorCommand::Prompt { reply, started, .. }) = inbox.recv().await else {
                panic!("missing input")
            };
            started.store(true, Ordering::Release);
            drop(reply);
        });
        assert_eq!(
            result.err(),
            Some(ActorCallError::Command(PromptError::Other(
                ContractErrorCategory::InternalUnavailable
            )))
        );
        let (pending, ()) = tokio::join!(send(), async {
            drop(inbox.recv().await);
        });
        assert_eq!(pending.err(), Some(ActorCallError::ActorClosed));
        drop(inbox);
        assert_eq!(send().await.err(), Some(ActorCallError::ActorClosed));
    }
}

#[cfg(test)]
mod shutdown_exit_race_tests {
    use super::*;
    use crate::ports::control_store::InMemoryControlStore;
    use crate::ports::harness::{HarnessPort, OpenedHarnessSession};
    use crate::ports::snapshot::{NoopSnapshotWriteSink, SnapshotRecoverySource};
    use std::task::Poll;

    struct DummySnapshotRecovery;

    impl SnapshotRecoverySource for DummySnapshotRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            SnapshotRecoveryState {
                watermark: None,
                dirty: SessionDirtyState::Clean,
            }
        }
    }

    struct DummyHarnessPort;

    impl HarnessPort for DummyHarnessPort {
        fn capabilities(
            &self,
            _harness_id: &str,
        ) -> crate::ports::harness::BoxFuture<'_, HarnessCapabilities> {
            Box::pin(async { HarnessCapabilities::default() })
        }
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> crate::ports::harness::BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>
        {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }
        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
        ) -> crate::ports::harness::BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>
        {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }
    }

    /// 精确复现 QA-FINAL-008（发送端等待自锁面）：
    /// 当 `SessionActorHandle::shutdown()` / `delete_shutdown()` 的命令在 `reserve -> drop(rx) -> permit.send`
    /// 交错下滞留于 `Chan`（`reply_tx` 在 `tx` 全部释放前不会析构），且执行体已经退出（正常发 `exit_tx(true)`
    /// 或异常 `drop(exit_tx)`）时，关闭调用不得自锁卡死 10 秒。
    #[tokio::test]
    async fn qa_final_008_shutdown_and_delete_shutdown_do_not_stall_when_reply_tx_stranded_after_exit()
     {
        for delete_mode in [false, true] {
            for abnormal_drop in [false, true] {
                let (tx, mut rx) = mpsc::channel(2);
                let (exit_tx, exit_done) = watch::channel(false);
                let handle = SessionActorHandle {
                    actor_instance_id: 1,
                    harness_id: "mock".into(),
                    canonical_workspace_path: String::new(),
                    attaching: None,
                    tx,
                    exit_done,
                    join: Arc::new(Mutex::new(None)),
                };

                let mut close_fut: std::pin::Pin<Box<dyn Future<Output = ()> + Send>> =
                    if delete_mode {
                        Box::pin(handle.delete_shutdown())
                    } else {
                        Box::pin(handle.shutdown())
                    };
                // 首次轮询：发送命令进入通道，然后停在等待响应/退出的挂起点。
                std::future::poll_fn(|cx| {
                    assert!(matches!(close_fut.as_mut().poll(cx), Poll::Pending));
                    Poll::Ready(())
                })
                .await;

                // 取出命令但保持 `_stranded_cmd` 存活至 `handle` 析构之后，
                // 精确等价于 Tokio `mpsc` 中 `reserve -> Rx::drop -> permit.send` 使命令滞留 `Chan` 链表的存活图。
                let _stranded_cmd = rx.try_recv().expect("shutdown command enqueued");
                drop(rx);
                if abnormal_drop {
                    drop(exit_tx);
                } else {
                    let _ = exit_tx.send(true);
                }

                // 执行体已经彻底退出，关闭调用必须立即收束，而不能因滞留的 `reply_tx` 自锁 10 秒。
                tokio::time::timeout(Duration::from_millis(500), close_fut)
                    .await
                    .unwrap_or_else(|_| {
                        panic!(
                            "QA-FINAL-008 复现：delete_mode={delete_mode} abnormal_drop={abnormal_drop} 在 reply_tx 滞留交错下卡死超过 500ms"
                        )
                    });
            }
        }
    }

    /// 验证普通命令（`prompt_with_options`）在同样的 `reply_tx` 滞留 + 执行体已退出场景下
    /// 也不会永久挂起在 `reply_rx.await`，而是快速返回 `ActorClosed`。
    #[tokio::test]
    async fn qa_final_008_command_send_does_not_hang_when_reply_tx_stranded_after_exit() {
        for abnormal_drop in [false, true] {
            let (tx, mut rx) = mpsc::channel(2);
            let (exit_tx, exit_done) = watch::channel(false);
            let handle = SessionActorHandle {
                actor_instance_id: 1,
                harness_id: "mock".into(),
                canonical_workspace_path: String::new(),
                attaching: None,
                tx,
                exit_done,
                join: Arc::new(Mutex::new(None)),
            };

            let mut prompt_fut = Box::pin(handle.prompt_with_options(
                "hello".into(),
                vec![],
                TurnPromptOptions::default(),
                "owner".to_owned().into(),
                #[cfg(feature = "test-support")]
                None,
            ));
            std::future::poll_fn(|cx| {
                assert!(matches!(prompt_fut.as_mut().poll(cx), Poll::Pending));
                Poll::Ready(())
            })
            .await;

            let _stranded_cmd = rx.try_recv().expect("prompt command enqueued");
            drop(rx);
            if abnormal_drop {
                drop(exit_tx);
            } else {
                let _ = exit_tx.send(true);
            }

            let res = tokio::time::timeout(Duration::from_millis(500), prompt_fut)
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "QA-FINAL-008 复现：普通命令在 abnormal_drop={abnormal_drop} 滞留交错下永久挂起"
                    )
                });
            assert_eq!(res.err(), Some(ActorCallError::ActorClosed));
        }
    }

    /// 精确验证真实 `run_session_actor` 在 `cancel.cancelled()` 退出时必须先关闭并排空在途 `Permit`
    /// 推入的命令，确保 `reply_tx` 立即析构而不是滞留在 `Chan` 链表中。
    #[tokio::test]
    async fn qa_final_008_real_actor_exit_drains_inflight_permit_before_signaling_exit() {
        let hub = SessionHub::new(
            77,
            SessionResourcePolicy::standard(),
            16,
            Arc::new(InMemoryControlStore::new()),
            Arc::new(DummySnapshotRecovery),
            Arc::new(NoopSnapshotWriteSink),
            Arc::new(DummyHarnessPort),
        );
        let created = hub
            .create_session("/repo/qa-final-008".into(), "mock".into(), None)
            .await
            .unwrap();
        let handle = hub
            .get_or_recover_actor(&created.session_id)
            .await
            .expect("live actor handle");

        // 模拟并发发送方在 `shutdown_token.cancel()` 之前已经取得 `mpsc::Permit`。
        let permit = handle.tx.reserve().await.expect("reserve permit");

        // 触发全局取消，唤醒真实 `run_session_actor` 进入退出路径。
        hub.shutdown_token.cancel();
        tokio::time::timeout(Duration::from_secs(2), handle.tx.closed())
            .await
            .expect("actor 退出必须关闭邮箱接收端");

        // 模拟发送方在 `rx.close()` 之后完成 `permit.send(...)`：若执行体未排空在途许可，
        // `reply_tx` 将永久滞留在 `Chan` 链表中，`reply_rx` 在 `handle` 存活期间永不返回。
        let (reply_tx, reply_rx) = oneshot::channel();
        permit.send(ActorCommand::Cancel { reply: reply_tx });

        let outcome = tokio::time::timeout(Duration::from_millis(500), reply_rx)
            .await
            .expect("真实执行体退出前必须排空在途 Permit 推入的消息并析构 reply_tx");
        assert!(outcome.is_err(), "已退出的执行体不得错误回复成功");

        tokio::time::timeout(Duration::from_secs(2), handle.wait_exit())
            .await
            .expect("执行体必须干净退出");
        hub.shutdown_all().await;
    }

    /// 在真实双工作线程运行时下反复并发交叠 `shutdown_all`、`unload_session` 与业务命令，
    /// 验证停机全程不自锁且快速清零活跃会话与摘要。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn qa_final_008_concurrent_shutdown_all_and_commands_never_stall() {
        for round in 0..50 {
            let hub = Arc::new(SessionHub::new(
                100 + round,
                SessionResourcePolicy::standard(),
                16,
                Arc::new(InMemoryControlStore::new()),
                Arc::new(DummySnapshotRecovery),
                Arc::new(NoopSnapshotWriteSink),
                Arc::new(DummyHarnessPort),
            ));
            let s1 = hub
                .create_session("/repo/qa-final-008-a".into(), "mock".into(), None)
                .await
                .unwrap();
            let s2 = hub
                .create_session("/repo/qa-final-008-b".into(), "mock".into(), None)
                .await
                .unwrap();

            let h_unload = Arc::clone(&hub);
            let sid1 = s1.session_id.clone();
            let t_unload = tokio::spawn(async move {
                h_unload.unload_session(&sid1).await;
            });

            let h_cmd = Arc::clone(&hub);
            let sid2 = s2.session_id.clone();
            let t_cmd = tokio::spawn(async move {
                let _ = h_cmd.cancel_session(&sid2).await;
            });

            let h_stop = Arc::clone(&hub);
            let t_stop = tokio::spawn(async move {
                h_stop.shutdown_all().await;
            });

            tokio::time::timeout(Duration::from_secs(2), async {
                t_stop.await.unwrap();
                t_unload.await.unwrap();
                t_cmd.await.unwrap();
            })
            .await
            .unwrap_or_else(|_| panic!("round={round} 并发停机与命令交叠超过 2s 仍未完成"));

            assert_eq!(hub.active_session_count().await, 0);
            assert!(hub.live_summaries().is_empty());
        }
    }
}

impl SessionHub {
    /// 由节点装配阶段一次性绑定。
    #[must_use]
    pub fn attach_extensions(&self, broadcast: Arc<crate::domain::extensions::Broadcast>) -> bool {
        self.extensions.set(broadcast).is_ok()
    }
    pub(crate) fn extensions(&self) -> Option<Arc<crate::domain::extensions::Broadcast>> {
        self.extensions.get().cloned()
    }
}

pub(crate) enum ForkFailure {
    Worktree(WorktreePortError),
    Command(ContractErrorCategory),
    IncompleteCleanup,
}
impl From<ContractErrorCategory> for ForkFailure {
    fn from(value: ContractErrorCategory) -> Self {
        Self::Command(value)
    }
}
impl ForkFailure {
    pub(crate) fn category(self) -> ContractErrorCategory {
        match self {
            Self::Worktree(error) => error.category(),
            Self::Command(c) => c,
            Self::IncompleteCleanup => ContractErrorCategory::InternalUnavailable,
        }
    }
}
