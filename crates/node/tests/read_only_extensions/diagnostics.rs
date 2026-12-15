//! 真实进程级日志器只安装一次。两序各自运行，轮转前后都要检查。
use super::*;
use auriga_control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter, init_host_logging};
use std::path::Path;

const CHILD: &str = "AURIGA_TEST_DREG_LOG_ORDER";
const CASE: &str = "dual::authorization::dreg_002_003_owner_approves_while_events_remain_minimal";
const PHASES: [(&str, &str); 3] = [
    ("runtime", "Auriga 无头守护宿主初始化完成"),
    ("extensions", "扩展事件入队失败，会话继续"),
    ("runtime", "Auriga 无头守护宿主已完成五步确定性停机"),
];

pub(super) async fn run() {
    if let Some(value) = std::env::var_os(CHILD) {
        let first = if value == "Factory" {
            First::Factory
        } else {
            assert!(value.eq("Subscriber"), "unexpected registration order");
            First::Subscriber
        };
        tokio::time::timeout(Duration::from_secs(60), exercise(first))
            .await
            .expect("DREG-003 isolated host");
        eprintln!("DREG-003 complete {first:?}");
        return;
    }
    for first in ORDERS {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CASE, "--test-threads=1", "--nocapture"])
            .env(CHILD, format!("{first:?}"))
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        minimal(&err);
        minimal(&out);
        let done = format!("DREG-003 complete {first:?}");
        assert!(
            output.status.success()
                && out.contains("1 passed")
                && err.lines().filter(|s| *s == done).count() == 1,
            "DREG-003 isolated run failed {first:?} code={:?} recorded={} fault={} closed={}",
            output.status.code(),
            err.contains("recorded"),
            err.contains("fault-checked"),
            err.contains("closed-writer")
        );
        let mut results = err
            .lines()
            .filter_map(|s| s.strip_prefix("DREG-003 recorded "));
        let counts = results.next().expect("diagnostic sample missing");
        assert!(results.next().is_none());
        assert!(counts.eq("started=1 worker=1 stopped=1 markers=0"));
        eprintln!("DREG-003 {first:?} isolated=1 {counts}");
    }
}

pub(super) fn install(root: &TempTestDir) -> RotatingLogWriter {
    // 前五行均须真实交付，第六次以同一提供者为目标触发入队失败。
    let dir = root.sub("data");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("control.db");
    SqliteControlStore::open(&path, ControlStoreConfig::default())
        .unwrap()
        .shutdown()
        .unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER dreg_fault AFTER INSERT ON extension_delivery
        WHEN NEW.id='observer' AND (SELECT count(*) FROM extension_delivery WHERE id=NEW.id)>5
        BEGIN SELECT RAISE(ABORT,'dreg-error-S79'); END;",
        )
        .unwrap();
    let mut cfg = RotatingLogConfig::for_dir(root.sub("logs"));
    cfg.max_file_bytes = 512;
    cfg.max_rotated_files = 64;
    init_host_logging(cfg, false, Some("info"))
}

pub(super) async fn fault(root: &TempTestDir, host: &HeadlessHost, o: &mut Owner, pair: &Pair) {
    assert_eq!(o.status(ID).await.enqueue_errors, 0);
    let sid = o
        .prompt_via(root, "diagnostic-fault", "additional", ID)
        .await;
    o.state(&sid, false, 0).await;
    tokio::time::timeout(WAIT, async {
        while o.status(ID).await.enqueue_errors == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("enqueue fault");
    let status = o.status(ID).await;
    assert_eq!(
        (status.enqueue_errors, status.received, status.pending),
        (1, 5, 0)
    );
    let db = backup(root, host, "after-fault");
    assert_delivered(&db, &pair.sink.events(), &pair.peer.events());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM extension_delivery WHERE id=?1",
            [ID],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        5
    );
    let workers = pair.workers.lock().unwrap();
    assert_eq!(workers.len(), 6);
    assert_ne!(workers.last(), Some(&std::thread::current().id()));
    eprintln!("DREG-003 fault-checked");
}

fn counts(s: &str) -> [usize; 4] {
    let [started, worker, stopped] = PHASES.map(|(source, label)| {
        let target = format!("::{source}:");
        s.lines()
            .filter(|line| {
                line.contains("auriga_node::") && line.contains(&target) && line.contains(label)
            })
            .count()
    });
    let markers = MARKERS.iter().filter(|m| s.contains(**m)).count();
    [started, worker, stopped, markers]
}

fn inspect(s: &str) -> bool {
    counts(s) == [1, 1, 1, 0]
}

fn collect(dir: &Path, log: &mut String) {
    for f in fs::read_dir(dir).unwrap() {
        let f = f.unwrap();
        let kind = f.file_type().unwrap();
        if kind.is_dir() {
            collect(&f.path(), log);
        } else {
            assert!(kind.is_file());
            log.push_str(&fs::read_to_string(f.path()).unwrap());
            log.push('\n');
        }
    }
}
pub(super) fn verify(root: &TempTestDir, writer: &RotatingLogWriter) {
    writer.close_and_disable();
    eprintln!("DREG-003 closed-writer");
    let mut log = String::new();
    collect(&root.sub("logs"), &mut log);
    let [started, worker, stopped, markers] = counts(&log);
    assert_eq!(markers, 0, "unexpected diagnostic marker");
    assert_eq!(
        [started, worker, stopped],
        [1, 1, 1],
        "diagnostic stage missing or repeated"
    );
    for (_, label) in PHASES {
        assert!(!inspect(&log.replace(label, "")));
    }
    for marker in MARKERS {
        assert!(!inspect(&format!("{log}{marker}")));
    }
    eprintln!(
        "DREG-003 recorded started={started} worker={worker} stopped={stopped} markers={markers}"
    );
}

#[test]
fn dreg_003_requires_real_diagnostic_stages() {
    for input in ["", "older unrelated entries", "DREG-003 recorded"] {
        assert!(!inspect(input));
    }
    let test_only = PHASES
        .map(|(source, label)| format!("test::{source}: {label}"))
        .join("\n");
    assert!(!inspect(&test_only));
}
