//! Codex App Server 方言专属错误常量与识别辅助函数。
//!
//! 保持通用 [`DriverError`] 与 `src/error.rs` 的协议中立性，仅在此归集
//! Codex 服务端专属错误（例如 `activeTurnNotSteerable`）。

use crate::error::DriverError;

/// 识别出的 Codex `activeTurnNotSteerable` 静态安全错误信息常量（零自由文本泄漏）。
pub const ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE: &str =
    "Codex App Server active turn is not steerable (activeTurnNotSteerable)";

/// 判断给定 [`DriverError`] 是否属于 Codex 服务端返回的“当前活跃回合不可插话”（`activeTurnNotSteerable`）业务拒绝错误。
#[must_use]
pub fn is_codex_active_turn_not_steerable(err: &DriverError) -> bool {
    matches!(
        err,
        DriverError::JsonRpcError { message, .. } if message == ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DriverErrorHint;

    #[test]
    fn identifies_codex_active_turn_not_steerable_error() {
        let steerable = DriverError::JsonRpcError {
            code: -32000,
            hint: DriverErrorHint::None,
            message: ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE.to_owned(),
        };
        assert!(is_codex_active_turn_not_steerable(&steerable));

        let other = DriverError::JsonRpcError {
            code: -32000,
            hint: DriverErrorHint::None,
            message: "other error".to_owned(),
        };
        assert!(!is_codex_active_turn_not_steerable(&other));
        assert!(!is_codex_active_turn_not_steerable(&DriverError::Timeout {
            operation: "turn/steer",
        }));
    }
}
