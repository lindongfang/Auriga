//! 独立工作空间操作。调用方决定访问范围和清理时机。

pub mod files;
pub mod worktree;
pub use auriga_platform::process::ManagedProcessRegistry;

mod git;
pub use git::{GitCommandKind, GitHost, GitOperation};
