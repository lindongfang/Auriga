//! `auri-desktop` —— Auriga Tauri v2 桌面工作台宿主外壳二进制。
//!
//! 默认经 `AttachedOwnerPipe` 探测或拉起同目录 `auri daemon` 并完成 `LocalOwner` 附着握手；
//! 严格强制执行封闭 CSP、最小 `capabilities`、主窗口 `Origin` 校验 `auriga-blob` 协议与外部导航拦截。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auriga_contract::{ClientFrame, ServerFrame};
use auriga_control_plane::ports::blob::StagedBlobInfo;
use auriga_host::desktop::attached_pipe::{
    AttachedClientConfig, AttachedOwnerClient, CLOSE_GUARD_EVENT, CloseGuardSummary,
    CloseRequestDecision, DesktopBootstrapState, DesktopClientSlot, DesktopCloseController,
    DesktopEventEmitter, DisconnectCallback, HOST_DISCONNECTED_EVENT, MAIN_WINDOW_LABEL,
    STAGE_BLOB_ID_HEADER, STAGE_BLOB_MEDIA_TYPE_HEADER, STAGE_BLOB_TTL_HEADER,
    forward_server_frame_to_main, parse_and_validate_stage_blob_request,
};
use auriga_host::desktop::blob_protocol::{MAIN_ORIGIN, handle_blob_request};
use auriga_host::desktop::security::is_allowed_navigation_url;
use auriga_host::logging::{RotatingLogConfig, init_host_logging};
use auriga_platform::HostPaths;
use serde::Serialize;
use tauri::http::{Request, Response, StatusCode};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Emitter, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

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
    client_slot: Arc<DesktopClientSlot>,
    close_ctrl: Arc<DesktopCloseController>,
    boot_t0: Instant,
    attach_handshake_ms: f64,
    smoke_exit_after_ready: bool,
    smoke_exit_triggered: AtomicBool,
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
    let emitter = TauriMainEmitter { app: app.clone() };
    state
        .client_slot
        .attach_frame_callback_once(Arc::new(move |frame| {
            let _ = forward_server_frame_to_main(&emitter, &frame);
        }));
    let snapshot = state.client_slot.current().bootstrap_state();
    if state.smoke_exit_after_ready && !state.smoke_exit_triggered.swap(true, Ordering::AcqRel) {
        let first_ready_ms = state.boot_t0.elapsed().as_secs_f64() * 1000.0;
        let metrics = serde_json::json!({
            "attachHandshakeMs": state.attach_handshake_ms,
            "firstReadyMs": first_ready_ms,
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
    state.client_slot.current().send_frame(frame)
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
#[allow(clippy::needless_pass_by_value)]
fn desktop_stage_ephemeral_blob(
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
    let parsed =
        parse_and_validate_stage_blob_request(blob_id_hdr, media_type_hdr, ttl_hdr, bytes.len())?;
    state
        .client_slot
        .current()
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
        .client_slot
        .current()
        .query_close_guard(Duration::from_secs(3))
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn desktop_pick_directory(window: WebviewWindow) -> Result<Option<String>, String> {
    if window.label() != MAIN_WINDOW_LABEL {
        return Err("仅主窗口允许调用目录选择接口".to_owned());
    }
    // 保持最小零宽泛对话框/文件系统插件依赖。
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
    let emitter = TauriMainEmitter { app };
    state
        .client_slot
        .attach_frame_callback_once(Arc::new(move |frame| {
            let _ = forward_server_frame_to_main(&emitter, &frame);
        }));
    state.client_slot.reconnect()
}

fn respond_blob_protocol(
    blobs_dir: &std::path::Path,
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

    match handle_blob_request(
        blobs_dir,
        is_main,
        MAIN_ORIGIN,
        method,
        &origins,
        req.uri().path(),
        range,
    ) {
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
                "auri-desktop [--data-dir <PATH>] [--log-dir <PATH>] [--smoke-exit-after-ready]"
            );
            return ExitCode::SUCCESS;
        }
        ParseOutcome::Error(msg) => {
            eprintln!("auri-desktop: {msg}");
            return ExitCode::from(2);
        }
    };

    let paths = match resolve_paths(&opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("auri-desktop: {msg}");
            return ExitCode::from(1);
        }
    };
    if let Err(err) = paths.prepare_storage_dirs() {
        eprintln!("auri-desktop: 初始化本地目录失败：{err}");
        return ExitCode::from(1);
    }

    let _log_writer = init_host_logging(RotatingLogConfig::for_dir(&paths.log_dir), false, None);

    let app_handle_slot: Arc<Mutex<Option<AppHandle>>> = Arc::new(Mutex::new(None));
    let handle_slot_for_cb = Arc::clone(&app_handle_slot);
    let on_disconnect: DisconnectCallback = Arc::new(move |reason| {
        if let Ok(guard) = handle_slot_for_cb.lock()
            && let Some(app_handle) = guard.as_ref()
        {
            let _ = app_handle.emit_to(
                MAIN_WINDOW_LABEL,
                HOST_DISCONNECTED_EVENT,
                serde_json::json!({ "reason": reason }),
            );
        }
    });

    let mut attach_cfg = AttachedClientConfig::for_paths(paths.clone());
    attach_cfg.allow_linux_keyfile_fallback =
        auriga_host::keyvault_adapter::resolve_allow_linux_keyfile_fallback(
            &paths.data_dir,
            opts.allow_linux_keyfile_fallback,
        );
    let initial_client = match AttachedOwnerClient::connect_or_spawn(
        &attach_cfg,
        Some(Arc::clone(&on_disconnect)),
    ) {
        Ok(c) => Arc::new(c),
        Err(err) => {
            eprintln!("auri-desktop: 附着本机宿主失败：{err}");
            return ExitCode::from(1);
        }
    };
    let attach_handshake_ms = boot_t0.elapsed().as_secs_f64() * 1000.0;
    let client_slot = Arc::new(DesktopClientSlot::new(
        attach_cfg,
        initial_client,
        Some(on_disconnect),
    ));
    let close_ctrl = Arc::new(DesktopCloseController::default());

    let Ok(app) = build_desktop_tauri_app(
        &paths,
        &client_slot,
        &close_ctrl,
        boot_t0,
        attach_handshake_ms,
        opts.smoke_exit_after_ready,
        app_handle_slot,
    ) else {
        return ExitCode::from(1);
    };

    let client_slot_for_run = Arc::clone(&client_slot);
    let close_ctrl_for_run = Arc::clone(&close_ctrl);
    let code = app.run_return(move |app_handle, event| {
        if let RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
            && label == MAIN_WINDOW_LABEL
        {
            let current_client = client_slot_for_run.current();
            if let CloseRequestDecision::PreventAndWarn(guard) = close_ctrl_for_run
                .evaluate_close_request(&current_client, Duration::from_millis(300))
            {
                api.prevent_close();
                let _ = app_handle.emit_to(MAIN_WINDOW_LABEL, CLOSE_GUARD_EVENT, guard);
            }
        }
        if let RunEvent::Exit = event {
            client_slot_for_run.close_current();
        }
    });

    if code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
}

fn build_desktop_tauri_app(
    paths: &HostPaths,
    client_slot: &Arc<DesktopClientSlot>,
    close_ctrl: &Arc<DesktopCloseController>,
    boot_t0: Instant,
    attach_handshake_ms: f64,
    smoke_exit_after_ready: bool,
    app_handle_slot: Arc<Mutex<Option<AppHandle>>>,
) -> Result<tauri::App, ()> {
    let blobs_dir = paths.blobs_dir.clone();
    let profile_dir = paths.data_dir.join("webview-profile");
    tauri::Builder::default()
        .manage(DesktopShellState {
            client_slot: Arc::clone(client_slot),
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
        ])
        .register_asynchronous_uri_scheme_protocol("auriga-blob", move |context, req, responder| {
            let is_main = context.webview_label() == MAIN_WINDOW_LABEL;
            let blobs_dir = blobs_dir.clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(respond_blob_protocol(&blobs_dir, is_main, &req));
            });
        })
        .setup(move |app| {
            if let Ok(mut guard) = app_handle_slot.lock() {
                *guard = Some(app.handle().clone());
            }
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
    use super::{ParseOutcome, parse_desktop_args};

    #[test]
    fn parses_linux_keyfile_fallback_flag() {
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
    }
}
