//! Direct TLS 1.3 Only 证书装配、SPKI SHA-256 提取与节点不可导出身份签名适配。
//!
//! 严格安全边界：
//! - 显式固定 `rustls::crypto::ring::default_provider()` 与 `&[&rustls::version::TLS13]`，物理禁用 TLS 1.2 与其他加密后端；
//! - `SelfSignedSpkiPinned` 通过 [`TlsIdentitySigner`] 直接由节点 P-256 密钥签发自签名证书并覆写 SPKI，
//!   确保证书公钥指纹恒等于节点 `identity_fingerprint` 且零额外私钥落盘；
//! - `CustomCertificate` 校验 PEM 证书链非空与私钥匹配，并用 `der` 精确提取叶证书 SPKI 指纹，任何错误均不泄漏私钥原文。

use std::fmt;
use std::fs::File;
use std::io::BufReader;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use der::asn1::BitStringRef;
use der::{AnyRef, Encode as _, Reader as _, SliceReader, Tag, TagNumber};
use rcgen::{
    CertificateParams, DistinguishedName, DnType, PKCS_ECDSA_P256_SHA256, PublicKeyData, SanType,
    SignatureAlgorithm as RcgenSignatureAlgorithm, SigningKey as RcgenSigningKey,
};
use ring::digest::{SHA256, digest};
#[allow(deprecated)]
use rustls::crypto::ring::default_provider;
use rustls::crypto::ring::sign::any_supported_type;
use rustls::sign::{CertifiedKey, Signer, SigningKey as RustlsSigningKey, SingleCertAndKey};
use rustls::{ServerConfig, SignatureAlgorithm, SignatureScheme};
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, SubjectPublicKeyInfoDer};

use crate::TlsProvisioningMode;

/// 远程网关向宿主请求使用节点 P-256 身份密钥签名的窄接口（支持不可导出硬件密钥）。
pub trait TlsIdentitySigner: Send + Sync {
    /// P-256 节点公钥 ASN.1 `SubjectPublicKeyInfo` DER 编码字节流。
    fn spki_der(&self) -> &[u8];
    /// 返回 SPKI DER 的 64 位小写十六进制 SHA-256 指纹。
    fn spki_fingerprint_hex(&self) -> &str;
    /// 对待签字节计算标准 ASN.1 DER 编码的 ECDSA P-256 SHA-256 签名。
    ///
    /// # Errors
    ///
    /// 底层密钥保管或签名执行失败时返回脱敏错误描述。
    fn sign_es256_der(&self, message: &[u8]) -> Result<Vec<u8>, String>;
}

/// 解析 P-256 `SubjectPublicKeyInfo` DER 并解包出 65 字节原始非压缩公钥点（`0x04 || X || Y`）。
///
/// # Errors
///
/// 当输入不是合法 `SubjectPublicKeyInfo` 或公钥点格式不是 65 字节非压缩点时返回错误说明。
pub fn extract_p256_uncompressed_point(spki_der: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader =
        SliceReader::new(spki_der).map_err(|err| format!("解析节点 SPKI DER 失败：{err}"))?;
    let point = reader
        .sequence(|seq| {
            let _alg: AnyRef<'_> = seq.decode()?;
            let bits: BitStringRef<'_> = seq.decode()?;
            let bytes = bits.as_bytes().ok_or_else(|| {
                der::Error::from(der::ErrorKind::Value {
                    tag: Tag::BitString,
                })
            })?;
            Ok(bytes.to_vec())
        })
        .map_err(|err: der::Error| format!("解析 SPKI 公钥比特串失败：{err}"))?;
    if !reader.is_finished() {
        return Err("SPKI DER 存在多余尾随字节".to_owned());
    }
    if point.len() != 65 || point.first() != Some(&0x04) {
        return Err(format!(
            "节点公钥不是合法 65 字节 P-256 非压缩点（实际长度 {}）",
            point.len()
        ));
    }
    Ok(point)
}

/// 使用 `der` 严格解析 X.509 证书 DER 并提取 `tbsCertificate.subjectPublicKeyInfo` 完整 DER TLV 字节。
///
/// # Errors
///
/// 当输入不是合法 X.509 DER 证书或结构缺失时返回错误说明。
pub fn extract_cert_spki_der(cert_der: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader =
        SliceReader::new(cert_der).map_err(|err| format!("解析 X.509 证书 DER 失败：{err}"))?;
    let spki_der = reader
        .sequence(|cert| {
            let spki_bytes = cert.sequence(|tbs| {
                // version [0] EXPLICIT Version DEFAULT v1
                if Tag::peek(tbs).ok()
                    == Some(Tag::ContextSpecific {
                        constructed: true,
                        number: TagNumber(0),
                    })
                {
                    let _version: AnyRef<'_> = tbs.decode()?;
                }
                let _serial: AnyRef<'_> = tbs.decode()?;
                let _sig_alg: AnyRef<'_> = tbs.decode()?;
                let _issuer: AnyRef<'_> = tbs.decode()?;
                let _validity: AnyRef<'_> = tbs.decode()?;
                let _subject: AnyRef<'_> = tbs.decode()?;
                let spki: AnyRef<'_> = tbs.decode()?;
                let encoded = spki.to_der()?;
                // 消费余下可选扩展字段，保证序列边界正确。
                while !tbs.is_finished() {
                    let _rest: AnyRef<'_> = tbs.decode()?;
                }
                Ok::<Vec<u8>, der::Error>(encoded)
            })?;
            let _sig_alg: AnyRef<'_> = cert.decode()?;
            let _sig_val: AnyRef<'_> = cert.decode()?;
            Ok(spki_bytes)
        })
        .map_err(|err: der::Error| format!("从 X.509 证书提取 SubjectPublicKeyInfo 失败：{err}"))?;
    if !reader.is_finished() {
        return Err("X.509 证书 DER 存在多余尾随字节".to_owned());
    }
    Ok(spki_der)
}

/// 计算 DER 字节流的 64 位小写十六进制 SHA-256 指纹。
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// 使用节点不可导出身份密钥签发器为 `rcgen` 与 `rustls` 提供零私钥落盘适配器。
#[derive(Clone)]
struct IdentitySignerAdapter {
    signer: Arc<dyn TlsIdentitySigner>,
    raw_uncompressed_point: Vec<u8>,
}

impl fmt::Debug for IdentitySignerAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentitySignerAdapter")
            .field("spki_fingerprint_hex", &self.signer.spki_fingerprint_hex())
            .finish_non_exhaustive()
    }
}

impl IdentitySignerAdapter {
    fn new(signer: Arc<dyn TlsIdentitySigner>) -> Result<Self, String> {
        let raw_uncompressed_point = extract_p256_uncompressed_point(signer.spki_der())?;
        Ok(Self {
            signer,
            raw_uncompressed_point,
        })
    }
}

impl PublicKeyData for IdentitySignerAdapter {
    fn der_bytes(&self) -> &[u8] {
        &self.raw_uncompressed_point
    }

    fn algorithm(&self) -> &'static RcgenSignatureAlgorithm {
        &PKCS_ECDSA_P256_SHA256
    }

    fn subject_public_key_info(&self) -> Vec<u8> {
        self.signer.spki_der().to_vec()
    }
}

impl RcgenSigningKey for IdentitySignerAdapter {
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
        self.signer
            .sign_es256_der(msg)
            .map_err(|_| rcgen::Error::RemoteKeyError)
    }
}

#[derive(Clone)]
struct RustlsIdentitySigningKey {
    signer: Arc<dyn TlsIdentitySigner>,
}

impl fmt::Debug for RustlsIdentitySigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RustlsIdentitySigningKey")
            .field("spki_fingerprint_hex", &self.signer.spki_fingerprint_hex())
            .finish_non_exhaustive()
    }
}

impl RustlsSigningKey for RustlsIdentitySigningKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        if offered.contains(&SignatureScheme::ECDSA_NISTP256_SHA256) {
            Some(Box::new(RustlsIdentitySigner {
                signer: Arc::clone(&self.signer),
            }))
        } else {
            None
        }
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::ECDSA
    }

    fn public_key(&self) -> Option<SubjectPublicKeyInfoDer<'_>> {
        Some(SubjectPublicKeyInfoDer::from(self.signer.spki_der()))
    }
}

struct RustlsIdentitySigner {
    signer: Arc<dyn TlsIdentitySigner>,
}

impl fmt::Debug for RustlsIdentitySigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RustlsIdentitySigner")
            .field("spki_fingerprint_hex", &self.signer.spki_fingerprint_hex())
            .finish_non_exhaustive()
    }
}

impl Signer for RustlsIdentitySigner {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        self.signer
            .sign_es256_der(message)
            .map_err(|_| rustls::Error::General("节点 P-256 身份签名失败".to_owned()))
    }

    fn scheme(&self) -> SignatureScheme {
        SignatureScheme::ECDSA_NISTP256_SHA256
    }
}

/// 远程网关 TLS 凭证材料与已构建的 TLS 1.3 Only [`ServerConfig`]。
pub struct ProvisionedTlsMaterials {
    /// 生效供应模式。
    pub mode: TlsProvisioningMode,
    /// 叶证书 SPKI SHA-256 64 位小写十六进制指纹。
    pub spki_fingerprint_hex: String,
    /// 叶证书 SPKI DER 字节流。
    pub leaf_spki_der: Vec<u8>,
    /// 仅接受 TLS 1.3 且固定 `ring` 后端的服务端配置。
    pub server_config: Arc<ServerConfig>,
}

impl fmt::Debug for ProvisionedTlsMaterials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProvisionedTlsMaterials")
            .field("mode", &self.mode)
            .field("spki_fingerprint_hex", &self.spki_fingerprint_hex)
            .finish_non_exhaustive()
    }
}

/// 基于节点 P-256 身份签名器构造免配自签名 TLS 1.3 服务端配置（零额外私钥落盘）。
///
/// # Errors
///
/// 节点公钥非法、证书签发失败或服务端 TLS 装配失败时返回脱敏错误描述。
pub fn build_self_signed_tls_config(
    signer: Arc<dyn TlsIdentitySigner>,
    listen_ip: Option<IpAddr>,
) -> Result<ProvisionedTlsMaterials, String> {
    let adapter = IdentitySignerAdapter::new(Arc::clone(&signer))?;

    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, "Auriga Node Direct TLS");
    params.distinguished_name = dn;
    params.subject_alt_names = vec![
        SanType::DnsName(
            "localhost"
                .try_into()
                .map_err(|err| format!("构造 SAN DNS 失败：{err}"))?,
        ),
        SanType::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)),
        SanType::IpAddress(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)),
    ];
    if let Some(ip) = listen_ip
        && !ip.is_unspecified()
        && !ip.is_loopback()
    {
        params.subject_alt_names.push(SanType::IpAddress(ip));
    }

    let cert = params
        .self_signed(&adapter)
        .map_err(|err| format!("使用节点身份密钥签发自签名 TLS 证书失败：{err}"))?;
    let cert_der = cert.der().clone();
    let leaf_spki_der = extract_cert_spki_der(cert_der.as_ref())?;
    if leaf_spki_der != signer.spki_der() {
        return Err("自签名证书 SPKI 与节点身份公钥不一致".to_owned());
    }
    let spki_fingerprint_hex = sha256_hex(&leaf_spki_der);
    if spki_fingerprint_hex != signer.spki_fingerprint_hex() {
        return Err("自签名证书 SPKI 指纹与节点指纹不一致".to_owned());
    }

    let rustls_key: Arc<dyn RustlsSigningKey> = Arc::new(RustlsIdentitySigningKey { signer });
    let certified = CertifiedKey::new(vec![cert_der], rustls_key);
    certified
        .keys_match()
        .map_err(|_| "自签名证书与节点签名密钥匹配检查失败".to_owned())?;

    let server_config = build_tls13_only_server_config(certified)?;
    Ok(ProvisionedTlsMaterials {
        mode: TlsProvisioningMode::SelfSignedSpkiPinned,
        spki_fingerprint_hex,
        leaf_spki_der,
        server_config,
    })
}

/// 校检自定义 PEM 证书链与私钥文件并提取叶证书 SPKI 指纹（绝不在错误中暴露私钥内容）。
///
/// # Errors
///
/// 文件不可读、PEM 格式错误、证书链为空或私钥与叶证书公钥不匹配时返回脱敏错误描述。
pub fn inspect_and_build_custom_tls_config(
    cert_pem_path: &Path,
    key_pem_path: &Path,
) -> Result<ProvisionedTlsMaterials, String> {
    let cert_file = File::open(cert_pem_path).map_err(|err| {
        format!(
            "读取 TLS 证书文件失败（{}）：{err}",
            cert_pem_path.display()
        )
    })?;
    let mut cert_reader = BufReader::new(cert_file);
    let cert_chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_reader_iter(&mut cert_reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| {
                "解析自定义 TLS PEM 证书链失败（请确认证书格式为有效的 X.509 PEM）".to_owned()
            })?;
    let Some(leaf_cert) = cert_chain.first() else {
        return Err("自定义 TLS PEM 证书链为空，至少需要一张叶证书".to_owned());
    };

    let key_file = File::open(key_pem_path)
        .map_err(|err| format!("读取 TLS 私钥文件失败（{}）：{err}", key_pem_path.display()))?;
    let mut key_reader = BufReader::new(key_file);
    let private_key: PrivateKeyDer<'static> = PrivateKeyDer::from_pem_reader(&mut key_reader)
        .map_err(|_| {
            "解析自定义 TLS PEM 私钥失败（仅支持 PKCS#8 / SEC1 / PKCS#1 PEM，且已拒绝暴露私钥正文）"
                .to_owned()
        })?;

    let signing_key = any_supported_type(&private_key)
        .map_err(|_| "自定义 TLS 私钥算法不受支持或已损坏".to_owned())?;
    let leaf_spki_der = extract_cert_spki_der(leaf_cert.as_ref())?;
    let spki_fingerprint_hex = sha256_hex(&leaf_spki_der);

    let certified = CertifiedKey::new(cert_chain, signing_key);
    certified
        .keys_match()
        .map_err(|_| "自定义 TLS 私钥与叶证书公钥不匹配".to_owned())?;

    let server_config = build_tls13_only_server_config(certified)?;
    Ok(ProvisionedTlsMaterials {
        mode: TlsProvisioningMode::CustomCertificate,
        spki_fingerprint_hex,
        leaf_spki_der,
        server_config,
    })
}

fn build_tls13_only_server_config(certified: CertifiedKey) -> Result<Arc<ServerConfig>, String> {
    // 工作区显式锁定 `rustls` `ring` 后端并禁用 `aws-lc-rs`，此处保留使用 `ring::default_provider`。
    #[allow(deprecated)]
    let provider = Arc::new(default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|err| format!("配置 TLS 1.3 Only 协议版本失败：{err}"))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(certified)));
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::verify_tls13_signature;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::{TlsAcceptor, TlsConnector};

    use super::*;

    struct RingTestIdentitySigner {
        key_pair: EcdsaKeyPair,
        spki_der: Vec<u8>,
        spki_hex: String,
    }

    impl RingTestIdentitySigner {
        fn generate() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
                .unwrap_or_else(|e| panic!("{e}"));
            let key_pair =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
                    .unwrap_or_else(|e| panic!("{e}"));
            // P-256 standard SPKI header (26 bytes) + 65 bytes uncompressed point.
            let mut spki_der = vec![
                0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
                0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
            ];
            spki_der.extend_from_slice(key_pair.public_key().as_ref());
            let spki_hex = sha256_hex(&spki_der);
            Self {
                key_pair,
                spki_der,
                spki_hex,
            }
        }
    }

    impl TlsIdentitySigner for RingTestIdentitySigner {
        fn spki_der(&self) -> &[u8] {
            &self.spki_der
        }

        fn spki_fingerprint_hex(&self) -> &str {
            &self.spki_hex
        }

        fn sign_es256_der(&self, message: &[u8]) -> Result<Vec<u8>, String> {
            let rng = SystemRandom::new();
            self.key_pair
                .sign(&rng, message)
                .map(|s| s.as_ref().to_vec())
                .map_err(|e| format!("ring sign failed: {e}"))
        }
    }

    #[derive(Debug)]
    struct SpkiPinnedVerifier {
        expected_spki_hex: String,
    }

    impl ServerCertVerifier for SpkiPinnedVerifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            let spki = extract_cert_spki_der(end_entity.as_ref()).map_err(|_| {
                rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
            })?;
            if sha256_hex(&spki) == self.expected_spki_hex {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ))
            }
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Err(rustls::Error::PeerIncompatible(
                rustls::PeerIncompatible::Tls12NotOffered,
            ))
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            #[allow(deprecated)]
            let algs = default_provider().signature_verification_algorithms;
            verify_tls13_signature(message, cert, dss, &algs)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ECDSA_NISTP384_SHA384,
                SignatureScheme::RSA_PSS_SHA256,
                SignatureScheme::ED25519,
            ]
        }
    }

    fn build_tls13_pinned_client(expected_spki_hex: &str) -> Arc<ClientConfig> {
        #[allow(deprecated)]
        let provider = Arc::new(default_provider());
        let verifier = Arc::new(SpkiPinnedVerifier {
            expected_spki_hex: expected_spki_hex.to_owned(),
        });
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap_or_else(|e| panic!("{e}"))
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        Arc::new(cfg)
    }

    fn der_to_pem(label: &str, der: &[u8]) -> String {
        use std::fmt::Write as _;
        const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::with_capacity(der.len().div_ceil(3) * 4);
        for chunk in der.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
            let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
            let n = (b0 << 16) | (b1 << 8) | b2;
            b64.push(B64[((n >> 18) & 0x3f) as usize] as char);
            b64.push(B64[((n >> 12) & 0x3f) as usize] as char);
            b64.push(if chunk.len() > 1 {
                B64[((n >> 6) & 0x3f) as usize] as char
            } else {
                '='
            });
            b64.push(if chunk.len() > 2 {
                B64[(n & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        let mut out = format!("-----BEGIN {label}-----\n");
        for line in b64.as_bytes().chunks(64) {
            out.push_str(std::str::from_utf8(line).unwrap_or(""));
            out.push('\n');
        }
        let _ = writeln!(out, "-----END {label}-----");
        out
    }

    #[tokio::test]
    async fn rmtg_001_self_signed_spki_pinned_and_custom_cert_enforce_tls13_only() {
        let signer = Arc::new(RingTestIdentitySigner::generate());
        let provisioned = build_self_signed_tls_config(Arc::clone(&signer) as _, None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(provisioned.mode, TlsProvisioningMode::SelfSignedSpkiPinned);
        assert_eq!(provisioned.leaf_spki_der, signer.spki_der());
        assert_eq!(
            provisioned.spki_fingerprint_hex,
            signer.spki_fingerprint_hex()
        );

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        let acceptor = TlsAcceptor::from(Arc::clone(&provisioned.server_config));

        let server_task = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((tcp, _)) = listener.accept().await else {
                    break;
                };
                let acc = acceptor.clone();
                tokio::spawn(async move {
                    if let Ok(mut tls) = acc.accept(tcp).await {
                        let _ = tls.write_all(b"OK13").await;
                        let _ = tls.shutdown().await;
                    }
                });
            }
        });

        // 1. 匹配 SPKI 的 TLS 1.3 客户端握手成功。
        let connector_ok =
            TlsConnector::from(build_tls13_pinned_client(&provisioned.spki_fingerprint_hex));
        let tcp_ok = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let domain = ServerName::try_from("localhost".to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let mut tls_ok = connector_ok
            .connect(domain.clone(), tcp_ok)
            .await
            .unwrap_or_else(|e| panic!("TLS 1.3 匹配 SPKI 必须握手成功：{e}"));
        let (_, conn_state) = tls_ok.get_ref();
        assert_eq!(
            conn_state.protocol_version(),
            Some(rustls::ProtocolVersion::TLSv1_3)
        );
        let mut buf = [0_u8; 4];
        tls_ok
            .read_exact(&mut buf)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(&buf, b"OK13");

        // 2. 错误 SPKI（中间人替换）客户端被握手拒绝。
        let connector_bad = TlsConnector::from(build_tls13_pinned_client(&"00".repeat(32)));
        let tcp_bad = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            connector_bad
                .connect(domain.clone(), tcp_bad)
                .await
                .is_err()
        );

        // 3. 发送纯 TLS 1.2 ClientHello（不含 TLS 1.3 supported_versions 扩展）必须收到 TLS Alert / 拒绝。
        let mut tcp_12 = TcpStream::connect(addr)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        // 最小合法 TLS 1.2 ClientHello 记录
        let tls12_client_hello: &[u8] = &[
            0x16, 0x03, 0x03, 0x00, 0x2f, // TLS record: Handshake, 1.2, len 47
            0x01, 0x00, 0x00, 0x2b, // Handshake: ClientHello, len 43
            0x03, 0x03, // legacy_version = TLS 1.2
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, // random (32 bytes)
            0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16,
            0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20,
            0x00, // session_id len 0
            0x00, 0x02, 0xc0, 0x2b, // cipher_suites: TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256
            0x01, 0x00, // compression methods: null
            0x00, 0x00, // extensions len 0 (no TLS 1.3 supported_versions)
        ];
        let _ = tcp_12.write_all(tls12_client_hello).await;
        let mut alert_buf = [0_u8; 64];
        let n = tcp_12.read(&mut alert_buf).await.unwrap_or(0);
        // 服务端必返回 TLS Alert 记录（0x15）或直接断开。
        assert!(
            n == 0 || alert_buf[0] == 0x15,
            "TLS 1.2 降级必须收到 Alert 或断开，收到 {n} bytes"
        );

        server_task.abort();
        assert_custom_certificate_tls_validation(&provisioned.spki_fingerprint_hex);
    }

    fn assert_custom_certificate_tls_validation(self_signed_spki_hex: &str) {
        // 4. CustomCertificate：正确 PEM + 不匹配私钥拒载（零泄漏私钥原文）。
        let dir = std::env::temp_dir().join(format!("auriga-tls-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let kp1 = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap_or_else(|e| panic!("{e}"));
        let kp2 = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap_or_else(|e| panic!("{e}"));
        let cert1 = CertificateParams::new(vec!["localhost".to_owned()])
            .unwrap_or_else(|e| panic!("{e}"))
            .self_signed(&kp1)
            .unwrap_or_else(|e| panic!("{e}"));
        let cert_path = dir.join("cert.pem");
        let key_path = dir.join("key.pem");
        let bad_key_path = dir.join("bad_key.pem");
        let key1_pem = der_to_pem("PRIVATE KEY", &kp1.serialize_der());
        let key2_pem = der_to_pem("PRIVATE KEY", &kp2.serialize_der());
        std::fs::write(&cert_path, der_to_pem("CERTIFICATE", cert1.der().as_ref()))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&key_path, &key1_pem).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&bad_key_path, &key2_pem).unwrap_or_else(|e| panic!("{e}"));

        let bad_err = inspect_and_build_custom_tls_config(&cert_path, &bad_key_path)
            .err()
            .unwrap_or_else(|| unreachable!("不匹配私钥必须被拒绝"));
        assert!(!bad_err.contains("BEGIN PRIVATE KEY"));
        assert!(!bad_err.contains(&key2_pem));

        let custom = inspect_and_build_custom_tls_config(&cert_path, &key_path)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(custom.mode, TlsProvisioningMode::CustomCertificate);
        assert_eq!(
            custom.leaf_spki_der,
            extract_cert_spki_der(cert1.der().as_ref()).unwrap_or_default()
        );
        assert_ne!(custom.spki_fingerprint_hex, self_signed_spki_hex);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
