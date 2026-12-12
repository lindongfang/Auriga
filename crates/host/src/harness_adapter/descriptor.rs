//! 声明式 Harness 描述符接口、原生进程生命周期模型与统一可执行入口解析（HA-01）。
//!
//! 为所有下行受管 Harness 提供统一且保守的声明式接线契约：
//! - 默认协议轨道为 [`DriverTrack::StandardAcp`]；
//! - 默认原生生命周期为 [`NativeLifecycle::SessionProcess`]（1 个活跃会话独占 1 个受管进程组）；
//! - 默认空启动参数，按 `AURIGA_<UPPER>_ACP_CMD` / `ARGS` 约定推导环境变量名；
//! - 统一封装 `custom_program -> 显式注册/环境变量 -> 登录环境 PATH` 解析优先级，支持用户显式 `customArgs` 参数透传，
//!   并在 Windows 下按两阶段优先级探测（全量 `PATH` 原生 `.exe`/`.com` 优先，其次对受限 npm `.cmd` shim 静态解析并无 Shell 直启 `node.exe`）。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use auriga_contract::ContractErrorCategory;
use auriga_platform::cmd_shim::{ResolvedExecutable, discover_executable_in_env};
use auriga_platform::env::LoginEnvSnapshot;

use crate::harness_adapter::spi::DriverTrack;
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, parse_env_args};
use crate::harness_guardrails::{
    HarnessRuntimeStore, resolve_configured_program_in_env, validate_custom_args,
};

/// 原生协议轨道进程生命周期模型。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NativeLifecycle {
    /// 保守默认语义：1 个活跃控制面会话对应 1 个工作区独占的独立受管进程组，闲置由控制面自然卸载回收。
    #[default]
    SessionProcess,
    /// 节点级长驻共享服务进程模型（如 `CodexAppServerBackend` 多会话复用）。
    SharedServer,
}

/// 声明式下行 Harness 描述符接口。
///
/// 新接入外部驱动仅需实现 [`HarnessDescriptor::harness_id`] 即可完整继承保守默认实现（标准 ACP 轨道、
/// 会话独占进程组、空参数及 `AURIGA_<UPPER>_ACP_CMD` 环境变量约定），无需在调度层增加特例分支。
pub trait HarnessDescriptor: Send + Sync {
    /// 返回目标 Harness 的稳定小写标识符（如 `"codex"`、`"agy"`、`"pi"`）。
    fn harness_id(&self) -> &str;

    /// 返回面向界面展示的简明名称（默认回退为 `harness_id`）。
    fn display_name(&self) -> &str {
        self.harness_id()
    }

    /// 返回该 Harness 所属协议轨道分类（保守默认 [`DriverTrack::StandardAcp`]）。
    fn driver_track(&self) -> DriverTrack {
        DriverTrack::StandardAcp
    }

    /// 返回该 Harness 在原生轨道下的进程生命周期模型（保守默认 [`NativeLifecycle::SessionProcess`]）。
    fn native_lifecycle(&self) -> NativeLifecycle {
        NativeLifecycle::SessionProcess
    }

    /// 返回建立协议通信所需的最小默认子命令参数（默认空参数列表）。
    fn default_args(&self) -> Vec<OsString> {
        Vec::new()
    }

    /// 返回覆盖可执行文件路径的环境变量名（默认 `AURIGA_<UPPER>_ACP_CMD`）。
    fn cmd_env_var(&self) -> String {
        format!(
            "AURIGA_{}_ACP_CMD",
            ascii_upper_env_segment(self.harness_id())
        )
    }

    /// 返回覆盖启动参数的环境变量名（默认 `AURIGA_<UPPER>_ACP_ARGS`）。
    fn args_env_var(&self) -> String {
        format!(
            "AURIGA_{}_ACP_ARGS",
            ascii_upper_env_segment(self.harness_id())
        )
    }

    /// 指示标准 ACP 路由是否允许兼容旧版 `subagent_delegated` 通知（默认 `true`）。
    fn allows_legacy_acp_subagents(&self) -> bool {
        true
    }

    /// 返回外部原生目录参考体积扫描规格 `(环境变量名, 默认用户家目录相对子目录)`（无原生独立目录则返回 `None`）。
    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        None
    }

    /// 从环境变量键值读取回调自动装配该描述符的注册表条目（无竞态测试共用）。
    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        let id = self.harness_id();
        let cmd_key = self.cmd_env_var();
        if let Some(cmd) = lookup(&cmd_key) {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let args_key = self.args_env_var();
                let mut args = lookup(&args_key)
                    .map_or_else(|| self.default_args(), |raw| parse_env_args(Some(&raw)));
                if args.is_empty() && lookup(&args_key).is_none() {
                    args = self.default_args();
                }
                cfg.register(
                    id,
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                        ..HarnessCommandSpec::default()
                    },
                );
            }
        }
    }

    /// 在生效登录环境 `PATH` 中静态探测直接可执行二进制（Windows 严格跳过 `.cmd`/`.bat` 并防遮蔽原生 `.exe`）。
    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        find_preferred_binary_in_env(self.harness_id(), login_env)
    }

    /// 探测已注册或 `PATH` 中存在的命令规格（不检查 `enabled` 开关，供冷启动发现与诊断展示）。
    ///
    /// # Errors
    ///
    /// 显式注册路径含非法控制字符、属 Windows `.bat`/`.ps1`，或 `.cmd` 未通过受限 npm shim 静态解析时
    /// 返回 [`ContractErrorCategory::InvalidRequest`]。
    fn detect_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        if let Some(mut spec) = commands.get(self.harness_id()).cloned() {
            let raw = spec.program.to_string_lossy().into_owned();
            let resolved = resolve_configured_program_in_env(&raw, login_env)?;
            apply_resolved_executable(&mut spec, resolved);
            return Ok(Some(spec));
        }
        if let Some(resolved) = resolve_preferred_command_in_env(self.harness_id(), login_env) {
            return Ok(Some(HarnessCommandSpec {
                program: resolved.executable,
                fixed_prefix_args: resolved.fixed_prefix_args,
                args: self.default_args(),
                display_program: resolved.display_program,
                env_overrides: BTreeMap::new(),
            }));
        }
        Ok(None)
    }

    /// 解析最终启动命令规格（按 `enabled -> custom_program -> commands/env -> PATH` 优先级，并安全装配 `custom_args`）。
    ///
    /// # Errors
    ///
    /// 驱动禁用或未发现可用命令时返回 [`ContractErrorCategory::CapabilityUnsupported`]；
    /// 显式路径或 `custom_args` 非法、属 Windows `.bat`/`.ps1` 或 `.cmd` 未通过受限静态解析时返回
    /// [`ContractErrorCategory::InvalidRequest`]。
    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        let entry = runtime_store.get_or_default(self.harness_id());
        if !entry.enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let validated_custom_args = match entry.custom_args.as_deref() {
            Some(args) => Some(validate_custom_args(args)?),
            None => None,
        };

        let mut spec = if let Some(ref custom) = entry.custom_program {
            let resolved = resolve_configured_program_in_env(custom, login_env)?;
            let registered = commands.get(self.harness_id());
            let args = match registered {
                Some(r) => {
                    if self.driver_track() == DriverTrack::Native && r.args.is_empty() {
                        self.default_args()
                    } else {
                        r.args.clone()
                    }
                }
                None => self.default_args(),
            };
            let env_overrides = registered
                .map(|r| r.env_overrides.clone())
                .unwrap_or_default();
            HarnessCommandSpec {
                program: resolved.executable,
                fixed_prefix_args: resolved.fixed_prefix_args,
                args,
                display_program: resolved.display_program,
                env_overrides,
            }
        } else {
            self.detect_command(commands, login_env)?
                .ok_or(ContractErrorCategory::CapabilityUnsupported)?
        };

        if let Some(user_args) = validated_custom_args {
            // 对原生插件仅在用户显式提供非空参数时覆盖；声明式 ACP 允许空切片显式清空默认参数。
            // 仅覆盖驱动参数，绝不触碰 `fixed_prefix_args`（如 shim 解析出的 JS 入口前缀）。
            if !(self.driver_track() == DriverTrack::Native && user_args.is_empty()) {
                spec.args = user_args.into_iter().map(OsString::from).collect();
            }
        }

        Ok(spec)
    }
}

/// 内置 Google Antigravity (`agy`) 描述符：标准 ACP 轨道、单会话独占进程，默认附加 `["acp"]` 子命令。
#[derive(Clone, Copy, Debug, Default)]
pub struct AgyDescriptor;

impl HarnessDescriptor for AgyDescriptor {
    #[allow(clippy::unnecessary_literal_bound)]
    fn harness_id(&self) -> &str {
        "agy"
    }

    #[allow(clippy::unnecessary_literal_bound)]
    fn display_name(&self) -> &str {
        "Antigravity"
    }

    fn default_args(&self) -> Vec<OsString> {
        vec![OsString::from("acp")]
    }
}

/// 内置 Pi 描述符：100% 继承 [`HarnessDescriptor`] 保守默认实现（标准 ACP + `SessionProcess` + 空参数）。
#[derive(Clone, Copy, Debug, Default)]
pub struct PiDescriptor;

impl HarnessDescriptor for PiDescriptor {
    #[allow(clippy::unnecessary_literal_bound)]
    fn harness_id(&self) -> &str {
        "pi"
    }

    #[allow(clippy::unnecessary_literal_bound)]
    fn display_name(&self) -> &str {
        "Pi"
    }

    fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> {
        Some(("PI_CODING_AGENT_DIR", ".pi"))
    }
}

/// 面向未知或自定义声明式 ACP 工具（如 `"claude-acp"`、`"mock"`）的通用默认描述符，100% 沿用保守默认行为。
#[derive(Clone, Debug)]
pub struct GenericAcpDescriptor(String);

impl GenericAcpDescriptor {
    /// 创建对应指定 `harness_id` 的通用描述符。
    #[must_use]
    pub fn new(harness_id: impl Into<String>) -> Self {
        Self(harness_id.into())
    }
}

impl HarnessDescriptor for GenericAcpDescriptor {
    fn harness_id(&self) -> &str {
        &self.0
    }
}

static PI_DESCRIPTOR: PiDescriptor = PiDescriptor;
static AGY_DESCRIPTOR: AgyDescriptor = AgyDescriptor;
static BUILTIN_DECLARATIVE_DESCRIPTORS: [&'static dyn HarnessDescriptor; 2] =
    [&PI_DESCRIPTOR, &AGY_DESCRIPTOR];

pub(super) struct BorrowedDescriptor(pub(super) &'static dyn HarnessDescriptor);

impl HarnessDescriptor for BorrowedDescriptor {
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
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        self.0.detect_command(commands, login_env)
    }

    fn resolve_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        self.0.resolve_command(commands, login_env, runtime_store)
    }
}

/// 按稳定顺序返回内置声明式 ACP 目录描述符切片（原生插件描述符由插件注册表提供）。
#[must_use]
pub fn declarative_builtin_descriptors() -> [&'static dyn HarnessDescriptor; 2] {
    BUILTIN_DECLARATIVE_DESCRIPTORS
}

/// 按 `harness_id` 检索声明式或通用保守默认 [`HarnessDescriptor`]。
#[must_use]
pub fn declarative_descriptor_for(harness_id: &str) -> Box<dyn HarnessDescriptor> {
    let trimmed = harness_id.trim();
    BUILTIN_DECLARATIVE_DESCRIPTORS
        .iter()
        .copied()
        .find(|desc| desc.harness_id() == trimmed)
        .map_or_else(
            || Box::new(GenericAcpDescriptor::new(trimmed)) as Box<dyn HarnessDescriptor>,
            |desc| Box::new(BorrowedDescriptor(desc)) as Box<dyn HarnessDescriptor>,
        )
}

fn ascii_upper_env_segment(harness_id: &str) -> String {
    harness_id
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// 在给定 `LoginEnvSnapshot` 的 `PATH` 中按两阶段优先级解析可执行目标（含受限 npm `.cmd` shim）。
#[must_use]
pub fn resolve_preferred_command_in_env(
    bin: &str,
    login_env: &LoginEnvSnapshot,
) -> Option<ResolvedExecutable> {
    discover_executable_in_env(bin, login_env)
}

pub(crate) fn apply_resolved_executable(
    spec: &mut HarnessCommandSpec,
    resolved: ResolvedExecutable,
) {
    if resolved.display_program.is_some() || !resolved.fixed_prefix_args.is_empty() {
        spec.program = resolved.executable;
        spec.fixed_prefix_args = resolved.fixed_prefix_args;
        spec.display_program = resolved.display_program;
    } else {
        spec.program = resolved.executable;
    }
}

/// 在给定 `LoginEnvSnapshot` 的 `PATH` 中检索可直启或静态解包展示路径（Windows 优先原生 `.exe`/`.com`，其次受限 `.cmd` shim）。
#[must_use]
pub fn find_preferred_binary_in_env(bin: &str, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
    resolve_preferred_command_in_env(bin, login_env)
        .map(|resolved| resolved.display_path().to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    use auriga_contract::HarnessConfigUpdateParams;

    use super::*;

    fn write_dummy_exec(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(path, b"dummy").unwrap_or_else(|e| panic!("{e}"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
        }
    }

    #[test]
    fn conservative_defaults_and_declarative_descriptors_match_contract() {
        let pi = declarative_descriptor_for("pi");
        assert_eq!(pi.harness_id(), "pi");
        assert_eq!(pi.display_name(), "Pi");
        assert_eq!(pi.driver_track(), DriverTrack::StandardAcp);
        assert_eq!(pi.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert!(pi.default_args().is_empty());
        assert_eq!(pi.cmd_env_var(), "AURIGA_PI_ACP_CMD");
        assert_eq!(pi.args_env_var(), "AURIGA_PI_ACP_ARGS");
        assert!(pi.allows_legacy_acp_subagents());
        assert_eq!(
            pi.native_storage_dir_spec(),
            Some(("PI_CODING_AGENT_DIR", ".pi"))
        );

        let agy = declarative_descriptor_for("agy");
        assert_eq!(agy.harness_id(), "agy");
        assert_eq!(agy.display_name(), "Antigravity");
        assert_eq!(agy.driver_track(), DriverTrack::StandardAcp);
        assert_eq!(agy.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert_eq!(agy.default_args(), vec![OsString::from("acp")]);
        assert!(agy.allows_legacy_acp_subagents());
        assert_eq!(agy.native_storage_dir_spec(), None);

        let custom = declarative_descriptor_for("mock-ext");
        assert_eq!(custom.harness_id(), "mock-ext");
        assert_eq!(custom.display_name(), "mock-ext");
        assert_eq!(custom.driver_track(), DriverTrack::StandardAcp);
        assert_eq!(custom.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert!(custom.default_args().is_empty());
        assert_eq!(custom.cmd_env_var(), "AURIGA_MOCK_EXT_ACP_CMD");
        assert_eq!(custom.native_storage_dir_spec(), None);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn command_resolution_priority_custom_args_and_windows_batch_rejection() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-descriptor-test-{}-{stamp}",
            std::process::id()
        ));
        let dir_first = root.join("first");
        let dir_second = root.join("second");
        std::fs::create_dir_all(&dir_first).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(&dir_second).unwrap_or_else(|e| panic!("{e}"));

        #[cfg(windows)]
        let (path_val, expected_hit) = {
            // 前置目录放 agy.cmd 与 agy.bat，后序目录放原生 agy.exe：不得被前置批处理遮蔽。
            write_dummy_exec(&dir_first.join("agy.cmd"));
            write_dummy_exec(&dir_first.join("agy.bat"));
            let exe = dir_second.join("agy.exe");
            write_dummy_exec(&exe);
            let joined = std::env::join_paths([&dir_first, &dir_second])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned();
            (joined, exe)
        };
        #[cfg(not(windows))]
        let (path_val, expected_hit) = {
            let exe = dir_second.join("agy");
            write_dummy_exec(&exe);
            let joined = std::env::join_paths([&dir_first, &dir_second])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned();
            (joined, exe)
        };

        let login_env =
            LoginEnvSnapshot::from_filtered_map(BTreeMap::from([("PATH".to_owned(), path_val)]));
        let agy = AgyDescriptor;
        let store = HarnessRuntimeStore::in_memory();

        // 1) 无显式配置 -> PATH 探测命中（并跳过前置 .cmd/.bat），附加 ["acp"]。
        let empty_cfg = HarnessRegistryConfig::new();
        let from_path = agy
            .resolve_command(&empty_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_path.program, expected_hit);
        assert_eq!(from_path.args, vec![OsString::from("acp")]);

        // 2) 环境变量注册覆盖 PATH。
        let env_map = HashMap::from([("AURIGA_AGY_ACP_CMD", "/env/agy-override")]);
        let env_cfg =
            HarnessRegistryConfig::from_lookup(|k| env_map.get(k).map(|v| (*v).to_owned()))
                .expect("driver catalog");
        let from_env = agy
            .resolve_command(&env_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_env.program, PathBuf::from("/env/agy-override"));
        assert_eq!(from_env.args, vec![OsString::from("acp")]);

        // 3) custom_program 与 custom_args 优先级高于环境变量与 PATH 默认参数。
        let custom_path = dir_second.join("custom-agy-bin");
        let _ = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(custom_path.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: Some(vec!["--experimental-acp".to_owned(), "--stdio".to_owned()]),
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        let from_custom = agy
            .resolve_command(&env_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_custom.program, custom_path);
        assert_eq!(
            from_custom.args,
            vec![
                OsString::from("--experimental-acp"),
                OsString::from("--stdio")
            ]
        );

        // 4) 声明式 ACP 支持显式清空 custom_args = Some([]) 覆盖默认参数。
        let _ = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(custom_path.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: Some(Vec::new()),
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        let cleared_args = agy
            .resolve_command(&env_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(cleared_args.args.is_empty());

        // 5) enabled = false 时直接返回 CapabilityUnsupported。
        let _ = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: false,
                custom_program: Some(custom_path.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            agy.resolve_command(&env_cfg, &login_env, &store).err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );

        // 6) Windows 下纯 .cmd 目录不误报找到，且显式 .cmd 注册返回 InvalidRequest。
        #[cfg(windows)]
        {
            let batch_only_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
                "PATH".to_owned(),
                dir_first.to_string_lossy().into_owned(),
            )]));
            assert_eq!(agy.detect_binary_in_env(&batch_only_env), None);

            let mut batch_cfg = HarnessRegistryConfig::new();
            batch_cfg.register(
                "agy",
                HarnessCommandSpec {
                    program: dir_first.join("agy.cmd"),
                    args: Vec::new(),
                    env_overrides: BTreeMap::new(),
                    ..HarnessCommandSpec::default()
                },
            );
            assert_eq!(
                agy.detect_command(&batch_cfg, &batch_only_env).err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_codex_dual_track_env_vars_are_ignored() {
        let env_map = HashMap::from([
            ("AURIGA_CODEX_ACP_CMD", "/legacy/codex-acp"),
            ("AURIGA_CODEX_DRIVER", "acp"),
        ]);
        let cfg = HarnessRegistryConfig::from_lookup(|k| env_map.get(k).map(|v| (*v).to_owned()))
            .expect("driver catalog");
        assert!(cfg.get("codex").is_none());
    }

    #[test]
    fn empty_path_segments_never_probe_cwd() {
        let empty_path_val = if cfg!(windows) { ";;" } else { "::" };
        let empty_seg_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            empty_path_val.to_owned(),
        )]));
        let cwd_probe = GenericAcpDescriptor::new("Cargo.toml");
        assert_eq!(cwd_probe.detect_binary_in_env(&empty_seg_env), None);
    }

    #[cfg(windows)]
    #[test]
    #[allow(clippy::too_many_lines)]
    fn windows_npm_cmd_shim_resolution_preserves_prefix_across_custom_args_and_respects_exe_priority()
     {
        use crate::harness_adapter::drivers::codex::CodexDescriptor;

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-descriptor-cmd-shim-{}-{stamp}",
            std::process::id()
        ));
        let npm_dir = root.join("npm global dir");
        let node_dir = root.join("nodejs dir");
        let exe_dir = root.join("native exe dir");
        std::fs::create_dir_all(npm_dir.join("node_modules/agy")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(npm_dir.join("node_modules/codex"))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(&node_dir).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(&exe_dir).unwrap_or_else(|e| panic!("{e}"));

        let node_exe = node_dir.join("node.exe");
        write_dummy_exec(&node_exe);
        let agy_entry = npm_dir.join("node_modules/agy/cli.js");
        let codex_entry = npm_dir.join("node_modules/codex/bin.js");
        std::fs::write(&agy_entry, b"console.log('agy');").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&codex_entry, b"console.log('codex');").unwrap_or_else(|e| panic!("{e}"));

        // 同目录放置 POSIX #!/bin/sh 无扩展名脚本与 .ps1，确保被安全跳过并解析合法 .cmd。
        std::fs::write(npm_dir.join("agy"), b"#!/bin/sh\necho posix\n")
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(npm_dir.join("agy.ps1"), b"node cli.js").unwrap_or_else(|e| panic!("{e}"));
        let agy_cmd = npm_dir.join("agy.cmd");
        std::fs::write(
            &agy_cmd,
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\" --no-warnings \"%dp0%\\node_modules\\agy\\cli.js\" %*\r\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));

        let codex_cmd = npm_dir.join("codex.cmd");
        std::fs::write(
            &codex_cmd,
            "@ECHO off\r\nSETLOCAL\r\nSET \"dp0=%~dp0\"\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\"%_prog%\" \"%dp0%\\node_modules\\codex\\bin.js\" %*\r\nENDLOCAL\r\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));

        let npm_login_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            std::env::join_paths([&npm_dir, &node_dir])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned(),
        )]));

        let canon_node = auriga_platform::paths::canonicalize_workspace_path(&node_exe)
            .unwrap_or_else(|e| panic!("{e}"));
        let canon_agy_entry = auriga_platform::paths::canonicalize_workspace_path(&agy_entry)
            .unwrap_or_else(|e| panic!("{e}"));
        let canon_codex_entry = auriga_platform::paths::canonicalize_workspace_path(&codex_entry)
            .unwrap_or_else(|e| panic!("{e}"));

        let agy = AgyDescriptor;
        let empty_cfg = HarnessRegistryConfig::new();
        assert_eq!(
            agy.detect_binary_in_env(&npm_login_env),
            Some(agy_cmd.clone())
        );

        let detected = agy
            .detect_command(&empty_cfg, &npm_login_env)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .expect("detect_command");
        assert_eq!(detected.program, canon_node);
        assert_eq!(
            detected.fixed_prefix_args,
            vec![
                OsString::from("--no-warnings"),
                canon_agy_entry.clone().into_os_string()
            ]
        );
        assert_eq!(detected.args, vec![OsString::from("acp")]);
        assert_eq!(detected.display_program, Some(agy_cmd.clone()));
        assert_eq!(detected.display_program_path(), agy_cmd.as_path());

        let store = HarnessRuntimeStore::in_memory();
        let default_res = agy
            .resolve_command(&empty_cfg, &npm_login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            default_res.effective_args(),
            vec![
                OsString::from("--no-warnings"),
                canon_agy_entry.clone().into_os_string(),
                OsString::from("acp"),
            ]
        );

        let _ = store
            .update_in_env(
                &HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: None,
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: Some(vec!["--stdio".to_owned(), "--custom".to_owned()]),
                    source: None,
                },
                &npm_login_env,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let custom_res = agy
            .resolve_command(&empty_cfg, &npm_login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            custom_res.effective_args(),
            vec![
                OsString::from("--no-warnings"),
                canon_agy_entry.clone().into_os_string(),
                OsString::from("--stdio"),
                OsString::from("--custom"),
            ]
        );

        // 声明式 ACP 显式清空 custom_args = Some([]) 时绝不冲掉 fixed_prefix_args。
        let _ = store
            .update_in_env(
                &HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: true,
                    custom_program: Some(agy_cmd.to_string_lossy().into_owned()),
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: Some(Vec::new()),
                    source: None,
                },
                &npm_login_env,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let cleared_res = agy
            .resolve_command(&empty_cfg, &npm_login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(cleared_res.program, canon_node);
        assert!(cleared_res.args.is_empty());
        assert_eq!(
            cleared_res.effective_args(),
            vec![
                OsString::from("--no-warnings"),
                canon_agy_entry.clone().into_os_string(),
            ]
        );

        // 原生 CodexDescriptor 命中 codex.cmd 时同样保留 fixed_prefix_args。
        let codex = CodexDescriptor;
        let codex_store = HarnessRuntimeStore::in_memory();
        let codex_default = codex
            .resolve_command(&empty_cfg, &npm_login_env, &codex_store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(codex_default.program, canon_node);
        assert_eq!(
            codex_default.effective_args(),
            vec![
                canon_codex_entry.clone().into_os_string(),
                OsString::from("app-server"),
                OsString::from("--stdio"),
            ]
        );
        let _ = codex_store
            .update_in_env(
                &HarnessConfigUpdateParams {
                    harness_id: "codex".to_owned(),
                    enabled: true,
                    custom_program: None,
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: Some(Vec::new()),
                    source: None,
                },
                &npm_login_env,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let codex_empty_override = codex
            .resolve_command(&empty_cfg, &npm_login_env, &codex_store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            codex_empty_override.effective_args(),
            vec![
                canon_codex_entry.clone().into_os_string(),
                OsString::from("app-server"),
                OsString::from("--stdio"),
            ]
        );
        let _ = codex_store
            .update_in_env(
                &HarnessConfigUpdateParams {
                    harness_id: "codex".to_owned(),
                    enabled: true,
                    custom_program: None,
                    default_permission_mode: None,
                    display_name: None,
                    custom_args: Some(vec!["app-server".to_owned()]),
                    source: None,
                },
                &npm_login_env,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        let codex_custom = codex
            .resolve_command(&empty_cfg, &npm_login_env, &codex_store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            codex_custom.effective_args(),
            vec![
                canon_codex_entry.into_os_string(),
                OsString::from("app-server"),
            ]
        );

        // 显式 AURIGA_AGY_ACP_CMD 指向合法 agy.cmd 生效；指向恶意 .cmd / .bat / .ps1 全部 InvalidRequest。
        let cmd_str = agy_cmd.to_string_lossy().into_owned();
        let env_cfg = HarnessRegistryConfig::from_lookup(|k| {
            (k == "AURIGA_AGY_ACP_CMD").then(|| cmd_str.clone())
        })
        .expect("driver catalog");
        let from_env_cmd = agy
            .detect_command(&env_cfg, &npm_login_env)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .expect("env cmd");
        assert_eq!(from_env_cmd.program, canon_node);
        assert_eq!(from_env_cmd.display_program, Some(agy_cmd));

        let bad_cmd = root.join("evil.cmd");
        let bad_bat = root.join("evil.bat");
        let bad_ps1 = root.join("evil.ps1");
        std::fs::write(&bad_cmd, b"@echo off\ncalc.exe\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_bat, b"@echo off\nexit /b 0\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_ps1, b"Write-Host hi").unwrap_or_else(|e| panic!("{e}"));
        for bad in [&bad_cmd, &bad_bat, &bad_ps1] {
            let mut bad_cfg = HarnessRegistryConfig::new();
            bad_cfg.register(
                "agy",
                HarnessCommandSpec {
                    program: bad.clone(),
                    args: Vec::new(),
                    env_overrides: BTreeMap::new(),
                    ..HarnessCommandSpec::default()
                },
            );
            assert_eq!(
                agy.detect_command(&bad_cfg, &npm_login_env).err(),
                Some(ContractErrorCategory::InvalidRequest),
                "必须拒绝非法显式路径：{}",
                bad.display()
            );
        }

        // 前序合法 agy.cmd 与后序原生 agy.exe 共存时，仍优先命中原生 agy.exe。
        let native_exe = exe_dir.join("agy.exe");
        write_dummy_exec(&native_exe);
        let shadowed_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            std::env::join_paths([&npm_dir, &exe_dir, &node_dir])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned(),
        )]));
        assert_eq!(agy.detect_binary_in_env(&shadowed_env), Some(native_exe));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn acp_062_declarative_builtin_descriptors_single_source_consistency() {
        let builtins = declarative_builtin_descriptors();
        let builtin_ids: Vec<&str> = builtins.iter().map(|d| d.harness_id()).collect();
        assert!(builtin_ids.contains(&"pi"));
        assert!(builtin_ids.contains(&"agy"));
        for desc in builtins {
            let resolved = declarative_descriptor_for(desc.harness_id());
            assert_eq!(resolved.harness_id(), desc.harness_id());
            assert_eq!(resolved.display_name(), desc.display_name());
            assert_eq!(resolved.default_args(), desc.default_args());
            assert_eq!(resolved.driver_track(), desc.driver_track());
            assert_eq!(resolved.native_lifecycle(), desc.native_lifecycle());
            assert_eq!(
                resolved.native_storage_dir_spec(),
                desc.native_storage_dir_spec()
            );
            assert_eq!(resolved.cmd_env_var(), desc.cmd_env_var());
            assert_eq!(resolved.args_env_var(), desc.args_env_var());
            assert_eq!(
                resolved.allows_legacy_acp_subagents(),
                desc.allows_legacy_acp_subagents()
            );
        }
        let custom = declarative_descriptor_for("  unknown-acp-cli  ");
        assert_eq!(custom.harness_id(), "unknown-acp-cli");
        assert_eq!(custom.display_name(), "unknown-acp-cli");
        assert!(custom.default_args().is_empty());
        assert_eq!(custom.native_storage_dir_spec(), None);
    }
}
