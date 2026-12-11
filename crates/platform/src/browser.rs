//! 外部授权 URL 严格白名单校验与三平台无 Shell 默认浏览器拉起原语。
//!
//! 安全边界：
//! - 仅放行 `https://` 与受控回环 `http://localhost` / `http://127.0.0.1` / `http://[::1]`；
//! - 硬拦截 `file:`、`javascript:`、`data:`、`vbscript:`、`cmd:` 等所有非白名单协议；
//! - 硬拦截 userinfo (`@`)、控制字符、空白字符、反斜杠与非 ASCII 域名字母同形欺骗；
//! - [`ValidatedExternalAuthUrl`] 自定义 [`fmt::Debug`] 严禁输出原始 URL、`?query` 或 `#fragment`。

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};

use crate::error::PlatformError;

/// 外部授权 URL 最大允许 UTF-8 字节长度。
pub const MAX_EXTERNAL_AUTH_URL_BYTES: usize = 4096;

/// 展示路径最大保留 UTF-8 字节长度（超出部分截断加省略号）。
const MAX_DISPLAY_PATH_BYTES: usize = 128;

/// 外部授权 URL 校验失败原因（纯枚举，不包含任何原始 URL 或敏感查询参数）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExternalAuthUrlError {
    /// URL 为空或仅包含空白。
    Empty,
    /// URL 长度超出安全上限。
    TooLong,
    /// 包含 ASCII 控制字符或空白字符。
    ControlOrWhitespace,
    /// 包含反斜杠字符（防止跨平台路径或权限解析歧义）。
    ContainsBackslash,
    /// 协议非 `https` / `http` 或缺少 `://` 分隔符。
    UnsupportedScheme,
    /// 缺失主机名或域名/IP 格式非法。
    MissingOrInvalidHost,
    /// 包含 `@` 用户凭据段（防钓鱼欺骗）。
    UserinfoForbidden,
    /// `http://` 协议仅允许明确本机回环地址。
    DisallowedHttpHost,
    /// 端口号语法非法或超出 `1..=65535`。
    InvalidPort,
    /// 主机/端口部分包含非 ASCII 字符（防 IDN 同形异义欺骗）。
    NonAsciiHost,
}

impl ExternalAuthUrlError {
    /// 返回稳定的脱敏错误原因码（可安全写入时间线诊断事件与日志）。
    #[must_use]
    pub const fn reason_code(self) -> &'static str {
        match self {
            Self::Empty => "empty_url",
            Self::TooLong => "url_too_long",
            Self::ControlOrWhitespace => "control_or_whitespace",
            Self::ContainsBackslash => "contains_backslash",
            Self::UnsupportedScheme => "unsupported_scheme",
            Self::MissingOrInvalidHost => "missing_or_invalid_host",
            Self::UserinfoForbidden => "userinfo_forbidden",
            Self::DisallowedHttpHost => "disallowed_http_host",
            Self::InvalidPort => "invalid_port",
            Self::NonAsciiHost => "non_ascii_host",
        }
    }

    /// 返回面向用户展示的脱敏中文说明（不含原始 URL）。
    #[must_use]
    pub const fn safe_summary(self) -> &'static str {
        match self {
            Self::Empty => "外部授权请求缺少目标链接，已安全取消。",
            Self::TooLong => "外部授权链接长度超出安全上限，已安全拦截。",
            Self::ControlOrWhitespace => "外部授权链接包含非法控制字符或空白字符，已安全拦截。",
            Self::ContainsBackslash => "外部授权链接包含反斜杠字符，已安全拦截。",
            Self::UnsupportedScheme => {
                "外部授权链接使用了不受支持的危险协议（仅允许 https:// 或本机 http://localhost），已安全拦截。"
            }
            Self::MissingOrInvalidHost => "外部授权链接缺少合法域名或 IP 主机，已安全拦截。",
            Self::UserinfoForbidden => {
                "外部授权链接包含敏感身份前缀（@），存在钓鱼风险，已安全拦截。"
            }
            Self::DisallowedHttpHost => {
                "非加密 http:// 外部授权链接仅限本机回环地址（localhost / 127.0.0.1 / [::1]），已安全拦截。"
            }
            Self::InvalidPort => "外部授权链接包含非法端口号，已安全拦截。",
            Self::NonAsciiHost => {
                "外部授权链接主机名包含非 ASCII 字符，存在同形欺骗风险，已安全拦截。"
            }
        }
    }
}

impl fmt::Display for ExternalAuthUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason_code())
    }
}

impl std::error::Error for ExternalAuthUrlError {}

/// 通过严格安全白名单校验的外部授权 URL 封装。
///
/// 原始 `raw_url` 仅可通过 [`Self::as_str`] 在本机拉起系统浏览器时读取；
/// `fmt::Debug` 严格隐藏原始链接与任何查询参数/片段。
#[derive(Clone, Eq, PartialEq)]
pub struct ValidatedExternalAuthUrl {
    raw_url: String,
    scheme: String,
    display_origin: String,
    display_host: String,
    display_path: String,
    has_query_params: bool,
}

impl ValidatedExternalAuthUrl {
    /// 返回经校验的原始完整 URL（仅限本机拉起系统浏览器使用，严禁写入日志、数据库或推送至远程端）。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw_url
    }

    /// 返回小写协议名（`"https"` 或 `"http"`）。
    #[must_use]
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// 返回脱敏源站字符串（如 `"https://auth.example.com"` 或 `"http://localhost:8080"`）。
    #[must_use]
    pub fn display_origin(&self) -> &str {
        &self.display_origin
    }

    /// 返回高区分度目标主机（含非默认端口，不含路径与查询串）。
    #[must_use]
    pub fn display_host(&self) -> &str {
        &self.display_host
    }

    /// 返回截断脱敏路径（不含 `?query` 与 `#fragment`）。
    #[must_use]
    pub fn display_path(&self) -> &str {
        &self.display_path
    }

    /// 原始链接是否携带非空查询参数（用于提示用户链接含敏感授权参数）。
    #[must_use]
    pub const fn has_query_params(&self) -> bool {
        self.has_query_params
    }
}

impl fmt::Debug for ValidatedExternalAuthUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValidatedExternalAuthUrl")
            .field("display_origin", &self.display_origin)
            .field("display_path", &self.display_path)
            .field("has_query_params", &self.has_query_params)
            .finish_non_exhaustive()
    }
}

/// 严格校验外部授权 URL 是否符合安全白名单并提取脱敏展示元数据。
///
/// # Errors
///
/// 当 URL 为空、超长、包含控制字符/空白/反斜杠/`@` 用户凭据、使用非 `https`/`http` 协议、
/// 非回环 `http` 主机、非法域名/IP、非 ASCII 主机或非法端口时返回 [`ExternalAuthUrlError`]。
pub fn validate_external_auth_url(
    raw: &str,
) -> Result<ValidatedExternalAuthUrl, ExternalAuthUrlError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ExternalAuthUrlError::Empty);
    }
    if trimmed.len() > MAX_EXTERNAL_AUTH_URL_BYTES {
        return Err(ExternalAuthUrlError::TooLong);
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ExternalAuthUrlError::ControlOrWhitespace);
    }
    if trimmed.contains('\\') {
        return Err(ExternalAuthUrlError::ContainsBackslash);
    }

    let Some((raw_scheme, after_scheme)) = trimmed.split_once("://") else {
        return Err(ExternalAuthUrlError::UnsupportedScheme);
    };
    if raw_scheme.is_empty()
        || !raw_scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err(ExternalAuthUrlError::UnsupportedScheme);
    }
    let scheme = raw_scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(ExternalAuthUrlError::UnsupportedScheme);
    }
    if trimmed.chars().any(|c| matches!(c, '"' | '<' | '>')) {
        return Err(ExternalAuthUrlError::ControlOrWhitespace);
    }

    let auth_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    let rest = &after_scheme[auth_end..];

    if authority.is_empty() {
        return Err(ExternalAuthUrlError::MissingOrInvalidHost);
    }
    if authority.contains('@') {
        return Err(ExternalAuthUrlError::UserinfoForbidden);
    }
    if !authority.is_ascii() {
        return Err(ExternalAuthUrlError::NonAsciiHost);
    }

    let (host_norm, port_opt, is_loopback) = parse_and_validate_authority(authority)?;
    if scheme == "http" && !is_loopback {
        return Err(ExternalAuthUrlError::DisallowedHttpHost);
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    let display_host = match port_opt {
        Some(port) if port != default_port => format!("{host_norm}:{port}"),
        _ => host_norm,
    };
    let display_origin = format!("{scheme}://{display_host}");

    let (display_path, has_query_params) = extract_display_path_and_query_flag(rest);

    Ok(ValidatedExternalAuthUrl {
        raw_url: trimmed.to_owned(),
        scheme,
        display_origin,
        display_host,
        display_path,
        has_query_params,
    })
}

fn parse_and_validate_authority(
    authority: &str,
) -> Result<(String, Option<u16>, bool), ExternalAuthUrlError> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ip_text, after_close)) = after_open.split_once(']') else {
            return Err(ExternalAuthUrlError::MissingOrInvalidHost);
        };
        let ip: Ipv6Addr = ip_text
            .parse()
            .map_err(|_| ExternalAuthUrlError::MissingOrInvalidHost)?;
        let port = parse_optional_port(after_close)?;
        let is_loopback = ip.is_loopback();
        let host_norm = format!("[{ip}]");
        return Ok((host_norm, port, is_loopback));
    }

    let (raw_host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return Err(ExternalAuthUrlError::MissingOrInvalidHost);
        }
        let parsed_port = parse_port_digits(p)?;
        (h, Some(parsed_port))
    } else {
        (authority, None)
    };

    if raw_host.is_empty() {
        return Err(ExternalAuthUrlError::MissingOrInvalidHost);
    }

    let host_lower = raw_host.to_ascii_lowercase();
    if let Ok(ipv4) = host_lower.parse::<Ipv4Addr>() {
        let is_loopback = ipv4 == Ipv4Addr::LOCALHOST;
        return Ok((ipv4.to_string(), port, is_loopback));
    }

    if !is_valid_ascii_dns_hostname(&host_lower) {
        return Err(ExternalAuthUrlError::MissingOrInvalidHost);
    }
    let is_loopback = host_lower == "localhost";
    Ok((host_lower, port, is_loopback))
}

fn parse_optional_port(suffix: &str) -> Result<Option<u16>, ExternalAuthUrlError> {
    if suffix.is_empty() {
        return Ok(None);
    }
    let Some(digits) = suffix.strip_prefix(':') else {
        return Err(ExternalAuthUrlError::MissingOrInvalidHost);
    };
    parse_port_digits(digits).map(Some)
}

fn parse_port_digits(digits: &str) -> Result<u16, ExternalAuthUrlError> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ExternalAuthUrlError::InvalidPort);
    }
    let port: u16 = digits
        .parse()
        .map_err(|_| ExternalAuthUrlError::InvalidPort)?;
    if port == 0 {
        return Err(ExternalAuthUrlError::InvalidPort);
    }
    Ok(port)
}

fn is_valid_ascii_dns_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    true
}

fn extract_display_path_and_query_flag(rest: &str) -> (String, bool) {
    let before_fragment = rest.split('#').next().unwrap_or("");
    let (raw_path, has_query_params) = match before_fragment.split_once('?') {
        Some((path, query)) => (path, !query.is_empty()),
        None => (before_fragment, false),
    };
    let clean_path = if raw_path.is_empty() { "/" } else { raw_path };
    let display_path = truncate_utf8_with_ellipsis(clean_path, MAX_DISPLAY_PATH_BYTES);
    (display_path, has_query_params)
}

fn truncate_utf8_with_ellipsis(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &input[..end])
}

/// 在本机无 Shell 拉起操作系统默认浏览器打开已校验的外部授权 URL。
///
/// # Errors
///
/// 当目标链接未通过协议前缀复核或底层操作系统拒绝拉起默认浏览器时返回 [`PlatformError`]。
pub fn open_external_url(url: &ValidatedExternalAuthUrl) -> Result<(), PlatformError> {
    let raw = url.as_str();
    let lower = raw.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(PlatformError::InvalidPath {
            context: "拒绝非 HTTP(S) 外部授权链接",
        });
    }

    #[cfg(target_os = "windows")]
    {
        open_external_url_windows(raw)
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg(raw)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| PlatformError::io("调用 macOS open 拉起默认浏览器", err))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(raw)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| PlatformError::io("调用 xdg-open 拉起默认浏览器", err))
    }
}

#[cfg(target_os = "windows")]
fn open_external_url_windows(raw: &str) -> Result<(), PlatformError> {
    use std::ptr;

    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = raw.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `verb` 与 `target` 均是以 `\0` 结尾的只读 UTF-16 切片，句柄与工作目录传入空指针，`SW_SHOWNORMAL` 为 `1`。
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    if result.addr() > 32 {
        Ok(())
    } else {
        Err(PlatformError::ProcessSpawnFailed {
            reason: format!("Windows ShellExecuteW 返回失败码 {}", result.addr()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_https_and_loopback_http_urls_and_redacts_debug() {
        let https = validate_external_auth_url(
            "HTTPS://Auth.Example.COM:443/oauth/authorize?code=SECRET_OAUTH_999&state=XYZ#frag",
        )
        .expect("valid https url");
        assert_eq!(https.scheme(), "https");
        assert_eq!(https.display_host(), "auth.example.com");
        assert_eq!(https.display_origin(), "https://auth.example.com");
        assert_eq!(https.display_path(), "/oauth/authorize");
        assert!(https.has_query_params());
        let dbg = format!("{https:?}");
        assert!(dbg.contains("https://auth.example.com"));
        assert!(!dbg.contains("SECRET_OAUTH_999"));
        assert!(!dbg.contains("state="));
        assert!(!dbg.contains("frag"));

        let custom_port = validate_external_auth_url("https://sso.corp.test:8443")
            .expect("valid https custom port");
        assert_eq!(custom_port.display_host(), "sso.corp.test:8443");
        assert_eq!(custom_port.display_origin(), "https://sso.corp.test:8443");
        assert_eq!(custom_port.display_path(), "/");
        assert!(!custom_port.has_query_params());

        let localhost = validate_external_auth_url("http://localhost:8080/callback?token=abc")
            .expect("http localhost");
        assert_eq!(localhost.scheme(), "http");
        assert_eq!(localhost.display_origin(), "http://localhost:8080");

        let v4_loopback = validate_external_auth_url("http://127.0.0.1/cb").expect("127.0.0.1");
        assert_eq!(v4_loopback.display_origin(), "http://127.0.0.1");

        let v6_loopback =
            validate_external_auth_url("http://[::1]:3000/auth").expect("ipv6 loopback");
        assert_eq!(v6_loopback.display_origin(), "http://[::1]:3000");

        let punycode = validate_external_auth_url("https://xn--bcher-kva.example/login")
            .expect("punycode ascii host");
        assert_eq!(punycode.display_host(), "xn--bcher-kva.example");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn rejects_dangerous_schemes_non_loopback_http_userinfo_and_injections() {
        let cases = [
            ("", ExternalAuthUrlError::Empty),
            ("   ", ExternalAuthUrlError::Empty),
            (
                "https://auth.example.com/\nnewline",
                ExternalAuthUrlError::ControlOrWhitespace,
            ),
            (
                " https://auth.example.com/leading-space",
                ExternalAuthUrlError::ControlOrWhitespace,
            ),
            (
                "https://auth.example.com\\path",
                ExternalAuthUrlError::ContainsBackslash,
            ),
            (
                "https://auth.example.com/\"quote",
                ExternalAuthUrlError::ControlOrWhitespace,
            ),
            (
                "https://auth.example.com/<tag>",
                ExternalAuthUrlError::ControlOrWhitespace,
            ),
            (
                "\u{3000}https://auth.example.com/unicode-space",
                ExternalAuthUrlError::ControlOrWhitespace,
            ),
            (
                "file:///etc/passwd",
                ExternalAuthUrlError::UnsupportedScheme,
            ),
            (
                "javascript:alert(1)",
                ExternalAuthUrlError::UnsupportedScheme,
            ),
            (
                "data:text/html,<h1>x</h1>",
                ExternalAuthUrlError::UnsupportedScheme,
            ),
            (
                "vbscript:msgbox(1)",
                ExternalAuthUrlError::UnsupportedScheme,
            ),
            ("cmd:calc", ExternalAuthUrlError::UnsupportedScheme),
            ("ms-msdt:/id", ExternalAuthUrlError::UnsupportedScheme),
            (
                "ftp://example.com/a",
                ExternalAuthUrlError::UnsupportedScheme,
            ),
            (
                "https://trusted.com@evil.com/oauth",
                ExternalAuthUrlError::UserinfoForbidden,
            ),
            (
                "http://example.com/oauth",
                ExternalAuthUrlError::DisallowedHttpHost,
            ),
            (
                "http://localhost.evil.com/oauth",
                ExternalAuthUrlError::DisallowedHttpHost,
            ),
            (
                "http://127.0.0.1.evil.com/oauth",
                ExternalAuthUrlError::DisallowedHttpHost,
            ),
            (
                "http://0.0.0.0:8080/oauth",
                ExternalAuthUrlError::DisallowedHttpHost,
            ),
            (
                "https://exаmple.com/cyrillic-a",
                ExternalAuthUrlError::NonAsciiHost,
            ),
            (
                "https://auth.example.com:0/oauth",
                ExternalAuthUrlError::InvalidPort,
            ),
            (
                "https://auth.example.com:70000/oauth",
                ExternalAuthUrlError::InvalidPort,
            ),
            (
                "https://auth..example.com/oauth",
                ExternalAuthUrlError::MissingOrInvalidHost,
            ),
            (
                "https://-bad.example.com/oauth",
                ExternalAuthUrlError::MissingOrInvalidHost,
            ),
        ];

        for (raw, expected) in cases {
            assert_eq!(
                validate_external_auth_url(raw).err(),
                Some(expected),
                "unexpected result for {raw:?}"
            );
        }

        let too_long = format!(
            "https://example.com/{}",
            "a".repeat(MAX_EXTERNAL_AUTH_URL_BYTES)
        );
        assert_eq!(
            validate_external_auth_url(&too_long).err(),
            Some(ExternalAuthUrlError::TooLong)
        );
    }
}
