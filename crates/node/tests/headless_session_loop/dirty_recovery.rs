//! DAEM-005 进程外证据。恢复前只读查询不会执行展示库的正常关闭清理。
use super::*;
use auriga_protocol::{HostStatusSnapshot, TimelineGeneration};
use support::process_identity::{self, Launch, Snapshot};

pub(super) async fn status(root: &Path) -> HostStatusSnapshot {
    assert!(DirectoryLock::try_acquire(&root.join("host.lock"), None).is_err());
    let ep = LocalOwnerEndpoint::for_data_dir(root).expect("owner endpoint");
    #[cfg(unix)]
    assert!(ep.unix_socket_path().as_os_str().len() < 104);
    // 同进程重启后，管理请求也要让出当前线程供宿主调度。
    let response = tokio::task::spawn_blocking(move || {
        execute_local_admin_rpc(
            &ep,
            CommandPayload::HostStatus(EmptyCommandParams {}),
            Duration::from_secs(2),
        )
    })
    .await
    .expect("status task");
    let Ok(CommandResponse::HostStatus(reply)) = response else {
        panic!("缺少真实管理状态回执");
    };
    assert!(
        !reply.node_id.is_empty()
            && reply
                .identity_fingerprint
                .as_ref()
                .is_some_and(|f| !f.is_empty())
    );
    assert_eq!(reply.protocol_version, auriga_protocol::PROTOCOL_VERSION);
    assert_eq!(reply.product_version, env!("CARGO_PKG_VERSION"));
    assert_ne!(
        reply.key_protection,
        auriga_protocol::KeyProtectionLevel::Unknown
    );
    assert!(!reply.remote_gateway_enabled);
    reply
}

// 原故障仍须失败。用同一受管启动入口和普通/扩展目录分别定位 Windows 错误。
#[cfg(windows)]
pub(super) fn check_cwd(exe: &Path, root: &Path, short: &Path) {
    use auriga_platform::{
        PlatformError,
        process::{ManagedProcessRegistry, ManagedProcessSpec},
    };
    use std::os::windows::ffi::OsStrExt;
    let registry = ManagedProcessRegistry::new();
    let extended = fs::canonicalize(root).expect("data directory");
    for (label, dir) in [
        ("control", short),
        ("workspace", root),
        ("extended", &extended),
    ] {
        let mut spec = ManagedProcessSpec::new(exe);
        spec.cwd = Some(dir.to_owned());
        spec.env_overrides
            .insert("AURIGA_HOST_TEST_MOCK_ACP".into(), "1".into());
        let len = dir.as_os_str().encode_wide().count();
        match registry.spawn(&spec) {
            Ok(mut group) => {
                let exit = group
                    .wait_timeout(Duration::from_secs(2))
                    .expect("wait controlled probe");
                if exit.is_none() {
                    group
                        .terminate_and_wait(Duration::from_secs(2))
                        .expect("probe cleanup");
                }
                eprintln!("DAEM-005 cwd={label} utf16={len} started=true exit={exit:?}");
            }
            Err(PlatformError::Io { context, source }) => {
                let create = context.contains("CreateProcessW");
                eprintln!(
                    "DAEM-005 cwd={label} utf16={len} create={create} os={:?}",
                    source.raw_os_error()
                );
            }
            Err(_) => eprintln!("DAEM-005 cwd={label} utf16={len} started=false other=true"),
        }
    }
}

pub(super) fn active_launches(ids_out: &Path) -> Vec<Launch> {
    let launches = process_identity::read_pid_log(&ids_out.with_added_extension("pids"));
    process_identity::report("DAEM-005", &launches);
    let running = Snapshot::read(&launches).expect("live processes");
    assert!(
        launches.iter().any(|&child| running.confirms(child)),
        "A 缺少活跃替身"
    );
    launches
}

pub(super) fn confirm_reaped(launches: &[Launch]) {
    let end = Instant::now() + Duration::from_secs(5);
    while !Snapshot::read(launches)
        .expect("processes")
        .remaining(launches)
        .is_empty()
    {
        assert!(Instant::now() < end, "工作进程退出后替身仍存活");
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn read_points(
    root: &Path,
    ids_out: &Path,
    sessions: [&str; 2],
) -> [StreamResumeCursor; 2] {
    let saved = fs::read_to_string(ids_out.with_added_extension("points")).expect("live points");
    let mut expected = saved.lines();
    let path = root.join("transcript.db");
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    #[cfg(windows)]
    let conn = rusqlite::Connection::open_with_flags_and_vfs(
        fs::canonicalize(&path).expect("existing transcript"),
        flags,
        c"win32-longpath",
    );
    #[cfg(not(windows))]
    let conn = rusqlite::Connection::open_with_flags(path, flags);
    let conn = conn.expect("readonly probe transcript.db");
    assert!(conn.is_readonly(rusqlite::MAIN_DB).expect("read flags"));
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM active_dirty_sessions", [], |r| {
            r.get(0)
        })
        .expect("dirty count");
    assert_eq!(count, 1);
    let cursors = sessions.map(|sid| {
        let (token, seq, dirty): (String, i64, bool) = conn.query_row(
            "SELECT generation,last_event_seq,EXISTS(SELECT 1 FROM active_dirty_sessions WHERE root_session_id=?1)
             FROM transcript_sessions WHERE root_session_id=?1",
            [sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).expect("dirty flag and persisted point");
        assert_eq!(dirty, sid == sessions[0], "只有 A 应为脏");
        assert!(seq > 0 && expected.next().is_some_and(|point| point == format!("{token} {seq}")),
            "持久水位必须与崩溃前实测值一致");
        StreamResumeCursor {
            generation: TimelineGeneration::decode_token(&token).expect("generation"),
            last_event_seq: u64::try_from(seq).expect("positive watermark"),
        }
    });
    assert!(expected.next().is_none());
    cursors
}
