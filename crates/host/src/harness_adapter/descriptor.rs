//! 声明式 Harness 描述符接口、原生进程生命周期模型与统一可执行入口解析（HA-01）。
//!
//! 为所有下行受管 Harness 提供统一且保守的声明式接线契约：
//! - 默认协议轨道为 [`DriverTrack::StandardAcp`]；
//! - 默认原生生命周期为 [`NativeLifecycle::SessionProcess`]（1 个活跃会话独占 1 个受管进程组）；
//! - 默认空启动参数，按 `AURIGA_<UPPER>_ACP_CMD` / `ARGS` 约定推导环境变量名；
//! - 统一封装 `custom_program -> 显式注册/环境变量 -> 登录环境 PATH` 解析优先级，并在 Windows 下强制拦截 `.cmd`/`.bat` 批处理且防止其遮蔽 `.exe`。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use auriga_contract::ContractErrorCategory;
use auriga_platform::env::LoginEnvSnapshot;

use crate::harness_adapter::spi::DriverTrack;
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, parse_env_args};
#[cfg(windows)]
use crate::harness_guardrails::is_windows_batch_extension;
use crate::harness_guardrails::{HarnessRuntimeStore, validate_configured_program_path};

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

    /// 返回该 Harness 的默认协议轨道偏好（保守默认 [`DriverTrack::StandardAcp`]）。
    fn preferred_track(&self) -> DriverTrack {
        DriverTrack::StandardAcp
    }

    /// 返回该 Harness 在原生轨道下的进程生命周期模型（保守默认 [`NativeLifecycle::SessionProcess`]）。
    fn native_lifecycle(&self) -> NativeLifecycle {
        NativeLifecycle::SessionProcess
    }

    /// 返回通过标准 ACP 协议拉起时附加的默认子命令参数（默认空参数列表）。
    fn default_acp_args(&self) -> Vec<OsString> {
        Vec::new()
    }

    /// 返回通过厂商原生协议拉起时附加的默认子命令参数（默认空参数列表）。
    fn default_native_args(&self) -> Vec<OsString> {
        Vec::new()
    }

    /// 返回覆盖标准 ACP 可执行文件路径的环境变量名（默认 `AURIGA_<UPPER>_ACP_CMD`）。
    fn acp_cmd_env_var(&self) -> String {
        format!(
            "AURIGA_{}_ACP_CMD",
            ascii_upper_env_segment(self.harness_id())
        )
    }

    /// 返回覆盖标准 ACP 启动参数的环境变量名（默认 `AURIGA_<UPPER>_ACP_ARGS`）。
    fn acp_args_env_var(&self) -> String {
        format!(
            "AURIGA_{}_ACP_ARGS",
            ascii_upper_env_segment(self.harness_id())
        )
    }

    /// 返回覆盖原生协议可执行文件路径的可选环境变量名（默认 `None`）。
    fn native_cmd_env_var(&self) -> Option<&'static str> {
        None
    }

    /// 返回覆盖原生协议启动参数的可选环境变量名（默认 `None`）。
    fn native_args_env_var(&self) -> Option<&'static str> {
        None
    }

    /// 返回显式覆盖驱动轨道的可选环境变量名（默认 `None`）。
    fn driver_track_env_var(&self) -> Option<&'static str> {
        None
    }

    /// 指示标准 ACP 路由是否允许兼容旧版 `subagent_delegated` 通知（默认 `true`）。
    fn allows_legacy_acp_subagents(&self) -> bool {
        true
    }

    /// 从环境变量键值读取回调自动装配该描述符的注册表条目（无竞态测试共用）。
    fn register_from_lookup(
        &self,
        cfg: &mut HarnessRegistryConfig,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) {
        let id = self.harness_id();
        let acp_cmd_key = self.acp_cmd_env_var();
        if let Some(cmd) = lookup(&acp_cmd_key) {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let acp_args_key = self.acp_args_env_var();
                let args = match lookup(&acp_args_key) {
                    Some(raw) => parse_env_args(Some(&raw)),
                    None => self.default_acp_args(),
                };
                cfg.register(
                    id,
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }

        if let Some(native_cmd_key) = self.native_cmd_env_var()
            && let Some(cmd) = lookup(native_cmd_key)
        {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let mut args = self
                    .native_args_env_var()
                    .and_then(lookup)
                    .map(|raw| parse_env_args(Some(&raw)))
                    .unwrap_or_default();
                if args.is_empty() {
                    args = self.default_native_args();
                }
                cfg.register_native(
                    id,
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }

        if let Some(track_key) = self.driver_track_env_var()
            && let Some(raw_track) = lookup(track_key)
            && let Some(track) = parse_driver_track_value(&raw_track)
            && track != DriverTrack::Auto
        {
            cfg.set_track_hint(id, track);
        }
    }

    /// 在生效登录环境 `PATH` 中静态探测直接可执行二进制（Windows 严格跳过 `.cmd`/`.bat` 并防遮蔽原生 `.exe`）。
    fn detect_binary_in_env(&self, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
        find_preferred_binary_in_env(self.harness_id(), login_env)
    }

    /// 探测标准 ACP 轨道已注册或 `PATH` 中存在的命令规格（不检查 `enabled` 开关，供诊断展示）。
    ///
    /// # Errors
    ///
    /// 显式注册路径含非法控制字符或属 Windows `.cmd`/`.bat` 批处理时返回 [`ContractErrorCategory::InvalidRequest`]。
    fn detect_acp_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        if let Some(mut cmd) = commands.get(self.harness_id()).cloned() {
            let raw = cmd.program.to_string_lossy().into_owned();
            let _ = validate_configured_program_path(&raw)?;
            if cmd.program.components().count() <= 1
                && let Some(raw_name) = cmd.program.to_str()
                && let Some(resolved) = find_preferred_binary_in_env(raw_name, login_env)
            {
                cmd.program = resolved;
            }
            return Ok(Some(cmd));
        }
        if let Some(detected) = self.detect_binary_in_env(login_env) {
            return Ok(Some(HarnessCommandSpec {
                program: detected,
                args: self.default_acp_args(),
                env_overrides: BTreeMap::new(),
            }));
        }
        Ok(None)
    }

    /// 解析标准 ACP 轨道最终启动命令规格（按 `enabled -> custom_program -> commands/env -> PATH` 优先级）。
    ///
    /// # Errors
    ///
    /// 驱动禁用或未发现可用命令时返回 [`ContractErrorCategory::CapabilityUnsupported`]；
    /// 显式路径非法或属 Windows `.cmd`/`.bat` 时返回 [`ContractErrorCategory::InvalidRequest`]。
    fn resolve_acp_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        let entry = runtime_store.get_or_default(self.harness_id());
        if !entry.enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if let Some(ref custom) = entry.custom_program {
            let program = validate_configured_program_path(custom)?;
            let registered = commands.get(self.harness_id());
            let args = registered.map_or_else(|| self.default_acp_args(), |r| r.args.clone());
            let env_overrides = registered
                .map(|r| r.env_overrides.clone())
                .unwrap_or_default();
            return Ok(HarnessCommandSpec {
                program,
                args,
                env_overrides,
            });
        }
        self.detect_acp_command(commands, login_env)?
            .ok_or(ContractErrorCategory::CapabilityUnsupported)
    }

    /// 探测厂商原生轨道已注册或 `PATH` 中存在的命令规格（不检查 `enabled` 开关，供选路与诊断使用）。
    ///
    /// # Errors
    ///
    /// 显式注册路径含非法控制字符或属 Windows `.cmd`/`.bat` 批处理时返回 [`ContractErrorCategory::InvalidRequest`]。
    fn detect_native_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
    ) -> Result<Option<HarnessCommandSpec>, ContractErrorCategory> {
        if let Some(mut spec) = commands.get_native(self.harness_id()).cloned() {
            let raw = spec.program.to_string_lossy().into_owned();
            let _ = validate_configured_program_path(&raw)?;
            if spec.program.components().count() <= 1
                && let Some(raw_name) = spec.program.to_str()
                && let Some(resolved) = find_preferred_binary_in_env(raw_name, login_env)
            {
                spec.program = resolved;
            }
            return Ok(Some(spec));
        }
        if self.preferred_track() == DriverTrack::Native
            && let Some(detected) = self.detect_binary_in_env(login_env)
        {
            return Ok(Some(HarnessCommandSpec {
                program: detected,
                args: self.default_native_args(),
                env_overrides: BTreeMap::new(),
            }));
        }
        Ok(None)
    }

    /// 解析厂商原生轨道最终启动命令规格（按 `enabled -> custom_program -> commands/env -> PATH` 优先级）。
    ///
    /// # Errors
    ///
    /// 驱动禁用或未发现原生命令时返回 [`ContractErrorCategory::CapabilityUnsupported`]；
    /// 显式路径非法或属 Windows `.cmd`/`.bat` 时返回 [`ContractErrorCategory::InvalidRequest`]。
    fn resolve_native_command(
        &self,
        commands: &HarnessRegistryConfig,
        login_env: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        let entry = runtime_store.get_or_default(self.harness_id());
        if !entry.enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if let Some(ref custom) = entry.custom_program {
            let program = validate_configured_program_path(custom)?;
            let registered = commands.get_native(self.harness_id());
            let args = registered
                .and_then(|r| (!r.args.is_empty()).then(|| r.args.clone()))
                .unwrap_or_else(|| self.default_native_args());
            let env_overrides = registered
                .map(|r| r.env_overrides.clone())
                .unwrap_or_default();
            return Ok(HarnessCommandSpec {
                program,
                args,
                env_overrides,
            });
        }
        self.detect_native_command(commands, login_env)?
            .ok_or(ContractErrorCategory::CapabilityUnsupported)
    }
}

/// 内置 Codex 描述符：偏好原生 `codex app-server` 轨道与工作区共享服务生命周期。
#[derive(Clone, Copy, Debug, Default)]
pub struct CodexDescriptor;

impl HarnessDescriptor for CodexDescriptor {
    // trait 签名为兼容动态描述符返回 &str，此处保持生命周期签名一致。
    #[allow(clippy::unnecessary_literal_bound)]
    fn harness_id(&self) -> &str {
        "codex"
    }

    fn preferred_track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn native_lifecycle(&self) -> NativeLifecycle {
        NativeLifecycle::SharedServer
    }

    fn default_native_args(&self) -> Vec<OsString> {
        vec![OsString::from("app-server"), OsString::from("--stdio")]
    }

    fn native_cmd_env_var(&self) -> Option<&'static str> {
        Some("AURIGA_CODEX_APP_SERVER_CMD")
    }

    fn native_args_env_var(&self) -> Option<&'static str> {
        Some("AURIGA_CODEX_APP_SERVER_ARGS")
    }

    fn driver_track_env_var(&self) -> Option<&'static str> {
        Some("AURIGA_CODEX_DRIVER")
    }

    fn allows_legacy_acp_subagents(&self) -> bool {
        false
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

    fn default_acp_args(&self) -> Vec<OsString> {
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
}

/// 面向未知或动态测试 Harness ID（如 `"mock"`）的通用默认描述符，100% 沿用保守默认行为。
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

static CODEX_DESCRIPTOR: CodexDescriptor = CodexDescriptor;
static PI_DESCRIPTOR: PiDescriptor = PiDescriptor;
static AGY_DESCRIPTOR: AgyDescriptor = AgyDescriptor;

/// 按稳定顺序返回全仓内置描述符切片（供注册表组装与诊断枚举复用）。
#[must_use]
pub fn builtin_descriptors() -> [&'static dyn HarnessDescriptor; 3] {
    [&CODEX_DESCRIPTOR, &PI_DESCRIPTOR, &AGY_DESCRIPTOR]
}

/// 按 `harness_id` 检索内置或通用保守默认 [`HarnessDescriptor`]。
#[must_use]
pub fn descriptor_for(harness_id: &str) -> Box<dyn HarnessDescriptor> {
    match harness_id.trim() {
        "codex" => Box::new(CodexDescriptor),
        "pi" => Box::new(PiDescriptor),
        "agy" => Box::new(AgyDescriptor),
        other => Box::new(GenericAcpDescriptor::new(other)),
    }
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

pub(crate) fn parse_driver_track_value(raw: &str) -> Option<DriverTrack> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some(DriverTrack::Auto),
        "acp" | "standard-acp" | "codex-acp" => Some(DriverTrack::StandardAcp),
        "native" | "app-server" | "codex-app-server" => Some(DriverTrack::Native),
        _ => None,
    }
}

/// 在给定 `LoginEnvSnapshot` 的 `PATH` 中检索原生直接可执行文件路径。
///
/// Windows 下严格仅检索 `.exe` / `.com` / 无扩展名并过滤 `.cmd`/`.bat`，防止目录中的批处理脚本
/// 遮蔽同目录或后序 `PATH` 条目中的原生可执行文件。
#[must_use]
pub fn find_preferred_binary_in_env(bin: &str, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
    let trimmed = bin.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(trimmed);
    if candidate.components().count() > 1 {
        #[cfg(windows)]
        if is_windows_batch_extension(&candidate) {
            return None;
        }
        return executable_file_if_valid(&candidate);
    }
    let path_var = login_env
        .as_env_map()
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| v.as_str())?;
    let path_entries: Vec<PathBuf> = std::env::split_paths(path_var).collect();

    #[cfg(windows)]
    let exts: &[&str] = &[".exe", ".com", ""];
    #[cfg(not(windows))]
    let exts: &[&str] = &[""];

    for dir in path_entries {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for ext in exts {
            let file_name = if ext.is_empty()
                || trimmed
                    .to_ascii_lowercase()
                    .ends_with(&ext.to_ascii_lowercase())
            {
                trimmed.to_owned()
            } else {
                format!("{trimmed}{ext}")
            };
            let full = dir.join(file_name);
            #[cfg(windows)]
            if is_windows_batch_extension(&full) {
                continue;
            }
            if let Some(hit) = executable_file_if_valid(&full) {
                return Some(hit);
            }
        }
    }
    None
}

fn executable_file_if_valid(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (meta.permissions().mode() & 0o111) == 0 {
            return None;
        }
    }
    Some(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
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
    fn conservative_defaults_and_builtin_descriptors_match_contract() {
        let pi = descriptor_for("pi");
        assert_eq!(pi.harness_id(), "pi");
        assert_eq!(pi.preferred_track(), DriverTrack::StandardAcp);
        assert_eq!(pi.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert!(pi.default_acp_args().is_empty());
        assert!(pi.default_native_args().is_empty());
        assert_eq!(pi.acp_cmd_env_var(), "AURIGA_PI_ACP_CMD");
        assert_eq!(pi.acp_args_env_var(), "AURIGA_PI_ACP_ARGS");
        assert!(pi.native_cmd_env_var().is_none());
        assert!(pi.driver_track_env_var().is_none());
        assert!(pi.allows_legacy_acp_subagents());

        let agy = descriptor_for("agy");
        assert_eq!(agy.harness_id(), "agy");
        assert_eq!(agy.preferred_track(), DriverTrack::StandardAcp);
        assert_eq!(agy.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert_eq!(agy.default_acp_args(), vec![OsString::from("acp")]);
        assert!(agy.allows_legacy_acp_subagents());

        let codex = descriptor_for("codex");
        assert_eq!(codex.harness_id(), "codex");
        assert_eq!(codex.preferred_track(), DriverTrack::Native);
        assert_eq!(codex.native_lifecycle(), NativeLifecycle::SharedServer);
        assert!(codex.default_acp_args().is_empty());
        assert_eq!(
            codex.default_native_args(),
            vec![OsString::from("app-server"), OsString::from("--stdio")]
        );
        assert_eq!(
            codex.native_cmd_env_var(),
            Some("AURIGA_CODEX_APP_SERVER_CMD")
        );
        assert_eq!(codex.driver_track_env_var(), Some("AURIGA_CODEX_DRIVER"));
        assert!(!codex.allows_legacy_acp_subagents());

        let custom = descriptor_for("mock-ext");
        assert_eq!(custom.harness_id(), "mock-ext");
        assert_eq!(custom.preferred_track(), DriverTrack::StandardAcp);
        assert_eq!(custom.native_lifecycle(), NativeLifecycle::SessionProcess);
        assert!(custom.default_acp_args().is_empty());
        assert_eq!(custom.acp_cmd_env_var(), "AURIGA_MOCK_EXT_ACP_CMD");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn command_resolution_priority_enabled_gate_and_windows_batch_rejection() {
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
            .resolve_acp_command(&empty_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_path.program, expected_hit);
        assert_eq!(from_path.args, vec![OsString::from("acp")]);

        // 2) 环境变量注册覆盖 PATH。
        let env_map = HashMap::from([("AURIGA_AGY_ACP_CMD", "/env/agy-override")]);
        let env_cfg =
            HarnessRegistryConfig::from_lookup(|k| env_map.get(k).map(|v| (*v).to_owned()));
        let from_env = agy
            .resolve_acp_command(&env_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_env.program, PathBuf::from("/env/agy-override"));
        assert_eq!(from_env.args, vec![OsString::from("acp")]);

        // 3) custom_program 优先级高于环境变量与 PATH。
        let custom_path = dir_second.join("custom-agy-bin");
        let _ = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: true,
                custom_program: Some(custom_path.to_string_lossy().into_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        let from_custom = agy
            .resolve_acp_command(&env_cfg, &login_env, &store)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(from_custom.program, custom_path);
        assert_eq!(from_custom.args, vec![OsString::from("acp")]);

        // 4) enabled = false 时直接返回 CapabilityUnsupported。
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
            agy.resolve_acp_command(&env_cfg, &login_env, &store).err(),
            Some(ContractErrorCategory::CapabilityUnsupported)
        );

        // 5) Windows 下纯 .cmd 目录不误报找到，且显式 .cmd 注册返回 InvalidRequest。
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
                },
            );
            assert_eq!(
                agy.detect_acp_command(&batch_cfg, &batch_only_env).err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
        }

        let _ = std::fs::remove_dir_all(&root);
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
}
