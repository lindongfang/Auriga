//! 全节点唯一允许导入与静态注册内置官方插件 crate 的组合根文件。
//!
//! 边界纪律：除本文件外，节点内其他任何非测试模块严禁直接引用具体内置插件 crate
//! 或按内置驱动标识编写特权分支。

use auriga_harness::{PluginHost, RegistryError};

/// 将当前 Cargo features 启用的内置官方插件注册进统一 `PluginHost`。
pub fn register_builtin_plugins(host: &mut PluginHost) -> Result<(), RegistryError> {
    let _ = &mut *host;

    #[cfg(feature = "builtin-codex")]
    {
        host.register(Box::new(auriga_plugin_codex::CodexPlugin::new()))?;
    }

    #[cfg(feature = "builtin-pi")]
    {
        host.register(Box::new(auriga_plugin_pi::PiPlugin::new()))?;
    }

    Ok(())
}
