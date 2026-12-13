//! 短命令同步捕获。单线程交替读两条管道，避免取消时遗留阻塞读线程。
use super::SpawnedManagedProcess;
use std::{
    fs::File,
    io::{self, Read},
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Eq)]
pub enum CaptureError {
    Failed,
    Timeout,
    Overflow,
    Cancelled,
}
pub struct CaptureResult {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Option<Vec<u8>>,
}

#[cfg(windows)]
fn poll_read(file: &mut File, buf: &mut [u8]) -> io::Result<Option<usize>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut available = 0;
    // SAFETY: 文件独占管道读端，仅读取可用字节数。
    if unsafe {
        PeekNamedPipe(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &raw mut available,
            std::ptr::null_mut(),
        )
    } == 0
    {
        let err = io::Error::last_os_error();
        return if err.kind() == io::ErrorKind::BrokenPipe {
            Ok(Some(0))
        } else {
            Err(err)
        };
    }
    if available == 0 {
        return Ok(None);
    }
    let n = buf.len().min(available as usize);
    file.read(&mut buf[..n]).map(Some)
}
#[cfg(unix)]
fn poll_read(file: &mut File, buf: &mut [u8]) -> io::Result<Option<usize>> {
    use std::os::fd::AsRawFd;
    let mut fd = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: 独占读取，零等待检查单个存活描述符。
    match unsafe { libc::poll(&raw mut fd, 1, 0) } {
        0 => Ok(None),
        -1 => Err(io::Error::last_os_error()),
        _ => file.read(buf).map(Some),
    }
}
fn drain(pipe: &mut Option<File>, bytes: &mut Vec<u8>, limit: usize) -> Result<bool, CaptureError> {
    let Some(file) = pipe else { return Ok(false) };
    let mut buf = [0; 16384];
    match poll_read(file, &mut buf).map_err(|_| CaptureError::Failed)? {
        None => Ok(false),
        Some(0) => {
            *pipe = None;
            Ok(false)
        }
        Some(n) => {
            let keep = n.min((limit + 1).saturating_sub(bytes.len()));
            bytes.extend_from_slice(&buf[..keep]);
            Ok(true)
        }
    }
}
impl SpawnedManagedProcess {
    #[cfg(unix)]
    fn exited(&self) -> Result<Option<i32>, CaptureError> {
        // SAFETY: waitid 写入初始化为零的 siginfo，WNOWAIT 保留组长到整组回收。
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            if libc::waitid(
                libc::P_PID,
                self.group.pid,
                &raw mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            ) != 0
            {
                return Err(CaptureError::Failed);
            }
            Ok((info.si_pid() != 0).then(|| {
                if info.si_code == libc::CLD_EXITED {
                    info.si_status()
                } else {
                    -1
                }
            }))
        }
    }
    #[cfg(windows)]
    fn exited(&mut self) -> Result<Option<i32>, CaptureError> {
        self.group.try_wait().map_err(|_| CaptureError::Failed)
    }
    /// # Errors
    /// 超时、取消、读管或回收失败时不交付部分结果。
    pub fn capture(
        mut self,
        deadline: Instant,
        grace: Duration,
        limit: usize,
        cancel: impl Fn() -> bool,
    ) -> Result<CaptureResult, CaptureError> {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut exit = None;
        #[cfg(windows)]
        let mut writers_exited = false;
        let result = (|| loop {
            if cancel() {
                return Err(CaptureError::Cancelled);
            }
            let progress = drain(&mut self.stdout, &mut stdout, limit)?
                | drain(&mut self.stderr, &mut stderr, limit)?;
            if stdout.len() > limit {
                return Err(CaptureError::Overflow);
            }
            let now = Instant::now();
            if exit.is_none() {
                exit = self.exited()?.map(|code| (code, now + grace));
            }
            if let Some((code, end)) = exit {
                if self.stdout.is_none() && self.stderr.is_none() {
                    return Ok(code);
                }
                #[cfg(windows)]
                {
                    // 并行启动的非受管程序可能意外继承写端。Job 确认归零后再轮询
                    // 一次，两路都没有剩余字节才完成，不能仅凭组长退出接受前缀。
                    if writers_exited && !progress {
                        return Ok(code);
                    }
                    writers_exited = super::is_windows_job_empty(&self.group.job);
                }
                if now >= end {
                    return Err(CaptureError::Timeout);
                }
            } else if now >= deadline {
                return Err(CaptureError::Timeout);
            }
            if !progress {
                std::thread::sleep(Duration::from_millis(1));
            }
        })();
        #[cfg(unix)]
        // SAFETY: 尚未 wait 组长，覆盖已主动关闭探测管道的后代。
        unsafe {
            libc::kill(-self.group.pgid, libc::SIGKILL);
        }
        self.group
            .terminate_and_wait(Duration::from_secs(2))
            .map_err(|_| CaptureError::Failed)?;
        Ok(CaptureResult {
            exit_code: result?,
            stdout,
            stderr: (stderr.len() <= limit).then_some(stderr),
        })
    }
}
