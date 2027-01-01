//! 纵向业务域模块。
//!
//! 边界纪律：
//! - 严禁依赖 `crate::gateway`、`crate::bootstrap` 或 HTTP 框架；
//! - 阶段 1 仅保留 `direct` 真实业务域，严禁提前创建阶段 2（`collaboration`）与阶段 3（`workflow`）空壳。

pub mod direct;
