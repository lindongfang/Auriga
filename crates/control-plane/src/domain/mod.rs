//! 控制面核心业务领域层（只允许依赖同层与 [`crate::ports`]，禁止反向依赖 [`crate::ingress`]）。

pub mod ops;
pub mod session_hub;
pub mod trust;
