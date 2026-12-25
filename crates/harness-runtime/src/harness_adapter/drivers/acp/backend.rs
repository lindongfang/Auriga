//! 标准 ACP 下行驱动后端入口、`Singleflight` 能力前置探测与会话生命周期装配。

use super::approvals::{
    attach_acp_diagnostic_observers, build_acp_elicitation_router, build_acp_permission_router,
    map_driver_error,
};
use super::preview::{PreviewScopeTracker, drain_update_rx_nonblocking, run_preview_load_loop};
use super::session::{NativeSessionRoute, wrap_opened_session};
use crate::harness_adapter::HarnessRegistryConfig;
use crate::harness_adapter::kernel::probe_cache::{CapabilityProbeCache, ProbeOutcome};
use crate::harness_adapter::spi::{DriverRuntimeConfig, DriverTrack, HarnessDriverBackend};
use crate::harness_adapter::topology::session_process::{
    open_session_or_close, resolve_session_launch, run_ephemeral_session_op,
};
use crate::logging::redact_sensitive_text;
use crate::model::{
    BoxFuture, ExternalPreviewBudget, ExternalPreviewResult, ExternalSessionEntry,
    ExternalSessionPage, HarnessLaunchSpec, HarnessStreamEvent, OpenedHarnessSession,
    PermissionModeSource, RecoveryError, SessionCapabilities,
};
use crate::model::{DriverError, HarnessCapabilities, HarnessPermissionMode};
use auriga_harness_protocol::engines::acp::update::Update;
use auriga_harness_protocol::protocol::session_modes::SessionModes;
use auriga_harness_protocol::{
    AcpConnection, AcpDiscoveredSessionConfig, AcpDriverError, AcpLaunchConfig, AcpNegotiatedInfo,
    AcpPermissionDecision, AcpPermissionRequest, AcpPromptCapabilities, AcpProtocolGeneration,
    AcpUpdateEvent, PermissionDecisionOutcome, SessionDeleteParams, SessionListParams,
    SessionLoadParams, SessionNewParams, SessionResumeParams, connect_acp,
};
use auriga_platform::fs::controlled::{Directory, Exclusive};
#[cfg(test)]
use auriga_platform::paths::canonicalize_workspace_path;
use auriga_platform::process::ManagedProcessSpec;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;
use tokio::sync::mpsc;

/// 标准 ACP 单次前置能力探测握手超时上限（5 秒）。
const CAPABILITY_PROBE_TIMEOUT_CAP: Duration = Duration::from_secs(5);

/// 共享目录仅供展示。权限确认只取同世代、同规范工作区最近一次成功的新建协商。
#[derive(Clone)]
struct AcpDiscovery {
    catalog: HarnessCapabilities,
    permissions: Arc<BTreeMap<String, WorkspacePermissions>>,
}

#[derive(Clone)]
struct WorkspacePermissions {
    modes: Vec<HarnessPermissionMode>,
    default: Option<String>,
}

impl AcpDiscovery {
    fn new(catalog: HarnessCapabilities, created_in: Option<&str>) -> Self {
        let mut permissions = BTreeMap::new();
        if let Some(workspace) = created_in {
            permissions.insert(
                workspace.to_owned(),
                WorkspacePermissions {
                    modes: catalog.permission_modes.clone(),
                    default: catalog.default_permission_mode.clone(),
                },
            );
        }
        Self {
            catalog,
            permissions: Arc::new(permissions),
        }
    }

    fn merge(previous: Option<Self>, mut incoming: Self) -> Self {
        if let Some(prev) = previous {
            incoming.catalog = merge_catalog_candidates(&prev.catalog, incoming.catalog);
            let mut permissions = prev.permissions;
            if !incoming.permissions.is_empty() {
                Arc::make_mut(&mut permissions).extend(Arc::unwrap_or_clone(incoming.permissions));
            }
            incoming.permissions = permissions;
        }
        incoming
    }
}

/// 标准 ACP（v1/v2）协议下行后端实现。
pub struct AcpBackend {
    #[cfg(any(test, feature = "test-support"))]
    pub start_calls: AtomicU64,
    commands: Arc<RwLock<HarnessRegistryConfig>>,
    probe_cache: CapabilityProbeCache<String, AcpDiscovery>,
    fallback_probe_cwd: OnceLock<Exclusive>,
}

impl Drop for AcpBackend {
    fn drop(&mut self) {
        if let Some(dir) = self.fallback_probe_cwd.get() {
            let _ = dir.remove_empty();
        }
    }
}

impl AcpBackend {
    /// 创建共享命令注册表的标准 ACP 后端。
    #[must_use]
    pub fn new(commands: Arc<RwLock<HarnessRegistryConfig>>) -> Self {
        Self {
            #[cfg(any(test, feature = "test-support"))]
            start_calls: AtomicU64::new(0),
            commands,
            probe_cache: CapabilityProbeCache::with_default_cooldown(AcpDiscovery::merge),
            fallback_probe_cwd: OnceLock::new(),
        }
    }

    /// 配置标准 ACP 前置能力探测失败后的世代冷却窗口时长（仅测试缩时使用）。
    pub fn set_capability_probe_failure_cooldown(&self, cooldown: Duration) {
        self.probe_cache.set_failure_cooldown(cooldown);
    }

    #[cfg(test)]
    fn probe_cooldown_duration(&self) -> Duration {
        self.probe_cache.failure_cooldown()
    }

    fn current_generation(&self, harness_id: &str) -> u64 {
        self.probe_cache
            .current_generation(&harness_id.trim().to_owned())
    }

    /// 仅将发现值的副本交给共享目录，当前会话始终使用本次协商结果。
    fn session_capabilities(
        &self,
        harness_id: &str,
        expected_gen: u64,
        created_in: Option<&str>,
        conn: &AcpConnection,
        session_config: &AcpDiscoveredSessionConfig,
    ) -> HarnessCapabilities {
        let discovered = AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result())
            .merge_with(session_config);
        let caps = build_acp_capabilities(
            &discovered,
            Some((conn.negotiated_info(), conn.prompt_capabilities())),
        );
        self.probe_cache.record_value_for_generation(
            harness_id.trim().to_owned(),
            expected_gen,
            AcpDiscovery::new(caps.clone(), created_in),
            true,
        );
        caps
    }

    #[cfg(test)]
    fn record_probe_failure_for_gen(&self, harness_id: &str, expected_gen: u64) {
        self.probe_cache
            .record_failure_for_generation(harness_id.trim().to_owned(), expected_gen);
    }

    /// 解析或创建受控中立空目录（`<data_dir>/runtime/acp-probe-cwd`，纯内存模式回退隔离临时目录）。
    async fn resolve_or_create_probe_cwd(
        &self,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Arc<Directory>, DriverError> {
        let base = runtime
            .staging_base
            .as_deref()
            .or_else(|| runtime.runtime_store.data_dir())
            .map(absolutize_with_current_dir);
        tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => Err(DriverError::InternalUnavailable),
            result = super::super::prepare_neutral_cwd(
                base.as_deref(), "acp-probe-cwd", &self.fallback_probe_cwd,
            ) => result,
        }
    }

    async fn execute_singleflight_capability_probe(
        &self,
        harness_id: &str,
        expected_gen: u64,
        runtime: &DriverRuntimeConfig,
    ) -> ProbeOutcome<AcpDiscovery> {
        // 只在单飞实际执行处报告，跟随者和冷却期读取不重复记录。
        let failed = |error| {
            use crate::model::LaunchFault;
            match error {
                DriverError::Launch(LaunchFault::Directory(fault)) if cfg!(windows) => {
                    tracing::warn!(stage = ?fault.stage, os_error = fault.code, "acp_capability_probe_failed");
                }
                DriverError::Launch(LaunchFault::SpawnFailed { code }) if cfg!(windows) => {
                    tracing::warn!(
                        stage = "SpawnFailed",
                        os_error = code,
                        "acp_capability_probe_failed"
                    );
                }
                _ => {
                    tracing::debug!(harness_id, generation = expected_gen, error_category = ?error, "acp_capability_probe_failed");
                }
            }
            ProbeOutcome::Failed(error)
        };
        let probe_cwd = match self.resolve_or_create_probe_cwd(runtime).await {
            Ok(dir) => dir,
            Err(_) if runtime.shutdown_token.is_cancelled() => return ProbeOutcome::Cancelled,
            Err(e) => return failed(e),
        };
        let spec = HarnessLaunchSpec {
            harness_id: harness_id.to_owned(),
            workspace_path: probe_cwd.path().to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let mut cfg = match tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => return ProbeOutcome::Cancelled,
            res = self.build_short_lived_launch_config(&spec, runtime) => res,
        } {
            Ok(cfg) => cfg,
            Err(err) => {
                tracing::debug!(harness_id, generation = expected_gen, error_category = ?err, "acp_capability_probe_config_failed");
                return ProbeOutcome::Failed(err);
            }
        };
        cfg.spec.bind_neutral(probe_cwd);
        cfg.request_timeout = runtime.request_timeout.min(CAPABILITY_PROBE_TIMEOUT_CAP);
        let registry = Arc::clone(&runtime.registry);
        let res = run_ephemeral_session_op(
            &runtime.shutdown_token,
            || async move {
                connect_acp(registry, cfg)
                    .await
                    .map(|(conn, _)| Arc::new(conn))
                    .map_err(|err| map_driver_error(&err))
            },
            |conn| {
                Box::pin(async move {
                    let discovered =
                        AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
                    Ok(build_acp_capabilities(
                        &discovered,
                        Some((conn.negotiated_info(), conn.prompt_capabilities())),
                    ))
                })
            },
            |conn| async move {
                let _ = close_connection(&conn).await;
            },
        )
        .await;
        match res {
            Ok(caps) => ProbeOutcome::Ready(AcpDiscovery::new(caps, None)),
            Err(_) if runtime.shutdown_token.is_cancelled() => ProbeOutcome::Cancelled,
            Err(category) => failed(category),
        }
    }

    async fn probe_single_acp_handshake(
        &self,
        harness_id: &str,
        runtime: &DriverRuntimeConfig,
    ) -> Result<Option<String>, DriverError> {
        if runtime.shutdown_token.is_cancelled() {
            return Err(DriverError::InternalUnavailable);
        }
        let expected_gen = self.current_generation(harness_id);
        let probe_cwd = self.resolve_or_create_probe_cwd(runtime).await?;
        let spec = HarnessLaunchSpec {
            harness_id: harness_id.to_owned(),
            workspace_path: probe_cwd.path().to_string_lossy().into_owned(),
            root_session_id: None,
        };
        let mut cfg = tokio::select! {
            biased;
            () = runtime.shutdown_token.cancelled() => return Err(DriverError::InternalUnavailable),
            res = self.build_short_lived_launch_config(&spec, runtime) => res?,
        };
        cfg.spec.bind_neutral(probe_cwd);
        cfg.request_timeout = runtime.request_timeout.min(CAPABILITY_PROBE_TIMEOUT_CAP);
        let registry = Arc::clone(&runtime.registry);
        let (caps, version_summary) = run_ephemeral_session_op(
            &runtime.shutdown_token,
            || async move {
                connect_acp(registry, cfg)
                    .await
                    .map(|(conn, _)| Arc::new(conn))
                    .map_err(|err| map_driver_error(&err))
            },
            |conn| {
                Box::pin(async move {
                    let discovered =
                        AcpDiscoveredSessionConfig::from_initialize(conn.initialize_result());
                    Ok((
                        build_acp_capabilities(
                            &discovered,
                            Some((conn.negotiated_info(), conn.prompt_capabilities())),
                        ),
                        extract_agent_version_summary(conn),
                    ))
                })
            },
            |conn| async move {
                let _ = close_connection(&conn).await;
            },
        )
        .await?;
        let _ = self.probe_cache.record_value_for_generation(
            harness_id.trim().to_owned(),
            expected_gen,
            AcpDiscovery::new(caps, None),
            true,
        );
        Ok(version_summary)
    }

    async fn build_base_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
    ) -> Result<AcpLaunchConfig, DriverError> {
        let launch =
            resolve_session_launch(runtime.descriptor.as_ref(), &self.commands, runtime).await?;
        let mut proc_spec = ManagedProcessSpec::new(&launch.command.program);
        proc_spec.args = launch.command.effective_args();
        proc_spec.cwd = Some(PathBuf::from(&spec.workspace_path));
        proc_spec.base_env = launch.login_env.as_env_map().clone();
        proc_spec
            .env_overrides
            .clone_from(&launch.command.env_overrides);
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
    ) -> Result<AcpLaunchConfig, DriverError> {
        let mut cfg = self.build_base_launch_config(spec, runtime).await?;
        let allow_legacy_subagents = runtime.descriptor.allows_legacy_acp_subagents();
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
        let publication_timeout = runtime.request_timeout.max(Duration::from_secs(2));
        cfg.permission_router = Some(build_acp_permission_router(
            Arc::clone(&native_root),
            &events_tx,
            publication_timeout,
        ));
        cfg.elicitation_router = Some(build_acp_elicitation_router(
            Arc::clone(&native_root),
            &events_tx,
            publication_timeout,
        ));
        cfg.announce_elicitation_url = true;
        attach_acp_diagnostic_observers(&mut cfg, &native_root, &events_tx);
        Ok(cfg)
    }

    async fn build_short_lived_launch_config(
        &self,
        spec: &HarnessLaunchSpec,
        runtime: &DriverRuntimeConfig,
    ) -> Result<AcpLaunchConfig, DriverError> {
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

impl HarnessDriverBackend for AcpBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::StandardAcp
    }

    fn capabilities(&self) -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrack::StandardAcp,
            ..HarnessCapabilities::default()
        }
    }

    fn capabilities_for(&self, harness_id: &str) -> HarnessCapabilities {
        self.probe_cache
            .get(&harness_id.trim().to_owned())
            .map_or_else(|| self.capabilities(), |entry| entry.catalog)
    }

    fn session_capabilities_for(
        &self,
        harness_id: &str,
        workspace: Option<&str>,
    ) -> Option<SessionCapabilities> {
        let entry = self.probe_cache.get(&harness_id.trim().to_owned());
        let mut capabilities = self.capabilities();
        let mut permission_source = PermissionModeSource::Pending;
        if let Some(entry) = entry {
            capabilities = entry.catalog;
            if let Some(known) = workspace.and_then(|ws| entry.permissions.get(ws)) {
                capabilities.permission_modes.clone_from(&known.modes);
                capabilities
                    .default_permission_mode
                    .clone_from(&known.default);
                permission_source = PermissionModeSource::Confirmed;
            } else {
                capabilities.permission_modes.clear();
                capabilities.default_permission_mode = None;
            }
        }
        Some(SessionCapabilities {
            capabilities,
            permission_source,
        })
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
            self.probe_cache
                .refresh(
                    harness_id.to_owned(),
                    &runtime.shutdown_token,
                    |expected_gen| {
                        self.execute_singleflight_capability_probe(
                            harness_id,
                            expected_gen,
                            runtime,
                        )
                    },
                )
                .await;
        })
    }

    fn bump_harness_generation(&self, harness_id: &str) {
        let trimmed = harness_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let _ = self.probe_cache.bump_generation(trimmed.to_owned());
    }

    fn probe_handshake<'a>(
        &'a self,
        harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, DriverError>> {
        Box::pin(async move { self.probe_single_acp_handshake(harness_id, runtime).await })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        #[cfg(any(test, feature = "test-support"))]
        self.start_calls.fetch_add(1, Ordering::Relaxed);
        let registry = Arc::clone(&runtime.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        let expected_gen = self.current_generation(&spec.harness_id);
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, &runtime, events_tx.clone(), Arc::clone(&native_root))
                .await?;
            let workspace_path = spec.workspace_path.clone();
            let init_native_root = Arc::clone(&native_root);
            let ((conn, update_rx), (created, route)) = open_session_or_close(
                &runtime.shutdown_token,
                || async move {
                    connect_acp(registry, cfg)
                        .await
                        .map(|(conn, update_rx)| (Arc::new(conn), update_rx))
                        .map_err(|err| map_driver_error(&err))
                },
                |(conn, _)| {
                    Box::pin(async move {
                        let created = conn
                            .session_new(&SessionNewParams {
                                cwd: workspace_path,
                                mcp_servers: None,
                                extra: BTreeMap::new(),
                            })
                            .await
                            .map_err(|err| map_driver_error(&err))?;
                        let route = established_route(conn, &init_native_root).await?;
                        Ok::<_, DriverError>((created, route))
                    })
                },
                |(conn, _)| async move {
                    let _ = close_connection(&conn).await;
                },
            )
            .await?;
            let caps = self.session_capabilities(
                &spec.harness_id,
                expected_gen,
                Some(&spec.workspace_path),
                &conn,
                &AcpDiscoveredSessionConfig::from_session_extra(&created.extra),
            );
            let session_modes = SessionModes::observe(conn.protocol_generation(), &created.extra);
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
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
                runtime.attachment_guard,
                runtime.attachment_budget,
                InitialActivity::default(),
                session_modes,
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
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, DriverError>> {
        Box::pin(async move {
            self.resume_session_detailed(spec, native_session_id, runtime)
                .await
                .map_err(RecoveryError::category)
        })
    }

    fn resume_session_detailed(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, RecoveryError>> {
        let registry = Arc::clone(&runtime.registry);
        let (events_tx, events_rx) = mpsc::channel::<HarnessStreamEvent>(256);
        let native_root = Arc::new(OnceLock::new());
        let expected_gen = self.current_generation(&spec.harness_id);
        Box::pin(async move {
            let cfg = self
                .build_launch_config(&spec, &runtime, events_tx.clone(), Arc::clone(&native_root))
                .await?;
            let workspace_path = spec.workspace_path.clone();
            let restore_session_id = native_session_id.clone();
            let init_native_root = Arc::clone(&native_root);
            let ((conn, update_rx), (mut activity, resumed_payload, route)) =
                open_session_or_close(
                    &runtime.shutdown_token,
                    || async move {
                        connect_acp(registry, cfg)
                            .await
                            .map(|(conn, update_rx)| (Arc::new(conn), update_rx))
                            .map_err(|err| map_driver_error(&err))
                    },
                    |(conn, update_rx)| {
                        Box::pin(async move {
                            let restore = async {
                                match conn
                                    .session_resume(&SessionResumeParams {
                                        session_id: restore_session_id.clone(),
                                        cwd: workspace_path.clone(),
                                        extra: BTreeMap::new(),
                                    })
                                    .await
                                {
                                    Err(AcpDriverError::CapabilityUnsupported { capability })
                                        if capability == "session/resume" =>
                                    {
                                        conn.session_load(&SessionLoadParams {
                                            session_id: restore_session_id.clone(),
                                            cwd: workspace_path,
                                            extra: BTreeMap::new(),
                                        })
                                        .await
                                    }
                                    result => result,
                                }
                                .map_err(|err| classify_restore_error(&err))
                            };
                            let (activity, resumed_payload) = drain_restore_updates(
                                conn,
                                &restore_session_id,
                                update_rx,
                                restore,
                            )
                            .await?;
                            let route = established_route(conn, &init_native_root).await?;
                            Ok::<_, RecoveryError>((activity, resumed_payload, route))
                        })
                    },
                    |(conn, _)| async move {
                        let _ = close_connection(&conn).await;
                    },
                )
                .await?;
            let caps = self.session_capabilities(
                &spec.harness_id,
                expected_gen,
                None,
                &conn,
                &AcpDiscoveredSessionConfig::from_session_extra(&resumed_payload.extra),
            );
            let session_modes =
                SessionModes::observe(conn.protocol_generation(), &resumed_payload.extra);
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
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
                runtime.attachment_guard,
                runtime.attachment_budget,
                activity,
                session_modes,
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
    ) -> BoxFuture<'_, Result<ExternalSessionPage, DriverError>> {
        Box::pin(async move {
            let list_params = SessionListParams {
                cwd: spec.workspace_path.clone(),
                cursor,
                extra: BTreeMap::new(),
            };
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let registry = Arc::clone(&runtime.registry);
            let listed = run_ephemeral_session_op(
                &runtime.shutdown_token,
                || async move {
                    connect_acp(registry, cfg)
                        .await
                        .map_err(|err| map_driver_error(&err))
                },
                |(conn, update_rx)| {
                    Box::pin(async move {
                        let rpc_res = conn.session_list(&list_params).await;
                        let _ = drain_update_rx_nonblocking(update_rx, |_| {});
                        rpc_res.map_err(|err| map_driver_error(&err))
                    })
                },
                |(conn, _)| async move {
                    let _ = close_connection(&conn).await;
                },
            )
            .await?;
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
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, DriverError>> {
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
            let registry = Arc::clone(&runtime.registry);
            let op_shutdown = runtime.shutdown_token.clone();
            run_ephemeral_session_op(
                &runtime.shutdown_token,
                || async move {
                    connect_acp(registry, cfg)
                        .await
                        .map_err(|err| map_driver_error(&err))
                },
                |(conn, update_rx)| {
                    Box::pin(async move {
                        let (load_res, _) = run_preview_load_loop(
                            conn,
                            update_rx,
                            &load_params,
                            &op_shutdown,
                            &mut tracker,
                            &mut seq_counter,
                            &mut collector,
                        )
                        .await;
                        load_res.map_err(|err| map_driver_error(&err))?;
                        Ok(collector.finish())
                    })
                },
                |(conn, _)| async move {
                    let _ = close_connection(&conn).await;
                },
            )
            .await
        })
    }

    fn delete_native_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
        runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, DriverError>> {
        let registry = Arc::clone(&runtime.registry);
        Box::pin(async move {
            let cfg = self
                .build_short_lived_launch_config(&spec, &runtime)
                .await?;
            let deleted = run_ephemeral_session_op(
                &runtime.shutdown_token,
                || async move {
                    connect_acp(registry, cfg)
                        .await
                        .map(|(conn, _)| conn)
                        .map_err(|err| map_driver_error(&err))
                },
                |conn| {
                    Box::pin(async move {
                        conn.session_delete(&SessionDeleteParams {
                            session_id: native_session_id,
                            extra: BTreeMap::new(),
                        })
                        .await
                        .map_err(|err| map_driver_error(&err))
                    })
                },
                |conn| async move {
                    let _ = close_connection(&conn).await;
                },
            )
            .await?;
            Ok(deleted.deleted.unwrap_or(true))
        })
    }
}

pub(crate) async fn established_route(
    conn: &AcpConnection,
    native_root: &OnceLock<NativeSessionRoute>,
) -> Result<NativeSessionRoute, DriverError> {
    if let Some(route) = native_root.get() {
        return Ok(route.clone());
    }
    close_connection(conn).await;
    Err(DriverError::InternalUnavailable)
}

#[derive(Default)]
pub(crate) struct InitialActivity {
    pub(crate) foreground_active: bool,
    pub(crate) first_live_update: Option<AcpUpdateEvent>,
}

// 只消费方法调用本身的错误。握手、排空及路由失败没有方法耗尽证据。
fn classify_restore_error(err: &AcpDriverError) -> RecoveryError {
    match err {
        AcpDriverError::CapabilityUnsupported { capability } if capability == "session/load" => {
            RecoveryError::MethodsUnavailable
        }
        _ => RecoveryError::Failed(map_driver_error(err)),
    }
}

// 原生重放用于恢复 Harness 上下文，界面历史已由 Auriga 展示快照承接。
pub(crate) async fn drain_restore_updates<T>(
    conn: &AcpConnection,
    native_session_id: &str,
    updates: &mut mpsc::Receiver<AcpUpdateEvent>,
    restore: impl Future<Output = Result<T, RecoveryError>>,
) -> Result<(InitialActivity, T), RecoveryError> {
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
            && let Ok(update) = Update::parse(&event.update)
            && let Some(active) = update.replay_active()
        {
            activity.foreground_active = active;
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
                let event = event.ok_or_else(|| map_driver_error(&conn.transport_error()))?;
                if !drain_replay(event) {
                    break (&mut restore).await?;
                }
            }
        }
    };
    Ok((activity, restored_value))
}

pub(crate) fn is_dangerous_acp_mode(mode_id: &str) -> bool {
    let lower = mode_id.to_ascii_lowercase();
    lower.contains("bypass")
        || lower.contains("yolo")
        || lower.contains("danger")
        || lower.contains("full-access")
        || lower.contains("full_access")
}

pub(crate) fn absolutize_with_current_dir(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    }
}

pub(crate) fn extract_agent_version_summary(conn: &AcpConnection) -> Option<String> {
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

/// 仅目录可沿用未重新声明的候选组。能力位及新候选组的默认值跟随本次声明。
fn merge_catalog_candidates(
    prev: &HarnessCapabilities,
    mut incoming: HarnessCapabilities,
) -> HarnessCapabilities {
    if incoming.models.is_empty() {
        incoming.models.clone_from(&prev.models);
        incoming.default_model.clone_from(&prev.default_model);
    }
    if incoming.permission_modes.is_empty() {
        incoming.permission_modes.clone_from(&prev.permission_modes);
        incoming
            .default_permission_mode
            .clone_from(&prev.default_permission_mode);
    }
    incoming
}

pub(crate) fn build_acp_capabilities(
    discovered: &AcpDiscoveredSessionConfig,
    negotiated: Option<(AcpNegotiatedInfo, AcpPromptCapabilities)>,
) -> HarnessCapabilities {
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

    let permission_modes: Vec<HarnessPermissionMode> = discovered
        .modes
        .iter()
        .map(|mode| HarnessPermissionMode {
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

    let (
        supports_interactive_approval,
        supports_elicitation,
        supports_native_resume,
        supports_external_sessions,
        supports_external_preview,
        supports_image_attachments,
    ) = match negotiated {
        Some((info, prompt_caps)) => (
            true,
            true,
            info.supports_resume_session || info.supports_load_session,
            info.supports_list_sessions,
            info.supports_load_session,
            prompt_caps.image,
        ),
        None => (false, false, false, false, false, false),
    };

    HarnessCapabilities {
        driver_track: DriverTrack::StandardAcp,
        supports_effort: false,
        supported_efforts: Vec::new(),
        supports_interactive_approval,
        supports_elicitation,
        supports_native_resume,
        supports_external_sessions,
        supports_external_preview,
        supports_image_attachments,
        models,
        default_model,
        permission_modes,
        default_permission_mode,
        option_descriptors: Vec::new(),
        ..HarnessCapabilities::default()
    }
}

pub(crate) async fn close_connection(conn: &AcpConnection) -> bool {
    if conn.shutdown().await.is_err() {
        tracing::warn!("acp_shutdown_failed");
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_last_unavailable_method_confirms_exhaustion() {
        let unsupported = |name: &str| {
            classify_restore_error(&AcpDriverError::CapabilityUnsupported {
                capability: name.to_owned(),
            })
        };
        assert_eq!(
            unsupported("session/load"),
            RecoveryError::MethodsUnavailable
        );
        for method in ["session/resume", "session/set_mode", "initialize"] {
            assert_eq!(
                unsupported(method),
                RecoveryError::Failed(DriverError::CapabilityUnsupported)
            );
        }
    }
    use crate::harness_guardrails::HarnessRuntimeStore;
    use tokio_util::sync::CancellationToken;
    #[test]
    fn d2_d3_build_acp_capabilities_honest_defaults_and_custom_default_model() {
        use auriga_harness_protocol::AcpSessionModeOption;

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
        let caps_undeclared = build_acp_capabilities(&undeclared, None);
        assert_eq!(caps_undeclared.models, vec!["model-a", "model-b"]);
        assert_eq!(caps_undeclared.default_model, None);
        assert_eq!(caps_undeclared.default_permission_mode, None);
        assert!(!caps_undeclared.supports_interactive_approval);
        assert!(!caps_undeclared.supports_image_attachments);

        let full_negotiated = AcpNegotiatedInfo {
            protocol_generation: AcpProtocolGeneration::V2,
            agent_info: None,
            supports_load_session: true,
            supports_resume_session: false,
            supports_list_sessions: true,
        };
        let img_prompt = AcpPromptCapabilities {
            image: true,
            ..AcpPromptCapabilities::default()
        };
        let caps_negotiated =
            build_acp_capabilities(&undeclared, Some((full_negotiated, img_prompt)));
        assert!(caps_negotiated.supports_interactive_approval);
        assert!(caps_negotiated.supports_elicitation);
        assert!(caps_negotiated.supports_native_resume);
        assert!(caps_negotiated.supports_external_sessions);
        assert!(caps_negotiated.supports_external_preview);
        assert!(caps_negotiated.supports_image_attachments);
    }

    #[test]
    fn acp_061_build_acp_capabilities_disables_absent_features() {
        let minimal = AcpDiscoveredSessionConfig {
            models: vec!["model-a".to_owned()],
            default_model: None,
            modes: Vec::new(),
            default_mode: None,
        };
        let restricted_negotiated = AcpNegotiatedInfo {
            protocol_generation: AcpProtocolGeneration::V1,
            agent_info: None,
            supports_load_session: false,
            supports_resume_session: false,
            supports_list_sessions: false,
        };
        let no_img_prompt = AcpPromptCapabilities {
            image: false,
            ..AcpPromptCapabilities::default()
        };
        let caps_restricted =
            build_acp_capabilities(&minimal, Some((restricted_negotiated, no_img_prompt)));
        assert!(caps_restricted.supports_interactive_approval);
        assert!(caps_restricted.supports_elicitation);
        assert!(!caps_restricted.supports_native_resume);
        assert!(!caps_restricted.supports_external_sessions);
        assert!(!caps_restricted.supports_external_preview);
        assert!(!caps_restricted.supports_image_attachments);
        assert!(caps_restricted.option_descriptors.is_empty());
    }

    #[test]
    fn d2_d3_build_acp_capabilities_preserves_custom_default_model() {
        use auriga_harness_protocol::AcpSessionModeOption;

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
        let caps_custom = build_acp_capabilities(&custom_default, None);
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
        let caps_solo = build_acp_capabilities(&only_default, None);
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
        let caps_existing = build_acp_capabilities(&existing_default, None);
        assert_eq!(caps_existing.models, vec!["model-a", "model-b"]);
        assert_eq!(caps_existing.default_model.as_deref(), Some("model-b"));
        assert_eq!(caps_existing.default_permission_mode, None);
    }

    fn test_runtime_config(
        staging_base: Option<PathBuf>,
        data_dir: Option<&Path>,
    ) -> DriverRuntimeConfig {
        use crate::harness_adapter::descriptor::GenericAcpDescriptor;
        use crate::harness_adapter::kernel::attachments::BlobPromptBudget;
        use crate::login_env::LoginEnvProvider;
        use auriga_platform::env::LoginEnvSnapshot;
        use auriga_platform::process::ManagedProcessRegistry;

        let store = match data_dir {
            Some(dir) => Arc::new(HarnessRuntimeStore {
                data_dir: Some(dir.to_owned()),
                ..Default::default()
            }),
            None => Arc::new(HarnessRuntimeStore::in_memory()),
        };
        DriverRuntimeConfig {
            descriptor: Arc::new(GenericAcpDescriptor::new("probe")),
            registry: ManagedProcessRegistry::new(),
            login_env: Arc::new(LoginEnvProvider::ready(
                LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
            )),
            request_timeout: Duration::from_secs(10),
            turn_idle_timeout: Duration::from_secs(600),
            approval_timeout: None,
            soft_cancel_grace_timeout: Duration::from_secs(5),
            staging_base,
            attachment_guard: None,
            attachment_budget: BlobPromptBudget::ACP_DEFAULT,
            runtime_store: store,
            shutdown_token: CancellationToken::new(),
            staged_attachment_cleanup_delay:
                crate::harness_adapter::kernel::attachments::DEFAULT_STAGED_ATTACHMENT_CLEANUP_DELAY,
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn vpd_006_acp_cancel_during_preparation_skips_cooldown() {
        let root = std::env::temp_dir().join(format!("vpd-acp-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let backend = AcpBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let mut runtime = test_runtime_config(Some(root.clone()), None);
        crate::harness_adapter::drivers::tests::cancel_during_preparation(
            backend.refresh_capabilities("probe", &runtime),
            &runtime.shutdown_token,
        )
        .await;
        let key = "probe".to_owned();
        assert!(!backend.probe_cache.is_probed(&key));
        assert!(!backend.probe_cache.has_failure_recorded(&key));
        runtime.shutdown_token = CancellationToken::new();
        let dir = tokio::time::timeout(
            Duration::from_secs(10),
            backend.resolve_or_create_probe_cwd(&runtime),
        )
        .await
        .unwrap()
        .unwrap();
        dir.check_empty().unwrap();
        drop(dir);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn acp_057_probe_cwd_resolution_and_in_memory_drop_cleanup() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "auriga-acp-probe-unit-{}-{nanos}",
            std::process::id()
        ));
        let data_a = root.join("data-a");
        let data_b = root.join("data-b");

        let backend = AcpBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        assert_eq!(
            backend.probe_cooldown_duration(),
            Duration::from_secs(30),
            "默认失败冷却窗口必须为 30 秒"
        );
        assert_eq!(CAPABILITY_PROBE_TIMEOUT_CAP, Duration::from_secs(5));

        // 1. 优先 使用显式暂存基目录 <data_dir>/runtime/acp-probe-cwd。
        let rt_blobs = test_runtime_config(Some(data_a.clone()), Some(&data_b));
        let cwd_from_blobs = backend
            .resolve_or_create_probe_cwd(&rt_blobs)
            .await
            .expect("controlled cwd")
            .path()
            .to_owned();
        assert!(cwd_from_blobs.exists());
        assert_eq!(
            cwd_from_blobs,
            canonicalize_workspace_path(&data_a.join("runtime").join("acp-probe-cwd"))
                .expect("canonical probe cwd from blobs")
        );

        // 2. staging_base 为空时，退回 runtime_store.data_dir() 推导 <data_dir>/runtime/acp-probe-cwd。
        let rt_data_only = test_runtime_config(None, Some(&data_b));
        let cwd_from_store = backend
            .resolve_or_create_probe_cwd(&rt_data_only)
            .await
            .expect("controlled cwd")
            .path()
            .to_owned();
        assert!(cwd_from_store.exists());
        assert_eq!(
            cwd_from_store,
            canonicalize_workspace_path(&data_b.join("runtime").join("acp-probe-cwd"))
                .expect("canonical probe cwd from store")
        );

        // 3. 均空时使用纯内存隔离临时目录，并在 AcpBackend::drop 时自动清理。
        let rt_in_memory = test_runtime_config(None, None);
        let fallback_cwd = backend
            .resolve_or_create_probe_cwd(&rt_in_memory)
            .await
            .expect("controlled cwd")
            .path()
            .to_owned();
        let raw_fallback = backend
            .fallback_probe_cwd
            .get()
            .expect("fallback dir initialized")
            .directory()
            .path()
            .to_owned();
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
    fn sess_061_new_permissions_follow_workspace_and_reject_late_generation() {
        let backend = AcpBackend::new(Arc::new(RwLock::new(HarnessRegistryConfig::new())));
        let record = |generation, workspace, supported| {
            let mut caps = backend.capabilities();
            if supported {
                caps.permission_modes.push(HarnessPermissionMode {
                    id: "edit".into(),
                    label: "Edit".into(),
                    description: None,
                    dangerous: false,
                });
                caps.default_permission_mode = Some("edit".into());
            }
            backend.probe_cache.record_value_for_generation(
                "driver".into(),
                generation,
                AcpDiscovery::new(caps, workspace),
                true,
            )
        };
        let snapshot =
            |id: &str, ws: Option<&str>| backend.session_capabilities_for(id, ws).expect("dynamic");
        let permissions = |workspace| snapshot("driver", workspace);
        let a = Some("a");
        let b = Some("b");
        assert!(record(0, a, false));
        assert!(record(0, b, true));
        // 恢复或探针只更新目录，不应把原工作区的新建结论抹除。
        assert!(record(0, None, true));
        assert!(record(0, None, false));
        backend.record_probe_failure_for_gen("driver", 0);
        assert_eq!(
            permissions(a).permission_source,
            PermissionModeSource::Confirmed
        );
        assert!(permissions(a).capabilities.permission_modes.is_empty());
        assert_eq!(
            permissions(b)
                .capabilities
                .default_permission_mode
                .as_deref(),
            Some("edit")
        );
        for unknown in [
            snapshot("another", a),
            permissions(None),
            permissions(Some("c")),
        ] {
            assert_eq!(unknown.permission_source, PermissionModeSource::Pending);
            assert!(unknown.capabilities.permission_modes.is_empty());
            assert!(unknown.capabilities.default_permission_mode.is_none());
        }
        backend.bump_harness_generation("driver");
        assert_eq!(
            permissions(a).permission_source,
            PermissionModeSource::Pending
        );
        assert!(record(1, a, true));
        assert!(!record(0, a, false));
        assert_eq!(
            permissions(a)
                .capabilities
                .default_permission_mode
                .as_deref(),
            Some("edit")
        );
        assert_eq!(
            permissions(b).permission_source,
            PermissionModeSource::Pending
        );
        assert!(record(1, a, false));
        assert!(permissions(a).capabilities.permission_modes.is_empty());
        assert_eq!(backend.capabilities_for("driver").permission_modes.len(), 1);
    }

    #[test]
    fn acp_057_generation_isolation_cooldown_and_non_degrading_merge() {
        use auriga_harness_protocol::AcpSessionModeOption;
        use std::time::Instant;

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
        let key = "agy".to_owned();
        assert!(backend.probe_cache.is_in_cooldown(&key, Instant::now()));
        std::thread::sleep(Duration::from_millis(60));
        assert!(!backend.probe_cache.is_in_cooldown(&key, Instant::now()));

        // 2. 同世代先写入非空能力，随后空 initialize 探针不得降级覆写，且不会误记冷却。
        let record = |discovered| {
            backend.probe_cache.record_value_for_generation(
                key.clone(),
                0,
                AcpDiscovery::new(build_acp_capabilities(discovered, None), None),
                true,
            )
        };
        assert!(record(&richer));
        assert_eq!(
            backend.capabilities_for("agy").models,
            vec!["model-1", "model-2"]
        );
        let empty = AcpDiscoveredSessionConfig::default();
        assert!(record(&empty));
        let merged2 = backend.capabilities_for("agy");
        assert_eq!(merged2.models, vec!["model-1", "model-2"]);
        assert_eq!(merged2.default_model.as_deref(), Some("model-1"));
        assert_eq!(merged2.permission_modes.len(), 1);
        assert_eq!(merged2.default_permission_mode.as_deref(), Some("edit"));

        // 已探测成功的世代不得被迟到失败记录写入冷却。
        backend.record_probe_failure_for_gen("agy", 0);
        assert!(!backend.probe_cache.has_failure_recorded(&key));

        // 3. bump_harness_generation 递增世代、驱逐缓存与冷却，且拒绝旧世代回写污染。
        backend.record_probe_failure_for_gen("agy-fail", 0);
        backend.bump_harness_generation("agy-fail");
        let fail_key = "agy-fail".to_owned();
        assert_eq!(backend.probe_cache.current_generation(&fail_key), 1);
        assert!(!backend.probe_cache.has_failure_recorded(&fail_key));
        assert!(!backend.probe_cache.is_probed(&fail_key));
        assert!(backend.probe_cache.get(&fail_key).is_none());

        backend.bump_harness_generation("agy");
        assert!(backend.capabilities_for("agy").models.is_empty());
        assert!(!record(&richer));
        assert!(
            backend.capabilities_for("agy").models.is_empty(),
            "旧世代 0 的结果不得污染新世代 1 缓存"
        );
        // 旧世代 0 失败也不得冷却新世代 1。
        backend.record_probe_failure_for_gen("agy", 0);
        assert!(!backend.probe_cache.has_failure_recorded(&key));
    }
}
