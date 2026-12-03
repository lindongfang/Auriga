//! `auri` —— Auriga 命令行控制与无头宿主入口。
//!
//! 严格仅提供管理与应急子命令（`daemon`、`status`、`stop`、`doctor` 等）；
//! 会话创建、提示词输入与审批等交互能力物理上不允许由 CLI 暴露（ADR-0004）。

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use auriga_contract::{
    CommandPayload, CommandResponse, EmptyCommandParams, HostBackupCreateParams,
};
use auriga_host::{
    CLI_NAME, DEFAULT_CONFIG_FILE, HeadlessHost, HeadlessHostConfig, LocalAdminRpcError,
    backup::{self, RestoreIdentityMode},
    execute_local_admin_rpc, execute_local_admin_rpc_detailed, format_cli_version,
    logging::{RotatingLogConfig, init_host_logging},
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::{HostPaths, spawn_detached_daemon};
use serde::Serialize;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct CliOptions {
    data_dir: Option<PathBuf>,
    log_dir: Option<PathBuf>,
    output: Option<PathBuf>,
    input: Option<PathBuf>,
    foreground: bool,
    json: bool,
    harness_bins: Vec<String>,
    #[cfg(feature = "s1-topology-probe")]
    s1_desktop_exe: Option<PathBuf>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CliAction {
    PrintVersion,
    PrintHelp,
    MissingCommand,
    DaemonStart(CliOptions),
    Status(CliOptions),
    Stop(CliOptions),
    Doctor(CliOptions),
    BackupCreate(CliOptions),
    BackupVerify(CliOptions),
    BackupRestore(CliOptions),
    UnimplementedSubcommand(String),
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
            #[cfg(feature = "s1-topology-probe")]
            "--s1-desktop-exe" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--s1-desktop-exe requires a path".to_owned());
                };
                opts.s1_desktop_exe = Some(PathBuf::from(val));
            }
            "--data-dir" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--data-dir 缺少路径参数".to_owned());
                };
                opts.data_dir = Some(PathBuf::from(val));
            }
            "--log-dir" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--log-dir 缺少路径参数".to_owned());
                };
                opts.log_dir = Some(PathBuf::from(val));
            }
            "--output" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--output 缺少目标路径参数".to_owned());
                };
                opts.output = Some(PathBuf::from(val));
            }
            "--input" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--input 缺少封包路径参数".to_owned());
                };
                opts.input = Some(PathBuf::from(val));
            }
            "--harness" => {
                i += 1;
                let Some(val) = raw.get(i) else {
                    return CliAction::InvalidUsage("--harness 缺少可执行文件名参数".to_owned());
                };
                opts.harness_bins.push(val.clone());
            }
            s if s.starts_with('-') => return CliAction::UnknownFlag(s.to_owned()),
            s => positionals.push(s.to_owned()),
        }
        i += 1;
    }

    dispatch_positionals(&positionals, opts)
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
        "device" | "remote" => CliAction::UnimplementedSubcommand(first.clone()),
        other => CliAction::UnknownCommand(other.to_owned()),
    }
}

fn resolve_paths(opts: &CliOptions) -> Result<HostPaths, String> {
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
    .map_err(|err| format!("解析宿主目录失败：{err}"))
}

fn run_daemon_start(opts: &CliOptions) -> ExitCode {
    #[cfg(feature = "s1-topology-probe")]
    let s1_desktop_exe = match opts.s1_desktop_exe.as_deref() {
        None => None,
        Some(exe) => match (opts.foreground, opts.data_dir.as_deref()) {
            (true, Some(data)) if env::var("AURIGA_S1_PROBE").as_deref() == Ok("1") => {
                match auriga_platform::s1_topology::probe_desktop_executable(data, exe) {
                    Ok(canonical) => Some(canonical),
                    Err(err) => {
                        eprintln!("{CLI_NAME}: S1 desktop allowlist: {err}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            _ => {
                eprintln!(
                    "{CLI_NAME}: S1 desktop identity requires foreground probe mode and an isolated data directory"
                );
                return ExitCode::FAILURE;
            }
        },
    };
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };

    if opts.foreground {
        return run_daemon_foreground(
            paths,
            #[cfg(feature = "s1-topology-probe")]
            s1_desktop_exe,
        );
    }
    run_daemon_detached(&paths)
}

fn run_daemon_foreground(
    paths: HostPaths,
    #[cfg(feature = "s1-topology-probe")] s1_desktop_exe: Option<PathBuf>,
) -> ExitCode {
    #[cfg(feature = "s1-topology-probe")]
    let s1_started = s1_desktop_exe.as_ref().map(|_| Instant::now());
    let _log_writer = init_host_logging(RotatingLogConfig::for_dir(&paths.log_dir), true, None);
    #[cfg(feature = "s1-topology-probe")]
    if let Some(started) = s1_started {
        tracing::info!(target: "s1_startup", phase = "logging_ready", elapsed_us = %started.elapsed().as_micros());
    }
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
    #[cfg(feature = "s1-topology-probe")]
    if let Some(started) = s1_started {
        tracing::info!(target: "s1_startup", phase = "tokio_ready", elapsed_us = %started.elapsed().as_micros());
    }

    rt.block_on(async move {
        let cfg = HeadlessHostConfig::for_paths(paths);
        #[cfg(feature = "s1-topology-probe")]
        let cfg = HeadlessHostConfig {
            s1_desktop_exe,
            ..cfg
        };
        let host = match HeadlessHost::start(cfg) {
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

fn run_daemon_detached(paths: &HostPaths) -> ExitCode {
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
    let args: Vec<OsString> = vec![
        OsString::from("daemon"),
        OsString::from("start"),
        OsString::from("--foreground"),
        OsString::from("--data-dir"),
        paths.data_dir.as_os_str().to_os_string(),
        OsString::from("--log-dir"),
        paths.log_dir.as_os_str().to_os_string(),
    ];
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
                println!(
                    "nodeId={} version={} protocol={} activeSessions={} remoteGateway={}",
                    snap.node_id,
                    snap.product_version,
                    snap.protocol_version,
                    snap.active_sessions,
                    snap.remote_gateway_enabled
                );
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
    harness_probes: BTreeMap<String, HarnessProbeJson>,
}

fn run_doctor(opts: &CliOptions) -> ExitCode {
    let paths = match resolve_paths(opts) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{CLI_NAME}: {msg}");
            return ExitCode::from(1);
        }
    };
    let endpoint_str = LocalOwnerEndpoint::for_data_dir(&paths.data_dir)
        .map_or_else(|_| String::new(), |ep| ep.as_display_path());
    let lock_active = LocalOwnerEndpoint::for_data_dir(&paths.data_dir).is_ok_and(|ep| {
        execute_local_admin_rpc(
            &ep,
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_millis(300),
        )
        .is_ok()
    });

    // 离线纯本地环境快照探测：仅检查 PATH 目录项和可执行文件存在性，绝不拉起外部进程且不输出环境变量值。
    let env_snap = LoginEnvSnapshot::from_filtered_map(env::vars().collect());
    let target_bins: Vec<&str> = if opts.harness_bins.is_empty() {
        vec!["codex"]
    } else {
        opts.harness_bins.iter().map(String::as_str).collect()
    };
    let probe = env_snap.probe_paths(&target_bins);
    let mut harness_probes = BTreeMap::new();
    for (bin, maybe_path) in probe.binaries {
        harness_probes.insert(
            bin,
            HarnessProbeJson {
                found: maybe_path.is_some(),
                path: maybe_path.map(|p| p.to_string_lossy().into_owned()),
            },
        );
    }

    let report = DoctorReportJson {
        os: env::consts::OS,
        arch: env::consts::ARCH,
        data_dir_ok: paths.data_dir.is_dir(),
        data_dir: paths.data_dir.to_string_lossy().into_owned(),
        log_dir: paths.log_dir.to_string_lossy().into_owned(),
        lock_active,
        local_endpoint: endpoint_str,
        path_entries_count: probe.path_entries.len(),
        keyring_available: false,
        harness_probes,
    };

    if opts.json {
        if let Ok(json_text) = serde_json::to_string_pretty(&report) {
            println!("{json_text}");
        }
    } else {
        println!(
            "os={} arch={} dataDirOk={} lockActive={} endpoint={} pathEntries={}",
            report.os,
            report.arch,
            report.data_dir_ok,
            report.lock_active,
            report.local_endpoint,
            report.path_entries_count
        );
    }
    ExitCode::SUCCESS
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
    let out_str = output_path.to_string_lossy().into_owned();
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
    match backup::restore_backup(&paths.data_dir, input_path, is_tty) {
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

fn help_text() -> String {
    format!(
        "{version}\n\
         Auriga — 面向个人使用的跨平台单节点 Harness 控制面（桌面工作台 + 本机 Owner 通道 + 免配证书纯协议远程网关）\n\n\
         用法:\n  \
           {CLI_NAME} [选项] <命令>\n\n\
         管理与应急命令组（会话交互请使用桌面工作台或已配对远程客户端）:\n  \
           daemon    无头守护生命周期管理：start [--foreground] | status | stop（默认配置 {DEFAULT_CONFIG_FILE}）\n  \
           status    通过本机 Owner 通道查询运行中宿主状态（兼容桌面宿主与无头宿主）\n  \
           stop      请求运行中宿主按确定性五步顺序收敛子进程组与双轨存储后退出\n  \
           doctor    离线/在线本机环境与 Harness 可执行探测摘要（支持 --json）\n  \
           backup    control.db 一致性备份与恢复校验：create --output <P> | verify --input <P> | restore --input <P>\n  \
           device    本机配对管理（后续里程碑实现）\n  \
           remote    远程网关启停管理（后续里程碑实现）\n\n\
         选项:\n  \
           --data-dir <PATH>  指定宿主数据目录\n  \
           --log-dir <PATH>   指定宿主轮转日志目录\n  \
           --output <PATH>    配合 backup create 指定导出备份封包路径\n  \
           --input <PATH>     配合 backup verify / restore 指定备份封包路径\n  \
           --harness <BIN>    配合 doctor 指定要探测的 Harness 可执行名（可重复）\n  \
           --foreground       配合 daemon start 在前台阻塞运行\n  \
           --json             以结构化 JSON 格式输出诊断或状态\n  \
           -h, --help         显示帮助信息\n  \
           -V, --version      显示版本信息",
        version = format_cli_version(),
    )
}

fn main() -> ExitCode {
    match parse_args(env::args().skip(1)) {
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
        CliAction::Status(ref opts) => run_status(opts),
        CliAction::Stop(ref opts) => run_stop(opts),
        CliAction::Doctor(ref opts) => run_doctor(opts),
        CliAction::BackupCreate(ref opts) => run_backup_create(opts),
        CliAction::BackupVerify(ref opts) => run_backup_verify(opts),
        CliAction::BackupRestore(ref opts) => run_backup_restore(opts),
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
        CliAction::UnimplementedSubcommand(cmd) => {
            eprintln!("{CLI_NAME}: 子命令 '{cmd}' 将在后续里程碑实现。");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            parse_args(["doctor", "--json", "--harness", "codex"]),
            CliAction::Doctor(opts) if opts.json && opts.harness_bins == vec!["codex"]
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
    }

    #[test]
    fn rejects_session_interaction_commands() {
        for cmd in ["session", "prompt", "approve"] {
            assert_eq!(parse_args([cmd]), CliAction::UnknownCommand(cmd.to_owned()));
        }
        for cmd in ["device", "remote"] {
            assert_eq!(
                parse_args([cmd]),
                CliAction::UnimplementedSubcommand(cmd.to_owned())
            );
        }
    }
}
