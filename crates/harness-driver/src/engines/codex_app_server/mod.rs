//! 原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）下行客户端引擎（L2）。
//!
//! 本模块复用 L1 `transport`（无 Shell 受管进程拉起、严格 `\n` 字节分帧与 `4 MiB` 分配前硬上限、
//! `HeaderlessJsonRpc` 方言路由与 `PendingPermissionRegistry`）并保持零依赖 `auriga-contract`。

pub mod connection;
pub mod protocol;

pub use connection::{
    CodexAppServerConnection, CodexAppServerLaunchConfig, CodexApprovalCallback,
    CodexApprovalRouter, CodexNotificationObserver, CodexThreadEstablishedObserver,
    connect_codex_app_server,
};
pub use protocol::{
    CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME, CodexAppServerCodec, CodexApprovalDecision,
    CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest, CodexClientInfo,
    CodexFileUpdateChange, CodexInitializeCapabilities, CodexInitializeParams,
    CodexInitializeResult, CodexServerNotification, CodexThread, CodexThreadItem, CodexTurn,
    CodexTurnError, CodexTurnStatus, CollabAgentState, CollabAgentStatus, CollabAgentTool,
    CollabAgentToolCallStatus, IncomingCodexMessage, MAX_CODEX_LINE_BYTES, ThreadArchiveParams,
    ThreadDeleteParams, ThreadListParams, ThreadListResult, ThreadReadParams, ThreadReadResult,
    ThreadResumeParams, ThreadResumeResult, ThreadStartParams, ThreadStartResult,
    TurnInterruptParams, TurnStartParams, TurnStartResult, sanitize_codex_rpc_error,
    sanitize_turn_error_message,
};
