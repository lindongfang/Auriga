//! L1 无会话拓扑感知的受管进程与纯字节帧 JSONL 传输底座。

#[cfg(feature = "test-support")]
pub mod audit;
pub mod event_stream;
pub mod framing;
pub mod router;
pub mod rpc;
pub mod runtime;
pub mod spawner;
