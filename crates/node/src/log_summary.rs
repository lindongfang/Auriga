//! 嵌入节点仅消费日志级别摘要，订阅器归宿主入口管理。
use auriga_protocol::HostLogLevel;

/// 严格脱敏的宿主生效日志级别摘要（严禁保存或透传原始 `RUST_LOG` 字符串或模块目标名）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveLogLevelSummary {
    /// 宿主当前生效的最大日志级别（严格闭合枚举）。
    pub effective_log_level: HostLogLevel,
    /// 当前生效日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace`）。
    pub log_level_elevated: bool,
}

impl Default for EffectiveLogLevelSummary {
    fn default() -> Self {
        Self::from_level(HostLogLevel::Info)
    }
}

impl EffectiveLogLevelSummary {
    /// 根据闭合日志级别枚举构造脱敏摘要。
    #[must_use]
    pub const fn from_level(level: HostLogLevel) -> Self {
        Self {
            effective_log_level: level,
            log_level_elevated: level.is_elevated(),
        }
    }
}
