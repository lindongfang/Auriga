//! 仅集成测试编译的进程内协议客户端、模拟 ACP 二进制解析与临时环境夹具。

#![allow(dead_code)]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_contract::{
    AccessScope, ApprovalDecideParams, ApprovalDecidedResult, BlobLeaseReleaseParams, ClientFrame,
    ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, EmptyCommandAck, HelloFrame, PermissionDecisionInput, ServerFrame,
    StreamResumeCursor, SubscriptionTarget, WatchTopic,
    codec::{encode_frame_bytes, read_frame},
};
use auriga_control_plane::domain::trust::{
    ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, PairedDevice, PairedDeviceKind,
};
use auriga_host::HeadlessHost;
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use tokio::sync::mpsc;

/// 测试专用远程设备签名核验器（要求公钥非空且 JWS 等于 `"valid-test-jws"`）。
pub struct AcceptMatchingTestJws;

impl DeviceSignatureVerifier for AcceptMatchingTestJws {
    fn verify(&self, public_key: &[u8], assertion: &DeviceAssertion) -> bool {
        !public_key.is_empty() && assertion.compact_jws == "valid-test-jws"
    }
}

/// 经宿主 `TrustGate` 配对审批与远程验签准入，签发指定 `device_id` 的真实 `RemoteClient` 授权。
#[must_use]
pub fn admit_remote_client_grant(host: &HeadlessHost, device_id: &str) -> ConnectionGrant {
    let trust = host.trust_gate();
    let local = trust
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .expect("admit local admin for pairing");
    let admin = local.admin_token().expect("local admin token");
    trust
        .approve_pairing(
            admin,
            PairedDevice {
                device_id: device_id.to_owned(),
                kind: PairedDeviceKind::Client,
                public_key: vec![1, 2, 3, 4],
            },
        )
        .expect("approve remote client pairing");
    trust
        .admit_remote(
            &HelloFrame::current(ClientKind::RemoteSessionClient),
            &DeviceAssertion {
                device_id: device_id.to_owned(),
                compact_jws: "valid-test-jws".to_owned(),
            },
        )
        .expect("admit paired remote client")
}

/// 读取 `AURIGA_MOCK_COUNTERS_FILE` 中的事件计数行。
#[must_use]
pub fn read_mock_counters(path: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static GLOBAL_REQ_SEQ: AtomicU64 = AtomicU64::new(1);

/// RAII 临时工作/数据目录（离开作用域自动清理，避免污染仓库与系统临时盘）。
pub struct TempTestDir {
    pub path: PathBuf,
}

impl TempTestDir {
    #[must_use]
    pub fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "auriga-host-{prefix}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        Self { path: dir }
    }

    #[must_use]
    pub fn sub(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// 定位与当前测试二进制同构编译的 `mock_acp_harness` 纯净 stdio 可执行文件。
#[must_use]
pub fn find_mock_acp_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(SystemTime, PathBuf)> = None;

    for entry in fs::read_dir(deps_dir).expect("read deps_dir").flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_acp_harness-") {
            continue;
        }
        #[cfg(windows)]
        let valid_ext = path.extension().and_then(|e| e.to_str()) == Some("exe");
        #[cfg(not(windows))]
        let valid_ext = path.extension().is_none();
        if !valid_ext {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p).expect(
        "未在 target deps 找到 mock_acp_harness 可执行文件（请用 cargo test -p auriga-host 运行）",
    )
}

/// 构造指向纯净 `mock_acp_harness` 桩的命令注册表。
#[must_use]
pub fn mock_harness_registry(mut env_overrides: BTreeMap<String, String>) -> HarnessRegistryConfig {
    env_overrides.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    let mut cfg = HarnessRegistryConfig::new();
    cfg.register(
        "mock",
        HarnessCommandSpec {
            program: find_mock_acp_exe(),
            args: Vec::new(),
            env_overrides,
        },
    );
    cfg
}

/// 仅测试编译的进程内协议客户端（支持本机 Owner 通道及预授权多客户端通道，经线缆编解码校验）。
pub struct InProcessProtocolClient {
    tx: mpsc::Sender<ClientFrame>,
    rx: mpsc::Receiver<ServerFrame>,
    buffered: VecDeque<ServerFrame>,
    pub welcome_node_id: String,
}

impl InProcessProtocolClient {
    /// 经由 `HeadlessHost` 开启进程内通道并完成真实 `Hello(LocalWorkbench)` → `Welcome(LocalOwner)` 握手。
    pub async fn connect_local_owner(host: &HeadlessHost) -> Self {
        let (tx, rx) = host.open_in_process_channel();
        Self::handshake_channel(tx, rx, ClientKind::LocalWorkbench, AccessScope::LocalOwner).await
    }

    /// 经由 `HeadlessHost::open_pre_authorized_channel` 接入已签发 `ConnectionGrant` 并完成 `Hello` → `Welcome` 握手。
    pub async fn connect_pre_authorized(
        host: &HeadlessHost,
        grant: ConnectionGrant,
        client_kind: ClientKind,
        expected_scope: AccessScope,
    ) -> Self {
        let (tx, rx) = host.open_pre_authorized_channel(grant);
        Self::handshake_channel(tx, rx, client_kind, expected_scope).await
    }

    async fn handshake_channel(
        tx: mpsc::Sender<ClientFrame>,
        mut rx: mpsc::Receiver<ServerFrame>,
        client_kind: ClientKind,
        expected_scope: AccessScope,
    ) -> Self {
        let hello = ClientFrame::Hello {
            hello: HelloFrame::current(client_kind),
            device_assertion: None,
        };
        // 在内存投递前后校验真实长度前缀编解码契约。
        let encoded = encode_frame_bytes(&hello).expect("encode ClientFrame::Hello");
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ClientFrame = read_frame(&mut cursor).expect("decode ClientFrame::Hello");
        tx.send(decoded).await.expect("send hello");

        let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("welcome timeout")
            .expect("welcome frame");
        let welcome_node_id = match frame {
            ServerFrame::Welcome { welcome } => {
                assert_eq!(welcome.granted_scope, expected_scope);
                welcome.node_id
            }
            other => panic!("预期 Welcome，实际收到: {other:?}"),
        };

        Self {
            tx,
            rx,
            buffered: VecDeque::new(),
            welcome_node_id,
        }
    }

    pub async fn send_raw(&self, frame: ClientFrame) {
        let encoded = encode_frame_bytes(&frame).expect("encode ClientFrame");
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded: ClientFrame = read_frame(&mut cursor).expect("decode ClientFrame");
        self.tx.send(decoded).await.expect("send frame");
    }

    pub async fn send_command_with_id(
        &mut self,
        req_id: &str,
        command: CommandPayload,
    ) -> Result<CommandResponse, (ContractErrorCategory, String)> {
        self.send_raw(ClientFrame::Command {
            request_id: req_id.to_owned(),
            command,
        })
        .await;

        let deadline = Instant::now() + Duration::from_secs(10);
        if let Some(pos) = self.buffered.iter().position(
            |f| matches!(f, ServerFrame::CommandResult { request_id, .. } if request_id == req_id),
        ) && let Some(ServerFrame::CommandResult { outcome, .. }) = self.buffered.remove(pos)
        {
            return match outcome {
                CommandOutcome::Ok { response } => Ok(response),
                CommandOutcome::Err { category, message } => Err((category, message)),
            };
        }

        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "等待命令 {req_id} 响应超时");
            let frame = tokio::time::timeout(rem, self.rx.recv())
                .await
                .expect("cmd recv timeout")
                .expect("cmd channel closed");
            match frame {
                ServerFrame::CommandResult {
                    request_id,
                    outcome,
                } if request_id == req_id => {
                    return match outcome {
                        CommandOutcome::Ok { response } => Ok(response),
                        CommandOutcome::Err { category, message } => Err((category, message)),
                    };
                }
                other => {
                    self.buffered.push_back(other);
                }
            }
        }
    }

    pub async fn send_command(
        &mut self,
        command: CommandPayload,
    ) -> Result<CommandResponse, (ContractErrorCategory, String)> {
        let seq = GLOBAL_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        let req_id = format!("inproc-req-{}-{seq}", std::process::id());
        self.send_command_with_id(&req_id, command).await
    }

    pub async fn approval_decide(
        &mut self,
        session_id: &str,
        approval_id: &str,
        decision: PermissionDecisionInput,
    ) -> Result<ApprovalDecidedResult, (ContractErrorCategory, String)> {
        match self
            .send_command(CommandPayload::ApprovalDecide(ApprovalDecideParams {
                session_id: session_id.to_owned(),
                approval_id: approval_id.to_owned(),
                decision,
            }))
            .await
        {
            Ok(CommandResponse::ApprovalDecide(res)) => Ok(res),
            Ok(other) => panic!("预期 ApprovalDecide 响应，实际：{other:?}"),
            Err(err) => Err(err),
        }
    }

    pub async fn blob_lease_release(
        &mut self,
        blob_id: &str,
    ) -> Result<EmptyCommandAck, (ContractErrorCategory, String)> {
        match self
            .send_command(CommandPayload::BlobLeaseRelease(BlobLeaseReleaseParams {
                blob_id: blob_id.to_owned(),
            }))
            .await
        {
            Ok(CommandResponse::BlobLeaseRelease(ack)) => Ok(ack),
            Ok(other) => panic!("预期 BlobLeaseRelease 响应，实际：{other:?}"),
            Err(err) => Err(err),
        }
    }

    pub async fn subscribe_cursor(
        &mut self,
        subscription_id: &str,
        stream_id: &str,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Option<ServerFrame> {
        self.send_raw(ClientFrame::Subscribe {
            subscription_id: subscription_id.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: stream_id.to_owned(),
                resume_cursor,
            },
        })
        .await;

        // 若触发了立即响应（如 StreamReset / StreamLagged / SubscriptionRejected），则在短窗口内返回该首帧；否则静默挂入实时流并返回 None。
        tokio::time::timeout(Duration::from_millis(80), self.rx.recv())
            .await
            .ok()
            .flatten()
    }

    pub async fn subscribe_watch(
        &mut self,
        subscription_id: &str,
        topic: WatchTopic,
    ) -> Option<ServerFrame> {
        self.send_raw(ClientFrame::Subscribe {
            subscription_id: subscription_id.to_owned(),
            target: SubscriptionTarget::Watch { topic },
        })
        .await;
        self.next_frame(Duration::from_secs(2)).await
    }

    pub async fn next_frame(&mut self, timeout: Duration) -> Option<ServerFrame> {
        if let Some(frame) = self.buffered.pop_front() {
            return Some(frame);
        }
        tokio::time::timeout(timeout, self.rx.recv())
            .await
            .ok()
            .flatten()
    }
}

/// 递归扫描目录下所有常规文件并检查是否出现任意违禁明文子串。
pub fn assert_dir_zero_secret_occurrences(dir: &Path, forbidden_secrets: &[&str]) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let bytes = fs::read(&path).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes);
                for secret in forbidden_secrets {
                    assert!(
                        !text.contains(secret),
                        "文件 {} 中发现未脱敏违禁秘文 '{}'",
                        path.display(),
                        secret
                    );
                }
            }
        }
    }
}
