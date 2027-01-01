use crate::ipc::validate_af_unix_socket_path;
use std::io;
use std::path::Path;
use std::time::Duration;

pub use uds_windows::UnixStream as LocalStream;

pub fn connect_local(path: &Path, timeout: Duration) -> io::Result<LocalStream> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid AF_UNIX socket path");
    validate_af_unix_socket_path(path.to_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    let stream = LocalStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(stream)
}
