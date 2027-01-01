#![forbid(unsafe_code)]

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
