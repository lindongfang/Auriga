//! `auri-desktop` —— Auriga Tauri v2 桌面工作台宿主外壳二进制。
//!
//! 启动后直接初始化本机存储并自动拉起/附着本机 `auri daemon`（`LocalOwner`），
//! 同时集成多节点 Direct TLS 1.3 SPKI 固定远程池，以及严格强制执行的封闭 CSP、
//! 最小 `capabilities`、主窗口 `Origin` 校验 `auriga-blob` 代理与外部导航拦截。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use auriga_client::device_auth::format_fingerprint_grouped;
use auriga_client::remote::inspect_certificate;
use auriga_desktop::DesktopPaths;
use auriga_desktop::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, CLOSE_GUARD_EVENT, CloseGuardSummary,
    CloseRequestDecision, DesktopBootstrapState, DesktopClientSlot, DesktopCloseController,
    DesktopEventEmitter, DisconnectCallback, HOST_DISCONNECTED_EVENT, InitialAttachPhase,
    MAIN_WINDOW_LABEL, STAGE_BLOB_ID_HEADER, STAGE_BLOB_MEDIA_TYPE_HEADER, STAGE_BLOB_TTL_HEADER,
    forward_server_frame_to_main, parse_and_validate_stage_blob_request,
};
use auriga_desktop::desktop::blob_protocol::{MAIN_ORIGIN, handle_multinode_blob_request};
use auriga_desktop::desktop::client_config::{RemoteNodeSnapshot, load_desktop_client_config};
use auriga_desktop::desktop::remote_pool::{
    DesktopDeviceKeyPolicy, PairingCodePreview, PairingPollView, PairingSubmitView,
    RemoteEventEmitter, RemoteNodePool, RemotePoolOptions,
};
use auriga_desktop::desktop::security::is_allowed_navigation_url;
use auriga_desktop::logging::{DesktopLog, init_desktop_logging};
#[cfg(windows)]
use auriga_platform::dialog::StartupStage;
use auriga_platform::redaction::redact_sensitive_text;
use auriga_protocol::sideband::StagedBlobInfo;
use auriga_protocol::{ClientFrame, ServerFrame};
use serde::Serialize;
use tauri::http::{Request, Response, StatusCode};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const REMOTE_SERVER_FRAME_EVENT: &str = "auriga://remote-server-frame";
const REMOTE_NODE_STATE_EVENT: &str = "auriga://remote-node-state";
const STAGE_BLOB_NODE_ID_HEADER: &str = "x-auriga-node-id";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct DesktopCliOptions {
    data_dir: Option<PathBuf>,
    log_dir: Option<PathBuf>,
    smoke_exit_after_ready: bool,
    allow_linux_keyfile_fallback: bool,
}

enum ParseOutcome {
    Run(DesktopCliOptions),
    Help,
    Error(String),
}

fn parse_desktop_args<I, S>(args: I) -> ParseOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let mut opts = DesktopCliOptions::default();
    let mut i = 0_usize;
    while i < raw.len() {
        match raw[i].as_str() {
            "-h" | "--help" => return ParseOutcome::Help,
            "--smoke-exit-after-ready" => opts.smoke_exit_after_ready = true,
            "--allow-linux-keyfile-fallback" => opts.allow_linux_keyfile_fallback = true,
            "--data-dir" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return ParseOutcome::Error("--data-dir 缺少路径参数".to_owned());
                };
                opts.data_dir = Some(PathBuf::from(val));
            }
            "--log-dir" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return ParseOutcome::Error("--log-dir 缺少路径参数".to_owned());
                };
                opts.log_dir = Some(PathBuf::from(val));
            }
            other => return ParseOutcome::Error(format!("未知桌面参数：{other}")),
        }
        i += 1;
    }
    ParseOutcome::Run(opts)
}

fn resolve_paths(opts: &DesktopCliOptions) -> Result<DesktopPaths, auriga_platform::PlatformError> {
    match (&opts.data_dir, &opts.log_dir) {
        (Some(d), Some(l)) => DesktopPaths::from_data_dir(d, l),
        (Some(d), None) => DesktopPaths::from_data_dir(d, d.join("logs")),
        (None, Some(l)) => {
            let mut base = DesktopPaths::resolve_default()?;
            #[cfg(windows)]
            {
                base.log_dir = auriga_platform::paths::absolute_directory(l)?;
            }
            #[cfg(not(windows))]
            base.log_dir.clone_from(l);
            Ok(base)
        }
        (None, None) => DesktopPaths::resolve_default(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StartupReadiness {
    Pending,
    Ready(f64),
    Failed,
}

enum WindowBuildOutcome {
    Ready(AppHandle, Box<WebviewWindow>),
    Aborted,
}

struct StartupCoordinator {
    local_slot: OnceLock<Arc<DesktopClientSlot>>,
    readiness_rx: tokio::sync::watch::Receiver<StartupReadiness>,
    cancel_attach: AtomicBool,
    attach_failed: AtomicBool,
    attach_handshake_ms: Mutex<Option<f64>>,
}

impl StartupCoordinator {
    fn ready(slot: Arc<DesktopClientSlot>, attach_handshake_ms: f64) -> Self {
        let local_slot = OnceLock::new();
        let _ = local_slot.set(slot);
        let (_tx, readiness_rx) =
            tokio::sync::watch::channel(StartupReadiness::Ready(attach_handshake_ms));
        Self {
            local_slot,
            readiness_rx,
            cancel_attach: AtomicBool::new(false),
            attach_failed: AtomicBool::new(false),
            attach_handshake_ms: Mutex::new(Some(attach_handshake_ms)),
        }
    }

    fn pending() -> (Self, tokio::sync::watch::Sender<StartupReadiness>) {
        let (tx, readiness_rx) = tokio::sync::watch::channel(StartupReadiness::Pending);
        (
            Self {
                local_slot: OnceLock::new(),
                readiness_rx,
                cancel_attach: AtomicBool::new(false),
                attach_failed: AtomicBool::new(false),
                attach_handshake_ms: Mutex::new(None),
            },
            tx,
        )
    }

    fn slot(&self) -> Result<&Arc<DesktopClientSlot>, String> {
        self.local_slot
            .get()
            .ok_or_else(|| "本机宿主连接尚未就绪".to_owned())
    }

    fn recorded_attach_ms(&self) -> Option<f64> {
        self.attach_handshake_ms.lock().ok().and_then(|g| *g)
    }

    async fn wait_ready(&self) -> Result<f64, String> {
        let mut rx = self.readiness_rx.clone();
        loop {
            let state = *rx.borrow_and_update();
            match state {
                StartupReadiness::Ready(ms) => return Ok(ms),
                StartupReadiness::Failed => {
                    return Err("无法附着本机节点。请检查节点状态及版本，然后重试。".to_owned());
                }
                StartupReadiness::Pending => {
                    if rx.changed().await.is_err() {
                        return Err("无法附着本机节点。请检查节点状态及版本，然后重试。".to_owned());
                    }
                }
            }
        }
    }
}

struct DesktopShellState {
    startup: Arc<StartupCoordinator>,
    remote_pool: Arc<RemoteNodePool>,
    close_ctrl: Arc<DesktopCloseController>,
    boot_t0: Instant,
    smoke_exit_after_ready: bool,
    smoke_exit_triggered: AtomicBool,
}

impl DesktopShellState {
    fn build_bootstrap_state(&self, slot: &DesktopClientSlot) -> DesktopBootstrapState {
        let mut state = slot.current().bootstrap_state();
        let (identity, key_err) = self.remote_pool.desktop_identity_snapshot();
        if let Some(id) = identity {
            state.desktop_device_id = Some(id.device_id);
            state.desktop_device_public_key_b64 = Some(id.public_key_b64);
            state.desktop_key_protection_level = Some(id.protection_level);
        }
        state.desktop_key_error = key_err;
        state.remote_nodes = Some(self.remote_pool.list_nodes());
        state
    }
}

struct TauriMainEmitter {
    app: AppHandle,
}

impl DesktopEventEmitter for TauriMainEmitter {
    fn emit_to_window(
        &self,
        label: &str,
        event: &str,
        payload: &ServerFrame,
    ) -> Result<(), String> {
        self.app
            .emit_to(label, event, payload)
            .map_err(|err| err.to_string())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteServerFramePayload<'a> {
    node_id: &'a str,
    connection_generation: u64,
    frame: &'a ServerFrame,
}

struct TauriRemoteEventEmitter {
    app: AppHandle,
}

impl RemoteEventEmitter for TauriRemoteEventEmitter {
    fn emit_remote_frame(&self, node_id: &str, connection_generation: u64, frame: &ServerFrame) {
        let payload = RemoteServerFramePayload {
            node_id,
            connection_generation,
            frame,
        };
        let _ = self
            .app
            .emit_to(MAIN_WINDOW_LABEL, REMOTE_SERVER_FRAME_EVENT, payload);
    }

    fn emit_remote_node_state(&self, snapshot: &RemoteNodeSnapshot) {
        let _ = self
            .app
            .emit_to(MAIN_WINDOW_LABEL, REMOTE_NODE_STATE_EVENT, snapshot);
    }
}

fn attach_local_frame_callback(app: &AppHandle, slot: &DesktopClientSlot) {
    let emitter = TauriMainEmitter { app: app.clone() };
    slot.attach_frame_callback_once(Arc::new(move |frame| {
        let _ = forward_server_frame_to_main(&emitter, &frame);
    }));
}

fn record_smoke_stage(smoke_exit_after_ready: bool, stage: &'static str) {
    if smoke_exit_after_ready {
        tracing::info!(target: "auriga_desktop::startup", smoke_stage = stage);
    }
}

#[tauri::command]
async fn desktop_bootstrap_state(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<DesktopBootstrapState, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许访问 desktop_bootstrap_state".to_owned());
    }
    record_smoke_stage(state.smoke_exit_after_ready, "bootstrap_invoked");
    let attach_handshake_ms = match state.startup.wait_ready().await {
        Ok(ms) => {
            record_smoke_stage(state.smoke_exit_after_ready, "bootstrap_wait_ready_ok");
            ms
        }
        Err(err) => {
            record_smoke_stage(state.smoke_exit_after_ready, "bootstrap_wait_ready_err");
            return Err(err);
        }
    };
    let slot = state.startup.slot()?;
    attach_local_frame_callback(&app, slot);
    let snapshot = state.build_bootstrap_state(slot);
    if state.smoke_exit_after_ready && !state.smoke_exit_triggered.swap(true, Ordering::AcqRel) {
        let first_ready_ms = state.boot_t0.elapsed().as_secs_f64() * 1000.0;
        let metrics = serde_json::json!({
            "attachHandshakeMs": attach_handshake_ms,
            "firstReadyMs": first_ready_ms,
        });
        println!("{metrics}");
        let _ = std::io::stdout().flush();
        record_smoke_stage(true, "smoke_metrics_flushed");
        let app_handle = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            app_handle.exit(0);
        });
    }
    Ok(snapshot)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_send_frame(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    frame: ClientFrame,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许发送控制帧".to_owned());
    }
    state.startup.slot()?.current().send_frame(frame)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopStagedBlob {
    blob_id: String,
    owner_client_id: String,
    media_type: String,
    byte_len: u64,
    sha256_hex: String,
    is_ephemeral: bool,
    expires_at_ms: Option<i64>,
    root_session_id: Option<String>,
}

impl From<StagedBlobInfo> for DesktopStagedBlob {
    fn from(info: StagedBlobInfo) -> Self {
        Self {
            blob_id: info.blob_id,
            owner_client_id: info.owner_client_id,
            media_type: info.media_type,
            byte_len: info.byte_len,
            sha256_hex: info.sha256_hex,
            is_ephemeral: info.is_ephemeral,
            expires_at_ms: info.expires_at_ms,
            root_session_id: info.root_session_id,
        }
    }
}

#[tauri::command]
async fn desktop_stage_ephemeral_blob(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    request: tauri::ipc::Request<'_>,
) -> Result<DesktopStagedBlob, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许上行临时附件".to_owned());
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(
            "desktop_stage_ephemeral_blob 仅接受原始字节 InvokeBody::Raw 请求体".to_owned(),
        );
    };
    let headers = request.headers();
    let blob_id_hdr = headers
        .get(STAGE_BLOB_ID_HEADER)
        .and_then(|v| v.to_str().ok());
    let media_type_hdr = headers
        .get(STAGE_BLOB_MEDIA_TYPE_HEADER)
        .and_then(|v| v.to_str().ok());
    let ttl_hdr = headers
        .get(STAGE_BLOB_TTL_HEADER)
        .and_then(|v| v.to_str().ok());
    let target_node_id = headers
        .get(STAGE_BLOB_NODE_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let parsed =
        parse_and_validate_stage_blob_request(blob_id_hdr, media_type_hdr, ttl_hdr, bytes.len())?;

    let slot = state.startup.slot()?;
    let local_node_id = slot.current_local_node_id();
    if let Some(ref target_node) = target_node_id
        && local_node_id.as_str() != target_node.as_str()
    {
        return state
            .remote_pool
            .stage_remote_blob_async(
                target_node,
                &parsed.blob_id,
                &parsed.media_type,
                bytes.clone().into(),
            )
            .await
            .map(DesktopStagedBlob::from);
    }

    slot.current()
        .stage_ephemeral_blob(
            &parsed.blob_id,
            &parsed.media_type,
            bytes,
            parsed.ttl_seconds,
            Duration::from_secs(10),
        )
        .map(DesktopStagedBlob::from)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_query_close_guard(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<CloseGuardSummary, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许查询关窗守卫状态".to_owned());
    }
    state
        .startup
        .slot()?
        .current()
        .query_close_guard(Duration::from_secs(3))
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_pick_directory(window: WebviewWindow) -> Result<Option<String>, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许调用目录选择接口".to_owned());
    }
    // 保持最小零宽泛对话框/文件系统插件依赖；本机与远程均统一使用受控 `host_list_directories` 协议浏览目录。
    Ok(None)
}

#[tauri::command]
#[cfg_attr(not(windows), allow(clippy::unused_async))]
async fn desktop_write_clipboard_text(window: WebviewWindow, text: String) -> Result<(), String> {
    use auriga_platform::clipboard::{
        ClipboardWriteError, MAX_CLIPBOARD_TEXT_BYTES, write_owned_text_with_owner,
    };

    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许写入剪贴板".to_owned());
    }
    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(ClipboardWriteError::TooLarge.code().to_owned());
    }
    #[cfg(windows)]
    {
        let hwnd = window
            .hwnd()
            .map(|raw| raw.0 as isize)
            .map_err(|_| ClipboardWriteError::SystemFailed.code().to_owned())?;
        if !auriga_platform::clipboard::is_window_foreground_or_owned(hwnd) {
            return Err(ClipboardWriteError::Unfocused.code().to_owned());
        }
        let write_result = tauri::async_runtime::spawn_blocking(move || {
            write_owned_text_with_owner(Some(hwnd), text)
        })
        .await
        .map_err(|_| ClipboardWriteError::SystemFailed.code().to_owned())?;
        write_result.map_err(|err| err.code().to_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = write_owned_text_with_owner(None, text);
        Err(ClipboardWriteError::Unsupported.code().to_owned())
    }
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_confirm_close_window(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许确认关窗".to_owned());
    }
    state.close_ctrl.arm_allow_close_once();
    if let Err(err) = window.close() {
        state.close_ctrl.disarm_allow_close_once();
        return Err(err.to_string());
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_reconnect_host(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<DesktopBootstrapState, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许触发宿主重连".to_owned());
    }
    let slot = state.startup.slot()?;
    attach_local_frame_callback(&app, slot);
    let _boot = slot.reconnect()?;
    let local_node_id = slot.current_local_node_id();
    state.remote_pool.disconnect_self_loopback(&local_node_id);
    Ok(state.build_bootstrap_state(slot))
}

#[tauri::command]
async fn desktop_remote_send_frame(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    node_id: String,
    connection_generation: u64,
    frame: ClientFrame,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许向远程节点发送控制帧".to_owned());
    }
    state
        .remote_pool
        .send_frame_for_generation(&node_id, connection_generation, frame)
        .await
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_remote_nodes_list(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<Vec<RemoteNodeSnapshot>, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许查询远程节点清单".to_owned());
    }
    Ok(state.remote_pool.list_nodes())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_preview_pairing_code(
    window: WebviewWindow,
    raw_code: String,
) -> Result<PairingCodePreview, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许预览配对码".to_owned());
    }
    RemoteNodePool::preview_pairing_code(&raw_code)
}

#[tauri::command]
async fn desktop_submit_pairing(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    raw_code: String,
    label: Option<String>,
) -> Result<PairingSubmitView, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许提交远程配对".to_owned());
    }
    state
        .remote_pool
        .submit_pairing_async(&raw_code, label.as_deref())
        .await
}

#[tauri::command]
async fn desktop_poll_pairing(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    pairing_session_id: String,
) -> Result<PairingPollView, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许轮询远程配对状态".to_owned());
    }
    state
        .remote_pool
        .poll_pairing_async(&pairing_session_id)
        .await
}

#[tauri::command]
async fn desktop_connect_remote_node(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    node_id: String,
) -> Result<RemoteNodeSnapshot, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许连接远程节点".to_owned());
    }
    state.remote_pool.connect_node_async(&node_id).await
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_disconnect_remote_node(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    node_id: String,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许断开远程节点".to_owned());
    }
    state.startup.slot()?;
    state.remote_pool.disconnect_node(&node_id);
    Ok(())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_remove_remote_node(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    node_id: String,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许移除远程节点".to_owned());
    }
    state.startup.slot()?;
    state.remote_pool.remove_node(&node_id)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_probe_remote_connections(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许触发远程探活".to_owned());
    }
    state.startup.slot()?;
    state.remote_pool.probe_all_connections();
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InspectedTlsCertSummary {
    mode: &'static str,
    spki_fingerprint_hex: String,
    spki_grouped_fingerprint: String,
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_inspect_tls_cert(
    window: WebviewWindow,
    cert_pem_path: String,
    key_pem_path: String,
) -> Result<InspectedTlsCertSummary, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许预检自定义 TLS 证书".to_owned());
    }
    let clean_cert = cert_pem_path.trim();
    let clean_key = key_pem_path.trim();
    if clean_cert.is_empty() || clean_key.is_empty() {
        return Err("自定义证书与私钥路径均不能为空".to_owned());
    }
    let canon_cert = fs::canonicalize(clean_cert)
        .map_err(|err| format!("规范化证书路径失败（{clean_cert}）：{err}"))?;
    let canon_key = fs::canonicalize(clean_key)
        .map_err(|err| format!("规范化私钥路径失败（{clean_key}）：{err}"))?;
    let spki_fingerprint_hex =
        inspect_certificate(&canon_cert, &canon_key).map_err(|err| redact_sensitive_text(&err))?;
    let spki_grouped_fingerprint = format_fingerprint_grouped(&spki_fingerprint_hex);
    Ok(InspectedTlsCertSummary {
        mode: "custom_certificate",
        spki_fingerprint_hex,
        spki_grouped_fingerprint,
    })
}

async fn respond_blob_protocol_async(
    startup: &StartupCoordinator,
    remote_pool: &Arc<RemoteNodePool>,
    is_main: bool,
    req: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let origins: Vec<&str> = req
        .headers()
        .get_all("Origin")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    let range = req.headers().get("Range").and_then(|v| v.to_str().ok());
    let method = req.method().as_str();
    let Ok(local_slot) = startup.slot() else {
        return empty_status_response(StatusCode::SERVICE_UNAVAILABLE);
    };

    match handle_multinode_blob_request(
        Some(local_slot.as_ref()),
        remote_pool,
        is_main,
        MAIN_ORIGIN,
        method,
        &origins,
        req.uri().path(),
        range,
    )
    .await
    {
        Ok(blob) => {
            let mut builder = Response::builder().status(blob.status);
            for (k, v) in blob.headers {
                builder = builder.header(k, v);
            }
            builder
                .body(blob.body)
                .unwrap_or_else(|_| empty_status_response(StatusCode::INTERNAL_SERVER_ERROR))
        }
        Err(_) => empty_status_response(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

fn empty_status_response(status: StatusCode) -> Response<Vec<u8>> {
    let mut resp = Response::new(Vec::new());
    *resp.status_mut() = status;
    resp
}

fn main() -> ExitCode {
    let boot_t0 = Instant::now();
    #[cfg(windows)]
    let Ok(_installation) = auriga_platform::installation::guard_current_image() else {
        eprintln!("auri-desktop: 安装维护尚未完成或无法确认安装状态。");
        return ExitCode::from(1);
    };
    let opts = match parse_desktop_args(env::args().skip(1)) {
        ParseOutcome::Run(o) => o,
        ParseOutcome::Help => {
            println!(
                "auri-desktop [--data-dir <PATH>] [--log-dir <PATH>] [--allow-linux-keyfile-fallback] [--smoke-exit-after-ready]"
            );
            return ExitCode::SUCCESS;
        }
        ParseOutcome::Error(msg) => {
            eprintln!("auri-desktop: {msg}");
            return ExitCode::from(2);
        }
    };

    run_desktop_shell(&opts, boot_t0)
}

#[cfg(windows)]
fn report_startup_failure(
    stage: StartupStage,
    code: Option<i32>,
    detail: std::fmt::Arguments<'_>,
    interactive: bool,
) {
    use std::os::windows::io::AsRawHandle as _;

    // GUI 进程没有标准错误句柄时，Rust 的写入仍可能报告成功。
    let mut stderr = std::io::stderr().lock();
    let handle = stderr.as_raw_handle();
    let sent = !handle.is_null()
        && handle as isize != -1
        && writeln!(stderr, "auri-desktop: {detail}").is_ok();
    drop(stderr);
    if !sent && interactive {
        auriga_platform::dialog::show_startup_failure(stage, code);
    }
}

fn prepare_desktop_directories(
    paths: &DesktopPaths,
    #[cfg(windows)] interactive: bool,
) -> Result<DesktopLog, ()> {
    if let Err(err) = fs::create_dir_all(&paths.log_dir) {
        #[cfg(windows)]
        report_startup_failure(
            StartupStage::Log,
            err.raw_os_error(),
            format_args!(
                "stage=log-dir category={:?} os_error={}",
                err.kind(),
                err.raw_os_error()
                    .map_or_else(|| "unavailable".to_owned(), |n| n.to_string())
            ),
            interactive,
        );
        #[cfg(not(windows))]
        eprintln!("auri-desktop: 初始化桌面日志目录失败：{err}");
        return Err(());
    }
    // Windows 正式桌面没有控制台，创建 WebView 配置目录之前就要能记录失败。
    #[cfg(windows)]
    let log_writer = init_desktop_logging(&paths.log_dir);
    let profile_dir = paths.data_dir.join("webview-profile");
    if let Err(err) = fs::create_dir_all(&profile_dir) {
        #[cfg(windows)]
        report_webview_failure(StartupStage::Profile, err.raw_os_error(), interactive);
        #[cfg(not(windows))]
        eprintln!(
            "auri-desktop: 创建桌面 WebView 配置目录失败（{}）：{err}",
            profile_dir.display()
        );
        return Err(());
    }

    #[cfg(not(windows))]
    let log_writer = init_desktop_logging(&paths.log_dir);

    Ok(log_writer)
}

fn prepare_desktop_startup(opts: &DesktopCliOptions) -> Result<(DesktopPaths, DesktopLog), ()> {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(err) => {
            #[cfg(windows)]
            report_startup_failure(
                StartupStage::Resolve,
                match &err {
                    auriga_platform::PlatformError::Io { source, .. } => source.raw_os_error(),
                    _ => None,
                },
                format_args!("解析桌面宿主目录失败：{err}"),
                !opts.smoke_exit_after_ready,
            );
            #[cfg(not(windows))]
            eprintln!("auri-desktop: 解析桌面宿主目录失败：{err}");
            return Err(());
        }
    };

    let log = prepare_desktop_directories(
        &paths,
        #[cfg(windows)]
        !opts.smoke_exit_after_ready,
    )?;
    Ok((paths, log))
}

fn load_startup_client_config(
    data_dir: &std::path::Path,
    #[cfg(windows)] interactive: bool,
    #[cfg(not(windows))] _interactive: bool,
) -> Result<auriga_desktop::desktop::client_config::DesktopClientConfig, ()> {
    match load_desktop_client_config(data_dir) {
        Ok(cfg) => Ok(cfg),
        Err(err) => {
            #[cfg(windows)]
            {
                let logged = auriga_desktop::logging::startup_error_written(|| {
                    tracing::error!("加载桌面客户端配置失败：{err}");
                });
                let code = err
                    .rsplit_once(" os_error=")
                    .and_then(|(_, n)| n.parse().ok());
                report_startup_failure(
                    StartupStage::Config,
                    code,
                    format_args!("加载桌面客户端配置失败：{err}"),
                    !logged && interactive,
                );
            }
            #[cfg(not(windows))]
            eprintln!("auri-desktop: 加载桌面客户端配置失败：{err}");
            Err(())
        }
    }
}

fn report_attachment_failure(smoke_exit_after_ready: bool) -> ExitCode {
    eprintln!("auri-desktop: 无法附着本机节点。请检查节点状态及版本，然后重试。");
    #[cfg(windows)]
    if !smoke_exit_after_ready {
        auriga_platform::dialog::show_attachment_failure();
    }
    #[cfg(not(windows))]
    let _ = smoke_exit_after_ready;
    ExitCode::from(1)
}

fn run_desktop_shell(opts: &DesktopCliOptions, boot_t0: Instant) -> ExitCode {
    let Ok((paths, _log_writer)) = prepare_desktop_startup(opts) else {
        return ExitCode::from(1);
    };
    let Ok(client_cfg) = load_startup_client_config(&paths.data_dir, !opts.smoke_exit_after_ready)
    else {
        return ExitCode::from(1);
    };
    record_smoke_stage(opts.smoke_exit_after_ready, "dirs_ready");

    let app_handle_slot: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));
    let on_disconnect = make_disconnect_callback(&app_handle_slot);
    let allow_linux_fallback =
        auriga_desktop::keyvault_adapter::resolve_allow_linux_keyfile_fallback(
            &paths.data_dir,
            opts.allow_linux_keyfile_fallback,
        );
    let mut attach_cfg = AttachedClientConfig::for_paths(paths.clone());
    attach_cfg.allow_linux_keyfile_fallback = allow_linux_fallback;

    let Ok(attach_phase) =
        AttachedOwnerClient::begin_connect_or_spawn(&attach_cfg, Some(Arc::clone(&on_disconnect)))
    else {
        return report_attachment_failure(opts.smoke_exit_after_ready);
    };
    record_smoke_stage(
        opts.smoke_exit_after_ready,
        match &attach_phase {
            InitialAttachPhase::Connected(_) => "attach_connected",
            InitialAttachPhase::SpawnedPending(_) => "attach_spawned",
        },
    );

    let key_policy = DesktopDeviceKeyPolicy::for_data_dir(&paths.data_dir, allow_linux_fallback);
    let close_ctrl = Arc::new(DesktopCloseController::default());
    let app_handle_slot_for_exit = Arc::clone(&app_handle_slot);

    let Ok((startup, remote_pool, window_tx, startup_thread)) = init_startup_context(
        attach_phase,
        &paths.data_dir,
        key_policy,
        &client_cfg,
        attach_cfg,
        on_disconnect,
        boot_t0,
        opts.smoke_exit_after_ready,
    ) else {
        return report_attachment_failure(opts.smoke_exit_after_ready);
    };
    record_smoke_stage(opts.smoke_exit_after_ready, "context_ready");

    let Ok(app) = build_desktop_tauri_app(
        &paths,
        &startup,
        &remote_pool,
        &close_ctrl,
        boot_t0,
        opts.smoke_exit_after_ready,
        app_handle_slot,
        window_tx,
    ) else {
        startup.cancel_attach.store(true, Ordering::Release);
        if let Some(handle) = startup_thread {
            let _ = handle.join();
        }
        remote_pool.shutdown();
        if let Some(slot) = startup.local_slot.get() {
            slot.close_current();
        }
        return ExitCode::from(1);
    };

    record_smoke_stage(opts.smoke_exit_after_ready, "event_loop_entered");
    let code = run_desktop_event_loop(
        app,
        &startup,
        &remote_pool,
        &close_ctrl,
        &app_handle_slot_for_exit,
    );
    record_smoke_stage(opts.smoke_exit_after_ready, "event_loop_exited");
    startup.cancel_attach.store(true, Ordering::Release);
    if let Some(handle) = startup_thread {
        let _ = handle.join();
    }
    if startup.attach_failed.load(Ordering::Acquire) {
        return report_attachment_failure(opts.smoke_exit_after_ready);
    }
    if code == 0 {
        if !opts.smoke_exit_after_ready
            && let Some(attach_handshake_ms) = startup.recorded_attach_ms()
        {
            tracing::debug!(
                target: "auriga_desktop::startup",
                desktop_pid = std::process::id(),
                attach_handshake_ms,
                "initial_attach"
            );
        }
        ExitCode::SUCCESS
    } else {
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
}

type StartupContext = (
    Arc<StartupCoordinator>,
    Arc<RemoteNodePool>,
    Option<mpsc::SyncSender<WindowBuildOutcome>>,
    Option<std::thread::JoinHandle<()>>,
);

#[allow(clippy::too_many_arguments)]
fn init_startup_context(
    attach_phase: InitialAttachPhase,
    data_dir: &std::path::Path,
    key_policy: DesktopDeviceKeyPolicy,
    client_cfg: &auriga_desktop::desktop::client_config::DesktopClientConfig,
    attach_cfg: AttachedClientConfig,
    on_disconnect: DisconnectCallback,
    boot_t0: Instant,
    smoke_exit_after_ready: bool,
) -> Result<StartupContext, ()> {
    match attach_phase {
        InitialAttachPhase::Connected(client) => {
            let attach_handshake_ms = boot_t0.elapsed().as_secs_f64() * 1000.0;
            let local_slot = Arc::new(DesktopClientSlot::new(
                attach_cfg,
                Arc::new(client),
                Some(on_disconnect),
            ));
            let remote_pool = RemoteNodePool::for_window(
                data_dir,
                key_policy,
                Some(Arc::clone(&local_slot)),
                Arc::new(auriga_desktop::desktop::remote_pool::NoopRemoteEventEmitter),
                client_cfg,
                &RemotePoolOptions::default(),
            );
            let startup = Arc::new(StartupCoordinator::ready(local_slot, attach_handshake_ms));
            Ok((startup, remote_pool, None, None))
        }
        InitialAttachPhase::SpawnedPending(pending) => {
            let remote_pool = RemoteNodePool::for_pending_window(
                data_dir,
                key_policy,
                Arc::new(auriga_desktop::desktop::remote_pool::NoopRemoteEventEmitter),
                client_cfg,
                &RemotePoolOptions::default(),
            );
            let (startup_raw, ready_tx) = StartupCoordinator::pending();
            let startup = Arc::new(startup_raw);
            let (window_tx, window_rx) = mpsc::sync_channel::<WindowBuildOutcome>(1);
            let startup_for_bg = Arc::clone(&startup);
            let pool_for_bg = Arc::clone(&remote_pool);
            let Ok(bg_handle) = std::thread::Builder::new()
                .name("auriga-desktop-startup".to_owned())
                .spawn(move || {
                    run_spawned_attach_worker(
                        pending,
                        attach_cfg,
                        on_disconnect,
                        boot_t0,
                        smoke_exit_after_ready,
                        &startup_for_bg,
                        &pool_for_bg,
                        &ready_tx,
                        &window_rx,
                    );
                })
            else {
                remote_pool.shutdown();
                return Err(());
            };
            Ok((startup, remote_pool, Some(window_tx), Some(bg_handle)))
        }
    }
}

fn await_attach_and_device_identity(
    pending: auriga_desktop::desktop::attached_pipe::PendingSpawnedAttach,
    data_dir: &std::path::Path,
    boot_t0: Instant,
    startup: &Arc<StartupCoordinator>,
    remote_pool: &Arc<RemoteNodePool>,
) -> Result<(AttachedOwnerClient, f64), String> {
    // 仅在桌面已确认锁空闲并亲自拉起同目录官方节点后，与节点启动及握手并发初始化独立槽位的桌面设备身份；
    // Windows 全新数据根下先只读等待节点写入锁元数据并让出极短窗口，让节点稳定先占 TPM 队头，桌面紧随排入队列，
    // 将节点 SQLite 建表、监听绑定与本地握手完全重叠到桌面设备密钥初始化耗时内；
    // 两者全部完成后才显示主窗口并放行 bootstrap，保持启动同步语义与零提前就绪。
    #[cfg(windows)]
    let lock_meta_path = {
        let keys_dir = data_dir.join("keys");
        let has_existing_desktop_key = keys_dir.join("desktop_device.tpm.slot").exists()
            || keys_dir.join("desktop_device.dpapi").exists();
        (!has_existing_desktop_key).then(|| {
            auriga_platform::lock::DirectoryLock::metadata_path(&data_dir.join("host.lock"))
        })
    };
    #[cfg(not(windows))]
    let _ = data_dir;
    std::thread::scope(|scope| {
        let identity_handle = scope.spawn(|| {
            #[cfg(windows)]
            if let Some(meta_path) = lock_meta_path.as_ref() {
                let yield_deadline = Instant::now() + Duration::from_millis(100);
                while !startup.cancel_attach.load(Ordering::Acquire)
                    && !meta_path.exists()
                    && Instant::now() < yield_deadline
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if !startup.cancel_attach.load(Ordering::Acquire) && meta_path.exists() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            if !startup.cancel_attach.load(Ordering::Acquire) {
                remote_pool.initialize_device_identity();
            }
        });
        let attach_outcome = pending
            .finish_cancellable(&startup.cancel_attach)
            .map(|client| (client, boot_t0.elapsed().as_secs_f64() * 1000.0));
        let _ = identity_handle.join();
        attach_outcome
    })
}

#[allow(clippy::too_many_arguments)]
fn run_spawned_attach_worker(
    pending: auriga_desktop::desktop::attached_pipe::PendingSpawnedAttach,
    attach_cfg: AttachedClientConfig,
    on_disconnect: DisconnectCallback,
    boot_t0: Instant,
    smoke_exit_after_ready: bool,
    startup: &Arc<StartupCoordinator>,
    remote_pool: &Arc<RemoteNodePool>,
    ready_tx: &tokio::sync::watch::Sender<StartupReadiness>,
    window_rx: &mpsc::Receiver<WindowBuildOutcome>,
) {
    let attach_res = await_attach_and_device_identity(
        pending,
        &attach_cfg.paths.data_dir,
        boot_t0,
        startup,
        remote_pool,
    );
    let Ok((client, attach_handshake_ms)) = attach_res else {
        record_smoke_stage(smoke_exit_after_ready, "attach_worker_failed");
        if !startup.cancel_attach.load(Ordering::Acquire) {
            startup.attach_failed.store(true, Ordering::Release);
        }
        let _ = ready_tx.send(StartupReadiness::Failed);
        if let Ok(WindowBuildOutcome::Ready(app_handle, _)) = window_rx.recv() {
            app_handle.exit(1);
        }
        return;
    };
    record_smoke_stage(smoke_exit_after_ready, "attach_worker_connected");

    if startup.cancel_attach.load(Ordering::Acquire) {
        client.close_client();
        let _ = ready_tx.send(StartupReadiness::Failed);
        return;
    }

    let slot = Arc::new(DesktopClientSlot::new(
        attach_cfg,
        Arc::new(client),
        Some(on_disconnect),
    ));
    if !remote_pool.set_local_slot(Arc::clone(&slot))
        || startup.local_slot.set(Arc::clone(&slot)).is_err()
    {
        slot.close_current();
        startup.attach_failed.store(true, Ordering::Release);
        let _ = ready_tx.send(StartupReadiness::Failed);
        if let Ok(WindowBuildOutcome::Ready(app_handle, _)) = window_rx.recv() {
            app_handle.exit(1);
        }
        return;
    }
    if let Ok(mut guard) = startup.attach_handshake_ms.lock() {
        *guard = Some(attach_handshake_ms);
    }

    if !smoke_exit_after_ready {
        remote_pool.connect_all_saved();
    }

    let Ok(WindowBuildOutcome::Ready(app_handle, window)) = window_rx.recv() else {
        let _ = ready_tx.send(StartupReadiness::Failed);
        return;
    };
    if startup.cancel_attach.load(Ordering::Acquire) {
        let _ = ready_tx.send(StartupReadiness::Failed);
        return;
    }

    let ready_tx_main = ready_tx.clone();
    let app_for_show = app_handle.clone();
    let dispatch = app_handle.run_on_main_thread(move || {
        #[cfg(windows)]
        let shown = window_step(
            StartupStage::Show,
            !smoke_exit_after_ready,
            window.show(),
            |code| app_for_show.exit(code),
        )
        .is_some();
        #[cfg(not(windows))]
        let shown = match window.show() {
            Ok(()) => true,
            Err(err) => {
                eprintln!("auri-desktop: 显示主窗口失败：{err}");
                app_for_show.exit(1);
                false
            }
        };
        if shown {
            record_smoke_stage(smoke_exit_after_ready, "window_shown");
            let _ = ready_tx_main.send(StartupReadiness::Ready(attach_handshake_ms));
        } else {
            let _ = ready_tx_main.send(StartupReadiness::Failed);
        }
    });
    if dispatch.is_err() {
        let _ = ready_tx.send(StartupReadiness::Failed);
    }
}

fn make_disconnect_callback(app_handle_slot: &Arc<Mutex<Option<AppHandle>>>) -> DisconnectCallback {
    let handle_slot_for_cb = Arc::clone(app_handle_slot);
    Arc::new(move |reason| {
        if let Ok(guard) = handle_slot_for_cb.lock()
            && let Some(app_handle) = guard.as_ref()
        {
            let _ = app_handle.emit_to(
                MAIN_WINDOW_LABEL,
                HOST_DISCONNECTED_EVENT,
                serde_json::json!({ "reason": reason }),
            );
        }
    })
}

fn run_desktop_event_loop(
    app: tauri::App,
    startup: &Arc<StartupCoordinator>,
    remote_pool: &Arc<RemoteNodePool>,
    close_ctrl: &Arc<DesktopCloseController>,
    app_handle_slot: &Arc<Mutex<Option<AppHandle>>>,
) -> i32 {
    let startup_for_run = Arc::clone(startup);
    let remote_pool_for_run = Arc::clone(remote_pool);
    let close_ctrl_for_run = Arc::clone(close_ctrl);
    let app_handle_slot_for_run = Arc::clone(app_handle_slot);
    app.run_return(move |app_handle, event| {
        if let RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
            && label == MAIN_WINDOW_LABEL
            && let Some(slot) = startup_for_run.local_slot.get()
        {
            let current_client = slot.current();
            if let CloseRequestDecision::PreventAndWarn(guard) = close_ctrl_for_run
                .evaluate_close_request(&current_client, Duration::from_millis(300))
            {
                api.prevent_close();
                let _ = app_handle.emit_to(MAIN_WINDOW_LABEL, CLOSE_GUARD_EVENT, guard);
            }
        }
        if let RunEvent::Exit = event {
            startup_for_run.cancel_attach.store(true, Ordering::Release);
            if let Some(slot) = startup_for_run.local_slot.get() {
                slot.clear_frame_callback();
            }
            remote_pool_for_run.set_event_emitter(Arc::new(
                auriga_desktop::desktop::remote_pool::NoopRemoteEventEmitter,
            ));
            if let Ok(mut guard) = app_handle_slot_for_run.lock() {
                *guard = None;
            }
            if let Some(slot) = startup_for_run.local_slot.get() {
                slot.close_current();
            }
            remote_pool_for_run.shutdown();
        }
    })
}

#[cfg(windows)]
fn report_webview_failure(step: StartupStage, code: Option<i32>, interactive: bool) {
    let stage = match step {
        StartupStage::Profile => "profile",
        StartupStage::Build => "build",
        StartupStage::Show => "show",
        _ => unreachable!("WebView stage"),
    };
    let detail = match code {
        Some(n) if stage == "profile" => n.to_string(),
        Some(n) => format!("0x{n:08X}"),
        None => "unavailable".to_owned(),
    };
    let logged = auriga_desktop::logging::startup_error_written(|| {
        tracing::error!(stage, os_error = detail.as_str(), "WebView 初始化失败");
    });
    report_startup_failure(
        step,
        code,
        format_args!("WebView stage={stage} code={detail}"),
        interactive && !logged,
    );
}

#[cfg(windows)]
fn webview_hresult(error: &str) -> Option<u32> {
    // Tauri 封装了底层错误类型。仅接受锁定版本的 WebView2 系统码字段，绝不输出原始错误。
    let fields = error.strip_prefix(concat!(
        "runtime error: failed to create webview: WebView2 error: ",
        "WindowsError(Error { code: HRESULT(0x"
    ))?;
    let (hex, _) = fields.split_once("), message: ")?;
    if hex.len() != 8 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

#[cfg(windows)]
fn window_step<T>(
    stage: StartupStage,
    interactive: bool,
    result: tauri::Result<T>,
    exit: impl FnOnce(i32),
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(err) => {
            let code = webview_hresult(&err.to_string()).map(u32::cast_signed);
            report_webview_failure(stage, code, interactive);
            // setup 返回 Err 会触发框架 panic。请求事件循环退出，沿用 Exit 的资源释放流程。
            exit(1);
            None
        }
    }
}

#[cfg_attr(windows, allow(clippy::unnecessary_wraps))]
fn setup_main_window(
    app: &mut tauri::App,
    profile_dir: &std::path::Path,
    startup: &Arc<StartupCoordinator>,
    remote_pool: &Arc<RemoteNodePool>,
    smoke_exit_after_ready: bool,
    app_handle_slot: &Arc<Mutex<Option<AppHandle>>>,
    window_tx: Option<mpsc::SyncSender<WindowBuildOutcome>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let app_handle = app.handle().clone();
    if let Ok(mut guard) = app_handle_slot.lock() {
        *guard = Some(app_handle.clone());
    }
    remote_pool.set_event_emitter(Arc::new(TauriRemoteEventEmitter {
        app: app_handle.clone(),
    }));
    let builder =
        WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::App("index.html".into()))
            .title("Auriga Workbench")
            .inner_size(1180.0, 760.0)
            .data_directory(profile_dir.to_path_buf())
            .on_navigation(|url| is_allowed_navigation_url(MAIN_ORIGIN, url.as_str()))
            .on_new_window(|_, _| NewWindowResponse::Deny);
    let builder = if smoke_exit_after_ready {
        builder.on_page_load(|_, payload| match payload.event() {
            PageLoadEvent::Started => record_smoke_stage(true, "page_load_started"),
            PageLoadEvent::Finished => record_smoke_stage(true, "page_load_finished"),
        })
    } else {
        builder
    };
    #[cfg(target_os = "windows")]
    let builder = builder.decorations(false).shadow(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);

    if let Some(tx) = window_tx {
        let window = builder.visible(false).build();
        #[cfg(windows)]
        let Some(window) = window_step(
            StartupStage::Build,
            !smoke_exit_after_ready,
            window,
            |code| {
                startup.cancel_attach.store(true, Ordering::Release);
                let _ = tx.send(WindowBuildOutcome::Aborted);
                app.handle().exit(code);
            },
        ) else {
            return Ok(());
        };
        #[cfg(not(windows))]
        let window = match window {
            Ok(w) => w,
            Err(err) => {
                startup.cancel_attach.store(true, Ordering::Release);
                let _ = tx.send(WindowBuildOutcome::Aborted);
                return Err(err.into());
            }
        };
        record_smoke_stage(smoke_exit_after_ready, "window_built");
        // 保持窗口隐藏直到后台附着握手与设备身份初始化完成，再由主线程显示并放行 bootstrap。
        let _ = tx.send(WindowBuildOutcome::Ready(app_handle, Box::new(window)));
        return Ok(());
    }

    let window = std::thread::scope(|scope| {
        scope.spawn(|| remote_pool.initialize_device_identity());
        builder.visible(false).build()
    });
    #[cfg(windows)]
    let Some(window) = window_step(
        StartupStage::Build,
        !smoke_exit_after_ready,
        window,
        |code| app.handle().exit(code),
    ) else {
        return Ok(());
    };
    #[cfg(not(windows))]
    let window = window?;
    record_smoke_stage(smoke_exit_after_ready, "window_built");
    if !smoke_exit_after_ready {
        remote_pool.connect_all_saved();
    }
    #[cfg(windows)]
    if window_step(
        StartupStage::Show,
        !smoke_exit_after_ready,
        window.show(),
        |code| app.handle().exit(code),
    )
    .is_some()
    {
        record_smoke_stage(smoke_exit_after_ready, "window_shown");
    }
    #[cfg(not(windows))]
    {
        window.show()?;
        record_smoke_stage(smoke_exit_after_ready, "window_shown");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_desktop_tauri_app(
    paths: &DesktopPaths,
    startup: &Arc<StartupCoordinator>,
    remote_pool: &Arc<RemoteNodePool>,
    close_ctrl: &Arc<DesktopCloseController>,
    boot_t0: Instant,
    smoke_exit_after_ready: bool,
    app_handle_slot: Arc<Mutex<Option<AppHandle>>>,
    window_tx: Option<mpsc::SyncSender<WindowBuildOutcome>>,
) -> Result<tauri::App, ()> {
    let profile_dir = paths.data_dir.join("webview-profile");
    let startup_for_blob = Arc::clone(startup);
    let pool_for_blob = Arc::clone(remote_pool);
    let pool_for_setup = Arc::clone(remote_pool);
    let startup_for_setup = Arc::clone(startup);

    tauri::Builder::default()
        .manage(DesktopShellState {
            startup: Arc::clone(startup),
            remote_pool: Arc::clone(remote_pool),
            close_ctrl: Arc::clone(close_ctrl),
            boot_t0,
            smoke_exit_after_ready,
            smoke_exit_triggered: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            desktop_bootstrap_state,
            desktop_send_frame,
            desktop_stage_ephemeral_blob,
            desktop_query_close_guard,
            desktop_pick_directory,
            desktop_write_clipboard_text,
            desktop_confirm_close_window,
            desktop_reconnect_host,
            desktop_remote_send_frame,
            desktop_remote_nodes_list,
            desktop_preview_pairing_code,
            desktop_submit_pairing,
            desktop_poll_pairing,
            desktop_connect_remote_node,
            desktop_disconnect_remote_node,
            desktop_remove_remote_node,
            desktop_probe_remote_connections,
            desktop_inspect_tls_cert,
        ])
        .register_asynchronous_uri_scheme_protocol("auriga-blob", move |context, req, responder| {
            let is_main = context.webview_label() == MAIN_WINDOW_LABEL;
            let startup = Arc::clone(&startup_for_blob);
            let remote_pool = Arc::clone(&pool_for_blob);
            tauri::async_runtime::spawn(async move {
                let resp = respond_blob_protocol_async(&startup, &remote_pool, is_main, &req).await;
                responder.respond(resp);
            });
        })
        .setup(move |app| {
            setup_main_window(
                app,
                &profile_dir,
                &startup_for_setup,
                &pool_for_setup,
                smoke_exit_after_ready,
                &app_handle_slot,
                window_tx,
            )
        })
        .build(tauri::generate_context!())
        .map_err(|err| {
            eprintln!("auri-desktop: 构建 Tauri 桌面应用失败：{err}");
        })
}

#[cfg(test)]
mod tests {
    use super::{ParseOutcome, parse_desktop_args};

    #[cfg(windows)]
    #[test]
    fn log_only_resolves_relative_and_rejects_empty() {
        let mut opts = super::DesktopCliOptions {
            log_dir: Some("br05-log".into()),
            ..Default::default()
        };
        let paths = super::resolve_paths(&opts).unwrap();
        assert_eq!(
            paths.log_dir,
            std::env::current_dir().unwrap().join("br05-log")
        );
        opts.log_dir = Some(std::path::PathBuf::new());
        assert!(super::resolve_paths(&opts).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn window_failure_reports_only_known_codes_and_requests_exit_once() {
        let error = concat!(
            "runtime error: failed to create webview: WebView2 error: ",
            "WindowsError(Error { code: HRESULT(0x8000FFFF), message: \"private-marker\" })"
        );
        assert_eq!(super::webview_hresult(error), Some(0x8000_FFFF));
        for bad in ["0000", "8000FFFF1", "8000XXXF", "+0000001"] {
            assert_eq!(
                super::webview_hresult(&error.replace("8000FFFF", bad)),
                None
            );
        }
        assert_eq!(
            super::webview_hresult("private-marker HRESULT(0x8000FFFF)"),
            None
        );
        for stage in [super::StartupStage::Build, super::StartupStage::Show] {
            let mut exits = Vec::new();
            assert_eq!(
                super::window_step(stage, false, Ok(7), |code| exits.push(code)),
                Some(7)
            );
            assert_eq!(
                super::window_step::<()>(
                    stage,
                    false,
                    Err(tauri::Error::WebviewNotFound),
                    |code| exits.push(code)
                ),
                None
            );
            assert_eq!(exits, [1]);
        }
    }

    #[test]
    fn parses_linux_keyfile_fallback_and_rejects_removed_mode_flag() {
        match parse_desktop_args([
            "--data-dir",
            "/tmp/data",
            "--allow-linux-keyfile-fallback",
            "--smoke-exit-after-ready",
        ]) {
            ParseOutcome::Run(opts) => {
                assert!(opts.allow_linux_keyfile_fallback);
                assert!(opts.smoke_exit_after_ready);
            }
            _ => panic!("expected ParseOutcome::Run"),
        }
        assert!(matches!(
            parse_desktop_args(["--mode", "remote-only"]),
            ParseOutcome::Error(_)
        ));
        assert!(matches!(
            parse_desktop_args(["--mode", "local-host"]),
            ParseOutcome::Error(_)
        ));
        assert!(matches!(
            parse_desktop_args(["--mode"]),
            ParseOutcome::Error(_)
        ));
    }
}
