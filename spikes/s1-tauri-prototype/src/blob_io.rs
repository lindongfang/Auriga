use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use auriga_contract::{CommandPayload, CommandResponse, EmptyCommandParams};
use auriga_platform::ipc::LocalOwnerStream;
use serde_json::{Value, json};

use crate::{ProbeResult, command, ms};

const CHUNK: usize = 1024 * 1024;
const START: u8 = 3;
const END: u8 = 27;

pub(crate) fn open_readonly_blob(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        const FILE_SHARE_DELETE: u32 = 0x4;
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    options.open(path)
}

pub fn run(data: &Path, stream: &mut LocalOwnerStream) -> ProbeResult<Value> {
    let path = data.join("blobs").join("s1-sample.bin");
    let mut file = open_readonly_blob(&path)?;
    let (first_read, started_reading) = mpsc::sync_channel(1);
    let (half_read, reading) = mpsc::sync_channel(1);
    let (release, released) = mpsc::channel();
    let (rpc_ms, active_sessions, overlap_ms, read_ms) =
        thread::scope(|scope| -> ProbeResult<_> {
            let reader = scope.spawn(move || -> Result<_, String> {
                file.seek(SeekFrom::Start(u64::from(START) * CHUNK as u64))
                    .map_err(|err| err.to_string())?;
                let mut buf = vec![0; CHUNK];
                let mut active_read = Duration::ZERO;
                first_read
                    .send(Instant::now())
                    .map_err(|err| err.to_string())?;
                for expected in START..END {
                    if expected == (START + END) / 2 {
                        half_read
                            .send(Instant::now())
                            .map_err(|err| err.to_string())?;
                        released
                            .recv_timeout(Duration::from_secs(6))
                            .map_err(|err| err.to_string())?;
                    }
                    let started = Instant::now();
                    read_chunk(&mut file, &mut buf, expected)?;
                    active_read += started.elapsed();
                }
                Ok(ms(active_read))
            });
            let rpc_and_delete = (|| -> ProbeResult<_> {
                let first_read = started_reading.recv_timeout(Duration::from_secs(5))?;
                let started = Instant::now();
                let response = command(stream, CommandPayload::HostStatus(EmptyCommandParams {}))?;
                let rpc_done = Instant::now();
                let CommandResponse::HostStatus(status) = response else {
                    return Err("expected HostStatus during open Blob read".into());
                };
                let read_midpoint = reading.recv_timeout(Duration::from_secs(5))?;
                let overlap = rpc_done
                    .min(read_midpoint)
                    .saturating_duration_since(started.max(first_read));
                fs::remove_file(&path)?;
                Ok((ms(rpc_done - started), status.active_sessions, ms(overlap)))
            })();
            let _ = release.send(());
            let (rpc_ms, active_sessions, overlap_ms) = rpc_and_delete?;
            let read_ms = reader.join().map_err(|_| "Blob reader panicked")??;
            Ok((rpc_ms, active_sessions, overlap_ms, read_ms))
        })?;
    Ok(json!({
        "range_start": usize::from(START) * CHUNK,
        "range_end_inclusive": usize::from(END) * CHUNK - 1,
        "bytes_verified": usize::from(END - START) * CHUNK,
        "read_and_validation_ms": read_ms,
        "host_status_ms_during_open_range": rpc_ms,
        "read_and_control_overlap_ms": overlap_ms,
        "host_active_sessions": active_sessions,
        "removed_while_open": true,
        "remaining_range_read_after_remove": true,
        "share_mode": if cfg!(windows) { "FILE_SHARE_READ | FILE_SHARE_DELETE" } else { "POSIX unlink" },
    }))
}

fn read_chunk(file: &mut impl Read, buf: &mut [u8], expected: u8) -> Result<(), String> {
    file.read_exact(buf).map_err(|err| err.to_string())?;
    if buf.iter().any(|byte| *byte != expected) {
        return Err("Blob fixture bytes differed from the requested range".to_owned());
    }
    Ok(())
}
