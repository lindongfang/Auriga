//! L1 无会话拓扑感知的受管进程与纯字节帧 JSONL 传输底座。

pub mod event_stream;
pub mod framing;
#[cfg(feature = "test-support")]
pub mod observer;
mod process_adapter;
pub mod router;
pub mod rpc;
pub mod runtime;
