use std::net::{Ipv4Addr, SocketAddr};

use anyhow::{Context, Result, ensure};
use axum::http::{HeaderMap, HeaderValue, Method, Uri, header};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub(super) struct Origins {
    pub public: String,
    allowed: Vec<HeaderValue>,
    pub csp: HeaderValue,
    host: HeaderValue,
    secure: bool,
}

fn parse_origin(raw: &str) -> Result<(String, String)> {
    let uri: Uri = raw.parse().context("Origin 格式错误")?;
    let authority = uri.authority().context("缺少主机名")?;
    let scheme = uri.scheme_str().context("缺少协议")?;
    ensure!(
        matches!(scheme, "http" | "https")
            && !authority.as_str().contains('@')
            && !authority.host().is_empty()
            && uri.path() == "/"
            && uri.query().is_none()
            && !raw.contains('#')
            && !raw.contains('\\'),
        "请指定完整的 http 或 https 源，不带路径、用户信息、查询或片段"
    );
    let mut host = authority.host().to_ascii_lowercase();
    let suffix = authority
        .as_str()
        .strip_prefix(authority.host())
        .context("主机名格式错误")?;
    if !suffix.is_empty() {
        let digits = suffix.strip_prefix(':').context("端口格式错误")?;
        ensure!(digits.bytes().all(|b| b.is_ascii_digit()), "端口格式错误");
        let port = digits.parse::<u16>().context("端口格式错误")?;
        ensure!(port != 0, "端口不能为 0");
        if !matches!((scheme, port), ("http", 80) | ("https", 443)) {
            host = format!("{host}:{port}");
        }
    }
    Ok((format!("{scheme}://{host}"), host))
}

pub(super) fn single<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

impl Origins {
    pub fn new(addr: SocketAddr, public: Option<&str>, extra: &[String]) -> Result<Self> {
        let default = format!("http://{addr}");
        let (public, host) = parse_origin(public.unwrap_or(&default))?;
        let secure = public.starts_with("https://");
        ensure!(
            !secure || addr.ip() == Ipv4Addr::LOCALHOST,
            "HTTPS 反向代理须连接 127.0.0.1"
        );
        let mut allowed = vec![
            public.parse()?,
            HeaderValue::from_static("http://tauri.localhost"),
            HeaderValue::from_static("tauri://localhost"),
        ];
        let mut csp = String::from(
            "default-src 'self'; img-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; connect-src 'self'",
        );
        for origin in extra {
            let (url, host) = parse_origin(origin)?;
            ensure!(
                host.bytes().all(|b| b.is_ascii_alphanumeric()
                    || matches!(b, b'.' | b':' | b'[' | b']' | b'-' | b'_')),
                "额外来源主机名无效"
            );
            csp.push_str(&format!(" {url} {}", url.replacen("http", "ws", 1)));
            allowed.push(url.parse()?);
        }
        Ok(Self {
            public,
            allowed,
            csp: csp.parse()?,
            host: host.parse()?,
            secure,
        })
    }

    pub fn accepts(&self, headers: &HeaderMap, peer: SocketAddr) -> bool {
        let via_https = peer.ip() == Ipv4Addr::LOCALHOST
            && single(headers, "x-forwarded-proto") == Some("https");
        single(headers, "host").is_some_and(|host| self.host == host)
            && (!self.secure || via_https)
            && (!headers.contains_key(header::ORIGIN)
                || single(headers, "origin").is_some_and(|v| self.allowed.iter().any(|o| o == v)))
    }

    pub fn cookie_mode(&self, headers: &HeaderMap) -> bool {
        self.secure && single(headers, "origin") == Some(&self.public)
    }

    pub fn cors(&self) -> CorsLayer {
        CorsLayer::new()
            .allow_origin(self.allowed.clone())
            .allow_methods([Method::POST, Method::GET])
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                header::HeaderName::from_static("idempotency-key"),
            ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_origins_match_browser_serialization_without_widening_ports() {
        let local = "127.0.0.1:8787".parse().unwrap();
        let ipv6 = Origins::new("[::1]:8787".parse().unwrap(), None, &[]).unwrap();
        assert_eq!(ipv6.public, "http://[::1]:8787");
        let origins = Origins::new(
            local,
            Some("https://MyNode.test:443/"),
            &[
                "http://MYapp.test:80".into(),
                "https://Client.test:8443".into(),
            ],
        )
        .unwrap();
        assert_eq!(origins.public, "https://mynode.test");
        let mut headers = HeaderMap::new();
        headers.insert("host", "mynode.test".parse().unwrap());
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        for origin in [
            "https://mynode.test",
            "http://myapp.test",
            "https://client.test:8443",
        ] {
            headers.insert("origin", origin.parse().unwrap());
            assert!(origins.accepts(&headers, local));
            assert_eq!(origins.cookie_mode(&headers), origin == origins.public);
        }
        for origin in [
            "https://client.test",
            "https://myapp.test",
            "https://mynode.test:8443",
        ] {
            headers.insert("origin", origin.parse().unwrap());
            assert!(!origins.accepts(&headers, local));
        }
        headers.insert("origin", "https://mynode.test".parse().unwrap());
        headers.insert("host", "mynode.test:8443".parse().unwrap());
        assert!(!origins.accepts(&headers, local));
    }

    #[test]
    fn invalid_ports_are_not_treated_as_defaults() {
        let local = "127.0.0.1:8787".parse().unwrap();
        for port in ["", "0", "65536", "abc", "+443"] {
            let raw = format!("https://node.test:{port}");
            assert!(Origins::new(local, Some(&raw), &[]).is_err(), "{raw}");
            assert!(
                Origins::new(local, None, std::slice::from_ref(&raw)).is_err(),
                "{raw}"
            );
        }
    }

    #[test]
    fn proxy_requires_exact_host_loopback_and_one_https_header() {
        let local = "127.0.0.1:8787".parse().unwrap();
        let peer = "10.0.0.3:7878".parse().unwrap();
        let origins = Origins::new(local, Some("https://node.test"), &[]).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("host", "node.test".parse().unwrap());
        headers.insert("origin", "https://node.test".parse().unwrap());
        assert!(!origins.accepts(&headers, local));
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(origins.accepts(&headers, local));
        assert!(origins.cookie_mode(&headers));
        assert!(!origins.accepts(&headers, peer));
        headers.insert("origin", "https://node.test.evil".parse().unwrap());
        assert!(!origins.accepts(&headers, local));
        headers.insert("origin", "tauri://localhost".parse().unwrap());
        assert!(origins.accepts(&headers, local));
        assert!(!origins.cookie_mode(&headers));
        headers.append("x-forwarded-proto", "https".parse().unwrap());
        assert!(!origins.accepts(&headers, local));
    }
}
