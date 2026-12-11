//! Codex 原生插件静态描述符定义。

use crate::harness_adapter::descriptor::{HarnessDescriptor, NativeLifecycle};
use crate::harness_adapter::spi::DriverTrack;

/// 内置 Codex 描述符：原生 `codex app-server --stdio` 插件轨道与工作区共享服务生命周期。
#[derive(Clone, Copy, Debug, Default)]
pub struct CodexDescriptor;

impl HarnessDescriptor for CodexDescriptor {
    // trait 签名为兼容动态描述符返回 &str，此处保持生命周期签名一致。
    #[allow(clippy::unnecessary_literal_bound)]
    fn harness_id(&self) -> &str {
        "codex"
    }

    #[allow(clippy::unnecessary_literal_bound)]
    fn display_name(&self) -> &str {
        "Codex"
    }

    fn driver_track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        NativeLifecycle::SharedServer
    }

    fn default_args(&self) -> Vec<std::ffi::OsString> {
        vec![
            std::ffi::OsString::from("app-server"),
            std::ffi::OsString::from("--stdio"),
        ]
    }

    fn cmd_env_var(&self) -> String {
        "AURIGA_CODEX_APP_SERVER_CMD".to_owned()
    }

    fn args_env_var(&self) -> String {
        "AURIGA_CODEX_APP_SERVER_ARGS".to_owned()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        false
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        Some(("CODEX_HOME", ".codex"))
    }
}
