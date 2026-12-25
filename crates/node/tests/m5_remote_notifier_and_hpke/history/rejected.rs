//! DREG-011 拒绝路径均使用隔离副本，核实失败位置与回滚后的状态。
use super::*;
use auriga_node::test_support::control_store::ControlStoreInitError as Init;
use auriga_platform::lock::DirectoryLock;
use layouts::backups;
use restore::bundle;

fn copy(src: &Source, root: &TempTestDir) -> PathBuf {
    let file = root.sub("control.db");
    fs::copy(src.raw(), &file).unwrap();
    file
}

fn unchanged(path: &Path, expected: &[u8]) {
    assert!(
        fs::read(path).unwrap().eq(expected),
        "unexpected file change"
    );
}

fn open_error(path: &Path) -> Init {
    SqliteControlStore::open(path, ControlStoreConfig::default()).expect_err("invalid migration")
}

fn migration_faults(src: &Source) {
    let dir = TempTestDir::new("backup-fail");
    let file = copy(src, &dir);
    fs::write(dir.sub("backups"), b"occupied").unwrap();
    assert!(matches!(open_error(&file), Init::BackupFailed { .. }));
    src.check_old(&read(&file));
    for (sql, version) in [
        (
            "UPDATE command_idempotency SET outcome_json='invalid' WHERE request_id='binding'",
            9,
        ),
        ("CREATE TABLE transcript_recovery(conflict INTEGER)", 8),
    ] {
        let dir = TempTestDir::new("rollback");
        let path = copy(src, &dir);
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        assert!(
            matches!(open_error(&path),Init::MigrationFailed{target_version,..} if target_version==version)
        );
        let saved = backups(&dir.path);
        assert_eq!(saved.len(), 1);
        for candidate in [&path, &saved[0]] {
            let db = read(candidate);
            assert_eq!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                7
            );
            assert!(!db.table_exists(None, "session_provenance").unwrap());
            assert!(!db.table_exists(None, "legacy_receipts").unwrap());
            assert_eq!(layouts::count(&db, "extension_delivery"), 2);
            assert_eq!(layouts::count(&db, "command_idempotency"), 6);
            if version == 9 {
                src.check_old(&db);
                let old: String = db
                    .query_row(
                        "SELECT outcome_json FROM command_idempotency WHERE request_id='binding'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(old, "invalid");
            }
        }
    }
    let dir = TempTestDir::new("future");
    let file = copy(src, &dir);
    Connection::open(&file)
        .unwrap()
        .pragma_update(None, "user_version", 10)
        .unwrap();
    let previous = fs::read(&file).unwrap();
    assert!(matches!(
        open_error(&file),
        Init::IncompatibleNewerSchema {
            found: 10,
            supported: 9
        }
    ));
    unchanged(&file, &previous);
    assert!(backups(&dir.path).is_empty());
}

fn rejected(target: &Path, package: &Path, answer: &[u8], reason: &str) {
    let path = target.join("control.db");
    let db = fs::read(&path).unwrap();
    let source = fs::read(package).unwrap();
    let old = fingerprint(target).unwrap();
    let mut writer = Vec::new();
    let err = backup::restore_backup_with_policy_and_terminal(
        target,
        package,
        true,
        &policy(target),
        &mut Cursor::new(answer),
        &mut writer,
    )
    .expect_err("isolated rejection");
    assert!(err.contains(reason), "expected rejection step {reason}");
    unchanged(&path, &db);
    unchanged(package, &source);
    assert!(fingerprint(target).as_ref().eq(&Some(&old)));
    assert!(fs::read_dir(target).unwrap().all(|item| {
        !item
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("control.db.pre-restore")
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dreg_011_refuse_restore_before_install() {
    let src = Source::seed(Layout::V7).await;
    migration_faults(&src);
    let target = TempTestDir::new("preserve");
    start(&target).shutdown().await;
    let data = target.sub("data");
    assert!(fingerprint(&data).unwrap().ne(&src.fingerprint));
    for answer in [b"yes\n".as_slice(), b"", b" RESTORE\n"] {
        rejected(&data, &src.package(), answer, "确认口令");
    }
    {
        let _lock = DirectoryLock::try_acquire(&data.join("host.lock"), Some("test")).unwrap();
        rejected(&data, &src.package(), b"RESTORE\n", "锁");
    }
    let mismatch = src.root.sub("mismatch.bak");
    bundle(&src, &src.raw(), &mismatch, 8);
    rejected(&data, &mismatch, b"RESTORE\n", "版本");
    for (tag, sql, reason) in [
        (
            "broken",
            "UPDATE command_idempotency SET outcome_json='invalid' WHERE request_id='binding'",
            "迁移",
        ),
        (
            "cleanup",
            "CREATE TRIGGER prevent_clear BEFORE DELETE ON extension_policy BEGIN SELECT RAISE(ABORT,'test'); END;",
            "清理恢复库扩展授权失败",
        ),
    ] {
        let dir = TempTestDir::new(tag);
        let file = copy(&src, &dir);
        Connection::open(&file).unwrap().execute_batch(sql).unwrap();
        let package = dir.sub("fixture.bak");
        bundle(&src, &file, &package, 7);
        rejected(&data, &package, b"RESTORE\n", reason);
    }
    eprintln!(
        "DREG-011 backup_failed=1 migration_rollback=2 higher_version=1 terminal_refusals=3 locked=1 manifest=1 staged_failures=2 original_unchanged=true"
    );
}
