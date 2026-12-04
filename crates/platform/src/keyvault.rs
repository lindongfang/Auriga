//! 跨三平台（Windows / macOS / Linux）节点与桌面设备 P-256 密钥保管、指纹派生与内存清零原语。
//!
//! # 安全边界
//!
//! - 严格保持同步阻塞实现与零 `tokio` / `rusqlite` / `tracing` 依赖；
//! - 公钥导出、跨节点比对与 `nodeId` 派生统一基于标准 SubjectPublicKeyInfo（SPKI）DER：
//!   `fingerprint = hex_lower(SHA-256(spki_der))`，`nodeId = "node_" + fingerprint[0..32]`；
//! - 软件密钥材料在内存中统一包裹 `zeroize::Zeroizing`，Windows DPAPI 系统分配明文在 `LocalFree` 前先清零；
//! - Linux 无桌面 Secret Service 时默认拒绝启动，仅在显式授权后允许经 `O_NOFOLLOW` + `fstat` 核验的 `0600` 文件降级；
//! - `PlatformSigningKey`、`StoredKeyMetadata` 与错误输出均严禁泄漏原始私钥或 PEM/PKCS#8 密文。

use std::fmt;
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use p256::SecretKey;
use p256::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::pkcs8::{
    DecodePrivateKey as _, DecodePublicKey as _, EncodePrivateKey as _, EncodePublicKey as _,
};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::error::PlatformError;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 密钥用途分类（按用途隔离存储槽位与派生熵）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyPurpose {
    /// 宿主节点权威身份密钥（用于派生 `nodeId` 与签署持久化信任账本记录）。
    NodeIdentity,
    /// 桌面工作台设备身份密钥（用于签署远程设备 JWS 断言）。
    DesktopDevice,
}

impl KeyPurpose {
    /// 返回用于文件命名与密钥槽位标识的规范短名称。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NodeIdentity => "node_identity",
            Self::DesktopDevice => "desktop_device",
        }
    }
}

/// 平台密钥实际生效的底层保护级别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyProtectionLevel {
    /// 受硬件安全芯片不可导出保护（Windows CNG TPM / macOS Secure Enclave）。
    HardwareNonExportable,
    /// 受操作系统用户态密钥保护（Windows 当前用户 DPAPI / macOS 登录钥匙串 / Linux Secret Service）。
    OsProtectedUserStore,
    /// 显式降级或测试隔离的严格 `0600` 本地密钥文件保护。
    DegradedKeyFile,
}

/// 平台密钥保管加载与初始化策略。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyVaultPolicy {
    /// 宿主本地应用数据目录（用于隔离不同实例/节点的密钥与熵绑定）。
    pub data_dir: PathBuf,
    /// Linux 无可用桌面 Secret Service 时是否显式允许降级到严格 `0600` 密钥文件（默认 `false`）。
    pub allow_linux_keyfile_fallback: bool,
    /// 是否优先探测硬件不可导出安全模块（生产默认 `true`；测试隔离可设为 `false` 避免污染本机 TPM/钥匙串）。
    pub prefer_hardware: bool,
    /// 可选隔离命名空间（非 `None` 时强制隔离存储槽位，用于并行测试）。
    pub isolated_namespace: Option<String>,
    /// 测试/受控环境可注入的 `secret-tool` 模拟桩可执行路径（不经 Shell 执行）。
    pub secret_tool_override: Option<PathBuf>,
}

impl KeyVaultPolicy {
    /// 为指定数据目录构造生产默认策略（优先硬件、默认禁用 Linux 密钥文件降级）。
    #[must_use]
    pub fn for_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: true,
            isolated_namespace: None,
            secret_tool_override: None,
        }
    }
}

/// 脱敏后的已加载密钥公开元数据（仅含公钥、指纹、派生 `nodeId` 与保护级别，绝不含私钥）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredKeyMetadata {
    /// 密钥用途。
    pub purpose: KeyPurpose,
    /// ASN.1 `SubjectPublicKeyInfo` (SPKI) DER 编码公钥。
    pub spki_der: Vec<u8>,
    /// 标准 Base64 编码的 SPKI DER 公钥。
    pub spki_b64: String,
    /// `SHA-256(spki_der)` 64 位小写十六进制指纹。
    pub fingerprint_sha256: String,
    /// 由指纹确定性派生的权威 `nodeId`（`node_<fp[0..32]>`）。
    pub derived_node_id: String,
    /// 实际生效的密钥保护级别。
    pub protection_level: KeyProtectionLevel,
}

/// 跨三平台统一 P-256 签名密钥句柄。
pub struct PlatformSigningKey {
    metadata: StoredKeyMetadata,
    backend: SigningBackend,
}

enum SigningBackend {
    SoftwarePkcs8 {
        pkcs8_der: Zeroizing<Vec<u8>>,
    },
    #[cfg(windows)]
    WindowsNCrypt {
        key_name: String,
        #[allow(dead_code)]
        slot_dir: PathBuf,
    },
    #[cfg(target_os = "macos")]
    MacOsSecureEnclave {
        tag: String,
    },
}

impl fmt::Debug for PlatformSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformSigningKey")
            .field("purpose", &self.metadata.purpose)
            .field("fingerprint_sha256", &self.metadata.fingerprint_sha256)
            .field("derived_node_id", &self.metadata.derived_node_id)
            .field("protection_level", &self.metadata.protection_level)
            .field("backend", &"[REDACTED]")
            .finish()
    }
}

impl PlatformSigningKey {
    /// 返回脱敏公开元数据。
    #[must_use]
    pub const fn metadata(&self) -> &StoredKeyMetadata {
        &self.metadata
    }

    /// 使用 ES256（ECDSA P-256 + SHA-256）对任意消息载荷签出 64 字节固定长原始 `r || s` 签名。
    ///
    /// # Errors
    ///
    /// 底层密钥解析或签名失败时返回 [`PlatformError::KeyVaultOperationFailed`]。
    pub fn sign_es256(&self, payload: &[u8]) -> Result<[u8; 64], PlatformError> {
        match &self.backend {
            SigningBackend::SoftwarePkcs8 { pkcs8_der } => {
                sign_es256_software_pkcs8(pkcs8_der, payload)
            }
            #[cfg(windows)]
            SigningBackend::WindowsNCrypt { key_name, .. } => {
                windows_impl::sign_ncrypt_key(key_name, payload)
            }
            #[cfg(target_os = "macos")]
            SigningBackend::MacOsSecureEnclave { tag } => {
                macos_impl::sign_secure_enclave_key(tag, payload)
            }
        }
    }

    /// 按已定案的 `1A` 紧凑型 JWS 规范签发远程设备认证断言。
    ///
    /// # Errors
    ///
    /// 序列化或 ES256 签名失败时返回 [`PlatformError::KeyVaultOperationFailed`]。
    #[allow(clippy::too_many_arguments)]
    pub fn sign_jws_es256(
        &self,
        device_id: &str,
        audience_node_id: &str,
        target_spki_hex: &str,
        scope: &str,
        iat: i64,
        exp: i64,
        jti: &str,
    ) -> Result<String, PlatformError> {
        let header_json = r#"{"alg":"ES256","typ":"auriga-device+jwt"}"#;
        let header_b64 = URL_SAFE_NO_PAD.encode(header_json.as_bytes());
        let payload_json = format!(
            "{{\"iss\":{},\"aud\":{},\"spki\":{},\"iat\":{iat},\"exp\":{exp},\"jti\":{},\"scope\":{}}}",
            json_quote(device_id),
            json_quote(audience_node_id),
            json_quote(target_spki_hex),
            json_quote(jti),
            json_quote(scope),
        );
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
        let signing_input = format!("{header_b64}.{payload_b64}");
        let sig = self.sign_es256(signing_input.as_bytes())?;
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
        Ok(format!("{signing_input}.{sig_b64}"))
    }

    fn from_software_pkcs8(
        purpose: KeyPurpose,
        pkcs8_der: Zeroizing<Vec<u8>>,
        protection_level: KeyProtectionLevel,
    ) -> Result<Self, PlatformError> {
        let spki_der = derive_spki_from_pkcs8(&pkcs8_der)?;
        let metadata = build_metadata(purpose, spki_der, protection_level);
        Ok(Self {
            metadata,
            backend: SigningBackend::SoftwarePkcs8 { pkcs8_der },
        })
    }
}

fn json_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r"\\"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 计算标准 SPKI DER 公钥的 64 位小写十六进制 SHA-256 指纹。
#[must_use]
pub fn spki_fingerprint_sha256(spki_der: &[u8]) -> String {
    let digest = Sha256::digest(spki_der);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// 由 64 位 SHA-256 指纹确定性派生权威 `nodeId`（`node_<fp[0..32]>`）。
#[must_use]
pub fn derive_node_id_from_fingerprint(fingerprint_sha256: &str) -> String {
    let prefix: String = fingerprint_sha256
        .chars()
        .take(32)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    format!("node_{prefix}")
}

/// 将 64 位指纹格式化为便于终端人工核对的 4 字符分组展示串。
#[must_use]
pub fn format_fingerprint_grouped(fingerprint_sha256: &str) -> String {
    let clean = fingerprint_sha256.trim();
    let mut out = String::with_capacity(clean.len() + clean.len() / 4);
    for (idx, ch) in clean.chars().enumerate() {
        if idx > 0 && idx % 4 == 0 {
            out.push('-');
        }
        out.push(ch);
    }
    out
}

/// 解码并校验 Base64 编码的 P-256 SPKI DER 公钥，返回规范 DER 字节流。
///
/// # Errors
///
/// Base64 解码失败或非合法 P-256 SPKI DER 公钥时返回 [`PlatformError::KeyVaultOperationFailed`]。
pub fn parse_p256_spki_b64(public_key_b64: &str) -> Result<Vec<u8>, PlatformError> {
    let trimmed = public_key_b64.trim();
    if trimmed.is_empty() {
        return Err(PlatformError::KeyVaultOperationFailed {
            reason: "设备公钥 Base64 不能为空".to_owned(),
        });
    }
    let der = STANDARD
        .decode(trimmed)
        .map_err(|_| PlatformError::KeyVaultOperationFailed {
            reason: "设备公钥不是合法的标准 Base64 编码".to_owned(),
        })?;
    let verifying = VerifyingKey::from_public_key_der(&der).map_err(|_| {
        PlatformError::KeyVaultOperationFailed {
            reason: "设备公钥不是合法的 P-256 SPKI DER 结构".to_owned(),
        }
    })?;
    let canonical =
        verifying
            .to_public_key_der()
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "重新编码 P-256 SPKI 公钥失败".to_owned(),
            })?;
    Ok(canonical.as_bytes().to_vec())
}

/// 加载已有或初始化生成指定用途的平台 P-256 签名密钥。
///
/// # Errors
///
/// 当密钥存储不可用（如 Linux 无可用桌面密钥环且未授权降级）、文件权限/符号链接校验失败或底层加解密失败时返回 [`PlatformError`]。
pub fn load_or_init_key(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<PlatformSigningKey, PlatformError> {
    validate_policy(policy)?;
    platform_load_or_init_key(purpose, policy)
}

/// 仅加载已存在的平台 P-256 签名密钥；若尚未初始化则返回 `Ok(None)`。
///
/// # Errors
///
/// 当密钥存储不可用、文件校验失败或已存密文损坏无法解密时返回 [`PlatformError`]。
pub fn load_key_if_exists(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<Option<PlatformSigningKey>, PlatformError> {
    validate_policy(policy)?;
    platform_load_key_if_exists(purpose, policy)
}

/// 生成全新密钥并验证可用后再原子替换指定槽位（失败时保证原密钥完好无损）。
///
/// # Errors
///
/// 策略非法、新密钥生成或持久化写入失败时返回 [`PlatformError`]。
pub fn rotate_key(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<PlatformSigningKey, PlatformError> {
    validate_policy(policy)?;
    platform_rotate_key(purpose, policy)
}

/// 加载已有或初始化生成宿主节点身份 P-256 密钥。
///
/// # Errors
///
/// 同 [`load_or_init_key`]。
pub fn load_or_init_node_key(policy: &KeyVaultPolicy) -> Result<PlatformSigningKey, PlatformError> {
    load_or_init_key(KeyPurpose::NodeIdentity, policy)
}

/// 仅加载已存在的宿主节点身份 P-256 密钥。
///
/// # Errors
///
/// 同 [`load_key_if_exists`]。
pub fn load_node_key_if_exists(
    policy: &KeyVaultPolicy,
) -> Result<Option<PlatformSigningKey>, PlatformError> {
    load_key_if_exists(KeyPurpose::NodeIdentity, policy)
}

/// 原子轮转宿主节点身份 P-256 密钥（生成验证成功后再替换旧密钥）。
///
/// # Errors
///
/// 同 [`rotate_key`]。
pub fn rotate_node_key(policy: &KeyVaultPolicy) -> Result<PlatformSigningKey, PlatformError> {
    rotate_key(KeyPurpose::NodeIdentity, policy)
}

fn validate_policy(policy: &KeyVaultPolicy) -> Result<(), PlatformError> {
    crate::paths::ensure_non_root_user()?;
    if policy.data_dir.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "密钥保管策略 data_dir 不能为空",
        });
    }
    if let Some(ns) = &policy.isolated_namespace
        && (ns.trim().is_empty() || ns.contains('/') || ns.contains('\\') || ns.contains(".."))
    {
        return Err(PlatformError::InvalidPath {
            context: "密钥保管隔离命名空间包含非法字符",
        });
    }
    Ok(())
}

fn build_metadata(
    purpose: KeyPurpose,
    spki_der: Vec<u8>,
    protection_level: KeyProtectionLevel,
) -> StoredKeyMetadata {
    let spki_b64 = STANDARD.encode(&spki_der);
    let fingerprint_sha256 = spki_fingerprint_sha256(&spki_der);
    let derived_node_id = derive_node_id_from_fingerprint(&fingerprint_sha256);
    StoredKeyMetadata {
        purpose,
        spki_der,
        spki_b64,
        fingerprint_sha256,
        derived_node_id,
        protection_level,
    }
}

fn generate_software_p256_pkcs8() -> Result<Zeroizing<Vec<u8>>, PlatformError> {
    let mut scalar_bytes = Zeroizing::new([0_u8; 32]);
    for _ in 0..1024 {
        getrandom::fill(&mut *scalar_bytes).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "读取操作系统密码学安全随机源失败".to_owned(),
            }
        })?;
        if let Ok(secret) = SecretKey::from_slice(&*scalar_bytes) {
            let pkcs8_doc =
                secret
                    .to_pkcs8_der()
                    .map_err(|_| PlatformError::KeyVaultOperationFailed {
                        reason: "编码 P-256 PKCS#8 私钥失败".to_owned(),
                    })?;
            return Ok(Zeroizing::new(pkcs8_doc.as_bytes().to_vec()));
        }
    }
    Err(PlatformError::KeyVaultOperationFailed {
        reason: "生成有效 P-256 私钥标量重试超限".to_owned(),
    })
}

fn derive_spki_from_pkcs8(pkcs8_der: &[u8]) -> Result<Vec<u8>, PlatformError> {
    let secret = SecretKey::from_pkcs8_der(pkcs8_der).map_err(|_| {
        PlatformError::KeyVaultOperationFailed {
            reason: "解析 P-256 PKCS#8 私钥格式失败".to_owned(),
        }
    })?;
    let spki_doc = secret.public_key().to_public_key_der().map_err(|_| {
        PlatformError::KeyVaultOperationFailed {
            reason: "导出 P-256 SPKI 公钥 DER 失败".to_owned(),
        }
    })?;
    Ok(spki_doc.as_bytes().to_vec())
}

fn sign_es256_software_pkcs8(pkcs8_der: &[u8], payload: &[u8]) -> Result<[u8; 64], PlatformError> {
    let secret = SecretKey::from_pkcs8_der(pkcs8_der).map_err(|_| {
        PlatformError::KeyVaultOperationFailed {
            reason: "解析 P-256 PKCS#8 私钥失败".to_owned(),
        }
    })?;
    let signing_key = SigningKey::from(secret);
    let digest = Sha256::digest(payload);
    let sig: Signature =
        signing_key
            .sign_prehash(&digest)
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "执行 ES256 签名失败".to_owned(),
            })?;
    let mut out = [0_u8; 64];
    out.copy_from_slice(&sig.to_bytes());
    Ok(out)
}

#[cfg(test)]
fn verify_es256_spki(spki_der: &[u8], payload: &[u8], sig_bytes: &[u8; 64]) -> bool {
    let Ok(verifying) = VerifyingKey::from_public_key_der(spki_der) else {
        return false;
    };
    let Ok(sig) = Signature::from_slice(sig_bytes) else {
        return false;
    };
    let digest = Sha256::digest(payload);
    verifying.verify_prehash(&digest, &sig).is_ok()
}

fn compute_dir_hash_hex(policy: &KeyVaultPolicy) -> Result<String, PlatformError> {
    let dir_key = if let Ok(canon) = fs::canonicalize(&policy.data_dir) {
        canon.to_string_lossy().into_owned()
    } else {
        policy.data_dir.to_string_lossy().into_owned()
    };
    if dir_key.trim().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "无法计算密钥存储目录摘要",
        });
    }
    let mut hasher = Sha256::new();
    hasher.update(dir_key.as_bytes());
    if let Some(ns) = &policy.isolated_namespace {
        hasher.update(b"|ns:");
        hasher.update(ns.as_bytes());
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

fn keys_storage_dir(policy: &KeyVaultPolicy) -> PathBuf {
    let base = policy.data_dir.join("keys");
    if let Some(ns) = &policy.isolated_namespace {
        base.join(ns)
    } else {
        base
    }
}

#[allow(dead_code)]
fn atomic_write_restricted_bytes(target_path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
    let Some(parent) = target_path.parent() else {
        return Err(PlatformError::InvalidPath {
            context: "密钥目标路径缺少父目录",
        });
    };
    fs::create_dir_all(parent).map_err(|err| PlatformError::io("创建密钥存储目录", err))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        if let Ok(meta) = fs::symlink_metadata(target_path)
            && meta.file_type().is_symlink()
        {
            return Err(PlatformError::KeyVaultSecurityViolation {
                reason: "拒绝向符号链接路径写入密钥文件".to_owned(),
            });
        }
    }

    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("key");
    let temp_path = parent.join(format!(".{file_name}.tmp.{pid}.{seq}"));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }

    let write_res = (|| -> Result<(), PlatformError> {
        let mut file = opts
            .open(&temp_path)
            .map_err(|err| PlatformError::io("创建临时密钥文件", err))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|err| PlatformError::io("刷盘临时密钥文件", err))?;
        drop(file);
        fs::rename(&temp_path, target_path)
            .map_err(|err| PlatformError::io("原子替换密钥文件", err))?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_res
}

#[cfg(unix)]
fn read_verified_unix_keyfile(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, PlatformError> {
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::os::unix::io::AsRawFd as _;

    match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(mut file) => {
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            // SAFETY: `file` 为刚打开的有效文件描述符，`st` 为有效栈上输出结构。
            let rc = unsafe { libc::fstat(file.as_raw_fd(), &raw mut st) };
            if rc != 0 {
                return Err(PlatformError::io(
                    "检查密钥文件元数据",
                    std::io::Error::last_os_error(),
                ));
            }
            if (st.st_mode & libc::S_IFMT) != libc::S_IFREG {
                return Err(PlatformError::KeyVaultSecurityViolation {
                    reason: "密钥路径不是常规文件（拒绝符号链接或特殊文件）".to_owned(),
                });
            }
            // SAFETY: `geteuid()` 为无参数只读 POSIX 调用。
            let current_uid = unsafe { libc::geteuid() };
            if st.st_uid != current_uid {
                return Err(PlatformError::KeyVaultSecurityViolation {
                    reason: "密钥文件属主与当前运行用户不匹配".to_owned(),
                });
            }
            if (st.st_mode & 0o077) != 0 {
                return Err(PlatformError::KeyVaultSecurityViolation {
                    reason: "密钥文件权限过于宽松（必须严格为 0600，仅当前用户可读写）".to_owned(),
                });
            }
            let mut buf = Zeroizing::new(Vec::new());
            file.read_to_end(&mut buf)
                .map_err(|err| PlatformError::io("读取受保护密钥文件", err))?;
            Ok(Some(buf))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) if err.raw_os_error() == Some(libc::ELOOP) => {
            Err(PlatformError::KeyVaultSecurityViolation {
                reason: "密钥文件禁止为符号链接（O_NOFOLLOW 拒绝）".to_owned(),
            })
        }
        Err(err) => Err(PlatformError::io("打开受保护密钥文件", err)),
    }
}

// ================================ 平台路由 ================================

fn platform_load_or_init_key(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<PlatformSigningKey, PlatformError> {
    #[cfg(windows)]
    {
        windows_impl::load_or_init_key(purpose, policy)
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::load_or_init_key(purpose, policy)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_impl::load_or_init_key(purpose, policy)
    }
}

fn platform_load_key_if_exists(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<Option<PlatformSigningKey>, PlatformError> {
    #[cfg(windows)]
    {
        windows_impl::load_key_if_exists(purpose, policy)
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::load_key_if_exists(purpose, policy)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_impl::load_key_if_exists(purpose, policy)
    }
}

fn platform_rotate_key(
    purpose: KeyPurpose,
    policy: &KeyVaultPolicy,
) -> Result<PlatformSigningKey, PlatformError> {
    #[cfg(windows)]
    {
        windows_impl::rotate_key(purpose, policy)
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::rotate_key(purpose, policy)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_impl::rotate_key(purpose, policy)
    }
}

// ================================ Windows 实现 ================================

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
        BCRYPT_ECDSA_PUBLIC_P256_MAGIC, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
        CryptProtectData, CryptUnprotectData, MS_PLATFORM_CRYPTO_PROVIDER,
        NCRYPT_ALLOW_SIGNING_FLAG, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_KEY_USAGE_PROPERTY,
        NCRYPT_OVERWRITE_KEY_FLAG, NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG,
        NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
        NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty,
        NCryptSignHash,
    };

    struct NCryptGuard(NCRYPT_HANDLE);

    impl Drop for NCryptGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: `self.0` 为有效打开的 NCrypt Provider 或 Key 句柄。
                unsafe {
                    NCryptFreeObject(self.0);
                }
            }
        }
    }

    struct ZeroizingLocalBlobGuard {
        blob: CRYPT_INTEGER_BLOB,
    }

    impl Drop for ZeroizingLocalBlobGuard {
        fn drop(&mut self) {
            if !self.blob.pbData.is_null() {
                let len = usize::try_from(self.blob.cbData).unwrap_or(0);
                if len > 0 {
                    // SAFETY: `CryptProtectData` / `CryptUnprotectData` 成功返回的 `pbData` 指向 `cbData` 字节合法内存。
                    let slice = unsafe { std::slice::from_raw_parts_mut(self.blob.pbData, len) };
                    slice.zeroize();
                }
                // SAFETY: `pbData` 由 Crypt32 `LocalAlloc` 分配，清零后立即经 `LocalFree` 释放。
                unsafe {
                    LocalFree(self.blob.pbData.cast::<core::ffi::c_void>() as HLOCAL);
                }
                self.blob.pbData = std::ptr::null_mut();
                self.blob.cbData = 0;
            }
        }
    }

    fn dpapi_file_path(purpose: KeyPurpose, policy: &KeyVaultPolicy) -> PathBuf {
        keys_storage_dir(policy).join(format!("{}.dpapi", purpose.as_str()))
    }

    fn tpm_slot_file_path(purpose: KeyPurpose, policy: &KeyVaultPolicy) -> PathBuf {
        keys_storage_dir(policy).join(format!("{}.tpm.slot", purpose.as_str()))
    }

    fn dpapi_entropy_bytes(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Vec<u8>, PlatformError> {
        let dir_hash = compute_dir_hash_hex(policy)?;
        Ok(format!("auriga-v1:{}:{dir_hash}", purpose.as_str()).into_bytes())
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn base_tpm_key_name(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<String, PlatformError> {
        let dir_hash = compute_dir_hash_hex(policy)?;
        Ok(format!("auriga-{}-{}", purpose.as_str(), &dir_hash[..16]))
    }

    fn read_tpm_slot_gen(slot_path: &Path) -> Option<u64> {
        let content = fs::read_to_string(slot_path).ok()?;
        content.trim().parse::<u64>().ok()
    }

    fn format_tpm_key_name(base: &str, slot_gen: u64) -> String {
        if slot_gen == 0 {
            base.to_owned()
        } else {
            format!("{base}-g{slot_gen}")
        }
    }

    fn protect_dpapi(plaintext: &[u8], entropy: &[u8]) -> Result<Vec<u8>, PlatformError> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(plaintext.len()).map_err(|_| {
                PlatformError::KeyVaultOperationFailed {
                    reason: "DPAPI 加密输入长度越界".to_owned(),
                }
            })?,
            pbData: plaintext.as_ptr().cast_mut(),
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(entropy.len()).map_err(|_| {
                PlatformError::KeyVaultOperationFailed {
                    reason: "DPAPI 熵长度越界".to_owned(),
                }
            })?,
            pbData: entropy.as_ptr().cast_mut(),
        };
        let mut out_guard = ZeroizingLocalBlobGuard {
            blob: CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            },
        };
        // SAFETY: `in_blob`、`entropy_blob` 与 `out_guard.blob` 均为合法栈/切片指针，强制仅限当前用户且禁用 UI 弹窗。
        let ok = unsafe {
            CryptProtectData(
                &raw const in_blob,
                std::ptr::null(),
                &raw const entropy_blob,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out_guard.blob,
            )
        };
        if ok == 0 || out_guard.blob.pbData.is_null() {
            return Err(PlatformError::io(
                "Windows DPAPI 加密私钥",
                std::io::Error::last_os_error(),
            ));
        }
        let len = usize::try_from(out_guard.blob.cbData).unwrap_or(0);
        // SAFETY: `CryptProtectData` 已返回有效缓冲区与长度。
        let cipher = unsafe { std::slice::from_raw_parts(out_guard.blob.pbData, len) }.to_vec();
        Ok(cipher)
    }

    fn unprotect_dpapi(cipher: &[u8], entropy: &[u8]) -> Result<Zeroizing<Vec<u8>>, PlatformError> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(cipher.len()).map_err(|_| {
                PlatformError::KeyVaultOperationFailed {
                    reason: "DPAPI 密文长度越界".to_owned(),
                }
            })?,
            pbData: cipher.as_ptr().cast_mut(),
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(entropy.len()).map_err(|_| {
                PlatformError::KeyVaultOperationFailed {
                    reason: "DPAPI 熵长度越界".to_owned(),
                }
            })?,
            pbData: entropy.as_ptr().cast_mut(),
        };
        let mut out_guard = ZeroizingLocalBlobGuard {
            blob: CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            },
        };
        // SAFETY: 解密后将明文复制到 `Zeroizing<Vec<u8>>`，随即由 `out_guard.drop()` 对系统分配的 `pbData` 原地清零并 `LocalFree`。
        let ok = unsafe {
            CryptUnprotectData(
                &raw const in_blob,
                std::ptr::null_mut(),
                &raw const entropy_blob,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out_guard.blob,
            )
        };
        if ok == 0 || out_guard.blob.pbData.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "Windows DPAPI 解密私钥失败（用户凭据或数据目录上下文不匹配）".to_owned(),
            });
        }
        let len = usize::try_from(out_guard.blob.cbData).unwrap_or(0);
        // SAFETY: `CryptUnprotectData` 已返回有效缓冲区与长度。
        let plain_slice = unsafe { std::slice::from_raw_parts(out_guard.blob.pbData, len) };
        Ok(Zeroizing::new(plain_slice.to_vec()))
    }

    fn load_dpapi_if_exists(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Option<PlatformSigningKey>, PlatformError> {
        let path = dpapi_file_path(purpose, policy);
        let cipher = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(PlatformError::io("读取 DPAPI 密钥文件", err)),
        };
        let entropy = dpapi_entropy_bytes(purpose, policy)?;
        let pkcs8_der = unprotect_dpapi(&cipher, &entropy)?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der,
            KeyProtectionLevel::OsProtectedUserStore,
        )?;
        Ok(Some(key))
    }

    fn create_and_store_dpapi(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        let pkcs8_der = generate_software_p256_pkcs8()?;
        let test_sig = sign_es256_software_pkcs8(&pkcs8_der, b"auriga-keyvault-selfcheck")?;
        let entropy = dpapi_entropy_bytes(purpose, policy)?;
        let cipher = protect_dpapi(&pkcs8_der, &entropy)?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der,
            KeyProtectionLevel::OsProtectedUserStore,
        )?;
        let spki_vk =
            VerifyingKey::from_public_key_der(&key.metadata().spki_der).map_err(|_| {
                PlatformError::KeyVaultOperationFailed {
                    reason: "新建 DPAPI 公钥格式验证失败".to_owned(),
                }
            })?;
        let sig = Signature::from_slice(&test_sig).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "新建 DPAPI 签名自检失败".to_owned(),
            }
        })?;
        spki_vk
            .verify_prehash(&Sha256::digest(b"auriga-keyvault-selfcheck"), &sig)
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "新建 DPAPI 密钥自检验签失败".to_owned(),
            })?;

        let path = dpapi_file_path(purpose, policy);
        atomic_write_restricted_bytes(&path, &cipher)?;
        Ok(key)
    }

    fn open_tpm_provider() -> Result<NCryptGuard, PlatformError> {
        let mut prov: NCRYPT_PROV_HANDLE = 0;
        // SAFETY: 打开 Windows TPM CNG 平台加密提供程序。
        let hr =
            unsafe { NCryptOpenStorageProvider(&raw mut prov, MS_PLATFORM_CRYPTO_PROVIDER, 0) };
        if hr != 0 || prov == 0 {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("Windows CNG TPM 提供程序不可用 (0x{hr:08x})"),
            });
        }
        Ok(NCryptGuard(prov))
    }

    fn export_ncrypt_spki(key_handle: NCRYPT_KEY_HANDLE) -> Result<Vec<u8>, PlatformError> {
        let mut needed: u32 = 0;
        // SAFETY: 首先探测 `BCRYPT_ECCPUBLIC_BLOB` 导出所需缓冲区长度。
        let hr = unsafe {
            NCryptExportKey(
                key_handle,
                0,
                BCRYPT_ECCPUBLIC_BLOB,
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
                &raw mut needed,
                0,
            )
        };
        if hr != 0 || needed < 8 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: format!("查询 TPM 公钥导出大小失败 (0x{hr:08x})"),
            });
        }
        let mut buf = vec![0_u8; usize::try_from(needed).unwrap_or(0)];
        let mut written: u32 = 0;
        // SAFETY: `buf` 已按所需字节数分配。
        let hr = unsafe {
            NCryptExportKey(
                key_handle,
                0,
                BCRYPT_ECCPUBLIC_BLOB,
                std::ptr::null(),
                buf.as_mut_ptr(),
                needed,
                &raw mut written,
                0,
            )
        };
        if hr != 0 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: format!("导出 TPM 公钥失败 (0x{hr:08x})"),
            });
        }
        let header_size = std::mem::size_of::<BCRYPT_ECCKEY_BLOB>();
        let written_usize = usize::try_from(written).unwrap_or(0);
        if written_usize < header_size + 64 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "导出的 TPM P-256 公钥长度异常".to_owned(),
            });
        }
        let magic = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let cb_key = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        if magic != BCRYPT_ECDSA_PUBLIC_P256_MAGIC || cb_key != 32 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "TPM 导出公钥算法或曲线不匹配 P-256".to_owned(),
            });
        }
        let mut sec1 = [0_u8; 65];
        sec1[0] = 0x04;
        sec1[1..65].copy_from_slice(&buf[header_size..header_size + 64]);
        let pk = p256::PublicKey::from_sec1_bytes(&sec1).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "转换 TPM 公钥至 P-256 失败".to_owned(),
            }
        })?;
        let spki_doc =
            pk.to_public_key_der()
                .map_err(|_| PlatformError::KeyVaultOperationFailed {
                    reason: "编码 TPM 公钥 SPKI DER 失败".to_owned(),
                })?;
        Ok(spki_doc.as_bytes().to_vec())
    }

    pub(super) fn sign_ncrypt_key(
        key_name: &str,
        payload: &[u8],
    ) -> Result<[u8; 64], PlatformError> {
        let prov = open_tpm_provider()?;
        let name_w = to_wide_null(key_name);
        let mut key_handle: NCRYPT_KEY_HANDLE = 0;
        // SAFETY: 打开持久化 CNG 密钥句柄。
        let hr = unsafe {
            NCryptOpenKey(
                prov.0,
                &raw mut key_handle,
                name_w.as_ptr(),
                0,
                NCRYPT_SILENT_FLAG,
            )
        };
        if hr != 0 || key_handle == 0 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: format!("打开 TPM 持久化密钥失败 (0x{hr:08x})"),
            });
        }
        let key_guard = NCryptGuard(key_handle);
        let digest = Sha256::digest(payload);
        let mut sig = [0_u8; 64];
        let mut result_len: u32 = 0;
        // SAFETY: `digest` 为 32 字节 SHA-256 摘要，`sig` 为 64 字节 P-256 `r || s` 输出缓冲区。
        let hr = unsafe {
            NCryptSignHash(
                key_guard.0,
                std::ptr::null(),
                digest.as_ptr(),
                32,
                sig.as_mut_ptr(),
                64,
                &raw mut result_len,
                NCRYPT_SILENT_FLAG,
            )
        };
        if hr != 0 || result_len != 64 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: format!("TPM NCryptSignHash 签名失败 (0x{hr:08x})"),
            });
        }
        Ok(sig)
    }

    fn open_tpm_key_if_exists(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Option<PlatformSigningKey>, PlatformError> {
        let prov = open_tpm_provider()?;
        let base_name = base_tpm_key_name(purpose, policy)?;
        let slot_path = tpm_slot_file_path(purpose, policy);
        let slot_gen = read_tpm_slot_gen(&slot_path).unwrap_or(0);
        let key_name = format_tpm_key_name(&base_name, slot_gen);
        let name_w = to_wide_null(&key_name);
        let mut key_handle: NCRYPT_KEY_HANDLE = 0;
        // SAFETY: 尝试静默打开已存在的 TPM 持久化密钥。
        let hr = unsafe {
            NCryptOpenKey(
                prov.0,
                &raw mut key_handle,
                name_w.as_ptr(),
                0,
                NCRYPT_SILENT_FLAG,
            )
        };
        if hr != 0 || key_handle == 0 {
            return Ok(None);
        }
        let key_guard = NCryptGuard(key_handle);
        let spki_der = export_ncrypt_spki(key_guard.0)?;
        let metadata = build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
        Ok(Some(PlatformSigningKey {
            metadata,
            backend: SigningBackend::WindowsNCrypt {
                key_name,
                slot_dir: keys_storage_dir(policy),
            },
        }))
    }

    fn create_tpm_key_for_gen(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
        slot_gen: u64,
    ) -> Result<PlatformSigningKey, PlatformError> {
        let prov = open_tpm_provider()?;
        let base_name = base_tpm_key_name(purpose, policy)?;
        let key_name = format_tpm_key_name(&base_name, slot_gen);
        let name_w = to_wide_null(&key_name);
        let mut key_handle: NCRYPT_KEY_HANDLE = 0;
        // SAFETY: 创建不可导出持久化 ECDSA P-256 TPM 密钥。
        let hr = unsafe {
            NCryptCreatePersistedKey(
                prov.0,
                &raw mut key_handle,
                BCRYPT_ECDSA_P256_ALGORITHM,
                name_w.as_ptr(),
                0,
                NCRYPT_OVERWRITE_KEY_FLAG,
            )
        };
        if hr != 0 || key_handle == 0 {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("创建 TPM 持久化密钥失败 (0x{hr:08x})"),
            });
        }
        let key_guard = NCryptGuard(key_handle);
        let usage = NCRYPT_ALLOW_SIGNING_FLAG.to_le_bytes();
        // SAFETY: 限制密钥用途仅为签名，未设置导出标志保持不可导出。
        let hr = unsafe {
            NCryptSetProperty(
                key_guard.0,
                NCRYPT_KEY_USAGE_PROPERTY,
                usage.as_ptr(),
                4,
                NCRYPT_SILENT_FLAG,
            )
        };
        if hr != 0 {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("设置 TPM 密钥用途失败 (0x{hr:08x})"),
            });
        }
        // SAFETY: 固化创建 TPM 持久化密钥。
        let hr = unsafe { NCryptFinalizeKey(key_guard.0, NCRYPT_SILENT_FLAG) };
        if hr != 0 {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("固化 TPM 持久化密钥失败 (0x{hr:08x})"),
            });
        }
        let spki_der = export_ncrypt_spki(key_guard.0)?;
        drop(key_guard);
        drop(prov);
        // 签名自检，确认 TPM 键可用。
        let test_sig = sign_ncrypt_key(&key_name, b"auriga-tpm-selfcheck")?;
        let vk = VerifyingKey::from_public_key_der(&spki_der).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "TPM 导出的公钥格式无效".to_owned(),
            }
        })?;
        let sig = Signature::from_slice(&test_sig).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "TPM 自检签名长度无效".to_owned(),
            }
        })?;
        vk.verify_prehash(&Sha256::digest(b"auriga-tpm-selfcheck"), &sig)
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "TPM 自检签名验签失败".to_owned(),
            })?;

        let slot_path = tpm_slot_file_path(purpose, policy);
        atomic_write_restricted_bytes(&slot_path, slot_gen.to_string().as_bytes())?;
        let metadata = build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
        Ok(PlatformSigningKey {
            metadata,
            backend: SigningBackend::WindowsNCrypt {
                key_name,
                slot_dir: keys_storage_dir(policy),
            },
        })
    }

    fn delete_tpm_key_best_effort(key_name: &str) {
        if let Ok(prov) = open_tpm_provider() {
            let name_w = to_wide_null(key_name);
            let mut key_handle: NCRYPT_KEY_HANDLE = 0;
            // SAFETY: 打开并尽力删除旧 TPM 持久化密钥槽位（删除后句柄由 `NCryptDeleteKey` 消费）。
            let hr = unsafe {
                NCryptOpenKey(
                    prov.0,
                    &raw mut key_handle,
                    name_w.as_ptr(),
                    0,
                    NCRYPT_SILENT_FLAG,
                )
            };
            if hr == 0 && key_handle != 0 {
                // SAFETY: `NCryptDeleteKey` 成功后会释放句柄，失败则显式释放。
                let del_hr = unsafe { NCryptDeleteKey(key_handle, NCRYPT_SILENT_FLAG) };
                if del_hr != 0 {
                    // SAFETY: `del_hr != 0` 说明句柄未被释放。
                    unsafe {
                        NCryptFreeObject(key_handle);
                    }
                }
            }
        }
    }

    pub(super) fn load_or_init_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if policy.prefer_hardware && policy.isolated_namespace.is_none() {
            // 若已有 DPAPI 文件，则直接继续使用（避免无 TPM 机器初始化后迁移混淆），否则优先尝试 TPM。
            if !dpapi_file_path(purpose, policy).exists() {
                if let Ok(Some(existing)) = open_tpm_key_if_exists(purpose, policy) {
                    return Ok(existing);
                }
                if let Ok(created) = create_tpm_key_for_gen(purpose, policy, 0) {
                    return Ok(created);
                }
            }
        }
        if let Some(existing) = load_dpapi_if_exists(purpose, policy)? {
            return Ok(existing);
        }
        create_and_store_dpapi(purpose, policy)
    }

    pub(super) fn load_key_if_exists(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Option<PlatformSigningKey>, PlatformError> {
        if policy.prefer_hardware
            && policy.isolated_namespace.is_none()
            && let Ok(Some(existing)) = open_tpm_key_if_exists(purpose, policy)
        {
            return Ok(Some(existing));
        }
        load_dpapi_if_exists(purpose, policy)
    }

    pub(super) fn rotate_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if policy.prefer_hardware
            && policy.isolated_namespace.is_none()
            && !dpapi_file_path(purpose, policy).exists()
        {
            let slot_path = tpm_slot_file_path(purpose, policy);
            let old_gen = read_tpm_slot_gen(&slot_path).unwrap_or(0);
            let next_gen = old_gen.saturating_add(1);
            if let Ok(new_key) = create_tpm_key_for_gen(purpose, policy, next_gen) {
                if let Ok(base_name) = base_tpm_key_name(purpose, policy) {
                    delete_tpm_key_best_effort(&format_tpm_key_name(&base_name, old_gen));
                }
                return Ok(new_key);
            }
        }
        create_and_store_dpapi(purpose, policy)
    }

    #[cfg(test)]
    pub(super) fn try_load_or_init_tpm_probe(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if let Some(existing) = open_tpm_key_if_exists(purpose, policy)? {
            return Ok(existing);
        }
        create_tpm_key_for_gen(purpose, policy, 0)
    }
}

// ================================ macOS 实现 ================================

#[cfg(target_os = "macos")]
mod macos_impl {
    use super::*;
    use core::ffi::{c_char, c_void};

    type CFTypeRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFDataRef = *const c_void;
    type CFNumberRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFErrorRef = *const c_void;
    type SecKeyRef = *const c_void;
    type SecAccessControlRef = *const c_void;
    type OSStatus = i32;
    type CFIndex = isize;
    type CFOptionFlags = usize;

    const ERR_SEC_SUCCESS: OSStatus = 0;
    const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT32_TYPE: CFIndex = 3;
    const K_SEC_ACCESS_CONTROL_PRIVATE_KEY_USAGE: CFOptionFlags = 1 << 30;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        static kCFBooleanTrue: CFTypeRef;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;

        fn CFRelease(cf: CFTypeRef);
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFDataCreate(alloc: CFAllocatorRef, bytes: *const u8, length: CFIndex) -> CFDataRef;
        fn CFDataGetLength(the_data: CFDataRef) -> CFIndex;
        fn CFDataGetBytePtr(the_data: CFDataRef) -> *const u8;
        fn CFNumberCreate(
            allocator: CFAllocatorRef,
            the_type: CFIndex,
            value_ptr: *const c_void,
        ) -> CFNumberRef;
        fn CFDictionaryCreate(
            allocator: CFAllocatorRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            num_values: CFIndex,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFDictionaryRef;
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassGenericPassword: CFStringRef;
        static kSecClassKey: CFStringRef;
        static kSecAttrService: CFStringRef;
        static kSecAttrAccount: CFStringRef;
        static kSecAttrAccessible: CFStringRef;
        static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: CFStringRef;
        static kSecValueData: CFStringRef;
        static kSecReturnData: CFStringRef;
        static kSecReturnRef: CFStringRef;
        static kSecAttrKeyType: CFStringRef;
        static kSecAttrKeyTypeECSECPrimeRandom: CFStringRef;
        static kSecAttrKeySizeInBits: CFStringRef;
        static kSecAttrTokenID: CFStringRef;
        static kSecAttrTokenIDSecureEnclave: CFStringRef;
        static kSecPrivateKeyAttrs: CFStringRef;
        static kSecAttrIsPermanent: CFStringRef;
        static kSecAttrApplicationTag: CFStringRef;
        static kSecAttrAccessControl: CFStringRef;
        static kSecAttrKeyClass: CFStringRef;
        static kSecAttrKeyClassPrivate: CFStringRef;
        static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: CFStringRef;

        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemDelete(query: CFDictionaryRef) -> OSStatus;
        fn SecAccessControlCreateWithFlags(
            allocator: CFAllocatorRef,
            protection: CFTypeRef,
            flags: CFOptionFlags,
            error: *mut CFErrorRef,
        ) -> SecAccessControlRef;
        fn SecKeyCreateRandomKey(parameters: CFDictionaryRef, error: *mut CFErrorRef) -> SecKeyRef;
        fn SecKeyCopyPublicKey(key: SecKeyRef) -> SecKeyRef;
        fn SecKeyCopyExternalRepresentation(key: SecKeyRef, error: *mut CFErrorRef) -> CFDataRef;
        fn SecKeyCreateSignature(
            key: SecKeyRef,
            algorithm: CFStringRef,
            data_to_sign: CFDataRef,
            error: *mut CFErrorRef,
        ) -> CFDataRef;
    }

    struct CfOwned(CFTypeRef);

    impl Drop for CfOwned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` 为 CoreFoundation create/copy 返回的拥有引用计数对象。
                unsafe {
                    CFRelease(self.0);
                }
            }
        }
    }

    fn cf_str(s: &str) -> Result<CfOwned, PlatformError> {
        let cstr =
            std::ffi::CString::new(s).map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "Keychain 标签包含非法 NUL 字节".to_owned(),
            })?;
        // SAFETY: `cstr` 为合法以 NUL 结尾的 UTF-8 字符串。
        let r = unsafe {
            CFStringCreateWithCString(
                kCFAllocatorDefault,
                cstr.as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if r.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "创建 CFString 失败".to_owned(),
            });
        }
        Ok(CfOwned(r))
    }

    fn cf_data(bytes: &[u8]) -> Result<CfOwned, PlatformError> {
        let len =
            CFIndex::try_from(bytes.len()).map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "CFData 长度越界".to_owned(),
            })?;
        // SAFETY: `bytes` 切片指针有效。
        let r = unsafe { CFDataCreate(kCFAllocatorDefault, bytes.as_ptr(), len) };
        if r.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "创建 CFData 失败".to_owned(),
            });
        }
        Ok(CfOwned(r))
    }

    fn cf_dict(keys: &[CFTypeRef], values: &[CFTypeRef]) -> Result<CfOwned, PlatformError> {
        debug_assert_eq!(keys.len(), values.len());
        let len =
            CFIndex::try_from(keys.len()).map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "CFDictionary 键数量越界".to_owned(),
            })?;
        // SAFETY: `keys` 与 `values` 长度一致且全部为有效 `CFTypeRef`。
        let r = unsafe {
            CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                values.as_ptr(),
                len,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            )
        };
        if r.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "创建 CFDictionary 失败".to_owned(),
            });
        }
        Ok(CfOwned(r))
    }

    fn isolated_keyfile_path(purpose: KeyPurpose, policy: &KeyVaultPolicy) -> PathBuf {
        keys_storage_dir(policy).join(format!("{}.pkcs8.key", purpose.as_str()))
    }

    fn slot_account(purpose: KeyPurpose, policy: &KeyVaultPolicy) -> Result<String, PlatformError> {
        let dir_hash = compute_dir_hash_hex(policy)?;
        Ok(format!("auriga-{}-{}", purpose.as_str(), &dir_hash[..16]))
    }

    fn read_se_slot_tag(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<String, PlatformError> {
        let dir_hash = compute_dir_hash_hex(policy)?;
        let slot_path = keys_storage_dir(policy).join(format!("{}.se.slot", purpose.as_str()));
        let slot_gen = fs::read_to_string(&slot_path)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if slot_gen == 0 {
            Ok(format!(
                "dev.auriga.se.{}.{}",
                purpose.as_str(),
                &dir_hash[..16]
            ))
        } else {
            Ok(format!(
                "dev.auriga.se.{}.{}.g{slot_gen}",
                purpose.as_str(),
                &dir_hash[..16]
            ))
        }
    }

    fn export_sec_key_spki(priv_key: SecKeyRef) -> Result<Vec<u8>, PlatformError> {
        // SAFETY: `priv_key` 为有效 `SecKeyRef`。
        let pub_raw = unsafe { SecKeyCopyPublicKey(priv_key) };
        if pub_raw.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "提取 Secure Enclave 公钥失败".to_owned(),
            });
        }
        let pub_guard = CfOwned(pub_raw);
        let mut cf_err: CFErrorRef = std::ptr::null();
        // SAFETY: 导出未压缩 EC SEC1 公钥点。
        let ext_raw = unsafe { SecKeyCopyExternalRepresentation(pub_guard.0, &raw mut cf_err) };
        let _err_guard = CfOwned(cf_err);
        if ext_raw.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "导出 Secure Enclave 公钥字节失败".to_owned(),
            });
        }
        let ext_guard = CfOwned(ext_raw);
        // SAFETY: `ext_guard.0` 为有效 `CFDataRef`。
        let len = usize::try_from(unsafe { CFDataGetLength(ext_guard.0) }).unwrap_or(0);
        // SAFETY: `ext_guard.0` 为有效 `CFDataRef`。
        let ptr = unsafe { CFDataGetBytePtr(ext_guard.0) };
        if ptr.is_null() || len == 0 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "Secure Enclave 导出公钥为空".to_owned(),
            });
        }
        // SAFETY: `ptr` 指向长度为 `len` 的连续只读字节。
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let pk = p256::PublicKey::from_sec1_bytes(bytes).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "转换 Secure Enclave 公钥至 P-256 失败".to_owned(),
            }
        })?;
        let spki = pk
            .to_public_key_der()
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "编码 Secure Enclave 公钥 SPKI 失败".to_owned(),
            })?;
        Ok(spki.as_bytes().to_vec())
    }

    fn find_se_key(tag: &str) -> Result<Option<CfOwned>, PlatformError> {
        let tag_data = cf_data(tag.as_bytes())?;
        // SAFETY: 只读访问 Security/CoreFoundation 全局常量指针，构造查询字典。
        let query = unsafe {
            cf_dict(
                &[
                    kSecClass,
                    kSecAttrKeyType,
                    kSecAttrKeyClass,
                    kSecAttrApplicationTag,
                    kSecAttrTokenID,
                    kSecReturnRef,
                ],
                &[
                    kSecClassKey,
                    kSecAttrKeyTypeECSECPrimeRandom,
                    kSecAttrKeyClassPrivate,
                    tag_data.0,
                    kSecAttrTokenIDSecureEnclave,
                    kCFBooleanTrue,
                ],
            )?
        };
        let mut result: CFTypeRef = std::ptr::null();
        // SAFETY: `query.0` 为合法 CoreFoundation 字典。
        let status = unsafe { SecItemCopyMatching(query.0, &raw mut result) };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != ERR_SEC_SUCCESS || result.is_null() {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("查询 macOS Secure Enclave 密钥失败 (OSStatus={status})"),
            });
        }
        Ok(Some(CfOwned(result)))
    }

    fn create_se_key(tag: &str) -> Result<CfOwned, PlatformError> {
        let tag_data = cf_data(tag.as_bytes())?;
        let bits: i32 = 256;
        // SAFETY: 栈上 `i32` 值传给 `CFNumberCreate`。
        let bits_num = CfOwned(unsafe {
            CFNumberCreate(
                kCFAllocatorDefault,
                K_CF_NUMBER_SINT32_TYPE,
                (&raw const bits).cast::<c_void>(),
            )
        });
        if bits_num.0.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "创建 Secure Enclave 密钥长度属性失败".to_owned(),
            });
        }
        let mut cf_err: CFErrorRef = std::ptr::null();
        // SAFETY: 创建不可导出私有访问控制策略。
        let access = unsafe {
            SecAccessControlCreateWithFlags(
                kCFAllocatorDefault,
                kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                K_SEC_ACCESS_CONTROL_PRIVATE_KEY_USAGE,
                &raw mut cf_err,
            )
        };
        let _err_guard = CfOwned(cf_err);
        if access.is_null() {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: "macOS Secure Enclave 访问控制不可用".to_owned(),
            });
        }
        let access_guard = CfOwned(access);
        // SAFETY: 构造 `kSecPrivateKeyAttrs` 子字典。
        let priv_attrs = unsafe {
            cf_dict(
                &[
                    kSecAttrIsPermanent,
                    kSecAttrApplicationTag,
                    kSecAttrAccessControl,
                ],
                &[kCFBooleanTrue, tag_data.0, access_guard.0],
            )?
        };
        // SAFETY: 构造 `SecKeyCreateRandomKey` 参数字典。
        let params = unsafe {
            cf_dict(
                &[
                    kSecAttrKeyType,
                    kSecAttrKeySizeInBits,
                    kSecAttrTokenID,
                    kSecPrivateKeyAttrs,
                ],
                &[
                    kSecAttrKeyTypeECSECPrimeRandom,
                    bits_num.0,
                    kSecAttrTokenIDSecureEnclave,
                    priv_attrs.0,
                ],
            )?
        };
        let mut key_err: CFErrorRef = std::ptr::null();
        // SAFETY: 尝试在 Secure Enclave 创建 P-256 不可导出私钥。
        let key = unsafe { SecKeyCreateRandomKey(params.0, &raw mut key_err) };
        let _key_err_guard = CfOwned(key_err);
        if key.is_null() {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: "macOS Secure Enclave 创建硬件密钥失败（无硬件或未签名）".to_owned(),
            });
        }
        Ok(CfOwned(key))
    }

    pub(super) fn sign_secure_enclave_key(
        tag: &str,
        payload: &[u8],
    ) -> Result<[u8; 64], PlatformError> {
        let key = find_se_key(tag)?.ok_or_else(|| PlatformError::KeyVaultOperationFailed {
            reason: "macOS Secure Enclave 目标密钥不存在".to_owned(),
        })?;
        let data = cf_data(payload)?;
        let mut cf_err: CFErrorRef = std::ptr::null();
        // SAFETY: 使用 X9.62 SHA-256 算法执行 Secure Enclave 签名（返回 ASN.1 DER 编码签名）。
        let sig_raw = unsafe {
            SecKeyCreateSignature(
                key.0,
                kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
                data.0,
                &raw mut cf_err,
            )
        };
        let _err_guard = CfOwned(cf_err);
        if sig_raw.is_null() {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "macOS Secure Enclave 签名失败".to_owned(),
            });
        }
        let sig_guard = CfOwned(sig_raw);
        // SAFETY: `sig_guard.0` 为有效 `CFDataRef`。
        let len = usize::try_from(unsafe { CFDataGetLength(sig_guard.0) }).unwrap_or(0);
        // SAFETY: `sig_guard.0` 为有效 `CFDataRef`。
        let ptr = unsafe { CFDataGetBytePtr(sig_guard.0) };
        if ptr.is_null() || len == 0 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "macOS Secure Enclave 返回空签名".to_owned(),
            });
        }
        // SAFETY: `ptr` 指向有效签名字节切片。
        let der_bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let der_sig = p256::ecdsa::DerSignature::from_bytes(der_bytes).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "解析 Secure Enclave DER 签名失败".to_owned(),
            }
        })?;
        let fixed = Signature::from_der(der_sig.as_bytes()).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "转换 Secure Enclave DER 签名至固定 64 字节失败".to_owned(),
            }
        })?;
        let mut out = [0_u8; 64];
        out.copy_from_slice(&fixed.to_bytes());
        Ok(out)
    }

    fn keychain_load_pkcs8(account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, PlatformError> {
        let svc = cf_str("dev.auriga.keyvault")?;
        let acct = cf_str(account)?;
        // SAFETY: 查询标准用户登录钥匙串通用密码项。
        let query = unsafe {
            cf_dict(
                &[kSecClass, kSecAttrService, kSecAttrAccount, kSecReturnData],
                &[kSecClassGenericPassword, svc.0, acct.0, kCFBooleanTrue],
            )?
        };
        let mut result: CFTypeRef = std::ptr::null();
        // SAFETY: 执行钥匙串查找。
        let status = unsafe { SecItemCopyMatching(query.0, &raw mut result) };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != ERR_SEC_SUCCESS || result.is_null() {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("读取 macOS Keychain 条目失败 (OSStatus={status})"),
            });
        }
        let data_guard = CfOwned(result);
        // SAFETY: `data_guard.0` 为 `CFDataRef`。
        let len = usize::try_from(unsafe { CFDataGetLength(data_guard.0) }).unwrap_or(0);
        // SAFETY: `data_guard.0` 为 `CFDataRef`。
        let ptr = unsafe { CFDataGetBytePtr(data_guard.0) };
        if ptr.is_null() || len == 0 {
            return Err(PlatformError::KeyVaultOperationFailed {
                reason: "macOS Keychain 存储密钥为空".to_owned(),
            });
        }
        // SAFETY: `ptr` 指向长度为 `len` 的字节切片。
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        Ok(Some(Zeroizing::new(slice.to_vec())))
    }

    fn keychain_store_pkcs8(account: &str, pkcs8_der: &[u8]) -> Result<(), PlatformError> {
        let svc = cf_str("dev.auriga.keyvault")?;
        let acct = cf_str(account)?;
        let val = cf_data(pkcs8_der)?;
        // SAFETY: 先清理可能存在的旧条目，再原子写入新条目。
        let del_query = unsafe {
            cf_dict(
                &[kSecClass, kSecAttrService, kSecAttrAccount],
                &[kSecClassGenericPassword, svc.0, acct.0],
            )?
        };
        // SAFETY: 删除已有项。
        let _ = unsafe { SecItemDelete(del_query.0) };

        // SAFETY: 写入受系统钥匙串保护的条目。
        let add_attrs = unsafe {
            cf_dict(
                &[
                    kSecClass,
                    kSecAttrService,
                    kSecAttrAccount,
                    kSecAttrAccessible,
                    kSecValueData,
                ],
                &[
                    kSecClassGenericPassword,
                    svc.0,
                    acct.0,
                    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                    val.0,
                ],
            )?
        };
        // SAFETY: 新增钥匙串条目。
        let status = unsafe { SecItemAdd(add_attrs.0, std::ptr::null_mut()) };
        if status != ERR_SEC_SUCCESS {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("写入 macOS Keychain 失败 (OSStatus={status})"),
            });
        }
        Ok(())
    }

    pub(super) fn load_or_init_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if !policy.prefer_hardware || policy.isolated_namespace.is_some() {
            let path = isolated_keyfile_path(purpose, policy);
            if let Some(pkcs8_der) = read_verified_unix_keyfile(&path)? {
                return PlatformSigningKey::from_software_pkcs8(
                    purpose,
                    pkcs8_der,
                    KeyProtectionLevel::DegradedKeyFile,
                );
            }
            let pkcs8_der = generate_software_p256_pkcs8()?;
            let key = PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der.clone(),
                KeyProtectionLevel::DegradedKeyFile,
            )?;
            atomic_write_restricted_bytes(&path, &pkcs8_der)?;
            return Ok(key);
        }

        // 生产路径：优先 Secure Enclave，否则回退标准登录钥匙串。
        let account = slot_account(purpose, policy)?;
        if keychain_load_pkcs8(&account)?.is_none() {
            let tag = read_se_slot_tag(purpose, policy)?;
            if let Ok(Some(se_key)) = find_se_key(&tag) {
                let spki_der = export_sec_key_spki(se_key.0)?;
                let metadata =
                    build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
                return Ok(PlatformSigningKey {
                    metadata,
                    backend: SigningBackend::MacOsSecureEnclave { tag },
                });
            }
            if let Ok(se_key) = create_se_key(&tag) {
                let spki_der = export_sec_key_spki(se_key.0)?;
                let metadata =
                    build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
                return Ok(PlatformSigningKey {
                    metadata,
                    backend: SigningBackend::MacOsSecureEnclave { tag },
                });
            }
        }

        if let Some(pkcs8_der) = keychain_load_pkcs8(&account)? {
            return PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der,
                KeyProtectionLevel::OsProtectedUserStore,
            );
        }
        let pkcs8_der = generate_software_p256_pkcs8()?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der.clone(),
            KeyProtectionLevel::OsProtectedUserStore,
        )?;
        keychain_store_pkcs8(&account, &pkcs8_der)?;
        Ok(key)
    }

    pub(super) fn load_key_if_exists(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Option<PlatformSigningKey>, PlatformError> {
        if !policy.prefer_hardware || policy.isolated_namespace.is_some() {
            let path = isolated_keyfile_path(purpose, policy);
            let Some(pkcs8_der) = read_verified_unix_keyfile(&path)? else {
                return Ok(None);
            };
            return Ok(Some(PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der,
                KeyProtectionLevel::DegradedKeyFile,
            )?));
        }

        let tag = read_se_slot_tag(purpose, policy)?;
        if let Ok(Some(se_key)) = find_se_key(&tag) {
            let spki_der = export_sec_key_spki(se_key.0)?;
            let metadata =
                build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
            return Ok(Some(PlatformSigningKey {
                metadata,
                backend: SigningBackend::MacOsSecureEnclave { tag },
            }));
        }
        let account = slot_account(purpose, policy)?;
        if let Some(pkcs8_der) = keychain_load_pkcs8(&account)? {
            return Ok(Some(PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der,
                KeyProtectionLevel::OsProtectedUserStore,
            )?));
        }
        // 与 Windows 对齐：当硬件 SE 与登录 Keychain 均无条目时，只读补充检查隔离密钥文件。
        let path = isolated_keyfile_path(purpose, policy);
        let Some(pkcs8_der) = read_verified_unix_keyfile(&path)? else {
            return Ok(None);
        };
        Ok(Some(PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der,
            KeyProtectionLevel::DegradedKeyFile,
        )?))
    }

    pub(super) fn rotate_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if !policy.prefer_hardware || policy.isolated_namespace.is_some() {
            let path = isolated_keyfile_path(purpose, policy);
            let pkcs8_der = generate_software_p256_pkcs8()?;
            let key = PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der.clone(),
                KeyProtectionLevel::DegradedKeyFile,
            )?;
            atomic_write_restricted_bytes(&path, &pkcs8_der)?;
            return Ok(key);
        }

        let account = slot_account(purpose, policy)?;
        if keychain_load_pkcs8(&account)?.is_none() {
            let dir_hash = compute_dir_hash_hex(policy)?;
            let slot_path = keys_storage_dir(policy).join(format!("{}.se.slot", purpose.as_str()));
            let old_gen = fs::read_to_string(&slot_path)
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let next_gen = old_gen.saturating_add(1);
            let next_tag = format!(
                "dev.auriga.se.{}.{}.g{next_gen}",
                purpose.as_str(),
                &dir_hash[..16]
            );
            if let Ok(se_key) = create_se_key(&next_tag) {
                let spki_der = export_sec_key_spki(se_key.0)?;
                atomic_write_restricted_bytes(&slot_path, next_gen.to_string().as_bytes())?;
                let metadata =
                    build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
                return Ok(PlatformSigningKey {
                    metadata,
                    backend: SigningBackend::MacOsSecureEnclave { tag: next_tag },
                });
            }
        }

        let pkcs8_der = generate_software_p256_pkcs8()?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der.clone(),
            KeyProtectionLevel::OsProtectedUserStore,
        )?;
        keychain_store_pkcs8(&account, &pkcs8_der)?;
        Ok(key)
    }

    #[cfg(test)]
    pub(super) fn try_load_or_init_se_probe(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        let tag = read_se_slot_tag(purpose, policy)?;
        let se_key = match find_se_key(&tag)? {
            Some(k) => k,
            None => create_se_key(&tag)?,
        };
        let spki_der = export_sec_key_spki(se_key.0)?;
        let metadata = build_metadata(purpose, spki_der, KeyProtectionLevel::HardwareNonExportable);
        Ok(PlatformSigningKey {
            metadata,
            backend: SigningBackend::MacOsSecureEnclave { tag },
        })
    }
}

// ================================ Linux 实现 ================================

#[cfg(all(unix, not(target_os = "macos")))]
mod linux_impl {
    use super::*;
    use std::ffi::OsString;
    use std::time::Duration;

    use crate::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    const SECRET_TOOL_CANDIDATES: &[&str] = &[
        "/usr/bin/secret-tool",
        "/bin/secret-tool",
        "/usr/local/bin/secret-tool",
    ];
    const SECRET_TOOL_TIMEOUT: Duration = Duration::from_secs(3);

    fn keyfile_path(purpose: KeyPurpose, policy: &KeyVaultPolicy) -> PathBuf {
        keys_storage_dir(policy).join(format!("{}.pkcs8.key", purpose.as_str()))
    }

    fn secret_tool_account(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<String, PlatformError> {
        let dir_hash = compute_dir_hash_hex(policy)?;
        Ok(format!("auriga-{}-{}", purpose.as_str(), &dir_hash[..16]))
    }

    fn resolve_secret_tool_exe(policy: &KeyVaultPolicy) -> Option<PathBuf> {
        if let Some(override_path) = &policy.secret_tool_override {
            if override_path.is_file() {
                return Some(override_path.clone());
            }
            return None;
        }
        let has_dbus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty());
        if !has_dbus {
            return None;
        }
        SECRET_TOOL_CANDIDATES
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }

    fn run_secret_tool_lookup(
        exe: &Path,
        account: &str,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, PlatformError> {
        let registry = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("lookup"),
            OsString::from("service"),
            OsString::from("auriga-keyvault"),
            OsString::from("account"),
            OsString::from(account),
        ];
        spec.stdin = ProcessStdio::Null;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;

        let mut spawned = registry.spawn_captured(&spec)?;
        let code = match spawned.group.wait_timeout(SECRET_TOOL_TIMEOUT)? {
            Some(c) => c,
            None => {
                let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
                return Err(PlatformError::KeyVaultUnavailable {
                    reason: "调用 secret-tool lookup 超时（3 秒）并已回收受管子进程".to_owned(),
                });
            }
        };
        let mut raw_stdout = Zeroizing::new(Vec::new());
        if let Some(mut out) = spawned.stdout.take() {
            out.read_to_end(&mut raw_stdout)
                .map_err(|err| PlatformError::io("读取 secret-tool 输出", err))?;
        }
        if code != 0 {
            if raw_stdout.is_empty() && code == 1 {
                return Ok(None);
            }
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("secret-tool lookup 执行失败（exit={code}）"),
            });
        }
        let text = Zeroizing::new(String::from_utf8(raw_stdout.to_vec()).map_err(|_| {
            PlatformError::KeyVaultOperationFailed {
                reason: "secret-tool 输出包含非 UTF-8 数据".to_owned(),
            }
        })?);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let der = STANDARD
            .decode(trimmed)
            .map_err(|_| PlatformError::KeyVaultOperationFailed {
                reason: "secret-tool 存储的密钥不是合法 Base64".to_owned(),
            })?;
        Ok(Some(Zeroizing::new(der)))
    }

    fn run_secret_tool_store(
        exe: &Path,
        account: &str,
        pkcs8_der: &[u8],
    ) -> Result<(), PlatformError> {
        let registry = ManagedProcessRegistry::new();
        let mut spec = ManagedProcessSpec::new(exe);
        spec.args = vec![
            OsString::from("store"),
            OsString::from("--label"),
            OsString::from("Auriga KeyVault"),
            OsString::from("service"),
            OsString::from("auriga-keyvault"),
            OsString::from("account"),
            OsString::from(account),
        ];
        spec.stdin = ProcessStdio::Piped;
        spec.stdout = ProcessStdio::Piped;
        spec.stderr = ProcessStdio::Piped;

        let mut spawned = registry.spawn_captured(&spec)?;
        let encoded = Zeroizing::new(STANDARD.encode(pkcs8_der));
        if let Some(mut stdin) = spawned.stdin.take() {
            stdin
                .write_all(encoded.as_bytes())
                .and_then(|()| stdin.flush())
                .map_err(|err| PlatformError::io("向 secret-tool stdin 写入密钥", err))?;
            // 立即释放 stdin 句柄以投递 EOF，防止对端等待读完而永久阻塞。
            drop(stdin);
        }
        let code = match spawned.group.wait_timeout(SECRET_TOOL_TIMEOUT)? {
            Some(c) => c,
            None => {
                let _ = spawned.group.terminate_and_wait(Duration::from_secs(2));
                return Err(PlatformError::KeyVaultUnavailable {
                    reason: "调用 secret-tool store 超时（3 秒）并已回收受管子进程".to_owned(),
                });
            }
        };
        if code != 0 {
            return Err(PlatformError::KeyVaultUnavailable {
                reason: format!("secret-tool store 写入失败（exit={code}）"),
            });
        }
        Ok(())
    }

    fn linux_unavailable_error() -> PlatformError {
        PlatformError::KeyVaultUnavailable {
            reason: "未检测到可用桌面 Secret Service（secret-tool / DBUS_SESSION_BUS_ADDRESS），且未显式授权密钥文件降级；请启动密钥环或显式设置 --allow-linux-keyfile-fallback / AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1 / auriga.toml [security].allow_linux_keyfile_fallback = true".to_owned(),
        }
    }

    pub(super) fn load_or_init_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if let Some(exe) = resolve_secret_tool_exe(policy) {
            let account = secret_tool_account(purpose, policy)?;
            if let Some(pkcs8_der) = run_secret_tool_lookup(&exe, &account)? {
                return PlatformSigningKey::from_software_pkcs8(
                    purpose,
                    pkcs8_der,
                    KeyProtectionLevel::OsProtectedUserStore,
                );
            }
            let pkcs8_der = generate_software_p256_pkcs8()?;
            let key = PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der.clone(),
                KeyProtectionLevel::OsProtectedUserStore,
            )?;
            run_secret_tool_store(&exe, &account, &pkcs8_der)?;
            return Ok(key);
        }

        if !policy.allow_linux_keyfile_fallback {
            return Err(linux_unavailable_error());
        }

        let path = keyfile_path(purpose, policy);
        if let Some(pkcs8_der) = read_verified_unix_keyfile(&path)? {
            return PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der,
                KeyProtectionLevel::DegradedKeyFile,
            );
        }
        let pkcs8_der = generate_software_p256_pkcs8()?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der.clone(),
            KeyProtectionLevel::DegradedKeyFile,
        )?;
        atomic_write_restricted_bytes(&path, &pkcs8_der)?;
        Ok(key)
    }

    pub(super) fn load_key_if_exists(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<Option<PlatformSigningKey>, PlatformError> {
        if let Some(exe) = resolve_secret_tool_exe(policy) {
            let account = secret_tool_account(purpose, policy)?;
            let Some(pkcs8_der) = run_secret_tool_lookup(&exe, &account)? else {
                return Ok(None);
            };
            return Ok(Some(PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der,
                KeyProtectionLevel::OsProtectedUserStore,
            )?));
        }

        if !policy.allow_linux_keyfile_fallback {
            return Err(linux_unavailable_error());
        }
        let path = keyfile_path(purpose, policy);
        let Some(pkcs8_der) = read_verified_unix_keyfile(&path)? else {
            return Ok(None);
        };
        Ok(Some(PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der,
            KeyProtectionLevel::DegradedKeyFile,
        )?))
    }

    pub(super) fn rotate_key(
        purpose: KeyPurpose,
        policy: &KeyVaultPolicy,
    ) -> Result<PlatformSigningKey, PlatformError> {
        if let Some(exe) = resolve_secret_tool_exe(policy) {
            let account = secret_tool_account(purpose, policy)?;
            let pkcs8_der = generate_software_p256_pkcs8()?;
            let key = PlatformSigningKey::from_software_pkcs8(
                purpose,
                pkcs8_der.clone(),
                KeyProtectionLevel::OsProtectedUserStore,
            )?;
            run_secret_tool_store(&exe, &account, &pkcs8_der)?;
            return Ok(key);
        }

        if !policy.allow_linux_keyfile_fallback {
            return Err(linux_unavailable_error());
        }
        let path = keyfile_path(purpose, policy);
        let pkcs8_der = generate_software_p256_pkcs8()?;
        let key = PlatformSigningKey::from_software_pkcs8(
            purpose,
            pkcs8_der.clone(),
            KeyProtectionLevel::DegradedKeyFile,
        )?;
        atomic_write_restricted_bytes(&path, &pkcs8_der)?;
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(prefix: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "auriga-keyvault-test-{prefix}-{}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("创建测试目录失败：{e}"));
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn isolated_policy(dir: &Path) -> KeyVaultPolicy {
        KeyVaultPolicy {
            data_dir: dir.to_path_buf(),
            allow_linux_keyfile_fallback: true,
            prefer_hardware: false,
            isolated_namespace: Some("unit-test".to_owned()),
            secret_tool_override: None,
        }
    }

    #[test]
    fn plat_017_directory_and_purpose_isolation_fingerprint_rotation_and_redaction() {
        let dir_a = TempTestDir::new("dir-a");
        let dir_b = TempTestDir::new("dir-b");
        let pol_a = isolated_policy(dir_a.path());
        let pol_b = isolated_policy(dir_b.path());

        let node_a1 =
            load_or_init_key(KeyPurpose::NodeIdentity, &pol_a).unwrap_or_else(|e| panic!("{e}"));
        let desk_a =
            load_or_init_key(KeyPurpose::DesktopDevice, &pol_a).unwrap_or_else(|e| panic!("{e}"));
        let node_b =
            load_or_init_key(KeyPurpose::NodeIdentity, &pol_b).unwrap_or_else(|e| panic!("{e}"));
        let desk_b =
            load_or_init_key(KeyPurpose::DesktopDevice, &pol_b).unwrap_or_else(|e| panic!("{e}"));

        // 4 个槽位相互隔离，公钥与派生 nodeId 彼此不同。
        let fps = [
            node_a1.metadata().fingerprint_sha256.as_str(),
            desk_a.metadata().fingerprint_sha256.as_str(),
            node_b.metadata().fingerprint_sha256.as_str(),
            desk_b.metadata().fingerprint_sha256.as_str(),
        ];
        for i in 0..fps.len() {
            assert_eq!(fps[i].len(), 64);
            assert!(
                fps[i]
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
            for j in (i + 1)..fps.len() {
                assert_ne!(fps[i], fps[j], "不同目录或不同用途槽位指纹不得碰撞");
            }
        }
        assert_eq!(
            node_a1.metadata().derived_node_id,
            format!("node_{}", &node_a1.metadata().fingerprint_sha256[..32])
        );

        // 签名与 SPKI 验签稳定。
        let sig_a = node_a1
            .sign_es256(b"auriga-keyvault-check")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(verify_es256_spki(
            &node_a1.metadata().spki_der,
            b"auriga-keyvault-check",
            &sig_a
        ));
        assert!(!verify_es256_spki(
            &node_b.metadata().spki_der,
            b"auriga-keyvault-check",
            &sig_a
        ));

        // 释放后重新加载，100% 保持相同 SPKI、指纹与 nodeId。
        let expected_meta = node_a1.metadata().clone();
        drop(node_a1);
        let reloaded = load_key_if_exists(KeyPurpose::NodeIdentity, &pol_a)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("已初始化密钥必须可重新加载"));
        assert_eq!(reloaded.metadata().spki_der, expected_meta.spki_der);
        assert_eq!(reloaded.metadata().spki_b64, expected_meta.spki_b64);
        assert_eq!(
            reloaded.metadata().fingerprint_sha256,
            expected_meta.fingerprint_sha256
        );
        assert_eq!(
            reloaded.metadata().derived_node_id,
            expected_meta.derived_node_id
        );

        // 调试脱敏输出不得含私钥或 PKCS#8 DER 字节片段。
        let debug_str = format!("{reloaded:?}");
        assert!(debug_str.contains("[REDACTED]"));
        assert!(debug_str.contains(&expected_meta.fingerprint_sha256));
        assert!(!debug_str.contains("PRIVATE KEY"));

        // 轮转生成全新密钥且不破坏原测试逻辑。
        let rotated = rotate_node_key(&pol_a).unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(
            rotated.metadata().fingerprint_sha256,
            expected_meta.fingerprint_sha256
        );
        assert_ne!(
            rotated.metadata().derived_node_id,
            expected_meta.derived_node_id
        );

        // 轮转写入失败时（模拟策略拒绝或目标文件不可覆盖），原密钥必须保持完好无损。
        let mut bad_pol = pol_a.clone();
        bad_pol.isolated_namespace = Some("../bad".to_owned());
        assert!(rotate_node_key(&bad_pol).is_err());
        let after_failed_rotate = load_node_key_if_exists(&pol_a)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("轮转失败后原密钥必须仍存在"));
        assert_eq!(
            after_failed_rotate.metadata().fingerprint_sha256,
            rotated.metadata().fingerprint_sha256
        );

        // 未初始化目录 load_key_if_exists 返回 None。
        let dir_empty = TempTestDir::new("empty");
        let pol_empty = isolated_policy(dir_empty.path());
        assert!(
            load_node_key_if_exists(&pol_empty)
                .unwrap_or_else(|e| panic!("{e}"))
                .is_none()
        );

        // `parse_p256_spki_b64` 正反校验。
        let parsed =
            parse_p256_spki_b64(&rotated.metadata().spki_b64).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(parsed, rotated.metadata().spki_der);
        assert!(parse_p256_spki_b64("not-base64!@#").is_err());
        assert!(parse_p256_spki_b64(&STANDARD.encode(b"not-a-key")).is_err());
    }

    #[test]
    fn zeroizing_buffer_clears_memory_on_zeroize() {
        let mut secret = Zeroizing::new(vec![0xA5_u8; 64]);
        assert!(secret.iter().all(|&b| b == 0xA5));
        secret.zeroize();
        assert!(secret.is_empty() || secret.iter().all(|&b| b == 0));
    }

    #[cfg(windows)]
    #[test]
    fn windows_dpapi_binds_entropy_to_data_dir_and_purpose() {
        let dir_a = TempTestDir::new("win-dpapi-a");
        let dir_b = TempTestDir::new("win-dpapi-b");
        let pol_a = KeyVaultPolicy {
            data_dir: dir_a.path().to_path_buf(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: None,
        };
        let pol_b = KeyVaultPolicy {
            data_dir: dir_b.path().to_path_buf(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: None,
        };

        let key_a = load_or_init_node_key(&pol_a).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            key_a.metadata().protection_level,
            KeyProtectionLevel::OsProtectedUserStore
        );
        let dpapi_a = dir_a.path().join("keys").join("node_identity.dpapi");
        assert!(dpapi_a.is_file(), "DPAPI 密文文件必须存在");

        // 跨目录移植 DPAPI 文件必须解密失败（目录熵绑定）。
        let dpapi_b_dir = dir_b.path().join("keys");
        fs::create_dir_all(&dpapi_b_dir).unwrap_or_else(|e| panic!("{e}"));
        fs::copy(&dpapi_a, dpapi_b_dir.join("node_identity.dpapi"))
            .unwrap_or_else(|e| panic!("{e}"));
        let transplant = load_node_key_if_exists(&pol_b);
        assert!(transplant.is_err(), "跨目录移植 DPAPI 密文必须解密失败");
        let err_msg = format!("{}", transplant.unwrap_err());
        assert!(!err_msg.contains("PRIVATE KEY"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "需要配备物理 TPM 2.0 且当前账户有权创建持久化平台 CNG 密钥的 Windows 主机"]
    fn windows_physical_tpm_non_exportable_probe() {
        let dir = TempTestDir::new("win-tpm-probe");
        let pol = KeyVaultPolicy::for_data_dir(dir.path());
        let key = windows_impl::try_load_or_init_tpm_probe(KeyPurpose::NodeIdentity, &pol)
            .unwrap_or_else(|e| panic!("物理 TPM 探针失败：{e}"));
        assert_eq!(
            key.metadata().protection_level,
            KeyProtectionLevel::HardwareNonExportable
        );
        let sig = key
            .sign_es256(b"tpm-probe")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(verify_es256_spki(
            &key.metadata().spki_der,
            b"tpm-probe",
            &sig
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "需要具备 Apple Secure Enclave 硬件且经签名授权的 macOS 主机"]
    fn macos_physical_secure_enclave_probe() {
        let dir = TempTestDir::new("macos-se-probe");
        let pol = KeyVaultPolicy::for_data_dir(dir.path());
        let key = macos_impl::try_load_or_init_se_probe(KeyPurpose::NodeIdentity, &pol)
            .unwrap_or_else(|e| panic!("Secure Enclave 探针失败：{e}"));
        assert_eq!(
            key.metadata().protection_level,
            KeyProtectionLevel::HardwareNonExportable
        );
        let sig = key
            .sign_es256(b"se-probe")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(verify_es256_spki(
            &key.metadata().spki_der,
            b"se-probe",
            &sig
        ));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn plat_018_linux_default_denies_without_keyring_and_enforces_0600_no_symlink() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        // 1. 无可用 Secret Service 且未显式授权降级时默认拒绝启动。
        let dir_deny = TempTestDir::new("linux-deny");
        let pol_deny = KeyVaultPolicy {
            data_dir: dir_deny.path().to_path_buf(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(dir_deny.path().join("nonexistent-secret-tool")),
        };
        let deny_res = load_or_init_node_key(&pol_deny);
        assert!(matches!(
            deny_res,
            Err(PlatformError::KeyVaultUnavailable { .. })
        ));

        // 2. 宽松权限 0644 必须拒绝。
        let dir_perm = TempTestDir::new("linux-perm");
        let pol_perm = KeyVaultPolicy {
            data_dir: dir_perm.path().to_path_buf(),
            allow_linux_keyfile_fallback: true,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(dir_perm.path().join("nonexistent-secret-tool")),
        };
        let _ok_key = load_or_init_node_key(&pol_perm).unwrap_or_else(|e| panic!("{e}"));
        let key_path = dir_perm.path().join("keys").join("node_identity.pkcs8.key");
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o644))
            .unwrap_or_else(|e| panic!("{e}"));
        let bad_perm = load_or_init_node_key(&pol_perm);
        assert!(matches!(
            bad_perm,
            Err(PlatformError::KeyVaultSecurityViolation { .. })
        ));

        // 3. 符号链接必须被 O_NOFOLLOW 拒绝。
        let dir_sym = TempTestDir::new("linux-sym");
        let real_file = dir_sym.path().join("real.key");
        fs::write(&real_file, b"dummy").unwrap_or_else(|e| panic!("{e}"));
        fs::set_permissions(&real_file, fs::Permissions::from_mode(0o600))
            .unwrap_or_else(|e| panic!("{e}"));
        let keys_dir = dir_sym.path().join("keys");
        fs::create_dir_all(&keys_dir).unwrap_or_else(|e| panic!("{e}"));
        symlink(&real_file, keys_dir.join("node_identity.pkcs8.key"))
            .unwrap_or_else(|e| panic!("{e}"));
        let pol_sym = KeyVaultPolicy {
            data_dir: dir_sym.path().to_path_buf(),
            allow_linux_keyfile_fallback: true,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(dir_sym.path().join("nonexistent-secret-tool")),
        };
        let sym_res = load_or_init_node_key(&pol_sym);
        assert!(matches!(
            sym_res,
            Err(PlatformError::KeyVaultSecurityViolation { .. })
        ));

        // 4. 合法显式 0600 降级文件正常读写并上报 DegradedKeyFile。
        let dir_ok = TempTestDir::new("linux-ok");
        let pol_ok = KeyVaultPolicy {
            data_dir: dir_ok.path().to_path_buf(),
            allow_linux_keyfile_fallback: true,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(dir_ok.path().join("nonexistent-secret-tool")),
        };
        let k1 = load_or_init_node_key(&pol_ok).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            k1.metadata().protection_level,
            KeyProtectionLevel::DegradedKeyFile
        );
        let meta = fs::metadata(dir_ok.path().join("keys").join("node_identity.pkcs8.key"))
            .unwrap_or_else(|e| panic!("{e}"));
        use std::os::unix::fs::MetadataExt as _;
        assert_eq!(meta.mode() & 0o777, 0o600);
        let k2 = load_or_init_node_key(&pol_ok).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            k1.metadata().fingerprint_sha256,
            k2.metadata().fingerprint_sha256
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn plat_018_linux_secret_tool_mock_stdin_and_timeout_reclaim() {
        use std::os::unix::fs::PermissionsExt as _;

        // 1. 模拟正常 secret-tool 桩（stdin 写入，argv 零私钥）。
        let dir_mock = TempTestDir::new("linux-st-mock");
        let store_file = dir_mock.path().join("secret_store.txt");
        let argv_log = dir_mock.path().join("argv.log");
        let script = dir_mock.path().join("mock-secret-tool.sh");
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"lookup\" ]; then\n  if [ -f '{}' ]; then cat '{}'; exit 0; else exit 1; fi\nelif [ \"$1\" = \"store\" ]; then\n  cat > '{}'; exit 0\nfi\nexit 2\n",
            argv_log.display(),
            store_file.display(),
            store_file.display(),
            store_file.display()
        );
        fs::write(&script, body).unwrap_or_else(|e| panic!("{e}"));
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));

        let pol = KeyVaultPolicy {
            data_dir: dir_mock.path().to_path_buf(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(script),
        };
        let k1 = load_or_init_node_key(&pol).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            k1.metadata().protection_level,
            KeyProtectionLevel::OsProtectedUserStore
        );
        let k2 = load_or_init_node_key(&pol).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            k1.metadata().fingerprint_sha256,
            k2.metadata().fingerprint_sha256
        );
        let stored_b64 = fs::read_to_string(&store_file).unwrap_or_else(|e| panic!("{e}"));
        let argv_text = fs::read_to_string(&argv_log).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            !argv_text.contains(stored_b64.trim()),
            "命令行参数绝不可出现密钥密文"
        );

        // 2. 模拟挂起 secret-tool 桩触发 3s 超时与受管进程组回收。
        let dir_hang = TempTestDir::new("linux-st-hang");
        let hang_script = dir_hang.path().join("hang-secret-tool.sh");
        fs::write(&hang_script, "#!/bin/sh\nsleep 10\n").unwrap_or_else(|e| panic!("{e}"));
        fs::set_permissions(&hang_script, fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        let pol_hang = KeyVaultPolicy {
            data_dir: dir_hang.path().to_path_buf(),
            allow_linux_keyfile_fallback: false,
            prefer_hardware: false,
            isolated_namespace: None,
            secret_tool_override: Some(hang_script),
        };
        let err = load_or_init_node_key(&pol_hang).unwrap_err();
        assert!(matches!(err, PlatformError::KeyVaultUnavailable { .. }));
    }
}
