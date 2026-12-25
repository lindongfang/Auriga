//! `auri` —— Auriga 命令行控制与无头宿主入口。
//!
//! 严格仅提供管理与应急子命令（`daemon`、`status`、`stop`、`doctor` 等）；
//! 会话创建、提示词输入与审批等交互能力物理上不允许由 CLI 暴露（ADR-0004）。

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::host_paths::HostPaths;
use crate::{
    CLI_NAME, DEFAULT_CONFIG_FILE, HeadlessHost, HeadlessHostConfig, LocalAdminRpcError,
    backup::{self, RestoreIdentityMode},
    device_cli::{self, DeviceApproveRequest},
    execute_local_admin_rpc, execute_local_admin_rpc_detailed, format_cli_version,
    harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter},
    harness_guardrails::filter_detected_binary_path_in_env,
    keyvault_adapter::{
        build_keyvault_policy, is_keyring_available, map_key_protection_level,
        resolve_allow_linux_keyfile_fallback,
    },
    logging::{
        EffectiveLogLevelSummary, RotatingLogConfig, init_host_logging, redact_sensitive_text,
        resolve_log_filter_and_summary,
    },
    login_env::LoginEnvProvider,
    probe_harness::ProbeHarnessPort,
    remote_cli::{self, format_tls_mode},
    storage_ops::{
        collect_storage_stats_readonly, compact_offline_locked, load_storage_ops_config,
    },
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::keyvault::load_node_key_if_exists;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_platform::spawn_detached_daemon;
use auriga_protocol::{
    ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
    ContractErrorCategory, EmptyCommandParams, HarnessDoctorEntry, HelloFrame,
    HostBackupCreateParams, HostLogLevel, KeyProtectionLevel, RemoteEnableParams,
    RemotePairingCodeParams, RemotePeerRole, ServerFrame, StorageCompactColdParams,
    StorageCompactColdResult, StorageStatsResult,
};
use serde::Serialize;

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct CliOptions {
    data_dir: Option<PathBuf>,
    log_dir: Option<PathBuf>,
    workspace_dir: Option<PathBuf>,
    output: Option<PathBuf>,
    input: Option<PathBuf>,
    device_id: Option<String>,
    role: Option<String>,
    pubkey: Option<String>,
    request_id: Option<String>,
    listen: Option<String>,
    tls_cert: Option<PathBuf>,
    tls_key: Option<PathBuf>,
    ttl: Option<u32>,
    archived_days: Option<u32>,
    subagent_days: Option<u32>,
    advertise_url: Option<String>,
    foreground: bool,
    json: bool,
    allow_linux_keyfile_fallback: bool,
    allow_non_loopback: bool,
    probe_acp: bool,
    harness_bins: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CliAction {
    PrintVersion,
    PrintHelp,
    MissingCommand,
    DaemonStart(CliOptions),
    Probe(CliOptions),
    Status(CliOptions),
    Stop(CliOptions),
    Doctor(CliOptions),
    StorageStats(CliOptions),
    StorageCompact(CliOptions),
    BackupCreate(CliOptions),
    BackupVerify(CliOptions),
    BackupRestore(CliOptions),
    DeviceList(CliOptions),
    DevicePending(CliOptions),
    DeviceApprove(CliOptions),
    DeviceApprovePending(CliOptions),
    DeviceRevoke(CliOptions),
    RemoteStatus(CliOptions),
    RemoteEnable(CliOptions),
    RemoteDisable(CliOptions),
    RemotePairingCode(CliOptions),
    InvalidUsage(String),
    UnknownCommand(String),
    UnknownFlag(String),
}

fn parse_args<I, S>(args: I) -> CliAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    if raw.is_empty() {
        return CliAction::MissingCommand;
    }

    let mut opts = CliOptions::default();
    let mut positionals: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < raw.len() {
        let arg = &raw[i];
        match arg.as_str() {
            "-V" | "--version" => return CliAction::PrintVersion,
            "-h" | "--help" => return CliAction::PrintHelp,
            "--foreground" => opts.foreground = true,
            "--json" => opts.json = true,
            "--allow-linux-keyfile-fallback" => opts.allow_linux_keyfile_fallback = true,
            "--allow-non-loopback" => opts.allow_non_loopback = true,
            "--probe-acp" => opts.probe_acp = true,
            "--data-dir" | "--log-dir" | "--workspace-dir" | "--output" | "--input"
            | "--device-id" | "--role" | "--pubkey" | "--pubkey-b64" | "--request-id"
            | "--listen" | "--tls-cert" | "--tls-key" | "--ttl" | "--archived-days"
            | "--subagent-days" | "--advertise-url" | "--harness" => {
                i += 1;
                if let Err(msg) = parse_value_option(arg, raw.get(i), &mut opts) {
                    return CliAction::InvalidUsage(msg);
                }
            }
            s if s.starts_with('-') => return CliAction::UnknownFlag(s.to_owned()),
            s => positionals.push(s.to_owned()),
        }
        i += 1;
    }

    dispatch_positionals(&positionals, opts)
}

fn parse_value_option(
    flag: &str,
    val: Option<&String>,
    opts: &mut CliOptions,
) -> Result<(), String> {
    let Some(val) = val else {
        let label = match flag {
            "--pubkey-b64" => "--pubkey",
            other => other,
        };
        return Err(format!("{label} 缺少参数值"));
    };
    match flag {
        "--data-dir" => opts.data_dir = Some(PathBuf::from(val)),
        "--log-dir" => opts.log_dir = Some(PathBuf::from(val)),
        "--workspace-dir" => opts.workspace_dir = Some(PathBuf::from(val)),
        "--output" => opts.output = Some(PathBuf::from(val)),
        "--input" => opts.input = Some(PathBuf::from(val)),
        "--device-id" => opts.device_id = Some(val.clone()),
        "--role" => opts.role = Some(val.clone()),
        "--pubkey" | "--pubkey-b64" => opts.pubkey = Some(val.clone()),
        "--request-id" => opts.request_id = Some(val.clone()),
        "--listen" => opts.listen = Some(val.clone()),
        "--tls-cert" => opts.tls_cert = Some(PathBuf::from(val)),
        "--tls-key" => opts.tls_key = Some(PathBuf::from(val)),
        "--ttl" => {
            let Ok(parsed) = val.parse::<u32>() else {
                return Err(format!("--ttl '{val}' 不是有效的非负整数秒数"));
            };
            opts.ttl = Some(parsed);
        }
        "--archived-days" => {
            let Ok(parsed) = val.parse::<u32>() else {
                return Err(format!("--archived-days '{val}' 不是有效的非负整数天数"));
            };
            opts.archived_days = Some(parsed);
        }
        "--subagent-days" => {
            let Ok(parsed) = val.parse::<u32>() else {
                return Err(format!("--subagent-days '{val}' 不是有效的非负整数天数"));
            };
            opts.subagent_days = Some(parsed);
        }
        "--advertise-url" => opts.advertise_url = Some(val.clone()),
        "--harness" => opts.harness_bins.push(val.clone()),
        _ => {}
    }
    Ok(())
}

fn dispatch_positionals(positionals: &[String], opts: CliOptions) -> CliAction {
    let Some(first) = positionals.first() else {
        return CliAction::MissingCommand;
    };
    match first.as_str() {
        "version" => CliAction::PrintVersion,
        "help" => CliAction::PrintHelp,
        "status" => CliAction::Status(opts),
        "stop" => CliAction::Stop(opts),
        "doctor" => CliAction::Doctor(opts),
        "probe" => CliAction::Probe(opts),
        "daemon" => match positionals.get(1).map(String::as_str) {
            Some("start") => CliAction::DaemonStart(opts),
            Some("status") => CliAction::Status(opts),
            Some("stop") => CliAction::Stop(opts),
            Some(other) => CliAction::InvalidUsage(format!("未知 daemon 子命令 '{other}'")),
            None => CliAction::InvalidUsage(
                "daemon 缺少子命令（支持: start | status | stop）".to_owned(),
            ),
        },
        "backup" => match positionals.get(1).map(String::as_str) {
            Some("create") => {
                if opts.output.is_none() {
                    return CliAction::InvalidUsage(
                        "backup create 缺少必填参数 --output <PATH>".to_owned(),
                    );
                }
                CliAction::BackupCreate(opts)
            }
            Some("verify") => {
                if opts.input.is_none() {
                    return CliAction::InvalidUsage(
                        "backup verify 缺少必填参数 --input <PATH>".to_owned(),
                    );
                }
                CliAction::BackupVerify(opts)
            }
            Some("restore") => {
                if opts.input.is_none() {
                    return CliAction::InvalidUsage(
                        "backup restore 缺少必填参数 --input <PATH>".to_owned(),
                    );
                }
                CliAction::BackupRestore(opts)
            }
            Some(other) => CliAction::InvalidUsage(format!("未知 backup 子命令 '{other}'")),
            None => CliAction::InvalidUsage(
                "backup 缺少子命令（支持: create | verify | restore）".to_owned(),
            ),
        },
        "device" => dispatch_device_subcommand(positionals.get(1).map(String::as_str), opts),
        "remote" => dispatch_remote_subcommand(positionals.get(1).map(String::as_str), opts),
        "storage" => dispatch_storage_subcommand(positionals.get(1).map(String::as_str), opts),
        other => CliAction::UnknownCommand(other.to_owned()),
    }
}

fn dispatch_storage_subcommand(sub: Option<&str>, opts: CliOptions) -> CliAction {
    match sub {
        Some("stats") => CliAction::StorageStats(opts),
        Some("compact") => CliAction::StorageCompact(opts),
        Some(other) => CliAction::InvalidUsage(format!("未知 storage 子命令 '{other}'")),
        None => CliAction::InvalidUsage("storage 缺少子命令（支持: stats | compact）".to_owned()),
    }
}

fn dispatch_device_subcommand(sub: Option<&str>, opts: CliOptions) -> CliAction {
    match sub {
        Some("list") => CliAction::DeviceList(opts),
        Some("pending") => CliAction::DevicePending(opts),
        Some("approve") => {
            let has_manual = opts.device_id.is_some() || opts.pubkey.is_some();
            if opts.request_id.is_some() {
                if has_manual {
                    return CliAction::InvalidUsage(
                        "device approve 的 --request-id 模式与 --device-id/--pubkey 手动模式互斥，不能混用"
                            .to_owned(),
                    );
                }
                return CliAction::DeviceApprovePending(opts);
            }
            if opts.device_id.is_none() || opts.role.is_none() || opts.pubkey.is_none() {
                return CliAction::InvalidUsage(
                    "device approve 缺少必填参数（二选一：--request-id <ID> [--role <client|notifier>] 或 --device-id <ID> --role <client|notifier> --pubkey <SPKI_B64>）"
                        .to_owned(),
                );
            }
            CliAction::DeviceApprove(opts)
        }
        Some("revoke") => {
            if opts.device_id.is_none() {
                return CliAction::InvalidUsage(
                    "device revoke 缺少必填参数 --device-id <ID>".to_owned(),
                );
            }
            CliAction::DeviceRevoke(opts)
        }
        Some(other) => CliAction::InvalidUsage(format!("未知 device 子命令 '{other}'")),
        None => CliAction::InvalidUsage(
            "device 缺少子命令（支持: list | pending | approve | revoke）".to_owned(),
        ),
    }
}

fn dispatch_remote_subcommand(sub: Option<&str>, opts: CliOptions) -> CliAction {
    match sub {
        Some("status") => CliAction::RemoteStatus(opts),
        Some("enable") => {
            if opts.tls_cert.is_some() != opts.tls_key.is_some() {
                return CliAction::InvalidUsage(
                    "remote enable 自定义证书模式必须同时成对提供 --tls-cert <PATH> 与 --tls-key <PATH>"
                        .to_owned(),
                );
            }
            CliAction::RemoteEnable(opts)
        }
        Some("disable") => CliAction::RemoteDisable(opts),
        Some("pairing-code") => CliAction::RemotePairingCode(opts),
        Some(other) => CliAction::InvalidUsage(format!("未知 remote 子命令 '{other}'")),
        None => CliAction::InvalidUsage(
            "remote 缺少子命令（支持: status | enable | disable | pairing-code）".to_owned(),
        ),
    }
}

fn resolve_paths(opts: &CliOptions) -> Result<HostPaths, String> {
    match (&opts.data_dir, &opts.log_dir) {
        (Some(d), Some(l)) => HostPaths::from_data_dir(d, l),
        (Some(d), None) => HostPaths::from_data_dir(d, d.join("logs")),
        (None, Some(l)) => {
            let mut base = HostPaths::resolve_default()
                .map_err(|err| format!("解析默认数据目录失败：{err}"))?;
            #[cfg(windows)]
            {
                base.log_dir = auriga_platform::paths::absolute_directory(l)
                    .map_err(|err| format!("解析日志目录失败：{err}"))?;
            }
            #[cfg(not(windows))]
            base.log_dir.clone_from(l);
            return Ok(base);
        }
        (None, None) => HostPaths::resolve_default(),
    }
    .map_err(|err| format!("解析宿主目录失败：{err}"))
}

fn run_daemon_start(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };

    if opts.foreground {
        return run_daemon_foreground(paths, opts.allow_linux_keyfile_fallback);
    }
    run_daemon_detached(&paths, opts.allow_linux_keyfile_fallback)
}

#[cfg(all(not(test), feature = "test-support"))]
fn maybe_install_test_actor_order_observer()
-> Option<crate::domain::session_hub::PromptOrderObserverGuard> {
    use std::io::Write as _;
    let path = env::var_os("AURIGA_TEST_ACTOR_ORDER_LOG")?;
    if path.is_empty() {
        return None;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()?;
    let writer = std::sync::Mutex::new(file);
    Some(crate::domain::session_hub::install_prompt_order_observer(
        move |event| {
            let line = serde_json::json!({
                "actor_instance_id": event.actor_instance_id,
                "session_id": event.session_id,
                "prompt_recv_seq": event.prompt_recv_seq,
                "request_id": event.request_id,
                "client_id": event.client_id,
                "queued_before": event.queued_before,
                "queued_after": event.queued_after,
                "outcome": event.outcome,
                "run_id": event.run_id,
                "error_category": event.error_category,
            });
            if let Ok(mut guard) = writer.lock() {
                let _ = writeln!(guard, "{line}");
                let _ = guard.flush();
            }
        },
    ))
}

fn run_daemon_foreground(paths: HostPaths, cli_allow_linux_keyfile_fallback: bool) -> ExitCode {
    #[cfg(all(not(test), feature = "test-support"))]
    let _actor_order_guard = maybe_install_test_actor_order_observer();
    let log_writer = init_host_logging(RotatingLogConfig::for_dir(&paths.log_dir), true, None);
    let log_level_summary = log_writer.log_level_summary();
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{CLI_NAME}: 创建 Tokio 运行时失败：{err}");
            return ExitCode::from(1);
        }
    };

    rt.block_on(async move {
        let allow_fallback =
            resolve_allow_linux_keyfile_fallback(&paths.data_dir, cli_allow_linux_keyfile_fallback);
        let host = match HeadlessHostConfig::for_paths(paths).and_then(|mut cfg| {
            cfg.allow_linux_keyfile_fallback = allow_fallback;
            cfg.log_level_summary = log_level_summary;
            HeadlessHost::start(cfg)
        }) {
            Ok(h) => h,
            Err(err) => {
                eprintln!("{CLI_NAME}: {err}");
                return ExitCode::from(1);
            }
        };
        host.run_until_shutdown(wait_os_shutdown_signal()).await;
        ExitCode::SUCCESS
    })
}

const DEFAULT_PROBE_LISTEN_ADDR: &str = "127.0.0.1:0";
static PROBE_DIR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProbeReadyOutput {
    mode: &'static str,
    node_id: String,
    identity_fingerprint: String,
    remote_listen_addr: String,
    tls_spki_fingerprint: String,
    pairing_code: String,
    pairing_expires_at_ms: i64,
    local_owner_endpoint: String,
    data_dir: String,
    log_dir: String,
    workspace_dir: String,
    scenarios: [&'static str; 8],
}

fn seed_probe_sample_workspace(workspace_dir: &std::path::Path) -> Result<(), String> {
    use std::fmt::Write as _;
    let readme_path = workspace_dir.join("README.md");
    std::fs::write(
        &readme_path,
        "# Auriga Probe Sample Workspace\n\n本目录由 `auri probe` 在隔离临时工作区自动生成，用于联调验证文件检索、内联读取与大载荷分片。\n",
    )
    .map_err(|err| probe_io_failure("sample-file", &err))?;

    let src_dir = workspace_dir.join("src");
    std::fs::create_dir_all(&src_dir).map_err(|err| probe_io_failure("sample-dir", &err))?;
    let sample_rs_path = src_dir.join("probe_sample.rs");
    std::fs::write(
        &sample_rs_path,
        "pub fn probe_greeting(target: &str) -> String {\n    format!(\"Hello, {target} from Auriga probe workspace!\")\n}\n",
    )
    .map_err(|err| probe_io_failure("sample-file", &err))?;

    let docs_dir = workspace_dir.join("docs");
    std::fs::create_dir_all(&docs_dir).map_err(|err| probe_io_failure("sample-dir", &err))?;
    let large_path = docs_dir.join("probe_large.txt");
    // 构造严格超过 128 KiB 的多字节 UTF-8 确定性大文本，确保触发 contentBlobId 旁路与分片边界解码验证。
    let line =
        "Auriga 探针大文件样本行：验证工作区超过 128 KiB 走 Blob 分片且 UTF-8 边界无损拼接。\n";
    let mut large_buf = String::with_capacity(164 * 1024);
    for idx in 0..1900_u32 {
        let _ = write!(large_buf, "[{idx:04}] {line}");
    }
    std::fs::write(&large_path, large_buf).map_err(|err| probe_io_failure("sample-file", &err))?;
    Ok(())
}

fn probe_io_failure(stage: &str, err: &std::io::Error) -> String {
    let code = err
        .raw_os_error()
        .map_or_else(|| "unavailable".to_owned(), |n| n.to_string());
    format!(
        "探针目录操作失败 stage={stage} category={:?} os_error={code}",
        err.kind()
    )
}

#[cfg(windows)]
type ProbeRoot = auriga_platform::fs::controlled::Exclusive;
#[cfg(not(windows))]
type ProbeRoot = PathBuf;

#[cfg(windows)]
fn probe_root_failure(stage: &str, err: auriga_platform::fs::controlled::Fault) -> String {
    let code = err
        .code
        .map_or_else(|| "unavailable".to_owned(), |n| n.to_string());
    format!(
        "探针临时根操作失败 stage={stage} category={:?} os_error={code}",
        err.kind
    )
}

struct ProbeTempDirGuard {
    managed_root: Option<ProbeRoot>,
    paths: HostPaths,
    workspace_dir: PathBuf,
    isolation_namespace: String,
}

impl ProbeTempDirGuard {
    fn prepare(opts: &CliOptions) -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0_u128, |d| d.as_nanos());
        let seq = PROBE_DIR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let isolation_namespace = format!("auriga-probe-{pid}-{nanos}-{seq}");
        Self::prepare_in(opts, &env::temp_dir(), isolation_namespace)
    }

    fn prepare_in(
        opts: &CliOptions,
        temp: &Path,
        isolation_namespace: String,
    ) -> Result<Self, String> {
        let need_auto_base =
            opts.data_dir.is_none() || opts.log_dir.is_none() || opts.workspace_dir.is_none();
        #[cfg(windows)]
        let temp = if need_auto_base {
            auriga_platform::paths::absolute_directory(temp)
                .map_err(|err| format!("解析探针临时目录失败：{err}"))?
        } else {
            PathBuf::new()
        };
        let auto_base = temp.join(&isolation_namespace);
        let data_dir = opts
            .data_dir
            .clone()
            .unwrap_or_else(|| auto_base.join("data"));
        let log_dir = opts
            .log_dir
            .clone()
            .unwrap_or_else(|| auto_base.join("logs"));
        let workspace_dir = opts
            .workspace_dir
            .clone()
            .unwrap_or_else(|| auto_base.join("workspace"));
        #[cfg(windows)]
        let workspace_dir = auriga_platform::paths::absolute_directory(workspace_dir)
            .map_err(|err| format!("解析探针工作区失败：{err}"))?;
        let paths = HostPaths::from_data_dir(data_dir, log_dir)
            .map_err(|err| format!("解析隔离探针宿主目录失败：{err}"))?;
        let mut dirs = Self {
            managed_root: None,
            paths,
            workspace_dir,
            isolation_namespace,
        };
        if need_auto_base {
            #[cfg(windows)]
            let owned = auriga_platform::fs::controlled::Directory::root(&temp)
                .and_then(|parent| parent.exclusive(&dirs.isolation_namespace))
                .map_err(|err| probe_root_failure("create-root", err))?;
            #[cfg(not(windows))]
            let owned = {
                std::fs::create_dir(&auto_base)
                    .map_err(|err| probe_io_failure("create-root", &err))?;
                auto_base
            };
            dirs.managed_root = Some(owned);
        }
        if let Err(err) = dirs.prepare_workspace(opts.workspace_dir.is_none()) {
            return match dirs.cleanup() {
                Ok(()) => Err(err),
                Err(cleanup) => Err(format!("{err}；同时 {cleanup}")),
            };
        }
        Ok(dirs)
    }

    fn prepare_workspace(&self, seed: bool) -> Result<(), String> {
        std::fs::create_dir_all(&self.workspace_dir)
            .map_err(|err| probe_io_failure("workspace", &err))?;
        if seed {
            seed_probe_sample_workspace(&self.workspace_dir)?;
        }
        Ok(())
    }

    fn cleanup(&mut self) -> Result<(), String> {
        let Some(root) = self.managed_root.take() else {
            return Ok(());
        };
        #[cfg(windows)]
        {
            use auriga_platform::fs::controlled::{Budget, Selection};

            let mut budget = Budget::single_attempt();
            let report = root.sweep(&mut budget, |_, _, dir| {
                if dir {
                    Selection::RemoveTree
                } else {
                    Selection::RemoveFile
                }
            });
            if let Some(err) = report.samples.first() {
                return Err(probe_root_failure("cleanup", *err));
            }
            if report.incomplete != 0 || report.unknown_total {
                return Err("探针临时根清理不完整 stage=cleanup".to_owned());
            }
            root.remove_with_budget(&budget)
                .map_err(|err| probe_root_failure("cleanup", err))
        }
        #[cfg(not(windows))]
        std::fs::remove_dir_all(root).map_err(|err| probe_io_failure("cleanup", &err))
    }
}

impl Drop for ProbeTempDirGuard {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

fn validate_probe_listen_addr(
    raw: Option<&str>,
    allow_non_loopback: bool,
) -> Result<String, String> {
    let trimmed = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PROBE_LISTEN_ADDR);
    if allow_non_loopback {
        return Ok(trimmed.to_owned());
    }
    if let Ok(sock) = trimmed.parse::<std::net::SocketAddr>() {
        if sock.ip().is_loopback() {
            return Ok(trimmed.to_owned());
        }
        return Err(format!(
            "默认禁止绑定非回环监听地址 `{trimmed}`；请改用 `127.0.0.1:0`/`[::1]:0`，或显式传入 --allow-non-loopback"
        ));
    }
    let host_part = trimmed
        .rsplit_once(':')
        .map(|(host, _port)| host.trim_start_matches('[').trim_end_matches(']'));
    if matches!(host_part, Some(host) if host.eq_ignore_ascii_case("localhost")) {
        return Ok(trimmed.to_owned());
    }
    Err(format!(
        "无法确认 `{trimmed}` 为本机回环地址，出于安全隔离默认拒绝绑定；请使用 `127.0.0.1:0` 或显式传入 --allow-non-loopback"
    ))
}

async fn send_in_process_probe_command(
    tx: &tokio::sync::mpsc::Sender<ClientFrame>,
    rx: &mut tokio::sync::mpsc::Receiver<ServerFrame>,
    req_id: &str,
    command: CommandPayload,
) -> Result<CommandResponse, String> {
    tx.send(ClientFrame::Command {
        request_id: req_id.to_owned(),
        command,
    })
    .await
    .map_err(|_| format!("向控制面发送探针初始化指令 `{req_id}` 失败"))?;

    while let Some(frame) = rx.recv().await {
        if let ServerFrame::CommandResult {
            request_id,
            outcome,
        } = frame
            && request_id == req_id
        {
            return match outcome {
                CommandOutcome::Ok { response } => Ok(response),
                CommandOutcome::Err { category, message } => Err(format!(
                    "探针初始化指令 `{req_id}` 被拒绝 ({category:?}): {message}"
                )),
            };
        }
    }
    Err(format!("等待探针初始化指令 `{req_id}` 响应时连接提前关闭"))
}

async fn probe_bootstrap_remote_gateway(
    host: &HeadlessHost,
    listen_addr: String,
    ttl: Option<u32>,
    advertise_url: Option<String>,
) -> Result<(String, String, String, i64), String> {
    let (tx, mut rx) = host.open_in_process_channel();
    tx.send(ClientFrame::Hello {
        hello: HelloFrame::current(ClientKind::LocalWorkbench),
        device_assertion: None,
    })
    .await
    .map_err(|_| "探针进程内握手发送 Hello 失败".to_owned())?;
    match rx.recv().await {
        Some(ServerFrame::Welcome { .. }) => {}
        other => {
            return Err(format!("探针进程内握手未收到 Welcome，实际收到：{other:?}"));
        }
    }

    let enable_resp = send_in_process_probe_command(
        &tx,
        &mut rx,
        "probe-init-remote-enable",
        CommandPayload::RemoteEnable(RemoteEnableParams {
            listen_addr: Some(listen_addr),
            tls_cert_pem_path: None,
            tls_key_pem_path: None,
        }),
    )
    .await?;
    let CommandResponse::RemoteEnable(status) = enable_resp else {
        return Err("probe-init-remote-enable 返回响应类型不匹配".to_owned());
    };
    let remote_listen_addr = status
        .listen_addr
        .ok_or_else(|| "探针启用远程网关后未返回 listenAddr".to_owned())?;

    let pairing_resp = send_in_process_probe_command(
        &tx,
        &mut rx,
        "probe-init-pairing-code",
        CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url,
            ttl_seconds: ttl,
        }),
    )
    .await?;
    let CommandResponse::RemotePairingCode(pairing) = pairing_resp else {
        return Err("probe-init-pairing-code 返回响应类型不匹配".to_owned());
    };
    drop(tx);
    drop(rx);
    Ok((
        remote_listen_addr,
        pairing.tls_spki_fingerprint,
        pairing.pairing_code,
        pairing.expires_at_ms,
    ))
}

fn run_probe(opts: &CliOptions) -> ExitCode {
    let listen_addr =
        match validate_probe_listen_addr(opts.listen.as_deref(), opts.allow_non_loopback) {
            Ok(addr) => addr,
            Err(msg) => {
                eprintln!("{CLI_NAME}: {msg}");
                return ExitCode::from(2);
            }
        };

    let mut dirs = match ProbeTempDirGuard::prepare(opts) {
        Ok(d) => d,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };

    let log_writer =
        init_host_logging(RotatingLogConfig::for_dir(&dirs.paths.log_dir), false, None);
    let log_level_summary = log_writer.log_level_summary();
    let result = run_probe_runtime(
        &dirs,
        listen_addr,
        opts.ttl,
        opts.advertise_url.clone(),
        log_level_summary,
    );
    log_writer.close_and_disable();

    let cleanup_res = dirs.cleanup();
    match (result, cleanup_res) {
        (Ok(()), Ok(())) => ExitCode::SUCCESS,
        (Err(err), Ok(())) => {
            eprintln!("{CLI_NAME}: {err}");
            ExitCode::from(1)
        }
        (Ok(()), Err(clean_err)) => {
            eprintln!("{CLI_NAME}: {clean_err}");
            ExitCode::from(1)
        }
        (Err(err), Err(clean_err)) => {
            eprintln!("{CLI_NAME}: {err}；同时 {clean_err}");
            ExitCode::from(1)
        }
    }
}

fn run_probe_runtime(
    dirs: &ProbeTempDirGuard,
    listen_addr: String,
    ttl: Option<u32>,
    advertise_url: Option<String>,
    log_level_summary: EffectiveLogLevelSummary,
) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("创建 Tokio 运行时失败：{err}"))?;

    let paths = dirs.paths.clone();
    let workspace_dir = dirs.workspace_dir.clone();
    let isolation_ns = dirs.isolation_namespace.clone();
    rt.block_on(async move {
        let local_endpoint = LocalOwnerEndpoint::for_data_dir(&paths.data_dir)
            .map_err(|err| format!("计算本机探针通道端点失败：{err}"))?;
        let mut cfg = HeadlessHostConfig::for_paths(paths.clone())
            .map_err(|err| format!("初始化探针宿主配置失败：{err}"))?;
        cfg.keyvault_prefer_hardware = false;
        cfg.allow_linux_keyfile_fallback = true;
        cfg.keyvault_isolated_namespace = Some(isolation_ns);
        cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        )));
        cfg.probe_harness = Some(Arc::new(ProbeHarnessPort::new()));
        cfg.log_level_summary = log_level_summary;

        let host = HeadlessHost::start(cfg).map_err(|err| format!("启动探针宿主失败：{err}"))?;
        let bootstrap =
            probe_bootstrap_remote_gateway(&host, listen_addr, ttl, advertise_url).await;
        let (remote_listen_addr, tls_spki_fingerprint, pairing_code, pairing_expires_at_ms) =
            match bootstrap {
                Ok(v) => v,
                Err(err) => {
                    host.shutdown().await;
                    return Err(err);
                }
            };

        let ready = ProbeReadyOutput {
            mode: "probe",
            node_id: host.node_id().to_owned(),
            identity_fingerprint: host.identity_fingerprint().to_owned(),
            remote_listen_addr,
            tls_spki_fingerprint,
            pairing_code,
            pairing_expires_at_ms,
            local_owner_endpoint: local_endpoint.as_display_path(),
            data_dir: paths.data_dir.display().to_string(),
            log_dir: paths.log_dir.display().to_string(),
            workspace_dir: workspace_dir.display().to_string(),
            scenarios: [
                "standard",
                "subagent_approval",
                "fail",
                "lag",
                "external_sessions",
                "plan_checklist",
                "elicitation",
                "workspace_fs",
            ],
        };
        let ready_line = serde_json::to_string(&ready)
            .map_err(|err| format!("序列化探针就绪 JSON 失败：{err}"))?;
        println!("{ready_line}");
        let _ = std::io::Write::flush(&mut std::io::stdout());

        host.run_until_shutdown(wait_os_shutdown_signal()).await;
        Ok(())
    })
}

async fn wait_os_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            () = async {
                if let Some(s) = sigterm.as_mut() {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn run_daemon_detached(paths: &HostPaths, cli_allow_linux_keyfile_fallback: bool) -> ExitCode {
    let Ok(endpoint) = LocalOwnerEndpoint::for_data_dir(&paths.data_dir) else {
        eprintln!("{CLI_NAME}: 无法计算本机通道端点");
        return ExitCode::from(1);
    };
    if let Ok(CommandResponse::HostStatus(snap)) = execute_local_admin_rpc(
        &endpoint,
        CommandPayload::HostStatus(EmptyCommandParams {}),
        Duration::from_millis(500),
    ) {
        println!(
            "{CLI_NAME}: 宿主已在运行中 (node={}, active_sessions={})",
            snap.node_id, snap.active_sessions
        );
        return ExitCode::SUCCESS;
    }

    let Ok(exe) = env::current_exe() else {
        eprintln!("{CLI_NAME}: 无法获取当前可执行文件路径");
        return ExitCode::from(1);
    };
    let mut args: Vec<OsString> = vec![
        OsString::from("daemon"),
        OsString::from("start"),
        OsString::from("--foreground"),
        OsString::from("--data-dir"),
        paths.data_dir.as_os_str().to_os_string(),
        OsString::from("--log-dir"),
        paths.log_dir.as_os_str().to_os_string(),
    ];
    if cli_allow_linux_keyfile_fallback {
        args.push(OsString::from("--allow-linux-keyfile-fallback"));
    }
    let mut child = match spawn_detached_daemon(&exe, &args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{CLI_NAME}: 后台分离启动宿主失败：{err}");
            return ExitCode::from(1);
        }
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                eprintln!("{CLI_NAME}: 后台守护进程启动后提前退出 (status={status})");
                return ExitCode::from(1);
            }
            Ok(None) => {}
            Err(err) => {
                eprintln!("{CLI_NAME}: 检查后台守护进程状态失败：{err}");
                return ExitCode::from(1);
            }
        }
        if let Ok(CommandResponse::HostStatus(snap)) = execute_local_admin_rpc(
            &endpoint,
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_millis(250),
        ) {
            println!(
                "{CLI_NAME}: 后台守护已就绪 (node={}, active_sessions={})",
                snap.node_id, snap.active_sessions
            );
            return ExitCode::SUCCESS;
        }
        if Instant::now() >= deadline {
            eprintln!("{CLI_NAME}: 等待后台守护就绪超时（5s）");
            return ExitCode::from(1);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn run_status(opts: &CliOptions) -> ExitCode {
    let endpoint = match resolve_paths(opts)
        .and_then(|p| LocalOwnerEndpoint::for_data_dir(&p.data_dir).map_err(|e| e.to_string()))
    {
        Ok(ep) => ep,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match execute_local_admin_rpc(
        &endpoint,
        CommandPayload::HostStatus(EmptyCommandParams {}),
        Duration::from_secs(3),
    ) {
        Ok(CommandResponse::HostStatus(snap)) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&snap) {
                    println!("{text}");
                }
            } else {
                let log_level_elevated =
                    snap.log_level_elevated || snap.effective_log_level.is_elevated();
                println!(
                    "nodeId={} version={} protocol={} activeSessions={} remoteGateway={} logLevel={} logLevelElevated={}",
                    snap.node_id,
                    snap.product_version,
                    snap.protocol_version,
                    snap.active_sessions,
                    snap.remote_gateway_enabled,
                    snap.effective_log_level.as_str(),
                    log_level_elevated
                );
                if log_level_elevated {
                    println!(
                        "warning: 宿主当前日志级别已调高至 {}（高于默认 info），可能记录更多运行细节并增加磁盘写入，排障完成后请恢复默认级别并重启宿主。",
                        snap.effective_log_level.as_str()
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Ok(other) => {
            eprintln!("{CLI_NAME}: 非预期状态响应：{other:?}");
            ExitCode::from(1)
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: 查询宿主状态失败：{msg}");
            ExitCode::from(1)
        }
    }
}

fn run_stop(opts: &CliOptions) -> ExitCode {
    let endpoint = match resolve_paths(opts)
        .and_then(|p| LocalOwnerEndpoint::for_data_dir(&p.data_dir).map_err(|e| e.to_string()))
    {
        Ok(ep) => ep,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match execute_local_admin_rpc(
        &endpoint,
        CommandPayload::HostShutdown(EmptyCommandParams {}),
        Duration::from_secs(3),
    ) {
        Ok(CommandResponse::HostShutdown(ack)) if ack.accepted => {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if LocalOwnerStream::connect(&endpoint).is_err() {
                    println!("{CLI_NAME}: 宿主已确定性停机");
                    return ExitCode::SUCCESS;
                }
                thread::sleep(Duration::from_millis(25));
            }
            println!("{CLI_NAME}: 已提交停机指令");
            ExitCode::SUCCESS
        }
        Ok(other) => {
            eprintln!("{CLI_NAME}: 停机响应异常：{other:?}");
            ExitCode::from(1)
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: 请求宿主停机失败：{msg}");
            ExitCode::from(1)
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HarnessProbeJson {
    found: bool,
    path: Option<String>,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DoctorReportJson {
    os: &'static str,
    arch: &'static str,
    data_dir_ok: bool,
    data_dir: String,
    log_dir: String,
    lock_active: bool,
    local_endpoint: String,
    path_entries_count: usize,
    keyring_available: bool,
    key_protection: KeyProtectionLevel,
    key_degraded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    identity_fingerprint: Option<String>,
    trust_tampered_count: u32,
    effective_log_level: HostLogLevel,
    log_level_elevated: bool,
    harness_probes: BTreeMap<String, HarnessProbeJson>,
    harnesses: Vec<HarnessDoctorEntry>,
    storage: StorageStatsResult,
}

struct DoctorStatusProbe {
    lock_active: bool,
    keyring_available: bool,
    key_protection: KeyProtectionLevel,
    key_degraded: bool,
    identity_fingerprint: Option<String>,
    trust_tampered_count: u32,
    online_log_level: Option<(HostLogLevel, bool)>,
    online_harnesses: Option<Vec<HarnessDoctorEntry>>,
    storage: StorageStatsResult,
}

fn probe_doctor_status(
    paths: &HostPaths,
    cli_allow_linux_keyfile_fallback: bool,
) -> Result<DoctorStatusProbe, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(&paths.data_dir)
        .map_err(|_| "无法计算本机通道端点".to_owned())?;
    let online_doctor = match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::HostDoctor(EmptyCommandParams {}),
        Duration::from_secs(3),
    ) {
        Ok(CommandResponse::HostDoctor(summary)) => Some(summary),
        Ok(_) => return Err("收到非预期宿主诊断响应".to_owned()),
        Err(LocalAdminRpcError::Command(message)) => return Err(redact_sensitive_text(&message)),
        Err(LocalAdminRpcError::Connect(_)) => None,
    };

    if let Some(online) = online_doctor {
        let storage = match execute_local_admin_rpc(
            &endpoint,
            CommandPayload::StorageStats(EmptyCommandParams {}),
            Duration::from_secs(5),
        ) {
            Ok(CommandResponse::StorageStats(stats)) => stats,
            _ => StorageStatsResult::default(),
        };
        return Ok(DoctorStatusProbe {
            lock_active: true,
            keyring_available: online.keyring_available,
            key_protection: online.key_protection,
            key_degraded: online.key_degraded,
            identity_fingerprint: online.identity_fingerprint,
            trust_tampered_count: online.trust_tampered_count,
            online_log_level: Some((
                online.effective_log_level,
                online.log_level_elevated || online.effective_log_level.is_elevated(),
            )),
            online_harnesses: Some(online.harnesses),
            storage,
        });
    }

    let storage_policy = load_storage_ops_config(&paths.data_dir);
    let storage = collect_storage_stats_readonly(paths, &storage_policy).unwrap_or_default();

    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, cli_allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    Ok(match load_node_key_if_exists(&policy) {
        Ok(Some(key)) => {
            let level = map_key_protection_level(key.metadata().protection_level);
            let tampered = device_cli::inspect_offline_trust_tampered_count(&paths.data_dir, &key)
                .unwrap_or(0);
            DoctorStatusProbe {
                lock_active: false,
                keyring_available: is_keyring_available(level),
                key_protection: level,
                key_degraded: matches!(level, KeyProtectionLevel::DegradedKeyFile),
                identity_fingerprint: Some(key.metadata().fingerprint_sha256.clone()),
                trust_tampered_count: tampered,
                online_log_level: None,
                online_harnesses: None,
                storage,
            }
        }
        _ => DoctorStatusProbe {
            lock_active: false,
            keyring_available: false,
            key_protection: KeyProtectionLevel::Unknown,
            key_degraded: false,
            identity_fingerprint: None,
            trust_tampered_count: 0,
            online_log_level: None,
            online_harnesses: None,
            storage,
        },
    })
}

fn resolve_doctor_harnesses(
    adapter: &HostHarnessAdapter,
    online_harnesses: Option<Vec<HarnessDoctorEntry>>,
    probe_acp: bool,
) -> Result<Vec<HarnessDoctorEntry>, ContractErrorCategory> {
    if !probe_acp && let Some(online) = online_harnesses {
        return Ok(online);
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;

    if let Some(online) = online_harnesses {
        for entry in online {
            if adapter.inspect_driver_track(&entry.harness_id)? != entry.capabilities.driver_track {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
        }
    }
    // 显式探测在 CLI 进程执行，报告同一进程解析的路径、能力和探测结果。
    #[cfg(windows)]
    if probe_acp {
        return rt.block_on(adapter.inspect_doctor_entries_with(true, |error| {
            write_doctor_probe_failure(std::io::stderr().lock(), error);
        }));
    }
    rt.block_on(adapter.inspect_harness_doctor_entries(probe_acp))
}

#[cfg(windows)]
fn write_doctor_probe_failure(
    mut output: impl std::io::Write,
    error: auriga_harness_api::DriverError,
) {
    use auriga_harness_api::{DriverError, LaunchFault};
    let (stage, code) = match error {
        DriverError::Launch(LaunchFault::Directory(fault)) => {
            (format!("{:?}", fault.stage), fault.code)
        }
        DriverError::Launch(LaunchFault::SpawnFailed { code }) => ("SpawnFailed".to_owned(), code),
        _ => return,
    };
    let suffix = code.map_or_else(String::new, |n| format!(" os_error={n}"));
    let _ = writeln!(
        output,
        "{CLI_NAME}: acp_capability_probe_failed stage={stage}{suffix}"
    );
}

fn run_doctor(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    // 先检查本地驱动目录，避免在诊断及存储探测时使用部分装配的结果。
    let env_snap = LoginEnvSnapshot::from_filtered_map(env::vars().collect());
    let adapter = match HarnessRegistryConfig::from_env().and_then(|commands| {
        HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            commands,
            env_snap.clone(),
            Duration::from_secs(5),
        )
    }) {
        Ok(adapter) => match adapter.with_data_dir(&paths.data_dir) {
            Ok(adapter) => adapter,
            Err(err) => {
                eprintln!("{CLI_NAME}: {err}");
                return ExitCode::FAILURE;
            }
        },
        Err(err) => {
            eprintln!("{CLI_NAME}: 驱动目录装配失败：{err}");
            return ExitCode::FAILURE;
        }
    };
    let endpoint_str = LocalOwnerEndpoint::for_data_dir(&paths.data_dir)
        .map_or_else(|_| String::new(), |ep| ep.as_display_path());
    let DoctorStatusProbe {
        lock_active,
        keyring_available,
        key_protection,
        key_degraded,
        identity_fingerprint,
        trust_tampered_count,
        online_log_level,
        online_harnesses,
        storage,
    } = match probe_doctor_status(&paths, opts.allow_linux_keyfile_fallback) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{CLI_NAME}: 查询宿主诊断失败：{error}");
            return ExitCode::FAILURE;
        }
    };
    let (effective_log_level, log_level_elevated) =
        if let Some((level, elevated)) = online_log_level {
            (level, elevated || level.is_elevated())
        } else {
            let summary = resolve_log_filter_and_summary(None).1;
            (summary.effective_log_level, summary.log_level_elevated)
        };

    let harnesses = match resolve_doctor_harnesses(&adapter, online_harnesses, opts.probe_acp) {
        Ok(harnesses) => harnesses,
        Err(category) => {
            eprintln!("{CLI_NAME}: Harness 诊断失败（{category:?}）");
            return ExitCode::FAILURE;
        }
    };
    let target_bins: Vec<&str> = if opts.harness_bins.is_empty() {
        harnesses
            .iter()
            .map(|entry| entry.harness_id.as_str())
            .collect()
    } else {
        opts.harness_bins.iter().map(String::as_str).collect()
    };
    let (path_entries_count, harness_probes) = doctor_path_probes(&env_snap, &target_bins);

    let report = DoctorReportJson {
        os: env::consts::OS,
        arch: env::consts::ARCH,
        data_dir_ok: paths.data_dir.is_dir(),
        data_dir: paths.data_dir.to_string_lossy().into_owned(),
        log_dir: paths.log_dir.to_string_lossy().into_owned(),
        lock_active,
        local_endpoint: endpoint_str,
        path_entries_count,
        keyring_available,
        key_protection,
        key_degraded,
        identity_fingerprint,
        trust_tampered_count,
        effective_log_level,
        log_level_elevated,
        harness_probes,
        harnesses,
        storage,
    };

    if opts.json {
        if let Ok(json_text) = serde_json::to_string_pretty(&report) {
            println!("{json_text}");
        }
    } else {
        print_doctor_report_text(&report);
    }
    ExitCode::SUCCESS
}

fn doctor_path_probes(
    env: &LoginEnvSnapshot,
    bins: &[&str],
) -> (usize, BTreeMap<String, HarnessProbeJson>) {
    let probe = env.probe_paths(bins);
    let harnesses = probe
        .binaries
        .into_iter()
        .map(|(bin, candidate)| {
            let path = filter_detected_binary_path_in_env(candidate, env);
            (
                bin,
                HarnessProbeJson {
                    found: path.is_some(),
                    path: path.map(|p| p.to_string_lossy().into_owned()),
                },
            )
        })
        .collect();
    (probe.path_entries.len(), harnesses)
}

fn print_doctor_report_text(report: &DoctorReportJson) {
    println!(
        "os={} arch={} dataDirOk={} lockActive={} keyringAvailable={} keyProtection={:?} keyDegraded={} tamperedCount={} logLevel={} logLevelElevated={} endpoint={} pathEntries={} storageManagedBytes={} diskAvailableBytes={} softWarnings={}",
        report.os,
        report.arch,
        report.data_dir_ok,
        report.lock_active,
        report.keyring_available,
        report.key_protection,
        report.key_degraded,
        report.trust_tampered_count,
        report.effective_log_level.as_str(),
        report.log_level_elevated,
        report.local_endpoint,
        report.path_entries_count,
        report.storage.auriga_managed_total_bytes,
        report
            .storage
            .disk_available_bytes
            .map_or_else(|| "none".to_owned(), |v| v.to_string()),
        report.storage.soft_warnings.len()
    );
    if report.log_level_elevated {
        println!(
            "warning: 当前日志级别已调高至 {}（高于默认 info），可能记录更多运行细节并增加磁盘写入。",
            report.effective_log_level.as_str()
        );
    }
    for item in &report.harnesses {
        println!(
            "harness={} enabled={} binaryFound={} acpProbeOk={}",
            item.harness_id,
            item.enabled,
            item.binary_found,
            item.acp_probe_ok
                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
        );
    }
    for w in &report.storage.soft_warnings {
        println!("softWarning[{:?}]: {}", w.kind, w.message);
    }
}

fn print_storage_stats_text(res: &StorageStatsResult) {
    println!(
        "managedTotalBytes={} controlDbBytes={} transcriptDbBytes={} transcriptWalBytes={} transcriptUsedBytes={} transcriptFreelistBytes={} transcriptFreelistPages={} subagentEventsBytes={} subagentShareBps={} blobsTotalBytes={} diskAvailableBytes={} eligibleArchived={} eligibleSubagents={} alreadyCompacted={} autoCompactEnabled={}",
        res.auriga_managed_total_bytes,
        res.control_db_bytes,
        res.transcript_db_bytes,
        res.transcript_wal_bytes,
        res.transcript_used_bytes,
        res.transcript_freelist_bytes,
        res.transcript_freelist_pages,
        res.subagent_events_bytes,
        res.subagent_share_bps,
        res.blobs_total_bytes,
        res.disk_available_bytes
            .map_or_else(|| "none".to_owned(), |v| v.to_string()),
        res.eligible_archived_sessions,
        res.eligible_settled_subagents,
        res.already_compacted_items,
        res.auto_compact_enabled
    );
    for native in &res.native_harness_dirs {
        println!(
            "nativeHarness[{}] path={} bytes={} files={} truncated={}",
            native.harness_id,
            native.display_path.as_deref().unwrap_or("-"),
            native.byte_len,
            native.file_count,
            native.truncated
        );
    }
    for w in &res.soft_warnings {
        println!("softWarning[{:?}]: {}", w.kind, w.message);
    }
}

fn run_storage_stats(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let Ok(endpoint) = LocalOwnerEndpoint::for_data_dir(&paths.data_dir) else {
        eprintln!("{CLI_NAME}: 无法计算本机通道端点");
        return ExitCode::from(1);
    };

    let result = match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::StorageStats(EmptyCommandParams {}),
        Duration::from_secs(10),
    ) {
        Ok(CommandResponse::StorageStats(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期存储账单响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(_)) => {
            let policy = load_storage_ops_config(&paths.data_dir);
            collect_storage_stats_readonly(&paths, &policy)
        }
    };

    match result {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                print_storage_stats_text(&res);
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn print_storage_compact_text(res: &StorageCompactColdResult) {
    println!(
        "compactedItems={} compactedSessions={} compactedSubagents={} freedLogicalBytes={} freedBlobBytes={} freedBlobFiles={} skippedActiveSessions={} vacuumReclaimedPages={}",
        res.compacted_items,
        res.compacted_sessions,
        res.compacted_subagents,
        res.freed_logical_bytes,
        res.freed_blob_bytes,
        res.freed_blob_files,
        res.skipped_active_sessions,
        res.vacuum_reclaimed_pages
    );
}

fn run_storage_compact(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let Ok(endpoint) = LocalOwnerEndpoint::for_data_dir(&paths.data_dir) else {
        eprintln!("{CLI_NAME}: 无法计算本机通道端点");
        return ExitCode::from(1);
    };
    let params = StorageCompactColdParams {
        archived_min_age_days: opts.archived_days,
        subagent_min_age_days: opts.subagent_days,
    };

    let result = match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::StorageCompactCold(params),
        Duration::from_secs(30),
    ) {
        Ok(CommandResponse::StorageCompactCold(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期冷态瘦身响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(_)) => compact_offline_locked(&paths, params),
    };

    match result {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                print_storage_compact_text(&res);
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

/// 在线备份前将普通相对路径按调用者工作目录归一化，同时保留 `~`、控制字符与目录等非法特征交由控制面拦截。
fn lexically_normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::RootDir) => {}
                _ => normalized.push(component.as_os_str()),
            },
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

fn resolve_online_backup_output_path(output_path: &Path, base_dir: Option<&Path>) -> String {
    let raw = output_path.to_string_lossy();
    if raw.chars().any(char::is_control) {
        return raw.into_owned();
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('~')
        || trimmed.ends_with('/')
        || trimmed.ends_with('\\')
        || trimmed == "."
        || trimmed == ".."
    {
        return trimmed.to_owned();
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        return trimmed.to_owned();
    }
    if let Some(base) = base_dir.filter(|dir| dir.is_absolute()) {
        return lexically_normalize_path(&base.join(candidate))
            .to_string_lossy()
            .into_owned();
    }
    trimmed.to_owned()
}

fn run_backup_create(opts: &CliOptions) -> ExitCode {
    let Some(output_path) = opts.output.as_ref() else {
        eprintln!("{CLI_NAME}: 缺少 --output 参数");
        return ExitCode::from(2);
    };
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let Ok(endpoint) = LocalOwnerEndpoint::for_data_dir(&paths.data_dir) else {
        eprintln!("{CLI_NAME}: 无法计算本机通道端点");
        return ExitCode::from(1);
    };
    let cwd = env::current_dir().ok();
    let out_str = resolve_online_backup_output_path(output_path, cwd.as_deref());
    let result = match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::HostBackupCreate(HostBackupCreateParams {
            output_path: out_str,
        }),
        Duration::from_secs(15),
    ) {
        Ok(CommandResponse::HostBackupCreate(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期备份响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(msg),
        Err(LocalAdminRpcError::Connect(_)) => {
            backup::create_offline_backup(&paths.data_dir, output_path)
        }
    };
    match result {
        Ok(res) => {
            if opts.json {
                if let Ok(json_text) = serde_json::to_string_pretty(&res) {
                    println!("{json_text}");
                }
            } else {
                println!(
                    "backup_created path={} node_id={} schema=v{} sha256={} bytes={}",
                    res.output_path,
                    res.node_id,
                    res.control_schema_version,
                    res.control_db_sha256,
                    res.byte_len
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_backup_verify(opts: &CliOptions) -> ExitCode {
    let Some(input_path) = opts.input.as_ref() else {
        eprintln!("{CLI_NAME}: 缺少 --input 参数");
        return ExitCode::from(2);
    };
    match backup::verify_backup(input_path) {
        Ok(verified) => {
            if opts.json {
                if let Ok(json_text) = serde_json::to_string_pretty(&verified.manifest) {
                    println!("{json_text}");
                }
            } else {
                println!(
                    "backup_verified node_id={} schema=v{} excludes_transcript={} payload_bytes={}",
                    verified.manifest.node_id,
                    verified.manifest.control_schema_version,
                    verified.manifest.excludes_transcript_db,
                    verified.payload_byte_len
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_backup_restore(opts: &CliOptions) -> ExitCode {
    let Some(input_path) = opts.input.as_ref() else {
        eprintln!("{CLI_NAME}: 缺少 --input 参数");
        return ExitCode::from(2);
    };
    let is_tty = std::io::stdin().is_terminal();
    if !is_tty {
        eprintln!(
            "{CLI_NAME}: 安全拒启：auri backup restore 必须在交互式终端（TTY）运行并由本人键入 RESTORE 确认"
        );
        return ExitCode::from(1);
    }
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, opts.allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    match backup::restore_backup_with_policy(&paths.data_dir, input_path, is_tty, &policy) {
        Ok(outcome) => {
            let mode_str = match outcome.mode {
                RestoreIdentityMode::SameMachinePreserved => "same_machine_preserved",
                RestoreIdentityMode::CrossMachineRotated => "cross_machine_rotated",
            };
            println!(
                "backup_restored mode={mode_str} node_id={} paired_devices={}",
                outcome.node_id, outcome.paired_devices_count
            );
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn format_role(role: RemotePeerRole) -> &'static str {
    match role {
        RemotePeerRole::Client => "client",
        RemotePeerRole::Notifier => "notifier",
        RemotePeerRole::Unknown => "unknown",
    }
}

fn run_device_list(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, opts.allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    match device_cli::list_devices(&paths.data_dir, &policy) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "paired_devices count={} tampered_record_count={}",
                    res.devices.len(),
                    res.tampered_record_count
                );
                for dev in res.devices {
                    match dev.role {
                        RemotePeerRole::Client => {
                            let configured = dev.push_target_configured.unwrap_or(false);
                            let notifier = dev.push_binding_notifier_id.as_deref().unwrap_or("-");
                            println!(
                                "device_id={} role={} auth_generation={} revoked={} fingerprint={} push_target_configured={} push_binding_notifier={}",
                                dev.device_id,
                                format_role(dev.role),
                                dev.auth_generation,
                                dev.revoked,
                                dev.public_key_fingerprint.as_deref().unwrap_or("-"),
                                configured,
                                notifier,
                            );
                        }
                        RemotePeerRole::Notifier => {
                            let bound_count = dev.bound_push_target_count.unwrap_or(0);
                            println!(
                                "device_id={} role={} auth_generation={} revoked={} fingerprint={} bound_push_target_count={}",
                                dev.device_id,
                                format_role(dev.role),
                                dev.auth_generation,
                                dev.revoked,
                                dev.public_key_fingerprint.as_deref().unwrap_or("-"),
                                bound_count,
                            );
                        }
                        RemotePeerRole::Unknown => {
                            println!(
                                "device_id={} role={} auth_generation={} revoked={} fingerprint={}",
                                dev.device_id,
                                format_role(dev.role),
                                dev.auth_generation,
                                dev.revoked,
                                dev.public_key_fingerprint.as_deref().unwrap_or("-")
                            );
                        }
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_device_approve(opts: &CliOptions) -> ExitCode {
    let (Some(device_id), Some(role), Some(pubkey)) = (
        opts.device_id.as_ref(),
        opts.role.as_ref(),
        opts.pubkey.as_ref(),
    ) else {
        eprintln!("{CLI_NAME}: 缺少 --device-id / --role / --pubkey 参数");
        return ExitCode::from(2);
    };
    let is_tty = std::io::stdin().is_terminal();
    if !is_tty {
        eprintln!(
            "{CLI_NAME}: 安全拒启：auri device approve 必须在交互式终端（TTY）运行并由本人核对指纹后键入 APPROVE 确认"
        );
        return ExitCode::from(1);
    }
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, opts.allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    let req = DeviceApproveRequest {
        device_id: device_id.clone(),
        role: role.clone(),
        public_key_b64: pubkey.clone(),
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    match device_cli::approve_device_with_policy_and_terminal(
        &paths.data_dir,
        &policy,
        &req,
        is_tty,
        &mut reader,
        &mut writer,
    ) {
        Ok(summary) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&summary) {
                    println!("{text}");
                }
            } else {
                println!(
                    "device_approved device_id={} role={} auth_generation={}",
                    summary.device_id,
                    format_role(summary.role),
                    summary.auth_generation
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_device_pending(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match device_cli::list_pending_pairing_requests(&paths.data_dir) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!("pending_pairing_requests count={}", res.requests.len());
                for req in res.requests {
                    println!(
                        "request_id={} device_id={} role={} expires_at_ms={} fingerprint={}",
                        req.request_id,
                        req.device_id,
                        format_role(req.role),
                        req.expires_at_ms,
                        req.public_key_fingerprint
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_device_approve_pending(opts: &CliOptions) -> ExitCode {
    let Some(request_id) = opts.request_id.as_ref() else {
        eprintln!("{CLI_NAME}: 缺少 --request-id 参数");
        return ExitCode::from(2);
    };
    let is_tty = std::io::stdin().is_terminal();
    if !is_tty {
        eprintln!(
            "{CLI_NAME}: 安全拒启：auri device approve --request-id 必须在交互式终端（TTY）运行并由本人核对指纹后键入 APPROVE 确认"
        );
        return ExitCode::from(1);
    }
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    match device_cli::approve_pending_with_role_and_terminal(
        &paths.data_dir,
        request_id,
        opts.role.as_deref(),
        is_tty,
        &mut reader,
        &mut writer,
    ) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else if let Some(dev) = res.approved_device {
                println!(
                    "device_approved request_id={} device_id={} role={} auth_generation={}",
                    res.request_id,
                    dev.device_id,
                    format_role(dev.role),
                    dev.auth_generation
                );
            } else {
                println!(
                    "pairing_request_decided request_id={} status={:?}",
                    res.request_id, res.status
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_device_revoke(opts: &CliOptions) -> ExitCode {
    let Some(device_id) = opts.device_id.as_ref() else {
        eprintln!("{CLI_NAME}: 缺少 --device-id 参数");
        return ExitCode::from(2);
    };
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, opts.allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    match device_cli::revoke_device_with_policy(&paths.data_dir, &policy, device_id) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "device_revoke device_id={} revoked={} auth_generation={}",
                    res.device_id,
                    res.revoked,
                    res.auth_generation
                        .map_or_else(|| "none".to_owned(), |g| g.to_string())
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_remote_status(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match remote_cli::remote_status(&paths.data_dir) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "remote_gateway enabled={} listen_addr={} tls_mode={} spki={} active_connections={} active_pairing_windows={}",
                    res.enabled,
                    res.listen_addr.as_deref().unwrap_or("-"),
                    format_tls_mode(res.tls_mode),
                    res.tls_spki_fingerprint.as_deref().unwrap_or("-"),
                    res.active_remote_connections,
                    res.active_pairing_windows
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_remote_enable(opts: &CliOptions) -> ExitCode {
    let is_tty = std::io::stdin().is_terminal();
    if !is_tty {
        eprintln!(
            "{CLI_NAME}: 安全拒启：auri remote enable 必须在交互式终端（TTY）运行并由本人核对指纹后键入 ENABLE 确认"
        );
        return ExitCode::from(1);
    }
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let allow_fallback =
        resolve_allow_linux_keyfile_fallback(&paths.data_dir, opts.allow_linux_keyfile_fallback);
    let policy = build_keyvault_policy(&paths.data_dir, true, allow_fallback, None);
    match remote_cli::enable_remote(
        &paths.data_dir,
        &policy,
        opts.listen.as_deref(),
        opts.tls_cert.as_deref(),
        opts.tls_key.as_deref(),
        is_tty,
    ) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "remote_enabled listen_addr={} tls_mode={} spki={}",
                    res.listen_addr.as_deref().unwrap_or("-"),
                    format_tls_mode(res.tls_mode),
                    res.tls_spki_fingerprint.as_deref().unwrap_or("-")
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_remote_disable(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match remote_cli::disable_remote(&paths.data_dir) {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "remote_disabled enabled={} active_connections={}",
                    res.enabled, res.active_remote_connections
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run_remote_pairing_code(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    match remote_cli::create_pairing_code(&paths.data_dir, opts.ttl, opts.advertise_url.as_deref())
    {
        Ok(res) => {
            if opts.json {
                if let Ok(text) = serde_json::to_string_pretty(&res) {
                    println!("{text}");
                }
            } else {
                println!(
                    "pairing_code={}\nadvertise_url={}\nnode_id={}\ntls_spki_fingerprint={}\nexpires_at_ms={}\n安全提醒: 此短期配对码包含敏感一次性令牌，请勿复制粘贴至日志、工单或不可信通道；对端提交后请运行 `auri device pending` 并核对公钥指纹批准。",
                    res.pairing_code,
                    res.advertise_url,
                    res.node_id,
                    res.tls_spki_fingerprint,
                    res.expires_at_ms
                );
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            ExitCode::from(1)
        }
    }
}

fn help_text() -> String {
    format!(
        "{version}\n\
         Auriga — 面向个人使用的跨平台单节点 Harness 控制面（桌面工作台 + 本机 Owner 通道 + 免配证书纯协议远程网关）\n\n\
         用法:\n  \
           {CLI_NAME} [选项] <命令>\n\n\
         管理与应急命令组（会话交互请使用桌面工作台或已配对远程客户端）:\n  \
           daemon    无头守护生命周期管理：start [--foreground] [--allow-linux-keyfile-fallback] | status | stop（默认配置 {DEFAULT_CONFIG_FILE}）\n  \
           probe     启动隔离的本地模拟协议探针宿主（默认 127.0.0.1:0 + 自动临时目录，仅联调与客户端验收）\n  \
           status    通过本机 Owner 通道查询运行中宿主状态（兼容桌面宿主与无头宿主）\n  \
           stop      请求运行中宿主按确定性五步顺序收敛子进程组与双轨存储后退出\n  \
           doctor    离线/在线本机环境、密钥保管、只读存储账单与 Harness 可执行探测摘要（支持 --json）\n  \
           storage   存储拆解账单与无损 L1 冷态瘦身：stats | compact [--archived-days <N>] [--subagent-days <N>]\n  \
           backup    control.db 一致性备份与恢复校验：create --output <P> | verify --input <P> | restore --input <P>\n  \
           device    本机配对设备治理：list | pending | approve (--request-id <ID> [--role <client|notifier>] | --device-id <ID> --role <client|notifier> --pubkey <SPKI_B64>) | revoke --device-id <ID>\n  \
           remote    远程 Direct TLS 1.3 网关管理：status | enable [--listen <HOST:PORT>] [--tls-cert <P> --tls-key <P>] | disable | pairing-code [--ttl <SEC>] [--advertise-url <URL>]\n\n\
         选项:\n  \
           --data-dir <PATH>               指定宿主数据目录\n  \
           --log-dir <PATH>                指定宿主轮转日志目录\n  \
           --workspace-dir <PATH>          配合 probe 指定模拟工作区目录\n  \
           --output <PATH>                 配合 backup create 指定导出备份封包路径\n  \
           --input <PATH>                  配合 backup verify / restore 指定备份封包路径\n  \
           --device-id <ID>                配合 device approve / revoke 指定设备标识\n  \
           --role <client|notifier>        配合 device approve 指定设备授权角色（搭配 --request-id 时支持单向降级）\n  \
           --pubkey <SPKI_B64>             配合 device approve 指定 Base64 SPKI 公钥\n  \
           --request-id <ID>               配合 device approve 批准在线 2A 待审配对请求（可搭配 --role，与 --device-id/--pubkey 互斥）\n  \
           --listen <HOST:PORT>            配合 remote enable / probe 指定远程网关监听地址（默认 127.0.0.1:0）\n  \
           --allow-non-loopback            配合 probe 显式允许绑定非回环监听地址（存在局域网暴露风险）\n  \
           --tls-cert <PATH>               配合 remote enable 指定自定义 PEM 证书链路径（须与 --tls-key 成对）\n  \
           --tls-key <PATH>                配合 remote enable 指定自定义 PEM 私钥路径（须与 --tls-cert 成对）\n  \
           --ttl <SEC>                     配合 remote pairing-code 指定短期配对窗口有效秒数\n  \
           --archived-days <N>             配合 storage compact 指定已归档会话最小留存天数（默认 0）\n  \
           --subagent-days <N>             配合 storage compact 指定已完结子代理最小留存天数（默认 0）\n  \
           --advertise-url <URL>           配合 remote pairing-code 指定对外通告的 HTTPS 地址\n  \\
           --harness <BIN>                 配合 doctor 指定要探测的 Harness 可执行名（可重复）\n  \
           --probe-acp                     使用当前 CLI 环境执行有界驱动握手探针（即用即关）\n  \
           --foreground                    配合 daemon start 在前台阻塞运行\n  \
           --allow-linux-keyfile-fallback  Linux 无可用密钥环时显式允许降级为 0600 本地密钥文件\n  \
           --json                          以结构化 JSON 格式输出诊断、设备或状态\n  \
           -h, --help                      显示帮助信息\n  \
           -V, --version                   显示版本信息",
        version = format_cli_version(),
    )
}

pub fn run_cli(args: impl Iterator<Item = String>) -> ExitCode {
    match parse_args(args) {
        CliAction::PrintVersion => {
            println!("{}", format_cli_version());
            ExitCode::SUCCESS
        }
        CliAction::PrintHelp => {
            println!("{}", help_text());
            ExitCode::SUCCESS
        }
        CliAction::MissingCommand => {
            eprintln!("{}", help_text());
            ExitCode::from(2)
        }
        CliAction::DaemonStart(ref opts) => run_daemon_start(opts),
        CliAction::Probe(ref opts) => run_probe(opts),
        CliAction::Status(ref opts) => run_status(opts),
        CliAction::Stop(ref opts) => run_stop(opts),
        CliAction::Doctor(ref opts) => run_doctor(opts),
        CliAction::StorageStats(ref opts) => run_storage_stats(opts),
        CliAction::StorageCompact(ref opts) => run_storage_compact(opts),
        CliAction::BackupCreate(ref opts) => run_backup_create(opts),
        CliAction::BackupVerify(ref opts) => run_backup_verify(opts),
        CliAction::BackupRestore(ref opts) => run_backup_restore(opts),
        CliAction::DeviceList(ref opts) => run_device_list(opts),
        CliAction::DevicePending(ref opts) => run_device_pending(opts),
        CliAction::DeviceApprove(ref opts) => run_device_approve(opts),
        CliAction::DeviceApprovePending(ref opts) => run_device_approve_pending(opts),
        CliAction::DeviceRevoke(ref opts) => run_device_revoke(opts),
        CliAction::RemoteStatus(ref opts) => run_remote_status(opts),
        CliAction::RemoteEnable(ref opts) => run_remote_enable(opts),
        CliAction::RemoteDisable(ref opts) => run_remote_disable(opts),
        CliAction::RemotePairingCode(ref opts) => run_remote_pairing_code(opts),
        CliAction::InvalidUsage(msg) => {
            eprintln!("{CLI_NAME}: {msg}（使用 '{CLI_NAME} --help' 查看用法）");
            ExitCode::from(2)
        }
        CliAction::UnknownFlag(flag) => {
            eprintln!("{CLI_NAME}: 未知选项 '{flag}'（使用 '{CLI_NAME} --help' 查看用法）");
            ExitCode::from(2)
        }
        CliAction::UnknownCommand(cmd) => {
            eprintln!(
                "{CLI_NAME}: 未知命令 '{cmd}'。{CLI_NAME} 只提供管理与应急命令，会话交互请使用桌面工作台或已配对远程客户端（使用 '{CLI_NAME} --help' 查看用法）。"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn probe_paths_resolve_before_writes_and_cleanup_only_owned_roots() {
        use std::fs;
        let owned = auriga_platform::fs::controlled::Directory::temporary("probe-paths").unwrap();
        let temp = std::env::temp_dir();
        let name = format!("auriga-probe-test-{}", std::process::id());
        let auto = temp.join(&name);
        let marker = owned.directory().path().join("private-marker");
        fs::write(&marker, b"sentinel").unwrap();
        let opts = CliOptions {
            workspace_dir: Some(marker.clone()),
            ..CliOptions::default()
        };
        let prepare = |opts: &CliOptions| ProbeTempDirGuard::prepare_in(opts, &temp, name.clone());
        let err = prepare(&opts).err().unwrap();
        assert!(
            err.contains("stage=workspace") && err.contains("os_error=183"),
            "{err}"
        );
        assert!(!err.contains("private-marker"));
        assert!(!auto.exists());
        assert_eq!(fs::read(&marker).unwrap(), b"sentinel");

        for opts in [
            CliOptions {
                workspace_dir: Some(PathBuf::new()),
                ..CliOptions::default()
            },
            CliOptions {
                data_dir: Some(PathBuf::new()),
                ..CliOptions::default()
            },
            CliOptions {
                log_dir: Some(PathBuf::new()),
                ..CliOptions::default()
            },
        ] {
            assert!(prepare(&opts).is_err());
            assert!(!auto.exists());
        }

        let opts = CliOptions {
            workspace_dir: Some(".".into()),
            ..CliOptions::default()
        };
        let mut dirs = prepare(&opts).unwrap();
        assert_eq!(dirs.workspace_dir, std::env::current_dir().unwrap());
        assert!(dirs.paths.data_dir.is_absolute() && dirs.paths.log_dir.is_absolute());
        assert!(prepare(&opts).is_err());
        assert!(auto.is_dir());
        dirs.cleanup().unwrap();
        assert!(!auto.exists());
        fs::remove_file(marker).unwrap();
        owned.remove_empty().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn doctor_probe_reports_only_launch_stage_and_os_error() {
        use auriga_harness_api::{DriverError, Effect, Kind, LaunchFault, OperationFailure, Stage};
        let fault = OperationFailure {
            kind: Kind::Io,
            stage: Stage::Create,
            code: Some(206),
            effect: Effect::None,
            rollback: None,
        };
        let mut output = Vec::new();
        for error in [
            DriverError::Launch(LaunchFault::SpawnFailed { code: Some(267) }),
            DriverError::Launch(LaunchFault::Directory(fault)),
            DriverError::Launch(LaunchFault::Directory(OperationFailure {
                code: None,
                ..fault
            })),
            DriverError::Staging(fault),
            DriverError::Launch(LaunchFault::ScopeClosed),
            DriverError::Unauthorized,
        ] {
            write_doctor_probe_failure(&mut output, error);
        }
        let text = String::from_utf8(output).unwrap();
        assert_eq!(
            text,
            "auri: acp_capability_probe_failed stage=SpawnFailed os_error=267\n\
             auri: acp_capability_probe_failed stage=Create os_error=206\n\
             auri: acp_capability_probe_failed stage=Create\n"
        );
        assert_eq!(redact_sensitive_text(&text), text);
    }

    #[test]
    fn doctor_does_not_probe_a_different_driver_track() {
        use auriga_protocol::{DriverTrackWire, HarnessCapabilities};

        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(1),
        )
        .expect("local driver catalog");
        let online = HarnessDoctorEntry {
            harness_id: "daemon-native-driver".to_owned(),
            enabled: true,
            binary_found: true,
            binary_path: None,
            acp_probe_ok: None,
            version_summary: None,
            capabilities: HarnessCapabilities {
                driver_track: DriverTrackWire::Native,
                ..HarnessCapabilities::default()
            },
        };
        assert!(matches!(
            resolve_doctor_harnesses(&adapter, Some(vec![online]), true),
            Err(ContractErrorCategory::InternalUnavailable)
        ));
    }

    #[test]
    fn doctor_probe_uses_local_paths_instead_of_merging_daemon_paths() {
        use auriga_protocol::{DriverTrackWire, HarnessCapabilities};

        let adapter = HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            Duration::from_secs(1),
        )
        .expect("local driver catalog");
        let daemon = HarnessDoctorEntry {
            harness_id: "agy".to_owned(),
            enabled: true,
            binary_found: true,
            binary_path: Some("daemon-binary".to_owned()),
            acp_probe_ok: None,
            version_summary: None,
            capabilities: HarnessCapabilities {
                driver_track: DriverTrackWire::StandardAcp,
                ..HarnessCapabilities::default()
            },
        };
        let ordinary =
            resolve_doctor_harnesses(&adapter, Some(vec![daemon.clone()]), false).unwrap();
        assert_eq!(ordinary[0], daemon);
        let probed = resolve_doctor_harnesses(&adapter, Some(vec![daemon]), true).unwrap();
        let local = probed
            .iter()
            .find(|entry| entry.harness_id == "agy")
            .unwrap();
        assert_eq!(
            local.capabilities.driver_track,
            DriverTrackWire::StandardAcp
        );
        assert!(!local.binary_found);
        assert_eq!(local.binary_path, None);
        assert_eq!(local.acp_probe_ok, None);

        // ACP-082 配置②：宿主路径 P1 与 CLI 本地路径 P2 故意不同时的两组对照。
        assert_doctor_probe_uses_real_executable_p2();
    }

    fn write_p2_acp_responder_script(dir: &std::path::Path) -> std::path::PathBuf {
        let p2_script = dir.join("cli-p2-acp-responder.mjs");
        std::fs::write(
            &p2_script,
            r#"import { appendFileSync } from "node:fs";
import { createInterface } from "node:readline";
const hitLog = process.env.AURIGA_ACP082_P2_HIT_LOG;
const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  let msg;
  try { msg = JSON.parse(trimmed); } catch { return; }
  if (msg.method === "initialize") {
    if (hitLog) appendFileSync(hitLog, "P2_INITIALIZE\n");
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        protocolVersion: 1,
        agentInfo: { name: "cli-p2-real-acp", version: "9.8.7-p2" },
        agentCapabilities: { loadSession: true, promptCapabilities: { image: true } }
      }
    }) + "\n");
  }
});
"#,
        )
        .expect("write p2 acp responder script");
        p2_script
    }

    fn build_p2_adapter(
        node_bin: &std::path::Path,
        p2_script: &std::path::Path,
        p2_hit_log: &std::path::Path,
    ) -> HostHarnessAdapter {
        let mut reg_p2 = HarnessRegistryConfig::new();
        reg_p2.register(
            "agy",
            crate::harness_adapter::HarnessCommandSpec {
                program: node_bin.to_path_buf(),
                args: vec![p2_script.as_os_str().to_owned()],
                env_overrides: BTreeMap::from([(
                    "AURIGA_ACP082_P2_HIT_LOG".to_owned(),
                    p2_hit_log.to_string_lossy().into_owned(),
                )]),
                ..crate::harness_adapter::HarnessCommandSpec::default()
            },
        );
        let mut minimal_env = BTreeMap::new();
        for key in [
            "SYSTEMROOT",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "HOME",
            "USERPROFILE",
        ] {
            if let Ok(val) = std::env::var(key) {
                minimal_env.insert(key.to_owned(), val);
            }
        }
        HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            reg_p2,
            LoginEnvSnapshot::from_filtered_map(minimal_env),
            Duration::from_secs(5),
        )
        .expect("local p2 adapter")
    }

    fn assert_doctor_probe_uses_real_executable_p2() {
        use auriga_protocol::{DriverTrackWire, HarnessCapabilities};
        // 1) 普通 doctor（probe_acp=false）完整保留宿主整行（P1），绝不覆盖或触发探测（P1/P2 均零启动）；
        // 2) 显式 --probe-acp（probe_acp=true）使用真实可执行的 CLI 本地程序 P2 完成标准 ACP initialize 握手，
        //    证明 acp_probe_ok == Some(true)、能力与版本均来自 P2 且 P1 零借用（消除 SpawnFailed 216 假阳性）。
        let tmp_p2 = std::env::temp_dir().join(format!("auriga-acp082-p2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_p2);
        std::fs::create_dir_all(&tmp_p2).expect("create p2 temp dir");
        let node_bin = find_executable_in_path(if cfg!(windows) { "node.exe" } else { "node" })
            .expect("ACP-082 requires executable node binary in PATH for real P2 ACP handshake");
        let p2_hit_log = tmp_p2.join("p2-hits.log");
        let p1_hit_log = tmp_p2.join("p1-hits.log");
        let p2_script = write_p2_acp_responder_script(&tmp_p2);
        let p1_distinct_path = tmp_p2.join(if cfg!(windows) {
            "daemon-p1-distinct.exe"
        } else {
            "daemon-p1-distinct"
        });
        let adapter_p2 = build_p2_adapter(&node_bin, &p2_script, &p2_hit_log);
        let daemon_p1 = HarnessDoctorEntry {
            harness_id: "agy".to_owned(),
            enabled: true,
            binary_found: true,
            binary_path: Some(p1_distinct_path.to_string_lossy().into_owned()),
            acp_probe_ok: None,
            version_summary: Some("daemon-p1-ver".to_owned()),
            capabilities: HarnessCapabilities {
                driver_track: DriverTrackWire::StandardAcp,
                supports_image_attachments: false,
                ..HarnessCapabilities::default()
            },
        };
        let ordinary_p1 =
            resolve_doctor_harnesses(&adapter_p2, Some(vec![daemon_p1.clone()]), false).unwrap();
        assert_eq!(
            ordinary_p1[0], daemon_p1,
            "普通 doctor 必须原样保留宿主整行 P1"
        );
        assert!(
            !p2_hit_log.exists() && !p1_hit_log.exists(),
            "普通 doctor 绝不得触发 P1 或 P2 探测进程"
        );

        let probed_p2 = resolve_doctor_harnesses(&adapter_p2, Some(vec![daemon_p1]), true).unwrap();
        let entry_p2 = probed_p2
            .iter()
            .find(|e| e.harness_id == "agy")
            .expect("agy p2 entry");
        assert!(entry_p2.binary_found);
        assert_eq!(
            entry_p2.acp_probe_ok,
            Some(true),
            "ACP-082 必须经可执行 P2 实收成功握手，禁止 SpawnFailed 假阳性：{entry_p2:?}"
        );
        assert_eq!(
            entry_p2.binary_path.as_deref(),
            Some(node_bin.to_string_lossy().as_ref()),
            "--probe-acp 必须采用 CLI 自身路径 P2 而非宿主 P1"
        );
        assert!(
            entry_p2
                .version_summary
                .as_deref()
                .is_some_and(|v| v.contains("cli-p2-real-acp") && v.contains("9.8.7-p2")),
            "--probe-acp 版本摘要必须来自可执行 P2 真实 initialize 响应：{:?}",
            entry_p2.version_summary
        );
        assert_ne!(
            entry_p2.version_summary.as_deref(),
            Some("daemon-p1-ver"),
            "--probe-acp 不得借用宿主 P1 的版本摘要"
        );
        assert!(
            entry_p2.capabilities.supports_image_attachments,
            "--probe-acp 能力必须来自可执行 P2 握手结果（image=true）而非 P1 默认值"
        );
        let p2_hits = std::fs::read_to_string(&p2_hit_log).expect("P2 must actually be executed");
        assert_eq!(
            p2_hits.lines().filter(|l| *l == "P2_INITIALIZE").count(),
            1,
            "P2 必须精确执行一次 ACP initialize 握手"
        );
        assert!(!p1_hit_log.exists(), "宿主路径 P1 必须零借用零启动");
        let _ = std::fs::remove_dir_all(&tmp_p2);
    }

    fn find_executable_in_path(name: &str) -> Option<std::path::PathBuf> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    #[test]
    fn doctor_surfaces_connected_host_failure() {
        use auriga_platform::ipc::LocalOwnerListener;
        use auriga_protocol::{
            AccessScope, PROTOCOL_VERSION, WelcomeFrame, read_frame, write_frame,
        };
        use std::sync::atomic::AtomicBool;
        use std::time::{SystemTime, UNIX_EPOCH};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("current time")
            .as_nanos();
        let data_dir = env::temp_dir().join(format!("auri-doctor-{}-{unique}", std::process::id()));
        let endpoint = LocalOwnerEndpoint::for_data_dir(&data_dir).expect("test endpoint");
        let mut listener =
            LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new())
                .expect("bind test IPC");

        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let server = thread::spawn(move || {
            let Some((mut stream, _)) = listener
                .accept_interruptible(&server_stop)
                .expect("accept doctor connection")
            else {
                return false;
            };
            assert!(matches!(
                read_frame::<_, ClientFrame>(&mut stream).expect("read hello"),
                ClientFrame::Hello { .. }
            ));
            write_frame(
                &mut stream,
                &ServerFrame::Welcome {
                    welcome: WelcomeFrame {
                        node_id: "doctor-test".to_owned(),
                        protocol_version: PROTOCOL_VERSION,
                        product_version: "test".to_owned(),
                        granted_scope: AccessScope::LocalAdmin,
                        accepted_features: Vec::new(),
                    },
                },
            )
            .expect("send welcome");
            let ClientFrame::Command {
                request_id,
                command: CommandPayload::HostDoctor(_),
            } = read_frame(&mut stream).expect("read doctor command")
            else {
                panic!("expected HostDoctor");
            };
            write_frame(
                &mut stream,
                &ServerFrame::CommandResult {
                    request_id,
                    outcome: CommandOutcome::Err {
                        category: ContractErrorCategory::InternalUnavailable,
                        message: "驱动目录不可用".to_owned(),
                    },
                },
            )
            .expect("send doctor error");
            true
        });

        let exit = run_doctor(&CliOptions {
            data_dir: Some(data_dir),
            json: true,
            ..CliOptions::default()
        });
        LocalOwnerListener::wake_for_shutdown(&endpoint, &stop);
        assert!(
            server.join().expect("close test IPC"),
            "sent HostDoctor error"
        );
        assert_eq!(exit, ExitCode::FAILURE);
    }

    #[test]
    fn parses_version_help_and_daemon_commands() {
        assert_eq!(parse_args(["--version"]), CliAction::PrintVersion);
        assert_eq!(parse_args(["-V"]), CliAction::PrintVersion);
        assert_eq!(parse_args(["--help"]), CliAction::PrintHelp);
        assert_eq!(parse_args(["-h"]), CliAction::PrintHelp);
        assert_eq!(parse_args::<[&str; 0], &str>([]), CliAction::MissingCommand);
        assert_eq!(
            parse_args(["--unknown"]),
            CliAction::UnknownFlag("--unknown".to_owned())
        );

        assert!(matches!(
            parse_args(["daemon", "start", "--foreground", "--data-dir", "D:/tmp/auri"]),
            CliAction::DaemonStart(opts)
                if opts.foreground && opts.data_dir == Some(PathBuf::from("D:/tmp/auri"))
        ));
        assert!(matches!(
            parse_args(["doctor", "--json", "--harness", "codex", "--probe-acp"]),
            CliAction::Doctor(opts)
                if opts.json && opts.probe_acp && opts.harness_bins == vec!["codex"]
        ));
        assert!(matches!(parse_args(["status"]), CliAction::Status(_)));
        assert!(matches!(parse_args(["stop"]), CliAction::Stop(_)));
        assert!(matches!(
            parse_args(["backup", "create", "--output", "out.bak"]),
            CliAction::BackupCreate(opts) if opts.output == Some(PathBuf::from("out.bak"))
        ));
        assert!(matches!(
            parse_args(["backup", "verify", "--input", "in.bak"]),
            CliAction::BackupVerify(opts) if opts.input == Some(PathBuf::from("in.bak"))
        ));
        assert!(matches!(
            parse_args(["backup", "restore", "--input", "in.bak"]),
            CliAction::BackupRestore(opts) if opts.input == Some(PathBuf::from("in.bak"))
        ));
        assert!(matches!(parse_args(["backup"]), CliAction::InvalidUsage(_)));
        assert_eq!(
            parse_args(["backup", "restore", "--input", "in.bak", "--yes"]),
            CliAction::UnknownFlag("--yes".to_owned())
        );
        assert_eq!(
            parse_args(["backup", "restore", "--input", "in.bak", "--force"]),
            CliAction::UnknownFlag("--force".to_owned())
        );
        assert!(matches!(
            parse_args(["device", "list", "--json", "--allow-linux-keyfile-fallback"]),
            CliAction::DeviceList(opts) if opts.json && opts.allow_linux_keyfile_fallback
        ));
        assert!(matches!(
            parse_args([
                "device",
                "approve",
                "--device-id",
                "dev-1",
                "--role",
                "client",
                "--pubkey",
                "cGs="
            ]),
            CliAction::DeviceApprove(opts)
                if opts.device_id.as_deref() == Some("dev-1")
                    && opts.role.as_deref() == Some("client")
                    && opts.pubkey.as_deref() == Some("cGs=")
        ));
        assert!(matches!(
            parse_args([
                "device",
                "approve",
                "--device-id",
                "dev-1",
                "--role",
                "client",
                "--pubkey-b64",
                "cGs="
            ]),
            CliAction::DeviceApprove(opts)
                if opts.device_id.as_deref() == Some("dev-1")
                    && opts.role.as_deref() == Some("client")
                    && opts.pubkey.as_deref() == Some("cGs=")
        ));
        assert!(matches!(
            parse_args(["device", "revoke", "--device-id", "dev-1"]),
            CliAction::DeviceRevoke(opts) if opts.device_id.as_deref() == Some("dev-1")
        ));
        assert!(matches!(parse_args(["device"]), CliAction::InvalidUsage(_)));
        for bad_flag in ["--yes", "-y", "--force", "-f", "--non-interactive"] {
            assert_eq!(
                parse_args([
                    "device",
                    "approve",
                    "--device-id",
                    "dev-1",
                    "--role",
                    "client",
                    "--pubkey",
                    "cGs=",
                    bad_flag
                ]),
                CliAction::UnknownFlag(bad_flag.to_owned())
            );
        }
    }

    #[test]
    fn rejects_session_interaction_commands() {
        for cmd in ["session", "prompt", "approve"] {
            assert_eq!(parse_args([cmd]), CliAction::UnknownCommand(cmd.to_owned()));
        }
    }

    #[test]
    fn parses_remote_and_pending_device_commands_with_strict_guards() {
        assert!(
            matches!(parse_args(["remote", "status", "--json"]), CliAction::RemoteStatus(o) if o.json)
        );
        assert!(matches!(
            parse_args(["remote", "enable", "--listen", "127.0.0.1:0"]),
            CliAction::RemoteEnable(o) if o.listen.as_deref() == Some("127.0.0.1:0")
        ));
        assert!(matches!(
            parse_args(["remote", "enable", "--tls-cert", "cert.pem", "--tls-key", "key.pem"]),
            CliAction::RemoteEnable(o)
                if o.tls_cert == Some(PathBuf::from("cert.pem"))
                    && o.tls_key == Some(PathBuf::from("key.pem"))
        ));
        assert!(matches!(
            parse_args(["remote", "enable", "--tls-cert", "cert.pem"]),
            CliAction::InvalidUsage(_)
        ));
        assert!(matches!(
            parse_args(["remote", "enable", "--tls-key", "key.pem"]),
            CliAction::InvalidUsage(_)
        ));
        assert!(matches!(
            parse_args(["remote", "disable"]),
            CliAction::RemoteDisable(_)
        ));
        assert!(matches!(
            parse_args([
                "remote",
                "pairing-code",
                "--ttl",
                "120",
                "--advertise-url",
                "https://127.0.0.1:8443"
            ]),
            CliAction::RemotePairingCode(o)
                if o.ttl == Some(120) && o.advertise_url.as_deref() == Some("https://127.0.0.1:8443")
        ));
        assert!(matches!(parse_args(["remote"]), CliAction::InvalidUsage(_)));
        for bad_flag in ["--yes", "-y", "--force", "-f", "--non-interactive"] {
            assert_eq!(
                parse_args(["remote", "enable", bad_flag]),
                CliAction::UnknownFlag(bad_flag.to_owned())
            );
        }

        assert!(
            matches!(parse_args(["device", "pending", "--json"]), CliAction::DevicePending(o) if o.json)
        );
        assert!(matches!(
            parse_args(["device", "approve", "--request-id", "req-123"]),
            CliAction::DeviceApprovePending(o)
                if o.request_id.as_deref() == Some("req-123") && o.role.is_none()
        ));
        assert!(matches!(
            parse_args([
                "device",
                "approve",
                "--request-id",
                "req-123",
                "--role",
                "notifier"
            ]),
            CliAction::DeviceApprovePending(o)
                if o.request_id.as_deref() == Some("req-123")
                    && o.role.as_deref() == Some("notifier")
        ));
        assert!(matches!(
            parse_args([
                "device",
                "approve",
                "--request-id",
                "req-123",
                "--device-id",
                "dev-1"
            ]),
            CliAction::InvalidUsage(_)
        ));
        assert!(matches!(
            parse_args([
                "device",
                "approve",
                "--request-id",
                "req-123",
                "--pubkey",
                "cGs="
            ]),
            CliAction::InvalidUsage(_)
        ));
        let help = help_text();
        assert!(help.contains("remote"));
        assert!(help.contains("pairing-code"));
        assert!(help.contains("--request-id"));
        assert!(help.contains("pending"));
        assert!(help.contains("storage"));
        assert!(help.contains("--archived-days"));
        assert!(help.contains("--subagent-days"));
    }

    #[test]
    fn parses_storage_subcommands_with_strict_guards() {
        assert!(matches!(
            parse_args(["storage", "stats", "--json"]),
            CliAction::StorageStats(o) if o.json
        ));
        assert!(matches!(
            parse_args([
                "storage",
                "compact",
                "--archived-days",
                "10",
                "--subagent-days",
                "3",
                "--json"
            ]),
            CliAction::StorageCompact(o)
                if o.archived_days == Some(10) && o.subagent_days == Some(3) && o.json
        ));
        assert!(matches!(
            parse_args(["storage"]),
            CliAction::InvalidUsage(_)
        ));
        assert!(matches!(
            parse_args(["storage", "purge"]),
            CliAction::InvalidUsage(_)
        ));
        assert!(matches!(
            parse_args(["storage", "compact", "--archived-days", "abc"]),
            CliAction::InvalidUsage(_)
        ));
        assert_eq!(
            parse_args(["storage", "compact", "--yes"]),
            CliAction::UnknownFlag("--yes".to_owned())
        );
    }

    #[test]
    fn parses_probe_command_and_enforces_loopback_default() {
        assert!(matches!(parse_args(["probe"]), CliAction::Probe(_)));
        assert!(matches!(
            parse_args([
                "probe",
                "--listen",
                "0.0.0.0:8443",
                "--allow-non-loopback",
                "--ttl",
                "90",
            ]),
            CliAction::Probe(o)
                if o.listen.as_deref() == Some("0.0.0.0:8443")
                    && o.allow_non_loopback
                    && o.ttl == Some(90)
        ));
        assert_eq!(
            validate_probe_listen_addr(None, false).as_deref(),
            Ok("127.0.0.1:0")
        );
        assert_eq!(
            validate_probe_listen_addr(Some("[::1]:0"), false).as_deref(),
            Ok("[::1]:0")
        );
        assert_eq!(
            validate_probe_listen_addr(Some("localhost:9443"), false).as_deref(),
            Ok("localhost:9443")
        );
        assert!(
            validate_probe_listen_addr(Some("0.0.0.0:0"), false).is_err(),
            "未显式传入 --allow-non-loopback 时必须拒绝 0.0.0.0:0"
        );
        assert_eq!(
            validate_probe_listen_addr(Some("0.0.0.0:0"), true).as_deref(),
            Ok("0.0.0.0:0")
        );
        assert!(help_text().contains("probe"));
        assert!(help_text().contains("--allow-non-loopback"));
    }

    #[test]
    fn resolves_online_backup_output_path_preserving_guards() {
        let base_dir = std::env::temp_dir().join("auri-cli-cwd");

        let rel_dot =
            resolve_online_backup_output_path(Path::new("./a.auribak"), Some(base_dir.as_path()));
        assert_eq!(
            PathBuf::from(&rel_dot),
            lexically_normalize_path(&base_dir.join("a.auribak"))
        );
        assert!(Path::new(&rel_dot).is_absolute());

        let rel_plain =
            resolve_online_backup_output_path(Path::new("out.auribak"), Some(base_dir.as_path()));
        assert_eq!(PathBuf::from(&rel_plain), base_dir.join("out.auribak"));

        let rel_parent = resolve_online_backup_output_path(
            Path::new("../sub/a.auribak"),
            Some(base_dir.as_path()),
        );
        assert_eq!(
            PathBuf::from(&rel_parent),
            lexically_normalize_path(&base_dir.join("../sub/a.auribak"))
        );
        assert!(Path::new(&rel_parent).is_absolute());
        assert!(
            !rel_parent.contains(".."),
            "归一化后不应残留父目录引用: {rel_parent}"
        );

        let excessive_parent = resolve_online_backup_output_path(
            Path::new("../../../../../../../../../../out.auribak"),
            Some(base_dir.as_path()),
        );
        assert!(Path::new(&excessive_parent).is_absolute());
        assert!(
            !excessive_parent.contains(".."),
            "越过根目录的多余父目录引用必须停留在根目录: {excessive_parent}"
        );

        let abs_target = base_dir.join("exact.auribak");
        let padded_abs = format!("  {}  ", abs_target.display());
        assert_eq!(
            resolve_online_backup_output_path(Path::new(&padded_abs), Some(base_dir.as_path())),
            abs_target.to_string_lossy()
        );

        for guarded in [
            "~",
            "~/a.auribak",
            "~\\a.auribak",
            "  ~/a.auribak  ",
            "",
            "   ",
            "./dir/",
            "dir\\",
            ".",
            "..",
            "bad\0.auribak",
            "bad\n.auribak",
            "bad\r.auribak",
        ] {
            let resolved =
                resolve_online_backup_output_path(Path::new(guarded), Some(base_dir.as_path()));
            assert_eq!(
                resolved,
                guarded.trim_matches(|c| c == ' '
                    && !guarded.contains('\0')
                    && !guarded.contains('\n')
                    && !guarded.contains('\r'))
            );
            assert!(
                !Path::new(&resolved).is_absolute(),
                "受控非法输入绝不可被归一化为绝对路径: {guarded:?} -> {resolved:?}"
            );
        }

        // base_dir 缺失时安全降级返回裁剪后路径，不 panic
        assert_eq!(
            resolve_online_backup_output_path(Path::new("./fallback.auribak"), None),
            "./fallback.auribak"
        );

        #[cfg(windows)]
        {
            let drive_rel = resolve_online_backup_output_path(
                Path::new("C:foo.auribak"),
                Some(base_dir.as_path()),
            );
            assert!(
                !Path::new(&drive_rel).is_absolute(),
                "Windows 盘符相对路径绝不可被误转为物理绝对路径: {drive_rel}"
            );
        }
    }
}
