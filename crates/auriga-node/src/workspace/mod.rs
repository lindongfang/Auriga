//! 授权工作区白名单、路径防逃逸与 Git Worktree 边界骨架。
//!
//! 边界纪律：拒绝任意绝对路径、裸 `..` 穿越与非法 NTFS ADS；
//! 严禁依赖 HTTP/Axum 类型。

use auriga_platform::fs_guard::{PathGuardError, validate_relative_subpath};

/// 校验工作区内相对路径请求，复用 `auriga-platform::fs_guard` 单一路径守卫。
pub fn check_workspace_relative_path(relative_path: &str) -> Result<(), PathGuardError> {
    validate_relative_subpath(relative_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegates_workspace_subpath_validation_to_platform_guard() {
        assert_eq!(check_workspace_relative_path("crates/auriga-node"), Ok(()));
        assert_eq!(
            check_workspace_relative_path("..\\escape.txt"),
            Err(PathGuardError::ParentTraversal)
        );
    }
}
