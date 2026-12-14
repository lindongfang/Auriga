//! 配对码和节点地址。只解析，不发起连接。
use crate::device_auth::format_fingerprint_grouped;
use crate::redacted::Redacted;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use std::net::IpAddr;

const PAIRING_CODE_PREFIX: &str = "auriga-pair:v1:";
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPairingCodePayload {
    v: u32,
    url: String,
    node_id: String,
    spki_sha256: String,
    pairing_token: String,
    expires_at_ms: i64,
}

/// 解析且校验通过的 `auriga-pair:v1:` 配对码内部载体（含脱敏 `pairing_token`）。
#[derive(Clone, Debug)]
pub struct ParsedPairingCode {
    /// 目标宿主权威 `nodeId`。
    pub node_id: String,
    /// 规范化后的基础 `https://` / `wss://` 访问地址。
    pub url: String,
    /// 规范化 `HOST:PORT` authority（保留 IPv6 方括号形式如 `[::1]:9443`）。
    pub authority: String,
    /// TLS SNI / 校验用 `ServerName` 主机字符串（IPv6 已剥离方括号）。
    pub server_host: String,
    /// 64 位小写十六进制 SPKI SHA-256 指纹。
    pub spki_sha256: String,
    /// 4 字符分组展示 SPKI 指纹。
    pub spki_grouped_fingerprint: String,
    /// 短期高熵配对令牌（`Debug`/`Display` 恒打印 `[REDACTED]`）。
    pub pairing_token: Redacted<String>,
    /// 到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 解析并严格校验 `auriga-pair:v1:` 配对码（支持 `https://` 主协议与 `wss://` 兼容，拒绝明文与非法格式）。
///
/// # Errors
///
/// 前缀、Base64、JSON 结构、协议方案（非 `https://`/`wss://`）、SPKI 格式或必要字段非法时返回脱敏错误。
pub fn parse_pairing_code(raw: &str) -> Result<ParsedPairingCode, String> {
    let trimmed = raw.trim();
    let Some(b64) = trimmed.strip_prefix(PAIRING_CODE_PREFIX) else {
        return Err("配对码前缀非法：必须以 `auriga-pair:v1:` 开头".to_owned());
    };
    if b64.is_empty() || b64.chars().any(char::is_whitespace) {
        return Err("配对码载荷为空或包含非法空白".to_owned());
    }
    let b64_clean = b64.trim_end_matches('=');
    let json_bytes = URL_SAFE_NO_PAD
        .decode(b64_clean)
        .map_err(|_| "配对码 Base64URL 解码失败".to_owned())?;
    let payload: RawPairingCodePayload =
        serde_json::from_slice(&json_bytes).map_err(|_| "配对码 JSON 结构非法".to_owned())?;

    if payload.v != 1 {
        return Err(format!("不支持的配对码版本：{}", payload.v));
    }
    let node_id = payload.node_id.trim().to_owned();
    if node_id.is_empty()
        || node_id.contains('/')
        || node_id.contains("..")
        || node_id.chars().any(char::is_whitespace)
    {
        return Err("配对码中的 nodeId 非法".to_owned());
    }
    let pairing_token = payload.pairing_token.trim().to_owned();
    if pairing_token.is_empty() {
        return Err("配对码缺少有效 pairingToken".to_owned());
    }
    let spki_sha256 = payload.spki_sha256.trim().to_ascii_lowercase();
    if spki_sha256.len() != 64 || !spki_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("配对码 SPKI 指纹必须为 64 位十六进制 SHA-256".to_owned());
    }

    let (canonical_url, authority, server_host) = parse_and_normalize_remote_url(&payload.url)?;
    let spki_grouped_fingerprint = format_fingerprint_grouped(&spki_sha256);

    Ok(ParsedPairingCode {
        node_id,
        url: canonical_url,
        authority,
        server_host,
        spki_sha256,
        spki_grouped_fingerprint,
        pairing_token: Redacted::new(pairing_token),
        expires_at_ms: payload.expires_at_ms,
    })
}

/// 校验并规范化远程节点访问 URL（仅接受 `https://` 与 `wss://`，拒绝明文、userinfo、query/fragment 与多余路径）。
///
/// 返回 `(canonical_https_url, authority_with_port, tls_server_host_without_brackets)`。
///
/// # Errors
///
/// URL 不符合上述安全要求时返回可读原因说明。
pub fn parse_and_normalize_remote_url(raw: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    let rest = if let Some(after) = trimmed.strip_prefix("https://") {
        after
    } else if let Some(after) = trimmed.strip_prefix("wss://") {
        after
    } else if trimmed.starts_with("http://") || trimmed.starts_with("ws://") {
        return Err("安全策略拒绝明文协议（仅允许 https:// 或 wss://）".to_owned());
    } else {
        return Err("远程地址必须以 https:// 或 wss:// 开头".to_owned());
    };

    if rest.contains('?') || rest.contains('#') {
        return Err("远程地址禁止包含 query 或 fragment".to_owned());
    }
    let authority_raw = match rest.find('/') {
        Some(idx) => {
            let trailing = &rest[idx..];
            if trailing != "/" {
                return Err("远程基础地址禁止包含额外子路径".to_owned());
            }
            &rest[..idx]
        }
        None => rest,
    };
    if authority_raw.is_empty()
        || authority_raw.contains('@')
        || authority_raw.chars().any(char::is_whitespace)
    {
        return Err("远程地址主机部分为空或包含禁止的认证信息/空白".to_owned());
    }

    let (host_bracketed, server_host, port) = split_authority(authority_raw)?;
    let canonical_authority = format!("{host_bracketed}:{port}");
    let canonical_url = format!("https://{canonical_authority}");
    Ok((canonical_url, canonical_authority, server_host))
}

fn split_authority(authority: &str) -> Result<(String, String, u16), String> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err("IPv6 地址缺少闭合方括号".to_owned());
        };
        let ipv6_inner = &after_open[..close_idx];
        let _: IpAddr = ipv6_inner
            .parse::<std::net::Ipv6Addr>()
            .map(IpAddr::V6)
            .map_err(|_| "非法的 IPv6 地址字面量".to_owned())?;
        let remainder = &after_open[close_idx + 1..];
        let port = if remainder.is_empty() {
            443
        } else if let Some(raw_port) = remainder.strip_prefix(':') {
            parse_valid_port(raw_port)?
        } else {
            return Err("IPv6 主机端口格式非法".to_owned());
        };
        return Ok((format!("[{ipv6_inner}]"), ipv6_inner.to_owned(), port));
    }

    if let Some((host_raw, port_raw)) = authority.rsplit_once(':') {
        if host_raw.contains(':') {
            return Err("未加方括号的 IPv6 地址格式非法".to_owned());
        }
        if host_raw.is_empty() {
            return Err("远程主机名不能为空".to_owned());
        }
        let port = parse_valid_port(port_raw)?;
        return Ok((host_raw.to_owned(), host_raw.to_owned(), port));
    }

    Ok((authority.to_owned(), authority.to_owned(), 443))
}

fn parse_valid_port(raw: &str) -> Result<u16, String> {
    let port = raw.parse::<u16>().map_err(|_| "非法的端口号".to_owned())?;
    if port == 0 {
        return Err("端口号不能为 0".to_owned());
    }
    Ok(port)
}
