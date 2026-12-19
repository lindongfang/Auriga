//! L3 下行驱动后端具体转换器集合。

pub mod acp;
pub mod codex;
#[cfg(test)]
mod reverse_receipt_tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use crate::model::DriverError;
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::fs::controlled::{Directory, Exclusive};

use crate::harness_adapter::descriptor::{
    HarnessDescriptor, NativeLifecycle, declarative_builtin_descriptors,
};
use crate::harness_adapter::drivers::codex::CodexDriverPlugin;
use crate::harness_adapter::registry::{DriverPluginRegistry, RegistrationError};
use crate::harness_adapter::spi::{DriverTrack, HarnessDriverPlugin};
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, PluginDescriptorProxy};
use crate::harness_guardrails::HarnessRuntimeStore;

async fn prepare_neutral_cwd(
    base: Option<&Path>,
    name: &'static str,
    fallback: &OnceLock<Exclusive>,
) -> Result<Arc<Directory>, DriverError> {
    // Windows 同名目录准备可能互等。阻塞任务只持有路径，等待者取消后不会启动驱动。
    if cfg!(windows)
        && let Some(base) = base
    {
        let base = base.to_owned();
        #[cfg(all(windows, test))]
        let pause = tests::CWD_READY
            .try_with(std::cell::Cell::take)
            .ok()
            .flatten();
        return tokio::task::spawn_blocking(move || {
            let dir = Directory::neutral(Some(&base), name, &OnceLock::new())?;
            #[cfg(all(windows, test))]
            if let Some(pause) = pause {
                pause();
            }
            Ok(dir)
        })
        .await
        .map_err(|_| DriverError::InternalUnavailable)?
        .map_err(crate::failure::directory);
    }
    Directory::neutral(base, name, fallback).map_err(crate::failure::directory)
}

/// 尚无驱动接收的会话前缀。正式接入时在同一变更中移除对应项，
/// 由所属插件声明前缀并在下方工厂注册。仍在清单中的值禁止直接登记。
pub(super) const UNCLAIMED_NATIVE_PREFIXES: &[&str] = &["pi-rpc:", "claude-stream:"];

/// 按实际宿主的命令表创建独立后端。整批通过校验后才返回。
///
/// # Errors
/// 内置名称或前缀冲突时返回对应注册错误。
pub fn builtin_plugin_registry(
    commands: Arc<RwLock<HarnessRegistryConfig>>,
) -> Result<DriverPluginRegistry, RegistrationError> {
    DriverPluginRegistry::from_plugins([
        Arc::new(CodexDriverPlugin::new(commands)) as Arc<dyn HarnessDriverPlugin>
    ])
}

struct BuiltinCatalog {
    scopes: Vec<PathBuf>,
    plugin_ids: Vec<String>,
    descriptors: Vec<Arc<dyn HarnessDescriptor>>,
}

impl BuiltinCatalog {
    fn build(registry: &DriverPluginRegistry) -> Self {
        let mut descriptors: Vec<Arc<dyn HarnessDescriptor>> = registry
            .unique_plugins()
            .into_iter()
            .map(|plugin| Arc::new(PluginDescriptorProxy(plugin)) as Arc<dyn HarnessDescriptor>)
            .collect();
        for descriptor in declarative_builtin_descriptors() {
            descriptors.push(Arc::new(StaticDescriptorRef(descriptor)));
        }
        Self {
            scopes: registry
                .unique_plugins()
                .iter()
                .flat_map(|p| p.staging_cleanup_scopes())
                .collect(),
            plugin_ids: registry.plugin_ids(),
            descriptors,
        }
    }
}

fn builtin_catalog() -> Result<&'static BuiltinCatalog, RegistrationError> {
    static CATALOG: OnceLock<Result<BuiltinCatalog, RegistrationError>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
            let registry = builtin_plugin_registry(commands)?;
            Ok(BuiltinCatalog::build(&registry))
        })
        .as_ref()
        .map_err(|error| *error)
}

/// 获取全部内置原生 ID，含显式别名。
///
/// # Errors
/// 内置目录校验失败时返回注册错误。
pub fn builtin_plugin_ids() -> Result<Vec<String>, RegistrationError> {
    Ok(builtin_catalog()?.plugin_ids.clone())
}

/// 锁定内置插件的当前与历史暂存范围。
/// # Errors
/// 插件清单冲突时拒绝宿主装配。
pub fn startup_scopes() -> Result<Vec<PathBuf>, RegistrationError> {
    Ok(builtin_catalog()?.scopes.clone())
}

#[test]
fn registered_history_scopes_match_manifest() {
    let mut actual = startup_scopes().unwrap();
    let mut expected: Vec<_> = include_str!("../../../../history-scopes.txt")
        .lines()
        .map(PathBuf::from)
        .collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

struct StaticDescriptorRef(&'static dyn HarnessDescriptor);

impl HarnessDescriptor for StaticDescriptorRef {
    fn harness_id(&self) -> &str {
        self.0.harness_id()
    }

    fn display_name(&self) -> &str {
        self.0.display_name()
    }

    fn driver_track(&self) -> DriverTrack {
        self.0.driver_track()
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        self.0.native_lifecycle()
    }

    fn default_args(&self) -> Vec<OsString> {
        self.0.default_args()
    }

    fn cmd_env_var(&self) -> String {
        self.0.cmd_env_var()
    }

    fn args_env_var(&self) -> String {
        self.0.args_env_var()
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        self.0.allows_legacy_acp_subagents()
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        self.0.native_storage_dir_spec()
    }

    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        self.0.register_from_lookup(cfg, lookup);
    }

    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        self.0.detect_binary_in_env(login_env)
    }

    fn detect_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, DriverError> {
        self.0.detect_command(commands, login_env)
    }

    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, DriverError> {
        self.0.resolve_command(commands, login_env, runtime_store)
    }
}

/// 返回已校验的目录描述符，原生主项在前，声明式 ACP 按原顺序追加。
///
/// # Errors
/// 目录装配失败时与内置 ID 查询返回同一错误。
pub fn builtin_catalog_descriptors() -> Result<Vec<Arc<dyn HarnessDescriptor>>, RegistrationError> {
    Ok(builtin_catalog()?.descriptors.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    tokio::task_local! {
        pub(super) static CWD_READY: std::cell::Cell<Option<Box<dyn FnOnce() + Send>>>;
    }

    #[cfg(windows)]
    pub(super) async fn cancel_during_preparation(
        probe: impl Future<Output = ()>,
        stop: &tokio_util::sync::CancellationToken,
    ) {
        use std::time::Duration;

        let (ready, started) = tokio::sync::oneshot::channel();
        let (resume, wait) = std::sync::mpsc::channel();
        let (exited, finished) = tokio::sync::oneshot::channel();
        let pause = move || {
            ready.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(20)).unwrap();
            exited.send(()).unwrap();
        };
        let probe = CWD_READY.scope(std::cell::Cell::new(Some(Box::new(pause))), probe);
        tokio::pin!(probe);
        tokio::time::timeout(Duration::from_secs(10), async {
            tokio::select! {
                result = started => result.unwrap(),
                () = &mut probe => panic!("探测提前结束"),
            }
            stop.cancel();
            probe.await;
            resume.send(()).unwrap();
            finished.await.unwrap();
        })
        .await
        .expect("取消不能等待阻塞任务");
    }

    #[test]
    fn validated_catalog_is_stable_but_runtime_backends_are_per_host() {
        let catalog = builtin_catalog_descriptors().unwrap();
        assert_eq!(
            catalog.iter().map(|d| d.harness_id()).collect::<Vec<_>>(),
            ["codex", "pi", "agy"]
        );
        let ids = builtin_plugin_ids().unwrap();
        assert_eq!(ids, ["codex"]);
        let build = || {
            builtin_plugin_registry(Arc::new(RwLock::new(HarnessRegistryConfig::new()))).unwrap()
        };
        let first = build();
        let second = build();
        for id in ids {
            assert!(!Arc::ptr_eq(
                &first.backend_for(&id).unwrap(),
                &second.backend_for(&id).unwrap()
            ));
        }
    }
}
