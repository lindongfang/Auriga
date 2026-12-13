//! 下行 ACP Harness 本地运行配置存储、路径合法性校验与只读并发 Singleflight 合并（HA-01）。
//!
//! 严格遵守 Auriga BYO-CLI 与安全红线：
//! - 零凭证触碰：绝不读取、解析、缓存或持久化任意 CLI 认证目录或密钥文件；
//! - `harness-config.json` 仅原子持久化 `{ enabled, customProgram, defaultPermissionMode }`（兼容读取并清理旧版并发上限残留字段）；
//! - Windows 无 Shell 严格校验：拒绝 `.cmd`/`.bat` 批处理路径与控制字符；
//! - 仅保留只读查询同键并发 `SingleflightGroup` 与单次风控/鉴权错误脱敏分类，不设并发上限门控与跨会话熔断锁死。

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[cfg(feature = "test-support")]
use auriga_harness_protocol::DriverErrorHint;
use auriga_platform::cmd_shim::{ResolvedExecutable, discover_executable_in_env};
#[cfg(windows)]
use auriga_platform::cmd_shim::{
    has_suspicious_windows_path_syntax, is_windows_cmd_extension,
    is_windows_forbidden_script_extension, resolve_windows_cmd_program_in_env,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::{
    ContractErrorCategory, HarnessCapabilities, HarnessConfigUpdateParams,
    HarnessIntegrationSource, HarnessRuntimeConfigItem,
};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// 本地 Harness 运行配置文件名（位于宿主 `data_dir` 下，不进入跨机 `control.db` 备份）。
pub const HARNESS_CONFIG_FILE_NAME: &str = "harness-config.json";

/// 声明式 Harness 标识最大字符长度。
pub const MAX_HARNESS_ID_LEN: usize = 32;
/// 声明式启动参数最大条数上限。
pub const MAX_CUSTOM_ARGS_COUNT: usize = 64;
/// 单个自定义启动参数最大 UTF-8 字节数。
pub const MAX_CUSTOM_ARG_BYTES: usize = 1024;
/// 声明式显示名称最大 UTF-8 字节数。
pub const MAX_DISPLAY_NAME_BYTES: usize = 128;

static TEMP_CONFIG_SEQ: AtomicU64 = AtomicU64::new(1);

/// 校验并归一化声明式 Harness 标识（仅允许小写字母、数字、`-` 与 `_`，首字符须为小写字母或数字，1–32 字符）。
///
/// 严格拦截路径穿越（`..`/`/`/`\`）、大写字符、空白、Shell 元字符与控制字符。
///
/// # Errors
///
/// 标识为空、超长或包含非法字符时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_harness_id(raw: &str) -> Result<String, ContractErrorCategory> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_HARNESS_ID_LEN {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let bytes = trimmed.as_bytes();
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(trimmed.to_owned())
}

/// 校验声明式自定义启动参数列表（拒绝控制字符、过长参数或条目数越界）。
///
/// # Errors
///
/// 参数条目数超限、单条参数超长或包含控制字符（含 `\0`/`\n`/`\r`）时返回
/// [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_custom_args(args: &[String]) -> Result<Vec<String>, ContractErrorCategory> {
    if args.len() > MAX_CUSTOM_ARGS_COUNT {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let mut validated = Vec::with_capacity(args.len());
    for arg in args {
        if arg.len() > MAX_CUSTOM_ARG_BYTES || arg.chars().any(char::is_control) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        validated.push(arg.clone());
    }
    Ok(validated)
}

/// 归一化并校验可选声明式显示名称（空白收口为 `None`，拒绝控制字符与过长名称）。
///
/// # Errors
///
/// 显示名称包含控制字符或超过长度上限时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn normalize_display_name(raw: Option<&str>) -> Result<Option<String>, ContractErrorCategory> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.len() > MAX_DISPLAY_NAME_BYTES || trimmed.chars().any(char::is_control) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(Some(trimmed.to_owned()))
}

/// 归一化可选自定义路径（`Some("")` 或纯空白统一收口为 `None`）。
#[must_use]
pub fn normalize_custom_program(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 归一化可选默认权限模式标识（`Some("")` 或纯空白统一收口为 `None`）。
#[must_use]
pub fn normalize_default_permission_mode(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 校验归一化后的默认权限模式标识是否合法且属于目标驱动声明的 `permissionModes`。
///
/// # Errors
///
/// 模式包含控制字符或不在 `capabilities.permission_modes` 中时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_default_permission_mode(
    normalized_mode: Option<&str>,
    capabilities: &HarnessCapabilities,
) -> Result<(), ContractErrorCategory> {
    let Some(mode_id) = normalized_mode else {
        return Ok(());
    };
    if mode_id.contains('\0') || mode_id.contains('\n') || mode_id.contains('\r') {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if capabilities
        .permission_modes
        .iter()
        .any(|mode| mode.id == mode_id)
    {
        Ok(())
    } else {
        Err(ContractErrorCategory::InvalidRequest)
    }
}

/// 判断路径是否属于 Windows 批处理包装脚本（`.cmd` / `.bat`，不区分大小写）。
#[must_use]
#[cfg(feature = "test-support")]
pub fn is_windows_batch_extension(path: &Path) -> bool {
    auriga_platform::cmd_shim::is_windows_batch_extension(path)
}

/// 在给定登录环境快照下解析并校验显式配置的可执行路径（兼容受限 npm `.cmd` shim 静态解析，严拒 `.bat`/`.ps1` 与控制字符）。
///
/// # Errors
///
/// 路径为空、含控制字符、存在可疑语法、属于 Windows `.bat`/`.ps1`，或 `.cmd` 未通过受限 npm shim 静态解析时
/// 返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn resolve_configured_program_in_env(
    raw: &str,
    login_env: &LoginEnvSnapshot,
) -> Result<ResolvedExecutable, ContractErrorCategory> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let path = PathBuf::from(trimmed);

    #[cfg(windows)]
    {
        if has_suspicious_windows_path_syntax(trimmed)
            || is_windows_forbidden_script_extension(&path)
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if is_windows_cmd_extension(&path) {
            return resolve_windows_cmd_program_in_env(&path, login_env)
                .map_err(|_| ContractErrorCategory::InvalidRequest);
        }
        if path.components().count() <= 1
            && let Some(resolved) = discover_executable_in_env(trimmed, login_env)
        {
            return Ok(resolved);
        }
        Ok(ResolvedExecutable::direct(path))
    }

    #[cfg(not(windows))]
    {
        if path.components().count() <= 1
            && let Some(resolved) = discover_executable_in_env(trimmed, login_env)
        {
            return Ok(resolved);
        }
        Ok(ResolvedExecutable::direct(path))
    }
}

/// 在给定登录环境快照下校验显式配置的可执行路径，合法时保留用户输入路径供持久化。
///
/// # Errors
///
/// 路径非法、属于 `.bat`/`.ps1` 或 `.cmd` 未通过受限静态解析时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_configured_program_path_in_env(
    raw: &str,
    login_env: &LoginEnvSnapshot,
) -> Result<PathBuf, ContractErrorCategory> {
    let _ = resolve_configured_program_in_env(raw, login_env)?;
    Ok(PathBuf::from(raw.trim()))
}

/// 在严格无 Shell 红线下校验显式配置的可执行路径（空环境版本；Windows 拒斥未就绪或非标准 `.cmd`/`.bat`/`.ps1` 及控制字符）。
///
/// # Errors
///
/// 路径包含控制字符或属于不可解析的 Windows `.cmd`/`.bat`/`.ps1` 时返回 [`ContractErrorCategory::InvalidRequest`]。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn validate_configured_program_path(raw: &str) -> Result<PathBuf, ContractErrorCategory> {
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    validate_configured_program_path_in_env(raw, &empty_env)
}

/// 在给定登录环境快照下过滤自动探测命中的路径（Windows 仅放行原生二进制或通过静态解析的 npm `.cmd` shim）。
#[must_use]
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn filter_detected_binary_path_in_env(
    candidate: Option<PathBuf>,
    login_env: &LoginEnvSnapshot,
) -> Option<PathBuf> {
    let path = candidate?;
    #[cfg(windows)]
    {
        if path
            .to_str()
            .is_some_and(has_suspicious_windows_path_syntax)
            || is_windows_forbidden_script_extension(&path)
        {
            return None;
        }
        if is_windows_cmd_extension(&path) {
            return resolve_windows_cmd_program_in_env(&path, login_env)
                .ok()
                .map(|resolved| resolved.display_path().to_path_buf());
        }
    }
    #[cfg(not(windows))]
    let _ = login_env;
    Some(path)
}

/// 过滤自动探测命中的路径（空环境版本，确保与无 Shell 原语一致）。
#[must_use]
#[cfg(feature = "test-support")]
pub fn filter_detected_binary_path(candidate: Option<PathBuf>) -> Option<PathBuf> {
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    filter_detected_binary_path_in_env(candidate, &empty_env)
}

/// 单个 Harness 的本地持久化运行配置（含按需声明式集成元数据与启动参数）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessPersistedEntry {
    /// 是否允许启动该 Harness。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 管理员显式指定的原生可执行文件路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 管理员为该 Harness 显式配置的默认权限模式标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 可选声明式界面显示名称。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 可选声明式自定义启动参数列表（`None` 表示未覆写，`Some(vec![])` 表示显式清空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_args: Option<Vec<String>>,
    /// 可选集成来源分类。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HarnessIntegrationSource>,
}

const fn default_true() -> bool {
    true
}

impl Default for HarnessPersistedEntry {
    fn default() -> Self {
        Self {
            enabled: true,
            custom_program: None,
            default_permission_mode: None,
            display_name: None,
            custom_args: None,
            source: None,
        }
    }
}

impl HarnessPersistedEntry {
    /// 构建指定 `harness_id` 的默认运行配置。
    #[must_use]
    #[cfg(feature = "test-support")]
    pub fn default_for(_harness_id: &str) -> Self {
        Self::default()
    }

    fn normalized(mut self) -> Self {
        self.custom_program = normalize_custom_program(self.custom_program.as_deref());
        self.default_permission_mode =
            normalize_default_permission_mode(self.default_permission_mode.as_deref());
        self.display_name = self
            .display_name
            .as_deref()
            .and_then(|raw| normalize_display_name(Some(raw)).ok().flatten());
        self.custom_args = self
            .custom_args
            .as_deref()
            .and_then(|args| validate_custom_args(args).ok());
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedHarnessConfigFile {
    #[serde(default = "default_config_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, HarnessPersistedEntry>,
}

const fn default_config_version() -> u32 {
    1
}

impl Default for PersistedHarnessConfigFile {
    fn default() -> Self {
        Self {
            version: 1,
            entries: BTreeMap::new(),
        }
    }
}

struct RuntimeStoreState {
    entries: BTreeMap<String, HarnessPersistedEntry>,
    initialized: bool,
    persisted: bool,
}

impl RuntimeStoreState {
    fn snapshot(&self) -> PersistedHarnessConfigFile {
        PersistedHarnessConfigFile {
            version: 1,
            entries: self.entries.clone(),
        }
    }
}

/// 本地 Harness 配置持久化与内存快照存储（仅存非敏感启用开关、自定义路径与声明式参数）。
pub struct HarnessRuntimeStore {
    config_path: Option<PathBuf>,
    state: RwLock<RuntimeStoreState>,
}

/// 配置加载错误只说明修复方向，不附带路径、正文或解析器诊断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigLoadError {
    Read,
    Format,
}
impl std::fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Read => "无法读取 harness-config.json，请检查文件和读取权限后重试",
            Self::Format => "harness-config.json 格式或版本无效，请修复后重试",
        })
    }
}
impl std::error::Error for ConfigLoadError {}

impl HarnessRuntimeStore {
    pub(crate) fn launch_reader(
        self: &Arc<Self>,
    ) -> auriga_harness_runtime::harness_guardrails::HarnessRuntimeStore {
        use auriga_harness_runtime::harness_guardrails::{HarnessRuntimeStore, LaunchSettings};
        let store = Arc::clone(self);
        HarnessRuntimeStore::with_reader(self.data_dir().map(Path::to_owned), move |id| {
            let state = store
                .state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = state.entries.get(id).cloned().unwrap_or_default();
            LaunchSettings {
                enabled: entry.enabled,
                custom_program: entry.custom_program,
                custom_args: entry.custom_args,
            }
        })
    }
    /// 构建纯内存默认存储（全新冷启动状态：空已集成清单，等待按需自动发现）。
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            config_path: None,
            state: RwLock::new(RuntimeStoreState {
                entries: BTreeMap::new(),
                initialized: false,
                persisted: false,
            }),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（兼容忽略旧版残留的并发上限字段）。
    ///
    /// - 若配置文件已存在（老用户升级），完整保留既有条目为“已集成项”并标记 `initialized = true`；
    /// - 若配置文件不存在（全新冷启动），初始化为空清单并标记 `initialized = false`，交由后续按需发现填充。
    ///
    /// # Errors
    /// 已有配置无法读取或校验失败时拒绝启动，不将失败解释为配置缺失。
    pub fn load_for_data_dir(data_dir: &Path) -> Result<Self, ConfigLoadError> {
        let path = data_dir.join(HARNESS_CONFIG_FILE_NAME);
        let mut entries = BTreeMap::new();
        let initialized = match std::fs::symlink_metadata(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(ConfigLoadError::Read),
            Ok(meta) => {
                if !(meta.is_file() || meta.is_symlink() && path.is_file()) {
                    return Err(ConfigLoadError::Read);
                }
                let bytes = std::fs::read(&path).map_err(|_| ConfigLoadError::Read)?;
                let parsed: PersistedHarnessConfigFile = serde_json::from_str(
                    std::str::from_utf8(&bytes).map_err(|_| ConfigLoadError::Format)?,
                )
                .map_err(|_| ConfigLoadError::Format)?;
                if parsed.version != default_config_version() {
                    return Err(ConfigLoadError::Format);
                }
                for (id, item) in parsed.entries {
                    let valid = validate_harness_id(&id).map_err(|_| ConfigLoadError::Format)?;
                    if item.source == Some(HarnessIntegrationSource::Unknown) {
                        return Err(ConfigLoadError::Format);
                    }
                    if let Some(args) = &item.custom_args {
                        validate_custom_args(args).map_err(|_| ConfigLoadError::Format)?;
                    }
                    normalize_display_name(item.display_name.as_deref())
                        .map_err(|_| ConfigLoadError::Format)?;
                    if entries.insert(valid, item.normalized()).is_some() {
                        return Err(ConfigLoadError::Format);
                    }
                }
                true
            }
        };
        Ok(Self {
            config_path: Some(path),
            state: RwLock::new(RuntimeStoreState {
                entries,
                initialized,
                persisted: initialized,
            }),
        })
    }

    /// 返回绑定的宿主 `data_dir`（纯内存存储返回 `None`）。
    #[must_use]
    pub fn data_dir(&self) -> Option<&Path> {
        self.config_path.as_deref().and_then(Path::parent)
    }

    /// 返回是否已完成既有配置加载或冷启动自动发现。
    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.state.read().is_ok_and(|guard| guard.initialized)
    }

    /// 在全新冷启动阶段执行一次按需自动发现（老用户已加载配置或已执行过发现则直接跳过）。
    ///
    /// 仅将本机真实已安装（`probe` 返回 `Some`）的候选目录工具自动接入清单；未安装的工具绝不强塞。
    pub fn ensure_cold_start_discovered<F>(&self, candidate_ids: &[String], mut probe: F)
    where
        F: FnMut(&str) -> Option<(Option<String>, HarnessIntegrationSource)>,
    {
        let Ok(mut guard) = self.state.write() else {
            return;
        };
        if guard.initialized {
            return;
        }
        for raw_id in candidate_ids {
            let Ok(id) = validate_harness_id(raw_id) else {
                continue;
            };
            if guard.entries.contains_key(&id) {
                continue;
            }
            if let Some((display_name, source)) = probe(&id) {
                let normalized_name = normalize_display_name(display_name.as_deref())
                    .ok()
                    .flatten();
                guard.entries.insert(
                    id,
                    HarnessPersistedEntry {
                        enabled: true,
                        custom_program: None,
                        default_permission_mode: None,
                        display_name: normalized_name,
                        custom_args: None,
                        source: Some(source),
                    },
                );
            }
        }
        guard.initialized = true;
    }

    /// 查询指定 `harness_id` 的显式已集成条目（未集成时返回 `None`）。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<HarnessPersistedEntry> {
        let trimmed = harness_id.trim();
        self.state
            .read()
            .ok()
            .and_then(|g| g.entries.get(trimmed).cloned())
    }

    /// 判断指定 `harness_id` 是否已集成在当前运行清单中。
    #[must_use]
    pub fn contains(&self, harness_id: &str) -> bool {
        let trimmed = harness_id.trim();
        self.state
            .read()
            .is_ok_and(|g| g.entries.contains_key(trimmed))
    }

    /// 读取指定 `harness_id` 当前有效配置（未显式登记时按默认启用返回）。
    #[must_use]
    pub fn get_or_default(&self, harness_id: &str) -> HarnessPersistedEntry {
        self.get(harness_id).unwrap_or_default()
    }

    /// 返回按稳定顺序排列的当前已集成 `harness_id`（优先遵循传入目录顺序，其余按字典序追加）。
    #[must_use]
    pub fn integrated_harness_ids_in_order(&self, preferred_order: &[String]) -> Vec<String> {
        let Ok(guard) = self.state.read() else {
            return Vec::new();
        };
        let mut ids = Vec::with_capacity(guard.entries.len());
        for preferred in preferred_order {
            if guard.entries.contains_key(preferred) && !ids.iter().any(|e| e == preferred) {
                ids.push(preferred.clone());
            }
        }
        for key in guard.entries.keys() {
            if !ids.iter().any(|existing| existing == key) {
                ids.push(key.clone());
            }
        }
        ids
    }

    /// 返回按稳定顺序排列的全部已集成 `harness_id`（[`Self::integrated_harness_ids_in_order`] 别名）。
    #[must_use]
    pub fn ordered_harness_ids_in_order(&self, preferred_order: &[String]) -> Vec<String> {
        self.integrated_harness_ids_in_order(preferred_order)
    }

    /// 校验并原子更新指定 Harness 运行配置（空登录环境快照版本）。
    ///
    /// # Errors
    ///
    /// `harness_id` 非法、路径含非法控制字符或属不可静态解析的 Windows `.cmd`/`.bat`/`.ps1`、
    /// 或参数/显示名非法时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 持久化写盘失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(feature = "test-support")]
    pub fn update(
        &self,
        params: &HarnessConfigUpdateParams,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
        self.apply_update(params, None, &empty_env)
            .map(|(entry, _)| entry)
    }

    /// 结合生效登录环境快照校验并原子更新指定 Harness 运行配置。
    ///
    /// # Errors
    ///
    /// 同 [`Self::update`]。
    #[cfg(feature = "test-support")]
    pub fn update_in_env(
        &self,
        params: &HarnessConfigUpdateParams,
        login_env: &LoginEnvSnapshot,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        self.apply_update(params, None, login_env)
            .map(|(entry, _)| entry)
    }

    /// 结合目标驱动真实能力声明校验并原子更新指定 Harness 运行配置（空登录环境快照版本）。
    ///
    /// # Errors
    ///
    /// 当 `default_permission_mode` 非空且不属于 `capabilities.permission_modes`、或路径/标识/参数非法时
    /// 返回 [`ContractErrorCategory::InvalidRequest`]；持久化写盘失败时返回
    /// [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(feature = "test-support")]
    pub fn update_with_capabilities(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: &HarnessCapabilities,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
        self.update_with_capabilities_in_env(params, capabilities, &empty_env)
    }

    /// 结合目标驱动真实能力声明与生效登录环境快照校验并原子更新指定 Harness 运行配置。
    ///
    /// # Errors
    ///
    /// 同 [`Self::update_with_capabilities`]。
    #[cfg(feature = "test-support")]
    pub fn update_with_capabilities_in_env(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: &HarnessCapabilities,
        login_env: &LoginEnvSnapshot,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        self.update_with_generation_in_env(params, capabilities, login_env)
            .map(|(entry, _)| entry)
    }

    pub(crate) fn update_with_generation_in_env(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: &HarnessCapabilities,
        login_env: &LoginEnvSnapshot,
    ) -> Result<(HarnessPersistedEntry, bool), ContractErrorCategory> {
        self.apply_update(params, Some(capabilities), login_env)
    }

    /// 按需移除指定 Harness 集成项并同步原子落盘（若原本存在则返回 `true`）。
    ///
    /// # Errors
    ///
    /// `harness_id` 非法时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 持久化写盘失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(feature = "test-support")]
    pub fn remove(&self, harness_id: &str) -> Result<bool, ContractErrorCategory> {
        self.remove_entry(harness_id)
            .map(|removed| removed.is_some())
    }

    pub(crate) fn remove_entry(
        &self,
        harness_id: &str,
    ) -> Result<Option<HarnessPersistedEntry>, ContractErrorCategory> {
        let valid_id = validate_harness_id(harness_id)?;
        let mut guard = self
            .state
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if !guard.entries.contains_key(&valid_id) {
            guard.initialized = true;
            return Ok(None);
        }
        let mut snapshot = guard.snapshot();
        let removed = snapshot.entries.remove(&valid_id);
        self.commit_snapshot(&mut guard, snapshot)?;
        Ok(removed)
    }

    pub(crate) fn integrate_builtin_default(
        &self,
        harness_id: &str,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        let id = validate_harness_id(harness_id)?;
        let mut guard = self
            .state
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if let Some(existing) = guard.entries.get(&id) {
            let existing = existing.clone();
            if !guard.persisted {
                let snapshot = guard.snapshot();
                self.commit_snapshot(&mut guard, snapshot)?;
            }
            return Ok(existing);
        }
        let entry = HarnessPersistedEntry {
            source: Some(HarnessIntegrationSource::BuiltinPlugin),
            ..HarnessPersistedEntry::default()
        };
        let mut snapshot = guard.snapshot();
        snapshot.entries.insert(id, entry.clone());
        self.commit_snapshot(&mut guard, snapshot)?;
        Ok(entry)
    }

    fn commit_snapshot(
        &self,
        state: &mut RuntimeStoreState,
        snapshot: PersistedHarnessConfigFile,
    ) -> Result<(), ContractErrorCategory> {
        if let Some(path) = &self.config_path {
            write_config_atomically(path, &snapshot)?;
        }
        state.entries = snapshot.entries;
        state.initialized = true;
        state.persisted = true;
        Ok(())
    }

    fn apply_update(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: Option<&HarnessCapabilities>,
        login_env: &LoginEnvSnapshot,
    ) -> Result<(HarnessPersistedEntry, bool), ContractErrorCategory> {
        let harness_id = validate_harness_id(&params.harness_id)?;
        let normalized_program = normalize_custom_program(params.custom_program.as_deref());
        if let Some(ref prog) = normalized_program {
            let _ = validate_configured_program_path_in_env(prog, login_env)?;
        }
        let normalized_permission_mode =
            normalize_default_permission_mode(params.default_permission_mode.as_deref());
        if let Some(caps) = capabilities {
            validate_default_permission_mode(normalized_permission_mode.as_deref(), caps)?;
        } else if let Some(ref mode_id) = normalized_permission_mode
            && (mode_id.contains('\0') || mode_id.contains('\n') || mode_id.contains('\r'))
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let next_custom_args = match params.custom_args.as_deref() {
            Some(args) => Some(validate_custom_args(args)?),
            None => None,
        };
        let has_display_name = params.display_name.is_some();
        let next_display_name = if has_display_name {
            normalize_display_name(params.display_name.as_deref())?
        } else {
            None
        };
        if matches!(params.source, Some(HarnessIntegrationSource::Unknown)) {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let mut guard = self
            .state
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let prev = guard.entries.get(&harness_id).cloned().unwrap_or_default();
        let args_changed = next_custom_args
            .as_ref()
            .is_some_and(|args| Some(args) != prev.custom_args.as_ref());
        let generation_changed = prev.custom_program != normalized_program
            || args_changed
            || (prev.enabled && !params.enabled);
        let entry = HarnessPersistedEntry {
            enabled: params.enabled,
            custom_program: normalized_program,
            default_permission_mode: normalized_permission_mode,
            display_name: if has_display_name {
                next_display_name
            } else {
                prev.display_name
            },
            custom_args: next_custom_args.or(prev.custom_args),
            source: params.source.or(prev.source),
        };
        let mut snapshot = guard.snapshot();
        snapshot.entries.insert(harness_id, entry.clone());
        self.commit_snapshot(&mut guard, snapshot)?;
        Ok((entry, generation_changed))
    }
}

fn write_config_atomically(
    path: &Path,
    file_data: &PersistedHarnessConfigFile,
) -> Result<(), ContractErrorCategory> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    }
    let encoded = serde_json::to_vec_pretty(file_data)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let seq = TEMP_CONFIG_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{HARNESS_CONFIG_FILE_NAME}.tmp.{}.{seq}",
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut f = std::fs::File::create(&tmp_path)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        f.write_all(&encoded)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        f.sync_all()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    }
    if std::fs::rename(&tmp_path, path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ContractErrorCategory::InternalUnavailable);
    }
    Ok(())
}

type SingleflightInFlightMap<K, V> =
    HashMap<K, watch::Receiver<Option<Result<V, ContractErrorCategory>>>>;

/// 异步只读 Singleflight 合并器（同键并发只拉起 1 次底层探测，Leader 失败/取消自动唤醒全部 Follower）。
pub struct SingleflightGroup<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    in_flight: Arc<Mutex<SingleflightInFlightMap<K, V>>>,
}

impl<K, V> Default for SingleflightGroup<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> SingleflightGroup<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    /// 构造新的 Singleflight 分组。
    #[must_use]
    pub fn new() -> Self {
        Self {
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 抢占成为 Leader 或订阅已有在途任务的广播结果。
    pub fn enter(&self, key: K) -> SingleflightRole<K, V> {
        let Ok(mut map) = self.in_flight.lock() else {
            let (tx, rx) = watch::channel(Some(Err(ContractErrorCategory::InternalUnavailable)));
            let _ = tx;
            return SingleflightRole::Follower(rx);
        };
        if let Some(existing_rx) = map.get(&key) {
            return SingleflightRole::Follower(existing_rx.clone());
        }
        let (tx, rx) = watch::channel(None);
        map.insert(key.clone(), rx);
        SingleflightRole::Leader(SingleflightLeaderGuard {
            in_flight: Arc::clone(&self.in_flight),
            key,
            tx,
            completed: false,
        })
    }
}

/// Singleflight 进入角色。
pub enum SingleflightRole<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    /// 当前调用成为 Leader，负责执行底层操作并在完成或取消时广播结果。
    Leader(SingleflightLeaderGuard<K, V>),
    /// 复用到同键在途任务的结果接收端。
    Follower(watch::Receiver<Option<Result<V, ContractErrorCategory>>>),
}

/// Leader RAII 守卫：即使提前被取消或 panic 也能确保清理槽位并唤醒全部等待方。
pub struct SingleflightLeaderGuard<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    in_flight: Arc<Mutex<SingleflightInFlightMap<K, V>>>,
    key: K,
    tx: watch::Sender<Option<Result<V, ContractErrorCategory>>>,
    completed: bool,
}

impl<K, V> SingleflightLeaderGuard<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    /// 移出槽位并向全部等待方广播最终结果。
    ///
    /// # Errors
    ///
    /// 若写入者传入 `Err`，则原样广播并透传该 [`ContractErrorCategory`]。
    pub fn finish(
        mut self,
        result: Result<V, ContractErrorCategory>,
    ) -> Result<V, ContractErrorCategory> {
        self.completed = true;
        if let Ok(mut map) = self.in_flight.lock() {
            map.remove(&self.key);
        }
        let _ = self.tx.send(Some(result.clone()));
        result
    }
}

impl<K, V> Drop for SingleflightLeaderGuard<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    fn drop(&mut self) {
        if !self.completed {
            if let Ok(mut map) = self.in_flight.lock() {
                map.remove(&self.key);
            }
            let _ = self
                .tx
                .send(Some(Err(ContractErrorCategory::InternalUnavailable)));
        }
    }
}

/// Follower 等待结果（带停机取消保护）。
///
/// # Errors
///
/// 发送端异常关闭或宿主停机取消时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub async fn await_singleflight_follower<V: Clone>(
    mut rx: watch::Receiver<Option<Result<V, ContractErrorCategory>>>,
    shutdown: &CancellationToken,
) -> Result<V, ContractErrorCategory> {
    loop {
        if let Some(res) = rx.borrow_and_update().clone() {
            return res;
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err(ContractErrorCategory::InternalUnavailable),
            changed = rx.changed() => {
                if changed.is_err() {
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
            }
        }
    }
}

/// 将协议中立的下行风控/鉴权提示映射为单次返回的公开 [`ContractErrorCategory`]（零跨会话锁死）。
#[must_use]
#[cfg(feature = "test-support")]
pub const fn map_error_hint_to_category(hint: DriverErrorHint) -> Option<ContractErrorCategory> {
    match hint {
        DriverErrorHint::AuthInvalid => Some(ContractErrorCategory::HarnessAuthRequired),
        DriverErrorHint::PolicyRestricted => Some(ContractErrorCategory::HarnessTosRestricted),
        DriverErrorHint::RateLimited | DriverErrorHint::QuotaExceeded => {
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        }
        DriverErrorHint::None => None,
    }
}

/// 返回针对单次风控或鉴权提示的安全白名单说明文案（严禁包含原始错误正文或秘文）。
#[must_use]
#[cfg(feature = "test-support")]
pub const fn safe_error_hint_notice(hint: DriverErrorHint) -> Option<&'static str> {
    match hint {
        DriverErrorHint::AuthInvalid => {
            Some("检测到未认证错误 (401)，请确认本机官方 CLI 已完成登录认证")
        }
        DriverErrorHint::PolicyRestricted => Some("检测到条款或账号限制 (403/ToS)，请核查账号状态"),
        DriverErrorHint::RateLimited => Some("检测到速率受限 (429)，请稍后重试"),
        DriverErrorHint::QuotaExceeded => Some("检测到配额或额度耗尽，请核查账户状态"),
        DriverErrorHint::None => None,
    }
}

/// 组装对外暴露的 [`HarnessRuntimeConfigItem`]。
#[must_use]
#[cfg(feature = "test-support")]
pub fn build_runtime_config_item(
    harness_id: &str,
    entry: &HarnessPersistedEntry,
    detected_program: Option<String>,
    capabilities: HarnessCapabilities,
) -> HarnessRuntimeConfigItem {
    build_runtime_config_item_with_meta(
        harness_id,
        entry,
        detected_program,
        capabilities,
        None,
        None,
        true,
    )
}

/// 组装带声明式按需集成元数据与可移除标志的 [`HarnessRuntimeConfigItem`]。
#[must_use]
pub fn build_runtime_config_item_with_meta(
    harness_id: &str,
    entry: &HarnessPersistedEntry,
    detected_program: Option<String>,
    capabilities: HarnessCapabilities,
    fallback_display_name: Option<&str>,
    trusted_source: Option<HarnessIntegrationSource>,
    removable: bool,
) -> HarnessRuntimeConfigItem {
    let display_name = entry
        .display_name
        .clone()
        .or_else(|| fallback_display_name.map(str::to_owned));
    let source = trusted_source.or(entry.source);
    HarnessRuntimeConfigItem {
        harness_id: harness_id.to_owned(),
        enabled: entry.enabled,
        custom_program: entry.custom_program.clone(),
        detected_program,
        default_permission_mode: entry.default_permission_mode.clone(),
        capabilities,
        display_name,
        custom_args: entry.custom_args.clone().unwrap_or_default(),
        source,
        removable,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn legacy_default_integration_preserves_explicit_config_in_both_commit_orders() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for default_first in [true, false] {
            let dir = std::env::temp_dir().join(format!(
                "auri-legacy-catalog-{}-{nonce}-{default_first}",
                std::process::id()
            ));
            let store = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
            if default_first {
                let default = store.integrate_builtin_default("agy").unwrap();
                assert!(default.custom_args.is_none());
            }
            let explicit = store
                .update(&HarnessConfigUpdateParams {
                    harness_id: "agy".to_owned(),
                    enabled: false,
                    custom_program: None,
                    default_permission_mode: None,
                    display_name: Some("Explicit".to_owned()),
                    custom_args: Some(vec!["acp".to_owned(), "--configured".to_owned()]),
                    source: Some(HarnessIntegrationSource::BuiltinPlugin),
                })
                .unwrap();
            assert_eq!(store.integrate_builtin_default("agy"), Ok(explicit.clone()));
            drop(store);
            assert_eq!(
                HarnessRuntimeStore::load_for_data_dir(&dir)
                    .expect("valid configuration")
                    .get("agy"),
                Some(explicit)
            );
            std::fs::remove_file(dir.join(HARNESS_CONFIG_FILE_NAME)).unwrap();
            std::fs::remove_dir(dir).unwrap();
        }
    }

    #[test]
    fn runtime_store_persists_only_enabled_and_custom_program_and_reads_legacy_json() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "auriga-guardrails-store-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));

        // 先写入含旧版残留并发字段的配置文件，验证无缝兼容读取与更新后瘦身。
        let legacy_json = r#"{
  "version": 1,
  "globalMaxConcurrentProcesses": 16,
  "entries": {
    "codex": { "enabled": true, "customProgram": "/opt/codex", "maxConcurrentProcesses": 6 },
    "agy": { "enabled": false, "maxConcurrentProcesses": 2 }
  },
  "explicitLimits": { "codex": 6 }
}"#;
        std::fs::write(dir.join(HARNESS_CONFIG_FILE_NAME), legacy_json)
            .unwrap_or_else(|e| panic!("{e}"));

        let store = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
        assert_eq!(
            store.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: None,
                ..HarnessPersistedEntry::default()
            }
        );
        assert!(!store.get_or_default("agy").enabled);

        let updated = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: false,
                custom_program: Some("   ".to_owned()),
                default_permission_mode: Some("  ".to_owned()),
                display_name: None,
                custom_args: None,
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!updated.enabled);
        assert_eq!(updated.custom_program, None);
        assert_eq!(updated.default_permission_mode, None);

        // 更新写盘后不得再输出已废弃并发字段。
        let persisted_raw = std::fs::read_to_string(dir.join(HARNESS_CONFIG_FILE_NAME))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!persisted_raw.contains("maxConcurrentProcesses"));
        assert!(!persisted_raw.contains("globalMaxConcurrentProcesses"));
        assert!(!persisted_raw.contains("explicitLimits"));

        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
        assert_eq!(reloaded.get_or_default("agy"), updated);
        assert_eq!(
            reloaded.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: None,
                ..HarnessPersistedEntry::default()
            }
        );

        // Windows 下校验一致拒斥 .cmd / .bat；非 Windows 测试后缀辅助。
        assert!(is_windows_batch_extension(Path::new("C:/tools/agy.CMD")));
        assert!(is_windows_batch_extension(Path::new("C:/tools/agy.bat")));
        #[cfg(windows)]
        {
            assert_eq!(
                store
                    .update(&HarnessConfigUpdateParams {
                        harness_id: "agy".to_owned(),
                        enabled: true,
                        custom_program: Some("C:\\tools\\agy.cmd".to_owned()),
                        default_permission_mode: None,
                        display_name: None,
                        custom_args: None,
                        source: None,
                    })
                    .err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
            assert_eq!(
                filter_detected_binary_path(Some(PathBuf::from("C:\\tools\\agy.bat"))),
                None
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_store_validates_and_persists_default_permission_mode() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "auriga-guardrails-perm-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let store = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");

        let params = |id: &str, prog: Option<&str>, perm: Option<&str>| HarnessConfigUpdateParams {
            harness_id: id.to_owned(),
            enabled: true,
            custom_program: prog.map(str::to_owned),
            default_permission_mode: perm.map(str::to_owned),
            display_name: None,
            custom_args: None,
            source: None,
        };
        let mode = |id: &str| auriga_protocol::HarnessPermissionModeWire {
            id: id.to_owned(),
            label: id.to_owned(),
            description: None,
            dangerous: false,
        };
        let codex_caps = HarnessCapabilities {
            permission_modes: vec![mode("read-only"), mode("workspace-write")],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        };

        let codex_updated = store
            .update_with_capabilities(
                &params("codex", Some("/opt/codex"), Some(" read-only ")),
                &codex_caps,
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            codex_updated.default_permission_mode.as_deref(),
            Some("read-only")
        );

        assert_eq!(
            store
                .update_with_capabilities(
                    &params("codex", Some("/opt/codex"), Some("accept_edits")),
                    &codex_caps
                )
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            store
                .get_or_default("codex")
                .default_permission_mode
                .as_deref(),
            Some("read-only")
        );

        let pi_caps = HarnessCapabilities::default();
        assert_eq!(
            store
                .update_with_capabilities(&params("pi", None, Some("read-only")), &pi_caps)
                .err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            store
                .update_with_capabilities(&params("pi", None, None), &pi_caps)
                .unwrap_or_else(|e| panic!("{e:?}"))
                .default_permission_mode,
            None
        );

        let persisted_raw = std::fs::read_to_string(dir.join(HARNESS_CONFIG_FILE_NAME))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(persisted_raw.contains("\"defaultPermissionMode\": \"read-only\""));

        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
        assert_eq!(
            reloaded.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: Some("read-only".to_owned()),
                ..HarnessPersistedEntry::default()
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn declarative_validation_cold_start_discovery_and_remove_preserve_invariants() {
        // 1) harness_id 防注入与长度校验
        assert_eq!(validate_harness_id(" my-acp_1 "), Ok("my-acp_1".to_owned()));
        for bad in [
            "",
            "   ",
            "-leading-dash",
            "_leading_under",
            "UpperCase",
            "../escape",
            "a/b",
            "a\\b",
            "id with space",
            "id;rm",
            "id\0null",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert_eq!(
                validate_harness_id(bad),
                Err(ContractErrorCategory::InvalidRequest),
                "必须拒绝非法 harness_id: {bad:?}"
            );
        }

        // 2) custom_args 与 display_name 防控制字符与上限校验
        assert_eq!(
            validate_custom_args(&["--acp".to_owned(), "--stdio".to_owned()]),
            Ok(vec!["--acp".to_owned(), "--stdio".to_owned()])
        );
        assert_eq!(
            validate_custom_args(&["bad\narg".to_owned()]),
            Err(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            normalize_display_name(Some("  Claude ACP  ")),
            Ok(Some("Claude ACP".to_owned()))
        );
        assert_eq!(normalize_display_name(Some("   ")), Ok(None));
        assert_eq!(
            normalize_display_name(Some("bad\rname")),
            Err(ContractErrorCategory::InvalidRequest)
        );

        // 3) 冷启动按需自动发现：仅接入探针命中项，未安装项不塞入，且支持移除持久化
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "auriga-guardrails-cold-start-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let store = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
        assert!(!store.is_initialized());
        assert!(store.integrated_harness_ids_in_order(&[]).is_empty());

        let candidates = vec!["codex".to_owned(), "pi".to_owned(), "agy".to_owned()];
        store.ensure_cold_start_discovered(&candidates, |id| {
            (id == "codex").then(|| {
                (
                    Some("Codex".to_owned()),
                    HarnessIntegrationSource::BuiltinPlugin,
                )
            })
        });
        assert!(store.is_initialized());
        assert_eq!(
            store.integrated_harness_ids_in_order(&candidates),
            vec!["codex".to_owned()]
        );
        // 二次调用不得覆写或重复注入
        store.ensure_cold_start_discovered(&candidates, |id| {
            Some((
                Some(id.to_owned()),
                HarnessIntegrationSource::DeclarativeAcp,
            ))
        });
        assert_eq!(
            store.integrated_harness_ids_in_order(&candidates),
            vec!["codex".to_owned()]
        );

        // 4) 热添加声明式驱动 + 保留未改 custom_args + 移除
        let added = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "claude-acp".to_owned(),
                enabled: true,
                custom_program: Some("/usr/local/bin/claude-acp".to_owned()),
                default_permission_mode: None,
                display_name: Some("Claude ACP".to_owned()),
                custom_args: Some(vec!["--acp".to_owned()]),
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            added.custom_args.as_deref(),
            Some(&["--acp".to_owned()][..])
        );
        assert_eq!(added.display_name.as_deref(), Some("Claude ACP"));
        assert_eq!(added.source, Some(HarnessIntegrationSource::DeclarativeAcp));

        // 仅切换开关且未传 custom_args(None) 时保留既有 custom_args 与 display_name
        let toggled = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "claude-acp".to_owned(),
                enabled: false,
                custom_program: Some("/usr/local/bin/claude-acp".to_owned()),
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            toggled.custom_args.as_deref(),
            Some(&["--acp".to_owned()][..])
        );
        assert_eq!(toggled.display_name.as_deref(), Some("Claude ACP"));
        assert_eq!(
            toggled.source,
            Some(HarnessIntegrationSource::DeclarativeAcp)
        );

        assert_eq!(store.remove("claude-acp"), Ok(true));
        assert!(!store.contains("claude-acp"));
        assert_eq!(store.remove("claude-acp"), Ok(false));

        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir).expect("valid configuration");
        assert!(reloaded.is_initialized());
        assert!(!reloaded.contains("claude-acp"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn singleflight_drop_guard_unblocks_followers_and_risk_signal_maps_cleanly() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("{e}"));
        rt.block_on(async {
            let group: SingleflightGroup<String, String> = SingleflightGroup::new();
            let cancel = CancellationToken::new();
            let leader = match group.enter("k1".to_owned()) {
                SingleflightRole::Leader(g) => g,
                SingleflightRole::Follower(_) => unreachable!(),
            };
            let follower_rx = match group.enter("k1".to_owned()) {
                SingleflightRole::Follower(rx) => rx,
                SingleflightRole::Leader(_) => unreachable!(),
            };
            drop(leader);
            let res = await_singleflight_follower(follower_rx, &cancel).await;
            assert_eq!(res.err(), Some(ContractErrorCategory::InternalUnavailable));
            assert!(matches!(
                group.enter("k1".to_owned()),
                SingleflightRole::Leader(_)
            ));
        });

        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::AuthInvalid),
            Some(ContractErrorCategory::HarnessAuthRequired)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::PolicyRestricted),
            Some(ContractErrorCategory::HarnessTosRestricted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::RateLimited),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(
            map_error_hint_to_category(DriverErrorHint::QuotaExceeded),
            Some(ContractErrorCategory::HarnessQuotaExhausted)
        );
        assert_eq!(map_error_hint_to_category(DriverErrorHint::None), None);
        assert!(
            safe_error_hint_notice(DriverErrorHint::PolicyRestricted)
                .is_some_and(|s| s.contains("403/ToS"))
        );
        let rate_notice =
            safe_error_hint_notice(DriverErrorHint::RateLimited).expect("rate limit notice");
        let quota_notice =
            safe_error_hint_notice(DriverErrorHint::QuotaExceeded).expect("quota notice");
        assert_ne!(rate_notice, quota_notice);
        assert!(rate_notice.contains("速率") && rate_notice.contains("稍后重试"));
        assert!(quota_notice.contains("配额") && quota_notice.contains("核查账户"));
        assert_eq!(safe_error_hint_notice(DriverErrorHint::None), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_guardrails_accept_valid_npm_cmd_shim_and_reject_malformed_or_forbidden_scripts() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-guardrails-cmd-shim-{}-{stamp}",
            std::process::id()
        ));
        let npm_dir = root.join("npm global");
        let node_dir = root.join("nodejs");
        let entry_js = npm_dir.join("node_modules/pi/cli.js");
        let valid_cmd = npm_dir.join("pi.cmd");
        let bad_cmd = npm_dir.join("evil.cmd");
        let bad_bat = npm_dir.join("evil.bat");
        let bad_ps1 = npm_dir.join("evil.ps1");
        let node_exe = node_dir.join("node.exe");

        std::fs::create_dir_all(entry_js.parent().unwrap_or(&npm_dir))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(&node_dir).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&entry_js, b"console.log(1);").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&node_exe, b"node").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(
            &valid_cmd,
            "@ECHO off\r\nSETLOCAL\r\nSET \"dp0=%~dp0\"\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\"%_prog%\" \"%dp0%\\node_modules\\pi\\cli.js\" %*\r\nENDLOCAL\r\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_cmd, b"@echo off\necho evil\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_bat, b"@echo off\nexit /b 0\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_ps1, b"node cli.js").unwrap_or_else(|e| panic!("{e}"));

        let login_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            std::env::join_paths([&npm_dir, &node_dir])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned(),
        )]));

        assert_eq!(
            validate_configured_program_path_in_env(&valid_cmd.to_string_lossy(), &login_env),
            Ok(valid_cmd.clone())
        );
        assert_eq!(
            filter_detected_binary_path_in_env(Some(valid_cmd.clone()), &login_env),
            Some(valid_cmd)
        );

        for invalid in [
            bad_cmd.to_string_lossy().into_owned(),
            bad_bat.to_string_lossy().into_owned(),
            bad_ps1.to_string_lossy().into_owned(),
            format!("{}.", npm_dir.join("pi.cmd").display()),
            format!("{}:stream", node_exe.display()),
        ] {
            assert_eq!(
                validate_configured_program_path_in_env(&invalid, &login_env),
                Err(ContractErrorCategory::InvalidRequest),
                "必须拒绝非法显式路径：{invalid}"
            );
            assert_eq!(
                filter_detected_binary_path_in_env(Some(PathBuf::from(&invalid)), &login_env),
                None,
                "必须过滤非法探测路径：{invalid}"
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
