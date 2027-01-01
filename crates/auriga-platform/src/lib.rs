//! Auriga 操作系统原语隔离层。
//!
//! 本 crate 是仓库内唯一允许包含 OS FFI 与 `unsafe` 代码的模块。
//! 首版聚焦 Windows，不提前编写空的 Linux/macOS 桩代码，也不依赖任何业务领域模型。

#[cfg(not(windows))]
compile_error!("auriga-platform 首版仅支持 Windows 平台。");

/// 当前编译目标平台标识。
pub const TARGET_PLATFORM: &str = "windows";

/// 路径安全初筛守卫模块。
///
/// 阶段 1 实现期将在此处集成 `cap-std` 目录句柄、`soft-canonicalize` 与 `dunce::simplified()`。
pub mod fs_guard {
    use std::path::{Component, Path};

    /// 工作区子路径校验错误。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PathGuardError {
        /// 路径为空。
        EmptyPath,
        /// 禁止客户端传入绝对路径或带盘符前缀路径。
        AbsoluteOrPrefixPath,
        /// 禁止包含 `..` 父目录穿越段。
        ParentTraversal,
        /// 禁止包含 `:` 字符（防御 Windows NTFS Alternate Data Streams）。
        IllegalColonStream,
        /// 禁止包含 NUL 字节。
        NulByte,
    }

    /// 校验客户端传入的工作区相对子路径，在边界处阻断 `..` 穿越、绝对路径与非法 NTFS ADS。
    pub fn validate_relative_subpath(raw: &str) -> Result<(), PathGuardError> {
        if raw.is_empty() {
            return Err(PathGuardError::EmptyPath);
        }
        if raw.contains('\0') {
            return Err(PathGuardError::NulByte);
        }
        if raw.contains(':') {
            return Err(PathGuardError::IllegalColonStream);
        }
        if raw.starts_with('/') || raw.starts_with('\\') {
            return Err(PathGuardError::AbsoluteOrPrefixPath);
        }

        let path = Path::new(raw);
        for component in path.components() {
            match component {
                Component::Prefix(_) | Component::RootDir => {
                    return Err(PathGuardError::AbsoluteOrPrefixPath);
                }
                Component::ParentDir => {
                    return Err(PathGuardError::ParentTraversal);
                }
                Component::CurDir | Component::Normal(_) => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::fs_guard::{PathGuardError, validate_relative_subpath};

    #[test]
    fn allows_normal_relative_workspace_subpaths() {
        assert_eq!(validate_relative_subpath("src/main.rs"), Ok(()));
        assert_eq!(validate_relative_subpath("docs\\README.md"), Ok(()));
        assert_eq!(validate_relative_subpath("./nested/file.txt"), Ok(()));
    }

    #[test]
    fn blocks_traversal_absolute_and_ntfs_ads_paths() {
        assert_eq!(
            validate_relative_subpath(""),
            Err(PathGuardError::EmptyPath)
        );
        assert_eq!(
            validate_relative_subpath("../secret.txt"),
            Err(PathGuardError::ParentTraversal)
        );
        assert_eq!(
            validate_relative_subpath("a/../../outside.txt"),
            Err(PathGuardError::ParentTraversal)
        );
        assert_eq!(
            validate_relative_subpath("notes.txt:hidden"),
            Err(PathGuardError::IllegalColonStream)
        );
        assert_eq!(
            validate_relative_subpath("C:\\Windows\\System32"),
            Err(PathGuardError::IllegalColonStream)
        );
        assert_eq!(
            validate_relative_subpath("\\\\server\\share\\file"),
            Err(PathGuardError::AbsoluteOrPrefixPath)
        );
        assert_eq!(
            validate_relative_subpath("/etc/passwd"),
            Err(PathGuardError::AbsoluteOrPrefixPath)
        );
    }
}
