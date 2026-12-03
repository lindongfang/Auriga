use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use auriga_contract::codec::{FrameCodecError, read_frame};
use auriga_contract::{AccessScope, ServerFrame};
use auriga_platform::{PlatformError, lock::DirectoryLock};
use auriga_s1_topology_probe::{DeadlineReader, ProbeResult, connect, hello, send_hello};
use serde_json::json;

fn main() -> ProbeResult<()> {
    if env::var("AURIGA_S1_PROBE").as_deref() != Ok("1") {
        return Err("set AURIGA_S1_PROBE=1 via run-probe.py".into());
    }
    let mut args = env::args().skip(1);
    let mode = args.next();
    if mode.as_deref() == Some("sample-rss") {
        let pid: u32 = args.next().ok_or("expected root PID")?.parse()?;
        let sample = auriga_platform::s1_topology::sample_process_tree_rss(pid)?;
        println!(
            "{}",
            json!({
                "root_rss_bytes": sample.root_rss_bytes,
                "tree_rss_bytes": sample.tree_rss_bytes,
                "sampled_pids": sample.sampled_pids,
                "unavailable_pids": sample.unavailable_pids,
            })
        );
        return Ok(());
    }
    let root = env::var("AURIGA_S1_DATA")?;
    let data = Path::new(&root);
    if mode.as_deref() == Some("wait-stopped") {
        return wait_stopped(data);
    }
    if mode.as_deref() == Some("unmanaged") {
        let mut stream = connect(data)?;
        let welcome = hello(&mut stream, Instant::now() + Duration::from_secs(1))?;
        println!(
            "{}",
            json!({ "client_pid": std::process::id(), "granted_scope": welcome.granted_scope })
        );
        if welcome.granted_scope != AccessScope::LocalAdmin {
            return Err("non-desktop executable received unexpected access".into());
        }
        return Ok(());
    }

    let result = managed_connection_result(data)?;
    fs::write(
        data.join("managed-peer.json"),
        serde_json::to_vec(&json!({
            "client_pid": std::process::id(), "transport_result": result, "granted_scope": null,
        }))?,
    )?;
    let mut command =
        Command::new(env::var_os("AURIGA_S1_MOCK_ACP").ok_or("missing mock ACP executable")?);
    command.env("AURIGA_HOST_TEST_MOCK_ACP", "1");
    run_fixture(command)
}

fn wait_stopped(data: &Path) -> ProbeResult<()> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let lock_path = data.join("host.lock");
    loop {
        match DirectoryLock::try_acquire(&lock_path, None) {
            Ok(_lock) => return Ok(()),
            Err(PlatformError::LockContention { .. }) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(err) => return Err(err.into()),
        }
    }
}

fn managed_connection_result(data: &Path) -> ProbeResult<&'static str> {
    let mut stream = connect(data)?;
    if let Err(err) = send_hello(&mut stream) {
        if err
            .downcast_ref::<FrameCodecError>()
            .is_some_and(is_disconnected)
        {
            return Ok("disconnected_before_hello_write");
        }
        return Err(err);
    }
    match read_frame::<_, ServerFrame>(&mut DeadlineReader {
        stream: &mut stream,
        deadline: Instant::now() + Duration::from_secs(1),
    }) {
        Err(err) if is_disconnected(&err) => Ok("disconnected_without_welcome"),
        Err(err) => Err(err.into()),
        Ok(_) => Err("managed client unexpectedly got a protocol frame".into()),
    }
}

fn is_disconnected(err: &FrameCodecError) -> bool {
    matches!(err, FrameCodecError::Io(err) if matches!(err.kind(),
        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof | io::ErrorKind::NotConnected
    ) || err.raw_os_error() == Some(233))
}

#[cfg(unix)]
fn run_fixture(mut command: Command) -> ProbeResult<()> {
    use std::os::unix::process::CommandExt;
    Err(command.exec().into())
}

#[cfg(windows)]
fn run_fixture(mut command: Command) -> ProbeResult<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err("mock ACP fixture failed".into())
    }
}
