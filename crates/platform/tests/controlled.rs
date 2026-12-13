use auriga_platform::fs::controlled::{Budget, Directory, Kind};
use std::time::Instant;
#[test]
fn private_read_write_delivery_and_identity() {
    let root = Directory::temporary("auri-test").expect("temporary");
    let dir = root.directory();
    for invalid in ["", ".", "..", "x/y", "x\\z", "x:y", "CON", "x."] {
        assert_eq!(dir.exclusive(invalid).unwrap_err().kind, Kind::Range);
    }
    let session = dir.exclusive("session").expect("session");
    assert!(dir.exclusive("session").is_err());
    let file = session
        .copy("1-test.png", &mut &b"source"[..])
        .expect("write");
    assert!(session.copy("1-test.png", &mut &b"bad"[..]).is_err());
    let path = file.path();
    assert_eq!(std::fs::read(&path).expect("read"), b"source");
    std::fs::write(&path, b"changed").expect("write after delivery");
    file.verify().expect("identity");
    assert_eq!(
        file.remove(&mut Budget::until(Instant::now()))
            .unwrap_err()
            .kind,
        Kind::Budget
    );
    let other = path.with_extension("original");
    std::fs::rename(&path, &other).expect("rename");
    std::fs::write(&path, b"replacement").expect("decoy");
    assert_eq!(
        file.remove(&mut Budget::default()).unwrap_err().kind,
        Kind::Identity
    );
    assert_eq!(std::fs::read(&path).expect("read"), b"replacement");
    std::fs::remove_file(&path).expect("remove decoy");
    std::fs::rename(&other, &path).expect("restore");
    assert!(file.remove(&mut Budget::default()).expect("delete"));
    assert!(!file.remove(&mut Budget::default()).expect("missing"));
    drop(file);
    session.remove_empty().expect("rmdir");
    drop(session);
    root.remove_empty().expect("rmdir");
}

#[test]
fn plat_109_rollback_keeps_source_and_conflicts() {
    use auriga_platform::fs::controlled::{Disposition, Stage};
    struct Fail;
    impl std::io::Read for Fail {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("private-marker"))
        }
    }
    let root = Directory::temporary("auri-rollback").unwrap();
    let Err(fault) = root.copy("file", &mut Fail) else {
        panic!("unexpected delivery")
    };
    assert_eq!(fault.stage, Stage::Write);
    assert_eq!(fault.disposition(), Disposition::RolledBack);
    assert!(!format!("{fault:?}").contains("private-marker"));
    root.directory().check_empty().unwrap();
    root.remove_empty().unwrap();
}

#[test]
fn plat_110_replaced_during_authorization_is_retained() {
    use auriga_platform::fs::controlled::Selection;
    let root = Directory::temporary("auri-identity").unwrap();
    let path = root.directory().path().join("file");
    std::fs::write(&path, b"first").unwrap();
    let other = path.with_extension("old");
    let report = root.sweep(&mut Budget::default(), |_, _, _| {
        std::fs::rename(&path, &other).unwrap();
        std::fs::write(&path, b"replacement").unwrap();
        Selection::RemoveFile
    });
    assert_eq!(report.deleted, 0);
    assert_eq!(report.by_kind.get(&Kind::Identity), Some(&1));
    assert!(report.unknown_total);
    assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(other).unwrap();
    root.remove_empty().unwrap();
}

#[test]
fn plat_111_expired_batch_does_not_enumerate_or_renew() {
    let root = Directory::temporary("auri-batch").unwrap();
    let owned = root.copy("file", &mut &b"data"[..]).unwrap();
    assert_eq!(
        root.directory().check_empty().unwrap_err().kind,
        Kind::NotEmpty
    );
    let mut budget = Budget::until(Instant::now());
    let report = root.sweep(&mut budget, |_, _, _| panic!("late enumeration"));
    assert_eq!(report.by_kind.get(&Kind::Budget), Some(&1));
    assert!(report.unknown_total);
    assert_eq!(
        root.remove_with_budget(&budget).unwrap_err().kind,
        Kind::Budget
    );
    owned.verify().unwrap();
    owned.remove(&mut Budget::default()).unwrap();
    drop(owned);
    root.remove_empty().unwrap();
}

#[test]
fn neutral_pollution_retains_structured_category() {
    use auriga_platform::{
        PlatformError,
        process::{ManagedProcessRegistry, ManagedProcessSpec},
    };
    let temp = Directory::temporary("auri-neutral").unwrap();
    let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
    spec.bind_neutral(temp.directory().clone());
    let path = temp.directory().path().join("foreign");
    std::fs::write(&path, b"x").unwrap();
    let Err(PlatformError::Controlled(fault)) = ManagedProcessRegistry::new().spawn(&spec) else {
        panic!("lost classification")
    };
    assert_eq!(fault.kind, Kind::NotEmpty);
    std::fs::remove_file(path).unwrap();
    drop(spec);
    temp.remove_empty().unwrap();
}

#[test]
fn cancelled_during_read_stops_writes_and_rolls_back() {
    use std::cell::Cell;
    struct Pause<'a>(&'a Cell<bool>);
    impl std::io::Read for Pause<'_> {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            assert!(!self.0.replace(true));
            bytes[0] = 1;
            Ok(1)
        }
    }
    let stop = Cell::new(false);
    let owner = Directory::temporary("auri-cancel").unwrap();
    let Err(fault) = owner.copy_until("file", &mut Pause(&stop), || stop.get()) else {
        panic!("late delivery")
    };
    assert_eq!(fault.kind, Kind::Budget);
    assert!(fault.rollback.is_none());
    owner.directory().check_empty().unwrap();
    owner.remove_empty().unwrap();
}

#[test]
fn same_lock_does_not_authorize_other_purposes() {
    let base = std::env::temp_dir().join(format!(
        "auri-purpose-{}",
        auriga_platform::random::generate_host_boot_id().unwrap()
    ));
    std::fs::create_dir(&base).unwrap();
    let lock =
        auriga_platform::lock::DirectoryLock::try_acquire(&base.join("host.lock"), None).unwrap();
    let root = Directory::root(&base).unwrap();
    let allowed = std::path::PathBuf::from(
        include_str!("../../history-scopes.txt")
            .lines()
            .next()
            .unwrap(),
    );
    std::fs::create_dir_all(base.join(&allowed)).unwrap();
    let selected = root
        .existing("runtime")
        .unwrap()
        .existing(allowed.file_name().unwrap().to_str().unwrap())
        .unwrap();
    assert!(matches!(selected.history(&lock),Err(f) if f.kind==Kind::Range));
    drop(lock);
    assert!(
        auriga_platform::lock::DirectoryLock::try_acquire_scoped(
            &base.join("host.lock"),
            None,
            vec!["blobs/aa".into()]
        )
        .is_err()
    );
    let lock = auriga_platform::lock::DirectoryLock::try_acquire_scoped(
        &base.join("host.lock"),
        None,
        vec![allowed.clone()],
    )
    .unwrap();
    assert!(selected.history(&lock).is_ok());
    drop(selected);
    std::fs::remove_dir(base.join(allowed)).unwrap();
    for (parent, leaf) in [
        ("area", "sibling"),
        ("blobs", "aa"),
        ("runtime", "unrelated"),
    ] {
        let path = base.join(parent).join(leaf);
        std::fs::create_dir_all(&path).unwrap();
        let dir = root.existing(parent).unwrap().existing(leaf).unwrap();
        assert!(matches!(dir.history(&lock),Err(f) if f.kind==Kind::Range));
        drop(dir);
        std::fs::remove_dir(path).unwrap();
        std::fs::remove_dir(base.join(parent)).unwrap();
    }
    drop(root);
    drop(lock);
    std::fs::remove_file(base.join("host.lock")).unwrap();
    std::fs::remove_dir(base).unwrap();
}
