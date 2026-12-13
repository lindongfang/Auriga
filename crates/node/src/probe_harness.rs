//! 进程内确定性模拟协议探针下行驱动（`auri probe` 与跨端自动化联调专用）。
//!
//! 特点与边界：
//! - **零外部二进制、零真实 AI API 凭据、零网络访问**：完整实现 [`HarnessPort`]，可运行标准多段增量、
//!   子 Agent 委派 + 三选项严格权限审批（含 `response_committed` 确认）、受控失败中断、
//!   `560` 帧超重放环慢消费者追赶以及外部原生会话分页/预览/恢复；
//! - **仅在进程内注入**：当且仅当显式通过 [`crate::runtime::HeadlessHostConfig::probe_harness`]
//!   装配时生效（例如 `auri probe` 隔离 CLI 或集成测试），生产 `auri daemon` 与桌面工作台不启用。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewEntry, ExternalPreviewResult, ExternalSessionEntry,
    ExternalSessionPage, HarnessAvailabilityError, HarnessConnectionHealth,
    HarnessElicitationDecision, HarnessElicitationRequest, HarnessInitialSessionConfig,
    HarnessLaunchSpec, HarnessNativeLifecycle, HarnessPermissionDecision, HarnessPermissionOption,
    HarnessPermissionRequest, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
    OpenedHarnessSession, SessionConfigApplyError, SessionOptionPatch, StartedHarnessSession,
    TurnPromptOptions,
};
use auriga_protocol::{
    ContractErrorCategory, DeltaMergeMode, DriverTrackWire, ElicitationOptionWire,
    ElicitationQuestionWire, HarnessCapabilities, HarnessCatalogEntry, HarnessConfigRemoveParams,
    HarnessConfigRemoveResult, HarnessConfigUpdateParams, HarnessIntegrationSource,
    HarnessPermissionModeWire, HarnessReloadEnvParams, HarnessReloadEnvResult,
    HarnessRuntimeConfigItem, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
    ReviewTargetWire, SubagentStatus, TimelineItemKind,
};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::harness_guardrails::{
    normalize_custom_program, normalize_default_permission_mode, normalize_display_name,
    validate_configured_program_path, validate_custom_args, validate_default_permission_mode,
    validate_harness_id,
};

/// 探针驱动下强制触发 `CapabilityUnsupported` 的预留 Harness 标识（`DAEM-028` 负向验证专用）。
pub const PROBE_UNSUPPORTED_HARNESS_ID: &str = "unsupported-harness";

/// 触发“子 Agent 委派 + 三选项严格权限审批”剧本的提示词关键字。
pub const PROBE_TRIGGER_SUBAGENT_APPROVAL: &str = "[PROBE_SUBAGENT_APPROVAL]";

/// 触发“受控运行异常中断 + 通知提醒”剧本的提示词关键字。
pub const PROBE_TRIGGER_FAIL: &str = "[PROBE_FAIL]";

/// 触发“`560` 帧独立 Delta 驱逐重放环 -> `StreamLagged`”剧本的提示词关键字。
pub const PROBE_TRIGGER_LAG: &str = "[PROBE_LAG]";

/// 触发“单向只读任务规划清单（`PlanChecklist`）动态推进”剧本的提示词关键字。
pub const PROBE_TRIGGER_PLAN_CHECKLIST: &str = "[PROBE_PLAN_CHECKLIST]";

/// 触发“多子题结构化提问（`Elicitation`）阻塞、提交与取消”剧本的提示词关键字。
pub const PROBE_TRIGGER_ELICITATION: &str = "[PROBE_ELICITATION]";

/// 触发“活跃回合中段 `session_steer` 插话改向”剧本的提示词关键字。
pub const PROBE_TRIGGER_STEER: &str = "[PROBE_STEER]";

/// `[PROBE_LAG]` 剧本发出的独立 `item_key` 帧数量（严格大于默认 `512` 帧重放环容量）。
pub const PROBE_LAG_DELTA_COUNT: usize = 560;

/// 探针内置通道容量（须足够容纳 `560` 帧不阻塞，确保重放环确定性淘汰早期序号）。
const PROBE_EVENT_CHANNEL_CAPACITY: usize = 1024;

// harness-governance:allow-probe-fixtures-start
/// 确定性离线探针内置原生活动样例标识。
const PROBE_FIXTURE_NATIVE_HARNESS_ID: &str = "codex";
/// 确定性离线探针内置原生样例展示名。
const PROBE_FIXTURE_NATIVE_DISPLAY_NAME: &str = "Codex";
/// 确定性离线探针内置原生样例虚拟程序路径。
const PROBE_FIXTURE_NATIVE_PROGRAM: &str = "probe://deterministic-codex";
/// 确定性离线探针内置原生样例虚拟模型列表。
const PROBE_FIXTURE_NATIVE_MODELS: &[&str] = &["gpt-5.3-codex", "gpt-5.4-codex"];
/// 确定性离线探针内置原生样例默认模型。
const PROBE_FIXTURE_NATIVE_DEFAULT_MODEL: &str = "gpt-5.3-codex";
// harness-governance:allow-probe-fixtures-end

/// 进程内确定性模拟协议探针驱动。
pub struct ProbeHarnessPort {
    #[cfg(feature = "test-support")]
    prompts: Arc<AtomicU64>,
    session_counter: AtomicU64,
    env_revision: AtomicU64,
    configs: Mutex<Vec<HarnessRuntimeConfigItem>>,
}

impl Default for ProbeHarnessPort {
    fn default() -> Self {
        Self::new()
    }
}

impl ProbeHarnessPort {
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn prompts(&self) -> u64 {
        self.prompts.load(Ordering::SeqCst)
    }
    /// 构造默认探针驱动实例。
    #[must_use]
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "test-support")]
            prompts: Arc::default(),
            session_counter: AtomicU64::new(0),
            env_revision: AtomicU64::new(1),
            configs: Mutex::new(Self::build_runtime_configs()),
        }
    }

    /// 构造指定探针驱动对应的真实支持能力声明（能力声明与实现方法严格一致）。
    #[must_use]
    pub fn probe_capabilities(harness_id: &str) -> HarnessCapabilities {
        if harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return HarnessCapabilities::default();
        }
        if harness_id == PROBE_FIXTURE_NATIVE_HARNESS_ID {
            return HarnessCapabilities {
                driver_track: DriverTrackWire::Native,
                supports_effort: true,
                supported_efforts: vec!["low".to_owned(), "medium".to_owned(), "high".to_owned()],
                supports_steer: true,
                supports_fork: true,
                supports_revert: true,
                supports_review: true,
                supports_structured_diff: true,
                supports_usage_telemetry: true,
                supports_interactive_approval: true,
                supports_elicitation: true,
                supports_native_resume: true,
                supports_external_sessions: true,
                supports_external_preview: true,
                supports_image_attachments: true,
                models: PROBE_FIXTURE_NATIVE_MODELS
                    .iter()
                    .map(|m| (*m).to_owned())
                    .collect(),
                default_model: Some(PROBE_FIXTURE_NATIVE_DEFAULT_MODEL.to_owned()),
                permission_modes: vec![
                    HarnessPermissionModeWire {
                        id: "workspace-write".to_owned(),
                        label: "workspace-write".to_owned(),
                        description: Some("标准开发读写与命令审批".to_owned()),
                        dangerous: false,
                    },
                    HarnessPermissionModeWire {
                        id: "danger-full-access".to_owned(),
                        label: "danger-full-access".to_owned(),
                        description: Some("跳过破坏性操作拦截提示".to_owned()),
                        dangerous: true,
                    },
                ],
                default_permission_mode: Some("workspace-write".to_owned()),
                option_descriptors: Vec::new(),
            };
        }
        if harness_id == "pi" || harness_id == "agy" {
            return HarnessCapabilities {
                driver_track: DriverTrackWire::StandardAcp,
                supports_effort: false,
                supported_efforts: Vec::new(),
                supports_steer: false,
                supports_fork: false,
                supports_revert: false,
                supports_review: false,
                supports_structured_diff: false,
                supports_usage_telemetry: false,
                supports_interactive_approval: true,
                supports_elicitation: true,
                models: vec![format!("{harness_id}-default")],
                default_model: Some(format!("{harness_id}-default")),
                permission_modes: Vec::new(),
                default_permission_mode: None,
                ..HarnessCapabilities::default()
            };
        }
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        }
    }

    fn build_runtime_configs() -> Vec<HarnessRuntimeConfigItem> {
        vec![
            HarnessRuntimeConfigItem {
                harness_id: PROBE_FIXTURE_NATIVE_HARNESS_ID.to_owned(),
                enabled: true,
                custom_program: Some(PROBE_FIXTURE_NATIVE_PROGRAM.to_owned()),
                detected_program: Some(PROBE_FIXTURE_NATIVE_PROGRAM.to_owned()),
                default_permission_mode: None,
                capabilities: Self::probe_capabilities(PROBE_FIXTURE_NATIVE_HARNESS_ID),
                display_name: Some(PROBE_FIXTURE_NATIVE_DISPLAY_NAME.to_owned()),
                custom_args: Vec::new(),
                source: Some(HarnessIntegrationSource::BuiltinPlugin),
                removable: false,
            },
            HarnessRuntimeConfigItem {
                harness_id: "pi".to_owned(),
                enabled: true,
                custom_program: Some("probe://deterministic-pi".to_owned()),
                detected_program: Some("probe://deterministic-pi".to_owned()),
                default_permission_mode: None,
                capabilities: Self::probe_capabilities("pi"),
                display_name: Some("Pi".to_owned()),
                custom_args: Vec::new(),
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
                removable: true,
            },
        ]
    }
}

impl HarnessPort for ProbeHarnessPort {
    fn check_session_create_availability<'a>(
        &'a self,
        harness_id: &'a str,
    ) -> BoxFuture<'a, Result<(), HarnessAvailabilityError>> {
        let is_unsupported = harness_id == PROBE_UNSUPPORTED_HARNESS_ID;
        Box::pin(async move {
            if is_unsupported {
                Err(HarnessAvailabilityError::Unsupported)
            } else {
                Ok(())
            }
        })
    }

    fn native_lifecycle(&self, harness_id: &str) -> BoxFuture<'_, HarnessNativeLifecycle> {
        let lifecycle = if harness_id.trim() == PROBE_FIXTURE_NATIVE_HARNESS_ID {
            HarnessNativeLifecycle::SharedServer
        } else {
            HarnessNativeLifecycle::SessionProcess
        };
        Box::pin(async move { lifecycle })
    }

    fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
        let caps = Self::probe_capabilities(harness_id);
        Box::pin(async move { caps })
    }

    fn fork_thread(
        &self,
        spec: HarnessLaunchSpec,
        source_native_session_id: String,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        let caps = Self::probe_capabilities(&spec.harness_id);
        if !caps.supports_fork || spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let seq = self.session_counter.fetch_add(1, Ordering::Relaxed) + 1;
        Box::pin(async move { Ok(format!("{source_native_session_id}-fork-{seq}")) })
    }

    fn revert_thread(
        &self,
        spec: HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let caps = Self::probe_capabilities(&spec.harness_id);
        if !caps.supports_revert || spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        Box::pin(async { Ok(()) })
    }

    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let seq = self.session_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let caps = Self::probe_capabilities(&spec.harness_id);
        Box::pin(async move {
            let (tx, rx) = mpsc::channel(PROBE_EVENT_CHANNEL_CAPACITY);
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
            let handle: Arc<dyn HarnessSessionHandle> = Arc::new(ProbeHarnessSession {
                capabilities: caps.clone(),
                model: Mutex::new(initial_model.clone()),
                permission_mode: Mutex::new(initial_permission_mode.clone()),
                #[cfg(feature = "test-support")]
                prompts: self.prompts.clone(),
                turn_counter: AtomicU64::new(0),
                active_turn: Mutex::new(None),
                shutdown: Arc::new(AtomicBool::new(false)),
                events_tx: tx,
            });
            Ok(OpenedHarnessSession {
                native_session_id: Some(format!("probe-native-{seq}")),
                handle,
                events: rx,
                session_capabilities: Some(caps),
                initial_model,
                initial_permission_mode,
                initial_session_options: std::collections::BTreeMap::new(),
            })
        })
    }

    fn start_session_with_config(
        &self,
        spec: HarnessLaunchSpec,
        initial_config: HarnessInitialSessionConfig,
    ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID
            || !initial_config.session_options.is_empty()
        {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let seq = self.session_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let caps = Self::probe_capabilities(&spec.harness_id);
        let is_native = caps.driver_track == DriverTrackWire::Native;
        Box::pin(async move {
            let (tx, rx) = mpsc::channel(PROBE_EVENT_CHANNEL_CAPACITY);
            let initial_model = if is_native {
                initial_config.model.or_else(|| caps.default_model.clone())
            } else {
                caps.default_model.clone()
            };
            let initial_permission_mode = if is_native {
                initial_config
                    .permission_mode
                    .or_else(|| caps.default_permission_mode.clone())
            } else {
                caps.default_permission_mode.clone()
            };
            let handle: Arc<dyn HarnessSessionHandle> = Arc::new(ProbeHarnessSession {
                capabilities: caps.clone(),
                model: Mutex::new(initial_model.clone()),
                permission_mode: Mutex::new(initial_permission_mode.clone()),
                #[cfg(feature = "test-support")]
                prompts: self.prompts.clone(),
                turn_counter: AtomicU64::new(0),
                active_turn: Mutex::new(None),
                shutdown: Arc::new(AtomicBool::new(false)),
                events_tx: tx,
            });
            Ok(StartedHarnessSession {
                session: OpenedHarnessSession {
                    native_session_id: Some(format!("probe-native-{seq}")),
                    handle,
                    events: rx,
                    session_capabilities: Some(caps),
                    initial_model,
                    initial_permission_mode,
                    initial_session_options: std::collections::BTreeMap::new(),
                },
                initial_config_applied: is_native,
            })
        })
    }

    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let caps = Self::probe_capabilities(&spec.harness_id);
        Box::pin(async move {
            let (tx, rx) = mpsc::channel(PROBE_EVENT_CHANNEL_CAPACITY);
            let initial_model = caps.default_model.clone();
            let initial_permission_mode = caps.default_permission_mode.clone();
            let handle: Arc<dyn HarnessSessionHandle> = Arc::new(ProbeHarnessSession {
                capabilities: caps.clone(),
                model: Mutex::new(initial_model.clone()),
                permission_mode: Mutex::new(initial_permission_mode.clone()),
                #[cfg(feature = "test-support")]
                prompts: self.prompts.clone(),
                turn_counter: AtomicU64::new(0),
                active_turn: Mutex::new(None),
                shutdown: Arc::new(AtomicBool::new(false)),
                events_tx: tx,
            });
            Ok(OpenedHarnessSession {
                native_session_id: Some(native_session_id),
                handle,
                events: rx,
                session_capabilities: Some(caps),
                initial_model,
                initial_permission_mode,
                initial_session_options: std::collections::BTreeMap::new(),
            })
        })
    }

    fn list_external_sessions(
        &self,
        spec: HarnessLaunchSpec,
        cursor: Option<String>,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let ws = spec.workspace_path;
        Box::pin(async move {
            let page = match cursor.as_deref() {
                None => ExternalSessionPage {
                    sessions: vec![
                        ExternalSessionEntry {
                            native_session_id: "probe-ext-01".to_owned(),
                            workspace_path: ws.clone(),
                            title: Some("Probe External Session 01".to_owned()),
                            updated_at: Some("2026-12-05T10:00:00Z".to_owned()),
                        },
                        ExternalSessionEntry {
                            native_session_id: "probe-ext-02".to_owned(),
                            workspace_path: ws,
                            title: Some("Probe External Session 02".to_owned()),
                            updated_at: Some("2026-12-05T09:00:00Z".to_owned()),
                        },
                    ],
                    next_cursor: Some("page-2".to_owned()),
                },
                Some("page-2") => ExternalSessionPage {
                    sessions: vec![ExternalSessionEntry {
                        native_session_id: "probe-ext-03".to_owned(),
                        workspace_path: ws,
                        title: Some("Probe External Session 03".to_owned()),
                        updated_at: Some("2026-12-05T08:00:00Z".to_owned()),
                    }],
                    next_cursor: None,
                },
                Some(_) => {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
            };
            Ok(page)
        })
    }

    fn preview_external_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        if spec.harness_id == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        Box::pin(async move {
            match native_session_id.as_str() {
                "probe-ext-01" | "probe-ext-02" | "probe-ext-03" => Ok(ExternalPreviewResult {
                    items: vec![
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::UserPrompt,
                            text: format!("Inspect {native_session_id}"),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::ToolCall,
                            text: format!("probe_read_context({native_session_id})"),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                        ExternalPreviewEntry {
                            kind: TimelineItemKind::AssistantMessage,
                            text: format!("Deterministic probe preview for {native_session_id}."),
                            is_complete: true,
                            subagent_session_id: None,
                        },
                    ],
                    truncated: false,
                }),
                _ => Err(ContractErrorCategory::InvalidRequest),
            }
        })
    }

    fn list_harness_configs(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
        let items = self
            .configs
            .lock()
            .map_or_else(|_| Self::build_runtime_configs(), |guard| guard.clone());
        Box::pin(async move { Ok(items) })
    }

    fn list_harness_catalog(
        &self,
    ) -> BoxFuture<'_, Result<Vec<HarnessCatalogEntry>, ContractErrorCategory>> {
        let integrated_ids: Vec<String> = self
            .configs
            .lock()
            .map(|guard| guard.iter().map(|i| i.harness_id.clone()).collect())
            .unwrap_or_default();
        let catalog = vec![
            HarnessCatalogEntry {
                harness_id: PROBE_FIXTURE_NATIVE_HARNESS_ID.to_owned(),
                display_name: PROBE_FIXTURE_NATIVE_DISPLAY_NAME.to_owned(),
                driver_track: DriverTrackWire::Native,
                default_args: vec!["app-server".to_owned(), "--stdio".to_owned()],
                detected_program: Some(PROBE_FIXTURE_NATIVE_PROGRAM.to_owned()),
                installed: true,
                integrated: integrated_ids
                    .iter()
                    .any(|id| id == PROBE_FIXTURE_NATIVE_HARNESS_ID),
            },
            HarnessCatalogEntry {
                harness_id: "pi".to_owned(),
                display_name: "Pi".to_owned(),
                driver_track: DriverTrackWire::StandardAcp,
                default_args: Vec::new(),
                detected_program: Some("probe://deterministic-pi".to_owned()),
                installed: true,
                integrated: integrated_ids.iter().any(|id| id == "pi"),
            },
            HarnessCatalogEntry {
                harness_id: "agy".to_owned(),
                display_name: "Antigravity".to_owned(),
                driver_track: DriverTrackWire::StandardAcp,
                default_args: vec!["acp".to_owned()],
                detected_program: None,
                installed: false,
                integrated: integrated_ids.iter().any(|id| id == "agy"),
            },
        ];
        Box::pin(async move { Ok(catalog) })
    }

    fn update_harness_config(
        &self,
        params: HarnessConfigUpdateParams,
    ) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>> {
        if params.harness_id.trim() == PROBE_UNSUPPORTED_HARNESS_ID {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let hid = match validate_harness_id(&params.harness_id) {
            Ok(id) => id,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        let Ok(builtin_plugin_ids) = crate::harness_adapter::drivers::builtin_plugin_ids() else {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        };
        let is_builtin_plugin = builtin_plugin_ids.contains(&hid);
        if is_builtin_plugin
            && matches!(
                params.source,
                Some(HarnessIntegrationSource::DeclarativeAcp)
            )
        {
            return Box::pin(async { Err(ContractErrorCategory::InvalidRequest) });
        }
        let normalized_program = normalize_custom_program(params.custom_program.as_deref());
        if let Some(ref prog) = normalized_program {
            if prog.starts_with("probe://") {
                if prog.chars().any(char::is_control) {
                    return Box::pin(async { Err(ContractErrorCategory::InvalidRequest) });
                }
            } else if let Err(err) = validate_configured_program_path(prog) {
                return Box::pin(async move { Err(err) });
            }
        }
        let validated_args = match params.custom_args.as_deref() {
            Some(args) => match validate_custom_args(args) {
                Ok(v) => Some(v),
                Err(err) => return Box::pin(async move { Err(err) }),
            },
            None => None,
        };
        let has_display_name = params.display_name.is_some();
        let normalized_display_name = if has_display_name {
            match normalize_display_name(params.display_name.as_deref()) {
                Ok(v) => v,
                Err(err) => return Box::pin(async move { Err(err) }),
            }
        } else {
            None
        };
        if matches!(params.source, Some(HarnessIntegrationSource::Unknown)) {
            return Box::pin(async { Err(ContractErrorCategory::InvalidRequest) });
        }

        let caps = Self::probe_capabilities(&hid);
        let normalized_perm =
            normalize_default_permission_mode(params.default_permission_mode.as_deref());
        if let Err(err) = validate_default_permission_mode(normalized_perm.as_deref(), &caps) {
            return Box::pin(async move { Err(err) });
        }

        let Ok(mut guard) = self.configs.lock() else {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        };
        if let Some(existing) = guard.iter_mut().find(|item| item.harness_id == hid) {
            existing.enabled = params.enabled;
            existing.custom_program = normalized_program;
            existing.default_permission_mode = normalized_perm;
            if has_display_name {
                existing.display_name = normalized_display_name;
            }
            if let Some(args) = validated_args {
                existing.custom_args = args;
            }
            if let Some(source) = params.source {
                existing.source = Some(source);
            }
            let updated = existing.clone();
            return Box::pin(async move { Ok(updated) });
        }

        let item = HarnessRuntimeConfigItem {
            harness_id: hid.clone(),
            enabled: params.enabled,
            custom_program: normalized_program,
            detected_program: None,
            default_permission_mode: normalized_perm,
            capabilities: caps,
            display_name: normalized_display_name.or(Some(hid)),
            custom_args: validated_args.unwrap_or_default(),
            source: params.source.or(Some(if is_builtin_plugin {
                HarnessIntegrationSource::BuiltinPlugin
            } else {
                HarnessIntegrationSource::DeclarativeAcp
            })),
            removable: !is_builtin_plugin,
        };
        guard.push(item.clone());
        Box::pin(async move { Ok(item) })
    }

    fn remove_harness_config(
        &self,
        params: HarnessConfigRemoveParams,
    ) -> BoxFuture<'_, Result<HarnessConfigRemoveResult, ContractErrorCategory>> {
        let hid = match validate_harness_id(&params.harness_id) {
            Ok(id) => id,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        let Ok(mut guard) = self.configs.lock() else {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        };
        let Some(pos) = guard.iter().position(|item| item.harness_id == hid) else {
            return Box::pin(async move {
                Ok(HarnessConfigRemoveResult {
                    harness_id: hid,
                    removed: false,
                })
            });
        };
        if !guard[pos].removable {
            return Box::pin(async move {
                Ok(HarnessConfigRemoveResult {
                    harness_id: hid,
                    removed: false,
                })
            });
        }
        guard.remove(pos);
        Box::pin(async move {
            Ok(HarnessConfigRemoveResult {
                harness_id: hid,
                removed: true,
            })
        })
    }

    fn reload_env(
        &self,
        params: HarnessReloadEnvParams,
    ) -> BoxFuture<'_, Result<HarnessReloadEnvResult, ContractErrorCategory>> {
        let target_id = match params.harness_id.as_deref() {
            Some(raw) => match validate_harness_id(raw) {
                Ok(id) => Some(id),
                Err(err) => return Box::pin(async move { Err(err) }),
            },
            None => None,
        };
        let env_revision = self.env_revision.fetch_add(1, Ordering::AcqRel) + 1;
        let reloaded_harness_ids = self
            .configs
            .lock()
            .map(|guard| match target_id {
                Some(ref target) => guard
                    .iter()
                    .filter(|item| item.harness_id == *target && item.enabled)
                    .map(|item| item.harness_id.clone())
                    .collect(),
                None => guard
                    .iter()
                    .filter(|item| item.enabled)
                    .map(|item| item.harness_id.clone())
                    .collect(),
            })
            .unwrap_or_default();
        let reloaded_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        Box::pin(async move {
            Ok(HarnessReloadEnvResult {
                env_revision,
                path_entries_count: 1,
                reloaded_harness_ids,
                reloaded_at_ms,
            })
        })
    }
}

struct ActiveTurnState {
    native_turn_id: String,
    cancelled: AtomicBool,
    finished_emitted: AtomicBool,
    steer_notify: Notify,
    steer_text: Mutex<Option<String>>,
}

impl ActiveTurnState {
    fn new(native_turn_id: String) -> Self {
        Self {
            native_turn_id,
            cancelled: AtomicBool::new(false),
            finished_emitted: AtomicBool::new(false),
            steer_notify: Notify::new(),
            steer_text: Mutex::new(None),
        }
    }

    fn is_cancelled(&self, shutdown: &AtomicBool) -> bool {
        self.cancelled.load(Ordering::Acquire) || shutdown.load(Ordering::Acquire)
    }

    fn record_steer(&self, text: &str) {
        if let Ok(mut guard) = self.steer_text.lock() {
            *guard = Some(text.to_owned());
        }
        self.steer_notify.notify_one();
    }

    fn take_steer_text(&self) -> Option<String> {
        self.steer_text
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
    }

    async fn emit_turn_finished_once(
        &self,
        tx: &mpsc::Sender<HarnessStreamEvent>,
        stop_reason: &str,
    ) {
        if !self.finished_emitted.swap(true, Ordering::AcqRel) {
            let _ = tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: stop_reason.to_owned(),
                })
                .await;
        }
    }
}

struct ProbeHarnessSession {
    capabilities: HarnessCapabilities,
    model: Mutex<Option<String>>,
    permission_mode: Mutex<Option<String>>,
    #[cfg(feature = "test-support")]
    prompts: Arc<AtomicU64>,
    turn_counter: AtomicU64,
    active_turn: Mutex<Option<Arc<ActiveTurnState>>>,
    shutdown: Arc<AtomicBool>,
    events_tx: mpsc::Sender<HarnessStreamEvent>,
}

impl ProbeHarnessSession {
    fn default_probe_permission_options() -> Vec<HarnessPermissionOption> {
        vec![
            HarnessPermissionOption {
                option_id: "allow_once".to_owned(),
                option_id_raw_json: r#""allow_once""#.to_owned(),
                label: Some("Allow Once".to_owned()),
                kind: Some("allow_once".to_owned()),
                raw_json: r#"{"optionId":"allow_once","name":"Allow Once","kind":"allow_once"}"#
                    .to_owned(),
            },
            HarnessPermissionOption {
                option_id: "allow_always".to_owned(),
                option_id_raw_json: r#""allow_always""#.to_owned(),
                label: Some("Always Allow".to_owned()),
                kind: Some("allow_always".to_owned()),
                raw_json:
                    r#"{"optionId":"allow_always","name":"Always Allow","kind":"allow_always"}"#
                        .to_owned(),
            },
            HarnessPermissionOption {
                option_id: "reject_once".to_owned(),
                option_id_raw_json: r#""reject_once""#.to_owned(),
                label: Some("Deny".to_owned()),
                kind: Some("reject_once".to_owned()),
                raw_json: r#"{"optionId":"reject_once","name":"Deny","kind":"reject_once"}"#
                    .to_owned(),
            },
        ]
    }

    async fn emit_subagent_approval_outcome(
        tx: &mpsc::Sender<HarnessStreamEvent>,
        turn_state: &ActiveTurnState,
        sub_id: String,
        turn: u64,
        option_id_raw_json: &str,
        attachment_count: usize,
        aborted: bool,
    ) {
        if aborted {
            let _ = tx
                .send(HarnessStreamEvent::SubagentTurnFinished {
                    subagent_session_id: sub_id,
                    stop_reason: "cancelled".to_owned(),
                })
                .await;
            turn_state.emit_turn_finished_once(tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:sub-msg"),
                subagent_session_id: Some(sub_id.clone()),
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "Subagent finished after decision={option_id_raw_json}."
                )),
            })
            .await;
        let _ = tx
            .send(HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id: sub_id,
                stop_reason: "end_turn".to_owned(),
            })
            .await;
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:root-summary"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "Root summary after subagent approval (attachments={attachment_count})."
                )),
            })
            .await;
        turn_state.emit_turn_finished_once(tx, "end_turn").await;
    }

    async fn run_subagent_approval_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
        attachment_count: usize,
    ) {
        let sub_id = format!("probe-sub-{turn}");
        let approval_id = format!("probe-apr-{turn}");
        let _ = tx
            .send(HarnessStreamEvent::SubagentDelegated {
                delegation_id: format!("probe-del-{turn}"),
                subagent_session_id: sub_id.clone(),
                parent_session_id: String::new(),
                parent_tool_call_id: Some(format!("probe-ptc-{turn}")),
                title: "Probe Subagent Security Review".to_owned(),
                status: SubagentStatus::Running,
            })
            .await;

        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:sub-reason"),
                subagent_session_id: Some(sub_id.clone()),
                kind: TimelineItemKind::ReasoningBlock,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(
                    "Preparing sensitive probe command requiring approval.".to_owned(),
                ),
            })
            .await;

        let (resp_tx, resp_rx) = oneshot::channel();
        let (commit_tx, commit_rx) = oneshot::channel();
        if tx
            .send(HarnessStreamEvent::PermissionRequested(
                HarnessPermissionRequest {
                    approval_id: approval_id.clone(),
                    subagent_session_id: Some(sub_id.clone()),
                    tool_call_id: format!("probe-tc-{turn}"),
                    tool_name: "probe_guarded_exec".to_owned(),
                    options: Self::default_probe_permission_options(),
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .is_err()
        {
            return;
        }

        match resp_rx.await {
            Ok(HarnessPermissionDecision::Selected { option_id_raw_json }) => {
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    &option_id_raw_json,
                    attachment_count,
                    aborted,
                )
                .await;
            }
            Ok(HarnessPermissionDecision::Cancelled) => {
                // 当未被 session_cancel/shutdown 强中止时，合法 ApprovalDecide(Cancelled) 须回执 committed = true。
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    "cancelled",
                    attachment_count,
                    true,
                )
                .await;
            }
            Err(_) => {
                let _ = commit_tx.send(false);
                let _ = tx
                    .send(HarnessStreamEvent::PermissionCancelled { approval_id })
                    .await;
                Self::emit_subagent_approval_outcome(
                    &tx,
                    &turn_state,
                    sub_id,
                    turn,
                    "",
                    attachment_count,
                    true,
                )
                .await;
            }
        }
    }

    async fn run_standard_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
        prompt_summary: String,
        attachment_count: usize,
    ) {
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:reason"),
                subagent_session_id: None,
                kind: TimelineItemKind::ReasoningBlock,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!("Probe analyzing turn {turn}.")),
            })
            .await;
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:tool"),
                subagent_session_id: None,
                kind: TimelineItemKind::ToolCall,
                is_complete: true,
                merge_mode: DeltaMergeMode::Replace,
                text_delta: Some(format!("probe_echo_tool(attachments={attachment_count})")),
            })
            .await;
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:msg"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "[probe-reply:{turn}] {prompt_summary} (attachments={attachment_count})"
                )),
            })
            .await;
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }

    async fn run_lag_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
    ) {
        for idx in 0..PROBE_LAG_DELTA_COUNT {
            if turn_state.is_cancelled(&shutdown) {
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
                return;
            }
            if tx
                .send(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: format!("t{turn}:lag:{idx:03}"),
                    subagent_session_id: None,
                    kind: TimelineItemKind::AssistantMessage,
                    is_complete: true,
                    merge_mode: DeltaMergeMode::Append,
                    text_delta: Some(format!("lag-frame-{idx:03}")),
                })
                .await
                .is_err()
            {
                return;
            }
        }
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }

    async fn run_plan_checklist_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
    ) {
        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let _ = tx
            .send(HarnessStreamEvent::PlanChecklist {
                subagent_session_id: None,
                payload: PlanChecklistPayload {
                    title: Some(format!("Probe 执行计划 ({turn})")),
                    items: vec![
                        PlanChecklistItem {
                            id: "step-1".to_owned(),
                            text: "收集工作区上下文".to_owned(),
                            status: PlanChecklistItemStatus::Completed,
                        },
                        PlanChecklistItem {
                            id: "step-2".to_owned(),
                            text: "验证探针增量推进".to_owned(),
                            status: PlanChecklistItemStatus::InProgress,
                        },
                        PlanChecklistItem {
                            id: "step-3".to_owned(),
                            text: "输出总结收口".to_owned(),
                            status: PlanChecklistItemStatus::Pending,
                        },
                    ],
                },
            })
            .await;

        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:plan-msg"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: false,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some("Executing probe plan steps...\n".to_owned()),
            })
            .await;

        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }

        let _ = tx
            .send(HarnessStreamEvent::PlanChecklist {
                subagent_session_id: None,
                payload: PlanChecklistPayload {
                    title: Some(format!("Probe 执行计划 ({turn})")),
                    items: vec![
                        PlanChecklistItem {
                            id: "step-1".to_owned(),
                            text: "收集工作区上下文".to_owned(),
                            status: PlanChecklistItemStatus::Completed,
                        },
                        PlanChecklistItem {
                            id: "step-2".to_owned(),
                            text: "验证探针增量推进".to_owned(),
                            status: PlanChecklistItemStatus::Completed,
                        },
                        PlanChecklistItem {
                            id: "step-3".to_owned(),
                            text: "输出总结收口".to_owned(),
                            status: PlanChecklistItemStatus::Completed,
                        },
                    ],
                },
            })
            .await;

        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:plan-msg"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!("[probe-plan-complete:{turn}] 所有计划步骤已完成。")),
            })
            .await;
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }

    fn build_elicitation_questions() -> Vec<ElicitationQuestionWire> {
        vec![
            ElicitationQuestionWire {
                id: "q1".to_owned(),
                short_stem: Some("目标环境".to_owned()),
                prompt: "请选择探针集成验证的目标运行环境".to_owned(),
                multi_select: false,
                options: vec![
                    ElicitationOptionWire {
                        id: "opt_local".to_owned(),
                        label: "本机守护进程".to_owned(),
                        description: Some("直接验证本地 Owner 通道".to_owned()),
                        recommended: true,
                    },
                    ElicitationOptionWire {
                        id: "opt_remote".to_owned(),
                        label: "远程 TLS 网关".to_owned(),
                        description: Some("经 Direct TLS 与 ES256 接入".to_owned()),
                        recommended: false,
                    },
                ],
            },
            ElicitationQuestionWire {
                id: "q2".to_owned(),
                short_stem: Some("回归项".to_owned()),
                prompt: "勾选需要执行的检查条目".to_owned(),
                multi_select: true,
                options: vec![
                    ElicitationOptionWire {
                        id: "opt_diff".to_owned(),
                        label: "工作区差异".to_owned(),
                        description: None,
                        recommended: true,
                    },
                    ElicitationOptionWire {
                        id: "opt_blob".to_owned(),
                        label: "大文件分片".to_owned(),
                        description: None,
                        recommended: false,
                    },
                ],
            },
        ]
    }

    async fn run_elicitation_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
    ) {
        let elicitation_id = format!("probe-elicit-{turn}");
        let (resp_tx, resp_rx) = oneshot::channel();
        let (commit_tx, commit_rx) = oneshot::channel();

        if tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: elicitation_id.clone(),
                    subagent_session_id: None,
                    questions: Self::build_elicitation_questions(),
                    allow_custom_input: true,
                    url_auth: None,
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .is_err()
        {
            return;
        }

        match resp_rx.await {
            Ok(HarnessElicitationDecision::Submit {
                answers,
                custom_note,
            }) => {
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                if aborted {
                    turn_state.emit_turn_finished_once(&tx, "cancelled").await;
                    return;
                }
                let answer_summary = answers
                    .iter()
                    .map(|ans| format!("{}={}", ans.question_id, ans.selected_option_ids.join("+")))
                    .collect::<Vec<_>>()
                    .join("; ");
                let note_suffix = custom_note
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(String::new, |note| format!("; note={note}"));
                let _ = tx
                    .send(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: format!("t{turn}:elicit-msg"),
                        subagent_session_id: None,
                        kind: TimelineItemKind::AssistantMessage,
                        is_complete: true,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some(format!(
                            "[probe-elicitation-submitted:{turn}] {answer_summary}{note_suffix}"
                        )),
                    })
                    .await;
                turn_state.emit_turn_finished_once(&tx, "end_turn").await;
            }
            Ok(
                HarnessElicitationDecision::UrlAuthCompleted
                | HarnessElicitationDecision::Cancelled,
            ) => {
                let aborted = turn_state.is_cancelled(&shutdown);
                let _ = commit_tx.send(!aborted);
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            }
            Err(_) => {
                let _ = commit_tx.send(false);
                let _ = tx
                    .send(HarnessStreamEvent::ElicitationCancelled { elicitation_id })
                    .await;
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            }
        }
    }

    async fn run_steer_turn(
        tx: mpsc::Sender<HarnessStreamEvent>,
        turn_state: Arc<ActiveTurnState>,
        shutdown: Arc<AtomicBool>,
        turn: u64,
    ) {
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:steer-wait"),
                subagent_session_id: None,
                kind: TimelineItemKind::ReasoningBlock,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(format!(
                    "Probe waiting for optional steer on {}.",
                    turn_state.native_turn_id
                )),
            })
            .await;

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(2500);
        let steered = loop {
            if turn_state.is_cancelled(&shutdown) {
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
                return;
            }
            if let Some(steer_msg) = turn_state.take_steer_text() {
                break Some(steer_msg);
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break None;
            }
            let step = remaining.min(std::time::Duration::from_millis(25));
            tokio::select! {
                () = turn_state.steer_notify.notified() => {}
                () = tokio::time::sleep(step) => {}
            }
        };

        if turn_state.is_cancelled(&shutdown) {
            turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            return;
        }
        let reply = match steered {
            Some(msg) => format!("[probe-steered:{turn}] redirected -> {msg}"),
            None => format!("[probe-steer-timeout:{turn}] completed without steer"),
        };
        let _ = tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: format!("t{turn}:steer-msg"),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: true,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some(reply),
            })
            .await;
        turn_state.emit_turn_finished_once(&tx, "end_turn").await;
    }
}

impl ProbeHarnessSession {
    fn spawn_prompt_turn(&self, text: &str, attachment_blob_ids: &[String], effort: Option<&str>) {
        #[cfg(feature = "test-support")]
        self.prompts.fetch_add(1, Ordering::SeqCst);
        let turn = self.turn_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let native_turn_id = format!("probe-turn-{turn}");
        let turn_state = Arc::new(ActiveTurnState::new(native_turn_id.clone()));
        if let Ok(mut guard) = self.active_turn.lock() {
            *guard = Some(Arc::clone(&turn_state));
        }
        let tx = self.events_tx.clone();
        let shutdown = Arc::clone(&self.shutdown);
        let prompt_owned = text.to_owned();
        let attachment_count = attachment_blob_ids.len();
        let effort_suffix = effort.map_or_else(String::new, |e| format!(" [effort={e}]"));

        tokio::spawn(async move {
            let _ = tx
                .send(HarnessStreamEvent::TurnStarted { native_turn_id })
                .await;
            if prompt_owned.contains(PROBE_TRIGGER_SUBAGENT_APPROVAL) {
                #[cfg(feature = "test-support")]
                if prompt_owned.contains("interleave-barrier") {
                    for text in ["A", "B"] {
                        for scope in [None, Some("left"), Some("right")] {
                            let _ = tx
                                .send(HarnessStreamEvent::Delta {
                                    background: false,
                                    display: None,
                                    item_key: "barrier".into(),
                                    subagent_session_id: scope.map(str::to_owned),
                                    kind: TimelineItemKind::AssistantMessage,
                                    is_complete: text == "B",
                                    merge_mode: DeltaMergeMode::Append,
                                    text_delta: Some(text.into()),
                                })
                                .await;
                        }
                    }
                }
                Self::run_subagent_approval_turn(tx, turn_state, shutdown, turn, attachment_count)
                    .await;
            } else if prompt_owned.contains(PROBE_TRIGGER_FAIL) {
                let _ = tx
                    .send(HarnessStreamEvent::Delta {
                        background: false,
                        display: None,
                        item_key: format!("t{turn}:pre-fail"),
                        subagent_session_id: None,
                        kind: TimelineItemKind::ReasoningBlock,
                        is_complete: true,
                        merge_mode: DeltaMergeMode::Append,
                        text_delta: Some("Executing probe failure scenario...".to_owned()),
                    })
                    .await;
                let _ = tx
                    .send(HarnessStreamEvent::Failed {
                        category: ContractErrorCategory::InternalUnavailable,
                        message: "probe simulated deterministic failure".to_owned(),
                    })
                    .await;
            } else if prompt_owned.contains(PROBE_TRIGGER_LAG) {
                Self::run_lag_turn(tx, turn_state, shutdown, turn).await;
            } else if prompt_owned.contains(PROBE_TRIGGER_PLAN_CHECKLIST) {
                Self::run_plan_checklist_turn(tx, turn_state, shutdown, turn).await;
            } else if prompt_owned.contains(PROBE_TRIGGER_ELICITATION) {
                Self::run_elicitation_turn(tx, turn_state, shutdown, turn).await;
            } else if prompt_owned.contains(PROBE_TRIGGER_STEER) {
                Self::run_steer_turn(tx, turn_state, shutdown, turn).await;
            } else {
                let summary: String = prompt_owned.chars().take(64).collect();
                let combined_summary = format!("{summary}{effort_suffix}");
                Self::run_standard_turn(
                    tx,
                    turn_state,
                    shutdown,
                    turn,
                    combined_summary,
                    attachment_count,
                )
                .await;
            }
        });
    }
}

impl HarnessSessionHandle for ProbeHarnessSession {
    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        if self.shutdown.load(Ordering::Acquire) {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        }
        self.spawn_prompt_turn(text, attachment_blob_ids, None);
        Box::pin(async { Ok(()) })
    }

    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if self.shutdown.load(Ordering::Acquire) {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        }
        if let Some(val) = effort
            && (!self.capabilities.supports_effort
                || (!self.capabilities.supported_efforts.is_empty()
                    && !self
                        .capabilities
                        .supported_efforts
                        .iter()
                        .any(|item| item == val)))
        {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.spawn_prompt_turn(text, attachment_blob_ids, effort);
        Box::pin(async { Ok(()) })
    }

    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if !options.turn_options.is_empty() {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        self.prompt_with_effort(text, attachment_blob_ids, options.effort.as_deref())
    }

    fn connection_health(&self) -> HarnessConnectionHealth {
        if self.shutdown.load(Ordering::Acquire) {
            HarnessConnectionHealth::Disconnected
        } else {
            HarnessConnectionHealth::Ready
        }
    }

    fn steer<'a>(
        &'a self,
        text: &'a str,
        _attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
        if self.shutdown.load(Ordering::Acquire) {
            return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
        }
        if !self.capabilities.supports_steer {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let active = self.active_turn.lock().ok().and_then(|guard| guard.clone());
        let Some(turn_state) = active else {
            return Box::pin(async { Err(ContractErrorCategory::InvalidRequest) });
        };
        if turn_state.native_turn_id != expected_native_turn_id
            || turn_state.is_cancelled(&self.shutdown)
            || turn_state.finished_emitted.load(Ordering::Acquire)
        {
            return Box::pin(async { Err(ContractErrorCategory::InvalidRequest) });
        }
        turn_state.record_steer(text);
        let accepted = expected_native_turn_id.to_owned();
        Box::pin(async move { Ok(accepted) })
    }

    fn revert_thread<'a>(
        &'a self,
        _before_native_turn_id: &'a str,
    ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
        if !self.capabilities.supports_revert {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        Box::pin(async { Ok(()) })
    }

    fn start_review(
        &self,
        _target: ReviewTargetWire,
    ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
        if !self.capabilities.supports_review {
            return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
        }
        let turn = self.turn_counter.fetch_add(1, Ordering::Relaxed) + 1;
        let native_turn_id = format!("probe-review-turn-{turn}");
        let turn_state = Arc::new(ActiveTurnState::new(native_turn_id.clone()));
        if let Ok(mut guard) = self.active_turn.lock() {
            *guard = Some(Arc::clone(&turn_state));
        }
        let tx = self.events_tx.clone();
        let turn_id_for_spawn = native_turn_id.clone();
        tokio::spawn(async move {
            let _ = tx
                .send(HarnessStreamEvent::TurnStarted {
                    native_turn_id: turn_id_for_spawn,
                })
                .await;
            let _ = tx
                .send(HarnessStreamEvent::Delta {
                    background: false,
                    display: None,
                    item_key: format!("t{turn}:review-msg"),
                    subagent_session_id: None,
                    kind: TimelineItemKind::AssistantMessage,
                    is_complete: true,
                    merge_mode: DeltaMergeMode::Append,
                    text_delta: Some(format!("[probe-review:{turn}] 未发现高危变更问题。")),
                })
                .await;
            turn_state.emit_turn_finished_once(&tx, "end_turn").await;
        });
        Box::pin(async move { Ok(native_turn_id) })
    }

    fn set_session_config<'a>(
        &'a self,
        patch: &'a SessionOptionPatch,
    ) -> BoxFuture<'a, Result<(), SessionConfigApplyError>> {
        if !patch.session_options.is_empty() {
            return Box::pin(async { Err(SessionConfigApplyError::unsupported()) });
        }
        let model = patch.model.as_deref();
        let permission_mode = patch.permission_mode.as_deref();
        if let Some(m) = model
            && !self.capabilities.models.iter().any(|allowed| allowed == m)
        {
            return Box::pin(async {
                Err(SessionConfigApplyError::new(
                    ContractErrorCategory::InvalidRequest,
                ))
            });
        }
        if let Some(pm) = permission_mode
            && !self
                .capabilities
                .permission_modes
                .iter()
                .any(|allowed| allowed.id == pm)
        {
            return Box::pin(async {
                Err(SessionConfigApplyError::new(
                    ContractErrorCategory::InvalidRequest,
                ))
            });
        }
        if let Some(m) = model
            && let Ok(mut guard) = self.model.lock()
        {
            *guard = Some(m.to_owned());
        }
        if let Some(pm) = permission_mode
            && let Ok(mut guard) = self.permission_mode.lock()
        {
            *guard = Some(pm.to_owned());
        }
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        let active = self.active_turn.lock().ok().and_then(|guard| guard.clone());
        let tx = self.events_tx.clone();
        Box::pin(async move {
            if let Some(turn_state) = active {
                turn_state.cancelled.store(true, Ordering::Release);
                turn_state.emit_turn_finished_once(&tx, "cancelled").await;
            }
            Ok(())
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
        self.shutdown.store(true, Ordering::Release);
        if let Ok(guard) = self.active_turn.lock()
            && let Some(turn_state) = guard.as_ref()
        {
            turn_state.cancelled.store(true, Ordering::Release);
        }
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancelled_decision_commits_true_and_cancel_emits_single_turn_finished() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open probe session");

        // 1. 合法提交 HarnessPermissionDecision::Cancelled 必须回传 committed = true 且仅发射一次 TurnFinished。
        opened
            .handle
            .prompt(PROBE_TRIGGER_SUBAGENT_APPROVAL, &[])
            .await
            .expect("prompt");
        let mut turn_finished_count = 0usize;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .expect("recv event")
        {
            match ev {
                HarnessStreamEvent::PermissionRequested(req) => {
                    req.responder
                        .send(HarnessPermissionDecision::Cancelled)
                        .expect("send cancelled decision");
                    let committed = req.response_committed.await.expect("committed recv");
                    assert!(
                        committed,
                        "合法 Cancelled 拒批裁决必须回执 committed = true"
                    );
                }
                HarnessStreamEvent::PermissionCancelled { .. } => {
                    panic!("合法 Cancelled 裁决不得重复发送 PermissionCancelled");
                }
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    assert_eq!(stop_reason, "cancelled");
                    turn_finished_count += 1;
                    break;
                }
                _ => {}
            }
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(80), opened.events.recv())
                .await
                .is_err(),
            "Cancelled 裁决结束后不应有多余事件"
        );
        assert_eq!(turn_finished_count, 1);

        // 2. 并发 session_cancel 场景：cancel() 与 fail-close Cancelled 只发射严格一次 TurnFinished。
        opened
            .handle
            .prompt(PROBE_TRIGGER_SUBAGENT_APPROVAL, &[])
            .await
            .expect("prompt 2");
        let req2 = loop {
            if let HarnessStreamEvent::PermissionRequested(req) =
                tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
                    .await
                    .expect("recv")
                    .expect("open")
            {
                break req;
            }
        };
        let _ = req2.responder.send(HarnessPermissionDecision::Cancelled);
        opened.handle.cancel().await.expect("cancel");

        let mut finished2 = 0usize;
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(120), opened.events.recv()).await
        {
            if matches!(ev, HarnessStreamEvent::TurnFinished { .. }) {
                finished2 += 1;
            }
        }
        assert_eq!(finished2, 1, "cancel() 竞态下只允许发射 1 份 TurnFinished");
    }

    #[tokio::test]
    async fn probe_capabilities_and_config_validation() {
        let port = ProbeHarnessPort::new();
        let codex_caps = port.capabilities("codex").await;
        assert!(codex_caps.supports_steer);
        assert!(codex_caps.supports_fork);
        assert!(codex_caps.supports_revert);
        assert!(codex_caps.supports_review);
        assert!(codex_caps.supports_effort);

        let pi_caps = port.capabilities("pi").await;
        assert!(!pi_caps.supports_steer);
        assert!(!pi_caps.supports_fork);
        assert_eq!(
            port.fork_thread(
                HarnessLaunchSpec {
                    harness_id: "pi".to_owned(),
                    workspace_path: ".".to_owned(),
                    root_session_id: None,
                },
                "native-pi-1".to_owned(),
            )
            .await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );

        let opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");
        assert!(opened.session_capabilities.is_some());
        assert_eq!(opened.initial_model.as_deref(), Some("gpt-5.3-codex"));
        assert_eq!(
            opened.initial_permission_mode.as_deref(),
            Some("workspace-write")
        );

        assert_eq!(
            opened
                .handle
                .set_session_config(&SessionOptionPatch {
                    model: Some("invalid-model-xyz".to_owned()),
                    ..SessionOptionPatch::default()
                })
                .await,
            Err(SessionConfigApplyError::new(
                ContractErrorCategory::InvalidRequest
            ))
        );
        assert_eq!(
            opened
                .handle
                .set_session_config(&SessionOptionPatch {
                    permission_mode: Some("invalid-perm-xyz".to_owned()),
                    ..SessionOptionPatch::default()
                })
                .await,
            Err(SessionConfigApplyError::new(
                ContractErrorCategory::InvalidRequest
            ))
        );

        opened
            .handle
            .set_session_config(&SessionOptionPatch {
                model: Some("gpt-5.4-codex".to_owned()),
                permission_mode: Some("danger-full-access".to_owned()),
                ..SessionOptionPatch::default()
            })
            .await
            .expect("set_session_config");

        let pi_opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "pi".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open pi probe session");
        assert_eq!(
            pi_opened
                .handle
                .prompt_with_effort("hello", &[], Some("high"))
                .await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
    }

    #[tokio::test]
    async fn probe_six_boundary_flags_and_options_rejected() {
        let port = ProbeHarnessPort::new();
        let codex_caps = port.capabilities("codex").await;
        assert!(codex_caps.supports_interactive_approval);
        assert!(codex_caps.supports_elicitation);
        assert!(codex_caps.supports_native_resume);
        assert!(codex_caps.supports_external_sessions);
        assert!(codex_caps.supports_external_preview);
        assert!(codex_caps.supports_image_attachments);
        assert!(codex_caps.option_descriptors.is_empty());

        let pi_caps = port.capabilities("pi").await;
        assert!(pi_caps.supports_interactive_approval);
        assert!(pi_caps.supports_elicitation);
        assert!(!pi_caps.supports_native_resume);
        assert!(!pi_caps.supports_external_sessions);
        assert!(!pi_caps.supports_external_preview);
        assert!(!pi_caps.supports_image_attachments);
        assert!(pi_caps.option_descriptors.is_empty());

        let opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");
        assert_eq!(
            opened
                .handle
                .set_session_config(&SessionOptionPatch {
                    session_options: std::collections::BTreeMap::from([(
                        "undeclared_opt".to_owned(),
                        "1".to_owned()
                    )]),
                    ..SessionOptionPatch::default()
                })
                .await,
            Err(SessionConfigApplyError::unsupported())
        );
        assert_eq!(
            opened
                .handle
                .prompt_with_options(
                    "hi",
                    &[],
                    &TurnPromptOptions {
                        effort: None,
                        turn_options: std::collections::BTreeMap::from([(
                            "undeclared_turn".to_owned(),
                            "1".to_owned()
                        )]),
                    }
                )
                .await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
    }

    #[tokio::test]
    async fn probe_plan_and_elicitation_scenarios() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");

        // 1. PlanChecklist 剧本
        opened
            .handle
            .prompt(PROBE_TRIGGER_PLAN_CHECKLIST, &[])
            .await
            .expect("plan prompt");
        let mut plan_updates = 0usize;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .expect("recv plan event")
        {
            match ev {
                HarnessStreamEvent::PlanChecklist { .. } => plan_updates += 1,
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    assert_eq!(stop_reason, "end_turn");
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(plan_updates, 2);

        // 2. Elicitation 剧本
        opened
            .handle
            .prompt(PROBE_TRIGGER_ELICITATION, &[])
            .await
            .expect("elicit prompt");
        let mut saw_elicit_reply = false;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .expect("recv elicit event")
        {
            match ev {
                HarnessStreamEvent::ElicitationRequested(req) => {
                    assert_eq!(req.questions.len(), 2);
                    req.responder
                        .send(HarnessElicitationDecision::Submit {
                            answers: vec![auriga_protocol::ElicitationQuestionAnswerWire {
                                question_id: "q1".to_owned(),
                                selected_option_ids: vec!["opt_local".to_owned()],
                            }],
                            custom_note: Some("probe-note".to_owned()),
                        })
                        .expect("send elicit decision");
                    assert!(req.response_committed.await.expect("committed"));
                }
                HarnessStreamEvent::Delta { text_delta, .. } => {
                    if text_delta
                        .as_deref()
                        .is_some_and(|t| t.contains("probe-note"))
                    {
                        saw_elicit_reply = true;
                    }
                }
                HarnessStreamEvent::TurnFinished { .. } => break,
                _ => {}
            }
        }
        assert!(saw_elicit_reply);
    }

    #[tokio::test]
    async fn probe_steer_scenario() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");
        // Steer 剧本（TurnStarted -> steer -> 回显）
        opened
            .handle
            .prompt_with_effort(PROBE_TRIGGER_STEER, &[], Some("high"))
            .await
            .expect("steer prompt");
        let mut steer_turn_id = None;
        let mut saw_steered = false;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(3), opened.events.recv())
            .await
            .expect("recv steer event")
        {
            match ev {
                HarnessStreamEvent::TurnStarted { native_turn_id } => {
                    steer_turn_id = Some(native_turn_id.clone());
                    let accepted = opened
                        .handle
                        .steer("改用分片流读取", &[], &native_turn_id)
                        .await
                        .expect("steer ok");
                    assert_eq!(accepted, native_turn_id);
                }
                HarnessStreamEvent::Delta { text_delta, .. } => {
                    if text_delta
                        .as_deref()
                        .is_some_and(|t| t.contains("改用分片流读取"))
                    {
                        saw_steered = true;
                    }
                }
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    assert_eq!(stop_reason, "end_turn");
                    break;
                }
                _ => {}
            }
        }
        assert!(steer_turn_id.is_some());
        assert!(saw_steered);
    }

    #[tokio::test]
    async fn probe_elicitation_cancelled_decision() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");
        opened
            .handle
            .prompt(PROBE_TRIGGER_ELICITATION, &[])
            .await
            .expect("elicit prompt");

        let mut finished_reasons = Vec::new();
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), opened.events.recv())
            .await
            .expect("recv elicit cancel event")
        {
            match ev {
                HarnessStreamEvent::ElicitationRequested(req) => {
                    req.responder
                        .send(HarnessElicitationDecision::Cancelled)
                        .expect("send cancelled");
                    assert!(req.response_committed.await.expect("committed"));
                }
                HarnessStreamEvent::TurnFinished { stop_reason } => {
                    finished_reasons.push(stop_reason);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(finished_reasons, vec!["cancelled".to_owned()]);
    }

    #[tokio::test]
    async fn probe_elicitation_cancel_race_emits_single_turn_finished() {
        let port = ProbeHarnessPort::new();
        let mut opened = port
            .start_session(HarnessLaunchSpec {
                harness_id: "codex".to_owned(),
                workspace_path: ".".to_owned(),
                root_session_id: None,
            })
            .await
            .expect("open codex probe session");
        opened
            .handle
            .prompt(PROBE_TRIGGER_ELICITATION, &[])
            .await
            .expect("elicit prompt");

        let mut finished_count = 0usize;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(120), opened.events.recv()).await {
                Ok(Some(HarnessStreamEvent::ElicitationRequested(req))) => {
                    opened.handle.cancel().await.expect("cancel probe session");
                    let _ = req.responder.send(HarnessElicitationDecision::Cancelled);
                    let _ = req.response_committed.await;
                }
                Ok(Some(HarnessStreamEvent::TurnFinished { .. })) => {
                    finished_count += 1;
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => {
                    if finished_count > 0 {
                        break;
                    }
                }
            }
        }
        assert_eq!(
            finished_count, 1,
            "Elicitation 与 cancel() 并发竞态下严格只允许发射 1 次 TurnFinished"
        );
    }

    #[tokio::test]
    async fn probe_stubs_align_with_catalog_custom_args_remove_and_reload_env() {
        let port = ProbeHarnessPort::new();
        assert_eq!(
            port.native_lifecycle("codex").await,
            HarnessNativeLifecycle::SharedServer
        );
        assert_eq!(
            port.native_lifecycle("pi").await,
            HarnessNativeLifecycle::SessionProcess
        );

        let catalog = port.list_harness_catalog().await.expect("catalog");
        assert!(
            catalog
                .iter()
                .any(|e| e.harness_id == "codex" && e.integrated)
        );
        assert!(
            catalog
                .iter()
                .any(|e| e.harness_id == "agy" && !e.integrated)
        );

        let added = port
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: "claude-acp".to_owned(),
                enabled: true,
                custom_program: Some("/opt/claude-acp".to_owned()),
                default_permission_mode: None,
                display_name: Some("Claude ACP".to_owned()),
                custom_args: Some(vec!["--acp".to_owned()]),
                source: Some(HarnessIntegrationSource::DeclarativeAcp),
            })
            .await
            .expect("add declarative");
        assert_eq!(added.custom_args, vec!["--acp"]);
        assert_eq!(added.display_name.as_deref(), Some("Claude ACP"));
        assert_eq!(added.source, Some(HarnessIntegrationSource::DeclarativeAcp));
        assert!(added.removable);

        let reload = port
            .reload_env(HarnessReloadEnvParams { harness_id: None })
            .await
            .expect("reload_env");
        assert_eq!(reload.env_revision, 2);
        assert!(
            reload
                .reloaded_harness_ids
                .contains(&"claude-acp".to_owned())
        );

        let removed = port
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: "claude-acp".to_owned(),
            })
            .await
            .expect("remove");
        assert!(removed.removed);
        let codex_remove = port
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: "codex".to_owned(),
            })
            .await
            .expect("codex remove");
        assert!(!codex_remove.removed);

        let started = port
            .start_session_with_config(
                HarnessLaunchSpec {
                    harness_id: "codex".to_owned(),
                    workspace_path: ".".to_owned(),
                    root_session_id: None,
                },
                HarnessInitialSessionConfig {
                    model: Some("gpt-5.4-codex".to_owned()),
                    permission_mode: Some("danger-full-access".to_owned()),
                    ..HarnessInitialSessionConfig::default()
                },
            )
            .await
            .expect("start_session_with_config");
        assert!(started.initial_config_applied);
        assert_eq!(
            started.session.initial_model.as_deref(),
            Some("gpt-5.4-codex")
        );
    }
}
