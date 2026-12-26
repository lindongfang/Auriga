//! 仅供 Playwright 及集成测试启动的真实宿主测试桥（`bridgeContractVersion = 2`）。
//!
//! 无监听端口，使用受控模拟驱动，严格经由真实 `Hello` 握手、`TrustGate` 授权与 `SessionActor` 串行定序，
//! 同时保持既有单连接协议向后兼容并支持同一 `HeadlessHost` 下多活独立授权通道与认领前后故障屏障。
mod support;

use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::{
    BlobReadOutcome, ConnectionGrant, ControlStore, DeviceSignatureVerifier, HeadlessHost,
    HeadlessHostConfig, LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind,
    blob_file_path,
    harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig},
    login_env::LoginEnvProvider,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_protocol::codec::{encode_frame_bytes, read_frame};
use auriga_protocol::{
    AccessScope, ClientFrame, ClientKind, ContractErrorCategory, DeviceAssertion, HelloFrame,
    ServerFrame, WelcomeFrame,
};
use base64::Engine as _;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use support::TempTestDir;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const BRIDGE_CONTRACT_VERSION: u32 = 2;
const DEFAULT_CHANNEL: &str = "default";
const BRIDGE_TEST_JWS: &str = "bridge-test-jws";
const CODEX_NATIVE_PREFIX: &str = "codex-thread:";

fn emit(value: &Value) {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value).expect("encode");
    writeln!(&mut out).expect("output");
    out.flush().expect("flush");
}

fn category_snake(cat: ContractErrorCategory) -> String {
    serde_json::to_value(cat)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{cat:?}").to_ascii_lowercase())
}

fn attach_optional_meta(
    mut obj: Map<String, Value>,
    channel: Option<&str>,
    request_id: Option<&str>,
) -> Value {
    if let Some(ch) = channel {
        obj.insert("channel".to_owned(), json!(ch));
    }
    if let Some(rid) = request_id {
        obj.insert("requestId".to_owned(), json!(rid));
    }
    Value::Object(obj)
}

struct BridgeAcceptTestJws;
impl DeviceSignatureVerifier for BridgeAcceptTestJws {
    fn verify(&self, _public_key_spki_der: &[u8], assertion: &DeviceAssertion) -> bool {
        assertion.compact_jws == BRIDGE_TEST_JWS
    }
}

#[derive(Clone, Debug)]
enum ChannelRole {
    LocalOwner,
    LocalAdmin,
    RemoteClient {
        device_id: String,
    },
    RemoteNotifier {
        device_id: String,
        notifier_scope_id: u64,
    },
}

impl ChannelRole {
    const fn role_name(&self) -> &'static str {
        match self {
            Self::LocalOwner => "local_owner",
            Self::LocalAdmin => "local_admin",
            Self::RemoteClient { .. } => "remote_client",
            Self::RemoteNotifier { .. } => "remote_notifier",
        }
    }

    const fn default_client_kind(&self) -> ClientKind {
        match self {
            Self::LocalOwner => ClientKind::LocalWorkbench,
            Self::LocalAdmin => ClientKind::LocalAdminCli,
            Self::RemoteClient { .. } => ClientKind::RemoteSessionClient,
            Self::RemoteNotifier { .. } => ClientKind::RemoteNotifierRelay,
        }
    }

    const fn expected_scope(&self) -> AccessScope {
        match self {
            Self::LocalOwner => AccessScope::LocalOwner,
            Self::LocalAdmin => AccessScope::LocalAdmin,
            Self::RemoteClient { .. } => AccessScope::RemoteClient,
            Self::RemoteNotifier { .. } => AccessScope::RemoteNotifier,
        }
    }

    fn device_id(&self) -> Option<&str> {
        match self {
            Self::RemoteClient { device_id } | Self::RemoteNotifier { device_id, .. } => {
                Some(device_id.as_str())
            }
            Self::LocalOwner | Self::LocalAdmin => None,
        }
    }

    fn client_id(&self) -> String {
        match self {
            Self::LocalOwner => "local:owner".to_owned(),
            Self::LocalAdmin => "local:admin".to_owned(),
            Self::RemoteClient { device_id } => format!("device:{device_id}"),
            Self::RemoteNotifier { device_id, .. } => format!("notifier:{device_id}"),
        }
    }

    /// 经由真实 `TrustGate` 核验签发与该角色身份一致的 `ConnectionGrant`。
    fn mint_grant(
        &self,
        host: &HeadlessHost,
        hello: &HelloFrame,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        match self {
            Self::LocalOwner => host
                .trust_gate()
                .admit_local(hello, &LocalPeerEvidence::InProcessChannel),
            Self::LocalAdmin => {
                let raw_uid = auriga_platform::ipc::current_os_user_id()
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                let uid = OsUserId::new(raw_uid).ok_or(ContractErrorCategory::Unauthorized)?;
                host.trust_gate()
                    .admit_local(hello, &LocalPeerEvidence::OsPeerCredential(uid))
            }
            Self::RemoteClient { device_id } | Self::RemoteNotifier { device_id, .. } => {
                host.trust_gate().admit_remote(
                    hello,
                    &DeviceAssertion {
                        device_id: device_id.clone(),
                        compact_jws: BRIDGE_TEST_JWS.to_owned(),
                    },
                )
            }
        }
    }

    /// 经本机 Owner 管理员令牌在 `TrustGate` 中批准对应远程设备配对。
    fn ensure_paired(&self, host: &HeadlessHost) -> Result<(), ContractErrorCategory> {
        let paired = match self {
            Self::LocalOwner | Self::LocalAdmin => return Ok(()),
            Self::RemoteClient { device_id } => PairedDevice {
                device_id: device_id.clone(),
                kind: PairedDeviceKind::Client,
                public_key: vec![1, 2, 3, 4],
            },
            Self::RemoteNotifier {
                device_id,
                notifier_scope_id,
            } => PairedDevice {
                device_id: device_id.clone(),
                kind: PairedDeviceKind::Notifier {
                    notifier_scope_id: *notifier_scope_id,
                },
                public_key: vec![1, 2, 3, 4],
            },
        };
        let owner_grant = host.trust_gate().admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )?;
        let admin_tok = owner_grant
            .admin_token()
            .ok_or(ContractErrorCategory::Unauthorized)?;
        host.trust_gate().approve_pairing(admin_tok, paired)
    }
}

struct ActiveChannel {
    role: ChannelRole,
    legacy: bool,
    tx: mpsc::Sender<ClientFrame>,
    client_closing: Arc<AtomicBool>,
    reader_task: JoinHandle<()>,
}

struct BridgeState {
    host: HeadlessHost,
    gate_dir: PathBuf,
    channels: HashMap<String, ActiveChannel>,
    known_roles: HashMap<String, ChannelRole>,
    peer_closed_tx: mpsc::UnboundedSender<String>,
}

impl BridgeState {
    fn new(
        host: HeadlessHost,
        gate_dir: PathBuf,
        peer_closed_tx: mpsc::UnboundedSender<String>,
    ) -> Self {
        Self {
            host,
            gate_dir,
            channels: HashMap::new(),
            known_roles: HashMap::new(),
            peer_closed_tx,
        }
    }

    /// 为旁路操作（`stage_blob` / `read_blob`）解析目标通道并走真实 `TrustGate` 核验。
    fn mint_grant_for_sideband(
        &self,
        channel_opt: Option<&str>,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        let role = match channel_opt {
            Some(ch) => {
                if let Some(active) = self.channels.get(ch) {
                    active.role.clone()
                } else if let Some(prev) = self.known_roles.get(ch) {
                    // 远程设备若已被撤销，让 TrustGate 真实返回 Unauthorized；其他已关闭通道拒绝操作。
                    if prev.device_id().is_some() {
                        prev.clone()
                    } else {
                        return Err(ContractErrorCategory::InvalidRequest);
                    }
                } else {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
            }
            None => self
                .channels
                .get(DEFAULT_CHANNEL)
                .map_or(ChannelRole::LocalOwner, |active| active.role.clone()),
        };
        let hello = HelloFrame::current(role.default_client_kind());
        role.mint_grant(&self.host, &hello)
    }

    async fn open_channel_inner(
        &mut self,
        name: String,
        role: ChannelRole,
        legacy: bool,
        auto_pair: bool,
        hello_kind: ClientKind,
        features: Vec<String>,
    ) -> Result<WelcomeFrame, (ContractErrorCategory, String)> {
        if self.channels.contains_key(&name) {
            return Err((
                ContractErrorCategory::InvalidRequest,
                format!("channel already active: {name}"),
            ));
        }
        if auto_pair {
            role.ensure_paired(&self.host)
                .map_err(|cat| (cat, format!("approve_pairing failed: {cat:?}")))?;
        }
        let mut hello = HelloFrame::current(hello_kind);
        hello.features = features;

        let (tx, mut rx) = if matches!(role, ChannelRole::LocalOwner)
            && hello_kind == ClientKind::LocalWorkbench
        {
            let (tx, rx) = self.host.open_in_process_channel();
            tx.send(ClientFrame::Hello {
                hello,
                device_assertion: None,
            })
            .await
            .map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "send hello failed".to_owned(),
                )
            })?;
            (tx, rx)
        } else {
            let grant = role
                .mint_grant(&self.host, &hello)
                .map_err(|cat| (cat, format!("trust_gate admit rejected: {cat:?}")))?;
            let (tx, rx) = self.host.open_pre_authorized_channel(grant);
            tx.send(ClientFrame::Hello {
                hello,
                device_assertion: None,
            })
            .await
            .map_err(|_| {
                (
                    ContractErrorCategory::InternalUnavailable,
                    "send pre-authorized hello failed".to_owned(),
                )
            })?;
            (tx, rx)
        };

        let welcome = await_welcome(&mut rx, role.expected_scope()).await?;

        let client_closing = Arc::new(AtomicBool::new(false));
        let task_closing = Arc::clone(&client_closing);
        let peer_closed_tx = self.peer_closed_tx.clone();
        let ch_name = name.clone();
        let reader_task = tokio::spawn(async move {
            while let Some(frame) = rx.recv().await {
                emit_server_frame(&ch_name, legacy, &frame);
            }
            if !task_closing.load(Ordering::Acquire) {
                let _ = peer_closed_tx.send(ch_name);
            }
        });

        self.known_roles.insert(name.clone(), role.clone());
        self.channels.insert(
            name,
            ActiveChannel {
                role,
                legacy,
                tx,
                client_closing,
                reader_task,
            },
        );
        Ok(welcome)
    }

    async fn close_channel_inner(&mut self, name: &str) -> Option<bool> {
        let active = self.channels.remove(name)?;
        active.client_closing.store(true, Ordering::Release);
        drop(active.tx);
        let _ = active.reader_task.await;
        if active.legacy {
            if let Some(store) = self.host.transcript_store() {
                store.set_block_writer_for_test(false);
            }
            self.host.set_history_delivery_hook(None);
        }
        Some(active.legacy)
    }

    async fn close_all_channels(&mut self) {
        let names: Vec<String> = self.channels.keys().cloned().collect();
        for name in names {
            let _ = self.close_channel_inner(&name).await;
        }
    }

    fn clear_claim_barriers(&self, only_id: Option<&str>, abort_all_waits: bool) -> usize {
        let dir = self.gate_dir.join("claim-barriers");
        if abort_all_waits {
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(dir.join("__abort_all__"), b"abort");
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            return 0;
        };
        let mut cleared = 0usize;
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if fname == "__abort_all__" {
                continue;
            }
            if let Some(target_id) = only_id {
                let rule_name = format!("{target_id}.json");
                let hit_name = format!("{target_id}.hit");
                if fname == rule_name {
                    let _ = fs::remove_file(&path);
                    let _ = fs::write(dir.join(format!("{target_id}.release")), b"clear");
                    cleared += 1;
                } else if fname == hit_name {
                    let _ = fs::remove_file(&path);
                }
            } else if let Some(stem) = fname.strip_suffix(".json") {
                let _ = fs::remove_file(&path);
                let _ = fs::write(dir.join(format!("{stem}.release")), b"clear");
                cleared += 1;
            } else if Path::new(fname)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("hit") || e.eq_ignore_ascii_case("tmp"))
            {
                let _ = fs::remove_file(&path);
            }
        }
        cleared
    }
}

async fn await_welcome(
    rx: &mut mpsc::Receiver<ServerFrame>,
    expected_scope: AccessScope,
) -> Result<WelcomeFrame, (ContractErrorCategory, String)> {
    let welcome = match tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
        Ok(Some(ServerFrame::Welcome { welcome })) => welcome,
        Ok(Some(ServerFrame::Goodbye { reason, .. })) => {
            return Err((
                ContractErrorCategory::Unauthorized,
                format!("handshake goodbye ({reason:?})"),
            ));
        }
        Ok(Some(other)) => {
            return Err((
                ContractErrorCategory::InternalUnavailable,
                format!("unexpected handshake frame: {other:?}"),
            ));
        }
        Ok(None) => {
            return Err((
                ContractErrorCategory::Unauthorized,
                "channel closed during handshake".to_owned(),
            ));
        }
        Err(_) => {
            return Err((
                ContractErrorCategory::InternalUnavailable,
                "handshake welcome timeout".to_owned(),
            ));
        }
    };
    if welcome.granted_scope != expected_scope {
        return Err((
            ContractErrorCategory::Unauthorized,
            format!(
                "scope mismatch: expected {expected_scope:?}, got {:?}",
                welcome.granted_scope
            ),
        ));
    }
    Ok(welcome)
}

fn emit_server_frame(channel: &str, legacy: bool, frame: &ServerFrame) {
    let Ok(encoded) = encode_frame_bytes(frame) else {
        // 尺寸不合规时只报告类型与长度，保持宿主可清理，绝不绕过编码直送。
        let val = json!(frame);
        let kind = val["type"].as_str().unwrap_or("unknown");
        let bytes = serde_json::to_vec(frame).expect("size").len();
        if legacy {
            emit(&json!({"wireFailure": {"kind": kind, "bytes": bytes}}));
        } else {
            emit(&json!({
                "channelWireFailure": {"channel": channel, "kind": kind, "bytes": bytes}
            }));
        }
        return;
    };
    let decoded: ServerFrame = read_frame(&mut io::Cursor::new(encoded)).expect("server codec");
    if legacy {
        emit(&json!({"frame": decoded}));
    } else {
        emit(&json!({"channelFrame": {"channel": channel, "frame": decoded}}));
    }
}

fn start_host(tmp: &TempTestDir) -> HeadlessHost {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("config");
    cfg.bind_local_ipc = false;
    cfg.keyvault_prefer_hardware = false;
    cfg.allow_linux_keyfile_fallback = true;
    cfg.keyvault_isolated_namespace = Some(format!("browser-{}", std::process::id()));
    cfg.trusted_desktop_executables = Some(vec![]);
    cfg.login_env_provider = Some(Arc::new(LoginEnvProvider::ready(
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
    )));
    cfg.harness_registry = HarnessRegistryConfig::new();
    let driver = support::find_mock_codex_exe();
    let expected_driver = PathBuf::from(std::env::var_os("AURIGA_BROWSER_DRIVER").expect("driver"));
    assert_eq!(
        fs::canonicalize(&driver).expect("canonicalize driver"),
        fs::canonicalize(&expected_driver).expect("canonicalize AURIGA_BROWSER_DRIVER")
    );
    cfg.harness_registry.register(
        "codex",
        HarnessCommandSpec {
            program: driver,
            env_overrides: BTreeMap::from([
                ("AURIGA_HOST_TEST_MOCK_CODEX".into(), "1".into()),
                ("AURIGA_MOCK_CODEX_MODE".into(), "browser_transcript".into()),
                (
                    "AURIGA_BROWSER_GATE".into(),
                    tmp.sub("gate").to_string_lossy().into_owned(),
                ),
            ]),
            ..HarnessCommandSpec::default()
        },
    );
    HeadlessHost::start_with_device_verifier(cfg, Box::new(BridgeAcceptTestJws)).expect("host")
}

fn install_observers() {
    auriga_node::test_support::CANDIDATE_OBSERVER
        .set(|id, seq, bytes| {
            use sha2::{Digest, Sha256};
            let key = format!("{:x}", Sha256::digest(id.as_bytes()));
            emit(&json!({"candidate": {"key": key, "seq": seq, "bytes": bytes}}));
        })
        .expect("one observer");
    auriga_node::test_support::snapshot::PENDING_OBSERVER
        .set(|| emit(&json!({"pending": true})))
        .expect("one observer");
}

fn pause_writer(host: &HeadlessHost, gate: PathBuf) {
    let store = host.transcript_store().expect("store");
    store.set_block_writer_for_test(true);
    let start = Instant::now();

    let attempts = std::sync::atomic::AtomicUsize::new(0);
    host.set_history_delivery_hook(Some(Arc::new(move || {
        let second = attempts.fetch_add(1, Ordering::Relaxed) == 1;
        emit(&json!({"attempt": start.elapsed().as_millis()}));
        // 首次 Pending 已退避，第二次读的是写入仍暂停时的旧水位。
        // 仅成功组延迟此次返回，等两个独立提交均完成后再允许第三次真实查询。
        if second && gate.join("ordered").exists() {
            while !gate.join("committed").exists() && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    })));
}

fn parse_client_kind(raw: &str) -> Option<ClientKind> {
    match raw {
        "local_workbench" => Some(ClientKind::LocalWorkbench),
        "local_admin_cli" => Some(ClientKind::LocalAdminCli),
        "remote_session_client" => Some(ClientKind::RemoteSessionClient),
        "remote_notifier_relay" => Some(ClientKind::RemoteNotifierRelay),
        _ => None,
    }
}

fn valid_barrier_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn strip_codex_prefix(raw: &str) -> String {
    raw.strip_prefix(CODEX_NATIVE_PREFIX)
        .unwrap_or(raw)
        .to_owned()
}

async fn handle_stage_blob(state: &BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("stage_blob json");
    let blob_id = req["blobId"].as_str().expect("blobId").to_owned();
    let media_type = req["mediaType"]
        .as_str()
        .unwrap_or("application/octet-stream")
        .to_owned();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(req["bytesB64"].as_str().expect("bytesB64"))
        .expect("decode bytesB64");
    let ttl_ms = req["expiresAtMs"].as_i64().unwrap_or(i64::MAX / 2);
    let channel = req["channel"].as_str();
    let request_id = req["requestId"].as_str();

    let res = match state.mint_grant_for_sideband(channel) {
        Ok(grant) => {
            state
                .host
                .stage_ephemeral_blob_for_grant(&grant, blob_id.clone(), media_type, bytes, ttl_ms)
                .await
        }
        Err(cat) => Err(cat),
    };
    let mut obj = Map::new();
    match res {
        Ok(info) => {
            obj.insert("stagedBlob".to_owned(), json!(info));
        }
        Err(cat) => {
            obj.insert("stagedBlobError".to_owned(), json!(format!("{cat:?}")));
            obj.insert("category".to_owned(), json!(category_snake(cat)));
            obj.insert("blobId".to_owned(), json!(blob_id));
        }
    }
    emit(&attach_optional_meta(obj, channel, request_id));
}

async fn handle_read_blob(state: &BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("read_blob json");
    let blob_id = req["blobId"].as_str().expect("blobId").to_owned();
    let range = req["range"].as_str().map(str::to_owned);
    let channel = req["channel"].as_str();
    let request_id = req["requestId"].as_str();

    let res = match state.mint_grant_for_sideband(channel) {
        Ok(grant) => {
            state
                .host
                .app()
                .read_blob_range(&grant, blob_id, range)
                .await
        }
        Err(cat) => Err(cat),
    };
    let body = match res {
        Ok(BlobReadOutcome::Found {
            status,
            content_type,
            content_range,
            body,
        }) => json!({
            "status": status,
            "contentType": content_type,
            "contentRange": content_range,
            "bytesB64": base64::engine::general_purpose::STANDARD.encode(body),
        }),
        Ok(BlobReadOutcome::NotFound) => json!({"status": 404}),
        Ok(BlobReadOutcome::InvalidId) => json!({"status": 400}),
        Ok(BlobReadOutcome::RangeNotSatisfiable { len, .. }) => {
            json!({"status": 416, "totalLen": len})
        }
        Ok(BlobReadOutcome::PayloadTooLarge { .. }) => json!({"status": 413}),
        Err(ContractErrorCategory::Unauthorized) => {
            json!({"status": 403, "category": "unauthorized"})
        }
        Err(ContractErrorCategory::InvalidRequest) => {
            json!({"status": 400, "category": "invalid_request"})
        }
        Err(cat) => json!({"status": 500, "category": category_snake(cat)}),
    };
    let mut obj = Map::new();
    obj.insert("blobRead".to_owned(), body);
    emit(&attach_optional_meta(obj, channel, request_id));
}

fn handle_inspect_blobs(host: &HeadlessHost, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("inspect_blobs json");
    let ids: Vec<String> = req["blobIds"]
        .as_array()
        .expect("blobIds")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let request_id = req["requestId"].as_str();
    let db = Connection::open_with_flags(
        &host.paths().transcript_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("open transcript.db readonly");
    let rows: Vec<Value> = ids
        .iter()
        .map(|id| inspect_single_blob(&db, &host.paths().blobs_dir, id))
        .collect();
    let mut obj = Map::new();
    obj.insert("blobInspection".to_owned(), Value::Array(rows));
    emit(&attach_optional_meta(obj, None, request_id));
}

fn inspect_single_blob(db: &Connection, blobs_dir: &Path, id: &str) -> Value {
    let ref_sessions: Vec<String> = db
        .prepare("SELECT root_session_id FROM session_blob_refs WHERE blob_id = ?1 ORDER BY root_session_id")
        .and_then(|mut stmt| {
            stmt.query_map([id], |r| r.get::<_, String>(0))
                .map(|rows| rows.filter_map(Result::ok).collect())
        })
        .unwrap_or_default();
    let pending_gc = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_blob_gc WHERE blob_id = ?1)",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        != 0;
    let disk_meta = blob_file_path(blobs_dir, id)
        .ok()
        .and_then(|p| fs::metadata(p).ok())
        .filter(fs::Metadata::is_file);
    let file_exists = disk_meta.is_some();
    let disk_bytes = disk_meta.map(|m| m.len());

    db.query_row(
        "SELECT is_ephemeral, root_session_id, owner_client_id, byte_len, expires_at_ms
         FROM blobs WHERE blob_id = ?1",
        [id],
        |r| {
            Ok(json!({
                "blobId": id,
                "existsInDb": true,
                "isEphemeral": r.get::<_, i64>(0)? != 0,
                "rootSessionId": r.get::<_, Option<String>>(1)?,
                "ownerClientId": r.get::<_, Option<String>>(2)?,
                "byteLen": r.get::<_, i64>(3)?,
                "expiresAtMs": r.get::<_, Option<i64>>(4)?,
                "refCount": ref_sessions.len(),
                "refSessionIds": ref_sessions,
                "pendingGc": pending_gc,
                "fileExists": file_exists,
                "diskBytes": disk_bytes,
            }))
        },
    )
    .unwrap_or_else(|_| {
        json!({
            "blobId": id,
            "existsInDb": false,
            "refCount": ref_sessions.len(),
            "refSessionIds": ref_sessions,
            "pendingGc": pending_gc,
            "fileExists": file_exists,
            "diskBytes": disk_bytes,
        })
    })
}

fn handle_inspect_session(host: &HeadlessHost, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("inspect_session json");
    let request_id = req["requestId"].as_str();
    let found = if let Some(sid) = req["sessionId"].as_str() {
        host.control_store().get_session(sid).ok().flatten()
    } else if let Some(nat) = req["nativeSessionId"].as_str() {
        let raw = strip_codex_prefix(nat);
        let prefixed = format!("{CODEX_NATIVE_PREFIX}{raw}");
        host.control_store()
            .list_sessions(true)
            .ok()
            .into_iter()
            .flatten()
            .find(|s| {
                s.native_session_id
                    .as_deref()
                    .is_some_and(|n| n == nat || n == raw || n == prefixed)
            })
    } else {
        None
    };

    let inspection = match found {
        Some(rec) => json!({
            "exists": true,
            "sessionId": rec.session_id,
            "nativeSessionId": rec.native_session_id,
            "harnessId": rec.harness_id,
            "archived": rec.archived,
        }),
        None => json!({
            "exists": false,
            "sessionId": req["sessionId"].as_str(),
            "nativeSessionId": req["nativeSessionId"].as_str(),
        }),
    };
    let mut obj = Map::new();
    obj.insert("sessionInspection".to_owned(), inspection);
    emit(&attach_optional_meta(obj, None, request_id));
}

fn parse_channel_role(req: &Value, channel: &str) -> Result<ChannelRole, String> {
    match req["role"].as_str().unwrap_or("") {
        "local_owner" => Ok(ChannelRole::LocalOwner),
        "local_admin" => Ok(ChannelRole::LocalAdmin),
        "remote_client" => Ok(ChannelRole::RemoteClient {
            device_id: req["deviceId"]
                .as_str()
                .map_or_else(|| format!("bridge-remote-client-{channel}"), str::to_owned),
        }),
        "remote_notifier" => Ok(ChannelRole::RemoteNotifier {
            device_id: req["deviceId"].as_str().map_or_else(
                || format!("bridge-remote-notifier-{channel}"),
                str::to_owned,
            ),
            notifier_scope_id: req["notifierScopeId"].as_u64().unwrap_or(1),
        }),
        other => Err(format!("unsupported role: {other}")),
    }
}

async fn handle_channel_open(state: &mut BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("channel_open json");
    let request_id = req["requestId"].as_str();
    let channel = req["channel"].as_str().unwrap_or("").trim().to_owned();
    let fail = |cat: ContractErrorCategory, msg: String| {
        let mut obj = Map::new();
        obj.insert(
            "channelOpenError".to_owned(),
            json!({
                "channel": channel,
                "category": category_snake(cat),
                "message": msg,
            }),
        );
        emit(&attach_optional_meta(obj, None, request_id));
    };

    if channel.is_empty() || channel == DEFAULT_CHANNEL {
        fail(
            ContractErrorCategory::InvalidRequest,
            "channel must be non-empty and not 'default'".to_owned(),
        );
        return;
    }

    let role = match parse_channel_role(&req, &channel) {
        Ok(role) => role,
        Err(msg) => {
            fail(ContractErrorCategory::InvalidRequest, msg);
            return;
        }
    };
    let auto_pair = req["autoPair"].as_bool().unwrap_or(true);
    let hello_kind = if let Some(raw) = req["helloClientKind"].as_str() {
        let Some(kind) = parse_client_kind(raw) else {
            fail(
                ContractErrorCategory::InvalidRequest,
                format!("unknown helloClientKind: {raw}"),
            );
            return;
        };
        kind
    } else {
        role.default_client_kind()
    };
    let features: Vec<String> = req["features"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let role_name = role.role_name();
    let client_id = role.client_id();
    let device_id = role.device_id().map(str::to_owned);
    match state
        .open_channel_inner(
            channel.clone(),
            role,
            false,
            auto_pair,
            hello_kind,
            features,
        )
        .await
    {
        Ok(welcome) => {
            let mut obj = Map::new();
            obj.insert(
                "channelOpened".to_owned(),
                json!({
                    "channel": channel,
                    "role": role_name,
                    "clientId": client_id,
                    "deviceId": device_id,
                    "welcome": welcome,
                }),
            );
            emit(&attach_optional_meta(obj, None, request_id));
        }
        Err((cat, msg)) => fail(cat, msg),
    }
}

async fn handle_channel_send(state: &BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("channel_send json");
    let channel = req["channel"].as_str().unwrap_or("");
    let Some(active) = state.channels.get(channel) else {
        emit(&json!({
            "channelSendError": {
                "channel": channel,
                "category": "invalid_request",
                "message": "channel not active",
            }
        }));
        return;
    };
    let frame: ClientFrame = match serde_json::from_value(req["frame"].clone()) {
        Ok(f) => f,
        Err(err) => {
            emit(&json!({
                "channelSendError": {
                    "channel": channel,
                    "category": "invalid_request",
                    "message": format!("invalid client frame: {err}"),
                }
            }));
            return;
        }
    };
    let encoded = match encode_frame_bytes(&frame) {
        Ok(bytes) => bytes,
        Err(err) => {
            emit(&json!({
                "channelSendError": {
                    "channel": channel,
                    "category": "invalid_request",
                    "message": format!("encode client frame failed: {err}"),
                }
            }));
            return;
        }
    };
    let decoded = read_frame(&mut io::Cursor::new(encoded)).expect("client codec");
    if active.tx.send(decoded).await.is_err() {
        emit(&json!({
            "channelSendError": {
                "channel": channel,
                "category": "internal_unavailable",
                "message": "channel receiver dropped",
            }
        }));
    }
}

async fn handle_channel_close(state: &mut BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("channel_close json");
    let channel = req["channel"].as_str().unwrap_or("");
    let request_id = req["requestId"].as_str();
    let _ = state.close_channel_inner(channel).await;
    let mut obj = Map::new();
    obj.insert(
        "channelClosed".to_owned(),
        json!({"channel": channel, "reason": "client_close"}),
    );
    emit(&attach_optional_meta(obj, None, request_id));
}

fn handle_revoke_device(host: &HeadlessHost, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("revoke_device json");
    let device_id = req["deviceId"].as_str().unwrap_or("").to_owned();
    let request_id = req["requestId"].as_str();
    let result = host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .and_then(|grant| {
            let admin = grant
                .admin_token()
                .ok_or(ContractErrorCategory::Unauthorized)?;
            host.trust_gate().revoke_device(admin, &device_id)
        });
    let mut obj = Map::new();
    match result {
        Ok(revoked) => {
            obj.insert(
                "deviceRevoked".to_owned(),
                json!({"deviceId": device_id, "revoked": revoked}),
            );
        }
        Err(cat) => {
            obj.insert(
                "deviceRevokeError".to_owned(),
                json!({
                    "deviceId": device_id,
                    "category": category_snake(cat),
                    "message": format!("revoke_device failed: {cat:?}"),
                }),
            );
        }
    }
    emit(&attach_optional_meta(obj, None, request_id));
}

async fn handle_set_claim_barrier(state: &BridgeState, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("set_claim_barrier json");
    let request_id = req["requestId"].as_str();
    let id = req["id"].as_str().unwrap_or("").to_owned();
    let phase = req["phase"].as_str().unwrap_or("").to_owned();
    let fail = |msg: String| {
        let mut obj = Map::new();
        obj.insert(
            "claimBarrierError".to_owned(),
            json!({"id": id, "category": "invalid_request", "message": msg}),
        );
        emit(&attach_optional_meta(obj, None, request_id));
    };

    if !valid_barrier_id(&id) {
        fail("barrier id must match [A-Za-z0-9_-]{1,64}".to_owned());
        return;
    }
    if phase != "before_claim" && phase != "after_claim" {
        fail(format!("unsupported barrier phase: {phase}"));
        return;
    }

    let target = &req["target"];
    let session_id = target["sessionId"].as_str();
    let explicit_native = target["nativeSessionId"].as_str().map(strip_codex_prefix);
    let prompt_contains = target["promptContains"].as_str().map(str::to_owned);
    let hold_until_release = req["holdUntilRelease"].as_bool().unwrap_or(false);
    let once = req["once"].as_bool().unwrap_or(true);
    let unload_before_arm = req["unloadBeforeArm"].as_bool().unwrap_or(false);

    let mut unloaded = false;
    if unload_before_arm && let Some(sid) = session_id {
        state.host.app().unload_session(sid).await;
        unloaded = true;
    }

    let (resolved_native, match_thread_start, match_any_resume) = if let Some(nat) = explicit_native
    {
        (Some(nat), false, false)
    } else if let Some(sid) = session_id {
        match state.host.control_store().get_session(sid) {
            Ok(Some(rec)) => match rec.native_session_id {
                Some(nat) => (Some(strip_codex_prefix(&nat)), false, false),
                None => (None, true, false),
            },
            Ok(None) => {
                fail(format!("session not found: {sid}"));
                return;
            }
            Err(err) => {
                fail(format!("lookup session failed: {err}"));
                return;
            }
        }
    } else {
        (None, true, true)
    };

    let dir = state.gate_dir.join("claim-barriers");
    fs::create_dir_all(&dir).expect("create claim-barriers dir");
    let _ = fs::remove_file(dir.join("__abort_all__"));
    let _ = fs::remove_file(dir.join(format!("{id}.hit")));
    let _ = fs::remove_file(dir.join(format!("{id}.release")));

    let rule_json = json!({
        "id": id,
        "phase": phase,
        "nativeThreadId": resolved_native,
        "matchThreadStart": match_thread_start,
        "matchAnyResume": match_any_resume,
        "promptContains": prompt_contains,
        "holdUntilRelease": hold_until_release,
        "once": once,
    });
    let tmp_path = dir.join(format!("{id}.json.tmp"));
    let final_path = dir.join(format!("{id}.json"));
    fs::write(
        &tmp_path,
        serde_json::to_vec(&rule_json).expect("encode barrier"),
    )
    .expect("write barrier tmp");
    fs::rename(&tmp_path, &final_path).expect("commit barrier");

    let mut obj = Map::new();
    obj.insert(
        "claimBarrierArmed".to_owned(),
        json!({
            "id": id,
            "phase": phase,
            "resolvedNativeThreadId": resolved_native,
            "unloaded": unloaded,
        }),
    );
    emit(&attach_optional_meta(obj, None, request_id));
}

fn handle_wait_claim_barrier_hit(gate_dir: &Path, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("wait_claim_barrier_hit json");
    let id = req["id"].as_str().unwrap_or("").to_owned();
    let timeout_ms = req["timeoutMs"].as_u64().unwrap_or(5_000);
    let request_id = req["requestId"].as_str().map(str::to_owned);
    let hit_path = gate_dir.join("claim-barriers").join(format!("{id}.hit"));
    tokio::spawn(async move {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut found: Option<Value> = None;
        while Instant::now() < deadline {
            if let Ok(raw) = fs::read_to_string(&hit_path)
                && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            {
                found = Some(parsed);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let body = match found {
            Some(v) => json!({
                "id": id,
                "hit": true,
                "phase": v["phase"],
                "method": v["method"],
                "threadId": v["threadId"],
            }),
            None => json!({
                "id": id,
                "hit": false,
                "phase": Value::Null,
                "method": Value::Null,
                "threadId": Value::Null,
            }),
        };
        let mut obj = Map::new();
        obj.insert("claimBarrierHit".to_owned(), body);
        emit(&attach_optional_meta(obj, None, request_id.as_deref()));
    });
}

fn handle_release_claim_barrier(gate_dir: &Path, payload: &str) {
    let req: Value = serde_json::from_str(payload).expect("release_claim_barrier json");
    let id = req["id"].as_str().unwrap_or("").to_owned();
    let request_id = req["requestId"].as_str();
    let dir = gate_dir.join("claim-barriers");
    let _ = fs::create_dir_all(&dir);
    let was_hit = dir.join(format!("{id}.hit")).exists();
    let _ = fs::write(dir.join(format!("{id}.release")), b"release");
    let mut obj = Map::new();
    obj.insert(
        "claimBarrierReleased".to_owned(),
        json!({"id": id, "wasHit": was_hit}),
    );
    emit(&attach_optional_meta(obj, None, request_id));
}

async fn handle_legacy_connect(state: &mut BridgeState, op: &str) {
    let role = match op {
        "connect" => ChannelRole::LocalOwner,
        "connect:admin" => ChannelRole::LocalAdmin,
        "connect:remote_client" => ChannelRole::RemoteClient {
            device_id: "bridge-remote-client".to_owned(),
        },
        "connect:remote_notifier" => ChannelRole::RemoteNotifier {
            device_id: "bridge-remote-notifier".to_owned(),
            notifier_scope_id: 1,
        },
        other => panic!("unexpected legacy connect command: {other}"),
    };
    let hello_kind = role.default_client_kind();
    let welcome = state
        .open_channel_inner(
            DEFAULT_CHANNEL.to_owned(),
            role,
            true,
            true,
            hello_kind,
            Vec::new(),
        )
        .await
        .expect("legacy connect welcome");
    emit(&json!({"welcome": welcome}));
}

async fn dispatch_sideband(state: &mut BridgeState, raw: &str) -> bool {
    if let Some(payload) = raw.strip_prefix("stage_blob:") {
        handle_stage_blob(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("read_blob:") {
        handle_read_blob(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("inspect_blobs:") {
        handle_inspect_blobs(&state.host, payload);
    } else if let Some(payload) = raw.strip_prefix("inspect_session:") {
        handle_inspect_session(&state.host, payload);
    } else if let Some(payload) = raw.strip_prefix("unload_session:") {
        let req: Value = serde_json::from_str(payload).expect("unload_session json");
        let sid = req["sessionId"].as_str().expect("sessionId").to_owned();
        let request_id = req["requestId"].as_str();
        state.host.app().unload_session(&sid).await;
        let mut obj = Map::new();
        obj.insert("sessionUnloaded".to_owned(), json!({"sessionId": sid}));
        emit(&attach_optional_meta(obj, None, request_id));
    } else if let Some(payload) = raw.strip_prefix("channel_open:") {
        handle_channel_open(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("channel_send:") {
        handle_channel_send(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("channel_close:") {
        handle_channel_close(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("revoke_device:") {
        handle_revoke_device(&state.host, payload);
    } else if let Some(payload) = raw.strip_prefix("set_claim_barrier:") {
        handle_set_claim_barrier(state, payload).await;
    } else if let Some(payload) = raw.strip_prefix("wait_claim_barrier_hit:") {
        handle_wait_claim_barrier_hit(&state.gate_dir, payload);
    } else if let Some(payload) = raw.strip_prefix("release_claim_barrier:") {
        handle_release_claim_barrier(&state.gate_dir, payload);
    } else if raw == "clear_claim_barriers" {
        let cleared = state.clear_claim_barriers(None, false);
        emit(&json!({"claimBarriersCleared": {"cleared": cleared}}));
    } else if let Some(payload) = raw.strip_prefix("clear_claim_barriers:") {
        let req: Value = serde_json::from_str(payload).expect("clear_claim_barriers json");
        let cleared = state.clear_claim_barriers(req["id"].as_str(), false);
        let mut obj = Map::new();
        obj.insert(
            "claimBarriersCleared".to_owned(),
            json!({"cleared": cleared}),
        );
        emit(&attach_optional_meta(obj, None, req["requestId"].as_str()));
    } else {
        return false;
    }
    true
}

async fn dispatch_line(state: &mut BridgeState, raw: &str) -> bool {
    if raw == "stop" {
        return false;
    }
    if raw == "disconnect" {
        let _ = state.close_channel_inner(DEFAULT_CHANNEL).await;
        emit(&json!({"disconnected": true}));
        return true;
    }
    if matches!(
        raw,
        "connect" | "connect:admin" | "connect:remote_client" | "connect:remote_notifier"
    ) {
        handle_legacy_connect(state, raw).await;
        return true;
    }
    if raw == "pause" {
        pause_writer(&state.host, state.gate_dir.clone());
        return true;
    }
    if raw == "release" || raw == "gap" {
        let store = state.host.transcript_store().expect("store");
        if raw == "gap" {
            store.inject_fail_next_write_for_test();
        }
        store.set_block_writer_for_test(false);
        if state.gate_dir.join("ordered").exists() {
            assert!(state.host.wait_for_snapshot_writer(Duration::from_secs(2)));
            fs::write(state.gate_dir.join("committed"), []).expect("release pending");
        }
        return true;
    }
    if raw == "flush" {
        emit(&json!({
            "flushed": state.host.wait_for_snapshot_writer(Duration::from_secs(10))
        }));
        return true;
    }
    if dispatch_sideband(state, raw).await {
        return true;
    }

    // 既有单连接协议：裸 JSON ClientFrame 发往 default 通道。
    if let Some(active) = state.channels.get(DEFAULT_CHANNEL) {
        let frame: ClientFrame = serde_json::from_str(raw).expect("client frame");
        let encoded = encode_frame_bytes(&frame).expect("client frame size");
        let decoded = read_frame(&mut io::Cursor::new(encoded)).expect("client codec");
        let _ = active.tx.send(decoded).await;
    } else {
        emit(&json!({
            "bridgeError": {
                "category": "invalid_request",
                "message": format!("no default channel active for raw command: {raw}"),
            }
        }));
    }
    true
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    if std::env::var_os("AURIGA_BROWSER_DRIVER").is_none() {
        return;
    }
    let tmp = TempTestDir::new("transcript-browser");
    fs::create_dir_all(tmp.sub("workspace")).expect("workspace");
    fs::create_dir_all(tmp.sub("gate")).expect("gate");
    install_observers();
    let host = start_host(&tmp);
    let node_id = host.node_id().to_owned();
    let (lines_tx, mut input) = mpsc::channel(64);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if lines_tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    let (peer_closed_tx, mut peer_closed_rx) = mpsc::unbounded_channel();
    let mut state = BridgeState::new(host, tmp.sub("gate"), peer_closed_tx);

    emit(&json!({
        "workspace": tmp.sub("workspace"),
        "gate": tmp.sub("gate"),
        "nodeId": node_id,
        "bridgeContractVersion": BRIDGE_CONTRACT_VERSION,
    }));

    loop {
        tokio::select! {
            msg = input.recv() => {
                let Some(raw) = msg else { break };
                if !dispatch_line(&mut state, &raw).await {
                    break;
                }
            }
            closed = peer_closed_rx.recv() => {
                let Some(name) = closed else { continue };
                if let Some(active) = state.channels.remove(&name) {
                    let _ = active.reader_task.await;
                    if active.legacy {
                        if let Some(store) = state.host.transcript_store() {
                            store.set_block_writer_for_test(false);
                        }
                        state.host.set_history_delivery_hook(None);
                        emit(&json!({"disconnected": true}));
                    } else {
                        emit(&json!({
                            "channelClosed": {"channel": name, "reason": "peer_closed"}
                        }));
                    }
                }
            }
        }
    }

    state.clear_claim_barriers(None, true);
    state.close_all_channels().await;
    state.host.shutdown().await;
}
