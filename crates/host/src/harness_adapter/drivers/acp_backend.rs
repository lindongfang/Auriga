//! 宿主下行 ACP 驱动适配器（实现控制面 `ports::harness::HarnessPort`）。
//!
//! 负责将 `HarnessLaunchSpec` 映射到脱敏后的无 Shell 子进程启动参数与 `LoginEnvSnapshot`、
//! 通过 `auriga-harness-driver::connect_acp` 完成 ACP v1/v2 协商与 `session/new` / `session/resume` / `session/load`，
//! 并以确定性泵任务保证全部 `session/update` 增量先于 `TurnFinished` 抵达 `SessionActor`。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, DriverTrackWire, ElicitationUrlAuthWire,
    HarnessCapabilities, HarnessPermissionModeWire, PlanChecklistItem, PlanChecklistItemStatus,
    PlanChecklistPayload, SubagentStatus, TimelineItemKind,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewBudget, ExternalPreviewEntry, ExternalPreviewResult,
    ExternalSessionEntry, ExternalSessionPage, HarnessConnectionHealth, HarnessElicitationDecision,
    HarnessElicitationRequest, HarnessElicitationUrlAuth, HarnessLaunchSpec,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession,
};
use auriga_harness_driver::{
    AcpConnection, AcpDiscoveredSessionConfig, AcpDriverError, AcpElicitationCallback,
    AcpElicitationPayload, AcpElicitationRequest, AcpLaunchConfig, AcpPermissionDecision,
    AcpPermissionRequest, AcpPromptCapabilities, AcpPromptResponse, AcpProtocolGeneration,
    AcpUpdateEvent, DriverElicitationDecision, MAX_ACP_LINE_BYTES, PermissionCallback,
    PermissionDecisionOutcome, SessionCancelParams, SessionDeleteParams, SessionListParams,
    SessionLoadParams, SessionNewParams, SessionPromptParams, SessionResumeParams,
    SessionSetModeParams, SessionSetModelParams, connect_acp,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessSpec;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::blob_bridge::{
    AttachmentAccessGuard, BlobPromptBudget, build_prompt_blocks_with_attachments,
    build_text_prompt_block, validate_outgoing_prompt_frame_len,
};
use crate::harness_adapter::descriptor::descriptor_for;
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, DriverTrack, HarnessDriverBackend, driver_questions_to_wire,
    harness_decision_to_driver,
};
use crate::harness_adapter::watchdog::{
    TurnIdleWatchdog, WatchdogDeadlineOutcome, WatchdogWarningTransition,
};
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};
use crate::harness_guardrails::{
    HarnessRuntimeStore, SingleflightGroup, SingleflightRole, await_singleflight_follower,
    map_risk_signal_to_category, safe_risk_notice,
};
use crate::logging::redact_sensitive_text;

static NEXT_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static NEXT_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static NEXT_FALLBACK_PROBE_CWD_SEQ: AtomicU64 = AtomicU64::new(1);

/// 标准 ACP 前置能力探测默认失败冷却时长（30 秒，防止故障驱动在列表刷新时反复唤醒）。
const DEFAULT_CAPABILITY_PROBE_FAILURE_COOLDOWN: Duration = Duration::from_secs(30);
/// 标准 ACP 单次前置能力探测握手超时上限（5 秒）。
const CAPABILITY_PROBE_TIMEOUT_CAP: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default)]
struct AcpHarnessProbeState {
    generation: u64,
    cached: Option<HarnessCapabilities>,
    probed_in_generation: bool,
    last_failure_at: Option<Instant>,
}

/// 标准 ACP（v1/v2）协议下行后端实现。
pub struct AcpBackend {
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    probe_states: Arc<RwLock<HashMap<String, AcpHarnessProbeState>>>,
    probe_singleflight: Arc<SingleflightGroup<(String, u64), ()>>,
    probe_failure_cooldown: Arc<Mutex<Duration>>,
    fallback_probe_cwd: OnceLock<PathBuf>,
}

impl Drop for AcpBackend {
    fn drop(&mut self) {
        if let Some(dir) = self.fallback_probe_cwd.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl AcpBackend {
    /// 创建共享命令注册表的标准 ACP 后端。
    #[must_use]
    pub fn new(commands: Arc<RwLock<HarnessRegistryConfig>>) -> Self {
        Self {
            commands,
            probe_states: Arc::new(RwLock::new(HashMap::new())),
            probe_singleflight: Arc::new(SingleflightGroup::new()),
            probe_failure_cooldown: Arc::new(Mutex::new(DEFAULT_CAPABILITY_PROBE_FAILURE_COOLDOWN)),
            fallback_probe_cwd: OnceLock::new(),
        }
    }

    /// 配置标准 ACP 前置能力探测失败后的世代冷却窗口时长（仅测试缩时使用）。
    pub(crate) fn set_capability_probe_failure_cooldown(&self, cooldown: Duration) {
        if let Ok(mut guard) = self.probe_failure_cooldown.lock() {
            *guard = cooldown;
        }
    }

    fn probe_cooldown_duration(&self) -> Duration {
        self.probe_failure_cooldown
            .lock()
            .map_or(DEFAULT_CAPABILITY_PROBE_FAILURE_COOLDOWN, |guard| *guard)
    }

    fn current_generation(&self, harness_id: &str) -> u64 {
        let trimmed = harness_id.trim();
        self.probe_states
            .read()
            .ok()
            .and_then(|guard| guard.get(trimmed).map(|state| state.generation))
            .unwrap_or(0)
    }

    fn record_discovered_capabilities_for_gen(
        &self,
        harness_id: &str,
        expected_gen: u64,
        discovered: &AcpDiscoveredSessionConfig,
        mark_probed: bool,
    ) -> HarnessCapabilities {
        let trimmed = harness_id.trim();
        let incoming = build_acp_capabilities(discovered);
        if let Ok(mut guard) = self.probe_states.write() {
            let entry = guard.entry(trimmed.to_owned()).or_default();
            if entry.generation == expected_gen {
                let merged = merge_capabilities_preserving_richer(entry.cached.as_ref(), incoming);
                entry.cached = Some(merged.clone());
                if mark_probed {
                    entry.probed_in_generation = true;
                }
                entry.last_failure_at = None;
                return merged;
            }
        }
        incoming
    }

    fn record_probe_failure_for_gen(&self, harness_id: &str, expected_gen: u64) {
        let trimmed = harness_id.trim();
        if let Ok(mut guard) = self.probe_states.write() {
            let entry = guard.entry(trimmed.to_owned()).or_default();
            if entry.generation == expected_gen && !entry.probed_in_generation {
                entry.last_failure_at = Some(Instant::now());
            }
        }
    }

    /// 解析或创建受控中立空目录（`<data_dir>/runtime/acp-probe-cwd`，纯内存模式回退隔离临时目录）。
    fn resolve_or_create_probe_cwd(&self, runtime: &DriverRuntimeConfig) -> PathBuf {
        let probe_dir = runtime
            .blobs_dir
            .as_deref()
            .map(absolutize_with_current_dir)
            .and_then(|abs_blobs| {
                abs_blobs
                    .parent()
                    .map(|data_dir| data_dir.join("runtime").join("acp-probe-cwd"))
            })
            .or_else(|| {
                runtime
                    .runtime_store
                    .data_dir()
                    .map(absolutize_with_current_dir)
                    .map(|data_dir| data_dir.join("runtime").join("acp-probe-cwd"))
            })
            .unwrap_or_else(|| {
                self.fallback_probe_cwd
                    .get_or_init(allocate_fallback_probe_cwd)
                    .clone()
            });
        let _ = std::fs::create_dir_all(&probe_dir);
        canonicalize_workspace_path(&probe_dir)
            .unwrap_or_else(|_| probe_dir.canonicalize().unwrap_or(probe_dir))
    }

    pub(crate) fn resolve_command_spec(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<HarnessCommandSpec, ContractErrorCategory> {
        let guard = self
            .commands
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        descriptor_for(harness_id).resolve_acp_command(&guard, env_snap, runtime_store)
    }

    fn probe_status_for(&self, harness_id: &str) -> Option<(u64, bool)> {
        let cooldown = self.probe_cooldown_duration();
        let now = Instant::now();
        let guard = self.probe_states.read().ok()?;
        if let Some(state) = guard.get(harness_id) {
            let skip = state.probed_in_generation || is_in_probe_cooldown(state, cooldown, now);
            Some((state.generation, skip))
        } else {
            Some((0, false))
        }
    }

    async fn execute_singleflight_capability_probe(
        &self,
        harness_id: &str,
        expected_gen: u64,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), ContractErrorCategory> {
        let probe_cwd = self.resolve_or_create_probe_cwd(runtime);
        let spec = HarnessLaunchSpec {
            harness_id: harness_id.to_owned(),
            workspace_path: probe_cwd.to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let cfg_res = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => return Ok(()),
            res = self.build_short_lived_launch_config(&spec, runtime) => res,
        };
        let mut cfg = match cfg_res {
            Ok(cfg) => cfg,
            Err(err) => {
                tracing::debug!(
                    harness_id,
                    generation = expected_gen,
                    error_category = ?err,
                    "acp_capability_probe_config_failed"
                );
                self.record_probe_failure_for_gen(harness_id, expected_gen);
                return Err(err);
            }
        };
        cfg.request_timeout = runtime.request_timeout.min(CAPABILITY_PROBE_TIMEOUT_CAP);

        let connect_res = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => return Ok(()),
            res = connect_acp(Arc::clone(&runtime.registry), cfg) => res,
        };

        match connect_res {
            Ok((conn, _update_rx)) => {
                if runtime.shutdown_token.is_cancelled() {
                    drop(conn);
                    return Ok(());
                }
                let init_cfg =
                    AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
                let _ = self.record_discovered_capabilities_for_gen(
                    harness_id,
                    expected_gen,
                    &init_cfg,
                    true,
                );
                close_connection(&conn).await;
                Ok(())
            }
            Err(err) => {
                if runtime.shutdown_token.is_cancelled() {
                    return Ok(());
                }
                let category = map_driver_error(&err);
                tracing::debug!(
                    harness_id,
                    generation = expected_gen,
                    error_category = ?category,
                    "acp_capability_probe_failed"
                );
                self.record_probe_failure_for_gen(harness_id, expected_gen);
                Err(category)
            }
        }
    }

    async fn probe_single_acp_handshake(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Option<String>, ContractErrorCategory> {
        if runtime.shutdown_token.is_cancelled() {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        let expected_gen = self.current_generation(harness_id);
        let probe_cwd = self.resolve_or_create_probe_cwd(runtime);
        let spec = HarnessLaunchSpec {
            harness_id: harness_id.to_owned(),
            workspace_path: probe_cwd.to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let mut cfg = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            res = self.build_short_lived_launch_config(&spec, runtime) => res?,
        };
        cfg.request_timeout = runtime.request_timeout.min(CAPABILITY_PROBE_TIMEOUT_CAP);
        let (conn, _) = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            res = connect_acp(Arc::clone(&runtime.registry), cfg) => res,
        }
        .map_err(|err| map_driver_error(&err))?;
        let init_cfg = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
        let _ =
            self.record_discovered_capabilities_for_gen(harness_id, expected_gen, &init_cfg, true);
        let version_summary = extract_agent_version_summary(&conn);
        close_connection(&conn).await;
        Ok(version_summary)
    }

    async fn build_base_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let env_snap = runtime.login_env.get_or_capture().await;
        let cmd = self.resolve_command_spec(&spec.harness_id, &env_snap, &runtime.runtime_store)?;
        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args.clone_from(&cmd.args);
        proc_spec.cwd = Some(PathBuf::from(&spec.workspace_path));
        proc_spec.base_env = env_snap.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;

        let mut cfg = AcpLaunchConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout;
        Ok(cfg)
    }

    async fn build_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        native_root: Arc<OnceLock<NativeSessionRoute>>,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec, runtime).await?;
        let allow_legacy_subagents = descriptor_for(&spec.harness_id).allows_legacy_acp_subagents();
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
        let child_events = events_tx.clone();
        // 避免测试或外部配置缩短 RPC request_timeout 时误取消子代理审批/提问发布屏障。
        let publication_timeout = runtime.request_timeout.max(Duration::from_secs(2));
        let child_callback: PermissionCallback = Arc::new(move |req| {
            let events_tx = child_events.clone();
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
        cfg.elicitation_router = Some(build_acp_elicitation_router(
            Arc::clone(&native_root),
            events_tx.clone(),
            publication_timeout,
        ));
        cfg.announce_elicitation_url = true;
        attach_acp_diagnostic_observers(&mut cfg, &native_root, &events_tx);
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
        runtime: &DriverRuntimeConfig,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec, runtime).await?;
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
        // 数学完备的零分配字节预筛：
        // 既不含 "subagent_"、也不含除 ANSI ESC (\u001b/\u001B) 之外的 \u00 转义时，
        // 无论存在多少嵌套对象或重复键，整条 JSON 绝对不可能解码出 subagent_update / subagent_delegated。
        let raw = event.update.get();
        if !may_contain_delegation_escape(raw) {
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
        if !self.accepts_child(&event.session_id, parent.as_ref(), child.as_ref()) {
            return;
        }
        let Ok(mut ids) = self.subagents.write() else {
            return;
        };
        if ids.contains_key(child.as_ref()) {
            return;
        }
        if parent.as_ref() != self.id && !ids.contains_key(parent.as_ref()) {
            return;
        }
        ids.insert(
            child.into_owned(),
            SubagentRegistration {
                standard_parent: standard.then(|| parent.into_owned()),
                published: watch::Sender::new(false),
            },
        );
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

impl HarnessDriverBackend for AcpBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::StandardAcp
    }

    fn capabilities(&self) -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        }
    }

    fn capabilities_for(&self, harness_id: &str) -> HarnessCapabilities {
        let trimmed = harness_id.trim();
        if let Ok(guard) = self.probe_states.read()
            && let Some(state) = guard.get(trimmed)
            && let Some(ref caps) = state.cached
        {
            return caps.clone();
        }
        self.capabilities()
    }

    fn refresh_capabilities<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let harness_id = harness_id.trim();
            if harness_id.is_empty() || runtime.shutdown_token.is_cancelled() {
                return;
            }
            let Some((expected_gen, should_skip)) = self.probe_status_for(harness_id) else {
                return;
            };
            if should_skip {
                return;
            }

            let leader = match self
                .probe_singleflight
                .enter((harness_id.to_owned(), expected_gen))
            {
                SingleflightRole::Leader(guard) => guard,
                SingleflightRole::Follower(rx) => {
                    let _ = await_singleflight_follower(rx, &runtime.shutdown_token).await;
                    return;
                }
            };

            let double_check_skip = self
                .probe_status_for(harness_id)
                .is_none_or(|(gen_now, skip)| gen_now != expected_gen || skip);
            if double_check_skip {
                let _ = leader.finish(Ok(()));
                return;
            }

            let outcome = self
                .execute_singleflight_capability_probe(harness_id, expected_gen, runtime)
                .await;
            let _ = leader.finish(outcome);
        })
    }

    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
    }

    fn bump_harness_generation(&self, harness_id: &str) {
        let trimmed = harness_id.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.probe_states.write() {
            let entry = guard.entry(trimmed.to_owned()).or_default();
            entry.generation = entry.generation.saturating_add(1);
            entry.cached = None;
            entry.probed_in_generation = false;
            entry.last_failure_at = None;
        }
    }

    fn probe_handshake<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, ContractErrorCategory>> {
        Box::pin(async move { self.probe_single_acp_handshake(harness_id, runtime).await })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        let expected_gen = self.current_generation(&spec.harness_id);
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, &runtime, events_tx.clone(), Arc::clone(&native_root))
                .await?;
            let (conn, update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let conn = Arc::new(conn);
            let created = match conn
                .session_new(&SessionNewParams {
                    cwd: spec.workspace_path,
                    mcp_servers: None,
                    extra: BTreeMap::new(),
                })
                .await
            {
                Ok(created) => created,
                Err(err) => {
                    close_connection(&conn).await;
                    return Err(map_driver_error(&err));
                }
            };
            let discovered = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result())
                .merge_with(&AcpDiscoveredSessionConfig::from_session_extra(
                    &created.extra,
                ));
            let caps = self.record_discovered_capabilities_for_gen(
                &spec.harness_id,
                expected_gen,
                &discovered,
                true,
            );
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
            let route = established_route(&conn, &native_root).await?;
            Ok(wrap_opened_session(
                conn,
                route,
                update_rx,
                events_tx,
                events_rx,
                spec.root_session_id,
                runtime.turn_idle_timeout,
                runtime.approval_timeout,
                runtime.soft_cancel_grace_timeout,
                runtime.blobs_dir,
                runtime.attachment_guard,
                runtime.attachment_budget,
                InitialActivity::default(),
                Some(caps),
                initial_model,
                initial_permission_mode,
            ))
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        let expected_gen = self.current_generation(&spec.harness_id);
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, &runtime, events_tx.clone(), Arc::clone(&native_root))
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
            let (mut activity, resumed_payload) = match restored {
                Ok(pair) => pair,
                Err(err) => {
                    close_connection(&conn).await;
                    return Err(map_driver_error(&err));
                }
            };
            let discovered = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result())
                .merge_with(&AcpDiscoveredSessionConfig::from_session_extra(
                    &resumed_payload.extra,
                ));
            let caps = self.record_discovered_capabilities_for_gen(
                &spec.harness_id,
                expected_gen,
                &discovered,
                true,
            );
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
            let route = established_route(&conn, &native_root).await?;
            activity.foreground_active &= route.id == native_session_id;
            Ok(wrap_opened_session(
                conn,
                route,
                update_rx,
                events_tx,
                events_rx,
                spec.root_session_id,
                runtime.turn_idle_timeout,
                runtime.approval_timeout,
                runtime.soft_cancel_grace_timeout,
                runtime.blobs_dir,
                runtime.attachment_guard,
                runtime.attachment_budget,
                activity,
                Some(caps),
                initial_model,
                initial_permission_mode,
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async move {
            let list_params = SessionListParams {
                cwd: spec.workspace_path.clone(),
                cursor,
                extra: BTreeMap::new(),
            };
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let (conn, mut update_rx) = connect_acp(Arc::clone(&runtime.registry), cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let rpc_res = tokio::select! {
                biased;
                () = runtime.shutdown_token.cancelled() => Err(AcpDriverError::TransportClosed { stderr_summary: None }),
                r = conn.session_list(&list_params) => r,
            };
            let _ = drain_update_rx_nonblocking(&mut update_rx, |_| {});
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
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        Box::pin(async move {
            let mut tracker = PreviewScopeTracker::new(native_session_id.clone());
            let mut seq_counter = 0_u64;
            let mut collector = ExternalPreviewBudget::new();
            let load_params = SessionLoadParams {
                session_id: native_session_id,
                cwd: spec.workspace_path.clone(),
                extra: BTreeMap::new(),
            };
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let (conn, mut update_rx) = connect_acp(Arc::clone(&runtime.registry), cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let (load_res, _) = run_preview_load_loop(
                &conn,
                &mut update_rx,
                &load_params,
                &runtime.shutdown_token,
                &mut tracker,
                &mut seq_counter,
                &mut collector,
            )
            .await;
            close_connection(&conn).await;
            load_res.map_err(|err| map_driver_error(&err))?;
            Ok(collector.finish())
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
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

#[allow(clippy::too_many_arguments)]
async fn run_preview_load_loop(
    conn: &AcpConnection,
    update_rx: &mut mpsc::Receiver<AcpUpdateEvent>,
    load_params: &SessionLoadParams,
    shutdown_token: &CancellationToken,
    tracker: &mut PreviewScopeTracker,
    seq_counter: &mut u64,
    collector: &mut ExternalPreviewBudget,
) -> (Result<(), AcpDriverError>, bool) {
    let mut rx_open = true;
    let mut shutdown_cancelled = false;
    let load_res = {
        let mut load_fut = std::pin::pin!(conn.session_load(load_params));
        // 防死锁关键：connect_acp 内部 update_tx 为有界 256 槽同步通道，
        // 必须在 session_load 执行期间并发读取 update_rx 并于返回后排空尾部通知；
        // 即使预览预算已触顶也必须继续排空通道，确保只读连接可安全归还连接池。
        loop {
            tokio::select! {
                biased;
                () = shutdown_token.cancelled() => {
                    shutdown_cancelled = true;
                    break Err(AcpDriverError::TransportClosed { stderr_summary: None });
                }
                res = &mut load_fut => break res,
                maybe_u = update_rx.recv(), if rx_open => {
                    if let Some(u) = maybe_u {
                        if !collector.should_drop_remaining()
                            && let Some(entry) = translate_update_to_preview(&u, tracker, seq_counter)
                        {
                            let _ = collector.push(entry);
                        }
                    } else {
                        rx_open = false;
                    }
                }
            }
        }
    };
    if rx_open && !shutdown_cancelled {
        rx_open = drain_update_rx_nonblocking(update_rx, |u| {
            if !collector.should_drop_remaining()
                && let Some(entry) = translate_update_to_preview(&u, tracker, seq_counter)
            {
                let _ = collector.push(entry);
            }
        });
    }
    (load_res.map(|_| ()), rx_open)
}

fn drain_update_rx_nonblocking<F>(
    update_rx: &mut mpsc::Receiver<AcpUpdateEvent>,
    mut on_event: F,
) -> bool
where
    F: FnMut(AcpUpdateEvent),
{
    loop {
        match update_rx.try_recv() {
            Ok(event) => on_event(event),
            Err(mpsc::error::TryRecvError::Empty) => return true,
            Err(mpsc::error::TryRecvError::Disconnected) => return false,
        }
    }
}

struct PreviewScopeTracker {
    root_native_id: String,
    known_subagents: HashSet<String>,
}

impl PreviewScopeTracker {
    fn new(root_native_id: String) -> Self {
        Self {
            root_native_id,
            known_subagents: HashSet::new(),
        }
    }

    fn register_delegation(&mut self, child: &str, parent: &str) -> bool {
        if child.trim().is_empty() || parent.trim().is_empty() {
            return false;
        }
        if child == self.root_native_id || child == parent {
            return false;
        }
        if parent != self.root_native_id && !self.known_subagents.contains(parent) {
            return false;
        }
        self.known_subagents.insert(child.to_owned());
        true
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
) -> Result<(InitialActivity, T), AcpDriverError> {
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
    let restored_value = loop {
        tokio::select! {
            biased;
            result = &mut restore => {
                let value = result?;
                while let Ok(event) = updates.try_recv() {
                    if !drain_replay(event) {
                        break;
                    }
                }
                break value;
            }
            event = updates.recv() => {
                let event = event.ok_or_else(|| conn.transport_error())?;
                if !drain_replay(event) {
                    break (&mut restore).await?;
                }
            }
        }
    };
    Ok((activity, restored_value))
}

fn is_dangerous_acp_mode(mode_id: &str) -> bool {
    let lower = mode_id.to_ascii_lowercase();
    lower.contains("bypass")
        || lower.contains("yolo")
        || lower.contains("danger")
        || lower.contains("full-access")
        || lower.contains("full_access")
}

fn absolutize_with_current_dir(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    }
}

fn allocate_fallback_probe_cwd() -> PathBuf {
    let seq = NEXT_FALLBACK_PROBE_CWD_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("auriga-acp-probe-cwd-{}-{seq}", std::process::id()))
}

fn is_in_probe_cooldown(state: &AcpHarnessProbeState, cooldown: Duration, now: Instant) -> bool {
    if cooldown.is_zero() {
        return false;
    }
    state
        .last_failure_at
        .is_some_and(|failed_at| now.saturating_duration_since(failed_at) < cooldown)
}

fn extract_agent_version_summary(conn: &AcpConnection) -> Option<String> {
    let info = conn.negotiated_info();
    info.agent_info.and_then(|agent| {
        let name = agent
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let ver = agent
            .version
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (name, ver) {
            (Some(n), Some(v)) => Some(redact_sensitive_text(&format!("{n} {v}"))),
            (Some(n), None) => Some(redact_sensitive_text(n)),
            (None, Some(v)) => Some(redact_sensitive_text(v)),
            (None, None) => None,
        }
    })
}

/// 同世代非降级合并能力集：当新探测 `models` 或 `permission_modes` 为空时保留同世代既有非空发现。
fn merge_capabilities_preserving_richer(
    existing: Option<&HarnessCapabilities>,
    mut incoming: HarnessCapabilities,
) -> HarnessCapabilities {
    let Some(prev) = existing else {
        return incoming;
    };
    if incoming.models.is_empty() && !prev.models.is_empty() {
        incoming.models.clone_from(&prev.models);
        if incoming.default_model.is_none() {
            incoming.default_model.clone_from(&prev.default_model);
        }
    } else if incoming.default_model.is_none()
        && let Some(ref prev_dm) = prev.default_model
        && incoming.models.iter().any(|m| m == prev_dm)
    {
        incoming.default_model = Some(prev_dm.clone());
    }
    if incoming.permission_modes.is_empty() && !prev.permission_modes.is_empty() {
        incoming.permission_modes.clone_from(&prev.permission_modes);
        if incoming.default_permission_mode.is_none() {
            incoming
                .default_permission_mode
                .clone_from(&prev.default_permission_mode);
        }
    } else if incoming.default_permission_mode.is_none()
        && let Some(ref prev_dpm) = prev.default_permission_mode
        && incoming.permission_modes.iter().any(|m| m.id == *prev_dpm)
    {
        incoming.default_permission_mode = Some(prev_dpm.clone());
    }
    incoming
}

fn build_acp_capabilities(discovered: &AcpDiscoveredSessionConfig) -> HarnessCapabilities {
    let mut models = discovered.models.clone();
    let default_model = discovered
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|dm| !dm.is_empty())
        .map(str::to_owned);
    if let Some(ref dm) = default_model
        && !models.iter().any(|m| m == dm)
    {
        models.push(dm.clone());
    }

    let permission_modes: Vec<HarnessPermissionModeWire> = discovered
        .modes
        .iter()
        .map(|mode| HarnessPermissionModeWire {
            id: mode.id.clone(),
            label: mode.label.clone(),
            description: mode.description.clone(),
            dangerous: is_dangerous_acp_mode(&mode.id),
        })
        .collect();
    let default_permission_mode = discovered
        .default_mode
        .as_deref()
        .map(str::trim)
        .filter(|dm| !dm.is_empty())
        .filter(|dm| permission_modes.iter().any(|m| m.id == *dm))
        .map(str::to_owned);

    HarnessCapabilities {
        driver_track: DriverTrackWire::StandardAcp,
        supports_effort: false,
        supported_efforts: Vec::new(),
        models,
        default_model,
        permission_modes,
        default_permission_mode,
        ..HarnessCapabilities::default()
    }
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
    root_session_id: Option<String>,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    activity: InitialActivity,
    session_capabilities: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    initial_permission_mode: Option<String>,
) -> OpenedHarnessSession {
    let requested_version = AcpProtocolGeneration::preferred_highest().as_u32();
    let selected_version = conn.protocol_generation().as_u32();
    tracing::debug!(requested_version, selected_version, "acp_negotiated");
    let (prompt_tx, prompt_rx) = mpsc::channel(16);
    let submission = Arc::new(Mutex::new(PromptSubmission::Ready));
    let native_session_id = route.id.clone();
    let pending_permissions_rx = conn.subscribe_pending_permissions();
    let prompt_capabilities = conn.prompt_capabilities();
    let (soft_cancel_tx, soft_cancel_rx) = watch::channel(0_u64);
    let pump = AcpSessionPump {
        conn: Arc::clone(&conn),
        route,
        update_rx,
        events_tx: events_tx.clone(),
        turn_idle_timeout,
        approval_timeout,
        soft_cancel_grace_timeout,
        soft_cancel_rx,
        soft_cancel_baseline: 0,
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
        root_session_id,
        prompt_tx,
        submission,
        soft_cancel_tx,
        stop,
        pump_task: Mutex::new(Some(pump_task)),
        blobs_dir,
        attachment_guard,
        attachment_budget,
        prompt_capabilities,
    });
    OpenedHarnessSession {
        native_session_id: Some(native_session_id),
        handle,
        events: events_rx,
        session_capabilities,
        initial_model,
        initial_permission_mode,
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
    root_session_id: Option<String>,
    prompt_tx: mpsc::Sender<PromptRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    soft_cancel_tx: watch::Sender<u64>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<bool>>>,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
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
        let root_session_id = self.root_session_id.clone();
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let prompt_capabilities = self.prompt_capabilities;
        Box::pin(async move {
            let blocks = if attachment_blob_ids.is_empty() {
                let block = build_text_prompt_block(&text)?;
                let blocks = vec![block];
                validate_outgoing_prompt_frame_len(
                    &native_session_id,
                    &blocks,
                    attachment_budget.max_outgoing_frame_bytes,
                )?;
                blocks
            } else {
                tokio::task::spawn_blocking(move || {
                    build_prompt_blocks_with_attachments(
                        &native_session_id,
                        root_session_id.as_deref(),
                        &text,
                        &attachment_blob_ids,
                        blobs_dir.as_deref(),
                        attachment_guard.as_deref(),
                        prompt_capabilities,
                        attachment_budget,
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

    fn set_session_config<'a>(
        &'a self,
        model: Option<&'a str>,
        permission_mode: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        let model = model.map(str::to_owned);
        let permission_mode = permission_mode.map(str::to_owned);
        Box::pin(async move {
            if model.is_none() && permission_mode.is_none() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let normalized_mode = match permission_mode {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(ContractErrorCategory::InvalidRequest);
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let normalized_model = match model {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(ContractErrorCategory::InvalidRequest);
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            if let Some(mode_id) = normalized_mode {
                self.conn
                    .session_set_mode(&SessionSetModeParams {
                        session_id: self.native_session_id.clone(),
                        mode_id,
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map_err(|err| map_driver_error(&err))?;
            }
            if let Some(model_id) = normalized_model {
                self.conn
                    .session_set_model(&SessionSetModelParams {
                        session_id: self.native_session_id.clone(),
                        model_id,
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map_err(|err| map_driver_error(&err))?;
            }
            Ok(())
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
            self.soft_cancel_tx.send_modify(|seq| {
                *seq = seq.wrapping_add(1);
            });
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
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    soft_cancel_rx: watch::Receiver<u64>,
    soft_cancel_baseline: u64,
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
        if let Some(signal) = err.risk_signal() {
            return Self {
                category: map_risk_signal_to_category(signal),
                message: safe_risk_notice(signal).to_owned(),
            };
        }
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
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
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

    async fn emit_warning_cleared_if_needed(&self, transition: WatchdogWarningTransition) -> bool {
        if transition == WatchdogWarningTransition::Cleared {
            self.send_event(HarnessStreamEvent::TurnIdleWarningCleared)
                .await
        } else {
            true
        }
    }

    async fn handle_watchdog_deadline(
        &self,
        watchdog: &mut TurnIdleWatchdog,
    ) -> Result<bool, AcpDriverError> {
        match watchdog.on_deadline_elapsed() {
            WatchdogDeadlineOutcome::SoftIdleWarning(warning) => {
                tracing::debug!(
                    idle_secs = warning.idle_secs,
                    "acp_turn_idle_warning_emitted"
                );
                Ok(self
                    .send_event(HarnessStreamEvent::TurnIdleWarning { warning })
                    .await)
            }
            WatchdogDeadlineOutcome::FatalApprovalTimeout(err) => Err(err),
            WatchdogDeadlineOutcome::Noop => Ok(true),
        }
    }

    async fn drain_foreground(
        &mut self,
        preceding: Vec<HarnessStreamEvent>,
    ) -> Result<bool, AcpDriverError> {
        if !self.forward_preceding(preceding).await {
            return Ok(false);
        }
        let initial_pending = *self.pending_permissions_rx.borrow_and_update();
        let mut watchdog = TurnIdleWatchdog::new(
            self.turn_idle_timeout,
            self.approval_timeout,
            initial_pending,
        );
        let idle_sleep = tokio::time::sleep_until(watchdog.sleep_deadline());
        tokio::pin!(idle_sleep);
        let mut watch_open = true;
        let mut grace_deadline = (*self.soft_cancel_rx.borrow_and_update()
            != self.soft_cancel_baseline)
            .then(|| tokio::time::Instant::now() + self.soft_cancel_grace_timeout);
        let mut soft_cancel_open = true;

        // 即使被本地取消，延迟中的新提示词也需等待旧前台活动回到 idle；期间受看门狗与软取消宽限期控制。
        while self.foreground_active {
            tokio::select! {
                biased;
                update = self.update_rx.recv() => {
                    let update = update.ok_or_else(|| self.conn.transport_error())?;
                    let mapped = self.map_update_with_ownership(&update, None)?;
                    if mapped.owned {
                        if !self
                            .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                            .await
                        {
                            return Ok(false);
                        }
                        idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                    }
                    for event in mapped.events.into_iter().flatten() {
                        if !self.send_event(event).await {
                            return Ok(false);
                        }
                    }
                }
                changed = self.pending_permissions_rx.changed(), if watch_open => {
                    match changed {
                        Ok(()) => {
                            let count = *self.pending_permissions_rx.borrow_and_update();
                            if !self
                                .emit_warning_cleared_if_needed(watchdog.sync_pending_approvals(count))
                                .await
                            {
                                return Ok(false);
                            }
                            idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                        }
                        Err(_) => watch_open = false,
                    }
                }
                changed = self.soft_cancel_rx.changed(), if grace_deadline.is_none() && soft_cancel_open => {
                    match changed {
                        Ok(()) => {
                            if *self.soft_cancel_rx.borrow_and_update() != self.soft_cancel_baseline {
                                grace_deadline = Some(
                                    tokio::time::Instant::now() + self.soft_cancel_grace_timeout,
                                );
                            }
                        }
                        Err(_) => soft_cancel_open = false,
                    }
                }
                () = async {
                    if let Some(deadline) = grace_deadline {
                        tokio::time::sleep_until(deadline).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }, if grace_deadline.is_some() => {
                    tracing::warn!("acp_soft_cancel_grace_expired_in_drain");
                    return Err(AcpDriverError::Timeout {
                        operation: "ACP 软取消宽限期超时，已强杀受管进程组",
                    });
                }
                () = &mut idle_sleep, if watchdog.is_timer_armed() => {
                    if !self.handle_watchdog_deadline(&mut watchdog).await? {
                        return Ok(false);
                    }
                }
            }
        }
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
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
        let initial_pending = *self.pending_permissions_rx.borrow_and_update();
        let mut watchdog = TurnIdleWatchdog::new(
            self.turn_idle_timeout,
            self.approval_timeout,
            initial_pending,
        );
        let idle_sleep = tokio::time::sleep_until(watchdog.sleep_deadline());
        tokio::pin!(idle_sleep);
        let mut watch_open = true;
        let mut grace_deadline = (*self.soft_cancel_rx.borrow_and_update()
            != self.soft_cancel_baseline)
            .then(|| tokio::time::Instant::now() + self.soft_cancel_grace_timeout);
        let mut soft_cancel_open = true;

        loop {
            tokio::select! {
                biased;
                update = self.update_rx.recv() => {
                    let Some(update) = update else {
                        return self
                            .finish_turn_on_update_eof(
                                waiting_response,
                                response.as_mut(),
                                v2.as_mut(),
                                &mut watchdog,
                            )
                            .await;
                    };
                    if self.observe_with_ownership(&update, v2.as_mut()).await? {
                        let _ = self
                            .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                            .await;
                        idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                    }
                }
                changed = self.pending_permissions_rx.changed(), if watch_open => {
                    match changed {
                        Ok(()) => {
                            let count = *self.pending_permissions_rx.borrow_and_update();
                            let _ = self
                                .emit_warning_cleared_if_needed(watchdog.sync_pending_approvals(count))
                                .await;
                            idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                        }
                        Err(_) => watch_open = false,
                    }
                }
                changed = self.soft_cancel_rx.changed(), if grace_deadline.is_none() && soft_cancel_open => {
                    match changed {
                        Ok(()) => {
                            if *self.soft_cancel_rx.borrow_and_update() != self.soft_cancel_baseline {
                                grace_deadline = Some(
                                    tokio::time::Instant::now() + self.soft_cancel_grace_timeout,
                                );
                            }
                        }
                        Err(_) => soft_cancel_open = false,
                    }
                }
                () = async {
                    if let Some(deadline) = grace_deadline {
                        tokio::time::sleep_until(deadline).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }, if grace_deadline.is_some() => {
                    tracing::warn!("acp_soft_cancel_grace_expired_in_turn");
                    return Err(AcpDriverError::Timeout {
                        operation: "ACP 软取消宽限期超时，已强杀受管进程组",
                    });
                }
                result = &mut response, if waiting_response => {
                    waiting_response = false;
                    if let Some(stop_reason) = self
                        .handle_prompt_response(result, v2.as_mut(), &mut watchdog)
                        .await?
                    {
                        return Ok(stop_reason);
                    }
                    idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                }
                () = &mut idle_sleep, if watchdog.is_timer_armed() => {
                    let _ = self.handle_watchdog_deadline(&mut watchdog).await?;
                }
            }
            if let Some(stop_reason) = v2
                .as_ref()
                .and_then(|turn| turn.terminal(self.foreground_active))
            {
                tracing::debug!(stop_reason, "acp_turn_finished");
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(stop_reason.to_owned());
            }
        }
    }

    /// 更新通道提前关闭时收口尚在等待的 `session/prompt` 响应，避免截断对端风控或结束响应。
    async fn finish_turn_on_update_eof(
        &mut self,
        waiting_response: bool,
        response: std::pin::Pin<
            &mut impl Future<Output = Result<AcpPromptResponse, AcpDriverError>>,
        >,
        mut v2: Option<&mut V2Turn>,
        watchdog: &mut TurnIdleWatchdog,
    ) -> Result<String, AcpDriverError> {
        if waiting_response {
            let result = response.await;
            if let Some(stop_reason) = self
                .handle_prompt_response(result, v2.as_deref_mut(), watchdog)
                .await?
            {
                return Ok(stop_reason);
            }
            if let Some(stop_reason) = v2
                .as_deref()
                .and_then(|turn| turn.terminal(self.foreground_active))
            {
                tracing::debug!(stop_reason, "acp_turn_finished");
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(stop_reason.to_owned());
            }
        }
        Err(self.conn.transport_error())
    }

    /// 排空伴随 `session/prompt` 响应同时到达的更新，并推进 ACP v1/v2 回合状态机。
    async fn handle_prompt_response(
        &mut self,
        result: Result<AcpPromptResponse, AcpDriverError>,
        mut v2: Option<&mut V2Turn>,
        watchdog: &mut TurnIdleWatchdog,
    ) -> Result<Option<String>, AcpDriverError> {
        let mut saw_owned = false;
        for _ in 0..self.update_rx.len() {
            if let Ok(update) = self.update_rx.try_recv()
                && self
                    .observe_with_ownership(&update, v2.as_deref_mut())
                    .await?
            {
                saw_owned = true;
            }
        }
        match result {
            Ok(AcpPromptResponse::Finished(finished)) => {
                self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
                return Ok(Some(finished.stop_reason));
            }
            Ok(AcpPromptResponse::Inserted(inserted)) => {
                let turn = v2.ok_or(AcpDriverError::InvalidPayload {
                    context: "ACP v1 收到 v2 提示词确认",
                })?;
                tracing::debug!("acp_prompt_inserted");
                turn.message_stops
                    .retain(|id, _| id == &inserted.message_id);
                turn.unconfirmed_message_bytes = turn.message_stops.keys().map(String::len).sum();
                turn.inserted_id = Some(inserted.message_id);
                let _ = self
                    .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                    .await;
            }
            Err(AcpDriverError::JsonRpcError { code: -32800, .. }) if v2.is_some() => {
                if let Some(turn) = v2 {
                    turn.cancelled_before_insertion = true;
                }
                let _ = self
                    .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                    .await;
            }
            Err(err) => return Err(err),
        }
        if saw_owned {
            let _ = self
                .emit_warning_cleared_if_needed(watchdog.reset_on_activity())
                .await;
        }
        Ok(None)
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
                if child.is_some_and(|child| !self.route.owns_subagent(child)) {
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

fn parse_acp_plan_status(raw: Option<&str>) -> PlanChecklistItemStatus {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return PlanChecklistItemStatus::Pending;
    };
    match s.to_ascii_lowercase().as_str() {
        "pending" | "todo" | "not_started" => PlanChecklistItemStatus::Pending,
        "in_progress" | "inprogress" | "running" | "active" => PlanChecklistItemStatus::InProgress,
        "completed" | "done" => PlanChecklistItemStatus::Completed,
        _ => PlanChecklistItemStatus::Unknown,
    }
}

fn extract_acp_text_from_value(val: &Value) -> Option<String> {
    let content = val.get("content");
    content
        .and_then(|block| block.get("text"))
        .and_then(Value::as_str)
        .or_else(|| content.and_then(Value::as_str))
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
        .filter(|text| !text.is_empty())
}

fn parse_markdown_checklist(raw: &str) -> Vec<PlanChecklistItem> {
    let mut items = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let rest_and_status = if let Some(rest) = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
        {
            Some((PlanChecklistItemStatus::Pending, rest))
        } else {
            trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("* [x] "))
                .or_else(|| trimmed.strip_prefix("* [X] "))
                .map(|rest| (PlanChecklistItemStatus::Completed, rest))
        };
        if let Some((status, rest)) = rest_and_status {
            let text = rest.trim();
            if !text.is_empty() {
                let id = format!("step-{}", items.len() + 1);
                items.push(PlanChecklistItem {
                    id,
                    text: text.to_owned(),
                    status,
                });
            }
        }
    }
    items
}

fn translate_acp_plan_update(val: &Value, scope_sub: Option<&str>) -> Option<HarnessStreamEvent> {
    let plan_obj = val.get("plan").and_then(Value::as_object);
    let get_field = |key: &str| -> Option<&Value> {
        plan_obj
            .and_then(|obj| obj.get(key))
            .or_else(|| val.get(key))
    };

    let title = non_empty_trimmed(get_field("title"))
        .or_else(|| non_empty_trimmed(get_field("explanation")))
        .or_else(|| non_empty_trimmed(get_field("summary")))
        .map(str::to_owned);

    let entries_opt = get_field("entries")
        .or_else(|| get_field("items"))
        .or_else(|| get_field("steps"))
        .and_then(Value::as_array);

    if let Some(entries) = entries_opt {
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            let Some(text) = entry
                .get("content")
                .and_then(|c| c.as_str().or_else(|| c.get("text").and_then(Value::as_str)))
                .or_else(|| entry.get("text").and_then(Value::as_str))
                .or_else(|| entry.get("step").and_then(Value::as_str))
                .or_else(|| entry.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let id = non_empty_trimmed(entry.get("id"))
                .map_or_else(|| format!("step-{}", items.len() + 1), str::to_owned);
            let status = parse_acp_plan_status(entry.get("status").and_then(Value::as_str));
            items.push(PlanChecklistItem {
                id,
                text: text.to_owned(),
                status,
            });
        }
        tracing::debug!(
            item_count = items.len(),
            has_title = title.is_some(),
            "acp_plan_checklist_mapped"
        );
        return Some(HarnessStreamEvent::PlanChecklist {
            subagent_session_id: scope_sub.map(str::to_owned),
            payload: PlanChecklistPayload { title, items },
        });
    }

    let raw_text = plan_obj
        .and_then(|obj| obj.get("content").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| extract_acp_text_from_value(val));
    if let Some(ref raw) = raw_text {
        let md_items = parse_markdown_checklist(raw);
        if !md_items.is_empty() {
            tracing::debug!(
                item_count = md_items.len(),
                has_title = title.is_some(),
                "acp_plan_checklist_markdown_mapped"
            );
            return Some(HarnessStreamEvent::PlanChecklist {
                subagent_session_id: scope_sub.map(str::to_owned),
                payload: PlanChecklistPayload {
                    title,
                    items: md_items,
                },
            });
        }
    }

    None
}

fn translate_acp_update(
    val: &Value,
    update_kind: Option<&str>,
    scope_sub: Option<&str>,
    seq_counter: &mut u64,
) -> Option<HarnessStreamEvent> {
    if matches!(update_kind, Some("plan" | "plan_update"))
        && let Some(plan_ev) = translate_acp_plan_update(val, scope_sub)
    {
        return Some(plan_ev);
    }

    let kind = match update_kind {
        Some("agent_thought" | "agent_thought_chunk" | "plan" | "plan_update") => {
            TimelineItemKind::ReasoningBlock
        }
        Some("tool_call" | "tool_call_update" | "tool_call_content_chunk") => {
            TimelineItemKind::ToolCall
        }
        Some("user_message" | "user_message_chunk") => TimelineItemKind::UserPrompt,
        _ => TimelineItemKind::AssistantMessage,
    };

    let text = extract_acp_text_from_value(val);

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
    tracker: &mut PreviewScopeTracker,
    seq_counter: &mut u64,
) -> Option<ExternalPreviewEntry> {
    let event_sid = event.session_id.trim();
    if event_sid.is_empty() {
        return None;
    }
    let scope_sub = if event_sid == tracker.root_native_id {
        None
    } else if tracker.known_subagents.contains(event_sid) {
        Some(event_sid)
    } else {
        return None;
    };
    let Ok(val) = serde_json::from_str::<Value>(event.update.get()) else {
        return None;
    };
    let update_kind = val.get("sessionUpdate").and_then(Value::as_str);
    if matches!(update_kind, Some("state_update" | "subagent_turn_finished")) {
        return None;
    }
    let mapped = if update_kind == Some("subagent_delegated") {
        let child = subagent_id(&val)?;
        let parent = delegation_parent(&val, event_sid);
        if !tracker.register_delegation(child, parent) {
            return None;
        }
        translate_subagent_delegated(&val, Some(child), parent, scope_sub, seq_counter)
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
        HarnessStreamEvent::PlanChecklist {
            subagent_session_id,
            payload,
        } => {
            let summary = payload
                .items
                .iter()
                .map(|item| {
                    let mark = match item.status {
                        PlanChecklistItemStatus::Completed => "[x]",
                        PlanChecklistItemStatus::InProgress => "[~]",
                        PlanChecklistItemStatus::Pending | PlanChecklistItemStatus::Unknown => {
                            "[ ]"
                        }
                    };
                    format!("{mark} {}", redact_sensitive_text(&item.text))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let is_complete = !payload.items.is_empty()
                && payload
                    .items
                    .iter()
                    .all(|item| item.status == PlanChecklistItemStatus::Completed);
            Some(ExternalPreviewEntry {
                kind: TimelineItemKind::PlanChecklist,
                text: summary,
                is_complete,
                subagent_session_id,
            })
        }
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

fn build_acp_elicitation_router(
    native_root: Arc<OnceLock<NativeSessionRoute>>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    publication_timeout: Duration,
) -> auriga_harness_driver::AcpElicitationRouter {
    let root_events = events_tx.clone();
    let root_cb: AcpElicitationCallback = Arc::new(move |req| {
        let events_tx = root_events.clone();
        Box::pin(async move { forward_elicitation_request(req, events_tx, None).await })
    });
    let child_root = Arc::clone(&native_root);
    let child_cb: AcpElicitationCallback = Arc::new(move |req| {
        let events_tx = events_tx.clone();
        let child_root = Arc::clone(&child_root);
        Box::pin(async move {
            let Some(mut published) = child_root
                .get()
                .and_then(|root| root.subagent_publication(&req.params.session_id))
            else {
                return DriverElicitationDecision::Cancelled;
            };
            if !tokio::time::timeout(publication_timeout, published.wait_for(|sent| *sent))
                .await
                .is_ok_and(|result| result.is_ok())
            {
                return DriverElicitationDecision::Cancelled;
            }
            let subagent_session_id = req.params.session_id.clone();
            forward_elicitation_request(req, events_tx, Some(subagent_session_id)).await
        })
    });
    Arc::new(move |req| {
        let session_id = req.session_id.trim();
        if session_id.is_empty() {
            return None;
        }
        let root = native_root.get()?;
        if root.id == session_id {
            Some(Arc::clone(&root_cb))
        } else if root.owns_subagent(session_id) {
            Some(Arc::clone(&child_cb))
        } else {
            None
        }
    })
}

fn attach_acp_diagnostic_observers(
    cfg: &mut AcpLaunchConfig,
    native_root: &Arc<OnceLock<NativeSessionRoute>>,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
) {
    let unk_root = Arc::clone(native_root);
    let unk_events = events_tx.downgrade();
    cfg.unknown_reverse_request_observer = Some(Arc::new(move |notice| {
        let Some(tx) = unk_events.upgrade() else {
            return;
        };
        match resolve_acp_notice_target(&unk_root, notice.native_session_id.as_deref()) {
            NoticeRouteTarget::Root => {
                let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                    subagent_session_id: None,
                    method: notice.method,
                });
            }
            NoticeRouteTarget::Subagent(sub) => {
                let _ = tx.try_send(HarnessStreamEvent::UnsupportedReverseRequest {
                    subagent_session_id: Some(sub),
                    method: notice.method,
                });
            }
            NoticeRouteTarget::Ignore => {}
        }
    }));
    let blocked_root = Arc::clone(native_root);
    let blocked_events = events_tx.downgrade();
    cfg.blocked_url_auth_observer = Some(Arc::new(move |notice| {
        let Some(tx) = blocked_events.upgrade() else {
            return;
        };
        match resolve_acp_notice_target(&blocked_root, notice.native_session_id.as_deref()) {
            NoticeRouteTarget::Root => {
                let _ = tx.try_send(HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id: None,
                    summary: notice.reason.safe_summary().to_owned(),
                });
            }
            NoticeRouteTarget::Subagent(sub) => {
                let _ = tx.try_send(HarnessStreamEvent::BlockedExternalUrlAuth {
                    subagent_session_id: Some(sub),
                    summary: notice.reason.safe_summary().to_owned(),
                });
            }
            NoticeRouteTarget::Ignore => {}
        }
    }));
}

enum NoticeRouteTarget {
    Root,
    Subagent(String),
    Ignore,
}

fn resolve_acp_notice_target(
    native_root: &Arc<OnceLock<NativeSessionRoute>>,
    native_session_id: Option<&str>,
) -> NoticeRouteTarget {
    let trimmed = native_session_id.map(str::trim).filter(|s| !s.is_empty());
    let Some(sid) = trimmed else {
        return NoticeRouteTarget::Root;
    };
    let Some(root) = native_root.get() else {
        return NoticeRouteTarget::Ignore;
    };
    if root.id == sid {
        NoticeRouteTarget::Root
    } else if root.owns_subagent(sid) {
        NoticeRouteTarget::Subagent(sid.to_owned())
    } else {
        NoticeRouteTarget::Ignore
    }
}

async fn forward_elicitation_request(
    req: AcpElicitationRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> DriverElicitationDecision {
    let seq = NEXT_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_{seq}");
    let (wire_questions, allow_custom_input, url_auth) = match req.payload {
        AcpElicitationPayload::Form {
            questions,
            allow_custom_input,
        } => (
            driver_questions_to_wire(&questions),
            allow_custom_input,
            None,
        ),
        AcpElicitationPayload::UrlAuth {
            validated_url,
            message,
            ..
        } => {
            let wire = ElicitationUrlAuthWire {
                scheme: validated_url.scheme().to_owned(),
                display_origin: validated_url.display_origin().to_owned(),
                display_host: validated_url.display_host().to_owned(),
                display_path: validated_url.display_path().to_owned(),
                has_query_params: validated_url.has_query_params(),
                message,
                browser_opened: false,
            };
            (
                Vec::new(),
                false,
                Some(HarnessElicitationUrlAuth {
                    wire,
                    raw_url: validated_url.as_str().to_owned(),
                }),
            )
        }
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
        elicitation_id: elicitation_id.clone(),
        subagent_session_id,
        questions: wire_questions,
        allow_custom_input,
        url_auth,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return DriverElicitationDecision::Cancelled;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::ElicitationCancelled { elicitation_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(decision) => harness_decision_to_driver(decision),
        Err(_) => DriverElicitationDecision::Cancelled,
    }
}

fn map_driver_error(err: &AcpDriverError) -> ContractErrorCategory {
    if let Some(signal) = err.risk_signal() {
        return map_risk_signal_to_category(signal);
    }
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

/// 数学完备的零分配字节预筛：
/// 仅当存在 `"subagent_"` 或存在除 ANSI ESC (`\u001b` / `\u001B`) 之外的 `\u00` 转义时返回 `true`。
#[must_use]
fn may_contain_delegation_escape(raw: &str) -> bool {
    if raw.contains("subagent_") {
        return true;
    }
    let bytes = raw.as_bytes();
    let mut i = 0_usize;
    while i + 3 < bytes.len() {
        if bytes[i] == b'\\' && bytes[i + 1] == b'u' && bytes[i + 2] == b'0' && bytes[i + 3] == b'0'
        {
            if i + 5 < bytes.len() && bytes[i + 4] == b'1' && matches!(bytes[i + 5], b'b' | b'B') {
                i += 6;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

/// 手动实现 JSON last-wins 语义与未知字段零分配跳过的委托探针。
struct DelegationUpdateProbe<'a> {
    session_update: Option<&'a RawValue>,
    session_id: Option<&'a RawValue>,
    subagent_session_id: Option<&'a RawValue>,
    child_session_id: Option<&'a RawValue>,
    parent_session_id: Option<&'a RawValue>,
}

impl<'de> Deserialize<'de> for DelegationUpdateProbe<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProbeVisitor;

        impl<'de> Visitor<'de> for ProbeVisitor {
            type Value = DelegationUpdateProbe<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON object for delegation update probe")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut probe = DelegationUpdateProbe {
                    session_update: None,
                    session_id: None,
                    subagent_session_id: None,
                    child_session_id: None,
                    parent_session_id: None,
                };
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    match key.as_ref() {
                        "sessionUpdate" => probe.session_update = Some(map.next_value()?),
                        "sessionId" => probe.session_id = Some(map.next_value()?),
                        "subagentSessionId" => probe.subagent_session_id = Some(map.next_value()?),
                        "childSessionId" => probe.child_session_id = Some(map.next_value()?),
                        "parentSessionId" => probe.parent_session_id = Some(map.next_value()?),
                        _ => {
                            let _: IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(probe)
            }
        }

        deserializer.deserialize_map(ProbeVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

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
        use crate::harness_adapter::{HarnessRegistryConfig, HostHarnessAdapter};
        use auriga_platform::process::ManagedProcessRegistry;
        let reg = ManagedProcessRegistry::new();
        let adapter = HostHarnessAdapter::new(Arc::clone(&reg), HarnessRegistryConfig::new());
        assert_eq!(adapter.turn_idle_timeout(), Duration::from_secs(600));
        assert!(adapter.approval_timeout().is_none());

        let clamped = adapter
            .with_turn_idle_timeout(Duration::ZERO)
            .with_suspend_timeout_during_approval(false);
        assert_eq!(clamped.turn_idle_timeout(), Duration::from_millis(1));
        assert_eq!(clamped.approval_timeout(), Some(Duration::from_millis(1)));
    }

    #[test]
    fn acp_024_observe_delegation_prefilter_unicode_mixed_and_malformed_parity() {
        let route_v2 =
            NativeSessionRoute::new("root-1".to_owned(), AcpProtocolGeneration::V2, true);

        // 1) 普通流式更新（含大体积 ANSI \u001b 与非 ASCII \u4e2d 转义）短路放行且不误注册。
        let big_ansi = format!(
            r#"{{"sessionUpdate":"tool_call_update","content":{{"text":"\u001b[38;5;196m{}\u4e2d\u001B[0m"}}}}"#,
            "X".repeat(128 * 1024)
        );
        assert!(!may_contain_delegation_escape(&big_ansi));
        for normal in [
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}}"#,
            r#"{"sessionUpdate":"agent_thought_chunk","text":"thinking"}"#,
            r#"{"sessionUpdate":"tool_call","toolCallId":"tc-1"}"#,
            r#"{"sessionUpdate":"state_update","state":"running"}"#,
            r#"{"sessionUpdate":"user_message_chunk","messageId":"u1"}"#,
            big_ansi.as_str(),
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

        // 3) 大体积 ANSI \u001b + 尾部重复键（含 Unicode 转义覆写键名与值）按 JSON last-wins 无损识别。
        let dup_overwrite = format!(
            r#"{{"sessionUpdate":"agent_message_chunk","meta":{{"sessionUpdate":"tool_call"}},"content":{{"text":"\u001b[32m{}\u001b[0m"}},"\u0073essionUpdate":"\u0073ubagent_update","sessionId":"child-dup-uni"}}"#,
            "Y".repeat(64 * 1024)
        );
        assert!(may_contain_delegation_escape(&dup_overwrite));
        route_v2.observe_delegation(&update_event("root-1", &dup_overwrite));
        assert!(route_v2.owns_standard_child("child-dup-uni", "root-1"));

        // 4) 同帧混杂非字符串/null/对象干扰字段时依然不丢失有效委派。
        route_v2.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_delegated","sessionId":123,"parentSessionId":null,"meta":{"arr":[1,true]},"subagentSessionId":" child-mixed "}"#,
        ));
        assert!(route_v2.owns_subagent("child-mixed"));

        // 5) 畸形边界：缺失/空串/纯空白/数字子ID/同名根/未知父会话均不得注册。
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
    fn sess_016_preview_scope_tracker_isolates_cross_session_and_rejects_self_loops() {
        let mut tracker = PreviewScopeTracker::new("ext-b".to_owned());
        let mut seq = 0_u64;

        // 1) 空白、前次会话 A、未声明第三方 session_id 均必须丢弃。
        for noise_sid in ["", "   ", "ext-a", "ext-stranger"] {
            let ev = update_event(
                noise_sid,
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"leak"}}"#,
            );
            assert!(
                translate_update_to_preview(&ev, &mut tracker, &mut seq).is_none(),
                "跨会话或空白 session_id 不得泄露：{noise_sid}"
            );
        }

        // 2) 自环、缺少 child 或非法未声明父节点的 subagent_delegated 必须直接丢弃返回 None。
        for bad_deleg in [
            r#"{"sessionUpdate":"subagent_delegated","title":"missing child"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"   "}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"ext-b","parentSessionId":"ext-b"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-self","parentSessionId":"sub-self"}"#,
            r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-bad-parent","parentSessionId":"unknown-parent"}"#,
        ] {
            let ev = update_event("ext-b", bad_deleg);
            assert!(
                translate_update_to_preview(&ev, &mut tracker, &mut seq).is_none(),
                "自环或非法父节点委派必须直接丢弃：{bad_deleg}"
            );
        }
        assert!(tracker.known_subagents.is_empty());

        // 3) 合法委派注册子会话，且后续该子会话输出与嵌套委派被准确放行。
        let deleg = translate_update_to_preview(
            &update_event(
                "ext-b",
                r#"{"sessionUpdate":"subagent_delegated","subagentSessionId":"sub-1","parentSessionId":"ext-b","title":"Research","status":"running"}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("合法委派必须保留");
        assert_eq!(deleg.kind, TimelineItemKind::SubagentDelegation);
        assert_eq!(deleg.subagent_session_id.as_deref(), Some("sub-1"));

        let child_msg = translate_update_to_preview(
            &update_event(
                "sub-1",
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"sub-reply"}}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("已委派子会话消息必须放行");
        assert_eq!(child_msg.subagent_session_id.as_deref(), Some("sub-1"));
        assert_eq!(child_msg.text, "sub-reply");

        let root_msg = translate_update_to_preview(
            &update_event(
                "ext-b",
                r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"root-reply"}}"#,
            ),
            &mut tracker,
            &mut seq,
        )
        .expect("根会话消息必须放行");
        assert_eq!(root_msg.subagent_session_id, None);
        assert_eq!(root_msg.text, "root-reply");
    }

    #[test]
    fn sess_016_try_recv_nonblocking_drain() {
        let (tx, mut rx) = mpsc::channel::<AcpUpdateEvent>(8);
        tx.try_send(update_event(
            "ext-b",
            r#"{"sessionUpdate":"agent_message_chunk","text":"stale"}"#,
        ))
        .expect("send stale");
        let mut drained = Vec::new();
        assert!(drain_update_rx_nonblocking(&mut rx, |u| drained.push(u)));
        assert_eq!(drained.len(), 1);
        assert!(drain_update_rx_nonblocking(&mut rx, |_| {}));
        drop(tx);
        assert!(!drain_update_rx_nonblocking(&mut rx, |_| {}));
    }

    #[test]
    fn agy_registry_priority_and_unbounded_subagent_delegation() {
        let cfg = HarnessRegistryConfig::from_lookup(|k| match k {
            "AURIGA_AGY_ACP_CMD" => Some("/opt/google/agy".to_owned()),
            _ => None,
        });
        let spec = cfg.get("agy").expect("agy registered");
        assert_eq!(spec.program, PathBuf::from("/opt/google/agy"));
        assert_eq!(spec.args, vec![OsString::from("acp")]);

        let cfg_custom_args = HarnessRegistryConfig::from_lookup(|k| match k {
            "AURIGA_AGY_ACP_CMD" => Some("/opt/google/agy".to_owned()),
            "AURIGA_AGY_ACP_ARGS" => Some("--flag1 --flag2".to_owned()),
            _ => None,
        });
        assert_eq!(
            cfg_custom_args.get("agy").expect("agy").args,
            vec![OsString::from("--flag1"), OsString::from("--flag2")]
        );

        // 清退深度与速率拦截后，超过第 3 层的合法嵌套与超过 16 次突发委派均全部放行。
        let route = NativeSessionRoute::new("root-1".to_owned(), AcpProtocolGeneration::V2, true);
        route.observe_delegation(&update_event(
            "root-1",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d1","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d1",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d2","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d2",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d3","state":{"state":"running"}}"#,
        ));
        route.observe_delegation(&update_event(
            "sub-d3",
            r#"{"sessionUpdate":"subagent_update","sessionId":"sub-d4-nested","state":{"state":"running"}}"#,
        ));
        assert!(route.owns_subagent("sub-d1"));
        assert!(route.owns_subagent("sub-d2"));
        assert!(route.owns_subagent("sub-d3"));
        assert!(
            route.owns_subagent("sub-d4-nested"),
            "超过第 3 层的合法嵌套子代理委派应直接放行"
        );

        for idx in 4..=20 {
            let payload = format!(
                r#"{{"sessionUpdate":"subagent_update","sessionId":"sub-burst-{idx}","state":{{"state":"running"}}}}"#
            );
            route.observe_delegation(&update_event("root-1", &payload));
            assert!(
                route.owns_subagent(&format!("sub-burst-{idx}")),
                "第 {idx} 次合法突发子代理委派应当无拦截放行"
            );
        }
    }

    #[test]
    fn acp_042_translate_update_to_preview_maps_plan_checklist_and_redacts() {
        let mut tracker = PreviewScopeTracker::new("ext-plan".to_owned());
        let mut seq = 0_u64;
        let ev = update_event(
            "ext-plan",
            r#"{"sessionUpdate":"plan_update","plan":{"title":"Secret","entries":[{"content":"Bearer sk-1234567890abcdef","status":"completed"},{"content":"检查配置","status":"in_progress"}]}}"#,
        );
        let preview =
            translate_update_to_preview(&ev, &mut tracker, &mut seq).expect("preview entry");
        assert_eq!(preview.kind, TimelineItemKind::PlanChecklist);
        assert!(!preview.is_complete);
        assert!(preview.text.contains("[x] "));
        assert!(preview.text.contains("[~] 检查配置"));
        assert!(!preview.text.contains("sk-1234567890abcdef"));
    }

    #[test]
    fn acp_042_plain_text_plan_update_falls_back_to_reasoning_block() {
        for update_kind in ["plan", "plan_update"] {
            let payload: Value = serde_json::from_str(&format!(
                r#"{{"sessionUpdate":"{update_kind}","text":"plain plan note"}}"#
            ))
            .expect("json");
            let mut seq = 0_u64;
            let event = translate_acp_update(&payload, Some(update_kind), None, &mut seq);
            match event {
                Some(HarnessStreamEvent::Delta {
                    kind, text_delta, ..
                }) => {
                    assert_eq!(kind, TimelineItemKind::ReasoningBlock);
                    assert_eq!(text_delta.as_deref(), Some("plain plan note"));
                }
                other => panic!("预期 {update_kind} 回退为 ReasoningBlock，实际：{other:?}"),
            }
        }
    }

    #[test]
    fn d2_d3_build_acp_capabilities_honest_defaults_and_custom_default_model() {
        use auriga_harness_driver::AcpSessionModeOption;

        // 1. 对端未声明 default_model / default_mode 时严格保持 None（不拿第 1 项冒充默认）。
        let undeclared = AcpDiscoveredSessionConfig {
            models: vec!["model-a".to_owned(), "model-b".to_owned()],
            default_model: None,
            modes: vec![
                AcpSessionModeOption {
                    id: "ask".to_owned(),
                    label: "Ask".to_owned(),
                    description: None,
                },
                AcpSessionModeOption {
                    id: "edit".to_owned(),
                    label: "Edit".to_owned(),
                    description: None,
                },
            ],
            default_mode: None,
        };
        let caps_undeclared = build_acp_capabilities(&undeclared);
        assert_eq!(caps_undeclared.models, vec!["model-a", "model-b"]);
        assert_eq!(caps_undeclared.default_model, None);
        assert_eq!(caps_undeclared.default_permission_mode, None);

        // 2. 对端声明了未在候选数组中的本机自定义 default_model 时，保留 default_model 并补入 models。
        let custom_default = AcpDiscoveredSessionConfig {
            models: vec!["model-a".to_owned(), "model-b".to_owned()],
            default_model: Some("  custom-local-model  ".to_owned()),
            modes: vec![AcpSessionModeOption {
                id: "edit".to_owned(),
                label: "Edit".to_owned(),
                description: None,
            }],
            default_mode: Some("  edit  ".to_owned()),
        };
        let caps_custom = build_acp_capabilities(&custom_default);
        assert_eq!(
            caps_custom.default_model.as_deref(),
            Some("custom-local-model")
        );
        assert_eq!(
            caps_custom.models,
            vec!["model-a", "model-b", "custom-local-model"]
        );
        assert_eq!(caps_custom.default_permission_mode.as_deref(), Some("edit"));

        // 3. models 为空但声明了 default_model 时也自动补入 models。
        let only_default = AcpDiscoveredSessionConfig {
            models: Vec::new(),
            default_model: Some("solo-local-model".to_owned()),
            modes: Vec::new(),
            default_mode: Some("   ".to_owned()),
        };
        let caps_solo = build_acp_capabilities(&only_default);
        assert_eq!(caps_solo.models, vec!["solo-local-model"]);
        assert_eq!(caps_solo.default_model.as_deref(), Some("solo-local-model"));
        assert_eq!(caps_solo.default_permission_mode, None);

        // 4. default_model 已在 models 中时不重复添加；未知 default_mode 保持 None。
        let existing_default = AcpDiscoveredSessionConfig {
            models: vec!["model-a".to_owned(), "model-b".to_owned()],
            default_model: Some("model-b".to_owned()),
            modes: vec![AcpSessionModeOption {
                id: "ask".to_owned(),
                label: "Ask".to_owned(),
                description: None,
            }],
            default_mode: Some("unknown-mode".to_owned()),
        };
        let caps_existing = build_acp_capabilities(&existing_default);
        assert_eq!(caps_existing.models, vec!["model-a", "model-b"]);
        assert_eq!(caps_existing.default_model.as_deref(), Some("model-b"));
        assert_eq!(caps_existing.default_permission_mode, None);
    }

    fn test_runtime_config(
        blobs_dir: Option<PathBuf>,
        data_dir: Option<&Path>,
    ) -> DriverRuntimeConfig {
        use crate::harness_adapter::blob_bridge::BlobPromptBudget;
        use crate::login_env::LoginEnvProvider;
        use auriga_platform::env::LoginEnvSnapshot;
        use auriga_platform::process::ManagedProcessRegistry;

        let store = match data_dir {
            Some(dir) => Arc::new(HarnessRuntimeStore::load_for_data_dir(dir)),
            None => Arc::new(HarnessRuntimeStore::in_memory()),
        };
        DriverRuntimeConfig {
            registry: ManagedProcessRegistry::new(),
            login_env: Arc::new(LoginEnvProvider::ready(
                LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            )),
            request_timeout: Duration::from_secs(10),
            turn_idle_timeout: Duration::from_secs(600),
            approval_timeout: None,
            soft_cancel_grace_timeout: Duration::from_secs(5),
            blobs_dir,
            attachment_guard: None,
            attachment_budget: BlobPromptBudget::ACP_DEFAULT,
            runtime_store: store,
            shutdown_token: CancellationToken::new(),
        }
    }

    #[test]
    fn acp_057_probe_cwd_resolution_and_in_memory_drop_cleanup() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-acp-probe-unit-{}-{nanos}",
            std::process::id()
        ));
        let data_a = root.join("data-a");
        let data_b = root.join("data-b");
        let blobs_a = data_a.join("blobs");

        let backend = AcpBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        assert_eq!(
            backend.probe_cooldown_duration(),
            Duration::from_secs(30),
            "默认失败冷却窗口必须为 30 秒"
        );
        assert_eq!(CAPABILITY_PROBE_TIMEOUT_CAP, Duration::from_secs(5));

        // 1. 优先 blobs_dir 父目录推导 <data_dir>/runtime/acp-probe-cwd。
        let rt_blobs = test_runtime_config(Some(blobs_a), Some(&data_b));
        let cwd_from_blobs = backend.resolve_or_create_probe_cwd(&rt_blobs);
        assert!(cwd_from_blobs.exists());
        assert_eq!(
            cwd_from_blobs,
            canonicalize_workspace_path(&data_a.join("runtime").join("acp-probe-cwd"))
                .expect("canonical probe cwd from blobs")
        );

        // 2. blobs_dir 为空时，退回 runtime_store.data_dir() 推导 <data_dir>/runtime/acp-probe-cwd。
        let rt_data_only = test_runtime_config(None, Some(&data_b));
        let cwd_from_store = backend.resolve_or_create_probe_cwd(&rt_data_only);
        assert!(cwd_from_store.exists());
        assert_eq!(
            cwd_from_store,
            canonicalize_workspace_path(&data_b.join("runtime").join("acp-probe-cwd"))
                .expect("canonical probe cwd from store")
        );

        // 3. 均空时使用纯内存隔离临时目录，并在 AcpBackend::drop 时自动清理。
        let rt_in_memory = test_runtime_config(None, None);
        let fallback_cwd = backend.resolve_or_create_probe_cwd(&rt_in_memory);
        let raw_fallback = backend
            .fallback_probe_cwd
            .get()
            .expect("fallback dir initialized")
            .clone();
        assert!(fallback_cwd.exists());
        assert!(raw_fallback.exists());
        assert_ne!(
            fallback_cwd,
            canonicalize_workspace_path(&std::env::current_dir().expect("cwd"))
                .unwrap_or_else(|_| std::env::current_dir().expect("cwd"))
        );
        drop(backend);
        assert!(
            !raw_fallback.exists(),
            "AcpBackend::drop 必须清理纯内存兜底探针目录：{raw_fallback:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn acp_057_generation_isolation_cooldown_and_non_degrading_merge() {
        use auriga_harness_driver::AcpSessionModeOption;

        let backend = AcpBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let richer = AcpDiscoveredSessionConfig {
            models: vec!["model-1".to_owned(), "model-2".to_owned()],
            default_model: Some("model-1".to_owned()),
            modes: vec![AcpSessionModeOption {
                id: "edit".to_owned(),
                label: "Edit".to_owned(),
                description: None,
            }],
            default_mode: Some("edit".to_owned()),
        };

        // 1. 失败冷却写入与过期验证，以及已探测/旧世代防误冷却。
        backend.set_capability_probe_failure_cooldown(Duration::from_millis(40));
        backend.record_probe_failure_for_gen("agy", 0);
        {
            let guard = backend.probe_states.read().expect("read");
            let state = guard.get("agy").expect("state");
            assert!(is_in_probe_cooldown(
                state,
                Duration::from_millis(40),
                Instant::now()
            ));
        }
        std::thread::sleep(Duration::from_millis(60));
        {
            let guard = backend.probe_states.read().expect("read");
            let state = guard.get("agy").expect("state");
            assert!(!is_in_probe_cooldown(
                state,
                Duration::from_millis(40),
                Instant::now()
            ));
        }

        // 2. 同世代先写入非空能力，随后空 initialize 探针不得降级覆写，且不会误记冷却。
        let merged1 = backend.record_discovered_capabilities_for_gen("agy", 0, &richer, true);
        assert_eq!(merged1.models, vec!["model-1", "model-2"]);
        let empty = AcpDiscoveredSessionConfig::default();
        let merged2 = backend.record_discovered_capabilities_for_gen("agy", 0, &empty, true);
        assert_eq!(merged2.models, vec!["model-1", "model-2"]);
        assert_eq!(merged2.default_model.as_deref(), Some("model-1"));
        assert_eq!(merged2.permission_modes.len(), 1);
        assert_eq!(merged2.default_permission_mode.as_deref(), Some("edit"));

        // 已探测成功的世代不得被迟到失败记录写入冷却。
        backend.record_probe_failure_for_gen("agy", 0);
        assert!(
            backend
                .probe_states
                .read()
                .expect("read")
                .get("agy")
                .expect("state")
                .last_failure_at
                .is_none()
        );

        // 3. bump_harness_generation 递增世代、驱逐缓存与冷却，且拒绝旧世代回写污染。
        backend.record_probe_failure_for_gen("agy-fail", 0);
        backend.bump_harness_generation("agy-fail");
        {
            let guard = backend.probe_states.read().expect("read");
            let state = guard.get("agy-fail").expect("state");
            assert_eq!(state.generation, 1);
            assert!(state.last_failure_at.is_none());
            assert!(!state.probed_in_generation);
            assert!(state.cached.is_none());
        }
        backend.bump_harness_generation("agy");
        assert!(backend.capabilities_for("agy").models.is_empty());
        let _ = backend.record_discovered_capabilities_for_gen("agy", 0, &richer, true);
        assert!(
            backend.capabilities_for("agy").models.is_empty(),
            "旧世代 0 的结果不得污染新世代 1 缓存"
        );
        // 旧世代 0 失败也不得冷却新世代 1。
        backend.record_probe_failure_for_gen("agy", 0);
        assert!(
            backend
                .probe_states
                .read()
                .expect("read")
                .get("agy")
                .expect("state")
                .last_failure_at
                .is_none()
        );
    }
}
