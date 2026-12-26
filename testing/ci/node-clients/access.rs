//! 只允许本机回环。受控宿主用父子管道核对本次随机设备，普通程序必须走真实配对。
use auriga_client::{
    Client,
    protocol::{ClientKind, DeviceAssertion, PairingRequestStatusWire, RemotePeerRole},
    remote::{
        self, ConnectFailure,
        access::{self, BlobAccess, Scope},
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use p256::{
    SecretKey,
    ecdsa::{Signature, SigningKey, signature::Signer as _},
    pkcs8::EncodePublicKey as _,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use std::{
    io::{IsTerminal as _, Read as _},
    net::SocketAddr,
    time::Duration,
};
use zeroize::Zeroizing;

pub struct Device {
    pub id: String,
    key: SigningKey,
    public: Vec<u8>,
}

pub struct Target {
    pub authority: String,
    pub host: String,
    pub pin: String,
    pub node: String,
    pub workspace: String,
    pub next: String,
}

impl Target {
    fn new(authority: String, pin: String, node: String, workspace: String, next: String) -> Self {
        let address: SocketAddr = authority.parse().expect("numeric loopback");
        assert!(address.ip().is_loopback() && address.port() != 0);
        assert!(!node.is_empty() && pin.len() == 64);
        Self {
            authority,
            host: address.ip().to_string(),
            pin,
            node,
            workspace,
            next,
        }
    }
}

impl Device {
    pub fn fresh() -> Self {
        let mut random = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut *random).expect("entropy");
        let secret = SecretKey::from_slice(&*random).expect("device key");
        let public = secret
            .public_key()
            .to_public_key_der()
            .unwrap()
            .as_bytes()
            .to_vec();
        let id = format!("npkg-{:x}", Sha256::digest(&public));
        Self {
            id: id[..25].to_owned(),
            key: SigningKey::from(secret),
            public,
        }
    }
    pub fn test_target(&self) -> Target {
        assert!(!std::io::stdin().is_terminal() && !std::io::stdout().is_terminal());
        super::signal(
            &json!([std::process::id(), self.id, STANDARD.encode(&self.public)]).to_string(),
        );
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        let [addr, pin, node, ws, step]: [String; 5] =
            serde_json::from_str(&line).expect("loopback config");
        Target::new(addr, pin, node, ws, step)
    }
    pub async fn pair(&self) -> Target {
        let directory = std::env::args_os().nth(2).expect("isolated workspace");
        assert!(std::path::Path::new(&directory).is_absolute());
        assert!(!std::io::stdin().is_terminal(), "pipe pairing-code --json");
        let mut raw = Zeroizing::new(String::new());
        std::io::stdin()
            .take(65536)
            .read_to_string(&mut raw)
            .unwrap();
        let mut input: serde_json::Value = serde_json::from_str(&raw).expect("pairing receipt");
        let serde_json::Value::String(value) = input["pairingCode"].take() else {
            panic!("code")
        };
        let code = access::parse_pairing_code(&Zeroizing::new(value)).expect("pairing code");
        let target = Target::new(
            code.authority.clone(),
            code.spki_sha256.clone(),
            code.node_id.clone(),
            directory.into_string().expect("Unicode workspace"),
            "manual".into(),
        );
        let pending = code
            .submit(&self.id, &STANDARD.encode(&self.public))
            .await
            .expect("submit");
        let token = Zeroizing::new(pending.poll_token);
        assert_eq!(pending.status, PairingRequestStatusWire::Pending);
        eprintln!(
            "请在真实终端核对会话设备 {} 及公钥指纹 {:x}，再按待审记录本人确认。",
            self.id,
            Sha256::digest(&self.public)
        );
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let result = access::poll_pairing(
                &target.authority,
                &target.host,
                &target.pin,
                &pending.request_id,
                &token,
            )
            .await
            .expect("poll approval");
            assert!(result.device_id == self.id && result.role == RemotePeerRole::Client);
            match result.status {
                PairingRequestStatusWire::Approved => return target,
                PairingRequestStatusWire::Pending => {}
                _ => panic!("unapproved"),
            }
        }
    }
    fn assertion(&self, target: &Target, scope: Scope) -> DeviceAssertion {
        access::assertion(&self.id, &target.node, &target.pin, scope, |message| {
            let signature: Signature = self.key.sign(message);
            Ok::<[u8; 64], ()>(signature.to_bytes().into())
        })
        .expect("sign request")
    }
    pub async fn connect(
        &self,
        target: &Target,
        kind: ClientKind,
    ) -> Result<Client, ConnectFailure> {
        remote::connect(
            &target.authority,
            &target.host,
            &target.pin,
            &target.node,
            kind,
            || Some(self.assertion(target, Scope::Ws)),
        )
        .await
        .map(Client::from)
    }
    pub fn blob<'a>(&self, target: &'a Target) -> BlobAccess<'a> {
        BlobAccess {
            authority: &target.authority,
            server_host: &target.host,
            spki_sha256: &target.pin,
            assertion: self.assertion(target, Scope::Blob),
        }
    }
}
