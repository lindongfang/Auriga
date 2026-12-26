//! 桌面进程拥有过滤器、订阅器和写入句柄。
use auriga_platform::{
    redaction::redact_sensitive_text,
    rotation::{RotatingFile, Rotation},
};
use std::{
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

fn rotation(dir: &Path) -> Rotation {
    Rotation {
        dir: dir.to_owned(),
        file_name: "auriga.log".into(),
        max_file_bytes: 10 * 1024 * 1024,
        retention_days: 7,
        max_rotated_files: 10,
    }
}

fn targets(raw: Option<&str>) -> Targets {
    raw.map(str::trim)
        .filter(|v| !v.is_empty())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| Targets::new().with_default(tracing::Level::INFO))
}

// 桌面日志在调用线程同步落盘。只用本线程当前事件的写入结果判断是否已有反馈。
#[cfg(windows)]
thread_local! {
    static STARTUP_WRITTEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(windows)]
#[must_use]
pub fn startup_error_written(emit: impl FnOnce()) -> bool {
    STARTUP_WRITTEN.set(false);
    emit();
    STARTUP_WRITTEN.replace(false)
}

#[derive(Clone)]
struct Writer(Arc<Mutex<RotatingFile>>);
impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let safe = redact_sensitive_text(&String::from_utf8_lossy(buf));
        self.0
            .lock()
            .map_err(|_| io::Error::other("日志锁中毒"))?
            .append(safe.as_bytes())?;
        #[cfg(windows)]
        STARTUP_WRITTEN.set(true);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("日志锁中毒"))?
            .flush()
    }
}

/// 桌面退出时释放文件。订阅器保留的写入器不能重新打开它。
pub struct DesktopLog {
    file: Arc<Mutex<RotatingFile>>,
}
impl Drop for DesktopLog {
    fn drop(&mut self) {
        self.file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .close();
    }
}

fn install(config: Rotation) -> DesktopLog {
    let filter = targets(std::env::var("RUST_LOG").ok().as_deref());
    let writer = Writer(Arc::new(Mutex::new(RotatingFile::new(config))));
    let handle = DesktopLog {
        file: Arc::clone(&writer.0),
    };
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_target(true);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .try_init();
    handle
}

/// 在桌面启动时调用一次，已有全局订阅器时不替换它。
#[must_use]
pub fn init_desktop_logging(dir: &Path) -> DesktopLog {
    install(rotation(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_node::test_support::logging as node;
    use std::{
        fs,
        process::Command,
        time::{Duration, SystemTime},
    };

    const CHILD: &str = "AURIGA_LOG_TEST_CHILD";
    const TEST: &str = "logging::tests::logging_entry_points";
    fn clean(text: &str) {
        for secret in [
            "sk-secret-value-99999999",
            "SECRET_CODE_123",
            "SECRET_STATE",
        ] {
            assert!(!text.contains(secret), "sensitive marker leaked");
        }
    }

    // 每种过滤规则使用独立进程，避免改写测试运行器的环境和全局订阅器。
    #[test]
    fn logging_entry_points() {
        if let Ok(entry) = std::env::var(CHILD) {
            run_entry(&entry);
            return;
        }
        for app in ["node", "desktop"] {
            for filter in [None, Some("info,elp_probe=debug"), Some("bad=not_a_level")] {
                let mut child = Command::new(std::env::current_exe().expect("exe"));
                child
                    .args(["--exact", TEST, "--nocapture"])
                    .env(CHILD, app)
                    .env_remove("RUST_LOG");
                if let Some(value) = filter {
                    child.env("RUST_LOG", value);
                }
                let out = child.output().expect("isolated logging");
                let stderr = String::from_utf8_lossy(&out.stderr);
                clean(&stderr);
                assert!(out.status.success(), "logging child {app} failed: {stderr}");
                assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
                assert_eq!(stderr.contains("visible-event"), app == "node");
            }
        }
    }

    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn run_entry(app: &str) {
        let root = std::env::temp_dir().join(format!("auriga-entry-{}-{app}", std::process::id()));
        fs::create_dir(&root).expect("isolated dir");
        let _fixture = Fixture(root.clone());
        let unrelated = root.join("auriga.log.notes");
        fs::File::create(&unrelated)
            .expect("user file")
            .set_modified(SystemTime::now() - Duration::from_hours(8 * 24))
            .expect("mtime");
        let old = root.join("auriga.log.1.1");
        fs::File::create(&old)
            .expect("archive")
            .set_modified(SystemTime::now() - Duration::from_hours(8 * 24))
            .expect("mtime");
        let elevated = std::env::var("RUST_LOG").is_ok_and(|s| s.contains("=debug"));
        let close: Box<dyn FnOnce()> = if app == "node" {
            let mut cfg = node::RotatingLogConfig::for_dir(&root);
            assert_eq!(
                (
                    cfg.max_file_bytes,
                    cfg.retention_days,
                    cfg.max_rotated_files
                ),
                (10 * 1024 * 1024, 7, 10)
            );
            cfg.max_file_bytes = 180;
            let writer = node::init_host_logging(cfg, true, None);
            let summary = writer.log_level_summary();
            assert_eq!(summary.log_level_elevated, elevated);
            assert_eq!(
                summary.effective_log_level,
                if elevated {
                    auriga_protocol::HostLogLevel::Debug
                } else {
                    auriga_protocol::HostLogLevel::Info
                }
            );
            assert!(!format!("{summary:?}").contains("elp_probe"));
            Box::new(move || writer.close_and_disable())
        } else {
            let mut cfg = rotation(&root);
            assert_eq!(
                (
                    cfg.max_file_bytes,
                    cfg.retention_days,
                    cfg.max_rotated_files
                ),
                (10 * 1024 * 1024, 7, 10)
            );
            cfg.max_file_bytes = 180;
            let handle = install(cfg);
            Box::new(move || drop(handle))
        };
        for i in 0..20 {
            tracing::info!(target:"elp_probe","visible-event {i} sk-secret-value-99999999 https://auth.example.com/oauth?code=SECRET_CODE_123&state=SECRET_STATE");
        }
        tracing::debug!(target:"elp_probe","filtered-event");
        assert!(!old.exists());
        assert!(unrelated.is_file(), "unrelated file removed by rotation");
        fs::remove_file(unrelated).expect("fixture");
        let mut output = String::new();
        let files = fs::read_dir(&root)
            .expect("logs")
            .collect::<Result<Vec<_>, _>>()
            .expect("entries");
        assert_eq!(files.len(), 11);
        for file in files {
            let text = fs::read_to_string(file.path()).expect("log");
            clean(&text);
            output.push_str(&text);
        }
        assert!(output.contains("visible-event"));
        assert_eq!(output.contains("filtered-event"), elevated);
        close();
        fs::remove_file(root.join("auriga.log")).expect("closed");
        tracing::info!(target:"elp_probe","late");
        assert!(!root.join("auriga.log").exists());
    }
}
