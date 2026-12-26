//! 桌面退出后仍持有整轮的进程组。收尾只依赖本轮目录和内核身份，不读业务状态。
use super::*;
use auriga_platform::fs::controlled::DirectoryIdentity;
use auriga_platform::process::{ReapState, SpawnedManagedProcess};
use tokio::runtime::Handle;

#[cfg(unix)]
#[path = "startup_guard_unix.rs"]
mod unix;

const SMOKE_TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT_LIMIT: usize = 64 * 1024;
const STDERR_DIAG_CAPTURE_LIMIT: usize = 4 * 1024;
const STDERR_DIAG_SUMMARY_LIMIT: usize = 320;
const DESKTOP_LOG_SCAN_LIMIT: usize = 64 * 1024;

/// 仅接受桌面启动日志中登记的固定静态阶段名，绝不将任意自由文本带入错误摘要。
const KNOWN_DESKTOP_STARTUP_STAGES: &[&str] = &[
    "dirs_ready",
    "attach_connected",
    "attach_spawned",
    "context_ready",
    "window_built",
    "window_shown",
    "event_loop_entered",
    "attach_worker_connected",
    "attach_worker_failed",
    "page_load_started",
    "page_load_finished",
    "bootstrap_invoked",
    "bootstrap_wait_ready_ok",
    "bootstrap_wait_ready_err",
    "smoke_metrics_flushed",
    "event_loop_exited",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PipeState {
    Open,
    Eof,
}

impl PipeState {
    const fn is_eof(self) -> bool {
        matches!(self, Self::Eof)
    }

    const fn from_handle<T>(handle: Option<&T>) -> Self {
        if handle.is_none() {
            Self::Eof
        } else {
            Self::Open
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WaitOutputError {
    phase: &'static str,
    stage: &'static str,
    child_exited: bool,
    exit_code: Option<i32>,
    exit_elapsed_ms: Option<u128>,
    elapsed_ms: u128,
    stdout_bytes: usize,
    stdout_state: PipeState,
    stderr_bytes: usize,
    stderr_state: PipeState,
    stderr_truncated: bool,
    stderr_summary: String,
    daemon_reachable: Option<bool>,
    lock_state: &'static str,
    desktop_stages: String,
    linux_env: String,
    linux_wait: String,
}

impl std::fmt::Display for WaitOutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "phase={} stage={} child_exited={} exit_code={:?} exit_elapsed_ms={:?} elapsed_ms={} stdout_bytes={} stdout_eof={} stderr_bytes={} stderr_eof={} stderr_truncated={} stderr_summary={:?} daemon_reachable={:?} lock_state={} desktop_stages={:?} linux_env={:?} linux_wait={:?}",
            self.phase,
            self.stage,
            self.child_exited,
            self.exit_code,
            self.exit_elapsed_ms,
            self.elapsed_ms,
            self.stdout_bytes,
            self.stdout_state.is_eof(),
            self.stderr_bytes,
            self.stderr_state.is_eof(),
            self.stderr_truncated,
            self.stderr_summary,
            self.daemon_reachable,
            self.lock_state,
            self.desktop_stages,
            self.linux_env,
            self.linux_wait
        )
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum EnvFlag {
    Set,
    #[default]
    Unset,
}

impl EnvFlag {
    const fn from_bool(value: bool) -> Self {
        if value { Self::Set } else { Self::Unset }
    }

    const fn as_bool_str(self) -> &'static str {
        match self {
            Self::Set => "true",
            Self::Unset => "false",
        }
    }

    const fn as_set_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Unset => "unset",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct LinuxGraphicsEnvFlags {
    display_set: EnvFlag,
    wayland_set: EnvFlag,
    dbus_addr_set: EnvFlag,
    xdg_bus_sock: EnvFlag,
    at_bridge_off: EnvFlag,
    portal_env_set: EnvFlag,
    webkit_dmabuf_off: EnvFlag,
}

fn format_linux_graphics_env(flags: LinuxGraphicsEnvFlags) -> String {
    format!(
        "display={} wayland={} dbus_addr={} xdg_bus_sock={} at_bridge_off={} portal_env={} webkit_dmabuf_off={}",
        flags.display_set.as_bool_str(),
        flags.wayland_set.as_bool_str(),
        flags.dbus_addr_set.as_bool_str(),
        flags.xdg_bus_sock.as_bool_str(),
        flags.at_bridge_off.as_bool_str(),
        flags.portal_env_set.as_set_str(),
        flags.webkit_dmabuf_off.as_bool_str()
    )
}

#[cfg(target_os = "linux")]
fn probe_linux_graphics_env() -> String {
    let non_empty =
        |name: &str| EnvFlag::from_bool(std::env::var_os(name).is_some_and(|val| !val.is_empty()));
    let xdg_bus_sock = EnvFlag::from_bool(
        std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|val| !val.is_empty())
            .is_some_and(|dir| fs::symlink_metadata(PathBuf::from(dir).join("bus")).is_ok()),
    );
    format_linux_graphics_env(LinuxGraphicsEnvFlags {
        display_set: non_empty("DISPLAY"),
        wayland_set: non_empty("WAYLAND_DISPLAY"),
        dbus_addr_set: non_empty("DBUS_SESSION_BUS_ADDRESS"),
        xdg_bus_sock,
        at_bridge_off: EnvFlag::from_bool(
            std::env::var("NO_AT_BRIDGE").is_ok_and(|v| v.trim() == "1"),
        ),
        portal_env_set: non_empty("GTK_USE_PORTAL"),
        webkit_dmabuf_off: EnvFlag::from_bool(
            std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_ok_and(|v| v.trim() == "1"),
        ),
    })
}

#[cfg(not(target_os = "linux"))]
fn probe_linux_graphics_env() -> String {
    "n/a".to_owned()
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct LinuxWaitChildCounts {
    dbus: usize,
    at_spi: usize,
    portal: usize,
    webkit: usize,
    auri: usize,
    other: usize,
}

impl LinuxWaitChildCounts {
    const fn total(self) -> usize {
        self.dbus + self.at_spi + self.portal + self.webkit + self.auri + self.other
    }

    fn record_comm(&mut self, comm: &str) {
        match classify_linux_child_comm(comm) {
            "dbus" => self.dbus += 1,
            "at_spi" => self.at_spi += 1,
            "portal" => self.portal += 1,
            "webkit" => self.webkit += 1,
            "auri" => self.auri += 1,
            _ => self.other += 1,
        }
    }
}

/// 仅接受纯 ASCII 标识符构成的内核等待通道名，严禁回显路径、空白或自由正文。
fn sanitize_wchan_token(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0" {
        return "running".to_owned();
    }
    if trimmed.len() <= 48
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        trimmed.to_owned()
    } else {
        "invalid".to_owned()
    }
}

/// 将 Linux 子进程短名收敛到固定白名单类别，绝不透出自由进程名原文。
fn classify_linux_child_comm(comm: &str) -> &'static str {
    let lower = comm.trim().to_ascii_lowercase();
    if lower.contains("at-spi") || lower.contains("atspi") {
        "at_spi"
    } else if lower.contains("portal") || lower.starts_with("xdg-desktop-por") {
        "portal"
    } else if lower.contains("dbus") {
        "dbus"
    } else if lower.contains("webkit") || lower.contains("bwrap") {
        "webkit"
    } else if lower.starts_with("auri") {
        "auri"
    } else {
        "other"
    }
}

fn format_linux_wait_summary(
    wchan: Option<&str>,
    threads: Option<usize>,
    children: LinuxWaitChildCounts,
) -> String {
    let safe_wchan = wchan.map_or_else(|| "unavailable".to_owned(), sanitize_wchan_token);
    let threads_text = threads.map_or_else(|| "unknown".to_owned(), |n| n.to_string());
    format!(
        "wchan={safe_wchan} threads={threads_text} children={}(dbus={},at_spi={},portal={},webkit={},auri={},other={})",
        children.total(),
        children.dbus,
        children.at_spi,
        children.portal,
        children.webkit,
        children.auri,
        children.other
    )
}

#[cfg(target_os = "linux")]
fn sample_linux_wait_state(pid: u32) -> String {
    let wchan_raw = fs::read_to_string(format!("/proc/{pid}/wchan")).ok();
    let threads = fs::read_dir(format!("/proc/{pid}/task"))
        .ok()
        .map(|entries| entries.flatten().count());
    let mut children = LinuxWaitChildCounts::default();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(stat) = fs::read(entry.path().join("stat")) else {
                continue;
            };
            let Some(open) = stat.iter().position(|b| *b == b'(') else {
                continue;
            };
            let Some(close) = stat.iter().rposition(|b| *b == b')') else {
                continue;
            };
            if close <= open {
                continue;
            }
            let Ok(rest) = std::str::from_utf8(&stat[close + 1..]) else {
                continue;
            };
            let Some(ppid) = rest
                .split_ascii_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if ppid == pid {
                let comm = String::from_utf8_lossy(&stat[open + 1..close]);
                children.record_comm(&comm);
            }
        }
    }
    format_linux_wait_summary(wchan_raw.as_deref(), threads, children)
}

#[cfg(not(target_os = "linux"))]
fn sample_linux_wait_state(_pid: u32) -> String {
    "n/a".to_owned()
}

/// 仅在目标锁文件已存在时做只读探测，绝不在文件不存在时创建 `host.lock`。
fn probe_lock_state(lock_file: &Path) -> &'static str {
    if !lock_file.is_file() {
        return "absent";
    }
    match DirectoryLock::try_acquire(lock_file, None) {
        Ok(guard) => {
            drop(guard);
            "free"
        }
        Err(auriga_platform::PlatformError::LockContention { .. }) => "contended",
        Err(_) => "error",
    }
}

/// 仅从隔离桌面启动日志的指定偏移之后按白名单提取静态 `smoke_stage` 里程碑，严禁拷贝日志自由正文。
///
/// 传入本次启动前的日志文件字节偏移，可避免热附着失败时混入冷启动阶段的历史里程碑。
pub(super) fn extract_desktop_startup_stages_since(log_file: &Path, start_offset: u64) -> String {
    let Ok(raw) = fs::read(log_file) else {
        return "unavailable".to_owned();
    };
    let offset = usize::try_from(start_offset).unwrap_or(usize::MAX);
    let slice = if offset <= raw.len() {
        &raw[offset..]
    } else {
        &raw[..]
    };
    let tail = if slice.len() > DESKTOP_LOG_SCAN_LIMIT {
        &slice[slice.len() - DESKTOP_LOG_SCAN_LIMIT..]
    } else {
        slice
    };
    let text = String::from_utf8_lossy(tail);
    let mut observed: Vec<&'static str> = Vec::new();
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("smoke_stage=") else {
            continue;
        };
        let token = rest
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches('"');
        if let Some(&known) = KNOWN_DESKTOP_STARTUP_STAGES
            .iter()
            .find(|&&candidate| candidate == token)
            && observed.last().copied() != Some(known)
        {
            observed.push(known);
        }
    }
    if observed.is_empty() {
        "none".to_owned()
    } else {
        observed.join(",")
    }
}

/// 白名单 `stderr` 错误分类匹配表：`(分类标签, 小写英文关键字, 原始中文/区分大小写关键字)`。
const STDERR_CLASS_RULES: &[(&str, &[&str], &[&str])] = &[
    (
        "invalid_cli_arg",
        &[
            "unexpected argument",
            "unknown argument",
            "unrecognized",
            "invalid value",
            "usage:",
            "for more information, try '--help'",
        ],
        &["未知桌面参数", "缺少路径参数"],
    ),
    ("install_maintenance_incomplete", &[], &["安装维护尚未完成"]),
    (
        "startup_init_error",
        &[],
        &[
            "初始化桌面日志目录失败",
            "解析桌面宿主目录失败",
            "加载桌面客户端配置失败",
        ],
    ),
    (
        "lock_or_instance_conflict",
        &["lock contention", "already running", "host.lock"],
        &[],
    ),
    (
        "ipc_or_endpoint_error",
        &[
            "named pipe",
            "connection refused",
            "broken pipe",
            "handshake",
            "endpoint",
        ],
        &["无法附着本机节点"],
    ),
    (
        "database_or_migration_error",
        &["sqlite", "migration", "incompatible", "corrupt"],
        &[],
    ),
    (
        "permission_or_io_error",
        &[
            "permission denied",
            "access is denied",
            "no such file",
            "not found",
        ],
        &[],
    ),
    (
        "webview_or_window_error",
        &["webview", "tauri", "window", "gpu"],
        &["构建 tauri 桌面应用失败", "构建 Tauri 桌面应用失败"],
    ),
    (
        "linux_graphics_egl_dmabuf",
        &[
            "dmabuf",
            "dma-buf",
            "gbm",
            "libegl",
            "egl",
            "drm_ioctl",
            "dri2",
            "dri3",
            "mesa",
            "kms:",
            "opengl",
            "glx",
            "vulkan",
            "swrast",
            "llvmpipe",
            "zink",
            "acceleratedsurfacedmabuf",
        ],
        &[],
    ),
    (
        "gtk_display_or_glib",
        &[
            "gtk-",
            "gdk-",
            "glib-",
            "gobject-",
            "cannot open display",
            "x11",
            "wayland",
            "at-spi",
            "xkb",
        ],
        &["显示主窗口失败"],
    ),
    (
        "webkit_process_or_sandbox",
        &[
            "webkit",
            "bwrap",
            "bubblewrap",
            "xdg-dbus-proxy",
            "webprocess",
            "networkprocess",
            "seccomp",
        ],
        &[],
    ),
    (
        "dbus_or_portal",
        &[
            "dbus",
            "d-bus",
            "org.freedesktop",
            "portal",
            "secret-tool",
            "g_dbus",
            "gdbus",
        ],
        &[],
    ),
    (
        "at_spi_accessibility",
        &["at-spi", "org.a11y", "dbind-warning", "accessibility bus"],
        &[],
    ),
    (
        "xdg_portal_service",
        &["xdg-desktop-portal", "org.freedesktop.portal", "portal"],
        &[],
    ),
    (
        "dbus_service_unknown",
        &["serviceunknown", "not provided by any .service"],
        &[],
    ),
    (
        "dbus_connect_or_autolaunch",
        &[
            "autolaunch",
            "dbus_session_bus_address",
            "failed to connect to socket",
            "g_dbus_connection",
        ],
        &[],
    ),
    (
        "session_manager_register",
        &["failed to register client", "sessionmanager"],
        &[],
    ),
    (
        "timeout_or_cancelled",
        &["timed out", "timeout", "cancelled"],
        &[],
    ),
];

fn classify_stderr_classes(raw: &[u8], decoded: &str, non_empty_lines: usize) -> Vec<&'static str> {
    if non_empty_lines == 0 && raw.iter().all(u8::is_ascii_whitespace) {
        return vec!["empty"];
    }
    let lower = decoded.to_ascii_lowercase();
    let mut classes = Vec::new();
    if lower.contains("panicked at") || (lower.contains("thread '") && lower.contains("panicked")) {
        classes.push("panic_detected");
    }
    for &(label, lower_needles, raw_needles) in STDERR_CLASS_RULES {
        if lower_needles.iter().any(|needle| lower.contains(needle))
            || raw_needles.iter().any(|needle| decoded.contains(needle))
        {
            classes.push(label);
        }
    }
    if classes.is_empty() {
        classes.push("unclassified_stderr");
    }
    classes
}

fn truncate_utf8_summary(summary: &str, max_bytes: usize) -> String {
    if max_bytes < 3 {
        let mut cut = 0;
        for (idx, ch) in summary.char_indices() {
            if idx + ch.len_utf8() > max_bytes {
                break;
            }
            cut = idx + ch.len_utf8();
        }
        return summary[..cut].to_owned();
    }
    let budget = max_bytes - 3;
    let mut cut = 0;
    for (idx, ch) in summary.char_indices() {
        if idx + ch.len_utf8() > budget {
            break;
        }
        cut = idx + ch.len_utf8();
    }
    let mut out = summary[..cut].to_owned();
    out.push_str("...");
    out
}

/// 仅基于白名单固定分类与结构化计数对子进程 `stderr` 生成脱敏诊断摘要。
///
/// 绝不将无法确认安全性的原始子进程 `stderr` 正文、路径、键值或自由文本带入错误链或日志。
fn sanitize_stderr_summary(
    raw: &[u8],
    captured_truncated: bool,
    _redact_roots: &[&Path],
    max_bytes: usize,
) -> (String, bool) {
    let non_utf8 = std::str::from_utf8(raw).is_err();
    let decoded = String::from_utf8_lossy(raw);
    let non_empty_lines = decoded
        .split(['\n', '\r'])
        .filter(|line| !line.trim().is_empty())
        .count();
    let classes = classify_stderr_classes(raw, &decoded, non_empty_lines);
    let summary = format!(
        "classes={} lines={} non_utf8={}",
        classes.join(","),
        non_empty_lines,
        non_utf8
    );
    if summary.len() <= max_bytes {
        (summary, captured_truncated)
    } else {
        (truncate_utf8_summary(&summary, max_bytes), true)
    }
}

pub(super) struct Cancellation {
    requested: Arc<AtomicBool>,
    watcher: tokio::task::JoinHandle<()>,
}

impl Cancellation {
    pub(super) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    pub(super) fn listen(runtime: &Handle) -> Self {
        let requested = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&requested);
        let _entered = runtime.enter();
        #[cfg(windows)]
        let (mut interrupt, mut terminate) = (
            tokio::signal::windows::ctrl_c().expect("Ctrl+C"),
            tokio::signal::windows::ctrl_break().expect("Ctrl+Break"),
        );
        #[cfg(unix)]
        let (mut interrupt, mut terminate) = {
            use tokio::signal::unix::{SignalKind, signal};
            (
                signal(SignalKind::interrupt()).expect("SIGINT"),
                signal(SignalKind::terminate()).expect("SIGTERM"),
            )
        };
        let watcher = runtime.spawn(async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
            flag.store(true, Ordering::Release);
        });
        Self { requested, watcher }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

pub(super) fn checked_peer(stream: &LocalOwnerStream, binary: &Path) -> Option<Launch> {
    // 收尾不能再依赖触发原始错误的全局进程枚举。Unix 同时核对套接字对端用户。
    let sample = || kernel_identity(stream.test_server_pid().ok()?);
    let launch = sample()?;
    let image = resolve_peer_executable_path(launch.pid).ok()?;
    (image == canonicalize_workspace_path(binary).ok()? && sample()? == launch).then_some(launch)
}

pub(super) fn endpoint_absent(endpoint: &LocalOwnerEndpoint) -> bool {
    use std::io::ErrorKind;
    matches!(
        LocalOwnerStream::try_connect(endpoint),
        Err(auriga_platform::PlatformError::Io { source, .. })
            if matches!(source.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
    )
}

pub(super) fn send_shutdown(
    stream: &mut LocalOwnerStream,
    end: Instant,
) -> Result<(), &'static str> {
    let frame = ClientFrame::Command {
        request_id: "stop".into(),
        command: CommandPayload::HostShutdown(EmptyCommandParams {}),
    };
    stream
        .write_client_until(
            &encode_frame_bytes(&frame).map_err(|_| "shutdown encoding")?,
            end,
            &AtomicBool::new(false),
        )
        .map_err(|_| "shutdown delivery unknown")
}

pub(super) struct StartupRun {
    pub(super) root: TempTestDir,
    dir: PathBuf,
    root_identity: DirectoryIdentity,
    desktop: PathBuf,
    node: PathBuf,
    endpoint: LocalOwnerEndpoint,
    registry: Arc<ManagedProcessRegistry>,
    children: Vec<SpawnedManagedProcess>,
    owner: Option<Launch>,
    node_id: Option<String>,
    unconfirmed: bool,
    shutdown_attempted: bool,
    cancelled: Arc<AtomicBool>,
}

impl StartupRun {
    pub(super) fn new(bin: &Path, prefix: &str, cancellation: &Cancellation) -> Self {
        let root = TempTestDir::new_private(prefix);
        let dir = fs::canonicalize(&root.path).expect("private test root");
        let root_identity = DirectoryIdentity::open(&root.path).expect("test root identity");
        assert!(!root.sub("data").exists());
        let endpoint = LocalOwnerEndpoint::for_data_dir(&root.sub("data")).expect("endpoint");
        assert!(endpoint_absent(&endpoint));
        let binary = |name: &str| bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Self {
            root,
            dir,
            root_identity,
            desktop: binary("auri-desktop"),
            node: binary("auri"),
            endpoint,
            registry: ManagedProcessRegistry::new(),
            children: Vec::new(),
            owner: None,
            node_id: None,
            unconfirmed: false,
            shutdown_attempted: false,
            cancelled: Arc::clone(&cancellation.requested),
        }
    }

    pub(super) fn smoke(&mut self) -> (Vec<u8>, Duration) {
        let phase = if self.owner.is_some() {
            "hot_attach"
        } else {
            "cold_start"
        };
        self.smoke_with_phase(phase)
    }

    pub(super) fn smoke_with_phase(&mut self, phase: &'static str) -> (Vec<u8>, Duration) {
        assert!(
            !self.cancelled.load(Ordering::Acquire),
            "desktop run cancelled"
        );
        let log_file = self.root.sub("logs").join("auriga.log");
        let log_offset = fs::metadata(&log_file).map_or(0, |meta| meta.len());
        let start = Instant::now();
        let mut spec = ManagedProcessSpec::new(&self.desktop);
        spec.inherit_parent_env = false;
        spec.base_env = std::env::vars()
            .filter(|(key, _)| !key.eq_ignore_ascii_case("AURIGA_TEST_DESK_RELEASE_DIR"))
            .collect();
        spec.args = vec![
            "--data-dir".into(),
            self.root.sub("data").into_os_string(),
            "--log-dir".into(),
            self.root.sub("logs").into_os_string(),
            "--smoke-exit-after-ready".into(),
        ];
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;
        self.start(&spec);
        let child_pid = self.children.last().unwrap().group.pid();
        let redact_roots = [self.root.path.as_path(), self.dir.as_path()];
        let sample = wait_for_output_with_phase(
            self.children.last_mut().unwrap(),
            &self.cancelled,
            start,
            SMOKE_TIMEOUT,
            &redact_roots,
            phase,
        )
        .unwrap_or_else(|mut err| {
            err.daemon_reachable = Some(LocalOwnerStream::try_connect(&self.endpoint).is_ok());
            err.lock_state = probe_lock_state(&self.root.sub("data").join("host.lock"));
            err.desktop_stages = extract_desktop_startup_stages_since(&log_file, log_offset);
            err.linux_env = probe_linux_graphics_env();
            err.linux_wait = if err.stage == "timeout" && !err.child_exited {
                sample_linux_wait_state(child_pid)
            } else {
                "n/a".to_owned()
            };
            panic!("desktop smoke failed: {err}")
        });
        // 在解析、状态断言和后续计时前登记身份。提前出错由 Drop 独立查找。
        let stream = LocalOwnerStream::connect(&self.endpoint).expect("node after smoke");
        self.identify(&stream).expect("unverified smoke node");
        sample
    }

    fn start(&mut self, spec: &ManagedProcessSpec) {
        assert!(!self.unconfirmed, "earlier launch or shutdown unconfirmed");
        self.unconfirmed = true;
        let child = self.registry.spawn_captured(spec).expect("start desktop");
        self.children.push(child);
        self.unconfirmed = false;
    }

    pub(super) fn inspect(&mut self) -> Daemon {
        let observed = Daemon::inspect(&self.root.sub("data"), &self.node);
        assert_eq!(Some(observed.launch), self.owner);
        self.node_id = Some(observed.status.node_id.clone());
        observed
    }

    pub(super) async fn seed_history(&mut self, expected: &HostStatusSnapshot) {
        self.unconfirmed = true;
        super::seed_history(&self.root, expected).await;
        self.unconfirmed = false;
    }

    fn owns_endpoint(&self) -> bool {
        self.root_identity.matches(&self.root.path)
            && LocalOwnerEndpoint::for_data_dir(&self.root.sub("data"))
                .ok()
                .as_ref()
                == Some(&self.endpoint)
    }

    fn verified_lock(&self) -> Option<PathBuf> {
        let data = self.root.sub("data");
        let lock = data.join("host.lock");
        (self.owns_endpoint()
            && fs::canonicalize(&data).ok()? == self.dir.join("data")
            && fs::canonicalize(&lock).ok()? == self.dir.join("data").join("host.lock")
            && lock.is_file())
        .then_some(lock)
    }

    fn identify(&mut self, stream: &LocalOwnerStream) -> Result<Launch, &'static str> {
        let lock = self
            .verified_lock()
            .ok_or("data root or endpoint mismatch")?;
        if self.children.is_empty()
            || !matches!(
                DirectoryLock::try_acquire(&lock, None),
                Err(auriga_platform::PlatformError::LockContention { .. })
            )
        {
            return Err("data root or lock mismatch");
        }
        let owner = checked_peer(stream, &self.node).ok_or("unknown node")?;
        #[cfg(windows)]
        if !self.registry.is_pid_managed(owner.pid) {
            return Err("not a descendant of this desktop run");
        }
        if self.owner.is_some_and(|expected| expected != owner) {
            return Err("different node creation");
        }
        self.owner = Some(owner);
        Ok(owner)
    }

    // 桌面退出后节点可能仍在初始化。仅在尚未写入任何命令时重连，每次都复核同一实例。
    fn shutdown_connection(&mut self, end: Instant) -> Result<LocalOwnerStream, &'static str> {
        if self.shutdown_attempted || !self.owns_endpoint() {
            return Err("shutdown already attempted or endpoint mismatch");
        }
        let mut failure = "no verified node endpoint";
        while Instant::now() < end {
            if let Ok(stream) = LocalOwnerStream::try_connect(&self.endpoint) {
                let owner = self.identify(&stream)?;
                let timeout = end.saturating_duration_since(Instant::now());
                if let Ok(connected) = handshake(
                    stream,
                    ClientKind::LocalAdminCli,
                    self.node_id.as_deref(),
                    timeout.min(Duration::from_millis(500)),
                ) {
                    let (stream, _) = connected.into_parts();
                    if self.identify(&stream)? != owner {
                        return Err("node changed before shutdown");
                    }
                    return Ok(stream);
                }
                failure = "shutdown handshake failed";
            }
            let remaining = end.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(20)));
        }
        Err(failure)
    }

    fn shutdown(&mut self, end: Instant) -> Result<(), &'static str> {
        let mut stream = self.shutdown_connection(end)?;
        self.shutdown_attempted = true;
        send_shutdown(&mut stream, end)?;
        // 允许服务端先送达回执，再等待实际退出。退出证据独立于回执。
        while Instant::now() < end {
            if self.released() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("node did not release its process, endpoint and lock")
    }

    fn released(&self) -> bool {
        let Some(lock) = self.verified_lock() else {
            return false;
        };
        DirectoryLock::try_acquire(&lock, None).is_ok()
            && self
                .owner
                .is_none_or(|launch| confirmed_exit(launch, Snapshot::read(&[launch])))
            && endpoint_absent(&self.endpoint)
    }

    fn finish(&mut self) -> Result<(), &'static str> {
        self.finish_within(LIMIT)
    }

    fn finish_within(&mut self, timeout: Duration) -> Result<(), &'static str> {
        let missing_handoff = std::mem::replace(&mut self.unconfirmed, true);
        let stopped = self.shutdown(Instant::now() + timeout);
        // Windows 作业对象包括启动器的后代，须在有序停机后才释放。失败路径同样按持有的
        // 原始组句柄收尾，不能仅凭 PID 发信号。所有组共用一个收尾期限。
        let end = Instant::now() + timeout;
        let mut drained = true;
        for mut child in self.children.drain(..) {
            drop(child.stdout.take());
            drop(child.stderr.take());
            let remaining = end.saturating_duration_since(Instant::now());
            if child.group.terminate_and_wait(remaining).is_err()
                || child.group.reap_state() != ReapState::Confirmed
            {
                drained = false;
            }
        }
        stopped?;
        if missing_handoff || !drained || !self.released() {
            return Err("unconfirmed desktop group, node, endpoint or lock");
        }
        self.owner = None;
        self.unconfirmed = false;
        self.shutdown_attempted = false;
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        let launch = self.owner.expect("missing node identity");
        self.finish().expect("desktop run cleanup");
        println!(
            "DESK-003 pid={} exited=true endpoint=false reacquired=true released=true",
            launch.pid
        );
        assert!(
            !self.cancelled.load(Ordering::Acquire),
            "desktop run cancelled"
        );
    }
}

impl Drop for StartupRun {
    fn drop(&mut self) {
        if !self.children.is_empty()
            && let Err(reason) = self.finish()
        {
            let _ = writeln!(std::io::stderr(), "desktop emergency cleanup: {reason}");
        }
        if self.unconfirmed || !self.root_identity.matches(&self.root.path) {
            self.root.preserve();
            let _ = writeln!(
                std::io::stderr(),
                "desktop test root retained: handoff, shutdown or root identity unconfirmed"
            );
        }
    }
}

fn confirmed_exit(launch: Launch, snapshot: std::io::Result<Snapshot>) -> bool {
    snapshot.is_ok_and(|s| s.remaining(&[launch]).is_empty())
}

#[test]
fn npkg_007_unknown_process_table_does_not_prove_exit() {
    let pid = std::process::id();
    assert!(
        live_os_process_ids()
            .expect("bounded enumeration")
            .contains(&pid)
    );
    let launch = process_identity(pid).expect("current process");
    let failed = Err(std::io::ErrorKind::TimedOut.into());
    assert!(!confirmed_exit(launch, Snapshot::from_sample(failed)));
    assert!(!confirmed_exit(launch, Snapshot::from_sample(Ok(vec![]))));
    assert!(!confirmed_exit(
        launch,
        Snapshot::from_sample(Ok(vec![(pid, None)]))
    ));
    assert!(!confirmed_exit(launch, Snapshot::read(&[launch])));
}

fn wait_for_output(
    child: &mut SpawnedManagedProcess,
    cancelled: &AtomicBool,
    start: Instant,
    timeout: Duration,
    redact_roots: &[&Path],
) -> Result<(Vec<u8>, Duration), Box<WaitOutputError>> {
    wait_for_output_with_phase(child, cancelled, start, timeout, redact_roots, "smoke")
}

struct OutputCaptureState {
    bytes: Vec<u8>,
    stderr_kept: Vec<u8>,
    stderr_total: usize,
    exited: Option<(i32, Duration)>,
}

impl OutputCaptureState {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            stderr_kept: Vec::new(),
            stderr_total: 0,
            exited: None,
        }
    }

    fn drain_stderr(&mut self, child: &mut SpawnedManagedProcess) {
        let _ = child.test_drain_stderr_bounded(
            &mut self.stderr_kept,
            STDERR_DIAG_CAPTURE_LIMIT,
            &mut self.stderr_total,
        );
    }

    fn sample_terminal_state(&mut self, child: &mut SpawnedManagedProcess, start: Instant) {
        let _ = child.test_drain_stdout(&mut self.bytes, OUTPUT_LIMIT);
        self.drain_stderr(child);
        if self.exited.is_none()
            && let Ok(Some(code)) = child.group.try_wait()
        {
            self.exited = Some((code, start.elapsed()));
        }
    }

    fn into_error(
        self,
        child: &SpawnedManagedProcess,
        phase: &'static str,
        stage: &'static str,
        start: Instant,
        redact_roots: &[&Path],
    ) -> Box<WaitOutputError> {
        let (stderr_summary, stderr_truncated) = sanitize_stderr_summary(
            &self.stderr_kept,
            self.stderr_total > self.stderr_kept.len(),
            redact_roots,
            STDERR_DIAG_SUMMARY_LIMIT,
        );
        Box::new(WaitOutputError {
            phase,
            stage,
            child_exited: self.exited.is_some(),
            exit_code: self.exited.map(|(code, _)| code),
            exit_elapsed_ms: self.exited.map(|(_, at)| at.as_millis()),
            elapsed_ms: start.elapsed().as_millis(),
            stdout_bytes: self.bytes.len(),
            stdout_state: PipeState::from_handle(child.stdout.as_ref()),
            stderr_bytes: self.stderr_total,
            stderr_state: PipeState::from_handle(child.stderr.as_ref()),
            stderr_truncated,
            stderr_summary,
            daemon_reachable: None,
            lock_state: "n/a",
            desktop_stages: "n/a".to_owned(),
            linux_env: "n/a".to_owned(),
            linux_wait: "n/a".to_owned(),
        })
    }
}

fn wait_for_output_with_phase(
    child: &mut SpawnedManagedProcess,
    cancelled: &AtomicBool,
    start: Instant,
    timeout: Duration,
    redact_roots: &[&Path],
    phase: &'static str,
) -> Result<(Vec<u8>, Duration), Box<WaitOutputError>> {
    let mut state = OutputCaptureState::new();
    loop {
        if cancelled.load(Ordering::Acquire) {
            // 取消路径不主动发起额外 try_wait，避免向已收割的旧子进程补报历史退出码，
            // 同时保留循环前已观察到的 exited 状态与已收集的脱敏 stderr 摘要。
            return Err(state.into_error(child, phase, "cancelled", start, redact_roots));
        }
        if start.elapsed() >= timeout {
            state.sample_terminal_state(child, start);
            return Err(state.into_error(child, phase, "timeout", start, redact_roots));
        }
        if child
            .test_drain_stdout(&mut state.bytes, OUTPUT_LIMIT)
            .is_err()
        {
            state.drain_stderr(child);
            if state.exited.is_none()
                && let Ok(Some(code)) = child.group.try_wait()
            {
                state.exited = Some((code, start.elapsed()));
            }
            return Err(state.into_error(child, phase, "drain_stdout", start, redact_roots));
        }
        state.drain_stderr(child);
        if state.exited.is_none() {
            match child.group.try_wait() {
                Ok(Some(code)) => {
                    state.exited = Some((code, start.elapsed()));
                    if code != 0 {
                        // 子进程非零退出后给 stderr 留出最多 50ms 完成最终刷新，确保收集到脱敏摘要。
                        let flush_deadline = Instant::now() + Duration::from_millis(50);
                        while child.stderr.is_some() && Instant::now() < flush_deadline {
                            state.drain_stderr(child);
                            if child.stderr.is_some() {
                                std::thread::sleep(Duration::from_millis(1));
                            }
                        }
                        return Err(state.into_error(
                            child,
                            phase,
                            "non_zero_exit",
                            start,
                            redact_roots,
                        ));
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(state.into_error(child, phase, "wait_status", start, redact_roots));
                }
            }
        }
        if let Some((0, total)) = state.exited
            && child.stdout.is_none()
        {
            return Ok((state.bytes, total));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

// 用本次构建的前台节点代替永不返回的启动器。与真实窗口的首屏和性能判据分开。
fn stalled_child(cancellation: &Cancellation) -> (StartupRun, Launch) {
    let bin = Path::new(env!("CARGO_BIN_EXE_auri-desktop"))
        .parent()
        .unwrap();
    let mut run = StartupRun::new(bin, "desk003-cleanup", cancellation);
    let mut spec = ManagedProcessSpec::new(&run.node);
    spec.args = vec![
        "daemon".into(),
        "start".into(),
        "--foreground".into(),
        "--data-dir".into(),
        run.root.sub("data").into_os_string(),
        "--log-dir".into(),
        run.root.sub("logs").into_os_string(),
    ];
    spec.stdout = ProcessStdio::Piped;
    run.start(&spec);
    let pid = run.children[0].group.pid();
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Ok(stream) = LocalOwnerStream::try_connect(&run.endpoint) {
            let launch = checked_peer(&stream, &run.node).expect("test owner");
            assert_eq!(launch.pid, pid);
            // 首次观察尚未交付，收尾不可依赖已经填好的 owner。
            return (run, launch);
        }
        assert!(Instant::now() < deadline, "test owner did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[tokio::test]
async fn npkg_007_preserve_without_launch_handoff() {
    let cancellation = Cancellation::listen(&Handle::current());
    let mut run = StartupRun::new(Path::new(""), "desk003-no-launch", &cancellation);
    let path = run.root.path.clone();
    let identity = DirectoryIdentity::open(&path).unwrap();
    let missing = ManagedProcessSpec::new(run.root.sub("never-created"));
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || run.start(&missing)));
    assert!(result.is_err());
    assert!(identity.matches(&path));
    // 此反例的程序路径从未存在，已知没有子进程，核实保留后由测试接回清理责任。
    drop(TempTestDir { path });
}

#[tokio::test]
async fn npkg_007_reap_on_stall_cancel_and_invalid_metrics() {
    let cancellation = Cancellation::listen(&Handle::current());
    let (mut other, other_launch) = stalled_child(&cancellation);
    let stream = LocalOwnerStream::connect(&other.endpoint).expect("other endpoint");
    other.identify(&stream).unwrap();
    drop(stream);
    for cancelled in [false, true] {
        let (mut run, launch) = stalled_child(&cancellation);
        let error = wait_for_output(
            &mut run.children[0],
            &AtomicBool::new(cancelled),
            Instant::now(),
            Duration::from_millis(50),
            &[run.root.path.as_path()],
        )
        .unwrap_err();
        assert_eq!(error.stage, if cancelled { "cancelled" } else { "timeout" });
        assert!(run.owner.is_none());
        let own_endpoint = std::mem::replace(&mut run.endpoint, other.endpoint.clone());
        assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
        run.endpoint = own_endpoint;
        run.owner = Some(Launch::new(launch.pid, Some(launch.created.unwrap() + 1)));
        assert!(run.shutdown_connection(Instant::now() + LIMIT).is_err());
        run.owner = None;
        run.finish().expect("independent cleanup without status");
        assert!(run.released());
        assert!(!Snapshot::read(&[launch]).unwrap().confirms(launch));
        assert_eq!(other.inspect().launch, other_launch);
    }
    let (run, launch) = stalled_child(&cancellation);
    let endpoint = run.endpoint.clone();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _guard = run;
        parse_smoke_metrics(b"{}")
    }))
    .unwrap_err();
    let message = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failure.downcast_ref::<&str>().copied());
    assert!(message.is_some_and(|m| m.contains("missing attachHandshakeMs")));
    assert!(
        Snapshot::read(&[launch])
            .unwrap()
            .remaining(&[launch])
            .is_empty()
    );
    assert!(endpoint_absent(&endpoint));
    assert_eq!(other.inspect().launch, other_launch);
    other.stop();
}

#[test]
fn desk_002_wait_for_output_preserves_exit_code_stage_and_redacted_stderr() {
    let tmp = TempTestDir::new_private("desk002-diag");
    let secret_root = tmp.path.join("private_secret_dir");
    let spaced_root = tmp.path.join("My Secret Folder");
    let raw = format!(
        "startup failed at {} and \"{}\" and C:\\Users\\alice\\secret\\vault.key and \\\\fileserver\\private\\k.pem and /Users/alice/private.pem\n\
         stage ok token: QA_SYNTHETIC_VALUE secret = \"QA_QUOTED_SECRET\" Bearer\nQA_NEWLINE_SECRET\n\
         arbitrary QA_SYNTHETIC_BODY token=abc123secret password=hunter2 中文正文哨兵 {}",
        secret_root.display(),
        spaced_root.display(),
        "x".repeat(STDERR_DIAG_CAPTURE_LIMIT * 2)
    );
    let (summary, truncated) = sanitize_stderr_summary(
        raw.as_bytes(),
        true,
        &[tmp.path.as_path()],
        STDERR_DIAG_SUMMARY_LIMIT,
    );
    assert!(truncated, "超长 stderr 必须标记截断");
    assert!(
        summary.len() <= STDERR_DIAG_SUMMARY_LIMIT,
        "摘要长度必须严格受限：{}",
        summary.len()
    );
    for forbidden in [
        "private_secret_dir",
        "My Secret Folder",
        "alice",
        "fileserver",
        "vault.key",
        "private.pem",
        "QA_SYNTHETIC_VALUE",
        "QA_QUOTED_SECRET",
        "QA_NEWLINE_SECRET",
        "QA_SYNTHETIC_BODY",
        "abc123secret",
        "hunter2",
        "中文正文哨兵",
    ] {
        assert!(
            !summary.contains(forbidden),
            "脱敏摘要不得泄漏敏感片段或原始正文 {forbidden}: {summary}"
        );
    }

    // 覆盖非 UTF-8 字节与多字节/极小预算截断边界。
    let mut non_utf8 = vec![0xff, 0xfe, 0x80];
    non_utf8.extend_from_slice(
        b" panicked at \"/home/bob/secret/file.rs\" token: non_utf8_aaa_bbb \xe4\xb8\xad\xe6\x96\x87",
    );
    let (non_utf8_summary, _) =
        sanitize_stderr_summary(&non_utf8, false, &[], STDERR_DIAG_SUMMARY_LIMIT);
    assert!(!non_utf8_summary.contains("non_utf8_aaa_bbb"));
    assert!(!non_utf8_summary.contains("bob"));
    assert!(non_utf8_summary.contains("panic_detected"));
    assert!(non_utf8_summary.contains("non_utf8=true"));
    for tiny_limit in [0usize, 3, 8, 15, 24] {
        let (cut, was_trunc) = sanitize_stderr_summary(&non_utf8, false, &[], tiny_limit);
        assert!(cut.len() <= tiny_limit, "limit={tiny_limit} got={cut:?}");
        if non_utf8_summary.len() > tiny_limit {
            assert!(was_trunc, "缩小至 {tiny_limit} 时应标记截断");
        }
    }

    // 使用真实受管子进程触发无效参数非零退出，验证 wait_for_output 保留退出码、阶段和有界安全分类摘要。
    let registry = ManagedProcessRegistry::new();
    let mut spec = ManagedProcessSpec::new(env!("CARGO_BIN_EXE_auri-desktop"));
    let sentinel_flag = "--definitely-unknown-flag-for-desk002-diag";
    spec.args = vec![sentinel_flag.into()];
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Piped;
    let mut spawned = registry
        .spawn_captured(&spec)
        .expect("spawn failing auri-desktop");
    let err = wait_for_output(
        &mut spawned,
        &AtomicBool::new(false),
        Instant::now(),
        Duration::from_secs(5),
        &[tmp.path.as_path()],
    )
    .expect_err("invalid flag must exit non-zero");
    assert_eq!(err.stage, "non_zero_exit");
    assert!(
        err.exit_code.is_some_and(|code| code != 0),
        "必须保留非零退出码：{err:?}"
    );
    assert!(err.stderr_bytes > 0, "应捕获到 stderr 字节计数：{err:?}");
    assert!(
        !err.stderr_summary.is_empty() && err.stderr_summary.len() <= STDERR_DIAG_SUMMARY_LIMIT,
        "应保留非空有界安全分类摘要：{err:?}"
    );
    assert!(
        !err.stderr_summary.contains(sentinel_flag) && !err.to_string().contains(sentinel_flag),
        "真实子进程错误链不得回显原始参数/正文：{err}"
    );
    assert!(
        err.stderr_summary.contains("invalid_cli_arg"),
        "应准确归类为固定 CLI 参数错误分类：{err}"
    );
    let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
}

#[test]
fn desk_002_linux_graphics_stderr_classes_and_stage_whitelist_are_redacted() {
    let cases = [
        (
            "KMS: DRM_IOCTL_MODE_CREATE_DUMB failed for /home/alice/private/session: GBM buffer creation failed under libEGL",
            "linux_graphics_egl_dmabuf",
            "alice",
        ),
        (
            "(auri-desktop:999): Gtk-WARNING **: cannot open display: /tmp/private-x11-display",
            "gtk_display_or_glib",
            "private-x11-display",
        ),
        (
            "bwrap: execvp xdg-dbus-proxy failed inside WebKitWebProcess at /var/tmp/secret-sandbox",
            "webkit_process_or_sandbox",
            "secret-sandbox",
        ),
        (
            "GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown for /home/bob/secret-dbus",
            "dbus_or_portal",
            "secret-dbus",
        ),
    ];
    for (sample, expected_class, forbidden) in cases {
        let (summary, truncated) =
            sanitize_stderr_summary(sample.as_bytes(), false, &[], STDERR_DIAG_SUMMARY_LIMIT);
        assert!(!truncated);
        assert!(
            summary.contains(expected_class),
            "样本应命中 {expected_class}: {summary}"
        );
        assert!(
            !summary.contains("unclassified_stderr"),
            "已识别图形/桌面分类不得退回未分类: {summary}"
        );
        assert!(
            !summary.contains(forbidden),
            "脱敏摘要不得泄漏路径或私密哨兵 {forbidden}: {summary}"
        );
    }

    // 验证桌面启动阶段抽取只认白名单，支持带/不带引号两种 tracing 格式，支持偏移隔离，拒绝伪造阶段名与自由正文。
    let tmp = TempTestDir::new_private("desk002-stages");
    let log_file = tmp.sub("auriga.log");
    assert_eq!(
        extract_desktop_startup_stages_since(&log_file, 0),
        "unavailable"
    );
    let first_run = "2026-12-25T13:00:00Z INFO auriga_desktop::startup: smoke_stage=\"dirs_ready\"\n\
         2026-12-25T13:00:00Z INFO auriga_desktop::startup: smoke_stage=attach_spawned private=/home/alice/secret\n\
         2026-12-25T13:00:00Z INFO auriga_desktop::startup: smoke_stage=\"attach_spawned\"\n\
         2026-12-25T13:00:00Z INFO auriga_desktop::startup: smoke_stage=\"evil_unlisted_secret\"\n\
         2026-12-25T13:00:01Z INFO auriga_desktop::startup: smoke_stage=window_built\n\
         2026-12-25T13:00:01Z INFO auriga_desktop::startup: smoke_stage=\"event_loop_entered\"\n";
    fs::write(&log_file, first_run).expect("write synthetic startup log");
    let stages = extract_desktop_startup_stages_since(&log_file, 0);
    assert_eq!(
        stages,
        "dirs_ready,attach_spawned,window_built,event_loop_entered"
    );
    assert!(!stages.contains("alice") && !stages.contains("evil_unlisted_secret"));
    let second_offset = u64::try_from(first_run.len()).expect("offset fits u64");
    let second_run = format!(
        "{first_run}2026-12-25T13:00:02Z INFO auriga_desktop::startup: smoke_stage=dirs_ready\n\
         2026-12-25T13:00:02Z INFO auriga_desktop::startup: smoke_stage=attach_connected\n"
    );
    fs::write(&log_file, second_run).expect("append synthetic hot_attach log");
    assert_eq!(
        extract_desktop_startup_stages_since(&log_file, second_offset),
        "dirs_ready,attach_connected"
    );

    // 验证只读锁探测在锁文件缺失时绝不创建 host.lock，在占用与空闲时准确区分。
    let lock_file = tmp.sub("host.lock");
    assert_eq!(probe_lock_state(&lock_file), "absent");
    assert!(
        !lock_file.exists(),
        "只读诊断不得在 host.lock 缺失时副作用创建锁文件"
    );
    let held = DirectoryLock::try_acquire(&lock_file, None).expect("hold lock");
    assert_eq!(probe_lock_state(&lock_file), "contended");
    drop(held);
    assert_eq!(probe_lock_state(&lock_file), "free");
    assert!(lock_file.is_file());
}

fn run_pipe_exit_helper_role(role: &str, role_env: &str, test_name: &str) -> ! {
    match role {
        "parent_exits_zero_with_holder" => {
            // 启动继承 stdout 写端的孙进程后父进程立即以 0 退出，模拟辅助子进程延迟关闭管道。
            let mut holder = Command::new(std::env::current_exe().expect("current exe"));
            holder
                .args(["--exact", test_name, "--nocapture"])
                .env(role_env, "holder_keeps_stdout_open")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::null());
            let _child = holder.spawn().expect("spawn pipe holder grandchild");
            std::thread::sleep(Duration::from_millis(20));
            std::process::exit(0);
        }
        "holder_keeps_stdout_open" | "still_running_child" => {
            std::thread::sleep(Duration::from_secs(10));
            std::process::exit(0);
        }
        _ => std::process::exit(2),
    }
}

#[test]
fn desk_002_wait_for_output_distinguishes_exited_child_with_open_stdout_pipe() {
    const ROLE_ENV: &str = "AURIGA_TEST_DESK002_PIPE_ROLE";
    const TEST_NAME: &str =
        "startup::guard::desk_002_wait_for_output_distinguishes_exited_child_with_open_stdout_pipe";

    if let Ok(role) = std::env::var(ROLE_ENV) {
        run_pipe_exit_helper_role(&role, ROLE_ENV, TEST_NAME);
    }

    let tmp = TempTestDir::new_private("desk002-pipe-exit");
    let exe = std::env::current_exe().expect("current exe");
    let registry = ManagedProcessRegistry::new();

    // 场景 1：主进程以退出码 0 退出，但孙进程仍持有 stdout 写端，超时后必须保留 child_exited=true 与 exit_code=Some(0)。
    let mut spec = ManagedProcessSpec::new(&exe);
    spec.args = vec!["--exact".into(), TEST_NAME.into(), "--nocapture".into()];
    spec.env_overrides.insert(
        ROLE_ENV.to_owned(),
        "parent_exits_zero_with_holder".to_owned(),
    );
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Piped;
    let mut spawned = registry
        .spawn_captured(&spec)
        .expect("spawn parent_exits_zero_with_holder");
    // 先等待主进程自然退出（Windows 与 Unix 的 try_wait 均为非消费观察），避免高负载 CI 下因进程启动抖动导致竞态。
    let exit_wait_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(Some(code)) = spawned.group.try_wait() {
            assert_eq!(code, 0, "模拟父进程应以退出码 0 退出");
            break;
        }
        assert!(
            Instant::now() < exit_wait_deadline,
            "模拟父进程未在 5 秒内退出"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let err = wait_for_output_with_phase(
        &mut spawned,
        &AtomicBool::new(false),
        Instant::now(),
        Duration::from_millis(150),
        &[tmp.path.as_path()],
        "cold_start",
    )
    .expect_err("open grandchild stdout pipe must trigger bounded timeout");
    assert_eq!(err.phase, "cold_start");
    assert_eq!(err.stage, "timeout");
    assert!(
        err.child_exited,
        "主进程已以 0 退出，超时诊断必须标明 child_exited=true：{err}"
    );
    assert_eq!(
        err.exit_code,
        Some(0),
        "主进程已退出时超时诊断必须保留 exit_code=Some(0)：{err}"
    );
    assert!(
        err.exit_elapsed_ms.is_some(),
        "主进程已退出时必须保留退出耗时：{err}"
    );
    assert!(
        !err.stdout_state.is_eof(),
        "孙进程仍占用写端时 stdout_eof 必须为 false：{err}"
    );
    spawned
        .group
        .terminate_and_wait(Duration::from_secs(2))
        .expect("reap holder grandchild group");
    assert_eq!(spawned.group.reap_state(), ReapState::Confirmed);

    // 场景 2：主进程自身持续存活未退出，超时后必须准确报告 child_exited=false 与 exit_code=None。
    let mut running_spec = ManagedProcessSpec::new(&exe);
    running_spec.args = vec!["--exact".into(), TEST_NAME.into(), "--nocapture".into()];
    running_spec
        .env_overrides
        .insert(ROLE_ENV.to_owned(), "still_running_child".to_owned());
    running_spec.stdout = ProcessStdio::Piped;
    running_spec.stderr = ProcessStdio::Piped;
    let mut running = registry
        .spawn_captured(&running_spec)
        .expect("spawn still_running_child");
    let running_err = wait_for_output_with_phase(
        &mut running,
        &AtomicBool::new(false),
        Instant::now(),
        Duration::from_millis(120),
        &[tmp.path.as_path()],
        "hot_attach",
    )
    .expect_err("live child must time out");
    assert_eq!(running_err.phase, "hot_attach");
    assert_eq!(running_err.stage, "timeout");
    assert!(!running_err.child_exited);
    assert_eq!(running_err.exit_code, None);
    assert_eq!(running_err.exit_elapsed_ms, None);
    assert!(!running_err.stdout_state.is_eof());
    running
        .group
        .terminate_and_wait(Duration::from_secs(2))
        .expect("reap running child group");
    assert_eq!(running.group.reap_state(), ReapState::Confirmed);
}

#[test]
fn desk_002_linux_dbus_subclasses_env_and_wait_summary_are_redacted() {
    // 1. 验证细粒度 GTK/D-Bus 子分类在保留原主分类的同时可区分 AT-SPI、SessionManager、Portal 与总线连接故障，且零泄漏。
    let samples = [
        (
            "(auri-desktop:24599): dbind-WARNING **: 14:20:08.123: AT-SPI: Error retrieving accessibility bus address: org.freedesktop.DBus.Error.ServiceUnknown: The name org.a11y.Bus was not provided by any .service files (/home/alice/secret)",
            &[
                "gtk_display_or_glib",
                "dbus_or_portal",
                "at_spi_accessibility",
                "dbus_service_unknown",
            ][..],
            "alice",
        ),
        (
            "(auri-desktop:24599): Gtk-WARNING **: 14:20:08.123: Failed to register client: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown: The name org.gnome.SessionManager was not provided by any .service files token=SECRET_SM",
            &[
                "gtk_display_or_glib",
                "dbus_or_portal",
                "dbus_service_unknown",
                "session_manager_register",
            ][..],
            "SECRET_SM",
        ),
        (
            "GDBus.Error:org.freedesktop.portal.Desktop failed for /run/user/1001/private-portal-sock",
            &["dbus_or_portal", "xdg_portal_service"][..],
            "private-portal-sock",
        ),
        (
            "g_dbus_connection: Failed to connect to socket unix:path=/run/user/1001/secret-bus via autolaunch",
            &["dbus_or_portal", "dbus_connect_or_autolaunch"][..],
            "secret-bus",
        ),
    ];
    for (raw, expected_classes, forbidden) in samples {
        let (summary, truncated) =
            sanitize_stderr_summary(raw.as_bytes(), false, &[], STDERR_DIAG_SUMMARY_LIMIT);
        assert!(!truncated);
        for class in expected_classes {
            assert!(
                summary.contains(class),
                "脱敏分类摘要应包含 {class}：{summary}"
            );
        }
        assert!(
            !summary.contains(forbidden),
            "脱敏分类摘要不得泄漏敏感片段 {forbidden}：{summary}"
        );
    }

    // 2. 验证 Linux 图形/D-Bus 环境布尔摘要仅含固定标签与布尔值。
    let env_summary = format_linux_graphics_env(LinuxGraphicsEnvFlags {
        display_set: EnvFlag::from_bool(true),
        wayland_set: EnvFlag::from_bool(false),
        dbus_addr_set: EnvFlag::from_bool(false),
        xdg_bus_sock: EnvFlag::from_bool(true),
        at_bridge_off: EnvFlag::from_bool(false),
        portal_env_set: EnvFlag::from_bool(false),
        webkit_dmabuf_off: EnvFlag::from_bool(true),
    });
    assert_eq!(
        env_summary,
        "display=true wayland=false dbus_addr=false xdg_bus_sock=true at_bridge_off=false portal_env=unset webkit_dmabuf_off=true"
    );

    // 3. 验证内核等待通道与子进程分类白名单过滤，拒绝任何路径/注入字符或自由进程名原文。
    assert_eq!(sanitize_wchan_token("do_sys_poll\n"), "do_sys_poll");
    assert_eq!(sanitize_wchan_token("0"), "running");
    assert_eq!(sanitize_wchan_token("   "), "running");
    assert_eq!(sanitize_wchan_token("/home/alice/secret"), "invalid");
    assert_eq!(sanitize_wchan_token("poll; rm -rf"), "invalid");
    assert_eq!(sanitize_wchan_token(&"a".repeat(64)), "invalid");

    let mut counts = LinuxWaitChildCounts::default();
    for comm in [
        "dbus-launch",
        "at-spi-bus-laun",
        "xdg-desktop-por",
        "WebKitWebProces",
        "auri",
        "private-secret-helper",
    ] {
        counts.record_comm(comm);
    }
    let wait_summary = format_linux_wait_summary(Some("do_sys_poll"), Some(6), counts);
    assert_eq!(
        wait_summary,
        "wchan=do_sys_poll threads=6 children=6(dbus=1,at_spi=1,portal=1,webkit=1,auri=1,other=1)"
    );
    assert!(!wait_summary.contains("private-secret-helper"));
    assert_eq!(
        format_linux_wait_summary(None, None, LinuxWaitChildCounts::default()),
        "wchan=unavailable threads=unknown children=0(dbus=0,at_spi=0,portal=0,webkit=0,auri=0,other=0)"
    );
}
