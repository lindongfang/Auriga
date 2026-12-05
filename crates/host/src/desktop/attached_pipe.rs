//! `AttachedOwnerPipe` 自动拉起、有界退避附着、异常失联监听与活跃任务关窗守卫。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::codec::encode_frame_bytes;
use auriga_contract::{
    AccessScope, ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    HelloFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame, SessionListParams,
};
use auriga_control_plane::ports::blob::StagedBlobInfo;
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::{HostPaths, PlatformError, spawn_detached_daemon};
use auriga_transcript::{DEFAULT_MAX_EPHEMERAL_BLOB_BYTES, validate_blob_id};
use serde::Serialize;

use crate::blob_ingress::{blob_ingress_endpoint_for_data_dir, upload_ephemeral_blob_via_ingress};
use crate::desktop::client_config::{DesktopStartupMode, RemoteNodeSnapshot};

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
pub const DEFAULT_STAGE_BLOB_TTL_SECONDS: i64 = 600;

/// 附着重连退避序列（毫秒）：`50ms..1000ms` 有界指数退避。
const ATTACH_BACKOFF_MS: &[u64] = &[50, 100, 200, 400, 800, 1000];

static ATTACHED_INSTANCE_SEQ: AtomicU64 = AtomicU64::new(1);

/// `AttachedOwnerPipe` 桌面附着客户端配置。
#[derive(Clone, Debug)]
pub struct AttachedClientConfig {
    /// 目标数据与日志目录布局。
    pub paths: HostPaths,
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
    pub fn for_paths(paths: HostPaths) -> Self {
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

/// 桌面壳启动后回传给前端的状态摘要（向后兼容既有顶层字段，同时承载纯远程/多节点扩展信息）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopBootstrapState {
    /// 是否已完成 `LocalOwner` 附着握手。
    pub connected: bool,
    /// 承载模式标识（`attached_owner_pipe` | `remote_only` | `pending_mode_choice`）。
    pub backing: &'static str,
    /// 附着节点权威标识（无本机宿主时为空串）。
    pub node_id: String,
    /// 宿主授予的权限范围（`local_owner` | `unknown`）。
    pub granted_scope: String,
    /// 当前桌面宿主平台标识（`tauri-windows` | `tauri-macos` | `tauri-linux`）。
    pub platform: &'static str,
    /// 宿主实际采用的共享通信协议主版本号。
    pub protocol_version: u32,
    /// 宿主产品语义版本号。
    pub product_version: String,
    /// 宿主接受的可选协议能力标识。
    pub accepted_features: Vec<String>,
    /// 当前桌面启动模式状态（`pending_mode_choice` | `remote_only` | `local_host`）。
    pub mode: DesktopStartupMode,
    /// 已开启且连通的本机宿主摘要（纯远程或待选模式时为 `None`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_host: Option<LocalBootstrapSummary>,
    /// 桌面独立设备身份标识（`PendingModeChoice` 阶段延迟初始化，为 `None`）。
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
    paths: HostPaths,
    node_id: String,
    granted_scope: AccessScope,
    protocol_version: u32,
    product_version: String,
    accepted_features: Vec<String>,
    outbound_tx: mpsc::Sender<ClientFrame>,
    pending_commands: Arc<Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>>,
    inbound_state: Arc<Mutex<InboundDispatchState>>,
    req_prefix: String,
    req_seq: AtomicU64,
    disconnected: Arc<AtomicBool>,
    disconnect_reason: Arc<Mutex<Option<String>>>,
    stop_flag: Arc<AtomicBool>,
    io_thread: Mutex<Option<JoinHandle<()>>>,
}

impl AttachedOwnerClient {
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
        let deadline = Instant::now() + config.attach_deadline;
        let mut stream = connect_or_spawn_stream(config)?;

        let product_ver = auriga_contract::product_version();
        let mut hello = HelloFrame::current(ClientKind::LocalWorkbench);
        product_ver.clone_into(&mut hello.product_version);
        write_client_frame(
            &mut stream,
            &ClientFrame::Hello {
                hello,
                device_assertion: None,
            },
        )?;

        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_secs(2));
        let welcome_frame = read_server_frame_bounded(&mut stream, remaining)?;
        let ServerFrame::Welcome { welcome } = welcome_frame else {
            return Err(format!("本机宿主未接受桌面工作台握手：{welcome_frame:?}"));
        };
        if welcome.granted_scope != AccessScope::LocalOwner {
            return Err(format!(
                "本机桌面程序路径核验未授予 LocalOwner（实际：{:?}），请使用正式同目录安装的 auri-desktop",
                welcome.granted_scope
            ));
        }

        let (outbound_tx, outbound_rx) = mpsc::channel::<ClientFrame>();
        let pending_commands: Arc<Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>> =
            Arc::new(Mutex::new(BTreeMap::new()));
        let inbound_state = Arc::new(Mutex::new(InboundDispatchState::default()));
        let disconnected = Arc::new(AtomicBool::new(false));
        let disconnect_reason = Arc::new(Mutex::new(None));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let io_pending = Arc::clone(&pending_commands);
        let io_inbound = Arc::clone(&inbound_state);
        let io_disc = Arc::clone(&disconnected);
        let io_reason = Arc::clone(&disconnect_reason);
        let io_stop = Arc::clone(&stop_flag);
        let io_thread = std::thread::Builder::new()
            .name("auriga-desktop-pipe-io".to_owned())
            .spawn(move || {
                run_attached_io_loop(
                    stream,
                    &outbound_rx,
                    &io_pending,
                    &io_inbound,
                    &io_disc,
                    &io_reason,
                    &io_stop,
                    on_disconnect.as_ref(),
                );
            })
            .map_err(|err| format!("启动桌面管道 I/O 线程失败：{err}"))?;

        let inst_seq = ATTACHED_INSTANCE_SEQ.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        let req_prefix = format!("desk-{}-{inst_seq}-{stamp:x}", std::process::id());

        Ok(Self {
            paths: config.paths.clone(),
            node_id: welcome.node_id,
            granted_scope: welcome.granted_scope,
            protocol_version: welcome.protocol_version,
            product_version: welcome.product_version,
            accepted_features: welcome.accepted_features,
            outbound_tx,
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
            protocol_version: self.protocol_version,
            product_version: self.product_version.clone(),
            accepted_features: self.accepted_features.clone(),
            mode: DesktopStartupMode::LocalHost,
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
            .map_err(|_| "桌面管道发送通道已关闭".to_owned())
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

    /// 断开当前在槽客户端（仅关闭桌面端通道，绝不向宿主发送 `HostShutdown`）。
    pub fn close_current(&self) {
        self.current().close_client();
    }
}

/// 支持纯远程与延迟按需开启本机宿主的桌面本地客户端容器。
///
/// 在 `PendingModeChoice` 或 `RemoteOnly` 阶段不持有本机槽位且绝不触碰 `blobs_dir`/`host.lock`；
/// 预先注册的主窗口 `ServerFrameCallback` 会在运行期首次激活本机宿主时零丢帧遗传挂载。
pub struct OptionalLocalClientSlot {
    attach_cfg: AttachedClientConfig,
    on_disconnect: Option<DisconnectCallback>,
    slot: RwLock<Option<Arc<DesktopClientSlot>>>,
    frame_callback: Mutex<Option<ServerFrameCallback>>,
    activate_lock: Mutex<()>,
}

impl OptionalLocalClientSlot {
    /// 构建初始未附着本机的延迟激活容器（适用于 `PendingModeChoice` 与 `RemoteOnly`）。
    #[must_use]
    pub fn empty(
        attach_cfg: AttachedClientConfig,
        on_disconnect: Option<DisconnectCallback>,
    ) -> Self {
        Self {
            attach_cfg,
            on_disconnect,
            slot: RwLock::new(None),
            frame_callback: Mutex::new(None),
            activate_lock: Mutex::new(()),
        }
    }

    /// 基于已有 `DesktopClientSlot` 构建已激活容器（适用于默认 `LocalHost` 冷启动）。
    #[must_use]
    pub fn with_slot(
        attach_cfg: AttachedClientConfig,
        slot: Arc<DesktopClientSlot>,
        on_disconnect: Option<DisconnectCallback>,
    ) -> Self {
        Self {
            attach_cfg,
            on_disconnect,
            slot: RwLock::new(Some(slot)),
            frame_callback: Mutex::new(None),
            activate_lock: Mutex::new(()),
        }
    }

    /// 构造非本机模式下的基础 `DesktopBootstrapState`。
    #[must_use]
    pub fn non_local_bootstrap_state(mode: DesktopStartupMode) -> DesktopBootstrapState {
        let backing = match mode {
            DesktopStartupMode::PendingModeChoice => "pending_mode_choice",
            DesktopStartupMode::RemoteOnly | DesktopStartupMode::LocalHost => "remote_only",
        };
        DesktopBootstrapState {
            connected: false,
            backing,
            node_id: String::new(),
            granted_scope: "unknown".to_owned(),
            platform: AttachedOwnerClient::current_platform_tag(),
            protocol_version: auriga_contract::PROTOCOL_VERSION,
            product_version: auriga_contract::product_version().to_owned(),
            accepted_features: Vec::new(),
            mode,
            local_host: None,
            desktop_device_id: None,
            desktop_device_public_key_b64: None,
            desktop_key_protection_level: None,
            desktop_key_error: None,
            remote_nodes: None,
        }
    }

    /// 返回当前已激活的本机客户端槽位（未启用本机时为 `None`）。
    #[must_use]
    pub fn current_slot(&self) -> Option<Arc<DesktopClientSlot>> {
        self.slot
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// 返回当前已激活的本机附着客户端句柄（未启用本机时为 `None`）。
    #[must_use]
    pub fn current_client(&self) -> Option<Arc<AttachedOwnerClient>> {
        self.current_slot().map(|s| s.current())
    }

    /// 返回当前已激活的本机权威 `nodeId`（未启用本机时为 `None`）。
    #[must_use]
    pub fn current_local_node_id(&self) -> Option<String> {
        self.current_client().map(|c| c.node_id.clone())
    }

    /// 返回当前可用于 `auriga-blob` 本地读取的 `blobs_dir`（仅当已启用本机时返回 `Some`）。
    #[must_use]
    pub fn current_blobs_dir(&self) -> Option<PathBuf> {
        self.current_slot()
            .map(|_| self.attach_cfg.paths.blobs_dir.clone())
    }

    /// 幂等记录主窗口下行帧转发回调；若本机槽位已存在则立刻绑定排空，否则在运行期激活时遗传绑定。
    pub fn attach_frame_callback_once(&self, cb: ServerFrameCallback) {
        {
            let mut guard = self
                .frame_callback
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.is_none() {
                *guard = Some(Arc::clone(&cb));
            }
        }
        if let Some(slot) = self.current_slot() {
            slot.attach_frame_callback_once(cb);
        }
    }

    /// 读取当前本机引导状态（未启用本机时返回对应模式空态，绝不触发本机拉起）。
    #[must_use]
    pub fn bootstrap_state(&self, mode: DesktopStartupMode) -> DesktopBootstrapState {
        if let Some(slot) = self.current_slot() {
            let mut state = slot.current().bootstrap_state();
            state.mode = DesktopStartupMode::LocalHost;
            return state;
        }
        Self::non_local_bootstrap_state(mode)
    }

    /// 运行期按需启用并附着本机宿主（幂等防重；入槽前先绑定持久化回调防止丢帧）。
    ///
    /// # Errors
    ///
    /// 存储目录准备失败、拉起守护失败或握手未授予 `LocalOwner` 时返回错误。
    pub fn activate_local_host(&self) -> Result<(DesktopBootstrapState, String), String> {
        let _guard = self
            .activate_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if let Some(existing) = self.current_slot() {
            let client = existing.current();
            if !client.is_disconnected() {
                let mut state = client.bootstrap_state();
                state.mode = DesktopStartupMode::LocalHost;
                return Ok((state, client.node_id.clone()));
            }
            let state = existing.reconnect()?;
            let local_id = existing.current().node_id.clone();
            return Ok((state, local_id));
        }

        self.attach_cfg
            .paths
            .prepare_storage_dirs()
            .map_err(|err| format!("初始化本机存储目录失败：{err}"))?;

        let client = Arc::new(AttachedOwnerClient::connect_or_spawn(
            &self.attach_cfg,
            self.on_disconnect.clone(),
        )?);
        let local_node_id = client.node_id.clone();

        let new_slot = Arc::new(DesktopClientSlot::new(
            self.attach_cfg.clone(),
            client,
            self.on_disconnect.clone(),
        ));
        let saved_cb = self
            .frame_callback
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(cb) = saved_cb {
            new_slot.attach_frame_callback_once(cb);
        }

        let mut state = new_slot.current().bootstrap_state();
        state.mode = DesktopStartupMode::LocalHost;

        let mut slot_guard = self
            .slot
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot_guard = Some(new_slot);
        Ok((state, local_node_id))
    }

    /// 触发已激活本机槽位的受控重连；若尚未启用则直接执行激活。
    ///
    /// # Errors
    ///
    /// 重连或激活失败时返回错误描述。
    pub fn reconnect(&self) -> Result<(DesktopBootstrapState, String), String> {
        if let Some(slot) = self.current_slot() {
            let mut state = slot.reconnect()?;
            state.mode = DesktopStartupMode::LocalHost;
            let local_id = slot.current().node_id.clone();
            return Ok((state, local_id));
        }
        self.activate_local_host()
    }

    /// 关闭当前在槽本机客户端连接（未启用时安全空转）。
    pub fn close_current(&self) {
        if let Some(slot) = self.current_slot() {
            slot.close_current();
        }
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

fn connect_or_spawn_stream(config: &AttachedClientConfig) -> Result<LocalOwnerStream, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(&config.paths.data_dir)
        .map_err(|err| format!("计算本机 Owner 通道端点失败：{err}"))?;

    let mut spawned_daemon = false;
    let deadline = Instant::now() + config.attach_deadline;
    let mut backoff_idx = 0_usize;

    loop {
        match LocalOwnerStream::try_connect(&endpoint) {
            Ok(stream) => return Ok(stream),
            Err(_) if !spawned_daemon => {
                // 仅当目录锁当前无人持有时才后台拉起新的守护进程；
                // 若锁已被持有（如刚启动尚在绑定通道或孤立占位），绝不删锁，进入退避等待或超时报错。
                match DirectoryLock::try_acquire(&config.paths.lock_file, None) {
                    Ok(probe_lock) => {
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
                        spawned_daemon = true;
                    }
                    Err(PlatformError::LockContention { .. }) => {
                        // 锁已被其他进程持有：不拉起新进程，也绝不删锁，尝试等待其通道就绪。
                        spawned_daemon = true;
                    }
                    Err(err) => {
                        return Err(format!("探测数据目录锁失败：{err}"));
                    }
                }
            }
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
                let step_ms = ATTACH_BACKOFF_MS[backoff_idx.min(ATTACH_BACKOFF_MS.len() - 1)];
                backoff_idx = backoff_idx.saturating_add(1);
                let wait = deadline
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(step_ms));
                std::thread::sleep(wait);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_attached_io_loop(
    mut stream: LocalOwnerStream,
    outbound_rx: &mpsc::Receiver<ClientFrame>,
    pending_commands: &Mutex<BTreeMap<String, mpsc::Sender<CommandOutcome>>>,
    inbound_state: &Mutex<InboundDispatchState>,
    disconnected: &AtomicBool,
    disconnect_reason: &Mutex<Option<String>>,
    stop_flag: &AtomicBool,
    on_disconnect: Option<&DisconnectCallback>,
) {
    while !stop_flag.load(Ordering::Acquire) {
        loop {
            match outbound_rx.try_recv() {
                Ok(frame) => {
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

        match read_server_frame_poll(&mut stream, Duration::from_millis(20)) {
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

fn write_client_frame(stream: &mut LocalOwnerStream, frame: &ClientFrame) -> Result<(), String> {
    let bytes = encode_frame_bytes(frame).map_err(|err| format!("编码控制帧失败：{err}"))?;
    stream
        .write_all(&bytes)
        .map_err(|err| format!("发送控制帧失败：{err}"))?;
    stream
        .flush()
        .map_err(|err| format!("刷新控制流失败：{err}"))?;
    Ok(())
}

fn read_server_frame_bounded(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<ServerFrame, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("等待宿主握手响应超时".to_owned());
        }
        if let Some(frame) = read_server_frame_poll(stream, rem.min(Duration::from_millis(50)))? {
            return Ok(frame);
        }
    }
}

fn read_server_frame_poll(
    stream: &mut LocalOwnerStream,
    timeout: Duration,
) -> Result<Option<ServerFrame>, String> {
    let mut first = [0_u8; 1];
    match stream.read_with_timeout(&mut first, timeout) {
        Ok(Some(0)) => return Err("后台宿主意外退出或关闭连接 (EOF)".to_owned()),
        Ok(Some(_)) => {}
        Ok(None) => return Ok(None),
        Err(err) => return Err(format!("读取宿主通道异常：{err}")),
    }

    let mut hdr = [0_u8; 4];
    hdr[0] = first[0];
    stream
        .read_exact(&mut hdr[1..])
        .map_err(|err| format!("读取响应长度头失败：{err}"))?;
    let len = usize::try_from(u32::from_be_bytes(hdr)).unwrap_or(usize::MAX);
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(format!("非法服务端帧长度：{len}"));
    }
    let mut payload = vec![0_u8; len];
    stream
        .read_exact(&mut payload)
        .map_err(|err| format!("读取响应载荷失败：{err}"))?;
    serde_json::from_slice::<ServerFrame>(&payload)
        .map(Some)
        .map_err(|err| format!("解析服务端控制帧失败：{err}"))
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
