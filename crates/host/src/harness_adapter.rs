//! 宿主下行 ACP 驱动适配器（实现控制面 `ports::harness::HarnessPort`）。
//!
//! 负责将 `HarnessLaunchSpec` 映射到脱敏后的无 Shell 子进程启动参数与 `LoginEnvSnapshot`、
//! 通过 `auriga-harness-driver::connect_acp` 完成 ACP v1/v2 协商与 `session/new` / `session/resume` / `session/load`，
//! 并以确定性泵任务保证全部 `session/update` 增量先于 `TurnFinished` 抵达 `SessionActor`。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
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
    AcpUpdateEvent, PermissionDecisionOutcome, SessionCancelParams, SessionDeleteParams,
    SessionListParams, SessionLoadParams, SessionNewParams, SessionPromptParams,
    SessionResumeParams, connect_acp,
};
use auriga_platform::env::{LoginEnvSnapshot, capture_login_shell_env};
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot};

use crate::logging::redact_sensitive_text;

static NEXT_APPROVAL_ID_SEQ: AtomicU64 = AtomicU64::new(1);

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
    login_env: LoginEnvSnapshot,
    request_timeout: Duration,
}

impl HostHarnessAdapter {
    /// 构造默认宿主下行适配器（捕获脱敏登录环境变量，默认请求超时 30 秒）。
    #[must_use]
    pub fn new(registry: Arc<ManagedProcessRegistry>, commands: HarnessRegistryConfig) -> Self {
        let login_env = capture_login_shell_env(Duration::from_secs(3))
            .unwrap_or_else(|_| LoginEnvSnapshot::from_filtered_map(std::env::vars().collect()));
        Self {
            registry,
            commands: RwLock::new(commands),
            login_env,
            request_timeout: Duration::from_secs(30),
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
        Self {
            registry,
            commands: RwLock::new(commands),
            login_env,
            request_timeout,
        }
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

    fn build_base_launch_config(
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

        let mut proc_spec = ManagedProcessSpec::new(&cmd.program);
        proc_spec.args.clone_from(&cmd.args);
        proc_spec.cwd = Some(PathBuf::from(&spec.workspace_path));
        proc_spec.base_env = self.login_env.as_env_map().clone();
        proc_spec.env_overrides.clone_from(&cmd.env_overrides);
        proc_spec.inherit_parent_env = false;

        let mut cfg = AcpLaunchConfig::new(proc_spec);
        cfg.request_timeout = self.request_timeout;
        Ok(cfg)
    }

    fn build_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        root_native_id: Arc<OnceLock<String>>,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec)?;
        cfg.permission_handler = Some(Arc::new(move |req: AcpPermissionRequest| {
            let tx = events_tx.clone();
            let root_slot = Arc::clone(&root_native_id);
            Box::pin(async move { forward_permission_request(req, tx, &root_slot).await })
        }));
        Ok(cfg)
    }

    fn build_short_lived_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
    ) -> Result<AcpLaunchConfig, ContractErrorCategory> {
        let mut cfg = self.build_base_launch_config(spec)?;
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
        let root_native_id = Arc::new(OnceLock::new());
        let cfg_res =
            self.build_launch_config(&spec, events_tx.clone(), Arc::clone(&root_native_id));
        Box::pin(async move {
            let cfg = cfg_res?;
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
                Ok(c) => c,
                Err(err) => {
                    let _ = conn.shutdown().await;
                    return Err(map_driver_error(&err));
                }
            };
            let _ = root_native_id.set(created.session_id.clone());
            Ok(wrap_opened_session(
                conn,
                created.session_id,
                root_native_id,
                update_rx,
                events_tx,
                events_rx,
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
        let root_native_id = Arc::new(OnceLock::new());
        let cfg_res =
            self.build_launch_config(&spec, events_tx.clone(), Arc::clone(&root_native_id));
        Box::pin(async move {
            let cfg = cfg_res?;
            let (conn, mut update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let conn = Arc::new(conn);
            let resume_res = conn
                .session_resume(&SessionResumeParams {
                    session_id: native_session_id.clone(),
                    cwd: spec.workspace_path.clone(),
                    extra: BTreeMap::new(),
                })
                .await;
            let resolved_id = match resume_res {
                Ok(resumed) => resumed.session_id.unwrap_or(native_session_id),
                Err(AcpDriverError::CapabilityUnsupported { .. }) => {
                    // 回退 session/load 时边请求边消费历史重放更新，防止写满 256 槽通道阻塞 stdout 读线程导致死锁。
                    let load_params = SessionLoadParams {
                        session_id: native_session_id.clone(),
                        cwd: spec.workspace_path,
                        extra: BTreeMap::new(),
                    };
                    let mut load_fut = std::pin::pin!(conn.session_load(&load_params));
                    let mut update_open = true;
                    let load_res = loop {
                        tokio::select! {
                            biased;
                            res = &mut load_fut => break res,
                            ev = update_rx.recv(), if update_open => {
                                if ev.is_none() {
                                    update_open = false;
                                }
                            }
                        }
                    };
                    match load_res {
                        Ok(loaded) => {
                            while update_rx.try_recv().is_ok() {}
                            loaded.session_id.unwrap_or(native_session_id)
                        }
                        Err(err) => {
                            let _ = conn.shutdown().await;
                            return Err(map_driver_error(&err));
                        }
                    }
                }
                Err(err) => {
                    let _ = conn.shutdown().await;
                    return Err(map_driver_error(&err));
                }
            };
            let _ = root_native_id.set(resolved_id.clone());
            Ok(wrap_opened_session(
                conn,
                resolved_id,
                root_native_id,
                update_rx,
                events_tx,
                events_rx,
            ))
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        let registry = Arc::clone(&self.registry);
        let cfg_res = self.build_short_lived_launch_config(&spec);
        Box::pin(async move {
            let cfg = cfg_res?;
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
            let _ = conn.shutdown().await;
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
        let cfg_res = self.build_short_lived_launch_config(&spec);
        Box::pin(async move {
            let cfg = cfg_res?;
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
            let _ = conn.shutdown().await;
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
        let cfg_res = self.build_short_lived_launch_config(&spec);
        Box::pin(async move {
            let cfg = cfg_res?;
            let (conn, _update_rx) = connect_acp(registry, cfg)
                .await
                .map_err(|err| map_driver_error(&err))?;
            let rpc_res = conn
                .session_delete(&SessionDeleteParams {
                    session_id: native_session_id,
                    extra: BTreeMap::new(),
                })
                .await;
            let _ = conn.shutdown().await;
            let deleted = rpc_res.map_err(|err| map_driver_error(&err))?;
            Ok(deleted.deleted.unwrap_or(true))
        })
    }
}

fn wrap_opened_session(
    conn: Arc<AcpConnection>,
    native_session_id: String,
    root_native_id: Arc<OnceLock<String>>,
    update_rx: mpsc::Receiver<AcpUpdateEvent>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
    events_rx: mpsc::Receiver<HarnessStreamEvent>,
) -> OpenedHarnessSession {
    let (prompt_tx, prompt_rx) = mpsc::channel::<(String, oneshot::Sender<()>)>(16);
    tokio::spawn(run_session_pump(
        Arc::clone(&conn),
        native_session_id.clone(),
        root_native_id,
        update_rx,
        prompt_rx,
        events_tx,
    ));
    let handle: Arc<dyn HarnessSessionHandle> = Arc::new(AcpHarnessSessionHandle {
        conn,
        native_session_id: native_session_id.clone(),
        prompt_tx: Mutex::new(Some(prompt_tx)),
    });
    OpenedHarnessSession {
        native_session_id: Some(native_session_id),
        handle,
        events: events_rx,
    }
}

type PromptRequestTx = mpsc::Sender<(String, oneshot::Sender<()>)>;

struct AcpHarnessSessionHandle {
    conn: Arc<AcpConnection>,
    native_session_id: String,
    prompt_tx: Mutex<Option<PromptRequestTx>>,
}

impl HarnessSessionHandle for AcpHarnessSessionHandle {
    fn prompt(
        &self,
        text: &str,
        _attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let sender = self.prompt_tx.lock().ok().and_then(|g| g.clone());
        let text = text.to_owned();
        Box::pin(async move {
            let Some(tx) = sender else {
                return Err(ContractErrorCategory::InternalUnavailable);
            };
            let (ack_tx, ack_rx) = oneshot::channel();
            tx.send((text, ack_tx))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            ack_rx
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)
        })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let conn = Arc::clone(&self.conn);
        let session_id = self.native_session_id.clone();
        Box::pin(async move {
            conn.session_cancel(&SessionCancelParams {
                session_id,
                extra: BTreeMap::new(),
            })
            .map_err(|err| map_driver_error(&err))
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        if let Ok(mut guard) = self.prompt_tx.lock() {
            guard.take();
        }
        let conn = Arc::clone(&self.conn);
        Box::pin(async move {
            let _ = conn.shutdown().await;
            Ok(())
        })
    }
}

async fn run_session_pump(
    conn: Arc<AcpConnection>,
    native_session_id: String,
    root_native_id: Arc<OnceLock<String>>,
    mut update_rx: mpsc::Receiver<AcpUpdateEvent>,
    mut prompt_rx: mpsc::Receiver<(String, oneshot::Sender<()>)>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
) {
    let mut seq_counter: u64 = 0;

    loop {
        tokio::select! {
            maybe_prompt = prompt_rx.recv() => {
                let Some((text, ack)) = maybe_prompt else {
                    break;
                };
                let _ = ack.send(());
                let block_json = serde_json::json!({ "type": "text", "text": text }).to_string();
                let Ok(raw_block) = RawValue::from_string(block_json) else {
                    let _ = events_tx.send(HarnessStreamEvent::Failed {
                        category: ContractErrorCategory::InvalidRequest,
                        message: "提示词序列化失败".to_owned(),
                    }).await;
                    continue;
                };
                let params = SessionPromptParams {
                    session_id: native_session_id.clone(),
                    prompt: vec![raw_block],
                    extra: BTreeMap::new(),
                };
                let rpc_conn = Arc::clone(&conn);
                let (done_tx, mut done_rx) = oneshot::channel();
                tokio::spawn(async move {
                    let res = rpc_conn.session_prompt(&params).await;
                    let _ = done_tx.send(res);
                });

                // 串行消费本轮期间到达的全部更新；收到 RPC 完成信号后立即先非阻塞排空 update_rx，再发 TurnFinished。
                loop {
                    tokio::select! {
                        biased;
                        maybe_u = update_rx.recv() => {
                            if let Some(u) = maybe_u {
                                emit_update_event(&u, &root_native_id, &mut seq_counter, &events_tx).await;
                            } else {
                                break;
                            }
                        }
                        res = &mut done_rx => {
                            while let Ok(u) = update_rx.try_recv() {
                                emit_update_event(&u, &root_native_id, &mut seq_counter, &events_tx).await;
                            }
                            match res {
                                Ok(Ok(outcome)) => {
                                    let _ = events_tx.send(HarnessStreamEvent::TurnFinished {
                                        stop_reason: outcome.stop_reason,
                                    }).await;
                                }
                                Ok(Err(err)) => {
                                    let _ = events_tx.send(HarnessStreamEvent::Failed {
                                        category: map_driver_error(&err),
                                        message: redact_sensitive_text(&format!("{err}")),
                                    }).await;
                                }
                                Err(_) => {
                                    let _ = events_tx.send(HarnessStreamEvent::Failed {
                                        category: ContractErrorCategory::InternalUnavailable,
                                        message: "Harness 提示词任务异常中断".to_owned(),
                                    }).await;
                                }
                            }
                            break;
                        }
                    }
                }
            }
            maybe_u = update_rx.recv() => {
                if let Some(u) = maybe_u {
                    emit_update_event(&u, &root_native_id, &mut seq_counter, &events_tx).await;
                } else {
                    break;
                }
            }
        }
    }
}

async fn emit_update_event(
    event: &AcpUpdateEvent,
    root_native_id: &OnceLock<String>,
    seq_counter: &mut u64,
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
) {
    if let Some(mapped) =
        translate_acp_update(event, root_native_id.get().map(String::as_str), seq_counter)
    {
        let _ = events_tx.send(mapped).await;
    }
}

fn non_empty_trimmed(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn translate_subagent_delegated(
    event: &AcpUpdateEvent,
    val: &Value,
    scope_sub: Option<String>,
    seq_counter: &mut u64,
) -> HarnessStreamEvent {
    let title = non_empty_trimmed(
        val.get("title")
            .or_else(|| val.get("label"))
            .or_else(|| val.get("text")),
    )
    .map_or_else(|| "Subagent".to_owned(), |s| redact_sensitive_text(&s));

    // 安全不变量：缺失明确非空 subagentSessionId 时严禁伪造委派实体，强制降级为普通 ToolCall。
    let Some(sub_id) = non_empty_trimmed(
        val.get("subagentSessionId")
            .or_else(|| val.get("childSessionId")),
    ) else {
        *seq_counter = seq_counter.wrapping_add(1);
        let item_key = non_empty_trimmed(val.get("itemKey"))
            .unwrap_or_else(|| format!("malformed_delegation_{seq_counter}"));
        return HarnessStreamEvent::Delta {
            item_key,
            subagent_session_id: scope_sub,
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
        .unwrap_or_else(|| {
            *seq_counter = seq_counter.wrapping_add(1);
            format!("del_{seq_counter}")
        });
    let parent_session_id =
        non_empty_trimmed(val.get("parentSessionId")).unwrap_or_else(|| event.session_id.clone());
    let parent_tool_call_id =
        non_empty_trimmed(val.get("parentToolCallId")).map(|s| redact_sensitive_text(&s));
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
        subagent_session_id: sub_id,
        parent_session_id,
        parent_tool_call_id,
        title,
        status,
    }
}

fn translate_acp_update(
    event: &AcpUpdateEvent,
    root_native_id: Option<&str>,
    seq_counter: &mut u64,
) -> Option<HarnessStreamEvent> {
    let val: Value = serde_json::from_str(event.update.get()).ok()?;
    let update_kind = val.get("sessionUpdate").and_then(Value::as_str);
    let is_root =
        event.session_id.trim().is_empty() || root_native_id == Some(event.session_id.as_str());
    let scope_sub = if is_root {
        None
    } else {
        Some(event.session_id.clone())
    };

    if matches!(update_kind, Some("subagent_delegated")) {
        return Some(translate_subagent_delegated(
            event,
            &val,
            scope_sub,
            seq_counter,
        ));
    }
    if matches!(update_kind, Some("subagent_turn_finished")) {
        let sub_id = non_empty_trimmed(
            val.get("subagentSessionId")
                .or_else(|| val.get("childSessionId")),
        )
        .or(scope_sub)?;
        let stop_reason =
            non_empty_trimmed(val.get("stopReason")).unwrap_or_else(|| "end_turn".to_owned());
        return Some(HarnessStreamEvent::SubagentTurnFinished {
            subagent_session_id: sub_id,
            stop_reason,
        });
    }

    let kind = match update_kind {
        Some("agent_thought_chunk" | "plan") => TimelineItemKind::ReasoningBlock,
        Some("tool_call" | "tool_call_update") => TimelineItemKind::ToolCall,
        Some("user_message_chunk") => TimelineItemKind::UserPrompt,
        _ => TimelineItemKind::AssistantMessage,
    };

    let text = val
        .get("content")
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
        .or_else(|| val.get("text").and_then(Value::as_str))
        .map(str::to_owned);

    let is_complete = val
        .get("isComplete")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let item_key = val.get("itemKey").and_then(Value::as_str).map_or_else(
        || {
            if matches!(kind, TimelineItemKind::AssistantMessage) {
                "assistant_stream".to_owned()
            } else {
                *seq_counter = seq_counter.wrapping_add(1);
                format!("item_{seq_counter}")
            }
        },
        str::to_owned,
    );

    let merge_mode = if matches!(
        val.get("mergeMode").and_then(Value::as_str),
        Some("replace")
    ) {
        DeltaMergeMode::Replace
    } else {
        DeltaMergeMode::Append
    };

    if text.is_none() && !is_complete {
        return None;
    }

    Some(HarnessStreamEvent::Delta {
        item_key,
        subagent_session_id: scope_sub,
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
    match translate_acp_update(event, Some(root_native_id), seq_counter)? {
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
    root_native_id: &OnceLock<String>,
) -> AcpPermissionDecision {
    let seq = NEXT_APPROVAL_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let approval_id = format!("appr_{seq}");
    let root_id = root_native_id.get().map(String::as_str);
    let subagent_session_id = if req.params.session_id.trim().is_empty()
        || root_id == Some(req.params.session_id.as_str())
    {
        None
    } else {
        Some(req.params.session_id.clone())
    };
    let (tool_call_id, tool_name) = extract_redacted_tool_meta(&req.params.tool_call, seq);
    let Some(options) = parse_permission_options(&req.params.options) else {
        return AcpPermissionDecision {
            outcome: PermissionDecisionOutcome::Cancelled,
            extra: BTreeMap::new(),
        };
    };

    let (responder, resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
    let event = HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
        approval_id,
        subagent_session_id,
        tool_call_id,
        tool_name,
        options,
        responder,
    });
    if events_tx.send(event).await.is_err() {
        return AcpPermissionDecision {
            outcome: PermissionDecisionOutcome::Cancelled,
            extra: BTreeMap::new(),
        };
    }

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
