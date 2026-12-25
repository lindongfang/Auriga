//! `AttachedOwnerPipe` 自动拉起、有界退避附着、异常失联监听与活跃任务关窗守卫。

use auriga_client::local::{read_server_frame_poll, write_client_frame};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, mpsc};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::DesktopPaths;
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::{PlatformError, spawn_detached_daemon};
use auriga_protocol::sideband::StagedBlobInfo;

use crate::validate_blob_id;
use auriga_protocol::sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    PRODUCT_VERSION, PROTOCOL_VERSION, ServerFrame, SessionListParams,
};
use serde::Serialize;

use crate::blob_ingress::{blob_ingress_endpoint_for_data_dir, upload_ephemeral_blob_via_ingress};
use crate::desktop::client_config::RemoteNodeSnapshot;

#[cfg(test)]
mod timing;

/// 桌面壳主窗口标签常量。
pub const MAIN_WINDOW_LABEL: &str = "main";

/// 桌面壳主窗口接收异步 `ServerFrame` 的事件名。
pub const SERVER_FRAME_EVENT: &str = "auriga://server-frame";

/// 桌面壳主窗口存在活跃任务或待决审批时触发关窗拦截的事件名。
pub const CLOSE_GUARD_EVENT: &str = "auriga://close-guard-active";

/// 桌面壳主窗口收到后台守护进程意外退出或断开的事件名。
pub const HOST_DISCONNECTED_EVENT: &str = "auriga://host-disconnected";

/// 原始字节上传请求头：Blob 唯一标识。
pub const STAGE_BLOB_ID_HEADER: &str = "x-auriga-blob-id";

/// 原始字节上传请求头：媒体类型。
pub const STAGE_BLOB_MEDIA_TYPE_HEADER: &str = "x-auriga-media-type";

/// 原始字节上传请求头：租约有效期（秒，可选）。
pub const STAGE_BLOB_TTL_HEADER: &str = "x-auriga-ttl-seconds";

/// 临时附件默认租约有效期（秒）。
pub use auriga_protocol::sideband::DEFAULT_STAGE_BLOB_TTL_SECONDS;

/// 锁被他者占用时的附着重连退避序列（毫秒）：`25ms..75ms` 有界指数退避。
const ATTACH_BACKOFF_MS: &[u64] = &[25, 50, 75];

/// 桌面亲自拉起同目录官方守护后的紧凑有界退避序列（毫秒）：降低监听就绪后的轮询踏空。
const SPAWNED_ATTACH_BACKOFF_MS: &[u64] = &[10, 15, 20];

static ATTACHED_INSTANCE_SEQ: AtomicU64 = AtomicU64::new(1);

/// `AttachedOwnerPipe` 桌面附着客户端配置。
#[derive(Clone, Debug)]
pub struct AttachedClientConfig {
    /// 目标数据与日志目录布局。
    pub paths: DesktopPaths,
    /// 可选显式无头守护可执行文件路径（未指定时默认使用当前进程同级 `auri`）。
    pub daemon_exe: Option<PathBuf>,
    /// 冷启动自动拉起后等待 `LocalOwner` 握手就绪的总截止时长。
    pub attach_deadline: Duration,
    /// 后台自动拉起无头守护时是否显式透传 `--allow-linux-keyfile-fallback`。
    pub allow_linux_keyfile_fallback: bool,
}

impl AttachedClientConfig {
    /// 基于宿主目录创建默认附着配置（总窗口 5s）。
    #[must_use]
    pub fn for_paths(paths: DesktopPaths) -> Self {
        let allow_linux_keyfile_fallback =
            crate::keyvault_adapter::resolve_allow_linux_keyfile_fallback(&paths.data_dir, false);
        Self {
            paths,
            daemon_exe: None,
            attach_deadline: Duration::from_secs(5),
            allow_linux_keyfile_fallback,
        }
    }
}

/// 已附着本机宿主的摘要快照。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalBootstrapSummary {
    /// 是否已完成 `LocalOwner` 附着握手。
    pub connected: bool,
    /// 附着节点权威标识。
    pub node_id: String,
    /// 宿主授予的权限范围（`local_owner`）。
    pub granted_scope: String,
    /// 宿主实际采用的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 宿主产品语义版本号。
    pub product_version: String,
    /// 宿主接受的可选协议能力标识。
    pub accepted_features: Vec<String>,
}

/// 桌面壳启动后回传给前端的状态摘要（默认直启附着本机宿主，同时承载多节点远程扩展信息）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopBootstrapState {
    /// 是否已完成 `LocalOwner` 附着握手。
    pub connected: bool,
    /// 承载模式标识（固定为 `attached_owner_pipe`）。
    pub backing: &'static str,
    /// 附着节点权威标识。
    pub node_id: String,
    /// 宿主授予的权限范围（`local_owner` | `unknown`）。
    pub granted_scope: String,
    /// 当前桌面宿主平台标识（`tauri-windows` | `tauri-macos` | `tauri-linux`）。
    pub platform: &'static str,
    /// 当前桌面宿主是否提供原生只写剪贴板通道（Windows 宿主为 `true`）。
    pub native_clipboard_write: bool,
    /// 桌面壳二进制自身的编译期产品语义版本号（本机宿主断连或版本不同时仍恒定准确）。
    pub desktop_product_version: &'static str,
    /// 桌面壳二进制自身的编译期共享通信协议主版本号（本机宿主断连时仍恒定准确）。
    pub desktop_protocol_version: u32,
    /// 宿主实际采用的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 宿主产品语义版本号。
    pub product_version: String,
    /// 宿主接受的可选协议能力标识。
    pub accepted_features: Vec<String>,
    /// 本机宿主摘要。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_host: Option<LocalBootstrapSummary>,
    /// 桌面独立设备身份标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_device_id: Option<String>,
    /// 桌面独立设备 P-256 SPKI 公钥 Base64。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_device_public_key_b64: Option<String>,
    /// 桌面设备私钥保护级别。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_key_protection_level: Option<String>,
    /// 桌面设备密钥初始化失败时的脱敏提示（如 Linux 无可用密钥环）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_key_error: Option<String>,
    /// 当前已保存的远程节点状态快照列表。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_nodes: Option<Vec<RemoteNodeSnapshot>>,
}

/// 桌面壳主窗口事件发射器抽象（用于解耦 `tauri::AppHandle::emit_to` 并支持双窗口隔离测试）。
pub trait DesktopEventEmitter: Send + Sync {
    /// 向指定标签的窗口发送 `ServerFrame` 事件。
    ///
    /// # Errors
    ///
    /// 窗口不存在或事件派发失败时返回错误描述。
    fn emit_to_window(&self, label: &str, event: &str, payload: &ServerFrame)
    -> Result<(), String>;
}

/// 仅向桌面主窗口定向转发异步 `ServerFrame`，严禁向其他非主窗口广播。
///
/// # Errors
///
/// 底层窗口事件派发失败时返回错误描述。
pub fn forward_server_frame_to_main(
    emitter: &dyn DesktopEventEmitter,
    frame: &ServerFrame,
) -> Result<(), String> {
    emitter.emit_to_window(MAIN_WINDOW_LABEL, SERVER_FRAME_EVENT, frame)
}

/// 解析并校验 `desktop_stage_ephemeral_blob` 原始字节 IPC 的请求头与大小上限。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedStageBlobHeaders {
    /// 目标 `Blob` 标识。
    pub blob_id: String,
    /// 声明的媒体类型。
    pub media_type: String,
    /// 临时租约有效期（秒）。
    pub ttl_seconds: i64,
}

/// 在校验大小上限（`<= 16 MiB`）与合法头字段后返回解析结果。
///
/// # Errors
///
/// 载荷超限、缺头、`blobId` 非法或 `ttl` 非正整数时返回明确错误说明。
pub fn parse_and_validate_stage_blob_request(
    blob_id_hdr: Option<&str>,
    media_type_hdr: Option<&str>,
    ttl_hdr: Option<&str>,
    byte_len: usize,
) -> Result<ParsedStageBlobHeaders, String> {
    if byte_len > DEFAULT_MAX_EPHEMERAL_BLOB_BYTES {
        return Err(format!(
            "临时附件字节数 {byte_len} 超过硬上限 {DEFAULT_MAX_EPHEMERAL_BLOB_BYTES} 字节"
        ));
    }
    let raw_blob_id = blob_id_hdr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少请求头 `{STAGE_BLOB_ID_HEADER}`"))?;
    validate_blob_id(raw_blob_id).map_err(|err| format!("非法 `{STAGE_BLOB_ID_HEADER}`：{err}"))?;

    let media_type = media_type_hdr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少请求头 `{STAGE_BLOB_MEDIA_TYPE_HEADER}`"))?;
    if media_type.contains('\r') || media_type.contains('\n') {
        return Err(format!(
            "非法 `{STAGE_BLOB_MEDIA_TYPE_HEADER}`：禁止包含换行符"
        ));
    }

    let ttl_seconds = match ttl_hdr.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let parsed = raw
                .parse::<i64>()
                .map_err(|_| format!("非法 `{STAGE_BLOB_TTL_HEADER}`：{raw}"))?;
            if parsed <= 0 {
                return Err(format!(
                    "非法 `{STAGE_BLOB_TTL_HEADER}`：必须为正整数（实际 {parsed}）"
                ));
            }
            parsed
        }
        None => DEFAULT_STAGE_BLOB_TTL_SECONDS,
    };

    Ok(ParsedStageBlobHeaders {
        blob_id: raw_blob_id.to_owned(),
        media_type: media_type.to_owned(),
        ttl_seconds,
    })
}

/// 服务端异步下行 `ServerFrame` 实时回调类型。
pub type ServerFrameCallback = Arc<dyn Fn(ServerFrame) + Send + Sync>;

#[derive(Default)]
struct InboundDispatchState {
    buffered: Vec<ServerFrame>,
    callback: Option<ServerFrameCallback>,
}

/// 停机或关闭窗口前活跃任务检查结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseGuardSummary {
    /// 当前运行中任务计数。
    pub active_runs: u32,
    /// 当前待决权限审批计数。
    pub pending_approvals: u32,
    /// 是否建议拦截并提示用户确认。
    pub should_warn: bool,
}

/// 后台守护意外退出或通道断开通知回调类型。
pub type DisconnectCallback = Arc<dyn Fn(String) + Send + Sync>;

/// 经 `AttachedOwnerPipe` 与本机 `auri daemon` 保持长连接的公共桌面客户端。
pub struct AttachedOwnerClient {
    paths: DesktopPaths,
    node_id: String,
    granted_scope: AccessScope,
    protocol_version: u32,
    product_version: String,
    accepted_features: Vec<String>,
    outbound_tx: mpsc::Sender<ClientFrame>,
    has_outbound: Arc<AtomicBool>,
    io_wake: Arc<OnceLock<Thread>>,
    pending_commands: Arc<Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>>,
    inbound_state: Arc<Mutex<InboundDispatchState>>,
    req_prefix: String,
    req_seq: AtomicU64,
    disconnected: Arc<AtomicBool>,
    disconnect_reason: Arc<Mutex<Option<String>>>,
    stop_flag: Arc<AtomicBool>,
    io_thread: Mutex<Option<JoinHandle<()>>>,
}

/// 桌面冷启动初始附着探测结果。
///
/// - `Connected`：已有存活节点（或原锁被他者持有后在退避窗口内就绪）且已完成 `LocalOwner` 握手；
/// - `SpawnedPending`：本进程确认端点无监听且目录锁空闲后亲自拉起了同目录官方 `auri`，
///   调用方可在构建隐藏主窗的同时并发执行 [`PendingSpawnedAttach::finish`] 完成退避等待与握手。
pub enum InitialAttachPhase {
    /// 已完成通道连接与 `LocalOwner` 握手。
    Connected(AttachedOwnerClient),
    /// 已亲自拉起同目录无头宿主，待完成有界退避连接与 `LocalOwner` 握手。
    SpawnedPending(PendingSpawnedAttach),
}

/// 已亲自拉起同目录 `auri` 后的待完成附着句柄。
pub struct PendingSpawnedAttach {
    config: AttachedClientConfig,
    endpoint: LocalOwnerEndpoint,
    deadline: Instant,
    search_deadline: Instant,
    on_disconnect: Option<DisconnectCallback>,
}

impl PendingSpawnedAttach {
    /// 按原有界指数退避序列等待自拉起节点就绪并完成 `LocalOwner` 握手。
    ///
    /// # Errors
    ///
    /// 超时、被取消或对端未授予 `AccessScope::LocalOwner` 时返回错误。
    pub fn finish(self) -> Result<AttachedOwnerClient, String> {
        self.finish_cancellable(&AtomicBool::new(false))
    }

    /// 支持在窗口初始化失败等场景提前中止退避等待的完成入口。
    ///
    /// # Errors
    ///
    /// 取消、超时或对端未授予 `AccessScope::LocalOwner` 时返回错误。
    pub fn finish_cancellable(self, cancel: &AtomicBool) -> Result<AttachedOwnerClient, String> {
        let stream = wait_stream_with_backoff(
            &self.config,
            &self.endpoint,
            self.search_deadline,
            SPAWNED_ATTACH_BACKOFF_MS,
            cancel,
        )?;
        #[cfg(test)]
        timing::note(
            "connected",
            self.deadline.saturating_duration_since(Instant::now()),
        );
        finish_handshake_and_spawn_io(stream, &self.config, self.deadline, self.on_disconnect)
    }
}

impl AttachedOwnerClient {
    /// 探测本机通道；若无存活守护且目录锁空闲则拉起同目录官方 `auri` 并返回待并发完成句柄。
    ///
    /// 当通道已可达或 `host.lock` 已被他者占用时，严格在当前线程同步完成附着判定，
    /// 避免任何附着拒绝分支（锁占、身份不符、协议不兼容）提前创建窗口或子进程。
    ///
    /// # Errors
    ///
    /// 端点计算失败、同目录 `auri` 缺失、锁被占用且通道不可达或握手被拒绝时返回错误。
    pub fn begin_connect_or_spawn(
        config: &AttachedClientConfig,
        on_disconnect: Option<DisconnectCallback>,
    ) -> Result<InitialAttachPhase, String> {
        #[cfg(test)]
        timing::note("enter", config.attach_deadline);
        let deadline = Instant::now() + config.attach_deadline;
        let endpoint = LocalOwnerEndpoint::for_data_dir(&config.paths.data_dir)
            .map_err(|err| format!("计算本机 Owner 通道端点失败：{err}"))?;

        #[cfg(test)]
        timing::note("search", config.attach_deadline);
        let search_deadline = Instant::now() + config.attach_deadline;

        #[cfg(test)]
        timing::note("attempt", Duration::ZERO);
        match LocalOwnerStream::try_connect(&endpoint) {
            Ok(stream) => {
                #[cfg(test)]
                timing::note(
                    "connected",
                    deadline.saturating_duration_since(Instant::now()),
                );
                let client =
                    finish_handshake_and_spawn_io(stream, config, deadline, on_disconnect)?;
                Ok(InitialAttachPhase::Connected(client))
            }
            Err(_) => {
                // 仅当目录锁当前无人持有时才后台拉起新的守护进程；
                // 若锁已被持有（如刚启动尚在绑定通道或孤立占位），绝不删锁，同步进入退避等待或超时报错。
                match DirectoryLock::try_acquire(&config.paths.lock_file, None) {
                    Ok(probe_lock) => {
                        #[cfg(test)]
                        timing::note("spawn", Duration::ZERO);
                        drop(probe_lock);
                        let daemon_exe = resolve_daemon_executable(config.daemon_exe.as_deref())?;
                        let mut args = vec![
                            OsString::from("daemon"),
                            OsString::from("start"),
                            OsString::from("--foreground"),
                            OsString::from("--data-dir"),
                            config.paths.data_dir.as_os_str().to_os_string(),
                            OsString::from("--log-dir"),
                            config.paths.log_dir.as_os_str().to_os_string(),
                        ];
                        if config.allow_linux_keyfile_fallback {
                            args.push(OsString::from("--allow-linux-keyfile-fallback"));
                        }
                        let _child = spawn_detached_daemon(&daemon_exe, &args)
                            .map_err(|err| format!("后台拉起 auri daemon 失败：{err}"))?;
                        Ok(InitialAttachPhase::SpawnedPending(PendingSpawnedAttach {
                            config: config.clone(),
                            endpoint,
                            deadline,
                            search_deadline,
                            on_disconnect,
                        }))
                    }
                    Err(PlatformError::LockContention { .. }) => {
                        #[cfg(test)]
                        timing::note("held", Duration::ZERO);
                        // 锁已被其他进程持有：不拉起新进程，也绝不删锁，同步等待其通道就绪或超时报错。
                        let stream = wait_stream_with_backoff(
                            config,
                            &endpoint,
                            search_deadline,
                            ATTACH_BACKOFF_MS,
                            &AtomicBool::new(false),
                        )?;
                        #[cfg(test)]
                        timing::note(
                            "connected",
                            deadline.saturating_duration_since(Instant::now()),
                        );
                        let client =
                            finish_handshake_and_spawn_io(stream, config, deadline, on_disconnect)?;
                        Ok(InitialAttachPhase::Connected(client))
                    }
                    Err(err) => Err(format!("探测数据目录锁失败：{err}")),
                }
            }
        }
    }

    /// 探测本机通道；若无存活守护则自动后台拉起同目录 `auri daemon`，并在有界退避窗口内完成 `LocalOwner` 握手。
    ///
    /// **安全守则**：即使发现 `host.lock` 被占且通道不可达，也**绝不私自删除或覆写 `host.lock`**。
    ///
    /// # Errors
    ///
    /// - 无法解析无头守护路径、后台拉起失败或超出 `attach_deadline` 仍无法连通时返回错误；
    /// - 对端未授予 `AccessScope::LocalOwner` 时主动断开并返回错误（防止权限降级静默放行）。
    pub fn connect_or_spawn(
        config: &AttachedClientConfig,
        on_disconnect: Option<DisconnectCallback>,
    ) -> Result<Self, String> {
        match Self::begin_connect_or_spawn(config, on_disconnect)? {
            InitialAttachPhase::Connected(client) => Ok(client),
            InitialAttachPhase::SpawnedPending(pending) => pending.finish(),
        }
    }

    /// 返回当前平台桌面标识字符串。
    #[must_use]
    pub const fn current_platform_tag() -> &'static str {
        if cfg!(windows) {
            "tauri-windows"
        } else if cfg!(target_os = "macos") {
            "tauri-macos"
        } else {
            "tauri-linux"
        }
    }

    /// 返回提供给前端的桌面启动状态摘要。
    #[must_use]
    pub fn bootstrap_state(&self) -> DesktopBootstrapState {
        let connected = !self.disconnected.load(Ordering::Acquire);
        let granted_scope = match self.granted_scope {
            AccessScope::LocalOwner => "local_owner".to_owned(),
            AccessScope::LocalAdmin => "local_admin".to_owned(),
            AccessScope::RemoteClient => "remote_client".to_owned(),
            AccessScope::RemoteNotifier => "remote_notifier".to_owned(),
            AccessScope::Unknown => "unknown".to_owned(),
        };
        let local_host = connected.then(|| LocalBootstrapSummary {
            connected: true,
            node_id: self.node_id.clone(),
            granted_scope: granted_scope.clone(),
            protocol_version: self.protocol_version,
            product_version: self.product_version.clone(),
            accepted_features: self.accepted_features.clone(),
        });
        DesktopBootstrapState {
            connected,
            backing: "attached_owner_pipe",
            node_id: self.node_id.clone(),
            granted_scope,
            platform: Self::current_platform_tag(),
            native_clipboard_write: cfg!(windows),
            desktop_product_version: PRODUCT_VERSION,
            desktop_protocol_version: PROTOCOL_VERSION,
            protocol_version: self.protocol_version,
            product_version: self.product_version.clone(),
            accepted_features: self.accepted_features.clone(),
            local_host,
            desktop_device_id: None,
            desktop_device_public_key_b64: None,
            desktop_key_protection_level: None,
            desktop_key_error: None,
            remote_nodes: None,
        }
    }

    /// 返回当前客户端是否已与后台宿主断开连接。
    #[must_use]
    pub fn is_disconnected(&self) -> bool {
        self.disconnected.load(Ordering::Acquire)
    }

    /// 返回是否已与后台宿主断开连接及原因。
    #[must_use]
    pub fn disconnect_notice(&self) -> Option<String> {
        if !self.disconnected.load(Ordering::Acquire) {
            return None;
        }
        self.disconnect_reason
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .or_else(|| Some("后台守护进程已断开连接".to_owned()))
    }

    /// 异步非阻塞发送一条前端构造的协议控制帧。
    ///
    /// # Errors
    ///
    /// 管道已断开时返回错误说明。
    pub fn send_frame(&self, frame: ClientFrame) -> Result<(), String> {
        if self.disconnected.load(Ordering::Acquire) {
            return Err(self
                .disconnect_notice()
                .unwrap_or_else(|| "宿主连接已断开".to_owned()));
        }
        self.outbound_tx
            .send(frame)
            .map_err(|_| "桌面管道发送通道已关闭".to_owned())?;
        self.has_outbound.store(true, Ordering::Release);
        if let Some(thread) = self.io_wake.get() {
            thread.unpark();
        }
        Ok(())
    }

    /// 发送同步控制指令并等待对应 `CommandOutcome`。
    ///
    /// # Errors
    ///
    /// 通道断开、请求被拒绝或等待超时返回错误。
    pub fn send_command(
        &self,
        command: CommandPayload,
        timeout: Duration,
    ) -> Result<CommandResponse, String> {
        if self.disconnected.load(Ordering::Acquire) {
            return Err(self
                .disconnect_notice()
                .unwrap_or_else(|| "宿主连接已断开".to_owned()));
        }
        let seq = self.req_seq.fetch_add(1, Ordering::Relaxed);
        let request_id = format!("{}-{seq}", self.req_prefix);
        let (tx, rx) = mpsc::channel();
        if let Ok(mut guard) = self.pending_commands.lock() {
            guard.insert(request_id.clone(), tx);
        }
        if let Err(err) = self.send_frame(ClientFrame::Command {
            request_id: request_id.clone(),
            command,
        }) {
            if let Ok(mut guard) = self.pending_commands.lock() {
                guard.remove(&request_id);
            }
            return Err(err);
        }
        match rx.recv_timeout(timeout) {
            Ok(CommandOutcome::Ok { response }) => Ok(response),
            Ok(CommandOutcome::Err { category, message }) => {
                Err(format!("宿主返回错误 ({category:?}): {message}"))
            }
            Err(_) => {
                if let Ok(mut guard) = self.pending_commands.lock() {
                    guard.remove(&request_id);
                }
                Err(self
                    .disconnect_notice()
                    .unwrap_or_else(|| "等待宿主指令响应超时".to_owned()))
            }
        }
    }

    /// 查询当前全部活跃任务与待决权限审批计数，用于关窗/停机前提醒钩子。
    ///
    /// # Errors
    ///
    /// 宿主失联或查询失败时返回错误。
    pub fn query_close_guard(&self, timeout: Duration) -> Result<CloseGuardSummary, String> {
        let resp = self.send_command(
            CommandPayload::SessionList(SessionListParams {
                include_archived: true,
            }),
            timeout,
        )?;
        let CommandResponse::SessionList(list) = resp else {
            return Err("SessionList 响应类型不匹配".to_owned());
        };
        let mut active_runs = 0_u32;
        let mut pending_approvals = 0_u32;
        for session in list.sessions {
            if session.is_running {
                active_runs = active_runs.saturating_add(1);
            }
            pending_approvals = pending_approvals.saturating_add(session.pending_approvals);
        }
        Ok(CloseGuardSummary {
            active_runs,
            pending_approvals,
            should_warn: active_runs > 0 || pending_approvals > 0,
        })
    }

    /// 通过 `LocalBlobIngressEndpoint` 上行旁路暂存超过控制帧大小限制的临时附件。
    ///
    /// # Errors
    ///
    /// 端点计算失败、旁路被拒或 I/O 超时返回错误。
    pub fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        media_type: &str,
        bytes: &[u8],
        ttl_seconds: i64,
        timeout: Duration,
    ) -> Result<StagedBlobInfo, String> {
        let ingress_ep = blob_ingress_endpoint_for_data_dir(&self.paths.data_dir)
            .map_err(|err| format!("派生 Blob 旁路端点失败：{err}"))?;
        upload_ephemeral_blob_via_ingress(
            &ingress_ep,
            blob_id,
            media_type,
            bytes,
            ttl_seconds,
            timeout,
        )
    }

    /// 在同一把锁内原子排空已缓冲的历史帧并切入实时直通回调，确保零丢帧与零乱序。
    pub fn set_server_frame_callback(&self, cb: ServerFrameCallback) {
        if let Ok(mut guard) = self.inbound_state.lock() {
            let buffered = std::mem::take(&mut guard.buffered);
            for frame in buffered {
                (cb)(frame);
            }
            guard.callback = Some(cb);
        }
    }

    /// 在主窗口退出前撤销窗口事件回调，切断回调对桌面壳句柄的持有。
    pub fn clear_server_frame_callback(&self) {
        if let Ok(mut guard) = self.inbound_state.lock() {
            guard.callback = None;
            guard.buffered.clear();
        }
    }

    /// 返回当前尚在缓冲区待排空的异步服务端帧数量。
    #[must_use]
    pub fn buffered_inbound_len(&self) -> usize {
        self.inbound_state
            .lock()
            .map_or(0, |guard| guard.buffered.len())
    }

    /// 排空读取目前已到达的非命令异步服务端帧（事件增量、Watch 快照、Goodbye 等）。
    #[must_use]
    pub fn drain_inbound_frames(&self) -> Vec<ServerFrame> {
        self.inbound_state
            .lock()
            .map(|mut g| std::mem::take(&mut g.buffered))
            .unwrap_or_default()
    }

    /// 断开桌面端连接（绝不向后台宿主发送 `HostShutdown`，保证后台活跃 `Run` 持续运行）。
    pub fn close_client(&self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(thread) = self.io_wake.get() {
            thread.unpark();
        }
        if !self.disconnected.swap(true, Ordering::AcqRel)
            && let Ok(mut guard) = self.disconnect_reason.lock()
            && guard.is_none()
        {
            *guard = Some("桌面客户端已主动断开连接".to_owned());
        }
        if let Some(handle) = self.io_thread.lock().ok().and_then(|mut g| g.take()) {
            let _ = handle.join();
        }
    }
}

/// 主窗口关闭请求判定结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseRequestDecision {
    /// 允许直接关闭窗口（无活跃任务/审批、已显式确认放行或连接已断开/超时）。
    AllowClose,
    /// 拦截本次关闭并向主窗口发出活跃提醒。
    PreventAndWarn(CloseGuardSummary),
}

/// 主窗口关闭拦截与一次性确认放行状态机（可在无 Tauri 事件循环下独立测试）。
#[derive(Debug, Default)]
pub struct DesktopCloseController {
    allow_close_once: AtomicBool,
}

impl DesktopCloseController {
    /// 武装一次性关闭放行标记，供确认关窗命令调用。
    pub fn arm_allow_close_once(&self) {
        self.allow_close_once.store(true, Ordering::Release);
    }

    /// 撤销尚未消费的一次性放行标记（例如 `window.close()` 意外失败时复位）。
    pub fn disarm_allow_close_once(&self) {
        self.allow_close_once.store(false, Ordering::Release);
    }

    /// 根据一次性确认标记、断连状态及后台守卫查询结果裁决是否允许直接关窗。
    #[must_use]
    pub fn evaluate_close_request(
        &self,
        client: &AttachedOwnerClient,
        timeout: Duration,
    ) -> CloseRequestDecision {
        if self.allow_close_once.swap(false, Ordering::AcqRel) {
            return CloseRequestDecision::AllowClose;
        }
        if client.is_disconnected() {
            return CloseRequestDecision::AllowClose;
        }
        match client.query_close_guard(timeout) {
            Ok(summary) if summary.should_warn => CloseRequestDecision::PreventAndWarn(summary),
            Ok(_) | Err(_) => CloseRequestDecision::AllowClose,
        }
    }
}

/// 并发安全的桌面端附着客户端槽位：串行化重连、保留持久化回调且绝不私自删锁。
pub struct DesktopClientSlot {
    attach_cfg: AttachedClientConfig,
    client: RwLock<Arc<AttachedOwnerClient>>,
    reconnect_lock: Mutex<()>,
    frame_callback: Mutex<Option<ServerFrameCallback>>,
    on_disconnect: Option<DisconnectCallback>,
}

impl DesktopClientSlot {
    /// 基于初始客户端、附着配置与持久化断连通知构造桌面客户端槽位。
    #[must_use]
    pub fn new(
        attach_cfg: AttachedClientConfig,
        initial_client: Arc<AttachedOwnerClient>,
        on_disconnect: Option<DisconnectCallback>,
    ) -> Self {
        Self {
            attach_cfg,
            client: RwLock::new(initial_client),
            reconnect_lock: Mutex::new(()),
            frame_callback: Mutex::new(None),
            on_disconnect,
        }
    }

    /// 返回当前持有的桌面附着客户端共享句柄。
    #[must_use]
    pub fn current(&self) -> Arc<AttachedOwnerClient> {
        let guard = self
            .client
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&guard)
    }

    /// 幂等绑定主窗口下行帧转发回调，并立即排空当前客户端缓存帧。
    pub fn attach_frame_callback_once(&self, cb: ServerFrameCallback) {
        let should_attach = {
            let mut guard = self
                .frame_callback
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.is_some() {
                false
            } else {
                *guard = Some(Arc::clone(&cb));
                true
            }
        };
        if should_attach {
            self.current().set_server_frame_callback(cb);
        }
    }

    /// 在窗口销毁前撤销当前客户端的主窗口事件回调。
    pub fn clear_frame_callback(&self) {
        if let Ok(mut guard) = self.frame_callback.lock() {
            *guard = None;
        }
        self.current().clear_server_frame_callback();
    }

    /// 在互斥守卫下受控重连：先关闭旧客户端，再附着或拉起宿主并在入槽前挂载下行回调。
    ///
    /// **安全守则**：遇 `host.lock` 孤立占位且通道不可达时绝不私自删锁，直接返回错误。
    ///
    /// # Errors
    ///
    /// 重连或后台拉起握手失败时返回明确错误说明。
    pub fn reconnect(&self) -> Result<DesktopBootstrapState, String> {
        let _reconnect_guard = self
            .reconnect_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // 先停止旧客户端 I/O 线程并同步置位断连标记，避免旧帧与重连失败半死态。
        let old_client = self.current();
        old_client.close_client();

        let new_client =
            AttachedOwnerClient::connect_or_spawn(&self.attach_cfg, self.on_disconnect.clone())?;

        // 先读取并挂载持久化下行回调再写入槽位，保证重连初期零丢帧。
        let maybe_cb = self
            .frame_callback
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(cb) = maybe_cb {
            new_client.set_server_frame_callback(cb);
        }

        let state = new_client.bootstrap_state();
        let mut slot_guard = self
            .client
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot_guard = Arc::new(new_client);
        Ok(state)
    }

    /// 返回当前在槽本机客户端的权威 `nodeId`。
    #[must_use]
    pub fn current_local_node_id(&self) -> String {
        self.current().node_id.clone()
    }

    /// 返回当前可用于 `auriga-blob` 本地读取的 `blobs_dir`。
    #[must_use]
    pub fn blobs_dir(&self) -> &Path {
        &self.attach_cfg.paths.blobs_dir
    }

    /// 断开当前在槽客户端（仅关闭桌面端通道，绝不向宿主发送 `HostShutdown`）。
    pub fn close_current(&self) {
        self.current().close_client();
    }
}

impl Drop for AttachedOwnerClient {
    fn drop(&mut self) {
        self.close_client();
    }
}

fn resolve_daemon_executable(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    let current =
        std::env::current_exe().map_err(|err| format!("获取当前桌面可执行文件路径失败：{err}"))?;
    let parent = current
        .parent()
        .ok_or_else(|| "桌面可执行文件缺少父目录".to_owned())?;
    let bin_name = if cfg!(windows) { "auri.exe" } else { "auri" };
    let sibling = parent.join(bin_name);
    if sibling.is_file() {
        return Ok(sibling);
    }
    Err(format!("未在同目录找到无头宿主程序：{}", sibling.display()))
}

fn finish_handshake_and_spawn_io(
    stream: LocalOwnerStream,
    config: &AttachedClientConfig,
    deadline: Instant,
    on_disconnect: Option<DisconnectCallback>,
) -> Result<AttachedOwnerClient, String> {
    let (stream, welcome) = auriga_client::local::handshake(
        stream,
        ClientKind::LocalWorkbench,
        None,
        deadline.saturating_duration_since(Instant::now()),
    )?
    .into_parts();

    let (outbound_tx, outbound_rx) = mpsc::channel::<ClientFrame>();
    let has_outbound = Arc::new(AtomicBool::new(false));
    let io_wake = Arc::new(OnceLock::new());
    let pending_commands: Arc<Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>> =
        Arc::new(Mutex::new(BTreeMap::new()));
    let inbound_state = Arc::new(Mutex::new(InboundDispatchState::default()));
    let disconnected = Arc::new(AtomicBool::new(false));
    let disconnect_reason = Arc::new(Mutex::new(None));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let io_has_outbound = Arc::clone(&has_outbound);
    let io_wake_for_thread = Arc::clone(&io_wake);
    let io_pending = Arc::clone(&pending_commands);
    let io_inbound = Arc::clone(&inbound_state);
    let io_disc = Arc::clone(&disconnected);
    let io_reason = Arc::clone(&disconnect_reason);
    let io_stop = Arc::clone(&stop_flag);
    let io_thread = std::thread::Builder::new()
        .name("auriga-desktop-pipe-io".to_owned())
        .spawn(move || {
            let _ = io_wake_for_thread.set(std::thread::current());
            run_attached_io_loop(
                stream,
                &outbound_rx,
                &io_has_outbound,
                &io_pending,
                &io_inbound,
                &io_disc,
                &io_reason,
                &io_stop,
                on_disconnect.as_ref(),
            );
        })
        .map_err(|err| format!("启动桌面管道 I/O 线程失败：{err}"))?;
    let _ = io_wake.set(io_thread.thread().clone());

    let inst_seq = ATTACHED_INSTANCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    let req_prefix = format!("desk-{}-{inst_seq}-{stamp:x}", std::process::id());

    Ok(AttachedOwnerClient {
        paths: config.paths.clone(),
        node_id: welcome.node_id,
        granted_scope: welcome.granted_scope,
        protocol_version: welcome.protocol_version,
        product_version: welcome.product_version,
        accepted_features: welcome.accepted_features,
        outbound_tx,
        has_outbound,
        io_wake,
        pending_commands,
        inbound_state,
        req_prefix,
        req_seq: AtomicU64::new(1),
        disconnected,
        disconnect_reason,
        stop_flag,
        io_thread: Mutex::new(Some(io_thread)),
    })
}

fn wait_stream_with_backoff(
    config: &AttachedClientConfig,
    endpoint: &LocalOwnerEndpoint,
    deadline: Instant,
    backoff_steps_ms: &[u64],
    cancel: &AtomicBool,
) -> Result<LocalOwnerStream, String> {
    let mut backoff_idx = 0_usize;

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("桌面附着等待已取消".to_owned());
        }
        #[cfg(test)]
        timing::note("attempt", Duration::ZERO);
        match LocalOwnerStream::try_connect(endpoint) {
            Ok(stream) => return Ok(stream),
            Err(last_err) => {
                let now = Instant::now();
                if now >= deadline {
                    let lock_note = if config.paths.lock_file.exists() {
                        "数据目录锁 (host.lock) 仍被占用但本机通道不可达（拒绝私自删锁）"
                    } else {
                        "本机 Owner 通道不可达"
                    };
                    return Err(format!("{lock_note}：{last_err}"));
                }
                let step_ms = backoff_steps_ms[backoff_idx.min(backoff_steps_ms.len() - 1)];
                backoff_idx = backoff_idx.saturating_add(1);
                let wait = deadline
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(step_ms));
                #[cfg(test)]
                timing::note("wait", wait);
                std::thread::sleep(wait);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_attached_io_loop(
    mut stream: LocalOwnerStream,
    outbound_rx: &mpsc::Receiver<ClientFrame>,
    has_outbound: &AtomicBool,
    pending_commands: &Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>,
    inbound_state: &Mutex<InboundDispatchState>,
    disconnected: &AtomicBool,
    disconnect_reason: &Mutex<Option<String>>,
    stop_flag: &AtomicBool,
    on_disconnect: Option<&DisconnectCallback>,
) {
    while !stop_flag.load(Ordering::Acquire) {
        // 先清标记再排空出站队列，防止与 send_frame 的 store + unpark 竞争导致丢失唤醒。
        has_outbound.store(false, Ordering::Release);
        let mut wrote_any = false;
        loop {
            match outbound_rx.try_recv() {
                Ok(frame) => {
                    wrote_any = true;
                    if let Err(err) = write_client_frame(&mut stream, &frame) {
                        notify_disconnect(
                            disconnected,
                            disconnect_reason,
                            on_disconnect,
                            format!("写入本机宿主通道失败：{err}"),
                        );
                        return;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }

        let readable = match stream.has_pending_read_or_eof() {
            Ok(flag) => flag,
            Err(err) => {
                if !stop_flag.load(Ordering::Acquire) {
                    notify_disconnect(
                        disconnected,
                        disconnect_reason,
                        on_disconnect,
                        format!("探测本机宿主通道状态失败：{err}"),
                    );
                }
                return;
            }
        };

        if readable {
            match read_server_frame_poll(&mut stream, Duration::from_millis(50), stop_flag) {
                Ok(Some(frame)) => {
                    let is_goodbye = matches!(frame, ServerFrame::Goodbye { .. });
                    if let ServerFrame::CommandResult {
                        ref request_id,
                        ref outcome,
                    } = frame
                        && let Some(waiter) = pending_commands
                            .lock()
                            .ok()
                            .and_then(|mut g| g.remove(request_id))
                    {
                        let _ = waiter.send(outcome.clone());
                        continue;
                    }
                    if let Ok(mut g) = inbound_state.lock() {
                        if let Some(cb) = g.callback.as_ref() {
                            (cb)(frame);
                        } else if g.buffered.len() < 4096 {
                            g.buffered.push(frame);
                        }
                    }
                    if is_goodbye {
                        notify_disconnect(
                            disconnected,
                            disconnect_reason,
                            on_disconnect,
                            "后台宿主已发送停机告别帧并关闭连接".to_owned(),
                        );
                        return;
                    }
                    continue;
                }
                Ok(None) => {}
                Err(reason) => {
                    if !stop_flag.load(Ordering::Acquire) {
                        notify_disconnect(disconnected, disconnect_reason, on_disconnect, reason);
                    }
                    return;
                }
            }
        }

        if !wrote_any && !stop_flag.load(Ordering::Acquire) && !has_outbound.load(Ordering::Acquire)
        {
            std::thread::park_timeout(Duration::from_millis(5));
        }
    }
}

fn notify_disconnect(
    disconnected: &AtomicBool,
    disconnect_reason: &Mutex<Option<String>>,
    on_disconnect: Option<&DisconnectCallback>,
    reason: String,
) {
    if !disconnected.swap(true, Ordering::AcqRel) {
        if let Ok(mut g) = disconnect_reason.lock() {
            *g = Some(reason.clone());
        }
        if let Some(cb) = on_disconnect {
            (cb)(reason);
        }
    }
}

/// 供单元测试调用：检查给定端点当前是否能被 `PlatformError` 正常探测。
///
/// # Errors
///
/// 非连接未就绪类底层平台核验错误时返回 [`PlatformError`]。
pub fn endpoint_is_reachable(endpoint: &LocalOwnerEndpoint) -> Result<bool, PlatformError> {
    match LocalOwnerStream::try_connect(endpoint) {
        Ok(_) => Ok(true),
        Err(PlatformError::Io { .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_platform::ipc::LocalOwnerListener;
    use auriga_platform::process::ManagedProcessRegistry;
    use auriga_protocol::codec::{encode_frame_bytes, read_frame};
    use auriga_protocol::{SessionListResult, WelcomeFrame};
    use std::io::Write as _;

    #[test]
    fn begin_connect_or_spawn_keeps_existing_and_lock_contention_synchronous() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let data =
            std::env::temp_dir().join(format!("auri-begin-attach-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&data).expect("create temp root");
        let paths = DesktopPaths::from_data_dir(&data, data.join("logs")).expect("paths");

        // 1. 锁被占用且通道不可达时：必须同步拒绝而不返回 SpawnedPending，且绝不删除锁元数据。
        let lock = DirectoryLock::try_acquire(&paths.lock_file, Some("held-by-other"))
            .expect("acquire test lock");
        let mut short_cfg = AttachedClientConfig::for_paths(paths.clone());
        short_cfg.attach_deadline = Duration::from_millis(120);
        let rejected = AttachedOwnerClient::begin_connect_or_spawn(&short_cfg, None);
        assert!(rejected.is_err(), "锁被占用且通道不可达时必须同步报错");
        let meta = DirectoryLock::metadata_path(&paths.lock_file);
        assert_eq!(
            std::fs::read_to_string(&meta).expect("lock meta intact"),
            "held-by-other"
        );

        // 2. 通道已就绪时：直接返回 Connected，并验证出站帧唤醒后指令往返正常。
        let endpoint = LocalOwnerEndpoint::for_data_dir(&data).expect("endpoint");
        let mut listener =
            LocalOwnerListener::bind(endpoint, ManagedProcessRegistry::new()).expect("bind");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let ClientFrame::Hello { .. } = read_frame(&mut stream).expect("Hello") else {
                panic!("expected Hello");
            };
            let welcome = encode_frame_bytes(&ServerFrame::Welcome {
                welcome: WelcomeFrame {
                    node_id: "node-begin-test".to_owned(),
                    product_version: "0.0.0-test".to_owned(),
                    protocol_version: PROTOCOL_VERSION,
                    granted_scope: AccessScope::LocalOwner,
                    accepted_features: vec![],
                },
            })
            .expect("encode welcome");
            stream
                .write_all(&welcome)
                .and_then(|()| stream.flush())
                .expect("write welcome");

            let ClientFrame::Command {
                request_id,
                command: CommandPayload::SessionList(_),
            } = read_frame(&mut stream).expect("SessionList command")
            else {
                panic!("expected SessionList command");
            };
            let reply = encode_frame_bytes(&ServerFrame::CommandResult {
                request_id,
                outcome: CommandOutcome::Ok {
                    response: CommandResponse::SessionList(SessionListResult { sessions: vec![] }),
                },
            })
            .expect("encode command result");
            stream
                .write_all(&reply)
                .and_then(|()| stream.flush())
                .expect("write reply");
        });

        let ready_cfg = AttachedClientConfig::for_paths(paths.clone());
        let phase =
            AttachedOwnerClient::begin_connect_or_spawn(&ready_cfg, None).expect("connected phase");
        let InitialAttachPhase::Connected(client) = phase else {
            panic!("已有监听端点时必须同步返回 Connected");
        };
        let summary = client
            .query_close_guard(Duration::from_secs(2))
            .expect("query close guard");
        assert!(!summary.should_warn);
        client.close_client();
        server.join().expect("server join");

        drop(lock);
        let _ = std::fs::remove_file(&meta);
        let _ = std::fs::remove_file(&paths.lock_file);
        let _ = std::fs::remove_dir_all(&data);
    }
}
