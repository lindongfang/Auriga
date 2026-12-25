//! 独立 Windows 数据根上的身份启动次序。仅使用测试自行生成的受保护软件身份。
use super::*;
use auriga_node::test_support::HostStartError;
use auriga_protocol::KeyProtectionLevel;
use std::os::windows::fs::OpenOptionsExt;

fn config(tmp: &TempTestDir) -> HeadlessHostConfig {
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.harness_registry = mock_harness_registry(BTreeMap::new());
    cfg
}

fn rejected(cfg: &HeadlessHostConfig) {
    let endpoint = LocalOwnerEndpoint::for_data_dir(&cfg.paths.data_dir).unwrap();
    assert!(matches!(
        HeadlessHost::start(cfg.clone()),
        Err(HostStartError::Platform(_))
    ));
    assert!(LocalOwnerStream::try_connect(&endpoint).is_err());
    drop(DirectoryLock::try_acquire(&cfg.paths.lock_file, None).expect("拒启释放锁"));
}

#[tokio::test]
async fn hintg_015_unavailable_identity_leaves_no_database_or_listener() {
    let tmp = TempTestDir::new("pump-no-identity");
    let cfg = config(&tmp);
    // 仅制造空目录占位。受保护存储不可读时不能将既有路径视为可覆盖的空身份。
    let blocked = cfg.paths.data_dir.join("keys/node_identity.dpapi");
    fs::create_dir_all(&blocked).unwrap();
    rejected(&cfg);
    assert!(!cfg.paths.control_db.exists() && !cfg.paths.transcript_db.exists());
    assert!(blocked.is_dir());
    assert!(fs::read_dir(&blocked).unwrap().next().is_none());
    eprintln!("HINTG-015 identity rejected new_db=false listening=false unlocked=true");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_busy_software_identity_never_replaced_or_reinitialized() {
    let tmp = TempTestDir::new("pump-reload");
    let cfg = config(&tmp);
    let mut first = cfg.clone();
    first.keyvault_prefer_hardware = false;
    let initial = HeadlessHost::start(first).unwrap();
    assert_eq!(
        initial.key_protection_level(),
        KeyProtectionLevel::OsProtectedUserStore
    );
    let id = initial.node_id().to_owned();
    let fingerprint = initial.identity_fingerprint().to_owned();
    initial.shutdown().await;
    drop(initial);
    let read_databases =
        || [&cfg.paths.control_db, &cfg.paths.transcript_db].map(|p| fs::read(p).unwrap());
    let before = read_databases();
    assert!(before.iter().all(|data| !data.is_empty()));
    // 不读取身份文件内容。独占打开仅用于建立系统拒绝共享的条件。
    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(cfg.paths.data_dir.join("keys/node_identity.dpapi"))
        .unwrap();
    rejected(&cfg);
    let databases_unchanged = before == read_databases();
    assert!(databases_unchanged);
    drop(guard);
    let restarted = HeadlessHost::start(cfg.clone()).unwrap();
    assert_eq!(
        restarted.key_protection_level(),
        KeyProtectionLevel::OsProtectedUserStore
    );
    assert!(restarted.node_id() == id && restarted.identity_fingerprint() == fingerprint);
    let mut peer = local_pump::connect(&restarted);
    local_pump::send(&mut peer, &local_pump::status("reopened"));
    local_pump::assert_status(&local_pump::receive(&mut peer), "reopened");
    restarted.shutdown().await;
    local_pump::assert_goodbye(&mut peer);
    drop(DirectoryLock::try_acquire(&cfg.paths.lock_file, None).unwrap());
    eprintln!(
        "HINTG-015 identity busy refused=true db_unchanged=true stable=true protection={:?}",
        restarted.key_protection_level()
    );
}
