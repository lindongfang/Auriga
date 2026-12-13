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
    let report = root.directory().sweep(&mut Budget::default(), |_, _, _| {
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
    let report = root
        .directory()
        .sweep(&mut budget, |_, _, _| panic!("late enumeration"));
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
