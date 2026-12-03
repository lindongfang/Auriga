use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::{DeadlineReader, ProbeResult, START_BUDGET, blob_io, command, hello, ms};
use auriga_contract::codec::{read_frame, write_frame};
use auriga_contract::{
    AccessScope, ClientFrame, CommandPayload, CommandResponse, ServerFrame, SessionCancelParams,
    SessionCreateParams, SessionPromptParams, SubscriptionTarget, WatchState, WatchTopic,
};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream};
use auriga_platform::lock::DirectoryLock;
use auriga_platform::{PlatformError, spawn_detached_daemon};
use serde_json::{Value, json};

pub fn run(
    webview_probe: impl FnOnce(Instant, &Path, bool) -> ProbeResult<Option<Value>>,
) -> ProbeResult<()> {
    let started = Instant::now();
    if env::var("AURIGA_S1_PROBE").as_deref() != Ok("1") {
        return Err("set AURIGA_S1_PROBE=1 via run-probe.py".into());
    }
    let phase = env::args().nth(1).ok_or("expected cold or reattach")?;
    let data = env::var("AURIGA_S1_DATA")?;
    let data = Path::new(&data);
    let daemon = env::var_os("AURIGA_S1_AURI").ok_or("missing AURIGA_S1_AURI")?;
    let (mut stream, spawned, attempts) = attach(data, Path::new(&daemon), started)?;
    let pid = stream.s1_server_pid()?;
    let handshake = Instant::now();
    let welcome = hello(&mut stream, started + START_BUDGET)?;
    let handshake_ms = ms(handshake.elapsed());
    let attach_ms = ms(started.elapsed());
    if welcome.granted_scope != AccessScope::LocalOwner {
        return Err(format!("desktop peer received {:?}", welcome.granted_scope).into());
    }
    let (task, blob, webview) = match phase.as_str() {
        "cold" => {
            let webview = webview_probe(started, data, true)?;
            (launch_task(&mut stream, data)?, None, webview)
        }
        "reattach" => {
            let blob = blob_io::run(data, &mut stream)?;
            let task = reattach_task(&mut stream, &env::var("AURIGA_S1_SESSION")?)?;
            let webview = webview_probe(started, data, false)?;
            (task, Some(blob), webview)
        }
        _ => return Err("expected cold or reattach".into()),
    };
    println!(
        "{}",
        json!({
            "desktop_peer_pid": std::process::id(),
            "daemon_pid": pid,
            "spawned_daemon_pid": spawned,
            "attach_attempts": attempts,
            "process_entry_to_welcome_ms": attach_ms,
            "hello_to_welcome_ms": handshake_ms,
            "granted_scope": welcome.granted_scope,
            "protocol_version": welcome.protocol_version,
            "task": task,
            "native_blob_io": blob,
            "webview": webview,
        })
    );
    Ok(())
}

fn attach(
    data: &Path,
    daemon: &Path,
    started: Instant,
) -> ProbeResult<(LocalOwnerStream, Option<u32>, u32)> {
    let endpoint = LocalOwnerEndpoint::for_data_dir(data)?;
    let mut last_connect_error = match LocalOwnerStream::s1_try_connect(&endpoint) {
        Ok(stream) => return Ok((stream, None, 1)),
        Err(error) => error,
    };

    let mut spawned = match DirectoryLock::try_acquire(&data.join("host.lock"), None) {
        Ok(lock) => {
            let exe = env::current_exe()?;
            auriga_platform::s1_topology::probe_desktop_executable(data, &exe)?;
            drop(lock);
            let args: Vec<OsString> = vec![
                "daemon".into(),
                "start".into(),
                "--foreground".into(),
                "--data-dir".into(),
                data.into(),
                "--s1-desktop-exe".into(),
                exe.into(),
            ];
            Some(spawn_detached_daemon(daemon, &args)?)
        }
        Err(PlatformError::LockContention { .. }) => None,
        Err(err) => return Err(err.into()),
    };
    let after_spawn_ms = ms(started.elapsed());
    let deadline = started + START_BUDGET;
    let mut delay = Duration::from_millis(5);
    let mut attempts = 1;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let last_os_error = match last_connect_error {
                PlatformError::Io { source, .. } => source.raw_os_error(),
                _ => None,
            };
            eprintln!(
                "S1 Owner: attempts={attempts} after_spawn_ms={after_spawn_ms:.3} last_os_error={last_os_error:?}"
            );
            if let Some(mut child) = spawned {
                child.kill()?;
                child.wait()?;
            }
            return Err("daemon Owner channel did not open within 1000 ms".into());
        }
        thread::sleep(delay.min(remaining));
        if Instant::now() >= deadline {
            continue;
        }
        attempts += 1;
        match LocalOwnerStream::s1_try_connect(&endpoint) {
            Ok(stream) => {
                let pid = spawned.as_ref().map(std::process::Child::id);
                return Ok((stream, pid, attempts));
            }
            Err(error) => last_connect_error = error,
        }
        if let Some(child) = spawned.as_mut()
            && let Some(status) = child.try_wait()?
        {
            return Err(format!("daemon exited while attaching: {status}").into());
        }
        delay = (delay * 2).min(Duration::from_millis(80));
    }
}

fn launch_task(stream: &mut LocalOwnerStream, data: &Path) -> ProbeResult<Value> {
    let response = command(
        stream,
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: data
                .join("workspace")
                .into_os_string()
                .into_string()
                .map_err(|_| "invalid fixture workspace")?,
            harness_id: "codex".to_owned(),
            title: None,
        }),
    )?;
    let CommandResponse::SessionCreate(created) = response else {
        return Err("expected SessionCreate reply".into());
    };
    let response = command(
        stream,
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: created.session_id.clone(),
            text: "[SLOW_CANCEL] S1 continuity".to_owned(),
            attachment_blob_ids: Vec::new(),
        }),
    )?;
    let CommandResponse::SessionPrompt(accepted) = response else {
        return Err("expected SessionPrompt reply".into());
    };
    let active = watch_task(stream, &created.session_id, true)?;
    Ok(
        json!({ "session_id": active.session_id, "generation": active.generation,
        "run_id_at_start": accepted.run_id, "is_running": active.is_running }),
    )
}

fn reattach_task(stream: &mut LocalOwnerStream, session_id: &str) -> ProbeResult<Value> {
    let active = watch_task(stream, session_id, true)?;
    let response = command(
        stream,
        CommandPayload::SessionCancel(SessionCancelParams {
            session_id: session_id.to_owned(),
        }),
    )?;
    let CommandResponse::SessionCancel(ack) = response else {
        return Err("expected SessionCancel reply".into());
    };
    if !ack.accepted {
        return Err("daemon refused to cancel the resumed task".into());
    }
    let completed = watch_task(stream, session_id, false)?;
    Ok(
        json!({ "session_id": active.session_id, "generation": active.generation,
        "is_running": active.is_running, "cancel_accepted": ack.accepted,
        "is_running_after_cancel": completed.is_running }),
    )
}

fn watch_task(
    stream: &mut LocalOwnerStream,
    session_id: &str,
    running: bool,
) -> ProbeResult<auriga_contract::SessionSummary> {
    let subscription_id = if running { "active" } else { "completed" }.to_owned();
    write_frame(
        stream,
        &ClientFrame::Subscribe {
            subscription_id: subscription_id.clone(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        },
    )?;
    let mut reader = DeadlineReader {
        stream,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    loop {
        if let ServerFrame::WatchUpdate {
            subscription_id: update,
            state: WatchState::SessionsSummary(items),
            ..
        } = read_frame(&mut reader)?
            && update == subscription_id
            && let Some(item) = items
                .into_iter()
                .find(|item| item.session_id == session_id && item.is_running == running)
        {
            return Ok(item);
        }
    }
}
