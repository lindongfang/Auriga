//! 外部授权 URL 严格白名单校验与脱敏展示。
//!
//! 安全边界：
//! - 仅放行 `https://` 与受控回环 `http://localhost` / `http://127.0.0.1` / `http://[::1]`；
//! - 硬拦截 `file:`、`javascript:`、`data:`、`vbscript:`、`cmd:` 等所有非白名单协议；
//! - 硬拦截 userinfo (`@`)、控制字符、空白字符、反斜杠与非 ASCII 域名字母同形欺骗；
//! - [`ValidatedExternalAuthUrl`] 的调试输出只说明是否含查询参数，展示字段仅由专用访问器提供。

use auriga_platform::browser::{WebUrlError, parse_web_url};
use std::fmt;
/// 外部授权 URL 最大允许 UTF-8 字节长度。
pub const MAX_EXTERNAL_AUTH_URL_BYTES: usize = auriga_platform::browser::MAX_WEB_URL_BYTES;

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
/// `fmt::Debug` 隐藏整个链接，包括源站、路径、查询值与片段。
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
    let parsed = parse_web_url(raw).map_err(|error| match error {
        WebUrlError::Empty => ExternalAuthUrlError::Empty,
        WebUrlError::TooLong => ExternalAuthUrlError::TooLong,
        WebUrlError::ControlOrWhitespace => ExternalAuthUrlError::ControlOrWhitespace,
        WebUrlError::ContainsBackslash => ExternalAuthUrlError::ContainsBackslash,
        WebUrlError::UnsupportedScheme => ExternalAuthUrlError::UnsupportedScheme,
        WebUrlError::MissingOrInvalidHost => ExternalAuthUrlError::MissingOrInvalidHost,
        WebUrlError::UserinfoForbidden => ExternalAuthUrlError::UserinfoForbidden,
        WebUrlError::InvalidPort => ExternalAuthUrlError::InvalidPort,
        WebUrlError::NonAsciiHost => ExternalAuthUrlError::NonAsciiHost,
    })?;
    let scheme = parsed.scheme;
    let host_norm = parsed.host;
    let port_opt = parsed.port;
    let is_loopback = parsed.is_loopback;
    let rest = parsed.suffix;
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
        raw_url: raw.to_owned(),
        scheme,
        display_origin,
        display_host,
        display_path,
        has_query_params,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_url_reason_codes_are_stable() {
        for (reason, code) in [
            (ExternalAuthUrlError::Empty, "empty_url"),
            (ExternalAuthUrlError::TooLong, "url_too_long"),
            (
                ExternalAuthUrlError::ControlOrWhitespace,
                "control_or_whitespace",
            ),
            (
                ExternalAuthUrlError::ContainsBackslash,
                "contains_backslash",
            ),
            (
                ExternalAuthUrlError::UnsupportedScheme,
                "unsupported_scheme",
            ),
            (
                ExternalAuthUrlError::MissingOrInvalidHost,
                "missing_or_invalid_host",
            ),
            (
                ExternalAuthUrlError::UserinfoForbidden,
                "userinfo_forbidden",
            ),
            (
                ExternalAuthUrlError::DisallowedHttpHost,
                "disallowed_http_host",
            ),
            (ExternalAuthUrlError::InvalidPort, "invalid_port"),
            (ExternalAuthUrlError::NonAsciiHost, "non_ascii_host"),
        ] {
            assert!(reason.reason_code() == code, "授权地址拒绝原因码异常");
            assert!(reason.to_string() == code, "授权地址拒绝原因展示异常");
        }
    }

    #[test]
    fn accepts_valid_https_and_loopback_http_urls_and_redacts_debug() {
        let https = validate_external_auth_url(
            "HTTPS://Auth.Example.COM:443/oauth/authorize?code=SECRET_OAUTH_999&state=XYZ#frag",
        )
        .expect("valid https url");
        assert!(https.scheme() == "https", "授权地址协议异常");
        assert!(
            https.display_host() == "auth.example.com"
                && https.display_origin() == "https://auth.example.com"
                && https.display_path() == "/oauth/authorize",
            "授权地址展示字段异常"
        );
        assert!(https.has_query_params());
        let dbg = format!("{https:?}");
        assert!(dbg.contains("ValidatedExternalAuthUrl"));
        assert!(!dbg.contains(https.display_host()), "调试输出含授权主机");
        assert!(!dbg.contains(https.display_path()), "调试输出含授权路径");
        for marker in ["SECRET_OAUTH_999", "state=", "frag"] {
            assert!(!dbg.contains(marker), "调试输出含授权参数或片段");
        }

        let custom_port = validate_external_auth_url("https://sso.corp.test:8443")
            .expect("valid https custom port");
        assert!(
            custom_port.display_host() == "sso.corp.test:8443"
                && custom_port.display_origin() == "https://sso.corp.test:8443"
                && custom_port.display_path() == "/",
            "自定义端口授权地址展示异常"
        );
        assert!(!custom_port.has_query_params());

        let localhost = validate_external_auth_url("http://localhost:8080/callback?token=abc")
            .expect("http localhost");
        assert!(localhost.scheme() == "http", "回环授权协议异常");
        assert!(
            localhost.display_origin() == "http://localhost:8080",
            "本机授权来源展示异常"
        );

        let v4_loopback = validate_external_auth_url("http://127.0.0.1/cb").expect("IPv4 loopback");
        assert!(
            v4_loopback.display_origin() == "http://127.0.0.1",
            "IPv4 回环授权来源展示异常"
        );

        let v6_loopback =
            validate_external_auth_url("http://[::1]:3000/auth").expect("ipv6 loopback");
        assert!(
            v6_loopback.display_origin() == "http://[::1]:3000",
            "IPv6 回环授权来源展示异常"
        );

        let punycode = validate_external_auth_url("https://xn--bcher-kva.example/login")
            .expect("punycode ascii host");
        assert!(
            punycode.display_host() == "xn--bcher-kva.example",
            "国际化域名展示异常"
        );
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

        for (index, (raw, expected)) in cases.into_iter().enumerate() {
            assert!(
                validate_external_auth_url(raw).err() == Some(expected),
                "授权地址校验类别错误，样本序号 {index}"
            );
        }

        let too_long = format!(
            "https://example.com/{}",
            "a".repeat(MAX_EXTERNAL_AUTH_URL_BYTES)
        );
        assert!(
            validate_external_auth_url(&too_long).err() == Some(ExternalAuthUrlError::TooLong),
            "超长授权地址校验类别错误"
        );
    }
}
