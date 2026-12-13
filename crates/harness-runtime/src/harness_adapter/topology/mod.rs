//! L3 下行驱动进程拓扑生命周期窄边界（与具体协议方言正交）。
//!
//! 严格保持单向内部依赖：本层不依赖任何 `drivers/*` 模块。

pub mod session_process;
pub mod shared_server;
