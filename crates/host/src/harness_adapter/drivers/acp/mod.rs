//! 宿主下行标准 ACP 驱动适配器（实现控制面 `ports::harness::HarnessPort`）。
//!
//! 按职责拆分为后端入口、会话泵、协议方言与附件编码、历史预览及反向审批五个子模块。

pub(crate) mod approvals;
pub(crate) mod backend;
pub(crate) mod dialect;
pub(crate) mod preview;
pub(crate) mod session;
pub use backend::AcpBackend;
