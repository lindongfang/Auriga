#![forbid(unsafe_code)]

//! Auriga 通用 Harness 插件宿主引擎 crate（零具体品牌逻辑）。
//!
//! 边界纪律：
//! - 仅允许依赖 `auriga-plugin-spi` 与 `auriga-platform`；
//! - 严禁依赖 `auriga-protocol`、任何具体内置插件 crate、SQLite 或 HTTP 框架；
//! - 对所有注册插件（内置官方插件与外部子进程插件）统一套用 `GuardedPlugin` 契约守卫。

use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use auriga_platform::fs_guard::is_same_or_within_root;
use auriga_plugin_spi::{
    ApprovalMediation, ConfigFieldPatch, DriverCapabilities, DriverId, HarnessPlugin,
    IsolationLevel, NativeSessionSummary, OpenSessionSpec, PLUGIN_SPI_VERSION, PluginError,
    PluginManifest, PluginTrustTier, WorkspaceSecurityContext, WorkspaceTrustLevel,
};

/// 插件在宿主内的监督生命周期状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginLifecycleState {
    /// 已注册但尚未探测。
    Registered,
    /// 健康就绪。
    Ready,
    /// 单插件故障降级，绝不阻断节点或其他插件运行。
    Degraded(String),
    /// 已停止。
    Stopped,
}

/// 驱动注册错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    /// 插件声明的 SPI 版本与当前宿主不兼容。
    IncompatibleSpiVersion { expected: String, actual: String },
    /// 相同驱动标识已注册。
    DuplicateDriverId(DriverId),
    /// 内置或外部信任分级与驱动标识前缀不匹配。
    InvalidDriverIdNamespace {
        driver_id: DriverId,
        trust_tier: PluginTrustTier,
    },
}

/// 外部子进程插件准入清单与环境变量白名单约束骨架。
pub mod external {
    use super::*;

    /// 外部第三方子进程插件本地信任清单。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ExternalPluginSpec {
        /// 插件清单（必须以 `plugin.<namespace>.<name>` 命名且标记为 `UserTrusted`）。
        pub manifest: PluginManifest,
        /// 管理员核验通过的可执行文件 SHA-256 摘要。
        pub executable_sha256: String,
        /// 允许透传给外部子进程的最小环境变量白名单。
        pub env_allowlist: Vec<String>,
    }

    /// 按最小环境变量白名单过滤宿主环境，防止外部插件读取节点密钥或数据库路径。
    ///
    /// Windows 环境变量名大小写不敏感（常见混合大小写键如 `Path`、`SystemRoot`、`ComSpec`、`windir`），
    /// 此处采用 ASCII 大小写不敏感匹配并保留宿主原键名，避免静默丢失必需系统变量（F5 修复）。
    pub fn filter_allowed_env(
        host_env: &BTreeMap<String, String>,
        allowlist: &[String],
    ) -> BTreeMap<String, String> {
        let mut filtered = BTreeMap::new();
        for (env_key, env_value) in host_env {
            let allowed = allowlist
                .iter()
                .any(|allowed_key| env_key.eq_ignore_ascii_case(allowed_key));
            if allowed {
                filtered.insert(env_key.clone(), env_value.clone());
            }
        }
        filtered
    }
}

/// 检查安全提示是否包含真实可见文本（排除纯空白、控制字符与零宽/格式不可见字符，R4-F2 修复）。
fn has_visible_text(text: &str) -> bool {
    text.chars().any(|ch| {
        !ch.is_whitespace()
            && !ch.is_control()
            && !matches!(
                ch,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
            )
    })
}

/// 提取 panic 载荷中的可读错误消息，供宿主记录单插件降级原因（F3 修复）。
fn extract_panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(msg) = payload.downcast_ref::<&str>() {
        (*msg).to_string()
    } else if let Some(msg) = payload.downcast_ref::<String>() {
        msg.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

/// 统一契约守卫包装器：对内置插件与外部插件无差别强制执行安全、路径、配置与信任边界不变量。
#[derive(Clone)]
pub struct GuardedPlugin {
    inner: std::sync::Arc<dyn HarnessPlugin>,
    state: PluginLifecycleState,
}

impl GuardedPlugin {
    /// 构造受宿主守卫包裹的插件实例。
    fn new(inner: Box<dyn HarnessPlugin>) -> Self {
        Self {
            inner: inner.into(),
            state: PluginLifecycleState::Registered,
        }
    }

    pub fn direct(&self) -> Result<&dyn auriga_plugin_spi::direct::DirectDriver, PluginError> {
        if self.state != PluginLifecycleState::Ready {
            return Err(PluginError::Runtime("驱动尚未通过工作区探测".into()));
        }
        self.inner
            .direct()
            .ok_or_else(|| PluginError::Unsupported("驱动未提供直聊接口".into()))
    }

    /// 返回底层插件清单。
    pub fn manifest(&self) -> &PluginManifest {
        self.inner.manifest()
    }

    /// 返回当前生命周期状态。
    pub fn state(&self) -> &PluginLifecycleState {
        &self.state
    }

    fn mark_degraded(&mut self, err: PluginError) -> PluginError {
        self.state = PluginLifecycleState::Degraded(format!("{err:?}"));
        err
    }

    /// 探测插件真实能力并强制校验安全姿态、拓扑一致性与标识自洽不变式（F4 / F3 修复）。
    ///
    /// 无论底层探活返回错误、触发进程内 `panic!` 还是返回能力自洽性违规，
    /// 均强制将插件状态降级为 `Degraded`，绝不残留先前已失效的 `Ready` 状态，
    /// 也不允许单个插件故障击垮宿主节点。
    pub fn probe(
        &mut self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<DriverCapabilities, PluginError> {
        let driver_id_text = self.inner.manifest().driver_id.as_str().to_string();
        let probe_result = match catch_unwind(AssertUnwindSafe(|| self.inner.probe(workspace))) {
            Ok(result) => result,
            Err(payload) => {
                let msg = extract_panic_message(payload);
                return Err(self.mark_degraded(PluginError::Runtime(format!(
                    "plugin {driver_id_text} panicked during probe: {msg}"
                ))));
            }
        };
        let caps = match probe_result {
            Ok(caps) => caps,
            Err(err) => return Err(self.mark_degraded(err)),
        };

        let manifest = self.inner.manifest();
        if caps.driver_id != manifest.driver_id {
            return Err(self.mark_degraded(PluginError::InvalidCapability(
                "capability driver_id mismatch with manifest".to_string(),
            )));
        }
        if caps.runtime_topology != manifest.runtime_topology {
            return Err(self.mark_degraded(PluginError::InvalidCapability(
                "capability runtime_topology mismatch with manifest".to_string(),
            )));
        }

        let posture = &caps.core.security_posture;
        let has_meaningful_note = posture
            .security_notes
            .iter()
            .any(|note| has_visible_text(note));
        if posture.isolation_level == IsolationLevel::Unisolated && !has_meaningful_note {
            return Err(self.mark_degraded(PluginError::InvalidCapability(
                "unisolated driver must provide non-blank security_notes".to_string(),
            )));
        }
        if posture.approval_mediation == ApprovalMediation::Unsupported
            && caps.standard_slots.native_approvals
        {
            return Err(self.mark_degraded(PluginError::InvalidCapability(
                "driver with Unsupported approval_mediation cannot claim native_approvals slot"
                    .to_string(),
            )));
        }

        self.state = PluginLifecycleState::Ready;
        Ok(caps)
    }

    /// 列举原生会话并由宿主层二次按规范化 `cwd` 严格过滤，根治目录编码碰撞与 `..` 穿越（R3/F1）；
    /// 若插件已处于 `Degraded` 或 `Stopped` 状态则直接阻断执行（R4-F2 修复）。
    pub fn list_native_sessions(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        match &self.state {
            PluginLifecycleState::Degraded(reason) => {
                return Err(PluginError::Runtime(format!(
                    "plugin {} is degraded: {reason}",
                    self.inner.manifest().driver_id.as_str()
                )));
            }
            PluginLifecycleState::Stopped => {
                return Err(PluginError::Runtime(format!(
                    "plugin {} is stopped",
                    self.inner.manifest().driver_id.as_str()
                )));
            }
            PluginLifecycleState::Registered | PluginLifecycleState::Ready => {}
        }
        let driver_id_text = self.inner.manifest().driver_id.as_str().to_string();
        let raw_list = match catch_unwind(AssertUnwindSafe(|| {
            self.inner.list_native_sessions(workspace)
        })) {
            Ok(result) => result?,
            Err(payload) => {
                let msg = extract_panic_message(payload);
                return Err(PluginError::Runtime(format!(
                    "plugin {driver_id_text} panicked during list_native_sessions: {msg}"
                )));
            }
        };
        let filtered = raw_list
            .into_iter()
            .filter(|item| {
                workspace
                    .allowed_cwd_roots
                    .iter()
                    .any(|root| is_same_or_within_root(&item.normalized_cwd, root))
            })
            .collect();
        Ok(filtered)
    }

    /// 校验配置补丁中的 `Clear` 操作是否满足字段级 `clearable == true` 声明（F5）。
    pub fn validate_config_patch(
        caps: &DriverCapabilities,
        patch: &BTreeMap<String, ConfigFieldPatch>,
    ) -> Result<(), PluginError> {
        for (key, op) in patch {
            if matches!(op, ConfigFieldPatch::Clear) {
                let clearable = caps
                    .open_extensions
                    .config_schema
                    .iter()
                    .find(|field| field.key == *key)
                    .map(|field| field.clearable)
                    .unwrap_or(false);
                if !clearable {
                    return Err(PluginError::DisallowedClearPatch {
                        field_key: key.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// 强制对不信任工作区叠加安全开启策略（F4：禁用项目扩展并覆写全局默认会话目录）。
    pub fn enforce_open_session_spec(mut spec: OpenSessionSpec) -> OpenSessionSpec {
        if spec.workspace.trust_level == WorkspaceTrustLevel::Untrusted {
            spec.disable_project_extensions = true;
            spec.force_global_default_session_dir = true;
        }
        spec
    }

    /// 调用插件完成统一 Skill 意图到原生方言的最后一公里翻译。
    pub fn translate_skill_intent(&self, skill_name: &str) -> String {
        self.inner.translate_skill_intent(skill_name)
    }
}

/// 统一 Harness 插件宿主注册表，平等托管内置官方插件与外部第三方插件。
#[derive(Default)]
pub struct PluginHost {
    plugins: BTreeMap<DriverId, GuardedPlugin>,
}

impl PluginHost {
    /// 创建空插件宿主。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册任意遵循 `HarnessPlugin` SPI 的插件，校验 SPI 版本与标识命名空间规则。
    pub fn register(&mut self, plugin: Box<dyn HarnessPlugin>) -> Result<(), RegistryError> {
        let manifest = plugin.manifest().clone();
        if manifest.spi_version != PLUGIN_SPI_VERSION {
            return Err(RegistryError::IncompatibleSpiVersion {
                expected: PLUGIN_SPI_VERSION.to_string(),
                actual: manifest.spi_version,
            });
        }
        let namespace_valid = match manifest.trust_tier {
            PluginTrustTier::Builtin => manifest.driver_id.is_builtin(),
            PluginTrustTier::UserTrusted => manifest.driver_id.is_external_plugin(),
        };
        if !namespace_valid {
            return Err(RegistryError::InvalidDriverIdNamespace {
                driver_id: manifest.driver_id,
                trust_tier: manifest.trust_tier,
            });
        }
        if self.plugins.contains_key(&manifest.driver_id) {
            return Err(RegistryError::DuplicateDriverId(manifest.driver_id));
        }
        self.plugins
            .insert(manifest.driver_id, GuardedPlugin::new(plugin));
        Ok(())
    }

    /// 按驱动标识只读查询受守卫插件。
    pub fn get(&self, driver_id: &DriverId) -> Option<&GuardedPlugin> {
        self.plugins.get(driver_id)
    }

    /// 按驱动标识可变查询受守卫插件（用于探活与状态更新）。
    pub fn get_mut(&mut self, driver_id: &DriverId) -> Option<&mut GuardedPlugin> {
        self.plugins.get_mut(driver_id)
    }

    /// 返回按驱动标识有序排列的全部已注册插件清单。
    pub fn list_manifests(&self) -> Vec<&PluginManifest> {
        self.plugins.values().map(GuardedPlugin::manifest).collect()
    }

    /// 返回当前已注册插件总数。
    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    /// 返回宿主当前是否未注册任何插件。
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::external::filter_allowed_env;
    use super::*;
    use auriga_plugin_spi::{
        CapabilitySupport, ConfigApplyScope, ConfigFieldDescriptor, CoreCapabilities,
        OpenExtensions, PluginRuntimeTopology, SecurityPosture, StandardSlots,
    };

    struct FakePlugin {
        manifest: PluginManifest,
        reported_topology: PluginRuntimeTopology,
        isolation: IsolationLevel,
        notes: Vec<String>,
        claim_native_approvals: AtomicBool,
        claim_extension_ui: bool,
        sessions: Vec<NativeSessionSummary>,
    }

    impl HarnessPlugin for FakePlugin {
        fn manifest(&self) -> &PluginManifest {
            &self.manifest
        }

        fn probe(
            &self,
            _workspace: &WorkspaceSecurityContext,
        ) -> Result<DriverCapabilities, PluginError> {
            Ok(DriverCapabilities {
                driver_id: self.manifest.driver_id.clone(),
                display_name: self.manifest.display_name.clone(),
                runtime_topology: self.reported_topology,
                core: CoreCapabilities {
                    resume: CapabilitySupport::Supported,
                    fork: CapabilitySupport::Unsupported,
                    steer: CapabilitySupport::Supported,
                    follow_up: CapabilitySupport::Supported,
                    interrupt: CapabilitySupport::Supported,
                    native_history_watch: CapabilitySupport::Supported,
                    concurrent_multi_writer: CapabilitySupport::Unsupported,
                    security_posture: SecurityPosture {
                        isolation_level: self.isolation,
                        approval_mediation: ApprovalMediation::Unsupported,
                        security_notes: self.notes.clone(),
                    },
                },
                standard_slots: StandardSlots {
                    native_approvals: self.claim_native_approvals.load(Ordering::Relaxed),
                    extension_ui: self.claim_extension_ui,
                    ..StandardSlots::default()
                },
                open_extensions: OpenExtensions {
                    config_schema: vec![
                        ConfigFieldDescriptor {
                            key: "stickyField".to_string(),
                            clearable: false,
                            scope: ConfigApplyScope::SessionCreate,
                        },
                        ConfigFieldDescriptor {
                            key: "optionalField".to_string(),
                            clearable: true,
                            scope: ConfigApplyScope::NextTurn,
                        },
                    ],
                    actions: vec![],
                    features: BTreeMap::new(),
                },
            })
        }

        fn list_native_sessions(
            &self,
            _workspace: &WorkspaceSecurityContext,
        ) -> Result<Vec<NativeSessionSummary>, PluginError> {
            Ok(self.sessions.clone())
        }

        fn translate_skill_intent(&self, skill_name: &str) -> String {
            format!("/{skill_name}")
        }
    }

    fn sample_workspace(trust_level: WorkspaceTrustLevel) -> WorkspaceSecurityContext {
        WorkspaceSecurityContext {
            workspace_id: "ws-1".to_string(),
            canonical_cli_root: r"D:\Project\app\one".to_string(),
            allowed_cwd_roots: vec![r"D:\Project\app\one".to_string()],
            trust_level,
            worktree_id: None,
        }
    }

    #[test]
    fn host_guards_security_posture_cwd_traversal_clearable_untrusted_and_windows_env() {
        let driver_id = DriverId::parse("plugin.acme.fake").expect("合法外部插件标识");
        let plugin = FakePlugin {
            manifest: PluginManifest {
                driver_id: driver_id.clone(),
                display_name: "Fake External".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            reported_topology: PluginRuntimeTopology::NodeManagedSharedHost,
            isolation: IsolationLevel::Unisolated,
            notes: vec!["无沙箱提示".to_string()],
            claim_native_approvals: AtomicBool::new(false),
            claim_extension_ui: true,
            sessions: vec![
                NativeSessionSummary {
                    native_ref: "s-valid".to_string(),
                    normalized_cwd: r"D:\Project\app\.\one".to_string(),
                    title: "有效工作区会话".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-collision".to_string(),
                    normalized_cwd: r"D:\Project\app-one".to_string(),
                    title: "碰撞目录越界会话".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-traversal".to_string(),
                    normalized_cwd: r"D:\Project\app\one\..\..\..\Windows\System32".to_string(),
                    title: "父目录穿越越界会话".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-utf8-verbatim".to_string(),
                    normalized_cwd: r"\\?\中文".to_string(),
                    title: "R2-F1 非 ASCII 畸形 verbatim 路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-emoji-verbatim".to_string(),
                    normalized_cwd: r"\\?\a🔥".to_string(),
                    title: "R2-F1 Emoji 畸形 verbatim 路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-drive-relative".to_string(),
                    normalized_cwd: "D:".to_string(),
                    title: "R2-F2 盘符相对路径".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-cjk-space".to_string(),
                    normalized_cwd: "D:\\Project\\app\\one\u{3000}".to_string(),
                    title: "R3-F1 全角空格同级目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-nbsp".to_string(),
                    normalized_cwd: "D:\\Project\\app\\one\u{00A0}".to_string(),
                    title: "R3-F1 NBSP 同级目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-verbatim-space".to_string(),
                    normalized_cwd: "\\\\?\\D:\\Project\\app\\one ".to_string(),
                    title: "R3-F1 verbatim 尾空格目录".to_string(),
                },
                NativeSessionSummary {
                    native_ref: "s-newline".to_string(),
                    normalized_cwd: "\nD:\\Project\\app\\one\n".to_string(),
                    title: "R3-F1 换行包裹路径".to_string(),
                },
            ],
        };

        let mut host = PluginHost::new();
        host.register(Box::new(plugin)).expect("应成功注册外部插件");

        let ws = sample_workspace(WorkspaceTrustLevel::Trusted);
        let guarded = host.get_mut(&driver_id).expect("已注册插件应可查");
        let caps = guarded.probe(&ws).expect("合法安全姿态应通过探活");
        assert_eq!(*guarded.state(), PluginLifecycleState::Ready);

        // R3 + F1：宿主层同时拦阻目录编码碰撞与 `..` 父目录穿越，并兼容 `.` 路径
        let listed = guarded.list_native_sessions(&ws).expect("列会话成功");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].native_ref, "s-valid");

        // F5：禁止向 clearable=false 字段下发 Clear
        let mut bad_patch = BTreeMap::new();
        bad_patch.insert("stickyField".to_string(), ConfigFieldPatch::Clear);
        assert_eq!(
            GuardedPlugin::validate_config_patch(&caps, &bad_patch),
            Err(PluginError::DisallowedClearPatch {
                field_key: "stickyField".to_string()
            })
        );
        let mut ok_patch = BTreeMap::new();
        ok_patch.insert("optionalField".to_string(), ConfigFieldPatch::Clear);
        assert_eq!(
            GuardedPlugin::validate_config_patch(&caps, &ok_patch),
            Ok(())
        );

        // F4：不信任工作区强制收紧开启规格
        let enforced = GuardedPlugin::enforce_open_session_spec(OpenSessionSpec {
            workspace: sample_workspace(WorkspaceTrustLevel::Untrusted),
            native_session_ref: None,
            disable_project_extensions: false,
            force_global_default_session_dir: false,
        });
        assert!(enforced.disable_project_extensions);
        assert!(enforced.force_global_default_session_dir);

        // F5 回归：Windows 混合大小写环境变量名按大小写不敏感匹配白名单
        let mut host_env = BTreeMap::new();
        host_env.insert("Path".to_string(), r"C:\Windows\System32".to_string());
        host_env.insert("SystemRoot".to_string(), r"C:\Windows".to_string());
        host_env.insert(
            "ComSpec".to_string(),
            r"C:\Windows\System32\cmd.exe".to_string(),
        );
        host_env.insert("windir".to_string(), r"C:\Windows".to_string());
        host_env.insert("AURIGA_INTERNAL_KEY".to_string(), "redacted".to_string());
        let filtered = filter_allowed_env(
            &host_env,
            &[
                "PATH".to_string(),
                "SYSTEMROOT".to_string(),
                "COMSPEC".to_string(),
                "WINDIR".to_string(),
            ],
        );
        assert_eq!(filtered.len(), 4);
        assert!(filtered.contains_key("Path"));
        assert!(filtered.contains_key("SystemRoot"));
        assert!(filtered.contains_key("ComSpec"));
        assert!(filtered.contains_key("windir"));
        assert!(!filtered.contains_key("AURIGA_INTERNAL_KEY"));
    }

    #[test]
    fn guard_degrades_ready_plugin_on_invalid_reprobe_and_rejects_blank_notes_or_topology_mismatch()
    {
        let ws = sample_workspace(WorkspaceTrustLevel::Trusted);

        // 1. 空白 security_notes 必须拒收并转 Degraded
        let blank_id = DriverId::parse("plugin.acme.blank").expect("合法标识");
        let blank_plugin = FakePlugin {
            manifest: PluginManifest {
                driver_id: blank_id.clone(),
                display_name: "Blank Notes".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::PerSessionProcess,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            reported_topology: PluginRuntimeTopology::PerSessionProcess,
            isolation: IsolationLevel::Unisolated,
            notes: vec!["   \t  ".to_string()],
            claim_native_approvals: AtomicBool::new(false),
            claim_extension_ui: false,
            sessions: vec![],
        };
        let mut host = PluginHost::new();
        host.register(Box::new(blank_plugin)).expect("注册成功");
        let err = host
            .get_mut(&blank_id)
            .expect("存在")
            .probe(&ws)
            .expect_err("纯空白风险提示必须拦截");
        assert!(matches!(err, PluginError::InvalidCapability(_)));
        assert!(matches!(
            host.get(&blank_id).expect("存在").state(),
            PluginLifecycleState::Degraded(_)
        ));

        // 2. runtime_topology 与 manifest 不一致必须拦截并转 Degraded
        let topo_id = DriverId::parse("plugin.acme.spoof").expect("合法标识");
        let topo_plugin = FakePlugin {
            manifest: PluginManifest {
                driver_id: topo_id.clone(),
                display_name: "Spoof Topology".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::PerSessionProcess,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            reported_topology: PluginRuntimeTopology::ExternalSharedDaemon,
            isolation: IsolationLevel::Unisolated,
            notes: vec!["有提示".to_string()],
            claim_native_approvals: AtomicBool::new(false),
            claim_extension_ui: false,
            sessions: vec![],
        };
        host.register(Box::new(topo_plugin)).expect("注册成功");
        assert!(matches!(
            host.get_mut(&topo_id).expect("存在").probe(&ws),
            Err(PluginError::InvalidCapability(_))
        ));
        assert!(matches!(
            host.get(&topo_id).expect("存在").state(),
            PluginLifecycleState::Degraded(_)
        ));

        // 3. 已 Ready 插件二次探活违规时，必须立即从 Ready 降级为 Degraded（F4 回归）
        struct FlipPlugin {
            manifest: PluginManifest,
            flip: AtomicBool,
        }
        impl HarnessPlugin for FlipPlugin {
            fn manifest(&self) -> &PluginManifest {
                &self.manifest
            }
            fn probe(
                &self,
                _workspace: &WorkspaceSecurityContext,
            ) -> Result<DriverCapabilities, PluginError> {
                let invalid = self.flip.swap(true, Ordering::SeqCst);
                Ok(DriverCapabilities {
                    driver_id: self.manifest.driver_id.clone(),
                    display_name: self.manifest.display_name.clone(),
                    runtime_topology: self.manifest.runtime_topology,
                    core: CoreCapabilities {
                        resume: CapabilitySupport::Supported,
                        fork: CapabilitySupport::Unsupported,
                        steer: CapabilitySupport::Supported,
                        follow_up: CapabilitySupport::Supported,
                        interrupt: CapabilitySupport::Supported,
                        native_history_watch: CapabilitySupport::Unsupported,
                        concurrent_multi_writer: CapabilitySupport::Unsupported,
                        security_posture: SecurityPosture {
                            isolation_level: IsolationLevel::Unisolated,
                            approval_mediation: ApprovalMediation::Unsupported,
                            security_notes: vec!["明确风险".to_string()],
                        },
                    },
                    standard_slots: StandardSlots {
                        native_approvals: invalid,
                        extension_ui: true,
                        ..StandardSlots::default()
                    },
                    open_extensions: OpenExtensions::default(),
                })
            }
            fn list_native_sessions(
                &self,
                _workspace: &WorkspaceSecurityContext,
            ) -> Result<Vec<NativeSessionSummary>, PluginError> {
                Ok(vec![])
            }
            fn translate_skill_intent(&self, skill_name: &str) -> String {
                skill_name.to_string()
            }
        }

        let flip_id = DriverId::parse("plugin.acme.flip").expect("合法标识");
        let flip_plugin = FlipPlugin {
            manifest: PluginManifest {
                driver_id: flip_id.clone(),
                display_name: "Flip".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            flip: AtomicBool::new(false),
        };
        host.register(Box::new(flip_plugin)).expect("注册成功");
        let guarded = host.get_mut(&flip_id).expect("存在");
        assert!(guarded.probe(&ws).is_ok());
        assert_eq!(*guarded.state(), PluginLifecycleState::Ready);
        assert!(matches!(
            guarded.probe(&ws),
            Err(PluginError::InvalidCapability(_))
        ));
        assert!(matches!(guarded.state(), PluginLifecycleState::Degraded(_)));

        // R4-F2 回归：Degraded 插件必须阻断 list_native_sessions，且零宽/控制字符提示不得通过探活
        assert!(matches!(
            guarded.list_native_sessions(&ws),
            Err(PluginError::Runtime(_))
        ));

        let zwsp_id = DriverId::parse("plugin.acme.zwsp").expect("合法标识");
        let zwsp_plugin = FakePlugin {
            manifest: PluginManifest {
                driver_id: zwsp_id.clone(),
                display_name: "Invisible Notes".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::PerSessionProcess,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            reported_topology: PluginRuntimeTopology::PerSessionProcess,
            isolation: IsolationLevel::Unisolated,
            notes: vec!["\u{200B}\u{FEFF}".to_string(), "\x07\x00".to_string()],
            claim_native_approvals: AtomicBool::new(false),
            claim_extension_ui: false,
            sessions: vec![],
        };
        host.register(Box::new(zwsp_plugin)).expect("注册成功");
        assert!(matches!(
            host.get_mut(&zwsp_id).expect("存在").probe(&ws),
            Err(PluginError::InvalidCapability(_))
        ));
        assert!(matches!(
            host.get(&zwsp_id).expect("存在").state(),
            PluginLifecycleState::Degraded(_)
        ));

        // 审查 F3 回归：进程内插件在探活或列会话时发生 panic! 必须被宿主隔离；
        // 已 Ready 插件二次探活 panic 后必须立即降级为 Degraded 并阻断后续 list_native_sessions
        struct PanickingPlugin {
            manifest: PluginManifest,
            panic_on_probe: AtomicBool,
            panic_on_list: AtomicBool,
        }
        impl HarnessPlugin for PanickingPlugin {
            fn manifest(&self) -> &PluginManifest {
                &self.manifest
            }
            fn probe(
                &self,
                _workspace: &WorkspaceSecurityContext,
            ) -> Result<DriverCapabilities, PluginError> {
                if self.panic_on_probe.swap(true, Ordering::SeqCst) {
                    panic!("simulated probe crash");
                }
                Ok(DriverCapabilities {
                    driver_id: self.manifest.driver_id.clone(),
                    display_name: self.manifest.display_name.clone(),
                    runtime_topology: self.manifest.runtime_topology,
                    core: CoreCapabilities {
                        resume: CapabilitySupport::Supported,
                        fork: CapabilitySupport::Unsupported,
                        steer: CapabilitySupport::Supported,
                        follow_up: CapabilitySupport::Supported,
                        interrupt: CapabilitySupport::Supported,
                        native_history_watch: CapabilitySupport::Unsupported,
                        concurrent_multi_writer: CapabilitySupport::Unsupported,
                        security_posture: SecurityPosture {
                            isolation_level: IsolationLevel::ProcessPolicyGate,
                            approval_mediation: ApprovalMediation::NativeCallback,
                            security_notes: vec!["隔离测试".to_string()],
                        },
                    },
                    standard_slots: StandardSlots::default(),
                    open_extensions: OpenExtensions::default(),
                })
            }
            fn list_native_sessions(
                &self,
                _workspace: &WorkspaceSecurityContext,
            ) -> Result<Vec<NativeSessionSummary>, PluginError> {
                if self.panic_on_list.load(Ordering::SeqCst) {
                    panic!("simulated list crash");
                }
                Ok(vec![])
            }
            fn translate_skill_intent(&self, skill_name: &str) -> String {
                skill_name.to_string()
            }
        }

        let panic_id = DriverId::parse("plugin.acme.panic").expect("合法标识");
        let panic_plugin = PanickingPlugin {
            manifest: PluginManifest {
                driver_id: panic_id.clone(),
                display_name: "Panicking".to_string(),
                plugin_version: "0.1.0".to_string(),
                spi_version: PLUGIN_SPI_VERSION.to_string(),
                runtime_topology: PluginRuntimeTopology::NodeManagedSharedHost,
                trust_tier: PluginTrustTier::UserTrusted,
            },
            panic_on_probe: AtomicBool::new(false),
            panic_on_list: AtomicBool::new(true),
        };
        host.register(Box::new(panic_plugin)).expect("注册成功");
        let panic_guarded = host.get_mut(&panic_id).expect("存在");
        assert!(panic_guarded.probe(&ws).is_ok());
        assert_eq!(*panic_guarded.state(), PluginLifecycleState::Ready);

        // 列会话 panic 被隔离为 Err(Runtime) 不逃逸宿主
        let list_err = panic_guarded
            .list_native_sessions(&ws)
            .expect_err("list panic 必须转为错误而不逃逸");
        assert!(matches!(list_err, PluginError::Runtime(ref msg) if msg.contains("panicked")));

        // 二次探活 panic 被隔离，状态立即从 Ready 降级为 Degraded，并阻断后续 list_native_sessions
        let probe_err = panic_guarded
            .probe(&ws)
            .expect_err("probe panic 必须被捕获并降级");
        assert!(
            matches!(probe_err, PluginError::Runtime(ref msg) if msg.contains("simulated probe crash"))
        );
        assert!(matches!(
            panic_guarded.state(),
            PluginLifecycleState::Degraded(reason) if reason.contains("simulated probe crash")
        ));
        let blocked_err = panic_guarded
            .list_native_sessions(&ws)
            .expect_err("降级后必须阻断后续会话查询");
        assert!(matches!(blocked_err, PluginError::Runtime(ref msg) if msg.contains("degraded")));
    }
}
