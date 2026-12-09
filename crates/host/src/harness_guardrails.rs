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

use auriga_contract::{
    ContractErrorCategory, HarnessCapabilities, HarnessConfigUpdateParams, HarnessRuntimeConfigItem,
};
use auriga_harness_driver::AcpRiskSignal;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// 内置已知 Harness 标识顺序列表。
pub const BUILTIN_HARNESS_IDS: &[&str] = &["codex", "pi", "agy"];

/// 本地 Harness 运行配置文件名（位于宿主 `data_dir` 下，不进入跨机 `control.db` 备份）。
pub const HARNESS_CONFIG_FILE_NAME: &str = "harness-config.json";

static TEMP_CONFIG_SEQ: AtomicU64 = AtomicU64::new(1);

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
pub fn is_windows_batch_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

/// 在严格无 Shell 红线下校验显式配置的可执行路径（Windows 拒斥 `.cmd`/`.bat` 及控制字符）。
///
/// # Errors
///
/// 路径包含控制字符或属于 Windows `.cmd`/`.bat` 批处理包装脚本时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_configured_program_path(raw: &str) -> Result<PathBuf, ContractErrorCategory> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let path = PathBuf::from(trimmed);
    #[cfg(windows)]
    if is_windows_batch_extension(&path) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(path)
}

/// 过滤自动探测命中的路径（Windows 下过滤 `.cmd`/`.bat` 确保 `doctor` 与无 Shell 原语一致）。
#[must_use]
pub fn filter_detected_binary_path(candidate: Option<PathBuf>) -> Option<PathBuf> {
    let path = candidate?;
    #[cfg(windows)]
    if is_windows_batch_extension(&path) {
        return None;
    }
    Some(path)
}

/// 单个 Harness 的本地持久化运行配置（包含 `enabled`、`customProgram` 与 `defaultPermissionMode`）。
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
        }
    }
}

impl HarnessPersistedEntry {
    /// 构建指定 `harness_id` 的默认运行配置。
    #[must_use]
    pub fn default_for(_harness_id: &str) -> Self {
        Self::default()
    }

    fn normalized(mut self) -> Self {
        self.custom_program = normalize_custom_program(self.custom_program.as_deref());
        self.default_permission_mode =
            normalize_default_permission_mode(self.default_permission_mode.as_deref());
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
}

impl RuntimeStoreState {
    fn snapshot(&self) -> PersistedHarnessConfigFile {
        PersistedHarnessConfigFile {
            version: 1,
            entries: self.entries.clone(),
        }
    }
}

/// 本地 Harness 配置持久化与内存快照存储（仅存非敏感启用开关与自定义路径）。
pub struct HarnessRuntimeStore {
    config_path: Option<PathBuf>,
    state: RwLock<RuntimeStoreState>,
}

impl HarnessRuntimeStore {
    /// 构建纯内存默认存储（无 `data_dir` 时供测试复用）。
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            config_path: None,
            state: RwLock::new(RuntimeStoreState {
                entries: default_entries_map(),
            }),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（兼容忽略旧版残留的并发上限字段）。
    #[must_use]
    pub fn load_for_data_dir(data_dir: &Path) -> Self {
        let path = data_dir.join(HARNESS_CONFIG_FILE_NAME);
        let mut entries = default_entries_map();
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<PersistedHarnessConfigFile>(&raw)
        {
            for (id, item) in parsed.entries {
                if id.trim().is_empty() {
                    continue;
                }
                entries.insert(id, item.normalized());
            }
        }
        Self {
            config_path: Some(path),
            state: RwLock::new(RuntimeStoreState { entries }),
        }
    }

    /// 读取指定 `harness_id` 当前有效配置（未显式登记时按默认启用返回）。
    #[must_use]
    pub fn get_or_default(&self, harness_id: &str) -> HarnessPersistedEntry {
        self.state
            .read()
            .ok()
            .and_then(|g| g.entries.get(harness_id).cloned())
            .unwrap_or_default()
    }

    /// 返回按稳定顺序排列的全部已知 `harness_id`（内置在前、自定义在后）。
    #[must_use]
    pub fn ordered_harness_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = BUILTIN_HARNESS_IDS
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        if let Ok(guard) = self.state.read() {
            for k in guard.entries.keys() {
                if !ids.iter().any(|existing| existing == k) {
                    ids.push(k.clone());
                }
            }
        }
        ids
    }

    /// 校验并原子更新指定 Harness 运行配置（持久化 `{ enabled, customProgram, defaultPermissionMode }`）。
    ///
    /// # Errors
    ///
    /// `harness_id` 为空、路径含非法控制字符或属 Windows `.cmd`/`.bat`、或 `default_permission_mode` 含控制字符时
    /// 返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 持久化写盘失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn update(
        &self,
        params: &HarnessConfigUpdateParams,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        self.apply_update(params, None)
    }

    /// 结合目标驱动真实能力声明校验并原子更新指定 Harness 运行配置。
    ///
    /// # Errors
    ///
    /// 当 `default_permission_mode` 非空且不属于 `capabilities.permission_modes`、或路径/标识非法时
    /// 返回 [`ContractErrorCategory::InvalidRequest`]；持久化写盘失败时返回
    /// [`ContractErrorCategory::InternalUnavailable`]。
    pub fn update_with_capabilities(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: &HarnessCapabilities,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        self.apply_update(params, Some(capabilities))
    }

    fn apply_update(
        &self,
        params: &HarnessConfigUpdateParams,
        capabilities: Option<&HarnessCapabilities>,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        let harness_id = params.harness_id.trim();
        if harness_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let normalized_program = normalize_custom_program(params.custom_program.as_deref());
        if let Some(ref prog) = normalized_program {
            let _ = validate_configured_program_path(prog)?;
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
        let (entry, snapshot) = {
            let mut guard = self
                .state
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let entry = HarnessPersistedEntry {
                enabled: params.enabled,
                custom_program: normalized_program,
                default_permission_mode: normalized_permission_mode,
            };
            guard.entries.insert(harness_id.to_owned(), entry.clone());
            (entry, guard.snapshot())
        };

        if let Some(ref path) = self.config_path {
            write_config_atomically(path, &snapshot)?;
        }
        Ok(entry)
    }
}

fn default_entries_map() -> BTreeMap<String, HarnessPersistedEntry> {
    let mut map = BTreeMap::new();
    for &id in BUILTIN_HARNESS_IDS {
        map.insert(id.to_owned(), HarnessPersistedEntry::default_for(id));
    }
    map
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

/// 将下行风控/鉴权信号映射为单次返回的公开 [`ContractErrorCategory`]（零跨会话锁死）。
#[must_use]
pub const fn map_risk_signal_to_category(signal: AcpRiskSignal) -> ContractErrorCategory {
    match signal {
        AcpRiskSignal::AuthRequired => ContractErrorCategory::HarnessAuthRequired,
        AcpRiskSignal::TosRestricted => ContractErrorCategory::HarnessTosRestricted,
        AcpRiskSignal::QuotaExhausted => ContractErrorCategory::HarnessQuotaExhausted,
    }
}

/// 返回针对单次风控或鉴权信号的安全白名单说明文案（严禁包含原始错误正文或秘文）。
#[must_use]
pub const fn safe_risk_notice(signal: AcpRiskSignal) -> &'static str {
    match signal {
        AcpRiskSignal::AuthRequired => "检测到未认证错误 (401)，请确认本机官方 CLI 已完成登录认证",
        AcpRiskSignal::TosRestricted => "检测到条款或账号限制 (403/ToS)，请核查账号状态",
        AcpRiskSignal::QuotaExhausted => "检测到配额或速率限制 (429)，请稍后重试",
    }
}

/// 组装对外暴露的 [`HarnessRuntimeConfigItem`]。
#[must_use]
pub fn build_runtime_config_item(
    harness_id: &str,
    entry: &HarnessPersistedEntry,
    detected_program: Option<String>,
    capabilities: HarnessCapabilities,
) -> HarnessRuntimeConfigItem {
    HarnessRuntimeConfigItem {
        harness_id: harness_id.to_owned(),
        enabled: entry.enabled,
        custom_program: entry.custom_program.clone(),
        detected_program,
        default_permission_mode: entry.default_permission_mode.clone(),
        capabilities,
        display_name: None,
        custom_args: Vec::new(),
        source: None,
        removable: false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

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

        let store = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(
            store.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: None,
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

        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(reloaded.get_or_default("agy"), updated);
        assert_eq!(
            reloaded.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: None,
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
        let store = HarnessRuntimeStore::load_for_data_dir(&dir);

        let params = |id: &str, prog: Option<&str>, perm: Option<&str>| HarnessConfigUpdateParams {
            harness_id: id.to_owned(),
            enabled: true,
            custom_program: prog.map(str::to_owned),
            default_permission_mode: perm.map(str::to_owned),
            display_name: None,
            custom_args: None,
            source: None,
        };
        let mode = |id: &str| auriga_contract::HarnessPermissionModeWire {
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

        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(
            reloaded.get_or_default("codex"),
            HarnessPersistedEntry {
                enabled: true,
                custom_program: Some("/opt/codex".to_owned()),
                default_permission_mode: Some("read-only".to_owned()),
            }
        );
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
            map_risk_signal_to_category(AcpRiskSignal::AuthRequired),
            ContractErrorCategory::HarnessAuthRequired
        );
        assert_eq!(
            map_risk_signal_to_category(AcpRiskSignal::TosRestricted),
            ContractErrorCategory::HarnessTosRestricted
        );
        assert_eq!(
            map_risk_signal_to_category(AcpRiskSignal::QuotaExhausted),
            ContractErrorCategory::HarnessQuotaExhausted
        );
        assert!(safe_risk_notice(AcpRiskSignal::TosRestricted).contains("403/ToS"));
    }
}
