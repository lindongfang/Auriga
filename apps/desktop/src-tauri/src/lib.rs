#![forbid(unsafe_code)]

//! Auriga Tauri 2 桌面壳后端骨架。
//!
//! 阶段 1 切片接入 Tauri 2 运行时后，桌面专属能力（sidecar、托盘等）将隔离在桌面条件编译边界内，
//! 仅依赖 `auriga-protocol` 与 `auriga-platform`，严禁直接访问节点数据库。

/// 桌面端运行时标识摘要。
pub fn desktop_shell_identity() -> String {
    format!(
        "auriga-desktop {} (protocol {}, platform {})",
        env!("CARGO_PKG_VERSION"),
        auriga_protocol::PROTOCOL_VERSION,
        auriga_platform::TARGET_PLATFORM
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_protocol_and_platform_contract() {
        let id = desktop_shell_identity();
        assert!(id.contains("auriga-desktop 0.1.0"));
        assert!(id.contains("protocol v1"));
        assert!(id.contains("platform windows"));
    }
}
