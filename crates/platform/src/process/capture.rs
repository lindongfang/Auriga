//! 短命令同步捕获。单线程交替读两条管道，避免取消时遗留阻塞读线程。
use super::{ReapState, SpawnedManagedProcess};
use std::{
    fs::File,
    io::{self, Read},
    time::{Duration, Instant},
};

/// 捕获结束时的结果。尚未启动时没有进程组，单独回收失败时没有执行错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureError {
    pub cause: Option<CaptureCause>,
    pub reap: Option<ReapState>,
}
impl CaptureError {
    #[must_use]
    pub const fn not_started(cause: CaptureCause) -> Self {
        Self {
            cause: Some(cause),
            reap: None,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureCause {
    Admission,
    Spawn,
    PipeRead,
    Status,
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
fn drain(pipe: &mut Option<File>, bytes: &mut Vec<u8>, limit: usize) -> Result<bool, CaptureCause> {
    let Some(file) = pipe else { return Ok(false) };
    let mut buf = [0; 16384];
    match poll_read(file, &mut buf).map_err(|_| CaptureCause::PipeRead)? {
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
    /// 桌面冒烟测试需在读取后保留同一组内的独立节点，交给测试持有者收尾。
    /// # Errors
    /// 管道读取失败或超出上限时不交付部分结果。
    #[cfg(feature = "test-support")]
    pub fn test_drain_stdout(
        &mut self,
        bytes: &mut Vec<u8>,
        limit: usize,
    ) -> Result<(), CaptureCause> {
        Self::test_drain_pipe(&mut self.stdout, bytes, limit)
    }

    /// 对测试直接启动的子进程使用同一套零等待读取。读到 EOF 后清空独占的管道读端。
    /// # Errors
    /// 管道读取失败或缓冲区超过上限时报告错误。
    #[cfg(feature = "test-support")]
    pub fn test_drain_pipe(
        pipe: &mut Option<File>,
        bytes: &mut Vec<u8>,
        limit: usize,
    ) -> Result<(), CaptureCause> {
        drain(pipe, bytes, limit)?;
        if bytes.len() > limit {
            return Err(CaptureCause::Overflow);
        }
        Ok(())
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
                return Err(CaptureCause::Cancelled);
            }
            let progress = drain(&mut self.stdout, &mut stdout, limit)?
                | drain(&mut self.stderr, &mut stderr, limit)?;
            if stdout.len() > limit {
                return Err(CaptureCause::Overflow);
            }
            let now = Instant::now();
            if exit.is_none() {
                exit = self
                    .group
                    .try_wait()
                    .map_err(|_| CaptureCause::Status)?
                    .map(|code| (code, now + grace));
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
                    return Err(CaptureCause::Timeout);
                }
            } else if now >= deadline {
                return Err(CaptureCause::Timeout);
            }
            if !progress {
                std::thread::sleep(Duration::from_millis(1));
            }
        })();
        // Unix 由组监督器核验组长后立即升级强杀，保留其整组排空期限。
        #[cfg(unix)]
        let timeout = Duration::ZERO;
        #[cfg(windows)]
        let timeout = Duration::from_secs(2);
        // 回收状态由进程组记录，不能用回收错误覆盖执行原因。
        let reap = self.group.terminate_and_wait(timeout);
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = reap;
        #[cfg(any(test, feature = "test-support"))]
        if let Err(error) = reap {
            match error {
                super::PlatformError::Io { context, source } => {
                    eprintln!(
                        "capture reap stage={context} os={:?}",
                        source.raw_os_error()
                    );
                }
                super::PlatformError::ProcessTerminationTimeout { .. } => {
                    eprintln!("capture reap unconfirmed within budget");
                }
                _ => eprintln!("capture reap failed"),
            }
        }
        let exit_code = finish_capture(result, self.group.reap_state())?;
        Ok(CaptureResult {
            exit_code,
            stdout,
            stderr: (stderr.len() <= limit).then_some(stderr),
        })
    }
}

fn finish_capture(result: Result<i32, CaptureCause>, reap: ReapState) -> Result<i32, CaptureError> {
    match (result, reap) {
        (Ok(code), ReapState::Confirmed) => Ok(code),
        (execution, state) => Err(CaptureError {
            cause: execution.err(),
            reap: Some(state),
        }),
    }
}
#[test]
fn wgit_execution_and_reap_are_independent() {
    for state in [
        ReapState::Failed,
        ReapState::Unconfirmed,
        ReapState::Confirmed,
    ] {
        for cause in [
            CaptureCause::Timeout,
            CaptureCause::Cancelled,
            CaptureCause::Status,
            CaptureCause::PipeRead,
            CaptureCause::Overflow,
        ] {
            assert_eq!(
                finish_capture(Err(cause), state),
                Err(CaptureError {
                    cause: Some(cause),
                    reap: Some(state)
                })
            );
        }
        assert_eq!(
            finish_capture(Ok(0), state).is_ok(),
            state == ReapState::Confirmed
        );
    }
}
