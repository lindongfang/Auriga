//! `auri device` 配对设备管理与离线/在线双路径信任账本运维操作。
//!
//! 安全模型（2A 强交互本地配对确认）：
//! - `device list | approve | revoke` 优先经本机 Owner 通道（`LocalAdminCli`）请求运行中宿主执行；
//!   仅当本机无在线宿主监听时，抢占 `host.lock` 执行带节点密钥真实 ES256 签名的离线事务；
//! - `device approve` 强制要求真实交互式终端（`stdin.is_terminal()`）回显设备 ID、角色与分组 SHA-256 公钥指纹，
//!   由人工精确输入 `"APPROVE"` 后方可写入或推送（物理禁止 `--yes`/`--force` 绕过参数）。

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_client::device_auth::format_fingerprint_grouped;
use auriga_control_plane::domain::trust::{
    compute_spki_fingerprint_hex, decode_and_canonicalize_p256_spki_b64,
    decode_and_validate_p256_hpke_public_key_b64, resolve_pairing_granted_role, sign_trust_record,
    verify_push_target_record_signature, verify_trust_record_signature,
};
use auriga_control_plane::ports::control_store::{
    ControlStore, ControlStoreError, PairedDeviceWrite, validate_push_target_record,
};
use auriga_platform::ipc::LocalOwnerEndpoint;
use auriga_platform::keyvault::{
    KeyVaultPolicy, PlatformSigningKey, load_node_key_if_exists, load_or_init_node_key,
    parse_p256_spki_b64, spki_fingerprint_sha256,
};
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{
    CommandPayload, CommandResponse, DeviceApproveParams, DeviceListResult, DeviceRevokeParams,
    DeviceRevokeResult, EmptyCommandParams, PairedDeviceSummary, PairingRequestDecideParams,
    PairingRequestsListResult, RemotePeerRole,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::control_store::{ControlStoreConfig, SqliteControlStore};
use crate::keyvault_adapter::PlatformNodeKeySigner;
use crate::logging::redact_sensitive_text;
use crate::runtime::{LocalAdminRpcError, execute_local_admin_rpc_detailed};

/// `auri device approve` 终端交互确认必须精确输入的口令。
pub const APPROVE_CONFIRM_PHRASE: &str = "APPROVE";

/// 待批准配对或重配对设备的输入参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceApproveRequest {
    /// 目标设备唯一标识。
    pub device_id: String,
    /// 授予角色：`"client"` 或 `"notifier"`。
    pub role: String,
    /// 标准 Base64 编码的 P-256 SPKI DER 公钥。
    pub public_key_b64: String,
}

struct NormalizedApproveRequest {
    device_id: String,
    role: RemotePeerRole,
    role_str: &'static str,
    canonical_spki_b64: String,
    fingerprint_sha256: String,
    fingerprint_grouped: String,
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn validate_and_normalize_approve_request(
    request: &DeviceApproveRequest,
) -> Result<NormalizedApproveRequest, String> {
    let device_id = request.device_id.trim();
    if device_id.is_empty() {
        return Err("设备标识 (--device-id) 不能为空".to_owned());
    }
    let (role, role_str) = match request.role.trim() {
        "client" => (RemotePeerRole::Client, "client"),
        "notifier" => (RemotePeerRole::Notifier, "notifier"),
        other => {
            return Err(format!(
                "非法设备角色 '{other}'（仅支持 'client' 或 'notifier'）"
            ));
        }
    };
    let spki_der = parse_p256_spki_b64(&request.public_key_b64)
        .map_err(|err| redact_sensitive_text(&format!("设备公钥 (--pubkey) 校验失败：{err}")))?;
    let canonical_spki_b64 = STANDARD.encode(&spki_der);
    let fingerprint_sha256 = spki_fingerprint_sha256(&spki_der);
    let fingerprint_grouped = format_fingerprint_grouped(&fingerprint_sha256);
    Ok(NormalizedApproveRequest {
        device_id: device_id.to_owned(),
        role,
        role_str,
        canonical_spki_b64,
        fingerprint_sha256,
        fingerprint_grouped,
    })
}

fn parse_role_str(raw: &str) -> Option<RemotePeerRole> {
    match raw {
        "client" => Some(RemotePeerRole::Client),
        "notifier" => Some(RemotePeerRole::Notifier),
        _ => None,
    }
}

const fn role_display_name(role: RemotePeerRole) -> &'static str {
    match role {
        RemotePeerRole::Client => "client",
        RemotePeerRole::Notifier => "notifier",
        RemotePeerRole::Unknown => "unknown",
    }
}

fn parse_granted_role_arg(
    granted_role_raw: Option<&str>,
) -> Result<Option<RemotePeerRole>, String> {
    match granted_role_raw {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            match parse_role_str(trimmed) {
                Some(role) => Ok(Some(role)),
                None => Err(redact_sensitive_text(&format!(
                    "非法授权角色 '{trimmed}'（仅支持 'client' 或 'notifier'）"
                ))),
            }
        }
    }
}

fn classify_offline_records_with_key(
    store: &SqliteControlStore,
    node_key: &PlatformSigningKey,
) -> Result<DeviceListResult, String> {
    let records = store
        .list_paired_device_records()
        .map_err(|err| redact_sensitive_text(&format!("读取已配对设备列表失败：{err}")))?;
    let push_records = store
        .list_push_target_records()
        .map_err(|err| redact_sensitive_text(&format!("读取推送目标绑定记录失败：{err}")))?;
    let identity = store
        .get_or_init_node_identity(
            &node_key.metadata().derived_node_id,
            &node_key.metadata().fingerprint_sha256,
            current_unix_ms(),
        )
        .map_err(|err| redact_sensitive_text(&format!("读取节点身份记录失败：{err}")))?;

    let mut valid_devices: HashMap<String, (RemotePeerRole, u64, bool)> = HashMap::new();
    let mut devices = Vec::new();
    let mut tampered: u32 = 0;
    for rec in records {
        let Some(role) = parse_role_str(&rec.role) else {
            tampered = tampered.saturating_add(1);
            continue;
        };
        if rec.device_id.trim().is_empty() || rec.auth_generation == 0 {
            tampered = tampered.saturating_add(1);
            continue;
        }
        let Ok(spki_der) = decode_and_canonicalize_p256_spki_b64(&rec.public_key_b64) else {
            tampered = tampered.saturating_add(1);
            continue;
        };
        if !verify_trust_record_signature(&identity.node_id, &node_key.metadata().spki_der, &rec) {
            tampered = tampered.saturating_add(1);
            continue;
        }
        valid_devices.insert(
            rec.device_id.clone(),
            (role, rec.auth_generation, rec.revoked),
        );
        devices.push(PairedDeviceSummary {
            device_id: rec.device_id,
            role,
            revoked: rec.revoked,
            auth_generation: rec.auth_generation,
            public_key_fingerprint: Some(compute_spki_fingerprint_hex(&spki_der)),
            push_target_configured: None,
            push_binding_notifier_id: None,
            bound_push_target_count: None,
        });
    }

    let mut client_bindings: HashMap<String, String> = HashMap::new();
    let mut notifier_counts: HashMap<String, u32> = HashMap::new();
    let mut seen_push_ids: HashSet<String> = HashSet::new();
    for pt in push_records {
        let format_ok = validate_push_target_record(&pt).is_ok()
            && decode_and_validate_p256_hpke_public_key_b64(&pt.hpke_public_key_b64).is_ok();
        let sig_ok = verify_push_target_record_signature(
            &identity.node_id,
            &node_key.metadata().spki_der,
            &pt,
        );
        let client_ok =
            valid_devices
                .get(&pt.client_device_id)
                .is_some_and(|&(role, auth_gen, revoked)| {
                    !revoked && role == RemotePeerRole::Client && auth_gen == pt.auth_generation
                });
        let notifier_ok = valid_devices
            .get(&pt.notifier_device_id)
            .is_some_and(|&(role, _, revoked)| !revoked && role == RemotePeerRole::Notifier);
        let unique_ok = seen_push_ids.insert(pt.push_target_id.clone());
        if !(format_ok && sig_ok && client_ok && notifier_ok && unique_ok) {
            tampered = tampered.saturating_add(1);
            continue;
        }
        client_bindings.insert(pt.client_device_id, pt.notifier_device_id.clone());
        let cnt = notifier_counts.entry(pt.notifier_device_id).or_insert(0);
        *cnt = cnt.saturating_add(1);
    }

    for dev in &mut devices {
        match dev.role {
            RemotePeerRole::Client => {
                if let Some(notifier_id) = client_bindings.get(&dev.device_id) {
                    dev.push_target_configured = Some(true);
                    dev.push_binding_notifier_id = Some(notifier_id.clone());
                } else {
                    dev.push_target_configured = Some(false);
                    dev.push_binding_notifier_id = None;
                }
            }
            RemotePeerRole::Notifier => {
                dev.bound_push_target_count =
                    Some(notifier_counts.get(&dev.device_id).copied().unwrap_or(0));
            }
            RemotePeerRole::Unknown => {}
        }
    }

    devices.sort_by(|a, b| a.device_id.cmp(&b.device_id));
    Ok(DeviceListResult {
        devices,
        tampered_record_count: tampered,
    })
}

/// 离线状态下按真实节点密钥验签 `control.db` `paired_devices` 并返回篡改计数；
/// 若目录正被活跃宿主锁定无法非阻塞取得锁或开库失败，则保守返回 `None`。
#[must_use]
pub fn inspect_offline_trust_tampered_count(
    data_dir: &Path,
    node_key: &PlatformSigningKey,
) -> Option<u32> {
    let db_path = data_dir.join("control.db");
    let meta = std::fs::metadata(&db_path).ok()?;
    if meta.len() == 0 {
        return Some(0);
    }
    let lock_path = data_dir.join("host.lock");
    let _dir_lock = DirectoryLock::try_acquire(&lock_path, Some("auri-doctor-offline")).ok()?;
    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default()).ok()?;
    let classified = classify_offline_records_with_key(&store, node_key);
    let _ = store.shutdown();
    classified.ok().map(|res| res.tampered_record_count)
}

/// 查询当前数据目录已配对设备列表（优先走运行中宿主 IPC，离线持 `host.lock` 读库并按节点公钥验签过滤）。
///
/// # Errors
///
/// 端点计算失败、宿主指令返回错误、被活跃宿主锁定无法离线访问或密钥保管策略拒绝时返回脱敏错误文本。
pub fn list_devices(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
) -> Result<DeviceListResult, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;

    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::DeviceList(EmptyCommandParams {}),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::DeviceList(res)) => return Ok(res),
        Ok(other) => return Err(format!("收到非预期设备列表响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => return Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(_)) => {}
    }

    let db_path = data_dir.join("control.db");
    let Ok(meta) = std::fs::metadata(&db_path) else {
        return Ok(DeviceListResult {
            devices: Vec::new(),
            tampered_record_count: 0,
        });
    };
    if meta.len() == 0 {
        return Ok(DeviceListResult {
            devices: Vec::new(),
            tampered_record_count: 0,
        });
    }

    let lock_path = data_dir.join("host.lock");
    let _dir_lock =
        DirectoryLock::try_acquire(&lock_path, Some("auri-device-list")).map_err(|_| {
            "目标数据目录当前正被活跃宿主持有独占锁且本机通道不可达，无法离线查询设备列表"
                .to_owned()
        })?;

    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .map_err(|err| redact_sensitive_text(&format!("打开控制面数据库失败：{err}")))?;

    let node_key_opt = load_node_key_if_exists(keyvault_policy).map_err(|err| {
        let _ = store.shutdown();
        redact_sensitive_text(&format!("检查本机节点密钥保管失败：{err}"))
    })?;

    let Some(node_key) = node_key_opt else {
        let records = store.list_paired_device_records().map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("读取已配对设备列表失败：{err}"))
        })?;
        let _ = store.shutdown();
        let tampered_record_count = u32::try_from(records.len()).unwrap_or(u32::MAX);
        return Ok(DeviceListResult {
            devices: Vec::new(),
            tampered_record_count,
        });
    };

    let result = classify_offline_records_with_key(&store, &node_key);
    let _ = store.shutdown();
    result
}

fn prompt_approve_confirmation(
    norm: &NormalizedApproveRequest,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<(), String> {
    writeln!(writer, "即将批准远程设备配对（请与设备屏幕显示核对一致）：")
        .map_err(|err| redact_sensitive_text(&format!("写入终端提示失败：{err}")))?;
    writeln!(
        writer,
        "  设备标识: {}\n  授权角色: {}\n  SPKI 指纹: {}\n  SHA-256:  {}",
        norm.device_id, norm.role_str, norm.fingerprint_grouped, norm.fingerprint_sha256
    )
    .map_err(|err| redact_sensitive_text(&format!("写入设备摘要失败：{err}")))?;
    write!(
        writer,
        "确认以上指纹完全一致并授权接入，请精确输入 {APPROVE_CONFIRM_PHRASE} 后回车: "
    )
    .map_err(|err| redact_sensitive_text(&format!("写入确认口令提示失败：{err}")))?;
    writer
        .flush()
        .map_err(|err| redact_sensitive_text(&format!("刷新终端输出失败：{err}")))?;

    let mut line = String::new();
    let read_bytes = reader
        .read_line(&mut line)
        .map_err(|err| redact_sensitive_text(&format!("读取终端确认输入失败：{err}")))?;
    if read_bytes == 0 || line.trim_end_matches(['\r', '\n']) != APPROVE_CONFIRM_PHRASE {
        return Err(
            "配对确认口令不匹配（必须精确输入 APPROVE），操作已中止且账本未受任何改动".to_owned(),
        );
    }
    Ok(())
}

/// 可注入 [`KeyVaultPolicy`] 与模拟交互终端流的设备批准主入口（优先在线 IPC，无守护时转离线 `host.lock` 签名落库）。
///
/// # Errors
///
/// 非交互终端、参数/SPKI 非法、确认口令不匹配、宿主拒绝或离线锁/密钥保管不可用时返回脱敏错误。
pub fn approve_device_with_policy_and_terminal(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    request: &DeviceApproveRequest,
    is_terminal: bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<auriga_protocol::DeviceApprovedResult, String> {
    let norm = validate_and_normalize_approve_request(request)?;
    if !is_terminal {
        return Err(
            "安全拒启：auri device approve 必须在交互式终端（TTY）运行并由本人核对指纹后键入 APPROVE 确认"
                .to_owned(),
        );
    }

    prompt_approve_confirmation(&norm, reader, writer)?;

    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;

    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::DeviceApprove(DeviceApproveParams {
            device_id: norm.device_id.clone(),
            role: norm.role,
            public_key_b64: norm.canonical_spki_b64.clone(),
        }),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::DeviceApprove(summary)) => Ok(summary),
        Ok(other) => Err(format!("收到非预期设备配对响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(_)) => {
            approve_device_offline_locked_norm(data_dir, keyvault_policy, &norm).map(Into::into)
        }
    }
}

/// 本机 `auri device` 命令（仅支持经本机 Owner 通道查询在线待审 2A 配对请求列表）。
///
/// # Errors
///
/// 端点计算失败、本机宿主未运行或控制面拒绝时返回脱敏错误文本。
pub fn list_pending_pairing_requests(data_dir: &Path) -> Result<PairingRequestsListResult, String> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;
    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::PairingRequestsList(EmptyCommandParams {}),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::PairingRequestsList(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期在线待审列表响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败（2A 待审配对仅限在线运行中宿主核对确认）：{err}"
        ))),
    }
}

/// 核对指定在线 2A 配对请求指纹并支持可选单向角色降级，经交互终端确认后批准落库（`auri device approve --request-id <ID> [--role <client|notifier>]`）。
///
/// # Errors
///
/// 请求标识为空、可选角色参数非法、非交互式终端、尝试 `notifier -> client` 越权提级、
/// 请求不存在/已过期、宿主离线、确认口令不匹配或落库失败时返回脱敏错误文本。
pub fn approve_pending_with_role_and_terminal(
    data_dir: &Path,
    request_id: &str,
    granted_role_raw: Option<&str>,
    is_terminal: bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<auriga_protocol::PairingRequestDecidedResult, String> {
    let clean_id = request_id.trim();
    if clean_id.is_empty() {
        return Err("待审配对请求标识 (--request-id) 不能为空".to_owned());
    }
    let granted_role = parse_granted_role_arg(granted_role_raw)?;
    if !is_terminal {
        return Err(
            "安全拒启：auri device approve --request-id 必须在交互式终端（TTY）运行并由本人核对指纹后键入 APPROVE 确认"
                .to_owned(),
        );
    }

    let pending_list = list_pending_pairing_requests(data_dir)?;
    let Some(target) = pending_list
        .requests
        .into_iter()
        .find(|item| item.request_id == clean_id)
    else {
        return Err(format!(
            "未找到待审配对请求 '{clean_id}'（可能尚未收到、已过期或已完成裁决）"
        ));
    };

    // 在终端要求人工输入 APPROVE 前，先使用控制面权威单向降级函数拦截越权提级或非法角色。
    let effective_role = resolve_pairing_granted_role(target.role, true, granted_role)
        .map_err(|_| {
            format!(
                "安全拒绝：待审请求 '{}' 申请角色为 '{}'，禁止越权提级或授予非法角色",
                target.request_id,
                role_display_name(target.role)
            )
        })?
        .ok_or_else(|| "内部错误：缺少有效授权角色".to_owned())?;

    let grouped = format_fingerprint_grouped(&target.public_key_fingerprint);
    let requested_role_str = role_display_name(target.role);
    let granted_role_str = role_display_name(effective_role);
    let downgrade_note =
        if target.role == RemotePeerRole::Client && effective_role == RemotePeerRole::Notifier {
            " [最小权限降级]"
        } else {
            ""
        };

    writeln!(
        writer,
        "即将批准在线 2A 远程设备配对（请与对端设备屏幕核对一致）："
    )
    .map_err(|err| redact_sensitive_text(&format!("写入终端提示失败：{err}")))?;
    writeln!(
        writer,
        "  请求标识: {}\n  设备标识: {}\n  申请角色: {}\n  授予角色: {}{}\n  SPKI 指纹: {}\n  SHA-256:  {}",
        target.request_id,
        target.device_id,
        requested_role_str,
        granted_role_str,
        downgrade_note,
        grouped,
        target.public_key_fingerprint
    )
    .map_err(|err| redact_sensitive_text(&format!("写入待审配对摘要失败：{err}")))?;
    write!(
        writer,
        "确认以上指纹完全一致并授权接入，请精确输入 {APPROVE_CONFIRM_PHRASE} 后回车: "
    )
    .map_err(|err| redact_sensitive_text(&format!("写入确认口令提示失败：{err}")))?;
    writer
        .flush()
        .map_err(|err| redact_sensitive_text(&format!("刷新终端输出失败：{err}")))?;

    let mut line = String::new();
    let read_bytes = reader
        .read_line(&mut line)
        .map_err(|err| redact_sensitive_text(&format!("读取终端确认输入失败：{err}")))?;
    if read_bytes == 0 || line.trim_end_matches(['\r', '\n']) != APPROVE_CONFIRM_PHRASE {
        return Err(
            "配对确认口令不匹配（必须精确输入 APPROVE），操作已中止且账本未受任何改动".to_owned(),
        );
    }

    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;
    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
            request_id: clean_id.to_owned(),
            approve: true,
            granted_role,
        }),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::PairingRequestDecide(res)) => Ok(res),
        Ok(other) => Err(format!("收到非预期配对请求裁决响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(err)) => Err(redact_sensitive_text(&format!(
            "连接本机 Auriga 宿主失败：{err}"
        ))),
    }
}

/// 核对指定在线 2A 配对请求指纹并由交互终端确认后批准落库（`auri device approve --request-id <ID>`）。
///
/// # Errors
///
/// 非交互式终端、请求不存在/已过期、宿主离线、确认口令不匹配或落库失败时返回脱敏错误文本。
#[cfg(feature = "test-support")]
pub fn approve_pending_with_terminal(
    data_dir: &Path,
    request_id: &str,
    is_terminal: bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<auriga_protocol::PairingRequestDecidedResult, String> {
    approve_pending_with_role_and_terminal(data_dir, request_id, None, is_terminal, reader, writer)
}

/// 在明确已知守护进程离线且跳过交互提示的受控测试/内部入口下，持 `host.lock` 执行带真实签名的配对写入。
///
/// **警告**：CLI 命令绝不允许跳过交互指纹确认直接调用本函数。
///
/// # Errors
///
/// 参数/SPKI 非法、目录被存活宿主锁定、密钥保管策略拒绝或 SQLite 事务/签名失败时返回脱敏错误。
#[cfg(feature = "test-support")]
pub fn approve_device_offline_locked(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    request: &DeviceApproveRequest,
) -> Result<PairedDeviceSummary, String> {
    let norm = validate_and_normalize_approve_request(request)?;
    approve_device_offline_locked_norm(data_dir, keyvault_policy, &norm)
}

fn approve_device_offline_locked_norm(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    norm: &NormalizedApproveRequest,
) -> Result<PairedDeviceSummary, String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("创建或访问数据目录失败：{err}")))?;
    let lock_path = data_dir.join("host.lock");
    let _dir_lock =
        DirectoryLock::try_acquire(&lock_path, Some("auri-device-approve")).map_err(|_| {
            "目标数据目录当前正被活跃宿主持有独占锁，无法在离线旁路修改 paired_devices".to_owned()
        })?;

    // 先加载或初始化节点签名密钥；若密钥保管策略拒绝（如 Linux 无密钥环），直接中止且不残留空 control.db。
    let signing_key = Arc::new(
        load_or_init_node_key(keyvault_policy)
            .map_err(|err| redact_sensitive_text(&format!("加载节点身份密钥失败：{err}")))?,
    );

    let db_path = data_dir.join("control.db");
    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .map_err(|err| redact_sensitive_text(&format!("打开控制面数据库失败：{err}")))?;
    let now_ms = current_unix_ms();
    let identity = store
        .get_or_init_node_identity(
            &signing_key.metadata().derived_node_id,
            &signing_key.metadata().fingerprint_sha256,
            now_ms,
        )
        .map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("初始化节点身份记录失败：{err}"))
        })?;

    let signer = PlatformNodeKeySigner::new(identity.node_id, Arc::clone(&signing_key));
    let dev_id = norm.device_id.clone();
    let role_str = norm.role_str.to_owned();
    let pk_b64 = norm.canonical_spki_b64.clone();

    let persisted = store
        .approve_or_repair_device_record(
            PairedDeviceWrite {
                device_id: norm.device_id.clone(),
                role: norm.role_str.to_owned(),
                public_key_b64: norm.canonical_spki_b64.clone(),
                push_target_id: None,
                updated_at_ms: now_ms,
            },
            Box::new(move |next_gen| {
                sign_trust_record(&signer, &dev_id, &role_str, &pk_b64, next_gen, false, None)
                    .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
            }),
        )
        .map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("写入签名配对记录失败：{err}"))
        })?;
    let _ = store.shutdown();

    Ok(PairedDeviceSummary {
        device_id: persisted.device_id,
        role: norm.role,
        revoked: persisted.revoked,
        auth_generation: persisted.auth_generation,
        public_key_fingerprint: Some(norm.fingerprint_sha256.clone()),
        push_target_configured: None,
        push_binding_notifier_id: None,
        bound_push_target_count: None,
    })
}

/// 撤销指定已配对设备（优先走运行中宿主在线广播 `Goodbye`，离线时持 `host.lock` 签发撤销记录）。
///
/// # Errors
///
/// 设备标识为空、宿主指令拒绝、目录锁冲突、数据库缺失、节点密钥缺失或签名落库失败时返回脱敏错误。
pub fn revoke_device_with_policy(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    device_id: &str,
) -> Result<DeviceRevokeResult, String> {
    let device_id = device_id.trim();
    if device_id.is_empty() {
        return Err("设备标识 (--device-id) 不能为空".to_owned());
    }

    let endpoint = LocalOwnerEndpoint::for_data_dir(data_dir)
        .map_err(|err| redact_sensitive_text(&format!("无法计算本机通道端点：{err}")))?;

    match execute_local_admin_rpc_detailed(
        &endpoint,
        CommandPayload::DeviceRevoke(DeviceRevokeParams {
            device_id: device_id.to_owned(),
        }),
        Duration::from_secs(5),
    ) {
        Ok(CommandResponse::DeviceRevoke(res)) => return Ok(res),
        Ok(other) => return Err(format!("收到非预期设备撤销响应：{other:?}")),
        Err(LocalAdminRpcError::Command(msg)) => return Err(redact_sensitive_text(&msg)),
        Err(LocalAdminRpcError::Connect(_)) => {}
    }

    revoke_device_offline_locked(data_dir, keyvault_policy, device_id)
}

fn revoke_device_offline_locked(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    device_id: &str,
) -> Result<DeviceRevokeResult, String> {
    let db_path = data_dir.join("control.db");
    let Ok(meta) = std::fs::metadata(&db_path) else {
        return Err("目标数据目录不存在 control.db，无法执行离线设备撤销".to_owned());
    };
    if meta.len() == 0 {
        return Err("目标控制面数据库为空文件，无法执行离线设备撤销".to_owned());
    }

    let lock_path = data_dir.join("host.lock");
    let _dir_lock =
        DirectoryLock::try_acquire(&lock_path, Some("auri-device-revoke")).map_err(|_| {
            "目标数据目录当前正被活跃宿主持有独占锁，请先停止宿主或确认通道可达后重试".to_owned()
        })?;

    let signing_key = load_node_key_if_exists(keyvault_policy)
        .map_err(|err| redact_sensitive_text(&format!("读取本机节点密钥保管失败：{err}")))?
        .ok_or_else(|| "当前数据目录不存在节点签名密钥，无法签署离线撤销记录".to_owned())?;
    let signing_key = Arc::new(signing_key);

    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .map_err(|err| redact_sensitive_text(&format!("打开控制面数据库失败：{err}")))?;
    let now_ms = current_unix_ms();
    let identity = store
        .get_or_init_node_identity(
            &signing_key.metadata().derived_node_id,
            &signing_key.metadata().fingerprint_sha256,
            now_ms,
        )
        .map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("读取节点身份记录失败：{err}"))
        })?;

    let prev_opt = store
        .list_paired_device_records()
        .map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("读取设备记录失败：{err}"))
        })?
        .into_iter()
        .find(|r| r.device_id == device_id);
    let Some(prev) = prev_opt else {
        let _ = store.shutdown();
        return Ok(DeviceRevokeResult {
            device_id: device_id.to_owned(),
            revoked: false,
            auth_generation: None,
        });
    };
    if prev.revoked {
        let _ = store.shutdown();
        return Ok(DeviceRevokeResult {
            device_id: device_id.to_owned(),
            revoked: false,
            auth_generation: Some(prev.auth_generation),
        });
    }

    let signer = PlatformNodeKeySigner::new(identity.node_id, Arc::clone(&signing_key));
    let dev_for_sign = prev.device_id.clone();
    let role_for_sign = prev.role;
    let pk_for_sign = prev.public_key_b64;
    let push_for_sign = prev.push_target_id;
    let revoked_opt = store
        .revoke_paired_device_record(
            device_id,
            now_ms,
            Box::new(move |next_gen| {
                sign_trust_record(
                    &signer,
                    &dev_for_sign,
                    &role_for_sign,
                    &pk_for_sign,
                    next_gen,
                    true,
                    push_for_sign.as_deref(),
                )
                .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
            }),
        )
        .map_err(|err| {
            let _ = store.shutdown();
            redact_sensitive_text(&format!("签署并落库设备撤销失败：{err}"))
        })?;
    let _ = store.shutdown();

    Ok(match revoked_opt {
        Some(updated) => DeviceRevokeResult {
            device_id: updated.device_id,
            revoked: true,
            auth_generation: Some(updated.auth_generation),
        },
        None => DeviceRevokeResult {
            device_id: device_id.to_owned(),
            revoked: false,
            auth_generation: None,
        },
    })
}
