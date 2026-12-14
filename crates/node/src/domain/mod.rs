//! 控制面核心业务领域层（只允许依赖同层与 [`crate::ports`]，禁止反向依赖 [`crate::ingress`]）。

pub mod attention;
pub mod elicitation;
pub mod extensions;
pub mod hpke_digest;
pub mod ops;
pub mod session_config;
pub mod session_hub;
pub mod trust;
