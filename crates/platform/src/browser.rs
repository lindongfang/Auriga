//! Web 地址语法检查与三平台无 Shell 浏览器调用。
use std::net::{Ipv4Addr, Ipv6Addr};
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};

use crate::error::PlatformError;

/// Web URL 最大允许 UTF-8 字节长度。
pub const MAX_WEB_URL_BYTES: usize = 4096;

/// Web URL 校验失败原因（纯枚举，不包含任何原始 URL 或敏感查询参数）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebUrlError {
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
    /// 端口号语法非法或超出 `1..=65535`。
    InvalidPort,
    /// 主机/端口部分包含非 ASCII 字符（防 IDN 同形异义欺骗）。
    NonAsciiHost,
}

/// 解析结果仅用于读取地址组成，不能作为打开凭据。后缀可能含敏感参数。
pub struct WebUrl<'a> {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub is_loopback: bool,
    pub suffix: &'a str,
}

/// 解析浏览器可识别的 HTTP(S) 地址。
///
/// # Errors
/// 拒绝非法主机、端口、协议与易混淆或危险字符。
pub fn parse_web_url(raw: &str) -> Result<WebUrl<'_>, WebUrlError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WebUrlError::Empty);
    }
    if trimmed.len() > MAX_WEB_URL_BYTES {
        return Err(WebUrlError::TooLong);
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(WebUrlError::ControlOrWhitespace);
    }
    if trimmed.contains('\\') {
        return Err(WebUrlError::ContainsBackslash);
    }

    let Some((raw_scheme, after_scheme)) = trimmed.split_once("://") else {
        return Err(WebUrlError::UnsupportedScheme);
    };
    if raw_scheme.is_empty()
        || !raw_scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err(WebUrlError::UnsupportedScheme);
    }
    let scheme = raw_scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(WebUrlError::UnsupportedScheme);
    }
    if trimmed.chars().any(|c| matches!(c, '"' | '<' | '>')) {
        return Err(WebUrlError::ControlOrWhitespace);
    }

    let auth_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    let rest = &after_scheme[auth_end..];

    if authority.is_empty() {
        return Err(WebUrlError::MissingOrInvalidHost);
    }
    if authority.contains('@') {
        return Err(WebUrlError::UserinfoForbidden);
    }
    if !authority.is_ascii() {
        return Err(WebUrlError::NonAsciiHost);
    }

    let (host_norm, port_opt, is_loopback) = parse_and_validate_authority(authority)?;

    Ok(WebUrl {
        scheme,
        host: host_norm,
        port: port_opt,
        is_loopback,
        suffix: rest,
    })
}
fn parse_and_validate_authority(
    authority: &str,
) -> Result<(String, Option<u16>, bool), WebUrlError> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ip_text, after_close)) = after_open.split_once(']') else {
            return Err(WebUrlError::MissingOrInvalidHost);
        };
        let ip: Ipv6Addr = ip_text
            .parse()
            .map_err(|_| WebUrlError::MissingOrInvalidHost)?;
        let port = parse_optional_port(after_close)?;
        let is_loopback = ip.is_loopback();
        let host_norm = format!("[{ip}]");
        return Ok((host_norm, port, is_loopback));
    }

    let (raw_host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return Err(WebUrlError::MissingOrInvalidHost);
        }
        let parsed_port = parse_port_digits(p)?;
        (h, Some(parsed_port))
    } else {
        (authority, None)
    };

    if raw_host.is_empty() {
        return Err(WebUrlError::MissingOrInvalidHost);
    }

    let host_lower = raw_host.to_ascii_lowercase();
    if let Ok(ipv4) = host_lower.parse::<Ipv4Addr>() {
        let is_loopback = ipv4 == Ipv4Addr::LOCALHOST;
        return Ok((ipv4.to_string(), port, is_loopback));
    }

    if !is_valid_ascii_dns_hostname(&host_lower) {
        return Err(WebUrlError::MissingOrInvalidHost);
    }
    let is_loopback = host_lower == "localhost";
    Ok((host_lower, port, is_loopback))
}

fn parse_optional_port(suffix: &str) -> Result<Option<u16>, WebUrlError> {
    if suffix.is_empty() {
        return Ok(None);
    }
    let Some(digits) = suffix.strip_prefix(':') else {
        return Err(WebUrlError::MissingOrInvalidHost);
    };
    parse_port_digits(digits).map(Some)
}

fn parse_port_digits(digits: &str) -> Result<u16, WebUrlError> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(WebUrlError::InvalidPort);
    }
    let port: u16 = digits.parse().map_err(|_| WebUrlError::InvalidPort)?;
    if port == 0 {
        return Err(WebUrlError::InvalidPort);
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

fn check_browser_target(raw: &str) -> Result<(), PlatformError> {
    if !parse_web_url(raw).is_ok_and(|url| url.scheme == "https" || url.is_loopback) {
        return Err(PlatformError::InvalidPath {
            context: "拒绝不安全的浏览器地址",
        });
    }
    Ok(())
}

/// 无 Shell 调用系统默认浏览器。
///
/// # Errors
/// 地址未通过安全检查或系统调用失败时返回错误。
pub fn open_external_url(raw: &str) -> Result<(), PlatformError> {
    check_browser_target(raw)?;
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
    fn browser_checks_target_without_launching() {
        for url in [
            "https://example.org",
            "http://localhost:8080",
            "http://[::1]/",
            "http://127.0.0.1/",
        ] {
            assert!(check_browser_target(url).is_ok());
        }
        for url in [
            "http://example.org",
            "file:///x",
            "https://a@b",
            "https://a:65536",
            "https://a/\n",
            "https://a\\b",
            "https://a b",
        ] {
            assert!(check_browser_target(url).is_err());
        }
    }
}
