//! 可信只读扩展。默认构建只包含开发接口。
pub mod api;
#[cfg(feature = "runtime")]
pub mod runtime;
