//! 桌面多节点远程客户端连接池（Direct TLS 1.3 Only + SPKI 固定 + 1A ES256 JWS + 2A 配对 + 方案 A+ 探活）。
//!
//! # 安全与协议红线
//! - 严格仅使用 TLS 1.3（`rustls::version::TLS13` + `ring` 后端）并对叶证书 SPKI 做常量时间比对；
//! - `WebSocketConfig` 对齐服务端 `256 KiB`（`MAX_CONTROL_FRAME_BYTES`）帧与消息硬上限；
//! - 严禁在本模块保存或向 IPC 透传 `pairingToken`、`pollToken`、设备私钥与 ES256 JWS 原文；
//! - 依据权威 `Welcome.nodeId` 严格拦截与当前本机宿主 `local_node_id` 相同的自连回环；
//! - 仅对 `network_unreachable` 执行有界退避重连，对 `tls_spki_mismatch`、`auth_rejected`、`self_loopback`、`protocol_incompatible` 停止重连计数恒为 `0`。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::validate_blob_id;
use auriga_client::device_auth::format_fingerprint_grouped;
use auriga_client::remote::{
    ConnectFailure, RemoteConnection,
    access::{self, AccessError, BlobAccess, Scope},
    https::RemoteHttpsResponse,
    pump::{NodeCommandControl, run_ws_pump_loop},
};
use auriga_platform::PlatformError;
use auriga_platform::keyvault::{KeyPurpose, KeyVaultPolicy, PlatformSigningKey, load_or_init_key};
use auriga_platform::net_watch::{NetworkChangeSink, NetworkChangeWatcher};
use auriga_protocol::sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;
use auriga_protocol::sideband::StagedBlobInfo;
use auriga_protocol::{
    ClientFrame, ClientKind, ContractErrorCategory, DeviceAssertion, PairingRequestStatusWire,
    ServerFrame,
};
use bytes::Bytes;
use http::StatusCode;
use serde::Serialize;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use crate::blob_read::sniff_safe_content_type_bytes;
use crate::desktop::attached_pipe::DesktopClientSlot;
use crate::desktop::blob_protocol::BlobProtocolResponse;
use crate::desktop::client_config::{
    DesktopClientConfig, RemoteDisconnectCategory, RemoteNodeConnectionStatus, RemoteNodeSnapshot,
    SavedRemoteNode, load_desktop_client_config, save_desktop_client_config_atomic,
};
use crate::keyvault_adapter::{build_keyvault_policy, map_key_protection_level};
use auriga_platform::redaction::redact_sensitive_text;
use auriga_protocol::sideband::RemotePairingSubmitOutcome;

pub use auriga_client::remote::access::{
    ParsedPairingCode, parse_and_normalize_remote_url, parse_pairing_code,
};
const RECONNECT_BACKOFF_MS: &[u64] = &[200, 500, 1000, 2000, 5000];
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_RECENT_INBOUND_SKIP: Duration = Duration::from_secs(1);
const DEFAULT_REGULAR_PING_INTERVAL: Duration = Duration::from_secs(15);
const WALL_CLOCK_POLL_INTERVAL: Duration = Duration::from_secs(2);
const WALL_CLOCK_JUMP_THRESHOLD: Duration = Duration::from_secs(5);
const NETWORK_WATCH_DEBOUNCE: Duration = Duration::from_millis(300);

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(1);

/// 桌面设备密钥初始化策略参数。
#[derive(Clone, Debug)]
pub struct DesktopDeviceKeyPolicy {
    /// 桌面数据目录（密钥槽位绑定根）。
    pub data_dir: std::path::PathBuf,
    /// 是否优先尝试硬件保护。
    pub prefer_hardware: bool,
    /// Linux 无可用密钥环时是否允许显式降级为 `0600` 文件。
    pub allow_linux_keyfile_fallback: bool,
    /// 测试用隔离命名空间。
    pub isolated_namespace: Option<String>,
}

impl DesktopDeviceKeyPolicy {
    /// 构建生产默认策略。
    #[must_use]
    pub fn for_data_dir(
        data_dir: impl Into<std::path::PathBuf>,
        allow_linux_keyfile_fallback: bool,
    ) -> Self {
        Self {
            data_dir: data_dir.into(),
            prefer_hardware: true,
            allow_linux_keyfile_fallback,
            isolated_namespace: None,
        }
    }

    fn to_platform_policy(&self) -> KeyVaultPolicy {
        build_keyvault_policy(
            &self.data_dir,
            self.prefer_hardware,
            self.allow_linux_keyfile_fallback,
            self.isolated_namespace.clone(),
        )
    }
}

/// 远程节点连接池行为参数（生产使用默认值，测试可按需缩短心跳周期或注入失败监听器）。
#[derive(Clone, Debug)]
pub struct RemotePoolOptions {
    /// 常规 WebSocket Ping 保活周期（默认 `15 s`）。
    pub regular_ping_interval: Duration,
    /// 短超时 Ping 探测超时（默认 `2 s`）。
    pub probe_timeout: Duration,
    /// 最近入站活动免探测抑制窗（默认 `1 s`）。
    pub probe_recent_skip: Duration,
    /// 测试可注入模拟网络监听初始化失败的错误，用于验证静默降级不阻塞启动。
    pub simulated_net_watch_error: Option<String>,
}

impl Default for RemotePoolOptions {
    fn default() -> Self {
        Self {
            regular_ping_interval: DEFAULT_REGULAR_PING_INTERVAL,
            probe_timeout: PROBE_TIMEOUT,
            probe_recent_skip: PROBE_RECENT_INBOUND_SKIP,
            simulated_net_watch_error: None,
        }
    }
}

/// 主窗口远程事件发射抽象（解耦 Tauri `AppHandle` 便于端到端测试）。
pub trait RemoteEventEmitter: Send + Sync + 'static {
    /// 定向向主窗口发射远程服务端协议控制帧。
    fn emit_remote_frame(&self, node_id: &str, _generation: u64, frame: &ServerFrame);
    /// 定向向主窗口发射远程节点连接状态快照。
    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot);
}

/// 默认空事件发射器（供未挂载主窗口前的测试场景使用）。
#[derive(Debug, Default)]
pub struct NoopRemoteEventEmitter;

impl RemoteEventEmitter for NoopRemoteEventEmitter {
    fn emit_remote_frame(&self, _node_id: &str, _generation: u64, _frame: &ServerFrame) {}

    fn emit_remote_node_state(&self, _snapshot: &RemoteNodeSnapshot) {}
}

/// 桌面设备脱敏公开身份信息（绝对不含私钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopDeviceIdentity {
    /// 派生设备标识（`node_...`）。
    pub device_id: String,
    /// 标准 Base64 编码 P-256 SPKI 公钥。
    pub public_key_b64: String,
    /// 生效密钥保护级别标识（`hardware_non_exportable` / `os_protected_user_store` / `degraded_key_file`）。
    pub protection_level: String,
}

/// 返回给前端的脱敏配对码预览（物理不含 `pairingToken`）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCodePreview {
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 规范化目标访问地址。
    pub url: String,
    /// 64 位小写十六进制 SPKI 指纹。
    pub spki_sha256: String,
    /// 4 字符分组展示 SPKI 指纹。
    pub spki_grouped_fingerprint: String,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 提交 2A 配对后的脱敏响应（`pollToken` 仅存 Rust 内存，绝对不跨越 IPC）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSubmitView {
    /// 不透明本地轮询会话 ID。
    pub pairing_session_id: String,
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 远端分配的待审请求 ID。
    pub request_id: String,
    /// 当前审批状态（`pending`）。
    pub status: PairingRequestStatusWire,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 轮询 2A 配对状态的返回结果。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingPollView {
    /// 本地轮询会话 ID。
    pub pairing_session_id: String,
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 远端请求 ID。
    pub request_id: String,
    /// 当前状态（`pending` / `approved` / `rejected` / `expired`）。
    pub status: PairingRequestStatusWire,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
    /// 批准后自动写入配置并生成的远程节点快照（仅 `approved` 时返回）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<RemoteNodeSnapshot>,
}

struct PairingSessionEntry {
    receipt: RemotePairingSubmitOutcome,
    node_id: String,
    label: String,
    url: String,
    authority: String,
    server_host: String,
    spki_sha256: String,
}

struct ActiveNodeRuntime {
    cmd_tx: mpsc::Sender<NodeCommandControl>,
    cancel: CancellationToken,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
}

struct BlobProxyTarget {
    authority: String,
    server_host: String,
    spki_sha256: String,
    assertion: DeviceAssertion,
    generation: u64,
}

struct ConnectAttempt {
    saved: SavedRemoteNode,
    authority: String,
    server_host: String,
    generation: u64,
}

struct ManagedNodeEntry {
    saved: SavedRemoteNode,
    authority: String,
    server_host: String,
    status: RemoteNodeConnectionStatus,
    disconnect_category: Option<RemoteDisconnectCategory>,
    error_message: Option<String>,
    granted_scope: Option<String>,
    accepted_features: Vec<String>,
    auto_reconnect_attempts: u64,
    connection_generation: u64,
    desired_connected: bool,
    active: Option<ActiveNodeRuntime>,
    ping_sent_total: u64,
    reconnect_task_active: bool,
    task_cancel: CancellationToken,
}

impl ManagedNodeEntry {
    fn from_saved(saved: SavedRemoteNode) -> Result<Self, String> {
        let (canonical_url, authority, server_host) = parse_and_normalize_remote_url(&saved.url)?;
        let mut normalized = saved;
        normalized.url = canonical_url;
        normalized.spki_sha256 = normalized.spki_sha256.trim().to_ascii_lowercase();
        Ok(Self {
            saved: normalized,
            authority,
            server_host,
            status: RemoteNodeConnectionStatus::Disconnected,
            disconnect_category: None,
            error_message: None,
            granted_scope: None,
            accepted_features: Vec::new(),
            auto_reconnect_attempts: 0,
            connection_generation: 0,
            desired_connected: false,
            active: None,
            ping_sent_total: 0,
            reconnect_task_active: false,
            task_cancel: CancellationToken::new(),
        })
    }

    fn snapshot(&self) -> RemoteNodeSnapshot {
        RemoteNodeSnapshot {
            node_id: self.saved.node_id.clone(),
            label: self.saved.label.clone(),
            url: self.saved.url.clone(),
            spki_sha256: self.saved.spki_sha256.clone(),
            spki_grouped_fingerprint: format_fingerprint_grouped(&self.saved.spki_sha256),
            status: self.status,
            disconnect_category: self.disconnect_category,
            error_message: self.error_message.clone(),
            granted_scope: self.granted_scope.clone(),
            accepted_features: self.accepted_features.clone(),
            auto_reconnect_attempts: self.auto_reconnect_attempts,
            connection_generation: self.connection_generation,
            added_at_ms: self.saved.added_at_ms,
        }
    }
}

struct PoolNetWatchSink {
    probe_notify: Arc<Notify>,
}

impl NetworkChangeSink for PoolNetWatchSink {
    fn on_network_changed(&self) {
        self.probe_notify.notify_one();
    }
}

/// 桌面端多节点远程客户端池：管理设备身份、2A 配对、TLS 1.3 SPKI 固定长连接、方案 A+ 探活及安全 `Blob` 代理。
pub struct RemoteNodePool {
    next_generation: AtomicU64,
    data_dir: std::path::PathBuf,
    key_policy: DesktopDeviceKeyPolicy,
    options: RemotePoolOptions,
    // 未设置表示生产窗口仍在附着。只有显式的 None 允许隔离测试不接本机宿主。
    local_slot: OnceLock<Option<Arc<DesktopClientSlot>>>,
    emitter: Arc<RwLock<Arc<dyn RemoteEventEmitter>>>,
    device_key: Mutex<Option<Arc<PlatformSigningKey>>>,
    device_key_error: Mutex<Option<String>>,
    nodes: Arc<Mutex<HashMap<String, ManagedNodeEntry>>>,
    pairing_sessions: Mutex<HashMap<String, PairingSessionEntry>>,
    pool_cancel: CancellationToken,
    probe_notify: Arc<Notify>,
    base_instant: Instant,
    wall_clock_state: Mutex<(SystemTime, Instant)>,
    net_watcher: Mutex<Option<NetworkChangeWatcher>>,
    rt: Mutex<Option<tokio::runtime::Runtime>>,
}

impl RemoteNodePool {
    /// 初始化桌面多节点连接池并同步尝试加载/初始化桌面设备签名密钥（失败不阻塞窗口启动）。
    #[must_use]
    pub fn new(
        data_dir: impl Into<std::path::PathBuf>,
        key_policy: DesktopDeviceKeyPolicy,
        local_slot: Option<Arc<DesktopClientSlot>>,
        emitter: Arc<dyn RemoteEventEmitter>,
        initial_config: &DesktopClientConfig,
        options: &RemotePoolOptions,
    ) -> Arc<Self> {
        let pool = Self::for_window(
            data_dir,
            key_policy,
            local_slot,
            emitter,
            initial_config,
            options,
        );
        pool.initialize_device_identity();
        pool
    }

    /// 与窗口创建并行时，调用方应在显示窗口前完成设备身份初始化。
    #[must_use]
    pub fn for_window(
        data_dir: impl Into<std::path::PathBuf>,
        key_policy: DesktopDeviceKeyPolicy,
        local_slot: Option<Arc<DesktopClientSlot>>,
        emitter: Arc<dyn RemoteEventEmitter>,
        initial_config: &DesktopClientConfig,
        options: &RemotePoolOptions,
    ) -> Arc<Self> {
        let pool = Self::for_pending_window(data_dir, key_policy, emitter, initial_config, options);
        let _ = pool.local_slot.set(local_slot);
        pool
    }

    /// 允许设备身份初始化与本机附着并行，在绑定本机槽位前拒绝远程配对和连接。
    #[must_use]
    pub fn for_pending_window(
        data_dir: impl Into<std::path::PathBuf>,
        key_policy: DesktopDeviceKeyPolicy,
        emitter: Arc<dyn RemoteEventEmitter>,
        initial_config: &DesktopClientConfig,
        options: &RemotePoolOptions,
    ) -> Arc<Self> {
        let data_dir = data_dir.into();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("auriga-remote-pool")
            .build()
            .ok();

        let mut nodes_map = HashMap::new();
        for saved in &initial_config.remote_nodes {
            if let Ok(entry) = ManagedNodeEntry::from_saved(saved.clone()) {
                nodes_map.insert(entry.saved.node_id.clone(), entry);
            }
        }

        let pool_cancel = CancellationToken::new();
        let probe_notify = Arc::new(Notify::new());
        let now_sys = SystemTime::now();
        let now_mono = Instant::now();

        let pool = Arc::new(Self {
            data_dir,
            key_policy,
            options: options.clone(),
            local_slot: OnceLock::new(),
            emitter: Arc::new(RwLock::new(emitter)),
            device_key: Mutex::new(None),
            device_key_error: Mutex::new(None),
            next_generation: AtomicU64::new(1),
            nodes: Arc::new(Mutex::new(nodes_map)),
            pairing_sessions: Mutex::new(HashMap::new()),
            pool_cancel,
            probe_notify: Arc::clone(&probe_notify),
            base_instant: now_mono,
            wall_clock_state: Mutex::new((now_sys, now_mono)),
            net_watcher: Mutex::new(None),
            rt: Mutex::new(rt),
        });

        pool.start_background_monitors(options);
        pool
    }

    fn start_background_monitors(self: &Arc<Self>, options: &RemotePoolOptions) {
        let sink = Arc::new(PoolNetWatchSink {
            probe_notify: Arc::clone(&self.probe_notify),
        });
        let watch_res = if let Some(sim_err) = &options.simulated_net_watch_error {
            NetworkChangeWatcher::start_with_backend_for_test(
                NETWORK_WATCH_DEBOUNCE,
                sink,
                Some(PlatformError::KeyVaultOperationFailed {
                    reason: sim_err.clone(),
                }),
            )
            .map(|(w, _)| w)
        } else {
            NetworkChangeWatcher::start(NETWORK_WATCH_DEBOUNCE, sink)
        };
        match watch_res {
            Ok(watcher) => {
                if let Ok(mut g) = self.net_watcher.lock() {
                    *g = Some(watcher);
                }
            }
            Err(err) => {
                let safe_msg = redact_sensitive_text(&err.to_string());
                tracing::warn!(
                    "系统网络路由变动监听器初始化失败，已自动降级为墙钟跳变与前台探测：{safe_msg}"
                );
            }
        }

        let rt_handle = self
            .rt
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.handle().clone()));
        if let Some(handle) = rt_handle {
            let pool_for_probe = Arc::downgrade(self);
            let cancel_for_probe = self.pool_cancel.clone();
            let notify_for_probe = Arc::clone(&self.probe_notify);
            handle.spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        () = cancel_for_probe.cancelled() => break,
                        () = notify_for_probe.notified() => {
                            if let Some(p) = pool_for_probe.upgrade() {
                                p.probe_all_connections();
                            } else {
                                break;
                            }
                        }
                    }
                }
            });

            let pool_for_clock = Arc::downgrade(self);
            let cancel_for_clock = self.pool_cancel.clone();
            handle.spawn(async move {
                let mut ticker = tokio::time::interval(WALL_CLOCK_POLL_INTERVAL);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        biased;
                        () = cancel_for_clock.cancelled() => break,
                        _ = ticker.tick() => {
                            if let Some(p) = pool_for_clock.upgrade() {
                                p.check_wall_clock_jump(SystemTime::now(), Instant::now());
                            } else {
                                break;
                            }
                        }
                    }
                }
            });
        }
    }

    /// 评估墙钟与单调时钟样本差：仅当正向跳变超过 `5s` 才触发休眠恢复探活；回拨仅重锚基线不误判。
    pub fn check_wall_clock_jump(&self, now_sys: SystemTime, now_mono: Instant) -> bool {
        let should_probe = {
            let mut guard = self
                .wall_clock_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (prev_sys, prev_mono) = *guard;
            *guard = (now_sys, now_mono);

            let d_mono = now_mono.saturating_duration_since(prev_mono);
            match now_sys.duration_since(prev_sys) {
                Ok(d_sys) => d_sys > d_mono.saturating_add(WALL_CLOCK_JUMP_THRESHOLD),
                // NTP 或系统校时导致时间回拨：只重新锚定基线，绝不 panic 或误触发探活。
                Err(_) => false,
            }
        };
        if should_probe {
            self.probe_all_connections();
        }
        should_probe
    }

    /// 替换运行期主窗口事件发射器（供 Tauri `setup` 完成后绑定真实窗口句柄）。
    pub fn set_event_emitter(&self, emitter: Arc<dyn RemoteEventEmitter>) {
        if let Ok(mut g) = self.emitter.write() {
            *g = emitter;
        }
    }

    /// 在本机握手后完成唯一一次绑定。若已绑定则保持原槽位并返回 false。
    #[must_use]
    pub fn set_local_slot(&self, slot: Arc<DesktopClientSlot>) -> bool {
        self.local_slot.set(Some(slot)).is_ok()
    }

    fn bound_slot(&self) -> Result<Option<&DesktopClientSlot>, String> {
        self.local_slot
            .get()
            .map(Option::as_deref)
            .ok_or_else(|| "本机宿主连接尚未就绪".to_owned())
    }

    fn current_local_node_id(&self) -> Result<Option<String>, String> {
        Ok(self
            .bound_slot()?
            .map(DesktopClientSlot::current_local_node_id))
    }

    fn emit_frame(&self, node_id: &str, generation: u64, frame: &ServerFrame) {
        if let Ok(g) = self.emitter.read() {
            g.emit_remote_frame(node_id, generation, frame);
        }
    }

    fn emit_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        if let Ok(g) = self.emitter.read() {
            g.emit_remote_node_state(snapshot);
        }
    }

    /// 初始化失败时保留本机工作台，并通过身份快照报告脱敏错误。
    pub fn initialize_device_identity(&self) {
        if let Err(msg) = self.ensure_device_key() {
            tracing::warn!("初始化桌面设备密钥失败（不阻塞窗口启动）：{msg}");
        }
    }

    /// 返回已缓存或按需初始化的脱敏桌面设备身份。
    pub fn desktop_identity_snapshot(&self) -> (Option<DesktopDeviceIdentity>, Option<String>) {
        if let Ok(g) = self.device_key.lock()
            && let Some(key) = g.as_ref()
        {
            return (Some(identity_from_key(key)), None);
        }
        match self.ensure_device_key() {
            Ok(k) => (Some(identity_from_key(&k)), None),
            Err(err) => (None, Some(err)),
        }
    }

    /// 懒加载或初始化桌面设备签名密钥。
    ///
    /// # Errors
    ///
    /// 系统密钥保管不可用（如 Linux 无密钥环且未授权降级）时返回脱敏错误。
    pub fn ensure_device_key(&self) -> Result<Arc<PlatformSigningKey>, String> {
        // 窗口首帧与启动线程可能同时请求身份，同一连接池只生成一次。
        let mut cached = self
            .device_key
            .lock()
            .map_err(|_| "桌面设备密钥缓存不可用".to_owned())?;
        if let Some(k) = cached.as_ref() {
            return Ok(Arc::clone(k));
        }
        let policy = self.key_policy.to_platform_policy();
        match load_or_init_key(KeyPurpose::DesktopDevice, &policy) {
            Ok(key) => {
                let arc_key = Arc::new(key);
                *cached = Some(Arc::clone(&arc_key));
                if let Ok(mut err_g) = self.device_key_error.lock() {
                    *err_g = None;
                }
                Ok(arc_key)
            }
            Err(err) => {
                let msg = redact_sensitive_text(&err.to_string());
                if let Ok(mut err_g) = self.device_key_error.lock() {
                    *err_g = Some(msg.clone());
                }
                Err(msg)
            }
        }
    }

    /// 返回当前全部已保存远程节点的最新状态快照列表（按 `nodeId` 升序排列）。
    #[must_use]
    pub fn list_nodes(&self) -> Vec<RemoteNodeSnapshot> {
        let mut out: Vec<RemoteNodeSnapshot> = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(ManagedNodeEntry::snapshot)
            .collect();
        out.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        out
    }

    /// 返回单个远程节点状态快照（测试与状态探测用）。
    #[must_use]
    pub fn node_snapshot(&self, node_id: &str) -> Option<RemoteNodeSnapshot> {
        self.nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(node_id)
            .map(ManagedNodeEntry::snapshot)
    }

    /// 查询指定节点测试观测用已发送 Ping 帧总计数。
    #[must_use]
    pub fn ping_sent_count(&self, node_id: &str) -> u64 {
        let guard = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = guard.get(node_id) else {
            return 0;
        };
        let active_count = entry
            .active
            .as_ref()
            .map_or(0, |a| a.ping_sent_count.load(Ordering::Acquire));
        entry.ping_sent_total.saturating_add(active_count)
    }

    /// 供 `DESK-013` 使用：测试可直连调用模拟外部路由脉冲触发单飞探活。
    #[must_use]
    pub fn test_network_sink_handle(self: &Arc<Self>) -> Arc<dyn NetworkChangeSink> {
        Arc::new(PoolNetWatchSink {
            probe_notify: Arc::clone(&self.probe_notify),
        })
    }

    /// 解析配对码并返回不含 `pairingToken` 的预览信息。
    ///
    /// # Errors
    ///
    /// 配对码非法、包含明文协议或 SPKI 格式错误时返回脱敏错误。
    pub fn preview_pairing_code(raw_code: &str) -> Result<PairingCodePreview, String> {
        let parsed = parse_pairing_code(raw_code)?;
        Ok(PairingCodePreview {
            node_id: parsed.node_id,
            url: parsed.url,
            spki_sha256: parsed.spki_sha256,
            spki_grouped_fingerprint: parsed.spki_grouped_fingerprint,
            expires_at_ms: parsed.expires_at_ms,
        })
    }

    /// 同步阻塞包装：提交 2A 配对请求并保存 `pollToken` 至 Rust 内存。
    ///
    /// # Errors
    ///
    /// 自连拦截、配对码非法、密钥初始化失败或远端拒绝提交时返回脱敏错误。
    pub fn submit_pairing(
        self: &Arc<Self>,
        raw_code: &str,
        label: Option<&str>,
    ) -> Result<PairingSubmitView, String> {
        self.block_on_pool(self.submit_pairing_async(raw_code, label))
    }

    /// 异步版本：向远端 `/api/access/v1/pair` 提交 2A 配对请求（严格遵守 `RemotePairingSubmitInput` 契约）。
    ///
    /// # Errors
    ///
    /// 同 [`Self::submit_pairing`]。
    pub async fn submit_pairing_async(
        self: &Arc<Self>,
        raw_code: &str,
        label: Option<&str>,
    ) -> Result<PairingSubmitView, String> {
        let local_id = self.current_local_node_id()?;
        let parsed = parse_pairing_code(raw_code)?;
        if local_id.is_some_and(|local_id| local_id == parsed.node_id) {
            return Err("self_loopback: 禁止将当前本机宿主添加为远程节点".to_owned());
        }

        let key = self.ensure_device_key()?;
        let device_id = key.metadata().derived_node_id.clone();
        let public_key_b64 = key.metadata().spki_b64.clone();

        let outcome = parsed
            .submit(&device_id, &public_key_b64)
            .await
            .map_err(|e| access_message("提交配对请求失败", &e))?;

        let pairing_session_id = format!(
            "pair-{}-{}",
            std::process::id(),
            SEQ_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let clean_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| parsed.node_id.clone(), str::to_owned);

        let view = PairingSubmitView {
            pairing_session_id: pairing_session_id.clone(),
            node_id: parsed.node_id.clone(),
            request_id: outcome.request_id.clone(),
            status: outcome.status,
            expires_at_ms: outcome.expires_at_ms,
        };

        let entry = PairingSessionEntry {
            receipt: outcome,
            node_id: parsed.node_id,
            label: clean_label,
            url: parsed.url,
            authority: parsed.authority,
            server_host: parsed.server_host,
            spki_sha256: parsed.spki_sha256,
        };
        self.pairing_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(pairing_session_id, entry);

        Ok(view)
    }

    /// 同步阻塞包装：轮询 2A 配对状态；批准后写入 `desktop_client.json` 并自动连入池。
    ///
    /// # Errors
    ///
    /// 轮询会话不存在、远端拒绝或配置文件持久化失败时返回脱敏错误。
    pub fn poll_pairing(
        self: &Arc<Self>,
        pairing_session_id: &str,
    ) -> Result<PairingPollView, String> {
        self.block_on_pool(self.poll_pairing_async(pairing_session_id))
    }

    /// 异步版本：轮询 2A 配对请求状态。
    ///
    /// # Errors
    ///
    /// 同 [`Self::poll_pairing`]。
    pub async fn poll_pairing_async(
        self: &Arc<Self>,
        pairing_session_id: &str,
    ) -> Result<PairingPollView, String> {
        self.bound_slot()?;
        let (request_id, poll_token, node_id, label, url, authority, server_host, spki_sha256) = {
            let guard = self
                .pairing_sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = guard.get(pairing_session_id) else {
                return Err("未找到对应的配对轮询会话（可能已失效或已结束）".to_owned());
            };
            (
                entry.receipt.request_id.clone(),
                entry.receipt.poll_token.clone(),
                entry.node_id.clone(),
                entry.label.clone(),
                entry.url.clone(),
                entry.authority.clone(),
                entry.server_host.clone(),
                entry.spki_sha256.clone(),
            )
        };

        let poll_res = access::poll_pairing(
            &authority,
            &server_host,
            &spki_sha256,
            &request_id,
            &poll_token,
        )
        .await
        .map_err(|e| {
            if matches!(
                e,
                AccessError::Http(StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND)
            ) {
                self.pairing_sessions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(pairing_session_id);
            }
            access_message("查询配对审批状态失败", &e)
        })?;

        if poll_res.status == PairingRequestStatusWire::Pending {
            return Ok(PairingPollView {
                pairing_session_id: pairing_session_id.to_owned(),
                node_id,
                request_id: poll_res.request_id,
                status: poll_res.status,
                expires_at_ms: poll_res.expires_at_ms,
                node: None,
            });
        }

        // 终态：立即清理内存中的 pollToken。
        self.pairing_sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(pairing_session_id);

        if poll_res.status != PairingRequestStatusWire::Approved {
            return Ok(PairingPollView {
                pairing_session_id: pairing_session_id.to_owned(),
                node_id,
                request_id: poll_res.request_id,
                status: poll_res.status,
                expires_at_ms: poll_res.expires_at_ms,
                node: None,
            });
        }

        let saved = SavedRemoteNode {
            node_id: node_id.clone(),
            label,
            url,
            spki_sha256,
            added_at_ms: current_unix_ms(),
        };
        self.upsert_saved_node(&saved)?;
        let snapshot = self.connect_node_async(&node_id).await?;

        Ok(PairingPollView {
            pairing_session_id: pairing_session_id.to_owned(),
            node_id,
            request_id: poll_res.request_id,
            status: PairingRequestStatusWire::Approved,
            expires_at_ms: poll_res.expires_at_ms,
            node: Some(snapshot),
        })
    }

    /// 持久化新增或更新远端节点非敏感元数据，并写入内存节点表。
    ///
    /// # Errors
    ///
    /// URL 非法或写入 `desktop_client.json` 失败时返回错误。
    pub fn upsert_saved_node(&self, saved: &SavedRemoteNode) -> Result<(), String> {
        let mut entry = ManagedNodeEntry::from_saved(saved.clone())?;
        let mut cfg = load_desktop_client_config(&self.data_dir)?;
        if let Some(existing) = cfg
            .remote_nodes
            .iter_mut()
            .find(|n| n.node_id == entry.saved.node_id)
        {
            *existing = entry.saved.clone();
        } else {
            cfg.remote_nodes.push(entry.saved.clone());
        }
        save_desktop_client_config_atomic(&self.data_dir, &cfg)?;

        let mut nodes = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(prev) = nodes.get_mut(&entry.saved.node_id) {
            prev.saved = entry.saved;
            prev.authority = entry.authority;
            prev.server_host = entry.server_host;
        } else {
            entry.connection_generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
            nodes.insert(entry.saved.node_id.clone(), entry);
        }
        Ok(())
    }

    /// 启动并等待单个已保存远程节点完成 Direct TLS 1.3 + `Hello`/`Welcome` 首帧握手。
    ///
    /// # Errors
    ///
    /// 节点未知、自连回环、SPKI 固定不匹配、认证拒绝或网络不可达时返回可读分类错误。
    pub fn connect_node(self: &Arc<Self>, node_id: &str) -> Result<RemoteNodeSnapshot, String> {
        self.block_on_pool(self.connect_node_async(node_id))
    }

    /// 异步版本：建连指定远程节点并等待首帧握手完成。
    ///
    /// # Errors
    ///
    /// 同 [`Self::connect_node`]。
    pub async fn connect_node_async(
        self: &Arc<Self>,
        node_id: &str,
    ) -> Result<RemoteNodeSnapshot, String> {
        if self
            .current_local_node_id()?
            .is_some_and(|local_id| local_id == node_id)
        {
            self.mark_self_loopback(node_id, "self_loopback: 目标节点与当前本机宿主一致，已拦截");
            return Err("self_loopback: 目标节点与当前本机宿主相同，禁止自连".to_owned());
        }

        let key = self.ensure_device_key()?;
        let attempt = self.begin_connect_attempt(node_id, None)?;
        self.finish_attempt(attempt, &key).await
    }

    async fn finish_attempt(
        self: &Arc<Self>,
        attempt: ConnectAttempt,
        key: &PlatformSigningKey,
    ) -> Result<RemoteNodeSnapshot, String> {
        let ConnectAttempt {
            saved,
            authority,
            server_host,
            generation,
        } = attempt;
        let node_id = saved.node_id.as_str();
        if self
            .current_local_node_id()?
            .is_some_and(|local_id| local_id == node_id)
        {
            let msg = "self_loopback: 目标节点与当前本机宿主一致，已拦截";
            self.mark_disconnected_with_category(
                node_id,
                generation,
                RemoteDisconnectCategory::SelfLoopback,
                msg,
                false,
            );
            return Err(msg.into());
        }

        match self
            .open_and_handshake_ws(&saved, &authority, &server_host, key)
            .await
        {
            Ok(opened) => {
                self.finalize_connected_node(node_id, &saved, generation, opened)
                    .await
            }
            Err(fail) => {
                let (cat, msg) = map_connect_failure(&fail);
                self.mark_disconnected_with_category(node_id, generation, cat, &msg, false);
                Err(msg)
            }
        }
    }

    fn begin_connect_attempt(
        &self,
        node_id: &str,
        retry_generation: Option<u64>,
    ) -> Result<ConnectAttempt, String> {
        let mut nodes = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = nodes.get_mut(node_id) else {
            return Err(format!("未知远程节点：{node_id}"));
        };
        if let Some(expected) = retry_generation {
            if entry.connection_generation != expected
                || entry.status != RemoteNodeConnectionStatus::Disconnected
                || entry.disconnect_category != Some(RemoteDisconnectCategory::NetworkUnreachable)
                || !entry.desired_connected
                || self.pool_cancel.is_cancelled()
            {
                return Err("重连任务已失效".into());
            }
            entry.auto_reconnect_attempts = entry.auto_reconnect_attempts.saturating_add(1);
        }
        entry.task_cancel.cancel();
        if let Some(active) = entry.active.take() {
            entry.ping_sent_total = entry
                .ping_sent_total
                .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
            active.cancel.cancel();
        }
        entry.task_cancel = CancellationToken::new();
        entry.desired_connected = true;
        entry.reconnect_task_active = false;
        entry.connection_generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        entry.status = RemoteNodeConnectionStatus::Connecting;
        entry.disconnect_category = None;
        entry.error_message = None;
        let snap = entry.snapshot();
        let attempt = ConnectAttempt {
            saved: entry.saved.clone(),
            authority: entry.authority.clone(),
            server_host: entry.server_host.clone(),
            generation: entry.connection_generation,
        };
        drop(nodes);
        self.emit_node_state(&snap);
        Ok(attempt)
    }

    async fn finalize_connected_node(
        self: &Arc<Self>,
        node_id: &str,
        saved: &SavedRemoteNode,
        generation: u64,
        opened: OpenedWsConnection,
    ) -> Result<RemoteNodeSnapshot, String> {
        let OpenedWsConnection {
            ws,
            welcome,
            active_cancel,
            cmd_tx,
            cmd_rx,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        } = opened;

        if welcome.node_id != saved.node_id {
            auriga_client::remote::close(ws).await;
            let msg = format!(
                "auth_rejected: 远端 Welcome.nodeId ({}) 与预期 ({}) 不一致",
                welcome.node_id, saved.node_id
            );
            self.mark_disconnected_with_category(
                node_id,
                generation,
                RemoteDisconnectCategory::AuthRejected,
                &msg,
                false,
            );
            return Err(msg);
        }
        if self
            .current_local_node_id()?
            .is_some_and(|local_id| welcome.node_id == local_id)
        {
            auriga_client::remote::close(ws).await;
            let msg = "self_loopback: 远端 Welcome.nodeId 与当前本机宿主相同，已发送 Close 帧断开"
                .to_owned();
            self.mark_disconnected_with_category(
                node_id,
                generation,
                RemoteDisconnectCategory::SelfLoopback,
                &msg,
                false,
            );
            return Err(msg);
        }

        let scope_str = access_scope_to_str(welcome.granted_scope);
        let (task_cancel, snap) = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return Err("节点在握手期间已被移除".to_owned());
            };
            if entry.connection_generation != generation {
                return Err("节点连接已被更新的重连任务取代".to_owned());
            }
            entry.status = RemoteNodeConnectionStatus::Connected;
            entry.disconnect_category = None;
            entry.error_message = None;
            entry.granted_scope = Some(scope_str.to_owned());
            entry.accepted_features = welcome.accepted_features;
            entry.active = Some(ActiveNodeRuntime {
                cmd_tx,
                cancel: active_cancel,
                last_inbound_ms: Arc::clone(&last_inbound_ms),
                probe_in_flight: Arc::clone(&probe_in_flight),
                ping_sent_count: Arc::clone(&ping_sent_count),
            });
            (entry.task_cancel.clone(), entry.snapshot())
        };
        self.emit_node_state(&snap);

        self.spawn_ws_pump(
            Arc::clone(self),
            saved.node_id.clone(),
            generation,
            ws,
            cmd_rx,
            task_cancel,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        );
        Ok(snap)
    }

    /// 供池启动或测试触发自动重连（对全部已保存节点尝试建连）。
    pub fn connect_all_saved(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let pool = Arc::clone(self);
            if let Ok(g) = self.rt.lock()
                && let Some(rt) = g.as_ref()
            {
                rt.spawn(async move {
                    let _ = pool.connect_node_async(&id).await;
                });
            }
        }
    }

    /// 主动断开指定远程节点（停止自动重连并置为 `user_disconnected`）。
    pub fn disconnect_node(&self, node_id: &str) {
        let snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            entry.desired_connected = false;
            entry.reconnect_task_active = false;
            entry.connection_generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
            entry.task_cancel.cancel();
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                let tx = active.cmd_tx.clone();
                let cancel = active.cancel.clone();
                drop(tx);
                cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(RemoteDisconnectCategory::UserDisconnected);
            entry.error_message = Some("用户已主动断开远程连接".to_owned());
            entry.snapshot()
        };
        self.emit_node_state(&snap);
    }

    /// 从客户端配置与连接池中移除指定远程节点并断开其传输句柄。
    ///
    /// # Errors
    ///
    /// 更新 `desktop_client.json` 失败时返回错误。
    pub fn remove_node(&self, node_id: &str) -> Result<(), String> {
        let removed_snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(mut entry) = nodes.remove(node_id) {
                entry.desired_connected = false;
                entry.task_cancel.cancel();
                if let Some(active) = entry.active.take() {
                    active.cancel.cancel();
                }
                Some(entry.snapshot())
            } else {
                None
            }
        };

        let mut cfg = load_desktop_client_config(&self.data_dir)?;
        let before = cfg.remote_nodes.len();
        cfg.remote_nodes.retain(|n| n.node_id != node_id);
        if cfg.remote_nodes.len() != before {
            save_desktop_client_config_atomic(&self.data_dir, &cfg)?;
        }

        if let Some(mut snap) = removed_snap {
            snap.status = RemoteNodeConnectionStatus::Disconnected;
            snap.disconnect_category = Some(RemoteDisconnectCategory::UserDisconnected);
            snap.error_message = Some("节点已移除".to_owned());
            self.emit_node_state(&snap);
        }
        Ok(())
    }

    /// 启用本机宿主后立即排查并踢除池内相同 `nodeId` 的自连远程连接（取消连接并停止重连）。
    pub fn disconnect_self_loopback(&self, local_node_id: &str) {
        self.mark_self_loopback(
            local_node_id,
            "self_loopback: 已启用同节点本机宿主，已踢除自连远程会话",
        );
    }

    fn mark_self_loopback(&self, node_id: &str, message: &str) {
        let maybe_snap = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            entry.desired_connected = false;
            entry.reconnect_task_active = false;
            entry.connection_generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
            entry.task_cancel.cancel();
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                active.cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(RemoteDisconnectCategory::SelfLoopback);
            entry.error_message = Some(message.to_owned());
            Some(entry.snapshot())
        };
        if let Some(snap) = maybe_snap {
            self.emit_node_state(&snap);
        }
    }

    /// 向指定已连接远程节点发送一条控制帧。
    ///
    /// # Errors
    ///
    /// 节点未就绪、未知或发送队列关闭时返回脱敏错误。
    pub async fn send_frame(&self, node_id: &str, frame: ClientFrame) -> Result<(), String> {
        self.enqueue_frame(node_id, None, frame).await
    }

    /// 向桌面桥接绑定的连接发送帧。
    ///
    /// # Errors
    /// 旧连接、节点不可用或队列已满时拒绝。
    pub async fn send_frame_for_generation(
        &self,
        node_id: &str,
        generation: u64,
        frame: ClientFrame,
    ) -> Result<(), String> {
        self.enqueue_frame(node_id, Some(generation), frame).await
    }

    async fn enqueue_frame(
        &self,
        node_id: &str,
        generation: Option<u64>,
        frame: ClientFrame,
    ) -> Result<(), String> {
        let tx = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get(node_id) else {
                return Err("未发送：未知远程节点".into());
            };
            if generation.is_some_and(|g| g != entry.connection_generation) {
                return Err("未发送：远程连接已更换".into());
            }
            if entry.status != RemoteNodeConnectionStatus::Connected {
                return Err(format!("未发送：远程节点 {node_id} 当前未连接"));
            }
            entry
                .active
                .as_ref()
                .map(|a| a.cmd_tx.clone())
                .ok_or_else(|| format!("未发送：远程节点 {node_id} 通道不可用"))?
        };
        NodeCommandControl::send(&tx, &frame)
            .await
            .map_err(|err| match err {
                auriga_client::Error::NotSent => "未发送：控制帧无效或发送队列不可用".to_owned(),
                _ => "写入中断，命令执行结果未知".to_owned(),
            })
    }

    /// 方案 A+ 四源合一单飞探活：对全部处于 `Connected` 的远程连接发起短超时 `2s` Ping 探测。
    pub fn probe_all_connections(&self) {
        let now_rel_ms = self.relative_ms_now();
        let recent_skip_ms =
            u64::try_from(self.options.probe_recent_skip.as_millis()).unwrap_or(1000);

        let targets: Vec<mpsc::Sender<NodeCommandControl>> = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            nodes
                .values()
                .filter_map(|entry| {
                    if entry.status != RemoteNodeConnectionStatus::Connected {
                        return None;
                    }
                    let active = entry.active.as_ref()?;
                    let last_ms = active.last_inbound_ms.load(Ordering::Acquire);
                    if now_rel_ms.saturating_sub(last_ms) < recent_skip_ms {
                        return None;
                    }
                    if active.probe_in_flight.load(Ordering::Acquire) {
                        return None;
                    }
                    Some(active.cmd_tx.clone())
                })
                .collect()
        };

        for tx in targets {
            let _ = tx.try_send(NodeCommandControl::ProbeNow);
        }
    }

    /// 为远端节点代理 `auriga-blob` 下行读取（不写盘缓存、强制 MIME 白名单 + offset-0 魔数复检 + 2 MiB 流式上限）。
    pub fn fetch_blob_proxy(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        range: Option<&str>,
        main_origin: &str,
    ) -> BlobProtocolResponse {
        self.block_on_pool(self.fetch_blob_proxy_async(node_id, blob_id, range, main_origin))
    }

    /// 异步版本：`auriga-blob` 远端代理读取。
    pub async fn fetch_blob_proxy_async(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        range: Option<&str>,
        main_origin: &str,
    ) -> BlobProtocolResponse {
        let headers = blob_security_base_headers(main_origin);
        let BlobProxyTarget {
            authority,
            server_host,
            spki_sha256,
            assertion,
            generation,
        } = match self.prepare_blob_proxy_target(node_id, blob_id, headers.clone()) {
            Ok(target) => target,
            Err(early) => return early,
        };

        let resp = match (BlobAccess {
            authority: &authority,
            server_host: &server_host,
            spki_sha256: &spki_sha256,
            assertion,
        })
        .download(blob_id, range)
        .await
        {
            Ok(r) => r,
            Err(AccessError::TooLarge) => {
                return empty_blob_response(413, headers);
            }
            Err(AccessError::Transport(ConnectFailure::SpkiMismatch(msg))) => {
                self.mark_disconnected_with_category(
                    node_id,
                    generation,
                    RemoteDisconnectCategory::TlsSpkiMismatch,
                    &msg,
                    false,
                );
                return empty_blob_response(503, headers);
            }
            Err(_) => {
                return empty_blob_response(503, headers);
            }
        };

        self.build_proxied_blob_response(node_id, generation, headers, resp)
    }

    fn prepare_blob_proxy_target(
        &self,
        node_id: &str,
        blob_id: &str,
        headers: Vec<(&'static str, String)>,
    ) -> Result<BlobProxyTarget, BlobProtocolResponse> {
        if validate_blob_id(blob_id).is_err() {
            return Err(empty_blob_response(400, headers));
        }
        let node_state = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            nodes.get(node_id).map(|entry| {
                (
                    entry.status,
                    entry.disconnect_category,
                    entry.authority.clone(),
                    entry.server_host.clone(),
                    entry.saved.spki_sha256.clone(),
                    entry.connection_generation,
                )
            })
        };
        let Some((status, disc_cat, authority, server_host, spki_sha256, generation)) = node_state
        else {
            return Err(empty_blob_response(404, headers));
        };
        if disc_cat == Some(RemoteDisconnectCategory::AuthRejected) {
            return Err(empty_blob_response(403, headers));
        }
        if status != RemoteNodeConnectionStatus::Connected {
            return Err(empty_blob_response(503, headers));
        }
        let Ok(key) = self.ensure_device_key() else {
            return Err(empty_blob_response(403, headers));
        };
        let Ok(assertion) = sign_assertion(&key, node_id, &spki_sha256, Scope::Blob) else {
            return Err(empty_blob_response(500, headers));
        };
        Ok(BlobProxyTarget {
            authority,
            server_host,
            spki_sha256,
            assertion,
            generation,
        })
    }

    fn build_proxied_blob_response(
        self: &Arc<Self>,
        node_id: &str,
        generation: u64,
        mut headers: Vec<(&'static str, String)>,
        resp: RemoteHttpsResponse,
    ) -> BlobProtocolResponse {
        match resp.status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                self.mark_disconnected_with_category(
                    node_id,
                    generation,
                    RemoteDisconnectCategory::AuthRejected,
                    "远端拒绝了 Blob 读取鉴权（设备可能已被撤销）",
                    false,
                );
                empty_blob_response(403, headers)
            }
            _ if !self.still_connected(node_id, generation) => empty_blob_response(503, headers),
            StatusCode::NOT_FOUND => empty_blob_response(404, headers),
            StatusCode::PAYLOAD_TOO_LARGE => empty_blob_response(413, headers),
            StatusCode::RANGE_NOT_SATISFIABLE => {
                if let Some(cr) = resp.content_range {
                    headers.push(("Content-Range", cr));
                }
                empty_blob_response(416, headers)
            }
            StatusCode::OK | StatusCode::PARTIAL_CONTENT => {
                let code = resp.status.as_u16();
                let safe_mime = sanitize_proxied_blob_mime(
                    code,
                    resp.content_type.as_deref(),
                    resp.content_range.as_deref(),
                    &resp.body,
                );
                headers.push(("Content-Type", safe_mime));
                if let Some(cr) = resp.content_range {
                    headers.push(("Content-Range", cr));
                }
                BlobProtocolResponse {
                    status: code,
                    headers,
                    body: resp.body,
                }
            }
            _ => empty_blob_response(502, headers),
        }
    }

    /// 向上传到指定已连接远程节点的 `/api/access/v1/blobs` 暂存临时附件（`<= 16 MiB`）。
    ///
    /// # Errors
    ///
    /// 超限、节点未连接、鉴权拒绝或网络失败时返回脱敏错误。
    pub fn stage_remote_blob(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, String> {
        if bytes.len() > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
            return Err(format!(
                "临时附件字节数 {} 超过硬上限 {} 字节",
                bytes.len(),
                DEFAULT_MAX_EPHEMERAL_BLOB_BYTES
            ));
        }
        let body = Bytes::copy_from_slice(bytes);
        self.block_on_pool(self.stage_remote_blob_async(node_id, blob_id, media_type, body))
    }

    /// 异步版本：上传临时附件至远程节点。
    ///
    /// # Errors
    ///
    /// 同 [`Self::stage_remote_blob`]。
    pub async fn stage_remote_blob_async(
        self: &Arc<Self>,
        node_id: &str,
        blob_id: &str,
        media_type: &str,
        bytes: Bytes,
    ) -> Result<StagedBlobInfo, String> {
        if bytes.len() > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
            return Err(format!(
                "临时附件字节数 {} 超过硬上限 {} 字节",
                bytes.len(),
                DEFAULT_MAX_EPHEMERAL_BLOB_BYTES
            ));
        }
        validate_blob_id(blob_id).map_err(|err| format!("非法 blobId：{err}"))?;

        let (status, authority, server_host, spki_sha256, generation) = {
            let nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get(node_id) else {
                return Err(format!("未知远程节点：{node_id}"));
            };
            (
                entry.status,
                entry.authority.clone(),
                entry.server_host.clone(),
                entry.saved.spki_sha256.clone(),
                entry.connection_generation,
            )
        };
        if status != RemoteNodeConnectionStatus::Connected {
            return Err(format!("远程节点 {node_id} 未连接，无法上传临时附件"));
        }

        let key = self.ensure_device_key()?;
        let assertion = sign_assertion(&key, node_id, &spki_sha256, Scope::Blob)
            .map_err(|e| access_message("附件签名失败", &e))?;
        let staged = BlobAccess {
            authority: &authority,
            server_host: &server_host,
            spki_sha256: &spki_sha256,
            assertion,
        }
        .stage(blob_id, media_type, bytes)
        .await
        .map_err(|e| {
            if matches!(
                e,
                AccessError::Http(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
            ) {
                self.mark_disconnected_with_category(
                    node_id,
                    generation,
                    RemoteDisconnectCategory::AuthRejected,
                    "远端拒绝上传附件（未授权或设备已被撤销）",
                    false,
                );
            }
            access_message("远端暂存临时附件失败", &e)
        })?;

        if !self.still_connected(node_id, generation) {
            return Err("上传期间远程连接已更换，暂存结果未知".into());
        }
        Ok(staged)
    }

    /// 同步优雅停机：先撤销全部节点连接、停止网络监听器等待在途回调完成、最后关闭线程池。
    pub fn shutdown(&self) {
        self.pool_cancel.cancel();
        {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for entry in nodes.values_mut() {
                entry.desired_connected = false;
                entry.task_cancel.cancel();
                if let Some(active) = entry.active.take() {
                    active.cancel.cancel();
                }
            }
        }
        if let Some(watcher) = self
            .net_watcher
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            watcher.shutdown();
        }
        if let Some(rt) = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            if tokio::runtime::Handle::try_current().is_ok() {
                let _ = std::thread::Builder::new()
                    .name("auriga-pool-rt-shutdown".to_owned())
                    .spawn(move || {
                        rt.shutdown_timeout(Duration::from_secs(2));
                    })
                    .map(std::thread::JoinHandle::join);
            } else {
                rt.shutdown_timeout(Duration::from_secs(2));
            }
        }
    }

    fn relative_ms_now(&self) -> u64 {
        u64::try_from(self.base_instant.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn block_on_pool<F, T>(&self, fut: F) -> T
    where
        F: std::future::Future<Output = T>,
    {
        let handle = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or_else(
                || unreachable!("RemoteNodePool runtime 已停机"),
                |r| r.handle().clone(),
            );
        handle.block_on(fut)
    }

    async fn open_and_handshake_ws(
        &self,
        saved: &SavedRemoteNode,
        authority: &str,
        server_host: &str,
        key: &PlatformSigningKey,
    ) -> Result<OpenedWsConnection, ConnectFailure> {
        let (ws, welcome) = auriga_client::remote::connect(
            authority,
            server_host,
            &saved.spki_sha256,
            &saved.node_id,
            ClientKind::RemoteSessionClient,
            || sign_assertion(key, &saved.node_id, &saved.spki_sha256, Scope::Ws).ok(),
        )
        .await?
        .into_parts();

        let active_cancel = CancellationToken::new();
        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let last_inbound_ms = Arc::new(AtomicU64::new(self.relative_ms_now()));
        let probe_in_flight = Arc::new(AtomicBool::new(false));
        let ping_sent_count = Arc::new(AtomicU64::new(0));

        Ok(OpenedWsConnection {
            ws,
            welcome,
            active_cancel,
            cmd_tx,
            cmd_rx,
            last_inbound_ms,
            probe_in_flight,
            ping_sent_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_ws_pump(
        &self,
        pool: Arc<Self>,
        node_id: String,
        generation: u64,
        ws: RemoteConnection,
        cmd_rx: mpsc::Receiver<NodeCommandControl>,
        task_cancel: CancellationToken,
        last_inbound_ms: Arc<AtomicU64>,
        probe_in_flight: Arc<AtomicBool>,
        ping_sent_count: Arc<AtomicU64>,
    ) {
        let pool_cancel = self.pool_cancel.clone();
        let ping_interval = self
            .options
            .regular_ping_interval
            .max(Duration::from_millis(50));
        let probe_timeout = self.options.probe_timeout.max(Duration::from_millis(50));

        let Some(rt_handle) = self
            .rt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|r| r.handle().clone())
        else {
            return;
        };

        rt_handle.spawn(async move {
            let result = run_ws_pump_loop(
                |frame| {
                    let current = pool
                        .nodes
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(&node_id)
                        .is_some_and(|entry| {
                            entry.connection_generation == generation && entry.active.is_some()
                        });
                    if current {
                        pool.emit_frame(&node_id, generation, frame);
                    }
                },
                || pool.relative_ms_now(),
                ws,
                cmd_rx,
                pool_cancel,
                task_cancel,
                last_inbound_ms,
                probe_in_flight,
                ping_sent_count,
                ping_interval,
                probe_timeout,
            )
            .await;
            if let Some(failure) = result {
                let (cat, msg) = map_connect_failure(&failure);
                pool.mark_disconnected_with_category(
                    &node_id,
                    generation,
                    cat,
                    &msg,
                    cat == RemoteDisconnectCategory::NetworkUnreachable,
                );
            }
        });
    }

    fn still_connected(&self, node_id: &str, generation: u64) -> bool {
        self.nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(node_id)
            .is_some_and(|entry| {
                entry.connection_generation == generation
                    && entry.status == RemoteNodeConnectionStatus::Connected
            })
    }

    fn mark_disconnected_with_category(
        self: &Arc<Self>,
        node_id: &str,
        generation: u64,
        category: RemoteDisconnectCategory,
        message: &str,
        schedule_retry_if_reachable: bool,
    ) {
        let clean_msg = redact_sensitive_text(message);
        let (maybe_snap, start_reconnect) = {
            let mut nodes = self
                .nodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = nodes.get_mut(node_id) else {
                return;
            };
            if entry.connection_generation != generation {
                return;
            }
            if let Some(active) = entry.active.take() {
                entry.ping_sent_total = entry
                    .ping_sent_total
                    .saturating_add(active.ping_sent_count.load(Ordering::Acquire));
                active.cancel.cancel();
            }
            entry.status = RemoteNodeConnectionStatus::Disconnected;
            entry.disconnect_category = Some(category);
            entry.error_message = Some(clean_msg);

            let can_retry = schedule_retry_if_reachable
                && category == RemoteDisconnectCategory::NetworkUnreachable
                && entry.desired_connected
                && !entry.reconnect_task_active;
            if !can_retry && category != RemoteDisconnectCategory::NetworkUnreachable {
                entry.desired_connected = false;
            }
            if can_retry {
                entry.reconnect_task_active = true;
            }
            (Some(entry.snapshot()), can_retry)
        };

        if let Some(snap) = maybe_snap {
            self.emit_node_state(&snap);
        }

        if start_reconnect {
            let pool = Arc::clone(self);
            let target_id = node_id.to_owned();
            if let Ok(g) = self.rt.lock()
                && let Some(rt) = g.as_ref()
            {
                rt.spawn(async move {
                    pool.run_reconnect_loop(target_id, generation).await;
                });
            }
        }
    }

    async fn run_reconnect_loop(self: Arc<Self>, node_id: String, mut generation: u64) {
        let mut idx = 0_usize;
        loop {
            if self.pool_cancel.is_cancelled() {
                break;
            }
            let wait_ms = RECONNECT_BACKOFF_MS[idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
            idx = idx.saturating_add(1);

            tokio::select! {
                biased;
                () = self.pool_cancel.cancelled() => break,
                () = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
            }

            let Ok(key) = self.ensure_device_key() else {
                break;
            };
            // 校验与领取下一次尝试在同一把节点锁内完成。旧任务不得回写新连接的状态。
            let Ok(attempt) = self.begin_connect_attempt(&node_id, Some(generation)) else {
                break;
            };
            generation = attempt.generation;
            if self.finish_attempt(attempt, &key).await.is_ok() {
                break;
            }
            if !self.node_snapshot(&node_id).is_some_and(|snap| {
                snap.connection_generation == generation
                    && snap.disconnect_category
                        == Some(RemoteDisconnectCategory::NetworkUnreachable)
            }) {
                break;
            }
        }
    }
}

impl Drop for RemoteNodePool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn identity_from_key(key: &PlatformSigningKey) -> DesktopDeviceIdentity {
    let meta = key.metadata();
    let level = match map_key_protection_level(meta.protection_level) {
        auriga_protocol::KeyProtectionLevel::HardwareNonExportable => "hardware_non_exportable",
        auriga_protocol::KeyProtectionLevel::OsProtectedUserStore => "os_protected_user_store",
        auriga_protocol::KeyProtectionLevel::DegradedKeyFile => "degraded_key_file",
        auriga_protocol::KeyProtectionLevel::Unknown => "unknown",
    };
    DesktopDeviceIdentity {
        device_id: meta.derived_node_id.clone(),
        public_key_b64: meta.spki_b64.clone(),
        protection_level: level.to_owned(),
    }
}

fn sign_assertion(
    key: &PlatformSigningKey,
    node_id: &str,
    pin: &str,
    scope: Scope,
) -> Result<DeviceAssertion, AccessError> {
    access::assertion(
        &key.metadata().derived_node_id,
        node_id,
        pin,
        scope,
        |input| key.sign_es256(input),
    )
}
fn access_scope_to_str(scope: auriga_protocol::AccessScope) -> &'static str {
    match scope {
        auriga_protocol::AccessScope::LocalOwner => "local_owner",
        auriga_protocol::AccessScope::LocalAdmin => "local_admin",
        auriga_protocol::AccessScope::RemoteClient => "remote_client",
        auriga_protocol::AccessScope::RemoteNotifier => "remote_notifier",
        auriga_protocol::AccessScope::Unknown => "unknown",
    }
}

fn map_connect_failure(fail: &ConnectFailure) -> (RemoteDisconnectCategory, String) {
    match fail {
        ConnectFailure::SpkiMismatch(m) => (RemoteDisconnectCategory::TlsSpkiMismatch, m.clone()),
        ConnectFailure::AuthRejected(m) => (RemoteDisconnectCategory::AuthRejected, m.clone()),
        ConnectFailure::ProtocolIncompatible(m) => {
            (RemoteDisconnectCategory::ProtocolIncompatible, m.clone())
        }
        ConnectFailure::Network(m) => (RemoteDisconnectCategory::NetworkUnreachable, m.clone()),
    }
}

struct OpenedWsConnection {
    ws: RemoteConnection,
    welcome: auriga_protocol::WelcomeFrame,
    active_cancel: CancellationToken,
    cmd_tx: mpsc::Sender<NodeCommandControl>,
    cmd_rx: mpsc::Receiver<NodeCommandControl>,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
}

fn empty_blob_response(status: u16, headers: Vec<(&'static str, String)>) -> BlobProtocolResponse {
    BlobProtocolResponse {
        status,
        headers,
        body: Vec::new(),
    }
}

fn access_message(prefix: &str, err: &AccessError) -> String {
    match err {
        AccessError::Http(status) => format!("{prefix} (HTTP {})", status.as_u16()),
        AccessError::Transport(failure) => format!(
            "{prefix}：{}",
            redact_sensitive_text(&map_connect_failure(failure).1)
        ),
        AccessError::InvalidResponse => format!("{prefix}：回执无效"),
        AccessError::InvalidInput => format!("{prefix}：请求无效"),
        AccessError::Signing => format!("{prefix}：设备签名失败"),
        AccessError::TooLarge => format!("{prefix}：超过大小限制"),
    }
}

fn blob_security_base_headers(main_origin: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Cache-Control", "no-store".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Cross-Origin-Resource-Policy", "same-site".to_owned()),
        ("Access-Control-Allow-Origin", main_origin.to_owned()),
        ("Vary", "Origin".to_owned()),
        (
            "Access-Control-Expose-Headers",
            "Content-Range, Cache-Control, X-Content-Type-Options, Cross-Origin-Resource-Policy"
                .to_owned(),
        ),
        ("Accept-Ranges", "bytes".to_owned()),
    ]
}

/// 严格按白名单校验远端 Blob 响应的 `Content-Type`，对 `200` 与 `offset == 0` 的 `206` 执行字节魔数复检。
#[must_use]
pub fn sanitize_proxied_blob_mime(
    status: u16,
    declared_content_type: Option<&str>,
    content_range: Option<&str>,
    body: &[u8],
) -> String {
    let base_mime = declared_content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let safe_declared = match base_mime.as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "text/plain" => Some("text/plain; charset=utf-8"),
        "application/octet-stream" => Some("application/octet-stream"),
        _ => None,
    };

    let starts_at_zero = status == 200
        || (status == 206 && content_range.is_some_and(|cr| cr.trim().starts_with("bytes 0-")));

    if starts_at_zero {
        let sniffed = sniff_safe_content_type_bytes(body);
        match (safe_declared, sniffed) {
            (None | Some("text/plain; charset=utf-8"), _) => "text/plain; charset=utf-8".to_owned(),
            (Some(decl), snf) if decl == snf => decl.to_owned(),
            (Some(_), snf) => snf.to_owned(),
        }
    } else {
        safe_declared
            .unwrap_or("text/plain; charset=utf-8")
            .to_owned()
    }
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// 检验本地权限范围异常归类辅助（透出给错误断言）。
#[must_use]
pub const fn is_auth_category(cat: ContractErrorCategory) -> bool {
    matches!(cat, ContractErrorCategory::Unauthorized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    #[test]
    fn pending_window_rejects_remote_operations_before_local_identity() {
        let root = std::env::temp_dir().join(format!("auriga-pending-{}", std::process::id()));
        let mut policy = DesktopDeviceKeyPolicy::for_data_dir(&root, false);
        policy.prefer_hardware = false;
        policy.isolated_namespace = Some("pending-window".to_owned());
        let pool = RemoteNodePool::for_pending_window(
            &root,
            policy,
            Arc::new(NoopRemoteEventEmitter),
            &DesktopClientConfig::default(),
            &RemotePoolOptions::default(),
        );
        let pending = "本机宿主连接尚未就绪";
        assert_eq!(
            pool.submit_pairing("invalid", None).err().as_deref(),
            Some(pending)
        );
        assert_eq!(pool.poll_pairing("missing").err().as_deref(), Some(pending));
        assert_eq!(pool.connect_node("unknown").err().as_deref(), Some(pending));
        assert!(pool.device_key.lock().expect("device key").is_none());
        assert!(pool.list_nodes().is_empty());
        pool.shutdown();
    }

    #[test]
    fn pairing_code_accepts_https_wss_and_ipv6_and_rejects_plaintext_or_malformed() {
        let spki = "a1b2c3d4".repeat(8);
        let mk_code = |url: &str, spki_val: &str| {
            let json = serde_json::json!({
                "v": 1,
                "url": url,
                "nodeId": "node_remote_01",
                "spkiSha256": spki_val,
                "pairingToken": "tok_secret_value_1234",
                "expiresAtMs": 1_800_000_000_000_i64,
            });
            format!(
                "auriga-pair:v1:{}",
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json).expect("json"))
            )
        };

        let malformed = mk_code("https://localhost:private-marker", &spki);
        let error = parse_pairing_code(&malformed).expect_err("invalid port");
        assert!(!error.contains("private-marker"));
        let parsed_https =
            parse_pairing_code(&mk_code("https://[::1]:9443", &spki)).expect("https ipv6");
        assert_eq!(parsed_https.authority, "[::1]:9443");
        assert_eq!(parsed_https.server_host, "::1");
        assert_eq!(parsed_https.url, "https://[::1]:9443");
        assert_eq!(format!("{:?}", parsed_https.pairing_token), "[REDACTED]");

        let parsed_wss =
            parse_pairing_code(&mk_code("wss://100.64.0.12:8443", &spki)).expect("wss ipv4");
        assert_eq!(parsed_wss.authority, "100.64.0.12:8443");
        assert_eq!(parsed_wss.url, "https://100.64.0.12:8443");

        for bad_url in [
            "http://127.0.0.1:8080",
            "ws://127.0.0.1:8080",
            "https://user:pass@127.0.0.1:9443",
            "https://127.0.0.1:9443?foo=bar",
            "https://127.0.0.1:9443/extra",
        ] {
            assert!(
                parse_pairing_code(&mk_code(bad_url, &spki)).is_err(),
                "must reject {bad_url}"
            );
        }

        assert!(parse_pairing_code("invalid-prefix:123").is_err());
        assert!(parse_pairing_code(&mk_code("https://127.0.0.1:9443", "not-64-hex")).is_err());
    }

    #[test]
    fn sanitize_proxied_blob_mime_downgrades_svg_html_and_preserves_nonzero_offset_206_png() {
        assert_eq!(
            sanitize_proxied_blob_mime(200, Some("image/svg+xml"), None, b"<svg/>"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(200, Some("text/html"), None, b"<html><script/></html>"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(
                206,
                Some("image/png"),
                Some("bytes 8-127/256"),
                b"chunk_middle_bytes"
            ),
            "image/png"
        );
        assert_eq!(
            sanitize_proxied_blob_mime(
                206,
                Some("image/png"),
                Some("bytes 0-63/256"),
                b"\x89PNG\r\n\x1a\nchunk0"
            ),
            "image/png"
        );
    }
}
