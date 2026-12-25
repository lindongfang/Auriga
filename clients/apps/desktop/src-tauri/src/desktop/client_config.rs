//! 桌面客户端独立配置文件（`<data_dir>/desktop_client.json`）。
//!
//! # 安全与隔离红线
//! - 与宿主 `control.db` / `transcript.db` / `host.lock` 正交持久化已配对远程节点非敏感元数据；
//! - `desktop_client.json` 物理仅保存非敏感元数据（已配对节点 `nodeId`、`label`、`url`、`spkiSha256`、`addedAtMs`），
//!   严禁写入设备私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 或 ES256 JWS；
//! - 向后兼容：加载旧版包含遗留 `startupMode` 字段的 `desktop_client.json` 时静默忽略该未知字段并完整保留 `remoteNodes`，
//!   下次原子写回时不再输出 `startupMode`。

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

static CLIENT_CFG_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 桌面客户端配置文件名（位于 `<data_dir>` 下）。
pub const DESKTOP_CLIENT_CONFIG_FILE: &str = "desktop_client.json";

/// 当前配置文件结构版本号。
pub const DESKTOP_CLIENT_CONFIG_SCHEMA_VERSION: u32 = 1;

/// 持久化保存的远程节点非敏感元数据。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedRemoteNode {
    /// 远程宿主权威 `nodeId`。
    pub node_id: String,
    /// 客户端本地展示名称（仅存于本地，不向服务端上传）。
    pub label: String,
    /// 规范化基础访问地址（如 `https://100.64.0.12:9443` 或 `https://[::1]:9443`）。
    pub url: String,
    /// 服务端 TLS 叶证书 64 位小写十六进制 SPKI SHA-256 指纹。
    pub spki_sha256: String,
    /// 客户端首次添加毫秒时间戳。
    pub added_at_ms: i64,
}

/// 远程节点连接状态分类（与 `@auriga/contract-client` 对齐）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteNodeConnectionStatus {
    /// 未连接 / 已断开。
    Disconnected,
    /// 正在 TLS 1.3 + SPKI 固定 + 首帧握手。
    Connecting,
    /// 已通过 `Welcome` 握手进入可用状态。
    Connected,
}

/// 远程断连与接入拒绝分类（严格区分网络问题、SPKI 不匹配、撤销与自连防环）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteDisconnectCategory {
    /// TCP / DNS / 代理丢包 / 探活超时（唯一允许后台指数退避自动重连）。
    NetworkUnreachable,
    /// TLS 1.3 叶证书 SPKI 指纹与期望值不匹配（禁止自动重连）。
    TlsSpkiMismatch,
    /// 未授权 / 设备已撤销 / 重配对失效（禁止自动重连）。
    AuthRejected,
    /// 目标节点与本机宿主相同（自连回环拦截，禁止自动重连）。
    SelfLoopback,
    /// 协议主版本不兼容（禁止自动重连）。
    ProtocolIncompatible,
    /// 用户显式断开连接（禁止自动重连）。
    UserDisconnected,
}

/// 供前端消费的单个已配对远程节点实时快照（严禁包含密钥/令牌）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteNodeSnapshot {
    /// 远程宿主权威 `nodeId`。
    pub node_id: String,
    /// 本地展示标签。
    pub label: String,
    /// 规范化连接 URL。
    pub url: String,
    /// 64 位小写十六进制 SPKI 指纹。
    pub spki_sha256: String,
    /// 4 字符分组展示 SPKI 指纹。
    pub spki_grouped_fingerprint: String,
    /// 当前连接状态。
    pub status: RemoteNodeConnectionStatus,
    /// 断连或拒绝分类（`Connected` / `Connecting` 时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disconnect_category: Option<RemoteDisconnectCategory>,
    /// 脱敏后的状态或错误描述。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// 服务端 `Welcome.grantedScope`（已连接时填充）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_scope: Option<String>,
    /// 服务端 `Welcome.acceptedFeatures`。
    #[serde(default)]
    pub accepted_features: Vec<String>,
    /// 后台自动重连尝试计数（对 `tls_spki_mismatch`/`auth_rejected`/`self_loopback` 恒为 `0`）。
    pub auto_reconnect_attempts: u64,
    /// 当前会话连接代际。
    pub connection_generation: u64,
    /// 添加时间（Unix 毫秒）。
    pub added_at_ms: i64,
}

/// `<data_dir>/desktop_client.json` 持久化结构。
///
/// 不设置 `deny_unknown_fields`，以便加载旧版包含 `startupMode` 字段的配置时静默忽略。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopClientConfig {
    /// 配置结构版本号（当前固定为 `1`）。
    pub schema_version: u32,
    /// 已保存的远程节点清单（绝对不含任何私钥、配对码、轮询令牌或 JWS）。
    #[serde(default)]
    pub remote_nodes: Vec<SavedRemoteNode>,
}

impl Default for DesktopClientConfig {
    fn default() -> Self {
        Self {
            schema_version: DESKTOP_CLIENT_CONFIG_SCHEMA_VERSION,
            remote_nodes: Vec::new(),
        }
    }
}

/// 返回指定 `data_dir` 对应的桌面客户端配置文件路径。
#[must_use]
pub fn desktop_client_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(DESKTOP_CLIENT_CONFIG_FILE)
}

/// 读取 `<data_dir>/desktop_client.json`（不存在时返回默认空配置而不写盘）。
///
/// # Errors
///
/// 文件读取失败、JSON 损坏或 `schemaVersion` 不受支持时返回错误。
pub fn load_desktop_client_config(data_dir: &Path) -> Result<DesktopClientConfig, String> {
    let path = desktop_client_config_path(data_dir);
    #[cfg(not(windows))]
    if !path.exists() {
        return Ok(DesktopClientConfig::default());
    }
    #[cfg(not(windows))]
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("读取桌面客户端配置失败（{}）：{err}", path.display()))?;
    // Windows 下只有确实不存在才沿用空配置，不能把拒绝访问当成首次启动。
    #[cfg(windows)]
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DesktopClientConfig::default());
        }
        Err(err) => {
            let code = err
                .raw_os_error()
                .map_or_else(|| "unavailable".to_owned(), |code| code.to_string());
            return Err(format!(
                "stage=config-read category={:?} os_error={code}",
                err.kind()
            ));
        }
    };
    let mut cfg: DesktopClientConfig = serde_json::from_str(&raw).map_err(|err| {
        #[cfg(windows)]
        {
            format!(
                "stage=config-parse category={:?} os_error=unavailable",
                err.classify()
            )
        }
        #[cfg(not(windows))]
        {
            format!("解析桌面客户端配置失败（{}）：{err}", path.display())
        }
    })?;
    if cfg.schema_version != DESKTOP_CLIENT_CONFIG_SCHEMA_VERSION {
        #[cfg(windows)]
        return Err("stage=config-version category=unsupported os_error=unavailable".to_owned());
        #[cfg(not(windows))]
        return Err(format!(
            "不支持的 desktop_client.json 版本：{}（期望 {}）",
            cfg.schema_version, DESKTOP_CLIENT_CONFIG_SCHEMA_VERSION
        ));
    }
    for node in &mut cfg.remote_nodes {
        node.spki_sha256 = node.spki_sha256.trim().to_ascii_lowercase();
    }
    Ok(cfg)
}

/// 通过同目录临时文件 + 原子替换持久化 `desktop_client.json`。
///
/// # Errors
///
/// 目录创建、序列化、写入或原子替换失败时返回错误。
pub fn save_desktop_client_config_atomic(
    data_dir: &Path,
    config: &DesktopClientConfig,
) -> Result<(), String> {
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("创建配置目录失败（{}）：{err}", data_dir.display()))?;
    let target = desktop_client_config_path(data_dir);
    let seq = CLIENT_CFG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = data_dir.join(format!(
        ".{DESKTOP_CLIENT_CONFIG_FILE}.tmp.{}.{seq}",
        std::process::id()
    ));

    let payload = serde_json::to_vec_pretty(config)
        .map_err(|err| format!("序列化桌面客户端配置失败：{err}"))?;

    {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|err| format!("创建临时配置文件失败（{}）：{err}", tmp_path.display()))?;
        if let Err(err) = file.write_all(&payload).and_then(|()| file.sync_all()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("写入临时配置文件失败：{err}"));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }

    if let Err(rename_err) = fs::rename(&tmp_path, &target) {
        // Windows 某些文件系统或存在只读占位时先移旧再覆盖兜底。
        #[cfg(windows)]
        {
            if target.exists() {
                let _ = fs::remove_file(&target);
                if fs::rename(&tmp_path, &target).is_ok() {
                    return Ok(());
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "原子替换桌面配置文件失败（{}）：{rename_err}",
            target.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "auriga-desktop-cfg-{tag}-{}-{stamp}",
            std::process::id()
        ))
    }

    #[test]
    fn legacy_startup_mode_field_is_silently_ignored_preserving_remote_nodes_and_cleaned_on_save() {
        for legacy_mode in ["remote_only", "local_host"] {
            let dir = unique_tmp_dir(legacy_mode);
            fs::create_dir_all(&dir).expect("mkdir");
            let spki_upper = "ABCDEF01".repeat(8);
            let legacy_json = serde_json::json!({
                "schemaVersion": 1,
                "startupMode": legacy_mode,
                "remoteNodes": [
                    {
                        "nodeId": "node_remote_legacy",
                        "label": "Workstation",
                        "url": "https://100.64.0.12:9443",
                        "spkiSha256": spki_upper,
                        "addedAtMs": 1_700_000_000_000_i64
                    }
                ]
            });
            fs::write(
                desktop_client_config_path(&dir),
                serde_json::to_vec_pretty(&legacy_json).expect("serialize legacy"),
            )
            .expect("write legacy config");

            let loaded = load_desktop_client_config(&dir).expect("load legacy config");
            assert_eq!(loaded.schema_version, 1);
            assert_eq!(loaded.remote_nodes.len(), 1);
            assert_eq!(loaded.remote_nodes[0].node_id, "node_remote_legacy");
            assert_eq!(loaded.remote_nodes[0].spki_sha256, "abcdef01".repeat(8));

            save_desktop_client_config_atomic(&dir, &loaded).expect("resave config");
            let rewritten = fs::read_to_string(desktop_client_config_path(&dir))
                .expect("read rewritten config");
            assert!(
                !rewritten.contains("startupMode"),
                "写回后的配置不应再包含 startupMode 字段：{rewritten}"
            );
            let reloaded = load_desktop_client_config(&dir).expect("reload config");
            assert_eq!(reloaded, loaded);

            let _ = fs::remove_dir_all(&dir);
        }
    }
}
