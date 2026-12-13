//! `auri remote` 本机管理控制命令实现（经本机 Owner 通道操作运行中宿主远程网关）。
//!
//! 安全模型：
//! - `remote status | enable | disable | pairing-code` 严格仅支持本机 Owner 通道在线控制；
//! - `remote enable` 强制要求真实交互式终端（`stdin.is_terminal()`）回显监听地址、TLS 模式与
//!   4 字符分组 SPKI 指纹并精确输入 `"ENABLE"` 后方可开启监听（物理禁止 `--yes`/`--force`）；
//! - 成对 `--tls-cert` 与 `--tls-key` 在发往守护前先通过 `std::fs::canonicalize` 规范化并校验链与私钥匹配；
//! - 错误与日志中严禁包含私钥原文、`auriga-pair:v1:` 配对码或 `pairingToken`。

use std::io::{BufRead, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::Duration;

use auriga_client::device_auth::format_fingerprint_grouped;
use auriga_platform::ipc::LocalOwnerEndpoint;
use auriga_platform::keyvault::{KeyVaultPolicy, load_node_key_if_exists};
use auriga_protocol::{
    CommandPayload, CommandResponse, EmptyCommandParams, RemoteEnableParams,
    RemoteGatewayStatusResult, RemotePairingCodeParams, RemotePairingCodeResult,
    RemoteTlsProvisioningModeWire,
};
use auriga_remote_gateway::inspect_and_build_custom_tls_config;

use crate::logging::redact_sensitive_text;
use crate::runtime::{LocalAdminRpcError, execute_local_admin_rpc_detailed};

/// `auri remote enable` 终端交互确认必须精确输入的口令。
pub const ENABLE_CONFIRM_PHRASE: &str = "ENABLE";

/// 通过本机 Owner 通道查询运行中宿主远程网关实时状态。
///
/// # Errors
///
/// 无法计算本机通道端点、本机宿主未运行或控制面返回错误时返回脱敏说明。
pub fn remote_status(data_dir: &Path) -> Result<RemoteGatewayStatusResult, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;
    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::RemoteStatus(EmptyCommandParams {}),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::RemoteStatus(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期远程网关状态响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败（请确认守护或桌面工作台已运行）：{err}"
        ))),
    }
}

/// 通过本机 Owner 通道热关闭远程网关并排空释放端口。
///
/// # Errors
///
/// 无法计算本机通道端点、本机宿主未运行或控制面返回错误时返回脱敏说明。
pub fn disable_remote(data_dir: &Path) -> Result<RemoteGatewayStatusResult, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;
    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::RemoteDisable(EmptyCommandParams {}),
        Duration::from_secs(10),
    ) {
        Ok(CommandResponse::RemoteDisable(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期关闭远程网关响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败（请确认守护或桌面工作台已运行）：{err}"
        ))),
    }
}

/// 绑定真实标准输入输出并执行 `auri remote enable`（强制交互式终端确认）。
///
/// # Errors
///
/// 非交互式终端、自定义证书不成对或校检失败、确认口令不匹配或控制面拒绝时返回脱敏说明。
pub fn enable_remote(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    listen_addr: Option<&str>,
    tls_cert: Option<&Path>,
    tls_key: Option<&Path>,
    is_terminal: bool,
) -> Result<RemoteGatewayStatusResult, String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    enable_remote_with_terminal(
        data_dir,
        keyvault_policy,
        listen_addr,
        tls_cert,
        tls_key,
        is_terminal,
        &mut reader,
        &mut writer,
    )
}

/// 可注入终端输入输出的 `auri remote enable` 主实现（便于自动化验证 TTY 拒绝与确认口令）。
///
/// # Errors
///
/// 非交互式终端、参数或证书非法、宿主离线、确认口令不匹配或网关绑定失败时返回脱敏说明。
#[allow(clippy::too_many_arguments)]
pub fn enable_remote_with_terminal(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    listen_addr: Option<&str>,
    tls_cert: Option<&Path>,
    tls_key: Option<&Path>,
    is_terminal: bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<RemoteGatewayStatusResult, String> {
    let custom_paths = validate_custom_tls_pair(tls_cert, tls_key)?;
    if !is_terminal {
        return Err(
            "安全拒启：auri remote enable 必须在交互式终端（TTY）运行并由本人核对指纹后键入 ENABLE 确认"
                .to_owned(),
        );
    }

    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;

    let (tls_mode_label, spki_hex, cert_canon_str, key_canon_str) =
        if let Some((cert_path, key_path)) = custom_paths {
            let cert_canon = std::fs::canonicalize(cert_path).map_err(|err| {
                redact_sensitive_text(&format!(
                    "无法规范化自定义 TLS 证书路径 {}: {err}",
                    cert_path.display()
                ))
            })?;
            let key_canon = std::fs::canonicalize(key_path).map_err(|err| {
                redact_sensitive_text(&format!(
                    "无法规范化自定义 TLS 私钥路径 {}: {err}",
                    key_path.display()
                ))
            })?;
            let inspected = inspect_and_build_custom_tls_config(&cert_canon, &key_canon)
                .map_err(|err| redact_sensitive_text(&err))?;
            let cert_utf8 = cert_canon
                .to_str()
                .ok_or_else(|| "自定义 TLS 证书规范化路径包含非 UTF-8 字符".to_owned())?
                .to_owned();
            let key_utf8 = key_canon
                .to_str()
                .ok_or_else(|| "自定义 TLS 私钥规范化路径包含非 UTF-8 字符".to_owned())?
                .to_owned();
            (
                "CustomCertificate（自定义 PEM 证书）",
                inspected.spki_fingerprint_hex,
                Some(cert_utf8),
                Some(key_utf8),
            )
        } else {
            let spki = resolve_node_spki_for_prompt(&endpoint, keyvault_policy)?;
            (
                "SelfSignedSpkiPinned（节点身份自签名 + SPKI 公钥固定）",
                spki,
                None,
                None,
            )
        };

    let listen_display = listen_addr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("127.0.0.1:0 (由宿主自动分配回环端口)");
    let grouped = format_fingerprint_grouped(&spki_hex);

    prompt_enable_confirmation(
        listen_display,
        tls_mode_label,
        &grouped,
        &spki_hex,
        reader,
        writer,
    )?;

    let clean_listen = listen_addr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::RemoteEnable(RemoteEnableParams {
            listen_addr: clean_listen,
            tls_cert_pem_path: cert_canon_str,
            tls_key_pem_path: key_canon_str,
        }),
        Duration::from_secs(10),
    ) {
        Ok(CommandResponse::RemoteEnable(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期开启远程网关响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败（请确认守护或桌面工作台已运行）：{err}"
        ))),
    }
}

/// 签发短期 2A 在线配对窗口并返回含配对码的完整结果。
///
/// # Errors
///
/// 远程网关未开启、地址格式非法、TTL 超出范围或宿主控制面拒绝时返回脱敏说明。
pub fn create_pairing_code(
    data_dir: &Path,
    ttl_seconds: Option<u32>,
    advertise_url: Option<&str>,
) -> Result<RemotePairingCodeResult, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;

    let effective_url = if let Some(explicit) =
        advertise_url.map(str::trim).filter(|s| !s.is_empty())
    {
        explicit.to_owned()
    } else {
        let status = remote_status(data_dir)?;
        if !status.enabled {
            return Err(
                "远程网关当前未开启，请先运行 `auri remote enable` 开启后再签发配对码".to_owned(),
            );
        }
        let listen = status
            .listen_addr
            .as_deref()
            .ok_or_else(|| "远程网关已开启但未报告监听地址".to_owned())?;
        derive_default_advertise_url(listen)?
    };

    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::RemotePairingCode(RemotePairingCodeParams {
            advertise_url: Some(effective_url),
            ttl_seconds,
        }),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::RemotePairingCode(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期配对码生成响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败（请确认守护或桌面工作台已运行）：{err}"
        ))),
    }
}

/// 将 TLS 模式枚举格式化为可读短标签。
#[must_use]
pub const fn format_tls_mode(mode: Option<RemoteTlsProvisioningModeWire>) -> &'static str {
    match mode {
        Some(RemoteTlsProvisioningModeWire::SelfSignedSpkiPinned) => "self_signed_spki_pinned",
        Some(RemoteTlsProvisioningModeWire::CustomCertificate) => "custom_certificate",
        Some(RemoteTlsProvisioningModeWire::Unknown) => "unknown",
        None => "none",
    }
}

fn validate_custom_tls_pair<'a>(
    tls_cert: Option<&'a Path>,
    tls_key: Option<&'a Path>,
) -> Result<Option<(&'a Path, &'a Path)>, String> {
    match (tls_cert, tls_key) {
        (None, None) => Ok(None),
        (Some(cert), Some(key)) => {
            if !cert.exists() {
                return Err(format!(
                    "自定义 TLS 证书文件不存在：{}",
                    PathBuf::from(cert).display()
                ));
            }
            if !key.exists() {
                return Err(format!(
                    "自定义 TLS 私钥文件不存在：{}",
                    PathBuf::from(key).display()
                ));
            }
            Ok(Some((cert, key)))
        }
        _ => Err("自定义证书模式必须同时成对提供 --tls-cert 与 --tls-key 参数".to_owned()),
    }
}

fn resolve_node_spki_for_prompt(
    endpoint: &LocalOwnerEndpoint,
    keyvault_policy: &KeyVaultPolicy,
) -> Result<String, String> {
    match execute_local_admin_rpc_detailed(
        endpoint,
        CommandPayload::HostDoctor(EmptyCommandParams {}),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::HostDoctor(doc)) => {
            if let Some(fp) = doc.identity_fingerprint {
                return Ok(fp);
            }
        }
        Ok(_) => {}
        Err(LocalAdminRpcError::Command(msg)) => return Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => {
            return Err(redact_sensitive_text(&format!(
                "连接本机 Auriga 宿主失败（请先启动宿主后再开启远程网关）：{err}"
            )));
        }
    }

    match load_node_key_if_exists(keyvault_policy) {
        Ok(Some(key)) => Ok(key.metadata().fingerprint_sha256.clone()),
        Ok(None) => Err("无法获取运行中宿主的节点 SPKI 指纹".to_owned()),
        Err(err) => Err(redact_sensitive_text(&format!(
            "读取本机节点公钥指纹失败：{err}"
        ))),
    }
}

fn prompt_enable_confirmation(
    listen_display: &str,
    tls_mode_label: &str,
    grouped_spki: &str,
    spki_hex: &str,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<(), String> {
    writeln!(
        writer,
        "即将开启 Auriga Direct TLS 1.3 纯协议远程网关（请核对安全摘要）："
    )
    .map_err(|err| redact_sensitive_text(&format!("写入终端提示失败：{err}")))?;
    writeln!(
        writer,
        "  监听地址:  {listen_display}\n  TLS 模式:  {tls_mode_label}\n  SPKI 指纹: {grouped_spki}\n  SHA-256:   {spki_hex}"
    )
    .map_err(|err| redact_sensitive_text(&format!("写入网关配置摘要失败：{err}")))?;
    write!(
        writer,
        "确认开启对外协议监听，请精确输入 {ENABLE_CONFIRM_PHRASE} 后回车: "
    )
    .map_err(|err| redact_sensitive_text(&format!("写入确认口令提示失败：{err}")))?;
    writer
        .flush()
        .map_err(|err| redact_sensitive_text(&format!("刷新终端输出失败：{err}")))?;

    let mut line = String::new();
    let read_bytes = reader
        .read_line(&mut line)
        .map_err(|err| redact_sensitive_text(&format!("读取终端确认输入失败：{err}")))?;
    if read_bytes == 0 || line.trim_end_matches(['\r', '\n']) != ENABLE_CONFIRM_PHRASE {
        return Err(
            "远程网关开启确认口令不匹配（必须精确输入 ENABLE），操作已取消且网关保持关闭"
                .to_owned(),
        );
    }
    Ok(())
}

fn derive_default_advertise_url(listen_addr: &str) -> Result<String, String> {
    let addr = listen_addr
        .parse::<SocketAddr>()
        .map_err(|err| format!("宿主返回的监听地址 '{listen_addr}' 格式无效：{err}"))?;
    let host_ip = if addr.ip().is_unspecified() {
        probe_preferred_local_ip(addr.is_ipv6())
    } else {
        addr.ip()
    };
    let port = addr.port();
    Ok(match host_ip {
        IpAddr::V4(v4) => format!("https://{v4}:{port}"),
        IpAddr::V6(v6) => format!("https://[{v6}]:{port}"),
    })
}

fn probe_preferred_local_ip(prefer_v6: bool) -> IpAddr {
    if prefer_v6
        && let Ok(sock) = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))
        && sock.connect("[2001:4860:4860::8888]:80").is_ok()
        && let Ok(local) = sock.local_addr()
        && !local.ip().is_unspecified()
    {
        return local.ip();
    }
    if let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(local) = sock.local_addr()
        && !local.ip().is_unspecified()
    {
        return local.ip();
    }
    if prefer_v6 {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    }
}
