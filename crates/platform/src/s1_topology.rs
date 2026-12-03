//! S1-only process image inspection. The Owner listener checks the caller's user and
//! managed process tree before the host performs this additional check.

use std::io;
use std::path::{Path, PathBuf};

use crate::{PlatformError, paths::canonicalize_workspace_path};

mod rss;
pub use rss::{ProcessTreeRss, sample_process_tree_rss};

/// Resolve the desktop allowlist only for a fresh S1 data root under the OS temp directory.
///
/// # Errors
///
/// Returns an error for missing, non-absolute or non-isolated inputs.
pub fn probe_desktop_executable(data: &Path, exe: &Path) -> Result<PathBuf, PlatformError> {
    let parent = canonicalize_workspace_path(&std::env::temp_dir())?;
    let canonical_data = canonicalize_workspace_path(data)?;
    let isolated = canonical_data.parent() == Some(parent.as_path())
        && canonical_data
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.strip_prefix("auriga-s1-").is_some_and(|suffix| {
                    suffix.len() == 16 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
            });
    if !isolated || !data.is_absolute() || !exe.is_absolute() {
        return Err(PlatformError::InvalidPath {
            context: "S1 requires an isolated temporary data root and an absolute executable",
        });
    }
    canonicalize_workspace_path(exe)
}

/// Resolve the physical executable image path for a PID obtained from a live local transport.
///
/// # Errors
///
/// Returns an error if the image cannot be queried or canonicalized.
pub fn executable_path(pid: u32) -> Result<PathBuf, PlatformError> {
    let image =
        process_image(pid).map_err(|err| PlatformError::io("read S1 process image", err))?;
    canonicalize_workspace_path(&image)
}

#[cfg(windows)]
fn process_image(pid: u32) -> io::Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    // SAFETY: OpenProcess takes an integer PID and returns an owned handle on success.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `process` is a valid owned handle and the buffer is writable for `len` UTF-16 units.
    let _process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut len = 32_768u32;
    let mut image = vec![0u16; len as usize];
    if unsafe { QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &raw mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    image.truncate(len as usize);
    Ok(PathBuf::from(OsString::from_wide(&image)))
}

#[cfg(target_os = "linux")]
fn process_image(pid: u32) -> io::Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe"))
}

#[cfg(target_os = "macos")]
fn process_image(pid: u32) -> io::Result<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    let pid = i32::try_from(pid).map_err(io::Error::other)?;
    let mut image = vec![0; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = u32::try_from(image.len()).map_err(io::Error::other)?;
    // SAFETY: `image` is writable for `len` bytes; the kernel uses `pid` only as a lookup key.
    if unsafe { libc::proc_pidpath(pid, image.as_mut_ptr().cast(), len) } <= 0 {
        return Err(io::Error::last_os_error());
    }
    let path = CStr::from_bytes_until_nul(&image).map_err(io::Error::other)?;
    Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
}
