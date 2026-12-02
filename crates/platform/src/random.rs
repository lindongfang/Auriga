//! 基于操作系统密码学安全随机源的宿主启动标识生成器。

use crate::error::PlatformError;

/// 从操作系统安全随机源生成非零 64 位宿主启动标识（`host_boot_id`）。
///
/// 当极小概率抽样返回全零时自动重试，确保结果恒不为零。
///
/// # Errors
///
/// 操作系统安全随机源不可用时返回 [`PlatformError::Io`]。
pub fn generate_host_boot_id() -> Result<u64, PlatformError> {
    generate_host_boot_id_with(|| {
        getrandom::u64().map_err(|err| {
            PlatformError::io(
                "读取操作系统随机源",
                std::io::Error::other(format!("getrandom error: {err}")),
            )
        })
    })
}

/// 可注入随机采样源的内部实现（用于验证全零重试逻辑）。
pub(crate) fn generate_host_boot_id_with<F>(mut next_u64: F) -> Result<u64, PlatformError>
where
    F: FnMut() -> Result<u64, PlatformError>,
{
    loop {
        let candidate = next_u64()?;
        if candidate != 0 {
            return Ok(candidate);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn generates_non_zero_unique_boot_ids() {
        let mut seen = HashSet::with_capacity(1024);
        for _ in 0..1024 {
            let Ok(id) = generate_host_boot_id() else {
                unreachable!("操作系统随机源应当可用");
            };
            assert_ne!(id, 0);
            assert!(seen.insert(id), "连续 1024 次生成的启动标识不应冲突");
        }
    }

    #[test]
    fn retries_when_random_source_returns_zero() {
        let mut seq = [0_u64, 0_u64, 0x1234_5678_9abc_def0_u64].into_iter();
        let res = generate_host_boot_id_with(|| {
            Ok(seq
                .next()
                .unwrap_or_else(|| unreachable!("测试序列应当提供有效非零值")))
        });
        assert!(matches!(res, Ok(0x1234_5678_9abc_def0)));
    }
}
