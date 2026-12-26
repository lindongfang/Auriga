//! 本机通道必须在 connect 前设置非阻塞。读取与写入的超时不覆盖排队连接。
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

fn socket() -> io::Result<UnixStream> {
    #[cfg(target_os = "linux")]
    let mode = libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
    #[cfg(not(target_os = "linux"))]
    let mode = libc::SOCK_STREAM;
    // SAFETY: 使用本机流套接字类型和默认协议。成功时只向 UnixStream 交付一次所有权。
    let fd = unsafe { libc::socket(libc::AF_UNIX, mode, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: 上方系统调用返回了全新且有效的流描述符，后续任何失败均由 stream 关闭。
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: fd 是刚创建且未共享的套接字，第三参数是描述符的执行时关闭标志。
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        stream.set_nonblocking(true)?;
    }
    #[cfg(target_os = "macos")]
    {
        // 与标准库的 macOS 流保持一致，避免断开的对端触发 SIGPIPE。
        let enabled: libc::c_int = 1;
        let size = libc::socklen_t::try_from(size_of_val(&enabled))
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: fd 属于 stream，选项指针指向匹配长度的只读整数。
        if unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                (&raw const enabled).cast(),
                size,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(stream)
}

fn address(path: &Path) -> io::Result<(libc::sockaddr_un, libc::socklen_t)> {
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: sockaddr_un 全部为整数字段和字节数组，零初始化同时保证路径末尾有 NUL。
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if bytes.is_empty() || bytes.contains(&0) || bytes.len() >= addr.sun_path.len() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    addr.sun_family =
        libc::sa_family_t::try_from(libc::AF_UNIX).map_err(|_| io::ErrorKind::InvalidInput)?;
    for (dest, byte) in addr.sun_path.iter_mut().zip(bytes) {
        *dest = libc::c_char::from_ne_bytes([*byte]);
    }
    let len = std::mem::offset_of!(libc::sockaddr_un, sun_path) + bytes.len() + 1;
    #[cfg(target_os = "macos")]
    {
        addr.sun_len = u8::try_from(len).map_err(|_| io::ErrorKind::InvalidInput)?;
    }
    Ok((
        addr,
        libc::socklen_t::try_from(len).map_err(|_| io::ErrorKind::InvalidInput)?,
    ))
}

fn finish_pending(stream: &UnixStream, deadline: Instant) -> io::Result<()> {
    let mut item = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    let budget = deadline.saturating_duration_since(Instant::now());
    let millis = libc::c_int::try_from(budget.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: item 是有效可写的单元素数组，整个等待期间 stream 持有对应描述符。
    match unsafe { libc::poll(&raw mut item, 1, millis) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Err(io::ErrorKind::WouldBlock.into()),
        _ => match stream.take_error()? {
            Some(error) => Err(error),
            None if item.revents & libc::POLLOUT != 0 => Ok(()),
            None => Err(io::ErrorKind::NotConnected.into()),
        },
    }
}

pub(super) fn connect(path: &Path, busy_retry: Duration) -> io::Result<UnixStream> {
    let deadline = Instant::now() + busy_retry;
    let (addr, len) = address(path)?;
    loop {
        let stream = socket()?;
        // SAFETY: addr 是上方校验过的有终止符的文件系统地址，长度不超过结构体大小。
        if unsafe { libc::connect(stream.as_raw_fd(), (&raw const addr).cast(), len) } != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINPROGRESS) {
                finish_pending(&stream, deadline)?;
            } else if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline {
                // Linux 本地队列满时返回 EAGAIN，尚无待完成的连接，须换新描述符。
                drop(stream);
                std::thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(5)),
                );
                if Instant::now() >= deadline {
                    return Err(error);
                }
                continue;
            } else {
                return Err(error);
            }
        }
        stream.set_nonblocking(false)?;
        return Ok(stream);
    }
}
