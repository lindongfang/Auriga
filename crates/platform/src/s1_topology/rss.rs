use std::collections::BTreeSet;
use std::io;

use crate::{PlatformError, sample_process_metrics};

/// One point-in-time sum of individual process working sets. Shared pages can be counted twice.
#[derive(Debug)]
pub struct ProcessTreeRss {
    /// Shell RSS, even when it has no visible window.
    pub root_rss_bytes: u64,
    /// Shell RSS plus RSS of all successfully sampled descendants in the process snapshot.
    pub tree_rss_bytes: u64,
    /// PIDs included in the total, including the root.
    pub sampled_pids: Vec<u32>,
    /// Snapshot descendants that exited or denied access before their RSS could be read.
    pub unavailable_pids: Vec<u32>,
}

/// Takes a process-tree snapshot rooted at `root_pid` and samples its RSS.
///
/// # Errors
///
/// Returns an error if the OS process list or the root process's own RSS is unavailable.
pub fn sample_process_tree_rss(root_pid: u32) -> Result<ProcessTreeRss, PlatformError> {
    let parents =
        process_parents().map_err(|err| PlatformError::io("snapshot process parents", err))?;
    let root_rss_bytes = sample_process_metrics(root_pid)?.rss_bytes;
    let mut result = ProcessTreeRss {
        root_rss_bytes,
        tree_rss_bytes: root_rss_bytes,
        sampled_pids: vec![root_pid],
        unavailable_pids: Vec::new(),
    };
    let mut seen = BTreeSet::from([root_pid]);
    let mut pending = vec![root_pid];
    while let Some(parent) = pending.pop() {
        for &(pid, actual_parent) in &parents {
            if actual_parent != parent || !seen.insert(pid) {
                continue;
            }
            pending.push(pid);
            match sample_process_metrics(pid) {
                Ok(metrics) => {
                    result.tree_rss_bytes += metrics.rss_bytes;
                    result.sampled_pids.push(pid);
                }
                Err(_) => result.unavailable_pids.push(pid),
            }
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn process_parents() -> io::Result<Vec<(u32, u32)>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    // SAFETY: the flags request a process table; the second parameter is ignored with this flag.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Tool Help returned a valid, owned handle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let handle = snapshot.as_raw_handle();
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).map_err(io::Error::other)?,
        ..PROCESSENTRY32W::default()
    };
    // SAFETY: the snapshot lives for this loop and `entry` is writable with the required size set.
    if unsafe { Process32FirstW(handle, &raw mut entry) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut parents = Vec::new();
    loop {
        parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
        // SAFETY: same live snapshot and correctly sized entry as in Process32FirstW.
        if unsafe { Process32NextW(handle, &raw mut entry) } == 0 {
            let error = io::Error::last_os_error();
            if error
                .raw_os_error()
                .and_then(|code| u32::try_from(code).ok())
                == Some(ERROR_NO_MORE_FILES)
            {
                return Ok(parents);
            }
            return Err(error);
        }
    }
}

#[cfg(unix)]
fn process_parents() -> io::Result<Vec<(u32, u32)>> {
    use std::process::{Command, Stdio};

    let ps = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid="])
        .env("LC_ALL", "C")
        .stdout(Stdio::piped())
        .spawn()?;
    let ps_pid = ps.id();
    let output = ps.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other("ps did not return a process list"));
    }
    String::from_utf8(output.stdout)
        .map_err(io::Error::other)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .try_fold(Vec::new(), |mut parents, line| {
            let mut fields = line.split_whitespace();
            let parse = |field: Option<&str>| {
                field
                    .and_then(|value| value.parse::<u32>().ok())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "ps process identifier")
                    })
            };
            let pid = parse(fields.next())?;
            let parent = parse(fields.next())?;
            if pid != ps_pid {
                parents.push((pid, parent));
            }
            Ok(parents)
        })
}
