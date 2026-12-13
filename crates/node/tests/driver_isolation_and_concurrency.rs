//! #494 / #506 验证插件登记、跨轨前缀隔离、别名缓存及有界并发能力探测。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use auriga_control_plane::ports::harness::{
    BoxFuture, HarnessConnectionHealth, HarnessLaunchSpec, HarnessPort,
};
use auriga_node::test_support::harness_adapter::descriptor::{
    GenericAcpDescriptor, HarnessDescriptor,
};
use auriga_node::test_support::harness_adapter::drivers::acp::AcpBackend;
use auriga_node::test_support::harness_adapter::drivers::codex::{
    CodexDriverPlugin, resolve_codex_native_command,
};
use auriga_node::test_support::harness_adapter::spi::{
    DriverRuntimeConfig, DriverTrack, HarnessDriverBackend, HarnessDriverPlugin, StaticDriverPlugin,
};
use auriga_node::test_support::harness_adapter::{
    DriverPluginRegistry, HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
    RegistrationError,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{
    ContractErrorCategory, DriverTrackWire, HarnessConfigUpdateParams, HarnessIntegrationSource,
};
use tokio::sync::{Barrier, mpsc};
use tokio_util::sync::CancellationToken;

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn find_mock_codex_exe() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(SystemTime, PathBuf)> = None;

    for entry in std::fs::read_dir(deps_dir)
        .expect("read deps_dir")
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("mock_codex_app_server-") {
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

    best.map(|(_, p)| p)
        .expect("未在 target deps 找到 mock_codex_app_server 可执行文件")
}

struct DummySessionHandle;

impl auriga_harness_api::HarnessSessionHandle for DummySessionHandle {
    fn prompt(
        &self,
        _: &str,
        _: &[String],
    ) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
        Box::pin(async { Ok(()) })
    }

    fn cancel(&self) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
        Box::pin(async { Ok(()) })
    }

    fn shutdown(&self) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
        Box::pin(async { Ok(()) })
    }
}

struct CountingNativeBackend {
    resume: AtomicUsize,
    preview: AtomicUsize,
    delete: AtomicUsize,
    fork: AtomicUsize,
    revert: AtomicUsize,
}

impl CountingNativeBackend {
    const fn new() -> Self {
        Self {
            resume: AtomicUsize::new(0),
            preview: AtomicUsize::new(0),
            delete: AtomicUsize::new(0),
            fork: AtomicUsize::new(0),
            revert: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> [usize; 5] {
        [
            self.resume.load(Ordering::Relaxed),
            self.preview.load(Ordering::Relaxed),
            self.delete.load(Ordering::Relaxed),
            self.fork.load(Ordering::Relaxed),
            self.revert.load(Ordering::Relaxed),
        ]
    }
}

impl HarnessDriverBackend for CountingNativeBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn start_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn resume_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        self.resume.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            let (_tx, rx) = mpsc::channel(1);
            Ok(auriga_harness_api::OpenedHarnessSession {
                native_session_id: Some(native_session_id),
                handle: Arc::new(DummySessionHandle),
                events: rx,
                session_capabilities: None,
                initial_model: None,
                initial_permission_mode: None,
                initial_session_options: std::collections::BTreeMap::new(),
            })
        })
    }

    fn list_external_sessions(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _cursor: Option<String>,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalSessionPage,
            auriga_harness_api::DriverError,
        >,
    > {
        Box::pin(async {
            Ok(auriga_harness_runtime::external::ExternalSessionPage {
                sessions: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn preview_external_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalPreviewResult,
            auriga_harness_api::DriverError,
        >,
    > {
        self.preview.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(auriga_harness_runtime::external::ExternalPreviewResult::default()) })
    }

    fn delete_native_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, auriga_harness_api::DriverError>> {
        self.delete.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(true) })
    }

    fn fork_thread(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        source_native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<String, auriga_harness_api::DriverError>> {
        self.fork.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move { Ok(format!("{source_native_session_id}-forked")) })
    }

    fn revert_thread(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _before_native_turn_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<(), auriga_harness_api::DriverError>> {
        self.revert.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(()) })
    }
}

fn register_counting_native_plugin(
    adapter: &HostHarnessAdapter,
    harness_id: &str,
    prefix: Option<&'static str>,
) -> Arc<CountingNativeBackend> {
    let backend = Arc::new(CountingNativeBackend::new());
    adapter
        .register_plugin(counting_plugin(harness_id, prefix, &backend))
        .expect("unique native registration");
    backend
}

fn counting_plugin(
    harness_id: &str,
    prefix: Option<&'static str>,
    backend: &Arc<CountingNativeBackend>,
) -> Arc<dyn HarnessDriverPlugin> {
    Arc::new(
        StaticDriverPlugin::new(
            Arc::new(NativeFixtureDescriptor(harness_id.to_owned())),
            Arc::clone(backend) as Arc<dyn HarnessDriverBackend>,
        )
        .with_native_session_prefix(prefix),
    )
}

struct NativeFixtureDescriptor(String);

impl HarnessDescriptor for NativeFixtureDescriptor {
    fn harness_id(&self) -> &str {
        &self.0
    }

    fn driver_track(&self) -> DriverTrack {
        DriverTrack::Native
    }
}

struct IsolatedCodexPlugin(Arc<CodexDriverPlugin>);

impl HarnessDriverPlugin for IsolatedCodexPlugin {
    fn harness_id(&self) -> &str {
        self.0.harness_id()
    }

    fn descriptor(&self) -> &dyn HarnessDescriptor {
        self.0.descriptor()
    }

    fn backend(&self) -> Arc<dyn HarnessDriverBackend> {
        self.0.backend()
    }

    fn native_session_prefix(&self) -> Option<&'static str> {
        Some("isolated-probe:")
    }
}

async fn assert_all_five_entry_points_blocked(
    adapter: &HostHarnessAdapter,
    harness_id: &str,
    foreign_id: &str,
) {
    let spec = || HarnessLaunchSpec {
        harness_id: harness_id.to_owned(),
        workspace_path: ".".to_owned(),
        root_session_id: Some("root-iso".to_owned()),
    };
    assert_eq!(
        adapter
            .resume_session(spec(), foreign_id.to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported),
        "resume_session 应拦截 {harness_id} <- {foreign_id}"
    );
    assert_eq!(
        adapter
            .preview_external_session(spec(), foreign_id.to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported),
        "preview_external_session 应拦截 {harness_id} <- {foreign_id}"
    );
    assert_eq!(
        adapter
            .delete_native_session(spec(), foreign_id.to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported),
        "delete_native_session 应拦截 {harness_id} <- {foreign_id}"
    );
    assert_eq!(
        adapter
            .fork_thread(spec(), foreign_id.to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported),
        "fork_thread 应拦截 {harness_id} <- {foreign_id}"
    );
    assert_eq!(
        adapter
            .revert_thread(spec(), foreign_id.to_owned(), "turn-1".to_owned())
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported),
        "revert_thread 应拦截 {harness_id} <- {foreign_id}"
    );
}

async fn assert_all_five_entry_points_forwarded(
    adapter: &HostHarnessAdapter,
    harness_id: &str,
    native_id: &str,
) {
    let spec = || HarnessLaunchSpec {
        harness_id: harness_id.to_owned(),
        workspace_path: ".".to_owned(),
        root_session_id: Some("root-ok".to_owned()),
    };
    adapter
        .resume_session(spec(), native_id.to_owned())
        .await
        .expect("resume_session should succeed");
    adapter
        .preview_external_session(spec(), native_id.to_owned())
        .await
        .expect("preview_external_session should succeed");
    adapter
        .delete_native_session(spec(), native_id.to_owned())
        .await
        .expect("delete_native_session should succeed");
    adapter
        .fork_thread(spec(), native_id.to_owned())
        .await
        .expect("fork_thread should succeed");
    adapter
        .revert_thread(spec(), native_id.to_owned(), "turn-1".to_owned())
        .await
        .expect("revert_thread should succeed");
}

fn builtin_adapter(timeout: Duration) -> HostHarnessAdapter {
    HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        timeout,
    )
    .expect("valid builtin catalog")
}

#[tokio::test]
async fn public_registration_cannot_replace_builtins_or_aliases() {
    let mut registry = DriverPluginRegistry::new().expect("reserve builtin ACP names");
    let rejected = Arc::new(CountingNativeBackend::new());
    assert_eq!(
        registry.register(counting_plugin(" agy ", None, &rejected)),
        Err(RegistrationError::BuiltinIdConflict)
    );
    assert!(registry.plugin_ids().is_empty());

    let adapter = builtin_adapter(Duration::from_secs(5));
    let owner = register_counting_native_plugin(&adapter, "owner", Some("owner:"));
    adapter
        .register_alias("owner-alias", "owner")
        .expect("alias");
    let before = adapter.catalog_harness_ids();

    for (id, error) in [
        (" ", RegistrationError::EmptyId),
        (" pi ", RegistrationError::BuiltinIdConflict),
        ("codex", RegistrationError::DuplicateId),
        ("owner", RegistrationError::DuplicateId),
        ("owner-alias", RegistrationError::AliasConflict),
    ] {
        assert_eq!(
            adapter.register_plugin(counting_plugin(id, Some("unused:"), &rejected)),
            Err(error)
        );
        assert_eq!(
            adapter.register_native_backend(
                id,
                Arc::clone(&rejected) as Arc<dyn HarnessDriverBackend>
            ),
            Err(error)
        );
        assert_eq!(adapter.catalog_harness_ids(), before);
    }
    let rejected_descriptor = Arc::new(GenericAcpDescriptor::new("retry"));
    assert_eq!(
        adapter.register_plugin(Arc::new(
            StaticDriverPlugin::new(rejected_descriptor.clone(), rejected.clone())
                .with_native_session_prefix(Some("unused:")),
        )),
        Err(RegistrationError::DescriptorTrackMismatch),
    );
    let acp = Arc::new(AcpBackend::new(adapter.shared_commands()));
    assert_eq!(
        adapter.register_plugin(Arc::new(
            StaticDriverPlugin::new(rejected_descriptor, acp)
                .with_native_session_prefix(Some("unused:")),
        )),
        Err(RegistrationError::UnsupportedDriverTrack),
    );
    assert_eq!(
        adapter.register_alias("pi", "owner"),
        Err(RegistrationError::BuiltinIdConflict)
    );
    assert_eq!(
        adapter.register_alias("codex", "owner"),
        Err(RegistrationError::AliasConflict)
    );
    assert_eq!(
        adapter.register_alias("owner-alias", "codex"),
        Err(RegistrationError::AliasConflict)
    );
    assert_eq!(adapter.catalog_harness_ids(), before);
    let retry = register_counting_native_plugin(&adapter, "retry", Some("unused:"));
    assert_all_five_entry_points_forwarded(&adapter, "owner", "owner:one").await;
    assert_all_five_entry_points_forwarded(&adapter, "owner-alias", "owner:two").await;
    assert_all_five_entry_points_forwarded(&adapter, "retry", "unused:three").await;
    assert_eq!(owner.calls(), [2; 5]);
    assert_eq!(retry.calls(), [1; 5]);
    assert_eq!(rejected.calls(), [0; 5]);
    adapter.shutdown().await;
}

#[tokio::test]
async fn cross_native_plugin_longest_prefix_isolation_blocks_all_entry_points() {
    for longer_first in [false, true] {
        verify_longest_prefix_isolation(longer_first).await;
    }
}

async fn verify_longest_prefix_isolation(longer_first: bool) {
    let adapter = builtin_adapter(Duration::from_secs(5));
    let short = || register_counting_native_plugin(&adapter, "foo", Some("foo:"));
    let long = || register_counting_native_plugin(&adapter, "foo-sub", Some("foo:ext:"));
    let (foo_backend, foo_sub_backend) = if longer_first {
        let sub = long();
        (short(), sub)
    } else {
        (short(), long())
    };
    adapter
        .register_alias("sub-alias", "foo-sub")
        .expect("alias");
    let foo_ext_backend = register_counting_native_plugin(&adapter, "foo-ext", Some("foo-ext:"));
    let pi_native_backend = register_counting_native_plugin(&adapter, "pi-native", Some("pi:"));
    let plain_native_backend = register_counting_native_plugin(&adapter, "plain-native", None);
    let rejected = Arc::new(CountingNativeBackend::new());
    let before = adapter.catalog_harness_ids();
    for backend in [&foo_sub_backend, &rejected] {
        assert_eq!(
            adapter.register_plugin(counting_plugin("colliding", Some(" foo:ext: "), backend)),
            Err(RegistrationError::PrefixConflict)
        );
        assert_eq!(adapter.catalog_harness_ids(), before);
    }

    // 1) 跨原生插件前缀（包含子串前缀 foo: vs foo-ext: 与严格包含 foo: vs foo:ext: 及 pi: vs pi-rpc:）全部拦截。
    for bad in [
        "foo-ext:t1",
        "foo:ext:t2",
        "pi:t3",
        "pi-rpc:t4",
        "claude-stream:t5",
        "auriga-native:t6",
        "acp:t7",
        "  foo-ext:padded  ",
    ] {
        assert_all_five_entry_points_blocked(&adapter, "foo", bad).await;
    }
    assert_eq!(foo_backend.calls(), [0; 5]);

    for bad in ["foo:t1", "foo:ext:t2", "acp:t3", "claude-stream:t4"] {
        assert_all_five_entry_points_blocked(&adapter, "foo-ext", bad).await;
    }
    assert_eq!(foo_ext_backend.calls(), [0; 5]);

    for bad in ["foo:t1", "foo-ext:t2", "acp:t3", "pi-rpc:t4"] {
        assert_all_five_entry_points_blocked(&adapter, "foo-sub", bad).await;
        assert_all_five_entry_points_blocked(&adapter, "sub-alias", bad).await;
    }
    assert_eq!(foo_sub_backend.calls(), [0; 5]);

    for bad in ["pi-rpc:t1", "foo:t2", "acp:t3"] {
        assert_all_five_entry_points_blocked(&adapter, "pi-native", bad).await;
    }
    assert_eq!(pi_native_backend.calls(), [0; 5]);

    for bad in ["foo:t1", "foo-ext:t2", "claude-stream:t3", "acp:t4"] {
        assert_all_five_entry_points_blocked(&adapter, "plain-native", bad).await;
    }
    assert_eq!(plain_native_backend.calls(), [0; 5]);

    verify_acp_route_isolation(&adapter).await;

    // 2) 各原生插件自身前缀与无已知前缀裸原生 ID 正常放行到达后端。
    assert_all_five_entry_points_forwarded(&adapter, "foo", "foo:own-1").await;
    assert_eq!(foo_backend.calls(), [1; 5]);

    assert_all_five_entry_points_forwarded(&adapter, "foo-ext", "foo-ext:own-2").await;
    assert_eq!(foo_ext_backend.calls(), [1; 5]);

    assert_all_five_entry_points_forwarded(&adapter, "foo-sub", "foo:ext:own-3").await;
    assert_eq!(foo_sub_backend.calls(), [1; 5]);
    assert_all_five_entry_points_forwarded(&adapter, "sub-alias", "foo:ext:own-3").await;
    assert_eq!(foo_sub_backend.calls(), [2; 5]);

    assert_all_five_entry_points_forwarded(&adapter, "pi-native", "pi:own-4").await;
    assert_eq!(pi_native_backend.calls(), [1; 5]);

    assert_all_five_entry_points_forwarded(&adapter, "plain-native", "raw-native-999").await;
    assert_eq!(plain_native_backend.calls(), [1; 5]);

    assert_eq!(rejected.calls(), [0; 5]);
    adapter.shutdown().await;
}

async fn verify_acp_route_isolation(adapter: &HostHarnessAdapter) {
    // 用可用的 ACP 对端做正对照，防止缺少可执行文件也返回 CapabilityUnsupported 导致误判。
    let tmp = TempTestDir::new("acp-route");
    let pid_log = tmp.path().join("acp-pids.log");
    adapter.set_command(
        "agy",
        HarnessCommandSpec {
            program: find_mock_acp_exe_local(),
            args: vec!["acp".into()],
            env_overrides: BTreeMap::from([(
                "AURIGA_MOCK_PID_LOG".to_owned(),
                pid_log.to_string_lossy().into_owned(),
            )]),
            ..HarnessCommandSpec::default()
        },
    );
    for bad in [
        "foo:t1",
        "foo-ext:t2",
        "foo:ext:t3",
        "pi:t4",
        "auriga-native:t5",
        "pi-rpc:t6",
        "claude-stream:t7",
    ] {
        assert_all_five_entry_points_blocked(adapter, "agy", bad).await;
    }
    assert!(!pid_log.exists(), "错轨请求不应拉起标准 ACP");
    let session = adapter
        .resume_session(
            HarnessLaunchSpec {
                harness_id: "agy".to_owned(),
                workspace_path: tmp.path().to_string_lossy().into_owned(),
                root_session_id: Some("root-acp".to_owned()),
            },
            "acp:valid".to_owned(),
        )
        .await
        .expect("resume on the ACP track");
    session.handle.shutdown().await.expect("stop ACP");
    assert_eq!(
        std::fs::read_to_string(pid_log)
            .expect("acp pid log")
            .lines()
            .count(),
        1
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn codex_alias_and_isolated_instances_refresh_bump_and_singleflight_end_to_end() {
    let tmp = TempTestDir::new("codex-alias-e2e");
    let alias_models_path = tmp.path().join("alias-models.json");
    let isolated_models_path = tmp.path().join("isolated-models.json");
    let meta_log_path = tmp.path().join("isolated-meta.log");
    let alias_meta_path = tmp.path().join("alias-meta.log");

    std::fs::write(
        &alias_models_path,
        serde_json::to_string(&serde_json::json!([{
            "id": "codex-alias-model",
            "model": "codex-alias-model",
            "isDefault": true,
            "supportedReasoningEfforts": [{ "reasoningEffort": "medium" }]
        }]))
        .expect("serialize alias models"),
    )
    .expect("write alias models");
    std::fs::write(
        &isolated_models_path,
        serde_json::to_string(&serde_json::json!([{
            "id": "codex-isolated-model",
            "model": "codex-isolated-model",
            "isDefault": true,
            "supportedReasoningEfforts": [{ "reasoningEffort": "high" }]
        }]))
        .expect("serialize isolated models"),
    )
    .expect("write isolated models");

    let mock_exe = find_mock_codex_exe();
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    let adapter = Arc::new(
        HostHarnessAdapter::with_env_and_timeout(
            ManagedProcessRegistry::new(),
            HarnessRegistryConfig::new(),
            empty_env.clone(),
            Duration::from_secs(5),
        )
        .expect("valid builtin catalog"),
    );

    // 1) 仅配置别名的命令，沿用内置主插件与同一守护后端。
    adapter
        .register_alias("codex-alias", "codex")
        .expect("bind alias");

    let mut alias_env = BTreeMap::new();
    alias_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    alias_env.insert("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned());
    alias_env.insert(
        "AURIGA_MOCK_CODEX_META_LOG".to_owned(),
        alias_meta_path.to_string_lossy().into_owned(),
    );
    alias_env.insert(
        "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
        alias_models_path.to_string_lossy().into_owned(),
    );
    adapter.set_command(
        "codex-alias",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: Vec::new(),
            env_overrides: alias_env.clone(),
            ..HarnessCommandSpec::default()
        },
    );
    adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: "codex-alias".to_owned(),
            enabled: true,
            custom_program: None,
            default_permission_mode: None,
            display_name: None,
            custom_args: None,
            source: Some(HarnessIntegrationSource::BuiltinPlugin),
        })
        .await
        .expect("enable codex-alias");

    // 2) 独立 Codex 插件不能共用原生前缀。仅在此探测夹具中以独立前缀复用其后端。
    let isolated_plugin = Arc::new(CodexDriverPlugin::with_harness_id(
        adapter.shared_commands(),
        "codex-isolated",
    ));
    let probe = IsolatedCodexPlugin(Arc::clone(&isolated_plugin));
    let before = adapter.catalog_harness_ids();
    assert_eq!(
        adapter.register_plugin(isolated_plugin),
        Err(RegistrationError::PrefixConflict)
    );
    assert_eq!(adapter.catalog_harness_ids(), before);
    adapter
        .register_plugin(Arc::new(probe))
        .expect("isolated probe");

    let mut isolated_env = BTreeMap::new();
    isolated_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    isolated_env.insert("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned());
    isolated_env.insert(
        "AURIGA_MOCK_CODEX_MODELS_FILE".to_owned(),
        isolated_models_path.to_string_lossy().into_owned(),
    );
    isolated_env.insert(
        "AURIGA_MOCK_CODEX_META_LOG".to_owned(),
        meta_log_path.to_string_lossy().into_owned(),
    );
    adapter.set_command(
        "codex-isolated",
        HarnessCommandSpec {
            program: mock_exe.clone(),
            args: Vec::new(),
            env_overrides: isolated_env,
            ..HarnessCommandSpec::default()
        },
    );
    adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: "codex-isolated".to_owned(),
            enabled: true,
            custom_program: None,
            default_permission_mode: None,
            display_name: None,
            custom_args: None,
            source: Some(HarnessIntegrationSource::BuiltinPlugin),
        })
        .await
        .expect("enable codex-isolated");

    // 3) 校验 resolve_codex_native_command 按动态 harness_id 解析且未配置 ID 不回退。
    {
        let cmd_guard = adapter.shared_commands();
        let reg = cmd_guard.read().expect("read commands");
        assert_eq!(
            resolve_codex_native_command(&reg, "codex-alias", &empty_env)
                .expect("resolve alias")
                .program,
            mock_exe
        );
        assert_eq!(
            resolve_codex_native_command(&reg, "codex", &empty_env),
            None
        );
    }

    // 4) 并发探测时两个后端各拉起一次守护进程，别名与主插件共享发现结果。
    let (items_a, items_b) = tokio::join!(
        adapter.snapshot_runtime_configs(),
        adapter.snapshot_runtime_configs(),
    );
    for items in [
        items_a.expect("first config snapshot"),
        items_b.expect("second config snapshot"),
    ] {
        let alias_item = items
            .iter()
            .find(|item| item.harness_id == "codex-alias")
            .expect("codex-alias item");
        assert_eq!(
            alias_item.capabilities.driver_track,
            DriverTrackWire::Native
        );
        assert_eq!(
            alias_item.capabilities.models,
            vec!["codex-alias-model".to_owned()]
        );

        let isolated_item = items
            .iter()
            .find(|item| item.harness_id == "codex-isolated")
            .expect("codex-isolated item");
        assert_eq!(
            isolated_item.capabilities.driver_track,
            DriverTrackWire::Native
        );
        assert_eq!(
            isolated_item.capabilities.models,
            vec!["codex-isolated-model".to_owned()]
        );
    }

    assert_eq!(
        adapter.capabilities("codex").await.models,
        vec!["codex-alias-model".to_owned()]
    );
    for path in [alias_meta_path, meta_log_path] {
        let meta = std::fs::read_to_string(&path).expect("read meta log");
        assert_eq!(
            meta.lines().filter(|line| line.starts_with("PID=")).count(),
            1,
            "{path:?}"
        );
    }

    // 5) 别名换代同步清空主插件的缓存，不得影响独立实例。
    adapter.set_command(
        "codex-alias",
        HarnessCommandSpec {
            program: mock_exe,
            args: Vec::new(),
            env_overrides: alias_env,
            ..HarnessCommandSpec::default()
        },
    );
    let alias_caps_after_bump = adapter.capabilities("codex-alias").await;
    assert!(
        alias_caps_after_bump.models.is_empty(),
        "set_command 触发 bump_harness_generation 后应清空 codex-alias 的模型发现缓存"
    );
    assert!(adapter.capabilities("codex").await.models.is_empty());
    let isolated_caps_after_alias_bump = adapter.capabilities("codex-isolated").await;
    assert_eq!(
        isolated_caps_after_alias_bump.models,
        vec!["codex-isolated-model".to_owned()],
        "codex-alias 换代不得串台清空独立实例 codex-isolated 的模型发现缓存"
    );

    adapter.shutdown().await;
}

struct SlowProbeMetrics {
    barrier_tickets: AtomicUsize,
    barrier: Arc<Barrier>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    started: AtomicUsize,
    hang_mode: bool,
    cancel_on_fourth: Option<CancellationToken>,
}

impl SlowProbeMetrics {
    fn new(hang_mode: bool, cancel_on_fourth: Option<CancellationToken>) -> Self {
        Self {
            barrier_tickets: AtomicUsize::new(0),
            barrier: Arc::new(Barrier::new(4)),
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            started: AtomicUsize::new(0),
            hang_mode,
            cancel_on_fourth,
        }
    }

    fn reset(&self) {
        self.barrier_tickets.store(0, Ordering::Release);
        self.active.store(0, Ordering::Release);
        self.max_active.store(0, Ordering::Release);
        self.started.store(0, Ordering::Release);
    }

    async fn enter_probe(&self, delay_ms: u64) {
        struct ActiveGuard<'a>(&'a AtomicUsize);
        impl Drop for ActiveGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::AcqRel);
            }
        }

        self.started.fetch_add(1, Ordering::AcqRel);
        let cur = self.active.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self
            .max_active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |prev| {
                (cur > prev).then_some(cur)
            });
        let _guard = ActiveGuard(&self.active);

        let ticket = self.barrier_tickets.fetch_add(1, Ordering::AcqRel);
        if ticket < 4 {
            let _ = tokio::time::timeout(Duration::from_secs(3), self.barrier.wait()).await;
            if self.hang_mode {
                if ticket == 3
                    && let Some(ref token) = self.cancel_on_fourth
                {
                    token.cancel();
                }
                std::future::pending::<()>().await;
            }
        }
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }
}

struct SlowProbeBackend {
    id: String,
    delay_ms: u64,
    metrics: Arc<SlowProbeMetrics>,
    refreshed: AtomicBool,
}

impl HarnessDriverBackend for SlowProbeBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn capabilities_for(&self, _harness_id: &str) -> auriga_harness_api::HarnessCapabilities {
        let models = if self.refreshed.load(Ordering::Acquire) {
            vec![format!("model-{}", self.id)]
        } else {
            Vec::new()
        };
        auriga_harness_api::HarnessCapabilities {
            driver_track: auriga_harness_api::DriverTrack::Native,
            models,
            ..auriga_harness_api::HarnessCapabilities::default()
        }
    }

    fn refresh_capabilities<'a>(
        &'a self,
        _harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if runtime.shutdown_token.is_cancelled() {
                return;
            }
            self.metrics.enter_probe(self.delay_ms).await;
            self.refreshed.store(true, Ordering::Release);
        })
    }

    fn probe_handshake<'a>(
        &'a self,
        _harness_id: &'a str,
        runtime: &'a DriverRuntimeConfig,
    ) -> BoxFuture<'a, Result<Option<String>, auriga_harness_api::DriverError>> {
        Box::pin(async move {
            if runtime.shutdown_token.is_cancelled() {
                return Err(auriga_harness_api::DriverError::InternalUnavailable);
            }
            self.metrics.enter_probe(self.delay_ms).await;
            Ok(Some(format!("ver-{}", self.id)))
        })
    }

    fn start_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn resume_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn list_external_sessions(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _cursor: Option<String>,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalSessionPage,
            auriga_harness_api::DriverError,
        >,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn preview_external_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalPreviewResult,
            auriga_harness_api::DriverError,
        >,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn delete_native_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, auriga_harness_api::DriverError>> {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }
}

async fn register_six_slow_probe_plugins(
    adapter: &HostHarnessAdapter,
    metrics: &Arc<SlowProbeMetrics>,
) {
    let delays_ms = [60_u64, 45, 30, 15, 20, 5];
    for (idx, delay_ms) in delays_ms.into_iter().enumerate() {
        let id = format!("slow-{idx}");
        let backend: Arc<dyn HarnessDriverBackend> = Arc::new(SlowProbeBackend {
            id: id.clone(),
            delay_ms,
            metrics: Arc::clone(metrics),
            refreshed: AtomicBool::new(false),
        });
        adapter
            .register_native_backend(&id, backend)
            .expect("register probe");
        adapter.set_command(
            &id,
            HarnessCommandSpec {
                program: PathBuf::from(format!("/mock/{id}")),
                args: Vec::new(),
                env_overrides: BTreeMap::new(),
                ..HarnessCommandSpec::default()
            },
        );
        adapter
            .update_harness_config(HarnessConfigUpdateParams {
                harness_id: id,
                enabled: true,
                custom_program: None,
                default_permission_mode: None,
                display_name: None,
                custom_args: None,
                source: Some(HarnessIntegrationSource::BuiltinPlugin),
            })
            .await
            .expect("enable slow probe plugin");
    }
}

#[tokio::test]
async fn bounded_concurrent_capability_refresh_and_doctor_probe_preserve_order_and_bound() {
    let metrics = Arc::new(SlowProbeMetrics::new(false, None));
    let adapter = builtin_adapter(Duration::from_secs(2));
    register_six_slow_probe_plugins(&adapter, &metrics).await;

    let expected_ids: Vec<String> = (0..6).map(|idx| format!("slow-{idx}")).collect();

    // 1) snapshot_runtime_configs 有界并发上限 4 且输出严格保序。
    let configs = adapter
        .snapshot_runtime_configs()
        .await
        .expect("runtime configurations");
    assert_eq!(metrics.started.load(Ordering::Acquire), 6);
    assert_eq!(
        metrics.max_active.load(Ordering::Acquire),
        4,
        "snapshot_runtime_configs 应以最大并发 4 并发探测"
    );
    let slow_configs: Vec<_> = configs
        .iter()
        .filter(|item| item.harness_id.starts_with("slow-"))
        .collect();
    assert_eq!(
        slow_configs
            .iter()
            .map(|item| item.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );
    for (idx, item) in slow_configs.iter().enumerate() {
        assert_eq!(item.capabilities.models, vec![format!("model-slow-{idx}")]);
    }

    // 2) inspect_harness_doctor_entries(true) 有界并发上限 4 且输出严格保序。
    metrics.reset();
    let doctor_entries = adapter
        .inspect_harness_doctor_entries(true)
        .await
        .expect("doctor entries");
    assert_eq!(metrics.started.load(Ordering::Acquire), 6);
    assert_eq!(
        metrics.max_active.load(Ordering::Acquire),
        4,
        "inspect_harness_doctor_entries(true) 应以最大并发 4 并发握手"
    );
    let slow_doctor: Vec<_> = doctor_entries
        .iter()
        .filter(|entry| entry.harness_id.starts_with("slow-"))
        .collect();
    assert_eq!(
        slow_doctor
            .iter()
            .map(|entry| entry.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );
    for (idx, entry) in slow_doctor.iter().enumerate() {
        assert_eq!(entry.acp_probe_ok, Some(true));
        assert_eq!(
            entry.version_summary.as_deref(),
            Some(format!("ver-slow-{idx}").as_str())
        );
    }

    adapter.shutdown().await;
}

#[tokio::test]
async fn bounded_concurrent_probes_short_circuit_on_pre_and_in_flight_shutdown() {
    let expected_ids: Vec<String> = (0..6).map(|idx| format!("slow-{idx}")).collect();

    // 1) 预取消：探针一次也不应启动，且条目顺序稳定。
    let pre_token = CancellationToken::new();
    let pre_metrics = Arc::new(SlowProbeMetrics::new(false, None));
    let pre_adapter =
        builtin_adapter(Duration::from_secs(2)).with_shutdown_token(pre_token.clone());
    register_six_slow_probe_plugins(&pre_adapter, &pre_metrics).await;
    pre_token.cancel();

    let pre_configs = pre_adapter
        .snapshot_runtime_configs()
        .await
        .expect("runtime configurations");
    assert_eq!(pre_metrics.started.load(Ordering::Acquire), 0);
    assert_eq!(
        pre_configs
            .iter()
            .filter(|item| item.harness_id.starts_with("slow-"))
            .map(|item| item.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );

    let pre_doctor = pre_adapter
        .inspect_harness_doctor_entries(true)
        .await
        .expect("doctor entries");
    assert_eq!(pre_metrics.started.load(Ordering::Acquire), 0);
    let pre_slow_doctor: Vec<_> = pre_doctor
        .iter()
        .filter(|entry| entry.harness_id.starts_with("slow-"))
        .collect();
    assert_eq!(
        pre_slow_doctor
            .iter()
            .map(|entry| entry.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );
    for entry in pre_slow_doctor {
        assert_eq!(entry.acp_probe_ok, Some(false));
        assert!(entry.version_summary.is_none());
    }
    pre_adapter.shutdown().await;

    // 2) 运行中取消（snapshot_runtime_configs）：前 4 个到达 Barrier(4) 后触发取消并立即中止，第 5/6 个不派发。
    let mid_cfg_token = CancellationToken::new();
    let mid_cfg_metrics = Arc::new(SlowProbeMetrics::new(true, Some(mid_cfg_token.clone())));
    let mid_cfg_adapter =
        builtin_adapter(Duration::from_secs(2)).with_shutdown_token(mid_cfg_token);
    register_six_slow_probe_plugins(&mid_cfg_adapter, &mid_cfg_metrics).await;

    let mid_configs = tokio::time::timeout(
        Duration::from_secs(1),
        mid_cfg_adapter.snapshot_runtime_configs(),
    )
    .await
    .expect("snapshot_runtime_configs 应在取消后 1 秒内短路返回")
    .expect("runtime configurations");
    assert_eq!(mid_cfg_metrics.started.load(Ordering::Acquire), 4);
    assert_eq!(
        mid_configs
            .iter()
            .filter(|item| item.harness_id.starts_with("slow-"))
            .map(|item| item.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );
    mid_cfg_adapter.shutdown().await;

    // 3) 运行中取消（inspect_harness_doctor_entries(true)）：同样 1 秒内短路返回，第 5/6 个不派发且全部记为失败。
    let mid_doc_token = CancellationToken::new();
    let mid_doc_metrics = Arc::new(SlowProbeMetrics::new(true, Some(mid_doc_token.clone())));
    let mid_doc_adapter =
        builtin_adapter(Duration::from_secs(2)).with_shutdown_token(mid_doc_token);
    register_six_slow_probe_plugins(&mid_doc_adapter, &mid_doc_metrics).await;

    let mid_doctor = tokio::time::timeout(
        Duration::from_secs(1),
        mid_doc_adapter.inspect_harness_doctor_entries(true),
    )
    .await
    .expect("inspect_harness_doctor_entries 应在取消后 1 秒内短路返回")
    .expect("doctor entries");
    assert_eq!(mid_doc_metrics.started.load(Ordering::Acquire), 4);
    let mid_slow_doctor: Vec<_> = mid_doctor
        .iter()
        .filter(|entry| entry.harness_id.starts_with("slow-"))
        .collect();
    assert_eq!(
        mid_slow_doctor
            .iter()
            .map(|entry| entry.harness_id.clone())
            .collect::<Vec<_>>(),
        expected_ids
    );
    for entry in mid_slow_doctor {
        assert_eq!(entry.acp_probe_ok, Some(false));
        assert!(entry.version_summary.is_none());
    }
    mid_doc_adapter.shutdown().await;
}

fn find_mock_acp_exe_local() -> PathBuf {
    let cur = std::env::current_exe().expect("current_exe");
    let deps_dir = cur.parent().expect("deps_dir");
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(deps_dir)
        .expect("read deps_dir")
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("mock_acp_harness-")
        {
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
    best.map(|(_, p)| p)
        .expect("未在 target deps 找到 mock_acp_harness 可执行文件")
}

fn kill_process_for_test_local(pid: u32) {
    #[cfg(windows)]
    let status = std::process::Command::new("taskkill.exe")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .status()
        .expect("taskkill");
    #[cfg(unix)]
    let status = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .expect("kill -9");
    assert!(status.success(), "kill pid {pid} failed: {status}");
}

struct HealthKillProbeSpec<'a> {
    ws: &'a std::path::Path,
    harness_id: &'a str,
    program: PathBuf,
    env_overrides: BTreeMap<String, String>,
    source: HarnessIntegrationSource,
    session_label: &'a str,
    failure_msg: &'a str,
}

async fn assert_driver_session_health_drops_on_kill(
    spec: HealthKillProbeSpec<'_>,
    read_pid: impl FnOnce() -> u32,
) {
    let reg = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        reg,
        HarnessRegistryConfig::new(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(5),
    )
    .expect("valid builtin catalog");
    adapter.set_command(
        spec.harness_id,
        HarnessCommandSpec {
            program: spec.program,
            args: Vec::new(),
            env_overrides: spec.env_overrides,
            ..HarnessCommandSpec::default()
        },
    );
    adapter
        .update_harness_config(HarnessConfigUpdateParams {
            harness_id: spec.harness_id.to_owned(),
            enabled: true,
            custom_program: None,
            default_permission_mode: None,
            display_name: None,
            custom_args: None,
            source: Some(spec.source),
        })
        .await
        .expect("enable harness");

    let opened = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: spec.harness_id.to_owned(),
            workspace_path: spec.ws.to_string_lossy().into_owned(),
            root_session_id: Some(spec.session_label.to_owned()),
        })
        .await
        .expect("start session");
    assert_eq!(
        opened.handle.connection_health(),
        HarnessConnectionHealth::Ready
    );

    kill_process_for_test_local(read_pid());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < deadline
        && opened.handle.connection_health() != HarnessConnectionHealth::Disconnected
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        opened.handle.connection_health(),
        HarnessConnectionHealth::Disconnected,
        "{}",
        spec.failure_msg
    );
    let _ = opened.handle.shutdown().await;
    adapter.shutdown().await;
}

#[tokio::test]
async fn acp_060_session_handle_connection_health_transitions_ready_to_disconnected_cross_process()
{
    let tmp = TempTestDir::new("acp-060-conn-health");
    let acp_ws = tmp.path().join("acp-ws");
    let codex_ws = tmp.path().join("codex-ws");
    std::fs::create_dir_all(&acp_ws).expect("mkdir acp_ws");
    std::fs::create_dir_all(&codex_ws).expect("mkdir codex_ws");
    let probe_log = tmp.path().join("acp-probe.jsonl");
    let codex_pid_file = tmp.path().join("codex.pid");

    // 1. 标准 ACP 会话：建立时为 Ready；强杀子进程使管道断连后，在同一活跃句柄实时变为 Disconnected 且无提前 reap 误杀。
    let mut acp_env = BTreeMap::new();
    acp_env.insert("AURIGA_HOST_TEST_MOCK_ACP".to_owned(), "1".to_owned());
    acp_env.insert(
        "AURIGA_MOCK_ACP_PROBE_LOG".to_owned(),
        probe_log.to_string_lossy().into_owned(),
    );
    assert_driver_session_health_drops_on_kill(
        HealthKillProbeSpec {
            ws: &acp_ws,
            harness_id: "acp-health-probe",
            program: find_mock_acp_exe_local(),
            env_overrides: acp_env,
            source: HarnessIntegrationSource::DeclarativeAcp,
            session_label: "sess-acp-health",
            failure_msg: "标准 ACP 通道断连后必须由 Ready 转为 Disconnected",
        },
        || {
            std::fs::read_to_string(&probe_log)
                .expect("read probe log")
                .lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .filter_map(|val| val.get("pid").and_then(serde_json::Value::as_u64))
                .find_map(|pid| u32::try_from(pid).ok())
                .expect("acp child pid")
        },
    )
    .await;

    // 2. Codex 共享守护会话：建立时 Ready；强杀底层共享守护后，活跃路由句柄精准转为 Disconnected。
    let mut codex_env = BTreeMap::new();
    codex_env.insert("AURIGA_HOST_TEST_MOCK_CODEX".to_owned(), "1".to_owned());
    codex_env.insert("AURIGA_MOCK_CODEX_MODE".to_owned(), "b03_caps".to_owned());
    codex_env.insert(
        "AURIGA_MOCK_CODEX_PID_FILE".to_owned(),
        codex_pid_file.to_string_lossy().into_owned(),
    );
    assert_driver_session_health_drops_on_kill(
        HealthKillProbeSpec {
            ws: &codex_ws,
            harness_id: "codex",
            program: find_mock_codex_exe(),
            env_overrides: codex_env,
            source: HarnessIntegrationSource::BuiltinPlugin,
            session_label: "sess-codex-health",
            failure_msg: "Codex 共享守护断连后活动会话句柄必须由 Ready 转为 Disconnected",
        },
        || {
            std::fs::read_to_string(&codex_pid_file)
                .expect("read codex pid")
                .trim()
                .parse()
                .expect("parse codex pid")
        },
    )
    .await;
}
