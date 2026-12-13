//! 内存启动快照和探测合并，文件的读写由调用方负责。
use auriga_harness_api::DriverError;
use auriga_harness_protocol::DriverErrorHint;
use auriga_platform::cmd_shim::{ResolvedExecutable, discover_executable_in_env};
#[cfg(windows)]
use auriga_platform::cmd_shim::{
    has_suspicious_windows_path_syntax, is_windows_cmd_extension,
    is_windows_forbidden_script_extension, resolve_windows_cmd_program_in_env,
};
use auriga_platform::env::LoginEnvSnapshot;
use std::{
    collections::HashMap,
    hash::Hash,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
/// 声明式启动参数最大条数上限。
pub const MAX_CUSTOM_ARGS_COUNT: usize = 64;
/// 单个自定义启动参数最大 UTF-8 字节数。
pub const MAX_CUSTOM_ARG_BYTES: usize = 1024;
/// 校验声明式自定义启动参数列表（拒绝控制字符、过长参数或条目数越界）。
///
/// # Errors
///
/// 参数条目数超限、单条参数超长或包含控制字符（含 `\0`/`\n`/`\r`）时返回
/// [`DriverError::InvalidRequest`]。
pub fn validate_custom_args(args: &[String]) -> Result<Vec<String>, DriverError> {
    if args.len() > MAX_CUSTOM_ARGS_COUNT {
        return Err(DriverError::InvalidRequest);
    }
    let mut validated = Vec::with_capacity(args.len());
    for arg in args {
        if arg.len() > MAX_CUSTOM_ARG_BYTES || arg.chars().any(char::is_control) {
            return Err(DriverError::InvalidRequest);
        }
        validated.push(arg.clone());
    }
    Ok(validated)
}
/// 在给定登录环境快照下解析并校验显式配置的可执行路径（兼容受限 npm `.cmd` shim 静态解析，严拒 `.bat`/`.ps1` 与控制字符）。
///
/// # Errors
///
/// 路径为空、含控制字符、存在可疑语法、属于 Windows `.bat`/`.ps1`，或 `.cmd` 未通过受限 npm shim 静态解析时
/// 返回 [`DriverError::InvalidRequest`]。
pub fn resolve_configured_program_in_env(
    raw: &str,
    login_env: &LoginEnvSnapshot,
) -> Result<ResolvedExecutable, DriverError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DriverError::InvalidRequest);
    }
    let path = PathBuf::from(trimmed);

    #[cfg(windows)]
    {
        if has_suspicious_windows_path_syntax(trimmed)
            || is_windows_forbidden_script_extension(&path)
        {
            return Err(DriverError::InvalidRequest);
        }
        if is_windows_cmd_extension(&path) {
            return resolve_windows_cmd_program_in_env(&path, login_env)
                .map_err(|_| DriverError::InvalidRequest);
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
type SingleflightInFlightMap<K, V> = HashMap<K, watch::Receiver<Option<Result<V, DriverError>>>>;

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
            let (tx, rx) = watch::channel(Some(Err(DriverError::InternalUnavailable)));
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
    Follower(watch::Receiver<Option<Result<V, DriverError>>>),
}

/// Leader RAII 守卫：即使提前被取消或 panic 也能确保清理槽位并唤醒全部等待方。
pub struct SingleflightLeaderGuard<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    in_flight: Arc<Mutex<SingleflightInFlightMap<K, V>>>,
    key: K,
    tx: watch::Sender<Option<Result<V, DriverError>>>,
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
    /// 若写入者传入 `Err`，则原样广播并透传该 [`DriverError`]。
    pub fn finish(mut self, result: Result<V, DriverError>) -> Result<V, DriverError> {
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
            let _ = self.tx.send(Some(Err(DriverError::InternalUnavailable)));
        }
    }
}

/// Follower 等待结果（带停机取消保护）。
///
/// # Errors
///
/// 发送端异常关闭或宿主停机取消时返回 [`DriverError::InternalUnavailable`]。
pub async fn await_singleflight_follower<V: Clone>(
    mut rx: watch::Receiver<Option<Result<V, DriverError>>>,
    shutdown: &CancellationToken,
) -> Result<V, DriverError> {
    loop {
        if let Some(res) = rx.borrow_and_update().clone() {
            return res;
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err(DriverError::InternalUnavailable),
            changed = rx.changed() => {
                if changed.is_err() {
                    return Err(DriverError::InternalUnavailable);
                }
            }
        }
    }
}

/// 将协议中立的下行风控/鉴权提示映射为单次返回的公开 [`DriverError`]（零跨会话锁死）。
#[must_use]
pub const fn map_error_hint_to_category(hint: DriverErrorHint) -> Option<DriverError> {
    match hint {
        DriverErrorHint::AuthInvalid => Some(DriverError::HarnessAuthRequired),
        DriverErrorHint::PolicyRestricted => Some(DriverError::HarnessTosRestricted),
        DriverErrorHint::RateLimited | DriverErrorHint::QuotaExceeded => {
            Some(DriverError::HarnessQuotaExhausted)
        }
        DriverErrorHint::None => None,
    }
}

/// 返回针对单次风控或鉴权提示的安全白名单说明文案（严禁包含原始错误正文或秘文）。
#[must_use]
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

#[derive(Clone)]
pub struct LaunchSettings {
    pub enabled: bool,
    pub custom_program: Option<String>,
    pub custom_args: Option<Vec<String>>,
}
type LaunchReader = dyn Fn(&str) -> LaunchSettings + Send + Sync;
#[derive(Default)]
pub struct HarnessRuntimeStore {
    pub(crate) reader: Option<Arc<LaunchReader>>,
    pub data_dir: Option<PathBuf>,
    pub entries: HashMap<String, LaunchSettings>,
}
impl HarnessRuntimeStore {
    /// 排队与换代重试只保留读取能力，每次实际解析命令时获取已发布的单项快照。
    #[must_use]
    pub fn with_reader(
        data_dir: Option<PathBuf>,
        reader: impl Fn(&str) -> LaunchSettings + Send + Sync + 'static,
    ) -> Self {
        Self {
            reader: Some(Arc::new(reader)),
            data_dir,
            entries: HashMap::new(),
        }
    }
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
    #[must_use]
    pub fn get_or_default(&self, id: &str) -> LaunchSettings {
        if let Some(read) = &self.reader {
            return read(id);
        }
        self.entries.get(id).cloned().unwrap_or(LaunchSettings {
            enabled: true,
            custom_program: None,
            custom_args: None,
        })
    }
}
