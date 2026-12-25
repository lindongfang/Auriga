use std::fmt;

/// 敏感字符串或凭据载体脱敏包装类型：`Debug` 与 `Display` 一律只输出 `[REDACTED]`。
///
/// ```compile_fail,E0616
/// let _ = auriga_platform::redaction::Redacted::new(1).0;
/// ```
/// ```compile_fail,E0423
/// let _ = auriga_platform::redaction::Redacted(1);
/// ```
/// ```compile_fail,E0532
/// use auriga_platform::redaction::Redacted;
/// let Redacted(_) = Redacted::new(1);
/// ```
/// ```compile_fail,E0614
/// let _ = *auriga_platform::redaction::Redacted::new(1);
/// ```
/// ```compile_fail,E0277
/// let _: String = auriga_platform::redaction::Redacted::new(String::new()).into();
/// ```
#[derive(Clone, Eq, PartialEq)]
pub struct Redacted<T>(T);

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
    const PEM_PRIVATE_KEY_LABELS: &[&str] = &[
        "PRIVATE KEY",
        "EC PRIVATE KEY",
        "RSA PRIVATE KEY",
        "ENCRYPTED PRIVATE KEY",
    ];
    if !input.contains("PRIVATE KEY") {
        return input.to_owned();
    }
    let mut result = input.to_owned();
    for label in PEM_PRIVATE_KEY_LABELS {
        let begin_marker = format!("-----BEGIN {label}-----");
        let end_marker = format!("-----END {label}-----");
        while let Some(start) = result.find(&begin_marker) {
            if let Some(rel_end) = result[start..].find(&end_marker) {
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

#[cfg(test)]
mod tests {
    use super::redact_sensitive_text;

    fn synthetic_pem_block(label: &str, body: &str) -> String {
        format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----")
    }

    #[test]
    fn redacts_all_supported_pem_private_key_labels_and_preserves_non_private_pem() {
        let body = "AAAABBBBCCCCDDDD".repeat(5);
        for label in [
            "PRIVATE KEY",
            "EC PRIVATE KEY",
            "RSA PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
        ] {
            let block = synthetic_pem_block(label, &body);
            let raw = format!("before {block} after");
            let redacted = redact_sensitive_text(&raw);
            assert_eq!(redacted, "before [REDACTED_PRIVATE_KEY] after");
            assert!(!redacted.contains(&body));
            assert!(!redacted.contains(label));
        }

        // 多块相邻及截断缺少结束标记的私钥块均必须完整脱敏。
        let first = synthetic_pem_block("RSA PRIVATE KEY", "AAAABBBB1111");
        let second = synthetic_pem_block("EC PRIVATE KEY", "CCCCDDDD2222");
        let multi = format!("head {first} mid {second} tail");
        assert_eq!(
            redact_sensitive_text(&multi),
            "head [REDACTED_PRIVATE_KEY] mid [REDACTED_PRIVATE_KEY] tail"
        );

        let truncated = format!("err: -----BEGIN ENCRYPTED PRIVATE KEY-----\n{body}\ntrailing");
        assert_eq!(
            redact_sensitive_text(&truncated),
            "err: [REDACTED_PRIVATE_KEY]"
        );

        // 非私钥 PEM（公钥与证书）保持原样，不改变正式匹配边界。
        for non_private in ["PUBLIC KEY", "CERTIFICATE"] {
            let block = synthetic_pem_block(non_private, "AAAABBBBCCCC");
            assert_eq!(redact_sensitive_text(&block), block);
        }
    }
}
