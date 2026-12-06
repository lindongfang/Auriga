//! 原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）下行驱动适配器（L3）。
//!
//! 负责将控制面 `HarnessLaunchSpec` 映射到无 Shell 受管 `codex app-server` 进程、
//! 维护 `codex-thread:` 前缀跨轨隔离、短 TTL 只读连接池（`thread/list` + `thread/read(includeTurns: true)`
//! 无重放同步预览 + `thread/delete` 优先且 `-32601` 降级 `thread/archive`）、
//! 同连接内多 `threadId` 多路复用与 `collabAgentToolCall` 发布栅栏、
//! 四态严格权限审批两阶段提交、`TurnIdleWatchdog` 三元组超时、非阻塞 `turn/interrupt` 保活
//! 以及绑定在进程退出之后的受控临时 `localImage` 清理。

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use auriga_contract::{
    ContractErrorCategory, DeltaMergeMode, DriverTrackWire, FileDiffChangeKind,
    HarnessCapabilities, HarnessPermissionModeWire, PlanChecklistItem, PlanChecklistItemStatus,
    PlanChecklistPayload, ReviewTargetWire, SubagentStatus, TimelineItemKind,
    TokenUsageBreakdownWire, TurnUsagePayload,
};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewBudget, ExternalPreviewEntry, ExternalPreviewResult,
    ExternalSessionEntry, ExternalSessionPage, HarnessConnectionHealth, HarnessElicitationDecision,
    HarnessElicitationRequest, HarnessFileDiffItem, HarnessLaunchSpec, HarnessPermissionDecision,
    HarnessPermissionOption, HarnessPermissionRequest, HarnessSessionHandle, HarnessStreamEvent,
    OpenedHarnessSession,
};
use auriga_harness_driver::{
    CodexAppServerConnection, CodexAppServerLaunchConfig, CodexApprovalCallback,
    CodexApprovalDecision, CodexApprovalKind, CodexApprovalMeta, CodexApprovalRequest,
    CodexFilePatchChange, CodexPatchChangeKind, CodexReviewTarget, CodexSandboxPolicy,
    CodexServerNotification, CodexThreadItem, CodexThreadTokenUsage, CodexTokenUsageBreakdown,
    CodexTurn, CodexTurnPlanStep, CodexTurnPlanStepStatus, CodexTurnStatus, CodexUserInputCallback,
    CodexUserInputParamsWire, CodexUserInputRequest, CollabAgentStatus, DriverElicitationDecision,
    DriverError, DriverErrorHint, ModelListParams, ModelListResult, ReviewStartParams,
    ThreadArchiveParams, ThreadDeleteParams, ThreadForkParams, ThreadListParams, ThreadReadParams,
    ThreadResumeParams, ThreadRevertParams, ThreadStartParams, TurnInterruptParams,
    TurnStartParams, TurnSteerParams, connect_codex_app_server, sanitize_turn_error_message,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::blob_bridge::{
    AttachmentAccessGuard, BlobPromptBudget, CodexAttachmentTempDir,
    build_codex_turn_inputs_with_attachments,
};
use crate::harness_adapter::spi::{
    DriverRuntimeConfig, DriverTrack, HarnessDriverBackend, driver_questions_to_wire,
    harness_decision_to_driver,
};
use crate::harness_adapter::watchdog::TurnIdleWatchdog;
use crate::harness_guardrails::{
    ConcurrencyPermit, HarnessRuntimeStore, validate_configured_program_path,
};
use crate::logging::redact_sensitive_text;

/// Codex 原生线程标识保留前缀（与 `spi::NATIVE_TRACK_PREFIXES` 严格对齐）。
pub const CODEX_NATIVE_SESSION_PREFIX: &str = "codex-thread:";
/// 外部原生会话短 TTL 只读连接池默认空闲回收超时（与 ACP 对齐为 `45` 秒）。
pub const DEFAULT_CODEX_READ_WARMER_TTL: Duration = Duration::from_secs(45);

const DEFAULT_CODEX_MODELS: &[&str] = &["gpt-5.4", "gpt-5.4-mini", "o4-mini"];
const DEFAULT_CODEX_MODEL: &str = "gpt-5.4";
const DEFAULT_CODEX_PERMISSION_MODE: &str = "workspace-write";

fn codex_permission_modes() -> Vec<HarnessPermissionModeWire> {
    vec![
        HarnessPermissionModeWire {
            id: "read-only".to_owned(),
            label: "只读沙箱".to_owned(),
            description: Some("仅允许只读浏览与方案规划，禁止修改文件与执行命令".to_owned()),
            dangerous: false,
        },
        HarnessPermissionModeWire {
            id: "workspace-write".to_owned(),
            label: "受控写入".to_owned(),
            description: Some("允许修改当前工作区，越界写入与敏感命令均需审批".to_owned()),
            dangerous: false,
        },
        HarnessPermissionModeWire {
            id: "danger-full-access".to_owned(),
            label: "完全访问".to_owned(),
            description: Some("免确认执行编辑与命令，仅建议在独立 Worktree 内启用".to_owned()),
            dangerous: true,
        },
    ]
}

fn resolve_codex_turn_policy(mode_id: &str) -> Option<(&'static str, CodexSandboxPolicy)> {
    match mode_id {
        "read-only" => Some(("on-request", CodexSandboxPolicy::ReadOnly)),
        "workspace-write" => Some(("on-request", CodexSandboxPolicy::WorkspaceWrite)),
        "danger-full-access" => Some(("never", CodexSandboxPolicy::DangerFullAccess)),
        _ => None,
    }
}

#[derive(Clone, Debug, Default)]
struct CodexDiscoveredModels {
    models: Vec<String>,
    default_model: Option<String>,
}

fn extract_codex_models_from_list(res: &ModelListResult) -> Option<CodexDiscoveredModels> {
    let mut models = Vec::new();
    let mut default_model = None;
    for entry in &res.data {
        if entry.hidden == Some(true) {
            continue;
        }
        let Some(model_id) = entry.canonical_model_id() else {
            continue;
        };
        if entry.is_default == Some(true) && default_model.is_none() {
            default_model = Some(model_id.to_owned());
        }
        if !models.iter().any(|existing| existing == model_id) {
            models.push(model_id.to_owned());
        }
    }
    if models.is_empty() {
        return None;
    }
    if default_model.is_none() {
        default_model = models.first().cloned();
    }
    Some(CodexDiscoveredModels {
        models,
        default_model,
    })
}

static NEXT_CODEX_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static NEXT_CODEX_ELICITATION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// 幂等为原生 Codex `threadId` 加上 `codex-thread:` 前缀。
#[must_use]
pub fn encode_codex_native_id(raw_thread_id: &str) -> String {
    let trimmed = raw_thread_id.trim();
    if trimmed.starts_with(CODEX_NATIVE_SESSION_PREFIX) {
        trimmed.to_owned()
    } else {
        format!("{CODEX_NATIVE_SESSION_PREFIX}{trimmed}")
    }
}

/// 幂等剥离 `codex-thread:` 前缀还原底层 `threadId`。
#[must_use]
pub fn decode_codex_native_id(native_session_id: &str) -> &str {
    let trimmed = native_session_id.trim();
    trimmed
        .strip_prefix(CODEX_NATIVE_SESSION_PREFIX)
        .unwrap_or(trimmed)
}

/// 依据登录环境与显式注册表静态解析可执行的 Codex 原生启动配置（Windows 优先解析 `.exe`）。
#[must_use]
pub fn resolve_codex_native_command(
    commands: &HarnessRegistryConfig,
    harness_id: &str,
    login_env: &LoginEnvSnapshot,
) -> Option<crate::harness_adapter::HarnessCommandSpec> {
    if let Some(mut spec) = commands.get_native(harness_id).cloned() {
        if spec.program.components().count() <= 1
            && let Some(raw_name) = spec.program.to_str()
            && let Some(resolved) = find_preferred_binary_in_env(raw_name, login_env)
        {
            spec.program = resolved;
        }
        return Some(spec);
    }
    if harness_id == "codex"
        && let Some(resolved) = find_preferred_binary_in_env("codex", login_env)
    {
        return Some(crate::harness_adapter::HarnessCommandSpec {
            program: resolved,
            args: vec!["app-server".into(), "--stdio".into()],
            env_overrides: BTreeMap::new(),
        });
    }
    None
}

fn find_preferred_binary_in_env(bin: &str, login_env: &LoginEnvSnapshot) -> Option<PathBuf> {
    let candidate = PathBuf::from(bin);
    if candidate.components().count() > 1 {
        return executable_file_if_valid(&candidate);
    }
    let path_var = login_env
        .as_env_map()
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| v.as_str())?;
    let path_entries: Vec<PathBuf> = std::env::split_paths(path_var).collect();

    #[cfg(windows)]
    let exts: &[&str] = &[".exe", ".com", ""];
    #[cfg(not(windows))]
    let exts: &[&str] = &[""];

    for dir in path_entries {
        for ext in exts {
            let file_name = if ext.is_empty()
                || bin
                    .to_ascii_lowercase()
                    .ends_with(&ext.to_ascii_lowercase())
            {
                bin.to_owned()
            } else {
                format!("{bin}{ext}")
            };
            let full = dir.join(file_name);
            if let Some(hit) = executable_file_if_valid(&full) {
                return Some(hit);
            }
        }
    }
    None
}

fn executable_file_if_valid(path: &std::path::Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (meta.permissions().mode() & 0o111) == 0 {
            return None;
        }
    }
    Some(path.to_path_buf())
}

/// 原生 `codex app-server` 协议下行后端实现。
pub struct CodexAppServerBackend {
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    read_warmer: Arc<CodexReadWarmer>,
    discovered_models: Arc<RwLock<Option<CodexDiscoveredModels>>>,
}

impl CodexAppServerBackend {
    /// 创建共享命令注册表的原生 Codex App Server 后端。
    #[must_use]
    pub fn new(commands: Arc<RwLock<HarnessRegistryConfig>>) -> Self {
        Self {
            commands,
            read_warmer: Arc::new(CodexReadWarmer::new(DEFAULT_CODEX_READ_WARMER_TTL)),
            discovered_models: Arc::new(RwLock::new(None)),
        }
    }

    /// 配置外部只读连接池回收超时（`Duration::ZERO` 表示禁用缓存）。
    #[must_use]
    pub fn with_external_read_warmer_ttl(mut self, ttl: Duration) -> Self {
        self.read_warmer = Arc::new(CodexReadWarmer::new(ttl));
        self
    }

    /// 返回当前外部只读连接池配置的 TTL。
    #[must_use]
    pub fn external_read_warmer_ttl(&self) -> Duration {
        self.read_warmer.ttl()
    }

    /// 同步取消外部只读连接池后台回收任务。
    pub fn cancel_read_warmer_now(&self) {
        self.read_warmer.cancel_now();
    }

    /// 命令配置变更时递增世代以立即淘汰旧只读池连接与缓存模型。
    pub fn bump_harness_generation(&self, harness_id: &str) {
        self.read_warmer.bump_harness_generation(harness_id);
        if let Ok(mut guard) = self.discovered_models.write() {
            *guard = None;
        }
    }

    async fn refresh_discovered_models_nonblocking(
        &self,
        conn: &CodexAppServerConnection,
        runtime: &DriverRuntimeConfig,
    ) -> Result<(), ContractErrorCategory> {
        let timeout = runtime.request_timeout.min(Duration::from_secs(2));
        let params = ModelListParams::default();
        let outcome = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            res = tokio::time::timeout(timeout, conn.model_list(&params)) => res,
        };
        if let Ok(Ok(page)) = outcome
            && let Some(discovered) = extract_codex_models_from_list(&page)
            && let Ok(mut guard) = self.discovered_models.write()
        {
            *guard = Some(discovered);
        }
        Ok(())
    }

    /// 按原生注册表与登录环境探测可执行的 `codex app-server` 命令规格（零子进程拉起）。
    ///
    /// # Errors
    ///
    /// 注册表锁损坏或已配置的程序路径包含非法字符/批处理扩展时返回 [`ContractErrorCategory`]。
    pub(crate) fn detect_native_spec(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
    ) -> Result<Option<crate::harness_adapter::HarnessCommandSpec>, ContractErrorCategory> {
        let cmd_spec = {
            let guard = self
                .commands
                .read()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            resolve_codex_native_command(&guard, harness_id, env_snap)
        };
        if let Some(ref cmd) = cmd_spec {
            let raw = cmd.program.to_string_lossy();
            let _ = validate_configured_program_path(&raw)?;
        }
        Ok(cmd_spec)
    }

    /// 结合运行时开关、`custom_program` 覆盖与原生探测结果解析最终启动命令规格。
    ///
    /// # Errors
    ///
    /// Harness 被禁用、未命中原生命令、或路径校验失败时返回 [`ContractErrorCategory`]。
    pub(crate) fn resolve_native_command_spec(
        &self,
        harness_id: &str,
        env_snap: &LoginEnvSnapshot,
        runtime_store: &HarnessRuntimeStore,
    ) -> Result<crate::harness_adapter::HarnessCommandSpec, ContractErrorCategory> {
        let entry = runtime_store.get_or_default(harness_id);
        if !entry.enabled {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if let Some(ref custom) = entry.custom_program {
            let program = validate_configured_program_path(custom)?;
            let registered = {
                let guard = self
                    .commands
                    .read()
                    .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
                guard.get_native(harness_id).cloned()
            };
            let args = registered.as_ref().map_or_else(
                || {
                    if harness_id == "codex" {
                        vec!["app-server".into(), "--stdio".into()]
                    } else {
                        Vec::new()
                    }
                },
                |cmd| cmd.args.clone(),
            );
            let env_overrides = registered
                .as_ref()
                .map_or_else(BTreeMap::new, |cmd| cmd.env_overrides.clone());
            return Ok(crate::harness_adapter::HarnessCommandSpec {
                program,
                args,
                env_overrides,
            });
        }
        self.detect_native_spec(harness_id, env_snap)?
            .ok_or(ContractErrorCategory::CapabilityUnsupported)
    }

    /// 对原生 `codex app-server` 执行一次受控 `initialize` / `initialized` 握手探针。
    ///
    /// # Errors
    ///
    /// 命令不可用、握手超时或协议不兼容时返回 [`ContractErrorCategory`]。
    pub(crate) async fn probe_single_initialize_handshake(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Option<String>, ContractErrorCategory> {
        let spec = HarnessLaunchSpec {
            harness_id: harness_id.to_owned(),
            workspace_path: std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .to_string_lossy()
                .into_owned(),
            root_session_id: None,
        };
        let mut cfg = self.build_short_lived_launch_config(&spec, runtime).await?;
        cfg.request_timeout = runtime.request_timeout.min(Duration::from_secs(5));
        let (conn, _) = connect_codex_app_server(Arc::clone(&runtime.registry), cfg)
            .await
            .map_err(|err| map_codex_driver_error(&err))?;
        let version_summary = conn
            .initialize_result()
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(redact_sensitive_text)
            .or_else(|| Some("codex app-server (native)".to_owned()));
        if let Err(err) = self
            .refresh_discovered_models_nonblocking(&conn, runtime)
            .await
        {
            close_codex_connection(&conn).await;
            return Err(err);
        }
        close_codex_connection(&conn).await;
        Ok(version_summary)
    }

    async fn build_base_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
    ) -> Result<CodexAppServerLaunchConfig, ContractErrorCategory> {
        let env_snap = runtime.login_env.get_or_capture().await;
        let cmd =
            self.resolve_native_command_spec(&spec.harness_id, &env_snap, &runtime.runtime_store)?;

        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args.clone_from(&cmd.args);
        proc_spec.cwd = Some(PathBuf::from(&spec.workspace_path));
        proc_spec.base_env = env_snap.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;

        let mut cfg = CodexAppServerLaunchConfig::new(proc_spec);
        cfg.request_timeout = runtime.request_timeout;
        Ok(cfg)
    }

    async fn build_active_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        route_lock: Arc<OnceLock<NativeThreadRoute>>,
    ) -> Result<CodexAppServerLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec, runtime).await?;

        let established_route = Arc::clone(&route_lock);
        cfg.thread_established_observer = Some(Arc::new(move |raw_id| {
            let _ = established_route.set(NativeThreadRoute::new(raw_id.to_owned()));
        }));

        let notif_route = Arc::clone(&route_lock);
        cfg.notification_observer = Some(Arc::new(move |notif| {
            if let Some(route) = notif_route.get() {
                route.observe_notification(notif);
            }
        }));

        let root_events = events_tx.clone();
        let root_callback: CodexApprovalCallback = Arc::new(move |req| {
            let events_tx = root_events.clone();
            Box::pin(async move { forward_codex_approval(req, events_tx, None).await })
        });

        let child_route = Arc::clone(&route_lock);
        let child_events = events_tx.clone();
        // 避免测试或外部配置缩短 RPC request_timeout 时误取消子代理审批/提问发布屏障。
        let publication_timeout = runtime.request_timeout.max(Duration::from_secs(2));
        let child_callback: CodexApprovalCallback = Arc::new(move |req| {
            let events_tx = child_events.clone();
            let child_route = Arc::clone(&child_route);
            Box::pin(async move {
                let Some(mut published) = child_route
                    .get()
                    .and_then(|route| route.subagent_publication(&req.meta.thread_id))
                else {
                    return CodexApprovalDecision::Cancel;
                };
                if !tokio::time::timeout(publication_timeout, published.wait_for(|sent| *sent))
                    .await
                    .is_ok_and(|res| res.is_ok())
                {
                    return CodexApprovalDecision::Cancel;
                }
                let subagent_id = req.meta.thread_id.clone();
                forward_codex_approval(req, events_tx, Some(subagent_id)).await
            })
        });

        let elicit_root_events = events_tx.clone();
        let elicit_root_cb: CodexUserInputCallback = Arc::new(move |req| {
            let events_tx = elicit_root_events.clone();
            Box::pin(async move { forward_codex_user_input(req, events_tx, None).await })
        });
        let elicit_child_route = Arc::clone(&route_lock);
        let elicit_child_events = events_tx.clone();
        let elicit_child_cb: CodexUserInputCallback = Arc::new(move |req| {
            let events_tx = elicit_child_events.clone();
            let child_route = Arc::clone(&elicit_child_route);
            Box::pin(async move {
                let Some(mut published) = child_route
                    .get()
                    .and_then(|route| route.subagent_publication(&req.thread_id))
                else {
                    return DriverElicitationDecision::Cancelled;
                };
                if !tokio::time::timeout(publication_timeout, published.wait_for(|sent| *sent))
                    .await
                    .is_ok_and(|res| res.is_ok())
                {
                    return DriverElicitationDecision::Cancelled;
                }
                let subagent_id = req.thread_id.clone();
                forward_codex_user_input(req, events_tx, Some(subagent_id)).await
            })
        });
        let elicit_router_route = Arc::clone(&route_lock);
        cfg.user_input_router = Some(Arc::new(move |wire: &CodexUserInputParamsWire| {
            let thread_id = wire.thread_id.trim();
            if thread_id.is_empty() {
                return None;
            }
            let route = elicit_router_route.get()?;
            if route.raw_root_id == thread_id {
                Some(Arc::clone(&elicit_root_cb))
            } else if route.owns_subagent(thread_id) {
                Some(Arc::clone(&elicit_child_cb))
            } else {
                None
            }
        }));

        cfg.approval_router = Some(Arc::new(move |meta: &CodexApprovalMeta| {
            let thread_id = meta.thread_id.trim();
            if thread_id.is_empty() {
                return None;
            }
            let route = route_lock.get()?;
            if route.raw_root_id == thread_id {
                Some(Arc::clone(&root_callback))
            } else if route.owns_subagent(thread_id) {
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
    ) -> Result<CodexAppServerLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec, runtime).await?;
        cfg.approval_handler = Some(Arc::new(|_req| {
            Box::pin(async { CodexApprovalDecision::Cancel })
        }));
        Ok(cfg)
    }
}

#[derive(Clone)]
struct SubagentEntry {
    published: watch::Sender<bool>,
    terminal_sent: Arc<AtomicBool>,
}

#[derive(Clone)]
struct NativeThreadRoute {
    raw_root_id: String,
    prefixed_root_id: String,
    subagents: Arc<RwLock<BTreeMap<String, SubagentEntry>>>,
}

impl NativeThreadRoute {
    fn new(raw_root_id: String) -> Self {
        let prefixed_root_id = encode_codex_native_id(&raw_root_id);
        Self {
            raw_root_id,
            prefixed_root_id,
            subagents: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }

    fn owns_subagent(&self, thread_id: &str) -> bool {
        self.subagents
            .read()
            .is_ok_and(|entries| entries.contains_key(thread_id))
    }

    fn owns_thread(&self, thread_id: Option<&str>) -> bool {
        let Some(id) = thread_id else {
            return false;
        };
        id == self.raw_root_id || self.owns_subagent(id)
    }

    fn subagent_publication(&self, thread_id: &str) -> Option<watch::Receiver<bool>> {
        self.subagents
            .read()
            .ok()?
            .get(thread_id)
            .map(|e| e.published.subscribe())
    }

    fn subagent_publisher(&self, thread_id: &str) -> Option<watch::Sender<bool>> {
        self.subagents
            .read()
            .ok()?
            .get(thread_id)
            .map(|e| e.published.clone())
    }

    fn try_mark_terminal_sent(&self, thread_id: &str) -> bool {
        self.subagents
            .read()
            .ok()
            .and_then(|entries| {
                entries
                    .get(thread_id)
                    .map(|e| !e.terminal_sent.swap(true, Ordering::AcqRel))
            })
            .unwrap_or(false)
    }

    fn accepts_delegation(&self, sender: &str, child: &str) -> bool {
        let valid_sender = sender == self.raw_root_id || self.owns_subagent(sender);
        let trimmed_child = child.trim();
        valid_sender
            && !trimmed_child.is_empty()
            && trimmed_child != self.raw_root_id
            && trimmed_child != sender
    }

    fn register_subagent_if_valid(&self, sender: &str, child: &str) -> bool {
        if !self.accepts_delegation(sender, child) {
            return false;
        }
        if let Ok(mut entries) = self.subagents.write() {
            entries
                .entry(child.to_owned())
                .or_insert_with(|| SubagentEntry {
                    published: watch::Sender::new(false),
                    terminal_sent: Arc::new(AtomicBool::new(false)),
                });
            true
        } else {
            false
        }
    }

    fn observe_notification(&self, notif: &CodexServerNotification) {
        if let CodexServerNotification::ItemStarted {
            thread_id, item, ..
        }
        | CodexServerNotification::ItemCompleted {
            thread_id, item, ..
        } = notif
            && let CodexThreadItem::CollabAgentToolCall {
                sender_thread_id,
                receiver_thread_ids,
                ..
            } = item
            && thread_id == sender_thread_id
        {
            for child in receiver_thread_ids {
                let _ = self.register_subagent_if_valid(sender_thread_id, child);
            }
        }
    }
}

fn canonicalize_codex_warmer_workspace(workspace_path: &str) -> String {
    let trimmed = workspace_path.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        canonicalize_workspace_path(std::path::Path::new(trimmed))
            .map_or_else(|_| trimmed.to_owned(), |p| p.display().to_string())
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ReadWarmerKey {
    canonical_workspace: String,
    harness_id: String,
}

impl ReadWarmerKey {
    fn new(workspace_path: &str, harness_id: &str) -> Self {
        Self {
            canonical_workspace: canonicalize_codex_warmer_workspace(workspace_path),
            harness_id: harness_id.to_owned(),
        }
    }
}

struct WarmCodexConn {
    conn: CodexAppServerConnection,
    notif_rx: mpsc::Receiver<CodexServerNotification>,
    epoch: u64,
    command_generation: u64,
    last_used: tokio::time::Instant,
    reaper_cancel: CancellationToken,
    permit: Option<ConcurrencyPermit>,
}

struct ReadWarmerSlot {
    inner: Arc<tokio::sync::Mutex<Option<WarmCodexConn>>>,
}

impl ReadWarmerSlot {
    fn new() -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }
}

struct CodexReadWarmer {
    ttl: Duration,
    slots: tokio::sync::Mutex<HashMap<ReadWarmerKey, Arc<ReadWarmerSlot>>>,
    harness_generations: Mutex<HashMap<String, u64>>,
    reapers: tokio::sync::Mutex<Vec<JoinHandle<()>>>,
    in_flight_closes: Mutex<HashMap<String, Vec<JoinHandle<()>>>>,
    pool_cancel: CancellationToken,
    shutting_down: AtomicBool,
}

impl Drop for CodexReadWarmer {
    fn drop(&mut self) {
        self.pool_cancel.cancel();
    }
}

impl CodexReadWarmer {
    fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            slots: tokio::sync::Mutex::new(HashMap::new()),
            harness_generations: Mutex::new(HashMap::new()),
            reapers: tokio::sync::Mutex::new(Vec::new()),
            in_flight_closes: Mutex::new(HashMap::new()),
            pool_cancel: CancellationToken::new(),
            shutting_down: AtomicBool::new(false),
        }
    }

    const fn ttl(&self) -> Duration {
        self.ttl
    }

    fn cancel_now(&self) {
        self.shutting_down.store(true, Ordering::Release);
        self.pool_cancel.cancel();
    }

    fn current_generation(&self, harness_id: &str) -> u64 {
        self.harness_generations
            .lock()
            .ok()
            .and_then(|g| g.get(harness_id).copied())
            .unwrap_or(0)
    }

    fn bump_harness_generation(&self, harness_id: &str) {
        if let Ok(mut guard) = self.harness_generations.lock() {
            guard
                .entry(harness_id.to_owned())
                .and_modify(|g| *g = g.wrapping_add(1))
                .or_insert(1);
        }
    }

    async fn get_or_create_slot(&self, key: &ReadWarmerKey) -> Arc<ReadWarmerSlot> {
        let mut guard = self.slots.lock().await;
        Arc::clone(
            guard
                .entry(key.clone())
                .or_insert_with(|| Arc::new(ReadWarmerSlot::new())),
        )
    }

    async fn acquire<'a, F, Fut>(
        &'a self,
        spec: &HarnessLaunchSpec,
        registry: &Arc<ManagedProcessRegistry>,
        runtime: &DriverRuntimeConfig,
        build_cfg: F,
    ) -> Result<BorrowedCodexReadConn<'a>, ContractErrorCategory>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<CodexAppServerLaunchConfig, ContractErrorCategory>>,
    {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err(ContractErrorCategory::InternalUnavailable);
        }
        let key = ReadWarmerKey::new(&spec.workspace_path, &spec.harness_id);
        let slot = self.get_or_create_slot(&key).await;
        let mut slot_guard = Arc::clone(&slot.inner).lock_owned().await;

        let expected_cmd_gen = self.current_generation(&spec.harness_id);
        let mut reusable = None;
        if let Some(mut warm) = slot_guard.take() {
            warm.reaper_cancel.cancel();
            let valid = !self.shutting_down.load(Ordering::Acquire)
                && !self.ttl.is_zero()
                && warm.command_generation == expected_cmd_gen
                && drain_rx_nonblocking(&mut warm.notif_rx);
            if valid {
                if let Some(ref mut permit) = warm.permit {
                    permit.promote_to_short_lived();
                }
                reusable = Some(warm);
            } else {
                close_codex_connection(&warm.conn).await;
                drop(warm);
            }
        }

        let warm = if let Some(existing) = reusable {
            existing
        } else {
            if self.shutting_down.load(Ordering::Acquire) {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let cmd_gen = self.current_generation(&spec.harness_id);
            let cfg = build_cfg().await?;
            let permit = runtime.acquire_short_lived_permit(&spec.harness_id).await?;
            let (conn, notif_rx) = connect_codex_app_server(Arc::clone(registry), cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            WarmCodexConn {
                conn,
                notif_rx,
                epoch: 0,
                command_generation: cmd_gen,
                last_used: tokio::time::Instant::now(),
                reaper_cancel: CancellationToken::new(),
                permit,
            }
        };

        Ok(BorrowedCodexReadConn {
            warmer: self,
            workspace_key: key.canonical_workspace,
            slot,
            slot_guard: Some(slot_guard),
            conn_state: Some(warm),
        })
    }

    async fn evict_one_idle(&self, target_harness_id: Option<&str>) -> bool {
        let candidates: Vec<Arc<ReadWarmerSlot>> = {
            let guard = self.slots.lock().await;
            guard
                .iter()
                .filter(|(k, _)| target_harness_id.is_none_or(|target| k.harness_id == target))
                .map(|(_, s)| Arc::clone(s))
                .collect()
        };
        let mut ranked: Vec<(tokio::time::Instant, Arc<ReadWarmerSlot>)> = Vec::new();
        for slot in candidates {
            if let Ok(inner) = slot.inner.try_lock()
                && let Some(warm) = inner.as_ref()
            {
                ranked.push((warm.last_used, Arc::clone(&slot)));
            }
        }
        ranked.sort_by_key(|(last_used, _)| *last_used);
        for (_ts, slot) in ranked {
            if let Ok(mut inner) = slot.inner.try_lock()
                && let Some(warm) = inner.take()
            {
                drop(inner);
                warm.reaper_cancel.cancel();
                close_codex_connection(&warm.conn).await;
                drop(warm);
                return true;
            }
        }
        false
    }

    async fn evict(&self, workspace_path: &str, harness_id: &str) {
        let key = ReadWarmerKey::new(workspace_path, harness_id);
        let slot = {
            let guard = self.slots.lock().await;
            guard.get(&key).cloned()
        };
        if let Some(slot) = slot {
            let taken = {
                let mut inner = slot.inner.lock().await;
                inner.take()
            };
            if let Some(warm) = taken {
                warm.reaper_cancel.cancel();
                close_codex_connection(&warm.conn).await;
                drop(warm);
            }
        }
    }

    async fn evict_workspace(&self, workspace_path: &str) {
        let ws_key = canonicalize_codex_warmer_workspace(workspace_path);
        let matched_slots: Vec<Arc<ReadWarmerSlot>> = {
            let mut guard = self.slots.lock().await;
            let keys: Vec<ReadWarmerKey> = guard
                .keys()
                .filter(|k| k.canonical_workspace == ws_key)
                .cloned()
                .collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        for slot in matched_slots {
            let mut inner = slot.inner.lock().await;
            if let Some(warm) = inner.take() {
                warm.reaper_cancel.cancel();
                close_codex_connection(&warm.conn).await;
            }
        }
        loop {
            let in_flight = self.take_in_flight_closes(&ws_key);
            if in_flight.is_empty() {
                break;
            }
            for handle in in_flight {
                let _ = handle.await;
            }
        }
    }

    async fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::Release);
        self.pool_cancel.cancel();
        let slots: Vec<Arc<ReadWarmerSlot>> = {
            let mut guard = self.slots.lock().await;
            guard.drain().map(|(_, slot)| slot).collect()
        };
        for slot in slots {
            let taken = {
                let mut inner = slot.inner.lock().await;
                inner.take()
            };
            if let Some(warm) = taken {
                warm.reaper_cancel.cancel();
                close_codex_connection(&warm.conn).await;
                drop(warm);
            }
        }
        let reapers = {
            let mut guard = self.reapers.lock().await;
            std::mem::take(&mut *guard)
        };
        for handle in reapers {
            let _ = handle.await;
        }
        loop {
            let in_flight = self.drain_all_in_flight_closes();
            if in_flight.is_empty() {
                break;
            }
            for handle in in_flight {
                let _ = handle.await;
            }
        }
    }

    async fn record_reaper(&self, handle: JoinHandle<()>) {
        let mut guard = self.reapers.lock().await;
        guard.retain(|h| !h.is_finished());
        guard.push(handle);
    }

    fn record_in_flight_close(&self, ws_key: &str, handle: JoinHandle<()>) {
        if let Ok(mut guard) = self.in_flight_closes.lock() {
            guard.retain(|_, handles| {
                handles.retain(|h| !h.is_finished());
                !handles.is_empty()
            });
            guard.entry(ws_key.to_owned()).or_default().push(handle);
        }
    }

    fn take_in_flight_closes(&self, ws_key: &str) -> Vec<JoinHandle<()>> {
        self.in_flight_closes
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(ws_key))
            .unwrap_or_default()
    }

    fn drain_all_in_flight_closes(&self) -> Vec<JoinHandle<()>> {
        self.in_flight_closes
            .lock()
            .ok()
            .map(|mut guard| {
                guard
                    .drain()
                    .flat_map(|(_, handles)| handles)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }
}

struct BorrowedCodexReadConn<'a> {
    warmer: &'a CodexReadWarmer,
    workspace_key: String,
    slot: Arc<ReadWarmerSlot>,
    slot_guard: Option<tokio::sync::OwnedMutexGuard<Option<WarmCodexConn>>>,
    conn_state: Option<WarmCodexConn>,
}

impl BorrowedCodexReadConn<'_> {
    fn conn_mut(
        &mut self,
    ) -> (
        &CodexAppServerConnection,
        &mut mpsc::Receiver<CodexServerNotification>,
    ) {
        let Some(state) = self.conn_state.as_mut() else {
            unreachable!("BorrowedCodexReadConn must hold WarmCodexConn until finish or drop");
        };
        (&state.conn, &mut state.notif_rx)
    }

    async fn finish(mut self, rpc_ok: bool) {
        let Some(mut warm) = self.conn_state.take() else {
            return;
        };
        let Some(mut slot_guard) = self.slot_guard.take() else {
            warm.reaper_cancel.cancel();
            close_codex_connection(&warm.conn).await;
            return;
        };
        let rx_open = drain_rx_nonblocking(&mut warm.notif_rx);
        let can_reuse = !self.warmer.ttl.is_zero()
            && rpc_ok
            && rx_open
            && !self.warmer.shutting_down.load(Ordering::Acquire);
        if !can_reuse {
            warm.reaper_cancel.cancel();
            close_codex_connection(&warm.conn).await;
            drop(warm);
            drop(slot_guard);
            return;
        }

        warm.reaper_cancel.cancel();
        warm.epoch = warm.epoch.wrapping_add(1);
        warm.last_used = tokio::time::Instant::now();
        let evict_notifier = if let Some(ref mut permit) = warm.permit {
            permit.demote_to_warm_cache();
            Some(permit.evict_notifier())
        } else {
            None
        };
        let reaper_cancel = self.warmer.pool_cancel.child_token();
        warm.reaper_cancel = reaper_cancel.clone();
        let expected_epoch = warm.epoch;
        *slot_guard = Some(warm);
        drop(slot_guard);
        if let Some(notifier) = evict_notifier {
            notifier.notify();
        }

        let slot = Arc::clone(&self.slot);
        let ttl = self.warmer.ttl;
        let reaper_handle = tokio::spawn(run_codex_read_warmer_reaper(
            slot,
            expected_epoch,
            ttl,
            reaper_cancel,
        ));
        self.warmer.record_reaper(reaper_handle).await;
    }
}

impl Drop for BorrowedCodexReadConn<'_> {
    fn drop(&mut self) {
        if let Some(warm) = self.conn_state.take() {
            warm.reaper_cancel.cancel();
            // 必须先登记异步关闭任务再释放 slot_guard，确保并发 evict_workspace
            // 在拿到槽锁后必定能从 in_flight_closes 观察并等待该句柄完全退出。
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                let handle = rt.spawn(async move {
                    close_codex_connection(&warm.conn).await;
                });
                self.warmer
                    .record_in_flight_close(&self.workspace_key, handle);
            }
            drop(self.slot_guard.take());
        }
    }
}

async fn run_codex_read_warmer_reaper(
    slot: Arc<ReadWarmerSlot>,
    expected_epoch: u64,
    ttl: Duration,
    cancel: CancellationToken,
) {
    tokio::select! {
        biased;
        () = cancel.cancelled() => return,
        () = tokio::time::sleep(ttl) => {}
    }
    let mut inner = slot.inner.lock().await;
    if cancel.is_cancelled() {
        return;
    }
    if inner
        .as_ref()
        .is_some_and(|w| w.epoch == expected_epoch && w.last_used.elapsed() >= ttl)
        && let Some(warm) = inner.take()
    {
        warm.reaper_cancel.cancel();
        // 持有槽锁直到关闭完成，确保并发 evict_workspace 必然等待其彻底退出。
        close_codex_connection(&warm.conn).await;
        drop(warm);
    }
}

fn drain_rx_nonblocking<T>(rx: &mut mpsc::Receiver<T>) -> bool {
    loop {
        match rx.try_recv() {
            Ok(_) => {}
            Err(mpsc::error::TryRecvError::Empty) => return true,
            Err(mpsc::error::TryRecvError::Disconnected) => return false,
        }
    }
}

async fn close_codex_connection(conn: &CodexAppServerConnection) {
    let _ = conn.shutdown().await;
}

impl HarnessDriverBackend for CodexAppServerBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn manages_read_warmer_permit(&self) -> bool {
        true
    }

    fn capabilities(&self) -> HarnessCapabilities {
        let cached = self
            .discovered_models
            .read()
            .ok()
            .and_then(|guard| guard.clone());
        let (models, default_model) = match cached {
            Some(found) if !found.models.is_empty() => (found.models, found.default_model),
            _ => (
                DEFAULT_CODEX_MODELS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
                Some(DEFAULT_CODEX_MODEL.to_owned()),
            ),
        };
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_effort: true,
            supported_efforts: vec![
                "low".to_owned(),
                "medium".to_owned(),
                "high".to_owned(),
                "xhigh".to_owned(),
            ],
            supports_steer: true,
            supports_fork: true,
            supports_revert: true,
            supports_review: true,
            supports_structured_diff: true,
            supports_usage_telemetry: true,
            models,
            default_model,
            permission_modes: codex_permission_modes(),
            default_permission_mode: Some(DEFAULT_CODEX_PERMISSION_MODE.to_owned()),
        }
    }

    fn connection_health(
        &self,
        _connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory> {
        Ok(HarnessConnectionHealth::Ready)
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let route_lock = Arc::new(OnceLock::new());
        Box::pin(async move {
            self.read_warmer
                .evict(&spec.workspace_path, &spec.harness_id)
                .await;
            let cfg = self
                .build_active_launch_config(
                    &spec,
                    &runtime,
                    events_tx.clone(),
                    Arc::clone(&route_lock),
                )
                .await?;
            let (conn, notif_rx) = connect_codex_app_server(registry, cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            let conn = Arc::new(conn);

            let res = match conn
                .thread_start(&ThreadStartParams {
                    cwd: Some(spec.workspace_path.clone()),
                    model: None,
                    approval_policy: None,
                    sandbox: None,
                    extra: BTreeMap::new(),
                })
                .await
            {
                Ok(started) => started,
                Err(err) => {
                    close_codex_connection(&conn).await;
                    return Err(map_codex_driver_error(&err));
                }
            };

            if let Err(err) = self
                .refresh_discovered_models_nonblocking(&conn, &runtime)
                .await
            {
                close_codex_connection(&conn).await;
                return Err(err);
            }

            let route = route_lock
                .get_or_init(|| NativeThreadRoute::new(res.thread.id.clone()))
                .clone();

            let caps = self.capabilities_for(&spec.harness_id);
            let initial_model = res
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| caps.default_model.clone());
            Ok(wrap_opened_codex_session(
                conn,
                route,
                notif_rx,
                events_tx,
                events_rx,
                spec.root_session_id,
                runtime,
                Some(caps),
                initial_model,
                Some(DEFAULT_CODEX_PERMISSION_MODE.to_owned()),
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
        let route_lock = Arc::new(OnceLock::new());
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.read_warmer
                .evict(&spec.workspace_path, &spec.harness_id)
                .await;
            let cfg = self
                .build_active_launch_config(
                    &spec,
                    &runtime,
                    events_tx.clone(),
                    Arc::clone(&route_lock),
                )
                .await?;
            let (conn, notif_rx) = connect_codex_app_server(registry, cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            let conn = Arc::new(conn);

            let res = match conn
                .thread_resume(&ThreadResumeParams {
                    thread_id: raw_id.clone(),
                    cwd: Some(spec.workspace_path.clone()),
                    extra: BTreeMap::new(),
                })
                .await
            {
                Ok(resumed) => resumed,
                Err(err) => {
                    close_codex_connection(&conn).await;
                    return Err(map_codex_driver_error(&err));
                }
            };

            if let Err(err) = self
                .refresh_discovered_models_nonblocking(&conn, &runtime)
                .await
            {
                close_codex_connection(&conn).await;
                return Err(err);
            }

            let established_id = if res.thread.id.trim().is_empty() {
                raw_id
            } else {
                res.thread.id
            };
            let route = route_lock
                .get_or_init(|| NativeThreadRoute::new(established_id))
                .clone();

            let caps = self.capabilities_for(&spec.harness_id);
            let initial_model = res
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| caps.default_model.clone());
            Ok(wrap_opened_codex_session(
                conn,
                route,
                notif_rx,
                events_tx,
                events_rx,
                spec.root_session_id,
                runtime,
                Some(caps),
                initial_model,
                Some(DEFAULT_CODEX_PERMISSION_MODE.to_owned()),
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let mut borrowed = self
                .read_warmer
                .acquire(&spec, &registry, &runtime, || {
                    self.build_short_lived_launch_config(&spec, &runtime)
                })
                .await?;
            let canonical_cwd =
                canonicalize_workspace_path(std::path::Path::new(&spec.workspace_path))
                    .map_or_else(|_| spec.workspace_path.clone(), |p| p.display().to_string());
            let list_outcome = {
                let (conn, _rx) = borrowed.conn_mut();
                conn.thread_list(&ThreadListParams {
                    cwd: Some(canonical_cwd),
                    cursor,
                    archived: Some(false),
                    extra: BTreeMap::new(),
                })
                .await
            };
            let result = match list_outcome {
                Ok(res) => res,
                Err(err) => {
                    borrowed.finish(false).await;
                    return Err(map_codex_driver_error(&err));
                }
            };
            borrowed.finish(true).await;

            let sessions = result
                .data
                .into_iter()
                .map(|thread| ExternalSessionEntry {
                    native_session_id: encode_codex_native_id(&thread.id),
                    workspace_path: thread.cwd.unwrap_or_else(|| spec.workspace_path.clone()),
                    title: thread
                        .name
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| thread.preview.filter(|s| !s.trim().is_empty())),
                    updated_at: thread.updated_at.map(|secs| secs.to_string()),
                })
                .collect();
            Ok(ExternalSessionPage {
                sessions,
                next_cursor: result.next_cursor,
            })
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let mut borrowed = self
                .read_warmer
                .acquire(&spec, &registry, &runtime, || {
                    self.build_short_lived_launch_config(&spec, &runtime)
                })
                .await?;
            let read_outcome = {
                let (conn, _rx) = borrowed.conn_mut();
                conn.thread_read(&ThreadReadParams {
                    thread_id: raw_id,
                    include_turns: Some(true),
                    extra: BTreeMap::new(),
                })
                .await
            };
            let result = match read_outcome {
                Ok(res) => res,
                Err(err) => {
                    borrowed.finish(false).await;
                    return Err(map_codex_driver_error(&err));
                }
            };
            borrowed.finish(true).await;

            Ok(collect_codex_thread_preview(
                result.thread.turns.unwrap_or_default(),
            ))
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
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.read_warmer
                .evict(&spec.workspace_path, &spec.harness_id)
                .await;
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let (conn, _notif_rx) = connect_codex_app_server(registry, cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            let conn = Arc::new(conn);
            let delete_outcome = conn
                .thread_delete(&ThreadDeleteParams {
                    thread_id: raw_id.clone(),
                    extra: BTreeMap::new(),
                })
                .await;

            let res = match delete_outcome {
                Ok(()) => Ok(true),
                Err(DriverError::CapabilityUnsupported { .. }) => {
                    match conn
                        .thread_archive(&ThreadArchiveParams {
                            thread_id: raw_id,
                            extra: BTreeMap::new(),
                        })
                        .await
                    {
                        Ok(()) => Ok(true),
                        Err(err) => Err(map_codex_driver_error(&err)),
                    }
                }
                Err(err) => Err(map_codex_driver_error(&err)),
            };
            close_codex_connection(&conn).await;
            res
        })
    }

    fn evict_read_cache(&self, harness_id: &str, workspace_path: &str) -> BoxFuture<'_, ()> {
        let harness_id = harness_id.to_owned();
        let workspace_path = workspace_path.to_owned();
        Box::pin(async move {
            self.read_warmer.evict(&workspace_path, &harness_id).await;
        })
    }

    fn evict_one_idle_read_cache(&self, target_harness_id: Option<&str>) -> BoxFuture<'_, bool> {
        let target = target_harness_id.map(str::to_owned);
        Box::pin(async move { self.read_warmer.evict_one_idle(target.as_deref()).await })
    }

    fn evict_read_cache_for_workspace<'a>(&'a self, workspace_path: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.read_warmer.evict_workspace(workspace_path).await;
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.read_warmer.shutdown().await;
        })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&source_native_session_id).to_owned();
            if raw_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.read_warmer
                .evict(&spec.workspace_path, &spec.harness_id)
                .await;
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let (conn, _notif_rx) = connect_codex_app_server(registry, cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            let conn = Arc::new(conn);
            let res = conn
                .thread_fork(&ThreadForkParams {
                    thread_id: raw_id,
                    cwd: Some(spec.workspace_path),
                    extra: BTreeMap::new(),
                })
                .await;
            close_codex_connection(&conn).await;
            let forked = res.map_err(|err| map_codex_driver_error(&err))?;
            if forked.thread.id.trim().is_empty() {
                return Err(ContractErrorCategory::ProtocolIncompatible);
            }
            Ok(encode_codex_native_id(&forked.thread.id))
        })
    }

    fn revert_thread(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        before_native_turn_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let raw_id = decode_codex_native_id(&native_session_id).to_owned();
            let before_turn_id = before_native_turn_id.trim().to_owned();
            if raw_id.is_empty() || before_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            self.read_warmer
                .evict(&spec.workspace_path, &spec.harness_id)
                .await;
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let (conn, _notif_rx) = connect_codex_app_server(registry, cfg)
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            let conn = Arc::new(conn);
            let res = conn
                .thread_revert(&ThreadRevertParams {
                    thread_id: raw_id,
                    before_turn_id,
                    extra: BTreeMap::new(),
                })
                .await;
            close_codex_connection(&conn).await;
            res.map(|_| ()).map_err(|err| map_codex_driver_error(&err))
        })
    }
}

fn collect_codex_thread_preview(turns: Vec<CodexTurn>) -> ExternalPreviewResult {
    let mut collector = ExternalPreviewBudget::new();
    'turns: for turn in turns {
        for item in turn.items.unwrap_or_default() {
            if let Some(entry) = map_thread_item_to_preview(&item) {
                let _ = collector.push(entry);
                if collector.should_drop_remaining() {
                    break 'turns;
                }
            }
        }
    }
    collector.finish()
}

fn map_thread_item_to_preview(item: &CodexThreadItem) -> Option<ExternalPreviewEntry> {
    match item {
        CodexThreadItem::UserMessage { content, .. } => {
            let text = extract_user_message_preview_text(content);
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::UserPrompt,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::AgentMessage { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::AssistantMessage,
            text: text.clone(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::Reasoning {
            summary, content, ..
        } => {
            let text = if summary.is_empty() {
                content.join("\n")
            } else {
                summary.join("\n")
            };
            (!text.is_empty()).then_some(ExternalPreviewEntry {
                kind: TimelineItemKind::ReasoningBlock,
                text,
                is_complete: true,
                subagent_session_id: None,
            })
        }
        CodexThreadItem::Plan { text, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: if text.is_empty() {
                "计划更新".to_owned()
            } else {
                text.clone()
            },
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CommandExecution { status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!("终端命令 ({})", status.as_deref().unwrap_or("completed")),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::FileChange {
            status, changes, ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "文件变更（{} 项，{}）",
                changes.len(),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::McpToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "MCP 工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::DynamicToolCall { tool, status, .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: format!(
                "动态工具 {} ({})",
                tool.as_deref().unwrap_or("tool"),
                status.as_deref().unwrap_or("completed")
            ),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::WebSearch { .. } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::ToolCall,
            text: "网络检索".to_owned(),
            is_complete: true,
            subagent_session_id: None,
        }),
        CodexThreadItem::CollabAgentToolCall {
            receiver_thread_ids,
            ..
        } => Some(ExternalPreviewEntry {
            kind: TimelineItemKind::SubagentDelegation,
            text: format!("协同子智能体（{} 个）", receiver_thread_ids.len()),
            is_complete: true,
            subagent_session_id: receiver_thread_ids.first().cloned(),
        }),
        CodexThreadItem::Unknown { .. } => None,
    }
}

fn extract_user_message_preview_text(content: &[Box<RawValue>]) -> String {
    #[derive(serde::Deserialize)]
    struct TextOnly<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        #[serde(default)]
        text: Option<String>,
    }
    let mut parts = Vec::new();
    for raw in content {
        if let Ok(item) = serde_json::from_str::<TextOnly<'_>>(raw.get()) {
            if item.kind == "text"
                && let Some(t) = item.text
                && !t.is_empty()
            {
                parts.push(t);
            } else if item.kind == "image" || item.kind == "localImage" {
                parts.push("[图片附件]".to_owned());
            }
        }
    }
    parts.join("\n")
}

struct PumpFailure {
    category: ContractErrorCategory,
    message: String,
}

impl From<DriverError> for PumpFailure {
    fn from(err: DriverError) -> Self {
        Self {
            category: map_codex_driver_error(&err),
            message: err.to_string(),
        }
    }
}

#[derive(Clone, Default, Eq, PartialEq)]
enum PromptSubmission {
    #[default]
    Idle,
    Submitting,
    Cancelled,
}

enum TurnLaunchKind {
    Prompt {
        inputs: Vec<Box<RawValue>>,
        effort: Option<String>,
    },
    Review {
        target: CodexReviewTarget,
    },
}

struct QueuedTurnRequest {
    launch: TurnLaunchKind,
    ack: oneshot::Sender<Result<String, ContractErrorCategory>>,
}

#[derive(Clone, Default)]
struct CodexSessionRuntimeConfig {
    model: Option<String>,
    permission_mode: Option<String>,
}

struct CodexSessionPump {
    conn: Arc<CodexAppServerConnection>,
    route: NativeThreadRoute,
    notif_rx: mpsc::Receiver<CodexServerNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    pending_permissions_rx: watch::Receiver<usize>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn_id: Arc<Mutex<Option<String>>>,
    soft_cancel_rx: watch::Receiver<u64>,
    soft_cancel_baseline: u64,
    turn_idle_timeout: Duration,
    approval_timeout: Option<Duration>,
    soft_cancel_grace_timeout: Duration,
    temp_dir: Arc<CodexAttachmentTempDir>,
    item_kinds: HashMap<String, TimelineItemKind>,
    active_permit: Option<Arc<Mutex<Option<ConcurrencyPermit>>>>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
}

struct CodexHarnessSessionHandle {
    conn: Arc<CodexAppServerConnection>,
    raw_root_id: String,
    root_session_id: Option<String>,
    blobs_dir: Option<PathBuf>,
    attachment_guard: Option<Arc<dyn AttachmentAccessGuard>>,
    attachment_budget: BlobPromptBudget,
    temp_dir: Arc<CodexAttachmentTempDir>,
    prompts: mpsc::Sender<QueuedTurnRequest>,
    submission: Arc<Mutex<PromptSubmission>>,
    active_turn_id: Arc<Mutex<Option<String>>>,
    soft_cancel_tx: watch::Sender<u64>,
    stop: CancellationToken,
    pump_task: Mutex<Option<JoinHandle<()>>>,
    active_permit: Option<Arc<Mutex<Option<ConcurrencyPermit>>>>,
    runtime_config: Arc<Mutex<CodexSessionRuntimeConfig>>,
}

#[allow(clippy::too_many_arguments)]
fn wrap_opened_codex_session(
    conn: Arc<CodexAppServerConnection>,
    route: NativeThreadRoute,
    notif_rx: mpsc::Receiver<CodexServerNotification>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
    root_session_id: Option<String>,
    runtime: DriverRuntimeConfig,
    session_capabilities: Option<HarnessCapabilities>,
    initial_model: Option<String>,
    initial_permission_mode: Option<String>,
) -> OpenedHarnessSession {
    let raw_root_id = route.raw_root_id.clone();
    let prefixed_id = route.prefixed_root_id.clone();
    let pending_permissions_rx = conn.subscribe_pending_approvals();
    let (prompts_tx, prompts_rx) = mpsc::channel(8);
    let stop = CancellationToken::new();
    let submission = Arc::new(Mutex::new(PromptSubmission::Idle));
    let active_turn_id = Arc::new(Mutex::new(None));
    let (soft_cancel_tx, soft_cancel_rx) = watch::channel(0_u64);
    let temp_dir = Arc::new(CodexAttachmentTempDir::new());
    let runtime_config = Arc::new(Mutex::new(CodexSessionRuntimeConfig::default()));

    let active_permit = runtime.active_permit;
    let mut pump = CodexSessionPump {
        conn: Arc::clone(&conn),
        route,
        notif_rx,
        events_tx,
        pending_permissions_rx,
        submission: Arc::clone(&submission),
        active_turn_id: Arc::clone(&active_turn_id),
        soft_cancel_rx,
        soft_cancel_baseline: 0,
        turn_idle_timeout: runtime.turn_idle_timeout,
        approval_timeout: runtime.approval_timeout,
        soft_cancel_grace_timeout: runtime.soft_cancel_grace_timeout,
        temp_dir: Arc::clone(&temp_dir),
        item_kinds: HashMap::new(),
        active_permit: active_permit.clone(),
        runtime_config: Arc::clone(&runtime_config),
    };
    let pump_stop = stop.clone();
    let pump_task = tokio::spawn(async move {
        pump.run(prompts_rx, pump_stop).await;
    });

    OpenedHarnessSession {
        native_session_id: Some(prefixed_id),
        handle: Arc::new(CodexHarnessSessionHandle {
            conn,
            raw_root_id,
            root_session_id,
            blobs_dir: runtime.blobs_dir,
            attachment_guard: runtime.attachment_guard,
            attachment_budget: runtime.attachment_budget,
            temp_dir,
            prompts: prompts_tx,
            submission,
            active_turn_id,
            soft_cancel_tx,
            stop,
            pump_task: Mutex::new(Some(pump_task)),
            active_permit,
            runtime_config,
        }),
        events: events_rx,
        session_capabilities,
        initial_model,
        initial_permission_mode,
    }
}

enum ThreadScope {
    Root,
    Subagent(String),
    External,
}

impl ThreadScope {
    fn into_subagent_id_opt(self) -> Option<String> {
        match self {
            Self::Root | Self::External => None,
            Self::Subagent(id) => Some(id),
        }
    }
}

impl CodexSessionPump {
    async fn run(
        &mut self,
        mut prompts: mpsc::Receiver<QueuedTurnRequest>,
        stop: CancellationToken,
    ) {
        let outcome = self.pump_loop(&mut prompts, &stop).await;
        prompts.close();
        close_codex_connection(&self.conn).await;
        // 严格确保受管进程组彻底退出并释放句柄后，再清理只读临时附件目录（防 Windows 文件锁残留）。
        self.temp_dir.cleanup();
        if let Some(slot) = &self.active_permit
            && let Ok(mut guard) = slot.lock()
        {
            let _ = guard.take();
        }
        if let Err(err) = outcome {
            let _ = self
                .events_tx
                .send(HarnessStreamEvent::Failed {
                    category: err.category,
                    message: err.message,
                })
                .await;
        }
    }

    async fn pump_loop(
        &mut self,
        prompts: &mut mpsc::Receiver<QueuedTurnRequest>,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => return Ok(()),
                notif = self.notif_rx.recv() => {
                    let Some(notif) = notif else {
                        return Err(self.conn.transport_error().into());
                    };
                    self.forward_idle_notification(&notif).await?;
                }
                req = prompts.recv() => match req {
                    Some(req) => self.run_turn(req, stop).await?,
                    None => return Ok(()),
                }
            }
        }
    }

    async fn forward_idle_notification(
        &mut self,
        notif: &CodexServerNotification,
    ) -> Result<(), PumpFailure> {
        let mapped = self.map_notification(notif);
        for event in mapped {
            if !self.send_event(event).await {
                return Ok(());
            }
        }
        Ok(())
    }

    /// 读取当前会话的运行时模型与受控权限配置快照，映射为 Codex `turn/start` 参数。
    fn snapshot_turn_runtime_config(
        &self,
    ) -> (Option<String>, Option<String>, Option<CodexSandboxPolicy>) {
        let guard = self.runtime_config.lock().ok();
        let model = guard.as_ref().and_then(|g| g.model.clone());
        let (ap, sp) = guard
            .as_ref()
            .and_then(|g| g.permission_mode.as_deref())
            .and_then(resolve_codex_turn_policy)
            .map_or((None, None), |(ap, sp)| (Some(ap.to_owned()), Some(sp)));
        (model, ap, sp)
    }

    async fn run_turn(
        &mut self,
        req: QueuedTurnRequest,
        stop: &CancellationToken,
    ) -> Result<(), PumpFailure> {
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let pre_cancelled = if let Ok(mut guard) = self.submission.lock() {
            if *guard == PromptSubmission::Cancelled {
                *guard = PromptSubmission::Idle;
                true
            } else {
                *guard = PromptSubmission::Submitting;
                false
            }
        } else {
            false
        };
        if pre_cancelled {
            let _ = req.ack.send(Ok(String::new()));
            let _ = self
                .send_event(HarnessStreamEvent::TurnFinished {
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            return Ok(());
        }

        let start_res = match req.launch {
            TurnLaunchKind::Prompt { inputs, effort } => {
                let (selected_model, approval_policy, sandbox_policy) =
                    self.snapshot_turn_runtime_config();
                self.conn
                    .turn_start(&TurnStartParams {
                        thread_id: self.route.raw_root_id.clone(),
                        input: inputs,
                        cwd: None,
                        effort,
                        model: selected_model,
                        approval_policy,
                        sandbox_policy,
                        extra: BTreeMap::new(),
                    })
                    .await
                    .map(|started| started.turn.id)
            }
            TurnLaunchKind::Review { target } => self
                .conn
                .review_start(&ReviewStartParams {
                    thread_id: self.route.raw_root_id.clone(),
                    target,
                    delivery: Some("inline".to_owned()),
                    extra: BTreeMap::new(),
                })
                .await
                .map(|started| started.turn.id),
        };

        let started_turn_id = match start_res {
            Ok(turn_id) => {
                if !turn_id.trim().is_empty() {
                    let _ = self
                        .send_event(HarnessStreamEvent::TurnStarted {
                            native_turn_id: turn_id.clone(),
                        })
                        .await;
                }
                let _ = req.ack.send(Ok(turn_id.clone()));
                turn_id
            }
            Err(err) => {
                if let Ok(mut guard) = self.submission.lock() {
                    *guard = PromptSubmission::Idle;
                }
                let cat = map_codex_driver_error(&err);
                let _ = req.ack.send(Err(cat));
                return Err(err.into());
            }
        };

        if let Ok(mut turn_guard) = self.active_turn_id.lock() {
            *turn_guard = Some(started_turn_id.clone());
        }
        if let Ok(mut sub_guard) = self.submission.lock() {
            if *sub_guard == PromptSubmission::Cancelled {
                let _ = self.conn.turn_interrupt_nonblocking(&TurnInterruptParams {
                    thread_id: self.route.raw_root_id.clone(),
                    turn_id: started_turn_id,
                    extra: BTreeMap::new(),
                });
            }
            *sub_guard = PromptSubmission::Idle;
        }

        let turn_outcome = self.await_turn(stop).await;
        if let Ok(mut turn_guard) = self.active_turn_id.lock() {
            *turn_guard = None;
        }
        let stop_reason = turn_outcome?;
        self.soft_cancel_baseline = *self.soft_cancel_rx.borrow_and_update();
        let _ = self
            .send_event(HarnessStreamEvent::TurnFinished { stop_reason })
            .await;
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    async fn await_turn(&mut self, stop: &CancellationToken) -> Result<String, PumpFailure> {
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
                () = stop.cancelled() => {
                    return Err(PumpFailure {
                        category: ContractErrorCategory::InternalUnavailable,
                        message: "Codex 会话已关闭".to_owned(),
                    });
                }
                notif = self.notif_rx.recv() => {
                    let notif = notif.ok_or_else(|| PumpFailure::from(self.conn.transport_error()))?;
                    let owned = self.route.owns_thread(notif.thread_id());
                    if owned {
                        watchdog.reset_on_activity();
                        idle_sleep.as_mut().reset(watchdog.sleep_deadline());
                    }

                    // 优先向控制面交付增量，再裁决终态。
                    let mapped = self.map_notification(&notif);
                    for event in mapped {
                        if !self.send_event(event).await {
                            return Err(PumpFailure {
                                category: ContractErrorCategory::InternalUnavailable,
                                message: "控制面事件通道已关闭".to_owned(),
                            });
                        }
                    }

                    if let CodexServerNotification::TurnCompleted { thread_id, turn } = &notif
                        && thread_id == &self.route.raw_root_id
                    {
                        match turn.status {
                            CodexTurnStatus::Completed => return Ok("end_turn".to_owned()),
                            CodexTurnStatus::Interrupted => return Ok("cancelled".to_owned()),
                            CodexTurnStatus::Failed => {
                                let (hint, msg) = turn
                                    .error
                                    .as_ref()
                                    .map_or((DriverErrorHint::None, "Codex 回合执行失败"), sanitize_turn_error_message);
                                let _ = hint;
                                return Err(PumpFailure {
                                    category: ContractErrorCategory::InternalUnavailable,
                                    message: msg.to_owned(),
                                });
                            }
                            CodexTurnStatus::InProgress | CodexTurnStatus::Unknown => {
                                return Ok("end_turn".to_owned());
                            }
                        }
                    }
                    if let CodexServerNotification::Error {
                        thread_id,
                        will_retry: false,
                        error,
                        ..
                    } = &notif
                        && thread_id == &self.route.raw_root_id
                    {
                        let (_hint, msg) = sanitize_turn_error_message(error);
                        return Err(PumpFailure {
                            category: ContractErrorCategory::InternalUnavailable,
                            message: msg.to_owned(),
                        });
                    }
                }
                changed = self.pending_permissions_rx.changed(), if watch_open => {
                    match changed {
                        Ok(()) => {
                            let count = *self.pending_permissions_rx.borrow_and_update();
                            watchdog.sync_pending_approvals(count);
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
                    return Err(PumpFailure::from(DriverError::Timeout {
                        operation: "Codex App Server 软取消宽限期超时，已强杀受管进程组",
                    }));
                }
                () = &mut idle_sleep, if !watchdog.is_suspended() => {
                    if watchdog.is_suspended() {
                        continue;
                    }
                    return Err(PumpFailure::from(watchdog.timeout_error(false)));
                }
            }
        }
    }

    async fn send_event(&self, event: HarnessStreamEvent) -> bool {
        let Ok(permit) = self.events_tx.reserve().await else {
            return false;
        };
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
        true
    }

    fn thread_scope_for(&self, thread_id: &str) -> ThreadScope {
        if thread_id == self.route.raw_root_id {
            ThreadScope::Root
        } else if self.route.owns_subagent(thread_id) {
            ThreadScope::Subagent(thread_id.to_owned())
        } else {
            ThreadScope::External
        }
    }

    #[allow(clippy::too_many_lines)]
    fn map_notification(&mut self, notif: &CodexServerNotification) -> Vec<HarnessStreamEvent> {
        let mut out = Vec::new();
        match notif {
            CodexServerNotification::ItemStarted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    thread_id,
                    scope.into_subagent_id_opt(),
                    item,
                    false,
                    &mut out,
                );
            }
            CodexServerNotification::ItemCompleted {
                thread_id, item, ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if matches!(scope, ThreadScope::External) {
                    return out;
                }
                self.project_item(
                    thread_id,
                    scope.into_subagent_id_opt(),
                    item,
                    true,
                    &mut out,
                );
            }
            CodexServerNotification::AgentMessageDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: scope.into_subagent_id_opt(),
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::ReasoningTextDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::ReasoningSummaryTextDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: scope.into_subagent_id_opt(),
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::PlanDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::CommandExecutionOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            }
            | CodexServerNotification::FileChangeOutputDelta {
                thread_id,
                item_id,
                delta,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let sub_scope = scope.into_subagent_id_opt();
                    let kind = self
                        .item_kinds
                        .get(item_id)
                        .copied()
                        .unwrap_or(TimelineItemKind::ToolCall);
                    out.push(HarnessStreamEvent::Delta {
                        item_key: item_id.clone(),
                        subagent_session_id: sub_scope,
                        kind,
                        is_complete: false,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(delta.clone()),
                    });
                }
            }
            CodexServerNotification::TurnCompleted { thread_id, turn }
                if thread_id != &self.route.raw_root_id
                    && self.route.owns_subagent(thread_id)
                    && turn.status != CodexTurnStatus::InProgress
                    && self.route.try_mark_terminal_sent(thread_id) =>
            {
                let stop_reason = match turn.status {
                    CodexTurnStatus::Interrupted => "cancelled",
                    CodexTurnStatus::Failed => "error",
                    _ => "end_turn",
                };
                out.push(HarnessStreamEvent::SubagentTurnFinished {
                    subagent_session_id: thread_id.clone(),
                    stop_reason: stop_reason.to_owned(),
                });
            }
            CodexServerNotification::TurnStarted { thread_id, turn } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root)
                    && !turn.id.trim().is_empty()
                {
                    out.push(HarnessStreamEvent::TurnStarted {
                        native_turn_id: turn.id.clone(),
                    });
                }
            }
            CodexServerNotification::TurnDiffUpdated {
                thread_id, diff, ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: "turn-diff".to_owned(),
                        item_id: "turn-diff".to_owned(),
                        files: vec![HarnessFileDiffItem {
                            path: String::new(),
                            kind: FileDiffChangeKind::Update,
                            move_path: None,
                            diff: diff.clone(),
                        }],
                        is_complete: false,
                    });
                }
            }
            CodexServerNotification::FileChangePatchUpdated {
                thread_id,
                item_id,
                changes,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    let files = changes.iter().map(map_codex_patch_change).collect();
                    out.push(HarnessStreamEvent::FileDiff {
                        item_key: format!("diff:{item_id}"),
                        item_id: item_id.clone(),
                        files,
                        is_complete: true,
                    });
                }
            }
            CodexServerNotification::ThreadTokenUsageUpdated {
                thread_id,
                token_usage,
                ..
            } => {
                if matches!(self.thread_scope_for(thread_id), ThreadScope::Root) {
                    out.push(HarnessStreamEvent::TurnUsage {
                        usage: map_codex_token_usage(token_usage),
                    });
                }
            }
            CodexServerNotification::TurnPlanUpdated {
                thread_id,
                explanation,
                plan,
                ..
            } => {
                let scope = self.thread_scope_for(thread_id);
                if !matches!(scope, ThreadScope::External) {
                    let payload = map_codex_turn_plan(explanation.as_deref(), plan);
                    tracing::debug!(
                        item_count = payload.items.len(),
                        has_title = payload.title.is_some(),
                        "codex_turn_plan_mapped"
                    );
                    out.push(HarnessStreamEvent::PlanChecklist {
                        subagent_session_id: scope.into_subagent_id_opt(),
                        payload,
                    });
                }
            }
            CodexServerNotification::TurnCompleted { .. }
            | CodexServerNotification::ThreadReverted { .. }
            | CodexServerNotification::ServerRequestResolved { .. }
            | CodexServerNotification::Error { .. }
            | CodexServerNotification::Unknown { .. } => {}
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn project_item(
        &mut self,
        source_thread_id: &str,
        sub_scope: Option<String>,
        item: &CodexThreadItem,
        is_complete: bool,
        out: &mut Vec<HarnessStreamEvent>,
    ) {
        match item {
            CodexThreadItem::CollabAgentToolCall {
                id,
                sender_thread_id,
                receiver_thread_ids,
                prompt,
                agents_states,
                ..
            } => {
                if sender_thread_id != source_thread_id {
                    return;
                }
                for child in receiver_thread_ids {
                    if !self
                        .route
                        .register_subagent_if_valid(sender_thread_id, child)
                    {
                        continue;
                    }
                    let parent_session_id = if sender_thread_id == &self.route.raw_root_id {
                        self.route.prefixed_root_id.clone()
                    } else {
                        sender_thread_id.clone()
                    };
                    let status = agents_states
                        .get(child)
                        .map_or(SubagentStatus::Running, |state| {
                            map_collab_status(state.status)
                        });
                    let title = prompt
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map_or_else(
                            || format!("子智能体 {child}"),
                            |s| {
                                let preview: String = s.chars().take(64).collect();
                                preview
                            },
                        );
                    out.push(HarnessStreamEvent::SubagentDelegated {
                        delegation_id: format!("collab:{id}:{child}"),
                        subagent_session_id: child.clone(),
                        parent_session_id,
                        parent_tool_call_id: Some(id.clone()),
                        title,
                        status,
                    });
                    if matches!(
                        status,
                        SubagentStatus::Completed
                            | SubagentStatus::Cancelled
                            | SubagentStatus::Failed
                    ) && self.route.try_mark_terminal_sent(child)
                    {
                        let stop_reason = match status {
                            SubagentStatus::Cancelled => "cancelled",
                            SubagentStatus::Failed => "error",
                            _ => "end_turn",
                        };
                        out.push(HarnessStreamEvent::SubagentTurnFinished {
                            subagent_session_id: child.clone(),
                            stop_reason: stop_reason.to_owned(),
                        });
                    }
                }
            }
            CodexThreadItem::AgentMessage { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::AssistantMessage);
                if is_complete || !text.is_empty() {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: id.clone(),
                        subagent_session_id: sub_scope,
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete,
                        merge_mode: if is_complete && !text.is_empty() {
                            DeltaMergeMode::Replace
                        } else {
                            DeltaMergeMode::Append
                        },
                        text_delta: (!text.is_empty()).then(|| text.clone()),
                    });
                }
            }
            CodexThreadItem::Reasoning {
                id,
                summary,
                content,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ReasoningBlock);
                let text = if summary.is_empty() {
                    content.join("\n")
                } else {
                    summary.join("\n")
                };
                if is_complete || !text.is_empty() {
                    out.push(HarnessStreamEvent::Delta {
                        item_key: id.clone(),
                        subagent_session_id: sub_scope,
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete,
                        merge_mode: if is_complete && !text.is_empty() {
                            DeltaMergeMode::Replace
                        } else {
                            DeltaMergeMode::Append
                        },
                        text_delta: (!text.is_empty()).then_some(text),
                    });
                }
            }
            CodexThreadItem::Plan { id, text } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: if is_complete && !text.is_empty() {
                        DeltaMergeMode::Replace
                    } else {
                        DeltaMergeMode::Append
                    },
                    text_delta: Some(if text.is_empty() {
                        "计划".to_owned()
                    } else {
                        text.clone()
                    }),
                });
            }
            CodexThreadItem::CommandExecution { id, status, .. } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "终端命令 ({})",
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::FileChange {
                id,
                status,
                changes,
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "文件变更（{} 项，{}）",
                        changes.len(),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::McpToolCall {
                id, tool, status, ..
            } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "MCP 工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::DynamicToolCall { id, tool, status } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some(format!(
                        "动态工具 {} ({})",
                        tool.as_deref().unwrap_or("tool"),
                        status.as_deref().unwrap_or(if is_complete {
                            "completed"
                        } else {
                            "running"
                        })
                    )),
                });
            }
            CodexThreadItem::WebSearch { id, .. } => {
                self.item_kinds
                    .insert(id.clone(), TimelineItemKind::ToolCall);
                out.push(HarnessStreamEvent::Delta {
                    item_key: id.clone(),
                    subagent_session_id: sub_scope,
                    kind: TimelineItemKind::ToolCall,
                    is_complete,
                    merge_mode: DeltaMergeMode::Replace,
                    text_delta: Some("网络检索".to_owned()),
                });
            }
            CodexThreadItem::UserMessage { .. } | CodexThreadItem::Unknown { .. } => {}
        }
    }
}

const fn map_collab_status(status: CollabAgentStatus) -> SubagentStatus {
    match status {
        CollabAgentStatus::PendingInit
        | CollabAgentStatus::Running
        | CollabAgentStatus::Unknown => SubagentStatus::Running,
        CollabAgentStatus::Completed => SubagentStatus::Completed,
        CollabAgentStatus::Interrupted => SubagentStatus::Cancelled,
        CollabAgentStatus::Errored | CollabAgentStatus::Shutdown | CollabAgentStatus::NotFound => {
            SubagentStatus::Failed
        }
    }
}

impl CodexHarnessSessionHandle {
    fn submit_prompt_internal(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
        effort: Option<&str>,
    ) -> BoxFuture<'static, Result<(), ContractErrorCategory>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let effort = effort.map(str::to_owned);
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let temp_dir = Arc::clone(&self.temp_dir);
        let prompts = self.prompts.clone();
        Box::pin(async move {
            let inputs = tokio::task::spawn_blocking(move || {
                build_codex_turn_inputs_with_attachments(
                    &raw_thread_id,
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    blobs_dir.as_deref(),
                    attachment_guard.as_deref(),
                    &temp_dir,
                    attachment_budget,
                )
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
            let (ack_tx, ack_rx) = oneshot::channel();
            prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Prompt { inputs, effort },
                    ack: ack_tx,
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map(|_| ())
        })
    }
}

impl HarnessSessionHandle for CodexHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.submit_prompt_internal(text, attachment_blob_ids, None)
    }

    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        self.submit_prompt_internal(text, attachment_blob_ids, effort)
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
            let normalized_mode = match permission_mode {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || resolve_codex_turn_policy(trimmed).is_none() {
                        return Err(ContractErrorCategory::InvalidRequest);
                    }
                    Some(trimmed.to_owned())
                }
                None => None,
            };
            let mut guard = self
                .runtime_config
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            if let Some(m) = normalized_model {
                guard.model = Some(m);
            }
            if let Some(pm) = normalized_mode {
                guard.permission_mode = Some(pm);
            }
            Ok(())
        })
    }

    fn steer<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        let raw_thread_id = self.raw_root_id.clone();
        let root_session_id = self.root_session_id.clone();
        let text = text.to_owned();
        let attachment_blob_ids = attachment_blob_ids.to_vec();
        let expected_turn_id = expected_native_turn_id.trim().to_owned();
        let blobs_dir = self.blobs_dir.clone();
        let attachment_guard = self.attachment_guard.clone();
        let attachment_budget = self.attachment_budget;
        let temp_dir = Arc::clone(&self.temp_dir);
        let conn = Arc::clone(&self.conn);
        Box::pin(async move {
            if expected_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let thread_id_for_input = raw_thread_id.clone();
            let input = tokio::task::spawn_blocking(move || {
                build_codex_turn_inputs_with_attachments(
                    &thread_id_for_input,
                    root_session_id.as_deref(),
                    &text,
                    &attachment_blob_ids,
                    blobs_dir.as_deref(),
                    attachment_guard.as_deref(),
                    &temp_dir,
                    attachment_budget,
                )
            })
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
            // `turn/steer` 必须直接并发穿透当前连接，绝不可经过串行 `prompts` 队列以免死锁活跃回合。
            let res = conn
                .turn_steer(&TurnSteerParams {
                    thread_id: raw_thread_id,
                    expected_turn_id,
                    input,
                    client_user_message_id: None,
                    extra: BTreeMap::new(),
                })
                .await
                .map_err(|err| map_codex_driver_error(&err))?;
            Ok(res.turn_id)
        })
    }

    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        let thread_id = self.raw_root_id.clone();
        let before_turn_id = before_native_turn_id.trim().to_owned();
        let conn = Arc::clone(&self.conn);
        Box::pin(async move {
            if before_turn_id.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            conn.thread_revert(&ThreadRevertParams {
                thread_id,
                before_turn_id,
                extra: BTreeMap::new(),
            })
            .await
            .map(|_| ())
            .map_err(|err| map_codex_driver_error(&err))
        })
    }

    fn start_review(
        &self,
        target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        let prompts = self.prompts.clone();
        let codex_target = map_review_target_to_codex(target);
        Box::pin(async move {
            let (ack_tx, ack_rx) = oneshot::channel();
            prompts
                .send(QueuedTurnRequest {
                    launch: TurnLaunchKind::Review {
                        target: codex_target,
                    },
                    ack: ack_tx,
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            if let Ok(mut guard) = self.submission.lock()
                && *guard == PromptSubmission::Submitting
            {
                *guard = PromptSubmission::Cancelled;
            }
            let turn_id = self.active_turn_id.lock().ok().and_then(|g| g.clone());
            if let Some(turn_id) = turn_id {
                self.conn
                    .turn_interrupt_nonblocking(&TurnInterruptParams {
                        thread_id: self.raw_root_id.clone(),
                        turn_id,
                        extra: BTreeMap::new(),
                    })
                    .map_err(|err| map_codex_driver_error(&err))?;
            }
            let next = self.soft_cancel_tx.borrow().saturating_add(1);
            let _ = self.soft_cancel_tx.send(next);
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        Box::pin(async move {
            self.stop.cancel();
            let handle = self
                .pump_task
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(handle) = handle {
                let _ = handle.await;
            }
            close_codex_connection(&self.conn).await;
            // 二次幂等兜底：此时泵已退出且受管子进程组已彻底终止，安全清除只读临时文件与目录并释放并发许可。
            self.temp_dir.cleanup();
            if let Some(slot) = &self.active_permit
                && let Ok(mut guard) = slot.lock()
            {
                let _ = guard.take();
            }
            Ok(())
        })
    }
}

impl Drop for CodexHarnessSessionHandle {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

async fn forward_codex_approval(
    req: CodexApprovalRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> CodexApprovalDecision {
    let seq = NEXT_CODEX_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_codex_{seq}");
    let tool_name = match req.meta.kind {
        CodexApprovalKind::CommandExecution => "终端命令执行".to_owned(),
        CodexApprovalKind::FileChange => "工作区文件修改".to_owned(),
    };
    let options = standard_codex_approval_options();

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id: approval_id.clone(),
        subagent_session_id,
        tool_call_id: req.meta.item_id,
        tool_name,
        options,
        responder,
        response_committed: committed_rx,
    });
    if events_tx.send(event).await.is_err() {
        return CodexApprovalDecision::Cancel;
    }

    tokio::spawn(async move {
        let committed = req.response_committed.await.unwrap_or(false);
        let _ = committed_tx.send(committed);
        if !committed {
            let _ = events_tx
                .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                .await;
        }
    });

    match resp_rx.await {
        Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
            CodexApprovalDecision::from_raw_json_or_id(&option_id_raw_json)
        }
        Ok(HarnessPermissionDecision::Cancelled) | Err(_) => CodexApprovalDecision::Cancel,
    }
}

async fn forward_codex_user_input(
    req: CodexUserInputRequest,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    subagent_session_id: Option<String>,
) -> DriverElicitationDecision {
    let seq = NEXT_CODEX_ELICITATION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let elicitation_id = format!("elicit_codex_{seq}");
    let wire_questions = driver_questions_to_wire(&req.questions);

    let (responder, resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
    let (committed_tx, committed_rx) = oneshot::channel();
    let event = HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
        elicitation_id: elicitation_id.clone(),
        subagent_session_id,
        questions: wire_questions,
        allow_custom_input: req.allow_custom_input,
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

fn standard_codex_approval_options() -> Vec<HarnessPermissionOption> {
    [
        ("accept", "允许本次", "allow_once"),
        ("acceptForSession", "本会话内允许", "allow_always"),
        ("decline", "拒绝并继续", "reject_once"),
        ("cancel", "拒绝并中断回合", "reject_always"),
    ]
    .into_iter()
    .map(|(id, label, kind)| {
        let raw = format!("\"{id}\"");
        HarnessPermissionOption {
            option_id: id.to_owned(),
            option_id_raw_json: raw.clone(),
            label: Some(label.to_owned()),
            kind: Some(kind.to_owned()),
            raw_json: format!("{{\"optionId\":{raw},\"name\":\"{label}\",\"kind\":\"{kind}\"}}"),
        }
    })
    .collect()
}

fn map_review_target_to_codex(target: ReviewTargetWire) -> CodexReviewTarget {
    match target {
        ReviewTargetWire::UncommittedChanges => CodexReviewTarget::UncommittedChanges,
        ReviewTargetWire::BaseBranch { branch } => CodexReviewTarget::BaseBranch { branch },
        ReviewTargetWire::Commit { sha, title } => CodexReviewTarget::Commit { sha, title },
        ReviewTargetWire::Custom { instructions } => CodexReviewTarget::Custom { instructions },
    }
}

fn map_codex_patch_change(change: &CodexFilePatchChange) -> HarnessFileDiffItem {
    let (kind, move_path) = match &change.kind {
        CodexPatchChangeKind::Add => (FileDiffChangeKind::Add, None),
        CodexPatchChangeKind::Delete => (FileDiffChangeKind::Delete, None),
        CodexPatchChangeKind::Update { move_path } => {
            (FileDiffChangeKind::Update, move_path.clone())
        }
        CodexPatchChangeKind::Unknown => (FileDiffChangeKind::Unknown, None),
    };
    HarnessFileDiffItem {
        path: change.path.clone(),
        kind,
        move_path,
        diff: change.diff.clone(),
    }
}

const fn map_token_breakdown(usage: &CodexTokenUsageBreakdown) -> TokenUsageBreakdownWire {
    TokenUsageBreakdownWire {
        input_tokens: usage.input_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        cache_write_input_tokens: usage.cache_write_input_tokens,
        output_tokens: usage.output_tokens,
        reasoning_output_tokens: usage.reasoning_output_tokens,
        total_tokens: usage.total_tokens,
    }
}

const fn map_codex_token_usage(usage: &CodexThreadTokenUsage) -> TurnUsagePayload {
    TurnUsagePayload {
        last: map_token_breakdown(&usage.last),
        total: map_token_breakdown(&usage.total),
        model_context_window: usage.model_context_window,
    }
}

fn map_codex_turn_plan(
    explanation: Option<&str>,
    plan: &[CodexTurnPlanStep],
) -> PlanChecklistPayload {
    let title = explanation
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut items = Vec::with_capacity(plan.len());
    for step in plan {
        let text = step.step.trim();
        if text.is_empty() {
            continue;
        }
        let status = match step.status {
            CodexTurnPlanStepStatus::Pending => PlanChecklistItemStatus::Pending,
            CodexTurnPlanStepStatus::InProgress => PlanChecklistItemStatus::InProgress,
            CodexTurnPlanStepStatus::Completed => PlanChecklistItemStatus::Completed,
            CodexTurnPlanStepStatus::Unknown => PlanChecklistItemStatus::Unknown,
        };
        items.push(PlanChecklistItem {
            id: format!("step-{}", items.len() + 1),
            text: text.to_owned(),
            status,
        });
    }
    PlanChecklistPayload { title, items }
}

fn map_codex_driver_error(err: &DriverError) -> ContractErrorCategory {
    if err.is_active_turn_not_steerable() {
        return ContractErrorCategory::InvalidRequest;
    }
    match err {
        DriverError::CapabilityUnsupported { .. } => ContractErrorCategory::CapabilityUnsupported,
        DriverError::ProtocolIncompatible { .. } => ContractErrorCategory::ProtocolIncompatible,
        DriverError::InvalidPayload { .. } | DriverError::LineTooLarge { .. } => {
            ContractErrorCategory::InvalidRequest
        }
        DriverError::JsonRpcError {
            code: -32600 | -32602,
            ..
        } => ContractErrorCategory::InvalidRequest,
        DriverError::ProcessSpawnFailed { .. }
        | DriverError::TransportClosed { .. }
        | DriverError::Timeout { .. }
        | DriverError::JsonRpcError { .. }
        | DriverError::ShutdownFailed { .. } => ContractErrorCategory::InternalUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_harness_driver::CollabAgentToolCallStatus;

    #[test]
    fn observe_notification_rejects_mismatched_outer_thread_source() {
        let route = NativeThreadRoute::new("root-1".to_owned());
        let spoofed = CodexServerNotification::ItemStarted {
            thread_id: "external-rogue-thread".to_owned(),
            turn_id: "t-1".to_owned(),
            item: CodexThreadItem::CollabAgentToolCall {
                id: "collab-spoof".to_owned(),
                tool: auriga_harness_driver::CollabAgentTool::SpawnAgent,
                status: CollabAgentToolCallStatus::InProgress,
                sender_thread_id: "root-1".to_owned(),
                receiver_thread_ids: vec!["rogue-child".to_owned()],
                prompt: None,
                agents_states: BTreeMap::new(),
            },
        };
        route.observe_notification(&spoofed);
        assert!(!route.owns_subagent("rogue-child"));
        assert!(!route.owns_thread(Some("rogue-child")));

        let legitimate = CodexServerNotification::ItemStarted {
            thread_id: "root-1".to_owned(),
            turn_id: "t-1".to_owned(),
            item: CodexThreadItem::CollabAgentToolCall {
                id: "collab-real".to_owned(),
                tool: auriga_harness_driver::CollabAgentTool::SpawnAgent,
                status: CollabAgentToolCallStatus::InProgress,
                sender_thread_id: "root-1".to_owned(),
                receiver_thread_ids: vec!["real-child".to_owned()],
                prompt: None,
                agents_states: BTreeMap::new(),
            },
        };
        route.observe_notification(&legitimate);
        assert!(route.owns_subagent("real-child"));
        assert!(route.owns_thread(Some("real-child")));
    }

    #[test]
    fn collect_codex_thread_preview_truncates_oversized_turns_within_frame_budget() {
        use auriga_contract::{
            CommandOutcome, CommandResponse, ExternalPreviewItem, ExternalSessionPreviewResult,
            MAX_CONTROL_FRAME_BYTES, ServerFrame, codec::encode_frame_bytes,
        };
        use auriga_control_plane::ports::harness::MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES;

        let turns: Vec<CodexTurn> = (0..100)
            .map(|turn_idx| CodexTurn {
                id: format!("turn-{turn_idx}"),
                items: Some(vec![CodexThreadItem::AgentMessage {
                    id: format!("msg-{turn_idx}"),
                    text: format!("codex-{turn_idx}-{}", "汉".repeat(3000)),
                }]),
                status: CodexTurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                extra: BTreeMap::new(),
            })
            .collect();

        let preview = collect_codex_thread_preview(turns);
        assert!(preview.truncated);
        assert!(!preview.items.is_empty());
        assert!(preview.items.len() < 100);
        for item in &preview.items {
            assert!(item.text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        }

        let wire = ServerFrame::CommandResult {
            request_id: "req-codex-trunc".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                    native_session_id: "codex-thread:t-oversized".to_owned(),
                    items: preview
                        .items
                        .into_iter()
                        .map(|i| ExternalPreviewItem {
                            kind: i.kind,
                            text: i.text,
                            is_complete: i.is_complete,
                            subagent_session_id: i.subagent_session_id,
                        })
                        .collect(),
                    truncated: preview.truncated,
                }),
            },
        };
        let encoded = encode_frame_bytes(&wire).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded.len() < MAX_CONTROL_FRAME_BYTES);
    }

    #[tokio::test]
    async fn codex_read_warmer_evict_workspace_waits_for_slot_lock_and_in_flight_closes() {
        use std::sync::atomic::AtomicBool;

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let ws = std::env::temp_dir().join(format!("auriga-codex-rw-evict-{nanos}"));
        std::fs::create_dir_all(&ws).expect("mkdir");
        let ws_str = ws.to_string_lossy().into_owned();
        let ws_key = canonicalize_codex_warmer_workspace(&ws_str);

        let warmer = Arc::new(CodexReadWarmer::new(Duration::from_millis(50)));
        let slot = warmer
            .get_or_create_slot(&ReadWarmerKey::new(&ws_str, "codex"))
            .await;

        // 模拟槽互斥锁（如 reaper 或未复用 finish 关闭期间）持有 50ms 后释放。
        let slot_done = Arc::new(AtomicBool::new(false));
        let slot_done_bg = Arc::clone(&slot_done);
        let slot_guard = Arc::clone(&slot.inner).lock_owned().await;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            slot_done_bg.store(true, Ordering::Release);
            drop(slot_guard);
        });

        let drop_close_done = Arc::new(AtomicBool::new(false));
        let drop_close_bg = Arc::clone(&drop_close_done);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            drop_close_bg.store(true, Ordering::Release);
        });
        warmer.record_in_flight_close(&ws_key, handle);

        warmer.evict_workspace(&ws_str).await;
        assert!(
            slot_done.load(Ordering::Acquire),
            "evict_workspace 必须等待持有槽互斥锁的关闭路径释放后返回"
        );
        assert!(
            drop_close_done.load(Ordering::Acquire),
            "evict_workspace 必须等待异步 Drop 关闭句柄彻底退出后返回"
        );
        assert!(warmer.slots.lock().await.is_empty());

        let _ = std::fs::remove_dir_all(&ws);
    }
}
