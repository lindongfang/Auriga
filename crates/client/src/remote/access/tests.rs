use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::TcpListener,
    time::timeout,
};

fn test_tls_acceptor() -> (tokio_rustls::TlsAcceptor, String) {
    use rustls::ServerConfig;
    use rustls::pki_types::PrivateKeyDer;
    use tokio_rustls::TlsAcceptor;
    let kp = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("kp");
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .expect("params")
        .self_signed(&kp)
        .expect("self signed");
    let cert_der = cert.der().clone();
    let spki_hex = super::super::sha256_hex(
        &super::super::extract_cert_spki_der(cert_der.as_ref()).expect("pin"),
    );

    let key_der = PrivateKeyDer::try_from(kp.serialize_der()).expect("key der");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut srv_cfg = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .expect("single cert");
    srv_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(srv_cfg));

    (acceptor, spki_hex)
}
const ID: &str = "test-blob-000001";

struct Peer {
    listener: TcpListener,
    accept: tokio_rustls::TlsAcceptor,
    pin: String,
    addr: String,
}

impl Peer {
    async fn new() -> Self {
        let (accept, pin) = test_tls_acceptor();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address").to_string();
        Self {
            listener,
            accept,
            pin,
            addr,
        }
    }
    fn blob(&self) -> BlobAccess<'_> {
        BlobAccess {
            authority: &self.addr,
            server_host: "127.0.0.1",
            spki_sha256: &self.pin,
            assertion: DeviceAssertion {
                device_id: "test-device".into(),
                compact_jws: "test-signature".into(),
            },
        }
    }
    async fn serve(&self, status: u16, reply: &[u8]) -> (String, Vec<u8>) {
        let (tcp, _) = self.listener.accept().await.expect("accept");
        let mut tls = BufReader::new(self.accept.accept(tcp).await.expect("tls"));
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(tls.read_line(&mut headers).await.expect("line") > 0);
        }
        let length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map_or(0, |s| s.parse().expect("length"));
        let mut body = vec![0; length];
        tls.read_exact(&mut body).await.expect("body");
        if status == 1 {
            tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n")
                .await
                .expect("headers");
            tls.flush().await.expect("flush");
            assert!(tls.read_u8().await.is_err());
        } else if status == 0 {
            assert_eq!(tls.read_u8().await.ok(), None);
        } else {
            let response = format!(
                "HTTP/1.1 {status} Test\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes 0-1/3\r\nTransfer-Encoding: chunked\r\n\r\n"
            );
            tls.write_all(response.as_bytes()).await.expect("response");
            for chunk in reply.chunks(65536) {
                tls.write_all(format!("{:x}\r\n", chunk.len()).as_bytes())
                    .await
                    .expect("length");
                tls.write_all(chunk).await.expect("chunk");
                tls.write_all(b"\r\n").await.expect("end");
            }
            let _ = tls.write_all(b"0\r\n\r\n").await;
            let _ = tls.shutdown().await;
            let _ = timeout(Duration::from_secs(2), tls.read_u8()).await;
        }
        (headers, body)
    }
    async fn poll(&self) -> Result<RemotePairingPollOutcome, AccessError> {
        poll_pairing(&self.addr, "127.0.0.1", &self.pin, "request-1", "test-poll").await
    }
}

#[tokio::test]
async fn pairing_single_request_and_cancellation() {
    let p = Peer::new().await;
    let code=format!("auriga-pair:v1:{}",B64.encode(serde_json::json!({
        "v":1,"url":format!("wss://{}",p.addr),"nodeId":"node","spkiSha256":p.pin,"pairingToken":"test-submit","expiresAtMs":1_800_000_000_000_i64
    }).to_string()));
    let parsed = parse_pairing_code(&code).expect("parse");
    assert!(!format!("{parsed:?}").contains("test-submit"));
    assert!(parse_pairing_code("auriga-pair:v1:%").is_err());
    assert!(parse_and_normalize_remote_url("http://localhost").is_err());
    let wrong = "0".repeat(64);
    let (result, ()) = tokio::join!(
        poll_pairing(&p.addr, "127.0.0.1", &wrong, "request-1", "test-poll"),
        async {
            let (tcp, _) = p.listener.accept().await.expect("pin");
            assert!(p.accept.accept(tcp).await.is_err());
        }
    );
    assert!(matches!(
        result,
        Err(AccessError::Transport(ConnectFailure::SpkiMismatch(_)))
    ));
    let (result,(headers,body))=tokio::join!(parsed.submit("test-device","public"),p.serve(202,br#"{"requestId":"request-1","pollToken":"test-poll","status":"pending","expiresAtMs":10}"#));
    assert!(headers.starts_with("POST /api/access/v1/pair HTTP") && !headers.contains("test-poll"));
    let value: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert!(
        value["pairingToken"] == "test-submit"
            && value["publicKeyB64"] == "public"
            && value["deviceId"] == "test-device"
            && value["role"] == "client"
    );
    assert!(!format!("{:?}", result.expect("submitted")).contains("test-poll"));
    let (result,(headers,body))=tokio::join!(p.poll(),p.serve(200,br#"{"requestId":"request-1","status":"pending","deviceId":"test-device","role":"client","expiresAtMs":10}"#));
    assert!(
        headers.starts_with("GET /api/access/v1/pair/request-1 HTTP")
            && headers.contains("x-auriga-poll-token: test-poll")
            && !headers.contains("test-submit")
            && body.is_empty()
    );
    assert_eq!(
        result.expect("poll").status,
        auriga_protocol::PairingRequestStatusWire::Pending
    );
    for status in [401, 404, 200] {
        let (result, _) = tokio::join!(p.poll(), p.serve(status, b"private-marker"));
        let err = result.expect_err("reject");
        assert!(!format!("{err:?}").contains("private-marker"));
        if status == 200 {
            assert!(matches!(err, AccessError::InvalidResponse));
        } else {
            assert!(matches!(err,AccessError::Http(s) if s.as_u16()==status));
        }
    }
    let (result, _) = tokio::join!(p.poll(), p.serve(0, b""));
    assert!(matches!(
        result,
        Err(AccessError::Transport(ConnectFailure::Network(_)))
    ));
    let (body_timeout, _) = tokio::join!(p.poll(), p.serve(1, b""));
    assert!(matches!(
        body_timeout,
        Err(AccessError::Transport(ConnectFailure::Network(_)))
    ));
    let (cancel, _) = tokio::join!(timeout(Duration::from_secs(1), p.poll()), p.serve(0, b""));
    assert!(cancel.is_err());
    assert!(
        timeout(Duration::from_millis(100), p.listener.accept())
            .await
            .is_err()
    );
}
#[test]
fn callback_signature_is_interoperable() {
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _,
        UnparsedPublicKey,
    };
    let rng = ring::rand::SystemRandom::new();
    let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let der = EcdsaKeyPair::generate_pkcs8(alg, &rng).expect("key");
    let key = EcdsaKeyPair::from_pkcs8(alg, der.as_ref(), &rng).expect("load");
    let mut ids = std::collections::HashSet::new();
    for (scope, label) in [(Scope::Ws, "ws"), (Scope::Blob, "blob")] {
        // 跨越秒边界时继续取样，确保每个作用域都实际覆盖同秒两次签名。
        let mut issued = std::collections::HashSet::new();
        for _ in 0..4 {
            let mut input = Vec::new();
            let proof = assertion("device", "node", "pin", scope, |bytes| {
                input = bytes.to_vec();
                let sig = key.sign(&rng, bytes).expect("sign");
                <[u8; 64]>::try_from(sig.as_ref())
            })
            .expect("proof");
            let (payload, sig) = proof.compact_jws.rsplit_once('.').expect("compact");
            assert!(!format!("{proof:?}").contains(sig));
            assert!(input.iter().eq(payload.as_bytes()));
            let signature = B64.decode(sig).expect("signature");
            assert_eq!(signature.len(), 64);
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.public_key().as_ref())
                .verify(&input, &signature)
                .expect("verify");
            let claims: serde_json::Value = serde_json::from_slice(
                &B64.decode(payload.split_once('.').expect("payload").1)
                    .expect("decode"),
            )
            .expect("claims");
            assert!(
                claims["iss"] == "device"
                    && claims["aud"] == "node"
                    && claims["spki"] == "pin"
                    && claims["scope"] == label
            );
            assert_eq!(
                claims["exp"].as_i64().expect("time") - claims["iat"].as_i64().expect("time"),
                60
            );
            assert!(ids.insert(claims["jti"].as_str().expect("id").to_owned()));
            if !issued.insert(claims["iat"].as_i64().expect("issued at")) {
                break;
            }
        }
        assert!(issued.len() < 4, "no same-second pair");
    }
    assert!(matches!(
        assertion("d", "n", "p", Scope::Ws, |_| Err("private-marker")),
        Err(AccessError::Signing)
    ));
}

#[tokio::test]
async fn attachment_request_limits_and_receipts() {
    let p = Peer::new().await;
    let (result, (headers, _)) = tokio::join!(
        p.blob().download(ID, Some("bytes=0-1")),
        p.serve(206, b"ab")
    );
    assert!(
        headers.starts_with("GET /api/access/v1/blobs/test-blob-000001 HTTP")
            && headers.contains("range: bytes=0-1")
            && headers.contains("authorization: Bearer test-signature")
            && headers.contains("x-auriga-device-id: test-device")
    );
    let r = result.expect("range");
    assert_eq!(r.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(r.content_range.as_deref(), Some("bytes 0-1/3"));
    assert_eq!(r.body, b"ab");
    for n in [MAX_DOWNLOAD, MAX_DOWNLOAD + 1] {
        let data = vec![0; n];
        let (r, _) = tokio::join!(p.blob().download(ID, None), p.serve(200, &data));
        if n == MAX_DOWNLOAD {
            assert_eq!(r.expect("exact").body.len(), n);
        } else {
            assert!(
                matches!(r, Err(AccessError::TooLarge)),
                "unexpected {:?}",
                r.map(|v| v.body.len())
            );
        }
    }
    let mime = "text/plain";
    let data = Bytes::from(vec![1; sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES]);
    assert!(matches!(
        p.blob().stage("bad", mime, data.clone()).await,
        Err(AccessError::InvalidInput)
    ));
    assert!(matches!(
        p.blob()
            .stage(ID, mime, Bytes::from(vec![0; data.len() + 1]))
            .await,
        Err(AccessError::TooLarge)
    ));
    assert!(
        timeout(Duration::from_millis(100), p.listener.accept())
            .await
            .is_err()
    );
    let (r, (headers, body)) = tokio::join!(
        p.blob().stage(ID, mime, data.clone()),
        p.serve(
            201,
            br#"{"blobId":"test-blob-000001","byteLen":16777216,"expiresAtMs":123}"#
        )
    );
    assert!(
        headers.starts_with("POST /api/access/v1/blobs HTTP")
            && headers.contains("x-auriga-blob-id: test-blob-000001")
            && body == data
    );
    let staged = r.expect("upload");
    assert_eq!(staged.blob_id, ID);
    assert_eq!(staged.byte_len, 16_777_216);
    assert_eq!(staged.expires_at_ms, Some(123));
    assert_eq!(staged.sha256_hex, super::super::sha256_hex(&body));
    for invalid in [
        "private-marker",
        r#"{"blobId":"test-blob-000002","byteLen":0,"expiresAtMs":1}"#,
        r#"{"blobId":"test-blob-000001","byteLen":1,"expiresAtMs":1}"#,
    ] {
        let (r, _) = tokio::join!(
            p.blob().stage(ID, mime, Bytes::new()),
            p.serve(201, invalid.as_bytes())
        );
        assert!(matches!(r, Err(AccessError::InvalidResponse)));
    }
    for status in [401, 403] {
        let (r, _) = tokio::join!(
            p.blob().download(ID, None),
            p.serve(status, b"private-marker")
        );
        let denied = r.expect("response");
        assert_eq!(denied.status.as_u16(), status);
        assert!(
            denied.body.is_empty(),
            "denied download exposed response content"
        );
        let (r, _) = tokio::join!(
            p.blob().stage(ID, mime, Bytes::new()),
            p.serve(status, b"private-marker")
        );
        assert!(matches!(r,Err(AccessError::Http(s)) if s.as_u16()==status));
    }
    assert!(
        timeout(Duration::from_millis(100), p.listener.accept())
            .await
            .is_err()
    );
}
