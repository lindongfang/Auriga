//! Auriga 跨端协议契约真源（Single Source of Truth）。
//!
//! 本模块仅承载纯数据结构、首帧 `Hello` 版本握手、顶层统一判别联合帧（`ClientFrame` / `ServerFrame`）、
//! 强类型宿主管控与单会话指令、受跨语言安全整数上限约束的会话统一事件编号、枚举前向兼容兜底
//! （安全枚举未知值一律失败关闭），以及纯同步 `256 KiB` 硬上限长度前缀帧编解码器，
//! 不包含任何异步运行时、数据库、网络传输或平台系统调用依赖。

pub mod codec;
pub mod sideband;

mod commands;
mod errors;
mod events;
mod extensions;
mod frames;
mod handshake;
mod harness;
mod history;
mod interaction;
mod responses;
mod subscriptions;
mod workspace;

pub use commands::*;
pub use errors::*;
pub use events::*;
pub use extensions::*;
pub use frames::*;
pub use handshake::*;
pub use harness::*;
pub use history::*;
pub use interaction::*;
pub use responses::*;
pub use subscriptions::*;
pub use workspace::*;

pub use codec::{FrameCodecError, encode_frame_bytes, read_frame, write_frame};

/// 产品编译期语义版本号。
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 客户端—宿主共享通信协议主版本号（首帧 `Hello` 握手强校验）。
pub const PROTOCOL_VERSION: u32 = 1;

/// 跨语言（Rust `u64` ↔ JSON / JavaScript `Number.MAX_SAFE_INTEGER`）安全整数上限（`2^53 - 1`）。
///
/// 时间线事件序号（`eventSeq` / `anchorSeq`）在定序源头统一受此上限约束，确保导出到 TypeScript 的 `number`
/// 在标准 `JSON.parse` 下零精度丢失（按每秒 10 万事件计算仍可连续运行逾 2850 年）。
pub const MAX_SAFE_TIMELINE_SEQ: u64 = (1_u64 << 53) - 1;

/// 控制通道单条协议帧的最大字节硬上限（`256 KiB`，大体积附件一律改走 `Blob` 旁路，见 ADR-0011）。
pub const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;

/// 桌面端大体积二进制与长文本旁路只读协议 Scheme。
pub const BLOB_URI_SCHEME: &str = "auriga-blob";

/// 外部原生客户端大体积二进制与长文本旁路只读路径前缀（设备 JWS 请求头鉴权，支持 HTTP `Range`）。
pub const BLOB_HTTP_PREFIX: &str = "/api/access/v1/blobs";

/// 首帧 `Hello.features` / `Welcome.acceptedFeatures` 可选能力标识：定长 256B RFC 9180 HPKE 加密提醒摘要流。
pub const FEATURE_ATTENTION_DIGEST_HPKE_V1: &str = "attention_digest_hpke_v1";

/// 首帧 `Hello.features` / `Welcome.acceptedFeatures` 可选能力标识：移动客户端自助推送目标绑定指令。
pub const FEATURE_PUSH_TARGET_BINDING_V1: &str = "push_target_binding_v1";

/// 工作区源码只读查询（`workspace_read_file`）允许的单个文件最大逻辑字节上限（`512 KiB`）。
pub const WORKSPACE_READ_FILE_MAX_BYTES: u64 = 512 * 1024;

/// 工作区源码只读查询（`workspace_read_file`）内联直返的总 UTF-8 字节阈值（`128 KiB`，超出但未超 `512 KiB` 时走只读 `Blob` 旁路）。
pub const WORKSPACE_READ_FILE_INLINE_MAX_BYTES: usize = 128 * 1024;

/// 返回产品当前版本号。
#[must_use]
pub const fn product_version() -> &'static str {
    PRODUCT_VERSION
}

#[cfg(test)]
mod json_schema;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ts_bindings;
