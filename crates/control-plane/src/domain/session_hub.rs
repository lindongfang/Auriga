//! 整棵主子会话树共享 `SessionActor` 的统一事件定序器、运行期监督中枢与有界回放环。

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use auriga_contract::{
    ApprovalCardPayload, ApprovalCardStatus, ApprovalDecidedResult, ContractErrorCategory,
    CursorStreamFrame, DeltaMergeMode, DiagnosticNoticeKind, DiagnosticNoticePayload,
    DriverTrackWire, ElicitationCardStatus, ElicitationDecisionInput, ElicitationMode,
    ElicitationOpenUrlParams, ElicitationOpenUrlResult, ElicitationRespondParams,
    ElicitationRespondedResult, FileDiffEntry, FileDiffPayload, HarnessCapabilities,
    MAX_SAFE_TIMELINE_SEQ, PermissionDecisionInput, PermissionOptionWire, PlanChecklistItem,
    PlanChecklistItemStatus, PlanChecklistPayload, ReviewTargetWire, SessionConfigUpdateParams,
    SessionCreatedResult, SessionForkedResult, SessionOptionScopeWire, SessionPromptAcceptedResult,
    SessionRevertedResult, SessionReviewStartedResult, SessionSteeredResult, StreamLaggedNotice,
    StreamResumeCursor, SubagentDelegationPayload, SubagentStatus, TimelineDelta,
    TimelineEventStamp, TimelineGeneration, TimelineItemKind, TurnIdleWarningPayload,
    UserPromptStatus,
};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::domain::attention::AttentionTracker;
use crate::domain::elicitation::{
    ElicitationTracker, PendingElicitation, build_elicitation_timeline_delta,
};
use crate::domain::session_config::{
    SessionConfigValidationError, is_unprobed_standard_acp,
    validate_configured_against_capabilities,
    validate_initial_session_config_with_options_detailed, validate_options_for_scope_detailed,
    validate_options_syntax_detailed, validate_session_config_syntax,
    validate_session_config_update, validate_turn_options,
};
use crate::ports::blob::{BlobLeasePort, NoopBlobLeasePort};
use crate::ports::browser::{ExternalBrowserPort, UnsupportedExternalBrowserPort};
use crate::ports::control_store::{
    ApprovalAuditDecision, ApprovalAuditRecord, ApprovalSourceChannel, ControlStore,
    ControlStoreError, SessionRecord, WorkspaceRecord,
};
use crate::ports::harness::{
    HarnessAvailabilityError, HarnessElicitationDecision, HarnessElicitationRequest,
    HarnessFileDiffItem, HarnessInitialSessionConfig, HarnessLaunchSpec, HarnessNativeLifecycle,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest, HarnessPort,
    HarnessSessionHandle, HarnessStreamEvent, SessionOptionPatch, StartedHarnessSession,
    TurnPromptOptions,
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
    pub events: mpsc::Receiver<SessionStreamEvent>,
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
    /// 仅由运行期 `session_config_update` 显式切换、且底层协议无独立持久配置 RPC 时需跨 `resume` 保持的模型覆写。
    pub retained_override_model: Option<String>,
    /// 仅由运行期 `session_config_update` 显式切换、且底层协议无独立持久配置 RPC 时需跨 `resume` 保持的权限模式覆写。
    pub retained_override_permission_mode: Option<String>,
    /// 仅由运行期显式切换、且底层无持久 RPC 时需跨 `resume` 保持的扩展会话选项覆写。
    pub retained_override_session_options: BTreeMap<String, String>,
    /// 最近一次发现或同步的会话级驱动能力。
    pub capabilities: Option<HarnessCapabilities>,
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
enum ActorCallError {
    ActorClosed,
    Command(ContractErrorCategory),
}

impl ActorCallError {
    const fn into_contract_error(self) -> ContractErrorCategory {
        match self {
            Self::ActorClosed => ContractErrorCategory::InternalUnavailable,
            Self::Command(cat) => cat,
        }
    }
}

enum ActorCommand {
    Prompt {
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: String,
        reply: oneshot::Sender<Result<SessionPromptAcceptedResult, ContractErrorCategory>>,
    },
    Steer {
        text: String,
        attachment_blob_ids: Vec<String>,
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
        reply: oneshot::Sender<Result<(), ContractErrorCategory>>,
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
        reply: oneshot::Sender<Result<TimelineGeneration, ContractErrorCategory>>,
    },
    TryIdleShutdown {
        reply: oneshot::Sender<bool>,
    },
    TryLruEvict {
        reply: oneshot::Sender<bool>,
    },
    ClearRetainedConfigOverrides {
        reply: oneshot::Sender<()>,
    },
    DeleteShutdown {
        reply: oneshot::Sender<()>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
struct SessionActorHandle {
    actor_instance_id: u64,
    harness_id: String,
    native_lifecycle: HarnessNativeLifecycle,
    canonical_workspace_path: String,
    tx: mpsc::Sender<ActorCommand>,
    exit_done: watch::Receiver<bool>,
    join: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl SessionActorHandle {
    async fn prompt_with_options(
        &self,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Prompt {
                text,
                attachment_blob_ids,
                options,
                submitted_by,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn steer(
        &self,
        text: String,
        attachment_blob_ids: Vec<String>,
    ) -> Result<SessionSteeredResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Steer {
                text,
                attachment_blob_ids,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn revert(
        &self,
        before_turn_index: u32,
    ) -> Result<SessionRevertedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Revert {
                before_turn_index,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn review(
        &self,
        target: ReviewTargetWire,
    ) -> Result<SessionReviewStartedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Review {
                target,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn update_config(&self, params: SessionConfigUpdateParams) -> Result<(), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::UpdateConfig {
                params,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn inspect_for_fork(&self) -> Result<(String, HarnessCapabilities), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::InspectForFork { reply: reply_tx })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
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
        self.tx
            .send(ActorCommand::ApprovalDecide {
                approval_id,
                decision,
                source_channel,
                source_actor,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn cancel(&self) -> Result<(), ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Cancel { reply: reply_tx })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn subscribe(
        &self,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::Subscribe {
                resume_cursor,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(sub)) => Ok(sub),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn resume_only(&self) -> Result<TimelineGeneration, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::ResumeOnly { reply: reply_tx })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(generation)) => Ok(generation),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn elicitation_respond(
        &self,
        elicitation_id: String,
        decision: ElicitationDecisionInput,
        is_local_owner: bool,
    ) -> Result<ElicitationRespondedResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::ElicitationRespond {
                elicitation_id,
                decision,
                is_local_owner,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn elicitation_open_url(
        &self,
        elicitation_id: String,
    ) -> Result<ElicitationOpenUrlResult, ActorCallError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(ActorCommand::ElicitationOpenUrl {
                elicitation_id,
                reply: reply_tx,
            })
            .await
            .map_err(|_| ActorCallError::ActorClosed)?;
        match reply_rx.await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(cat)) => Err(ActorCallError::Command(cat)),
            Err(_) => Err(ActorCallError::ActorClosed),
        }
    }

    async fn try_idle_shutdown(&self) -> Option<bool> {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::TryIdleShutdown { reply: reply_tx })
            .await
            .is_err()
        {
            return None;
        }
        reply_rx.await.ok()
    }

    async fn try_lru_evict(&self) -> Option<bool> {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::TryLruEvict { reply: reply_tx })
            .await
            .is_err()
        {
            return None;
        }
        reply_rx.await.ok()
    }

    async fn clear_retained_config_overrides(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::ClearRetainedConfigOverrides { reply: reply_tx })
            .await
            .is_ok()
        {
            let _ = reply_rx.await;
        }
    }

    async fn delete_shutdown(&self) {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self
            .tx
            .send(ActorCommand::DeleteShutdown { reply: reply_tx })
            .await
            .is_ok()
        {
            let _ = tokio::time::timeout(Duration::from_secs(10), reply_rx).await;
        }
        self.wait_exit().await;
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
        self.wait_exit().await;
    }

    async fn wait_exit(&self) {
        let mut rx = self.exit_done.clone();
        while !*rx.borrow() {
            if rx.changed().await.is_err() {
                break;
            }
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

    fn clear(&mut self) {
        self.frames.clear();
        self.total_bytes = 0;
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
    BeforeUserPrompt(ContractErrorCategory),
    AfterUserPrompt(ContractErrorCategory),
}

impl DispatchPromptError {
    const fn into_category(self) -> ContractErrorCategory {
        match self {
            Self::BeforeUserPrompt(cat) | Self::AfterUserPrompt(cat) => cat,
        }
    }
}

#[derive(Default)]
struct SharedServerLruTracker {
    by_harness: HashMap<String, VecDeque<String>>,
}

impl SharedServerLruTracker {
    fn touch(&mut self, harness_id: &str, session_id: &str) {
        let queue = self.by_harness.entry(harness_id.to_owned()).or_default();
        if let Some(pos) = queue.iter().position(|id| id == session_id) {
            queue.remove(pos);
        }
        queue.push_back(session_id.to_owned());
    }

    fn remove(&mut self, harness_id: &str, session_id: &str) {
        if let Some(queue) = self.by_harness.get_mut(harness_id) {
            if let Some(pos) = queue.iter().position(|id| id == session_id) {
                queue.remove(pos);
            }
            if queue.is_empty() {
                self.by_harness.remove(harness_id);
            }
        }
    }

    fn remove_session_anywhere(&mut self, session_id: &str) {
        let empty_harnesses: Vec<String> = self
            .by_harness
            .iter_mut()
            .filter_map(|(hid, queue)| {
                if let Some(pos) = queue.iter().position(|id| id == session_id) {
                    queue.remove(pos);
                }
                queue.is_empty().then(|| hid.clone())
            })
            .collect();
        for hid in empty_harnesses {
            self.by_harness.remove(&hid);
        }
    }

    fn len_for(&self, harness_id: &str) -> usize {
        self.by_harness.get(harness_id).map_or(0, VecDeque::len)
    }

    fn candidates_oldest_first(&self, harness_id: &str, keep_session_id: &str) -> Vec<String> {
        self.by_harness.get(harness_id).map_or_else(Vec::new, |q| {
            q.iter()
                .filter(|id| id.as_str() != keep_session_id)
                .cloned()
                .collect()
        })
    }

    fn clear(&mut self) {
        self.by_harness.clear();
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
    anchor_created_at_ms: HashMap<u64, i64>,
    allocator: Arc<TimelineGenerationAllocator>,
    replay_ring: ReplayRing,
    next_sub_id: u64,
    subscribers: HashMap<u64, mpsc::Sender<SessionStreamEvent>>,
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
    shared_server_lru: Arc<Mutex<SharedServerLruTracker>>,
    watch_tx: Arc<watch::Sender<u64>>,
    attention: Arc<AttentionTracker>,
}

impl ActorContext {
    fn touch_activity(&mut self) {
        self.last_activity = tokio::time::Instant::now();
        self.idle_notice_pending = false;
        self.idle_backoff_until = None;
        if self.native_lifecycle == HarnessNativeLifecycle::SharedServer
            && let Ok(mut guard) = self.shared_server_lru.lock()
        {
            guard.touch(&self.harness_id, &self.session_id);
        }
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
        if let Some(model_id) = patch.model {
            self.observed_model = Some(model_id.clone());
            self.pending_override_model = None;
            if retain_on_resume {
                self.retained_override_model = Some(model_id);
            }
        }
        if let Some(mode_id) = patch.permission_mode {
            self.observed_permission_mode = Some(mode_id.clone());
            self.pending_override_permission_mode = None;
            if retain_on_resume {
                self.retained_override_permission_mode = Some(mode_id);
            }
        }
        for (key, value) in patch.session_options {
            self.observed_session_options
                .insert(key.clone(), value.clone());
            self.pending_override_session_options.remove(&key);
            if retain_on_resume {
                self.retained_override_session_options.insert(key, value);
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

    fn emit_delta(
        &mut self,
        item_key: Option<&str>,
        mut delta: TimelineDelta,
        merge_mode: DeltaMergeMode,
    ) {
        let stamp = match item_key {
            Some(key) if !key.is_empty() => self.sequencer.upsert_keyed_item(key),
            _ => self.sequencer.assign_new_anchor(),
        };
        let Ok(stamp) = stamp else {
            return;
        };
        let anchor_seq = stamp.anchor_seq().get();
        let created_at_ms = match delta.created_at_ms {
            Some(ts) => *self.anchor_created_at_ms.entry(anchor_seq).or_insert(ts),
            None => *self
                .anchor_created_at_ms
                .entry(anchor_seq)
                .or_insert_with(current_unix_ms),
        };
        delta.created_at_ms = Some(created_at_ms);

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
        self.broadcast_event(&SessionStreamEvent::Delta(Box::new(frame)));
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

        if attach_live {
            self.next_sub_id = self.next_sub_id.wrapping_add(1);
            self.subscribers.insert(self.next_sub_id, tx);
        }
        self.touch_activity();

        CursorSubscription {
            generation: current_gen,
            events: rx,
        }
    }

    async fn ensure_harness_ready(
        &mut self,
    ) -> Result<Arc<dyn HarnessSessionHandle>, ContractErrorCategory> {
        let target_patch = SessionOptionPatch {
            model: self.pending_override_model.clone(),
            permission_mode: self.pending_override_permission_mode.clone(),
            session_options: self.pending_override_session_options.clone(),
        };
        let (handle, _) = self
            .ensure_harness_ready_with_target_config(target_patch, true)
            .await?;
        Ok(handle)
    }

    #[allow(clippy::too_many_lines)]
    async fn ensure_harness_ready_with_target_config(
        &mut self,
        target_patch: SessionOptionPatch,
        emit_watch_snapshot: bool,
    ) -> Result<(Arc<dyn HarnessSessionHandle>, bool), ContractErrorCategory> {
        if let Some(existing) = &self.harness {
            return Ok((Arc::clone(existing), false));
        }

        let spec = HarnessLaunchSpec {
            harness_id: self.harness_id.clone(),
            workspace_path: self.workspace_path.clone(),
            root_session_id: Some(self.session_id.clone()),
        };
        let is_resume = self.native_session_id.is_some();
        let eff_model: Option<String> = target_patch
            .model
            .or_else(|| self.pending_override_model.clone())
            .or_else(|| {
                is_resume
                    .then(|| self.retained_override_model.clone())
                    .flatten()
            });
        let eff_mode: Option<String> = target_patch
            .permission_mode
            .or_else(|| self.pending_override_permission_mode.clone())
            .or_else(|| {
                is_resume
                    .then(|| self.retained_override_permission_mode.clone())
                    .flatten()
            });
        let mut eff_session_options = BTreeMap::new();
        if is_resume {
            eff_session_options.extend(self.retained_override_session_options.clone());
        }
        for (k, v) in &self.pending_override_session_options {
            eff_session_options.insert(k.clone(), v.clone());
        }
        for (k, v) in target_patch.session_options {
            eff_session_options.insert(k, v);
        }
        let has_target_config =
            eff_model.is_some() || eff_mode.is_some() || !eff_session_options.is_empty();

        let (opened, initial_config_applied) = if let Some(native_id) = &self.native_session_id {
            let opened = self
                .harness_port
                .resume_session(spec, native_id.clone())
                .await?;
            (opened, false)
        } else {
            let initial_cfg = HarnessInitialSessionConfig {
                model: eff_model.clone(),
                permission_mode: eff_mode.clone(),
                session_options: eff_session_options.clone(),
            };
            let StartedHarnessSession {
                session,
                initial_config_applied,
            } = self
                .harness_port
                .start_session_with_config(spec, initial_cfg)
                .await?;
            (session, initial_config_applied)
        };

        let effective_caps = if let Some(caps) = opened.session_capabilities.clone() {
            caps
        } else if is_unprobed_standard_acp(&self.capabilities) {
            self.harness_port.capabilities(&self.harness_id).await
        } else {
            self.capabilities.clone()
        };

        let mut applied_via_set_config = false;
        if has_target_config && !initial_config_applied {
            if (is_unprobed_standard_acp(&self.capabilities)
                || opened.session_capabilities.is_some())
                && let Err(err) = validate_configured_against_capabilities(
                    eff_model.as_deref(),
                    eff_mode.as_deref(),
                    &effective_caps,
                )
            {
                let _ = opened.handle.shutdown().await;
                return Err(err);
            }
            if !eff_session_options.is_empty()
                && let Err(err) = validate_options_for_scope_detailed(
                    &eff_session_options,
                    SessionOptionScopeWire::Session,
                    &effective_caps,
                    false,
                )
            {
                let _ = opened.handle.shutdown().await;
                return Err(err.category());
            }
            let target_set_patch = SessionOptionPatch {
                model: eff_model.clone(),
                permission_mode: eff_mode.clone(),
                session_options: eff_session_options.clone(),
            };
            // 先于持久绑定 native_session_id 下发显式配置，失败立即原子回收受管进程句柄。
            if let Err(apply_err) = opened.handle.set_session_config(&target_set_patch).await {
                if is_resume
                    && !apply_err.applied_patch.is_empty()
                    && !opened.handle.requires_runtime_config_reapply_on_resume()
                {
                    self.record_applied_config_patch(apply_err.applied_patch, false);
                    self.persist_session_config_snapshot();
                    self.sync_live_state_and_bump_watch();
                }
                let _ = opened.handle.shutdown().await;
                return Err(apply_err.category);
            }
            applied_via_set_config = true;
        } else if has_target_config {
            if (is_unprobed_standard_acp(&self.capabilities)
                || opened.session_capabilities.is_some())
                && let Err(err) = validate_configured_against_capabilities(
                    eff_model.as_deref(),
                    eff_mode.as_deref(),
                    &effective_caps,
                )
            {
                let _ = opened.handle.shutdown().await;
                return Err(err);
            }
            if !eff_session_options.is_empty()
                && let Err(err) = validate_options_for_scope_detailed(
                    &eff_session_options,
                    SessionOptionScopeWire::Session,
                    &effective_caps,
                    false,
                )
            {
                let _ = opened.handle.shutdown().await;
                return Err(err.category());
            }
        }

        let mut bound_native_id: Option<String> = None;
        if let Some(new_native_id) = opened.native_session_id {
            let store = Arc::clone(&self.control_store);
            let sid = self.session_id.clone();
            let id_to_bind = new_native_id.clone();
            let now_ms = current_unix_ms();
            let bind_fut = tokio::task::spawn_blocking(move || {
                store.bind_native_session_id(&sid, &id_to_bind, now_ms)
            });
            let Ok(Ok(joined)) = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bind_fut).await else {
                let _ = opened.handle.shutdown().await;
                return Err(ContractErrorCategory::InternalUnavailable);
            };
            if let Err(err) = joined {
                let _ = opened.handle.shutdown().await;
                return Err(ContractErrorCategory::from(&err));
            }
            bound_native_id = Some(new_native_id);
        }

        if let Some(new_native_id) = bound_native_id {
            self.native_session_id = Some(new_native_id);
        }
        self.capabilities = effective_caps;
        // 显式待下发配置已在本次建连/恢复落定，立即清零以防止持久会话二次覆写回环（D2）；
        // 若驱动仅在句柄内存维护回合级覆写（如 Codex），仅将本次实际显式下发过的维度保留至 retained_override_*。
        let retain_on_resume =
            applied_via_set_config && opened.handle.requires_runtime_config_reapply_on_resume();
        self.pending_override_model = None;
        self.pending_override_permission_mode = None;

        if let Some(explicit_model) = eff_model {
            self.observed_model = Some(explicit_model.clone());
            if retain_on_resume {
                self.retained_override_model = Some(explicit_model);
            }
        } else if is_resume {
            if let Some(native_model) = opened.initial_model {
                self.observed_model = Some(native_model);
            } else if self.observed_model.is_none() {
                self.observed_model
                    .clone_from(&self.capabilities.default_model);
            }
        } else if self.observed_model.is_none() {
            self.observed_model = opened
                .initial_model
                .or_else(|| self.capabilities.default_model.clone());
        }

        if let Some(explicit_mode) = eff_mode {
            self.observed_permission_mode = Some(explicit_mode.clone());
            if retain_on_resume {
                self.retained_override_permission_mode = Some(explicit_mode);
            }
        } else if is_resume {
            if let Some(native_mode) = opened.initial_permission_mode {
                self.observed_permission_mode = Some(native_mode);
            } else if self.observed_permission_mode.is_none() {
                self.observed_permission_mode
                    .clone_from(&self.capabilities.default_permission_mode);
            }
        } else if self.observed_permission_mode.is_none() {
            self.observed_permission_mode = opened
                .initial_permission_mode
                .or_else(|| self.capabilities.default_permission_mode.clone());
        }

        self.pending_override_session_options.clear();
        if !eff_session_options.is_empty() {
            for (k, v) in eff_session_options {
                self.observed_session_options.insert(k.clone(), v.clone());
                if retain_on_resume {
                    self.retained_override_session_options.insert(k, v);
                }
            }
        } else if is_resume {
            if !opened.initial_session_options.is_empty() {
                self.observed_session_options = opened.initial_session_options;
            }
        } else if self.observed_session_options.is_empty()
            && !opened.initial_session_options.is_empty()
        {
            self.observed_session_options = opened.initial_session_options;
        }

        let handle = Arc::clone(&opened.handle);
        self.harness = Some(opened.handle);
        self.harness_events = Some(opened.events);
        if emit_watch_snapshot {
            self.persist_session_config_snapshot();
            self.sync_live_state_and_bump_watch();
        }
        Ok((handle, applied_via_set_config || initial_config_applied))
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
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
    }

    async fn claim_prompt_attachments(
        &self,
        blob_ids: &[String],
        owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        if blob_ids.is_empty() {
            return Ok(());
        }
        let blob_lease = Arc::clone(&self.blob_lease);
        let ids = blob_ids.to_vec();
        let sid = self.session_id.clone();
        let owner = owner_client_id.to_owned();
        let now_ms = current_unix_ms();
        let bridge = tokio::task::spawn_blocking(move || {
            blob_lease.claim_for_session(&ids, &sid, &owner, now_ms)
        });
        tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        Ok(())
    }

    const fn advance_turn_past_active(&mut self) {
        self.turn_index = self
            .turn_index
            .saturating_add(1)
            .saturating_add(self.reserved_turns_after_active);
        self.reserved_turns_after_active = 0;
    }

    fn drain_queued_prompts_as_cancelled(&mut self) {
        if self.queued_prompts.is_empty() {
            return;
        }
        if !self.is_dirty {
            self.snapshot_sink.mark_session_active(&self.session_id);
            self.is_dirty = true;
        }
        while let Some(queued) = self.queued_prompts.pop_front() {
            let turn_index = if self.active_run_id.is_some() {
                let reserved = self
                    .turn_index
                    .saturating_add(1)
                    .saturating_add(self.reserved_turns_after_active);
                self.reserved_turns_after_active =
                    self.reserved_turns_after_active.saturating_add(1);
                reserved
            } else {
                let current = self.turn_index;
                self.turn_index = self.turn_index.saturating_add(1);
                current
            };
            self.prompt_seq = self.prompt_seq.wrapping_add(1);
            let user_item_key = format!("user_{}", self.prompt_seq);
            self.emit_delta(
                Some(&user_item_key),
                TimelineDelta {
                    item_key: user_item_key.clone(),
                    kind: TimelineItemKind::UserPrompt,
                    turn_index,
                    is_complete: true,
                    text_delta: Some(queued.text),
                    subagent_session_id: None,
                    delegation: None,
                    approval_card: None,
                    file_diff: None,
                    turn_usage: None,
                    prompt_status: Some(UserPromptStatus::CancelledQueued),
                    plan_checklist: None,
                    elicitation_card: None,
                    diagnostic_notice: None,
                    created_at_ms: None,
                },
                DeltaMergeMode::Replace,
            );
        }
    }

    async fn refresh_cold_capabilities_if_needed<F>(
        &mut self,
        has_capability: F,
    ) -> Result<(), ContractErrorCategory>
    where
        F: Fn(&HarnessCapabilities) -> bool,
    {
        if has_capability(&self.capabilities) || self.harness.is_some() {
            return Ok(());
        }
        let refreshed = self.harness_port.capabilities(&self.harness_id).await;
        self.capabilities = refreshed;
        if !has_capability(&self.capabilities) {
            let _ = self.ensure_harness_ready().await?;
        }
        Ok(())
    }

    async fn handle_prompt(
        &mut self,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.touch_activity();
        if text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let norm_effort = match options.effort {
            Some(raw_effort) => {
                let trimmed = raw_effort.trim();
                if trimmed.is_empty() {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                self.refresh_cold_capabilities_if_needed(|c| c.supports_effort)
                    .await?;
                if !self.capabilities.supports_effort {
                    return Err(ContractErrorCategory::CapabilityUnsupported);
                }
                if !self.capabilities.supported_efforts.is_empty()
                    && !self
                        .capabilities
                        .supported_efforts
                        .iter()
                        .any(|allowed| allowed == trimmed)
                {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        let norm_turn_options = if options.turn_options.is_empty() {
            BTreeMap::new()
        } else {
            // 非法语法/保留键/超限先行拦截，未声明扩展选项仅刷能力快照而绝不盲目唤醒冷态子进程。
            validate_options_syntax_detailed(&options.turn_options)
                .map_err(SessionConfigValidationError::category)?;
            if self.harness.is_none() && self.capabilities.option_descriptors.is_empty() {
                self.capabilities = self.harness_port.capabilities(&self.harness_id).await;
            }
            validate_turn_options(&options.turn_options, &self.capabilities)?
        };
        let norm_options = TurnPromptOptions {
            effort: norm_effort,
            turn_options: norm_turn_options,
        };
        if self.active_run_id.is_some() {
            if self.queued_prompts.len() >= self.max_queued_inputs {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            // 先校验队列空位再原子认领，避免队满拒绝产生持久孤儿附件。
            self.claim_prompt_attachments(&attachment_blob_ids, &submitted_by)
                .await?;
            self.touch_activity();
            self.next_run_seq = self.next_run_seq.wrapping_add(1);
            let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
            self.queued_prompts.push_back(QueuedPrompt {
                run_id: run_id.clone(),
                text,
                attachment_blob_ids,
                options: norm_options,
                _submitted_by: submitted_by,
            });
            self.sync_live_state_and_bump_watch();
            return Ok(SessionPromptAcceptedResult {
                session_id: self.session_id.clone(),
                run_id,
            });
        }

        self.touch_activity();
        self.next_run_seq = self.next_run_seq.wrapping_add(1);
        let run_id = format!("run_{}_{}", self.session_id, self.next_run_seq);
        self.dispatch_prompt_now(
            &run_id,
            text,
            attachment_blob_ids,
            norm_options,
            Some(&submitted_by),
        )
        .await
        .map_err(DispatchPromptError::into_category)?;

        Ok(SessionPromptAcceptedResult {
            session_id: self.session_id.clone(),
            run_id,
        })
    }

    async fn dispatch_prompt_now(
        &mut self,
        run_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        claim_owner: Option<&str>,
    ) -> Result<(), DispatchPromptError> {
        // 先确保驱动与原生会话就绪，再认领附件，防止唤醒失败产生孤儿脏标或孤儿持久 Blob。
        let handle = self
            .ensure_harness_ready()
            .await
            .map_err(DispatchPromptError::BeforeUserPrompt)?;
        if let Some(owner) = claim_owner {
            self.claim_prompt_attachments(&attachment_blob_ids, owner)
                .await
                .map_err(DispatchPromptError::BeforeUserPrompt)?;
        }
        if !self.is_dirty {
            self.snapshot_sink.mark_session_active(&self.session_id);
            self.is_dirty = true;
        }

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

        self.active_run_id = Some(run_id.to_owned());
        self.clear_idle_warning();
        self.sync_live_state_and_bump_watch();
        if let Err(err) = handle
            .prompt_with_options(&text, &attachment_blob_ids, &options)
            .await
        {
            self.active_run_id = None;
            self.sync_live_state_and_bump_watch();
            return Err(DispatchPromptError::AfterUserPrompt(err));
        }
        self.attention.clear_session_failed(&self.session_id);
        Ok(())
    }

    async fn handle_steer(
        &mut self,
        text: String,
        attachment_blob_ids: Vec<String>,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        self.touch_activity();
        if text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !self.capabilities.supports_steer {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let Some(run_id) = self.active_run_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Some(expected_native_turn_id) = self.current_turn_native_id.clone() else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let Some(handle) = self.harness.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        // 活跃期并发直发插话请求（绕开阻塞排队的提示词队列）；业务拒绝绝不终止既有流。
        let accepted_turn_id = handle
            .steer(&text, &attachment_blob_ids, &expected_native_turn_id)
            .await?;

        self.prompt_seq = self.prompt_seq.wrapping_add(1);
        let user_item_key = format!("steer_{}", self.prompt_seq);
        let turn_index = self.turn_index;
        self.emit_delta(
            Some(&user_item_key),
            TimelineDelta {
                item_key: user_item_key.clone(),
                kind: TimelineItemKind::UserPrompt,
                turn_index,
                is_complete: true,
                text_delta: Some(text),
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
        self.clear_idle_warning();
        self.sync_live_state_and_bump_watch();
        Ok(SessionSteeredResult {
            session_id: self.session_id.clone(),
            run_id,
            turn_id: accepted_turn_id,
        })
    }

    async fn handle_revert(
        &mut self,
        before_turn_index: u32,
    ) -> Result<SessionRevertedResult, ContractErrorCategory> {
        self.touch_activity();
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

        if let Some(handle) = self.harness.as_ref().map(Arc::clone) {
            handle.revert_thread(&before_native_turn_id).await?;
        } else {
            let spec = HarnessLaunchSpec {
                harness_id: self.harness_id.clone(),
                workspace_path: self.workspace_path.clone(),
                root_session_id: Some(self.session_id.clone()),
            };
            self.harness_port
                .revert_thread(spec, native_id, before_native_turn_id)
                .await?;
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
        self.broadcast_event(&SessionStreamEvent::Reset(new_gen));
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
        self.touch_activity();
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
        self.refresh_cold_capabilities_if_needed(|c| c.supports_review)
            .await?;
        if !self.capabilities.supports_review {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let handle = self.ensure_harness_ready().await?;
        if !self.is_dirty {
            self.snapshot_sink.mark_session_active(&self.session_id);
            self.is_dirty = true;
        }
        self.next_run_seq = self.next_run_seq.wrapping_add(1);
        let run_id = format!("rev_{}_{}", self.session_id, self.next_run_seq);
        self.active_run_id = Some(run_id.clone());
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

    #[allow(clippy::too_many_lines)]
    async fn handle_approval_decide(
        &mut self,
        approval_id: String,
        decision: PermissionDecisionInput,
        source_channel: ApprovalSourceChannel,
        source_actor: String,
    ) -> Result<ApprovalDecidedResult, ContractErrorCategory> {
        let Some(pending_ref) = (!approval_id.trim().is_empty())
            .then(|| self.pending_approvals.get(&approval_id))
            .flatten()
            .filter(|pending| !pending.responder.is_closed())
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        let (selected_option_id, harness_decision, card_status) = match decision {
            PermissionDecisionInput::Selected { option_id } => {
                let Some(matched) = pending_ref
                    .options
                    .iter()
                    .find(|opt| opt.option_id == option_id)
                else {
                    // 伪造或不存在的 optionId 绝不消费待决审批。
                    return Err(ContractErrorCategory::InvalidRequest);
                };
                (
                    Some(matched.option_id.clone()),
                    HarnessPermissionDecision::Selected {
                        option_id_raw_json: matched.option_id_raw_json.clone(),
                    },
                    ApprovalCardStatus::Approved,
                )
            }
            PermissionDecisionInput::Cancelled => (
                None,
                HarnessPermissionDecision::Cancelled,
                ApprovalCardStatus::Cancelled,
            ),
        };

        if self
            .approval_audit_finalizer
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return Err(ContractErrorCategory::InternalUnavailable);
        }

        // 回送之前持久化来源和拟议裁决。只有驱动回执才能确定最终审计结果。
        let audit_record = ApprovalAuditRecord {
            session_id: self.session_id.clone(),
            subagent_session_id: pending_ref.subagent_session_id.clone(),
            approval_id: approval_id.clone(),
            decision: ApprovalAuditDecision::Prepared,
            selected_option_id: selected_option_id.clone(),
            source_channel,
            source_actor,
            decided_at_ms: current_unix_ms(),
        };
        self.prepare_approval_audit(audit_record).await?;

        let Some(pending) = self.pending_approvals.remove(&approval_id) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        self.attention
            .resolve_pending_approval(&self.session_id, &approval_id);
        let delivered = pending.responder.send(harness_decision).is_ok()
            && pending.response_committed.await.unwrap_or(false);
        let (status, selected_option_id) = if delivered {
            (card_status, selected_option_id)
        } else {
            (ApprovalCardStatus::Cancelled, None)
        };
        self.finalize_approval_audit(approval_id.clone(), delivered)
            .await;

        let item_key = format!("approval:{}", pending.approval_id);
        let card = ApprovalCardPayload {
            approval_id: pending.approval_id.clone(),
            tool_call_id: pending.tool_call_id,
            tool_name: pending.tool_name,
            status,
            selected_option_id,
            options: to_wire_options(&pending.options),
            subagent_session_id: pending.subagent_session_id.clone(),
        };
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index: pending.turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: pending.subagent_session_id,
                delegation: None,
                approval_card: Some(card),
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
        self.sync_live_state_and_bump_watch();
        self.touch_activity();
        if !delivered {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        Ok(ApprovalDecidedResult {
            session_id: self.session_id.clone(),
            approval_id,
            applied: true,
        })
    }

    async fn handle_elicitation_respond(
        &mut self,
        elicitation_id: String,
        decision: ElicitationDecisionInput,
        is_local_owner: bool,
    ) -> Result<ElicitationRespondedResult, ContractErrorCategory> {
        let validated =
            self.elicitations
                .prepare_decision(&elicitation_id, decision, is_local_owner)?;
        let Some(pending) = self.elicitations.take_for_resolution(&elicitation_id) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        self.attention
            .resolve_pending_elicitation(&self.session_id, &pending.elicitation_id);
        let delivered = pending.responder.send(validated.harness_decision).is_ok()
            && pending.response_committed.await.unwrap_or(false);
        let (status, submitted_answer) = if delivered {
            (validated.target_status, validated.submitted_answer)
        } else {
            (ElicitationCardStatus::Cancelled, None)
        };
        let (item_key, delta) = build_elicitation_timeline_delta(
            &pending.elicitation_id,
            pending.mode,
            pending.subagent_session_id,
            pending.questions,
            pending.allow_custom_input,
            pending.url_auth_wire,
            status,
            submitted_answer,
            pending.turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
        self.sync_live_state_and_bump_watch();
        self.touch_activity();
        if !delivered {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        Ok(ElicitationRespondedResult {
            session_id: self.session_id.clone(),
            elicitation_id: pending.elicitation_id,
            status,
        })
    }

    async fn handle_elicitation_open_url(
        &mut self,
        elicitation_id: String,
    ) -> Result<ElicitationOpenUrlResult, ContractErrorCategory> {
        let raw_url = self.elicitations.pending_url_for_open(&elicitation_id)?;
        let browser = Arc::clone(&self.external_browser_port);
        let bridge = tokio::task::spawn_blocking(move || browser.open_external_url(&raw_url));
        match tokio::time::timeout(Duration::from_secs(5), bridge).await {
            Ok(Ok(Ok(()))) => {
                if let Some((item_key, delta)) =
                    self.elicitations.mark_url_browser_opened(&elicitation_id)
                {
                    self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
                }
                self.sync_live_state_and_bump_watch();
                self.touch_activity();
                Ok(ElicitationOpenUrlResult {
                    session_id: self.session_id.clone(),
                    elicitation_id,
                    opened: true,
                })
            }
            Ok(Ok(Err(err))) => Err(err),
            Ok(Err(_)) | Err(_) => Err(ContractErrorCategory::InternalUnavailable),
        }
    }

    fn emit_diagnostic_notice(
        &mut self,
        kind: DiagnosticNoticeKind,
        method: Option<String>,
        summary: String,
        subagent_session_id: Option<String>,
    ) {
        let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
        let seq = self.next_diagnostic_notice_seq;
        self.next_diagnostic_notice_seq = self.next_diagnostic_notice_seq.saturating_add(1);
        let notice_id = format!("diag-{seq}");
        let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
            let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
            (sub_turn, format!("sub:{sub}:t{sub_turn}:diag:{seq}"))
        } else {
            let root_turn = self.turn_index;
            (root_turn, format!("t{root_turn}:diag:{seq}"))
        };
        let payload = DiagnosticNoticePayload {
            notice_id,
            kind,
            method,
            summary,
            subagent_session_id: norm_sub.clone(),
        };
        self.emit_delta(
            Some(&scoped_key),
            TimelineDelta {
                item_key: scoped_key.clone(),
                kind: TimelineItemKind::DiagnosticNotice,
                turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: norm_sub,
                delegation: None,
                approval_card: None,
                file_diff: None,
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: Some(payload),
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
    }

    fn fail_close_single_pending(&mut self, pending: PendingApproval) {
        let _ = pending.responder.send(HarnessPermissionDecision::Cancelled);
        let item_key = format!("approval:{}", pending.approval_id);
        let card = ApprovalCardPayload {
            approval_id: pending.approval_id,
            tool_call_id: pending.tool_call_id,
            tool_name: pending.tool_name,
            status: ApprovalCardStatus::Cancelled,
            selected_option_id: None,
            options: to_wire_options(&pending.options),
            subagent_session_id: pending.subagent_session_id.clone(),
        };
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index: pending.turn_index,
                is_complete: true,
                text_delta: None,
                subagent_session_id: pending.subagent_session_id,
                delegation: None,
                approval_card: Some(card),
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
    }

    async fn prepare_approval_audit(
        &self,
        record: ApprovalAuditRecord,
    ) -> Result<(), ContractErrorCategory> {
        let store = Arc::clone(&self.control_store);
        let bridge = tokio::task::spawn_blocking(move || store.record_approval_audit(record));
        tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))
    }

    async fn finalize_approval_audit(&mut self, approval_id: String, committed: bool) {
        if let Some(completed) = self.approval_audit_finalizer.take() {
            let _ = completed.await;
        }
        let store = Arc::clone(&self.control_store);
        let target = Arc::new((self.session_id.clone(), approval_id));
        let stop = self.stop_approval_audit.clone();
        let (first_attempt, attempted) = oneshot::channel();
        self.approval_audit_finalizer = Some(tokio::spawn(async move {
            let mut first_attempt = Some(first_attempt);
            loop {
                let store = Arc::clone(&store);
                let target = Arc::clone(&target);
                let result = tokio::task::spawn_blocking(move || {
                    store.finalize_approval_audit(&target.0, &target.1, committed)
                })
                .await;
                let retry = matches!(result, Ok(Err(ControlStoreError::Unavailable(_))));
                if let Some(attempt) = first_attempt.take() {
                    let _ = attempt.send(retry);
                }
                if !retry {
                    break;
                }
                tokio::select! {
                    biased;
                    () = stop.cancelled() => break,
                    () = tokio::time::sleep(APPROVAL_AUDIT_RETRY_DELAY) => {}
                }
            }
        }));
        // 常规路径在返回前定案。暂时不可写时，重试仅触及审计行。
        if matches!(
            tokio::time::timeout(STORE_BRIDGE_TIMEOUT, attempted).await,
            Ok(Ok(false))
        ) && let Some(completed) = self.approval_audit_finalizer.take()
        {
            let _ = completed.await;
        }
    }

    fn fail_close_pending_approvals(&mut self) {
        if self.pending_approvals.is_empty() {
            return;
        }
        let drained = std::mem::take(&mut self.pending_approvals);
        for (approval_id, pending) in drained {
            self.fail_close_single_pending(pending);
            self.attention
                .resolve_pending_approval(&self.session_id, &approval_id);
        }
        self.sync_live_state_and_bump_watch();
    }

    fn fail_close_pending_approvals_for_failure(&mut self) {
        if self.pending_approvals.is_empty() {
            return;
        }
        let drained = std::mem::take(&mut self.pending_approvals);
        for (_, pending) in drained {
            self.fail_close_single_pending(pending);
        }
    }

    fn fail_close_subagent_approvals(&mut self, subagent_session_id: &str) {
        let matching_ids: Vec<String> = self
            .pending_approvals
            .iter()
            .filter(|(_, p)| p.subagent_session_id.as_deref() == Some(subagent_session_id))
            .map(|(id, _)| id.clone())
            .collect();
        if matching_ids.is_empty() {
            return;
        }
        for id in matching_ids {
            if let Some(pending) = self.pending_approvals.remove(&id) {
                self.fail_close_single_pending(pending);
                self.attention
                    .resolve_pending_approval(&self.session_id, &id);
            }
        }
        self.sync_live_state_and_bump_watch();
    }

    fn fail_close_single_elicitation(&mut self, pending: PendingElicitation) {
        let _ = pending
            .responder
            .send(HarnessElicitationDecision::Cancelled);
        let (item_key, delta) = build_elicitation_timeline_delta(
            &pending.elicitation_id,
            pending.mode,
            pending.subagent_session_id,
            pending.questions,
            pending.allow_custom_input,
            pending.url_auth_wire,
            ElicitationCardStatus::Cancelled,
            None,
            pending.turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
    }

    fn fail_close_pending_elicitations(&mut self) {
        let drained = self.elicitations.drain_all();
        if drained.is_empty() {
            return;
        }
        for pending in drained {
            let id = pending.elicitation_id.clone();
            self.fail_close_single_elicitation(pending);
            self.attention
                .resolve_pending_elicitation(&self.session_id, &id);
        }
        self.sync_live_state_and_bump_watch();
    }

    fn fail_close_pending_elicitations_for_failure(&mut self) {
        for pending in self.elicitations.drain_all() {
            self.fail_close_single_elicitation(pending);
        }
    }

    fn fail_close_subagent_elicitations(&mut self, subagent_session_id: &str) {
        let drained = self.elicitations.drain_subagent(subagent_session_id);
        if drained.is_empty() {
            return;
        }
        for pending in drained {
            let id = pending.elicitation_id.clone();
            self.fail_close_single_elicitation(pending);
            self.attention
                .resolve_pending_elicitation(&self.session_id, &id);
        }
        self.sync_live_state_and_bump_watch();
    }

    async fn handle_cancel(&mut self) -> Result<(), ContractErrorCategory> {
        self.touch_activity();
        self.clear_idle_warning();
        self.fail_close_pending_approvals();
        self.fail_close_pending_elicitations();
        self.drain_queued_prompts_as_cancelled();
        self.sync_live_state_and_bump_watch();
        let Some(handle) = &self.harness else {
            return Ok(());
        };
        handle.cancel().await
    }

    #[allow(clippy::too_many_lines)]
    async fn handle_harness_event(&mut self, event: HarnessStreamEvent) {
        match event {
            HarnessStreamEvent::TurnStarted { native_turn_id } => {
                if !native_turn_id.trim().is_empty() {
                    self.current_turn_native_id = Some(native_turn_id.clone());
                    self.turn_anchors
                        .insert(self.turn_index, native_turn_id.clone());
                    self.snapshot_sink.record_turn_anchor(
                        &self.session_id,
                        self.sequencer.generation(),
                        self.turn_index,
                        &native_turn_id,
                    );
                }
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::Delta {
                item_key,
                subagent_session_id,
                kind,
                is_complete,
                merge_mode,
                text_delta,
            } => {
                self.handle_stream_delta(
                    &item_key,
                    subagent_session_id,
                    kind,
                    is_complete,
                    merge_mode,
                    text_delta,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::FileDiff {
                item_key,
                item_id,
                files,
                is_complete,
            } => {
                self.handle_harness_file_diff(item_key, item_id, files, is_complete)
                    .await;
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnUsage { usage } => {
                let turn_index = self.turn_index;
                let scoped_key = format!("t{turn_index}:usage");
                self.emit_delta(
                    Some(&scoped_key),
                    TimelineDelta {
                        item_key: scoped_key.clone(),
                        kind: TimelineItemKind::TurnUsage,
                        turn_index,
                        is_complete: true,
                        text_delta: None,
                        subagent_session_id: None,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: Some(usage),
                        prompt_status: None,
                        plan_checklist: None,
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                    DeltaMergeMode::Replace,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::PlanChecklist {
                subagent_session_id,
                payload,
            } => {
                let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
                let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
                    let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
                    (sub_turn, format!("sub:{sub}:t{sub_turn}:plan"))
                } else {
                    let root_turn = self.turn_index;
                    (root_turn, format!("t{root_turn}:plan"))
                };
                let bounded = bound_plan_checklist_payload(payload);
                let is_complete = !bounded.items.is_empty()
                    && bounded
                        .items
                        .iter()
                        .all(|item| item.status == PlanChecklistItemStatus::Completed);
                self.emit_delta(
                    Some(&scoped_key),
                    TimelineDelta {
                        item_key: scoped_key.clone(),
                        kind: TimelineItemKind::PlanChecklist,
                        turn_index,
                        is_complete,
                        text_delta: None,
                        subagent_session_id: norm_sub,
                        delegation: None,
                        approval_card: None,
                        file_diff: None,
                        turn_usage: None,
                        prompt_status: None,
                        plan_checklist: Some(bounded),
                        elicitation_card: None,
                        diagnostic_notice: None,
                        created_at_ms: None,
                    },
                    DeltaMergeMode::Replace,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::SubagentDelegated {
                delegation_id,
                subagent_session_id,
                parent_session_id,
                parent_tool_call_id,
                title,
                status,
            } => {
                self.handle_subagent_delegated(
                    delegation_id,
                    subagent_session_id,
                    parent_session_id,
                    parent_tool_call_id,
                    title,
                    status,
                );
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id,
                stop_reason,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.handle_subagent_turn_finished(&subagent_session_id, &stop_reason);
            }
            HarnessStreamEvent::PermissionRequested(req) => {
                self.clear_idle_warning();
                self.handle_permission_requested(req);
            }
            HarnessStreamEvent::PermissionCancelled { approval_id } => {
                if let Some(pending) = self.pending_approvals.remove(&approval_id) {
                    self.fail_close_single_pending(pending);
                    self.attention
                        .resolve_pending_approval(&self.session_id, &approval_id);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::ElicitationRequested(req) => {
                self.clear_idle_warning();
                self.handle_elicitation_requested(req);
            }
            HarnessStreamEvent::ElicitationCancelled { elicitation_id } => {
                if let Some(pending) = self.elicitations.take_pending(&elicitation_id) {
                    self.fail_close_single_elicitation(pending);
                    self.attention
                        .resolve_pending_elicitation(&self.session_id, &elicitation_id);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id,
                method,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.emit_diagnostic_notice(
                    DiagnosticNoticeKind::UnsupportedReverseRequest,
                    Some(method),
                    "底层 Harness 发起了当前尚未支持的反向交互请求，已返回未实现（-32601）且未中断当前会话。"
                        .to_owned(),
                    subagent_session_id,
                );
            }
            HarnessStreamEvent::BlockedExternalUrlAuth {
                subagent_session_id,
                summary,
            } => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
                self.emit_diagnostic_notice(
                    DiagnosticNoticeKind::BlockedExternalUrlAuth,
                    Some("elicitation/create".to_owned()),
                    summary,
                    subagent_session_id,
                );
            }
            HarnessStreamEvent::TurnIdleWarning { warning } => {
                if self.active_run_id.is_some()
                    && self.pending_approvals.is_empty()
                    && self.elicitations.is_empty()
                    && self.idle_warning != Some(warning)
                {
                    self.idle_warning = Some(warning);
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnIdleWarningCleared => {
                if self.clear_idle_warning() {
                    self.sync_live_state_and_bump_watch();
                }
            }
            HarnessStreamEvent::TurnFinished { stop_reason } => {
                self.clear_idle_warning();
                self.handle_harness_turn_finished(&stop_reason).await;
            }
            HarnessStreamEvent::Failed { category, message } => {
                self.clear_idle_warning();
                self.current_turn_native_id = None;
                self.fail_close_pending_approvals_for_failure();
                self.fail_close_pending_elicitations_for_failure();
                self.attention.transition_session_failed(&self.session_id);
                self.emit_failed_delta(category, message);
                self.advance_turn_past_active();
                self.drain_queued_prompts_as_cancelled();
                self.harness = None;
                self.harness_events = None;
                self.sync_live_state_and_bump_watch();
            }
        }
        self.touch_activity();
    }

    async fn handle_harness_file_diff(
        &mut self,
        item_key: String,
        item_id: String,
        files: Vec<HarnessFileDiffItem>,
        is_complete: bool,
    ) {
        let turn_index = self.turn_index;
        let scoped_key = format!("t{turn_index}:{item_key}");
        let mut remaining_frame_budget = MAX_FRAME_DIFF_PREVIEW_BYTES;
        let mut total_raw_bytes = 0_u64;
        let mut out_entries = Vec::with_capacity(files.len());

        for item in files {
            let raw_bytes = item.diff.as_bytes();
            let raw_len = u64::try_from(raw_bytes.len()).unwrap_or(u64::MAX);
            total_raw_bytes = total_raw_bytes.saturating_add(raw_len);
            let allowed = MAX_SINGLE_DIFF_PREVIEW_BYTES.min(remaining_frame_budget);
            let (preview, truncated, diff_blob_id) = if raw_bytes.len() > allowed {
                let preview = truncate_diff_utf8_prefix(&item.diff, allowed).to_owned();
                let digest_hex = format!("{:x}", Sha256::digest(raw_bytes));
                let df_id = format!("df-{}", &digest_hex[..32]);
                let blob_lease = Arc::clone(&self.blob_lease);
                let sid = self.session_id.clone();
                let df_clone = df_id.clone();
                let diff_bytes = raw_bytes.to_vec();
                let persisted = tokio::task::spawn_blocking(move || {
                    blob_lease.put_session_readonly_blob(
                        &df_clone,
                        &sid,
                        "text/plain; charset=utf-8",
                        &diff_bytes,
                    )
                })
                .await
                .is_ok_and(|res| res.is_ok());
                (preview, true, persisted.then_some(df_id))
            } else {
                (item.diff, false, None)
            };
            remaining_frame_budget = remaining_frame_budget.saturating_sub(preview.len());
            out_entries.push(FileDiffEntry {
                path: item.path,
                kind: item.kind,
                move_path: item.move_path,
                byte_len: raw_len,
                preview,
                truncated,
                diff_blob_id,
            });
        }

        let payload = FileDiffPayload {
            item_id,
            files: out_entries,
            total_raw_bytes,
        };
        self.emit_delta(
            Some(&scoped_key),
            TimelineDelta {
                item_key: scoped_key.clone(),
                kind: TimelineItemKind::FileDiff,
                turn_index,
                is_complete,
                text_delta: None,
                subagent_session_id: None,
                delegation: None,
                approval_card: None,
                file_diff: Some(payload),
                turn_usage: None,
                prompt_status: None,
                plan_checklist: None,
                elicitation_card: None,
                diagnostic_notice: None,
                created_at_ms: None,
            },
            DeltaMergeMode::Replace,
        );
    }

    async fn handle_harness_turn_finished(&mut self, stop_reason: &str) {
        self.fail_close_pending_approvals();
        self.fail_close_pending_elicitations();
        self.current_turn_native_id = None;
        let turn_index = self.turn_index;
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
            DeltaMergeMode::Append,
        );
        self.active_run_id = None;
        self.advance_turn_past_active();
        if let Some(next) = self.queued_prompts.pop_front() {
            // 排队提示词在入队时已完成原子认领，出队派发传入 claim_owner = None 跳过二次认领。
            let fallback = next.clone();
            if let Err(err) = self
                .dispatch_prompt_now(
                    &next.run_id,
                    next.text,
                    next.attachment_blob_ids,
                    next.options,
                    None,
                )
                .await
            {
                match err {
                    DispatchPromptError::BeforeUserPrompt(cat) => {
                        self.queued_prompts.push_front(fallback);
                        self.drain_queued_prompts_as_cancelled();
                        self.emit_failed_delta(cat, "派发排队提示词失败".to_owned());
                        self.turn_index = self.turn_index.saturating_add(1);
                    }
                    DispatchPromptError::AfterUserPrompt(cat) => {
                        self.emit_failed_delta(cat, "派发排队提示词失败".to_owned());
                        self.turn_index = self.turn_index.saturating_add(1);
                        self.drain_queued_prompts_as_cancelled();
                    }
                }
                self.attention.transition_session_failed(&self.session_id);
            }
        } else if self.is_dirty {
            self.snapshot_sink.flush_session_clean(&self.session_id);
            self.is_dirty = false;
        }
        self.sync_live_state_and_bump_watch();
    }

    fn handle_stream_delta(
        &mut self,
        item_key: &str,
        subagent_session_id: Option<String>,
        kind: TimelineItemKind,
        is_complete: bool,
        merge_mode: DeltaMergeMode,
        text_delta: Option<String>,
    ) {
        let norm_sub = subagent_session_id.filter(|s| !s.trim().is_empty());
        let (turn_index, scoped_key) = if let Some(ref sub) = norm_sub {
            let sub_turn = *self.subagent_turns.get(sub).unwrap_or(&0);
            (sub_turn, format!("sub:{sub}:t{sub_turn}:{item_key}"))
        } else {
            let root_turn = self.turn_index;
            (root_turn, format!("t{root_turn}:{item_key}"))
        };
        self.emit_delta(
            Some(&scoped_key),
            TimelineDelta {
                item_key: scoped_key.clone(),
                kind,
                turn_index,
                is_complete,
                text_delta,
                subagent_session_id: norm_sub,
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
            merge_mode,
        );
    }

    fn handle_subagent_delegated(
        &mut self,
        delegation_id: String,
        subagent_session_id: String,
        parent_session_id: String,
        parent_tool_call_id: Option<String>,
        title: String,
        status: SubagentStatus,
    ) {
        if delegation_id.trim().is_empty() || subagent_session_id.trim().is_empty() {
            return;
        }
        // 将根原生 ID 与空白 parent_session_id 归一化为根主会话逻辑 ID，确保侧表检索命中。
        let norm_parent = if parent_session_id.trim().is_empty()
            || self.native_session_id.as_deref() == Some(parent_session_id.as_str())
        {
            self.session_id.clone()
        } else {
            parent_session_id
        };
        self.subagent_turns
            .entry(subagent_session_id.clone())
            .or_insert(0);

        let (scope_sub, scope_turn) = if norm_parent == self.session_id {
            (None, self.turn_index)
        } else {
            let p_turn = *self.subagent_turns.get(&norm_parent).unwrap_or(&0);
            (Some(norm_parent.clone()), p_turn)
        };

        let item_key = format!("delegation:{delegation_id}");
        let is_complete = matches!(
            status,
            SubagentStatus::Completed | SubagentStatus::Failed | SubagentStatus::Cancelled
        );
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                item_key: item_key.clone(),
                kind: TimelineItemKind::SubagentDelegation,
                turn_index: scope_turn,
                is_complete,
                text_delta: Some(title.clone()),
                subagent_session_id: scope_sub,
                delegation: Some(SubagentDelegationPayload {
                    delegation_id,
                    subagent_session_id,
                    parent_session_id: norm_parent,
                    parent_tool_call_id,
                    title,
                    status,
                }),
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
    }

    fn handle_subagent_turn_finished(&mut self, subagent_session_id: &str, stop_reason: &str) {
        if subagent_session_id.trim().is_empty() {
            return;
        }
        self.fail_close_subagent_approvals(subagent_session_id);
        self.fail_close_subagent_elicitations(subagent_session_id);
        let sub_turn = *self.subagent_turns.get(subagent_session_id).unwrap_or(&0);
        let end_key = format!("sub:{subagent_session_id}:t{sub_turn}:turn_end");
        self.emit_delta(
            Some(&end_key),
            TimelineDelta {
                item_key: end_key.clone(),
                kind: TimelineItemKind::AssistantMessage,
                turn_index: sub_turn,
                is_complete: true,
                text_delta: if stop_reason == "cancelled" {
                    Some(String::new())
                } else {
                    None
                },
                subagent_session_id: Some(subagent_session_id.to_owned()),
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
            DeltaMergeMode::Append,
        );
        let counter = self
            .subagent_turns
            .entry(subagent_session_id.to_owned())
            .or_insert(0);
        *counter = counter.saturating_add(1);
        self.sync_live_state_and_bump_watch();
    }

    fn handle_permission_requested(&mut self, req: HarnessPermissionRequest) {
        let norm_sub = req.subagent_session_id.filter(|s| !s.trim().is_empty());
        let turn_index = norm_sub.as_ref().map_or(self.turn_index, |sub| {
            *self.subagent_turns.get(sub).unwrap_or(&0)
        });
        let item_key = format!("approval:{}", req.approval_id);
        let card = ApprovalCardPayload {
            approval_id: req.approval_id.clone(),
            tool_call_id: req.tool_call_id.clone(),
            tool_name: req.tool_name.clone(),
            status: ApprovalCardStatus::Pending,
            selected_option_id: None,
            options: to_wire_options(&req.options),
            subagent_session_id: norm_sub.clone(),
        };
        self.emit_delta(
            Some(&item_key),
            TimelineDelta {
                item_key: item_key.clone(),
                kind: TimelineItemKind::ApprovalCard,
                turn_index,
                is_complete: false,
                text_delta: Some(req.tool_name.clone()),
                subagent_session_id: norm_sub.clone(),
                delegation: None,
                approval_card: Some(card),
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
        let approval_id = req.approval_id.clone();
        self.pending_approvals.insert(
            approval_id.clone(),
            PendingApproval {
                approval_id: req.approval_id,
                subagent_session_id: norm_sub,
                tool_call_id: req.tool_call_id,
                tool_name: req.tool_name,
                options: req.options,
                responder: req.responder,
                response_committed: req.response_committed,
                turn_index,
            },
        );
        self.attention
            .record_pending_approval(&self.session_id, &approval_id);
        self.sync_live_state_and_bump_watch();
    }

    fn handle_elicitation_requested(&mut self, req: HarnessElicitationRequest) {
        let norm_sub = req.subagent_session_id.filter(|s| !s.trim().is_empty());
        let turn_index = norm_sub.as_ref().map_or(self.turn_index, |sub| {
            *self.subagent_turns.get(sub).unwrap_or(&0)
        });
        let (mode, url_auth_wire, raw_auth_url) = match req.url_auth {
            Some(url_auth) => (
                ElicitationMode::Url,
                Some(url_auth.wire),
                Some(url_auth.raw_url),
            ),
            None => (ElicitationMode::Form, None, None),
        };
        let (item_key, delta) = build_elicitation_timeline_delta(
            &req.elicitation_id,
            mode,
            norm_sub.clone(),
            req.questions.clone(),
            req.allow_custom_input,
            url_auth_wire.clone(),
            ElicitationCardStatus::Pending,
            None,
            turn_index,
        );
        self.emit_delta(Some(&item_key), delta, DeltaMergeMode::Replace);
        let elicitation_id = req.elicitation_id.clone();
        self.elicitations.insert(PendingElicitation {
            elicitation_id: req.elicitation_id,
            mode,
            subagent_session_id: norm_sub,
            questions: req.questions,
            allow_custom_input: req.allow_custom_input,
            url_auth_wire,
            raw_auth_url,
            responder: req.responder,
            response_committed: req.response_committed,
            turn_index,
        });
        self.attention
            .record_pending_elicitation(&self.session_id, &elicitation_id);
        self.sync_live_state_and_bump_watch();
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
        self.active_run_id = None;
    }

    async fn handle_resume_only(&mut self) -> Result<TimelineGeneration, ContractErrorCategory> {
        self.touch_activity();
        let _ = self.ensure_harness_ready().await?;
        Ok(self.sequencer.generation())
    }

    async fn handle_delete_shutdown(&mut self) {
        let subscribers = std::mem::take(&mut self.subscribers);
        for (_, tx) in subscribers {
            match tx.try_send(SessionStreamEvent::Deleted) {
                Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    let _ = tokio::time::timeout(
                        Duration::from_millis(250),
                        tx.send(SessionStreamEvent::Deleted),
                    )
                    .await;
                }
            }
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
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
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
        self.refresh_cold_capabilities_if_needed(|c| c.supports_fork)
            .await?;
        if !self.capabilities.supports_fork {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        Ok((native_id, self.capabilities.clone()))
    }

    async fn handle_update_config(
        &mut self,
        params: SessionConfigUpdateParams,
    ) -> Result<(), ContractErrorCategory> {
        let syntax = validate_session_config_syntax(&params)?;

        let mut applied_on_open = false;
        if self.harness.is_none() {
            // D3 移除静态模型白名单后，仅当显式请求权限模式且本地尚无权限枚举，或携带扩展选项且本地尚无声明时按需刷新能力快照。
            let missing_permission_modes =
                syntax.permission_mode.is_some() && self.capabilities.permission_modes.is_empty();
            let missing_option_descriptors = !syntax.session_options.is_empty()
                && self.capabilities.option_descriptors.is_empty();
            if missing_permission_modes || missing_option_descriptors {
                let refreshed = self.harness_port.capabilities(&self.harness_id).await;
                self.capabilities = refreshed;
                let still_missing = syntax.permission_mode.is_some()
                    && self.capabilities.permission_modes.is_empty();
                // 扩展选项严格先校验能力白名单，不因未声明键盲目唤醒标准 ACP 子进程。
                if !syntax.session_options.is_empty() {
                    let _ = validate_options_for_scope_detailed(
                        &syntax.session_options,
                        SessionOptionScopeWire::Session,
                        &self.capabilities,
                        false,
                    )
                    .map_err(SessionConfigValidationError::category)?;
                }
                if still_missing && self.capabilities.driver_track == DriverTrackWire::StandardAcp {
                    let eff_model = syntax
                        .model
                        .clone()
                        .or_else(|| self.pending_override_model.clone());
                    let eff_mode = syntax
                        .permission_mode
                        .clone()
                        .or_else(|| self.pending_override_permission_mode.clone());
                    let mut eff_opts = self.pending_override_session_options.clone();
                    eff_opts.extend(syntax.session_options.clone());
                    // 跳过建连中间 Watch 脉冲并在成功下发合并目标配置后免除二次重复 RPC。
                    let (_, applied) = self
                        .ensure_harness_ready_with_target_config(
                            SessionOptionPatch {
                                model: eff_model,
                                permission_mode: eff_mode,
                                session_options: eff_opts,
                            },
                            false,
                        )
                        .await?;
                    applied_on_open = applied;
                }
            }
        }

        let patch = validate_session_config_update(&params, &self.capabilities)?;

        if !applied_on_open && let Some(handle) = self.harness.as_ref().map(Arc::clone) {
            let target_patch = SessionOptionPatch {
                model: patch.model,
                permission_mode: patch.permission_mode,
                session_options: patch.session_options,
            };
            let retain_on_resume = handle.requires_runtime_config_reapply_on_resume();
            match handle.set_session_config(&target_patch).await {
                Ok(()) => {
                    self.record_applied_config_patch(target_patch, retain_on_resume);
                }
                Err(apply_err) => {
                    if !apply_err.applied_patch.is_empty() {
                        self.record_applied_config_patch(apply_err.applied_patch, retain_on_resume);
                        self.persist_session_config_snapshot();
                        self.touch_activity();
                        self.sync_live_state_and_bump_watch();
                    }
                    return Err(apply_err.category);
                }
            }
        } else if !applied_on_open {
            // 冷态尚未建连：记录为待首次唤醒一次性下发的显式覆写，唤醒落定后即清零。
            if let Some(model_id) = patch.model {
                self.pending_override_model = Some(model_id);
            }
            if let Some(mode_id) = patch.permission_mode {
                self.pending_override_permission_mode = Some(mode_id);
            }
            self.pending_override_session_options
                .extend(patch.session_options);
        }
        self.persist_session_config_snapshot();
        self.touch_activity();
        self.sync_live_state_and_bump_watch();
        Ok(())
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
        if let Some(handle) = self.harness.take() {
            let _ = handle.shutdown().await;
        }
        if let Some(task) = self.approval_audit_finalizer.take() {
            let _ = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, task).await;
        }
        self.harness_events = None;
        if self.is_dirty {
            self.snapshot_sink.flush_session_clean(&self.session_id);
            self.is_dirty = false;
        }
        self.sync_live_state_and_bump_watch();
        self.subscribers.clear();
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
async fn dispatch_actor_command(ctx: &mut ActorContext, cmd: ActorCommand) -> bool {
    match cmd {
        ActorCommand::Prompt {
            text,
            attachment_blob_ids,
            options,
            submitted_by,
            reply,
        } => {
            let res = ctx
                .handle_prompt(text, attachment_blob_ids, options, submitted_by)
                .await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::Steer {
            text,
            attachment_blob_ids,
            reply,
        } => {
            let res = ctx.handle_steer(text, attachment_blob_ids).await;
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
        ActorCommand::UpdateConfig { params, reply } => {
            let res = ctx.handle_update_config(params).await;
            let _ = reply.send(res);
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
        ActorCommand::ResumeOnly { reply } => {
            let res = ctx.handle_resume_only().await;
            let _ = reply.send(res);
            true
        }
        ActorCommand::TryIdleShutdown { reply } => {
            if ctx.can_idle_shutdown_now() {
                ctx.handle_shutdown().await;
                let _ = reply.send(true);
                return false;
            }
            ctx.idle_notice_pending = false;
            ctx.idle_backoff_until = None;
            let _ = reply.send(false);
            true
        }
        ActorCommand::TryLruEvict { reply } => {
            if ctx.is_idle_for_reclaim() {
                ctx.handle_shutdown().await;
                let _ = reply.send(true);
                return false;
            }
            let _ = reply.send(false);
            true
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
        ActorCommand::DeleteShutdown { reply } => {
            ctx.handle_delete_shutdown().await;
            let _ = reply.send(());
            false
        }
        ActorCommand::Shutdown { reply } => {
            ctx.handle_shutdown().await;
            let _ = reply.send(());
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
    loop {
        let has_events = ctx.harness_events.is_some();
        let idle_deadline = ctx.idle_sleep_deadline();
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
                if !dispatch_actor_command(&mut ctx, cmd).await {
                    break;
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
                match idle_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            }, if idle_deadline.is_some() => {
                ctx.notify_idle_reclaim_due();
            }
        }
    }
    let _ = exit_tx.send(true);
}

/// 会话级硬删除进行中 RAII 守卫，释放时自动从 `deleting_sessions` 集合撤回。
pub struct DeletingSessionGuard {
    session_id: String,
    deleting_sessions: Arc<Mutex<HashSet<String>>>,
}

impl Drop for DeletingSessionGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.deleting_sessions.lock() {
            guard.remove(&self.session_id);
        }
    }
}

/// 工作区级 Worktree 清理排他 RAII 守卫，在排空与移除窗口阻断并发恢复、新建与外部接管。
pub struct WorkspaceCleaningGuard {
    canonical_workspace_path: String,
    cleaning_workspaces: Arc<Mutex<HashSet<String>>>,
}

impl Drop for WorkspaceCleaningGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.cleaning_workspaces.lock() {
            guard.remove(&self.canonical_workspace_path);
        }
    }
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

async fn run_idle_coordinator_step(
    idle_rx: &mut mpsc::Receiver<(String, u64)>,
    actors_weak: &Weak<tokio::sync::Mutex<HashMap<String, SessionActorHandle>>>,
    summaries_weak: &Weak<Mutex<HashMap<String, (u64, SessionLiveSummary)>>>,
    lru_weak: &Weak<Mutex<SharedServerLruTracker>>,
    watch_weak: &Weak<watch::Sender<u64>>,
    cancel: &CancellationToken,
) -> bool {
    let notice = tokio::select! {
        () = cancel.cancelled() => return false,
        msg = idle_rx.recv() => match msg {
            Some(m) => m,
            None => return false,
        }
    };
    let (session_id, expected_actor_id) = notice;
    let Some(actors) = actors_weak.upgrade() else {
        return false;
    };
    let candidate = {
        let guard = actors.lock().await;
        guard
            .get(&session_id)
            .filter(|h| h.actor_instance_id == expected_actor_id)
            .cloned()
    };
    let Some(handle) = candidate else {
        return true;
    };
    // 严格保持在 actors 锁外 await Actor 确认，避免与重恢复形成锁序死锁。
    if handle.try_idle_shutdown().await == Some(true) {
        let removed = {
            let mut guard = actors.lock().await;
            if guard
                .get(&session_id)
                .is_some_and(|h| h.actor_instance_id == expected_actor_id)
            {
                guard.remove(&session_id)
            } else {
                None
            }
        };
        if let Some(old_handle) = removed {
            let old_inst = old_handle.actor_instance_id;
            if old_handle.native_lifecycle == HarnessNativeLifecycle::SharedServer
                && let Some(lru) = lru_weak.upgrade()
                && let Ok(mut g) = lru.lock()
            {
                g.remove(&old_handle.harness_id, &session_id);
            }
            old_handle.wait_exit().await;
            if let Some(summaries) = summaries_weak.upgrade()
                && let Ok(mut g) = summaries.lock()
                && g.get(&session_id)
                    .is_some_and(|(inst, _)| *inst == old_inst)
            {
                g.remove(&session_id);
            }
            if let Some(watch_tx) = watch_weak.upgrade() {
                watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
            }
        }
    }
    true
}

async fn run_idle_coordinator(
    mut idle_rx: mpsc::Receiver<(String, u64)>,
    actors_weak: Weak<tokio::sync::Mutex<HashMap<String, SessionActorHandle>>>,
    summaries_weak: Weak<Mutex<HashMap<String, (u64, SessionLiveSummary)>>>,
    lru_weak: Weak<Mutex<SharedServerLruTracker>>,
    watch_weak: Weak<watch::Sender<u64>>,
    cancel: CancellationToken,
) {
    while run_idle_coordinator_step(
        &mut idle_rx,
        &actors_weak,
        &summaries_weak,
        &lru_weak,
        &watch_weak,
        &cancel,
    )
    .await
    {}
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
    actors: Arc<tokio::sync::Mutex<HashMap<String, SessionActorHandle>>>,
    deleting_sessions: Arc<Mutex<HashSet<String>>>,
    cleaning_workspaces: Arc<Mutex<HashSet<String>>>,
    live_summaries: Arc<Mutex<HashMap<String, (u64, SessionLiveSummary)>>>,
    session_configs: Arc<Mutex<HashMap<String, SessionConfigSnapshot>>>,
    shared_server_lru: Arc<Mutex<SharedServerLruTracker>>,
    watch_tx: Arc<watch::Sender<u64>>,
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
        let (watch_tx, _) = watch::channel(1_u64);
        let (idle_tx, idle_rx) = mpsc::channel(IDLE_NOTICE_CHANNEL_CAPACITY);
        let actors = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
        let live_summaries = Arc::new(Mutex::new(HashMap::new()));
        let watch_tx = Arc::new(watch_tx);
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
            actors,
            deleting_sessions: Arc::new(Mutex::new(HashSet::new())),
            cleaning_workspaces: Arc::new(Mutex::new(HashSet::new())),
            live_summaries,
            session_configs: Arc::new(Mutex::new(HashMap::new())),
            shared_server_lru: Arc::new(Mutex::new(SharedServerLruTracker::default())),
            watch_tx,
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

    /// 触发全局状态观察通道修订号递增。
    pub fn notify_watch_updated(&self) {
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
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

    /// 在会话归档后无破坏性清理活跃 Actor 内保留覆写与内存配置缓存并清除待关注状态（绝不关闭既有流订阅）。
    pub async fn clear_archived_session_runtime(&self, session_id: &str) {
        let handle = {
            let guard = self.actors.lock().await;
            guard.get(session_id).cloned()
        };
        if let Some(handle) = handle {
            handle.clear_retained_config_overrides().await;
        }
        if let Ok(mut configs) = self.session_configs.lock() {
            configs.remove(session_id);
        }
        self.clear_session_attention(session_id);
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
            let actors_weak = Arc::downgrade(&self.actors);
            let summaries_weak = Arc::downgrade(&self.live_summaries);
            let lru_weak = Arc::downgrade(&self.shared_server_lru);
            let watch_weak = Arc::downgrade(&self.watch_tx);
            let child_cancel = self.shutdown_token.child_token();
            rt.spawn(run_idle_coordinator(
                idle_rx,
                actors_weak,
                summaries_weak,
                lru_weak,
                watch_weak,
                child_cancel,
            ));
        }
    }

    /// 返回监督器配置的会话策略。
    #[must_use]
    pub const fn policy(&self) -> SessionResourcePolicy {
        self.policy
    }

    /// 订阅全局动态状态修订通知（会话创建、运行启停、排队与待决审批变更时递增）。
    #[must_use]
    pub fn subscribe_watch_revisions(&self) -> watch::Receiver<u64> {
        self.watch_tx.subscribe()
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

    /// 返回当前已装配并常驻内存的活跃会话数量。
    pub async fn active_session_count(&self) -> u32 {
        let guard = self.actors.lock().await;
        u32::try_from(guard.len()).unwrap_or(u32::MAX)
    }

    /// 注册正在进行的硬删除会话守卫，阻断删除窗口内并发恢复或创建幽灵 Actor。
    ///
    /// # Errors
    ///
    /// 会话标识空白或该会话已存在并发硬删除流程时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn begin_deleting_session(
        &self,
        session_id: &str,
    ) -> Result<DeletingSessionGuard, ContractErrorCategory> {
        if session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut guard = self
            .deleting_sessions
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if !guard.insert(session_id.to_owned()) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(DeletingSessionGuard {
            session_id: session_id.to_owned(),
            deleting_sessions: Arc::clone(&self.deleting_sessions),
        })
    }

    /// 检查指定会话是否正处于并发硬删除守卫窗口内。
    ///
    /// # Errors
    ///
    /// 删除守卫锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub(crate) fn is_deleting_session(
        &self,
        session_id: &str,
    ) -> Result<bool, ContractErrorCategory> {
        let guard = self
            .deleting_sessions
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(guard.contains(session_id))
    }

    /// 注册指定规范化工作区路径的 Worktree 清理排他守卫。
    ///
    /// # Errors
    ///
    /// 若该路径已处于并发清理中，返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn begin_cleaning_workspace(
        &self,
        canonical_workspace_path: &str,
    ) -> Result<WorkspaceCleaningGuard, ContractErrorCategory> {
        if canonical_workspace_path.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut guard = self
            .cleaning_workspaces
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if !guard.insert(canonical_workspace_path.to_owned()) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        Ok(WorkspaceCleaningGuard {
            canonical_workspace_path: canonical_workspace_path.to_owned(),
            cleaning_workspaces: Arc::clone(&self.cleaning_workspaces),
        })
    }

    /// 查询指定规范化工作区路径是否正处于清理排空窗口。
    ///
    /// # Errors
    ///
    /// 锁中毒时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn is_cleaning_workspace(
        &self,
        canonical_workspace_path: &str,
    ) -> Result<bool, ContractErrorCategory> {
        let guard = self
            .cleaning_workspaces
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(guard.contains(canonical_workspace_path))
    }

    /// 停用并等待退出绑定到指定规范化工作区路径的全部活跃 `SessionActor`（含受管进程组回收）。
    pub async fn shutdown_actors_for_workspace(&self, canonical_workspace_path: &str) -> usize {
        let target_handles: Vec<(String, SessionActorHandle)> = {
            let mut guard = self.actors.lock().await;
            let matched_ids: Vec<String> = guard
                .iter()
                .filter(|(_, h)| h.canonical_workspace_path == canonical_workspace_path)
                .map(|(sid, _)| sid.clone())
                .collect();
            let mut removed = Vec::with_capacity(matched_ids.len());
            for sid in matched_ids {
                if let Some(handle) = guard.remove(&sid) {
                    removed.push((sid, handle));
                }
            }
            removed
        };

        let count = target_handles.len();
        for (sid, handle) in target_handles {
            let old_inst = handle.actor_instance_id;
            if handle.native_lifecycle == HarnessNativeLifecycle::SharedServer
                && let Ok(mut lru) = self.shared_server_lru.lock()
            {
                lru.remove(&handle.harness_id, &sid);
            }
            handle.shutdown().await;
            if let Ok(mut summaries) = self.live_summaries.lock()
                && summaries
                    .get(&sid)
                    .is_some_and(|(inst, _)| *inst == old_inst)
            {
                summaries.remove(&sid);
            }
        }
        if count > 0 {
            self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
        }
        count
    }

    /// 停用并销毁正在运行的会话 Actor（先推送 `Deleted` 关闭全部在线订阅，再停进程组）。
    pub async fn delete_active_session(&self, session_id: &str) {
        let removed = {
            let mut guard = self.actors.lock().await;
            guard.remove(session_id)
        };
        if let Some(handle) = removed {
            let old_inst = handle.actor_instance_id;
            if handle.native_lifecycle == HarnessNativeLifecycle::SharedServer
                && let Ok(mut lru) = self.shared_server_lru.lock()
            {
                lru.remove(&handle.harness_id, session_id);
            }
            handle.delete_shutdown().await;
            if let Ok(mut summaries) = self.live_summaries.lock()
                && summaries
                    .get(session_id)
                    .is_some_and(|(inst, _)| *inst == old_inst)
            {
                summaries.remove(session_id);
            }
        } else {
            if let Ok(mut lru) = self.shared_server_lru.lock() {
                lru.remove_session_anywhere(session_id);
            }
            if let Ok(mut summaries) = self.live_summaries.lock() {
                summaries.remove(session_id);
            }
        }
        if let Ok(mut configs) = self.session_configs.lock() {
            configs.remove(session_id);
        }
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
    }

    /// 确认目标会话存在并已就绪（供认领临时附件前前置验证，避免无效会话误转正）。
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

        let has_explicit_init_cfg =
            model.is_some() || permission_mode.is_some() || !session_options.is_empty();
        let mut cached_caps: Option<HarnessCapabilities> = None;
        let initial_cfg = if has_explicit_init_cfg {
            let caps = self.harness_port.capabilities(&harness_id).await;
            let patch = validate_initial_session_config_with_options_detailed(
                model.as_deref(),
                permission_mode.as_deref(),
                &session_options,
                &caps,
            )
            .map_err(SessionCreateError::InitialConfig)?;
            cached_caps = Some(caps);
            patch
        } else {
            validate_initial_session_config_with_options_detailed(
                None,
                None,
                &BTreeMap::new(),
                &HarnessCapabilities::default(),
            )
            .map_err(SessionCreateError::InitialConfig)?
        };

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
            store.register_workspace(ws_record)?;
            store.create_session(sess_record)
        });
        let stored = match tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge).await {
            Ok(Ok(Ok(rec))) => rec,
            Ok(Ok(Err(err))) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(match err {
                    ControlStoreError::AlreadyExists(_) => SessionCreateError::StoreConflict,
                    ControlStoreError::NotFound(_) | ControlStoreError::InvalidInput(_) => {
                        SessionCreateError::StoreInvalidInput
                    }
                    ControlStoreError::Unavailable(_) => SessionCreateError::StoreUnavailable,
                });
            }
            Ok(Err(_)) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(SessionCreateError::StoreUnavailable);
            }
            Err(_) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(SessionCreateError::StoreTimeout);
            }
        };

        let capabilities = match cached_caps {
            Some(caps) => caps,
            None => self.harness_port.capabilities(&harness_id).await,
        };
        // D2：等于默认值的初始配置归一为 None，避免首连或首轮发送冗余覆写参数。
        let pending_model = initial_cfg
            .model
            .filter(|m| capabilities.default_model.as_deref() != Some(m.as_str()));
        let pending_mode = initial_cfg
            .permission_mode
            .filter(|pm| capabilities.default_permission_mode.as_deref() != Some(pm.as_str()));
        let pending_session_options = initial_cfg.session_options;
        if pending_model.is_some() || pending_mode.is_some() || !pending_session_options.is_empty()
        {
            let snap = SessionConfigSnapshot {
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
            };
            if let Ok(mut guard) = self.session_configs.lock() {
                guard.insert(session_id.clone(), snap);
            }
        }
        let handle = match self.ensure_actor_for_record(stored, bound_ws_path).await {
            Ok(h) => h,
            Err(err) => {
                self.rollback_new_session(&session_id).await;
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(SessionCreateError::ActorInitFailed(err));
            }
        };
        let sub = match handle.subscribe(None).await {
            Ok(s) => s,
            Err(err) => {
                self.rollback_new_session(&session_id).await;
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(SessionCreateError::ActorSubscribeFailed(
                    err.into_contract_error(),
                ));
            }
        };
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
        Ok(SessionCreatedResult {
            session_id,
            generation: sub.generation,
            capabilities,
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
        if self.is_cleaning_workspace(&canonical_ws)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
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
            self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
        }

        Ok(ExternalRegistration {
            session,
            workspace_path: canonical_ws,
            newly_registered,
        })
    }

    /// 首次自动登记外部会话后若后续校验或唤醒失败，回滚刚创建的孤儿会话记录及内存状态。
    pub async fn rollback_new_session(&self, session_id: &str) {
        let _delete_guard = self.begin_deleting_session(session_id).ok();
        self.delete_active_session(session_id).await;
        let sink = Arc::clone(&self.snapshot_sink);
        let sid_snap = session_id.to_owned();
        let snap_bridge = tokio::task::spawn_blocking(move || sink.delete_session_hard(&sid_snap));
        let _ = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, snap_bridge).await;
        let store = Arc::clone(&self.control_store);
        let sid = session_id.to_owned();
        let bridge = tokio::task::spawn_blocking(move || store.delete_session_hard(&sid));
        let _ = tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge).await;
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
    }

    /// 仅唤醒/确认已绑定原生会话的恢复能力（不发送新提示词）。
    ///
    /// # Errors
    ///
    /// 会话不存在或底层 `session/resume` 失败/不支持时返回对应 [`ContractErrorCategory`]。
    pub async fn resume_session_only(
        &self,
        session_id: &str,
    ) -> Result<TimelineGeneration, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.resume_only().await {
            Ok(generation) => Ok(generation),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .resume_only()
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 向指定主会话派发用户输入提示词及已认领附件列表。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数非法或下行驱动失败时返回 [`ContractErrorCategory`]。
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
    pub async fn prompt_session_with_options(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
        options: TurnPromptOptions,
        submitted_by: String,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .prompt_with_options(
                text.clone(),
                attachment_blob_ids.clone(),
                options.clone(),
                submitted_by.clone(),
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .prompt_with_options(text, attachment_blob_ids, options, submitted_by)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 在目标会话活跃回合中执行实时插话纠偏（`session_steer`）。
    ///
    /// # Errors
    ///
    /// 会话无活跃可插话回合、引擎不支持或对端业务拒收（如 `activeTurnNotSteerable`）时返回对应错误。
    pub async fn steer_session(
        &self,
        session_id: &str,
        text: String,
        attachment_blob_ids: Vec<String>,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle
            .steer(text.clone(), attachment_blob_ids.clone())
            .await
        {
            Ok(res) => Ok(res),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .steer(text, attachment_blob_ids)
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
    pub async fn fork_session(
        &self,
        source_session_id: &str,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        self.fork_session_with_worktree(source_session_id, None, None, None)
            .await
    }

    /// 从既有原生会话派生独立分支新会话，并支持按需挂载独立受管 Git Worktree。
    ///
    /// # Errors
    ///
    /// 参数非法、源会话忙碌、未绑定原生会话、Worktree 未启用、分支冲突或派生/落库失败时返回对应错误
    /// （创建 Worktree 后若后续步骤失败会自动补偿移除新建工作树）。
    #[allow(clippy::too_many_lines)]
    pub async fn fork_session_with_worktree(
        &self,
        source_session_id: &str,
        use_worktree: Option<bool>,
        base_branch: Option<String>,
        new_branch: Option<String>,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        if source_session_id.trim().is_empty() || self.is_deleting_session(source_session_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let wants_worktree = use_worktree == Some(true);
        if (wants_worktree || base_branch.is_some() || new_branch.is_some())
            && !self.worktree_port.is_enabled()
        {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if let Some(ref base) = base_branch
            && base.trim().is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if let Some(ref nb) = new_branch
            && nb.trim().is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !wants_worktree && (base_branch.is_some() || new_branch.is_some()) {
            return Err(ContractErrorCategory::InvalidRequest);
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
            return Err(ContractErrorCategory::InvalidRequest);
        };
        if self.is_cleaning_workspace(&workspace_path)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let seq = self.next_session_seq.fetch_add(1, Ordering::Relaxed);
        let now_ms = current_unix_ms();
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
                .prepare_worktree(WorktreeCreateRequest {
                    source_workspace_path: workspace_path,
                    base_branch,
                    new_branch: target_branch,
                })
                .await?;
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

        let new_native_id = match self
            .harness_port
            .fork_thread(
                HarnessLaunchSpec {
                    harness_id: src_record.harness_id.clone(),
                    workspace_path: target_ws_path.clone(),
                    root_session_id: Some(source_session_id.to_owned()),
                },
                source_native_id,
            )
            .await
        {
            Ok(native_id) => native_id,
            Err(err) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(err);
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
            if let Some(ws_rec) = ws_record_opt {
                store_create.register_workspace(ws_rec)?;
            }
            store_create.create_session(new_record)
        });
        let stored = match tokio::time::timeout(STORE_BRIDGE_TIMEOUT, bridge).await {
            Ok(Ok(Ok(rec))) => rec,
            Ok(Ok(Err(err))) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(ContractErrorCategory::from(&err));
            }
            Ok(Err(_)) | Err(_) => {
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(ContractErrorCategory::InternalUnavailable);
            }
        };

        let new_handle = match self.ensure_actor_for_record(stored, target_ws_path).await {
            Ok(h) => h,
            Err(err) => {
                self.rollback_new_session(&forked_session_id).await;
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(err);
            }
        };
        let sub = match new_handle.subscribe(None).await {
            Ok(s) => s,
            Err(err) => {
                self.rollback_new_session(&forked_session_id).await;
                if let Some(ref wt_path) = created_wt_cleanup_path {
                    let _ = self.worktree_port.remove_worktree(wt_path).await;
                }
                return Err(err.into_contract_error());
            }
        };
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));

        Ok(SessionForkedResult {
            source_session_id: source_session_id.to_owned(),
            forked_session_id,
            generation: sub.generation,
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
        let handle = self.get_or_recover_actor(session_id).await?;
        match handle.subscribe(resume_cursor).await {
            Ok(sub) => Ok(sub),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(session_id).await?;
                recovered
                    .subscribe(resume_cursor)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    /// 显式卸载指定空闲会话（从内存监督表移除，停机或测试构造干净冷会话恢复场景）。
    pub async fn unload_session(&self, session_id: &str) {
        let removed = {
            let mut guard = self.actors.lock().await;
            guard.remove(session_id)
        };
        if let Some(handle) = removed {
            let old_inst = handle.actor_instance_id;
            if handle.native_lifecycle == HarnessNativeLifecycle::SharedServer
                && let Ok(mut lru) = self.shared_server_lru.lock()
            {
                lru.remove(&handle.harness_id, session_id);
            }
            handle.shutdown().await;
            if let Ok(mut summaries) = self.live_summaries.lock()
                && summaries
                    .get(session_id)
                    .is_some_and(|(inst, _)| *inst == old_inst)
            {
                summaries.remove(session_id);
            }
        }
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
    }

    /// 收敛全部活跃 `SessionActor` 并等待底层受管进程组全部回收完成。
    pub async fn shutdown_all(&self) {
        self.shutdown_token.cancel();
        let handles: Vec<SessionActorHandle> = {
            let mut guard = self.actors.lock().await;
            guard.drain().map(|(_, h)| h).collect()
        };
        if let Ok(mut lru) = self.shared_server_lru.lock() {
            lru.clear();
        }
        for handle in handles {
            handle.shutdown().await;
        }
        if let Ok(mut summaries) = self.live_summaries.lock() {
            summaries.clear();
        }
        if let Ok(mut configs) = self.session_configs.lock() {
            configs.clear();
        }
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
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
        if self.is_deleting_session(&params.session_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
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
        match handle.update_config(params.clone()).await {
            Ok(()) => Ok(()),
            Err(ActorCallError::Command(cat)) => Err(cat),
            Err(ActorCallError::ActorClosed) => {
                let recovered = self.get_or_recover_actor(&params.session_id).await?;
                recovered
                    .update_config(params)
                    .await
                    .map_err(ActorCallError::into_contract_error)
            }
        }
    }

    async fn get_or_recover_actor(
        &self,
        session_id: &str,
    ) -> Result<SessionActorHandle, ContractErrorCategory> {
        if session_id.trim().is_empty() || self.is_deleting_session(session_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let stale_handle = {
            let mut guard = self.actors.lock().await;
            if let Some(handle) = guard.get(session_id) {
                if !handle.tx.is_closed() {
                    if handle.native_lifecycle == HarnessNativeLifecycle::SharedServer
                        && let Ok(mut lru) = self.shared_server_lru.lock()
                    {
                        lru.touch(&handle.harness_id, session_id);
                    }
                    return Ok(handle.clone());
                }
                guard.remove(session_id)
            } else {
                None
            }
        };
        if let Some(dead) = stale_handle {
            dead.wait_exit().await;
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
        if self.is_cleaning_workspace(&workspace_path)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        self.ensure_actor_for_record(record, workspace_path).await
    }

    async fn load_recovery_for_record(
        &self,
        session_id: &str,
    ) -> Result<(SessionEventSequencer, TimelineGeneration, u32), ContractErrorCategory> {
        let recovery_src = Arc::clone(&self.snapshot_recovery);
        let sid_for_recovery = session_id.to_owned();
        let recovery_state =
            tokio::task::spawn_blocking(move || recovery_src.recovery_state(&sid_for_recovery))
                .await
                .unwrap_or_else(|_| SnapshotRecoveryState::unavailable());

        let recovered = SessionEventSequencer::recover(recovery_state, &self.allocator)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let initial_gen = recovered.sequencer.generation();
        let resumed_next_turn = if recovered.resumed {
            recovery_state
                .watermark
                .map_or(0, |wm| wm.next_turn_index())
        } else {
            0
        };
        Ok((recovered.sequencer, initial_gen, resumed_next_turn))
    }

    #[allow(clippy::too_many_lines)]
    async fn ensure_actor_for_record(
        &self,
        record: SessionRecord,
        workspace_path: String,
    ) -> Result<SessionActorHandle, ContractErrorCategory> {
        self.ensure_idle_coordinator_started();
        let mut guard = loop {
            let mut g = self.actors.lock().await;
            if self.is_deleting_session(&record.session_id)? {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            if let Some(existing) = g.get(&record.session_id) {
                if !existing.tx.is_closed() {
                    if existing.native_lifecycle == HarnessNativeLifecycle::SharedServer
                        && let Ok(mut lru) = self.shared_server_lru.lock()
                    {
                        lru.touch(&existing.harness_id, &record.session_id);
                    }
                    return Ok(existing.clone());
                }
                let stale = g.remove(&record.session_id);
                drop(g);
                if let Some(dead) = stale {
                    dead.wait_exit().await;
                }
                continue;
            }
            break g;
        };

        let (sequencer, initial_gen, resumed_next_turn) =
            self.load_recovery_for_record(&record.session_id).await?;
        let capabilities = self.harness_port.capabilities(&record.harness_id).await;
        let native_lifecycle = self.harness_port.native_lifecycle(&record.harness_id).await;
        let snapshot_read: Arc<dyn SnapshotReadSource> = self.snapshot_read.read().map_or_else(
            |_| Arc::new(NoopSnapshotReadSource) as Arc<dyn SnapshotReadSource>,
            |g| Arc::clone(&*g),
        );
        let sid_anchors = record.session_id.clone();
        let loaded_anchors = tokio::time::timeout(
            STORE_BRIDGE_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                snapshot_read.list_turn_anchors(&sid_anchors, initial_gen)
            }),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(Result::ok)
        .unwrap_or_default();
        let turn_anchors: BTreeMap<u32, String> = loaded_anchors.into_iter().collect();

        if self.is_deleting_session(&record.session_id)?
            || self.is_cleaning_workspace(&workspace_path)?
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let saved_cfg = self
            .session_configs
            .lock()
            .ok()
            .and_then(|g| g.get(&record.session_id).cloned());
        let (
            capabilities,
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

        let actor_instance_id = self.next_actor_instance_id.fetch_add(1, Ordering::Relaxed);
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
            shared_server_lru: Arc::clone(&self.shared_server_lru),
            watch_tx: Arc::clone(&self.watch_tx),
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
        let handle = SessionActorHandle {
            actor_instance_id,
            harness_id: record.harness_id.clone(),
            native_lifecycle,
            canonical_workspace_path: workspace_path,
            tx,
            exit_done,
            join: Arc::new(Mutex::new(Some(join))),
        };
        let session_id = record.session_id;
        guard.insert(session_id.clone(), handle.clone());
        if native_lifecycle == HarnessNativeLifecycle::SharedServer
            && let Ok(mut lru) = self.shared_server_lru.lock()
        {
            lru.touch(&record.harness_id, &session_id);
        }
        drop(guard);
        if native_lifecycle == HarnessNativeLifecycle::SharedServer {
            self.evict_shared_server_lru_if_needed(&record.harness_id, &session_id)
                .await;
        }
        self.watch_tx.send_modify(|rev| *rev = rev.wrapping_add(1));
        Ok(handle)
    }

    async fn evict_shared_server_lru_if_needed(&self, harness_id: &str, keep_session_id: &str) {
        let capacity = self.shared_server_hot_lru_capacity.max(1);
        let candidates = {
            let Ok(lru) = self.shared_server_lru.lock() else {
                return;
            };
            if lru.len_for(harness_id) <= capacity {
                return;
            }
            lru.candidates_oldest_first(harness_id, keep_session_id)
        };

        for candidate_sid in candidates {
            let over_capacity = self
                .shared_server_lru
                .lock()
                .is_ok_and(|lru| lru.len_for(harness_id) > capacity);
            if !over_capacity {
                break;
            }
            let target = {
                let guard = self.actors.lock().await;
                guard
                    .get(&candidate_sid)
                    .filter(|h| {
                        h.harness_id == harness_id
                            && h.native_lifecycle == HarnessNativeLifecycle::SharedServer
                    })
                    .cloned()
            };
            let Some(handle) = target else {
                if let Ok(mut lru) = self.shared_server_lru.lock() {
                    lru.remove(harness_id, &candidate_sid);
                }
                continue;
            };
            let expected_inst = handle.actor_instance_id;
            if handle.try_lru_evict().await == Some(true) {
                let removed = {
                    let mut guard = self.actors.lock().await;
                    if guard
                        .get(&candidate_sid)
                        .is_some_and(|h| h.actor_instance_id == expected_inst)
                    {
                        guard.remove(&candidate_sid)
                    } else {
                        None
                    }
                };
                if let Some(old_handle) = removed {
                    if let Ok(mut lru) = self.shared_server_lru.lock() {
                        lru.remove(harness_id, &candidate_sid);
                    }
                    old_handle.wait_exit().await;
                    if let Ok(mut summaries) = self.live_summaries.lock()
                        && summaries
                            .get(&candidate_sid)
                            .is_some_and(|(inst, _)| *inst == expected_inst)
                    {
                        summaries.remove(&candidate_sid);
                    }
                }
            }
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
