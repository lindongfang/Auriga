//! 多协议下行驱动与受管进程树运行时边界（L1 传输底座 + L2 协议方言引擎）。
//!
//! 本模块仅依赖 `auriga-platform` 与异步 JSONL 传输原语，不耦合上行客户端契约
//! （`auriga-protocol`）或控制面数据库：负责以常驻监督线程无 Shell 拉起受管子进程组、
//! 提供严格 `\n` 有界 `4 MiB` 单行硬上限读取防 OOM 与方言级空行策略、泛化请求关联与分级超时、
//! 读线程同步完成钩子、标准 ACP v1/v2 协商与双向审批透传，以及确定性回收整棵进程树。

pub mod elicitation;
pub mod engines;
pub mod error;
pub mod transport;

#[cfg(test)]
mod redact;

pub use elicitation::{
    DriverElicitationAnswer, DriverElicitationDecision, DriverElicitationOption,
    DriverElicitationQuestion, InvalidElicitationParams, UnknownReverseRequestNotice,
    UnknownReverseRequestObserver, sanitize_reverse_method_name,
};
pub use engines::acp::connection::{
    AcpConnection, AcpElicitationCallback, AcpElicitationRouter, AcpLaunchConfig,
    PermissionCallback, PermissionRouter, SessionEstablishedObserver, UpdateObserver, connect_acp,
};
pub use engines::acp::elicitation::{
    AcpElicitationParams, AcpElicitationParseOutcome, AcpElicitationPayload, AcpElicitationRequest,
    AcpExplicitOptionWire, AcpExplicitQuestionWire, BlockedUrlAuthNotice, BlockedUrlAuthObserver,
    build_acp_elicitation_response_value, parse_acp_elicitation_params,
};
pub use engines::acp::protocol::{
    AcpDiscoveredSessionConfig, AcpListedSession, AcpNegotiatedInfo, AcpPermissionDecision,
    AcpPermissionParams, AcpPermissionRequest, AcpPromptCapabilities, AcpPromptResponse,
    AcpProtocolGeneration, AcpSessionModeOption, AcpUpdateEvent, AgentInfo, ClientInfo,
    InitializeParams, InitializeResult, JsonRpcId, MAX_ACP_LINE_BYTES, PermissionDecisionOutcome,
    PromptAccepted, PromptOutcome, SessionCancelParams, SessionDeleteParams, SessionDeleteResult,
    SessionListParams, SessionListResult, SessionLoadParams, SessionNewParams, SessionPromptParams,
    SessionResumeParams, SessionResumed, SessionSetModeParams, SessionSetModeResult,
    SessionSetModelParams, SessionSetModelResult, StandardAcpCodec, clone_extra_map,
};
pub use engines::acp::{connection, protocol};
pub use engines::codex_app_server::{
    ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE, CodexUserInputOptionWire, CodexUserInputParamsWire,
    CodexUserInputQuestionWire, CodexUserInputRequest, build_codex_user_input_response_value,
    is_codex_active_turn_not_steerable, parse_codex_user_input_params,
};
pub use engines::codex_app_server::{
    CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME, CodexAppServerCodec, CodexAppServerConnection,
    CodexAppServerLaunchConfig, CodexApprovalCallback, CodexApprovalDecision, CodexApprovalKind,
    CodexApprovalMeta, CodexApprovalRequest, CodexApprovalRouter, CodexClientInfo,
    CodexFilePatchChange, CodexFileUpdateChange, CodexInitializeCapabilities,
    CodexInitializeParams, CodexInitializeResult, CodexModelEntry, CodexMultiplexClient,
    CodexMultiplexConfig, CodexNotificationObserver, CodexPatchChangeKind,
    CodexReasoningEffortOption, CodexReceivedNotification, CodexReviewTarget,
    CodexRoutedNotification, CodexRoutedNotificationObserver, CodexRpcErrorObject,
    CodexSandboxPolicy, CodexServerNotification, CodexThread, CodexThreadEstablishedObserver,
    CodexThreadItem, CodexThreadRouteConfig, CodexThreadRouteHandle, CodexThreadTokenUsage,
    CodexTokenUsageBreakdown, CodexTurn, CodexTurnError, CodexTurnPlanStep,
    CodexTurnPlanStepStatus, CodexTurnStatus, CodexUserInputCallback, CodexUserInputRouter,
    CollabAgentState, CollabAgentStatus, CollabAgentTool, CollabAgentToolCallStatus,
    DEFAULT_MUX_EVENT_CHANNEL_CAPACITY, IncomingCodexMessage, MAX_CODEX_LINE_BYTES,
    MIN_MUX_EVENT_CHANNEL_CAPACITY, ModelListParams, ModelListResult, ReviewStartParams,
    ReviewStartResult, ThreadArchiveParams, ThreadDeleteParams, ThreadForkParams, ThreadForkResult,
    ThreadListParams, ThreadListResult, ThreadReadParams, ThreadReadResult, ThreadResumeParams,
    ThreadResumeResult, ThreadRevertParams, ThreadRevertResult, ThreadStartParams,
    ThreadStartResult, ThreadUnsubscribeParams, ThreadUnsubscribeResult, ThreadUnsubscribeStatus,
    TurnInterruptParams, TurnStartParams, TurnStartResult, TurnSteerParams, TurnSteerResult,
    connect_codex_app_server, connect_codex_app_server_with_unknown_frames,
    connect_codex_multiplex_client, sanitize_codex_rpc_error, sanitize_codex_rpc_error_with_data,
    sanitize_turn_error_message,
};
pub use error::{AcpDriverError, DriverError, DriverErrorHint};
pub use transport::event_stream::{
    DEFAULT_EVENT_CHANNEL_CAPACITY, DEFAULT_REVERSE_REQUEST_CHANNEL_CAPACITY, EventStreamConfig,
    EventStreamTransport, RawTaggedFrameClassifier, ReverseControlPermit, ReverseControlResponder,
    TaggedClassification, TaggedFrameClassifier, TaggedInboundFrame,
};
pub use transport::router::{
    CorrelationTable, OnCorrelationSync, OnResponseSync, PendingCorrelation,
    PendingPermissionGuard, PendingPermissionRegistry, PendingRpc, RpcCorrelationId, RpcRouter,
    RpcTimeout, StdinWriterQueue, WireDialect, WireEnvelopeCodec,
};
pub use transport::rpc::RpcTransport;
pub use transport::runtime::{
    DEFAULT_DROP_FORCE_TIMEOUT, DEFAULT_STDIN_QUEUE_CAPACITY, MAX_STDERR_TAIL_BYTES,
    STDERR_DRAIN_WAIT_MAX, StdioPipeConfig, StdioPipeContext, StdioPipeHandler, StdioPipeRuntime,
    TransportDiagnostics,
};

/// 受管子进程沙箱的隔离与回收约束配置。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessSandboxPolicy {
    /// 是否强制要求无 Shell 直接执行绝对路径可执行文件。
    pub direct_exec_without_shell: bool,
    /// 是否强制要求根进程挂起绑定作业对象并在关闭时确认整树活动进程归零。
    pub enforce_process_tree_reap: bool,
}

impl Default for ProcessSandboxPolicy {
    fn default() -> Self {
        Self {
            direct_exec_without_shell: true,
            enforce_process_tree_reap: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_highest_protocol_and_strict_sandbox_by_default() {
        assert_eq!(
            AcpProtocolGeneration::preferred_highest(),
            AcpProtocolGeneration::V2
        );
        let policy = ProcessSandboxPolicy::default();
        assert!(policy.direct_exec_without_shell);
        assert!(policy.enforce_process_tree_reap);
    }
}
