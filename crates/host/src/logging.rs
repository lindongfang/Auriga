//! 无头宿主结构化轮转日志与敏感信息全链路脱敏。
//!
//! - 严格仅使用纯 `std::fs` + `tracing_subscriber::filter::Targets` + `.with_ansi(false)`，
//!   避免引入 `env-filter` / `ansi` 引起的历史 CVE 与多版本冲突；
//! - 所有密钥载体使用 [`Redacted`] 包装，日志行写出前同步经过文本规则脱敏；
//! - 支持按单文件字节上限自动滚动重命名，并清理超出保留天数的历史归档。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_contract::HostLogLevel;
use tracing::metadata::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;

/// 单份日志文件默认轮转阈值（10 MiB）。
pub const DEFAULT_MAX_LOG_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// 日志历史归档默认保留天数（7 天）。
pub const DEFAULT_LOG_RETENTION_DAYS: u32 = 7;

/// 敏感字符串或凭据载体脱敏包装类型：`Debug` 与 `Display` 一律只输出 `[REDACTED]`。
#[derive(Clone, Eq, PartialEq)]
pub struct Redacted<T>(pub T);

impl<T> Redacted<T> {
    /// 构造脱敏包装器。
    #[must_use]
    pub const fn new(inner: T) -> Self {
        Self(inner)
    }

    /// 访问内部原始引用（仅限向授权子进程/加密库传参时使用，严禁格式化输出）。
    #[must_use]
    pub const fn expose_secret(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// 对日志、诊断或错误文本中的已知密钥、令牌、PEM 私钥块与签名/JWS 断言执行脱敏替换。
#[must_use]
pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = redact_pem_private_keys(input);
    out = redact_url_queries(&out);
    out = redact_bearer_tokens(&out);
    for prefix in [
        "sk-ant-",
        "sk-proj-",
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "xoxb-",
        "xoxp-",
        "AIza",
        "eyJ",
        "auriga-pair:v1:",
    ] {
        out = redact_prefixed_token(&out, prefix);
    }
    redact_known_kv_secrets(&out)
}

fn redact_known_kv_secrets(input: &str) -> String {
    const REDACT_KV_KEYS: &[&str] = &[
        "api_key=",
        "API_KEY=",
        "token=",
        "TOKEN=",
        "secret=",
        "SECRET=",
        "password=",
        "PASSWORD=",
        "authorization=",
        "Authorization=",
        "private_key=",
        "privateKey=",
        "pkcs8=",
        "compact_jws=",
        "compactJws=",
        "assertion=",
        "jws=",
        "pairing_token=",
        "pairingToken=",
        "pairing_code=",
        "pairingCode=",
        "poll_token=",
        "pollToken=",
        "X-Auriga-Poll-Token=",
        "X-Auriga-Poll-Token:",
        "x-auriga-poll-token=",
        "x-auriga-poll-token:",
        "\"pairingToken\":",
        "\"pairing_token\":",
        "\"pollToken\":",
        "\"poll_token\":",
        "\"compactJws\":",
        "\"compact_jws\":",
        "\"pairingCode\":",
        "\"pairing_code\":",
        "\"hpkePublicKeyB64\":",
        "\"hpke_public_key_b64\":",
        "\"hpkePrivateKey\":",
        "\"hpke_private_key\":",
        "pairingToken:",
        "pairing_token:",
        "pollToken:",
        "poll_token:",
        "compactJws:",
        "compact_jws:",
        "pairingCode:",
        "pairing_code:",
        "hpkePublicKeyB64:",
        "hpke_public_key_b64:",
        "hpkePublicKeyB64=",
        "hpke_public_key_b64=",
        "hpkePrivateKey:",
        "hpke_private_key:",
        "hpkePrivateKey=",
        "hpke_private_key=",
        "code=",
        "access_token=",
        "accessToken=",
        "refresh_token=",
        "refreshToken=",
        "id_token=",
        "idToken=",
        "client_secret=",
        "clientSecret=",
        "state=",
        "code_verifier=",
        "codeVerifier=",
        "code_challenge=",
        "codeChallenge=",
        "session_token=",
        "sessionToken=",
        "\"code\":",
        "\"access_token\":",
        "\"accessToken\":",
        "\"refresh_token\":",
        "\"refreshToken\":",
        "\"id_token\":",
        "\"idToken\":",
        "\"client_secret\":",
        "\"clientSecret\":",
        "\"code_verifier\":",
        "\"codeVerifier\":",
        "\"code_challenge\":",
        "\"codeChallenge\":",
        "\"session_token\":",
        "\"sessionToken\":",
    ];
    let mut out = input.to_owned();
    for key_eq in REDACT_KV_KEYS {
        out = redact_kv_secret(&out, key_eq);
    }
    out
}

fn redact_url_queries(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut pos = 0usize;
    while pos < input.len() {
        let next_https = lower[pos..].find("https://").map(|o| pos + o);
        let next_http = lower[pos..].find("http://").map(|o| pos + o);
        let next = match (next_https, next_http) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(start) = next else {
            result.push_str(&input[pos..]);
            break;
        };
        result.push_str(&input[pos..start]);
        let rest = &input[start..];
        let scheme_len = if lower[start..].starts_with("https://") {
            "https://".len()
        } else {
            "http://".len()
        };
        let url_len = rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | ',')
            })
            .unwrap_or(rest.len());
        let url_slice = &rest[..url_len];
        let after_scheme = &url_slice[scheme_len..];
        let authority_end = after_scheme
            .find(['/', '?', '#'])
            .unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        let sanitized_prefix_end = if let Some(at_rel) = authority.find('@') {
            result.push_str(&url_slice[..scheme_len]);
            result.push_str("[REDACTED_USERINFO]@");
            scheme_len + at_rel + 1
        } else {
            0
        };
        let tail = &url_slice[sanitized_prefix_end..];
        match (tail.find('?'), tail.find('#')) {
            (Some(q_idx), Some(h_idx)) => {
                let cut = q_idx.min(h_idx);
                result.push_str(&tail[..cut]);
                result.push_str(if cut == q_idx {
                    "?[REDACTED_QUERY]"
                } else {
                    "#[REDACTED_FRAGMENT]"
                });
            }
            (Some(q_idx), None) => {
                result.push_str(&tail[..q_idx]);
                result.push_str("?[REDACTED_QUERY]");
            }
            (None, Some(h_idx)) => {
                result.push_str(&tail[..h_idx]);
                result.push_str("#[REDACTED_FRAGMENT]");
            }
            (None, None) => {
                result.push_str(tail);
            }
        }
        pos = start + url_len;
    }
    result
}

fn redact_pem_private_keys(input: &str) -> String {
    let mut result = input.to_owned();
    for (begin_marker, end_marker) in [
        ("-----BEGIN PRIVATE KEY-----", "-----END PRIVATE KEY-----"),
        (
            "-----BEGIN EC PRIVATE KEY-----",
            "-----END EC PRIVATE KEY-----",
        ),
        (
            "-----BEGIN RSA PRIVATE KEY-----",
            "-----END RSA PRIVATE KEY-----",
        ),
        (
            "-----BEGIN ENCRYPTED PRIVATE KEY-----",
            "-----END ENCRYPTED PRIVATE KEY-----",
        ),
    ] {
        while let Some(start) = result.find(begin_marker) {
            if let Some(rel_end) = result[start..].find(end_marker) {
                let end = start + rel_end + end_marker.len();
                result.replace_range(start..end, "[REDACTED_PRIVATE_KEY]");
            } else {
                result.replace_range(start.., "[REDACTED_PRIVATE_KEY]");
                break;
            }
        }
    }
    result
}

fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let needle = "bearer ";
    let mut result = String::with_capacity(input.len());
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(needle) {
        let start = pos + rel;
        result.push_str(&input[pos..start + needle.len()]);
        let after = &input[start + needle.len()..];
        let tok_len = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}'))
            .unwrap_or(after.len());
        if tok_len > 0 {
            result.push_str("[REDACTED]");
        }
        pos = start + needle.len() + tok_len;
    }
    result.push_str(&input[pos..]);
    result
}

fn redact_prefixed_token(input: &str, prefix: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut pos = 0usize;
    while let Some(rel) = input[pos..].find(prefix) {
        let start = pos + rel;
        let prev_ok = start == 0
            || !input[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let rest = &input[start + prefix.len()..];
        let tail_len = rest
            .find(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/' | '='))
            })
            .unwrap_or(rest.len());
        if prev_ok && tail_len >= 6 {
            result.push_str(&input[pos..start]);
            result.push_str("[REDACTED]");
            pos = start + prefix.len() + tail_len;
        } else {
            let step = start + prefix.len();
            result.push_str(&input[pos..step]);
            pos = step;
        }
    }
    result.push_str(&input[pos..]);
    result
}

fn redact_kv_secret(input: &str, key_eq: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut pos = 0usize;
    while let Some(rel) = input[pos..].find(key_eq) {
        let mut start = pos + rel + key_eq.len();
        if key_eq.ends_with(':') {
            while let Some(ch) = input[start..].chars().next() {
                if ch == ' ' || ch == '\t' {
                    start += ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        if input[start..].starts_with('"') {
            start += 1;
        }
        result.push_str(&input[pos..start]);
        let rest = &input[start..];
        let val_len = rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ';' | '&' | '"' | '\'' | ')' | '}')
            })
            .unwrap_or(rest.len());
        if val_len > 0 {
            result.push_str("[REDACTED]");
        }
        pos = start + val_len;
    }
    result.push_str(&input[pos..]);
    result
}

/// 宿主轮转日志配置。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RotatingLogConfig {
    /// 日志文件存放目录（通常为 `HostPaths::log_dir`）。
    pub dir: PathBuf,
    /// 日志文件名前缀（如 `"auriga.log"`）。
    pub file_name: String,
    /// 单文件最大字节上限，写前超过即触发轮转。
    pub max_file_bytes: u64,
    /// 历史归档最长保留天数。
    pub retention_days: u32,
    /// 是否保留最近归档备份数上限（防止高频写入磁盘膨胀）。
    pub max_rotated_files: usize,
}

impl RotatingLogConfig {
    /// 构建指定目录下的默认轮转日志配置（10 MiB / 7 天）。
    #[must_use]
    pub fn for_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            file_name: "auriga.log".to_owned(),
            max_file_bytes: DEFAULT_MAX_LOG_FILE_BYTES,
            retention_days: DEFAULT_LOG_RETENTION_DAYS,
            max_rotated_files: 10,
        }
    }
}

struct WriterInner {
    config: RotatingLogConfig,
    mirror_stderr: bool,
    current_file: Option<File>,
    current_bytes: u64,
    rotation_seq: u64,
    closed: bool,
}

impl WriterInner {
    fn active_path(&self) -> PathBuf {
        self.config.dir.join(&self.config.file_name)
    }

    fn ensure_open(&mut self) -> io::Result<&mut File> {
        if self.current_file.is_none() {
            fs::create_dir_all(&self.config.dir)?;
            let path = self.active_path();
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            self.current_bytes = file.metadata().map_or(0, |m| m.len());
            self.current_file = Some(file);
        }
        self.current_file
            .as_mut()
            .ok_or_else(|| io::Error::other("日志文件未打开"))
    }

    fn rotate_if_needed(&mut self, incoming_bytes: u64) {
        let limit = self.config.max_file_bytes.max(1);
        if self.current_bytes > 0 && self.current_bytes.saturating_add(incoming_bytes) > limit {
            self.current_file.take();
            self.rotation_seq = self.rotation_seq.wrapping_add(1);
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let rotated = self.config.dir.join(format!(
                "{}.{ts}.{}",
                self.config.file_name, self.rotation_seq
            ));
            let active = self.active_path();
            if active.exists() {
                let _ = fs::rename(&active, rotated);
            }
            self.current_bytes = 0;
            self.purge_expired_archives();
        }
    }

    fn purge_expired_archives(&self) {
        let Ok(entries) = fs::read_dir(&self.config.dir) else {
            return;
        };
        let prefix = format!("{}.", self.config.file_name);
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(
                u64::from(self.config.retention_days) * 86_400,
            ))
            .unwrap_or(UNIX_EPOCH);

        let mut archives: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !name_str.starts_with(&prefix) || name_str == self.config.file_name {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::now());
            if modified < cutoff {
                let _ = fs::remove_file(entry.path());
            } else {
                archives.push((modified, entry.path()));
            }
        }
        if archives.len() > self.config.max_rotated_files {
            archives.sort_by_key(|(ts, _)| *ts);
            let drop_count = archives.len() - self.config.max_rotated_files;
            for (_, path) in archives.into_iter().take(drop_count) {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn write_sanitized(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let safe = redact_sensitive_text(&text);
        let safe_bytes = safe.as_bytes();
        if !self.closed {
            self.rotate_if_needed(u64::try_from(safe_bytes.len()).unwrap_or(u64::MAX));
            let file = self.ensure_open()?;
            file.write_all(safe_bytes)?;
            file.flush()?;
            self.current_bytes = self
                .current_bytes
                .saturating_add(u64::try_from(safe_bytes.len()).unwrap_or(0));
        }
        if self.mirror_stderr {
            let mut stderr = io::stderr().lock();
            let _ = stderr.write_all(safe_bytes);
            let _ = stderr.flush();
        }
        Ok(buf.len())
    }
}

/// 严格脱敏的宿主生效日志级别摘要（严禁保存或透传原始 `RUST_LOG` 字符串或模块目标名）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveLogLevelSummary {
    /// 宿主当前生效的最大日志级别（严格闭合枚举）。
    pub effective_log_level: HostLogLevel,
    /// 当前生效日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace`）。
    pub log_level_elevated: bool,
}

impl Default for EffectiveLogLevelSummary {
    fn default() -> Self {
        Self::from_level(HostLogLevel::Info)
    }
}

impl EffectiveLogLevelSummary {
    /// 根据闭合日志级别枚举构造脱敏摘要。
    #[must_use]
    pub const fn from_level(level: HostLogLevel) -> Self {
        Self {
            effective_log_level: level,
            log_level_elevated: level.is_elevated(),
        }
    }
}

const LOG_LEVEL_UNSET: u8 = u8::MAX;
static RECORDED_EFFECTIVE_LOG_LEVEL: AtomicU8 = AtomicU8::new(LOG_LEVEL_UNSET);

const fn encode_host_log_level(level: HostLogLevel) -> u8 {
    match level {
        HostLogLevel::Off => 0,
        HostLogLevel::Error => 1,
        HostLogLevel::Warn => 2,
        HostLogLevel::Info => 3,
        HostLogLevel::Debug => 4,
        HostLogLevel::Trace => 5,
        HostLogLevel::Unknown => 6,
    }
}

const fn decode_host_log_level(raw: u8) -> Option<HostLogLevel> {
    match raw {
        0 => Some(HostLogLevel::Off),
        1 => Some(HostLogLevel::Error),
        2 => Some(HostLogLevel::Warn),
        3 => Some(HostLogLevel::Info),
        4 => Some(HostLogLevel::Debug),
        5 => Some(HostLogLevel::Trace),
        6 => Some(HostLogLevel::Unknown),
        _ => None,
    }
}

const fn level_filter_to_host_log_level(filter: LevelFilter) -> HostLogLevel {
    match filter {
        LevelFilter::OFF => HostLogLevel::Off,
        LevelFilter::ERROR => HostLogLevel::Error,
        LevelFilter::WARN => HostLogLevel::Warn,
        LevelFilter::INFO => HostLogLevel::Info,
        LevelFilter::DEBUG => HostLogLevel::Debug,
        LevelFilter::TRACE => HostLogLevel::Trace,
    }
}

const fn host_log_level_verbosity(level: HostLogLevel) -> u8 {
    match level {
        HostLogLevel::Off | HostLogLevel::Unknown => 0,
        HostLogLevel::Error => 1,
        HostLogLevel::Warn => 2,
        HostLogLevel::Info => 3,
        HostLogLevel::Debug => 4,
        HostLogLevel::Trace => 5,
    }
}

const fn more_verbose_level(a: HostLogLevel, b: HostLogLevel) -> HostLogLevel {
    if host_log_level_verbosity(b) > host_log_level_verbosity(a) {
        b
    } else {
        a
    }
}

/// 从已解析的 `Targets` 过滤规则中提取严格闭合枚举化的最大生效日志级别摘要。
///
/// `tracing_subscriber::filter::Targets` 在解析阶段已对相同 `(target, field_names)`
/// 执行后覆前替换；直接聚合全部生效条目中的最大详细度即可同时覆盖普通模块规则与字段过滤规则，
/// 且绝不保留或输出任何 target 名称。
#[must_use]
pub fn summarize_targets_log_level(targets: &Targets) -> EffectiveLogLevelSummary {
    let mut max_level = targets
        .default_level()
        .map_or(HostLogLevel::Off, level_filter_to_host_log_level);

    for (_target, level) in targets {
        max_level = more_verbose_level(max_level, level_filter_to_host_log_level(level));
    }

    EffectiveLogLevelSummary::from_level(max_level)
}

/// 解析可选的日志过滤表达式，返回生效 `Targets` 与严格脱敏的日志级别摘要。
///
/// 当输入为空或解析失败时，安全回退至默认 `info` 级别。
#[must_use]
pub fn parse_targets_with_summary(raw_filter: Option<&str>) -> (Targets, EffectiveLogLevelSummary) {
    let Some(spec) = raw_filter.map(str::trim).filter(|s| !s.is_empty()) else {
        let targets = Targets::new().with_default(tracing::Level::INFO);
        return (
            targets,
            EffectiveLogLevelSummary::from_level(HostLogLevel::Info),
        );
    };

    if let Ok(targets) = spec.parse::<Targets>() {
        let summary = summarize_targets_log_level(&targets);
        (targets, summary)
    } else {
        let targets = Targets::new().with_default(tracing::Level::INFO);
        (
            targets,
            EffectiveLogLevelSummary::from_level(HostLogLevel::Info),
        )
    }
}

/// 按宿主启动约定（显式覆写优先，其次读取 `RUST_LOG`）解析 `Targets` 与脱敏日志级别摘要。
#[must_use]
pub fn resolve_log_filter_and_summary(
    filter_override: Option<&str>,
) -> (Targets, EffectiveLogLevelSummary) {
    if let Some(spec) = filter_override {
        parse_targets_with_summary(Some(spec))
    } else {
        let env_raw = std::env::var("RUST_LOG").ok();
        parse_targets_with_summary(env_raw.as_deref())
    }
}

/// 读取当前进程已记录的宿主生效日志级别摘要（未初始化日志器时返回默认 `info` / `false`）。
#[must_use]
pub fn recorded_effective_log_level_summary() -> EffectiveLogLevelSummary {
    let raw = RECORDED_EFFECTIVE_LOG_LEVEL.load(Ordering::Acquire);
    decode_host_log_level(raw)
        .map(EffectiveLogLevelSummary::from_level)
        .unwrap_or_default()
}

fn record_effective_log_level(level: HostLogLevel) {
    RECORDED_EFFECTIVE_LOG_LEVEL.store(encode_host_log_level(level), Ordering::Release);
}

/// 纯标准库按大小与保留天数轮转的结构化日志写入器（脱敏 + 可选镜像 `stderr`）。
#[derive(Clone)]
pub struct RotatingLogWriter {
    inner: Arc<Mutex<WriterInner>>,
    log_level_summary: EffectiveLogLevelSummary,
}

impl RotatingLogWriter {
    /// 构建指定配置与 `stderr` 镜像选项的轮转写入器。
    #[must_use]
    pub fn new(config: RotatingLogConfig, mirror_stderr: bool) -> Self {
        Self::with_log_level_summary(config, mirror_stderr, EffectiveLogLevelSummary::default())
    }

    /// 构建携带已解析脱敏日志级别摘要的轮转写入器。
    #[must_use]
    pub fn with_log_level_summary(
        config: RotatingLogConfig,
        mirror_stderr: bool,
        log_level_summary: EffectiveLogLevelSummary,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(WriterInner {
                config,
                mirror_stderr,
                current_file: None,
                current_bytes: 0,
                rotation_seq: 0,
                closed: false,
            })),
            log_level_summary,
        }
    }

    /// 返回初始化时解析得到的严格脱敏日志级别摘要。
    #[must_use]
    pub const fn log_level_summary(&self) -> EffectiveLogLevelSummary {
        self.log_level_summary
    }

    /// 显式执行一次过期历史归档清理。
    pub fn purge_expired(&self) {
        if let Ok(guard) = self.inner.lock() {
            guard.purge_expired_archives();
        }
    }

    /// 关闭并禁用后续文件写入，释放日志目录占用的文件句柄以便安全删除临时目录（Windows 兼容）。
    pub fn close_and_disable(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.closed = true;
            if let Some(mut file) = guard.current_file.take() {
                let _ = file.flush();
            }
        }
    }
}

/// 供单次 `tracing` 写入锁定的写入句柄。
pub struct RotatingLogGuard {
    inner: Arc<Mutex<WriterInner>>,
}

impl Write for RotatingLogGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("日志锁中毒"))?;
        guard.write_sanitized(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("日志锁中毒"))?;
        if let Some(file) = guard.current_file.as_mut() {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RotatingLogWriter {
    type Writer = RotatingLogGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingLogGuard {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// 使用内置 `Targets` 解析日志过滤规则并初始化纯文本无 ANSI 轮转日志器（禁止 `env-filter` 与 `ansi`）。
#[must_use]
pub fn init_host_logging(
    config: RotatingLogConfig,
    mirror_stderr: bool,
    filter_override: Option<&str>,
) -> RotatingLogWriter {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let (targets, summary) = resolve_log_filter_and_summary(filter_override);
    let mut writer = RotatingLogWriter::with_log_level_summary(config, mirror_stderr, summary);

    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer.clone())
        .with_ansi(false)
        .with_target(true);

    let init_res = tracing_subscriber::registry()
        .with(targets)
        .with(fmt_layer)
        .try_init();
    if init_res.is_ok() {
        record_effective_log_level(summary.effective_log_level);
    } else {
        let _ = RECORDED_EFFECTIVE_LOG_LEVEL.compare_exchange(
            LOG_LEVEL_UNSET,
            encode_host_log_level(summary.effective_log_level),
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        writer.log_level_summary = recorded_effective_log_level_summary();
    }
    writer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn redacted_wrapper_and_text_redaction_never_expose_secrets() {
        let secret = Redacted::new("sk-live-supersecret-123456");
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(*secret.expose_secret(), "sk-live-supersecret-123456");

        let raw = "Authorization: Bearer mysecrettoken1234 sk-abc123456789 \
                   token=topsecret999 eyJhbGciOiJIUzI1NiJ9.payload123.sig456 \
                   compact_jws=raw.jws.payload pkcs8=MIGHAgEAMBMGByqGSM49 \
                   auriga-pair:v1:pair_payload_secret_0001 pairingToken=ptok_secret_99 \
                   poll_token=poll_secret_88 X-Auriga-Poll-Token: header_poll_77 \
                   {\"pairingToken\":\"json_ptok_55\",\"pollToken\": \"json_poll_44\",\"compactJws\":\"json_jws_33\",\"pairingCode\":\"json_pcode_22\"} \
                   -----BEGIN RSA PRIVATE KEY-----RSASECRETKEYBODY-----END RSA PRIVATE KEY----- \
                   -----BEGIN PRIVATE KEY-----SECRETKEYBODY-----END PRIVATE KEY-----";
        let redacted = redact_sensitive_text(raw);
        assert!(!redacted.contains("mysecrettoken1234"));
        assert!(!redacted.contains("sk-abc123456789"));
        assert!(!redacted.contains("topsecret999"));
        assert!(!redacted.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!redacted.contains("raw.jws.payload"));
        assert!(!redacted.contains("MIGHAgEAMBMGByqGSM49"));
        assert!(!redacted.contains("pair_payload_secret_0001"));
        assert!(!redacted.contains("ptok_secret_99"));
        assert!(!redacted.contains("poll_secret_88"));
        assert!(!redacted.contains("header_poll_77"));
        assert!(!redacted.contains("json_ptok_55"));
        assert!(!redacted.contains("json_poll_44"));
        assert!(!redacted.contains("json_jws_33"));
        assert!(!redacted.contains("json_pcode_22"));
        assert!(!redacted.contains("RSASECRETKEYBODY"));
        assert!(!redacted.contains("SECRETKEYBODY"));
    }

    #[test]
    fn redacts_hpke_public_and_private_keys_across_formats() {
        let raw = r#"{"hpkePublicKeyB64":"BSECRET_HPKE_PUB_1122","hpke_public_key_b64":"BSECRET_HPKE_PUB_ALT"} \
                    hpkePublicKeyB64=BSECRET_HPKE_PUB_2233 \
                    hpke_public_key_b64=BSECRET_HPKE_PUB_3344 \
                    hpke_public_key_b64: BSECRET_HPKE_PUB_4455 \
                    hpkePrivateKey=BSECRET_HPKE_PRIV_5566 \
                    "hpke_private_key": "BSECRET_HPKE_PRIV_7788""#;
        let redacted = redact_sensitive_text(raw);
        for leaked in [
            "BSECRET_HPKE_PUB_1122",
            "BSECRET_HPKE_PUB_ALT",
            "BSECRET_HPKE_PUB_2233",
            "BSECRET_HPKE_PUB_3344",
            "BSECRET_HPKE_PUB_4455",
            "BSECRET_HPKE_PRIV_5566",
            "BSECRET_HPKE_PRIV_7788",
        ] {
            assert!(
                !redacted.contains(leaked),
                "must redact {leaked}: {redacted}"
            );
        }
    }

    #[test]
    fn rotating_writer_splits_files_and_sanitizes_written_bytes() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("auriga-log-rot-{nanos}"));
        let cfg = RotatingLogConfig {
            dir: dir.clone(),
            file_name: "auriga.log".to_owned(),
            max_file_bytes: 120,
            retention_days: 7,
            max_rotated_files: 5,
        };
        let writer = RotatingLogWriter::new(cfg, false);
        for i in 0..4 {
            let mut w = writer.make_writer();
            let line = format!("line-{i} sk-secret-value-99999999 padding-text-for-rotation\n");
            assert!(w.write_all(line.as_bytes()).is_ok());
        }

        let files: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap_or_else(|_| unreachable!())
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(files.len() >= 2, "超过单文件阈值必须触发轮转");
        for path in &files {
            let content = fs::read_to_string(path).unwrap_or_else(|_| unreachable!());
            assert!(
                !content.contains("sk-secret-value-99999999"),
                "轮转文件不得包含明文密钥: {content}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_and_disable_releases_file_handle_and_ignores_late_writes() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("auriga-log-close-{nanos}"));
        let cfg = RotatingLogConfig::for_dir(&dir);
        let writer = RotatingLogWriter::new(cfg, false);
        {
            let mut w = writer.make_writer();
            assert!(w.write_all(b"initial log entry\n").is_ok());
        }
        assert!(dir.join("auriga.log").exists());

        writer.close_and_disable();
        {
            let mut w = writer.make_writer();
            assert!(w.write_all(b"late write after disable\n").is_ok());
        }
        let body = fs::read_to_string(dir.join("auriga.log")).unwrap_or_else(|_| unreachable!());
        assert!(!body.contains("late write after disable"));
        // 句柄释放后在 Windows 上也可立即删除临时目录，且后续仍写入也不会重建目录或报错。
        fs::remove_dir_all(&dir).expect("close_and_disable 后应可立即删除日志目录");
        {
            let mut w = writer.make_writer();
            assert!(w.write_all(b"after dir removed\n").is_ok());
        }
        assert!(!dir.exists(), "禁用后写入不得重新创建日志目录");
    }

    #[test]
    fn redacts_oauth_url_queries_and_kv_params_without_breaking_paths() {
        let raw = "opening https://user:pass@auth.example.com/oauth/authorize?code=SECRET_CODE_123&state=SECRET_STATE#frag and code=BARE_CODE&access_token=TOK_XYZ {\"client_secret\":\"CS_HIDDEN\"} path=D:/Auriga/repo/src/main.rs";
        let redacted = redact_sensitive_text(raw);
        for leaked in [
            "user:pass@",
            "SECRET_CODE_123",
            "SECRET_STATE",
            "#frag",
            "BARE_CODE",
            "TOK_XYZ",
            "CS_HIDDEN",
        ] {
            assert!(
                !redacted.contains(leaked),
                "must redact {leaked}: {redacted}"
            );
        }
        assert!(redacted.contains(
            "https://[REDACTED_USERINFO]@auth.example.com/oauth/authorize?[REDACTED_QUERY]"
        ));
        assert!(redacted.contains("path=D:/Auriga/repo/src/main.rs"));
    }

    #[test]
    fn parse_targets_with_summary_extracts_strict_level_and_never_leaks_raw_filter() {
        for (raw, expected_level, expected_elevated) in [
            (None, HostLogLevel::Info, false),
            (Some(""), HostLogLevel::Info, false),
            (Some("   "), HostLogLevel::Info, false),
            (Some("info"), HostLogLevel::Info, false),
            (Some("off"), HostLogLevel::Off, false),
            (Some("error"), HostLogLevel::Error, false),
            (Some("warn"), HostLogLevel::Warn, false),
            (Some("debug"), HostLogLevel::Debug, true),
            (Some("trace"), HostLogLevel::Trace, true),
            (Some("info,auriga_host=debug"), HostLogLevel::Debug, true),
            (
                Some("auriga_control_plane=trace"),
                HostLogLevel::Trace,
                true,
            ),
            (
                Some("warn,hyper=off,auriga_host=info"),
                HostLogLevel::Info,
                false,
            ),
            (Some("debug,auriga_host=off"), HostLogLevel::Debug, true),
            (
                Some("auriga_host=trace,auriga_host=info"),
                HostLogLevel::Info,
                false,
            ),
            (
                Some("auriga_host[{req}]=trace,auriga_host=info"),
                HostLogLevel::Trace,
                true,
            ),
        ] {
            let (_targets, summary) = parse_targets_with_summary(raw);
            assert_eq!(
                summary.effective_log_level, expected_level,
                "raw={raw:?} 期望级别 {expected_level:?}"
            );
            assert_eq!(
                summary.log_level_elevated, expected_elevated,
                "raw={raw:?} 期望 elevated={expected_elevated}"
            );
        }

        // 含高敏感哨兵的非法或目标级规则：摘要严格枚举化且调试输出零包含原文。
        for sensitive_raw in [
            "sk-secret-999999=debug",
            "auriga_host=trace,secret_sentinel_xyz=info",
            "invalid===sk-secret-888888",
        ] {
            let (_targets, summary) = parse_targets_with_summary(Some(sensitive_raw));
            let dbg = format!("{summary:?}");
            assert!(
                !dbg.contains("sk-secret-999999"),
                "不得泄漏敏感字符串: {dbg}"
            );
            assert!(
                !dbg.contains("secret_sentinel_xyz"),
                "不得泄漏目标名: {dbg}"
            );
            assert!(!dbg.contains("sk-secret-888888"), "不得泄漏非法串: {dbg}");
        }
    }
}
