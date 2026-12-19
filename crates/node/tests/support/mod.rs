//! 仅集成测试编译的进程内协议客户端、模拟 ACP 二进制解析与临时环境夹具。

#![allow(dead_code)]

pub mod process_identity;

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auriga_node::test_support::HeadlessHost;
use auriga_node::test_support::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use auriga_node::test_support::{
    ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, PairedDevice, PairedDeviceKind,
};
use auriga_protocol::{
    AccessScope, ApprovalDecideParams, ApprovalDecidedResult, BlobLeaseReleaseParams, ClientFrame,
    ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
    DeviceAssertion, EmptyCommandAck, HelloFrame, PermissionDecisionInput, ServerFrame,
    StreamResumeCursor, SubscriptionTarget, WatchTopic,
    codec::{encode_frame_bytes, read_frame},
};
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
    fn fresh_path(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "auriga-node-{prefix}-{}-{nanos}-{seq}",
            std::process::id()
        ))
    }

    #[must_use]
    pub fn new_private(prefix: &str) -> Self {
        let path = Self::fresh_path(prefix);
        let mut builder = fs::DirBuilder::new();
        builder.recursive(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        // 只有排他创建成功后才交给自动删除的夹具，不接管碰巧存在的目录。
        builder.create(&path).expect("create new private root");
        Self { path }
    }

    #[must_use]
    pub fn new(prefix: &str) -> Self {
        let dir = Self::fresh_path(prefix);
        let _ = fs::create_dir_all(&dir);
        Self { path: dir }
    }

    #[must_use]
    pub fn sub(&self, name: &str) -> PathBuf {
        assert!(!self.path.as_os_str().is_empty(), "临时目录已移交");
        self.path.join(name)
    }

    /// 子进程退出尚未确认时交还路径并停用自动删除，调用者此后不能再使用本夹具。
    pub fn preserve(&mut self) -> PathBuf {
        std::mem::take(&mut self.path)
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// 定位与当前测试二进制同构编译的 `mock_acp_harness` 纯净 stdio 可执行文件。
#[must_use]
pub fn find_mock_acp_exe() -> PathBuf {
    find_mock_exe("mock_acp_harness-")
}

#[must_use]
pub fn find_mock_codex_exe() -> PathBuf {
    find_mock_exe("mock_codex_app_server-")
}

fn find_mock_exe(prefix: &str) -> PathBuf {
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
        if !name_str.starts_with(prefix) {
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

    best.map_or_else(
        || panic!("未找到 {prefix} 测试程序，请用 cargo test -p auriga-node 构建夹具"),
        |(_, path)| path,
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
            ..HarnessCommandSpec::default()
        },
    );
    cfg
}

pub fn live_os_process_ids() -> Result<Vec<u32>, String> {
    use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    // Windows 下使用 `CREATE_NO_WINDOW` 拉起受管控制台子进程时，内核会在同一 Job Object 中
    // 自动伴生系统控制台宿主 `conhost.exe`；测试层枚举受管业务进程需排除该辅助进程，
    // 进程树回收完整性仍由 `ManagedProcessGroup` 内部 Job 计数归零来保证。
    #[cfg(windows)]
    let mut spec = {
        let windows = std::env::var_os("SystemRoot").ok_or("缺少 Windows 系统目录")?;
        let program =
            PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut spec = ManagedProcessSpec::new(program);
        spec.args = [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance -ClassName Win32_Process -Property ProcessId,Name -ErrorAction Stop | Where-Object { $_.Name -ne 'conhost.exe' } | ForEach-Object { $_.ProcessId }",
        ].map(Into::into).into();
        spec
    };
    #[cfg(unix)]
    let mut spec = {
        let mut spec = ManagedProcessSpec::new(if Path::new("/bin/ps").is_file() {
            "/bin/ps"
        } else {
            "/usr/bin/ps"
        });
        spec.args = ["-ax", "-o", "pid=", "-o", "stat="].map(Into::into).into();
        spec
    };
    spec.stdout = ProcessStdio::Piped;
    let deadline = Instant::now() + Duration::from_secs(5);
    let output = ManagedProcessRegistry::new()
        .spawn_for_capture(&spec)
        .map_err(|_| "启动系统进程枚举失败")?
        .capture(
            deadline,
            Duration::from_millis(250),
            8 * 1024 * 1024,
            || false,
        )
        .map_err(|_| "系统进程枚举或回收未完成")?;
    if output.exit_code != 0 {
        return Err(format!("系统进程枚举失败：{}", output.exit_code));
    }
    let stdout = std::str::from_utf8(&output.stdout).map_err(|_| "进程枚举输出编码无效")?;
    let mut pids = Vec::new();
    for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.split_ascii_whitespace();
        let pid = fields
            .next()
            .and_then(|value| value.parse::<u32>().ok())
            .ok_or("进程枚举输出缺少有效 PID")?;
        #[cfg(unix)]
        if fields
            .next()
            .ok_or("进程枚举输出缺少进程状态")?
            .starts_with('Z')
        {
            continue;
        }
        pids.push(pid);
    }
    if !pids.contains(&std::process::id()) {
        return Err("系统进程枚举没有包含当前进程".to_owned());
    }
    Ok(pids)
}

/// 观测结果与回收结果分别返回。关闭前保存受管树的 OS 进程身份，停机完成后检查实际存活状态。
pub async fn observe_acp_and_shutdown<T>(
    host: &HeadlessHost,
    observation: impl Future<Output = T>,
) -> (T, Result<usize, String>) {
    let observation = observation.await;
    let managed_pids = live_os_process_ids().map(|mut pids| {
        pids.retain(|&pid| host.process_registry().is_pid_managed(pid));
        pids
    });
    host.shutdown().await;
    let live_after_shutdown = live_os_process_ids();
    let cleanup = managed_pids.and_then(|managed| {
        let live = live_after_shutdown?;
        let surviving: Vec<_> = managed.iter().filter(|pid| live.contains(pid)).collect();
        if !surviving.is_empty() {
            return Err(format!("停机后仍有受管进程存活：{surviving:?}"));
        }
        if managed.len() < 2 {
            return Err("停机前未观测到 ACP 适配器及其子进程".to_owned());
        }
        Ok(managed.len())
    });
    (observation, cleanup)
}

/// 仅测试编译的进程内协议客户端（支持本机 Owner 通道及预授权多客户端通道，经线缆编解码校验）。
pub struct InProcessProtocolClient {
    tx: mpsc::Sender<ClientFrame>,
    rx: mpsc::Receiver<ServerFrame>,
    buffered: VecDeque<ServerFrame>,
    pub welcome_node_id: String,
}

impl InProcessProtocolClient {
    /// 仅关闭发送端，保留对端的通道结束证据。
    pub fn finish_sending(self) -> mpsc::Receiver<ServerFrame> {
        drop(self.tx);
        self.rx
    }

    /// 经由 `HeadlessHost` 开启进程内通道并完成真实 `Hello(LocalWorkbench)` → `Welcome(LocalOwner)` 握手。
    pub async fn connect_local_owner(host: &HeadlessHost) -> Self {
        tokio::time::timeout(Duration::from_secs(5), Self::try_connect_local_owner(host))
            .await
            .expect("welcome timeout")
            .expect("LocalOwner handshake")
    }

    pub async fn try_connect_local_owner(host: &HeadlessHost) -> Result<Self, &'static str> {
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
        tokio::time::timeout(
            Duration::from_secs(5),
            Self::handshake_channel(tx, rx, client_kind, expected_scope),
        )
        .await
        .expect("welcome timeout")
        .expect("pre-authorized handshake")
    }

    async fn handshake_channel(
        tx: mpsc::Sender<ClientFrame>,
        rx: mpsc::Receiver<ServerFrame>,
        client_kind: ClientKind,
        expected_scope: AccessScope,
    ) -> Result<Self, &'static str> {
        let mut client = Self {
            tx,
            rx,
            buffered: VecDeque::new(),
            welcome_node_id: String::new(),
        };
        client
            .try_send_raw(ClientFrame::Hello {
                hello: HelloFrame::current(client_kind),
                device_assertion: None,
            })
            .await?;
        match client.recv_frame().await {
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == expected_scope => {
                client.welcome_node_id = welcome.node_id;
                Ok(client)
            }
            _ => Err("握手未返回具有预期权限的 Welcome 帧"),
        }
    }

    pub async fn send_raw(&self, frame: ClientFrame) {
        self.try_send_raw(frame).await.expect("send frame");
    }

    pub async fn try_send_raw(&self, frame: ClientFrame) -> Result<(), &'static str> {
        // 在内存投递前后校验真实长度前缀编解码契约。
        let encoded = encode_frame_bytes(&frame).map_err(|_| "ClientFrame 编码失败")?;
        let mut cursor = std::io::Cursor::new(encoded);
        let decoded = read_frame(&mut cursor).map_err(|_| "ClientFrame 解码失败")?;
        self.tx.send(decoded).await.map_err(|_| "发送通道已关闭")
    }

    pub async fn read_summary(&mut self, sid: &str) -> auriga_protocol::SessionSummary {
        let CommandResponse::SessionList(list) = self
            .send_command(CommandPayload::SessionList(
                auriga_protocol::SessionListParams::default(),
            ))
            .await
            .expect("session list")
        else {
            panic!("expected session list")
        };
        list.sessions
            .into_iter()
            .find(|row| row.session_id == sid)
            .expect("session summary")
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

        // 同一连接的旧订阅可能正在结束。共享一个观察窗口，旁路帧按到达顺序留给后续读取。
        tokio::time::timeout(Duration::from_millis(80), async {
            loop {
                let frame = self.rx.recv().await.expect("等待订阅首帧时连接已关闭");
                match &frame {
                    ServerFrame::StreamDelta {
                        subscription_id: id,
                        ..
                    }
                    | ServerFrame::StreamReset {
                        subscription_id: id,
                        ..
                    }
                    | ServerFrame::StreamLagged {
                        subscription_id: id,
                        ..
                    }
                    | ServerFrame::SubscriptionRejected {
                        subscription_id: id,
                        ..
                    }
                    | ServerFrame::SubscriptionClosed {
                        subscription_id: id,
                        ..
                    } if id == subscription_id => return frame,
                    ServerFrame::Goodbye { .. } => return frame,
                    _ => self.buffered.push_back(frame),
                }
            }
        })
        .await
        .ok()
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
        tokio::time::timeout(timeout, self.recv_frame())
            .await
            .ok()
            .flatten()
    }

    pub async fn recv_frame(&mut self) -> Option<ServerFrame> {
        if let Some(frame) = self.buffered.pop_front() {
            return Some(frame);
        }
        self.rx.recv().await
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
