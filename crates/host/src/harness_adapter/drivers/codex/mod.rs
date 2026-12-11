//! 原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）节点级单进程共享守护下行驱动适配器（L3）。
//!
//! 按职责拆分为插件描述、本地 TOML/模型配置、共享守护进程、复用路由会话泵、
//! 附件临时副本桥接、审批透传与历史预览内部子模块。

pub(crate) mod approvals;
pub(crate) mod attachments;
pub(crate) mod config_toml;
pub(crate) mod daemon;
pub(crate) mod descriptor;
pub(crate) mod plugin;
pub(crate) mod preview;
pub(crate) mod session;

/// Codex 原生线程标识保留前缀（与插件自描述 `native_session_prefix()` 严格对齐）。
pub const CODEX_NATIVE_SESSION_PREFIX: &str = "codex-thread:";

pub use daemon::{
    CodexAppServerBackend, decode_codex_native_id, encode_codex_native_id,
    resolve_codex_native_command,
};
pub use descriptor::CodexDescriptor;
pub use plugin::CodexDriverPlugin;
