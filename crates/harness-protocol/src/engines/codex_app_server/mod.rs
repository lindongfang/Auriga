//! 原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）下行客户端引擎（L2）。
//!
//! 本模块复用 L1 `transport`（无 Shell 受管进程拉起、严格 `\n` 字节分帧与 `4 MiB` 分配前硬上限、
//! `HeaderlessJsonRpc` 方言路由与 `PendingPermissionRegistry`）并保持零依赖 `auriga-protocol`。

pub mod approval;
pub mod connection;
pub mod elicitation;
pub mod error;
pub mod input;
pub mod mux;
mod notification;
pub mod observation;
pub mod protocol;

pub use connection::{
    CodexAppServerConnection, CodexAppServerLaunchConfig, CodexApprovalCallback,
    CodexApprovalRouter, CodexNotificationObserver, CodexThreadEstablishedObserver,
    CodexUserInputCallback, CodexUserInputRouter, connect_codex_app_server,
    connect_codex_app_server_with_unknown_frames,
};
pub use elicitation::{
    CodexUserInputOptionWire, CodexUserInputParamsWire, CodexUserInputQuestionWire,
    CodexUserInputRequest, build_codex_user_input_response_value, parse_codex_user_input_params,
};
pub use error::{ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE, is_codex_active_turn_not_steerable};
pub use mux::{
    CodexMultiplexClient, CodexMultiplexConfig, CodexRoutedNotification,
    CodexRoutedNotificationObserver, CodexThreadRouteConfig, CodexThreadRouteHandle,
    DEFAULT_MUX_EVENT_CHANNEL_CAPACITY, MIN_MUX_EVENT_CHANNEL_CAPACITY,
    connect_codex_multiplex_client,
};
pub use notification::CodexReceivedNotification;
pub use protocol::{
    CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME, CodexAppServerCodec, CodexApprovalDecision,
    CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest, CodexClientInfo,
    CodexFilePatchChange, CodexFileUpdateChange, CodexInitializeCapabilities,
    CodexInitializeParams, CodexInitializeResult, CodexModelEntry, CodexPatchChangeKind,
    CodexReasoningEffortOption, CodexReviewTarget, CodexRpcErrorObject, CodexSandboxPolicy,
    CodexServerNotification, CodexThread, CodexThreadItem, CodexThreadTokenUsage,
    CodexTokenUsageBreakdown, CodexTurn, CodexTurnError, CodexTurnPlanStep,
    CodexTurnPlanStepStatus, CodexTurnStatus, CollabAgentState, CollabAgentStatus, CollabAgentTool,
    CollabAgentToolCallStatus, IncomingCodexMessage, MAX_CODEX_LINE_BYTES, ModelListParams,
    ModelListResult, ReviewStartParams, ReviewStartResult, ThreadArchiveParams, ThreadDeleteParams,
    ThreadForkParams, ThreadForkResult, ThreadListParams, ThreadListResult, ThreadReadParams,
    ThreadReadResult, ThreadResumeParams, ThreadResumeResult, ThreadRevertParams,
    ThreadRevertResult, ThreadStartParams, ThreadStartResult, ThreadUnsubscribeParams,
    ThreadUnsubscribeResult, ThreadUnsubscribeStatus, TurnInterruptParams, TurnStartParams,
    TurnStartResult, TurnSteerParams, TurnSteerResult, sanitize_codex_rpc_error,
    sanitize_codex_rpc_error_with_data, sanitize_turn_error_message,
};
