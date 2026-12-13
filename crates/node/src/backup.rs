//! 宿主节点密钥锚点与核心控制面（`control.db`）一致性备份、校验和隔离恢复实现。
//!
//! 关键安全与数据不变量（见 ADR-0016 与 `specs/host-daemon`）：
//! - 备份封包严格采用单文件自包含格式 `AURIGABK\x00\x01`，仅打包持久化控制面状态 `control.db`，严禁包含展示快照 `transcript.db` 或 `blobs/`；
//! - 校验路径前置限制 Manifest 长度不超过 `64 KiB`（防篡改长度头触发 OOM）并在独立隔离临时目录验证 SQLite 完整性与版本号兼容性；
//! - 恢复强制交互式真实终端（`stdin.is_terminal()`）由人工键入精确确认词 `"RESTORE"`（物理不提供 `--yes` / `--force` 绕过参数），严禁在运行期覆写锁定中的数据库；
//! - 同机持有匹配 `node_key.anchor` 保留原 `node_id` 与全部 `paired_devices`；跨机或锚点丢失时单事务生成全新 `node_id` 与密钥指纹并彻底清空旧 `paired_devices`。

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use auriga_control_plane::ports::control_store::{ControlStore, HostBackupPort};
use auriga_control_store::inspect_staged_sqlite_readonly;
use auriga_platform::keyvault::{KeyVaultPolicy, load_node_key_if_exists, rotate_node_key};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::random::generate_host_boot_id;
use auriga_protocol::{ContractErrorCategory, HostBackupCreatedResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::control_store::{ControlStoreConfig, ControlStoreInitError, SqliteControlStore};
use crate::keyvault_adapter::{build_keyvault_policy, resolve_allow_linux_keyfile_fallback};
use crate::logging::redact_sensitive_text;

/// 备份封包固定 10 字节魔数头：`AURIGABK\x00\x01`。
pub const BACKUP_MAGIC: &[u8; 10] = b"AURIGABK\x00\x01";

/// 备份封包当前格式版本号。
pub const BACKUP_FORMAT_VERSION: u32 = 1;

/// Manifest JSON 长度防 OOM 上限（64 KiB）。
pub const MAX_BACKUP_MANIFEST_BYTES: usize = 64 * 1024;

/// 本机节点密钥锚点文件名（驻留数据目录，严禁写入备份包内部）。
pub const NODE_ANCHOR_FILE: &str = "node_key.anchor";

/// 交互恢复终端必须输入的精确确认口令。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub const RESTORE_CONFIRM_PHRASE: &str = "RESTORE";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 备份封包 Manifest 元数据结构（JSON UTF-8 编码）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackupManifest {
    /// 封包格式版本号（当前为 `1`）。
    pub format_version: u32,
    /// 生成封包的 Auriga 产品版本。
    #[serde(default)]
    pub product_version: String,
    /// 创建时间戳（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 源宿主权威 `node_id`。
    pub node_id: String,
    /// 源节点身份密钥 SHA-256 指纹。
    pub identity_fingerprint: String,
    /// 打包时 `control.db` 的结构版本号。
    pub control_schema_version: u32,
    /// 一致性 `control.db` 二进制载荷的小写十六进制 SHA-256 摘要。
    pub control_db_sha256: String,
    /// 一致性 `control.db` 二进制载荷精确字节数。
    #[serde(default)]
    pub control_db_bytes: u64,
    /// 是否严格排除展示快照 `transcript.db`（必须为 `true`）。
    pub excludes_transcript_db: bool,
}

/// 已持久化节点密钥锚点对外脱敏摘要（仅暴露指纹，不暴露原始密钥种子）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeAnchorInfo {
    /// 与 `node_identity.identity_fingerprint` 对齐的 SHA-256 指纹。
    pub fingerprint: String,
    /// 是否由本次启动新建生成。
    pub generated_fresh: bool,
}

/// 备份校验通过后提取的只读摘要。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub struct VerifiedBackup {
    /// 封包 Manifest。
    pub manifest: BackupManifest,
    /// SQLite 载荷字节数。
    pub payload_byte_len: u64,
}

/// 恢复身份处置模式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub enum RestoreIdentityMode {
    /// 本机 `node_key.anchor` 匹配：保留原 `node_id` 与全部已配对设备。
    SameMachinePreserved,
    /// 跨机或锚点丢失/不匹配：已重置全新 `node_id` 与指纹并彻底清空旧 `paired_devices`。
    CrossMachineRotated,
}

/// 恢复完成后返回的权威结果摘要。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub struct RestoreOutcome {
    /// 身份处置模式。
    pub mode: RestoreIdentityMode,
    /// 恢复生效后的节点 `node_id`。
    pub node_id: String,
    /// 恢复生效后的节点密钥指纹。
    pub identity_fingerprint: String,
    /// 恢复完成后数据库中保留的已配对设备条数。
    pub paired_devices_count: usize,
    /// 覆盖前原库留存路径（若原目录存在 `control.db`）。
    pub pre_restore_backup_path: Option<PathBuf>,
}

/// 宿主在线一致性备份端口适配器（注入控制面 `AppConfig::host_backup_port`）。
pub struct HostBackupService {
    data_dir: PathBuf,
    control_store: Arc<SqliteControlStore>,
}

impl HostBackupService {
    /// 构造绑定数据目录与宿主 `SqliteControlStore` 的在线备份端口实现。
    #[must_use]
    pub const fn new(data_dir: PathBuf, control_store: Arc<SqliteControlStore>) -> Self {
        Self {
            data_dir,
            control_store,
        }
    }
}

impl HostBackupPort for HostBackupService {
    fn create_consistent_backup(
        &self,
        output_path: &str,
    ) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
        create_online_backup(
            &self.data_dir,
            self.control_store.as_ref(),
            Path::new(output_path),
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct NodeKeyAnchorFile {
    format_version: u32,
    key_seed_hex: String,
    fingerprint: String,
}

struct TempWorkspaceGuard(PathBuf);

impl TempWorkspaceGuard {
    fn create(base_dir: Option<&Path>, prefix: &str) -> Result<Self, String> {
        let root = base_dir.map_or_else(std::env::temp_dir, Path::to_path_buf);
        let pid = std::process::id();
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = root.join(format!("auriga-bak-{prefix}-{pid}-{seq}"));
        std::fs::create_dir_all(&dir)
            .map_err(|err| redact_error(&format!("创建隔离临时工作区失败：{err}")))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkspaceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn redact_error(msg: &str) -> String {
    redact_sensitive_text(msg)
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn generate_256bit_seed_hex() -> Result<(Vec<u8>, String), String> {
    let mut seed = Vec::with_capacity(32);
    for _ in 0..4 {
        let part = generate_host_boot_id()
            .map_err(|err| redact_error(&format!("读取系统安全随机源失败：{err}")))?;
        seed.extend_from_slice(&part.to_be_bytes());
    }
    let mut hex = String::with_capacity(64);
    for b in &seed {
        let _ = write!(hex, "{b:02x}");
    }
    Ok((seed, hex))
}

fn decode_hex_bytes(raw: &str) -> Option<Vec<u8>> {
    if !raw.len().is_multiple_of(2) || raw.is_empty() {
        return None;
    }
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    for chunk in raw.as_bytes().as_chunks::<2>().0 {
        let s = std::str::from_utf8(chunk).ok()?;
        let val = u8::from_str_radix(s, 16).ok()?;
        bytes.push(val);
    }
    Some(bytes)
}

fn write_anchor_file(anchor_path: &Path) -> Result<NodeAnchorInfo, String> {
    if let Some(parent) = anchor_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| redact_error(&format!("创建锚点父目录失败：{err}")))?;
    }
    let (seed, seed_hex) = generate_256bit_seed_hex()?;
    let fingerprint = sha256_hex(&seed);
    let file_obj = NodeKeyAnchorFile {
        format_version: 1,
        key_seed_hex: seed_hex,
        fingerprint: fingerprint.clone(),
    };
    let encoded = serde_json::to_vec_pretty(&file_obj)
        .map_err(|err| redact_error(&format!("序列化节点锚点失败：{err}")))?;
    write_restricted_file(anchor_path, &encoded)?;
    Ok(NodeAnchorInfo {
        fingerprint,
        generated_fresh: true,
    })
}

fn write_restricted_file(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|err| redact_error(&format!("写入受保护文件失败：{err}")))?;
    file.write_all(data)
        .and_then(|()| file.sync_all())
        .map_err(|err| redact_error(&format!("刷盘写入受保护文件失败：{err}")))?;
    Ok(())
}

/// 若数据目录存在合法 `node_key.anchor` 则读取并返回，否则不隐式创建。
///
/// # Errors
///
/// 锚点文件损坏或格式/指纹校验失败时返回脱敏错误文本。
pub fn read_node_anchor_if_exists(data_dir: &Path) -> Result<Option<NodeAnchorInfo>, String> {
    let anchor_path = data_dir.join(NODE_ANCHOR_FILE);
    if !anchor_path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read(&anchor_path)
        .map_err(|err| redact_error(&format!("读取节点密钥锚点失败：{err}")))?;
    let parsed: NodeKeyAnchorFile =
        serde_json::from_slice(&raw).map_err(|_| "节点密钥锚点文件损坏或格式无效".to_owned())?;
    let seed = decode_hex_bytes(&parsed.key_seed_hex)
        .ok_or_else(|| "节点密钥锚点格式校验失败".to_owned())?;
    let expected_fp = sha256_hex(&seed);
    if parsed.format_version != 1 || parsed.fingerprint != expected_fp {
        return Err("节点密钥锚点完整性校验失败".to_owned());
    }
    Ok(Some(NodeAnchorInfo {
        fingerprint: parsed.fingerprint,
        generated_fresh: false,
    }))
}

/// 加载既有或首次初始化持久化 `node_key.anchor`（供宿主启动建立节点身份锚点）。
///
/// # Errors
///
/// 现有锚点损坏或系统随机源/磁盘写失败时返回脱敏错误。
pub fn load_or_init_node_anchor(data_dir: &Path) -> Result<NodeAnchorInfo, String> {
    if let Some(existing) = read_node_anchor_if_exists(data_dir)? {
        return Ok(existing);
    }
    write_anchor_file(&data_dir.join(NODE_ANCHOR_FILE))
}

fn validate_backup_output_path(data_dir: &Path, output_path: &Path) -> Result<(), String> {
    if output_path.as_os_str().is_empty() || output_path.to_string_lossy().trim().is_empty() {
        return Err("备份输出路径不能为空".to_owned());
    }
    if output_path.is_dir() {
        return Err("备份输出路径不能指向已存在的目录".to_owned());
    }
    let canon_data = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let out_parent = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_out_parent =
        std::fs::canonicalize(out_parent).unwrap_or_else(|_| out_parent.to_path_buf());
    let protected = [
        "control.db",
        "control.db-wal",
        "control.db-shm",
        "transcript.db",
        "transcript.db-wal",
        "transcript.db-shm",
        "host.lock",
        NODE_ANCHOR_FILE,
    ];
    if canon_data == canon_out_parent
        && let Some(name) = output_path.file_name().and_then(|n| n.to_str())
        && protected.iter().any(|p| p.eq_ignore_ascii_case(name))
    {
        return Err("禁止将备份输出路径指向数据目录中的核心运行时文件".to_owned());
    }
    let live_ctrl = data_dir.join("control.db");
    if let (Ok(c_ctrl), Ok(c_out)) = (
        std::fs::canonicalize(&live_ctrl),
        std::fs::canonicalize(output_path),
    ) && c_ctrl == c_out
    {
        return Err("备份输出路径不能覆盖运行期 control.db".to_owned());
    }
    let canon_out_full = output_path.file_name().map_or_else(
        || canon_out_parent.clone(),
        |name| canon_out_parent.join(name),
    );
    for protected_dir in ["blobs", "keys"] {
        let canon_dir = std::fs::canonicalize(data_dir.join(protected_dir))
            .unwrap_or_else(|_| canon_data.join(protected_dir));
        if canon_out_full == canon_dir
            || canon_out_full.starts_with(&canon_dir)
            || output_path.starts_with(data_dir.join(protected_dir))
        {
            return Err(format!("禁止将备份写入 {protected_dir} 存储目录"));
        }
    }
    Ok(())
}

fn seal_backup_bundle(
    sqlite_payload_path: &Path,
    output_path: &Path,
    manifest: &BackupManifest,
) -> Result<u64, String> {
    if !manifest.excludes_transcript_db {
        return Err("内部状态错误：备份封包必须明确排除 transcript.db".to_owned());
    }
    let manifest_bytes = serde_json::to_vec(manifest)
        .map_err(|err| redact_error(&format!("序列化备份 Manifest 失败：{err}")))?;
    if manifest_bytes.len() > MAX_BACKUP_MANIFEST_BYTES {
        return Err("备份 Manifest 超出允许长度上限".to_owned());
    }
    let manifest_len_u32 =
        u32::try_from(manifest_bytes.len()).map_err(|_| "备份 Manifest 长度溢出".to_owned())?;

    let payload = std::fs::read(sqlite_payload_path)
        .map_err(|err| redact_error(&format!("读取导出的 SQLite 载荷失败：{err}")))?;
    if payload.is_empty() {
        return Err("导出的 SQLite 备份载荷不能为空".to_owned());
    }

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| redact_error(&format!("创建备份输出目录失败：{err}")))?;
    }

    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_out = output_path.with_extension(format!("auriga-tmp-{}-{seq}", std::process::id()));
    let write_res: Result<u64, String> = (|| {
        let mut f = File::create(&tmp_out)
            .map_err(|err| redact_error(&format!("创建备份临时文件失败：{err}")))?;
        f.write_all(BACKUP_MAGIC)
            .map_err(|err| redact_error(&format!("写入备份魔数失败：{err}")))?;
        f.write_all(&manifest_len_u32.to_be_bytes())
            .map_err(|err| redact_error(&format!("写入 Manifest 长度失败：{err}")))?;
        f.write_all(&manifest_bytes)
            .map_err(|err| redact_error(&format!("写入 Manifest 内容失败：{err}")))?;
        f.write_all(&payload)
            .map_err(|err| redact_error(&format!("写入 SQLite 载荷失败：{err}")))?;
        f.sync_all()
            .map_err(|err| redact_error(&format!("刷盘备份封包失败：{err}")))?;
        let total = BACKUP_MAGIC.len() + 4 + manifest_bytes.len() + payload.len();
        Ok(u64::try_from(total).unwrap_or(u64::MAX))
    })();

    let byte_len = match write_res {
        Ok(n) => n,
        Err(err) => {
            let _ = std::fs::remove_file(&tmp_out);
            return Err(err);
        }
    };

    if let Err(err) = replace_file_atomically(&tmp_out, output_path) {
        let _ = std::fs::remove_file(&tmp_out);
        return Err(err);
    }
    Ok(byte_len)
}

fn replace_file_atomically(src_tmp: &Path, dst: &Path) -> Result<(), String> {
    if std::fs::rename(src_tmp, dst).is_ok() {
        return Ok(());
    }
    // Windows 下若目标已存在但偶发占位导致直接重命名失败，先备份移除目标后再重命名并允许回滚。
    let _ = std::fs::remove_file(dst);
    std::fs::rename(src_tmp, dst).map_err(|err| redact_error(&format!("提交目标文件失败：{err}")))
}

fn build_result_from_manifest(
    output_path: &Path,
    manifest: &BackupManifest,
    byte_len: u64,
) -> HostBackupCreatedResult {
    HostBackupCreatedResult {
        output_path: output_path.to_string_lossy().into_owned(),
        node_id: manifest.node_id.clone(),
        identity_fingerprint: manifest.identity_fingerprint.clone(),
        control_schema_version: manifest.control_schema_version,
        control_db_sha256: manifest.control_db_sha256.clone(),
        byte_len,
    }
}

/// 在宿主运行期通过唯一控制面写线程生成一致性备份封包。
///
/// # Errors
///
/// 目标路径与数据核心文件碰撞返回 `InvalidRequest`；导出或写盘失败返回 `InternalUnavailable`。
pub fn create_online_backup(
    data_dir: &Path,
    control_store: &dyn ControlStore,
    output_path: &Path,
) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
    validate_backup_output_path(data_dir, output_path)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let work = TempWorkspaceGuard::create(None, "online")
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let exported_sqlite = work.path().join("control_export.sqlite");
    let meta = control_store
        .backup_online_to_path(&exported_sqlite)
        .map_err(|err| ContractErrorCategory::from(&err))?;

    let (node_id, identity_fingerprint) = if meta.node_id.trim().is_empty()
        || meta.identity_fingerprint.trim().is_empty()
    {
        let allow_fallback = resolve_allow_linux_keyfile_fallback(data_dir, false);
        let policy = build_keyvault_policy(data_dir, true, allow_fallback, None);
        if let Ok(Some(signing_key)) = load_node_key_if_exists(&policy) {
            let id_rec = control_store
                .get_or_init_node_identity(
                    &signing_key.metadata().derived_node_id,
                    &signing_key.metadata().fingerprint_sha256,
                    current_unix_ms(),
                )
                .map_err(|err| ContractErrorCategory::from(&err))?;
            (id_rec.node_id, id_rec.identity_fingerprint)
        } else {
            let anchor = load_or_init_node_anchor(data_dir)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let id_rec = control_store
                .get_or_init_node_identity("auriga-local", &anchor.fingerprint, current_unix_ms())
                .map_err(|err| ContractErrorCategory::from(&err))?;
            (id_rec.node_id, id_rec.identity_fingerprint)
        }
    } else {
        (meta.node_id, meta.identity_fingerprint)
    };

    let manifest = BackupManifest {
        format_version: BACKUP_FORMAT_VERSION,
        product_version: env!("CARGO_PKG_VERSION").to_owned(),
        created_at_ms: current_unix_ms(),
        node_id,
        identity_fingerprint,
        control_schema_version: meta.control_schema_version,
        control_db_sha256: meta.control_db_sha256,
        control_db_bytes: meta.byte_len,
        excludes_transcript_db: true,
    };
    let byte_len = seal_backup_bundle(&exported_sqlite, output_path, &manifest)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    Ok(build_result_from_manifest(output_path, &manifest, byte_len))
}

/// 在宿主离线状态下持 `DirectoryLock` 导出 `control.db` 一致性备份封包（严格拒绝空目录隐式建库）。
///
/// # Errors
///
/// 数据目录缺少有效 `control.db`、目录被运行期宿主占用或导出失败时返回脱敏错误。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn create_offline_backup(
    data_dir: &Path,
    output_path: &Path,
) -> Result<HostBackupCreatedResult, String> {
    validate_backup_output_path(data_dir, output_path)?;
    let db_path = data_dir.join("control.db");
    let Ok(meta_stat) = std::fs::metadata(&db_path) else {
        return Err("目标数据目录不存在 control.db，拒绝在空目录执行离线隐式建库".to_owned());
    };
    if meta_stat.len() == 0 {
        return Err("目标控制面数据库为空文件，无法执行备份".to_owned());
    }

    let lock_path = data_dir.join("host.lock");
    let _dir_lock =
        DirectoryLock::try_acquire(&lock_path, Some("auri-backup-offline")).map_err(|_| {
            "数据目录当前被其他活跃宿主持有独占锁，请优先使用在线热备或停机后重试".to_owned()
        })?;

    let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
        .map_err(|err| redact_error(&format!("打开离线控制面数据库失败：{err}")))?;

    let allow_fallback = resolve_allow_linux_keyfile_fallback(data_dir, false);
    let policy = build_keyvault_policy(data_dir, true, allow_fallback, None);
    let (key_node_id, key_fp) = if let Ok(Some(signing_key)) = load_node_key_if_exists(&policy) {
        (
            signing_key.metadata().derived_node_id.clone(),
            signing_key.metadata().fingerprint_sha256.clone(),
        )
    } else {
        let fp = read_node_anchor_if_exists(data_dir)?
            .map(|a| a.fingerprint)
            .unwrap_or_default();
        ("auriga-offline".to_owned(), fp)
    };

    let work = TempWorkspaceGuard::create(None, "offline")?;
    let exported_sqlite = work.path().join("control_export.sqlite");
    let meta = store
        .backup_online_to_path(&exported_sqlite)
        .map_err(|err| redact_error(&format!("导出控制面一致性副本失败：{err}")))?;
    store
        .shutdown()
        .map_err(|err| redact_error(&format!("关闭控制面数据库失败：{err}")))?;

    let node_id = if meta.node_id.trim().is_empty() {
        key_node_id
    } else {
        meta.node_id
    };
    let identity_fingerprint = if meta.identity_fingerprint.trim().is_empty() {
        key_fp
    } else {
        meta.identity_fingerprint
    };

    let manifest = BackupManifest {
        format_version: BACKUP_FORMAT_VERSION,
        product_version: env!("CARGO_PKG_VERSION").to_owned(),
        created_at_ms: current_unix_ms(),
        node_id,
        identity_fingerprint,
        control_schema_version: meta.control_schema_version,
        control_db_sha256: meta.control_db_sha256,
        control_db_bytes: meta.byte_len,
        excludes_transcript_db: true,
    };
    let byte_len = seal_backup_bundle(&exported_sqlite, output_path, &manifest)?;
    Ok(build_result_from_manifest(output_path, &manifest, byte_len))
}

fn read_and_unpack_to_staging(
    input_path: &Path,
    staging_sqlite_path: &Path,
) -> Result<(BackupManifest, u64, bool), String> {
    let mut file = File::open(input_path)
        .map_err(|err| redact_error(&format!("无法打开备份封包文件：{err}")))?;

    let mut magic = [0_u8; 10];
    file.read_exact(&mut magic)
        .map_err(|_| "备份文件过短或魔数头缺失".to_owned())?;
    if &magic != BACKUP_MAGIC {
        return Err("备份封包魔数头不匹配，非法的 Auriga 备份文件".to_owned());
    }

    let mut len_buf = [0_u8; 4];
    file.read_exact(&mut len_buf)
        .map_err(|_| "备份 Manifest 长度头读取失败".to_owned())?;
    let manifest_len = usize::try_from(u32::from_be_bytes(len_buf))
        .map_err(|_| "Manifest 长度超出平台范围".to_owned())?;
    if manifest_len == 0 || manifest_len > MAX_BACKUP_MANIFEST_BYTES {
        return Err(format!(
            "备份 Manifest 长度非法（{manifest_len} 字节，允许上限 {MAX_BACKUP_MANIFEST_BYTES} 字节）"
        ));
    }

    let mut manifest_raw = vec![0_u8; manifest_len];
    file.read_exact(&mut manifest_raw)
        .map_err(|_| "备份 Manifest 正文截断".to_owned())?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_raw)
        .map_err(|_| "备份 Manifest JSON 解析失败".to_owned())?;

    if manifest.format_version != BACKUP_FORMAT_VERSION {
        return Err(format!(
            "不支持的备份封包格式版本：{}",
            manifest.format_version
        ));
    }
    if !manifest.excludes_transcript_db {
        return Err("安全策略拒绝：备份封包未标记 excludes_transcript_db = true".to_owned());
    }
    if manifest.control_schema_version == 0 {
        return Err("备份 Manifest 中 control_schema_version 非法".to_owned());
    }

    // 流式写出 SQLite 载荷至隔离文件并同步累加 SHA-256，防止在校验失败时留下过大常驻缓冲或残留文件。
    let mut hasher = Sha256::new();
    let mut total_payload = 0_u64;
    let mut out_file = File::create(staging_sqlite_path)
        .map_err(|err| redact_error(&format!("创建隔离校验库失败：{err}")))?;
    let mut chunk = vec![0_u8; 32 * 1024];
    loop {
        let n = file
            .read(&mut chunk)
            .map_err(|err| redact_error(&format!("读取备份 SQLite 载荷失败：{err}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
        out_file
            .write_all(&chunk[..n])
            .map_err(|err| redact_error(&format!("写入隔离校验库失败：{err}")))?;
        total_payload = total_payload.saturating_add(u64::try_from(n).unwrap_or(0));
    }
    out_file
        .sync_all()
        .map_err(|err| redact_error(&format!("刷新隔离校验库失败：{err}")))?;
    drop(out_file);

    if total_payload == 0 {
        return Err("备份 SQLite 载荷为空，已拒绝".to_owned());
    }
    if manifest.control_db_bytes > 0 && total_payload != manifest.control_db_bytes {
        return Err(format!(
            "备份载荷字节长度与 Manifest 不匹配（期望 {}，实际 {}）",
            manifest.control_db_bytes, total_payload
        ));
    }

    let digest = hasher.finalize();
    let mut actual_sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(actual_sha256, "{b:02x}");
    }
    if actual_sha256 != manifest.control_db_sha256 {
        return Err("备份封包 SHA-256 摘要校验失败：载荷可能已遭篡改或损坏".to_owned());
    }

    let (payload_ver, identity) =
        inspect_staged_sqlite_readonly(staging_sqlite_path).map_err(|err| err.to_string())?;
    if payload_ver != manifest.control_schema_version {
        return Err(format!(
            "备份 Manifest 版本（v{}）与实际 SQLite 载荷版本（v{payload_ver}）不一致",
            manifest.control_schema_version
        ));
    }
    if let Some(id) = &identity
        && (id.node_id != manifest.node_id
            || id.identity_fingerprint != manifest.identity_fingerprint)
    {
        return Err("备份清单与载荷中的节点身份不一致".to_owned());
    }
    Ok((manifest, total_payload, identity.is_some()))
}

/// 校验备份封包的魔数、防 OOM Manifest、SHA-256 摘要以及内部 SQLite 完整性与版本兼容性。
///
/// # Errors
///
/// 校验不通过或文件读取失败时返回脱敏错误文本，不遗留临时目录。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn verify_backup(input_path: &Path) -> Result<VerifiedBackup, String> {
    let work = TempWorkspaceGuard::create(None, "verify")?;
    let staged = work.path().join("verify.sqlite");
    let (manifest, payload_byte_len, _) = read_and_unpack_to_staging(input_path, &staged)?;
    Ok(VerifiedBackup {
        manifest,
        payload_byte_len,
    })
}

/// 在真实终端上下文下执行交互式备份恢复（按默认策略启用真实平台密钥保管校验）。
///
/// # Errors
///
/// 非交互终端、输入确认词不匹配 `"RESTORE"`、宿主占用锁、密钥保管策略拒绝或恢复校验失败时返回脱敏错误。
#[cfg(feature = "test-support")]
pub fn restore_backup(
    data_dir: &Path,
    input_path: &Path,
    is_terminal: bool,
) -> Result<RestoreOutcome, String> {
    let allow_fallback = resolve_allow_linux_keyfile_fallback(data_dir, false);
    let policy = build_keyvault_policy(data_dir, true, allow_fallback, None);
    restore_backup_with_policy(data_dir, input_path, is_terminal, &policy)
}

/// 使用显式 [`KeyVaultPolicy`] 在真实终端上下文下执行交互式备份恢复。
///
/// # Errors
///
/// 非交互终端、输入确认词不匹配 `"RESTORE"`、宿主占用锁、密钥保管策略拒绝或恢复校验失败时返回脱敏错误。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn restore_backup_with_policy(
    data_dir: &Path,
    input_path: &Path,
    is_terminal: bool,
    keyvault_policy: &KeyVaultPolicy,
) -> Result<RestoreOutcome, String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    restore_backup_with_policy_and_terminal(
        data_dir,
        input_path,
        is_terminal,
        keyvault_policy,
        &mut reader,
        &mut writer,
    )
}

fn prompt_restore_confirmation(
    manifest: &BackupManifest,
    mode: RestoreIdentityMode,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<(), String> {
    let fp_prefix: String = manifest.identity_fingerprint.chars().take(12).collect();
    let mode_desc = match mode {
        RestoreIdentityMode::SameMachinePreserved => {
            "同机恢复（保留原 nodeId 与已配对设备 paired_devices）"
        }
        RestoreIdentityMode::CrossMachineRotated => {
            "跨机/缺失锚点恢复（将重置生成全新 nodeId 并清空原 paired_devices）"
        }
    };
    writeln!(
        writer,
        "警告：即将从备份恢复 Auriga 控制面数据库（control.db），展示快照 transcript.db 将保持不动。"
    )
    .map_err(|err| redact_error(&format!("写入终端提示失败：{err}")))?;
    writeln!(
        writer,
        "备份摘要：来源节点 nodeId={}, 指纹前缀={}, control.db v{}, 恢复模式={}",
        manifest.node_id, fp_prefix, manifest.control_schema_version, mode_desc
    )
    .map_err(|err| redact_error(&format!("写入终端摘要失败：{err}")))?;
    write!(
        writer,
        "如确认执行恢复，请精确输入 {RESTORE_CONFIRM_PHRASE} 后回车: "
    )
    .map_err(|err| redact_error(&format!("写入终端确认提示失败：{err}")))?;
    writer
        .flush()
        .map_err(|err| redact_error(&format!("刷新终端输出失败：{err}")))?;

    let mut line = String::new();
    let read_bytes = reader
        .read_line(&mut line)
        .map_err(|err| redact_error(&format!("读取终端确认输入失败：{err}")))?;
    if read_bytes == 0 || line.trim_end_matches(['\r', '\n']) != RESTORE_CONFIRM_PHRASE {
        return Err(
            "恢复确认口令不匹配（必须精确输入 RESTORE），已中止且原库未受任何改动".to_owned(),
        );
    }
    Ok(())
}

fn install_restored_control_db(
    data_dir: &Path,
    clean_export_db: &Path,
    now_ms: i64,
) -> Result<Option<PathBuf>, String> {
    // 1. 先在目标挂载点就位并刷盘临时恢复库，确保磁盘空间充足后再触碰原有 control.db。
    let tmp_install = data_dir.join(format!("control.db.restore-tmp-{now_ms}"));
    {
        let mut src = File::open(clean_export_db)
            .map_err(|err| redact_error(&format!("打开干净导出控制面库失败：{err}")))?;
        let mut dst = File::create(&tmp_install)
            .map_err(|err| redact_error(&format!("创建临时控制面数据库文件失败：{err}")))?;
        std::io::copy(&mut src, &mut dst)
            .map_err(|err| redact_error(&format!("写入临时控制面数据库文件失败：{err}")))?;
        dst.sync_all()
            .map_err(|err| redact_error(&format!("刷盘临时控制面数据库文件失败：{err}")))?;
    }

    // 2. 留存旧库副本并清除陈旧伴生文件。
    let target_ctrl_db = data_dir.join("control.db");
    let pre_restore_backup_path = if target_ctrl_db.exists() {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let bak_name = format!("control.db.pre-restore.{now_ms}-{seq}");
        let bak_path = data_dir.join(bak_name);
        std::fs::rename(&target_ctrl_db, &bak_path)
            .map_err(|err| redact_error(&format!("留存恢复前 control.db 副本失败：{err}")))?;
        Some(bak_path)
    } else {
        None
    };

    for stale_suffix in ["control.db-wal", "control.db-shm"] {
        let stale_path = data_dir.join(stale_suffix);
        if stale_path.exists() {
            let _ = std::fs::remove_file(stale_path);
        }
    }

    replace_file_atomically(&tmp_install, &target_ctrl_db)?;
    Ok(pre_restore_backup_path)
}

/// 可注入模拟交互终端流（默认禁用硬件密钥污染，供单元测试与隔离校验）的恢复入口。
///
/// # Errors
///
/// 当非交互终端调用、输入封包不存在、目录被运行中宿主锁定、确认口令不匹配或校验异常时返回脱敏错误。
#[cfg(feature = "test-support")]
pub fn restore_backup_with_terminal(
    data_dir: &Path,
    input_path: &Path,
    is_terminal: bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<RestoreOutcome, String> {
    let allow_fallback = resolve_allow_linux_keyfile_fallback(data_dir, false);
    let policy = build_keyvault_policy(data_dir, false, allow_fallback, None);
    restore_backup_with_policy_and_terminal(
        data_dir,
        input_path,
        is_terminal,
        &policy,
        reader,
        writer,
    )
}

struct StagedRestoreIdentity {
    existing_key: Option<auriga_platform::keyvault::PlatformSigningKey>,
    existing_anchor: Option<NodeAnchorInfo>,
    mode: RestoreIdentityMode,
}

fn detect_restore_identity_mode(
    data_dir: &Path,
    keyvault_policy: &KeyVaultPolicy,
    manifest: &BackupManifest,
    has_identity: bool,
) -> Result<StagedRestoreIdentity, String> {
    let existing_key = load_node_key_if_exists(keyvault_policy)
        .map_err(|err| redact_error(&format!("检查本机节点密钥保管失败：{err}")))?;
    let existing_anchor = if existing_key.is_none() {
        read_node_anchor_if_exists(data_dir)?
    } else {
        None
    };

    let is_same_machine = if let Some(ref key) = existing_key {
        !manifest.identity_fingerprint.trim().is_empty()
            && key.metadata().fingerprint_sha256 == manifest.identity_fingerprint
    } else {
        existing_anchor.as_ref().is_some_and(|anchor| {
            !manifest.identity_fingerprint.trim().is_empty()
                && anchor.fingerprint == manifest.identity_fingerprint
        })
    };
    let mode = if has_identity && is_same_machine {
        RestoreIdentityMode::SameMachinePreserved
    } else {
        RestoreIdentityMode::CrossMachineRotated
    };
    Ok(StagedRestoreIdentity {
        existing_key,
        existing_anchor,
        mode,
    })
}

fn apply_restore_identity(
    staged_store: &SqliteControlStore,
    keyvault_policy: &KeyVaultPolicy,
    manifest: &BackupManifest,
    detected: &StagedRestoreIdentity,
    now_ms: i64,
) -> Result<(String, String), String> {
    let is_same_machine = detected.mode == RestoreIdentityMode::SameMachinePreserved;
    if let Some(key) = detected.existing_key.as_ref().filter(|_| is_same_machine) {
        let node_id = if manifest.node_id.trim().is_empty() {
            key.metadata().derived_node_id.clone()
        } else {
            manifest.node_id.clone()
        };
        let id_rec = staged_store
            .get_or_init_node_identity(&node_id, &key.metadata().fingerprint_sha256, now_ms)
            .map_err(|err| redact_error(&format!("校验隔离恢复身份失败：{err}")))?;
        Ok((id_rec.node_id, id_rec.identity_fingerprint))
    } else if let Some(anchor) = detected
        .existing_anchor
        .as_ref()
        .filter(|_| is_same_machine)
    {
        let node_id = if manifest.node_id.trim().is_empty() {
            "auriga-local".to_owned()
        } else {
            manifest.node_id.clone()
        };
        let id_rec = staged_store
            .get_or_init_node_identity(&node_id, &anchor.fingerprint, now_ms)
            .map_err(|err| redact_error(&format!("校验隔离恢复身份失败：{err}")))?;
        Ok((id_rec.node_id, id_rec.identity_fingerprint))
    } else {
        let rotated_key = rotate_node_key(keyvault_policy)
            .map_err(|err| redact_error(&format!("跨机恢复轮转平台节点密钥失败：{err}")))?;
        let new_node_id = rotated_key.metadata().derived_node_id.clone();
        let new_fp = rotated_key.metadata().fingerprint_sha256.clone();
        let rotated = staged_store
            .rotate_node_identity_and_clear_paired_devices(&new_node_id, &new_fp, now_ms)
            .map_err(|err| {
                redact_error(&format!("跨机恢复旋转节点身份并清空配对设备失败：{err}"))
            })?;
        Ok((rotated.node_id, rotated.identity_fingerprint))
    }
}

/// 可同时注入 [`KeyVaultPolicy`] 与模拟交互终端流的备份恢复主入口。
///
/// - 同机持有与备份 Manifest 一致的真实节点 P-256 密钥时保留原 `nodeId` 与 `paired_devices`；
/// - 跨机或本地不存在匹配密钥时，通过 `rotate_node_key` 原子轮转生成全新 P-256 密钥与确定性 `nodeId`，并在事务中彻底清空原 `paired_devices`。
///
/// # Errors
///
/// 当非交互终端调用、输入封包不存在、目录被运行中宿主锁定、密钥保管策略拒绝、确认口令不匹配或封包校验/迁移失败时返回脱敏错误，且原库与原密钥保持零改写。
#[cfg_attr(
    not(feature = "test-support"),
    allow(dead_code, reason = "与 auri 二进制共用，仅管理命令入口调用")
)]
pub fn restore_backup_with_policy_and_terminal(
    data_dir: &Path,
    input_path: &Path,
    is_terminal: bool,
    keyvault_policy: &KeyVaultPolicy,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> Result<RestoreOutcome, String> {
    if !is_terminal {
        return Err(
            "安全拒启：auri backup restore 必须在交互式终端（TTY）运行并由本人键入 RESTORE 确认"
                .to_owned(),
        );
    }
    if !input_path.is_file() {
        return Err("备份封包文件不存在".to_owned());
    }

    std::fs::create_dir_all(data_dir)
        .map_err(|err| redact_error(&format!("创建或访问数据目录失败：{err}")))?;
    let lock_path = data_dir.join("host.lock");
    let _dir_lock =
        DirectoryLock::try_acquire(&lock_path, Some("auri-backup-restore")).map_err(|_| {
            "目标数据目录当前正被活跃宿主进程锁定，禁止在线直接覆写控制面数据库（请先 stop 宿主）"
                .to_owned()
        })?;

    let work = TempWorkspaceGuard::create(None, "restore")?;
    let staged_raw_db = work.path().join("staged_control.db");
    let (manifest, _, has_identity) = read_and_unpack_to_staging(input_path, &staged_raw_db)?;

    let staged_store = SqliteControlStore::open(
        &staged_raw_db,
        ControlStoreConfig {
            queue_capacity: 64,
            max_backups: 1,
        },
    )
    .map_err(|err| map_init_error("在隔离工作区打开并迁移备份库失败", &err))?;

    let detected =
        match detect_restore_identity_mode(data_dir, keyvault_policy, &manifest, has_identity) {
            Ok(res) => res,
            Err(err) => {
                let _ = staged_store.shutdown();
                return Err(err);
            }
        };

    if let Err(err) = prompt_restore_confirmation(&manifest, detected.mode, reader, writer) {
        let _ = staged_store.shutdown();
        return Err(err);
    }

    staged_store
        .0
        .clear_extensions_for_restore()
        .map_err(|_| "清理恢复库扩展授权失败".to_owned())?;
    let now_ms = current_unix_ms();
    let (effective_node_id, effective_fingerprint) = match apply_restore_identity(
        &staged_store,
        keyvault_policy,
        &manifest,
        &detected,
        now_ms,
    ) {
        Ok(ids) => ids,
        Err(err) => {
            let _ = staged_store.shutdown();
            return Err(err);
        }
    };

    let paired_devices_count = staged_store
        .list_paired_device_records()
        .map_err(|err| redact_error(&format!("读取恢复后已配对设备数失败：{err}")))?
        .len();

    let clean_export_db = work.path().join("clean_restored_control.db");
    staged_store
        .backup_online_to_path(&clean_export_db)
        .map_err(|err| redact_error(&format!("导出干净单文件恢复库失败：{err}")))?;
    staged_store
        .shutdown()
        .map_err(|err| redact_error(&format!("关闭隔离恢复写线程失败：{err}")))?;

    let pre_restore_backup_path = install_restored_control_db(data_dir, &clean_export_db, now_ms)?;

    Ok(RestoreOutcome {
        mode: detected.mode,
        node_id: effective_node_id,
        identity_fingerprint: effective_fingerprint,
        paired_devices_count,
        pre_restore_backup_path,
    })
}

fn map_init_error(prefix: &str, err: &ControlStoreInitError) -> String {
    redact_error(&format!("{prefix}：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_control_plane::ports::control_store::{
        PairedDeviceRecord, SessionRecord, WorkspaceRecord,
    };
    use auriga_control_store::CURRENT_CONTROL_SCHEMA_VERSION;
    use std::io::Cursor;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(tag: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "auriga-backup-unit-{tag}-{}-{seq}",
                std::process::id()
            ));
            std::fs::create_dir_all(&p).unwrap_or_else(|e| panic!("{e}"));
            Self(p)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn seed_extension(store: &SqliteControlStore) {
        use auriga_control_store::{
            PersistentIdempotencyEntry,
            extensions::{Mutation, Policy},
        };
        store
            .0
            .change_extension(Mutation {
                id: "counter".into(),
                policy: Policy {
                    enabled: true,
                    revision: 1,
                    grants: vec![(1, 1)],
                    ..Policy::default()
                },
                receipt: PersistentIdempotencyEntry {
                    client_id: "local:owner".into(),
                    request_id: "backup-test".into(),
                    fingerprint: "fp".into(),
                    created_at_ms: 1,
                    receipt: auriga_control_store::Receipt::ReadOnlyExtension {
                        extension_id: "counter".into(),
                        revision: Some(1),
                        version: "1".into(),
                        subscriptions: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                        enabled: true,
                        grants: vec![auriga_protocol::ExtensionKind::TurnCompleted],
                        pending: 0,
                        failures: 0,
                        received: 0,
                        enqueue_errors: 0,
                    },
                },
                max_per_client: 512,
                prune_before_ms: 0,
            })
            .unwrap();
        store
            .0
            .publish_extension("old".into(), 1, vec![("counter".into(), 1)])
            .unwrap();
        assert_eq!(
            store.0.extension_policy("counter".into()).unwrap().pending,
            1
        );
    }
    fn assert_no_extensions(dir: &Path, same_identity: bool) {
        use auriga_control_store::{PersistentIdempotencyLookup as Hit, Receipt};
        let store = SqliteControlStore::open(dir.join("control.db"), ControlStoreConfig::default())
            .unwrap();
        assert_eq!(
            store.0.extension_policy("counter".into()).unwrap(),
            auriga_control_store::extensions::Policy::default()
        );
        assert_eq!(
            store
                .0
                .check_persistent_idempotency("local:owner", "backup-test", "fp", 3, 100)
                .unwrap(),
            Hit::Fresh
        );
        assert_eq!(
            store
                .0
                .check_persistent_idempotency("local:owner", "ordinary", "same", 3, 100)
                .unwrap(),
            if same_identity {
                Hit::Replay(Receipt::SessionRename {
                    session_id: "before-backup".into(),
                })
            } else {
                Hit::Fresh
            }
        );
        assert!(
            !store
                .0
                .has_persistent_key("local:owner", "backup-test", 3, 100)
                .unwrap()
        );
        assert_eq!(
            store
                .0
                .has_persistent_key("local:owner", "ordinary", 3, 100)
                .unwrap(),
            same_identity
        );
        store.shutdown().unwrap();
    }
    fn prepare_backup_test_fixture(
        root: &Path,
        data_dir: &Path,
        policy: &KeyVaultPolicy,
    ) -> (String, String, PathBuf, PathBuf) {
        let node_key = auriga_platform::keyvault::load_or_init_node_key(policy)
            .unwrap_or_else(|e| panic!("{e}"));
        let orig_node_id = node_key.metadata().derived_node_id.clone();
        let orig_fp = node_key.metadata().fingerprint_sha256.clone();

        let db_path = data_dir.join("control.db");
        let store = SqliteControlStore::open(&db_path, ControlStoreConfig::default())
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .get_or_init_node_identity(&orig_node_id, &orig_fp, 100)
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .register_workspace(WorkspaceRecord {
                workspace_id: "ws-1".to_owned(),
                canonical_path: "D:/ws/1".to_owned(),
                display_name: "WS 1".to_owned(),
                created_at_ms: 100,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .create_session(SessionRecord {
                session_id: "sess-bak-1".to_owned(),
                workspace_id: "ws-1".to_owned(),
                harness_id: "mock".to_owned(),
                native_session_id: None,
                title: Some("Saved".to_owned()),
                archived: false,
                created_at_ms: 100,
                updated_at_ms: 100,
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        store
            .upsert_paired_device_record(PairedDeviceRecord {
                device_id: "dev-keep".to_owned(),
                role: "client".to_owned(),
                public_key_b64: "cGs=".to_owned(),
                auth_generation: 1,
                revoked: false,
                push_target_id: None,
                record_signature: Some("sig".to_owned()),
                updated_at_ms: 100,
            })
            .unwrap_or_else(|e| panic!("{e}"));
        seed_extension(&store);
        store
            .0
            .record_persistent_idempotency(
                auriga_control_store::PersistentIdempotencyEntry {
                    client_id: "local:owner".into(),
                    request_id: "ordinary".into(),
                    fingerprint: "same".into(),
                    created_at_ms: 2,
                    receipt: auriga_control_store::Receipt::SessionRename {
                        session_id: "before-backup".into(),
                    },
                },
                512,
                0,
            )
            .unwrap();
        let transcript_marker = data_dir.join("transcript.db");
        std::fs::write(&transcript_marker, b"KEEP-TRANSCRIPT").unwrap_or_else(|e| panic!("{e}"));

        assert!(matches!(
            create_online_backup(data_dir, &store, &db_path),
            Err(ContractErrorCategory::InvalidRequest)
        ));
        assert!(matches!(
            create_online_backup(
                data_dir,
                &store,
                &data_dir.join("keys").join("bak.aurigabk")
            ),
            Err(ContractErrorCategory::InvalidRequest)
        ));
        let bak_path = root.join("online.aurigabk");
        let created =
            create_online_backup(data_dir, &store, &bak_path).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(created.node_id, orig_node_id);
        assert_eq!(created.identity_fingerprint, orig_fp);
        assert_eq!(
            created.control_schema_version,
            CURRENT_CONTROL_SCHEMA_VERSION
        );
        store.shutdown().unwrap_or_else(|e| panic!("{e}"));

        (orig_node_id, orig_fp, bak_path, transcript_marker)
    }

    #[test]
    fn backup_pack_verify_tamper_oom_guard_and_same_vs_cross_machine_restore() {
        let dir = TestDir::new("all");
        let data_dir = dir.0.join("data");
        std::fs::create_dir_all(&data_dir).unwrap_or_else(|e| panic!("{e}"));

        let policy = build_keyvault_policy(&data_dir, false, true, None);
        let (orig_node_id, orig_fp, bak_path, transcript_marker) =
            prepare_backup_test_fixture(&dir.0, &data_dir, &policy);

        // 2. 合法校验与篡改/超限负向检查：
        let verified = verify_backup(&bak_path).unwrap_or_else(|e| panic!("{e}"));
        assert!(verified.manifest.excludes_transcript_db);
        assert_eq!(verified.manifest.node_id, orig_node_id);

        for field in [&orig_node_id, &orig_fp] {
            let mut bytes = std::fs::read(&bak_path).expect("fixture");
            let offset = bytes
                .windows(field.len())
                .position(|s| s == field.as_bytes())
                .expect("manifest field");
            bytes[offset] = if bytes[offset] == b'a' { b'b' } else { b'a' };
            let mismatched = dir.0.join("mismatched.aurigabk");
            std::fs::write(&mismatched, bytes).expect("fixture");
            let err = verify_backup(&mismatched).expect_err("mismatched identity");
            assert!(err.contains("节点身份不一致"));
        }

        // 65537 字节长度头防 OOM：
        let oom_path = dir.0.join("oom.aurigabk");
        let mut oom_bytes = std::fs::read(&bak_path).unwrap_or_else(|e| panic!("{e}"));
        oom_bytes[10..14].copy_from_slice(&(65_537_u32).to_be_bytes());
        std::fs::write(&oom_path, &oom_bytes).unwrap_or_else(|e| panic!("{e}"));
        let err = verify_backup(&oom_path).expect_err("oom backup must be rejected");
        assert!(err.contains("65537"));

        // 非交互拒绝：
        let mut empty_in = Cursor::new(b"RESTORE\n");
        let mut sink_out = Vec::new();
        assert!(
            restore_backup_with_policy_and_terminal(
                &data_dir,
                &bak_path,
                false,
                &policy,
                &mut empty_in,
                &mut sink_out
            )
            .is_err()
        );

        // 3. 同机保留恢复（保留原 node_id、paired_devices 与外部 transcript.db）：
        let mut ok_in = Cursor::new(b"RESTORE\n");
        let same_res = restore_backup_with_policy_and_terminal(
            &data_dir,
            &bak_path,
            true,
            &policy,
            &mut ok_in,
            &mut sink_out,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_no_extensions(&data_dir, true);
        assert_eq!(same_res.mode, RestoreIdentityMode::SameMachinePreserved);
        assert_eq!(same_res.node_id, orig_node_id);
        assert_eq!(same_res.identity_fingerprint, orig_fp);
        assert_eq!(same_res.paired_devices_count, 1);
        assert!(same_res.pre_restore_backup_path.is_some());
        assert_eq!(
            std::fs::read(&transcript_marker).unwrap_or_default(),
            b"KEEP-TRANSCRIPT"
        );

        // 4. 跨机/丢锚点恢复（清空旧 paired_devices 并轮转生成全新 P-256 密钥与派生 nodeId）：
        let cross_dir = dir.0.join("cross_data");
        std::fs::create_dir_all(&cross_dir).unwrap_or_else(|e| panic!("{e}"));
        let cross_policy = build_keyvault_policy(&cross_dir, false, true, None);
        let mut cross_in = Cursor::new(b"RESTORE\n");
        let cross_res = restore_backup_with_policy_and_terminal(
            &cross_dir,
            &bak_path,
            true,
            &cross_policy,
            &mut cross_in,
            &mut sink_out,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_no_extensions(&cross_dir, false);
        assert_eq!(cross_res.mode, RestoreIdentityMode::CrossMachineRotated);
        assert_ne!(cross_res.node_id, orig_node_id);
        assert_ne!(cross_res.identity_fingerprint, orig_fp);
        assert_eq!(cross_res.paired_devices_count, 0);
        let rotated_loaded = load_node_key_if_exists(&cross_policy)
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("跨机恢复后目标目录必须落地新节点 P-256 密钥");
        assert_eq!(rotated_loaded.metadata().derived_node_id, cross_res.node_id);
        assert_eq!(
            rotated_loaded.metadata().fingerprint_sha256,
            cross_res.identity_fingerprint
        );
    }
}
