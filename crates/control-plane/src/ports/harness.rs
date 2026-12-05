//! 下行 ACP Harness 运行时端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅依赖本模块定义的窄端口与生命周期事件，不依赖 `auriga-harness-driver` 具体实现（见 ADR-0013）：
//! - 生产环境由顶层 `auriga-host` 将 `auriga-harness-driver` 适配注入；
//! - 控制面单元与并发测试注入确定性的假 Harness，可复现验证时序不变量。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, FileDiffChangeKind, HarnessCapabilities,
    HarnessConfigUpdateParams, HarnessRuntimeConfigItem, ReviewTargetWire, TimelineItemKind,
    TurnUsagePayload,
};
use tokio::sync::{mpsc, oneshot};

/// 对象安全的装箱异步返回类型（避免额外引入第三方宏依赖）。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 受管 Harness 实例连接健康状态摘要。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarnessConnectionHealth {
    /// ACP 握手已完成，可承载会话请求。
    Ready,
    /// 连接已断开或受管子进程组已退出。
    Disconnected,
}

/// 启动或恢复单会话下行 Harness 实例的规格参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessLaunchSpec {
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 规范化后的工作区物理路径。
    pub workspace_path: String,
    /// 可选关联的控制面根会话标识（由 `SessionActor` 填入用于附件归属强校验；外部只读操作填 `None`）。
    pub root_session_id: Option<String>,
}

/// 领域中性的下行权限审批候选项（完整保留 ACP 原始 `optionId` 词法与原始 JSON）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessPermissionOption {
    /// 规范选项标识（供界面展示与匹配；字符串取解引用原串，非字符串取原始 JSON 字面量）。
    pub option_id: String,
    /// ACP 原始 `optionId` 字段的精确 JSON 字面量文本。
    pub option_id_raw_json: String,
    /// 可选展示标签。
    pub label: Option<String>,
    /// 可选选项类型提示。
    pub kind: Option<String>,
    /// 完整原始 `PermissionOption` JSON 文本。
    pub raw_json: String,
}

/// 控制面向下行 Harness 回送的权限审批最终裁决。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HarnessPermissionDecision {
    /// 选中特定候选项，原样回传精确 `option_id_raw_json`。
    Selected {
        /// 原始 `optionId` JSON 字面量文本。
        option_id_raw_json: String,
    },
    /// 会话取消、断开或停机导致的失败关闭取消裁决。
    Cancelled,
}

/// 下行 Harness 发起的反向权限审批请求（附带一次性回复通道）。
#[derive(Debug)]
pub struct HarnessPermissionRequest {
    /// 宿主生成的唯一权限审批标识。
    pub approval_id: String,
    /// 可选来源子 Agent 会话标识（根主会话请求为 `None`）。
    pub subagent_session_id: Option<String>,
    /// 关联工具调用标识。
    pub tool_call_id: String,
    /// 脱敏工具名称或操作摘要（不含未脱敏参数正文）。
    pub tool_name: String,
    /// 原始候选权限选项列表。
    pub options: Vec<HarnessPermissionOption>,
    /// 一次性审批结果回传通道。
    pub responder: oneshot::Sender<HarnessPermissionDecision>,
    /// 驱动将本地裁决提交到下行响应队列时回传 `true`。
    pub response_committed: oneshot::Receiver<bool>,
}

/// 下行 Harness 推送的未裁剪单文件 Diff 条目（由控制面统一执行字节预算裁剪与 `df-` 旁路落盘）。
#[derive(Clone, Eq, PartialEq)]
pub struct HarnessFileDiffItem {
    /// 文件相对路径。
    pub path: String,
    /// 文件变更类别。
    pub kind: FileDiffChangeKind,
    /// 若为重命名/搬移时的目标路径。
    pub move_path: Option<String>,
    /// 完整原始 Diff 文本。
    pub diff: String,
}

impl std::fmt::Debug for HarnessFileDiffItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessFileDiffItem")
            .field("path", &"[REDACTED]")
            .field("kind", &self.kind)
            .field("move_path", &self.move_path.as_ref().map(|_| "[REDACTED]"))
            .field("diff_bytes", &self.diff.len())
            .finish()
    }
}

/// 下行 Harness 向控制面 `SessionActor` 回传的领域中性会话事件。
#[derive(Debug)]
pub enum HarnessStreamEvent {
    /// 原生回合已启动，通知控制面记录 `(turn_index, native_turn_id)` 精确边界锚点。
    TurnStarted {
        /// 下行引擎分配的原生回合 ID。
        native_turn_id: String,
    },
    /// 结构化时间线条目增量（按稳定条目键原位合并或新增）。
    Delta {
        /// 当前代际内用于原位更新定位的稳定条目键。
        item_key: String,
        /// 可选归属子 Agent 会话标识（根主会话增量填 `None`）。
        subagent_session_id: Option<String>,
        /// 原子条目类型。
        kind: TimelineItemKind,
        /// 是否已完成本条目输出。
        is_complete: bool,
        /// 积压窗口内的合并模式（`Append` / `Replace`）。
        merge_mode: DeltaMergeMode,
        /// 可选文本增量片段。
        text_delta: Option<String>,
    },
    /// 可信子 Agent 委派通知或状态更新（仅在携带明确非空 `subagent_session_id` 时产生）。
    SubagentDelegated {
        /// 委派事件唯一标识（同一子会话可被多次独立委派）。
        delegation_id: String,
        /// 派生子 Agent 的逻辑会话标识。
        subagent_session_id: String,
        /// 直接父节点标识（根或上层子会话；由控制面进一步归一化）。
        parent_session_id: String,
        /// 可选父工具调用标识。
        parent_tool_call_id: Option<String>,
        /// 脱敏展示标题或任务摘要。
        title: String,
        /// 子 Agent 当前运行状态。
        status: auriga_contract::SubagentStatus,
    },
    /// 指定子 Agent 单轮执行结束（仅 fail-close 该子会话下的待决审批，不影响其他树节点）。
    SubagentTurnFinished {
        /// 目标子 Agent 会话标识。
        subagent_session_id: String,
        /// 结束原因描述。
        stop_reason: String,
    },
    /// 下行 Harness 发起的反向权限审批请求。
    PermissionRequested(HarnessPermissionRequest),
    /// 下行 Harness 撤销了一笔仍待决的反向权限请求。
    PermissionCancelled {
        /// 宿主生成的审批标识。
        approval_id: String,
    },
    /// 结构化文件变更补丁更新（原始条目由控制面统一裁剪预览与 `df-` 只读旁路）。
    FileDiff {
        /// 当前代际内稳定条目键（如 `"t1:turn-diff"` 或 `"t1:diff:item-9"`）。
        item_key: String,
        /// 原生条目 ID（回合聚合固定为 `"turn-diff"`）。
        item_id: String,
        /// 本次推送的原始单文件变更明细。
        files: Vec<HarnessFileDiffItem>,
        /// 该结构化 Diff 是否已定稿完整。
        is_complete: bool,
    },
    /// Token 与 Prompt Cache 遥测用量更新。
    TurnUsage {
        /// 结构化 Token 用量与上下文窗口快照。
        usage: TurnUsagePayload,
    },
    /// 当前轮次运行正常或取消结束。
    TurnFinished {
        /// 结束原因描述（如 `"end_turn"` / `"cancelled"`）。
        stop_reason: String,
    },
    /// 下行传输、协议或执行发生脱敏错误。
    Failed {
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含提示词正文、路径或秘文的公开错误描述。
        message: String,
    },
}

/// 单个已建立的下行受管会话句柄。
pub trait HarnessSessionHandle: Send + Sync {
    /// 向当前下行会话投递用户输入提示词及已转正附件 `Blob` 标识列表并启动一轮执行。
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 带可选推理强度 `effort` 投递用户输入提示词（不支持 `effort` 的句柄在收到 `Some(_)` 时必须显式返回 `CapabilityUnsupported` 而不静默丢弃）。
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if effort.is_some() {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.prompt(text, attachment_blob_ids)
    }

    /// 向当前正在运行的活跃原生回合注入实时插话纠偏（`turn/steer`），返回被接受的原生回合 ID。
    fn steer<'a>(
        &'a self,
        _text: &'a str,
        _attachment_blob_ids: &'a [String],
        _expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 在活跃连接上执行会话历史回退（`thread/revert`，绝不修改本地工作区文件）。
    fn revert_thread<'a>(
        &'a self,
        _before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 在活跃连接上启动原生内联代码审查回合（`review/start`）。
    fn start_review(
        &self,
        _target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 请求取消当前下行会话正在进行的执行。
    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 确定性关闭底层连接并回收受管进程组。
    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;
}

/// 打开或恢复下行会话后返回给 `SessionActor` 的资源集合。
pub struct OpenedHarnessSession {
    /// 下行 Harness 分配或确认的原生会话标识。
    pub native_session_id: Option<String>,
    /// 受管会话控制句柄。
    pub handle: Arc<dyn HarnessSessionHandle>,
    /// 下行流式更新事件接收端。
    pub events: mpsc::Receiver<HarnessStreamEvent>,
}

/// 领域中性的外部原生会话摘要条目（来自标准 ACP `session/list`）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionEntry {
    /// 原生会话标识。
    pub native_session_id: String,
    /// 工作区物理路径。
    pub workspace_path: String,
    /// 可选原生标题。
    pub title: Option<String>,
    /// 可选更新时间字符串。
    pub updated_at: Option<String>,
}

/// 领域中性的外部原生会话分页结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionPage {
    /// 会话摘要列表。
    pub sessions: Vec<ExternalSessionEntry>,
    /// 下一页游标。
    pub next_cursor: Option<String>,
}

/// 领域中性的外部原生会话只读预览条目（来自 `session/load`）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalPreviewEntry {
    /// 条目原子类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本。
    pub text: String,
    /// 是否已完成。
    pub is_complete: bool,
    /// 可选子会话标识。
    pub subagent_session_id: Option<String>,
}

/// 控制面向下行 ACP 驱动发起调度的依赖反转端口。
pub trait HarnessPort: Send + Sync {
    /// 查询指定 Harness 连接实例当前的运行健康状态。
    ///
    /// # Errors
    ///
    /// 连接标识不存在或底层驱动不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory>;

    /// 在目标工作区拉起并新建一个下行 ACP 会话。
    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 在目标工作区拉起并按既有 `native_session_id` 恢复一个下行 ACP 会话。
    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 通过短生命周期只读连接枚举指定工作区下的外部原生会话（不落库，返回后立即回收进程）。
    fn list_external_sessions(
        &self,
        _spec: HarnessLaunchSpec,
        _cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 通过短生命周期只读连接加载并预览指定外部原生会话内容（不落库，返回后立即回收进程）。
    fn preview_external_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<Vec<ExternalPreviewEntry>, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 尽力请求下行 Harness 删除指定原生会话（`-32601` 时返回 `CapabilityUnsupported`）。
    fn delete_native_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 同步快速查询指定 `harness_id` 是否处于风控熔断开启态（开启时返回对应公开错误分类）。
    fn circuit_open_error(&self, _harness_id: &str) -> Option<ContractErrorCategory> {
        None
    }

    /// 列出本机节点内置 Harness 配置与风控熔断状态。
    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 更新指定 Harness 本地配置（启用开关、自定义原生路径、并发上限）。
    fn update_harness_config(
        &self,
        _params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 手动重置指定 Harness 风控熔断器至闭合态。
    fn reset_harness_circuit(
        &self,
        _harness_id: String,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 异步查询指定 Harness 协议轨道与原生高阶能力声明清单。
    fn capabilities(&self, _harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        Box::pin(async { HarnessCapabilities::default() })
    }

    /// 通过短连接请求从指定原生线程派生独立新原生线程（返回新 `native_session_id`）。
    fn fork_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _source_native_session_id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    /// 通过短连接在冷会话状态下执行 `thread/revert`（绝不修改本地工作区文件）。
    fn revert_thread(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }
}
