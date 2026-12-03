use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use auriga_platform::s1_topology::{ProcessTreeRss, sample_process_tree_rss};
use auriga_s1_topology_probe::{ProbeResult, blob_protocol, ms, peer};
use serde_json::{Value, json};
use tauri::http::{Request, Response, StatusCode};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const WINDOW_LABEL: &str = "main";
const MAIN_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};
const RELEASE_WAIT: Duration = Duration::from_secs(2);
const GUI_TIMEOUT: Duration = Duration::from_secs(8);

struct ProbeState {
    cold: bool,
    started: Instant,
    events: SyncSender<PageEvent>,
}

enum PageEvent {
    Ready(Value),
    Loaded(Value),
}

#[derive(Default)]
struct Observations {
    requests: Vec<Value>,
    blocked_urls: Vec<String>,
}

#[tauri::command]
fn page_ready(
    window: WebviewWindow,
    state: State<'_, ProbeState>,
    origin: String,
) -> Result<bool, String> {
    if window.label() != WINDOW_LABEL {
        return Err("unexpected window".into());
    }
    state
        .events
        .try_send(PageEvent::Ready(json!({
            "process_entry_to_interactive_ms": ms(state.started.elapsed()),
            "page_origin": origin,
        })))
        .map_err(|err| err.to_string())?;
    Ok(state.cold)
}

#[tauri::command]
fn page_loaded(
    window: WebviewWindow,
    state: State<'_, ProbeState>,
    payload: Value,
) -> Result<(), String> {
    if window.label() != WINDOW_LABEL {
        return Err("unexpected window".into());
    }
    state
        .events
        .try_send(PageEvent::Loaded(payload))
        .map_err(|err| err.to_string())
}

fn main() -> ProbeResult<()> {
    peer::run(webview_probe)
}

fn webview_probe(started: Instant, data: &Path, cold: bool) -> ProbeResult<Option<Value>> {
    let observations = Arc::new(Mutex::new(Observations::default()));
    let (events, receiver) = mpsc::sync_channel(4);
    let (result, finished) = mpsc::sync_channel(1);
    let data = data.to_path_buf();
    let setup_observations = Arc::clone(&observations);
    let profile_dir = data.join("webview-profile");
    eprintln!("S1 WebView: creating application");
    let app = tauri::Builder::default()
        .manage(ProbeState {
            cold,
            started,
            events,
        })
        .invoke_handler(tauri::generate_handler![page_ready, page_loaded])
        .register_asynchronous_uri_scheme_protocol("auriga-blob", move |context, req, responder| {
            let is_main = context.webview_label() == WINDOW_LABEL;
            let data = data.clone();
            let observations = Arc::clone(&observations);
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(respond(&data, is_main, &req, &observations));
            });
        })
        .setup(move |app| {
            eprintln!("S1 WebView: creating main window");
            build_window(app.handle(), &profile_dir, Arc::clone(&setup_observations))?;
            eprintln!("S1 WebView: main window created");
            let handle = app.handle().clone();
            thread::Builder::new()
                .name("s1-window-coordinator".into())
                .spawn(move || {
                    let outcome =
                        exercise_window(&handle, receiver, cold, profile_dir, &setup_observations);
                    if let Err(error) = &outcome {
                        eprintln!("S1 WebView: {error}");
                    }
                    let code = i32::from(outcome.is_err());
                    let _ = result.send(outcome.map_err(|err| err.to_string()));
                    eprintln!("S1 WebView: requesting exit ({code})");
                    handle.exit(code);
                })?;
            Ok(())
        })
        .build(tauri::generate_context!())?;
    let exit_code = app.run_return(|_, event| {
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    eprintln!("S1 WebView: event loop returned ({exit_code})");
    let report = finished
        .try_recv()
        .map_err(|_| format!("Tauri exited ({exit_code}) before collecting window evidence"))??;
    Ok(Some(report))
}

fn build_window(
    app: &AppHandle,
    profile_dir: &Path,
    observations: Arc<Mutex<Observations>>,
) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("index.html".into()))
        .title("Auriga S1 Probe")
        .inner_size(640.0, 480.0)
        .data_directory(profile_dir.to_owned())
        .on_navigation(move |url| {
            let expected = tauri::Url::parse(MAIN_ORIGIN).ok();
            let local = expected.is_some_and(|expected| {
                url.scheme() == expected.scheme()
                    && url.host_str() == expected.host_str()
                    && url.port() == expected.port()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(url.path(), "" | "/" | "/index.html")
            });
            if !local && let Ok(mut record) = observations.lock() {
                record.blocked_urls.push(url.to_string());
            }
            local
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()
}

fn respond(
    data: &Path,
    is_main: bool,
    request: &Request<Vec<u8>>,
    observations: &Mutex<Observations>,
) -> Response<Vec<u8>> {
    let mut origins = request.headers().get_all("Origin").iter();
    let origin = origins.next().and_then(|value| value.to_str().ok());
    let checked_origin = if origins.next().is_none() {
        origin
    } else {
        None
    };
    let range = request
        .headers()
        .get("Range")
        .and_then(|header| header.to_str().ok());
    let blob = blob_protocol::get(
        data,
        is_main,
        MAIN_ORIGIN,
        checked_origin,
        request.uri().path(),
        range,
    );
    let response = blob.map_or_else(
        |_| error_response(StatusCode::INTERNAL_SERVER_ERROR),
        |blob| {
            let mut builder = Response::builder().status(blob.status);
            for (header, value) in blob.headers {
                builder = builder.header(header, value);
            }
            let body = if request.method() == tauri::http::Method::GET {
                blob.body
            } else {
                return error_response(StatusCode::METHOD_NOT_ALLOWED);
            };
            builder
                .body(body)
                .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR))
        },
    );
    if let Ok(mut record) = observations.lock() {
        record.requests.push(json!({
            "uri": request.uri().to_string(),
            "origin": origin,
            "range": range,
            "main_window": is_main,
            "status": response.status().as_u16(),
            "content_type": response.headers().get("Content-Type").and_then(|v| v.to_str().ok()),
            "content_range": response.headers().get("Content-Range").and_then(|v| v.to_str().ok()),
            "cache_control": response.headers().get("Cache-Control").and_then(|v| v.to_str().ok()),
            "content_type_options": response.headers().get("X-Content-Type-Options").and_then(|v| v.to_str().ok()),
            "cross_origin_resource_policy": response.headers().get("Cross-Origin-Resource-Policy").and_then(|v| v.to_str().ok()),
            "bytes": response.body().len(),
        }));
    }
    response
}

fn error_response(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}

fn exercise_window(
    app: &AppHandle,
    receiver: Receiver<PageEvent>,
    cold: bool,
    profile_dir: PathBuf,
    observations: &Arc<Mutex<Observations>>,
) -> ProbeResult<Value> {
    let first_event = receiver
        .recv_timeout(GUI_TIMEOUT)
        .map_err(|error| format!("waiting for page interaction: {error}"))?;
    let PageEvent::Ready(ready) = first_event else {
        return Err("WebView reported results before it became interactive".into());
    };
    eprintln!("S1 WebView: page interactive");
    if cold {
        return Ok(json!({ "status": "interactive", "ready": ready,
            "within_1500ms": ready["process_entry_to_interactive_ms"].as_f64().is_some_and(|elapsed| elapsed <= 1500.0) }));
    }
    let PageEvent::Loaded(first) = receiver.recv_timeout(GUI_TIMEOUT)? else {
        return Err("expected WebView payload before destroy".into());
    };
    eprintln!("S1 WebView: initial page reported workload");
    let pid = std::process::id();
    let before = sample_process_tree_rss(pid)?;
    let window = app
        .get_webview_window(WINDOW_LABEL)
        .ok_or("main window is missing")?;
    window.destroy()?;
    eprintln!("S1 WebView: destroy requested");
    drop(window);
    thread::sleep(RELEASE_WAIT);
    if app.get_webview_window(WINDOW_LABEL).is_some() {
        return Err("destroy did not remove the main window".into());
    }
    let closed = sample_process_tree_rss(pid)?;
    build_window(app, &profile_dir, Arc::clone(observations))?;
    eprintln!("S1 WebView: main window rebuilt");
    let PageEvent::Ready(rebuilt_ready) = receiver.recv_timeout(GUI_TIMEOUT)? else {
        return Err("expected interactive signal after rebuilding".into());
    };
    let PageEvent::Loaded(rebuilt) = receiver.recv_timeout(GUI_TIMEOUT)? else {
        return Err("expected WebView payload after rebuilding".into());
    };
    let reopened = sample_process_tree_rss(pid)?;
    let record = observations
        .lock()
        .map_err(|_| "WebView observations unavailable")?;
    Ok(json!({
        "status": "completed",
        "ready": ready,
        "initial_page": first,
        "rebuilt_ready": rebuilt_ready,
        "rebuilt_page": rebuilt,
        "blob_requests": record.requests,
        "blocked_navigations": record.blocked_urls,
        "rss": {
            "settle_ms": RELEASE_WAIT.as_millis(),
            "before_destroy": rss(&before),
            "after_destroy": rss(&closed),
            "after_rebuild": rss(&reopened),
            "destroy_delta_bytes": i128::from(closed.tree_rss_bytes) - i128::from(before.tree_rss_bytes),
            "rebuild_delta_bytes": i128::from(reopened.tree_rss_bytes) - i128::from(closed.tree_rss_bytes),
            "method": "sum_of_process_working_sets, excludes helpers outside descendant tree",
        }
    }))
}

fn rss(sample: &ProcessTreeRss) -> Value {
    json!({ "shell_bytes": sample.root_rss_bytes,
        "tree_bytes": sample.tree_rss_bytes,
        "sampled_pids": sample.sampled_pids,
        "unavailable_pids": sample.unavailable_pids })
}
