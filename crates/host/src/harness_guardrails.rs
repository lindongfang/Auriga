//! 下行 ACP Harness 防封号风控护栏引擎（全局并发进程池、只读 Singleflight、快速熔断与合规配置）。
//!
//! 严格遵守 Google Antigravity (`agy`) BYO-CLI 合规边界与 Auriga 安全红线：
//! - 零凭证触碰：绝不读取、解析、缓存或持久化 `~/.config/antigravity` / `~/.gemini/antigravity-cli` 等认证目录；
//! - 严禁多账号池化轮询：每个 `harness_id` 仅保留单一可执行配置；
//! - 节点级全局并发进程池默认 `8`、受控范围 `1..=16`，内部对 `agy` 始终叠加防封号硬上限 `<= min(global, 3)`；
//! - 熔断细节与错误响应严格使用归一化白名单安全文案，零自由文本与秘文泄漏。

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::Hash;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    ContractErrorCategory, DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES, HarnessCapabilities,
    HarnessCircuitReasonWire, HarnessCircuitStateWire, HarnessConfigUpdateParams,
    HarnessDeploymentAdvisoryWire, HarnessRuntimeConfigItem, MAX_GLOBAL_MAX_CONCURRENT_PROCESSES,
    MIN_GLOBAL_MAX_CONCURRENT_PROCESSES,
};
use auriga_harness_driver::AcpRiskSignal;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

/// 内置已知 Harness 标识顺序列表。
pub const BUILTIN_HARNESS_IDS: &[&str] = &["codex", "pi", "agy"];

/// 本地 Harness 运行配置文件名（位于宿主 `data_dir` 下，不进入跨机 `control.db` 备份）。
pub const HARNESS_CONFIG_FILE_NAME: &str = "harness-config.json";

/// `agy` 默认展示并发受管 ACP 子进程数。
pub const AGY_DEFAULT_MAX_CONCURRENT: u32 = 2;
/// `agy` 允许配置的并发进程最小上限。
pub const AGY_MIN_CONCURRENT: u32 = 1;
/// `agy` 允许配置的并发进程硬上限（防封号 Clause 6c）。
pub const AGY_MAX_CONCURRENT: u32 = 3;

/// 通用 Harness 默认最大并发进程数（对齐节点级全局并发池默认值 `8`）。
pub const GENERAL_DEFAULT_MAX_CONCURRENT: u32 = DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES;
/// 通用 Harness 最小并发上限。
pub const GENERAL_MIN_CONCURRENT: u32 = MIN_GLOBAL_MAX_CONCURRENT_PROCESSES;
/// 通用 Harness 最大并发上限。
pub const GENERAL_MAX_CONCURRENT: u32 = MAX_GLOBAL_MAX_CONCURRENT_PROCESSES;

static TEMP_CONFIG_SEQ: AtomicU64 = AtomicU64::new(1);

/// 将请求或加载的全局并发上限钳制到合法区间 `1..=16`。
#[must_use]
pub fn clamp_global_concurrency_limit(requested: u32) -> u32 {
    requested.clamp(
        MIN_GLOBAL_MAX_CONCURRENT_PROCESSES,
        MAX_GLOBAL_MAX_CONCURRENT_PROCESSES,
    )
}

/// 严格校验 `host_concurrency_update` 传入的全局并发上限是否在 `1..=16` 内。
///
/// # Errors
///
/// 越界时返回 [`ContractErrorCategory::InvalidRequest`]。
pub const fn validate_global_concurrency_limit(
    requested: u32,
) -> Result<u32, ContractErrorCategory> {
    if requested < MIN_GLOBAL_MAX_CONCURRENT_PROCESSES
        || requested > MAX_GLOBAL_MAX_CONCURRENT_PROCESSES
    {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(requested)
}

/// 计算指定全局池上限下 `agy` 的隐式防封号硬上限 `min(global_limit, AGY_MAX_CONCURRENT)`。
#[must_use]
pub fn effective_agy_concurrency_cap(global_limit: u32) -> u32 {
    clamp_global_concurrency_limit(global_limit).min(AGY_MAX_CONCURRENT)
}

/// 返回指定 `harness_id` 的并发上限 `(default, min, max)` 边界。
#[must_use]
pub fn concurrency_bounds_for(harness_id: &str) -> (u32, u32, u32) {
    if harness_id == "agy" {
        (
            AGY_DEFAULT_MAX_CONCURRENT,
            AGY_MIN_CONCURRENT,
            AGY_MAX_CONCURRENT,
        )
    } else {
        (
            GENERAL_DEFAULT_MAX_CONCURRENT,
            GENERAL_MIN_CONCURRENT,
            GENERAL_MAX_CONCURRENT,
        )
    }
}

/// 按 `harness_id` 强钳制并发上限。
#[must_use]
pub fn clamp_concurrency_limit(harness_id: &str, requested: u32) -> u32 {
    let (_, min, max) = concurrency_bounds_for(harness_id);
    requested.clamp(min, max)
}

/// 归一化可选自定义路径（`Some("")` 或纯空白统一收口为 `None`）。
#[must_use]
pub fn normalize_custom_program(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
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

/// 过滤自动探测命中的路径（Windows 下过滤 `.cmd`/`.bat` 确保 `doctor` 与 `CreateProcessW` 一致）。
#[must_use]
pub fn filter_detected_binary_path(candidate: Option<PathBuf>) -> Option<PathBuf> {
    let path = candidate?;
    #[cfg(windows)]
    if is_windows_batch_extension(&path) {
        return None;
    }
    Some(path)
}

/// 单个 Harness 的本地持久化运行配置。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessPersistedEntry {
    /// 是否允许启动该 Harness。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 管理员显式指定的原生可执行文件路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 该 Harness 允许的节点级最大并发 ACP 子进程数。
    pub max_concurrent_processes: u32,
}

const fn default_true() -> bool {
    true
}

impl HarnessPersistedEntry {
    /// 构建指定 `harness_id` 的默认运行配置。
    #[must_use]
    pub fn default_for(harness_id: &str) -> Self {
        let (default_limit, _, _) = concurrency_bounds_for(harness_id);
        Self {
            enabled: true,
            custom_program: None,
            max_concurrent_processes: default_limit,
        }
    }

    fn normalized(mut self, harness_id: &str) -> Self {
        self.custom_program = normalize_custom_program(self.custom_program.as_deref());
        self.max_concurrent_processes =
            clamp_concurrency_limit(harness_id, self.max_concurrent_processes);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedHarnessConfigFile {
    #[serde(default = "default_config_version")]
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global_max_concurrent_processes: Option<u32>,
    #[serde(default)]
    entries: BTreeMap<String, HarnessPersistedEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    explicit_limits: BTreeMap<String, u32>,
}

const fn default_config_version() -> u32 {
    1
}

impl Default for PersistedHarnessConfigFile {
    fn default() -> Self {
        Self {
            version: 1,
            global_max_concurrent_processes: Some(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES),
            entries: BTreeMap::new(),
            explicit_limits: BTreeMap::new(),
        }
    }
}

struct RuntimeStoreState {
    global_max_concurrent_processes: u32,
    entries: BTreeMap<String, HarnessPersistedEntry>,
    explicit_limits: BTreeMap<String, u32>,
}

impl RuntimeStoreState {
    fn snapshot(&self) -> PersistedHarnessConfigFile {
        PersistedHarnessConfigFile {
            version: 1,
            global_max_concurrent_processes: Some(self.global_max_concurrent_processes),
            entries: self.entries.clone(),
            explicit_limits: self.explicit_limits.clone(),
        }
    }
}

/// 本地 Harness 配置持久化与内存快照存储（仅存非敏感路径、开关与节点并发上限）。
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
                global_max_concurrent_processes: DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES,
                entries: default_entries_map(),
                explicit_limits: BTreeMap::new(),
            }),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（文件不存在时使用内置默认配置，旧版缺失全局上限自动回填 `8`）。
    #[must_use]
    pub fn load_for_data_dir(data_dir: &Path) -> Self {
        let path = data_dir.join(HARNESS_CONFIG_FILE_NAME);
        let mut global_max = DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES;
        let mut entries = default_entries_map();
        let mut explicit_limits = BTreeMap::new();
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<PersistedHarnessConfigFile>(&raw)
        {
            let is_legacy_file = parsed.global_max_concurrent_processes.is_none();
            global_max = parsed.global_max_concurrent_processes.map_or(
                DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES,
                clamp_global_concurrency_limit,
            );
            for (id, item) in parsed.entries {
                if id.trim().is_empty() {
                    continue;
                }
                let normalized = item.normalized(&id);
                // 仅在旧版未携带 globalMaxConcurrentProcesses 的配置中，将偏离默认值的条目视为历史显式覆写。
                if is_legacy_file && !parsed.explicit_limits.contains_key(&id) {
                    let default_val =
                        HarnessPersistedEntry::default_for(&id).max_concurrent_processes;
                    if normalized.max_concurrent_processes != default_val {
                        explicit_limits.insert(id.clone(), normalized.max_concurrent_processes);
                    }
                }
                entries.insert(id, normalized);
            }
            for (id, lim) in parsed.explicit_limits {
                if !id.trim().is_empty() {
                    explicit_limits.insert(id.clone(), clamp_concurrency_limit(&id, lim));
                }
            }
        }
        Self {
            config_path: Some(path),
            state: RwLock::new(RuntimeStoreState {
                global_max_concurrent_processes: global_max,
                entries,
                explicit_limits,
            }),
        }
    }

    /// 读取当前节点级全局最大并发进程数（`1..=16`，默认 `8`）。
    #[must_use]
    pub fn global_max_concurrent_processes(&self) -> u32 {
        self.state
            .read()
            .ok()
            .map_or(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES, |g| {
                g.global_max_concurrent_processes
            })
    }

    /// 查询指定 `harness_id` 是否存在管理员显式设定的单驱动并发覆写。
    #[must_use]
    pub fn explicit_limit(&self, harness_id: &str) -> Option<u32> {
        self.state
            .read()
            .ok()
            .and_then(|g| g.explicit_limits.get(harness_id).copied())
    }

    /// 校验、更新并原子持久化节点级全局并发进程池上限（合法区间 `1..=16`，越界返回 `InvalidRequest`）。
    ///
    /// 更新全局上限时自动清除非 `agy` 的历史单驱动兼容覆写，使通用驱动随全局上限同步生效；
    /// `agy` 始终维持防封号 `<= min(global, 3)` 保护。
    ///
    /// # Errors
    ///
    /// 超出 `1..=16` 返回 [`ContractErrorCategory::InvalidRequest`]；写盘失败返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn update_global_max_concurrent_processes(
        &self,
        requested: u32,
    ) -> Result<u32, ContractErrorCategory> {
        let valid = validate_global_concurrency_limit(requested)?;
        let snapshot = {
            let mut guard = self
                .state
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            guard.global_max_concurrent_processes = valid;
            guard.explicit_limits.retain(|id, _| id == "agy");
            for (id, entry) in &mut guard.entries {
                if id != "agy" {
                    entry.max_concurrent_processes = valid;
                }
            }
            guard.snapshot()
        };
        if let Some(ref path) = self.config_path {
            write_config_atomically(path, &snapshot)?;
        }
        Ok(valid)
    }

    /// 读取指定 `harness_id` 当前有效配置（未显式登记时按内置默认策略返回）。
    #[must_use]
    pub fn get_or_default(&self, harness_id: &str) -> HarnessPersistedEntry {
        self.state
            .read()
            .ok()
            .and_then(|g| g.entries.get(harness_id).cloned())
            .unwrap_or_else(|| HarnessPersistedEntry::default_for(harness_id))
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

    /// 校验并原子更新指定 Harness 运行配置。
    ///
    /// # Errors
    ///
    /// `harness_id` 为空、路径含非法控制字符或属 Windows `.cmd`/`.bat` 时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 持久化写盘失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn update(
        &self,
        params: &HarnessConfigUpdateParams,
    ) -> Result<HarnessPersistedEntry, ContractErrorCategory> {
        let harness_id = params.harness_id.trim();
        if harness_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let normalized_program = normalize_custom_program(params.custom_program.as_deref());
        if let Some(ref prog) = normalized_program {
            let _ = validate_configured_program_path(prog)?;
        }
        let (entry, snapshot) = {
            let mut guard = self
                .state
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let existing_limit = guard.entries.get(harness_id).map_or_else(
                || HarnessPersistedEntry::default_for(harness_id).max_concurrent_processes,
                |prev| prev.max_concurrent_processes,
            );
            let next_limit = if let Some(limit) = params.max_concurrent_processes {
                let clamped = clamp_concurrency_limit(harness_id, limit);
                guard.explicit_limits.insert(harness_id.to_owned(), clamped);
                clamped
            } else {
                existing_limit
            };
            let entry = HarnessPersistedEntry {
                enabled: params.enabled,
                custom_program: normalized_program,
                max_concurrent_processes: next_limit,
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

/// 并发槽位归属类别，区分长期根会话树、短期只读/控制调用与后台闲置只读缓存进程。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PermitKind {
    /// 活跃根主会话树（1 棵根会话及其派生全部子代理统一占 `1` 个槽位）。
    RootSession {
        /// 可选关联的控制面根会话 ID；若提供则在并发/重入边界下按根会话 ID 去重计入 `activeRootProcesses`。
        root_session_id: Option<String>,
    },
    /// 短期只读/握手/删改操作（计入全局与单驱动进程数，不计入 `activeRootProcesses`）。
    ShortLived,
    /// 驻留只读连接池的闲置热进程（计入全局与单驱动进程数，可随池满优先驱逐）。
    WarmCache,
}

/// 并发槽位申请被拒绝的具体边界原因（供编排层决定驱逐范围）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PoolBlockReason {
    /// 节点级全局并发池已满，可优先驱逐任意驱动的闲置热进程。
    GlobalCapReached,
    /// 目标单驱动（如 `agy` 的 `<= 3` 防封号上限）已满，仅允许驱逐同一驱动自身闲置进程。
    HarnessCapReached,
}

struct PoolGateState {
    global_limit: u32,
    harness_overrides: HashMap<String, u32>,
    total_active: u32,
    per_harness_active: HashMap<String, u32>,
    root_active: u32,
    warm_cache_active: u32,
    active_root_sessions: HashMap<String, usize>,
}

impl PoolGateState {
    fn effective_harness_cap(&self, harness_id: &str) -> Option<u32> {
        if harness_id == "agy" {
            let cap = self
                .harness_overrides
                .get("agy")
                .copied()
                .map_or(AGY_MAX_CONCURRENT, |v| {
                    v.clamp(AGY_MIN_CONCURRENT, AGY_MAX_CONCURRENT)
                });
            Some(self.global_limit.min(cap).min(AGY_MAX_CONCURRENT))
        } else {
            self.harness_overrides
                .get(harness_id)
                .map(|v| self.global_limit.min(clamp_global_concurrency_limit(*v)))
        }
    }
}

struct PoolGateInner {
    state: Mutex<PoolGateState>,
    notify: Notify,
}

/// 单一共享状态驱动的节点级全局并发门控 + `agy` 隐式双层漏斗（禁止替换锁对象动态调限）。
pub struct HarnessConcurrencyGate {
    inner: Arc<PoolGateInner>,
}

impl Default for HarnessConcurrencyGate {
    fn default() -> Self {
        Self::new()
    }
}

/// 并发门控可驱逐唤醒句柄：供只读连接归还 `WarmCache` 并释放槽位锁后唤醒池等待者。
#[derive(Clone)]
pub struct PoolEvictNotifier {
    inner: Arc<PoolGateInner>,
}

impl PoolEvictNotifier {
    /// 唤醒正在等待并发池槽位的全部异步任务。
    pub fn notify(&self) {
        self.inner.notify.notify_waiters();
    }
}

/// 并发门控 RAII 占用许可：释放时精准归还全局、单驱动、根会话与热缓存计数并唤醒等待者。
pub struct ConcurrencyPermit {
    inner: Arc<PoolGateInner>,
    harness_id: String,
    kind: PermitKind,
}

impl fmt::Debug for ConcurrencyPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConcurrencyPermit")
            .field("harness_id", &self.harness_id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl ConcurrencyPermit {
    /// 将驻留 `WarmCache` 的许可就地升级为 `ShortLived`（只读池命中复用时零增量占槽）。
    pub fn promote_to_short_lived(&mut self) {
        if matches!(self.kind, PermitKind::WarmCache) {
            if let Ok(mut guard) = self.inner.state.lock() {
                guard.warm_cache_active = guard.warm_cache_active.saturating_sub(1);
            }
            self.kind = PermitKind::ShortLived;
        }
    }

    /// 将使用完毕且可复用的 `ShortLived` 许可降级为 `WarmCache`（回收入只读池时保持占槽直至真实退出）。
    pub fn demote_to_warm_cache(&mut self) {
        if matches!(self.kind, PermitKind::ShortLived) {
            if let Ok(mut guard) = self.inner.state.lock() {
                guard.warm_cache_active = guard.warm_cache_active.saturating_add(1);
            }
            self.kind = PermitKind::WarmCache;
        }
    }

    /// 返回当前许可关联的可驱逐唤醒句柄。
    #[must_use]
    pub fn evict_notifier(&self) -> PoolEvictNotifier {
        PoolEvictNotifier {
            inner: Arc::clone(&self.inner),
        }
    }

    /// 返回当前许可绑定的 `harness_id`。
    #[must_use]
    pub fn harness_id(&self) -> &str {
        &self.harness_id
    }
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.total_active = guard.total_active.saturating_sub(1);
            if let Some(cnt) = guard.per_harness_active.get_mut(&self.harness_id) {
                *cnt = cnt.saturating_sub(1);
                if *cnt == 0 {
                    guard.per_harness_active.remove(&self.harness_id);
                }
            }
            match &self.kind {
                PermitKind::RootSession {
                    root_session_id: Some(sid),
                } => {
                    if let Some(rc) = guard.active_root_sessions.get_mut(sid) {
                        *rc = rc.saturating_sub(1);
                        if *rc == 0 {
                            guard.active_root_sessions.remove(sid);
                            guard.root_active = guard.root_active.saturating_sub(1);
                        }
                    }
                }
                PermitKind::RootSession {
                    root_session_id: None,
                } => {
                    guard.root_active = guard.root_active.saturating_sub(1);
                }
                PermitKind::WarmCache => {
                    guard.warm_cache_active = guard.warm_cache_active.saturating_sub(1);
                }
                PermitKind::ShortLived => {}
            }
        }
        self.inner.notify.notify_waiters();
    }
}

impl HarnessConcurrencyGate {
    /// 创建默认全局并发上限为 `8` 的单一共享门控。
    #[must_use]
    pub fn new() -> Self {
        Self::with_global_limit(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES)
    }

    /// 使用指定初始全局并发上限创建门控（钳制在 `1..=16`）。
    #[must_use]
    pub fn with_global_limit(global_limit: u32) -> Self {
        Self {
            inner: Arc::new(PoolGateInner {
                state: Mutex::new(PoolGateState {
                    global_limit: clamp_global_concurrency_limit(global_limit),
                    harness_overrides: HashMap::new(),
                    total_active: 0,
                    per_harness_active: HashMap::new(),
                    root_active: 0,
                    warm_cache_active: 0,
                    active_root_sessions: HashMap::new(),
                }),
                notify: Notify::new(),
            }),
        }
    }

    /// 查询当前全局并发池上限（`1..=16`）。
    #[must_use]
    pub fn global_limit(&self) -> u32 {
        self.inner
            .state
            .lock()
            .map_or(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES, |g| g.global_limit)
    }

    /// 原子更新节点级全局并发上限（`1..=16`）并唤醒全部等待者（绝不修改在途活跃计数）。
    pub fn set_global_limit(&self, new_limit: u32) {
        let clamped = clamp_global_concurrency_limit(new_limit);
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.global_limit = clamped;
        }
        self.inner.notify.notify_waiters();
    }

    /// 配置或清除指定 `harness_id` 的单驱动限额覆写（`agy` 硬钳制 `1..=3`；`None` 时按全局/隐式规则）。
    pub fn set_harness_override(&self, harness_id: &str, limit: Option<u32>) {
        if let Ok(mut guard) = self.inner.state.lock() {
            if let Some(lim) = limit {
                let clamped = clamp_concurrency_limit(harness_id, lim);
                guard
                    .harness_overrides
                    .insert(harness_id.to_owned(), clamped);
            } else {
                guard.harness_overrides.remove(harness_id);
            }
        }
        self.inner.notify.notify_waiters();
    }

    /// 清除所有非 `agy` 历史显式单驱动覆写（用于 `host_concurrency_update` 统一接管节点池）。
    pub fn clear_non_agy_overrides(&self) {
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.harness_overrides.retain(|id, _| id == "agy");
        }
        self.inner.notify.notify_waiters();
    }

    /// 兼容既有调用：原子设置指定 `harness_id` 的并发限额（`agy` 仍硬钳制在 `1..=3`）。
    pub fn set_limit(&self, harness_id: &str, new_limit: u32) {
        self.set_harness_override(harness_id, Some(new_limit));
    }

    /// 查询指定 `harness_id` 当前真实的在途并发许可数（含活跃根会话、短期与缓存进程）。
    #[must_use]
    pub fn active_count(&self, harness_id: &str) -> u32 {
        self.inner
            .state
            .lock()
            .ok()
            .and_then(|g| g.per_harness_active.get(harness_id).copied())
            .unwrap_or(0)
    }

    /// 查询全节点当前占用全局并发池的总受管进程许可数。
    #[must_use]
    pub fn total_active_count(&self) -> u32 {
        self.inner.state.lock().map_or(0, |g| g.total_active)
    }

    /// 查询全节点当前活跃根主会话树计数（对应契约 `activeRootProcesses`）。
    #[must_use]
    pub fn active_root_count(&self) -> u32 {
        self.inner.state.lock().map_or(0, |g| g.root_active)
    }

    /// 查询全节点当前驻留在只读缓存池的 `WarmCache` 进程计数。
    #[must_use]
    pub fn warm_cache_count(&self) -> u32 {
        self.inner.state.lock().map_or(0, |g| g.warm_cache_active)
    }

    /// 返回用于异步等待池槽位释放的 `Notified` 凭证（应在检查 `try_acquire` 前注册以防丢唤醒）。
    pub fn notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.inner.notify.notified()
    }

    /// 主动唤醒所有正在等待并发池槽位或可驱逐候选的异步任务。
    pub fn notify_waiters(&self) {
        self.inner.notify.notify_waiters();
    }

    /// 在单一临界区内尝试非阻塞获取双层漏斗并发许可。
    ///
    /// # Errors
    ///
    /// 优先检测单驱动上限（如 `agy <= min(global, 3)`）返回 [`PoolBlockReason::HarnessCapReached`]，
    /// 若单驱动未触顶而全局池触顶则返回 [`PoolBlockReason::GlobalCapReached`]。
    pub fn try_acquire(
        &self,
        harness_id: &str,
        kind: &PermitKind,
    ) -> Result<ConcurrencyPermit, PoolBlockReason> {
        let Ok(mut guard) = self.inner.state.lock() else {
            return Err(PoolBlockReason::GlobalCapReached);
        };
        let current_harness = guard
            .per_harness_active
            .get(harness_id)
            .copied()
            .unwrap_or(0);
        if let Some(harness_cap) = guard.effective_harness_cap(harness_id)
            && current_harness >= harness_cap
        {
            return Err(PoolBlockReason::HarnessCapReached);
        }
        if guard.total_active >= guard.global_limit {
            return Err(PoolBlockReason::GlobalCapReached);
        }

        guard.total_active = guard.total_active.saturating_add(1);
        *guard
            .per_harness_active
            .entry(harness_id.to_owned())
            .or_insert(0) += 1;

        match kind {
            PermitKind::RootSession {
                root_session_id: Some(sid),
            } => {
                let is_new = {
                    let rc = guard.active_root_sessions.entry(sid.clone()).or_insert(0);
                    let first = *rc == 0;
                    *rc += 1;
                    first
                };
                if is_new {
                    guard.root_active = guard.root_active.saturating_add(1);
                }
            }
            PermitKind::RootSession {
                root_session_id: None,
            } => {
                guard.root_active = guard.root_active.saturating_add(1);
            }
            PermitKind::WarmCache => {
                guard.warm_cache_active = guard.warm_cache_active.saturating_add(1);
            }
            PermitKind::ShortLived => {}
        }

        Ok(ConcurrencyPermit {
            inner: Arc::clone(&self.inner),
            harness_id: harness_id.to_owned(),
            kind: kind.clone(),
        })
    }

    /// 在有界超时与停机取消保护下获取指定 `harness_id` 的并发执行许可（仅门控等待，不含驱逐逻辑）。
    ///
    /// # Errors
    ///
    /// 停机取消或等待超时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn acquire(
        &self,
        harness_id: &str,
        initial_limit: u32,
        timeout: Duration,
        shutdown: &CancellationToken,
    ) -> Result<ConcurrencyPermit, ContractErrorCategory> {
        if let Ok(mut guard) = self.inner.state.lock() {
            guard
                .harness_overrides
                .entry(harness_id.to_owned())
                .or_insert_with(|| clamp_concurrency_limit(harness_id, initial_limit));
        }
        let deadline = tokio::time::Instant::now() + timeout.max(Duration::from_millis(1));
        loop {
            if shutdown.is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let notified = self.notified();
            if let Ok(permit) = self.try_acquire(harness_id, &PermitKind::ShortLived) {
                return Ok(permit);
            }
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return Err(ContractErrorCategory::InternalUnavailable),
                () = tokio::time::sleep_until(deadline) => return Err(ContractErrorCategory::InternalUnavailable),
                () = notified => {}
            }
        }
    }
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

/// 单个 Harness 风控与鉴权熔断快照。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CircuitBreakerSnapshot {
    /// 熔断状态。
    pub state: HarnessCircuitStateWire,
    /// 归一化原因分类。
    pub reason: HarnessCircuitReasonWire,
    /// 打开时的 Unix 毫秒时间戳。
    pub opened_at_ms: Option<i64>,
}

impl Default for CircuitBreakerSnapshot {
    fn default() -> Self {
        Self {
            state: HarnessCircuitStateWire::Closed,
            reason: HarnessCircuitReasonWire::None,
            opened_at_ms: None,
        }
    }
}

/// 按 `harness_id` 隔离的风控快速熔断状态机（仅记录归一化白名单原因）。
#[derive(Default)]
pub struct HarnessCircuitBreaker {
    records: RwLock<HashMap<String, CircuitBreakerSnapshot>>,
}

impl HarnessCircuitBreaker {
    /// 创建空熔断器状态表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 查询指定 `harness_id` 当前熔断状态快照。
    #[must_use]
    pub fn snapshot(&self, harness_id: &str) -> CircuitBreakerSnapshot {
        self.records
            .read()
            .ok()
            .and_then(|g| g.get(harness_id).copied())
            .unwrap_or_default()
    }

    /// 若目标 `harness_id` 处于 `Open` 熔断态，返回对应的公开风控错误分类。
    #[must_use]
    pub fn open_error(&self, harness_id: &str) -> Option<ContractErrorCategory> {
        let snap = self.snapshot(harness_id);
        if snap.state != HarnessCircuitStateWire::Open {
            return None;
        }
        Some(category_for_reason(snap.reason))
    }

    /// 捕获风控/鉴权信号后立即打开目标 `harness_id` 熔断器并返回对应公开错误分类。
    pub fn trip(&self, harness_id: &str, signal: AcpRiskSignal) -> ContractErrorCategory {
        let reason = match signal {
            AcpRiskSignal::AuthRequired => HarnessCircuitReasonWire::AuthRequired,
            AcpRiskSignal::TosRestricted => HarnessCircuitReasonWire::TosRestricted,
            AcpRiskSignal::QuotaExhausted => HarnessCircuitReasonWire::QuotaExhausted,
        };
        let now_ms = current_unix_ms();
        if let Ok(mut guard) = self.records.write() {
            guard.insert(
                harness_id.to_owned(),
                CircuitBreakerSnapshot {
                    state: HarnessCircuitStateWire::Open,
                    reason,
                    opened_at_ms: Some(now_ms),
                },
            );
        }
        tracing::warn!(
            harness_id = %harness_id,
            reason = ?reason,
            "harness_circuit_breaker_opened"
        );
        category_for_reason(reason)
    }

    /// 仅由本机管理员显式调用，将目标 `harness_id` 熔断器重置为 `Closed`。
    pub fn reset(&self, harness_id: &str) -> CircuitBreakerSnapshot {
        let closed = CircuitBreakerSnapshot::default();
        if let Ok(mut guard) = self.records.write() {
            guard.insert(harness_id.to_owned(), closed);
        }
        tracing::info!(harness_id = %harness_id, "harness_circuit_breaker_reset");
        closed
    }
}

/// 将熔断原因映射为对应的公开风控错误分类。
#[must_use]
pub const fn category_for_reason(reason: HarnessCircuitReasonWire) -> ContractErrorCategory {
    match reason {
        HarnessCircuitReasonWire::AuthRequired => ContractErrorCategory::HarnessAuthRequired,
        HarnessCircuitReasonWire::TosRestricted => ContractErrorCategory::HarnessTosRestricted,
        HarnessCircuitReasonWire::QuotaExhausted => ContractErrorCategory::HarnessQuotaExhausted,
        HarnessCircuitReasonWire::None | HarnessCircuitReasonWire::Unknown => {
            ContractErrorCategory::HarnessCircuitOpen
        }
    }
}

/// 生成仅含白名单安全文案的熔断详情（严禁含原始错误正文或秘文）。
#[must_use]
pub const fn safe_circuit_detail(
    state: HarnessCircuitStateWire,
    reason: HarnessCircuitReasonWire,
) -> Option<&'static str> {
    if !matches!(state, HarnessCircuitStateWire::Open) {
        return None;
    }
    Some(match reason {
        HarnessCircuitReasonWire::AuthRequired => {
            "检测到未认证错误 (401)，已开启风控熔断（请在本机终端运行官方 CLI 登录后手动重置）"
        }
        HarnessCircuitReasonWire::TosRestricted => {
            "检测到条款或账号限制 (403/ToS)，已开启风控熔断（请核查账号状态并避免高频并发）"
        }
        HarnessCircuitReasonWire::QuotaExhausted => {
            "检测到配额或速率限制 (429)，已开启风控熔断（请等待配额恢复后手动重置）"
        }
        HarnessCircuitReasonWire::None | HarnessCircuitReasonWire::Unknown => {
            "已开启风控熔断，请排查运行状态后手动重置"
        }
    })
}

/// 评估目标 `harness_id` 在当前部署环境下的合规建议（本地单租户 vs 远程无头 BYOK）。
#[must_use]
pub fn evaluate_deployment_advisory(
    harness_id: &str,
    remote_gateway_enabled: bool,
    env_vars: &BTreeMap<String, String>,
) -> HarnessDeploymentAdvisoryWire {
    if harness_id != "agy" {
        return HarnessDeploymentAdvisoryWire::LocalSingleTenant;
    }
    let has_ssh_or_remote = env_vars.iter().any(|(k, v)| {
        !v.trim().is_empty()
            && (k.eq_ignore_ascii_case("SSH_CONNECTION")
                || k.eq_ignore_ascii_case("SSH_CLIENT")
                || k.eq_ignore_ascii_case("SSH_TTY")
                || k.eq_ignore_ascii_case("AURIGA_REMOTE_HEADLESS"))
    });
    if remote_gateway_enabled || has_ssh_or_remote {
        HarnessDeploymentAdvisoryWire::RemoteHeadlessByokRecommended
    } else {
        HarnessDeploymentAdvisoryWire::LocalSingleTenant
    }
}

/// 生成供 `HostDoctorSummary` 展示的脱敏护栏合规提示文案。
#[must_use]
pub fn guardrail_notice_for(
    harness_id: &str,
    advisory: HarnessDeploymentAdvisoryWire,
    circuit_state: HarnessCircuitStateWire,
    circuit_reason: HarnessCircuitReasonWire,
) -> String {
    if let Some(detail) = safe_circuit_detail(circuit_state, circuit_reason) {
        return detail.to_owned();
    }
    if harness_id == "agy" {
        match advisory {
            HarnessDeploymentAdvisoryWire::RemoteHeadlessByokRecommended => {
                "BYO-CLI 零凭证触碰；检测到远程网关或无头远程环境，个人订阅建议仅限本机单租户，远程自动化建议改用商业 API Key (BYOK)".to_owned()
            }
            _ => {
                "BYO-CLI 零凭证触碰（独立官方 CLI 登录，严禁多账号池化；节点级并发上限钳制为 1..=3）"
                    .to_owned()
            }
        }
    } else {
        "标准 ACP 无 Shell 受管子进程运行".to_owned()
    }
}

/// 驱动并发配额与实占视图，用于组装 [`HarnessRuntimeConfigItem`]。
#[derive(Clone, Copy, Debug)]
pub struct HarnessConcurrencyView {
    /// 管理员显式设置的单驱动覆写上限（若存在）。
    pub explicit_limit: Option<u32>,
    /// 当前节点级全局并发进程上限。
    pub global_limit: u32,
    /// 当前该驱动实时在占的并发进程槽位数。
    pub active_processes: u32,
}

/// 组装对外暴露的 [`HarnessRuntimeConfigItem`]（`agy` 有效上限叠受全局上限与 `1..=3` 防封号红线约束）。
#[must_use]
pub fn build_runtime_config_item(
    harness_id: &str,
    entry: &HarnessPersistedEntry,
    concurrency: HarnessConcurrencyView,
    detected_program: Option<String>,
    circuit: CircuitBreakerSnapshot,
    advisory: HarnessDeploymentAdvisoryWire,
    capabilities: HarnessCapabilities,
) -> HarnessRuntimeConfigItem {
    let (_, min_limit, max_limit) = concurrency_bounds_for(harness_id);
    let clamped_global = clamp_global_concurrency_limit(concurrency.global_limit);
    let effective_limit = if harness_id == "agy" {
        concurrency
            .explicit_limit
            .unwrap_or(entry.max_concurrent_processes)
            .clamp(AGY_MIN_CONCURRENT, AGY_MAX_CONCURRENT)
            .min(effective_agy_concurrency_cap(clamped_global))
    } else {
        concurrency.explicit_limit.map_or(clamped_global, |lim| {
            clamp_concurrency_limit(harness_id, lim)
        })
    };
    HarnessRuntimeConfigItem {
        harness_id: harness_id.to_owned(),
        enabled: entry.enabled,
        custom_program: entry.custom_program.clone(),
        detected_program,
        max_concurrent_processes: effective_limit,
        min_concurrent_processes: min_limit,
        max_concurrent_processes_limit: max_limit,
        active_processes: concurrency.active_processes,
        circuit_state: circuit.state,
        circuit_reason: circuit.reason,
        circuit_opened_at_ms: circuit.opened_at_ms,
        circuit_detail: safe_circuit_detail(circuit.state, circuit.reason).map(str::to_owned),
        deployment_advisory: advisory,
        capabilities,
    }
}

fn current_unix_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrency_clamping_and_dynamic_update_never_oversubscribe() {
        assert_eq!(clamp_concurrency_limit("agy", 0), 1);
        assert_eq!(clamp_concurrency_limit("agy", 1), 1);
        assert_eq!(clamp_concurrency_limit("agy", 3), 3);
        assert_eq!(clamp_concurrency_limit("agy", 9), 3);
        assert_eq!(clamp_concurrency_limit("codex", 0), 1);
        assert_eq!(clamp_concurrency_limit("codex", 20), 16);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("{e}"));
        rt.block_on(async {
            let gate = HarnessConcurrencyGate::new();
            let cancel = CancellationToken::new();

            let p1 = gate
                .acquire("agy", 2, Duration::from_secs(1), &cancel)
                .await
                .unwrap_or_else(|e| panic!("{e:?}"));
            let p2 = gate
                .acquire("agy", 2, Duration::from_secs(1), &cancel)
                .await
                .unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(gate.active_count("agy"), 2);

            // 动态下调至 1 后（2 > 1）再申请必须超时拒绝，绝不击穿硬上限。
            gate.set_limit("agy", 1);
            let third = gate
                .acquire("agy", 2, Duration::from_millis(30), &cancel)
                .await;
            assert_eq!(
                third.err(),
                Some(ContractErrorCategory::InternalUnavailable)
            );

            // 仅释放 p1 后 active=1 仍 == limit=1，仍不得放入第 3 个；再释放 p2 后 active=0 才允许放入。
            drop(p1);
            assert_eq!(gate.active_count("agy"), 1);
            let still_blocked = gate
                .acquire("agy", 2, Duration::from_millis(30), &cancel)
                .await;
            assert_eq!(
                still_blocked.err(),
                Some(ContractErrorCategory::InternalUnavailable)
            );
            drop(p2);
            assert_eq!(gate.active_count("agy"), 0);
            let p3 = gate
                .acquire("agy", 2, Duration::from_secs(1), &cancel)
                .await
                .unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(gate.active_count("agy"), 1);
            drop(p3);
            assert_eq!(gate.active_count("agy"), 0);
        });
    }

    #[test]
    fn runtime_store_persists_atomically_and_validates_paths() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "auriga-guardrails-store-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));

        let store = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(store.get_or_default("agy").max_concurrent_processes, 2);

        let updated = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "agy".to_owned(),
                enabled: false,
                custom_program: Some("   ".to_owned()),
                max_concurrent_processes: Some(99),
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!updated.enabled);
        assert_eq!(updated.custom_program, None);
        assert_eq!(updated.max_concurrent_processes, 3);

        // 省略 max_concurrent_processes 时保留既有的持久化并发上限（不为 0 或回退默认值）。
        let preserved_codex = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: true,
                custom_program: None,
                max_concurrent_processes: Some(4),
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(preserved_codex.max_concurrent_processes, 4);
        let preserved_omitted = store
            .update(&HarnessConfigUpdateParams {
                harness_id: "codex".to_owned(),
                enabled: false,
                custom_program: None,
                max_concurrent_processes: None,
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(preserved_omitted.max_concurrent_processes, 4);
        assert!(!preserved_omitted.enabled);

        // 重新从磁盘加载。
        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(reloaded.get_or_default("agy"), updated);
        assert_eq!(reloaded.get_or_default("codex"), preserved_omitted);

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
                        max_concurrent_processes: Some(2),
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
    fn singleflight_drop_guard_unblocks_followers_and_circuit_breaker_stays_redacted() {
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
            // 未调用 finish 直接 drop leader（模拟取消/panic）。
            drop(leader);
            let res = await_singleflight_follower(follower_rx, &cancel).await;
            assert_eq!(res.err(), Some(ContractErrorCategory::InternalUnavailable));

            // 槽位必须已清理，下一请求可重新当选 Leader。
            assert!(matches!(
                group.enter("k1".to_owned()),
                SingleflightRole::Leader(_)
            ));
        });

        let cb = HarnessCircuitBreaker::new();
        assert_eq!(cb.open_error("agy"), None);
        let cat = cb.trip("agy", AcpRiskSignal::TosRestricted);
        assert_eq!(cat, ContractErrorCategory::HarnessTosRestricted);
        assert_eq!(
            cb.open_error("agy"),
            Some(ContractErrorCategory::HarnessTosRestricted)
        );
        let snap = cb.snapshot("agy");
        let detail = safe_circuit_detail(snap.state, snap.reason).unwrap_or("");
        assert!(detail.contains("403/ToS"));
        let reset = cb.reset("agy");
        assert_eq!(reset.state, HarnessCircuitStateWire::Closed);
        assert_eq!(cb.open_error("agy"), None);
    }

    #[test]
    fn global_pool_double_funnel_and_root_dedup() {
        assert_eq!(
            validate_global_concurrency_limit(0).err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            validate_global_concurrency_limit(17).err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(validate_global_concurrency_limit(1), Ok(1));
        assert_eq!(validate_global_concurrency_limit(16), Ok(16));
        assert_eq!(effective_agy_concurrency_cap(16), 3);
        assert_eq!(effective_agy_concurrency_cap(2), 2);

        let gate = HarnessConcurrencyGate::new();
        assert_eq!(gate.global_limit(), 8);
        gate.set_global_limit(16);
        assert_eq!(gate.global_limit(), 16);

        // 全局设为 16 时，agy 隐式上限仍严守 3 且优先报告 HarnessCapReached。
        let a1 = gate
            .try_acquire(
                "agy",
                &PermitKind::RootSession {
                    root_session_id: Some("root-a1".to_owned()),
                },
            )
            .expect("agy 1");
        let a2 = gate
            .try_acquire(
                "agy",
                &PermitKind::RootSession {
                    root_session_id: Some("root-a2".to_owned()),
                },
            )
            .expect("agy 2");
        let mut a3 = gate
            .try_acquire("agy", &PermitKind::ShortLived)
            .expect("agy 3");
        assert_eq!(gate.active_count("agy"), 3);
        assert_eq!(gate.active_root_count(), 2);
        assert_eq!(gate.total_active_count(), 3);
        assert_eq!(
            gate.try_acquire(
                "agy",
                &PermitKind::RootSession {
                    root_session_id: Some("root-a4".to_owned()),
                },
            )
            .err(),
            Some(PoolBlockReason::HarnessCapReached)
        );

        // WarmCache <-> ShortLived 就地升降级不虚增总数。
        a3.demote_to_warm_cache();
        assert_eq!(gate.warm_cache_count(), 1);
        assert_eq!(gate.total_active_count(), 3);
        a3.promote_to_short_lived();
        assert_eq!(gate.warm_cache_count(), 0);
        assert_eq!(gate.total_active_count(), 3);

        // 同根会话 ID 重入仅计 1 个 root_active；独立 codex 会话可扩展超过 3。
        let a1_dup = gate
            .try_acquire(
                "codex",
                &PermitKind::RootSession {
                    root_session_id: Some("root-a1".to_owned()),
                },
            )
            .expect("dup root id");
        assert_eq!(gate.active_root_count(), 2);
        assert_eq!(gate.total_active_count(), 4);
        drop(a1_dup);
        assert_eq!(gate.active_root_count(), 2);

        let mut codex_permits = Vec::new();
        for idx in 0..4 {
            codex_permits.push(
                gate.try_acquire(
                    "codex",
                    &PermitKind::RootSession {
                        root_session_id: Some(format!("root-c{idx}")),
                    },
                )
                .expect("codex > 3 allowed under global 16"),
            );
        }
        assert_eq!(gate.active_count("codex"), 4);
        assert_eq!(gate.active_root_count(), 6);

        // 全局上限动态收窄为 7 后立即拦截新 codex 请求并返回 GlobalCapReached。
        gate.set_global_limit(7);
        assert_eq!(
            gate.try_acquire("codex", &PermitKind::ShortLived).err(),
            Some(PoolBlockReason::GlobalCapReached)
        );

        drop(codex_permits);
        drop((a1, a2, a3));
        assert_eq!(gate.total_active_count(), 0);
        assert_eq!(gate.active_root_count(), 0);
        assert_eq!(gate.warm_cache_count(), 0);
    }

    #[test]
    fn legacy_config_compat_backfill_and_override_clear() {
        // 旧版无 globalMaxConcurrentProcesses 的 harness-config.json 兼容回填 8，更新全局 16 后清除非 agy 旧覆写。
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "auriga-guardrails-legacy-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let legacy_json = r#"{
  "version": 1,
  "entries": {
    "codex": { "enabled": true, "maxConcurrentProcesses": 6 },
    "agy": { "enabled": true, "maxConcurrentProcesses": 2 }
  }
}"#;
        std::fs::write(dir.join(HARNESS_CONFIG_FILE_NAME), legacy_json)
            .unwrap_or_else(|e| panic!("{e}"));
        let store = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(store.global_max_concurrent_processes(), 8);
        assert_eq!(store.explicit_limit("codex"), Some(6));
        assert_eq!(store.explicit_limit("agy"), None);
        assert_eq!(
            store.update_global_max_concurrent_processes(0).err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(
            store.update_global_max_concurrent_processes(17).err(),
            Some(ContractErrorCategory::InvalidRequest)
        );
        assert_eq!(store.update_global_max_concurrent_processes(16), Ok(16));
        assert_eq!(store.explicit_limit("codex"), None);
        assert_eq!(store.get_or_default("codex").max_concurrent_processes, 16);
        let reloaded = HarnessRuntimeStore::load_for_data_dir(&dir);
        assert_eq!(reloaded.global_max_concurrent_processes(), 16);
        assert_eq!(reloaded.explicit_limit("codex"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
