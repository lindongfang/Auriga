//! `auri-desktop` —— Auriga Tauri v2 桌面工作台宿主外壳二进制。
//!
//! 支持首次启动模式引导（`pending_mode_choice` / `remote_only` / `local_host`）、
//! 纯远程零本机痕迹运行、按需开启并附着本机 `auri daemon`、多节点 Direct TLS 1.3 SPKI 固定远程池，
//! 以及严格强制执行的封闭 CSP、最小 `capabilities`、主窗口 `Origin` 校验 `auriga-blob` 代理与外部导航拦截。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use auriga_contract::{ClientFrame, ServerFrame};
use auriga_control_plane::ports::blob::StagedBlobInfo;
use auriga_host::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, CLOSE_GUARD_EVENT, CloseGuardSummary,
    CloseRequestDecision, DesktopBootstrapState, DesktopClientSlot, DesktopCloseController,
    DesktopEventEmitter, DisconnectCallback, HOST_DISCONNECTED_EVENT, MAIN_WINDOW_LABEL,
    OptionalLocalClientSlot, STAGE_BLOB_ID_HEADER, STAGE_BLOB_MEDIA_TYPE_HEADER,
    STAGE_BLOB_TTL_HEADER, forward_server_frame_to_main, parse_and_validate_stage_blob_request,
};
use auriga_host::desktop::blob_protocol::{MAIN_ORIGIN, handle_multinode_blob_request};
use auriga_host::desktop::client_config::{
    CliStartupModeOverride, DesktopStartupMode, PersistedStartupMode, RemoteNodeSnapshot,
    load_desktop_client_config, prepare_desktop_client_dirs, resolve_initial_startup_mode,
};
use auriga_host::desktop::remote_pool::{
    DesktopDeviceKeyPolicy, PairingCodePreview, PairingPollView, PairingSubmitView,
    RemoteEventEmitter, RemoteNodePool, RemotePoolOptions, persist_startup_mode,
};
use auriga_host::desktop::security::is_allowed_navigation_url;
use auriga_host::logging::{RotatingLogConfig, init_host_logging, redact_sensitive_text};
use auriga_platform::HostPaths;
use auriga_platform::keyvault::format_fingerprint_grouped;
use auriga_remote_gateway::inspect_and_build_custom_tls_config;
use serde::Serialize;
use tauri::http::{Request, Response, StatusCode};
use tauri::webview::NewWindowResponse;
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
    mode: Option<CliStartupModeOverride>,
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
            "--mode" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return ParseOutcome::Error(
                        "--mode 缺少模式参数（local-host | remote-only）".to_owned(),
                    );
                };
                match CliStartupModeOverride::parse(val) {
                    Ok(parsed) => opts.mode = Some(parsed),
                    Err(msg) => return ParseOutcome::Error(msg),
                }
            }
            other => return ParseOutcome::Error(format!("未知桌面参数：{other}")),
        }
        i += 1;
    }
    ParseOutcome::Run(opts)
}

fn resolve_paths(opts: &DesktopCliOptions) -> Result<HostPaths, String> {
    match (&opts.data_dir, &opts.log_dir) {
        (Some(d), Some(l)) => HostPaths::from_data_dir(d, l),
        (Some(d), None) => HostPaths::from_data_dir(d, d.join("logs")),
        (None, Some(l)) => {
            let mut base = HostPaths::resolve_default()
                .map_err(|err| format!("解析默认数据目录失败：{err}"))?;
            base.log_dir.clone_from(l);
            return Ok(base);
        }
        (None, None) => HostPaths::resolve_default(),
    }
    .map_err(|err| format!("解析桌面宿主目录失败：{err}"))
}

struct DesktopShellState {
    data_dir: PathBuf,
    startup_mode: RwLock<DesktopStartupMode>,
    local_slot: Arc<OptionalLocalClientSlot>,
    remote_pool: Arc<RemoteNodePool>,
    close_ctrl: Arc<DesktopCloseController>,
    boot_t0: Instant,
    attach_handshake_ms: f64,
    smoke_exit_after_ready: bool,
    smoke_exit_triggered: AtomicBool,
}

impl DesktopShellState {
    fn current_mode(&self) -> DesktopStartupMode {
        *self
            .startup_mode
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set_mode(&self, next: DesktopStartupMode) {
        *self
            .startup_mode
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = next;
    }

    fn build_bootstrap_state(&self) -> DesktopBootstrapState {
        let mode = self.current_mode();
        let mut state = self.local_slot.bootstrap_state(mode);
        let init_if_missing = mode != DesktopStartupMode::PendingModeChoice;
        let (identity, key_err) = self.remote_pool.desktop_identity_snapshot(init_if_missing);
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
    frame: &'a ServerFrame,
}

struct TauriRemoteEventEmitter {
    app: AppHandle,
}

impl RemoteEventEmitter for TauriRemoteEventEmitter {
    fn emit_remote_frame(&self, node_id: &str, frame: &ServerFrame) {
        let payload = RemoteServerFramePayload { node_id, frame };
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

fn attach_local_frame_callback(app: &AppHandle, state: &DesktopShellState) {
    let emitter = TauriMainEmitter { app: app.clone() };
    state
        .local_slot
        .attach_frame_callback_once(Arc::new(move |frame| {
            let _ = forward_server_frame_to_main(&emitter, &frame);
        }));
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_bootstrap_state(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<DesktopBootstrapState, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许访问 desktop_bootstrap_state".to_owned());
    }
    attach_local_frame_callback(&app, &state);
    let snapshot = state.build_bootstrap_state();
    if state.smoke_exit_after_ready && !state.smoke_exit_triggered.swap(true, Ordering::AcqRel) {
        let first_ready_ms = state.boot_t0.elapsed().as_secs_f64() * 1000.0;
        let metrics = serde_json::json!({
            "attachHandshakeMs": state.attach_handshake_ms,
            "firstReadyMs": first_ready_ms,
            "mode": snapshot.mode,
        });
        println!("{metrics}");
        let _ = std::io::stdout().flush();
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
    let Some(client) = state.local_slot.current_client() else {
        return Err("当前处于纯远程或未选择模式，本机宿主尚未开启".to_owned());
    };
    client.send_frame(frame)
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

    let local_node_id = state.local_slot.current_local_node_id();
    if let Some(ref target_node) = target_node_id
        && local_node_id.as_deref() != Some(target_node.as_str())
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

    let Some(local_client) = state.local_slot.current_client() else {
        return Err("纯远程模式下上传临时附件必须指定目标远程节点 x-auriga-node-id".to_owned());
    };
    local_client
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
    let Some(client) = state.local_slot.current_client() else {
        return Ok(CloseGuardSummary {
            active_runs: 0,
            pending_approvals: 0,
            should_warn: false,
        });
    };
    client.query_close_guard(Duration::from_secs(3))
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
    attach_local_frame_callback(&app, &state);
    let (_boot, local_node_id) = state.local_slot.reconnect()?;
    state.set_mode(DesktopStartupMode::LocalHost);
    state.remote_pool.disconnect_self_loopback(&local_node_id);
    Ok(state.build_bootstrap_state())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_select_startup_mode(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    mode: String,
) -> Result<DesktopBootstrapState, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许选择启动模式".to_owned());
    }
    attach_local_frame_callback(&app, &state);
    match mode.trim() {
        "remote_only" => {
            persist_startup_mode(&state.data_dir, PersistedStartupMode::RemoteOnly)?;
            state.set_mode(DesktopStartupMode::RemoteOnly);
            let _ = state.remote_pool.ensure_device_key();
            state.remote_pool.connect_all_saved();
            Ok(state.build_bootstrap_state())
        }
        "local_host" => activate_local_host_mode(&state),
        other => Err(format!(
            "未知启动模式 `{other}`（仅支持 remote_only 或 local_host）"
        )),
    }
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_enable_local_host(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
) -> Result<DesktopBootstrapState, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许启用本机宿主".to_owned());
    }
    attach_local_frame_callback(&app, &state);
    activate_local_host_mode(&state)
}

fn activate_local_host_mode(state: &DesktopShellState) -> Result<DesktopBootstrapState, String> {
    persist_startup_mode(&state.data_dir, PersistedStartupMode::LocalHost)?;
    let (_boot, local_node_id) = state.local_slot.activate_local_host()?;
    state.set_mode(DesktopStartupMode::LocalHost);
    let _ = state.remote_pool.ensure_device_key();
    state.remote_pool.disconnect_self_loopback(&local_node_id);
    Ok(state.build_bootstrap_state())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_remote_send_frame(
    window: WebviewWindow,
    state: State<'_, DesktopShellState>,
    node_id: String,
    frame: ClientFrame,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许向远程节点发送控制帧".to_owned());
    }
    state.remote_pool.send_frame(&node_id, frame)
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
    let provisioned = inspect_and_build_custom_tls_config(&canon_cert, &canon_key)
        .map_err(|err| redact_sensitive_text(&err))?;
    let spki_grouped_fingerprint = format_fingerprint_grouped(&provisioned.spki_fingerprint_hex);
    Ok(InspectedTlsCertSummary {
        mode: "custom_certificate",
        spki_fingerprint_hex: provisioned.spki_fingerprint_hex,
        spki_grouped_fingerprint,
    })
}

async fn respond_blob_protocol_async(
    local_slot: &OptionalLocalClientSlot,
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

    match handle_multinode_blob_request(
        local_slot,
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
    let opts = match parse_desktop_args(env::args().skip(1)) {
        ParseOutcome::Run(o) => o,
        ParseOutcome::Help => {
            println!(
                "auri-desktop [--data-dir <PATH>] [--log-dir <PATH>] [--mode local-host|remote-only] [--smoke-exit-after-ready]"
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

fn run_desktop_shell(opts: &DesktopCliOptions, boot_t0: Instant) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("auri-desktop: {msg}");
            return ExitCode::from(1);
        }
    };

    // 纯远程或待选模式严禁提前创建 blobs/ 或触碰本机数据库/锁文件，仅准备最小客户端目录。
    if let Err(err) = prepare_desktop_client_dirs(&paths) {
        eprintln!("auri-desktop: {err}");
        return ExitCode::from(1);
    }

    let _log_writer = init_host_logging(RotatingLogConfig::for_dir(&paths.log_dir), false, None);

    let client_cfg = match load_desktop_client_config(&paths.data_dir) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("auri-desktop: 加载桌面客户端配置失败：{err}");
            return ExitCode::from(1);
        }
    };
    let initial_mode = resolve_initial_startup_mode(
        opts.mode,
        &client_cfg,
        paths.control_db.exists(),
        opts.smoke_exit_after_ready,
    );

    let app_handle_slot: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));
    let on_disconnect = make_disconnect_callback(&app_handle_slot);
    let allow_linux_fallback = auriga_host::keyvault_adapter::resolve_allow_linux_keyfile_fallback(
        &paths.data_dir,
        opts.allow_linux_keyfile_fallback,
    );
    let mut attach_cfg = AttachedClientConfig::for_paths(paths.clone());
    attach_cfg.allow_linux_keyfile_fallback = allow_linux_fallback;

    let (local_slot, attach_handshake_ms) =
        match build_initial_local_slot(&paths, &attach_cfg, initial_mode, on_disconnect, boot_t0) {
            Ok(res) => res,
            Err(err) => {
                eprintln!("auri-desktop: {err}");
                return ExitCode::from(1);
            }
        };

    let key_policy = DesktopDeviceKeyPolicy::for_data_dir(&paths.data_dir, allow_linux_fallback);
    let remote_pool = RemoteNodePool::new(
        &paths.data_dir,
        key_policy,
        Arc::clone(&local_slot),
        Arc::new(auriga_host::desktop::remote_pool::NoopRemoteEventEmitter),
        initial_mode,
        &client_cfg,
        &RemotePoolOptions::default(),
    );

    if initial_mode != DesktopStartupMode::PendingModeChoice && !opts.smoke_exit_after_ready {
        remote_pool.connect_all_saved();
    }

    let close_ctrl = Arc::new(DesktopCloseController::default());
    let Ok(app) = build_desktop_tauri_app(
        &paths,
        initial_mode,
        &local_slot,
        &remote_pool,
        &close_ctrl,
        boot_t0,
        attach_handshake_ms,
        opts.smoke_exit_after_ready,
        app_handle_slot,
    ) else {
        remote_pool.shutdown();
        local_slot.close_current();
        return ExitCode::from(1);
    };

    let code = run_desktop_event_loop(app, &local_slot, &remote_pool, &close_ctrl);
    if code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(u8::try_from(code).unwrap_or(1))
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

fn build_initial_local_slot(
    paths: &HostPaths,
    attach_cfg: &AttachedClientConfig,
    initial_mode: DesktopStartupMode,
    on_disconnect: DisconnectCallback,
    boot_t0: Instant,
) -> Result<(Arc<OptionalLocalClientSlot>, f64), String> {
    if initial_mode != DesktopStartupMode::LocalHost {
        return Ok((
            Arc::new(OptionalLocalClientSlot::empty(
                attach_cfg.clone(),
                Some(on_disconnect),
            )),
            0.0,
        ));
    }

    paths
        .prepare_storage_dirs()
        .map_err(|err| format!("初始化本机存储目录失败：{err}"))?;
    let initial_client =
        AttachedOwnerClient::connect_or_spawn(attach_cfg, Some(Arc::clone(&on_disconnect)))
            .map_err(|err| format!("附着本机宿主失败：{err}"))?;
    let elapsed_ms = boot_t0.elapsed().as_secs_f64() * 1000.0;
    let slot = Arc::new(DesktopClientSlot::new(
        attach_cfg.clone(),
        Arc::new(initial_client),
        Some(Arc::clone(&on_disconnect)),
    ));
    Ok((
        Arc::new(OptionalLocalClientSlot::with_slot(
            attach_cfg.clone(),
            slot,
            Some(on_disconnect),
        )),
        elapsed_ms,
    ))
}

fn run_desktop_event_loop(
    app: tauri::App,
    local_slot: &Arc<OptionalLocalClientSlot>,
    remote_pool: &Arc<RemoteNodePool>,
    close_ctrl: &Arc<DesktopCloseController>,
) -> i32 {
    let local_slot_for_run = Arc::clone(local_slot);
    let remote_pool_for_run = Arc::clone(remote_pool);
    let close_ctrl_for_run = Arc::clone(close_ctrl);
    app.run_return(move |app_handle, event| {
        if let RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
            && label == MAIN_WINDOW_LABEL
            && let Some(current_client) = local_slot_for_run.current_client()
            && let CloseRequestDecision::PreventAndWarn(guard) = close_ctrl_for_run
                .evaluate_close_request(&current_client, Duration::from_millis(300))
        {
            api.prevent_close();
            let _ = app_handle.emit_to(MAIN_WINDOW_LABEL, CLOSE_GUARD_EVENT, guard);
        }
        if let RunEvent::Exit = event {
            local_slot_for_run.close_current();
            remote_pool_for_run.shutdown();
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn build_desktop_tauri_app(
    paths: &HostPaths,
    initial_mode: DesktopStartupMode,
    local_slot: &Arc<OptionalLocalClientSlot>,
    remote_pool: &Arc<RemoteNodePool>,
    close_ctrl: &Arc<DesktopCloseController>,
    boot_t0: Instant,
    attach_handshake_ms: f64,
    smoke_exit_after_ready: bool,
    app_handle_slot: Arc<Mutex<Option<AppHandle>>>,
) -> Result<tauri::App, ()> {
    let profile_dir = paths.data_dir.join("webview-profile");
    let local_for_blob = Arc::clone(local_slot);
    let pool_for_blob = Arc::clone(remote_pool);
    let pool_for_setup = Arc::clone(remote_pool);

    tauri::Builder::default()
        .manage(DesktopShellState {
            data_dir: paths.data_dir.clone(),
            startup_mode: RwLock::new(initial_mode),
            local_slot: Arc::clone(local_slot),
            remote_pool: Arc::clone(remote_pool),
            close_ctrl: Arc::clone(close_ctrl),
            boot_t0,
            attach_handshake_ms,
            smoke_exit_after_ready,
            smoke_exit_triggered: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            desktop_bootstrap_state,
            desktop_send_frame,
            desktop_stage_ephemeral_blob,
            desktop_query_close_guard,
            desktop_pick_directory,
            desktop_confirm_close_window,
            desktop_reconnect_host,
            desktop_select_startup_mode,
            desktop_enable_local_host,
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
            let local_slot = Arc::clone(&local_for_blob);
            let remote_pool = Arc::clone(&pool_for_blob);
            tauri::async_runtime::spawn(async move {
                let resp =
                    respond_blob_protocol_async(&local_slot, &remote_pool, is_main, &req).await;
                responder.respond(resp);
            });
        })
        .setup(move |app| {
            let app_handle = app.handle().clone();
            if let Ok(mut guard) = app_handle_slot.lock() {
                *guard = Some(app_handle.clone());
            }
            pool_for_setup.set_event_emitter(Arc::new(TauriRemoteEventEmitter { app: app_handle }));
            WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::App("index.html".into()))
                .title("Auriga Workbench")
                .inner_size(1180.0, 760.0)
                .data_directory(profile_dir.clone())
                .on_navigation(|url| is_allowed_navigation_url(MAIN_ORIGIN, url.as_str()))
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|err| {
            eprintln!("auri-desktop: 构建 Tauri 桌面应用失败：{err}");
        })
}

#[cfg(test)]
mod tests {
    use super::{CliStartupModeOverride, ParseOutcome, parse_desktop_args};

    #[test]
    fn parses_linux_keyfile_fallback_and_mode_flags() {
        match parse_desktop_args([
            "--data-dir",
            "/tmp/data",
            "--mode",
            "remote-only",
            "--allow-linux-keyfile-fallback",
            "--smoke-exit-after-ready",
        ]) {
            ParseOutcome::Run(opts) => {
                assert!(opts.allow_linux_keyfile_fallback);
                assert!(opts.smoke_exit_after_ready);
                assert_eq!(opts.mode, Some(CliStartupModeOverride::RemoteOnly));
            }
            _ => panic!("expected ParseOutcome::Run"),
        }
        assert!(matches!(
            parse_desktop_args(["--mode", "invalid-mode"]),
            ParseOutcome::Error(_)
        ));
    }
}
