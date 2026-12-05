//! 宿主下行 ACP 驱动适配器（实现控制面 `ports::harness::HarnessPort`）。
//!
//! 负责将 `HarnessLaunchSpec` 映射到脱敏后的无 Shell 子进程启动参数与 `LoginEnvSnapshot`、
//! 通过 `auriga-harness-driver::connect_acp` 完成 ACP v1/v2 协商与 `session/new` / `session/resume` / `session/load`，
//! 并以确定性泵任务保证全部 `session/update` 增量先于 `TurnFinished` 抵达 `SessionActor`。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use auriga_contract::{ContractErrorCategory, DeltaMergeMode, SubagentStatus, TimelineItemKind};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewEntry, ExternalSessionEntry, ExternalSessionPage,
    HarnessConnectionHealth, HarnessLaunchSpec, HarnessPermissionDecision, HarnessPermissionOption,
    HarnessPermissionRequest, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
    OpenedHarnessSession,
};
use auriga_harness_driver::{
    AcpConnection, AcpDriverError, AcpLaunchConfig, AcpPermissionDecision, AcpPermissionRequest,
    AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration, AcpUpdateEvent,
    MAX_ACP_LINE_BYTES, PermissionCallback, PermissionDecisionOutcome, SessionCancelParams,
    SessionDeleteParams, SessionListParams, SessionLoadParams, SessionNewParams,
    SessionPromptParams, SessionResumeParams, connect_acp,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::open_readonly_share_delete;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use auriga_transcript::{blob_file_path, validate_blob_id};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::logging::redact_sensitive_text;
use crate::login_env::LoginEnvProvider;

static NEXT_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// 宿主 ACP 回合流式空闲看门狗默认超时（5 分钟）。
const DEFAULT_TURN_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// 单个附件内联（`image` Base64 / `resource` UTF-8 文本）原始字节上限（`2 MiB`）。
const MAX_INLINE_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024;
/// 出站 `session/prompt` 帧最大安全字节数（在 `4 MiB` 行上限基础上预留 JSON-RPC 信封安全余量）。
const MAX_OUTGOING_PROMPT_FRAME_BYTES: usize = MAX_ACP_LINE_BYTES - 256 * 1024;

/// 单个已知 Harness 的可执行路径、固定参数及可选覆写环境变量配置。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessCommandSpec {
    /// Harness 可执行文件路径（直接以 `Command::new` 拉起，禁止 Shell 字符串拼接）。
    pub program: PathBuf,
    /// 启动附带参数列表。
    pub args: Vec<OsString>,
    /// 测试或诊断覆写环境变量（严禁打印至日志）。
    pub env_overrides: BTreeMap<String, String>,
}

/// 宿主可配置 Harness 命令注册表。
#[derive(Clone, Debug, Default)]
pub struct HarnessRegistryConfig {
    entries: BTreeMap<String, HarnessCommandSpec>,
}

impl HarnessRegistryConfig {
    /// 创建空的注册表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 从标准环境变量构建默认注册表（支持 `AURIGA_CODEX_ACP_CMD` 与 `AURIGA_PI_ACP_CMD`/`AURIGA_PI_ACP_ARGS`）。
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// 基于给定键值读取回调构建注册表（内部及无竞态测试共用）。
    #[must_use]
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::new();
        if let Some(cmd) = lookup("AURIGA_CODEX_ACP_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                cfg.register(
                    "codex",
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args: Vec::new(),
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }
        if let Some(cmd) = lookup("AURIGA_PI_ACP_CMD") {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                let args = parse_env_args(lookup("AURIGA_PI_ACP_ARGS").as_deref());
                cfg.register(
                    "pi",
                    HarnessCommandSpec {
                        program: PathBuf::from(trimmed),
                        args,
                        env_overrides: BTreeMap::new(),
                    },
                );
            }
        }
        cfg
    }

    /// 登记或覆盖指定 `harness_id` 的可执行启动配置。
    pub fn register(&mut self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        self.entries.insert(harness_id.into(), spec);
    }

    /// 查询指定 `harness_id` 的启动配置。
    #[must_use]
    pub fn get(&self, harness_id: &str) -> Option<&HarnessCommandSpec> {
        self.entries.get(harness_id)
    }
}

fn parse_env_args(raw: Option<&str>) -> Vec<OsString> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[')
        && let Ok(items) = serde_json::from_str::<Vec<String>>(trimmed)
    {
        return items.into_iter().map(OsString::from).collect();
    }
    trimmed.split_whitespace().map(OsString::from).collect()
}

/// 基于 `auriga-harness-driver` 与 [`ManagedProcessRegistry`] 的宿主下行适配器。
pub struct HostHarnessAdapter {
    registry: Arc<ManagedProcessRegistry>,
    commands: RwLock<HarnessRegistryConfig>,
    login_env: Arc<LoginEnvProvider>,
    request_timeout: Duration,
    turn_idle_timeout: Duration,
    suspend_timeout_during_approval: bool,
    blobs_dir: Option<PathBuf>,
}

impl HostHarnessAdapter {
    /// 构造默认宿主下行适配器（托管异步登录环境变量提供器，默认请求超时 30 秒、回合空闲看门狗 300 秒）。
    #[must_use]
    pub fn new(registry: Arc<ManagedProcessRegistry>, commands: HarnessRegistryConfig) -> Self {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let login_env = Arc::new(LoginEnvProvider::managed(
            Arc::clone(&registry),
            cancel,
            Duration::from_secs(3),
        ));
        Self {
            registry,
            commands: RwLock::new(commands),
            login_env,
            request_timeout: Duration::from_secs(30),
            turn_idle_timeout: DEFAULT_TURN_IDLE_TIMEOUT,
            suspend_timeout_during_approval: true,
            blobs_dir: None,
        }
    }

    /// 以显式环境快照和请求超时构造适配器（便于加速集成测试）。
    #[must_use]
    pub fn with_env_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: LoginEnvSnapshot,
        request_timeout: Duration,
    ) -> Self {
        Self::with_env_provider_and_timeout(
            registry,
            commands,
            Arc::new(LoginEnvProvider::ready(login_env)),
            request_timeout,
        )
    }

    /// 以共享异步 [`LoginEnvProvider`] 与请求超时构造适配器（供冷启动后台预热使用）。
    #[must_use]
    pub fn with_env_provider_and_timeout(
        registry: Arc<ManagedProcessRegistry>,
        commands: HarnessRegistryConfig,
        login_env: Arc<LoginEnvProvider>,
        request_timeout: Duration,
    ) -> Self {
        Self {
            registry,
            commands: RwLock::new(commands),
            login_env,
            request_timeout,
            turn_idle_timeout: DEFAULT_TURN_IDLE_TIMEOUT,
            suspend_timeout_during_approval: true,
            blobs_dir: None,
        }
    }

    /// 配置回合流式空闲看门狗超时（零值将被安全钳制为 `1ms` 避免假超时）。
    #[must_use]
    pub fn with_turn_idle_timeout(mut self, timeout: Duration) -> Self {
        self.turn_idle_timeout = timeout.max(Duration::from_millis(1));
        self
    }

    /// 配置在存在合法在途待决权限审批时是否暂停看门狗计时。
    #[must_use]
    pub const fn with_suspend_timeout_during_approval(mut self, enabled: bool) -> Self {
        self.suspend_timeout_during_approval = enabled;
        self
    }

    /// 注入宿主本地 `Blob` 持久化目录（用于已转正附件块的只读加载与分级透传）。
    #[must_use]
    pub fn with_blobs_dir(mut self, blobs_dir: PathBuf) -> Self {
        self.blobs_dir = Some(blobs_dir);
        self
    }

    /// 返回关联的受管进程树注册表。
    #[must_use]
    pub fn process_registry(&self) -> &Arc<ManagedProcessRegistry> {
        &self.registry
    }

    /// 动态更新指定 Harness 命令配置（仅用于测试或运行时热更新配置）。
    pub fn set_command(&self, harness_id: impl Into<String>, spec: HarnessCommandSpec) {
        if let Ok(mut guard) = self.commands.write() {
            guard.register(harness_id, spec);
        }
    }

    async fn build_base_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let cmd_spec = {
            let guard = self
                .commands
                .read()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            guard.get(&spec.harness_id).cloned()
        };
        let Some(cmd) = cmd_spec else {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        };

        let env_snap = self.login_env.get_or_capture().await;
        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args.clone_from(&cmd.args);
        proc_spec.cwd = Some(PathBuf::from(&spec.workspace_path));
        proc_spec.base_env = env_snap.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;

        let mut cfg = AcpLaunchConfig::new(proc_spec);
        cfg.request_timeout = self.request_timeout;
        Ok(cfg)
    }

    async fn build_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        native_root: Arc<OnceLock<NativeSessionRoute>>,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec).await?;
        let allow_legacy_subagents = spec.harness_id != "codex";
        let established_root = Arc::clone(&native_root);
        cfg.session_established_observer = Some(Arc::new(move |id, generation| {
            established_root.get_or_init(|| {
                NativeSessionRoute::new(id.to_owned(), generation, allow_legacy_subagents)
            });
        }));
        let update_root = native_root.clone();
        cfg.update_observer = Some(Arc::new(move |event| {
            if let Some(root) = update_root.get() {
                root.observe_delegation(event);
            }
        }));
        let root_events = events_tx.clone();
        let root_callback: PermissionCallback = Arc::new(move |req| {
            let events_tx = root_events.clone();
            Box::pin(async move { forward_permission_request(req, events_tx, None).await })
        });
        let child_root = Arc::clone(&native_root);
        let publication_timeout = self.request_timeout;
        let child_callback: PermissionCallback = Arc::new(move |req| {
            let events_tx = events_tx.clone();
            let child_root = Arc::clone(&child_root);
            Box::pin(async move {
                let Some(mut published) = child_root
                    .get()
                    .and_then(|root| root.subagent_publication(&req.params.session_id))
                else {
                    return cancelled_permission();
                };
                // The driver also cancels this wait on peer cancellation or connection shutdown.
                if !tokio::time::timeout(publication_timeout, published.wait_for(|sent| *sent))
                    .await
                    .is_ok_and(|result| result.is_ok())
                {
                    return cancelled_permission();
                }
                let subagent_session_id = req.params.session_id.clone();
                forward_permission_request(req, events_tx, Some(subagent_session_id)).await
            })
        });
        cfg.permission_router = Some(Arc::new(move |req| {
            let session_id = &req.session_id;
            if session_id.trim().is_empty() {
                return None;
            }
            let root = native_root.get()?;
            if root.id == *session_id {
                Some(Arc::clone(&root_callback))
            } else if root.owns_subagent(session_id) {
                Some(Arc::clone(&child_callback))
            } else {
                None
            }
        }));
        Ok(cfg)
    }

    async fn build_short_lived_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec).await?;
        cfg.permission_handler = Some(Arc::new(|_req: AcpPermissionRequest| {
            Box::pin(async {
                AcpPermissionDecision {
                    outcome: PermissionDecisionOutcome::Cancelled,
                    extra: BTreeMap::new(),
                }
            })
        }));
        Ok(cfg)
    }
}

struct SubagentRegistration {
    standard_parent: Option<String>,
    published: watch::Sender<bool>,
}

type SubagentPublications = Arc<RwLock<BTreeMap<String, SubagentRegistration>>>;

#[derive(Clone)]
struct NativeSessionRoute {
    id: String,
    generation: AcpProtocolGeneration,
    allow_legacy_subagents: bool,
    subagents: SubagentPublications,
}

impl NativeSessionRoute {
    fn new(id: String, generation: AcpProtocolGeneration, allow_legacy_subagents: bool) -> Self {
        Self {
            id,
            generation,
            allow_legacy_subagents,
            subagents: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }

    fn owns_subagent(&self, id: &str) -> bool {
        self.subagents.read().is_ok_and(|ids| ids.contains_key(id))
    }

    fn subagent_publication(&self, id: &str) -> Option<watch::Receiver<bool>> {
        self.subagent_publisher(id)
            .map(|publisher| publisher.subscribe())
    }

    fn subagent_publisher(&self, id: &str) -> Option<watch::Sender<bool>> {
        Some(self.subagents.read().ok()?.get(id)?.published.clone())
    }

    fn accepts_delegation(&self, source: &str, parent: &str) -> bool {
        (source == self.id || source == parent) && (parent == self.id || self.owns_subagent(parent))
    }

    fn observe_delegation(&self, event: &AcpUpdateEvent) {
        #[derive(Deserialize)]
        struct DelegationUpdateProbe<'a> {
            #[serde(borrow, rename = "sessionUpdate")]
            session_update: Option<&'a RawValue>,
            #[serde(borrow, rename = "sessionId")]
            session_id: Option<&'a RawValue>,
            #[serde(borrow, rename = "subagentSessionId")]
            subagent_session_id: Option<&'a RawValue>,
            #[serde(borrow, rename = "childSessionId")]
            child_session_id: Option<&'a RawValue>,
            #[serde(borrow, rename = "parentSessionId")]
            parent_session_id: Option<&'a RawValue>,
        }

        // 字节级快速短路：排除既不含 "subagent_" 也不含 "\u" 转义的 99%+ 常规增量。
        let raw = event.update.get();
        if !raw.contains("subagent_") && !raw.contains("\\u") {
            return;
        }
        let Ok(probe) = serde_json::from_str::<DelegationUpdateProbe<'_>>(raw) else {
            return;
        };
        let Some(kind) = decode_raw_str(probe.session_update) else {
            return;
        };
        let (child, parent, standard) = match kind.as_ref() {
            "subagent_update" if self.generation == AcpProtocolGeneration::V2 => (
                decode_non_empty_trimmed_str(probe.session_id),
                Cow::Borrowed(event.session_id.as_str()),
                true,
            ),
            "subagent_delegated" if self.allow_legacy_subagents => (
                decode_non_empty_trimmed_str(probe.subagent_session_id)
                    .or_else(|| decode_non_empty_trimmed_str(probe.child_session_id)),
                decode_non_empty_trimmed_str(probe.parent_session_id)
                    .unwrap_or(Cow::Borrowed(event.session_id.as_str())),
                false,
            ),
            _ => return,
        };
        let Some(child) = child else { return };
        if self.accepts_child(&event.session_id, parent.as_ref(), child.as_ref())
            && let Ok(mut ids) = self.subagents.write()
        {
            ids.entry(child.into_owned())
                .or_insert_with(|| SubagentRegistration {
                    standard_parent: standard.then(|| parent.into_owned()),
                    published: watch::Sender::new(false),
                });
        }
    }

    fn owns_standard_child(&self, child: &str, parent: &str) -> bool {
        self.subagents.read().is_ok_and(|entries| {
            entries
                .get(child)
                .and_then(|entry| entry.standard_parent.as_deref())
                == Some(parent)
        })
    }

    fn accepts_child(&self, source: &str, parent: &str, child: &str) -> bool {
        child != self.id && child != parent && self.accepts_delegation(source, parent)
    }
}

impl HarnessPort for HostHarnessAdapter {
    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, events_tx.clone(), Arc::clone(&native_root))
                .await?;
            let (conn, update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let conn = Arc::new(conn);
            if let Err(err) = conn
                .session_new(&SessionNewParams {
                    cwd: spec.workspace_path,
                    mcp_servers: None,
                    extra: BTreeMap::new(),
                })
                .await
            {
                close_connection(&conn).await;
                return Err(map_driver_error(&err));
            }
            let route = established_route(&conn, &native_root).await?;
            Ok(wrap_opened_session(
                conn,
                route,
                update_rx,
                events_tx,
                events_rx,
                self.turn_idle_timeout,
                self.suspend_timeout_during_approval,
                self.blobs_dir.clone(),
                InitialActivity::default(),
            ))
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, events_tx.clone(), Arc::clone(&native_root))
                .await?;
            let (conn, mut update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let conn = Arc::new(conn);
            let restore = async {
                let resumed = conn
                    .session_resume(&SessionResumeParams {
                        session_id: native_session_id.clone(),
                        cwd: spec.workspace_path.clone(),
                        extra: BTreeMap::new(),
                    })
                    .await;
                match resumed {
                    Err(AcpDriverError::CapabilityUnsupported { .. }) => {
                        conn.session_load(&SessionLoadParams {
                            session_id: native_session_id.clone(),
                            cwd: spec.workspace_path,
                            extra: BTreeMap::new(),
                        })
                        .await
                    }
                    result => result,
                }
            };
            let restored =
                drain_restore_updates(&conn, &native_session_id, &mut update_rx, restore).await;
            let mut activity = match restored {
                Ok(activity) => activity,
                Err(err) => {
                    close_connection(&conn).await;
                    return Err(map_driver_error(&err));
                }
            };
            let route = established_route(&conn, &native_root).await?;
            activity.foreground_active &= route.id == native_session_id;
            Ok(wrap_opened_session(
                conn,
                route,
                update_rx,
                events_tx,
                events_rx,
                self.turn_idle_timeout,
                self.suspend_timeout_during_approval,
                self.blobs_dir.clone(),
                activity,
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        Box::pin(async move {
            let cfg = self.build_short_lived_launch_config(&spec).await?;
            let (conn, _update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let rpc_res = conn
                .session_list(&SessionListParams {
                    cwd: spec.workspace_path.clone(),
                    cursor,
                    extra: BTreeMap::new(),
                })
                .await;
            close_connection(&conn).await;
            let listed = rpc_res.map_err(|err| map_driver_error(&err))?;
            let sessions = listed
                .sessions
                .into_iter()
                .map(|s| ExternalSessionEntry {
                    native_session_id: s.session_id,
                    workspace_path: s.cwd.unwrap_or_else(|| spec.workspace_path.clone()),
                    title: s.title,
                    updated_at: s.updated_at,
                })
                .collect();
            Ok(ExternalSessionPage {
                sessions,
                next_cursor: listed.next_cursor,
            })
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<Vec<ExternalPreviewEntry>, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        Box::pin(async move {
            let cfg = self.build_short_lived_launch_config(&spec).await?;
            let (conn, mut update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let mut seq_counter = 0_u64;
            let mut entries = Vec::new();
            let mut rx_open = true;
            let load_params = SessionLoadParams {
                session_id: native_session_id.clone(),
                cwd: spec.workspace_path,
                extra: BTreeMap::new(),
            };
            let mut load_fut = std::pin::pin!(conn.session_load(&load_params));
            // 防死锁关键：connect_acp 内部 update_tx 为有界 256 槽同步通道，
            // 必须在 session_load 执行期间并发读取 update_rx 并于返回后排空尾部通知。
            let load_res = loop {
                tokio::select! {
                    res = &mut load_fut => break res,
                    maybe_u = update_rx.recv(), if rx_open => {
                        if let Some(u) = maybe_u {
                            if let Some(entry) = translate_update_to_preview(&u, &native_session_id, &mut seq_counter) {
                                entries.push(entry);
                            }
                        } else {
                            rx_open = false;
                        }
                    }
                }
            };
            while let Ok(u) = update_rx.try_recv() {
                if let Some(entry) =
                    translate_update_to_preview(&u, &native_session_id, &mut seq_counter)
                {
                    entries.push(entry);
                }
            }
            close_connection(&conn).await;
            let _ = load_res.map_err(|err| map_driver_error(&err))?;
            Ok(entries)
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        Box::pin(async move {
            let cfg = self.build_short_lived_launch_config(&spec).await?;
            let (conn, _update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let rpc_res = conn
                .session_delete(&SessionDeleteParams {
                    session_id: native_session_id,
                    extra: BTreeMap::new(),
                })
                .await;
            close_connection(&conn).await;
            let deleted = rpc_res.map_err(|err| map_driver_error(&err))?;
            Ok(deleted.deleted.unwrap_or(true))
        })
    }
}

async fn established_route(
    conn: &AcpConnection,
    native_root: &OnceLock<NativeSessionRoute>,
) -> Result<NativeSessionRoute, ContractErrorCategory> {
    if let Some(route) = native_root.get() {
        return Ok(route.clone());
    }
    close_connection(conn).await;
    Err(ContractErrorCategory::InternalUnavailable)
}

#[derive(Default)]
struct InitialActivity {
    foreground_active: bool,
    first_live_update: Option<AcpUpdateEvent>,
}

// 原生重放用于恢复 Harness 上下文，界面历史已由 Auriga 展示快照承接。
async fn drain_restore_updates<T>(
    conn: &AcpConnection,
    native_session_id: &str,
    updates: &mut mpsc::Receiver<AcpUpdateEvent>,
    restore: impl Future<Output = Result<T, AcpDriverError>>,
) -> Result<InitialActivity, AcpDriverError> {
    tokio::pin!(restore);
    let is_v2 = conn.protocol_generation() == AcpProtocolGeneration::V2;
    let mut activity = InitialActivity::default();
    let mut drain_replay = |event: AcpUpdateEvent| {
        if event.after_session_established {
            activity.first_live_update = Some(event);
            return false;
        }
        if is_v2
            && event.session_id == native_session_id
            && let Ok(update) = serde_json::from_str::<Value>(event.update.get())
            && update.get("sessionUpdate").and_then(Value::as_str) == Some("state_update")
        {
            match update.get("state").and_then(Value::as_str) {
                Some("running" | "requires_action") => activity.foreground_active = true,
                Some("idle") => activity.foreground_active = false,
                _ => {}
            }
        }
        true
    };
    loop {
        tokio::select! {
            biased;
            result = &mut restore => {
                result?;
                while let Ok(event) = updates.try_recv() {
                    if !drain_replay(event) {
                        break;
                    }
                }
                break;
            }
            event = updates.recv() => {
                let event = event.ok_or_else(|| conn.transport_error())?;
                if !drain_replay(event) {
                    (&mut restore).await?;
                    break;
                }
            }
        }
    }
    Ok(activity)
}

async fn close_connection(conn: &AcpConnection) -> bool {
    if conn.shutdown().await.is_err() {
        tracing::warn!("acp_shutdown_failed");
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn wrap_opened_session(
    conn: Arc<AcpConnection>,
    route: NativeSessionRoute,
    update_rx: mpsc::Receiver<AcpUpdateEvent>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
    turn_idle_timeout: Duration,
    suspend_timeout_during_approval: bool,
    blobs_dir: Option<PathBuf>,
    activity: InitialActivity,
) -> OpenedHarnessSession {
    let requested_version = AcpProtocolGeneration::preferred_highest().as_u32();
    let selected_version = conn.protocol_generation().as_u32();
    tracing::debug!(requested_version, selected_version, "acp_negotiated");
    let (prompt_tx, prompt_rx) = mpsc::channel(16);
    let submission = Arc::new(Mutex::new(PromptSubmission::Ready));
    let native_session_id = route.id.clone();
    let pending_permissions_rx = conn.subscribe_pending_permissions();
    let prompt_capabilities = conn.prompt_capabilities();
    let pump = AcpSessionPump {
        conn: Arc::clone(&conn),
        route,
        update_rx,
        events_tx: events_tx.clone(),
        turn_idle_timeout,
        suspend_timeout_during_approval,
        pending_permissions_rx,
        submission: Arc::clone(&submission),
        seq_counter: 0,
        standard_subagents: BTreeMap::new(),
        foreground_active: activity.foreground_active,
    };
    let stop = CancellationToken::new();
    let pump_stop = stop.clone();
    let pump_conn = Arc::clone(&conn);
    let pump_task = tokio::spawn(async move {
        let result = tokio::select! {
            () = pump_stop.cancelled() => Ok(()),
            result = pump.run(prompt_rx, activity.first_live_update) => result,
        };
        let closed = close_connection(&pump_conn).await;
        if let Err(failure) = result {
            let failed = HarnessStreamEvent::Failed {
                category: failure.category,
                message: failure.message,
            };
            tokio::select! {
                () = pump_stop.cancelled() => {},
                _ = events_tx.send(failed) => {},
            }
        }
        closed
    });
    let handle: Arc<dyn HarnessSessionHandle> = Arc::new(AcpHarnessSessionHandle {
        conn,
        native_session_id: native_session_id.clone(),
        prompt_tx,
        submission,
        stop,
        pump_task: Mutex::new(Some(pump_task)),
        blobs_dir,
        prompt_capabilities,
    });
    OpenedHarnessSession {
        native_session_id: Some(native_session_id),
        handle,
        events: events_rx,
    }
}

type PromptRequest = (
    Vec<Box<RawValue>>,
    oneshot::Sender<Result<(), ContractErrorCategory>>,
);

#[derive(Default, PartialEq, Eq)]
enum PromptSubmission {
    #[default]
    Ready,
    Deferred,
    Cancelled,
}

struct AcpHarnessSessionHandle {
    conn: Arc<AcpConnection>,
    native_session_id: String,
    prompt_tx: mpsc::Sender<PromptRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<bool>>>,
    blobs_dir: Option<PathBuf>,
    prompt_capabilities: AcpPromptCapabilities,
}

impl Drop for AcpHarnessSessionHandle {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl HarnessSessionHandle for AcpHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let native_session_id = self.native_session_id.clone();
        let blobs_dir = self.blobs_dir.clone();
        let prompt_capabilities = self.prompt_capabilities;
        Box::pin(async move {
            let blocks = if attachment_blob_ids.is_empty() {
                let block = build_text_prompt_block(&text)?;
                let blocks = vec![block];
                validate_outgoing_prompt_frame_len(&native_session_id, &blocks)?;
                blocks
            } else {
                let Some(blobs_dir) = blobs_dir else {
                    return Err(ContractErrorCategory::InternalUnavailable);
                };
                tokio::task::spawn_blocking(move || {
                    build_prompt_blocks_with_attachments(
                        &native_session_id,
                        &text,
                        &attachment_blob_ids,
                        &blobs_dir,
                        prompt_capabilities,
                    )
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??
            };
            let (ack_tx, ack_rx) = oneshot::channel();
            self.prompt_tx
                .send((blocks, ack_tx))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            let mut submission = self
                .submission
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            self.conn
                .session_cancel(&SessionCancelParams {
                    session_id: self.native_session_id.clone(),
                    extra: BTreeMap::new(),
                })
                .map_err(|err| map_driver_error(&err))?;
            if *submission == PromptSubmission::Deferred {
                *submission = PromptSubmission::Cancelled;
            }
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.stop.cancel();
        let task = self
            .pump_task
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        Box::pin(async move {
            if let Some(task) = task
                && !matches!(task.await, Ok(true))
            {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            Ok(())
        })
    }
}

struct AcpSessionPump {
    conn: Arc<AcpConnection>,
    route: NativeSessionRoute,
    update_rx: mpsc::Receiver<AcpUpdateEvent>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    turn_idle_timeout: Duration,
    suspend_timeout_during_approval: bool,
    pending_permissions_rx: watch::Receiver<usize>,
    submission: Arc<Mutex<PromptSubmission>>,
    seq_counter: u64,
    standard_subagents: BTreeMap<String, StandardSubagent>,
    foreground_active: bool,
}

type MappedEvents = [Option<HarnessStreamEvent>; 2];

struct MappedUpdate {
    owned: bool,
    events: MappedEvents,
}

struct StandardSubagent {
    title: String,
    status: SubagentStatus,
}

struct PumpFailure {
    category: ContractErrorCategory,
    message: String,
}

impl From<AcpDriverError> for PumpFailure {
    fn from(err: AcpDriverError) -> Self {
        Self {
            category: map_driver_error(&err),
            message: redact_sensitive_text(&err.to_string()),
        }
    }
}

#[derive(Default)]
struct V2Turn {
    inserted_id: Option<String>,
    message_stops: BTreeMap<String, Option<&'static str>>,
    unconfirmed_message_bytes: usize,
    cancelled_before_insertion: bool,
}

const MAX_UNCONFIRMED_ACP_MESSAGES: usize = 256;

impl V2Turn {
    fn record_message(&mut self, update: &Value) -> Result<(), AcpDriverError> {
        let id = update
            .get("messageId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or(AcpDriverError::InvalidPayload {
                context: "ACP v2 用户消息缺少标识",
            })?;
        if self
            .inserted_id
            .as_deref()
            .is_some_and(|inserted| inserted != id)
            || self.message_stops.contains_key(id)
        {
            return Ok(());
        }
        if self.message_stops.len() == MAX_UNCONFIRMED_ACP_MESSAGES
            || self.unconfirmed_message_bytes.saturating_add(id.len()) > MAX_ACP_LINE_BYTES
        {
            return Err(AcpDriverError::InvalidPayload {
                context: "ACP v2 提示词关联窗口超过上限",
            });
        }
        self.unconfirmed_message_bytes += id.len();
        self.message_stops.insert(id.to_owned(), None);
        Ok(())
    }

    fn finish_activity(&mut self, stop_reason: &'static str) {
        for stop in self.message_stops.values_mut() {
            if stop.is_none() {
                *stop = Some(stop_reason);
            }
        }
    }

    fn terminal(&self, active: bool) -> Option<&'static str> {
        if self.cancelled_before_insertion && !active {
            return Some("cancelled");
        }
        self.message_stops
            .get(self.inserted_id.as_deref()?)
            .copied()
            .flatten()
    }
}

impl AcpSessionPump {
    async fn run(
        mut self,
        mut prompts: mpsc::Receiver<PromptRequest>,
        first_live_update: Option<AcpUpdateEvent>,
    ) -> Result<(), PumpFailure> {
        let events_tx = self.events_tx.clone();
        let mut pending = match first_live_update {
            Some(update) => self.map_update(&update, None)?,
            None => [None, None],
        };
        loop {
            tokio::select! {
                update = self.update_rx.recv(), if pending.iter().all(Option::is_none) => {
                    let update = update.ok_or_else(|| self.conn.transport_error())?;
                    pending = self.map_update(&update, None)?;
                }
                permit = events_tx.reserve(), if pending.iter().any(Option::is_some) => {
                    let Ok(permit) = permit else { return Ok(()); };
                    if let Some(event) = pending.iter_mut().find_map(Option::take) {
                        self.publish_event(permit, event);
                    }
                }
                prompt = prompts.recv() => match prompt {
                    Some((blocks, queued)) => self.run_prompt(blocks, queued, std::mem::take(&mut pending)).await?,
                    None => return Ok(()),
                },
            }
        }
    }

    async fn run_prompt(
        &mut self,
        blocks: Vec<Box<RawValue>>,
        queued: oneshot::Sender<Result<(), ContractErrorCategory>>,
        pending: MappedEvents,
    ) -> Result<(), PumpFailure> {
        let preceding = self.take_preceding_updates(pending)?;
        let params = SessionPromptParams {
            session_id: self.route.id.clone(),
            prompt: blocks,
            extra: BTreeMap::new(),
        };
        let conn = Arc::clone(&self.conn);
        let (queued, preceding) = if self.foreground_active {
            *self.submission.lock().map_err(|_| conn.transport_error())? =
                PromptSubmission::Deferred;
            // Let the actor handle the old activity's approvals and cancellation while it drains.
            let _ = queued.send(Ok(()));
            let drained = self.drain_foreground(preceding).await?;
            if !drained {
                return Ok(());
            }
            (None, Vec::new())
        } else {
            (Some(queued), preceding)
        };
        let response = {
            // This lock orders the two driver enqueues and lets cancellation abandon a deferred prompt.
            let mut submission = self.submission.lock().map_err(|_| conn.transport_error())?;
            (std::mem::take(&mut *submission) != PromptSubmission::Cancelled)
                .then(|| conn.submit_prompt(&params))
        };
        let stop_reason = if let Some(response) = response {
            if let Some(queued) = queued {
                let _ = queued.send(response.as_ref().map(|_| ()).map_err(map_driver_error));
            }
            let response = response?;
            if !self.forward_preceding(preceding).await {
                return Ok(());
            }
            self.await_turn(response).await?
        } else {
            tracing::debug!(stop_reason = "cancelled", "acp_turn_finished");
            "cancelled".to_owned()
        };
        if stop_reason == "error" && self.conn.protocol_generation() == AcpProtocolGeneration::V2 {
            return Err(PumpFailure {
                category: ContractErrorCategory::InternalUnavailable,
                message: "ACP 前台运行失败".to_owned(),
            });
        }
        let _ = self
            .send_event(HarnessStreamEvent::TurnFinished { stop_reason })
            .await;
        Ok(())
    }

    fn take_preceding_updates(
        &mut self,
        pending: MappedEvents,
    ) -> Result<Vec<HarnessStreamEvent>, AcpDriverError> {
        const MAX_PRE_PROMPT_UPDATES: usize = 512;
        let mut buffered: Vec<_> = pending.into_iter().flatten().collect();
        let mut buffered_bytes = 0usize;
        // Take only the currently queued updates before acknowledging, without waiting on actor capacity.
        for _ in 0..self.update_rx.len() {
            let update = match self.update_rx.try_recv() {
                Ok(update) => update,
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    return Err(self.conn.transport_error());
                }
            };
            let mapped = self.map_update(&update, None)?;
            let count = mapped.iter().flatten().count();
            if count != 0 {
                buffered_bytes = buffered_bytes.saturating_add(update.update.get().len());
                if buffered_bytes > MAX_ACP_LINE_BYTES
                    || buffered.len() + count > MAX_PRE_PROMPT_UPDATES
                {
                    return Err(AcpDriverError::InvalidPayload {
                        context: "ACP 提示词前的待交付更新超过上限",
                    });
                }
                buffered.extend(mapped.into_iter().flatten());
            }
        }
        Ok(buffered)
    }

    async fn forward_preceding(&self, preceding: Vec<HarnessStreamEvent>) -> bool {
        for event in preceding {
            if !self.send_event(event).await {
                return false;
            }
        }
        true
    }

    async fn send_event(&self, event: HarnessStreamEvent) -> bool {
        let Ok(permit) = self.events_tx.reserve().await else {
            return false;
        };
        self.publish_event(permit, event);
        true
    }

    fn publish_event(
        &self,
        permit: mpsc::Permit<'_, HarnessStreamEvent>,
        event: HarnessStreamEvent,
    ) {
        let publication = match &event {
            HarnessStreamEvent::SubagentDelegated {
                subagent_session_id,
                ..
            } => self.route.subagent_publisher(subagent_session_id),
            _ => None,
        };
        permit.send(event);
        if let Some(published) = publication {
            published.send_replace(true);
        }
    }

    fn is_approval_suspended(&self) -> bool {
        self.suspend_timeout_during_approval && *self.pending_permissions_rx.borrow() > 0
    }

    async fn drain_foreground(
        &mut self,
        preceding: Vec<HarnessStreamEvent>,
    ) -> Result<bool, AcpDriverError> {
        if !self.forward_preceding(preceding).await {
            return Ok(false);
        }
        let _ = self.pending_permissions_rx.borrow_and_update();
        let idle_sleep = tokio::time::sleep(self.turn_idle_timeout);
        tokio::pin!(idle_sleep);
        let mut watch_open = true;
        // 即使被本地取消，延迟中的新提示词也需等待旧前台活动回到 idle；期间受有效更新与审批挂起控制。
        while self.foreground_active {
            tokio::select! {
                biased;
                update = self.update_rx.recv() => {
                    let update = update.ok_or_else(|| self.conn.transport_error())?;
                    let mapped = self.map_update_with_ownership(&update, None)?;
                    if mapped.owned {
                        idle_sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                    }
                    for event in mapped.events.into_iter().flatten() {
                        if !self.send_event(event).await {
                            return Ok(false);
                        }
                    }
                }
                changed = self.pending_permissions_rx.changed(), if self.suspend_timeout_during_approval && watch_open => {
                    match changed {
                        Ok(()) => {
                            if !self.is_approval_suspended() {
                                idle_sleep
                                    .as_mut()
                                    .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                            }
                        }
                        Err(_) => watch_open = false,
                    }
                }
                () = &mut idle_sleep, if !self.is_approval_suspended() => {
                    if self.is_approval_suspended() {
                        continue;
                    }
                    return Err(AcpDriverError::Timeout {
                        operation: "ACP 上一轮前台空闲超时",
                    });
                }
            }
        }
        Ok(true)
    }

    async fn await_turn(
        &mut self,
        response: impl Future<Output = Result<AcpPromptResponse, AcpDriverError>>,
    ) -> Result<String, AcpDriverError> {
        tokio::pin!(response);
        let mut v2 =
            (self.conn.protocol_generation() == AcpProtocolGeneration::V2).then(V2Turn::default);
        let mut waiting_response = true;
        let _ = self.pending_permissions_rx.borrow_and_update();
        let idle_sleep = tokio::time::sleep(self.turn_idle_timeout);
        tokio::pin!(idle_sleep);
        let mut watch_open = true;
        loop {
            tokio::select! {
                biased;
                update = self.update_rx.recv() => {
                    let update = update.ok_or_else(|| self.conn.transport_error())?;
                    if self.observe_with_ownership(&update, v2.as_mut()).await? {
                        idle_sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                    }
                }
                changed = self.pending_permissions_rx.changed(), if self.suspend_timeout_during_approval && watch_open => {
                    match changed {
                        Ok(()) => {
                            if !self.is_approval_suspended() {
                                idle_sleep
                                    .as_mut()
                                    .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                            }
                        }
                        Err(_) => watch_open = false,
                    }
                }
                result = &mut response, if waiting_response => {
                    waiting_response = false;
                    let mut saw_owned = false;
                    for _ in 0..self.update_rx.len() {
                        if let Ok(update) = self.update_rx.try_recv()
                            && self.observe_with_ownership(&update, v2.as_mut()).await?
                        {
                            saw_owned = true;
                        }
                    }
                    match result {
                        Ok(AcpPromptResponse::Finished(finished)) => return Ok(finished.stop_reason),
                        Ok(AcpPromptResponse::Inserted(inserted)) => {
                            let turn = v2.as_mut().ok_or(AcpDriverError::InvalidPayload {
                                context: "ACP v1 收到 v2 提示词确认",
                            })?;
                            tracing::debug!("acp_prompt_inserted");
                            turn.message_stops.retain(|id, _| id == &inserted.message_id);
                            turn.unconfirmed_message_bytes = turn.message_stops.keys().map(String::len).sum();
                            turn.inserted_id = Some(inserted.message_id);
                            idle_sleep
                                .as_mut()
                                .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                        }
                        Err(AcpDriverError::JsonRpcError { code: -32800, .. }) if v2.is_some() => {
                            if let Some(turn) = &mut v2 {
                                turn.cancelled_before_insertion = true;
                            }
                            idle_sleep
                                .as_mut()
                                .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                        }
                        Err(err) => return Err(err),
                    }
                    if saw_owned {
                        idle_sleep
                            .as_mut()
                            .reset(tokio::time::Instant::now() + self.turn_idle_timeout);
                    }
                }
                () = &mut idle_sleep, if !self.is_approval_suspended() => {
                    if self.is_approval_suspended() {
                        continue;
                    }
                    return Err(AcpDriverError::Timeout {
                        operation: "ACP 回合空闲超时",
                    });
                }
            }
            if let Some(stop_reason) = v2
                .as_ref()
                .and_then(|turn| turn.terminal(self.foreground_active))
            {
                tracing::debug!(stop_reason, "acp_turn_finished");
                return Ok(stop_reason.to_owned());
            }
        }
    }

    async fn observe_with_ownership(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<bool, AcpDriverError> {
        let mapped = self.map_update_with_ownership(event, turn)?;
        for event in mapped.events.into_iter().flatten() {
            if !self.send_event(event).await {
                break;
            }
        }
        Ok(mapped.owned)
    }

    fn map_update(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<MappedEvents, AcpDriverError> {
        self.map_update_with_ownership(event, turn)
            .map(|mapped| mapped.events)
    }

    fn map_update_with_ownership(
        &mut self,
        event: &AcpUpdateEvent,
        turn: Option<&mut V2Turn>,
    ) -> Result<MappedUpdate, AcpDriverError> {
        let is_root = event.session_id == self.route.id;
        let scope_sub = if is_root
            || (self.route.allow_legacy_subagents && event.session_id.trim().is_empty())
        {
            None
        } else if self.standard_subagents.contains_key(&event.session_id)
            || (self.route.allow_legacy_subagents && self.route.owns_subagent(&event.session_id))
        {
            Some(event.session_id.as_str())
        } else {
            return Ok(MappedUpdate {
                owned: false,
                events: [None, None],
            });
        };
        let update: Value = serde_json::from_str(event.update.get()).map_err(|_| {
            AcpDriverError::InvalidPayload {
                context: "ACP 会话更新格式无效",
            }
        })?;
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        if kind == Some("subagent_update") && self.route.generation == AcpProtocolGeneration::V2 {
            return Ok(MappedUpdate {
                owned: true,
                events: self.map_standard_subagent(&event.session_id, &update),
            });
        }
        let mapped = self.map_scoped_update(event, &update, kind, scope_sub, turn)?;
        Ok(MappedUpdate {
            owned: true,
            events: [mapped, None],
        })
    }

    fn map_scoped_update(
        &mut self,
        event: &AcpUpdateEvent,
        update: &Value,
        kind: Option<&str>,
        scope_sub: Option<&str>,
        turn: Option<&mut V2Turn>,
    ) -> Result<Option<HarnessStreamEvent>, AcpDriverError> {
        let is_root = event.session_id == self.route.id;
        match kind {
            Some("subagent_delegated") if self.route.allow_legacy_subagents => {
                let child = subagent_id(update);
                let parent = delegation_parent(update, &event.session_id);
                if child.is_some_and(|child| {
                    !self.route.accepts_child(&event.session_id, parent, child)
                }) {
                    return Ok(None);
                }
                return Ok(Some(translate_subagent_delegated(
                    update,
                    child,
                    parent,
                    scope_sub,
                    &mut self.seq_counter,
                )));
            }
            Some("subagent_turn_finished") if self.route.allow_legacy_subagents => {
                let Some(sub_id) = subagent_id(update).or(scope_sub) else {
                    return Ok(None);
                };
                if (is_root || event.session_id == sub_id) && self.route.owns_subagent(sub_id) {
                    let stop_reason =
                        non_empty_trimmed(update.get("stopReason")).unwrap_or("end_turn");
                    return Ok(Some(HarnessStreamEvent::SubagentTurnFinished {
                        subagent_session_id: sub_id.to_owned(),
                        stop_reason: stop_reason.to_owned(),
                    }));
                }
                return Ok(None);
            }
            Some("subagent_delegated" | "subagent_turn_finished" | "subagent_update") => {
                return Ok(None);
            }
            Some("state_update")
                if is_root && self.conn.protocol_generation() == AcpProtocolGeneration::V2 =>
            {
                match update.get("state").and_then(Value::as_str) {
                    Some("running" | "requires_action") => self.foreground_active = true,
                    Some("idle") => {
                        let was_active = std::mem::replace(&mut self.foreground_active, false);
                        let stop = match update.get("stopReason") {
                            None | Some(Value::Null) => "unknown",
                            Some(Value::String(reason)) => v2_stop_reason(reason),
                            _ => {
                                return Err(AcpDriverError::InvalidPayload {
                                    context: "ACP v2 停止原因格式无效",
                                });
                            }
                        };
                        if was_active && let Some(turn) = turn {
                            turn.finish_activity(stop);
                        }
                    }
                    Some(_) => {}
                    None => {
                        return Err(AcpDriverError::InvalidPayload {
                            context: "ACP v2 状态更新缺少状态",
                        });
                    }
                }
                return Ok(None);
            }
            Some("state_update")
                if scope_sub.is_some() && self.route.generation == AcpProtocolGeneration::V2 =>
            {
                return Ok(None);
            }
            Some("user_message" | "user_message_chunk") => {
                if is_root && let Some(turn) = turn {
                    turn.record_message(update)?;
                }
                return Ok(None);
            }
            Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => {
                tracing::debug!("acp_tool_update");
            }
            _ => {}
        }
        Ok(translate_acp_update(
            update,
            kind,
            scope_sub,
            &mut self.seq_counter,
        ))
    }

    fn map_standard_subagent(&mut self, parent: &str, update: &Value) -> MappedEvents {
        let Some(child) = non_empty_trimmed(update.get("sessionId")) else {
            return [None, None];
        };
        if !self.route.owns_standard_child(child, parent) {
            return [None, None];
        }
        let state = &update["state"];
        let stop = (state["state"].as_str() == Some("idle"))
            .then(|| state["stopReason"].as_str().map(v2_stop_reason))
            .flatten();
        let status = match (state["state"].as_str(), stop) {
            (_, Some("end_turn")) => Some(SubagentStatus::Completed),
            (_, Some("cancelled")) => Some(SubagentStatus::Cancelled),
            (_, Some("unknown")) => Some(SubagentStatus::Unknown),
            (_, Some(_)) => Some(SubagentStatus::Failed),
            (Some("running" | "requires_action"), _) => Some(SubagentStatus::Running),
            _ => None,
        };
        let known = self.standard_subagents.get(child);
        let title = non_empty_trimmed(update.get("title")).map(redact_sensitive_text);
        let status = status
            .or_else(|| known.map(|child| child.status))
            .unwrap_or(SubagentStatus::Running);
        let status_changed = known.is_none_or(|child| child.status != status);
        if !status_changed
            && title
                .as_ref()
                .is_none_or(|title| known.is_some_and(|child| child.title == *title))
        {
            return [None, None];
        }
        let title = title
            .or_else(|| known.map(|child| child.title.clone()))
            .unwrap_or_else(|| "Subagent".to_owned());
        self.standard_subagents.insert(
            child.to_owned(),
            StandardSubagent {
                title: title.clone(),
                status,
            },
        );
        let delegation = HarnessStreamEvent::SubagentDelegated {
            delegation_id: format!("acp-subagent:{child}"),
            subagent_session_id: child.to_owned(),
            parent_session_id: parent.to_owned(),
            parent_tool_call_id: None,
            title,
            status,
        };
        let terminal = stop.filter(|_| status_changed).map(|stop_reason| {
            HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id: child.to_owned(),
                stop_reason: stop_reason.to_owned(),
            }
        });
        [Some(delegation), terminal]
    }
}

fn v2_stop_reason(reason: &str) -> &'static str {
    match reason {
        "end_turn" => "end_turn",
        "max_tokens" => "max_tokens",
        "max_turn_requests" => "max_turn_requests",
        "refusal" => "refusal",
        "cancelled" => "cancelled",
        "error" => "error",
        _ => "unknown",
    }
}

fn decode_raw_str<'a>(raw: Option<&'a RawValue>) -> Option<Cow<'a, str>> {
    serde_json::from_str::<Cow<'a, str>>(raw?.get()).ok()
}

fn decode_non_empty_trimmed_str(raw: Option<&RawValue>) -> Option<Cow<'_, str>> {
    let decoded = decode_raw_str(raw)?;
    match decoded {
        Cow::Borrowed(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then_some(Cow::Borrowed(trimmed))
        }
        Cow::Owned(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() == s.len() {
                Some(Cow::Owned(s))
            } else {
                Some(Cow::Owned(trimmed.to_owned()))
            }
        }
    }
}

fn non_empty_trimmed(val: Option<&Value>) -> Option<&str> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn subagent_id(val: &Value) -> Option<&str> {
    non_empty_trimmed(val.get("subagentSessionId"))
        .or_else(|| non_empty_trimmed(val.get("childSessionId")))
}

fn delegation_parent<'a>(val: &'a Value, source: &'a str) -> &'a str {
    non_empty_trimmed(val.get("parentSessionId")).unwrap_or(source)
}

fn translate_subagent_delegated(
    val: &Value,
    child: Option<&str>,
    parent: &str,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> HarnessStreamEvent {
    let title = non_empty_trimmed(
        val.get("title")
            .or_else(|| val.get("label"))
            .or_else(|| val.get("text")),
    )
    .map_or_else(|| "Subagent".to_owned(), redact_sensitive_text);

    // 安全不变量：缺失明确非空 subagentSessionId 时严禁伪造委派实体，强制降级为普通 ToolCall。
    let Some(sub_id) = child else {
        *seq_counter = seq_counter.wrapping_add(1);
        let item_key = non_empty_trimmed(val.get("itemKey")).map_or_else(
            || format!("malformed_delegation_{seq_counter}"),
            str::to_owned,
        );
        return HarnessStreamEvent::Delta {
            item_key,
            subagent_session_id: scope_sub.map(str::to_owned),
            kind: TimelineItemKind::ToolCall,
            is_complete: val
                .get("isComplete")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            merge_mode: DeltaMergeMode::Replace,
            text_delta: Some(title),
        };
    };

    let delegation_id = non_empty_trimmed(val.get("delegationId").or_else(|| val.get("id")))
        .map_or_else(
            || {
                *seq_counter = seq_counter.wrapping_add(1);
                format!("del_{seq_counter}")
            },
            str::to_owned,
        );
    let parent_tool_call_id =
        non_empty_trimmed(val.get("parentToolCallId")).map(redact_sensitive_text);
    let status = match val
        .get("status")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("completed" | "done") => SubagentStatus::Completed,
        Some("failed" | "error") => SubagentStatus::Failed,
        Some("cancelled" | "canceled") => SubagentStatus::Cancelled,
        Some("running" | "in_progress" | "started") | None => SubagentStatus::Running,
        Some(_) => SubagentStatus::Unknown,
    };

    HarnessStreamEvent::SubagentDelegated {
        delegation_id,
        subagent_session_id: sub_id.to_owned(),
        parent_session_id: parent.to_owned(),
        parent_tool_call_id,
        title,
        status,
    }
}

fn translate_acp_update(
    val: &Value,
    update_kind: Option<&str>,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> Option<HarnessStreamEvent> {
    let kind = match update_kind {
        Some("agent_thought" | "agent_thought_chunk" | "plan") => TimelineItemKind::ReasoningBlock,
        Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => {
            TimelineItemKind::ToolCall
        }
        Some("user_message" | "user_message_chunk") => TimelineItemKind::UserPrompt,
        _ => TimelineItemKind::AssistantMessage,
    };

    let content = val.get("content");
    let text = content
        .and_then(|block| block.get("text"))
        .and_then(Value::as_str)
        .or_else(|| val.get("text").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| {
            content.and_then(Value::as_array).map(|blocks| {
                blocks
                    .iter()
                    .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
        })
        .filter(|text| !text.is_empty());

    let is_complete = val
        .get("isComplete")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let tool_id = (kind == TimelineItemKind::ToolCall)
        .then(|| val.get("toolCallId").and_then(Value::as_str))
        .flatten();
    let item_key = if let Some(id) = tool_id {
        format!("tool_call:{id}")
    } else if let Some(id) = val.get("messageId").and_then(Value::as_str) {
        let prefix = if kind == TimelineItemKind::ReasoningBlock {
            "agent_thought"
        } else {
            "agent_message"
        };
        format!("{prefix}:{id}")
    } else if let Some(key) = val.get("itemKey").and_then(Value::as_str) {
        key.to_owned()
    } else if kind == TimelineItemKind::AssistantMessage {
        "assistant_stream".to_owned()
    } else {
        *seq_counter = seq_counter.wrapping_add(1);
        format!("item_{seq_counter}")
    };

    let merge_mode = if matches!(update_kind, Some("agent_message" | "agent_thought"))
        || val.get("mergeMode").and_then(Value::as_str) == Some("replace")
    {
        DeltaMergeMode::Replace
    } else {
        DeltaMergeMode::Append
    };

    if text.is_none() && !is_complete {
        return None;
    }

    Some(HarnessStreamEvent::Delta {
        item_key,
        subagent_session_id: scope_sub.map(str::to_owned),
        kind,
        is_complete,
        merge_mode,
        text_delta: text,
    })
}

fn translate_update_to_preview(
    event: &AcpUpdateEvent,
    root_native_id: &str,
    seq_counter: &mut u64,
) -> Option<ExternalPreviewEntry> {
    let Ok(val) = serde_json::from_str::<Value>(event.update.get()) else {
        return None;
    };
    let update_kind = val.get("sessionUpdate").and_then(Value::as_str);
    if matches!(update_kind, Some("state_update" | "subagent_turn_finished")) {
        return None;
    }
    let scope_sub = (!event.session_id.trim().is_empty() && event.session_id != root_native_id)
        .then_some(event.session_id.as_str());
    let mapped = if update_kind == Some("subagent_delegated") {
        let child = subagent_id(&val);
        let parent = delegation_parent(&val, &event.session_id);
        translate_subagent_delegated(&val, child, parent, scope_sub, seq_counter)
    } else {
        translate_acp_update(&val, update_kind, scope_sub, seq_counter)?
    };
    match mapped {
        HarnessStreamEvent::Delta {
            kind,
            is_complete,
            text_delta,
            subagent_session_id,
            ..
        } => Some(ExternalPreviewEntry {
            kind,
            text: redact_sensitive_text(&text_delta.unwrap_or_default()),
            is_complete,
            subagent_session_id,
        }),
        HarnessStreamEvent::SubagentDelegated {
            subagent_session_id,
            title,
            status,
            ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::SubagentDelegation,
            text: title,
            is_complete: !matches!(status, SubagentStatus::Running),
            subagent_session_id: Some(subagent_session_id),
        }),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawToolCallMeta {
    #[serde(default)]
    tool_call_id: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct RawPermissionOption<'a> {
    #[serde(borrow, rename = "optionId")]
    option_id: &'a RawValue,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

fn extract_redacted_tool_meta(tool_call_raw: &RawValue, seq: u64) -> (String, String) {
    let parsed = serde_json::from_str::<RawToolCallMeta>(tool_call_raw.get()).ok();
    let raw_id = parsed
        .as_ref()
        .and_then(|m| m.tool_call_id.as_ref().or(m.id.as_ref()))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map_or_else(|| format!("tc_{seq}"), str::to_owned);
    let raw_name = parsed
        .as_ref()
        .and_then(|m| {
            m.tool_name
                .as_ref()
                .or(m.tool.as_ref())
                .or(m.name.as_ref())
                .or(m.kind.as_ref())
        })
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map_or_else(|| "tool".to_owned(), str::to_owned);
    (
        redact_sensitive_text(&raw_id),
        redact_sensitive_text(&raw_name),
    )
}

fn parse_permission_options(raw_options: &[Box<RawValue>]) -> Option<Vec<HarnessPermissionOption>> {
    let mut out = Vec::with_capacity(raw_options.len());
    for raw_opt in raw_options {
        let raw_json = raw_opt.get().to_owned();
        let parsed = serde_json::from_str::<RawPermissionOption<'_>>(&raw_json).ok()?;
        let option_id_raw_json = parsed.option_id.get().to_owned();
        let option_id = serde_json::from_str::<String>(&option_id_raw_json)
            .unwrap_or_else(|_| option_id_raw_json.clone());
        let label = parsed
            .label
            .or(parsed.name)
            .map(|s| redact_sensitive_text(&s));
        let kind = parsed.kind.map(|s| redact_sensitive_text(&s));
        out.push(HarnessPermissionOption {
            option_id,
            option_id_raw_json,
            label,
            kind,
            raw_json,
        });
    }
    if out.is_empty() { None } else { Some(out) }
}

async fn forward_permission_request(
    req: AcpPermissionRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> AcpPermissionDecision {
    tracing::debug!("acp_tool_update");
    let seq = NEXT_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_{seq}");
    let Some((tool_call_id, tool_name)) = req
        .params
        .tool_call()
        .map(|raw| extract_redacted_tool_meta(raw, seq))
    else {
        return cancelled_permission();
    };
    let Some(options) = parse_permission_options(&req.params.options) else {
        return cancelled_permission();
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id: approval_id.clone(),
        subagent_session_id,
        tool_call_id,
        tool_name,
        options,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return cancelled_permission();
    }

    // 此任务通过驱动的提交回执结束，独立于可能被对端取消的审批回调。
    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                .await;
        }
    });
    let outcome = match resp_rx.await {
        Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            if let Ok(raw) = RawValue::from_string(option_id_raw_json) {
                PermissionDecisionOutcome::Selected { option_id: raw }
            } else {
                PermissionDecisionOutcome::Cancelled
            }
        }
        Ok(HarnessPermissionDecision::Cancelled) | Err(_) => PermissionDecisionOutcome::Cancelled,
    };

    AcpPermissionDecision {
        outcome,
        extra: BTreeMap::new(),
    }
}

fn cancelled_permission() -> AcpPermissionDecision {
    AcpPermissionDecision {
        outcome: PermissionDecisionOutcome::Cancelled,
        extra: BTreeMap::new(),
    }
}

const fn map_driver_error(err: &AcpDriverError) -> ContractErrorCategory {
    match err {
        AcpDriverError::CapabilityUnsupported { .. } => {
            ContractErrorCategory::CapabilityUnsupported
        }
        AcpDriverError::ProtocolIncompatible { .. } => ContractErrorCategory::ProtocolIncompatible,
        AcpDriverError::InvalidPayload { .. } | AcpDriverError::LineTooLarge { .. } => {
            ContractErrorCategory::InvalidRequest
        }
        AcpDriverError::ProcessSpawnFailed { .. }
        | AcpDriverError::TransportClosed { .. }
        | AcpDriverError::Timeout { .. }
        | AcpDriverError::JsonRpcError { .. }
        | AcpDriverError::ShutdownFailed { .. } => ContractErrorCategory::InternalUnavailable,
    }
}

fn to_raw_value_block(value: &serde_json::Value) -> Result<Box<RawValue>, ContractErrorCategory> {
    RawValue::from_string(value.to_string()).map_err(|_| ContractErrorCategory::InvalidRequest)
}

fn build_text_prompt_block(text: &str) -> Result<Box<RawValue>, ContractErrorCategory> {
    to_raw_value_block(&serde_json::json!({ "type": "text", "text": text }))
}

fn validate_outgoing_prompt_frame_len(
    native_session_id: &str,
    blocks: &[Box<RawValue>],
) -> Result<usize, ContractErrorCategory> {
    #[derive(serde::Serialize)]
    struct FrameEnvelope<'a> {
        jsonrpc: &'static str,
        id: u64,
        method: &'static str,
        params: SessionPromptParamsRef<'a>,
    }

    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct SessionPromptParamsRef<'a> {
        session_id: &'a str,
        prompt: &'a [Box<RawValue>],
    }

    let envelope = FrameEnvelope {
        jsonrpc: "2.0",
        id: u64::MAX,
        method: "session/prompt",
        params: SessionPromptParamsRef {
            session_id: native_session_id,
            prompt: blocks,
        },
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if bytes.len() > MAX_OUTGOING_PROMPT_FRAME_BYTES {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    Ok(bytes.len())
}

fn build_prompt_blocks_with_attachments(
    native_session_id: &str,
    text: &str,
    attachment_blob_ids: &[String],
    blobs_dir: &Path,
    caps: AcpPromptCapabilities,
) -> Result<Vec<Box<RawValue>>, ContractErrorCategory> {
    let text_block = build_text_prompt_block(text)?;
    let mut blocks = Vec::with_capacity(1 + attachment_blob_ids.len());
    blocks.push(text_block);
    let base_len = validate_outgoing_prompt_frame_len(native_session_id, &blocks)?;
    let mut remaining_budget = MAX_OUTGOING_PROMPT_FRAME_BYTES - base_len;

    for blob_id in attachment_blob_ids {
        // 严禁把内部 Zstd 压缩外置帧（tz-*）当作外部附件透传；非法或路径穿越 ID 一律拒绝。
        if blob_id.starts_with("tz-") || validate_blob_id(blob_id).is_err() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let path = blob_file_path(blobs_dir, blob_id)
            .map_err(|_| ContractErrorCategory::InvalidRequest)?;
        let mut file = open_readonly_share_delete(&path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                ContractErrorCategory::InvalidRequest
            } else {
                ContractErrorCategory::InternalUnavailable
            }
        })?;
        let len = file
            .metadata()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .len();
        let mut mime = if len == 0 {
            "application/octet-stream"
        } else {
            crate::blob_read::sniff_safe_content_type(&mut file)
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        };

        let block = match mime {
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" => {
                build_image_or_fallback_block(
                    &mut file,
                    &path,
                    blob_id,
                    mime,
                    len,
                    caps,
                    remaining_budget,
                )?
            }
            "text/plain; charset=utf-8" => build_text_or_fallback_block(
                &mut file,
                &path,
                blob_id,
                &mut mime,
                len,
                caps,
                remaining_budget,
            )?,
            _ => build_resource_link_if_supported(&path, blob_id, mime, len, caps)?,
        };

        let needed = 1 + block.get().len();
        if needed > remaining_budget {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        remaining_budget -= needed;
        blocks.push(block);
    }

    let _ = validate_outgoing_prompt_frame_len(native_session_id, &blocks)?;
    Ok(blocks)
}

fn read_bounded_inline_bytes(
    file: &mut std::fs::File,
) -> Result<Option<Vec<u8>>, ContractErrorCategory> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut buf = Vec::new();
    file.by_ref()
        .take(MAX_INLINE_ATTACHMENT_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    if buf.len() as u64 > MAX_INLINE_ATTACHMENT_BYTES {
        return Ok(None);
    }
    Ok(Some(buf))
}

fn build_image_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
    remaining_budget: usize,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    if caps.image && len <= MAX_INLINE_ATTACHMENT_BYTES {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        let est_b64 = len_usize.div_ceil(3).saturating_mul(4);
        if est_b64.saturating_add(64) <= remaining_budget
            && let Some(bytes) = read_bounded_inline_bytes(file)?
        {
            let encoded = BASE64_STANDARD.encode(&bytes);
            let block = to_raw_value_block(&serde_json::json!({
                "type": "image",
                "data": encoded,
                "mimeType": mime,
            }))?;
            if block.get().len() < remaining_budget {
                return Ok(block);
            }
        }
    }
    build_resource_link_if_supported(path, blob_id, mime, len, caps)
}

fn build_text_or_fallback_block(
    file: &mut std::fs::File,
    path: &Path,
    blob_id: &str,
    mime: &mut &'static str,
    len: u64,
    caps: AcpPromptCapabilities,
    remaining_budget: usize,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    if caps.embedded_context && len <= MAX_INLINE_ATTACHMENT_BYTES {
        let len_usize = usize::try_from(len).unwrap_or(usize::MAX);
        if len_usize.saturating_add(128) <= remaining_budget
            && let Some(bytes) = read_bounded_inline_bytes(file)?
        {
            match std::str::from_utf8(&bytes) {
                Ok(utf8_text) => {
                    let uri = path_to_file_uri(path)?;
                    let block = to_raw_value_block(&serde_json::json!({
                        "type": "resource",
                        "resource": {
                            "uri": uri,
                            "mimeType": *mime,
                            "text": utf8_text,
                        }
                    }))?;
                    if block.get().len() < remaining_budget {
                        return Ok(block);
                    }
                }
                Err(_) => {
                    // 前 4 KiB 看似合法 UTF-8 但后续存在非 UTF-8 字节：按二进制降级，避免伪造文本 MIME。
                    *mime = "application/octet-stream";
                }
            }
        }
    }
    build_resource_link_if_supported(path, blob_id, mime, len, caps)
}

fn build_resource_link_if_supported(
    path: &Path,
    blob_id: &str,
    mime: &str,
    len: u64,
    caps: AcpPromptCapabilities,
) -> Result<Box<RawValue>, ContractErrorCategory> {
    if !caps.resource_link {
        return Err(ContractErrorCategory::CapabilityUnsupported);
    }
    let uri = path_to_file_uri(path)?;
    to_raw_value_block(&serde_json::json!({
        "type": "resource_link",
        "uri": uri,
        "name": blob_id,
        "mimeType": mime,
        "size": len,
    }))
}

fn path_to_file_uri(path: &Path) -> Result<String, ContractErrorCategory> {
    let resolved = match std::fs::canonicalize(path) {
        Ok(canon) => canon,
        Err(_) if path.is_relative() => std::env::current_dir()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .join(path),
        Err(_) => path.to_path_buf(),
    };
    components_to_file_uri(resolved.components())
}

fn components_to_file_uri<'a>(
    components: impl Iterator<Item = Component<'a>>,
) -> Result<String, ContractErrorCategory> {
    let mut uri = String::from("file://");
    let mut has_root_or_drive = false;
    let mut has_segments = false;

    for comp in components {
        match comp {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                    let letter = (drive as char).to_ascii_uppercase();
                    uri.push('/');
                    uri.push(letter);
                    uri.push(':');
                    has_root_or_drive = true;
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    let server_str = server
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    let share_str = share
                        .to_str()
                        .ok_or(ContractErrorCategory::InvalidRequest)?;
                    pct_encode_segment_into(&mut uri, server_str);
                    uri.push('/');
                    pct_encode_segment_into(&mut uri, share_str);
                    has_root_or_drive = true;
                }
                _ => return Err(ContractErrorCategory::InvalidRequest),
            },
            Component::RootDir => {
                if uri == "file://" || !uri.ends_with('/') {
                    uri.push('/');
                }
                has_root_or_drive = true;
            }
            Component::CurDir => {}
            Component::ParentDir => return Err(ContractErrorCategory::InvalidRequest),
            Component::Normal(seg) => {
                let seg_str = seg.to_str().ok_or(ContractErrorCategory::InvalidRequest)?;
                if !uri.ends_with('/') {
                    uri.push('/');
                }
                pct_encode_segment_into(&mut uri, seg_str);
                has_segments = true;
            }
        }
    }

    if !has_root_or_drive {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !has_segments && !uri.ends_with('/') {
        uri.push('/');
    }
    Ok(uri)
}

fn pct_encode_segment_into(out: &mut String, segment: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in segment.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update_event(session_id: &str, json: &str) -> AcpUpdateEvent {
        AcpUpdateEvent {
            session_id: session_id.to_owned(),
            update: RawValue::from_string(json.to_owned()).expect("valid json"),
            after_session_established: true,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn adapter_turn_idle_timeout_clamps_zero_and_sets_defaults() {
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::new(Arc::clone(&reg), HarnessRegistryConfig::new());
        assert_eq!(adapter.turn_idle_timeout, Duration::from_secs(300));
        assert!(adapter.suspend_timeout_during_approval);

        let clamped = adapter
            .with_turn_idle_timeout(Duration::ZERO)
            .with_suspend_timeout_during_approval(false);
        assert_eq!(clamped.turn_idle_timeout, Duration::from_millis(1));
        assert!(!clamped.suspend_timeout_during_approval);
    }

    #[test]
    fn acp_024_observe_delegation_prefilter_unicode_mixed_and_malformed_parity() {
        let route_v2 =
            NativeSessionRoute::new("root-1".to_owned(), AcpProtocolGeneration::V2, true);

        // 1) 普通流式更新短路放行且不误注册。
        for normal in [
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}}"#,
            r#"{"sessionUpdate":"agent_thought_chunk","text":"thinking"}"#,
            r#"{"sessionUpdate":"tool_call","toolCallId":"tc-1"}"#,
            r#"{"sessionUpdate":"state_update","state":"running"}"#,
            r#"{"sessionUpdate":"user_message_chunk","messageId":"u1"}"#,
        ] {
            route_v2.observe_delegation(&update_event("root-1", normal));
        }
        assert!(route_v2.subagents.read().expect("read").is_empty());

        // 2) Unicode 转义与 JSON 转义 + 首尾空白均被正确解码与归属登记。
        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"\u0073ubagent_delegated","subagentSessionId":"  child-\u0075ni  ","parentSessionId":" root-1 ","title":"ok"}"#,
        ));
        assert!(route_v2.owns_subagent("child-uni"));

        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_\u0075pdate","sessionId":"  child\"std\\1  ","state":{"state":"running"}}"#,
        ));
        assert!(route_v2.owns_subagent("child\"std\\1"));
        assert!(route_v2.owns_standard_child("child\"std\\1", "root-1"));

        // 3) 同帧混杂非字符串/null/对象干扰字段时依然不丢失有效委派。
        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_delegated","sessionId":123,"parentSessionId":null,"meta":{"arr":[1,true]},"subagentSessionId":" child-mixed "}"#,
        ));
        assert!(route_v2.owns_subagent("child-mixed"));

        // 4) 畸形边界：缺失/空串/纯空白/数字子ID/同名根/未知父会话均不得注册。
        let before = route_v2.subagents.read().expect("read").len();
        for malformed in [
            r#"{"sessionUpdate":"subagent_delegated","title":"missing"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":""}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":42}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"root-1"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"c-bad","parentSessionId":"unknown-parent"}"#,
            r#"{"sessionUpdate":"subagent_update","sessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_update","sessionId":42}"#,
        ] {
            route_v2.observe_delegation(&update_event("root-1", malformed));
        }
        assert_eq!(route_v2.subagents.read().expect("read").len(), before);
    }

    #[test]
    fn acp_025_cross_platform_file_uri_encoding_and_relative_fallback() {
        // 含空格与 Unicode 真实临时文件 canonicalize 验证。
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("auriga uri 中文-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp uri dir");
        let file = dir.join("sample file.png");
        std::fs::write(&file, b"png").expect("write temp file");
        let uri = path_to_file_uri(&file).expect("canonical file uri");
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.contains("auriga%20uri%20%E4%B8%AD%E6%96%87-"), "{uri}");
        assert!(uri.ends_with("/sample%20file.png"), "{uri}");
        let _ = std::fs::remove_dir_all(&dir);

        // canonicalize 失败时的相对路径补全验证。
        let rel_uri = path_to_file_uri(Path::new("nonexistent dir/中文:name.bin"))
            .expect("relative fallback uri");
        assert!(rel_uri.starts_with("file:///"), "{rel_uri}");
        assert!(rel_uri.ends_with("/nonexistent%20dir/%E4%B8%AD%E6%96%87%3Aname.bin"));

        // Unix 风格绝对路径含普通冒号与空格（所有平台均可验证 Normal 段中的 ':' 编码）。
        let unix_uri =
            components_to_file_uri(Path::new("/tmp/my:dir/hello world/测试.txt").components())
                .expect("unix uri");
        assert_eq!(
            unix_uri,
            "file:///tmp/my%3Adir/hello%20world/%E6%B5%8B%E8%AF%95.txt"
        );

        #[cfg(windows)]
        {
            let disk_uri =
                components_to_file_uri(Path::new(r"\\?\c:\dir name\中文\blob:1.dat").components())
                    .expect("windows verbatim disk uri");
            assert_eq!(
                disk_uri,
                "file:///C:/dir%20name/%E4%B8%AD%E6%96%87/blob%3A1.dat"
            );

            let unc_uri = components_to_file_uri(
                Path::new(r"\\?\UNC\file server\shared folder\中文.txt").components(),
            )
            .expect("windows unc uri");
            assert_eq!(
                unc_uri,
                "file://file%20server/shared%20folder/%E4%B8%AD%E6%96%87.txt"
            );
        }
    }

    #[test]
    fn acp_025_attachment_builder_enforces_tz_prefix_traversal_missing_and_bounds() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let blobs_dir = std::env::temp_dir().join(format!("auriga-att-unit-{nanos}"));
        std::fs::create_dir_all(&blobs_dir).expect("create blobs dir");

        let caps = AcpPromptCapabilities {
            image: true,
            embedded_context: true,
            resource_link: true,
        };

        // 1) tz-* 保留前缀、路径穿越、不存在的 blob_id 均返回 InvalidRequest。
        for bad_id in [
            "tz-1234567890abcdef",
            "../etc/passwd",
            "ab1234567890missing",
        ] {
            assert_eq!(
                build_prompt_blocks_with_attachments(
                    "nat-1",
                    "hi",
                    &[bad_id.to_owned()],
                    &blobs_dir,
                    caps,
                )
                .err(),
                Some(ContractErrorCategory::InvalidRequest),
                "bad_id={bad_id}"
            );
        }

        // 2) 零字节文件、超 2 MiB、前 4 KiB 合法 UTF-8 后段含非法字节、以及 2 MiB 内联边界验证。
        let write_blob = |id: &str, bytes: &[u8]| {
            let p = blob_file_path(&blobs_dir, id).expect("valid test blob id");
            std::fs::create_dir_all(p.parent().expect("shard dir")).expect("mkdir");
            std::fs::write(&p, bytes).expect("write blob");
        };

        write_blob("00zero0000000001", &[]);
        write_blob("00over0000000002", &vec![b'A'; 2 * 1024 * 1024 + 1]);
        let mut mixed_bin = vec![b'a'; 5000];
        mixed_bin[4500] = 0xFF;
        mixed_bin[4501] = 0xFE;
        write_blob("00mixb0000000003", &mixed_bin);

        let blocks = build_prompt_blocks_with_attachments(
            "nat-1",
            "check",
            &[
                "00zero0000000001".to_owned(),
                "00over0000000002".to_owned(),
                "00mixb0000000003".to_owned(),
            ],
            &blobs_dir,
            caps,
        )
        .expect("mixed degradation succeeds");
        assert_eq!(blocks.len(), 4);
        let parsed: Vec<Value> = blocks
            .iter()
            .map(|b| serde_json::from_str(b.get()).expect("json"))
            .collect();
        assert_eq!(parsed[1]["type"], "resource_link");
        assert_eq!(parsed[1]["mimeType"], "application/octet-stream");
        assert_eq!(parsed[2]["type"], "resource_link");
        assert_eq!(parsed[2]["mimeType"], "text/plain; charset=utf-8");
        assert_eq!(parsed[3]["type"], "resource_link");
        assert_eq!(parsed[3]["mimeType"], "application/octet-stream");

        let _ = std::fs::remove_dir_all(&blobs_dir);
    }
}
