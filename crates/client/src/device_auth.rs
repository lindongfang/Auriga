//! 远程设备认证断言与公开指纹展示。
#[cfg(feature = "local")]
use auriga_platform::{PlatformError, keyvault::PlatformSigningKey};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

#[cfg(feature = "local")]
/// 按已定案的 `1A` 紧凑型 JWS 规范签发远程设备认证断言。
///
/// # Errors
///
/// 序列化或 ES256 签名失败时返回 [`PlatformError::KeyVaultOperationFailed`]。
#[allow(clippy::too_many_arguments)]
pub fn sign_jws_es256(
    key: &PlatformSigningKey,
    device_id: &str,
    audience_node_id: &str,
    target_spki_hex: &str,
    scope: &str,
    iat: i64,
    exp: i64,
    jti: &str,
) -> Result<String, PlatformError> {
    encode_jws(
        device_id,
        audience_node_id,
        target_spki_hex,
        scope,
        iat,
        exp,
        jti,
        |input| key.sign_es256(input),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_jws<E>(
    device_id: &str,
    audience_node_id: &str,
    target_spki_hex: &str,
    scope: &str,
    iat: i64,
    exp: i64,
    jti: &str,
    sign: impl FnOnce(&[u8]) -> Result<[u8; 64], E>,
) -> Result<String, E> {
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
    let sig = sign(signing_input.as_bytes())?;
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
    Ok(format!("{signing_input}.{sig_b64}"))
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

#[cfg(all(test, feature = "local"))]
mod tests {
    use super::*;
    use auriga_platform::keyvault::{KeyPurpose, KeyVaultPolicy, load_or_init_key};
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn device_assertion_preserves_wire_bytes_and_verifies() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = std::env::temp_dir().join(format!(
            "auriga-device-{:x}",
            auriga_platform::random::generate_host_boot_id()?
        ));
        std::fs::create_dir(&root)?;
        let _cleanup = Cleanup(root.clone());
        let mut policy = KeyVaultPolicy::for_data_dir(&root);
        policy.isolated_namespace = Some("test-device".into());
        policy.prefer_hardware = false;
        policy.allow_linux_keyfile_fallback = true;
        policy.secret_tool_override = Some(root.join("absent-secret-tool"));
        let key = load_or_init_key(KeyPurpose::DesktopDevice, &policy)?;
        let token = sign_jws_es256(&key, "d\"\\\n\u{0001}", "node", "abc", "ws", 10, 70, "id")?;
        assert!(!token.contains('='));
        let (input, signature) = token.rsplit_once('.').ok_or("signature")?;
        let (header, payload) = input.split_once('.').ok_or("payload")?;
        assert_eq!(
            URL_SAFE_NO_PAD.decode(header)?,
            br#"{"alg":"ES256","typ":"auriga-device+jwt"}"#
        );
        assert_eq!(URL_SAFE_NO_PAD.decode(payload)?,br#"{"iss":"d\"\\\n\u0001","aud":"node","spki":"abc","iat":10,"exp":70,"jti":"id","scope":"ws"}"#);
        let sig = URL_SAFE_NO_PAD.decode(signature)?;
        let der = &key.metadata().spki_der;
        // P-256 SPKI 的 BIT STRING 末尾为未压缩的 65 字节公钥点。
        let point = der.last_chunk::<65>().ok_or("SPKI")?;
        let verifier = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point);
        assert!(verifier.verify(input.as_bytes(), &sig).is_ok());
        assert!(verifier.verify(b"tampered", &sig).is_err());
        assert_eq!(format_fingerprint_grouped(" 01abCDEF0 "), "01ab-CDEF-0");
        Ok(())
    }
}
