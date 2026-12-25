//! 仅列出能力时，守护不能依赖会话卸载或宿主停机触发空置回收。

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use auriga_node::test_support::SharedDaemonIdleSleepOverride;
use auriga_node::test_support::SharedDaemonIdleSleepOverride::{After, Disabled};
use tokio::time::{sleep, timeout};

use super::{
    CommandPayload, CommandResponse, EmptyCommandParams, HarnessLaunchSpec, HarnessPort,
    HarnessRegistryConfig, HarnessStreamEvent, HeadlessHost, InProcessProtocolClient,
    SessionListParams, TempTestDir, WAIT, build_isolated_host_config, find_mock_codex_exe,
    live_os_process_ids, wait_pid_file_value,
};

const IDLE: Duration = Duration::from_millis(800);

struct ProbeHost {
    host: HeadlessHost,
    tmp: TempTestDir,
}

impl ProbeHost {
    fn new(mode: &str, idle: SharedDaemonIdleSleepOverride) -> Self {
        let tmp = TempTestDir::new("codex-probe-idle");
        let path = |name| tmp.sub(name).to_string_lossy().into_owned();
        // 由生产描述符装配默认入口参数，只替换可执行文件和测试环境。
        let mut registry = HarnessRegistryConfig::from_lookup(|key| {
            (key == "AURIGA_CODEX_APP_SERVER_CMD")
                .then(|| find_mock_codex_exe().to_string_lossy().into_owned())
        })
        .expect("Codex registry");
        let mut command = registry.get("codex").expect("Codex command").clone();
        command.env_overrides = [
            ("AURIGA_HOST_TEST_MOCK_CODEX", "1".to_owned()),
            ("AURIGA_MOCK_CODEX_MODE", mode.to_owned()),
            ("AURIGA_MOCK_CODEX_META_LOG", path("meta")),
            ("AURIGA_MOCK_CODEX_LOG", path("wire")),
            ("AURIGA_MOCK_CODEX_PID_FILE", path("root")),
            ("AURIGA_GRANDCHILD_PID_FILE", path("child")),
            ("AURIGA_MOCK_CODEX_MODEL_LIST_GATE_FILE", path("release")),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
        registry.register("codex", command);
        // 请求预算须大于 model/list 的局部 2s 上限，避免底层超时抢先返回。
        let (mut cfg, _) = build_isolated_host_config(
            &tmp,
            registry,
            WAIT,
            WAIT,
            None,
            Duration::from_millis(500),
        );
        cfg.shared_daemon_idle_sleep_timeout = idle;
        let host = HeadlessHost::start(cfg).expect("probe host");
        Self { host, tmp }
    }

    fn release(&self) {
        fs::write(self.tmp.sub("release"), []).expect("release model/list");
    }

    fn spec(&self) -> HarnessLaunchSpec {
        HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: self.tmp.sub("workspace").to_string_lossy().into_owned(),
            root_session_id: None,
        }
    }

    async fn read_threads(&self) {
        let page = self
            .host
            .harness_adapter()
            .list_external_sessions(self.spec(), None)
            .await
            .expect("thread/list");
        assert_eq!(page.sessions.len(), 1);
    }

    async fn tree(&self) -> [u32; 2] {
        let root = wait_pid_file_value(&self.tmp.sub("root")).await;
        let child = wait_pid_file_value(&self.tmp.sub("child")).await;
        assert_ne!(root, child);
        self.assert_alive([root, child]);
        [root, child]
    }

    fn assert_alive(&self, tree: [u32; 2]) {
        for pid in tree {
            assert!(
                self.host.process_registry().is_pid_managed(pid),
                "lost PID {pid}"
            );
        }
    }

    fn assert_wire(&self, expected: &[&str]) {
        let meta = fs::read_to_string(self.tmp.sub("meta")).expect("launch log");
        let launches = meta.lines().filter(|line| line.starts_with("PID=")).count();
        let wire = fs::read_to_string(self.tmp.sub("wire")).expect("wire log");
        let methods: Vec<_> =
            super::support::parse_mock_codex_wire_log_strict(&wire, "probe-idle-wire")
                .expect("strict parse Codex probe wire")
                .protocol_frames
                .into_iter()
                .map(|request| request["method"].as_str().expect("RPC method").to_owned())
                .collect();
        assert_eq!(
            launches, 1,
            "unexpected daemon launch count, RPCs: {methods:?}"
        );
        assert_eq!(methods, expected);
        assert!(
            meta.lines()
                .any(|line| line == r#"ARGS=["app-server","--stdio"]"#)
        );
        let cwd = meta
            .lines()
            .find_map(|line| line.strip_prefix("CWD="))
            .expect("cwd");
        assert_eq!(
            fs::canonicalize(cwd).expect("observed cwd"),
            fs::canonicalize(self.tmp.sub("data/runtime/codex-empty-cwd")).expect("neutral cwd")
        );
    }

    fn assert_gone(&self, tree: [u32; 2]) {
        let live = live_os_process_ids().expect("OS process table");
        for pid in tree {
            assert!(!live.contains(&pid), "surviving PID {pid}");
        }
        assert!(
            !live
                .into_iter()
                .any(|pid| self.host.process_registry().is_pid_managed(pid))
        );
    }

    async fn expect_idle_exit(&self, tree: [u32; 2]) {
        // 留出调度余量，判定仍在完整空置窗口内，随后只等自动回收。
        sleep(IDLE * 3 / 4).await;
        self.assert_alive(tree);
        // 留出进程组的关闭宽限，同时排除取消后仍拖到 2s 探测超时才开始计时。
        timeout(Duration::from_millis(1500), async {
            while tree
                .iter()
                .any(|&pid| self.host.process_registry().is_pid_managed(pid))
            {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("idle daemon did not exit");
        self.assert_gone(tree);
        self.shutdown().await;
    }

    async fn shutdown(&self) {
        timeout(WAIT, self.host.shutdown())
            .await
            .expect("host shutdown");
    }
}

async fn list_models(client: &mut InProcessProtocolClient) -> Vec<String> {
    let CommandResponse::HarnessConfigList(list) = client
        .send_command(CommandPayload::HarnessConfigList(EmptyCommandParams {}))
        .await
        .expect("harness_config_list")
    else {
        panic!("expected harness config list");
    };
    list.harnesses
        .into_iter()
        .find(|entry| entry.harness_id == "codex")
        .expect("Codex item")
        .capabilities
        .models
}

const PROBE: &[&str] = &["initialize", "initialized", "model/list"];

#[tokio::test]
async fn issue514_active_route_survives_idle_and_failed_refresh() {
    for mode in ["b03_caps", "model_list_unsupported"] {
        let fixture = ProbeHost::new(mode, After(IDLE));
        fixture.release();
        let mut client = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
        let adapter = fixture.host.harness_adapter();
        let (mut session, tree) = if mode == "b03_caps" {
            assert!(!list_models(&mut client).await.is_empty());
            let tree = fixture.tree().await;
            let session = adapter
                .start_session(fixture.spec())
                .await
                .expect("open after probe");
            (session, tree)
        } else {
            // 建会话附带的模型查询失败，不填充成功缓存。再列表才会实际探测活跃守护。
            let session = adapter
                .start_session(fixture.spec())
                .await
                .expect("open before probe");
            let tree = fixture.tree().await;
            assert!(list_models(&mut client).await.is_empty());
            (session, tree)
        };
        sleep(IDLE + Duration::from_millis(100)).await;
        fixture.assert_alive(tree);
        session
            .handle
            .prompt("probe route", &[])
            .await
            .expect("prompt");
        timeout(WAIT, async {
            loop {
                let event = session.events.recv().await.expect("route closed");
                if matches!(event, HarnessStreamEvent::TurnFinished { .. }) {
                    break;
                }
            }
        })
        .await
        .expect("route no longer usable");
        session.handle.shutdown().await.expect("unsubscribe");
        fixture.expect_idle_exit(tree).await;
        let mut expected = vec!["initialize", "initialized"];
        if mode == "b03_caps" {
            expected.extend(["model/list", "thread/start", "model/list"]);
        } else {
            expected.extend(["thread/start", "model/list", "model/list"]);
        }
        expected.extend(["turn/start", "thread/unsubscribe"]);
        fixture.assert_wire(&expected);
    }
}

#[tokio::test]
async fn issue514_concurrent_probe_keeps_lease_then_sleeps_without_a_session() {
    let fixture = ProbeHost::new("b03_caps", After(IDLE));
    let mut first = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    let mut second = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    let mut third = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    let (a, b, c, tree) = tokio::join!(
        list_models(&mut first),
        list_models(&mut second),
        list_models(&mut third),
        async {
            let tree = fixture.tree().await;
            sleep(IDLE + Duration::from_millis(100)).await;
            fixture.assert_alive(tree);
            fixture.release();
            tree
        }
    );
    assert!(a.iter().any(|model| model == "codex-b03-preview"));
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(a, list_models(&mut first).await);
    let CommandResponse::SessionList(list) = first
        .send_command(CommandPayload::SessionList(SessionListParams {
            include_archived: true,
        }))
        .await
        .expect("session list")
    else {
        panic!("expected session list");
    };
    assert!(list.sessions.is_empty());
    let CommandResponse::HostStatus(status) = first
        .send_command(CommandPayload::HostStatus(EmptyCommandParams {}))
        .await
        .expect("host status")
    else {
        panic!("expected host status");
    };
    assert_eq!(status.active_sessions, 0);
    fixture.expect_idle_exit(tree).await;
    fixture.assert_wire(PROBE);
}

#[tokio::test]
async fn issue514_read_before_expiry_restarts_the_idle_window() {
    let fixture = ProbeHost::new("b03_caps", After(IDLE));
    fixture.release();
    let mut client = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    assert!(!list_models(&mut client).await.is_empty());
    let tree = fixture.tree().await;
    sleep(IDLE / 2).await;
    fixture.read_threads().await;
    // 此时再等待 3/4 个阈值将越过原到期点。
    fixture.expect_idle_exit(tree).await;
    fixture.assert_wire(&["initialize", "initialized", "model/list", "thread/list"]);
}

#[tokio::test]
async fn issue514_disabled_sleep_keeps_tree_until_shutdown() {
    let fixture = ProbeHost::new("b03_caps", Disabled);
    fixture.release();
    let mut client = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    assert_eq!(
        fixture
            .host
            .harness_adapter()
            .shared_daemon_idle_sleep_timeout("codex"),
        None
    );
    assert!(!list_models(&mut client).await.is_empty());
    let tree = fixture.tree().await;
    sleep(IDLE * 2).await;
    fixture.assert_alive(tree);
    fixture.shutdown().await;
    fixture.assert_gone(tree);
    fixture.assert_wire(PROBE);
}

#[tokio::test]
async fn issue514_shutdown_interrupts_in_flight_probe() {
    let fixture = ProbeHost::new("model_list_silent", Disabled);
    fixture.release();
    let mut probe = fixture.host.harness_adapter().list_harness_configs();
    let tree = tokio::select! {
        biased;
        _ = &mut probe => panic!("probe finished before shutdown"),
        tree = fixture.tree() => tree,
    };
    let (result, ()) = tokio::join!(timeout(WAIT, probe), fixture.shutdown());
    result
        .expect("list task still pending")
        .expect("list task settled");
    fixture.assert_gone(tree);
    fixture.assert_wire(PROBE);
}

#[tokio::test]
async fn issue514_cancelled_caller_releases_probe_without_shutdown() {
    let fixture = ProbeHost::new("model_list_silent", After(IDLE));
    fixture.release();
    let adapter = Arc::clone(fixture.host.harness_adapter());
    let mut tasks = tokio::task::JoinSet::new();
    let task = tasks.spawn(async move { adapter.list_harness_configs().await });
    let tree = fixture.tree().await;
    task.abort();
    let error = timeout(WAIT, tasks.join_next())
        .await
        .expect("abort timeout")
        .expect("list task")
        .expect_err("caller must be cancelled");
    assert!(error.is_cancelled());
    fixture.expect_idle_exit(tree).await;
    fixture.assert_wire(PROBE);
}

#[tokio::test]
async fn issue514_failed_probe_cools_down_and_sleeps() {
    let fixture = ProbeHost::new("model_list_unsupported", After(IDLE));
    fixture.release();
    let mut client = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    assert!(list_models(&mut client).await.is_empty());
    let tree = fixture.tree().await;
    assert!(list_models(&mut client).await.is_empty());
    fixture.expect_idle_exit(tree).await;
    fixture.assert_wire(PROBE);
}

#[tokio::test]
async fn issue514_timeout_on_reused_daemon_does_not_restart_or_retry() {
    let fixture = ProbeHost::new("model_list_silent", After(IDLE));
    fixture.release();
    let mut client = InProcessProtocolClient::connect_local_owner(&fixture.host).await;
    fixture.read_threads().await;
    let original = wait_pid_file_value(&fixture.tmp.sub("root")).await;
    assert!(list_models(&mut client).await.is_empty());
    assert!(
        list_models(&mut client).await.is_empty(),
        "failure cooldown"
    );
    fixture.assert_wire(&["initialize", "initialized", "thread/list", "model/list"]);
    let tree = fixture.tree().await;
    assert_eq!(tree[0], original);
    fixture.expect_idle_exit(tree).await;
}
