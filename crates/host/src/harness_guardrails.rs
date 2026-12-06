//! 下行 ACP Harness 防封号风控护栏引擎（并发上限、只读 Singleflight、快速熔断与合规配置）。
//!
//! 严格遵守 Google Antigravity (`agy`) BYO-CLI 合规边界与 Auriga 安全红线：
//! - 零凭证触碰：绝不读取、解析、缓存或持久化 `~/.config/antigravity` / `~/.gemini/antigravity-cli` 等认证目录；
//! - 严禁多账号池化轮询：每个 `harness_id` 仅保留单一可执行配置与并发限额；
//! - `agy` 并发上限默认 `2` 且硬钳制在 `1..=3`，通过单一共享状态门控避免动态调限超发；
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
    ContractErrorCategory, HarnessCapabilities, HarnessCircuitReasonWire, HarnessCircuitStateWire,
    HarnessConfigUpdateParams, HarnessDeploymentAdvisoryWire, HarnessRuntimeConfigItem,
};
use auriga_harness_driver::AcpRiskSignal;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

/// 内置已知 Harness 标识顺序列表。
pub const BUILTIN_HARNESS_IDS: &[&str] = &["codex", "pi", "agy"];

/// 本地 Harness 运行配置文件名（位于宿主 `data_dir` 下，不进入跨机 `control.db` 备份）。
pub const HARNESS_CONFIG_FILE_NAME: &str = "harness-config.json";

/// `agy` 默认最大并发受管 ACP 子进程数（覆盖活跃会话与只读元数据探测）。
pub const AGY_DEFAULT_MAX_CONCURRENT: u32 = 2;
/// `agy` 允许配置的并发进程最小上限。
pub const AGY_MIN_CONCURRENT: u32 = 1;
/// `agy` 允许配置的并发进程硬上限（防封号 Clause 6c）。
pub const AGY_MAX_CONCURRENT: u32 = 3;

/// 通用 Harness 默认最大并发进程数。
pub const GENERAL_DEFAULT_MAX_CONCURRENT: u32 = 8;
/// 通用 Harness 最小并发上限。
pub const GENERAL_MIN_CONCURRENT: u32 = 1;
/// 通用 Harness 最大并发上限。
pub const GENERAL_MAX_CONCURRENT: u32 = 16;

static TEMP_CONFIG_SEQ: AtomicU64 = AtomicU64::new(1);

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

/// 本地 Harness 配置持久化与内存快照存储（仅存非敏感路径、开关与并发上限）。
pub struct HarnessRuntimeStore {
    config_path: Option<PathBuf>,
    entries: RwLock<BTreeMap<String, HarnessPersistedEntry>>,
}

impl HarnessRuntimeStore {
    /// 构建纯内存默认存储（无 `data_dir` 时供测试复用）。
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            config_path: None,
            entries: RwLock::new(default_entries_map()),
        }
    }

    /// 绑定宿主 `data_dir` 加载 `harness-config.json`（文件不存在时使用内置默认配置）。
    #[must_use]
    pub fn load_for_data_dir(data_dir: &Path) -> Self {
        let path = data_dir.join(HARNESS_CONFIG_FILE_NAME);
        let mut entries = default_entries_map();
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<PersistedHarnessConfigFile>(&raw)
        {
            for (id, item) in parsed.entries {
                if !id.trim().is_empty() {
                    entries.insert(id.clone(), item.normalized(&id));
                }
            }
        }
        Self {
            config_path: Some(path),
            entries: RwLock::new(entries),
        }
    }

    /// 读取指定 `harness_id` 当前有效配置（未显式登记时按内置默认策略返回）。
    #[must_use]
    pub fn get_or_default(&self, harness_id: &str) -> HarnessPersistedEntry {
        self.entries
            .read()
            .ok()
            .and_then(|g| g.get(harness_id).cloned())
            .unwrap_or_else(|| HarnessPersistedEntry::default_for(harness_id))
    }

    /// 返回按稳定顺序排列的全部已知 `harness_id`（内置在前、自定义在后）。
    #[must_use]
    pub fn ordered_harness_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = BUILTIN_HARNESS_IDS
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        if let Ok(guard) = self.entries.read() {
            for k in guard.keys() {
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
                .entries
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let existing_limit = guard.get(harness_id).map_or_else(
                || HarnessPersistedEntry::default_for(harness_id).max_concurrent_processes,
                |prev| prev.max_concurrent_processes,
            );
            let entry = HarnessPersistedEntry {
                enabled: params.enabled,
                custom_program: normalized_program,
                max_concurrent_processes: params
                    .max_concurrent_processes
                    .map_or(existing_limit, |limit| {
                        clamp_concurrency_limit(harness_id, limit)
                    }),
            };
            guard.insert(harness_id.to_owned(), entry.clone());
            (
                entry,
                PersistedHarnessConfigFile {
                    version: 1,
                    entries: guard.clone(),
                },
            )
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

/// 单一共享状态驱动的节点级并发门控（禁止通过替换信号量动态调限，杜绝超发击穿硬上限）。
#[derive(Default)]
pub struct HarnessConcurrencyGate {
    limiters: Mutex<HashMap<String, Arc<HarnessLimiterState>>>,
}

struct GateState {
    limit: u32,
    active: u32,
}

struct HarnessLimiterState {
    state: Mutex<GateState>,
    notify: Notify,
}

/// 并发门控 RAII 占用许可：释放时归还活跃计数并唤醒等待者。
pub struct ConcurrencyPermit {
    limiter: Arc<HarnessLimiterState>,
}

impl fmt::Debug for ConcurrencyPermit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConcurrencyPermit").finish_non_exhaustive()
    }
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.limiter.state.lock() {
            guard.active = guard.active.saturating_sub(1);
        }
        self.limiter.notify.notify_waiters();
    }
}

impl HarnessConcurrencyGate {
    /// 创建空并发门控表（按 `harness_id` 懒初始化默认限额）。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn get_or_init_limiter(
        &self,
        harness_id: &str,
        initial_limit: u32,
    ) -> Result<Arc<HarnessLimiterState>, ContractErrorCategory> {
        let mut map = self
            .limiters
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(Arc::clone(map.entry(harness_id.to_owned()).or_insert_with(
            || {
                Arc::new(HarnessLimiterState {
                    state: Mutex::new(GateState {
                        limit: clamp_concurrency_limit(harness_id, initial_limit),
                        active: 0,
                    }),
                    notify: Notify::new(),
                })
            },
        )))
    }

    /// 原子更新指定 `harness_id` 的并发上限并唤醒等待者（绝不影响真实在途活跃计数）。
    pub fn set_limit(&self, harness_id: &str, new_limit: u32) {
        let clamped = clamp_concurrency_limit(harness_id, new_limit);
        if let Ok(limiter) = self.get_or_init_limiter(harness_id, clamped) {
            if let Ok(mut guard) = limiter.state.lock() {
                guard.limit = clamped;
            }
            limiter.notify.notify_waiters();
        }
    }

    /// 查询指定 `harness_id` 当前真实的在途活跃许可数。
    #[must_use]
    pub fn active_count(&self, harness_id: &str) -> u32 {
        let Ok(map) = self.limiters.lock() else {
            return 0;
        };
        let Some(limiter) = map.get(harness_id) else {
            return 0;
        };
        limiter.state.lock().map_or(0, |g| g.active)
    }

    /// 在有界超时与停机取消保护下获取指定 `harness_id` 的并发执行许可。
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
        let limiter = self.get_or_init_limiter(harness_id, initial_limit)?;
        let deadline = tokio::time::Instant::now() + timeout.max(Duration::from_millis(1));
        loop {
            if shutdown.is_cancelled() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let notified = limiter.notify.notified();
            {
                let mut guard = limiter
                    .state
                    .lock()
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                if guard.active < guard.limit {
                    guard.active += 1;
                    return Ok(ConcurrencyPermit {
                        limiter: Arc::clone(&limiter),
                    });
                }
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

/// 组装对外暴露的 [`HarnessRuntimeConfigItem`]。
#[must_use]
pub fn build_runtime_config_item(
    harness_id: &str,
    entry: &HarnessPersistedEntry,
    detected_program: Option<String>,
    active_processes: u32,
    circuit: CircuitBreakerSnapshot,
    advisory: HarnessDeploymentAdvisoryWire,
    capabilities: HarnessCapabilities,
) -> HarnessRuntimeConfigItem {
    let (_, min_limit, max_limit) = concurrency_bounds_for(harness_id);
    HarnessRuntimeConfigItem {
        harness_id: harness_id.to_owned(),
        enabled: entry.enabled,
        custom_program: entry.custom_program.clone(),
        detected_program,
        max_concurrent_processes: clamp_concurrency_limit(
            harness_id,
            entry.max_concurrent_processes,
        ),
        min_concurrent_processes: min_limit,
        max_concurrent_processes_limit: max_limit,
        active_processes,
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
}
