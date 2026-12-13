//! 真实标准管道和实例恢复边界。
use auriga_client::host_paths::HostPaths;
use auriga_harness_protocol::{
    DriverError,
    transport::{
        observer::{self, Connection, Observer},
        router::WireDialect,
        runtime::{StdioPipeConfig, StdioPipeHandler, StdioPipeRuntime},
    },
};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::process::{LaunchFault, ManagedProcessRegistry, ManagedProcessSpec};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
struct Handler;
impl StdioPipeHandler for Handler {
    fn on_frame(&mut self, _: &[u8]) -> Result<(), DriverError> {
        Ok(())
    }
    fn on_closed(&mut self, _: &DriverError) {}
}
#[test]
#[ignore = "仅由受管子进程调用"]
fn pipe_child() {
    if std::env::var_os("AURI_TEST_PIPE").is_some() {
        std::thread::sleep(Duration::from_secs(20));
    }
}
async fn launch(
    scope: &Arc<ManagedProcessRegistry>,
    missing: bool,
) -> Result<Arc<StdioPipeRuntime>, DriverError> {
    let mut exe = std::env::current_exe().unwrap();
    if missing {
        exe.set_file_name("missing-test-binary");
    }
    let mut spec = ManagedProcessSpec::new(exe);
    spec.args = vec!["--ignored".into(), "--exact".into(), "pipe_child".into()];
    spec.env_overrides
        .insert("AURI_TEST_PIPE".into(), "1".into());
    let mut cfg = StdioPipeConfig::new(spec, WireDialect::TaggedRecordJsonl, "test");
    cfg.shutdown_grace_timeout = Duration::from_millis(200);
    StdioPipeRuntime::spawn(Arc::clone(scope), cfg, |_| Handler)
        .await
        .map(Arc::new)
}
#[derive(Default, Clone)]
struct Counts {
    requests: Arc<AtomicUsize>,
    created: Arc<AtomicUsize>,
    sent: Arc<AtomicUsize>,
}
impl Observer for Counts {
    fn requested(&self, _: &ManagedProcessSpec) -> Box<dyn Connection> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        Box::new(self.clone())
    }
}
impl Connection for Counts {
    fn sent(&mut self, _: &[u8]) {
        self.sent.fetch_add(1, Ordering::SeqCst);
    }
}
impl Counts {
    fn attach(&self, scope: &ManagedProcessRegistry) {
        assert!(observer::attach(
            scope,
            Arc::new(self.clone()),
            self.created.clone()
        ));
    }
    fn read(&self) -> [usize; 3] {
        [&self.requests, &self.created, &self.sent].map(|n| n.load(Ordering::SeqCst))
    }
}
async fn until(mut ok: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn separate_samples() {
    let a = ManagedProcessRegistry::new();
    let b = ManagedProcessRegistry::new();
    let ca = Counts::default();
    let cb = Counts::default();
    ca.attach(&a);
    cb.attach(&b);
    assert!(matches!(
        launch(&a, true).await,
        Err(DriverError::Launch(LaunchFault::SpawnFailed))
    ));
    let (x, y) = tokio::join!(launch(&a, false), launch(&b, false));
    let (x, y) = (x.unwrap(), y.unwrap());
    x.send_line(b"a".to_vec()).unwrap();
    y.send_line(b"b".to_vec()).unwrap();
    until(|| ca.read() == [2, 1, 1] && cb.read() == [1, 1, 1]).await;
    x.shutdown().await.unwrap();
    a.close_scope();
    assert!(matches!(
        launch(&a, false).await,
        Err(DriverError::Launch(LaunchFault::ScopeClosed))
    ));
    y.send_line(b"again".to_vec()).unwrap();
    until(|| cb.read() == [1, 1, 2]).await;
    assert_eq!(ca.read(), [3, 1, 1]);
    y.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn immutable_close_receipt() {
    let root = std::env::temp_dir().join(
        auriga_platform::random::generate_host_boot_id()
            .unwrap()
            .to_string(),
    );
    let paths = HostPaths::from_data_dir(root.join("data"), root.join("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    let host = Arc::new(HeadlessHost::start(cfg).unwrap());
    let scope = host.process_registry();
    let x = launch(scope, false).await.unwrap();
    let y = launch(scope, false).await.unwrap();
    scope.inject_termination_failure(true);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let first = tokio::spawn({
        let x = x.clone();
        async move { x.shutdown_with(|| tx.send(()).unwrap()).await }
    });
    rx.await.unwrap();
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    let (one, two) = tokio::join!(x.shutdown_with(|| panic!("重复关闭")), x.shutdown());
    assert!(matches!(one, Err(DriverError::ShutdownFailed { .. })));
    assert_eq!(one, two);
    until(|| scope.snapshot().pending.failed > 0).await;
    assert_eq!(x.shutdown().await, one);
    scope.inject_termination_failure(false);
    until(|| scope.snapshot().pending.confirmed == 1).await;
    assert_eq!(x.shutdown().await, one);
    assert!(y.is_alive());
    y.shutdown().await.unwrap();
    host.shutdown_with_timeout(Duration::from_secs(10))
        .await
        .unwrap();
    drop(host);
    let _ = std::fs::remove_dir_all(root);
}
