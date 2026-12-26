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

/// 枚举当前操作系统存活进程 ID（Windows 排除受管控制台伴生 `conhost.exe`，Unix 排除僵尸进程）。
///
/// Windows 下直接走平台原生 `EnumProcesses` + `QueryFullProcessImageNameW`，避免测试多线程并发时
/// 拉起大量 `powershell.exe` / WMI 查询触发超时。
#[cfg(windows)]
pub fn live_os_process_ids() -> Result<Vec<u32>, String> {
    // Windows 下使用 `CREATE_NO_WINDOW` 拉起受管控制台子进程时，内核会在同一 Job Object 中
    // 自动伴生系统控制台宿主 `conhost.exe`；测试层枚举受管业务进程需排除该辅助进程，
    // 进程树回收完整性仍由 `ManagedProcessGroup` 内部 Job 计数归零来保证。
    let rows = auriga_platform::process::test_windows_processes(&[])
        .map_err(|err| format!("系统进程枚举失败：{err}"))?;
    let mut pids = Vec::with_capacity(rows.len());
    for (pid, _) in rows {
        let is_conhost = auriga_platform::ipc::resolve_peer_executable_path(pid)
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.eq_ignore_ascii_case("conhost.exe"))
            })
            .unwrap_or(false);
        if !is_conhost {
            pids.push(pid);
        }
    }
    if !pids.contains(&std::process::id()) {
        return Err("系统进程枚举没有包含当前进程".to_owned());
    }
    Ok(pids)
}

/// 枚举当前操作系统存活进程 ID（Unix 排除僵尸进程）。
#[cfg(unix)]
pub fn live_os_process_ids() -> Result<Vec<u32>, String> {
    use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

    let mut spec = ManagedProcessSpec::new(if Path::new("/bin/ps").is_file() {
        "/bin/ps"
    } else {
        "/usr/bin/ps"
    });
    spec.args = ["-ax", "-o", "pid=", "-o", "stat="].map(Into::into).into();
    spec.stdout = ProcessStdio::Piped;
    let deadline = Instant::now() + Duration::from_secs(5);
    let output = ManagedProcessRegistry::new()
        .spawn_for_capture(&spec)
        .map_err(|err| format!("启动系统进程枚举失败：{err:?}"))?
        .capture(
            deadline,
            Duration::from_millis(250),
            8 * 1024 * 1024,
            || false,
        )
        .map_err(|err| format!("系统进程枚举或回收未完成：{err:?}"))?;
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
    /// 仅用于确定性帧序反例测试：构造由受控 `ServerFrame` 通道驱动的客户端实例。
    #[must_use]
    pub fn from_server_frame_channel(rx: mpsc::Receiver<ServerFrame>) -> Self {
        let (tx, _unused_rx) = mpsc::channel(1);
        Self {
            tx,
            rx,
            buffered: VecDeque::new(),
            welcome_node_id: "test-local-node".to_owned(),
        }
    }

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

    /// 订阅 `CursorStream` 并按订阅标识确定性等待预期首帧（如 `StreamReset`、`StreamDelta`、
    /// `StreamLagged`、`SubscriptionRejected`、`SubscriptionClosed` 或 `Goodbye`），
    /// 期间到达的所有非匹配旁路帧按原始顺序保留在 `self.buffered` 中。
    pub async fn subscribe_cursor_expect_frame(
        &mut self,
        subscription_id: &str,
        stream_id: &str,
        resume_cursor: Option<StreamResumeCursor>,
        timeout: Duration,
    ) -> ServerFrame {
        self.send_raw(ClientFrame::Subscribe {
            subscription_id: subscription_id.to_owned(),
            target: SubscriptionTarget::CursorStream {
                stream_id: stream_id.to_owned(),
                resume_cursor,
            },
        })
        .await;

        if let Some(pos) = self
            .buffered
            .iter()
            .position(|frame| Self::matches_cursor_subscription_frame(frame, subscription_id))
            && let Some(frame) = self.buffered.remove(pos)
        {
            return frame;
        }

        let started = Instant::now();
        let deadline = started + timeout;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(
                !rem.is_zero(),
                "等待订阅 {subscription_id}（stream={stream_id}）首帧超时（timeout={timeout:?}, buffered_bypass={}）",
                self.buffered.len()
            );
            let frame = tokio::time::timeout(rem, self.rx.recv())
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "等待订阅 {subscription_id}（stream={stream_id}）首帧超时（elapsed={:?}, buffered_bypass={}）",
                        started.elapsed(),
                        self.buffered.len()
                    )
                })
                .expect("等待订阅首帧时连接已关闭");
            if Self::matches_cursor_subscription_frame(&frame, subscription_id) {
                return frame;
            }
            self.buffered.push_back(frame);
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
                if Self::matches_cursor_subscription_frame(&frame, subscription_id) {
                    return frame;
                }
                self.buffered.push_back(frame);
            }
        })
        .await
        .ok()
    }

    fn matches_cursor_subscription_frame(frame: &ServerFrame, subscription_id: &str) -> bool {
        match frame {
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
            } => id == subscription_id,
            ServerFrame::Goodbye { .. } => true,
            _ => false,
        }
    }

    /// 订阅 `CursorStream` 并直接经同连接 `Watch(HostStatus)` 屏障确定性确认服务端已完成订阅受理与执行体发布。
    ///
    /// 不再依赖固定 80ms 盲等窗口：借 `ingress` 按单连接 FIFO 顺序完整执行完 `handle_subscribe_frame`
    /// 后才受理下一帧的不变量，通过临时订阅并立即退订 `WatchTopic::HostStatus` 形成确定性同步屏障，
    /// 零驱动/存储/幂等/修订副作用。若目标订阅在屏障完成前产生了首帧（回放/重置/滞后/拒绝）则精确提取
    /// 返回 `Some(frame)`，正常静默订阅返回 `None`，所有其他旁路帧均按原始到达顺序保留在 `self.buffered`。
    pub async fn subscribe_cursor_confirmed(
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

        let seq = GLOBAL_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        let sync_id = format!("sync-sub-{}-{seq}", std::process::id());
        self.send_raw(ClientFrame::Subscribe {
            subscription_id: sync_id.clone(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::HostStatus,
            },
        })
        .await;

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "等待同步订阅 {sync_id} 首帧超时");
            let frame = tokio::time::timeout(rem, self.rx.recv())
                .await
                .expect("等待同步订阅首帧超时")
                .expect("等待同步订阅首帧时连接已关闭");
            match frame {
                ServerFrame::WatchUpdate {
                    subscription_id: id,
                    ..
                } if id == sync_id => break,
                ServerFrame::SubscriptionRejected {
                    subscription_id: id,
                    category,
                    message,
                } if id == sync_id => {
                    panic!("同步订阅 {sync_id} 被拒绝：{category:?} ({message})");
                }
                ServerFrame::Goodbye { reason } => {
                    return Some(ServerFrame::Goodbye { reason });
                }
                other => self.buffered.push_back(other),
            }
        }

        self.send_raw(ClientFrame::Unsubscribe {
            subscription_id: sync_id.clone(),
        })
        .await;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "等待退订同步订阅 {sync_id} 超时");
            let frame = tokio::time::timeout(rem, self.rx.recv())
                .await
                .expect("等待退订同步订阅超时")
                .expect("等待退订同步订阅时连接已关闭");
            match frame {
                ServerFrame::SubscriptionClosed {
                    subscription_id: id,
                    ..
                } if id == sync_id => break,
                ServerFrame::WatchUpdate {
                    subscription_id: id,
                    ..
                } if id == sync_id => {}
                ServerFrame::Goodbye { reason } => {
                    return Some(ServerFrame::Goodbye { reason });
                }
                other => self.buffered.push_back(other),
            }
        }

        if let Some(pos) = self
            .buffered
            .iter()
            .position(|frame| Self::matches_cursor_subscription_frame(frame, subscription_id))
        {
            return self.buffered.remove(pos);
        }
        None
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

/// `mock_codex_app_server` 线缆日志中的已知合法诊断记录分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockCodexDiagnosticRecord {
    /// 退订线程诊断：`UNSUBSCRIBED=<thread_id>`。
    Unsubscribed(String),
    /// 推理力度观测诊断：`OBSERVED_EFFORT=<effort>`。
    ObservedEffort(String),
    /// 建线程配置观测诊断：`OBSERVED_THREAD_START_CONFIG=<json-object>`。
    ObservedThreadStartConfig(serde_json::Value),
    /// 回合配置观测诊断：`OBSERVED_TURN_CONFIG=<json-object>`。
    ObservedTurnConfig(serde_json::Value),
}

/// 严格逐行解析后的 `mock_codex_app_server` 线缆日志结果。
#[derive(Debug, Clone)]
pub struct ParsedMockCodexWireLog {
    /// 合法 JSON-RPC 对象协议帧。
    pub protocol_frames: Vec<serde_json::Value>,
    /// 合法且经格式校验的模拟驱动诊断记录。
    pub diagnostics: Vec<MockCodexDiagnosticRecord>,
    /// 输入总行数（严格满足 `protocol_frames.len() + diagnostics.len() == total_lines`）。
    pub total_lines: usize,
}

fn parse_diag_json_object(
    raw: &str,
    prefix: &str,
    source_label: &str,
    line_no: usize,
) -> Result<serde_json::Value, String> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        format!(
            "{source_label} 第 {line_no} 行诊断记录 {prefix} JSON 解析失败：{err}；原始行={raw:?}"
        )
    })?;
    if !val.is_object() {
        return Err(format!(
            "{source_label} 第 {line_no} 行诊断记录 {prefix} 必须为 JSON 对象；原始行={raw:?}"
        ));
    }
    Ok(val)
}

fn validate_diag_token(
    token: &str,
    prefix: &str,
    source_label: &str,
    line_no: usize,
) -> Result<String, String> {
    if token.is_empty()
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '{' || ch == '}')
    {
        return Err(format!(
            "{source_label} 第 {line_no} 行诊断记录 {prefix} 值非法或存在粘行：{token:?}"
        ));
    }
    Ok(token.to_owned())
}

/// 严格逐行解析 `mock_codex_app_server` 线缆日志（不跳过任何行）。
///
/// 明确区分协议 JSON 对象记录与 4 类已知合法诊断记录（`UNSUBSCRIBED=`、
/// `OBSERVED_EFFORT=`、`OBSERVED_THREAD_START_CONFIG=`、`OBSERVED_TURN_CONFIG=`）；
/// 严格拒绝空行、`ERROR_*` 协议错误标志、坏前缀、未知记录、非对象 JSON 及任何 JSON 粘行。
///
/// # Errors
///
/// 当日志包含任意非法空行、损坏前缀、错误标志、未知记录或 JSON 粘行时返回带行号的错误描述。
pub fn parse_mock_codex_wire_log_strict(
    raw: &str,
    source_label: &str,
) -> Result<ParsedMockCodexWireLog, String> {
    let mut protocol_frames = Vec::new();
    let mut diagnostics = Vec::new();
    let mut total_lines = 0usize;

    for (idx, raw_line) in raw.lines().enumerate() {
        total_lines += 1;
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() || line.trim().is_empty() {
            return Err(format!("{source_label} 第 {line_no} 行为非法空行"));
        }
        if line != line.trim() {
            return Err(format!(
                "{source_label} 第 {line_no} 行存在异常首尾空白或格式损坏：{line:?}"
            ));
        }

        if line.starts_with('{') {
            let val: serde_json::Value = serde_json::from_str(line).map_err(|err| {
                format!("{source_label} 第 {line_no} 行协议 JSON 解析失败：{err}；原始行={line:?}")
            })?;
            if !val.is_object() {
                return Err(format!(
                    "{source_label} 第 {line_no} 行协议记录必须为 JSON 对象；原始行={line:?}"
                ));
            }
            protocol_frames.push(val);
            continue;
        }

        if line == "ERROR" || line.starts_with("ERROR_") || line.starts_with("ERROR:") {
            return Err(format!(
                "{source_label} 第 {line_no} 行检测到模拟驱动协议错误标志：{line:?}"
            ));
        }

        if let Some(tid) = line.strip_prefix("UNSUBSCRIBED=") {
            diagnostics.push(MockCodexDiagnosticRecord::Unsubscribed(
                validate_diag_token(tid, "UNSUBSCRIBED=", source_label, line_no)?,
            ));
        } else if let Some(effort) = line.strip_prefix("OBSERVED_EFFORT=") {
            diagnostics.push(MockCodexDiagnosticRecord::ObservedEffort(
                validate_diag_token(effort, "OBSERVED_EFFORT=", source_label, line_no)?,
            ));
        } else if let Some(json_body) = line.strip_prefix("OBSERVED_THREAD_START_CONFIG=") {
            diagnostics.push(MockCodexDiagnosticRecord::ObservedThreadStartConfig(
                parse_diag_json_object(
                    json_body,
                    "OBSERVED_THREAD_START_CONFIG=",
                    source_label,
                    line_no,
                )?,
            ));
        } else if let Some(json_body) = line.strip_prefix("OBSERVED_TURN_CONFIG=") {
            diagnostics.push(MockCodexDiagnosticRecord::ObservedTurnConfig(
                parse_diag_json_object(json_body, "OBSERVED_TURN_CONFIG=", source_label, line_no)?,
            ));
        } else {
            return Err(format!(
                "{source_label} 第 {line_no} 行包含未知或损坏的线缆记录：{line:?}"
            ));
        }
    }

    assert_eq!(
        protocol_frames.len() + diagnostics.len(),
        total_lines,
        "{source_label} 严格解析计数不变量被破坏"
    );
    Ok(ParsedMockCodexWireLog {
        protocol_frames,
        diagnostics,
        total_lines,
    })
}

/// 仅用于测试进程的哑占位订阅器，防止 `tracing-core` 0.1.36 在进程内仅有单个线程局部
/// `Dispatch` 存活时将 `Dispatchers::has_just_one` 置为 `true` 并退回查询当前线程
/// `dispatcher::get_default()`，从而避免并发无订阅测试线程把共享 callsite 兴趣缓存污染为
/// `Interest::never()`。该占位器不安装为全局订阅器，不记录任何事件，且将 `max_level_hint`
/// 固定为 `OFF`，不抬高全局过滤级别，也不遮盖实例间日志隔离。
struct MultiDispatcherAnchor;

impl tracing::Subscriber for MultiDispatcherAnchor {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        false
    }

    fn register_callsite(
        &self,
        _: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::never()
    }

    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::OFF)
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, _: &tracing::Event<'_>) {}

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn ensure_multi_dispatcher_callsite_registry() {
    static ANCHORS: std::sync::OnceLock<[tracing::Dispatch; 2]> = std::sync::OnceLock::new();
    let _ = ANCHORS.get_or_init(|| {
        [
            tracing::Dispatch::new(MultiDispatcherAnchor),
            tracing::Dispatch::new(MultiDispatcherAnchor),
        ]
    });
}

/// 单宿主实例独占的线程局部脱敏轮转日志订阅器夹具（禁止以全局订阅遮盖隔离）。
pub struct ScopedTestLogger {
    writer: auriga_node::test_support::logging::RotatingLogWriter,
    dispatch: tracing::Dispatch,
}

impl ScopedTestLogger {
    /// 为指定日志目录创建唯一独立的写入器与线程局部 `Dispatch`，并保持多订阅器 callsite 注册路径生效。
    #[must_use]
    pub fn for_dir(log_dir: &Path) -> Self {
        ensure_multi_dispatcher_callsite_registry();
        let writer = auriga_node::test_support::logging::RotatingLogWriter::new(
            auriga_node::test_support::logging::RotatingLogConfig::for_dir(log_dir),
            false,
        );
        let subscriber = tracing_subscriber::fmt()
            .with_writer(writer.clone())
            .with_ansi(false)
            .finish();
        let dispatch = tracing::Dispatch::new(subscriber);
        Self { writer, dispatch }
    }

    /// 在当前线程激活该实例专属日志订阅器；守卫离开作用域后自动恢复先前订阅器。
    #[must_use]
    pub fn enter(&self) -> tracing::dispatcher::DefaultGuard {
        tracing::dispatcher::set_default(&self.dispatch)
    }

    /// 刷新并关闭写入器句柄，禁用后续迟到写入，确保断言前已落盘且不混入其他实例事件。
    pub fn close_and_disable(&self) {
        self.writer.close_and_disable();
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
